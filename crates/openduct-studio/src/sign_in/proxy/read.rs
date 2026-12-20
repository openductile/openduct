// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A `proxy:` provider's settings, as the sign-in file gives them: a preset for a proxy people use, or each setting
//! by hand - and every setting a preset gives may be given instead.
//!
//! | `preset` | Form | Header(s) | Needs |
//! |---|---|---|---|
//! | `cloudflare-access` | signed | `Cf-Access-Jwt-Assertion` | `team_domain`, `audience` (the application's AUD tag) |
//! | `google-iap` | signed | `x-goog-iap-jwt-assertion` | `audience` (`/projects/<number>/...`) |
//! | `pomerium` | signed | `X-Pomerium-Jwt-Assertion` | `domain` (the route's: the token's issuer and audience) |
//! | `remote-user` | headers | `Remote-User`, `Remote-Email`, `Remote-Name`, `Remote-Groups` | `trusted_proxies` |
//! | `oauth2-proxy` | headers | `X-Auth-Request-User`, `-Email`, `-Groups` | `trusted_proxies` |
//! | `x-forwarded-user` | headers | `X-Forwarded-User`, `-Email`, `-Groups` | `trusted_proxies` |
//! | `tailscale` | headers | `Tailscale-User-Login`, `Tailscale-User-Name` | `trusted_proxies` |

use serde::Deserialize;
use serde_json::Value;

use openduct_flow::ip_range::IpRange;

use super::{Form, Headers, Proxy, Signed};
use crate::sign_in::settings::{text_file, typed};
use crate::sign_in::web::{Web, checked};

/// The most addresses and ranges `trusted_proxies` lists.
const MAX_TRUSTED: usize = 100;

/// Headers the studio reads for itself: never a proxy's identity.
const THE_STUDIOS: &[&str] = &[
    "cookie",
    "host",
    "origin",
    "content-type",
    "content-length",
    "x-forwarded-for",
    "forwarded",
    "a2a-version",
];

#[derive(Deserialize)]
#[serde(untagged)]
enum OneOrMany {
    One(String),
    Many(Vec<String>),
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Raw {
    #[serde(default)]
    preset: Option<String>,
    // A signed token.
    #[serde(default)]
    header: Option<String>,
    #[serde(default)]
    issuer: Option<String>,
    #[serde(default)]
    audience: Option<OneOrMany>,
    #[serde(default)]
    keys_url: Option<String>,
    #[serde(default)]
    subject_claim: Option<String>,
    #[serde(default)]
    email_claim: Option<String>,
    #[serde(default)]
    name_claim: Option<String>,
    #[serde(default)]
    groups_claim: Option<String>,
    #[serde(default)]
    ca_file: Option<String>,
    #[serde(default)]
    team_domain: Option<String>,
    #[serde(default)]
    domain: Option<String>,
    // Plain headers.
    #[serde(default)]
    user_header: Option<String>,
    #[serde(default)]
    email_header: Option<String>,
    #[serde(default)]
    name_header: Option<String>,
    #[serde(default)]
    groups_header: Option<String>,
    #[serde(default)]
    groups_separator: Option<String>,
    // Both.
    #[serde(default)]
    trusted_proxies: Option<OneOrMany>,
    #[serde(default)]
    sign_out_url: Option<String>,
}

/// The proxies a preset is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Preset {
    CloudflareAccess,
    GoogleIap,
    Pomerium,
    RemoteUser,
    Oauth2Proxy,
    XForwardedUser,
    Tailscale,
}

const PRESETS: &str =
    "cloudflare-access, google-iap, pomerium, remote-user, oauth2-proxy, x-forwarded-user or tailscale";

impl Preset {
    fn named(name: &str) -> Result<Self, String> {
        Ok(match name.trim() {
            "cloudflare-access" => Self::CloudflareAccess,
            "google-iap" => Self::GoogleIap,
            "pomerium" => Self::Pomerium,
            "remote-user" => Self::RemoteUser,
            "oauth2-proxy" => Self::Oauth2Proxy,
            "x-forwarded-user" => Self::XForwardedUser,
            "tailscale" => Self::Tailscale,
            other => return Err(format!("preset: {PRESETS} - not {other:?}")),
        })
    }

    fn signed(self) -> bool {
        matches!(self, Self::CloudflareAccess | Self::GoogleIap | Self::Pomerium)
    }

