//! Adaptador do inspetor de network sobre o domínio `Network` do CDP (SPEC-0004 seção 7) ou,
//! sem ele, sobre o gancho de XMLHttpRequest (SPEC-0042 seção 7).
//! O CDP empurra eventos; o adaptador os acumula por requisição e entrega à aplicação
//! as que mudaram desde o último cursor, no mesmo ritmo de leitura do painel.
use super::application::{HttpProfileUpdate, NetworkGateway};
use super::domain::{CaptureSource, Headers, HttpEventMark, HttpRecord, MAX_TRANSACTIONS, Micros};
use crate::contexts::session::public::{CdpCallError, CdpChannel, CdpChannels, CdpEvent};
use crate::shared_kernel::{SessionId, now_micros};
use async_trait::async_trait;
use base64::Engine;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::broadcast;

/// Global function the hook reports through (`Runtime.addBinding`).
pub const BINDING: &str = "__raskNetwork";
/// The hook, a function of its lease in milliseconds (SPEC-0042 section 7).
const HOOK_SCRIPT: &str = include_str!("xhr_hook.js");
/// The only `Network.*` events a hook report may stand for.
const HOOK_METHODS: [&str; 4] =
    ["Network.requestWillBeSent", "Network.responseReceived", "Network.loadingFinished", "Network.loadingFailed"];

/// Lease of the hook: renewed every `renew_every` to `lease` ahead, each renewal given up after
/// `renew_timeout`. Short ones in tests.
#[derive(Clone, Copy, Debug)]
pub struct HookTiming {
    pub renew_every: Duration,
    pub lease: Duration,
    pub renew_timeout: Duration,
}

impl Default for HookTiming {
    fn default() -> Self {
        Self {
            renew_every: Duration::from_secs(2),
            lease: Duration::from_secs(6),
            renew_timeout: Duration::from_secs(1),
        }
    }
}

/// `Runtime.evaluate` that installs the hook, or only renews it when already there.
pub fn install_expression(lease: Duration) -> String {
    format!("({})({})", HOOK_SCRIPT.trim_end(), lease.as_millis())
}

/// `Runtime.evaluate` that renews the lease of a hook already there.
pub fn renew_expression(lease: Duration) -> String {
    format!("globalThis.__raskNetworkHook && globalThis.__raskNetworkHook.renew({})", lease.as_millis())
}

/// The `Network.*` event a `Runtime.bindingCalled` of the hook stands for; `None` for any other
/// binding and for a report that is not JSON, names another method or has no `requestId`.
pub fn hook_event(params: &Value) -> Option<CdpEvent> {
    if params["name"] != BINDING {
        return None;
    }
    let report: Value = serde_json::from_str(params["payload"].as_str()?).ok()?;
    let method = report["method"].as_str().filter(|m| HOOK_METHODS.contains(m))?;
    report["params"]["requestId"].as_str()?;
    Some(CdpEvent { method: method.into(), params: report["params"].clone() })
}

/// Phase names shown in the timing tab.
pub const SENT: &str = "Request sent";
pub const RESPONSE: &str = "Response received";
pub const FINISHED: &str = "Finished";
pub const FAILED: &str = "Failed";

/// CDP headers (`{name: value}`, repeated values joined by a newline) in their order.
pub fn headers_of(v: &Value) -> Option<Headers> {
    let text = |v: &Value| v.as_str().map_or_else(|| v.to_string(), str::to_string);
    Some(v.as_object()?.iter().map(|(k, v)| (k.clone(), text(v).split('\n').map(str::to_string).collect())).collect())
}

fn content_length(headers: &Headers) -> Option<i64> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.first()?.trim().parse().ok())
}

struct Tracked {
    record: HttpRecord,
    /// Monotonic seconds of `requestWillBeSent`: later phases are placed from it.
    started: f64,
    changed: u64,
}

/// What the adapter knows of the requests of one connection, oldest first.
#[derive(Default)]
pub struct CdpCapture {
    tracked: Vec<Tracked>,
    index: HashMap<String, usize>,
    cursor: u64,
    /// The requests come from the hook, bodies included: details need no call (SPEC-0042).
    via_hook: bool,
}

