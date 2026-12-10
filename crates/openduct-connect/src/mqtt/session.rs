// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! One connection to an MQTT broker, kept up: connecting again after a failure that passes, up to `ATTEMPTS` in a
//! row (waits of half a second, then 1, 2, 4 and 8 seconds), and ending with the reason after one that lasts.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use bytes::BytesMut;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadHalf, WriteHalf};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};
use tokio::time::{Instant, sleep_until, timeout};

use super::codec::{self, Accepted, Incoming, Publish, Version};
use crate::web::ATTEMPTS;

/// The largest MQTT packet read or written.
pub(crate) const MAX_PACKET: usize = 16 * 1024 * 1024;
/// How long connecting may take, the TLS handshake and the MQTT broker's answer included.
const CONNECT_WAIT: Duration = Duration::from_secs(10);
/// The most messages written and not yet acknowledged.
const MAX_INFLIGHT: usize = 100;

/// Where and how to connect.
#[derive(Clone)]
pub(super) struct Options {
    pub host: String,
    pub port: u16,
    pub tls: Option<Arc<rustls::ClientConfig>>,
    pub client_id: String,
    pub username: Option<String>,
    pub password: Option<String>,
    pub keep_alive: Duration,
    pub clean_session: bool,
    pub version: Version,
    /// MQTT 5: how long the MQTT broker keeps the session once the connection ends, in seconds.
    pub session_expiry: u32,
}

impl std::fmt::Debug for Options {
    // Never the password.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Options")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("tls", &self.tls.is_some())
            .field("client_id", &self.client_id)
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}

/// Why a connection ended.
#[derive(Debug)]
enum Failure {
    /// Trying again will not help: a refused login, say.
    Lasting(String),
    /// Trying again may: a dropped connection, say.
    Passing(String),
}

trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}

struct Connection {
    reader: ReadHalf<Box<dyn Io>>,
    writer: WriteHalf<Box<dyn Io>>,
    buf: BytesMut,
    session_present: bool,
    version: Version,
    /// What an MQTT 5 broker said of its limits as it took the connection.
    accepted: Accepted,
}

impl Connection {
    async fn open(o: &Options) -> Result<Self, Failure> {
        timeout(CONNECT_WAIT, Self::handshake(o))
            .await
            .map_err(|_| Failure::Passing("the MQTT broker did not answer within 10 seconds".to_owned()))?
    }

    async fn handshake(o: &Options) -> Result<Self, Failure> {
        let tcp = TcpStream::connect((o.host.as_str(), o.port))
            .await
            .map_err(|e| Failure::Passing(format!("cannot connect to the MQTT broker: {e}")))?;
        let _ = tcp.set_nodelay(true);
        let stream: Box<dyn Io> = match &o.tls {
            None => Box::new(tcp),
            Some(config) => {
                let name = rustls::pki_types::ServerName::try_from(o.host.clone())
                    .map_err(|_| Failure::Lasting(format!("{} is not a name TLS can check", o.host)))?;
                let tls = tokio_rustls::TlsConnector::from(Arc::clone(config))
                    .connect(name, tcp)
                    .await
                    .map_err(tls_failure)?;
                Box::new(tls)
            }
        };
        let (reader, writer) = tokio::io::split(stream);
        let mut conn = Self {
            reader,
            writer,
            buf: BytesMut::with_capacity(8 * 1024),
            session_present: false,
            version: o.version,
            accepted: Accepted::default(),
        };
        let hello = codec::connect(&codec::Connect {
            version: o.version,
            client_id: &o.client_id,
            keep_alive_secs: u16::try_from(o.keep_alive.as_secs()).unwrap_or(u16::MAX),
            clean_session: o.clean_session,
            username: o.username.as_deref(),
            password: o.password.as_deref(),
            session_expiry: o.session_expiry,
            maximum_packet_size: u32::try_from(MAX_PACKET).unwrap_or(u32::MAX),
        })
        .map_err(Failure::Lasting)?;
        conn.send(&hello).await?;
        match (conn.read().await?, o.version) {
            (
                Incoming::ConnAck {
                    session_present,
                    code: 0,
                    accepted,
                    ..
                },
                _,
            ) => {
                if let Some(kept) = accepted.session_expiry
                    && kept < o.session_expiry
                {
                    tracing::warn!(
                        asked = o.session_expiry,
                        kept,
                        "the MQTT broker keeps the session for fewer seconds than session_expiry asks"
                    );
                }
                conn.session_present = session_present;
                conn.accepted = accepted;
                Ok(conn)
            }
            (Incoming::ConnAck { code: 3, .. }, Version::V311) => Err(Failure::Passing(
                "the MQTT broker is not taking connections now".to_owned(),
            )),
            (Incoming::ConnAck { code, .. }, Version::V311) => Err(Failure::Lasting(refused(code))),
            (Incoming::ConnAck { code, reason, .. }, Version::V5) => {
                let why = refused_v5(code, reason.as_deref());
                // Busy, unavailable or over a rate or quota: those pass.
                Err(if matches!(code, 0x88 | 0x89 | 0x97 | 0x9f) {
                    Failure::Passing(why)
                } else {
                    Failure::Lasting(why)
                })
            }
            (
                Incoming::Disconnect {
                    code,
                    reason,
                    server_reference,
                },
                _,
            ) => Err(disconnected(code, reason.as_deref(), server_reference.as_deref())),
            _ => Err(Failure::Lasting(
                "the MQTT broker answered the connection with something else than CONNACK".to_owned(),
            )),
        }
    }

