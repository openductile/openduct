// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The `ssh` step against a real SSH server: this machine's own OpenSSH `sshd`, started for the test as the user
//! running it, on a port of its own, with keys made for it by `ssh-keygen` - the host key required, a key seen the
//! first time kept only where the admin allows it, a changed key refused, arguments that try to become a command
//! line, a script with arguments, input, exit codes, both outputs, and the limits. Where `sshd` or `ssh-keygen` is
//! not installed, the test says so and passes by.

#![cfg(unix)]
// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use openduct_expr::Value;
use openduct_flow::shell::Commands;
use openduct_flow::{Credential, Effects, Event, Live, Outcome, RunRecord, Secrets, Workflow, run};
use serde_json::{Value as Json, json};

#[derive(Debug, Default)]
struct Kept(Mutex<BTreeMap<String, Credential>>);

impl Secrets for Kept {
    fn get(&self, name: &str) -> Option<Credential> {
        self.0.lock().unwrap().get(name).cloned()
    }

    fn keep<'a>(
        &'a self,
        name: &'a str,
        fields: BTreeMap<String, String>,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>> {
        Box::pin(async move {
            self.0
                .lock()
                .unwrap()
                .get_mut(name)
                .ok_or("no such credential")?
                .fields
                .extend(fields);
            Ok(Value::Null)
        })
    }
}

impl Kept {
    fn put(&self, name: &str, fields: &[(&str, String)]) {
        self.0.lock().unwrap().insert(
            name.to_owned(),
            Credential {
                kind: "ssh".to_owned(),
                fields: fields.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect(),
            },
        );
    }

    fn field(&self, name: &str, field: &str) -> Option<String> {
        self.0.lock().unwrap().get(name)?.fields.get(field).cloned()
    }
}

/// An `sshd` started for the test, stopped when dropped.
struct Server {
    child: Child,
    port: u16,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn found(candidates: &[&str]) -> Option<PathBuf> {
    candidates.iter().map(PathBuf::from).find(|p| p.exists())
}

fn keygen(dir: &Path, name: &str, kind: &str, bits: Option<&str>) {
    let mut c = Command::new("ssh-keygen");
    c.args(["-q", "-t", kind, "-N", "", "-C", name, "-f"])
        .arg(dir.join(name));
    if let Some(b) = bits {
        c.args(["-b", b]);
    }
    assert!(c.status().unwrap().success(), "ssh-keygen {kind}");
}

fn start(sshd: &Path, dir: &Path, name: &str, extra: &str) -> Server {
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let config = dir.join(format!("{name}.conf"));
    std::fs::write(
        &config,
        format!(
            "Port {port}\nListenAddress 127.0.0.1\nAuthorizedKeysFile {}\nPasswordAuthentication no\n\
             KbdInteractiveAuthentication no\nUsePAM no\nPidFile {}\nStrictModes no\nLogLevel ERROR\n{extra}",
            dir.join("authorized_keys").display(),
            dir.join(format!("{name}.pid")).display()
        ),
    )
    .unwrap();
    let child = Command::new(sshd)
        .args(["-D", "-e", "-f"])
        .arg(&config)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let until = Instant::now() + Duration::from_secs(10);
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(Instant::now() < until, "sshd did not start");
        std::thread::sleep(Duration::from_millis(50));
    }
    Server { child, port }
}

fn go(workflow: &str, value: &Json, effects: &dyn Effects) -> RunRecord {
    let workflow = Workflow::parse(workflow).unwrap_or_else(|e| panic!("{e}"));
    let event = Event {
        value: Value::from_json(value),
        details: Value::Null,
    };
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
        .block_on(run(&workflow, &event, effects))
}

fn result(record: &RunRecord, step: &str) -> Json {
    let found = record.steps.iter().rev().find(|s| s.name == step).unwrap();
    serde_json::from_str(&found.result.to_json()).unwrap()
}

fn error(record: &RunRecord) -> String {
    match &record.outcome {
        Outcome::Failed { error, .. } => error.clone(),
        other => panic!("not failed: {other:?} {}", record.to_json()),
    }
}

