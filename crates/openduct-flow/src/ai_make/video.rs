// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `make_video`: a video made by a model from a description - and from a picture to start from, and one to end on -
//! as a run file. Made on the services that document a way to in their own API (each read 2026-12-13):
//!
//! - Google's Gemini API: Gemini Omni Flash, through the Interactions API (aistudio.google.com/docs/omni,
//!   /docs/background-execution, /api-reference/interactions-api). `POST /v1beta/interactions` with
//!   `background: true` and `response_format: {type: video, aspect_ratio, resolution, duration}` answers at once with
//!   the interaction's `id`; `GET /v1beta/interactions/{id}` says `in_progress` until it is `completed` - the video
//!   then in its `model_output` step, as Base64 (`data`) or an address (`uri`) - or `failed`, with `errors`.
//!   `POST /v1beta/interactions/{id}/cancel` stops one still running. Signed with `x-goog-api-key`. Veo is no longer
//!   offered through the Gemini API: its previews there were shut down on 2026-10-22, for Gemini Omni Flash.
//! - xAI (docs.grok.com/developers/rest-api-reference/inference/videos, /model-capabilities/video/generation):
//!   `POST /v1/videos/generations` answers a `request_id`; `GET /v1/videos/{request_id}` says `pending` until `done` -
//!   the video at a temporary `video.url` - or `failed`, with `error`. xAI documents no way to cancel one.
//!
//! Both check every 5 seconds in their own examples, and so does this step. How the run waits between checks is the
//! run's ([`crate::run`]): a workflow's own run waits on the log, not in memory.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

use super::{Fields, MAX_PROMPT, as_json, decoded, model, put, refusal, text};
use crate::apps::Credential;
use crate::files::{FileData, RunFiles};
use crate::run::{Effects, HttpRequest};

/// How often a job is checked: what both services' examples do.
pub(crate) const EVERY: Duration = Duration::from_secs(5);
/// How long a step waits for its video unless it says, and the longest it may say.
pub(crate) const TIMEOUT: Duration = Duration::from_secs(600);
pub(crate) const MOST_TIMEOUT: Duration = Duration::from_secs(3600);
/// The services that make videos, as a refusal names them.
pub(crate) const OFFERED: &str = "Google Gemini (Gemini Omni Flash) or xAI (Grok Imagine)";

const GEMINI_RATIOS: &[&str] = &["16:9", "9:16"];
const GEMINI_RESOLUTIONS: &[&str] = &["360p", "720p", "1080p", "4k"];
const GEMINI_PICTURES: &[&str] = &[
    "image/png",
    "image/jpeg",
    "image/webp",
    "image/heic",
    "image/heif",
];
const XAI_RATIOS: &[&str] = &["1:1", "16:9", "9:16", "4:3", "3:4", "3:2", "2:3", "21:9", "5:2"];
const XAI_RESOLUTIONS: &[&str] = &["480p", "720p", "1080p"];
const XAI_PICTURES: &[&str] = &["image/png", "image/jpeg", "image/webp"];

/// A service that makes videos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Service {
    Gemini,
    Xai,
}

impl Service {
    fn of(id: &str) -> Result<Self, String> {
        match id {
            "gemini" => Ok(Self::Gemini),
            "xai" => Ok(Self::Xai),
            other => Err(format!(
                "{other} does not make videos through an API this step uses: use a credential of {OFFERED}"
            )),
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Gemini => "gemini",
            Self::Xai => "xai",
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Gemini => "Google Gemini",
            Self::Xai => "xAI",
        }
    }
}

/// A video asked for and not yet made: what checking on it, and going on after a wait, need.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Job {
    /// `gemini` or `xai`.
    pub(crate) service: String,
    /// The service's id for it: the interaction's, the request's.
    pub(crate) id: String,
    pub(crate) model: String,
    /// The file's name, without its extension.
    pub(crate) name: String,
    /// When it was asked for (milliseconds since 1970), and how long the step waits for it.
    pub(crate) since: i64,
    pub(crate) timeout_ms: i64,
    /// How many times it was checked.
    #[serde(default)]
    pub(crate) checks: u32,
}

