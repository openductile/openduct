// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `from: ros2:` and `to: ros2:` - ROS 2 topics, through rosbridge: its protocol (version 2), JSON over a
//! WebSocket, to the `rosbridge_server` running beside the robot's nodes. Nothing of ROS is needed to build or run
//! OpenDuct; rosbridge turns each message into JSON with the fields of its ROS type, and back.
//!
//! ```yaml
//! from:
//!   ros2:
//!     url: ws://robot-7:9090
//!     topics:
//!       /battery_state: sensor_msgs/msg/BatteryState
//!       /odom: nav_msgs/msg/Odometry
//!     throttle: 500ms
//! ```
//!
//! Why rosbridge, and not ROS 2's own middleware (DDS, or Zenoh): see `docs/connectors/ros2.md`.

mod socket;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use openduct_pipeline::Connector;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use self::socket::{Address, Message, Reader, Writer};
use crate::settings::{Limits, Settings};
use crate::web::ATTEMPTS;
use crate::{SinkOutcome, SinkRecord, SourceBatch, SourceMessage};

const SOURCE_SETTINGS: &[&str] = &[
    "url",
    "topics",
    "throttle",
    "max_message",
    "timeout",
    "ca",
    "client_cert",
    "client_key",
];
const SINK_SETTINGS: &[&str] = &[
    "url",
    "topic",
    "type",
    "timeout",
    "ca",
    "client_cert",
    "client_key",
];
/// The most messages in one batch.
const BATCH: usize = 256;
/// How long one read waits before handing back an empty batch, so a stop is not held up.
const POLL: Duration = Duration::from_secs(1);
/// The most topics one source subscribes to.
const MAX_TOPICS: usize = 100;
/// Messages waiting to be handed on: past this, reading the connection waits.
const QUEUE: usize = 1_024;

/// rosbridge's address and how to reach it, as both sides read them.
#[derive(Debug, Clone)]
struct Bridge {
    address: Address,
    tls: Option<Arc<rustls::ClientConfig>>,
    wait: Duration,
}

impl Bridge {
    fn read(s: &Settings<'_>) -> Result<Self, String> {
        let at = s.path("url");
        let url = s.required("url")?;
        let address = Address::parse(&url).ok_or_else(|| {
            format!("{at}: is rosbridge's address, ws://robot:9090 (or wss:// with TLS), not {url:?}")
        })?;
        s.reach(&at, address.bare_host(), address.port)?;
        let tls = if address.tls {
            Some(Arc::new(crate::tls::config(s)?))
        } else {
            if let Some(name) = ["ca", "client_cert", "client_key"]
                .into_iter()
                .find(|n| s.text(n).ok().flatten().is_some())
            {
                return Err(format!("{}: is for TLS: url: wss://...", s.path(name)));
            }
            None
        };
        let wait = s.duration("timeout", Duration::from_secs(10))?;
        if wait < Duration::from_secs(1) || wait > Duration::from_secs(120) {
            return Err(format!("{}: is between 1s and 2m", s.path("timeout")));
        }
        Ok(Self { address, tls, wait })
    }

    async fn connect(&self, max: usize) -> Result<(Reader, Arc<Writer>), (bool, String)> {
        socket::connect(&self.address, self.tls.as_ref(), max, self.wait).await
    }
}

/// A ROS 2 topic name: `/odom`, `/robot_7/battery_state`, or one relative to rosbridge's namespace.
fn topic_name(text: &str, at: &str) -> Result<String, String> {
    let t = text.trim();
    let body = t.strip_prefix('/').or_else(|| t.strip_prefix("~/")).unwrap_or(t);
    let fine = !body.is_empty()
        && t.len() <= 256
        && !body.ends_with('/')
        && body.split('/').all(|part| {
            part.chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        });
    if fine {
        Ok(t.to_owned())
    } else {
        Err(format!(
            "{at}: {t:?} is not a ROS 2 topic name, such as /odom or /robot_7/battery_state"
        ))
    }
}

