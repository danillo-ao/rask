//! Cliente do Metro e do CDP (anticorruption layer). Único lugar que fala HTTP com o
//! Metro e JSON do Chrome DevTools Protocol; o resto do app vê só as portas de `application`.
use super::application::{CdpCallError, CdpChannel, CdpConnection, CdpConnectionError, CdpEvent, MetroGateway};
use super::domain::{DebuggerUrl, MetroTarget};
use async_trait::async_trait;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

/// Where Metro listens by default, for React Native CLI and Expo alike (SPEC-0001 section 7).
pub const METRO_HOST: &str = "localhost";
pub const METRO_PORT: u16 = 8081;
const LIST_TIMEOUT: Duration = Duration::from_secs(2);
/// `/json/list` is a few KiB; anything past this is not Metro.
const MAX_LIST_BYTES: usize = 4 << 20;

/// Largest CDP message accepted. `Profiler.stop` carries the whole profile.
pub const MAX_CDP_MESSAGE_BYTES: usize = 512 << 20;

/// CDP methods Rask never calls (SPEC-0002 sections 7 and 9). Execution control
/// belongs to the IDE. `Debugger.enable` is here because Hermes pauses on
/// `debugger;` as soon as any session enables the domain, and Rask could not resume.
pub const FORBIDDEN_CDP_METHODS: &[&str] = &[
    "Debugger.enable",
    "Debugger.pause",
    "Debugger.resume",
    "Debugger.stepInto",
    "Debugger.stepOut",
    "Debugger.stepOver",
    "Debugger.continueToLocation",
    "Debugger.restartFrame",
    "Debugger.setBreakpoint",
    "Debugger.setBreakpointByUrl",
    "Debugger.setBreakpointOnFunctionCall",
    "Debugger.setInstrumentationBreakpoint",
    "Debugger.removeBreakpoint",
    "Debugger.setBreakpointsActive",
    "Debugger.setPauseOnExceptions",
    "Debugger.setSkipAllPauses",
    "Debugger.setScriptSource",
    "Runtime.terminateExecution",
    "Runtime.runIfWaitingForDebugger",
    "Page.reload",
    "HeapProfiler.takeHeapSnapshot",
];

pub fn assert_cdp_method_allowed(method: &str) -> Result<(), CdpCallError> {
    if FORBIDDEN_CDP_METHODS.contains(&method) {
        return Err(CdpCallError::Forbidden(method.to_string()));
    }
    Ok(())
}

/// Title of the page Metro adds for apps on the old architecture; it follows the app across reloads.
const SYNTHETIC_PAGE_TITLE: &str = "React Native Experimental (Improved Chrome Reloads)";

/// The main page of each app in a `/json/list` answer, with a debugger URL (SPEC-0043).
/// Same rule as React Native DevTools' `openDebuggerMiddleware`: secondary runtimes, such as
/// react-native-worklets' "UI" one, lack `nativePageReloads` and are skipped.
pub fn parse_targets(list: &Value) -> Vec<MetroTarget> {
    let text = |v: &Value| v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    list.as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["reactNative"]["capabilities"]["nativePageReloads"] == true || p["title"] == SYNTHETIC_PAGE_TITLE)
        .filter_map(|p| {
            Some(MetroTarget {
                id: text(&p["id"])?,
                title: text(&p["title"]).unwrap_or_default(),
                app_id: text(&p["appId"]).or_else(|| text(&p["description"])),
                device_name: text(&p["deviceName"]),
                debugger_url: text(&p["webSocketDebuggerUrl"])?,
                multiple_debuggers: p["reactNative"]["capabilities"]["supportsMultipleDebuggers"] == true,
            })
        })
        .collect()
}

/// Body of a `200` HTTP/1.0 answer; `None` for any other status or a malformed answer.
pub fn http_body(raw: &[u8]) -> Option<&[u8]> {
    let end = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let status = std::str::from_utf8(&raw[..end]).ok()?.lines().next()?;
    (status.split_whitespace().nth(1) == Some("200")).then_some(&raw[end + 4..])
}

type Pending = Mutex<HashMap<u64, oneshot::Sender<Result<Value, CdpCallError>>>>;
pub type MethodObserver = Arc<dyn Fn(&str) + Send + Sync>;

struct Inner {
    out: mpsc::UnboundedSender<Message>,
    pending: Pending,
    next_id: AtomicU64,
    events: broadcast::Sender<CdpEvent>,
    closed: watch::Sender<bool>,
    on_method: Option<MethodObserver>,
}

