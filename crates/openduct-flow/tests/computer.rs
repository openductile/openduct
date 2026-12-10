// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The computer step against a stand-in desktop (`computer_support`: an RFB server with a picture of its own) and a
//! scripted model whose answers are written in each provider's published form: the model looks, clicks, types and
//! presses keys, and the desktop sees each; a large desktop is shown smaller and places turned back; a password
//! signs in; the count of actions, a person's stop and a person's approval hold; and each provider is asked and
//! answered in its own form. Neither a real VNC server nor a live model is part of these tests.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::cast_possible_truncation
)]

mod computer_support;

use std::collections::VecDeque;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use openduct_expr::Value;
use openduct_flow::approval::{Approver, Ask};
use openduct_flow::computer::{Desktops, Reach};
use openduct_flow::{
    Credential, DryRun, Effects, Event, HttpRequest, Live, Outcome, RunRecord, Secrets, Workflow, run,
};
use serde_json::{Value as Json, json};

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

#[derive(Debug)]
struct Held(&'static str);

impl Secrets for Held {
    fn get(&self, name: &str) -> Option<Credential> {
        let fields = |pairs: &[(&str, &str)]| {
            pairs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect()
        };
        match name {
            "model" => Some(Credential {
                kind: "ai".to_owned(),
                fields: fields(&[
                    ("base_url", "https://models.example.com/v1"),
                    ("api_key", "stand-in-key"),
                    ("model", "desk-1"),
                    ("api", self.0),
                ]),
            }),
            "screen" => Some(Credential {
                kind: "vnc".to_owned(),
                fields: fields(&[("password", "stand-in")]),
            }),
            "wrong" => Some(Credential {
                kind: "vnc".to_owned(),
                fields: fields(&[("password", "not-this")]),
            }),
            _ => None,
        }
    }
}

#[derive(Debug, Default)]
struct People {
    answers: Mutex<VecDeque<bool>>,
    asked: Mutex<Vec<Ask>>,
}

impl Approver for People {
    fn ask<'a>(&'a self, ask: Ask) -> Pending<'a> {
        Box::pin(async move {
            self.asked.lock().unwrap().push(ask);
            match self.answers.lock().unwrap().pop_front() {
                Some(answer) => Ok(Value::Bool(answer)),
                None => Err("nobody answered".to_owned()),
            }
        })
    }
}

/// A request the model was sent: its address, its headers, its body.
type Asked = (String, Vec<(String, String)>, Json);

/// A real desktop session, with a scripted model: each request answered by the next answer given, and kept.
struct WithModel {
    live: Live,
    desktops: Arc<Desktops>,
    answers: Mutex<VecDeque<Json>>,
    asked: Mutex<Vec<Asked>>,
    /// The request at which a person presses stop.
    stop_at: Option<usize>,
}

impl Effects for WithModel {
    fn http<'a>(&'a self, r: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            let body: Json = r
                .body
                .as_ref()
                .and_then(|(_, b)| serde_json::from_slice(b).ok())
                .unwrap_or(Json::Null);
            let n = {
                let mut asked = self.asked.lock().unwrap();
                asked.push((r.url.clone(), r.headers.clone(), body));
                asked.len()
            };
            if self.stop_at == Some(n) {
                assert_eq!(self.desktops.sessions("w1").len(), 1);
                assert!(
                    self.desktops.sessions("other").is_empty(),
                    "another workspace sees no session"
                );
                assert!(!self.desktops.stop("other", 1), "and stops none");
                assert!(self.desktops.stop("w1", 1));
            }
            let next = self.answers.lock().unwrap().pop_front().unwrap();
            Ok(Value::from_json(
                &json!({ "status": 200, "headers": {}, "body": next }),
            ))
        })
    }

    fn write<'a>(&'a self, _: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async { Err("no topics here".to_owned()) })
    }

    fn file<'a>(&'a self, _: &'a str) -> Pending<'a> {
        Box::pin(async { Err("no files here".to_owned()) })
    }

    fn credential(&self, name: &str) -> Result<Credential, String> {
        self.live.credential(name)
    }

    fn computer(&self) -> Reach<'_> {
        self.live.computer()
    }

    fn approve<'a>(&'a self, ask: Ask) -> Pending<'a> {
        self.live.approve(ask)
    }
}

