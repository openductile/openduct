// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use std::collections::{BTreeMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use openduct_expr::Value;

use super::*;
use crate::model::Workflow;
use crate::run::pause::{Answer, Segment};
use crate::run::replay::Journal;
use crate::run::{DryRun, Event, Outcome, run_with};

fn file(media_type: &str, bytes: &[u8]) -> FileData {
    FileData {
        name: "pic".to_owned(),
        media_type: media_type.to_owned(),
        bytes: Arc::new(bytes.to_vec()),
    }
}

fn asked() -> Asked {
    Asked {
        prompt: "A lighthouse at dawn".to_owned(),
        first: None,
        last: None,
        aspect_ratio: String::new(),
        resolution: String::new(),
        seconds: None,
        audio: None,
    }
}

#[test]
fn each_service_is_asked_in_the_shape_its_own_reference_gives() {
    // Gemini: words alone as the input, the video's form under response_format, run in the background.
    let plain = asked();
    assert_eq!(
        gemini_body("gemini-omni-1.2-flash", &plain),
        json!({
            "model": "gemini-omni-1.2-flash",
            "input": "A lighthouse at dawn",
            "response_format": { "type": "video" },
            "background": true,
        })
    );
    // Pictures go before the words, the first frame and then the last; the length is said in seconds as "8s".
    let framed = Asked {
        first: Some(file("image/jpeg", &[1, 2, 3])),
        last: Some(file("image/png", &[4, 5, 6])),
        aspect_ratio: "9:16".to_owned(),
        resolution: "1080p".to_owned(),
        seconds: Some(8),
        ..asked()
    };
    assert_eq!(
        gemini_body("gemini-omni-1.2-flash", &framed),
        json!({
            "model": "gemini-omni-1.2-flash",
            "input": [
                { "type": "image", "data": "AQID", "mime_type": "image/jpeg" },
                { "type": "image", "data": "BAUG", "mime_type": "image/png" },
                { "type": "text", "text": "A lighthouse at dawn" },
            ],
            "response_format": { "type": "video", "aspect_ratio": "9:16", "resolution": "1080p", "duration": "8s" },
            "background": true,
        })
    );
    // xAI: the settings at the top, pictures as data addresses, a silent video asked for by generate_audio.
    let silent = Asked {
        audio: Some(false),
        ..framed
    };
    assert_eq!(
        xai_body("grok-imagine-video-1.5", &silent),
        json!({
            "model": "grok-imagine-video-1.5",
            "prompt": "A lighthouse at dawn",
            "duration": 8,
            "aspect_ratio": "9:16",
            "resolution": "1080p",
            "image": { "url": "data:image/jpeg;base64,AQID" },
            "last_frame": { "url": "data:image/png;base64,BAUG" },
            "generate_audio": false,
        })
    );
    // Sound is xAI's default: asked for, nothing is added.
    let loud = Asked {
        audio: Some(true),
        ..asked()
    };
    assert_eq!(
        xai_body("grok-imagine-video-1.5-lite", &loud),
        json!({ "model": "grok-imagine-video-1.5-lite", "prompt": "A lighthouse at dawn" })
    );
}

fn credential(fields: &[(&str, &str)]) -> Credential {
    Credential {
        kind: "ai".to_owned(),
        fields: fields
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
    }
}

#[test]
fn gemini_is_asked_at_its_own_api_with_its_key_in_its_own_header() {
    let gemini = credential(&[
        (
            "base_url",
            "https://generativelanguage.googleapis.com/v1beta/openai/",
        ),
        ("api_key", "AIza-made-up"),
    ]);
    assert_eq!(
        gemini_base(&gemini).unwrap(),
        "https://generativelanguage.googleapis.com/v1beta"
    );
    assert_eq!(
        gemini_headers(&gemini).unwrap(),
        [("x-goog-api-key".to_owned(), "AIza-made-up".to_owned())]
    );
    assert_eq!(service_of(&gemini), Ok(Service::Gemini));
    assert_eq!(
        service_of(&credential(&[("base_url", "https://api.x.ai/v1")])),
        Ok(Service::Xai)
    );
    assert!(service_of(&credential(&[("provider", "openai")])).is_err());
}

