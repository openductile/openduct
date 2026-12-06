// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The WebSocket client the browser is driven over (RFC 6455), written here on what OpenDuct already has: the
//! opening handshake with its accept key checked, text messages out (masked, as a client's must be) and in (put
//! together from their fragments), pings answered, a close said plainly. Every message is bounded and every wait
//! timed. `ws://` and, for a browser reached over TLS, `wss://`.

use std::time::Duration;

use base64::Engine as _;
use ring::rand::SecureRandom;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;

/// The largest message taken: a page's PDF or a download comes as Base64 inside one.
pub(crate) const MAX_MESSAGE: usize = 48 * 1024 * 1024;
/// How long the connection and its handshake may take.
const CONNECT_TIME: Duration = Duration::from_secs(15);
const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

/// Where the browser is, as the installation's admin gave it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    pub tls: bool,
    pub host: String,
    pub port: u16,
    /// The path and query, starting with `/`; `/` alone when the admin gave none (the browser is then asked for it).
    pub path: String,
}

impl Address {
    /// `ws://host:9222`, `http://host:9222`, `ws://host:9222/devtools/browser/<id>`, or `wss://...` with its path.
    pub fn parse(text: &str) -> Result<Self, String> {
        let said = || {
            format!(
                "--browser {text:?}: the browser's DevTools address, as ws://127.0.0.1:9222 (or wss://host/path)"
            )
        };
        let text = text.trim();
        let (scheme, rest) = text.split_once("://").ok_or_else(said)?;
        let tls = match scheme {
            "ws" | "http" => false,
            "wss" | "https" => true,
            _ => return Err(said()),
        };
        let (authority, path) = match rest.find(['/', '?']) {
            Some(i) => rest.split_at(i),
            None => (rest, "/"),
        };
        if authority.is_empty() || authority.contains('@') || text.len() > 2048 {
            return Err(said());
        }
        let (host, port) = match authority.rsplit_once(':') {
            Some((h, p)) if !p.contains(']') => (h, p.parse::<u16>().map_err(|_| said())?),
            _ => (authority, if tls { 443 } else { 80 }),
        };
        let fine = !host.is_empty()
            && host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':' | b'[' | b']' | b'_'));
        if !fine || path.chars().any(|c| c.is_control() || c == ' ') {
            return Err(said());
        }
        Ok(Self {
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

    /// The address without what may be secret in it (a token in its path): for messages and the studio.
    pub fn shown(&self) -> String {
        format!(
            "{}://{}:{}",
            if self.tls { "wss" } else { "ws" },
            self.host,
            self.port
        )
    }

    /// What the `Host` header names. A local browser refuses a name that is not `localhost` or an address (its
    /// guard against sites that rebind a name to it), so one reached without TLS is named `localhost`.
    fn host_header(&self) -> String {
        if self.tls {
            format!("{}:{}", self.host, self.port)
        } else {
            format!("localhost:{}", self.port)
        }
    }
}

trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}

async fn open(address: &Address) -> Result<Box<dyn Stream>, String> {
    let bare = address.host.trim_start_matches('[').trim_end_matches(']');
    let at = format!("the browser at {}", address.shown());
    let stream = tokio::time::timeout(CONNECT_TIME, TcpStream::connect((bare, address.port)))
        .await
        .map_err(|_| format!("{at} did not answer in time"))?
        .map_err(|e| format!("{at} cannot be reached: {e}"))?;
    let _ = stream.set_nodelay(true);
    if !address.tls {
        return Ok(Box::new(stream));
    }
    let config = crate::storage::net::tls_config(None)?;
    Ok(Box::new(
        crate::storage::net::tls(stream, &config, &address.host).await?,
    ))
}

