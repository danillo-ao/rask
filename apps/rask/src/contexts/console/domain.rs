//! Agregado ConsoleLog e regras do debug console (SPEC-0003 seção 5, SPEC-0011 seção 5).
use crate::shared_kernel::{SessionId, time};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const CONSOLE_BUFFER_CAPACITY: usize = 20_000;

/// Levels of the JavaScript `console` (glossary: Nível de log).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LogLevel {
    Debug,
    Log,
    Info,
    Warning,
    Error,
}

impl LogLevel {
    pub const ALL: [LogLevel; 5] = [Self::Debug, Self::Log, Self::Info, Self::Warning, Self::Error];

    /// Name in files and exports.
    pub fn name(self) -> &'static str {
        match self {
            Self::Debug => "debug",
            Self::Log => "log",
            Self::Info => "info",
            Self::Warning => "warn",
            Self::Error => "error",
        }
    }

    /// Name on the filter chips.
    pub fn label(self) -> &'static str {
        match self {
            Self::Debug => "Debug",
            Self::Log => "Log",
            Self::Info => "Info",
            Self::Warning => "Warn",
            Self::Error => "Error",
        }
    }

    /// The level of a `console.<method>` call (SPEC-0003 section 5).
    pub fn of_console_call(method: &str) -> Self {
        match method {
            "debug" => Self::Debug,
            "info" => Self::Info,
            "warning" | "warn" => Self::Warning,
            "error" | "assert" => Self::Error,
            _ => Self::Log,
        }
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// Glossary: Origem do log.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LogSource {
    /// A `console.*` call of the app.
    Console,
    /// An exception the runtime reported as not caught.
    Exception,
}

impl LogSource {
    pub const ALL: [LogSource; 2] = [Self::Console, Self::Exception];

    pub fn name(self) -> &'static str {
        match self {
            Self::Console => "console",
            Self::Exception => "exception",
        }
    }
}

/// Structured fields of an entry: name/value pairs whose values may be JS
/// objects expanded on demand by `id` (SPEC-0011 section 5).
#[derive(Clone, Debug, PartialEq)]
pub enum StructuredValue {
    Text(String),
    Object { id: String, preview: String },
    Fields(Vec<(String, StructuredValue)>),
}

/// Glossary: Entrada de log. Value object.
#[derive(Clone, Debug, PartialEq)]
pub struct LogEntry {
    pub sequence: u64,
    pub timestamp: i64,
    pub source: LogSource,
    pub level: LogLevel,
    pub message: String,
    pub error: Option<String>,
    /// One line per frame, top first.
    pub stack_trace: Vec<String>,
    pub details: Option<StructuredValue>,
}

impl LogEntry {
    pub fn expandable(&self) -> bool {
        self.error.is_some() || !self.stack_trace.is_empty() || self.details.is_some()
    }
}

/// A log record as collected from the app, before the aggregate numbers it.
#[derive(Clone, Debug, PartialEq)]
pub struct LogRecord {
    pub timestamp: i64,
    pub source: LogSource,
    pub level: LogLevel,
    pub message: String,
    pub error: Option<String>,
    pub stack_trace: Vec<String>,
    pub details: Option<StructuredValue>,
}

/// Events published by Console.
#[derive(Clone, Debug)]
pub enum ConsoleEvent {
    LogEntryAppended {
        session_id: SessionId,
        entry: Arc<LogEntry>,
    },
    Cleared {
        session_id: SessionId,
    },
    /// SPEC-0029.
    LogFileStarted {
        session_id: SessionId,
        path: PathBuf,
    },
    LogFileFailed {
        session_id: SessionId,
        reason: String,
    },
    LogFileClosed {
        session_id: SessionId,
        written_count: u64,
    },
}

/// Aggregate: the bounded log of one session. `sequence` is monotonic for
/// the session and survives `clear`.
pub struct ConsoleLog {
    session_id: SessionId,
    capacity: usize,
    buffer: VecDeque<Arc<LogEntry>>,
    next_sequence: u64,
    dropped: usize,
    by_level: [usize; 5],
}

impl ConsoleLog {
    pub fn new(session_id: SessionId) -> Self {
        Self::with_capacity(session_id, CONSOLE_BUFFER_CAPACITY)
    }

    pub fn with_capacity(session_id: SessionId, capacity: usize) -> Self {
        Self { session_id, capacity, buffer: VecDeque::new(), next_sequence: 0, dropped: 0, by_level: [0; 5] }
    }

