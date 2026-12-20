// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A run's files given to a model beside its prompt - pictures, audio, video and documents - in the form the model's
//! service takes, as its own documentation says ([`services`]).
//!
//! A step's `files` names them (a file, or a list of files: `'{{ value.photo }}'`). Each is read once and sorted by
//! its media type (or, when that says nothing, its name):
//!
//! - **pictures** go as pictures (`image_url` with a data address, or the messages shape's `image` block), each checked
//!   against the kinds, the size and the count the service takes;
//! - **audio** goes as the chat completions shape's `input_audio` (`wav`, `mp3`) to a service that takes it in a
//!   conversation - any other is refused, saying to transcribe it first;
//! - **video** goes only to a service that documents taking it (`video_url`);
//! - **a PDF** goes whole to a service that reads PDFs itself (the `file` part, or a `document` block), and as its
//!   text to any other - a PDF with no text (a scan) is then refused;
//! - **text, CSV, JSON, XML, Markdown, a web page or a spreadsheet** goes as its text, every service reading it;
//! - anything else (a Word file, an archive) is refused, saying what to do instead.
//!
//! Nothing is sent when one file cannot be: the step fails before the model is asked, saying which file and why.

pub(crate) mod services;

use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use openduct_expr::Value;
use serde_json::{Value as Json, json};

use crate::apps::Credential;
use crate::files::FileData;
use crate::run::{Effects, HttpRequest};

pub(crate) use services::Takes;

/// The most files one model call is given.
pub(crate) const MAX_FILES: usize = 20;
/// The most characters of text the files of one call give, all together.
const MAX_FILE_TEXT: usize = 200_000;
/// How long reading one file's text may take.
const READ_TIME: Duration = Duration::from_secs(60);

/// What a file is, for a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Picture,
    Audio,
    Video,
    Pdf,
    /// Read as its text: text, CSV, JSON, XML, Markdown, a web page, a spreadsheet.
    Text,
}

/// A file given to a model: its bytes, what it is, and its text where it is read as text.
#[derive(Debug, Clone)]
pub(crate) struct Given {
    pub(crate) file: FileData,
    kind: Kind,
    /// The file's text: for a document read as text; for a PDF, worked out the first time a service needs it.
    text: Arc<tokio::sync::OnceCell<Result<String, String>>>,
}

/// A media type made plain: its essence, lower case, with the names some senders use for the same thing.
pub(crate) fn plain_type(file: &FileData) -> String {
    let essence = file
        .media_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let essence = match essence.as_str() {
        "" | "application/octet-stream" | "binary/octet-stream" => by_name(&file.name).to_owned(),
        _ => essence,
    };
    match essence.as_str() {
        "image/jpg" | "image/pjpeg" => "image/jpeg".to_owned(),
        "audio/x-wav" | "audio/wave" | "audio/vnd.wave" => "audio/wav".to_owned(),
        "audio/mp3" | "audio/mpeg3" | "audio/x-mpeg" => "audio/mpeg".to_owned(),
        "video/mov" => "video/quicktime".to_owned(),
        _ => essence,
    }
}

/// A media type from a file's name: the run's own guesses, and the kinds of media they do not know.
fn by_name(name: &str) -> &'static str {
    let extension = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "m4a" => "audio/mp4",
        "ogg" | "oga" => "audio/ogg",
        "flac" => "audio/flac",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mpeg" | "mpg" => "video/mpeg",
        "heic" => "image/heic",
        "heif" => "image/heif",
        "md" | "markdown" => "text/markdown",
        "xls" => "application/vnd.ms-excel",
        _ => crate::files::steps::guess_type(name),
    }
}

fn kind_of(media_type: &str, name: &str) -> Result<Kind, String> {
    let text_like = media_type.starts_with("text/")
        || media_type.ends_with("json")
        || media_type.ends_with("+json")
        || media_type.ends_with("/xml")
        || media_type.ends_with("+xml")
        || media_type == "application/x-ndjson";
    Ok(match media_type {
        t if t.starts_with("image/") => Kind::Picture,
        t if t.starts_with("audio/") => Kind::Audio,
        t if t.starts_with("video/") => Kind::Video,
        "application/pdf" => Kind::Pdf,
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" | "application/vnd.ms-excel" => {
            Kind::Text
        }
        _ if text_like => Kind::Text,
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" | "application/msword" => {
            return Err(format!(
                "files: {name} is a Word file, which is not read yet: save it as a PDF and give that"
            ));
        }
        other => {
            return Err(format!(
                "files: {name} ({other}) is not a picture, audio, video, a PDF or a text a model reads"
            ));
        }
    })
}

