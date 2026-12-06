// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The HTTP step's other ways, for real: a server whose certificate is of its own making, reached only by a step
//! that says `certificate: unchecked`; and a proxy of the test's own, which the step's requests go through, signed
//! in with its credential - and refused on this machine's network unless the installation allows it; and a
//! service's every sign-in challenge kept.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use openduct_expr::Value;
use openduct_flow::{Credential, Event, Live, Outcome, RunRecord, Secrets, Workflow, run};
use serde_json::{Value as Json, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[derive(Debug)]
struct Kept(BTreeMap<String, Credential>);

impl Secrets for Kept {
    fn get(&self, name: &str) -> Option<Credential> {
        self.0.get(name).cloned()
    }
}

fn live(allow_private: bool) -> Live {
    let proxy = Credential {
        kind: "basic".to_owned(),
        fields: [("username", "ann"), ("password", "made-up password")]
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
    };
    Live::new("127.0.0.1:1", allow_private)
        .unwrap()
        .with_secrets(Arc::new(Kept(BTreeMap::from([("office".to_owned(), proxy)]))))
}

async fn go(workflow: &str, effects: &Live) -> RunRecord {
    let workflow = Workflow::parse(workflow).unwrap();
    let event = Event {
        value: Value::Null,
        details: Value::Null,
    };
    run(&workflow, &event, effects).await
}

fn failed(record: &RunRecord) -> String {
    match &record.outcome {
        Outcome::Failed { error, .. } => error.clone(),
        other => panic!("not failed: {other:?}"),
    }
}

fn body(record: &RunRecord) -> Json {
    assert_eq!(record.outcome, Outcome::Done, "{record:?}");
    let step = record.steps.iter().find(|s| s.name == "call").unwrap();
    serde_json::from_str::<Json>(&step.result.to_json()).unwrap()["body"].clone()
}

/// Reads a request's head; answers `{"seen": <its first line>, "proxy_auth": <its Proxy-Authorization>}`.
async fn answer<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin>(mut stream: S) {
    let mut seen = Vec::new();
    let mut buf = [0u8; 4096];
    while !seen.windows(4).any(|w| w == b"\r\n\r\n") {
        match stream.read(&mut buf).await {
            Ok(0) | Err(_) => return,
            Ok(n) => seen.extend_from_slice(&buf[..n]),
        }
    }
    let head = String::from_utf8_lossy(&seen).into_owned();
    let first = head.lines().next().unwrap_or_default().to_owned();
    let auth = head.lines().find_map(|l| {
        l.to_ascii_lowercase()
            .starts_with("proxy-authorization:")
            .then(|| l["proxy-authorization:".len()..].trim().to_owned())
    });
    let text = json!({ "seen": first, "proxy_auth": auth }).to_string();
    let _ = stream
        .write_all(
            format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}",
                text.len()
            )
            .as_bytes(),
        )
        .await;
    let _ = stream.shutdown().await;
}

/// A server over TLS, its certificate of its own making: its port.
async fn https_server() -> u16 {
    let made = rcgen::generate_simple_self_signed(vec!["localhost".to_owned()]).unwrap();
    let _ = rustls::crypto::ring::default_provider().install_default();
    let config = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(
            vec![rustls::pki_types::CertificateDer::from(made.cert.der().to_vec())],
            rustls::pki_types::PrivateKeyDer::try_from(made.signing_key.serialize_der()).unwrap(),
        )
        .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                if let Ok(tls) = acceptor.accept(tcp).await {
                    answer(tls).await;
                }
            });
        }
    });
    port
}

