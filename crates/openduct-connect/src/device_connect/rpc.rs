// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Device Connect's messages (<https://github.com/arm/device-connect>, read at `84d24479`): JSON-RPC 2.0 on NATS
//! subjects under `device-connect.<tenant>`. A call goes to `<device>.cmd` and is answered with its result or an
//! error; an event is a notification on `<device>.event.<name>`; a heartbeat is a plain object on
//! `<device>.heartbeat`; the registry answers `discovery/listDevices` and `discovery/getDevice` on `discovery`.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::{Map, Value as Json, json};

use crate::nats::{Client, NoAnswer};

/// The most devices listed from the registry at once, and in all.
const PAGE: u64 = 100;
const MAX_DEVICES: usize = 1_000;

static NEXT: AtomicU64 = AtomicU64::new(1);

/// Why a call has no result.
#[derive(Debug, PartialEq)]
pub(crate) enum Failed {
    /// The device answered with an error: its code and message.
    Refused { code: i64, message: String },
    /// No device of that id listens (the NATS server said so).
    NoDevice,
    /// No answer in time: the device may or may not have done it.
    Late(Duration),
    /// The connection ended once the call was sent: it may or may not have been done, and is not repeated.
    Lost(String),
    /// The answer was not JSON-RPC.
    Garbled,
}

impl Failed {
    /// What happened, for `on_error.topic` and for a model.
    pub(crate) fn said(&self, device: &str, tenant: &str) -> String {
        match self {
            Self::Refused { code, message } => {
                format!("{device} answered with an error: {message} (code {code})")
            }
            Self::NoDevice => format!("no device {device} is listening on tenant {tenant}"),
            Self::Late(wait) => {
                format!(
                    "{device} did not answer within {wait:?}: the call may have been carried out, and is not repeated"
                )
            }
            Self::Lost(why) => format!("{why}, after the call to {device} was sent: it is not repeated"),
            Self::Garbled => format!("{device} answered with something that is not JSON-RPC"),
        }
    }
}

/// The subject a device's calls go to.
pub(crate) fn cmd_subject(tenant: &str, device: &str) -> String {
    format!("device-connect.{tenant}.{device}.cmd")
}

/// Call `function` on `device` with `params`, and wait up to `wait` for its result.
pub(crate) async fn call(
    client: &Client,
    tenant: &str,
    device: &str,
    function: &str,
    params: Map<String, Json>,
    wait: Duration,
) -> Result<Json, Failed> {
    let id = format!("openduct-{}", NEXT.fetch_add(1, Ordering::Relaxed));
    let request = json!({ "jsonrpc": "2.0", "id": id, "method": function, "params": params });
    let answer = client
        .request(&cmd_subject(tenant, device), request.to_string().as_bytes(), wait)
        .await
        .map_err(|no| match no {
            NoAnswer::NoOne => Failed::NoDevice,
            NoAnswer::Late => Failed::Late(wait),
            NoAnswer::Lost(why) => Failed::Lost(why),
        })?;
    answered(&answer)
}

/// A JSON-RPC answer's result, or its error.
pub(crate) fn answered(bytes: &[u8]) -> Result<Json, Failed> {
    let Ok(Json::Object(mut answer)) = serde_json::from_slice::<Json>(bytes) else {
        return Err(Failed::Garbled);
    };
    if let Some(error) = answer.remove("error") {
        let code = error.get("code").and_then(Json::as_i64).unwrap_or(-1);
        let message = error
            .get("message")
            .and_then(Json::as_str)
            .unwrap_or("no message")
            .chars()
            .take(500)
            .collect();
        return Err(Failed::Refused { code, message });
    }
    answer.remove("result").ok_or(Failed::Garbled)
}

/// Why the registry gave no answer.
#[derive(Debug, PartialEq)]
pub(crate) enum Unlisted {
    /// No registry listens on the tenant.
    NoRegistry,
    /// It answered with an error (a registry too old for `discovery/getDevice`, say).
    Refused(String),
    /// Anything else, said plainly.
    Failed(String),
}

impl Unlisted {
    pub(crate) fn said(self, tenant: &str) -> String {
        match self {
            Self::NoRegistry => format!("no Device Connect registry answers on tenant {tenant}"),
            Self::Refused(message) => format!("the Device Connect registry refused: {message}"),
            Self::Failed(why) => why,
        }
    }
}

/// Ask the registry on `tenant`: its result.
async fn ask_registry(
    client: &Client,
    tenant: &str,
    method: &str,
    params: Json,
    wait: Duration,
) -> Result<Json, Unlisted> {
    let request = json!({
        "jsonrpc": "2.0", "id": format!("openduct-{}", NEXT.fetch_add(1, Ordering::Relaxed)),
        "method": method, "params": params,
    });
    let subject = format!("device-connect.{tenant}.discovery");
    let answer = client
        .request(&subject, request.to_string().as_bytes(), wait)
        .await
        .map_err(|no| match no {
            NoAnswer::NoOne => Unlisted::NoRegistry,
            NoAnswer::Late => Unlisted::Failed(format!(
                "the Device Connect registry did not answer within {wait:?}"
            )),
            NoAnswer::Lost(why) => Unlisted::Failed(why),
        })?;
    answered(&answer).map_err(|f| match f {
        Failed::Refused { message, .. } => Unlisted::Refused(message),
        _ => Unlisted::Failed("the Device Connect registry's answer is not JSON-RPC".to_owned()),
    })
}

