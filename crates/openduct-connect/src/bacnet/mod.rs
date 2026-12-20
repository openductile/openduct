// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `from: bacnet:` - a building automation device over BACnet/IP. Named properties are read on a schedule, with
//! ReadPropertyMultiple where the device takes it and ReadProperty where it does not, and each read becomes one
//! message, a JSON object of the values by name.
//!
//! ```yaml
//! from:
//!   bacnet:
//!     url: bacnet://10.0.8.21
//!     device_instance: 1201
//!     every: 30s
//!     read:
//!       supply_temp: { object: analog-input:1 }
//!       fan:         { object: binary-output:2 }
//!       flags:       { object: analog-input:1, property: status-flags }
//! ```
//!
//! `to: bacnet:` writes named fields of each message with WriteProperty, only to the properties its `write:` map
//! names.

mod client;
mod codec;
mod names;

use std::collections::BTreeMap;
use std::time::Duration;

use openduct_pipeline::Connector;
use tokio::time::{Instant, sleep_until};

use self::client::{Client, Failure, Target};
pub(crate) use self::codec::replay;
use self::codec::{Object, PORT, Reference, Route, Value};
use crate::settings::{Limits, Section, Settings};
use crate::web::ATTEMPTS;
use crate::{SinkOutcome, SinkRecord, SourceBatch, SourceMessage};

const DEVICE_SETTINGS: &[&str] = &[
    "url",
    "network",
    "address",
    "local_port",
    "device_instance",
    "timeout",
];
const SOURCE_SETTINGS: &[&str] = &["device", "every", "changes_only", "read"];
const SINK_SETTINGS: &[&str] = &["write"];
const READ_SETTINGS: &[&str] = &["object", "property", "index"];
const WRITE_SETTINGS: &[&str] = &["object", "property", "index", "priority", "type"];
/// The most values one source reads, or one sink writes.
const MAX_POINTS: usize = 1_000;

