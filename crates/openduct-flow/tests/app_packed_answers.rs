// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Answers packed with gzip, deflate or br - as a service sends them when asked, and some send them unasked - read
//! by an app's action, an HTTP step and a file action as if they had come plain, from a stand-in service on this
//! machine. An answer packed another way, one whose packing is broken, and one that unpacks past the most an answer
//! may be fail the step, saying which.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Write};
use std::sync::{Arc, Mutex};

use openduct_expr::Value;
use openduct_flow::files::FileStore;
use openduct_flow::{Credential, Event, Live, MAX_ANSWER, Outcome, RunRecord, Secrets, Workflow, run};
use serde_json::{Value as Json, json};

const ANSWER: &str =
    r#"{"items": [{"id": 79990101, "title": "Webhook from the shop arrives twice"}], "has_more": false}"#;
const CSV: &str = "id,title\n1,Webhook from the shop arrives twice\n2,Invoices retyped every morning\n";

fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    e.write_all(bytes).unwrap();
    e.finish().unwrap()
}

fn deflate(bytes: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    e.write_all(bytes).unwrap();
    e.finish().unwrap()
}

fn br(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut w = brotli::CompressorWriter::new(&mut out, 4096, 5, 22);
        w.write_all(bytes).unwrap();
    }
    out
}

/// Each request's path and the Accept-Encoding it was sent with.
type Asked = Arc<Mutex<Vec<(String, Option<String>)>>>;

/// A service that answers each path packed its own way, and keeps what each request asked for.
fn server() -> (String, Asked) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let kept = Arc::new(Mutex::new(Vec::new()));
    let keeping = Arc::clone(&kept);
    // Zeros a little past the most an answer may be, packed into a few kilobytes.
    let bomb = gzip(&vec![0u8; MAX_ANSWER + 4096]);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let mut accepted = None;
            loop {
                let mut h = String::new();
                reader.read_line(&mut h).unwrap();
                if h.trim().is_empty() {
                    break;
                }
                let (k, v) = h.split_once(':').unwrap();
                if k.trim().eq_ignore_ascii_case("accept-encoding") {
                    accepted = Some(v.trim().to_owned());
                }
            }
            let path = line.split(' ').nth(1).unwrap_or_default().to_owned();
            keeping.lock().unwrap().push((path.clone(), accepted));
            let json = "application/json";
            let (kind, encoding, body): (&str, &str, Vec<u8>) = match path.as_str() {
                "/v1/gzip" => (json, "gzip", gzip(ANSWER.as_bytes())),
                "/v1/deflate" => (json, "deflate", deflate(ANSWER.as_bytes())),
                "/v1/br" => (json, "br", br(ANSWER.as_bytes())),
                "/v1/zstd" => (json, "zstd", ANSWER.as_bytes().to_vec()),
                "/v1/corrupt" => (
                    json,
                    "gzip",
                    b"\x1f\x8b\x08\x00 this is not what gzip makes".to_vec(),
                ),
                "/v1/bomb" => (json, "gzip", bomb.clone()),
                "/v1/report.csv" => ("text/csv", "br", br(CSV.as_bytes())),
                "/v1/refused" => (
                    "application/json",
                    "gzip",
                    gzip(br#"{"message": "no such site"}"#),
                ),
                _ => (json, "", ANSWER.as_bytes().to_vec()),
            };
            let status = if path == "/v1/refused" {
                "400 Bad Request"
            } else {
                "200 OK"
            };
            let packed = if encoding.is_empty() {
                String::new()
            } else {
                format!("content-encoding: {encoding}\r\n")
            };
            let head = format!(
                "HTTP/1.1 {status}\r\ncontent-type: {kind}\r\n{packed}content-length: {}\r\nconnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&body);
        }
    });
    (address, kept)
}

/// The app, under an id of the test's own: the apps are one list for every test here, each test its own server.
fn app(at: &str, id: &str) {
    let port = at.rsplit(':').next().unwrap();
    let text = r#"
format: 2
app: ID
name: Packed
hosts: [127.0.0.1]
base_url: "http://127.0.0.1:PORT/v1"
sign_in:
  - id: ID
    label: A key
    fields:
      - { name: key, label: The key, secret: true }
    headers: { Authorization: "Bearer {{ credential.key }}" }
error: "type(value) == map && has(value.message) ? value.message : null"
actions:
  gzip: { label: Gzip, method: GET, path: /gzip }
  deflate: { label: Deflate, method: GET, path: /deflate }
  br: { label: Brotli, method: GET, path: /br }
  zstd: { label: Zstandard, method: GET, path: /zstd }
  corrupt: { label: Broken, method: GET, path: /corrupt }
  bomb: { label: Too large, method: GET, path: /bomb }
  refused: { label: Refused, method: GET, path: /refused }
  plain: { label: Plain, method: GET, path: /plain, headers: { Accept-Encoding: identity } }
  as_sent: { label: As it came, method: GET, path: /gzip, headers: { Accept-Encoding: identity }, response: file }
  report: { label: A report, method: GET, path: /report.csv, response: file }
"#
    .replace("PORT", port)
    .replace("ID", id);
    openduct_flow::app_files::add(&text, &format!("{id}.yaml")).unwrap();
}

#[derive(Debug)]
struct Kept(BTreeMap<String, Credential>);

