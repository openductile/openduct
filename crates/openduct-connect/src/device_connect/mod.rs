// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `from: device_connect:` and `to: device_connect:` - devices on Device Connect, Arm's open protocol for devices,
//! robots and AI agents (<https://github.com/arm/device-connect>), over NATS. A source reads devices' events (and
//! heartbeats, if asked); a sink calls one function of a device with each message as its parameters, and waits for
//! the answer. [`Devices`] is the same, for an agent's device tools: the registry's list of devices, and calls.
//!
//! ```yaml
//! to:
//!   device_connect:
//!     url: nats://registry.lab:4222
//!     tenant: lab-2
//!     device: arm-01
//!     function: move_to
//! ```
//!
//! Device Connect also runs over Zenoh and MQTT; only NATS is spoken here (see `docs/connectors/device_connect.md`).

mod rpc;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use openduct_pipeline::Connector;
use serde_json::Value as Json;
use tokio::sync::mpsc;

use crate::nats::{self, Auth, Client, Message};
use crate::settings::{Limits, Settings};
use crate::web::ATTEMPTS;
use crate::{SinkOutcome, SinkRecord, SourceBatch, SourceMessage};

/// The settings that say where the NATS server is and how to sign in, on both sides.
const LINK_SETTINGS: &[&str] = &[
    "url",
    "tenant",
    "credentials",
    "token",
    "username",
    "password",
    "nkey_seed",
    "ca",
    "client_cert",
    "client_key",
    "timeout",
];
const SOURCE_SETTINGS: &[&str] = &["devices", "events", "heartbeats"];
const SINK_SETTINGS: &[&str] = &["device", "function"];
/// The most messages in one batch.
const BATCH: usize = 256;
/// How long one read waits before handing back an empty batch, so a stop is not held up.
const POLL: Duration = Duration::from_secs(1);
/// The most devices a source names, each subscribed to on its own.
const MAX_NAMED: usize = 50;

/// Where the NATS server is, how to sign in, and the tenant: as both sides, and agents' tools, read them.
#[derive(Debug, Clone)]
struct Link {
    options: nats::Options,
    tenant: String,
    /// How long connecting, and a call's answer, may take.
    wait: Duration,
}

