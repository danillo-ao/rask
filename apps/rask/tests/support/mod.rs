//! Utilitários de teste: um Metro falso, em processo (lista HTTP e CDP por WebSocket no mesmo porto), e `wait_until`.
#![allow(dead_code)]
use futures_util::{SinkExt, StreamExt};
use rask::contexts::session::application::{SessionService, SessionStatus};
use rask::contexts::session::domain::MetroPort;
use rask::contexts::session::infrastructure::{MethodObserver, MetroClient};
use rask::shared_kernel::{EventBus, SessionId};
use serde_json::{Value, json};
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::broadcast;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};

pub type Custom = Box<dyn Fn(&str, &Value) -> Option<Result<Value, (i64, String)>> + Send + Sync>;

pub struct MetroState {
    pub pages: Vec<Value>,
    /// `false`: `/json/list` answers 500.
    pub listing: bool,
    pub calls: Vec<(String, Value)>,
    pub custom: Option<Custom>,
    /// Sent as `ReactNativeApplication.metadataUpdated` right after `ReactNativeApplication.enable`.
    pub metadata: Option<Value>,
    /// `Origin` header of each WebSocket upgrade.
    pub origins: Vec<Option<String>>,
    /// Upgrades are held open and never answered.
    pub stall_upgrades: bool,
}

/// Metro's inspector proxy on 127.0.0.1: `GET /json/list` plus a CDP target per page.
pub struct FakeMetro {
    pub port: u16,
    pub state: Arc<Mutex<MetroState>>,
    out: broadcast::Sender<Option<String>>, // None = close every connection
}

impl FakeMetro {
    pub async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let state = Arc::new(Mutex::new(MetroState {
            pages: vec![],
            listing: true,
            calls: vec![],
            custom: None,
            metadata: Some(json!({"platform": "android", "reactNativeVersion": "0.85.1"})),
            origins: vec![],
            stall_upgrades: false,
        }));
        let (out, _) = broadcast::channel(1024);
        let (st, tx) = (state.clone(), out.clone());
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(serve(stream, st.clone(), tx.subscribe()));
            }
        });
        Self { port, state, out }
    }

    /// A page that accepts several debuggers (React Native 0.85+).
    pub fn page(&self, id: &str, title: &str) -> Value {
        json!({
            "id": id, "title": title, "description": "com.example.app", "appId": "com.example.app",
            "deviceName": "Pixel 8",
            "webSocketDebuggerUrl": format!("ws://127.0.0.1:{}/inspector/debug?device=d&page={id}", self.port),
            "reactNative": {"capabilities": {"supportsMultipleDebuggers": true, "nativePageReloads": true}}
        })
    }

    pub fn set_pages(&self, pages: Vec<Value>) {
        self.state.lock().unwrap().pages = pages;
    }

    /// A gateway pointed at loopback, where this Metro listens on [`Self::metro_port`].
    pub fn client(&self, on_method: Option<MethodObserver>) -> MetroClient {
        MetroClient { host: "127.0.0.1".into(), on_method }
    }

    pub fn metro_port(&self) -> MetroPort {
        MetroPort::new(self.port).expect("a bound port is never 0")
    }

    pub fn push_event(&self, method: &str, params: Value) {
        let _ = self.out.send(Some(json!({"method": method, "params": params}).to_string()));
    }

    pub fn close_connections(&self) {
        let _ = self.out.send(None);
    }

    pub fn set_custom(&self, f: impl Fn(&str, &Value) -> Option<Result<Value, (i64, String)>> + Send + Sync + 'static) {
        self.state.lock().unwrap().custom = Some(Box::new(f));
    }

    pub fn methods(&self) -> Vec<String> {
        self.state.lock().unwrap().calls.iter().map(|(m, _)| m.clone()).collect()
    }

    pub fn calls_of(&self, method: &str) -> Vec<Value> {
        self.state.lock().unwrap().calls.iter().filter(|(m, _)| m == method).map(|(_, p)| p.clone()).collect()
    }
}

