// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A Modbus client for the four reads - coils, discrete inputs, holding registers and input registers - over TCP or
//! over a serial line (Modbus RTU). One request at a time; every answer is checked (its transaction or CRC, unit,
//! length, function and byte count) before it is used, so a device or gateway that sends something else is
//! refused, never misread.

use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

use crate::serial::{Line, Port};

/// The most registers one read asks for, and the most coils or inputs.
pub(super) const MAX_REGISTERS: u16 = 125;
pub(super) const MAX_BITS: u16 = 2_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Table {
    Coil,
    Discrete,
    Holding,
    Input,
}

impl Table {
    pub(super) fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "coil" | "coils" => Self::Coil,
            "discrete" | "discrete_input" | "discrete_inputs" => Self::Discrete,
            "holding" | "holding_register" | "holding_registers" => Self::Holding,
            "input" | "input_register" | "input_registers" => Self::Input,
            _ => return None,
        })
    }

    pub(super) fn bits(self) -> bool {
        matches!(self, Self::Coil | Self::Discrete)
    }

    pub(super) fn function(self) -> u8 {
        match self {
            Self::Coil => 1,
            Self::Discrete => 2,
            Self::Holding => 3,
            Self::Input => 4,
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Coil => "coil",
            Self::Discrete => "discrete input",
            Self::Holding => "holding register",
            Self::Input => "input register",
        }
    }
}

/// What a read gave: bits for coils and discrete inputs, 16-bit words for registers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Data {
    Bits(Vec<bool>),
    Words(Vec<u16>),
}

#[derive(Debug)]
pub(super) enum Failure {
    /// Asking again will not help: an address the device does not have, say.
    Lasting(String),
    /// Asking again may: a dropped connection or a busy device.
    Passing(String),
}

/// How requests reach the device.
#[derive(Debug)]
enum Link {
    Tcp {
        stream: TcpStream,
        transaction: u16,
    },
    /// A serial line, and the quiet that must come before each request (3.5 characters' time).
    Rtu {
        port: Port,
        silence: Duration,
    },
}

#[derive(Debug)]
pub(super) struct Client {
    link: Link,
    unit: u8,
    wait: Duration,
}

impl Client {
    pub(super) async fn connect(host: &str, port: u16, unit: u8, wait: Duration) -> Result<Self, Failure> {
        let stream = timeout(wait, TcpStream::connect((host, port)))
            .await
            .map_err(|_| Failure::Passing(format!("the device did not answer within {wait:?}")))?
            .map_err(|e| Failure::Passing(format!("cannot connect to the device: {e}")))?;
        let _ = stream.set_nodelay(true);
        Ok(Self {
            link: Link::Tcp {
                stream,
                transaction: 0,
            },
            unit,
            wait,
        })
    }

    /// A device on a serial line, through `line`'s port. A port that is not there may come back (a USB adapter
    /// plugged in again), so failing to open it passes.
    pub(super) fn open_rtu(line: &Line, unit: u8, wait: Duration) -> Result<Self, Failure> {
        let port = Port::open(line).map_err(Failure::Passing)?;
        // The standard's quiet between frames: 3.5 characters, and at least 1.75 ms above 19200 baud.
        let silence = if line.baud > 19_200 {
            Duration::from_micros(1_750)
        } else {
            line.char_time() * 7 / 2
        };
        Ok(Self {
            link: Link::Rtu { port, silence },
            unit,
            wait,
        })
    }

    /// `count` values of `table` from `address`.
    pub(super) async fn read(&mut self, table: Table, address: u16, count: u16) -> Result<Data, Failure> {
        let what = format!("{} {address}", table.name());
        let limit = if table.bits() { MAX_BITS } else { MAX_REGISTERS };
        if count == 0 || count > limit || u32::from(address) + u32::from(count) > 65_536 {
            return Err(Failure::Lasting(format!(
                "cannot read {count} from {what}: one read is 1 to {limit}, within addresses 0 to 65535"
            )));
        }
        let [a1, a2] = address.to_be_bytes();
        let [c1, c2] = count.to_be_bytes();
        let function = table.function();
        let pdu = [function, a1, a2, c1, c2];
        let (unit, wait) = (self.unit, self.wait);
        let answer = match &mut self.link {
            Link::Tcp { stream, transaction } => tcp(stream, transaction, unit, &pdu, wait, &what).await?,
            Link::Rtu { port, silence } => rtu(port, *silence, unit, &pdu, wait, &what).await?,
        };
        parse(&answer, function, table, count, &what)
    }
}

