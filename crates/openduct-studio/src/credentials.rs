// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Credentials: the keys and tokens a workspace's workflows use, kept as records of the data model sealed with
//! AES-256-GCM under a key of the studio's own (made the first time, kept in the data directory). A sealed value is
//! bound to its workspace, its environment and its name, so it opens nowhere else. The API shows a credential's
//! name, kind and the names of its fields - never a value; a field can be replaced, never read back. Runs read them
//! through [`Vault`], which keeps them opened in memory, and only their own workspace's.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, RwLock};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use hyper::{Method, StatusCode};
use openduct_flow::Credential;
use openduct_flow::apps::{credential_kind, credential_kinds};
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::{Value, json};

use crate::State;
use crate::api::{access, signed_in};
use crate::http::{Answer, Call, json, problem};
use crate::model::{CredentialRecord, Model, PRODUCTION, Role, credential_key, now};

/// The longest value a field may have.
const MAX_FIELD: usize = 16 * 1024;

/// The credentials, opened, for runs; and the key they are sealed with.
pub(crate) struct Vault {
    key: LessSafeKey,
    held: RwLock<Held>,
}

/// What the vault holds opened.
#[derive(Default)]
struct Held {
    /// By `workspace/environment/name`.
    opened: BTreeMap<String, Opened>,
    /// credential sharing: by `workspace/environment/name`, the key of the credential another workspace shares
    /// with it under that name.
    shared_in: BTreeMap<String, String>,
    /// The send guard: those marked as production accounts, by the same keys as `opened`.
    production: std::collections::BTreeSet<String>,
}

/// A credential opened, with who may use it.
struct Opened {
    credential: Credential,
    /// credential sharing: a personal credential's owner and the people it is shared with.
    owner: Option<String>,
    people: Vec<String>,
}

/// credential sharing: whether a run acting as `by` may use a credential that is `whose` (its owner's; none: the
/// workspace's own) and shared with `people` - any run for the workspace's own, only its owner's and theirs for a
/// personal one.
pub(crate) fn allowed(whose: Option<&str>, people: &[String], by: Option<&str>) -> bool {
    match whose {
        None => true,
        Some(o) => by.is_some_and(|b| b == o || people.iter().any(|p| p == b)),
    }
}

impl std::fmt::Debug for Vault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Vault").finish_non_exhaustive()
    }
}

impl Vault {
    /// The vault with its key from `dir` (made the first time), or one for this run alone.
    pub(crate) fn load(dir: Option<&Path>) -> Result<Self, String> {
        Self::from_key(&crate::auth::key(dir, "credentials.key")?)
    }

    /// Credentials sealed with `bytes`: a cluster's shared key.
    pub(crate) fn from_key(bytes: &[u8]) -> Result<Self, String> {
        let key = UnboundKey::new(&AES_256_GCM, bytes).map_err(|_| "not a key for AES-256-GCM")?;
        Ok(Self {
            key: LessSafeKey::new(key),
            held: RwLock::new(Held::default()),
        })
    }

    /// `fields` sealed, bound to `bound` (the credential's workspace, environment and name).
    pub(crate) fn seal(&self, bound: &str, fields: &BTreeMap<String, String>) -> Result<String, String> {
        self.seal_bytes(bound, serde_json::to_vec(fields).map_err(|e| e.to_string())?)
    }

