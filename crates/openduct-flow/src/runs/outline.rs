// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A run without its values: how it ended, where, how long it took, the data it saved to be found by, and each step's
//! name, kind, tries and time - never what a step read or gave, what started the run, or an error's words (which
//! can quote a service's answer). It is what a history keeps of a run when its workflow keeps only steps, and what the
//! studio shows of a run whose workflow hides its values. In an installation that keeps no record values (Keep
//! nothing), it is all a history keeps of any run: without the data saved with it either, and with an error's kind
//! and status code in place of its words. A workflow's goal, measured, is kept in every outline: its numbers are
//! counts of the run's records, as its usage is.

use serde_json::{Map, Value as Json, json};

/// Why an outline has no error's words, as it says in their place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The history kept only the run's steps (`keep_runs`).
    NotKept,
    /// The workflow hides its runs' values (`hide_values`).
    Hidden,
    /// The installation keeps no record values (`--keep-values none`).
    NothingKept,
}

impl Why {
    fn said(self) -> &'static str {
        match self {
            Self::NotKept => "not kept: this workflow keeps only its runs' steps",
            Self::Hidden => "hidden: this workflow does not show its runs' values",
            Self::NothingKept => crate::keep_values::NOT_KEPT,
        }
    }
}

/// The fields of a run's record an outline keeps as they are: none of them holds a value of the run's - but `data`,
/// the values a step saved with the run on purpose, which Keep nothing leaves out too. `usage` is what the run used
/// (its AI calls and tokens, its bytes in and out), counts only: the installation's usage is added up from it.
const KEPT: &[&str] = &[
    "run",
    "at",
    "status",
    "ms",
    "trace",
    "data",
    "saved_ms",
    "usage",
    "usage_before",
    "test_identity", // the send guard: its event named a test customer (true, never who)
    "changed", // an answer it read had changed shape (true): what changed is with its values, and goes with them
];

/// `run` (a run as its history keeps it) without its values. With `answer`, a `respond` step keeps its result: the
/// answer its caller was given already, which the caller's wait reads from the history.
pub fn outline(run: &Json, why: Why, answer: bool) -> Json {
    let mut out = Map::new();
    for name in KEPT.iter().filter(|n| why != Why::NothingKept || **n != "data") {
        if let Some(v) = run.get(*name) {
            out.insert((*name).to_owned(), v.clone());
        }
    }
    // What the workflow is for, measured: the numbers and the sentence - counts, as the usage is - without the
    // formula's own words where it could not be worked out.
    if let Some(goal) = run.get("goal").filter(|g| g.is_object()) {
        out.insert("goal".to_owned(), super::goal::in_outline(goal));
    }
    said_in_place(&mut out, run, why);
    // What started it, by kind and time only (a schedule's with a spread: the time it was planned for, too).
    let trigger = &run["trigger"];
    let mut started = Map::new();
    for name in ["trigger", "at", "planned_at"] {
        if let Some(v) = trigger.get(name).filter(|v| v.is_string()) {
            started.insert(name.to_owned(), v.clone());
        }
    }
    out.insert("trigger".to_owned(), Json::Object(started));
    out.insert("event".to_owned(), Json::Null);
    if let Some(w) = run.get("waiting").and_then(Json::as_object) {
        let shown: Map<String, Json> = ["step", "kind", "until", "since"]
            .iter()
            .filter_map(|k| w.get(*k).map(|v| ((*k).to_owned(), v.clone())))
            .collect();
        out.insert("waiting".to_owned(), Json::Object(shown));
    }
    let steps: Vec<Json> = run["steps"]
        .as_array()
        .map(|steps| steps.iter().map(|s| step(s, why, answer)).collect())
        .unwrap_or_default();
    out.insert("steps".to_owned(), Json::Array(steps));
    let (marker, value) = match why {
        Why::NotKept => ("kept", json!("steps")),
        Why::Hidden => ("hidden", json!(true)),
        Why::NothingKept => ("kept", json!(NOTHING)),
    };
    out.insert(marker.to_owned(), value);
    Json::Object(out)
}

