// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A token a sign-in signs itself: with a shared secret, with an RSA or a P-256 key, and traded for an access
//! token. Each is checked as its reader would check it - the signature against the key, the claims and their times.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD as B64URL};
use openduct_expr::Value;
use ring::signature::{self, KeyPair as _};
use serde_json::{Value as Json, json};

use super::AppDef;
use super::engine::credential_value;
use crate::apps::{Credential, MASK};

/// The repository's stand-in RSA key (PKCS #8).
const STAND_IN_KEY: &str = include_str!("../../tests/fixtures/standin-service-account.pem");
const NOW: u64 = 1_800_000_000;

const APP: &str = r#"
app: press_test
name: Press
hosts: ["*.press.example", "tokens.press.example"]
base_url: "https://{{ credential.site }}.press.example/admin"
sign_in:
  - id: press_test
    label: An admin key
    fields:
      - { name: site, label: The site }
      - { name: admin_key, label: "The admin key (id:secret)", secret: true }
    jwt:
      algorithm: HS256
      key: "{{ credential.admin_key.split(':')[1] }}"
      key_encoding: hex
      header: { kid: "{{ credential.admin_key.split(':')[0] }}" }
      claims: { aud: /admin/ }
    headers: { Authorization: "Press {{ credential.jwt }}" }
  - id: press_test_key
    label: A private key
    fields:
      - { name: site, label: The site }
      - { name: application, label: The application's id }
      - { name: private_key, label: The private key (PEM), secret: true }
    jwt:
      algorithm: RS256
      key: "{{ credential.private_key }}"
      claims: { application_id: "{{ credential.application }}" }
      lasts: 15m
      jti: true
    headers: { Authorization: "Bearer {{ credential.jwt }}" }
  - id: press_test_account
    label: A service account
    fields:
      - { name: site, label: The site }
      - { name: client_email, label: The account's address }
      - { name: private_key, label: The private key (PEM), secret: true }
    jwt:
      algorithm: RS256
      key: "{{ credential.private_key }}"
      claims:
        iss: "{{ credential.client_email }}"
        scope: "https://press.example/auth/posts"
        aud: "https://tokens.press.example/token"
      lasts: 1h
    oauth2: { grant: jwt_bearer, token: "https://tokens.press.example/token" }
    headers: { Authorization: "Bearer {{ credential.access_token }}" }
actions:
  posts: { label: Posts, method: GET, path: /posts }
"#;

fn credential(kind: &str, fields: &[(&str, &str)]) -> Credential {
    Credential {
        kind: kind.to_owned(),
        fields: fields
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
    }
}

/// A token's header, claims, what was signed and its signature.
fn parts(token: &str) -> (Json, Json, String, Vec<u8>) {
    let pieces: Vec<&str> = token.split('.').collect();
    assert_eq!(pieces.len(), 3, "{token}");
    let read = |p: &str| serde_json::from_slice::<Json>(&B64URL.decode(p).unwrap()).unwrap();
    (
        read(pieces[0]),
        read(pieces[1]),
        format!("{}.{}", pieces[0], pieces[1]),
        B64URL.decode(pieces[2]).unwrap(),
    )
}

fn stand_in_pair() -> signature::RsaKeyPair {
    let der: String = STAND_IN_KEY.lines().filter(|l| !l.starts_with("-----")).collect();
    signature::RsaKeyPair::from_pkcs8(&STANDARD.decode(der).unwrap()).unwrap()
}

#[test]
fn a_token_signed_with_a_shared_secret_goes_on_each_request() {
    let app = AppDef::parse(APP, "press.yaml").unwrap();
    let sign_in = app.sign_in("press_test").unwrap();
    // The secret is hexadecimal: the key is the bytes it stands for.
    let c = credential(
        "press_test",
        &[
            ("site", "acme"),
            ("admin_key", "key-7:6b6579206f66207468652074657374"),
        ],
    );
    let token = sign_in
        .jwt
        .as_ref()
        .unwrap()
        .make(&credential_value(sign_in, &c), NOW)
        .unwrap();
    let (header, claims, signed, tag) = parts(&token);
    assert_eq!(header, json!({ "alg": "HS256", "typ": "JWT", "kid": "key-7" }));
    assert_eq!(claims, json!({ "aud": "/admin/", "iat": NOW, "exp": NOW + 300 }));
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, b"key of the test");
    ring::hmac::verify(&key, signed.as_bytes(), &tag).unwrap();

    // A request carries one made now, where the sign-in's own text puts it.
    let (_, posts) = app.action(Some("posts")).unwrap();
    let r = super::request(&app, posts, &c, &Value::Null, &Value::Null).unwrap();
    let sent = &r.headers.iter().find(|(k, _)| k == "authorization").unwrap().1;
    let (_, claims, signed, tag) = parts(sent.strip_prefix("Press ").unwrap());
    ring::hmac::verify(&key, signed.as_bytes(), &tag).unwrap();
    assert_eq!(
        claims["exp"].as_u64().unwrap() - claims["iat"].as_u64().unwrap(),
        300
    );
    assert!(!sent.contains("6b6579"), "the key is not in the token");

    // A test run reads no secret: nothing is signed, and the request shows where the token would go.
    let masked = credential("press_test", &[("site", "acme"), ("admin_key", MASK)]);
    let r = super::request(&app, posts, &masked, &Value::Null, &Value::Null).unwrap();
    assert!(
        r.headers
            .contains(&("authorization".to_owned(), format!("Press {MASK}")))
    );
    // A key that does not read is said, and not shown.
    for wrong in ["key-7:not hex at all", "no-colon-here"] {
        let c = credential("press_test", &[("site", "acme"), ("admin_key", wrong)]);
        let e = super::request(&app, posts, &c, &Value::Null, &Value::Null).unwrap_err();
        assert!(e.starts_with("Press: "), "{e}");
        assert!(
            !e.contains("not hex at all") && !e.contains("no-colon-here"),
            "{e}"
        );
    }
}

#[test]
fn a_token_signed_with_a_private_key_is_checked_with_its_public_key() {
    let app = AppDef::parse(APP, "press.yaml").unwrap();
    let sign_in = app.sign_in("press_test_key").unwrap();
    let jwt = sign_in.jwt.as_ref().unwrap();
    // RSA: the key as PEM, and as a key file's JSON writes its line ends.
    let pair = stand_in_pair();
    let public =
        signature::UnparsedPublicKey::new(&signature::RSA_PKCS1_2048_8192_SHA256, pair.public().as_ref());
    for pem in [STAND_IN_KEY.to_owned(), STAND_IN_KEY.trim().replace('\n', "\\n")] {
        let c = credential(
            "press_test_key",
            &[("site", "acme"), ("application", "app-9"), ("private_key", &pem)],
        );
        let token = jwt.make(&credential_value(sign_in, &c), NOW).unwrap();
        let (header, claims, signed, tag) = parts(&token);
        assert_eq!(header, json!({ "alg": "RS256", "typ": "JWT" }));
        assert_eq!(claims["application_id"], "app-9");
        assert_eq!(
            (claims["iat"].clone(), claims["exp"].clone()),
            (json!(NOW), json!(NOW + 900))
        );
        assert_eq!(claims["jti"].as_str().unwrap().len(), 32, "an id of its own");
        public.verify(signed.as_bytes(), &tag).unwrap();
    }

    // P-256: a key made here, in PKCS #8.
    let rng = ring::rand::SystemRandom::new();
    let pkcs8 =
        signature::EcdsaKeyPair::generate_pkcs8(&signature::ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
    let ec = signature::EcdsaKeyPair::from_pkcs8(
        &signature::ECDSA_P256_SHA256_FIXED_SIGNING,
        pkcs8.as_ref(),
        &rng,
    )
    .unwrap();
    // The armour in two pieces: no line of the source has a key's shape, for secret scanners to stop on.
    let pem = format!(
        concat!("-----BEGIN PRIVATE", " KEY-----\n{}\n-----END PRIVATE KEY-----\n"),
        STANDARD.encode(pkcs8.as_ref())
    );
    let es = AppDef::parse(&APP.replace("algorithm: RS256", "algorithm: ES256"), "press.yaml").unwrap();
    let sign_in = es.sign_in("press_test_key").unwrap();
    let c = credential(
        "press_test_key",
        &[("site", "acme"), ("application", "app-9"), ("private_key", &pem)],
    );
    let token = sign_in
        .jwt
        .as_ref()
        .unwrap()
        .make(&credential_value(sign_in, &c), NOW)
        .unwrap();
    let (header, _, signed, tag) = parts(&token);
    assert_eq!(header["alg"], "ES256");
    signature::UnparsedPublicKey::new(&signature::ECDSA_P256_SHA256_FIXED, ec.public_key().as_ref())
        .verify(signed.as_bytes(), &tag)
        .unwrap();
    // An RSA key is not a P-256 key, and what is not a key at all is said so - without showing it.
    for wrong in [STAND_IN_KEY, "sk_not_a_pem_key"] {
        let c = credential(
            "press_test_key",
            &[("site", "acme"), ("application", "app-9"), ("private_key", wrong)],
        );
        let e = sign_in
            .jwt
            .as_ref()
            .unwrap()
            .make(&credential_value(sign_in, &c), NOW)
            .unwrap_err();
        assert!(
            e.contains("check the credential") && !e.contains("sk_not_a_pem_key"),
            "{e}"
        );
    }
}

#[test]
fn a_signed_token_is_traded_for_an_access_token() {
    let app = AppDef::parse(APP, "press.yaml").unwrap();
    let sign_in = app.sign_in("press_test_account").unwrap();
    let c = credential(
        "press_test_account",
        &[
            ("site", "acme"),
            ("client_email", "robot@press.example"),
            ("private_key", STAND_IN_KEY),
        ],
    );
    assert!(super::oauth::wanted(sign_in, &c, false));
    let r = super::oauth::refresh(sign_in, &c, None).unwrap();
    assert_eq!(r.url, "https://tokens.press.example/token");
    let body = String::from_utf8(r.body.unwrap().1).unwrap();
    let form: Vec<(String, String)> = reqwest::Url::parse(&format!("http://form/?{body}"))
        .unwrap()
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    assert_eq!(form[0].1, "urn:ietf:params:oauth:grant-type:jwt-bearer");
    assert_eq!(
        (form.len(), form[1].0.as_str()),
        (2, "assertion"),
        "no client, no secret: {body}"
    );
    let (_, claims, signed, tag) = parts(&form[1].1);
    assert_eq!(claims["iss"], "robot@press.example");
    assert_eq!(claims["aud"], "https://tokens.press.example/token");
    assert_eq!(
        claims["exp"].as_u64().unwrap() - claims["iat"].as_u64().unwrap(),
        3600
    );
    let pair = stand_in_pair();
    signature::UnparsedPublicKey::new(&signature::RSA_PKCS1_2048_8192_SHA256, pair.public().as_ref())
        .verify(signed.as_bytes(), &tag)
        .unwrap();
    // Its requests carry the access token it was traded for, not the token it signed.
    let mut with = c.clone();
    with.fields.insert("access_token".to_owned(), "at-1".to_owned());
    let (_, posts) = app.action(Some("posts")).unwrap();
    let r = super::request(&app, posts, &with, &Value::Null, &Value::Null).unwrap();
    assert!(
        r.headers
            .contains(&("authorization".to_owned(), "Bearer at-1".to_owned()))
    );
}

#[test]
fn a_token_s_definition_is_checked_when_the_app_is_read() {
    let wrong = |from: &str, to: &str| AppDef::parse(&APP.replace(from, to), "press.yaml").unwrap_err();
    assert!(wrong("algorithm: HS256", "algorithm: none").contains("jwt.algorithm: HS256, RS256 or ES256"));
    assert!(wrong("claims: { aud: /admin/ }", "claims: { aud: /admin/, exp: 9 }").contains("jwt.claims.exp"));
    assert!(wrong("header: { kid:", "header: { alg:").contains("jwt.header.alg"));
    assert!(
        wrong(
            "key: \"{{ credential.private_key }}\"\n      claims: { application_id",
            "key: \"{{ input.key }}\"\n      claims: { application_id"
        )
        .contains("jwt.key: reads input")
    );
    assert!(wrong("lasts: 15m", "lasts: 2h").contains("jwt.lasts"));
    assert!(wrong("lasts: 15m", "key_encoding: hex").contains("a private key is PEM"));
    assert!(
        wrong(
            "      - { name: application, label: The application's id }",
            "      - { name: jwt, label: A token }"
        )
        .contains("jwt is the token the sign-in makes")
    );
    let e = wrong(
        "    jwt:\n      algorithm: RS256\n      key: \"{{ credential.private_key }}\"\n      claims:\n        iss:",
        "    unsigned:\n      claims:\n        iss:",
    );
    assert!(e.contains("unknown field") || e.contains("jwt_bearer"), "{e}");
}
