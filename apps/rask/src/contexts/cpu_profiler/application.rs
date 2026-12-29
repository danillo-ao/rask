//! Casos de uso do CPU profiler (SPEC-0005).
use super::domain::{
    CallTree, CallTreeBuilder, CpuProfile, CpuRecording, FlameRect, Micros, RecordingState, SamplingPeriod,
};
use crate::contexts::session::public::SessionEvent;
use crate::shared_kernel::{EventBus, SessionId, as_event};
use async_trait::async_trait;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::task::{AbortHandle, JoinHandle};
use tokio::time::Instant;

/// A recording stops by itself after this long (SPEC-0005 section 7).
pub const MAX_RECORDING: Duration = Duration::from_secs(5 * 60);

/// Anticorruption port over the CDP `Profiler` domain (SPEC-0005 section 7).
#[async_trait]
pub trait CpuGateway: Send + Sync {
    /// Applies the period and starts the profiler; returns when it started (wall clock).
    async fn start(&self, id: &SessionId, period: SamplingPeriod) -> Result<Micros, String>;
    /// Stops the profiler: when it stopped (wall clock) and the profile it recorded.
    async fn stop(&self, id: &SessionId) -> Result<(Micros, CpuProfile), String>;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProfileTab {
    #[default]
    TopDown,
    BottomUp,
    Flame,
}

/// Everything derived from a profile, built once off the UI thread.
pub struct ProfileTrees {
    pub profile: CpuProfile,
    pub top_down: CallTree,
    pub bottom_up: CallTree,
    pub flame: Vec<FlameRect>,
}

impl ProfileTrees {
    fn build(profile: CpuProfile) -> Self {
        Self {
            top_down: CallTreeBuilder::top_down(&profile),
            bottom_up: CallTreeBuilder::bottom_up(&profile),
            flame: CallTreeBuilder::flame(&profile),
            profile,
        }
    }
}

#[derive(Clone)]
pub struct CpuView {
    pub state: RecordingState,
    pub period: SamplingPeriod,
    /// Time since the recording started, while it runs.
    pub elapsed: Option<Duration>,
    pub failure: Option<String>,
    pub trees: Option<Arc<ProfileTrees>>,
    pub tab: ProfileTab,
    pub search: String,
}

impl Default for CpuView {
    fn default() -> Self {
        Self {
            state: RecordingState::Idle,
            period: SamplingPeriod::default(),
            elapsed: None,
            failure: None,
            trees: None,
            tab: ProfileTab::default(),
            search: String::new(),
        }
    }
}

struct Cpu {
    recording: CpuRecording,
    connected: bool,
    /// Bumped when a recording ends or is aborted: results of older work are dropped.
    generation: u64,
    since: Option<Instant>,
    auto_stop: Option<AbortHandle>,
    trees: Option<Arc<ProfileTrees>>,
    tab: ProfileTab,
    search: String,
}

/// Records and processes the CPU profile of each connected session.
pub struct CpuProfilerService {
    gateway: Arc<dyn CpuGateway>,
    bus: EventBus,
    max_recording: Duration,
    cpus: Mutex<HashMap<SessionId, Cpu>>,
    /// The period each new session starts with (SPEC-0047); sessions already open keep theirs.
    default_period: Mutex<SamplingPeriod>,
}

impl CpuProfilerService {
    pub fn new(
        gateway: Arc<dyn CpuGateway>,
        bus: EventBus,
        max_recording: Duration,
        default_period: SamplingPeriod,
    ) -> Arc<Self> {
        Arc::new(Self {
            gateway,
            bus,
            max_recording,
            cpus: Mutex::default(),
            default_period: Mutex::new(default_period),
        })
    }

    pub fn default_period(&self) -> SamplingPeriod {
        *self.default_period.lock().expect("cpu default poisoned")
    }

