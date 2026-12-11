// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;
use std::sync::Mutex;

use openduct_expr::Value;
use serde_json::{Value as Json, json};

use crate::apps::Credential;
use crate::model::{Kind, Workflow};
use crate::run::{DryRun, Effects, Event, HttpRequest, Outcome};

use super::Pending;

const HEAD: &str = "name: w\ntrigger: manual\nsteps:\n";

fn workflow(steps: &str) -> Result<Workflow, String> {
    Workflow::parse(&format!("{HEAD}{steps}"))
}

fn event(value: Json) -> Event {
    Event {
        value: Value::from_json(&value),
        details: Value::from_json(&json!({ "trigger": "manual" })),
    }
}

/// A studio that answers each request with the next of its answers, and keeps what it was asked.
struct Studio {
    kind: &'static str,
    answers: Mutex<Vec<Json>>,
    asked: Mutex<Vec<HttpRequest>>,
}

impl Studio {
    fn answering(answers: Vec<Json>) -> Self {
        Self {
            kind: "openduct",
            answers: Mutex::new(answers),
            asked: Mutex::new(Vec::new()),
        }
    }
}

impl Effects for Studio {
    fn http<'a>(&'a self, _: HttpRequest) -> Pending<'a> {
        Box::pin(async { Err("no HTTP here".to_owned()) })
    }
    fn write<'a>(&'a self, _: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async { Err("no topics here".to_owned()) })
    }
    fn credential(&self, name: &str) -> Result<Credential, String> {
        if name != "studio" {
            return Err(format!("no credential {name}"));
        }
        Ok(Credential {
            kind: self.kind.to_owned(),
            fields: BTreeMap::from([("token".to_owned(), "odapi_secret".to_owned())]),
        })
    }
    fn file<'a>(&'a self, _: &'a str) -> Pending<'a> {
        Box::pin(async { Err("no files here".to_owned()) })
    }
    fn studio<'a>(&'a self, request: HttpRequest) -> Pending<'a> {
        self.asked.lock().unwrap().push(request);
        let answer = self.answers.lock().unwrap().remove(0);
        Box::pin(async move { Ok(Value::from_json(&answer)) })
    }
}

fn ok(body: Json) -> Json {
    json!({ "status": 200, "headers": {}, "body": body })
}

#[test]
fn its_settings_are_read_and_what_does_not_fit_its_action_is_refused() {
    for good in [
        "  - openduct: { credential: studio, action: list_workflows }\n",
        "  - openduct: { credential: studio, action: list_runs, status: failed, since: '{{ value.from }}' }\n",
        "  - openduct: { credential: studio, action: get_run, workflow: w1, run: r1, steps: true }\n",
        "  - openduct: { credential: studio, action: run, workflow: w1, input: { order: '{{ value.id }}' } }\n",
        "  - openduct: { credential: studio, action: turn_off, workflow: '{{ value.id }}' }\n",
    ] {
        let w = workflow(good).unwrap();
        assert!(
            matches!(&w.steps[0].kind, Kind::Extra(e) if e.kind_name() == "openduct"),
            "{good}"
        );
    }
    let wrong = |steps: &str| workflow(steps).unwrap_err();
    assert!(wrong("  - openduct: { action: list_workflows }\n").contains("credential"));
    assert!(
        wrong("  - openduct: { credential: studio, action: delete }\n").contains("one of list_workflows")
    );
    assert!(wrong("  - openduct: { credential: studio, action: turn_off }\n").contains("workflow"));
    assert!(wrong("  - openduct: { credential: studio, action: get_run, workflow: w1 }\n").contains("run"));
    assert!(
        wrong("  - openduct: { credential: studio, action: metrics, workflow: w1, input: {} }\n")
            .contains("only for run")
    );
    assert!(
        wrong("  - openduct: { credential: studio, action: metrics, workflow: w1, since: x }\n")
            .contains("only for list_runs")
    );
    assert!(
        wrong("  - openduct: { credential: studio, action: metrics, workflow: w1, steps: true }\n")
            .contains("only for list_runs")
    );
    assert!(
        wrong("  - openduct: { credential: studio, action: list_workflows, colour: red }\n")
            .contains("not a setting")
    );
    assert!(
        wrong("  - openduct: { credential: studio, action: list_runs, limit: 100 }\n")
            .contains("of one workflow")
    );
    assert!(
        wrong("  - openduct: { credential: studio, action: list_runs, workflow: w1, limit: 501 }\n")
            .contains("1 to 500")
    );
}

