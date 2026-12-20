// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

use serde_json::json;

use super::*;
use crate::devices::lab::{Lab, lab};

fn read_tools(settings: Json) -> Result<DevicesDef, String> {
    let entry = json!({ "device_connect": settings });
    match read(entry.as_object().unwrap(), "steps[0].agent.tools[0]")?.does {
        ToolKind::Devices(def) => Ok(*def),
        _ => Err("not the device tools".to_owned()),
    }
}

#[test]
fn the_device_tools_are_read_with_their_settings_and_wrong_ones_are_said_with_where() {
    let def = read_tools(json!({
        "credential": "lab-nats", "devices": ["arm-*", "cam-1"], "functions": ["move_to"],
        "limits": { "fields": { "x": { "max": 0.6 } }, "rate": "2/s" }, "timeout": "3s",
    }))
    .unwrap();
    assert_eq!(def.credential, "lab-nats");
    assert_eq!(def.devices, ["arm-*", "cam-1"]);
    assert_eq!(def.functions, ["move_to"]);
    assert!(def.limits.is_some());
    assert_eq!(def.timeout, Duration::from_secs(3));
    let wrong = |s: Json| read_tools(s).unwrap_err();
    let at = "steps[0].agent.tools[0].device_connect";
    assert_eq!(
        wrong(json!({})),
        format!("{at}.credential: the nats credential that reaches the devices")
    );
    assert!(wrong(json!({ "credential": "c", "url": "x" })).starts_with(&format!("{at}.url: not a setting")));
    assert!(wrong(json!({ "credential": "c", "devices": ["a.b"] })).starts_with(&format!("{at}.devices:")));
    assert!(
        wrong(json!({ "credential": "c", "functions": ["move*"] })).starts_with(&format!("{at}.functions:"))
    );
    assert!(
        wrong(json!({ "credential": "c", "limits": { "speed": 1 } }))
            .starts_with(&format!("{at}.limits.speed:"))
    );
    assert!(wrong(json!({ "credential": "c", "timeout": "1h" })).starts_with(&format!("{at}.timeout:")));
    let beside = read(
        json!({ "device_connect": { "credential": "c" }, "name": "x" })
            .as_object()
            .unwrap(),
        "t",
    );
    assert!(beside.unwrap_err().contains("device_connect stands alone"));
}

#[test]
fn the_model_is_told_which_functions_only_read_and_which_it_may_call() {
    let device = json!({
        "device_id": "arm-1",
        "identity": { "device_type": "robot_arm" },
        "status": { "location": "bench-2", "online": true },
        "capabilities": {
            "description": "A six-axis arm",
            "functions": [
                { "name": "get_pose", "labels": { "direction": "read" }, "parameters": { "type": "object" } },
                { "name": "estop_state", "labels": { "direction": "read", "safety": "critical" } },
                { "name": "move_to", "labels": { "direction": "write" } },
                { "name": "home" },
            ],
            "events": [{ "name": "moved" }],
        },
    });
    let shown = summary(&device, &["move_to".to_owned()]);
    assert_eq!(shown["device_type"], "robot_arm");
    assert_eq!(shown["location"], "bench-2");
    assert_eq!(shown["events"], json!(["moved"]));
    let f = |i: usize| {
        (
            shown["functions"][i]["only_reads"].clone(),
            shown["functions"][i]["may_call"].clone(),
        )
    };
    assert_eq!(f(0), (json!(true), json!(true)));
    assert_eq!(
        f(1),
        (json!(false), json!(false)),
        "a safety-critical read is not only reading"
    );
    assert_eq!(f(2), (json!(false), json!(true)), "named under functions");
    assert_eq!(
        f(3),
        (json!(false), json!(false)),
        "no labels: not known to only read"
    );
    assert_eq!(
        no_such_function(&device, "arm-1", "fly"),
        "arm-1 has no function fly (its functions: get_pose, estop_state, move_to, home)"
    );
}

fn def(functions: &[&str], limits: Option<Json>) -> DevicesDef {
    DevicesDef {
        credential: "lab-nats".to_owned(),
        devices: vec!["arm-*".to_owned()],
        functions: functions.iter().map(|f| (*f).to_owned()).collect(),
        limits: limits.map(|l| DeviceLimits::from_json(&l, "limits", &[]).unwrap()),
        timeout: Duration::from_secs(2),
    }
}