/// The files a `files` setting names - a file, a list of them, or nothing - read from the run's files, sorted and,
/// for a document read as text, its text read.
pub(crate) async fn read(
    effects: &dyn Effects,
    files: &crate::files::RunFiles,
    value: &Value,
) -> Result<Vec<Given>, String> {
    let named: Vec<Value> = match value {
        Value::Null => Vec::new(),
        Value::Text(t) if t.trim().is_empty() => Vec::new(),
        Value::List(items) => items
            .iter()
            .filter(|v| !matches!(v, Value::Null))
            .cloned()
            .collect(),
        one => vec![one.clone()],
    };
    if named.len() > MAX_FILES {
        return Err(format!(
            "files: {} files, and a model is given at most {MAX_FILES} at once",
            named.len()
        ));
    }
    let mut out = Vec::with_capacity(named.len());
    for value in &named {
        let mut file = files
            .read(effects, value)
            .await
            .map_err(|e| format!("files: {e}"))?;
        file.media_type = plain_type(&file);
        let kind = kind_of(&file.media_type, &file.name)?;
        let text = Arc::new(tokio::sync::OnceCell::new());
        if kind == Kind::Text {
            let read = text_of(file.clone()).await;
            let _ = text.set(read);
        }
        out.push(Given { file, kind, text });
    }
    Ok(out)
}

/// The text of the documents among `given` (a PDF's text layer, a web page, a spreadsheet, plain text), one after
/// another: what a quote from them is looked for in. `None` when none has any - pictures, a scanned PDF.
pub(crate) async fn document_text(given: &[Given]) -> Option<String> {
    let mut all = String::new();
    for one in given.iter().filter(|g| matches!(g.kind, Kind::Pdf | Kind::Text)) {
        let read = one.text.get_or_init(|| text_of(one.file.clone())).await;
        if let Ok(text) = read
            && !text.trim().is_empty()
        {
            if !all.is_empty() {
                all.push('\n');
            }
            all.push_str(text);
        }
    }
    (!all.is_empty()).then_some(all)
}

/// A document's text: a web page's and a PDF's as their readers give it, a spreadsheet as CSV, anything else as it
/// is. Read off the run's own thread, in a bounded time.
async fn text_of(file: FileData) -> Result<String, String> {
    let name = file.name.clone();
    let job = tokio::task::spawn_blocking(move || -> Result<String, String> {
        let format = match file.media_type.as_str() {
            "application/pdf" => Some("pdf"),
            "text/html" => Some("html"),
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => Some("xlsx"),
            "application/vnd.ms-excel" => Some("xls"),
            _ => None,
        };
        let Some(format) = format else {
            return Ok(String::from_utf8_lossy(&file.bytes).into_owned());
        };
        let read =
            crate::files::extract_bytes(file.bytes.to_vec(), &file.name, &file.media_type, Some(format))?;
        let json: Json = serde_json::from_str(&read.to_json()).unwrap_or(Json::Null);
        if let Some(text) = json.get("text").and_then(Json::as_str) {
            return Ok(text.to_owned());
        }
        let rows = json
            .get("rows")
            .and_then(Json::as_array)
            .cloned()
            .unwrap_or_default();
        let columns: Vec<String> = json
            .get("columns")
            .and_then(Json::as_array)
            .map(|c| c.iter().filter_map(Json::as_str).map(str::to_owned).collect())
            .unwrap_or_default();
        Ok(as_csv(&columns, &rows))
    });
    match tokio::time::timeout(READ_TIME, job).await {
        Ok(Ok(read)) => read.map_err(|e| format!("files: {name} cannot be read: {e}")),
        Ok(Err(_)) => Err(format!("files: {name} cannot be read")),
        Err(_) => Err(format!(
            "files: {name} took more than {}s to read",
            READ_TIME.as_secs()
        )),
    }
}

/// Rows as CSV text, a header first.
fn as_csv(columns: &[String], rows: &[Json]) -> String {
    let cell = |v: &Json| {
        let text = v.as_str().map_or_else(
            || if v.is_null() { String::new() } else { v.to_string() },
            str::to_owned,
        );
        if text.contains([',', '"', '\n']) {
            format!("\"{}\"", text.replace('"', "\"\""))
        } else {
            text
        }
    };
    let mut out = columns
        .iter()
        .map(|c| cell(&json!(c)))
        .collect::<Vec<_>>()
        .join(",");
    for row in rows {
        out.push('\n');
        let line: Vec<String> = columns
            .iter()
            .map(|c| row.get(c).map_or_else(String::new, cell))
            .collect();
        out.push_str(&line.join(","));
    }
    out
}

