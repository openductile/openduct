// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A link's file served: `GET` and `HEAD` of `/links/<token>` (and `/links/<token>/<name>`, the name only for a
//! service that reads a type from the address), whole or one range of it.
//!
//! These addresses are reached by anyone with the link, from any site: they are answered before the studio's own
//! checks, and apart from them. No session is read and no cookie is read or set. What is served can never act as the
//! studio's page: it is sandboxed (`Content-Security-Policy: sandbox`, no scripts, nothing loaded), never sniffed for
//! another type (`nosniff`), never framed, and a type a browser would run or render as a page - HTML, SVG, XML,
//! scripts - is only ever saved (`Content-Disposition: attachment`). An address that does not work - never made,
//! expired, revoked, its downloads used up, links off - is answered as one that never existed. Each caller is held to
//! [`PER_MINUTE`] requests and [`MISSES_PER_MINUTE`] addresses that do not work a minute, and each link to
//! [`LINK_PER_MINUTE`] fetches a minute on a node.

use std::collections::HashMap;
use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};

use bytes::Bytes;
use http_body_util::{BodyExt, Full, combinators::BoxBody};
use hyper::body::Incoming;
use hyper::header::{self, HeaderValue};
use hyper::{Method, Request, Response, StatusCode};
use openduct_flow::files::share::{TOKEN_CHARS, TOKEN_PREFIX};
use tokio::sync::Semaphore;

use super::{Entry, FileLinks, hash_of};

/// Where links are served.
pub(crate) const PATH: &str = "/links/";
/// The most requests a caller may make a minute.
pub(crate) const PER_MINUTE: u32 = 240;
/// The most addresses that do not work a caller may ask for a minute: guessing is slow.
pub(crate) const MISSES_PER_MINUTE: u32 = 20;
/// The most fetches of one link a minute, on one node.
pub(crate) const LINK_PER_MINUTE: u32 = 120;
/// How many files are served at once on a node: each is read whole first.
const SERVED_AT_ONCE: usize = 16;

/// What every answer here carries: nothing it serves runs, loads or is framed, and it leaves no referrer.
const POLICY: &str = "default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'; sandbox";

/// A node's counts of requests by caller and link, and the files it is serving.
#[derive(Debug)]
pub(crate) struct Guard {
    counts: std::sync::Mutex<HashMap<(String, String), (i64, u32)>>,
    serving: Semaphore,
}

impl Default for Guard {
    fn default() -> Self {
        Self {
            counts: std::sync::Mutex::new(HashMap::new()),
            serving: Semaphore::new(SERVED_AT_ONCE),
        }
    }
}

impl Guard {
    /// Counts one more of `what` for `who` this minute: whether it is within `most`.
    fn count(&self, what: &str, who: &str, most: u32) -> bool {
        self.add(what, who, 1) <= most
    }

    /// How many of `what` `who` has this minute.
    fn so_far(&self, what: &str, who: &str) -> u32 {
        self.add(what, who, 0)
    }

    fn add(&self, what: &str, who: &str, n: u32) -> u32 {
        let minute = crate::workflows::now_ms() / 60_000;
        let mut counts = match self.counts.lock() {
            Ok(c) => c,
            Err(poisoned) => poisoned.into_inner(),
        };
        if counts.len() > 50_000 {
            counts.retain(|_, (m, _)| *m == minute);
        }
        let entry = counts
            .entry((what.to_owned(), who.to_owned()))
            .or_insert((minute, 0));
        if entry.0 != minute {
            *entry = (minute, 0);
        }
        entry.1 = entry.1.saturating_add(n);
        entry.1
    }
}

/// Whether `path` is a link's address.
pub(crate) fn is_link(path: &str) -> bool {
    path.starts_with(PATH)
}

