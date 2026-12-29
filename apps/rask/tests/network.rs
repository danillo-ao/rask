//! SPEC-0004, SPEC-0027, SPEC-0028 e SPEC-0042: inspetor de rede, ponta a ponta contra um Metro falso.
mod support;

use rask::contexts::network::application::{
    HarExport, NetworkAvailability, NetworkFilter, NetworkService, StatusClass,
};
use rask::contexts::network::domain::{BodyKind, CaptureSource, TransactionStatus, render_body};
use rask::contexts::network::infrastructure::{BINDING, CdpNetworkGateway, HookTiming};
use rask::contexts::session::application::{CdpChannels, SessionService, SessionStatus};
use rask::contexts::session::infrastructure::{FORBIDDEN_CDP_METHODS, MethodObserver};
use rask::shared_kernel::{AtomicFile, EventBus, SessionId};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use support::{FakeMetro, wait_until};

type Answer = Result<Value, (i64, String)>;

struct Rig {
    metro: FakeMetro,
    sessions: Arc<SessionService>,
    net: Arc<NetworkService>,
    id: SessionId,
}

/// Lease renewed every 40 ms in these tests.
const RENEW_EVERY: Duration = Duration::from_millis(40);

/// `network`: whether the app answers `Network.enable` (React Native 0.83+). `app` answers first,
/// for the calls a test cares about; `observer` sees every method that goes through the channel.
async fn rig_on(
    network: bool,
    app: impl Fn(&str, &Value) -> Option<Answer> + Send + Sync + 'static,
    observer: Option<MethodObserver>,
) -> Rig {
    let (metro, bus) = (FakeMetro::start().await, EventBus::default());
    metro.set_custom(move |m, p| {
        app(m, p).or_else(|| match m {
            "Network.enable" if !network => Some(Err((-32601, "'Network.enable' wasn't found".into()))),
            "Network.getResponseBody" => Some(Ok(json!({"body": format!("{{\"id\":\"{}\"}}", p["requestId"].as_str().unwrap_or("")), "base64Encoded": false}))),
            "Network.getRequestPostData" => Some(Err((-32000, "No post data".into()))),
            _ => None,
        })
    });
    let sessions = SessionService::new(
        Arc::new(metro.client(observer)),
        bus.clone(),
        Duration::from_secs(5),
        Duration::from_millis(20),
        metro.metro_port(),
    );
    let channels: Arc<dyn CdpChannels> = sessions.clone();
    let timing = HookTiming { renew_every: RENEW_EVERY, ..HookTiming::default() };
    let net = NetworkService::new(
        Arc::new(CdpNetworkGateway::new(channels).with_hook_timing(timing)),
        Arc::new(AtomicFile),
        bus,
        Duration::from_millis(30),
    );
    net.start();
    let id = support::connect(&metro, &sessions).await;
    wait_until("Network.enable", || async { !metro.calls_of("Network.enable").is_empty() }).await;
    Rig { metro, sessions, net, id }
}

async fn rig_with(network: bool) -> Rig {
    rig_on(network, |_, _| None, None).await
}

async fn rig() -> Rig {
    rig_with(true).await
}

impl Rig {
    /// `requestWillBeSent` at `t` seconds of the app's clock.
    fn sent(&self, id: &str, t: f64, method: &str) {
        self.metro.push_event(
            "Network.requestWillBeSent",
            json!({"requestId": id, "timestamp": t, "wallTime": 1_700_000_000.0 + t, "type": "Fetch",
                "request": {"url": format!("https://api.test/{id}"), "method": method, "headers": {"Accept": "*/*"}}}),
        );
    }

    fn answered(&self, id: &str, t: f64, status: i64) {
        self.metro.push_event(
            "Network.responseReceived",
            json!({"requestId": id, "timestamp": t, "type": "Fetch", "response": {
                "url": format!("https://api.test/{id}"), "status": status, "statusText": "", "mimeType": "application/json",
                "headers": {"content-type": "application/json"}}}),
        );
        self.metro.push_event("Network.loadingFinished", json!({"requestId": id, "timestamp": t + 0.01}));
    }

