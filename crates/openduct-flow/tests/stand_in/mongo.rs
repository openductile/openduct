// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A MongoDB stand-in: OP_MSG over TCP, no sign-in, one collection - `find` (equality, `$gt` on numbers, a sort on one
//! field, a limit), `insert`, `update` (`$set`), `delete`, and `aggregate` as `$match` then `$count`. Enough for the
//! `mongodb` step's tests; what a real server does is MongoDB's own.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use super::bson::{Bson, Document, doc};

#[derive(Debug, Default)]
pub struct Held {
    pub docs: Vec<Document>,
    /// Every command, by its name, in order.
    pub asked: Vec<String>,
}

fn number(b: &Bson) -> Option<f64> {
    match b {
        Bson::Int32(n) => Some(f64::from(*n)),
        Bson::Int64(n) => Some(*n as f64),
        Bson::Double(d) => Some(*d),
        _ => None,
    }
}

/// Equality, and `$gt` on numbers: what these tests ask.
fn matches(d: &Document, filter: &Document) -> bool {
    filter.iter().all(|(k, want)| match want {
        Bson::Document(op) if op.contains_key("$gt") => {
            matches!((d.get(k).and_then(number), op.get("$gt").and_then(number)), (Some(a), Some(b)) if a > b)
        }
        other => d.get(k) == Some(other),
    })
}

fn answer(held: &mut Held, body: &Document) -> Document {
    let name = body.keys().next().unwrap().clone();
    held.asked.push(name.clone());
    match name.as_str() {
        "hello" => doc! { "ok": 1.0, "isWritablePrimary": true, "maxWireVersion": 21 },
        "find" => {
            let filter = body.get_document("filter").unwrap();
            let mut found: Vec<Document> = held.docs.iter().filter(|d| matches(d, filter)).cloned().collect();
            if let Ok(sort) = body.get_document("sort") {
                let (field, way) = sort.iter().next().unwrap();
                found.sort_by(|a, b| {
                    let (x, y) = (a.get(field).and_then(number), b.get(field).and_then(number));
                    let o = x.partial_cmp(&y).unwrap();
                    if number(way) == Some(-1.0) { o.reverse() } else { o }
                });
            }
            let limit = usize::try_from(body.get_i64("limit").unwrap()).unwrap();
            let batch: Vec<Bson> = found.into_iter().take(limit).map(Bson::Document).collect();
            doc! { "ok": 1.0, "cursor": { "id": 0_i64, "ns": "shop.orders", "firstBatch": batch } }
        }
        "insert" => {
            let docs = body.get_array("documents").unwrap();
            for d in docs {
                held.docs.push(d.as_document().unwrap().clone());
            }
            doc! { "ok": 1.0, "n": i32::try_from(docs.len()).unwrap() }
        }
        "update" => {
            let u = body.get_array("updates").unwrap()[0].as_document().unwrap();
            let (q, set) = (
                u.get_document("q").unwrap(),
                u.get_document("u").unwrap().get_document("$set").unwrap(),
            );
            let multi = u.get_bool("multi").unwrap();
            let mut n = 0;
            for d in held.docs.iter_mut().filter(|d| matches(d, q)) {
                for (k, v) in set {
                    d.insert(k.clone(), v.clone());
                }
                n += 1;
                if !multi {
                    break;
                }
            }
            doc! { "ok": 1.0, "n": n, "nModified": n }
        }
        "delete" => {
            let d = body.get_array("deletes").unwrap()[0].as_document().unwrap();
            let (q, limit) = (d.get_document("q").unwrap(), d.get_i32("limit").unwrap());
            let before = held.docs.len();
            let mut gone = 0;
            held.docs.retain(|doc| {
                let go = matches(doc, q) && (limit == 0 || gone < limit);
                gone += i32::from(go);
                !go
            });
            doc! { "ok": 1.0, "n": i32::try_from(before - held.docs.len()).unwrap() }
        }
        "aggregate" => {
            let stages = body.get_array("pipeline").unwrap();
            let filter = stages[0].as_document().unwrap().get_document("$match").unwrap();
            let n = held.docs.iter().filter(|d| matches(d, filter)).count();
            let into = stages[1].as_document().unwrap().get_str("$count").unwrap();
            doc! { "ok": 1.0, "cursor": { "id": 0_i64, "firstBatch": [{ into: i32::try_from(n).unwrap() }] } }
        }
        other => doc! { "ok": 0.0, "errmsg": format!("no such command: {other}"), "code": 59 },
    }
}

fn conversation(mut stream: TcpStream, held: &Arc<Mutex<Held>>) {
    loop {
        let mut head = [0u8; 16];
        if stream.read_exact(&mut head).is_err() {
            return;
        }
        let length = usize::try_from(i32::from_le_bytes(head[0..4].try_into().unwrap())).unwrap();
        let id = i32::from_le_bytes(head[4..8].try_into().unwrap());
        let mut rest = vec![0u8; length - 16];
        stream.read_exact(&mut rest).unwrap();
        let body = Document::from_reader(&rest[5..]).unwrap();
        let out = answer(&mut held.lock().unwrap(), &body).to_vec().unwrap();
        let mut message = Vec::new();
        for n in [i32::try_from(21 + out.len()).unwrap(), 1, id, 2013] {
            message.extend_from_slice(&n.to_le_bytes());
        }
        message.extend_from_slice(&0u32.to_le_bytes());
        message.push(0);
        message.extend_from_slice(&out);
        if stream.write_all(&message).is_err() {
            return;
        }
    }
}

/// A server on this machine holding `docs` in its one collection: its port, and what it holds and was asked.
pub fn start(docs: Vec<Document>) -> (u16, Arc<Mutex<Held>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let held = Arc::new(Mutex::new(Held {
        docs,
        asked: Vec::new(),
    }));
    let kept = Arc::clone(&held);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let held = Arc::clone(&kept);
            std::thread::spawn(move || conversation(stream, &held));
        }
    });
    (port, held)
}
