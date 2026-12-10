// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! BACnet/IP on the wire (ASHRAE 135, clauses 6, 20 and 21, and Annex J): the BVLC header, the network layer's
//! NPDU, and the APDUs of three services - ReadProperty, ReadPropertyMultiple and WriteProperty - with the values
//! they carry. Everything read is bounded by the datagram it came in; a length, tag or value that does not fit is
//! refused with a reason, never guessed at.

use super::names;

/// BACnet/IP's own UDP port, 0xBAC0.
pub(crate) const PORT: u16 = 47_808;
/// The largest APDU OpenDuct accepts, and says so in each request: the most BACnet/IP carries unsegmented.
pub(crate) const MAX_APDU: usize = 1_476;
/// Room for a whole datagram: BVLC (forwarded, 10 bytes), the longest NPDU, and the APDU.
pub(crate) const MAX_DATAGRAM: usize = 1_536;
/// How deep constructed values may nest.
const MAX_DEPTH: usize = 8;

pub(crate) const READ_PROPERTY: u8 = 12;
pub(crate) const READ_PROPERTY_MULTIPLE: u8 = 14;
pub(crate) const WRITE_PROPERTY: u8 = 15;

/// An object: its type and its instance number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Object {
    pub(crate) kind: u16,
    pub(crate) instance: u32,
}

impl Object {
    /// The largest instance number; the device object with it stands for "whichever device answers".
    pub(crate) const WILDCARD: u32 = 4_194_303;

    fn encode(self) -> [u8; 4] {
        ((u32::from(self.kind) << 22) | (self.instance & 0x3f_ffff)).to_be_bytes()
    }

    fn decode(bytes: [u8; 4]) -> Self {
        let n = u32::from_be_bytes(bytes);
        Self {
            kind: u16::try_from(n >> 22).unwrap_or(u16::MAX),
            instance: n & 0x3f_ffff,
        }
    }

    pub(crate) fn shown(self) -> String {
        format!("{}:{}", names::object_type_name(self.kind), self.instance)
    }
}

/// One property of one object, and the element of it when it is an array.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Reference {
    pub(crate) object: Object,
    pub(crate) property: u32,
    pub(crate) index: Option<u32>,
}

impl Reference {
    pub(crate) fn shown(&self) -> String {
        let mut s = format!("{} {}", self.object.shown(), names::property_name(self.property));
        if let Some(i) = self.index {
            s.push_str(&format!("[{i}]"));
        }
        s
    }
}

/// A device behind a BACnet router: the network it is on, and its address there (an MS/TP station is one byte).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Route {
    pub(crate) network: u16,
    pub(crate) address: Vec<u8>,
}

/// A value as BACnet carries it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Value {
    Null,
    Boolean(bool),
    Unsigned(u64),
    Signed(i64),
    Real(f32),
    Double(f64),
    Octets(Vec<u8>),
    /// A character string; `None` in a character set OpenDuct does not read.
    Text(Option<String>),
    Bits(Vec<bool>),
    Enumerated(u64),
    /// Year since 1900, month, day, weekday; 255 where not given.
    Date([u8; 4]),
    /// Hour, minute, second, hundredths; 255 where not given.
    Time([u8; 4]),
    Object(Object),
    /// A value tagged for its place in a structure, its type known only to that structure: its bytes.
    Tagged(Vec<u8>),
    /// A structure or list inside a value.
    List(Vec<Value>),
}

impl Value {
    pub(crate) fn json(&self) -> serde_json::Value {
        use serde_json::Value as J;
        match self {
            Self::Null | Self::Text(None) => J::Null,
            Self::Boolean(b) => J::Bool(*b),
            Self::Unsigned(n) | Self::Enumerated(n) => J::from(*n),
            Self::Signed(n) => J::from(*n),
            // The shortest text that reads back as the same 32-bit number: 21.5, not 21.500000953674316.
            Self::Real(f) => f
                .to_string()
                .parse::<f64>()
                .ok()
                .filter(|f| f.is_finite())
                .map_or(J::Null, J::from),
            Self::Double(f) => Some(*f).filter(|f| f.is_finite()).map_or(J::Null, J::from),
            Self::Octets(bytes) | Self::Tagged(bytes) => J::from(hex(bytes)),
            Self::Text(Some(text)) => J::from(text.as_str()),
            Self::Bits(bits) => J::from(bits.clone()),
            Self::Date([y, m, d, _]) => J::from(format!(
                "{}-{}-{}",
                if *y == 255 {
                    "*".to_owned()
                } else {
                    (1900 + u32::from(*y)).to_string()
                },
                part(*m, 2),
                part(*d, 2)
            )),
            Self::Time([h, m, s, c]) => J::from(format!(
                "{}:{}:{}.{}",
                part(*h, 2),
                part(*m, 2),
                part(*s, 2),
                part(*c, 2)
            )),
            Self::Object(o) => J::from(o.shown()),
            Self::List(items) => J::Array(items.iter().map(Self::json).collect()),
        }
    }

    /// A property's value: the value itself when there is one, a list when there are several.
    pub(crate) fn of(mut values: Vec<Value>) -> Value {
        if values.len() == 1 {
            values.pop().unwrap_or(Value::Null)
        } else {
            Value::List(values)
        }
    }
}

