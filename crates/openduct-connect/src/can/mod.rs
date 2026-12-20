// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `from: can:` and `to: can:` - a CAN bus through a Linux SocketCAN interface (`can0`, `vcan0`). Each frame read is
//! one message, with the named signals decoded from it; each message written is one frame. Classic and CAN FD
//! frames both.
//!
//! ```yaml
//! from:
//!   can:
//!     interface: can0
//!     ids: [0x0cf00400, 0x18fef100]
//!     signals:
//!       engine_speed: { id: 0x0cf00400, start: 24, length: 16, scale: 0.125 }
//!       coolant_temp: { id: 0x18fef100, start: 0, length: 8, offset: -40 }
//! ```
//!
//! On other systems the connector says it needs Linux.

#[cfg(target_os = "linux")]
mod bus;
mod frame;
mod signals;

use std::collections::BTreeMap;
use std::time::Duration;

use openduct_pipeline::Connector;

#[cfg(target_os = "linux")]
use self::bus::Bus;
use self::frame::{Filter, Frame};
use self::signals::Signal;
use crate::settings::{Limits, Settings};
use crate::web::ATTEMPTS;
use crate::{SinkOutcome, SinkRecord, SourceBatch, SourceMessage};

const SOURCE_SETTINGS: &[&str] = &["interface", "ids", "signals"];
const SINK_SETTINGS: &[&str] = &["interface", "ids", "timeout"];
/// The most frames in one batch.
const BATCH: usize = 512;
/// How long one read waits before handing back an empty batch, so a stop is not held up.
const POLL: Duration = Duration::from_secs(1);
/// The most signals one source decodes.
const MAX_SIGNALS: usize = 1_000;

/// Where there is no SocketCAN.
const NEEDS_LINUX: &str = "CAN needs Linux (SocketCAN)";

/// Elsewhere than Linux: a bus that never opens.
#[cfg(not(target_os = "linux"))]
#[derive(Debug)]
struct Bus;

#[cfg(not(target_os = "linux"))]
impl Bus {
    fn open(_: &str, _: &[Filter]) -> Result<Self, String> {
        Err(NEEDS_LINUX.to_owned())
    }

    #[allow(clippy::unused_async)]
    async fn read(&self) -> Result<Option<Frame>, String> {
        Err(NEEDS_LINUX.to_owned())
    }

    #[allow(clippy::unnecessary_wraps)]
    fn try_read(&self) -> Result<Option<Option<Frame>>, String> {
        Err(NEEDS_LINUX.to_owned())
    }

    #[allow(clippy::unused_async)]
    async fn write(&self, _: &Frame, _: Duration) -> Result<Result<(), String>, String> {
        Err(NEEDS_LINUX.to_owned())
    }
}

/// The interface, as both sides check it: a network interface's name, on a machine with SocketCAN.
fn interface(s: &Settings<'_>) -> Result<String, String> {
    let at = s.path("interface");
    let name = s.required("interface")?;
    let name = name.trim();
    if name.is_empty()
        || name.len() > 15
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    {
        return Err(format!(
            "{at}: is the name of a CAN network interface, such as can0 or vcan0, not {name:?}"
        ));
    }
    crate::serial::local_device_allowed(s, &at, "a CAN interface")?;
    Ok(name.to_owned())
}

fn filters(s: &Settings<'_>) -> Result<Vec<Filter>, String> {
    s.list("ids")?
        .iter()
        .map(|t| {
            Filter::parse(t).ok_or_else(|| {
                format!(
                    "{}: {t:?} is not a CAN id: 0x123, 0x18fef100 (extended), or an id and a mask, 0x100/0x700",
                    s.path("ids")
                )
            })
        })
        .collect()
}

/// Settings are checked on every system; running needs Linux.
fn on_linux(connector: &Connector) -> Result<(), String> {
    if cfg!(target_os = "linux") {
        Ok(())
    } else {
        Err(format!("{}: {NEEDS_LINUX}", connector.path))
    }
}

// ---------------------------------------------------------------------------------------------------- source

#[derive(Debug)]
pub struct CanSource {
    interface: String,
    filters: Vec<Filter>,
    signals: Vec<Signal>,
    bus: Option<Bus>,
    failures: u32,
}

impl CanSource {
    pub(crate) fn build(connector: &Connector, limits: Limits) -> Result<Self, String> {
        let source = Self::settings(connector, limits)?;
        on_linux(connector)?;
        Ok(source)
    }

