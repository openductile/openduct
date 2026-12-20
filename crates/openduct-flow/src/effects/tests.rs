// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Tests of [`super`]'s own helpers.

use super::*;

/// A stand-in for a system outside: it answers every request with 200, and counts them.
fn stub() -> (String, Arc<std::sync::atomic::AtomicUsize>) {
    use std::io::{Read as _, Write as _};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let seen = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = Arc::clone(&seen);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}");
        }
    });
    (format!("http://{addr}/orders"), seen)
}

fn get(url: &str) -> HttpRequest {
    HttpRequest {
        read: false,
        method: "POST".to_owned(),
        url: url.to_owned(),
        headers: Vec::new(),
        query: Vec::new(),
        body: Some(("application/json".to_owned(), b"{}".to_vec())),
        timeout: Duration::from_secs(5),
    }
}

#[tokio::test]
async fn a_blocked_live_reaches_nothing_outside_and_says_why() {
    let (url, seen) = stub();
    // Not blocked: the request reaches the stand-in (so the stand-in counts).
    let live = Live::new("127.0.0.1:9", true).unwrap();
    live.http(get(&url)).await.unwrap();
    assert_eq!(seen.load(std::sync::atomic::Ordering::SeqCst), 1);
    // Blocked: refused with the words given, and nothing reaches it.
    let why = "this is a restore test copy: nothing reaches outside";
    let blocked = Live::new("127.0.0.1:9", true).unwrap().with_outbound_blocked(why);
    assert_eq!(blocked.http(get(&url)).await.unwrap_err(), why);
    assert_eq!(blocked.http_bytes(get(&url)).await.unwrap_err(), why);
    assert_eq!(
        seen.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "nothing more reached it"
    );
    // The steps that reach by other means only say what they would do, as in a test run.
    assert!(matches!(blocked.storage(), crate::storage::Reach::Shown));
    assert!(matches!(blocked.web(), crate::web::Reach::Shown));
    assert!(matches!(blocked.browser(), crate::browser::Reach::Shown));
    assert!(matches!(blocked.computer(), crate::computer::Reach::Shown));
    assert!(matches!(blocked.shell(), crate::shell::Reach::Shown));
    assert!(matches!(live.shell(), crate::shell::Reach::Live(_)));
}
