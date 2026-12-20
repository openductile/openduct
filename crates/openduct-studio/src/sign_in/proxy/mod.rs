// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Signing in through a proxy in front of the studio (Cloudflare Access, Google IAP, Pomerium, oauth2-proxy, Authelia,
//! Authentik, Tailscale and others): the proxy signs the person in, and passes on who they are with every request.
//! The sign-in page needs no button: a person who comes through the proxy is signed in.
//!
//! - **A signed token** (the preferred form): a JWT in a header, checked on every request - its signature by a key of
//!   the proxy's published set (read again when a token names a key not held yet, at most once a minute), its issuer,
//!   its audience, and its times with a minute's leeway ([`super::token`]). A token naming no person (a service
//!   token's) is no one's identity.
//! - **Plain headers**: the person's name, e-mail address and groups, in headers the settings name. Anyone can send a
//!   header, so they are believed only on a connection from an address of `trusted_proxies`, which this form cannot
//!   be set up without; from any other address they are ignored (and the address logged, once).
//!
//! What a proxy says is held to as the other kinds' providers are: the same accounts, role rules, removal and audit
//! ([`super::access::admit`]). How the studio's session follows the proxy's identity is [`through`]'s to say.

mod read;
mod through;

#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::net::IpAddr;
use std::sync::Mutex;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use serde_json::{Map, Value};

use openduct_flow::ip_range::{IpRange, any_contains};

use super::access::{Groups, Identity, Refused};
use super::oidc::groups_of;
use super::token::{Checked, KeySet, Verify, verify};
use super::web::Web;
use crate::http::Call;

pub(crate) use through::{Through, through};

/// The longest token, name, address or list of groups read from a header.
const MAX_TOKEN: usize = 16 * 1024;
const MAX_TEXT: usize = 256;
const MAX_GROUPS: usize = 64 * 1024;
/// The most addresses whose ignored headers are logged, each once.
const MAX_IGNORED: usize = 1024;

/// A `proxy` provider: how its proxy passes people on, from where, and where they sign out at it.
#[derive(Debug)]
pub(crate) struct Proxy {
    form: Form,
    /// The addresses the proxy connects from. A signed token may come from any, when none are named.
    trusted: Vec<IpRange>,
    /// Where a person is sent to sign out at the proxy too.
    pub sign_out: Option<String>,
    /// The name OpenDuct's log calls the proxy by.
    pub called: &'static str,
    /// The addresses whose headers were ignored, each logged once.
    ignored: Mutex<HashSet<IpAddr>>,
    memory: through::Memory,
}

#[derive(Debug)]
enum Form {
    Signed(Box<Signed>),
    Headers(Headers),
}

/// A signed token's settings, and the proxy's keys as last read.
#[derive(Debug)]
struct Signed {
    /// The header it comes in, in small letters.
    header: String,
    issuer: String,
    audiences: Vec<String>,
    keys_url: String,
    /// The claims the subject, the address, the name and the groups are read from.
    claims: [String; 4],
    web: Web,
    keys: KeySet,
}

impl Signed {
    fn new(
        header: String,
        issuer: String,
        audiences: Vec<String>,
        keys_url: String,
        claims: [String; 4],
        web: Web,
    ) -> Self {
        Self {
            header,
            issuer,
            audiences,
            keys_url,
            claims,
            web,
            keys: KeySet::default(),
        }
    }
}

/// Plain headers' names, in small letters.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Headers {
    user: String,
    email: Option<String>,
    name: Option<String>,
    groups: Option<String>,
    separator: char,
}

/// What a request carries of the proxy's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Seen {
    /// No identity: none of the proxy's headers, a token naming no person, or headers from an address not trusted.
    Nobody,
    /// The person the proxy passed on, checked.
    Person(Identity),
    /// The proxy's token or headers, not taken: why.
    Refused(Refused),
}

impl Proxy {
    fn new(form: Form, trusted: Vec<IpRange>, sign_out: Option<String>, called: &'static str) -> Self {
        Self {
            form,
            trusted,
            sign_out,
            called,
            ignored: Mutex::new(HashSet::new()),
            memory: through::Memory::default(),
        }
    }

