// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! ID tokens made here with keys made for these tests, one that passes and one for every reason a token is refused;
//! and a whole sign-in against the provider of `stand_in.rs`: the code traded with the client's secret and the PKCE
//! verifier, the provider's keys read again when it rotates them, the userinfo asked when the token leaves a claim
//! out, and each wrong answer refused.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use jsonwebtoken::{Algorithm, EncodingKey, Header};
use serde_json::json;

use super::*;
use crate::sign_in::stand_in::{CLIENT_ID, CLIENT_SECRET, Provider, Wrong};
use crate::sign_in::token::read_keys;

const ISSUER: &str = "https://login.example.com";
const NONCE: &str = "n-0S6_WzA2Mj";
const FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../openduct-flow/tests/fixtures/jwt/"
);

struct Signer {
    key: EncodingKey,
    alg: Algorithm,
    jwk: Jwk,
}

fn signer(file: &str, alg: Algorithm, kid: &str) -> Signer {
    let pem = std::fs::read(format!("{FIXTURES}{file}")).unwrap();
    let key = match alg {
        Algorithm::ES256 => EncodingKey::from_ec_pem(&pem).unwrap(),
        _ => EncodingKey::from_rsa_pem(&pem).unwrap(),
    };
    let mut jwk = Jwk::from_encoding_key(&key, alg).unwrap();
    jwk.common.key_id = Some(kid.to_owned());
    Signer { key, alg, jwk }
}

fn now_s() -> u64 {
    crate::model::now()
}

fn claims() -> Value {
    let t = now_s();
    json!({
        "iss": ISSUER, "aud": CLIENT_ID, "sub": "user-7", "iat": t, "exp": t + 300, "nonce": NONCE,
        "email": "ann@example.com", "email_verified": true, "name": "Ann Lee", "groups": ["Engineering"],
    })
}

fn token(s: &Signer, claims: &Value, kid: Option<&str>) -> String {
    let mut header = Header::new(s.alg);
    header.kid = kid.map(str::to_owned);
    jsonwebtoken::encode(&header, claims, &s.key).unwrap()
}

fn expect() -> Expect<'static> {
    Expect {
        issuer: Some(ISSUER),
        client_id: CLIENT_ID,
        nonce: NONCE,
        now: now_s(),
    }
}

#[test]
fn an_id_token_of_the_provider_passes() {
    for (file, alg) in [("rsa.pem", Algorithm::RS256), ("ec.pem", Algorithm::ES256)] {
        let s = signer(file, alg, "k1");
        let got = check_id_token(
            &token(&s, &claims(), Some("k1")),
            std::slice::from_ref(&s.jwk),
            &expect(),
        )
        .unwrap();
        assert_eq!(got["sub"], "user-7", "{alg:?}");
        // A token naming no key, where the provider has one.
        assert!(
            check_id_token(
                &token(&s, &claims(), None),
                std::slice::from_ref(&s.jwk),
                &expect()
            )
            .is_ok()
        );
    }
}