/// One request over Modbus TCP; the answer's PDU.
async fn tcp(
    stream: &mut TcpStream,
    transaction: &mut u16,
    unit: u8,
    pdu: &[u8; 5],
    wait: Duration,
    what: &str,
) -> Result<Vec<u8>, Failure> {
    *transaction = transaction.wrapping_add(1);
    let [t1, t2] = transaction.to_be_bytes();
    let [function, a1, a2, c1, c2] = *pdu;
    let request = [t1, t2, 0, 0, 0, 6, unit, function, a1, a2, c1, c2];
    timeout(wait, async {
        stream.write_all(&request).await?;
        let mut header = [0u8; 7];
        stream.read_exact(&mut header).await?;
        let [h1, h2, p1, p2, l1, l2, _unit] = header;
        if [p1, p2] != [0, 0] {
            return Ok(Err(Failure::Lasting(
                "the device's answer is not Modbus TCP".to_owned(),
            )));
        }
        if [h1, h2] != [t1, t2] {
            // An answer to an earlier request: a new connection starts clean.
            return Ok(Err(Failure::Passing(
                "the device answered an earlier request".to_owned(),
            )));
        }
        // The length counts the unit id and what follows: 2 to 254 bytes (an answer is at most 260).
        let length = usize::from(u16::from_be_bytes([l1, l2]));
        if !(2..=254).contains(&length) {
            return Ok(Err(Failure::Lasting(format!(
                "the device's answer claims {length} bytes, which Modbus does not allow"
            ))));
        }
        let mut pdu = vec![0u8; length - 1];
        stream.read_exact(&mut pdu).await?;
        Ok::<_, std::io::Error>(Ok(pdu))
    })
    .await
    .map_err(|_| {
        Failure::Passing(format!(
            "the device did not answer reading {what} within {wait:?}"
        ))
    })?
    .map_err(|e| Failure::Passing(format!("the connection to the device broke: {e}")))?
}

/// One request over Modbus RTU: after the line's quiet, the unit, the PDU and the CRC; the answer's PDU.
async fn rtu(
    port: &Port,
    silence: Duration,
    unit: u8,
    pdu: &[u8],
    wait: Duration,
    what: &str,
) -> Result<Vec<u8>, Failure> {
    // An answer still arriving to an earlier request that timed out is not this one's.
    port.discard_input();
    tokio::time::sleep(silence).await;
    let mut frame = Vec::with_capacity(pdu.len() + 3);
    frame.push(unit);
    frame.extend_from_slice(pdu);
    frame.extend_from_slice(&crc16(&frame).to_le_bytes());
    port.write_all(&frame)
        .await
        .map_err(|e| Failure::Passing(format!("writing to the serial port failed: {e}")))?;
    let mut got = Vec::with_capacity(MAX_RTU);
    let mut buf = [0u8; MAX_RTU];
    timeout(wait, async {
        loop {
            if let Some(pdu) = rtu_answer(&got, unit)? {
                return Ok(pdu);
            }
            let n = port
                .read(&mut buf)
                .await
                .map_err(|e| Failure::Passing(format!("reading the serial port failed: {e}")))?;
            if n == 0 {
                return Err(Failure::Passing("the serial port closed".to_owned()));
            }
            got.extend_from_slice(buf.get(..n).unwrap_or_default());
        }
    })
    .await
    .map_err(|_| {
        Failure::Passing(format!(
            "the device did not answer reading {what} within {wait:?}"
        ))
    })?
}

/// The longest Modbus RTU frame: unit, PDU of at most 253 bytes, CRC.
const MAX_RTU: usize = 256;

