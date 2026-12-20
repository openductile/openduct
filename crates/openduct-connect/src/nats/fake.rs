// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A NATS server for tests, in the test's own process: enough of one to route messages between its clients by
//! subject (`*` and `>` included), answer pings, check a token, and say "no one listens" (503) to a request nobody
//! subscribed to. One client's messages reach every other client's matching subscriptions, not its own. It can answer
//! requests itself, as a device or a registry would ([`FakeNats::answer`]).
//!
//! Other crates' tests have it with the `fake-nats` feature; no build does.
// Without the feature, only this crate's own tests use it, and not all of it.
#![cfg_attr(not(feature = "fake-nats"), allow(unreachable_pub, dead_code))]

use std::sync::{Arc, Mutex};

use bytes::BytesMut;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::mpsc;

/// A subscription: the client it belongs to, its id there, its subject, and its queue group if it names one.
type Sub = (usize, u64, String, Option<String>);
/// What clients published, by subject, in order.
type Published = Arc<Mutex<Vec<(String, Vec<u8>)>>>;
/// How the server answers a request itself: the answer to a request's payload, or none (it stays silent).
type Answerer = Arc<dyn Fn(&[u8]) -> Option<Vec<u8>> + Send + Sync>;

#[derive(Default)]
struct Routes {
    subs: Vec<Sub>,
    clients: Vec<mpsc::UnboundedSender<Vec<u8>>>,
    answers: Vec<(String, Answerer)>,
}

impl std::fmt::Debug for Routes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Routes")
            .field("subs", &self.subs)
            .finish_non_exhaustive()
    }
}

/// A fake NATS server listening on 127.0.0.1; it stops when dropped.
#[derive(Debug)]
pub struct FakeNats {
    pub port: u16,
    task: tokio::task::JoinHandle<()>,
    routes: Arc<Mutex<Routes>>,
    /// Each client's connection: ended with the server.
    conns: Arc<Mutex<Vec<tokio::task::JoinHandle<()>>>>,
    /// What clients published, by subject, in order.
    pub published: Published,
}

impl Drop for FakeNats {
    fn drop(&mut self) {
        self.task.abort();
        for conn in self.conns.lock().unwrap().drain(..) {
            conn.abort();
        }
    }
}

/// Whether `subject` matches a subscription's `pattern`.
pub(crate) fn matches(pattern: &str, subject: &str) -> bool {
    let (p, s): (Vec<&str>, Vec<&str>) = (pattern.split('.').collect(), subject.split('.').collect());
    for (i, token) in p.iter().enumerate() {
        match *token {
            ">" => return s.len() > i,
            "*" if i < s.len() => {}
            t if s.get(i) == Some(&t) => {}
            _ => return false,
        }
    }
    p.len() == s.len()
}

impl FakeNats {
    /// A server taking any client, or only those that give `token`.
    pub async fn start(token: Option<&str>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let routes = Arc::new(Mutex::new(Routes::default()));
        let published = Arc::new(Mutex::new(Vec::new()));
        let token = token.map(str::to_owned);
        let conns = Arc::new(Mutex::new(Vec::new()));
        let (r, p, c) = (Arc::clone(&routes), Arc::clone(&published), Arc::clone(&conns));
        let kept = Arc::clone(&routes);
        let task = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    return;
                };
                let conn = tokio::spawn(serve(stream, Arc::clone(&r), Arc::clone(&p), token.clone()));
                c.lock().unwrap().push(conn);
            }
        });
        Self {
            port,
            task,
            routes: kept,
            conns,
            published,
        }
    }

    /// Answer each request on a subject matching `pattern` with what `answer` gives for its JSON (silence for
    /// `None`), as a device or a registry listening there would.
    pub fn answer(
        &self,
        pattern: &str,
        answer: impl Fn(&serde_json::Value) -> Option<serde_json::Value> + Send + Sync + 'static,
    ) {
        let answerer: Answerer = Arc::new(move |payload: &[u8]| {
            let asked = serde_json::from_slice(payload).unwrap_or_default();
            answer(&asked).map(|a| a.to_string().into_bytes())
        });
        self.routes
            .lock()
            .unwrap()
            .answers
            .push((pattern.to_owned(), answerer));
    }

    /// Publish `value` on `subject` as a device would: every subscription that matches hears it.
    pub fn send(&self, subject: &str, value: &serde_json::Value) {
        route(
            &self.routes,
            usize::MAX,
            subject,
            None,
            value.to_string().as_bytes(),
        );
    }
}

