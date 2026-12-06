// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Deliveries signed the ways apps sign beside a shared secret's HMAC-SHA256: each signed here as the app would -
//! with keys made for the test, or the repository's stand-in key - and checked; then changed, and refused.

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use base64::Engine as _;
use ring::signature::KeyPair as _;
use ring::{hmac, rand, signature};
use serde_json::json;

use super::AppDef;
use super::hook::{self, Delivery, Verdict};

const APP: &str = r#"
app: sig_test
name: Sig
hosts: [api.sig.example]
base_url: https://api.sig.example
sign_in:
  - id: sig_test_key
    label: A key
    fields:
      - { name: key, label: The key, secret: true }
      - { name: signing_secret, label: The signing secret or public key, secret: true, optional: true }
    headers: { Authorization: "Bearer {{ credential.key }}" }
actions:
  ping:
    label: Ping
    method: GET
    path: /ping
triggers:
  sha512:
    label: HMAC-SHA512 with a key in hexadecimal
    webhook:
      signature: { header: x-sig, algorithm: hmac_sha512, key_encoding: hex }
      secret: signing_secret
      id: value.id
  nonce:
    label: A signature over another header and the body
    webhook:
      signature: { header: x-sig, signed: "{header:X-Nonce}:{body}" }
      secret: signing_secret
      id: value.id
  ecdsa:
    label: ECDSA over the time and the body
    webhook:
      signature: { header: x-sig, algorithm: ecdsa_p256_sha256, encoding: base64, time_header: x-time, signed: "{time}{body}" }
      secret: signing_secret
      id: value.id
  rsa:
    label: RSA with SHA-256
    webhook:
      signature: { header: signature, algorithm: rsa_sha256, encoding: base64 }
      secret: signing_secret
      id: value.id
  rsa_old:
    label: RSA with SHA-1
    webhook:
      signature: { header: signature, algorithm: rsa_sha1, encoding: base64 }
      secret: signing_secret
      id: value.id
  token:
    label: A signed token
    webhook:
      signature: { header: authorization, algorithm: jwt_hs256, prefix: "Bearer " }
      secret: signing_secret
      id: value.id
  in_body:
    label: A signature the body carries
    webhook:
      signature:
        signature_field: value.signature.signature
        signed: "{field:value.signature.timestamp}{field:value.signature.token}"
      secret: signing_secret
      id: value.id
"#;

/// The repository's stand-in RSA key, and a signature of `BUILD` made with it and SHA-1 (by `openssl dgst -sha1
/// -sign`): `ring` checks such signatures and does not make them.
const STAND_IN_KEY: &str = include_str!("../../tests/fixtures/standin-service-account.pem");
const BUILD: &str = r#"{"id":"build-7","state":"passed"}"#;
const BUILD_SHA1: &str = "I/YIpuzBJV72Iey+ZZrtlvBVjgUX1SKBK2asBzeK4dMVhlQVWjb1yfICaiyB3hxY3dfzn6V3RGYbsY078oqHiqJLxsCHqJBMI2tFvE1OjULRIoXjbu5o07pkBVtE6uWjV5XzeqM6XrIgsqgO0719xVSCu2BXAtT81SBiC7Spu1akDb66m74c1kz1E+wpnk7ZuKV+vhW5ycLEm163rXioVJox15ofxlm4bqq/FzghuK13RVku5Xu7/v+fnv0165I6N5kJvkxzkmuOgf6KP2mxh59j3OOQuKoP0ELT1j2nZtYcibyUPkF4gbiPVsHU7wTmU/zmp+6oV9xnEU6NT75S+w==";