fn with(port: u16, api: &'static str, people: &Arc<People>, answers: Vec<Json>) -> WithModel {
    let desktops = Arc::new(Desktops::parse(&[format!("office=127.0.0.1:{port}")]).unwrap());
    WithModel {
        live: Live::new("127.0.0.1:1", false)
            .unwrap()
            .in_workspace("w1")
            .with_secrets(Arc::new(Held(api)))
            .with_desktops(Arc::clone(&desktops))
            .with_approver(Arc::clone(people) as Arc<dyn Approver>),
        desktops,
        answers: Mutex::new(answers.into()),
        asked: Mutex::new(Vec::new()),
        stop_at: None,
    }
}

fn go(workflow: &str, effects: &dyn Effects) -> RunRecord {
    let workflow = Workflow::parse(workflow).unwrap_or_else(|e| panic!("{e}"));
    let event = Event {
        value: Value::from_json(&json!({ "task": "Press the blue button and note it." })),
        details: Value::Null,
    };
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
        .block_on(run(&workflow, &event, effects))
}

fn result(record: &RunRecord, step: &str) -> Json {
    let found = record
        .steps
        .iter()
        .rev()
        .find(|s| s.name == step)
        .unwrap_or_else(|| panic!("{}", record.to_json()));
    serde_json::from_str(&found.result.to_json()).unwrap()
}

fn error(record: &RunRecord) -> String {
    match &record.outcome {
        Outcome::Failed { error, .. } => error.clone(),
        other => panic!("not failed: {other:?} {}", record.to_json()),
    }
}

fn step(more: &str) -> String {
    format!(
        "name: Desk\nsteps:\n  - name: desk\n    computer:\n      credential: model\n      desktop: office\n      \
         input: \"{{{{ value.task }}}}\"\n      settle: 100ms\n{more}"
    )
}

/// An answer in Anthropic's form: its blocks.
fn blocks(blocks: Json) -> Json {
    json!({ "role": "assistant", "content": blocks, "stop_reason": "tool_use",
            "usage": { "input_tokens": 100, "output_tokens": 20 } })
}

fn member(id: &str, name: &str, input: Json) -> Json {
    json!({ "type": "tool_use", "id": id, "name": name, "toolset_name": "computer", "input": input })
}

fn says(text: &str) -> Json {
    blocks(json!([{ "type": "text", "text": text }]))
}

