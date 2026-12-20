// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What the tests of runs taken up again after a restart share: `openduct start` on a data folder of its own, killed
//! (SIGKILL: nothing of it runs on) or stopped (SIGTERM) and started again on the same folder, its admin acting by a
//! token that lasts across starts; and a service on this machine that counts what it is sent, by path, holding a
//! call to a path that ends in `slow` for a while - the moment a test kills the program.

#![allow(dead_code, unreachable_pub)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::studio::{self, JSON, Running, http};

const TOKEN: &str = "3b9e0c7a1d5f4e2b8c6a0f9e1d3c5b7a9e8f7d6c5b4a3f2e1d0c9b8a7f6e5d4c";

/// An installation's folders: its data, and the admin's token apart from it.
pub struct Installation {
    data: tempfile::TempDir,
    secrets: tempfile::TempDir,
    /// `keep_values` as OpenDuct is told it: all, or none (sealed with the studio's key).
    keep: &'static str,
}

impl Installation {
    pub fn new(keep: &'static str) -> Self {
        let secrets = tempfile::tempdir().unwrap();
        std::fs::write(secrets.path().join("admin.token"), format!("{TOKEN}\n")).unwrap();
        Self {
            data: tempfile::tempdir().unwrap(),
            secrets,
            keep,
        }
    }

    pub fn data(&self) -> &Path {
        self.data.path()
    }

    fn token_file(&self) -> PathBuf {
        self.secrets.path().join("admin.token")
    }

    /// `openduct start` on it: a workflow may reach this machine (the counting service).
    pub fn start(&self) -> Running {
        let token = self.token_file().display().to_string();
        studio::start_with(
            self.data(),
            &[
                "--listen",
                "127.0.0.1:0",
                "--studio-listen",
                "127.0.0.1:0",
                "--allow-private-network",
                "--setup-admin",
                "ops@example.com",
                "--admin-token-file",
                &token,
            ],
            &[("OPENDUCT_KEEP_VALUES", self.keep)],
        )
    }
}

/// Kills it as a crash does: nothing of it runs on, nothing is said goodbye.
pub fn kill(mut running: Running) {
    let _ = running.child.kill();
    let _ = running.child.wait();
}

/// Stops it as a service manager does (SIGTERM): how long it took.
#[cfg(unix)]
pub fn stop(mut running: Running) -> Duration {
    let begun = Instant::now();
    let pid = running.child.id().to_string();
    let sent = std::process::Command::new("kill")
        .args(["-TERM", &pid])
        .status()
        .unwrap();
    assert!(sent.success());
    let deadline = begun + Duration::from_secs(40);
    while running.child.try_wait().unwrap().is_none() {
        assert!(Instant::now() < deadline, "it did not stop");
        std::thread::sleep(Duration::from_millis(50));
    }
    begun.elapsed()
}

/// A request as the admin, by the token.
pub fn admin(studio: &str, method: &str, path: &str, body: Option<&Value>) -> studio::Answer {
    let auth = format!("authorization: Bearer {TOKEN}");
    let body = body.map(Value::to_string);
    http(studio, method, path, &[auth.as_str(), JSON], body.as_deref())
}

/// A workflow made and made live: its id.
pub fn make(studio: &str, definition: &Value) -> String {
    let made = admin(
        studio,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": definition })),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();
    let on = admin(
        studio,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(&json!({ "active": true })),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    id
}

/// The workflow's webhook address.
pub fn hook(studio: &str, id: &str) -> String {
    let got = admin(studio, "GET", &format!("/api/workflows/{id}"), None);
    got.body["hook"].as_str().unwrap().to_owned()
}

/// The runs its history keeps.
pub fn runs(studio: &str, id: &str) -> Vec<Value> {
    let answer = admin(studio, "GET", &format!("/api/workflows/{id}/runs"), None);
    answer.body["runs"].as_array().cloned().unwrap_or_default()
}

/// Its runs that ended, each once: (run, status).
pub fn ended(studio: &str, id: &str) -> Vec<(String, String)> {
    runs(studio, id)
        .iter()
        .filter(|r| r["status"] != "waiting")
        .map(|r| {
            (
                r["run"].as_str().unwrap_or_default().to_owned(),
                r["status"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect()
}

/// Waits for `ready`, for up to `secs` seconds, saying `what` when it does not come - with the program's log.
pub fn until(data: &Path, secs: u64, what: &str, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(secs);
    while !ready() {
        if Instant::now() > deadline {
            let log = std::fs::read_to_string(data.join("openduct.log")).unwrap_or_default();
            let tail: String = log
                .lines()
                .rev()
                .take(60)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<Vec<_>>()
                .join("\n");
            panic!("{what}\n--- the program's log, its end ---\n{tail}");
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// A call the service took: its path and the key it carried.
#[derive(Debug, Clone)]
pub struct Call {
    pub path: String,
    pub key: Option<String>,
}

/// A service on this machine that counts what it is sent.
pub struct Service {
    pub base: String,
    calls: Arc<Mutex<Vec<Call>>>,
    /// While set, a call to a path ending in `flaky` is answered 500.
    failing: Arc<AtomicBool>,
}

impl Service {
    /// It holds a call to a path ending in `slow` for `slow`, then answers it.
    pub fn start(slow: Duration) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let calls: Arc<Mutex<Vec<Call>>> = Arc::default();
        let failing = Arc::new(AtomicBool::new(true));
        let (kept, fails) = (Arc::clone(&calls), Arc::clone(&failing));
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (kept, fails) = (Arc::clone(&kept), Arc::clone(&fails));
                std::thread::spawn(move || answer(stream, &kept, slow, &fails));
            }
        });
        Self { base, calls, failing }
    }

    /// From now on a path ending in `flaky` is answered well.
    pub fn mend(&self) {
        self.failing.store(false, Ordering::SeqCst);
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}/{path}", self.base)
    }

    pub fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }

    /// How many calls came to `path`.
    pub fn count(&self, path: &str) -> usize {
        self.calls().iter().filter(|c| c.path == path).count()
    }

    /// The keys the calls to `path` carried.
    pub fn keys(&self, path: &str) -> Vec<Option<String>> {
        self.calls()
            .into_iter()
            .filter(|c| c.path == path)
            .map(|c| c.key)
            .collect()
    }
}

fn answer(stream: TcpStream, calls: &Mutex<Vec<Call>>, slow: Duration, failing: &AtomicBool) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let path = line
        .split(' ')
        .nth(1)
        .unwrap_or_default()
        .trim_start_matches('/')
        .split('?')
        .next()
        .unwrap_or_default()
        .to_owned();
    let (mut length, mut key) = (0usize, None);
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).is_err() || header.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = header.trim().split_once(':') {
            match name.trim().to_ascii_lowercase().as_str() {
                "content-length" => length = value.trim().parse().unwrap_or(0),
                "idempotency-key" => key = Some(value.trim().to_owned()),
                _ => {}
            }
        }
    }
    let mut body = vec![0u8; length];
    let _ = reader.read_exact(&mut body);
    calls.lock().unwrap().push(Call {
        path: path.clone(),
        key,
    });
    if path.ends_with("slow") {
        std::thread::sleep(slow);
    }
    let status = if path.ends_with("flaky") && failing.load(Ordering::SeqCst) {
        "500 Internal Server Error"
    } else {
        "200 OK"
    };
    let said = json!({ "ok": true, "path": path }).to_string();
    let mut stream = reader.into_inner();
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{said}",
        said.len()
    );
}