/// A ROS 2 message type: `sensor_msgs/msg/BatteryState` (or `sensor_msgs/BatteryState`).
fn type_name(text: &str, at: &str) -> Result<String, String> {
    let t = text.trim();
    let parts: Vec<&str> = t.split('/').collect();
    let word = |w: &&str| {
        w.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && w.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    };
    let fine = match parts.as_slice() {
        [package, name] => word(package) && word(name),
        [package, "msg", name] => word(package) && word(name),
        _ => false,
    };
    if fine {
        Ok(t.to_owned())
    } else {
        Err(format!(
            "{at}: {t:?} is not a ROS 2 message type, such as std_msgs/msg/String"
        ))
    }
}

/// What the connection's reader hands on.
#[derive(Debug)]
enum Event {
    /// A message on a topic: the topic, and the message as JSON.
    Message { topic: String, value: String },
    /// A message longer than `max_message`, read past.
    Dropped(usize),
    /// The server said something went wrong, with a `status` message at level error: the id of the operation it
    /// names, and what it said. rosbridge for ROS 2 sends none (it logs failures on its side); the protocol's first
    /// description had servers send them, and a server that does is heard.
    Error { id: Option<String>, said: String },
}

/// One message from rosbridge, as an event; `None` for what is not one.
fn event(text: &str) -> Option<Event> {
    let mut op: serde_json::Map<String, serde_json::Value> = serde_json::from_str(text).ok()?;
    match op.get("op").and_then(|o| o.as_str()) {
        Some("publish") => {
            let topic = op.get("topic")?.as_str()?.to_owned();
            let msg = op.remove("msg")?;
            Some(Event::Message {
                topic,
                value: msg.to_string(),
            })
        }
        Some("status") if op.get("level").and_then(|l| l.as_str()) == Some("error") => Some(Event::Error {
            id: op.get("id").and_then(|i| i.as_str()).map(str::to_owned),
            said: clean(op.get("msg").and_then(|m| m.as_str()).unwrap_or("an error")),
        }),
        _ => None,
    }
}

/// What rosbridge said, fit for a log line: control characters gone, at most 300 characters.
fn clean(text: &str) -> String {
    let mut s: String = text
        .chars()
        .take(300)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if text.chars().count() > 300 {
        s.push_str("...");
    }
    s
}

/// Read the connection until it ends, handing each event on; its end, as an error, last.
fn spawn_reader(mut reader: Reader, tx: mpsc::Sender<Result<Event, String>>) -> JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            let event = match reader.next().await {
                Ok(Message::Text(text)) => match event(&text) {
                    Some(e) => Ok(e),
                    None => continue,
                },
                Ok(Message::Dropped(n)) => Ok(Event::Dropped(n)),
                Err(reason) => Err(reason),
            };
            let end = event.is_err();
            if tx.send(event).await.is_err() || end {
                return;
            }
        }
    })
}

// ---------------------------------------------------------------------------------------------------- source

#[derive(Debug)]
struct Link {
    events: mpsc::Receiver<Result<Event, String>>,
    writer: Arc<Writer>,
    task: JoinHandle<()>,
}

#[derive(Debug)]
pub struct Ros2Source {
    bridge: Bridge,
    /// Topic and type, in the order given.
    topics: Vec<(String, String)>,
    throttle: Option<Duration>,
    max: usize,
    link: Option<Link>,
    failures: u32,
    /// A subscription the server refused, said once the messages before it are handed on.
    refused: Option<String>,
}