#[test]
fn a_model_looks_clicks_types_and_presses_keys_on_a_desktop_the_admin_named() {
    let (port, screen) = computer_support::desktop(800, 600, true);
    let people = Arc::new(People::default());
    let effects = with(
        port,
        "messages",
        &people,
        vec![
            blocks(
                json!([{ "type": "text", "text": "Let me look." }, member("t1", "screenshot", json!({}))]),
            ),
            blocks(json!([
                member("t2", "left_click", json!({ "coordinate": [150, 70] })),
                member("t3", "type", json!({ "text": "Done é" })),
                member("t4", "key", json!({ "text": "ctrl+s" })),
                member(
                    "t5",
                    "scroll",
                    json!({ "coordinate": [400, 300], "scroll_direction": "down", "scroll_amount": 2 })
                ),
                member("t6", "screenshot", json!({})),
            ])),
            // Most of this turn the service read from its cache, and says so beside what it read afresh.
            json!({ "content": [{ "type": "text", "text": "I pressed the button and saved." }],
                "stop_reason": "end_turn",
                "usage": { "input_tokens": 40, "cache_read_input_tokens": 50, "cache_creation_input_tokens": 10,
                           "output_tokens": 20 } }),
        ],
    );
    let record = go(&step("      desktop_credential: screen\n"), &effects);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    // The desktop saw it: the button pressed once where the model said, the text typed key by key, the keys held
    // together and let go in turn, the wheel turned twice.
    {
        let s = screen.lock().unwrap();
        assert_eq!(s.pressed, 1);
        assert!(s.pointer.contains(&(1, 150, 70)), "{:?}", s.pointer);
        let typed: Vec<u32> = s.keys.iter().filter(|(down, _)| *down).map(|(_, k)| *k).collect();
        assert_eq!(typed, [0x44, 0x6f, 0x6e, 0x65, 0x20, 0xe9, 0xffe3, 0x73]);
        assert_eq!(
            s.keys[s.keys.len() - 4..],
            [(true, 0xffe3), (true, 0x73), (false, 0x73), (false, 0xffe3)]
        );
        assert_eq!(
            s.pointer
                .iter()
                .filter(|(b, x, y)| *b == 16 && (*x, *y) == (400, 300))
                .count(),
            2
        );
    }
    // The model was asked in the toolset's form, and answered in it: a picture where it looked, words elsewhere.
    let asked = effects.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 3);
    assert_eq!(asked[0].0, "https://models.example.com/v1/messages");
    assert_eq!(
        asked[0].2["tools"],
        json!([{ "type": "computer_toolset_20260801" }])
    );
    assert_eq!(asked[0].2["model"], "desk-1");
    assert!(
        !asked[0].1.iter().any(|(name, _)| name == "anthropic-beta"),
        "the toolset needs no beta header"
    );
    assert_eq!(
        asked[0].2["messages"][0]["content"][0]["text"],
        "Press the blue button and note it."
    );
    let first = &asked[1].2["messages"][2]["content"][0];
    assert_eq!(
        (first["type"].as_str(), first["tool_use_id"].as_str()),
        (Some("tool_result"), Some("t1"))
    );
    assert_eq!(first["toolset_name"], "computer");
    let png = base64::engine::general_purpose::STANDARD
        .decode(first["content"][0]["source"]["data"].as_str().unwrap())
        .unwrap();
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert_eq!(
        png[16..24],
        [0, 0, 3, 32, 0, 0, 2, 88],
        "800 by 600, as the desktop is"
    );
    let second = asked[2].2["messages"][4]["content"].as_array().unwrap().clone();
    assert_eq!(second.len(), 5);
    assert_eq!(second[0]["content"][0]["text"], "OK");
    assert_eq!(second[4]["content"][0]["type"], "image");
    assert!(second.iter().all(|b| b["toolset_name"] == "computer"));
    // The record: what it said, each action, the pictures as the run's files, the tokens.
    let desk = result(&record, "desk");
    assert_eq!(desk["text"], "I pressed the button and saved.");
    let did: Vec<&str> = desk["actions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["did"].as_str().unwrap())
        .collect();
    assert_eq!(
        did,
        [
            "look at the screen",
            "click at 150,70",
            "type \"Done é\"",
            "press ctrl+s",
            "scroll 0 right, 2 down at 400,300",
            "look at the screen"
        ]
    );
    assert_eq!(desk["pictures"].as_array().unwrap().len(), 2, "{desk}");
    assert_eq!(desk["pictures"][0]["type"], "image/png");
    assert_eq!(desk["tokens"], json!({ "input": 300, "output": 60 }));
    assert_eq!(
        desk["desktop"],
        json!({ "name": "Stand-in desktop", "width": 800, "height": 600 })
    );
    assert!(
        effects.desktops.sessions("w1").is_empty(),
        "the session left the list"
    );
    assert!(
        people.asked.lock().unwrap().is_empty(),
        "nobody is asked unless the step says so"
    );

    // A wrong password, a missing one, a desktop the admin did not name: each said plainly, nothing asked of a model.
    for (more, why) in [
        (
            "      desktop_credential: wrong\n",
            "refused the sign-in: the password is wrong",
        ),
        ("", "asks for a VNC password"),
        ("      desktop_credential: model\n", "a desktop takes a vnc one"),
    ] {
        let effects = with(port, "messages", &people, vec![]);
        let said = error(&go(&step(more), &effects));
        assert!(said.contains(why), "{more}: {said}");
        assert!(effects.asked.lock().unwrap().is_empty());
    }
    let effects = with(port, "messages", &people, vec![]);
    let said = error(&go(
        &step("").replace("desktop: office", "desktop: elsewhere"),
        &effects,
    ));
    assert!(
        said.contains("there is no desktop \"elsewhere\": this installation has office"),
        "{said}"
    );
}

