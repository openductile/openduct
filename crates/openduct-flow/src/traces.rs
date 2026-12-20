// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A run as an OpenTelemetry trace: one span for the run, one for each step under it - a loop's steps under the
//! loop - with when each started and ended, how many times it was tried, and why it failed.
//!
//! **Across systems.** A run started by a request that carries a W3C `traceparent` header goes on in that trace, under
//! the caller's span. An HTTP step sends a `traceparent` of its own span, so the service it calls can go on from
//! there. A run with no caller's trace starts one.
//!
//! **What a span holds:** names, times, counts and a failure's reason - a workflow's and a step's name, its kind, its
//! tries, an answer's status, a model's name and the tokens it used. Never what a step was given or what it gave:
//! that is in the run's history, on the broker, and stays there.
//!
//! **Where they go** is the program's to say ([`keep_in`]): each finished run is handed over as one line, an OTLP
//! `ExportTraceServiceRequest` in JSON - the form OpenTelemetry's file exporter writes and the Collector's
//! `otlp_json_file` receiver reads. With nowhere to go, nothing is made.

use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use ring::rand::{SecureRandom, SystemRandom};
use serde_json::{Value as Json, json};

use crate::run::{Outcome, RunRecord, StepRecord};

/// The trace a run is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trace {
    /// The trace's id: 32 hex digits.
    pub id: String,
    /// The run's own span: 16 hex digits.
    pub root: String,
    /// The caller's span, when the run goes on in a trace that was handed to it.
    pub parent: Option<String>,
    /// When the run started, in nanoseconds since 1970.
    pub started: u128,
    /// The workflow's name, as the run's span is named.
    pub workflow: String,
}

fn now_nanos() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

/// The end of a step, for its record.
pub(crate) fn now() -> u128 {
    now_nanos()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn random(len: usize) -> String {
    let mut bytes = vec![0_u8; len];
    // The system's randomness; were there none, the time still tells one run from the next.
    if SystemRandom::new().fill(&mut bytes).is_err() || bytes.iter().all(|b| *b == 0) {
        let at = now_nanos().to_be_bytes();
        for (b, t) in bytes.iter_mut().rev().zip(at.iter().rev()) {
            *b = *t;
        }
        if let Some(last) = bytes.last_mut() {
            *last |= 1;
        }
    }
    hex(&bytes)
}

fn is_hex(text: &str, len: usize) -> bool {
    text.len() == len
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && text.bytes().any(|b| b != b'0')
}

/// The trace and span of a W3C `traceparent` header (`00-<trace>-<span>-<flags>`); `None` for one that is not well
/// formed, which is then passed over as the standard says.
pub fn traceparent_of(header: &str) -> Option<(String, String)> {
    let mut parts = header.trim().split('-');
    let (version, trace, span, flags) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    let known = version.len() == 2 && version != "ff" && version.bytes().all(|b| b.is_ascii_hexdigit());
    // Version 00 has exactly four parts; a later one may have more.
    if !known || (version == "00" && parts.next().is_some()) || flags.len() != 2 {
        return None;
    }
    (is_hex(trace, 32) && is_hex(span, 16)).then(|| (trace.to_owned(), span.to_owned()))
}

impl Trace {
    /// The trace of a run of `workflow` started by an event with `details`: the caller's, when its request carried
    /// one, else a new one.
    pub fn begin(workflow: &str, details: &Json) -> Self {
        let handed = details
            .get("headers")
            .and_then(Json::as_object)
            .and_then(|headers| {
                headers
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case("traceparent"))
            })
            .and_then(|(_, value)| value.as_str())
            .and_then(traceparent_of);
        let (id, parent) = match handed {
            Some((trace, span)) => (trace, Some(span)),
            None => (random(16), None),
        };
        Self {
            id,
            root: random(8),
            parent,
            started: now_nanos(),
            workflow: workflow.to_owned(),
        }
    }

    /// The span of the run's step recorded `index`th: the same whenever it is asked, so a step can name its span to
    /// the service it calls before the step has ended.
    pub fn span(&self, index: usize) -> String {
        let named = format!("{}{}{index}", self.id, self.root);
        let digest = ring::digest::digest(&ring::digest::SHA256, named.as_bytes());
        let mut bytes = digest.as_ref().get(..8).unwrap_or_default().to_vec();
        if bytes.iter().all(|b| *b == 0)
            && let Some(last) = bytes.last_mut()
        {
            *last = 1;
        }
        hex(&bytes)
    }

    /// The `traceparent` a step recorded `index`th sends.
    pub fn traceparent(&self, index: usize) -> String {
        format!("00-{}-{}-01", self.id, self.span(index))
    }
}