impl Job {
    /// How long it has been waited for: by the clock, or - where waits take no time, as in a test - by the checks.
    pub(crate) fn waited_ms(&self, now: i64) -> i64 {
        let counted = i64::from(self.checks).saturating_mul(ms(EVERY));
        now.saturating_sub(self.since).max(counted)
    }

    pub(crate) fn service(&self) -> Result<Service, String> {
        Service::of(&self.service)
    }

    /// As a waiting run keeps it ([`crate::waits::Waiting::held`]).
    pub(crate) fn held(&self) -> Json {
        json!({ "video": self })
    }

    /// From what a waiting run kept.
    pub(crate) fn of_held(held: Option<&Json>) -> Result<Self, String> {
        held.and_then(|h| h.get("video"))
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .ok_or_else(|| "this run went on without the video it was waiting for".to_owned())
    }
}

/// What asking for a video came to.
pub(crate) enum Started {
    /// A test run's or a preview's: the request shown, a stand-in file made.
    Shown(Json),
    /// A job the service is working on.
    Job(Job),
}

/// What one check of a job found.
pub(crate) enum Checked {
    /// Still being made.
    Making,
    /// The service could not be reached, or was busy: checked again at the next time.
    Missed(String),
    /// Made: the step's result, its file kept.
    Made(Json),
}

/// The service a credential reaches, when it makes videos.
pub(crate) fn service_of(credential: &Credential) -> Result<Service, String> {
    super::way("make_video", credential)?;
    Service::of(&crate::ai_media::services::id(credential))
}

/// What the step asks for, read and checked for its service before anything is sent.
struct Asked {
    prompt: String,
    first: Option<FileData>,
    last: Option<FileData>,
    aspect_ratio: String,
    resolution: String,
    seconds: Option<u64>,
    audio: Option<bool>,
}

/// Asks for the video: its settings checked for the service first, its description masked as every model's
/// request is. A test run and a preview send nothing, and stand in with a file that says what it is.
pub(crate) async fn start(
    effects: &dyn Effects,
    files: &RunFiles,
    credential: &Credential,
    fields: &Fields,
) -> Result<Started, String> {
    let service = service_of(credential)?;
    let model = model(fields)?;
    let timeout_ms = ms(timeout(fields)?);
    let asked = asked(effects, files, fields, service).await?;
    let request = match service {
        Service::Gemini => request(
            false,
            "POST",
            format!("{}/interactions", gemini_base(credential)?),
            gemini_headers(credential)?,
            Some(&gemini_body(&model, &asked)),
        ),
        Service::Xai => request(
            false,
            "POST",
            format!("{}/videos/generations", crate::ai::base(credential)?),
            crate::ai::headers(credential)?,
            Some(&xai_body(&model, &asked)),
        ),
    };
    let answer = as_json(&crate::masking::send(effects, request).await?);
    let name = name_of(fields);
    if answer.get("test").is_some() {
        // A stand-in for the video, a few words and not a video, so that what is done with it is tried too.
        let file = files
            .make(
                effects,
                &format!("{name}.mp4"),
                "video/mp4",
                b"(the video, in a real run)".to_vec(),
            )
            .await?;
        let mut shown = answer;
        put(&mut shown, "file", as_json(&file));
        return Ok(Started::Shown(shown));
    }
    let status = answer.get("status").and_then(Json::as_u64).unwrap_or(0);
    let body = answer.get("body").unwrap_or(&Json::Null);
    if !(200..300).contains(&status) {
        return Err(format!("{}: {}", service.name(), refusal(status, body)));
    }
    let id = match service {
        Service::Gemini => {
            if body.get("status").and_then(Json::as_str) == Some("failed") {
                return Err(gemini_failure(body));
            }
            body.get("id")
        }
        Service::Xai => body.get("request_id"),
    }
    .and_then(Json::as_str)
    .filter(|id| !id.trim().is_empty())
    .ok_or_else(|| format!("{}'s answer holds no id to check the video by", service.name()))?;
    Ok(Started::Job(Job {
        service: service.id().to_owned(),
        id: id.to_owned(),
        model,
        name,
        since: crate::runner::now_ms(),
        timeout_ms,
        checks: 0,
    }))
}

