// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Code steps on this machine's Python in `openduct start`, end to end against a package index of the test's own:
//! the editor told which Python there is, a workflow's packages installed when it is saved, their state and lock
//! shown, a run using them, a test run giving the step's sample, and `openduct packages list` showing what is kept.
//! Where this system cannot keep a step away from OpenDuct's files, such steps run only with the admin's
//! --allow-unconfined-code-steps, which the start, the log and the editor warn of - and never in an installation
//! started with its own token (--installation-token-file).

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

#[path = "../../openduct-script/tests/fake_index/mod.rs"]
mod fake_index;

use std::process::Command;

use fake_index::{Index, wheel};
use serde_json::{Value, json};
use studio::{call, owner, start_with, until};

#[test]
fn a_python_steps_packages_are_installed_when_it_is_saved_and_its_runs_use_them() {
    let serving = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let index = serving.block_on(Index::start());
    index.python(
        "shout",
        &[wheel(
            "shout",
            "2.0",
            "def shout(text):\n    return text.upper() + \"!\"\n",
            &[],
        )],
    );
    index.python(
        "greet",
        &[wheel(
            "greet",
            "1.0",
            "from shout import shout\ndef greet(name):\n    return shout(\"hello \" + name)\n",
            &["shout==2.0"],
        )],
    );
    let simple = index.simple();
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
        data.path(),
        &[
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
            "--python-index",
            &simple,
            "--allow-unconfined-code-steps",
        ],
        &[],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let found = call(&studio, &signed, "GET", "/api/runtimes", None);
    assert_eq!(found.status, 200, "{}", found.body);
    if found.body["python"]["state"] != "ready" {
        // CI's full run has Python, with venv: there the test must run, not pass over it.
        assert!(
            std::env::var("OPENDUCT_TEST_INTERPRETERS").as_deref() != Ok("required"),
            "OPENDUCT_TEST_INTERPRETERS=required, and {}",
            found.body["python"]
        );
        eprintln!("skipped: {}", found.body["python"]["message"]);
        studio::stop(running);
        return;
    }
    // Run unconfined (this system cannot confine steps): said in the editor and in the log; confined: nothing said.
    let log = || std::fs::read_to_string(data.path().join("openduct.log")).unwrap_or_default();
    if found.body["python"]["confined"] == false {
        assert!(
            found.body["python"]["warning"]
                .as_str()
                .unwrap()
                .contains("a step can read OpenDuct's own data, keys and tokens"),
            "{}",
            found.body
        );
        assert!(
            log().contains("run unconfined (--allow-unconfined-code-steps)"),
            "{}",
            log()
        );
    } else {
        assert_eq!(found.body["python"]["confined"], true, "{}", found.body);
        assert!(found.body["python"].get("warning").is_none(), "{}", found.body);
        assert!(!log().contains("run unconfined"), "{}", log());
    }
    assert!(
        found.body["python"]["version"].as_str().unwrap().starts_with('3'),
        "{}",
        found.body
    );
    assert_eq!(found.body["python"]["index"], simple.as_str());

    let definition = json!({ "name": "Greet", "steps": [{ "name": "hi", "python": {
        "runtime": "python",
        "packages": ["greet==1.0"],
        "sample": { "said": "a sample" },
        "code": "import greet\nprint('greeting', value['who'])\nresult = {'said': greet.greet(value['who'])}",
    } }] });
    let made = call(
        &studio,
        &signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": definition }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();

    // Saved: its packages are being installed, or are already. The editor asks where they stand.
    let state = || {
        call(
            &studio,
            &signed,
            "POST",
            "/api/packages",
            Some(r#"{"runtime": "python", "packages": ["greet==1.0"]}"#),
        )
        .body
    };
    until(120, "the packages installed", || state()["state"] != "installing");
    let installed = state();
    assert_eq!(installed["state"], "ready", "{installed}");
    let locked: Vec<String> = installed["locked"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| {
            format!(
                "{} {}",
                l["name"].as_str().unwrap(),
                l["version"].as_str().unwrap()
            )
        })
        .collect();
    assert_eq!(locked, ["greet 1.0", "shout 2.0"]);
    // A package without an exact version is refused, saying how to write one.
    let loose = call(
        &studio,
        &signed,
        "POST",
        "/api/packages",
        Some(r#"{"runtime": "python", "packages": ["greet"]}"#),
    );
    assert_eq!(loose.status, 422, "{}", loose.body);
    assert!(
        loose.body["error"]
            .as_str()
            .unwrap()
            .contains("give one exact version"),
        "{}",
        loose.body
    );

    // A test run does not run it: it gives the sample.
    let tried = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/test"),
        Some(&json!({ "definition": definition, "input": { "who": "ana" } }).to_string()),
    );
    assert_eq!(
        tried.body["run"]["steps"][0]["result"],
        json!({ "said": "a sample" }),
        "{}",
        tried.body
    );

    // A real run uses the packages.
    let on = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    let queued = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/run"),
        Some(r#"{"input": {"who": "ana"}}"#),
    );
    assert_eq!(queued.status, 202, "{}", queued.body);
    let runs = || -> Vec<Value> {
        call(
            &studio,
            &signed,
            "GET",
            &format!("/api/workflows/{id}/runs"),
            None,
        )
        .body["runs"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    };
    until(60, "the run", || !runs().is_empty());
    let run = runs()[0].clone();
    assert_eq!(run["status"], "done", "{run}");
    assert_eq!(
        run["steps"][0]["result"],
        json!({ "said": "HELLO ANA!" }),
        "{run}"
    );
    studio::stop(running);

    // What is kept in the data folder, from the command line.
    let listed = Command::new(env!("CARGO_BIN_EXE_openduct"))
        .args(["packages", "list", "--allow-unconfined-code-steps", "--data-dir"])
        .arg(data.path())
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&listed.stdout);
    assert!(
        listed.status.success(),
        "{said} {}",
        String::from_utf8_lossy(&listed.stderr)
    );
    assert!(said.contains("locked: greet 1.0, shout 2.0"), "{said}");
    let id = said.split_whitespace().next().unwrap().to_owned();

    // Forgotten, then installed again from the workflow's file, as an admin would ahead of its first save.
    let packages = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_openduct"))
            .arg("packages")
            .args(args)
            .arg("--data-dir")
            .arg(data.path())
            .args(["--python-index", &simple, "--allow-unconfined-code-steps"])
            .output()
            .unwrap();
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        (out.status.success(), text)
    };
    let (ok, text) = packages(&["forget", &id]);
    assert!(ok && text.contains(&format!("forgotten: {id}")), "{text}");
    let (_, text) = packages(&["list"]);
    assert!(text.contains("no packages are installed"), "{text}");
    let file = data.path().join("greet.json");
    std::fs::write(&file, definition.to_string()).unwrap();
    let file = file.to_string_lossy().into_owned();
    let (ok, text) = packages(&["install", &file]);
    assert!(ok && text.contains("installed: greet 1.0, shout 2.0"), "{text}");
    let (ok, text) = packages(&["install", &file]);
    assert!(ok && text.contains("installed already (2 packages)"), "{text}");
    drop(serving);
}

#[test]
fn steps_that_cannot_be_confined_need_the_admins_word_and_never_run_in_a_managed_installation() {
    // Without the admin's word: where this system cannot confine a step, the editor says how to allow it.
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
        data.path(),
        &["--listen", "127.0.0.1:0", "--studio-listen", "127.0.0.1:0"],
        &[],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let python = call(&studio, &signed, "GET", "/api/runtimes", None).body["python"].clone();
    match python["state"].as_str() {
        Some("ready") => {
            assert_eq!(python["confined"], true, "{python}");
            eprintln!("this machine confines steps (Landlock): they run without the admin's word");
        }
        _ => {
            let said = python["message"].as_str().unwrap_or_default();
            if said.contains("no Python") || said.contains("is not there") {
                eprintln!("skipped the refusal: {said}");
            } else {
                assert!(
                    said.contains("cannot keep the step away from OpenDuct's files")
                        && said.contains("--allow-unconfined-code-steps"),
                    "{python}"
                );
            }
        }
    }
    studio::stop(running);

    // Started with the installation's token: refused, as a flag or as its variable, before
    // anything starts - and so is `openduct packages`.
    let token = data.path().join("installation.token");
    std::fs::write(&token, "a-token-of-the-installation-long-enough-to-be-one").unwrap();
    let token = token.to_string_lossy().into_owned();
    let token_flag = format!("--installation-token-file={token}");
    // `by_flag`: the token given as openduct start's own --installation-token-file, not as its variable.
    for (args, env, by_flag) in [
        (
            vec!["start", "--memory", "--allow-unconfined-code-steps"],
            vec![],
            false,
        ),
        (
            vec!["start", "--memory"],
            vec![("OPENDUCT_ALLOW_UNCONFINED_CODE_STEPS", "true")],
            false,
        ),
        (
            vec!["packages", "list", "--allow-unconfined-code-steps"],
            vec![],
            false,
        ),
        (
            vec![
                "start",
                "--memory",
                "--allow-unconfined-code-steps",
                "--installation-token-file",
                token.as_str(),
            ],
            vec![],
            true,
        ),
        (
            vec!["start", "--memory", token_flag.as_str()],
            vec![("OPENDUCT_ALLOW_UNCONFINED_CODE_STEPS", "true")],
            true,
        ),
    ] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_openduct"));
        command.args(&args).envs(env.iter().copied());
        if by_flag {
            command.env_remove("OPENDUCT_INSTALLATION_TOKEN_FILE");
        } else {
            command.env("OPENDUCT_INSTALLATION_TOKEN_FILE", &token);
        }
        let refused = command.output().unwrap();
        let said = String::from_utf8_lossy(&refused.stderr);
        assert!(!refused.status.success(), "{args:?}: {said}");
        assert!(
            said.contains(
                "--allow-unconfined-code-steps is refused when OpenDuct is started with --installation-token-file"
            ),
            "{args:?}: {said}"
        );
    }
}
