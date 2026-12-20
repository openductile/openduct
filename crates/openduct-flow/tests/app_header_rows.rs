// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An app's rows by column names (`header_row:`), against a stand-in sheet on this machine: the header row read
//! first, a record put in its order, a header made for an empty sheet, a row found by its key and updated or else
//! added, a name the header does not have refused with nothing written - and a preview that reads the header for real
//! and only shows the write.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::{Arc, Mutex};

use openduct_expr::Value;
use openduct_flow::{Credential, Effects, Event, Live, Outcome, Preview, RunRecord, Secrets, Workflow, run};
use serde_json::{Value as Json, json};

type Sheet = Arc<Mutex<Vec<Vec<Json>>>>;

/// A stand-in sheet: `GET /v1/rows` answers every row, `POST /v1/rows` adds rows at the end, `PUT /v1/rows/<n>`
/// writes the cells of row n that are not null. The requests that came are kept, method and path.
fn server() -> (String, Sheet, Arc<Mutex<Vec<String>>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let sheet: Sheet = Arc::new(Mutex::new(Vec::new()));
    let asked = Arc::new(Mutex::new(Vec::new()));
    let (rows, lines) = (Arc::clone(&sheet), Arc::clone(&asked));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let mut length = 0;
            loop {
                let mut h = String::new();
                reader.read_line(&mut h).unwrap();
                if h.trim().is_empty() {
                    break;
                }
                let (k, v) = h.split_once(':').unwrap();
                if k.trim().eq_ignore_ascii_case("content-length") {
                    length = v.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let body: Json = serde_json::from_slice(&body).unwrap_or(Json::Null);
            let mut parts = line.split(' ');
            let (method, path) = (parts.next().unwrap().to_owned(), parts.next().unwrap().to_owned());
            lines.lock().unwrap().push(format!("{method} {path}"));
            let mut rows = rows.lock().unwrap();
            let blank = |c: &Json| if c.is_null() { json!("") } else { c.clone() };
            let answer = match (method.as_str(), path.as_str()) {
                ("GET", "/v1/rows") => json!({ "rows": *rows }),
                ("POST", "/v1/rows") => {
                    for row in body["rows"].as_array().unwrap() {
                        rows.push(row.as_array().unwrap().iter().map(blank).collect());
                    }
                    json!({ "row_number": rows.len() })
                }
                ("PUT", p) => {
                    let n: usize = p.rsplit('/').next().unwrap().parse().unwrap();
                    let row = &mut rows[n - 1];
                    for (i, cell) in body["cells"].as_array().unwrap().iter().enumerate() {
                        if !cell.is_null() {
                            if row.len() <= i {
                                row.resize(i + 1, json!(""));
                            }
                            row[i] = cell.clone();
                        }
                    }
                    json!({ "row_number": n })
                }
                _ => json!({}),
            };
            let bytes = answer.to_string().into_bytes();
            let head = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                bytes.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&bytes);
        }
    });
    (address, sheet, asked)
}

#[derive(Debug)]
struct Kept(BTreeMap<String, Credential>);

impl Secrets for Kept {
    fn get(&self, name: &str) -> Option<Credential> {
        self.0.get(name).cloned()
    }
}

