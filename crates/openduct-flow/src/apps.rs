// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Steps that talk to an app: a model (`ai`, `embed`; see [`crate::ai`]) and the messengers (`telegram`, `slack`, `discord`, `teams`,
//! `google_chat`, `whatsapp`). Each names a credential; the secret in it is added to the request here and nowhere else, so no
//! expression can read it and no run's history holds it. Every request goes through the run's HTTP effect: a test
//! run shows it (the secrets as •••) instead of sending it, and the guard against this machine's network applies.

use std::collections::BTreeMap;

use base64::Engine as _;
use openduct_expr::Value;
use serde_json::{Value as Json, json};

use crate::run::HttpRequest;

/// What a credential holds: its kind and its fields.
#[derive(Debug, Clone, Default)]
pub struct Credential {
    pub kind: String,
    pub fields: BTreeMap<String, String>,
}

impl Credential {
    /// The credential as a test run may see it: its secret fields as •••. A secret left empty holds none and stays
    /// empty, so a test run reads it as not set, as a real run does.
    #[must_use]
    pub fn masked(&self) -> Self {
        let secrets = credential_kind(&self.kind).map_or(&[][..], |k| k.secrets);
        let fields = self
            .fields
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    if secrets.contains(&k.as_str()) && !v.is_empty() {
                        MASK.to_owned()
                    } else {
                        v.clone()
                    },
                )
            })
            .collect();
        Self {
            kind: self.kind.clone(),
            fields,
        }
    }

    /// A field's value: empty when the credential does not hold it. A test run's stand-in for a credential the
    /// workspace does not have (kind `test`) holds none and reads `•••` for each, where a value would go.
    pub fn field(&self, name: &str) -> String {
        match self.fields.get(name) {
            Some(v) => v.clone(),
            None if self.kind == "test" => MASK.to_owned(),
            None => String::new(),
        }
    }
}

/// What a test run shows for a secret.
pub const MASK: &str = "•••";

/// A kind of credential: its name, what it is for, its fields (`?` after an optional one) and which of them are
/// secret (kept sealed, never shown; a test run shows them as •••).
#[derive(Debug, Clone, Copy)]
pub struct CredentialKind {
    pub kind: &'static str,
    pub label: &'static str,
    pub fields: &'static [&'static str],
    pub secrets: &'static [&'static str],
}

