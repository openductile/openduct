// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! In `openduct start --workspace`: where everything is kept, said first; each workflow, pipeline and lookup file
//! written as a plain file; a hand edit taken in as a new version, or left with its reason; never an edit lost.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};
use studio::{OPENDUCT, call, owner, start_in, stop, until};

fn orders(say: &str) -> Value {
    json!({ "name": "Orders", "trigger": { "webhook": {} }, "steps": [ { "name": "said", "set": { "say": say } } ] })
}

/// The one studio workspace's folder under `part` (`workflows`, `pipelines`, `files`).
fn folder_of(workspace: &Path, part: &str) -> PathBuf {
    let mut found: Vec<PathBuf> = std::fs::read_dir(workspace.join(part))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    assert_eq!(found.len(), 1, "{found:?}");
    found.remove(0)
}

fn versions(studio: &str, signed: &[String], id: &str) -> Vec<Value> {
    let v = call(
        studio,
        signed,
        "GET",
        &format!("/api/workflows/{id}/versions"),
        None,
    );
    v.body["versions"].as_array().cloned().unwrap_or_default()
}

fn named(studio: &str, signed: &[String], name: &str) -> Option<Value> {
    let all = call(studio, signed, "GET", "/api/workflows", None);
    all.body["workflows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["name"] == name)
        .cloned()
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

fn status(workspace: &Path) -> (Value, String) {
    let json = Command::new(OPENDUCT)
        .args(["status", "--json", "--workspace"])
        .arg(workspace)
        .output()
        .unwrap();
    assert!(json.status.success(), "{}", String::from_utf8_lossy(&json.stderr));
    let words = Command::new(OPENDUCT)
        .args(["status", "--workspace"])
        .arg(workspace)
        .output()
        .unwrap();
    (
        serde_json::from_slice(&json.stdout).unwrap(),
        String::from_utf8_lossy(&words.stdout).into_owned(),
    )
}

#[test]
fn workflows_pipelines_and_files_are_plain_files_and_a_hand_edit_is_taken_in_or_kept() {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path().join("workspace");
    let mut first = Command::new(OPENDUCT)
        .args([
            "start",
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
            "--workspace",
        ])
        .arg(&ws)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    // The first line says where everything is kept.
    let mut lines = std::io::BufRead::lines(std::io::BufReader::new(first.stdout.take().unwrap()));
    let line = lines.next().unwrap().unwrap();
    assert!(
        line.starts_with("OpenDuct ") && line.contains(&format!("workspace {} (as given)", ws.display())),
        "{line}"
    );
    until(60, "running", || {
        lines.next().is_some_and(|l| l.unwrap().contains("Studio:"))
    });
    let _ = Command::new("kill")
        .args(["-TERM", &first.id().to_string()])
        .status();
    drop(lines);
    first.wait().unwrap();
    for part in [
        "workflows",
        "pipelines",
        "files",
        "data",
        "keys",
        "logs",
        "backups",
        "README.txt",
    ] {
        assert!(ws.join(part).exists(), "{part}");
    }

    let running = start_in(
        &ws,
        &dir.path().join("openduct.log"),
        &["--listen", "127.0.0.1:0", "--studio-listen", "127.0.0.1:0"],
        &[],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let made = call(
        &studio,
        &signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": orders("hello") }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();

    // Written as `openduct workflow pull` writes it.
    until(30, "the workflow's file", || {
        ws.join("workflows")
            .read_dir()
            .is_ok_and(|mut d| d.next().is_some())
    });
    let flows = folder_of(&ws, "workflows");
    let file = flows.join("orders.yaml");
    until(30, "orders.yaml", || read(&file).contains("hello"));
    assert!(read(&file).contains("name: Orders"), "{}", read(&file));

    // A hand edit: a new version, its history saying it came from the file, and the file written in OpenDuct's form.
    std::fs::write(&file, read(&file).replace("hello", "edited_by_hand")).unwrap();
    until(30, "the hand edit taken in", || {
        versions(&studio, &signed, &id).len() == 2
    });
    let defn = call(&studio, &signed, "GET", &format!("/api/workflows/{id}"), None);
    assert!(defn.body.to_string().contains("edited_by_hand"), "{}", defn.body);
    assert!(
        versions(&studio, &signed, &id)
            .iter()
            .any(|v| v.to_string().contains("workspace folder")),
        "{:?}",
        versions(&studio, &signed, &id)
    );

    // One that cannot be taken in is left as it is, and said, until it is put right.
    std::fs::write(&file, "name: Orders\nsteps: [ this is not\n").unwrap();
    until(30, "the problem noted", || {
        read(&ws.join(".openduct/copies.json")).contains("problem")
    });
    assert_eq!(read(&file), "name: Orders\nsteps: [ this is not\n");
    let (shown, words) = status(&ws);
    assert_eq!(shown["workspace"], ws.display().to_string());
    assert_eq!(
        shown["not_taken"][0]["file"],
        "workflows/".to_owned() + flows.file_name().unwrap().to_str().unwrap() + "/orders.yaml"
    );
    assert!(words.contains("Changes not taken in"), "{words}");
    assert_eq!(versions(&studio, &signed, &id).len(), 2, "nothing kept from it");

    // Changed in the studio meanwhile: the person's text moved aside, never lost, and the studio's written.
    let saved = call(
        &studio,
        &signed,
        "PUT",
        &format!("/api/workflows/{id}"),
        Some(&json!({ "definition": orders("from_the_studio") }).to_string()),
    );
    assert_eq!(saved.status, 200, "{}", saved.body);
    until(30, "the studio's change written", || {
        read(&file).contains("from_the_studio")
    });
    let aside: Vec<PathBuf> = std::fs::read_dir(&flows)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.to_string_lossy().contains("orders.yaml.mine-"))
        .collect();
    assert_eq!(aside.len(), 1, "{aside:?}");
    assert_eq!(read(&aside[0]), "name: Orders\nsteps: [ this is not\n");

    // A removed file removes nothing: it is written again.
    std::fs::remove_file(&file).unwrap();
    until(30, "the file written again", || {
        read(&file).contains("from_the_studio")
    });
    assert!(named(&studio, &signed, "Orders").is_some());

    // A new file is a new workflow, off, kept under its own name.
    std::fs::write(
        flows.join("my draft.yaml"),
        "name: Fresh\ntrigger: manual\nsteps:\n  - set: { a: \"1\" }\n",
    )
    .unwrap();
    until(30, "Fresh made", || named(&studio, &signed, "Fresh").is_some());
    assert_eq!(named(&studio, &signed, "Fresh").unwrap()["active"], false);
    until(30, "fresh.yaml", || {
        flows.join("fresh.yaml").is_file() && !flows.join("my draft.yaml").exists()
    });

    // Deleted in the studio: its file goes.
    let gone = call(
        &studio,
        &signed,
        "DELETE",
        &format!(
            "/api/workflows/{}",
            named(&studio, &signed, "Fresh").unwrap()["id"].as_str().unwrap()
        ),
        None,
    );
    assert!(gone.status < 300, "{}", gone.body);
    until(30, "fresh.yaml removed", || !flows.join("fresh.yaml").exists());

    // Lookup files both ways.
    let up = call(
        &studio,
        &signed,
        "POST",
        "/api/files",
        Some(&json!({ "path": "/rates.csv", "content": "code,rate\nA,1\n" }).to_string()),
    );
    assert_eq!(up.status, 201, "{}", up.body);
    until(30, "the lookup file", || {
        ws.join("files").read_dir().is_ok_and(|mut d| d.next().is_some())
    });
    let rates = folder_of(&ws, "files").join("rates.csv");
    until(30, "rates.csv", || read(&rates) == "code,rate\nA,1\n");
    std::fs::write(&rates, "code,rate\nA,1\nB,2\n").unwrap();
    until(30, "the edited lookup file taken in", || {
        call(&studio, &signed, "GET", "/api/files", None)
            .body
            .to_string()
            .contains(&format!("\"size\":{}", "code,rate\nA,1\nB,2\n".len()))
    });

    // And a pipeline.
    let pipeline = "name: copy\nfrom:\n  topic: orders\nto:\n  topic: orders-copy\n";
    let made = call(
        &studio,
        &signed,
        "POST",
        "/api/pipelines",
        Some(&json!({ "source": pipeline }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    until(30, "the pipeline's file", || {
        ws.join("pipelines")
            .read_dir()
            .is_ok_and(|mut d| d.next().is_some())
    });
    let copy = folder_of(&ws, "pipelines").join("copy.yaml");
    until(30, "copy.yaml", || read(&copy) == pipeline);
    let (shown, _) = status(&ws);
    let names: Vec<&str> = shown["folders"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "workflows",
            "pipelines",
            "files",
            "data",
            "keys",
            "logs",
            "backups"
        ]
    );
    assert_eq!(shown["running"], true);
    // The studio shows the same to the installation's admin.
    let folder = call(&studio, &signed, "GET", "/api/installation/folder", None);
    assert_eq!(folder.status, 200, "{}", folder.body);
    assert_eq!(folder.body["workspace"], ws.display().to_string());
    assert_eq!(folder.body["parts"][0]["name"], "workflows");
    assert!(
        folder.body["parts"][0]["files"].as_u64().unwrap() >= 1,
        "{}",
        folder.body
    );
    stop(running);
}
