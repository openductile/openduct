// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

#![allow(clippy::unwrap_used)]

use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use serde_json::json;

use super::*;

fn given(kind: &str, fields: &[(&str, &str)]) -> Handed {
    let handed = Handed::default();
    handed.credential(&Credential {
        kind: kind.to_owned(),
        fields: fields
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
    });
    handed
}

#[test]
fn a_secret_is_taken_out_and_what_went_wrong_is_still_said() {
    let query = given("query", &[("name", "api_key"), ("value", "madeup-1234")]);
    assert_eq!(
        query.said("answered 401: {\"url\":\"/v1/items?api_key=madeup-1234\",\"error\":\"Invalid key\"}"),
        "answered 401: {\"url\":\"/v1/items?api_key=•••\",\"error\":\"Invalid key\"}",
        "the name of the field is no secret"
    );
    let ordinary = "answered 404: no item 42 in the list api_key at https://api.example.com/v1/items?page=2";
    assert_eq!(query.said(ordinary), ordinary);
}

#[test]
fn a_secret_is_found_however_a_service_writes_it() {
    let secret = "a+b/c=\"d\"&é f\\g";
    let handed = given("bearer", &[("token", secret)]);
    let form: String = url_form(secret);
    for written in [
        secret.to_owned(),
        form.clone(),
        form.replace('+', "%20"),
        form.to_ascii_lowercase(),
        serde_json::to_string(secret)
            .unwrap()
            .trim_matches('"')
            .to_owned(),
        serde_json::to_string(secret)
            .unwrap()
            .trim_matches('"')
            .replace('/', "\\/")
            .replace('&', "\\u0026")
            .replace('é', "\\u00e9"),
        // Only some of it encoded, as a path is.
        secret
            .replace('"', "%22")
            .replace(' ', "%20")
            .replace('é', "%C3%A9"),
        STANDARD.encode(secret),
        URL_SAFE_NO_PAD.encode(secret),
    ] {
        let said = handed.said(&format!("answered 401: <{written}> no"));
        assert_eq!(
            said.trim_end_matches("> no").trim_end_matches('='),
            "answered 401: <•••",
            "{written}"
        );
    }
}

/// `text` as a form writes it.
fn url_form(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b' ' => "+".to_owned(),
            b if b.is_ascii_alphanumeric() => (b as char).to_string(),
            b => format!("%{b:02X}"),
        })
        .collect()
}

#[test]
fn a_password_is_found_in_base64_whatever_stands_before_it() {
    let password = "madeup-Pass?word>1";
    let handed = given("basic", &[("username", "ada"), ("password", password)]);
    for user in ["a", "ad", "ada", "ada@example.com", ""] {
        for after in ["", "x", "xy"] {
            let sent = STANDARD.encode(format!("{user}:{password}{after}"));
            let said = handed.said(&format!("answered 401: Basic {sent}, no"));
            assert!(said.starts_with("answered 401: Basic "), "{said}");
            assert!(said.ends_with(", no"), "{said}");
            // What is left of it holds no letter of the password.
            let left = said
                .trim_start_matches("answered 401: Basic ")
                .trim_end_matches(", no");
            let before = left.split(MASK).next().unwrap();
            assert!(left.contains(MASK), "{user} {after}: {said}");
            assert!(
                before.len() <= STANDARD.encode(format!("{user}:")).len(),
                "{said}"
            );
        }
    }
    assert_eq!(
        handed.said("ada was refused"),
        "ada was refused",
        "who signs in is said"
    );
}

#[test]
fn a_secret_cut_short_with_the_words_around_it_is_taken_out_too() {
    let handed = given("bearer", &[("token", "madeup-token-0123456789")]);
    let body = format!(
        "{{\"error\":\"{}\",\"sent\":\"Bearer madeup-token-0123456789\"}}",
        "x".repeat(250)
    );
    for cut in 0..23 {
        let said: String = body.chars().take(277 + cut).collect();
        let said = handed.said(&format!("answered 401: {said}"));
        let left = said.rsplit("Bearer ").next().unwrap();
        assert!(
            left.len() < LEAST || left.starts_with(MASK),
            "cut after {cut}: {left:?}"
        );
        let dots = handed.said(&format!("answered 401: {}...", said));
        assert!(!dots.contains("made") || dots.ends_with("mad..."), "{dots}");
    }
    assert_eq!(
        handed.said("a value of the wrong make"),
        "a value of the wrong make",
        "the end of a short error is not taken for a secret's start"
    );
    assert_eq!(handed.said("no such thing: madeup-token"), "no such thing: •••");
}

