//! Agregado DebugSession (glossário: Sessão de debug). Rust puro: sem I/O.
use crate::shared_kernel::SessionId;

/// Events published by Session.
#[derive(Clone, Debug, PartialEq)]
pub enum SessionEvent {
    Discovered {
        session_id: SessionId,
        name: String,
    },
    Connected {
        session_id: SessionId,
    },
    ConnectionFailed {
        session_id: SessionId,
        reason: String,
    },
    /// SPEC-0026: once from Metro's list, again when the app's metadata arrives.
    TargetResolved {
        session_id: SessionId,
        target: SessionTarget,
    },
    Disconnected {
        session_id: SessionId,
    },
}

/// Device, platform and versions of the app (glossary: Alvo da sessão).
/// Each field is set at most once; blanks stay absent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionTarget {
    pub device_name: Option<String>,
    /// Bundle id or package name, as `com.example.app`.
    pub app_id: Option<String>,
    /// `android` or `ios`.
    pub platform: Option<String>,
    /// As `0.85.0`.
    pub react_native_version: Option<String>,
}

fn set_once(field: &mut Option<String>, value: Option<&str>) -> bool {
    let Some(v) = value.map(str::trim).filter(|v| !v.is_empty()) else { return false };
    if field.is_some() {
        return false;
    }
    *field = Some(v.to_string());
    true
}

/// Rask only talks to loopback: the host of Metro's list is never a setting (SPEC-0044 section 9).
pub const METRO_HOST: &str = "localhost";

/// TCP port of `localhost` where Rask looks for Metro, 1 to 65535 (glossary: Porta do Metro).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MetroPort(u16);

impl MetroPort {
    /// Where Metro listens by default, for React Native CLI and Expo alike.
    pub const DEFAULT: Self = Self(8081);

    pub fn new(port: u16) -> Option<Self> {
        (port != 0).then_some(Self(port))
    }

    /// Decimal digits, surrounding spaces ignored; anything else is no port (SPEC-0044 CA-01).
    pub fn parse(text: &str) -> Option<Self> {
        let digits = text.trim();
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Self::new(digits.parse().ok()?)
    }

    pub fn get(self) -> u16 {
        self.0
    }
}

impl Default for MetroPort {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl std::fmt::Display for MetroPort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// One debuggable page Metro lists in `/json/list` (glossary: Alvo do Metro).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetroTarget {
    /// Stable while the app runs; may come back after the app restarts.
    pub id: String,
    pub title: String,
    pub app_id: Option<String>,
    pub device_name: Option<String>,
    pub debugger_url: String,
    /// `reactNative.capabilities.supportsMultipleDebuggers`.
    pub multiple_debuggers: bool,
}

/// CDP endpoint of a target, normalized to `ws(s)://host[:port]/path?query`.
/// Only local hosts are accepted (SPEC-0002 section 5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DebuggerUrl(String);

