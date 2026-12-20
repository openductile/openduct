// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! How an event reaches each kind of destination: a webhook's POST, signed; a syslog message (RFC 5424) framed by
//! its length (RFC 6587's octet counting, as RFC 5425 has it over TLS) on a connection kept open; a Sentry
//! envelope, sent to the project its DSN names.

use std::fmt::Write as _;
use std::time::Duration;

use ring::hmac;
use serde_json::{Value, json};
use tokio::io::{AsyncWrite, AsyncWriteExt};

use super::{Destination, Kind, MOST_EVENT};
use crate::outbound::{TIMEOUT, read, secure_address, trusted};

/// The largest CA a syslog destination is given.
const MOST_CA: usize = 64 * 1024;
/// How long connecting to a syslog server may take.
const CONNECTING: Duration = Duration::from_secs(10);

type Connection = Box<dyn AsyncWrite + Send + Sync + Unpin>;

/// Sends one destination's events, keeping what it can between them (a syslog connection).
pub(crate) struct Sender {
    kind: Kind,
    address: String,
    port: u16,
    tls: bool,
    ca: String,
    secret: Option<String>,
    node: String,
    connection: Option<Connection>,
}

impl Sender {
    pub(crate) fn new(d: &Destination, secret: Option<String>, node: &str) -> Self {
        Self {
            kind: d.kind,
            address: d.address.clone(),
            port: d.port,
            tls: d.tls,
            ca: d.ca.clone(),
            secret,
            node: node.to_owned(),
            connection: None,
        }
    }

    /// `event` sent once; why not, if it was not.
    pub(crate) async fn deliver(&mut self, event: &Value) -> Result<(), String> {
        let body = body_of(event);
        match self.kind {
            Kind::Webhook => webhook(&self.address, self.secret.as_deref(), event, &body).await,
            Kind::Sentry => sentry(self.secret.as_deref().unwrap_or_default(), &self.node, event).await,
            Kind::Syslog => {
                let line = syslog_line(event, &self.node, &body, &now_iso());
                let framed = format!("{} {line}", line.len());
                if self.connection.is_none() {
                    self.connection = Some(self.connect().await?);
                }
                let Some(connection) = self.connection.as_mut() else {
                    return Err("no connection".to_owned());
                };
                let sent = tokio::time::timeout(TIMEOUT, async {
                    connection.write_all(framed.as_bytes()).await?;
                    connection.flush().await
                })
                .await;
                match sent {
                    Ok(Ok(())) => Ok(()),
                    // A connection that failed is dropped: the next try makes a new one.
                    Ok(Err(e)) => {
                        self.connection = None;
                        Err(format!("syslog {}:{}: {e}", self.address, self.port))
                    }
                    Err(_) => {
                        self.connection = None;
                        Err(format!("syslog {}:{}: it took too long", self.address, self.port))
                    }
                }
            }
        }
    }

    async fn connect(&self) -> Result<Connection, String> {
        let place = format!("syslog {}:{}", self.address, self.port);
        let tcp = tokio::time::timeout(
            CONNECTING,
            tokio::net::TcpStream::connect((self.address.as_str(), self.port)),
        )
        .await
        .map_err(|_| format!("{place}: connecting took too long"))?
        .map_err(|e| format!("{place}: cannot connect ({e})"))?;
        if !self.tls {
            return Ok(Box::new(tcp));
        }
        let config = openduct_connect::sql::tls_config("require", Some(self.ca.as_str()), None)?
            .ok_or_else(|| format!("{place}: no TLS"))?;
        let name = rustls::pki_types::ServerName::try_from(self.address.clone())
            .map_err(|_| format!("{place}: not a name TLS can check"))?;
        let tls = tokio::time::timeout(
            CONNECTING,
            tokio_rustls::TlsConnector::from(config).connect(name, tcp),
        )
        .await
        .map_err(|_| format!("{place}: TLS took too long"))?
        .map_err(|e| format!("{place}: TLS refused ({e})"))?;
        Ok(Box::new(tls))
    }
}

