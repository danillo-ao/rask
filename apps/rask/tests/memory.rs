//! SPEC-0006: monitor de memória, ponta a ponta contra um Metro falso.
mod support;

use rask::contexts::memory::application::MemoryService;
use rask::contexts::memory::infrastructure::CdpMemoryGateway;
use rask::contexts::session::application::CdpChannels;
use rask::contexts::session::application::SessionService;
use rask::shared_kernel::{EventBus, SessionId};
use serde_json::json;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use support::{FakeMetro, wait_until};

struct Rig {
    metro: FakeMetro,
    sessions: Arc<SessionService>,
    mem: Arc<MemoryService>,
    id: SessionId,
}

/// `fail_once`: the first `Runtime.getHeapUsage` fails.
async fn rig(fail_once: bool) -> Rig {
    let (metro, bus) = (FakeMetro::start().await, EventBus::default());
    let failed = AtomicBool::new(!fail_once);
    metro.set_custom(move |m, _| match m {
        "Runtime.getHeapUsage" if !failed.swap(true, Ordering::SeqCst) => Some(Err((-32000, "busy".into()))),
        "Runtime.getHeapUsage" => Some(Ok(json!({"usedSize": 100.0, "totalSize": 200}))),
        _ => None,
    });
    let sessions = support::sessions(&metro, &bus);
    let channels: Arc<dyn CdpChannels> = sessions.clone();
    let mem = MemoryService::new(Arc::new(CdpMemoryGateway::new(channels)), bus, Duration::from_millis(30));
    mem.start();
    let id = support::connect(&metro, &sessions).await;
    Rig { metro, sessions, mem, id }
}

#[tokio::test]
async fn spec_0006_ca_01_connected_session_gets_a_sample_every_cycle() {
    let r = rig(false).await;
    wait_until("samples", || async { r.mem.view(&r.id).samples.len() >= 3 }).await;
    let s = &r.mem.view(&r.id).samples;
    assert_eq!((s[0].heap_usage, s[0].heap_capacity), (100, 200));
    assert!(s.windows(2).all(|w| w[0].timestamp < w[1].timestamp));
}

#[tokio::test]
async fn spec_0006_ca_04_a_failed_reading_is_skipped_and_the_next_cycle_retries() {
    let r = rig(true).await;
    wait_until("a sample after the failure", || async { !r.mem.view(&r.id).samples.is_empty() }).await;
    assert!(r.metro.calls_of("Runtime.getHeapUsage").len() >= 2);
    assert!(r.mem.view(&r.id).failure.is_none());
}

#[tokio::test]
async fn spec_0006_ca_05_force_gc_collects_marks_it_and_samples_right_away() {
    let r = rig(false).await;
    wait_until("first sample", || async { !r.mem.view(&r.id).samples.is_empty() }).await;
    let before = r.metro.calls_of("Runtime.getHeapUsage").len();
    r.mem.force_gc(&r.id).await;
    assert_eq!(r.metro.calls_of("HeapProfiler.collectGarbage").len(), 1);
    let v = r.mem.view(&r.id);
    assert_eq!((v.gcs.len(), v.gcs[0].reason.as_deref()), (1, Some("manual")));
    assert!(r.metro.calls_of("Runtime.getHeapUsage").len() > before);
}

#[tokio::test]
async fn spec_0006_ca_06_no_heap_snapshot_is_ever_requested() {
    let r = rig(false).await;
    r.mem.force_gc(&r.id).await;
    wait_until("samples", || async { r.mem.view(&r.id).samples.len() >= 2 }).await;
    assert!(r.metro.methods().iter().all(|m| !m.starts_with("HeapProfiler.") || m == "HeapProfiler.collectGarbage"));
}

#[tokio::test]
async fn spec_0006_ca_07_sampling_stops_when_the_session_disconnects() {
    let r = rig(false).await;
    wait_until("samples", || async { !r.mem.view(&r.id).samples.is_empty() }).await;
    r.metro.set_pages(vec![]);
    wait_until("disconnected", || async { r.sessions.current().active_id.is_none() }).await;
    tokio::time::sleep(Duration::from_millis(60)).await;
    let calls = r.metro.calls_of("Runtime.getHeapUsage").len();
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(r.metro.calls_of("Runtime.getHeapUsage").len(), calls);
}
