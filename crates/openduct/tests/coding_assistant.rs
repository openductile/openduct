// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Writing workflows as files with an AI coding assistant, end to end: the JSON Schema of a workflow file (every
//! bundled template taken, wrong files refused), `openduct reference` and `openduct app show`, `openduct init` and
//! every command its AGENTS.md names, the building MCP server on standard input and output, and pushes as drafts -
//! saved switched off, a live workflow refused, nothing turned on or deleted.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};
use studio::{OPENDUCT, call, owner, start};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// `openduct <args>` in `dir`: its exit code, standard output and error.
fn run(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> (i32, String, String) {
    let mut command = Command::new(OPENDUCT);
    command
        .args(args)
        .current_dir(dir)
        .env_remove("OPENDUCT_TOKEN")
        .env_remove("OPENDUCT_TOKEN_FILE")
        .env_remove("OPENDUCT_STUDIO")
        .env_remove("OPENDUCT_APPS_DIR");
    for (k, v) in env {
        command.env(k, v);
    }
    let out = command.output().unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn ok(dir: &Path, args: &[&str]) -> String {
    let (code, out, err) = run(dir, args, &[]);
    assert_eq!(code, 0, "openduct {}: {out}{err}", args.join(" "));
    out
}

/// The schema the command prints.
fn schema(dir: &Path) -> Value {
    serde_json::from_str(&ok(dir, &["schema", "workflow"])).unwrap()
}

#[test]
fn the_schema_takes_every_bundled_template_and_refuses_wrong_files() {
    let dir = tempfile::tempdir().unwrap();
    let schema = schema(dir.path());
    assert_eq!(schema["$schema"], "http://json-schema.org/draft-07/schema#");
    assert_eq!(
        schema,
        openduct_flow::file_schema::workflow(),
        "the command prints the engine's own"
    );
    // --out writes the same.
    ok(dir.path(), &["schema", "workflow", "--out", "s.json"]);
    let written: Value = serde_json::from_slice(&std::fs::read(dir.path().join("s.json")).unwrap()).unwrap();
    assert_eq!(written, schema);

    let mut taken = 0;
    for entry in std::fs::read_dir(root().join("templates")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("yaml") {
            continue;
        }
        let file = openduct_flow::yaml_to_json(&std::fs::read_to_string(&path).unwrap()).unwrap();
        if let Err(problems) = openduct_flow::file_schema::check(&schema, &file) {
            panic!("{}: {}", path.display(), problems.join("\n"));
        }
        taken += 1;
    }
    assert!(taken > 100, "{taken}");

    for (file, said) in [
        ("steps: []\n", "name is missing"),
        ("name: A\nformat: 3\n", "format"),
        ("name: A\nzz_setting: 1\n", "zz_setting"),
        ("name: A\ntrigger: { zz_trigger: {} }\n", "zz_trigger"),
        ("name: A\nsteps: [{ name: s, zz_kind: {} }]\n", "zz_kind"),
        (
            "name: A\nsteps: [{ set: { a: \"{{ 1 }}\" }, where: \"{{ true }}\" }]\n",
            "more than one",
        ),
        (
            "name: A\nsteps: [{ slack: { action: send, text: hi } }]\n",
            "credential is missing",
        ),
        (
            "name: A\nsteps: [{ slack: { credential: c, action: zz_act } }]\n",
            "zz_act",
        ),
        (
            "name: A\nsteps: [{ slack: { credential: c, action: send, zz_input: 1, text: hi } }]\n",
            "zz_input",
        ),
        (
            "name: A\nsteps: [{ slack: { credential: c, action: delete, channel: C1 } }]\n",
            "ts is missing",
        ),
        (
            "name: A\nsteps: [{ if: { when: \"{{ true }}\", then: [{ zz_deep: {} }] } }]\n",
            "zz_deep",
        ),
    ] {
        let value = openduct_flow::yaml_to_json(file).unwrap();
        let problems = openduct_flow::file_schema::check(&schema, &value)
            .err()
            .unwrap_or_else(|| panic!("the schema took {file}"))
            .join("\n");
        assert!(problems.contains(said), "{file}: {problems}");
        assert!(
            openduct_flow::Workflow::from_json(&value, None).is_err(),
            "the reader refuses it too: {file}"
        );
    }
}

#[test]
fn the_reference_and_app_show_say_what_a_file_may_hold_as_text_and_json() {
    let dir = tempfile::tempdir().unwrap();
    let here = dir.path();
    let overview = ok(here, &["reference"]);
    for word in [
        "format",
        "{{",
        "trigger",
        "for_each",
        "retry",
        "openduct app show",
    ] {
        assert!(overview.contains(word), "{word}: {overview}");
    }
    let parsed: Value = serde_json::from_str(&ok(here, &["reference", "--json"])).unwrap();
    assert!(parsed["formulas"].as_str().unwrap().contains("{{"));
    let steps: Value = serde_json::from_str(&ok(here, &["reference", "steps", "--json"])).unwrap();
    let kinds: Vec<&str> = steps
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["kind"].as_str().unwrap())
        .collect();
    for kind in openduct_flow::STEP_KINDS {
        assert!(kinds.contains(kind), "{kind}");
    }
    // A kind: its page, the settings the templates give it, and a real example from one.
    let each = ok(here, &["reference", "for_each"]);
    assert!(
        each.contains("docs/studio/flow-control.md")
            && each.contains("items")
            && each.contains("from the template"),
        "{each}"
    );
    let triggers = ok(here, &["reference", "triggers"]);
    assert!(
        triggers.contains("schedule") && triggers.contains("every"),
        "{triggers}"
    );
    let apps: Value = serde_json::from_str(&ok(here, &["reference", "apps", "--json"])).unwrap();
    assert!(apps.as_array().unwrap().iter().any(|a| a["id"] == "slack"));

    // An app, from its definition: actions, inputs, credentials, triggers, a step to start from.
    let shown = ok(here, &["app", "show", "slack"]);
    for word in [
        "send",
        "channel (text",
        "needed",
        "Credential of kind slack",
        "Triggers",
        "A step to start from",
    ] {
        assert!(shown.contains(word), "{word}: {shown}");
    }
    let app: Value = serde_json::from_str(&ok(here, &["app", "show", "slack", "--json"])).unwrap();
    let send = app["actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["name"] == "send")
        .unwrap();
    assert!(
        send["inputs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["name"] == "text" && i["needed"] == true)
    );
    assert_eq!(app["default_action"], "send");
    assert!(app["step"].as_str().unwrap().contains("action: send"));
    assert_eq!(
        ok(here, &["reference", "slack", "--json"]),
        ok(here, &["app", "show", "slack", "--json"])
    );
    let (code, _, err) = run(here, &["app", "show", "zz_no_app"], &[]);
    assert_eq!(code, 1);
    assert!(err.contains("no such app"), "{err}");
}

/// The commands AGENTS.md names, as it writes them.
fn commands_of(agents: &str) -> Vec<String> {
    agents
        .split('`')
        .skip(1)
        .step_by(2)
        .filter(|span| span.starts_with("openduct "))
        .map(str::to_owned)
        .collect()
}

fn words(command: &str) -> Vec<&str> {
    command.split_whitespace().skip(1).collect()
}

#[test]
fn init_makes_a_folder_where_every_command_agents_md_names_runs() {
    let dir = tempfile::tempdir().unwrap();
    let out = ok(dir.path(), &["init", "project"]);
    assert!(out.contains("wrote project/AGENTS.md"), "{out}");
    let here = dir.path().join("project");
    let example = std::fs::read_to_string(here.join("workflows/large-orders.yaml")).unwrap();
    assert!(example.starts_with("# yaml-language-server: $schema=../workflow.schema.json\n"));
    let written: Value =
        serde_json::from_slice(&std::fs::read(here.join("workflow.schema.json")).unwrap()).unwrap();
    assert_eq!(written, schema(dir.path()));

    let agents = std::fs::read_to_string(here.join("AGENTS.md")).unwrap();
    assert!(
        agents.contains("{{") && agents.contains("never start one with `="),
        "{agents}"
    );
    let commands = commands_of(&agents);
    assert!(commands.len() >= 9, "{commands:?}");
    for command in commands.iter().filter(|c| !c.contains(" push ")) {
        let command = command.replace("<app>", "slack");
        let args = words(&command);
        let printed = ok(&here, &args);
        if command.contains(" test ") && !command.contains("--cases") {
            assert!(printed.contains("Order 1001 from Ann comes to 250"), "{printed}");
        }
        if command.contains("--cases") {
            assert!(printed.contains("2 of 2 cases passed"), "{printed}");
        }
        if command.contains(" check ") {
            assert!(
                printed.contains("ready") && !printed.contains("to look at"),
                "{printed}"
            );
        }
    }
    // The push it names is run against a studio: a_draft_push_saves_workflows_switched_off_and_never_a_live_one.
    assert_eq!(commands.iter().filter(|c| c.contains(" push ")).count(), 1);

    // Nothing is overwritten.
    std::fs::write(here.join("AGENTS.md"), "mine").unwrap();
    let (code, _, err) = run(dir.path(), &["init", "project"], &[]);
    assert_eq!(code, 1);
    assert!(err.contains("nothing was written"), "{err}");
    assert_eq!(std::fs::read_to_string(here.join("AGENTS.md")).unwrap(), "mine");
}

/// The building MCP server, started in `dir` with `args` and `env`.
struct Mcp {
    child: std::process::Child,
    lines: BufReader<std::process::ChildStdout>,
    next: u64,
}

impl Mcp {
    fn start(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Self {
        let mut command = Command::new(OPENDUCT);
        command
            .arg("mcp")
            .args(args)
            .current_dir(dir)
            .env_remove("OPENDUCT_TOKEN")
            .env_remove("OPENDUCT_TOKEN_FILE")
            .env_remove("OPENDUCT_STUDIO")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        for (k, v) in env {
            command.env(k, v);
        }
        let mut child = command.spawn().unwrap();
        let lines = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            lines,
            next: 0,
        }
    }

    fn send(&mut self, message: &Value) {
        let stdin = self.child.stdin.as_mut().unwrap();
        writeln!(stdin, "{message}").unwrap();
        stdin.flush().unwrap();
    }

    fn ask(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        self.send(&json!({ "jsonrpc": "2.0", "id": self.next, "method": method, "params": params }));
        let mut line = String::new();
        self.lines.read_line(&mut line).unwrap();
        let answer: Value = serde_json::from_str(&line).unwrap_or_else(|e| panic!("{e}: {line}"));
        assert_eq!(answer["id"], self.next, "{answer}");
        answer
    }

    /// A tool's text, and whether it failed.
    fn tool(&mut self, name: &str, arguments: Value) -> (String, bool) {
        let answer = self.ask("tools/call", json!({ "name": name, "arguments": arguments }));
        let result = &answer["result"];
        (
            result["content"][0]["text"]
                .as_str()
                .unwrap_or_else(|| panic!("{answer}"))
                .to_owned(),
            result["isError"].as_bool().unwrap(),
        )
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn the_building_mcp_server_reads_checks_and_tests_and_pushes_nothing_without_a_studio_and_a_token() {
    let dir = tempfile::tempdir().unwrap();
    ok(dir.path(), &["init", "."]);
    std::fs::write(
        dir.path().join("workflows/broken.yaml"),
        "name: Broken\nsteps: [{ zz_kind: {} }]\n",
    )
    .unwrap();
    let mut mcp = Mcp::start(dir.path(), &[], &[]);
    let hello = mcp.ask(
        "initialize",
        json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } }),
    );
    assert_eq!(hello["result"]["protocolVersion"], "2025-06-18");
    assert!(
        hello["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains("draft")
    );
    mcp.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
    let listed = mcp.ask("tools/list", json!({}));
    let names: Vec<&str> = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "list_apps",
            "show_app",
            "reference",
            "get_schema",
            "check_workflow",
            "test_workflow",
            "push_draft"
        ]
    );

    let (apps, failed) = mcp.tool("list_apps", json!({ "query": "slack" }));
    assert!(!failed && apps.contains("slack - Slack"), "{apps}");
    let (app, failed) = mcp.tool("show_app", json!({ "app": "slack" }));
    assert!(!failed && app.contains("A step to start from"), "{app}");
    let (reference, failed) = mcp.tool("reference", json!({ "topic": "for_each" }));
    assert!(!failed && reference.contains("from the template"), "{reference}");
    let (shared, failed) = mcp.tool("get_schema", json!({}));
    let shared: Value = serde_json::from_str(&shared).unwrap();
    assert!(
        !failed
            && shared["definitions"]["step"]["properties"]
                .get("for_each")
                .is_some()
    );
    assert!(
        shared["definitions"]["step"]["properties"].get("slack").is_none(),
        "an app's on asking"
    );
    let (slack, _) = mcp.tool("get_schema", json!({ "app": "slack" }));
    assert!(slack.contains("\"send\""), "{slack}");
    let (wrote, failed) = mcp.tool("get_schema", json!({ "write_to": "workflow.schema.json" }));
    assert!(!failed && wrote.contains("wrote"), "{wrote}");
    let (refused, failed) = mcp.tool("get_schema", json!({ "write_to": "AGENTS.md" }));
    assert!(failed && refused.contains(".json"), "{refused}");

    let (checked, failed) = mcp.tool("check_workflow", json!({ "file": "workflows/large-orders.yaml" }));
    assert!(!failed && checked.contains("ready"), "{checked}");
    let (checked, failed) = mcp.tool("check_workflow", json!({ "file": "workflows/broken.yaml" }));
    assert!(
        failed && checked.contains("broken.yaml") && checked.contains("in each step"),
        "{checked}"
    );
    let (tested, failed) = mcp.tool("test_workflow", json!({ "file": "workflows/large-orders.yaml" }));
    assert!(
        !failed && tested.contains("Order 1001 from Ann comes to 250"),
        "{tested}"
    );
    let (tested, failed) = mcp.tool(
        "test_workflow",
        json!({ "file": "workflows/large-orders.yaml", "input": { "id": 7, "total": 900, "customer": "Cy" } }),
    );
    assert!(
        !failed && tested.contains("Order 7 from Cy comes to 900"),
        "{tested}"
    );
    let (tested, failed) = mcp.tool(
        "test_workflow",
        json!({ "file": "workflows/large-orders.yaml", "cases": true }),
    );
    assert!(!failed && tested.contains("2 of 2 cases passed"), "{tested}");
    let (outside, failed) = mcp.tool("check_workflow", json!({ "file": "../elsewhere.yaml" }));
    assert!(
        failed && (outside.contains("outside") || outside.contains("cannot open")),
        "{outside}"
    );
    let (outside, failed) = mcp.tool("check_workflow", json!({ "file": "/etc/hosts" }));
    assert!(failed && outside.contains("outside"), "{outside}");

    let (push, failed) = mcp.tool("push_draft", json!({}));
    assert!(failed && push.contains("needs a studio"), "{push}");
    let unknown = mcp.ask("tools/call", json!({ "name": "activate", "arguments": {} }));
    assert_eq!(unknown["error"]["code"], -32602);
    assert_eq!(mcp.ask("zz/method", json!({}))["error"]["code"], -32601);
    // The current protocol: no handshake, its version in each request's _meta.
    let modern = mcp.ask(
        "ping",
        json!({ "_meta": { "io.modelcontextprotocol/protocolVersion": "2026-07-28" } }),
    );
    assert_eq!(modern["result"]["resultType"], "complete");
    drop(mcp);

    // A studio named, and no token: refused.
    let mut mcp = Mcp::start(dir.path(), &["--studio", "http://127.0.0.1:9"], &[]);
    let (push, failed) = mcp.tool("push_draft", json!({ "path": "workflows/large-orders.yaml" }));
    assert!(failed && push.contains("OPENDUCT_TOKEN"), "{push}");
}

fn workflow_named(studio: &str, signed: &[String], name: &str) -> Option<Value> {
    let all = call(studio, signed, "GET", "/api/workflows", None);
    all.body["workflows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["name"] == name)
        .cloned()
}

fn versions(studio: &str, signed: &[String], id: &str) -> usize {
    let v = call(
        studio,
        signed,
        "GET",
        &format!("/api/workflows/{id}/versions"),
        None,
    );
    v.body["versions"].as_array().unwrap().len()
}

#[test]
fn a_draft_push_saves_workflows_switched_off_and_never_a_live_one() {
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path());
    let studio = running.studio.clone();
    let address = format!("http://{studio}");
    let signed = owner(&studio);
    let made = call(
        &studio,
        &signed,
        "POST",
        "/api/tokens",
        Some(&json!({ "name": "Assistant", "role": "editor" }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let token = made.body["token"].as_str().unwrap().to_owned();
    let dir = tempfile::tempdir().unwrap();
    let here = dir.path();
    ok(here, &["init", "."]);
    let with_token = [("OPENDUCT_TOKEN", token.as_str())];

    // AGENTS.md's push, as it is written: the example saved as a draft, switched off.
    let agents = std::fs::read_to_string(here.join("AGENTS.md")).unwrap();
    let push = commands_of(&agents)
        .into_iter()
        .find(|c| c.contains(" push "))
        .unwrap();
    let push = push.replace("<the studio's address>", &address);
    let (code, out, err) = run(here, &words(&push), &with_token);
    assert_eq!(code, 0, "{out}{err}");
    assert!(
        out.contains("+ Large orders (large-orders.yaml): new, v1, off"),
        "{out}"
    );
    let saved = workflow_named(&studio, &signed, "Large orders").unwrap();
    assert_eq!(saved["active"], false);
    let id = saved["id"].as_str().unwrap().to_owned();

    // A change, through the MCP server: a dry run, then a new version - still off.
    let file = here.join("workflows/large-orders.yaml");
    let changed = std::fs::read_to_string(&file).unwrap().replace("> 100", "> 200");
    std::fs::write(&file, changed).unwrap();
    let mut mcp = Mcp::start(here, &["--studio", &address], &with_token);
    let (said, failed) = mcp.tool("push_draft", json!({ "dry_run": true }));
    assert!(
        !failed && said.contains("v1 -> v2, off") && said.contains("a dry run"),
        "{said}"
    );
    assert_eq!(versions(&studio, &signed, &id), 1, "a dry run changes nothing");
    let (said, failed) = mcp.tool("push_draft", json!({ "path": "workflows/large-orders.yaml" }));
    assert!(!failed && said.contains("v1 -> v2, off"), "{said}");
    assert_eq!(versions(&studio, &signed, &id), 2);
    assert_eq!(
        workflow_named(&studio, &signed, "Large orders").unwrap()["active"],
        false
    );

    // A file that asks to be turned on: refused, and with it the whole push - the other file's change is not saved.
    std::fs::write(
        here.join("workflows/on.yaml"),
        "format: 2\nname: Wants on\ntrigger: manual\nsteps: []\non: true\n",
    )
    .unwrap();
    std::fs::write(
        &file,
        std::fs::read_to_string(&file).unwrap().replace("> 200", "> 250"),
    )
    .unwrap();
    let (said, failed) = mcp.tool("push_draft", json!({}));
    assert!(
        failed && said.contains("turns nothing on") && said.contains("nothing was changed"),
        "{said}"
    );
    assert!(workflow_named(&studio, &signed, "Wants on").is_none());
    assert_eq!(versions(&studio, &signed, &id), 2, "nothing saved");
    std::fs::remove_file(here.join("workflows/on.yaml")).unwrap();

    // Live now (a person turned it on): a draft push refuses it and leaves it as it is.
    let on = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    std::fs::write(
        &file,
        std::fs::read_to_string(&file).unwrap().replace("> 250", "> 300"),
    )
    .unwrap();
    let (said, failed) = mcp.tool("push_draft", json!({}));
    assert!(failed && said.contains("it is live"), "{said}");
    let (code, _, err) = run(
        here,
        &["workflow", "push", "workflows", "--draft", "--studio", &address],
        &with_token,
    );
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("it is live"), "{err}");
    assert_eq!(
        versions(&studio, &signed, &id),
        2,
        "no new version of a live workflow"
    );
    assert_eq!(
        workflow_named(&studio, &signed, "Large orders").unwrap()["active"],
        true
    );

    // A draft push neither turns on nor prunes: the command line and the studio refuse both.
    let (code, _, err) = run(
        here,
        &[
            "workflow",
            "push",
            "workflows",
            "--draft",
            "--activate",
            "--studio",
            &address,
        ],
        &with_token,
    );
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("cannot be used with"), "{err}");
    let mut headers = signed.clone();
    headers.retain(|h| !h.starts_with("cookie") && !h.starts_with("x-openduct-csrf"));
    headers.push(format!("authorization: Bearer {token}"));
    for asked in [
        json!({ "draft": true, "activate": true }),
        json!({ "draft": true, "prune": true }),
    ] {
        let mut body = asked.clone();
        body["workflows"] = json!([]);
        let refused = call(
            &studio,
            &headers,
            "POST",
            "/api/cicd/push",
            Some(&body.to_string()),
        );
        assert_eq!(refused.status, 422, "{asked}: {}", refused.body);
    }

    // Without a token: refused before anything is sent.
    let (code, _, err) = run(
        here,
        &["workflow", "push", "workflows", "--draft", "--studio", &address],
        &[],
    );
    assert_ne!(code, 0);
    assert!(err.contains("OPENDUCT_TOKEN"), "{err}");
    assert!(
        workflow_named(&studio, &signed, "Large orders").is_some(),
        "nothing deleted"
    );
}
