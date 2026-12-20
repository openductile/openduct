// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A write whose request may have arrived, tried again because its app says its service honours the key the run's
//! request carries - in the header it names - and not when the step sends no key; run as a workflow's own run is,
//! with its key made from the run, against a service on this machine.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use openduct_expr::Value;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::delivery::{Delivery, Failure};
use crate::{Credential, Event, Live, Secrets, Workflow};

/// Each request's path and the key it carried in `X-Request-Key`.
type Took = Arc<Mutex<Vec<(String, Option<String>)>>>;

/// A service that reads each request whole and answers 502.
async fn service() -> (String, Took) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    let took: Took = Arc::default();
    let taking = Arc::clone(&took);
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let taking = Arc::clone(&taking);
            tokio::spawn(async move {
                let mut seen = Vec::new();
                let mut buf = [0u8; 4096];
                while !seen.windows(4).any(|w| w == b"\r\n\r\n") {
                    match stream.read(&mut buf).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => seen.extend_from_slice(buf.get(..n).unwrap_or_default()),
                    }
                }
                let head = String::from_utf8_lossy(&seen).into_owned();
                let path = head.split(' ').nth(1).unwrap_or_default().to_owned();
                let key = head.lines().find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    k.trim()
                        .eq_ignore_ascii_case("x-request-key")
                        .then(|| v.trim().to_owned())
                });
                taking.lock().unwrap().push((path, key));
                let answer = "HTTP/1.1 502 Bad Gateway\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}";
                let _ = stream.write_all(answer.as_bytes()).await;
            });
        }
    });
    (at, took)
}

#[derive(Debug)]
struct Kept(BTreeMap<String, Credential>);

impl Secrets for Kept {
    fn get(&self, name: &str) -> Option<Credential> {
        self.0.get(name).cloned()
    }
}

async fn go(yaml: &str, live: &Live) -> crate::RunRecord {
    let workflow = Workflow::parse(yaml).unwrap();
    let segment = crate::run::pause::Segment::plain(&workflow, live).writing(None, "7-1".to_owned());
    let event = Event {
        value: Value::Null,
        details: Value::Null,
    };
    crate::run::run_with(&workflow, &event, live, segment, Arc::default()).await
}

#[tokio::test]
async fn a_write_is_tried_again_with_the_runs_key_in_the_header_its_service_honours() {
    let (at, took) = service().await;
    let id = "keyed_everywhere";
    let app = r#"
format: 2
app: ID
name: Keyed
hosts: [127.0.0.1]
base_url: "AT"
sign_in:
  - id: ID
    label: A key
    fields: [{ name: key, label: The key, secret: true }]
    headers: { Authorization: "Bearer {{ credential.key }}" }
idempotency_key: { header: X-Request-Key, docs: "https://docs.keyed.example/idempotency" }
actions:
  create: { label: Create, write: true, method: POST, path: /create }
"#
    .replace("AT", &at)
    .replace("ID", id);
    crate::app_files::add(&app, "keyed_everywhere.yaml").unwrap();
    let live = Live::new("127.0.0.1:1", true)
        .unwrap()
        .with_secrets(Arc::new(Kept(BTreeMap::from([(
            "keyed".to_owned(),
            Credential {
                kind: id.to_owned(),
                fields: [("key".to_owned(), "k-1".to_owned())].into(),
            },
        )]))));
    let retry = "retry: { attempts: 3, wait: 10ms }";
    // The app's action.
    let record = go(
        &format!("name: w\nsteps:\n  - name: send\n    {retry}\n    {id}: {{ action: create, credential: keyed }}\n"),
        &live,
    )
    .await;
    let send = &record.steps[0];
    assert_eq!(send.attempts, 3, "{:?}", send.error);
    // Run again later still asks: the service keeps a key only for a while.
    assert_eq!(
        send.failure,
        Some(Failure {
            delivery: Delivery::MayHaveArrived(Some(502)),
            may_send_twice: true
        })
    );
    let keys: Vec<_> = took.lock().unwrap().drain(..).map(|(_, k)| k.unwrap()).collect();
    assert_eq!(keys.len(), 3);
    assert!(
        keys.iter().all(|k| k == &keys[0] && k.starts_with("od-")),
        "{keys:?}"
    );
    // An HTTP step signed in with the app's credential: the same, as the app says it of every request.
    let http = format!(
        "name: w\nsteps:\n  - name: send\n    {retry}\n    http: {{ method: POST, url: \"{at}/raw\", credential: keyed, json: {{ a: 1 }} }}\n"
    );
    let record = go(&http, &live).await;
    assert_eq!(record.steps[0].attempts, 3);
    assert!(
        took.lock()
            .unwrap()
            .drain(..)
            .all(|(p, k)| p == "/raw" && k.is_some())
    );
    // A step that sends no key: a repeat is not safe, and it is not sent again.
    let keyless = http.replace("    http:", "    idempotency_key: false\n    http:");
    let record = go(&keyless, &live).await;
    assert_eq!(record.steps[0].attempts, 1);
    assert_eq!(record.steps[0].failure.map(|f| f.may_send_twice), Some(true));
    assert_eq!(
        took.lock().unwrap().drain(..).collect::<Vec<_>>(),
        [("/raw".to_owned(), None)]
    );
    // The run's to_json says the same.
    assert_eq!(record.to_json()["steps"][0]["may_send_twice"], json!(true));
}
