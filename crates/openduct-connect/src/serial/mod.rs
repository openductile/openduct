// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `from: serial:` and `to: serial:` - devices on a serial line (RS-232, or RS-485 through an adapter that switches
//! direction itself). Reading cuts what arrives into frames - lines, fixed lengths, or bursts with a quiet gap
//! between - and each frame is one message: its bytes as they are, or in base64 or hex. Writing sends each message,
//! with the delimiter after it for lines.
//!
//! ```yaml
//! from:
//!   serial:
//!     port: /dev/ttyUSB0
//!     baud: 9600
//!     framing: line
//!     delimiter: "\r\n"
//! ```

mod framing;
mod line;

use std::collections::BTreeMap;
use std::time::Duration;

use base64::Engine as _;
use openduct_pipeline::Connector;
use tokio::time::Instant;

pub(crate) use self::framing::replay;
use self::framing::{Framer, Framing, Piece, unescape};
pub(crate) use self::line::{LINE_SETTINGS, Line, Parity, Port};
use crate::settings::{Limits, Settings};
use crate::web::ATTEMPTS;
use crate::{SinkOutcome, SinkRecord, SourceBatch, SourceMessage};

const FRAME_SETTINGS: &[&str] = &["framing", "delimiter", "length", "gap", "encoding"];
const SOURCE_SETTINGS: &[&str] = &["max_frame", "device"];
const SINK_SETTINGS: &[&str] = &["timeout"];
/// The most messages handed on at once.
const BATCH: usize = 1_000;
/// The most bytes read at once.
const READ: usize = 4_096;
/// How long reading waits before handing on an empty batch, so the pipeline can stop.
const POLL: Duration = Duration::from_secs(1);

