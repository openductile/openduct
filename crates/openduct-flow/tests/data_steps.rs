// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The data steps in a workflow. `jwt`: a token signed with a credential's key and checked by the next step, a token
//! from a request's header read, what a test run does with no secret, and the settings refused. `markdown`: a text
//! written as HTML and back. `compare`: two lists told apart, and a branch for each part. And a workflow's
//! `timeout`: a run that takes longer is stopped in the middle of a step, and fails. `only_new`: what earlier runs
//! passed is not passed again, kept with the workflow's state; a repeated run passes again what it passed;
//! `forget_after` keeps when each key was seen, and is refused where it cannot apply. And a workspace's variables,
//! read as `vars`.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;
use std::sync::Arc;

use openduct_expr::Value;
use openduct_flow::tables::{Access, MemoryTables, Tables};
use openduct_flow::{
    Credential, DryRun, Effects, Event, HttpRequest, Live, Outcome, RunRecord, Secrets, Workflow, run,
};
use serde_json::{Value as Json, json};

#[derive(Debug)]
struct Held;

impl Secrets for Held {
    fn get(&self, name: &str) -> Option<Credential> {
        let fields: &[(&str, &str)] = match name {
            "partner-key" => &[("secret", "a-made-up-shared-secret")],
            "billing-api" => &[("token", "stand-in-token-value")],
            _ => return None,
        };
        Some(Credential {
            kind: if name == "billing-api" { "header" } else { "jwt" }.to_owned(),
            fields: fields
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect::<BTreeMap<_, _>>(),
        })
    }
}

