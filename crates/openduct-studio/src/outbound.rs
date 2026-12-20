// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Requests the studio sends itself: to the identity provider the installation's admin set, to the places its logs
//! are streamed, to a workspace's outside vault. Every answer is read up to a limit and every request has a time
//! limit; what a workspace sets (a vault's address) is held to the rules workflows' HTTP steps are - this machine's
//! own network refused unless the installation allows it - while what the installation's admin sets is not.

use std::time::Duration;

/// How long a request may take, all told.
pub(crate) const TIMEOUT: Duration = Duration::from_secs(10);

/// A client for addresses the installation's admin set: any network, no redirects followed.
pub(crate) fn trusted() -> Result<reqwest::Client, String> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .connect_timeout(TIMEOUT)
        .timeout(TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("openduct/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("cannot set up HTTP: {e}"))
}

/// Whether `url` is one the studio sends a secret to: HTTPS, or HTTP to this machine itself (a provider run
/// beside the studio, or a test's).
pub(crate) fn secure_address(url: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return false;
    };
    match parsed.scheme() {
        "https" => parsed.host_str().is_some(),
        "http" => matches!(parsed.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")),
        _ => false,
    }
}

/// `text` percent-encoded for a form's body, a query or a path's part: all but letters, digits and `-._~`.
pub(crate) fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// A form's body (`application/x-www-form-urlencoded`) of `pairs`.
pub(crate) fn form(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", encode(k), encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// A client for addresses a workspace set (a vault's): reached as workflows' HTTP steps reach them - this
/// machine's own network refused unless `allow_private` - and no redirect followed, so a token is sent to the
/// address it is for and nowhere else.
pub(crate) fn guarded(allow_private: bool) -> Result<reqwest::Client, String> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    openduct_connect::reach::guard(
        reqwest::Client::builder()
            .connect_timeout(TIMEOUT)
            .timeout(TIMEOUT)
            .user_agent(concat!("openduct/", env!("CARGO_PKG_VERSION"))),
        allow_private,
        "workflows",
    )
    .redirect(reqwest::redirect::Policy::none())
    .build()
    .map_err(|e| format!("cannot set up HTTP: {e}"))
}

/// An answer's status and body, the body read up to `most` bytes.
pub(crate) async fn read(request: reqwest::RequestBuilder, most: usize) -> Result<(u16, Vec<u8>), String> {
    let mut answer = request.send().await.map_err(|e| plain(&e))?;
    let status = answer.status().as_u16();
    let mut body = Vec::new();
    while let Some(chunk) = answer.chunk().await.map_err(|e| plain(&e))? {
        if body.len() + chunk.len() > most {
            return Err(format!("an answer of more than {most} bytes"));
        }
        body.extend_from_slice(&chunk);
    }
    Ok((status, body))
}

/// What went wrong with a request, without its address's query (which may hold a code or a token).
pub(crate) fn plain(e: &reqwest::Error) -> String {
    let what = if e.is_timeout() {
        "it took too long"
    } else if e.is_connect() {
        "cannot connect"
    } else if e.is_redirect() {
        "a redirect was refused"
    } else {
        "the request failed"
    };
    match e.url() {
        Some(url) => format!(
            "{what} ({}://{}{})",
            url.scheme(),
            url.host_str().unwrap_or_default(),
            url.path()
        ),
        None => what.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_go_over_https_or_to_this_machine_only() {
        assert!(secure_address("https://id.example.com/realms/a"));
        assert!(secure_address("http://127.0.0.1:8080/"));
        assert!(secure_address("http://localhost/x"));
        assert!(!secure_address("http://id.example.com/"));
        assert!(!secure_address("ftp://id.example.com/"));
        assert!(!secure_address("not an address"));
        assert!(!secure_address("http://127.0.0.1.example.com/"));
    }
}