impl CdpCapture {
    /// Folds one `Network.*` event into the request it names; other events change nothing.
    pub fn apply(&mut self, e: &CdpEvent) {
        let p = &e.params;
        let Some(id) = p["requestId"].as_str() else { return };
        let ts = p["timestamp"].as_f64();
        if e.method == "Network.requestWillBeSent" {
            return self.sent(id, p);
        }
        let Some(&i) = self.index.get(id) else { return };
        let t = &mut self.tracked[i];
        let at = ts.map_or_else(now_micros, |ts| t.record.start_time + ((ts - t.started) * 1e6).round() as Micros);
        let mark = |r: &mut HttpRecord, name: &str| {
            r.events.get_or_insert_with(Vec::new).push(HttpEventMark { name: name.into(), at });
        };
        let r = &mut t.record;
        match e.method.as_str() {
            "Network.responseReceived" => {
                let response = &p["response"];
                r.status_code = response["status"].as_i64();
                r.response_headers = headers_of(&response["headers"]);
                r.content_length = r.response_headers.as_ref().and_then(content_length);
                mark(r, RESPONSE);
            }
            "Network.loadingFinished" => {
                r.end_time = Some(at);
                if p.get("body").is_some() {
                    // Only the hook sends the body with the event, cut at 1 MiB with the whole size.
                    r.response_body = body_of(p);
                    r.response_body_size = p["bodySize"].as_u64().and_then(|n| usize::try_from(n).ok());
                }
                mark(r, FINISHED);
            }
            "Network.loadingFailed" => {
                r.end_time = Some(at);
                let text = p["errorText"].as_str().filter(|t| !t.is_empty());
                r.error = Some(match (text, p["canceled"] == true) {
                    (_, true) => "Cancelada.".into(),
                    (Some(t), false) => t.into(),
                    (None, false) => "Falhou.".into(),
                });
                mark(r, FAILED);
            }
            _ => return,
        }
        self.cursor += 1;
        t.changed = self.cursor;
    }

    fn sent(&mut self, id: &str, p: &Value) {
        let request = &p["request"];
        let url = request["url"].as_str().unwrap_or("").to_string();
        self.cursor += 1;
        // shortcut: a redirect only moves the request to its new URL; the hop's own response is
        // not kept. Keep one record per hop if redirects ever need inspecting.
        if let Some(&i) = self.index.get(id) {
            let t = &mut self.tracked[i];
            t.record.uri = url;
            t.changed = self.cursor;
            return;
        }
        let started = p["timestamp"].as_f64().unwrap_or(0.0);
        let start_time = p["wallTime"].as_f64().map_or_else(now_micros, |w| (w * 1e6).round() as Micros);
        let record = HttpRecord {
            id: id.to_string(),
            method: request["method"].as_str().unwrap_or("GET").to_string(),
            uri: url,
            start_time,
            request_headers: headers_of(&request["headers"]).or(Some(vec![])),
            request_body: request["postData"].as_str().map(|b| b.as_bytes().to_vec()),
            events: Some(vec![HttpEventMark { name: SENT.into(), at: start_time }]),
            ..HttpRecord::default()
        };
        self.index.insert(id.to_string(), self.tracked.len());
        self.tracked.push(Tracked { record, started, changed: self.cursor });
        if self.tracked.len() > MAX_TRANSACTIONS {
            self.tracked.remove(0);
            self.index = self.tracked.iter().enumerate().map(|(i, t)| (t.record.id.clone(), i)).collect();
        }
    }

    /// Requests changed after `since`, oldest first, and the cursor to ask from next time.
    pub fn changed_since(&self, since: Micros) -> HttpProfileUpdate {
        HttpProfileUpdate {
            records: self
                .tracked
                .iter()
                .filter(|t| i64::try_from(t.changed).unwrap_or(i64::MAX) > since)
                .map(|t| t.record.clone())
                .collect(),
            timestamp: i64::try_from(self.cursor).unwrap_or(i64::MAX),
        }
    }

    pub fn record(&self, id: &str) -> Option<HttpRecord> {
        self.index.get(id).map(|&i| self.tracked[i].record.clone())
    }

    /// Forgets the requests; the cursor keeps going, so nothing old comes back.
    pub fn clear(&mut self) {
        self.tracked.clear();
        self.index.clear();
    }
}

/// `Network.getResponseBody` as bytes.
pub fn body_of(r: &Value) -> Option<Vec<u8>> {
    let body = r["body"].as_str()?;
    if r["base64Encoded"] == true {
        base64::engine::general_purpose::STANDARD.decode(body).ok()
    } else {
        Some(body.as_bytes().to_vec())
    }
}

