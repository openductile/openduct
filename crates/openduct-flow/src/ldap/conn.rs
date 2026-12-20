// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A connection to an LDAP server (RFC 4511): TLS from the start (`ldaps://`) or after StartTLS (`ldap://`, unless
//! the credential says `security: none`), signed in with a simple bind, then searches, adds, changes and deletes -
//! each a message of its own, its answer read with its size and time bounded. The server's address is checked as
//! every other step's is: not this machine's own network unless allowed.

use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use super::ber::{self, Ber};
use crate::apps::Credential;
use crate::storage::{Places, net};

/// The largest message read, and the most bytes of entries one search gives.
const MAX_MESSAGE: usize = 16 * 1024 * 1024;
pub(crate) const MAX_ENTRY_BYTES: usize = 16 * 1024 * 1024;
/// How long one request may take, its answer read.
const REQUEST_TIME: Duration = Duration::from_secs(60);
const START_TLS: &str = "1.3.6.1.4.1.1466.20037";

trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}

/// How the connection is kept private.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Security {
    Tls,
    StartTls,
    None,
}

/// Where a credential's server is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Address {
    pub host: String,
    pub port: u16,
    pub security: Security,
}

/// A credential's `url` (`ldaps://host:636`, `ldap://host:389`) and `security`.
pub(crate) fn address(credential: &Credential) -> Result<Address, String> {
    let url = credential
        .fields
        .get("url")
        .map(|u| u.trim())
        .filter(|u| !u.is_empty())
        .ok_or("the ldap credential has no url: ldaps://host:636, or ldap://host:389")?;
    let (secure, rest) = if let Some(r) = url.strip_prefix("ldaps://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("ldap://") {
        (false, r)
    } else {
        return Err(format!("{url:?}: an ldaps:// or ldap:// address"));
    };
    let hostport = rest.trim_end_matches('/');
    if hostport.contains(['/', '?', '@', '#']) {
        return Err(format!(
            "{url:?}: the server alone, as ldaps://ldap.example.com - who signs in goes in bind_dn and password"
        ));
    }
    let (host, port) = match hostport.rsplit_once(':') {
        Some((h, p)) if !h.ends_with(']') || hostport.starts_with('[') => {
            let port = p
                .parse::<u16>()
                .map_err(|_| format!("{url:?}: the port is not a number"))?;
            (h.to_owned(), port)
        }
        _ => (hostport.to_owned(), if secure { 636 } else { 389 }),
    };
    net::host_ok(&host)?;
    let said = credential
        .fields
        .get("security")
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    let security = match (secure, said.as_deref()) {
        (true, None | Some("tls")) => Security::Tls,
        (true, Some(other)) => {
            return Err(format!(
                "security: an ldaps:// address is TLS from the start, not {other}"
            ));
        }
        (false, None | Some("starttls")) => Security::StartTls,
        (false, Some("tls")) => Security::Tls,
        (false, Some("none")) => Security::None,
        (false, Some(other)) => return Err(format!("security: starttls, tls or none - not {other:?}")),
    };
    Ok(Address { host, port, security })
}

/// What a request's answer said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Outcome {
    pub code: i64,
    pub message: String,
}

/// An entry a search found: its name and its attributes' values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    pub dn: String,
    pub attributes: Vec<(String, Vec<Vec<u8>>)>,
}

/// A connection, signed in.
pub(crate) struct Conn {
    stream: Box<dyn Io>,
    next: i64,
    host: String,
}

impl std::fmt::Debug for Conn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Conn")
            .field("host", &self.host)
            .finish_non_exhaustive()
    }
}

/// An LDAP result code in words, for the ones a workflow meets.
fn said(code: i64) -> &'static str {
    match code {
        1 => "operations error",
        2 => "protocol error",
        3 => "time limit exceeded",
        8 => "stronger sign-in required",
        10 => "referral: the entry is on another server",
        11 => "the server's own limit",
        13 => "TLS required",
        16 => "no such attribute",
        17 => "undefined attribute type",
        19 => "constraint violation",
        20 => "the attribute already has that value",
        21 => "invalid attribute syntax",
        32 => "no such entry",
        34 => "invalid distinguished name",
        48 => "inappropriate sign-in",
        49 => "the user or password was not accepted",
        50 => "not allowed for this user",
        51 => "busy",
        52 => "unavailable",
        53 => "unwilling to perform",
        64 => "naming violation",
        65 => "object class violation",
        66 => "not allowed on an entry that has entries under it",
        67 => "not allowed on the entry's name",
        68 => "the entry already exists",
        _ => "refused",
    }
}