    /// How often to ping: as the MQTT broker says, if it says (MQTT 5's server keep alive), or as asked.
    fn keep_alive(&self, asked: Duration) -> Duration {
        match self.accepted.keep_alive {
            Some(secs) if secs > 0 => Duration::from_secs(u64::from(secs)),
            _ => asked,
        }
    }

    async fn send(&mut self, bytes: &[u8]) -> Result<(), Failure> {
        self.writer.write_all(bytes).await.map_err(broke)?;
        self.writer.flush().await.map_err(broke)
    }

    /// The next packet. Safe to drop part way: what has arrived stays in the buffer.
    async fn read(&mut self) -> Result<Incoming, Failure> {
        loop {
            match codec::decode(&mut self.buf, MAX_PACKET, self.version) {
                Ok(Some(packet)) => return Ok(packet),
                Ok(None) => {}
                Err(e) => {
                    return Err(Failure::Lasting(format!(
                        "the MQTT broker was not understood: {e}"
                    )));
                }
            }
            if self.buf.capacity() == self.buf.len() {
                self.buf.reserve(8 * 1024);
            }
            match self.reader.read_buf(&mut self.buf).await {
                Ok(0) => {
                    return Err(Failure::Passing(
                        "the MQTT broker closed the connection".to_owned(),
                    ));
                }
                Ok(_) => {}
                Err(e) => return Err(broke(e)),
            }
        }
    }
}

fn broke(e: std::io::Error) -> Failure {
    Failure::Passing(format!("the connection to the MQTT broker broke: {e}"))
}

fn tls_failure(e: std::io::Error) -> Failure {
    match crate::tls::failure(&e, "the MQTT broker") {
        (true, reason) => Failure::Lasting(reason),
        (false, reason) => Failure::Passing(reason),
    }
}

fn refused(code: u8) -> String {
    match code {
        1 => "the MQTT broker does not speak MQTT 3.1.1".to_owned(),
        2 => "the MQTT broker refused the client id".to_owned(),
        4 => "the MQTT broker refused the username or password".to_owned(),
        5 => "the MQTT broker refused: not authorised".to_owned(),
        _ => format!("the MQTT broker refused the connection (code {code})"),
    }
}

/// An MQTT 5 broker's refusal of a connection, in words, with the reason it gave.
fn refused_v5(code: u8, reason: Option<&str>) -> String {
    let what = match code {
        0x84 => "the MQTT broker does not speak MQTT 5 (set version: 3.1.1)".to_owned(),
        0x85 => "the MQTT broker refused the client id".to_owned(),
        0x86 => "the MQTT broker refused the username or password".to_owned(),
        0x87 => "the MQTT broker refused: not authorised".to_owned(),
        _ => format!("the MQTT broker refused the connection: {}", words(code)),
    };
    format!("{what} (reason code {code:#04x}){}", said(reason))
}