fn go(workflow: &str, value: &Json, effects: &dyn Effects) -> RunRecord {
    let workflow = Workflow::parse(workflow).unwrap_or_else(|e| panic!("{e}"));
    let event = Event {
        value: Value::from_json(value),
        details: Value::Null,
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(run(&workflow, &event, effects))
}

fn result(record: &RunRecord, step: &str) -> Json {
    let found = record
        .steps
        .iter()
        .find(|s| s.name == step)
        .unwrap_or_else(|| panic!("no step {step}: {}", record.to_json()));
    serde_json::from_str(&found.result.to_json()).unwrap()
}

const SIGN_AND_CHECK: &str = r#"
name: partner token
format: 2
steps:
  - name: token
    jwt:
      action: sign
      credential: partner-key
      algorithm: HS512
      claims: { sub: "{{ value.customer }}", aud: partner.example, scope: [orders, invoices] }
      header: { kid: key-2026 }
      expires_in: 15m
  - name: checked
    jwt:
      action: verify
      credential: partner-key
      algorithm: HS512
      token: "Bearer {{ steps.token.token }}"
      audience: partner.example
  - name: forged
    jwt:
      action: verify
      credential: partner-key
      algorithm: HS256
      token: "{{ steps.token.token }}"
  - name: read
    jwt: { action: decode, token: "{{ steps.token.token }}" }
"#;

#[test]
fn a_token_signed_in_one_step_is_checked_in_the_next() {
    let live = Live::new("127.0.0.1:1", false)
        .unwrap()
        .with_secrets(Arc::new(Held));
    let record = go(SIGN_AND_CHECK, &json!({ "customer": "cus-41" }), &live);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    let token = result(&record, "token");
    assert_eq!(
        token["header"],
        json!({"alg": "HS512", "typ": "JWT", "kid": "key-2026"})
    );
    assert_eq!(token["claims"]["sub"], "cus-41");
    assert_eq!(
        token["claims"]["exp"].as_i64().unwrap() - token["claims"]["iat"].as_i64().unwrap(),
        900
    );
    let checked = result(&record, "checked");
    assert_eq!(checked["valid"], true, "{checked}");
    assert_eq!(checked["claims"]["scope"], json!(["orders", "invoices"]));
    let forged = result(&record, "forged");
    assert_eq!(forged["valid"], false);
    assert_eq!(forged["reason"], "it is signed with HS512, not HS256");
    assert_eq!(result(&record, "read")["claims"]["aud"], "partner.example");
}

#[test]
fn a_test_run_signs_with_a_stand_in_and_says_it_did_not_check() {
    let mut credentials = BTreeMap::new();
    credentials.insert("partner-key".to_owned(), Held.get("partner-key").unwrap());
    let test_run = DryRun {
        credentials,
        ..DryRun::default()
    };
    let record = go(SIGN_AND_CHECK, &json!({ "customer": "cus-41" }), &test_run);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    let token = &record.steps[0];
    assert_eq!(
        serde_json::from_str::<Json>(&token.test.as_ref().unwrap().to_json()).unwrap()["note"],
        "a stand-in signature: a test run reads no secret"
    );
    assert_eq!(result(&record, "checked")["valid"], Json::Null);
    // The algorithm is still checked first: a token of another is refused, even in a test run.
    assert_eq!(result(&record, "forged")["valid"], Json::Null);
    // A credential the workspace has not added: the test run goes on, as with every other step.
    let none = go(SIGN_AND_CHECK, &json!({}), &DryRun::default());
    assert_eq!(none.outcome, Outcome::Done, "{}", none.to_json());
    // A live run with a credential of another kind fails plainly.
    let other = SIGN_AND_CHECK.replace(
        "credential: partner-key\n      algorithm: HS512\n      claims",
        "credential: billing-api\n      algorithm: HS512\n      claims",
    );
    let live = Live::new("127.0.0.1:1", false)
        .unwrap()
        .with_secrets(Arc::new(Held));
    match go(&other, &json!({}), &live).outcome {
        Outcome::Failed { error, .. } => {
            assert!(error.contains("billing-api is a header credential"), "{error}")
        }
        other => panic!("not failed: {other:?}"),
    }
}

#[test]
fn settings_a_jwt_step_does_not_take_are_refused() {
    let refused = |step: &str| {
        Workflow::parse(&format!(
            "name: t\nformat: 2\nsteps:\n  - name: j\n    jwt: {step}\n"
        ))
        .err()
        .unwrap_or_else(|| panic!("read: {step}"))
    };
    assert!(refused("{ action: mint }").contains("sign, verify or decode"));
    assert!(refused("{ action: sign, claims: { a: 1 } }").contains("credential"));
    assert!(refused("{ action: sign, credential: k }").contains("claims"));
    assert!(refused("{ action: verify, credential: k }").contains("token"));
    assert!(refused("{ action: sign, credential: k, claims: {}, algorithm: none }").contains("HS256, HS384"));
    assert!(
        refused("{ action: sign, credential: k, claims: {}, token: x }")
            .contains("jwt.token: not one of its settings")
    );
    assert!(
        refused("{ action: decode, token: x, credential: k }")
            .contains("jwt.credential: not one of its settings")
    );
    assert!(refused("{ action: sign, credential: k, claims: {}, expires_in: 2y }").contains("expires_in"));
    assert!(refused("{ action: verify, credential: k, token: x, leeway: 1h }").contains("at most 600s"));
}

#[test]
fn markdown_is_written_as_html_and_html_as_markdown() {
    let workflow = r#"
name: newsletter
format: 2
steps:
  - name: html
    markdown: { to: html, text: "{{ value.draft }}" }
  - name: kept
    markdown: { to: html, text: "{{ value.draft }}", raw_html: keep }
  - name: back
    markdown: { to: markdown, text: "{{ steps.html }}" }
  - name: none
    markdown: { to: html, text: "{{ value.missing }}" }
"#;
    let draft = "# News\n\nOur **hats** are in. <u>Today</u> only: [see](https://shop.example/hats)";
    let record = go(workflow, &json!({ "draft": draft }), &DryRun::default());
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    assert_eq!(
        result(&record, "html"),
        "<h1>News</h1>\n<p>Our <strong>hats</strong> are in. &lt;u&gt;Today&lt;/u&gt; only: <a href=\"https://shop.example/hats\">see</a></p>\n"
    );
    assert!(result(&record, "kept").as_str().unwrap().contains("<u>Today</u>"));
    assert_eq!(
        result(&record, "back"),
        "# News\n\nOur **hats** are in. <u>Today</u> only: [see](https://shop.example/hats)"
    );
    assert_eq!(result(&record, "none"), Json::Null);
    let refused = |step: &str| {
        Workflow::parse(&format!(
            "name: t\nformat: 2\nsteps:\n  - name: m\n    markdown: {step}\n"
        ))
        .err()
        .unwrap_or_else(|| panic!("read: {step}"))
    };
    assert!(refused("{ to: pdf, text: x }").contains("html (Markdown written as HTML) or markdown"));
    assert!(refused("{ to: html }").contains("markdown.text"));
    assert!(
        refused("{ to: markdown, text: x, raw_html: keep }").contains("raw_html: not one of its settings")
    );
    assert!(refused("{ to: html, text: x, raw_html: strip }").contains("escape or keep"));
}

#[test]
fn two_lists_are_compared_and_each_part_goes_its_own_way() {
    let workflow = r#"
name: crm against the sheet
format: 2
steps:
  - name: changes
    compare:
      a: "{{ value.crm }}"
      b: "{{ value.sheet }}"
      on: { email: Email }
      fields: [plan]
  - name: to_add
    set:
      emails: "{{ ForAll(steps.changes.only_in_b, Email) }}"
      changed: '{{ ForAll(steps.changes.different, b.Email & ": " & a.plan & " -> " & b.plan) }}'
"#;
    let value = json!({
        "crm": [{"email": "ada@shop.example", "plan": "pro"}, {"email": "bo@shop.example", "plan": "free"}],
        "sheet": [{"Email": "bo@shop.example", "plan": "team"}, {"Email": "cy@shop.example", "plan": "free"}]
    });
    let record = go(workflow, &value, &DryRun::default());
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    let changes = result(&record, "changes");
    assert_eq!(
        changes["only_in_a"],
        json!([{"email": "ada@shop.example", "plan": "pro"}])
    );
    assert_eq!(changes["different"][0]["fields"], json!(["plan"]));
    let to_add = result(&record, "to_add");
    assert_eq!(to_add["emails"], json!(["cy@shop.example"]));
    assert_eq!(to_add["changed"], json!(["bo@shop.example: free -> team"]));
    let refused = |step: &str| {
        Workflow::parse(&format!(
            "name: t\nformat: 2\nsteps:\n  - name: c\n    compare: {step}\n"
        ))
        .err()
        .unwrap_or_else(|| panic!("read: {step}"))
    };
    assert!(refused("{ a: x, b: y }").contains("compare.on"));
    assert!(refused("{ a: x, on: id }").contains("compare.b: a list of records"));
    assert!(refused("{ a: x, b: y, on: id, fields: [] }").contains("at least one field"));
    assert!(refused("{ a: x, b: y, on: id, loosely: maybe }").contains("true or false"));
    assert!(refused("{ a: x, b: y, on: id, join: left }").contains("compare.join: not one of its settings"));
}

#[test]
fn a_run_longer_than_its_workflow_s_timeout_is_stopped_and_fails() {
    let slow = "name: slow\nformat: 2\ntimeout: 1s\nsteps:\n  - name: first\n    set: { a: 1 }\n  - name: nap\n    wait: 5m\n  - name: after\n    set: { b: 2 }\n";
    // A test run does not wait: a live one does.
    let live = Live::new("127.0.0.1:1", false).unwrap();
    // Read before the clock starts: the first workflow a process reads loads every built-in app, which on a busy
    // machine takes seconds that are no part of the run.
    let workflow = Workflow::parse(slow).unwrap();
    let started = std::time::Instant::now();
    let record = run_on(&workflow, &json!({}), &json!(null), &live);
    // Stopped in the middle of the wait - at its timeout, and long before the wait's own end (five minutes) - not at
    // its end. The margin is wide so that a loaded machine cannot make a run stopped in time look late.
    let took = started.elapsed();
    assert!(
        (std::time::Duration::from_secs(1)..std::time::Duration::from_secs(60)).contains(&took),
        "{took:?}"
    );
    match &record.outcome {
        Outcome::Failed { at, error } => {
            assert_eq!(at, "nap");
            assert_eq!(error, "the run took longer than the workflow's timeout, 1s");
        }
        other => panic!("not failed: {other:?}"),
    }
    assert_eq!(record.steps.len(), 1, "{}", record.to_json());
    // Within its time, a run is as it was.
    let quick = slow.replace("wait: 5m", "wait: 10ms");
    assert_eq!(go(&quick, &json!({}), &live).outcome, Outcome::Done);
    for wrong in ["0s", "4h", "soon", "[1]"] {
        let refused = Workflow::parse(&format!(
            "name: t\ntimeout: {wrong}\nsteps:\n  - name: a\n    set: {{ a: 1 }}\n"
        ))
        .err()
        .unwrap_or_else(|| panic!("read: {wrong}"));
        assert!(refused.contains("timeout: how long a run may take"), "{refused}");
    }
    assert_eq!(
        Workflow::parse("name: t\ntimeout: 90s\nsteps:\n  - name: a\n    set: { a: 1 }\n")
            .unwrap()
            .timeout,
        Some(std::time::Duration::from_secs(90))
    );
}

type Pending<'a> = std::pin::Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

/// A run's effects: the workflow's state kept in memory, nothing else.
#[derive(Debug, Default)]
struct Kept {
    tables: Arc<MemoryTables>,
}

impl Effects for Kept {
    fn http<'a>(&'a self, _: HttpRequest) -> Pending<'a> {
        Box::pin(async { Err("no HTTP here".to_owned()) })
    }
    fn write<'a>(&'a self, _: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async { Err("no topics here".to_owned()) })
    }
    fn credential(&self, name: &str) -> Result<Credential, String> {
        Err(format!("no credential {name}"))
    }
    fn file<'a>(&'a self, path: &'a str) -> Pending<'a> {
        Box::pin(async move { Err(format!("no file {path}")) })
    }
    fn tables(&self) -> Access<'_> {
        Access::Write(self.tables.as_ref())
    }
}

