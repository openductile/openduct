// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! MQTT packets, the few a client sends and receives, in MQTT 3.1.1 and MQTT 5. Reading checks every length against
//! what is there and against the most a packet may be before setting any memory aside, so a hostile MQTT broker can
//! only be refused, never make the reader fail another way.

use bytes::{Buf, BufMut, Bytes, BytesMut};

const CONNECT: u8 = 1;
const CONNACK: u8 = 2;
const PUBLISH: u8 = 3;
const PUBACK: u8 = 4;
const SUBSCRIBE: u8 = 8;
const SUBACK: u8 = 9;
const UNSUBACK: u8 = 11;
const PINGREQ: u8 = 12;
const PINGRESP: u8 = 13;
const DISCONNECT: u8 = 14;
const AUTH: u8 = 15;

/// The SUBACK return code for a refused subscription (MQTT 3.1.1); MQTT 5's reason codes for failure all start here.
pub(super) const REFUSED: u8 = 0x80;
/// The most user properties one packet may carry: each becomes a header, and a few bytes each could otherwise ask
/// for far more memory than they take on the wire.
pub(super) const MAX_USER_PROPERTIES: usize = 1_000;

/// Which MQTT a connection speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Version {
    V311,
    V5,
}

/// What MQTT 5 says of a message besides its topic and payload. Empty under MQTT 3.1.1, which has none of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct MessageProperties {
    /// The sender says the payload is UTF-8 text (payload format indicator 1).
    pub utf8: bool,
    /// Seconds the message has left before the MQTT broker drops it.
    pub expiry: Option<u32>,
    pub content_type: Option<String>,
    pub response_topic: Option<String>,
    pub correlation_data: Option<Bytes>,
    /// Names and values, in the order sent; a name may come more than once.
    pub user: Vec<(String, String)>,
}

/// A message, as it travels either way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Publish {
    pub topic: String,
    pub payload: Bytes,
    pub qos: u8,
    pub retain: bool,
    pub dup: bool,
    /// 0 for QoS 0, which has none.
    pub pkid: u16,
    pub properties: MessageProperties,
}

/// What an MQTT 5 broker says of itself as it takes a connection: limits a client keeps to, and what it offers.
/// `None` for each one it leaves out (the standard's default then holds), and for all of them under MQTT 3.1.1.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Accepted {
    pub session_expiry: Option<u32>,
    pub receive_maximum: Option<u16>,
    pub maximum_qos: Option<u8>,
    pub retain_available: Option<bool>,
    pub maximum_packet_size: Option<u32>,
    pub wildcards: Option<bool>,
    pub shared: Option<bool>,
    pub keep_alive: Option<u16>,
}

/// What an MQTT broker sends a client. `code` is the MQTT 5 reason code (MQTT 3.1.1's return code in CONNACK; 0
/// in a PUBACK, which has none there); `reason` is the text an MQTT 5 broker may add.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Incoming {
    ConnAck {
        session_present: bool,
        code: u8,
        accepted: Accepted,
        reason: Option<String>,
    },
    Publish(Publish),
    PubAck {
        pkid: u16,
        code: u8,
        reason: Option<String>,
    },
    SubAck {
        pkid: u16,
        codes: Vec<u8>,
        reason: Option<String>,
    },
    UnsubAck,
    PingResp,
    /// MQTT 5 only: the MQTT broker is closing the connection, and why.
    Disconnect {
        code: u8,
        reason: Option<String>,
        server_reference: Option<String>,
    },
}

/// How a client introduces itself.
#[derive(Debug, Clone)]
pub(super) struct Connect<'a> {
    pub version: Version,
    pub client_id: &'a str,
    pub keep_alive_secs: u16,
    pub clean_session: bool,
    pub username: Option<&'a str>,
    pub password: Option<&'a str>,
    /// MQTT 5: how long the MQTT broker keeps the session after the connection ends, in seconds.
    pub session_expiry: u32,
    /// MQTT 5: the largest packet the client takes, so the MQTT broker sends none larger.
    pub maximum_packet_size: u32,
}

