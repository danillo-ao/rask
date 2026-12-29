//! SPEC-0001, SPEC-0002, SPEC-0026, SPEC-0041, SPEC-0043 e SPEC-0044: descoberta pelo Metro, porta do Metro e
//! anexação por CDP, contra um Metro falso.
mod support;

use rask::contexts::session::application::{MetroStatus, SessionService, SessionStatus, SessionView};
use rask::contexts::session::infrastructure::{FORBIDDEN_CDP_METHODS, MethodObserver};
use rask::shared_kernel::EventBus;
use serde_json::json;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use support::{FakeMetro, wait_until};

struct Rig {
    svc: Arc<SessionService>,
}

fn rig(metro: &FakeMetro, timeout: Duration, observer: Option<MethodObserver>) -> Rig {
    let svc = SessionService::new(
        Arc::new(metro.client(observer)),
        EventBus::default(),
        timeout,
        Duration::from_millis(20),
        metro.metro_port(),
    );
    svc.start();
    Rig { svc }
}

impl Rig {
    /// The newest session opened for `page`.
    fn of(&self, page: &str) -> Option<SessionView> {
        self.svc.current().sessions.into_iter().rev().find(|s| s.id.0.starts_with(&format!("{page}#")))
    }

    async fn wait_status(&self, page: &str, want: SessionStatus) {
        wait_until(&format!("{page} -> {want:?}"), || async { self.of(page).is_some_and(|s| s.status == want) }).await;
    }
}

#[tokio::test]
async fn spec_0001_ca_01_a_listed_page_connects_and_becomes_active() {
    let metro = FakeMetro::start().await;
    metro.set_pages(vec![metro.page("p1", "Pedidos")]);
    let r = rig(&metro, Duration::from_secs(5), None);
    r.wait_status("p1", SessionStatus::Connected).await;
    let snap = r.svc.current();
    let s = r.of("p1").unwrap();
    assert_eq!((s.name.as_str(), snap.active_id.as_ref()), ("Pedidos", Some(&s.id)));
    assert_eq!(snap.metro, MetroStatus::Reachable);
}

#[tokio::test]
async fn spec_0001_ca_03_unreachable_metro_is_reported_and_keeps_the_sessions() {
    let metro = FakeMetro::start().await;
    metro.set_pages(vec![metro.page("p1", "App")]);
    let r = rig(&metro, Duration::from_secs(5), None);
    r.wait_status("p1", SessionStatus::Connected).await;
    metro.state.lock().unwrap().listing = false;
    wait_until("unreachable", || async { r.svc.current().metro == MetroStatus::Unreachable }).await;
    assert_eq!(r.of("p1").unwrap().status, SessionStatus::Connected);
    let nobody = FakeMetro::start().await;
    nobody.state.lock().unwrap().listing = false;
    let r = rig(&nobody, Duration::from_secs(5), None);
    wait_until("unreachable", || async { r.svc.current().metro == MetroStatus::Unreachable }).await;
    assert!(r.svc.current().sessions.is_empty());
}

#[tokio::test]
async fn spec_0001_ca_04_a_page_leaving_the_list_disconnects() {
    let metro = FakeMetro::start().await;
    metro.set_pages(vec![metro.page("p1", "App")]);
    let r = rig(&metro, Duration::from_secs(5), None);
    r.wait_status("p1", SessionStatus::Connected).await;
    metro.set_pages(vec![]);
    r.wait_status("p1", SessionStatus::Disconnected).await;
    assert_eq!(r.svc.current().active_id, None);
}

#[tokio::test]
async fn spec_0001_ca_06_a_page_that_comes_back_opens_a_new_session() {
    let metro = FakeMetro::start().await;
    metro.set_pages(vec![metro.page("p1", "App")]);
    let r = rig(&metro, Duration::from_secs(5), None);
    r.wait_status("p1", SessionStatus::Connected).await;
    let first = r.of("p1").unwrap().id;
    metro.set_pages(vec![]);
    r.wait_status("p1", SessionStatus::Disconnected).await;
    metro.set_pages(vec![metro.page("p1", "App")]);
    r.wait_status("p1", SessionStatus::Connected).await;
    let sessions = r.svc.current().sessions;
    assert_eq!(sessions.len(), 2);
    assert_ne!(r.of("p1").unwrap().id, first);
    assert_eq!(sessions[0].status, SessionStatus::Disconnected);
}