    fn seal_bytes(&self, bound: &str, mut data: Vec<u8>) -> Result<String, String> {
        let mut nonce = [0u8; 12];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| "the system gave no random bytes")?;
        self.key
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(bound.as_bytes()),
                &mut data,
            )
            .map_err(|_| "cannot seal the credential")?;
        let mut sealed = nonce.to_vec();
        sealed.extend_from_slice(&data);
        Ok(format!("v1:{}", B64.encode(sealed)))
    }

    pub(crate) fn open(&self, bound: &str, sealed: &str) -> Option<BTreeMap<String, String>> {
        serde_json::from_slice(&self.open_bytes(bound, sealed)?).ok()
    }

    fn open_bytes(&self, bound: &str, sealed: &str) -> Option<Vec<u8>> {
        let bytes = B64.decode(sealed.strip_prefix("v1:")?).ok()?;
        let (nonce, data) = bytes.split_at_checked(12)?;
        let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
        let mut data = data.to_vec();
        let plain = self
            .key
            .open_in_place(nonce, Aad::from(bound.as_bytes()), &mut data)
            .ok()?;
        Some(plain.to_vec())
    }

    /// Opens every credential kept, for runs; one that cannot be opened (sealed under another key) is left out.
    pub(crate) async fn refresh(&self, model: &Model) {
        let mut opened = BTreeMap::new();
        let mut production = std::collections::BTreeSet::new();
        let mut shared_in = BTreeMap::new();
        for (key, record) in model.credentials.all().await {
            if record.deleted.is_some() {
                continue;
            }
            if record.production {
                production.insert(key.clone());
            }
            match self.open(&key, &record.sealed) {
                Some(fields) => {
                    // credential sharing: found under its name in each workspace it is shared with.
                    for w in &record.workspaces {
                        shared_in.insert(credential_key(w, &record.environment, &record.name), key.clone());
                    }
                    opened.insert(
                        key,
                        Opened {
                            credential: Credential {
                                kind: record.kind,
                                fields,
                            },
                            owner: record.owner,
                            people: record.people,
                        },
                    );
                }
                None => tracing::warn!(
                    credential = key,
                    "a credential cannot be opened with this studio's key"
                ),
            }
        }
        // Dropping one shared in where the workspace has its own of the name: its own is what it means.
        shared_in.retain(|k, _| !opened.contains_key(k));
        if let Ok(mut held) = self.held.write() {
            *held = Held {
                opened,
                shared_in,
                production,
            };
        }
    }

    /// Whether the credential a workspace finds under `name` - its own, else one shared with it - is marked as a
    /// production account: the mark is the credential's, so it follows it into every workspace it is shared with.
    pub(crate) fn production(&self, workspace: &str, environment: &str, name: &str) -> bool {
        let own = credential_key(workspace, environment, name);
        self.held.read().is_ok_and(|h| {
            if h.opened.contains_key(&own) {
                h.production.contains(&own)
            } else {
                h.shared_in
                    .get(&own)
                    .is_some_and(|from| h.production.contains(from))
            }
        })
    }

    /// The credential kept under `workspace/environment/name`, whoever asks: for the install's own registrations
    /// and for a change made through the API, which checks who may make it.
    pub(crate) fn get(&self, workspace: &str, environment: &str, name: &str) -> Option<Credential> {
        self.held
            .read()
            .ok()?
            .opened
            .get(&credential_key(workspace, environment, name))
            .map(|o| o.credential.clone())
    }

    /// credential sharing: where the credential called `name` that a run of `workspace` acting as `by` may use is
    /// kept - the workspace's own, else one shared with the workspace; a personal one only if `by` is its owner or
    /// someone it is shared with. A name the workspace has its own credential of never means another's.
    pub(crate) fn usable_key(
        &self,
        workspace: &str,
        environment: &str,
        name: &str,
        by: Option<&str>,
    ) -> Option<String> {
        let held = self.held.read().ok()?;
        let own = credential_key(workspace, environment, name);
        let key = if held.opened.contains_key(&own) {
            own
        } else {
            held.shared_in.get(&own)?.clone()
        };
        let opened = held.opened.get(&key)?;
        allowed(opened.owner.as_deref(), &opened.people, by).then_some(key)
    }

    /// The credential a run of `workspace` acting as `by` may use under `name` ([`Vault::usable_key`]).
    pub(crate) fn usable(
        &self,
        workspace: &str,
        environment: &str,
        name: &str,
        by: Option<&str>,
    ) -> Option<Credential> {
        let key = self.usable_key(workspace, environment, name, by)?;
        self.held
            .read()
            .ok()?
            .opened
            .get(&key)
            .map(|o| o.credential.clone())
    }

    /// Whether `workspace` keeps a credential called `name` itself.
    pub(crate) fn own(&self, workspace: &str, environment: &str, name: &str) -> bool {
        let own = credential_key(workspace, environment, name);
        self.held.read().is_ok_and(|h| h.opened.contains_key(&own))
    }

    /// Whether a credential called `name` is found in `workspace`, its own or shared with it, whoever may use it.
    pub(crate) fn found(&self, workspace: &str, environment: &str, name: &str) -> bool {
        let own = credential_key(workspace, environment, name);
        self.held
            .read()
            .is_ok_and(|h| h.opened.contains_key(&own) || h.shared_in.contains_key(&own))
    }

    /// A workspace's credentials by name, its own and those shared with it, their secret fields as •••: what a test
    /// run needs, no secret in it.
    pub(crate) fn masked(&self, workspace: &str, environment: &str) -> BTreeMap<String, Credential> {
        let prefix = format!("{workspace}/{environment}/");
        self.held
            .read()
            .map(|h| {
                let own = h.opened.iter().filter_map(|(k, o)| {
                    k.strip_prefix(&prefix)
                        .map(|name| (name.to_owned(), o.credential.masked()))
                });
                let shared = h.shared_in.iter().filter_map(|(k, from)| {
                    let name = k.strip_prefix(&prefix)?;
                    Some((name.to_owned(), h.opened.get(from)?.credential.masked()))
                });
                own.chain(shared).collect()
            })
            .unwrap_or_default()
    }
}