fn go(workflow: &str, effects: &dyn Effects) -> RunRecord {
    let workflow = Workflow::parse(workflow).unwrap_or_else(|e| panic!("{e}"));
    let event = Event {
        value: Value::from_json(&json!({ "email": "bo@example.com" })),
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
    let found = record
        .steps
        .iter()
        .rev()
        .find(|s| s.name == step)
        .unwrap_or_else(|| panic!("no step {step}"));
    serde_json::from_str(&found.result.to_json()).unwrap()
}

/// The stand-in's app, under a name of the test's own: the apps are one list for every test here.
fn app(at: &str, id: &str) {
    let port = at.rsplit(':').next().unwrap();
    let text = format!(
        r#"
app: {id}
name: Rows
hosts: [127.0.0.1]
base_url: "http://127.0.0.1:{port}/v1"
sign_in:
  - id: {id}
    label: A key
    fields:
      - {{ name: key, label: The key, secret: true }}
    headers: {{ Authorization: "Bearer {{{{ credential.key }}}}" }}
actions:
  add:
    label: Add a row by column names
    write: true
    method: POST
    path: /rows
    inputs:
      - {{ name: row, label: The row, kind: record, required: true }}
    header_row:
      read: {{ method: GET, path: /rows, result: value.rows }}
    send: {{ rows: "{{{{ input.header.made ? [input.header.columns, input.header.cells] : [input.header.cells] }}}}" }}
    result: "{{'row_number': value.row_number, 'made': input.header.made}}"
  upsert:
    label: Update the row with this key, or add it
    write: true
    method: POST
    path: /rows
    inputs:
      - {{ name: row, label: The row, kind: record, required: true }}
      - {{ name: key_column, label: The key column, required: true }}
    header_row:
      read: {{ method: GET, path: /rows, result: value.rows }}
      key: key_column
      found:
        method: PUT
        path: "/rows/{{{{ input.header.row_number }}}}"
        send: {{ cells: "{{{{ input.header.cells }}}}" }}
        result: "{{'row_number': value.row_number, 'updated': true, 'matches': input.header.matches}}"
    send: {{ rows: "{{{{ [input.header.cells] }}}}" }}
    result: "{{'row_number': value.row_number, 'updated': false, 'matches': input.header.matches}}"
"#
    );
    openduct_flow::app_files::add(&text, "header_rows_test.yaml").unwrap();
}

/// A live run, its credential `rows` one of the app `kind`.
fn live(kind: &str) -> Live {
    let key = Credential {
        kind: kind.to_owned(),
        fields: [("key".to_owned(), "k-1".to_owned())].into(),
    };
    Live::new("127.0.0.1:1", true)
        .unwrap()
        .with_secrets(Arc::new(Kept([("rows".to_owned(), key)].into())))
}

const WORKFLOW: &str = "name: rows\nsteps:\n\
     - name: first\n  header_rows_test: { action: add, credential: rows, row: { Email: ada@example.com, Name: Ada } }\n\
     - name: second\n  header_rows_test: { action: add, credential: rows, row: { ' name ': Bo, EMAIL: '{{ value.email }}' } }\n\
     - name: changed\n  header_rows_test: { action: upsert, credential: rows, key_column: email, \
       row: { Email: ' BO@example.com', Name: Bo Example } }\n\
     - name: new\n  header_rows_test: { action: upsert, credential: rows, key_column: Email, row: { Email: cy@example.com } }\n";

#[test]
fn rows_by_column_name_make_a_header_follow_its_order_and_update_the_row_with_the_key() {
    let (at, sheet, asked) = server();
    app(&at, "header_rows_test");
    let record = go(WORKFLOW, &live("header_rows_test"));
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    // An empty sheet: the header is made of the record's names, in its order, with the row under it.
    assert_eq!(result(&record, "first"), json!({ "row_number": 2, "made": true }));
    // Names matched ignoring case and spaces; the row in the header's order.
    assert_eq!(
        result(&record, "second"),
        json!({ "row_number": 3, "made": false })
    );
    // The row with the key, found ignoring case and spaces, updated in place.
    assert_eq!(
        result(&record, "changed"),
        json!({ "row_number": 3, "updated": true, "matches": 1 })
    );
    // No row with the key: added, the column it does not name left blank.
    assert_eq!(
        result(&record, "new"),
        json!({ "row_number": 4, "updated": false, "matches": 0 })
    );
    assert_eq!(
        *sheet.lock().unwrap(),
        vec![
            vec![json!("Email"), json!("Name")],
            vec![json!("ada@example.com"), json!("Ada")],
            vec![json!(" BO@example.com"), json!("Bo Example")],
            vec![json!("cy@example.com"), json!("")],
        ]
    );
    // Each write after a read of the header.
    assert_eq!(
        *asked.lock().unwrap(),
        vec![
            "GET /v1/rows",
            "POST /v1/rows",
            "GET /v1/rows",
            "POST /v1/rows",
            "GET /v1/rows",
            "PUT /v1/rows/3",
            "GET /v1/rows",
            "POST /v1/rows"
        ]
    );
}

#[test]
fn a_column_the_header_does_not_have_is_refused_and_a_preview_only_reads() {
    let (at, sheet, asked) = server();
    app(&at, "header_rows_two");
    *sheet.lock().unwrap() = vec![vec![json!("Name"), json!("Email"), json!("Company")]];
    let wrong = "name: wrong\nsteps:\n\
         - name: add\n  header_rows_two: { action: add, credential: rows, row: { Name: Ada, Compnay: Example Ltd } }\n";
    let record = go(wrong, &live("header_rows_two"));
    assert!(
        matches!(&record.outcome, Outcome::Failed { error, .. }
            if error.contains("Rows: row names a column the header row does not have: \"Compnay\" (its columns: Name, Email, Company)")),
        "{}",
        record.to_json()
    );
    assert_eq!(*asked.lock().unwrap(), vec!["GET /v1/rows"]);
    // A preview reads the header for real and shows the write it would send, in the header's order: nothing written.
    let right = "name: right\nsteps:\n\
         - name: add\n  header_rows_two: { action: add, credential: rows, row: { Company: Example Ltd, Name: Ada } }\n";
    let preview = Preview::new(Arc::new(live("header_rows_two")));
    let record = go(right, &preview);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    let shown = result(&record, "add");
    assert_eq!(shown["test"], json!("not sent"), "{shown}");
    assert_eq!(
        shown["request"]["body"]["content"],
        json!({ "rows": [["Ada", null, "Example Ltd"]] })
    );
    assert_eq!(*asked.lock().unwrap(), vec!["GET /v1/rows", "GET /v1/rows"]);
    assert_eq!(sheet.lock().unwrap().len(), 1);
}
