// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

use super::*;

/// A run of `agents`' calls as its history keeps it whole, each agent's calls given.
fn run_of(agents: &[(&str, Json)], event: Json) -> Json {
    let steps: Vec<Json> = agents
        .iter()
        .map(|(name, calls)| json!({ "name": name, "kind": "agent", "result": { "calls": calls }, "error": null }))
        .collect();
    json!({ "run": "r-9", "status": "done", "steps": steps, "event": event })
}

fn call(turn: u64, tool: &str, arguments: Json) -> Json {
    json!({ "turn": turn, "tool": tool, "arguments": arguments, "result": { "ok": true }, "ms": 3 })
}

fn with_tools(tools: Json, more: Json) -> Json {
    let mut agent = json!({ "credential": "model", "instructions": "Help.", "input": "{{ value.text }}", "tools": tools });
    if let (Some(a), Json::Object(more)) = (agent.as_object_mut(), more) {
        a.extend(more);
    }
    json!({ "name": "Desk", "steps": [{ "name": "desk", "agent": agent }] })
}

fn made(definition: &Json, kept: &Json, step: Option<&str>) -> Result<Draft, String> {
    let workflow = Workflow::from_json(definition, None).unwrap();
    draft(&workflow, definition, kept, step)
}

fn http_tool(name: &str, url: &str) -> Json {
    json!({ "name": name, "description": "Calls the shop.", "http": { "url": url } })
}

