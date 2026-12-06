// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An app that signs in to AWS, run against a stand-in service on this machine that checks each request's Signature
//! Version 4 as AWS does - from what arrived, worked out apart - and refuses one that does not match: so what is sent
//! (the host and its port, the query, the path, the one content type) is what was signed.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::{Arc, Mutex};

use openduct_expr::Value;
use openduct_flow::{Credential, Effects, Event, Live, Outcome, RunRecord, Secrets, Workflow, run};
use ring::{digest, hmac};
use serde_json::{Value as Json, json};

const SECRET: &str = "made/up+secret";

#[derive(Debug, Clone)]
struct Arrived {
    line: String,
    headers: Vec<(String, String)>,
    matched: bool,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// Text percent-encoded as AWS signs it: all but letters, digits and `-_.~` (and `/` when `slash`).
fn aws_encode(text: &str, slash: bool) -> String {
    text.bytes().fold(String::new(), |mut s, b| {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) || (slash && b == b'/') {
            s.push(char::from(b));
        } else {
            let _ = write!(s, "%{b:02X}");
        }
        s
    })
}

fn mac(key: &[u8], data: &str) -> Vec<u8> {
    hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), data.as_bytes())
        .as_ref()
        .to_vec()
}

/// Whether the request that arrived carries the signature its own parts make, with the stand-in's secret.
fn signed_rightly(line: &str, headers: &[(String, String)], body: &[u8]) -> bool {
    let mut parts = line.split(' ');
    let (method, target) = (parts.next().unwrap(), parts.next().unwrap());
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut pairs: Vec<(String, String)> = reqwest::Url::parse(&format!("http://q/?{query}"))
        .unwrap()
        .query_pairs()
        .map(|(k, v)| (aws_encode(&k, false), aws_encode(&v, false)))
        .collect();
    pairs.sort();
    let canonical_query = pairs
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("&");
    let header = |name: &str| -> Vec<&str> {
        headers
            .iter()
            .filter(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
            .collect()
    };
    let Some(authorization) = header("authorization").first().copied() else {
        return false;
    };
    let field = |name: &str| {
        authorization
            .split([' ', ','])
            .find_map(|p| p.strip_prefix(name))
            .unwrap_or_default()
    };
    let (credential, names, given) = (field("Credential="), field("SignedHeaders="), field("Signature="));
    let scope = credential.split_once('/').map_or("", |(_, s)| s);
    let canonical_headers: String = names
        .split(';')
        .map(|n| {
            format!(
                "{n}:{}\n",
                header(n)
                    .join(",")
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
            )
        })
        .collect();
    let canonical = format!(
        "{method}\n{}\n{canonical_query}\n{canonical_headers}\n{names}\n{}",
        aws_encode(path, true),
        hex(digest::digest(&digest::SHA256, body).as_ref())
    );
    let stamp = header("x-amz-date").first().copied().unwrap_or_default();
    let to_sign = format!(
        "AWS4-HMAC-SHA256\n{stamp}\n{scope}\n{}",
        hex(digest::digest(&digest::SHA256, canonical.as_bytes()).as_ref())
    );
    let mut key = format!("AWS4{SECRET}").into_bytes();
    for part in scope.split('/') {
        key = mac(&key, part);
    }
    hex(&mac(&key, &to_sign)) == given
}

fn server() -> (String, Arc<Mutex<Vec<Arrived>>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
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
            let line = line.trim().to_owned();
            let matched = signed_rightly(&line, &headers, &body);
            keeping.lock().unwrap().push(Arrived {
                line,
                headers,
                matched,
            });
            let (status, answer) = if matched {
                (
                    "200 OK",
                    r#"{"Table": {"TableName": "Orders", "TableStatus": "ACTIVE"}}"#,
                )
            } else {
                (
                    "403 Forbidden",
                    r#"{"__type": "InvalidSignatureException", "message": "The request signature we calculated does not match the signature you provided."}"#,
                )
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\ncontent-type: application/x-amz-json-1.0\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                answer.len()
            );
        }
    });
    (port, kept)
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
        value: Value::from_json(&json!({})),
        details: Value::Null,
    };
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
        .block_on(run(&workflow, &event, effects))
}