#[test]
fn a_large_desktop_is_shown_smaller_and_the_limits_a_stop_and_an_approval_hold() {
    let (port, screen) = computer_support::desktop(2560, 1600, false);
    let people = Arc::new(People::default());
    // Shown at half its size: the model's place is turned back into the desktop's.
    let effects = with(
        port,
        "messages",
        &people,
        vec![
            blocks(json!([member(
                "t1",
                "left_click",
                json!({ "coordinate": [75, 35] })
            )])),
            says("Pressed."),
        ],
    );
    let record = go(&step(""), &effects);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    assert_eq!(
        screen.lock().unwrap().pressed,
        1,
        "{:?}",
        screen.lock().unwrap().pointer
    );
    let asked = effects.asked.lock().unwrap().clone();
    let png = base64::engine::general_purpose::STANDARD
        .decode(
            asked[1].2["messages"][2]["content"][0]["content"][0]["source"]["data"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
    assert_eq!(png[16..24], [0, 0, 5, 0, 0, 0, 3, 32], "1280 by 800");

    // Its count of actions: one more is not done, and the model is told so.
    let clicks = || {
        blocks(json!([member(
            "t",
            "left_click",
            json!({ "coordinate": [75, 35] })
        )]))
    };
    let effects = with(
        port,
        "messages",
        &people,
        vec![clicks(), clicks(), says("I pressed it once more than allowed.")],
    );
    let before = screen.lock().unwrap().pressed;
    let record = go(&step("      max_actions: 1\n"), &effects);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    assert_eq!(screen.lock().unwrap().pressed, before + 1);
    let asked = effects.asked.lock().unwrap().clone();
    let told = &asked[2].2["messages"][4]["content"][0];
    assert_eq!(told["is_error"], true, "{told}");
    assert!(
        told["content"]
            .as_str()
            .unwrap()
            .contains("has done its 1 actions"),
        "{told}"
    );

    // A person stops the session: it ends before its next action.
    let mut effects = with(port, "messages", &people, vec![clicks(), clicks(), clicks()]);
    effects.stop_at = Some(2);
    let before = screen.lock().unwrap().pressed;
    let said = error(&go(&step(""), &effects));
    assert!(
        said.contains("a person stopped this session (after 1 action(s) on the desktop office)"),
        "{said}"
    );
    assert_eq!(screen.lock().unwrap().pressed, before + 1);
    assert!(effects.desktops.sessions("w1").is_empty());

    // With approve: all, a person is asked before each action that changes anything; a refusal is not done.
    people.answers.lock().unwrap().extend([false, true]);
    let effects = with(
        port,
        "messages",
        &people,
        vec![clicks(), clicks(), says("Pressed after approval.")],
    );
    let before = screen.lock().unwrap().pressed;
    let record = go(&step("      approve: all\n"), &effects);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    assert_eq!(screen.lock().unwrap().pressed, before + 1);
    let asked = people.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 2);
    assert_eq!(
        (asked[0].kind.as_str(), asked[0].what.as_str()),
        ("computer", "click at 75,35")
    );
    assert_eq!(asked[0].place, "the desktop office");
    let desk = result(&record, "desk");
    assert!(
        desk["actions"][0]["error"]
            .as_str()
            .unwrap()
            .contains("a person refused this action"),
        "{desk}"
    );

    // One run at a time on a desktop; and the admin's list is checked when it is given.
    for (given, why) in [
        ("office", "name=host:port"),
        ("office=host", "name=host:port"),
        ("my office=h:1", "name=host:port"),
        ("office=h:x", "name=host:port"),
    ] {
        assert!(
            Desktops::parse(&[given.to_owned()]).unwrap_err().contains(why),
            "{given}"
        );
    }
    assert!(
        Desktops::parse(&["a=h:1".to_owned(), "a=h:2".to_owned()])
            .unwrap_err()
            .contains("given twice")
    );
}

#[test]
fn each_provider_is_asked_and_answered_in_its_own_form() {
    let (port, screen) = computer_support::desktop(800, 600, false);
    let people = Arc::new(People::default());
    // OpenAI's Responses API: computer calls holding actions, each answered with a picture, the next request
    // naming the last response; a check the provider wants acknowledged waits for a person.
    people.answers.lock().unwrap().push_back(true);
    let effects = with(
        port,
        "",
        &people,
        vec![
            json!({ "id": "resp_1", "output": [{ "type": "computer_call", "call_id": "call_1", "status": "completed",
                "actions": [{ "type": "screenshot" }] }], "usage": { "input_tokens": 50, "output_tokens": 5 } }),
            json!({ "id": "resp_2", "output": [{ "type": "computer_call", "call_id": "call_2",
                "actions": [{ "type": "click", "button": "left", "x": 150, "y": 70 }, { "type": "keypress", "keys": ["ctrl", "s"] }],
                "pending_safety_checks": [{ "id": "sc_1", "code": "sensitive", "message": "Check this." }] }] }),
            json!({ "id": "resp_3", "output": [{ "type": "message", "content": [{ "type": "output_text", "text": "Pressed." }] }] }),
        ],
    );
    let record = go(&step("      instructions: Be careful.\n"), &effects);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    assert_eq!(result(&record, "desk")["text"], "Pressed.");
    assert_eq!(screen.lock().unwrap().pressed, 1);
    assert_eq!(
        people.asked.lock().unwrap().len(),
        2,
        "each action of a call with a check is approved"
    );
    let asked = effects.asked.lock().unwrap().clone();
    assert_eq!(asked[0].0, "https://models.example.com/v1/responses");
    assert_eq!(asked[0].2["tools"], json!([{ "type": "computer" }]));
    assert_eq!(asked[0].2["instructions"], "Be careful.");
    assert_eq!(
        asked[0].2["input"][0]["content"][0],
        json!({ "type": "input_text", "text": "Press the blue button and note it." })
    );
    assert!(asked[0].2.get("previous_response_id").is_none());
    assert_eq!(asked[1].2["previous_response_id"], "resp_1");
    let output = &asked[1].2["input"][0];
    assert_eq!(
        (output["type"].as_str(), output["call_id"].as_str()),
        (Some("computer_call_output"), Some("call_1"))
    );
    assert_eq!(output["output"]["type"], "computer_screenshot");
    assert!(
        output["output"]["image_url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,iVBOR")
    );
    assert_eq!(asked[2].2["previous_response_id"], "resp_2");
    assert_eq!(
        asked[2].2["input"][0]["acknowledged_safety_checks"][0]["id"],
        "sc_1"
    );

    // Anthropic's earlier tool: one tool named computer with the display's size, a beta header, the action in the
    // call's input - and no toolset name on the results.
    let effects = with(
        port,
        "messages",
        &people,
        vec![
            blocks(json!([{ "type": "tool_use", "id": "t1", "name": "computer",
                            "input": { "action": "double_click", "coordinate": [150, 70] } }])),
            says("Pressed twice."),
        ],
    );
    let before = screen.lock().unwrap().pressed;
    let record = go(&step("      tool: computer_20251124\n"), &effects);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    assert_eq!(screen.lock().unwrap().pressed, before + 2);
    let asked = effects.asked.lock().unwrap().clone();
    assert_eq!(
        asked[0].2["tools"],
        json!([{ "type": "computer_20251124", "name": "computer", "display_width_px": 800, "display_height_px": 600 }])
    );
    assert!(
        asked[0]
            .1
            .contains(&("anthropic-beta".to_owned(), "computer-use-2025-11-24".to_owned()))
    );
    assert!(
        asked[1].2["messages"][2]["content"][0]
            .get("toolset_name")
            .is_none()
    );
    // An action OpenDuct does not have is said to the model, and the turn's later calls are not done.
    let effects = with(
        port,
        "messages",
        &people,
        vec![
            blocks(json!([
                member("t1", "teleport", json!({})),
                member("t2", "left_click", json!({ "coordinate": [150, 70] }))
            ])),
            says("Could not."),
        ],
    );
    let before = screen.lock().unwrap().pressed;
    let record = go(&step(""), &effects);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    assert_eq!(screen.lock().unwrap().pressed, before);
    let asked = effects.asked.lock().unwrap().clone();
    let told = asked[1].2["messages"][2]["content"].as_array().unwrap().clone();
    assert!(
        told[0]["content"]
            .as_str()
            .unwrap()
            .contains("teleport: not an action this desktop takes")
    );
    assert_eq!(
        told[1]["content"],
        "Error: Not executed: an earlier computer action in this turn failed."
    );
}

#[test]
fn a_test_run_connects_to_nothing_and_the_settings_are_checked_when_the_workflow_is_read() {
    let record = go(&step(""), &DryRun::default());
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    let desk = result(&record, "desk");
    assert_eq!(
        (desk["test"].as_str(), desk["desktop"].as_str()),
        (Some("not run"), Some("office"))
    );
    let record = go(&step("      sample: { text: Exported. }\n"), &DryRun::default());
    assert_eq!(result(&record, "desk")["text"], "Exported.");
    for (step, why) in [
        (
            "computer: { desktop: office, input: x }",
            "the model's credential",
        ),
        (
            "computer: { credential: m, input: x }",
            "the desktop, by the name the installation's admin gave it",
        ),
        (
            "computer: { credential: m, desktop: '{{ value.d }}', input: x }",
            "the desktop, by the name",
        ),
        (
            "computer: { credential: m, desktop: office }",
            "the task, in full",
        ),
        (
            "computer: { credential: m, desktop: office, input: x, max_actions: 1000 }",
            "1 to 200",
        ),
        (
            "computer: { credential: m, desktop: office, input: x, timeout: 2h }",
            "how long",
        ),
        (
            "computer: { credential: m, desktop: office, input: x, approve: some }",
            "none, or all",
        ),
        (
            "computer: { credential: m, desktop: office, input: x, tool: computer_19990101 }",
            "whichever the model takes",
        ),
        (
            "computer: { credential: m, desktop: office, input: x, host: 127.0.0.1 }",
            "not a setting of computer",
        ),
    ] {
        let said = Workflow::parse(&format!("name: w\nsteps:\n  - {step}\n"))
            .err()
            .unwrap_or_else(|| panic!("read: {step}"));
        assert!(said.contains(why), "{step}: {said}");
    }
}

#[test]
fn a_model_that_answers_in_words_and_never_uses_the_desktop_fails_the_step_saying_so() {
    let (port, _screen) = computer_support::desktop(800, 600, false);
    let people = Arc::new(People::default());
    // A model with no computer tool: it tells the person to do it themselves.
    let words =
        "Since I am a language model and cannot click on your screen, you will need to do this yourself.";
    let effects = with(port, "messages", &people, vec![says(words)]);
    let record = go(&step(""), &effects);
    let said = error(&record);
    assert!(
        said.starts_with(
            "the model answered in words without once looking at the desktop or acting on it: a computer step \
             takes a model that uses the computer tool it is offered"
        ),
        "{said}"
    );
    assert!(said.contains("It said: Since I am a language model"), "{said}");
    assert!(
        said.ends_with("(after 0 action(s) on the desktop office)"),
        "{said}"
    );
    // What there was of it is in the failed step's record: its turn, its tokens, the desktop it reached.
    let desk = result(&record, "desk");
    assert_eq!((&desk["turns"], &desk["actions"]), (&json!(1), &json!([])));
    assert_eq!(desk["tokens"], json!({ "input": 100, "output": 20 }));
    assert_eq!(desk["desktop"]["width"], 800);
    assert!(desk.get("text").is_none() || desk["text"].is_null(), "{desk}");
    // A model that looks at the screen and then answers has used the desktop: its words are the step's answer.
    let effects = with(
        port,
        "messages",
        &people,
        vec![
            blocks(json!([member("t1", "screenshot", json!({}))])),
            says("The button is blue."),
        ],
    );
    let record = go(&step(""), &effects);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    assert_eq!(result(&record, "desk")["text"], "The button is blue.");
}