impl Inner {
    async fn call(&self, method: &str, params: Value) -> Result<Value, CdpCallError> {
        assert_cdp_method_allowed(method)?;
        if *self.closed.borrow() {
            return Err(CdpCallError::Closed);
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().expect("pending poisoned").insert(id, tx);
        if let Some(observer) = &self.on_method {
            observer(method);
        }
        let frame = json!({"id": id, "method": method, "params": params});
        if self.out.send(Message::text(frame.to_string())).is_err() {
            self.pending.lock().expect("pending poisoned").remove(&id);
            return Err(CdpCallError::Closed);
        }
        rx.await.unwrap_or(Err(CdpCallError::Closed))
    }

    fn on_message(&self, text: &str) {
        // Deep console objects and profiles nest past serde_json's default limit of 128.
        let mut de = serde_json::Deserializer::from_str(text);
        de.disable_recursion_limit();
        let Ok(Value::Object(mut m)) = <Value as serde::Deserialize>::deserialize(&mut de) else { return };
        let Some(id) = m.get("id").and_then(Value::as_u64) else {
            if let Some(Value::String(method)) = m.remove("method") {
                let params = m.remove("params").unwrap_or(Value::Null);
                let _ = self.events.send(CdpEvent { method, params });
            }
            return;
        };
        let Some(tx) = self.pending.lock().expect("pending poisoned").remove(&id) else { return };
        let _ = tx.send(match m.remove("error") {
            Some(e) => Err(CdpCallError::Protocol {
                code: e["code"].as_i64().unwrap_or(0),
                message: e["message"].as_str().unwrap_or("").to_string(),
            }),
            None => Ok(m.remove("result").unwrap_or(Value::Null)),
        });
    }

    fn mark_closed(&self) {
        self.closed.send_replace(true);
        for (_, tx) in self.pending.lock().expect("pending poisoned").drain() {
            let _ = tx.send(Err(CdpCallError::Closed));
        }
    }
}

/// One CDP connection per session, shared by all tools.
pub struct CdpClient {
    inner: Arc<Inner>,
    tasks: Vec<JoinHandle<()>>,
}

impl Drop for CdpClient {
    fn drop(&mut self) {
        for t in &self.tasks {
            t.abort();
        }
        self.inner.mark_closed();
    }
}

impl CdpClient {
    /// Opens the socket with a local `Origin`, which Metro's proxy requires of debuggers.
    /// `on_method` observes every outgoing method name (after the guard accepted it); used by tests.
    pub async fn open(url: &DebuggerUrl, on_method: Option<MethodObserver>) -> Result<Self, String> {
        let mut request = url.as_str().into_client_request().map_err(|e| e.to_string())?;
        let parsed = url::Url::parse(url.as_str()).map_err(|e| e.to_string())?;
        let origin = match (parsed.host_str(), parsed.port()) {
            (Some(h), Some(p)) => format!("http://{h}:{p}"),
            (Some(h), None) => format!("http://{h}"),
            _ => return Err("URL sem host".into()),
        };
        request.headers_mut().insert("Origin", origin.parse().map_err(|_| "Origin inválido".to_string())?);
        let config = WebSocketConfig::default()
            .max_message_size(Some(MAX_CDP_MESSAGE_BYTES))
            .max_frame_size(Some(MAX_CDP_MESSAGE_BYTES));
        let (socket, _) = tokio_tungstenite::connect_async_with_config(request, Some(config), false)
            .await
            .map_err(|e| e.to_string())?;
        let (mut sink, mut stream) = socket.split();
        let (out, mut out_rx) = mpsc::unbounded_channel::<Message>();
        let inner = Arc::new(Inner {
            out,
            pending: Mutex::default(),
            next_id: AtomicU64::new(1),
            events: broadcast::channel(8192).0,
            closed: watch::channel(false).0,
            on_method,
        });
        let writer = tokio::spawn(async move {
            while let Some(m) = out_rx.recv().await {
                if sink.send(m).await.is_err() {
                    break;
                }
            }
            let _ = sink.close().await;
        });
        let reader = {
            let inner = inner.clone();
            tokio::spawn(async move {
                while let Some(Ok(msg)) = stream.next().await {
                    match msg {
                        Message::Text(t) => inner.on_message(&t),
                        Message::Binary(b) => inner.on_message(&String::from_utf8_lossy(&b)),
                        Message::Close(_) => break,
                        _ => {}
                    }
                }
                inner.mark_closed();
            })
        };
        Ok(Self { inner, tasks: vec![writer, reader] })
    }
}

#[async_trait]
impl CdpChannel for CdpClient {
    fn events(&self) -> broadcast::Receiver<CdpEvent> {
        self.inner.events.subscribe()
    }

    async fn call(&self, method: &str, params: Value) -> Result<Value, CdpCallError> {
        self.inner.call(method, params).await
    }
}

#[async_trait]
impl CdpConnection for CdpClient {
    async fn closed(&self) {
        let mut rx = self.inner.closed.subscribe();
        let _ = rx.wait_for(|c| *c).await;
    }