impl DebuggerUrl {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        use url::Host;
        let invalid = || "URL do debugger inválida".to_string();
        let mut url = url::Url::parse(raw.trim()).map_err(|_| invalid())?;
        let scheme = match url.scheme() {
            "ws" | "http" => "ws",
            "wss" | "https" => "wss",
            _ => return Err(invalid()),
        };
        match url.host() {
            Some(Host::Ipv4(a)) if a.is_loopback() => {}
            Some(Host::Ipv6(a)) if a.is_loopback() => {}
            Some(Host::Domain("localhost")) => {}
            Some(_) => return Err("host não local".to_string()),
            None => return Err(invalid()),
        }
        url.set_scheme(scheme).map_err(|()| invalid())?;
        url.set_fragment(None);
        Ok(Self(url.to_string()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DebugSessionState {
    Discovered,
    /// The page takes one debugger at a time: connecting waits for the user (SPEC-0041).
    AwaitingConsent,
    Connecting,
    Connected,
    Failed,
    Disconnected,
}

/// Aggregate. Every transition returns the events it caused; an illegal
/// transition changes nothing and returns no events. `Disconnected` is terminal.
#[derive(Debug)]
pub struct DebugSession {
    pub session_id: SessionId,
    pub name: String,
    state: DebugSessionState,
    url: Option<DebuggerUrl>,
    failure_reason: Option<String>,
    target: SessionTarget,
}

impl DebugSession {
    pub fn new(session_id: SessionId, name: String) -> Self {
        Self {
            session_id,
            name,
            state: DebugSessionState::Discovered,
            url: None,
            failure_reason: None,
            target: SessionTarget::default(),
        }
    }

    /// A session for a page Metro listed, with what the list says about the device.
    /// `session_id` is new for every connection, so a page that comes back is a new session.
    pub fn of(t: &MetroTarget, session_id: SessionId) -> Self {
        let name = match t.title.trim() {
            "" => t.app_id.clone().unwrap_or_else(|| t.id.clone()),
            title => title.to_string(),
        };
        let mut s = Self::new(session_id, name);
        set_once(&mut s.target.device_name, t.device_name.as_deref());
        set_once(&mut s.target.app_id, t.app_id.as_deref());
        s
    }

    pub fn state(&self) -> DebugSessionState {
        self.state
    }
    pub fn url(&self) -> Option<&DebuggerUrl> {
        self.url.as_ref()
    }
    pub fn failure_reason(&self) -> Option<&str> {
        self.failure_reason.as_deref()
    }
    pub fn target(&self) -> &SessionTarget {
        &self.target
    }

    pub fn discovered(&self) -> Vec<SessionEvent> {
        let mut events =
            vec![SessionEvent::Discovered { session_id: self.session_id.clone(), name: self.name.clone() }];
        if self.target != SessionTarget::default() {
            events.push(SessionEvent::TargetResolved {
                session_id: self.session_id.clone(),
                target: self.target.clone(),
            });
        }
        events
    }

    pub fn start_connecting(&mut self, url: DebuggerUrl) {
        if self.state != DebugSessionState::Discovered {
            return;
        }
        self.url = Some(url);
        self.state = DebugSessionState::Connecting;
    }

    /// For a page without `supportsMultipleDebuggers`: no socket until the user consents.
    pub fn await_consent(&mut self, url: DebuggerUrl) {
        if self.state != DebugSessionState::Discovered {
            return;
        }
        self.url = Some(url);
        self.state = DebugSessionState::AwaitingConsent;
    }

    /// The user accepted the exclusive connection; `false` (and no change) in any other state.
    pub fn consent(&mut self) -> bool {
        if self.state != DebugSessionState::AwaitingConsent {
            return false;
        }
        self.state = DebugSessionState::Connecting;
        true
    }

    pub fn fail(&mut self, reason: String) -> Vec<SessionEvent> {
        if !matches!(self.state, DebugSessionState::Discovered | DebugSessionState::Connecting) {
            return vec![];
        }
        self.state = DebugSessionState::Failed;
        self.failure_reason = Some(reason.clone());
        vec![SessionEvent::ConnectionFailed { session_id: self.session_id.clone(), reason }]
    }

    pub fn connect(&mut self) -> Vec<SessionEvent> {
        if self.state != DebugSessionState::Connecting {
            return vec![];
        }
        self.state = DebugSessionState::Connected;
        vec![SessionEvent::Connected { session_id: self.session_id.clone() }]
    }

    /// The app's metadata arrived (`ReactNativeApplication.metadataUpdated`); no event when nothing changed.
    pub fn resolve_metadata(
        &mut self,
        platform: Option<&str>,
        react_native_version: Option<&str>,
    ) -> Vec<SessionEvent> {
        if self.state != DebugSessionState::Connected {
            return vec![];
        }
        let changed = set_once(&mut self.target.platform, platform)
            | set_once(&mut self.target.react_native_version, react_native_version);
        if !changed {
            return vec![];
        }
        vec![SessionEvent::TargetResolved { session_id: self.session_id.clone(), target: self.target.clone() }]
    }

    pub fn disconnect(&mut self) -> Vec<SessionEvent> {
        if self.state == DebugSessionState::Disconnected {
            return vec![];
        }
        self.state = DebugSessionState::Disconnected;
        vec![SessionEvent::Disconnected { session_id: self.session_id.clone() }]
    }
}

/// `reactNativeVersion` of the metadata (`{major, minor, patch, prerelease}`) as `0.85.0` or `0.85.0-rc.1`.
pub fn version_text(major: i64, minor: i64, patch: i64, prerelease: Option<&str>) -> String {
    match prerelease.filter(|p| !p.is_empty()) {
        Some(p) => format!("{major}.{minor}.{patch}-{p}"),
        None => format!("{major}.{minor}.{patch}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_0044_ca_01_reads_metro_ports() {
        for (text, port) in [("8081", 8081), (" 19000 ", 19000), ("1", 1), ("65535", 65535)] {
            assert_eq!(MetroPort::parse(text).map(MetroPort::get), Some(port), "{text:?}");
        }
        for bad in ["", "0", "65536", "-1", "80a", "8081.0", "+8081", "99999999999999999999"] {
            assert_eq!(MetroPort::parse(bad), None, "{bad:?}");
        }
        assert_eq!(MetroPort::default().to_string(), "8081");
    }

    fn target(id: &str) -> MetroTarget {
        MetroTarget {
            id: id.into(),
            title: "app".into(),
            app_id: Some("com.example.app".into()),
            device_name: Some("Pixel 8".into()),
            debugger_url: "ws://localhost:8081/inspector/debug?device=d&page=1".into(),
            multiple_debuggers: true,
        }
    }

    fn connected() -> DebugSession {
        let mut s = DebugSession::of(&target("d-1"), SessionId("d-1#1".into()));
        s.start_connecting(DebuggerUrl::parse("ws://127.0.0.1:8081/inspector/debug?page=1").unwrap());
        s.connect();
        s
    }

    #[test]
    fn spec_0002_ca_01_non_local_hosts_are_rejected() {
        assert_eq!(DebuggerUrl::parse("ws://192.168.0.10:8081/inspector/debug"), Err("host não local".into()));
        assert_eq!(DebuggerUrl::parse("ws://example.com/x"), Err("host não local".into()));
        assert_eq!(DebuggerUrl::parse("ftp://127.0.0.1/a"), Err("URL do debugger inválida".into()));
        assert_eq!(DebuggerUrl::parse("???"), Err("URL do debugger inválida".into()));
    }

    #[test]
    fn spec_0002_ca_02_url_keeps_path_and_query_and_becomes_ws() {
        let u = |s| DebuggerUrl::parse(s).map(|u| u.0);
        assert_eq!(
            u("http://localhost:8081/inspector/debug?device=a&page=1"),
            Ok("ws://localhost:8081/inspector/debug?device=a&page=1".into())
        );
        assert_eq!(u("https://[::1]:2/t#x"), Ok("wss://[::1]:2/t".into()));
    }

    #[test]
    fn illegal_transitions_do_nothing() {
        let mut s = DebugSession::new(SessionId("s".into()), "a".into());
        assert!(s.connect().is_empty());
        assert!(s.disconnect().len() == 1 && s.disconnect().is_empty());
        assert!(s.fail("x".into()).is_empty());
    }

    fn awaiting() -> DebugSession {
        let mut s = DebugSession::of(&target("d-1"), SessionId("d-1#1".into()));
        s.await_consent(DebuggerUrl::parse("ws://localhost:8081/inspector/debug?page=1").unwrap());
        s
    }

    #[test]
    fn spec_0041_ca_01_awaiting_consent_has_no_failure_reason() {
        let s = awaiting();
        assert_eq!((s.state(), s.failure_reason()), (DebugSessionState::AwaitingConsent, None));
        assert!(s.url().is_some());
    }

    #[test]
    fn spec_0041_ca_03_consent_starts_connecting() {
        let mut s = awaiting();
        assert!(s.consent());
        assert_eq!(s.state(), DebugSessionState::Connecting);
        assert_eq!(s.connect().len(), 1);
    }

    #[test]
    fn spec_0041_ca_05_awaiting_session_ends_when_the_page_goes() {
        let mut s = awaiting();
        assert!(matches!(s.disconnect()[..], [SessionEvent::Disconnected { .. }]));
        assert_eq!(s.state(), DebugSessionState::Disconnected);
    }

    #[test]
    fn spec_0041_ca_06_consent_outside_awaiting_changes_nothing() {
        let mut connecting = awaiting();
        connecting.consent();
        let mut failed = DebugSession::new(SessionId("f".into()), "a".into());
        failed.fail("x".into());
        let mut gone = connected();
        gone.disconnect();
        for (mut s, state) in [
            (connecting, DebugSessionState::Connecting),
            (connected(), DebugSessionState::Connected),
            (failed, DebugSessionState::Failed),
            (gone, DebugSessionState::Disconnected),
        ] {
            assert!(!s.consent());
            assert_eq!(s.state(), state);
        }
        // A connecting session cannot be sent back to waiting either.
        let mut s = connected();
        s.await_consent(DebuggerUrl::parse("ws://localhost:8081/x").unwrap());
        assert_eq!(s.state(), DebugSessionState::Connected);
    }

    #[test]
    fn spec_0026_ca_01_list_fields_come_with_the_discovery() {
        let s = DebugSession::of(&target("d-1"), SessionId("d-1#1".into()));
        let ev = s.discovered();
        assert!(matches!(&ev[1], SessionEvent::TargetResolved { target, .. }
            if target.device_name.as_deref() == Some("Pixel 8") && target.app_id.as_deref() == Some("com.example.app")));
        let bare = MetroTarget { device_name: None, app_id: None, title: " ".into(), ..target("d-2") };
        let bare = DebugSession::of(&bare, SessionId("d-2#2".into()));
        assert_eq!((bare.discovered().len(), bare.name.as_str()), (1, "d-2"));
    }

    #[test]
    fn spec_0026_ca_03_metadata_is_set_once_and_blanks_stay_absent() {
        let mut s = connected();
        assert_eq!(s.resolve_metadata(Some(" "), None), vec![]);
        assert_eq!(s.resolve_metadata(Some("android"), Some("0.85.0")).len(), 1);
        assert!(s.resolve_metadata(Some("ios"), Some("0.86.0")).is_empty());
        assert_eq!(
            (s.target().platform.as_deref(), s.target().react_native_version.as_deref()),
            (Some("android"), Some("0.85.0"))
        );
    }

    #[test]
    fn spec_0026_version_text_has_the_prerelease_when_present() {
        assert_eq!(version_text(0, 85, 1, None), "0.85.1");
        assert_eq!(version_text(0, 86, 0, Some("rc.2")), "0.86.0-rc.2");
        assert_eq!(version_text(0, 86, 0, Some("")), "0.86.0");
    }
}
