// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What each model service takes beside text, as its own documentation says (read 2026-12-04): the kinds of
//! pictures, audio and video, whether it reads a PDF itself, and its sizes and counts. A service is known by the
//! `provider` the studio keeps with an AI credential, or else by its address; any other service is taken in its API
//! shape's standard form - pictures, and for the chat completions shape `wav` and `mp3` audio - and a PDF is given to
//! it as its text.

use crate::apps::Credential;

const MIB: usize = 1024 * 1024;

/// What one service takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Takes {
    /// Its name, as a person knows it.
    pub(crate) name: &'static str,
    /// The pictures it takes, by media type; none: no pictures.
    pub(crate) images: &'static [&'static str],
    /// The largest picture, in bytes as the file has them.
    pub(crate) image_most: usize,
    /// The most pictures in one request.
    pub(crate) images_most: usize,
    /// It reads a PDF itself (pages as pictures and text); otherwise it is given the PDF's text.
    pub(crate) pdf: bool,
    /// The audio it takes in a conversation, by the standard's format names (`wav`, `mp3`).
    pub(crate) audio: &'static [&'static str],
    /// The video it takes, by media type.
    pub(crate) video: &'static [&'static str],
    /// The most bytes of files in one request.
    pub(crate) request_most: usize,
}

const PICTURES: &[&str] = &["image/png", "image/jpeg", "image/webp", "image/gif"];
const STANDARD_AUDIO: &[&str] = &["wav", "mp3"];

/// The standard's own form, for a service that speaks the chat completions API and is not one of those below.
const OTHER: Takes = Takes {
    name: "this model's service",
    images: PICTURES,
    image_most: 10 * MIB,
    images_most: 20,
    pdf: false,
    audio: STANDARD_AUDIO,
    video: &[],
    request_most: 32 * MIB,
};

/// Which service a credential reaches, by the studio's id for it (`openai`, `anthropic`, `gemini`...): what the
/// studio named it, or what its address says; `other` for any other.
pub(crate) fn id(credential: &Credential) -> String {
    credential
        .fields
        .get("provider")
        .map(|p| p.trim().to_ascii_lowercase())
        .filter(|p| !p.is_empty() && p != "other")
        .unwrap_or_else(|| by_address(credential).to_owned())
}

/// Whether the credential's API is in the messages shape.
pub(crate) fn messages_shape(credential: &Credential) -> bool {
    credential
        .fields
        .get("api")
        .is_some_and(|a| a.trim() == "messages")
}

/// The service a credential reaches: what the studio named it, or what its address says.
pub(crate) fn of(credential: &Credential) -> Takes {
    let id = id(credential);
    let messages = messages_shape(credential);
    match id.as_str() {
        "openai" => Takes {
            name: "OpenAI",
            images_most: 500,
            pdf: true,
            ..OTHER
        },
        "azure" => Takes {
            name: "Azure OpenAI",
            images_most: 500,
            pdf: true,
            ..OTHER
        },
        "anthropic" => ANTHROPIC,
        "gemini" => Takes {
            name: "Google Gemini",
            images: &[
                "image/png",
                "image/jpeg",
                "image/webp",
                "image/heic",
                "image/heif",
            ],
            request_most: 20 * MIB,
            ..OTHER
        },
        "mistral" => Takes {
            name: "Mistral AI",
            images_most: 8,
            audio: &[],
            ..OTHER
        },
        "groq" => Takes {
            name: "Groq",
            images_most: 5,
            audio: &[],
            request_most: 20 * MIB,
            ..OTHER
        },
        "openrouter" => Takes {
            name: "OpenRouter",
            pdf: true,
            video: &["video/mp4", "video/mpeg", "video/quicktime", "video/webm"],
            ..OTHER
        },
        "together" => Takes {
            name: "Together AI",
            audio: &[],
            ..OTHER
        },
        "xai" => Takes {
            name: "xAI",
            images: &["image/png", "image/jpeg", "image/webp"],
            audio: &[],
            ..OTHER
        },
        "deepseek" => TEXT_ONLY_DEEPSEEK,
        "bedrock" => Takes {
            name: "Amazon Bedrock's OpenAI-compatible endpoint",
            ..TEXT_ONLY_DEEPSEEK
        },
        "ollama" => Takes {
            name: "Ollama",
            audio: &[],
            ..OTHER
        },
        "lmstudio" => Takes {
            name: "LM Studio",
            audio: &[],
            ..OTHER
        },
        _ if messages => Takes {
            name: "this model's service",
            ..ANTHROPIC
        },
        _ => OTHER,
    }
}