/// Why an MQTT 5 broker closed the connection (DISCONNECT), and whether connecting again may help.
fn disconnected(code: u8, reason: Option<&str>, server_reference: Option<&str>) -> Failure {
    let mut why = format!(
        "the MQTT broker ended the connection: {} (reason code {code:#04x}){}",
        words(code),
        said(reason)
    );
    if code == 0x8e {
        why.push_str("; another client connected with the same client_id");
    }
    if let Some(other) = server_reference {
        why.push_str(&format!("; it names another server to use: {}", clean(other)));
    }
    // Shutting down, busy, over a rate or quota, an administrator, or a time limit: connecting again may work.
    if matches!(code, 0x00 | 0x89 | 0x8b | 0x8d | 0x96 | 0x97 | 0x98 | 0x9f | 0xa0) {
        Failure::Passing(why)
    } else {
        Failure::Lasting(why)
    }
}

/// An MQTT 5 reason code in words, as the standard names it.
pub(super) fn words(code: u8) -> &'static str {
    match code {
        0x00 => "normal disconnection",
        0x80 => "unspecified error",
        0x81 => "malformed packet",
        0x82 => "protocol error",
        0x83 => "implementation specific error",
        0x84 => "unsupported protocol version",
        0x85 => "client identifier not valid",
        0x86 => "bad user name or password",
        0x87 => "not authorized",
        0x88 => "server unavailable",
        0x89 => "server busy",
        0x8a => "banned",
        0x8b => "server shutting down",
        0x8c => "bad authentication method",
        0x8d => "keep alive timeout",
        0x8e => "session taken over",
        0x8f => "topic filter invalid",
        0x90 => "topic name invalid",
        0x91 => "packet identifier in use",
        0x92 => "packet identifier not found",
        0x93 => "receive maximum exceeded",
        0x94 => "topic alias invalid",
        0x95 => "packet too large",
        0x96 => "message rate too high",
        0x97 => "quota exceeded",
        0x98 => "administrative action",
        0x99 => "payload format invalid",
        0x9a => "retain not supported",
        0x9b => "QoS not supported",
        0x9c => "use another server",
        0x9d => "server moved",
        0x9e => "shared subscriptions not supported",
        0x9f => "connection rate exceeded",
        0xa0 => "maximum connect time",
        0xa1 => "subscription identifiers not supported",
        0xa2 => "wildcard subscriptions not supported",
        _ => "a reason code MQTT 5 does not name",
    }
}

/// The reason text an MQTT 5 broker added, after a colon; nothing when it added none.
pub(super) fn said(reason: Option<&str>) -> String {
    reason.map(|r| format!(": {}", clean(r))).unwrap_or_default()
}