#[test]
fn a_call_a_person_approved_first_is_asked_of_a_person_again_and_goes_on_only_when_approved() {
    let definition = with_tools(
        json!([http_tool(
            "refund",
            "https://shop.example.com/refund/{{ args.order }}"
        )]),
        json!({ "approve": { "tools": ["refund"], "approvers": ["lead@example.com"], "timeout": "2d" } }),
    );
    let kept = run_of(
        &[(
            "desk",
            json!([
                {
                    "turn": 1, "tool": "refund", "arguments": { "order": "A-1" }, "result": { "ok": true },
                    "approval": { "approved": true, "by": "lead@example.com" },
                },
                {
                    "turn": 2, "tool": "refund", "arguments": { "order": "A-2" },
                    "result": { "error": "not approved" }, "error": "not approved",
                    "approval": { "approved": false },
                },
            ]),
        )],
        json!({ "text": "Refund A-1", "order": "A-1" }),
    );
    let d = made(&definition, &kept, None).unwrap();
    let steps = d.definition["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 3, "{steps:?}");
    assert_eq!(steps[0]["name"], "approve_refund");
    assert_eq!(steps[0]["approval"]["approvers"], json!(["lead@example.com"]));
    assert_eq!(steps[0]["approval"]["timeout"], "2d");
    assert_eq!(
        steps[1],
        json!({ "name": "approved_refund", "where": "steps.approve_refund.approved" })
    );
    assert_eq!(
        steps[2]["http"]["url"],
        "https://shop.example.com/refund/{{ value.order }}"
    );
    assert_eq!(d.left_out, ["refund, turn 2: a person did not approve it"]);
}

#[test]
fn a_command_is_asked_of_a_person_as_it_is_when_an_agent_runs_it() {
    let definition = with_tools(
        json!([
            { "name": "list", "description": "Lists a folder.", "command": { "program": "ls", "args": ["-l", "{{ args.folder }}"] } },
            { "name": "disk", "description": "Says how full the disks are.", "command": { "program": "df" } },
        ]),
        json!({}),
    );
    let kept = run_of(
        &[(
            "desk",
            json!([
                call(1, "list", json!({ "folder": "out" })),
                call(2, "disk", json!({ "arguments": ["-Pk", "/"] }))
            ]),
        )],
        json!({ "text": "x" }),
    );
    let d = made(&definition, &kept, None).unwrap();
    let steps = d.definition["steps"].as_array().unwrap();
    let names: Vec<&str> = steps.iter().map(|s| s["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        [
            "approve_list",
            "approved_list",
            "list",
            "approve_disk",
            "approved_disk",
            "disk"
        ]
    );
    assert_eq!(steps[2]["command"]["args"], json!(["-l", "out"]));
    // The arguments the model gave as a list, when the step does not say them: one expression.
    assert_eq!(steps[5]["command"]["args"], r#"["-Pk", "/"]"#);
}

#[test]
fn a_call_to_an_mcp_server_s_tool_becomes_an_mcp_step_and_a_note_to_itself_is_left_out() {
    let definition = with_tools(
        json!(["think", { "mcp_server": { "url": "https://tools.example.com/mcp", "credential": "tools", "include": ["find"] } }]),
        json!({}),
    );
    let kept = run_of(
        &[(
            "desk",
            json!([
                call(1, "notepad", json!({ "note": "First find it." })),
                call(
                    1,
                    "find",
                    json!({ "query": "A-1", "limit": 3, "where": { "shop": "north" } })
                ),
            ]),
        )],
        json!({ "text": "Find A-1", "order": "A-1", "place": { "shop": "north" } }),
    );
    let d = made(&definition, &kept, None).unwrap();
    assert_eq!(
        d.definition["steps"],
        json!([{
            "name": "find",
            "mcp": {
                "url": "https://tools.example.com/mcp",
                "credential": "tools",
                "tool": "find",
                "arguments": { "query": "{{ value.order }}", "limit": 3, "where": "{{ value.place }}" },
            },
        }])
    );
    assert_eq!(d.left_out.len(), 1);
    assert_eq!(d.from_trigger.len(), 2, "{:?}", d.from_trigger);
}

#[test]
fn a_call_to_a_device_becomes_a_device_step_held_to_the_agents_limits_and_a_change_is_asked_first() {
    let tools = json!([{ "device_connect": {
        "credential": "lab-nats", "devices": ["arm-*"], "functions": ["move_to"],
        "limits": { "fields": { "x": { "max": 0.5 } } }, "timeout": "5s",
    } }]);
    let kept = run_of(
        &[(
            "desk",
            json!([
                call(1, "list_devices", json!({})),
                call(
                    2,
                    "call_device",
                    json!({ "device": "arm-1", "function": "get_pose" })
                ),
                call(
                    3,
                    "call_device",
                    json!({ "device": "arm-1", "function": "move_to", "params": { "x": 0.2, "y": 0.1 } })
                ),
            ]),
        )],
        json!({ "text": "Move arm-1 to 0.2", "x": 0.2, "arm": "arm-1" }),
    );
    let d = made(&with_tools(tools.clone(), json!({})), &kept, None).unwrap();
    let steps = d.definition["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 4, "{steps:?}");
    assert_eq!(
        steps[0],
        json!({ "name": "get_pose", "device_connect": {
            "credential": "lab-nats", "device": "arm-1", "function": "get_pose",
            "limits": { "fields": { "x": { "max": 0.5 } } }, "timeout": "5s",
        } })
    );
    // move_to was called because the tools name it: a person approves it first.
    assert_eq!(steps[1]["approval"]["title"], "Call move_to on arm-1?");
    assert_eq!(
        steps[2],
        json!({ "name": "approved_move_to", "where": "steps.approve_move_to.approved" })
    );
    // The trigger's value becomes a formula; the device stays as the agent called it.
    assert_eq!(steps[3]["device_connect"]["device"], "arm-1");
    assert_eq!(
        steps[3]["device_connect"]["params"],
        json!({ "x": "{{ value.x }}", "y": 0.1 })
    );
    assert_eq!(
        d.left_out,
        ["list_devices, turn 1: a look at the devices, which changes nothing"]
    );
    Workflow::from_json(&d.definition, None).unwrap();
    // With every call approved by a person, the read is asked too.
    let asked = with_tools(tools, json!({ "approve": ["call_device"] }));
    let d = made(&asked, &kept, None).unwrap();
    let steps = d.definition["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 6, "{steps:?}");
    assert_eq!(steps[0]["name"], "approve_get_pose");
    // A call that names no device a step can call: no draft.
    let odd = run_of(
        &[(
            "desk",
            json!([call(
                1,
                "call_device",
                json!({ "device": "a.b", "function": "x" })
            )]),
        )],
        json!({}),
    );
    let tools = json!([{ "device_connect": { "credential": "lab-nats" } }]);
    let wrong = made(&with_tools(tools, json!({})), &odd, None).unwrap_err();
    assert!(
        wrong.contains("names no device or function a step can call"),
        "{wrong}"
    );
}

#[test]
fn a_tool_that_reads_its_arguments_where_one_value_cannot_be_put_makes_no_draft() {
    let kept = run_of(
        &[("desk", json!([call(1, "t", json!({ "a": 2, "b": 3 }))]))],
        json!({ "text": "x" }),
    );
    for (tool, says) in [
        (
            json!({ "javascript": "return args.a + args.b" }),
            "uses the tool's arguments",
        ),
        (
            json!({ "http": { "url": "https://x.example.com/{{ args.a + 1 }}" } }),
            "uses the tool's arguments",
        ),
        (
            json!({ "http": { "url": "https://x.example.com/{{ steps.before.id }}" } }),
            "reads another step",
        ),
        (
            json!({ "http": { "url": "https://x.example.com/", "json": { "all": "args: {{ args }}" } } }),
            "a record",
        ),
    ] {
        let mut entry = json!({ "name": "t", "description": "A tool." });
        entry
            .as_object_mut()
            .unwrap()
            .extend(tool.as_object().unwrap().clone());
        let e = made(&with_tools(json!([entry]), json!({})), &kept, None).unwrap_err();
        assert!(e.contains(says), "{tool}: {e}");
        assert!(e.contains("by hand"), "{e}");
    }
    // A script that reads none of them is the step it was.
    let script = with_tools(
        json!([{ "name": "t", "description": "A tool.", "javascript": "return 1" }]),
        json!({}),
    );
    assert_eq!(
        made(&script, &kept, None).unwrap().definition["steps"][0]["javascript"],
        "return 1"
    );
}

#[test]
fn what_the_record_cut_short_or_a_value_holding_braces_makes_no_draft() {
    let definition = with_tools(
        json!([http_tool("t", "https://x.example.com/{{ args.q }}")]),
        json!({}),
    );
    let cut = run_of(
        &[("desk", json!([call(1, "t", json!("{\"q\": \"a long tex…"))]))],
        json!({}),
    );
    let e = made(&definition, &cut, None).unwrap_err();
    assert!(e.contains("longer than a run's record keeps"), "{e}");
    let braces = run_of(
        &[("desk", json!([call(1, "t", json!({ "q": "{{ value.x }}" }))]))],
        json!({}),
    );
    let e = made(&definition, &braces, None).unwrap_err();
    assert!(e.contains("holds {{"), "{e}");
}

#[test]
fn with_more_than_one_agent_the_one_to_make_it_from_is_said() {
    let mut definition = with_tools(
        json!([http_tool("t", "https://x.example.com/{{ args.q }}")]),
        json!({}),
    );
    let second = definition["steps"][0].clone();
    let mut second = second;
    second["name"] = json!("other");
    definition["steps"].as_array_mut().unwrap().push(second);
    let kept = run_of(
        &[
            ("desk", json!([call(1, "t", json!({ "q": "one" }))])),
            ("other", json!([call(1, "t", json!({ "q": "two" }))])),
        ],
        json!({}),
    );
    let e = made(&definition, &kept, None).unwrap_err();
    assert!(
        e.contains("more than one agent called tools in this run (desk, other)"),
        "{e}"
    );
    let d = made(&definition, &kept, Some("other")).unwrap();
    assert_eq!(
        d.definition["steps"][0]["http"]["url"],
        "https://x.example.com/two"
    );
    let e = made(&definition, &kept, Some("nope")).unwrap_err();
    assert!(e.contains("is not an agent step of this workflow"), "{e}");
}

#[test]
fn a_file_of_formulas_keeps_its_format_and_a_draft_takes_none_of_the_settings_of_its_own_steps() {
    let mut definition = with_tools(
        json!([http_tool("t", "https://x.example.com/{{ args.q }}")]),
        json!({}),
    );
    let fields = definition.as_object_mut().unwrap();
    fields.insert("format".to_owned(), json!(2));
    fields.insert("hide_values".to_owned(), json!(true));
    fields.insert("budget".to_owned(), json!({ "per_run": 1 }));
    fields.insert("time_saved".to_owned(), json!("5m"));
    let kept = run_of(
        &[("desk", json!([call(1, "t", json!({ "q": "A-1" }))]))],
        json!({ "id": "A-1" }),
    );
    let d = made(&definition, &kept, None).unwrap();
    assert_eq!(d.definition["format"], 2);
    assert_eq!(
        d.definition["hide_values"], true,
        "it hides its runs' values as the workflow did"
    );
    assert!(d.definition.get("budget").is_none() && d.definition.get("time_saved").is_none());
    assert_eq!(
        d.definition["steps"][0]["http"]["url"],
        "https://x.example.com/{{ value.id }}"
    );
}