    fn settings(connector: &Connector, limits: Limits) -> Result<Self, String> {
        let s = Settings::new(connector, SOURCE_SETTINGS, limits)?;
        let interface = interface(&s)?;
        let filters = filters(&s)?;
        let mut signals = Vec::new();
        for (name, items) in s.sections("signals")? {
            let at = format!("{}.{name}", s.path("signals"));
            let signal = Signal::read(&name, &items, &at)?;
            if !filters.is_empty() && !filters.iter().any(|f| f.admits(signal.id)) {
                return Err(format!(
                    "{at}.id: {} is not among the ids read (ids)",
                    signal.id.shown()
                ));
            }
            signals.push(signal);
        }
        if signals.len() > MAX_SIGNALS {
            return Err(format!(
                "{}: decodes at most {MAX_SIGNALS} signals",
                s.path("signals")
            ));
        }
        Ok(Self {
            interface,
            filters,
            signals,
            bus: None,
            failures: 0,
        })
    }

    pub(crate) fn describe(&self) -> String {
        let mut s = self.interface.clone();
        if !self.filters.is_empty() {
            let ids: Vec<String> = self.filters.iter().map(Filter::shown).collect();
            s.push_str(&format!(", ids {}", ids.join(", ")));
        }
        if !self.signals.is_empty() {
            s.push_str(&format!(", {} signals", self.signals.len()));
        }
        s
    }

    /// Open the interface: one that is not there stops the pipeline at once.
    pub(crate) async fn start(&mut self) -> Result<(), String> {
        self.bus = Some(Bus::open(&self.interface, &self.filters)?);
        Ok(())
    }

    /// The frames that have arrived, waiting up to a second for the first.
    pub(crate) async fn next(&mut self) -> Result<SourceBatch, String> {
        let Some(bus) = self.bus.as_ref() else {
            return self.reopen().await;
        };
        let mut frames = Vec::new();
        let mut broke = None;
        match tokio::time::timeout(POLL, bus.read()).await {
            Err(_) => return Ok(SourceBatch::default()),
            Ok(Err(reason)) => broke = Some(reason),
            Ok(Ok(frame)) => {
                frames.extend(frame);
                while frames.len() < BATCH {
                    match bus.try_read() {
                        Ok(Some(frame)) => frames.extend(frame),
                        Ok(None) => break,
                        Err(reason) => {
                            broke = Some(reason);
                            break;
                        }
                    }
                }
                self.failures = 0;
            }
        }
        if let Some(reason) = broke {
            tracing::warn!(%reason, interface = %self.interface, "CAN interface failed; opening it again");
            self.bus = None;
            self.failures += 1;
            if self.failures >= ATTEMPTS {
                return Err(reason);
            }
        }
        Ok(SourceBatch {
            messages: frames
                .into_iter()
                .filter(|f| self.filters.is_empty() || self.filters.iter().any(|filter| filter.matches(f)))
                .map(|f| self.message(&f))
                .collect(),
            position: None,
        })
    }

    fn message(&self, frame: &Frame) -> SourceMessage {
        let signals: Vec<(String, String)> = self
            .signals
            .iter()
            .filter(|s| s.id == frame.id && !frame.remote)
            .map(|s| (s.name.clone(), s.value(&frame.data)))
            .collect();
        SourceMessage {
            key: Some(frame.id.shown().into_bytes()),
            value: Some(frame.json(&signals).into_bytes()),
            headers: vec![("can-interface".to_owned(), self.interface.clone().into_bytes())],
            ack: None,
        }
    }

    /// Open the interface again after it failed, waiting longer each time.
    async fn reopen(&mut self) -> Result<SourceBatch, String> {
        let wait = Duration::from_millis(500) * 2u32.saturating_pow(self.failures.saturating_sub(1));
        tokio::time::sleep(wait.min(Duration::from_secs(10))).await;
        match Bus::open(&self.interface, &self.filters) {
            Ok(bus) => self.bus = Some(bus),
            Err(reason) => {
                self.failures += 1;
                if self.failures >= ATTEMPTS {
                    return Err(reason);
                }
            }
        }
        Ok(SourceBatch::default())
    }
}

// ------------------------------------------------------------------------------------------------------ sink

#[derive(Debug)]
pub(crate) struct CanSink {
    interface: String,
    filters: Vec<Filter>,
    wait: Duration,
    bus: Option<Bus>,
}

