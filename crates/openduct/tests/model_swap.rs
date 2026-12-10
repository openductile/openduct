// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `openduct workflow compare-models`: the same kept cases run for each model named. On recorded answers nothing is
//! sent. Asked for real - only with `--ask` and the models' credentials - the AI steps' requests go to the model
//! (here a stand-in on this machine), masked, and no other step's request goes anywhere; the tokens are said before
//! and after.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

const OPENDUCT: &str = env!("CARGO_BIN_EXE_openduct");

fn run(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(OPENDUCT).args(args).output().unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn example(name: &str) -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/cases")
        .join(name)
        .to_str()
        .unwrap()
        .to_owned()
}

#[test]
fn on_recorded_answers_each_model_is_held_to_the_same_cases_and_nothing_is_sent() {
    let file = example("sort-a-message.yaml");
    let (code, out, err) = run(&[
        "workflow",
        "compare-models",
        &file,
        "--cases",
        "--models",
        "small-1,large-1",
    ]);
    assert_eq!(code, 0, "{out}{err}");
    assert_eq!(
        out,
        "model    cases passed  measure                tokens in  tokens out  time\n\
         small-1  1 of 2        1, goal met in 1 of 2  374        31          0.0 s\n\
         large-1  2 of 2        2, goal met in 2 of 2  374        34          0.0 s\n  \
         small-1 - where-is-my-parcel: expected the goal met, it was 0 order number found - target at least 1: missed\n  \
         small-1 - where-is-my-parcel: kind.category: expected \"delivery\", got \"refund\"\n  \
         small-1 - where-is-my-parcel: order.json.number: expected \"2291\", got null\n\
         Nothing was sent and no model was asked: each AI step gave the answer its case holds for that model (models: \
         in the case), or for any (answers:). To ask the models, add --ask and their credentials.\n\
         The checks are comparisons written into the cases; no model graded another's answer.\n"
    );
    for word in ["smarter", "better", "worse", "best", "winner"] {
        assert!(!out.contains(word), "nothing ranks the models: {word}");
    }
    // Asking needs to be asked for, and needs the credentials.
    let (code, _, err) = run(&[
        "workflow",
        "compare-models",
        &file,
        "--cases",
        "--models",
        "small-1",
        "--ask",
    ]);
    assert_eq!(code, 1);
    assert!(err.contains("--ask needs the models' credentials"), "{err}");
    let (code, _, err) = run(&[
        "workflow",
        "compare-models",
        &file,
        "--cases",
        "--models",
        "small-1",
        "--credential",
        "model=x",
    ]);
    assert_eq!(code, 1);
    assert!(err.contains("--credential is for --ask"), "{err}");
    // A workflow that asks no model has nothing to swap.
    let (code, _, err) = run(&[
        "workflow",
        "compare-models",
        &example("month-end.yaml"),
        "--cases",
        "--models",
        "small-1",
    ]);
    assert_eq!(code, 1);
    assert!(err.contains("no step that asks a model"), "{err}");
}

/// The requests a service was sent: each one's path and body.
type Asked = Arc<Mutex<Vec<(String, String)>>>;

