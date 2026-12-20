// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The sign-in file (`--sign-in-file`): the identity providers people sign in with, as YAML (or JSON), read once as
//! OpenDuct starts. A secret is never in it: each is a file of its own, named by a setting that ends in `_file`
//! (`client_secret_file`, `bind_password_file`, `key_file`), read once and held in memory only.
//!
//! ```yaml
//! providers:
//!   - id: okta                      # in the studio's addresses: /sso/okta/...
//!     name: Okta                    # on its button: "Sign in with Okta"
//!     oidc:
//!       issuer: https://example.okta.com
//!       client_id: 0oa1example
//!       client_secret_file: /run/secrets/okta
//!     roles:
//!       - { group: openduct-admins, admin: true }
//!       - { group: engineering, workspace: Engineering, role: editor }
//!       - { group: release-managers, workspace: Engineering, custom_role: Publisher }  # a role the workspace made
//! ```
//!
//! Each provider is one of `oidc`, `entra`, `saml`, `ldap` and `proxy` (a proxy in front of the studio that signs
//! people in and passes on who they are); what every kind shares is read here: who may come in (`accounts`,
//! `email_domains`, `roles`) and for how long (`session_hours`).

use std::path::Path;
use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;

use crate::model::Role;

/// The most providers a file names.
const MAX_PROVIDERS: usize = 20;
/// The most role rules a provider has.
const MAX_RULES: usize = 200;
/// How long a session made through a provider lasts unless it says, in hours.
const SESSION_HOURS: u64 = 12;

/// A secret read from its file: never shown, never logged.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Secret(String);

impl Secret {
    pub(crate) fn reveal(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(..)")
    }
}

/// The secret in `file`, for setting `setting`: its text, trimmed, not empty. What it holds is never said.
pub(crate) fn secret_file(file: &str, setting: &str) -> Result<Secret, String> {
    let text =
        std::fs::read_to_string(file).map_err(|e| format!("{setting} {file}: cannot read it ({e})"))?;
    let text = text.trim();
    if text.is_empty() {
        return Err(format!("{setting} {file}: the file is empty"));
    }
    Ok(Secret(text.to_owned()))
}

/// The text of a file that is not a secret (a certificate, the provider's metadata).
pub(crate) fn text_file(file: &str, setting: &str) -> Result<String, String> {
    let text =
        std::fs::read_to_string(file).map_err(|e| format!("{setting} {file}: cannot read it ({e})"))?;
    if text.trim().is_empty() {
        return Err(format!("{setting} {file}: the file is empty"));
    }
    Ok(text)
}

/// Who may sign in through a provider, and what they may do.
#[derive(Debug, Clone)]
pub(crate) struct Access {
    /// Whether an account is made at a person's first sign-in; if not, only someone already invited comes in.
    pub create: bool,
    /// The e-mail domains people must be of; none: any.
    pub email_domains: Vec<String>,
    /// The provider's groups and what each gives.
    pub roles: Vec<Rule>,
    /// How long a session made through it lasts.
    pub session: Duration,
}

/// What being in a group gives: the installation's admin, a role in a workspace, or both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Rule {
    /// The group's name, id or DN, in small letters; `*`: everyone the provider signs in.
    pub group: String,
    pub admin: bool,
    /// The workspace, by its id or its name, and the role in it.
    pub workspace: Option<(String, Grant)>,
}

/// The role a rule gives in a workspace: a built-in one, or one the workspace made (custom roles: roles.rs), by name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Grant {
    Role(Role),
    Custom(String),
}

/// A provider's own settings, by kind.
#[derive(Debug)]
pub(crate) enum Kind {
    Oidc(Box<super::oidc::Oidc>),
    Saml(Box<super::saml::Saml>),
    Ldap(Box<super::ldap::Ldap>),
    Proxy(Box<super::proxy::Proxy>),
}

/// One identity provider.
#[derive(Debug)]
pub(crate) struct Provider {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub access: Access,
}

