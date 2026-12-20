// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A SQL step's `write_rows` against real databases, when they are given (`cargo xtask services up`, then
//! `eval "$(cargo xtask services env)"`): PostgreSQL by OPENDUCT_TEST_POSTGRES (with _USER and _PASSWORD), MySQL by
//! OPENDUCT_TEST_MYSQL and OPENDUCT_TEST_MYSQL_ROOT_PASSWORD. Without them each test says it was skipped and passes.
//! Each test works in a table of its own. SQL Server has no test service: its statements are checked as text, in
//! the unit tests beside the code.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use openduct_expr::Value;
use openduct_flow::{Credential, DryRun, Effects, Event, Live, Outcome, RunRecord, Secrets, Workflow, run};
use serde_json::{Value as Json, json};

#[derive(Debug)]
struct Kept(BTreeMap<String, Credential>);

impl Secrets for Kept {
    fn get(&self, name: &str) -> Option<Credential> {
        self.0.get(name).cloned()
    }
}

fn setting(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

fn credential(kind: &str, fields: &[(&str, String)]) -> Credential {
    let mut all: BTreeMap<String, String> =
        fields.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect();
    all.insert("tls".to_owned(), "disable".to_owned());
    Credential {
        kind: kind.to_owned(),
        fields: all,
    }
}

fn postgres() -> Option<Credential> {
    let (Some(url), Some(username), Some(password)) = (
        setting("OPENDUCT_TEST_POSTGRES"),
        setting("OPENDUCT_TEST_POSTGRES_USER"),
        setting("OPENDUCT_TEST_POSTGRES_PASSWORD"),
    ) else {
        eprintln!("skipped: OPENDUCT_TEST_POSTGRES is not set (cargo xtask services up)");
        return None;
    };
    Some(credential(
        "postgres",
        &[("url", url), ("username", username), ("password", password)],
    ))
}

/// MySQL as root, with no database chosen: the tests name theirs (`write_rows_test.<table>`).
fn mysql() -> Option<Credential> {
    let (Some(url), Some(password)) = (
        setting("OPENDUCT_TEST_MYSQL"),
        setting("OPENDUCT_TEST_MYSQL_ROOT_PASSWORD"),
    ) else {
        eprintln!("skipped: OPENDUCT_TEST_MYSQL is not set (cargo xtask services up)");
        return None;
    };
    let (host, port) = url.trim_start_matches("mysql://").split_once(':').unwrap();
    Some(credential(
        "mysql",
        &[
            ("host", host.to_owned()),
            ("port", port.to_owned()),
            ("username", "root".to_owned()),
            ("password", password),
        ],
    ))
}

fn table(what: &str) -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!(
        "flow_{what}_{}_{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

fn effects(db: Credential) -> Live {
    Live::new("127.0.0.1:1", true)
        .unwrap()
        .with_secrets(Arc::new(Kept([("db".to_owned(), db)].into())))
}

async fn go(workflow: &str, input: Json, effects: &dyn Effects) -> RunRecord {
    let workflow = Workflow::parse(workflow).unwrap();
    let event = Event {
        value: Value::parse_json(&input.to_string()).unwrap(),
        details: Value::Null,
    };
    run(&workflow, &event, effects).await
}

fn done(record: &RunRecord) -> Json {
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    serde_json::from_str(&record.steps.last().unwrap().result.to_json()).unwrap()
}

fn failed(record: &RunRecord) -> String {
    match &record.outcome {
        Outcome::Failed { error, .. } => error.clone(),
        other => panic!("not failed: {other:?} {}", record.to_json()),
    }
}

async fn sql(kind: &str, live: &Live, sql: &str) -> Json {
    done(
        &go(
            &format!("name: sql\nsteps:\n  - name: q\n    {kind}:\n      credential: db\n      timeout: 60s\n      sql: \"{sql}\"\n"),
            json!({}),
            live,
        )
        .await,
    )
}

async fn count(kind: &str, live: &Live, name: &str) -> Json {
    sql(kind, live, &format!("SELECT count(*) AS n FROM {name}")).await["rows"][0]["n"].clone()
}

/// A step that writes `value.items` to `table`, with `more` settings of `write_rows`.
fn write(kind: &str, table: &str, more: &str) -> String {
    format!(
        "name: keep\nsteps:\n  - name: keep\n    {kind}:\n      credential: db\n      transaction: true\n      \
         timeout: 2m\n      write_rows:\n        table: {table}\n        rows: value.items\n{more}"
    )
}

fn items(n: usize) -> Vec<Json> {
    (0..n)
        .map(|i| {
            json!({
                "account": format!("acct-{}", i % 7),
                "seq": i,
                "day": "2026-11-02",
                "spend": format!("{}.{:02}", i, i % 100).parse::<f64>().unwrap(),
                "clicks": i * 3,
                "note": "it's a \"note\"; DROP TABLE x; --",
            })
        })
        .collect()
}

/// Everything a pull that lands in a table does, on `kind`: `name` is the table as the step names it.
async fn a_pull_lands(kind: &str, live: &Live, name: &str) {
    let mysql = kind == "mysql";
    sql(
        kind,
        live,
        &format!(
            "CREATE TABLE {name} (account varchar(20) NOT NULL, seq int NOT NULL, day date, spend decimal(12,2), \
             clicks int, note varchar(100), run_id varchar(40), PRIMARY KEY (account, seq))"
        ),
    )
    .await;
    let by_key = "        key: [account, seq]\n        add: { run_id: \"'run-1'\" }\n";

    // 2,000 rows land in four statements, in one transaction.
    let rows = items(2_000);
    let first = done(&go(&write(kind, name, by_key), json!({ "items": rows }), live).await);
    assert_eq!(first["rows"], 2_000, "{first}");
    assert_eq!(first["batches"], 4, "{first}");
    if mysql {
        assert_eq!(first["affected"], 2_000, "{first}");
        assert_eq!(first["inserted"], Json::Null);
    } else {
        assert_eq!(first["inserted"], 2_000, "{first}");
        assert_eq!(first["updated"], 0, "{first}");
        assert_eq!(first["unchanged"], 0, "{first}");
    }
    assert_eq!(count(kind, live, name).await, 2_000);

    // The same rows again, 10 of them changed: only those are updated.
    let mut again = rows.clone();
    for row in again.iter_mut().take(10) {
        row["clicks"] = json!(999_999);
    }
    let second = done(&go(&write(kind, name, by_key), json!({ "items": again }), live).await);
    if mysql {
        // 2 for each row updated, 0 for each left as it was.
        assert_eq!(second["affected"], 20, "{second}");
    } else {
        assert_eq!(second["inserted"], 0, "{second}");
        assert_eq!(second["updated"], 10, "{second}");
        assert_eq!(second["unchanged"], 1_990, "{second}");
    }
    assert_eq!(count(kind, live, name).await, 2_000);
    let changed = sql(
        kind,
        live,
        &format!("SELECT count(*) AS n FROM {name} WHERE clicks = 999999"),
    )
    .await;
    assert_eq!(changed["rows"][0]["n"], 10);
    // No value changed what the SQL does.
    let note = sql(
        kind,
        live,
        &format!("SELECT note, run_id FROM {name} WHERE seq = 3"),
    )
    .await;
    assert_eq!(note["rows"][0]["note"], "it's a \"note\"; DROP TABLE x; --");
    assert_eq!(note["rows"][0]["run_id"], "run-1");

    // keep: rows already there stay as they are, new ones are added.
    let mut more = items(2_005);
    for row in &mut more {
        row["clicks"] = json!(1);
    }
    let kept = done(
        &go(
            &write(
                kind,
                name,
                "        key: [account, seq]\n        on_conflict: keep\n",
            ),
            json!({ "items": more }),
            live,
        )
        .await,
    );
    assert_eq!(kept["inserted"], 5, "{kept}");
    assert_eq!(kept["updated"], 0, "{kept}");
    assert_eq!(kept["unchanged"], 2_000, "{kept}");
    assert_eq!(count(kind, live, name).await, 2_005);
    let still = sql(
        kind,
        live,
        &format!("SELECT count(*) AS n FROM {name} WHERE clicks = 999999"),
    )
    .await;
    assert_eq!(still["rows"][0]["n"], 10);

    // A failure in the third statement, in a transaction: nothing of the first two is kept.
    let mut bad: Vec<Json> = items(4_000).split_off(2_500);
    bad[1_200]["clicks"] = json!("not a number");
    let e = failed(
        &go(
            &write(kind, name, "        batch: 500\n"),
            json!({ "items": bad }),
            live,
        )
        .await,
    );
    assert!(e.contains("statement 3"), "{e}");
    assert_eq!(count(kind, live, name).await, 2_005);

    // A row without a column gives a NULL. Without a key, rows are only added.
    let short = done(
        &go(
            &write(kind, name, ""),
            json!({ "items": [
                { "account": "new", "seq": 1, "note": "a" },
                { "account": "new", "seq": 2 },
            ]}),
            live,
        )
        .await,
    );
    assert_eq!(short["inserted"], 2, "{short}");
    let null = sql(
        kind,
        live,
        &format!("SELECT note, spend FROM {name} WHERE account = 'new' AND seq = 2"),
    )
    .await;
    assert_eq!(null["rows"][0], json!({ "note": null, "spend": null }));

    // A name the first row did not have is refused before anything is sent.
    let e = failed(
        &go(
            &write(kind, name, ""),
            json!({ "items": [{ "account": "odd", "seq": 1 }, { "account": "odd", "seq": 2, "colour": "red" }] }),
            live,
        )
        .await,
    );
    assert!(e.contains("rows[1].colour"), "{e}");
    assert_eq!(count(kind, live, name).await, 2_007);

    // A test run sends nothing, and shows where the rows would go without their values.
    let shown = done(
        &go(
            &write(kind, name, by_key),
            json!({ "items": items(3) }),
            &DryRun::default(),
        )
        .await,
    );
    assert_eq!(shown["rows"], 3, "{shown}");
    assert_eq!(shown["table"], name);
    assert!(
        shown["sql"].as_str().unwrap().starts_with("WITH written") || mysql,
        "{shown}"
    );
    assert_eq!(count(kind, live, name).await, 2_007);

    sql(kind, live, &format!("DROP TABLE {name}")).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_list_of_rows_lands_in_postgres_added_or_updated_by_its_key() {
    let Some(db) = postgres() else { return };
    let live = effects(db);
    a_pull_lands("postgres", &live, &table("write")).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_list_of_rows_lands_in_mysql_added_or_updated_by_its_key() {
    let Some(db) = mysql() else { return };
    let live = effects(db);
    sql("mysql", &live, "CREATE DATABASE IF NOT EXISTS write_rows_test").await;
    a_pull_lands("mysql", &live, &format!("write_rows_test.{}", table("write"))).await;
}