/// The PDU of the Modbus RTU answer at the start of `bytes`, once it has all arrived (`None` until then), its CRC
/// and unit checked. A CRC that does not match is noise on the line, or another device talking: asking again may
/// help.
pub(super) fn rtu_answer(bytes: &[u8], unit: u8) -> Result<Option<Vec<u8>>, Failure> {
    let (Some(&from), Some(&function)) = (bytes.first(), bytes.get(1)) else {
        return Ok(None);
    };
    let len = if function & 0x80 != 0 {
        5
    } else {
        match bytes.get(2) {
            None => return Ok(None),
            Some(&n) => 5 + usize::from(n),
        }
    };
    if len > MAX_RTU {
        return Err(Failure::Passing(format!(
            "an answer on the serial line claims {len} bytes, more than Modbus RTU allows"
        )));
    }
    let Some(frame) = bytes.get(..len) else {
        return Ok(None);
    };
    let (body, crc) = frame.split_at(len - 2);
    if crc16(body).to_le_bytes() != crc {
        return Err(Failure::Passing(
            "the device's answer failed its CRC check (noise on the line, or another device talking)"
                .to_owned(),
        ));
    }
    if from != unit {
        return Err(Failure::Passing(format!(
            "an answer came from unit {from}, where unit {unit} was asked"
        )));
    }
    Ok(Some(body.get(1..).unwrap_or_default().to_vec()))
}

/// Modbus's CRC-16: polynomial 0xA001 (reflected), starting at 0xFFFF; sent low byte first.
pub(super) fn crc16(bytes: &[u8]) -> u16 {
    let mut crc = 0xffffu16;
    for &b in bytes {
        crc ^= u16::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xa001
            } else {
                crc >> 1
            };
        }
    }
    crc
}

/// The hostile-input tests' door (see `crate::hostile`): `bytes` read as an answer from a device, as Modbus RTU
/// (unit, PDU, CRC) and as a Modbus TCP PDU, for each kind of read.
pub(crate) fn replay(bytes: &[u8]) {
    let reads = [
        (Table::Holding, 1),
        (Table::Holding, 125),
        (Table::Input, 2),
        (Table::Coil, 9),
        (Table::Discrete, 2_000),
    ];
    let unit = bytes.first().copied().unwrap_or(1);
    if let Ok(Some(pdu)) = rtu_answer(bytes, unit) {
        for (table, count) in reads {
            let _ = parse(&pdu, table.function(), table, count, "x");
        }
    }
    for (table, count) in reads {
        let _ = parse(bytes, table.function(), table, count, "x");
    }
}

fn parse(pdu: &[u8], function: u8, table: Table, count: u16, what: &str) -> Result<Data, Failure> {
    match pdu {
        [f, code] if *f == function | 0x80 => Err(exception(*code, what)),
        [f, bytes, data @ ..] if *f == function => {
            let expected = if table.bits() {
                usize::from(count).div_ceil(8)
            } else {
                usize::from(count) * 2
            };
            if usize::from(*bytes) != expected {
                return Err(Failure::Lasting(format!(
                    "the device answered reading {what} with {bytes} bytes, where {expected} were asked for"
                )));
            }
            if data.len() != expected {
                return Err(Failure::Lasting(format!(
                    "the device's answer reading {what} holds {} bytes, where it says {bytes}",
                    data.len()
                )));
            }
            Ok(if table.bits() {
                Data::Bits(
                    (0..usize::from(count))
                        .map(|i| data.get(i / 8).is_some_and(|b| b >> (i % 8) & 1 == 1))
                        .collect(),
                )
            } else {
                Data::Words(
                    data.as_chunks::<2>()
                        .0
                        .iter()
                        .map(|w| u16::from_be_bytes(*w))
                        .collect(),
                )
            })
        }
        _ => Err(Failure::Lasting(format!(
            "the device answered reading {what} with something else"
        ))),
    }
}