/// A model's service on this machine: `small-1` sorts everything as a refund, any other model reads the message.
/// Every request is kept, as its path and body.
fn model_service() -> (String, Asked) {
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

fn answer(stream: TcpStream, asked: &Mutex<Vec<(String, String)>>) {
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
    let body = String::from_utf8_lossy(&body).into_owned();
    asked.lock().unwrap().push((path.clone(), body.clone()));
    let request: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let said = request["messages"]
        .as_array()
        .and_then(|m| m.last())
        .and_then(|m| m["content"].as_str());
    let said = said.unwrap_or_default().to_lowercase();
    let small = request["model"] == "small-1";
    let sorting = request["messages"][0]["content"]
        .as_str()
        .unwrap_or_default()
        .contains("categories");
    let content = if sorting {
        let category = if small || said.contains("refund") {
            "refund"
        } else {
            "delivery"
        };
        json!({ "category": category })
    } else {
        let number: String = said.chars().filter(char::is_ascii_digit).take(4).collect();
        json!({ "number": if small { Value::Null } else { json!(number) } })
    };
    let whole = json!({
        "model": request["model"],
        "choices": [{ "message": { "role": "assistant", "content": content.to_string() }, "finish_reason": "stop" }],
        "usage": { "prompt_tokens": 100, "completion_tokens": if small { 5 } else { 9 } },
    })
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

#[test]
fn asked_for_real_only_the_ai_steps_requests_are_sent_masked_and_the_tokens_are_said_before_and_after() {
    let (addr, asked) = model_service();
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| {
        let path = dir.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path.to_str().unwrap().to_owned()
    };
    // The example's workflow, with a step that tells the team: it must never be sent, whoever is asked.
    let workflow = std::fs::read_to_string(example("sort-a-message.yaml")).unwrap()
        + &format!(
            "  - name: told\n    http:\n      method: POST\n      url: http://{addr}/team\n      credential: chat\n      json: {{ text: \"{{{{ steps.kind.category }}}}\" }}\n  - name: looked\n    http: {{ url: \"http://{addr}/orders\", credential: chat }}\n"
        );
    let file = write("sort.yaml", &workflow);
    write(
        "sort.cases/charged-twice.yaml",
        "input: { text: \"I was charged twice for order 1182, refund one please. Write to ada@shop.example\" }\nchecks:\n  kind: { field: category, equals: refund }\n  order: { field: json.number, equals: \"1182\" }\n",
    );
    write(
        "sort.cases/where-is-my-parcel.yaml",
        "input: { text: \"My parcel for order 2291 has not arrived.\" }\nexpect: { goal: met }\nchecks:\n  kind: { field: category, equals: delivery }\n  order: { field: json.number, equals: \"2291\" }\n",
    );
    let credential = write(
        "model.env",
        &format!("base_url=http://{addr}/v1\napi_key=sk-test-0123456789\n"),
    );
    // A credential file others can read is refused, as every secrets file is.
    let args = |credential: &str| {
        vec![
            "workflow".to_owned(),
            "compare-models".to_owned(),
            file.clone(),
            "--cases".to_owned(),
            "--models".to_owned(),
            "small-1,large-1".to_owned(),
            "--ask".to_owned(),
            "--credential".to_owned(),
            format!("model={credential}"),
        ]
    };
    let go = |credential: &str| {
        let args = args(credential);
        run(&args.iter().map(String::as_str).collect::<Vec<_>>())
    };
    std::fs::set_permissions(&credential, std::fs::Permissions::from_mode(0o644)).unwrap();
    let (code, _, err) = go(&credential);
    assert_eq!(code, 1);
    assert!(err.contains("can be read by others"), "{err}");
    assert!(asked.lock().unwrap().is_empty());
    std::fs::set_permissions(&credential, std::fs::Permissions::from_mode(0o600)).unwrap();

    let (code, out, err) = go(&credential);
    assert_eq!(code, 0, "{out}{err}");
    let lines: Vec<&str> = out.lines().collect();
    // Before: how much it is likely to send.
    assert!(
        lines[0].starts_with("Asking 2 model(s) on 2 case(s), 4 runs: about ")
            && lines[0].contains(" tokens in all will be sent (estimated"),
        "{out}"
    );
    // The table: each model on the same cases, in the order named.
    assert!(lines[1].starts_with("model    cases passed  measure"), "{out}");
    assert!(
        lines[2].starts_with("small-1  0 of 2        0, goal met in 0 of 2  400        20"),
        "{out}"
    );
    assert!(
        lines[3].starts_with("large-1  2 of 2        2, goal met in 2 of 2  400        36"),
        "{out}"
    );
    assert!(
        out.contains("small-1 - where-is-my-parcel: kind.category: expected \"delivery\", got \"refund\""),
        "{out}"
    );
    // After: what was used, as reported.
    assert!(
        out.contains("Asked for real: 800 tokens in and 56 tokens out in all, as the models reported them."),
        "{out}"
    );
    assert!(
        out.contains("Only the AI steps' requests were sent, masked as requests to a model are"),
        "{out}"
    );

    let asked = asked.lock().unwrap();
    // Two AI steps, two cases, two models: eight requests, every one to the model - none to /team or /orders.
    assert_eq!(asked.len(), 8, "{asked:?}");
    assert!(
        asked.iter().all(|(path, _)| path == "/v1/chat/completions"),
        "{asked:?}"
    );
    // Each model was asked by its own name.
    for model in ["small-1", "large-1"] {
        let n = asked
            .iter()
            .filter(|(_, body)| body.contains(&format!("\"model\":\"{model}\"")))
            .count();
        assert_eq!(n, 4, "{model}");
    }
    // Masked on the way: the address in the message never left.
    assert!(
        asked.iter().all(|(_, body)| !body.contains("ada@shop.example")),
        "{asked:?}"
    );
    assert!(asked.iter().any(|(_, body)| body.contains("charged twice")));
}