pub const CREDENTIALS: &[CredentialKind] = &[
    CredentialKind {
        kind: "bearer",
        label: "A bearer token (Authorization: Bearer)",
        fields: &["token"],
        secrets: &["token"],
    },
    CredentialKind {
        kind: "header",
        label: "A header with a secret value",
        fields: &["name", "value"],
        secrets: &["value"],
    },
    CredentialKind {
        kind: "basic",
        label: "A user name and password (HTTP basic)",
        fields: &["username", "password"],
        secrets: &["password"],
    },
    // the http step: more ways to sign in (see crate::http_step::sign_ins)
    CredentialKind {
        kind: "query",
        label: "A key in the query (?api_key=...)",
        fields: &["name", "value"],
        secrets: &["value"],
    },
    CredentialKind {
        kind: "custom",
        label: "Headers and query values of your own, each as JSON ({\"X-Api-Key\": \"...\"})",
        fields: &["headers?", "query?"],
        secrets: &["headers", "query"],
    },
    CredentialKind {
        kind: "digest",
        label: "A user name and password (HTTP digest)",
        fields: &["username", "password"],
        secrets: &["password"],
    },
    CredentialKind {
        kind: "oauth2",
        label: "Any OAuth 2.0 service: its token address, your client id and secret, and the grant - \
                client_credentials (the default: a token for the client) or authorization_code (a person signs in, \
                under Credentials, at authorize_url)",
        fields: &[
            "token_url",
            "client_id",
            "client_secret?",
            "grant?",
            "authorize_url?",
            "scope?",
            "audience?",
            "client_auth?",
            "access_token?",
            "refresh_token?",
            "expires_at?",
        ],
        secrets: &["client_secret", "access_token", "refresh_token"],
    },
    CredentialKind {
        kind: "oauth1",
        label: "OAuth 1.0a: the consumer key and secret, a token and its secret; each request signed by HMAC-SHA1 \
                (the default), HMAC-SHA256 or PLAINTEXT",
        fields: &[
            "consumer_key",
            "consumer_secret",
            "token?",
            "token_secret?",
            "signature?",
            "realm?",
        ],
        secrets: &["consumer_secret", "token", "token_secret"],
    },
    CredentialKind {
        kind: "ai",
        label: "A model's API: its address, its key, and its shape (chat_completions, the standard, or messages)",
        fields: &[
            "base_url",
            "api_key?",
            "api?",
            "key_header?",
            "headers?",
            "provider?",
            // How a chat_completions service is told not to think (crate::ai).
            "no_thinking?",
            // The model a step asks when it names none, and the one embeddings use.
            "model?",
            "embedding_model?",
        ],
        secrets: &["api_key"],
    },
    CredentialKind {
        kind: "postgres",
        label: "A Postgres database: postgres://host:port/database, who signs in, and tls (require, the default, or \
                disable)",
        fields: &["url", "username", "password?", "tls?", "ca?"],
        secrets: &["password"],
    },
    // sql databases
    CredentialKind {
        kind: "mysql",
        label: "A MySQL or MariaDB database: its host, port (3306), database, who signs in, and tls (require, the \
                default, or disable)",
        fields: &[
            "host",
            "username",
            "password?",
            "port?",
            "database?",
            "tls?",
            "ca?",
            "certificate?",
        ],
        secrets: &["password"],
    },
    // sql databases
    CredentialKind {
        kind: "sqlserver",
        label: "A SQL Server database: its host, port (1433), database, who signs in (a SQL Server user), and tls \
                (require, the default, strict, or disable)",
        fields: &[
            "host",
            "username",
            "password?",
            "port?",
            "database?",
            "tls?",
            "ca?",
            "certificate?",
        ],
        secrets: &["password"],
    },
    // computer use
    CredentialKind {
        kind: "vnc",
        label: "A desktop's VNC password: for a computer step, on a desktop the installation's admin named",
        fields: &["password"],
        secrets: &["password"],
    },
    // data steps: jwt; webhook sign-ins: what a webhook's callers sign in with (see the studio's hook_sign_in)
    CredentialKind {
        kind: "jwt",
        label: "A key that signs and checks JSON Web Tokens: a shared secret (HS256, HS384, HS512), or a private key \
                to sign and a public key to check (PEM; RS, PS, ES and EdDSA). A webhook's callers send one \
                (Authorization: Bearer), checked with it; its issuer and audience, when given, must be these",
        fields: &["secret?", "private_key?", "public_key?", "issuer?", "audience?"],
        secrets: &["secret", "private_key"],
    },
    // the openduct step
    CredentialKind {
        kind: "openduct",
        label: "An API token of this workspace, made in Settings: what an openduct step may do is what the token may \
                (a viewer's reads; an editor's also runs and turns workflows on and off)",
        fields: &["token"],
        secrets: &["token"],
    },
    CredentialKind {
        kind: "smtp",
        label: "A mail server: its host, port, security (starttls, the default, tls or none), who signs in, and the \
                address mail is from",
        fields: &["host", "from", "port?", "security?", "username?", "password?"],
        secrets: &["password"],
    },
    // devices
    CredentialKind {
        kind: "nats",
        label: "A NATS server, for devices on Device Connect: nats://host:4222 (or tls://), the tenant (default), and \
                how it signs in: a .creds file, an NKey seed, a token, or a user and password",
        fields: &[
            "url",
            "tenant?",
            "creds?",
            "nkey_seed?",
            "token?",
            "username?",
            "password?",
            "ca?",
        ],
        secrets: &["creds", "nkey_seed", "token", "password"],
    },
    // storage
    CredentialKind {
        kind: "sftp",
        label: "An SFTP server: its host, port (22), who signs in with a password or a private key, its host key (kept \
                the first time when not given), and a folder paths are inside",
        fields: &[
            "host",
            "username",
            "port?",
            "password?",
            "private_key?",
            "host_key?",
            "folder?",
        ],
        secrets: &["password", "private_key"],
    },
    // command and SSH
    CredentialKind {
        kind: "ssh",
        label: "A server commands are run on over SSH: its host, port (22), who signs in with a password or a private \
                key, and its host key (as ssh-keyscan prints it, or its SHA256: fingerprint)",
        fields: &[
            "host",
            "username",
            "port?",
            "password?",
            "private_key?",
            "host_key?",
        ],
        secrets: &["password", "private_key"],
    },
    CredentialKind {
        kind: "ftp",
        label: "An FTP server: its host, port, security (starttls, the default, tls or none), who signs in, a CA, and \
                a folder paths are inside",
        fields: &[
            "host",
            "port?",
            "security?",
            "username?",
            "password?",
            "ca?",
            "folder?",
        ],
        secrets: &["password"],
    },
    CredentialKind {
        kind: "s3",
        label: "S3, or a store that speaks its API (MinIO, R2, Wasabi, B2): keys, region, endpoint for a store other \
                than AWS, path_style, and a bucket and prefix",
        fields: &[
            "access_key",
            "secret_key",
            "region?",
            "endpoint?",
            "path_style?",
            "bucket?",
            "prefix?",
            "session_token?",
        ],
        secrets: &["secret_key", "session_token"],
    },
    // storage places
    CredentialKind {
        kind: "azure_blob",
        label: "Azure Blob Storage: the storage account, its shared key or a SAS token, a container, an endpoint for a \
                store other than Azure's (Azurite), and a prefix every name is inside",
        fields: &[
            "account",
            "shared_key?",
            "sas_token?",
            "container?",
            "endpoint?",
            "prefix?",
        ],
        secrets: &["shared_key", "sas_token"],
    },
    // storage places
    CredentialKind {
        kind: "gcs",
        label: "Google Cloud Storage: a service account's key file (JSON), a bucket and a prefix every name is inside",
        fields: &["key_file", "bucket?", "prefix?"],
        secrets: &["key_file"],
    },
    // storage places
    CredentialKind {
        kind: "box_token",
        label: "Box, with a developer token from Box's console (it lasts an hour: for trying a workflow; connect Box \
                for one that keeps running)",
        fields: &["token"],
        secrets: &["token"],
    },
    CredentialKind {
        kind: "redis",
        label: "A Redis server: its url (redis://host:6379/0, or rediss:// for TLS), who signs in, and a CA",
        fields: &["url", "username?", "password?", "ca?"],
        secrets: &["password"],
    },
    // vector stores
    CredentialKind {
        kind: "qdrant",
        label: "Qdrant, for vector stores and the Qdrant app: its address (https://<cluster>:6333) and an API key",
        fields: &["url", "api_key?"],
        secrets: &["api_key"],
    },
    CredentialKind {
        kind: "weaviate",
        label: "Weaviate, for vector stores: its address and an API key",
        fields: &["url", "api_key?"],
        secrets: &["api_key"],
    },
    CredentialKind {
        kind: "milvus",
        label: "Milvus or Zilliz Cloud, for vector stores: its address (https://<host>:19530), a token (user:password, \
                or an API key), and a database other than the default",
        fields: &["url", "token?", "database?"],
        secrets: &["token"],
    },
    CredentialKind {
        kind: "chroma",
        label: "Chroma, for vector stores: its address (https://<host>:8000), an API key, a tenant and a database",
        fields: &["url", "api_key?", "tenant?", "database?"],
        secrets: &["api_key"],
    },
    CredentialKind {
        kind: "pinecone",
        label: "Pinecone, for vector stores: an API key, and the cloud and region new indexes are made in",
        fields: &["api_key", "cloud?", "region?", "url?"],
        secrets: &["api_key"],
    },
    CredentialKind {
        kind: "mongodb",
        label: "MongoDB or Atlas, for the mongodb step, vector stores and agents' memory: its url \
                (mongodb+srv://cluster0.abcde.mongodb.net), who signs in, where users are kept (admin), TLS, and a CA",
        fields: &["url", "username?", "password?", "auth_source?", "tls?", "ca?"],
        secrets: &["password"],
    },
    CredentialKind {
        kind: "ldap",
        label: "A directory, over LDAP (OpenLDAP, Active Directory, FreeIPA): its url (ldaps://ldap.example.com, or \
                ldap://host:389 with StartTLS), who signs in (a bind_dn, as cn=openduct,ou=services,dc=example,dc=com) \
                and their password, security (starttls, tls or none) and a CA",
        fields: &["url", "bind_dn?", "password?", "security?", "ca?"],
        secrets: &["password"],
    },
    // Supabase's vector store: the Supabase app's own sign-in, so one credential serves both.
    CredentialKind {
        kind: "supabase",
        label: "Supabase, for its app and vector stores: the project's address (https://<project>.supabase.co) and a \
                secret key",
        fields: &["project_url", "api_key"],
        secrets: &["api_key"],
    },
    // messaging
    CredentialKind {
        kind: "imap",
        label: "A mailbox, over IMAP: its host, port (993), security (tls, the default, starttls or none), who signs \
                in with a password or an OAuth access token (XOAUTH2; with a refresh token, the token address and the \
                client's id and secret, it is kept fresh), and a CA",
        fields: &[
            "host",
            "username",
            "password?",
            "port?",
            "security?",
            "access_token?",
            "refresh_token?",
            "token_url?",
            "client_id?",
            "client_secret?",
            "ca?",
        ],
        secrets: &["password", "access_token", "refresh_token", "client_secret"],
    },
    // outside stores of secrets: another credential's field reads `secret://<this credential>/<path>#<key>`.
    CredentialKind {
        kind: "aws_secrets_manager",
        label: "A store of secrets: AWS Secrets Manager (region, access key, its secret; an endpoint for a VPC's)",
        fields: &[
            "region",
            "access_key_id",
            "secret_access_key",
            "session_token?",
            "endpoint?",
        ],
        secrets: &["secret_access_key", "session_token"],
    },
    CredentialKind {
        kind: "hashicorp_vault",
        label: "A store of secrets: HashiCorp Vault, KV version 2 (address, a token or an AppRole, mount, namespace)",
        fields: &[
            "address",
            "token?",
            "role_id?",
            "secret_id?",
            "mount?",
            "namespace?",
        ],
        secrets: &["token", "secret_id"],
    },
    CredentialKind {
        kind: "azure_key_vault",
        label: "A store of secrets: Azure Key Vault (the vault's name, and an app's tenant, client id and secret)",
        fields: &["vault", "tenant_id", "client_id", "client_secret"],
        secrets: &["client_secret"],
    },
    CredentialKind {
        kind: "google_secret_manager",
        label: "A store of secrets: Google Secret Manager (a service account's JSON key; a project if not its own)",
        fields: &["service_account_key", "project?"],
        secrets: &["service_account_key"],
    },
    CredentialKind {
        kind: "onepassword_connect",
        label: "A store of secrets: 1Password Connect (the Connect server's address and token)",
        fields: &["address", "token"],
        secrets: &["token"],
    },
    CredentialKind {
        kind: "infisical",
        label: "A store of secrets: Infisical (a machine identity's client id and secret, project, environment; an \
                address for a server of your own)",
        fields: &[
            "client_id",
            "client_secret",
            "project_id",
            "environment",
            "address?",
        ],
        secrets: &["client_secret"],
    },
];

