// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A kept run put to work again. In `openduct start`: a real run that reached a service is replayed through the
//! same version and a changed one - the service is not called again - and kept as a case by a person, masked. On
//! the command line: the run, saved to a file, replayed through a workflow file and kept as a case beside it.
//! Where nothing is kept, or a workflow hides its values, both are refused.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::Command;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use studio::{JSON, call, http, owner, start_with, stop, until};

const OPENDUCT: &str = env!("CARGO_BIN_EXE_openduct");

/// The paths a service was asked.
type Asked = Arc<Mutex<Vec<String>>>;

/// A shop's service on this machine: a customer by id, and a message taken. Every request is kept, by its path.
fn service() -> (String, Asked) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&asked);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let kept = Arc::clone(&kept);
            std::thread::spawn(move || answer(stream, &kept));
        }
    });
    (addr, asked)
}

fn answer(stream: TcpStream, asked: &Mutex<Vec<String>>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let (mut path, mut length) = (String::new(), 0);
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        if path.is_empty() {
            path = line.split(' ').nth(1).unwrap_or_default().to_owned();
        }
        if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = v.trim().parse().unwrap();
        }
        if line == "\r\n" {
            break;
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    asked.lock().unwrap().push(path.clone());
    let whole = if path.starts_with("/customers/") {
        json!({ "name": "Ada", "email": "ada@shop.example", "discount": 10 })
    } else {
        json!({ "queued": true })
    }
    .to_string();
    let mut out = stream;
    let _ = out.write_all(
        format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{whole}",
            whole.len()
        )
        .as_bytes(),
    );
}

/// An order: the customer read from the service, the price worked out, the customer told.
fn orders(service: &str, price: &str) -> Value {
    json!({ "name": "Orders", "format": 2, "trigger": { "webhook": {} },
        "goal": { "what": "Orders are priced", "measure": "{{ steps.total.due }}", "target": "at least 1" },
        "steps": [
            { "name": "customer", "http": { "url": format!("http://{service}/customers/{{{{ value.customer }}}}") } },
            { "name": "total", "set": { "due": price, "name": "{{ steps.customer.body.name }}" } },
            { "name": "told", "http": { "method": "POST", "url": format!("http://{service}/send"),
                "json": { "to": "{{ steps.customer.body.email }}", "due": "{{ steps.total.due }}" } } },
        ] })
}

const PRICE: &str = "{{ value.amount * (100 - steps.customer.body.discount) / 100 }}";

