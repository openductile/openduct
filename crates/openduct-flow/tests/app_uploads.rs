// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An app's action that answers a file, one that uploads a form with text and a file, and one that sends a file as
//! the whole body - against a stand-in service on this machine: the bytes that arrive are the bytes that were kept.
//! And an action that waits on a job the service does in its own time.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::{Arc, Mutex};

use openduct_expr::Value;
use openduct_flow::files::FileStore;
use openduct_flow::files::multipart;
use openduct_flow::{Credential, DryRun, Effects, Event, Live, Outcome, RunRecord, Secrets, Workflow, run};
use serde_json::{Value as Json, json};

/// Not a picture, but bytes no text holds: what must arrive as it left.
const LOGO: &[u8] = &[
    0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 1, 2, 3, 0xff, 0xfe, 0x00, 0x10,
];

#[derive(Debug, Clone)]
struct Sent {
    line: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Sent {
    fn header(&self, name: &str) -> &str {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map_or("", |(_, v)| v.as_str())
    }
}

fn server() -> (String, Arc<Mutex<Vec<Sent>>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let kept = Arc::new(Mutex::new(Vec::new()));
    let keeping = Arc::clone(&kept);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let mut headers = Vec::new();
            loop {
                let mut h = String::new();
                reader.read_line(&mut h).unwrap();
                if h.trim().is_empty() {
                    break;
                }
                let (k, v) = h.split_once(':').unwrap();
                headers.push((k.trim().to_ascii_lowercase(), v.trim().to_owned()));
            }
            let length: usize = headers
                .iter()
                .find(|(k, _)| k == "content-length")
                .map_or(0, |(_, v)| v.parse().unwrap());
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let path = line.split(' ').nth(1).unwrap_or_default().to_owned();
            keeping.lock().unwrap().push(Sent {
                line: line.trim().to_owned(),
                headers,
                body,
            });
            let (status, kind, extra, bytes): (&str, &str, &str, Vec<u8>) = match path.as_str() {
                "/v1/logo" => (
                    "200 OK",
                    "image/png",
                    "content-disposition: attachment; filename=\"logo.png\"\r\n",
                    LOGO.to_vec(),
                ),
                "/v1/gone" => (
                    "404 Not Found",
                    "application/json",
                    "",
                    b"{\"message\": \"no such picture\"}".to_vec(),
                ),
                // A job that is done the third time it is asked about.
                "/v1/jobs/j-1" => {
                    let asked = keeping
                        .lock()
                        .unwrap()
                        .iter()
                        .filter(|s| s.line.starts_with("GET /v1/jobs/j-1"))
                        .count();
                    let status = if asked >= 3 { "done" } else { "working" };
                    (
                        "200 OK",
                        "application/json",
                        "",
                        format!("{{\"id\": \"j-1\", \"status\": \"{status}\", \"asked\": {asked}}}")
                            .into_bytes(),
                    )
                }
                "/v1/jobs/j-2" => (
                    "200 OK",
                    "application/json",
                    "",
                    b"{\"id\": \"j-2\", \"status\": \"working\"}".to_vec(),
                ),
                "/v1/jobs" => ("200 OK", "application/json", "", b"{\"id\": \"j-1\"}".to_vec()),
                "/v1/stuck" => ("200 OK", "application/json", "", b"{\"id\": \"j-2\"}".to_vec()),
                _ => ("200 OK", "application/json", "", b"{\"id\": \"up-1\"}".to_vec()),
            };
            let head = format!(
                "HTTP/1.1 {status}\r\ncontent-type: {kind}\r\n{extra}content-length: {}\r\nconnection: close\r\n\r\n",
                bytes.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&bytes);
        }
    });
    (address, kept)
}

/// A store that keeps files in memory, as the studio keeps them in the log.
#[derive(Debug, Default)]
struct Memory {
    kept: Mutex<HashMap<String, Vec<u8>>>,
}