/// A workspace's credentials, as its runs see them: its own and those shared with it, no other.
#[derive(Debug)]
pub(crate) struct Secrets {
    pub(crate) vault: Arc<Vault>,
    pub(crate) model: Arc<Model>,
    pub(crate) workspace: String,
    pub(crate) environment: String,
    /// credential sharing: the person the runs act as (who saved the version that runs, or who previews it);
    /// `None` uses no one's personal credential.
    pub(crate) by: Option<String>,
    /// outside stores of secrets: values read from them, kept for a moment; and whether a store at an address of
    /// this machine's network may be reached.
    pub(crate) stores: Arc<crate::secret_stores::Stores>,
    pub(crate) allow_private: bool,
}

impl Secrets {
    /// The credential called `name` this run may use, a field kept in an outside store read from it.
    fn read_named(&self, name: &str) -> Result<Credential, String> {
        let credential = self
            .vault
            .usable(&self.workspace, &self.environment, name, self.by.as_deref())
            .ok_or_else(|| format!("there is no credential called {name:?}: add it under Credentials"))?;
        if let Some(why) = crate::policies::credential_refused(&self.workspace, &credential.kind) {
            return Err(format!("credential {name:?}: {why}")); // policies
        }
        if !crate::secret_stores::refers(&credential) {
            return Ok(credential);
        }
        let store_of = |store: &str| {
            self.vault
                .usable(&self.workspace, &self.environment, store, self.by.as_deref())
                .filter(|s| crate::policies::credential_refused(&self.workspace, &s.kind).is_none()) // policies
        };
        self.stores
            .resolve(&credential, store_of, &self.workspace, self.allow_private)
            .map_err(|e| format!("credential {name:?}: {e}"))
    }
}

/// Where the install's own registrations with vendors are kept: beside the credentials, in no workspace.
pub(crate) const INSTALL: &str = "__install";

/// The install's registration with app `app`'s vendor (its OAuth client id and secret).
pub(crate) fn registration(vault: &Vault, app: &str) -> Option<Credential> {
    vault.get(INSTALL, PRODUCTION, app)
}

impl openduct_flow::Secrets for Secrets {
    fn get(&self, name: &str) -> Option<Credential> {
        self.read_named(name).ok()
    }