/// Whether `d` (and the secret given for it) can be sent to.
pub(crate) fn check(d: &Destination, secret: Option<&str>) -> Result<(), String> {
    match d.kind {
        Kind::Webhook => {
            if d.address.len() > 2048 || !secure_address(&d.address) {
                return Err(
                    "address: the webhook's https:// address (http:// only to this machine)".to_owned(),
                );
            }
        }
        Kind::Syslog => {
            let host_ok = !d.address.is_empty()
                && d.address.len() <= 253
                && d.address
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || ".-:".contains(c));
            if !host_ok {
                return Err("address: the syslog server's host name or address".to_owned());
            }
            if d.port == 0 {
                return Err("port: the syslog server's port (6514 for TLS, 601 or 514 for TCP)".to_owned());
            }
            if d.ca.len() > MOST_CA {
                return Err(format!("ca: at most {MOST_CA} bytes"));
            }
            if !d.ca.is_empty() {
                use rustls::pki_types::CertificateDer;
                use rustls::pki_types::pem::PemObject;
                let certificates = CertificateDer::pem_slice_iter(d.ca.as_bytes())
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| "ca: PEM certificates".to_owned())?;
                if certificates.is_empty() {
                    return Err("ca: PEM certificates".to_owned());
                }
                openduct_connect::sql::tls_config("require", Some(d.ca.as_str()), None)?;
            }
        }
        Kind::Sentry => {
            if let Some(dsn) = secret {
                Dsn::parse(dsn)?;
            }
        }
    }
    Ok(())
}

/// The event as sent: whole, or - past [`MOST_EVENT`] - what says what it was.
pub(crate) fn body_of(event: &Value) -> String {
    let body = event.to_string();
    if body.len() <= MOST_EVENT {
        return body;
    }
    json!({ "type": event["type"], "node": event["node"], "cut short": format!("an event of more than {MOST_EVENT} bytes") })
        .to_string()
}

fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// The webhook's signature of `body` sent at `timestamp`: HMAC-SHA256 of `<timestamp>.<body>`, in hexadecimal.
pub(crate) fn signature(secret: &str, timestamp: &str, body: &str) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    hex(hmac::sign(&key, format!("{timestamp}.{body}").as_bytes()).as_ref())
}

async fn webhook(address: &str, secret: Option<&str>, event: &Value, body: &str) -> Result<(), String> {
    let timestamp = chrono::Utc::now().timestamp().to_string();
    let mut request = trusted()?
        .post(address)
        .header("content-type", "application/json")
        .header("x-openduct-event", event["type"].as_str().unwrap_or("event"))
        .header("x-openduct-timestamp", &timestamp)
        .body(body.to_owned());
    if let Some(secret) = secret {
        request = request.header(
            "x-openduct-signature",
            format!("sha256={}", signature(secret, &timestamp, body)),
        );
    }
    let (status, _) = read(request, 64 * 1024).await?;
    if (200..300).contains(&status) {
        Ok(())
    } else {
        Err(format!("the webhook answered {status}"))
    }
}

/// How bad an event is, as syslog says it: 3 error, 5 notice, 6 informational.
fn severity(event: &Value) -> u8 {
    match event["type"].as_str() {
        Some("run") if event.pointer("/run/status") == Some(&json!("failed")) => 3,
        Some("audit") if event.pointer("/entry/done") == Some(&json!(false)) => 5,
        _ => 6,
    }
}

/// A syslog message (RFC 5424) of `event`, its JSON `body` the message: facility local0, the severity it has.
pub(crate) fn syslog_line(event: &Value, node: &str, body: &str, at: &str) -> String {
    // HOSTNAME is printable US-ASCII, no space, at most 255.
    let host: String = node.chars().filter(|c| c.is_ascii_graphic()).take(255).collect();
    let host = if host.is_empty() { "-".to_owned() } else { host };
    let id = event["type"]
        .as_str()
        .filter(|t| matches!(*t, "audit" | "run" | "test"))
        .unwrap_or("event");
    format!(
        "<{}>1 {at} {host} openduct - {id} - {body}",
        16 * 8 + u16::from(severity(event))
    )
}