impl FileStore for Memory {
    fn keep<'a>(
        &'a self,
        bytes: Arc<Vec<u8>>,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>> {
        Box::pin(async move {
            let mut kept = self.kept.lock().unwrap();
            let place = format!("{}.1", kept.len());
            kept.insert(place.clone(), bytes.to_vec());
            Ok(place)
        })
    }

    fn load<'a>(
        &'a self,
        place: &'a str,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<Vec<u8>, String>> + Send + 'a>> {
        Box::pin(async move {
            self.kept
                .lock()
                .unwrap()
                .get(place)
                .cloned()
                .ok_or_else(|| "gone".to_owned())
        })
    }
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
        value: Value::from_json(&json!({ "note": "the new logo" })),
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
name: Pictures
hosts: [127.0.0.1]
base_url: "http://127.0.0.1:{port}/v1"
sign_in:
  - id: {id}
    label: A key
    fields:
      - {{ name: key, label: The key, secret: true }}
    headers: {{ Authorization: "Bearer {{{{ credential.key }}}}" }}
actions:
  get_logo: {{ label: The logo, method: GET, path: /logo, response: file }}
  get_gone: {{ label: A picture that is not there, method: GET, path: /gone, response: file }}
  upload:
    label: Upload a picture
    write: true
    method: POST
    path: /pictures
    body: multipart
    inputs:
      - {{ name: file, label: The picture, kind: record, required: true }}
      - {{ name: note, label: A note }}
      - {{ name: tags, label: Tags, kind: list }}
      - {{ name: left_out, label: Not given }}
    send:
      purpose: avatars
      note: "{{{{ input.note }}}}"
      "tags[]": "{{{{ input.tags }}}}"
      left_out: "{{{{ input.left_out }}}}"
      file: "{{{{ input.file }}}}"
  resize:
    label: Resize a picture
    write: true
    method: POST
    path: /jobs
    then:
      - {{ method: GET, path: "/jobs/{{{{ input.previous.id }}}}", until: "value.status == 'done'", every: 1, tries: 5 }}
  stuck:
    label: A job that never ends
    write: true
    method: POST
    path: /stuck
    then:
      - {{ method: GET, path: "/jobs/{{{{ input.previous.id }}}}", until: "value.status == 'done'", every: 1, tries: 2 }}
  replace:
    label: Replace a picture
    write: true
    method: PUT
    path: /pictures/1
    body: raw
    inputs:
      - {{ name: file, label: The picture, kind: record, required: true }}
    send: "{{{{ input.file }}}}"
"#
    );
    openduct_flow::app_files::add(&text, "uploads_test.yaml").unwrap();
}

const WORKFLOW: &str = "name: pictures\nsteps:\n\
     - name: logo\n  uploads_test: { action: get_logo, credential: pictures }\n\
     - name: up\n  uploads_test: { action: upload, credential: pictures, file: '{{ steps.logo }}', \
       note: '{{ value.note }}', tags: ['a', 'b'] }\n\
     - name: put\n  uploads_test: { action: replace, credential: pictures, file: '{{ steps.logo }}' }\n";

