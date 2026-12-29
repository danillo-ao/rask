//! Casos de uso e portas do contexto Session.
use super::domain::{
    DebugSession, DebugSessionState, DebuggerUrl, MetroPort, MetroTarget, SessionEvent, SessionTarget, version_text,
};
use crate::shared_kernel::{EventBus, SessionId};
use async_trait::async_trait;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::broadcast;
use tokio::task::{AbortHandle, JoinHandle};

pub const MAX_RETAINED_DISCONNECTED: usize = 10;
/// How often Metro's list is read (SPEC-0001 section 9).
pub const DISCOVERY_INTERVAL: Duration = Duration::from_secs(1);
const METADATA_CALL_TIMEOUT: Duration = Duration::from_secs(5);

/// A CDP call failed.
#[derive(Clone, Debug, PartialEq)]
pub enum CdpCallError {
    /// The target answered with an error response.
    Protocol { code: i64, message: String },
    /// The method is on the forbidden list (SPEC-0002 section 7); nothing was sent.
    Forbidden(String),
    /// The connection is gone.
    Closed,
}

impl std::fmt::Display for CdpCallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Protocol { message, .. } => f.write_str(message),
            Self::Forbidden(m) => write!(f, "método proibido: {m}"),
            Self::Closed => f.write_str("conexão encerrada"),
        }
    }
}

/// One CDP event, as the target sent it.
#[derive(Clone, Debug)]
pub struct CdpEvent {
    pub method: String,
    pub params: Value,
}

/// Raw access to the session's single CDP connection, for tools that need
/// domains beyond the session lifecycle. Payloads are the target's JSON, so no
/// protocol type crosses the context boundary. Every outgoing method goes
/// through the forbidden-methods guard.
#[async_trait]
pub trait CdpChannel: Send + Sync {
    /// Every event of the connection; filter by [`CdpEvent::method`].
    fn events(&self) -> broadcast::Receiver<CdpEvent>;
    async fn call(&self, method: &str, params: Value) -> Result<Value, CdpCallError>;
}

/// Published by Session: the channel of a connected session.
#[async_trait]
pub trait CdpChannels: Send + Sync {
    /// `None` unless the session is connected.
    fn channel_of(&self, id: &SessionId) -> Option<Arc<dyn CdpChannel>>;

    /// One call on the session's channel; [`CdpCallError::Closed`] when it is not connected.
    async fn call(&self, id: &SessionId, method: &str, params: Value) -> Result<Value, CdpCallError> {
        let channel = self.channel_of(id).ok_or(CdpCallError::Closed)?;
        channel.call(method, params).await
    }
}

/// Failure to connect; the text is shown to the user.
#[derive(Debug)]
pub struct CdpConnectionError(pub String);

/// One live connection to a target. Never exposes execution control.
#[async_trait]
pub trait CdpConnection: CdpChannel {
    /// Completes when the socket closes, by the remote side or by `close`.
    async fn closed(&self);
    async fn close(&self);
}

/// Anticorruption port over Metro's inspector proxy (SPEC-0001 and SPEC-0002 section 7).
#[async_trait]
pub trait MetroGateway: Send + Sync {
    /// The pages the Metro on `port` lists now (`GET /json/list`); `Err` when it does not answer.
    async fn targets(&self, port: MetroPort) -> Result<Vec<MetroTarget>, String>;
    /// Opens the CDP WebSocket. The caller owns the timeout and drops the future
    /// on expiry, which must close the socket.
    async fn connect(&self, url: &DebuggerUrl) -> Result<Arc<dyn CdpConnection>, CdpConnectionError>;
}

/// Whether Metro answered the last read of its list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MetroStatus {
    #[default]
    Unknown,
    Reachable,
    Unreachable,
}

/// `discovered` is shown as `connecting` by the UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionStatus {
    /// Waits for the user to accept an exclusive connection (SPEC-0041).
    AwaitingConsent,
    Connecting,
    Connected,
    Failed,
    Disconnected,
}

#[derive(Clone, Debug)]
pub struct SessionView {
    pub id: SessionId,
    pub name: String,
    pub status: SessionStatus,
    pub failure_reason: Option<String>,
    pub target: SessionTarget,
}

#[derive(Clone, Debug, Default)]
pub struct SessionsSnapshot {
    /// Oldest first.
    pub sessions: Vec<SessionView>,
    pub active_id: Option<SessionId>,
    pub metro: MetroStatus,
    /// Where Metro's list is read (SPEC-0044).
    pub port: MetroPort,
}

