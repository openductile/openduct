// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `javascript` and `python` steps on this machine's own Node.js and Python (`runtime`): read and checked with their
//! packages, run through the effects with what they name, and not run by a test run - which gives their sample, or
//! says what would run. A step without `runtime` stays on the built-in engine.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::pin::Pin;
use std::sync::{Arc, Mutex};

use openduct_expr::Value;
use openduct_flow::script_runtime::RuntimeRequest;
use openduct_flow::{
    DryRun, Effects, Event, Live, Outcome, RunRecord, ScriptRequest, Scripts, Workflow, run,
};
use serde_json::{Value as Json, json};

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

/// Scripts that answer what they were asked, and keep each request.
#[derive(Debug, Default)]
struct Seen(Mutex<Vec<ScriptRequest>>);

impl Scripts for Seen {
    fn run<'a>(&'a self, request: ScriptRequest) -> Pending<'a> {
        let runtime = request.runtime.as_ref().map(|r| r.runtime);
        self.0.lock().unwrap().push(request.clone());
        Box::pin(async move {
            Ok(Value::from_json(
                &json!({ "result": { "on": runtime }, "logs": ["ran"] }),
            ))
        })
    }
}

fn go(workflow: &str, effects: &dyn Effects) -> RunRecord {
    let workflow = Workflow::parse(workflow).unwrap_or_else(|e| panic!("{e}"));
    let event = Event {
        value: Value::from_json(&json!({ "name": "ana" })),
        details: Value::Null,
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(run(&workflow, &event, effects))
}

fn result(record: &RunRecord, step: &str) -> Json {
    assert!(matches!(record.outcome, Outcome::Done), "{}", record.to_json());
    let found = record.steps.iter().find(|s| s.name == step).unwrap();
    serde_json::from_str(&found.result.to_json()).unwrap()
}

const ON_PYTHON: &str = "name: p\nsteps:\n  - name: enrich\n    python:\n      runtime: python\n      packages: [requests==2.32.3, python-dateutil==2.9.0.post0]\n      memory: 2GB\n      timeout: 5m\n      code: |\n        import requests\n        result = 1\n";

#[test]
fn a_step_on_this_machines_interpreter_runs_with_what_it_names() {
    let seen = Arc::new(Seen::default());
    let live = Live::new("127.0.0.1:1", false)
        .unwrap()
        .with_scripts(Arc::clone(&seen) as Arc<dyn Scripts>);
    let record = go(ON_PYTHON, &live);
    assert_eq!(result(&record, "enrich"), json!({ "on": "python" }));
    let asked = seen.0.lock().unwrap().pop().unwrap();
    assert_eq!(
        asked.runtime,
        Some(RuntimeRequest {
            runtime: "python",
            packages: vec![
                "requests==2.32.3".to_owned(),
                "python-dateutil==2.9.0.post0".to_owned()
            ],
            memory: 2 * 1024 * 1024 * 1024,
        })
    );
    assert_eq!(asked.time, std::time::Duration::from_secs(300));
    assert_eq!(asked.names["value"], json!({ "name": "ana" }));
    // The built-in engine, as before: no runtime asked for.
    let built_in = go(
        "name: b\nsteps:\n  - name: s\n    javascript: \"return 1\"\n",
        &live,
    );
    assert_eq!(result(&built_in, "s"), json!({ "on": null }));
    assert_eq!(seen.0.lock().unwrap().pop().unwrap().runtime, None);
}

#[test]
fn a_test_run_does_not_run_it_and_gives_its_sample() {
    let seen = Arc::new(Seen::default());
    let dry = DryRun {
        scripts: Some(Arc::clone(&seen) as Arc<dyn Scripts>),
        ..DryRun::default()
    };
    let shown = go(ON_PYTHON, &dry);
    let said = result(&shown, "enrich");
    assert_eq!(said["test"], "not run");
    assert_eq!(said["runtime"], "python");
    let sampled = go(
        "name: n\nsteps:\n  - name: day\n    javascript:\n      runtime: node\n      packages: ['dayjs@1.11.13']\n      sample: { day: '2026-12-05' }\n      code: \"return 1\"\n",
        &dry,
    );
    assert_eq!(result(&sampled, "day"), json!({ "day": "2026-12-05" }));
    assert!(seen.0.lock().unwrap().is_empty(), "nothing ran");
}

#[test]
fn packages_are_exact_versions_and_the_settings_belong_to_a_runtime() {
    for (body, says) in [
        (
            "runtime: python\n      packages: [requests]",
            "steps[0] (s).python.packages: \"requests\": give one exact version",
        ),
        (
            "runtime: python\n      packages: [requests>=2]",
            "give one exact version",
        ),
        ("packages: [requests==2.32.3]", "add runtime: python"),
        ("runtime: node", "built-in"),
        ("runtime: python\n      timeout: 11m", "up to 10m"),
        ("timeout: 2m", "up to 60s"),
        ("runtime: python\n      state: true", "only a built-in script"),
    ] {
        let workflow = format!("name: w\nsteps:\n  - name: s\n    python:\n      code: x\n      {body}\n");
        let refused = Workflow::parse(&workflow)
            .err()
            .unwrap_or_else(|| panic!("read: {workflow}"));
        assert!(refused.contains(says), "{body}: {refused}");
    }
    let definition: Json = json!({ "steps": [{ "name": "s", "python": { "runtime": "python", "packages": ["a==1"], "code": "x" } }] });
    assert_eq!(
        openduct_flow::script_runtime::packages_of(&definition),
        [("python", vec!["a==1".to_owned()])]
    );
}

#[test]
fn every_example_on_the_code_steps_page_is_a_workflow_s_steps() {
    let page = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/studio/code-steps.md"
    ))
    .unwrap();
    let mut blocks = 0;
    for block in page.split("```yaml\n").skip(1) {
        let yaml = block.split("```").next().unwrap();
        let indented: String = yaml.lines().map(|l| format!("  {l}\n")).collect();
        let workflow = format!("name: From the page\nsteps:\n{indented}");
        Workflow::parse(&workflow).unwrap_or_else(|e| panic!("{e}\n{workflow}"));
        blocks += 1;
    }
    assert!(blocks >= 2, "{blocks}");
}