async fn call(kit: &DeviceTools<'_>, device: &str, function: &str, params: Json) -> Result<Json, String> {
    kit.call(&json!({ "device": device, "function": function, "params": params }))
        .await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_real_run_calls_what_only_reads_and_what_functions_names_and_nothing_else() {
    let server = lab();
    let effects = Lab {
        reach: Reach::Live {
            private_network: true,
        },
        port: server.port,
    };
    let d = def(&["home"], Some(json!({ "fields": { "x": { "max": 0.5 } } })));
    let kit = DeviceTools::open(&effects, &d).unwrap();
    let listed = kit.list().await.unwrap();
    assert_eq!(
        listed["devices"].as_array().unwrap().len(),
        1,
        "cam-1 is not among its devices"
    );
    assert_eq!(listed["devices"][0]["functions"][2]["may_call"], true);
    let pose = call(&kit, "arm-1", "get_pose", json!({})).await.unwrap();
    assert_eq!(pose["did"], "get_pose");
    let home = call(&kit, "arm-1", "home", json!({ "x": 0.2 })).await.unwrap();
    assert_eq!(home["with"], json!({ "x": 0.2 }));
    let refused = call(&kit, "arm-1", "move_to", json!({})).await.unwrap_err();
    assert_eq!(
        refused,
        "move_to on arm-1 does not only read: this agent may call it only when its device_connect tool lists it \
         under functions"
    );
    let over = call(&kit, "arm-1", "home", json!({ "x": 0.9 }))
        .await
        .unwrap_err();
    assert_eq!(
        over,
        "x is 0.9, above its limit of 0.5 (limits.fields): not called"
    );
    assert!(
        call(&kit, "arm-1", "fly", json!({}))
            .await
            .unwrap_err()
            .starts_with("arm-1 has no function fly")
    );
    assert!(
        call(&kit, "cam-1", "get_pose", json!({}))
            .await
            .unwrap_err()
            .contains("not one of the devices")
    );
    // A device the registry does not describe: only the functions named are called on it.
    assert!(
        call(&kit, "arm-9", "get_pose", json!({}))
            .await
            .unwrap_err()
            .contains("is not described by the registry")
    );
    assert_eq!(
        call(&kit, "arm-9", "home", json!({})).await.unwrap()["did"],
        "home"
    );
    let sent = server
        .published
        .lock()
        .unwrap()
        .iter()
        .filter(|(s, _)| s.ends_with(".cmd"))
        .count();
    assert_eq!(
        sent, 3,
        "get_pose and home on arm-1, home on arm-9: nothing refused reached a device"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_preview_calls_only_what_reads_and_a_test_run_calls_nothing() {
    let server = lab();
    let preview = Lab {
        reach: Reach::Live {
            private_network: true,
        }
        .read_only(),
        port: server.port,
    };
    let d = def(&["home"], None);
    let kit = DeviceTools::open(&preview, &d).unwrap();
    assert_eq!(
        call(&kit, "arm-1", "get_pose", json!({})).await.unwrap()["did"],
        "get_pose"
    );
    let shown = call(&kit, "arm-1", "home", json!({})).await.unwrap();
    assert_eq!(
        shown["not_sent"],
        "a preview calls only the functions that only read"
    );
    let test = Lab {
        reach: Reach::Shown,
        port: server.port,
    };
    let kit = DeviceTools::open(&test, &d).unwrap();
    assert_eq!(
        kit.list().await.unwrap()["not_sent"],
        "a test run reaches no devices"
    );
    assert_eq!(
        call(&kit, "arm-1", "home", json!({})).await.unwrap()["not_sent"],
        "a test run calls no device"
    );
    let sent = server
        .published
        .lock()
        .unwrap()
        .iter()
        .filter(|(s, _)| s.ends_with(".cmd"))
        .count();
    assert_eq!(sent, 1, "only the preview's read reached the arm");
    let private = Lab {
        reach: Reach::Live {
            private_network: false,
        },
        port: server.port,
    };
    let kit = DeviceTools::open(&private, &d).unwrap();
    assert!(kit.list().await.unwrap_err().contains("--allow-private-network"));
    let token = DevicesDef {
        credential: "token".to_owned(),
        ..d.clone()
    };
    let wrong = DeviceTools::open(&private, &token);
    assert!(wrong.err().unwrap().contains("reached with a nats credential"));
}

#[test]
fn an_agent_takes_the_device_tools_and_approve_and_allow_name_them() {
    let yaml = |approve: &str| {
        format!(
            "name: a\nsteps:\n  - name: helper\n    agent:\n      credential: model\n      input: '{{{{ value.text }}}}'\n      \
             tools:\n        - device_connect: {{ credential: lab-nats, functions: [move_to] }}\n      approve: {approve}\n"
        )
    };
    let w = crate::model::Workflow::parse(&yaml("[call_device]")).unwrap();
    let crate::model::Kind::Agent(agent) = &w.steps[0].kind else {
        panic!("not an agent");
    };
    assert_eq!(agent.approve, [CALL]);
    assert!(matches!(agent.tools[0].does, ToolKind::Devices(_)));
    let wrong = crate::model::Workflow::parse(&yaml("[fly]")).unwrap_err();
    assert!(wrong.contains("\"fly\" is not one of its tools"), "{wrong}");
}
