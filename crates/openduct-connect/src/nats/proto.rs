// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The NATS client protocol's lines (<https://docs.nats.io/reference/reference-protocols/nats-protocol>): what a
//! server sends, parsed from bytes as they arrive, and what a client sends. Text lines ending in CRLF; a message's
//! line gives its payload's length, and the payload follows with its own CRLF.

use bytes::{Buf, BytesMut};
use serde_json::Value as Json;

/// The longest control line taken (the server's own default limit is 4 KiB).
pub(crate) const MAX_LINE: usize = 4_096;
/// The longest subject written or taken.
pub(crate) const MAX_SUBJECT: usize = 256;

/// What a NATS server sends.
#[derive(Debug, PartialEq)]
pub(crate) enum Incoming {
    /// What the server is and asks for: sent first, and again when its cluster changes.
    Info(Json),
    /// A message for a subscription: its subject, the subscription's id, where to answer, the NATS status a
    /// headers block gave (503: no one listens on the subject), and the payload.
    Msg {
        subject: String,
        sid: u64,
        reply: Option<String>,
        status: Option<u16>,
        payload: Vec<u8>,
    },
    Ping,
    Pong,
    Ok,
    /// The server refused something, and says why; most such errors end the connection.
    Err(String),
}

/// The next whole thing the server sent, taken from the front of `buf`; `None` until all of it has arrived. Fails
/// on what is not the protocol, and on a payload over `max_payload` bytes.
pub(crate) fn parse(buf: &mut BytesMut, max_payload: usize) -> Result<Option<Incoming>, String> {
    let Some(end) = buf.windows(2).position(|w| w == b"\r\n") else {
        if buf.len() > MAX_LINE {
            return Err("the NATS server sent a line longer than 4 KiB".to_owned());
        }
        return Ok(None);
    };
    if end > MAX_LINE {
        return Err("the NATS server sent a line longer than 4 KiB".to_owned());
    }
    let line = std::str::from_utf8(buf.get(..end).unwrap_or_default())
        .map_err(|_| "the NATS server sent a line that is not text".to_owned())?
        .to_owned();
    let (op, rest) = line.split_once([' ', '\t']).unwrap_or((line.as_str(), ""));
    let rest = rest.trim();
    let simple = match op.to_ascii_uppercase().as_str() {
        "PING" => Some(Incoming::Ping),
        "PONG" => Some(Incoming::Pong),
        "+OK" => Some(Incoming::Ok),
        "-ERR" => Some(Incoming::Err(rest.trim_matches('\'').chars().take(300).collect())),
        "INFO" => Some(Incoming::Info(
            serde_json::from_str(rest).map_err(|_| "the NATS server's INFO is not JSON".to_owned())?,
        )),
        "MSG" | "HMSG" => None,
        _ => return Err(format!("the NATS server sent {:?}, which is not NATS", clip(op))),
    };
    if let Some(simple) = simple {
        buf.advance(end + 2);
        return Ok(Some(simple));
    }
    let headed = op.eq_ignore_ascii_case("HMSG");
    let words: Vec<&str> = rest.split_ascii_whitespace().collect();
    // MSG subject sid [reply] size; HMSG subject sid [reply] header-size total-size
    let (subject, sid, reply, sizes) = match (headed, words.as_slice()) {
        (false, [s, i, n]) => (*s, *i, None, (0, *n)),
        (false, [s, i, r, n]) => (*s, *i, Some(*r), (0, *n)),
        (true, [s, i, h, n]) => (*s, *i, None, (number(h)?, *n)),
        (true, [s, i, r, h, n]) => (*s, *i, Some(*r), (number(h)?, *n)),
        _ => {
            return Err(format!(
                "the NATS server sent a {op} line that is not one: {:?}",
                clip(&line)
            ));
        }
    };
    let total = number(sizes.1)?;
    let headers = sizes.0;
    if total > max_payload || headers > total {
        return Err(format!(
            "the NATS server sent a message of {total} bytes, more than the {max_payload} taken here"
        ));
    }
    let start = end + 2;
    let Some(whole) = buf.get(start..start + total + 2) else {
        return Ok(None);
    };
    if !whole.ends_with(b"\r\n") {
        return Err("a NATS message's payload is not the length its line gave".to_owned());
    }
    let sid = sid.parse().map_err(|_| {
        format!(
            "the NATS server sent a subscription id that is not one: {:?}",
            clip(sid)
        )
    })?;
    let status = if headed {
        whole.get(..headers).and_then(status_of)
    } else {
        None
    };
    let payload = whole.get(headers..total).unwrap_or_default().to_vec();
    let (subject, reply) = (subject.to_owned(), reply.map(str::to_owned));
    buf.advance(end + 2 + total + 2);
    Ok(Some(Incoming::Msg {
        subject,
        sid,
        reply,
        status,
        payload,
    }))
}