type Captures = Mutex<HashMap<SessionId, Arc<Mutex<CdpCapture>>>>;

pub struct CdpNetworkGateway {
    channels: Arc<dyn CdpChannels>,
    captures: Captures,
    hook: HookTiming,
}

impl CdpNetworkGateway {
    pub fn new(channels: Arc<dyn CdpChannels>) -> Self {
        Self { channels, captures: Mutex::default(), hook: HookTiming::default() }
    }

    pub fn with_hook_timing(mut self, hook: HookTiming) -> Self {
        self.hook = hook;
        self
    }

    fn channel(&self, id: &SessionId) -> Result<Arc<dyn CdpChannel>, String> {
        self.channels.channel_of(id).ok_or_else(|| "Sessão desconectada.".to_string())
    }

    fn capture(&self, id: &SessionId) -> Arc<Mutex<CdpCapture>> {
        self.captures.lock().expect("captures poisoned").entry(id.clone()).or_default().clone()
    }
}

fn lock(c: &Mutex<CdpCapture>) -> std::sync::MutexGuard<'_, CdpCapture> {
    c.lock().expect("capture poisoned")
}

/// Binding, then the script; `true` once the hook is in the app (SPEC-0042 section 7, Instalação).
async fn install(channel: &dyn CdpChannel, lease: Duration) -> bool {
    let evaluate = json!({"expression": install_expression(lease), "returnByValue": true});
    channel.call("Runtime.enable", json!({})).await.is_ok()
        && channel.call("Runtime.addBinding", json!({"name": BINDING})).await.is_ok()
        && channel.call("Runtime.evaluate", evaluate).await.is_ok_and(|r| {
            r.get("exceptionDetails").is_none()
                && matches!(r["result"]["value"].as_str(), Some("installed" | "renewed"))
        })
}

/// Folds the hook's reports, reinstalls it after a reload and renews its lease, for as long as
/// the session is connected. Calls go through `channels`, so no channel is kept alive here.
async fn run_hook(
    channels: Arc<dyn CdpChannels>,
    id: SessionId,
    mut rx: broadcast::Receiver<CdpEvent>,
    capture: Arc<Mutex<CdpCapture>>,
    timing: HookTiming,
) {
    let start = tokio::time::Instant::now() + timing.renew_every;
    let mut renew = tokio::time::interval_at(start, timing.renew_every);
    renew.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            ev = rx.recv() => match ev {
                Ok(e) if e.method == "Runtime.bindingCalled" => {
                    if let Some(e) = hook_event(&e.params) {
                        lock(&capture).apply(&e);
                    }
                }
                Ok(e) if e.method == "Runtime.executionContextCreated" => {
                    let Some(channel) = channels.channel_of(&id) else { return };
                    tokio::spawn(async move { install(&*channel, timing.lease).await });
                }
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => return,
            },
            _ = renew.tick() => {
                let Some(channel) = channels.channel_of(&id) else { return };
                let params = json!({"expression": renew_expression(timing.lease), "returnByValue": true});
                // A failed or late renewal is dropped; the next one leaves on time.
                tokio::spawn(async move {
                    let _ = tokio::time::timeout(timing.renew_timeout, channel.call("Runtime.evaluate", params)).await;
                });
            }
        }
    }
}

async fn collect(mut rx: broadcast::Receiver<CdpEvent>, capture: Arc<Mutex<CdpCapture>>) {
    loop {
        match rx.recv().await {
            Ok(e) if e.method.starts_with("Network.") => lock(&capture).apply(&e),
            Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
            Err(broadcast::error::RecvError::Closed) => return,
        }
    }
}

#[async_trait]
impl NetworkGateway for CdpNetworkGateway {
    async fn enable(&self, id: &SessionId) -> Result<Option<CaptureSource>, String> {
        let channel = self.channel(id)?;
        let rx = channel.events(); // before enabling: no request is missed
        match channel.call("Network.enable", json!({})).await {
            Ok(_) => {
                tokio::spawn(collect(rx, self.capture(id)));
                Ok(Some(CaptureSource::Cdp))
            }
            Err(CdpCallError::Protocol { .. }) => {
                if !install(&*channel, self.hook.lease).await {
                    return Ok(None); // no retry in this session
                }
                let capture = self.capture(id);
                lock(&capture).via_hook = true;
                tokio::spawn(run_hook(self.channels.clone(), id.clone(), rx, capture, self.hook));
                Ok(Some(CaptureSource::XhrHook))
            }
            Err(e) => Err(e.to_string()),
        }
    }