fn part(n: u8, width: usize) -> String {
    if n == 255 {
        "*".to_owned()
    } else {
        format!("{n:0width$}")
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

// ------------------------------------------------------------------------------------------------- encoding

fn unsigned_bytes(n: u64) -> Vec<u8> {
    let bytes = n.to_be_bytes();
    let skip = bytes.iter().take_while(|b| **b == 0).count().min(7);
    bytes.get(skip..).unwrap_or(&[0]).to_vec()
}

fn signed_bytes(n: i64) -> Vec<u8> {
    let bytes = n.to_be_bytes();
    let mut skip = 0;
    // Leading bytes that only repeat the sign of the next one say nothing.
    while skip < 7 {
        let (Some(&b), Some(&next)) = (bytes.get(skip), bytes.get(skip + 1)) else {
            break;
        };
        if (b == 0 && next & 0x80 == 0) || (b == 0xff && next & 0x80 != 0) {
            skip += 1;
        } else {
            break;
        }
    }
    bytes.get(skip..).unwrap_or(&[0]).to_vec()
}

/// A tag with its length: number, class (context or application), and length, extended where it must be.
fn tag(out: &mut Vec<u8>, number: u8, context: bool, len: usize) {
    let class = if context { 0x08 } else { 0x00 };
    let lvt = if len <= 4 { len as u8 } else { 5 };
    out.push((number << 4) | class | lvt);
    if len > 4 {
        if len < 254 {
            out.push(len as u8);
        } else if let Ok(short) = u16::try_from(len) {
            out.push(254);
            out.extend_from_slice(&short.to_be_bytes());
        } else {
            out.push(255);
            out.extend_from_slice(&u32::try_from(len).unwrap_or(u32::MAX).to_be_bytes());
        }
    }
}

fn context_unsigned(out: &mut Vec<u8>, number: u8, n: u32) {
    let bytes = unsigned_bytes(u64::from(n));
    tag(out, number, true, bytes.len());
    out.extend_from_slice(&bytes);
}

fn context_object(out: &mut Vec<u8>, number: u8, object: Object) {
    tag(out, number, true, 4);
    out.extend_from_slice(&object.encode());
}

fn open(out: &mut Vec<u8>, number: u8) {
    out.push((number << 4) | 0x0e);
}

fn close(out: &mut Vec<u8>, number: u8) {
    out.push((number << 4) | 0x0f);
}

/// A value as an application-tagged primitive, for writing.
fn application(out: &mut Vec<u8>, value: &Value) -> Result<(), String> {
    match value {
        Value::Null => out.push(0x00),
        Value::Boolean(b) => out.push(0x10 | u8::from(*b)),
        Value::Unsigned(n) => {
            let bytes = unsigned_bytes(*n);
            tag(out, 2, false, bytes.len());
            out.extend_from_slice(&bytes);
        }
        Value::Signed(n) => {
            let bytes = signed_bytes(*n);
            tag(out, 3, false, bytes.len());
            out.extend_from_slice(&bytes);
        }
        Value::Real(f) => {
            tag(out, 4, false, 4);
            out.extend_from_slice(&f.to_be_bytes());
        }
        Value::Double(f) => {
            tag(out, 5, false, 8);
            out.extend_from_slice(&f.to_be_bytes());
        }
        Value::Text(Some(text)) => {
            tag(out, 7, false, text.len() + 1);
            // Character set 0: UTF-8.
            out.push(0);
            out.extend_from_slice(text.as_bytes());
        }
        Value::Enumerated(n) => {
            let bytes = unsigned_bytes(*n);
            tag(out, 9, false, bytes.len());
            out.extend_from_slice(&bytes);
        }
        other => return Err(format!("{other:?} is not a value OpenDuct writes")),
    }
    Ok(())
}

/// A confirmed request's header: no segments sent or taken, answers up to [`MAX_APDU`] bytes.
fn confirmed(invoke: u8, service: u8) -> Vec<u8> {
    vec![0x00, 0x05, invoke, service]
}

fn reference(out: &mut Vec<u8>, r: &Reference) {
    context_object(out, 0, r.object);
    context_unsigned(out, 1, r.property);
    if let Some(i) = r.index {
        context_unsigned(out, 2, i);
    }
}

pub(crate) fn read_property(invoke: u8, r: &Reference) -> Vec<u8> {
    let mut out = confirmed(invoke, READ_PROPERTY);
    reference(&mut out, r);
    out
}

/// One request for several properties: those of one object together, in the order given.
pub(crate) fn read_property_multiple(invoke: u8, refs: &[Reference]) -> Vec<u8> {
    let mut out = confirmed(invoke, READ_PROPERTY_MULTIPLE);
    let mut i = 0;
    while let Some(first) = refs.get(i) {
        context_object(&mut out, 0, first.object);
        open(&mut out, 1);
        while let Some(r) = refs.get(i).filter(|r| r.object == first.object) {
            context_unsigned(&mut out, 0, r.property);
            if let Some(index) = r.index {
                context_unsigned(&mut out, 1, index);
            }
            i += 1;
        }
        close(&mut out, 1);
    }
    out
}

pub(crate) fn write_property(
    invoke: u8,
    r: &Reference,
    value: &Value,
    priority: Option<u8>,
) -> Result<Vec<u8>, String> {
    let mut out = confirmed(invoke, WRITE_PROPERTY);
    reference(&mut out, r);
    open(&mut out, 3);
    application(&mut out, value)?;
    close(&mut out, 3);
    if let Some(p) = priority {
        context_unsigned(&mut out, 4, u32::from(p));
    }
    Ok(out)
}

/// An APDU in a datagram to the device: BVLC Original-Unicast-NPDU, then the NPDU (with the route to a device
/// behind a router), then the APDU.
pub(crate) fn datagram(route: Option<&Route>, apdu: &[u8]) -> Vec<u8> {
    // Version 1; a reply is expected; with the route, the destination network and address are given.
    let control = if route.is_some() { 0x24 } else { 0x04 };
    let mut npdu = vec![0x01, control];
    if let Some(r) = route {
        npdu.extend_from_slice(&r.network.to_be_bytes());
        npdu.push(u8::try_from(r.address.len()).unwrap_or(0));
        npdu.extend_from_slice(&r.address);
        // Hop count: as many routers as may be passed.
        npdu.push(0xff);
    }
    let len = 4 + npdu.len() + apdu.len();
    let mut out = Vec::with_capacity(len);
    out.extend_from_slice(&[0x81, 0x0a]);
    out.extend_from_slice(&u16::try_from(len).unwrap_or(u16::MAX).to_be_bytes());
    out.extend_from_slice(&npdu);
    out.extend_from_slice(apdu);
    out
}

// ------------------------------------------------------------------------------------------------- decoding

/// What a datagram from the device carried.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Incoming<'a> {
    /// An APDU, and the network and address it came from when a router passed it on.
    Apdu { from: Option<Route>, apdu: &'a [u8] },
    /// A router could not pass a message on to `network`.
    Unreachable { network: u16, reason: u8 },
    /// Something else: BVLC results, network messages, broadcasts to all.
    Other,
}

struct Bytes<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Bytes<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self.at.checked_add(n).filter(|end| *end <= self.bytes.len());
        let got = end.and_then(|end| self.bytes.get(self.at..end)).ok_or_else(|| {
            format!(
                "it ends early: {n} more bytes were due at byte {} of {}",
                self.at,
                self.bytes.len()
            )
        })?;
        self.at += n;
        Ok(got)
    }

    fn byte(&mut self) -> Result<u8, String> {
        self.take(1).map(|b| b.first().copied().unwrap_or(0))
    }

    fn u16(&mut self) -> Result<u16, String> {
        let b = self.take(2)?;
        Ok(u16::from_be_bytes([
            b.first().copied().unwrap_or(0),
            b.get(1).copied().unwrap_or(0),
        ]))
    }

    fn rest(&mut self) -> &'a [u8] {
        let rest = self.bytes.get(self.at..).unwrap_or_default();
        self.at = self.bytes.len();
        rest
    }

    fn done(&self) -> bool {
        self.at >= self.bytes.len()
    }
}

