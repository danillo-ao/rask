//! Adaptador do debug console sobre o CDP do Hermes (SPEC-0003 e SPEC-0011 seção 7).
use super::application::{ConsoleGateway, EvaluationOutcome};
use super::domain::{LogLevel, LogRecord, LogSource, StructuredValue};
use crate::contexts::session::public::{CdpCallError, CdpChannel, CdpChannels};
use crate::shared_kernel::{SessionId, now_ms};
use async_trait::async_trait;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{broadcast, mpsc};

pub const EVALUATION_TIMEOUT: Duration = Duration::from_secs(5);
pub const EXPANSION_TIMEOUT: Duration = Duration::from_secs(5);
/// Object group of the results of Rask's evaluations.
const OBJECT_GROUP: &str = "rask";
/// Before 2001 in epoch ms: the runtime sent a monotonic clock, not wall time.
const MIN_EPOCH_MS: f64 = 1e12;

fn time_of(t: &Value) -> i64 {
    t.as_f64().filter(|t| *t >= MIN_EPOCH_MS).map_or_else(now_ms, |t| t as i64)
}

/// A `RemoteObject` as `console.log` prints it: strings bare, the rest by description.
pub fn text_of(o: &Value) -> String {
    if o["subtype"] == "null" {
        return "null".into();
    }
    match (&o["value"], o["description"].as_str(), o["unserializableValue"].as_str()) {
        (Value::String(s), ..) => s.clone(),
        (_, Some(d), _) => d.into(),
        (_, _, Some(u)) => u.into(),
        (v, ..) if !v.is_null() => v.to_string(),
        _ => o["type"].as_str().unwrap_or("undefined").into(),
    }
}

/// `{a: 1, b: "x"}` or `[1, 2, …]` from the object's preview, its description without one.
pub fn preview_of(o: &Value) -> String {
    let p = &o["preview"];
    let Some(props) = p["properties"].as_array() else { return text_of(o) };
    let array = p["subtype"] == "array";
    let mut items: Vec<String> = props
        .iter()
        .map(|q| {
            let v = q["value"].as_str().unwrap_or_else(|| q["type"].as_str().unwrap_or(""));
            let v = if q["type"] == "string" { format!("\"{v}\"") } else { v.to_string() };
            if array { v } else { format!("{}: {v}", q["name"].as_str().unwrap_or("?")) }
        })
        .collect();
    if p["overflow"] == true {
        items.push("…".into());
    }
    if array { format!("[{}]", items.join(", ")) } else { format!("{{{}}}", items.join(", ")) }
}

/// Objects stay expandable by id; everything else is plain text.
pub fn value_of(o: &Value) -> StructuredValue {
    match o["objectId"].as_str() {
        Some(id) => StructuredValue::Object { id: id.into(), preview: preview_of(o) },
        None => StructuredValue::Text(text_of(o)),
    }
}

fn short_text(o: &Value) -> String {
    if o["objectId"].is_string() { preview_of(o) } else { text_of(o) }
}

/// The arguments of a `console.*` call as one line, applying the format
/// specifiers of a leading string; `%c` styles are dropped (SPEC-0003 section 5).
pub fn message_of(args: &[Value]) -> String {
    let mut rest = args.iter();
    let mut parts = vec![];
    if let Some(fmt) = args.first().and_then(|a| a["value"].as_str()).filter(|_| args[0]["type"] == "string") {
        rest.next();
        let mut out = String::new();
        let mut chars = fmt.chars().peekable();
        while let Some(c) = chars.next() {
            match (c, chars.peek().copied()) {
                ('%', Some('%')) => {
                    chars.next();
                    out.push('%');
                }
                ('%', Some(spec @ ('s' | 'd' | 'i' | 'f' | 'o' | 'O' | 'c'))) => {
                    chars.next();
                    match rest.next() {
                        Some(_) if spec == 'c' => {}
                        Some(a) => out.push_str(&short_text(a)),
                        None => out.extend(['%', spec]),
                    }
                }
                _ => out.push(c),
            }
        }
        parts.push(out);
    }
    parts.extend(rest.map(short_text));
    parts.join(" ")
}

/// `at fn (url:line:column)`, one-based, top first.
pub fn frames_of(stack: &Value) -> Vec<String> {
    let frames = stack["callFrames"].as_array().map_or(&[][..], Vec::as_slice);
    frames
        .iter()
        .map(|f| {
            let name = f["functionName"].as_str().filter(|n| !n.is_empty()).unwrap_or("(anonymous)");
            match f["url"].as_str().filter(|u| !u.is_empty()) {
                Some(url) => {
                    let n = |k: &str| f[k].as_i64().unwrap_or(0) + 1;
                    format!("at {name} ({url}:{}:{})", n("lineNumber"), n("columnNumber"))
                }
                None => format!("at {name}"),
            }
        })
        .collect()
}

