// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Proving a backup restores, end to end on this machine: a drill of an installation with a schedule, a webhook
//! workflow and a credential passes and keeps its report, on its schedule too; a wrong key, a damaged backup and a
//! backup of a later release fail it, saying why. A restore's test copy started plainly stays paused - its schedule
//! does not fire, its webhook runs nothing, a step's request to a system outside never arrives - until `openduct
//! go-live` takes its marker off.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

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

/// A system outside: it answers every request 200, and counts them.
fn shop() -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let seen = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&seen);
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            counted.fetch_add(1, Ordering::SeqCst);
            let mut buf = [0u8; 8192];
            let _ = stream.read(&mut buf);
            let _ = stream.write_all(
                b"HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}",
            );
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

/// A workflow made and turned on: its id and its webhook's address.
fn make(studio: &str, signed: &[String], definition: &Value) -> (String, String) {
    let made = call(
        studio,
        signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": definition }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();
    let on = call(
        studio,
        signed,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    (id, made.body["hook"].as_str().unwrap_or_default().to_owned())
}

/// What a test installation holds: a credential, a webhook workflow that calls the shop with it, a schedule.
struct Made {
    orders: String,
    hook: String,
    tick: String,
}

fn fill(studio: &str, shop: &str, seen: &AtomicUsize) -> Made {
    let signed = owner(studio);
    let made = call(
        studio,
        &signed,
        "POST",
        "/api/credentials",
        Some(&json!({ "name": "shop", "kind": "bearer", "fields": { "token": "t-INVENTED" } }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let table = call(
        studio,
        &signed,
        "POST",
        "/api/tables",
        Some(&json!({ "name": "notes", "columns": [{ "name": "note", "type": "text" }] }).to_string()),
    );
    assert_eq!(table.status, 201, "{}", table.body);
    let rows = call(
        studio,
        &signed,
        "POST",
        "/api/tables/notes/rows",
        Some(r#"{"rows": [{"note": "kept"}, {"note": "also kept"}]}"#),
    );
    assert!(rows.status < 300, "{}", rows.body);
    let (orders, hook) = make(
        studio,
        &signed,
        &json!({ "name": "Orders", "trigger": { "webhook": {} }, "steps": [
            { "name": "call", "http": { "credential": "shop", "method": "POST", "url": format!("http://{shop}/orders") } },
        ] }),
    );
    let (tick, _) = make(
        studio,
        &signed,
        &json!({ "name": "Tick", "trigger": { "schedule": { "every": "1s" } }, "steps": [ { "set": { "at": "value.scheduled_at" } } ] }),
    );
    let sent = http(studio, "POST", &hook, &[JSON], Some(r#"{"order": 1}"#));
    assert_eq!(sent.status, 202, "{}", sent.body);
    until(60, "the shop called once, and the schedule run", || {
        seen.load(Ordering::SeqCst) == 1 && runs(studio, &signed, &tick).len() >= 2
    });
    Made { orders, hook, tick }
}

/// The names in a folder that start with `start`, sorted.
fn named(dir: &Path, start: &str) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .map(|d| {
            d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .filter(|n| n.starts_with(start))
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

fn sha256(path: &Path) -> String {
    let bytes = std::fs::read(path).unwrap();
    ring::digest::digest(&ring::digest::SHA256, &bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The backup `from`, its BACKUP.json changed by `change`, written to `to`: a backup as another release would make it
/// (BACKUP.json lists every other file, never itself, and is the archive's last).
fn rewritten(from: &Path, to: &Path, change: impl Fn(&mut Value)) {
    let mut tar = Vec::new();
    flate2::read::GzDecoder::new(std::fs::File::open(from).unwrap())
        .read_to_end(&mut tar)
        .unwrap();
    let mut at = 0;
    let mut manifest_at = None;
    while at + 512 <= tar.len() && tar[at..at + 512].iter().any(|b| *b != 0) {
        let header = &tar[at..at + 512];
        let name = String::from_utf8_lossy(&header[..100])
            .trim_end_matches('\0')
            .to_owned();
        let size = u64::from_str_radix(
            String::from_utf8_lossy(&header[124..136]).trim_matches(|c: char| c == '\0' || c == ' '),
            8,
        )
        .unwrap() as usize;
        if name == "BACKUP.json" {
            manifest_at = Some((at, size));
        }
        at += 512 + size.div_ceil(512) * 512;
    }
    let (at, size) = manifest_at.unwrap();
    let mut manifest: Value = serde_json::from_slice(&tar[at + 512..at + 512 + size]).unwrap();
    change(&mut manifest);
    let body = serde_json::to_vec_pretty(&manifest).unwrap();
    let mut header = tar[at..at + 512].to_vec();
    header[124..136].copy_from_slice(format!("{:011o}\0", body.len()).as_bytes());
    header[148..156].copy_from_slice(b"        ");
    let sum: u32 = header.iter().map(|b| u32::from(*b)).sum();
    header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    let mut out = tar[..at].to_vec();
    out.extend_from_slice(&header);
    out.extend_from_slice(&body);
    out.resize(out.len().div_ceil(512) * 512 + 1024, 0);
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gz.write_all(&out).unwrap();
    std::fs::write(to, gz.finish().unwrap()).unwrap();
}

#[test]
fn a_drill_proves_a_backup_restores_and_fails_on_a_wrong_key_damage_or_a_later_release() {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path().join("workspace");
    let (shop, seen) = shop();
    let args = [
        &PORTS[..],
        &[
            "--allow-private-network",
            "--backup-every",
            "1h",
            "--drill-every",
            "1d",
        ],
    ]
    .concat();
    let running = start_in(&ws, &dir.path().join("first.log"), &args, &[]);
    let studio = running.studio.clone();
    let made = fill(&studio, &shop, &seen);

    // On its schedule: the newest scheduled backup drilled, and how it went said by status and the studio.
    until(240, "a scheduled drill", || {
        std::fs::read_to_string(ws.join(".openduct/drill.json"))
            .is_ok_and(|t| t.contains("\"scheduled\":true"))
    });
    let note: Value =
        serde_json::from_str(&std::fs::read_to_string(ws.join(".openduct/drill.json")).unwrap()).unwrap();
    assert_eq!(note["ok"], true, "{note}");
    let backups = ws.join("backups");
    assert_eq!(
        named(&backups, "openduct-drill-").len(),
        2,
        "its report, as JSON and text"
    );
    let (ok, said, _) = openduct(&["status", "--workspace", s(&ws)]);
    assert!(ok && said.contains("Last restore drill: passed"), "{said}");
    let signed = sign_in(&studio);
    let folder = call(&studio, &signed, "GET", "/api/installation/folder", None);
    assert_eq!(folder.body["backups"]["drill"]["ok"], true, "{}", folder.body);

    // By hand, while the installation runs on beside it.
    let out = dir.path().join("off-site");
    let (ok, said, err) = openduct(&["backup", "--workspace", s(&ws), "--to", s(&out)]);
    assert!(ok, "{said}{err}");
    let archive = out.join(&named(&out, "openduct-backup-")[0]);
    let key = dir.path().join("key-kept-apart");
    std::fs::copy(ws.join("keys/credentials.key"), &key).unwrap();
    let scratch = dir.path().join("scratch");
    std::fs::create_dir(&scratch).unwrap();
    let (ok, said, err) = openduct(&[
        "backup",
        "--drill",
        s(&archive),
        "--key-file",
        s(&key),
        "--scratch",
        s(&scratch),
    ]);
    assert!(ok, "{said}{err}");
    assert!(said.starts_with("OpenDuct restore drill: PASSED"), "{said}");
    assert!(
        !said.contains("t-INVENTED") && !err.contains("t-INVENTED"),
        "a value is never said"
    );
    assert!(named(&scratch, "").is_empty(), "the scratch copy is taken away");
    let reports = named(&out, "openduct-drill-");
    assert_eq!(reports.len(), 2, "{reports:?}");
    let text = std::fs::read_to_string(out.join(&reports[1])).unwrap();
    assert!(!text.contains("t-INVENTED"));
    let report: Value =
        serde_json::from_str(&std::fs::read_to_string(out.join(&reports[0])).unwrap()).unwrap();
    assert_eq!(report["ok"], true, "{report}");
    assert_eq!(report["backup"]["sha256"], sha256(&archive), "{report}");
    assert_eq!(report["backup"]["openduct"], env!("CARGO_PKG_VERSION"));
    let fingerprint = report["key_fingerprint"].as_str().unwrap();
    assert_eq!(fingerprint.len(), 16);
    let result = |name: &str| {
        report["checks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == name)
            .unwrap_or_else(|| panic!("no check {name}: {report}"))["result"]
            .clone()
    };
    for name in [
        "archive",
        "release",
        "key",
        "restore",
        "start",
        "counts",
        "credentials",
        "newest version",
        "newest run",
        "definitions",
    ] {
        assert_eq!(result(name), "passed", "{name}: {report}");
    }
    assert_eq!(result("test run"), "skipped");
    let (noted, back) = (&report["counts"]["backup"], &report["counts"]["restored"]);
    assert_eq!(noted["workflows"], 2, "{report}");
    assert_eq!(noted["credentials"], 1, "{report}");
    assert_eq!(noted["schedules"], 1, "{report}");
    assert_eq!(
        (noted["tables"].clone(), noted["rows"].clone()),
        (json!(1), json!(2)),
        "{report}"
    );
    assert!(noted["runs"].as_u64().unwrap() >= 3, "{report}");
    assert_eq!(noted, back);
    assert!(report["seconds"]["restore"].as_f64().unwrap() > 0.0);
    assert!(report["seconds"]["start"].as_f64().unwrap() > 0.0);
    // The installation ran on as it was: the drill's copy reached nothing of it.
    let sent = http(&studio, "POST", &made.hook, &[JSON], Some(r#"{"order": 2}"#));
    assert_eq!(sent.status, 202, "{}", sent.body);
    until(60, "the shop called again", || seen.load(Ordering::SeqCst) == 2);
    stop(running);

    // The wrong key: refused, saying so, and kept as a failed drill.
    let wrong = dir.path().join("wrong.key");
    std::fs::write(&wrong, [9u8; 32]).unwrap();
    let (ok, said, err) = openduct(&["backup", "--drill", s(&archive), "--key-file", s(&wrong)]);
    assert!(!ok, "{said}");
    assert!(
        err.contains("not the key this backup's credentials are sealed with"),
        "{err}"
    );
    assert!(said.contains("FAILED"), "{said}");
    assert_eq!(named(&out, "openduct-drill-").len(), 4);
    // No key at all.
    let (ok, _, err) = openduct(&["backup", "--drill", s(&archive)]);
    assert!(!ok && err.contains("--key-file"), "{err}");

    // Damaged: refused before anything is put back.
    let damaged = dir.path().join("damaged");
    std::fs::create_dir(&damaged).unwrap();
    let mut bytes = std::fs::read(&archive).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 0xff;
    let bad = damaged.join("openduct-backup-20261213-000000Z.tar.gz");
    std::fs::write(&bad, &bytes).unwrap();
    let (ok, said, err) = openduct(&["backup", "--drill", s(&bad), "--key-file", s(&key)]);
    assert!(!ok, "{said}");
    assert!(said.contains("FAILED   archive"), "{said}");
    assert!(err.contains("archive"), "{err}");
    let failed = named(&damaged, "openduct-drill-");
    assert_eq!(failed.len(), 2, "kept beside the damaged backup: {failed:?}");

    // Made by a later release: refused by restore and the drill alike, before anything is written.
    let later = dir.path().join("later.tar.gz");
    rewritten(&archive, &later, |m| m["openduct"] = json!("99.0.0"));
    let (ok, said, err) = openduct(&["backup", "--check", s(&later)]);
    assert!(ok, "the archive itself is whole: {said}{err}");
    let fresh = dir.path().join("fresh");
    let (ok, _, err) = openduct(&[
        "restore",
        s(&later),
        "--workspace",
        s(&fresh),
        "--key-file",
        s(&key),
    ]);
    assert!(!ok, "{err}");
    assert!(
        err.contains("made by OpenDuct 99.0.0, a later release than this one")
            && err.contains("restore it with OpenDuct 99.0.0 or later"),
        "{err}"
    );
    assert!(!fresh.exists(), "nothing written");
    let (ok, said, _) = openduct(&["backup", "--drill", s(&later), "--key-file", s(&key)]);
    assert!(!ok && said.contains("FAILED   release"), "{said}");

    // The newest few reports kept, each kind apart, and nothing else there touched.
    let (ok, said, err) = openduct(&[
        "backup",
        "--drill",
        s(&archive),
        "--key-file",
        s(&key),
        "--keep-reports",
        "1",
    ]);
    assert!(ok, "{said}{err}");
    let left = named(&out, "openduct-drill-");
    assert_eq!(left.len(), 2, "{left:?}");
    assert!(left[0].ends_with(".json") && left[1].ends_with(".txt"));
    assert!(archive.is_file());
}

#[test]
fn a_test_copy_stays_paused_until_it_goes_live() {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path().join("workspace");
    let (shop, seen) = shop();
    let args = [&PORTS[..], &["--allow-private-network"]].concat();
    let running = start_in(&ws, &dir.path().join("first.log"), &args, &[]);
    let made = fill(&running.studio, &shop, &seen);
    let out = dir.path().join("backups");
    let (ok, said, err) = openduct(&["backup", "--workspace", s(&ws), "--to", s(&out)]);
    assert!(ok, "{said}{err}");
    stop(running);
    let archive: PathBuf = out.join(&named(&out, "openduct-backup-")[0]);
    let key = dir.path().join("key-kept-apart");
    std::fs::copy(ws.join("keys/credentials.key"), &key).unwrap();

    // Put back as a test copy: said so, and how to make it live.
    let copy = dir.path().join("copy");
    let (ok, said, err) = openduct(&[
        "restore",
        s(&archive),
        "--test-copy",
        "--workspace",
        s(&copy),
        "--key-file",
        s(&key),
    ]);
    assert!(ok, "{said}{err}");
    assert!(said.contains("TEST COPY"), "{said}");
    assert!(
        said.contains(&format!("openduct go-live --workspace {}", copy.display())),
        "{said}"
    );
    let (_, _, err) = openduct(&[
        "restore",
        s(&archive),
        "--test-copy",
        "--replace",
        "--workspace",
        s(&copy),
    ]);
    assert!(
        err.contains("--replace"),
        "a test copy never replaces anything: {err}"
    );
    let (ok, said, _) = openduct(&["status", "--workspace", s(&copy)]);
    assert!(ok && said.contains("TEST COPY of the backup"), "{said}");

    // Started plainly - nothing said of a test copy on its command line - it is paused.
    let running = start_in(&copy, &dir.path().join("copy.log"), &args, &[]);
    let studio = running.studio.clone();
    let signed = sign_in(&studio);
    let hold = call(&studio, &signed, "GET", "/api/installation/hold", None);
    assert_eq!(hold.status, 200, "{}", hold.body);
    assert_eq!(hold.body["held"], true, "{}", hold.body);
    assert!(
        hold.body["words"].as_str().unwrap().contains("restore test copy"),
        "every page says so: {}",
        hold.body
    );
    assert_eq!(
        hold.body["test_copy"]["backup"],
        archive.file_name().unwrap().to_str().unwrap()
    );
    let folder = call(&studio, &signed, "GET", "/api/installation/folder", None);
    assert!(
        folder.body["test_copy"]["go_live"]
            .as_str()
            .unwrap()
            .contains("openduct go-live"),
        "{}",
        folder.body
    );
    let ticks = runs(&studio, &signed, &made.tick).len();
    let orders = runs(&studio, &signed, &made.orders).len();
    // Its webhook is turned away, and nothing is kept to run later.
    let sent = http(&studio, "POST", &made.hook, &[JSON], Some(r#"{"order": 3}"#));
    assert_eq!(sent.status, 503, "{}", sent.body);
    assert!(
        sent.body.to_string().contains("restore test copy"),
        "{}",
        sent.body
    );
    // The Run button, too.
    let queued = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{}/run", made.orders),
        Some("{}"),
    );
    assert!(queued.status >= 400, "{}", queued.body);
    // A run made in the editor runs, but its request to the shop is refused before it leaves.
    let here = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{}/run", made.orders),
        Some(r#"{"here": true, "input": {"order": 4}}"#),
    );
    assert_eq!(here.status, 200, "{}", here.body);
    assert!(
        here.body["run"].to_string().contains("restore test copy"),
        "{}",
        here.body
    );
    // Its schedule does not fire.
    std::thread::sleep(Duration::from_secs(5));
    assert_eq!(
        runs(&studio, &signed, &made.tick).len(),
        ticks,
        "the schedule fired"
    );
    assert_eq!(
        runs(&studio, &signed, &made.orders).len(),
        orders,
        "the webhook ran it"
    );
    assert_eq!(
        seen.load(Ordering::SeqCst),
        1,
        "nothing reached the shop from the copy"
    );
    // Not live while it runs.
    let (ok, _, err) = openduct(&["go-live", "--workspace", s(&copy)]);
    assert!(!ok && err.contains("stop it first"), "{err}");
    stop(running);

    // The marker taken off: live from its next start.
    let (ok, said, err) = openduct(&["go-live", "--workspace", s(&copy)]);
    assert!(ok, "{said}{err}");
    assert!(said.contains("no longer a test copy"), "{said}");
    let (ok, _, err) = openduct(&["go-live", "--workspace", s(&copy)]);
    assert!(!ok && err.contains("live already"), "{err}");
    let running = start_in(&copy, &dir.path().join("live.log"), &args, &[]);
    let studio = running.studio.clone();
    let signed = sign_in(&studio);
    let hold = call(&studio, &signed, "GET", "/api/installation/hold", None);
    assert_eq!(hold.body["held"], false, "{}", hold.body);
    until(60, "the schedule fires", || {
        runs(&studio, &signed, &made.tick).len() > ticks
    });
    let sent = http(&studio, "POST", &made.hook, &[JSON], Some(r#"{"order": 5}"#));
    assert_eq!(sent.status, 202, "{}", sent.body);
    until(60, "the shop called from the live copy", || {
        seen.load(Ordering::SeqCst) == 2
    });
    stop(running);
}
