// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Outside stores of secrets, against stand-ins of each store's API: what each is sent (signed, with its token, at
//! its own address), what is read back, values kept for a moment and read again when the store changes, and every
//! refusal - a reference that would leave its path, a store that is not one, a chain of stores, answers too large,
//! and errors that say nothing of what the store answered.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use openduct_flow::Credential;
use serde_json::{Value, json};

use super::*;

/// A request a stand-in was sent.
#[derive(Debug, Clone)]
pub(crate) struct Asked {
    pub method: String,
    pub target: String,
    pub headers: BTreeMap<String, String>,
    pub body: String,
}

type Answers = Arc<dyn Fn(&Asked) -> (u16, String) + Send + Sync>;

/// A stand-in HTTP server answering each request with `answer`, keeping what it was sent.
pub(crate) fn stand_in(answer: Answers) -> (String, Arc<Mutex<Vec<Asked>>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&asked);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            if reader.read_line(&mut first).is_err() {
                continue;
            }
            let mut parts = first.split_whitespace();
            let (method, target) = (
                parts.next().unwrap_or_default().to_owned(),
                parts.next().unwrap_or_default().to_owned(),
            );
            let mut headers = BTreeMap::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                    break;
                }
                if let Some((k, v)) = line.split_once(':') {
                    headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
                }
            }
            let length: usize = headers
                .get("content-length")
                .and_then(|l| l.parse().ok())
                .unwrap_or(0);
            let mut body = vec![0; length];
            let _ = reader.read_exact(&mut body);
            let request = Asked {
                method,
                target,
                headers,
                body: String::from_utf8_lossy(&body).into_owned(),
            };
            let (status, text) = answer(&request);
            kept.lock().unwrap().push(request);
            let _ = write!(
                stream,
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}",
                text.len()
            );
        }
    });
    (addr, asked)
}