/// The BVLC and NPDU of a datagram, and what they carry.
pub(crate) fn incoming(datagram: &[u8]) -> Result<Incoming<'_>, String> {
    let mut b = Bytes::new(datagram);
    if b.byte()? != 0x81 {
        return Err("it is not BACnet/IP (its first byte is not 0x81)".to_owned());
    }
    let function = b.byte()?;
    let len = usize::from(b.u16()?);
    if len != datagram.len() {
        return Err(format!(
            "its BVLC header says {len} bytes, but {} came",
            datagram.len()
        ));
    }
    match function {
        // Original-Unicast-NPDU, Original-Broadcast-NPDU.
        0x0a | 0x0b => {}
        // Forwarded-NPDU: the address of the device it came from first.
        0x04 => {
            b.take(6)?;
        }
        _ => return Ok(Incoming::Other),
    }
    if b.byte()? != 0x01 {
        return Err("its NPDU is not BACnet protocol version 1".to_owned());
    }
    let control = b.byte()?;
    let to_network = control & 0x20 != 0;
    if to_network {
        b.u16()?;
        let dlen = usize::from(b.byte()?);
        b.take(dlen)?;
    }
    let mut from = None;
    if control & 0x08 != 0 {
        let network = b.u16()?;
        let slen = usize::from(b.byte()?);
        if slen == 0 {
            return Err("its NPDU names a source network with no address".to_owned());
        }
        from = Some(Route {
            network,
            address: b.take(slen)?.to_vec(),
        });
    }
    if to_network {
        // Hop count.
        b.byte()?;
    }
    if control & 0x80 != 0 {
        let kind = b.byte()?;
        if kind == 0x03 {
            let reason = b.byte()?;
            let network = b.u16()?;
            return Ok(Incoming::Unreachable { network, reason });
        }
        return Ok(Incoming::Other);
    }
    Ok(Incoming::Apdu { from, apdu: b.rest() })
}