/// Checks a job once: still being made, missed, or made - its video then fetched and kept as a run file.
pub(crate) async fn check(
    effects: &dyn Effects,
    files: &RunFiles,
    credential: &Credential,
    job: &Job,
) -> Result<Checked, String> {
    let service = job.service()?;
    let id = address_part(&job.id);
    let request = match service {
        Service::Gemini => request(
            true,
            "GET",
            format!("{}/interactions/{id}", gemini_base(credential)?),
            gemini_headers(credential)?,
            None,
        ),
        Service::Xai => request(
            true,
            "GET",
            format!("{}/videos/{id}", crate::ai::base(credential)?),
            crate::ai::headers(credential)?,
            None,
        ),
    };
    let answer = match effects.http(request).await {
        Ok(answer) => as_json(&answer),
        // Gemini gives the finished video as Base64 in its answer: one too large for an answer is too large here.
        Err(e) if e.contains("an answer of more than") => {
            return Err(format!(
                "{} made the video, and it is larger than this step can take in ({} MB): ask for a lower resolution \
                 or a shorter video",
                service.name(),
                crate::files::MAX_FILE / 1024 / 1024
            ));
        }
        Err(e) => return Ok(Checked::Missed(e)),
    };
    let status = answer.get("status").and_then(Json::as_u64).unwrap_or(0);
    let body = answer.get("body").unwrap_or(&Json::Null);
    if status == 429 || status >= 500 {
        return Ok(Checked::Missed(refusal(status, body)));
    }
    if !(200..300).contains(&status) {
        return Err(format!("{}: {}", service.name(), refusal(status, body)));
    }
    let (bytes, said, more) = match service {
        Service::Gemini => match body.get("status").and_then(Json::as_str).unwrap_or_default() {
            "in_progress" => return Ok(Checked::Making),
            "completed" => gemini_video(effects, credential, body).await?,
            "failed" => return Err(gemini_failure(body)),
            "cancelled" => return Err("Google Gemini says the video was cancelled".to_owned()),
            other => {
                return Err(format!(
                    "Google Gemini stopped at {other:?} without a video{}",
                    said_instead(body)
                ));
            }
        },
        Service::Xai => match body.get("status").and_then(Json::as_str).unwrap_or_default() {
            "pending" => return Ok(Checked::Making),
            "done" => xai_video(effects, body).await?,
            "failed" => {
                let why = body
                    .pointer("/error/message")
                    .and_then(Json::as_str)
                    .unwrap_or("no reason given");
                return Err(format!("xAI could not make the video: {why}"));
            }
            other => return Err(format!("xAI answered {other:?} without a video")),
        },
    };
    let media_type = video_type(&bytes, &said);
    let file = files
        .make(
            effects,
            &format!("{}.{}", job.name, extension(media_type)),
            media_type,
            bytes,
        )
        .await?;
    let mut made = json!({
        "file": as_json(&file),
        "id": job.id,
        "status": "done",
        "model": body.get("model").and_then(Json::as_str).unwrap_or(&job.model),
    });
    if let Json::Object(more) = more {
        for (name, value) in more {
            put(&mut made, &name, value);
        }
    }
    if let Some(usage) = body.get("usage").filter(|u| !u.is_null()) {
        put(&mut made, "usage", usage.clone());
    }
    Ok(Checked::Made(made))
}

/// Stops a job still being made, where the service documents a way to: whether it took the request, or None where
/// it has none (xAI).
pub(crate) async fn cancel(effects: &dyn Effects, credential: &Credential, job: &Job) -> Option<bool> {
    if job.service().ok()? != Service::Gemini {
        return None;
    }
    let url = format!(
        "{}/interactions/{}/cancel",
        gemini_base(credential).ok()?,
        address_part(&job.id)
    );
    let headers = gemini_headers(credential).ok()?;
    let answer = effects
        .http(request(false, "POST", url, headers, None))
        .await
        .ok()?;
    let status = as_json(&answer).get("status").and_then(Json::as_u64).unwrap_or(0);
    Some((200..300).contains(&status))
}