type Line = Box<dyn Fn(String) + Send + Sync>;

struct Kept {
    resource: Json,
    line: Line,
}

static KEPT: OnceLock<Kept> = OnceLock::new();

/// Says where traces go: each finished run is handed to `line` as one OTLP JSON line, of `resource` (the service's
/// name, version and instance). Said once, when the program starts.
pub fn keep_in(resource: Json, line: impl Fn(String) + Send + Sync + 'static) {
    let _ = KEPT.set(Kept {
        resource,
        line: Box::new(line),
    });
}

/// Whether traces are kept.
pub fn kept() -> bool {
    KEPT.get().is_some()
}

/// Hands a finished run over, when traces are kept; `trigger`: the name of the trigger that started it, for a
/// workflow with several.
pub(crate) fn hand_over(
    workflow: &str,
    run: &str,
    details: &Json,
    trigger: Option<&str>,
    record: &RunRecord,
) {
    if let (Some(kept), Some(trace)) = (KEPT.get(), &record.trace) {
        let mut line = line_of(&kept.resource, workflow, run, details, trace, record);
        if let Some(name) = trigger {
            named_by(&mut line, name);
        }
        (kept.line)(line.to_string());
    }
}

/// A run's trace given the name of the trigger that started it (`openduct.run.trigger`), beside its kind.
fn named_by(line: &mut Json, name: &str) {
    if let Some(Json::Array(attributes)) =
        line.pointer_mut("/resourceSpans/0/scopeSpans/0/spans/0/attributes")
    {
        attributes.push(text("openduct.run.trigger", name));
    }
}

fn text(key: &str, value: &str) -> Json {
    json!({ "key": key, "value": { "stringValue": value } })
}

fn int(key: &str, value: u64) -> Json {
    // OTLP's JSON writes 64-bit integers as text.
    json!({ "key": key, "value": { "intValue": value.to_string() } })
}

const INTERNAL: u8 = 1;
const SERVER: u8 = 2;
const CLIENT: u8 = 3;
const CONSUMER: u8 = 5;
const OK: u8 = 1;
const ERROR: u8 = 2;

/// The longest reason a span keeps.
const REASON: usize = 200;

/// A failure's reason as a span keeps it: what went wrong, without what the other system said. The engine writes a
/// reason as `what went wrong: what was answered` (`answered 503: <the answer's body>`), and a request that could
/// not be sent names its address; the span keeps the part before either. The whole reason is in the run's history.
fn cut(reason: &str) -> String {
    reason_of(reason)
}

/// A failure's reason without what the other system said: for lineage too.
pub(crate) fn reason(reason: &str) -> String {
    reason_of(reason)
}

fn reason_of(reason: &str) -> String {
    // Keep nothing: a failure's kind and status only, never its words.
    if !crate::keep_values::keeps() {
        let kind = crate::keep_values::error_kind(reason);
        return match kind.get("status") {
            Some(status) => format!("answered {status}"),
            None => kind
                .get("kind")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("failed")
                .to_owned(),
        };
    }
    let said = reason.split(": ").next().unwrap_or_default();
    let said = said.split(" for url ").next().unwrap_or_default();
    said.chars().take(REASON).collect()
}

/// The kinds of step that call another system.
fn calls_out(kind: &str) -> bool {
    !matches!(
        kind,
        "set"
            | "where"
            | "if"
            | "switch"
            | "for_each"
            | "merge"
            | "list"
            | "group"
            | "respond"
            | "run_workflow"
            | "datetime"
            | "wait"
            | "stop"
            | "javascript"
            | "python"
            | "table"
            | "state"
            | "extract_file"
            | "convert"
            | "file_details"
            | "picture"
            | "read_einvoice"
            | "suppression"
            | "form"
            | "approval"
    )
}

fn number(value: &Json) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

/// When a step started and ended, inside `within` (the run's own time, or its loop's): a step's time is kept in
/// whole milliseconds, which could otherwise put its start a moment before the start of what it ran inside.
fn time_of(step: &StepRecord, within: (u128, u128)) -> (u128, u128) {
    let ended = step.ended.clamp(within.0, within.1);
    let started = step
        .ended
        .saturating_sub(u128::from(step.ms) * 1_000_000)
        .clamp(within.0, ended);
    (started, ended)
}

