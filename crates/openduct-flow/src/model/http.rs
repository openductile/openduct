// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Reading the `http` step: its address, what it sends, how long it may take, what its answer is made, and how it
//! reads a list page after page and paces its requests.

use std::time::Duration;

use serde_json::{Map, Value as Json};

use super::{Body, Http, Reader, duration, text};
use crate::http_step::pages::{
    Batch, DEFAULT_PAGES, MAX_BATCH, MAX_BATCH_WAIT, MAX_PAGE_WAIT, MAX_PAGES, Pages,
};
use crate::http_step::way::proxy_setting;

impl Reader {
    pub(super) fn http(&self, s: &Map<String, Json>, at: &str) -> Result<Http, String> {
        const SETTINGS: &[&str] = &[
            "credential",
            "method",
            "url",
            "headers",
            "query",
            "json",
            "body",
            "form",
            "timeout",
            "fail_on_status",
            // files
            "file",
            "multipart",
            "response",
            "sample", // test runs
            "pages",
            "batch",
            "certificate",
            "proxy",
        ];
        if let Some(k) = s.keys().find(|k| !SETTINGS.contains(&k.as_str())) {
            return Err(format!(
                "{at}.{k}: not a setting of http ({})",
                SETTINGS.join(", ")
            ));
        }
        let method = text(s.get("method")).unwrap_or("GET").to_ascii_uppercase();
        if !matches!(
            method.as_str(),
            "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD"
        ) {
            return Err(format!(
                "{at}.method: GET, POST, PUT, PATCH, DELETE or HEAD, not {method:?}"
            ));
        }
        let url = self.template(
            s.get("url")
                .ok_or_else(|| format!("{at}.url: the address to call"))?,
            &format!("{at}.url"),
        )?;
        let bodies = ["json", "body", "form", "file", "multipart"] // files: a file or multipart body
            .iter()
            .filter(|b| s.contains_key(**b))
            .count();
        if bodies > 1 {
            return Err(format!("{at}: one of json, body, form, file or multipart"));
        }
        let (file_body, response) = self.http_files(s, at)?; // files
        let body = if let Some(b) = file_body {
            b
        } else if let Some(j) = s.get("json") {
            Body::Json(self.tree(j, &format!("{at}.json"))?)
        } else if let Some(b) = s.get("body") {
            Body::Text(self.template(b, &format!("{at}.body"))?)
        } else if s.contains_key("form") {
            Body::Form(self.pairs(s.get("form"), &format!("{at}.form"))?)
        } else {
            Body::None
        };
        let timeout = match text(s.get("timeout")) {
            None => Duration::from_secs(30),
            Some(t) => duration(t)
                .filter(|d| *d <= Duration::from_secs(300))
                .ok_or_else(|| format!("{at}.timeout: as 30s, at most 5m"))?,
        };
        let pages = match s.get("pages") {
            None | Some(Json::Null) => None,
            Some(p) => Some(Box::new(self.http_pages(p, s, &format!("{at}.pages"))?)),
        };
        if pages.is_some() && response == crate::files::Response::File {
            return Err(format!(
                "{at}.pages: an answer kept as a file is one answer, not pages"
            ));
        }
        let batch = match s.get("batch") {
            None | Some(Json::Null) => None,
            Some(b) => Some(batch(b, &format!("{at}.batch"))?),
        };
        let certificate_unchecked = match text(s.get("certificate")) {
            None | Some("checked") => false,
            Some("unchecked") => true,
            Some(other) => {
                return Err(format!(
                    "{at}.certificate: {other:?} - checked (the default) or unchecked (any certificate taken: anyone \
                     between could read and change what is sent)"
                ));
            }
        };
        let proxy = match s.get("proxy") {
            None | Some(Json::Null) => None,
            Some(Json::String(url)) => Some(proxy_setting(url, None, &format!("{at}.proxy"))?),
            Some(Json::Object(p)) => {
                if let Some(k) = p.keys().find(|k| !matches!(k.as_str(), "url" | "credential")) {
                    return Err(format!(
                        "{at}.proxy.{k}: not a setting of proxy (url, credential)"
                    ));
                }
                let url = text(p.get("url")).ok_or_else(|| format!("{at}.proxy.url: the proxy's address"))?;
                let credential = text(p.get("credential")).map(str::to_owned);
                Some(proxy_setting(url, credential, &format!("{at}.proxy"))?)
            }
            Some(_) => {
                return Err(format!(
                    "{at}.proxy: its address, or url and credential (a basic credential that signs in to it)"
                ));
            }
        };
        Ok(Http {
            pages,
            batch,
            certificate_unchecked,
            proxy,
            credential: text(s.get("credential")).map(str::to_owned),
            method,
            url,
            headers: self.pairs(s.get("headers"), &format!("{at}.headers"))?,
            query: self.pairs(s.get("query"), &format!("{at}.query"))?,
            body,
            timeout,
            fail_on_status: s.get("fail_on_status").and_then(Json::as_bool).unwrap_or(true),
            response, // files
            // test runs
            sample: crate::run::http_sample(s.get("sample"), at)?,
        })
    }

