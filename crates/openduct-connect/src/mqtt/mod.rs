// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `from: mqtt:` and `to: mqtt:` - devices and machines through an MQTT broker (3.1.1, or 5 with `version: 5`).
//!
//! Reading subscribes with QoS 1 and acknowledges each message to the MQTT broker only once it is in the topic, in a
//! persistent session: what devices sent while the pipeline was stopped is delivered when it starts again.
//! Writing publishes with QoS 1 and counts a batch as stored once the MQTT broker has acknowledged all of it.
//! Under MQTT 5, a message's properties become headers when it is read, and headers become properties when one is
//! written; a message the MQTT broker refuses with a reason code is set aside with that reason.
//!
//! ```yaml
//! from:
//!   mqtt:
//!     url: mqtts://broker.example.com:8883
//!     topics: [factory/+/temperature, factory/+/pressure]
//!     username: secret:MQTT_USER
//!     password: secret:MQTT_PASSWORD
//! ```

mod codec;
mod session;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use openduct_pipeline::Connector;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;

pub(crate) use self::codec::replay;
use self::codec::{MessageProperties, Publish, Version};
pub(crate) use self::session::MAX_PACKET as LARGEST_PACKET;
use self::session::{Command, MAX_PACKET, Options, Outbound, Progress, Received, Refusal};
use crate::settings::{Limits, Settings};
use crate::{SinkOutcome, SinkRecord, SourceBatch, SourceMessage};

const CONNECTION_SETTINGS: &[&str] = &[
    "url",
    "version",
    "client_id",
    "username",
    "password",
    "keep_alive",
    "ca",
    "client_cert",
    "client_key",
];
const SOURCE_SETTINGS: &[&str] = &["topics", "qos", "clean_session", "session_expiry"];
const SINK_SETTINGS: &[&str] = &[
    "topic",
    "qos",
    "retain",
    "content_type",
    "message_expiry",
    "response_topic",
];
/// Settings only MQTT 5 has.
const V5_SETTINGS: &[&str] = &[
    "session_expiry",
    "content_type",
    "message_expiry",
    "response_topic",
];
/// The headers a message read under MQTT 5 has for its properties, which writing turns back into them.
const CONTENT_TYPE: &str = "mqtt-content-type";
const RESPONSE_TOPIC: &str = "mqtt-response-topic";
const CORRELATION_DATA: &str = "mqtt-correlation-data";
const MESSAGE_EXPIRY: &str = "mqtt-message-expiry";
const TOPIC: &str = "mqtt-topic";
/// The most messages handed on at once.
const BATCH: usize = 1_000;
/// How long a batch written to the MQTT broker may wait for its acknowledgements.
const ACK_WAIT: Duration = Duration::from_secs(30);
/// Room for the topic and the rest of a PUBLISH around a message.
const OVERHEAD: usize = 65_545;