fn runs(studio: &str, signed: &[String], id: &str) -> Vec<Value> {
    call(studio, signed, "GET", &format!("/api/workflows/{id}/runs"), None).body["runs"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The workflow made and turned on, and one real run of it: its id.
fn one_run(studio: &str, signed: &[String], definition: &Value) -> String {
    let made = call(
        studio,
        signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": definition }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();
    let on = call(
        studio,
        signed,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    let hook = made.body["hook"].as_str().unwrap();
    let sent = http(
        studio,
        "POST",
        hook,
        &[JSON],
        Some(r#"{"customer": "c-9", "amount": 200, "phone": "555-010-1234"}"#),
    );
    assert_eq!(sent.status, 202, "{}", sent.body);
    until(60, "the run", || runs(studio, signed, &id).len() == 1);
    id
}

#[test]
fn a_kept_run_is_replayed_without_calling_out_again_and_kept_as_a_case_by_a_person_masked() {
    let (shop, asked) = service();
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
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
    let signed = owner(&studio);
    let id = one_run(&studio, &signed, &orders(&shop, PRICE));
    let run = runs(&studio, &signed, &id)[0].clone();
    assert_eq!(run["status"], "done", "{run}");
    assert_eq!(run["steps"][1]["result"]["due"], 180);
    let run_id = run["run"].as_str().unwrap().to_owned();
    assert_eq!(
        asked.lock().unwrap().len(),
        2,
        "the real run called the service twice"
    );

    // Replayed through the version it ran on: the same, and the service is not called again.
    let replay = |body: Value| {
        call(
            &studio,
            &signed,
            "POST",
            &format!("/api/workflows/{id}/replay"),
            Some(&body.to_string()),
        )
    };
    let same = replay(json!({ "run": run_id }));
    assert_eq!(same.status, 200, "{}", same.body);
    assert_eq!(same.body["same"], true, "{}", same.body);
    assert_eq!(
        same.body["steps"][0],
        json!({ "step": "customer", "replay": "from the kept run", "differs": false, "detail": [] })
    );
    assert_eq!(same.body["steps"][1]["replay"], "same");
    assert!(
        same.body["stored"]
            .as_str()
            .unwrap()
            .starts_with("Nothing was sent and nothing is stored")
    );
    // Through a changed version, not yet saved: what it would have done with that record.
    let changed = replay(json!({ "run": run_id, "definition": orders(&shop, "{{ value.amount }}") }));
    assert_eq!(changed.status, 200, "{}", changed.body);
    assert_eq!(changed.body["same"], false);
    assert_eq!(
        changed.body["steps"][1]["detail"],
        json!(["total.due: was 180, now 200"])
    );
    assert_eq!(
        changed.body["goal"],
        json!({ "then": "180 - target at least 1: met", "now": "200 - target at least 1: met" })
    );
    assert_eq!(asked.lock().unwrap().len(), 2, "no replay called the service");
    assert_eq!(
        runs(&studio, &signed, &id).len(),
        1,
        "a replay is not a run of the workflow"
    );
    assert_eq!(replay(json!({ "run": "0-999" })).status, 404);

    // Kept as a case: a person's act - a token cannot.
    let made = call(
        &studio,
        &signed,
        "POST",
        "/api/tokens",
        Some(r#"{"name": "CI", "role": "editor"}"#),
    );
    let token = [
        format!("authorization: Bearer {}", made.body["token"].as_str().unwrap()),
        JSON.to_owned(),
    ];
    let headers: Vec<&str> = token.iter().map(String::as_str).collect();
    let body = json!({ "run": run_id, "name": "ada-two-hundred" }).to_string();
    let by_token = http(
        &studio,
        "POST",
        &format!("/api/workflows/{id}/cases"),
        &headers,
        Some(&body),
    );
    assert_eq!(by_token.status, 403, "{}", by_token.body);
    let kept = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/cases"),
        Some(&body),
    );
    assert_eq!(kept.status, 201, "{}", kept.body);
    assert_eq!(kept.body["version"], 2);
    assert_eq!(kept.body["result"]["passed"], true, "{}", kept.body);
    assert!(
        kept.body["stores"]
            .as_str()
            .unwrap()
            .contains("masked as a request to a model is")
    );
    let case = &kept.body["case"];
    assert_eq!(case["expect"], json!({ "ends": "done", "goal": "met" }));
    assert_eq!(case["input"]["amount"], 200);
    // Masked: neither the customer's address nor the phone number went into the workflow.
    let definition =
        call(&studio, &signed, "GET", &format!("/api/workflows/{id}"), None).body["definition"].clone();
    let text = definition.to_string();
    assert_eq!(definition["cases"][0]["name"], "ada-two-hundred");
    assert!(
        !text.contains("ada@shop.example") && !text.contains("555-010-1234"),
        "{text}"
    );
    assert!(
        text.contains("\"name\":\"Ada\""),
        "what has no such shape is kept: {text}"
    );
    // The same name twice is refused; the cases run from the studio.
    assert_eq!(
        call(
            &studio,
            &signed,
            "POST",
            &format!("/api/workflows/{id}/cases"),
            Some(&body)
        )
        .status,
        409
    );
    let ran = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/cases/run"),
        Some("{}"),
    );
    assert_eq!(
        (ran.body["passed"].as_u64(), ran.body["failed"].as_u64()),
        (Some(1), Some(0)),
        "{}",
        ran.body
    );
    assert_eq!(
        asked.lock().unwrap().len(),
        2,
        "nor did keeping or running the case"
    );

    // On the command line: the run saved to a file, replayed through a workflow file, and kept as a case beside it.
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name).to_str().unwrap().to_owned();
    std::fs::write(path("run.json"), run.to_string()).unwrap();
    std::fs::write(path("orders.json"), orders(&shop, PRICE).to_string()).unwrap();
    std::fs::write(
        path("changed.json"),
        orders(&shop, "{{ value.amount }}").to_string(),
    )
    .unwrap();
    let cli = |args: &[&str]| {
        let out = Command::new(OPENDUCT)
            .arg("workflow")
            .args(args)
            .output()
            .unwrap();
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    let (code, out, err) = cli(&["replay", &path("orders.json"), "--run", &path("run.json")]);
    assert_eq!(code, 0, "{out}{err}");
    assert_eq!(
        out,
        "step      replay               what differed\n\
         customer  from the kept run\n\
         total     same\n\
         told      from the kept run\n\
         The run ended done then and now.\n\
         Goal then and now: 180 - target at least 1: met.\n\
         This version does the same with this record: 1 step(s) the same, 2 answered from the kept run, 0 different.\n\
         Nothing was sent and nothing is stored: outside steps were answered from the kept run, and the replay is not kept.\n"
    );
    let (code, out, err) = cli(&["replay", &path("changed.json"), "--run", &path("run.json")]);
    assert_eq!(code, 1, "{out}");
    assert!(
        out.contains("total     differs              total.due: was 180, now 200"),
        "{out}"
    );
    assert!(
        err.contains("does not do the same with this run's record"),
        "{err}"
    );
    let (code, out, err) = cli(&[
        "replay",
        &path("orders.json"),
        "--run",
        &path("run.json"),
        "--keep-as",
        "ada",
    ]);
    assert_eq!(code, 0, "{out}{err}");
    let written = std::fs::read_to_string(dir.path().join("orders.cases/ada.yaml")).unwrap();
    assert!(
        !written.contains("ada@shop.example") && !written.contains("555-010-1234"),
        "{written}"
    );
    let (code, out, err) = cli(&["test", &path("orders.json"), "--cases"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(
        out.contains("ada   passed") && out.contains("1 of 1 case passed."),
        "{out}"
    );
    assert_eq!(
        asked.lock().unwrap().len(),
        2,
        "nothing on the command line called the service either"
    );
    stop(running);
}

#[test]
fn where_nothing_is_kept_or_values_are_hidden_there_is_nothing_to_replay_or_keep() {
    let (shop, _) = service();
    // Keeping nothing.
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
        data.path(),
        &[
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
            "--allow-private-network",
        ],
        &[("OPENDUCT_KEEP_VALUES", "none"), ("RUST_LOG", "warn")],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let id = one_run(&studio, &signed, &orders(&shop, PRICE));
    let run_id = runs(&studio, &signed, &id)[0]["run"].as_str().unwrap().to_owned();
    for (path, said) in [
        ("replay", "A replay needs Keep run data and tables"),
        ("cases", "Keeping a run as a case needs Keep run data and tables"),
    ] {
        let body = json!({ "run": run_id, "name": "one" }).to_string();
        let refused = call(
            &studio,
            &signed,
            "POST",
            &format!("/api/workflows/{id}/{path}"),
            Some(&body),
        );
        assert_eq!(refused.status, 409, "{}", refused.body);
        assert!(
            refused.body["error"].as_str().unwrap().starts_with(said),
            "{}",
            refused.body
        );
    }
    let definition =
        call(&studio, &signed, "GET", &format!("/api/workflows/{id}"), None).body["definition"].clone();
    assert!(definition.get("cases").is_none(), "{definition}");
    stop(running);

    // Keeping run data, a workflow that hides its runs' values.
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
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
    let signed = owner(&studio);
    let mut hidden = orders(&shop, PRICE);
    hidden["hide_values"] = json!(true);
    let id = one_run(&studio, &signed, &hidden);
    let run_id = runs(&studio, &signed, &id)[0]["run"].as_str().unwrap().to_owned();
    for path in ["replay", "cases"] {
        let body = json!({ "run": run_id, "name": "one" }).to_string();
        let refused = call(
            &studio,
            &signed,
            "POST",
            &format!("/api/workflows/{id}/{path}"),
            Some(&body),
        );
        assert_eq!(refused.status, 409, "{}", refused.body);
        assert!(
            refused.body["error"]
                .as_str()
                .unwrap()
                .contains("hides its runs' values"),
            "{}",
            refused.body
        );
    }
    stop(running);
}