#[test]
fn every_wrong_id_token_is_refused() {
    let s = signer("rsa.pem", Algorithm::RS256, "k1");
    let keys = [s.jwk.clone()];
    let t = now_s();
    let with = |change: Value| {
        let mut c = claims();
        for (k, v) in change.as_object().unwrap() {
            if v.is_null() {
                c.as_object_mut().unwrap().remove(k);
            } else {
                c[k] = v.clone();
            }
        }
        token(&s, &c, Some("k1"))
    };
    for (token, says) in [
        (with(json!({ "aud": "someone-else" })), "another audience"),
        (
            with(json!({ "iss": "https://evil.example.com" })),
            "issued by someone else",
        ),
        (with(json!({ "exp": t - 3600, "iat": t - 7200 })), "expired"),
        (with(json!({ "nbf": t + 3600 })), "not valid yet"),
        (with(json!({ "iat": t - 3600 })), "too long ago"),
        (with(json!({ "iat": t + 3600 })), "in the future"),
        (with(json!({ "nonce": "another" })), "nonce"),
        (with(json!({ "nonce": null })), "nonce"),
        (with(json!({ "iat": null })), "no iat"),
        (with(json!({ "sub": null })), "no sub"),
        (with(json!({ "azp": "someone-else" })), "(azp)"),
        (
            with(json!({ "aud": [CLIENT_ID, "another-api"] })),
            "names none as its own",
        ),
    ] {
        let why = check_id_token(&token, &keys, &expect()).unwrap_err().to_string();
        assert!(why.contains(says), "wanted {says:?}: {why}");
    }
    // Several audiences, this client the authorized party: taken.
    assert!(
        check_id_token(
            &with(json!({ "aud": [CLIENT_ID, "api"], "azp": CLIENT_ID })),
            &keys,
            &expect()
        )
        .is_ok()
    );
    // Signed by another key under the same name.
    let other = signer("ec.pem", Algorithm::ES256, "k1");
    let forged = token(&other, &claims(), Some("k1"));
    assert!(check_id_token(&forged, &keys, &expect()).is_err());
    // A key the set does not hold: read the set again.
    assert_eq!(
        check_id_token(&token(&s, &claims(), Some("k9")), &keys, &expect()),
        Err(Checked::UnknownKey)
    );
    // HMAC with the client's secret, and no signature at all: never taken.
    let hmac = jsonwebtoken::encode(
        &Header::new(Algorithm::HS256),
        &claims(),
        &EncodingKey::from_secret(b"secret").unwrap(),
    )
    .unwrap();
    assert!(
        check_id_token(&hmac, &keys, &expect())
            .unwrap_err()
            .to_string()
            .contains("not taken")
    );
    let b64 = |v: &Value| B64.encode(v.to_string());
    let none = format!("{}.{}.", b64(&json!({ "alg": "none" })), b64(&claims()));
    assert!(check_id_token(&none, &keys, &expect()).is_err());
    let changed = {
        let t = token(&s, &claims(), Some("k1"));
        let parts: Vec<&str> = t.split('.').collect();
        let mut c = claims();
        c["sub"] = json!("admin");
        format!("{}.{}.{}", parts[0], b64(&c), parts[2])
    };
    assert!(
        check_id_token(&changed, &keys, &expect())
            .unwrap_err()
            .to_string()
            .contains("not the provider's")
    );
}

#[test]
fn a_key_set_gives_signing_keys_alone() {
    let s = signer("rsa.pem", Algorithm::RS256, "k1");
    let mut sig = serde_json::to_value(&s.jwk).unwrap();
    sig["use"] = json!("sig");
    let mut enc = serde_json::to_value(&s.jwk).unwrap();
    enc["use"] = json!("enc");
    enc["kid"] = json!("k2");
    let set =
        json!({ "keys": [sig, enc, { "kty": "oct", "k": "c2VjcmV0", "kid": "k3" }, { "kty": "unknown" }] });
    let keys = read_keys(&set);
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0].common.key_id.as_deref(), Some("k1"));
}

fn base() -> Base {
    Base {
        url: "http://localhost:5480".to_owned(),
    }
}

fn provider_settings(dir: &std::path::Path, issuer: &str, extra: Value) -> Value {
    let secret = dir.join("secret");
    std::fs::write(&secret, CLIENT_SECRET).unwrap();
    let mut v =
        json!({ "issuer": issuer, "client_id": CLIENT_ID, "client_secret_file": secret.to_str().unwrap() });
    for (k, x) in extra.as_object().unwrap() {
        v[k] = x.clone();
    }
    v
}

#[test]
fn wrong_settings_say_what_to_fix() {
    let dir = tempfile::tempdir().unwrap();
    for (extra, says) in [
        (json!({ "issuer": "http://login.example.com" }), "https://"),
        (
            json!({ "client_auth": "post", "client_secret_file": null }),
            "need client_secret_file",
        ),
        (json!({ "client_auth": "jwt" }), "basic, post or none"),
        (json!({ "scopes": ["email"] }), "openid"),
        (json!({ "tenant": "x" }), "write entra:"),
        (
            json!({ "client_secret_file": "/nonexistent/s" }),
            "client_secret_file /nonexistent/s: cannot read it",
        ),
    ] {
        let mut v = provider_settings(dir.path(), ISSUER, json!({}));
        for (k, x) in extra.as_object().unwrap() {
            if x.is_null() {
                v.as_object_mut().unwrap().remove(k);
            } else {
                v[k] = x.clone();
            }
        }
        let why = Oidc::read(&v, "kc", &base(), false).unwrap_err();
        assert!(why.contains(says), "{extra}: {why}");
    }
    let entra =
        json!({ "client_id": "c", "issuer": ISSUER, "tenant": "72f988bf-86f1-41af-91ab-2d7cd011db47" });
    assert!(
        Oidc::read(&entra, "ms", &base(), true)
            .unwrap_err()
            .contains("its tenant says it")
    );
    let o = Oidc::read(
        &provider_settings(dir.path(), ISSUER, json!({})),
        "kc",
        &base(),
        false,
    )
    .unwrap();
    assert_eq!(o.redirect, "http://localhost:5480/sso/kc/callback");
    // What discovery says must be the provider's own.
    let doc = |issuer: &str, token: &str| {
        json!({ "issuer": issuer, "authorization_endpoint": format!("{ISSUER}/auth"), "token_endpoint": token,
                "jwks_uri": format!("{ISSUER}/keys") })
    };
    assert!(o.read_discovery(&doc(ISSUER, &format!("{ISSUER}/token"))).is_ok());
    assert!(
        o.read_discovery(&doc("https://evil.example.com", &format!("{ISSUER}/token")))
            .unwrap_err()
            .contains("says its issuer")
    );
    assert!(
        o.read_discovery(&doc(ISSUER, "http://login.example.com/token"))
            .unwrap_err()
            .contains("https://")
    );
}