const NOW: i64 = 1_700_000_000_000;

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn h(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

/// What `trigger` makes of a delivery: the id it runs for, or why it is refused.
fn outcome(trigger: &str, secret: &str, headers: &[(&str, &str)], body: &str) -> Result<String, String> {
    let app = AppDef::parse(APP, "sig.yaml").unwrap();
    let (_, t) = app.trigger(Some(trigger)).unwrap();
    let headers = h(headers);
    let delivery = Delivery {
        method: "POST",
        address: "https://studio.example/hooks/h",
        headers: &headers,
        query: "",
        content_type: "application/json",
        body: body.as_bytes(),
    };
    match hook::check(t, Some(secret), &json!({}), &delivery, NOW) {
        Ok(Verdict::Run(runs)) => Ok(runs[0].0.clone().unwrap_or_default()),
        Ok(other) => Err(format!("{other:?}")),
        Err(refused) => Err(format!("{} {}", refused.status, refused.reason)),
    }
}

/// One piece of DER.
fn der(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    match content.len() {
        n if n < 128 => out.push(n as u8),
        n if n < 256 => out.extend_from_slice(&[0x81, n as u8]),
        n => out.extend_from_slice(&[0x82, (n >> 8) as u8, n as u8]),
    }
    out.extend_from_slice(content);
    out
}

fn pem(label: &str, der: &[u8]) -> String {
    format!("-----BEGIN {label}-----\n{}\n-----END {label}-----\n", b64(der))
}

#[test]
fn an_hmac_sha512_with_a_key_in_hexadecimal_and_a_signature_over_another_header() {
    let body = r#"{"id":"task-1"}"#;
    let key_bytes = [0x0fu8, 0xa1, 0x33, 0x7c, 0x00, 0xff, 0x10, 0x9e];
    let sign = |key: &[u8], message: &str| {
        hex(hmac::sign(&hmac::Key::new(hmac::HMAC_SHA512, key), message.as_bytes()).as_ref())
    };
    let good = sign(&key_bytes, body);
    assert_eq!(
        outcome("sha512", &hex(&key_bytes), &[("x-sig", &good)], body).unwrap(),
        "task-1"
    );
    // Signed with the key's hexadecimal text as it stands (not what it stands for): another key, refused.
    let as_text = sign(hex(&key_bytes).as_bytes(), body);
    assert!(
        outcome("sha512", &hex(&key_bytes), &[("x-sig", &as_text)], body)
            .unwrap_err()
            .contains("does not match")
    );
    assert!(
        outcome(
            "sha512",
            &hex(&key_bytes),
            &[("x-sig", &good)],
            r#"{"id":"task-2"}"#
        )
        .unwrap_err()
        .contains("does not match")
    );
    assert!(
        outcome("sha512", "not hex!", &[("x-sig", &good)], body)
            .unwrap_err()
            .contains("not written as hexadecimal")
    );

    // Another header's value is part of what is signed: a delivery with another nonce is not the one signed.
    let sign = |message: &str| {
        hex(hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, b"shh"), message.as_bytes()).as_ref())
    };
    let good = sign(&format!("n-481:{body}"));
    assert_eq!(
        outcome("nonce", "shh", &[("x-sig", &good), ("x-nonce", "n-481")], body).unwrap(),
        "task-1"
    );
    assert!(
        outcome("nonce", "shh", &[("x-sig", &good), ("x-nonce", "n-482")], body)
            .unwrap_err()
            .contains("does not match")
    );
    assert!(
        outcome("nonce", "shh", &[("x-sig", &good)], body)
            .unwrap_err()
            .contains("has no x-nonce header")
    );
}

