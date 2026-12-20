// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

use super::*;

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
fn each_service_is_asked_its_own_way_or_refused_before_anything_is_sent() {
    let openai = credential(&[("provider", "openai")]);
    for kind in ["transcribe", "make_image", "speak"] {
        assert_eq!(way(kind, &openai), Ok(Way::Standard), "{kind}");
    }
    // Videos: Gemini's and xAI's own APIs, and no other - OpenAI's Videos API was shut down.
    let e = way("make_video", &openai).unwrap_err();
    assert_eq!(
        e,
        "OpenAI does not make videos through an API this step uses: use a credential of a service that does \
         (Google Gemini (Gemini Omni Flash) or xAI (Grok Imagine))"
    );
    for refused in [
        ("provider", "groq"),
        ("provider", "mistral"),
        ("provider", "azure"),
    ] {
        assert!(way("make_video", &credential(&[refused])).is_err(), "{refused:?}");
    }
    assert!(
        way(
            "make_video",
            &credential(&[("base_url", "http://localhost:8000/v1")])
        )
        .is_err()
    );
    assert!(way("make_video", &credential(&[("provider", "gemini")])).is_ok());
    assert!(way("make_video", &credential(&[("base_url", "https://api.x.ai/v1")])).is_ok());
    let mistral = credential(&[("base_url", "https://api.mistral.ai/v1")]);
    assert_eq!(way("transcribe", &mistral), Ok(Way::Mistral));
    assert_eq!(way("speak", &mistral), Ok(Way::Mistral));
    let e = way("make_image", &mistral).unwrap_err();
    assert!(e.starts_with("Mistral AI does not make pictures"), "{e}");
    let gemini = credential(&[("provider", "gemini")]);
    assert_eq!(way("transcribe", &gemini), Ok(Way::GeminiChat));
    assert_eq!(way("make_image", &gemini), Ok(Way::Standard));
    assert!(way("speak", &gemini).is_err());
    let anthropic = credential(&[("provider", "anthropic"), ("api", "messages")]);
    for kind in KINDS {
        let e = way(kind, &anthropic).unwrap_err();
        assert!(e.starts_with("Anthropic does not"), "{e}");
        assert!(e.contains("use a credential of a service that does"), "{e}");
    }
    assert!(way("transcribe", &credential(&[("provider", "xai")])).is_err());
    assert_eq!(
        way("make_image", &credential(&[("provider", "xai")])),
        Ok(Way::Standard)
    );
    assert!(way("make_image", &credential(&[("provider", "groq")])).is_err());
    // A server of one's own is asked the standard's way; one in the messages shape has no such paths.
    let own = credential(&[("base_url", "http://localhost:8000/v1")]);
    assert_eq!(way("transcribe", &own), Ok(Way::Standard));
    let own_messages = credential(&[("base_url", "http://localhost:8000"), ("api", "messages")]);
    assert!(way("speak", &own_messages).is_err());
}

#[test]
fn choices_written_out_are_checked_as_the_workflow_is_read() {
    let at = "steps[0].x";
    assert!(check("transcribe", "timestamps", &json!("words"), at).is_ok());
    assert_eq!(
        check("transcribe", "timestamps", &json!("lines"), at),
        Err("steps[0].x: segments or words".to_owned())
    );
    assert!(check("make_image", "count", &json!(4), at).is_ok());
    assert!(check("make_image", "count", &json!(5), at).is_err());
    assert!(check("make_image", "count", &json!(0), at).is_err());
    assert!(check("speak", "format", &json!("ogg"), at).is_err());
    assert!(check("speak", "format", &json!("wav"), at).is_ok());
    for (name, value, ok) in [
        ("duration", json!(8), true),
        ("duration", json!("8s"), true),
        ("duration", json!(16), false),
        ("duration", json!(0), false),
        ("audio", json!(false), true),
        ("audio", json!("no"), false),
        ("timeout", json!("20m"), true),
        ("timeout", json!("2h"), false),
        ("timeout", json!("soon"), false),
    ] {
        assert_eq!(
            check("make_video", name, &value, at).is_ok(),
            ok,
            "{name}: {value}"
        );
    }
    // A formula is worked out in the run, and checked then.
    assert!(check("make_image", "count", &json!("{{ value.n }}"), at).is_ok());
    assert!(check("ai", "count", &json!(99), at).is_ok());
}