    pub fn set_default_period(&self, period: SamplingPeriod) {
        *self.default_period.lock().expect("cpu default poisoned") = period;
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<SessionId, Cpu>> {
        self.cpus.lock().expect("cpu state poisoned")
    }

    pub fn start(self: &Arc<Self>) -> JoinHandle<()> {
        let this = self.clone();
        let mut sub = self.bus.subscribe();
        tokio::spawn(async move {
            while let Some(ev) = sub.next().await {
                match as_event::<SessionEvent>(&ev) {
                    Some(SessionEvent::Connected { session_id }) => this.on_connected(session_id),
                    Some(SessionEvent::Disconnected { session_id }) => this.abort(session_id, "sessão desconectada"),
                    _ => {}
                }
            }
        })
    }

    pub fn stop_all(&self) {
        for c in self.lock().values_mut() {
            if let Some(t) = c.auto_stop.take() {
                t.abort();
            }
        }
    }

    fn on_connected(&self, id: &SessionId) {
        let period = self.default_period();
        let mut cpus = self.lock();
        if cpus.contains_key(id) {
            return;
        }
        cpus.insert(
            id.clone(),
            Cpu {
                recording: CpuRecording::new(id.clone(), period),
                connected: true,
                generation: 0,
                since: None,
                auto_stop: None,
                trees: None,
                tab: ProfileTab::default(),
                search: String::new(),
            },
        );
    }

    /// Disconnection: a running recording fails (SPEC-0005 CA-08).
    fn abort(&self, id: &SessionId, reason: &str) {
        let mut cpus = self.lock();
        let Some(c) = cpus.get_mut(id) else { return };
        c.connected = false;
        if let Some(e) = c.recording.fail(reason) {
            c.generation += 1;
            c.since = None;
            if let Some(t) = c.auto_stop.take() {
                t.abort();
            }
            self.bus.publish(e);
        }
    }

    pub fn view(&self, id: &SessionId) -> CpuView {
        let cpus = self.lock();
        let Some(c) = cpus.get(id) else { return CpuView::default() };
        CpuView {
            state: c.recording.state(),
            period: c.recording.period(),
            elapsed: c.since.map(|s| s.elapsed()),
            failure: c.recording.failure().map(str::to_string),
            trees: c.trees.clone(),
            tab: c.tab,
            search: c.search.clone(),
        }
    }

    pub fn set_period(&self, id: &SessionId, period: SamplingPeriod) -> Result<(), String> {
        self.lock().get_mut(id).ok_or("Sessão desconhecida.")?.recording.set_period(period)
    }

    pub fn set_tab(&self, id: &SessionId, tab: ProfileTab) {
        if let Some(c) = self.lock().get_mut(id) {
            c.tab = tab;
        }
    }

    pub fn set_search(&self, id: &SessionId, text: &str) {
        if let Some(c) = self.lock().get_mut(id) {
            c.search = text.to_string();
        }
    }

    /// Starts a recording; the result is in the view (`state`, `failure`).
    pub fn start_recording(self: &Arc<Self>, id: &SessionId) {
        let (generation, period) = {
            let mut cpus = self.lock();
            let Some(c) = cpus.get_mut(id).filter(|c| c.connected) else { return };
            if c.recording.begin().is_err() {
                return;
            }
            (c.generation, c.recording.period())
        };
        let this = self.clone();
        let id = id.clone();
        tokio::spawn(async move {
            let started = this.gateway.start(&id, period).await;
            let mut cpus = this.lock();
            let Some(c) = cpus.get_mut(&id).filter(|c| c.generation == generation) else { return };
            match started {
                Ok(at) => {
                    if let Some(e) = c.recording.mark_started(at) {
                        this.bus.publish(e);
                    }
                    c.since = Some(Instant::now());
                    let (svc, id2, max) = (this.clone(), id.clone(), this.max_recording);
                    c.auto_stop = Some(
                        tokio::spawn(async move {
                            tokio::time::sleep(max).await;
                            // Forget this task's own handle: stopping would abort it mid-way.
                            if let Some(c) = svc.lock().get_mut(&id2) {
                                c.auto_stop = None;
                            }
                            svc.stop_recording(&id2).await;
                        })
                        .abort_handle(),
                    );
                }
                Err(reason) => {
                    c.generation += 1;
                    if let Some(e) = c.recording.fail(reason) {
                        this.bus.publish(e);
                    }
                }
            }
        });
    }

    /// Stops the recording, takes the profile and builds the trees.
    pub async fn stop_recording(self: &Arc<Self>, id: &SessionId) {
        let generation = {
            let mut cpus = self.lock();
            let Some(c) = cpus.get_mut(id) else { return };
            if c.recording.started_at().is_none() || c.recording.state() != RecordingState::Recording {
                return; // not recording, or the start call has not finished
            }
            if let Some(t) = c.auto_stop.take() {
                t.abort();
            }
            c.generation
        };
        let outcome = self.fetch(id, generation).await;
        let mut cpus = self.lock();
        let Some(c) = cpus.get_mut(id).filter(|c| c.generation == generation) else { return };
        c.generation += 1;
        c.since = None;
        match outcome {
            Ok(trees) => {
                c.trees = Some(Arc::new(trees));
                if let Some(e) = c.recording.ready() {
                    self.bus.publish(e);
                }
            }
            Err(reason) => {
                if let Some(e) = c.recording.fail(reason) {
                    self.bus.publish(e);
                }
            }
        }
    }

    async fn fetch(&self, id: &SessionId, generation: u64) -> Result<ProfileTrees, String> {
        let (stopped, profile) = self.gateway.stop(id).await?;
        {
            let mut cpus = self.lock();
            let c = cpus.get_mut(id).filter(|c| c.generation == generation).ok_or("Gravação interrompida.")?;
            self.bus.publish(c.recording.stop(stopped)?);
        }
        // 100 000 samples must not stall the UI or the runtime workers (SPEC-0005 section 9).
        tokio::task::spawn_blocking(move || ProfileTrees::build(profile)).await.map_err(|e| e.to_string())
    }
}