    fn read(&self, name: &str) -> Result<Credential, String> {
        self.read_named(name)
    }

    fn registration(&self, app: &str) -> Option<Credential> {
        registration(&self.vault, app)
    }

    fn production(&self, name: &str) -> bool {
        self.vault.production(&self.workspace, &self.environment, name)
    }

    fn keep<'a>(
        &'a self,
        name: &'a str,
        fields: BTreeMap<String, String>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<openduct_expr::Value, String>> + Send + 'a>>
    {
        Box::pin(async move {
            // credential sharing: kept where it is kept, if this run may use it at all.
            let key = self
                .vault
                .usable_key(&self.workspace, &self.environment, name, self.by.as_deref())
                .ok_or_else(|| format!("there is no credential called {name:?}"))?;
            let mut record = self
                .model
                .credentials
                .get(&key)
                .await
                .filter(|r| r.deleted.is_none())
                .ok_or_else(|| format!("there is no credential called {name:?}"))?;
            let mut all = self
                .vault
                .usable(&self.workspace, &self.environment, name, self.by.as_deref())
                .map(|c| c.fields)
                .unwrap_or_default();
            all.extend(fields);
            record.sealed = self.vault.seal(&key, &all)?;
            record.fields = all.keys().cloned().collect();
            record.updated = now();
            self.model.credentials.put(&key, &record).await?;
            self.vault.refresh(&self.model).await;
            Ok(openduct_expr::Value::Null)
        })
    }
}

pub(crate) async fn route(state: &State, call: &Call) -> Option<Answer> {
    let segments: Vec<&str> = call.path.trim_matches('/').split('/').collect();
    Some(match (&call.method, segments.as_slice()) {
        (&Method::GET, ["api", "credential-kinds"]) => kinds(state, call).await,
        (&Method::GET, ["api", "credentials"]) => list(state, call).await,
        (&Method::GET, ["api", "credentials", name, "models"]) => models(state, call, name).await,
        (&Method::POST, ["api", "credentials", name, "test"]) => {
            crate::credential_check::check(state, call, name).await // a credential checked
        }
        (&Method::POST, ["api", "credentials"]) => create(state, call).await,
        (&Method::POST, ["api", "credentials", name, "production"]) => {
            crate::testing::api::mark(state, call, name).await
        }
        (&Method::PUT, ["api", "credentials", name]) => update(state, call, name).await,
        (&Method::DELETE, ["api", "credentials", name]) => delete(state, call, name).await,
        (&Method::POST, ["api", "credentials", name, "rename"]) => {
            crate::credential_rename::rename(state, call, name).await
        }
        _ => return None,
    })
}

async fn kinds(state: &State, call: &Call) -> Answer {
    if let Err(answer) = signed_in(state, call).await {
        return answer;
    }
    let kinds: Vec<Value> = credential_kinds()
        .iter()
        .map(|k| {
            let fields: Vec<Value> = k
                .fields
                .iter()
                .map(|f| {
                    let name = f.trim_end_matches('?');
                    json!({ "name": name, "optional": f.ends_with('?'), "secret": k.secrets.contains(&name) })
                })
                .collect();
            // An app a person signs in to at the vendor is connected (Connect), not typed in: its token fields are
            // OpenDuct's to keep.
            let app = openduct_flow::app_files::by_credential(k.kind);
            let connect = app.is_some_and(|(_, s)| {
                s.oauth2
                    .as_ref()
                    .is_some_and(|o| o.grant == openduct_flow::app_files::Grant::AuthorizationCode)
            });
            // What such a sign-in asks first - the client of the person's own app at the vendor, and a service of
            // one's own's address - is typed in before Connect.
            let fields: Vec<Value> = match app {
                Some((_, s)) if connect => fields
                    .into_iter()
                    .filter(|f| s.asked.iter().any(|a| f["name"] == a.as_str()))
                    .collect(),
                _ => fields,
            };
            json!({
                "kind": k.kind, "label": k.label, "fields": fields,
                "app": app.map(|(a, _)| a.id.clone()), "service": app.map(|(a, _)| a.name.clone()),
                "connect": connect,
            })
        })
        .collect();
    let mut kinds = kinds;
    kinds.extend(crate::custom_apps::credential_kinds(state, call).await); // app generator: the workspace's own apps
    // The address a person's app at the vendor must list, for the person to send it back here after signing in;
    // without one, why app sign-ins cannot be made.
    let (callback, needs) = match crate::oauth::callback_address(state) {
        Some(c) => (Some(c), None),
        None => (None, Some(crate::oauth::NO_RETURN)),
    };
    json(
        StatusCode::OK,
        &json!({ "kinds": kinds, "callback": callback, "callback_needs": needs }),
    )
}

