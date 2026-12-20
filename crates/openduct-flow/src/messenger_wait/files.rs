// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Files sent with a question (`via.files`): the picture, video or document an approval is about, shown with it in
//! the messenger - each in its own way:
//! - **Telegram:** the file itself (a photo, a video, or a document), the question its caption and its buttons under
//!   it; with more than one file, or words longer than a caption takes, the files first and the question after.
//! - **Slack:** the question, then each file uploaded in its thread: Slack shares an upload a moment later and gives no
//!   message to put buttons under.
//! - **Discord** (a bot): the files attached to the question's message, its buttons under it.
//! - **WhatsApp:** each file uploaded and sent as its own message, then the question.
//! - **E-mail:** attached.
//! - **Teams, Google Chat, a webhook's credential:** a link to each - their messages carry no file of a run.
//!
//! A file larger than its messenger takes goes by a link the studio serves until the question expires (7 days at
//! most), when its admin turned file links on; without them, the message names it as too large to send.

use std::time::Duration;

use openduct_expr::{Env, Value};
use serde_json::{Value as Json, json};

use super::{Asking, Messenger, Via};
use crate::files::{FileData, RunFiles, share};
use crate::run::Effects;

/// The most files a question carries.
pub(crate) const MAX_FILES: usize = 4;

const MB: usize = 1_000_000;
const MIB: usize = 1024 * 1024;

/// Whether a file is shown as a picture where a messenger shows one.
fn is_picture(media_type: &str) -> bool {
    matches!(media_type, "image/jpeg" | "image/png" | "image/webp")
}

/// Whether a file is shown as a video.
fn is_video(media_type: &str) -> bool {
    media_type == "video/mp4"
}

/// The largest file a messenger takes by upload, with what says so; `None`: it takes none (a link instead). `kind` is
/// the credential's.
pub(crate) fn largest(messenger: Messenger, kind: &str, media_type: &str) -> Option<usize> {
    if kind.ends_with("_webhook") {
        return None;
    }
    Some(match messenger {
        // core.telegram.org/bots/api#sending-files: photos up to 10 MB, other files up to 50 MB, by upload.
        Messenger::Telegram if is_picture(media_type) => 10 * MB,
        Messenger::Telegram => 50 * MB,
        // api.slack.com/methods/files.getUploadURLExternal: up to 1 GB.
        Messenger::Slack => 1_000 * MB,
        // discord.com/developers/docs/reference#uploading-files: 10 MiB, unless the server is boosted.
        Messenger::Discord => 10 * MIB,
        // developers.facebook.com/docs/whatsapp/cloud-api/reference/media#supported-media-types: images 5 MB,
        // video and audio 16 MB, documents 100 MB.
        Messenger::WhatsApp if media_type.starts_with("image/") => 5 * MB,
        Messenger::WhatsApp if media_type.starts_with("video/") || media_type.starts_with("audio/") => {
            16 * MB
        }
        Messenger::WhatsApp => 100 * MB,
        // As an `email` step attaches: what most mail servers take, in all.
        Messenger::Email => crate::email::MAX_ATTACHED,
        Messenger::Teams | Messenger::GoogleChat => return None,
    })
}

/// A file sent with the question, by upload: its value (what an app's action takes) and its bytes.
#[derive(Debug, Clone)]
pub(crate) struct Upload {
    pub value: Json,
    pub data: FileData,
}

impl Upload {
    /// How Telegram sends it: `photo`, `video` or `document`.
    pub(crate) fn telegram_as(&self) -> &'static str {
        if is_picture(&self.data.media_type) {
            "photo"
        } else if is_video(&self.data.media_type) {
            "video"
        } else {
            "document"
        }
    }

    /// How WhatsApp sends it: `image`, `video`, `audio` or `document`.
    pub(crate) fn whatsapp_kind(&self) -> &'static str {
        let t = self.data.media_type.as_str();
        if is_picture(t) {
            "image"
        } else if is_video(t) || t == "video/3gpp" {
            "video"
        } else if t.starts_with("audio/") {
            "audio"
        } else {
            "document"
        }
    }
}

