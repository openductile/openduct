// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A NATS client, as much of one as the `device_connect` connector and agents' device tools need: connect (TLS when
//! the server asks or the address says `tls://`; signed in by token, user and password, NKey, or a `.creds` file),
//! subscribe, publish, and ask (a request, answered on an inbox subject; with no one listening, the server says so
//! at once). One task per connection reads and writes it, answers the server's pings and pings it in turn; a
//! connection that ends says why, and whoever uses it connects again.

pub(crate) mod nkey;
pub(crate) mod proto;

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::BytesMut;
use serde_json::{Value as Json, json};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadHalf, WriteHalf};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

use self::proto::Incoming;

/// The port NATS listens on unless told otherwise.
pub(crate) const PORT: u16 = 4222;
/// The largest message taken, whatever the server allows.
const MAX_PAYLOAD: usize = 64 * 1024 * 1024;
/// Messages waiting for a subscriber: past this, reading the connection waits.
pub(crate) const QUEUE: usize = 1_024;
/// How often the server is pinged; two pings unanswered end the connection.
const PING_EVERY: Duration = Duration::from_secs(30);
/// The subscription every answer to a request comes in on.
const INBOX_SID: u64 = 1;

/// How the client signs in.
pub(crate) enum Auth {
    None,
    Token(String),
    User {
        username: String,
        password: String,
    },
    NKey(nkey::UserKey),
    /// A `.creds` file: the user's JWT, and the key that signs for it.
    Jwt {
        jwt: String,
        key: nkey::UserKey,
    },
}

impl std::fmt::Debug for Auth {
    // Never a token, password, seed or JWT.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::None => "None",
            Self::Token(_) => "Token",
            Self::User { .. } => "User",
            Self::NKey(_) => "NKey",
            Self::Jwt { .. } => "Jwt",
        })
    }
}

/// Where and how to connect.
#[derive(Debug, Clone)]
pub(crate) struct Options {
    pub(crate) host: String,
    pub(crate) port: u16,
    /// TLS from the start (`tls://`), or when the server asks.
    pub(crate) tls: Option<Arc<rustls::ClientConfig>>,
    pub(crate) auth: Arc<Auth>,
    /// The client's name, as the server's monitoring shows it.
    pub(crate) name: String,
    /// How long connecting may take.
    pub(crate) wait: Duration,
}

/// A message for a subscription.
#[derive(Debug)]
pub(crate) struct Message {
    pub(crate) subject: String,
    /// Where to answer it, when it is a request (read by the tests' devices; a device's side is not built here).
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) reply: Option<String>,
    pub(crate) payload: Vec<u8>,
}

/// Why a request got no answer.
#[derive(Debug, PartialEq)]
pub(crate) enum NoAnswer {
    /// No one listens on the subject (the server said so).
    NoOne,
    /// No answer within the time given.
    Late,
    /// The connection ended, after the request may have been sent.
    Lost(String),
}

/// What the connection's task is asked to do.
#[derive(Debug)]
enum Out {
    Bytes(Vec<u8>),
    /// Ping, and say when the server has answered: it has read everything written before.
    Ping(oneshot::Sender<()>),
}

/// Who waits for the answer to a request.
type Waiter = oneshot::Sender<Result<Vec<u8>, NoAnswer>>;

#[derive(Debug, Default)]
struct Shared {
    subs: Mutex<HashMap<u64, mpsc::Sender<Message>>>,
    pending: Mutex<HashMap<u64, Waiter>>,
    /// What the server refused without ending the connection (a subscription its permissions do not allow), since
    /// last asked.
    refused: Mutex<Vec<String>>,
    /// Why the connection ended.
    ended: Mutex<Option<String>>,
}

/// One connection to a NATS server.
#[derive(Debug)]
pub(crate) struct Client {
    out: mpsc::Sender<Out>,
    shared: Arc<Shared>,
    inbox: String,
    next: AtomicU64,
    max_payload: usize,
    task: JoinHandle<()>,
}

trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}

fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Client {
    /// Connect and sign in. A failure says whether trying again may help (`false`: the network) or not (`true`: a
    /// refused sign-in, a certificate not accepted).
    pub(crate) async fn connect(o: &Options) -> Result<Self, (bool, String)> {
        let (reader, writer, buf, max_payload) =
            tokio::time::timeout(o.wait, handshake(o)).await.map_err(|_| {
                (
                    false,
                    format!("the NATS server did not answer within {:?}", o.wait),
                )
            })??;
        let mut id = [0u8; 12];
        ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut id)
            .map_err(|_| (true, "no randomness for the inbox".to_owned()))?;
        let inbox = format!(
            "_INBOX.{}",
            id.iter().map(|b| format!("{b:02x}")).collect::<String>()
        );
        let shared = Arc::new(Shared::default());
        let (out, rx) = mpsc::channel(QUEUE);
        let task = tokio::spawn(run(
            reader,
            writer,
            buf,
            max_payload,
            rx,
            Arc::clone(&shared),
            inbox.clone(),
        ));
        let client = Self {
            out,
            shared,
            inbox,
            next: AtomicU64::new(INBOX_SID + 1),
            max_payload,
            task,
        };
        client
            .send(proto::subscribe(&format!("{}.*", client.inbox), None, INBOX_SID))
            .await
            .map_err(|e| (false, e))?;
        Ok(client)
    }

    /// The largest payload the server takes.
    #[cfg(test)]
    pub(crate) fn max_payload(&self) -> usize {
        self.max_payload
    }

    /// Why the connection ended, once it has.
    pub(crate) fn ended(&self) -> Option<String> {
        locked(&self.shared.ended)
            .clone()
            .or_else(|| self.task.is_finished().then(|| "the connection ended".into()))
    }

    async fn send(&self, bytes: Vec<u8>) -> Result<(), String> {
        self.out.send(Out::Bytes(bytes)).await.map_err(|_| {
            self.ended()
                .unwrap_or_else(|| "the NATS connection ended".to_owned())
        })
    }

    /// Subscribe to `subject` (wildcards allowed); its messages come on the receiver, which ends with the
    /// connection.
    #[cfg(test)]
    pub(crate) async fn subscribe(&self, subject: &str) -> Result<mpsc::Receiver<Message>, String> {
        self.subscribe_in(subject, None).await.map(|(_, rx)| rx)
    }

    /// Subscribe to `subject` - in queue `group`, if one is named: the server gives each message to one member of the
    /// group. Its id, to end it by, and its receiver.
    pub(crate) async fn subscribe_in(
        &self,
        subject: &str,
        group: Option<&str>,
    ) -> Result<(u64, mpsc::Receiver<Message>), String> {
        if !proto::subject_fits(subject, true) {
            return Err(format!("{subject:?} is not a NATS subject"));
        }
        if let Some(g) = group.filter(|g| !proto::token_fits(g)) {
            return Err(format!("{g:?} is not a queue group's name"));
        }
        let sid = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel(QUEUE);
        locked(&self.shared.subs).insert(sid, tx);
        self.send(proto::subscribe(subject, group, sid)).await?;
        Ok((sid, rx))
    }

    /// Ask the server to send subscription `sid` nothing more. What it sent before comes still, until [`Self::forget`].
    pub(crate) async fn unsubscribe(&self, sid: u64) -> Result<(), String> {
        self.send(proto::unsubscribe(sid)).await
    }

    /// Subscription `sid` let go: its receiver ends once it has given what had come.
    pub(crate) fn forget(&self, sid: u64) {
        locked(&self.shared.subs).remove(&sid);
    }

    #[cfg(test)]
    pub(crate) async fn publish(&self, subject: &str, payload: &[u8]) -> Result<(), String> {
        self.fits(subject, payload)?;
        self.send(proto::publish(subject, None, payload)).await
    }

    fn fits(&self, subject: &str, payload: &[u8]) -> Result<(), String> {
        if !proto::subject_fits(subject, false) {
            return Err(format!("{subject:?} is not a NATS subject"));
        }
        if payload.len() > self.max_payload {
            return Err(format!(
                "the message is {} bytes, more than the {} the NATS server takes",
                payload.len(),
                self.max_payload
            ));
        }
        Ok(())
    }

    /// Ask on `subject`, and wait up to `wait` for the answer.
    pub(crate) async fn request(
        &self,
        subject: &str,
        payload: &[u8],
        wait: Duration,
    ) -> Result<Vec<u8>, NoAnswer> {
        self.fits(subject, payload).map_err(NoAnswer::Lost)?;
        let token = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        locked(&self.shared.pending).insert(token, tx);
        let reply = format!("{}.{token}", self.inbox);
        if let Err(why) = self.send(proto::publish(subject, Some(&reply), payload)).await {
            locked(&self.shared.pending).remove(&token);
            return Err(NoAnswer::Lost(why));
        }
        match tokio::time::timeout(wait, rx).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(_)) => Err(NoAnswer::Lost(
                self.ended().unwrap_or_else(|| "the NATS connection ended".into()),
            )),
            Err(_) => {
                locked(&self.shared.pending).remove(&token);
                Err(NoAnswer::Late)
            }
        }
    }

    /// Wait until the server has read everything sent so far, and say what it refused meanwhile (a subscription
    /// its permissions do not allow).
    pub(crate) async fn flush(&self, wait: Duration) -> Result<Vec<String>, String> {
        let (tx, rx) = oneshot::channel();
        self.out.send(Out::Ping(tx)).await.map_err(|_| {
            self.ended()
                .unwrap_or_else(|| "the NATS connection ended".to_owned())
        })?;
        match tokio::time::timeout(wait, rx).await {
            Ok(Ok(())) => Ok(std::mem::take(&mut *locked(&self.shared.refused))),
            Ok(Err(_)) => Err(self
                .ended()
                .unwrap_or_else(|| "the NATS connection ended".to_owned())),
            Err(_) => Err(format!("the NATS server did not answer within {wait:?}")),
        }
    }

    pub(crate) fn close(&self) {
        self.task.abort();
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.task.abort();
    }
}

