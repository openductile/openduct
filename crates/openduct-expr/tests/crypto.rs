// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Digests, signatures, random text and authenticator codes in formulas: the published test vectors of each
//! (FIPS 180, RFC 1321, RFC 2202, RFC 4231, RFC 6238), blanks, and what is refused and why.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use openduct_expr::{Env, Value, compile, compile_formula};

fn input() -> Value {
    Value::parse_json(
        r#"{ "email": "Ada@Example.com", "body": "what do ya want for nothing?", "key": "Jefe", "nothing": null,
             "secret": "gezd gnbv gy3t qojq gezd gnbv gy3t qojq", "at": "1970-01-01T00:00:59Z" }"#,
    )
    .unwrap()
}

fn run(formula: &str) -> Result<Value, String> {
    compile_formula(formula)?.evaluate(&Env::of(&input()))
}

fn gives(cases: &[(&str, &str)]) {
    let mut wrong = Vec::new();
    for (formula, want) in cases {
        let want = Value::parse_json(want).unwrap().to_json();
        match run(formula) {
            Ok(v) if v.to_json() == want => {}
            other => wrong.push(format!("{formula}\n    want: {want}\n    got:  {other:?}")),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn refuses(cases: &[(&str, &str)]) {
    for (formula, says) in cases {
        let refused = run(formula).expect_err(formula);
        assert!(refused.contains(says), "{formula}: {refused}");
    }
}

#[test]
fn md5_is_a_formula_too_as_a_mailing_list_s_member_hash_needs() {
    gives(&[
        (r#"md5("abc")"#, r#""900150983cd24fb0d6963f7d28e17f72""#),
        (r#"MD5("")"#, r#""d41d8cd98f00b204e9800998ecf8427e""#),
        // A member's hash is the MD5 of the lowercased address.
        (r#"md5(Lower(email))"#, r#""3e3417d7ef77d5932a6734b916515ed5""#),
        (
            r#"Hash(Lower(email), "md5")"#,
            r#""3e3417d7ef77d5932a6734b916515ed5""#,
        ),
        (r#"md5(nothing)"#, "null"),
    ]);
    // In a workflow's text, between braces, as an app's address writes it.
    let address = compile("cel", "{{ md5(Lower(email)) }}").unwrap();
    assert_eq!(
        address.evaluate(&Env::of(&input())).unwrap().to_text(),
        "3e3417d7ef77d5932a6734b916515ed5"
    );
}

#[test]
fn hash_makes_each_digest_in_hex_or_base64() {
    gives(&[
        (
            r#"Hash("abc")"#,
            r#""ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad""#,
        ),
        (
            r#"sha256("abc")"#,
            r#""ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad""#,
        ),
        (
            r#"Hash("abc", "sha1")"#,
            r#""a9993e364706816aba3e25717850c26c9cd0d89d""#,
        ),
        (
            r#"Hash("abc", "SHA-384")"#,
            r#""cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed8086072ba1e7cc2358baeca134c825a7""#,
        ),
        (
            r#"Hash("abc", "sha512")"#,
            r#""ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f""#,
        ),
        (
            r#"Hash("abc", "sha256", "base64")"#,
            r#""ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0=""#,
        ),
        (
            r#"Hash("abc", "", "Base64")"#,
            r#""ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0=""#,
        ),
        (r#"Hash(nothing, "sha1")"#, "null"),
    ]);
    refuses(&[
        (
            r#"Hash("abc", "sha3")"#,
            "sha3 is not a digest: sha256, sha1, sha384, sha512 or md5",
        ),
        (
            r#"Hash("abc", "sha256", "binary")"#,
            "binary is not an encoding: hex or base64",
        ),
    ]);
}

#[test]
fn hmac_signs_with_each_digest() {
    gives(&[
        (
            r#"Hmac(body, key)"#,
            r#""5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843""#,
        ),
        (
            r#"hmac_sha256(body, key)"#,
            r#""5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843""#,
        ),
        (
            r#"Hmac(body, key, "sha256", "base64")"#,
            r#""W9zBRr9gdU5qBCQmCJV1x1oAPwidJzmDnexYuWTsOEM=""#,
        ),
        (
            r#"Hmac(body, key, "sha1")"#,
            r#""effcdf6ae5eb2fa2d27416d5f184df9c259a7c79""#,
        ),
        (
            r#"Hmac(body, key, "md5")"#,
            r#""750c783e6ab0b503eaa86e310a5db738""#,
        ),
        (
            r#"Hmac(body, key, "sha384")"#,
            r#""af45d2e376484031617f78d2b58a6b1b9c7ef464f5a01b47e42ec3736322445e8e2240ca5e69e2c78b3239ecfab21649""#,
        ),
        (
            r#"Hmac(body, key, "SHA-512")"#,
            r#""164b7a7bfcf819e2e395fbe73b56e0a387bd64222e831fd610270cd7ea2505549758bf75c05a994a6d034f65f8f0e6fdcaeab1a34d4a6b4b636e070a38bce737""#,
        ),
        // A key longer than a block (128 bytes for SHA-512) is hashed first, as RFC 2104 says.
        (r#"Len(Hmac(body, Rept("k", 300), "sha512"))"#, "128"),
        (r#"Hmac(nothing, key)"#, "null"),
    ]);
    refuses(&[(r#"Hmac(body, key, "crc32")"#, "crc32 is not a digest")]);
}

#[test]
fn random_text_is_of_its_length_and_kind_and_differs_each_time() {
    let one = run(r#"RandomText(32)"#).unwrap().to_text();
    let two = run(r#"RandomText(32)"#).unwrap().to_text();
    assert_eq!(one.len(), 32);
    assert!(one.chars().all(|c| c.is_ascii_alphanumeric()), "{one}");
    assert_ne!(one, two);
    let digits = run(r#"RandomText(12, "digits")"#).unwrap().to_text();
    assert!(
        digits.len() == 12 && digits.chars().all(|c| c.is_ascii_digit()),
        "{digits}"
    );
    let hex = run(r#"RandomText(40, "hex")"#).unwrap().to_text();
    assert!(
        hex.chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
        "{hex}"
    );
    let letters = run(r#"RandomText(20, "letters")"#).unwrap().to_text();
    assert!(letters.chars().all(|c| c.is_ascii_alphabetic()), "{letters}");
    assert_eq!(
        run(r#"Len(RandomText(1024, "password"))"#).unwrap().to_text(),
        "1024"
    );
    refuses(&[
        (r#"RandomText(0)"#, "1 to 1024 characters"),
        (r#"RandomText(1025)"#, "1 to 1024 characters"),
        (
            r#"RandomText(8, "emoji")"#,
            "alphanumeric, letters, digits, hex or password",
        ),
    ]);
}

#[test]
fn totp_gives_an_authenticator_s_code() {
    // RFC 6238's SHA-1 vectors: the secret is "12345678901234567890", here in Base32 as an app shows it.
    gives(&[
        (r#"Totp(secret, 8, 30, 59)"#, r#""94287082""#),
        (r#"Totp(secret, 8, 30, 1111111109)"#, r#""07081804""#),
        (r#"Totp(secret, 8, 30, 1234567890)"#, r#""89005924""#),
        (r#"Totp(secret, 8, 30, 20000000000)"#, r#""65353130""#),
        (r#"Totp(secret, 6, 30, at)"#, r#""287082""#),
        (
            r#"Totp("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ====", 6, 30, 59)"#,
            r#""287082""#,
        ),
        (r#"Totp(nothing)"#, "null"),
    ]);
    let now = run("Totp(secret)").unwrap().to_text();
    assert!(now.len() == 6 && now.chars().all(|c| c.is_ascii_digit()), "{now}");
    refuses(&[
        (r#"Totp("not base32!")"#, "not Base32"),
        (r#"Totp(secret, 5)"#, "6 to 8 digits"),
        (r#"Totp(secret, 6, 0)"#, "1 to 300 seconds"),
        (r#"Totp(secret, 6, 30, "yesterday")"#, "is not a date"),
    ]);
}
