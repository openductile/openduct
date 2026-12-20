// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The `device_connect` trigger: a run for each event that devices on Device Connect send - an alarm, a reading out
//! of range, a run finished.
//!
//! ```yaml
//! trigger:
//!   device_connect:
//!     credential: lab-nats            # a nats credential: the server, the tenant, how to sign in
//!     devices: [incubator-*]          # by id, or the start of their ids; none: every device
//!     events: [temperature_alarm]     # by name; none: every event of the devices' own
//! ```
//!
//! Each event starts a run: its value is what the event carries (`value.celsius`), and `trigger.device` and
//! `trigger.event` say which device sent which event. Every node of a cluster listens, together as one NATS queue
//! group: the server gives each event to one of them, which writes it to the workflow's own topic, where it runs as
//! any other event, recorded in its history. A node that stops queues what the server had sent it, and the others
//! take what comes after. NATS keeps nothing for a listener that is not there: an event sent while no node listens -
//! the whole studio restarting, the connection being made again after a failure - is not seen.

use std::sync::Arc;
use std::time::Duration;

use openduct_broker::client::Shared;
use serde_json::{Map, Value as Json, json};
use tokio::sync::watch as signal;

use openduct_connect::device_connect::Heard;

use super::fits;
use crate::run::Effects;
use crate::runner::{iso, named_json, prepare, queue};

const SETTINGS: &[&str] = &["credential", "devices", "events"];
/// The most devices or events a trigger names.
const MAX_NAMES: usize = 200;
/// How long connecting may take.
const TIME: Duration = Duration::from_secs(10);
/// The longest wait before connecting again after a failure.
const MOST_BACKOFF: Duration = Duration::from_secs(60);
/// The largest event that starts a run, in bytes as JSON: a larger one is passed by, and said.
const LARGEST_EVENT: usize = 1024 * 1024;

/// A `device_connect` trigger, as read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceEvents {
    /// The workspace's `nats` credential: the NATS server, the tenant, and how to sign in.
    pub credential: String,
    /// The devices listened to, by id or the start of their ids (`incubator-*`); none: every device.
    pub devices: Vec<String>,
    /// The events listened to, by name; none: every event of the devices' own.
    pub events: Vec<String>,
}

/// `device_connect:` as a trigger.
pub(crate) fn read(s: &Map<String, Json>) -> Result<crate::Trigger, String> {
    if let Some(k) = s.keys().find(|k| !SETTINGS.contains(&k.as_str())) {
        return Err(format!(
            "device_connect.{k}: not a setting of the trigger ({})",
            SETTINGS.join(", ")
        ));
    }
    let credential = s
        .get("credential")
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .ok_or("device_connect.credential: the nats credential that reaches the devices")?;
    let names = |key: &str, what: &str| -> Result<Vec<String>, String> {
        match s.get(key) {
            None | Some(Json::Null) => Ok(Vec::new()),
            Some(Json::Array(list)) if list.len() <= MAX_NAMES => list
                .iter()
                .map(|n| {
                    n.as_str()
                        .map(str::trim)
                        .filter(|n| {
                            fits(n.strip_suffix('*').unwrap_or(n)) && (key == "devices" || !n.ends_with('*'))
                        })
                        .map(str::to_owned)
                        .ok_or_else(|| format!("device_connect.{key}: {what}"))
                })
                .collect(),
            Some(_) => Err(format!(
                "device_connect.{key}: a list of at most {MAX_NAMES}: {what}"
            )),
        }
    };
    Ok(crate::Trigger::Devices(Box::new(DeviceEvents {
        credential: credential.to_owned(),
        devices: names(
            "devices",
            "devices' ids, or the start of their ids then * (incubator-*)",
        )?,
        events: names("events", "the names of the events (temperature_alarm)")?,
    })))
}

/// Listens to the events `watch` names for workflow `id` - for its trigger called `name`, in a workflow with several -
/// until `stop` says so, writing each to the workflow's topic.
pub async fn listen(
    id: String,
    name: Option<String>,
    watch: DeviceEvents,
    shared: Arc<Shared>,
    effects: Arc<dyn Effects>,
    mut stop: signal::Receiver<bool>,
) {
    let mut backoff = Duration::from_secs(1);
    let mut said: Option<String> = None;
    loop {
        if *stop.borrow() {
            break;
        }
        let whose = (id.as_str(), name.as_deref());
        match hear(whose, &watch, &shared, effects.as_ref(), &mut stop).await {
            Ok(()) => break,
            Err(e) => {
                if said.as_deref() != Some(e.as_str()) {
                    tracing::warn!(
                        workflow = id,
                        error = e,
                        "devices' events could not be listened to: trying again"
                    );
                    said = Some(e);
                }
                tokio::select! {
                    () = tokio::time::sleep(backoff) => {}
                    _ = stop.changed() => break,
                }
                backoff = (backoff * 2).min(MOST_BACKOFF);
            }
        }
    }
}

/// Listens until `stop` says so (`Ok`), or the connection fails.
async fn hear(
    (id, name): (&str, Option<&str>),
    watch: &DeviceEvents,
    shared: &Shared,
    effects: &dyn Effects,
    stop: &mut signal::Receiver<bool>,
) -> Result<(), String> {
    let credential = effects.credential(&watch.credential)?;
    if credential.kind != "nats" {
        return Err(format!(
            "{} is a {} credential: a device_connect trigger takes a nats one",
            watch.credential, credential.kind
        ));
    }
    let devices = effects
        .devices()
        .connect(&credential, TIME)
        .await?
        .ok_or("this node reaches no devices")?;
    let group = match name {
        Some(name) => format!("openduct-{id}-{name}"),
        None => format!("openduct-{id}"),
    };
    let mut events = devices
        .events(&watch.devices, &watch.events, Some(&group))
        .await?;
    {
        let mut client = shared.lend().await.map_err(|e| e.to_string())?;
        prepare(&mut client, id).await?;
    }
    tracing::info!(workflow = id, "listening to devices' events");
    loop {
        tokio::select! {
            heard = events.next() => {
                let heard = heard.ok_or("the connection to the NATS server ended")?;
                put((id, name), shared, heard).await?;
            }
            _ = stop.changed() => {
                // What the server sent before the end is queued; the group's other nodes take what comes after.
                events.stop().await;
                while let Some(heard) = events.next().await {
                    put((id, name), shared, heard).await?;
                }
                return Ok(());
            }
        }
    }
}

/// An event written to the workflow's topic, for a run.
async fn put((id, name): (&str, Option<&str>), shared: &Shared, heard: Heard) -> Result<(), String> {
    if heard.value.to_string().len() > LARGEST_EVENT {
        tracing::warn!(
            workflow = id,
            device = heard.device,
            event = heard.event,
            "an event of more than 1 MB was passed by"
        );
        return Ok(());
    }
    let details = named_json(
        json!({
            "trigger": "device_connect", "device": heard.device, "event": heard.event,
            "at": iso(crate::runner::now_ms()),
        }),
        name,
    );
    let mut client = shared.lend().await.map_err(|e| e.to_string())?;
    queue(&mut client, id, &heard.value, &details).await.map(|_| ())
}

#[cfg(test)]
mod tests;