    /// Whether it names the addresses its proxy connects from.
    pub(crate) fn names_its_addresses(&self) -> bool {
        !self.trusted.is_empty()
    }

    /// The headers it reads, in small letters: the studio keeps them for it.
    pub(crate) fn headers(&self) -> Vec<&str> {
        match &self.form {
            Form::Signed(s) => vec![s.header.as_str()],
            Form::Headers(h) => {
                let mut names = vec![h.user.as_str()];
                for n in [&h.email, &h.name, &h.groups].into_iter().flatten() {
                    if !names.contains(&n.as_str()) {
                        names.push(n);
                    }
                }
                names
            }
        }
    }

    /// Who the proxy says `call` is from.
    pub(crate) async fn seen(&self, provider: &str, call: &Call) -> Seen {
        let values = |name: &str| -> Vec<&str> {
            call.headers
                .iter()
                .filter(|(k, _)| k == name)
                .map(|(_, v)| v.as_str())
                .collect()
        };
        if !self.headers().iter().any(|h| !values(h).is_empty()) {
            return Seen::Nobody;
        }
        if !self.trusted.is_empty() && !any_contains(&self.trusted, call.peer) {
            self.ignore(provider, call.peer);
            return Seen::Nobody;
        }
        let twice = self.headers().into_iter().find(|h| values(h).len() > 1);
        if let Some(name) = twice {
            return Seen::Refused(Refused::new(
                PASSED_ON_WRONGLY,
                format!("the header {name} came more than once"),
            ));
        }
        let one = |name: &str| {
            values(name)
                .first()
                .map(|v| v.trim().to_owned())
                .unwrap_or_default()
        };
        match &self.form {
            Form::Signed(s) => s.seen(&one(&s.header)).await,
            Form::Headers(h) => h.seen(&one),
        }
    }

    /// Headers of the proxy's from an address not trusted: ignored, and the address logged - once.
    fn ignore(&self, provider: &str, peer: IpAddr) {
        let Ok(mut ignored) = self.ignored.lock() else {
            return;
        };
        if ignored.contains(&peer) || ignored.len() > MAX_IGNORED {
            return;
        }
        ignored.insert(peer);
        if ignored.len() > MAX_IGNORED {
            tracing::warn!(
                provider,
                "proxy_headers_ignored: more addresses sent the proxy's headers than are logged - no more are"
            );
            return;
        }
        tracing::warn!(
            provider,
            address = %peer,
            "proxy_headers_ignored: a request carried the proxy's identity headers from an address not in \
             trusted_proxies - they are ignored and sign no one in (said once for each address)"
        );
    }
}

/// What a person is told when the proxy's token or headers cannot be taken.
const PASSED_ON_WRONGLY: &str =
    "the sign-in your proxy passed on could not be checked, so you are not signed in: ask your administrator";

impl Signed {
    async fn seen(&self, value: &str) -> Seen {
        let refused = |detail: String| Seen::Refused(Refused::new(PASSED_ON_WRONGLY, detail));
        let token = match value.split_once(' ') {
            Some((scheme, rest)) if scheme.eq_ignore_ascii_case("bearer") => rest.trim(),
            _ => value,
        };
        if token.is_empty() || token.len() > MAX_TOKEN {
            return refused(format!("the {} header holds no token it may", self.header));
        }
        let audiences: Vec<&str> = self.audiences.iter().map(String::as_str).collect();
        let expect = Verify {
            issuer: Some(&self.issuer),
            audiences: &audiences,
            required: &["exp", "iss", "aud"],
        };
        let keys = match self.keys.get(&self.web, &self.keys_url, false).await {
            Ok(keys) => keys,
            Err(e) => {
                return Seen::Refused(Refused::new(
                    "the proxy's keys cannot be read now, so your sign-in cannot be checked: try again in a minute",
                    e,
                ));
            }
        };
        let claims = match verify(token, &keys, &expect) {
            Err(Checked::UnknownKey) => {
                // The proxy may have a new key: its set is read again, at most once a minute.
                match self.keys.get(&self.web, &self.keys_url, true).await {
                    Ok(keys) => verify(token, &keys, &expect),
                    Err(e) => return refused(e),
                }
            }
            other => other,
        };
        match claims {
            Ok(claims) => self.identity(&claims),
            Err(Checked::UnknownKey) => {
                refused("its token is signed with a key the proxy does not list".to_owned())
            }
            Err(Checked::Invalid(why)) => refused(format!("its token was refused: {why}")),
        }
    }