fn run_on(workflow: &Workflow, value: &Json, details: &Json, effects: &dyn Effects) -> RunRecord {
    let event = Event {
        value: Value::from_json(value),
        details: Value::from_json(details),
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(run(workflow, &event, effects))
}

const ONLY_NEW: &str = r#"
name: new orders
format: 2
steps:
  - name: fresh
    only_new: { items: "{{ value.orders }}", key: "{{ item.id }}", remember: 3 }
"#;

#[test]
fn only_what_no_earlier_run_passed_is_passed_and_the_oldest_keys_are_forgotten() {
    let kept = Kept::default();
    let workflow = Workflow::parse(ONLY_NEW).unwrap();
    let ids = |record: &RunRecord| -> Vec<i64> {
        assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
        result(record, "fresh")
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o["id"].as_i64().unwrap())
            .collect()
    };
    let orders = |ids: &[i64]| json!({ "orders": ids.iter().map(|i| json!({"id": i, "total": 10})).collect::<Vec<_>>() });
    let at = |n: u32| json!({ "trigger": "schedule", "at": format!("2026-12-04T0{n}:00:00Z") });
    // A repeat within one list passes once.
    assert_eq!(
        ids(&run_on(&workflow, &orders(&[1, 2, 2]), &at(1), &kept)),
        vec![1, 2]
    );
    assert_eq!(
        ids(&run_on(&workflow, &orders(&[1, 2, 3]), &at(2), &kept)),
        vec![3]
    );
    // The same event again - a run repeated after a crash - passes what it passed the first time.
    assert_eq!(
        ids(&run_on(&workflow, &orders(&[1, 2, 3]), &at(2), &kept)),
        vec![3]
    );
    // Remembering 3, the 4th and 5th push out 1 and 2.
    assert_eq!(
        ids(&run_on(&workflow, &orders(&[4, 5]), &at(3), &kept)),
        vec![4, 5]
    );
    assert_eq!(
        ids(&run_on(&workflow, &orders(&[1, 3, 5]), &at(4), &kept)),
        vec![1]
    );
    // A test run reads what is remembered and keeps nothing.
    let test_run = DryRun {
        tables: Some(Arc::clone(&kept.tables) as Arc<dyn Tables>),
        ..DryRun::default()
    };
    let tried = run_on(&workflow, &orders(&[1, 6]), &at(5), &test_run);
    assert_eq!(ids(&tried), vec![6]);
    assert_eq!(ids(&run_on(&workflow, &orders(&[6]), &at(6), &kept)), vec![6]);
    // Cleared, everything is new again; the history is the step's own name unless it says.
    let clear = Workflow::parse("name: new orders\nformat: 2\nsteps:\n  - name: forget\n    only_new: { clear: true, history: fresh }\n").unwrap();
    let cleared = run_on(&clear, &json!({}), &at(7), &kept);
    assert_eq!(result(&cleared, "forget"), json!({"cleared": true}));
    assert_eq!(
        ids(&run_on(&workflow, &orders(&[1, 6]), &at(8), &kept)),
        vec![1, 6]
    );
}

