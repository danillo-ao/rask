//! Casos de uso do monitor de memória (SPEC-0006).
use super::domain::{GcEvent, MemorySample, MemoryTimeline};
use crate::contexts::session::public::SessionEvent;
use crate::shared_kernel::{EventBus, SessionId, as_event, now_ms};
use async_trait::async_trait;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::task::{AbortHandle, JoinHandle};

pub const POLL_INTERVAL: Duration = Duration::from_secs(1);

/// The JS heap of the app, in bytes.
#[derive(Clone, Copy, Debug)]
pub struct HeapUsage {
    pub usage: i64,
    pub capacity: i64,
}

/// Anticorruption port over the runtime's memory calls (SPEC-0006 section 7).
#[async_trait]
pub trait MemoryGateway: Send + Sync {
    async fn heap_usage(&self, id: &SessionId) -> Result<HeapUsage, String>;
    async fn collect_garbage(&self, id: &SessionId) -> Result<(), String>;
}

#[derive(Clone, Default)]
pub struct MemoryView {
    pub samples: Vec<MemorySample>,
    pub gcs: Vec<GcEvent>,
    pub busy: bool,
    pub failure: Option<String>,
}

struct Mem {
    timeline: MemoryTimeline,
    connected: bool,
    timer: Option<AbortHandle>,
    polling: bool,
    busy: bool,
    failure: Option<String>,
}

/// Samples the memory of each connected session.
// shortcut: state of ended sessions stays until exit (about 1 MB each); drop it
// when Session publishes an eviction event.
pub struct MemoryService {
    gateway: Arc<dyn MemoryGateway>,
    bus: EventBus,
    poll_interval: Duration,
    mems: Mutex<HashMap<SessionId, Mem>>,
}

impl MemoryService {
    pub fn new(gateway: Arc<dyn MemoryGateway>, bus: EventBus, poll_interval: Duration) -> Arc<Self> {
        Arc::new(Self { gateway, bus, poll_interval, mems: Mutex::default() })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<SessionId, Mem>> {
        self.mems.lock().expect("memory state poisoned")
    }

    pub fn start(self: &Arc<Self>) -> JoinHandle<()> {
        let this = self.clone();
        let mut sub = self.bus.subscribe();
        tokio::spawn(async move {
            while let Some(ev) = sub.next().await {
                match as_event::<SessionEvent>(&ev) {
                    Some(SessionEvent::Connected { session_id }) => this.on_connected(session_id),
                    Some(SessionEvent::Disconnected { session_id }) => {
                        if let Some(m) = this.lock().get_mut(session_id) {
                            m.connected = false;
                            m.stop_timer();
                        }
                    }
                    _ => {}
                }
            }
        })
    }

    pub fn stop(&self) {
        for m in self.lock().values_mut() {
            m.stop_timer();
        }
    }

    fn on_connected(self: &Arc<Self>, id: &SessionId) {
        {
            let mut mems = self.lock();
            if mems.contains_key(id) {
                return;
            }
            mems.insert(
                id.clone(),
                Mem {
                    timeline: MemoryTimeline::new(id.clone()),
                    connected: true,
                    timer: None,
                    polling: false,
                    busy: false,
                    failure: None,
                },
            );
        }
        self.schedule(id, Duration::ZERO);
    }

    // One chain at a time: the next cycle starts only after the previous ended (SPEC-0006 section 7).
    fn schedule(self: &Arc<Self>, id: &SessionId, delay: Duration) {
        let mut mems = self.lock();
        let Some(m) = mems.get_mut(id).filter(|m| m.connected && m.timer.is_none() && !m.polling) else { return };
        let (this, id) = (self.clone(), id.clone());
        m.timer = Some(
            tokio::spawn(async move {
                tokio::time::sleep(delay).await;
                this.poll(id).await;
            })
            .abort_handle(),
        );
    }

    async fn poll(self: Arc<Self>, id: SessionId) {
        {
            let mut mems = self.lock();
            let Some(m) = mems.get_mut(&id) else { return };
            m.timer = None;
            m.polling = true;
        }
        let sample = self.sample(&id).await; // a failure is transient: next cycle retries
        {
            let mut mems = self.lock();
            let Some(m) = mems.get_mut(&id) else { return };
            m.polling = false;
            if let Some(s) = sample {
                self.add_sample(m, s);
            }
        }
        self.schedule(&id, self.poll_interval);
    }

    async fn sample(&self, id: &SessionId) -> Option<MemorySample> {
        let h = self.gateway.heap_usage(id).await.ok()?;
        Some(MemorySample { timestamp: now_ms(), heap_usage: h.usage, heap_capacity: h.capacity })
    }

    fn add_sample(&self, m: &mut Mem, s: MemorySample) {
        if let Some(e) = m.timeline.add_sample(s) {
            self.bus.publish(e);
        }
    }

    pub fn view(&self, id: &SessionId) -> MemoryView {
        let mems = self.lock();
        let Some(m) = mems.get(id) else { return MemoryView::default() };
        MemoryView { samples: m.timeline.samples(), gcs: m.timeline.gcs(), busy: m.busy, failure: m.failure.clone() }
    }

    /// Runs a full GC in the app, marks it on the timeline, then samples right away (SPEC-0006 CA-05).
    pub async fn force_gc(&self, id: &SessionId) {
        {
            let mut mems = self.lock();
            let Some(m) = mems.get_mut(id).filter(|m| m.connected && !m.busy) else { return };
            m.busy = true;
            m.failure = None;
        }
        let result = self.gateway.collect_garbage(id).await;
        let sample = if result.is_ok() { self.sample(id).await } else { None };
        let mut mems = self.lock();
        let Some(m) = mems.get_mut(id) else { return };
        if result.is_ok() {
            let gc = GcEvent { timestamp: now_ms(), reason: Some("manual".into()) };
            self.bus.publish(m.timeline.add_gc(gc));
        }
        if let Some(s) = sample {
            self.add_sample(m, s);
        }
        m.busy = false;
        m.failure = result.err();
    }
}

impl Mem {
    fn stop_timer(&mut self) {
        if let Some(t) = self.timer.take() {
            t.abort();
        }
    }
}
