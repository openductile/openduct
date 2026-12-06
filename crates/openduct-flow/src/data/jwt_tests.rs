// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! JWTs signed and checked: against tokens another implementation made (OpenSSL signed the RS256, ES256 and EdDSA
//! ones in `tests/fixtures/jwt`, with keys made for these tests), round trips with every algorithm, and every reason a
//! token is not taken.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{Map, Value as Json, json};

use super::*;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/jwt/");

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!("{FIXTURES}{name}")).unwrap()
}

fn key(fields: &[(&str, &str)]) -> Credential {
    Credential {
        kind: "jwt".to_owned(),
        fields: fields
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect::<BTreeMap<_, _>>(),
    }
}

fn openssl_token(name: &str) -> String {
    let all: Json = serde_json::from_str(&fixture("tokens.json")).unwrap();
    all[name].as_str().unwrap().to_owned()
}

fn as_json(v: &Value) -> Json {
    serde_json::from_str(&v.to_json()).unwrap()
}

fn check(token: &str, credential: &Credential, alg: Algorithm, expected: &Expected) -> Json {
    as_json(&verify(token, credential, alg, expected).unwrap().0)
}

fn claims(j: Json) -> Map<String, Json> {
    j.as_object().unwrap().clone()
}

#[test]
fn hs256_signs_as_another_implementation_does() {
    let secret = key(&[("secret", "made-up-secret")]);
    let (made, note) = sign(
        &secret,
        Algorithm::Hs256,
        &Map::new(),
        claims(json!({"sub": "user-7", "iat": 1_700_000_000})),
        None,
    )
    .unwrap();
    assert!(note.is_none());
    assert_eq!(
        as_json(&made)["token"],
        "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJ1c2VyLTciLCJpYXQiOjE3MDAwMDAwMDB9.\
         LhCqDrsEcTy6ssDoc1KFsNc-KXMxGTha8Ubiskkcdac"
    );
    let checked = check(
        as_json(&made)["token"].as_str().unwrap(),
        &secret,
        Algorithm::Hs256,
        &Expected::default(),
    );
    assert_eq!(checked["valid"], true);
    assert_eq!(checked["claims"]["sub"], "user-7");
}

#[test]
fn tokens_openssl_signed_are_taken_with_the_public_key_or_the_private_one() {
    let plain = Expected {
        issuer: Some("https://issuer.example".to_owned()),
        audience: Some("openduct".to_owned()),
        leeway: Duration::from_secs(60),
    };
    for (name, alg, private, public) in [
        ("rs256", Algorithm::Rs256, "rsa.pem", "rsa.pub.pem"),
        ("es256", Algorithm::Es256, "ec.pem", "ec.pub.pem"),
        ("eddsa", Algorithm::EdDsa, "ed.pem", "ed.pub.pem"),
    ] {
        let token = openssl_token(name);
        let by_public = check(&token, &key(&[("public_key", &fixture(public))]), alg, &plain);
        assert_eq!(by_public["valid"], true, "{name}: {by_public}");
        assert_eq!(by_public["claims"]["sub"], "user-7");
        let by_private = check(&token, &key(&[("private_key", &fixture(private))]), alg, &plain);
        assert_eq!(by_private["valid"], true, "{name}: {by_private}");
        // One character inside the signature changed.
        let at = token.len() - 10;
        let was = &token[at..=at];
        let tampered = format!(
            "{}{}{}",
            &token[..at],
            if was == "A" { "B" } else { "A" },
            &token[at + 1..]
        );
        let refused = check(&tampered, &key(&[("public_key", &fixture(public))]), alg, &plain);
        assert_eq!(refused["valid"], false, "{name}");
        assert_eq!(refused["reason"], "its signature does not match the key");
    }
    let other = check(
        &openssl_token("rs256"),
        &key(&[("public_key", &fixture("rsa.pub.pem"))]),
        Algorithm::Rs384,
        &plain,
    );
    assert_eq!(other["reason"], "it is signed with RS256, not RS384");
    // A key of another kind than the algorithm's is the credential's mistake: the step fails.
    let wrong = verify(
        &openssl_token("rs256"),
        &key(&[("private_key", &fixture("ec.pem"))]),
        Algorithm::Rs256,
        &plain,
    )
    .unwrap_err();
    assert!(wrong.contains("not a key for RS256"), "{wrong}");
}

