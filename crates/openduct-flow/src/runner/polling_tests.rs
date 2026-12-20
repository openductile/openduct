// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A test on the newest item, as a workflow asks for it: Gmail's own trigger asked through effects that stand in for
//! Gmail, so nothing here calls a real service.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;

use openduct_expr::Value;
use serde_json::{Value as Json, json};

use super::{Newest, newest};
use crate::apps::Credential;
use crate::model::Workflow;
use crate::run::{Effects, HttpRequest};

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

/// A stand-in for Gmail: it lists `messages` (newest first) and reads each in full; every request is kept, and a
/// write to a topic is kept too, so a test can say none was made.
struct Gmail {
    messages: Vec<Json>,
    kind: &'static str,
    asked: Mutex<Vec<String>>,
    wrote: Mutex<Vec<String>>,
}

impl Gmail {
    fn with(messages: Vec<Json>) -> Self {
        Self {
            messages,
            kind: "gmail",
            asked: Mutex::new(Vec::new()),
            wrote: Mutex::new(Vec::new()),
        }
    }
}

impl Effects for Gmail {
    fn http<'a>(&'a self, r: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            assert!(r.read, "a test on the newest only reads: {} {}", r.method, r.url);
            self.asked.lock().unwrap().push(format!("{} {}", r.method, r.url));
            let listed = "https://gmail.googleapis.com/gmail/v1/users/me/messages";
            let body = if r.url == listed {
                let ids: Vec<Json> = self.messages.iter().map(|m| json!({ "id": m["id"] })).collect();
                // The next page is never asked for: the newest page is enough.
                json!({ "messages": ids, "nextPageToken": "p2" })
            } else {
                let id = r.url.rsplit('/').next().unwrap_or_default();
                self.messages
                    .iter()
                    .find(|m| m["id"] == id)
                    .cloned()
                    .unwrap_or(Json::Null)
            };
            Ok(Value::from_json(
                &json!({ "status": 200, "headers": {}, "body": body }),
            ))
        })
    }

    fn write<'a>(&'a self, topic: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async move {
            self.wrote.lock().unwrap().push(topic.to_owned());
            Ok(Value::Null)
        })
    }

    fn credential(&self, name: &str) -> Result<Credential, String> {
        if name != "mail" {
            return Err(format!("there is no credential called {name:?}"));
        }
        Ok(Credential {
            kind: self.kind.to_owned(),
            fields: BTreeMap::from([("access_token".to_owned(), "ya29.test".to_owned())]),
        })
    }

    fn file<'a>(&'a self, path: &'a str) -> Pending<'a> {
        Box::pin(async move { Err(format!("no file {path}")) })
    }
}

fn mail(id: &str, subject: &str) -> Json {
    json!({
        "id": id, "threadId": format!("t-{id}"), "labelIds": ["INBOX"], "snippet": "Your order has shipped",
        "payload": { "headers": [
            { "name": "From", "value": "shop@example.com" },
            { "name": "Subject", "value": subject },
        ] },
    })
}

fn started_by_gmail() -> Workflow {
    Workflow::parse(
        "name: Mail\ntrigger:\n  gmail: { when: new_email, credential: mail, q: \"in:inbox\", every: 1m }\nsteps:\n  \
         - { name: read, gmail: { action: read_email_text, credential: mail, message_id: \"{{ id }}\" } }\n",
    )
    .unwrap()
}

#[tokio::test]
async fn the_newest_email_is_read_in_full_and_shaped_as_a_poll_shapes_it() {
    let gmail = Gmail::with(vec![mail("m3", "Shipped"), mail("m2", "Ordered")]);
    let Newest::Found { value, details } = newest(&started_by_gmail(), None, &gmail).await.unwrap() else {
        panic!("the newest email was not found")
    };
    // One list, the newest page only, and the newest email read in full: nothing else asked, nothing written.
    assert_eq!(
        *gmail.asked.lock().unwrap(),
        [
            "GET https://gmail.googleapis.com/gmail/v1/users/me/messages",
            "GET https://gmail.googleapis.com/gmail/v1/users/me/messages/m3",
        ]
    );
    assert!(gmail.wrote.lock().unwrap().is_empty());
    // As the trigger's `event` shapes it: what a live run of the workflow is given.
    assert_eq!(
        (
            &value["id"],
            &value["thread_id"],
            &value["from"],
            &value["subject"]
        ),
        (
            &json!("m3"),
            &json!("t-m3"),
            &json!("shop@example.com"),
            &json!("Shipped")
        )
    );
    assert_eq!(value["message"]["snippet"], "Your order has shipped");
    assert_eq!(
        (
            &details["trigger"],
            &details["app"],
            &details["when"],
            &details["id"]
        ),
        (&json!("app"), &json!("gmail"), &json!("new_email"), &json!("m3"))
    );
}