/// The next whole packet in `buf`, taken out of it; `None` while it has not all arrived.
pub(super) fn decode(buf: &mut BytesMut, max: usize, version: Version) -> Result<Option<Incoming>, String> {
    let Some(&first) = buf.first() else {
        return Ok(None);
    };
    let mut remaining = 0usize;
    let mut header = 1;
    loop {
        let Some(&byte) = buf.get(header) else {
            return Ok(None);
        };
        remaining |= usize::from(byte & 0x7f) << (7 * (header - 1));
        header += 1;
        if byte & 0x80 == 0 {
            break;
        }
        if header > 4 {
            return Err("a packet's length is not valid".to_owned());
        }
    }
    if remaining > max {
        return Err(format!(
            "it sent a packet of {remaining} bytes; the most one can be is {} MiB",
            max / (1024 * 1024)
        ));
    }
    let total = header + remaining;
    if buf.len() < total {
        buf.reserve(total - buf.len());
        return Ok(None);
    }
    let mut packet = buf.split_to(total).freeze();
    packet.advance(header);
    parse(first >> 4, first & 0x0f, packet, version).map(Some)
}

fn parse(kind: u8, flags: u8, mut body: Bytes, version: Version) -> Result<Incoming, String> {
    let v5 = version == Version::V5;
    let packet = match kind {
        CONNACK => {
            let ack = take_u8(&mut body)?;
            let code = take_u8(&mut body)?;
            let read = if v5 && body.has_remaining() {
                properties(&mut body)?
            } else {
                Read::default()
            };
            Incoming::ConnAck {
                session_present: ack & 1 == 1,
                code,
                accepted: read.accepted,
                reason: read.reason,
            }
        }
        PUBLISH => {
            let qos = (flags >> 1) & 0b11;
            if qos > 2 {
                return Err("a message has QoS 3, which does not exist".to_owned());
            }
            let topic = take_string(&mut body)?;
            let pkid = if qos > 0 { take_u16(&mut body)? } else { 0 };
            if qos > 0 && pkid == 0 {
                return Err("a message has packet id 0".to_owned());
            }
            let read = if v5 {
                properties(&mut body)?
            } else {
                Read::default()
            };
            if read.topic_alias.is_some() {
                return Err("a message uses a topic alias, which the client did not allow".to_owned());
            }
            return Ok(Incoming::Publish(Publish {
                topic,
                payload: body,
                qos,
                retain: flags & 1 == 1,
                dup: flags & 0b1000 != 0,
                pkid,
                properties: read.message,
            }));
        }
        PUBACK => {
            let pkid = take_u16(&mut body)?;
            // MQTT 5 leaves out the reason code when it is 0 and there are no properties.
            let code = if v5 && body.has_remaining() {
                take_u8(&mut body)?
            } else {
                0
            };
            let read = if v5 && body.has_remaining() {
                properties(&mut body)?
            } else {
                Read::default()
            };
            Incoming::PubAck {
                pkid,
                code,
                reason: read.reason,
            }
        }
        SUBACK => {
            let pkid = take_u16(&mut body)?;
            let read = if v5 {
                properties(&mut body)?
            } else {
                Read::default()
            };
            let codes = body.to_vec();
            body.clear();
            Incoming::SubAck {
                pkid,
                codes,
                reason: read.reason,
            }
        }
        UNSUBACK => {
            take_u16(&mut body)?;
            if v5 {
                properties(&mut body)?;
                body.clear();
            }
            Incoming::UnsubAck
        }
        PINGRESP => Incoming::PingResp,
        DISCONNECT if v5 => {
            let code = if body.has_remaining() {
                take_u8(&mut body)?
            } else {
                0
            };
            let read = if body.has_remaining() {
                properties(&mut body)?
            } else {
                Read::default()
            };
            Incoming::Disconnect {
                code,
                reason: read.reason,
                server_reference: read.server_reference,
            }
        }
        AUTH if v5 => {
            return Err("it asked for extended authentication, which OpenDuct does not do".to_owned());
        }
        other => {
            return Err(format!(
                "it sent a packet of type {other}, which a client is not sent"
            ));
        }
    };
    if body.has_remaining() {
        return Err("a packet is longer than what it holds".to_owned());
    }
    Ok(packet)
}

fn take_u8(body: &mut Bytes) -> Result<u8, String> {
    if body.remaining() < 1 {
        return Err("a packet ends early".to_owned());
    }
    Ok(body.get_u8())
}

fn take_u16(body: &mut Bytes) -> Result<u16, String> {
    if body.remaining() < 2 {
        return Err("a packet ends early".to_owned());
    }
    Ok(body.get_u16())
}

