// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A BACnet/IP client for one device: confirmed requests over UDP, one at a time, each answer matched to its
//! request by invoke ID and by where it came from. Datagrams that are not an answer to the request in hand are
//! left unread; one that never comes is a timeout.

use std::net::SocketAddr;
use std::time::Duration;

use tokio::net::UdpSocket;
use tokio::time::{Instant, timeout_at};

use super::codec::{
    self, Answer, Incoming, MAX_APDU, MAX_DATAGRAM, Object, READ_PROPERTY, READ_PROPERTY_MULTIPLE, Reference,
    Route, Value, WRITE_PROPERTY,
};
use super::names;

/// Why a request did not give what it asked for.
#[derive(Debug)]
pub(super) enum Failure {
    /// Asking again will not help: the device has no such object, refuses the value, and so on.
    Lasting(String),
    /// It may next time: no answer, the device busy, a router that cannot reach it now.
    Passing(String),
}

/// Where the device is, and how to reach it.
#[derive(Debug, Clone)]
pub(super) struct Target {
    pub(super) host: String,
    pub(super) port: u16,
    /// The network and address of a device behind a BACnet router; `host` is then the router.
    pub(super) route: Option<Route>,
    /// The UDP port to send from and listen on; 0 for any free one.
    pub(super) local_port: u16,
    /// The device's instance number, checked before anything else is asked.
    pub(super) instance: Option<u32>,
}

impl Target {
    pub(super) fn shown(&self) -> String {
        let mut s = format!("bacnet://{}:{}", self.host, self.port);
        if let Some(r) = &self.route {
            s.push_str(&format!(
                " network {} address {}",
                r.network,
                address_shown(&r.address)
            ));
        }
        if let Some(i) = self.instance {
            s.push_str(&format!(" device {i}"));
        }
        s
    }
}

pub(super) fn address_shown(address: &[u8]) -> String {
    match address {
        [one] => one.to_string(),
        many => format!(
            "0x{}",
            many.iter().map(|b| format!("{b:02x}")).collect::<String>()
        ),
    }
}

/// An answer, kept past the datagram it came in.
#[derive(Debug)]
enum Reply {
    Done,
    Ack(Vec<u8>),
    Segmented,
    Error { class: u32, code: u32 },
    Reject(u8),
    Abort(u8),
}

/// The properties one ReadPropertyMultiple asks for at first; fewer if the device's answers will not fit.
const BATCH: usize = 16;

#[derive(Debug)]
pub(super) struct Client {
    socket: UdpSocket,
    peer: SocketAddr,
    route: Option<Route>,
    invoke: u8,
    wait: Duration,
    /// Properties asked for in one ReadPropertyMultiple; 0 once the device has refused that service, so each is
    /// read with ReadProperty.
    batch: usize,
}

impl Client {
    /// A socket to the device, and, when its instance is given, a check that it is that device.
    pub(super) async fn connect(target: &Target, wait: Duration) -> Result<Self, Failure> {
        let peer = tokio::net::lookup_host((target.host.as_str(), target.port))
            .await
            .map_err(|e| Failure::Passing(format!("cannot find {}: {e}", target.host)))?
            .find(SocketAddr::is_ipv4)
            .ok_or_else(|| {
                Failure::Passing(format!("{} has no IPv4 address (BACnet/IP is IPv4)", target.host))
            })?;
        let socket = UdpSocket::bind(("0.0.0.0", target.local_port))
            .await
            .map_err(|e| Failure::Lasting(format!("cannot listen on UDP port {}: {e}", target.local_port)))?;
        socket
            .connect(peer)
            .await
            .map_err(|e| Failure::Passing(format!("cannot reach {peer}: {e}")))?;
        let mut client = Self {
            socket,
            peer,
            route: target.route.clone(),
            invoke: 0,
            wait,
            batch: BATCH,
        };
        if let Some(instance) = target.instance {
            let me = Reference {
                object: Object {
                    kind: 8,
                    instance: Object::WILDCARD,
                },
                property: 75,
                index: None,
            };
            let found = match client.read_one(&me).await {
                Ok(found) => found,
                Err(Failure::Lasting(reason)) => {
                    return Err(Failure::Lasting(format!(
                        "cannot check that the device at {peer} is device {instance}: {reason} (devices before \
                         BACnet protocol revision 4 do not answer for device {}; leave out device_instance)",
                        Object::WILDCARD
                    )));
                }
                Err(passing) => return Err(passing),
            };
            let expected = Object { kind: 8, instance };
            match found {
                Value::Object(o) if o == expected => {}
                Value::Object(o) => {
                    return Err(Failure::Lasting(format!(
                        "the device at {peer} is {}, not {}: is url right?",
                        o.shown(),
                        expected.shown()
                    )));
                }
                other => {
                    return Err(Failure::Lasting(format!(
                        "the device at {peer} gave {} as its identifier",
                        other.json()
                    )));
                }
            }
        }
        Ok(client)
    }