fn allowed(own: &[&'static str]) -> Vec<&'static str> {
    DEVICE_SETTINGS.iter().chain(own).copied().collect()
}

/// The device, from `url` and the settings beside it.
fn target(s: &Settings<'_>) -> Result<(Target, Duration), String> {
    let at = s.path("url");
    let url = s.required("url")?;
    let rest = url.trim().strip_prefix("bacnet://").ok_or_else(|| {
        format!("{at}: is bacnet://host or bacnet://host:port (port {PORT} if none is given), not {url:?}")
    })?;
    let rest = rest.trim_end_matches('/');
    let (host, port) = match rest.rsplit_once(':') {
        Some((host, port)) => (
            host,
            port.parse::<u16>()
                .map_err(|_| format!("{at}: {port:?} is not a port"))?,
        ),
        None => (rest, PORT),
    };
    if host.is_empty() || host.contains('/') {
        return Err(format!("{at}: names no host: bacnet://10.0.8.21"));
    }
    s.reach(&at, host, port)?;
    let network = s.text("network")?;
    let address = s.text("address")?;
    let route = match (network, address) {
        (None, None) => None,
        (Some(network), Some(address)) => Some(Route {
            network: network
                .trim()
                .parse::<u16>()
                .ok()
                .filter(|n| (1..=65_534).contains(n))
                .ok_or_else(|| format!("{}: is a BACnet network number, 1 to 65534", s.path("network")))?,
            address: station(&address)
                .ok_or_else(|| format!(
                    "{}: is the device's address on its network: a number from 0 to 255 for an MS/TP station, \
                     or bytes in hex such as 0x0a000007bac0",
                    s.path("address")
                ))?,
        }),
        (Some(_), None) => {
            return Err(format!(
                "{}: is required with network: the device's address on that network",
                s.path("address")
            ));
        }
        (None, Some(_)) => {
            return Err(format!(
                "{}: is required with address: the number of the network the device is on",
                s.path("network")
            ));
        }
    };
    let local_port = u16::try_from(s.number("local_port", 0, 0..=65_535)?).unwrap_or(0);
    let instance = s
        .text("device_instance")?
        .map(|i| {
            i.trim()
                .parse::<u32>()
                .ok()
                .filter(|i| *i < Object::WILDCARD)
                .ok_or_else(|| {
                    format!(
                        "{}: is the device's instance number, 0 to 4194302",
                        s.path("device_instance")
                    )
                })
        })
        .transpose()?;
    let wait = s.duration("timeout", Duration::from_secs(3))?;
    if wait < Duration::from_millis(100) || wait > Duration::from_secs(60) {
        return Err(format!("{}: is between 100ms and 60s", s.path("timeout")));
    }
    Ok((
        Target {
            host: host.to_owned(),
            port,
            route,
            local_port,
            instance,
        },
        wait,
    ))
}

/// An address on a BACnet network: one byte as a number, or bytes in hex.
fn station(text: &str) -> Option<Vec<u8>> {
    let text = text.trim();
    if let Some(hex) = text.strip_prefix("0x") {
        if hex.is_empty() || !hex.len().is_multiple_of(2) || hex.len() > 14 {
            return None;
        }
        return (0..hex.len())
            .step_by(2)
            .map(|i| hex.get(i..i + 2).and_then(|b| u8::from_str_radix(b, 16).ok()))
            .collect();
    }
    text.parse::<u8>().ok().map(|b| vec![b])
}

/// `analog-input:1`: an object type and instance.
fn object(text: &str, at: &str) -> Result<Object, String> {
    let bad = || {
        format!(
            "{at}: is an object type and instance number, such as analog-input:1 or binary-output:3, not {text:?}"
        )
    };
    let (kind, instance) = text.trim().rsplit_once(':').ok_or_else(bad)?;
    let kind = names::object_type(kind).ok_or_else(bad)?;
    let instance = instance
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|i| *i < Object::WILDCARD)
        .ok_or_else(|| format!("{at}: the instance number is 0 to 4194302"))?;
    Ok(Object { kind, instance })
}

/// A `read:` or `write:` entry's object, property and index.
fn reference(items: &[(String, String)], at: &str, allowed: &[&str]) -> Result<Reference, String> {
    if let Some((unknown, _)) = items.iter().find(|(k, _)| !allowed.contains(&k.as_str())) {
        return Err(format!(
            "{at}: {unknown:?} is not a setting: the settings are {}",
            allowed.join(", ")
        ));
    }
    let get = |k: &str| items.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    let object = object(
        get("object").ok_or_else(|| format!("{at}.object: is required, such as analog-input:1"))?,
        &format!("{at}.object"),
    )?;
    let property = match get("property") {
        None => 85,
        Some(p) => names::property(p).ok_or_else(|| {
            format!("{at}.property: is a property such as present-value, status-flags or object-name, or its number; not {p:?}")
        })?,
    };
    let index = get("index")
        .map(|i| {
            i.trim()
                .parse::<u32>()
                .map_err(|_| format!("{at}.index: is an element of an array property, from 0 (its length)"))
        })
        .transpose()?;
    Ok(Reference {
        object,
        property,
        index,
    })
}

fn points(s: &Settings<'_>, name: &str, example: &str) -> Result<Vec<Section>, String> {
    let points = s.sections(name)?;
    if points.is_empty() {
        return Err(format!("{}: names the values, such as {example}", s.path(name)));
    }
    if points.len() > MAX_POINTS {
        return Err(format!("{}: names at most {MAX_POINTS} values", s.path(name)));
    }
    Ok(points)
}

// ---------------------------------------------------------------------------------------------------- source

#[derive(Debug)]
pub struct BacnetSource {
    target: Target,
    wait: Duration,
    device: String,
    every: Duration,
    changes_only: bool,
    names: Vec<String>,
    refs: Vec<Reference>,
    client: Option<Client>,
    last: Option<Vec<u8>>,
    due: Option<Instant>,
}

impl BacnetSource {
    pub(crate) fn build(connector: &Connector, limits: Limits) -> Result<Self, String> {
        let s = Settings::new(connector, &allowed(SOURCE_SETTINGS), limits)?;
        let (target, wait) = target(&s)?;
        let every = s.duration("every", Duration::from_secs(5))?;
        if every < Duration::from_millis(100) || every > Duration::from_secs(86_400) {
            return Err(format!("{}: is between 100ms and 1d", s.path("every")));
        }
        let mut names = Vec::new();
        let mut refs = Vec::new();
        for (name, items) in points(&s, "read", "supply_temp: { object: analog-input:1 }")? {
            refs.push(reference(
                &items,
                &format!("{}.{name}", s.path("read")),
                READ_SETTINGS,
            )?);
            names.push(name);
        }
        let device = match target.instance {
            Some(i) => format!("{}:{}/{i}", target.host, target.port),
            None => format!("{}:{}", target.host, target.port),
        };
        Ok(Self {
            device: s.text("device")?.unwrap_or(device),
            changes_only: s.boolean("changes_only", false)?,
            target,
            wait,
            every,
            names,
            refs,
            client: None,
            last: None,
            due: None,
        })
    }

    pub(crate) fn describe(&self) -> String {
        format!(
            "{}, {} values every {:?}",
            self.target.shown(),
            self.refs.len(),
            self.every
        )
    }

    pub(crate) async fn next(&mut self) -> Result<SourceBatch, String> {
        if let Some(due) = self.due {
            sleep_until(due).await;
        }
        self.due = Some(Instant::now() + self.every);
        let value = self.poll().await?;
        if self.changes_only && self.last.as_deref() == Some(value.as_slice()) {
            return Ok(SourceBatch::default());
        }
        self.last = Some(value.clone());
        Ok(SourceBatch {
            messages: vec![SourceMessage {
                key: Some(self.device.clone().into_bytes()),
                value: Some(value),
                headers: vec![("bacnet-device".to_owned(), self.device.clone().into_bytes())],
                ack: None,
            }],
            position: None,
        })
    }

    /// Every value, asking again after a failure that passes: up to [`ATTEMPTS`] in a row.
    async fn poll(&mut self) -> Result<Vec<u8>, String> {
        let mut failures = 0u32;
        loop {
            match self.read_all().await {
                Ok(value) => return Ok(value),
                Err(Failure::Lasting(reason)) => return Err(reason),
                Err(Failure::Passing(reason)) => {
                    self.client = None;
                    failures += 1;
                    if failures >= ATTEMPTS {
                        return Err(reason);
                    }
                    tracing::warn!(%reason, "BACnet read failed; trying again");
                    let wait = Duration::from_millis(500) * 2u32.saturating_pow(failures - 1);
                    tokio::time::sleep(wait.min(Duration::from_secs(10))).await;
                }
            }
        }
    }

    async fn read_all(&mut self) -> Result<Vec<u8>, Failure> {
        if self.client.is_none() {
            self.client = Some(Client::connect(&self.target, self.wait).await?);
        }
        let Some(client) = self.client.as_mut() else {
            return Err(Failure::Passing("not connected".to_owned()));
        };
        let values = client.read(&self.refs).await?;
        let mut out = String::from("{");
        for (i, (name, value)) in self.names.iter().zip(&values).enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&serde_json::Value::from(name.as_str()).to_string());
            out.push(':');
            out.push_str(&value.json().to_string());
        }
        out.push('}');
        Ok(out.into_bytes())
    }
}

