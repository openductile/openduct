// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The work of an `http` step: its request built from its settings, signed in with its credential - one of
//! OpenDuct's own kinds, or an app's own sign-in, its OAuth token kept fresh - and sent through the run's effects (its
//! file or multipart body made, its answer read as a file when it is one; see `crate::files::steps`), then its answer
//! checked. In a test run, its sample answer stands in for what it would have sent.

use std::time::Instant;

use openduct_expr::{Env, Value};
use serde_json::json;

use super::{Done, HttpRequest, Run, samples, tree};
use crate::apps::Credential;
use crate::http_step::digest;
use crate::http_step::pages::{self, Pages};
use crate::http_step::tokens::Renew;
use crate::http_step::way::{self, Way};
use crate::model::{Body, Http};

/// The header a request that changes something carries its key in.
pub(crate) const IDEMPOTENCY_KEY: &str = "Idempotency-Key";

/// `key` added to a request that changes something (a POST or a PATCH; the others are the same done twice), unless
/// it names one of its own: in `header`, the one its service takes a key in, else `Idempotency-Key`.
pub(crate) fn with_key(request: &mut HttpRequest, key: &str, header: Option<&str>) {
    let header = header.unwrap_or(IDEMPOTENCY_KEY);
    let changes = ["POST", "PATCH"]
        .iter()
        .any(|m| m.eq_ignore_ascii_case(&request.method));
    let named = request
        .headers
        .iter()
        .any(|(n, _)| n.eq_ignore_ascii_case(header));
    if changes && !named {
        request.headers.push((header.to_owned(), key.to_owned()));
    }
}

/// The app whose credential a step names, when its service honours a key on every request: its header.
pub(super) fn key_header_of(credential: &crate::apps::Credential) -> Option<&'static str> {
    let (app, _) = crate::app_files::by_credential(&credential.kind)?;
    app.idempotency
        .as_ref()
        .filter(|k| k.covers_all())
        .map(|k| k.header.as_str())
}