/// A step that talks to an app: its name, the credential kinds it takes, and its fields (`?` for optional ones).
#[derive(Debug, Clone, Copy)]
pub struct AppKind {
    pub kind: &'static str,
    pub credentials: &'static [&'static str],
    pub fields: &'static [&'static str],
}

pub const APPS: &[AppKind] = &[
    AppKind {
        kind: "ai",
        credentials: &["ai"],
        fields: &[
            "model?",
            "messages?",
            "prompt?",
            "system?",
            "files?",
            "fallback?",
            "response_format?",
            "json?",
            "temperature?",
            "top_p?",
            "max_tokens?",
            "stop?",
        ],
    },
    AppKind {
        kind: "embed",
        credentials: &["ai"],
        fields: &["model?", "input", "dimensions?"],
    },
    // transcribe, make_image, speak, make_video (see crate::ai_make)
    AppKind {
        kind: "transcribe",
        credentials: &["ai"],
        fields: &["file", "model", "language?", "prompt?", "timestamps?"],
    },
    AppKind {
        kind: "make_image",
        credentials: &["ai"],
        fields: &["prompt", "model", "count?", "size?", "quality?", "name?"],
    },
    AppKind {
        kind: "speak",
        credentials: &["ai"],
        fields: &["text", "model", "voice?", "instructions?", "format?", "name?"],
    },
    AppKind {
        kind: "make_video",
        credentials: &["ai"],
        fields: &[
            "prompt?",
            "model",
            "image?",
            "last_image?",
            "aspect_ratio?",
            "resolution?",
            "duration?",
            "audio?",
            "negative_prompt?",
            "name?",
            "timeout?",
        ],
    },
];