/// An answer that is not a success, as an error.
pub(crate) fn refused(what: &str, o: &Outcome) -> String {
    let message: String = o.message.chars().take(300).collect();
    let more = if message.trim().is_empty() {
        String::new()
    } else {
        format!(": {message}")
    };
    format!("{what}: LDAP said {} ({}){more}", said(o.code), o.code)
}

fn outcome(op: &Ber) -> Result<Outcome, String> {
    let items = op.items();
    let code = items
        .first()
        .and_then(Ber::number)
        .ok_or("an answer without a result code")?;
    Ok(Outcome {
        code,
        message: items.get(2).map(Ber::text).unwrap_or_default(),
    })
}

impl Conn {
    /// A connection to the credential's server, signed in with its `bind_dn` and `password` (or none: anonymous).
    pub(crate) async fn open(credential: &Credential, places: &Places) -> Result<Self, String> {
        let mut conn = Self::connect(credential, places).await?;
        conn.bind(credential).await?;
        Ok(conn)
    }

    /// A connection to the credential's server, private as it says (TLS, StartTLS or, when it says so, none), not
    /// yet signed in.
    pub(crate) async fn connect(credential: &Credential, places: &Places) -> Result<Self, String> {
        let address = address(credential)?;
        let (tcp, _) = net::connect(&address.host, address.port, places.allow_private).await?;
        let ca = credential.fields.get("ca").map(String::as_str);
        let conn = match address.security {
            Security::Tls => {
                let config = net::tls_config(ca)?;
                Self::over(
                    Box::new(net::tls(tcp, &config, &address.host).await?),
                    &address.host,
                )
            }
            Security::None => Self::over(Box::new(tcp), &address.host),
            Security::StartTls => {
                let mut plain = Self::over(Box::new(tcp), &address.host);
                let asked = Ber::Constructed(0x77, vec![Ber::Primitive(0x80, START_TLS.as_bytes().to_vec())]);
                let answer = plain.request(asked, 0x78).await?;
                let o = outcome(&answer)?;
                if o.code != 0 {
                    return Err(refused(&format!("{} would not start TLS", address.host), &o));
                }
                let config = net::tls_config(ca)?;
                let Self { stream, next, host } = plain;
                Self {
                    stream: Box::new(net::tls(stream, &config, &host).await?),
                    next,
                    host,
                }
            }
        };
        Ok(conn)
    }

    /// A simple bind as `dn` with `password`, and what the server said (49: the name or the password was not
    /// accepted). An empty password is never sent: a directory takes it as signing in as nobody (RFC 4513, 5.1.2),
    /// and answers that it worked.
    pub(crate) async fn bind_as(&mut self, dn: &str, password: &str) -> Result<Outcome, String> {
        if dn.trim().is_empty() || password.is_empty() {
            return Ok(Outcome {
                code: 49,
                message: String::new(),
            });
        }
        let bind = Ber::Constructed(
            0x60,
            vec![
                Ber::integer(3),
                Ber::octets(dn),
                Ber::Primitive(0x80, password.as_bytes().to_vec()),
            ],
        );
        let answer = self.request(bind, 0x61).await?;
        outcome(&answer)
    }

    fn over(stream: Box<dyn Io>, host: &str) -> Self {
        Self {
            stream,
            next: 1,
            host: host.to_owned(),
        }
    }

    async fn bind(&mut self, credential: &Credential) -> Result<(), String> {
        let Some(dn) = credential
            .fields
            .get("bind_dn")
            .map(|d| d.trim().to_owned())
            .filter(|d| !d.is_empty())
        else {
            return Ok(()); // anonymous: what the server lets anyone read
        };
        let password = credential
            .fields
            .get("password")
            .filter(|p| !p.is_empty())
            .ok_or("the ldap credential names a bind_dn but no password")?;
        let bind = Ber::Constructed(
            0x60,
            vec![
                Ber::integer(3),
                Ber::octets(dn),
                Ber::Primitive(0x80, password.as_bytes().to_vec()),
            ],
        );
        let answer = self.request(bind, 0x61).await?;
        let o = outcome(&answer)?;
        if o.code != 0 {
            return Err(refused(&format!("signing in to {}", self.host), &o));
        }
        Ok(())
    }

