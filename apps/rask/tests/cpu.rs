//! SPEC-0005 e SPEC-0047: CPU profiler e o período padrão, ponta a ponta contra um Metro falso.
mod support;

use rask::contexts::cpu_profiler::application::CpuProfilerService;
use rask::contexts::cpu_profiler::domain::{RecordingState, SamplingPeriod};
use rask::contexts::cpu_profiler::infrastructure::CdpCpuGateway;
use rask::contexts::session::application::{CdpChannels, SessionService};
use rask::shared_kernel::{EventBus, SessionId};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;
use support::{FakeMetro, wait_until};

struct Rig {
    metro: FakeMetro,
    sessions: Arc<SessionService>,
    cpu: Arc<CpuProfilerService>,
    id: SessionId,
}

/// `render` calls an anonymous function; three samples 200 µs apart.
fn profile() -> Value {
    json!({
        "startTime": 1000, "endTime": 1600,
        "nodes": [
            {"id": 1, "callFrame": {"functionName": "(root)", "url": "", "lineNumber": -1, "columnNumber": -1}, "children": [2]},
            {"id": 2, "callFrame": {"functionName": "render", "url": "http://localhost:8081/index.bundle", "lineNumber": 11, "columnNumber": 2}, "children": [3]},
            {"id": 3, "callFrame": {"functionName": "", "url": "http://localhost:8081/index.bundle", "lineNumber": 40, "columnNumber": 0}}
        ],
        "samples": [3, 3, 2],
        "timeDeltas": [200, 200, 200]
    })
}

async fn rig(max: Duration, profile: Value, sampling_interval: bool) -> Rig {
    rig_from(max, profile, sampling_interval, SamplingPeriod::default()).await
}

async fn rig_from(max: Duration, profile: Value, sampling_interval: bool, default: SamplingPeriod) -> Rig {
    let (metro, bus) = (FakeMetro::start().await, EventBus::default());
    metro.set_custom(move |m, _| match m {
        "Profiler.stop" => Some(Ok(json!({"profile": profile.clone()}))),
        "Profiler.setSamplingInterval" if !sampling_interval => Some(Err((-32601, "not supported".into()))),
        _ => None,
    });
    let sessions = support::sessions(&metro, &bus);
    let channels: Arc<dyn CdpChannels> = sessions.clone();
    let cpu = CpuProfilerService::new(Arc::new(CdpCpuGateway::new(channels)), bus, max, default);
    cpu.start();
    let id = support::connect(&metro, &sessions).await;
    Rig { metro, sessions, cpu, id }
}

async fn record(r: &Rig) {
    r.cpu.start_recording(&r.id);
    wait_until("started", || async { r.cpu.view(&r.id).elapsed.is_some() }).await;
}

#[tokio::test]
async fn spec_0005_ca_04_start_enables_applies_the_period_and_starts_in_order() {
    let r = rig(Duration::from_secs(60), profile(), true).await;
    r.cpu.set_period(&r.id, SamplingPeriod::High).unwrap();
    record(&r).await;
    let m = r.metro.methods();
    let at = |name: &str| m.iter().position(|x| x == name).unwrap();
    assert!(at("Profiler.enable") < at("Profiler.setSamplingInterval"));
    assert!(at("Profiler.setSamplingInterval") < at("Profiler.start"));
    assert_eq!(r.metro.calls_of("Profiler.setSamplingInterval")[0]["interval"], 50);
}

#[tokio::test]
async fn spec_0005_ca_05_stop_takes_the_profile_and_builds_the_trees() {
    let r = rig(Duration::from_secs(60), profile(), true).await;
    record(&r).await;
    r.cpu.stop_recording(&r.id).await;
    let v = r.cpu.view(&r.id);
    assert_eq!(v.state, RecordingState::Ready, "{:?}", v.failure);
    assert_eq!(r.metro.calls_of("Profiler.stop").len(), 1);
    let t = v.trees.unwrap();
    let names: Vec<_> = t.profile.functions.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["render", "(anonymous)"]);
    assert_eq!(t.top_down.find(&[0]).unwrap().total, 600);
    assert_eq!(t.top_down.find(&[0, 1]).unwrap().self_time, 400);
}