/// What a run's record keeps of the files a model was given: each one's name, type and size.
pub(crate) fn described(given: &[Given]) -> Json {
    Json::Array(
        given
            .iter()
            .map(|g| json!({ "name": g.file.name, "type": g.file.media_type, "size": g.file.bytes.len() }))
            .collect(),
    )
}

fn base64_of(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// A user message's content: its text, then its files, each in the form the credential's service takes - or why one
/// cannot be sent.
pub(crate) async fn content(credential: &Credential, text: &str, given: &[Given]) -> Result<Json, String> {
    let takes = services::of(credential);
    let messages = credential
        .fields
        .get("api")
        .is_some_and(|a| a.trim() == "messages");
    let mut parts = Vec::with_capacity(given.len() + 1);
    if !text.trim().is_empty() {
        parts.push(json!({ "type": "text", "text": text }));
    }
    let (mut pictures, mut bytes, mut characters) = (0usize, 0usize, 0usize);
    for g in given {
        let (name, media_type) = (&g.file.name, g.file.media_type.as_str());
        bytes += g.file.bytes.len();
        if bytes > takes.request_most {
            return Err(format!(
                "files: more than {} MiB of files in one request, the most {} takes",
                takes.request_most / (1024 * 1024),
                takes.name
            ));
        }
        let data = || base64_of(&g.file.bytes);
        match g.kind {
            Kind::Picture => {
                pictures += 1;
                picture_fits(&takes, name, media_type, g.file.bytes.len(), pictures)?;
                parts.push(if messages {
                    json!({ "type": "image", "source": { "type": "base64", "media_type": media_type, "data": data() } })
                } else {
                    json!({ "type": "image_url", "image_url": { "url": format!("data:{media_type};base64,{}", data()) } })
                });
            }
            Kind::Audio => {
                let format = audio_format(&takes, name, media_type)?;
                parts.push(json!({ "type": "input_audio", "input_audio": { "data": data(), "format": format } }));
            }
            Kind::Video => {
                if !takes.video.contains(&media_type) {
                    return Err(if takes.video.is_empty() {
                        format!(
                            "files: {name} is a video, and {} does not take video in a conversation",
                            takes.name
                        )
                    } else {
                        format!(
                            "files: {name} is a {} video, and {} takes {} video",
                            services::kind_word(media_type),
                            takes.name,
                            services::kinds_said(takes.video)
                        )
                    });
                }
                parts.push(json!({ "type": "video_url", "video_url": { "url": format!("data:{media_type};base64,{}", data()) } }));
            }
            Kind::Pdf if takes.pdf => parts.push(if messages {
                json!({ "type": "document", "title": name, "source": { "type": "base64", "media_type": "application/pdf", "data": data() } })
            } else {
                json!({ "type": "file", "file": { "filename": name, "file_data": format!("data:application/pdf;base64,{}", data()) } })
            }),
            Kind::Pdf | Kind::Text => {
                let read = g.text.get_or_init(|| text_of(g.file.clone())).await.clone()?;
                if g.kind == Kind::Pdf && read.trim().is_empty() {
                    return Err(format!(
                        "files: {name} holds no text (a scanned PDF?), and {} does not read PDFs itself: give it \
                         to a model whose service does (OpenAI, Anthropic, OpenRouter)",
                        takes.name
                    ));
                }
                characters += read.chars().count();
                if characters > MAX_FILE_TEXT {
                    return Err(format!(
                        "files: more than {MAX_FILE_TEXT} characters of text in the files of one call"
                    ));
                }
                parts.push(json!({ "type": "text", "text": format!("The file {name}:\n\n{read}") }));
            }
        }
    }
    Ok(Json::Array(parts))
}

fn picture_fits(
    takes: &Takes,
    name: &str,
    media_type: &str,
    size: usize,
    count: usize,
) -> Result<(), String> {
    if takes.images.is_empty() {
        return Err(format!(
            "files: {name} is a picture, and {} takes text only: choose a model service that takes pictures",
            takes.name
        ));
    }
    if !takes.images.contains(&media_type) {
        return Err(format!(
            "files: {name} is a {} picture, and {} takes {} pictures",
            services::kind_word(media_type),
            takes.name,
            services::kinds_said(takes.images)
        ));
    }
    if size > takes.image_most {
        return Err(format!(
            "files: {name} is {:.1} MB, and {} takes pictures of at most {:.1} MB",
            mb(size),
            takes.name,
            mb(takes.image_most)
        ));
    }
    if count > takes.images_most {
        return Err(format!(
            "files: more than {} pictures in one request, the most {} takes",
            takes.images_most, takes.name
        ));
    }
    Ok(())
}

#[allow(clippy::cast_precision_loss)] // a file's size, far below 2^52
fn mb(bytes: usize) -> f64 {
    bytes as f64 / 1_000_000.0
}

/// The standard's name for an audio file's format, when the service takes it in a conversation.
fn audio_format(takes: &Takes, name: &str, media_type: &str) -> Result<&'static str, String> {
    let format = match media_type {
        "audio/wav" => Some("wav"),
        "audio/mpeg" => Some("mp3"),
        _ => None,
    };
    match format {
        _ if takes.audio.is_empty() => Err(format!(
            "files: {name} is audio, and {} does not take audio in a conversation: transcribe it first (a \
             Transcribe audio step) and give the model its text",
            takes.name
        )),
        Some(f) if takes.audio.contains(&f) => Ok(f),
        _ => Err(format!(
            "files: {name} is {} audio, and {} takes WAV and MP3 audio in a conversation: transcribe it first (a \
             Transcribe audio step), which takes more kinds",
            services::kind_word(media_type),
            takes.name
        )),
    }
}

