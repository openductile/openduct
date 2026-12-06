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
    for kind in KINDS {
        assert_eq!(way(kind, &openai), Ok(Way::Standard), "{kind}");
    }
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
