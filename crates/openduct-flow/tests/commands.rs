// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The `command` step against real programs of this machine (echo, cat, env, sleep, sh), each started as a child
//! process: off unless turned on, only the programs named, values that try to become a command line, the limits, the
//! clean environment, the working folder, a test run that runs nothing, and an agent's call waiting for a person.

#![cfg(unix)]
// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use openduct_expr::Value;
use openduct_flow::approval::{Approver, Ask};
use openduct_flow::shell::{Commands, Reach};
use openduct_flow::storage::Roots;
use openduct_flow::{
    Credential, DryRun, Effects, Event, HttpRequest, Live, Outcome, RunRecord, Secrets, Workflow, run,
};
use serde_json::{Value as Json, json};

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

#[derive(Debug)]
struct Held;

impl Secrets for Held {
    fn get(&self, name: &str) -> Option<Credential> {
        (name == "billing-api").then(|| Credential {
            kind: "header".to_owned(),
            fields: BTreeMap::from([("token".to_owned(), "stand-in-token-value".to_owned())]),
        })
    }
}

fn program(names: &[&str]) -> String {
    names
        .iter()
        .map(PathBuf::from)
        .find(|p| p.exists())
        .unwrap_or_else(|| panic!("none of {names:?} on this machine"))
        .display()
        .to_string()
}