    /// Send one confirmed request, built with its invoke ID, and wait for its answer.
    async fn ask(
        &mut self,
        service: u8,
        request: impl FnOnce(u8) -> Vec<u8>,
        doing: &str,
    ) -> Result<Reply, Failure> {
        self.invoke = self.invoke.wrapping_add(1);
        let invoke = self.invoke;
        let apdu = request(invoke);
        if apdu.len() > MAX_APDU {
            return Err(Failure::Lasting(format!(
                "{doing} takes {} bytes, more than one BACnet/IP request carries",
                apdu.len()
            )));
        }
        let datagram = codec::datagram(self.route.as_ref(), &apdu);
        self.socket
            .send(&datagram)
            .await
            .map_err(|e| Failure::Passing(format!("cannot send to {}: {e}", self.peer)))?;
        let deadline = Instant::now() + self.wait;
        let mut buf = vec![0u8; MAX_DATAGRAM];
        loop {
            let n = match timeout_at(deadline, self.socket.recv(&mut buf)).await {
                Err(_) => {
                    return Err(Failure::Passing(format!(
                        "the device did not answer {doing} within {:?}",
                        self.wait
                    )));
                }
                Ok(Err(e)) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
                    return Err(Failure::Passing(format!(
                        "nothing answers on {} (its UDP port is closed)",
                        self.peer
                    )));
                }
                Ok(Err(e)) => {
                    return Err(Failure::Passing(format!(
                        "reading from {} failed: {e}",
                        self.peer
                    )));
                }
                Ok(Ok(n)) => n,
            };
            let Some(datagram) = buf.get(..n) else {
                continue;
            };
            let apdu = match codec::incoming(datagram) {
                Ok(Incoming::Apdu { from, apdu }) if from == self.route => apdu,
                Ok(Incoming::Unreachable { network, reason })
                    if self.route.as_ref().is_some_and(|r| r.network == network) =>
                {
                    return Err(Failure::Passing(format!(
                        "the BACnet router at {} cannot reach network {network} (reason {reason})",
                        self.peer
                    )));
                }
                // Another device's, a broadcast, or not BACnet: not this request's answer.
                _ => continue,
            };
            let reply = match codec::answer(apdu) {
                Ok(Answer::Done {
                    invoke: i,
                    service: s,
                }) if i == invoke && s == service => Reply::Done,
                Ok(Answer::Ack {
                    invoke: i,
                    service: s,
                    body,
                }) if i == invoke && s == service => Reply::Ack(body.to_vec()),
                Ok(Answer::Segmented { invoke: i }) if i == invoke => Reply::Segmented,
                Ok(Answer::Error {
                    invoke: i,
                    class,
                    code,
                    ..
                }) if i == invoke => Reply::Error { class, code },
                Ok(Answer::Reject { invoke: i, reason }) if i == invoke => Reply::Reject(reason),
                Ok(Answer::Abort { invoke: i, reason }) if i == invoke => Reply::Abort(reason),
                _ => continue,
            };
            return Ok(reply);
        }
    }

    /// One property, with ReadProperty.
    async fn read_one(&mut self, r: &Reference) -> Result<Value, Failure> {
        let doing = format!("reading {}", r.shown());
        match self
            .ask(READ_PROPERTY, |i| codec::read_property(i, r), &doing)
            .await?
        {
            Reply::Ack(body) => codec::read_property_ack(&body, r).map_err(|e| {
                Failure::Passing(format!("the device's answer to {doing} could not be read: {e}"))
            }),
            Reply::Segmented | Reply::Abort(1 | 4 | 11) => Err(Failure::Lasting(format!(
                "the answer to {doing} is too long for one datagram, and OpenDuct does not take answers in \
                 segments: read one element of it with index"
            ))),
            other => Err(failure(other, &doing)),
        }
    }

    /// The properties `refs`, in their order: several to a request while the device takes ReadPropertyMultiple,
    /// fewer when its answers would not fit, and one at a time if it does not take it at all.
    pub(super) async fn read(&mut self, refs: &[Reference]) -> Result<Vec<Value>, Failure> {
        let mut out = Vec::with_capacity(refs.len());
        while out.len() < refs.len() {
            let rest = refs.get(out.len()..).unwrap_or_default();
            if self.batch == 0 {
                let Some(r) = rest.first() else { break };
                out.push(self.read_one(r).await?);
                continue;
            }
            let chunk = rest.get(..self.batch.min(rest.len())).unwrap_or_default();
            let doing = format!("reading {} properties", chunk.len());
            match self
                .ask(
                    READ_PROPERTY_MULTIPLE,
                    |i| codec::read_property_multiple(i, chunk),
                    &doing,
                )
                .await?
            {
                Reply::Ack(body) => {
                    let reads = codec::read_property_multiple_ack(&body, chunk).map_err(|e| {
                        Failure::Passing(format!("the device's answer to {doing} could not be read: {e}"))
                    })?;
                    for (r, read) in chunk.iter().zip(reads) {
                        out.push(read.map_err(|(class, code)| {
                            refused(class, code, &format!("reading {}", r.shown()))
                        })?);
                    }
                }
                // ReadPropertyMultiple is not a service the device has.
                Reply::Reject(9) | Reply::Error { class: 5, .. } => {
                    tracing::info!(device = %self.peer, "the device does not take ReadPropertyMultiple; reading one property at a time");
                    self.batch = 0;
                }
                // The answer would not fit in one datagram: ask for fewer at a time.
                Reply::Segmented | Reply::Abort(1 | 4 | 11) => {
                    self.batch = (chunk.len() / 2).max(1);
                    if chunk.len() == 1 {
                        self.batch = 0;
                    }
                }
                other => return Err(failure(other, &doing)),
            }
        }
        Ok(out)
    }

    /// Write `value` to the property `r`, at `priority` when given.
    pub(super) async fn write(
        &mut self,
        r: &Reference,
        value: &Value,
        priority: Option<u8>,
    ) -> Result<(), Failure> {
        let request = codec::write_property(0, r, value, priority).map_err(Failure::Lasting)?;
        let doing = format!("writing {}", r.shown());
        match self
            .ask(
                WRITE_PROPERTY,
                |i| {
                    let mut request = request;
                    if let Some(slot) = request.get_mut(2) {
                        *slot = i;
                    }
                    request
                },
                &doing,
            )
            .await?
        {
            Reply::Done => Ok(()),
            other => Err(failure(other, &doing)),
        }
    }
}