struct Entry {
    /// The Metro page the session was opened for.
    target_id: String,
    session: DebugSession,
    connection: Option<Arc<dyn CdpConnection>>,
    tasks: Vec<JoinHandle<()>>,
}

#[derive(Default)]
struct State {
    entries: Vec<Entry>, // oldest first
    active: Option<SessionId>,
    metro: MetroStatus,
    port: MetroPort,
    discovery: Option<AbortHandle>,
    /// Numbers the sessions: a page that comes back gets a new [`SessionId`].
    opened: u64,
}

impl State {
    fn find(&self, id: &SessionId) -> Option<usize> {
        self.entries.iter().position(|e| &e.session.session_id == id)
    }
    /// The live (not disconnected) session of a Metro page.
    fn live_of(&self, target_id: &str) -> Option<usize> {
        self.entries
            .iter()
            .position(|e| e.target_id == target_id && e.session.state() != DebugSessionState::Disconnected)
    }
    fn latest_connected(&self) -> Option<SessionId> {
        self.entries
            .iter()
            .rev()
            .find(|e| e.session.state() == DebugSessionState::Connected)
            .map(|e| e.session.session_id.clone())
    }
}

/// Owns every [`DebugSession`]: reads Metro's list, connects to each new page
/// through [`MetroGateway`] and ends the sessions whose page is gone.
pub struct SessionService {
    gateway: Arc<dyn MetroGateway>,
    bus: EventBus,
    handshake_timeout: Duration,
    discovery_interval: Duration,
    state: Mutex<State>,
}

impl SessionService {
    pub fn new(
        gateway: Arc<dyn MetroGateway>,
        bus: EventBus,
        handshake_timeout: Duration,
        discovery_interval: Duration,
        port: MetroPort,
    ) -> Arc<Self> {
        let state = Mutex::new(State { port, ..State::default() });
        Arc::new(Self { gateway, bus, handshake_timeout, discovery_interval, state })
    }