impl CanSink {
    pub(crate) fn build(connector: &Connector, limits: Limits) -> Result<Self, String> {
        let sink = Self::settings(connector, limits)?;
        on_linux(connector)?;
        Ok(sink)
    }

    fn settings(connector: &Connector, limits: Limits) -> Result<Self, String> {
        let s = Settings::new(connector, SINK_SETTINGS, limits)?;
        let interface = interface(&s)?;
        let filters = filters(&s)?;
        let wait = s.duration("timeout", Duration::from_secs(5))?;
        if wait < Duration::from_millis(100) || wait > Duration::from_secs(60) {
            return Err(format!("{}: is between 100ms and 60s", s.path("timeout")));
        }
        Ok(Self {
            interface,
            filters,
            wait,
            bus: None,
        })
    }

    pub(crate) fn describe(&self) -> String {
        if self.filters.is_empty() {
            self.interface.clone()
        } else {
            let ids: Vec<String> = self.filters.iter().map(Filter::shown).collect();
            format!("{}, only ids {}", self.interface, ids.join(", "))
        }
    }

    /// A message's frame, or why it is not written.
    fn frame(&self, record: &SinkRecord) -> Result<Frame, String> {
        let frame = Frame::from_json(&record.value)?;
        if !self.filters.is_empty() && !self.filters.iter().any(|f| f.matches(&frame)) {
            return Err(format!(
                "id {} is not one this pipeline writes (ids)",
                frame.id.shown()
            ));
        }
        Ok(frame)
    }

    pub(crate) async fn send(
        &mut self,
        records: Vec<SinkRecord>,
        through: BTreeMap<i32, i64>,
    ) -> Result<SinkOutcome, String> {
        if self.bus.is_none() {
            self.bus = Some(Bus::open(&self.interface, &[])?);
        }
        let Some(bus) = self.bus.as_ref() else {
            return Err(format!("the CAN interface {} is not open", self.interface));
        };
        let mut rejected = Vec::new();
        for record in records {
            let frame = match self.frame(&record) {
                Ok(frame) => frame,
                Err(reason) => {
                    rejected.push((record, reason));
                    continue;
                }
            };
            match bus.write(&frame, self.wait).await {
                Ok(Ok(())) => {}
                Ok(Err(reason)) => rejected.push((record, reason)),
                Err(reason) => {
                    self.bus = None;
                    return Err(reason);
                }
            }
        }
        Ok(SinkOutcome {
            durable: through,
            rejected,
        })
    }
}

