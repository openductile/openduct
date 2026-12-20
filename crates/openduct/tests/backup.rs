// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `openduct backup` and `openduct restore`, end to end on this machine: a running installation backed up while runs
//! go on, wiped, restored and running again with its credentials, history and CatchErr; a restore that refuses a
//! place in use, a damaged backup and the wrong key; an earlier data directory left as it was; backups on a schedule
//! keeping the newest few.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use studio::{JSON, OPENDUCT, OWNER, call, http, owner, start_in, stop, until};

const PORTS: [&str; 4] = ["--listen", "127.0.0.1:0", "--studio-listen", "127.0.0.1:0"];

/// `openduct <args>`: whether it ended well, and what it said on stdout and stderr.
fn openduct(args: &[&str]) -> (bool, String, String) {
    let out = Command::new(OPENDUCT).args(args).output().unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

/// A server that answers every request 200 and keeps each one's Authorization header.
fn shop() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&seen);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut auth = String::new();
            let mut length = 0usize;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                let lower = line.to_ascii_lowercase();
                if let Some(v) = lower.strip_prefix("authorization:") {
                    auth = line[line.len() - v.len()..].trim().to_owned();
                }
                if let Some(v) = lower.strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0u8; length];
            let _ = reader.read_exact(&mut body);
            kept.lock().unwrap().push(auth);
            let mut stream = stream;
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}");
        }
    });
    (addr, seen)
}