#[test]
fn only_higher_numbers_or_later_times_and_blank_keys_refused() {
    let kept = Kept::default();
    let later = Workflow::parse(
        "name: feed\nformat: 2\nsteps:\n  - name: since\n    only_new: { items: \"{{ value.posts }}\", key: \"{{ item.published }}\", keep: later }\n",
    )
    .unwrap();
    let posts =
        |days: &[&str]| json!({ "posts": days.iter().map(|d| json!({"published": d})).collect::<Vec<_>>() });
    let at = |n: u32| json!({ "at": n });
    let first = run_on(
        &later,
        &posts(&["2026-12-01", "2026-12-02T10:00:00Z"]),
        &at(1),
        &kept,
    );
    assert_eq!(result(&first, "since").as_array().unwrap().len(), 2);
    let second = run_on(
        &later,
        &posts(&["2026-12-02T10:00:00Z", "2026-12-02T10:00:01+00:00", "2026-11-30"]),
        &at(2),
        &kept,
    );
    assert_eq!(
        result(&second, "since"),
        json!([{"published": "2026-12-02T10:00:01+00:00"}])
    );
    // Repeated, it passes the same again: it compares with the highest from before it.
    let again = run_on(
        &later,
        &posts(&["2026-12-02T10:00:00Z", "2026-12-02T10:00:01+00:00", "2026-11-30"]),
        &at(2),
        &kept,
    );
    assert_eq!(
        result(&again, "since"),
        json!([{"published": "2026-12-02T10:00:01+00:00"}])
    );
    let wrong = run_on(&later, &posts(&["soon"]), &at(3), &kept);
    match wrong.outcome {
        Outcome::Failed { error, .. } => assert_eq!(error, "items[0]: its key is not a date or a time"),
        other => panic!("{other:?}"),
    }
    let higher = Workflow::parse(
        "name: ids\nformat: 2\nsteps:\n  - name: up\n    only_new: { items: \"{{ value.rows }}\", key: \"{{ item.n }}\", keep: higher }\n",
    )
    .unwrap();
    let rows = |ns: Json| json!({ "rows": ns.as_array().unwrap().iter().map(|n| json!({"n": n})).collect::<Vec<_>>() });
    run_on(&higher, &rows(json!([5, "7"])), &at(1), &kept);
    let next = run_on(&higher, &rows(json!([6, 7, 8.5])), &at(2), &kept);
    assert_eq!(result(&next, "up"), json!([{"n": 8.5}]));
    let blank = run_on(&higher, &rows(json!([null])), &at(3), &kept);
    match blank.outcome {
        Outcome::Failed { error, .. } => assert_eq!(error, "items[0]: its key is blank"),
        other => panic!("{other:?}"),
    }
    let refused = |step: &str| {
        Workflow::parse(&format!(
            "name: t\nformat: 2\nsteps:\n  - name: o\n    only_new: {step}\n"
        ))
        .err()
        .unwrap_or_else(|| panic!("read: {step}"))
    };
    assert!(refused("{ key: x }").contains("only_new.items"));
    assert!(refused("{ items: x, keep: oldest }").contains("new, higher or later"));
    assert!(refused("{ items: x, keep: higher }").contains("only_new.key"));
    assert!(refused("{ items: x, remember: 0 }").contains("1 to 10000"));
    assert!(refused("{ items: x, remember: 10001 }").contains("1 to 10000"));
    assert!(refused("{ items: x, key: k, keep: later, remember: 5 }").contains("only the highest"));
    assert!(refused("{ items: x, history: 'a b' }").contains("history: a name"));
    assert!(refused("{ clear: true, items: x }").contains("only_new.items: not one of its settings"));
}