fn take_u32(body: &mut Bytes) -> Result<u32, String> {
    if body.remaining() < 4 {
        return Err("a packet ends early".to_owned());
    }
    Ok(body.get_u32())
}

fn take_binary(body: &mut Bytes) -> Result<Bytes, String> {
    let len = usize::from(take_u16(body)?);
    if body.remaining() < len {
        return Err("a packet ends early".to_owned());
    }
    Ok(body.split_to(len))
}

fn take_string(body: &mut Bytes) -> Result<String, String> {
    String::from_utf8(take_binary(body)?.to_vec()).map_err(|_| "a topic or property is not UTF-8".to_owned())
}

/// A variable byte integer: seven bits a byte, at most four bytes.
fn take_varint(body: &mut Bytes) -> Result<usize, String> {
    let mut value = 0usize;
    for i in 0..4 {
        let byte = take_u8(body)?;
        value |= usize::from(byte & 0x7f) << (7 * i);
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err("a length in a packet is not valid".to_owned())
}

/// What MQTT 5 properties said, of every kind a client is sent. Which of them a packet may carry is not checked:
/// a client uses what it needs. Each is read at its own width, so none is misread, and none may come twice but a
/// user property and a subscription identifier, as the standard has it.
#[derive(Debug, Default)]
struct Read {
    message: MessageProperties,
    accepted: Accepted,
    reason: Option<String>,
    server_reference: Option<String>,
    topic_alias: Option<u16>,
}

fn properties(body: &mut Bytes) -> Result<Read, String> {
    let len = take_varint(body)?;
    if body.remaining() < len {
        return Err("a packet's properties run past its end".to_owned());
    }
    let mut props = body.split_to(len);
    let mut out = Read::default();
    let mut seen = 0u64;
    while props.has_remaining() {
        let id = take_varint(&mut props)?;
        // Every property has an identifier below 64; one above is refused below, as one MQTT 5 does not have.
        if id < 64 && !matches!(id, 0x0b | 0x26) {
            let bit = 1u64 << id;
            if seen & bit != 0 {
                return Err(format!("a packet gives property {id:#04x} twice"));
            }
            seen |= bit;
        }
        let p = &mut props;
        match id {
            0x01 => out.message.utf8 = flag(p, "payload format indicator")?,
            0x02 => out.message.expiry = Some(take_u32(p)?),
            0x03 => out.message.content_type = Some(take_string(p)?),
            0x08 => out.message.response_topic = Some(take_string(p)?),
            0x09 => out.message.correlation_data = Some(take_binary(p)?),
            // A subscription identifier: none is asked for, so none is used.
            0x0b => {
                take_varint(p)?;
            }
            0x11 => out.accepted.session_expiry = Some(take_u32(p)?),
            // The client id the MQTT broker chose, and authentication: none is asked for.
            0x12 | 0x15 | 0x1a => {
                take_string(p)?;
            }
            0x13 => out.accepted.keep_alive = Some(take_u16(p)?),
            0x16 => {
                take_binary(p)?;
            }
            // Request problem and response information: a client sends these, and reads them as what they are.
            0x17 | 0x19 => {
                take_u8(p)?;
            }
            // Will delay.
            0x18 => {
                take_u32(p)?;
            }
            0x1c => out.server_reference = Some(take_string(p)?),
            0x1f => out.reason = Some(take_string(p)?),
            0x21 => {
                let n = take_u16(p)?;
                if n == 0 {
                    return Err("it gives a receive maximum of 0, which MQTT 5 does not allow".to_owned());
                }
                out.accepted.receive_maximum = Some(n);
            }
            // Topic alias maximum: the client never sends with an alias.
            0x22 => {
                take_u16(p)?;
            }
            0x23 => out.topic_alias = Some(take_u16(p)?),
            0x24 => out.accepted.maximum_qos = Some(u8::from(flag(p, "maximum QoS")?)),
            0x25 => out.accepted.retain_available = Some(flag(p, "retain available")?),
            0x26 => {
                if out.message.user.len() >= MAX_USER_PROPERTIES {
                    return Err(format!(
                        "a packet has more than {MAX_USER_PROPERTIES} user properties"
                    ));
                }
                let name = take_string(p)?;
                let value = take_string(p)?;
                out.message.user.push((name, value));
            }
            0x27 => {
                let n = take_u32(p)?;
                if n == 0 {
                    return Err("it gives a maximum packet size of 0, which MQTT 5 does not allow".to_owned());
                }
                out.accepted.maximum_packet_size = Some(n);
            }
            0x28 => out.accepted.wildcards = Some(flag(p, "wildcard subscription available")?),
            // Subscription identifiers available: none is used.
            0x29 => {
                flag(p, "subscription identifiers available")?;
            }
            0x2a => out.accepted.shared = Some(flag(p, "shared subscription available")?),
            other => {
                return Err(format!(
                    "it sent property {other:#04x}, which MQTT 5 does not have"
                ));
            }
        }
    }
    Ok(out)
}

/// A property that is 0 or 1.
fn flag(body: &mut Bytes, what: &str) -> Result<bool, String> {
    match take_u8(body)? {
        0 => Ok(false),
        1 => Ok(true),
        n => Err(format!("its {what} is {n}, where MQTT 5 allows 0 or 1")),
    }
}

// ------------------------------------------------------------------------------------------------------ writing

fn finish(kind: u8, flags: u8, body: &[u8]) -> Result<Bytes, String> {
    let len = body.len();
    if len > 268_435_455 {
        return Err("a packet is larger than MQTT allows".to_owned());
    }
    let mut out = BytesMut::with_capacity(body.len() + 5);
    out.put_u8((kind << 4) | flags);
    put_varint(&mut out, len);
    out.put_slice(body);
    Ok(out.freeze())
}

fn put_varint(out: &mut BytesMut, mut len: usize) {
    loop {
        let mut byte = (len % 128) as u8;
        len /= 128;
        if len > 0 {
            byte |= 0x80;
        }
        out.put_u8(byte);
        if len == 0 {
            break;
        }
    }
}

fn put_bytes(out: &mut BytesMut, bytes: &[u8]) -> Result<(), String> {
    let len = u16::try_from(bytes.len())
        .map_err(|_| "a name in a packet is longer than 65,535 bytes".to_owned())?;
    out.put_u16(len);
    out.put_slice(bytes);
    Ok(())
}

/// A text MQTT 5 carries: at most 65,535 bytes, and no NUL, which the standard forbids.
fn put_text(out: &mut BytesMut, text: &str, what: &str) -> Result<(), String> {
    if text.contains('\0') {
        return Err(format!("{what} holds a NUL character, which MQTT does not allow"));
    }
    put_bytes(out, text.as_bytes()).map_err(|_| format!("{what} is longer than the 65,535 bytes MQTT allows"))
}

/// Properties, with their length in front.
fn put_properties(out: &mut BytesMut, props: &[u8]) {
    put_varint(out, props.len());
    out.put_slice(props);
}

fn message_properties(m: &MessageProperties) -> Result<BytesMut, String> {
    let mut p = BytesMut::new();
    if m.utf8 {
        p.put_slice(&[0x01, 1]);
    }
    if let Some(expiry) = m.expiry {
        p.put_u8(0x02);
        p.put_u32(expiry);
    }
    if let Some(content_type) = &m.content_type {
        p.put_u8(0x03);
        put_text(&mut p, content_type, "the content type")?;
    }
    if let Some(topic) = &m.response_topic {
        p.put_u8(0x08);
        put_text(&mut p, topic, "the response topic")?;
    }
    if let Some(data) = &m.correlation_data {
        p.put_u8(0x09);
        put_bytes(&mut p, data).map_err(|_| "the correlation data is longer than 65,535 bytes".to_owned())?;
    }
    if m.user.len() > MAX_USER_PROPERTIES {
        return Err(format!(
            "the message has more than {MAX_USER_PROPERTIES} headers to send as user properties"
        ));
    }
    for (name, value) in &m.user {
        p.put_u8(0x26);
        put_text(&mut p, name, &format!("the header name {name:?}"))?;
        put_text(&mut p, value, &format!("the header {name:?}"))?;
    }
    Ok(p)
}

pub(super) fn connect(c: &Connect<'_>) -> Result<Bytes, String> {
    let mut body = BytesMut::new();
    put_bytes(&mut body, b"MQTT")?;
    body.put_u8(match c.version {
        Version::V311 => 4,
        Version::V5 => 5,
    });
    let mut flags = 0u8;
    if c.username.is_some() {
        flags |= 0x80;
    }
    if c.password.is_some() {
        flags |= 0x40;
    }
    if c.clean_session {
        flags |= 0x02;
    }
    body.put_u8(flags);
    body.put_u16(c.keep_alive_secs);
    if c.version == Version::V5 {
        let mut props = BytesMut::new();
        if c.session_expiry > 0 {
            props.put_u8(0x11);
            props.put_u32(c.session_expiry);
        }
        props.put_u8(0x27);
        props.put_u32(c.maximum_packet_size);
        put_properties(&mut body, &props);
    }
    put_bytes(&mut body, c.client_id.as_bytes())?;
    if let Some(user) = c.username {
        put_bytes(&mut body, user.as_bytes())?;
    }
    if let Some(password) = c.password {
        put_bytes(&mut body, password.as_bytes())?;
    }
    finish(CONNECT, 0, &body)
}

pub(super) fn publish(p: &Publish, version: Version) -> Result<Bytes, String> {
    let props = match version {
        Version::V311 => None,
        Version::V5 => Some(message_properties(&p.properties)?),
    };
    let props_len = props.as_ref().map_or(0, |b| b.len() + 4);
    let mut body = BytesMut::with_capacity(p.topic.len() + p.payload.len() + props_len + 4);
    put_bytes(&mut body, p.topic.as_bytes())?;
    if p.qos > 0 {
        body.put_u16(p.pkid);
    }
    if let Some(props) = props {
        put_properties(&mut body, &props);
    }
    body.put_slice(&p.payload);
    let flags = (u8::from(p.dup) << 3) | ((p.qos & 0b11) << 1) | u8::from(p.retain);
    finish(PUBLISH, flags, &body)
}

/// The same under both versions: MQTT 5 leaves out the reason code when it is "success" and nothing more is said.
pub(super) fn puback(pkid: u16) -> Bytes {
    Bytes::copy_from_slice(&[PUBACK << 4, 2, (pkid >> 8) as u8, pkid as u8])
}

pub(super) fn subscribe(pkid: u16, filters: &[(String, u8)], version: Version) -> Result<Bytes, String> {
    let mut body = BytesMut::new();
    body.put_u16(pkid);
    if version == Version::V5 {
        put_properties(&mut body, &[]);
    }
    for (filter, qos) in filters {
        put_bytes(&mut body, filter.as_bytes())?;
        // MQTT 5's subscription options: the QoS in the low bits, the rest left at the standard's defaults.
        body.put_u8(*qos);
    }
    finish(SUBSCRIBE, 0b0010, &body)
}

pub(super) fn pingreq() -> Bytes {
    Bytes::from_static(&[PINGREQ << 4, 0])
}

/// The same under both versions: MQTT 5 reads no reason code as "normal disconnection".
pub(super) fn disconnect() -> Bytes {
    Bytes::from_static(&[DISCONNECT << 4, 0])
}

/// The hostile-input tests' door (see `crate::hostile`): `bytes` read as packets from a broker, as the session reads
/// them: whole packets taken off the front while they have arrived, at most `max` bytes each.
pub(crate) fn replay(bytes: &[u8], max: usize, v5: bool) {
    let version = if v5 { Version::V5 } else { Version::V311 };
    let mut buf = BytesMut::from(bytes);
    while let Ok(Some(_)) = decode(&mut buf, max, version) {}
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn decoded(bytes: &[u8]) -> Result<Option<Incoming>, String> {
        decode(&mut BytesMut::from(bytes), 1024, Version::V311)
    }

    fn decoded5(bytes: &[u8]) -> Result<Option<Incoming>, String> {
        decode(&mut BytesMut::from(bytes), 1024, Version::V5)
    }

    fn ack(pkid: u16) -> Incoming {
        Incoming::PubAck {
            pkid,
            code: 0,
            reason: None,
        }
    }

    #[test]
    fn packets_from_an_mqtt_broker_are_read() {
        assert_eq!(
            decoded(&[0x20, 2, 1, 0]).unwrap(),
            Some(Incoming::ConnAck {
                session_present: true,
                code: 0,
                accepted: Accepted::default(),
                reason: None,
            })
        );
        assert_eq!(decoded(&[0x40, 2, 0x12, 0x34]).unwrap(), Some(ack(0x1234)));
        assert_eq!(
            decoded(&[0x90, 4, 0, 7, 1, 0x80]).unwrap(),
            Some(Incoming::SubAck {
                pkid: 7,
                codes: vec![1, REFUSED],
                reason: None,
            })
        );
        assert_eq!(decoded(&[0xd0, 0]).unwrap(), Some(Incoming::PingResp));
        // PUBLISH, QoS 1, retained, duplicate: topic "a/b", packet id 9, payload "hi".
        let got = decoded(&[0x3b, 9, 0, 3, b'a', b'/', b'b', 0, 9, b'h', b'i']).unwrap();
        assert_eq!(
            got,
            Some(Incoming::Publish(Publish {
                topic: "a/b".to_owned(),
                payload: Bytes::from_static(b"hi"),
                qos: 1,
                retain: true,
                dup: true,
                pkid: 9,
                properties: MessageProperties::default(),
            }))
        );
        // A broker under MQTT 3.1.1 never sends DISCONNECT.
        assert!(decoded(&[0xe0, 0]).is_err());
    }

    #[test]
    fn a_packet_is_read_only_once_it_has_all_arrived_and_the_next_waits_its_turn() {
        let mut buf = BytesMut::from(&[0x40, 2, 0][..]);
        assert_eq!(decode(&mut buf, 1024, Version::V311).unwrap(), None);
        buf.put_slice(&[5, 0xd0, 0]);
        assert_eq!(decode(&mut buf, 1024, Version::V311).unwrap(), Some(ack(5)));
        assert_eq!(
            decode(&mut buf, 1024, Version::V311).unwrap(),
            Some(Incoming::PingResp)
        );
        assert!(buf.is_empty());
    }

    #[test]
    fn what_a_client_sends_is_written_to_the_standard() {
        let c = connect(&Connect {
            version: Version::V311,
            client_id: "dev",
            keep_alive_secs: 30,
            clean_session: false,
            username: Some("u"),
            password: Some("p"),
            session_expiry: 3600,
            maximum_packet_size: 1024,
        })
        .unwrap();
        assert_eq!(
            &c[..],
            &[
                0x10, 21, 0, 4, b'M', b'Q', b'T', b'T', 4, 0xc0, 0, 30, 0, 3, b'd', b'e', b'v', 0, 1, b'u',
                0, 1, b'p'
            ]
        );
        let s = subscribe(1, &[("a/+".to_owned(), 1)], Version::V311).unwrap();
        assert_eq!(&s[..], &[0x82, 8, 0, 1, 0, 3, b'a', b'/', b'+', 1]);
        assert_eq!(&puback(0x0102)[..], &[0x40, 2, 1, 2]);
        let p = Publish {
            topic: "t".to_owned(),
            payload: Bytes::from(vec![7; 200]),
            qos: 1,
            retain: false,
            dup: false,
            pkid: 3,
            properties: MessageProperties::default(),
        };
        let bytes = publish(&p, Version::V311).unwrap();
        // 200 + 3 + 2 = 205 bytes: two length bytes.
        assert_eq!(&bytes[..3], &[0x32, 205 % 128 + 128, 1]);
        // What is written reads back the same.
        let mut buf = BytesMut::from(&bytes[..]);
        assert_eq!(
            decode(&mut buf, 1024, Version::V311).unwrap(),
            Some(Incoming::Publish(p))
        );
    }

    #[test]
    fn mqtt_5_connects_with_a_session_expiry_and_its_largest_packet() {
        let c = connect(&Connect {
            version: Version::V5,
            client_id: "dev",
            keep_alive_secs: 30,
            clean_session: false,
            username: None,
            password: None,
            session_expiry: 3600,
            maximum_packet_size: 0x0100_0000,
        })
        .unwrap();
        assert_eq!(
            &c[..],
            &[
                0x10, 26, 0, 4, b'M', b'Q', b'T', b'T', 5, 0, 0, 30, // header, version 5, no flags
                10, 0x11, 0, 0, 0x0e, 0x10, 0x27, 1, 0, 0, 0, // properties: expiry 3600 s, 16 MiB
                0, 3, b'd', b'e', b'v'
            ]
        );
        // No session expiry: the session ends with the connection, and the property is left out.
        let c = connect(&Connect {
            version: Version::V5,
            client_id: "d",
            keep_alive_secs: 1,
            clean_session: true,
            username: None,
            password: None,
            session_expiry: 0,
            maximum_packet_size: 9,
        })
        .unwrap();
        assert_eq!(&c[9..16], &[0x02, 0, 1, 5, 0x27, 0, 0]);
        let s = subscribe(1, &[("$share/g/a/+".to_owned(), 1)], Version::V5).unwrap();
        assert_eq!(&s[..5], &[0x82, 18, 0, 1, 0]);
        assert_eq!(s[s.len() - 1], 1);
    }

    #[test]
    fn mqtt_5_message_properties_are_written_and_read_back() {
        let p = Publish {
            topic: "plant/7".to_owned(),
            payload: Bytes::from_static(b"{}"),
            qos: 1,
            retain: false,
            dup: false,
            pkid: 4,
            properties: MessageProperties {
                utf8: true,
                expiry: Some(60),
                content_type: Some("application/json".to_owned()),
                response_topic: Some("replies/7".to_owned()),
                correlation_data: Some(Bytes::from_static(&[1, 2, 3])),
                user: vec![
                    ("site".to_owned(), "north".to_owned()),
                    ("site".to_owned(), "south".to_owned()),
                ],
            },
        };
        let bytes = publish(&p, Version::V5).unwrap();
        let mut buf = BytesMut::from(&bytes[..]);
        assert_eq!(
            decode(&mut buf, 1024, Version::V5).unwrap(),
            Some(Incoming::Publish(p.clone()))
        );
        // A NUL in a header is refused before anything is sent.
        let mut bad = p;
        bad.properties.user.push(("x".to_owned(), "a\0b".to_owned()));
        assert!(publish(&bad, Version::V5).unwrap_err().contains("NUL"));
    }

    #[test]
    fn mqtt_5_acknowledgements_carry_reason_codes_and_limits() {
        // CONNACK: session present, success, with receive maximum 10, maximum QoS 0, retain not available,
        // shared subscriptions not available, server keep alive 20 and a session expiry of 60 seconds.
        let connack = [
            0x20, 20, 1, 0, 17, 0x21, 0, 10, 0x24, 0, 0x25, 0, 0x2a, 0, 0x13, 0, 20, 0x11, 0, 0, 0, 60,
        ];
        assert_eq!(
            decoded5(&connack).unwrap(),
            Some(Incoming::ConnAck {
                session_present: true,
                code: 0,
                accepted: Accepted {
                    session_expiry: Some(60),
                    receive_maximum: Some(10),
                    maximum_qos: Some(0),
                    retain_available: Some(false),
                    maximum_packet_size: None,
                    wildcards: None,
                    shared: Some(false),
                    keep_alive: Some(20),
                },
                reason: None,
            })
        );
        // CONNACK refusing with 0x86 and a reason string.
        let refused = [0x20, 8, 0, 0x86, 5, 0x1f, 0, 2, b'n', b'o'];
        assert!(matches!(
            decoded5(&refused).unwrap(),
            Some(Incoming::ConnAck { code: 0x86, reason: Some(r), .. }) if r == "no"
        ));
        // PUBACK: short (success), with a code only, and with a code and a reason.
        assert_eq!(decoded5(&[0x40, 2, 0, 5]).unwrap(), Some(ack(5)));
        assert!(matches!(
            decoded5(&[0x40, 3, 0, 5, 0x10]).unwrap(),
            Some(Incoming::PubAck {
                pkid: 5,
                code: 0x10,
                reason: None
            })
        ));
        assert!(matches!(
            decoded5(&[0x40, 9, 0, 5, 0x87, 5, 0x1f, 0, 2, b'n', b'o']).unwrap(),
            Some(Incoming::PubAck { code: 0x87, reason: Some(r), .. }) if r == "no"
        ));
        // SUBACK: properties, then one code per filter.
        assert!(matches!(
            decoded5(&[0x90, 5, 0, 1, 0, 1, 0x87]).unwrap(),
            Some(Incoming::SubAck { pkid: 1, codes, .. }) if codes == vec![1, 0x87]
        ));
        // DISCONNECT: with nothing (normal), and session taken over with a server reference.
        assert!(matches!(
            decoded5(&[0xe0, 0]).unwrap(),
            Some(Incoming::Disconnect { code: 0, .. })
        ));
        assert!(matches!(
            decoded5(&[0xe0, 7, 0x8e, 5, 0x1c, 0, 2, b'h', b'2']).unwrap(),
            Some(Incoming::Disconnect { code: 0x8e, server_reference: Some(s), .. }) if s == "h2"
        ));
    }

    #[test]
    fn hostile_packets_are_refused() {
        // A length longer than four bytes, one past the most allowed, and one claiming 256 MiB.
        assert!(decoded(&[0x30, 0xff, 0xff, 0xff, 0xff, 1]).is_err());
        assert!(decoded(&[0x30, 0x81, 0x08]).unwrap_err().contains("1025 bytes"));
        assert!(decoded(&[0x30, 0xff, 0xff, 0xff, 0x7f]).is_err());
        // A topic longer than its packet, QoS 3, packet id 0, a CONNECT a client is never sent, trailing bytes.
        assert!(decoded(&[0x30, 3, 0, 9, b'a']).is_err());
        assert!(decoded(&[0x36, 4, 0, 1, b'a', 0]).is_err());
        assert!(decoded(&[0x32, 5, 0, 1, b'a', 0, 0]).is_err());
        assert!(decoded(&[0x10, 0]).is_err());
        assert!(decoded(&[0x40, 3, 0, 1, 9]).is_err());
        assert!(
            decoded(&[0x30, 4, 0, 2, 0xff, 0xfe])
                .unwrap_err()
                .contains("UTF-8")
        );
        // MQTT 5: properties longer than the packet, a property that does not exist, one given twice, a topic
        // alias, a flag that is not 0 or 1, a receive maximum of 0, and AUTH.
        assert!(
            decoded5(&[0x30, 4, 0, 1, b'a', 9])
                .unwrap_err()
                .contains("run past")
        );
        assert!(
            decoded5(&[0x30, 5, 0, 1, b'a', 1, 0x7f])
                .unwrap_err()
                .contains("does not have")
        );
        assert!(
            decoded5(&[0x30, 8, 0, 1, b'a', 4, 0x01, 1, 0x01, 1])
                .unwrap_err()
                .contains("twice")
        );
        assert!(
            decoded5(&[0x30, 7, 0, 1, b'a', 3, 0x23, 0, 1])
                .unwrap_err()
                .contains("alias")
        );
        assert!(
            decoded5(&[0x30, 6, 0, 1, b'a', 2, 0x01, 7])
                .unwrap_err()
                .contains("0 or 1")
        );
        assert!(
            decoded5(&[0x20, 6, 0, 0, 3, 0x21, 0, 0])
                .unwrap_err()
                .contains("receive maximum")
        );
        assert!(
            decoded5(&[0xf0, 0])
                .unwrap_err()
                .contains("extended authentication")
        );
        // More user properties than one message may have.
        let mut many = vec![0x30, 0, 0, 1, b'a'];
        let props: Vec<u8> = (0..=MAX_USER_PROPERTIES)
            .flat_map(|_| [0x26, 0, 0, 0, 0])
            .collect();
        let mut props_len = BytesMut::new();
        put_varint(&mut props_len, props.len());
        many.extend_from_slice(&props_len);
        many.extend_from_slice(&props);
        let mut framed = BytesMut::new();
        framed.put_u8(0x30);
        put_varint(&mut framed, many.len() - 2);
        framed.extend_from_slice(&many[2..]);
        assert!(
            decode(&mut framed, 1 << 20, Version::V5)
                .unwrap_err()
                .contains("user properties")
        );
    }

    #[test]
    fn random_bytes_never_break_the_reader() {
        // A small, repeatable generator: every input is refused or read, none panics or loops.
        let mut state = 0x2545_f491_4f6c_dd1du64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for round in 0..200_000 {
            let version = if round % 2 == 0 {
                Version::V311
            } else {
                Version::V5
            };
            let len = (next() % 24) as usize;
            let mut bytes: Vec<u8> = (0..len).map(|_| next() as u8).collect();
            if let Some(first) = bytes.first_mut() {
                // Mostly packet types a client is sent, so the parsing behind them is reached.
                *first = (*first & 0x0f) | ([2u8, 3, 4, 9, 11, 13, 14][(next() % 7) as usize] << 4);
            }
            let mut buf = BytesMut::from(&bytes[..]);
            for _ in 0..len + 1 {
                match decode(&mut buf, 64, version) {
                    Ok(Some(_)) => {}
                    Ok(None) | Err(_) => break,
                }
            }
        }
    }
}