#[tokio::test]
async fn each_action_asks_the_studio_its_own_api_with_the_token() {
    let studio = Studio::answering(vec![
        ok(json!({ "workflows": [{ "id": "w1", "name": "Writer" }] })),
        ok(json!({ "metrics": { "runs": 3, "tokens": { "total_tokens": 900 } } })),
        ok(json!({ "run": "r9" })),
        ok(json!({ "id": "w1", "active": false })),
    ]);
    let w = workflow(concat!(
        "  - name: all\n    openduct: { credential: studio, action: list_workflows }\n",
        "  - name: m\n    openduct: { credential: studio, action: metrics, workflow: '{{ value.id }}' }\n",
        "  - name: go\n    openduct: { credential: studio, action: run, workflow: w1, input: { order: '{{ value.order }}' } }\n",
        "  - name: off\n    openduct: { credential: studio, action: turn_off, workflow: w1 }\n"
    ))
    .unwrap();
    let record = crate::run::run(&w, &event(json!({ "id": "w1", "order": "A-1" })), &studio).await;
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.steps);
    let asked = studio.asked.lock().unwrap();
    let shown: Vec<(String, String, bool, Option<String>)> = asked
        .iter()
        .map(|r| {
            let body = r
                .body
                .as_ref()
                .map(|(_, b)| String::from_utf8_lossy(b).into_owned());
            (r.method.clone(), r.url.clone(), r.read, body)
        })
        .collect();
    assert_eq!(
        shown,
        vec![
            ("GET".into(), "/api/workflows".into(), true, None),
            ("GET".into(), "/api/workflows/w1/metrics".into(), true, None),
            (
                "POST".into(),
                "/api/workflows/w1/run".into(),
                false,
                Some(r#"{"input":{"order":"A-1"}}"#.into())
            ),
            (
                "POST".into(),
                "/api/workflows/w1/active".into(),
                false,
                Some(r#"{"active":false}"#.into())
            ),
        ]
    );
    assert!(asked.iter().all(|r| {
        r.headers
            .contains(&("authorization".into(), "Bearer odapi_secret".into()))
    }));
    assert_eq!(
        record.steps[0].result.to_json(),
        r#"{"workflows":[{"id":"w1","name":"Writer"}]}"#
    );
    assert_eq!(
        record.steps[1].result.to_json(),
        r#"{"runs":3,"tokens":{"total_tokens":900}}"#,
        "the metrics themselves"
    );
}

#[tokio::test]
async fn runs_are_kept_by_status_and_time_with_their_tokens_and_without_their_data_unless_asked() {
    let runs = json!({ "runs": [
        { "run": "r3", "status": "failed", "error": "429", "at": 3000, "ms": 40, "event": { "email": "a@example.com" },
          "steps": [{ "name": "ask", "kind": "ai", "ms": 30, "error": "429", "result": { "usage": { "prompt_tokens": 100, "completion_tokens": 20 }, "text": "secret" } }] },
        { "run": "r2", "status": "done", "error": null, "at": 2000, "ms": 50,
          "goal": { "status": "met", "value": 412, "of": 415, "says": "412 of 415 (99.3%) - target at least 95%: met" },
          "cost": { "amount": 0.0006, "currency": "USD", "says": "about 0.06 cents (prices set 2026-12-06)" },
          "steps": [{ "name": "ask", "kind": "ai", "ms": 40, "error": null, "result": { "usage": { "prompt_tokens": 300, "completion_tokens": 80 }, "text": "x" } }] },
        { "run": "r1", "status": "failed", "error": "boom", "at": 1000, "ms": 10, "steps": [] },
    ]});
    let studio = Studio::answering(vec![ok(runs.clone()), ok(runs.clone()), ok(runs)]);
    let w = workflow(concat!(
        "  - name: today\n    openduct: { credential: studio, action: list_runs, workflow: w1, status: failed, since: '1970-01-01T00:00:01.500Z', limit: 500 }\n",
        "  - name: one\n    openduct: { credential: studio, action: get_run, workflow: w1, run: r2, steps: true }\n",
        "  - name: gone\n    openduct: { credential: studio, action: get_run, workflow: w1, run: r0 }\n    on_error: continue\n"
    ))
    .unwrap();
    let record = crate::run::run(&w, &event(json!({})), &studio).await;
    let today: Json = serde_json::from_str(&record.steps[0].result.to_json()).unwrap();
    assert_eq!(today["count"], 1, "failed, and at or after the time: {today}");
    assert_eq!(today["tokens"], 120);
    let r3 = &today["runs"][0];
    assert_eq!(
        (
            r3["run"].as_str(),
            r3["failed_step"].as_str(),
            r3["tokens"].as_u64()
        ),
        (Some("r3"), Some("ask"), Some(120))
    );
    assert!(r3.get("event").is_none(), "a run's data is not copied: {r3}");
    assert_eq!(
        r3["steps"][0],
        json!({ "name": "ask", "kind": "ai", "ms": 30, "error": "429" })
    );
    let one: Json = serde_json::from_str(&record.steps[1].result.to_json()).unwrap();
    assert_eq!(one["tokens"], 380);
    assert_eq!(one["goal"]["status"], "met", "a run says whether it met its goal");
    assert_eq!(one["goal"]["value"], 412);
    assert_eq!(one["cost"]["says"], "about 0.06 cents (prices set 2026-12-06)");
    assert!(r3.get("goal").is_none(), "a run that failed has none");
    assert_eq!(
        one["steps"][0]["result"]["text"], "x",
        "with steps: true, their results"
    );
    assert!(
        record.steps[2]
            .error
            .as_deref()
            .unwrap()
            .contains("no run \"r0\"")
    );
    let asked = studio.asked.lock().unwrap();
    let urls: Vec<&str> = asked.iter().map(|r| r.url.as_str()).collect();
    assert_eq!(
        urls,
        [
            "/api/workflows/w1/runs?limit=500",
            "/api/workflows/w1/runs",
            "/api/workflows/w1/runs"
        ]
    );
}

#[tokio::test]
async fn every_workflows_runs_a_refusal_and_another_kind_of_credential() {
    let studio = Studio::answering(vec![
        ok(
            json!({ "runs": [{ "run": "r1", "workflow": { "id": "w1", "name": "Writer" }, "status": "done", "at": 1, "steps": [] }] }),
        ),
        json!({ "status": 403, "headers": {}, "body": { "error": "this needs an editor's role in the workspace" } }),
    ]);
    let w = workflow(concat!(
        "  - name: all\n    openduct: { credential: studio, action: list_runs }\n",
        "  - name: off\n    openduct: { credential: studio, action: turn_off, workflow: w1 }\n"
    ))
    .unwrap();
    let record = crate::run::run(&w, &event(json!({})), &studio).await;
    assert_eq!(studio.asked.lock().unwrap()[0].url, "/api/runs");
    let all: Json = serde_json::from_str(&record.steps[0].result.to_json()).unwrap();
    assert_eq!(all["runs"][0]["workflow"]["name"], "Writer");
    assert_eq!(
        record.steps[1].error.as_deref(),
        Some("the studio answered 403: this needs an editor's role in the workspace")
    );

    let mut other = Studio::answering(Vec::new());
    other.kind = "http_bearer";
    let w = workflow("  - openduct: { credential: studio, action: list_workflows }\n").unwrap();
    let record = crate::run::run(&w, &event(json!({})), &other).await;
    assert!(
        record.steps[0]
            .error
            .as_deref()
            .unwrap()
            .contains("takes an openduct one")
    );
    assert!(other.asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_workflow_named_by_its_name_fails_saying_how_one_is_named_and_asks_nothing() {
    let w = workflow("  - openduct: { credential: studio, action: run, workflow: Notify team }\n").unwrap();
    let studio = Studio::answering(Vec::new());
    let record = crate::run::run(&w, &event(json!({})), &studio).await;
    let Outcome::Failed { error, .. } = &record.outcome else {
        panic!("{:?}", record.outcome);
    };
    assert_eq!(
        error,
        "workflow: \"Notify team\" is not a workflow's id. A step names a workflow by its id (list_workflows gives \
         each one's); a workflow file may name it by its name, which a push turns into its id"
    );
    assert!(studio.asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_test_run_shows_what_it_would_ask_and_asks_nothing() {
    let w = workflow("  - openduct: { credential: studio, action: turn_off, workflow: w1 }\n").unwrap();
    let record = crate::run::run(&w, &event(json!({})), &DryRun::default()).await;
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.steps);
    let shown: Json = serde_json::from_str(&record.steps[0].result.to_json()).unwrap();
    assert_eq!(shown["test"], "not sent");
    assert_eq!(shown["request"]["url"], "/api/workflows/w1/active");
    assert_eq!(shown["request"]["headers"]["authorization"], "Bearer •••");

    // A list stands in empty, so the steps after it run.
    let w = workflow(concat!(
        "  - name: today\n    openduct: { credential: studio, action: list_runs, since: '{{ value.day }}' }\n",
        "  - name: count\n    set: { n: '{{ steps.today.count }}', none: '{{ steps.today.runs }}' }\n"
    ))
    .unwrap();
    let record = crate::run::run(&w, &event(json!({ "day": "2026-12-05" })), &DryRun::default()).await;
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.steps);
    assert_eq!(record.steps[1].result.to_json(), r#"{"n":0,"none":[]}"#);
    assert!(record.steps[0].result.to_json().contains("not sent"));
}

#[tokio::test]
async fn the_credentials_are_listed_by_name_and_a_test_run_gives_the_steps_sample() {
    let studio = Studio::answering(vec![ok(json!({ "credentials": [
        { "name": "slack", "kind": "slack", "fields": ["token"], "created": 1_768_212_000, "changed": 1_772_460_000, "updated": 1_796_626_800 },
    ]}))]);
    let w =
        workflow("  - name: keys\n    openduct: { credential: studio, action: list_credentials }\n").unwrap();
    let record = crate::run::run(&w, &event(json!({})), &studio).await;
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.steps);
    {
        let asked = studio.asked.lock().unwrap();
        assert_eq!(
            (asked[0].method.as_str(), asked[0].url.as_str(), asked[0].read),
            ("GET", "/api/credentials", true)
        );
    }
    let keys: Json = serde_json::from_str(&record.steps[0].result.to_json()).unwrap();
    assert_eq!(keys["credentials"][0]["changed"], 1_772_460_000);
    assert!(
        workflow("  - openduct: { credential: studio, action: list_credentials, workflow: w1 }\n")
            .unwrap_err()
            .contains("only for a workflow's actions")
    );

    // A test run: an empty list with no sample; the sample, as the step's result, with one - and nothing asked.
    let record = crate::run::run(&w, &event(json!({})), &DryRun::default()).await;
    let none: Json = serde_json::from_str(&record.steps[0].result.to_json()).unwrap();
    assert_eq!(none["credentials"], json!([]));
    let w = workflow(concat!(
        "  - name: keys\n    openduct:\n      credential: studio\n      action: list_credentials\n",
        "      sample: { credentials: [{ name: crm, kind: hubspot, changed: 5 }] }\n",
        "  - name: one\n    openduct: { credential: studio, action: get_workflow, workflow: w1, sample: { id: w1, version: 4, definition: { name: 'Orders {{ not a formula here }}' } } }\n",
        "  - name: seen\n    set: { name: '{{ First(steps.keys.credentials).name }}', version: '{{ steps.one.version }}' }\n"
    ))
    .unwrap();
    let record = crate::run::run(&w, &event(json!({})), &DryRun::default()).await;
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.steps);
    assert_eq!(record.steps[2].result.to_json(), r#"{"name":"crm","version":4}"#);
    assert!(
        record.steps[1]
            .result
            .to_json()
            .contains("{{ not a formula here }}"),
        "a sample is given as written"
    );

    // A real run asks the studio, whatever sample the step holds.
    let studio = Studio::answering(vec![ok(json!({ "credentials": [] }))]);
    let w = workflow(
        "  - openduct: { credential: studio, action: list_credentials, sample: { credentials: [{ name: crm }] } }\n",
    )
    .unwrap();
    let record = crate::run::run(&w, &event(json!({})), &studio).await;
    assert_eq!(record.steps[0].result.to_json(), r#"{"credentials":[]}"#);
    let big = format!(
        "  - openduct: {{ credential: studio, action: list_workflows, sample: {{ x: \"{}\" }} }}\n",
        "a".repeat(70 * 1024)
    );
    assert!(workflow(&big).unwrap_err().contains("sample"));
}