    pub fn len(&self) -> usize {
        self.buffer.len()
    }
    pub fn is_empty(&self) -> bool {
        self.buffer.is_empty()
    }
    pub fn dropped_count(&self) -> usize {
        self.dropped
    }
    pub fn entries(&self) -> impl Iterator<Item = &Arc<LogEntry>> {
        self.buffer.iter()
    }
    /// Retained entries of `level` (SPEC-0030).
    pub fn level_count(&self, level: LogLevel) -> usize {
        self.by_level[level.index()]
    }

    pub fn append(&mut self, r: LogRecord) -> ConsoleEvent {
        let entry = Arc::new(LogEntry {
            sequence: self.next_sequence,
            timestamp: r.timestamp,
            source: r.source,
            level: r.level,
            message: r.message,
            error: r.error,
            stack_trace: r.stack_trace,
            details: r.details,
        });
        self.next_sequence += 1;
        self.by_level[entry.level.index()] += 1;
        self.buffer.push_back(entry.clone());
        if self.buffer.len() > self.capacity
            && let Some(old) = self.buffer.pop_front()
        {
            self.by_level[old.level.index()] -= 1;
            self.dropped += 1;
        }
        ConsoleEvent::LogEntryAppended { session_id: self.session_id.clone(), entry }
    }

    pub fn clear(&mut self) -> ConsoleEvent {
        self.buffer.clear();
        self.dropped = 0;
        self.by_level = [0; 5];
        ConsoleEvent::Cleared { session_id: self.session_id.clone() }
    }
}

/// File format of an export or of "Salvar em disco" (SPEC-0029), chosen by extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogFileFormat {
    Text,
    Jsonl,
}

impl LogFileFormat {
    pub fn of(path: &Path) -> Self {
        match path.extension() {
            Some(e) if e.eq_ignore_ascii_case("jsonl") => Self::Jsonl,
            _ => Self::Text,
        }
    }

    /// One entry, ending in a newline.
    pub fn format(self, e: &LogEntry, utc_offset_secs: i32) -> String {
        match self {
            Self::Text => format_log_line(e, utc_offset_secs),
            Self::Jsonl => format_jsonl(e, utc_offset_secs),
        }
    }
}

/// `HH:MM:SS.mmm LEVEL [source] message`; continuation lines, the error and
/// the stack trace follow indented by two spaces.
pub fn format_log_line(e: &LogEntry, utc_offset_secs: i32) -> String {
    let mut lines = e.message.lines();
    let first = lines.next().unwrap_or("");
    let mut out = format!(
        "{} {} [{}] {first}\n",
        time::clock(e.timestamp, utc_offset_secs),
        e.level.name().to_uppercase(),
        e.source.name()
    );
    let rest = lines.chain(e.error.iter().flat_map(|x| x.lines())).chain(e.stack_trace.iter().map(String::as_str));
    for l in rest {
        out.push_str("  ");
        out.push_str(l);
        out.push('\n');
    }
    out
}

/// One JSON object per line; `error` and `stackTrace` only when present.
pub fn format_jsonl(e: &LogEntry, utc_offset_secs: i32) -> String {
    let mut v = serde_json::json!({
        "time": time::iso8601(e.timestamp, utc_offset_secs),
        "level": e.level.name(),
        "source": e.source.name(),
        "message": e.message,
    });
    if let Some(x) = &e.error {
        v["error"] = x.clone().into();
    }
    if !e.stack_trace.is_empty() {
        v["stackTrace"] = e.stack_trace.join("\n").into();
    }
    format!("{v}\n")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LogFileState {
    Active,
    Failed(String),
    Closed,
}

/// Glossary: Gravação de log em disco. Entity, at most one per session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogFileSink {
    pub session_id: SessionId,
    pub path: PathBuf,
    pub format: LogFileFormat,
    written_count: u64,
    state: LogFileState,
}