#[test]
fn every_algorithm_signs_a_token_it_then_takes() {
    let rsa = key(&[("private_key", &fixture("rsa.pem"))]);
    let ec = key(&[("private_key", &fixture("ec.pem"))]);
    let ed = key(&[("private_key", &fixture("ed.pem"))]);
    let secret = key(&[("secret", "another-made-up-secret")]);
    for (alg, credential) in [
        (Algorithm::Hs256, &secret),
        (Algorithm::Hs384, &secret),
        (Algorithm::Hs512, &secret),
        (Algorithm::Rs256, &rsa),
        (Algorithm::Rs384, &rsa),
        (Algorithm::Rs512, &rsa),
        (Algorithm::Ps256, &rsa),
        (Algorithm::Ps384, &rsa),
        (Algorithm::Ps512, &rsa),
        (Algorithm::Es256, &ec),
        (Algorithm::EdDsa, &ed),
    ] {
        let mut header = Map::new();
        header.insert("kid".to_owned(), json!("key-1"));
        let (made, _) = sign(
            credential,
            alg,
            &header,
            claims(json!({"sub": "user-7"})),
            Some(Duration::from_secs(600)),
        )
        .unwrap();
        let made = as_json(&made);
        assert_eq!(made["header"]["alg"], alg.name());
        assert_eq!(made["header"]["kid"], "key-1");
        assert!(made["claims"]["exp"].as_i64().unwrap() > made["claims"]["iat"].as_i64().unwrap());
        let checked = check(
            made["token"].as_str().unwrap(),
            credential,
            alg,
            &Expected::default(),
        );
        assert_eq!(checked["valid"], true, "{}: {checked}", alg.name());
    }
    // ES384 needs a P-384 key: a P-256 one is refused, plainly.
    let refused = sign(&ec, Algorithm::Es384, &Map::new(), Map::new(), None).unwrap_err();
    assert!(refused.contains("not a key for ES384"), "{refused}");
    let no_alg = sign(
        &secret,
        Algorithm::Hs256,
        &claims(json!({"alg": "none"})),
        Map::new(),
        None,
    )
    .unwrap_err();
    assert!(no_alg.contains("header.alg"), "{no_alg}");
}