    async fn send(&mut self, op: Ber) -> Result<i64, String> {
        let id = self.next;
        self.next = if self.next >= i64::from(i32::MAX) {
            1
        } else {
            self.next + 1
        };
        let message = Ber::sequence(vec![Ber::integer(id), op]).encode();
        self.stream
            .write_all(&message)
            .await
            .map_err(|e| format!("{} could not be written to: {e}", self.host))?;
        Ok(id)
    }

    /// The next message: its id and its operation.
    async fn receive(&mut self) -> Result<(i64, Ber), String> {
        let mut head = vec![0u8; 2];
        self.read_exact(&mut head).await?;
        let more = match head.get(1) {
            Some(b) if b & 0x80 != 0 => usize::from(b & 0x7f),
            _ => 0,
        };
        if more > 4 {
            return Err(format!("{} answered in a way LDAP does not", self.host));
        }
        let mut digits = vec![0u8; more];
        self.read_exact(&mut digits).await?;
        head.extend_from_slice(&digits);
        let (tag, start, len) = ber::header(&head)?.ok_or("a message cut short")?;
        if tag != ber::SEQUENCE || len > MAX_MESSAGE {
            return Err(format!(
                "{} answered in a way LDAP does not, or too much",
                self.host
            ));
        }
        let mut body = vec![0u8; len];
        self.read_exact(&mut body).await?;
        head.truncate(start);
        head.extend_from_slice(&body);
        let message = ber::decode(&head).map_err(|e| format!("{}: {e}", self.host))?;
        let items = message.items();
        let (Some(id), Some(op)) = (items.first().and_then(Ber::number), items.get(1)) else {
            return Err(format!("{} sent a message without its id", self.host));
        };
        if id == 0 {
            // A notice of disconnection: the server is closing the connection.
            let o = outcome(op).unwrap_or(Outcome {
                code: 52,
                message: String::new(),
            });
            return Err(refused(&format!("{} closed the connection", self.host), &o));
        }
        Ok((id, op.clone()))
    }

    async fn read_exact(&mut self, into: &mut [u8]) -> Result<(), String> {
        self.stream
            .read_exact(into)
            .await
            .map(|_| ())
            .map_err(|e| format!("{} could not be read: {e}", self.host))
    }

    /// Sends `op` and gives the answer of tag `answer`.
    async fn request(&mut self, op: Ber, answer: u8) -> Result<Ber, String> {
        let host = self.host.clone();
        tokio::time::timeout(REQUEST_TIME, async {
            let id = self.send(op).await?;
            loop {
                let (got, op) = self.receive().await?;
                if got != id {
                    continue;
                }
                if op.tag() != answer {
                    return Err(format!("{host} gave an answer of another kind"));
                }
                return Ok(op);
            }
        })
        .await
        .map_err(|_| format!("{host} did not answer in time"))?
    }

    /// Asks `op` (an add, change or delete) and gives what the server said.
    pub(crate) async fn change(&mut self, op: Ber, answer: u8) -> Result<Outcome, String> {
        let got = self.request(op, answer).await?;
        outcome(&got)
    }

