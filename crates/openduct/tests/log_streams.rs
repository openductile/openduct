// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Log streaming, end to end: the installation's admin streams audit entries and finished runs to a webhook (signed,
//! tried again when it fails), a syslog server over TLS (RFC 5424, framed by length) and a Sentry project; a
//! destination's secret is shown to no one and logged nowhere; only the installation's admin may set them; a
//! destination removed is sent nothing more.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use studio::{JSON, call, http, owner, start, stop, until};

const SIGNING: &str = "whsec-made-up-signing-secret";
const DSN_KEY: &str = "0123456789abcdef0123456789abcdef";

/// One request a stand-in HTTP server was sent.
#[derive(Clone)]
struct Got {
    path: String,
    headers: BTreeMap<String, String>,
    body: String,
}

type Seen = Arc<Mutex<Vec<Got>>>;

/// A stand-in HTTP server keeping each request; it answers `refusing` 503s first, then 200s.
fn serve(refusing: usize) -> (String, Seen) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());
    let seen: Seen = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&seen);
    let asked = AtomicUsize::new(0);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            let _ = reader.read_line(&mut first);
            let path = first.split_whitespace().nth(1).unwrap_or_default().to_owned();
            let mut headers = BTreeMap::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                    break;
                }
                if let Some((name, value)) = line.split_once(':') {
                    headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_owned());
                }
            }
            let length = headers
                .get("content-length")
                .and_then(|l| l.parse().ok())
                .unwrap_or(0);
            let mut body = vec![0; length];
            let _ = reader.read_exact(&mut body);
            let status = if asked.fetch_add(1, Ordering::SeqCst) < refusing {
                503
            } else {
                200
            };
            kept.lock().unwrap().push(Got {
                path,
                headers,
                body: String::from_utf8_lossy(&body).into_owned(),
            });
            let _ = write!(
                stream,
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{{}}"
            );
        }
    });
    (addr, seen)
}

/// A stand-in syslog server over TLS with a certificate for `localhost` from its own CA: the CA, its port, and the
/// messages it read.
fn syslog_over_tls() -> (String, u16, Arc<Mutex<Vec<String>>>) {
    use rcgen::{
        BasicConstraints, CertificateParams, CertifiedIssuer, ExtendedKeyUsagePurpose, IsCa, KeyPair,
    };
    let mut ca = CertificateParams::new(Vec::<String>::new()).unwrap();
    ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let ca = CertifiedIssuer::self_signed(ca, KeyPair::generate().unwrap()).unwrap();
    let key = KeyPair::generate().unwrap();
    let mut server = CertificateParams::new(vec!["localhost".to_owned()]).unwrap();
    server.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let server = server.signed_by(&key, &*ca).unwrap();
    let config = Arc::new(
        rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![server.der().clone()],
                rustls::pki_types::PrivateKeyDer::Pkcs8(key.serialize_der().into()),
            )
            .unwrap(),
    );
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let messages = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&messages);
    std::thread::spawn(move || {
        for tcp in listener.incoming() {
            let Ok(tcp) = tcp else { continue };
            let connection = rustls::ServerConnection::new(Arc::clone(&config)).unwrap();
            let kept = Arc::clone(&kept);
            std::thread::spawn(move || {
                let mut reader = BufReader::new(rustls::StreamOwned::new(connection, tcp));
                loop {
                    let mut length = Vec::new();
                    if reader.read_until(b' ', &mut length).unwrap_or(0) == 0 {
                        return;
                    }
                    let Ok(n) = String::from_utf8_lossy(&length).trim().parse::<usize>() else {
                        return;
                    };
                    let mut message = vec![0; n];
                    if reader.read_exact(&mut message).is_err() {
                        return;
                    }
                    kept.lock()
                        .unwrap()
                        .push(String::from_utf8_lossy(&message).into_owned());
                }
            });
        }
    });
    (ca.pem(), port, messages)
}

fn signature(timestamp: &str, body: &str) -> String {
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, SIGNING.as_bytes());
    let signed = ring::hmac::sign(&key, format!("{timestamp}.{body}").as_bytes());
    signed.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