fn allowed(own: &[&'static str]) -> Vec<&'static str> {
    CONNECTION_SETTINGS.iter().chain(own).copied().collect()
}

#[derive(Debug, Clone)]
struct Endpoint {
    host: String,
    port: u16,
    tls: bool,
    version: Version,
}

impl Endpoint {
    fn shown(&self) -> String {
        let scheme = if self.tls { "mqtts" } else { "mqtt" };
        format!("{scheme}://{}:{}", self.host, self.port)
    }

    /// After what it reads or writes, for the log: which MQTT, when it is not the default.
    fn version(&self) -> &'static str {
        match self.version {
            Version::V311 => "",
            Version::V5 => " (MQTT 5)",
        }
    }
}

fn endpoint(url: &str, at: &str) -> Result<Endpoint, String> {
    let (scheme, rest) = url
        .split_once("://")
        .ok_or_else(|| format!("{at}: is mqtt://host:port or mqtts://host:port"))?;
    let tls = match scheme {
        "mqtt" | "tcp" => false,
        "mqtts" | "ssl" => true,
        _ => return Err(format!("{at}: starts with mqtt:// or mqtts://, not {scheme}://")),
    };
    let rest = rest.trim_end_matches('/');
    if rest.contains(['/', '@', '?', '#']) {
        return Err(format!(
            "{at}: is only mqtt://host:port; the username and password are settings of their own"
        ));
    }
    let (host, port) = match rest.rsplit_once(':') {
        Some((h, p)) => (
            h.to_owned(),
            p.parse().map_err(|_| format!("{at}: {p:?} is not a port"))?,
        ),
        None => (rest.to_owned(), if tls { 8883 } else { 1883 }),
    };
    if host.is_empty() {
        return Err(format!("{at}: names no host"));
    }
    Ok(Endpoint {
        host,
        port,
        tls,
        version: Version::V311,
    })
}

/// `version`: 3.1.1 unless 5 is asked for, and settings only MQTT 5 has refused under 3.1.1.
fn version(s: &Settings<'_>) -> Result<Version, String> {
    let version = match s.text("version")?.as_deref().map(str::trim) {
        None | Some("3.1.1" | "3" | "4") => Version::V311,
        Some("5" | "5.0") => Version::V5,
        Some(other) => {
            return Err(format!(
                "{}: is 3.1.1 (the default) or 5, not {other:?}",
                s.path("version")
            ));
        }
    };
    if version == Version::V311 {
        for name in V5_SETTINGS {
            if s.text(name)?.is_some() {
                return Err(format!("{}: is for MQTT 5 only: add version: 5", s.path(name)));
            }
        }
    }
    Ok(version)
}

/// A number of seconds MQTT 5 carries in four bytes.
fn seconds(s: &Settings<'_>, name: &str, default: Duration) -> Result<u32, String> {
    let d = s.duration(name, default)?;
    u32::try_from(d.as_secs()).map_err(|_| format!("{}: is at most 49710d", s.path(name)))
}

/// The connection settings both sides share.
fn options(
    s: &Settings<'_>,
    client_id: String,
    clean_session: bool,
    session_expiry: u32,
) -> Result<(Options, Endpoint), String> {
    let mut at = endpoint(&s.required("url")?, &s.path("url"))?;
    at.version = version(s)?;
    s.reach(&s.path("url"), &at.host, at.port)?;
    if client_id.is_empty() || client_id.len() > 256 || client_id.chars().any(char::is_control) {
        return Err(format!("{}: is 1 to 256 characters", s.path("client_id")));
    }
    let keep_alive = s.duration("keep_alive", Duration::from_secs(30))?;
    if keep_alive < Duration::from_secs(1) || keep_alive > Duration::from_secs(65_535) {
        return Err(format!("{}: is between 1s and 18h", s.path("keep_alive")));
    }
    let username = s.text("username")?;
    let password = s.text("password")?;
    if username.is_none() && password.is_some() {
        return Err(format!("{}: needs a username too", s.path("password")));
    }
    let tls = if at.tls {
        Some(Arc::new(crate::tls::config(s)?))
    } else {
        for name in ["ca", "client_cert", "client_key"] {
            if s.text(name)?.is_some() {
                return Err(format!("{}: is for mqtts:// only", s.path(name)));
            }
        }
        None
    };
    let options = Options {
        host: at.host.clone(),
        port: at.port,
        tls,
        client_id,
        username,
        password,
        keep_alive,
        clean_session,
        version: at.version,
        session_expiry,
    };
    Ok((options, at))
}

fn qos(s: &Settings<'_>) -> Result<u8, String> {
    Ok(match s.choice("qos", &["1", "0"])? {
        "0" => 0,
        _ => 1,
    })
}

async fn finish(task: Option<JoinHandle<()>>) {
    if let Some(task) = task {
        let _ = tokio::time::timeout(Duration::from_secs(5), task).await;
    }
}

// ------------------------------------------------------------------------------------------------------ source

/// A message handed on: whether it was stored, and the connection and packet id to acknowledge it with.
type Pending = (oneshot::Receiver<Result<(), String>>, u64, u16);

#[derive(Debug)]
pub struct MqttSource {
    options: Options,
    endpoint: Endpoint,
    filters: Vec<String>,
    qos: u8,
    received: Option<mpsc::Receiver<Result<Received, String>>>,
    commands: Option<mpsc::UnboundedSender<Command>>,
    task: Option<JoinHandle<()>>,
    /// Messages handed on, each to be acknowledged once it is stored.
    pending: Vec<Pending>,
    failed: Option<String>,
}

impl MqttSource {
    pub(crate) fn build(connector: &Connector, pipeline: &str, limits: Limits) -> Result<Self, String> {
        let s = Settings::new(connector, &allowed(SOURCE_SETTINGS), limits)?;
        let client_id = s
            .text("client_id")?
            .unwrap_or_else(|| format!("openduct-{pipeline}"));
        // A persistent session, so the MQTT broker keeps what arrives while the pipeline is stopped: under MQTT 5,
        // for `session_expiry` after the connection ends (a day unless said; none for a clean session).
        let clean_session = s.boolean("clean_session", false)?;
        let expiry = if clean_session {
            Duration::ZERO
        } else {
            Duration::from_secs(86_400)
        };
        let session_expiry = seconds(&s, "session_expiry", expiry)?;
        let (options, endpoint) = options(&s, client_id, clean_session, session_expiry)?;
        let filters = s.list("topics")?;
        if filters.is_empty() {
            return Err(format!(
                "{}: names at least one MQTT topic, such as sensors/+/temperature",
                s.path("topics")
            ));
        }
        if let Some(bad) = filters.iter().find(|f| !valid_filter(f)) {
            return Err(format!(
                "{}: {bad:?} is not an MQTT topic filter (+ stands for one level, # for the rest, at the end; \
                 a shared subscription is $share/<group>/<filter>)",
                s.path("topics")
            ));
        }
        Ok(Self {
            options,
            endpoint,
            filters,
            qos: qos(&s)?,
            received: None,
            commands: None,
            task: None,
            pending: Vec::new(),
            failed: None,
        })
    }

    pub(crate) fn describe(&self) -> String {
        format!(
            "{} {}{}",
            self.endpoint.shown(),
            self.filters.join(", "),
            self.endpoint.version()
        )
    }

    pub(crate) async fn start(&mut self) -> Result<(), String> {
        let (tx, rx) = mpsc::channel(10 * BATCH);
        let (commands, commands_rx) = mpsc::unbounded_channel();
        let filters = self.filters.iter().map(|f| (f.clone(), self.qos)).collect();
        self.task = Some(tokio::spawn(session::subscriber(
            self.options.clone(),
            filters,
            tx,
            commands_rx,
        )));
        self.commands = Some(commands);
        self.received = Some(rx);
        Ok(())
    }

    /// Acknowledge what the pipeline has stored since the last batch.
    async fn acknowledge(&mut self) {
        let Some(commands) = &self.commands else { return };
        for (stored, connection, pkid) in std::mem::take(&mut self.pending) {
            if let Ok(Ok(())) = stored.await {
                let _ = commands.send(Command::Ack { connection, pkid });
            }
        }
    }

    pub(crate) async fn next(&mut self) -> Result<SourceBatch, String> {
        self.acknowledge().await;
        if let Some(reason) = self.failed.take() {
            return Err(reason);
        }
        let Some(received) = self.received.as_mut() else {
            return Err("the MQTT connection was not started".to_owned());
        };
        let mut batch = Vec::new();
        match tokio::time::timeout(Duration::from_secs(1), received.recv()).await {
            Ok(Some(Ok(first))) => batch.push(first),
            Ok(Some(Err(reason))) => return Err(reason),
            Ok(None) => return Err("the MQTT connection stopped".to_owned()),
            Err(_) => return Ok(SourceBatch::default()),
        }
        while batch.len() < BATCH {
            match received.try_recv() {
                Ok(Ok(more)) => batch.push(more),
                Ok(Err(reason)) => {
                    self.failed = Some(reason);
                    break;
                }
                Err(_) => break,
            }
        }
        let mut messages = Vec::with_capacity(batch.len());
        for Received { publish, connection } in batch {
            let ack = if publish.qos == 0 {
                None
            } else {
                let (ack, stored) = oneshot::channel();
                self.pending.push((stored, connection, publish.pkid));
                Some(ack)
            };
            let headers = headers(&publish);
            messages.push(SourceMessage {
                key: Some(publish.topic.into_bytes()),
                value: Some(publish.payload.to_vec()),
                headers,
                ack,
            });
        }
        Ok(SourceBatch {
            messages,
            position: None,
        })
    }

    /// Acknowledge what is stored and disconnect, so the MQTT broker does not send it again.
    pub(crate) async fn stop(&mut self) {
        self.acknowledge().await;
        if let Some(commands) = self.commands.take() {
            let _ = commands.send(Command::Stop);
        }
        // Messages still on their way are not acknowledged; the MQTT broker sends them again next time.
        self.received = None;
        finish(self.task.take()).await;
    }
}

/// A message's headers: its MQTT topic, then under MQTT 5 its properties - each that it has, then its user
/// properties by their own names, in the order sent.
fn headers(publish: &Publish) -> Vec<(String, Vec<u8>)> {
    let p = &publish.properties;
    let mut out = vec![(TOPIC.to_owned(), publish.topic.clone().into_bytes())];
    if let Some(content_type) = &p.content_type {
        out.push((CONTENT_TYPE.to_owned(), content_type.clone().into_bytes()));
    }
    if let Some(topic) = &p.response_topic {
        out.push((RESPONSE_TOPIC.to_owned(), topic.clone().into_bytes()));
    }
    if let Some(data) = &p.correlation_data {
        out.push((CORRELATION_DATA.to_owned(), data.to_vec()));
    }
    if let Some(expiry) = p.expiry {
        out.push((MESSAGE_EXPIRY.to_owned(), expiry.to_string().into_bytes()));
    }
    out.extend(p.user.iter().map(|(k, v)| (k.clone(), v.clone().into_bytes())));
    out
}

/// Whether `filter` is an MQTT topic filter: `+` a whole level, `#` only as the last; or a shared subscription,
/// `$share/<group>/<filter>`, the group a name with none of `/`, `+` and `#`.
fn valid_filter(filter: &str) -> bool {
    if filter.is_empty() || filter.len() > 65_535 || filter.contains('\0') {
        return false;
    }
    if let Some(shared) = filter.strip_prefix("$share/") {
        return match shared.split_once('/') {
            Some((group, rest)) => !group.is_empty() && !group.contains(['+', '#']) && valid_filter(rest),
            None => false,
        };
    }
    let levels: Vec<&str> = filter.split('/').collect();
    let last = levels.len() - 1;
    levels.iter().enumerate().all(|(i, level)| match *level {
        "+" => true,
        "#" => i == last,
        other => !other.contains(['+', '#']),
    })
}

// ------------------------------------------------------------------------------------------------------ sink

#[derive(Debug)]
pub(crate) struct MqttSink {
    options: Options,
    endpoint: Endpoint,
    topic: String,
    qos: u8,
    retain: bool,
    /// MQTT 5: the properties every message gets, unless its headers give its own.
    defaults: MessageProperties,
    requests: Option<mpsc::Sender<Outbound>>,
    progress: Option<watch::Receiver<Progress>>,
    refusals: Option<mpsc::UnboundedReceiver<Refusal>>,
    task: Option<JoinHandle<()>>,
    sent: u64,
}

impl MqttSink {
    pub(crate) fn build(connector: &Connector, pipeline: &str, limits: Limits) -> Result<Self, String> {
        let s = Settings::new(connector, &allowed(SINK_SETTINGS), limits)?;
        // Each copy of a pipeline has a connection of its own: an MQTT broker lets only one use a client id.
        let client_id = match s.text("client_id")? {
            Some(id) => id,
            None => format!("openduct-{pipeline}-{}", unique()),
        };
        let (options, endpoint) = options(&s, client_id, true, 0)?;
        let topic = s.required("topic")?;
        if topic.replace("{key}", "x").contains(['+', '#', '\0']) || topic.len() > 65_535 {
            return Err(format!(
                "{}: a topic messages are published to has no + or #",
                s.path("topic")
            ));
        }
        let response_topic = s.text("response_topic")?;
        if let Some(t) = &response_topic
            && (t.is_empty() || t.contains(['+', '#', '\0']) || t.len() > 65_535)
        {
            return Err(format!(
                "{}: is an MQTT topic to answer to, with no + or #",
                s.path("response_topic")
            ));
        }
        let message_expiry = match s.text("message_expiry")? {
            Some(_) => Some(seconds(&s, "message_expiry", Duration::ZERO)?),
            None => None,
        };
        let defaults = MessageProperties {
            content_type: s.text("content_type")?,
            response_topic,
            expiry: message_expiry,
            ..MessageProperties::default()
        };
        Ok(Self {
            options,
            endpoint,
            topic,
            qos: qos(&s)?,
            retain: s.boolean("retain", false)?,
            defaults,
            requests: None,
            progress: None,
            refusals: None,
            task: None,
            sent: 0,
        })
    }

    pub(crate) fn describe(&self) -> String {
        format!(
            "{} {}{}",
            self.endpoint.shown(),
            self.topic,
            self.endpoint.version()
        )
    }

    fn connected(&mut self) -> (mpsc::Sender<Outbound>, watch::Receiver<Progress>) {
        if let (Some(requests), Some(progress)) = (&self.requests, &self.progress) {
            return (requests.clone(), progress.clone());
        }
        let (requests, requests_rx) = mpsc::channel(2 * BATCH);
        let (tx, progress) = watch::channel(Progress::default());
        let (refusals_tx, refusals) = mpsc::unbounded_channel();
        self.task = Some(tokio::spawn(session::publisher(
            self.options.clone(),
            requests_rx,
            tx,
            refusals_tx,
        )));
        self.requests = Some(requests.clone());
        self.progress = Some(progress.clone());
        self.refusals = Some(refusals);
        self.sent = 0;
        (requests, progress)
    }

    /// MQTT 5's properties for a message: its headers as user properties, but for those that name a property
    /// (`mqtt-content-type`, `mqtt-response-topic`, `mqtt-correlation-data`, `mqtt-message-expiry`), which set it,
    /// and `mqtt-topic`, which says where it was read from and is not sent. Settings give what headers do not.
    fn properties_for(&self, record: &SinkRecord) -> Result<MessageProperties, String> {
        let mut p = self.defaults.clone();
        if self.endpoint.version == Version::V311 {
            return Ok(p);
        }
        for (name, value) in &record.headers {
            let text = || {
                String::from_utf8(value.clone()).map_err(|_| {
                    format!("the header {name:?} is not UTF-8 text, which an MQTT 5 property must be")
                })
            };
            match name.as_str() {
                TOPIC => {}
                CONTENT_TYPE => p.content_type = Some(text()?),
                RESPONSE_TOPIC => {
                    let topic = text()?;
                    if topic.is_empty() || topic.contains(['+', '#']) {
                        return Err(format!(
                            "the header {RESPONSE_TOPIC} is not an MQTT topic to answer to: {topic:?}"
                        ));
                    }
                    p.response_topic = Some(topic);
                }
                CORRELATION_DATA => p.correlation_data = Some(Bytes::copy_from_slice(value)),
                MESSAGE_EXPIRY => {
                    let seconds = text()?.trim().parse::<u32>().map_err(|_| {
                        format!("the header {MESSAGE_EXPIRY} is not a whole number of seconds")
                    })?;
                    p.expiry = Some(seconds);
                }
                _ => p.user.push((name.clone(), text()?)),
            }
        }
        Ok(p)
    }

    /// The topic a message goes to, or why it cannot go.
    fn topic_for(&self, record: &SinkRecord) -> Result<String, String> {
        if !self.topic.contains("{key}") {
            return Ok(self.topic.clone());
        }
        let key = record
            .key
            .as_deref()
            .ok_or("the message has no key for {key} in the MQTT topic")?;
        let topic = self.topic.replace("{key}", key);
        if topic.contains(['+', '#', '\0']) {
            return Err(format!("{topic:?} is not an MQTT topic: it has a + or #"));
        }
        if topic.len() > 65_535 {
            return Err("the MQTT topic is longer than 65,535 bytes".to_owned());
        }
        Ok(topic)
    }

    pub(crate) async fn send(
        &mut self,
        records: Vec<SinkRecord>,
        through: BTreeMap<i32, i64>,
    ) -> Result<SinkOutcome, String> {
        let (requests, mut progress) = self.connected();
        let failed = |progress: &watch::Receiver<Progress>| {
            progress
                .borrow()
                .failed
                .clone()
                .unwrap_or_else(|| "the MQTT connection stopped".to_owned())
        };
        let mut rejected = Vec::new();
        // What was sent of this batch, by number, to give back any the MQTT broker refuses.
        let mut sent: BTreeMap<u64, (SinkRecord, Bytes)> = BTreeMap::new();
        for mut record in records {
            if record.value.len() > MAX_PACKET - OVERHEAD {
                rejected.push((
                    record,
                    "the message is larger than the 16 MiB MQTT takes here".to_owned(),
                ));
                continue;
            }
            let ready = self
                .topic_for(&record)
                .and_then(|topic| Ok((topic, self.properties_for(&record)?)));
            match ready {
                Ok((topic, properties)) => {
                    let payload = Bytes::from(std::mem::take(&mut record.value));
                    let publish = Publish {
                        topic,
                        payload: payload.clone(),
                        qos: self.qos,
                        retain: self.retain,
                        dup: false,
                        pkid: 0,
                        properties,
                    };
                    let seq = self.sent;
                    if requests.send(Outbound::Publish { seq, publish }).await.is_err() {
                        return Err(failed(&progress));
                    }
                    sent.insert(seq, (record, payload));
                    self.sent += 1;
                }
                Err(reason) => rejected.push((record, reason)),
            }
        }
        let wanted = self.sent;
        let delivered = tokio::time::timeout(
            ACK_WAIT,
            progress.wait_for(|p| p.acked >= wanted || p.failed.is_some()),
        )
        .await
        .map_err(|_| "the MQTT broker did not acknowledge the messages within 30 seconds".to_owned())?
        .map(|p| p.failed.is_none())
        .unwrap_or(false);
        if !delivered {
            return Err(failed(&progress));
        }
        // Each refusal was reported before its message was counted as done, so all of this batch's are here.
        if let Some(refusals) = self.refusals.as_mut() {
            while let Ok((seq, why)) = refusals.try_recv() {
                if let Some((mut record, payload)) = sent.remove(&seq) {
                    record.value = payload.to_vec();
                    rejected.push((record, why));
                }
            }
        }
        Ok(SinkOutcome {
            durable: through,
            rejected,
        })
    }

    pub(crate) async fn close(&mut self) {
        self.progress = None;
        self.refusals = None;
        if let Some(requests) = self.requests.take() {
            let _ = requests.send(Outbound::Stop).await;
        }
        finish(self.task.take()).await;
    }
}

/// A short text that differs between processes and runs.
fn unique() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or_default();
    format!("{:x}{nanos:x}", std::process::id())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn an_mqtt_url_is_host_and_port_only() {
        let at = endpoint("mqtts://broker.example.com", "url").unwrap();
        assert_eq!(
            (at.host.as_str(), at.port, at.tls),
            ("broker.example.com", 8883, true)
        );
        assert_eq!(endpoint("mqtt://10.0.0.5:1884/", "url").unwrap().port, 1884);
        assert!(endpoint("http://broker", "url").is_err());
        assert!(
            endpoint("mqtt://user:pw@broker:1883", "url")
                .unwrap_err()
                .contains("settings of their own")
        );
        assert!(endpoint("mqtt://:1883", "url").is_err());
        assert!(endpoint("mqtt://broker:99999", "url").is_err());
    }

    #[test]
    fn topic_filters_follow_the_standard() {
        for good in [
            "a/b",
            "a/+/c",
            "#",
            "a/#",
            "+",
            "+/+",
            "/a",
            "$share/line-1/plant/+/state",
            "$share/g/#",
        ] {
            assert!(valid_filter(good), "{good}");
        }
        for bad in [
            "",
            "a/#/c",
            "a#",
            "a/b+",
            "a/+b/c",
            "a\0b",
            "$share/g",
            "$share//a",
            "$share/g+/a",
            "$share/g/a/#/b",
        ] {
            assert!(!valid_filter(bad), "{bad:?}");
        }
    }

    fn connector(settings: &[(&str, &str)]) -> Connector {
        Connector {
            language: "cel".to_owned(),
            kind: "mqtt".into(),
            path: "to.mqtt".into(),
            settings: settings
                .iter()
                .map(|(k, v)| ((*k).to_owned(), openduct_pipeline::Setting::Text((*v).to_owned())))
                .collect(),
        }
    }

    fn record(headers: &[(&str, &[u8])]) -> SinkRecord {
        SinkRecord {
            key: None,
            value: b"{}".to_vec(),
            headers: headers
                .iter()
                .map(|(k, v)| ((*k).to_owned(), v.to_vec()))
                .collect(),
            partition: 0,
            offset: 0,
        }
    }

    #[test]
    fn mqtt_5_is_asked_for_and_its_settings_are_refused_under_3_1_1() {
        let limits = || Limits::check(true);
        let v5 = MqttSink::build(
            &connector(&[("url", "mqtt://b"), ("topic", "t"), ("version", "5")]),
            "p",
            limits(),
        )
        .unwrap();
        assert!(v5.describe().ends_with("(MQTT 5)"));
        let err = MqttSink::build(
            &connector(&[
                ("url", "mqtt://b"),
                ("topic", "t"),
                ("content_type", "text/plain"),
            ]),
            "p",
            limits(),
        )
        .unwrap_err();
        assert_eq!(err, "to.mqtt.content_type: is for MQTT 5 only: add version: 5");
        let err = MqttSink::build(
            &connector(&[("url", "mqtt://b"), ("topic", "t"), ("version", "6")]),
            "p",
            limits(),
        )
        .unwrap_err();
        assert!(err.contains("is 3.1.1 (the default) or 5"), "{err}");
        let err = MqttSink::build(
            &connector(&[
                ("url", "mqtt://b"),
                ("topic", "t"),
                ("version", "5"),
                ("response_topic", "a/+"),
            ]),
            "p",
            limits(),
        )
        .unwrap_err();
        assert!(err.contains("with no + or #"), "{err}");
    }

    #[test]
    fn headers_become_mqtt_5_properties_and_back() {
        let sink = MqttSink::build(
            &connector(&[
                ("url", "mqtt://b"),
                ("topic", "t"),
                ("version", "5"),
                ("content_type", "application/json"),
                ("message_expiry", "1m"),
            ]),
            "p",
            Limits::check(true),
        )
        .unwrap();
        let p = sink
            .properties_for(&record(&[
                (TOPIC, b"came/from"),
                (RESPONSE_TOPIC, b"replies/1"),
                (CORRELATION_DATA, &[0, 255]),
                ("site", b"north"),
                (CONTENT_TYPE, b"text/csv"),
            ]))
            .unwrap();
        assert_eq!(
            p.content_type.as_deref(),
            Some("text/csv"),
            "a header wins over the setting"
        );
        assert_eq!(p.expiry, Some(60));
        assert_eq!(p.response_topic.as_deref(), Some("replies/1"));
        assert_eq!(p.correlation_data.as_deref(), Some(&[0u8, 255][..]));
        assert_eq!(p.user, vec![("site".to_owned(), "north".to_owned())]);
        // A header that is not text cannot be a user property; an expiry that is not a number is refused.
        assert!(
            sink.properties_for(&record(&[("raw", &[0xff])]))
                .unwrap_err()
                .contains("not UTF-8")
        );
        assert!(
            sink.properties_for(&record(&[(MESSAGE_EXPIRY, b"soon")]))
                .is_err()
        );
        // Read back, the same properties are headers again.
        let read = Publish {
            topic: "t".to_owned(),
            payload: Bytes::new(),
            qos: 1,
            retain: false,
            dup: false,
            pkid: 1,
            properties: p,
        };
        let names: Vec<String> = headers(&read).into_iter().map(|(k, _)| k).collect();
        assert_eq!(
            names,
            [
                TOPIC,
                CONTENT_TYPE,
                RESPONSE_TOPIC,
                CORRELATION_DATA,
                MESSAGE_EXPIRY,
                "site"
            ]
        );
    }
}