impl Run<'_> {
    /// An `http` step (called `name`): its answer - every page's, with `pages` - or why it failed. Everything it
    /// sends goes the way it says (its certificate unchecked, through its proxy).
    pub(super) async fn http_step(&self, name: &str, http: &Http, env: &Env<'_>) -> Result<Done, String> {
        let way = self.way(name, http)?;
        way::within(way, self.http_answer(name, http, env)).await
    }

    /// How a step's requests go, when not as every other's.
    fn way(&self, name: &str, http: &Http) -> Result<Option<Way>, String> {
        if !http.certificate_unchecked && http.proxy.is_none() {
            return Ok(None);
        }
        let proxy = match &http.proxy {
            None => None,
            Some(p) => {
                let user = match &p.credential {
                    None => None,
                    Some(name) => {
                        let c = self.effects.credential(name)?;
                        if !matches!(c.kind.as_str(), "basic" | "test") {
                            return Err(format!(
                                "proxy.credential: {name} is a {} credential - a basic one (a user name and \
                                 password) signs in to a proxy",
                                c.kind
                            ));
                        }
                        Some((c.field("username"), c.field("password")))
                    }
                };
                Some(way::Proxy {
                    url: p.url.clone(),
                    user,
                })
            }
        };
        if http.certificate_unchecked {
            tracing::warn!(
                step = name,
                "an HTTP step sends with the server's certificate unchecked"
            );
        }
        Ok(Some(Way {
            unchecked: http.certificate_unchecked,
            proxy,
        }))
    }

    async fn http_answer(&self, name: &str, http: &Http, env: &Env<'_>) -> Result<Done, String> {
        let mut built = request(http, env)?;
        // traces: the service called can go on in this run's trace, from this step's span.
        if crate::traces::kept()
            && !built
                .headers
                .iter()
                .any(|(n, _)| n.eq_ignore_ascii_case("traceparent"))
        {
            built.headers.push((
                "traceparent".to_owned(),
                self.trace.traceparent(self.records.len()),
            ));
        }
        if let Some(pages) = &http.pages {
            return self.pages(name, http, pages, built, env).await;
        }
        // The same key each time this step of this run is tried: a service that takes one does a repeat once. An
        // app's credential: in the header its service takes it in.
        if let Some(key) = self.key_for(name) {
            let app = http
                .credential
                .as_ref()
                .and_then(|c| self.effects.credential(c).ok());
            with_key(&mut built, &key, app.as_ref().and_then(key_header_of));
        }
        self.pace(name, http).await;
        let answer = self.signed_send(http, built, env).await?;
        if http.fail_on_status
            && let Some(status) = status_of(&answer).filter(|s| *s >= 400)
        {
            return Err(refused(status, &answer));
        }
        Ok(samples::http(self.effects, http, answer)) // test runs: or its sample answer
    }

    /// The pause before a request of a step that sends in batches: after each full batch, its wait.
    async fn pace(&self, name: &str, http: &Http) {
        let Some(batch) = http.batch else { return };
        let sent = match self.sent.lock() {
            Ok(mut sent) => {
                let n = sent.entry(name.to_owned()).or_insert(0);
                *n = n.saturating_add(1);
                *n
            }
            Err(_) => return,
        };
        if let Some(wait) = batch.pause_before(sent) {
            self.effects.sleep(wait).await;
        }
    }

    /// A list read page after page (see [`crate::http_step::pages`]): every page's items, in one list.
    async fn pages(
        &self,
        name: &str,
        http: &Http,
        pages: &Pages,
        first: HttpRequest,
        env: &Env<'_>,
    ) -> Result<Done, String> {
        let first_host = reqwest::Url::parse(&first.url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned))
            .unwrap_or_default();
        let (mut request, mut items, mut size, mut number) = (first, Vec::new(), 0usize, 0u32);
        let (mut more, mut test) = (false, None);
        let mut last: Value;
        loop {
            if Instant::now() > self.deadline {
                return Err("the run took longer than 3 hours".to_owned());
            }
            self.pace(name, http).await;
            let mut answer = self.signed_send(http, request.clone(), env).await?;
            // Too many requests: sent again after the wait the service asks for.
            let mut tries = 0;
            while let Some(wait) = crate::app_files::again::wait_before_again(&answer, tries) {
                self.effects.sleep(wait).await;
                tries += 1;
                answer = self.signed_send(http, request.clone(), env).await?;
            }
            // test runs: nothing was sent; the sample answer stands in for the first page, and no more are asked.
            if self.effects.samples()
                && let Some(shown) = samples::not_sent(&answer)
            {
                let Some(body) = &http.sample else {
                    return Ok(Done::Value(answer));
                };
                answer = Value::from_json(&json!({ "status": 200, "headers": {}, "body": body }));
                test = Some(shown);
            }
            number += 1;
            let mut names = env.names.to_vec();
            names.push(("page".to_owned(), pages::page_value(&answer, number)));
            let at = Env {
                value: env.value,
                message: env.message,
                names: &names,
            };
            let until = match &pages.until {
                Some(u) => matches!(
                    u.evaluate(&at).map_err(|e| format!("pages.until: {e}"))?,
                    Value::Bool(true)
                ),
                None => false,
            };
            let status = status_of(&answer).unwrap_or(0);
            if status >= 400 {
                if !until && http.fail_on_status {
                    return Err(refused(status, &answer));
                }
                last = answer;
                break;
            }
            let body = match &answer {
                Value::Record(r) => r.get("body").cloned().unwrap_or(Value::Null),
                _ => Value::Null,
            };
            let got = match &pages.items {
                Some(i) => pages::items_of(i.evaluate(&at).map_err(|e| format!("pages.items: {e}"))?),
                None if pages::empty(&body) => Vec::new(),
                None => vec![body],
            };
            let empty = got.is_empty();
            size += Value::list(got.clone()).to_json().len();
            if size > pages::MAX_PAGES_BYTES {
                return Err(format!(
                    "the pages came to more than {} MiB: ask for fewer (max) or smaller pages",
                    pages::MAX_PAGES_BYTES / 1024 / 1024
                ));
            }
            items.extend(got);
            last = answer;
            if until || empty || test.is_some() {
                break;
            }
            let next = match &pages.next {
                Some(next) => {
                    let to = next.evaluate(&at).map_err(|e| format!("pages.next: {e}"))?;
                    pages::next_by_address(&request, &first_host, &to)?
                }
                None => {
                    let text = |pairs: &[(String, crate::template::Template)], what: &str| {
                        pairs
                            .iter()
                            .map(|(k, t)| {
                                Ok((
                                    k.clone(),
                                    t.render(&at).map_err(|e| format!("pages.{what}.{k}: {e}"))?,
                                ))
                            })
                            .collect::<Result<Vec<_>, String>>()
                    };
                    let json = pages
                        .json
                        .iter()
                        .map(|(k, t)| {
                            Ok((
                                k.clone(),
                                t.value(&at).map_err(|e| format!("pages.json.{k}: {e}"))?,
                            ))
                        })
                        .collect::<Result<Vec<_>, String>>()?;
                    pages::next_by_values(
                        &request,
                        &text(&pages.query, "query")?,
                        &text(&pages.headers, "headers")?,
                        &json,
                    )?
                }
            };
            let Some(next) = next else { break };
            if number >= pages.max {
                more = true;
                break;
            }
            if !pages.wait.is_zero() {
                self.effects.sleep(pages.wait).await;
            }
            request = next;
        }
        let result = pages::result(&last, items, number, more);
        Ok(match test {
            Some(shown) => samples::noted(result, shown),
            None => Done::Value(result),
        })
    }

    /// Sends a request built from the step, signed in with its credential (an app's as its actions are, with what
    /// the install's registration holds): an OAuth token made fresh first when it has none or it runs out, and once
    /// more after an answer of 401 (the service no longer takes it); a digest challenge answered.
    async fn signed_send(&self, http: &Http, built: HttpRequest, env: &Env<'_>) -> Result<Value, String> {
        let Some(name) = &http.credential else {
            return self.send(http, built, env).await;
        };
        let mut credential = self.effects.credential(name)?;
        if let Some((app, sign_in)) = crate::app_files::by_credential(&credential.kind)
            && sign_in
                .oauth2
                .as_ref()
                .is_some_and(|o| !o.registration_fields.is_empty())
        {
            let registration = self.effects.registration(&app.id);
            credential =
                crate::app_files::oauth::with_registration(sign_in, &credential, registration.as_ref());
        }
        let renew = Renew::of(&credential);
        if let Some(renew) = renew
            && renew.wanted(&credential, false)
        {
            credential = renew.fresh(self.effects, name, &credential).await?;
        }
        let answer = self.send(http, signed(&built, &credential)?, env).await?;
        if status_of(&answer) == Some(401)
            && let Some(renew) = renew
            && renew.wanted(&credential, true)
        {
            credential = renew.fresh(self.effects, name, &credential).await?;
            return self.send(http, signed(&built, &credential)?, env).await;
        }
        if credential.kind == "digest"
            && let Some(challenge) = digest::challenge(&answer)
        {
            let answered = digest::answered(&challenge?, &signed(&built, &credential)?, &credential)?;
            return self.send(http, answered, env).await;
        }
        Ok(answer)
    }

    /// Sends a request: its file or multipart body made, its answer kept as a file when it is one.
    async fn send(&self, http: &Http, request: HttpRequest, env: &Env<'_>) -> Result<Value, String> {
        crate::files::steps::http(self.effects, &self.files, http, request, env).await
    }
}

