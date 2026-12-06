// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A sign-in that asks the app for a token with what the credential holds - a user name and a password (Taiga,
//! FileMaker's Data API), an account's id with a client's id and secret (Zoom, server to server) - and signs its
//! requests with that token until it runs out: `login:` in the sign-in. The token is kept in the credential's
//! `access_token` and `expires_at`, as an OAuth sign-in's is, and asked for again when it has run out or the app no
//! longer takes it.
//!
//! The request goes where the sign-in says, which may name the credential's fields; it is then one of the app's
//! hosts, or the address the credential itself gives, as an OAuth token address is.

use std::collections::BTreeMap;
use std::time::Duration;

use base64::Engine as _;
use openduct_expr::{Compiled, Env, Value};
use serde::Deserialize;
use serde_json::Value as Json;

use crate::model::Tree;
use crate::run::HttpRequest;
use crate::template::Template;

/// How long a token is taken to last when neither the answer nor the sign-in says.
const LASTS: Duration = Duration::from_secs(3600);
/// The longest a sign-in may say a token lasts.
const MOST_LASTS: Duration = Duration::from_secs(30 * 24 * 3600);
/// The most fields kept from the answer beside the token.
const MOST_KEPT: usize = 10;
/// The longest refusal shown from the app's answer.
const SHOWN: usize = 200;
const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LoginFile {
    #[serde(default)]
    method: Option<String>,
    url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    send: Option<Json>,
    #[serde(default)]
    query: BTreeMap<String, String>,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    #[serde(default)]
    basic: Option<BasicFile>,
    token: String,
    #[serde(default)]
    expires_in: Option<String>,
    #[serde(default)]
    lasts: Option<String>,
    #[serde(default)]
    keep: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BasicFile {
    username: String,
    password: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Body {
    Json,
    Form,
    None,
}

/// How a sign-in asks the app for a token.
#[derive(Debug)]
pub(crate) struct Login {
    method: String,
    pub(super) url: Template,
    body: Body,
    send: Option<Tree>,
    query: Vec<(String, Template)>,
    headers: Vec<(String, Template)>,
    basic: Option<(Template, Template)>,
    /// Where the answer has the token, and (in seconds) how long it lasts.
    token: Compiled,
    expires_in: Option<Compiled>,
    lasts: Duration,
    /// What else of the answer is kept in the credential: (field, expression).
    pub(super) keep: Vec<(String, Compiled)>,
}

/// Reads a sign-in's `login:`; `at` is where it is, for messages.
pub(super) fn read(file: LoginFile, at: &str, format: crate::template::Format) -> Result<Login, String> {
    let template = |source: &str, here: &str| -> Result<Template, String> {
        let t = Template::read(source, "cel", format).map_err(|e| format!("{here}: {e}"))?;
        super::reads::template(&t, here, super::reads::SIGN_IN)?;
        Ok(t)
    };
    let templates = |map: &BTreeMap<String, String>, here: &str| -> Result<Vec<(String, Template)>, String> {
        map.iter()
            .map(|(k, v)| Ok((k.clone(), template(v, &format!("{here}.{k}"))?)))
            .collect()
    };
    let expression = |source: &str, here: &str| -> Result<Compiled, String> {
        let e = openduct_expr::compile("cel", source).map_err(|e| format!("{here}: {e}"))?;
        if e.names().iter().any(|n| n == "credential") {
            return Err(format!(
                "{here}: reads credential, which means nothing here: it reads the answer (value, status, headers)"
            ));
        }
        Ok(e)
    };
    let method = file
        .method
        .unwrap_or_else(|| "POST".to_owned())
        .to_ascii_uppercase();
    if !matches!(method.as_str(), "GET" | "POST" | "PUT") {
        return Err(format!("{at}.method: GET, POST or PUT"));
    }
    let body = match file.body.as_deref() {
        None | Some("json") => Body::Json,
        Some("form") => Body::Form,
        Some("none") => Body::None,
        Some(other) => return Err(format!("{at}.body: json, form or none, not {other:?}")),
    };
    if !(file.url.starts_with("https://")
        || file.url.starts_with("{{")
        || file.url.starts_with("http://localhost")
        || file.url.starts_with("http://127.0.0.1"))
    {
        return Err(format!(
            "{at}.url: an https:// address, or one that begins with a credential's field"
        ));
    }
    let send = match &file.send {
        Some(s) => {
            let tree = super::definition::tree(s, &format!("{at}.send"), format)?;
            super::reads::tree(&tree, &format!("{at}.send"), super::reads::SIGN_IN)?;
            Some(tree)
        }
        None => None,
    };
    if file.keep.len() > MOST_KEPT {
        return Err(format!("{at}.keep: at most {MOST_KEPT} fields"));
    }
    let mut keep = Vec::new();
    for (field, source) in &file.keep {
        if !super::definition::named(field) || super::definition::TOKEN_FIELDS.contains(&field.as_str()) {
            return Err(format!(
                "{at}.keep: {field:?} is a field's name (lowercase letters, digits and '_'), and not the token's own"
            ));
        }
        keep.push((field.clone(), expression(source, &format!("{at}.keep.{field}"))?));
    }
    Ok(Login {
        method,
        url: template(&file.url, &format!("{at}.url"))?,
        body,
        send,
        query: templates(&file.query, &format!("{at}.query"))?,
        headers: templates(&file.headers, &format!("{at}.headers"))?,
        basic: file
            .basic
            .map(|b| {
                Ok::<_, String>((
                    template(&b.username, &format!("{at}.basic.username"))?,
                    template(&b.password, &format!("{at}.basic.password"))?,
                ))
            })
            .transpose()?,
        token: expression(&file.token, &format!("{at}.token"))?,
        expires_in: file
            .expires_in
            .as_deref()
            .map(|e| expression(e, &format!("{at}.expires_in")))
            .transpose()?,
        lasts: match &file.lasts {
            None => LASTS,
            Some(text) => crate::model::duration(text)
                .filter(|d| *d >= Duration::from_secs(60) && *d <= MOST_LASTS)
                .ok_or_else(|| format!("{at}.lasts: {text:?} is not a time from 1m to 30d, as 12h"))?,
        },
        keep,
    })
}

impl Login {
    /// The request that asks for a token: `url` is its address, already filled in and checked; `credential` the
    /// credential's fields as the sign-in's text reads them.
    pub(super) fn request(&self, url: String, credential: &Value) -> Result<HttpRequest, String> {
        let names = [("credential".to_owned(), credential.clone())];
        let mut headers = vec![("accept".to_owned(), "application/json".to_owned())];
        for (k, t) in &self.headers {
            let v = super::engine::render(t, &names)?;
            if !v.is_empty() {
                headers.push((k.to_ascii_lowercase(), v));
            }
        }
        if let Some((user, password)) = &self.basic {
            let pair = format!(
                "{}:{}",
                super::engine::render(user, &names)?,
                super::engine::render(password, &names)?
            );
            headers.push((
                "authorization".to_owned(),
                format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(pair)),
            ));
        }
        let mut query = Vec::new();
        for (k, t) in &self.query {
            let v = super::engine::render(t, &names)?;
            if !v.is_empty() {
                query.push((k.clone(), v));
            }
        }
        let sent: Json = match &self.send {
            Some(tree) => serde_json::from_str(&super::engine::tree_value(tree, &names)?.to_json())
                .unwrap_or(Json::Null),
            None => Json::Object(serde_json::Map::new()),
        };
        let body = match self.body {
            Body::None => None,
            // An empty record is sent as one: FileMaker's sign-in takes `{}` and nothing less.
            Body::Json => Some(("application/json".to_owned(), sent.to_string().into_bytes())),
            Body::Form => {
                let mut form = reqwest::Url::parse("http://form/").map_err(|e| e.to_string())?;
                if let Json::Object(fields) = &sent {
                    let mut pairs = form.query_pairs_mut();
                    for (k, v) in fields.iter().filter(|(_, v)| !v.is_null()) {
                        match v {
                            Json::String(s) => pairs.append_pair(k, s),
                            other => pairs.append_pair(k, &other.to_string()),
                        };
                    }
                }
                Some((
                    "application/x-www-form-urlencoded".to_owned(),
                    form.query().unwrap_or_default().as_bytes().to_vec(),
                ))
            }
        };
        Ok(HttpRequest {
            // Signing in changes nothing a workflow would: a preview may ask for a token.
            read: true,
            method: self.method.clone(),
            url,
            headers,
            query,
            body,
            timeout: TIMEOUT,
        })
    }

    /// The token fields the app's answer (`{status, headers, body}`) gives: the token, when it runs out (seconds
    /// since 1970, from `now`), and what else the sign-in keeps. A refusal says the app's words, never what was sent.
    pub(super) fn tokens(&self, answer: &Value, now: u64) -> Result<BTreeMap<String, String>, String> {
        let json: Json = serde_json::from_str(&answer.to_json()).unwrap_or(Json::Null);
        let status = json.get("status").and_then(Json::as_u64).unwrap_or(0);
        let body = json.get("body").cloned().unwrap_or(Json::Null);
        let value = Value::from_json(&body);
        let names = [
            ("status".to_owned(), Value::from_json(&serde_json::json!(status))),
            (
                "headers".to_owned(),
                Value::from_json(json.get("headers").unwrap_or(&Json::Null)),
            ),
        ];
        let env = Env {
            value: &value,
            message: &Value::Null,
            names: &names,
        };
        let token = match self.token.evaluate(&env) {
            Ok(Value::Text(t)) if status < 400 && !t.trim().is_empty() => t.to_string(),
            _ => {
                let said = [
                    "error_description",
                    "message",
                    "_error_message",
                    "detail",
                    "error",
                ]
                .iter()
                .find_map(|k| body.get(*k).and_then(Json::as_str))
                .or_else(|| body.pointer("/messages/0/message").and_then(Json::as_str))
                .unwrap_or("no token in its answer: are the name and the password right?");
                let said: String = said.chars().take(SHOWN).collect();
                return Err(format!("the app gave no token ({status}): {said}"));
            }
        };
        let mut out = BTreeMap::new();
        out.insert("access_token".to_owned(), token);
        let said = self
            .expires_in
            .as_ref()
            .and_then(|e| e.evaluate(&env).ok())
            .and_then(|v| crate::template::as_text(&v).trim().parse::<f64>().ok())
            .filter(|s| *s >= 1.0 && *s <= MOST_LASTS.as_secs_f64());
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // checked to be 1 to 30 days of seconds
        let lasts = said.map_or(self.lasts.as_secs(), |s| s as u64);
        out.insert("expires_at".to_owned(), (now + lasts).to_string());
        for (field, expression) in &self.keep {
            if let Ok(v) = expression.evaluate(&env)
                && !matches!(v, Value::Null)
            {
                out.insert(field.clone(), crate::template::as_text(&v));
            }
        }
        Ok(out)
    }
}