    fn identity(&self, claims: &Map<String, Value>) -> Seen {
        let [subject, email, name, groups] = &self.claims;
        let text = |c: &str| {
            claim(claims, c)
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or_default()
                .to_owned()
        };
        let subject = text(subject);
        if subject.is_empty() {
            // A token naming no person (a service token's): no one's identity.
            return Seen::Nobody;
        }
        Seen::Person(Identity {
            subject,
            email: text(email).to_lowercase(),
            email_trusted: true,
            name: text(name),
            groups: Groups::Known(groups_of(claim(claims, groups))),
            name_id: None,
            session: None,
        })
    }
}

/// The claim `name` holds: the claim of that name, or - when there is none and the name has dots - the claim its
/// path names (`custom.groups`: the `groups` of the `custom` claim).
fn claim<'a>(claims: &'a Map<String, Value>, name: &str) -> Option<&'a Value> {
    if let Some(v) = claims.get(name) {
        return Some(v);
    }
    let mut parts = name.split('.');
    let mut at = claims.get(parts.next()?)?;
    for part in parts {
        at = at.get(part)?;
    }
    Some(at)
}

impl Headers {
    fn seen(&self, one: &dyn Fn(&str) -> String) -> Seen {
        let refused = |detail: String| Seen::Refused(Refused::new(PASSED_ON_WRONGLY, detail));
        let read = |header: &Option<String>| header.as_deref().map(one).unwrap_or_default();
        let (user, email, name, groups) = (
            one(&self.user),
            read(&self.email),
            read(&self.name),
            read(&self.groups),
        );
        for (header, value, most) in [
            (Some(&self.user), &user, MAX_TEXT),
            (self.email.as_ref(), &email, MAX_TEXT),
            (self.name.as_ref(), &name, MAX_TEXT),
            (self.groups.as_ref(), &groups, MAX_GROUPS),
        ] {
            if value.len() > most || value.chars().any(char::is_control) {
                let header = header.map_or("", String::as_str);
                return refused(format!("the header {header} holds what no proxy writes"));
            }
        }
        if user.is_empty() {
            // The proxy names no one: no identity (its other headers alone are not one).
            return Seen::Nobody;
        }
        let email = if email.is_empty() && user.contains('@') {
            user.clone()
        } else {
            email
        };
        let groups: Vec<String> = groups
            .split(self.separator)
            .map(|g| g.trim().trim_start_matches('/').to_lowercase())
            .filter(|g| !g.is_empty())
            .take(5_000)
            .collect();
        Seen::Person(Identity {
            subject: user,
            email: email.to_lowercase(),
            email_trusted: true,
            name,
            groups: Groups::Known(groups),
            name_id: None,
            session: None,
        })
    }
}

/// What a session made for `identity`, signed in through provider `provider`, is bound to: a digest of who the person
/// is and what the proxy says of them. Another person, or the same with other groups, another address or another
/// name, is another binding - and another sign-in, whose roles are worked out again.
pub(crate) fn binding(provider: &str, identity: &Identity) -> String {
    let mut groups = match &identity.groups {
        Groups::Known(g) => g.clone(),
        Groups::Unknown(_) => Vec::new(),
    };
    groups.sort();
    groups.dedup();
    let mut held = Vec::new();
    for part in [
        provider,
        &identity.subject,
        &identity.email,
        &identity.name,
        &groups.join("\n"),
    ] {
        held.extend_from_slice(&(part.len() as u64).to_be_bytes());
        held.extend_from_slice(part.as_bytes());
    }
    let digest = ring::digest::digest(&ring::digest::SHA256, &held);
    B64.encode(digest.as_ref().get(..18).unwrap_or_default())
}