fn step_span(
    trace: &Trace,
    index: usize,
    step: &StepRecord,
    steps: &[StepRecord],
    run: (u128, u128),
) -> Option<Json> {
    // A step taken as it was from before a wait has no time of its own in this part of the run.
    if step.ended == 0 {
        return None;
    }
    let inside = step
        .parent
        .and_then(|p| Some((p, steps.get(p).filter(|s| s.ended != 0)?)));
    let (parent, within) = match inside {
        Some((p, outer)) => (trace.span(p), time_of(outer, run)),
        None => (trace.root.clone(), run),
    };
    let (started, ended) = time_of(step, within);
    let mut attributes = vec![
        text("openduct.step.kind", step.kind),
        int("openduct.step.attempts", u64::from(step.attempts)),
    ];
    let result: Json = serde_json::from_str(&step.result.to_json()).unwrap_or(Json::Null);
    if step.kind == "http"
        && let Some(status) = result.get("status").and_then(number)
    {
        attributes.push(int("http.response.status_code", status));
    }
    if let Some(model) = result.get("model").and_then(Json::as_str) {
        attributes.push(text("gen_ai.request.model", model));
    }
    if let Some(usage) = result.get("usage") {
        let of = |names: [&str; 2]| names.iter().find_map(|n| usage.get(*n).and_then(number));
        if let Some(n) = of(["prompt_tokens", "input_tokens"]) {
            attributes.push(int("gen_ai.usage.input_tokens", n));
        }
        if let Some(n) = of(["completion_tokens", "output_tokens"]) {
            attributes.push(int("gen_ai.usage.output_tokens", n));
        }
        // Of the tokens in, what the service read from its cache and wrote to it.
        if let Some(n) = usage.get("cache_read_tokens").and_then(number) {
            attributes.push(int("gen_ai.usage.cache_read.input_tokens", n));
        }
        if let Some(n) = usage.get("cache_write_tokens").and_then(number) {
            attributes.push(int("gen_ai.usage.cache_creation.input_tokens", n));
        }
    }
    let status = match &step.error {
        Some(why) => json!({ "code": ERROR, "message": cut(why) }),
        None => json!({ "code": OK }),
    };
    Some(json!({
        "traceId": trace.id,
        "spanId": trace.span(index),
        "parentSpanId": parent,
        "name": step.name,
        "kind": if calls_out(step.kind) { CLIENT } else { INTERNAL },
        "startTimeUnixNano": started.to_string(),
        "endTimeUnixNano": ended.to_string(),
        "attributes": attributes,
        "status": status,
    }))
}