/// What is shown of a credential: never a value. Its times are in seconds since 1970. `created` and `changed`
/// (when a person last gave it its values) are null for one made before they were kept: `first_seen` is then when
/// this studio first saw it, so its key is at least that old. `updated` is the record's last write, a run renewing a
/// token included.
pub(crate) fn shown(record: &CredentialRecord) -> Value {
    json!({
        "name": record.name, "kind": record.kind, "fields": record.fields, "updated": record.updated,
        "created": record.created, "changed": record.changed, "first_seen": record.first_seen,
        "personal": record.owner.is_some(), // credential sharing
    })
}

/// When a token nothing renews runs out, in seconds since 1970: a sign-in's `expires_at` (not a secret) when the
/// credential holds no refresh token. None for a token that is renewed, or one with no end.
pub(crate) fn expires(fields: &BTreeMap<String, String>) -> Option<u64> {
    if fields.contains_key("refresh_token") {
        return None;
    }
    fields.get("expires_at")?.trim().parse::<u64>().ok()
}

/// Whether a credential kept was made before its times were kept, and is not yet marked as first seen.
fn age_unknown(record: &CredentialRecord) -> bool {
    record.deleted.is_none() && record.created.is_none() && record.first_seen.is_none()
}

/// Marks the credentials made before their times were kept as first seen now: each once, so the age shown for one
/// is "at least" from here and never counted from a write that was only a token renewed.
pub(crate) async fn mark_first_seen(model: &Model) {
    for (key, mut record) in model.credentials.all().await {
        if !age_unknown(&record) {
            continue;
        }
        record.first_seen = Some(now());
        if let Err(e) = model.credentials.put(&key, &record).await {
            tracing::warn!(credential = key, "cannot mark a credential as first seen: {e}");
        }
    }
}

/// The models an ai credential's service offers, asked of the service itself, through the workspace's effects (so
/// as guarded as a step's own request).
async fn models(state: &State, call: &Call, name: &str) -> Answer {
    let access = match access(state, call, Role::Viewer).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let workspace = access.workspace.id.clone();
    // credential sharing: one this person may use.
    if state
        .vault
        .usable(&workspace, PRODUCTION, name, Some(&access.user.id))
        .is_none()
    {
        return problem(StatusCode::NOT_FOUND, "no such credential");
    }
    let effects = match state.effects_as(&workspace, Some(&access.user.id)) {
        Ok(e) => e,
        Err(e) => return problem(StatusCode::SERVICE_UNAVAILABLE, &e),
    };
    // outside stores of secrets: a field kept in one, read from it.
    let credential = match effects.credential(name) {
        Ok(c) => c,
        Err(e) => return problem(StatusCode::BAD_GATEWAY, &e),
    };
    if credential.kind != "ai" {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "only an ai credential lists models",
        );
    }
    let request = match openduct_flow::models_request(&credential) {
        Ok(r) => r,
        Err(e) => return problem(StatusCode::UNPROCESSABLE_ENTITY, &e),
    };
    match effects
        .http(request)
        .await
        .and_then(|answer| openduct_flow::models_in(&answer))
    {
        Ok(found) => {
            let models: Vec<Value> = found
                .into_iter()
                .map(|(id, name)| json!({ "id": id, "name": name }))
                .collect();
            json(StatusCode::OK, &json!({ "models": models }))
        }
        Err(e) => problem(StatusCode::BAD_GATEWAY, &format!("cannot list the models: {e}")),
    }
}

