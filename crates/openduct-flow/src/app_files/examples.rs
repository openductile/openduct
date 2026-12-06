// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What an app's actions answer, from its recorded exchanges (`apps/<id>/tests/*.yaml`, see [`super::recorded`]):
//! each recording's `result`, the vendor's answer as the action reads it. A test run sends nothing; it answers an
//! action with one of these, so the steps after it go through a list or read a field as they will. // test runs

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

use serde_json::Value as Json;

use super::AppDef;

/// The largest example kept, in bytes as JSON; a larger one is left out.
const MAX_EXAMPLE: usize = 64 * 1024;
/// The most recordings read for one app, and the largest file read.
const MAX_RECORDED: usize = 500;
const MAX_FILE: u64 = 256 * 1024;

/// One recording's answer: the file it is in, the action, the sign-in it was made with (none: the app's first), the
/// inputs it was made with, and the result.
#[derive(Debug, Clone)]
struct Example {
    file: String,
    action: String,
    sign_in: Option<String>,
    input: Json,
    result: Json,
}

/// The examples, by app id: the built-in apps' read once, an added app's when it is added.
fn held() -> &'static RwLock<HashMap<String, Vec<Example>>> {
    static HELD: OnceLock<RwLock<HashMap<String, Vec<Example>>>> = OnceLock::new();
    HELD.get_or_init(|| {
        let mut by_app: HashMap<String, Vec<Example>> = HashMap::new();
        for app in super::all() {
            let Some(dir) = app.source.strip_suffix("/app.yaml") else {
                continue;
            };
            let found: Vec<Example> = super::built_in::RECORDED
                .iter()
                .filter(|(of, _, _)| *of == dir)
                .filter_map(|(_, file, text)| read(file, text))
                .take(MAX_RECORDED)
                .collect();
            if !found.is_empty() {
                by_app.insert(app.id.clone(), found);
            }
        }
        RwLock::new(by_app)
    })
}

/// A recording's answer, when it has one: an action's, with a result (not a refusal, nor a trigger's), small enough.
fn read(file: &str, text: &str) -> Option<Example> {
    let recorded = crate::yaml_to_json(text).ok()?;
    let action = recorded.get("action")?.as_str()?.to_owned();
    let result = recorded.get("result").filter(|r| !r.is_null())?.clone();
    if recorded.get("error").is_some() || result.to_string().len() > MAX_EXAMPLE {
        return None;
    }
    Some(Example {
        file: file.to_owned(),
        action,
        sign_in: recorded.get("sign_in").and_then(Json::as_str).map(str::to_owned),
        input: given(recorded.get("input").unwrap_or(&Json::Null)),
        result,
    })
}

/// Keeps the recordings in `tests` (`*.yaml`) as app `app`'s examples, in place of any it had: an app of one's own
/// added from a folder. A folder that cannot be read gives none.
pub(super) fn add_dir(app: &str, tests: &std::path::Path) {
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(tests)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "yaml"))
                .filter(|p| std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() <= MAX_FILE))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    let found: Vec<Example> = files
        .iter()
        .take(MAX_RECORDED)
        .filter_map(|p| {
            let name = p.file_name()?.to_string_lossy().into_owned();
            read(&name, &std::fs::read_to_string(p).ok()?)
        })
        .collect();
    if let Ok(mut all) = held().write() {
        all.insert(app.to_owned(), found);
    }
}

/// Inputs as they are compared: the fields given, one left null (an optional input not given) left out.
fn given(inputs: &Json) -> Json {
    match inputs {
        Json::Object(fields) => Json::Object(
            fields
                .iter()
                .filter(|(_, v)| !v.is_null())
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        ),
        _ => Json::Object(serde_json::Map::new()),
    }
}

/// The words of a text, in small letters: what two queries of one kind share (`payment`).
fn words(text: &str) -> std::collections::BTreeSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(200)
        .map(str::to_lowercase)
        .collect()
}

/// How alike a recording's inputs and a step's are: the inputs both give with the same value, then the words the
/// texts of the others share, then how few of the recording's words the step's lack.
fn alike(recorded: &Json, step: &Json) -> (usize, usize, std::cmp::Reverse<usize>) {
    let (Json::Object(recorded), Json::Object(step)) = (recorded, step) else {
        return (0, 0, std::cmp::Reverse(0));
    };
    let (mut equal, mut shared, mut lacking) = (0, 0, 0);
    for (name, was) in recorded {
        match (was, step.get(name)) {
            (was, Some(is)) if super::recorded::same(was, is) => equal += 1,
            (Json::String(was), Some(Json::String(is))) => {
                let (was, is) = (words(was), words(is));
                shared += was.intersection(&is).count();
                lacking += was.difference(&is).count();
            }
            _ => {}
        }
    }
    (equal, shared, std::cmp::Reverse(lacking))
}