/// What an APDU answered.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Answer<'a> {
    /// A request was done (WriteProperty's answer).
    Done {
        invoke: u8,
        service: u8,
    },
    /// A request's answer, its body still to read.
    Ack {
        invoke: u8,
        service: u8,
        body: &'a [u8],
    },
    /// An answer in segments, which OpenDuct's requests say they do not take.
    Segmented {
        invoke: u8,
    },
    Error {
        invoke: u8,
        service: u8,
        class: u32,
        code: u32,
    },
    Reject {
        invoke: u8,
        reason: u8,
    },
    Abort {
        invoke: u8,
        reason: u8,
    },
    /// Not an answer: a request from the device, or an acknowledgement of segments.
    Other,
}

pub(crate) fn answer(apdu: &[u8]) -> Result<Answer<'_>, String> {
    let mut b = Bytes::new(apdu);
    let first = b.byte()?;
    Ok(match first >> 4 {
        2 => Answer::Done {
            invoke: b.byte()?,
            service: b.byte()?,
        },
        3 => {
            let invoke = b.byte()?;
            if first & 0x08 != 0 {
                return Ok(Answer::Segmented { invoke });
            }
            Answer::Ack {
                invoke,
                service: b.byte()?,
                body: b.rest(),
            }
        }
        5 => {
            let invoke = b.byte()?;
            let service = b.byte()?;
            let mut t = Tags::new(b.rest());
            let class = t.enumerated()?;
            let code = t.enumerated()?;
            Answer::Error {
                invoke,
                service,
                class: u32::try_from(class).unwrap_or(u32::MAX),
                code: u32::try_from(code).unwrap_or(u32::MAX),
            }
        }
        6 => Answer::Reject {
            invoke: b.byte()?,
            reason: b.byte()?,
        },
        7 => Answer::Abort {
            invoke: b.byte()?,
            reason: b.byte()?,
        },
        _ => Answer::Other,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// Primitive data: its length (or, for an application boolean, its value).
    Data(usize),
    Open,
    Close,
}

#[derive(Debug, Clone, Copy)]
struct Tag {
    number: u8,
    context: bool,
    shape: Shape,
}

/// Tags and their data, one after another.
struct Tags<'a> {
    b: Bytes<'a>,
}

impl<'a> Tags<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { b: Bytes::new(bytes) }
    }

    fn done(&self) -> bool {
        self.b.done()
    }

    fn peek(&self) -> Result<Tag, String> {
        let mut copy = Bytes {
            bytes: self.b.bytes,
            at: self.b.at,
        };
        Self::read_tag(&mut copy)
    }

    fn tag(&mut self) -> Result<Tag, String> {
        Self::read_tag(&mut self.b)
    }

    fn read_tag(b: &mut Bytes<'_>) -> Result<Tag, String> {
        let first = b.byte()?;
        let mut number = first >> 4;
        if number == 15 {
            number = b.byte()?;
        }
        let context = first & 0x08 != 0;
        let lvt = first & 0x07;
        let shape = match (context, lvt) {
            (true, 6) => Shape::Open,
            (true, 7) => Shape::Close,
            // An application boolean's value is its length field.
            (false, _) if number == 1 => Shape::Data(usize::from(lvt)),
            (false, 6 | 7) => return Err(format!("application tag {number} has a length field of {lvt}")),
            (_, 5) => {
                let n = b.byte()?;
                Shape::Data(match n {
                    254 => usize::from(b.u16()?),
                    255 => {
                        let x = b.take(4)?;
                        let mut four = [0u8; 4];
                        four.copy_from_slice(x);
                        usize::try_from(u32::from_be_bytes(four)).unwrap_or(usize::MAX)
                    }
                    n => usize::from(n),
                })
            }
            (_, n) => Shape::Data(usize::from(n)),
        };
        Ok(Tag {
            number,
            context,
            shape,
        })
    }

    /// A context-tagged primitive numbered `number`: its bytes.
    fn context(&mut self, number: u8) -> Result<&'a [u8], String> {
        let t = self.tag()?;
        match t {
            Tag {
                number: n,
                context: true,
                shape: Shape::Data(len),
            } if n == number => self.b.take(len),
            other => Err(format!("context tag {number} was due, not {}", shown(other))),
        }
    }

    /// The context-tagged primitive `number`, if it comes next.
    fn optional(&mut self, number: u8) -> Result<Option<&'a [u8]>, String> {
        if self.done() {
            return Ok(None);
        }
        match self.peek()? {
            Tag {
                number: n,
                context: true,
                shape: Shape::Data(_),
            } if n == number => self.context(number).map(Some),
            _ => Ok(None),
        }
    }

    fn expect(&mut self, number: u8, shape: Shape) -> Result<(), String> {
        let t = self.tag()?;
        if t.context && t.number == number && t.shape == shape {
            Ok(())
        } else {
            let want = if shape == Shape::Open {
                "opening"
            } else {
                "closing"
            };
            Err(format!("{want} tag {number} was due, not {}", shown(t)))
        }
    }

    fn object(&mut self, number: u8) -> Result<Object, String> {
        let bytes = self.context(number)?;
        let four: [u8; 4] = bytes
            .try_into()
            .map_err(|_| format!("an object identifier is 4 bytes, not {}", bytes.len()))?;
        Ok(Object::decode(four))
    }

    fn unsigned(&mut self, number: u8) -> Result<u32, String> {
        let n = unsigned(self.context(number)?)?;
        u32::try_from(n).map_err(|_| format!("{n} is out of range here"))
    }

    /// An application-tagged enumerated value.
    fn enumerated(&mut self) -> Result<u64, String> {
        match self.value(0)? {
            Value::Enumerated(n) => Ok(n),
            other => Err(format!("an enumerated value was due, not {other:?}")),
        }
    }

    /// Values until the closing tag `until`, which is read too.
    fn values(&mut self, until: u8, depth: usize) -> Result<Vec<Value>, String> {
        let mut out = Vec::new();
        loop {
            let t = self.peek()?;
            if t.context && t.shape == Shape::Close {
                if t.number != until {
                    return Err(format!("closing tag {until} was due, not {}", shown(t)));
                }
                self.tag()?;
                return Ok(out);
            }
            out.push(self.value(depth)?);
        }
    }

    /// One value: an application-tagged primitive, a context-tagged one, or a structure inside opening and
    /// closing tags.
    fn value(&mut self, depth: usize) -> Result<Value, String> {
        let t = self.tag()?;
        match t.shape {
            Shape::Close => Err(format!("a value was due, not {}", shown(t))),
            Shape::Open => {
                if depth >= MAX_DEPTH {
                    return Err(format!("values nest more than {MAX_DEPTH} deep"));
                }
                self.values(t.number, depth + 1).map(Value::List)
            }
            Shape::Data(len) if t.context => Ok(Value::Tagged(self.b.take(len)?.to_vec())),
            Shape::Data(len) if t.number == 1 => match len {
                0 => Ok(Value::Boolean(false)),
                1 => Ok(Value::Boolean(true)),
                n => Err(format!("a boolean is 0 or 1, not {n}")),
            },
            Shape::Data(len) => {
                let data = self.b.take(len)?;
                primitive(t.number, data)
            }
        }
    }
}

