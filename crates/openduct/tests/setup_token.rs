// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The first account of a studio other machines can reach, end to end: `openduct start --studio-listen 0.0.0.0:0`
//! writes a setup token to its output, the status says the first account needs it, and the account is made only
//! with it - not without it, not with another, and never a second time. A token given in a file is the one asked
//! for, is not written out, and is asked for on this machine's own address too. A studio on 127.0.0.1 with no token
//! given makes its first account as it always did (tests/start.rs).

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(feature = "studio")]

mod studio;

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};

use studio::{JSON, OPENDUCT, http};

struct Started {
    child: Child,
    studio: String,
    /// What it wrote to its output before it said it was ready to be opened.
    said: Vec<String>,
}

impl Drop for Started {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// `openduct start` with the studio on `listen` and `more` arguments, once it has said everything it says at its
/// start.
fn start(data: &std::path::Path, listen: &str, more: &[&str]) -> Started {
    let mut child = Command::new(OPENDUCT)
        .args(["start", "--listen", "127.0.0.1:0", "--studio-listen", listen])
        .args(more)
        .arg("--data-dir")
        .arg(data)
        .stdout(Stdio::piped())
        .stderr(std::fs::File::create(data.join("openduct.log")).unwrap())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut said = Vec::new();
    let mut studio = String::new();
    loop {
        let line = lines.next().expect("openduct start said nothing").unwrap();
        if let Some(rest) = line.trim().strip_prefix("Studio:") {
            studio = rest
                .trim()
                .trim_start_matches("http://")
                .split(' ')
                .next()
                .unwrap()
                .to_owned();
        }
        let last = line.starts_with("Open the studio");
        said.push(line);
        if last {
            break;
        }
    }
    std::thread::spawn(move || lines.for_each(drop));
    Started { child, studio, said }
}

fn account(token: Option<&str>) -> String {
    let mut body = serde_json::json!({
        "name": "Ada", "email": "ada@example.com", "password": "correct horse battery",
    });
    if let Some(token) = token {
        body["setup_token"] = serde_json::json!(token);
    }
    body.to_string()
}

fn token_said(said: &[String]) -> Option<String> {
    said.iter()
        .find_map(|l| l.trim().strip_prefix("Setup token:").map(|t| t.trim().to_owned()))
}

#[test]
fn a_studio_others_can_reach_makes_its_first_account_only_with_the_token_it_wrote_out() {
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path(), "0.0.0.0:0", &[]);
    let studio = running.studio.clone();
    let token =
        token_said(&running.said).unwrap_or_else(|| panic!("no setup token said: {:?}", running.said));
    assert_eq!(token.len(), 39, "{token}");

    let status = http(&studio, "GET", "/api/status", &[], None);
    assert_eq!(status.body["setup"], true);
    assert_eq!(status.body["setup_token"], true, "{}", status.body);
    assert!(
        !status.body.to_string().contains(&token),
        "the status never says the token"
    );

    // Without the token, with a wrong one, with an empty one: refused, and no account is made.
    for wrong in [
        None,
        Some("abcd-efgh-jkmn-pqrs-tuvw-xyz0-2345-6789"),
        Some(""),
        Some("null"),
    ] {
        let refused = http(&studio, "POST", "/api/setup", &[JSON], Some(&account(wrong)));
        assert_eq!(refused.status, 403, "{wrong:?}: {}", refused.body);
        assert!(
            refused.body["error"].as_str().unwrap().contains("setup token"),
            "{}",
            refused.body
        );
        assert!(!refused.headers.to_ascii_lowercase().contains("set-cookie"));
    }
    assert_eq!(
        http(&studio, "GET", "/api/status", &[], None).body["setup"],
        true,
        "still no account"
    );

    // With it: the admin's account, signed in.
    let made = http(
        &studio,
        "POST",
        "/api/setup",
        &[JSON],
        Some(&account(Some(&token))),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let cookie = format!("cookie: {}", made.cookie());
    let session = http(&studio, "GET", "/api/session", &[&cookie], None);
    assert_eq!(session.body["account"]["admin"], true);

    // The token is done with: setup is refused whatever is sent, and the status asks for no token.
    let again = http(
        &studio,
        "POST",
        "/api/setup",
        &[JSON],
        Some(&account(Some(&token))),
    );
    assert_eq!(again.status, 409, "{}", again.body);
    let status = http(&studio, "GET", "/api/status", &[], None);
    assert_eq!(status.body["setup"], false);
    assert_eq!(status.body["setup_token"], false);

    // Its log holds no token: it was written to the output alone.
    let log = std::fs::read_to_string(data.path().join("openduct.log")).unwrap();
    assert!(!log.contains(&token), "the token is in the log");
    drop(running);

    // Started again with its account kept: no token is made or said.
    let running = start(data.path(), "0.0.0.0:0", &[]);
    assert_eq!(token_said(&running.said), None, "{:?}", running.said);
    assert!(
        !running.said.iter().any(|l| l.contains("Setup")),
        "{:?}",
        running.said
    );
}

#[test]
fn a_token_given_in_a_file_is_the_one_asked_for_on_any_address_and_is_never_written_out() {
    let data = tempfile::tempdir().unwrap();
    let secrets = tempfile::tempdir().unwrap();
    let file = secrets.path().join("setup-token");
    std::fs::write(&file, "a-setup-token-of-my-own-0123\n").unwrap();
    // On this machine's own address too: a proxy in front of it may be what others reach.
    let running = start(
        data.path(),
        "127.0.0.1:0",
        &["--studio-setup-token-file", file.to_str().unwrap()],
    );
    let studio = running.studio.clone();
    assert_eq!(token_said(&running.said), None);
    let said = running.said.join("\n");
    assert!(said.contains("--studio-setup-token-file"), "{said}");
    assert!(!said.contains("a-setup-token-of-my-own"), "{said}");
    assert_eq!(
        http(&studio, "GET", "/api/status", &[], None).body["setup_token"],
        true
    );
    let refused = http(&studio, "POST", "/api/setup", &[JSON], Some(&account(None)));
    assert_eq!(refused.status, 403, "{}", refused.body);
    let made = http(
        &studio,
        "POST",
        "/api/setup",
        &[JSON],
        Some(&account(Some("a-setup-token-of-my-own-0123"))),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    drop(running);

    // A file that holds no token stops the start, saying which setting.
    std::fs::write(&file, "short").unwrap();
    let refused = Command::new(OPENDUCT)
        .args([
            "start",
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
        ])
        .args(["--studio-setup-token-file", file.to_str().unwrap()])
        .arg("--data-dir")
        .arg(data.path())
        .output()
        .unwrap();
    assert!(!refused.status.success());
    assert!(
        String::from_utf8_lossy(&refused.stderr).contains("--studio-setup-token-file"),
        "{}",
        String::from_utf8_lossy(&refused.stderr)
    );
}

#[test]
fn a_studio_on_this_machine_alone_asks_for_no_token() {
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path(), "127.0.0.1:0", &[]);
    assert!(
        !running.said.iter().any(|l| l.contains("Setup")),
        "{:?}",
        running.said
    );
    let status = http(&running.studio, "GET", "/api/status", &[], None);
    assert_eq!(status.body["setup_token"], false);
    let made = http(
        &running.studio,
        "POST",
        "/api/setup",
        &[JSON],
        Some(&account(None)),
    );
    assert_eq!(made.status, 201, "{}", made.body);
}
