// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! OpenID Connect: Okta, Google, Auth0, Keycloak, Entra ID ([`super::entra`]) and any other provider that speaks it.
//!
//! - **Discovery**: the provider's settings are read from `<issuer>/.well-known/openid-configuration`, whose `issuer`
//!   must be the one given, and read again after a day.
//! - **The authorization code flow with PKCE** (S256), a `state` the browser's pending sign-in holds, and a `nonce`
//!   the ID token must carry back.
//! - **The ID token** is checked in full: signed (RS256, RS384, RS512, PS256, PS384, PS512, ES256, ES384 or EdDSA -
//!   never HMAC, never none) by a key of the provider's own set, which is read again when a token names a key it does
//!   not hold yet (the provider's keys rotate) but at most once a minute; its `iss`, its `aud` (and `azp`), `exp`,
//!   `nbf` and `iat` (issued within the last ten minutes) with a minute's leeway, and its `nonce`.
//! - **Userinfo** is asked only when the ID token leaves out the address, the name or the groups; its `sub` must be
//!   the token's.

use std::sync::Mutex;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use jsonwebtoken::jwk::Jwk;
use serde::Deserialize;
use serde_json::{Map, Value};

use super::access::{Groups, Identity, Refused};
use super::entra::Entra;
use super::pending::{Pending, random, same};
use super::settings::{Base, Secret, secret_file, text_file, typed};
use super::token::Checked;
use super::token::{KeySet, LEEWAY, Verify, verify};
use super::web::{Web, checked, host_of};

/// How long the provider's settings are kept before they are read again, in seconds.
const KEPT: u64 = 24 * 3600;
/// How old an ID token may be, in seconds.
const TOKEN_AGE: u64 = 600;

/// How the studio proves it is the client when it trades a code for tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClientAuth {
    /// HTTP basic, the default of OpenID Connect.
    Basic,
    /// In the form's body.
    Post,
    /// No secret: PKCE alone (a public client).
    None,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    #[serde(default)]
    issuer: Option<String>,
    client_id: String,
    #[serde(default)]
    client_secret_file: Option<String>,
    #[serde(default)]
    client_auth: Option<String>,
    #[serde(default)]
    scopes: Option<Vec<String>>,
    #[serde(default)]
    email_claim: Option<String>,
    #[serde(default)]
    name_claim: Option<String>,
    #[serde(default)]
    groups_claim: Option<String>,
    #[serde(default)]
    trust_email: bool,
    #[serde(default)]
    ca_file: Option<String>,
    // Entra ID alone.
    #[serde(default)]
    tenant: Option<String>,
    #[serde(default)]
    tenants: Vec<String>,
    #[serde(default)]
    cloud: Option<String>,
}

/// The provider's settings, as discovery found them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Discovered {
    pub authorization: String,
    pub token: String,
    pub jwks: String,
    pub userinfo: Option<String>,
    pub end_session: Option<String>,
    /// How the token endpoint takes a client's secret (empty: not said, so HTTP basic).
    pub auth_methods: Vec<String>,
}

#[derive(Debug, Default)]
struct Cache {
    discovered: Option<(Discovered, u64)>,
}

/// An OpenID Connect provider.
#[derive(Debug)]
pub(crate) struct Oidc {
    pub issuer: String,
    pub client_id: String,
    secret: Option<Secret>,
    auth: ClientAuth,
    scopes: String,
    email_claim: String,
    name_claim: String,
    groups_claim: String,
    trust_email: bool,
    /// Entra ID: its tenant rules and claims.
    pub entra: Option<Entra>,
    /// Where the provider sends a person back, and where after signing out.
    pub redirect: String,
    signed_out: String,
    web: Web,
    cache: Mutex<Cache>,
    keys: KeySet,
}

fn now() -> u64 {
    crate::model::now()
}