/// A page that takes one debugger at a time (React Native below 0.85).
fn single(metro: &FakeMetro, id: &str) -> serde_json::Value {
    let mut page = metro.page(id, "App");
    page["reactNative"]["capabilities"]["supportsMultipleDebuggers"] = json!(false);
    page
}

fn sockets(metro: &FakeMetro) -> usize {
    metro.state.lock().unwrap().origins.len()
}

// Replaces SPEC-0001 CA-07: such a page no longer fails, it waits for the user.
#[tokio::test]
async fn spec_0041_ca_01_a_single_debugger_page_awaits_consent_without_connecting() {
    let metro = FakeMetro::start().await;
    metro.set_pages(vec![single(&metro, "p1")]);
    let r = rig(&metro, Duration::from_secs(5), None);
    r.wait_status("p1", SessionStatus::AwaitingConsent).await;
    assert_eq!(r.of("p1").unwrap().failure_reason, None);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(sockets(&metro), 0, "no socket before consent");
    assert_eq!(r.svc.current().sessions.len(), 1, "one waiting session while listed");
    assert_eq!(r.svc.current().active_id, None, "waiting is not connected");
}

#[tokio::test]
async fn spec_0041_ca_02_a_single_debugger_page_on_a_remote_host_fails() {
    let metro = FakeMetro::start().await;
    let mut page = single(&metro, "p1");
    page["webSocketDebuggerUrl"] = json!("ws://192.168.0.10:8081/inspector/debug?device=d&page=p1");
    metro.set_pages(vec![page]);
    let r = rig(&metro, Duration::from_secs(5), None);
    r.wait_status("p1", SessionStatus::Failed).await;
    assert_eq!(r.of("p1").unwrap().failure_reason.as_deref(), Some("host não local"));
}

#[tokio::test]
async fn spec_0041_ca_03_consent_connects_with_a_local_origin() {
    let metro = FakeMetro::start().await;
    metro.set_pages(vec![single(&metro, "p1")]);
    let r = rig(&metro, Duration::from_secs(5), None);
    r.wait_status("p1", SessionStatus::AwaitingConsent).await;
    r.svc.consent(&r.of("p1").unwrap().id);
    r.wait_status("p1", SessionStatus::Connected).await;
    let origins = metro.state.lock().unwrap().origins.clone();
    assert_eq!(origins, [Some(format!("http://127.0.0.1:{}", metro.port))]);
    assert_eq!(r.svc.current().active_id, Some(r.of("p1").unwrap().id));
}

#[tokio::test]
async fn spec_0041_ca_04_after_another_debugger_takes_over_it_waits_again() {
    let metro = FakeMetro::start().await;
    metro.set_pages(vec![single(&metro, "p1")]);
    let r = rig(&metro, Duration::from_secs(5), None);
    r.wait_status("p1", SessionStatus::AwaitingConsent).await;
    let first = r.of("p1").unwrap().id;
    r.svc.consent(&first);
    r.wait_status("p1", SessionStatus::Connected).await;
    metro.close_connections(); // what Metro does when the developer opens React Native DevTools
    wait_until("a new waiting session", || async {
        r.of("p1").is_some_and(|s| s.id != first && s.status == SessionStatus::AwaitingConsent)
    })
    .await;
    assert_eq!(r.svc.current().sessions[0].status, SessionStatus::Disconnected);
    tokio::time::sleep(Duration::from_millis(100)).await; // five list reads at 20 ms
    assert_eq!(sockets(&metro), 1, "no reconnection without another click");
    assert_eq!(r.of("p1").unwrap().status, SessionStatus::AwaitingConsent);
}

#[tokio::test]
async fn spec_0041_ca_05_a_waiting_page_leaving_the_list_disconnects() {
    let metro = FakeMetro::start().await;
    metro.set_pages(vec![single(&metro, "p1")]);
    let r = rig(&metro, Duration::from_secs(5), None);
    r.wait_status("p1", SessionStatus::AwaitingConsent).await;
    metro.set_pages(vec![]);
    r.wait_status("p1", SessionStatus::Disconnected).await;
    assert_eq!(sockets(&metro), 0);
}

