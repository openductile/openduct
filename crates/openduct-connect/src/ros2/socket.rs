// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The WebSocket client rosbridge is spoken over (RFC 6455), on what OpenDuct already has: the opening handshake
//! with its accept key checked, text messages out (masked, as a client's must be) and in (put together from their
//! fragments), pings answered. A message longer than the most taken is read past and dropped, its size said, so a
//! large one (a camera image, say) never grows memory. `ws://`, and `wss://` with TLS.

use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use ring::rand::SecureRandom;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadHalf, WriteHalf};
use tokio::net::TcpStream;

const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
/// The most an answer's head to the opening handshake may hold.
const MAX_HEAD: usize = 16 * 1024;

/// Where rosbridge is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Address {
    pub(crate) tls: bool,
    pub(crate) host: String,
    pub(crate) port: u16,
    /// The path, starting with `/`.
    pub(crate) path: String,
}

impl Address {
    /// `ws://host:9090`, `ws://host:9090/path`, or `wss://...`; port 9090 if none is given.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let (scheme, rest) = text.split_once("://")?;
        let tls = match scheme {
            "ws" => false,
            "wss" => true,
            _ => return None,
        };
        let (authority, path) = match rest.find(['/', '?']) {
            Some(i) => rest.split_at(i),
            None => (rest, "/"),
        };
        if authority.is_empty() || authority.contains('@') || text.len() > 2048 {
            return None;
        }
        let (host, port) = match authority.rsplit_once(':') {
            Some((h, p)) if !p.contains(']') => (h, p.parse::<u16>().ok()?),
            _ => (authority, 9090),
        };
        let fine = !host.is_empty()
            && host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':' | b'[' | b']' | b'_'));
        if !fine || path.chars().any(|c| c.is_control() || c == ' ') {
            return None;
        }
        Some(Self {
            tls,
            host: host.to_owned(),
            port,
            path: if path.starts_with('/') {
                path.to_owned()
            } else {
                format!("/{path}")
            },
        })
    }

    /// The address without its path, which may hold a token.
    pub(crate) fn shown(&self) -> String {
        format!(
            "{}://{}:{}",
            if self.tls { "wss" } else { "ws" },
            self.host,
            self.port
        )
    }

    pub(crate) fn bare_host(&self) -> &str {
        self.host.trim_start_matches('[').trim_end_matches(']')
    }
}

trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}

/// What arrived.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Message {
    Text(String),
    /// A message longer than the most taken, read past: its size.
    Dropped(usize),
}

pub(crate) fn accept_key(key: &str) -> String {
    let digest = ring::digest::digest(
        &ring::digest::SHA1_FOR_LEGACY_USE_ONLY,
        format!("{key}{GUID}").as_bytes(),
    );
    base64::engine::general_purpose::STANDARD.encode(digest.as_ref())
}

fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0u8; N];
    ring::rand::SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| "no randomness for the connection".to_owned())?;
    Ok(bytes)
}

/// The sending side of a connection, shared: the reader answers pings through it.
pub(crate) struct Writer {
    half: tokio::sync::Mutex<WriteHalf<Box<dyn Stream>>>,
    at: String,
}

impl std::fmt::Debug for Writer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Writer")
            .field("at", &self.at)
            .finish_non_exhaustive()
    }
}

impl Writer {
    async fn frame(&self, opcode: u8, payload: &[u8]) -> Result<(), String> {
        let mut out = Vec::with_capacity(payload.len() + 14);
        out.push(0x80 | opcode);
        match payload.len() {
            n if n < 126 => out.push(0x80 | u8::try_from(n).unwrap_or(0)),
            n if n <= usize::from(u16::MAX) => {
                out.push(0x80 | 126);
                out.extend_from_slice(&u16::try_from(n).unwrap_or(0).to_be_bytes());
            }
            n => {
                out.push(0x80 | 127);
                out.extend_from_slice(&u64::try_from(n).unwrap_or(0).to_be_bytes());
            }
        }
        let mask = random::<4>()?;
        out.extend_from_slice(&mask);
        out.extend(payload.iter().zip(mask.iter().cycle()).map(|(b, m)| b ^ m));
        self.half
            .lock()
            .await
            .write_all(&out)
            .await
            .map_err(|e| format!("{} could not be written to: {e}", self.at))
    }

