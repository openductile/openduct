// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! transcribe, make_image and speak against stand-in model services that answer from a script: each service asked
//! its own documented way, its answer made the step's text or the run's files, and a service that offers no such
//! thing refused before anything is sent. No real model is asked; every value is made up.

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

use base64::Engine as _;
use openduct_expr::Value;
use openduct_flow::files::RawAnswer;
use openduct_flow::{Credential, DryRun, Effects, Event, HttpRequest, Outcome, RunRecord, Workflow, run};
use serde_json::{Value as Json, json};

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;
type Raw<'a> = Pin<Box<dyn Future<Output = Result<RawAnswer, String>> + Send + 'a>>;

/// One request seen: its method, address, body's type and bytes.
#[derive(Clone, Debug)]
struct Seen {
    method: String,
    url: String,
    kind: String,
    body: Vec<u8>,
}

impl Seen {
    fn json(&self) -> Json {
        serde_json::from_slice(&self.body).unwrap_or(Json::Null)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// Services answering in turn from a script: a status, the answer's type and its bytes.
#[derive(Default)]
struct Services {
    script: Mutex<VecDeque<(u64, &'static str, Vec<u8>)>>,
    seen: Mutex<Vec<Seen>>,
}

impl Services {
    fn new(script: Vec<(u64, &'static str, Vec<u8>)>) -> Self {
        Self {
            script: Mutex::new(script.into()),
            ..Self::default()
        }
    }

    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }

    fn next(&self, r: HttpRequest) -> (u64, &'static str, Vec<u8>) {
        let (kind, body) = r.body.unwrap_or_default();
        self.seen.lock().unwrap().push(Seen {
            method: r.method,
            url: r.url,
            kind,
            body,
        });
        self.script.lock().unwrap().pop_front().unwrap_or((
            500,
            "application/json",
            b"{\"error\":{\"message\":\"no more answers\"}}".to_vec(),
        ))
    }
}

impl Effects for Services {
    fn http<'a>(&'a self, r: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            let (status, kind, bytes) = self.next(r);
            let body: Json = serde_json::from_slice(&bytes)
                .unwrap_or_else(|_| Json::String(String::from_utf8_lossy(&bytes).into_owned()));
            Ok(Value::from_json(
                &json!({ "status": status, "headers": { "content-type": kind }, "body": body }),
            ))
        })
    }

    fn http_bytes<'a>(&'a self, r: HttpRequest) -> Raw<'a> {
        Box::pin(async move {
            let (status, kind, bytes) = self.next(r);
            Ok(RawAnswer {
                answer: Value::from_json(&json!({ "status": status, "headers": { "content-type": kind } })),
                body: Some(bytes),
            })
        })
    }

    fn write<'a>(&'a self, topic: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async move { Ok(Value::from_json(&json!({ "topic": topic }))) })
    }

    fn credential(&self, name: &str) -> Result<Credential, String> {
        if name == "shop" {
            return Ok(Credential {
                kind: "test".to_owned(),
                fields: BTreeMap::new(),
            });
        }
        let fields: &[(&str, &str)] = match name {
            "openai" => &[("provider", "openai"), ("base_url", "https://api.openai.com/v1")],
            // As a template's AI credential is: with the model its agent asks.
            "model" => &[
                ("provider", "openai"),
                ("base_url", "https://api.openai.com/v1"),
                ("model", "chat-1"),
            ],
            "mistral" => &[("base_url", "https://api.mistral.ai/v1")],
            "gemini" => &[(
                "base_url",
                "https://generativelanguage.googleapis.com/v1beta/openai",
            )],
            "claude" => &[
                ("provider", "anthropic"),
                ("base_url", "https://api.anthropic.com/v1"),
                ("api", "messages"),
            ],
            "xai" => &[("base_url", "https://api.x.ai/v1")],
            "own" => &[("base_url", "http://speech.example.com/v1")],
            other => return Err(format!("no credential {other}")),
        };
        let mut fields: BTreeMap<String, String> = fields
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        fields.insert("api_key".to_owned(), "sk-made-up".to_owned());
        Ok(Credential {
            kind: "ai".to_owned(),
            fields,
        })
    }

    fn file<'a>(&'a self, path: &'a str) -> Pending<'a> {
        Box::pin(async move { Err(format!("no file {path}")) })
    }
}

