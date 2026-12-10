// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What embedding signs and checks: the one-time code a host site's server is given for a frame, the framed session
//! it becomes, the sites a workspace names, and the page a frame opens.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use serde::{Deserialize, Serialize};

use crate::model::Role;

/// The longest signed value read: a code or a cookie.
const MAX_SIGNED: usize = 2048;
/// The longest page a frame opens.
const MAX_OPEN: usize = 500;

/// A one-time code, or the framed session it becomes: who, in which workspace, for which site, until when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Pass {
    /// `code` or `session`: one is never taken for the other.
    pub kind: String,
    pub email: String,
    /// The account's session generation: signing out everywhere, or a new password, ends it.
    pub generation: u64,
    pub workspace: String,
    pub site: String,
    /// At most this role, whatever the person's.
    pub role: Role,
    /// The page the frame opens (a code's).
    #[serde(default)]
    pub open: String,
    /// What makes each code its own: it is used once.
    #[serde(default)]
    pub nonce: String,
    /// Until when, in seconds since 1970.
    pub expires: u64,
}

/// `pass`, signed with `sign` (the studio's key): `payload.signature`.
pub(crate) fn seal(pass: &Pass, sign: impl Fn(&str) -> String) -> String {
    let payload = B64.encode(serde_json::to_vec(pass).unwrap_or_default());
    let signature = sign(&format!("embed|{payload}"));
    format!("{payload}.{signature}")
}

/// The pass a value holds, if `signed` says it is ours, of `kind`, and not expired at `now`.
pub(crate) fn open(value: &str, kind: &str, now: u64, signed: impl Fn(&str, &str) -> bool) -> Option<Pass> {
    if value.len() > MAX_SIGNED {
        return None;
    }
    let (payload, signature) = value.split_once('.')?;
    if !signed(&format!("embed|{payload}"), signature) {
        return None;
    }
    let pass: Pass = serde_json::from_slice(&B64.decode(payload).ok()?).ok()?;
    (pass.kind == kind && pass.expires > now).then_some(pass)
}

/// A site as a frame's parent is named: `https://host[:port]`, small letters, nothing after. Plain `http` only for
/// this machine (`localhost`, `127.0.0.1`), for trying it out.
pub(crate) fn site(given: &str) -> Result<String, String> {
    let wrong = || format!("{given}: a site as https://portal.example.com, nothing after its name");
    let lower = given.trim().trim_end_matches('/').to_ascii_lowercase();
    let (scheme, host) = lower.split_once("://").ok_or_else(wrong)?;
    let name = host.rsplit_once(':').map_or(host, |(n, port)| {
        if port.chars().all(|c| c.is_ascii_digit()) && !port.is_empty() {
            n
        } else {
            ""
        }
    });
    let good_name = !name.is_empty()
        && name.len() <= 253
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
        && !name.starts_with(['.', '-']);
    if !good_name || host.contains(['/', '?', '#', '@', '*']) {
        return Err(wrong());
    }
    match scheme {
        "https" => Ok(lower),
        "http" if name == "localhost" || name == "127.0.0.1" => Ok(lower),
        _ => Err(format!("{given}: a site on https")),
    }
}

/// The studio's page a frame opens: a path of the studio's own (`/`, `/workflows/...`), never another site, its API
/// or a hook.
pub(crate) fn page(given: Option<&str>) -> Result<String, String> {
    let path = given.map(str::trim).filter(|p| !p.is_empty()).unwrap_or("/");
    let wrong = || "open: a page of the studio, as /workflows/<id>".to_owned();
    if path.len() > MAX_OPEN
        || !path.starts_with('/')
        || path.starts_with("//")
        || path.contains(['\\', '\r', '\n', '\t', ' '])
        || ["/api/", "/hooks/", "/embed/", "/waits/"]
            .iter()
            .any(|p| path.starts_with(p))
    {
        return Err(wrong());
    }
    Ok(path.to_owned())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn pass(kind: &str, expires: u64) -> Pass {
        Pass {
            kind: kind.to_owned(),
            email: "ana@example.com".to_owned(),
            generation: 2,
            workspace: "w1".to_owned(),
            site: "https://portal.example.com".to_owned(),
            role: Role::Viewer,
            open: "/workflows/x".to_owned(),
            nonce: "n1".to_owned(),
            expires,
        }
    }

    // A stand-in for the studio's key: the text reversed.
    fn sign(text: &str) -> String {
        B64.encode(text.chars().rev().collect::<String>())
    }

    fn signed(text: &str, signature: &str) -> bool {
        sign(text) == signature
    }

    #[test]
    fn a_pass_is_read_back_only_as_signed_of_its_kind_and_in_time() {
        let code = seal(&pass("code", 100), sign);
        assert_eq!(open(&code, "code", 99, signed), Some(pass("code", 100)));
        assert_eq!(open(&code, "code", 100, signed), None, "expired");
        assert_eq!(
            open(&code, "session", 99, signed),
            None,
            "a code is not a session"
        );
        let (payload, signature) = code.split_once('.').unwrap();
        let other = B64.encode(
            serde_json::to_vec(&Pass {
                role: Role::Admin,
                ..pass("code", 100)
            })
            .unwrap(),
        );
        assert_eq!(
            open(&format!("{other}.{signature}"), "code", 99, signed),
            None,
            "changed"
        );
        assert_eq!(open(payload, "code", 99, signed), None);
        assert_eq!(open(&"x".repeat(5000), "code", 99, signed), None);
    }

    #[test]
    fn sites_are_https_origins() {
        assert_eq!(
            site("https://Portal.Example.com/").unwrap(),
            "https://portal.example.com"
        );
        assert_eq!(
            site("https://portal.example.com:8443").unwrap(),
            "https://portal.example.com:8443"
        );
        assert_eq!(site("http://localhost:3000").unwrap(), "http://localhost:3000");
        assert!(site("http://portal.example.com").unwrap_err().contains("https"));
        assert!(site("https://portal.example.com/app").is_err());
        assert!(site("https://*.example.com").is_err());
        assert!(site("https://user@portal.example.com").is_err());
        assert!(site("portal.example.com").is_err());
        assert!(site("https://portal.example.com:x").is_err());
        assert!(site("javascript://alert(1)").is_err());
    }

    #[test]
    fn a_frame_opens_a_page_of_the_studio_only() {
        assert_eq!(page(None).unwrap(), "/");
        assert_eq!(
            page(Some("/workflows/6f1c?tab=runs")).unwrap(),
            "/workflows/6f1c?tab=runs"
        );
        for wrong in [
            "//evil.example.com",
            "https://evil.example.com",
            "/api/tokens",
            "/embed/x",
            "/\\evil",
            "x",
        ] {
            assert!(page(Some(wrong)).is_err(), "{wrong}");
        }
    }
}