// ------------------------------------------------------------------------------------------------------ sink

/// The BACnet type a field's value is written as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Real,
    Double,
    Unsigned,
    Signed,
    Boolean,
    Enumerated,
    Text,
}

const KINDS: &[(&str, Kind)] = &[
    ("real", Kind::Real),
    ("double", Kind::Double),
    ("unsigned", Kind::Unsigned),
    ("signed", Kind::Signed),
    ("boolean", Kind::Boolean),
    ("enumerated", Kind::Enumerated),
    ("text", Kind::Text),
];

impl Kind {
    /// The type of a present-value, from its object's type, where the standard fixes it.
    fn of_present_value(object: Object) -> Option<Self> {
        Some(match object.kind {
            0..=2 => Self::Real,
            3..=5 => Self::Enumerated,
            13 | 14 | 19 | 48 => Self::Unsigned,
            40 => Self::Text,
            45 => Self::Signed,
            46 => Self::Double,
            _ => return None,
        })
    }

    /// A message's field as this type, or why it cannot be.
    fn value(self, json: &serde_json::Value) -> Result<Value, String> {
        use serde_json::Value as J;
        let got = || match json {
            J::String(_) => "text",
            J::Number(_) => "a number",
            J::Bool(_) => "true or false",
            J::Array(_) => "a list",
            J::Object(_) => "an object",
            J::Null => "null",
        };
        let want = |what: &str| format!("is written as {what}, not {}", got());
        Ok(match (self, json) {
            (_, J::Null) => Value::Null,
            (Self::Real, J::Number(n)) => {
                let f = n
                    .as_f64()
                    .filter(|f| f.is_finite() && f.abs() <= f64::from(f32::MAX));
                Value::Real(f.ok_or_else(|| format!("{n} does not fit a BACnet real"))? as f32)
            }
            (Self::Double, J::Number(n)) => Value::Double(n.as_f64().ok_or_else(|| want("a number"))?),
            (Self::Unsigned, J::Number(n)) => Value::Unsigned(
                n.as_u64()
                    .ok_or_else(|| format!("is written as a whole number, 0 or more, not {n}"))?,
            ),
            (Self::Signed, J::Number(n)) => Value::Signed(
                n.as_i64()
                    .ok_or_else(|| format!("is written as a whole number, not {n}"))?,
            ),
            (Self::Boolean, J::Bool(b)) => Value::Boolean(*b),
            (Self::Enumerated, J::Number(n)) => Value::Enumerated(
                n.as_u64()
                    .ok_or_else(|| format!("is written as a whole number, 0 or more, not {n}"))?,
            ),
            (Self::Enumerated, J::Bool(b)) => Value::Enumerated(u64::from(*b)),
            (Self::Enumerated, J::String(t)) if t == "active" || t == "inactive" => {
                Value::Enumerated(u64::from(t == "active"))
            }
            (Self::Text, J::String(t)) => Value::Text(Some(t.clone())),
            (Self::Real | Self::Double, _) => return Err(want("a number")),
            (Self::Unsigned | Self::Signed, _) => return Err(want("a whole number")),
            (Self::Boolean, _) => return Err(want("true or false")),
            (Self::Enumerated, _) => {
                return Err(want("a whole number (or true, false, \"active\", \"inactive\")"));
            }
            (Self::Text, _) => return Err(want("text")),
        })
    }
}

