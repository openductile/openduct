// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A sign-in to AWS: each request signed with Signature Version 4 as AWS's own test suite signs it, a JSON request
//! with its target and type as an independent calculation signs it, and what such a sign-in refuses.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use openduct_expr::Value;
use serde_json::json;

use super::AppDef;
use super::engine::request_at;
use crate::apps::{Credential, MASK};
use crate::run::HttpRequest;

const APP: &str = r#"
app: aws_test
name: A stand-in AWS service
hosts: ["*.amazonaws.com"]
base_url: "https://{{ credential.endpoint }}"
sign_in:
  - id: aws_test
    label: An access key
    fields:
      - { name: access_key_id, label: Access key ID }
      - { name: secret_access_key, label: Secret access key, secret: true }
      - { name: session_token, label: Session token, secret: true, optional: true }
      - { name: region, label: Region }
      - { name: endpoint, label: The service's address }
    aws:
      service: "{SERVICE}"
      region: "{{ credential.region }}"
      access_key: "{{ credential.access_key_id }}"
      secret: "{{ credential.secret_access_key }}"
      session_token: "{{ credential.session_token }}"
actions:
  vanilla: { label: The service's root, method: GET, path: / }
  ordered: { label: Two values, method: GET, path: /, query: { Param2: value2, Param1: value1 } }
  post_query: { label: A post with a query, method: POST, path: /, body: none, query: { Param1: value1 } }
  describe:
    label: Describe a table
    method: POST
    path: "/tables/{{ input.name }}"
    headers: { Content-Type: application/x-amz-json-1.0, X-Amz-Target: DynamoDB_20120810.DescribeTable }
    inputs:
      - { name: name, label: The table's name, required: true }
      - { name: limit, label: How many }
    query: { Limit: "{{ input.limit }}", Exclusive Start: "x~y" }
    send: { TableName: Orders }
"#;

fn app(service: &str) -> AppDef {
    AppDef::parse(&APP.replace("{SERVICE}", service), "aws.yaml").unwrap()
}

fn credential(fields: &[(&str, &str)]) -> Credential {
    Credential {
        kind: "aws_test".to_owned(),
        fields: fields
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect::<BTreeMap<_, _>>(),
    }
}

/// The keys, region and endpoint of AWS's signature test suite (aws-c-auth, `tests/aws-signing-test-suite/v4`).
fn suite_keys(token: Option<&str>) -> Credential {
    let mut c = credential(&[
        ("access_key_id", "AKIDEXAMPLE"),
        ("secret_access_key", "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY"),
        ("region", "us-east-1"),
        ("endpoint", "example.amazonaws.com"),
    ]);
    if let Some(t) = token {
        c.fields.insert("session_token".to_owned(), t.to_owned());
    }
    c
}

fn at(time: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(time).unwrap().with_timezone(&Utc)
}

fn made(
    app: &AppDef,
    action: &str,
    credential: &Credential,
    inputs: serde_json::Value,
    now: &str,
) -> HttpRequest {
    let (_, action) = app.action(Some(action)).unwrap();
    request_at(
        app,
        action,
        credential,
        &Value::from_json(&inputs),
        &Value::Null,
        at(now),
    )
    .unwrap()
}

fn header<'a>(r: &'a HttpRequest, name: &str) -> Vec<&'a str> {
    r.headers
        .iter()
        .filter(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
        .collect()
}

const SUITE_TIME: &str = "2015-08-30T12:36:00Z";

#[test]
fn a_request_is_signed_as_aws_s_test_suite_signs_it() {
    let app = app("service");
    let scope = "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20150830/us-east-1/service/aws4_request, ";
    for (action, token, signature) in [
        // get-vanilla
        (
            "vanilla",
            None,
            "SignedHeaders=host;x-amz-date, \
             Signature=5fa00fa31553b73ebf1942676e86291e8372ff2a2260956d9b8aae1d763fbf31",
        ),
        // get-vanilla-with-session-token
        (
            "vanilla",
            Some("6e86291e8372ff2a2260956d9b8aae1d763fbf315fa00fa31553b73ebf194267"),
            "SignedHeaders=host;x-amz-date;x-amz-security-token, \
             Signature=07ec1639c89043aa0e3e2de82b96708f198cceab042d4a97044c66dd9f74e7f8",
        ),
        // get-vanilla-query-order-key-case
        (
            "ordered",
            None,
            "SignedHeaders=host;x-amz-date, \
             Signature=b97d918cfa904a5beff61c982a1b6f458b799221646efd99d3219ec94cdf2500",
        ),
        // post-vanilla-query
        (
            "post_query",
            None,
            "SignedHeaders=host;x-amz-date, \
             Signature=28038455d6de14eafc1f9222cf5aa6f1a96197d7deb8263271d420d138af7f11",
        ),
    ] {
        let r = made(&app, action, &suite_keys(token), json!({}), SUITE_TIME);
        assert_eq!(
            header(&r, "authorization"),
            [format!("{scope}{signature}")],
            "{action}"
        );
        assert_eq!(header(&r, "x-amz-date"), ["20150830T123600Z"]);
        assert_eq!(
            header(&r, "x-amz-security-token"),
            token.map_or(vec![], |t| vec![t])
        );
        // Another service than S3 is sent no x-amz-content-sha256.
        assert!(header(&r, "x-amz-content-sha256").is_empty());
    }
    // The query is sent in the address as it was signed, and nowhere else.
    let r = made(&app, "ordered", &suite_keys(None), json!({}), SUITE_TIME);
    assert_eq!(
        r.url,
        "https://example.amazonaws.com/?Param1=value1&Param2=value2"
    );
    assert!(r.query.is_empty());
}

#[test]
fn a_json_request_signs_its_target_its_type_its_body_and_a_path_encoded_twice() {
    // Worked out apart, step by step as AWS's "Create a signed AWS API request" gives it, with made-up keys.
    let app = app("dynamodb");
    let keys = credential(&[
        ("access_key_id", "AKIDMADEUP"),
        ("secret_access_key", "made/up+secret"),
        ("session_token", "made-up-session-token"),
        ("region", "eu-west-1"),
        ("endpoint", "dynamodb.eu-west-1.amazonaws.com"),
    ]);
    let r = made(
        &app,
        "describe",
        &keys,
        json!({ "name": "a b", "limit": 2 }),
        "2026-12-05T09:00:00Z",
    );
    assert_eq!(
        header(&r, "authorization"),
        [
            "AWS4-HMAC-SHA256 Credential=AKIDMADEUP/20261205/eu-west-1/dynamodb/aws4_request, \
          SignedHeaders=content-type;host;x-amz-date;x-amz-security-token;x-amz-target, \
          Signature=e8c00a7bd585b70841a7efeb3acf5ff4be3697795fa46a617ecb718c3f7efca2"
        ]
    );
    assert_eq!(
        r.url,
        "https://dynamodb.eu-west-1.amazonaws.com/tables/a%20b?Exclusive%20Start=x~y&Limit=2"
    );
    // One type is sent: the request's own, which was signed.
    assert_eq!(header(&r, "content-type"), ["application/x-amz-json-1.0"]);
    assert_eq!(r.body.as_ref().unwrap().1, br#"{"TableName":"Orders"}"#);
    // The secret is in none of it.
    assert!(!format!("{r:?}").contains("made/up+secret"));
}

#[test]
fn s3_is_signed_with_its_payload_hash_and_its_path_as_sent() {
    let app = app("s3");
    let r = made(&app, "vanilla", &suite_keys(None), json!({}), SUITE_TIME);
    assert_eq!(
        header(&r, "x-amz-content-sha256"),
        ["e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"]
    );
    assert!(header(&r, "authorization")[0].contains("SignedHeaders=host;x-amz-content-sha256;x-amz-date,"));
}

#[test]
fn a_test_run_signs_nothing_and_shows_where_the_signature_would_go() {
    let app = app("service");
    let unread = credential(&[
        ("access_key_id", MASK),
        ("secret_access_key", MASK),
        ("region", "us-east-1"),
        ("endpoint", "example.amazonaws.com"),
    ]);
    let r = made(&app, "vanilla", &unread, json!({}), SUITE_TIME);
    assert_eq!(header(&r, "authorization"), [MASK]);
    assert!(header(&r, "x-amz-date").is_empty());
    // A test run with no credential at all: a stand-in address, and nothing signed.
    let none = Credential {
        kind: "test".to_owned(),
        fields: BTreeMap::new(),
    };
    let r = made(&app, "vanilla", &none, json!({}), SUITE_TIME);
    assert_eq!(header(&r, "authorization"), [MASK]);
}

#[test]
fn keys_or_a_region_left_empty_are_said() {
    let app = app("service");
    let (_, action) = app.action(Some("vanilla")).unwrap();
    let mut keys = suite_keys(None);
    keys.fields.insert("region".to_owned(), " ".to_owned());
    let said = request_at(&app, action, &keys, &Value::Null, &Value::Null, at(SUITE_TIME)).unwrap_err();
    assert!(
        said.contains("its AWS region is empty: check the credential"),
        "{said}"
    );
}

#[test]
fn a_recording_signs_at_its_own_time() {
    let app = app("service");
    let recording = r#"
action: vanilla
credential:
  access_key_id: AKIDEXAMPLE
  secret_access_key: wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY
  region: us-east-1
  endpoint: example.amazonaws.com
at: 1440938160
exchanges:
  - sent:
      url: https://example.amazonaws.com/
      headers:
        x-amz-date: 20150830T123600Z
        authorization: "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20150830/us-east-1/service/aws4_request, SignedHeaders=host;x-amz-date, Signature=5fa00fa31553b73ebf1942676e86291e8372ff2a2260956d9b8aae1d763fbf31"
    answer: { status: 200, body: { ok: true } }
result: { ok: true }
"#;
    super::recorded::check(&app, recording, "vanilla.yaml").unwrap();
    let later = recording.replace("at: 1440938160", "at: 1440938161");
    let said = super::recorded::check(&app, &later, "vanilla.yaml").unwrap_err();
    // A second later is another signature.
    assert!(said.contains("sent.headers.authorization"), "{said}");
}

#[test]
fn a_sign_in_to_aws_written_wrongly_is_refused_when_the_app_is_read() {
    for (from, to, why) in [
        (
            "service: \"{SERVICE}\"",
            "service: Simple Email",
            "the name AWS signs the service by",
        ),
        (
            "      session_token: \"{{ credential.session_token }}\"",
            "      session_token: \"{{ credential.session_token }}\"\n    basic: { username: a, password: b }",
            "a request signed for AWS is signed in no other way",
        ),
        (
            "region: \"{{ credential.region }}\"",
            "region: \"{{ input.region }}\"",
            "aws.region",
        ),
    ] {
        let text = APP.replace(from, to).replace("{SERVICE}", "service");
        let said = AppDef::parse(&text, "aws.yaml")
            .err()
            .unwrap_or_else(|| panic!("read: {to}"));
        assert!(said.contains(why), "{to}: {said}");
    }
}