    /// A search: the entries found (at most `limit`), whether there were more, and the referrals to other servers.
    pub(crate) async fn search(
        &mut self,
        request: Ber,
        limit: usize,
    ) -> Result<(Vec<Entry>, bool, Vec<String>), String> {
        let host = self.host.clone();
        tokio::time::timeout(REQUEST_TIME, async {
            let id = self.send(request).await?;
            let (mut entries, mut referrals, mut bytes, mut more) = (Vec::new(), Vec::new(), 0usize, false);
            loop {
                let (got, op) = self.receive().await?;
                if got != id {
                    continue;
                }
                match op.tag() {
                    0x64 => {
                        if entries.len() >= limit {
                            more = true;
                            continue;
                        }
                        bytes += op.encode().len();
                        if bytes > MAX_ENTRY_BYTES {
                            return Err(format!(
                                "more than {} MiB of entries: ask for fewer attributes, or a lower limit",
                                MAX_ENTRY_BYTES / 1024 / 1024
                            ));
                        }
                        entries.push(entry(&op)?);
                    }
                    0x73 => referrals.extend(op.items().iter().take(100).map(Ber::text)),
                    0x65 => {
                        let o = outcome(&op)?;
                        return match o.code {
                            0 => Ok((entries, more, referrals)),
                            4 => Ok((entries, true, referrals)),
                            _ => Err(refused("the search", &o)),
                        };
                    }
                    _ => return Err(format!("{host} gave an answer of another kind")),
                }
            }
        })
        .await
        .map_err(|_| format!("{host} did not answer the search in time"))?
    }

    /// Says goodbye: the server closes the connection.
    pub(crate) async fn unbind(mut self) {
        let _ = tokio::time::timeout(
            Duration::from_secs(2),
            self.send(Ber::Primitive(0x42, Vec::new())),
        )
        .await;
    }
}

fn entry(op: &Ber) -> Result<Entry, String> {
    let items = op.items();
    let dn = items.first().map(Ber::text).ok_or("an entry without its name")?;
    let attributes = items
        .get(1)
        .map(|a| {
            a.items()
                .iter()
                .map(|pair| {
                    let p = pair.items();
                    let name = p.first().map(Ber::text).unwrap_or_default();
                    let values = p
                        .get(1)
                        .map(|v| v.items().iter().map(|x| x.bytes().to_vec()).collect())
                        .unwrap_or_default();
                    (name, values)
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Entry { dn, attributes })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn cred(fields: &[(&str, &str)]) -> Credential {
        Credential {
            kind: "ldap".to_owned(),
            fields: fields
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
        }
    }

    #[test]
    fn an_address_is_read_with_its_security() {
        let a = address(&cred(&[("url", "ldaps://ldap.example.com")])).unwrap();
        assert_eq!(
            (a.host.as_str(), a.port, a.security),
            ("ldap.example.com", 636, Security::Tls)
        );
        let a = address(&cred(&[("url", "ldap://dc1.example.com:3268/")])).unwrap();
        assert_eq!(
            (a.port, a.security),
            (3268, Security::StartTls),
            "StartTLS unless it says"
        );
        let a = address(&cred(&[("url", "ldap://10.0.0.5"), ("security", "none")])).unwrap();
        assert_eq!((a.port, a.security), (389, Security::None));
        for (url, says) in [
            ("http://ldap.example.com", "ldaps:// or ldap://"),
            ("ldaps://admin:pw@ldap.example.com", "bind_dn and password"),
            ("ldaps://ldap.example.com/dc=example", "the server alone"),
            ("ldap://ldap.example.com:port", "not a number"),
        ] {
            let why = address(&cred(&[("url", url)])).unwrap_err();
            assert!(why.contains(says), "{url}: {why}");
        }
        assert!(
            address(&cred(&[("url", "ldaps://x.example.com"), ("security", "none")]))
                .unwrap_err()
                .contains("TLS from the start")
        );
        assert!(address(&cred(&[])).unwrap_err().contains("no url"));
    }

    #[test]
    fn a_refusal_says_what_ldap_said_in_words() {
        let o = Outcome {
            code: 49,
            message: "80090308: LdapErr: DSID-0C09044E".to_owned(),
        };
        assert_eq!(
            refused("signing in to dc1", &o),
            "signing in to dc1: LDAP said the user or password was not accepted (49): 80090308: LdapErr: DSID-0C09044E"
        );
        let entry = entry(&Ber::Constructed(
            0x64,
            vec![
                Ber::octets("uid=ann,dc=example,dc=com"),
                Ber::sequence(vec![Ber::sequence(vec![
                    Ber::octets("mail"),
                    Ber::Constructed(ber::SET, vec![Ber::octets("ann@example.com")]),
                ])]),
            ],
        ))
        .unwrap();
        assert_eq!(
            entry.attributes,
            vec![("mail".to_owned(), vec![b"ann@example.com".to_vec()])]
        );
    }
}