impl Oidc {
    /// The settings of an `oidc` (or, `entra` set, an `entra`) provider `id`.
    pub(crate) fn read(value: &Value, id: &str, base: &Base, entra: bool) -> Result<Self, String> {
        let raw: Raw = typed(value)?;
        let entra = if entra {
            if raw.issuer.is_some() {
                return Err("issuer: not given for Entra ID - its tenant says it".to_owned());
            }
            if raw.trust_email {
                return Err("trust_email: Entra ID's addresses are checked as its own rules say".to_owned());
            }
            Some(Entra::read(
                raw.tenant.as_deref(),
                &raw.tenants,
                raw.cloud.as_deref(),
            )?)
        } else {
            if raw.tenant.is_some() || !raw.tenants.is_empty() || raw.cloud.is_some() {
                return Err(
                    "tenant, tenants and cloud are Entra ID's: write entra: instead of oidc:".to_owned(),
                );
            }
            None
        };
        let issuer = match (&entra, raw.issuer.as_deref()) {
            (Some(e), _) => e.discovery_issuer(),
            (None, Some(i)) if !i.trim().is_empty() => i.trim().trim_end_matches('/').to_owned(),
            (None, _) => {
                return Err("issuer: the provider's address, as https://login.example.com".to_owned());
            }
        };
        checked(&issuer, "issuer")?;
        let client_id = raw.client_id.trim().to_owned();
        if client_id.is_empty() || client_id.len() > 512 {
            return Err("client_id: the studio's client id at the provider".to_owned());
        }
        let secret = raw
            .client_secret_file
            .as_deref()
            .map(|f| secret_file(f, "client_secret_file"))
            .transpose()?;
        let auth = match (raw.client_auth.as_deref(), &secret) {
            (None | Some("basic"), Some(_)) => ClientAuth::Basic,
            (Some("post"), Some(_)) => ClientAuth::Post,
            (None | Some("none"), None) => ClientAuth::None,
            (Some("basic" | "post"), None) => {
                return Err("client_auth: basic and post need client_secret_file".to_owned());
            }
            (Some("none"), Some(_)) => return Err("client_auth: none takes no client_secret_file".to_owned()),
            (Some(other), _) => return Err(format!("client_auth: basic, post or none - not {other:?}")),
        };
        let scopes = raw.scopes.unwrap_or_else(|| {
            ["openid", "email", "profile"]
                .iter()
                .map(|s| (*s).to_owned())
                .collect()
        });
        if !scopes.iter().any(|s| s == "openid")
            || scopes
                .iter()
                .any(|s| s.is_empty() || s.contains(|c: char| c.is_whitespace() || c.is_control()))
        {
            return Err("scopes: openid and others, each one word".to_owned());
        }
        let claim = |given: Option<String>, default: &str, what: &str| -> Result<String, String> {
            let c = given.unwrap_or_else(|| default.to_owned());
            if c.is_empty() || c.len() > 200 {
                return Err(format!("{what}: the name of a claim"));
            }
            Ok(c)
        };
        let ca = raw
            .ca_file
            .as_deref()
            .map(|f| text_file(f, "ca_file"))
            .transpose()?;
        let email_default = if entra.is_some() {
            "preferred_username"
        } else {
            "email"
        };
        Ok(Self {
            issuer,
            client_id,
            secret,
            auth,
            scopes: scopes.join(" "),
            email_claim: claim(raw.email_claim, email_default, "email_claim")?,
            name_claim: claim(raw.name_claim, "name", "name_claim")?,
            groups_claim: claim(raw.groups_claim, "groups", "groups_claim")?,
            trust_email: raw.trust_email,
            entra,
            redirect: base.at(&format!("/sso/{id}/callback")),
            signed_out: base.at("/"),
            web: Web::new(ca.as_deref())?,
            cache: Mutex::new(Cache::default()),
            keys: KeySet::default(),
        })
    }

    /// The provider's settings: kept, or read again.
    pub(crate) async fn discovered(&self) -> Result<Discovered, String> {
        if let Ok(cache) = self.cache.lock()
            && let Some((d, at)) = &cache.discovered
            && now() < at.saturating_add(KEPT)
        {
            return Ok(d.clone());
        }
        let url = format!("{}/.well-known/openid-configuration", self.issuer);
        let doc = self.web.json(&url, None).await?;
        let d = self.read_discovery(&doc)?;
        if let Ok(mut cache) = self.cache.lock() {
            cache.discovered = Some((d.clone(), now()));
        }
        Ok(d)
    }

    /// The settings a discovery document gives, checked: its issuer is this provider's, its addresses HTTPS.
    pub(crate) fn read_discovery(&self, doc: &Value) -> Result<Discovered, String> {
        let text = |k: &str| doc.get(k).and_then(Value::as_str).map(str::to_owned);
        let issuer = text("issuer").unwrap_or_default();
        let fits = match &self.entra {
            Some(e) => e.discovery_fits(&issuer),
            None => issuer.trim_end_matches('/') == self.issuer,
        };
        if !fits {
            return Err(format!(
                "{} says its issuer is {issuer:?}, not {:?}: give the issuer exactly as the provider names it",
                host_of(&self.issuer),
                self.issuer
            ));
        }
        let address = |k: &str| -> Result<String, String> {
            let a = text(k).ok_or_else(|| format!("the provider's settings have no {k}"))?;
            checked(&a, k)?;
            Ok(a)
        };
        let optional = |k: &str| text(k).filter(|a| checked(a, k).is_ok());
        let methods = doc
            .get("token_endpoint_auth_methods_supported")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
            .unwrap_or_default();
        Ok(Discovered {
            authorization: address("authorization_endpoint")?,
            token: address("token_endpoint")?,
            jwks: address("jwks_uri")?,
            userinfo: optional("userinfo_endpoint"),
            end_session: optional("end_session_endpoint"),
            auth_methods: methods,
        })
    }

