//! SPEC-0003 e SPEC-0011: debug console, ponta a ponta contra um Metro falso.
mod support;

use rask::contexts::console::application::{ConsoleFilter, ConsoleService, Expansion};
use rask::contexts::console::domain::{EvaluationState, LogLevel, LogSource, StructuredValue};
use rask::contexts::console::infrastructure::CdpConsoleGateway;
use rask::contexts::session::application::CdpChannels;
use rask::shared_kernel::{AtomicFile, EventBus, LocalAppendFile, SessionId};
use serde_json::{Value, json};
use std::sync::Arc;
use support::{FakeMetro, wait_until};

struct Rig {
    metro: FakeMetro,
    console: Arc<ConsoleService>,
    id: SessionId,
}

async fn rig() -> Rig {
    let (metro, bus) = (FakeMetro::start().await, EventBus::default());
    let sessions = support::sessions(&metro, &bus);
    let channels: Arc<dyn CdpChannels> = sessions.clone();
    let console = ConsoleService::new(
        Arc::new(CdpConsoleGateway::new(channels)),
        Arc::new(AtomicFile),
        Arc::new(LocalAppendFile),
        bus,
    );
    console.start();
    let id = support::connect(&metro, &sessions).await;
    wait_until("Runtime.enable", || async { !metro.calls_of("Runtime.enable").is_empty() }).await;
    Rig { metro, console, id }
}

fn s(v: &str) -> Value {
    json!({"type": "string", "value": v})
}

impl Rig {
    fn log(&self, kind: &str, args: Vec<Value>) {
        self.metro.push_event("Runtime.consoleAPICalled", json!({"type": kind, "args": args, "timestamp": 1.8e12}));
    }

    async fn wait_total(&self, n: usize) {
        wait_until(&format!("{n} entries"), || async { self.console.view(&self.id).total_count >= n }).await;
    }
}

#[tokio::test]
async fn spec_0003_ca_01_console_log_becomes_a_console_entry() {
    let r = rig().await;
    r.log("log", vec![s("olá"), json!({"type": "number", "value": 1, "description": "1"})]);
    r.wait_total(1).await;
    let e = r.console.view(&r.id).entries[0].clone();
    assert_eq!((e.source, e.level, e.message.as_str()), (LogSource::Console, LogLevel::Log, "olá 1"));
    assert_eq!(e.timestamp, 1_800_000_000_000);
}

#[tokio::test]
async fn spec_0003_ca_05_uncaught_exception_becomes_an_error_entry() {
    let r = rig().await;
    r.metro.push_event(
        "Runtime.exceptionThrown",
        json!({"timestamp": 0, "exceptionDetails": {"text": "Uncaught", "exception": {
            "type": "object", "subtype": "error", "description": "Error: falhou"
        }, "stackTrace": {"callFrames": [{"functionName": "salvar", "url": "http://localhost:8081/index.bundle", "lineNumber": 0, "columnNumber": 9}]}}}),
    );
    r.wait_total(1).await;
    let e = r.console.view(&r.id).entries[0].clone();
    assert_eq!(
        (e.source, e.level, e.message.as_str()),
        (LogSource::Exception, LogLevel::Error, "Uncaught Error: falhou")
    );
    assert_eq!(e.stack_trace, ["at salvar (http://localhost:8081/index.bundle:1:10)"]);
}

#[tokio::test]
async fn spec_0003_ca_08_level_filter_hides_and_restores_entries_without_touching_the_buffer() {
    let r = rig().await;
    r.log("log", vec![s("info line")]);
    r.log("error", vec![s("error line")]);
    r.wait_total(2).await;
    r.console.set_filter(&r.id, ConsoleFilter { min_level: LogLevel::Warning, ..Default::default() });
    let v = r.console.view(&r.id);
    assert_eq!((v.entries.len(), v.total_count), (1, 2));
    r.console.set_filter(&r.id, ConsoleFilter::default());
    assert_eq!(r.console.view(&r.id).entries.len(), 2);
}

