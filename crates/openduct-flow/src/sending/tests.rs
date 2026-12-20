// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::time::Duration;

use serde_json::{Value as Json, json};

use super::events::{add, from_event, listed_of, remove};
use super::ledger::{Found, Outcome, Taker, judge, settle, take};
use super::via::{Message, Provider};
use super::*;

fn taker(me: &str) -> Taker {
    Taker {
        key: digest("ws", "once:verify:u-1"),
        me: me.to_owned(),
        run: "r-1".to_owned(),
        step: "verify".to_owned(),
        provider: "postmark".to_owned(),
        keep_for: ONCE_FOR,
    }
}

fn sent(message_id: &str) -> Outcome {
    Outcome::Sent {
        message_id: Some(message_id.to_owned()),
        to: vec![address_digest("ws", "ann@example.com")],
    }
}

#[tokio::test]
async fn once_skips_a_recorded_send_and_answers_what_was_recorded() {
    let sends = MemorySends::new("ws");
    let first = taker("run-1/verify");
    assert_eq!(take(&sends, &first).await.unwrap(), Found::Taken);
    settle(&sends, &first.key, &first.me, ONCE_FOR, sent("pm-1"))
        .await
        .unwrap();
    // Another run with the same key: sent before, nothing to send.
    let Found::Sent(entry) = take(&sends, &taker("run-2/verify")).await.unwrap() else {
        panic!("sent before");
    };
    assert_eq!(entry.state, State::Sent);
    assert_eq!(entry.message_id.as_deref(), Some("pm-1"));
    assert_eq!(entry.run, "r-1");
    assert_eq!(entry.to, vec![address_digest("ws", "Ann <ANN@example.com>")]);
    // Digests only: no key or address as written.
    let kept = serde_json::to_string(&entry).unwrap();
    assert!(!kept.contains("verify:u-1") && !kept.contains("ann@"), "{kept}");
}

#[tokio::test]
async fn a_key_not_sent_is_let_go_and_a_key_past_its_time_is_forgotten() {
    let sends = MemorySends::new("ws");
    let t = taker("run-1/verify");
    assert_eq!(take(&sends, &t).await.unwrap(), Found::Taken);
    settle(&sends, &t.key, &t.me, ONCE_FOR, Outcome::NotSent)
        .await
        .unwrap();
    assert_eq!(take(&sends, &taker("run-2/verify")).await.unwrap(), Found::Taken);
    let mut old = Entry {
        key: t.key.clone(),
        state: State::Sent,
        by: "run-0".to_owned(),
        run: String::new(),
        step: String::new(),
        provider: "smtp".to_owned(),
        message_id: None,
        to: Vec::new(),
        at: 1,
        until: 10,
        keyed_until: 0,
        asked: Vec::new(),
    };
    assert_eq!(judge(Some(&old), "me", 11), Found::Taken, "forgotten");
    old.until = 100;
    assert!(matches!(judge(Some(&old), "me", 11), Found::Sent(_)));
}

#[tokio::test]
async fn an_unclear_outcome_asks_a_person_and_their_run_again_sends_it() {
    let sends = MemorySends::new("ws");
    let first = taker("run-1/verify");
    assert_eq!(take(&sends, &first).await.unwrap(), Found::Taken);
    // SMTP or Postmark: handed over, never confirmed, no key kept.
    settle(
        &sends,
        &first.key,
        &first.me,
        ONCE_FOR,
        Outcome::Uncertain { keyed_for: None },
    )
    .await
    .unwrap();
    // Another run with the same key is not sent: a person decides.
    let other = taker("run-2/verify");
    let Found::Uncertain(entry) = take(&sends, &other).await.unwrap() else {
        panic!("uncertain");
    };
    assert_eq!(entry.state, State::Uncertain);
    // Each one asked: its Run again, which a person confirms, sends it.
    assert_eq!(take(&sends, &first).await.unwrap(), Found::Taken);
    settle(&sends, &first.key, &first.me, ONCE_FOR, sent("pm-2"))
        .await
        .unwrap();
    assert!(matches!(take(&sends, &other).await.unwrap(), Found::Sent(_)));
}