fn runs(studio: &str, signed: &[String], id: &str) -> Vec<Value> {
    call(studio, signed, "GET", &format!("/api/workflows/{id}/runs"), None).body["runs"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn failed(studio: &str, signed: &[String], id: &str) -> Vec<Value> {
    call(
        studio,
        signed,
        "GET",
        &format!("/api/workflows/{id}/failed"),
        None,
    )
    .body["failed"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn sign_in(studio: &str) -> Vec<String> {
    let owner: Value = serde_json::from_str(OWNER).unwrap();
    let body = json!({ "email": owner["email"], "password": owner["password"] }).to_string();
    let signed = http(studio, "POST", "/api/sign-in", &[JSON], Some(&body));
    assert_eq!(signed.status, 200, "{}", signed.body);
    vec![
        format!("cookie: {}", signed.cookie()),
        format!("x-openduct-csrf: {}", signed.body["csrf"].as_str().unwrap()),
        JSON.to_owned(),
    ]
}

fn the_one(dir: &Path) -> PathBuf {
    let found: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(found.len(), 1, "{found:?}");
    found[0].clone()
}

#[test]
fn a_running_installation_is_backed_up_while_runs_go_on_wiped_restored_and_runs_again() {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path().join("workspace");
    let (shop, seen) = shop();
    let args = [&PORTS[..], &["--allow-private-network"]].concat();
    let running = start_in(&ws, &dir.path().join("first.log"), &args, &[]);
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let made = call(
        &studio,
        &signed,
        "POST",
        "/api/credentials",
        Some(&json!({ "name": "shop", "kind": "bearer", "fields": { "token": "t-SECRET" } }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let table = call(
        &studio,
        &signed,
        "POST",
        "/api/tables",
        Some(&json!({ "name": "notes", "columns": [{ "name": "note", "type": "text" }] }).to_string()),
    );
    assert_eq!(table.status, 201, "{}", table.body);
    let rows = call(
        &studio,
        &signed,
        "POST",
        "/api/tables/notes/rows",
        Some(r#"{"rows": [{"note": "kept"}]}"#),
    );
    assert!(rows.status < 300, "{}", rows.body);
    let pipeline = call(
        &studio,
        &signed,
        "POST",
        "/api/pipelines",
        Some(
            &json!({ "source": "name: copy\nfrom:\n  topic: orders\nto:\n  topic: orders-copy\n" })
                .to_string(),
        ),
    );
    assert_eq!(pipeline.status, 201, "{}", pipeline.body);
    let definition = json!({ "name": "Orders", "trigger": { "webhook": {} }, "steps": [
        { "name": "check", "if": { "when": "{{ value.fail == true }}", "then": [
            { "name": "refuse", "stop": { "error": "refused" } } ] } },
        { "name": "call", "http": { "credential": "shop", "url": format!("http://{shop}/orders") } },
    ] });
    let made = call(
        &studio,
        &signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": definition }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();
    let hook = made.body["hook"].as_str().unwrap().to_owned();
    let on = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    for fail in [false, true] {
        let sent = http(
            &studio,
            "POST",
            &hook,
            &[JSON],
            Some(&json!({ "fail": fail }).to_string()),
        );
        assert_eq!(sent.status, 202, "{}", sent.body);
    }
    until(60, "two runs, one in CatchErr", || {
        runs(&studio, &signed, &id).len() == 2 && failed(&studio, &signed, &id).len() == 1
    });
    assert!(seen.lock().unwrap().iter().any(|a| a == "Bearer t-SECRET"));

    // Runs go on while the backup is made.
    let going = Arc::new(AtomicBool::new(true));
    let sender = {
        let (going, studio, hook) = (Arc::clone(&going), studio.clone(), hook.clone());
        std::thread::spawn(move || {
            let mut sent = 0;
            while going.load(Ordering::Relaxed) {
                let _ = http(&studio, "POST", &hook, &[JSON], Some(r#"{"fail": false}"#));
                sent += 1;
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            sent
        })
    };
    std::thread::sleep(std::time::Duration::from_millis(500));
    let out = dir.path().join("off-site");
    let (ok, said, err) = openduct(&["backup", "--workspace", s(&ws), "--to", s(&out), "--keep", "3"]);
    going.store(false, Ordering::Relaxed);
    let sent = sender.join().unwrap();
    assert!(ok, "{said}{err}");
    assert!(sent > 0);
    assert!(
        said.contains("while OpenDuct ran") && said.contains("read back and checked"),
        "{said}"
    );
    assert!(
        said.contains("not in the backup") && said.contains("--key-file"),
        "{said}"
    );
    let archive = the_one(&out);
    let at_backup = runs(&studio, &signed, &id).len();
    stop(running);

    // The machine is gone: only the backup and a copy of the key are left.
    let key = dir.path().join("key-kept-apart");
    std::fs::copy(ws.join("keys/credentials.key"), &key).unwrap();
    std::fs::remove_dir_all(&ws).unwrap();
    let (ok, said, err) = openduct(&[
        "restore",
        s(&archive),
        "--workspace",
        s(&ws),
        "--key-file",
        s(&key),
    ]);
    assert!(ok, "{said}{err}");
    assert!(
        said.contains("every file checked") && said.contains("openduct start --workspace"),
        "{said}"
    );

    let running = start_in(&ws, &dir.path().join("second.log"), &args, &[]);
    let studio = running.studio.clone();
    let signed = sign_in(&studio);
    let all = call(&studio, &signed, "GET", "/api/workflows", None);
    let orders = all.body["workflows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["name"] == "Orders")
        .unwrap()
        .clone();
    assert_eq!(orders["id"], id.as_str());
    assert_eq!(orders["active"], true);
    // History and CatchErr: every run caught at the backup's moment, at least (others came after it).
    let back = runs(&studio, &signed, &id).len();
    assert!(back >= 2 && back <= at_backup, "{back} of {at_backup}");
    assert_eq!(failed(&studio, &signed, &id).len(), 1);
    let rows = call(&studio, &signed, "GET", "/api/tables/notes/rows", None);
    assert!(rows.body.to_string().contains("kept"), "{}", rows.body);
    let pipelines = call(&studio, &signed, "GET", "/api/pipelines", None);
    assert!(pipelines.body.to_string().contains("copy"), "{}", pipelines.body);
    // The workflow runs, and its credential opens with the key given.
    let before = seen.lock().unwrap().len();
    let sent = http(&studio, "POST", &hook, &[JSON], Some(r#"{"fail": false}"#));
    assert_eq!(sent.status, 202, "{}", sent.body);
    until(60, "a run after the restore", || {
        runs(&studio, &signed, &id).len() > back
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while seen.lock().unwrap().len() <= before {
        assert!(
            std::time::Instant::now() < deadline,
            "the shop was not called: {}",
            serde_json::to_string(&runs(&studio, &signed, &id)).unwrap()
        );
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    assert_eq!(seen.lock().unwrap().last().unwrap(), "Bearer t-SECRET");
    until(30, "the workflow's file written again", || {
        std::fs::read_dir(ws.join("workflows")).is_ok_and(|mut d| d.next().is_some())
    });
    stop(running);
}

#[test]
fn a_restore_refuses_a_place_in_use_a_damaged_backup_and_the_wrong_key() {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path().join("workspace");
    let running = start_in(&ws, &dir.path().join("first.log"), &PORTS, &[]);
    owner(&running.studio);
    stop(running);
    // Stopped: the command makes it itself.
    let one = dir.path().join("one.tar.gz");
    let (ok, said, err) = openduct(&["backup", "--workspace", s(&ws), "--to", s(&one)]);
    assert!(ok, "{said}{err}");
    assert!(!said.contains("while OpenDuct ran"), "{said}");
    let (ok, said, _) = openduct(&["backup", "--check", s(&one)]);
    assert!(ok && said.contains("every one as it was written"), "{said}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&one).unwrap().permissions().mode() & 0o077,
            0,
            "the archive is its owner's alone"
        );
    }

    // Damaged: refused before anything is written.
    let mut bytes = std::fs::read(&one).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 0xff;
    let bad = dir.path().join("bad.tar.gz");
    std::fs::write(&bad, &bytes).unwrap();
    let key = ws.join("keys/credentials.key");
    let fresh = dir.path().join("fresh");
    let (ok, _, err) = openduct(&[
        "restore",
        s(&bad),
        "--workspace",
        s(&fresh),
        "--key-file",
        s(&key),
    ]);
    assert!(
        !ok && (err.contains("damaged") || err.contains("not what was written")),
        "{err}"
    );
    assert!(!fresh.exists(), "nothing written");
    let (ok, _, _) = openduct(&["backup", "--check", s(&bad)]);
    assert!(!ok);
    std::fs::write(&bad, &bytes[..middle]).unwrap();
    let (ok, _, err) = openduct(&[
        "restore",
        s(&bad),
        "--workspace",
        s(&fresh),
        "--key-file",
        s(&key),
    ]);
    assert!(!ok && err.contains("damaged"), "{err}");

    // The wrong key, and none.
    let wrong = dir.path().join("wrong.key");
    std::fs::write(&wrong, [9u8; 32]).unwrap();
    let (ok, _, err) = openduct(&[
        "restore",
        s(&one),
        "--workspace",
        s(&fresh),
        "--key-file",
        s(&wrong),
    ]);
    assert!(!ok && err.contains("not the key"), "{err}");
    let (ok, _, err) = openduct(&["restore", s(&one), "--workspace", s(&fresh)]);
    assert!(!ok && err.contains("--key-file"), "{err}");
    assert!(!fresh.exists());

    // A place in use: refused, unless asked to move it aside.
    let (ok, _, err) = openduct(&["restore", s(&one), "--workspace", s(&ws), "--key-file", s(&key)]);
    assert!(!ok && err.contains("not empty"), "{err}");
    let kept = dir.path().join("key-copy");
    std::fs::copy(&key, &kept).unwrap();
    let (ok, said, err) = openduct(&[
        "restore",
        s(&one),
        "--workspace",
        s(&ws),
        "--key-file",
        s(&kept),
        "--replace",
    ]);
    assert!(ok, "{said}{err}");
    assert!(said.contains("is kept in"), "{said}");
    let aside: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("workspace.before-restore-"))
        .collect();
    assert_eq!(aside.len(), 1, "{aside:?}");
    let running = start_in(&ws, &dir.path().join("second.log"), &PORTS, &[]);
    sign_in(&running.studio);
    stop(running);
}

/// The names in a folder, sorted.
fn names(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

/// `openduct start --data-dir`, as earlier releases were run: its first line, once it is running; then stopped.
fn start_and_stop_data_dir(data: &Path, log: &Path) -> String {
    let mut child = Command::new(OPENDUCT)
        .arg("start")
        .args(PORTS)
        .arg("--data-dir")
        .arg(data)
        .stdout(Stdio::piped())
        .stderr(std::fs::File::create(log).unwrap())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let first = lines.next().unwrap().unwrap();
    until(60, "running", || {
        lines.next().is_some_and(|l| l.unwrap().contains("Studio:"))
    });
    Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .unwrap();
    std::thread::spawn(move || lines.for_each(drop));
    child.wait().unwrap();
    first
}

#[test]
fn an_earlier_data_directory_stays_as_it_was_and_is_backed_up_where_told() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("openduct-data");
    let first = start_and_stop_data_dir(&data, &dir.path().join("first.log"));
    assert!(
        first.contains(&format!("data directory {}", data.display()))
            && first.contains("no workspace folder"),
        "{first}"
    );
    let before = names(&data);
    assert!(!before.contains(&"workflows".to_owned()), "{before:?}");
    start_and_stop_data_dir(&data, &dir.path().join("second.log"));
    assert_eq!(names(&data), before, "nothing added, nothing moved");
    let (ok, said, _) = openduct(&["status", "--data-dir", s(&data)]);
    assert!(
        ok && said.contains(&format!("data directory {}", data.display())),
        "{said}"
    );
    let (ok, _, err) = openduct(&["backup", "--data-dir", s(&data)]);
    assert!(!ok && err.contains("--to"), "{err}");
    let out = dir.path().join("backups");
    let (ok, said, err) = openduct(&["backup", "--data-dir", s(&data), "--to", s(&out)]);
    assert!(ok, "{said}{err}");
    the_one(&out);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&out).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "a folder made for backups is its owner's alone");
    }
    // Its notes are the only thing a backup adds; the log opens as it did.
    let after: Vec<String> = names(&data).into_iter().filter(|n| n != ".openduct").collect();
    assert_eq!(after, before);
    start_and_stop_data_dir(&data, &dir.path().join("third.log"));
}

#[test]
fn backups_on_a_schedule_keep_the_newest_n() {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path().join("workspace");
    let backups = ws.join("backups");
    std::fs::create_dir_all(&backups).unwrap();
    for day in 1..=3 {
        std::fs::write(
            backups.join(format!("openduct-backup-2026010{day}-000000Z.tar.gz")),
            b"older",
        )
        .unwrap();
    }
    let args = [&PORTS[..], &["--backup-every", "1h", "--backup-keep", "2"]].concat();
    let running = start_in(&ws, &dir.path().join("openduct.log"), &args, &[]);
    until(90, "a scheduled backup", || {
        std::fs::read_to_string(ws.join(".openduct/backup.json"))
            .is_ok_and(|t| t.contains("\"scheduled\":true"))
    });
    let note: Value =
        serde_json::from_str(&std::fs::read_to_string(ws.join(".openduct/backup.json")).unwrap()).unwrap();
    assert_eq!(note["ok"], true, "{note}");
    let left = names(&backups);
    assert_eq!(left.len(), 2, "{left:?}");
    assert_eq!(left[0], "openduct-backup-20260103-000000Z.tar.gz");
    let (ok, said, err) = openduct(&["backup", "--check", s(&backups.join(&left[1]))]);
    assert!(ok, "{said}{err}");
    let (ok, said, _) = openduct(&["status", "--workspace", s(&ws)]);
    assert!(ok && said.contains("Last backup:"), "{said}");
    stop(running);
}