    /// The name OpenDuct's log calls the proxy by.
    fn called(self) -> &'static str {
        match self {
            Self::CloudflareAccess => "Cloudflare Access",
            Self::GoogleIap => "Google IAP",
            Self::Pomerium => "Pomerium",
            Self::RemoteUser => "the proxy (Remote-User)",
            Self::Oauth2Proxy => "oauth2-proxy",
            Self::XForwardedUser => "the proxy (X-Forwarded-User)",
            Self::Tailscale => "Tailscale",
        }
    }

    /// Where a person signs out at the proxy, when it has one address for it on every installation.
    fn sign_out(self) -> Option<&'static str> {
        match self {
            Self::CloudflareAccess => Some("/cdn-cgi/access/logout"),
            Self::Pomerium => Some("/.pomerium/sign_out"),
            Self::Oauth2Proxy => Some("/oauth2/sign_out"),
            _ => None,
        }
    }
}

impl Proxy {
    /// The settings of a `proxy` provider.
    pub(crate) fn read(value: &Value) -> Result<Self, String> {
        let raw: Raw = typed(value)?;
        let preset = raw.preset.as_deref().map(Preset::named).transpose()?;
        let signed_given = raw.header.is_some()
            || raw.issuer.is_some()
            || raw.audience.is_some()
            || raw.keys_url.is_some()
            || raw.subject_claim.is_some()
            || raw.email_claim.is_some()
            || raw.name_claim.is_some()
            || raw.groups_claim.is_some()
            || raw.ca_file.is_some();
        let plain_given = raw.user_header.is_some()
            || raw.email_header.is_some()
            || raw.name_header.is_some()
            || raw.groups_header.is_some()
            || raw.groups_separator.is_some();
        let signed = match (preset, signed_given, plain_given) {
            (_, true, true) => {
                return Err(
                    "a proxy passes on a signed token (header, issuer, audience, keys_url) or plain headers \
                     (user_header and the others), not both"
                        .to_owned(),
                );
            }
            (Some(p), _, _) if p.signed() && plain_given => {
                return Err(format!(
                    "preset {}: a signed token's - user_header and the others are for plain headers",
                    raw.preset.as_deref().unwrap_or_default()
                ));
            }
            (Some(p), _, _) if !p.signed() && signed_given => {
                return Err(format!(
                    "preset {}: plain headers' - header, issuer, audience, keys_url and the claims are for a \
                     signed token",
                    raw.preset.as_deref().unwrap_or_default()
                ));
            }
            (Some(p), _, _) => p.signed(),
            (None, true, false) => true,
            (None, false, true) => false,
            (None, false, false) => {
                return Err(format!(
                    "preset: {PRESETS}; or header, issuer, audience and keys_url for a signed token; or user_header \
                     and trusted_proxies for plain headers"
                ));
            }
        };
        if raw.team_domain.is_some() && preset != Some(Preset::CloudflareAccess) {
            return Err("team_domain: for preset: cloudflare-access".to_owned());
        }
        if raw.domain.is_some() && preset != Some(Preset::Pomerium) {
            return Err("domain: for preset: pomerium".to_owned());
        }
        let trusted = trusted(raw.trusted_proxies.as_ref())?;
        let form = if signed {
            Form::Signed(Box::new(signed_form(&raw, preset)?))
        } else {
            if trusted.is_empty() {
                return Err(
                    "trusted_proxies: the addresses the proxy connects to the studio from (10.0.0.5, 10.0.0.0/24) - \
                     needed for plain headers, which anyone could send: from any other address they are ignored"
                        .to_owned(),
                );
            }
            Form::Headers(plain_form(&raw, preset)?)
        };
        let sign_out = match (&raw.sign_out_url, preset.and_then(Preset::sign_out)) {
            (Some(given), _) => Some(sign_out_url(given)?),
            (None, preset) => preset.map(str::to_owned),
        };
        Ok(Self::new(
            form,
            trusted,
            sign_out,
            preset.map_or("the proxy", Preset::called),
        ))
    }
}

fn texts(given: Option<&OneOrMany>) -> Vec<String> {
    match given {
        None => Vec::new(),
        Some(OneOrMany::One(t)) => t
            .split([',', ' '])
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_owned)
            .collect(),
        Some(OneOrMany::Many(ts)) => ts
            .iter()
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty())
            .collect(),
    }
}