/// What an outline of a history that keeps no record values says it keeps (`"kept": "nothing"`).
pub const NOTHING: &str = "nothing";

/// Whether `run`, as a history kept it, is an outline Keep nothing made.
pub fn kept_nothing(run: &Json) -> bool {
    run.get("kept").and_then(Json::as_str) == Some(NOTHING)
}

/// A run's or a step's error's words replaced by why they are not shown - in Keep nothing, by what happened in fixed
/// words (its kind and status code), with its kind kept beside it too. What its request came to - not sent, answered,
/// may have arrived, and whether running it again may send it twice - is fixed words, kept as it is.
fn said_in_place(out: &mut Map<String, Json>, record: &Json, why: Why) {
    let failure = crate::delivery::Failure::from_json(record);
    match record.get("error").filter(|e| !e.is_null()) {
        Some(e) if why == Why::NothingKept => {
            // What happened, in fixed words - "answered 403", "timed out" - so a failure still says what to put
            // right; never the words, which can quote what a service said.
            let words = e.as_str().map_or_else(|| e.to_string(), str::to_owned);
            let kind = match failure.map(|f| f.delivery) {
                Some(crate::delivery::Delivery::MayHaveArrived(status)) => {
                    let mut kind = json!({ "kind": crate::keep_values::MAY_HAVE_ARRIVED });
                    if let (Some(status), Some(fields)) = (status, kind.as_object_mut()) {
                        fields.insert("status".to_owned(), json!(status));
                    }
                    kind
                }
                _ => crate::keep_values::error_kind(&words),
            };
            out.insert("error".to_owned(), json!(crate::keep_values::said_of(&kind)));
            out.insert("error_kind".to_owned(), kind);
        }
        Some(_) => {
            out.insert("error".to_owned(), json!(why.said()));
            for name in ["error_kind", "error_status"] {
                if let Some(v) = record.get(name) {
                    out.insert(name.to_owned(), v.clone());
                }
            }
        }
        None => {
            out.insert("error".to_owned(), Json::Null);
        }
    }
    if failure.is_some_and(|f| f.may_send_twice) {
        out.insert("may_send_twice".to_owned(), json!(true));
    }
}