    /// `pages`: what comes after each page, when to stop, how many at most, and the pause between them.
    fn http_pages(&self, p: &Json, step: &Map<String, Json>, at: &str) -> Result<Pages, String> {
        const SETTINGS: &[&str] = &[
            "next", "query", "headers", "json", "items", "until", "max", "wait",
        ];
        let p = p
            .as_object()
            .ok_or_else(|| format!("{at}: settings ({})", SETTINGS.join(", ")))?;
        if let Some(k) = p.keys().find(|k| !SETTINGS.contains(&k.as_str())) {
            return Err(format!(
                "{at}.{k}: not a setting of pages ({})",
                SETTINGS.join(", ")
            ));
        }
        let formula = |name: &str| {
            p.get(name)
                .filter(|v| !v.is_null())
                .map(|v| self.expression(v, &format!("{at}.{name}")))
                .transpose()
        };
        let next = formula("next")?;
        let query = self.pairs(p.get("query"), &format!("{at}.query"))?;
        let headers = self.pairs(p.get("headers"), &format!("{at}.headers"))?;
        let json = self.pairs(p.get("json"), &format!("{at}.json"))?;
        let by_values = !(query.is_empty() && headers.is_empty() && json.is_empty());
        if next.is_some() && by_values {
            return Err(format!(
                "{at}: next (the next page's address), or query, headers and json (what changes for the next \
                 page) - not both"
            ));
        }
        if next.is_none() && !by_values {
            return Err(format!(
                "{at}: next (the next page's address, as {{{{ page.links.next }}}}), or query, headers or json \
                 (what changes for the next page, as offset: {{{{ page.number * 100 }}}})"
            ));
        }
        if !json.is_empty() && !step.contains_key("json") {
            return Err(format!("{at}.json: the step sends no json body"));
        }
        let max = match p.get("max") {
            None | Some(Json::Null) => DEFAULT_PAGES,
            Some(v) => v
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| (1..=MAX_PAGES).contains(n))
                .ok_or_else(|| format!("{at}.max: how many pages at most, 1 to {MAX_PAGES}"))?,
        };
        let wait = match text(p.get("wait")) {
            None => Duration::ZERO,
            Some(t) => duration(t)
                .filter(|d| *d <= MAX_PAGE_WAIT)
                .ok_or_else(|| format!("{at}.wait: as 500ms or 2s, at most 1m"))?,
        };
        Ok(Pages {
            next,
            query,
            headers,
            json,
            items: formula("items")?,
            until: formula("until")?,
            max,
            wait,
        })
    }
}

/// `batch`: how many requests, then how long a pause.
fn batch(b: &Json, at: &str) -> Result<Batch, String> {
    let fields = b
        .as_object()
        .ok_or_else(|| format!("{at}: size (requests in a batch) and wait (the pause after each)"))?;
    if let Some(k) = fields.keys().find(|k| !matches!(k.as_str(), "size" | "wait")) {
        return Err(format!("{at}.{k}: not a setting of batch (size, wait)"));
    }
    let size = fields
        .get("size")
        .and_then(Json::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| (1..=MAX_BATCH).contains(n))
        .ok_or_else(|| format!("{at}.size: how many requests in a batch, 1 to {MAX_BATCH}"))?;
    let wait = text(fields.get("wait"))
        .and_then(duration)
        .filter(|d| *d <= MAX_BATCH_WAIT && !d.is_zero())
        .ok_or_else(|| format!("{at}.wait: the pause after each batch, as 500ms, 2s or 1m; at most 10m"))?;
    Ok(Batch { size, wait })
}