/// Text from the MQTT broker, made safe for a log line: at most 200 characters, control characters as spaces.
fn clean(text: &str) -> String {
    text.chars()
        .take(200)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// Connect, again after a failure that passes; the reason once it cannot.
async fn connect(o: &Options, failures: &mut u32) -> Result<Connection, String> {
    loop {
        match Connection::open(o).await {
            Ok(conn) => {
                *failures = 0;
                return Ok(conn);
            }
            Err(Failure::Lasting(reason)) => return Err(reason),
            Err(Failure::Passing(reason)) => wait_to_retry(failures, reason).await?,
        }
    }
}

/// Wait before connecting again, or the reason when it has failed [`ATTEMPTS`] times in a row.
async fn wait_to_retry(failures: &mut u32, reason: String) -> Result<(), String> {
    *failures += 1;
    if *failures >= ATTEMPTS {
        return Err(reason);
    }
    tracing::warn!(%reason, "MQTT connection lost; connecting again");
    let wait = Duration::from_millis(500) * 2u32.saturating_pow(*failures - 1);
    tokio::time::sleep(wait.min(Duration::from_secs(10))).await;
    Ok(())
}

/// When the next ping is due, and whether the last one is still unanswered.
struct Pinger {
    every: Duration,
    due: Instant,
    waiting: bool,
}

impl Pinger {
    fn new(every: Duration) -> Self {
        Self {
            every,
            due: Instant::now() + every,
            waiting: false,
        }
    }

    /// Ping, or say the MQTT broker stopped answering.
    async fn ping(&mut self, conn: &mut Connection) -> Result<(), Failure> {
        if self.waiting {
            return Err(Failure::Passing("the MQTT broker stopped answering".to_owned()));
        }
        conn.send(&codec::pingreq()).await?;
        self.waiting = true;
        self.due = Instant::now() + self.every;
        Ok(())
    }
}

// ------------------------------------------------------------------------------------------------------ reading

/// A message received, with the connection it came on: an acknowledgement is only sent on that one.
#[derive(Debug)]
pub(super) struct Received {
    pub publish: Publish,
    pub connection: u64,
}

#[derive(Debug)]
pub(super) enum Command {
    Ack { connection: u64, pkid: u16 },
    Stop,
}

/// Receive messages for `filters` until stopped. Each is handed on; it is acknowledged when its `Ack` comes.
pub(super) async fn subscriber(
    o: Options,
    filters: Vec<(String, u8)>,
    tx: mpsc::Sender<Result<Received, String>>,
    mut commands: mpsc::UnboundedReceiver<Command>,
) {
    let mut failures = 0;
    let mut connection = 0u64;
    let mut subscribed = false;
    loop {
        let mut conn = match connect(&o, &mut failures).await {
            Ok(conn) => conn,
            Err(reason) => {
                let _ = tx.send(Err(reason)).await;
                return;
            }
        };
        connection += 1;
        // The first time always (the topics may have changed since the session began), then when it was lost.
        let mut result = offered(&conn, &filters);
        if result.is_ok() && (!subscribed || !conn.session_present) {
            match codec::subscribe(1, &filters, o.version) {
                Ok(packet) => result = conn.send(&packet).await,
                Err(e) => result = Err(Failure::Lasting(e)),
            }
        }
        if result.is_ok() {
            result = receive(
                &mut conn,
                connection,
                &o,
                &filters,
                &tx,
                &mut commands,
                &mut subscribed,
            )
            .await;
        }
        match result {
            Ok(()) => return,
            Err(Failure::Lasting(reason)) => {
                let _ = tx.send(Err(reason)).await;
                return;
            }
            Err(Failure::Passing(reason)) => {
                if let Err(reason) = wait_to_retry(&mut failures, reason).await {
                    let _ = tx
                        .send(Err(format!("cannot reach the MQTT broker: {reason}")))
                        .await;
                    return;
                }
            }
        }
    }
}

/// Whether an MQTT 5 broker offers what the filters need: shared subscriptions, and filters with `+` or `#`.
fn offered(conn: &Connection, filters: &[(String, u8)]) -> Result<(), Failure> {
    if conn.accepted.shared == Some(false) && filters.iter().any(|(f, _)| f.starts_with("$share/")) {
        return Err(Failure::Lasting(
            "the MQTT broker does not take shared subscriptions ($share/...)".to_owned(),
        ));
    }
    if conn.accepted.wildcards == Some(false) && filters.iter().any(|(f, _)| f.contains(['+', '#'])) {
        return Err(Failure::Lasting(
            "the MQTT broker does not take topic filters with + or #".to_owned(),
        ));
    }
    Ok(())
}

async fn receive(
    conn: &mut Connection,
    connection: u64,
    o: &Options,
    filters: &[(String, u8)],
    tx: &mpsc::Sender<Result<Received, String>>,
    commands: &mut mpsc::UnboundedReceiver<Command>,
    subscribed: &mut bool,
) -> Result<(), Failure> {
    let mut pinger = Pinger::new(conn.keep_alive(o.keep_alive));
    loop {
        tokio::select! {
            packet = conn.read() => match packet? {
                Incoming::Publish(publish) => {
                    if publish.qos > 1 {
                        return Err(Failure::Lasting("the MQTT broker sent a QoS 2 message, which was not asked for".to_owned()));
                    }
                    // Not handed on means not acknowledged: the MQTT broker sends it again.
                    let _ = tx.send(Ok(Received { publish, connection })).await;
                }
                Incoming::SubAck { codes, reason, .. } => {
                    if let Some(i) = codes.iter().position(|c| *c >= codec::REFUSED) {
                        let filter = filters.get(i).map(|(f, _)| f.as_str()).unwrap_or_default();
                        let code = codes.get(i).copied().unwrap_or(codec::REFUSED);
                        return Err(Failure::Lasting(match conn.version {
                            Version::V311 => format!("the MQTT broker refused the subscription to {filter}"),
                            Version::V5 => format!(
                                "the MQTT broker refused the subscription to {filter}: {} (reason code {code:#04x}){}",
                                words(code),
                                said(reason.as_deref())
                            ),
                        }));
                    }
                    *subscribed = true;
                }
                Incoming::PingResp => pinger.waiting = false,
                Incoming::Disconnect { code, reason, server_reference } => {
                    return Err(disconnected(code, reason.as_deref(), server_reference.as_deref()));
                }
                Incoming::ConnAck { .. } | Incoming::PubAck { .. } | Incoming::UnsubAck => {}
            },
            command = commands.recv() => match command {
                Some(Command::Ack { connection: c, pkid }) if c == connection => conn.send(&codec::puback(pkid)).await?,
                // From an earlier connection: the MQTT broker sends that message again.
                Some(Command::Ack { .. }) => {}
                Some(Command::Stop) | None => {
                    let _ = conn.send(&codec::disconnect()).await;
                    return Ok(());
                }
            },
            () = sleep_until(pinger.due) => pinger.ping(conn).await?,
        }
    }
}

// ------------------------------------------------------------------------------------------------------ writing

/// What the connection has heard back.
#[derive(Debug, Default)]
pub(super) struct Progress {
    /// Messages done with: acknowledged, or refused (and said so on the refusals channel first).
    pub acked: u64,
    pub failed: Option<String>,
}

#[derive(Debug)]
pub(super) enum Outbound {
    /// A message, numbered in the order sent, so a refusal can say which it was.
    Publish {
        seq: u64,
        publish: Publish,
    },
    Stop,
}

/// A message the MQTT broker refused (an MQTT 5 PUBACK with a reason code for failure), or that is larger than it
/// takes: its number, and why.
pub(super) type Refusal = (u64, String);

/// Messages written and not yet acknowledged, by packet id: each with its number.
type Inflight = BTreeMap<u16, (u64, Publish)>;

/// Publish what comes, counting what the MQTT broker acknowledges. What was not acknowledged when a connection
/// broke is sent again on the next.
pub(super) async fn publisher(
    o: Options,
    mut requests: mpsc::Receiver<Outbound>,
    progress: watch::Sender<Progress>,
    refusals: mpsc::UnboundedSender<Refusal>,
) {
    let mut failures = 0;
    let mut inflight = Inflight::new();
    let mut next_pkid = 0u16;
    loop {
        let outcome = match connect(&o, &mut failures).await {
            Ok(mut conn) => {
                let mut state = PublishState {
                    progress: &progress,
                    refusals: &refusals,
                    inflight: &mut inflight,
                    next_pkid: &mut next_pkid,
                };
                publish_on(&mut conn, &o, &mut requests, &mut state).await
            }
            Err(reason) => Err(Failure::Lasting(reason)),
        };
        match outcome {
            Ok(()) => return,
            Err(Failure::Lasting(reason)) => {
                progress.send_modify(|p| p.failed = Some(reason));
                return;
            }
            Err(Failure::Passing(reason)) => {
                if let Err(reason) = wait_to_retry(&mut failures, reason).await {
                    progress
                        .send_modify(|p| p.failed = Some(format!("cannot reach the MQTT broker: {reason}")));
                    return;
                }
            }
        }
    }
}

/// What publishing keeps across connections, and where it reports.
struct PublishState<'a> {
    progress: &'a watch::Sender<Progress>,
    refusals: &'a mpsc::UnboundedSender<Refusal>,
    inflight: &'a mut Inflight,
    next_pkid: &'a mut u16,
}