impl Ros2Source {
    pub(crate) fn build(connector: &Connector, limits: Limits) -> Result<Self, String> {
        let s = Settings::new(connector, SOURCE_SETTINGS, limits)?;
        let bridge = Bridge::read(&s)?;
        let at = s.path("topics");
        let mut topics = Vec::new();
        for (topic, kind) in s.pairs("topics")? {
            let topic = topic_name(&topic, &at)?;
            let kind = type_name(&kind, &format!("{at}.{topic}"))?;
            topics.push((topic, kind));
        }
        if topics.is_empty() {
            return Err(format!(
                "{at}: names the topics to read, each with its type, such as /battery_state: \
                 sensor_msgs/msg/BatteryState"
            ));
        }
        if topics.len() > MAX_TOPICS {
            return Err(format!("{at}: names at most {MAX_TOPICS} topics"));
        }
        let throttle = s
            .text("throttle")?
            .map(|_| s.duration("throttle", Duration::ZERO))
            .transpose()?;
        if throttle.is_some_and(|t| t > Duration::from_secs(3_600)) {
            return Err(format!("{}: is at most 1h", s.path("throttle")));
        }
        let max = s.number("max_message", 4 * 1024 * 1024, 1_024..=64 * 1024 * 1024)?;
        Ok(Self {
            bridge,
            topics,
            throttle,
            max: usize::try_from(max).unwrap_or(4 * 1024 * 1024),
            link: None,
            failures: 0,
            refused: None,
        })
    }

    pub(crate) fn describe(&self) -> String {
        let topics: Vec<&str> = self.topics.iter().map(|(t, _)| t.as_str()).collect();
        format!("{}, topics {}", self.bridge.address.shown(), topics.join(", "))
    }

    fn subscribe_id(topic: &str) -> String {
        format!("openduct:subscribe:{topic}")
    }

    /// Connect and subscribe to every topic.
    async fn connect(&self) -> Result<Link, (bool, String)> {
        let (reader, writer) = self.bridge.connect(self.max).await?;
        for (topic, kind) in &self.topics {
            let mut op = serde_json::json!({
                "op": "subscribe",
                "id": Self::subscribe_id(topic),
                "topic": topic,
                "type": kind,
            });
            if let (Some(t), Some(fields)) = (self.throttle, op.as_object_mut()) {
                // The least time between two messages, in milliseconds.
                fields.insert(
                    "throttle_rate".to_owned(),
                    serde_json::Value::from(u64::try_from(t.as_millis()).unwrap_or(u64::MAX)),
                );
            }
            writer.send(&op.to_string()).await.map_err(|e| (false, e))?;
        }
        let (tx, events) = mpsc::channel(QUEUE);
        let task = spawn_reader(reader, tx);
        Ok(Link { events, writer, task })
    }

    /// Connect: rosbridge not answering stops the pipeline at once, with the reason.
    pub(crate) async fn start(&mut self) -> Result<(), String> {
        self.link = Some(self.connect().await.map_err(|(_, reason)| reason)?);
        Ok(())
    }

    /// The messages that have arrived, waiting up to a second for the first.
    pub(crate) async fn next(&mut self) -> Result<SourceBatch, String> {
        if let Some(reason) = self.refused.take() {
            return Err(reason);
        }
        let Some(link) = self.link.as_mut() else {
            return self.reconnect().await;
        };
        let first = match tokio::time::timeout(POLL, link.events.recv()).await {
            Err(_) => return Ok(SourceBatch::default()),
            Ok(None) => Err("the connection to rosbridge ended".to_owned()),
            Ok(Some(event)) => event,
        };
        let mut events = vec![first];
        while events.len() < BATCH {
            match link.events.try_recv() {
                Ok(event) => events.push(event),
                Err(_) => break,
            }
        }
        let mut messages = Vec::new();
        for event in events {
            match event {
                Ok(Event::Message { topic, value }) => {
                    let Some((_, kind)) = self.topics.iter().find(|(t, _)| *t == topic) else {
                        continue;
                    };
                    messages.push(SourceMessage {
                        key: Some(topic.clone().into_bytes()),
                        value: Some(value.into_bytes()),
                        headers: vec![
                            ("ros2-topic".to_owned(), topic.into_bytes()),
                            ("ros2-type".to_owned(), kind.clone().into_bytes()),
                        ],
                        ack: None,
                    });
                }
                Ok(Event::Dropped(n)) => {
                    tracing::warn!(bytes = n, "a ROS 2 message longer than max_message was dropped");
                }
                Ok(Event::Error { id, said }) => {
                    match id.as_deref().and_then(|i| i.strip_prefix("openduct:subscribe:")) {
                        Some(topic) => {
                            self.refused =
                                Some(format!("rosbridge refused the subscription to {topic}: {said}"));
                            break;
                        }
                        None => tracing::warn!(%said, "rosbridge reported an error"),
                    }
                }
                Err(reason) => {
                    tracing::warn!(%reason, "the connection to rosbridge was lost; connecting again");
                    if let Some(link) = self.link.take() {
                        link.task.abort();
                    }
                    self.failures += 1;
                    if self.failures >= ATTEMPTS {
                        return Err(reason);
                    }
                    break;
                }
            }
        }
        Ok(SourceBatch {
            messages,
            position: None,
        })
    }

