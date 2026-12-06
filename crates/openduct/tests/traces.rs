// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Traces, end to end: `openduct start`, a workflow that loops over an order's lines and calls a service for each,
//! started by a request that carries a W3C `traceparent`. The run goes on in the caller's trace; each call to the
//! service carries a `traceparent` naming its own step's span; and the run is on disk as one OTLP JSON line in
//! `<log directory>/traces` - the run's span under the caller's, the loop under the run, each call under the loop -
//! holding names, times and counts, and nothing of what the steps were given or gave. A run nobody handed a trace
//! starts its own, and a failed run's trace says where and why.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use studio::{call, owner, stop, until};

const TRACE: &str = "4bf92f3577b34da6a3ce929d0e0e4736";
const CALLER: &str = "00f067aa0ba902b7";

/// A service that answers every request with a stock count - 503 for the path `/stock/DOWN` - and keeps each
/// request's head.
fn stand_in_service() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let seen: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let kept = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut got = Vec::new();
            let mut buf = vec![0u8; 16384];
            while !String::from_utf8_lossy(&got).contains("\r\n\r\n") {
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    break;
                }
                got.extend_from_slice(&buf[..n]);
            }
            let head = String::from_utf8_lossy(&got).into_owned();
            // `/flaky` is down for its first two calls and well from the third.
            let flaky = head.starts_with("GET /flaky")
                && kept
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|h| h.starts_with("GET /flaky"))
                    .count()
                    < 2;
            let down = head.starts_with("GET /stock/DOWN") || flaky;
            kept.lock().unwrap().push(head);
            let body = r#"{"in_stock": 7, "note": "the service's own words"}"#;
            let status = if down { "503 Service Unavailable" } else { "200 OK" };
            let _ = stream.write_all(
                format!(
                    "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            );
        }
    });
    (addr, seen)
}