#[test]
fn a_delivery_signed_with_the_apps_own_key_is_checked_with_its_public_key() {
    // ECDSA on P-256, as an app that signs the time and the body does: its public key handed out as Base64.
    let rng = rand::SystemRandom::new();
    let pkcs8 =
        signature::EcdsaKeyPair::generate_pkcs8(&signature::ECDSA_P256_SHA256_ASN1_SIGNING, &rng).unwrap();
    let pair =
        signature::EcdsaKeyPair::from_pkcs8(&signature::ECDSA_P256_SHA256_ASN1_SIGNING, pkcs8.as_ref(), &rng)
            .unwrap();
    let body = r#"{"id":"mail-9","event":"delivered"}"#;
    let time = "1700000000";
    let signed = b64(pair
        .sign(&rng, format!("{time}{body}").as_bytes())
        .unwrap()
        .as_ref());
    // The key as a SubjectPublicKeyInfo: the curve's fixed lead, then the point.
    let mut spki = vec![
        0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a, 0x86,
        0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
    ];
    spki.extend_from_slice(pair.public_key().as_ref());
    let headers = [("x-sig", signed.as_str()), ("x-time", time)];
    for key in [b64(&spki), pem("PUBLIC KEY", &spki)] {
        assert_eq!(outcome("ecdsa", &key, &headers, body).unwrap(), "mail-9");
    }
    let key = b64(&spki);
    assert!(
        outcome("ecdsa", &key, &headers, r#"{"id":"mail-10"}"#)
            .unwrap_err()
            .contains("does not match")
    );
    assert!(
        outcome(
            "ecdsa",
            &key,
            &[("x-sig", signed.as_str()), ("x-time", "1700000001")],
            body
        )
        .unwrap_err()
        .contains("does not match")
    );
    assert!(
        outcome(
            "ecdsa",
            &key,
            &[("x-sig", signed.as_str()), ("x-time", "1600000000")],
            body
        )
        .unwrap_err()
        .contains("too long ago")
    );
    let other =
        signature::EcdsaKeyPair::generate_pkcs8(&signature::ECDSA_P256_SHA256_ASN1_SIGNING, &rng).unwrap();
    let other =
        signature::EcdsaKeyPair::from_pkcs8(&signature::ECDSA_P256_SHA256_ASN1_SIGNING, other.as_ref(), &rng)
            .unwrap();
    let forged = b64(other
        .sign(&rng, format!("{time}{body}").as_bytes())
        .unwrap()
        .as_ref());
    assert!(
        outcome(
            "ecdsa",
            &key,
            &[("x-sig", forged.as_str()), ("x-time", time)],
            body
        )
        .unwrap_err()
        .contains("does not match")
    );
    assert!(
        outcome("ecdsa", "not a key", &headers, body)
            .unwrap_err()
            .contains("public key does not read")
    );

    // RSA: the stand-in key signs; its public key is given as the RSA key alone and inside a SubjectPublicKeyInfo.
    let private: String = STAND_IN_KEY.lines().filter(|l| !l.starts_with("-----")).collect();
    let private = base64::engine::general_purpose::STANDARD.decode(private).unwrap();
    let pair = signature::RsaKeyPair::from_pkcs8(&private).unwrap();
    let mut signed = vec![0u8; pair.public().modulus_len()];
    pair.sign(&signature::RSA_PKCS1_SHA256, &rng, BUILD.as_bytes(), &mut signed)
        .unwrap();
    let signed = b64(&signed);
    let alone = pair.public().as_ref().to_vec();
    let mut bits = vec![0u8];
    bits.extend_from_slice(&alone);
    let algorithm = der(
        0x30,
        &[
            &[0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01][..],
            &[0x05, 0x00],
        ]
        .concat(),
    );
    let spki = der(0x30, &[algorithm, der(0x03, &bits)].concat());
    for key in [pem("RSA PUBLIC KEY", &alone), pem("PUBLIC KEY", &spki)] {
        assert_eq!(
            outcome("rsa", &key, &[("signature", &signed)], BUILD).unwrap(),
            "build-7"
        );
        assert!(
            outcome("rsa", &key, &[("signature", &signed)], r#"{"id":"build-8"}"#)
                .unwrap_err()
                .contains("does not match")
        );
        // An app that still signs with SHA-1 is checked with it, and a SHA-256 signature is not a SHA-1 one.
        assert_eq!(
            outcome("rsa_old", &key, &[("signature", BUILD_SHA1)], BUILD).unwrap(),
            "build-7"
        );
        assert!(
            outcome("rsa_old", &key, &[("signature", &signed)], BUILD)
                .unwrap_err()
                .contains("does not match")
        );
        assert!(
            outcome("rsa", &key, &[("signature", BUILD_SHA1)], BUILD)
                .unwrap_err()
                .contains("does not match")
        );
    }
    assert!(
        outcome(
            "rsa",
            "-----BEGIN PUBLIC KEY-----\nAAAA\n-----END PUBLIC KEY-----",
            &[("signature", &signed)],
            BUILD
        )
        .unwrap_err()
        .contains("public key does not read")
    );
}

#[test]
fn a_signed_token_and_a_signature_the_body_carries() {
    let url = |bytes: &[u8]| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
    let token = |secret: &str, alg: &str, claims: serde_json::Value| {
        let message = format!(
            "{}.{}",
            url(json!({ "alg": alg, "typ": "JWT" }).to_string().as_bytes()),
            url(claims.to_string().as_bytes())
        );
        let signed = hmac::sign(
            &hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes()),
            message.as_bytes(),
        );
        format!("Bearer {message}.{}", url(signed.as_ref()))
    };
    let body = r#"{"id":"item-3"}"#;
    let good = token("shh", "HS256", json!({ "iss": "app", "exp": 1_700_000_600 }));
    assert_eq!(
        outcome("token", "shh", &[("authorization", &good)], body).unwrap(),
        "item-3"
    );
    let no_times = token("shh", "HS256", json!({ "iss": "app" }));
    assert_eq!(
        outcome("token", "shh", &[("authorization", &no_times)], body).unwrap(),
        "item-3"
    );
    for (given, why) in [
        (
            token("guess", "HS256", json!({ "exp": 1_700_000_600 })),
            "does not match",
        ),
        (
            token("shh", "HS256", json!({ "exp": 1_699_990_000 })),
            "has run out",
        ),
        (
            token("shh", "HS256", json!({ "nbf": 1_700_009_000 })),
            "not yet good",
        ),
        (
            token("shh", "none", json!({ "exp": 1_700_000_600 })),
            "not signed the way the app signs",
        ),
        (
            token("shh", "HS512", json!({ "exp": 1_700_000_600 })),
            "not signed the way the app signs",
        ),
        ("Bearer abc.def".to_owned(), "not a signed token"),
        (good.replace("Bearer ", "Bearer x"), "not a signed token"),
    ] {
        let said = outcome("token", "shh", &[("authorization", &given)], body).unwrap_err();
        assert!(said.contains(why), "{given}: {said}");
    }
    // A token whose claims were changed after signing is not the one signed.
    let mut parts: Vec<String> = good
        .trim_start_matches("Bearer ")
        .split('.')
        .map(str::to_owned)
        .collect();
    parts[1] = url(json!({ "iss": "app", "exp": 1_900_000_000 })
        .to_string()
        .as_bytes());
    let changed = format!("Bearer {}", parts.join("."));
    assert!(
        outcome("token", "shh", &[("authorization", &changed)], body)
            .unwrap_err()
            .contains("does not match")
    );

    // The body carries the signature, over values the body carries too.
    let signed = hex(hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, b"shh"), b"1700000000tok-55").as_ref());
    let carried = |timestamp: &str, signature: &str| {
        json!({ "id": "evt-5", "signature": { "timestamp": timestamp, "token": "tok-55", "signature": signature } }).to_string()
    };
    assert_eq!(
        outcome("in_body", "shh", &[], &carried("1700000000", &signed)).unwrap(),
        "evt-5"
    );
    assert!(
        outcome("in_body", "shh", &[], &carried("1700000001", &signed))
            .unwrap_err()
            .contains("does not match")
    );
    assert!(
        outcome("in_body", "guess", &[], &carried("1700000000", &signed))
            .unwrap_err()
            .contains("does not match")
    );
    assert!(
        outcome("in_body", "shh", &[], r#"{"id":"evt-5"}"#)
            .unwrap_err()
            .contains("carries no signature")
    );
}

