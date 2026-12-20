// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The stores at an address a workspace gives: HashiCorp Vault (KV version 2, with a token or an AppRole),
//! 1Password Connect (a Connect server's token) and Infisical (a machine identity's Universal Auth; Infisical Cloud
//! or a server of one's own).

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::{address, answer, field, one, plain};
use crate::outbound::encode;

/// `path` with each part percent-encoded.
fn encoded(path: &str) -> String {
    path.trim_start_matches('/')
        .split('/')
        .map(encode)
        .collect::<Vec<_>>()
        .join("/")
}

/// A JSON body posted.
fn posted(client: &reqwest::Client, url: &str, body: &Value) -> reqwest::RequestBuilder {
    client
        .post(url)
        .header("content-type", "application/json")
        .body(body.to_string())
}

/// HashiCorp Vault's KV version 2 secret at `path` under the store's mount (`secret` if none): the value under
/// `key`, or its only one.
pub(super) async fn vault(
    client: &reqwest::Client,
    fields: &BTreeMap<String, String>,
    path: &str,
    key: Option<&str>,
    allow_private: bool,
) -> Result<String, String> {
    let base = address(field(fields, "address")?, allow_private)?;
    let mount = fields
        .get("mount")
        .map(|m| m.trim().trim_matches('/'))
        .filter(|m| !m.is_empty())
        .unwrap_or("secret");
    if !plain(mount, 128, "_-/") || mount.split('/').any(|p| p.is_empty() || p == "..") {
        return Err("mount: the KV engine's path, as secret".to_owned());
    }
    let namespace = fields
        .get("namespace")
        .map(|n| n.trim())
        .filter(|n| !n.is_empty());
    if namespace.is_some_and(|n| !plain(n, 128, "_-/")) {
        return Err("namespace: letters, digits, '_', '-' and '/'".to_owned());
    }
    let with_namespace = |r: reqwest::RequestBuilder| match namespace {
        Some(n) => r.header("x-vault-namespace", n),
        None => r,
    };
    let token = match fields.get("token").filter(|t| !t.trim().is_empty()) {
        Some(t) => t.trim().to_owned(),
        None => {
            let login =
                json!({ "role_id": field(fields, "role_id")?, "secret_id": field(fields, "secret_id")? });
            let got = answer(
                "HashiCorp Vault",
                with_namespace(posted(client, &format!("{base}/v1/auth/approle/login"), &login)),
            )
            .await?;
            got.pointer("/auth/client_token")
                .and_then(Value::as_str)
                .filter(|t| !t.is_empty() && t.len() <= 4096)
                .ok_or("HashiCorp Vault gave no token")?
                .to_owned()
        }
    };
    let url = format!("{base}/v1/{}/data/{}", encoded(mount), encoded(path));
    let request = with_namespace(client.get(url).header("x-vault-token", token));
    let got = answer("HashiCorp Vault", request).await?;
    let data = got
        .pointer("/data/data")
        .and_then(Value::as_object)
        .ok_or("HashiCorp Vault gave no KV version 2 secret there")?;
    match key {
        Some(k) => one(data, k),
        None if data.len() == 1 => one(data, data.keys().next().map_or("", String::as_str)),
        None => Err(format!(
            "name the key: secret://<store>/{path}#<key>, one of {}",
            data.keys().take(20).cloned().collect::<Vec<_>>().join(", ")
        )),
    }
}

