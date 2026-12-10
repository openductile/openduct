// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An agent's think tool and an MCP server's tools, against a stand-in model and a stand-in MCP server that answer
//! from a script. No real model or server is asked; every value is made up.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::{BTreeMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;

use openduct_expr::Value;
use openduct_flow::{Credential, Effects, Event, HttpRequest, Outcome, RunRecord, Workflow, run};
use serde_json::{Value as Json, json};

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

/// A model at model.example.com answering in turn; an MCP server at tools.example.com with three tools.
#[derive(Default)]
struct World {
    answers: Mutex<VecDeque<Json>>,
    /// What the model was sent, each time.
    asked: Mutex<Vec<Json>>,
    /// The MCP methods asked for, and each call's name and arguments.
    mcp: Mutex<Vec<(String, Json)>>,
}

fn tools_listed() -> Json {
    let schema =
        json!({ "type": "object", "properties": { "path": { "type": "string" } }, "required": ["path"] });
    json!({ "tools": [
        { "name": "files.read", "description": "Reads a file by its path.", "inputSchema": schema, "annotations": { "readOnlyHint": true } },
        { "name": "search", "description": "Finds files by words.", "inputSchema": { "type": "object", "properties": { "q": { "type": "string" } } } },
        { "name": "delete_all", "description": "Deletes every file.", "inputSchema": { "type": "object", "properties": {} } },
    ] })
}

impl World {
    fn new(answers: Vec<Json>) -> Self {
        Self {
            answers: Mutex::new(answers.into()),
            ..Self::default()
        }
    }
}

impl Effects for World {
    fn http<'a>(&'a self, r: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            let body: Json = r
                .body
                .as_ref()
                .and_then(|(_, b)| serde_json::from_slice(b).ok())
                .unwrap_or(Json::Null);
            if r.url.starts_with("https://tools.example.com/") {
                let method = body["method"].as_str().unwrap_or_default().to_owned();
                self.mcp
                    .lock()
                    .unwrap()
                    .push((method.clone(), body["params"].clone()));
                let result = match method.as_str() {
                    "tools/list" => tools_listed(),
                    "tools/call" => json!({
                        "content": [{ "type": "text", "text": format!("the file {} says hello", body["params"]["arguments"]["path"].as_str().unwrap_or("?")) }],
                    }),
                    _ => json!({}),
                };
                let reply = json!({ "jsonrpc": "2.0", "id": body["id"], "result": result });
                return Ok(Value::from_json(&json!({
                    "status": 200, "headers": { "content-type": "application/json" }, "body": reply,
                })));
            }
            self.asked.lock().unwrap().push(body);
            let next = self
                .answers
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| says("(no more)"));
            Ok(Value::from_json(
                &json!({ "status": 200, "headers": {}, "body": next }),
            ))
        })
    }

    fn write<'a>(&'a self, topic: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async move { Ok(Value::from_json(&json!({ "topic": topic }))) })
    }

    fn credential(&self, name: &str) -> Result<Credential, String> {
        let (kind, fields): (&str, &[(&str, &str)]) = match name {
            "model" => (
                "ai",
                &[
                    ("base_url", "https://model.example.com/v1"),
                    ("model", "small-1"),
                    ("api_key", "sk-made-up"),
                ],
            ),
            "tools-token" => ("bearer", &[("token", "made-up-token")]),
            other => return Err(format!("no credential {other}")),
        };
        Ok(Credential {
            kind: kind.to_owned(),
            fields: fields
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect::<BTreeMap<_, _>>(),
        })
    }

    fn file<'a>(&'a self, path: &'a str) -> Pending<'a> {
        Box::pin(async move { Err(format!("no file {path}")) })
    }
}

fn says(text: &str) -> Json {
    json!({
        "model": "small-1",
        "choices": [{ "finish_reason": "stop", "message": { "role": "assistant", "content": text } }],
        "usage": { "prompt_tokens": 30, "completion_tokens": 5 },
    })
}

fn calls(list: &[(&str, &str, Json)]) -> Json {
    let tool_calls: Vec<Json> = list
        .iter()
        .map(|(id, name, args)| {
            json!({ "id": id, "type": "function", "function": { "name": name, "arguments": args.to_string() } })
        })
        .collect();
    json!({
        "model": "small-1",
        "choices": [{ "finish_reason": "tool_calls", "message": { "role": "assistant", "content": null, "tool_calls": tool_calls } }],
        "usage": { "prompt_tokens": 30, "completion_tokens": 5 },
    })
}