#[test]
fn a_signature_written_wrongly_is_refused_when_the_app_is_read() {
    for (signature, why) in [
        (
            "{ header: x-sig, algorithm: md5 }",
            "hmac_sha512, hmac_md5, sha256, sha1, ed25519, ecdsa_p256_sha256",
        ),
        // A digest that is no HMAC holds the secret, and only it does.
        (
            "{ header: x-sig, algorithm: sha1, signed: '{body}{time}', time_header: x-time }",
            "{secret} is in what a sha1 or sha256 digest is of, and only there",
        ),
        (
            "{ header: x-sig, signed: '{body}{secret}' }",
            "{secret} is in what a sha1 or sha256 digest is of, and only there",
        ),
        (
            "{ header: x-sig, algorithm: rsa_sha256, key_encoding: hex }",
            "for an HMAC's secret",
        ),
        ("{ header: x-sig, key_encoding: base32 }", "text or hex"),
        (
            "{ header: x-sig, signature_field: value.sig }",
            "in the body or in a header, not both",
        ),
        (
            "{ header: x-sig, algorithm: jwt_hs256, signed: '{body}' }",
            "a signed token signs itself",
        ),
        (
            "{ header: x-sig, signed: '{header:bad name}' }",
            "is not a header's name",
        ),
        ("{ header: x-sig, signed: '{field:value.(}' }", "{field:value.(}"),
        ("{ signed: '{body}' }", "is not a header's name"),
    ] {
        let app = APP.replace(
            "{ header: x-sig, algorithm: hmac_sha512, key_encoding: hex }",
            signature,
        );
        let said = AppDef::parse(&app, "sig.yaml")
            .err()
            .unwrap_or_else(|| panic!("read: {signature}"));
        assert!(said.contains(why), "{signature}: {said}");
    }
}
