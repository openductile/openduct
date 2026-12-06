// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use std::collections::BTreeMap;

use super::*;
use crate::DryRun;
use crate::files::RunFiles;

fn block<T>(f: impl std::future::Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
        .block_on(f)
}

fn credential(fields: &[(&str, &str)]) -> Credential {
    Credential {
        kind: "ai".to_owned(),
        fields: fields
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect::<BTreeMap<_, _>>(),
    }
}

fn openai() -> Credential {
    credential(&[("base_url", "https://api.openai.com/v1"), ("provider", "openai")])
}

fn anthropic() -> Credential {
    credential(&[
        ("base_url", "https://api.anthropic.com/v1"),
        ("api", "messages"),
        ("provider", "anthropic"),
    ])
}

fn given(name: &str, media_type: &str, bytes: Vec<u8>) -> Given {
    let file = FileData {
        name: name.to_owned(),
        media_type: media_type.to_owned(),
        bytes: Arc::new(bytes),
    };
    let media_type = plain_type(&file);
    let kind = kind_of(&media_type, name).unwrap();
    Given {
        file: FileData { media_type, ..file },
        kind,
        text: Arc::new(tokio::sync::OnceCell::new()),
    }
}

/// A PDF whose text is already read (as `read` would, or a service that needs it would).
fn pdf(text: &str) -> Given {
    let g = given("invoice.pdf", "application/pdf", b"%PDF-1.4".to_vec());
    g.text.set(Ok(text.to_owned())).unwrap();
    g
}