fn allowed(own: &[&'static str]) -> Vec<&'static str> {
    LINE_SETTINGS
        .iter()
        .chain(FRAME_SETTINGS)
        .chain(own)
        .copied()
        .collect()
}

/// How a frame's bytes are a message's value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Encoding {
    /// The bytes as they are.
    Text,
    Base64,
    Hex,
}

impl Encoding {
    fn encode(self, bytes: Vec<u8>) -> Vec<u8> {
        match self {
            Self::Text => bytes,
            Self::Base64 => base64::engine::general_purpose::STANDARD
                .encode(bytes)
                .into_bytes(),
            Self::Hex => bytes
                .iter()
                .flat_map(|b| {
                    let [hi, lo] =
                        [b >> 4, b & 0x0f].map(|n| b"0123456789abcdef".get(usize::from(n)).copied());
                    [hi.unwrap_or(b'0'), lo.unwrap_or(b'0')]
                })
                .collect(),
        }
    }

    fn decode(self, value: &[u8]) -> Result<Vec<u8>, String> {
        match self {
            Self::Text => Ok(value.to_vec()),
            Self::Base64 => base64::engine::general_purpose::STANDARD
                .decode(value.trim_ascii())
                .map_err(|_| "the value is not base64".to_owned()),
            Self::Hex => {
                let text = value.trim_ascii();
                if !text.len().is_multiple_of(2) {
                    return Err("the value is not hex: it has an odd number of digits".to_owned());
                }
                text.chunks(2)
                    .map(|pair| {
                        std::str::from_utf8(pair)
                            .ok()
                            .and_then(|p| u8::from_str_radix(p, 16).ok())
                            .ok_or_else(|| "the value is not hex".to_owned())
                    })
                    .collect()
            }
        }
    }
}

/// A serial port in the studio is a device on the server's machine: opened only where this machine's network may
/// be reached (`--allow-private-network`), as it is on the command line.
pub(crate) fn local_device_allowed(s: &Settings<'_>, at: &str, what: &str) -> Result<(), String> {
    if s.private_network() {
        return Ok(());
    }
    Err(format!(
        "{at}: {what} is a device on this machine: in the studio, OpenDuct opens one only when started with \
         --allow-private-network"
    ))
}

/// The line, the framing and the encoding, as both sides read them.
fn common(s: &Settings<'_>) -> Result<(Line, Framing, Encoding), String> {
    let values: Vec<(String, String)> = LINE_SETTINGS
        .iter()
        .filter_map(|n| match s.text(n) {
            Ok(Some(v)) => Some(Ok(((*n).to_owned(), v))),
            Ok(None) => None,
            Err(e) => Some(Err(e)),
        })
        .collect::<Result<_, _>>()?;
    let line = Line::read(&values, &|n| s.path(n), None, Parity::None)?;
    local_device_allowed(s, &s.path("port"), "a serial port")?;
    let framing = match s.choice("framing", &["line", "length", "gap"])? {
        "length" => {
            let n = s.number("length", 0, 1..=65_536)?;
            Framing::Length(usize::try_from(n).unwrap_or(1))
        }
        "gap" => {
            let gap = s.duration("gap", Duration::from_millis(50))?;
            if gap < Duration::from_millis(1) || gap > Duration::from_secs(10) {
                return Err(format!("{}: is between 1ms and 10s", s.path("gap")));
            }
            Framing::Gap(gap)
        }
        _ => {
            let text = s.text("delimiter")?.unwrap_or_else(|| "\n".to_owned());
            let delimiter = unescape(&text)
                .filter(|d| !d.is_empty() && d.len() <= 16)
                .ok_or_else(|| {
                    format!(
                        "{}: is 1 to 16 bytes that end a line, such as \"\\r\\n\" or \"\\x03\"",
                        s.path("delimiter")
                    )
                })?;
            Framing::Line(delimiter)
        }
    };
    let lone = |name: &str, framing: &str| -> Result<(), String> {
        match s.text(name)? {
            Some(_) => Err(format!("{}: is for framing: {framing}", s.path(name))),
            None => Ok(()),
        }
    };
    match framing {
        Framing::Line(_) => {
            lone("length", "length")?;
            lone("gap", "gap")?;
        }
        Framing::Length(_) => {
            lone("delimiter", "line")?;
            lone("gap", "gap")?;
        }
        Framing::Gap(_) => {
            lone("delimiter", "line")?;
            lone("length", "length")?;
        }
    }
    if matches!(framing, Framing::Length(_)) && s.text("length")?.is_none() {
        return Err(format!(
            "{}: is required with framing: length (the bytes in each frame)",
            s.path("length")
        ));
    }
    let encoding = match s.choice("encoding", &["text", "base64", "hex"])? {
        "base64" => Encoding::Base64,
        "hex" => Encoding::Hex,
        _ => Encoding::Text,
    };
    Ok((line, framing, encoding))
}

fn framing_shown(framing: &Framing) -> String {
    match framing {
        Framing::Line(d) => format!("lines ending {}", String::from_utf8_lossy(d).escape_debug()),
        Framing::Length(n) => format!("frames of {n} bytes"),
        Framing::Gap(g) => format!("frames ending with {g:?} quiet"),
    }
}

// ------------------------------------------------------------------------------------------------------ source

#[derive(Debug)]
pub struct SerialSource {
    line: Line,
    framing: Framing,
    encoding: Encoding,
    device: String,
    framer: Framer,
    port: Option<Port>,
    /// When the last bytes arrived, for a gap to end a frame.
    last: Instant,
    /// Failures to read or open again, in a row.
    failures: u32,
}

impl SerialSource {
    pub(crate) fn build(connector: &Connector, limits: Limits) -> Result<Self, String> {
        let s = Settings::new(connector, &allowed(SOURCE_SETTINGS), limits)?;
        let (line, framing, encoding) = common(&s)?;
        let max = s.number("max_frame", 65_536, 1..=1_048_576)?;
        Ok(Self {
            device: s.text("device")?.unwrap_or_else(|| line.path.clone()),
            framer: Framer::new(framing.clone(), usize::try_from(max).unwrap_or(65_536)),
            line,
            framing,
            encoding,
            port: None,
            last: Instant::now(),
            failures: 0,
        })
    }

    pub(crate) fn describe(&self) -> String {
        format!("{}, {}", self.line.shown(), framing_shown(&self.framing))
    }

    pub(crate) async fn start(&mut self) -> Result<(), String> {
        self.port = Some(Port::open(&self.line)?);
        Ok(())
    }

    pub(crate) async fn next(&mut self) -> Result<SourceBatch, String> {
        let mut pieces = Vec::new();
        if self.port.is_none() {
            self.reopen().await?;
        }
        let Some(port) = self.port.as_ref() else {
            return Ok(SourceBatch::default());
        };
        let deadline = Instant::now() + POLL;
        let mut buf = vec![0u8; READ];
        let mut broke = None;
        while pieces.is_empty() {
            // A frame told by its gap ends once the line has been quiet that long.
            let until = match self.framer.gap() {
                Some(gap) if self.framer.holding() => (self.last + gap).min(deadline),
                _ => deadline,
            };
            match tokio::time::timeout_at(until, port.read(&mut buf)).await {
                Ok(Ok(0)) => {
                    broke = Some("the serial port closed".to_owned());
                    break;
                }
                Ok(Ok(n)) => {
                    self.last = Instant::now();
                    self.failures = 0;
                    self.framer.push(buf.get(..n).unwrap_or_default(), &mut pieces);
                }
                Ok(Err(e)) => {
                    broke = Some(format!("reading the serial port failed: {e}"));
                    break;
                }
                Err(_) => {
                    let now = Instant::now();
                    if self.framer.gap().is_some_and(|gap| now >= self.last + gap) {
                        self.framer.quiet(&mut pieces);
                    }
                    if now >= deadline {
                        break;
                    }
                }
            }
        }
        if let Some(reason) = broke {
            tracing::warn!(%reason, port = %self.line.path, "serial port lost; opening it again");
            self.port = None;
            self.failures += 1;
            if self.failures >= ATTEMPTS {
                return Err(reason);
            }
        }
        let mut messages = Vec::with_capacity(pieces.len().min(BATCH));
        for piece in pieces {
            match piece {
                Piece::Frame(bytes) => messages.push(SourceMessage {
                    key: Some(self.device.clone().into_bytes()),
                    value: Some(self.encoding.encode(bytes)),
                    headers: vec![("serial-port".to_owned(), self.line.path.clone().into_bytes())],
                    ack: None,
                }),
                Piece::Dropped(n) => tracing::warn!(
                    port = %self.line.path,
                    bytes = n,
                    "a frame longer than max_frame was dropped"
                ),
            }
        }
        Ok(SourceBatch {
            messages,
            position: None,
        })
    }

    /// Open the port again after it was lost, waiting longer each time it fails.
    async fn reopen(&mut self) -> Result<(), String> {
        let wait = Duration::from_millis(500) * 2u32.saturating_pow(self.failures.saturating_sub(1));
        tokio::time::sleep(wait.min(Duration::from_secs(10))).await;
        match Port::open(&self.line) {
            Ok(port) => {
                self.port = Some(port);
                Ok(())
            }
            Err(reason) => {
                self.failures += 1;
                if self.failures >= ATTEMPTS {
                    return Err(reason);
                }
                Ok(())
            }
        }
    }
}

// ------------------------------------------------------------------------------------------------------ sink

#[derive(Debug)]
pub(crate) struct SerialSink {
    line: Line,
    framing: Framing,
    encoding: Encoding,
    wait: Duration,
    port: Option<Port>,
}

impl SerialSink {
    pub(crate) fn build(connector: &Connector, limits: Limits) -> Result<Self, String> {
        let s = Settings::new(connector, &allowed(SINK_SETTINGS), limits)?;
        let (line, framing, encoding) = common(&s)?;
        let wait = s.duration("timeout", Duration::from_secs(30))?;
        if wait < Duration::from_millis(100) || wait > Duration::from_secs(600) {
            return Err(format!("{}: is between 100ms and 10m", s.path("timeout")));
        }
        Ok(Self {
            line,
            framing,
            encoding,
            wait,
            port: None,
        })
    }

    pub(crate) fn describe(&self) -> String {
        format!("{}, {}", self.line.shown(), framing_shown(&self.framing))
    }

    /// The bytes a message is written as, or why it cannot be.
    fn bytes(&self, record: &SinkRecord) -> Result<Vec<u8>, String> {
        let mut bytes = self.encoding.decode(&record.value)?;
        match &self.framing {
            Framing::Line(delimiter) => bytes.extend_from_slice(delimiter),
            Framing::Length(n) if bytes.len() != *n => {
                return Err(format!(
                    "the message is {} bytes; each frame written is {n}",
                    bytes.len()
                ));
            }
            Framing::Length(_) | Framing::Gap(_) => {}
        }
        Ok(bytes)
    }

    pub(crate) async fn send(
        &mut self,
        records: Vec<SinkRecord>,
        through: BTreeMap<i32, i64>,
    ) -> Result<SinkOutcome, String> {
        if self.port.is_none() {
            self.port = Some(Port::open(&self.line)?);
        }
        let Some(port) = self.port.as_ref() else {
            return Err("the serial port is not open".to_owned());
        };
        let mut rejected = Vec::new();
        let mut failed = None;
        for record in records {
            match self.bytes(&record) {
                Ok(bytes) => {
                    match tokio::time::timeout(self.wait, port.write_all(&bytes)).await {
                        Ok(Ok(())) => {}
                        Ok(Err(e)) => {
                            failed = Some(format!("writing to the serial port failed: {e}"));
                            break;
                        }
                        Err(_) => {
                            failed = Some(format!(
                                "the serial port took no more within {:?} (is flow control holding it?)",
                                self.wait
                            ));
                            break;
                        }
                    }
                    if let Framing::Gap(gap) = self.framing {
                        // The device tells frames apart by the quiet between them: wait until this one has left.
                        port.drain(self.wait).await?;
                        tokio::time::sleep(gap).await;
                    }
                }
                Err(reason) => rejected.push((record, reason)),
            }
        }
        if let Some(reason) = failed {
            self.port = None;
            return Err(reason);
        }
        port.drain(self.wait).await?;
        Ok(SinkOutcome {
            durable: through,
            rejected,
        })
    }

    pub(crate) async fn close(&mut self) {
        if let Some(port) = self.port.take() {
            let _ = port.drain(self.wait).await;
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use openduct_pipeline::Setting;

    fn connector(kind: &str, settings: &[(&str, &str)]) -> Connector {
        Connector {
            language: "cel".to_owned(),
            kind: kind.into(),
            path: format!("from.{kind}"),
            settings: settings
                .iter()
                .map(|(k, v)| ((*k).to_owned(), Setting::Text((*v).to_owned())))
                .collect(),
        }
    }

    #[test]
    fn settings_say_what_is_wrong() {
        let build = |settings: &[(&str, &str)]| {
            SerialSource::build(&connector("serial", settings), Limits::check(true))
        };
        let ok = build(&[("port", "/dev/ttyUSB0"), ("delimiter", r"\r\n")]).unwrap();
        assert_eq!(ok.describe(), r"/dev/ttyUSB0 9600 8N1, lines ending \r\n");
        let gap = build(&[("port", "/dev/ttyUSB0"), ("framing", "gap"), ("gap", "20ms")]).unwrap();
        assert_eq!(
            gap.describe(),
            "/dev/ttyUSB0 9600 8N1, frames ending with 20ms quiet"
        );
        assert_eq!(
            build(&[("port", "/dev/ttyUSB0"), ("framing", "length")]).unwrap_err(),
            "from.serial.length: is required with framing: length (the bytes in each frame)"
        );
        assert_eq!(
            build(&[("port", "/dev/ttyUSB0"), ("delimiter", ";"), ("framing", "gap")]).unwrap_err(),
            "from.serial.delimiter: is for framing: line"
        );
        assert!(
            build(&[("port", "/dev/ttyUSB0"), ("delimiter", "")])
                .unwrap_err()
                .contains("1 to 16 bytes")
        );
        assert!(
            build(&[("port", "/dev/ttyUSB0"), ("encoding", "utf16")])
                .unwrap_err()
                .contains("text, base64, hex")
        );
        assert!(
            build(&[("port", "/dev/ttyUSB0"), ("baud_rate", "9600")])
                .unwrap_err()
                .contains("did you mean \"baud\"")
        );
        // In the studio, without --allow-private-network, a device on the server is not opened.
        let studio = Limits::new(crate::Secrets::Check { files: false }, false);
        let refused =
            SerialSource::build(&connector("serial", &[("port", "/dev/ttyUSB0")]), studio).unwrap_err();
        assert!(refused.contains("--allow-private-network"), "{refused}");
    }

    #[test]
    fn values_are_written_and_read_in_each_encoding() {
        assert_eq!(Encoding::Hex.encode(vec![0x01, 0xab]), b"01ab");
        assert_eq!(Encoding::Base64.encode(b"hi".to_vec()), b"aGk=");
        assert_eq!(Encoding::Hex.decode(b"01AB\n").unwrap(), vec![0x01, 0xab]);
        assert_eq!(Encoding::Base64.decode(b"aGk=").unwrap(), b"hi");
        assert!(Encoding::Hex.decode(b"0g").is_err());
        assert!(Encoding::Hex.decode(b"012").unwrap_err().contains("odd"));
        assert!(Encoding::Base64.decode(b"!!").is_err());
    }
}
