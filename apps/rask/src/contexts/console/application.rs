//! Casos de uso do debug console (SPEC-0003, SPEC-0011).
use super::domain::{
    ConsoleEvent, ConsoleLog, Evaluation, EvaluationState, LogEntry, LogFileFormat, LogFileSink, LogLevel, LogRecord,
    LogSource, StructuredValue,
};
use crate::contexts::session::public::SessionEvent;
use crate::shared_kernel::{AppendFile, EventBus, ExportFile, SessionId, as_event};
use async_trait::async_trait;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

pub const MAX_EVALUATION_HISTORY: usize = 100;
/// Most entries written to disk in one batch.
const MAX_WRITE_BATCH: usize = 4096;

/// Progress of "Exportar" (SPEC-0029).
#[derive(Clone, Debug, PartialEq)]
pub enum LogExport {
    Running,
    Done { path: PathBuf, count: usize },
    Failed(String),
}

/// Offset of the local time zone now, for the timestamps written to files.
fn local_offset() -> i32 {
    chrono::Local::now().offset().local_minus_utc()
}

pub enum EvaluationOutcome {
    Succeeded(String),
    Failed(String),
}

/// Anticorruption port over the runtime (SPEC-0003 and SPEC-0011 section 7).
#[async_trait]
pub trait ConsoleGateway: Send + Sync {
    /// Starts collecting the console output and uncaught exceptions of `id`;
    /// one record per entry. Ends when the session's connection ends.
    fn collect(&self, id: &SessionId) -> mpsc::UnboundedReceiver<LogRecord>;

    /// Properties of a JS object; `None` when it is no longer available
    /// (released, protocol error or timeout).
    async fn expand_object(&self, id: &SessionId, object_id: &str) -> Option<Vec<(String, StructuredValue)>>;

    /// Evaluates `expression` in the app's global scope.
    /// Never fails: every failure is an `EvaluationOutcome::Failed`.
    async fn evaluate(&self, id: &SessionId, expression: &str) -> EvaluationOutcome;
}

/// Console filters; the buffer is never touched by them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsoleFilter {
    pub min_level: LogLevel,
    pub sources: HashSet<LogSource>,
    /// Case-insensitive substring of message or error.
    pub text: String,
}

impl Default for ConsoleFilter {
    fn default() -> Self {
        Self { min_level: LogLevel::Debug, sources: LogSource::ALL.into_iter().collect(), text: String::new() }
    }
}

impl ConsoleFilter {
    pub fn matches(&self, e: &LogEntry) -> bool {
        if e.level < self.min_level || !self.sources.contains(&e.source) {
            return false;
        }
        if self.text.is_empty() {
            return true;
        }
        let needle = self.text.to_lowercase();
        let has = |s: &str| s.to_lowercase().contains(&needle);
        has(&e.message) || e.error.as_deref().is_some_and(has)
    }
}

#[derive(Clone, Default)]
pub struct ConsoleView {
    /// Entries that pass the filter, oldest first.
    pub entries: Vec<Arc<LogEntry>>,
    /// Entries in the buffer before filtering.
    pub total_count: usize,
    pub dropped_count: usize,
    pub filter: ConsoleFilter,
    /// Retained entries per level, in `LogLevel::ALL` order (SPEC-0030).
    pub level_counts: Vec<(LogLevel, usize)>,
    /// "Salvar em disco" of this session, also after it stopped.
    pub log_file: Option<LogFileSink>,
    pub export: Option<LogExport>,
}

/// State of an on-demand object expansion (SPEC-0011 section 6).
#[derive(Clone, Debug, PartialEq)]
pub enum Expansion {
    Loading,
    Loaded(Vec<(String, StructuredValue)>),
    Unavailable,
}

#[derive(Clone, Debug)]
pub struct EvaluationView {
    pub expression: String,
    pub state: EvaluationState,
    pub result_text: Option<String>,
    pub error_text: Option<String>,
}

struct Console {
    log: ConsoleLog,
    filter: ConsoleFilter,
    evaluations: Vec<(u64, Evaluation)>,
    collecting: Option<JoinHandle<()>>,
    /// Keyed by object id.
    expansions: HashMap<String, Expansion>,
    log_file: Option<LogFileLink>,
    export: Option<LogExport>,
}

/// The session's sink and the queue of its writer thread; `queue` is
/// dropped when the sink closes, which ends the thread.
struct LogFileLink {
    sink: Arc<Mutex<LogFileSink>>,
    queue: Option<std::sync::mpsc::Sender<Arc<LogEntry>>>,
}

impl LogFileLink {
    fn close(&mut self) -> Option<ConsoleEvent> {
        self.queue = None;
        self.sink.lock().expect("sink poisoned").close()
    }
}