    async fn fetch_updates(&self, id: &SessionId, since: Micros) -> Result<HttpProfileUpdate, String> {
        Ok(lock(&self.capture(id)).changed_since(since))
    }

    async fn fetch_detail(&self, id: &SessionId, http_id: &str) -> Result<Option<HttpRecord>, String> {
        let (record, via_hook) = {
            let capture = self.capture(id);
            let c = lock(&capture);
            (c.record(http_id), c.via_hook)
        };
        let Some(mut record) = record else { return Ok(None) };
        if via_hook {
            return Ok(Some(record)); // its bodies came with the reports
        }
        let channel = self.channel(id)?;
        match channel.call("Network.getResponseBody", json!({"requestId": http_id})).await {
            Ok(r) => record.response_body = body_of(&r),
            Err(CdpCallError::Protocol { .. }) => {} // no body kept for it: headers only
            Err(e) => return Err(e.to_string()),
        }
        if record.request_body.is_none()
            && let Ok(r) = channel.call("Network.getRequestPostData", json!({"requestId": http_id})).await
        {
            record.request_body = r["postData"].as_str().map(|b| b.as_bytes().to_vec());
        }
        Ok(Some(record))
    }

    async fn clear_profile(&self, id: &SessionId) -> Result<(), String> {
        lock(&self.capture(id)).clear();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::domain::{HttpTransaction, MAX_BODY_BYTES, TransactionStatus};
    use super::*;

    fn ev(method: &str, params: Value) -> CdpEvent {
        CdpEvent { method: method.into(), params }
    }

    fn sent(id: &str) -> CdpEvent {
        ev(
            "Network.requestWillBeSent",
            json!({"requestId": id, "timestamp": 10.0, "wallTime": 1_700_000_000.0, "type": "Fetch",
                "request": {"url": "https://api.example.com/p", "method": "POST", "postData": "{\"a\":1}",
                    "headers": {"Accept": "*/*", "Cookie": "a=1\nb=2"}}}),
        )
    }

    #[test]
    fn spec_0004_ca_05_a_sent_request_stays_pending_until_its_response_ends() {
        let mut c = CdpCapture::default();
        c.apply(&sent("1"));
        let r = c.record("1").unwrap();
        assert_eq!((r.method.as_str(), r.start_time), ("POST", 1_700_000_000_000_000));
        assert_eq!(r.request_headers.as_ref().unwrap()[1].1, ["a=1", "b=2"]);
        assert_eq!(r.request_body.as_deref(), Some(&b"{\"a\":1}"[..]));
        let t0 = HttpTransaction::from_record(0, &r, None, false);
        assert_eq!(t0.status, TransactionStatus::Pending);
        c.apply(&ev(
            "Network.responseReceived",
            json!({"requestId": "1", "timestamp": 10.4, "type": "Fetch",
                "response": {"status": 200, "headers": {"Content-Type": "application/json", "Content-Length": "3"}}}),
        ));
        let t1 = HttpTransaction::from_record(0, &c.record("1").unwrap(), Some(&t0), false);
        assert_eq!((t1.status, t1.content_length), (TransactionStatus::Pending, Some(3)));
        c.apply(&ev("Network.loadingFinished", json!({"requestId": "1", "timestamp": 11.2})));
        let t2 = HttpTransaction::from_record(0, &c.record("1").unwrap(), Some(&t1), false);
        assert_eq!(
            (t2.status, t2.status_code, t2.duration()),
            (TransactionStatus::Completed, Some(200), Some(1_200_000))
        );
        assert_eq!(t2.events.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), [SENT, RESPONSE, FINISHED]);
    }

    #[test]
    fn spec_0004_ca_04_failed_and_canceled_requests_fail_the_transaction() {
        let mut c = CdpCapture::default();
        c.apply(&sent("1"));
        c.apply(&ev(
            "Network.loadingFailed",
            json!({"requestId": "1", "timestamp": 10.5, "errorText": "Network request failed"}),
        ));
        let r = c.record("1").unwrap();
        assert_eq!((r.end_time, r.error.as_deref()), (Some(1_700_000_000_500_000), Some("Network request failed")));
        c.apply(&sent("2"));
        c.apply(&ev("Network.loadingFailed", json!({"requestId": "2", "timestamp": 10.5, "canceled": true})));
        assert_eq!(c.record("2").unwrap().error.as_deref(), Some("Cancelada."));
    }