#[test]
fn a_token_out_of_its_time_or_for_another_is_not_taken() {
    let secret = key(&[("secret", "made-up-secret")]);
    let now = Utc::now().timestamp();
    let made = |c: Json| {
        as_json(
            &sign(&secret, Algorithm::Hs256, &Map::new(), claims(c), None)
                .unwrap()
                .0,
        )["token"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let plain = Expected {
        leeway: Duration::from_secs(60),
        ..Expected::default()
    };
    let reason = |token: &str, expected: &Expected| {
        check(token, &secret, Algorithm::Hs256, expected)["reason"].clone()
    };
    assert_eq!(reason(&made(json!({"exp": now - 600})), &plain), "it has expired");
    assert_eq!(
        reason(&made(json!({"nbf": now + 600})), &plain),
        "it is not valid yet"
    );
    assert_eq!(
        reason(&made(json!({"exp": "tomorrow"})), &plain),
        "its exp is not a time in seconds"
    );
    // Within the leeway, and a time with a fraction.
    assert_eq!(
        check(&made(json!({"exp": now - 30})), &secret, Algorithm::Hs256, &plain)["valid"],
        true
    );
    assert_eq!(
        check(
            &made(json!({"exp": 4_102_444_800.5})),
            &secret,
            Algorithm::Hs256,
            &plain
        )["valid"],
        true
    );
    let for_us = Expected {
        issuer: Some("https://issuer.example".to_owned()),
        audience: Some("openduct".to_owned()),
        leeway: Duration::from_secs(60),
    };
    let token = made(json!({"iss": "https://issuer.example", "aud": ["billing", "openduct"]}));
    assert_eq!(check(&token, &secret, Algorithm::Hs256, &for_us)["valid"], true);
    let elsewhere = made(json!({"iss": "https://other.example", "aud": "openduct"}));
    assert_eq!(
        reason(&elsewhere, &for_us),
        "its issuer is not https://issuer.example"
    );
    let not_ours = made(json!({"iss": "https://issuer.example", "aud": "billing"}));
    assert_eq!(reason(&not_ours, &for_us), "its audience is not openduct");
    // Another key's signature.
    let other = key(&[("secret", "not-the-secret")]);
    assert_eq!(
        check(&made(json!({})), &other, Algorithm::Hs256, &plain)["valid"],
        false
    );
}

#[test]
fn what_is_not_a_token_is_said_and_none_is_never_taken() {
    let secret = key(&[("secret", "made-up-secret")]);
    let plain = Expected::default();
    let not = check("hello", &secret, Algorithm::Hs256, &plain);
    assert_eq!(
        not,
        json!({"valid": false, "reason": "not a JWT: three parts, separated by dots"})
    );
    let bad = check("a.b.c", &secret, Algorithm::Hs256, &plain);
    assert_eq!(bad["reason"], "not a JWT: its header is not Base64url");
    // An unsigned token, "alg": "none", as an attacker writes it.
    let none = format!(
        "{}.{}.",
        B64URL.encode(r#"{"alg":"none","typ":"JWT"}"#),
        B64URL.encode(r#"{"sub":"admin"}"#)
    );
    assert_eq!(
        check(&none, &secret, Algorithm::Hs256, &plain)["reason"],
        "it is signed with none, not HS256"
    );
    // A header from the Authorization header, its Bearer before it.
    let (made, _) = sign(
        &secret,
        Algorithm::Hs256,
        &Map::new(),
        claims(json!({"sub": "u"})),
        None,
    )
    .unwrap();
    let bearer = format!("Bearer {}", as_json(&made)["token"].as_str().unwrap());
    assert_eq!(check(&bearer, &secret, Algorithm::Hs256, &plain)["valid"], true);
    assert_eq!(as_json(&decode(&bearer).unwrap())["claims"]["sub"], "u");
    let long = "a".repeat(MAX_TOKEN + 1);
    assert!(
        check(&long, &secret, Algorithm::Hs256, &plain)["reason"]
            .as_str()
            .unwrap()
            .contains("16 KiB")
    );
    assert!(decode("x.y").unwrap_err().contains("three parts"));
}

#[test]
fn a_test_run_s_stand_in_key_says_so() {
    let masked = key(&[("secret", MASK)]);
    let (made, note) = sign(
        &masked,
        Algorithm::Hs256,
        &Map::new(),
        claims(json!({"sub": "u"})),
        None,
    )
    .unwrap();
    assert_eq!(
        note.as_deref(),
        Some("a stand-in signature: a test run reads no secret")
    );
    let token = as_json(&made)["token"].as_str().unwrap().to_owned();
    let (checked, note) = verify(&token, &masked, Algorithm::Hs256, &Expected::default()).unwrap();
    assert_eq!(as_json(&checked)["valid"], Json::Null);
    assert_eq!(as_json(&checked)["claims"]["sub"], "u");
    assert_eq!(note.as_deref(), Some("not checked: a test run reads no secret"));
    // A public key is no secret: a test run checks with it.
    let public = key(&[("public_key", &fixture("rsa.pub.pem")), ("private_key", MASK)]);
    let (checked, note) = verify(
        &openssl_token("rs256"),
        &public,
        Algorithm::Rs256,
        &Expected::default(),
    )
    .unwrap();
    assert_eq!(as_json(&checked)["valid"], true);
    assert!(note.is_none());
    let missing = sign(&key(&[]), Algorithm::Hs256, &Map::new(), Map::new(), None).unwrap_err();
    assert!(missing.contains("no secret"), "{missing}");
    let garbled = key(&[(
        "public_key",
        "-----BEGIN PUBLIC KEY-----\nAAAA\n-----END PUBLIC KEY-----\n",
    )]);
    let refused = verify(
        &openssl_token("rs256"),
        &garbled,
        Algorithm::Rs256,
        &Expected::default(),
    )
    .unwrap_err();
    assert_eq!(refused, "public_key: not a public key");
    // A credential a test run has not got yet: a stand-in too, for every algorithm.
    let not_added = Credential {
        kind: "test".to_owned(),
        fields: BTreeMap::new(),
    };
    let (made, note) = sign(
        &not_added,
        Algorithm::Rs256,
        &Map::new(),
        claims(json!({"sub": "u"})),
        None,
    )
    .unwrap();
    assert!(note.is_some());
    assert_eq!(
        as_json(&decode(as_json(&made)["token"].as_str().unwrap()).unwrap())["header"]["alg"],
        "RS256"
    );
}