/// `Runtime.consoleAPICalled` to a record; `None` for calls that print nothing.
pub fn console_record(p: &Value) -> Option<LogRecord> {
    let kind = p["type"].as_str()?;
    if matches!(kind, "endGroup" | "clear" | "profile" | "profileEnd") {
        return None;
    }
    let args = p["args"].as_array().map_or(&[][..], Vec::as_slice);
    let level = LogLevel::of_console_call(kind);
    let message = match kind {
        "assert" => format!("Assertion failed: {}", message_of(args)),
        _ => message_of(args),
    };
    let traced = level >= LogLevel::Warning || kind == "trace";
    let objects = args.iter().any(|a| a["objectId"].is_string());
    Some(LogRecord {
        timestamp: time_of(&p["timestamp"]),
        source: LogSource::Console,
        level,
        message,
        error: None,
        stack_trace: if traced { frames_of(&p["stackTrace"]) } else { vec![] },
        details: objects.then(|| {
            StructuredValue::Fields(args.iter().enumerate().map(|(i, a)| (i.to_string(), value_of(a))).collect())
        }),
    })
}

/// `Runtime.exceptionThrown` to a record: `Uncaught Error: boom`, with its frames.
pub fn exception_record(p: &Value) -> Option<LogRecord> {
    let d = p["exceptionDetails"].as_object()?;
    let null = Value::Null;
    let exception = d.get("exception").unwrap_or(&null);
    let text = d.get("text").and_then(Value::as_str).unwrap_or("Uncaught");
    let description = (!exception.is_null()).then(|| text_of(exception));
    let mut lines = description.as_deref().unwrap_or("").lines();
    let message = match lines.next() {
        Some(first) if !text.contains(first) => format!("{text} {first}"),
        _ => text.to_string(),
    };
    let mut stack_trace = frames_of(d.get("stackTrace").unwrap_or(&null));
    if stack_trace.is_empty() {
        stack_trace = lines.map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect();
    }
    Some(LogRecord {
        timestamp: time_of(&p["timestamp"]),
        source: LogSource::Exception,
        level: LogLevel::Error,
        message,
        error: None,
        stack_trace,
        details: exception["objectId"]
            .is_string()
            .then(|| StructuredValue::Fields(vec![("exception".into(), value_of(exception))])),
    })
}

async fn run_collect(channel: Arc<dyn CdpChannel>, tx: mpsc::UnboundedSender<LogRecord>) {
    let mut events = channel.events(); // subscribe before enabling: no event is missed
    if channel.call("Runtime.enable", json!({})).await.is_err() {
        return;
    }
    loop {
        tokio::select! {
            ev = events.recv() => {
                let ev = match ev {
                    Ok(e) => e,
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => return,
                };
                let record = match ev.method.as_str() {
                    "Runtime.consoleAPICalled" => console_record(&ev.params),
                    "Runtime.exceptionThrown" => exception_record(&ev.params),
                    _ => None,
                };
                if record.is_some_and(|r| tx.send(r).is_err()) {
                    return;
                }
            }
            () = tx.closed() => return,
        }
    }
}

pub struct CdpConsoleGateway {
    channels: Arc<dyn CdpChannels>,
}

impl CdpConsoleGateway {
    pub fn new(channels: Arc<dyn CdpChannels>) -> Self {
        Self { channels }
    }
}

/// `Runtime.getProperties` as name/value pairs; accessors without a value show as `(getter)`.
pub fn properties_of(r: &Value) -> Vec<(String, StructuredValue)> {
    let props = r["result"].as_array().map_or(&[][..], Vec::as_slice);
    props
        .iter()
        .filter(|p| p["name"] != "__proto__")
        .map(|p| {
            let name = p["name"].as_str().unwrap_or("?").to_string();
            let value =
                if p["value"].is_object() { value_of(&p["value"]) } else { StructuredValue::Text("(getter)".into()) };
            (name, value)
        })
        .collect()
}

fn outcome_of(r: &Value) -> EvaluationOutcome {
    if let Some(d) = r["exceptionDetails"].as_object() {
        let text = d.get("exception").map(text_of).or_else(|| d.get("text").and_then(Value::as_str).map(Into::into));
        return EvaluationOutcome::Failed(text.unwrap_or_else(|| "Erro de avaliação.".into()));
    }
    EvaluationOutcome::Succeeded(short_text(&r["result"]))
}

#[async_trait]
impl ConsoleGateway for CdpConsoleGateway {
    fn collect(&self, id: &SessionId) -> mpsc::UnboundedReceiver<LogRecord> {
        let (tx, rx) = mpsc::unbounded_channel();
        if let Some(channel) = self.channels.channel_of(id) {
            tokio::spawn(run_collect(channel, tx));
        }
        rx
    }

    async fn expand_object(&self, id: &SessionId, object_id: &str) -> Option<Vec<(String, StructuredValue)>> {
        let params = json!({"objectId": object_id, "ownProperties": true, "generatePreview": true});
        let call = self.channels.call(id, "Runtime.getProperties", params);
        // Timeout or protocol error: the object was released.
        let r = tokio::time::timeout(EXPANSION_TIMEOUT, call).await.ok()?.ok()?;
        Some(properties_of(&r))
    }