impl Provider {
    /// `oidc`, `entra`, `saml`, `ldap` or `proxy`.
    pub(crate) fn kind_name(&self) -> &'static str {
        match &self.kind {
            Kind::Oidc(o) if o.entra.is_some() => "entra",
            Kind::Oidc(_) => "oidc",
            Kind::Saml(_) => "saml",
            Kind::Ldap(_) => "ldap",
            Kind::Proxy(_) => "proxy",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    providers: Vec<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProvider {
    id: String,
    name: String,
    #[serde(default)]
    oidc: Option<Value>,
    #[serde(default)]
    entra: Option<Value>,
    #[serde(default)]
    saml: Option<Value>,
    #[serde(default)]
    ldap: Option<Value>,
    #[serde(default)]
    proxy: Option<Value>,
    #[serde(default)]
    accounts: Option<String>,
    #[serde(default)]
    email_domains: Vec<String>,
    #[serde(default)]
    roles: Vec<RawRule>,
    #[serde(default)]
    session_hours: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRule {
    group: String,
    #[serde(default)]
    admin: bool,
    #[serde(default)]
    workspace: Option<String>,
    #[serde(default)]
    role: Option<Role>,
    #[serde(default)]
    custom_role: Option<String>,
}

/// Where the studio is reached, for the addresses a provider sends people back to.
#[derive(Debug, Clone)]
pub(crate) struct Base {
    /// `https://flows.example.com`, without a `/` at its end.
    pub url: String,
}

impl Base {
    /// The address of `path` (`/sso/okta/callback`) on the studio.
    pub(crate) fn at(&self, path: &str) -> String {
        format!("{}{path}", self.url)
    }
}

/// The providers of the sign-in file at `path`.
pub(crate) fn read(path: &Path, base: Option<&Base>) -> Result<Vec<Provider>, String> {
    let shown = path.display().to_string();
    let text =
        std::fs::read_to_string(path).map_err(|e| format!("--sign-in-file {shown}: cannot read it ({e})"))?;
    let json = openduct_flow::yaml_to_json(&text).map_err(|e| format!("--sign-in-file {shown}: {e}"))?;
    parse(&json, base).map_err(|e| format!("--sign-in-file {shown}: {e}"))
}

/// The providers `json` names.
pub(crate) fn parse(json: &Value, base: Option<&Base>) -> Result<Vec<Provider>, String> {
    let file: File = serde_json::from_value(json.clone())
        .map_err(|e| format!("{e} (the file holds `providers:`, a list)"))?;
    if file.providers.len() > MAX_PROVIDERS {
        return Err(format!("at most {MAX_PROVIDERS} providers"));
    }
    let mut out: Vec<Provider> = Vec::new();
    for (n, raw) in file.providers.iter().enumerate() {
        let shown = raw
            .get("id")
            .and_then(Value::as_str)
            .map_or_else(|| format!("provider {}", n + 1), |id| format!("provider {id}"));
        let provider = provider(raw, base).map_err(|e| format!("{shown}: {e}"))?;
        if out.iter().any(|p| p.id == provider.id) {
            return Err(format!("{shown}: two providers have that id"));
        }
        if matches!(provider.kind, Kind::Proxy(_)) && out.iter().any(|p| matches!(p.kind, Kind::Proxy(_))) {
            return Err(format!(
                "{shown}: one proxy provider at most - a request comes through one proxy, and its identity is never \
                 mixed with another's"
            ));
        }
        out.push(provider);
    }
    Ok(out)
}

/// Whether `id` may name a provider: small letters, digits and `-`, as it is part of addresses.
fn id_ok(id: &str) -> bool {
    (1..=40).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !id.starts_with('-')
}

/// What a provider that needs the studio's address says without `--studio-url`.
const NO_BASE: &str = "signing in through an identity provider needs the address people reach the studio by: start \
    OpenDuct with --studio-url https://<that name>";

fn provider(raw: &Value, base: Option<&Base>) -> Result<Provider, String> {
    let raw: RawProvider = serde_json::from_value(raw.clone()).map_err(|e| e.to_string())?;
    if !id_ok(&raw.id) {
        return Err(
            "id: small letters, digits and '-', at most 40 (it is part of the studio's addresses)".to_owned(),
        );
    }
    let name = raw.name.trim().to_owned();
    if name.is_empty() || name.chars().count() > 60 || name.chars().any(char::is_control) {
        return Err("name: what its button says after \"Sign in with\", at most 60 characters".to_owned());
    }
    let given = [&raw.oidc, &raw.entra, &raw.saml, &raw.ldap, &raw.proxy]
        .iter()
        .filter(|k| k.is_some())
        .count();
    if given != 1 {
        return Err(
            "one of oidc, entra, saml, ldap or proxy: what kind of provider it is, and its settings"
                .to_owned(),
        );
    }
    // A proxy sends no one back to the studio: it alone does without the studio's address.
    if base.is_none() && raw.proxy.is_none() {
        return Err(NO_BASE.to_owned());
    }
    let none = Base { url: String::new() };
    let base = base.unwrap_or(&none);
    let kind = if let Some(v) = &raw.oidc {
        Kind::Oidc(Box::new(
            super::oidc::Oidc::read(v, &raw.id, base, false).map_err(|e| format!("oidc: {e}"))?,
        ))
    } else if let Some(v) = &raw.entra {
        Kind::Oidc(Box::new(
            super::oidc::Oidc::read(v, &raw.id, base, true).map_err(|e| format!("entra: {e}"))?,
        ))
    } else if let Some(v) = &raw.saml {
        Kind::Saml(Box::new(
            super::saml::Saml::read(v, &raw.id, base).map_err(|e| format!("saml: {e}"))?,
        ))
    } else if let Some(v) = &raw.ldap {
        Kind::Ldap(Box::new(
            super::ldap::Ldap::read(v).map_err(|e| format!("ldap: {e}"))?,
        ))
    } else if let Some(v) = &raw.proxy {
        Kind::Proxy(Box::new(
            super::proxy::Proxy::read(v).map_err(|e| format!("proxy: {e}"))?,
        ))
    } else {
        return Err("one of oidc, entra, saml, ldap or proxy".to_owned());
    };
    let access = access(&raw)?;
    Ok(Provider {
        id: raw.id,
        name,
        kind,
        access,
    })
}

fn access(raw: &RawProvider) -> Result<Access, String> {
    let create = match raw.accounts.as_deref().map(str::trim) {
        None | Some("create") => true,
        Some("invited") => false,
        Some(other) => {
            return Err(format!(
                "accounts: create (an account is made at a person's first sign-in) or invited (only people \
                 already added in Members) - not {other:?}"
            ));
        }
    };
    if raw.roles.len() > MAX_RULES {
        return Err(format!("roles: at most {MAX_RULES}"));
    }
    let mut roles = Vec::new();
    for (n, rule) in raw.roles.iter().enumerate() {
        let group = rule.group.trim().to_lowercase();
        if group.is_empty() || group.len() > 1024 {
            return Err(format!(
                "roles {}: group: a group's name or id, or \"*\" for everyone",
                n + 1
            ));
        }
        let grant = match (rule.role, rule.custom_role.as_deref().map(str::trim)) {
            (Some(role), None) => Some(Grant::Role(role)),
            (None, Some(c)) if !c.is_empty() && c.chars().count() <= 60 => Some(Grant::Custom(c.to_owned())),
            (None, None) => None,
            _ => {
                return Err(format!(
                    "roles {}: role (admin, editor or viewer) or custom_role (the name of a role the workspace \
                     made, up to 60 characters) - one of them",
                    n + 1
                ));
            }
        };
        let workspace = match (&rule.workspace, grant) {
            (Some(w), Some(grant)) if !w.trim().is_empty() => Some((w.trim().to_owned(), grant)),
            (None, None) => None,
            _ => {
                return Err(format!(
                    "roles {}: a workspace and a role (admin, editor or viewer, or a custom_role) go together",
                    n + 1
                ));
            }
        };
        if !rule.admin && workspace.is_none() {
            return Err(format!(
                "roles {}: what the group gives - admin: true, or a workspace and a role",
                n + 1
            ));
        }
        roles.push(Rule {
            group,
            admin: rule.admin,
            workspace,
        });
    }
    if create && roles.is_empty() {
        return Err(
            "roles: an account made at a first sign-in needs a rule that says who may come in and what they get \
             (group: \"*\" for everyone the provider signs in); or accounts: invited"
                .to_owned(),
        );
    }
    let mut email_domains = Vec::new();
    for d in &raw.email_domains {
        let d = d.trim().trim_start_matches('@').to_ascii_lowercase();
        let fine = !d.is_empty()
            && d.contains('.')
            && d.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'));
        if !fine {
            return Err(format!("email_domains: {d:?} is not a domain, as example.com"));
        }
        email_domains.push(d);
    }
    let hours = raw.session_hours.unwrap_or(SESSION_HOURS);
    if !(1..=168).contains(&hours) {
        return Err("session_hours: 1 to 168 (a week)".to_owned());
    }
    Ok(Access {
        create,
        email_domains,
        roles,
        session: Duration::from_secs(hours * 3600),
    })
}

/// Reads `value` as the settings struct `T`, saying what is wrong in plain words.
pub(crate) fn typed<T: serde::de::DeserializeOwned>(value: &Value) -> Result<T, String> {
    serde_json::from_value(value.clone()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use serde_json::json;

    use super::*;

    fn base() -> Base {
        Base {
            url: "https://flows.example.com".to_owned(),
        }
    }

    fn ldap(extra: Value) -> Value {
        let mut p = json!({
            "id": "corp", "name": "Company directory",
            "ldap": { "url": "ldaps://dc1.example.com", "user_base": "dc=example,dc=com" },
            "roles": [{ "group": "*", "workspace": "Everyone", "role": "viewer" }],
        });
        if let (Some(p), Some(extra)) = (p.as_object_mut(), extra.as_object()) {
            for (k, v) in extra {
                p.insert(k.clone(), v.clone());
            }
        }
        json!({ "providers": [p] })
    }

    #[test]
    fn a_provider_is_read_with_who_may_come_in() {
        let read = parse(
            &ldap(json!({ "session_hours": 8, "email_domains": ["@Example.com"] })),
            Some(&base()),
        )
        .unwrap();
        assert_eq!(read.len(), 1);
        let p = &read[0];
        assert_eq!(
            (p.id.as_str(), p.name.as_str(), p.kind_name()),
            ("corp", "Company directory", "ldap")
        );
        assert!(p.access.create);
        assert_eq!(p.access.session, Duration::from_secs(8 * 3600));
        assert_eq!(p.access.email_domains, ["example.com"]);
        assert_eq!(
            p.access.roles,
            [Rule {
                group: "*".to_owned(),
                admin: false,
                workspace: Some(("Everyone".to_owned(), Grant::Role(Role::Viewer)))
            }]
        );
        assert!(parse(&json!({ "providers": [] }), None).unwrap().is_empty());
    }

    #[test]
    fn a_rule_may_give_a_role_the_workspace_made() {
        let read = parse(
            &ldap(json!({ "roles": [{ "group": "ops", "workspace": "Engineering", "custom_role": " Operator " }] })),
            Some(&base()),
        )
        .unwrap();
        assert_eq!(
            read[0].access.roles[0].workspace,
            Some(("Engineering".to_owned(), Grant::Custom("Operator".to_owned())))
        );
    }

    #[test]
    fn a_wrong_provider_says_what_to_fix() {
        for (extra, says) in [
            (json!({ "id": "Corp" }), "small letters"),
            (json!({ "name": "" }), "Sign in with"),
            (json!({ "accounts": "everyone" }), "create"),
            (json!({ "roles": [] }), "needs a rule"),
            (json!({ "roles": [{ "group": "x" }] }), "what the group gives"),
            (
                json!({ "roles": [{ "group": "x", "workspace": "W" }] }),
                "go together",
            ),
            (
                json!({ "roles": [{ "group": "x", "workspace": "W", "role": "viewer", "custom_role": "Ops" }] }),
                "one of them",
            ),
            (json!({ "session_hours": 1000 }), "1 to 168"),
            (json!({ "email_domains": ["not a domain"] }), "not a domain"),
            (json!({ "colour": "blue" }), "unknown field"),
            (
                json!({ "oidc": { "issuer": "https://x.example.com" } }),
                "one of oidc",
            ),
        ] {
            let why = parse(&ldap(extra.clone()), Some(&base())).unwrap_err();
            assert!(why.contains(says), "{extra}: {why}");
            assert!(why.starts_with("provider "), "{why}");
        }
        // Invited people only: no rule needed.
        assert!(
            parse(
                &ldap(json!({ "accounts": "invited", "roles": [] })),
                Some(&base())
            )
            .is_ok()
        );
        // Two providers, one id.
        let one = ldap(json!({}))["providers"][0].clone();
        let why = parse(&json!({ "providers": [one.clone(), one] }), Some(&base())).unwrap_err();
        assert!(why.contains("two providers"), "{why}");
        // No address to send people back to.
        let why = parse(&ldap(json!({})), None).unwrap_err();
        assert!(why.contains("--studio-url"), "{why}");
    }

    #[test]
    fn a_secret_file_is_read_and_never_shown() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("secret");
        std::fs::write(&file, "  s3cret-value\n").unwrap();
        let secret = secret_file(file.to_str().unwrap(), "client_secret_file").unwrap();
        assert_eq!(secret.reveal(), "s3cret-value");
        assert_eq!(format!("{secret:?}"), "Secret(..)");
        std::fs::write(&file, "\n").unwrap();
        assert!(
            secret_file(file.to_str().unwrap(), "x")
                .unwrap_err()
                .contains("empty")
        );
        let missing = secret_file("/nonexistent/openduct-secret", "bind_password_file").unwrap_err();
        assert!(
            missing.starts_with("bind_password_file /nonexistent/openduct-secret: cannot read it"),
            "{missing}"
        );
    }
}