#[test]
fn ten_thousand_keys_fit_in_a_workflow_s_state() {
    let kept = Kept::default();
    let workflow = Workflow::parse(
        "name: many\nformat: 2\nsteps:\n  - name: fresh\n    only_new: { items: \"{{ value.ids }}\", remember: 10000 }\n",
    )
    .unwrap();
    for round in 0..2 {
        let ids: Vec<i64> = (0..10_000).map(|i| i + round * 10_000).collect();
        let record = run_on(
            &workflow,
            &json!({ "ids": ids }),
            &json!({ "round": round }),
            &kept,
        );
        assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
        assert_eq!(result(&record, "fresh").as_array().unwrap().len(), 10_000);
    }
    let state = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(kept.tables.state("many"))
        .unwrap();
    let size = Value::record(state.as_ref().clone()).size();
    assert!(size < 256 * 1024, "{size}");
}

#[test]
fn forget_after_keeps_when_each_key_was_seen_and_is_refused_where_it_cannot_apply() {
    let kept = Kept::default();
    let workflow = Workflow::parse(
        "name: ads\nformat: 2\nsteps:\n  - name: fresh\n    only_new: { items: \"{{ value.ads }}\", key: \"{{ item.id }}\", forget_after: 30d }\n",
    )
    .unwrap();
    let ads = |ids: &[i64]| json!({ "ads": ids.iter().map(|i| json!({"id": i})).collect::<Vec<_>>() });
    let passed = |record: &RunRecord| result(record, "fresh").as_array().unwrap().len();
    assert_eq!(
        passed(&run_on(&workflow, &ads(&[1, 2]), &json!({"n": 1}), &kept)),
        2
    );
    assert_eq!(
        passed(&run_on(&workflow, &ads(&[1, 2, 3]), &json!({"n": 2}), &kept)),
        1
    );
    // Each key's fingerprint, with the minute it was last seen beside it.
    let state = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(kept.tables.state("ads"))
        .unwrap();
    let Some(Value::Record(history)) = state.get("only_new.fresh") else {
        panic!("{state:?}")
    };
    let length = |name: &str| match history.get(name) {
        Some(Value::Text(t)) => t.len(),
        other => panic!("{name}: {other:?}"),
    };
    assert_eq!((length("seen"), length("seen_at")), (3 * 12, 3 * 5));
    let refused = |step: &str| {
        Workflow::parse(&format!(
            "name: t\nformat: 2\nsteps:\n  - name: o\n    only_new: {step}\n"
        ))
        .err()
        .unwrap_or_else(|| panic!("read: {step}"))
    };
    for keep in ["higher", "later"] {
        let error = refused(&format!(
            "{{ items: x, key: k, keep: {keep}, forget_after: 30d }}"
        ));
        assert!(
            error.contains(&format!(
                "only_new.forget_after: keep: {keep} remembers only the highest key, and never forgets it"
            )),
            "{error}"
        );
    }
    for wrong in ["soon", "30 days", "30s", "0d", "3651d", "[30]"] {
        let error = refused(&format!("{{ items: x, forget_after: {wrong} }}"));
        assert!(
            error.contains("only_new.forget_after: how long after it was last seen"),
            "{wrong}: {error}"
        );
    }
    assert!(
        refused("{ clear: true, forget_after: 30d }")
            .contains("only_new.forget_after: not one of its settings")
    );
    for right in ["1m", "90s", "12h", "3650d"] {
        let step = format!("{{ items: x, remember: 50, forget_after: {right} }}");
        Workflow::parse(&format!(
            "name: t\nformat: 2\nsteps:\n  - name: o\n    only_new: {step}\n"
        ))
        .unwrap_or_else(|e| panic!("{right}: {e}"));
    }
}

