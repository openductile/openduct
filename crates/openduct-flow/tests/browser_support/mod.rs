// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A stand-in for a browser's DevTools address, for the browser tests: a WebSocket server on this machine (its
//! handshake and frames written here, apart from the client's) that answers the DevTools commands the step sends as
//! a browser would - a profile made and thrown away, a page that asks leave for every request before it "loads",
//! says where its answer came from, and answers scripts with what the test gave it. It keeps every command it was
//! sent, so a test can say what the step did.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use serde_json::{Value as Json, json};

/// What the stand-in is told to be, and what it saw.
#[derive(Debug, Default)]
pub(crate) struct Stand {
    /// Every command sent: its method and params.
    pub commands: Vec<(String, Json)>,
    /// Where each page's answer "came from": the address the browser would say (`remoteIPAddress`).
    pub answered_from: String,
    /// More requests a page makes while it loads (its pictures, its scripts).
    pub page_requests: Vec<String>,
    /// What scripts are answered with: the first whose key the script holds.
    pub scripts: Vec<(String, Json)>,
    /// The pages "open": the last is the page's address.
    pub opened: Vec<String>,
    /// Never answers `Page.navigate` (a page that hangs).
    pub hang: bool,
}

impl Stand {
    pub(crate) fn sent(&self, method: &str) -> Vec<Json> {
        self.commands
            .iter()
            .filter(|(m, _)| m == method)
            .map(|(_, p)| p.clone())
            .collect()
    }
}

fn sha1_base64(text: &str) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, text.as_bytes());
    base64::engine::general_purpose::STANDARD.encode(digest.as_ref())
}

fn send(stream: &mut TcpStream, message: &Json) {
    let payload = message.to_string().into_bytes();
    let mut frame = vec![0x81u8];
    match payload.len() {
        n if n < 126 => frame.push(n as u8),
        n if n <= 65_535 => {
            frame.push(126);
            frame.extend_from_slice(&(n as u16).to_be_bytes());
        }
        n => {
            frame.push(127);
            frame.extend_from_slice(&(n as u64).to_be_bytes());
        }
    }
    frame.extend_from_slice(&payload);
    let _ = stream.write_all(&frame);
}

/// The next text message of the client's, unmasked; none when it closed.
fn receive(reader: &mut BufReader<TcpStream>) -> Option<Json> {
    loop {
        let mut head = [0u8; 2];
        reader.read_exact(&mut head).ok()?;
        let opcode = head[0] & 0x0f;
        assert!(head[1] & 0x80 != 0, "a client's frames are masked");
        let length = match head[1] & 0x7f {
            126 => {
                let mut b = [0u8; 2];
                reader.read_exact(&mut b).ok()?;
                u16::from_be_bytes(b) as usize
            }
            127 => {
                let mut b = [0u8; 8];
                reader.read_exact(&mut b).ok()?;
                u64::from_be_bytes(b) as usize
            }
            n => n as usize,
        };
        let mut mask = [0u8; 4];
        reader.read_exact(&mut mask).ok()?;
        let mut payload = vec![0u8; length];
        reader.read_exact(&mut payload).ok()?;
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= mask[i % 4];
        }
        match opcode {
            1 => return serde_json::from_slice(&payload).ok(),
            8 => return None,
            _ => {}
        }
    }
}