    async fn evaluate(&self, id: &SessionId, expression: &str) -> EvaluationOutcome {
        use EvaluationOutcome::Failed;
        let params = json!({
            "expression": expression,
            "objectGroup": OBJECT_GROUP,
            "generatePreview": true,
            "silent": true,
        });
        match tokio::time::timeout(EVALUATION_TIMEOUT, self.channels.call(id, "Runtime.evaluate", params)).await {
            Err(_) => Failed(format!("Tempo esgotado ({} s).", EVALUATION_TIMEOUT.as_secs())),
            Ok(Ok(r)) => outcome_of(&r),
            Ok(Err(CdpCallError::Closed)) => Failed("Sessão desconectada.".into()),
            Ok(Err(CdpCallError::Protocol { message, .. })) => Failed(message),
            Ok(Err(e)) => Failed(e.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &str) -> Value {
        json!({"type": "string", "value": v})
    }

    #[test]
    fn spec_0003_ca_03_arguments_join_and_format_specifiers_apply() {
        let n = json!({"type": "number", "value": 42, "description": "42"});
        assert_eq!(message_of(&[s("a"), n.clone(), json!({"type": "undefined"})]), "a 42 undefined");
        assert_eq!(message_of(&[s("%cuser %s is %d%%"), s("color: red"), s("ana"), n]), "user ana is 42%");
        assert_eq!(message_of(&[s("falta %s")]), "falta %s");
        assert_eq!(message_of(&[json!({"type": "object", "subtype": "null", "value": null})]), "null");
    }

    #[test]
    fn spec_0011_ca_01_object_arguments_become_expandable_details() {
        let obj = json!({
            "type": "object", "objectId": "1", "description": "Object",
            "preview": {"properties": [{"name": "id", "type": "number", "value": "7"}, {"name": "n", "type": "string", "value": "x"}]}
        });
        let r = console_record(&json!({"type": "log", "args": [s("user"), obj], "timestamp": 1.8e12})).unwrap();
        assert_eq!(r.message, "user {id: 7, n: \"x\"}");
        assert_eq!(r.timestamp, 1_800_000_000_000);
        let Some(StructuredValue::Fields(f)) = r.details else { panic!("no details") };
        assert_eq!(f[1], ("1".into(), StructuredValue::Object { id: "1".into(), preview: "{id: 7, n: \"x\"}".into() }));
        let plain = console_record(&json!({"type": "log", "args": [s("oi")]})).unwrap();
        assert!(plain.details.is_none() && plain.stack_trace.is_empty());
    }

    #[test]
    fn spec_0003_ca_04_warnings_keep_their_frames() {
        let stack = json!({"callFrames": [
            {"functionName": "load", "url": "http://localhost:8081/index.bundle", "lineNumber": 9, "columnNumber": 4},
            {"functionName": "", "url": "", "lineNumber": 0, "columnNumber": 0}
        ]});
        let r = console_record(&json!({"type": "warning", "args": [s("lento")], "stackTrace": stack})).unwrap();
        assert_eq!(r.level, LogLevel::Warning);
        assert_eq!(r.stack_trace, ["at load (http://localhost:8081/index.bundle:10:5)", "at (anonymous)"]);
        assert!(console_record(&json!({"type": "endGroup", "args": []})).is_none());
    }

    #[test]
    fn spec_0003_ca_05_uncaught_exception_is_an_error_entry() {
        let r = exception_record(&json!({"timestamp": 0, "exceptionDetails": {
            "text": "Uncaught",
            "exception": {"type": "object", "subtype": "error", "objectId": "9", "description": "TypeError: boom\n    at f (a.js:1:1)"}
        }}))
        .unwrap();
        assert_eq!(
            (r.source, r.level, r.message.as_str()),
            (LogSource::Exception, LogLevel::Error, "Uncaught TypeError: boom")
        );
        assert_eq!(r.stack_trace, ["at f (a.js:1:1)"]);
        assert!(r.details.is_some());
    }

    #[test]
    fn spec_0003_evaluation_outcome_reads_result_or_exception() {
        let ok = outcome_of(&json!({"result": {"type": "number", "value": 2, "description": "2"}}));
        assert!(matches!(ok, EvaluationOutcome::Succeeded(t) if t == "2"));
        let err = outcome_of(
            &json!({"result": {}, "exceptionDetails": {"text": "Uncaught", "exception": {"type": "object", "description": "ReferenceError: x is not defined"}}}),
        );
        assert!(matches!(err, EvaluationOutcome::Failed(t) if t == "ReferenceError: x is not defined"));
    }

    #[test]
    fn spec_0011_ca_02_properties_skip_the_prototype() {
        let props = properties_of(&json!({"result": [
            {"name": "a", "value": {"type": "number", "value": 1, "description": "1"}},
            {"name": "b", "get": {"type": "function"}},
            {"name": "__proto__", "value": {"type": "object", "objectId": "p"}}
        ]}));
        assert_eq!(
            props,
            [("a".into(), StructuredValue::Text("1".into())), ("b".into(), StructuredValue::Text("(getter)".into()))]
        );
    }
}
