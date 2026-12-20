// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

#![allow(clippy::unwrap_used, clippy::panic)]

use crate::{Trigger, Workflow};

fn read(settings: &str) -> Result<super::DeviceEvents, String> {
    let w = Workflow::parse(&format!(
        "name: w\ntrigger:\n  device_connect: {settings}\nsteps:\n  - set: {{ a: \"1\" }}\n"
    ))?;
    match &w.triggers[0].trigger {
        Trigger::Devices(events) => Ok((**events).clone()),
        other => panic!("not a device_connect trigger: {other:?}"),
    }
}

#[test]
fn the_trigger_is_read_with_its_settings_and_wrong_ones_are_said() {
    let t = read("{ credential: lab-nats, devices: [incubator-*, freezer-1], events: [temperature_alarm] }")
        .unwrap();
    assert_eq!(t.credential, "lab-nats");
    assert_eq!(t.devices, ["incubator-*", "freezer-1"]);
    assert_eq!(t.events, ["temperature_alarm"]);
    assert_eq!(Trigger::Devices(Box::new(t)).kind(), "device_connect");
    let every = read("{ credential: lab-nats }").unwrap();
    assert!(every.devices.is_empty() && every.events.is_empty());
    let wrong = |s: &str| read(s).unwrap_err();
    assert!(wrong("{ devices: [a] }").contains("device_connect.credential: the nats credential"));
    assert!(wrong("{ credential: c, devices: [a.b] }").contains("device_connect.devices:"));
    assert!(wrong("{ credential: c, events: [\"alarm*\"] }").contains("device_connect.events:"));
    assert!(wrong("{ credential: c, devices: a }").contains("a list of at most"));
    assert!(wrong("{ credential: c, every: 5m }").contains("device_connect.every: not a setting"));
}

#[test]
fn the_documented_example_reads() {
    let page = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/connectors/device_connect.md"),
    )
    .unwrap();
    let section = page.split("## The `device_connect` trigger").nth(1).unwrap();
    let example = section
        .split("```yaml\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let w = Workflow::parse(&format!("format: 2\nname: w\n{example}")).unwrap();
    assert!(matches!(w.triggers[0].trigger, Trigger::Devices(_)));
}