/// A step's setting checked as the workflow is read, beyond being one of the step's: a fallback's form, and the
/// choices of the model steps that are not a conversation.
pub(crate) fn check_field(kind: &str, name: &str, value: &Json, at: &str) -> Result<(), String> {
    if name == "fallback" {
        crate::ai_fallback::read(value, at)?;
    }
    crate::ai_make::check(kind, name, value, at)
}

pub fn app(kind: &str) -> Option<&'static AppKind> {
    APPS.iter().find(|a| a.kind == kind)
}

/// A kind of credential: one of OpenDuct's own, or an app's sign-in.
pub fn credential_kind(kind: &str) -> Option<&'static CredentialKind> {
    CREDENTIALS
        .iter()
        .find(|c| c.kind == kind)
        .or_else(|| crate::app_files::credential_kind(kind))
}

/// Every kind of credential: OpenDuct's own, then every app's sign-ins.
pub fn credential_kinds() -> Vec<&'static CredentialKind> {
    let mut all: Vec<&'static CredentialKind> = CREDENTIALS.iter().collect();
    for app in crate::app_files::all() {
        all.extend(
            app.sign_ins
                .iter()
                // A sign-in with one of OpenDuct's own kinds (the Qdrant app's) is that kind, listed once.
                .filter(|s| !CREDENTIALS.iter().any(|c| c.kind == s.id))
                .filter_map(|s| crate::app_files::credential_kind(&s.id)),
        );
    }
    all
}