    /// Connect again after the connection was lost, waiting longer each time it fails.
    async fn reconnect(&mut self) -> Result<SourceBatch, String> {
        let wait = Duration::from_millis(500) * 2u32.saturating_pow(self.failures.saturating_sub(1));
        tokio::time::sleep(wait.min(Duration::from_secs(10))).await;
        match self.connect().await {
            Ok(link) => {
                self.link = Some(link);
                self.failures = 0;
            }
            Err((true, reason)) => return Err(reason),
            Err((false, reason)) => {
                self.failures += 1;
                if self.failures >= ATTEMPTS {
                    return Err(reason);
                }
            }
        }
        Ok(SourceBatch::default())
    }

    pub(crate) async fn stop(&mut self) {
        if let Some(link) = self.link.take() {
            link.writer.close().await;
            link.task.abort();
        }
    }
}

// ------------------------------------------------------------------------------------------------------ sink

#[derive(Debug)]
pub(crate) struct Ros2Sink {
    bridge: Bridge,
    topic: String,
    kind: String,
    link: Option<Link>,
}

impl Ros2Sink {
    pub(crate) fn build(connector: &Connector, limits: Limits) -> Result<Self, String> {
        let s = Settings::new(connector, SINK_SETTINGS, limits)?;
        let bridge = Bridge::read(&s)?;
        let topic = topic_name(&s.required("topic")?, &s.path("topic"))?;
        let kind = type_name(
            &s.text("type")?.ok_or_else(|| {
                format!(
                    "{}: is required: the topic's message type, such as geometry_msgs/msg/Twist",
                    s.path("type")
                )
            })?,
            &s.path("type"),
        )?;
        Ok(Self {
            bridge,
            topic,
            kind,
            link: None,
        })
    }

    pub(crate) fn describe(&self) -> String {
        format!(
            "{}, topic {} ({})",
            self.bridge.address.shown(),
            self.topic,
            self.kind
        )
    }

    fn advertise_id(&self) -> String {
        format!("openduct:advertise:{}", self.topic)
    }

    /// Connect and advertise the topic, asking again after a failure that passes.
    async fn connect(&self) -> Result<Link, String> {
        let mut failures = 0u32;
        loop {
            let attempt = async {
                let (reader, writer) = self.bridge.connect(64 * 1024).await?;
                let op = serde_json::json!({
                    "op": "advertise",
                    "id": self.advertise_id(),
                    "topic": self.topic,
                    "type": self.kind,
                });
                writer.send(&op.to_string()).await.map_err(|e| (false, e))?;
                let (tx, events) = mpsc::channel(QUEUE);
                let task = spawn_reader(reader, tx);
                Ok::<_, (bool, String)>(Link { events, writer, task })
            };
            match attempt.await {
                Ok(link) => return Ok(link),
                Err((true, reason)) => return Err(reason),
                Err((false, reason)) => {
                    failures += 1;
                    if failures >= ATTEMPTS {
                        return Err(reason);
                    }
                    tracing::warn!(%reason, "cannot reach rosbridge; trying again");
                    let wait = Duration::from_millis(500) * 2u32.saturating_pow(failures - 1);
                    tokio::time::sleep(wait.min(Duration::from_secs(10))).await;
                }
            }
        }
    }