    /// Send one text message.
    pub(crate) async fn send(&self, text: &str) -> Result<(), String> {
        self.frame(1, text.as_bytes()).await
    }

    /// Say goodbye.
    pub(crate) async fn close(&self) {
        let _ = tokio::time::timeout(Duration::from_secs(2), async {
            let _ = self.frame(8, &[0x03, 0xe8]).await;
            let _ = self.half.lock().await.shutdown().await;
        })
        .await;
    }
}

/// The receiving side of a connection.
pub(crate) struct Reader {
    half: ReadHalf<Box<dyn Stream>>,
    writer: Arc<Writer>,
    buffer: Vec<u8>,
    max: usize,
    at: String,
}

impl std::fmt::Debug for Reader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reader")
            .field("at", &self.at)
            .finish_non_exhaustive()
    }
}

/// Connect and make the opening handshake, within `wait`. The error says whether trying again would fail the same
/// way.
pub(crate) async fn connect(
    address: &Address,
    tls: Option<&Arc<rustls::ClientConfig>>,
    max: usize,
    wait: Duration,
) -> Result<(Reader, Arc<Writer>), (bool, String)> {
    let at = format!("rosbridge at {}", address.shown());
    let (stream, rest) = tokio::time::timeout(wait, handshake(address, tls, &at))
        .await
        .map_err(|_| (false, format!("{at} did not answer within {wait:?}")))??;
    Ok(split(stream, rest, max, at))
}

fn split(stream: Box<dyn Stream>, buffer: Vec<u8>, max: usize, at: String) -> (Reader, Arc<Writer>) {
    let (read, write) = tokio::io::split(stream);
    let writer = Arc::new(Writer {
        half: tokio::sync::Mutex::new(write),
        at: at.clone(),
    });
    let reader = Reader {
        half: read,
        writer: Arc::clone(&writer),
        buffer,
        max,
        at,
    };
    (reader, writer)
}

async fn handshake(
    address: &Address,
    tls: Option<&Arc<rustls::ClientConfig>>,
    at: &str,
) -> Result<(Box<dyn Stream>, Vec<u8>), (bool, String)> {
    let tcp = TcpStream::connect((address.bare_host(), address.port))
        .await
        .map_err(|e| (false, format!("{at} cannot be reached: {e}")))?;
    let _ = tcp.set_nodelay(true);
    let mut stream: Box<dyn Stream> = match tls {
        None => Box::new(tcp),
        Some(config) => {
            let name = rustls::pki_types::ServerName::try_from(address.bare_host().to_owned())
                .map_err(|_| (true, format!("{} is not a name TLS can check", address.host)))?;
            let tls = tokio_rustls::TlsConnector::from(Arc::clone(config))
                .connect(name, tcp)
                .await
                .map_err(|e| crate::tls::failure(&e, at))?;
            Box::new(tls)
        }
    };
    let key = base64::engine::general_purpose::STANDARD.encode(random::<16>().map_err(|e| (true, e))?);
    let request = format!(
        "GET {} HTTP/1.1\r\nHost: {}:{}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\n\
         Sec-WebSocket-Version: 13\r\n\r\n",
        address.path, address.host, address.port
    );
    stream
        .write_all(request.as_bytes())
        .await
        .map_err(|e| (false, format!("{at} could not be written to: {e}")))?;
    let mut got = Vec::new();
    let mut chunk = [0u8; 2048];
    let (head, rest) = loop {
        if let Some(end) = got.windows(4).position(|w| w == b"\r\n\r\n") {
            let rest = got.split_off(end + 4);
            break (String::from_utf8_lossy(&got).into_owned(), rest);
        }
        if got.len() > MAX_HEAD {
            return Err((true, format!("{at} answered with more than a handshake holds")));
        }
        let n = stream
            .read(&mut chunk)
            .await
            .map_err(|e| (false, format!("{at} could not be read: {e}")))?;
        if n == 0 {
            return Err((false, format!("{at} closed the connection")));
        }
        got.extend_from_slice(chunk.get(..n).unwrap_or_default());
    };
    let line: String = head.lines().next().unwrap_or_default().chars().take(80).collect();
    if !line.starts_with("HTTP/1.1 101") {
        return Err((
            true,
            format!("{at} would not open a WebSocket ({line:?}): is it rosbridge's address?"),
        ));
    }
    let accepted = head
        .lines()
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.eq_ignore_ascii_case("sec-websocket-accept"))
        .map(|(_, v)| v.trim().to_owned());
    if accepted.as_deref() != Some(accept_key(&key).as_str()) {
        return Err((
            true,
            format!("{at} answered the handshake wrongly: it is not a WebSocket server"),
        ));
    }
    Ok((stream, rest))
}