/// Why a step gives up on its video, not made `within` its time, having asked the service to stop it where it can.
pub(crate) async fn given_up(
    effects: &dyn Effects,
    credential: &Credential,
    job: &Job,
    within: Duration,
) -> String {
    let name = job.service().map_or("the service", Service::name);
    let stopped = match cancel(effects, credential, job).await {
        Some(true) => "it was cancelled",
        Some(false) => "it could not be cancelled, and may still be made and charged",
        None => "xAI documents no way to cancel one, so it may still be made and charged",
    };
    format!(
        "no video within {}: {name} was still making it (id {}) - {stopped}. A longer timeout gives it more time",
        shown(within),
        job.id
    )
}

// What the step asks for.

async fn asked(
    effects: &dyn Effects,
    files: &RunFiles,
    fields: &Fields,
    service: Service,
) -> Result<Asked, String> {
    let (ratios, resolutions, pictures, shortest) = match service {
        Service::Gemini => (GEMINI_RATIOS, GEMINI_RESOLUTIONS, GEMINI_PICTURES, 3),
        Service::Xai => (XAI_RATIOS, XAI_RESOLUTIONS, XAI_PICTURES, 1),
    };
    let first = picture(effects, files, fields, "image", pictures).await?;
    let last = picture(effects, files, fields, "last_image", pictures).await?;
    let prompt = text(fields, "prompt").trim().to_owned();
    // xAI makes a video from a pinned frame alone; Gemini is told what to make.
    if prompt.is_empty() && (service == Service::Gemini || (first.is_none() && last.is_none())) {
        return Err("prompt: what the video shows".to_owned());
    }
    let length = prompt.chars().count();
    if length > MAX_PROMPT {
        return Err(format!(
            "prompt: {length} characters, and a video's description is at most {MAX_PROMPT}"
        ));
    }
    if !text(fields, "negative_prompt").trim().is_empty() {
        return Err(format!(
            "negative_prompt: {} takes none - say what to leave out in the prompt itself (\"no text on screen\")",
            match service {
                Service::Gemini => "Gemini Omni Flash",
                Service::Xai => "xAI's video API",
            }
        ));
    }
    let aspect_ratio = text(fields, "aspect_ratio").trim().to_owned();
    if !aspect_ratio.is_empty() && !ratios.contains(&aspect_ratio.as_str()) {
        return Err(format!(
            "aspect_ratio: {} takes {} - not {aspect_ratio:?}",
            service.name(),
            ratios.join(", ")
        ));
    }
    let resolution = text(fields, "resolution").trim().to_ascii_lowercase();
    if !resolution.is_empty() && !resolutions.contains(&resolution.as_str()) {
        return Err(format!(
            "resolution: {} takes {} - not {resolution:?}",
            service.name(),
            resolutions.join(", ")
        ));
    }
    let seconds = seconds(fields)?;
    // Gemini's first and last frames make a video of 3 to 10 seconds; one picture, or none, up to 15.
    let longest = if service == Service::Gemini && last.is_some() {
        10
    } else {
        15
    };
    if let Some(s) = seconds
        && !(shortest..=longest).contains(&s)
    {
        return Err(format!(
            "duration: {} makes {shortest} to {longest} seconds{} - not {s}",
            service.name(),
            if longest == 10 {
                " from a first and a last frame"
            } else {
                ""
            }
        ));
    }
    let audio = match fields.get("audio").map(crate::template::as_text) {
        None => None,
        Some(t) if t.trim().is_empty() => None,
        Some(t) => match t.trim() {
            "true" => Some(true),
            "false" => Some(false),
            other => return Err(format!("audio: true or false - not {other:?}")),
        },
    };
    if service == Service::Gemini {
        if audio == Some(false) {
            return Err(
                "audio: Gemini Omni Flash always makes its videos with sound, and has no setting to leave it out - say \
                 in the prompt what is heard (\"no music, no dialogue\")"
                    .to_owned(),
            );
        }
        if last.is_some() && first.is_none() {
            return Err("last_image: Gemini takes a last frame with a first one - give image too".to_owned());
        }
    }
    Ok(Asked {
        prompt,
        first,
        last,
        aspect_ratio,
        resolution,
        seconds,
        audio,
    })
}