/// What an admin would give: a few programs, and - when asked - the sh shell for scripts.
fn commands(scripts: bool) -> Commands {
    let programs = vec![
        format!("echo={}", program(&["/bin/echo", "/usr/bin/echo"])),
        format!("cat={}", program(&["/bin/cat", "/usr/bin/cat"])),
        format!("env={}", program(&["/usr/bin/env", "/bin/env"])),
        format!("sleep={}", program(&["/bin/sleep", "/usr/bin/sleep"])),
        format!("false={}", program(&["/usr/bin/false", "/bin/false"])),
    ];
    let shells = if scripts {
        vec![format!("sh={}", program(&["/bin/sh"]))]
    } else {
        Vec::new()
    };
    Commands::parse(true, &programs, &shells).unwrap()
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("openduct-commands-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("work/inbox")).unwrap();
    std::fs::canonicalize(dir).unwrap()
}

fn live(commands: Commands, root: Option<&Path>) -> Live {
    let roots: Vec<String> = root
        .map(|r| format!("work={}", r.join("work").display()))
        .into_iter()
        .collect();
    Live::new("127.0.0.1:1", false)
        .unwrap()
        .with_secrets(Arc::new(Held))
        .with_storage_roots(Arc::new(Roots::parse(&roots).unwrap()))
        .with_commands(Arc::new(commands))
}

fn go_with(workflow: &str, value: &Json, effects: &dyn Effects) -> RunRecord {
    let workflow = Workflow::parse(workflow).unwrap_or_else(|e| panic!("{e}"));
    run_read(&workflow, value, effects)
}

/// A run of a workflow already read.
fn run_read(workflow: &Workflow, value: &Json, effects: &dyn Effects) -> RunRecord {
    let event = Event {
        value: Value::from_json(value),
        details: Value::Null,
    };
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
        .block_on(run(workflow, &event, effects))
}

fn go(workflow: &str, effects: &dyn Effects) -> RunRecord {
    go_with(workflow, &json!({}), effects)
}

fn result(record: &RunRecord, step: &str) -> Json {
    let found = record
        .steps
        .iter()
        .rev()
        .find(|s| s.name == step)
        .unwrap_or_else(|| panic!("no step {step}: {}", record.to_json()));
    serde_json::from_str(&found.result.to_json()).unwrap()
}

fn error(record: &RunRecord) -> String {
    match &record.outcome {
        Outcome::Failed { error, .. } => error.clone(),
        other => panic!("not failed: {other:?} {}", record.to_json()),
    }
}

fn refusal(workflow: &str) -> String {
    Workflow::parse(workflow)
        .err()
        .unwrap_or_else(|| panic!("read: {workflow}"))
}

const ECHO: &str =
    "name: echo\nsteps:\n  - name: said\n    command: { program: echo, args: [hello, '{{ value.who }}'] }\n";

#[test]
fn commands_are_off_until_the_admin_turns_them_on_and_names_each_program() {
    // Nothing given: off.
    let off = Live::new("127.0.0.1:1", false).unwrap();
    assert!(matches!(off.shell(), Reach::Live(_)));
    let said = error(&go(ECHO, &off));
    assert!(said.contains("commands are off on this installation"), "{said}");
    assert!(said.contains("--allow-commands"), "{said}");
    // On, with echo named: it runs. A program not named does not.
    let on = live(commands(false), None);
    let record = go_with(ECHO, &json!({ "who": "world" }), &on);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    let said = result(&record, "said");
    assert_eq!(said["stdout"], "hello world\n");
    assert_eq!(said["exit_code"], 0);
    assert_eq!(said["stderr"], "");
    let other = "name: o\nsteps:\n  - command: { program: rm, args: ['-rf', '/'] }\n";
    let said = error(&go(other, &on));
    assert!(
        said.contains("\"rm\" is not a program this installation allows"),
        "{said}"
    );
    assert!(said.contains("echo"), "the allowed ones are named: {said}");
    // The admin's list: a name and a whole path of a program that is there; and nothing without the switch.
    for (given, why) in [
        ("echo", "name=path"),
        ("echo=bin/echo", "from the top of the disk"),
        ("echo=/no/such/program", "cannot be found"),
        ("e cho=/bin/echo", "a name of letters"),
        ("echo=/", "not a program"),
    ] {
        let said = Commands::parse(true, &[given.to_owned()], &[]).unwrap_err();
        assert!(said.contains(why), "{given}: {said}");
    }
    let said = Commands::parse(false, &[format!("echo={}", program(&["/bin/echo"]))], &[]).unwrap_err();
    assert!(said.contains("without --allow-commands"), "{said}");
    let said = Commands::parse(true, &[], &["fish=/bin/sh".to_owned()]).unwrap_err();
    assert!(said.contains("a shell is one of sh, bash, powershell"), "{said}");
    assert!(!Commands::default().enabled());
}

#[test]
fn a_step_names_a_program_by_the_admins_name_and_never_writes_values_into_a_script() {
    for (step, why) in [
        ("command: { program: /bin/rm }", "not a path"),
        ("command: { program: 'echo hi' }", "one word"),
        ("command: { program: '{{ value.p }}' }", "one word"),
        ("command: { program: '-x' }", "one word"),
        ("command: { args: [a] }", "program (what to run) or script"),
        (
            "command: { program: echo, script: 'echo hi' }",
            "program or script, not both",
        ),
        ("command: { program: echo, shell: sh }", "only with script"),
        (
            "command: { script: 'echo {{ value.x }}' }",
            "values are not written into a script",
        ),
        (
            "command: { script: 'echo hi', shell: fish }",
            "sh or bash or powershell",
        ),
        (
            "command: { program: echo, args: {a: 1} }",
            "a list, each item one argument",
        ),
        ("command: { program: echo, timeout: 2h }", "from 1s to 10m"),
        (
            "command: { program: echo, max_output: 1TB }",
            "a size as 512KB or 4MB",
        ),
        (
            "command: { program: echo, max_output: 100MB }",
            "a size as 512KB or 4MB",
        ),
        (
            "command: { program: echo, env: { PATH: /tmp } }",
            "changes how programs are found or loaded",
        ),
        (
            "command: { program: echo, env: { LD_PRELOAD: /tmp/x.so } }",
            "changes how programs",
        ),
        (
            "command: { program: echo, secrets: { TOKEN: nofield } }",
            "credential.field",
        ),
        ("command: { program: echo, folder: inbox }", "name the root"),
        ("command: { program: echo, shel: sh }", "not a setting of command"),
        ("ssh: { command: 'ls; id', credential: web }", "one word"),
        ("ssh: { command: ls }", "the server's ssh credential"),
        (
            "ssh: { credential: web, script: 'x', shell: powershell }",
            "sh or bash",
        ),
        (
            "ssh: { credential: web, command: ls, env: {A: b} }",
            "not a setting of ssh",
        ),
    ] {
        let said = refusal(&format!("name: w\nsteps:\n  - {step}\n"));
        assert!(said.contains(why), "{step}: {said}");
    }
}

#[test]
fn a_value_that_tries_to_be_a_command_line_is_one_argument_and_nothing_more() {
    let dir = scratch("inject");
    let marker = dir.join("made-by-injection");
    let on = live(commands(true), Some(&dir));
    let hostile = [
        format!("; touch {}", marker.display()),
        format!("$(touch {})", marker.display()),
        format!("`touch {}`", marker.display()),
        format!("x\ntouch {}", marker.display()),
        format!("| touch {} &", marker.display()),
        "-n".to_owned(),
        "a  b".to_owned(),
        "'quoted' \"twice\"".to_owned(),
    ];
    // Through a program's arguments, as a list and as an expression that gives the list.
    for args in [
        "['{{ value.a[0] }}', '{{ value.a[1] }}', '{{ value.a[2] }}', '{{ value.a[3] }}', '{{ value.a[4] }}']",
        "value.a",
    ] {
        let workflow = format!(
            "name: i\nsteps:\n  - name: said\n    command: {{ program: cat, input: seen, args: ['--'] }}\n  - name: echoed\n    command: {{ program: echo, args: {args} }}\n"
        );
        let record = go_with(&workflow, &json!({ "a": hostile }), &on);
        assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
        let out = result(&record, "echoed")["stdout"].as_str().unwrap().to_owned();
        assert!(
            out.starts_with(&format!("; touch {} $(touch", marker.display())),
            "{out}"
        );
        assert!(!marker.exists(), "a value ran as a command");
    }
    // Through a script's arguments: each is $1, $2 ... whole.
    let workflow = "name: s\nsteps:\n  - name: said\n    command:\n      script: |\n        printf '%s|' \"$#\" \"$1\" \"$2\"\n      args: ['{{ value.a[0] }}', '{{ value.a[6] }}']\n";
    let record = go_with(workflow, &json!({ "a": hostile }), &on);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    assert_eq!(
        result(&record, "said")["stdout"],
        format!("2|; touch {}|a  b|", marker.display())
    );
    // Through a variable and the input: text, never a line.
    let workflow = "name: v\nsteps:\n  - name: said\n    command: { program: env, env: { NOTE: '{{ value.a[1] }}' } }\n  - name: read\n    command: { program: cat, input: '{{ value.a[2] }}' }\n";
    let record = go_with(workflow, &json!({ "a": hostile }), &on);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    assert!(
        result(&record, "said")["stdout"]
            .as_str()
            .unwrap()
            .contains(&format!("NOTE=$(touch {})", marker.display()))
    );
    assert_eq!(
        result(&record, "read")["stdout"],
        format!("`touch {}`", marker.display())
    );
    assert!(!marker.exists(), "a value ran as a command");
    // A NUL cannot be part of an argument: refused, said plainly.
    let workflow = "name: n\nsteps:\n  - command: { program: echo, args: ['{{ value.z }}'] }\n";
    let said = error(&go_with(workflow, &json!({ "z": "a\u{0}b" }), &on));
    assert!(said.contains("no NUL character"), "{said}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_command_starts_with_a_clean_environment_and_only_the_variables_it_names() {
    let on = live(commands(false), None);
    let workflow = "name: e\nsteps:\n  - name: seen\n    command:\n      program: env\n      env: { REGION: '{{ value.region }}' }\n      secrets: { API_TOKEN: billing-api.token }\n";
    // The test's own process holds cargo's variables: none of them reaches the program.
    assert!(std::env::vars().any(|(k, _)| k.starts_with("CARGO")));
    let record = go_with(workflow, &json!({ "region": "eu-1" }), &on);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    let seen = result(&record, "seen")["stdout"].as_str().unwrap().to_owned();
    let names: Vec<&str> = seen.lines().filter_map(|l| l.split('=').next()).collect();
    assert!(seen.contains("REGION=eu-1"), "{seen}");
    assert!(seen.contains("API_TOKEN=stand-in-token-value"), "{seen}");
    assert!(seen.contains("PATH=/usr/local/bin:/usr/bin:/bin"), "{seen}");
    for name in &names {
        assert!(
            [
                "REGION",
                "API_TOKEN",
                "PATH",
                "HOME",
                "LANG",
                "PWD",
                "OLDPWD",
                "SHLVL",
                "_",
                "__CF_USER_TEXT_ENCODING"
            ]
            .contains(name),
            "{name} reached the program: {seen}"
        );
    }
    // A credential or a field that is not there is said, and nothing runs.
    let workflow = "name: e\nsteps:\n  - command: { program: env, secrets: { T: billing-api.password } }\n";
    assert!(error(&go(workflow, &on)).contains("has no field password"));
    let workflow = "name: e\nsteps:\n  - command: { program: env, secrets: { T: nobody.token } }\n";
    assert!(error(&go(workflow, &on)).contains("no credential called"));
}

#[test]
fn time_output_and_exit_codes_are_bounded_and_said() {
    let on = live(commands(true), None);
    // Each run below is timed from when its workflow has been read (the first one a process reads loads every
    // built-in app: seconds on a busy machine, and no part of the run), and held to a bound far below the program's
    // own end, five minutes: a step stopped in time is never taken for one that waited, however loaded the machine.
    let at_most = Duration::from_secs(60);
    // Time: stopped at its timeout, long before the program would have ended, and said.
    let workflow =
        Workflow::parse("name: t\nsteps:\n  - command: { program: sleep, args: ['300'], timeout: 1s }\n")
            .unwrap();
    let started = Instant::now();
    let said = error(&run_read(&workflow, &json!({}), &on));
    let took = started.elapsed();
    assert!(said.contains("ran for more than 1s and was stopped"), "{said}");
    assert!((Duration::from_secs(1)..at_most).contains(&took), "{took:?}");
    // What it started and left behind does not hold the step: it ends with the command.
    let workflow = Workflow::parse(
        "name: b\nsteps:\n  - name: said\n    command: { script: \"sleep 300 &\\necho started\\n\" }\n",
    )
    .unwrap();
    let started = Instant::now();
    let record = run_read(&workflow, &json!({}), &on);
    let took = started.elapsed();
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    assert_eq!(result(&record, "said")["stdout"], "started\n");
    assert!(took < at_most, "{took:?}");
    // Output: kept up to its size, the rest read and let go; both outputs apart.
    let workflow = "name: o\nsteps:\n  - name: big\n    command: { program: cat, input: '{{ value.big }}', max_output: 2KB }\n  - name: both\n    command: { script: \"echo out; echo err >&2; exit 3\", fail_on_exit: false }\n";
    let record = go_with(
        workflow,
        &json!({ "big": "0123456789abcdef".repeat(20_000) }),
        &on,
    );
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    let big = result(&record, "big");
    assert_eq!(big["stdout"].as_str().unwrap().len(), 2048);
    assert_eq!(big["stdout_truncated"], true);
    assert_eq!(big["stderr_truncated"], false);
    let both = result(&record, "both");
    assert_eq!(
        (both["stdout"].as_str(), both["stderr"].as_str()),
        (Some("out\n"), Some("err\n"))
    );
    assert_eq!(both["exit_code"], 3);
    // An exit code other than 0 fails the step, with what the program said.
    let workflow = "name: x\nsteps:\n  - command: { script: \"echo no such order >&2; exit 4\" }\n";
    let said = error(&go(workflow, &on));
    assert!(said.contains("exit code 4: no such order"), "{said}");
    let workflow = "name: f\nsteps:\n  - command: { program: 'false' }\n";
    assert!(error(&go(workflow, &on)).contains("exit code 1"));
    // An input past its size is refused before anything starts.
    let workflow = "name: i\nsteps:\n  - command: { program: cat, input: '{{ value.big }}' }\n";
    let said = error(&go_with(
        workflow,
        &json!({ "big": "x".repeat(512 * 1024 + 1) }),
        &on,
    ));
    assert!(said.contains("input: at most 512 KiB"), "{said}");
}

#[test]
fn a_script_needs_its_shell_allowed_and_works_in_a_folder_the_admin_gave() {
    let dir = scratch("folder");
    let script = "name: s\nsteps:\n  - name: made\n    command:\n      root: work\n      folder: '{{ value.folder }}'\n      script: |\n        echo \"$1\" > note.txt\n        pwd\n      args: ['{{ value.note }}']\n";
    // Without the shell named by the admin: refused.
    let said = error(&go_with(
        script,
        &json!({ "folder": "inbox", "note": "n" }),
        &live(commands(false), Some(&dir)),
    ));
    assert!(
        said.contains("scripts in sh are not allowed on this installation"),
        "{said}"
    );
    assert!(said.contains("--script-shell sh="), "{said}");
    // With it: the script runs in the folder asked for, inside the admin's.
    let on = live(commands(true), Some(&dir));
    let record = go_with(script, &json!({ "folder": "inbox", "note": "kept" }), &on);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    assert_eq!(
        result(&record, "made")["stdout"].as_str().unwrap().trim(),
        dir.join("work/inbox").display().to_string()
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("work/inbox/note.txt")).unwrap(),
        "kept\n"
    );
    // A folder that leads out - by its path, or through a link - or is not there, or a root not given: refused.
    std::os::unix::fs::symlink(&dir, dir.join("work/out")).unwrap();
    for (folder, why) in [
        ("../..", ".. would lead out of the folder"),
        ("/etc", "not one from the top of the disk"),
        ("out", "leads out of the folder"),
        ("nowhere", "cannot be found"),
        ("inbox/note.txt", "is not a folder"),
    ] {
        let said = error(&go_with(script, &json!({ "folder": folder, "note": "n" }), &on));
        assert!(said.contains(why), "{folder}: {said}");
    }
    let other = "name: r\nsteps:\n  - command: { program: echo, root: elsewhere }\n";
    assert!(error(&go(other, &on)).contains("there is no folder \"elsewhere\""));
    // With no folder asked for, it works in an empty one of its own, gone afterwards.
    let alone = "name: a\nsteps:\n  - name: where\n    command: { script: \"pwd; ls -A | wc -l\" }\n";
    let record = go(alone, &on);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    let out = result(&record, "where")["stdout"].as_str().unwrap().to_owned();
    let mut lines = out.lines();
    let place = lines.next().unwrap();
    assert!(place.contains("openduct-command-"), "{out}");
    assert_eq!(lines.next().unwrap().trim(), "1", "only its own script: {out}");
    assert!(!Path::new(place).exists(), "the folder is removed after the run");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_test_run_runs_nothing_and_says_what_it_would_run() {
    let dir = scratch("dry");
    let marker = dir.join("ran");
    let workflow = format!(
        "name: d\nsteps:\n  - name: shown\n    command: {{ script: \"touch {m}\", args: ['{{{{ value.a }}}}'] }}\n  - name: sampled\n    command: {{ program: df, args: ['-k'], sample: {{ exit_code: 0, stdout: \"/dev/sda1 100 40 60\" }} }}\n  - name: far\n    ssh: {{ credential: web-1, command: uptime }}\n",
        m = marker.display()
    );
    let record = go_with(&workflow, &json!({ "a": "one" }), &DryRun::default());
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    assert!(!marker.exists());
    let shown = result(&record, "shown");
    assert_eq!(shown["test"], "not run");
    assert_eq!(shown["args"], json!(["one"]));
    assert_eq!(shown["run"]["shell"], "sh");
    assert_eq!(result(&record, "sampled")["stdout"], "/dev/sda1 100 40 60");
    let far = result(&record, "far");
    assert_eq!(
        (far["test"].as_str(), far["kind"].as_str()),
        (Some("not run"), Some("ssh"))
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The people asked: each ask kept, answered with the next answer given.
#[derive(Debug, Default)]
struct People {
    answers: Mutex<VecDeque<bool>>,
    asked: Mutex<Vec<Ask>>,
}

impl Approver for People {
    fn ask<'a>(&'a self, ask: Ask) -> Pending<'a> {
        Box::pin(async move {
            self.asked.lock().unwrap().push(ask);
            match self.answers.lock().unwrap().pop_front() {
                Some(answer) => Ok(Value::Bool(answer)),
                None => Err("nobody answered".to_owned()),
            }
        })
    }
}

/// Real commands, with a scripted model: each request to the model answered by the next answer given.
struct WithModel {
    live: Live,
    answers: Mutex<VecDeque<Json>>,
    asked: Mutex<Vec<Json>>,
}

impl Effects for WithModel {
    fn http<'a>(&'a self, r: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            let body: Json = r
                .body
                .as_ref()
                .and_then(|(_, b)| serde_json::from_slice(b).ok())
                .unwrap_or(Json::Null);
            self.asked.lock().unwrap().push(body);
            let next = self.answers.lock().unwrap().pop_front().unwrap();
            Ok(Value::from_json(
                &json!({ "status": 200, "headers": {}, "body": next }),
            ))
        })
    }

    fn write<'a>(&'a self, _: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async { Err("no topics here".to_owned()) })
    }

    fn file<'a>(&'a self, _: &'a str) -> Pending<'a> {
        Box::pin(async { Err("no files here".to_owned()) })
    }

    fn credential(&self, name: &str) -> Result<Credential, String> {
        if name == "model" {
            return Ok(Credential {
                kind: "ai".to_owned(),
                fields: BTreeMap::from([
                    ("base_url".to_owned(), "https://models.example.com/v1".to_owned()),
                    ("api_key".to_owned(), "stand-in-key".to_owned()),
                    ("model".to_owned(), "small-1".to_owned()),
                ]),
            });
        }
        self.live.credential(name)
    }

    fn shell(&self) -> Reach<'_> {
        self.live.shell()
    }

    fn approve<'a>(&'a self, ask: Ask) -> Pending<'a> {
        self.live.approve(ask)
    }
}