/// A Modbus exception, in words; whether asking again may help.
fn exception(code: u8, what: &str) -> Failure {
    let why = match code {
        1 => "it does not support this read (illegal function)",
        2 => "it has no such address (illegal data address)",
        3 => "the count is not allowed (illegal data value)",
        4 => "the device failed (server device failure)",
        5 | 6 => "the device is busy",
        10 => "the gateway has no path to the device (gateway path unavailable)",
        11 => "the device behind the gateway did not answer (gateway target failed to respond)",
        _ => "an exception the standard does not name",
    };
    let message = format!("the device refused reading {what}: {why} (code {code})");
    if matches!(code, 4..=6 | 10 | 11) {
        Failure::Passing(message)
    } else {
        Failure::Lasting(message)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_read_and_checked() {
        assert_eq!(
            parse(&[3, 4, 0, 215, 0x40, 0x88], 3, Table::Holding, 2, "x").unwrap(),
            Data::Words(vec![215, 0x4088])
        );
        // Coils come eight to a byte, the first in the lowest bit.
        assert_eq!(
            parse(&[1, 2, 0b0000_0101, 0b1], 1, Table::Coil, 9, "x").unwrap(),
            Data::Bits(vec![true, false, true, false, false, false, false, false, true])
        );
        assert!(
            matches!(parse(&[0x83, 2], 3, Table::Holding, 1, "holding register 900"), Err(Failure::Lasting(m)) if m.contains("no such address"))
        );
        assert!(matches!(
            parse(&[0x83, 6], 3, Table::Holding, 1, "x"),
            Err(Failure::Passing(_))
        ));
        // A short answer, a byte count that does not match, another function, nothing at all.
        assert!(parse(&[3, 4, 0, 1], 3, Table::Holding, 2, "x").is_err());
        assert!(parse(&[3, 2, 0, 1, 0, 2], 3, Table::Holding, 2, "x").is_err());
        assert!(parse(&[4, 2, 0, 1], 3, Table::Holding, 1, "x").is_err());
        assert!(parse(&[], 3, Table::Holding, 1, "x").is_err());
    }

    #[test]
    fn rtu_frames_carry_the_standards_crc() {
        // The standard's own example: read 10 holding registers from 0 on unit 1.
        assert_eq!(
            crc16(&[0x01, 0x03, 0x00, 0x00, 0x00, 0x0a]).to_le_bytes(),
            [0xc5, 0xcd]
        );
        let answer = |body: &[u8]| {
            let mut f = body.to_vec();
            f.extend_from_slice(&crc16(body).to_le_bytes());
            f
        };
        let ok = answer(&[1, 3, 2, 0, 215]);
        // Not yet all here, then whole, with bytes after it left alone.
        assert_eq!(rtu_answer(&ok[..4], 1).unwrap(), None);
        assert_eq!(rtu_answer(&ok, 1).unwrap(), Some(vec![3, 2, 0, 215]));
        assert_eq!(
            rtu_answer(&[ok.clone(), vec![9, 9]].concat(), 1).unwrap(),
            Some(vec![3, 2, 0, 215])
        );
        // An exception is five bytes.
        assert_eq!(
            rtu_answer(&answer(&[1, 0x83, 2]), 1).unwrap(),
            Some(vec![0x83, 2])
        );
        // A CRC that does not match, and another unit's answer: both may pass.
        let mut noisy = ok.clone();
        noisy[4] ^= 1;
        assert!(matches!(rtu_answer(&noisy, 1), Err(Failure::Passing(m)) if m.contains("CRC")));
        assert!(matches!(rtu_answer(&ok, 2), Err(Failure::Passing(m)) if m.contains("unit 1")));
    }

    #[test]
    fn random_answers_never_break_the_reader() {
        let mut state = 0x2545_f491_4f6c_dd1du64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..50_000 {
            let len = (next() % 270) as usize;
            let mut bytes: Vec<u8> = (0..len).map(|_| next() as u8).collect();
            if bytes.len() > 4 && next() % 2 == 0 {
                // A good CRC now and then, so the reading behind it is reached.
                let body = bytes.len() - 2;
                let crc = crc16(&bytes[..body]).to_le_bytes();
                bytes[body..].copy_from_slice(&crc);
            }
            replay(&bytes);
        }
    }
}