fn fields(pairs: &[(&str, Json)]) -> Fields {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), Value::from_json(v)))
        .collect()
}

#[tokio::test]
async fn settings_a_service_does_not_take_are_refused_before_anything_is_sent() {
    let files = RunFiles::default();
    let effects = DryRun::default();
    let refused = async |service: Service, pairs: &[(&str, Json)]| {
        let mut all = vec![("prompt", json!("A boat"))];
        all.extend_from_slice(pairs);
        match asked_of(&effects, &files, &fields(&all), service).await {
            Ok(_) => String::new(),
            Err(e) => e,
        }
    };
    for (service, pairs, said) in [
        (
            Service::Gemini,
            vec![("negative_prompt", json!("blur"))],
            "negative_prompt: Gemini Omni Flash takes none - say what to leave out in the prompt itself",
        ),
        (
            Service::Xai,
            vec![("negative_prompt", json!("blur"))],
            "negative_prompt: xAI's video API takes none",
        ),
        (
            Service::Gemini,
            vec![("aspect_ratio", json!("1:1"))],
            "aspect_ratio: Google Gemini takes 16:9, 9:16 - not \"1:1\"",
        ),
        (
            Service::Gemini,
            vec![("resolution", json!("480p"))],
            "resolution: Google Gemini takes 360p, 720p, 1080p, 4k",
        ),
        (
            Service::Xai,
            vec![("resolution", json!("4k"))],
            "resolution: xAI takes 480p, 720p, 1080p",
        ),
        (
            Service::Gemini,
            vec![("duration", json!(2))],
            "duration: Google Gemini makes 3 to 15 seconds - not 2",
        ),
        (
            Service::Xai,
            vec![("duration", json!("20s"))],
            "duration: xAI makes 1 to 15 seconds - not 20",
        ),
        (
            Service::Gemini,
            vec![("audio", json!(false))],
            "audio: Gemini Omni Flash always makes its videos with sound",
        ),
        (
            Service::Xai,
            vec![("audio", json!("loud"))],
            "audio: true or false",
        ),
    ] {
        let e = refused(service, &pairs).await;
        assert!(e.starts_with(said), "{service:?} {pairs:?}: {e}");
    }
    // The words are needed, but for xAI's video from a pinned frame - which needs a picture, given or not.
    let e = match asked_of(&effects, &files, &fields(&[]), Service::Gemini).await {
        Err(e) => e,
        Ok(_) => panic!("made without words"),
    };
    assert_eq!(e, "prompt: what the video shows");
    let ok = asked_of(
        &effects,
        &files,
        &fields(&[("prompt", json!("A boat")), ("duration", json!("15s"))]),
        Service::Xai,
    )
    .await
    .map(|a| a.seconds)
    .unwrap_or_default();
    assert_eq!(ok, Some(15));
}

/// `asked`, as the tests call it.
async fn asked_of(
    effects: &dyn Effects,
    files: &RunFiles,
    fields: &Fields,
    service: Service,
) -> Result<Asked, String> {
    super::asked(effects, files, fields, service).await
}

#[test]
fn a_job_is_kept_with_a_waiting_run_and_read_back_as_it_was() {
    let job = Job {
        service: "gemini".to_owned(),
        id: "v1_abc".to_owned(),
        model: "gemini-omni-1.2-flash".to_owned(),
        name: "teaser".to_owned(),
        since: 1_000,
        timeout_ms: 600_000,
        checks: 4,
    };
    let held = job.held();
    assert_eq!(held["video"]["id"], "v1_abc");
    assert_eq!(Job::of_held(Some(&held)).unwrap(), job);
    assert!(Job::of_held(None).is_err());
    assert!(Job::of_held(Some(&json!({ "agent": {} }))).is_err());
    // Waited by the clock, or by the checks where waits take no time.
    assert_eq!(job.waited_ms(1_000), 20_000);
    assert_eq!(job.waited_ms(61_000), 60_000);
}

