// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::sync::{Arc, Mutex};

use base64::Engine;
use openduct_expr::Value;
use serde_json::{Value as Json, json};

use super::*;
use crate::run::{DryRun, Event, Outcome};

/// A video's question: made from base64 (as a render step's answer would be), then asked about in `via`.
fn asked(via: &str, media_type: &str) -> crate::model::Workflow {
    crate::model::Workflow::parse(&format!(
        "name: w\ntrigger: manual\nsteps:\n  - name: video\n    convert: {{ format: base64, base64: \"{{{{ value.data }}}}\", \
         name: short.mp4, type: {media_type} }}\n  - name: ok\n    approval:\n      title: Post this video?\n      \
         about: \"version {{{{ value.version }}}}\"\n      via: {via}\n"
    ))
    .unwrap()
}

fn event(bytes: &[u8]) -> Event {
    Event {
        value: Value::from_json(&json!({
            "data": base64::engine::general_purpose::STANDARD.encode(bytes),
            "version": 3,
        })),
        details: Value::Null,
    }
}

async fn sent(via: &str, bytes: &[u8], media_type: &str) -> Json {
    let record = crate::run::run(&asked(via, media_type), &event(bytes), &DryRun::default()).await;
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.steps);
    let ok = record.steps.iter().find(|s| s.name == "ok").unwrap();
    serde_json::from_str(&ok.result.to_json()).unwrap()
}

#[test]
fn each_messenger_takes_files_up_to_its_own_limit_and_a_webhook_none() {
    let mb = 1_000_000;
    assert_eq!(
        largest(Messenger::Telegram, "telegram", "image/png"),
        Some(10 * mb)
    );
    assert_eq!(
        largest(Messenger::Telegram, "telegram", "video/mp4"),
        Some(50 * mb)
    );
    assert_eq!(
        largest(Messenger::WhatsApp, "whatsapp", "image/jpeg"),
        Some(5 * mb)
    );
    assert_eq!(
        largest(Messenger::WhatsApp, "whatsapp", "video/mp4"),
        Some(16 * mb)
    );
    assert_eq!(
        largest(Messenger::WhatsApp, "whatsapp", "application/pdf"),
        Some(100 * mb)
    );
    assert_eq!(
        largest(Messenger::Discord, "discord_bot", "image/png"),
        Some(10 * 1024 * 1024)
    );
    assert_eq!(
        largest(Messenger::Email, "smtp", "video/mp4"),
        Some(crate::email::MAX_ATTACHED)
    );
    for (messenger, kind) in [
        (Messenger::Teams, "teams"),
        (Messenger::GoogleChat, "google_chat"),
        (Messenger::Slack, "slack_webhook"),
        (Messenger::Discord, "discord_webhook"),
    ] {
        assert_eq!(
            largest(messenger, kind, "image/png"),
            None,
            "{messenger:?} {kind}"
        );
    }
}

#[test]
fn via_files_are_formulas_giving_run_files_four_at_most() {
    let read = |files: Json| {
        super::super::read(
            &json!({ "app": "telegram", "credential": "bot", "to": "42", "files": files }),
            "steps.ok.via",
            (openduct_expr::DEFAULT, crate::template::Format::Formulas),
        )
    };
    assert_eq!(read(json!("{{ steps.video.file }}")).unwrap().files.len(), 1);
    assert_eq!(
        read(json!(["{{ steps.a }}", "{{ steps.b }}"]))
            .unwrap()
            .files
            .len(),
        2
    );
    let said = read(json!("short.mp4")).unwrap_err();
    assert!(
        said.contains("steps.ok.via.files: a formula giving a run's file"),
        "{said}"
    );
    let said = read(json!(["{{ a }}", "{{ b }}", "{{ c }}", "{{ d }}", "{{ e }}"])).unwrap_err();
    assert!(said.contains("a list of up to 4"), "{said}");
}

#[tokio::test]
async fn a_telegram_question_is_the_caption_of_its_video_with_the_buttons_under_it() {
    let result = sent(
        "{ app: telegram, credential: bot, to: '42', files: '{{ steps.video }}' }",
        b"a video",
        "video/mp4",
    )
    .await;
    let shown = result["sent"].to_string();
    assert!(shown.contains("/sendVideo"), "{shown}");
    // Kept with the answer: what it was about.
    assert_eq!(result["about"], "version 3");
}

#[tokio::test]
async fn an_email_question_carries_its_file_attached() {
    let result = sent(
        "{ app: email, credential: mail, to: boss@example.com, files: ['{{ steps.video }}'] }",
        b"a video",
        "video/mp4",
    )
    .await;
    let attachments = &result["sent"]["email"]["attachments"];
    assert_eq!(
        attachments,
        &json!([{ "name": "short.mp4", "type": "video/mp4", "size": 7 }])
    );
    let text = result["sent"]["email"]["text"].as_str().unwrap();
    assert!(text.contains("About: version 3"), "{text}");
}