fn person() -> Value {
    json!({ "sub": "user-7", "email": "Ann@Example.com", "email_verified": true, "name": "Ann Lee",
            "groups": ["Engineering", "Staff"] })
}

async fn sign_in(o: &Oidc, provider: &Provider, person: Value) -> Result<Identity, Refused> {
    let (url, pending) = o.start("kc").await.unwrap();
    let back = provider.authorize(&url, person);
    let query = back.split_once('?').unwrap().1;
    let params: std::collections::HashMap<String, String> = url::form_urlencoded::parse(query.as_bytes())
        .into_owned()
        .collect();
    assert_eq!(params["state"], pending.state);
    o.finish(&pending, &params["code"]).await
}

#[tokio::test]
async fn a_whole_sign_in_against_a_provider() {
    let provider = Provider::start().await;
    let dir = tempfile::tempdir().unwrap();
    let o = Oidc::read(
        &provider_settings(dir.path(), &provider.issuer, json!({})),
        "kc",
        &base(),
        false,
    )
    .unwrap();
    let person_is = sign_in(&o, &provider, person()).await.unwrap();
    assert_eq!(person_is.subject, "user-7");
    assert_eq!(
        (person_is.email.as_str(), person_is.email_trusted),
        ("ann@example.com", true)
    );
    assert_eq!(
        person_is.groups,
        Groups::Known(vec!["engineering".to_owned(), "staff".to_owned()])
    );
    assert!(
        !provider.log().contains(&"userinfo".to_owned()),
        "the token said it all"
    );

    // Each wrong answer is refused.
    for wrong in [
        Wrong::Audience,
        Wrong::Issuer,
        Wrong::Expired,
        Wrong::Nonce,
        Wrong::UnlistedKey,
        Wrong::Hmac,
        Wrong::Refuses,
    ] {
        provider.wrong(wrong);
        let why = sign_in(&o, &provider, person()).await.unwrap_err();
        assert!(!why.words.is_empty(), "{wrong:?}");
        assert!(!why.detail.contains(CLIENT_SECRET), "{why:?}");
    }

    // The provider rotates its key: the set is read again, once.
    let reads = |p: &Provider| p.log().iter().filter(|l| *l == "jwks").count();
    let before = reads(&provider);
    provider.rotate("k2");
    assert!(sign_in(&o, &provider, person()).await.is_ok());
    assert_eq!(reads(&provider), before + 1);

    // The address and the name only in the userinfo: asked for them, its sub matched to the token's.
    provider.userinfo_only(&["email", "email_verified", "name", "groups"]);
    let from_userinfo = sign_in(&o, &provider, person()).await.unwrap();
    assert_eq!(from_userinfo.email, "ann@example.com");
    assert!(provider.log().contains(&"userinfo".to_owned()));

    // Where a person is sent to sign out there too.
    let out = o.sign_out().await.unwrap();
    assert!(
        out.starts_with(&format!("{}/logout?client_id={CLIENT_ID}", provider.issuer)),
        "{out}"
    );
    assert!(out.contains("post_logout_redirect_uri=http%3A%2F%2Flocalhost%3A5480%2F"));
}

#[tokio::test]
async fn an_address_the_provider_does_not_vouch_for_is_marked_so() {
    let provider = Provider::start().await;
    let dir = tempfile::tempdir().unwrap();
    let o = Oidc::read(
        &provider_settings(dir.path(), &provider.issuer, json!({})),
        "kc",
        &base(),
        false,
    )
    .unwrap();
    let mut unverified = person();
    unverified["email_verified"] = json!(false);
    assert!(
        !sign_in(&o, &provider, unverified.clone())
            .await
            .unwrap()
            .email_trusted
    );
    let trusting = Oidc::read(
        &provider_settings(dir.path(), &provider.issuer, json!({ "trust_email": true })),
        "kc",
        &base(),
        false,
    )
    .unwrap();
    assert!(
        sign_in(&trusting, &provider, unverified)
            .await
            .unwrap()
            .email_trusted
    );
}