fn shown(t: Tag) -> String {
    let class = if t.context { "context" } else { "application" };
    match t.shape {
        Shape::Open => format!("opening tag {}", t.number),
        Shape::Close => format!("closing tag {}", t.number),
        Shape::Data(_) => format!("{class} tag {}", t.number),
    }
}

fn unsigned(data: &[u8]) -> Result<u64, String> {
    if data.is_empty() || data.len() > 8 {
        return Err(format!("an unsigned number is 1 to 8 bytes, not {}", data.len()));
    }
    Ok(data.iter().fold(0u64, |n, b| (n << 8) | u64::from(*b)))
}

fn signed(data: &[u8]) -> Result<i64, String> {
    if data.is_empty() || data.len() > 8 {
        return Err(format!("a signed number is 1 to 8 bytes, not {}", data.len()));
    }
    let negative = data.first().is_some_and(|b| b & 0x80 != 0);
    let start = if negative { -1i64 } else { 0 };
    Ok(data.iter().fold(start, |n, b| (n << 8) | i64::from(*b)))
}

fn exactly<const N: usize>(data: &[u8], what: &str) -> Result<[u8; N], String> {
    data.try_into()
        .map_err(|_| format!("{what} is {N} bytes, not {}", data.len()))
}

/// An application-tagged primitive's value, from its tag number and data.
fn primitive(number: u8, data: &[u8]) -> Result<Value, String> {
    Ok(match number {
        0 if data.is_empty() => Value::Null,
        0 => return Err("a null has no data".to_owned()),
        2 => Value::Unsigned(unsigned(data)?),
        3 => Value::Signed(signed(data)?),
        4 => Value::Real(f32::from_be_bytes(exactly(data, "a real")?)),
        5 => Value::Double(f64::from_be_bytes(exactly(data, "a double")?)),
        6 => Value::Octets(data.to_vec()),
        7 => Value::Text(text(data)?),
        8 => {
            let (&unused, bits) = data.split_first().ok_or("a bit string has at least one byte")?;
            if unused > 7 || (bits.is_empty() && unused != 0) {
                return Err(format!("a bit string cannot leave {unused} bits unused"));
            }
            let count = bits.len() * 8 - usize::from(unused);
            Value::Bits(
                (0..count)
                    .map(|i| bits.get(i / 8).is_some_and(|b| b >> (7 - i % 8) & 1 == 1))
                    .collect(),
            )
        }
        9 => Value::Enumerated(unsigned(data)?),
        10 => Value::Date(exactly(data, "a date")?),
        11 => Value::Time(exactly(data, "a time")?),
        12 => Value::Object(Object::decode(exactly(data, "an object identifier")?)),
        n => return Err(format!("application tag {n} is not a BACnet type")),
    })
}

/// A character string, by its character set: UTF-8 (0), UCS-4 (3), UCS-2 (4) or ISO 8859-1 (5). Others are
/// read as `None`.
fn text(data: &[u8]) -> Result<Option<String>, String> {
    let (&set, bytes) = data
        .split_first()
        .ok_or("a character string has at least one byte")?;
    Ok(match set {
        0 => Some(String::from_utf8_lossy(bytes).into_owned()),
        3 => Some(
            bytes
                .chunks(4)
                .map(|c| {
                    let mut four = [0u8; 4];
                    for (slot, b) in four.iter_mut().zip(c) {
                        *slot = *b;
                    }
                    char::from_u32(u32::from_be_bytes(four)).unwrap_or(char::REPLACEMENT_CHARACTER)
                })
                .collect(),
        ),
        4 => {
            let units: Vec<u16> = bytes
                .chunks(2)
                .map(|c| {
                    u16::from_be_bytes([c.first().copied().unwrap_or(0), c.get(1).copied().unwrap_or(0)])
                })
                .collect();
            Some(String::from_utf16_lossy(&units))
        }
        5 => Some(bytes.iter().map(|b| char::from(*b)).collect()),
        _ => None,
    })
}