#[test]
fn a_secret_that_is_an_address_still_says_its_host() {
    let hook = "https://hooks.example.com/services/T01/B02/madeupmadeup";
    let handed = Handed::default();
    handed.secret(hook);
    assert_eq!(
        handed.said(&format!("error sending request for url ({hook}): refused")),
        "error sending request for url (https://hooks.example.com/•••): refused"
    );
    assert_eq!(
        handed.said("answered 404: no route POST /services/T01/B02/madeupmadeup"),
        "answered 404: no route POST /•••"
    );
}

#[test]
fn the_secrets_inside_a_field_are_taken_out_one_by_one() {
    let custom = given(
        "custom",
        &[(
            "headers",
            r#"{"X-Api-Key": "madeup-key-1", "X-Account": 445566, "X-Version": 3}"#,
        )],
    );
    assert_eq!(
        custom.said("answered 400: madeup-key-1 of account 445566, version 3"),
        "answered 400: ••• of account •••, version 3"
    );
    let key = "{\"client_email\":\"robot@example.com\",\"private_key\":\"-----BEGIN PRIVATE \
               KEY-----\\nMIIEmadeupmadeupmadeup1\\nMIIEmadeupmadeupmadeup2\\n-----END PRIVATE KEY-----\\n\",\
               \"token_uri\":\"https://oauth2.example.com/token\"}";
    let file = given(
        "google_secret_manager",
        &[("project", "shop"), ("service_account_key", key)],
    );
    assert_eq!(
        file.said(
            "robot@example.com at https://oauth2.example.com/token: MIIEmadeupmadeupmadeup2 is not a key"
        ),
        "robot@example.com at https://oauth2.example.com/token: ••• is not a key"
    );
}

#[test]
fn what_is_too_short_is_said_and_an_ordinary_word_is_taken_out_wherever_it_stands() {
    let short = given("bearer", &[("token", "abc")]);
    assert_eq!(short.said("abc is not known"), "abc is not known");
    let word = given("basic", &[("username", "u"), ("password", "timeout")]);
    assert_eq!(
        word.said("no answer in time (timeout) from https://api.example.com/v1"),
        "no answer in time (•••) from https://api.example.com/v1"
    );
    let number = given("bearer", &[("token", "12345")]);
    assert_eq!(number.said("answered 401: 12345"), "answered 401: •••");
    // A test run's credential holds none.
    let masked = given("bearer", &[("token", MASK)]);
    assert_eq!(masked.said("Bearer •••: refused"), "Bearer •••: refused");
}

#[test]
fn an_address_is_said_without_its_query_and_who_signs_in() {
    for (whole, said) in [
        (
            "https://api.example.com/v1/items?api_key=1&page=2",
            "https://api.example.com/v1/items",
        ),
        (
            "https://ada:pw@api.example.com/v1#top",
            "https://api.example.com/v1",
        ),
        ("http://127.0.0.1:18931", "http://127.0.0.1:18931"),
        ("api.example.com/v1?key=1", "api.example.com/v1"),
        ("", ""),
    ] {
        assert_eq!(address(whole), said);
    }
    // One a service says keeps its query, but for a key's value.
    assert_eq!(
        Handed::default()
            .said("turn it on at https://console.example.com/api?project=12345&key=madeup-1 first"),
        "turn it on at https://console.example.com/api?project=12345&key=••• first"
    );
}

#[tokio::test]
async fn what_a_request_was_signed_with_and_a_token_kept_on_the_way_are_secrets_too() {
    let said = within(async {
        sent(&[
            (
                "Authorization".to_owned(),
                "Basic bWFkZXVwOm1hZGV1cA==".to_owned(),
            ),
            ("X-Api-Key".to_owned(), "madeup-by-hand".to_owned()),
            ("Idempotency-Key".to_owned(), "openduct-1234".to_owned()),
            ("Accept".to_owned(), "application/json".to_owned()),
        ]);
        kept(&BTreeMap::from([
            ("access_token".to_owned(), "madeup-renewed".to_owned()),
            ("expires_at".to_owned(), "1790000000".to_owned()),
        ]));
        // A run started by a run: what either was handed, neither says.
        let inner = within(async {
            token("madeup-inner");
            said("madeup-renewed".to_owned())
        })
        .await;
        assert_eq!(inner, MASK);
        // What a trigger's poll keeps of the error it failed with.
        assert!(!crate::keep_values::failing("answered 401: madeup-renewed").contains("madeup"));
        said_in(Value::from_json(&json!({
            "error": "Basic bWFkZXVwOm1hZGV1cA==, madeup-by-hand, madeup-renewed, madeup-inner",
            "more": ["openduct-1234 application/json 1790000000", 5],
        })))
    })
    .await;
    assert_eq!(
        serde_json::from_str::<Json>(&said.to_json()).unwrap(),
        json!({ "error": "Basic •••, •••, •••, •••", "more": ["openduct-1234 application/json 1790000000", 5] })
    );
    assert_eq!(
        super::said("madeup-inner".to_owned()),
        "madeup-inner",
        "outside a run"
    );
}