/// Writes queued entries in batches, flushing after each one, until the
/// queue closes, the sink stops or a write fails.
fn write_log_file(
    queue: std::sync::mpsc::Receiver<Arc<LogEntry>>,
    mut out: Box<dyn Write + Send>,
    sink: Arc<Mutex<LogFileSink>>,
    bus: EventBus,
) {
    let format = sink.lock().expect("sink poisoned").format;
    while let Ok(first) = queue.recv() {
        let batch: Vec<_> = std::iter::once(first).chain(queue.try_iter().take(MAX_WRITE_BATCH - 1)).collect();
        let offset = local_offset();
        let text: String = batch.iter().map(|e| format.format(e, offset)).collect();
        // Held during the write, so a close never sees a write after it.
        let mut s = sink.lock().expect("sink poisoned");
        if !s.is_active() {
            return;
        }
        match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
            Ok(()) => s.record_written(batch.len() as u64),
            Err(e) => {
                let event = s.fail(e.to_string());
                drop(s);
                if let Some(e) = event {
                    bus.publish(e);
                }
                return;
            }
        }
    }
}

impl Console {
    fn append(&mut self, record: LogRecord) -> ConsoleEvent {
        let event = self.log.append(record);
        if let (ConsoleEvent::LogEntryAppended { entry, .. }, Some(queue)) =
            (&event, self.log_file.as_ref().and_then(|l| l.queue.as_ref()))
        {
            let _ = queue.send(entry.clone()); // the writer is gone only after the sink stopped
        }
        event
    }

    fn close_log_file(&mut self) -> Option<ConsoleEvent> {
        self.log_file.as_mut().and_then(LogFileLink::close)
    }
}

#[derive(Default)]
struct State {
    consoles: HashMap<SessionId, Console>,
    next_evaluation: u64,
}

/// Collects the app output of each connected session and evaluates expressions.
// shortcut: consoles of ended sessions stay until exit (max 20 000 entries
// each); drop them when Session publishes an eviction event.
pub struct ConsoleService {
    gateway: Arc<dyn ConsoleGateway>,
    export_file: Arc<dyn ExportFile>,
    append_file: Arc<dyn AppendFile>,
    bus: EventBus,
    state: Mutex<State>,
}

impl ConsoleService {
    pub fn new(
        gateway: Arc<dyn ConsoleGateway>,
        export_file: Arc<dyn ExportFile>,
        append_file: Arc<dyn AppendFile>,
        bus: EventBus,
    ) -> Arc<Self> {
        Arc::new(Self { gateway, export_file, append_file, bus, state: Mutex::default() })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().expect("console state poisoned")
    }

    pub fn start(self: &Arc<Self>) -> JoinHandle<()> {
        let this = self.clone();
        let mut sub = self.bus.subscribe();
        tokio::spawn(async move {
            while let Some(ev) = sub.next().await {
                match as_event::<SessionEvent>(&ev) {
                    Some(SessionEvent::Connected { session_id }) => this.on_connected(session_id),
                    Some(SessionEvent::Disconnected { session_id }) => {
                        let closed = this.lock().consoles.get_mut(session_id).and_then(|c| {
                            if let Some(t) = c.collecting.take() {
                                t.abort();
                            }
                            c.close_log_file()
                        });
                        if let Some(e) = closed {
                            this.bus.publish(e);
                        }
                    }
                    _ => {}
                }
            }
        })
    }

    pub fn stop(&self) {
        for c in self.lock().consoles.values_mut() {
            if let Some(t) = c.collecting.take() {
                t.abort();
            }
        }
    }

    fn on_connected(self: &Arc<Self>, id: &SessionId) {
        let mut s = self.lock();
        if s.consoles.contains_key(id) {
            return;
        }
        let mut records = self.gateway.collect(id);
        let (this, sid) = (self.clone(), id.clone());
        let task = tokio::spawn(async move {
            while let Some(record) = records.recv().await {
                let event = this.lock().consoles.get_mut(&sid).map(|c| c.append(record));
                if let Some(e) = event {
                    this.bus.publish(e);
                }
            }
        });
        s.consoles.insert(
            id.clone(),
            Console {
                log: ConsoleLog::new(id.clone()),
                filter: ConsoleFilter::default(),
                evaluations: vec![],
                collecting: Some(task),
                expansions: HashMap::new(),
                log_file: None,
                export: None,
            },
        );
    }

    pub fn view(&self, id: &SessionId) -> ConsoleView {
        let s = self.lock();
        let Some(c) = s.consoles.get(id) else { return ConsoleView::default() };
        ConsoleView {
            entries: c.log.entries().filter(|e| c.filter.matches(e)).cloned().collect(),
            total_count: c.log.len(),
            dropped_count: c.log.dropped_count(),
            filter: c.filter.clone(),
            level_counts: LogLevel::ALL.iter().map(|l| (*l, c.log.level_count(*l))).collect(),
            log_file: c.log_file.as_ref().map(|l| l.sink.lock().expect("sink poisoned").clone()),
            export: c.export.clone(),
        }
    }

    pub fn expansion(&self, id: &SessionId, object_id: &str) -> Option<Expansion> {
        self.lock().consoles.get(id)?.expansions.get(object_id).cloned()
    }