fn go(yaml: &str, effects: &dyn Effects) -> RunRecord {
    let workflow = Workflow::parse(yaml).unwrap();
    let event = Event {
        value: Value::from_json(&json!({ "text": "What does notes.txt say?" })),
        details: Value::from_json(&json!({ "trigger": "test" })),
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(run(&workflow, &event, effects))
}

fn result(record: &RunRecord, step: &str) -> Json {
    let found = record.steps.iter().find(|s| s.name == step).unwrap();
    serde_json::from_str(&found.result.to_json()).unwrap()
}

fn agent(tools: &str) -> String {
    format!(
        "name: Files helper\nsteps:\n  - name: helper\n    agent:\n      credential: model\n      instructions: Answer from the files.\n      input: '{{{{ value.text }}}}'\n      tools:\n{tools}"
    )
}

const KITS: &str = "        - think\n        - mcp_server: { url: https://tools.example.com/mcp, credential: tools-token, exclude: [delete_all] }\n";

#[test]
fn an_agent_thinks_in_its_transcript_and_calls_an_mcp_server_s_tools_by_names_a_model_takes() {
    let world = World::new(vec![
        calls(&[
            (
                "c1",
                "notepad",
                json!({ "note": "The file is notes.txt: read it, then answer." }),
            ),
            ("c2", "files_read", json!({ "path": "notes.txt" })),
        ]),
        says("notes.txt says hello."),
    ]);
    let record = go(&agent(KITS), &world);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let r = result(&record, "helper");
    assert_eq!(r["text"], "notes.txt says hello.");
    // The model was offered the think tool and the server's tools but the one left out, by names it takes.
    let offered: Vec<String> = world.asked.lock().unwrap()[0]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["function"]["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(offered, ["notepad", "files_read", "search"]);
    // The note is kept in the record, and the model was told it was noted.
    assert_eq!(r["calls"][0]["tool"], "notepad");
    assert_eq!(
        r["calls"][0]["arguments"]["note"],
        "The file is notes.txt: read it, then answer."
    );
    assert_eq!(r["calls"][0]["result"], json!({ "noted": true }));
    // The server's tool was called by its own name, signed in, on one session.
    let mcp = world.mcp.lock().unwrap().clone();
    let methods: Vec<&str> = mcp.iter().map(|(m, _)| m.as_str()).collect();
    assert_eq!(methods, ["tools/list", "tools/call"]);
    assert_eq!(mcp[1].1["name"], "files.read");
    assert_eq!(mcp[1].1["arguments"], json!({ "path": "notes.txt" }));
    assert_eq!(
        r["calls"][1]["result"], "the file notes.txt says hello",
        "the tool's answer: its text"
    );
}

#[test]
fn a_server_s_tools_are_named_with_care_and_counted() {
    // A tool the server does not offer, named in include, stops the step before the model is asked.
    let world = World::new(Vec::new());
    let tools =
        "        - mcp_server: { url: https://tools.example.com/mcp, include: [files.read, rename] }\n";
    let record = go(&agent(tools), &world);
    let Outcome::Failed { error, .. } = &record.outcome else {
        panic!("{:?}", record.outcome)
    };
    assert!(error.contains("offers no tool \"rename\""), "{error}");
    assert!(world.asked.lock().unwrap().is_empty());

    // A step's tool and a server's of one name.
    let world = World::new(Vec::new());
    let tools = "        - name: search\n          description: Searches the web.\n          http: { url: 'https://search.example.com/?q={{ args.q }}' }\n          parameters: { type: object, properties: { q: { type: string } } }\n        - mcp_server: { url: https://tools.example.com/mcp, include: [search] }\n";
    let record = go(&agent(tools), &world);
    let Outcome::Failed { error, .. } = &record.outcome else {
        panic!("{:?}", record.outcome)
    };
    assert!(
        error.contains("two of the agent's tools are named \"search\""),
        "{error}"
    );

    // allow may name a server's tool, known when the run starts.
    let yaml = agent(KITS).replace("      tools:\n", "      allow: [files_read]\n      tools:\n");
    assert!(Workflow::parse(&yaml).is_ok());
    let wrong =
        agent("        - think\n").replace("      tools:\n", "      allow: [files_read]\n      tools:\n");
    assert!(
        Workflow::parse(&wrong)
            .unwrap_err()
            .contains("is not one of its tools")
    );
    // Only the tools allowed are offered.
    let world = World::new(vec![says("Done.")]);
    assert_eq!(go(&yaml, &world).outcome, Outcome::Done);
    let offered = world.asked.lock().unwrap()[0]["tools"].clone();
    assert_eq!(offered.as_array().unwrap().len(), 1, "{offered}");
    // The think tool is allowed by the word it is written with, or by the name the model is offered.
    for allowed in ["think", "notepad"] {
        let yaml = agent(KITS).replace(
            "      tools:\n",
            &format!("      allow: [{allowed}]\n      tools:\n"),
        );
        let world = World::new(vec![says("Done.")]);
        assert_eq!(go(&yaml, &world).outcome, Outcome::Done, "{allowed}");
        let offered = world.asked.lock().unwrap()[0]["tools"].clone();
        assert_eq!(offered[0]["function"]["name"], "notepad", "{allowed}: {offered}");
        assert_eq!(offered.as_array().unwrap().len(), 1, "{allowed}: {offered}");
    }
}