#[tokio::test]
async fn spec_0041_ca_06_consent_on_a_connected_session_opens_nothing() {
    let metro = FakeMetro::start().await;
    metro.set_pages(vec![metro.page("p1", "App")]);
    let r = rig(&metro, Duration::from_secs(5), None);
    r.wait_status("p1", SessionStatus::Connected).await;
    r.svc.consent(&r.of("p1").unwrap().id);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!((sockets(&metro), r.of("p1").unwrap().status), (1, SessionStatus::Connected));
}

#[tokio::test]
async fn spec_0041_ca_08_no_forbidden_method_in_a_consented_cycle() {
    let metro = FakeMetro::start().await;
    metro.set_pages(vec![single(&metro, "p1")]);
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let s2 = seen.clone();
    let r = rig(&metro, Duration::from_secs(5), Some(Arc::new(move |m: &str| s2.lock().unwrap().push(m.into()))));
    r.wait_status("p1", SessionStatus::AwaitingConsent).await;
    r.svc.consent(&r.of("p1").unwrap().id);
    r.wait_status("p1", SessionStatus::Connected).await;
    wait_until("metadata", || async { r.of("p1").unwrap().target.react_native_version.is_some() }).await;
    metro.set_pages(vec![]);
    r.wait_status("p1", SessionStatus::Disconnected).await;
    for m in metro.methods().iter().chain(seen.lock().unwrap().iter()) {
        assert!(!FORBIDDEN_CDP_METHODS.contains(&m.as_str()), "forbidden method sent: {m}");
    }
    assert!(!seen.lock().unwrap().is_empty());
}

/// The "UI" runtime react-native-worklets registers next to the app's main page.
fn ui_runtime(metro: &FakeMetro, id: &str) -> serde_json::Value {
    let mut page = metro.page(id, "App");
    page["description"] = json!("UI [C++ connection]");
    page["reactNative"]["capabilities"] = json!({"nativePageReloads": false});
    page
}

#[tokio::test]
async fn spec_0043_ca_03_a_single_debugger_app_with_a_ui_runtime_waits_once() {
    let metro = FakeMetro::start().await;
    metro.set_pages(vec![single(&metro, "p1"), ui_runtime(&metro, "p2")]);
    let r = rig(&metro, Duration::from_secs(5), None);
    r.wait_status("p1", SessionStatus::AwaitingConsent).await;
    tokio::time::sleep(Duration::from_millis(80)).await; // four list reads at 20 ms
    let sessions = r.svc.current().sessions;
    assert_eq!(sessions.len(), 1, "only the main page: {sessions:?}");
    assert!(r.of("p2").is_none());
    assert_eq!(sockets(&metro), 0);
}

#[tokio::test]
async fn spec_0043_ca_04_only_the_main_page_connects() {
    let metro = FakeMetro::start().await;
    metro.set_pages(vec![metro.page("p1", "App"), ui_runtime(&metro, "p2")]);
    let r = rig(&metro, Duration::from_secs(5), None);
    r.wait_status("p1", SessionStatus::Connected).await;
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert_eq!(r.svc.current().sessions.len(), 1);
    assert!(r.of("p2").is_none());
    assert_eq!(sockets(&metro), 1, "no socket for the UI runtime");
}

#[tokio::test]
async fn spec_0002_ca_03_the_socket_opens_with_a_local_origin() {
    let metro = FakeMetro::start().await;
    metro.set_pages(vec![metro.page("p1", "App")]);
    let r = rig(&metro, Duration::from_secs(5), None);
    r.wait_status("p1", SessionStatus::Connected).await;
    let origins = metro.state.lock().unwrap().origins.clone();
    assert_eq!(origins, [Some(format!("http://127.0.0.1:{}", metro.port))]);
}