    /// Where a person signing in is sent, and what their browser holds meanwhile.
    pub(crate) async fn start(&self, provider: &str) -> Result<(String, Pending), String> {
        let d = self.discovered().await?;
        let pending = Pending {
            provider: provider.to_owned(),
            state: random(32)?,
            nonce: random(32)?,
            verifier: random(32)?,
            request: String::new(),
            made: now(),
        };
        let challenge = B64.encode(ring::digest::digest(
            &ring::digest::SHA256,
            pending.verifier.as_bytes(),
        ));
        let mut url = checked(&d.authorization, "authorization_endpoint")?;
        url.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", &self.client_id)
            .append_pair("redirect_uri", &self.redirect)
            .append_pair("scope", &self.scopes)
            .append_pair("state", &pending.state)
            .append_pair("nonce", &pending.nonce)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256");
        Ok((url.to_string(), pending))
    }

    /// The person a code the provider sent back stands for: traded for tokens, the ID token checked, the userinfo
    /// asked when needed.
    pub(crate) async fn finish(&self, pending: &Pending, code: &str) -> Result<Identity, Refused> {
        let failed = |detail: String| {
            Refused::new(
                "the provider's answer could not be checked, so you are not signed in: try again, or ask your \
                 administrator",
                detail,
            )
        };
        let unreachable = |detail: String| {
            Refused::new(
                "the provider cannot be reached now: try again in a minute",
                detail,
            )
        };
        let d = self.discovered().await.map_err(unreachable)?;
        let tokens = self.trade(&d, pending, code).await?;
        let id_token = tokens
            .get("id_token")
            .and_then(Value::as_str)
            .ok_or_else(|| failed("the provider's answer has no ID token".to_owned()))?;
        let expect = Expect {
            issuer: self
                .entra
                .as_ref()
                .map_or(Some(self.issuer.as_str()), Entra::fixed_issuer),
            client_id: &self.client_id,
            nonce: &pending.nonce,
            now: now(),
        };
        let mut claims =
            match check_id_token(id_token, &self.keys(false).await.map_err(unreachable)?, &expect) {
                Err(Checked::UnknownKey) => {
                    // The provider may have a new key: its set is read again, at most once a minute.
                    let keys = self.keys(true).await.map_err(unreachable)?;
                    check_id_token(id_token, &keys, &expect)
                }
                other => other,
            }
            .map_err(|e| failed(e.to_string()))?;
        if let Some(entra) = &self.entra {
            entra.check(&claims).map_err(failed)?;
        }
        let missing = |claims: &Map<String, Value>| {
            [&self.email_claim, &self.name_claim, &self.groups_claim]
                .iter()
                .any(|c| !claims.contains_key(c.as_str()))
        };
        let overage = self
            .entra
            .as_ref()
            .is_some_and(|_| Entra::groups_overage(&claims));
        if missing(&claims)
            && !overage
            && let (Some(at), Some(access)) =
                (&d.userinfo, tokens.get("access_token").and_then(Value::as_str))
        {
            let info = self.web.json(at, Some(access)).await.map_err(unreachable)?;
            if info.get("sub") != claims.get("sub") {
                return Err(failed("the userinfo's sub is not the ID token's".to_owned()));
            }
            if let Value::Object(info) = info {
                for (k, v) in info {
                    claims.entry(k).or_insert(v);
                }
            }
        }
        Ok(self.identity(&claims))
    }

    async fn trade(
        &self,
        d: &Discovered,
        pending: &Pending,
        code: &str,
    ) -> Result<Map<String, Value>, Refused> {
        let mut form = vec![
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", self.redirect.as_str()),
            ("code_verifier", pending.verifier.as_str()),
        ];
        let secret = self.secret.as_ref().map(Secret::reveal).unwrap_or_default();
        let basic = match self.auth {
            ClientAuth::Basic => Some((self.client_id.as_str(), secret)),
            ClientAuth::Post => {
                form.push(("client_id", &self.client_id));
                form.push(("client_secret", secret));
                None
            }
            ClientAuth::None => {
                form.push(("client_id", &self.client_id));
                None
            }
        };
        let (status, answer) = self
            .web
            .form(&d.token, &form, basic)
            .await
            .map_err(|e| Refused::new("the provider cannot be reached now: try again in a minute", e))?;
        match answer {
            Value::Object(tokens) if (200..300).contains(&status) => Ok(tokens),
            other => {
                // What the provider said, in its own words: an error code (never a token, which a refusal holds none of).
                let code = other
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("no error code");
                let code: String = code.chars().filter(char::is_ascii_graphic).take(80).collect();
                Err(Refused::new(
                    "the provider would not complete the sign-in: try again, or ask your administrator",
                    format!("the token endpoint answered {status} ({code})"),
                ))
            }
        }
    }