    /// Starts reading Metro's list, now and then every `discovery_interval`.
    pub fn start(self: &Arc<Self>) {
        let this = self.clone();
        let task = tokio::spawn(async move {
            let mut tick = tokio::time::interval(this.discovery_interval);
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tick.tick().await;
                let port = this.lock().port;
                let listed = this.gateway.targets(port).await;
                this.on_targets(port, listed);
            }
        });
        self.lock().discovery = Some(task.abort_handle());
    }

    /// Stops discovering and ends every session.
    pub fn stop(&self) {
        let ids: Vec<_> = {
            let mut s = self.lock();
            if let Some(d) = s.discovery.take() {
                d.abort();
            }
            s.entries.iter().map(|e| e.session.session_id.clone()).collect()
        };
        for id in ids {
            self.disconnect(&id);
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().expect("session state poisoned")
    }

    fn publish(&self, events: Vec<SessionEvent>) {
        for e in events {
            self.bus.publish(e);
        }
    }

    pub fn current(&self) -> SessionsSnapshot {
        let s = self.lock();
        SessionsSnapshot {
            sessions: s.entries.iter().map(|e| view(&e.session)).collect(),
            active_id: s.active.clone(),
            metro: s.metro,
            port: s.port,
        }
    }

    /// Looks for Metro on `port` from the next read on (SPEC-0044 section 5). Every live session
    /// ends first: two Metros may list pages with the same id, and a session of the old port must
    /// never pass for a page of the new one. False, and nothing changes, when `port` is the current one.
    pub fn set_port(&self, port: MetroPort) -> bool {
        let live: Vec<SessionId> = {
            let mut s = self.lock();
            if s.port == port {
                return false;
            }
            s.port = port;
            s.metro = MetroStatus::Unknown;
            s.entries
                .iter()
                .filter(|e| e.session.state() != DebugSessionState::Disconnected)
                .map(|e| e.session.session_id.clone())
                .collect()
        };
        for id in live {
            self.disconnect(&id);
        }
        true
    }

    pub fn select(&self, id: &SessionId) {
        let mut s = self.lock();
        if s.find(id).is_some() {
            s.active = Some(id.clone());
        }
    }

    /// Only for `disconnected` sessions; no-op otherwise.
    pub fn remove(&self, id: &SessionId) {
        let mut s = self.lock();
        let Some(i) = s.find(id) else { return };
        if s.entries[i].session.state() != DebugSessionState::Disconnected {
            return;
        }
        s.entries.remove(i);
        if s.active.as_ref() == Some(id) {
            s.active = s.latest_connected();
        }
    }

    /// Reconciles the sessions with one read of the list of the Metro on `port`. A failed read
    /// changes no session: their sockets close by themselves when Metro goes away. A read of a
    /// port that is no longer the current one is dropped whole.
    fn on_targets(self: &Arc<Self>, port: MetroPort, listed: Result<Vec<MetroTarget>, String>) {
        let Ok(targets) = listed else {
            let mut s = self.lock();
            if s.port == port {
                s.metro = MetroStatus::Unreachable;
            }
            return;
        };
        let ids: HashSet<&str> = targets.iter().map(|t| t.id.as_str()).collect();
        let gone: Vec<SessionId> = {
            let mut s = self.lock();
            if s.port != port {
                return;
            }
            s.metro = MetroStatus::Reachable;
            s.entries
                .iter()
                .filter(|e| e.session.state() != DebugSessionState::Disconnected)
                .filter(|e| !ids.contains(e.target_id.as_str()))
                .map(|e| e.session.session_id.clone())
                .collect()
        };
        for id in gone {
            self.disconnect(&id);
        }
        for t in &targets {
            self.on_listed(port, t);
        }
    }

    fn on_listed(self: &Arc<Self>, port: MetroPort, t: &MetroTarget) {
        let (id, url) = {
            let mut s = self.lock();
            if s.port != port || s.live_of(&t.id).is_some() {
                return;
            }
            // A page that comes back never revives its ended session: it opens a new one.
            s.opened += 1;
            let id = SessionId(format!("{}#{}", t.id, s.opened));
            let mut session = DebugSession::of(t, id.clone());
            let mut events = session.discovered();
            let url = match DebuggerUrl::parse(&t.debugger_url) {
                Err(reason) => {
                    events.extend(session.fail(reason));
                    None
                }
                // Connecting would close the developer's debugger: only the user decides (SPEC-0041).
                Ok(url) if !t.multiple_debuggers => {
                    session.await_consent(url);
                    None
                }
                Ok(url) => {
                    session.start_connecting(url.clone());
                    Some(url)
                }
            };
            s.entries.push(Entry { target_id: t.id.clone(), session, connection: None, tasks: vec![] });
            self.publish(events);
            (id, url)
        };
        if let Some(url) = url {
            let this = self.clone();
            tokio::spawn(async move { this.handshake(id, url).await });
        }
    }

    /// The user accepted the exclusive connection of a session awaiting consent (SPEC-0041).
    /// Any other state: nothing happens.
    pub fn consent(self: &Arc<Self>, id: &SessionId) {
        let url = {
            let mut s = self.lock();
            let Some(i) = s.find(id) else { return };
            let session = &mut s.entries[i].session;
            if !session.consent() {
                return;
            }
            session.url().cloned()
        };
        if let Some(url) = url {
            let (this, id) = (self.clone(), id.clone());
            tokio::spawn(async move { this.handshake(id, url).await });
        }
    }

    fn fail(&self, id: &SessionId, reason: String) {
        let mut s = self.lock();
        if let Some(i) = s.find(id) {
            let events = s.entries[i].session.fail(reason);
            self.publish(events);
        }
    }

    async fn handshake(self: Arc<Self>, id: SessionId, url: DebuggerUrl) {
        let connection = match tokio::time::timeout(self.handshake_timeout, self.gateway.connect(&url)).await {
            Err(_) => {
                let secs = self.handshake_timeout.as_secs();
                return self.fail(&id, format!("tempo esgotado ({secs} s)"));
            }
            Ok(Err(e)) => return self.fail(&id, e.0),
            Ok(Ok(c)) => c,
        };
        if let Some(rejected) = self.finish_connect(&id, connection) {
            rejected.close().await; // removed or ended while handshaking
        }
    }

    /// Applies a finished handshake; hands the connection back when it is no longer wanted.
    fn finish_connect(
        self: &Arc<Self>,
        id: &SessionId,
        connection: Arc<dyn CdpConnection>,
    ) -> Option<Arc<dyn CdpConnection>> {
        let mut s = self.lock();
        let Some(i) = s.find(id) else { return Some(connection) };
        if s.entries[i].session.state() != DebugSessionState::Connecting {
            return Some(connection);
        }
        let events = s.entries[i].session.connect();
        self.publish(events);
        // Only after `Connected` is out: the metadata never delays it (SPEC-0026).
        let (this, sid, conn) = (self.clone(), id.clone(), connection.clone());
        let metadata_task = tokio::spawn(async move { this.watch_metadata(&sid, conn.as_ref()).await });
        let (this, sid, conn) = (self.clone(), id.clone(), connection.clone());
        let closed_task = tokio::spawn(async move {
            conn.closed().await;
            this.disconnect(&sid);
        });
        let entry = &mut s.entries[i];
        entry.connection = Some(connection);
        entry.tasks = vec![closed_task, metadata_task];
        if s.active.is_none() {
            s.active = Some(id.clone());
        }
        None
    }

    /// Enables `ReactNativeApplication` and applies its first metadata event.
    /// Without the domain, or on failure, platform and version stay absent, silently.
    async fn watch_metadata(&self, id: &SessionId, conn: &dyn CdpConnection) {
        let mut rx = conn.events(); // before enabling: the event answers the enable
        let enable = conn.call("ReactNativeApplication.enable", json!({}));
        if !matches!(tokio::time::timeout(METADATA_CALL_TIMEOUT, enable).await, Ok(Ok(_))) {
            return;
        }
        let params = loop {
            match rx.recv().await {
                Ok(e) if e.method == "ReactNativeApplication.metadataUpdated" => break e.params,
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => return,
            }
        };
        let (platform, version) = metadata_of(&params);
        let mut s = self.lock();
        if let Some(i) = s.find(id) {
            let events = s.entries[i].session.resolve_metadata(platform.as_deref(), version.as_deref());
            self.publish(events);
        }
    }

    fn disconnect(&self, id: &SessionId) {
        let (connection, tasks) = {
            let mut s = self.lock();
            let Some(i) = s.find(id) else { return };
            let events = s.entries[i].session.disconnect();
            if events.is_empty() {
                return;
            }
            let entry = &mut s.entries[i];
            let connection = entry.connection.take();
            let tasks = std::mem::take(&mut entry.tasks);
            self.publish(events);
            if s.active.as_ref() == Some(id) {
                s.active = s.latest_connected();
            }
            evict_old_disconnected(&mut s);
            (connection, tasks)
        };
        // The closing task may be the caller: abort the others, close in the background.
        for t in tasks {
            t.abort();
        }
        if let Some(c) = connection {
            tokio::spawn(async move { c.close().await });
        }
    }
}