    fn failed(&self, id: &str, t: f64, text: &str) {
        self.metro.push_event(
            "Network.loadingFailed",
            json!({"requestId": id, "timestamp": t, "type": "Fetch", "errorText": text, "canceled": false}),
        );
    }

    async fn wait_rows(&self, n: usize) {
        wait_until(&format!("{n} rows"), || async { self.net.view(&self.id).transactions.len() == n }).await;
    }
}

#[tokio::test]
async fn spec_0004_ca_01_network_is_enabled_when_the_session_connects() {
    let r = rig().await;
    assert_eq!(r.metro.calls_of("Network.enable").len(), 1);
    wait_until("available", || async { r.net.view(&r.id).availability == NetworkAvailability::Available }).await;
}

#[tokio::test]
async fn spec_0004_ca_02_a_pending_transaction_is_updated_in_place_once_it_completes() {
    let r = rig().await;
    r.sent("1", 1.0, "GET");
    wait_until("pending", || async {
        r.net.view(&r.id).transactions.first().is_some_and(|t| t.status == TransactionStatus::Pending)
    })
    .await;
    r.answered("1", 1.5, 200);
    wait_until("completed", || async {
        r.net.view(&r.id).transactions.first().is_some_and(|t| t.status == TransactionStatus::Completed)
    })
    .await;
    let v = r.net.view(&r.id);
    assert_eq!(
        (v.transactions.len(), v.transactions[0].status_code, v.transactions[0].method.as_str()),
        (1, Some(200), "GET")
    );
}

#[tokio::test]
async fn spec_0004_ca_03_selecting_loads_the_response_body() {
    let r = rig().await;
    r.sent("7", 1.0, "POST");
    r.answered("7", 1.2, 201);
    r.wait_rows(1).await;
    wait_until("completed", || async { r.net.view(&r.id).transactions[0].status == TransactionStatus::Completed })
        .await;
    let key = r.net.view(&r.id).transactions[0].key.clone();
    r.net.select(&r.id, Some(key)).await;
    let t = r.net.view(&r.id).selected.unwrap();
    assert!(t.detail_loaded);
    assert_eq!(render_body(t.response_body.as_ref().unwrap(), BodyKind::Json).unwrap(), "{\n  \"id\": \"7\"\n}");
    assert_eq!(r.metro.calls_of("Network.getResponseBody")[0]["requestId"], "7");
}

#[tokio::test]
async fn spec_0004_ca_04_a_request_that_never_got_a_response_fails_with_the_error() {
    let r = rig().await;
    r.sent("1", 1.0, "GET");
    r.failed("1", 1.3, "Network request failed");
    wait_until("failed", || async {
        r.net.view(&r.id).transactions.first().is_some_and(|t| t.status == TransactionStatus::Failed)
    })
    .await;
    assert_eq!(r.net.view(&r.id).transactions[0].error.as_deref(), Some("Network request failed"));
    r.net.set_filter(&r.id, NetworkFilter { status_classes: [StatusClass::Failed].into(), ..Default::default() });
    assert_eq!(r.net.view(&r.id).transactions.len(), 1);
}

#[tokio::test]
async fn spec_0004_ca_08_a_paused_capture_shows_nothing_new_until_resumed() {
    let r = rig().await;
    r.sent("1", 1.0, "GET");
    r.wait_rows(1).await;
    r.net.set_recording(&r.id, false);
    tokio::time::sleep(Duration::from_millis(80)).await; // lets a cycle already in flight finish
    r.sent("2", 2.0, "GET");
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(r.net.view(&r.id).transactions.len(), 1);
    r.net.set_recording(&r.id, true);
    r.wait_rows(2).await;
}