/// The token in a link's path, when it is one: `/links/<token>` or `/links/<token>/<name>`.
fn token_in(path: &str) -> Option<&str> {
    let rest = path.strip_prefix(PATH)?;
    let token = rest.split('/').next()?;
    let chars = token.strip_prefix(TOKEN_PREFIX)?;
    (chars.len() == TOKEN_CHARS
        && chars
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
    .then_some(token)
}

/// Whether a file of `media_type` would be run or rendered as a page by a browser: only ever saved, then.
pub(crate) fn is_active(media_type: &str) -> bool {
    let essence = media_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let (kind, sub) = essence.split_once('/').unwrap_or((essence.as_str(), ""));
    kind == "multipart"
        || sub.contains("html")
        || sub.contains("xml")
        || sub.contains("javascript")
        || sub.contains("ecmascript")
        || matches!(
            essence.as_str(),
            "image/svg" | "text/css" | "application/pdf" | "application/wasm" | "text/cache-manifest"
        )
        || matches!(sub, "x-shockwave-flash" | "vnd.wap.wml" | "x-msdownload")
}

/// The part of a file of `size` bytes a `Range` header asks for, as `start..end`: `None` for the whole file (no
/// range, one not understood, or several), `Err` when it asks for none of the file.
pub(crate) fn range_of(header: Option<&str>, size: u64) -> Result<Option<(u64, u64)>, ()> {
    let Some(spec) = header.and_then(|h| h.trim().strip_prefix("bytes=")) else {
        return Ok(None);
    };
    if spec.contains(',') {
        return Ok(None);
    }
    let Some((from, to)) = spec.trim().split_once('-') else {
        return Ok(None);
    };
    let number = |s: &str| -> Option<u64> {
        let s = s.trim();
        (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
            .then(|| s.parse().ok())
            .flatten()
    };
    match (from.trim().is_empty(), number(from), number(to)) {
        // The last bytes: `-500`.
        (true, _, Some(last)) if last > 0 && size > 0 => Ok(Some((size.saturating_sub(last), size))),
        (true, _, Some(_)) => Err(()),
        (false, Some(start), _) if start >= size => Err(()),
        (false, Some(start), None) if to.trim().is_empty() => Ok(Some((start, size))),
        (false, Some(start), Some(end)) if end >= start => Ok(Some((start, end.saturating_add(1).min(size)))),
        _ => Ok(None),
    }
}

type Streamed = Response<BoxBody<Bytes, Infallible>>;

/// An answer with the headers every answer here carries.
fn answer(status: StatusCode, body: Bytes) -> Streamed {
    let mut response = Response::new(Full::new(body).boxed());
    *response.status_mut() = status;
    let headers = response.headers_mut();
    for (name, value) in [
        ("content-security-policy", POLICY),
        ("x-content-type-options", "nosniff"),
        ("x-frame-options", "DENY"),
        ("referrer-policy", "no-referrer"),
        ("cross-origin-opener-policy", "same-origin"),
        ("x-robots-tag", "noindex, nofollow"),
        ("cache-control", "no-store"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    response
}

/// The answer for an address that does not work, whatever the reason: the same as for one never made.
pub(crate) fn not_found() -> Streamed {
    let mut response = answer(StatusCode::NOT_FOUND, Bytes::from_static(b"not found\n"));
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    response
}

fn refused(status: StatusCode, retry_after: &'static str) -> Streamed {
    let mut response = answer(status, Bytes::new());
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from_static(retry_after));
    response
}

/// A request to a link's address (or, on a listener of their own, to any address), answered; `here`, whether this
/// listener is the one that serves links.
pub(crate) async fn serve(
    links: &FileLinks,
    here: bool,
    trusted: &[openduct_flow::ip_range::IpRange],
    peer: SocketAddr,
    request: Request<Incoming>,
) -> Streamed {
    let method = request.method().clone();
    if method != Method::GET && method != Method::HEAD {
        let mut response = answer(StatusCode::METHOD_NOT_ALLOWED, Bytes::new());
        response
            .headers_mut()
            .insert(header::ALLOW, HeaderValue::from_static("GET, HEAD"));
        return response;
    }
    let headers: Vec<(String, String)> = request
        .headers()
        .iter()
        .filter(|(k, _)| matches!(k.as_str(), "x-forwarded-for" | "forwarded"))
        .filter_map(|(k, v)| Some((k.as_str().to_owned(), v.to_str().ok()?.to_owned())))
        .collect();
    let ip: IpAddr = crate::caller::caller(peer.ip(), &headers, trusted);
    let who = ip.to_string();
    let guard = &links.guard;
    if !guard.count("request", &who, PER_MINUTE) || guard.so_far("miss", &who) >= MISSES_PER_MINUTE {
        return refused(StatusCode::TOO_MANY_REQUESTS, "60");
    }
    let found = match token_in(request.uri().path()) {
        Some(token) if here && links.on() && openduct_flow::keep_values::keeps() => {
            if links.refresh().await.is_err() {
                return refused(StatusCode::SERVICE_UNAVAILABLE, "5");
            }
            links
                .find(&hash_of(token))
                .await
                .filter(|e| !e.ended(crate::workflows::now_ms()))
        }
        _ => None,
    };
    let Some(entry) = found else {
        guard.add("miss", &who, 1);
        return not_found();
    };
    if !guard.count("link", &entry.link.id, LINK_PER_MINUTE) {
        return refused(StatusCode::TOO_MANY_REQUESTS, "60");
    }
    let Ok(_serving) = guard.serving.try_acquire() else {
        return refused(StatusCode::SERVICE_UNAVAILABLE, "1");
    };
    let range = request.headers().get(header::RANGE).and_then(|v| v.to_str().ok());
    // A range of another version of a file: the whole file instead.
    let etag = format!("\"{}\"", entry.link.sha256.get(..32).unwrap_or_default());
    let if_range = request
        .headers()
        .get(header::IF_RANGE)
        .and_then(|v| v.to_str().ok());
    let range = if if_range.is_some_and(|r| r.trim() != etag) {
        None
    } else {
        range
    };
    send(links, &entry, method == Method::HEAD, range, &etag).await
}

/// `entry`'s file, whole or the part `range` asks for; nothing of it for `HEAD`.
async fn send(links: &FileLinks, entry: &Entry, head: bool, range: Option<&str>, etag: &str) -> Streamed {
    let size = entry.link.size;
    let part = match range_of(range, size) {
        Ok(part) => part,
        Err(()) => {
            let mut response = answer(StatusCode::RANGE_NOT_SATISFIABLE, Bytes::new());
            if let Ok(v) = HeaderValue::from_str(&format!("bytes */{size}")) {
                response.headers_mut().insert(header::CONTENT_RANGE, v);
            }
            return response;
        }
    };
    let (start, end) = part.unwrap_or((0, size));
    let length = end.saturating_sub(start);
    let body = if head {
        Bytes::new()
    } else {
        // Counted against its downloads before a byte goes: the log decides, across the cluster.
        match links.take_download(entry, length).await {
            Ok(true) => {}
            Ok(false) => return not_found(),
            Err(_) => return refused(StatusCode::SERVICE_UNAVAILABLE, "5"),
        }
        let Ok(bytes) = links.load(entry).await else {
            return not_found();
        };
        let from = usize::try_from(start).unwrap_or(usize::MAX);
        let to = usize::try_from(end).unwrap_or(usize::MAX);
        Bytes::from(bytes).slice(from.min(to)..to.min(usize::try_from(size).unwrap_or(usize::MAX)))
    };
    let status = if part.is_some() {
        StatusCode::PARTIAL_CONTENT
    } else {
        StatusCode::OK
    };
    let mut response = answer(status, body);
    let headers = response.headers_mut();
    let media_type = HeaderValue::from_str(&entry.link.media_type)
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
    headers.insert(header::CONTENT_TYPE, media_type);
    if let Some(v) = crate::run_files::disposition(&entry.link.name, !is_active(&entry.link.media_type)) {
        headers.insert(header::CONTENT_DISPOSITION, v);
    }
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    if let Ok(v) = HeaderValue::from_str(etag) {
        headers.insert(header::ETAG, v);
    }
    if let Ok(v) = HeaderValue::from_str(&length.to_string()) {
        headers.insert(header::CONTENT_LENGTH, v);
    }
    if part.is_some()
        && let Ok(v) = HeaderValue::from_str(&format!("bytes {start}-{}/{size}", end.saturating_sub(1)))
    {
        headers.insert(header::CONTENT_RANGE, v);
    }
    response
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn only_a_token_s_shape_is_a_link() {
        let token = format!("{TOKEN_PREFIX}{}", "A".repeat(TOKEN_CHARS));
        assert_eq!(token_in(&format!("/links/{token}")), Some(token.as_str()));
        assert_eq!(
            token_in(&format!("/links/{token}/photo.jpg")),
            Some(token.as_str())
        );
        for bad in [
            "/links/".to_owned(),
            format!("/links/{}", &token[..token.len() - 1]),
            format!("/links/{token}A"),
            format!("/links/{}", token.replace("odl_", "xyz_")),
            format!("/links/{}!", &token[..token.len() - 1]),
            format!("/api/{token}"),
        ] {
            assert_eq!(token_in(&bad), None, "{bad}");
        }
    }

    #[test]
    fn a_range_is_one_part_of_the_file_or_the_whole() {
        let r = |h: &str| range_of(Some(h), 1000);
        assert_eq!(range_of(None, 1000), Ok(None));
        assert_eq!(r("bytes=0-99"), Ok(Some((0, 100))));
        assert_eq!(r("bytes=900-"), Ok(Some((900, 1000))));
        assert_eq!(r("bytes=-100"), Ok(Some((900, 1000))));
        assert_eq!(r("bytes=-5000"), Ok(Some((0, 1000))));
        assert_eq!(r("bytes=990-5000"), Ok(Some((990, 1000))));
        // Asking for none of it.
        assert_eq!(r("bytes=1000-"), Err(()));
        assert_eq!(r("bytes=-0"), Err(()));
        // Not understood, or several: the whole file.
        for whole in ["bytes=0-1,5-9", "items=0-5", "bytes=a-b", "bytes=9-1", "bytes=5"] {
            assert_eq!(r(whole), Ok(None), "{whole}");
        }
    }

    #[test]
    fn a_type_a_browser_runs_or_renders_as_a_page_is_active() {
        for active in [
            "text/html",
            "text/html; charset=utf-8",
            "application/xhtml+xml",
            "image/svg+xml",
            "text/xml",
            "application/xml",
            "text/javascript",
            "application/javascript",
            "application/pdf",
            "text/css",
            "multipart/x-mixed-replace",
        ] {
            assert!(is_active(active), "{active}");
        }
        for passive in [
            "image/jpeg",
            "image/png",
            "video/mp4",
            "audio/mpeg",
            "text/plain",
            "text/csv",
        ] {
            assert!(!is_active(passive), "{passive}");
        }
    }

    #[test]
    fn a_caller_s_requests_and_misses_are_counted_by_the_minute() {
        let guard = Guard::default();
        for _ in 0..3 {
            assert!(guard.count("miss", "10.0.0.1", 3));
        }
        assert!(!guard.count("miss", "10.0.0.1", 3));
        assert!(
            guard.count("miss", "10.0.0.2", 3),
            "another caller is counted on its own"
        );
        assert_eq!(guard.so_far("miss", "10.0.0.1"), 4);
    }
}