#[tokio::test]
async fn spec_0003_ca_09_and_10_evaluation_succeeds_or_fails_with_the_runtime_message() {
    let r = rig().await;
    r.metro.set_custom(|m, p| {
        (m == "Runtime.evaluate").then(|| match p["expression"].as_str() {
            Some("1 + 1") => Ok(json!({"result": {"type": "number", "value": 2, "description": "2"}})),
            _ => Ok(json!({"result": {"type": "object"}, "exceptionDetails": {"text": "Uncaught", "exception": {
                "type": "object", "subtype": "error", "description": "ReferenceError: Property 'naoExiste' doesn't exist"
            }}})),
        })
    });
    r.console.evaluate(&r.id, "1 + 1").await;
    r.console.evaluate(&r.id, "naoExiste").await;
    let ev = r.console.evaluations(&r.id);
    assert_eq!((ev[0].state, ev[0].result_text.as_deref()), (EvaluationState::Succeeded, Some("2")));
    assert_eq!(
        (ev[1].state, ev[1].error_text.as_deref()),
        (EvaluationState::Failed, Some("ReferenceError: Property 'naoExiste' doesn't exist"))
    );
    assert_eq!(r.metro.calls_of("Runtime.evaluate")[0]["silent"], true);
}

#[tokio::test]
async fn spec_0003_ca_11_blank_expression_makes_no_runtime_call() {
    let r = rig().await;
    r.console.evaluate(&r.id, "   ").await;
    assert!(r.console.evaluations(&r.id).is_empty());
    assert!(r.metro.calls_of("Runtime.evaluate").is_empty());
}

#[tokio::test]
async fn spec_0003_ca_12_clear_empties_the_buffer_and_new_entries_keep_coming() {
    let r = rig().await;
    r.log("log", vec![s("a")]);
    r.wait_total(1).await;
    r.console.clear(&r.id);
    assert_eq!(r.console.view(&r.id).total_count, 0);
    r.log("log", vec![s("b")]);
    r.wait_total(1).await;
    assert_eq!(r.console.view(&r.id).entries[0].message, "b");
}

fn object_arg(id: &str) -> Value {
    json!({"type": "object", "objectId": id, "description": "Object"})
}

fn object_id(r: &Rig) -> String {
    let e = r.console.view(&r.id).entries[0].clone();
    let Some(StructuredValue::Fields(fields)) = &e.details else { panic!("no details") };
    let Some((_, StructuredValue::Object { id, .. })) =
        fields.iter().find(|(_, v)| matches!(v, StructuredValue::Object { .. }))
    else {
        panic!("no object")
    };
    id.clone()
}

#[tokio::test]
async fn spec_0011_ca_03_expanding_reads_the_own_properties() {
    let r = rig().await;
    r.metro.set_custom(|m, p| {
        (m == "Runtime.getProperties" && p["objectId"] == "obj-9")
            .then(|| Ok(json!({"result": [{"name": "message", "value": {"type": "string", "value": "boom"}}]})))
    });
    r.log("log", vec![s("pedido"), object_arg("obj-9")]);
    r.wait_total(1).await;
    let obj = object_id(&r);
    r.console.expand_object(&r.id, &obj).await;
    assert_eq!(r.metro.calls_of("Runtime.getProperties").last().unwrap()["ownProperties"], true);
    assert_eq!(
        r.console.expansion(&r.id, &obj),
        Some(Expansion::Loaded(vec![("message".into(), StructuredValue::Text("boom".into()))]))
    );
}

#[tokio::test]
async fn spec_0011_ca_04_a_released_object_is_unavailable_without_error() {
    let r = rig().await;
    r.metro.set_custom(|m, _| (m == "Runtime.getProperties").then(|| Err((-32000, "Could not find object".into()))));
    r.log("log", vec![object_arg("obj-1")]);
    r.wait_total(1).await;
    let obj = object_id(&r);
    r.console.expand_object(&r.id, &obj).await;
    assert_eq!(r.console.expansion(&r.id, &obj), Some(Expansion::Unavailable));
    assert_eq!(r.console.view(&r.id).total_count, 1);
}