    /// What rosbridge has said since last asked: an advertisement it refused stops the pipeline; other errors are
    /// logged; a lost connection is opened again.
    fn heard(&mut self) -> Result<(), String> {
        let advertise = self.advertise_id();
        let Some(link) = self.link.as_mut() else {
            return Ok(());
        };
        let mut lost = false;
        while let Ok(event) = link.events.try_recv() {
            match event {
                Ok(Event::Error { id: Some(id), said }) if id == advertise => {
                    return Err(format!(
                        "rosbridge refused to advertise {} as {}: {said}",
                        self.topic, self.kind
                    ));
                }
                Ok(Event::Error { said, .. }) => {
                    tracing::warn!(%said, topic = %self.topic, "rosbridge reported an error")
                }
                Ok(Event::Message { .. } | Event::Dropped(_)) => {}
                Err(reason) => {
                    tracing::warn!(%reason, "the connection to rosbridge was lost; connecting again");
                    lost = true;
                    break;
                }
            }
        }
        if lost && let Some(link) = self.link.take() {
            link.task.abort();
        }
        Ok(())
    }

    pub(crate) async fn send(
        &mut self,
        records: Vec<SinkRecord>,
        through: BTreeMap<i32, i64>,
    ) -> Result<SinkOutcome, String> {
        self.heard()?;
        let mut rejected = Vec::new();
        for record in records {
            let msg = match serde_json::from_slice::<serde_json::Value>(&record.value) {
                Ok(msg @ serde_json::Value::Object(_)) => msg,
                _ => {
                    let reason = format!(
                        "the message is not a JSON object with the fields of {}",
                        self.kind
                    );
                    rejected.push((record, reason));
                    continue;
                }
            };
            let op = serde_json::json!({ "op": "publish", "topic": self.topic, "msg": msg }).to_string();
            // A connection lost while writing is made again, and the message written on the new one.
            let mut tries = 0;
            loop {
                if self.link.is_none() {
                    self.link = Some(self.connect().await?);
                }
                let Some(link) = self.link.as_ref() else {
                    return Err("not connected to rosbridge".to_owned());
                };
                let wait = self.bridge.wait;
                let reason = match tokio::time::timeout(wait, link.writer.send(&op)).await {
                    Ok(Ok(())) => break,
                    Ok(Err(reason)) => reason,
                    Err(_) => format!("rosbridge took nothing for {wait:?}"),
                };
                if let Some(link) = self.link.take() {
                    link.task.abort();
                }
                tries += 1;
                if tries >= 2 {
                    return Err(reason);
                }
                tracing::warn!(%reason, "the connection to rosbridge was lost; connecting again");
            }
        }
        Ok(SinkOutcome {
            durable: through,
            rejected,
        })
    }

    pub(crate) async fn close(&mut self) {
        if let Some(link) = self.link.take() {
            let op = serde_json::json!({ "op": "unadvertise", "topic": self.topic });
            let _ = link.writer.send(&op.to_string()).await;
            link.writer.close().await;
            link.task.abort();
        }
    }
}