/// One field a message may write: where to, at what priority, as what type.
#[derive(Debug, Clone)]
struct Write {
    name: String,
    reference: Reference,
    priority: Option<u8>,
    kind: Kind,
}

#[derive(Debug)]
pub(crate) struct BacnetSink {
    target: Target,
    wait: Duration,
    writes: Vec<Write>,
    client: Option<Client>,
}

impl BacnetSink {
    pub(crate) fn build(connector: &Connector, limits: Limits) -> Result<Self, String> {
        let s = Settings::new(connector, &allowed(SINK_SETTINGS), limits)?;
        let (target, wait) = target(&s)?;
        let mut writes = Vec::new();
        for (name, items) in points(&s, "write", "setpoint: { object: analog-value:3, priority: 8 }")? {
            let at = format!("{}.{name}", s.path("write"));
            let reference = reference(&items, &at, WRITE_SETTINGS)?;
            let get = |k: &str| items.iter().find(|(n, _)| n == k).map(|(_, v)| v.trim());
            let priority = get("priority")
                .map(|p| {
                    p.parse::<u8>()
                        .ok()
                        .filter(|p| (1..=16).contains(p))
                        .ok_or_else(|| format!("{at}.priority: is 1 (the highest) to 16 (the lowest)"))
                })
                .transpose()?;
            let kinds = KINDS.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", ");
            let kind = match get("type") {
                Some(t) => KINDS
                    .iter()
                    .find(|(n, _)| *n == t)
                    .map(|(_, k)| *k)
                    .ok_or_else(|| format!("{at}.type: is {kinds}; not {t:?}"))?,
                None => (reference.property == 85)
                    .then(|| Kind::of_present_value(reference.object))
                    .flatten()
                    .ok_or_else(|| format!("{at}.type: is required for {}: {kinds}", reference.shown()))?,
            };
            writes.push(Write {
                name,
                reference,
                priority,
                kind,
            });
        }
        Ok(Self {
            target,
            wait,
            writes,
            client: None,
        })
    }

    pub(crate) fn describe(&self) -> String {
        format!(
            "{}, writing {} properties",
            self.target.shown(),
            self.writes.len()
        )
    }

    /// The writes a message asks for, in the order of `write:`, or why it cannot be written. Nothing is written
    /// for a message with a field `write:` does not name, or a value of the wrong type.
    fn plan(&self, record: &SinkRecord) -> Result<Vec<(usize, Value)>, String> {
        let fields: serde_json::Map<String, serde_json::Value> = serde_json::from_slice(&record.value)
            .map_err(|_| {
                "the message is not a JSON object of the values to write, by their names in write:".to_owned()
            })?;
        if let Some(unknown) = fields.keys().find(|k| !self.writes.iter().any(|w| &w.name == *k)) {
            return Err(format!("the message has {unknown:?}, which write: does not name"));
        }
        let mut out = Vec::new();
        for (i, w) in self.writes.iter().enumerate() {
            let Some(json) = fields.get(&w.name) else {
                continue;
            };
            let value = w.kind.value(json).map_err(|e| format!("{}: {e}", w.name))?;
            if value == Value::Null && w.priority.is_none() {
                return Err(format!(
                    "{}: null gives up a command at a priority, and write: sets no priority for it",
                    w.name
                ));
            }
            out.push((i, value));
        }
        Ok(out)
    }

    pub(crate) async fn send(
        &mut self,
        records: Vec<SinkRecord>,
        through: BTreeMap<i32, i64>,
    ) -> Result<SinkOutcome, String> {
        let mut rejected = Vec::new();
        for record in records {
            let plan = match self.plan(&record) {
                Ok(plan) => plan,
                Err(reason) => {
                    rejected.push((record, reason));
                    continue;
                }
            };
            for (i, value) in plan {
                let Some(w) = self.writes.get(i).cloned() else {
                    continue;
                };
                if let Err(reason) = self.write(&w, &value).await? {
                    rejected.push((record.clone(), format!("{}: {reason}", w.name)));
                    break;
                }
            }
        }
        Ok(SinkOutcome {
            durable: through,
            rejected,
        })
    }

    /// One write, asking again after a failure that passes. The outer error stops the pipeline; the inner one is
    /// the device refusing this value.
    async fn write(&mut self, w: &Write, value: &Value) -> Result<Result<(), String>, String> {
        let mut failures = 0u32;
        loop {
            let result = match self.client.as_mut() {
                Some(client) => client.write(&w.reference, value, w.priority).await,
                None => match Client::connect(&self.target, self.wait).await {
                    Ok(client) => {
                        self.client = Some(client);
                        continue;
                    }
                    // A device that is not the one named, or a port that cannot be had: no write can go.
                    Err(Failure::Lasting(reason)) => return Err(reason),
                    Err(passing) => Err(passing),
                },
            };
            match result {
                Ok(()) => return Ok(Ok(())),
                Err(Failure::Lasting(reason)) => return Ok(Err(reason)),
                Err(Failure::Passing(reason)) => {
                    self.client = None;
                    failures += 1;
                    if failures >= ATTEMPTS {
                        return Err(reason);
                    }
                    tracing::warn!(%reason, "BACnet write failed; trying again");
                    let wait = Duration::from_millis(500) * 2u32.saturating_pow(failures - 1);
                    tokio::time::sleep(wait.min(Duration::from_secs(10))).await;
                }
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use openduct_pipeline::Setting;

    fn connector(side: &str, settings: Vec<(&str, Setting)>) -> Connector {
        Connector {
            language: "cel".to_owned(),
            kind: "bacnet".into(),
            path: format!("{side}.bacnet"),
            settings: settings.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
        }
    }

    fn text(t: &str) -> Setting {
        Setting::Text(t.to_owned())
    }

    fn points(entries: &[(&str, &[(&str, &str)])]) -> Setting {
        Setting::Map(
            entries
                .iter()
                .map(|(name, items)| {
                    (
                        (*name).to_owned(),
                        Setting::Map(items.iter().map(|(k, v)| ((*k).to_owned(), text(v))).collect()),
                    )
                })
                .collect(),
        )
    }

    fn source(settings: Vec<(&str, Setting)>) -> Result<BacnetSource, String> {
        BacnetSource::build(&connector("from", settings), Limits::check(true))
    }

    fn sink(settings: Vec<(&str, Setting)>) -> Result<BacnetSink, String> {
        BacnetSink::build(&connector("to", settings), Limits::check(true))
    }

    #[test]
    fn settings_say_what_is_wrong() {
        let read = || ("read", points(&[("t", &[("object", "analog-input:1")])]));
        let ok = source(vec![
            ("url", text("bacnet://10.0.8.21")),
            ("device_instance", text("1201")),
            read(),
        ])
        .unwrap();
        assert_eq!(
            ok.describe(),
            "bacnet://10.0.8.21:47808 device 1201, 1 values every 5s"
        );
        assert_eq!(ok.device, "10.0.8.21:47808/1201");
        assert_eq!(ok.refs[0].property, 85);
        let routed = source(vec![
            ("url", text("bacnet://10.0.8.1:47809")),
            ("network", text("5")),
            ("address", text("12")),
            read(),
        ])
        .unwrap();
        assert_eq!(
            routed.describe(),
            "bacnet://10.0.8.1:47809 network 5 address 12, 1 values every 5s"
        );
        for (settings, wanted) in [
            (
                vec![("url", text("http://x")), read()],
                "from.bacnet.url: is bacnet://host",
            ),
            (
                vec![("url", text("bacnet://x")), ("network", text("5")), read()],
                "from.bacnet.address: is required with network",
            ),
            (
                vec![
                    ("url", text("bacnet://x")),
                    ("network", text("0")),
                    ("address", text("1")),
                    read(),
                ],
                "network number, 1 to 65534",
            ),
            (
                vec![
                    ("url", text("bacnet://x")),
                    ("network", text("5")),
                    ("address", text("0x1")),
                    read(),
                ],
                "for an MS/TP station",
            ),
            (
                vec![
                    ("url", text("bacnet://x")),
                    ("device_instance", text("4194303")),
                    read(),
                ],
                "0 to 4194302",
            ),
            (
                vec![("url", text("bacnet://x"))],
                "from.bacnet.read: names the values",
            ),
            (
                vec![
                    ("url", text("bacnet://x")),
                    ("read", points(&[("t", &[("object", "analog-inptu:1")])])),
                ],
                "from.bacnet.read.t.object: is an object type and instance number, such as analog-input:1",
            ),
            (
                vec![
                    ("url", text("bacnet://x")),
                    (
                        "read",
                        points(&[("t", &[("object", "analog-input:1"), ("property", "all")])]),
                    ),
                ],
                "from.bacnet.read.t.property: is a property such as present-value",
            ),
            (
                vec![
                    ("url", text("bacnet://x")),
                    (
                        "read",
                        points(&[("t", &[("object", "analog-input:1"), ("prop", "x")])]),
                    ),
                ],
                "from.bacnet.read.t: \"prop\" is not a setting",
            ),
        ] {
            let err = source(settings).unwrap_err();
            assert!(err.contains(wanted), "{err}");
        }
        let err = sink(vec![("url", text("bacnet://x")), ("read", points(&[]))]).unwrap_err();
        assert!(
            err.contains("did you mean") || err.contains("not a setting"),
            "{err}"
        );
    }

    #[test]
    fn writes_take_only_what_write_names_as_its_type() {
        let s = sink(vec![
            ("url", text("bacnet://10.0.8.21")),
            (
                "write",
                points(&[
                    ("setpoint", &[("object", "analog-value:3"), ("priority", "8")]),
                    ("fan", &[("object", "binary-output:2"), ("priority", "8")]),
                    ("mode", &[("object", "multi-state-value:1")]),
                    (
                        "label",
                        &[
                            ("object", "analog-value:3"),
                            ("property", "description"),
                            ("type", "text"),
                        ],
                    ),
                ]),
            ),
        ])
        .unwrap();
        assert_eq!(s.describe(), "bacnet://10.0.8.21:47808, writing 4 properties");
        let plan = |json: &str| {
            s.plan(&SinkRecord {
                key: None,
                value: json.as_bytes().to_vec(),
                headers: Vec::new(),
                partition: 0,
                offset: 0,
            })
        };
        // In the order of write:, whatever the message's order.
        assert_eq!(
            plan(r#"{"fan":"active","setpoint":21.5}"#).unwrap(),
            vec![(0, Value::Real(21.5)), (1, Value::Enumerated(1))]
        );
        assert_eq!(
            plan(r#"{"setpoint":null,"mode":3}"#).unwrap(),
            vec![(0, Value::Null), (2, Value::Unsigned(3))]
        );
        assert_eq!(
            plan(r#"{"label":"Hall"}"#).unwrap(),
            vec![(3, Value::Text(Some("Hall".to_owned())))]
        );
        assert_eq!(
            plan(r#"{"valve":1}"#).unwrap_err(),
            "the message has \"valve\", which write: does not name"
        );
        assert_eq!(
            plan(r#"{"setpoint":"warm"}"#).unwrap_err(),
            "setpoint: is written as a number, not text"
        );
        assert_eq!(
            plan(r#"{"mode":-1}"#).unwrap_err(),
            "mode: is written as a whole number, 0 or more, not -1"
        );
        assert!(plan(r#"{"mode":null}"#).unwrap_err().contains("sets no priority"));
        assert!(
            plan(r#"{"setpoint":1e300}"#)
                .unwrap_err()
                .contains("does not fit a BACnet real")
        );
        assert!(plan("21.5").unwrap_err().contains("not a JSON object"));

        let err = sink(vec![
            ("url", text("bacnet://x")),
            ("write", points(&[("x", &[("object", "schedule:1")])])),
        ])
        .unwrap_err();
        assert!(
            err.contains("to.bacnet.write.x.type: is required for schedule:1 present-value: real, double"),
            "{err}"
        );
        let err = sink(vec![
            ("url", text("bacnet://x")),
            (
                "write",
                points(&[("x", &[("object", "analog-value:1"), ("priority", "17")])]),
            ),
        ])
        .unwrap_err();
        assert!(err.contains("is 1 (the highest) to 16 (the lowest)"), "{err}");
    }

    #[test]
    fn addresses_on_a_network_are_a_byte_or_hex() {
        assert_eq!(station("12"), Some(vec![12]));
        assert_eq!(station("0x0a000007bac0"), Some(vec![10, 0, 0, 7, 0xba, 0xc0]));
        assert_eq!(station("256"), None);
        assert_eq!(station("0xabc"), None);
        assert_eq!(station("0x"), None);
    }
}