impl PublishState<'_> {
    /// One message done with; refused, if `why` says so.
    fn done(&self, seq: u64, why: Option<String>) {
        if let Some(why) = why {
            let _ = self.refusals.send((seq, why));
        }
        self.progress.send_modify(|p| p.acked += 1);
    }
}

async fn publish_on(
    conn: &mut Connection,
    o: &Options,
    requests: &mut mpsc::Receiver<Outbound>,
    state: &mut PublishState<'_>,
) -> Result<(), Failure> {
    let version = conn.version;
    for (_, publish) in state.inflight.values_mut() {
        publish.dup = true;
        let packet = codec::publish(publish, version).map_err(Failure::Lasting)?;
        conn.send(&packet).await?;
    }
    // An MQTT 5 broker may take fewer unacknowledged messages, and smaller packets, than the most here.
    let most_inflight = MAX_INFLIGHT.min(usize::from(conn.accepted.receive_maximum.unwrap_or(u16::MAX)));
    let largest = conn.accepted.maximum_packet_size.map_or(MAX_PACKET, |n| {
        MAX_PACKET.min(usize::try_from(n).unwrap_or(MAX_PACKET))
    });
    let mut pinger = Pinger::new(conn.keep_alive(o.keep_alive));
    loop {
        tokio::select! {
            packet = conn.read() => match packet? {
                Incoming::PubAck { pkid, code, reason } => {
                    if let Some((seq, _)) = state.inflight.remove(&pkid) {
                        let why = (code >= codec::REFUSED).then(|| format!(
                            "the MQTT broker refused the message: {} (reason code {code:#04x}){}",
                            words(code),
                            said(reason.as_deref())
                        ));
                        state.done(seq, why);
                    }
                }
                Incoming::PingResp => pinger.waiting = false,
                Incoming::Disconnect { code, reason, server_reference } => {
                    return Err(disconnected(code, reason.as_deref(), server_reference.as_deref()));
                }
                _ => {}
            },
            request = requests.recv(), if state.inflight.len() < most_inflight => match request {
                Some(Outbound::Publish { seq, mut publish }) => {
                    allowed(&conn.accepted, &publish)?;
                    let at_most_once = publish.qos == 0;
                    if !at_most_once {
                        publish.pkid = free_pkid(state.inflight, state.next_pkid);
                    }
                    let packet = match codec::publish(&publish, version) {
                        Ok(packet) if packet.len() <= largest => packet,
                        Ok(packet) => {
                            let why = format!(
                                "the message is {} bytes as an MQTT packet; the MQTT broker takes at most {largest}",
                                packet.len()
                            );
                            state.done(seq, Some(why));
                            continue;
                        }
                        // A header MQTT cannot carry, say: this message only.
                        Err(why) => {
                            state.done(seq, Some(why));
                            continue;
                        }
                    };
                    if !at_most_once {
                        state.inflight.insert(publish.pkid, (seq, publish));
                    }
                    conn.send(&packet).await?;
                    // QoS 0 has no acknowledgement: a message is as delivered as it will be once it is sent.
                    if at_most_once {
                        state.done(seq, None);
                    }
                }
                Some(Outbound::Stop) | None => {
                    let _ = conn.send(&codec::disconnect()).await;
                    return Ok(());
                }
            },
            () = sleep_until(pinger.due) => pinger.ping(conn).await?,
        }
    }
}

/// Whether an MQTT 5 broker takes a message of this QoS, and retained messages: if not, every message would be
/// refused, so publishing stops with what to change.
fn allowed(accepted: &Accepted, publish: &Publish) -> Result<(), Failure> {
    if accepted.maximum_qos.is_some_and(|most| publish.qos > most) {
        return Err(Failure::Lasting(
            "the MQTT broker takes only QoS 0 messages: set qos: 0".to_owned(),
        ));
    }
    if publish.retain && accepted.retain_available == Some(false) {
        return Err(Failure::Lasting(
            "the MQTT broker does not keep retained messages: leave out retain".to_owned(),
        ));
    }
    Ok(())
}

/// A packet id not in use, 1 to 65,535.
fn free_pkid(inflight: &Inflight, next: &mut u16) -> u16 {
    loop {
        *next = next.checked_add(1).unwrap_or(1);
        if !inflight.contains_key(next) {
            return *next;
        }
    }
}