    /// The provider's keys: kept, or read again (`again`: a token names a key not held, at most once a minute).
    async fn keys(&self, again: bool) -> Result<Vec<Jwk>, String> {
        let d = self.discovered().await?;
        Ok(self.keys.get(&self.web, &d.jwks, again).await?.to_vec())
    }

    /// Who the claims say the person is.
    fn identity(&self, claims: &Map<String, Value>) -> Identity {
        if let Some(entra) = &self.entra {
            return entra.identity(claims, &self.email_claim, &self.name_claim, &self.groups_claim);
        }
        let text = |k: &str| {
            claims
                .get(k)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        let verified = matches!(claims.get("email_verified"), Some(Value::Bool(true)))
            || claims.get("email_verified").and_then(Value::as_str) == Some("true");
        Identity {
            subject: text("sub"),
            email: text(&self.email_claim).to_lowercase(),
            email_trusted: verified || self.trust_email,
            name: text(&self.name_claim),
            groups: Groups::Known(groups_of(claims.get(&self.groups_claim))),
            name_id: None,
            session: None,
        }
    }

    /// Where a person signed in through this provider is sent to sign out there too, if it says where.
    pub(crate) async fn sign_out(&self) -> Option<String> {
        let d = self.discovered().await.ok()?;
        let mut url = checked(d.end_session.as_deref()?, "end_session_endpoint").ok()?;
        url.query_pairs_mut()
            .append_pair("client_id", &self.client_id)
            .append_pair("post_logout_redirect_uri", &self.signed_out);
        Some(url.to_string())
    }
}

/// The groups a claim holds: a list of names or ids, or one; in small letters, a group's path (`/engineering`, as
/// Keycloak writes one) without its leading `/`.
pub(crate) fn groups_of(claim: Option<&Value>) -> Vec<String> {
    let one = |g: &str| g.trim().trim_start_matches('/').to_lowercase();
    let mut out: Vec<String> = match claim {
        Some(Value::Array(items)) => items.iter().filter_map(Value::as_str).map(one).collect(),
        Some(Value::String(g)) => vec![one(g)],
        _ => Vec::new(),
    };
    out.retain(|g| !g.is_empty());
    out.truncate(5_000);
    out
}

/// What an ID token must say.
#[derive(Debug, Clone)]
pub(crate) struct Expect<'a> {
    /// Its issuer; `None`: checked by Entra ID's rules instead (a token of any tenant allowed).
    pub issuer: Option<&'a str>,
    pub client_id: &'a str,
    pub nonce: &'a str,
    pub now: u64,
}

/// The claims of `token`, if it is an ID token signed by one of `keys` and says what `expect` says.
pub(crate) fn check_id_token(
    token: &str,
    keys: &[Jwk],
    expect: &Expect<'_>,
) -> Result<Map<String, Value>, Checked> {
    let invalid = |why: &str| Checked::Invalid(why.to_owned());
    let claims = verify(
        token,
        keys,
        &Verify {
            issuer: expect.issuer,
            audiences: &[expect.client_id],
            required: &["exp", "iss", "aud", "sub"],
        },
    )?;
    // azp: when the token is for several audiences, it must name this client as the one it was issued to.
    let audiences = match claims.get("aud") {
        Some(Value::Array(a)) => a.len(),
        _ => 1,
    };
    match claims.get("azp").and_then(Value::as_str) {
        Some(azp) if azp != expect.client_id => return Err(invalid("it was issued to another client (azp)")),
        None if audiences > 1 => {
            return Err(invalid(
                "it is for several clients and names none as its own (azp)",
            ));
        }
        _ => {}
    }
    let iat = claims
        .get("iat")
        .and_then(Value::as_u64)
        .ok_or_else(|| invalid("it has no iat"))?;
    if iat > expect.now.saturating_add(LEEWAY) {
        return Err(invalid("it was issued in the future"));
    }
    if iat.saturating_add(TOKEN_AGE + LEEWAY) < expect.now {
        return Err(invalid("it was issued too long ago"));
    }
    let nonce = claims.get("nonce").and_then(Value::as_str).unwrap_or_default();
    if !same(nonce, expect.nonce) {
        return Err(invalid("its nonce is not the sign-in's"));
    }
    Ok(claims)
}

#[cfg(test)]
#[path = "oidc_tests.rs"]
mod tests;