/// The example answer of `app`'s action `action`, for a credential of kind `kind` and a step given `inputs`: the
/// recording made with just those inputs first, then one made with that sign-in, then the one whose inputs are most
/// like the step's, then the one named after the action; none when the app recorded none for it. A test run with no
/// credential of the app's is answered as its request is made: as the app's first sign-in.
pub fn example(app: &AppDef, action: &str, kind: &str, inputs: &Json) -> Option<Json> {
    let first = app.sign_ins.first().map_or("", |s| s.id.as_str());
    let kind = if app.sign_in(kind).is_some() { kind } else { first };
    let all = held().read().ok()?;
    let inputs = given(inputs);
    let rank = |e: &Example| {
        let sign_in = e.sign_in.as_deref().unwrap_or(first);
        (
            !super::recorded::same(&e.input, &inputs),
            sign_in != kind,
            std::cmp::Reverse(alike(&e.input, &inputs)),
            e.file.strip_suffix(".yaml") != Some(action),
            e.file.clone(),
        )
    };
    all.get(&app.id)?
        .iter()
        .filter(|e| e.action == action)
        .min_by_key(|e| rank(e))
        .map(|e| e.result.clone())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_action_s_example_is_its_recorded_result() {
        let zendesk = super::super::find("zendesk").unwrap();
        let none = json!({});
        let example = |app: &AppDef, action: &str, kind: &str| super::example(app, action, kind, &none);
        let tickets = example(zendesk, "list_tickets", "zendesk").unwrap();
        assert!(tickets.as_array().is_some_and(|t| t.len() >= 2), "{tickets}");
        assert_eq!(tickets[0]["id"], json!(1));
        // A credential of the other sign-in: the recording made with it.
        let client = example(zendesk, "list_tickets", "zendesk_client").unwrap();
        assert_eq!(client, json!([{ "id": 1 }]));
        // A refusal is no example; an action with no recording has none.
        let hubspot = super::super::find("hubspot").unwrap();
        assert_eq!(
            example(hubspot, "create_contact", "hubspot").unwrap()["id"],
            "512"
        );
        assert!(example(zendesk, "no_such_action", "zendesk").is_none());
        assert!(read("t.yaml", "trigger: new\nexchanges: []\nids: []\n").is_none());
        assert!(read("t.yaml", "action: a\nexchanges: []\nerror: no\n").is_none());
        let big = format!(
            "action: a\nexchanges: []\nresult: \"{}\"\n",
            "x".repeat(MAX_EXAMPLE)
        );
        assert!(read("t.yaml", &big).is_none(), "a larger one is left out");
    }

    #[test]
    fn a_test_run_with_no_credential_is_answered_as_the_app_s_first_sign_in() {
        // Slack's message sent with a bot token answers with its ts; one sent to an incoming webhook, just "ok".
        let slack = super::super::find("slack").unwrap();
        let step = json!({ "channel": "#website", "text": "Publishing a page" });
        for kind in ["test", "", "slack"] {
            let sent = example(slack, "send", kind, &step).unwrap();
            assert_eq!(sent["answer"]["ts"], "1700000000.1", "{kind}: {sent}");
        }
        assert_eq!(
            example(slack, "send", "slack_webhook", &step).unwrap()["answer"],
            "ok"
        );
    }

    #[test]
    fn a_step_is_answered_with_the_recording_whose_inputs_are_most_like_its_own() {
        let quickbooks = super::super::find("quickbooks").unwrap();
        let find = |query: &str| {
            let inputs = json!({ "query": query, "max": null });
            example(quickbooks, "find", "quickbooks", &inputs).unwrap()
        };
        // The inputs of a recording exactly: that recording, whatever its file is called.
        assert!(find("select * from Payment").get("Payment").is_some());
        assert!(
            find("select * from Invoice where Balance > '0'")
                .get("Invoice")
                .is_some()
        );
        // Not those of any: the one most like them, by the words they share.
        let payments = find("select * from Payment where TxnDate > '2026-11-01'");
        assert!(payments.get("Payment").is_some(), "{payments}");
        let invoices = find("SELECT Id, Balance FROM Invoice ORDER BY DueDate");
        assert!(invoices.get("Invoice").is_some(), "{invoices}");
        // No inputs to go by: the one named after the action, as before.
        assert!(
            example(quickbooks, "find", "quickbooks", &json!(null))
                .unwrap()
                .get("Invoice")
                .is_some()
        );
        // The sign-in still comes before a likeness of inputs.
        let zendesk = super::super::find("zendesk").unwrap();
        assert_eq!(
            example(
                zendesk,
                "list_tickets",
                "zendesk_client",
                &json!({ "status": "open" })
            )
            .unwrap(),
            json!([{ "id": 1 }])
        );
    }

    #[test]
    fn inputs_are_alike_by_the_values_they_share_then_the_words() {
        let step = json!({ "list": "L1", "query": "select * from Payment", "limit": 10 });
        let alike = |recorded: Json| {
            let (equal, shared, lacking) = alike(&recorded, &step);
            (equal, shared, lacking.0)
        };
        assert_eq!(alike(json!({ "list": "L1", "limit": 10.0 })), (2, 0, 0));
        assert_eq!(alike(json!({ "query": "SELECT Id FROM payment" })), (0, 3, 1));
        assert_eq!(alike(json!({ "other": "L1" })), (0, 0, 0));
        assert_eq!(alike(json!(null)), (0, 0, 0));
        assert_eq!(given(&json!({ "a": null, "b": 1 })), json!({ "b": 1 }));
    }
}