fn calls(id: &str, arguments: &Json) -> Json {
    json!({ "choices": [{ "message": { "role": "assistant", "content": null, "tool_calls": [
        { "id": id, "type": "function", "function": { "name": "note", "arguments": arguments.to_string() } }
    ] } }], "usage": { "prompt_tokens": 10, "completion_tokens": 5 } })
}

fn says(text: &str) -> Json {
    json!({ "choices": [{ "message": { "role": "assistant", "content": text } }],
            "usage": { "prompt_tokens": 10, "completion_tokens": 5 } })
}

const AGENT: &str = r#"
name: Notes
steps:
  - name: helper
    agent:
      credential: model
      input: "{{ value.text }}"
      tools:
        - name: note
          description: Writes a line to the notes.
          command: { program: echo }
"#;

#[test]
fn an_agents_call_of_a_command_waits_for_a_person_unless_the_admin_says_otherwise() {
    let people = Arc::new(People::default());
    people.answers.lock().unwrap().extend([false, true]);
    let with = |commands: Commands, answers: Vec<Json>| WithModel {
        live: live(commands, None).with_approver(Arc::clone(&people) as Arc<dyn Approver>),
        answers: Mutex::new(answers.into()),
        asked: Mutex::new(Vec::new()),
    };
    // The model gives the arguments as a list; a person refuses the first call and approves the second.
    let effects = with(
        commands(false),
        vec![
            calls("c1", &json!({ "arguments": ["first", "; id"] })),
            calls("c2", &json!({ "arguments": ["second"] })),
            says("Noted."),
        ],
    );
    let record = go_with(AGENT, &json!({ "text": "note this" }), &effects);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    let asked = people.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 2);
    assert_eq!(
        (
            asked[0].kind.as_str(),
            asked[0].tool.as_str(),
            asked[0].place.as_str()
        ),
        ("command", "note", "this machine")
    );
    assert_eq!(asked[0].what, "echo first '; id'");
    assert_eq!(asked[0].workflow, "notes");
    let helper = result(&record, "helper");
    let tool_calls = helper["calls"].as_array().unwrap_or_else(|| panic!("{helper}"));
    assert!(
        tool_calls[0]["error"]
            .as_str()
            .unwrap()
            .contains("a person refused this call"),
        "{helper}"
    );
    assert!(tool_calls[1]["result"].to_string().contains("second"), "{helper}");
    // The model was told of the refusal, and of the second call's output.
    let sent = effects.asked.lock().unwrap().clone();
    assert!(sent[1].to_string().contains("a person refused this call"));
    assert!(sent[2].to_string().contains("second"));
    // With nobody to ask, a call does not run.
    let effects = with(
        commands(false),
        vec![calls("c1", &json!({ "arguments": ["x"] })), says("Could not.")],
    );
    let record = go_with(AGENT, &json!({ "text": "note this" }), &effects);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    assert!(
        result(&record, "helper")
            .to_string()
            .contains("needs a person's approval first")
    );
    // Where the admin turned approval off, nobody is asked.
    let mut free = commands(false);
    free.tools_unapproved = true;
    let effects = with(
        free,
        vec![calls("c1", &json!({ "arguments": ["unasked"] })), says("Done.")],
    );
    let before = people.asked.lock().unwrap().len();
    let record = go_with(AGENT, &json!({ "text": "note this" }), &effects);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    assert!(result(&record, "helper").to_string().contains("unasked"));
    assert_eq!(people.asked.lock().unwrap().len(), before);
    // The same step in a workflow's own list of steps asks nobody: its author wrote it.
    let record = go_with(ECHO, &json!({ "who": "you" }), &effects.live);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
}
