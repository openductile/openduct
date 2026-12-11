// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Where a vendor sends a person back after an app sign-in, and the state that comes with them: the return address is
//! the configured one (`--studio-url`, else `localhost` on this machine alone), whatever a request names; the state
//! names its installation, is signed with its key, and is taken once - so installations sharing one return address
//! are told apart, and a changed or replayed state is refused in plain words.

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
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;
use studio::{Answer, OPENDUCT, Running, call, http, owner, start_with, stop};

/// `%XX` and `+` undone.
fn decode(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() + 1 => {
                out.push(u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap(), 16).unwrap());
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap()
}

fn pairs(text: &str) -> BTreeMap<String, String> {
    text.split('&')
        .filter_map(|p| p.split_once('='))
        .map(|(k, v)| (decode(k), decode(v)))
        .collect()
}

/// A stand-in vendor: `/token` trades `code-1` for a token for the client `cid`, and keeps the return address each
/// trade named.
fn vendor(returns: Arc<Mutex<Vec<String>>>) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut seen = Vec::new();
            let mut buf = [0u8; 8192];
            let (head, body) = loop {
                match stream.read(&mut buf) {
                    Ok(0) | Err(_) => break (String::new(), String::new()),
                    Ok(n) => seen.extend_from_slice(&buf[..n]),
                }
                let text = String::from_utf8_lossy(&seen).into_owned();
                if let Some((head, body)) = text.split_once("\r\n\r\n") {
                    let length = head
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    if body.len() >= length {
                        break (head.to_owned(), body.to_owned());
                    }
                }
            };
            let form = pairs(&body);
            let (status, answer) = if head.starts_with("POST /token")
                && form.get("code").map(String::as_str) == Some("code-1")
                && form.get("client_id").map(String::as_str) == Some("cid")
            {
                returns
                    .lock()
                    .unwrap()
                    .push(form.get("redirect_uri").cloned().unwrap_or_default());
                (200, r#"{"access_token": "at-1", "expires_in": 3600}"#)
            } else {
                (400, r#"{"error": "invalid_grant"}"#)
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                answer.len()
            );
        }
    });
    at
}

/// A folder with an app whose person signs in at the vendor at `at`.
fn apps(at: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("fakevendor")).unwrap();
    std::fs::write(
        dir.path().join("fakevendor/app.yaml"),
        format!(
            "app: fakevendor\nname: Fake Vendor\nhosts: [127.0.0.1]\nbase_url: http://{at}/v1\nsign_in:\n  - id: fakevendor\n    label: Sign in at Fake Vendor\n    oauth2:\n      authorize: http://{at}/authorize\n      token: http://{at}/token\n      scopes: [profile]\n    headers: {{ Authorization: \"Bearer {{{{ credential.access_token }}}}\" }}\nactions:\n  me:\n    label: Who I am\n    method: GET\n    path: /me\n    result: value\n"
        ),
    )
    .unwrap();
    dir
}

/// `openduct start` on ports of its own, with the apps of `apps` and `more`.
fn running(data: &Path, apps: &Path, more: &[&str]) -> Running {
    let mut args = vec![
        "--listen",
        "127.0.0.1:0",
        "--studio-listen",
        "127.0.0.1:0",
        "--allow-private-network",
        "--apps-dir",
        apps.to_str().unwrap(),
    ];
    args.extend_from_slice(more);
    start_with(data, &args, &[])
}

/// What Connect is sent: the sign-in, the credential's name, and the client of the person's app at the vendor.
const CONNECT: &str = r#"{"sign_in": "fakevendor", "name": "vendor", "fields": {"client_id": "cid", "client_secret": "csecret"}}"#;

/// The kinds of credential, asked with the signed-in headers and `extra`: with the address a person's app at the
/// vendor lists.
fn kinds(studio: &str, signed: &[String], extra: &[&str]) -> Answer {
    let mut headers: Vec<&str> = signed.iter().map(String::as_str).collect();
    headers.extend_from_slice(extra);
    let listed = http(studio, "GET", "/api/credential-kinds", &headers, None);
    assert_eq!(listed.status, 200, "{}", listed.body);
    listed
}