/// The addresses and ranges the proxy connects from: never every address.
fn trusted(given: Option<&OneOrMany>) -> Result<Vec<IpRange>, String> {
    let texts = texts(given);
    if texts.len() > MAX_TRUSTED {
        return Err(format!("trusted_proxies: at most {MAX_TRUSTED}"));
    }
    texts
        .iter()
        .map(|t| {
            let range = IpRange::parse(t).map_err(|e| format!("trusted_proxies: {e}"))?;
            if range.to_string().ends_with("/0") {
                return Err(format!(
                    "trusted_proxies: {t:?} is every address - name the proxy's own addresses"
                ));
            }
            Ok(range)
        })
        .collect()
}

/// A header's name, as a proxy names it: letters, digits and `-`; in small letters. Never one the studio reads for
/// itself.
fn header_name(given: &str, what: &str, authorization: bool) -> Result<String, String> {
    let name = given.trim().to_ascii_lowercase();
    let fine = (1..=64).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !name.starts_with('-');
    if !fine {
        return Err(format!(
            "{what}: {given:?} - a header's name, as Remote-User (letters, digits and '-')"
        ));
    }
    if THE_STUDIOS.contains(&name.as_str())
        || name.starts_with("x-openduct-")
        || (name == "authorization" && !authorization)
    {
        return Err(format!(
            "{what}: {given:?} is a header the studio reads for itself"
        ));
    }
    Ok(name)
}

fn claim_name(given: Option<&String>, default: &str, what: &str) -> Result<String, String> {
    let name = given.map_or(default, |c| c.trim()).to_owned();
    if name.is_empty() || name.len() > 200 || name.chars().any(char::is_control) {
        return Err(format!("{what}: the name of a claim"));
    }
    Ok(name)
}

/// A host's name as the settings give it (`example.cloudflareaccess.com`, or its `https://` address): its name alone.
fn host(given: &str, what: &str) -> Result<String, String> {
    let given = given.trim();
    let name = given
        .strip_prefix("https://")
        .unwrap_or(given)
        .trim_end_matches('/')
        .to_ascii_lowercase();
    let fine = !name.is_empty()
        && name.len() <= 253
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'));
    if fine {
        Ok(name)
    } else {
        Err(format!("{what}: {given:?} - a host's name, as flows.example.com"))
    }
}

fn signed_form(raw: &Raw, preset: Option<Preset>) -> Result<Signed, String> {
    let team = raw
        .team_domain
        .as_deref()
        .map(|t| {
            let t = host(t, "team_domain")?;
            // `example`, or `example.cloudflareaccess.com`.
            Ok::<_, String>(if t.contains('.') {
                t
            } else {
                format!("{t}.cloudflareaccess.com")
            })
        })
        .transpose()?;
    let domain = raw.domain.as_deref().map(|d| host(d, "domain")).transpose()?;
    let (header, issuer, keys_url, groups) = match preset {
        Some(Preset::CloudflareAccess) => {
            let team = team.ok_or(
                "team_domain: the Cloudflare One team's domain, as example.cloudflareaccess.com (Zero Trust → \
                 Settings → Custom Pages)",
            )?;
            (
                "cf-access-jwt-assertion",
                Some(format!("https://{team}")),
                Some(format!("https://{team}/cdn-cgi/access/certs")),
                "custom.groups",
            )
        }
        Some(Preset::GoogleIap) => (
            "x-goog-iap-jwt-assertion",
            Some("https://cloud.google.com/iap".to_owned()),
            Some("https://www.gstatic.com/iap/verify/public_key-jwk".to_owned()),
            "groups",
        ),
        Some(Preset::Pomerium) => {
            let at = domain.as_deref().ok_or(
                "domain: the address Pomerium serves the studio at, as flows.example.com (its route's from:)",
            )?;
            (
                "x-pomerium-jwt-assertion",
                Some(at.to_owned()),
                Some(format!("https://{at}/.well-known/pomerium/jwks.json")),
                "groups",
            )
        }
        _ => ("", None, None, "groups"),
    };
    let header = match (&raw.header, header) {
        (Some(given), _) => header_name(given, "header", true)?,
        (None, "") => {
            return Err(
                "header: the header the proxy passes its signed token in, as X-Auth-Assertion".to_owned(),
            );
        }
        (None, preset) => preset.to_owned(),
    };
    let issuer = raw
        .issuer
        .as_deref()
        .map(|i| i.trim().to_owned())
        .or(issuer)
        .filter(|i| !i.is_empty() && i.len() <= 512 && !i.chars().any(char::is_control))
        .ok_or("issuer: the token's issuer (iss), exactly as the proxy writes it")?;
    let mut audiences = texts(raw.audience.as_ref());
    if audiences.is_empty()
        && let (Some(Preset::Pomerium), Some(d)) = (preset, &domain)
    {
        audiences.push(d.clone());
    }
    if audiences.is_empty() || audiences.len() > 20 || audiences.iter().any(|a| a.len() > 512) {
        return Err(match preset {
            Some(Preset::CloudflareAccess) => {
                "audience: the application's Application Audience (AUD) tag (Access → Applications → the \
                 application → Overview)"
            }
            Some(Preset::GoogleIap) => {
                "audience: the backend's, as /projects/<project number>/global/backendServices/<service id> (or \
                 /apps/<project id> for App Engine)"
            }
            _ => "audience: the audience (aud) the proxy's tokens are for, or a list of them",
        }
        .to_owned());
    }
    let keys_url = raw
        .keys_url
        .as_deref()
        .map(|k| k.trim().to_owned())
        .or(keys_url)
        .ok_or("keys_url: the address of the proxy's published keys (a JSON Web Key Set)")?;
    checked(&keys_url, "keys_url")?;
    let ca = raw
        .ca_file
        .as_deref()
        .map(|f| text_file(f, "ca_file"))
        .transpose()?;
    Ok(Signed::new(
        header,
        issuer,
        audiences,
        keys_url,
        [
            claim_name(raw.subject_claim.as_ref(), "sub", "subject_claim")?,
            claim_name(raw.email_claim.as_ref(), "email", "email_claim")?,
            claim_name(raw.name_claim.as_ref(), "name", "name_claim")?,
            claim_name(raw.groups_claim.as_ref(), groups, "groups_claim")?,
        ],
        Web::new(ca.as_deref())?,
    ))
}