fn serve(stream: TcpStream, stand: &Arc<Mutex<Stand>>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut stream = stream;
    let (mut request, mut key) = (String::new(), String::new());
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        if request.is_empty() {
            request = line.clone();
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("sec-websocket-key")
        {
            key = value.trim().to_owned();
        }
        if line == "\r\n" {
            break;
        }
    }
    if request.starts_with("GET /json/version") {
        let port = stream.local_addr().unwrap().port();
        let body = json!({ "Browser": "Stand-in/1.0",
            "webSocketDebuggerUrl": format!("ws://127.0.0.1:{port}/devtools/browser/stand-in") })
        .to_string();
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        return;
    }
    if !request.starts_with("GET /devtools/browser/stand-in") {
        let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
        return;
    }
    let accept = sha1_base64(&format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11"));
    let _ = write!(
        stream,
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    // Requests held until the client lets them go: the id, and what follows when it does.
    let mut held: Vec<(String, String, bool)> = Vec::new();
    let mut navigating: Option<(u64, String)> = None;
    let mut next_request = 0;
    while let Some(message) = receive(&mut reader) {
        let id = message["id"].as_u64().unwrap_or(0);
        let method = message["method"].as_str().unwrap_or_default().to_owned();
        let params = message["params"].clone();
        stand
            .lock()
            .unwrap()
            .commands
            .push((method.clone(), params.clone()));
        let session = message.get("sessionId").cloned();
        let event = |stream: &mut TcpStream, method: &str, params: Json| {
            send(
                stream,
                &json!({ "method": method, "params": params, "sessionId": "session-1" }),
            );
        };
        let answer = |stream: &mut TcpStream, result: Json| {
            let mut out = json!({ "id": id, "result": result });
            if let Some(s) = &session {
                out["sessionId"] = s.clone();
            }
            send(stream, &out);
        };
        match method.as_str() {
            "Target.createBrowserContext" => answer(&mut stream, json!({ "browserContextId": "context-1" })),
            "Target.createTarget" => answer(&mut stream, json!({ "targetId": "target-1" })),
            "Target.attachToTarget" => answer(&mut stream, json!({ "sessionId": "session-1" })),
            "Page.navigate" => {
                if stand.lock().unwrap().hang {
                    continue;
                }
                let url = params["url"].as_str().unwrap_or_default().to_owned();
                next_request += 1;
                let request = format!("request-{next_request}");
                held.push((request.clone(), url.clone(), true));
                navigating = Some((id, url.clone()));
                event(
                    &mut stream,
                    "Fetch.requestPaused",
                    json!({ "requestId": request, "request": { "url": url, "headers": {} }, "frameId": "frame-1",
                            "resourceType": "Document" }),
                );
            }
            "Fetch.continueRequest" | "Fetch.failRequest" => {
                let request = params["requestId"].as_str().unwrap_or_default();
                let Some(at) = held.iter().position(|(r, _, _)| r == request) else {
                    continue;
                };
                let (_, url, page) = held.remove(at);
                if !page {
                    continue;
                }
                let Some((navigate, _)) = navigating.take() else {
                    continue;
                };
                if method == "Fetch.failRequest" {
                    send(
                        &mut stream,
                        &json!({ "id": navigate, "sessionId": "session-1",
                        "result": { "frameId": "frame-1", "errorText": "net::ERR_BLOCKED_BY_CLIENT" } }),
                    );
                    continue;
                }
                let (from, more) = {
                    let mut s = stand.lock().unwrap();
                    s.opened.push(url.clone());
                    (s.answered_from.clone(), s.page_requests.clone())
                };
                event(
                    &mut stream,
                    "Network.responseReceived",
                    json!({ "type": "Document", "response": { "url": url, "status": 200, "remoteIPAddress": from } }),
                );
                event(
                    &mut stream,
                    "Page.frameNavigated",
                    json!({ "frame": { "id": "frame-1", "url": url } }),
                );
                for sub in more {
                    next_request += 1;
                    let request = format!("request-{next_request}");
                    held.push((request.clone(), sub.clone(), false));
                    event(
                        &mut stream,
                        "Fetch.requestPaused",
                        json!({ "requestId": request, "request": { "url": sub, "headers": {} }, "frameId": "frame-1",
                                "resourceType": "Image" }),
                    );
                }
                send(
                    &mut stream,
                    &json!({ "id": navigate, "sessionId": "session-1",
                    "result": { "frameId": "frame-1", "loaderId": "loader-1" } }),
                );
            }
            "Runtime.evaluate" => {
                let expression = params["expression"].as_str().unwrap_or_default();
                let s = stand.lock().unwrap();
                let value = if expression == "document.readyState" {
                    json!("complete")
                } else if let Some((_, canned)) =
                    s.scripts.iter().find(|(k, _)| expression.contains(k.as_str()))
                {
                    canned.clone()
                } else if expression.contains("return { url: location.href, title: document.title, text:") {
                    json!({ "url": s.opened.last(), "title": "Stand-in page", "text": "Hello from the stand-in." })
                } else {
                    Json::Null
                };
                drop(s);
                answer(
                    &mut stream,
                    json!({ "result": { "type": "object", "value": value } }),
                );
            }
            "Page.captureScreenshot" => {
                let png = base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\nstand-in");
                answer(&mut stream, json!({ "data": png }));
            }
            _ => answer(&mut stream, json!({})),
        }
    }
}

/// Starts the stand-in; answers its port, and what it is told and saw.
pub(crate) fn browser() -> (u16, Arc<Mutex<Stand>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let stand = Arc::new(Mutex::new(Stand {
        answered_from: "93.184.215.14".to_owned(),
        ..Stand::default()
    }));
    let shared = Arc::clone(&stand);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let stand = Arc::clone(&shared);
            std::thread::spawn(move || serve(stream, &stand));
        }
    });
    (port, stand)
}