/// An Error PDU's class and code as a failure: a busy device, its resources and its communication pass; the rest
/// last.
fn refused(class: u32, code: u32, doing: &str) -> Failure {
    let why = format!("the device refused {doing}: {}", names::error(class, code));
    if matches!(class, 3 | 7) || (class == 0 && matches!(code, 2 | 3 | 25)) || code == 30 {
        Failure::Passing(why)
    } else {
        Failure::Lasting(why)
    }
}

fn failure(reply: Reply, doing: &str) -> Failure {
    match reply {
        Reply::Error { class, code } => refused(class, code, doing),
        Reply::Reject(reason) => {
            Failure::Lasting(format!("the device rejected {doing}: {}", names::reject(reason)))
        }
        Reply::Abort(reason) => {
            Failure::Passing(format!("the device aborted {doing}: {}", names::abort(reason)))
        }
        Reply::Segmented => Failure::Lasting(format!(
            "the device answered {doing} in segments, which OpenDuct does not take"
        )),
        Reply::Done | Reply::Ack(_) => {
            Failure::Passing(format!("the device answered {doing} with another service"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_say_whether_asking_again_may_help() {
        assert!(
            matches!(refused(1, 31, "reading x"), Failure::Lasting(m) if m == "the device refused reading x: unknown object (object error)")
        );
        assert!(matches!(refused(0, 3, "x"), Failure::Passing(m) if m.contains("device busy")));
        assert!(matches!(refused(3, 0, "x"), Failure::Passing(_)));
        assert!(
            matches!(refused(2, 40, "x"), Failure::Lasting(m) if m.contains("write access denied (property error)"))
        );
        assert!(
            matches!(failure(Reply::Reject(4), "x"), Failure::Lasting(m) if m == "the device rejected x: invalid tag")
        );
        assert!(
            matches!(failure(Reply::Abort(9), "x"), Failure::Passing(m) if m.contains("out of resources"))
        );
        assert_eq!(address_shown(&[12]), "12");
        assert_eq!(address_shown(&[10, 0, 0, 7, 0xba, 0xc0]), "0x0a000007bac0");
    }
}