fn step(s: &Json, why: Why, answer: bool) -> Json {
    let mut out = Map::new();
    // Where it ran (a loop's item, a branch) and the step it undid: the workflow's own names, and numbers.
    for name in ["name", "kind", "attempts", "ms", "place", "undo_of"] {
        if let Some(v) = s.get(name) {
            out.insert(name.to_owned(), v.clone());
        }
    }
    let failed = s.get("error").is_some_and(|e| !e.is_null());
    said_in_place(&mut out, s, why);
    crate::send_guard::outlined(s, &mut out); // held, a test customer reached: words and counts only
    let result = if answer && s["kind"] == "respond" && !failed {
        s.get("result").cloned().unwrap_or(Json::Null)
    } else if let Some(usage) = s.pointer("/result/usage").filter(|u| u.is_object()) {
        // An AI step's tokens: counts, not values - what the metrics add up.
        let counts: Map<String, Json> = usage
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(_, v)| v.is_number())
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        // With the model that used them, by its name: what a price list reads to say what the run cost.
        match s
            .pointer("/result/model")
            .and_then(Json::as_str)
            .filter(|m| crate::prices::model_name_ok(m))
        {
            Some(model) => json!({ "usage": counts, "model": model }),
            None => json!({ "usage": counts }),
        }
    } else {
        Json::Null
    };
    out.insert("result".to_owned(), result);
    Json::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run() -> Json {
        json!({
            "run": "0-7", "at": 1_700_000_000_000_i64, "status": "failed", "error": "answered 500: {\"email\":\"a@x.example\"}",
            "ms": 120, "trace": "abc", "data": { "order": "A-1" },
            "event": { "email": "a@x.example" },
            "trigger": { "trigger": "webhook", "at": "2026-12-04T10:00:00Z", "headers": { "x-key": "secret" }, "query": { "q": "a@x.example" } },
            "steps": [
                { "name": "ask", "kind": "ai", "attempts": 1, "ms": 80, "error": null, "logs": ["a@x.example"],
                  "result": { "text": "Dear a@x.example", "usage": { "prompt_tokens": 10, "completion_tokens": 5, "model": "m" } } },
                { "name": "reply", "kind": "respond", "attempts": 1, "ms": 1, "error": null, "result": { "status": 200, "body": { "ok": true } } },
                { "name": "send", "kind": "http", "attempts": 3, "ms": 30, "error": "answered 500: {\"email\":\"a@x.example\"}", "result": { "error": "x" } },
            ],
            "waiting": { "step": "approve", "kind": "approval", "until": 5, "since": 1, "form": { "title": "Pay a@x.example?" } },
        })
    }

    #[test]
    fn an_outline_keeps_how_a_run_went_and_none_of_its_values() {
        let o = outline(&run(), Why::Hidden, false);
        let text = o.to_string();
        assert!(!text.contains("a@x.example"), "{text}");
        assert!(!text.contains("secret"), "{text}");
        assert_eq!(o["status"], "failed");
        assert_eq!(o["run"], "0-7");
        assert_eq!(o["data"]["order"], "A-1");
        assert_eq!(o["hidden"], true);
        assert_eq!(
            o["trigger"],
            json!({ "trigger": "webhook", "at": "2026-12-04T10:00:00Z" })
        );
        assert_eq!(o["event"], Json::Null);
        assert_eq!(o["steps"][0]["name"], "ask");
        assert_eq!(
            o["steps"][0]["result"],
            json!({ "usage": { "prompt_tokens": 10, "completion_tokens": 5 } })
        );
        assert_eq!(o["steps"][1]["result"], Json::Null);
        assert_eq!(o["steps"][2]["attempts"], 3);
        assert!(
            o["steps"][2]["error"]
                .as_str()
                .unwrap_or_default()
                .starts_with("hidden")
        );
        assert!(o["error"].as_str().unwrap_or_default().starts_with("hidden"));
        assert_eq!(
            o["waiting"],
            json!({ "step": "approve", "kind": "approval", "until": 5, "since": 1 })
        );
    }

    #[test]
    fn keep_nothing_keeps_neither_the_saved_data_nor_an_errors_words_only_its_kind() {
        let o = outline(&run(), Why::NothingKept, false);
        let text = o.to_string();
        assert!(!text.contains("a@x.example"), "{text}");
        assert!(
            !text.contains("A-1"),
            "the data saved with the run is left out: {text}"
        );
        assert_eq!(o["kept"], NOTHING);
        assert!(kept_nothing(&o));
        assert_eq!(o["error_kind"], json!({ "kind": "answered", "status": 500 }));
        assert_eq!(
            o["steps"][2]["error_kind"],
            json!({ "kind": "answered", "status": 500 })
        );
        assert_eq!(
            o["steps"][1]["result"],
            Json::Null,
            "a caller's answer is held in memory, not here"
        );
        assert_eq!(o["steps"][0]["result"]["usage"]["prompt_tokens"], 10);
        // In the words' place, what happened: the status code, never what the service said.
        let said = "answered 500; its words are not kept: this installation keeps no record values";
        assert_eq!(
            (o["error"].as_str(), o["steps"][2]["error"].as_str()),
            (Some(said), Some(said))
        );
        assert_eq!(
            o["steps"][0]["error"],
            Json::Null,
            "a step that did not fail says nothing"
        );
        // The model that used the tokens is kept by its name, when it has the shape of one: never a text.
        let mut named = run();
        named["steps"][0]["result"]["model"] = json!("small-1-2026-10-01");
        let o = outline(&named, Why::NothingKept, false);
        assert_eq!(
            o["steps"][0]["result"],
            json!({ "usage": { "prompt_tokens": 10, "completion_tokens": 5 }, "model": "small-1-2026-10-01" })
        );
        named["steps"][0]["result"]["model"] = json!("Dear a@x.example, your order");
        let o = outline(&named, Why::NothingKept, false);
        assert!(o["steps"][0]["result"].get("model").is_none());
    }

    #[test]
    fn what_a_run_used_is_kept_in_every_outline_counts_only() {
        let mut whole = run();
        let used =
            json!({ "ai_calls": 1, "ai_tokens_in": 10, "ai_tokens_out": 5, "bytes_in": 64, "bytes_out": 32 });
        whole["usage"] = used.clone();
        // A later part of a run that waited: what its parts before used is kept beside it.
        let before = json!({ "ai_calls": 1, "ai_tokens_in": 4 });
        whole["usage_before"] = before.clone();
        for why in [Why::NotKept, Why::Hidden, Why::NothingKept] {
            let kept = outline(&whole, why, false);
            assert_eq!(
                (&kept["usage"], &kept["usage_before"]),
                (&used, &before),
                "{why:?}"
            );
        }
    }

    #[test]
    fn a_history_that_keeps_only_steps_keeps_the_answer_its_caller_was_given() {
        let o = outline(&run(), Why::NotKept, true);
        assert_eq!(o["kept"], "steps");
        assert_eq!(
            o["steps"][1]["result"],
            json!({ "status": 200, "body": { "ok": true } })
        );
        assert!(o["error"].as_str().unwrap_or_default().starts_with("not kept"));
        assert!(!o.to_string().contains("a@x.example"));
    }

    #[test]
    fn a_scheduled_run_keeps_when_it_was_due_and_when_it_was_planned() {
        let mut scheduled = run();
        scheduled["trigger"] = json!({
            "trigger": "schedule", "at": "2026-12-04T09:30:00Z", "slot": 1_796_376_600_000_i64,
            "planned_at": "2026-12-04T09:37:12Z", "planned": 1_796_377_032_000_i64,
        });
        let o = outline(&scheduled, Why::NothingKept, false);
        assert_eq!(
            o["trigger"],
            json!({ "trigger": "schedule", "at": "2026-12-04T09:30:00Z", "planned_at": "2026-12-04T09:37:12Z" })
        );
    }

    #[test]
    fn a_write_that_may_have_arrived_is_kept_as_that_in_every_outline() {
        let mut whole = run();
        let words = "no answer in time from https://api.example/a@x.example - the request was sent and may have arrived";
        whole["error"] = json!(words);
        whole["error_kind"] = json!("may_have_arrived");
        whole["may_send_twice"] = json!(true);
        whole["steps"][2]["error"] = json!(words);
        whole["steps"][2]["error_kind"] = json!("may_have_arrived");
        whole["steps"][2]["error_status"] = json!(504);
        whole["steps"][2]["may_send_twice"] = json!(true);
        let o = outline(&whole, Why::NothingKept, false);
        assert!(!o.to_string().contains("a@x.example"), "{o}");
        assert_eq!(o["error_kind"], json!({ "kind": "may have arrived" }));
        assert_eq!(
            o["steps"][2]["error_kind"],
            json!({ "kind": "may have arrived", "status": 504 })
        );
        assert_eq!(
            (&o["may_send_twice"], &o["steps"][2]["may_send_twice"]),
            (&json!(true), &json!(true))
        );
        assert_eq!(
            o["steps"][2]["error"],
            "answered 504: may have arrived; its words are not kept: this installation keeps no record values"
        );
        assert_eq!(
            o["error"],
            "may have arrived; its words are not kept: this installation keeps no record values"
        );
        // A history that kept no structured kind (an older run): the words say it.
        let mut older = run();
        older["steps"][2]["error"] = json!(words);
        let o = outline(&older, Why::NothingKept, false);
        assert_eq!(o["steps"][2]["error_kind"], json!({ "kind": "may have arrived" }));
        // Hidden values: the kind's fixed words are kept as they are.
        let o = outline(&whole, Why::Hidden, false);
        assert_eq!(
            (
                &o["steps"][2]["error_kind"],
                &o["steps"][2]["error_status"],
                &o["steps"][2]["may_send_twice"]
            ),
            (&json!("may_have_arrived"), &json!(504), &json!(true))
        );
        assert!(
            o["steps"][1].get("error_kind").is_none(),
            "a step that did not fail"
        );
    }
}