    /// Reads the object's properties; a second request while one is loaded
    /// or loading does nothing.
    pub async fn expand_object(&self, id: &SessionId, object_id: &str) {
        {
            let mut s = self.lock();
            let Some(c) = s.consoles.get_mut(id) else { return };
            if matches!(c.expansions.get(object_id), Some(Expansion::Loading | Expansion::Loaded(_))) {
                return;
            }
            c.expansions.insert(object_id.to_string(), Expansion::Loading);
        }
        let result = match self.gateway.expand_object(id, object_id).await {
            Some(fields) => Expansion::Loaded(fields),
            None => Expansion::Unavailable,
        };
        if let Some(c) = self.lock().consoles.get_mut(id) {
            c.expansions.insert(object_id.to_string(), result);
        }
    }

    /// Evaluations of the session, oldest first (at most 100).
    pub fn evaluations(&self, id: &SessionId) -> Vec<EvaluationView> {
        let s = self.lock();
        s.consoles.get(id).map_or_else(Vec::new, |c| {
            c.evaluations
                .iter()
                .map(|(_, e)| EvaluationView {
                    expression: e.expression.clone(),
                    state: e.state(),
                    result_text: e.result_text().map(str::to_string),
                    error_text: e.error_text().map(str::to_string),
                })
                .collect()
        })
    }

    pub fn set_filter(&self, id: &SessionId, filter: ConsoleFilter) {
        if let Some(c) = self.lock().consoles.get_mut(id) {
            c.filter = filter;
        }
    }

    pub fn clear(&self, id: &SessionId) {
        let event = self.lock().consoles.get_mut(id).map(|c| {
            c.expansions.clear();
            c.log.clear()
        });
        if let Some(e) = event {
            self.bus.publish(e);
        }
    }

    /// "Salvar em disco" on: every new entry of `id` is appended to `path`.
    /// Replaces the session's previous sink.
    pub fn start_log_file(&self, id: &SessionId, path: PathBuf) {
        let mut events = vec![];
        {
            let mut s = self.lock();
            let Some(c) = s.consoles.get_mut(id) else { return };
            events.extend(c.close_log_file());
            let (mut sink, started) = LogFileSink::new(id.clone(), path.clone());
            c.log_file = Some(match self.append_file.open(&path) {
                Ok(out) => {
                    events.push(started);
                    let (tx, rx) = std::sync::mpsc::channel();
                    let sink = Arc::new(Mutex::new(sink));
                    let (shared, bus) = (sink.clone(), self.bus.clone());
                    std::thread::spawn(move || write_log_file(rx, out, shared, bus));
                    LogFileLink { sink, queue: Some(tx) }
                }
                Err(reason) => {
                    events.extend(sink.fail(reason));
                    LogFileLink { sink: Arc::new(Mutex::new(sink)), queue: None }
                }
            });
        }
        for e in events {
            self.bus.publish(e);
        }
    }

    /// "Salvar em disco" off.
    pub fn stop_log_file(&self, id: &SessionId) {
        let event = self.lock().consoles.get_mut(id).and_then(Console::close_log_file);
        if let Some(e) = event {
            self.bus.publish(e);
        }
    }

    /// "Exportar": writes the visible entries to `path`, whole or not at all.
    pub async fn export(&self, id: &SessionId, path: PathBuf) {
        let entries = {
            let mut s = self.lock();
            let Some(c) = s.consoles.get_mut(id) else { return };
            c.export = Some(LogExport::Running);
            c.log.entries().filter(|e| c.filter.matches(e)).cloned().collect::<Vec<_>>()
        };
        let (file, to, count) = (self.export_file.clone(), path.clone(), entries.len());
        let written = tokio::task::spawn_blocking(move || {
            let (format, offset) = (LogFileFormat::of(&to), local_offset());
            let text: String = entries.iter().map(|e| format.format(e, offset)).collect();
            file.write(&to, text.as_bytes())
        })
        .await
        .unwrap_or_else(|e| Err(e.to_string()));
        if let Some(c) = self.lock().consoles.get_mut(id) {
            c.export = Some(match written {
                Ok(()) => LogExport::Done { path, count },
                Err(reason) => LogExport::Failed(reason),
            });
        }
    }

    /// Rejects blank expressions without calling the runtime.
    pub async fn evaluate(&self, id: &SessionId, expression: &str) {
        let Ok(evaluation) = Evaluation::start(expression) else { return };
        let (key, expr) = {
            let mut s = self.lock();
            s.next_evaluation += 1;
            let key = s.next_evaluation;
            let Some(c) = s.consoles.get_mut(id) else { return };
            let expr = evaluation.expression.clone();
            c.evaluations.push((key, evaluation));
            if c.evaluations.len() > MAX_EVALUATION_HISTORY {
                c.evaluations.remove(0);
            }
            (key, expr)
        };
        let outcome = self.gateway.evaluate(id, &expr).await;
        let mut s = self.lock();
        let slot = s.consoles.get_mut(id).and_then(|c| c.evaluations.iter_mut().find(|(k, _)| *k == key));
        if let Some((_, e)) = slot {
            match outcome {
                EvaluationOutcome::Succeeded(t) => e.succeed(t),
                EvaluationOutcome::Failed(t) => e.fail(t),
            }
        }
    }
}