    #[test]
    fn changed_since_returns_only_what_moved_after_the_cursor() {
        let mut c = CdpCapture::default();
        c.apply(&sent("1"));
        c.apply(&sent("2"));
        let first = c.changed_since(0);
        assert_eq!((first.records.len(), first.timestamp), (2, 2));
        c.apply(&ev("Network.loadingFinished", json!({"requestId": "1", "timestamp": 11.0})));
        let next = c.changed_since(first.timestamp);
        assert_eq!(next.records.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["1"]);
        c.apply(&ev("Network.loadingFinished", json!({"requestId": "9", "timestamp": 11.0}))); // unknown: ignored
        assert!(c.changed_since(next.timestamp).records.is_empty());
        c.clear();
        assert!(c.changed_since(0).records.is_empty() && c.record("1").is_none());
    }

    #[test]
    fn redirect_moves_the_request_to_its_new_url() {
        let mut c = CdpCapture::default();
        c.apply(&sent("1"));
        let mut hop = sent("1");
        hop.params["request"]["url"] = json!("https://api.example.com/q");
        hop.params["redirectResponse"] = json!({"status": 302});
        c.apply(&hop);
        assert_eq!((c.tracked.len(), c.record("1").unwrap().uri.as_str()), (1, "https://api.example.com/q"));
    }

    fn report(method: &str, params: Value) -> Value {
        json!({"name": BINDING, "executionContextId": 1, "payload": json!({"method": method, "params": params}).to_string()})
    }

    #[test]
    fn spec_0042_ca_07_a_body_cut_by_the_hook_keeps_its_whole_size() {
        let mut c = CdpCapture::default();
        c.apply(&sent("1"));
        let body = "a".repeat(MAX_BODY_BYTES);
        let finished = report(
            "Network.loadingFinished",
            json!({"requestId": "1", "timestamp": 11.0, "body": body, "base64Encoded": false, "bodySize": 3 * MAX_BODY_BYTES}),
        );
        c.apply(&hook_event(&finished).unwrap());
        let t = HttpTransaction::from_record(0, &c.record("1").unwrap(), None, false);
        let b = t.response_body.unwrap();
        assert_eq!((b.bytes.len(), b.truncated, b.full_length), (MAX_BODY_BYTES, true, 3 * MAX_BODY_BYTES));
    }

    #[test]
    fn spec_0042_ca_08_other_bindings_and_malformed_reports_change_nothing() {
        let good = json!({"requestId": "rask-1", "timestamp": 1.0, "wallTime": 1.0,
            "request": {"url": "https://api.test/a", "method": "GET", "headers": {}}});
        assert!(hook_event(&report("Network.requestWillBeSent", good.clone())).is_some());
        let mut other = report("Network.requestWillBeSent", good.clone());
        other["name"] = json!("__FUSEBOX_REACT_DEVTOOLS_DISPATCHER__");
        let not_json = json!({"name": BINDING, "payload": "{oops"});
        let no_id = report("Network.requestWillBeSent", json!({"timestamp": 1.0, "request": {"url": "x"}}));
        let other_method = report("Network.getResponseBody", good);
        let mut c = CdpCapture::default();
        for p in [other, not_json, no_id, other_method] {
            assert!(hook_event(&p).is_none(), "{p}");
        }
        assert!(c.changed_since(0).records.is_empty());
        c.apply(&hook_event(&report("Network.loadingFinished", json!({"requestId": "9", "timestamp": 1.0}))).unwrap());
        assert!(c.changed_since(0).records.is_empty()); // unknown request: ignored
    }

    #[test]
    fn the_install_expression_calls_the_hook_with_its_lease() {
        let e = install_expression(Duration::from_secs(6));
        assert!(e.contains("(function (leaseMs) {") && e.ends_with("}))(6000)"), "{}", &e[e.len() - 20..]);
        assert_eq!(
            renew_expression(Duration::from_millis(500)),
            "globalThis.__raskNetworkHook && globalThis.__raskNetworkHook.renew(500)"
        );
    }

    #[test]
    fn response_body_decodes_base64_when_flagged() {
        assert_eq!(body_of(&json!({"body": "aGk=", "base64Encoded": true})), Some(b"hi".to_vec()));
        assert_eq!(body_of(&json!({"body": "hi", "base64Encoded": false})), Some(b"hi".to_vec()));
        assert_eq!(body_of(&json!({})), None);
    }
}