/// Peeks the request head, then answers the list or upgrades to CDP.
async fn serve(mut stream: TcpStream, st: Arc<Mutex<MetroState>>, rx: broadcast::Receiver<Option<String>>) {
    let mut buf = [0u8; 8192];
    let head = loop {
        let Ok(n) = stream.peek(&mut buf).await else { return };
        if n == 0 {
            return;
        }
        let text = String::from_utf8_lossy(&buf[..n]).to_lowercase();
        if text.contains("\r\n\r\n") || n == buf.len() {
            break text;
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    };
    if !head.contains("upgrade: websocket") {
        let _ = stream.read(&mut buf).await;
        let (listing, pages) = {
            let s = st.lock().unwrap();
            (s.listing, Value::Array(s.pages.clone()))
        };
        let reply = if listing {
            format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{pages}")
        } else {
            "HTTP/1.1 500 Internal Server Error\r\n\r\n".to_string()
        };
        let _ = stream.write_all(reply.as_bytes()).await;
        return;
    }
    if st.lock().unwrap().stall_upgrades {
        std::future::pending::<()>().await; // holds the socket until the test ends
    }
    let seen = st.clone();
    let record = move |req: &Request, resp: Response| -> Result<Response, ErrorResponse> {
        let origin = req.headers().get("Origin").and_then(|v| v.to_str().ok()).map(str::to_string);
        seen.lock().unwrap().origins.push(origin);
        Ok(resp)
    };
    let Ok(ws) = tokio_tungstenite::accept_hdr_async(stream, record).await else { return };
    cdp(ws, st, rx).await;
}

async fn cdp(
    ws: tokio_tungstenite::WebSocketStream<TcpStream>,
    st: Arc<Mutex<MetroState>>,
    mut rx: broadcast::Receiver<Option<String>>,
) {
    let (mut sink, mut source) = ws.split();
    loop {
        tokio::select! {
            msg = source.next() => {
                let Some(Ok(Message::Text(t))) = msg else { break };
                let m: Value = serde_json::from_str(&t).unwrap();
                let method = m["method"].as_str().unwrap_or("").to_string();
                let body = match answer(&st, &method, &m["params"]) {
                    Ok(r) => json!({"id": m["id"], "result": r}),
                    Err((code, message)) => json!({"id": m["id"], "error": {"code": code, "message": message}}),
                };
                if sink.send(Message::text(body.to_string())).await.is_err() {
                    break;
                }
                let metadata = st.lock().unwrap().metadata.clone();
                if let Some(meta) = metadata.filter(|_| method == "ReactNativeApplication.enable") {
                    let event = json!({"method": "ReactNativeApplication.metadataUpdated", "params": meta});
                    if sink.send(Message::text(event.to_string())).await.is_err() {
                        break;
                    }
                }
            }
            push = rx.recv() => match push {
                Ok(Some(text)) => { if sink.send(Message::text(text)).await.is_err() { break; } }
                Ok(None) | Err(broadcast::error::RecvError::Closed) => { let _ = sink.close().await; break; }
                Err(_) => {}
            },
        }
    }
}

fn answer(st: &Mutex<MetroState>, method: &str, params: &Value) -> Result<Value, (i64, String)> {
    let mut s = st.lock().unwrap();
    s.calls.push((method.to_string(), params.clone()));
    if let Some(r) = s.custom.as_ref().and_then(|c| c(method, params)) {
        return r;
    }
    match method {
        m if m.ends_with(".enable") || m.ends_with(".disable") => Ok(json!({})),
        "Runtime.getHeapUsage" => Ok(json!({"usedSize": 1_048_576, "totalSize": 4_194_304})),
        "HeapProfiler.collectGarbage" | "Profiler.setSamplingInterval" | "Profiler.start" => Ok(json!({})),
        _ => Err((-32601, format!("'{method}' wasn't found"))),
    }
}

/// Sessions read from `metro` every 20 ms; not started, so the caller's subscribers come first.
pub fn sessions(metro: &FakeMetro, bus: &EventBus) -> Arc<SessionService> {
    SessionService::new(
        Arc::new(metro.client(None)),
        bus.clone(),
        Duration::from_secs(5),
        Duration::from_millis(20),
        metro.metro_port(),
    )
}

/// Lists one page, starts `sessions` and waits until it is connected; returns its id.
pub async fn connect(metro: &FakeMetro, sessions: &Arc<SessionService>) -> SessionId {
    metro.set_pages(vec![metro.page("p1", "App")]);
    sessions.start();
    wait_until("connected", || async {
        sessions.current().sessions.iter().any(|s| s.status == SessionStatus::Connected)
    })
    .await;
    sessions.current().active_id.expect("the first connected session is active")
}

/// Polls `cond` every 10 ms for up to 3 s.
pub async fn wait_until<F, Fut>(what: &str, mut cond: F)
where
    F: FnMut() -> Fut,
    Fut: Future<Output = bool>,
{
    for _ in 0..300 {
        if cond().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timeout waiting for: {what}");
}