/// Reads an answer's head, up to the empty line; what came after it is given back too.
async fn head(stream: &mut Box<dyn Stream>, at: &str) -> Result<(String, Vec<u8>), String> {
    let mut got = Vec::new();
    let mut chunk = [0u8; 2048];
    loop {
        if let Some(end) = got.windows(4).position(|w| w == b"\r\n\r\n") {
            let rest = got.split_off(end + 4);
            return Ok((String::from_utf8_lossy(&got).into_owned(), rest));
        }
        if got.len() > 16 * 1024 {
            return Err(format!("{at} answered with more than a head should hold"));
        }
        let n = tokio::time::timeout(CONNECT_TIME, stream.read(&mut chunk))
            .await
            .map_err(|_| format!("{at} did not answer in time"))?
            .map_err(|e| format!("{at} could not be read: {e}"))?;
        if n == 0 {
            return Err(format!("{at} closed the connection"));
        }
        got.extend_from_slice(chunk.get(..n).unwrap_or_default());
    }
}

/// A small GET, for the browser's own description of itself (`/json/version`): its body, bounded.
pub(crate) async fn get(address: &Address, path: &str) -> Result<Vec<u8>, String> {
    let at = format!("the browser at {}", address.shown());
    let mut stream = open(address).await?;
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: {}\r\nAccept: application/json\r\nConnection: close\r\n\r\n",
        address.host_header()
    );
    stream
        .write_all(request.as_bytes())
        .await
        .map_err(|e| format!("{at} could not be written to: {e}"))?;
    let (head, mut body) = head(&mut stream, &at).await?;
    if !head.starts_with("HTTP/1.1 200") && !head.starts_with("HTTP/1.0 200") {
        let line: String = head.lines().next().unwrap_or_default().chars().take(80).collect();
        return Err(format!(
            "{at} answered {path} with {line:?}: is it a browser's DevTools address?"
        ));
    }
    let length = head
        .lines()
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.trim().parse::<usize>().ok());
    let most = 256 * 1024;
    let mut chunk = [0u8; 4096];
    while length.is_none_or(|n| body.len() < n) && body.len() <= most {
        let n = tokio::time::timeout(CONNECT_TIME, stream.read(&mut chunk))
            .await
            .map_err(|_| format!("{at} did not answer in time"))?
            .unwrap_or(0);
        if n == 0 {
            break;
        }
        body.extend_from_slice(chunk.get(..n).unwrap_or_default());
    }
    if body.len() > most {
        return Err(format!("{at} answered {path} with more than it should hold"));
    }
    Ok(body)
}

/// A WebSocket connection.
pub(crate) struct Socket {
    stream: Box<dyn Stream>,
    buffer: Vec<u8>,
    at: String,
}

impl std::fmt::Debug for Socket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Socket")
            .field("at", &self.at)
            .finish_non_exhaustive()
    }
}

pub(crate) fn accept_key(key: &str) -> String {
    let digest = ring::digest::digest(
        &ring::digest::SHA1_FOR_LEGACY_USE_ONLY,
        format!("{key}{GUID}").as_bytes(),
    );
    base64::engine::general_purpose::STANDARD.encode(digest.as_ref())
}

impl Socket {
    /// Connects and makes the opening handshake.
    pub(crate) async fn connect(address: &Address) -> Result<Self, String> {
        let at = format!("the browser at {}", address.shown());
        let mut stream = open(address).await?;
        let mut random = [0u8; 16];
        ring::rand::SystemRandom::new()
            .fill(&mut random)
            .map_err(|_| "no randomness for the connection".to_owned())?;
        let key = base64::engine::general_purpose::STANDARD.encode(random);
        let request = format!(
            "GET {} HTTP/1.1\r\nHost: {}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\n\
             Sec-WebSocket-Version: 13\r\n\r\n",
            address.path,
            address.host_header()
        );
        stream
            .write_all(request.as_bytes())
            .await
            .map_err(|e| format!("{at} could not be written to: {e}"))?;
        let (head, rest) = head(&mut stream, &at).await?;
        let line: String = head.lines().next().unwrap_or_default().chars().take(80).collect();
        if !line.starts_with("HTTP/1.1 101") {
            return Err(format!(
                "{at} would not open a DevTools connection ({line:?}): check the address, and that the browser \
                 allows connections from here"
            ));
        }
        let accepted = head
            .lines()
            .filter_map(|l| l.split_once(':'))
            .find(|(k, _)| k.eq_ignore_ascii_case("sec-websocket-accept"))
            .map(|(_, v)| v.trim().to_owned());
        if accepted.as_deref() != Some(accept_key(&key).as_str()) {
            return Err(format!(
                "{at} answered the handshake wrongly: it is not a WebSocket server"
            ));
        }
        Ok(Self {
            stream,
            buffer: rest,
            at,
        })
    }

