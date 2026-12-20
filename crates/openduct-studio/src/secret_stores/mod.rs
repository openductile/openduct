// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Outside stores of secrets: a credential's field may say where its value is kept instead of holding it -
//! `secret://<store>/<path>#<key>` - and a run reads it from there. `<store>` is the name of another credential of
//! the workspace, of one of six kinds: AWS Secrets Manager, HashiCorp Vault (KV version 2), Azure Key Vault, Google
//! Secret Manager, 1Password Connect and Infisical, each reached over its own HTTP API.
//!
//! - **Read when used**, by the run that uses the credential, as that run may use the store (credential sharing's
//!   rules hold for the store too); kept in memory for [`HELD`], then read again; never kept anywhere else, nor in a
//!   run's record - a test run sees `•••`, as for any secret.
//! - **Bounded**: a reference's parts are checked before anything is sent (no `..`, no query, no control
//!   characters), each request has a time limit, each answer a size limit, the cache a number of entries.
//! - **The store's own addresses** (Vault's, 1Password Connect's, a self-hosted Infisical's) are held to the rules of
//!   workflows' HTTP steps: HTTPS, and this machine's network only where the installation allows it.
//! - **What goes wrong** is said with the store's name, the path and the answer's status - never a value.

mod cloud;
mod hosted;

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use openduct_flow::Credential;
use serde_json::Value;

/// What a field holding a reference starts with.
pub(crate) const PREFIX: &str = "secret://";
/// The kinds of credential that are stores.
pub(crate) const KINDS: &[&str] = &[
    "aws_secrets_manager",
    "hashicorp_vault",
    "azure_key_vault",
    "google_secret_manager",
    "onepassword_connect",
    "infisical",
];
/// How long a value read is kept in memory.
pub(crate) const HELD: Duration = Duration::from_secs(60);
/// The most values kept at once.
const MOST_HELD: usize = 1024;
/// The longest value a store's secret may have.
pub(crate) const MOST_SECRET: usize = 64 * 1024;
/// The largest answer read from a store.
pub(crate) const MOST_ANSWER: usize = 256 * 1024;
/// The most references one credential has.
const MOST_REFERENCES: usize = 16;

/// Where a value is kept: `secret://<store>/<path>#<key>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Reference {
    pub store: String,
    pub path: String,
    pub key: Option<String>,
}

/// The reference `value` is, if it is one (`None`), or why it is not a good one.
pub(crate) fn reference(value: &str) -> Option<Result<Reference, String>> {
    let rest = value.strip_prefix(PREFIX)?;
    Some(parse(rest))
}

fn parse(rest: &str) -> Result<Reference, String> {
    let shape = "write secret://<store>/<path>#<key>, the store a credential of this workspace";
    let (place, key) = match rest.split_once('#') {
        Some((p, k)) => (p, Some(k)),
        None => (rest, None),
    };
    let (store, path) = place.split_once('/').ok_or_else(|| shape.to_owned())?;
    if store.is_empty()
        || store.len() > 64
        || !store
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(format!(
            "{shape}: the store's name is letters, digits, '_' and '-'"
        ));
    }
    if path.is_empty() || path.len() > 512 {
        return Err(format!("{shape}: a path of 1 to 512 characters"));
    }
    if path
        .chars()
        .any(|c| c.is_control() || matches!(c, '?' | '%' | '\\' | '"' | '#'))
    {
        return Err(
            "the path has a character a store's path may not: ? % \\ \" # or a control character".to_owned(),
        );
    }
    let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    if parts.iter().any(|p| p.is_empty() || *p == "." || *p == "..") {
        return Err("the path has an empty part, or a '.' or '..' one".to_owned());
    }
    let key = match key {
        None => None,
        Some(k)
            if !k.is_empty()
                && k.len() <= 128
                && k.chars().all(|c| c.is_ascii_alphanumeric() || " _.-".contains(c)) =>
        {
            Some(k.to_owned())
        }
        Some(_) => {
            return Err("the key after '#' is 1 to 128 letters, digits, spaces, '_', '.' and '-'".to_owned());
        }
    };
    Ok(Reference {
        store: store.to_owned(),
        path: path.to_owned(),
        key,
    })
}

/// Whether any of `credential`'s fields is a reference.
pub(crate) fn refers(credential: &Credential) -> bool {
    credential.fields.values().any(|v| v.starts_with(PREFIX))
}

/// The base addresses of the cloud stores: their own, or a test's stand-ins.
#[derive(Debug, Clone)]
pub(crate) struct Bases {
    /// AWS Secrets Manager's, `{region}` filled in.
    pub aws: String,
    pub azure_login: String,
    /// Azure Key Vault's, `{vault}` filled in.
    pub azure_vault: String,
    pub google_token: String,
    pub google_api: String,
}