/// A request for a model, its last user message given the files.
pub(crate) async fn attach(
    request: &mut HttpRequest,
    credential: &Credential,
    given: &[Given],
) -> Result<(), String> {
    if given.is_empty() {
        return Ok(());
    }
    let Some((kind, bytes)) = request.body.as_ref() else {
        return Ok(());
    };
    let mut body: Json = serde_json::from_slice(bytes).map_err(|_| "the model's request is not JSON")?;
    let kind = kind.clone();
    let last_user = body
        .get_mut("messages")
        .and_then(Json::as_array_mut)
        .and_then(|m| {
            m.iter_mut()
                .rev()
                .find(|m| m.get("role").and_then(Json::as_str) == Some("user"))
        })
        .ok_or("files: the request has no message for the files to go with")?;
    let said = match last_user.get("content") {
        Some(Json::String(s)) => s.clone(),
        _ => String::new(),
    };
    let content = content(credential, &said, given).await?;
    crate::apps::put(last_user, "content", content);
    request.body = Some((kind, body.to_string().into_bytes()));
    Ok(())
}

/// The mark an agent's conversation puts on the message its files go with (`"files": true`), kept through the
/// translation into either shape ([`crate::agent`]'s wire): here the message (or block) gets the files instead.
pub(crate) const MARK: &str = "files";

/// A request for a model, the message (or block) marked [`MARK`] given the files; the mark taken away.
pub(crate) async fn fill_marked(
    request: &mut HttpRequest,
    credential: &Credential,
    given: &[Given],
) -> Result<(), String> {
    // An agent marks its input only when it has files.
    if given.is_empty() {
        return Ok(());
    }
    let Some((kind, bytes)) = request.body.as_ref() else {
        return Ok(());
    };
    let mut body: Json = serde_json::from_slice(bytes).map_err(|_| "the model's request is not JSON")?;
    let kind = kind.clone();
    let Some(messages) = body.get_mut("messages").and_then(Json::as_array_mut) else {
        return Ok(());
    };
    for message in messages.iter_mut() {
        let Some(fields) = message.as_object_mut() else {
            continue;
        };
        if fields.remove(MARK).is_some() {
            let said = fields
                .get("content")
                .and_then(Json::as_str)
                .unwrap_or_default()
                .to_owned();
            fields.insert("content".to_owned(), content(credential, &said, given).await?);
            continue;
        }
        let Some(Json::Array(blocks)) = fields.get_mut("content") else {
            continue;
        };
        let Some(at) = blocks.iter().position(|b| b.get(MARK).is_some()) else {
            continue;
        };
        let said = blocks
            .get(at)
            .and_then(|b| b.get("text"))
            .and_then(Json::as_str)
            .unwrap_or_default()
            .to_owned();
        let Json::Array(parts) = content(credential, &said, given).await? else {
            continue;
        };
        blocks.splice(at..=at, parts);
    }
    request.body = Some((kind, body.to_string().into_bytes()));
    Ok(())
}

/// A request shown, not sent (a test run's): the files' Base64 said by its size, not written out.
pub(crate) fn elide(shown: &mut Json) {
    match shown {
        Json::String(s) if s.len() > 2_048 => {
            let data = s
                .split_once(";base64,")
                .filter(|(head, _)| head.starts_with("data:"))
                .map_or(s.as_str(), |(_, rest)| rest);
            let base64 = data
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='));
            if base64 {
                *s = format!("({} characters of Base64)", data.len());
            }
        }
        Json::Array(items) => items.iter_mut().for_each(elide),
        Json::Object(fields) => fields.values_mut().for_each(elide),
        _ => {}
    }
}

#[cfg(test)]
mod tests;