/// A picture the step names (`image`, `last_image`): a file of the run, of a kind the service takes.
async fn picture(
    effects: &dyn Effects,
    files: &RunFiles,
    fields: &Fields,
    name: &str,
    takes: &[&str],
) -> Result<Option<FileData>, String> {
    let Some(value) = fields.get(name) else {
        return Ok(None);
    };
    if matches!(value, openduct_expr::Value::Null) || crate::template::as_text(value).trim().is_empty() {
        return Ok(None);
    }
    let mut file = files
        .read(effects, value)
        .await
        .map_err(|e| format!("{name}: {e}"))?;
    file.media_type = crate::ai_media::plain_type(&file);
    if !takes.contains(&file.media_type.as_str()) {
        return Err(format!(
            "{name}: {} is {}, and the service takes {}",
            file.name,
            if file.media_type.is_empty() {
                "of no known type"
            } else {
                &file.media_type
            },
            takes.join(", ")
        ));
    }
    Ok(Some(file))
}

/// `duration`: whole seconds, written as 8 or 8s.
fn seconds(fields: &Fields) -> Result<Option<u64>, String> {
    let Some(value) = fields.get("duration") else {
        return Ok(None);
    };
    let t = crate::template::as_text(value);
    let t = t.trim();
    if t.is_empty() {
        return Ok(None);
    }
    t.strip_suffix('s')
        .unwrap_or(t)
        .trim()
        .parse::<u64>()
        .map(Some)
        .map_err(|_| format!("duration: the video's length in seconds, as 8 - not {t:?}"))
}

/// `timeout`: how long the step waits for its video.
fn timeout(fields: &Fields) -> Result<Duration, String> {
    let t = text(fields, "timeout");
    if t.trim().is_empty() {
        return Ok(TIMEOUT);
    }
    match crate::model::duration(&t) {
        Some(d) if (EVERY..=MOST_TIMEOUT).contains(&d) => Ok(d),
        _ => Err(format!(
            "timeout: how long to wait for the video, 5s to {} - not {:?}",
            shown(MOST_TIMEOUT),
            t.trim()
        )),
    }
}

/// The video file's name, without its extension: `video` unless the step says.
fn name_of(fields: &Fields) -> String {
    let name = text(fields, "name");
    if name.trim().is_empty() {
        "video".to_owned()
    } else {
        name.trim().to_owned()
    }
}

// Google's Gemini API.

/// Gemini's own API: the credential reaches its OpenAI-compatible one (`.../v1beta/openai`), under it.
fn gemini_base(credential: &Credential) -> Result<String, String> {
    let base = crate::ai::base(credential)?;
    Ok(base.strip_suffix("/openai").unwrap_or(&base).to_owned())
}

/// Gemini's own API takes its key in `x-goog-api-key`, not as a bearer token.
fn gemini_headers(credential: &Credential) -> Result<Vec<(String, String)>, String> {
    Ok(crate::ai::headers(credential)?
        .into_iter()
        .map(|(name, value)| match name.as_str() {
            "authorization" => (
                "x-goog-api-key".to_owned(),
                value.strip_prefix("Bearer ").unwrap_or(&value).to_owned(),
            ),
            _ => (name, value),
        })
        .collect())
}

fn gemini_body(model: &str, asked: &Asked) -> Json {
    let mut format = json!({ "type": "video" });
    if !asked.aspect_ratio.is_empty() {
        put(&mut format, "aspect_ratio", json!(asked.aspect_ratio));
    }
    if !asked.resolution.is_empty() {
        put(&mut format, "resolution", json!(asked.resolution));
    }
    if let Some(s) = asked.seconds {
        put(&mut format, "duration", json!(format!("{s}s")));
    }
    // A picture is the first frame; two are the first and the last, before the words.
    let pictures: Vec<Json> = [&asked.first, &asked.last]
        .into_iter()
        .flatten()
        .map(|f| json!({ "type": "image", "data": base64_of(f), "mime_type": f.media_type }))
        .collect();
    let input = if pictures.is_empty() {
        json!(asked.prompt)
    } else {
        let mut parts = pictures;
        parts.push(json!({ "type": "text", "text": asked.prompt }));
        Json::Array(parts)
    };
    json!({ "model": model, "input": input, "response_format": format, "background": true })
}