/// The files of a question: those it uploads, and lines its message says for the others (a link, or why not).
#[derive(Debug, Clone, Default)]
pub(crate) struct Attached {
    pub uploads: Vec<Upload>,
    pub lines: Vec<String>,
}

fn size_of(bytes: usize) -> String {
    if bytes >= MIB {
        format!("{:.1} MB", bytes as f64 / MIB as f64)
    } else {
        format!("{} KB", bytes.div_ceil(1024))
    }
}

/// The files `via.files` names, worked out from the run: each a run's file (a list gives each of its items).
pub(crate) async fn named(
    effects: &dyn Effects,
    files: &RunFiles,
    via: &Via,
    env: &Env<'_>,
) -> Result<Vec<(Value, FileData)>, String> {
    let mut out = Vec::new();
    for (i, t) in via.files.iter().enumerate() {
        let given = t.value(env).map_err(|e| format!("via.files[{i}]: {e}"))?;
        let items = match given {
            Value::Null => Vec::new(),
            Value::List(items) => items.to_vec(),
            one => vec![one],
        };
        for item in items.into_iter().filter(|v| !matches!(v, Value::Null)) {
            let data = files
                .read(effects, &item)
                .await
                .map_err(|e| format!("via.files[{i}]: {e}"))?;
            out.push((item, data));
        }
    }
    if out.len() > MAX_FILES {
        return Err(format!(
            "via.files: {} files - a question carries at most {MAX_FILES}",
            out.len()
        ));
    }
    Ok(out)
}

/// What is uploaded with the question, and what goes by a link: `kind` is the credential's.
pub(crate) async fn attached(
    effects: &dyn Effects,
    via: &Via,
    kind: &str,
    named: Vec<(Value, FileData)>,
    asking: &Asking<'_>,
) -> Attached {
    let mut out = Attached::default();
    let mut total = 0usize;
    for (value, data) in named {
        let size = data.bytes.len();
        let fits = largest(via.messenger, kind, &data.media_type).is_some_and(|most| {
            // E-mail's is what all its attachments hold together.
            let counted = if via.messenger == Messenger::Email {
                total.saturating_add(size)
            } else {
                size
            };
            counted <= most
        });
        if fits {
            total = total.saturating_add(size);
            let value = serde_json::from_str(&value.to_json()).unwrap_or(Json::Null);
            out.uploads.push(Upload { value, data });
            continue;
        }
        out.lines.push(link(effects, data, asking).await);
    }
    out
}

/// The line that gives a file by its link, for as long as the question waits - or says why there is none.
async fn link(effects: &dyn Effects, file: FileData, asking: &Asking<'_>) -> String {
    let named = format!("{} ({})", file.name, size_of(file.bytes.len()));
    let left = asking.until_ms.saturating_sub(crate::runner::now_ms()).max(0);
    let expires = Duration::from_millis(u64::try_from(left).unwrap_or(0))
        .clamp(share::LEAST_EXPIRES, share::MOST_EXPIRES);
    let asked = share::NewLink {
        file,
        expires,
        downloads: None,
        workflow: asking.workflow.to_owned(),
        step: asking.step.to_owned(),
    };
    match effects.share_file(asked).await {
        Ok(Some(made)) => format!(
            "{named}: {} (until {})",
            made.url,
            crate::runner::iso(made.expires_at)
        ),
        // A test run, a preview: made when it runs.
        Ok(None) => format!("{named}: its link is made when it runs"),
        Err(_) => format!("{named} is too large to send here, and file links are off"),
    }
}