#[tokio::test]
async fn spec_0002_ca_05_handshake_timeout_fails_the_session() {
    let metro = FakeMetro::start().await;
    metro.state.lock().unwrap().stall_upgrades = true;
    metro.set_pages(vec![metro.page("p1", "App")]);
    let r = rig(&metro, Duration::from_millis(300), None);
    r.wait_status("p1", SessionStatus::Failed).await;
    assert!(r.of("p1").unwrap().failure_reason.unwrap().starts_with("tempo esgotado"));
}

#[tokio::test]
async fn spec_0002_ca_08_remote_socket_drop_disconnects() {
    let metro = FakeMetro::start().await;
    metro.set_pages(vec![metro.page("p1", "App")]);
    let r = rig(&metro, Duration::from_secs(5), None);
    r.wait_status("p1", SessionStatus::Connected).await;
    metro.close_connections();
    wait_until("disconnected", || async { r.svc.current().sessions[0].status == SessionStatus::Disconnected }).await;
}

#[tokio::test]
async fn spec_0002_ca_10_no_forbidden_method_in_a_full_cycle() {
    let metro = FakeMetro::start().await;
    metro.set_pages(vec![metro.page("p1", "App")]);
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let s2 = seen.clone();
    let r = rig(&metro, Duration::from_secs(5), Some(Arc::new(move |m: &str| s2.lock().unwrap().push(m.into()))));
    r.wait_status("p1", SessionStatus::Connected).await;
    wait_until("metadata", || async { r.of("p1").unwrap().target.react_native_version.is_some() }).await;
    metro.set_pages(vec![]);
    r.wait_status("p1", SessionStatus::Disconnected).await;
    for m in metro.methods().iter().chain(seen.lock().unwrap().iter()) {
        assert!(!FORBIDDEN_CDP_METHODS.contains(&m.as_str()), "forbidden method sent: {m}");
    }
    assert!(!seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn spec_0002_ca_11_another_session_becomes_active_when_the_active_one_disconnects() {
    let metro = FakeMetro::start().await;
    metro.set_pages(vec![metro.page("p1", "Um")]);
    let r = rig(&metro, Duration::from_secs(5), None);
    r.wait_status("p1", SessionStatus::Connected).await;
    metro.set_pages(vec![metro.page("p1", "Um"), metro.page("p2", "Dois")]);
    r.wait_status("p2", SessionStatus::Connected).await;
    assert_eq!(r.svc.current().active_id, Some(r.of("p1").unwrap().id));
    metro.set_pages(vec![metro.page("p2", "Dois")]);
    r.wait_status("p1", SessionStatus::Disconnected).await;
    assert_eq!(r.svc.current().active_id, Some(r.of("p2").unwrap().id));
}

#[tokio::test]
async fn spec_0002_ca_12_only_the_ten_most_recent_disconnected_sessions_stay() {
    let metro = FakeMetro::start().await;
    let r = rig(&metro, Duration::from_secs(5), None);
    for i in 0..11 {
        let page = format!("p{i}");
        metro.set_pages(vec![metro.page(&page, &page)]);
        r.wait_status(&page, SessionStatus::Connected).await;
        metro.set_pages(vec![]);
        r.wait_status(&page, SessionStatus::Disconnected).await;
    }
    let names: Vec<_> = r.svc.current().sessions.iter().map(|s| s.name.clone()).collect();
    assert_eq!(names.len(), 10);
    assert_eq!(names.first().map(String::as_str), Some("p1"));
}

#[tokio::test]
async fn spec_0026_ca_03_platform_and_version_come_from_the_app_metadata() {
    let metro = FakeMetro::start().await;
    metro.state.lock().unwrap().metadata = Some(json!({
        "platform": "ios", "reactNativeVersion": {"major": 0, "minor": 85, "patch": 0, "prerelease": "rc.2"}
    }));
    metro.set_pages(vec![metro.page("p1", "App")]);
    let r = rig(&metro, Duration::from_secs(5), None);
    wait_until("metadata", || async { r.of("p1").is_some_and(|s| s.target.react_native_version.is_some()) }).await;
    let t = r.of("p1").unwrap().target;
    assert_eq!((t.platform.as_deref(), t.react_native_version.as_deref()), (Some("ios"), Some("0.85.0-rc.2")));
    assert_eq!((t.device_name.as_deref(), t.app_id.as_deref()), (Some("Pixel 8"), Some("com.example.app")));
}

#[tokio::test]
async fn spec_0026_ca_05_without_metadata_the_versions_stay_absent_silently() {
    let metro = FakeMetro::start().await;
    metro.state.lock().unwrap().metadata = None;
    metro.set_pages(vec![metro.page("p1", "App")]);
    let r = rig(&metro, Duration::from_secs(5), None);
    r.wait_status("p1", SessionStatus::Connected).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let s = r.of("p1").unwrap();
    assert_eq!(
        (s.target.react_native_version.as_ref(), s.failure_reason.as_ref(), s.status),
        (None, None, SessionStatus::Connected)
    );
}

#[tokio::test]
async fn spec_0044_ca_02_the_list_is_read_on_the_port_given_at_opening() {
    let metro = FakeMetro::start().await;
    metro.set_pages(vec![metro.page("p1", "App")]);
    let r = rig(&metro, Duration::from_secs(5), None);
    assert_eq!(r.svc.current().port, metro.metro_port());
    r.wait_status("p1", SessionStatus::Connected).await;
}

#[tokio::test]
async fn spec_0044_ca_03_a_new_port_resets_the_status_and_is_read_next() {
    let (old, new) = (FakeMetro::start().await, FakeMetro::start().await);
    new.set_pages(vec![new.page("n1", "Nova")]);
    let r = rig(&old, Duration::from_secs(5), None);
    wait_until("old metro answers", || async { r.svc.current().metro == MetroStatus::Reachable }).await;
    assert!(r.svc.set_port(new.metro_port()));
    let snap = r.svc.current();
    assert_eq!((snap.metro, snap.port), (MetroStatus::Unknown, new.metro_port()));
    r.wait_status("n1", SessionStatus::Connected).await;
    assert_eq!(r.svc.current().metro, MetroStatus::Reachable);
}

#[tokio::test]
async fn spec_0044_ca_04_a_new_port_ends_the_live_sessions_and_the_same_port_changes_nothing() {
    let metro = FakeMetro::start().await;
    metro.set_pages(vec![metro.page("p1", "App"), single(&metro, "p2")]);
    let r = rig(&metro, Duration::from_secs(5), None);
    r.wait_status("p1", SessionStatus::Connected).await;
    r.wait_status("p2", SessionStatus::AwaitingConsent).await;
    assert!(!r.svc.set_port(metro.metro_port()), "the port in force is no change");
    assert_eq!(r.of("p1").unwrap().status, SessionStatus::Connected);
    assert_eq!(r.of("p2").unwrap().status, SessionStatus::AwaitingConsent);
    let nobody = FakeMetro::start().await;
    nobody.state.lock().unwrap().listing = false;
    assert!(r.svc.set_port(nobody.metro_port()));
    assert_eq!(r.of("p1").unwrap().status, SessionStatus::Disconnected);
    assert_eq!(r.of("p2").unwrap().status, SessionStatus::Disconnected);
}

#[tokio::test]
async fn spec_0044_ca_05_a_page_id_of_the_old_port_never_passes_for_the_new_one() {
    let (old, new) = (FakeMetro::start().await, FakeMetro::start().await);
    old.set_pages(vec![old.page("1", "Antigo")]);
    new.set_pages(vec![new.page("1", "Novo")]);
    let r = rig(&old, Duration::from_secs(5), None);
    r.wait_status("1", SessionStatus::Connected).await;
    let first = r.of("1").unwrap().id;
    assert!(r.svc.set_port(new.metro_port()));
    wait_until("a new session for the new page", || async {
        r.of("1").is_some_and(|s| s.id != first && s.status == SessionStatus::Connected)
    })
    .await;
    let sessions = r.svc.current().sessions;
    let old_session = sessions.iter().find(|s| s.id == first).unwrap();
    assert_eq!(old_session.status, SessionStatus::Disconnected);
    assert_eq!(r.of("1").unwrap().name, "Novo");
    assert_eq!(sockets(&new), 1, "the new session talks to the Metro on the new port");
}