async fn list(state: &State, call: &Call) -> Answer {
    let access = match access(state, call, Role::Viewer).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    // credential sharing: its own, and those shared with it, each with who may use it.
    let mut out = crate::credential_sharing::listed(state, &access).await;
    crate::organise::api::tag_credentials(state, &access.workspace.id, &mut out).await; // folders and tags
    json(StatusCode::OK, &json!({ "credentials": out }))
}

/// The fields a request sends, checked against the kind's: known names, values of text, the required ones there.
pub(crate) fn fields_of(
    kind: &str,
    body: &Value,
    old: Option<&BTreeMap<String, String>>,
) -> Result<BTreeMap<String, String>, String> {
    let spec = credential_kind(kind).ok_or_else(|| format!("{kind:?} is not a kind of credential"))?;
    let known: Vec<&str> = spec.fields.iter().map(|f| f.trim_end_matches('?')).collect();
    let mut fields = old.cloned().unwrap_or_default();
    let given = body
        .get("fields")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    for (k, v) in given {
        if !known.contains(&k.as_str()) {
            return Err(format!(
                "{k}: not a field of a {kind} credential ({})",
                known.join(", ")
            ));
        }
        let text = v.as_str().ok_or_else(|| format!("{k}: text"))?;
        if text.len() > MAX_FIELD {
            return Err(format!("{k}: at most {MAX_FIELD} bytes"));
        }
        if text.is_empty() {
            fields.remove(&k);
        } else {
            fields.insert(k, text.to_owned());
        }
    }
    for required in spec.fields.iter().filter(|f| !f.ends_with('?')) {
        if !fields.contains_key(*required) {
            return Err(format!("{required}: a {kind} credential needs it"));
        }
    }
    Ok(fields)
}

pub(crate) async fn keep(
    state: &State,
    record: &mut CredentialRecord,
    fields: &BTreeMap<String, String>,
    status: StatusCode,
) -> Answer {
    let key = credential_key(&record.workspace, &record.environment, &record.name);
    record.sealed = match state.vault.seal(&key, fields) {
        Ok(s) => s,
        Err(e) => return problem(StatusCode::INTERNAL_SERVER_ERROR, &e),
    };
    record.fields = fields.keys().cloned().collect();
    record.updated = now();
    // A person's act - values typed in, a sign-in at the vendor: what a key's age is counted from.
    record.changed = Some(record.updated);
    if let Err(e) = state.model.credentials.put(&key, record).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    state.vault.refresh(&state.model).await;
    json(status, &shown(record))
}

async fn create(state: &State, call: &Call) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let name = call
        .body
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_owned();
    if name.is_empty()
        || name.len() > 64
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "name: letters, digits, '_' and '-', at most 64",
        );
    }
    let _ = state.model.credentials.refresh().await;
    let key = credential_key(&access.workspace.id, PRODUCTION, &name);
    if state
        .model
        .credentials
        .get(&key)
        .await
        .is_some_and(|c| c.deleted.is_none())
        || state.vault.found(&access.workspace.id, PRODUCTION, &name)
    {
        return problem(StatusCode::CONFLICT, "a credential has this name already");
    }
    let kind = call
        .body
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    // app generator: a custom app's kind of credential is its own workspace's alone.
    if crate::custom_apps::kind_of_another(&kind, &access.workspace.id) {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{kind:?} is not a kind of credential"),
        );
    }
    if let Some(why) = crate::policies::credential_refused(&access.workspace.id, &kind) {
        return problem(StatusCode::FORBIDDEN, &why); // policies
    }
    let fields = match fields_of(&kind, &call.body, None) {
        Ok(f) => f,
        Err(e) => return problem(StatusCode::UNPROCESSABLE_ENTITY, &e),
    };
    let mut record = CredentialRecord::new(&access.workspace.id, &name, &kind, &access.user.id);
    // credential sharing: a personal one is its maker's.
    if call.body.get("personal").and_then(Value::as_bool) == Some(true) {
        record.owner = Some(access.user.id.clone());
    }
    keep(state, &mut record, &fields, StatusCode::CREATED).await
}