/// `built`, signed in with `credential`.
fn signed(built: &HttpRequest, credential: &Credential) -> Result<HttpRequest, String> {
    let mut request = built.clone();
    crate::apps::authorize(&mut request, credential)?;
    Ok(request)
}

/// What a step failed on status says: the status and the start of the answer's body.
fn refused(status: u64, answer: &Value) -> String {
    let body = match answer {
        Value::Record(r) => r.get("body").map(crate::template::as_text).unwrap_or_default(),
        _ => String::new(),
    };
    let shown: String = body.chars().take(300).collect();
    format!("answered {status}: {shown}")
}

pub(super) fn status_of(answer: &Value) -> Option<u64> {
    match answer {
        Value::Record(r) => match r.get("status") {
            Some(Value::Number(n)) => rust_decimal::prelude::ToPrimitive::to_u64(n),
            _ => None,
        },
        _ => None,
    }
}

/// The step's request, its settings worked out (not yet signed in).
fn request(http: &Http, env: &Env<'_>) -> Result<HttpRequest, String> {
    let pairs = |pairs: &[(String, crate::template::Template)]| -> Result<Vec<(String, String)>, String> {
        pairs
            .iter()
            .map(|(k, v)| Ok((k.clone(), v.render(env).map_err(|e| format!("{k}: {e}"))?)))
            .collect()
    };
    let body = match &http.body {
        Body::None => None,
        Body::Json(t) => Some((
            "application/json".to_owned(),
            tree(t, env)?.to_json().into_bytes(),
        )),
        Body::Text(t) => Some((
            "text/plain; charset=utf-8".to_owned(),
            t.render(env)?.into_bytes(),
        )),
        Body::Form(fields) => {
            let encoded: Vec<String> = pairs(fields)?
                .iter()
                .map(|(k, v)| format!("{}={}", form_encode(k), form_encode(v)))
                .collect();
            Some((
                "application/x-www-form-urlencoded".to_owned(),
                encoded.join("&").into_bytes(),
            ))
        }
        Body::File(_) | Body::Multipart(_) => None, // files: made by crate::files::steps::http
    };
    Ok(HttpRequest {
        read: matches!(http.method.as_str(), "GET" | "HEAD"),
        method: http.method.clone(),
        url: http.url.render(env).map_err(|e| format!("url: {e}"))?,
        headers: pairs(&http.headers)?,
        query: pairs(&http.query)?,
        body,
        timeout: http.timeout,
    })
}

pub(crate) fn form_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else if b == b' ' {
            out.push('+');
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}