const ANTHROPIC: Takes = Takes {
    name: "Anthropic",
    images: &["image/jpeg", "image/png", "image/gif", "image/webp"],
    // 10 MB a picture once in Base64, which is four bytes for every three.
    image_most: 10_000_000 / 4 * 3,
    images_most: 100,
    pdf: true,
    audio: &[],
    video: &[],
    request_most: 32 * MIB,
};

const TEXT_ONLY_DEEPSEEK: Takes = Takes {
    name: "DeepSeek",
    images: &[],
    image_most: 0,
    images_most: 0,
    pdf: false,
    audio: &[],
    video: &[],
    request_most: 32 * MIB,
};

/// A well-known service by its address's host; `other` when it is none of them.
fn by_address(credential: &Credential) -> &'static str {
    let base = credential
        .fields
        .get("base_url")
        .map(|b| b.trim().to_ascii_lowercase())
        .unwrap_or_default();
    let host = base
        .split("://")
        .nth(1)
        .unwrap_or(&base)
        .split(['/', ':'])
        .next()
        .unwrap_or_default()
        .to_owned();
    let is = |name: &str| host == name || host.ends_with(&format!(".{name}"));
    if is("api.openai.com") {
        "openai"
    } else if is("openai.azure.com") {
        "azure"
    } else if is("api.anthropic.com") {
        "anthropic"
    } else if is("generativelanguage.googleapis.com") {
        "gemini"
    } else if is("api.mistral.ai") {
        "mistral"
    } else if is("api.groq.com") {
        "groq"
    } else if is("openrouter.ai") {
        "openrouter"
    } else if is("api.together.xyz") {
        "together"
    } else if is("api.x.ai") {
        "xai"
    } else if is("api.deepseek.com") {
        "deepseek"
    } else if host.starts_with("bedrock-runtime.") && host.ends_with(".amazonaws.com") {
        "bedrock"
    } else {
        "other"
    }
}

/// A picture's kind by its media type, as people say it.
pub(crate) fn kind_word(media_type: &str) -> String {
    let sub = media_type.split('/').nth(1).unwrap_or(media_type);
    let sub = sub.trim_start_matches("x-").trim_start_matches("vnd.");
    match sub {
        "jpeg" | "jpg" => "JPEG".to_owned(),
        "quicktime" => "MOV".to_owned(),
        "mpeg" if media_type.starts_with("audio/") => "MP3".to_owned(),
        other => other.to_ascii_uppercase(),
    }
}

/// The kinds a list of media types names, as people say them: `PNG, JPEG and WebP`.
pub(crate) fn kinds_said(types: &[&str]) -> String {
    let words: Vec<String> = types
        .iter()
        .map(|t| match kind_word(t).as_str() {
            "WEBP" => "WebP".to_owned(),
            other => other.to_owned(),
        })
        .collect();
    match words.split_last() {
        None => String::new(),
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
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
    fn a_service_is_known_by_its_provider_or_by_its_address() {
        assert_eq!(of(&credential(&[("provider", "anthropic")])).name, "Anthropic");
        assert_eq!(
            of(&credential(&[("base_url", "https://api.mistral.ai/v1")])).name,
            "Mistral AI"
        );
        assert_eq!(
            of(&credential(&[(
                "base_url",
                "https://my-shop.openai.azure.com/openai/v1"
            )]))
            .name,
            "Azure OpenAI"
        );
        assert_eq!(
            of(&credential(&[(
                "base_url",
                "https://bedrock-runtime.eu-west-1.amazonaws.com/openai/v1"
            )]))
            .images,
            &[] as &[&str]
        );
        // A host that only ends like a known one's name is not it.
        assert_eq!(
            of(&credential(&[(
                "base_url",
                "https://notapi.openai.com.example/v1"
            )]))
            .name,
            "this model's service"
        );
        // Any other service in the messages shape takes what that shape takes.
        let other = of(&credential(&[
            ("base_url", "https://models.example.com/v1"),
            ("api", "messages"),
        ]));
        assert!(other.pdf && other.audio.is_empty());
        let standard = of(&credential(&[("base_url", "http://localhost:8000/v1")]));
        assert_eq!(standard.audio, STANDARD_AUDIO);
        assert!(!standard.pdf);
    }

    #[test]
    fn kinds_are_said_as_people_say_them() {
        assert_eq!(kinds_said(PICTURES), "PNG, JPEG, WebP and GIF");
        assert_eq!(kind_word("audio/mpeg"), "MP3");
        assert_eq!(kind_word("video/quicktime"), "MOV");
        assert_eq!(kinds_said(&["image/png"]), "PNG");
    }
}