#[tokio::test]
async fn spec_0004_ca_10_unavailable_when_the_app_has_no_network_domain() {
    let r = rig_with(false).await;
    wait_until("unavailable", || async { r.net.view(&r.id).availability == NetworkAvailability::Unavailable }).await;
}

// --- SPEC-0027: exportar HAR ---

fn export_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("rask-har-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[tokio::test]
async fn spec_0027_ca_01_exports_the_filtered_transactions_in_start_order_with_their_details() {
    let r = rig().await;
    for (id, t, status) in [("3", 3.0, 200), ("1", 1.0, 200), ("2", 2.0, 404)] {
        r.sent(id, t, "GET");
        r.answered(id, t + 0.1, status);
    }
    r.wait_rows(3).await;
    wait_until("all completed", || async {
        r.net.view(&r.id).transactions.iter().all(|t| t.status == TransactionStatus::Completed)
    })
    .await;
    let path = export_dir("ok").join("out.har");
    r.net.export_har(&r.id, path.clone()).await;
    let har: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(har["log"]["version"], "1.2");
    let entries = har["log"]["entries"].as_array().unwrap();
    let statuses: Vec<i64> = entries.iter().map(|e| e["response"]["status"].as_i64().unwrap()).collect();
    assert_eq!(statuses, [200, 404, 200]);
    assert_eq!(entries[0]["response"]["content"]["text"], r#"{"id":"1"}"#);
    assert_eq!(r.metro.calls_of("Network.getResponseBody").len(), 3);
    assert!(matches!(r.net.view(&r.id).har_export, Some(HarExport::Done { count: 3, .. })));
}

#[tokio::test]
async fn spec_0027_ca_05_a_failed_write_leaves_no_partial_file() {
    let r = rig().await;
    r.sent("1", 1.0, "GET");
    r.answered("1", 1.1, 200);
    r.wait_rows(1).await;
    let dir = export_dir("fail");
    let path = dir.join("missing-dir").join("out.har");
    r.net.export_har(&r.id, path.clone()).await;
    assert!(matches!(r.net.view(&r.id).har_export, Some(HarExport::Failed(_))));
    assert!(!path.exists());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "nothing left behind");
}

#[tokio::test]
async fn spec_0028_ca_01_the_view_counts_errors_over_the_whole_capture() {
    let r = rig().await;
    for (id, status) in [("1", 200), ("2", 404), ("3", 500)] {
        r.sent(id, 1.0, "GET");
        r.answered(id, 1.1, status);
    }
    wait_until("three", || async { r.net.view(&r.id).summary.errors == 2 }).await;
    r.net.set_filter(&r.id, NetworkFilter { only_errors: true, ..Default::default() });
    let v = r.net.view(&r.id);
    assert_eq!((v.summary.errors, v.transactions.len()), (2, 2));
}

fn tx(
    id: &str,
    method: &str,
    dur: i64,
    code: Option<i64>,
    error: Option<&str>,
) -> rask::contexts::network::domain::HttpTransaction {
    use rask::contexts::network::domain::{HttpRecord, HttpTransaction};
    let r = HttpRecord {
        id: id.into(),
        method: method.into(),
        uri: format!("https://api.test/{id}"),
        start_time: 0,
        end_time: Some(dur),
        status_code: code,
        error: error.map(Into::into),
        ..Default::default()
    };
    HttpTransaction::from_record(0, &r, None, false)
}

#[test]
fn spec_0028_ca_02_only_errors_combines_with_the_method_filter() {
    let all = [
        tx("ok", "GET", 10, Some(200), None),
        tx("nf", "GET", 10, Some(404), None),
        tx("se", "POST", 10, Some(500), None),
        tx("fl", "GET", 10, None, Some("boom")),
    ];
    let shown = |f: &NetworkFilter| all.iter().filter(|t| f.matches(t)).map(|t| t.id.as_str()).collect::<Vec<_>>();
    let mut f = NetworkFilter { only_errors: true, ..Default::default() };
    assert_eq!(shown(&f), ["nf", "se", "fl"]);
    f.methods.insert("GET".into());
    assert_eq!(shown(&f), ["nf", "fl"]);
}

#[test]
fn spec_0028_ca_03_only_slow_keeps_transactions_over_one_second() {
    let all = [tx("fast", "GET", 1_000_000, Some(200), None), tx("slow", "GET", 1_500_000, Some(500), None)];
    let f = NetworkFilter { only_slow: true, ..Default::default() };
    assert_eq!(all.iter().filter(|t| f.matches(t)).map(|t| t.id.as_str()).collect::<Vec<_>>(), ["slow"]);
    let both = NetworkFilter { only_slow: true, only_errors: true, ..Default::default() };
    assert!(both.matches(&all[1]) && !both.matches(&all[0]));
}

// --- SPEC-0042: gancho de XMLHttpRequest ---

/// An app below React Native 0.83: no `Network`, but bindings and `Runtime.evaluate`.
fn hook_app(m: &str, p: &Value) -> Option<Answer> {
    match m {
        "Runtime.addBinding" => Some(Ok(json!({}))),
        "Runtime.evaluate" => {
            let value = if is_renewal(p) { "renewed" } else { "installed" };
            Some(Ok(json!({"result": {"type": "string", "value": value}})))
        }
        _ => None,
    }
}

fn is_renewal(p: &Value) -> bool {
    p["expression"].as_str().is_some_and(|e| e.starts_with("globalThis.__raskNetworkHook &&"))
}

async fn hook_rig() -> Rig {
    let r = rig_on(false, hook_app, None).await;
    r.wait_source(Some(CaptureSource::XhrHook)).await;
    r
}

impl Rig {
    async fn wait_source(&self, source: Option<CaptureSource>) {
        wait_until("source", || async {
            let v = self.net.view(&self.id);
            v.availability != NetworkAvailability::Checking && v.source == source
        })
        .await;
    }

    /// A `Runtime.bindingCalled` of the hook standing for `method`.
    fn report(&self, method: &str, params: Value) {
        let payload = json!({"method": method, "params": params}).to_string();
        self.metro
            .push_event("Runtime.bindingCalled", json!({"name": BINDING, "executionContextId": 1, "payload": payload}));
    }

    fn hook_sent(&self, id: &str, t: f64, method: &str) {
        self.report(
            "Network.requestWillBeSent",
            json!({"requestId": id, "timestamp": t, "wallTime": 1_700_000_000.0 + t,
                "request": {"url": format!("https://api.test/{id}"), "method": method, "headers": {"Authorization": "Bearer x"}}}),
        );
    }

    fn hook_answered(&self, id: &str, t: f64, status: i64, body: &str) {
        self.report(
            "Network.responseReceived",
            json!({"requestId": id, "timestamp": t, "response": {"status": status, "headers": {"content-type": "application/json"}}}),
        );
        self.report(
            "Network.loadingFinished",
            json!({"requestId": id, "timestamp": t + 0.01, "body": body, "base64Encoded": false, "bodySize": body.len()}),
        );
    }

    fn installs(&self) -> usize {
        self.metro.calls_of("Runtime.evaluate").iter().filter(|p| !is_renewal(p)).count()
    }

    fn renewals(&self) -> usize {
        self.metro.calls_of("Runtime.evaluate").iter().filter(|p| is_renewal(p)).count()
    }

    async fn disconnect(&self) {
        self.metro.set_pages(vec![]);
        wait_until("disconnected", || async {
            self.sessions.current().sessions.iter().all(|s| s.status == SessionStatus::Disconnected)
        })
        .await;
    }

    async fn first_with(&self, status: TransactionStatus) {
        wait_until("transaction", || async {
            self.net.view(&self.id).transactions.first().is_some_and(|t| t.status == status)
        })
        .await;
    }
}

#[tokio::test]
async fn spec_0042_ca_01_without_network_the_hook_is_installed() {
    let r = hook_rig().await;
    assert_eq!(r.metro.calls_of("Runtime.addBinding"), [json!({"name": "__raskNetwork"})]);
    let install = r.metro.calls_of("Runtime.evaluate").into_iter().find(|p| !is_renewal(p)).unwrap();
    assert!(install["expression"].as_str().unwrap().contains("XMLHttpRequest"));
    assert_eq!(install["returnByValue"], true);
    assert_eq!(r.net.view(&r.id).availability, NetworkAvailability::Available);
}

#[tokio::test]
async fn spec_0042_ca_02_with_network_the_hook_is_never_sent() {
    let r = rig().await;
    r.wait_source(Some(CaptureSource::Cdp)).await;
    tokio::time::sleep(RENEW_EVERY * 3).await;
    assert!(r.metro.calls_of("Runtime.addBinding").is_empty());
    assert!(r.metro.calls_of("Runtime.evaluate").is_empty());
}

#[tokio::test]
async fn spec_0042_ca_03_a_refused_hook_leaves_network_unavailable_for_the_session() {
    let refusals: [fn(&str, &Value) -> Option<Answer>; 3] = [
        |m, _| (m == "Runtime.addBinding").then(|| Err((-32601, "'Runtime.addBinding' wasn't found".into()))),
        |m, p| match m {
            "Runtime.evaluate" => {
                Some(Ok(json!({"result": {"type": "object"}, "exceptionDetails": {"text": "Uncaught"}})))
            }
            _ => hook_app(m, p),
        },
        |m, p| match m {
            "Runtime.evaluate" => Some(Ok(json!({"result": {"type": "string", "value": "no-xhr"}}))),
            _ => hook_app(m, p),
        },
    ];
    for refuse in refusals {
        let r = rig_on(false, refuse, None).await;
        r.wait_source(None).await;
        assert_eq!(r.net.view(&r.id).availability, NetworkAvailability::Unavailable);
        let before = r.metro.methods().len();
        tokio::time::sleep(RENEW_EVERY * 3).await;
        assert_eq!(r.metro.methods().len(), before, "no new attempt");
    }
}

#[tokio::test]
async fn spec_0042_ca_04_hook_reports_make_one_completed_transaction() {
    let r = hook_rig().await;
    r.hook_sent("rask-1", 1.0, "GET");
    r.first_with(TransactionStatus::Pending).await;
    r.hook_answered("rask-1", 1.4, 200, "{\"ok\":true}");
    r.first_with(TransactionStatus::Completed).await;
    let v = r.net.view(&r.id);
    let t = &v.transactions[0];
    assert_eq!(
        (v.transactions.len(), t.status_code, t.method.as_str(), t.uri.as_str()),
        (1, Some(200), "GET", "https://api.test/rask-1")
    );
    assert_eq!(t.request_headers, [("Authorization".to_string(), vec!["Bearer x".to_string()])]);
}

#[tokio::test]
async fn spec_0042_ca_05_canceled_and_timed_out_requests_fail() {
    let r = hook_rig().await;
    r.hook_sent("rask-1", 1.0, "GET");
    r.report(
        "Network.loadingFailed",
        json!({"requestId": "rask-1", "timestamp": 1.2, "errorText": "", "canceled": true}),
    );
    r.hook_sent("rask-2", 2.0, "POST");
    r.report("Network.loadingFailed", json!({"requestId": "rask-2", "timestamp": 2.2, "errorText": "Tempo esgotado."}));
    wait_until("both failed", || async {
        let v = r.net.view(&r.id);
        v.transactions.len() == 2 && v.transactions.iter().all(|t| t.status == TransactionStatus::Failed)
    })
    .await;
    let errors: Vec<_> = r.net.view(&r.id).transactions.iter().map(|t| t.error.clone().unwrap()).collect();
    assert_eq!(errors, ["Cancelada.", "Tempo esgotado."]);
}

#[tokio::test]
async fn spec_0042_ca_06_details_come_from_the_reports_without_calls() {
    let r = hook_rig().await;
    r.hook_sent("rask-1", 1.0, "GET");
    r.hook_answered("rask-1", 1.2, 200, "{\"id\":\"rask-1\"}");
    r.first_with(TransactionStatus::Completed).await;
    let key = r.net.view(&r.id).transactions[0].key.clone();
    r.net.select(&r.id, Some(key)).await;
    let t = r.net.view(&r.id).selected.unwrap();
    assert!(t.detail_loaded);
    assert_eq!(render_body(t.response_body.as_ref().unwrap(), BodyKind::Json).unwrap(), "{\n  \"id\": \"rask-1\"\n}");
    assert!(r.metro.calls_of("Network.getResponseBody").is_empty());
    assert!(r.metro.calls_of("Network.getRequestPostData").is_empty());
}

#[tokio::test]
async fn spec_0042_ca_09_the_lease_is_renewed_while_connected_even_paused() {
    let r = hook_rig().await;
    wait_until("renewing", || async { r.renewals() >= 2 }).await;
    r.net.set_recording(&r.id, false);
    let paused = r.renewals();
    wait_until("renewing while paused", || async { r.renewals() >= paused + 2 }).await;
    r.disconnect().await;
    tokio::time::sleep(RENEW_EVERY * 2).await; // a renewal already on its way may still land
    let after = r.renewals();
    tokio::time::sleep(RENEW_EVERY * 5).await;
    assert_eq!(r.renewals(), after);
}

#[tokio::test]
async fn spec_0042_ca_10_a_reload_reinstalls_the_hook_and_keeps_the_capture() {
    let r = hook_rig().await;
    r.hook_sent("rask-1", 1.0, "GET");
    r.wait_rows(1).await;
    assert_eq!((r.metro.calls_of("Runtime.addBinding").len(), r.installs()), (1, 1));
    r.metro.push_event("Runtime.executionContextCreated", json!({"context": {"id": 2, "origin": "", "name": "main"}}));
    wait_until("reinstalled", || async { r.metro.calls_of("Runtime.addBinding").len() == 2 && r.installs() == 2 })
        .await;
    assert_eq!(r.net.view(&r.id).transactions.len(), 1);
}

#[tokio::test]
async fn spec_0042_ca_11_no_forbidden_method_in_a_full_hook_cycle() {
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let s2 = seen.clone();
    let r = rig_on(false, hook_app, Some(Arc::new(move |m: &str| s2.lock().unwrap().push(m.into())))).await;
    r.wait_source(Some(CaptureSource::XhrHook)).await;
    r.hook_sent("rask-1", 1.0, "GET");
    r.hook_answered("rask-1", 1.2, 200, "{}");
    r.first_with(TransactionStatus::Completed).await;
    let key = r.net.view(&r.id).transactions[0].key.clone();
    r.net.select(&r.id, Some(key)).await;
    wait_until("renewed", || async { r.renewals() >= 1 }).await;
    r.disconnect().await;
    for m in r.metro.methods().iter().chain(seen.lock().unwrap().iter()) {
        assert!(!FORBIDDEN_CDP_METHODS.contains(&m.as_str()), "forbidden method sent: {m}");
    }
    assert!(seen.lock().unwrap().iter().any(|m| m == "Runtime.addBinding"));
}

#[tokio::test]
async fn spec_0042_ca_13_without_network_and_without_hook_network_is_unavailable() {
    let r = rig_with(false).await; // the fake app does not know Runtime.addBinding
    r.wait_source(None).await;
    assert_eq!(r.net.view(&r.id).availability, NetworkAvailability::Unavailable);
    assert_eq!(r.metro.calls_of("Runtime.addBinding").len(), 1);
}