/// Connect started with the signed-in headers and `extra`: the vendor's address it sends the person to, as its query.
fn connect(studio: &str, signed: &[String], extra: &[&str]) -> BTreeMap<String, String> {
    let mut headers: Vec<&str> = signed.iter().map(String::as_str).collect();
    headers.extend_from_slice(extra);
    let started = http(studio, "POST", "/api/oauth/start", &headers, Some(CONNECT));
    assert_eq!(started.status, 200, "{}", started.body);
    pairs(started.body["url"].as_str().unwrap().split_once('?').unwrap().1)
}

/// The installation a state names: its second part.
fn installation(state: &str) -> String {
    state.split('.').nth(1).unwrap().to_owned()
}

/// The person back from the vendor with `state`.
fn back(studio: &str, signed: &[String], state: &str) -> Answer {
    call(
        studio,
        signed,
        "GET",
        &format!("/oauth/callback?code=code-1&state={state}"),
        None,
    )
}

fn location(answer: &Answer) -> String {
    decode(answer.body["location"].as_str().unwrap())
}

/// `state` with its `part`th part (dot-separated) replaced.
fn with_part(state: &str, part: usize, value: &str) -> String {
    let mut parts: Vec<&str> = state.split('.').collect();
    parts[part] = value;
    parts.join(".")
}