#[test]
fn a_video_is_known_by_its_first_bytes_or_as_it_was_said() {
    assert_eq!(video_type(b"\0\0\0\x20ftypisom", ""), "video/mp4");
    assert_eq!(video_type(b"\0\0\0\x14ftypqt  ", ""), "video/quicktime");
    assert_eq!(video_type(&[0x1A, 0x45, 0xDF, 0xA3, 1], ""), "video/webm");
    assert_eq!(video_type(b"????", "video/webm; codecs=vp9"), "video/webm");
    assert_eq!(video_type(b"????", ""), "video/mp4");
    assert_eq!(
        (
            extension("video/mp4"),
            extension("video/webm"),
            extension("video/quicktime")
        ),
        ("mp4", "webm", "mov")
    );
    assert_eq!(address_part("v1_abc-9.x/../y?z"), "v1_abc-9.x..yz");
    assert_eq!(
        (shown(TIMEOUT), shown(MOST_TIMEOUT)),
        ("10m".to_owned(), "1h".to_owned())
    );
}

/// A Gemini service that answers from a script, waits taking no time.
#[derive(Default)]
struct Script {
    answers: Mutex<VecDeque<Json>>,
    asked: Mutex<Vec<(String, String)>>,
}

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

impl Script {
    fn new(answers: Vec<Json>) -> Self {
        Self {
            answers: Mutex::new(answers.into()),
            ..Self::default()
        }
    }

    fn asked(&self) -> Vec<(String, String)> {
        self.asked.lock().unwrap().clone()
    }
}

impl Effects for Script {
    fn http<'a>(&'a self, r: HttpRequest) -> Pending<'a> {
        self.asked.lock().unwrap().push((r.method, r.url));
        let body = self.answers.lock().unwrap().pop_front().unwrap_or(json!({}));
        Box::pin(async move {
            Ok(Value::from_json(
                &json!({ "status": 200, "headers": {}, "body": body }),
            ))
        })
    }
    fn write<'a>(&'a self, _: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async { Err("no writes here".to_owned()) })
    }
    fn credential(&self, _: &str) -> Result<Credential, String> {
        Ok(credential(&[
            (
                "base_url",
                "https://generativelanguage.googleapis.com/v1beta/openai",
            ),
            ("api_key", "AIza-made-up"),
        ]))
    }
    fn file<'a>(&'a self, path: &'a str) -> Pending<'a> {
        Box::pin(async move { Err(format!("no file {path}")) })
    }
    fn sleep<'a>(&'a self, _: Duration) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(async {})
    }
}

const CLIP: &str = "name: clip\nsteps:\n  - name: clip\n    make_video: { credential: gemini, model: \
                    gemini-omni-1.2-flash, prompt: A lighthouse at dawn, name: teaser }\n  - name: after\n    set: { \
                    size: \"steps.clip.file.size\" }\n";

fn live(answer: Option<Answer>) -> Segment {
    let tokens: BTreeMap<String, String> = [("clip".to_owned(), "t".repeat(22))].into();
    Segment::live(
        tokens,
        |t| format!("http://x/waits/{t}"),
        Journal::default(),
        answer,
    )
}