fn fingerprint(public: &Path) -> String {
    let out = Command::new("ssh-keygen")
        .arg("-lf")
        .arg(public)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .nth(1)
        .unwrap()
        .to_owned()
}

fn effects(kept: &Arc<Kept>, allow_private: bool, trust_first_use: bool) -> Live {
    let mut commands = Commands::default();
    commands.ssh_trust_first_use = trust_first_use;
    Live::new("127.0.0.1:1", allow_private)
        .unwrap()
        .with_secrets(Arc::clone(kept) as Arc<dyn Secrets>)
        .with_commands(Arc::new(commands))
}

const UPTIME: &str =
    "name: up\nsteps:\n  - name: said\n    ssh: { credential: box, command: echo, args: [up] }\n";

#[test]
fn a_command_runs_on_a_server_whose_key_is_known_with_every_argument_whole() {
    let (Some(sshd), Some(_)) = (
        found(&[
            "/usr/sbin/sshd",
            "/usr/local/sbin/sshd",
            "/opt/homebrew/sbin/sshd",
        ]),
        Command::new("ssh-keygen").arg("-?").output().ok(),
    ) else {
        println!("passed by: no sshd or ssh-keygen on this machine");
        return;
    };
    let dir = std::env::temp_dir().join(format!("openduct-ssh-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::fs::canonicalize(dir).unwrap();
    for name in ["host_a", "host_b", "user"] {
        keygen(&dir, name, "ed25519", None);
    }
    std::fs::copy(dir.join("user.pub"), dir.join("authorized_keys")).unwrap();
    let server = start(
        &sshd,
        &dir,
        "main",
        &format!("HostKey {}\n", dir.join("host_a").display()),
    );
    let other = start(
        &sshd,
        &dir,
        "other",
        &format!("HostKey {}\n", dir.join("host_b").display()),
    );
    let user = std::env::var("USER").unwrap_or_else(|_| "root".to_owned());
    let private_key = std::fs::read_to_string(dir.join("user")).unwrap();
    let kept = Arc::new(Kept::default());
    let put = |port: u16, host_key: Option<String>| {
        let mut fields = vec![
            ("host", "127.0.0.1".to_owned()),
            ("port", port.to_string()),
            ("username", user.clone()),
            ("private_key", private_key.clone()),
        ];
        if let Some(k) = host_key {
            fields.push(("host_key", k));
        }
        kept.put("box", &fields);
    };

    // This machine's own network is refused unless the installation allows it, as for every server.
    put(server.port, Some(fingerprint(&dir.join("host_a.pub"))));
    let said = error(&go(UPTIME, &json!({}), &effects(&kept, false, false)));
    assert!(said.contains("--allow-private-network"), "{said}");

    // No host key in the credential: refused, unless the admin lets the first one seen be kept.
    let strict = effects(&kept, true, false);
    put(server.port, None);
    let said = error(&go(UPTIME, &json!({}), &strict));
    assert!(said.contains("holds no host_key"), "{said}");
    assert!(said.contains("--ssh-trust-first-use"), "{said}");
    assert_eq!(kept.field("box", "host_key"), None);
    let trusting = effects(&kept, true, true);
    let record = go(UPTIME, &json!({}), &trusting);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    let said = result(&record, "said");
    assert_eq!(
        (said["stdout"].as_str(), said["exit_code"].as_i64()),
        (Some("up\n"), Some(0))
    );
    assert_eq!(said["host"], "127.0.0.1");
    let recorded = kept
        .field("box", "host_key")
        .expect("the key seen the first time is kept");
    assert!(recorded.starts_with("ssh-ed25519 "), "{recorded}");
    // The key kept is then required: another server at the same credential is refused.
    put(other.port, Some(recorded));
    let said = error(&go(UPTIME, &json!({}), &trusting));
    assert!(said.contains("key"), "{said}");
    assert!(!said.contains("up\n"), "{said}");
    // A key pinned by its fingerprint: the right server runs, the wrong one does not.
    put(other.port, Some(fingerprint(&dir.join("host_a.pub"))));
    assert!(matches!(
        go(UPTIME, &json!({}), &strict).outcome,
        Outcome::Failed { .. }
    ));
    put(server.port, Some(fingerprint(&dir.join("host_a.pub"))));

    // Values that try to be a command line are arguments, whole.
    let marker = dir.join("made-by-injection");
    let hostile = json!({ "a": [
        format!("; touch {}", marker.display()),
        format!("$(touch {})", marker.display()),
        format!("`touch {}`", marker.display()),
        format!("it's\n&& touch {}", marker.display()),
        "",
    ] });
    let print = "name: p\nsteps:\n  - name: said\n    ssh: { credential: box, command: printf, args: ['%s|', '{{ value.a[0] }}', '{{ value.a[1] }}', '{{ value.a[2] }}', '{{ value.a[3] }}', '{{ value.a[4] }}'] }\n";
    let record = go(print, &hostile, &strict);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    let m = marker.display();
    assert_eq!(
        result(&record, "said")["stdout"],
        format!("; touch {m}|$(touch {m})|`touch {m}`|it's\n&& touch {m}||")
    );
    // A script reads them as $1, $2; as a list from an expression too.
    let script = "name: s\nsteps:\n  - name: said\n    ssh:\n      credential: box\n      script: |\n        printf '%s|' \"$#\" \"$2\"\n        echo problem >&2\n        exit 7\n      args: value.a\n      fail_on_exit: false\n";
    let record = go(script, &hostile, &strict);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    let said = result(&record, "said");
    assert_eq!(said["stdout"], format!("5|$(touch {m})|"));
    assert_eq!(
        (said["stderr"].as_str(), said["exit_code"].as_i64()),
        (Some("problem\n"), Some(7))
    );
    assert!(!marker.exists(), "a value ran as a command");
    // An exit code other than 0 fails the step, with what the command said.
    let failing =
        "name: f\nsteps:\n  - ssh: { credential: box, script: \"echo no such unit >&2; exit 5\" }\n";
    let said = error(&go(failing, &json!({}), &strict));
    assert!(said.contains("exit code 5: no such unit"), "{said}");

    // What the command reads, and an output kept to its size with the rest let go.
    let reads = "name: r\nsteps:\n  - name: back\n    ssh: { credential: box, command: cat, input: '{{ value.text }}' }\n  - name: big\n    ssh: { credential: box, command: cat, input: '{{ value.big }}', max_output: 4KB }\n";
    let record = go(
        reads,
        &json!({ "text": "line one\nline two\n", "big": "0123456789abcdef".repeat(20_000) }),
        &strict,
    );
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    assert_eq!(result(&record, "back")["stdout"], "line one\nline two\n");
    let big = result(&record, "big");
    assert_eq!(big["stdout"].as_str().unwrap().len(), 4096);
    assert_eq!(big["stdout_truncated"], true);
    // A script takes no input beside it.
    let both = "name: b\nsteps:\n  - ssh: { credential: box, script: 'cat', input: x }\n";
    assert!(error(&go(both, &json!({}), &strict)).contains("takes no input beside it"));

    // Its time: the connection is closed, and the step says so.
    let started = Instant::now();
    let slow = "name: t\nsteps:\n  - ssh: { credential: box, command: sleep, args: ['30'], timeout: 2s }\n";
    let said = error(&go(slow, &json!({}), &strict));
    assert!(said.contains("ran for more than 2s on 127.0.0.1"), "{said}");
    assert!(
        started.elapsed() < Duration::from_secs(15),
        "{:?}",
        started.elapsed()
    );

    // A credential of another kind is refused before anything is reached.
    kept.0.lock().unwrap().get_mut("box").unwrap().kind = "smtp".to_owned();
    let said = error(&go(UPTIME, &json!({}), &strict));
    assert!(said.contains("an ssh step takes an ssh (or sftp) one"), "{said}");
    drop((server, other));
    let _ = std::fs::remove_dir_all(dir);
}