    async fn frame(&mut self, opcode: u8, payload: &[u8]) -> Result<(), String> {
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
        let mut mask = [0u8; 4];
        ring::rand::SystemRandom::new()
            .fill(&mut mask)
            .map_err(|_| "no randomness for the connection".to_owned())?;
        out.extend_from_slice(&mask);
        out.extend(payload.iter().zip(mask.iter().cycle()).map(|(b, m)| b ^ m));
        self.stream
            .write_all(&out)
            .await
            .map_err(|e| format!("{} could not be written to: {e}", self.at))
    }

    /// Sends one text message.
    pub(crate) async fn send(&mut self, text: &str) -> Result<(), String> {
        self.frame(1, text.as_bytes()).await
    }

    async fn fill(&mut self, want: usize) -> Result<(), String> {
        while self.buffer.len() < want {
            let mut chunk = vec![0u8; (want - self.buffer.len()).clamp(4096, 256 * 1024)];
            let n = self
                .stream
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

    /// The next text message, whole. The caller bounds the wait.
    pub(crate) async fn next(&mut self) -> Result<String, String> {
        let mut message: Vec<u8> = Vec::new();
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
            if length > MAX_MESSAGE || message.len().saturating_add(length) > MAX_MESSAGE {
                return Err(format!(
                    "{} sent a message of more than {} MB",
                    self.at,
                    MAX_MESSAGE / (1024 * 1024)
                ));
            }
            self.fill(head + length).await?;
            let payload: Vec<u8> = self.buffer.drain(..head + length).skip(head).collect();
            match opcode {
                // A text or binary message, or more of one.
                0..=2 => {
                    message.extend_from_slice(&payload);
                    if last {
                        return String::from_utf8(message)
                            .map_err(|_| format!("{} sent a message that is not text", self.at));
                    }
                }
                8 => return Err(format!("{} closed the connection", self.at)),
                9 => {
                    self.frame(10, payload.get(..payload.len().min(125)).unwrap_or_default())
                        .await?
                }
                _ => {}
            }
        }
    }

    /// Says goodbye.
    pub(crate) async fn close(&mut self) {
        let _ = tokio::time::timeout(Duration::from_secs(2), self.frame(8, &[0x03, 0xe8])).await;
        let _ = self.stream.shutdown().await;
    }
}

#[cfg(test)]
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
        let a = Address::parse("ws://127.0.0.1:9222").unwrap();
        assert_eq!(
            (a.tls, a.host.as_str(), a.port, a.path.as_str()),
            (false, "127.0.0.1", 9222, "/")
        );
        let a = Address::parse("http://chrome:9222/").unwrap();
        assert_eq!((a.host.as_str(), a.path.as_str()), ("chrome", "/"));
        let a = Address::parse("wss://browsers.example.com/session?token=abc").unwrap();
        assert_eq!(
            (a.tls, a.port, a.path.as_str()),
            (true, 443, "/session?token=abc")
        );
        assert_eq!(a.shown(), "wss://browsers.example.com:443");
        let a = Address::parse("ws://[::1]:9222/devtools/browser/x").unwrap();
        assert_eq!(
            (a.host.as_str(), a.port, a.path.as_str()),
            ("[::1]", 9222, "/devtools/browser/x")
        );
        for bad in [
            "127.0.0.1:9222",
            "ftp://x",
            "ws://",
            "ws://user@host:1",
            "ws://host:port",
            "ws://ho st:1",
        ] {
            assert!(Address::parse(bad).is_err(), "{bad}");
        }
    }
}