/// Sends the question `(name, inputs)` with its files uploaded, each messenger in its own way: what the messenger
/// answered for the question's message.
pub(crate) async fn send_with(
    effects: &dyn Effects,
    files: &RunFiles,
    (app, via): (&'static crate::app_files::AppDef, &Via),
    (name, inputs): (&str, Json),
    (m, uploads): (&super::Message, &[Upload]),
    env: &Env<'_>,
) -> Result<Value, String> {
    let run = |name: &'static str, inputs: Json| {
        super::run_action(effects, files, (app, &via.credential), name, inputs, env)
    };
    match via.messenger {
        Messenger::Telegram => {
            let text = super::plain(m);
            let buttons = inputs.get("buttons").cloned().unwrap_or(json!([]));
            // One file under a caption the question fits in: the file carries it, and its buttons.
            if let ([one], true) = (uploads, text.chars().count() <= TELEGRAM_CAPTION) {
                return run("send_file", telegram_file(&m.to, one, Some((&text, &buttons)))).await;
            }
            for u in uploads {
                run("send_file", telegram_file(&m.to, u, None)).await?;
            }
            super::run_action(effects, files, (app, &via.credential), name, inputs, env).await
        }
        Messenger::Slack => {
            let answer = super::run_action(effects, files, (app, &via.credential), name, inputs, env).await?;
            let sent: Json = serde_json::from_str(&answer.to_json()).unwrap_or(Json::Null);
            let at = sent.get("answer").unwrap_or(&sent);
            let channel = at.get("channel").cloned().unwrap_or_else(|| json!(m.to));
            for u in uploads {
                let mut inputs = json!({ "channel": channel, "file": u.value });
                if let (Some(ts), Some(fields)) = (at.get("ts"), inputs.as_object_mut()) {
                    fields.insert("thread_ts".to_owned(), ts.clone());
                }
                run("upload_file", inputs).await?;
            }
            Ok(answer)
        }
        Messenger::Discord => run("send_files", discord_files(&inputs, uploads)).await,
        Messenger::WhatsApp => {
            for u in uploads {
                let uploaded = run("upload_media", json!({ "file": u.value })).await?;
                let id = match &uploaded {
                    Value::Record(r) => r.get("id").map(crate::template::as_text).unwrap_or_default(),
                    _ => String::new(),
                };
                let mut media = json!({ "to": m.to, "kind": u.whatsapp_kind(), "media_id": id });
                if let (true, Some(fields)) = (u.whatsapp_kind() == "document", media.as_object_mut()) {
                    fields.insert("filename".to_owned(), json!(u.data.name));
                }
                run("send_media", media).await?;
            }
            super::run_action(effects, files, (app, &via.credential), name, inputs, env).await
        }
        // Their messages take no upload: their files went by a link.
        Messenger::Teams | Messenger::GoogleChat | Messenger::Email => {
            super::run_action(effects, files, (app, &via.credential), name, inputs, env).await
        }
    }
}

/// The longest caption Telegram takes.
const TELEGRAM_CAPTION: usize = 1_024;

/// The inputs of a Telegram `send_file`: the file, its caption and buttons when it carries the question.
pub(crate) fn telegram_file(to: &str, upload: &Upload, caption: Option<(&str, &Json)>) -> Json {
    let mut inputs = json!({ "chat_id": to, "file": upload.value, "as": upload.telegram_as() });
    if let (Some((text, buttons)), Some(fields)) = (caption, inputs.as_object_mut()) {
        fields.insert("caption".to_owned(), json!(text));
        fields.insert("buttons".to_owned(), buttons.clone());
    }
    inputs
}

/// The inputs of a Discord `send_files`: the question's words and buttons, its files attached.
pub(crate) fn discord_files(inputs: &Json, uploads: &[Upload]) -> Json {
    let mut out = json!({
        "channel_id": inputs.get("channel_id").cloned().unwrap_or(Json::Null),
        "text": inputs.get("text").cloned().unwrap_or(Json::Null),
        "components": inputs.get("components").cloned().unwrap_or(json!([])),
    });
    if let Some(fields) = out.as_object_mut() {
        for (i, u) in uploads.iter().enumerate() {
            let name = if i == 0 {
                "file".to_owned()
            } else {
                format!("file_{}", i + 1)
            };
            fields.insert(name, u.value.clone());
        }
    }
    out
}

#[cfg(test)]
#[path = "files_tests.rs"]
mod tests;