#[test]
fn the_return_address_is_the_configured_one_whatever_a_request_names() {
    let returns = Arc::new(Mutex::new(Vec::new()));
    let at = vendor(Arc::clone(&returns));
    let apps = apps(&at);
    let data = tempfile::tempdir().unwrap();
    let running = running(
        data.path(),
        apps.path(),
        &[
            "--studio-url",
            "https://flows.example.com/",
            "--studio-host",
            "alias.example",
            "--installation-id",
            "acme-01",
        ],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let wanted = "https://flows.example.com/oauth/callback";

    let listed = kinds(&studio, &signed, &[]);
    assert_eq!(listed.body["callback"], wanted, "{}", listed.body);
    assert_eq!(listed.body["callback_needs"], Value::Null);
    // The installation is named in the state alone: no route shows it.
    assert!(listed.body.get("installation").is_none(), "{}", listed.body);

    // However the studio is reached, and whatever a request says of its host, the vendor is told the same address,
    // and the state names this installation.
    for extra in [
        &[][..],
        &["host: alias.example"][..],
        &["host: alias.example:443", "x-forwarded-host: attacker.example"][..],
        &[
            "forwarded: host=attacker.example;proto=http",
            "x-forwarded-proto: http",
        ][..],
    ] {
        let q = connect(&studio, &signed, extra);
        assert_eq!(q["redirect_uri"], wanted, "{extra:?}");
        assert!(q["state"].starts_with("o1.acme-01."), "{}", q["state"]);
        assert_eq!(
            kinds(&studio, &signed, extra).body["callback"],
            wanted,
            "{extra:?}"
        );
    }

    // Back from the vendor: the code traded with the credential's client and the same configured address, and kept.
    let q = connect(&studio, &signed, &["host: alias.example"]);
    let state = q["state"].clone();
    let done = back(&studio, &signed, &state);
    assert_eq!(location(&done), "/credentials?connected=vendor", "{}", done.body);
    assert_eq!(returns.lock().unwrap().as_slice(), [wanted]);

    // The same state again: refused, and the vendor not asked.
    let again = back(&studio, &signed, &state);
    assert_eq!(
        location(&again),
        "/credentials?oauth_error=that sign-in was already used: connect again"
    );
    assert_eq!(returns.lock().unwrap().len(), 1);

    // A state changed on the way: refused, and saying so; none of these takes the state they were made from.
    let fresh = connect(&studio, &signed, &[])["state"].clone();
    let parts: Vec<&str> = fresh.split('.').collect();
    let mut signature: Vec<char> = parts[4].chars().collect();
    signature[3] = if signature[3] == 'A' { 'B' } else { 'A' };
    let signature: String = signature.into_iter().collect();
    for (changed, said) in [
        (with_part(&fresh, 4, &signature), "came back changed on the way"),
        (with_part(&fresh, 2, "4102444800"), "came back changed on the way"),
        (with_part(&fresh, 3, "AAAA"), "came back changed on the way"),
        (
            with_part(&fresh, 1, "bravo-02"),
            "started at another OpenDuct installation",
        ),
        ("v1%3Anot-ours".to_owned(), "not started here"),
    ] {
        let refused = back(&studio, &signed, &changed);
        assert!(location(&refused).contains(said), "{changed}: {}", refused.body);
    }
    // No signed-in person: nothing is taken. The first visit is sent on once, from a page of the studio's own (a
    // browser keeps the session cookie back from another site's page); the second still has no one signed in.
    let first = http(
        &studio,
        "GET",
        &format!("/oauth/callback?code=code-1&state={fresh}"),
        &[],
        None,
    );
    assert_eq!(first.status, 200);
    assert!(
        first.headers.to_lowercase().contains("text/html"),
        "{}",
        first.headers
    );
    let anonymous = http(
        &studio,
        "GET",
        &format!("/oauth/callback?code=code-1&state={fresh}&again=1"),
        &[],
        None,
    );
    assert!(location(&anonymous).contains("sign in to the studio first"));
    assert_eq!(returns.lock().unwrap().len(), 1);
    let done = back(&studio, &signed, &fresh);
    assert_eq!(location(&done), "/credentials?connected=vendor", "{}", done.body);
    assert_eq!(returns.lock().unwrap().len(), 2);
    stop(running);
}

#[test]
fn without_a_public_address_the_return_is_this_machine_or_none() {
    let returns = Arc::new(Mutex::new(Vec::new()));
    let at = vendor(Arc::clone(&returns));
    let apps = apps(&at);

    // On this machine's own address: localhost, on the studio's port - not the name a request gives.
    let data = tempfile::tempdir().unwrap();
    let first = running(data.path(), apps.path(), &["--studio-host", "alias.example"]);
    let studio_at = first.studio.clone();
    let signed = owner(&studio_at);
    let port = studio_at.rsplit(':').next().unwrap();
    let wanted = format!("http://localhost:{port}/oauth/callback");
    for extra in [&[][..], &["host: alias.example"][..]] {
        let listed = kinds(&studio_at, &signed, extra);
        assert_eq!(listed.body["callback"], wanted.as_str(), "{}", listed.body);
        assert_eq!(connect(&studio_at, &signed, extra)["redirect_uri"], wanted);
    }
    // Its name, derived from its key, is the one its states carry, the same after a restart.
    let named = installation(&connect(&studio_at, &signed, &[])["state"]);
    assert_eq!(named.len(), 16, "{named}");
    stop(first);
    let again = running(data.path(), apps.path(), &[]);
    let signed_again = {
        let made = http(
            &again.studio,
            "POST",
            "/api/sign-in",
            &[studio::JSON],
            Some(r#"{"email": "ada@example.com", "password": "correct horse battery"}"#),
        );
        assert_eq!(made.status, 200, "{}", made.body);
        vec![
            format!("cookie: {}", made.cookie()),
            format!("x-openduct-csrf: {}", made.body["csrf"].as_str().unwrap()),
            studio::JSON.to_owned(),
        ]
    };
    assert_eq!(
        installation(&connect(&again.studio, &signed_again, &[])["state"]),
        named
    );
    stop(again);

    // Reached through an HTTPS proxy with no --studio-url: no address is guessed, and Connect says what to do, even
    // with a client given.
    let data = tempfile::tempdir().unwrap();
    let proxied = running(data.path(), apps.path(), &["--studio-secure-cookies"]);
    let signed = owner(&proxied.studio);
    let listed = kinds(&proxied.studio, &signed, &[]);
    assert_eq!(listed.body["callback"], Value::Null, "{}", listed.body);
    assert!(
        listed.body["callback_needs"]
            .as_str()
            .unwrap()
            .contains("--studio-url"),
        "{}",
        listed.body
    );
    for body in [CONNECT, r#"{"sign_in": "oauth2", "name": "crm"}"#] {
        let refused = call(&proxied.studio, &signed, "POST", "/api/oauth/start", Some(body));
        assert_eq!(refused.status, 409, "{}", refused.body);
        assert!(
            refused.body["error"].as_str().unwrap().contains("--studio-url"),
            "{}",
            refused.body
        );
    }
    stop(proxied);
    assert!(returns.lock().unwrap().is_empty());
}

#[test]
fn two_installations_sharing_one_return_host_are_told_apart_by_the_state() {
    let returns = Arc::new(Mutex::new(Vec::new()));
    let at = vendor(Arc::clone(&returns));
    let apps = apps(&at);
    let shared = "https://return.example.com";
    let (data_a, data_b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let a = running(
        data_a.path(),
        apps.path(),
        &["--studio-url", shared, "--installation-id", "acme-01"],
    );
    let b = running(
        data_b.path(),
        apps.path(),
        &["--studio-url", shared, "--installation-id", "bravo-02"],
    );
    let (signed_a, signed_b) = (owner(&a.studio), owner(&b.studio));
    let (qa, qb) = (
        connect(&a.studio, &signed_a, &[]),
        connect(&b.studio, &signed_b, &[]),
    );
    // One return address for both, shown to each: the vendor cannot tell them apart; the state does.
    for (to, signed) in [(&a, &signed_a), (&b, &signed_b)] {
        assert_eq!(
            kinds(&to.studio, signed, &[]).body["callback"],
            format!("{shared}/oauth/callback")
        );
    }
    assert_eq!(qa["redirect_uri"], format!("{shared}/oauth/callback"));
    assert_eq!(qa["redirect_uri"], qb["redirect_uri"]);
    assert_eq!(
        (installation(&qa["state"]), installation(&qb["state"])),
        ("acme-01".to_owned(), "bravo-02".to_owned())
    );

    // A's state at B: A's, and refused; renamed for B on the way: B's key did not sign it.
    let crossed = back(&b.studio, &signed_b, &qa["state"]);
    assert!(
        location(&crossed).contains("started at another OpenDuct installation"),
        "{}",
        crossed.body
    );
    let renamed = back(&b.studio, &signed_b, &with_part(&qa["state"], 1, "bravo-02"));
    assert!(
        location(&renamed).contains("came back changed on the way"),
        "{}",
        renamed.body
    );
    assert!(returns.lock().unwrap().is_empty());

    // Each sent to the installation its state names - as a shared return address would - is taken there.
    let installations = [("acme-01", &a, &signed_a), ("bravo-02", &b, &signed_b)];
    for state in [&qa["state"], &qb["state"]] {
        let (_, to, signed) = installations
            .iter()
            .find(|(name, _, _)| *name == installation(state))
            .unwrap();
        let done = back(&to.studio, signed, state);
        assert_eq!(location(&done), "/credentials?connected=vendor", "{}", done.body);
    }
    assert_eq!(returns.lock().unwrap().len(), 2);
    stop(a);
    stop(b);
}

/// `openduct start` with `args`, which must stop on its own: what it said on stderr.
fn refused(data: &Path, args: &[&str]) -> String {
    let mut child = Command::new(OPENDUCT)
        .arg("start")
        .args(["--listen", "127.0.0.1:0", "--studio-listen", "127.0.0.1:0"])
        .args(args)
        .arg("--data-dir")
        .arg(data)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("openduct start {args:?} did not stop");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let out = child.wait_with_output().unwrap();
    assert!(!out.status.success(), "{args:?} started");
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn start_refuses_a_studio_url_or_an_installation_name_it_cannot_use() {
    let data = tempfile::tempdir().unwrap();
    for url in [
        "flows.example.com",
        "https://flows.example.com/?x=1",
        "https://user@flows.example.com",
    ] {
        let said = refused(data.path(), &["--studio-url", url]);
        assert!(said.contains("--studio-url"), "{url}: {said}");
    }
    for name in ["Acme", "acme_01", "-acme", "a.b"] {
        let said = refused(data.path(), &[&format!("--installation-id={name}")]);
        assert!(said.contains("--installation-id"), "{name}: {said}");
    }
}