fn number(text: &str) -> Result<usize, String> {
    text.parse().map_err(|_| {
        format!(
            "the NATS server sent a length that is not a number: {:?}",
            clip(text)
        )
    })
}

/// The status of a headers block: `NATS/1.0 503` on its first line, when it has one.
fn status_of(headers: &[u8]) -> Option<u16> {
    let first = headers.split(|b| *b == b'\r').next()?;
    let first = std::str::from_utf8(first).ok()?;
    let rest = first.strip_prefix("NATS/1.0")?.trim_start();
    rest.get(..3)?.parse().ok()
}

fn clip(text: &str) -> String {
    text.chars().take(60).collect()
}

/// Whether `subject` may be written as a subject (or, with `wildcards`, as a subscription's): tokens of printable
/// characters, without spaces, separated by dots, none empty; `*` a whole token and `>` the last.
pub(crate) fn subject_fits(subject: &str, wildcards: bool) -> bool {
    if subject.is_empty() || subject.len() > MAX_SUBJECT {
        return false;
    }
    let tokens: Vec<&str> = subject.split('.').collect();
    tokens.iter().enumerate().all(|(i, t)| {
        !t.is_empty()
            && t.chars().all(|c| c.is_ascii_graphic())
            && match *t {
                "*" => wildcards,
                ">" => wildcards && i == tokens.len() - 1,
                _ => !t.contains(['*', '>']),
            }
    })
}

/// A token a subject is made of (a tenant, a device's id): no dot, no wildcard, no space.
pub(crate) fn token_fits(token: &str) -> bool {
    !token.contains('.') && subject_fits(token, false)
}

/// `PUB subject [reply] size`, the payload and its CRLF.
pub(crate) fn publish(subject: &str, reply: Option<&str>, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(subject.len() + payload.len() + 40);
    out.extend_from_slice(b"PUB ");
    out.extend_from_slice(subject.as_bytes());
    if let Some(reply) = reply {
        out.push(b' ');
        out.extend_from_slice(reply.as_bytes());
    }
    out.extend_from_slice(format!(" {}\r\n", payload.len()).as_bytes());
    out.extend_from_slice(payload);
    out.extend_from_slice(b"\r\n");
    out
}

/// `UNSUB sid`: the server sends the subscription nothing more.
pub(crate) fn unsubscribe(sid: u64) -> Vec<u8> {
    format!("UNSUB {sid}\r\n").into_bytes()
}