/// Why Gemini says an interaction failed: its errors' messages.
fn gemini_failure(body: &Json) -> String {
    let said: Vec<&str> = body
        .get("errors")
        .and_then(Json::as_array)
        .map(|errors| {
            errors
                .iter()
                .filter_map(|e| e.get("message").and_then(Json::as_str))
                .collect()
        })
        .unwrap_or_default();
    if said.is_empty() {
        "Google Gemini could not make the video: no reason given".to_owned()
    } else {
        format!("Google Gemini could not make the video: {}", said.join("; "))
    }
}

/// What a finished interaction says in words, when it holds no video: the model's refusal, most often.
fn said_instead(body: &Json) -> String {
    let said: Vec<&str> = body
        .get("steps")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter(|s| s.get("type").and_then(Json::as_str) == Some("model_output"))
        .filter_map(|s| s.get("content").and_then(Json::as_array))
        .flatten()
        .filter(|c| c.get("type").and_then(Json::as_str) == Some("text"))
        .filter_map(|c| c.get("text").and_then(Json::as_str))
        .collect();
    if said.is_empty() {
        String::new()
    } else {
        format!(": {}", said.join(" ").chars().take(300).collect::<String>())
    }
}

/// The video of a completed interaction: in its last `model_output` step, as Base64 or at an address of Google's.
async fn gemini_video(
    effects: &dyn Effects,
    credential: &Credential,
    body: &Json,
) -> Result<(Vec<u8>, String, Json), String> {
    let video = body
        .get("steps")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .rev()
        .filter(|s| s.get("type").and_then(Json::as_str) == Some("model_output"))
        .filter_map(|s| s.get("content").and_then(Json::as_array))
        .flatten()
        .find(|c| c.get("type").and_then(Json::as_str) == Some("video"))
        .ok_or_else(|| format!("Google Gemini finished without a video{}", said_instead(body)))?;
    let said = video
        .get("mime_type")
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_owned();
    let bytes = match (
        video.get("data").and_then(Json::as_str),
        video.get("uri").and_then(Json::as_str),
    ) {
        (Some(data), _) => decoded(data, "the video")?,
        // An address of Google's own API is read with the key; no other is.
        (None, Some(uri)) if uri.starts_with("https://generativelanguage.googleapis.com/") => {
            fetched(effects, uri, gemini_headers(credential)?).await?.0
        }
        (None, Some(_)) => return Err("Google Gemini gave the video at an address not its own".to_owned()),
        _ => return Err("Google Gemini gave the video with neither its bytes nor an address".to_owned()),
    };
    Ok((bytes, said, Json::Null))
}

// xAI.

fn xai_body(model: &str, asked: &Asked) -> Json {
    let mut body = json!({ "model": model });
    if !asked.prompt.is_empty() {
        put(&mut body, "prompt", json!(asked.prompt));
    }
    if let Some(s) = asked.seconds {
        put(&mut body, "duration", json!(s));
    }
    if !asked.aspect_ratio.is_empty() {
        put(&mut body, "aspect_ratio", json!(asked.aspect_ratio));
    }
    if !asked.resolution.is_empty() {
        put(&mut body, "resolution", json!(asked.resolution));
    }
    // A picture goes as a data address: the first frame, and the last.
    if let Some(f) = &asked.first {
        put(&mut body, "image", json!({ "url": data_url(f) }));
    }
    if let Some(f) = &asked.last {
        put(&mut body, "last_frame", json!({ "url": data_url(f) }));
    }
    // Sound is made unless the step says not.
    if asked.audio == Some(false) {
        put(&mut body, "generate_audio", json!(false));
    }
    body
}