/// The hostile-input tests' door (see `crate::hostile`): `bytes` as a frame's data with signals over it of each
/// byte order and size, and as a message to write.
pub(crate) fn replay(bytes: &[u8]) {
    let signal = |start: &str, length: &str, order: &str, signed: &str| {
        let items: Vec<(String, String)> = [
            ("id", "0x100"),
            ("start", start),
            ("length", length),
            ("byte_order", order),
            ("signed", signed),
            ("scale", "0.001"),
            ("offset", "-1e9"),
        ]
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
        Signal::read("s", &items, "x")
    };
    let data = bytes.get(..bytes.len().min(64)).unwrap_or_default();
    for (start, length, order, signed) in [
        ("0", "64", "little", "true"),
        ("7", "64", "big", "true"),
        ("13", "11", "big", "false"),
        ("500", "12", "little", "true"),
        ("503", "1", "big", "false"),
    ] {
        if let Ok(s) = signal(start, length, order, signed) {
            let _ = s.value(data);
        }
    }
    if let Ok(frame) = Frame::from_json(bytes) {
        let _ = frame.json(&[]);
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
            kind: "can".into(),
            path: format!("{side}.can"),
            settings: settings.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
        }
    }

    fn text(t: &str) -> Setting {
        Setting::Text(t.to_owned())
    }

    fn list(items: &[&str]) -> Setting {
        Setting::List(items.iter().map(|t| text(t)).collect())
    }

    fn signals(entries: &[(&str, &[(&str, &str)])]) -> Setting {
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

    #[test]
    fn settings_say_what_is_wrong() {
        let source = |settings| CanSource::settings(&connector("from", settings), Limits::check(true));
        let ok = source(vec![
            ("interface", text("can0")),
            ("ids", list(&["0x0cf00400", "0x100/0x700"])),
            (
                "signals",
                signals(&[(
                    "rpm",
                    &[
                        ("id", "0x0cf00400"),
                        ("start", "24"),
                        ("length", "16"),
                        ("scale", "0.125"),
                    ],
                )]),
            ),
        ])
        .unwrap();
        assert_eq!(ok.describe(), "can0, ids 0x0cf00400, 0x100/0x700, 1 signals");
        for (settings, wanted) in [
            (vec![], "from.can.interface: is required"),
            (
                vec![("interface", text("can0/../x"))],
                "is the name of a CAN network interface",
            ),
            (
                vec![("interface", text("can0")), ("ids", list(&["0x800000000"]))],
                "\"0x800000000\" is not a CAN id",
            ),
            (
                vec![
                    ("interface", text("can0")),
                    ("ids", list(&["0x123"])),
                    (
                        "signals",
                        signals(&[("t", &[("id", "0x124"), ("start", "0"), ("length", "8")])]),
                    ),
                ],
                "from.can.signals.t.id: 0x124 is not among the ids read",
            ),
        ] {
            let err = source(settings).unwrap_err();
            assert!(err.contains(wanted), "{err}");
        }
        // In the studio, an interface is opened only with --allow-private-network.
        let studio = CanSource::settings(
            &connector("from", vec![("interface", text("can0"))]),
            Limits::new(crate::settings::Secrets::Check { files: false }, false),
        )
        .unwrap_err();
        assert!(studio.contains("--allow-private-network"), "{studio}");
        let sink = CanSink::settings(
            &connector(
                "to",
                vec![("interface", text("vcan0")), ("ids", list(&["0x321"]))],
            ),
            Limits::check(true),
        )
        .unwrap();
        assert_eq!(sink.describe(), "vcan0, only ids 0x321");
        let record = |value: &str| SinkRecord {
            key: None,
            value: value.as_bytes().to_vec(),
            headers: Vec::new(),
            partition: 0,
            offset: 0,
        };
        assert!(sink.frame(&record(r#"{"id":"0x321","data":"01"}"#)).is_ok());
        assert_eq!(
            sink.frame(&record(r#"{"id":"0x322","data":"01"}"#)).unwrap_err(),
            "id 0x322 is not one this pipeline writes (ids)"
        );
    }

    #[test]
    fn frames_carry_their_signals() {
        let s = CanSource::settings(
            &connector(
                "from",
                vec![
                    ("interface", text("vcan0")),
                    (
                        "signals",
                        signals(&[
                            (
                                "rpm",
                                &[
                                    ("id", "0x0cf00400"),
                                    ("start", "24"),
                                    ("length", "16"),
                                    ("scale", "0.125"),
                                ],
                            ),
                            ("load", &[("id", "0x0cf00400"), ("start", "16"), ("length", "8")]),
                            ("other", &[("id", "0x123"), ("start", "0"), ("length", "8")]),
                        ]),
                    ),
                ],
            ),
            Limits::check(true),
        )
        .unwrap();
        let frame = Frame::from_json(br#"{"id":"0x0cf00400","data":"0000327017"}"#).unwrap();
        let m = s.message(&frame);
        assert_eq!(m.key.unwrap(), b"0x0cf00400");
        assert_eq!(
            String::from_utf8(m.value.unwrap()).unwrap(),
            r#"{"id":"0x0cf00400","data":"0000327017","extended":true,"signals":{"rpm":750,"load":50}}"#
        );
        // A frame too short for a signal gives it as null.
        let short = Frame::from_json(br#"{"id":"0x0cf00400","data":"0000"}"#).unwrap();
        assert!(
            String::from_utf8(s.message(&short).value.unwrap())
                .unwrap()
                .ends_with(r#""signals":{"rpm":null,"load":null}}"#)
        );
    }

    #[cfg(not(target_os = "linux"))]
    #[test]
    fn elsewhere_than_linux_it_says_it_needs_linux() {
        let err = CanSource::build(
            &connector("from", vec![("interface", text("can0"))]),
            Limits::check(true),
        )
        .unwrap_err();
        assert_eq!(err, "from.can: CAN needs Linux (SocketCAN)");
        let err = CanSink::build(
            &connector("to", vec![("interface", text("can0"))]),
            Limits::check(true),
        )
        .unwrap_err();
        assert_eq!(err, "to.can: CAN needs Linux (SocketCAN)");
    }
}