/// Effects that make a file's link, and keep what they were asked.
#[derive(Default)]
struct Links {
    asked: Mutex<Vec<(String, usize, std::time::Duration)>>,
}

type Pending<'a> = std::pin::Pin<Box<dyn std::future::Future<Output = Result<Value, String>> + Send + 'a>>;

impl crate::run::Effects for Links {
    fn http<'a>(&'a self, _: crate::run::HttpRequest) -> Pending<'a> {
        Box::pin(async { Err("nothing is sent here".to_owned()) })
    }
    fn write<'a>(&'a self, _: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async { Err("no writes here".to_owned()) })
    }
    fn credential(&self, name: &str) -> Result<crate::Credential, String> {
        Err(format!("no credential {name} here"))
    }
    fn file<'a>(&'a self, path: &'a str) -> Pending<'a> {
        Box::pin(async move { Err(format!("no file {path} here")) })
    }
    fn share_file<'a>(
        &'a self,
        link: share::NewLink,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Option<share::Made>, String>> + Send + 'a>>
    {
        Box::pin(async move {
            self.asked
                .lock()
                .unwrap()
                .push((link.file.name.clone(), link.file.bytes.len(), link.expires));
            Ok(Some(share::Made {
                id: "lnk_1".to_owned(),
                url: format!("https://studio.example.com/files/{}", share::HIDDEN),
                expires_at: 1_800_000_000_000,
            }))
        })
    }
}

#[tokio::test]
async fn a_file_larger_than_its_messenger_takes_goes_by_a_link_until_the_question_expires() {
    let via = super::super::read(
        &json!({ "app": "whatsapp", "credential": "shop", "to": "16505551234", "files": "{{ value.files }}" }),
        "via",
        (openduct_expr::DEFAULT, crate::template::Format::Formulas),
    )
    .unwrap();
    let file = |name: &str, media_type: &str, size: usize| FileData {
        name: name.to_owned(),
        media_type: media_type.to_owned(),
        bytes: Arc::new(vec![0; size]),
    };
    let named = vec![
        (Value::Null, file("small.png", "image/png", 1_000)),
        (Value::Null, file("large.png", "image/png", 6_000_000)),
    ];
    let links = Links::default();
    let asking = Asking {
        link: "https://studio.example.com/waits/t",
        workflow: "w",
        step: "ok",
        until_ms: crate::runner::now_ms() + 2 * 86_400_000,
    };
    let out = attached(&links, &via, "whatsapp", named, &asking).await;
    assert_eq!(out.uploads.len(), 1);
    assert_eq!(out.uploads[0].data.name, "small.png");
    assert_eq!(out.lines.len(), 1);
    assert!(
        out.lines[0].starts_with("large.png (5.7 MB): https://studio.example.com/files/")
            && out.lines[0].contains("until"),
        "{}",
        out.lines[0]
    );
    let asked = links.asked.lock().unwrap().clone();
    assert_eq!((asked[0].0.as_str(), asked[0].1), ("large.png", 6_000_000));
    // As long as the question waits: two days, give or take the test's own time.
    assert!(
        asked[0].2.as_secs() > 2 * 86_400 - 60 && asked[0].2.as_secs() <= 2 * 86_400,
        "{:?}",
        asked[0].2
    );

    // No links in this installation: the message says so.
    let none = attached(
        &DryRunOff,
        &via,
        "whatsapp",
        vec![(Value::Null, file("large.png", "image/png", 6_000_000))],
        &asking,
    )
    .await;
    assert_eq!(
        none.lines,
        ["large.png (5.7 MB) is too large to send here, and file links are off"]
    );
}

/// Effects with links off, as an installation whose admin did not turn them on.
struct DryRunOff;

impl crate::run::Effects for DryRunOff {
    fn http<'a>(&'a self, _: crate::run::HttpRequest) -> Pending<'a> {
        Box::pin(async { Err("nothing is sent here".to_owned()) })
    }
    fn write<'a>(&'a self, _: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async { Err("no writes here".to_owned()) })
    }
    fn credential(&self, name: &str) -> Result<crate::Credential, String> {
        Err(format!("no credential {name} here"))
    }
    fn file<'a>(&'a self, path: &'a str) -> Pending<'a> {
        Box::pin(async move { Err(format!("no file {path} here")) })
    }
}

#[tokio::test]
async fn a_teams_question_gives_a_link_to_its_file_made_when_it_runs() {
    let result = sent(
        "{ app: teams, credential: team, to: '19:abc@thread.tacv2', team: t1, files: '{{ steps.video }}' }",
        b"a video",
        "video/mp4",
    )
    .await;
    let shown = result["sent"].to_string();
    assert!(
        shown.contains("short.mp4 (1 KB): its link is made when it runs"),
        "{shown}"
    );
}