/// A reader of `bytes`, as if a server had sent them and then gone: for the hostile-input tests.
pub(crate) fn reader_over(bytes: &[u8], max: usize) -> Reader {
    let (client, _gone) = tokio::io::duplex(64);
    split(Box::new(client), bytes.to_vec(), max, "rosbridge".to_owned()).0
}

impl Reader {
    async fn fill(&mut self, want: usize) -> Result<(), String> {
        while self.buffer.len() < want {
            let mut chunk = vec![0u8; (want - self.buffer.len()).clamp(4096, 256 * 1024)];
            let n = self
                .half
                .read(&mut chunk)
                .await
                .map_err(|e| format!("{} could not be read: {e}", self.at))?;
            if n == 0 {
                return Err(format!("{} closed the connection", self.at));
            }
            self.buffer.extend_from_slice(chunk.get(..n).unwrap_or_default());
        }
        Ok(())
    }

    /// Read past `n` bytes of payload without keeping them.
    async fn skip(&mut self, mut n: usize) -> Result<(), String> {
        while n > 0 {
            if self.buffer.is_empty() {
                self.fill(1).await?;
            }
            let take = n.min(self.buffer.len());
            self.buffer.drain(..take);
            n -= take;
        }
        Ok(())
    }

    /// The next message, whole. Not to be given up part way (in a `select!` or a timeout): run it in a task of its
    /// own.
    pub(crate) async fn next(&mut self) -> Result<Message, String> {
        let mut message: Vec<u8> = Vec::new();
        let mut dropped: Option<usize> = None;
        loop {
            self.fill(2).await?;
            let (first, second) = (
                self.buffer.first().copied().unwrap_or(0),
                self.buffer.get(1).copied().unwrap_or(0),
            );
            let (last, opcode) = (first & 0x80 != 0, first & 0x0f);
            if second & 0x80 != 0 {
                return Err(format!(
                    "{} sent a masked frame, which a server must not",
                    self.at
                ));
            }
            let (length, head) = match second & 0x7f {
                126 => {
                    self.fill(4).await?;
                    let mut b = [0u8; 2];
                    b.copy_from_slice(self.buffer.get(2..4).unwrap_or(&[0; 2]));
                    (usize::from(u16::from_be_bytes(b)), 4)
                }
                127 => {
                    self.fill(10).await?;
                    let mut b = [0u8; 8];
                    b.copy_from_slice(self.buffer.get(2..10).unwrap_or(&[0; 8]));
                    (usize::try_from(u64::from_be_bytes(b)).unwrap_or(usize::MAX), 10)
                }
                n => (usize::from(n), 2),
            };
            if opcode >= 8 && length > 125 {
                return Err(format!("{} sent a control frame of {length} bytes", self.at));
            }
            self.buffer.drain(..head);
            match opcode {
                // A text or binary message, or more of one.
                0..=2 => {
                    if dropped.is_none() && message.len().saturating_add(length) > self.max {
                        dropped = Some(message.len());
                        message = Vec::new();
                    }
                    if let Some(n) = dropped.as_mut() {
                        *n = n.saturating_add(length);
                        self.skip(length).await?;
                    } else {
                        self.fill(length).await?;
                        message.extend(self.buffer.drain(..length));
                    }
                    if last {
                        if let Some(n) = dropped {
                            return Ok(Message::Dropped(n));
                        }
                        return String::from_utf8(message)
                            .map(Message::Text)
                            .map_err(|_| format!("{} sent a message that is not text", self.at));
                    }
                }
                8 => return Err(format!("{} closed the connection", self.at)),
                9 => {
                    self.fill(length).await?;
                    let payload: Vec<u8> = self.buffer.drain(..length).collect();
                    self.writer.frame(10, &payload).await?;
                }
                _ => self.skip(length).await?,
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_accept_key_is_the_one_the_standard_gives() {
        // RFC 6455, section 1.3.
        assert_eq!(
            accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }

    #[test]
    fn an_address_is_read_in_each_form_it_comes_in() {
        let a = Address::parse("ws://robot-7:9090").unwrap();
        assert_eq!(
            (a.tls, a.host.as_str(), a.port, a.path.as_str()),
            (false, "robot-7", 9090, "/")
        );
        let a = Address::parse("wss://10.0.0.5/rosbridge").unwrap();
        assert_eq!((a.tls, a.port, a.path.as_str()), (true, 9090, "/rosbridge"));
        assert_eq!(a.shown(), "wss://10.0.0.5:9090");
        let a = Address::parse("ws://[::1]:9091").unwrap();
        assert_eq!((a.bare_host(), a.port), ("::1", 9091));
        for bad in [
            "robot:9090",
            "http://robot:9090",
            "ws://",
            "ws://user@robot",
            "ws://robot:port",
            "ws://ro bot",
        ] {
            assert!(Address::parse(bad).is_none(), "{bad}");
        }
    }

    /// A reader over one end of an in-memory pipe; the test writes the server's side.
    async fn pair(max: usize) -> (Reader, tokio::io::DuplexStream) {
        let (client, server) = tokio::io::duplex(1 << 20);
        let (reader, _) = split(
            Box::new(client),
            Vec::new(),
            max,
            "rosbridge at ws://x:9090".to_owned(),
        );
        (reader, server)
    }

    fn frame(fin: bool, opcode: u8, payload: &[u8]) -> Vec<u8> {
        let mut out = vec![if fin { 0x80 } else { 0 } | opcode];
        match payload.len() {
            n if n < 126 => out.push(n as u8),
            n if n < 65_536 => {
                out.push(126);
                out.extend_from_slice(&(n as u16).to_be_bytes());
            }
            n => {
                out.push(127);
                out.extend_from_slice(&(n as u64).to_be_bytes());
            }
        }
        out.extend_from_slice(payload);
        out
    }

    #[tokio::test]
    async fn messages_come_whole_and_one_too_long_is_dropped_and_the_next_read() {
        let (mut socket, mut server) = pair(100).await;
        let mut bytes = frame(false, 1, b"{\"op\":");
        bytes.extend(frame(true, 9, b"hi"));
        bytes.extend(frame(true, 0, b"\"publish\"}"));
        bytes.extend(frame(false, 1, &[b'x'; 80]));
        bytes.extend(frame(true, 0, &[b'x'; 300]));
        bytes.extend(frame(true, 1, b"next"));
        server.write_all(&bytes).await.unwrap();
        assert_eq!(
            socket.next().await.unwrap(),
            Message::Text("{\"op\":\"publish\"}".to_owned())
        );
        assert_eq!(socket.next().await.unwrap(), Message::Dropped(380));
        assert_eq!(socket.next().await.unwrap(), Message::Text("next".to_owned()));
        // The ping was answered with a pong, masked.
        let mut pong = [0u8; 8];
        server.read_exact(&mut pong).await.unwrap();
        assert_eq!(pong[..2], [0x8a, 0x82]);
        server.write_all(&frame(true, 8, &[0x03, 0xe8])).await.unwrap();
        assert!(socket.next().await.unwrap_err().contains("closed the connection"));
    }

    #[tokio::test]
    async fn what_a_server_must_not_send_is_refused() {
        let (mut socket, mut server) = pair(100).await;
        server
            .write_all(&[0x81, 0x82, 0, 0, 0, 0, b'h', b'i'])
            .await
            .unwrap();
        assert!(socket.next().await.unwrap_err().contains("masked frame"));
        let (mut socket, mut server) = pair(100).await;
        server.write_all(&frame(true, 9, &[0; 200])).await.unwrap();
        assert!(
            socket
                .next()
                .await
                .unwrap_err()
                .contains("control frame of 200 bytes")
        );
        let (mut socket, mut server) = pair(100).await;
        server.write_all(&frame(true, 1, &[0xff, 0xfe])).await.unwrap();
        assert!(socket.next().await.unwrap_err().contains("not text"));
    }
}
