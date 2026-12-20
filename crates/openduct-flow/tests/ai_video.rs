// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! make_video against stand-in services that answer from a script written from each service's own reference (read
//! 2026-12-13): Google's Gemini API (Gemini Omni Flash, through the Interactions API) and xAI's video API. Each is
//! asked its own way; its job checked until it is done, fails or the step's time passes; the video kept as a run
//! file; a service that makes no videos refused before anything is sent. No real service is asked, and waits take
//! no time here: these runs cannot wait on the log, so they check in the step.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::{BTreeMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;
use std::time::Duration;

use openduct_expr::Value;
use openduct_flow::files::RawAnswer;
use openduct_flow::{Credential, DryRun, Effects, Event, HttpRequest, Outcome, RunRecord, Workflow, run};
use serde_json::{Value as Json, json};

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;
type Raw<'a> = Pin<Box<dyn Future<Output = Result<RawAnswer, String>> + Send + 'a>>;

/// One request seen: its method, address, headers and body.
#[derive(Clone, Debug)]
struct Seen {
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    body: Json,
}

/// What the script answers: a status and a body (JSON, or bytes with their type), or a request that never arrives.
enum Said {
    Json(u64, Json),
    Bytes(u64, &'static str, Vec<u8>),
    Unreached(&'static str),
}

/// Services answering in turn from a script; waits take no time and are counted.
#[derive(Default)]
struct Services {
    script: Mutex<VecDeque<Said>>,
    seen: Mutex<Vec<Seen>>,
    waits: Mutex<Vec<Duration>>,
}

impl Services {
    fn new(script: Vec<Said>) -> Self {
        Self {
            script: Mutex::new(script.into()),
            ..Self::default()
        }
    }

    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }

    fn asked(&self) -> Vec<String> {
        self.seen()
            .into_iter()
            .map(|s| format!("{} {}", s.method, s.url))
            .collect()
    }

    fn next(&self, r: HttpRequest) -> Said {
        self.seen.lock().unwrap().push(Seen {
            method: r.method,
            url: r.url,
            headers: r.headers,
            body: r
                .body
                .and_then(|(_, b)| serde_json::from_slice(&b).ok())
                .unwrap_or(Json::Null),
        });
        self.script.lock().unwrap().pop_front().unwrap_or(Said::Json(
            500,
            json!({ "error": { "message": "no more answers" } }),
        ))
    }
}

impl Effects for Services {
    fn http<'a>(&'a self, r: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            match self.next(r) {
                Said::Json(status, body) => Ok(Value::from_json(
                    &json!({ "status": status, "headers": { "content-type": "application/json" }, "body": body }),
                )),
                Said::Bytes(status, kind, bytes) => Ok(Value::from_json(&json!({
                    "status": status, "headers": { "content-type": kind }, "body": String::from_utf8_lossy(&bytes),
                }))),
                Said::Unreached(why) => Err(why.to_owned()),
            }
        })
    }

    fn http_bytes<'a>(&'a self, r: HttpRequest) -> Raw<'a> {
        Box::pin(async move {
            match self.next(r) {
                Said::Bytes(status, kind, bytes) => Ok(RawAnswer {
                    answer: Value::from_json(
                        &json!({ "status": status, "headers": { "content-type": kind } }),
                    ),
                    body: Some(bytes),
                }),
                Said::Json(status, body) => Ok(RawAnswer {
                    answer: Value::from_json(
                        &json!({ "status": status, "headers": { "content-type": "application/json" } }),
                    ),
                    body: Some(body.to_string().into_bytes()),
                }),
                Said::Unreached(why) => Err(why.to_owned()),
            }
        })
    }

    fn write<'a>(&'a self, topic: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async move { Ok(Value::from_json(&json!({ "topic": topic }))) })
    }

    fn credential(&self, name: &str) -> Result<Credential, String> {
        let fields: &[(&str, &str)] = match name {
            "gemini" => &[
                (
                    "base_url",
                    "https://generativelanguage.googleapis.com/v1beta/openai",
                ),
                ("api_key", "AIza-made-up"),
            ],
            "xai" => &[("base_url", "https://api.x.ai/v1"), ("api_key", "xai-made-up")],
            "openai" => &[
                ("provider", "openai"),
                ("base_url", "https://api.openai.com/v1"),
                ("api_key", "sk-made-up"),
            ],
            other => return Err(format!("no credential {other}")),
        };
        Ok(Credential {
            kind: "ai".to_owned(),
            fields: fields
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect::<BTreeMap<_, _>>(),
        })
    }

    fn file<'a>(&'a self, path: &'a str) -> Pending<'a> {
        Box::pin(async move { Err(format!("no file {path}")) })
    }

    fn sleep<'a>(&'a self, wait: Duration) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        self.waits.lock().unwrap().push(wait);
        Box::pin(async {})
    }
}