/// The hostile-input tests' door (see `crate::hostile`): `bytes` as what rosbridge sends - WebSocket frames, and
/// the rosbridge messages in them.
pub(crate) fn replay(bytes: &[u8]) {
    let _ = event(&String::from_utf8_lossy(bytes));
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
        return;
    };
    runtime.block_on(async {
        let mut reader = socket::reader_over(bytes, 512);
        for _ in 0..64 {
            match reader.next().await {
                Ok(Message::Text(text)) => {
                    let _ = event(&text);
                }
                Ok(Message::Dropped(_)) => {}
                Err(_) => break,
            }
        }
    });
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use openduct_pipeline::Setting;

    fn connector(side: &str, settings: Vec<(&str, Setting)>) -> Connector {
        Connector {
            language: "cel".to_owned(),
            kind: "ros2".into(),
            path: format!("{side}.ros2"),
            settings: settings.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
        }
    }

    fn text(t: &str) -> Setting {
        Setting::Text(t.to_owned())
    }

    fn map(items: &[(&str, &str)]) -> Setting {
        Setting::Map(items.iter().map(|(k, v)| ((*k).to_owned(), text(v))).collect())
    }

    #[test]
    fn settings_say_what_is_wrong() {
        let source = |settings| Ros2Source::build(&connector("from", settings), Limits::check(true));
        let ok = source(vec![
            ("url", text("ws://robot-7:9090")),
            (
                "topics",
                map(&[
                    ("/battery_state", "sensor_msgs/msg/BatteryState"),
                    ("/odom", "nav_msgs/Odometry"),
                ]),
            ),
            ("throttle", text("500ms")),
        ])
        .unwrap();
        assert_eq!(ok.describe(), "ws://robot-7:9090, topics /battery_state, /odom");
        assert_eq!(ok.throttle, Some(Duration::from_millis(500)));
        for (settings, wanted) in [
            (
                vec![("url", text("http://robot:9090"))],
                "from.ros2.url: is rosbridge's address",
            ),
            (
                vec![("url", text("ws://robot"))],
                "from.ros2.topics: names the topics to read",
            ),
            (
                vec![
                    ("url", text("ws://robot")),
                    ("topics", map(&[("odom/", "nav_msgs/msg/Odometry")])),
                ],
                "is not a ROS 2 topic name",
            ),
            (
                vec![
                    ("url", text("ws://robot")),
                    ("topics", map(&[("/odom", "Odometry")])),
                ],
                "is not a ROS 2 message type",
            ),
            (
                vec![
                    ("url", text("ws://robot")),
                    ("ca", text("x")),
                    ("topics", map(&[("/odom", "nav_msgs/msg/Odometry")])),
                ],
                "from.ros2.ca: is for TLS",
            ),
            (
                vec![("url", text("ws://robot")), ("topic", text("/odom"))],
                "did you mean",
            ),
        ] {
            let err = source(settings).unwrap_err();
            assert!(err.contains(wanted), "{err}");
        }
        let sink = Ros2Sink::build(
            &connector(
                "to",
                vec![
                    ("url", text("ws://robot")),
                    ("topic", text("/cmd_vel")),
                    ("type", text("geometry_msgs/msg/Twist")),
                ],
            ),
            Limits::check(true),
        )
        .unwrap();
        assert_eq!(
            sink.describe(),
            "ws://robot:9090, topic /cmd_vel (geometry_msgs/msg/Twist)"
        );
        let err = Ros2Sink::build(
            &connector(
                "to",
                vec![("url", text("ws://robot")), ("topic", text("/cmd_vel"))],
            ),
            Limits::check(true),
        )
        .unwrap_err();
        assert!(err.contains("to.ros2.type: is required"), "{err}");
    }

    #[test]
    fn rosbridge_messages_are_read_as_events() {
        match event(r#"{"op":"publish","topic":"/odom","msg":{"pose":{"x":1.5,"a":2}}}"#) {
            Some(Event::Message { topic, value }) => {
                assert_eq!(topic, "/odom");
                // The fields stay in the order they came.
                assert_eq!(value, r#"{"pose":{"x":1.5,"a":2}}"#);
            }
            other => panic!("{other:?}"),
        }
        match event(
            r#"{"op":"status","level":"error","id":"openduct:subscribe:/x","msg":"Unable to load\nthe type"}"#,
        ) {
            Some(Event::Error { id, said }) => {
                assert_eq!(id.as_deref(), Some("openduct:subscribe:/x"));
                assert_eq!(said, "Unable to load the type");
            }
            other => panic!("{other:?}"),
        }
        assert!(event(r#"{"op":"status","level":"info","msg":"fine"}"#).is_none());
        assert!(event(r#"{"op":"publish","topic":7}"#).is_none());
        assert!(event("[1,2]").is_none());
    }
}