/// The request a model's step makes, from its credential and its fields (worked out). Other apps are defined by
/// files (see [`crate::app_files`]).
pub fn request(
    app: &str,
    credential: &Credential,
    fields: &BTreeMap<String, Value>,
) -> Result<HttpRequest, String> {
    match app {
        "ai" => crate::ai::chat_request(credential, fields),
        "embed" => crate::ai::embed_request(credential, fields),
        other => Err(format!("{other} is not an app OpenDuct talks to")),
    }
}

/// A step's result from the app's answer (`{status, headers, body}`), or why the app refused.
pub fn answer(
    app: &str,
    credential: &Credential,
    fields: &BTreeMap<String, Value>,
    answer: Value,
    ms: u64,
) -> Result<Value, String> {
    let json: Json = serde_json::from_str(&answer.to_json()).unwrap_or(Json::Null);
    // A test run answers with what it would have sent - and, for a model, the fields a real answer gives, saying so,
    // so the steps after it read as they will.
    if json.get("test").is_some() {
        if app == "ai"
            && let Json::Object(mut shown) = json
        {
            shown.insert(
                "text".to_owned(),
                Json::String("(the model's answer, in a real run)".to_owned()),
            );
            let asked_json = fields.get("json").is_some_and(|v| matches!(v, Value::Bool(true)))
                || fields.contains_key("response_format");
            if asked_json {
                shown.insert("json".to_owned(), Json::Object(serde_json::Map::new()));
            }
            return Ok(Value::from_json(&Json::Object(shown)));
        }
        return Ok(answer);
    }
    let status = json.get("status").and_then(Json::as_u64).unwrap_or(0);
    let body = json.get("body").cloned().unwrap_or(Json::Null);
    let said = |b: &Json| -> String {
        let text = match b {
            Json::String(s) => s.clone(),
            other => other.to_string(),
        };
        text.chars().take(300).collect()
    };
    if status >= 400 {
        let reason = body
            .pointer("/error/message")
            .or_else(|| body.get("description"))
            .or_else(|| body.get("error"))
            .map_or_else(|| said(&body), said);
        return Err(format!("{app} answered {status}: {reason}"));
    }
    match app {
        "ai" => crate::ai::chat_answer(credential, fields, &body, ms),
        "embed" => crate::ai::embed_answer(fields, &body, ms),
        _ => Ok(Value::from_json(&json!({ "sent": true, "answer": body }))),
    }
}

/// Adds an HTTP step's credential to its request: a bearer token, a header, or a user name and password; a kind of
/// the step's own (see [`crate::http_step::sign_ins`]); or an app's own sign-in, to one of the app's hosts (see
/// [`crate::app_files::sign_http`]).
pub fn authorize(request: &mut HttpRequest, credential: &Credential) -> Result<(), String> {
    match credential.kind.as_str() {
        "bearer" => request.headers.push((
            "authorization".to_owned(),
            format!("Bearer {}", credential.field("token")),
        )),
        "header" => request
            .headers
            .push((credential.field("name"), credential.field("value"))),
        "basic" => {
            let pair = format!(
                "{}:{}",
                credential.field("username"),
                credential.field("password")
            );
            request.headers.push((
                "authorization".to_owned(),
                format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(pair)),
            ));
        }
        // A test run does not read secrets: the request shows where they would go.
        "test" => request
            .headers
            .push(("authorization".to_owned(), MASK.to_owned())),
        other => {
            if let Some(done) = crate::http_step::sign_ins::apply(request, credential) {
                return done;
            }
            let Some(done) = crate::app_files::sign_http(request, credential) else {
                return Err(format!(
                    "a {other} credential is not for an HTTP step: use bearer, header, basic, query, custom, digest, \
                     oauth2 or oauth1, or an app's own"
                ));
            };
            done?;
        }
    }
    Ok(())
}

/// A field's value as text.
pub(crate) fn field(fields: &BTreeMap<String, Value>, name: &str) -> String {
    fields.get(name).map(crate::template::as_text).unwrap_or_default()
}

/// Sets a field of a JSON record.
pub(crate) fn put(record: &mut Json, name: &str, value: Json) {
    if let Some(fields) = record.as_object_mut() {
        fields.insert(name.to_owned(), value);
    }
}