async fn update(state: &State, call: &Call, name: &str) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let key = credential_key(&access.workspace.id, PRODUCTION, name);
    let Some(mut record) = state
        .model
        .credentials
        .get(&key)
        .await
        .filter(|c| c.deleted.is_none())
    else {
        return problem(StatusCode::NOT_FOUND, "no such credential");
    };
    if let Err(answer) = crate::credential_sharing::may_change(&access, &record) {
        return answer; // credential sharing
    }
    let Some(old) = state.vault.open(&key, &record.sealed) else {
        return problem(
            StatusCode::CONFLICT,
            "this credential was sealed with another key: delete it and add it again",
        );
    };
    let fields = match fields_of(&record.kind, &call.body, Some(&old)) {
        Ok(f) => f,
        Err(e) => return problem(StatusCode::UNPROCESSABLE_ENTITY, &e),
    };
    record.by = access.user.id;
    keep(state, &mut record, &fields, StatusCode::OK).await
}

async fn delete(state: &State, call: &Call, name: &str) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let key = credential_key(&access.workspace.id, PRODUCTION, name);
    let Some(mut record) = state
        .model
        .credentials
        .get(&key)
        .await
        .filter(|c| c.deleted.is_none())
    else {
        return problem(StatusCode::NOT_FOUND, "no such credential");
    };
    if let Err(answer) = crate::credential_sharing::may_remove(&access, &record) {
        return answer; // credential sharing
    }
    // Its sealed value goes with it: a credential removed opens nowhere.
    record.deleted = Some(now());
    record.sealed = String::new();
    record.updated = now();
    if let Err(e) = state.model.credentials.put(&key, &record).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    state.vault.refresh(&state.model).await;
    json(StatusCode::OK, &json!({ "deleted": name }))
}

// Keep nothing: a waiting run's values are sealed with the credentials' key, bound to their record (and to being a
// waiting run's, so nothing sealed for one opens as the other).
impl openduct_flow::waits::Seal for Vault {
    fn seal(&self, bound: &str, plain: &[u8]) -> Result<String, String> {
        self.seal_bytes(&format!("waits:{bound}"), plain.to_vec())
    }