impl LogFileSink {
    pub fn new(session_id: SessionId, path: PathBuf) -> (Self, ConsoleEvent) {
        let format = LogFileFormat::of(&path);
        let event = ConsoleEvent::LogFileStarted { session_id: session_id.clone(), path: path.clone() };
        (Self { session_id, path, format, written_count: 0, state: LogFileState::Active }, event)
    }
    pub fn written_count(&self) -> u64 {
        self.written_count
    }
    pub fn state(&self) -> &LogFileState {
        &self.state
    }
    pub fn is_active(&self) -> bool {
        self.state == LogFileState::Active
    }
    pub fn record_written(&mut self, count: u64) {
        if self.is_active() {
            self.written_count += count;
        }
    }
    /// A write failed: nothing more is written.
    pub fn fail(&mut self, reason: String) -> Option<ConsoleEvent> {
        if !self.is_active() {
            return None;
        }
        self.state = LogFileState::Failed(reason.clone());
        Some(ConsoleEvent::LogFileFailed { session_id: self.session_id.clone(), reason })
    }
    /// Turned off or the session ended. `None` when it already was not writing.
    pub fn close(&mut self) -> Option<ConsoleEvent> {
        if !self.is_active() {
            return None;
        }
        self.state = LogFileState::Closed;
        Some(ConsoleEvent::LogFileClosed { session_id: self.session_id.clone(), written_count: self.written_count })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvaluationState {
    Running,
    Succeeded,
    Failed,
}

/// Glossary: Avaliação.
#[derive(Clone, Debug)]
pub struct Evaluation {
    pub expression: String,
    state: EvaluationState,
    result_text: Option<String>,
    error_text: Option<String>,
}

impl Evaluation {
    /// Blank expressions are rejected (the error is the user-facing reason).
    pub fn start(expression: &str) -> Result<Self, String> {
        let trimmed = expression.trim();
        if trimmed.is_empty() {
            return Err("Expressão vazia.".into());
        }
        Ok(Self { expression: trimmed.into(), state: EvaluationState::Running, result_text: None, error_text: None })
    }

    pub fn state(&self) -> EvaluationState {
        self.state
    }
    pub fn result_text(&self) -> Option<&str> {
        self.result_text.as_deref()
    }
    pub fn error_text(&self) -> Option<&str> {
        self.error_text.as_deref()
    }

    pub fn succeed(&mut self, text: String) {
        if self.state == EvaluationState::Running {
            self.state = EvaluationState::Succeeded;
            self.result_text = Some(text);
        }
    }

    pub fn fail(&mut self, text: String) {
        if self.state == EvaluationState::Running {
            self.state = EvaluationState::Failed;
            self.error_text = Some(text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(msg: &str) -> LogRecord {
        LogRecord {
            timestamp: 0,
            source: LogSource::Console,
            level: LogLevel::Log,
            message: msg.into(),
            error: None,
            stack_trace: vec![],
            details: None,
        }
    }

    #[test]
    fn spec_0003_ca_02_console_methods_map_to_levels() {
        let got: Vec<_> = ["debug", "log", "info", "warning", "error", "assert", "table", "trace"]
            .into_iter()
            .map(LogLevel::of_console_call)
            .collect();
        use LogLevel::*;
        assert_eq!(got, [Debug, Log, Info, Warning, Error, Error, Log, Log]);
    }

    #[test]
    fn buffer_drops_oldest_and_sequence_survives_clear() {
        let mut log = ConsoleLog::with_capacity(SessionId("s".into()), 2);
        for m in ["a", "b", "c"] {
            log.append(record(m));
        }
        assert_eq!((log.len(), log.dropped_count()), (2, 1));
        assert_eq!(log.entries().next().unwrap().message, "b");
        log.clear();
        log.append(record("d"));
        assert_eq!(log.entries().next().unwrap().sequence, 3);
        assert_eq!(log.dropped_count(), 0);
    }

    #[test]
    fn evaluation_rejects_blank_and_settles_once() {
        assert_eq!(Evaluation::start("  ").unwrap_err(), "Expressão vazia.");
        let mut e = Evaluation::start(" 1+1 ").unwrap();
        assert_eq!(e.expression, "1+1");
        e.succeed("2".into());
        e.fail("late".into());
        assert_eq!((e.state(), e.result_text()), (EvaluationState::Succeeded, Some("2")));
    }

    #[test]
    fn spec_0003_ca_07_buffer_keeps_20000_and_counts_the_dropped_one() {
        let mut log = ConsoleLog::new(SessionId("s".into()));
        for i in 0..=CONSOLE_BUFFER_CAPACITY {
            log.append(record(&i.to_string()));
        }
        assert_eq!((log.len(), log.dropped_count()), (20_000, 1));
        assert_eq!(log.entries().next().unwrap().message, "1");
    }

    /// 2026-12-21 14:01:08.114 at UTC-3.
    const AT: i64 = 1_797_872_468_114;
    const BRT: i32 = -3 * 3600;

    fn entry(source: LogSource, level: LogLevel, msg: &str) -> LogEntry {
        LogEntry {
            sequence: 0,
            timestamp: AT,
            source,
            level,
            message: msg.into(),
            error: None,
            stack_trace: vec![],
            details: None,
        }
    }

    #[test]
    fn spec_0029_ca_01_text_line_has_time_level_and_origin() {
        let w = entry(LogSource::Console, LogLevel::Warning, "mensagem");
        assert_eq!(format_log_line(&w, BRT), "14:01:08.114 WARN [console] mensagem\n");
        let x = entry(LogSource::Exception, LogLevel::Error, "mensagem");
        assert_eq!(format_log_line(&x, BRT), "14:01:08.114 ERROR [exception] mensagem\n");
    }

    #[test]
    fn spec_0029_ca_02_following_lines_are_indented_by_two_spaces() {
        let mut e = entry(LogSource::Exception, LogLevel::Error, "um\ndois");
        e.error = Some("TypeError: boom".into());
        e.stack_trace = vec!["at render (http://localhost:8081/index.bundle:12:3)".into()];
        assert_eq!(
            format_log_line(&e, BRT),
            "14:01:08.114 ERROR [exception] um\n  dois\n  TypeError: boom\n  at render (http://localhost:8081/index.bundle:12:3)\n"
        );
    }

    #[test]
    fn spec_0029_ca_03_jsonl_has_the_fields_and_error_only_when_present() {
        let line = format_jsonl(&entry(LogSource::Console, LogLevel::Log, "oi"), BRT);
        assert!(line.ends_with('\n') && !line.trim_end().contains('\n'));
        let v: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(v["time"], "2026-12-21T14:01:08.114-03:00");
        assert_eq!((v["level"].as_str(), v["source"].as_str()), (Some("log"), Some("console")));
        assert_eq!(v["message"].as_str(), Some("oi"));
        assert!(v.get("error").is_none() && v.get("stackTrace").is_none());
    }

    #[test]
    fn spec_0029_format_follows_the_extension() {
        assert_eq!(LogFileFormat::of(Path::new("/a/b.JSONL")), LogFileFormat::Jsonl);
        assert_eq!(LogFileFormat::of(Path::new("/a/b.log")), LogFileFormat::Text);
        assert_eq!(LogFileFormat::of(Path::new("/a/b")), LogFileFormat::Text);
    }

    #[test]
    fn spec_0029_ca_06_and_07_sink_stops_counting_once_failed_or_closed() {
        let (mut s, _) = LogFileSink::new(SessionId("s".into()), "/tmp/a.log".into());
        s.record_written(3);
        assert!(matches!(s.fail("disk full".into()), Some(ConsoleEvent::LogFileFailed { .. })));
        s.record_written(1);
        assert_eq!((s.written_count(), s.state().clone()), (3, LogFileState::Failed("disk full".into())));
        assert!(s.close().is_none() && s.fail("x".into()).is_none());
        let (mut s, _) = LogFileSink::new(SessionId("s".into()), "/tmp/a.log".into());
        s.record_written(2);
        assert!(matches!(s.close(), Some(ConsoleEvent::LogFileClosed { written_count: 2, .. })));
        s.record_written(1);
        assert_eq!(s.written_count(), 2);
    }

    fn logged(level: LogLevel) -> LogRecord {
        LogRecord { level, ..record("m") }
    }

    #[test]
    fn spec_0030_ca_01_levels_count_their_entries() {
        let mut log = ConsoleLog::new(SessionId("s".into()));
        for l in [LogLevel::Debug, LogLevel::Log, LogLevel::Log, LogLevel::Error, LogLevel::Warning] {
            log.append(logged(l));
        }
        let counts: Vec<_> = LogLevel::ALL.iter().map(|l| log.level_count(*l)).collect();
        assert_eq!(counts, [1, 2, 0, 1, 1]);
    }

    #[test]
    fn spec_0030_ca_02_a_dropped_entry_leaves_its_level() {
        let mut log = ConsoleLog::with_capacity(SessionId("s".into()), 2);
        log.append(logged(LogLevel::Error));
        log.append(logged(LogLevel::Log));
        log.append(logged(LogLevel::Log));
        assert_eq!((log.level_count(LogLevel::Error), log.level_count(LogLevel::Log)), (0, 2));
        let total: usize = LogLevel::ALL.iter().map(|l| log.level_count(*l)).sum();
        assert_eq!(total, log.len());
    }

    #[test]
    fn spec_0030_ca_03_cleared_zeroes_every_counter() {
        let mut log = ConsoleLog::new(SessionId("s".into()));
        log.append(logged(LogLevel::Warning));
        log.clear();
        assert!(LogLevel::ALL.iter().all(|l| log.level_count(*l) == 0));
    }
}