/// ReadProperty's answer: the value of the property asked for.
pub(crate) fn read_property_ack(body: &[u8], asked: &Reference) -> Result<Value, String> {
    let mut t = Tags::new(body);
    let object = t.object(0)?;
    let property = t.unsigned(1)?;
    let index = t.optional(2)?.map(unsigned).transpose()?;
    if object != asked.object || property != asked.property || index != asked.index.map(u64::from) {
        return Err(format!(
            "the answer is about {} {}, where {} was asked",
            object.shown(),
            names::property_name(property),
            asked.shown()
        ));
    }
    t.expect(3, Shape::Open)?;
    let values = t.values(3, 0)?;
    if !t.done() {
        return Err("bytes follow the value".to_owned());
    }
    Ok(Value::of(values))
}

/// What one property read gave: its value, or the error class and code the device gave for it.
pub(crate) type Read = Result<Value, (u32, u32)>;

/// ReadPropertyMultiple's answer: for each reference asked for, what it gave.
pub(crate) fn read_property_multiple_ack(body: &[u8], asked: &[Reference]) -> Result<Vec<Read>, String> {
    let mut got: Vec<(Reference, Read)> = Vec::new();
    let mut t = Tags::new(body);
    while !t.done() {
        let object = t.object(0)?;
        t.expect(1, Shape::Open)?;
        loop {
            if t.peek()?.shape == Shape::Close {
                t.expect(1, Shape::Close)?;
                break;
            }
            let property = t.unsigned(2)?;
            let index = t.optional(3)?.map(unsigned).transpose()?;
            let index = index.map(|i| u32::try_from(i).unwrap_or(u32::MAX));
            let next = t.tag()?;
            let read = match next {
                Tag {
                    number: 4,
                    context: true,
                    shape: Shape::Open,
                } => Ok(Value::of(t.values(4, 0)?)),
                Tag {
                    number: 5,
                    context: true,
                    shape: Shape::Open,
                } => {
                    let class = t.enumerated()?;
                    let code = t.enumerated()?;
                    t.expect(5, Shape::Close)?;
                    Err((
                        u32::try_from(class).unwrap_or(u32::MAX),
                        u32::try_from(code).unwrap_or(u32::MAX),
                    ))
                }
                other => return Err(format!("a value or an error was due, not {}", shown(other))),
            };
            if got.len() >= asked.len() {
                return Err("the answer has more results than were asked for".to_owned());
            }
            got.push((
                Reference {
                    object,
                    property,
                    index,
                },
                read,
            ));
        }
    }
    asked
        .iter()
        .map(|r| {
            got.iter()
                .position(|(g, _)| g == r)
                .map(|i| got.swap_remove(i).1)
                .ok_or_else(|| format!("the answer leaves out {}", r.shown()))
        })
        .collect()
}