#[test]
fn a_transcript_keeps_its_text_language_segments_and_words() {
    let body = json!({
        "text": " Hello there. ",
        "language": "english",
        "duration": 2.5,
        "segments": [{ "id": 0, "start": 0.0, "end": 2.5, "text": " Hello there.", "speaker_id": "A" }],
        "words": [{ "word": "Hello", "start": 0.0, "end": 0.4 }],
    });
    let read = transcribe::read_answer(&body).unwrap();
    assert_eq!(read["text"], "Hello there.");
    assert_eq!(read["language"], "english");
    assert_eq!(
        read["segments"][0],
        json!({ "start": 0.0, "end": 2.5, "text": "Hello there.", "speaker": "A" })
    );
    assert_eq!(read["words"][0]["word"], "Hello");
    assert_eq!(
        transcribe::read_answer(&json!("plain words\n")).unwrap()["text"],
        "plain words"
    );
    assert!(transcribe::read_answer(&json!({ "nothing": 1 })).is_err());
}

#[test]
fn a_picture_is_known_by_its_first_bytes() {
    assert_eq!(picture::kind_of(b"\x89PNG\r\n\x1a\n...."), Some("image/png"));
    assert_eq!(picture::kind_of(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
    assert_eq!(picture::kind_of(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
    assert_eq!(picture::kind_of(b"GIF89a.."), Some("image/gif"));
    assert_eq!(
        picture::kind_of(b"<?xml version=\"1.0\"?><svg></svg>"),
        Some("image/svg+xml")
    );
    assert_eq!(picture::kind_of(b"hello"), None);
    assert_eq!(picture::kind_of(b""), None);
}

#[test]
fn base64_larger_than_a_file_may_be_is_refused_unread() {
    let big = "A".repeat(crate::files::MAX_FILE / 3 * 4 + 8);
    assert!(
        decoded(&big, "picture 1")
            .unwrap_err()
            .contains("larger than a run's file")
    );
    assert_eq!(decoded("AQID", "x").unwrap(), vec![1, 2, 3]);
    assert!(decoded("*not*", "x").is_err());
}

#[tokio::test]
async fn a_test_run_gives_a_stand_in_picture_for_each_asked_for() {
    use crate::files::RunFiles;
    use crate::run::DryRun;
    let fields = |pairs: &[(&str, serde_json::Value)]| -> Fields {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), openduct_expr::Value::from_json(v)))
            .collect()
    };
    let openai = credential(&[
        ("base_url", "https://api.openai.com/v1"),
        ("api_key", "sk-made-up"),
    ]);
    let effects = DryRun::default();
    let files = RunFiles::default();
    let two = picture::run(
        &effects,
        &files,
        &openai,
        &fields(&[
            ("model", json!("gpt-image-1")),
            ("prompt", json!("A lighthouse at dawn")),
            ("count", json!(2)),
            ("name", json!("cover")),
        ]),
    )
    .await
    .unwrap();
    // The request is still shown, and nothing was sent.
    assert!(two.get("test").is_some(), "{two}");
    let made = two["files"].as_array().unwrap();
    assert_eq!(made.len(), 2);
    assert_eq!(two["file"], made[0]);
    for (i, file) in made.iter().enumerate() {
        assert_eq!(file["name"], json!(format!("cover-{}.png", i + 1)));
        assert_eq!(file["type"], json!("image/png"));
    }
    // One picture is named without a number, as a real run names it; the bytes are a picture.
    let one = picture::run(
        &effects,
        &RunFiles::default(),
        &openai,
        &fields(&[("model", json!("gpt-image-1")), ("prompt", json!("A boat"))]),
    )
    .await
    .unwrap();
    assert_eq!(one["file"]["name"], json!("picture.png"));
    assert_eq!(one["files"].as_array().unwrap().len(), 1);
    assert_eq!(picture::kind_of(&picture::STAND_IN), Some("image/png"));
}