fn plain_form(raw: &Raw, preset: Option<Preset>) -> Result<Headers, String> {
    let (user, email, name, groups) = match preset {
        Some(Preset::RemoteUser) => (
            "remote-user",
            Some("remote-email"),
            Some("remote-name"),
            Some("remote-groups"),
        ),
        Some(Preset::Oauth2Proxy) => (
            "x-auth-request-user",
            Some("x-auth-request-email"),
            None,
            Some("x-auth-request-groups"),
        ),
        Some(Preset::XForwardedUser) => (
            "x-forwarded-user",
            Some("x-forwarded-email"),
            None,
            Some("x-forwarded-groups"),
        ),
        Some(Preset::Tailscale) => (
            "tailscale-user-login",
            Some("tailscale-user-login"),
            Some("tailscale-user-name"),
            None,
        ),
        _ => ("", None, None, None),
    };
    let named =
        |given: &Option<String>, preset: Option<&str>, what: &str| -> Result<Option<String>, String> {
            match (given, preset) {
                (Some(g), _) => header_name(g, what, false).map(Some),
                (None, p) => Ok(p.map(str::to_owned)),
            }
        };
    let user = named(&raw.user_header, Some(user).filter(|u| !u.is_empty()), "user_header")?.ok_or(
        "user_header: the header the proxy names the person in, as Remote-User (who they are: it never changes)",
    )?;
    let separator = match raw.groups_separator.as_deref() {
        None => ',',
        Some(s) => {
            let mut chars = s.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) if !c.is_alphanumeric() && !c.is_control() && c != '-' => c,
                _ => {
                    return Err(
                        "groups_separator: the one character between groups, as , or | or ;".to_owned(),
                    );
                }
            }
        }
    };
    Ok(Headers {
        user,
        email: named(&raw.email_header, email, "email_header")?,
        name: named(&raw.name_header, name, "name_header")?,
        groups: named(&raw.groups_header, groups, "groups_header")?,
        separator,
    })
}

/// Where a person is sent to sign out at the proxy: an address of the studio's own site (`/oauth2/sign_out`), or
/// the proxy's own (`https://auth.example.com/logout`).
fn sign_out_url(given: &str) -> Result<String, String> {
    let given = given.trim();
    let wrong = || {
        format!(
            "sign_out_url: {given:?} - the proxy's sign-out address, as /oauth2/sign_out or https://auth.example.com/logout"
        )
    };
    if given.starts_with('/') {
        let fine = !given.starts_with("//")
            && given.len() <= 512
            && !given
                .chars()
                .any(|c| c.is_whitespace() || c.is_control() || c == '\\');
        return if fine { Ok(given.to_owned()) } else { Err(wrong()) };
    }
    checked(given, "sign_out_url").map_err(|_| wrong())?;
    Ok(given.to_owned())
}