/// A proxy of the test's own, answering every request itself: its port, and how many it took.
async fn proxy() -> (u16, Arc<Mutex<u32>>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let took = Arc::new(Mutex::new(0));
    let counted = Arc::clone(&took);
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            *counted.lock().unwrap() += 1;
            tokio::spawn(answer(tcp));
        }
    });
    (port, took)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_certificate_of_the_server_s_own_making_is_taken_only_when_the_step_says() {
    let port = https_server().await;
    let step = |more: &str| {
        format!(
            "format: 2\nname: Device\ntrigger: manual\nsteps:\n  - name: call\n    http:\n      url: https://localhost:{port}/status\n{more}"
        )
    };
    let effects = live(true);
    let e = failed(&go(&step(""), &effects).await);
    assert!(e.to_lowercase().contains("certificate"), "{e}");
    let got = body(&go(&step("      certificate: unchecked\n"), &effects).await);
    assert_eq!(got["seen"], "GET /status HTTP/1.1");
    // Every other step still checks: the unchecked way is the one step's alone.
    let e = failed(&go(&step("      certificate: checked\n"), &effects).await);
    assert!(e.to_lowercase().contains("certificate"), "{e}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_step_s_requests_go_through_its_proxy_signed_in_with_its_credential() {
    let (port, took) = proxy().await;
    let step = |proxy: &str| {
        format!(
            "format: 2\nname: Through\ntrigger: manual\nsteps:\n  - name: call\n    http:\n      url: http://api.example.com/items?page=2\n      proxy: {proxy}\n"
        )
    };
    let got = body(
        &go(
            &step(&format!(
                "{{ url: \"http://127.0.0.1:{port}\", credential: office }}"
            )),
            &live(true),
        )
        .await,
    );
    assert_eq!(got["seen"], "GET http://api.example.com/items?page=2 HTTP/1.1");
    // ann:made-up password, as HTTP basic.
    assert_eq!(got["proxy_auth"], "Basic YW5uOm1hZGUtdXAgcGFzc3dvcmQ=");
    let got = body(&go(&step(&format!("http://127.0.0.1:{port}")), &live(true)).await);
    assert_eq!(got["proxy_auth"], Json::Null);
    assert_eq!(*took.lock().unwrap(), 2);

    // A proxy on this machine's network, where the installation does not allow it: refused, nothing sent.
    let e = failed(&go(&step(&format!("http://127.0.0.1:{port}")), &live(false)).await);
    assert!(e.contains("the proxy:"), "{e}");
    assert_eq!(*took.lock().unwrap(), 2);
    // A credential of another kind does not sign in to a proxy.
    let e = failed(
        &go(
            &step(&format!(
                "{{ url: \"http://127.0.0.1:{port}\", credential: nowhere }}"
            )),
            &live(true),
        )
        .await,
    );
    assert!(e.contains("nowhere"), "{e}");
}

#[test]
fn certificate_and_proxy_are_checked_when_the_workflow_is_read() {
    let wrong = |settings: &str| {
        Workflow::parse(&format!(
            "format: 2\nname: W\ntrigger: manual\nsteps:\n  - name: s\n    http:\n      url: https://api.example.com/x\n{settings}"
        ))
        .unwrap_err()
    };
    for (settings, said) in [
        (
            "      certificate: ignore\n",
            "checked (the default) or unchecked",
        ),
        ("      proxy: proxy.example.com\n", "a proxy's address"),
        (
            "      proxy: http://ann:pw@proxy.example.com\n",
            "name a basic credential",
        ),
        (
            "      proxy: { address: http://proxy.example.com }\n",
            "not a setting of proxy",
        ),
        ("      proxy: { credential: office }\n", "proxy.url"),
        ("      proxy: [1]\n", "its address, or url and credential"),
    ] {
        let e = wrong(settings);
        assert!(e.contains(said), "{settings}: {e}");
    }
}

/// A service that offers two ways to sign in, a digest first and basic after, each in a WWW-Authenticate header of
/// its own: every challenge is kept, so the digest one is answered.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_digest_challenge_offered_before_another_is_answered() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut tcp, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut seen = Vec::new();
                let mut buf = [0u8; 4096];
                while !seen.windows(4).any(|w| w == b"\r\n\r\n") {
                    match tcp.read(&mut buf).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => seen.extend_from_slice(&buf[..n]),
                    }
                }
                let head = String::from_utf8_lossy(&seen).to_ascii_lowercase();
                let answer = if head.contains("authorization: digest username=\"ann\"") {
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 11\r\nconnection: close\r\n\r\n{\"ok\":true}".to_owned()
                } else {
                    "HTTP/1.1 401 Unauthorized\r\nwww-authenticate: Digest realm=\"files\", qop=\"auth\", nonce=\"n-1\"\r\n\
                     www-authenticate: Basic realm=\"files\"\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
                        .to_owned()
                };
                let _ = tcp.write_all(answer.as_bytes()).await;
                let _ = tcp.shutdown().await;
            });
        }
    });
    let digest = Credential {
        kind: "digest".to_owned(),
        fields: [("username", "ann"), ("password", "made-up password")]
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
    };
    let effects = Live::new("127.0.0.1:1", true)
        .unwrap()
        .with_secrets(Arc::new(Kept(BTreeMap::from([("files".to_owned(), digest)]))));
    let got = body(
        &go(
            &format!(
                "format: 2\nname: Files\ntrigger: manual\nsteps:\n  - name: call\n    http:\n      url: http://127.0.0.1:{port}/a\n      credential: files\n"
            ),
            &effects,
        )
        .await,
    );
    assert_eq!(got, json!({ "ok": true }));
}