#[test]
fn a_picture_goes_in_each_shape_s_own_form() {
    let photo = given("shelf.png", "image/png", vec![1, 2, 3]);
    let parts = block(content(
        &openai(),
        "What is on the shelf?",
        std::slice::from_ref(&photo),
    ))
    .unwrap();
    assert_eq!(
        parts[0],
        json!({ "type": "text", "text": "What is on the shelf?" })
    );
    assert_eq!(parts[1]["type"], "image_url");
    assert_eq!(parts[1]["image_url"]["url"], "data:image/png;base64,AQID");
    let parts = block(content(&anthropic(), "What is on the shelf?", &[photo])).unwrap();
    assert_eq!(
        parts[1],
        json!({ "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "AQID" } })
    );
}

#[test]
fn a_file_s_kind_comes_from_its_type_or_else_its_name() {
    let unnamed = given("scan.JPG", "application/octet-stream", vec![1]);
    assert_eq!(
        (unnamed.kind, unnamed.file.media_type.as_str()),
        (Kind::Picture, "image/jpeg")
    );
    let wav = given("call.wav", "audio/x-wav", vec![1]);
    assert_eq!(wav.file.media_type, "audio/wav");
    assert_eq!(given("notes.md", "", vec![b'#']).kind, Kind::Text);
    assert_eq!(
        given("a.json", "application/json; charset=utf-8", vec![b'1']).kind,
        Kind::Text
    );
    let word = kind_of(
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "terms.docx",
    )
    .unwrap_err();
    assert!(word.contains("Word file") && word.contains("PDF"), "{word}");
    let zip = kind_of("application/zip", "all.zip").unwrap_err();
    assert!(zip.contains("all.zip (application/zip)"), "{zip}");
}

#[test]
fn what_a_service_does_not_take_is_refused_before_anything_is_sent() {
    let photo = given("a.heic", "image/heic", vec![1]);
    let mistral = credential(&[("provider", "mistral"), ("base_url", "https://api.mistral.ai/v1")]);
    let e = block(content(&mistral, "x", std::slice::from_ref(&photo))).unwrap_err();
    assert_eq!(
        e,
        "files: a.heic is a HEIC picture, and Mistral AI takes PNG, JPEG, WebP and GIF pictures"
    );
    // Gemini takes it.
    let gemini = credential(&[(
        "base_url",
        "https://generativelanguage.googleapis.com/v1beta/openai",
    )]);
    assert!(block(content(&gemini, "x", &[photo])).is_ok());
    let deepseek = credential(&[("provider", "deepseek")]);
    let e = block(content(&deepseek, "x", &[given("a.png", "image/png", vec![1])])).unwrap_err();
    assert!(e.contains("DeepSeek takes text only"), "{e}");
    // Nine pictures to a service that takes eight.
    let nine: Vec<Given> = (0..9)
        .map(|i| given(&format!("{i}.png"), "image/png", vec![1]))
        .collect();
    let e = block(content(&mistral, "x", &nine)).unwrap_err();
    assert!(e.contains("more than 8 pictures"), "{e}");
    // A picture over the size a service takes.
    let big = given("big.jpg", "image/jpeg", vec![0; 8_000_000]);
    let e = block(content(&anthropic(), "x", &[big])).unwrap_err();
    assert!(
        e.contains("big.jpg is 8.0 MB") && e.contains("at most 7.5 MB"),
        "{e}"
    );
    // Too many bytes in all, for a service with a lower bound per request.
    let three: Vec<Given> = (0..3)
        .map(|i| given(&format!("{i}.png"), "image/png", vec![0; 8 * 1024 * 1024]))
        .collect();
    let e = block(content(&gemini, "x", &three)).unwrap_err();
    assert!(e.contains("more than 20 MiB of files"), "{e}");
}

#[test]
fn audio_goes_in_the_standard_s_form_where_it_is_taken_and_is_refused_elsewhere() {
    let call = given("call.mp3", "audio/mpeg", vec![9]);
    let parts = block(content(
        &openai(),
        "Summarise the call",
        std::slice::from_ref(&call),
    ))
    .unwrap();
    assert_eq!(
        parts[1],
        json!({ "type": "input_audio", "input_audio": { "data": "CQ==", "format": "mp3" } })
    );
    let e = block(content(&anthropic(), "x", &[call])).unwrap_err();
    assert!(
        e.contains("Anthropic does not take audio") && e.contains("Transcribe audio"),
        "{e}"
    );
    let ogg = given("memo.ogg", "audio/ogg", vec![9]);
    let e = block(content(&openai(), "x", &[ogg])).unwrap_err();
    assert!(e.contains("OGG audio") && e.contains("WAV and MP3"), "{e}");
}

#[test]
fn video_goes_only_where_a_service_documents_taking_it() {
    let clip = given("clip.mp4", "video/mp4", vec![7]);
    let openrouter = credential(&[("base_url", "https://openrouter.ai/api/v1")]);
    let parts = block(content(&openrouter, "x", std::slice::from_ref(&clip))).unwrap();
    assert_eq!(parts[1]["video_url"]["url"], "data:video/mp4;base64,Bw==");
    let e = block(content(&openai(), "x", &[clip])).unwrap_err();
    assert!(e.contains("OpenAI does not take video"), "{e}");
    let mkv = given("clip.mkv", "video/x-matroska", vec![7]);
    let e = block(content(&openrouter, "x", &[mkv])).unwrap_err();
    assert!(
        e.contains("MATROSKA video") && e.contains("MP4, MPEG, MOV and WEBM"),
        "{e}"
    );
}

#[test]
fn a_pdf_goes_whole_where_it_is_read_and_as_its_text_elsewhere() {
    let parts = block(content(&openai(), "Total?", &[pdf("Total 12.50")])).unwrap();
    assert_eq!(parts[1]["type"], "file");
    assert_eq!(parts[1]["file"]["filename"], "invoice.pdf");
    assert!(
        parts[1]["file"]["file_data"]
            .as_str()
            .unwrap()
            .starts_with("data:application/pdf;base64,")
    );
    let parts = block(content(&anthropic(), "Total?", &[pdf("Total 12.50")])).unwrap();
    assert_eq!(parts[1]["type"], "document");
    assert_eq!(parts[1]["source"]["media_type"], "application/pdf");
    let groq = credential(&[("base_url", "https://api.groq.com/openai/v1")]);
    let parts = block(content(&groq, "Total?", &[pdf("Total 12.50")])).unwrap();
    assert_eq!(parts[1]["text"], "The file invoice.pdf:\n\nTotal 12.50");
    let e = block(content(&groq, "Total?", &[pdf("  ")])).unwrap_err();
    assert!(
        e.contains("holds no text") && e.contains("Groq does not read PDFs"),
        "{e}"
    );
}

#[test]
fn documents_go_as_their_text_to_every_service_within_a_bound() {
    let csv = given("orders.csv", "text/csv", b"id,total\n1,5".to_vec());
    csv.text.set(Ok("id,total\n1,5".to_owned())).unwrap();
    let deepseek = credential(&[("provider", "deepseek")]);
    let parts = block(content(&deepseek, "", &[csv])).unwrap();
    assert_eq!(parts.as_array().unwrap().len(), 1, "no empty text part: {parts}");
    assert_eq!(parts[0]["text"], "The file orders.csv:\n\nid,total\n1,5");
    let long = given("long.txt", "text/plain", Vec::new());
    long.text.set(Ok("x".repeat(MAX_FILE_TEXT + 1))).unwrap();
    let e = block(content(&deepseek, "x", &[long])).unwrap_err();
    assert!(e.contains("characters of text"), "{e}");
    assert_eq!(
        as_csv(&["a".into(), "b".into()], &[json!({ "a": "x,y", "b": 2 })]),
        "a,b\n\"x,y\",2"
    );
}

#[test]
fn files_are_read_from_the_run_and_bounded_in_number() {
    let effects = DryRun::default();
    let files = RunFiles::default();
    let note = block(files.make(&effects, "note.txt", "text/plain", b"Call back at 3".to_vec())).unwrap();
    let got = block(read(&effects, &files, &note)).unwrap();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].text.get().unwrap().as_deref(), Ok("Call back at 3"));
    assert!(block(read(&effects, &files, &Value::Null)).unwrap().is_empty());
    let list = Value::list(vec![note.clone(), Value::Null]);
    assert_eq!(block(read(&effects, &files, &list)).unwrap().len(), 1);
    let many = Value::list(vec![note; MAX_FILES + 1]);
    let e = block(read(&effects, &files, &many)).unwrap_err();
    assert!(e.contains("at most 20"), "{e}");
    let e = block(read(&effects, &files, &Value::text("not a file"))).unwrap_err();
    assert!(e.starts_with("files: ") && e.contains("is not a file"), "{e}");
    assert_eq!(
        described(&block(read(&effects, &files, &list)).unwrap()),
        json!([{ "name": "note.txt", "type": "text/plain", "size": 14 }])
    );
}

