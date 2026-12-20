// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The cloud vendors' stores: AWS Secrets Manager (a request signed with Signature Version 4), Azure Key Vault (a
//! token from Microsoft Entra ID for an app's client id and secret) and Google Secret Manager (a token for a service
//! account's key, its assertion signed with RS256). Each is reached at its own address only.

use std::collections::BTreeMap;

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use openduct_connect::sigv4;
use serde_json::{Value, json};

use super::{Bases, address, answer, field, plain};
use crate::outbound::{encode, form};

/// AWS Secrets Manager's `GetSecretValue` of secret `path` (its name or ARN): its text, or its binary as text.
pub(super) async fn aws(
    client: &reqwest::Client,
    fields: &BTreeMap<String, String>,
    path: &str,
    allow_private: bool,
    bases: &Bases,
) -> Result<String, String> {
    let region = field(fields, "region")?;
    if !plain(region, 32, "-") {
        return Err("region: as us-east-1".to_owned());
    }
    let base = match fields.get("endpoint").filter(|e| !e.trim().is_empty()) {
        Some(e) => address(e, allow_private)?,
        None => bases.aws.replace("{region}", region),
    };
    let url = reqwest::Url::parse(&base).map_err(|_| "endpoint: not an address".to_owned())?;
    let host = match (url.host_str(), url.port()) {
        (Some(h), Some(p)) => format!("{h}:{p}"),
        (Some(h), None) => h.to_owned(),
        (None, _) => return Err("endpoint: not an address".to_owned()),
    };
    let body = json!({ "SecretId": path }).to_string();
    let extra = vec![
        ("content-type".to_owned(), "application/x-amz-json-1.1".to_owned()),
        (
            "x-amz-target".to_owned(),
            "secretsmanager.GetSecretValue".to_owned(),
        ),
    ];
    let keys = sigv4::Keys {
        access: field(fields, "access_key_id")?,
        secret: field(fields, "secret_access_key")?,
        token: fields
            .get("session_token")
            .map(String::as_str)
            .filter(|t| !t.is_empty()),
    };
    let signed_path = if url.path().is_empty() { "/" } else { url.path() };
    let request = sigv4::Request {
        method: "POST",
        host: &host,
        path: signed_path,
        query: &[],
        region,
        service: "secretsmanager",
    };
    let signed = sigv4::headers(
        &request,
        &extra,
        &sigv4::sha256_hex(body.as_bytes()),
        &keys,
        chrono::Utc::now(),
    );
    let mut sending = client.post(url.as_str()).body(body);
    for (k, v) in extra.iter().chain(signed.iter()) {
        sending = sending.header(k.as_str(), v.as_str());
    }
    let got = answer("AWS Secrets Manager", sending).await?;
    if let Some(text) = got.get("SecretString").and_then(Value::as_str) {
        return Ok(text.to_owned());
    }
    let binary = got
        .get("SecretBinary")
        .and_then(Value::as_str)
        .ok_or("AWS Secrets Manager gave no value")?;
    let bytes = STANDARD
        .decode(binary)
        .map_err(|_| "AWS Secrets Manager gave a value that is not base64")?;
    String::from_utf8(bytes).map_err(|_| "the secret is binary, not text".to_owned())
}

/// A token for `scope` from a form posted to `url`.
async fn token(
    client: &reqwest::Client,
    store: &str,
    url: &str,
    pairs: &[(&str, &str)],
) -> Result<String, String> {
    let request = client
        .post(url)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(form(pairs));
    let got = answer(store, request).await?;
    got.get("access_token")
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty() && t.len() <= 16 * 1024)
        .map(str::to_owned)
        .ok_or_else(|| format!("{store} gave no token"))
}

/// Azure Key Vault's secret `path` (`<name>` or `<name>/<version>`), read as the app whose client id and secret the
/// store holds.
pub(super) async fn azure(
    client: &reqwest::Client,
    fields: &BTreeMap<String, String>,
    path: &str,
    bases: &Bases,
) -> Result<String, String> {
    let vault = field(fields, "vault")?;
    let tenant = field(fields, "tenant_id")?;
    if !plain(vault, 24, "-") || vault.len() < 3 {
        return Err("vault: the key vault's name, 3 to 24 letters, digits and '-'".to_owned());
    }
    if !plain(tenant, 100, ".-") {
        return Err("tenant_id: the directory's id or domain".to_owned());
    }
    let (name, version) = path.split_once('/').unwrap_or((path, ""));
    if !plain(name, 127, "-") || !(version.is_empty() || plain(version, 64, "")) {
        return Err("a Key Vault secret is <name> or <name>/<version>: letters, digits and '-'".to_owned());
    }
    let login = format!("{}/{}/oauth2/v2.0/token", bases.azure_login, encode(tenant));
    let bearer = token(
        client,
        "Microsoft Entra ID",
        &login,
        &[
            ("grant_type", "client_credentials"),
            ("client_id", field(fields, "client_id")?),
            ("client_secret", field(fields, "client_secret")?),
            ("scope", "https://vault.azure.net/.default"),
        ],
    )
    .await?;
    let base = bases.azure_vault.replace("{vault}", &vault.to_ascii_lowercase());
    let url = format!("{base}/secrets/{name}/{version}?api-version=7.4");
    let got = answer("Azure Key Vault", client.get(url).bearer_auth(bearer)).await?;
    got.get("value")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| "Azure Key Vault gave no value".to_owned())
}