impl Default for Bases {
    fn default() -> Self {
        Self {
            aws: "https://secretsmanager.{region}.amazonaws.com".to_owned(),
            azure_login: "https://login.microsoftonline.com".to_owned(),
            azure_vault: "https://{vault}.vault.azure.net".to_owned(),
            google_token: "https://oauth2.googleapis.com/token".to_owned(),
            google_api: "https://secretmanager.googleapis.com".to_owned(),
        }
    }
}

/// The values read from stores, kept for a moment; and where the cloud stores are.
#[derive(Debug, Default)]
pub(crate) struct Stores {
    held: Mutex<HashMap<String, (Instant, String)>>,
    pub(crate) bases: Bases,
}

impl Stores {
    /// `credential` with each reference in its fields replaced by the value it names, read through `store_of` (the
    /// stores the asking run may use) - or why it cannot be. `scope` keeps one workspace's values from another's.
    pub(crate) fn resolve(
        &self,
        credential: &Credential,
        store_of: impl Fn(&str) -> Option<Credential>,
        scope: &str,
        allow_private: bool,
    ) -> Result<Credential, String> {
        let mut out = credential.clone();
        // Counted before anything is sent.
        if out.fields.values().filter(|v| v.starts_with(PREFIX)).count() > MOST_REFERENCES {
            return Err(format!("at most {MOST_REFERENCES} fields read from stores"));
        }
        for (field, value) in &mut out.fields {
            let Some(reference) = reference(value) else {
                continue;
            };
            let r = reference.map_err(|e| format!("{field}: {e}"))?;
            let store = store_of(&r.store)
                .ok_or_else(|| format!("{field}: no store called {:?} that this run may use", r.store))?;
            if !KINDS.contains(&store.kind.as_str()) {
                return Err(format!(
                    "{field}: {:?} is a {} credential, not a store of secrets",
                    r.store, store.kind
                ));
            }
            if refers(&store) {
                return Err(format!(
                    "{field}: the store {:?} is itself read from a store",
                    r.store
                ));
            }
            let held = format!(
                "{scope}\n{}\n{}\n{}\n{}",
                r.store,
                fingerprint(&store.fields),
                r.path,
                r.key.as_deref().unwrap_or_default()
            );
            *value = match self.held(&held) {
                Some(v) => v,
                None => {
                    let read = blocking(read(
                        store.kind.clone(),
                        store.fields.clone(),
                        r.clone(),
                        allow_private,
                        self.bases.clone(),
                    ))
                    .map_err(|e| format!("{field}: from {:?}, {}: {e}", r.store, r.path))?;
                    self.keep(held, &read);
                    read
                }
            };
        }
        Ok(out)
    }

    fn held(&self, key: &str) -> Option<String> {
        let held = self.held.lock().ok()?;
        let (at, value) = held.get(key)?;
        (at.elapsed() < HELD).then(|| value.clone())
    }

    fn keep(&self, key: String, value: &str) {
        let Ok(mut held) = self.held.lock() else {
            return;
        };
        held.retain(|_, (at, _)| at.elapsed() < HELD);
        if held.len() >= MOST_HELD
            && let Some(oldest) = held.iter().min_by_key(|(_, (at, _))| *at).map(|(k, _)| k.clone())
        {
            held.remove(&oldest);
        }
        held.insert(key, (Instant::now(), value.to_owned()));
    }
}

/// A store's fields as a hash: a store changed is read again at once, and no secret is kept in the cache's keys.
fn fingerprint(fields: &BTreeMap<String, String>) -> String {
    let text = serde_json::to_string(fields).unwrap_or_default();
    openduct_connect::sigv4::sha256_hex(text.as_bytes())
}

/// `work` run to its end from code that cannot wait (a credential is read without `await`): on a thread of its own,
/// with a runtime of its own, the caller's runtime told it blocks.
fn blocking<F>(work: F) -> Result<String, String>
where
    F: Future<Output = Result<String, String>> + Send,
{
    let run = move || {
        std::thread::scope(|s| {
            s.spawn(move || {
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| format!("cannot read the store: {e}"))?
                    .block_on(work)
            })
            .join()
            .unwrap_or_else(|_| Err("reading the store failed".to_owned()))
        })
    };
    match tokio::runtime::Handle::try_current() {
        Ok(h) if matches!(h.runtime_flavor(), tokio::runtime::RuntimeFlavor::MultiThread) => {
            tokio::task::block_in_place(run)
        }
        _ => run(),
    }
}