#[test]
fn the_files_join_the_request_s_last_user_message() {
    let fields: BTreeMap<String, Value> = [
        ("system".to_owned(), Value::text("Be brief.")),
        ("prompt".to_owned(), Value::text("What is it?")),
    ]
    .into();
    let mut request = crate::ai::chat_request(&openai(), &{
        let mut f = fields.clone();
        f.insert("model".to_owned(), Value::text("m-1"));
        f
    })
    .unwrap();
    let photo = given("a.webp", "image/webp", vec![1]);
    block(attach(&mut request, &openai(), &[photo])).unwrap();
    let body: Json = serde_json::from_slice(&request.body.unwrap().1).unwrap();
    assert_eq!(body["messages"][0]["content"], "Be brief.");
    assert_eq!(body["messages"][1]["content"][0]["text"], "What is it?");
    assert_eq!(body["messages"][1]["content"][1]["type"], "image_url");
}

#[test]
fn a_request_shown_says_the_base64_by_its_size() {
    let long = "QUJD".repeat(1_000);
    let mut shown = json!({ "a": format!("data:image/png;base64,{long}"), "b": [long.clone()], "c": "short", "d": "words ".repeat(1_000) });
    elide(&mut shown);
    assert_eq!(shown["a"], "(4000 characters of Base64)");
    assert_eq!(shown["b"][0], "(4000 characters of Base64)");
    assert_eq!(shown["c"], "short");
    assert!(shown["d"].as_str().unwrap().starts_with("words"));
}