fn go(yaml: &str, effects: &dyn Effects) -> RunRecord {
    let workflow = Workflow::parse(yaml).unwrap();
    let event = Event {
        value: Value::from_json(&json!({ "product": "a blue rain jacket" })),
        details: Value::from_json(&json!({ "trigger": "test" })),
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(run(&workflow, &event, effects))
}

fn result(record: &RunRecord, step: &str) -> Json {
    let found = record.steps.iter().find(|s| s.name == step).unwrap();
    serde_json::from_str(&found.result.to_json()).unwrap()
}

fn failed(record: &RunRecord) -> String {
    match &record.outcome {
        Outcome::Failed { error, .. } => error.clone(),
        other => panic!("not failed: {other:?}"),
    }
}

fn step(settings: &str) -> String {
    format!("name: v\nsteps:\n  - name: clip\n    make_video: {{ {settings} }}\n")
}

/// The first bytes of an MP4 (its `ftyp` box), and the same as Base64.
const MP4: &[u8] = b"\0\0\0\x20ftypisom\0\0\x02\0";
const MP4_B64: &str = "AAAAIGZ0eXBpc29tAAACAA==";

const GEMINI: &str = "https://generativelanguage.googleapis.com/v1beta/interactions";

fn interaction(status: &str) -> Json {
    json!({ "id": "v1_ChdPmade", "status": status, "object": "interaction", "model": "gemini-omni-1.2-flash" })
}

/// A completed interaction as the Omni page's raw REST example has it: the video in the model's output step.
fn completed(video: Json) -> Json {
    json!({
        "id": "v1_ChdPmade",
        "status": "completed",
        "object": "interaction",
        "model": "gemini-omni-1.2-flash",
        "steps": [
            { "type": "user_input", "content": [{ "type": "text", "text": "..." }] },
            { "type": "thought", "content": [{ "type": "thought", "text": "..." }] },
            { "type": "model_output", "content": [video] },
        ],
        "usage": { "total_input_tokens": 12, "total_output_tokens": 4000, "total_tokens": 4012 },
    })
}

#[test]
fn gemini_makes_a_video_in_the_background_checked_every_five_seconds_until_it_is_done() {
    let services = Services::new(vec![
        Said::Json(200, interaction("in_progress")),
        Said::Json(200, interaction("in_progress")),
        Said::Json(200, interaction("in_progress")),
        Said::Json(
            200,
            completed(json!({ "type": "video", "mime_type": "video/mp4", "data": MP4_B64 })),
        ),
    ]);
    let yaml = step(
        "credential: gemini, model: gemini-omni-1.2-flash, prompt: 'A slow turn of {{ value.product }} on a stand', \
         aspect_ratio: '9:16', resolution: 720p, duration: 8, name: jacket",
    );
    let record = go(&yaml, &services);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let seen = services.seen();
    assert_eq!(
        services.asked(),
        [
            format!("POST {GEMINI}"),
            format!("GET {GEMINI}/v1_ChdPmade"),
            format!("GET {GEMINI}/v1_ChdPmade"),
            format!("GET {GEMINI}/v1_ChdPmade"),
        ]
    );
    // Its own API, its key in its own header, the video's form under response_format, run in the background.
    assert!(
        seen.iter()
            .all(|s| s.headers == [("x-goog-api-key".to_owned(), "AIza-made-up".to_owned())]),
        "{seen:?}"
    );
    assert_eq!(
        seen[0].body,
        json!({
            "model": "gemini-omni-1.2-flash",
            "input": "A slow turn of a blue rain jacket on a stand",
            "response_format": { "type": "video", "aspect_ratio": "9:16", "resolution": "720p", "duration": "8s" },
            "background": true,
        })
    );
    assert_eq!(
        *services.waits.lock().unwrap(),
        [Duration::from_secs(5); 3],
        "five seconds before each check"
    );
    let r = result(&record, "clip");
    assert_eq!(
        (
            r["file"]["name"].as_str(),
            r["file"]["type"].as_str(),
            r["file"]["size"].as_u64()
        ),
        (Some("jacket.mp4"), Some("video/mp4"), Some(MP4.len() as u64))
    );
    assert_eq!(r["id"], "v1_ChdPmade");
    assert_eq!(r["status"], "done");
    assert_eq!(r["model"], "gemini-omni-1.2-flash");
    assert_eq!(r["usage"]["total_tokens"], 4012);
    assert_eq!(r["metrics"]["checks"], 3);
}

#[test]
fn a_picture_of_the_run_is_the_first_frame_and_another_the_last() {
    let services = Services::new(vec![
        Said::Json(200, interaction("in_progress")),
        Said::Json(
            200,
            completed(json!({ "type": "video", "mime_type": "video/mp4", "data": MP4_B64 })),
        ),
    ]);
    // Two made-up pictures, a PNG and a JPEG, each a file of the run.
    let yaml = "name: v\nsteps:\n  - name: front\n    convert: { format: base64, base64: '\"iVBORw0KGgo=\"', name: front.png, \
                type: image/png }\n  - name: back\n    convert: { format: base64, base64: '\"/9j/4A==\"', name: back.jpg, type: \
                image/jpeg }\n  - name: clip\n    make_video: { credential: gemini, model: gemini-omni-1.2-flash, prompt: \
                The jacket turns from front to back, image: '{{ steps.front }}', last_image: '{{ steps.back }}', duration: 6 }\n";
    let record = go(yaml, &services);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    assert_eq!(
        services.seen()[0].body["input"],
        json!([
            { "type": "image", "data": "iVBORw0KGgo=", "mime_type": "image/png" },
            { "type": "image", "data": "/9j/4A==", "mime_type": "image/jpeg" },
            { "type": "text", "text": "The jacket turns from front to back" },
        ])
    );
    // Gemini's first and last frames make at most 10 seconds: refused before anything is sent.
    let services = Services::new(Vec::new());
    let longer = yaml.replace("duration: 6", "duration: 12");
    let error = failed(&go(&longer, &services));
    assert!(
        error
            .contains("duration: Google Gemini makes 3 to 10 seconds from a first and a last frame - not 12"),
        "{error}"
    );
    assert!(services.seen().is_empty());
    // A file that is not a picture is refused by name.
    let services = Services::new(Vec::new());
    let wrong = yaml.replace("type: image/png", "type: text/plain");
    let error = failed(&go(&wrong, &services));
    assert!(error.contains("image: front.png is text/plain"), "{error}");
    assert!(services.seen().is_empty());
}

#[test]
fn xai_makes_a_video_checked_until_done_and_fetched_from_its_address() {
    let services = Services::new(vec![
        Said::Json(
            200,
            json!({ "request_id": "a3d1008e-4544-40d4-d075-11527e794e4a" }),
        ),
        Said::Json(200, json!({ "status": "pending", "progress": 40 })),
        Said::Json(
            200,
            json!({
                "status": "done",
                "video": {
                    "url": "https://vidgen.x.ai/xai-vidgen-bucket/xai-video-a3d1008e.mp4",
                    "duration": 6,
                    "respect_moderation": true,
                },
                "model": "grok-imagine-video-1.5",
                "progress": 100,
                "usage": { "cost_in_usd_ticks": 2500000000_u64 },
            }),
        ),
        Said::Bytes(200, "video/mp4", MP4.to_vec()),
    ]);
    let yaml = step(
        "credential: xai, model: grok-imagine-video-1.5, prompt: A paper boat on a puddle, duration: 6, \
         aspect_ratio: '16:9', resolution: 720p, audio: false",
    );
    let record = go(&yaml, &services);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    assert_eq!(
        services.asked(),
        [
            "POST https://api.x.ai/v1/videos/generations",
            "GET https://api.x.ai/v1/videos/a3d1008e-4544-40d4-d075-11527e794e4a",
            "GET https://api.x.ai/v1/videos/a3d1008e-4544-40d4-d075-11527e794e4a",
            "GET https://vidgen.x.ai/xai-vidgen-bucket/xai-video-a3d1008e.mp4",
        ]
    );
    let seen = services.seen();
    assert_eq!(
        seen[0].headers,
        [("authorization".to_owned(), "Bearer xai-made-up".to_owned())]
    );
    assert_eq!(
        seen[0].body,
        json!({
            "model": "grok-imagine-video-1.5",
            "prompt": "A paper boat on a puddle",
            "duration": 6,
            "aspect_ratio": "16:9",
            "resolution": "720p",
            "generate_audio": false,
        })
    );
    // The temporary address is fetched as it is: no key goes with it.
    assert!(seen[3].headers.is_empty(), "{:?}", seen[3].headers);
    let r = result(&record, "clip");
    assert_eq!(
        (
            r["file"]["name"].as_str(),
            r["file"]["type"].as_str(),
            r["file"]["size"].as_u64()
        ),
        (Some("video.mp4"), Some("video/mp4"), Some(MP4.len() as u64))
    );
    assert_eq!(
        (r["duration"].as_u64(), r["model"].as_str()),
        (Some(6), Some("grok-imagine-video-1.5"))
    );
    assert_eq!(r["usage"]["cost_in_usd_ticks"], 2_500_000_000_u64);
}

#[test]
fn a_video_the_service_could_not_make_fails_the_step_in_its_words() {
    // Gemini answers a failed background interaction with 200, status failed and its errors.
    let services = Services::new(vec![
        Said::Json(200, interaction("in_progress")),
        Said::Json(
            200,
            json!({ "id": "v1_ChdPmade", "status": "failed", "errors": [{ "code": "RESOURCE_EXHAUSTED", "message": "Quota exceeded for this model." }] }),
        ),
    ]);
    let error = failed(&go(
        &step("credential: gemini, model: gemini-omni-1.2-flash, prompt: A boat"),
        &services,
    ));
    assert_eq!(
        error,
        "Google Gemini could not make the video: Quota exceeded for this model."
    );
    // xAI: failed, with its error.
    let services = Services::new(vec![
        Said::Json(200, json!({ "request_id": "r-1" })),
        Said::Json(
            200,
            json!({ "status": "failed", "error": { "code": "invalid_argument", "message": "The prompt was rejected." } }),
        ),
    ]);
    let error = failed(&go(
        &step("credential: xai, model: grok-imagine-video-1.5, prompt: A boat"),
        &services,
    ));
    assert_eq!(error, "xAI could not make the video: The prompt was rejected.");
    // xAI: done, but held back by its moderation - no address.
    let services = Services::new(vec![
        Said::Json(200, json!({ "request_id": "r-1" })),
        Said::Json(
            200,
            json!({ "status": "done", "video": { "url": "", "duration": 6, "respect_moderation": false } }),
        ),
    ]);
    let error = failed(&go(
        &step("credential: xai, model: grok-imagine-video-1.5, prompt: A boat"),
        &services,
    ));
    assert_eq!(error, "xAI held the video back: it did not pass xAI's moderation");
    // A refusal when it is asked for: the service's own words.
    let services = Services::new(vec![Said::Json(
        400,
        json!({ "error": { "message": "Invalid value for response_format.duration" } }),
    )]);
    let error = failed(&go(
        &step("credential: gemini, model: gemini-omni-1.2-flash, prompt: A boat"),
        &services,
    ));
    assert_eq!(
        error,
        "Google Gemini: the service answered 400: Invalid value for response_format.duration"
    );
}

#[test]
fn a_video_not_made_in_time_is_cancelled_where_the_service_can_and_the_step_fails_saying_so() {
    let services = Services::new(vec![
        Said::Json(200, interaction("in_progress")),
        Said::Json(200, interaction("in_progress")),
        Said::Json(200, interaction("in_progress")),
        Said::Json(200, interaction("cancelled")),
    ]);
    let error = failed(&go(
        &step("credential: gemini, model: gemini-omni-1.2-flash, prompt: A boat, timeout: 10s"),
        &services,
    ));
    assert_eq!(
        error,
        "no video within 10s: Google Gemini was still making it (id v1_ChdPmade) - it was cancelled. A longer \
         timeout gives it more time"
    );
    assert_eq!(
        services.asked(),
        [
            format!("POST {GEMINI}"),
            format!("GET {GEMINI}/v1_ChdPmade"),
            format!("GET {GEMINI}/v1_ChdPmade"),
            format!("POST {GEMINI}/v1_ChdPmade/cancel"),
        ]
    );
    // xAI documents no way to cancel a request: it says so.
    let services = Services::new(vec![
        Said::Json(200, json!({ "request_id": "r-1" })),
        Said::Json(200, json!({ "status": "pending" })),
        Said::Json(200, json!({ "status": "pending" })),
    ]);
    let error = failed(&go(
        &step("credential: xai, model: grok-imagine-video-1.5, prompt: A boat, timeout: 10s"),
        &services,
    ));
    assert!(
        error.starts_with(
            "no video within 10s: xAI was still making it (id r-1) - xAI documents no way to cancel one"
        ),
        "{error}"
    );
    assert_eq!(services.seen().len(), 3, "nothing sent to cancel it");
}

#[test]
fn a_check_that_misses_is_made_again_and_three_in_a_row_fail_the_step() {
    let services = Services::new(vec![
        Said::Json(200, interaction("in_progress")),
        Said::Unreached("the address could not be reached"),
        Said::Json(503, json!({ "error": { "message": "The service is busy." } })),
        Said::Json(
            200,
            completed(json!({ "type": "video", "mime_type": "video/mp4", "data": MP4_B64 })),
        ),
    ]);
    let record = go(
        &step("credential: gemini, model: gemini-omni-1.2-flash, prompt: A boat"),
        &services,
    );
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let services = Services::new(vec![
        Said::Json(200, interaction("in_progress")),
        Said::Unreached("the address could not be reached"),
        Said::Json(429, json!({ "error": { "message": "Slow down." } })),
        Said::Json(503, json!({ "error": { "message": "The service is busy." } })),
    ]);
    let error = failed(&go(
        &step("credential: gemini, model: gemini-omni-1.2-flash, prompt: A boat"),
        &services,
    ));
    assert_eq!(
        error,
        "Google Gemini could not be reached to check the video (id v1_ChdPmade): the service answered 503: The \
         service is busy."
    );
}

#[test]
fn a_finished_video_too_large_to_take_in_says_how_to_make_it_smaller() {
    let services = Services::new(vec![
        Said::Json(200, interaction("in_progress")),
        Said::Unreached("an answer of more than 10485760 bytes"),
    ]);
    let error = failed(&go(
        &step("credential: gemini, model: gemini-omni-1.2-flash, prompt: A boat, resolution: 4k"),
        &services,
    ));
    assert_eq!(
        error,
        "Google Gemini made the video, and it is larger than this step can take in (10 MB): ask for a lower \
         resolution or a shorter video"
    );
}

#[test]
fn a_service_that_makes_no_videos_is_refused_before_anything_is_sent() {
    let services = Services::new(Vec::new());
    let error = failed(&go(
        &step("credential: openai, model: some-video-model, prompt: A boat"),
        &services,
    ));
    assert_eq!(
        error,
        "OpenAI does not make videos through an API this step uses: use a credential of a service that does \
         (Google Gemini (Gemini Omni Flash) or xAI (Grok Imagine))"
    );
    assert!(services.seen().is_empty());
}

#[test]
fn a_test_run_shows_what_would_be_sent_and_stands_in_with_a_file() {
    let effects = DryRun {
        credentials: [(
            "gemini".to_owned(),
            Credential {
                kind: "ai".to_owned(),
                fields: [(
                    "base_url".to_owned(),
                    "https://generativelanguage.googleapis.com/v1beta/openai".to_owned(),
                )]
                .into(),
            },
        )]
        .into(),
        ..DryRun::default()
    };
    let yaml = "name: v\nsteps:\n  - name: clip\n    make_video: { credential: gemini, model: gemini-omni-1.2-flash, \
                prompt: A boat }\n  - name: reply\n    respond: { file: '{{ steps.clip.file }}' }\n";
    let record = go(yaml, &effects);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let r = result(&record, "clip");
    assert_eq!(r["test"], "not sent");
    assert_eq!(r["request"]["url"], GEMINI);
    assert_eq!(
        r["request"]["body"]["content"],
        json!({ "model": "gemini-omni-1.2-flash", "input": "A boat", "response_format": { "type": "video" }, "background": true })
    );
    assert_eq!(
        (r["file"]["name"].as_str(), r["file"]["type"].as_str()),
        (Some("video.mp4"), Some("video/mp4"))
    );
    assert_eq!(result(&record, "reply")["file"]["name"], "video.mp4");
}

#[test]
fn settings_are_checked_as_the_workflow_is_read() {
    for (settings, said) in [
        (
            "credential: gemini, model: m, prompt: x, duration: 20",
            "duration: the video's length in seconds, 1 to 15",
        ),
        (
            "credential: gemini, model: m, prompt: x, audio: maybe",
            "audio: true or false",
        ),
        (
            "credential: gemini, model: m, prompt: x, timeout: 3h",
            "timeout: how long to wait for the video, 5s to 1h",
        ),
        ("credential: gemini, prompt: x", "model: make_video needs it"),
        (
            "credential: gemini, model: m, prompt: x, seed: 4",
            "seed: not a setting of make_video",
        ),
    ] {
        let error = Workflow::parse(&step(settings)).unwrap_err();
        assert!(error.contains(said), "{settings}: {error}");
    }
}
