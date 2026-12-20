// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use openduct_expr::Value;
use serde_json::{Value as Json, json};

use crate::delivery::{Delivery, Failure};
use crate::devices::Reach;
use crate::devices::lab::{Lab, lab};
use crate::extra_steps::ExtraStep;
use crate::model::{Kind, Workflow};

fn workflow(steps: &str) -> String {
    format!("format: 2\nname: w\ntrigger: manual\nsteps:\n{steps}")
}

fn read(settings: &str) -> Result<super::DeviceStep, String> {
    let w = Workflow::parse(&workflow(&format!(
        "  - name: arm\n    device_connect: {settings}\n"
    )))?;
    match &w.steps[0].kind {
        Kind::Extra(e) => match &**e {
            ExtraStep::Device(step) => Ok((**step).clone()),
            _ => panic!("not a device step"),
        },
        _ => panic!("not a device step"),
    }
}

async fn go(steps: &str, reach: Reach, port: u16, value: Json) -> crate::RunRecord {
    let w = Workflow::parse(&workflow(steps)).unwrap();
    let event = crate::Event {
        value: Value::from_json(&value),
        details: Value::Null,
    };
    crate::run::run(&w, &event, &Lab { reach, port }).await
}

fn result(record: &crate::RunRecord, at: usize) -> Json {
    serde_json::from_str(&record.steps[at].result.to_json()).unwrap()
}

/// How many calls reached a device.
fn calls(server: &openduct_connect::FakeNats) -> usize {
    server
        .published
        .lock()
        .unwrap()
        .iter()
        .filter(|(s, _)| s.ends_with(".cmd"))
        .count()
}

const LIVE: Reach = Reach::Live {
    private_network: true,
};

#[test]
fn the_step_is_read_with_its_settings_and_wrong_ones_are_said_with_where() {
    let step = read(
        "{ credential: lab-nats, device: \"{{ value.arm }}\", function: move_to, params: { x: \"{{ value.x }}\" }, \
         limits: { fields: { x: { max: 0.5 } }, rate: 2/s }, timeout: 3s }",
    )
    .unwrap();
    assert_eq!(step.credential, "lab-nats");
    assert!(step.named, "move_to is written as it is");
    assert!(step.params.is_some() && step.limits.is_some());
    assert_eq!(step.timeout, std::time::Duration::from_secs(3));
    let worked_out = read("{ credential: c, device: arm-1, function: \"{{ value.f }}\" }").unwrap();
    assert!(!worked_out.named, "a function from a formula is not named");
    let wrong = |s: &str| read(s).unwrap_err();
    assert!(
        wrong("{ device: arm-1, function: f }").contains("device_connect.credential: the nats credential")
    );
    assert!(wrong("{ credential: c, function: f }").contains("device_connect.device: the device's id"));
    assert!(wrong("{ credential: c, device: a.b, function: f }").contains("no dots, spaces or wildcards"));
    assert!(wrong("{ credential: c, device: a, function: \"f*\" }").contains("device_connect.function:"));
    assert!(
        wrong("{ credential: c, device: a, function: f, url: x }")
            .contains("device_connect.url: not a setting")
    );
    assert!(wrong("{ credential: c, device: a, function: f, params: [1] }").contains("params: a record"));
    assert!(
        wrong("{ credential: c, device: a, function: f, limits: { speed: 1 } }").contains("limits.speed:")
    );
    assert!(
        wrong("{ credential: c, device: a, function: f, timeout: 1h }").contains("timeout: a time from 1s")
    );
}