/// Google Secret Manager's secret `path` (`<secret>`, `<secret>/<version>` or `<secret>/versions/<version>`; the
/// newest if none), read as the service account whose key the store holds.
pub(super) async fn google(
    client: &reqwest::Client,
    fields: &BTreeMap<String, String>,
    path: &str,
    bases: &Bases,
) -> Result<String, String> {
    let key: Value = serde_json::from_str(field(fields, "service_account_key")?)
        .map_err(|_| "service_account_key: the service account's JSON key file".to_owned())?;
    let text = |name: &str| key.get(name).and_then(Value::as_str).unwrap_or_default();
    // The assertion goes to Google's token address alone, whatever the key file says.
    let token_uri = bases.google_token.as_str();
    if !text("token_uri").is_empty() && text("token_uri") != token_uri {
        return Err("service_account_key: its token_uri is not Google's".to_owned());
    }
    let project = fields
        .get("project")
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| text("project_id"));
    if !plain(project, 100, "-.:") {
        return Err("project: the project's id".to_owned());
    }
    let parts: Vec<&str> = path.split('/').collect();
    let (secret, version) = match parts.as_slice() {
        [s] => (*s, "latest"),
        [s, v] | [s, "versions", v] => (*s, *v),
        _ => return Err("a Secret Manager secret is <secret> or <secret>/<version>".to_owned()),
    };
    if !plain(secret, 255, "_-") || !(version == "latest" || plain(version, 20, "")) {
        return Err(
            "a Secret Manager secret is letters, digits, '_' and '-'; its version a number or latest"
                .to_owned(),
        );
    }
    let assertion = assertion(text("client_email"), text("private_key"), token_uri)?;
    let bearer = token(
        client,
        "Google",
        token_uri,
        &[
            ("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"),
            ("assertion", &assertion),
        ],
    )
    .await?;
    let url = format!(
        "{}/v1/projects/{project}/secrets/{secret}/versions/{version}:access",
        bases.google_api
    );
    let got = answer("Google Secret Manager", client.get(url).bearer_auth(bearer)).await?;
    let data = got
        .pointer("/payload/data")
        .and_then(Value::as_str)
        .ok_or("Google Secret Manager gave no value")?;
    let bytes = STANDARD
        .decode(data)
        .map_err(|_| "Google Secret Manager gave a value that is not base64")?;
    String::from_utf8(bytes).map_err(|_| "the secret is binary, not text".to_owned())
}

/// A service account's signed assertion, good for an hour, for Google's token address `audience`.
pub(super) fn assertion(email: &str, pem: &str, audience: &str) -> Result<String, String> {
    use ring::signature::{RSA_PKCS1_SHA256, RsaKeyPair};
    use rustls::pki_types::PrivateKeyDer;
    use rustls::pki_types::pem::PemObject;
    if email.is_empty() || email.len() > 320 {
        return Err("service_account_key: it has no client_email".to_owned());
    }
    let der = PrivateKeyDer::from_pem_slice(pem.as_bytes())
        .map_err(|_| "service_account_key: its private_key is not a PEM private key".to_owned())?;
    let pair = match der {
        PrivateKeyDer::Pkcs8(k) => RsaKeyPair::from_pkcs8(k.secret_pkcs8_der()),
        PrivateKeyDer::Pkcs1(k) => RsaKeyPair::from_der(k.secret_pkcs1_der()),
        _ => return Err("service_account_key: its private_key is not an RSA key".to_owned()),
    }
    .map_err(|_| "service_account_key: its private_key cannot sign".to_owned())?;
    let now = chrono::Utc::now().timestamp();
    let claims = json!({
        "iss": email, "scope": "https://www.googleapis.com/auth/cloud-platform",
        "aud": audience, "iat": now, "exp": now + 3600,
    });
    let signing = format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(br#"{"alg":"RS256","typ":"JWT"}"#),
        URL_SAFE_NO_PAD.encode(claims.to_string())
    );
    let mut signature = vec![0; pair.public().modulus_len()];
    pair.sign(
        &RSA_PKCS1_SHA256,
        &ring::rand::SystemRandom::new(),
        signing.as_bytes(),
        &mut signature,
    )
    .map_err(|_| "service_account_key: signing failed".to_owned())?;
    Ok(format!("{signing}.{}", URL_SAFE_NO_PAD.encode(signature)))
}