/// A Sentry project's DSN: where its envelopes go and the key they carry.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Dsn {
    pub key: String,
    pub envelope: String,
}

impl Dsn {
    /// `https://<key>@<host>[:<port>]/[<path>/]<project>`, checked.
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let refused =
            || "secret: the Sentry project's DSN, as https://<key>@o0.ingest.sentry.io/<project>".to_owned();
        let url = reqwest::Url::parse(text.trim()).map_err(|_| refused())?;
        if !secure_address(text.trim()) || url.query().is_some() || url.fragment().is_some() {
            return Err(refused());
        }
        let key = url.username();
        if key.len() < 16 || key.len() > 64 || !key.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(refused());
        }
        let path = url.path().trim_end_matches('/');
        let (prefix, project) = path.rsplit_once('/').ok_or_else(refused)?;
        if project.is_empty() || project.len() > 20 || !project.chars().all(|c| c.is_ascii_digit()) {
            return Err(refused());
        }
        let host = url.host_str().ok_or_else(refused)?;
        let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
        Ok(Self {
            key: key.to_owned(),
            envelope: format!("{}://{host}{port}{prefix}/api/{project}/envelope/", url.scheme()),
        })
    }
}

/// What a Sentry issue says of `event`.
fn sentry_message(event: &Value) -> (String, &'static str) {
    match event["type"].as_str() {
        Some("run") => {
            let run = &event["run"];
            let name = run
                .pointer("/workflow/name")
                .or_else(|| run.get("workflow"))
                .and_then(Value::as_str)
                .unwrap_or("a workflow");
            match run["status"].as_str() {
                Some("failed") => (
                    format!(
                        "{name} failed at {}: {}",
                        run["step"].as_str().unwrap_or("a step"),
                        run["error"].as_str().unwrap_or_default()
                    ),
                    "error",
                ),
                status => (format!("{name}: {}", status.unwrap_or("finished")), "info"),
            }
        }
        Some("audit") => {
            let entry = &event["entry"];
            let level = if entry["done"] == json!(false) {
                "warning"
            } else {
                "info"
            };
            (
                format!(
                    "{} ({})",
                    entry["action"].as_str().unwrap_or("a request"),
                    entry["answered"]
                ),
                level,
            )
        }
        _ => (
            event["said"]
                .as_str()
                .unwrap_or("an event from OpenDuct")
                .to_owned(),
            "info",
        ),
    }
}

/// A Sentry envelope of `event`, with event id `id`.
pub(crate) fn envelope(event: &Value, node: &str, id: &str, at: &str) -> String {
    let (message, level) = sentry_message(event);
    let message: String = message.chars().take(8192).collect();
    let payload = json!({
        "event_id": id, "timestamp": chrono::Utc::now().timestamp(), "platform": "other", "level": level,
        "logger": "openduct", "server_name": node,
        "message": { "formatted": message },
        "tags": { "type": event["type"], "status": event.pointer("/run/status").cloned().unwrap_or(Value::Null) },
        "extra": { "event": serde_json::from_str::<Value>(&body_of(event)).unwrap_or(Value::Null) },
    })
    .to_string();
    format!(
        "{}\n{}\n{payload}\n",
        json!({ "event_id": id, "sent_at": at }),
        json!({ "type": "event", "length": payload.len() })
    )
}

async fn sentry(dsn: &str, node: &str, event: &Value) -> Result<(), String> {
    let dsn = Dsn::parse(dsn)?;
    let mut id = [0u8; 16];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut id)
        .map_err(|_| "the system gave no random bytes")?;
    let request = trusted()?
        .post(&dsn.envelope)
        .header("content-type", "application/x-sentry-envelope")
        .header(
            "x-sentry-auth",
            format!(
                "Sentry sentry_version=7, sentry_key={}, sentry_client=openduct/{}",
                dsn.key,
                env!("CARGO_PKG_VERSION")
            ),
        )
        .body(envelope(event, node, &hex(&id), &now_iso()));
    let (status, _) = read(request, 64 * 1024).await?;
    if (200..300).contains(&status) {
        Ok(())
    } else {
        Err(format!("Sentry answered {status}"))
    }
}