/// The hostile-input tests' door (see `crate::hostile`): `bytes` read as a datagram from a device, and what it
/// carries as each answer, its values rendered as JSON.
pub(crate) fn replay(bytes: &[u8]) {
    let asked = [
        Reference {
            object: Object { kind: 0, instance: 1 },
            property: 85,
            index: None,
        },
        Reference {
            object: Object { kind: 0, instance: 1 },
            property: 111,
            index: None,
        },
        Reference {
            object: Object { kind: 8, instance: 7 },
            property: 76,
            index: Some(0),
        },
    ];
    let render = |v: &Value| v.json().to_string();
    let answer_to = |apdu: &[u8]| {
        if let Ok(Answer::Ack { body, .. }) = answer(apdu) {
            for r in &asked {
                if let Ok(v) = read_property_ack(body, r) {
                    render(&v);
                }
            }
            if let Ok(reads) = read_property_multiple_ack(body, &asked) {
                for v in reads.iter().flatten() {
                    render(v);
                }
            }
        }
    };
    if let Ok(Incoming::Apdu { apdu, .. }) = incoming(bytes) {
        answer_to(apdu);
    }
    // And the bytes as an APDU, and as a service's body, as a datagram rarely gets that far.
    answer_to(bytes);
    let mut t = Tags::new(bytes);
    if let Ok(values) = t.values(3, 0) {
        render(&Value::of(values));
    }
    for r in &asked {
        let _ = read_property_ack(bytes, r);
    }
    let _ = read_property_multiple_ack(bytes, &asked);
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn r(kind: u16, instance: u32, property: u32) -> Reference {
        Reference {
            object: Object { kind, instance },
            property,
            index: None,
        }
    }

    #[test]
    fn read_property_is_the_standards_own_example() {
        // ASHRAE 135, Annex F: the Present_Value of Analog Input 5, and its answer, 72.4.
        let ai5 = r(0, 5, 85);
        assert_eq!(
            read_property(1, &ai5),
            [0x00, 0x05, 0x01, 0x0c, 0x0c, 0, 0, 0, 5, 0x19, 0x55]
        );
        let ack = [
            0x30, 0x01, 0x0c, 0x0c, 0, 0, 0, 5, 0x19, 0x55, 0x3e, 0x44, 0x42, 0x90, 0xcc, 0xcd, 0x3f,
        ];
        let Answer::Ack {
            invoke: 1,
            service: 12,
            body,
        } = answer(&ack).unwrap()
        else {
            panic!()
        };
        let value = read_property_ack(body, &ai5).unwrap();
        assert_eq!(value, Value::Real(72.4));
        assert_eq!(value.json().to_string(), "72.4");
        // An answer about another property is not this one's.
        assert!(
            read_property_ack(body, &r(0, 6, 85))
                .unwrap_err()
                .contains("analog-input:6")
        );
    }

    #[test]
    fn read_property_multiple_is_the_standards_own_example() {
        // Annex F: Present_Value and Reliability of Analog Input 16.
        let asked = [r(0, 16, 85), r(0, 16, 103)];
        assert_eq!(
            read_property_multiple(1, &asked),
            [
                0x00, 0x05, 0x01, 0x0e, 0x0c, 0, 0, 0, 16, 0x1e, 0x09, 0x55, 0x09, 0x67, 0x1f
            ]
        );
        let body = [
            0x0c, 0, 0, 0, 16, 0x1e, 0x29, 0x55, 0x4e, 0x44, 0x42, 0x90, 0xcc, 0xcd, 0x4f, 0x29, 0x67, 0x4e,
            0x91, 0x00, 0x4f, 0x1f,
        ];
        assert_eq!(
            read_property_multiple_ack(&body, &asked).unwrap(),
            [Ok(Value::Real(72.4)), Ok(Value::Enumerated(0))]
        );
        // Results come back matched to what was asked, whatever their order; an error stays with its property.
        let swapped = [
            0x0c, 0, 0, 0, 16, 0x1e, 0x29, 0x67, 0x5e, 0x91, 0x02, 0x91, 0x20, 0x5f, 0x29, 0x55, 0x4e, 0x44,
            0x42, 0x90, 0xcc, 0xcd, 0x4f, 0x1f,
        ];
        assert_eq!(
            read_property_multiple_ack(&swapped, &asked).unwrap(),
            [Ok(Value::Real(72.4)), Err((2, 32))]
        );
        assert!(read_property_multiple_ack(&body, &[r(0, 17, 85)]).is_err());
    }

    #[test]
    fn values_of_each_type_are_read() {
        let read = |bytes: &[u8]| {
            let mut t = Tags::new(bytes);
            Value::of(t.values(3, 0).unwrap()).json().to_string()
        };
        assert_eq!(read(&[0x11, 0x3f]), "true");
        assert_eq!(read(&[0x22, 0x01, 0x2c, 0x3f]), "300");
        assert_eq!(read(&[0x31, 0xfb, 0x3f]), "-5");
        assert_eq!(read(&[0x91, 0x01, 0x3f]), "1");
        assert_eq!(
            read(&[0x75, 0x06, 0x00, b'Z', b'o', b'n', b'e', b'4', 0x3f]),
            "\"Zone4\""
        );
        assert_eq!(read(&[0x73, 0x04, 0x00, 0xe9, 0x3f]), "\"\u{e9}\"");
        assert_eq!(read(&[0x82, 0x04, 0b0100_0000, 0x3f]), "[false,true,false,false]");
        assert_eq!(
            read(&[0x55, 0x08, 0x40, 0x09, 0x21, 0xfb, 0x54, 0x44, 0x2d, 0x18, 0x3f]),
            "3.141592653589793"
        );
        assert_eq!(read(&[0xa4, 126, 12, 8, 2, 0x3f]), "\"2026-12-08\"");
        assert_eq!(read(&[0xb4, 13, 5, 255, 255, 0x3f]), "\"13:05:*.*\"");
        assert_eq!(read(&[0xc4, 0x00, 0x00, 0x00, 0x05, 0x3f]), "\"analog-input:5\"");
        assert_eq!(read(&[0x00, 0x44, 0x41, 0xac, 0, 0, 0x3f]), "[null,21.5]");
        assert_eq!(
            read(&[0x0e, 0x21, 0x07, 0x0f, 0x1a, 0x01, 0x02, 0x3f]),
            "[[7],\"0102\"]"
        );
        // Not a value: a reserved type, a length past the end, a closing tag of the wrong number, nesting too deep.
        for bad in [
            &[0xd1, 0x00, 0x3f][..],
            &[0x44, 0x41, 0x3f],
            &[0x21, 0x01, 0x4f],
            &[0x0e; 40],
        ] {
            assert!(Tags::new(bad).values(3, 0).is_err(), "{bad:02x?}");
        }
    }

    #[test]
    fn writes_are_tagged_as_the_standard_says() {
        let av3 = r(2, 3, 85);
        assert_eq!(
            write_property(7, &av3, &Value::Real(22.5), Some(8)).unwrap(),
            [
                0x00, 0x05, 0x07, 0x0f, 0x0c, 0x00, 0x80, 0x00, 0x03, 0x19, 0x55, 0x3e, 0x44, 0x41, 0xb4, 0,
                0, 0x3f, 0x49, 0x08
            ]
        );
        assert_eq!(
            &write_property(1, &av3, &Value::Null, Some(8)).unwrap()[11..],
            [0x3e, 0x00, 0x3f, 0x49, 0x08]
        );
        assert_eq!(
            &write_property(1, &av3, &Value::Enumerated(1), None).unwrap()[11..],
            [0x3e, 0x91, 0x01, 0x3f]
        );
        assert_eq!(
            &write_property(1, &av3, &Value::Signed(-200), None).unwrap()[11..],
            [0x3e, 0x32, 0xff, 0x38, 0x3f]
        );
        assert_eq!(
            &write_property(1, &av3, &Value::Unsigned(300), None).unwrap()[11..],
            [0x3e, 0x22, 0x01, 0x2c, 0x3f]
        );
        assert_eq!(
            &write_property(1, &av3, &Value::Text(Some("Hall".to_owned())), None).unwrap()[11..],
            [0x3e, 0x75, 0x05, 0x00, b'H', b'a', b'l', b'l', 0x3f]
        );
        assert_eq!(signed_bytes(-1), [0xff]);
        assert_eq!(signed_bytes(128), [0x00, 0x80]);
        assert_eq!(signed_bytes(-129), [0xff, 0x7f]);
        assert_eq!(signed(&signed_bytes(i64::MIN)).unwrap(), i64::MIN);
    }

    #[test]
    fn datagrams_carry_the_route_to_a_device_behind_a_router() {
        let apdu = [0x00, 0x05, 0x01, 0x0c];
        assert_eq!(
            datagram(None, &apdu),
            [0x81, 0x0a, 0x00, 0x0a, 0x01, 0x04, 0x00, 0x05, 0x01, 0x0c]
        );
        let routed = datagram(
            Some(&Route {
                network: 5,
                address: vec![12],
            }),
            &apdu,
        );
        assert_eq!(routed[4..11], [0x01, 0x24, 0x00, 0x05, 0x01, 12, 0xff]);
        // An answer passed back by the router says where it came from.
        let back = [
            0x81, 0x0a, 0x00, 0x0e, 0x01, 0x08, 0x00, 0x05, 0x01, 12, 0x20, 0x01, 0x0f, 0x00,
        ];
        assert_eq!(
            incoming(&back[..13]).unwrap_err(),
            "its BVLC header says 14 bytes, but 13 came"
        );
        let Incoming::Apdu { from, apdu } = incoming(&back).unwrap() else {
            panic!()
        };
        assert_eq!(
            from,
            Some(Route {
                network: 5,
                address: vec![12]
            })
        );
        assert_eq!(
            answer(apdu).unwrap(),
            Answer::Done {
                invoke: 1,
                service: 15
            }
        );
        // A router that cannot reach the network says so.
        let refused = [0x81, 0x0a, 0x00, 0x0a, 0x01, 0x80, 0x03, 0x01, 0x00, 0x05];
        assert_eq!(
            incoming(&refused).unwrap(),
            Incoming::Unreachable {
                network: 5,
                reason: 1
            }
        );
    }

    #[test]
    fn refusals_are_read() {
        assert_eq!(
            answer(&[0x50, 0x03, 0x0c, 0x91, 0x01, 0x91, 0x1f]).unwrap(),
            Answer::Error {
                invoke: 3,
                service: 12,
                class: 1,
                code: 31
            }
        );
        assert_eq!(
            answer(&[0x60, 0x03, 0x09]).unwrap(),
            Answer::Reject { invoke: 3, reason: 9 }
        );
        assert_eq!(
            answer(&[0x71, 0x03, 0x04]).unwrap(),
            Answer::Abort { invoke: 3, reason: 4 }
        );
        assert_eq!(
            answer(&[0x38, 0x03, 0x00, 0x04, 0x0c]).unwrap(),
            Answer::Segmented { invoke: 3 }
        );
        assert_eq!(answer(&[0x10, 0x08]).unwrap(), Answer::Other);
        assert!(answer(&[0x50, 0x03]).is_err());
    }

    #[test]
    fn random_bytes_never_break_the_reader() {
        let mut state = 0x853c_49e6_748f_ea9bu64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let tags = [
            0x0c, 0x1e, 0x1f, 0x29, 0x4e, 0x4f, 0x3e, 0x3f, 0x44, 0x91, 0x75, 0x82, 0x55, 0x0e, 0x0f, 0xf9,
        ];
        for _ in 0..50_000 {
            let len = (next() % 120) as usize;
            let bytes: Vec<u8> = (0..len)
                .map(|_| {
                    let n = next();
                    if n % 3 == 0 {
                        tags[(n >> 8) as usize % tags.len()]
                    } else {
                        (n >> 16) as u8
                    }
                })
                .collect();
            replay(&bytes);
            let mut framed = vec![0x81, 0x0a, 0, 0, 0x01, 0x00, 0x30, 0x01, 0x0e];
            framed.extend_from_slice(&bytes);
            let n = framed.len() as u16;
            framed[2..4].copy_from_slice(&n.to_be_bytes());
            replay(&framed);
        }
    }
}