    async fn close(&self) {
        let _ = self.inner.out.send(Message::Close(None));
        self.inner.mark_closed();
    }
}

/// Metro's inspector proxy on `host:port`.
pub struct MetroClient {
    pub host: String,
    pub port: u16,
    /// Observes every outgoing CDP method (tests).
    pub on_method: Option<MethodObserver>,
}

impl Default for MetroClient {
    fn default() -> Self {
        Self { host: METRO_HOST.into(), port: METRO_PORT, on_method: None }
    }
}

impl MetroClient {
    /// `GET /json/list` over plain HTTP/1.0: a local request, no client library needed.
    async fn list(&self) -> Result<Value, String> {
        let mut stream =
            tokio::net::TcpStream::connect((self.host.as_str(), self.port)).await.map_err(|e| e.to_string())?;
        let request =
            format!("GET /json/list HTTP/1.0\r\nHost: {}:{}\r\nAccept: application/json\r\n\r\n", self.host, self.port);
        stream.write_all(request.as_bytes()).await.map_err(|e| e.to_string())?;
        let mut raw = Vec::new();
        (&mut stream).take(MAX_LIST_BYTES as u64).read_to_end(&mut raw).await.map_err(|e| e.to_string())?;
        let body = http_body(&raw).ok_or("resposta inesperada do Metro")?;
        serde_json::from_slice(body).map_err(|e| e.to_string())
    }
}

#[async_trait]
impl MetroGateway for MetroClient {
    async fn targets(&self) -> Result<Vec<MetroTarget>, String> {
        let list =
            tokio::time::timeout(LIST_TIMEOUT, self.list()).await.map_err(|_| "tempo esgotado".to_string())??;
        Ok(parse_targets(&list))
    }

    async fn connect(&self, url: &DebuggerUrl) -> Result<Arc<dyn CdpConnection>, CdpConnectionError> {
        let client = CdpClient::open(url, self.on_method.clone())
            .await
            .map_err(|e| CdpConnectionError(format!("Falha ao conectar no debugger do app: {e}")))?;
        Ok(Arc::new(client))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_0002_ca_09_forbidden_methods_are_refused_before_anything_is_sent() {
        for m in FORBIDDEN_CDP_METHODS {
            assert_eq!(assert_cdp_method_allowed(m), Err(CdpCallError::Forbidden((*m).into())));
        }
        assert!(assert_cdp_method_allowed("Runtime.enable").is_ok());
    }

    /// A page as Metro lists it, with the given capabilities.
    fn page(id: &str, title: &str, capabilities: Value) -> Value {
        json!({"id": id, "title": title, "appId": "com.example.app",
               "webSocketDebuggerUrl": format!("ws://localhost:8081/inspector/debug?device=d&page={id}"),
               "reactNative": {"capabilities": capabilities}})
    }

    fn ids(list: Value) -> Vec<String> {
        parse_targets(&list).into_iter().map(|t| t.id).collect()
    }

    #[test]
    fn spec_0043_ca_01_only_the_page_with_native_page_reloads_becomes_a_target() {
        let list = json!([
            page("d-1", "App (iPhone)", json!({"nativePageReloads": true, "prefersFuseboxFrontend": true})),
            page("d-2", "App (iPhone)", json!({"nativePageReloads": false, "prefersFuseboxFrontend": false})),
        ]);
        assert_eq!(ids(list), ["d-1"]);
    }

    #[test]
    fn spec_0043_ca_02_without_native_page_reloads_only_the_synthetic_page_is_a_target() {
        let mut bare = page("d-1", "React Native", json!({}));
        bare.as_object_mut().unwrap().remove("reactNative");
        let list = json!([bare, page("d-2", "React Native", json!({})), page("-1", SYNTHETIC_PAGE_TITLE, json!({}))]);
        assert_eq!(ids(list), ["-1"]);
    }

    // Replaces SPEC-0001 CA-02: the pages now announce nativePageReloads.
    #[test]
    fn spec_0043_ca_05_list_pages_become_targets() {
        let list = json!([
            {"id": "d1-1", "title": "Pedidos", "description": "com.example.pedidos", "appId": "com.example.pedidos",
             "deviceName": "Pixel 8", "webSocketDebuggerUrl": "ws://localhost:8081/inspector/debug?device=d1&page=1",
             "reactNative": {"capabilities": {"supportsMultipleDebuggers": true, "nativePageReloads": true}}},
            {"id": "d2-1", "title": "Velho", "description": "com.example.velho",
             "webSocketDebuggerUrl": "ws://localhost:8081/inspector/debug?device=d2&page=1",
             "reactNative": {"capabilities": {"nativePageReloads": true}}},
            {"id": "d3-1", "title": "Sem debugger", "reactNative": {"capabilities": {"nativePageReloads": true}}}
        ]);
        let t = parse_targets(&list);
        assert_eq!(t.len(), 2);
        assert_eq!(
            (t[0].id.as_str(), t[0].device_name.as_deref(), t[0].multiple_debuggers),
            ("d1-1", Some("Pixel 8"), true)
        );
        assert_eq!((t[1].app_id.as_deref(), t[1].multiple_debuggers), (Some("com.example.velho"), false));
    }

    #[test]
    fn http_body_needs_a_200() {
        assert_eq!(http_body(b"HTTP/1.1 200 OK\r\nA: b\r\n\r\n[]"), Some(&b"[]"[..]));
        assert_eq!(http_body(b"HTTP/1.1 404 Not Found\r\n\r\nno"), None);
        assert_eq!(http_body(b"garbage"), None);
    }
}