#[test]
fn an_action_keeps_a_file_it_is_answered_and_sends_it_as_a_form_and_as_a_body() {
    let (at, arrived) = server();
    app(&at, "uploads_test");
    let store = Arc::new(Memory::default());
    let key = Credential {
        kind: "uploads_test".to_owned(),
        fields: [("key".to_owned(), "k-1".to_owned())].into(),
    };
    let live = Live::new("127.0.0.1:1", true)
        .unwrap()
        .with_file_store(Arc::clone(&store) as Arc<dyn FileStore>)
        .with_secrets(Arc::new(Kept([("pictures".to_owned(), key)].into())));
    let record = go(WORKFLOW, &live);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());

    // The answer is a file of the run: named and typed as the service said, its bytes kept as they came.
    let logo = result(&record, "logo");
    assert_eq!(
        (logo["name"].clone(), logo["type"].clone(), logo["size"].clone()),
        (json!("logo.png"), json!("image/png"), json!(LOGO.len()))
    );
    assert_eq!(store.kept.lock().unwrap().values().next().unwrap(), LOGO);
    assert_eq!(result(&record, "up"), json!({ "id": "up-1" }));

    let sent = arrived.lock().unwrap().clone();
    // The form: its text parts, a list as a part for each item, nothing for what was not given, and the file with
    // its name, its type and its bytes.
    let form = &sent[1];
    assert_eq!(form.line, "POST /v1/pictures HTTP/1.1");
    assert_eq!(form.header("authorization"), "Bearer k-1");
    let kind = form.header("content-type");
    assert!(kind.starts_with("multipart/form-data; boundary="), "{kind}");
    let parts = multipart::parse(kind, &form.body).unwrap();
    let text = |name: &str| -> Vec<String> {
        parts
            .iter()
            .filter(|p| p.name == name)
            .map(|p| String::from_utf8(p.bytes.clone()).unwrap())
            .collect()
    };
    assert_eq!(text("purpose"), ["avatars"]);
    assert_eq!(text("note"), ["the new logo"]);
    assert_eq!(text("tags[]"), ["a", "b"]);
    assert!(text("left_out").is_empty());
    let file = parts.iter().find(|p| p.name == "file").unwrap();
    assert_eq!(
        (file.file_name.as_deref(), file.media_type.as_deref()),
        (Some("logo.png"), Some("image/png"))
    );
    assert_eq!(file.bytes, LOGO);
    assert_eq!(parts.len(), 5);

    // The file as the whole body, with its own type.
    let put = &sent[2];
    assert_eq!(put.line, "PUT /v1/pictures/1 HTTP/1.1");
    assert_eq!(put.header("content-type"), "image/png");
    assert_eq!(put.body, LOGO);

    // A refusal is read as any answer is: in the service's words, and no file is kept of it.
    let gone = go(
        "name: gone\nsteps:\n- name: none\n  uploads_test: { action: get_gone, credential: pictures }\n",
        &live,
    );
    assert!(
        matches!(&gone.outcome, Outcome::Failed { error, .. } if error.contains("Pictures answered 404: no such picture")),
        "{}",
        gone.to_json()
    );
    assert_eq!(store.kept.lock().unwrap().len(), 1);

    // A test run sends nothing and keeps nothing: it shows the request it would make.
    let test = go(WORKFLOW, &DryRun::default());
    assert_eq!(test.outcome, Outcome::Done, "{}", test.to_json());
    assert_eq!(arrived.lock().unwrap().len(), 4, "nothing more was sent");
}

#[test]
fn an_action_waits_on_a_job_until_it_is_done_and_no_longer_than_it_may() {
    let (at, arrived) = server();
    app(&at, "waits_test");
    let key = Credential {
        kind: "waits_test".to_owned(),
        fields: [("key".to_owned(), "k-1".to_owned())].into(),
    };
    let live = Live::new("127.0.0.1:1", true)
        .unwrap()
        .with_secrets(Arc::new(Kept([("pictures".to_owned(), key)].into())));
    let record = go(
        "name: resize\nsteps:\n- name: job\n  waits_test: { action: resize, credential: pictures }\n",
        &live,
    );
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    // Asked three times, a second apart; the step's result is the answer that said it was done.
    assert_eq!(
        result(&record, "job"),
        json!({ "id": "j-1", "status": "done", "asked": 3 })
    );
    let asks = |job: &str| {
        arrived
            .lock()
            .unwrap()
            .iter()
            .filter(|s| s.line.starts_with(&format!("GET /v1/jobs/{job}")))
            .count()
    };
    assert_eq!(asks("j-1"), 3);
    // A job that is never done fails the step once it has been asked as often as the action may.
    let stuck = go(
        "name: stuck\nsteps:\n- name: job\n  waits_test: { action: stuck, credential: pictures }\n",
        &live,
    );
    assert!(
        matches!(&stuck.outcome, Outcome::Failed { error, .. } if error.contains("was not done after 2 asks")),
        "{}",
        stuck.to_json()
    );
    assert_eq!(asks("j-2"), 2);
}