/// How the registry on `tenant` describes `device`: `None` when it does not know it. A registry without
/// `discovery/getDevice` is asked for its list instead, as Device Connect's own client does.
pub(crate) async fn get_device(
    client: &Client,
    tenant: &str,
    device: &str,
    wait: Duration,
) -> Result<Option<Json>, Unlisted> {
    match ask_registry(
        client,
        tenant,
        "discovery/getDevice",
        json!({ "device_id": device }),
        wait,
    )
    .await
    {
        Ok(result) => Ok(result.get("device").filter(|d| d.is_object()).cloned()),
        Err(Unlisted::Refused(_)) => Ok(list_devices(client, tenant, wait)
            .await?
            .into_iter()
            .find(|d| d.get("device_id").and_then(Json::as_str) == Some(device))),
        Err(other) => Err(other),
    }
}

/// The devices the registry knows on `tenant`, as it describes them: id, capabilities, identity, status.
pub(crate) async fn list_devices(
    client: &Client,
    tenant: &str,
    wait: Duration,
) -> Result<Vec<Json>, Unlisted> {
    let mut devices = Vec::new();
    let mut offset = 0u64;
    loop {
        let params = json!({ "offset": offset, "limit": PAGE });
        let result = ask_registry(client, tenant, "discovery/listDevices", params, wait).await?;
        let page = result
            .get("devices")
            .and_then(Json::as_array)
            .cloned()
            .unwrap_or_default();
        let got = page.len();
        devices.extend(
            page.into_iter()
                .filter(|d| d.get("device_id").and_then(Json::as_str).is_some()),
        );
        match result.get("next_offset").and_then(Json::as_u64) {
            Some(next) if next > offset && got > 0 && devices.len() < MAX_DEVICES => offset = next,
            _ => break,
        }
    }
    devices.truncate(MAX_DEVICES);
    Ok(devices)
}

/// What arrived on a device's subject, read: the device, the event's name (`heartbeat` for a heartbeat), and the
/// message's value.
pub(crate) fn heard(tenant: &str, subject: &str, payload: &[u8]) -> Option<(String, String, Vec<u8>)> {
    let rest = subject
        .strip_prefix("device-connect.")?
        .strip_prefix(tenant)?
        .strip_prefix('.')?;
    let (device, what) = rest.split_once('.')?;
    let parsed: Json = serde_json::from_slice(payload).ok()?;
    if what == "heartbeat" {
        return Some((device.to_owned(), "heartbeat".to_owned(), payload.to_vec()));
    }
    let name = what.strip_prefix("event.")?;
    // A notification's params are the event; anything else is passed on as it came.
    let value = match parsed.get("params") {
        Some(params) if parsed.get("jsonrpc").is_some() => params.to_string().into_bytes(),
        _ => payload.to_vec(),
    };
    Some((device.to_owned(), name.to_owned(), value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_give_their_result_or_their_error() {
        assert_eq!(
            answered(br#"{"jsonrpc":"2.0","id":"1","result":{"t":22.5}}"#),
            Ok(json!({"t": 22.5}))
        );
        assert_eq!(
            answered(br#"{"jsonrpc":"2.0","id":"1","result":null}"#),
            Ok(Json::Null)
        );
        assert_eq!(
            answered(
                br#"{"jsonrpc":"2.0","id":"1","error":{"code":-32601,"message":"Unknown method: fly"}}"#
            ),
            Err(Failed::Refused {
                code: -32601,
                message: "Unknown method: fly".into()
            })
        );
        assert_eq!(answered(b"[1]"), Err(Failed::Garbled));
        assert_eq!(answered(br#"{"jsonrpc":"2.0","id":"1"}"#), Err(Failed::Garbled));
    }

    #[test]
    fn events_and_heartbeats_are_read_from_their_subjects() {
        let (device, name, value) = heard(
            "lab",
            "device-connect.lab.cam-1.event.objectDetected",
            br#"{"jsonrpc":"2.0","method":"vision/objectDetected","params":{"label":"cup"}}"#,
        )
        .unwrap();
        assert_eq!((device.as_str(), name.as_str()), ("cam-1", "objectDetected"));
        assert_eq!(value, br#"{"label":"cup"}"#);
        let (_, name, value) = heard(
            "lab",
            "device-connect.lab.s1.heartbeat",
            br#"{"device_id":"s1","ts":1}"#,
        )
        .unwrap();
        assert_eq!(name, "heartbeat");
        assert_eq!(value, br#"{"device_id":"s1","ts":1}"#);
        assert!(heard("lab", "device-connect.other.s1.heartbeat", b"{}").is_none());
        assert!(heard("lab", "device-connect.lab.s1.event.x", b"not json").is_none());
        assert!(heard("lab", "device-connect.lab.s1.cmd", b"{}").is_none());
    }

    #[test]
    fn failures_are_said_plainly() {
        assert_eq!(
            Failed::NoDevice.said("arm-1", "lab"),
            "no device arm-1 is listening on tenant lab"
        );
        let late = Failed::Late(Duration::from_secs(10)).said("arm-1", "lab");
        assert!(late.contains("may have been carried out"), "{late}");
    }
}