fn fields(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

fn store(kind: &str, pairs: &[(&str, &str)]) -> Credential {
    Credential {
        kind: kind.to_owned(),
        fields: fields(pairs),
    }
}

fn using(token: &str) -> Credential {
    store("bearer", &[("token", token)])
}

fn stores_at(base: &str) -> Stores {
    Stores {
        held: Mutex::default(),
        bases: Bases {
            aws: format!("{base}/aws/{{region}}"),
            azure_login: format!("{base}/login"),
            azure_vault: format!("{base}/kv/{{vault}}"),
            google_token: format!("{base}/token"),
            google_api: format!("{base}/google"),
        },
    }
}

fn resolved(stores: &Stores, credential: &Credential, the_store: &Credential) -> Result<String, String> {
    let named = |name: &str| (name == "store").then(|| the_store.clone());
    stores
        .resolve(credential, named, "w1", true)
        .map(|c| c.fields.get("token").cloned().unwrap_or_default())
}

#[test]
fn a_reference_is_read_and_one_that_would_leave_its_path_is_refused() {
    assert_eq!(reference("a token"), None);
    assert_eq!(
        reference("secret://aws-prod/shop/api#token").unwrap().unwrap(),
        Reference {
            store: "aws-prod".to_owned(),
            path: "shop/api".to_owned(),
            key: Some("token".to_owned())
        }
    );
    assert_eq!(
        reference("secret://v/Payments vault/Stripe")
            .unwrap()
            .unwrap()
            .path,
        "Payments vault/Stripe"
    );
    for bad in [
        "secret://",
        "secret://store",
        "secret://st ore/a",
        "secret://store/",
        "secret://store/a/../../sys/raw",
        "secret://store/./a",
        "secret://store/a//b",
        "secret://store/a?list=true",
        "secret://store/a%2F..",
        "secret://store/a\\b",
        "secret://store/a\"b",
        "secret://store/a\nb",
        "secret://store/a#",
        "secret://store/a#k=1",
    ] {
        assert!(reference(bad).unwrap().is_err(), "{bad}");
    }
    assert!(
        reference(&format!("secret://store/{}", "a".repeat(513)))
            .unwrap()
            .is_err()
    );
    assert!(
        reference(&format!("secret://{}/a", "s".repeat(65)))
            .unwrap()
            .is_err()
    );
}

#[test]
fn an_address_is_https_with_no_query_or_password() {
    assert_eq!(
        address("https://vault.example.com:8200/", false).unwrap(),
        "https://vault.example.com:8200"
    );
    assert!(
        address("http://vault.example.com", false).is_err(),
        "plain HTTP only where this machine's network is"
    );
    assert!(address("http://127.0.0.1:8200", true).is_ok());
    assert!(address("https://vault.example.com/?x=1", false).is_err());
    assert!(address("https://user:pass@vault.example.com", false).is_err());
    assert!(address("file:///etc/passwd", true).is_err());
}

#[test]
fn a_key_picks_from_a_json_secret() {
    assert_eq!(pick("plain".to_owned(), None).unwrap(), "plain");
    assert_eq!(
        pick(r#"{"token":"t","port":5432}"#.to_owned(), Some("port")).unwrap(),
        "5432"
    );
    let missing = pick(r#"{"token":"t-value"}"#.to_owned(), Some("other")).unwrap_err();
    assert!(
        missing.contains("token") && !missing.contains("t-value"),
        "{missing}"
    );
    assert!(pick("not json".to_owned(), Some("k")).is_err());
}

#[test]
fn aws_secrets_manager_is_sent_a_signed_get_secret_value() {
    let (base, asked) = stand_in(Arc::new(|_| {
        (
            200,
            json!({ "SecretString": r#"{"token":"aws-made-up"}"# }).to_string(),
        )
    }));
    let stores = stores_at(&base);
    let aws = store(
        "aws_secrets_manager",
        &[
            ("region", "eu-west-1"),
            ("access_key_id", "AKIDEXAMPLE"),
            ("secret_access_key", "made-up-secret"),
        ],
    );
    assert_eq!(
        resolved(&stores, &using("secret://store/shop/api#token"), &aws).unwrap(),
        "aws-made-up"
    );
    let sent = asked.lock().unwrap()[0].clone();
    assert_eq!(
        (sent.method.as_str(), sent.target.as_str()),
        ("POST", "/aws/eu-west-1")
    );
    assert_eq!(sent.headers["x-amz-target"], "secretsmanager.GetSecretValue");
    assert!(sent.headers["authorization"].starts_with("AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/"));
    assert!(sent.headers["authorization"].contains("/eu-west-1/secretsmanager/aws4_request"));
    assert!(!sent.headers["authorization"].contains("made-up-secret"));
    assert_eq!(
        serde_json::from_str::<Value>(&sent.body).unwrap(),
        json!({ "SecretId": "shop/api" })
    );
    assert!(
        resolved(
            &stores,
            &using("secret://store/x"),
            &store("aws_secrets_manager", &[("region", "eu west")])
        )
        .is_err()
    );
}

#[test]
fn azure_key_vault_is_read_with_a_token_for_the_app() {
    let (base, asked) = stand_in(Arc::new(|r: &Asked| {
        if r.target.starts_with("/login/") {
            (200, json!({ "access_token": "entra-made-up" }).to_string())
        } else {
            (200, json!({ "value": "azure-made-up" }).to_string())
        }
    }));
    let azure = store(
        "azure_key_vault",
        &[
            ("vault", "ShopVault"),
            ("tenant_id", "contoso.example"),
            ("client_id", "app"),
            ("client_secret", "made-up"),
        ],
    );
    assert_eq!(
        resolved(&stores_at(&base), &using("secret://store/shop-key"), &azure).unwrap(),
        "azure-made-up"
    );
    let sent = asked.lock().unwrap().clone();
    assert_eq!(sent[0].target, "/login/contoso.example/oauth2/v2.0/token");
    assert!(
        sent[0].body.contains("grant_type=client_credentials")
            && sent[0]
                .body
                .contains("scope=https%3A%2F%2Fvault.azure.net%2F.default")
    );
    assert_eq!(sent[1].target, "/kv/shopvault/secrets/shop-key/?api-version=7.4");
    assert_eq!(sent[1].headers["authorization"], "Bearer entra-made-up");
    let bad = resolved(&stores_at(&base), &using("secret://store/a_b"), &azure).unwrap_err();
    assert!(bad.contains("letters, digits and '-'"), "{bad}");
}

#[test]
fn google_secret_manager_is_read_with_the_service_accounts_signed_assertion() {
    let (base, asked) = stand_in(Arc::new(|r: &Asked| {
        if r.target == "/token" {
            (200, json!({ "access_token": "google-made-up" }).to_string())
        } else {
            (
                200,
                json!({ "payload": { "data": "Z29vZ2xlLXNlY3JldA==" } }).to_string(),
            )
        }
    }));
    let stores = stores_at(&base);
    let key = json!({
        "type": "service_account", "project_id": "shop-123", "client_email": "reader@shop-123.example",
        "private_key": include_str!("../../../openduct-flow/tests/fixtures/standin-service-account.pem"),
        "token_uri": format!("{base}/token"),
    });
    let google = store(
        "google_secret_manager",
        &[("service_account_key", &key.to_string())],
    );
    assert_eq!(
        resolved(&stores, &using("secret://store/stripe/3"), &google).unwrap(),
        "google-secret"
    );
    let sent = asked.lock().unwrap().clone();
    assert!(
        sent[0]
            .body
            .starts_with("grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer&assertion=")
    );
    let assertion = sent[0].body.split("assertion=").nth(1).unwrap();
    let claims: Value = serde_json::from_slice(
        &base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(assertion.split('.').nth(1).unwrap())
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        (claims["iss"].as_str(), claims["aud"].as_str()),
        (
            Some("reader@shop-123.example"),
            Some(format!("{base}/token").as_str())
        )
    );
    assert_eq!(
        sent[1].target,
        "/google/v1/projects/shop-123/secrets/stripe/versions/3:access"
    );
    // A key file that would send the assertion elsewhere is refused.
    let mut elsewhere = key.clone();
    elsewhere["token_uri"] = json!("https://tokens.example/token");
    let other = store(
        "google_secret_manager",
        &[("service_account_key", &elsewhere.to_string())],
    );
    assert!(
        resolved(&stores, &using("secret://store/stripe"), &other)
            .unwrap_err()
            .contains("not Google's")
    );
}

#[test]
fn hashicorp_vault_is_read_with_a_token_or_an_approle_and_its_namespace() {
    let (base, asked) = stand_in(Arc::new(|r: &Asked| {
        if r.target == "/v1/auth/approle/login" {
            (
                200,
                json!({ "auth": { "client_token": "approle-made-up" } }).to_string(),
            )
        } else if r.target == "/v1/kv/data/shop/api%20keys" {
            (
                200,
                json!({ "data": { "data": { "token": "vault-made-up", "user": "shop" } } }).to_string(),
            )
        } else {
            (
                403,
                json!({ "errors": ["permission denied for vault-made-up"] }).to_string(),
            )
        }
    }));
    let stores = stores_at(&base);
    let by_token = store(
        "hashicorp_vault",
        &[
            ("address", &base),
            ("token", "hvs.made-up"),
            ("mount", "kv"),
            ("namespace", "team"),
        ],
    );
    assert_eq!(
        resolved(&stores, &using("secret://store/shop/api keys#token"), &by_token).unwrap(),
        "vault-made-up"
    );
    let sent = asked.lock().unwrap()[0].clone();
    assert_eq!(
        (
            sent.headers["x-vault-token"].as_str(),
            sent.headers["x-vault-namespace"].as_str()
        ),
        ("hvs.made-up", "team")
    );
    // Two keys and none named: which one is asked, by its name only.
    let which = resolved(&stores, &using("secret://store/shop/api keys"), &by_token).unwrap_err();
    assert!(
        which.contains("token, user") && !which.contains("vault-made-up"),
        "{which}"
    );
    let by_role = store(
        "hashicorp_vault",
        &[
            ("address", &base),
            ("role_id", "r"),
            ("secret_id", "s"),
            ("mount", "kv"),
        ],
    );
    assert_eq!(
        resolved(&stores, &using("secret://store/shop/api keys#user"), &by_role).unwrap(),
        "shop"
    );
    assert_eq!(
        asked.lock().unwrap().last().unwrap().headers["x-vault-token"],
        "approle-made-up"
    );
    // Refused: said by its status, never with what the store answered.
    let refused = resolved(&stores, &using("secret://store/other#token"), &by_token).unwrap_err();
    assert!(
        refused.contains("HashiCorp Vault answered 403") && !refused.contains("made-up"),
        "{refused}"
    );
    let escaping = store(
        "hashicorp_vault",
        &[("address", &base), ("token", "t"), ("mount", "../sys")],
    );
    assert!(resolved(&stores, &using("secret://store/a#token"), &escaping).is_err());
}

#[test]
fn onepassword_connect_finds_vault_and_item_by_name_and_reads_a_field() {
    let vault_id = "abcdefghijklmnopqrstuvwxy1";
    let item_id = "abcdefghijklmnopqrstuvwxy2";
    let (base, asked) =
        stand_in(Arc::new(move |r: &Asked| {
            if r.target.starts_with("/v1/vaults?filter=") {
                (200, json!([{ "id": vault_id }]).to_string())
            } else if r
                .target
                .starts_with(&format!("/v1/vaults/{vault_id}/items?filter="))
            {
                (200, json!([{ "id": item_id }]).to_string())
            } else {
                (200, json!({ "fields": [
                { "id": "username", "label": "username", "value": "shop" },
                { "id": "password", "label": "password", "purpose": "PASSWORD", "value": "op-made-up" },
                { "id": "k1", "label": "API key", "value": "op-key" }
            ]}).to_string())
            }
        }));
    let stores = stores_at(&base);
    let op = store(
        "onepassword_connect",
        &[("address", &base), ("token", "connect-made-up")],
    );
    assert_eq!(
        resolved(&stores, &using("secret://store/Payments/Stripe"), &op).unwrap(),
        "op-made-up"
    );
    assert_eq!(
        resolved(&stores, &using("secret://store/Payments/Stripe#API key"), &op).unwrap(),
        "op-key"
    );
    let sent = asked.lock().unwrap().clone();
    assert_eq!(sent[0].target, "/v1/vaults?filter=name+eq+%22Payments%22");
    assert_eq!(sent[0].headers["authorization"], "Bearer connect-made-up");
    assert_eq!(sent[2].target, format!("/v1/vaults/{vault_id}/items/{item_id}"));
    assert!(resolved(&stores, &using("secret://store/Payments/a/b"), &op).is_err());
}

#[test]
fn infisical_signs_in_as_the_machine_identity_and_reads_from_a_folder() {
    let (base, asked) = stand_in(Arc::new(|r: &Asked| {
        if r.target == "/api/v1/auth/universal-auth/login" {
            (200, json!({ "accessToken": "inf-token-made-up" }).to_string())
        } else {
            (
                200,
                json!({ "secret": { "secretValue": "inf-made-up" } }).to_string(),
            )
        }
    }));
    let inf = store(
        "infisical",
        &[
            ("address", &base),
            ("client_id", "id"),
            ("client_secret", "made-up"),
            ("project_id", "p-1"),
            ("environment", "prod"),
        ],
    );
    assert_eq!(
        resolved(
            &stores_at(&base),
            &using("secret://store/payments/STRIPE_KEY"),
            &inf
        )
        .unwrap(),
        "inf-made-up"
    );
    let sent = asked.lock().unwrap().clone();
    assert_eq!(
        serde_json::from_str::<Value>(&sent[0].body).unwrap(),
        json!({ "clientId": "id", "clientSecret": "made-up" })
    );
    assert_eq!(
        sent[1].target,
        "/api/v3/secrets/raw/STRIPE_KEY?workspaceId=p-1&environment=prod&secretPath=%2Fpayments"
    );
    assert_eq!(sent[1].headers["authorization"], "Bearer inf-token-made-up");
}

#[test]
fn a_value_is_kept_for_a_moment_and_read_again_when_the_store_changes() {
    let (base, asked) = stand_in(Arc::new(|_| {
        (200, json!({ "data": { "data": { "token": "v" } } }).to_string())
    }));
    let stores = stores_at(&base);
    let one = store("hashicorp_vault", &[("address", &base), ("token", "a")]);
    for _ in 0..3 {
        assert_eq!(
            resolved(&stores, &using("secret://store/x#token"), &one).unwrap(),
            "v"
        );
    }
    assert_eq!(asked.lock().unwrap().len(), 1, "read once, then kept");
    let changed = store(
        "hashicorp_vault",
        &[("address", &base), ("token", "hvs.changed-made-up")],
    );
    resolved(&stores, &using("secret://store/x#token"), &changed).unwrap();
    assert_eq!(asked.lock().unwrap().len(), 2, "a store changed is read again");
    // Another workspace's run reads for itself.
    let named = |_: &str| Some(changed.clone());
    stores
        .resolve(&using("secret://store/x#token"), named, "w2", true)
        .unwrap();
    assert_eq!(asked.lock().unwrap().len(), 3);
    let keys = format!("{:?}", stores.held.lock().unwrap().keys().collect::<Vec<_>>());
    assert!(
        !keys.contains("hvs.changed-made-up"),
        "no store's secret in what the cache is keyed by"
    );
}

#[test]
fn what_is_not_a_store_or_is_too_much_is_refused() {
    let (base, _) = stand_in(Arc::new(|r: &Asked| {
        if r.target.contains("big") {
            (
                200,
                json!({ "data": { "data": { "token": "x".repeat(MOST_SECRET + 1) } } }).to_string(),
            )
        } else {
            (200, format!("\"{}\"", "y".repeat(MOST_ANSWER)))
        }
    }));
    let stores = stores_at(&base);
    let vault = store("hashicorp_vault", &[("address", &base), ("token", "t")]);
    assert!(
        resolved(&stores, &using("secret://store/big#token"), &vault)
            .unwrap_err()
            .contains("more than")
    );
    assert!(
        resolved(&stores, &using("secret://store/huge#token"), &vault)
            .unwrap_err()
            .contains("more than")
    );
    assert!(
        resolved(&stores, &using("secret://other/x"), &vault)
            .unwrap_err()
            .contains("no store called")
    );
    let not_a_store = store("bearer", &[("token", "t")]);
    assert!(
        resolved(&stores, &using("secret://store/x"), &not_a_store)
            .unwrap_err()
            .contains("not a store")
    );
    let chained = store(
        "hashicorp_vault",
        &[("address", &base), ("token", "secret://store/t")],
    );
    assert!(
        resolved(&stores, &using("secret://store/x"), &chained)
            .unwrap_err()
            .contains("itself read")
    );
    let many: BTreeMap<String, String> = (0..17)
        .map(|i| (format!("f{i}"), "secret://store/x#token".to_owned()))
        .collect();
    let many = Credential {
        kind: "header".to_owned(),
        fields: many,
    };
    assert!(
        stores
            .resolve(&many, |_| Some(vault.clone()), "w1", true)
            .unwrap_err()
            .contains("at most")
    );
    // A store on this machine's own network, where the installation does not allow it.
    let private = stores.resolve(
        &using("secret://store/x#token"),
        |_| Some(vault.clone()),
        "w1",
        false,
    );
    assert!(private.is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_run_on_the_studios_runtime_reads_a_store_without_awaiting() {
    let (base, _) = stand_in(Arc::new(|_| {
        (200, json!({ "data": { "data": { "token": "rt" } } }).to_string())
    }));
    let stores = stores_at(&base);
    let vault = store("hashicorp_vault", &[("address", &base), ("token", "t")]);
    assert_eq!(
        resolved(&stores, &using("secret://store/x#token"), &vault).unwrap(),
        "rt"
    );
}