/// A finished run as one OTLP `ExportTraceServiceRequest`.
pub fn line_of(
    resource: &Json,
    workflow: &str,
    run: &str,
    details: &Json,
    trace: &Trace,
    record: &RunRecord,
) -> Json {
    let started_by = details.get("trigger").and_then(Json::as_str).unwrap_or("event");
    let (outcome, status) = match &record.outcome {
        Outcome::Done => ("done", json!({ "code": OK })),
        Outcome::Skipped { .. } => ("skipped", json!({ "code": OK })),
        Outcome::Waiting { .. } => ("waiting", json!({ "code": OK })),
        Outcome::Failed { at, error } => (
            "failed",
            json!({ "code": ERROR, "message": format!("{at}: {}", cut(error)) }),
        ),
    };
    // The run's own time: to its last step's end at the least.
    let last = record.steps.iter().map(|s| s.ended).max().unwrap_or(0);
    let whole = (
        trace.started,
        (trace.started + u128::from(record.ms) * 1_000_000).max(last),
    );
    let mut root = json!({
        "traceId": trace.id,
        "spanId": trace.root,
        "name": trace.workflow,
        "kind": match started_by {
            "webhook" | "chat" | "form" | "app" | "mcp" => SERVER,
            "topic" | "failed" | "mailbox" => CONSUMER,
            _ => INTERNAL,
        },
        "startTimeUnixNano": trace.started.to_string(),
        "endTimeUnixNano": whole.1.to_string(),
        "attributes": [
            text("openduct.workflow.id", workflow),
            text("openduct.workflow.name", &trace.workflow),
            text("openduct.run.id", run),
            text("openduct.run.started_by", started_by),
            text("openduct.run.outcome", outcome),
        ],
        "status": status,
    });
    if let (Some(parent), Some(fields)) = (&trace.parent, root.as_object_mut()) {
        fields.insert("parentSpanId".to_owned(), json!(parent));
    }
    let mut spans = vec![root];
    spans.extend(
        record
            .steps
            .iter()
            .enumerate()
            .filter_map(|(index, step)| step_span(trace, index, step, &record.steps, whole)),
    );
    json!({ "resourceSpans": [{
        "resource": resource,
        "scopeSpans": [{
            "scope": { "name": "openduct.workflow", "version": env!("CARGO_PKG_VERSION") },
            "spans": spans,
        }],
    }] })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use openduct_expr::Value;

    fn step(name: &str, kind: &'static str, ms: u64, ended: u128, parent: Option<usize>) -> StepRecord {
        StepRecord {
            name: name.to_owned(),
            kind,
            attempts: 1,
            ms,
            result: Value::Null,
            error: None,
            logs: Vec::new(),
            test: None,
            ended,
            parent,
            masked: std::collections::BTreeMap::new(),
            place: String::new(),
            print: String::new(),
            undo_of: None,
            failure: None,
            shape_change: None,
            journaled: false,
        }
    }

    #[test]
    fn a_caller_s_trace_is_gone_on_with_and_a_malformed_one_passed_over() {
        let header = "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01";
        assert_eq!(
            traceparent_of(header),
            Some((
                "4bf92f3577b34da6a3ce929d0e0e4736".to_owned(),
                "00f067aa0ba902b7".to_owned()
            ))
        );
        for bad in [
            "",
            "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7",
            "00-00000000000000000000000000000000-00f067aa0ba902b7-01",
            "00-4bf92f3577b34da6a3ce929d0e0e4736-0000000000000000-01",
            "00-4BF92F3577B34DA6A3CE929D0E0E4736-00f067aa0ba902b7-01",
            "ff-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01",
            "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01-more",
            "00-short-00f067aa0ba902b7-01",
        ] {
            assert_eq!(traceparent_of(bad), None, "{bad}");
        }
        // A later version may say more after the flags.
        assert!(traceparent_of("01-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01-more").is_some());

        let handed = Trace::begin("Orders", &json!({ "headers": { "TraceParent": header } }));
        assert_eq!(handed.id, "4bf92f3577b34da6a3ce929d0e0e4736");
        assert_eq!(handed.parent.as_deref(), Some("00f067aa0ba902b7"));
        let own = Trace::begin("Orders", &json!({ "headers": { "traceparent": "nonsense" } }));
        assert!(is_hex(&own.id, 32) && is_hex(&own.root, 16) && own.parent.is_none());
        assert_ne!(own.id, Trace::begin("Orders", &json!({})).id);
    }

    #[test]
    fn a_step_s_span_is_the_same_whenever_it_is_asked_and_its_own() {
        let trace = Trace::begin("Orders", &json!({}));
        assert_eq!(trace.span(3), trace.span(3));
        assert_ne!(trace.span(3), trace.span(4));
        assert_ne!(trace.span(0), trace.root);
        assert!(is_hex(&trace.span(0), 16));
        assert_eq!(
            traceparent_of(&trace.traceparent(2)),
            Some((trace.id.clone(), trace.span(2)))
        );
    }

    #[test]
    fn a_run_is_a_span_with_a_span_for_each_step_under_it() {
        let mut trace = Trace::begin("Fulfil an order", &json!({}));
        trace.started = 1_000_000_000_000;
        trace.parent = Some("00f067aa0ba902b7".to_owned());
        let mut ask = step("ask", "ai", 40, 1_000_090_000_000, Some(2));
        ask.result = Value::from_json(&json!({
            "text": "the customer's own words", "model": "a-model",
            "usage": { "prompt_tokens": 12, "completion_tokens": 3, "cache_read_tokens": 8 }
        }));
        let mut call = step("call", "http", 20, 1_000_050_000_000, Some(2));
        call.result = Value::from_json(&json!({ "status": 503, "body": "a secret answer" }));
        call.error = Some("answered 503: a secret answer".to_owned());
        call.attempts = 3;
        let record = RunRecord {
            outcome: Outcome::Failed {
                at: "call".to_owned(),
                error: "answered 503: a secret answer".to_owned(),
            },
            steps: vec![
                call,
                ask,
                step("each", "for_each", 70, 1_000_100_000_000, None),
                // Taken as it was from before a wait: no span.
                step("before", "set", 1, 0, None),
            ],
            ms: 120,
            trace: Some(trace.clone()),
            lineage: crate::lineage::Lineage::default(),
            goal: None,
            shape_change: None,
        };
        let resource = json!({ "attributes": [text("service.name", "openduct")] });
        let line = line_of(
            &resource,
            "wf-1",
            "0-42",
            &json!({ "trigger": "webhook" }),
            &trace,
            &record,
        );
        let spans = line["resourceSpans"][0]["scopeSpans"][0]["spans"]
            .as_array()
            .unwrap();
        assert_eq!(line["resourceSpans"][0]["resource"], resource);
        assert_eq!(spans.len(), 4);

        let root = &spans[0];
        assert_eq!(root["name"], "Fulfil an order");
        assert_eq!(root["spanId"], trace.root.as_str());
        assert_eq!(root["parentSpanId"], "00f067aa0ba902b7");
        assert_eq!(root["kind"], SERVER);
        assert_eq!(root["startTimeUnixNano"], "1000000000000");
        assert_eq!(root["endTimeUnixNano"], "1000120000000");
        assert_eq!(
            root["status"],
            json!({ "code": ERROR, "message": "call: answered 503" })
        );
        assert!(
            root["attributes"]
                .as_array()
                .unwrap()
                .contains(&text("openduct.run.id", "0-42"))
        );
        // Started by one of several triggers: its name beside its kind.
        let mut named = line.clone();
        named_by(&mut named, "orders");
        let attributes = named["resourceSpans"][0]["scopeSpans"][0]["spans"][0]["attributes"]
            .as_array()
            .unwrap();
        assert!(attributes.contains(&text("openduct.run.started_by", "webhook")));
        assert!(attributes.contains(&text("openduct.run.trigger", "orders")));

        // A loop's steps are under the loop; the loop under the run.
        let (call, ask, each) = (&spans[1], &spans[2], &spans[3]);
        assert_eq!(each["parentSpanId"], trace.root.as_str());
        assert_eq!(call["parentSpanId"], each["spanId"]);
        assert_eq!(ask["parentSpanId"], each["spanId"]);
        assert_eq!(call["spanId"], trace.span(0).as_str());
        assert_eq!(call["kind"], CLIENT);
        assert_eq!(each["kind"], INTERNAL);
        assert_eq!(call["startTimeUnixNano"], "1000030000000");
        // A step's time is kept in whole milliseconds: one said to have taken longer than its loop starts with the
        // loop, not before it.
        let mut early = record.clone();
        early.steps[0].ms = 500;
        let line = line_of(&resource, "wf-1", "0-42", &json!({}), &trace, &early);
        let spans = line["resourceSpans"][0]["scopeSpans"][0]["spans"]
            .as_array()
            .unwrap();
        assert_eq!(spans[1]["startTimeUnixNano"], spans[3]["startTimeUnixNano"]);
        assert_eq!(spans[3]["startTimeUnixNano"], "1000030000000");
        assert_eq!(
            call["status"],
            json!({ "code": ERROR, "message": "answered 503" })
        );
        assert_eq!(
            cut("error sending request for url (https://example.com/?key=abc)"),
            "error sending request"
        );
        assert_eq!(
            cut("for_each.items is text, not a list"),
            "for_each.items is text, not a list"
        );
        let has = |span: &Json, wanted: Json| span["attributes"].as_array().unwrap().contains(&wanted);
        assert!(has(call, int("http.response.status_code", 503)));
        assert!(has(call, int("openduct.step.attempts", 3)));
        assert!(has(ask, text("gen_ai.request.model", "a-model")));
        assert!(has(ask, int("gen_ai.usage.input_tokens", 12)));
        assert!(has(ask, int("gen_ai.usage.output_tokens", 3)));
        assert!(has(ask, int("gen_ai.usage.cache_read.input_tokens", 8)));
        // Every span is in the one trace - and none holds what a step was given or gave.
        assert!(spans.iter().all(|s| s["traceId"] == trace.id.as_str()));
        let all = line.to_string();
        assert!(
            !all.contains("own words") && !all.contains("secret answer"),
            "{all}"
        );
    }
}
