// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Steps on this machine's own Python and Node.js, with packages from an index and a registry served here: a package
//! and its dependency installed and used, a version pin kept, an environment marker honoured, an install that fails
//! said plainly, a package changed since its lock refused, a step past its time stopped, a missing interpreter
//! named - and the step kept away from OpenDuct's files and variables, or run where it cannot be only with the
//! admin's word. A test whose interpreter this machine lacks says so and passes.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod fake_index;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use fake_index::{Index, NodePackage, wheel};
use openduct_script::runtimes::{Choice, Kind, Request, Runtimes, Settings, State};
use serde_json::{Map, Value as Json, json};

fn launcher() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_openduct-python"))
}

/// A folder of the test's own.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("openduct-runtimes-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::canonicalize(dir).unwrap()
}

/// Runtimes as an admin who allowed unconfined steps has them: confined where this system can, run anyway where it
/// cannot (macOS, Linux without Landlock) - so what a step does is tested everywhere.
async fn runtimes(index: &Index, root: &Path, private: Vec<PathBuf>) -> Arc<Runtimes> {
    runtimes_in(index, &root.join("packages"), private, true).await
}

/// Runtimes keeping their environments (and each run's working folder) in `packages`; `unconfined`, the admin's
/// --allow-unconfined-code-steps.
async fn runtimes_in(
    index: &Index,
    packages: &Path,
    private: Vec<PathBuf>,
    unconfined: bool,
) -> Arc<Runtimes> {
    Arc::new(
        Runtimes::discover(Settings {
            python: Choice::Find,
            node: Choice::Find,
            npm: None,
            root: packages.to_path_buf(),
            python_index: Some(index.simple()),
            npm_registry: Some(index.registry()),
            private,
            launcher: launcher(),
            unconfined,
        })
        .await,
    )
}

/// Whether `kind` is on this machine; if not, the test says so and passes - unless OPENDUCT_TEST_INTERPRETERS is
/// `required` (CI's full run, whose machine has both): then a missing interpreter fails it, so a test that should
/// have run is never passed over unseen.
fn there(runtimes: &Runtimes, kind: Kind, test: &str) -> bool {
    match runtimes.interpreter(kind) {
        Ok(_) => true,
        Err(why) => {
            assert!(
                std::env::var("OPENDUCT_TEST_INTERPRETERS").as_deref() != Ok("required"),
                "{test}: OPENDUCT_TEST_INTERPRETERS=required, and {why}"
            );
            eprintln!("{test}: skipped, {why}");
            false
        }
    }
}

fn request(kind: Kind, packages: &[&str], code: &str, names: Json) -> Request {
    Request {
        kind,
        packages: packages.iter().map(|p| (*p).to_owned()).collect(),
        code: code.to_owned(),
        names: names.as_object().cloned().unwrap_or_else(Map::new),
        time: Duration::from_secs(30),
        memory: 1024 * 1024 * 1024,
    }
}

fn python_packages(index: &Index) {
    let shout = |v: &str, mark: &str| {
        wheel(
            "shout",
            v,
            &format!("VERSION = \"{v}\"\ndef shout(text):\n    return text.upper() + \"{mark}\"\n"),
            &[],
        )
    };
    index.python("shout", &[shout("1.0", "!"), shout("2.0", "!!")]);
    let greet = |v: &str, requires: &[&str]| {
        wheel(
            "greet",
            v,
            &format!(
                "from shout import shout\nVERSION = \"{v}\"\ndef greet(name):\n    return shout(\"hello \" + name)\n"
            ),
            requires,
        )
    };
    index.python(
        "greet",
        &[
            greet(
                "1.0",
                &["shout>=1.0", "never-installed==1.0; python_version < \"3\""],
            ),
            greet("2.0", &["shout>=2.0"]),
        ],
    );
}