/// `SUB subject [queue] sid`.
pub(crate) fn subscribe(subject: &str, group: Option<&str>, sid: u64) -> Vec<u8> {
    match group {
        Some(group) => format!("SUB {subject} {group} {sid}\r\n").into_bytes(),
        None => format!("SUB {subject} {sid}\r\n").into_bytes(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(bytes: &[u8], max: usize) -> Result<Vec<Incoming>, String> {
        let mut buf = BytesMut::from(bytes);
        let mut out = Vec::new();
        while let Some(i) = parse(&mut buf, max)? {
            out.push(i);
        }
        Ok(out)
    }

    #[test]
    fn server_lines_are_read() {
        let got = all(
            b"INFO {\"max_payload\":1048576,\"headers\":true}\r\nPING\r\npong\r\n+OK\r\n-ERR 'Authorization Violation'\r\n",
            1024,
        )
        .unwrap();
        assert_eq!(
            got[0],
            Incoming::Info(serde_json::json!({"max_payload": 1048576, "headers": true}))
        );
        assert_eq!(got[1..3], [Incoming::Ping, Incoming::Pong]);
        assert_eq!(got[3], Incoming::Ok);
        assert_eq!(got[4], Incoming::Err("Authorization Violation".to_owned()));
    }

    #[test]
    fn messages_are_read_with_and_without_reply_and_headers() {
        let got = all(
            b"MSG device-connect.lab.s1.event.hot 7 5\r\nhello\r\nMSG a.b 2 _INBOX.x.1 0\r\n\r\n\
              HMSG _INBOX.x.2 1 16 16\r\nNATS/1.0 503\r\n\r\n\r\nHMSG a 1 r 12 14\r\nNATS/1.0\r\n\r\nhi\r\n",
            1024,
        )
        .unwrap();
        assert_eq!(
            got[0],
            Incoming::Msg {
                subject: "device-connect.lab.s1.event.hot".into(),
                sid: 7,
                reply: None,
                status: None,
                payload: b"hello".to_vec(),
            }
        );
        assert!(
            matches!(&got[1], Incoming::Msg { reply: Some(r), payload, .. } if r == "_INBOX.x.1" && payload.is_empty())
        );
        assert!(matches!(&got[2], Incoming::Msg { status: Some(503), payload, .. } if payload.is_empty()));
        assert!(
            matches!(&got[3], Incoming::Msg { status: None, payload, reply: Some(_), .. } if payload == b"hi")
        );
    }

    #[test]
    fn a_message_split_across_reads_waits_for_its_end() {
        let whole = b"MSG s 1 11\r\nhello world\r\n";
        for cut in 1..whole.len() {
            let mut buf = BytesMut::from(&whole[..cut]);
            assert_eq!(parse(&mut buf, 1024).unwrap(), None, "cut at {cut}");
            buf.extend_from_slice(&whole[cut..]);
            assert!(matches!(
                parse(&mut buf, 1024).unwrap(),
                Some(Incoming::Msg { .. })
            ));
            assert!(buf.is_empty());
        }
    }

    #[test]
    fn what_is_not_nats_is_refused() {
        assert!(all(b"HELLO\r\n", 10).unwrap_err().contains("not NATS"));
        assert!(
            all(b"MSG s 1 999\r\n", 10)
                .unwrap_err()
                .contains("more than the 10")
        );
        assert!(
            all(b"MSG s x 1\r\na\r\n", 10)
                .unwrap_err()
                .contains("subscription id")
        );
        assert!(
            all(b"MSG s 1 2\r\nabc\r\n", 10)
                .unwrap_err()
                .contains("not the length")
        );
        assert!(
            all(b"HMSG s 1 9 3\r\n", 10).is_err(),
            "headers longer than the whole"
        );
        assert!(all(&[b'A'; 5_000], 10).unwrap_err().contains("4 KiB"));
        assert!(all(b"INFO {nope\r\n", 10).unwrap_err().contains("not JSON"));
    }

    #[test]
    fn subjects_and_tokens_are_checked() {
        assert!(subject_fits("device-connect.lab.arm-1.cmd", false));
        assert!(subject_fits("device-connect.lab.*.event.>", true));
        assert!(!subject_fits("device-connect.lab.*.cmd", false));
        assert!(!subject_fits("a..b", true));
        assert!(!subject_fits("a.>.b", true));
        assert!(!subject_fits("a b", false));
        assert!(token_fits("sensor-001"));
        assert!(!token_fits("sensor.1"));
        assert!(!token_fits("*"));
        assert!(!token_fits(""));
    }

    #[test]
    fn client_lines_are_written() {
        assert_eq!(
            publish("a.b", Some("_INBOX.1"), b"hi"),
            b"PUB a.b _INBOX.1 2\r\nhi\r\n"
        );
        assert_eq!(publish("a", None, b""), b"PUB a 0\r\n\r\n");
        assert_eq!(subscribe("a.*", None, 3), b"SUB a.* 3\r\n");
        assert_eq!(subscribe("a.>", Some("od.w-1"), 4), b"SUB a.> od.w-1 4\r\n");
        assert_eq!(unsubscribe(4), b"UNSUB 4\r\n");
    }
}