/// Whether `text` is a 1Password id (26 lowercase letters and digits) rather than a name.
fn an_id(text: &str) -> bool {
    text.len() == 26 && text.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

/// The id of the one entry of a 1Password list whose `field` is `name`.
async fn id_named(
    client: &reqwest::Client,
    token: &str,
    url: &str,
    field: &str,
    name: &str,
) -> Result<String, String> {
    let mut url = reqwest::Url::parse(url).map_err(|_| "address: not an address".to_owned())?;
    url.query_pairs_mut()
        .append_pair("filter", &format!("{field} eq \"{name}\""));
    let got = answer("1Password Connect", client.get(url).bearer_auth(token)).await?;
    let found: Vec<&str> = got
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.get("id").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default();
    match found.as_slice() {
        [one] if an_id(one) => Ok((*one).to_owned()),
        [] => Err(format!("1Password Connect has nothing called {name:?}")),
        _ => Err(format!(
            "1Password Connect has more than one called {name:?}: use its id"
        )),
    }
}

/// 1Password Connect's item at `path` (`<vault>/<item>`, each its id or its name): the field labelled `key`, or its
/// password.
pub(super) async fn onepassword(
    client: &reqwest::Client,
    fields: &BTreeMap<String, String>,
    path: &str,
    key: Option<&str>,
    allow_private: bool,
) -> Result<String, String> {
    let base = address(field(fields, "address")?, allow_private)?;
    let token = field(fields, "token")?;
    let Some((vault, item)) = path.split_once('/').filter(|(_, i)| !i.contains('/')) else {
        return Err("a 1Password item is <vault>/<item>".to_owned());
    };
    let vault = if an_id(vault) {
        vault.to_owned()
    } else {
        id_named(client, token, &format!("{base}/v1/vaults"), "name", vault).await?
    };
    let item = if an_id(item) {
        item.to_owned()
    } else {
        id_named(
            client,
            token,
            &format!("{base}/v1/vaults/{vault}/items"),
            "title",
            item,
        )
        .await?
    };
    let got = answer(
        "1Password Connect",
        client
            .get(format!("{base}/v1/vaults/{vault}/items/{item}"))
            .bearer_auth(token),
    )
    .await?;
    let entries = got
        .get("fields")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let text = |v: &Value, name: &str| v.get(name).and_then(Value::as_str).unwrap_or_default().to_owned();
    let found = match key {
        Some(k) => entries
            .iter()
            .find(|f| text(f, "label").eq_ignore_ascii_case(k) || text(f, "id") == k),
        None => entries.iter().find(|f| text(f, "purpose") == "PASSWORD"),
    };
    match found {
        Some(f) => Ok(text(f, "value")),
        None => Err(format!(
            "name the field: secret://<store>/{path}#<label>, one of {}",
            entries
                .iter()
                .map(|f| text(f, "label"))
                .take(20)
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

/// Infisical's secret at `path` (`<name>`, or `/<folder>/<name>`) in the store's project and environment, read as
/// its machine identity.
pub(super) async fn infisical(
    client: &reqwest::Client,
    fields: &BTreeMap<String, String>,
    path: &str,
    allow_private: bool,
) -> Result<String, String> {
    let base = match fields.get("address").filter(|a| !a.trim().is_empty()) {
        Some(a) => address(a, allow_private)?,
        None => "https://app.infisical.com".to_owned(),
    };
    let project = field(fields, "project_id")?;
    let environment = field(fields, "environment")?;
    if !plain(project, 64, "-") || !plain(environment, 64, "_-") {
        return Err("project_id and environment: letters, digits, '-' and '_'".to_owned());
    }
    let (folder, name) = match path.trim_start_matches('/').rsplit_once('/') {
        Some((f, n)) => (format!("/{f}"), n),
        None => ("/".to_owned(), path.trim_start_matches('/')),
    };
    let login =
        json!({ "clientId": field(fields, "client_id")?, "clientSecret": field(fields, "client_secret")? });
    let got = answer(
        "Infisical",
        posted(
            client,
            &format!("{base}/api/v1/auth/universal-auth/login"),
            &login,
        ),
    )
    .await?;
    let token = got
        .get("accessToken")
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty() && t.len() <= 16 * 1024)
        .ok_or("Infisical gave no token")?;
    let mut url = reqwest::Url::parse(&format!("{base}/api/v3/secrets/raw/{}", encode(name)))
        .map_err(|_| "address: not an address".to_owned())?;
    url.query_pairs_mut()
        .append_pair("workspaceId", project)
        .append_pair("environment", environment)
        .append_pair("secretPath", &folder);
    let got = answer("Infisical", client.get(url).bearer_auth(token)).await?;
    got.pointer("/secret/secretValue")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| "Infisical gave no value".to_owned())
}