/// The value `r` names, read from a store of `kind` with its `fields`.
pub(crate) async fn read(
    kind: String,
    fields: BTreeMap<String, String>,
    r: Reference,
    allow_private: bool,
    bases: Bases,
) -> Result<String, String> {
    let client = crate::outbound::guarded(allow_private)?;
    let key = r.key.as_deref();
    let value = match kind.as_str() {
        "aws_secrets_manager" => pick(
            cloud::aws(&client, &fields, &r.path, allow_private, &bases).await?,
            key,
        )?,
        "azure_key_vault" => pick(cloud::azure(&client, &fields, &r.path, &bases).await?, key)?,
        "google_secret_manager" => pick(cloud::google(&client, &fields, &r.path, &bases).await?, key)?,
        "hashicorp_vault" => hosted::vault(&client, &fields, &r.path, key, allow_private).await?,
        "onepassword_connect" => hosted::onepassword(&client, &fields, &r.path, key, allow_private).await?,
        "infisical" => pick(
            hosted::infisical(&client, &fields, &r.path, allow_private).await?,
            key,
        )?,
        other => return Err(format!("{other} is not a store of secrets")),
    };
    if value.len() > MOST_SECRET {
        return Err(format!("a secret of more than {MOST_SECRET} bytes"));
    }
    Ok(value)
}

/// `text`, or - with `key` - the value under `key` of the JSON object `text` is.
fn pick(text: String, key: Option<&str>) -> Result<String, String> {
    let Some(key) = key else {
        return Ok(text);
    };
    let object: serde_json::Map<String, Value> =
        serde_json::from_str(&text).map_err(|_| format!("#{key}: the secret is not a JSON object"))?;
    one(&object, key)
}

/// The value under `key` of `object`, as text.
pub(crate) fn one(object: &serde_json::Map<String, Value>, key: &str) -> Result<String, String> {
    match object.get(key) {
        Some(Value::String(s)) => Ok(s.clone()),
        Some(v @ (Value::Number(_) | Value::Bool(_))) => Ok(v.to_string()),
        Some(_) => Err(format!("#{key}: not text, a number or true/false")),
        None => {
            let names: Vec<&str> = object.keys().map(String::as_str).take(20).collect();
            Err(format!("#{key}: not in the secret; it has {}", names.join(", ")))
        }
    }
}

/// A store's field, required.
pub(crate) fn field<'a>(fields: &'a BTreeMap<String, String>, name: &str) -> Result<&'a str, String> {
    fields
        .get(name)
        .map(|v| v.trim())
        .filter(|v| !v.is_empty())
        .ok_or_else(|| format!("the store has no {name}"))
}

/// Whether `text` is 1 to `most` characters, each a letter, a digit or one of `also`.
pub(crate) fn plain(text: &str, most: usize, also: &str) -> bool {
    !text.is_empty()
        && text.len() <= most
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || also.contains(c))
}

/// A store's address a workspace set, checked: HTTPS - or, where the installation allows this machine's network,
/// HTTP - with no query or fragment; without its last `/`.
pub(crate) fn address(text: &str, allow_private: bool) -> Result<String, String> {
    let url = reqwest::Url::parse(text.trim()).map_err(|_| "address: not an address".to_owned())?;
    let fine = match url.scheme() {
        "https" => true,
        "http" => allow_private,
        _ => false,
    };
    if !fine
        || url.host_str().is_none()
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
    {
        return Err("address: https://, with no query, and no name or password in it".to_owned());
    }
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

/// What a store answered that was not the secret, said without its body (which is the store's, and may say more
/// than it should).
pub(crate) fn refused(store: &str, status: u16, body: &[u8]) -> String {
    // A code the store names its refusals by, when it is a short word (AWS's `__type`, Azure's `error.code`).
    let code = serde_json::from_slice::<Value>(body).ok().and_then(|v| {
        v.get("__type")
            .or_else(|| v.pointer("/error/code"))
            .and_then(Value::as_str)
            .map(|c| c.rsplit('#').next().unwrap_or(c).to_owned())
    });
    match code.filter(|c| plain(c, 64, ".-_")) {
        Some(c) => format!("{store} answered {status} ({c})"),
        None => format!("{store} answered {status}"),
    }
}

/// A JSON answer, read within the limits.
pub(crate) async fn answer(store: &str, request: reqwest::RequestBuilder) -> Result<Value, String> {
    let (status, body) = crate::outbound::read(request, MOST_ANSWER).await?;
    if !(200..300).contains(&status) {
        return Err(refused(store, status, &body));
    }
    serde_json::from_slice(&body).map_err(|_| format!("{store} did not answer JSON"))
}

#[cfg(test)]
pub(crate) mod tests;