fn events(seen: &Seen) -> Vec<Value> {
    seen.lock()
        .unwrap()
        .iter()
        .map(|g| serde_json::from_str(&g.body).unwrap_or(Value::Null))
        .collect()
}

#[test]
#[allow(clippy::too_many_lines)]
fn audit_entries_and_runs_reach_a_webhook_syslog_and_sentry() {
    let (webhook, hooked) = serve(1);
    let (sentry, sentried) = serve(0);
    let (ca, syslog_port, logged) = syslog_over_tls();
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path());
    let studio = running.studio.clone();
    let ada = owner(&studio);
    let ws = call(&studio, &ada, "GET", "/api/session", None).body["workspaces"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Only the installation's admin sets log streaming: not a workspace's admin, not someone signed out.
    let member = json!({ "email": "grace@example.com", "name": "Grace", "password": "a long first password", "role": "admin" });
    let added = call(
        &studio,
        &ada,
        "POST",
        &format!("/api/workspaces/{ws}/members"),
        Some(&member.to_string()),
    );
    assert_eq!(added.status, 201, "{}", added.body);
    let signed = http(
        &studio,
        "POST",
        "/api/sign-in",
        &[JSON],
        Some(r#"{"email": "grace@example.com", "password": "a long first password"}"#),
    );
    let grace = vec![
        format!("cookie: {}", signed.cookie()),
        format!("x-openduct-csrf: {}", signed.body["csrf"].as_str().unwrap()),
        JSON.to_owned(),
    ];
    assert_eq!(call(&studio, &grace, "GET", "/api/log-streams", None).status, 403);
    let hers = json!({ "name": "Hers", "kind": "webhook", "address": webhook });
    assert_eq!(
        call(
            &studio,
            &grace,
            "POST",
            "/api/log-streams",
            Some(&hers.to_string())
        )
        .status,
        403
    );
    assert_eq!(http(&studio, "GET", "/api/log-streams", &[], None).status, 401);

    // Refused: what is not one, and a Sentry destination without its DSN.
    for bad in [
        json!({ "name": "Plain", "kind": "webhook", "address": "http://siem.example.com/in" }),
        json!({ "name": "Sentry", "kind": "sentry" }),
        json!({ "name": "Syslog", "kind": "syslog", "address": "localhost", "port": syslog_port, "ca": "not a CA" }),
    ] {
        let refused = call(&studio, &ada, "POST", "/api/log-streams", Some(&bad.to_string()));
        assert_eq!(refused.status, 422, "{bad}: {}", refused.body);
    }

    let made: Vec<String> = [
        json!({ "name": "SIEM", "kind": "webhook", "address": format!("{webhook}/in"), "secret": SIGNING, "events": ["audit", "runs"] }),
        json!({ "name": "Syslog", "kind": "syslog", "address": "localhost", "port": syslog_port, "tls": true, "ca": ca, "events": ["failed_runs"] }),
        json!({ "name": "Errors", "kind": "sentry", "secret": format!("{}//{DSN_KEY}@{}/42", "http:", sentry.trim_start_matches("http://")), "events": ["failed_runs"] }),
    ]
    .iter()
    .map(|body| {
        let made = call(&studio, &ada, "POST", "/api/log-streams", Some(&body.to_string()));
        assert_eq!(made.status, 201, "{body}: {}", made.body);
        made.body["id"].as_str().unwrap().to_owned()
    })
    .collect();
    let listed = call(&studio, &ada, "GET", "/api/log-streams", None);
    assert_eq!(listed.body["destinations"].as_array().unwrap().len(), 3);
    assert!(!listed.body.to_string().contains(SIGNING) && !listed.body.to_string().contains(DSN_KEY));
    assert_eq!(listed.body["destinations"][0]["secret"], true);

    // A try sends one event at once.
    let tried = call(
        &studio,
        &ada,
        "POST",
        &format!("/api/log-streams/{}/try", made[0]),
        None,
    );
    assert_eq!(tried.status, 200, "{}", tried.body);

    // A workflow made and run: its audit entries reach the webhook; its failed run, all three.
    let definition = json!({ "definition": {
        "name": "Orders", "trigger": "webhook",
        "steps": [{ "name": "charge", "stop": { "error": "card declined" } }]
    }});
    let workflow = call(
        &studio,
        &ada,
        "POST",
        "/api/workflows",
        Some(&definition.to_string()),
    );
    let ws_header = format!("x-openduct-workspace: {ws}");
    let mut in_ws = ada.clone();
    in_ws.push(ws_header);
    assert_eq!(workflow.status, 201, "{}", workflow.body);
    let id = workflow.body["id"].as_str().unwrap().to_owned();
    call(
        &studio,
        &in_ws,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    let ran = call(
        &studio,
        &in_ws,
        "POST",
        &format!("/api/workflows/{id}/run"),
        Some(r#"{"input": {}}"#),
    );
    assert_eq!(ran.status, 202, "{}", ran.body);

    until(60, "the failed run reaches the webhook", || {
        events(&hooked).iter().any(|e| e["type"] == "run")
    });
    let sent = events(&hooked);
    assert!(sent.iter().any(|e| e["type"] == "test"), "the try");
    assert!(
        sent.iter()
            .any(|e| e["type"] == "audit" && e["entry"]["action"] == "workflow.added"),
        "{sent:?}"
    );
    let run = sent.iter().find(|e| e["type"] == "run").unwrap();
    assert_eq!(run["run"]["status"], "failed");
    assert_eq!(run["run"]["step"], "charge");
    assert_eq!(run["run"]["workflow"]["name"], "Orders");
    assert_eq!(run["run"]["workspace"], ws.as_str());
    // The first try was refused and tried again; each is signed.
    let got = hooked.lock().unwrap().clone();
    assert!(
        got[1..].iter().any(|g| g.body == got[0].body),
        "the refused event is sent again"
    );
    for g in &got {
        assert_eq!(g.path, "/in");
        let expected = signature(&g.headers["x-openduct-timestamp"], &g.body);
        assert_eq!(g.headers["x-openduct-signature"], format!("sha256={expected}"));
    }

    until(30, "the failed run reaches syslog over TLS", || {
        !logged.lock().unwrap().is_empty()
    });
    let line = logged.lock().unwrap()[0].clone();
    assert!(line.starts_with("<131>1 "), "{line}");
    assert!(
        line.contains(" openduct - run - ") && line.contains("card declined"),
        "{line}"
    );
    assert_eq!(
        logged.lock().unwrap().len(),
        1,
        "failed runs only, no audit entries"
    );

    until(30, "the failed run reaches Sentry", || {
        !sentried.lock().unwrap().is_empty()
    });
    let envelope = sentried.lock().unwrap()[0].clone();
    assert_eq!(envelope.path, "/api/42/envelope/");
    assert!(envelope.headers["x-sentry-auth"].contains(&format!("sentry_key={DSN_KEY}")));
    let payload: Value = serde_json::from_str(envelope.body.lines().nth(2).unwrap()).unwrap();
    assert_eq!(payload["level"], "error");
    assert_eq!(
        payload["message"]["formatted"],
        "Orders failed at charge: card declined"
    );

    // How each has done, on this node.
    let listed = call(&studio, &ada, "GET", "/api/log-streams", None);
    let siem = listed.body["destinations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["name"] == "SIEM")
        .unwrap()
        .clone();
    assert!(siem["sent"].as_u64().unwrap() >= 2, "{siem}");

    // Removed: sent nothing more.
    for id in &made {
        assert_eq!(
            call(&studio, &ada, "DELETE", &format!("/api/log-streams/{id}"), None).status,
            200
        );
    }
    let before = hooked.lock().unwrap().len();
    call(
        &studio,
        &in_ws,
        "POST",
        &format!("/api/workflows/{id}/run"),
        Some(r#"{"input": {}}"#),
    );
    std::thread::sleep(std::time::Duration::from_secs(3));
    assert_eq!(hooked.lock().unwrap().len(), before, "removed, yet sent to");
    assert!(
        call(&studio, &ada, "GET", "/api/log-streams", None).body["destinations"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    stop(running);
    let log = std::fs::read_to_string(data.path().join("openduct.log")).unwrap_or_default();
    assert!(
        !log.contains(SIGNING) && !log.contains(DSN_KEY),
        "a secret was logged"
    );
}