#[test]
fn the_documented_example_reads() {
    let page = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/connectors/device_connect.md"),
    )
    .unwrap();
    let section = page.split("## The `device_connect` step").nth(1).unwrap();
    let example = section
        .split("```yaml\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let indented: String = example.lines().map(|l| format!("  {l}\n")).collect();
    let w = Workflow::parse(&workflow(&indented)).unwrap();
    assert_eq!(w.steps.len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_real_run_calls_what_only_reads_and_what_the_step_names_as_written() {
    let server = lab();
    let steps = "  - name: pose\n    device_connect: { credential: lab-nats, device: arm-1, function: get_pose }\n  \
                 - name: move\n    device_connect: { credential: lab-nats, device: \"{{ value.arm }}\", function: move_to, \
                 params: { x: \"{{ value.x }}\" }, limits: { fields: { x: { max: 0.5 } } } }\n";
    let record = go(steps, LIVE, server.port, json!({ "arm": "arm-1", "x": 0.2 })).await;
    assert_eq!(record.outcome, crate::Outcome::Done, "{:?}", record.steps);
    assert_eq!(result(&record, 0)["result"]["did"], "get_pose");
    let moved = result(&record, 1);
    assert_eq!(moved["device"], "arm-1");
    assert_eq!(moved["result"], json!({ "did": "move_to", "with": { "x": 0.2 } }));
    // Over its limit: not called.
    let record = go(steps, LIVE, server.port, json!({ "arm": "arm-1", "x": 0.9 })).await;
    assert_eq!(
        record.steps[1].error.as_deref(),
        Some("x is 0.9, above its limit of 0.5 (limits.fields): not called")
    );
    // A function worked out from a formula: only one that only reads.
    let chosen = "  - name: chosen\n    device_connect: { credential: lab-nats, device: arm-1, function: \"{{ value.f }}\" }\n";
    let record = go(chosen, LIVE, server.port, json!({ "f": "get_pose" })).await;
    assert_eq!(result(&record, 0)["result"]["did"], "get_pose");
    let record = go(chosen, LIVE, server.port, json!({ "f": "move_to" })).await;
    assert!(
        record.steps[0].error.as_deref().unwrap().starts_with(
            "move_to on arm-1 does not only read: a step calls such a function only when it names it"
        ),
        "{:?}",
        record.steps[0].error
    );
    // A device the registry does not describe: only what the step names.
    let unknown = "  - name: unknown\n    device_connect: { credential: lab-nats, device: arm-9, function: \"{{ value.f }}\" }\n";
    let record = go(unknown, LIVE, server.port, json!({ "f": "get_pose" })).await;
    assert!(
        record.steps[0]
            .error
            .as_deref()
            .unwrap()
            .contains("is not described by the registry")
    );
    let named =
        "  - name: named\n    device_connect: { credential: lab-nats, device: arm-9, function: home }\n";
    let record = go(named, LIVE, server.port, json!({})).await;
    assert_eq!(result(&record, 0)["result"]["did"], "home");
    let fly = "  - name: fly\n    device_connect: { credential: lab-nats, device: arm-1, function: fly }\n";
    let record = go(fly, LIVE, server.port, json!({})).await;
    assert!(
        record.steps[0]
            .error
            .as_deref()
            .unwrap()
            .starts_with("arm-1 has no function fly")
    );
    assert_eq!(
        calls(&server),
        5,
        "two poses, a move and a pose chosen by formula on arm-1, home on arm-9: nothing refused reached a device"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_preview_calls_only_what_reads_and_a_test_run_calls_nothing() {
    let server = lab();
    let steps = "  - name: pose\n    device_connect: { credential: lab-nats, device: arm-1, function: get_pose }\n  \
                 - name: move\n    device_connect: { credential: lab-nats, device: arm-1, function: move_to, \
                 params: { x: \"{{ value.x }}\" }, limits: { fields: { x: { max: 0.5 } } } }\n";
    let record = go(steps, LIVE.read_only(), server.port, json!({ "x": 0.2 })).await;
    assert_eq!(result(&record, 0)["result"]["did"], "get_pose");
    let shown = result(&record, 1);
    assert_eq!(
        shown["not_sent"],
        "a preview calls only the functions that only read"
    );
    assert_eq!(shown["params"], json!({ "x": 0.2 }));
    let record = go(steps, Reach::Shown, server.port, json!({ "x": 0.2 })).await;
    for at in 0..2 {
        assert_eq!(result(&record, at)["not_sent"], "a test run calls no device");
    }
    // A test run still checks the limits.
    let record = go(steps, Reach::Shown, server.port, json!({ "x": 0.9 })).await;
    assert!(
        record.steps[1]
            .error
            .as_deref()
            .unwrap()
            .contains("above its limit")
    );
    assert!(result(&record, 0).get("result").is_none(), "no sample, no result");
    // A sample answer stands in for the device's, so the steps after it read a result.
    let sampled = "  - name: pose\n    device_connect: { credential: lab-nats, device: arm-1, function: get_pose, \
                   sample: { x: 0.1 } }\n  - name: far\n    set: { far: \"{{ steps.pose.result.x > 0.05 }}\" }\n";
    let record = go(sampled, Reach::Shown, server.port, json!({})).await;
    assert_eq!(result(&record, 0)["result"], json!({ "x": 0.1 }));
    assert_eq!(result(&record, 1)["far"], true);
    assert_eq!(calls(&server), 1, "only the preview's read reached the arm");
    // Not a nats credential; a server on this machine's network without leave.
    let token =
        "  - name: pose\n    device_connect: { credential: token, device: arm-1, function: get_pose }\n";
    let record = go(token, LIVE, server.port, json!({})).await;
    assert!(
        record.steps[0]
            .error
            .as_deref()
            .unwrap()
            .contains("reached with a nats credential")
    );
    let outside = Reach::Live {
        private_network: false,
    };
    let record = go(steps, outside, server.port, json!({ "x": 0.2 })).await;
    assert!(
        record.steps[0]
            .error
            .as_deref()
            .unwrap()
            .contains("--allow-private-network")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_that_may_have_been_carried_out_is_not_sent_again_unless_it_only_reads() {
    let server = lab();
    let retry = "retry: { attempts: 3, wait: 10ms }";
    let step = |function: &str| {
        format!(
            "  - name: slow\n    {retry}\n    device_connect: {{ credential: lab-nats, device: arm-slow, function: {function}, timeout: 1s }}\n"
        )
    };
    let record = go(&step("move_to"), LIVE, server.port, json!({})).await;
    let slow = &record.steps[0];
    assert_eq!(
        slow.attempts, 1,
        "a move with no answer is never sent again: {:?}",
        slow.error
    );
    assert!(
        slow.error
            .as_deref()
            .unwrap()
            .contains("may have arrived, so it was not sent again")
    );
    assert_eq!(
        slow.failure,
        Some(Failure {
            delivery: Delivery::MayHaveArrived(None),
            may_send_twice: true
        })
    );
    let record = go(&step("get_pose"), LIVE, server.port, json!({})).await;
    assert_eq!(record.steps[0].attempts, 3, "a read is asked again");
    // No device listening: nothing was sent, so it is tried again.
    let gone = format!(
        "  - name: gone\n    {retry}\n    device_connect: {{ credential: lab-nats, device: arm-gone, function: home }}\n"
    );
    let record = go(&gone, LIVE, server.port, json!({})).await;
    assert_eq!(record.steps[0].attempts, 3, "{:?}", record.steps[0].error);
    assert!(
        record.steps[0]
            .error
            .as_deref()
            .unwrap()
            .contains("no device arm-gone is listening")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_builder_is_given_the_registrys_devices_described() {
    let server = lab();
    let effects = Lab {
        reach: LIVE,
        port: server.port,
    };
    let devices = crate::devices::registry(&effects, "lab-nats").await.unwrap();
    assert_eq!(devices.len(), 2);
    assert_eq!(devices[0]["device_id"], "arm-1");
    assert_eq!(devices[0]["functions"][0]["name"], "get_pose");
    assert_eq!(devices[0]["functions"][0]["only_reads"], true);
    assert_eq!(devices[0]["functions"][1]["only_reads"], false);
    let wrong = crate::devices::registry(&effects, "token").await.unwrap_err();
    assert!(wrong.contains("reached with a nats credential"), "{wrong}");
    let test = Lab {
        reach: Reach::Shown,
        port: server.port,
    };
    assert!(
        crate::devices::registry(&test, "lab-nats")
            .await
            .unwrap()
            .is_empty()
    );
}