#[tokio::test]
async fn spec_0005_ca_06_a_profile_larger_than_16_mib_keeps_the_session() {
    let padding = "x".repeat(1_000);
    let mut nodes = vec![
        json!({"id": 1, "callFrame": {"functionName": "(root)", "url": ""}, "children": (2..20_002).collect::<Vec<_>>()}),
    ];
    nodes.extend((2..20_002).map(|i| {
        json!({"id": i, "callFrame": {"functionName": format!("f{i}_{padding}"), "url": "http://localhost:8081/index.bundle", "lineNumber": i, "columnNumber": 0}})
    }));
    let big = json!({"startTime": 0, "endTime": 100, "nodes": nodes, "samples": [2], "timeDeltas": [100]});
    assert!(big.to_string().len() > 16 << 20);
    let r = rig(Duration::from_secs(60), big, true).await;
    record(&r).await;
    r.cpu.stop_recording(&r.id).await;
    let v = r.cpu.view(&r.id);
    assert_eq!(v.state, RecordingState::Ready, "{:?}", v.failure);
    assert_eq!(v.trees.unwrap().profile.functions.len(), 20_000);
}

#[tokio::test]
async fn spec_0005_ca_07_period_cannot_change_while_recording() {
    let r = rig(Duration::from_secs(60), profile(), true).await;
    record(&r).await;
    assert!(r.cpu.set_period(&r.id, SamplingPeriod::Low).is_err());
    assert_eq!(r.cpu.view(&r.id).period, SamplingPeriod::Medium);
}

#[tokio::test]
async fn spec_0005_ca_08_disconnecting_during_recording_fails_it() {
    let r = rig(Duration::from_secs(60), profile(), true).await;
    record(&r).await;
    r.metro.set_pages(vec![]);
    wait_until("failed", || async { r.cpu.view(&r.id).state == RecordingState::Failed }).await;
    assert_eq!(r.cpu.view(&r.id).failure.as_deref(), Some("sessão desconectada"));
    assert!(r.sessions.current().active_id.is_none());
}

#[tokio::test]
async fn spec_0005_ca_09_recording_stops_by_itself_at_the_limit() {
    let r = rig(Duration::from_millis(150), profile(), true).await;
    record(&r).await;
    wait_until("auto stop", || async { r.cpu.view(&r.id).state == RecordingState::Ready }).await;
    assert_eq!(r.metro.calls_of("Profiler.stop").len(), 1);
}

#[tokio::test]
async fn spec_0005_ca_10_an_engine_without_a_sampling_interval_still_records() {
    let r = rig(Duration::from_secs(60), profile(), false).await;
    record(&r).await;
    r.cpu.stop_recording(&r.id).await;
    assert_eq!(r.cpu.view(&r.id).state, RecordingState::Ready);
}

#[tokio::test]
async fn spec_0047_ca_02_a_new_session_records_at_the_default_period() {
    let r = rig_from(Duration::from_secs(60), profile(), true, SamplingPeriod::High).await;
    assert_eq!(r.cpu.view(&r.id).period, SamplingPeriod::High);
    record(&r).await;
    assert_eq!(r.metro.calls_of("Profiler.setSamplingInterval")[0]["interval"], 50);
}

#[tokio::test]
async fn spec_0047_ca_03_a_new_default_reaches_only_sessions_that_come_later() {
    let r = rig(Duration::from_secs(60), profile(), true).await;
    assert_eq!(r.cpu.view(&r.id).period, SamplingPeriod::Medium);
    r.cpu.set_default_period(SamplingPeriod::Low);
    assert_eq!(r.cpu.view(&r.id).period, SamplingPeriod::Medium);
    r.metro.set_pages(vec![r.metro.page("p1", "App"), r.metro.page("p2", "Outro")]);
    wait_until("second session", || async {
        r.sessions
            .current()
            .sessions
            .iter()
            .filter(|s| s.status == rask::contexts::session::application::SessionStatus::Connected)
            .count()
            == 2
    })
    .await;
    let later = r.sessions.current().sessions.into_iter().find(|s| s.id != r.id).unwrap().id;
    wait_until("cpu of the later session", || async { r.cpu.view(&later).period == SamplingPeriod::Low }).await;
    assert_eq!(r.cpu.view(&r.id).period, SamplingPeriod::Medium);
}

#[tokio::test]
async fn spec_0047_ca_04_the_cpu_tab_selector_leaves_the_default_and_the_file_alone() {
    let dir = std::env::temp_dir().join(format!("rask-cpu-default-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("preferences.json");
    let content = r#"{"cpu": {"sampling_period": "low"}}"#;
    std::fs::write(&path, content).unwrap();
    let prefs = rask::shared_kernel::Preferences::new(path.clone());
    let default = rask::contexts::cpu_profiler::presentation::saved_period(Some(&prefs));
    let r = rig_from(Duration::from_secs(60), profile(), true, default).await;
    r.cpu.set_period(&r.id, SamplingPeriod::High).unwrap();
    assert_eq!(r.cpu.view(&r.id).period, SamplingPeriod::High);
    assert_eq!(r.cpu.default_period(), SamplingPeriod::Low);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), content);
    let _ = std::fs::remove_dir_all(&dir);
}