#[tokio::test]
async fn a_run_that_may_wait_waits_on_the_log_between_checks_and_goes_on_with_the_same_job() {
    let workflow = Workflow::parse(CLIP).unwrap();
    let event = Event {
        value: Value::from_json(&json!({})),
        details: Value::Null,
    };
    // Asked for; six checks in the step, each still in progress; then the run waits on the log.
    let mut answers = vec![json!({ "id": "v1_abc", "status": "in_progress" })];
    answers.extend(std::iter::repeat_n(
        json!({ "id": "v1_abc", "status": "in_progress" }),
        6,
    ));
    let first = Script::new(answers);
    let record = run_with(&workflow, &event, &first, live(None), Default::default()).await;
    let Outcome::Waiting { waiting, at } = &record.outcome else {
        panic!("it did not wait: {:?}", record.outcome)
    };
    assert_eq!(at, "clip");
    assert_eq!((waiting.kind.as_str(), waiting.form.is_none()), ("time", true));
    let held = waiting.held.clone().unwrap();
    assert_eq!(held["video"]["id"], "v1_abc");
    assert_eq!(held["video"]["checks"], 6);
    assert!(waiting.until - waiting.since <= 30_000, "{waiting:?}");
    let asked = first.asked();
    assert_eq!(asked.len(), 7);
    assert_eq!(
        asked[0],
        (
            "POST".to_owned(),
            "https://generativelanguage.googleapis.com/v1beta/interactions".to_owned()
        )
    );
    assert!(
        asked[1..].iter().all(|(m, u)| m == "GET"
            && u == "https://generativelanguage.googleapis.com/v1beta/interactions/v1_abc")
    );

    // Taken up again: the same job is checked at once - nothing asked for again - and the video is the run's file.
    let done = json!({
        "id": "v1_abc",
        "status": "completed",
        "model": "gemini-omni-1.2-flash",
        "steps": [
            { "type": "user_input", "content": [{ "type": "text", "text": "A lighthouse at dawn" }] },
            { "type": "model_output", "content": [{ "type": "video", "mime_type": "video/mp4", "data": "AAAAIGZ0eXBpc29t" }] },
        ],
    });
    let second = Script::new(vec![done]);
    let answer = Answer {
        step: "clip".to_owned(),
        within: Vec::new(),
        result: Value::from_json(&json!({ "timed_out": false })),
        waited_ms: 30_000,
        failed: None,
        agent: None,
        held: Some(held),
    };
    let record = run_with(&workflow, &event, &second, live(Some(answer)), Default::default()).await;
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    assert_eq!(
        second.asked(),
        [(
            "GET".to_owned(),
            "https://generativelanguage.googleapis.com/v1beta/interactions/v1_abc".to_owned()
        )]
    );
    let made: Json = serde_json::from_str(&record.steps[0].result.to_json()).unwrap();
    assert_eq!(
        (
            made["file"]["name"].as_str(),
            made["file"]["type"].as_str(),
            made["file"]["size"].as_u64()
        ),
        (Some("teaser.mp4"), Some("video/mp4"), Some(12))
    );
    assert_eq!(
        (made["id"].as_str(), made["metrics"]["checks"].as_u64()),
        (Some("v1_abc"), Some(7))
    );
    assert_eq!(record.steps[1].result.to_json(), r#"{"size":12}"#);

    // A run still waiting when its timeout passes asks Gemini to cancel the job, and fails saying so.
    let mut late = Job::of_held(waiting.held.as_ref()).unwrap();
    late.since -= 3_600_000;
    let answer = Answer {
        step: "clip".to_owned(),
        within: Vec::new(),
        result: Value::Null,
        waited_ms: 30_000,
        failed: None,
        agent: None,
        held: Some(late.held()),
    };
    let third = Script::new(vec![json!({ "id": "v1_abc", "status": "in_progress" })]);
    let record = run_with(&workflow, &event, &third, live(Some(answer)), Default::default()).await;
    let Outcome::Failed { at, error } = &record.outcome else {
        panic!("it did not give up: {:?}", record.outcome)
    };
    assert_eq!(at, "clip");
    assert!(
        error.starts_with(
            "no video within 10m: Google Gemini was still making it (id v1_abc) - it was cancelled"
        ),
        "{error}"
    );
    assert_eq!(
        third.asked()[1],
        (
            "POST".to_owned(),
            "https://generativelanguage.googleapis.com/v1beta/interactions/v1_abc/cancel".to_owned()
        )
    );
}