/// Platform and React Native version of `ReactNativeApplication.metadataUpdated`.
/// The version comes as text or as `{major, minor, patch, prerelease}`.
pub fn metadata_of(params: &Value) -> (Option<String>, Option<String>) {
    let platform = params["platform"].as_str().map(str::to_string);
    let v = &params["reactNativeVersion"];
    let version = match v {
        Value::String(s) => Some(s.clone()),
        Value::Object(_) => match (v["major"].as_i64(), v["minor"].as_i64(), v["patch"].as_i64()) {
            (Some(major), Some(minor), Some(patch)) => {
                Some(version_text(major, minor, patch, v["prerelease"].as_str()))
            }
            _ => None,
        },
        _ => None,
    };
    (platform, version)
}

fn evict_old_disconnected(s: &mut State) {
    let gone: Vec<SessionId> = s
        .entries
        .iter()
        .filter(|e| e.session.state() == DebugSessionState::Disconnected)
        .map(|e| e.session.session_id.clone())
        .collect();
    let excess = gone.len().saturating_sub(MAX_RETAINED_DISCONNECTED);
    for id in gone.into_iter().take(excess) {
        s.entries.retain(|e| e.session.session_id != id);
    }
}

fn view(s: &DebugSession) -> SessionView {
    SessionView {
        id: s.session_id.clone(),
        name: s.name.clone(),
        status: match s.state() {
            DebugSessionState::Discovered | DebugSessionState::Connecting => SessionStatus::Connecting,
            DebugSessionState::AwaitingConsent => SessionStatus::AwaitingConsent,
            DebugSessionState::Connected => SessionStatus::Connected,
            DebugSessionState::Failed => SessionStatus::Failed,
            DebugSessionState::Disconnected => SessionStatus::Disconnected,
        },
        failure_reason: s.failure_reason().map(str::to_string),
        target: s.target().clone(),
    }
}

#[async_trait]
impl CdpChannels for SessionService {
    fn channel_of(&self, id: &SessionId) -> Option<Arc<dyn CdpChannel>> {
        let s = self.lock();
        let i = s.find(id)?;
        let c: Arc<dyn CdpChannel> = s.entries[i].connection.clone()?;
        Some(c)
    }
}