type Halves = (ReadHalf<Box<dyn Io>>, WriteHalf<Box<dyn Io>>, BytesMut, usize);

async fn handshake(o: &Options) -> Result<Halves, (bool, String)> {
    let tcp = TcpStream::connect((o.host.as_str(), o.port))
        .await
        .map_err(|e| (false, format!("cannot connect to the NATS server: {e}")))?;
    let _ = tcp.set_nodelay(true);
    let mut plain: Box<dyn Io> = Box::new(tcp);
    let mut buf = BytesMut::with_capacity(8 * 1024);
    let info = match read_one(&mut plain, &mut buf, MAX_PAYLOAD).await? {
        Incoming::Info(info) => info,
        _ => {
            return Err((
                true,
                "the server did not start as a NATS server does (with INFO)".to_owned(),
            ));
        }
    };
    let asks_tls = info.get("tls_required").and_then(Json::as_bool).unwrap_or(false);
    let stream: Box<dyn Io> = match (&o.tls, asks_tls) {
        (None, false) => plain,
        (None, true) => {
            return Err((
                true,
                "the NATS server asks for TLS: write its address as tls://".to_owned(),
            ));
        }
        (Some(config), _) => {
            let name = rustls::pki_types::ServerName::try_from(o.host.clone())
                .map_err(|_| (true, format!("{} is not a name TLS can check", o.host)))?;
            let tls = tokio_rustls::TlsConnector::from(Arc::clone(config))
                .connect(name, plain)
                .await
                .map_err(|e| crate::tls::failure(&e, "the NATS server"))?;
            Box::new(tls)
        }
    };
    let max_payload = info
        .get("max_payload")
        .and_then(Json::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(1024 * 1024)
        .min(MAX_PAYLOAD);
    let (mut reader, mut writer) = tokio::io::split(stream);
    let hello = connect_line(o, &info, asks_tls || o.tls.is_some())?;
    writer
        .write_all(&hello)
        .await
        .map_err(|e| (false, format!("the NATS connection broke: {e}")))?;
    writer
        .write_all(b"PING\r\n")
        .await
        .map_err(|e| (false, format!("the NATS connection broke: {e}")))?;
    writer
        .flush()
        .await
        .map_err(|e| (false, format!("the NATS connection broke: {e}")))?;
    loop {
        match read_one(&mut reader, &mut buf, max_payload).await? {
            Incoming::Pong => return Ok((reader, writer, buf, max_payload)),
            Incoming::Err(why) => {
                return Err((true, format!("the NATS server refused the connection: {why}")));
            }
            Incoming::Ping => {
                let _ = writer.write_all(b"PONG\r\n").await;
            }
            _ => {}
        }
    }
}

/// `CONNECT {...}`, signed in as `o.auth` says.
fn connect_line(o: &Options, info: &Json, tls: bool) -> Result<Vec<u8>, (bool, String)> {
    let mut hello = json!({
        "verbose": false, "pedantic": false, "tls_required": tls, "name": o.name, "lang": "rust",
        "version": env!("CARGO_PKG_VERSION"), "protocol": 1, "echo": false, "headers": true, "no_responders": true,
    });
    let nonce = || {
        info.get("nonce").and_then(Json::as_str).ok_or_else(|| {
            (
                true,
                "the NATS server sent no nonce to sign: it does not take keys".to_owned(),
            )
        })
    };
    if let Some(fields) = hello.as_object_mut() {
        match o.auth.as_ref() {
            Auth::None => {}
            Auth::Token(token) => {
                fields.insert("auth_token".into(), json!(token));
            }
            Auth::User { username, password } => {
                fields.insert("user".into(), json!(username));
                fields.insert("pass".into(), json!(password));
            }
            Auth::NKey(key) => {
                fields.insert("nkey".into(), json!(key.public()));
                fields.insert("sig".into(), json!(key.sign(nonce()?)));
            }
            Auth::Jwt { jwt, key } => {
                fields.insert("jwt".into(), json!(jwt));
                fields.insert("sig".into(), json!(key.sign(nonce()?)));
            }
        }
    }
    Ok(format!("CONNECT {hello}\r\n").into_bytes())
}

async fn read_one<R: AsyncRead + Unpin>(
    reader: &mut R,
    buf: &mut BytesMut,
    max: usize,
) -> Result<Incoming, (bool, String)> {
    loop {
        if let Some(incoming) = proto::parse(buf, max).map_err(|e| (true, e))? {
            return Ok(incoming);
        }
        let n = reader
            .read_buf(buf)
            .await
            .map_err(|e| (false, format!("the NATS connection broke: {e}")))?;
        if n == 0 {
            return Err((false, "the NATS server closed the connection".to_owned()));
        }
    }
}

/// The connection's one task: what arrives is handed on, what is asked for is written, and the server is pinged.
async fn run(
    mut reader: ReadHalf<Box<dyn Io>>,
    mut writer: WriteHalf<Box<dyn Io>>,
    mut buf: BytesMut,
    max: usize,
    mut rx: mpsc::Receiver<Out>,
    shared: Arc<Shared>,
    inbox: String,
) {
    let mut pings: VecDeque<Option<oneshot::Sender<()>>> = VecDeque::new();
    let mut every = tokio::time::interval_at(tokio::time::Instant::now() + PING_EVERY, PING_EVERY);
    let why = loop {
        // What has arrived already is handed on before more is read.
        match proto::parse(&mut buf, max) {
            Err(why) => break why,
            Ok(Some(incoming)) => {
                match incoming {
                    Incoming::Msg {
                        subject,
                        sid,
                        reply,
                        status,
                        payload,
                    } => {
                        let message = Message {
                            subject,
                            reply,
                            payload,
                        };
                        deliver(&shared, &inbox, sid, status, message).await;
                    }
                    Incoming::Ping => {
                        if let Err(e) = writer.write_all(b"PONG\r\n").await {
                            break format!("the NATS connection broke: {e}");
                        }
                    }
                    Incoming::Pong => {
                        if let Some(Some(waiter)) = pings.pop_front() {
                            let _ = waiter.send(());
                        }
                    }
                    Incoming::Err(why)
                        if why.starts_with("Permissions Violation") || why.starts_with("Invalid") =>
                    {
                        tracing::warn!(%why, "the NATS server refused something");
                        locked(&shared.refused).push(why);
                    }
                    Incoming::Err(why) => break format!("the NATS server ended the connection: {why}"),
                    Incoming::Info(_) | Incoming::Ok => {}
                }
                continue;
            }
            Ok(None) => {}
        }
        tokio::select! {
            read = reader.read_buf(&mut buf) => match read {
                Ok(0) => break "the NATS server closed the connection".to_owned(),
                Ok(_) => {}
                Err(e) => break format!("the NATS connection broke: {e}"),
            },
            asked = rx.recv() => {
                let wrote = match asked {
                    None => break "closed".to_owned(),
                    Some(Out::Bytes(bytes)) => writer.write_all(&bytes).await,
                    Some(Out::Ping(waiter)) => {
                        pings.push_back(Some(waiter));
                        writer.write_all(b"PING\r\n").await
                    }
                };
                if let Err(e) = wrote.and(writer.flush().await) {
                    break format!("the NATS connection broke: {e}");
                }
            }
            _ = every.tick() => {
                if pings.len() >= 2 {
                    break "the NATS server stopped answering pings".to_owned();
                }
                pings.push_back(None);
                if let Err(e) = writer.write_all(b"PING\r\n").await.and(writer.flush().await) {
                    break format!("the NATS connection broke: {e}");
                }
            }
        }
    };
    *locked(&shared.ended) = Some(why.clone());
    locked(&shared.subs).clear();
    for (_, waiter) in locked(&shared.pending).drain() {
        let _ = waiter.send(Err(NoAnswer::Lost(why.clone())));
    }
}

async fn deliver(shared: &Shared, inbox: &str, sid: u64, status: Option<u16>, message: Message) {
    if sid == INBOX_SID {
        let token = message
            .subject
            .strip_prefix(inbox)
            .and_then(|t| t.strip_prefix('.'))
            .and_then(|t| t.parse::<u64>().ok());
        if let Some(waiter) = token.and_then(|t| locked(&shared.pending).remove(&t)) {
            let _ = waiter.send(if status == Some(503) {
                Err(NoAnswer::NoOne)
            } else {
                Ok(message.payload)
            });
        }
        return;
    }
    let Some(tx) = locked(&shared.subs).get(&sid).cloned() else {
        return;
    };
    if tx.send(message).await.is_err() {
        locked(&shared.subs).remove(&sid);
    }
}

/// The hostile-input tests' door (see `crate::hostile`): `bytes` as a NATS server sends them, read as the
/// connection reads them, in pieces of every size.
pub(crate) fn replay(bytes: &[u8]) {
    'pieces: for piece in [1, 7, 512, bytes.len().max(1)] {
        let mut buf = BytesMut::new();
        for chunk in bytes.chunks(piece) {
            buf.extend_from_slice(chunk);
            loop {
                match proto::parse(&mut buf, 1024 * 1024) {
                    Ok(Some(_)) => {}
                    Ok(None) => break,
                    Err(_) => continue 'pieces,
                }
            }
        }
    }
}

#[cfg(any(test, feature = "fake-nats"))]
#[allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::missing_panics_doc)]
pub(crate) mod fake;
#[cfg(test)]
mod tests;