#[tokio::test]
async fn an_empty_list_finds_nothing_and_another_trigger_is_not_polled() {
    let empty = Gmail::with(Vec::new());
    assert_eq!(
        newest(&started_by_gmail(), None, &empty).await,
        Ok(Newest::Nothing)
    );
    assert_eq!(empty.asked.lock().unwrap().len(), 1, "nothing to read in full");

    let untouched = Gmail::with(vec![mail("m1", "Hello")]);
    for trigger in [
        "manual",
        "{ schedule: { every: 1h } }",
        "{ telegram: { when: message, credential: mail } }",
    ] {
        let other = Workflow::parse(&format!("name: Other\ntrigger: {trigger}\n")).unwrap();
        assert_eq!(
            newest(&other, None, &untouched).await,
            Ok(Newest::NotPolled),
            "{trigger}"
        );
    }
    assert!(untouched.asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_credential_of_another_app_is_refused_before_anything_is_asked() {
    let mut gmail = Gmail::with(vec![mail("m1", "Hello")]);
    gmail.kind = "slack";
    let refused = newest(&started_by_gmail(), None, &gmail).await.unwrap_err();
    assert!(
        refused.starts_with("mail is a slack credential: Gmail takes gmail"),
        "{refused}"
    );
    assert!(gmail.asked.lock().unwrap().is_empty());
}

/// A workflow started by a trigger written `trigger` (YAML), with one step.
fn started_by(trigger: &str) -> Workflow {
    Workflow::parse(&format!(
        "name: Mail\ntrigger:\n  {trigger}\nsteps:\n  - {{ name: note, set: {{ seen: \"{{{{ id }}}}\" }} }}\n"
    ))
    .unwrap()
}

#[test]
fn a_trigger_looks_elsewhere_when_its_search_or_account_changes_not_its_pace() {
    use super::watching;
    let at = |t: &str| watching(&started_by(t).triggers[0].trigger);
    let inbox = at("gmail: { when: new_email, credential: mail, q: \"in:inbox\", every: 1m }");
    assert_eq!(inbox.len(), 64, "a hash");
    assert_eq!(inbox, watching(&started_by_gmail().triggers[0].trigger));
    // How often it asks, and how many it takes, change nothing of what it looks at.
    assert_eq!(
        inbox,
        at("gmail: { when: new_email, credential: mail, q: \"in:inbox\", every: 5m }")
    );
    assert_eq!(
        inbox,
        at("gmail: { when: new_email, credential: mail, q: \"in:inbox\", every: 1m, max_items: 5 }")
    );
    // Another search, or another account, is looking elsewhere.
    assert_ne!(
        inbox,
        at("gmail: { when: new_email, credential: mail, q: \"label:test\", every: 1m }")
    );
    assert_ne!(
        inbox,
        at("gmail: { when: new_email, credential: other, q: \"in:inbox\", every: 1m }")
    );
    // A feed by its address, not by how often it is read.
    let feed = at("feed: { url: \"https://news.example/rss\", every: 10m }");
    assert_eq!(feed, at("feed: { url: \"https://news.example/rss\", every: 1h }"));
    assert_ne!(
        feed,
        at("feed: { url: \"https://other.example/rss\", every: 10m }")
    );
    // A trigger that is not polled looks at nothing.
    assert_eq!(watching(&started_by("manual: {}").triggers[0].trigger), "");
}

#[test]
fn what_was_seen_elsewhere_makes_the_next_poll_a_first_one_at_the_same_time() {
    use super::seen_for;
    use crate::app_files::poll::Seen;
    let seen = Seen {
        cursor: json!({ "pageToken": "p2" }),
        items: vec![("m1".to_owned(), String::new()), ("m2".to_owned(), String::new())],
        slot: 1_000,
        failing: None,
        pending: false,
        watching: "inbox".to_owned(),
    };
    // Looking at the same: all of it counts.
    assert_eq!(seen_for(Some(seen.clone()), "inbox"), Some(seen.clone()));
    // Looking elsewhere: nothing seen, a first poll to come, and the time already polled for kept.
    let again = seen_for(Some(seen.clone()), "label").unwrap();
    assert!(again.pending && again.items.is_empty() && again.cursor.is_null() && again.failing.is_none());
    assert_eq!((again.slot, again.watching.as_str()), (1_000, "label"));
    // A record kept before polls said what they looked at counts as looking at the same: an upgrade starts no trigger
    // again from now.
    let older = Seen {
        watching: String::new(),
        ..seen
    };
    assert_eq!(seen_for(Some(older.clone()), "label"), Some(older));
    assert_eq!(seen_for(None, "label"), None);
}

#[test]
fn the_record_of_what_was_seen_says_what_the_trigger_looked_at() {
    use crate::app_files::poll::Seen;
    let record = super::seen_record(&Seen::default(), None, "label");
    let kept: Json = serde_json::from_slice(record.value.as_deref().unwrap()).unwrap();
    assert_eq!(kept["seen"]["watching"], "label");
    let read: Seen = serde_json::from_value(kept["seen"].clone()).unwrap();
    assert_eq!(read.watching, "label");
    // An older record, with no such field, reads as "".
    let older: Seen = serde_json::from_value(json!({ "cursor": null, "items": [], "slot": 5 })).unwrap();
    assert_eq!(older.watching, "");
}

#[test]
fn each_of_several_triggers_keeps_what_its_polls_saw_under_its_own_name() {
    use crate::app_files::poll::Seen;
    let one = super::seen_record(&Seen::default(), None, "label");
    let named = super::seen_record(&Seen::default(), Some("mail"), "label");
    assert_eq!(
        one.key.as_deref(),
        Some(&b"poll/seen"[..]),
        "a workflow's one trigger: as always"
    );
    assert_eq!(named.key.as_deref(), Some(&b"poll/seen/mail"[..]));
    let record = |key: &'static [u8]| kafka_protocol::records::Record {
        transactional: false,
        control: false,
        delete_horizon: false,
        partition_leader_epoch: 0,
        producer_id: -1,
        producer_epoch: -1,
        timestamp_type: kafka_protocol::records::TimestampType::Creation,
        offset: 0,
        sequence: 0,
        timestamp: 0,
        key: Some(bytes::Bytes::from_static(key)),
        value: None,
        headers: Default::default(),
    };
    assert!(super::is_seen(&record(b"poll/seen")));
    assert!(super::is_seen(&record(b"poll/seen/mail")));
    assert!(
        !super::is_seen(&record(b"poll/seenery")),
        "only the key, or the key and a name"
    );
    assert!(!super::is_seen(&record(b"schedule/1000")));
}