/// The video of a request that is done: fetched from the temporary address xAI gives.
async fn xai_video(effects: &dyn Effects, body: &Json) -> Result<(Vec<u8>, String, Json), String> {
    let url = body
        .pointer("/video/url")
        .and_then(Json::as_str)
        .filter(|u| !u.is_empty());
    let Some(url) = url else {
        return Err(
            if body.pointer("/video/respect_moderation").and_then(Json::as_bool) == Some(false) {
                "xAI held the video back: it did not pass xAI's moderation".to_owned()
            } else {
                "xAI's answer holds no address for the video".to_owned()
            },
        );
    };
    let (bytes, said) = fetched(effects, url, Vec::new()).await?;
    let more = match body.pointer("/video/duration") {
        Some(d) if !d.is_null() => json!({ "duration": d }),
        _ => Json::Null,
    };
    Ok((bytes, said, more))
}

// Requests and files.

fn request(
    read: bool,
    method: &str,
    url: String,
    headers: Vec<(String, String)>,
    body: Option<&Json>,
) -> HttpRequest {
    HttpRequest {
        read,
        method: method.to_owned(),
        url,
        headers,
        query: Vec::new(),
        body: body.map(|b| ("application/json".to_owned(), b.to_string().into_bytes())),
        timeout: Duration::from_secs(60),
    }
}

/// A video fetched from where the service keeps it: its bytes and the type it was sent as.
async fn fetched(
    effects: &dyn Effects,
    url: &str,
    headers: Vec<(String, String)>,
) -> Result<(Vec<u8>, String), String> {
    if !url.starts_with("https://") {
        return Err("the video came at an address that is not https".to_owned());
    }
    let raw = effects
        .http_bytes(HttpRequest {
            read: true,
            method: "GET".to_owned(),
            url: url.to_owned(),
            headers,
            query: Vec::new(),
            body: None,
            timeout: Duration::from_secs(120),
        })
        .await
        .map_err(|e| format!("the video could not be fetched: {e}"))?;
    let answer = as_json(&raw.answer);
    let status = answer.get("status").and_then(Json::as_u64).unwrap_or(0);
    match raw.body {
        Some(bytes) if (200..300).contains(&status) && !bytes.is_empty() => {
            let said = answer
                .pointer("/headers/content-type")
                .and_then(Json::as_str)
                .unwrap_or_default()
                .to_owned();
            Ok((bytes, said))
        }
        _ => Err(format!(
            "the video could not be fetched: its address answered {status}"
        )),
    }
}

/// A video's media type: by its first bytes, else as it was said to be, else MP4 (what both services make).
fn video_type(bytes: &[u8], said: &str) -> &'static str {
    if bytes.get(4..8) == Some(b"ftyp".as_slice()) {
        return if bytes.get(8..10) == Some(b"qt".as_slice()) {
            "video/quicktime"
        } else {
            "video/mp4"
        };
    }
    if bytes.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return "video/webm";
    }
    match said.split(';').next().unwrap_or_default().trim() {
        "video/webm" => "video/webm",
        "video/quicktime" => "video/quicktime",
        _ => "video/mp4",
    }
}

fn extension(media_type: &str) -> &'static str {
    match media_type {
        "video/webm" => "webm",
        "video/quicktime" => "mov",
        _ => "mp4",
    }
}

fn base64_of(file: &FileData) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(file.bytes.as_slice())
}

fn data_url(file: &FileData) -> String {
    format!("data:{};base64,{}", file.media_type, base64_of(file))
}

/// An id as a part of an address: one that would lead elsewhere is not sent.
fn address_part(id: &str) -> String {
    id.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect()
}

fn ms(d: Duration) -> i64 {
    i64::try_from(d.as_millis()).unwrap_or(i64::MAX)
}

/// A time as a person says it: `10m`, `90s`.
pub(crate) fn shown(d: Duration) -> String {
    let s = d.as_secs();
    match s {
        s if s % 3600 == 0 && s > 0 => format!("{}h", s / 3600),
        s if s % 60 == 0 && s > 0 => format!("{}m", s / 60),
        s => format!("{s}s"),
    }
}

#[cfg(test)]
#[path = "video_tests.rs"]
mod tests;