#[test]
fn a_request_signed_for_aws_arrives_as_it_was_signed() {
    let (port, arrived) = server();
    let app = format!(
        r#"
app: aws_wire_test
name: A stand-in AWS service
hosts: [127.0.0.1]
base_url: "http://127.0.0.1:{port}"
sign_in:
  - id: aws_wire_test
    label: An access key
    fields:
      - {{ name: access_key_id, label: Access key ID }}
      - {{ name: secret_access_key, label: Secret access key, secret: true }}
      - {{ name: session_token, label: Session token, secret: true, optional: true }}
      - {{ name: region, label: Region }}
    aws:
      service: dynamodb
      region: "{{{{ credential.region }}}}"
      access_key: "{{{{ credential.access_key_id }}}}"
      secret: "{{{{ credential.secret_access_key }}}}"
      session_token: "{{{{ credential.session_token }}}}"
actions:
  describe:
    label: Describe a table
    method: POST
    path: "/tables/{{{{ input.name }}}}"
    headers: {{ Content-Type: application/x-amz-json-1.0, X-Amz-Target: DynamoDB_20120810.DescribeTable }}
    inputs:
      - {{ name: name, label: The table's name, required: true }}
    query: {{ Limit: "2", Exclusive Start: "x~y", Note: "a+b c" }}
    send: {{ TableName: "{{{{ input.name }}}}" }}
"#
    );
    openduct_flow::app_files::add(&app, "aws_wire_test.yaml").unwrap();
    let keys = |token: Option<&str>| {
        let mut fields: BTreeMap<String, String> = [
            ("access_key_id", "AKIDMADEUP"),
            ("secret_access_key", SECRET),
            ("region", "eu-west-1"),
        ]
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
        if let Some(t) = token {
            fields.insert("session_token".to_owned(), t.to_owned());
        }
        Credential {
            kind: "aws_wire_test".to_owned(),
            fields,
        }
    };
    let mut wrong = keys(None);
    wrong
        .fields
        .insert("secret_access_key".to_owned(), "another secret".to_owned());
    let live = Live::new("127.0.0.1:1", true)
        .unwrap()
        .with_secrets(Arc::new(Kept(
            [
                ("keys".to_owned(), keys(None)),
                ("temporary".to_owned(), keys(Some("made-up-session-token"))),
                ("wrong".to_owned(), wrong),
            ]
            .into(),
        )));
    let step = |credential: &str| {
        format!(
            "name: tables\nsteps:\n- name: table\n  aws_wire_test: {{ action: describe, credential: {credential}, name: a b }}\n"
        )
    };
    for credential in ["keys", "temporary"] {
        let record = go(&step(credential), &live);
        assert_eq!(
            record.outcome,
            Outcome::Done,
            "{credential}: {}",
            record.to_json()
        );
        let result: Json = serde_json::from_str(&record.steps[0].result.to_json()).unwrap();
        assert_eq!(result["Table"]["TableStatus"], "ACTIVE");
    }
    let sent = arrived.lock().unwrap().clone();
    assert_eq!(sent.len(), 2, "{sent:?}");
    for s in &sent {
        assert!(s.matched, "{s:?}");
        assert!(
            s.line
                .starts_with("POST /tables/a%20b?Exclusive%20Start=x~y&Limit=2&Note=a%2Bb%20c "),
            "{s:?}"
        );
        // One content type: the app's, which was signed.
        let kinds: Vec<&str> = s
            .headers
            .iter()
            .filter(|(k, _)| k == "content-type")
            .map(|(_, v)| v.as_str())
            .collect();
        assert_eq!(kinds, ["application/x-amz-json-1.0"]);
        assert!(!format!("{s:?}").contains(SECRET));
    }
    assert!(
        sent[1]
            .headers
            .iter()
            .any(|(k, v)| k == "x-amz-security-token" && v == "made-up-session-token")
    );

    // Another secret's signature is refused, in the service's words.
    let record = go(&step("wrong"), &live);
    assert!(
        matches!(record.outcome, Outcome::Failed { .. }),
        "{}",
        record.to_json()
    );
    assert!(
        record
            .to_json()
            .to_string()
            .contains("does not match the signature you provided"),
        "{}",
        record.to_json()
    );
}