/// `nats://host:port` or `tls://host:port` (the port 4222 when none is given).
fn address(url: &str) -> Option<(String, u16, bool)> {
    let (tls, rest) = if let Some(r) = url.strip_prefix("nats://") {
        (false, r)
    } else {
        (true, url.strip_prefix("tls://")?)
    };
    let rest = rest.trim_end_matches('/');
    let (host, port) = match rest.rsplit_once(':') {
        Some((h, p)) if !h.ends_with(':') => (h, p.parse().ok()?),
        _ => (rest, nats::PORT),
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    (!host.is_empty() && !host.contains(['/', '@', ' '])).then(|| (host.to_owned(), port, tls))
}

/// The sign-in: at most one of a `.creds` file, an NKey seed, a token, or a user and password.
fn auth(
    creds: Option<String>,
    nkey_seed: Option<String>,
    token: Option<String>,
    user: Option<(String, String)>,
    at: &dyn Fn(&str) -> String,
) -> Result<Auth, String> {
    let given = [
        creds.is_some(),
        nkey_seed.is_some(),
        token.is_some(),
        user.is_some(),
    ];
    if given.iter().filter(|g| **g).count() > 1 {
        return Err(format!(
            "{}: one way to sign in - credentials, nkey_seed, token, or username and password",
            at("credentials")
        ));
    }
    Ok(match (creds, nkey_seed, token, user) {
        (Some(text), ..) => {
            let (jwt, key) =
                nats::nkey::creds(&text).map_err(|why| format!("{}: {why}", at("credentials")))?;
            Auth::Jwt { jwt, key }
        }
        (_, Some(seed), ..) => Auth::NKey(
            nats::nkey::UserKey::from_seed(&seed).map_err(|why| format!("{}: {why}", at("nkey_seed")))?,
        ),
        (_, _, Some(token), _) => Auth::Token(token),
        (_, _, _, Some((username, password))) => Auth::User { username, password },
        _ => Auth::None,
    })
}

impl Link {
    fn read(s: &Settings<'_>) -> Result<Self, String> {
        let at = s.path("url");
        let url = s.required("url")?;
        let (host, port, tls_named) = address(url.trim()).ok_or_else(|| {
            format!("{at}: is the NATS server's address, nats://host:4222 (or tls://), not {url:?}")
        })?;
        s.reach(&at, &host, port)?;
        let tls_wanted = tls_named
            || ["ca", "client_cert", "client_key"]
                .iter()
                .any(|n| s.text(n).ok().flatten().is_some());
        let tls = if tls_wanted {
            Some(Arc::new(crate::tls::config(s)?))
        } else {
            None
        };
        let tenant = s.text("tenant")?.unwrap_or_else(|| "default".to_owned());
        if !nats::proto::token_fits(&tenant) {
            return Err(format!(
                "{}: {tenant:?} is not a tenant's name (no dots or spaces)",
                s.path("tenant")
            ));
        }
        let wait = s.duration("timeout", Duration::from_secs(10))?;
        if wait < Duration::from_secs(1) || wait > Duration::from_secs(300) {
            return Err(format!("{}: is between 1s and 5m", s.path("timeout")));
        }
        let user = match (s.text("username")?, s.text("password")?) {
            (Some(u), Some(p)) => Some((u, p)),
            (None, None) => None,
            _ => {
                return Err(format!(
                    "{} and {} go together",
                    s.path("username"),
                    s.path("password")
                ));
            }
        };
        let auth = if s.checking() {
            // Secrets read as empty when only checking a pipeline's form: their form is not looked at.
            Auth::None
        } else {
            auth(
                s.text("credentials")?,
                s.text("nkey_seed")?,
                s.text("token")?,
                user,
                &|n| s.path(n),
            )?
        };
        Ok(Self {
            options: nats::Options {
                host,
                port,
                tls,
                auth: Arc::new(auth),
                name: "openduct".to_owned(),
                wait,
            },
            tenant,
            wait,
        })
    }

    fn shown(&self) -> String {
        format!(
            "{}:{} tenant {}",
            self.options.host, self.options.port, self.tenant
        )
    }

    async fn connect(&self) -> Result<Client, (bool, String)> {
        Client::connect(&self.options).await
    }
}

/// A device's id, checked: it is a token of a subject.
fn device_id(id: &str, at: &str) -> Result<String, String> {
    let id = id.trim();
    if nats::proto::token_fits(id) {
        Ok(id.to_owned())
    } else {
        Err(format!(
            "{at}: {id:?} is not a device's id (no dots, spaces or wildcards)"
        ))
    }
}

// ----------------------------------------------------------------------------------------- what is listened to

/// The devices and events a source, or a workflow's trigger, listens for.
#[derive(Debug, Clone, Default)]
struct Wanted {
    /// Devices by id, or by the start of their id (`arm-*`); none: every device.
    devices: Vec<(String, bool)>,
    /// Events by name; none: every event of the devices' own.
    events: Vec<String>,
    heartbeats: bool,
}

impl Wanted {
    /// Devices by id or the start of their id then `*`, and events by name; `at` says where each list is written.
    fn read(devices: &[String], events: &[String], at: (&str, &str)) -> Result<Self, String> {
        let devices = devices
            .iter()
            .map(|d| match d.trim().strip_suffix('*') {
                Some(start) => device_id(if start.is_empty() { "x" } else { start }, at.0)
                    .map(|_| (start.to_owned(), true)),
                None => device_id(d, at.0).map(|id| (id, false)),
            })
            .collect::<Result<Vec<_>, _>>()?;
        if devices.len() > 1_000 {
            return Err(format!("{}: names at most 1000 devices", at.0));
        }
        let events = events.iter().map(|e| e.trim().to_owned()).collect::<Vec<_>>();
        if let Some(e) = events.iter().find(|e| !nats::proto::token_fits(e)) {
            return Err(format!("{}: {e:?} is not an event's name", at.1));
        }
        Ok(Self {
            devices,
            events,
            heartbeats: false,
        })
    }

    fn shown(&self) -> String {
        if self.devices.is_empty() {
            return "every device".to_owned();
        }
        self.devices
            .iter()
            .map(|(d, start)| if *start { format!("{d}*") } else { d.clone() })
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The subjects to subscribe to: each device named, or all of them when some are named by the start of their
    /// id (filtered as they arrive).
    fn subjects(&self, t: &str) -> Vec<String> {
        let each = !self.devices.is_empty()
            && self.devices.len() <= MAX_NAMED
            && self.devices.iter().all(|(_, start)| !start);
        let ids: Vec<&str> = if each {
            self.devices.iter().map(|(d, _)| d.as_str()).collect()
        } else {
            vec!["*"]
        };
        let mut subjects = Vec::new();
        for id in ids {
            subjects.push(format!("device-connect.{t}.{id}.event.>"));
            if self.heartbeats {
                subjects.push(format!("device-connect.{t}.{id}.heartbeat"));
            }
        }
        subjects
    }

    fn wanted(&self, device: &str, event: &str) -> bool {
        let device_ok = self.devices.is_empty()
            || self.devices.iter().any(|(d, start)| {
                if *start {
                    device.starts_with(d.as_str())
                } else {
                    d == device
                }
            });
        let event_ok = (self.heartbeats && event == "heartbeat")
            || (if self.events.is_empty() {
                // Answers to broadcast calls are not events of the device's own.
                event != "heartbeat" && !event.starts_with("async_reply")
            } else {
                self.events.iter().any(|e| e == event)
            });
        device_ok && event_ok
    }
}

/// `subjects` subscribed to on `client`, in queue `group` if one is named: the subscriptions' ids, and their messages
/// in one inbox. A subscription the server refuses is `(true, why)`.
async fn subscribed(
    client: &Client,
    subjects: &[String],
    group: Option<&str>,
    wait: Duration,
) -> Result<(Vec<u64>, mpsc::Receiver<Message>), (bool, String)> {
    let (tx, rx) = mpsc::channel(nats::QUEUE);
    let mut sids = Vec::with_capacity(subjects.len());
    for subject in subjects {
        let (sid, mut sub) = client
            .subscribe_in(subject, group)
            .await
            .map_err(|e| (false, e))?;
        sids.push(sid);
        let tx = tx.clone();
        tokio::spawn(async move {
            while let Some(m) = sub.recv().await {
                if tx.send(m).await.is_err() {
                    return;
                }
            }
        });
    }
    let refused = client.flush(wait).await.map_err(|e| (false, e))?;
    if let Some(why) = refused.first() {
        return Err((true, format!("the NATS server refused: {why}")));
    }
    Ok((sids, rx))
}

// ---------------------------------------------------------------------------------------------------- source

#[derive(Debug)]
pub struct DeviceConnectSource {
    link: Link,
    wanted: Wanted,
    client: Option<Client>,
    inbox: Option<mpsc::Receiver<Message>>,
    failures: u32,
}

impl DeviceConnectSource {
    pub(crate) fn build(connector: &Connector, limits: Limits) -> Result<Self, String> {
        let allowed: Vec<&str> = LINK_SETTINGS.iter().chain(SOURCE_SETTINGS).copied().collect();
        let s = Settings::new(connector, &allowed, limits)?;
        let link = Link::read(&s)?;
        let wanted = Wanted::read(
            &s.list("devices")?,
            &s.list("events")?,
            (&s.path("devices"), &s.path("events")),
        )?;
        Ok(Self {
            link,
            wanted: Wanted {
                heartbeats: s.boolean("heartbeats", false)?,
                ..wanted
            },
            client: None,
            inbox: None,
            failures: 0,
        })
    }

    pub(crate) fn describe(&self) -> String {
        format!("{}, {}", self.link.shown(), self.wanted.shown())
    }

    /// Connect, and subscribe: a subscription the server refuses stops the pipeline.
    async fn connect(&mut self) -> Result<(), (bool, String)> {
        let client = self.link.connect().await?;
        let subjects = self.wanted.subjects(&self.link.tenant);
        let (_, rx) = subscribed(&client, &subjects, None, self.link.wait).await?;
        self.client = Some(client);
        self.inbox = Some(rx);
        Ok(())
    }

    pub(crate) async fn start(&mut self) -> Result<(), String> {
        self.connect().await.map_err(|(_, why)| why)
    }

    pub(crate) async fn next(&mut self) -> Result<SourceBatch, String> {
        let Some(inbox) = self.inbox.as_mut() else {
            return self.reconnect().await;
        };
        let first = match tokio::time::timeout(POLL, inbox.recv()).await {
            Err(_) => return Ok(SourceBatch::default()),
            Ok(Some(m)) => m,
            Ok(None) => {
                let why = self
                    .client
                    .as_ref()
                    .and_then(Client::ended)
                    .unwrap_or_else(|| "the NATS connection ended".to_owned());
                tracing::warn!(%why, "the connection to Device Connect was lost; connecting again");
                self.client = None;
                self.inbox = None;
                self.failures += 1;
                if self.failures >= ATTEMPTS {
                    return Err(why);
                }
                return Ok(SourceBatch::default());
            }
        };
        let mut arrived = vec![first];
        while arrived.len() < BATCH {
            match inbox.try_recv() {
                Ok(m) => arrived.push(m),
                Err(_) => break,
            }
        }
        let mut messages = Vec::with_capacity(arrived.len());
        for m in arrived {
            let Some((device, event, value)) = rpc::heard(&self.link.tenant, &m.subject, &m.payload) else {
                continue;
            };
            if !self.wanted.wanted(&device, &event) {
                continue;
            }
            messages.push(SourceMessage {
                key: Some(device.clone().into_bytes()),
                value: Some(value),
                headers: vec![
                    ("device-connect-device".to_owned(), device.into_bytes()),
                    ("device-connect-event".to_owned(), event.into_bytes()),
                ],
                ack: None,
            });
        }
        self.failures = 0;
        Ok(SourceBatch {
            messages,
            position: None,
        })
    }

    async fn reconnect(&mut self) -> Result<SourceBatch, String> {
        let wait = Duration::from_millis(500) * 2u32.saturating_pow(self.failures.saturating_sub(1));
        tokio::time::sleep(wait.min(Duration::from_secs(10))).await;
        match self.connect().await {
            Ok(()) => self.failures = 0,
            Err((true, why)) => return Err(why),
            Err((false, why)) => {
                self.failures += 1;
                if self.failures >= ATTEMPTS {
                    return Err(why);
                }
            }
        }
        Ok(SourceBatch::default())
    }

    pub(crate) async fn stop(&mut self) {
        self.inbox = None;
        if let Some(client) = self.client.take() {
            client.close();
        }
    }
}

// ------------------------------------------------------------------------------------------------------ sink

#[derive(Debug)]
pub(crate) struct DeviceConnectSink {
    link: Link,
    /// The device called, or `None` for the message's key.
    device: Option<String>,
    function: String,
    client: Option<Client>,
}

impl DeviceConnectSink {
    pub(crate) fn build(connector: &Connector, limits: Limits) -> Result<Self, String> {
        let allowed: Vec<&str> = LINK_SETTINGS.iter().chain(SINK_SETTINGS).copied().collect();
        let s = Settings::new(connector, &allowed, limits)?;
        let link = Link::read(&s)?;
        let device = match s.required("device")?.trim() {
            "{key}" => None,
            id => Some(device_id(id, &s.path("device"))?),
        };
        let function = s.required("function")?.trim().to_owned();
        if function.is_empty() || function.len() > 128 || function.contains(char::is_whitespace) {
            return Err(format!(
                "{}: is the name of the device's function to call",
                s.path("function")
            ));
        }
        Ok(Self {
            link,
            device,
            function,
            client: None,
        })
    }

    pub(crate) fn describe(&self) -> String {
        let device = self
            .device
            .as_deref()
            .unwrap_or("the device in each message's key");
        format!("{}, {device}, function {}", self.link.shown(), self.function)
    }

    /// Connect, trying again after a failure that passes.
    async fn connected(&mut self) -> Result<&Client, String> {
        if self.client.as_ref().is_some_and(|c| c.ended().is_some()) {
            self.client = None;
        }
        if self.client.is_none() {
            let mut failures = 0u32;
            let client = loop {
                match self.link.connect().await {
                    Ok(client) => break client,
                    Err((true, why)) => return Err(why),
                    Err((false, why)) => {
                        failures += 1;
                        if failures >= ATTEMPTS {
                            return Err(why);
                        }
                        tracing::warn!(%why, "cannot reach the NATS server; trying again");
                        let wait = Duration::from_millis(500) * 2u32.saturating_pow(failures - 1);
                        tokio::time::sleep(wait.min(Duration::from_secs(10))).await;
                    }
                }
            };
            self.client = Some(client);
        }
        self.client
            .as_ref()
            .ok_or_else(|| "not connected to the NATS server".to_owned())
    }

    /// Call the function once for each message, in order, each answered (or not) before the next.
    pub(crate) async fn send(
        &mut self,
        records: Vec<SinkRecord>,
        through: BTreeMap<i32, i64>,
    ) -> Result<SinkOutcome, String> {
        let mut rejected = Vec::new();
        for record in records {
            let params = match serde_json::from_slice::<Json>(&record.value) {
                Ok(Json::Object(params)) => params,
                _ => {
                    let why = format!(
                        "the message is not a JSON object of {}'s parameters",
                        self.function
                    );
                    rejected.push((record, why));
                    continue;
                }
            };
            let device = match (&self.device, &record.key) {
                (Some(d), _) => d.clone(),
                (None, Some(key)) if nats::proto::token_fits(key) => key.clone(),
                (None, _) => {
                    rejected.push((record, "the message's key is not a device's id".to_owned()));
                    continue;
                }
            };
            let (tenant, function, wait) = (self.link.tenant.clone(), self.function.clone(), self.link.wait);
            let client = self.connected().await?;
            if let Err(failed) = rpc::call(client, &tenant, &device, &function, params, wait).await {
                if matches!(failed, rpc::Failed::Lost(_)) {
                    self.client = None;
                }
                rejected.push((record, failed.said(&device, &tenant)));
            }
        }
        Ok(SinkOutcome {
            durable: through,
            rejected,
        })
    }

    pub(crate) async fn close(&mut self) {
        if let Some(client) = self.client.take() {
            client.close();
        }
    }
}

// ------------------------------------------------------------------------------------------- agents' tools

mod devices; // an agent's device tools, a workflow's device steps and its trigger on device events
pub use devices::{CallEnd, CallFailed, Devices, Events, Heard, Reach};

#[cfg(test)]
mod tests;