#[derive(Debug)]
struct Shop;

impl openduct_flow::Variables for Shop {
    fn values(&self) -> openduct_flow::variables::Values<'_> {
        Box::pin(async {
            Ok(BTreeMap::from([
                ("region".to_owned(), "eu-west".to_owned()),
                ("support_email".to_owned(), "help@shop.example".to_owned()),
                ("free_shipping_over".to_owned(), "50".to_owned()),
            ]))
        })
    }
}

#[test]
fn a_workspace_s_variables_are_read_as_vars_in_test_runs_too() {
    let workflow = r#"
name: reply
format: 2
steps:
  - name: reply
    set:
      to: "{{ vars.support_email }}"
      line: '{{ "Shipping from " & vars.region }}'
      free: "{{ value.total >= Value(vars.free_shipping_over) }}"
      missing: "{{ Coalesce(vars.not_set, \"none\") }}"
"#;
    let test_run = DryRun {
        variables: Some(Arc::new(Shop)),
        ..DryRun::default()
    };
    let record = go(workflow, &json!({ "total": 72 }), &test_run);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    assert_eq!(
        result(&record, "reply"),
        json!({"to": "help@shop.example", "line": "Shipping from eu-west", "free": true, "missing": "none"})
    );
    // With none, vars is an empty record: each variable is blank.
    let none = go(workflow, &json!({ "total": 72 }), &DryRun::default());
    assert_eq!(none.outcome, Outcome::Done, "{}", none.to_json());
    assert_eq!(result(&none, "reply")["to"], Json::Null);
    assert_eq!(result(&none, "reply")["missing"], "none");
    // The studio page's example, as it is written there.
    let page = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/studio.md")).unwrap();
    let example = page
        .split("## Variables")
        .nth(1)
        .and_then(|v| v.split("```yaml\n").nth(1))
        .and_then(|b| b.split("```").next())
        .unwrap();
    let record = go(example, &json!({ "days_late": 5 }), &test_run);
    assert_eq!(
        result(&record, "tell"),
        json!({"to": "help@shop.example", "late": true})
    );
    let live = Live::new("127.0.0.1:1", false)
        .unwrap()
        .with_variables(Arc::new(Shop));
    let record = go(workflow, &json!({ "total": 10 }), &live);
    assert_eq!(result(&record, "reply")["free"], false);
}