#[tokio::test]
async fn an_unclear_outcome_with_a_provider_that_keeps_the_key_is_sent_again_with_it() {
    let sends = MemorySends::new("ws");
    let first = taker("run-1/verify");
    assert_eq!(take(&sends, &first).await.unwrap(), Found::Taken);
    let kept = Provider::Resend.keeps_key();
    assert!(kept.is_some() && Provider::Postmark.keeps_key().is_none());
    settle(
        &sends,
        &first.key,
        &first.me,
        ONCE_FOR,
        Outcome::Uncertain { keyed_for: kept },
    )
    .await
    .unwrap();
    // The step's next try, and any run with the key, send it again with the same key: Resend does it once.
    assert_eq!(take(&sends, &taker("run-2/verify")).await.unwrap(), Found::Taken);
}

#[tokio::test]
async fn a_key_being_sent_by_another_run_is_waited_for() {
    let sends = std::sync::Arc::new(MemorySends::new("ws"));
    let first = taker("run-1/verify");
    assert_eq!(take(sends.as_ref(), &first).await.unwrap(), Found::Taken);
    let waiting = {
        let sends = std::sync::Arc::clone(&sends);
        tokio::spawn(async move { take(sends.as_ref(), &taker("run-2/verify")).await })
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    settle(sends.as_ref(), &first.key, &first.me, ONCE_FOR, sent("pm-3"))
        .await
        .unwrap();
    assert!(matches!(waiting.await.unwrap().unwrap(), Found::Sent(_)));
    // A sender that stopped half way, long ago: it may have been sent.
    let mut stopped = Entry {
        key: "k".to_owned(),
        state: State::Sending,
        by: "gone".to_owned(),
        run: String::new(),
        step: String::new(),
        provider: "smtp".to_owned(),
        message_id: None,
        to: Vec::new(),
        at: 0,
        until: i64::MAX,
        keyed_until: 0,
        asked: Vec::new(),
    };
    assert!(matches!(
        judge(Some(&stopped), "me", 11 * 60 * 1000),
        Found::Uncertain(_)
    ));
    stopped.asked.push("me".to_owned());
    assert_eq!(judge(Some(&stopped), "me", 11 * 60 * 1000), Found::Taken);
}

#[tokio::test]
async fn suppression_blocks_a_hard_bounced_address_and_lets_others_through() {
    let sends = MemorySends::new("ws");
    let event = json!({ "event": "bounced", "to": "Bo <bo@example.com>", "provider": "postmark",
                        "message_id": "m-1", "reason": "HardBounce", "at": "2026-12-14T10:00:00Z" });
    let answer = from_event(&sends, &event, 3).await.unwrap();
    assert_eq!(answer["addresses"][0]["listed"], true);
    assert_eq!(answer["addresses"][0]["reason"], "hard_bounce");
    let listed = listed_of(
        &sends,
        &["ann@example.com".to_owned(), "BO@example.com".to_owned()],
    )
    .await
    .unwrap();
    assert_eq!(listed, vec![("BO@example.com".to_owned(), Reason::HardBounce)]);
    // A delivery does not take a hard bounce off; a person does.
    from_event(
        &sends,
        &json!({ "event": "delivered", "to": "bo@example.com" }),
        3,
    )
    .await
    .unwrap();
    assert_eq!(
        listed_of(&sends, &["bo@example.com".to_owned()])
            .await
            .unwrap()
            .len(),
        1
    );
    remove(&sends, "bo@example.com").await.unwrap();
    assert!(
        listed_of(&sends, &["bo@example.com".to_owned()])
            .await
            .unwrap()
            .is_empty()
    );
    // By hand, with a reason, its first reason kept.
    add(&sends, "cy@example.com", Reason::Manual, "manual")
        .await
        .unwrap();
    let again = add(&sends, "cy@example.com", Reason::Complaint, "postmark")
        .await
        .unwrap();
    assert_eq!(again.reason, Some(Reason::Manual));
}

#[tokio::test]
async fn soft_bounces_are_suppressed_after_n_in_a_row() {
    let sends = MemorySends::new("ws");
    let soft = json!({ "event": "soft_bounced", "to": ["dee@example.com"], "provider": "resend" });
    let delivered = json!({ "event": "delivered", "to": "dee@example.com" });
    let to = ["dee@example.com".to_owned()];
    from_event(&sends, &soft, 3).await.unwrap();
    from_event(&sends, &soft, 3).await.unwrap();
    assert!(
        listed_of(&sends, &to).await.unwrap().is_empty(),
        "two are not enough"
    );
    // A delivery between them: the count starts again.
    from_event(&sends, &delivered, 3).await.unwrap();
    for _ in 0..2 {
        from_event(&sends, &soft, 3).await.unwrap();
    }
    assert!(listed_of(&sends, &to).await.unwrap().is_empty());
    let third = from_event(&sends, &soft, 3).await.unwrap();
    assert_eq!(third["addresses"][0]["soft_bounces"], 3);
    assert_eq!(
        listed_of(&sends, &to).await.unwrap(),
        vec![(to[0].clone(), Reason::SoftBounces)]
    );
    // An event of another kind, or with no address, is refused.
    assert!(
        from_event(&sends, &json!({ "event": "lost", "to": "x@example.com" }), 3)
            .await
            .is_err()
    );
    assert!(
        from_event(&sends, &json!({ "event": "bounced" }), 3)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn the_list_keeps_no_address_where_the_installation_keeps_no_values() {
    crate::keep_values::on_this_thread(crate::keep_values::KeepValues::None);
    let sends = MemorySends::new("ws");
    let listed = add(&sends, "eve@example.com", Reason::Complaint, "postmark")
        .await
        .unwrap();
    assert_eq!(listed.address, None);
    assert_eq!(listed.digest, address_digest("ws", "eve@example.com"));
    crate::keep_values::on_this_thread(crate::keep_values::KeepValues::All);
    let other = MemorySends::new("ws");
    let listed = add(&other, "eve@example.com", Reason::Complaint, "postmark")
        .await
        .unwrap();
    assert_eq!(listed.address.as_deref(), Some("eve@example.com"));
    assert_ne!(
        address_digest("ws", "eve@example.com"),
        address_digest("other", "eve@example.com")
    );
}

fn message() -> Message {
    Message {
        from: Some("Shop <hello@mail.example.com>".to_owned()),
        to: vec!["ann@example.com".to_owned(), "bo@example.com".to_owned()],
        cc: vec!["cy@example.com".to_owned()],
        reply_to: Some("help@example.com".to_owned()),
        subject: "Your code".to_owned(),
        text: Some("It is 123456.".to_owned()),
        html: Some("<p>It is 123456.</p>".to_owned()),
        attachments: vec![crate::files::FileData {
            name: "a.txt".to_owned(),
            media_type: "text/plain".to_owned(),
            bytes: std::sync::Arc::new(b"hi".to_vec()),
        }],
        tags: [("kind".to_owned(), json!("verify"))].into_iter().collect(),
        ..Message::default()
    }
}

#[test]
fn the_via_mapping_gives_each_provider_its_actions_inputs() {
    let m = message();
    let postmark = Provider::Postmark
        .inputs(&Message {
            stream: Some("outbound".to_owned()),
            ..m.clone()
        })
        .unwrap();
    assert_eq!(Provider::Postmark.action(false), "send_email");
    assert_eq!(postmark["to"], "ann@example.com, bo@example.com");
    assert_eq!(postmark["message_stream"], "outbound");
    assert_eq!(postmark["metadata"], json!({ "kind": "verify" }));
    assert_eq!(
        postmark["attachments"],
        json!([{ "Name": "a.txt", "Content": "aGk=", "ContentType": "text/plain" }])
    );
    let resend = Provider::Resend.inputs(&m).unwrap();
    assert_eq!(Provider::Resend.action(false), "create_email");
    assert_eq!(resend["to"], json!(["ann@example.com", "bo@example.com"]));
    assert_eq!(resend["cc"], json!(["cy@example.com"]));
    assert_eq!(resend["tags"], json!([{ "name": "kind", "value": "verify" }]));
    assert_eq!(resend["attachments"][0]["filename"], "a.txt");
    let ses = Provider::Ses
        .inputs(&Message {
            stream: Some("alerts".to_owned()),
            ..m.clone()
        })
        .unwrap();
    assert_eq!(Provider::Ses.app(), "amazon_ses");
    assert_eq!(ses["configuration_set"], "alerts");
    assert_eq!(ses["tags"], json!([{ "Name": "kind", "Value": "verify" }]));
    assert_eq!(ses["attachments"][0]["RawContent"], "aGk=");
    let sendgrid = Provider::Sendgrid.inputs(&m).unwrap();
    assert_eq!(sendgrid["custom_args"], json!({ "kind": "verify" }));
    assert_eq!(sendgrid["attachments"][0]["type"], "text/plain");
    let mailgun = Provider::Mailgun
        .inputs(&Message {
            attachments: Vec::new(),
            ..m.clone()
        })
        .unwrap();
    assert_eq!(mailgun["tag"], "verify");
    assert!(Provider::Mailgun.inputs(&m).unwrap_err().contains("attachments"));
    let brevo = Provider::Brevo.inputs(&m).unwrap();
    assert_eq!(
        (brevo["sender_email"].clone(), brevo["sender_name"].clone()),
        (json!("hello@mail.example.com"), json!("Shop"))
    );
    assert_eq!(brevo["tags"], "kind:verify");
    let mailjet = Provider::Mailjet
        .inputs(&Message {
            tags: Map::new(),
            ..m.clone()
        })
        .unwrap();
    assert_eq!(mailjet["from_email"], "hello@mail.example.com");
    assert_eq!(sendgrid["from"], "hello@mail.example.com");
    assert_eq!(mailjet["attachments"][0]["Base64Content"], "aGk=");
    // A provider's template, with its values.
    let templated = Message {
        template: Some("welcome".to_owned()),
        values: Some(json!({ "name": "Ann" })),
        text: None,
        html: None,
        ..m.clone()
    };
    let pm = Provider::Postmark.inputs(&templated).unwrap();
    assert_eq!(Provider::Postmark.action(true), "send_with_template");
    assert_eq!(
        (pm["template_alias"].clone(), pm["model"].clone()),
        (json!("welcome"), json!({ "name": "Ann" }))
    );
    assert_eq!(
        Provider::Resend.inputs(&templated).unwrap()["template"],
        json!({ "id": "welcome", "variables": { "name": "Ann" } })
    );
    assert_eq!(
        Provider::Ses.inputs(&templated).unwrap()["template_data"],
        "{\"name\":\"Ann\"}"
    );
    assert!(
        Provider::Brevo
            .inputs(&templated)
            .unwrap_err()
            .contains("numbers")
    );
    let numbered = Message {
        template: Some("12".to_owned()),
        ..templated
    };
    assert_eq!(Provider::Brevo.inputs(&numbered).unwrap()["template_id"], 12);
    assert_eq!(Provider::Postmark.inputs(&numbered).unwrap()["template_id"], 12);
    // Who it is from is the step's.
    assert!(
        Provider::Resend
            .inputs(&Message { from: None, ..m })
            .unwrap_err()
            .contains("from")
    );
}

#[test]
fn the_message_id_is_read_from_each_providers_answer() {
    assert_eq!(
        Provider::Postmark
            .message_id(&json!({ "MessageID": "pm-1" }))
            .as_deref(),
        Some("pm-1")
    );
    assert_eq!(
        Provider::Resend.message_id(&json!({ "id": "re-1" })).as_deref(),
        Some("re-1")
    );
    assert_eq!(
        Provider::Ses
            .message_id(&json!({ "MessageId": "ses-1" }))
            .as_deref(),
        Some("ses-1")
    );
    assert_eq!(
        Provider::Brevo
            .message_id(&json!({ "messageId": "<b@x>" }))
            .as_deref(),
        Some("<b@x>")
    );
    assert_eq!(
        Provider::Mailjet
            .message_id(&json!({ "To": [{ "MessageUUID": "u-1", "MessageID": 5 }] }))
            .as_deref(),
        Some("u-1")
    );
    assert_eq!(Provider::Sendgrid.message_id(&json!({ "sent": true })), None);
}

fn read_settings(body: Json) -> Result<Settings, String> {
    let readers = Readers {
        template: |v: &Json, at: &str| {
            Template::read(
                v.as_str().ok_or(format!("{at}: text"))?,
                "cel",
                crate::template::Format::Expressions,
            )
        },
        tree: |v: &Json, _: &str| Ok(Tree::Literal(v.clone())),
    };
    read(body.as_object().unwrap(), "steps[0].email", true, &readers)
}

#[test]
fn a_steps_settings_say_what_its_provider_takes() {
    let s = read_settings(json!({ "via": "postmark", "once": "verify:1", "stream": "outbound" })).unwrap();
    assert_eq!(s.via, Some(Provider::Postmark));
    assert_eq!(s.once_for, ONCE_FOR);
    assert!(
        read_settings(json!({ "via": "resend", "stream": "x" }))
            .unwrap_err()
            .contains("no streams")
    );
    assert!(
        read_settings(json!({ "stream": "x" }))
            .unwrap_err()
            .contains("a provider's")
    );
    assert!(
        read_settings(json!({ "via": "pigeon" }))
            .unwrap_err()
            .contains("postmark")
    );
    assert!(
        read_settings(json!({ "once_for": "2d" }))
            .unwrap_err()
            .contains("goes with once")
    );
    assert!(read_settings(json!({ "once": "k", "once_for": "500d" })).is_err());
    assert_eq!(
        read_settings(json!({ "once": "k", "once_for": "2d" }))
            .unwrap()
            .once_for,
        Duration::from_secs(2 * 24 * 3600)
    );
    assert_eq!(
        read_settings(json!({ "on_suppressed": "fail" }))
            .unwrap()
            .on_suppressed,
        OnSuppressed::Fail
    );
    assert!(read_settings(json!({ "via": "smtp", "values": { "a": 1 } })).is_err());
}

#[test]
fn a_sending_domain_is_said_in_plain_words() {
    use super::domain::{Found, is_domain, judge};
    let good = Found {
        spf: vec![
            "v=spf1 include:spf.mtasv.net ~all".to_owned(),
            "google-site-verification=x".to_owned(),
        ],
        dmarc: vec!["v=DMARC1; p=quarantine; rua=mailto:d@example.com".to_owned()],
        dkim: vec![("pm".to_owned(), vec!["k=rsa; p=MIGf".to_owned()])],
    };
    let said = judge("example.com", &good, false);
    assert_eq!(said["ok"], true, "{said}");
    assert!(
        said["checks"][1]["said"]
            .as_str()
            .unwrap()
            .contains("pm._domainkey")
    );
    let none = judge("example.com", &Found::default(), false);
    assert_eq!(none["ok"], false);
    let words: Vec<&str> = none["checks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["said"].as_str().unwrap())
        .collect();
    assert!(words[0].starts_with("No SPF record"), "{words:?}");
    assert!(words[1].contains("give the selector"), "{words:?}");
    assert!(words[2].contains("_dmarc.example.com"), "{words:?}");
    let loose = Found {
        spf: vec!["v=spf1 +all".to_owned()],
        dmarc: vec!["v=DMARC1; p=none".to_owned()],
        ..good.clone()
    };
    let said = judge("example.com", &loose, false);
    assert!(said["checks"][0]["said"].as_str().unwrap().contains("+all"));
    assert_eq!(
        (said["checks"][0]["ok"].clone(), said["checks"][2]["ok"].clone()),
        (json!(false), json!(true))
    );
    let twice = Found {
        spf: vec!["v=spf1 -all".to_owned(), "v=spf1 ~all".to_owned()],
        ..good
    };
    assert!(
        judge("example.com", &twice, false)["checks"][0]["said"]
            .as_str()
            .unwrap()
            .contains("More than one")
    );
    assert!(
        is_domain("mail.example.com")
            && !is_domain("localhost")
            && !is_domain("a b.com")
            && !is_domain("-x.com")
    );
}