impl Secrets for Kept {
    fn get(&self, name: &str) -> Option<Credential> {
        self.0.get(name).cloned()
    }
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

fn live(id: &str, store: Option<Arc<Memory>>) -> Live {
    let key = Credential {
        kind: id.to_owned(),
        fields: [("key".to_owned(), "k-1".to_owned())].into(),
    };
    let live = Live::new("127.0.0.1:1", true)
        .unwrap()
        .with_secrets(Arc::new(Kept([("packed".to_owned(), key)].into())));
    match store {
        Some(store) => live.with_file_store(store as Arc<dyn FileStore>),
        None => live,
    }
}

fn go(workflow: &str, live: &Live) -> RunRecord {
    let workflow = Workflow::parse(workflow).unwrap_or_else(|e| panic!("{e}"));
    let event = Event {
        value: Value::from_json(&json!({})),
        details: Value::Null,
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(run(&workflow, &event, live))
}

fn action(id: &str, action: &str) -> String {
    format!("name: packed\nsteps:\n- name: call\n  {id}: {{ action: {action}, credential: packed }}\n")
}

fn result(record: &RunRecord) -> Json {
    serde_json::from_str(&record.steps.last().unwrap().result.to_json()).unwrap()
}

fn failed(record: &RunRecord) -> String {
    match &record.outcome {
        Outcome::Failed { error, .. } => error.clone(),
        other => panic!("{other:?}: {}", record.to_json()),
    }
}

#[test]
fn an_action_reads_an_answer_packed_with_gzip_deflate_or_br_as_if_it_came_plain() {
    let (at, asked) = server();
    let id = "packed_answers";
    app(&at, id);
    let live = live(id, None);
    let plain: Json = serde_json::from_str(ANSWER).unwrap();
    for packing in ["gzip", "deflate", "br"] {
        let record = go(&action(id, packing), &live);
        assert_eq!(record.outcome, Outcome::Done, "{packing}: {}", record.to_json());
        assert_eq!(result(&record), plain, "{packing}");
    }
    // Each was asked for packed the ways OpenDuct unpacks.
    let asked = asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 3);
    assert!(
        asked
            .iter()
            .all(|(_, a)| a.as_deref() == Some("gzip, deflate, br")),
        "{asked:?}"
    );
}

#[test]
fn a_request_that_names_its_own_accept_encoding_is_sent_with_it_and_reads_the_answer_as_it_came() {
    let (at, asked) = server();
    let id = "packed_own_encoding";
    app(&at, id);
    let store = Arc::new(Memory::default());
    let live = live(id, Some(Arc::clone(&store)));
    let record = go(&action(id, "plain"), &live);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    assert_eq!(result(&record), serde_json::from_str::<Json>(ANSWER).unwrap());
    // Packed anyway (as a store sends a file it keeps packed): the bytes as they came, not unpacked.
    let record = go(&action(id, "as_sent"), &live);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    assert_eq!(
        store.kept.lock().unwrap().values().next().unwrap(),
        &gzip(ANSWER.as_bytes())
    );
    let asked = asked.lock().unwrap().clone();
    assert_eq!(
        asked,
        [
            ("/v1/plain".to_owned(), Some("identity".to_owned())),
            ("/v1/gzip".to_owned(), Some("identity".to_owned()))
        ]
    );
}

#[test]
fn an_answer_packed_another_way_broken_or_too_large_once_unpacked_fails_the_step_saying_which() {
    let (at, _) = server();
    let id = "packed_refused";
    app(&at, id);
    let live = live(id, None);
    let e = failed(&go(&action(id, "zstd"), &live));
    assert!(
        e.contains(
            "the answer is packed as \"zstd\", which OpenDuct does not unpack: it reads gzip, deflate and br"
        ),
        "{e}"
    );
    let e = failed(&go(&action(id, "corrupt"), &live));
    assert!(e.contains("the answer's gzip cannot be unpacked"), "{e}");
    let e = failed(&go(&action(id, "bomb"), &live));
    assert!(
        e.contains(&format!(
            "an answer of more than {MAX_ANSWER} bytes once unpacked"
        )),
        "{e}"
    );
    // A refusal that comes packed is read in the service's words.
    let e = failed(&go(&action(id, "refused"), &live));
    assert!(e.contains("no such site"), "{e}");
}

#[test]
fn an_http_step_and_a_file_read_packed_answers_unpacked() {
    let (at, _) = server();
    let id = "packed_http_and_files";
    app(&at, id);
    let store = Arc::new(Memory::default());
    let live = live(id, Some(Arc::clone(&store)));
    // The HTTP step: the body as it was before it was packed, and headers that say it is no longer packed.
    let record = go(
        &format!("name: http\nsteps:\n- name: call\n  http: {{ url: '{at}/v1/br' }}\n"),
        &live,
    );
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    let answer = result(&record);
    assert_eq!(answer["status"], 200);
    assert_eq!(answer["body"], serde_json::from_str::<Json>(ANSWER).unwrap());
    assert!(answer["headers"].get("content-encoding").is_none(), "{answer}");
    assert!(answer["headers"].get("content-length").is_none(), "{answer}");
    // A file the action keeps is the file, not its packed bytes.
    let record = go(&action(id, "report"), &live);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    let file = result(&record);
    assert_eq!(file["name"], "report.csv");
    assert_eq!(file["size"], CSV.len());
    assert_eq!(
        store.kept.lock().unwrap().values().next().unwrap(),
        CSV.as_bytes()
    );
}