    fn open(&self, bound: &str, sealed: &str) -> Option<Vec<u8>> {
        self.open_bytes(&format!("waits:{bound}"), sealed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SCHEMA;

    #[test]
    fn a_credential_is_sealed_to_its_workspace_environment_and_name_and_to_its_key() {
        let vault = Vault::load(None).unwrap();
        let fields: BTreeMap<String, String> = [("bot_token".to_owned(), "123:abc".to_owned())].into();
        let sealed = vault.seal("w1/production/bot", &fields).unwrap();
        assert!(!sealed.contains("123:abc"));
        assert_eq!(vault.open("w1/production/bot", &sealed), Some(fields.clone()));
        assert_eq!(
            vault.open("w2/production/bot", &sealed),
            None,
            "not in another workspace"
        );
        assert_eq!(
            vault.open("w1/production/other", &sealed),
            None,
            "not under another name"
        );
        assert_eq!(
            Vault::load(None).unwrap().open("w1/production/bot", &sealed),
            None,
            "not with another key"
        );
        assert_ne!(
            sealed,
            vault.seal("w1/production/bot", &fields).unwrap(),
            "a nonce each time"
        );
    }

    #[test]
    fn a_credentials_times_are_shown_never_a_value_and_an_old_one_has_no_false_age() {
        // One kept before its times were: read as it is, its age not known, due to be marked as first seen.
        let old: CredentialRecord = serde_json::from_value(json!({
            "schema": SCHEMA, "workspace": "w1", "environment": PRODUCTION, "name": "crm", "kind": "bearer",
            "fields": ["token"], "sealed": "v1:c2VhbGVk", "updated": 1_700_000_000_u64, "by": "u1",
        }))
        .unwrap();
        assert_eq!((old.created, old.changed, old.first_seen), (None, None, None));
        assert!(age_unknown(&old));
        let seen = CredentialRecord {
            first_seen: Some(5),
            ..old.clone()
        };
        assert!(!age_unknown(&seen), "marked once");
        let shown_old = shown(&seen);
        assert_eq!(shown_old["created"], Value::Null);
        assert_eq!(
            shown_old["changed"],
            Value::Null,
            "a renewed token's write is not a change"
        );
        assert_eq!(shown_old["first_seen"], 5);

        // One made now: its making kept; nothing sealed is shown.
        let new = CredentialRecord::new("w1", "chat", "slack", "u1");
        assert!(new.created.is_some() && new.changed.is_none() && !age_unknown(&new));
        let mut kept = new.clone();
        kept.sealed = "v1:c2VhbGVk".to_owned();
        kept.fields = vec!["token".to_owned()];
        kept.changed = Some(9);
        let shown_new = shown(&kept);
        assert_eq!(shown_new["changed"], 9);
        assert_eq!(shown_new["created"], json!(new.created));
        assert!(!shown_new.to_string().contains("c2VhbGVk"));
        let mut names: Vec<&str> = shown_new
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        names.sort_unstable();
        assert_eq!(
            names,
            [
                "changed",
                "created",
                "fields",
                "first_seen",
                "kind",
                "name",
                "personal",
                "updated"
            ]
        );
        let gone = CredentialRecord {
            deleted: Some(1),
            ..old
        };
        assert!(!age_unknown(&gone));
    }

    #[test]
    fn only_a_token_nothing_renews_has_an_end() {
        let of = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
            pairs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect()
        };
        assert_eq!(
            expires(&of(&[("access_token", "a"), ("expires_at", "1800000000")])),
            Some(1_800_000_000)
        );
        assert_eq!(
            expires(&of(&[
                ("access_token", "a"),
                ("refresh_token", "r"),
                ("expires_at", "1800000000")
            ])),
            None,
            "renewed by itself"
        );
        assert_eq!(expires(&of(&[("api_key", "k")])), None);
        assert_eq!(expires(&of(&[("expires_at", "soon")])), None);
    }

    #[test]
    fn fields_are_those_of_the_kind_and_a_change_keeps_the_others() {
        let body = json!({ "fields": { "base_url": "https://models.example.com/v1", "api_key": "key-1" } });
        let fields = fields_of("ai", &body, None).unwrap();
        assert_eq!(fields.get("api_key").map(String::as_str), Some("key-1"));
        assert!(
            fields_of("ai", &json!({ "fields": {} }), None)
                .unwrap_err()
                .contains("base_url")
        );
        assert!(
            fields_of("ai", &json!({ "fields": { "password": "x" } }), None)
                .unwrap_err()
                .contains("not a field")
        );
        let changed = fields_of("ai", &json!({ "fields": { "api": "messages" } }), Some(&fields)).unwrap();
        assert_eq!(changed.len(), 3, "the address and the key are kept");
        assert!(fields_of("nosuch", &body, None).is_err());
        let masked = Credential {
            kind: "ai".to_owned(),
            fields: changed,
        }
        .masked();
        assert_eq!(
            masked.fields.get("api_key").map(String::as_str),
            Some(openduct_flow::MASK)
        );
        assert_eq!(
            masked.fields.get("base_url").map(String::as_str),
            Some("https://models.example.com/v1"),
            "not a secret"
        );
    }
}