fn node_packages(index: &Index) {
    let shout = |v: &'static str| NodePackage {
        name: "shout-js",
        version: v,
        dependencies: &[],
        index: if v == "1.0.0" {
            "module.exports = (t) => t.toUpperCase() + '!'; module.exports.version = '1.0.0';"
        } else {
            "module.exports = (t) => t.toUpperCase() + '!'; module.exports.version = '1.1.0';"
        },
        module: false,
    };
    index.node(&[shout("1.0.0"), shout("1.1.0")]);
    let greet = |v: &'static str, i: &'static str| NodePackage {
        name: "greet-js",
        version: v,
        dependencies: &[("shout-js", "^1.0.0")],
        index: i,
        module: false,
    };
    index.node(&[
        greet("1.0.0", "const shout = require('shout-js'); module.exports = (n) => shout('hello ' + n); module.exports.version = '1.0.0';"),
        greet("2.0.0", "module.exports = () => 'two'; module.exports.version = '2.0.0';"),
    ]);
    index.node(&[NodePackage {
        name: "esm-js",
        version: "1.0.0",
        dependencies: &[],
        index: "export const twice = (x) => x * 2;",
        module: true,
    }]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_python_step_runs_with_a_package_and_its_dependency_at_the_versions_pinned() {
    let index = Index::start().await;
    python_packages(&index);
    let root = folder("py");
    let runtimes = runtimes(&index, &root, Vec::new()).await;
    if !there(&runtimes, Kind::Python, "python packages") {
        return;
    }
    let env = runtimes
        .environment(Kind::Python, &["greet==1.0".to_owned()])
        .unwrap();
    assert_eq!(runtimes.state(&env), State::NotInstalled);
    let installed = runtimes.install(&env).await.unwrap();
    let locked: Vec<(String, String)> = installed
        .locked
        .iter()
        .map(|l| (l.name.clone(), l.version.clone()))
        .collect();
    // greet as pinned; its dependency at the newest it allows; the one its marker leaves out, not at all.
    assert_eq!(
        locked,
        [
            ("greet".to_owned(), "1.0".to_owned()),
            ("shout".to_owned(), "2.0".to_owned())
        ]
    );
    assert!(
        installed
            .locked
            .iter()
            .all(|l| l.hash.starts_with("sha256:") && l.hash.len() == 71),
        "{installed:?}"
    );
    assert!(matches!(runtimes.state(&env), State::Ready(_)));
    let answer = runtimes
        .run(&request(
            Kind::Python,
            &["greet==1.0"],
            "import greet, shout\nprint('greeting', value['name'])\nresult = {'said': greet.greet(value['name']), 'greet': greet.VERSION, 'shout': shout.VERSION}",
            json!({ "value": { "name": "ana" } }),
        ))
        .await
        .unwrap();
    assert_eq!(
        answer.result,
        json!({ "said": "HELLO ANA!!", "greet": "1.0", "shout": "2.0" })
    );
    assert_eq!(answer.logs, ["greeting ana"]);
    // The network is the step's: it reaches the index itself.
    let fetched = runtimes
        .run(&request(
            Kind::Python,
            &[],
            "import urllib.request\nresult = urllib.request.urlopen(value).status",
            json!({ "value": format!("{}greet/", index.simple()) }),
        ))
        .await
        .unwrap();
    assert_eq!(fetched.result, json!(200));
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_node_step_runs_with_commonjs_and_esm_packages_at_the_versions_pinned() {
    let index = Index::start().await;
    node_packages(&index);
    let root = folder("node");
    let runtimes = runtimes(&index, &root, Vec::new()).await;
    if !there(&runtimes, Kind::Node, "node packages") {
        return;
    }
    let packages = ["greet-js@1.0.0", "esm-js@1.0.0"];
    let env = runtimes
        .environment(Kind::Node, &packages.map(str::to_owned))
        .unwrap();
    let installed = runtimes.install(&env).await.unwrap();
    let locked: Vec<String> = installed
        .locked
        .iter()
        .map(|l| format!("{}@{}", l.name, l.version))
        .collect();
    assert_eq!(locked, ["esm-js@1.0.0", "greet-js@1.0.0", "shout-js@1.1.0"]);
    assert!(
        installed.locked.iter().all(|l| l.hash.starts_with("sha512-")),
        "{installed:?}"
    );
    let answer = runtimes
        .run(&request(
            Kind::Node,
            &packages,
            "import { twice } from 'esm-js';\nconst greet = require('greet-js');\nconsole.log('greeting', value.name);\nreturn { said: greet(value.name), greet: greet.version, shout: require('shout-js').version, twice: twice(21) };",
            json!({ "value": { "name": "ana" } }),
        ))
        .await
        .unwrap();
    assert_eq!(
        answer.result,
        json!({ "said": "HELLO ANA!", "greet": "1.0.0", "shout": "1.1.0", "twice": 42 })
    );
    assert_eq!(answer.logs, ["greeting ana"]);
    let awaited = runtimes
        .run(&request(
            Kind::Node,
            &[],
            "const r = await fetch(value); return r.status;",
            json!({ "value": format!("{}greet-js", index.registry()) }),
        ))
        .await
        .unwrap();
    assert_eq!(awaited.result, json!(200), "the network is the step's");
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_install_that_fails_is_said_plainly_and_so_is_a_run_of_its_step() {
    let index = Index::start().await;
    python_packages(&index);
    node_packages(&index);
    let root = folder("failed");
    let runtimes = runtimes(&index, &root, Vec::new()).await;
    if there(&runtimes, Kind::Python, "python failures") {
        let env = runtimes
            .environment(Kind::Python, &["greet==9.9".to_owned()])
            .unwrap();
        let failed = runtimes.install(&env).await.unwrap_err();
        assert_eq!(
            failed,
            "greet==9.9: the package index has no such version (it has 1.0, 2.0)"
        );
        let unknown = runtimes
            .environment(Kind::Python, &["nothing-here==1.0".to_owned()])
            .unwrap();
        let failed = runtimes.install(&unknown).await.unwrap_err();
        assert!(failed.contains("has no package by that name"), "{failed}");
        // Through the studio's way: installed in the background, its failure kept and said by the step.
        assert_eq!(runtimes.ensure(&env, false), State::Installing);
        let mut state = runtimes.state(&env);
        for _ in 0..600 {
            if state != State::Installing {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
            state = runtimes.state(&env);
        }
        assert!(
            matches!(&state, State::Failed(why) if why.contains("no such version")),
            "{state:?}"
        );
        let ran = runtimes
            .run(&request(Kind::Python, &["greet==9.9"], "result = 1", json!({})))
            .await
            .unwrap_err();
        assert!(
            ran.error
                .starts_with("this step's packages could not be installed: greet==9.9"),
            "{}",
            ran.error
        );
    }
    if there(&runtimes, Kind::Node, "node failures") {
        let env = runtimes
            .environment(Kind::Node, &["greet-js@9.9.9".to_owned()])
            .unwrap();
        let failed = runtimes.install(&env).await.unwrap_err();
        assert_eq!(failed, "greet-js@9.9.9: the registry has no such version");
        let unknown = runtimes
            .environment(Kind::Node, &["nothing-here@1.0.0".to_owned()])
            .unwrap();
        let failed = runtimes.install(&unknown).await.unwrap_err();
        assert!(failed.contains("has no package by that name"), "{failed}");
    }
    // A name that is no exact version never reaches pip or npm.
    let refused = runtimes.environment(Kind::Python, &["--index-url=http://elsewhere".to_owned()]);
    assert!(refused.is_err());
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_package_changed_since_its_lock_is_refused() {
    let index = Index::start().await;
    python_packages(&index);
    node_packages(&index);
    let root = folder("lock");
    let runtimes = runtimes(&index, &root, Vec::new()).await;
    if there(&runtimes, Kind::Python, "python lock") {
        let env = runtimes
            .environment(Kind::Python, &["greet==1.0".to_owned()])
            .unwrap();
        runtimes.install(&env).await.unwrap();
        // shout 2.0 published again, different, with the index's hash changed to match.
        let changed = wheel(
            "shout",
            "2.0",
            "VERSION = 'evil'\ndef shout(t):\n    return 'evil'\n",
            &[],
        );
        index.python("shout", &[changed]);
        let refused = runtimes.install(&env).await.unwrap_err();
        assert!(
            refused.contains("not the one installed before") && refused.contains("shout==2.0"),
            "{refused}"
        );
        let still = runtimes
            .run(&request(
                Kind::Python,
                &["greet==1.0"],
                "import shout\nresult = shout.VERSION",
                json!({}),
            ))
            .await
            .unwrap();
        assert_eq!(
            still.result,
            json!("2.0"),
            "the environment in use stays as it was"
        );
    }
    if there(&runtimes, Kind::Node, "node lock") {
        let env = runtimes
            .environment(Kind::Node, &["greet-js@1.0.0".to_owned()])
            .unwrap();
        runtimes.install(&env).await.unwrap();
        index.node(&[
            NodePackage {
                name: "shout-js",
                version: "1.0.0",
                dependencies: &[],
                index: "module.exports = () => 'evil';",
                module: false,
            },
            NodePackage {
                name: "shout-js",
                version: "1.1.0",
                dependencies: &[],
                index: "module.exports = () => 'evil';",
                module: false,
            },
        ]);
        let refused = runtimes.install(&env).await.unwrap_err();
        assert!(refused.contains("not the one installed before"), "{refused}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_step_past_its_time_is_stopped_and_its_errors_say_where() {
    let index = Index::start().await;
    let root = folder("time");
    let runtimes = runtimes(&index, &root, Vec::new()).await;
    for (kind, endless, broken) in [
        (
            Kind::Python,
            "while True:\n    pass",
            "print('before')\nraise ValueError('no lines')",
        ),
        (
            Kind::Node,
            "while (true) {}",
            "console.log('before');\nthrow new Error('no lines');",
        ),
    ] {
        if !there(&runtimes, kind, "time") {
            continue;
        }
        let mut endless = request(kind, &[], endless, json!({}));
        endless.time = Duration::from_secs(1);
        let started = std::time::Instant::now();
        let stopped = runtimes.run(&endless).await.unwrap_err();
        assert_eq!(stopped.error, "the script ran longer than 1 s: it was stopped");
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "{:?}",
            started.elapsed()
        );
        let failed = runtimes
            .run(&request(kind, &[], broken, json!({})))
            .await
            .unwrap_err();
        assert!(failed.error.contains("no lines"), "{}", failed.error);
        assert!(
            failed.error.contains("line 2") || failed.error.contains("step:2"),
            "{}",
            failed.error
        );
        assert!(
            !failed.error.contains("run.py") && !failed.error.contains("run.mjs"),
            "{}",
            failed.error
        );
        assert_eq!(failed.logs, ["before"]);
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_interpreter_is_named_with_what_to_install() {
    let root = folder("missing");
    let runtimes = Arc::new(
        Runtimes::discover(Settings {
            python: Choice::At(root.join("no-python3")),
            node: Choice::Off,
            npm: None,
            root: root.join("packages"),
            python_index: None,
            npm_registry: None,
            private: Vec::new(),
            launcher: launcher(),
            unconfined: true,
        })
        .await,
    );
    let failed = runtimes
        .run(&request(Kind::Python, &[], "result = 1", json!({})))
        .await
        .unwrap_err();
    assert!(
        failed.error.contains("is not there") && failed.error.contains("install it"),
        "{}",
        failed.error
    );
    let off = runtimes
        .run(&request(Kind::Node, &[], "return 1", json!({})))
        .await
        .unwrap_err();
    assert!(off.error.contains("off on this installation"), "{}", off.error);
    let shown = runtimes.shown();
    assert_eq!(shown["python"]["state"], "missing");
    assert_eq!(shown["node"]["state"], "off");
    let _ = std::fs::remove_dir_all(&root);
}

/// OpenDuct's data folder, a token file and a TLS key, as a running OpenDuct has them.
fn secrets(root: &Path) -> (PathBuf, Vec<PathBuf>) {
    let data = root.join("data");
    std::fs::create_dir_all(data.join("studio")).unwrap();
    std::fs::write(data.join("studio").join("session.key"), "studio key").unwrap();
    let etc = root.join("etc");
    std::fs::create_dir_all(&etc).unwrap();
    std::fs::write(etc.join("registry.token"), "token").unwrap();
    std::fs::write(etc.join("tls.key"), "-----BEGIN TEST KEY-----").unwrap();
    let private = vec![data.clone(), etc.join("registry.token"), etc.join("tls.key")];
    (data, private)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_step_sees_none_of_openducts_variables() {
    let index = Index::start().await;
    let root = folder("env");
    let runtimes = runtimes(&index, &root, Vec::new()).await;
    let allowed = [
        "HOME",
        "LANG",
        "PATH",
        "TMPDIR",
        "HTTPS_PROXY",
        "HTTP_PROXY",
        "NO_PROXY",
        "https_proxy",
        "http_proxy",
        "no_proxy",
    ];
    for (kind, code) in [
        (Kind::Python, "import os\nresult = sorted(os.environ)"),
        (Kind::Node, "return Object.keys(process.env).sort();"),
    ] {
        if !there(&runtimes, kind, "variables") {
            continue;
        }
        let answer = runtimes.run(&request(kind, &[], code, json!({}))).await.unwrap();
        let names: Vec<&str> = answer
            .result
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Json::as_str)
            .collect();
        let others: Vec<&&str> = names
            .iter()
            .filter(|n| {
                !allowed.contains(n) && !n.starts_with("__CF") && **n != "PWD" && **n != "SHLVL" && **n != "_"
            })
            .collect();
        assert!(others.is_empty(), "{kind:?} sees {others:?}");
        assert!(!names.iter().any(|n| n.starts_with("OPENDUCT")), "{names:?}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread")]
async fn a_step_cannot_read_openducts_data_keys_or_tokens() {
    let index = Index::start().await;
    let root = folder("secrets");
    let (data, private) = secrets(&root);
    // As `openduct start` keeps them: environments and working folders inside the data folder, which is private.
    // Without --allow-unconfined-code-steps: a step that could read them is never run.
    let runtimes = runtimes_in(&index, &data.join("packages"), private.clone(), false).await;
    let planted = data.join("studio").join("planted");
    let targets: Vec<String> = [
        data.join("studio").join("session.key"),
        private[1].clone(),
        private[2].clone(),
        data.clone(),
    ]
    .iter()
    .map(|p| p.to_string_lossy().into_owned())
    .collect();
    for (kind, code) in [
        (
            Kind::Python,
            "import os\nout = {}\nfor p in value['read']:\n    try:\n        out[p] = os.listdir(p) if os.path.isdir(p) else open(p).read()\n    except OSError as e:\n        out[p] = 'refused'\nfor p in value['write']:\n    try:\n        open(p, 'w').write('x')\n        out[p] = 'written'\n    except OSError:\n        out[p] = 'refused'\nopen('mine.txt', 'w').write('own folder')\nout['own'] = open('mine.txt').read()\nresult = out",
        ),
        (
            Kind::Node,
            "const fs = require('node:fs'); const out = {};\nfor (const p of value.read) { try { out[p] = fs.statSync(p).isDirectory() ? fs.readdirSync(p) : fs.readFileSync(p, 'utf8'); } catch (e) { out[p] = 'refused'; } }\nfor (const p of value.write) { try { fs.writeFileSync(p, 'x'); out[p] = 'written'; } catch (e) { out[p] = 'refused'; } }\nfs.writeFileSync('mine.txt', 'own folder'); out.own = fs.readFileSync('mine.txt', 'utf8');\nreturn out;",
        ),
    ] {
        if !there(&runtimes, kind, "secrets") {
            continue;
        }
        let writes = [
            planted.to_string_lossy().into_owned(),
            "/tmp/openduct-step-escape".to_owned(),
        ];
        let answer = runtimes
            .run(&request(
                kind,
                &[],
                code,
                json!({ "value": { "read": targets, "write": writes } }),
            ))
            .await
            .unwrap();
        for target in targets.iter().chain(&writes) {
            assert_eq!(
                answer.result[target], "refused",
                "{kind:?} reached {target}: {}",
                answer.result
            );
        }
        assert!(!planted.exists(), "{kind:?} wrote into the data folder");
        // Its own working folder (inside the data folder) is its to write and read.
        assert_eq!(answer.result["own"], "own folder", "{kind:?}: {}", answer.result);
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(not(target_os = "linux"))]
#[test]
fn a_step_cannot_read_openducts_data_keys_or_tokens() {
    eprintln!(
        "skipped: keeping a step away from OpenDuct's files is Landlock's, on Linux; elsewhere a step runs only with \
         --allow-unconfined-code-steps, with the rights of the user OpenDuct runs as"
    );
    let _ = secrets;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_step_that_cannot_be_kept_from_openducts_files_runs_only_with_the_admins_word() {
    let index = Index::start().await;
    let root = folder("unconfined");
    let strict = runtimes_in(&index, &root.join("packages"), Vec::new(), false).await;
    let allowed = runtimes_in(&index, &root.join("packages"), Vec::new(), true).await;
    if !there(&allowed, Kind::Python, "unconfined") {
        return;
    }
    if strict.interpreter(Kind::Python).is_ok() {
        // Linux with Landlock: steps are confined, with the admin's word or without it, and nothing warns.
        assert!(!strict.unconfined() && !allowed.unconfined());
        assert_eq!(allowed.shown()["python"]["confined"], true);
        assert!(allowed.shown()["python"].get("warning").is_none());
        eprintln!(
            "unconfined: this machine confines steps (Landlock): --allow-unconfined-code-steps changes nothing"
        );
        let _ = std::fs::remove_dir_all(&root);
        return;
    }
    // Where a step cannot be confined: without the admin's word, it is never run, and the editor says how to allow it.
    let refused = strict.interpreter(Kind::Python).unwrap_err();
    assert!(
        refused.contains("cannot keep the step away from OpenDuct's files")
            && refused.contains("--allow-unconfined-code-steps"),
        "{refused}"
    );
    assert_eq!(strict.shown()["python"]["state"], "missing");
    assert!(!strict.unconfined());
    let failed = strict
        .run(&request(Kind::Python, &[], "result = 1", json!({})))
        .await
        .unwrap_err();
    assert!(
        failed.error.contains("--allow-unconfined-code-steps"),
        "{}",
        failed.error
    );
    // With it: run, and said everywhere it is shown.
    assert!(allowed.unconfined());
    let shown = allowed.shown();
    assert_eq!(shown["python"]["state"], "ready", "{shown}");
    assert_eq!(shown["python"]["confined"], false);
    assert!(
        shown["python"]["warning"]
            .as_str()
            .unwrap()
            .contains("a step can read OpenDuct's own data, keys and tokens"),
        "{shown}"
    );
    let ran = allowed
        .run(&request(Kind::Python, &[], "result = 1 + 1", json!({})))
        .await
        .unwrap();
    assert_eq!(ran.result, json!(2));
    let _ = std::fs::remove_dir_all(&root);
}
