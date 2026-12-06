// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use openduct_expr::Value;
use serde_json::{Value as Json, json};

use super::*;
use crate::model::{Kind, Workflow};
use crate::run::{DryRun, Event, Outcome};
use crate::waits::PauseOn;

const CHAT: &str = "name: w\ntrigger: { chat: {} }\nsteps:\n";

fn chat_event() -> Event {
    Event {
        value: Value::from_json(&json!({ "message": "hi", "session": "s-1234567890abcdef" })),
        details: Value::from_json(
            &json!({ "trigger": "chat", "session": "s-1234567890abcdef", "reply": "r1", "at": "now" }),
        ),
    }
}

#[test]
fn uploads_are_off_unless_said_and_every_limit_is_checked() {
    assert_eq!(uploads(&Json::Null).unwrap(), None);
    assert_eq!(uploads(&json!(false)).unwrap(), None);
    let on = uploads(&json!(true)).unwrap().unwrap();
    assert_eq!(
        (on.max_size, on.max_files, on.accept.as_str()),
        (5 * 1024 * 1024, 3, "")
    );
    let set = uploads(&json!({ "max_size": "200KB", "max_files": 2, "accept": ".pdf,image/*" }))
        .unwrap()
        .unwrap();
    assert_eq!((set.max_size, set.max_files), (200 * 1024, 2));
    for wrong in [
        json!({ "max_size": "11MB" }),
        json!({ "max_size": 0 }),
        json!({ "max_files": 11 }),
        json!({ "accept": "<script>" }),
        json!({ "colour": "red" }),
        json!("yes"),
    ] {
        assert!(uploads(&wrong).is_err(), "{wrong}");
    }
    assert!(set.check("a.pdf", "application/pdf", 1024).is_ok());
    assert!(set.check("cat.png", "image/png", 1024).is_ok());
    assert!(
        set.check("run.exe", "application/octet-stream", 10)
            .unwrap_err()
            .contains("kinds")
    );
    assert!(
        set.check("big.pdf", "application/pdf", 300 * 1024)
            .unwrap_err()
            .contains("200 KB")
    );
}

#[test]
fn a_chat_message_says_or_asks() {
    let w = Workflow::parse(&format!(
        "{CHAT}  - chat_message: {{ say: 'Looking for {{{{ value.message }}}}...' }}\n  - name: size\n    chat_message: {{ ask: Which size? }}\n"
    ))
    .unwrap();
    assert!(matches!(&w.steps[0].kind, Kind::Extra(_)));
    let Kind::Pause(p) = &w.steps[1].kind else {
        panic!("a question waits")
    };
    assert!(matches!(p.on, PauseOn::Chat(_)));
    assert_eq!((p.kind_name(), p.timeout), ("chat_message", ASK_TIMEOUT));
    let wrong = |steps: &str| Workflow::parse(&format!("{CHAT}{steps}")).unwrap_err();
    assert!(wrong("  - chat_message: { say: a, ask: b }\n").contains("one of say"));
    assert!(wrong("  - chat_message: {}\n").contains("one of say"));
    assert!(wrong("  - chat_message: { say: a, timeout: 1h }\n").contains("does not wait"));
    assert!(wrong("  - chat_message: { ask: a, colour: red }\n").contains("not a setting"));
}

#[tokio::test]
async fn a_test_run_says_and_stands_in_for_the_answer() {
    let w = Workflow::parse(&format!(
        "{CHAT}  - chat_message: {{ say: 'Looking...' }}\n  - name: size\n    chat_message: {{ ask: 'Size for {{{{ value.message }}}}?' }}\n  - name: got\n    set: {{ size: steps.size.message }}\n"
    ))
    .unwrap();
    let record = crate::run::run(&w, &chat_event(), &DryRun::default()).await;
    assert_eq!(record.outcome, Outcome::Done);
    assert_eq!(record.steps[0].result.to_json(), r#"{"said":"Looking..."}"#);
    assert_eq!(
        record.steps[2].result.to_json(),
        r#"{"size":"(a sample answer)"}"#
    );
}

#[test]
fn what_a_run_says_its_question_and_the_reply_are_read_from_its_record() {
    let waiting = json!({
        "status": "waiting",
        "steps": [{ "name": "a", "kind": "chat_message", "result": { "said": "One moment" }, "error": null }],
        "waiting": { "step": "q", "kind": "chat", "question": "Which size?" },
    });
    assert_eq!(question(&waiting).as_deref(), Some("Which size?"));
    assert_eq!(said(&waiting), ["One moment"]);
    assert_eq!(
        crate::chat::answer_of(&waiting),
        crate::chat::Answer::Said {
            text: "Which size?".to_owned(),
            data: None
        }
    );
    let done = json!({
        "status": "done",
        "steps": [
            { "name": "a", "kind": "chat_message", "result": { "said": "One moment" }, "error": null },
            { "name": "q", "kind": "chat_message", "result": { "message": "M", "files": [] }, "error": null },
            { "name": "b", "kind": "chat_message", "result": { "said": "Got it" }, "error": null },
            { "name": "answer", "kind": "set", "result": { "text": "Sent in M" }, "error": null },
        ],
    });
    assert_eq!(question(&done), None);
    assert_eq!(
        said(&done),
        ["Got it"],
        "what was said before the question went with it"
    );
    assert_eq!(last_reply(&done).as_deref(), Some("M"));
    assert_eq!(last_reply(&waiting), None);
}

#[test]
fn a_question_waits_only_in_a_run_a_chat_started() {
    let form = waiting_form("Size?", &chat_event().details).unwrap();
    assert_eq!(
        form,
        json!({ "title": "Size?", "session": "s-1234567890abcdef", "reply": "r1" })
    );
    let webhook = Value::from_json(&json!({ "trigger": "webhook" }));
    assert!(waiting_form("Size?", &webhook).is_err());
    assert!(waiting_form("Size?", &Value::Null).is_err());
}