fn go(yaml: &str, effects: &dyn Effects) -> RunRecord {
    go_on(yaml, &json!({}), effects)
}

fn go_on(yaml: &str, value: &Json, effects: &dyn Effects) -> RunRecord {
    let workflow = Workflow::parse(yaml).unwrap();
    let event = Event {
        value: Value::from_json(value),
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

/// A workflow whose first step makes a recording (three made-up bytes), then `step`.
fn with_recording(name: &str, media_type: &str, step: &str) -> String {
    format!(
        "name: Talk\nsteps:\n  - name: file\n    convert: {{ format: base64, base64: '\"AQID\"', name: {name}, type: \"{media_type}\" }}\n{step}"
    )
}

const JSON: &str = "application/json";

fn json_bytes(body: &Json) -> Vec<u8> {
    body.to_string().into_bytes()
}

/// The first bytes of a PNG, and of a JPEG: enough to be known by.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n0000";
const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 1, 2];

#[test]
fn a_recording_is_sent_as_a_form_with_its_settings_and_its_words_come_back_with_their_times() {
    let services = Services::new(vec![(
        200,
        JSON,
        json_bytes(&json!({
            "text": " Two boxes, please. ",
            "language": "english",
            "duration": 1.5,
            "segments": [{ "id": 0, "start": 0.0, "end": 1.5, "text": " Two boxes, please." }],
        })),
    )]);
    let yaml = with_recording(
        "order.mp3",
        "audio/mpeg",
        "  - name: words\n    transcribe: { credential: openai, file: '{{ steps.file }}', model: listen-1, language: en, prompt: Box Co, timestamps: segments }\n",
    );
    let record = go(&yaml, &services);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let seen = &services.seen()[0];
    assert_eq!(seen.url, "https://api.openai.com/v1/audio/transcriptions");
    assert!(
        seen.kind.starts_with("multipart/form-data; boundary="),
        "{}",
        seen.kind
    );
    let form = seen.text();
    for part in [
        "name=\"file\"; filename=\"order.mp3\"\r\nContent-Type: audio/mpeg\r\n\r\n\u{1}\u{2}\u{3}",
        "name=\"model\"\r\n\r\nlisten-1",
        "name=\"language\"\r\n\r\nen",
        "name=\"prompt\"\r\n\r\nBox Co",
        "name=\"response_format\"\r\n\r\nverbose_json",
        "name=\"timestamp_granularities[]\"\r\n\r\nsegment",
    ] {
        assert!(form.contains(part), "{part:?} not in {form:?}");
    }
    let r = result(&record, "words");
    assert_eq!(r["text"], "Two boxes, please.");
    assert_eq!(r["language"], "english");
    assert_eq!(
        r["segments"],
        json!([{ "start": 0, "end": 1.5, "text": "Two boxes, please." }])
    );
    assert_eq!(r["model"], "listen-1");
    assert_eq!(
        r["file"],
        json!({ "name": "order.mp3", "type": "audio/mpeg", "size": 3 })
    );
}

#[test]
fn mistral_is_asked_for_timestamps_its_way_and_gemini_writes_the_words_down_in_a_chat() {
    let services = Services::new(vec![(
        200,
        JSON,
        json_bytes(&json!({ "text": "Bonjour.", "language": "fr", "model": "m" })),
    )]);
    let yaml = with_recording(
        "call.wav",
        "audio/wav",
        "  - name: words\n    transcribe: { credential: mistral, file: '{{ steps.file }}', model: hear-2, timestamps: words }\n",
    );
    let record = go(&yaml, &services);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let form = services.seen()[0].text();
    assert!(
        form.contains("name=\"timestamp_granularities\"\r\n\r\nword"),
        "{form}"
    );
    assert!(!form.contains("response_format"), "{form}");

    let services = Services::new(vec![(
        200,
        JSON,
        json_bytes(
            &json!({ "choices": [{ "message": { "role": "assistant", "content": " Bonjour à tous.\n" } }] }),
        ),
    )]);
    let yaml = with_recording(
        "call.wav",
        "audio/wav",
        "  - name: words\n    transcribe: { credential: gemini, file: '{{ steps.file }}', model: flash-9, language: French }\n",
    );
    let record = go(&yaml, &services);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let seen = &services.seen()[0];
    assert!(seen.url.ends_with("/openai/chat/completions"), "{}", seen.url);
    let content = &seen.json()["messages"][0]["content"];
    assert!(
        content[0]["text"]
            .as_str()
            .unwrap()
            .contains("It is spoken in French."),
        "{content}"
    );
    assert_eq!(
        content[1],
        json!({ "type": "input_audio", "input_audio": { "data": "AQID", "format": "wav" } })
    );
    assert_eq!(result(&record, "words")["text"], "Bonjour à tous.");
}

#[test]
fn what_a_service_cannot_do_is_refused_before_anything_is_sent() {
    let cases = [
        (
            "call.wav",
            "audio/wav",
            "transcribe: { credential: claude, file: '{{ steps.file }}', model: m }",
            "Anthropic does not transcribe audio",
        ),
        (
            "call.wav",
            "audio/wav",
            "transcribe: { credential: gemini, file: '{{ steps.file }}', model: m, timestamps: words }",
            "timestamps: Google Gemini gives none",
        ),
        (
            "call.m4a",
            "audio/mp4",
            "transcribe: { credential: gemini, file: '{{ steps.file }}', model: m }",
            "call.m4a is MP4 audio, and Google Gemini takes WAV and MP3 here",
        ),
        (
            "notes.pdf",
            "application/pdf",
            "transcribe: { credential: openai, file: '{{ steps.file }}', model: m }",
            "notes.pdf is application/pdf, not a recording",
        ),
        (
            "x.wav",
            "audio/wav",
            "make_image: { credential: mistral, model: m, prompt: A boat }",
            "Mistral AI does not make pictures",
        ),
        (
            "x.wav",
            "audio/wav",
            "speak: { credential: openai, model: m, text: Hello }",
            "voice: the voice that speaks",
        ),
        (
            "x.wav",
            "audio/wav",
            "speak: { credential: gemini, model: m, voice: v, text: Hello }",
            "Google Gemini does not speak a text",
        ),
        (
            "x.wav",
            "audio/wav",
            "speak: { credential: mistral, model: m, text: Hello, instructions: Slowly }",
            "instructions: Mistral AI's speech takes none",
        ),
    ];
    for (name, media_type, step, said) in cases {
        let services = Services::new(Vec::new());
        let yaml = with_recording(name, media_type, &format!("  - name: it\n    {step}\n"));
        let error = failed(&go(&yaml, &services));
        assert!(error.contains(said), "{step}: {error}");
        assert!(services.seen().is_empty(), "{step}: something was sent");
    }
    let long = "a".repeat(10_001);
    let services = Services::new(Vec::new());
    let yaml = format!(
        "name: t\nsteps:\n  - name: it\n    speak: {{ credential: openai, model: m, voice: v, text: {long} }}\n"
    );
    let error = failed(&go(&yaml, &services));
    assert!(
        error.contains("10001 characters, and this step speaks at most 10000"),
        "{error}"
    );
}

#[test]
fn pictures_come_back_as_files_whether_as_base64_or_at_an_address() {
    let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
    let services = Services::new(vec![(
        200,
        JSON,
        json_bytes(&json!({ "data": [
            { "b64_json": b64(PNG), "revised_prompt": "A red boat on a calm sea" },
            { "b64_json": b64(JPEG) },
        ], "usage": { "total_tokens": 9 } })),
    )]);
    let yaml = "name: p\nsteps:\n  - name: art\n    make_image: { credential: openai, model: paint-1, prompt: A red boat, count: 2, size: 1024x1024, name: boat }\n";
    let record = go(yaml, &services);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let seen = services.seen()[0].json();
    assert_eq!(
        seen,
        json!({ "model": "paint-1", "prompt": "A red boat", "n": 2, "size": "1024x1024" })
    );
    let r = result(&record, "art");
    assert_eq!(r["files"][0]["name"], "boat-1.png");
    assert_eq!(r["files"][0]["type"], "image/png");
    assert_eq!(r["files"][0]["size"], PNG.len());
    assert_eq!(r["files"][1]["name"], "boat-2.jpg");
    assert_eq!(r["file"], r["files"][0]);
    assert_eq!(r["revised_prompts"], json!(["A red boat on a calm sea"]));

    // xAI answers with an address: the picture is fetched from it.
    let services = Services::new(vec![
        (
            200,
            JSON,
            json_bytes(&json!({ "data": [{ "url": "https://files.example.com/p/1" }] })),
        ),
        (200, "image/jpeg", JPEG.to_vec()),
    ]);
    let yaml = "name: p\nsteps:\n  - name: art\n    make_image: { credential: xai, model: draw-2, prompt: A lighthouse }\n";
    let record = go(yaml, &services);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let seen = services.seen();
    assert_eq!(seen[1].method, "GET");
    assert_eq!(seen[1].url, "https://files.example.com/p/1");
    let r = result(&record, "art");
    assert_eq!(r["file"]["name"], "picture.jpg");
    assert_eq!(r["file"]["type"], "image/jpeg");

    // Gemini is asked for Base64, as its page says.
    let services = Services::new(vec![(
        200,
        JSON,
        json_bytes(&json!({ "data": [{ "b64_json": b64(PNG) }] })),
    )]);
    let yaml = "name: p\nsteps:\n  - name: art\n    make_image: { credential: gemini, model: image-3, prompt: A kite }\n";
    assert_eq!(go(yaml, &services).outcome, Outcome::Done);
    assert_eq!(services.seen()[0].json()["response_format"], "b64_json");
}

#[test]
fn a_text_read_aloud_is_an_audio_file_whichever_way_the_service_answers() {
    let services = Services::new(vec![(200, "audio/mpeg", vec![0x49, 0x44, 0x33, 4])]);
    let yaml = "name: s\nsteps:\n  - name: voice\n    speak: { credential: openai, model: say-1, voice: calm, text: Your order is ready., instructions: Warm and brief }\n";
    let record = go(yaml, &services);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let seen = &services.seen()[0];
    assert_eq!(seen.url, "https://api.openai.com/v1/audio/speech");
    assert_eq!(
        seen.json(),
        json!({ "model": "say-1", "input": "Your order is ready.", "voice": "calm", "instructions": "Warm and brief" })
    );
    let r = result(&record, "voice");
    assert_eq!(
        (
            r["file"]["name"].as_str(),
            r["file"]["type"].as_str(),
            r["file"]["size"].as_u64()
        ),
        (Some("speech.mp3"), Some("audio/mpeg"), Some(4))
    );

    // A format asked for names the file; a service's error is said in its words.
    let services = Services::new(vec![(200, "application/octet-stream", vec![1, 2, 3])]);
    let yaml = "name: s\nsteps:\n  - name: voice\n    speak: { credential: own, model: say-1, voice: v, text: Hi, format: wav, name: greeting }\n";
    let r = result(&go(yaml, &services), "voice");
    assert_eq!(r["file"]["name"], "greeting.wav");
    assert_eq!(r["file"]["type"], "audio/wav");
    let services = Services::new(vec![(
        400,
        JSON,
        json_bytes(&json!({ "error": { "message": "no such voice" } })),
    )]);
    let error = failed(&go(yaml, &services));
    assert!(error.contains("answered 400: no such voice"), "{error}");

    // Mistral AI names the voice voice_id, and answers with Base64 in JSON.
    let services = Services::new(vec![(200, JSON, json_bytes(&json!({ "audio_data": "AQID" })))]);
    let yaml = "name: s\nsteps:\n  - name: voice\n    speak: { credential: mistral, model: say-2, voice: anne, text: Hi }\n";
    let record = go(yaml, &services);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    assert_eq!(
        services.seen()[0].json(),
        json!({ "model": "say-2", "input": "Hi", "voice_id": "anne", "response_format": "mp3" })
    );
    let r = result(&record, "voice");
    assert_eq!(r["file"]["size"], 3);
    assert_eq!(r["file"]["type"], "audio/mpeg");
}

#[test]
fn choices_are_checked_as_the_workflow_is_read() {
    for (step, said) in [
        (
            "make_image: { credential: openai, model: m, prompt: x, count: 9 }",
            "count: how many pictures, 1 to 4",
        ),
        (
            "transcribe: { credential: openai, model: m, file: '{{ value.f }}', timestamps: lines }",
            "timestamps: segments or words",
        ),
        (
            "speak: { credential: openai, model: m, text: x, format: ogg }",
            "format: mp3, wav, opus, aac, flac, pcm",
        ),
        ("speak: { credential: openai, text: x }", "model: speak needs it"),
        (
            "transcribe: { credential: openai, model: m }",
            "file: transcribe needs it",
        ),
        (
            "make_image: { credential: openai, model: m, prompt: x, style: vivid }",
            "style: not a setting of make_image",
        ),
    ] {
        let yaml = format!("name: t\nsteps:\n  - name: it\n    {step}\n");
        let error = Workflow::parse(&yaml).unwrap_err();
        assert!(error.contains(said), "{step}: {error}");
    }
}

#[test]
fn a_test_run_shows_what_would_be_sent_and_sends_nothing() {
    let effects = DryRun {
        credentials: [(
            "openai".to_owned(),
            Credential {
                kind: "ai".to_owned(),
                fields: [("base_url".to_owned(), "https://api.openai.com/v1".to_owned())].into(),
            },
        )]
        .into(),
        ..DryRun::default()
    };
    let yaml = with_recording(
        "order.mp3",
        "audio/mpeg",
        "  - name: words\n    transcribe: { credential: openai, file: '{{ steps.file }}', model: listen-1 }\n  - name: art\n    make_image: { credential: openai, model: paint-1, prompt: A red boat }\n  - name: voice\n    speak: { credential: openai, model: say-1, voice: calm, text: Hi, format: wav }\n  - name: reply\n    respond: { file: '{{ steps.voice.file }}' }\n",
    );
    let record = go(&yaml, &effects);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let words = result(&record, "words");
    assert_eq!(words["test"], "not sent");
    assert_eq!(words["text"], "(the words heard, in a real run)");
    assert!(
        words["request"]["body"]["type"]
            .as_str()
            .unwrap()
            .starts_with("multipart/form-data"),
        "{words}"
    );
    let art = result(&record, "art");
    assert_eq!(
        art["request"]["body"]["content"],
        json!({ "model": "paint-1", "prompt": "A red boat" })
    );
    // The picture is a stand-in file in a test run, so that what is done with it is tried too.
    assert_eq!(art["test"], "not sent");
    let pictures = art["files"].as_array().unwrap();
    assert_eq!(pictures.len(), 1, "{art}");
    assert_eq!(
        (pictures[0]["name"].as_str(), pictures[0]["type"].as_str()),
        (Some("picture.png"), Some("image/png"))
    );
    // What is read aloud is a stand-in file in a test run, so that what is done with it is tried too.
    let voice = result(&record, "voice");
    assert_eq!(voice["test"], "not sent");
    assert_eq!(
        (voice["file"]["name"].as_str(), voice["file"]["type"].as_str()),
        (Some("speech.wav"), Some("audio/wav"))
    );
    assert_eq!(result(&record, "reply")["file"]["name"], "speech.wav");
}

#[test]
fn a_test_run_takes_text_where_a_recording_would_be_downloaded() {
    // A step that downloads a recording gives a sample's text in a test run: the words are still "heard".
    let yaml = "name: t\nsteps:\n  - name: audio\n    set: { body: '{{ \"audio file\" }}' }\n  - name: words\n    transcribe: { credential: openai, file: '{{ steps.audio.body }}', model: listen-1 }\n";
    let credentials: std::collections::BTreeMap<String, Credential> = [(
        "openai".to_owned(),
        Credential {
            kind: "ai".to_owned(),
            fields: [("base_url".to_owned(), "https://api.openai.com/v1".to_owned())].into(),
        },
    )]
    .into();
    let effects = DryRun {
        credentials,
        ..DryRun::default()
    };
    let record = go(yaml, &effects);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let words = result(&record, "words");
    assert_eq!(words["test"], "not sent");
    assert_eq!(
        (words["file"]["name"].as_str(), words["file"]["type"].as_str()),
        (Some("recording.wav"), Some("audio/wav"))
    );
}

#[test]
fn the_template_that_answers_by_voice_hears_the_recording_lets_an_agent_answer_and_reads_the_answer_aloud() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../templates/ai-agent-answers-by-voice.yaml"
    );
    let text = std::fs::read_to_string(path).unwrap();
    let sample = openduct_flow::yaml_to_json(&text).unwrap()["sample"].clone();
    let tool_call = json!({
        "model": "m", "usage": { "prompt_tokens": 40, "completion_tokens": 10 },
        "choices": [{ "finish_reason": "tool_calls", "message": { "role": "assistant", "content": null, "tool_calls": [
            { "id": "c1", "type": "function", "function": { "name": "order_status", "arguments": "{\"id\":\"A-1042\"}" } },
        ] } }],
    });
    let says = json!({
        "model": "m", "usage": { "prompt_tokens": 60, "completion_tokens": 12 },
        "choices": [{ "finish_reason": "stop", "message": { "role": "assistant", "content": "Your order A-1042 has shipped." } }],
    });
    let services = Services::new(vec![
        (
            200,
            JSON,
            json_bytes(&json!({ "text": "Where is my order A-1042?" })),
        ),
        (200, JSON, json_bytes(&tool_call)),
        (200, JSON, json_bytes(&json!({ "status": "shipped" }))),
        (200, JSON, json_bytes(&says)),
        (200, "audio/mpeg", vec![0x49, 0x44, 0x33, 4, 0]),
    ]);
    let record = go_on(&text, &sample, &services);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let seen = services.seen();
    let asked: Vec<&str> = seen.iter().map(|s| s.url.as_str()).collect();
    assert_eq!(
        asked,
        [
            "https://api.openai.com/v1/audio/transcriptions",
            "https://api.openai.com/v1/chat/completions",
            "https://shop.example.com/api/orders/A-1042",
            "https://api.openai.com/v1/chat/completions",
            "https://api.openai.com/v1/audio/speech",
        ]
    );
    // The words heard are the agent's input; its answer is what is read aloud, and the audio the webhook's answer.
    assert!(
        seen[1].text().contains("Where is my order A-1042?"),
        "{}",
        seen[1].text()
    );
    assert_eq!(seen[4].json()["input"], "Your order A-1042 has shipped.");
    let reply = result(&record, "reply");
    assert_eq!(
        (
            reply["file"]["name"].as_str(),
            reply["file"]["type"].as_str(),
            reply["file"]["size"].as_u64()
        ),
        (Some("answer.mp3"), Some("audio/mpeg"), Some(5))
    );
}