async fn serve(
    stream: tokio::net::TcpStream,
    routes: Arc<Mutex<Routes>>,
    published: Published,
    token: Option<String>,
) {
    let (mut reader, mut writer) = stream.into_split();
    let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
    let me = {
        let mut r = routes.lock().unwrap();
        r.clients.push(tx.clone());
        r.clients.len() - 1
    };
    let info = format!(
        "INFO {{\"server_id\":\"fake\",\"max_payload\":65536,\"headers\":true,\"auth_required\":{}}}\r\n",
        token.is_some()
    );
    let _ = tx.send(info.into_bytes());
    let writing = tokio::spawn(async move {
        while let Some(bytes) = rx.recv().await {
            if writer.write_all(&bytes).await.is_err() {
                return;
            }
        }
    });
    // The writer ends when this connection does, aborted or not.
    struct Ends(tokio::task::JoinHandle<()>);
    impl Drop for Ends {
        fn drop(&mut self) {
            self.0.abort();
        }
    }
    let _ends = Ends(writing);
    let mut buf = BytesMut::new();
    loop {
        while let Some(end) = buf.windows(2).position(|w| w == b"\r\n") {
            let line = String::from_utf8_lossy(&buf[..end]).to_string();
            let words: Vec<&str> = line.split_ascii_whitespace().collect();
            let op = words.first().map(|w| w.to_ascii_uppercase()).unwrap_or_default();
            if op == "PUB" {
                let size: usize = words.last().and_then(|n| n.parse().ok()).unwrap_or(0);
                if buf.len() < end + 2 + size + 2 {
                    break;
                }
                let payload = buf[end + 2..end + 2 + size].to_vec();
                let _ = buf.split_to(end + 2 + size + 2);
                let (subject, reply) = (
                    words[1].to_owned(),
                    (words.len() == 4).then(|| words[2].to_owned()),
                );
                published.lock().unwrap().push((subject.clone(), payload.clone()));
                route(&routes, me, &subject, reply.as_deref(), &payload);
                continue;
            }
            let _ = buf.split_to(end + 2);
            match op.as_str() {
                "CONNECT" => {
                    let given: serde_json::Value =
                        serde_json::from_str(line.trim_start_matches(|c: char| c != '{')).unwrap_or_default();
                    if let Some(t) = &token
                        && given.get("auth_token").and_then(|v| v.as_str()) != Some(t)
                    {
                        let _ = tx.send(b"-ERR 'Authorization Violation'\r\n".to_vec());
                        // Time for the refusal to be written before the connection ends.
                        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                        return;
                    }
                }
                "PING" => {
                    let _ = tx.send(b"PONG\r\n".to_vec());
                }
                "SUB" => {
                    let sid = words.last().and_then(|s| s.parse().ok()).unwrap_or(0);
                    if words[1].starts_with("forbidden.") {
                        let _ = tx.send(
                            format!(
                                "-ERR 'Permissions Violation for Subscription to \"{}\"'\r\n",
                                words[1]
                            )
                            .into_bytes(),
                        );
                    } else {
                        // `SUB subject [queue] sid`
                        let group = (words.len() == 4).then(|| words[2].to_owned());
                        routes
                            .lock()
                            .unwrap()
                            .subs
                            .push((me, sid, words[1].to_owned(), group));
                    }
                }
                "UNSUB" => {
                    let sid: u64 = words.get(1).and_then(|s| s.parse().ok()).unwrap_or(0);
                    routes
                        .lock()
                        .unwrap()
                        .subs
                        .retain(|(c, s, _, _)| !(*c == me && *s == sid));
                }
                _ => {}
            }
        }
        match reader.read_buf(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
    }
    routes.lock().unwrap().subs.retain(|(c, _, _, _)| *c != me);
}

/// Hand a published message to every other client's matching subscriptions; a request nobody hears is answered
/// 503 on its inbox.
fn route(routes: &Mutex<Routes>, from: usize, subject: &str, reply: Option<&str>, payload: &[u8]) {
    let r = routes.lock().unwrap();
    let mut heard = false;
    if let Some(reply) = reply
        && let Some((_, answer)) = r.answers.iter().find(|(p, _)| matches(p, subject))
    {
        heard = true;
        if let Some(said) = answer(payload) {
            for (client, sid, pattern, _) in &r.subs {
                if *client == from && matches(pattern, reply) {
                    let mut msg = format!("MSG {reply} {sid} {}\r\n", said.len()).into_bytes();
                    msg.extend_from_slice(&said);
                    msg.extend_from_slice(b"\r\n");
                    let _ = r.clients[*client].send(msg);
                }
            }
        }
    }
    // A queue group's message goes to one of its members: here, the first.
    let mut groups_given = Vec::new();
    for (client, sid, pattern, group) in &r.subs {
        if *client == from || !matches(pattern, subject) {
            continue;
        }
        if let Some(group) = group {
            if groups_given.contains(&group) {
                continue;
            }
            groups_given.push(group);
        }
        heard = true;
        let mut msg = match reply {
            Some(rep) => format!("MSG {subject} {sid} {rep} {}\r\n", payload.len()),
            None => format!("MSG {subject} {sid} {}\r\n", payload.len()),
        }
        .into_bytes();
        msg.extend_from_slice(payload);
        msg.extend_from_slice(b"\r\n");
        let _ = r.clients[*client].send(msg);
    }
    if let (false, Some(reply)) = (heard, reply) {
        for (client, sid, pattern, _) in &r.subs {
            if *client == from && matches(pattern, reply) {
                let headers = "NATS/1.0 503\r\n\r\n";
                let msg = format!(
                    "HMSG {reply} {sid} {} {}\r\n{headers}\r\n",
                    headers.len(),
                    headers.len()
                );
                let _ = r.clients[*client].send(msg.into_bytes());
            }
        }
    }
}