/// Every span on disk, with the line it came in.
fn spans_in(dir: &Path) -> Vec<Value> {
    let mut all = Vec::new();
    let Ok(files) = std::fs::read_dir(dir) else {
        return all;
    };
    for file in files.filter_map(Result::ok) {
        for line in std::fs::read_to_string(file.path()).unwrap_or_default().lines() {
            let line: Value = serde_json::from_str(line).expect("each line is JSON of its own");
            let resource = &line["resourceSpans"][0];
            assert_eq!(resource["resource"]["attributes"][0]["key"], "service.name");
            assert_eq!(
                resource["resource"]["attributes"][0]["value"]["stringValue"],
                "openduct"
            );
            assert_eq!(resource["scopeSpans"][0]["scope"]["name"], "openduct.workflow");
            all.extend(
                resource["scopeSpans"][0]["spans"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .cloned(),
            );
        }
    }
    all
}

fn attribute(span: &Value, key: &str) -> Value {
    span["attributes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["key"] == key)
        .map_or(Value::Null, |a| {
            a["value"]["stringValue"]
                .as_str()
                .or(a["value"]["intValue"].as_str())
                .map_or(Value::Null, |v| json!(v))
        })
}

fn nanos(span: &Value, name: &str) -> u128 {
    span[name].as_str().unwrap().parse().unwrap()
}

#[test]
#[allow(clippy::too_many_lines)]
fn a_run_is_a_trace_that_goes_on_from_its_caller_and_into_the_services_it_calls() {
    let (service, seen) = stand_in_service();
    let data = tempfile::tempdir().unwrap();
    let running = studio::start_with(
        data.path(),
        &[
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
            "--allow-private-network",
        ],
        &[],
    );
    let studio = running.studio.clone();
    let ada = owner(&studio);
    let definition = json!({ "definition": {
        "name": "Check an order's stock",
        "trigger": { "webhook": { "token": "" } },
        "steps": [
            { "name": "lines", "for_each": { "items": "value.lines", "steps": [
                { "name": "stock", "http": { "url": format!("http://{service}/stock/{{{{ item.sku }}}}"), "timeout": "5s" } },
            ]}},
            { "name": "summary", "set": { "order": "value.order", "checked": "size(steps.lines)" } },
        ]
    }});
    let made = call(
        &studio,
        &ada,
        "POST",
        "/api/workflows",
        Some(&definition.to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();
    let on = call(
        &studio,
        &ada,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    let hook = call(&studio, &ada, "GET", &format!("/api/workflows/{id}"), None).body["hook"]
        .as_str()
        .unwrap()
        .to_owned();

    // One order handed over inside a caller's trace; one with no trace; one whose service is down.
    let send = |body: Value, extra: &[&str]| {
        let mut headers = vec![studio::JSON];
        headers.extend_from_slice(extra);
        let answer = studio::http(&studio, "POST", &hook, &headers, Some(&body.to_string()));
        assert_eq!(answer.status, 202, "{}", answer.body);
    };
    let traceparent = format!("traceparent: 00-{TRACE}-{CALLER}-01");
    send(
        json!({ "order": "A-1042", "customer": "a customer's own name", "lines": [{ "sku": "TOTE" }, { "sku": "MUG" }] }),
        &[&traceparent],
    );
    send(json!({ "order": "A-1043", "lines": [{ "sku": "LAMP" }] }), &[]);
    send(
        json!({ "order": "A-1044", "lines": [{ "sku": "DOWN" }] }),
        &["traceparent: not-a-trace"],
    );

    let traces = data.path().join("logs").join("traces");
    let mut spans = Vec::new();
    until(60, "the three runs' traces on disk", || {
        spans = spans_in(&traces);
        spans
            .iter()
            .filter(|s| s["name"] == "Check an order's stock")
            .count()
            == 3
    });
    let roots: Vec<&Value> = spans
        .iter()
        .filter(|s| s["name"] == "Check an order's stock")
        .collect();
    let root_of = |order_trace: &dyn Fn(&Value) -> bool| *roots.iter().find(|r| order_trace(r)).unwrap();

    // The first run goes on in the caller's trace, under the caller's span.
    let first = root_of(&|r| r["traceId"] == TRACE);
    assert_eq!(first["parentSpanId"], CALLER);
    assert_eq!(first["kind"], 2, "started by a request: a server's span");
    assert_eq!(first["status"]["code"], 1);
    assert_eq!(attribute(first, "openduct.workflow.id"), json!(id));
    assert_eq!(attribute(first, "openduct.run.started_by"), "webhook");
    assert_eq!(attribute(first, "openduct.run.outcome"), "done");
    let own: Vec<&Value> = spans.iter().filter(|s| s["traceId"] == TRACE).collect();
    let names: Vec<&str> = own.iter().map(|s| s["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        ["Check an order's stock", "stock", "stock", "lines", "summary"]
    );
    let (stock_1, stock_2, lines, summary) = (own[1], own[2], own[3], own[4]);
    // The loop under the run, each call under the loop, the last step under the run.
    assert_eq!(lines["parentSpanId"], first["spanId"]);
    assert_eq!(summary["parentSpanId"], first["spanId"]);
    assert_eq!(stock_1["parentSpanId"], lines["spanId"]);
    assert_eq!(stock_2["parentSpanId"], lines["spanId"]);
    assert_ne!(stock_1["spanId"], stock_2["spanId"]);
    assert_eq!(stock_1["kind"], 3, "a call to another system: a client's span");
    assert_eq!(attribute(stock_1, "openduct.step.kind"), "http");
    assert_eq!(attribute(stock_1, "http.response.status_code"), "200");
    assert_eq!(attribute(lines, "openduct.step.kind"), "for_each");
    // Times hold together: each span ends no earlier than it starts, inside the one above it.
    for span in &own {
        assert!(
            nanos(span, "endTimeUnixNano") >= nanos(span, "startTimeUnixNano"),
            "{span}"
        );
        assert!(
            nanos(span, "startTimeUnixNano") > 1_700_000_000_000_000_000,
            "{span}"
        );
        assert_eq!(span["spanId"].as_str().unwrap().len(), 16);
    }
    for (inner, outer) in [
        (stock_1, lines),
        (stock_2, lines),
        (lines, first),
        (summary, first),
    ] {
        assert!(
            nanos(inner, "startTimeUnixNano") >= nanos(outer, "startTimeUnixNano"),
            "{inner} in {outer}"
        );
        assert!(
            nanos(inner, "endTimeUnixNano") <= nanos(outer, "endTimeUnixNano"),
            "{inner} in {outer}"
        );
    }
    assert!(nanos(stock_1, "endTimeUnixNano") <= nanos(stock_2, "endTimeUnixNano"));
    assert!(nanos(stock_2, "endTimeUnixNano") <= nanos(lines, "endTimeUnixNano"));

    // Each call to the service carried a traceparent of this trace, naming its own step's span.
    let heads = seen.lock().unwrap().clone();
    let carried = |path: &str| {
        let head = heads
            .iter()
            .find(|h| h.starts_with(&format!("GET {path} ")))
            .unwrap();
        head.lines()
            .find_map(|l| {
                l.to_ascii_lowercase()
                    .strip_prefix("traceparent: ")
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| panic!("no traceparent in {head}"))
    };
    assert_eq!(
        carried("/stock/TOTE"),
        format!("00-{TRACE}-{}-01", stock_1["spanId"].as_str().unwrap())
    );
    assert_eq!(
        carried("/stock/MUG"),
        format!("00-{TRACE}-{}-01", stock_2["spanId"].as_str().unwrap())
    );

    // A run nobody handed a trace starts one of its own - and so does one handed a malformed header.
    let second = root_of(&|r| r["traceId"] != TRACE && r["status"]["code"] == 1);
    assert!(second.get("parentSpanId").is_none(), "{second}");
    assert_eq!(second["traceId"].as_str().unwrap().len(), 32);
    let lamp = carried("/stock/LAMP");
    assert!(
        lamp.starts_with(&format!("00-{}-", second["traceId"].as_str().unwrap())),
        "{lamp}"
    );

    // A failed run's trace says where and why: the step's span and the run's.
    let third = root_of(&|r| r["status"]["code"] == 2);
    assert!(third.get("parentSpanId").is_none() && third["traceId"] != second["traceId"]);
    assert_eq!(attribute(third, "openduct.run.outcome"), "failed");
    // What went wrong, without what the service said: that is in the run's history.
    assert_eq!(third["status"]["message"], "stock: answered 503");
    let failed = spans
        .iter()
        .find(|s| s["traceId"] == third["traceId"] && s["name"] == "stock")
        .unwrap();
    assert_eq!(failed["status"], json!({ "code": 2, "message": "answered 503" }));
    assert_eq!(attribute(failed, "http.response.status_code"), Value::Null);

    // The run's history names its trace, so one is found from the other.
    let runs = call(&studio, &ada, "GET", &format!("/api/workflows/{id}/runs"), None);
    let traced: Vec<&str> = runs.body["runs"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r["trace"].as_str())
        .collect();
    assert_eq!(traced.len(), 3, "{}", runs.body);
    assert!(traced.contains(&TRACE));

    // Nothing of what the steps were given or gave is in a trace: not the order, not the service's answer.
    let everything = std::fs::read_dir(&traces)
        .unwrap()
        .filter_map(Result::ok)
        .map(|f| std::fs::read_to_string(f.path()).unwrap())
        .collect::<String>();
    for private in ["A-1042", "own name", "own words", "TOTE", "in_stock"] {
        assert!(!everything.contains(private), "{private} is in a trace");
    }
    // And the log's own files are still only the log's.
    let logs: Vec<String> = std::fs::read_dir(data.path().join("logs"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|f| f.path().is_file())
        .map(|f| std::fs::read_to_string(f.path()).unwrap())
        .collect();
    assert!(!logs.is_empty() && logs.iter().all(|l| !l.contains("resourceSpans")));
    stop(running);
}

/// With the log's files turned off there is nowhere for traces to go: none are made, and a call carries no
/// traceparent.
#[test]
fn with_no_log_directory_no_trace_is_kept_or_sent() {
    let (service, seen) = stand_in_service();
    let data = tempfile::tempdir().unwrap();
    let running = studio::start_with(
        data.path(),
        &[
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
            "--allow-private-network",
            "--log-dir",
            "none",
        ],
        &[],
    );
    let studio = running.studio.clone();
    let ada = owner(&studio);
    let definition = json!({ "definition": {
        "name": "One call", "trigger": { "webhook": { "token": "" } },
        "steps": [{ "name": "stock", "http": { "url": format!("http://{service}/stock/ONE"), "timeout": "5s" } }]
    }});
    let made = call(
        &studio,
        &ada,
        "POST",
        "/api/workflows",
        Some(&definition.to_string()),
    );
    let id = made.body["id"].as_str().unwrap().to_owned();
    call(
        &studio,
        &ada,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    let hook = call(&studio, &ada, "GET", &format!("/api/workflows/{id}"), None).body["hook"]
        .as_str()
        .unwrap()
        .to_owned();
    let sent = studio::http(&studio, "POST", &hook, &[studio::JSON], Some("{}"));
    assert_eq!(sent.status, 202, "{}", sent.body);
    until(30, "the call to the service", || !seen.lock().unwrap().is_empty());
    let head = seen.lock().unwrap()[0].to_ascii_lowercase();
    assert!(!head.contains("traceparent"), "{head}");
    assert!(!data.path().join("logs").exists());
    stop(running);
}

/// What else a trace shows: a step tried again until it worked, a step that failed and was passed over, the branch
/// that was taken (and not the one that was not), and a second workflow started by the first one's topic - a
/// consumer's span, in a trace of its own.
#[test]
#[allow(clippy::too_many_lines)]
fn tries_a_failure_passed_over_the_branch_taken_and_a_run_started_by_a_topic_are_all_in_the_trace() {
    let (service, seen) = stand_in_service();
    let data = tempfile::tempdir().unwrap();
    let running = studio::start_with(
        data.path(),
        &[
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
            "--allow-private-network",
        ],
        &[],
    );
    let studio = running.studio.clone();
    let ada = owner(&studio);
    let make = |definition: Value| {
        let made = call(
            &studio,
            &ada,
            "POST",
            "/api/workflows",
            Some(&json!({ "definition": definition }).to_string()),
        );
        assert_eq!(made.status, 201, "{}", made.body);
        let id = made.body["id"].as_str().unwrap().to_owned();
        let on = call(
            &studio,
            &ada,
            "POST",
            &format!("/api/workflows/{id}/active"),
            Some(r#"{"active": true}"#),
        );
        assert_eq!(on.status, 200, "{}", on.body);
        id
    };
    let pay = make(json!({
        "name": "Take a payment", "trigger": { "webhook": { "token": "" } },
        "steps": [
            { "name": "charge", "retry": { "attempts": 3, "wait": "1s" },
              "http": { "url": format!("http://{service}/flaky"), "timeout": "5s" } },
            { "name": "loyalty", "on_error": "continue",
              "http": { "url": format!("http://{service}/stock/DOWN"), "timeout": "5s" } },
            { "name": "caught", "if": { "when": "has(steps.loyalty.error)",
                "then": [{ "name": "note", "set": { "points": "0" } }],
                "else": [{ "name": "fine", "set": { "points": "10" } }] } },
            { "name": "tell", "topic": { "name": "payments", "value": { "order": "{{ value.order }}" } } },
        ]
    }));
    let _receipt = make(json!({
        "name": "Send a receipt", "trigger": { "topic": { "name": "payments", "start": "earliest" } },
        "steps": [{ "name": "receipt", "set": { "sent": "true" } }]
    }));
    let hook = call(&studio, &ada, "GET", &format!("/api/workflows/{pay}"), None).body["hook"]
        .as_str()
        .unwrap()
        .to_owned();
    let sent = studio::http(
        &studio,
        "POST",
        &hook,
        &[studio::JSON],
        Some(r#"{"order": "A-1042"}"#),
    );
    assert_eq!(sent.status, 202, "{}", sent.body);

    let traces = data.path().join("logs").join("traces");
    let mut spans = Vec::new();
    until(90, "both runs' traces on disk", || {
        spans = spans_in(&traces);
        spans.iter().any(|s| s["name"] == "Take a payment")
            && spans.iter().any(|s| s["name"] == "Send a receipt")
    });
    let paid = spans.iter().find(|s| s["name"] == "Take a payment").unwrap();
    let of_run: Vec<&Value> = spans.iter().filter(|s| s["traceId"] == paid["traceId"]).collect();
    let step = |name: &str| {
        *of_run
            .iter()
            .find(|s| s["name"] == name)
            .unwrap_or_else(|| panic!("no {name}"))
    };
    let names: Vec<&str> = of_run.iter().map(|s| s["name"].as_str().unwrap()).collect();

    // Tried three times, and well at the third: one span, saying so, taking the two waits.
    let charge = step("charge");
    assert_eq!(attribute(charge, "openduct.step.attempts"), "3");
    assert_eq!(charge["status"]["code"], 1);
    assert_eq!(attribute(charge, "http.response.status_code"), "200");
    assert!(
        nanos(charge, "endTimeUnixNano") - nanos(charge, "startTimeUnixNano") >= 1_500_000_000,
        "{charge}"
    );
    // Every try carried the same traceparent: the one step, the one span.
    let tries: Vec<String> = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|h| h.starts_with("GET /flaky"))
        .map(|h| {
            h.lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("traceparent: ")
                        .map(str::to_owned)
                })
                .unwrap()
        })
        .collect();
    assert_eq!(tries.len(), 3);
    assert!(tries.iter().all(|t| t == &tries[0]) && tries[0].contains(charge["spanId"].as_str().unwrap()));

    // A step that failed and was passed over: its span says it failed, and the run's says it was done.
    let loyalty = step("loyalty");
    assert_eq!(loyalty["status"], json!({ "code": 2, "message": "answered 503" }));
    assert_eq!(paid["status"]["code"], 1);
    assert_eq!(attribute(paid, "openduct.run.outcome"), "done");

    // The branch that was taken has a span; the one that was not has none.
    assert!(names.contains(&"caught") && names.contains(&"note"), "{names:?}");
    assert!(!names.contains(&"fine"), "{names:?}");
    assert_eq!(attribute(step("tell"), "openduct.step.kind"), "topic");

    // The workflow its topic started: a consumer's span, in a trace of its own.
    let receipt = spans.iter().find(|s| s["name"] == "Send a receipt").unwrap();
    assert_eq!(receipt["kind"], 5);
    assert_eq!(attribute(receipt, "openduct.run.started_by"), "topic");
    assert_ne!(receipt["traceId"], paid["traceId"]);
    assert!(receipt.get("parentSpanId").is_none());
    stop(running);
}
