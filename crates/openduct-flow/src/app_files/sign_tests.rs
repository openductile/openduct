// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The signatures a delivery is checked against, scheme by scheme: Standard Webhooks, a key written as hex, several
//! signatures in one header, a form's fields - and what each refuses.

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use base64::Engine as _;
use ring::hmac;
use serde_json::json;

use super::AppDef;
use super::hook::{self, Delivery, Refused, Verdict};

const APP: &str = r#"
app: sign_test
name: Sign
hosts: [api.sign.example]
base_url: https://api.sign.example
sign_in:
  - id: sign_test_key
    label: A key
    fields:
      - { name: key, label: The key, secret: true }
      - { name: signing_secret, label: The signing secret, secret: true, optional: true }
    headers: { Authorization: "Bearer {{ credential.key }}" }
actions:
  ping:
    label: Ping
    method: GET
    path: /ping
triggers:
  standard:
    label: Standard Webhooks
    webhook:
      signature:
        header: webhook-signature
        time_header: webhook-timestamp
        signed: "{header.webhook-id}.{time}.{body}"
        encoding: base64
        prefix: "v1,"
        separator: " "
        secret_encoding: base64
        secret_prefix: whsec_
      secret: signing_secret
  hex_key:
    label: A key written as hex
    webhook:
      signature: { header: x-sig-hash, time_header: x-sig-time, signed: "{time}{body}", secret_encoding: hex }
      secret: signing_secret
  rotated:
    label: Several signatures, any one matching
    webhook:
      signature: { header: x-signatures, separator: ",", prefix: "sha256=" }
      secret: signing_secret
  semicolons:
    label: Names and values with semicolons between
    webhook:
      signature: { header: x-pairs, pairs: { signature: h1, time: ts }, separator: ";", signed: "{time}:{body}" }
      secret: signing_secret
  manifest:
    label: A value of the query, a header and the time
    webhook:
      signature:
        header: x-signature
        pairs: { signature: v1, time: ts }
        signed: "id:{query.data.id};request-id:{header.x-request-id};ts:{time};"
      secret: signing_secret
  form:
    label: A form's fields after the address
    webhook:
      signature: { header: x-form-signature, algorithm: hmac_sha1, encoding: base64, signed: "{address}{form}" }
      secret: signing_secret
  body_base64:
    label: An HMAC of the body written as Base64
    webhook:
      signature: { header: fub-signature, signed: "{body_base64}" }
      secret: signing_secret
  md5:
    label: HMAC with MD5
    webhook:
      signature: { header: x-patreon-signature, algorithm: hmac_md5 }
      secret: signing_secret
  digest:
    label: A digest of the body, the time and the secret
    webhook:
      signature:
        { header: x-cld-signature, time_header: x-cld-timestamp, algorithm: sha1, signed: "{body}{time}{secret}", tolerance: 1h }
      secret: signing_secret
"#;

fn app() -> AppDef {
    AppDef::parse(APP, "sign.yaml").unwrap()
}

fn mac(algorithm: hmac::Algorithm, key: &[u8], message: &str) -> Vec<u8> {
    hmac::sign(&hmac::Key::new(algorithm, key), message.as_bytes())
        .as_ref()
        .to_vec()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn h(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

/// A delivery to `trigger` checked with `secret` at `at` (seconds): what it comes to.
fn check(
    trigger: &str,
    secret: &str,
    headers: &[(&str, &str)],
    content_type: &str,
    body: &str,
    at: i64,
) -> Result<Verdict, Refused> {
    check_at(trigger, secret, headers, "", content_type, body, at)
}

/// [`check`], the delivery's address having `query` after its `?`.
fn check_at(
    trigger: &str,
    secret: &str,
    headers: &[(&str, &str)],
    query: &str,
    content_type: &str,
    body: &str,
    at: i64,
) -> Result<Verdict, Refused> {
    let app = app();
    let (_, t) = app.trigger(Some(trigger)).unwrap();
    let headers = h(headers);
    let delivery = Delivery {
        method: "POST",
        address: "https://studio.example/hooks/h1",
        headers: &headers,
        query,
        content_type,
        body: body.as_bytes(),
    };
    hook::check(t, Some(secret), &json!({}), &delivery, at * 1000)
}

fn refusal(r: Result<Verdict, Refused>) -> (u16, String) {
    let r = r.unwrap_err();
    (r.status, r.reason)
}

#[test]
fn a_standard_webhooks_delivery_is_checked_with_its_id_its_time_and_the_secret_s_bytes() {
    // The example of the Standard Webhooks specification: its secret, id, time, body and signature.
    let secret = "whsec_MfKQ9r8GKYqrTwjUPD8ILPZIo2LaLaSw";
    let (id, time, body) = (
        "msg_p5jXN8AQM9LWM0D4loKWxJek",
        "1614265330",
        r#"{"test": 2432232314}"#,
    );
    let signature = "v1,g0hM9SsE+OTPJTGt/tmIKtSyZlE3uFJELVlNIOLJ1OE=";
    let at = 1_614_265_330;
    let sent = |signature: &str, at: i64| {
        check(
            "standard",
            secret,
            &[
                ("webhook-id", id),
                ("webhook-timestamp", time),
                ("webhook-signature", signature),
            ],
            "application/json",
            body,
            at,
        )
    };
    assert!(matches!(sent(signature, at), Ok(Verdict::Run(_))));
    // A secret being changed: the old one's signature beside the new one's, and another scheme's; one matches.
    let several = format!("v1,{} v1a,AAAA {signature}", b64(b"another secret's"));
    assert!(matches!(sent(&several, at + 60), Ok(Verdict::Run(_))));
    // The key is the bytes the secret stands for, not its text.
    let by_text = format!(
        "v1,{}",
        b64(&mac(
            hmac::HMAC_SHA256,
            secret.as_bytes(),
            &format!("{id}.{time}.{body}")
        ))
    );
    assert!(refusal(sent(&by_text, at)).1.contains("does not match"));
    // Old; of another scheme alone; forged; with no id; with another id.
    assert!(refusal(sent(signature, at + 301)).1.contains("too long ago"));
    assert_eq!(
        refusal(sent("v1a,g0hM9SsE+OTPJTGt/tmIKtSyZlE3uFJELVlNIOLJ1OE=", at)),
        (401, "the webhook-signature header holds no signature".to_owned())
    );
    let forged = format!("v1,{}", b64(&[7u8; 32]));
    assert_eq!(refusal(sent(&forged, at)).0, 401);
    let without = check(
        "standard",
        secret,
        &[("webhook-timestamp", time), ("webhook-signature", signature)],
        "application/json",
        body,
        at,
    );
    assert_eq!(
        refusal(without),
        (
            401,
            "the delivery has no webhook-id header, which its signature covers".to_owned()
        )
    );
    let other = check(
        "standard",
        secret,
        &[
            ("webhook-id", "msg_other"),
            ("webhook-timestamp", time),
            ("webhook-signature", signature),
        ],
        "application/json",
        body,
        at,
    );
    assert!(refusal(other).1.contains("does not match"));
    // A secret that is not Base64 is the credential's mistake, said as one.
    let odd = check(
        "standard",
        "whsec_not base64!",
        &[
            ("webhook-id", id),
            ("webhook-timestamp", time),
            ("webhook-signature", signature),
        ],
        "application/json",
        body,
        at,
    );
    assert_eq!(
        refusal(odd),
        (
            500,
            "the credential's signing secret is not written as Base64".to_owned()
        )
    );
}

#[test]
fn a_secret_written_as_hex_signs_with_the_bytes_it_stands_for() {
    let secret = "00ff10a1b2c3d4e5f60718293a4b5c6d";
    let key: Vec<u8> = (0..secret.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&secret[i..i + 2], 16).unwrap())
        .collect();
    let body = r#"{"event":{"id":"ev_1"}}"#;
    let sent = |secret: &str, signature: &str| {
        check(
            "hex_key",
            secret,
            &[("x-sig-hash", signature), ("x-sig-time", "1700000000")],
            "application/json",
            body,
            1_700_000_010,
        )
    };
    let good = hex(&mac(hmac::HMAC_SHA256, &key, &format!("1700000000{body}")));
    assert!(matches!(sent(secret, &good), Ok(Verdict::Run(_))));
    // Signed with the secret's text, as a key that is not hex would be: refused.
    let by_text = hex(&mac(
        hmac::HMAC_SHA256,
        secret.as_bytes(),
        &format!("1700000000{body}"),
    ));
    assert!(refusal(sent(secret, &by_text)).1.contains("does not match"));
    assert_eq!(
        refusal(sent("not-hex", &good)),
        (
            500,
            "the credential's signing secret is not written as hexadecimal".to_owned()
        )
    );
}

#[test]
fn one_of_several_signatures_in_a_header_is_enough_and_none_is_refused() {
    let body = r#"{"id":"s1"}"#;
    let sent = |held: &str| {
        check(
            "rotated",
            "new-secret",
            &[("x-signatures", held)],
            "application/json",
            body,
            1_700_000_000,
        )
    };
    let new = hex(&mac(hmac::HMAC_SHA256, b"new-secret", body));
    let old = hex(&mac(hmac::HMAC_SHA256, b"old-secret", body));
    assert!(matches!(
        sent(&format!("sha256={old}, sha256={new}")),
        Ok(Verdict::Run(_))
    ));
    assert!(matches!(sent(&format!("sha256={new}")), Ok(Verdict::Run(_))));
    assert!(
        refusal(sent(&format!("sha256={old},sha256={old}")))
            .1
            .contains("does not match")
    );
    // Not written as the trigger's signatures are: there is none to check.
    assert!(refusal(sent(&new)).1.contains("holds no signature"));
    assert!(refusal(sent(" , ")).1.contains("holds no signature"));
}

#[test]
fn names_and_values_are_told_apart_by_the_separator_the_trigger_says() {
    let body = r#"{"event_id":"evt_1"}"#;
    let sent = |held: &str| {
        check(
            "semicolons",
            "shh",
            &[("x-pairs", held)],
            "application/json",
            body,
            1_700_000_005,
        )
    };
    let h1 = hex(&mac(hmac::HMAC_SHA256, b"shh", &format!("1700000000:{body}")));
    assert!(matches!(
        sent(&format!("ts=1700000000;h1={h1}")),
        Ok(Verdict::Run(_))
    ));
    // Two signatures while a secret is changed: one matches.
    let old = hex(&mac(hmac::HMAC_SHA256, b"old", &format!("1700000000:{body}")));
    assert!(matches!(
        sent(&format!("ts=1700000000; h1={old}; h1={h1}")),
        Ok(Verdict::Run(_))
    ));
    // Written with commas, it is not this trigger's header: no time is found in it, and it is refused.
    let (status, why) = refusal(sent(&format!("ts=1700000000,h1={h1}")));
    assert_eq!(status, 401, "{why}");
    assert!(
        refusal(sent(&format!("ts=1700000000;h1={old}")))
            .1
            .contains("does not match")
    );
    assert!(
        refusal(sent(&format!("ts=1600000000;h1={h1}")))
            .1
            .contains("too long ago")
    );
}

#[test]
fn a_value_of_the_query_and_a_header_are_part_of_what_is_signed() {
    let body = r#"{"action":"payment.updated","data":{"id":"123456"}}"#;
    let v1 = hex(&mac(
        hmac::HMAC_SHA256,
        b"shh",
        "id:pay 123/a;request-id:req-9;ts:1700000000;",
    ));
    let held = format!("ts=1700000000,v1={v1}");
    let sent = |query: &str, request_id: Option<&str>| {
        let mut headers = vec![("x-signature", held.as_str())];
        if let Some(id) = request_id {
            headers.push(("x-request-id", id));
        }
        check_at(
            "manifest",
            "shh",
            &headers,
            query,
            "application/json",
            body,
            1_700_000_000,
        )
    };
    // The value as the app meant it: read out of the address, decoded.
    assert!(matches!(
        sent("type=payment&data.id=pay%20123%2Fa", Some("req-9")),
        Ok(Verdict::Run(_))
    ));
    // Another id in the address, another request id: not what was signed.
    assert!(
        refusal(sent("data.id=pay%20124", Some("req-9")))
            .1
            .contains("does not match")
    );
    assert!(
        refusal(sent("data.id=pay%20123%2Fa", Some("req-10")))
            .1
            .contains("does not match")
    );
    // A part of what is signed that is not there: refused, saying which.
    assert_eq!(
        refusal(sent("type=payment", Some("req-9"))),
        (
            401,
            "the delivery's address has no data.id, which its signature covers".to_owned()
        )
    );
    assert!(
        refusal(sent("data.id=pay%20123%2Fa", None))
            .1
            .contains("no x-request-id header")
    );
}

#[test]
fn a_form_s_fields_are_signed_after_the_address_sorted_by_name_and_decoded() {
    let body = "mandrill_events=%5B%7B%22event%22%3A%22send%22%7D%5D&b=two+words&a=1";
    let signed = "https://studio.example/hooks/h1a1btwo wordsmandrill_events[{\"event\":\"send\"}]";
    let good = b64(&mac(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, b"key-1", signed));
    let form = "application/x-www-form-urlencoded; charset=utf-8";
    let sent = |content_type: &str, body: &str| {
        check(
            "form",
            "key-1",
            &[("x-form-signature", &good)],
            content_type,
            body,
            1_700_000_000,
        )
    };
    assert!(matches!(sent(form, body), Ok(Verdict::Run(_))));
    // The same fields in another order are the same delivery; a field changed, or added, is not.
    let reordered = "a=1&b=two%20words&mandrill_events=%5B%7B%22event%22%3A%22send%22%7D%5D";
    assert!(matches!(sent(form, reordered), Ok(Verdict::Run(_))));
    assert!(
        refusal(sent(form, &body.replace("a=1", "a=2")))
            .1
            .contains("does not match")
    );
    assert!(
        refusal(sent(form, &format!("{body}&c=3")))
            .1
            .contains("does not match")
    );
    assert_eq!(
        refusal(sent("application/json", body)),
        (
            401,
            "the delivery is not a form, whose fields its signature covers".to_owned()
        )
    );
}

#[test]
fn a_signature_s_mistakes_are_found_when_the_app_is_read() {
    let wrong = |from: &str, to: &str| {
        assert!(APP.contains(from), "{from}");
        AppDef::parse(&APP.replace(from, to), "sign.yaml").unwrap_err()
    };
    assert!(wrong("separator: \",\"", "separator: \"|\"").contains("signature.separator"));
    assert!(wrong("secret_encoding: hex", "secret_encoding: base32").contains("text, hex or base64"));
    assert!(
        wrong(
            "algorithm: hmac_sha1, encoding: base64, signed: \"{address}{form}\"",
            "algorithm: token, secret_encoding: hex"
        )
        .contains("has no such key")
    );
    assert!(
        wrong(
            "algorithm: hmac_sha1, encoding: base64, signed: \"{address}{form}\"",
            "algorithm: token, separator: \",\""
        )
        .contains("a token signature is the header alone")
    );
    assert!(wrong("{header.webhook-id}", "{header.webhook id}").contains("is not a header's name"));
    assert!(wrong("{address}{form}", "{address}{forms}").contains("{forms} is not body"));
    assert!(wrong("{query.data.id}", "{query.data id}").contains("{query.data id} is not body"));
    assert!(wrong("{query.data.id}", "{query.}").contains("is not body"));
}

#[test]
fn an_hmac_of_the_body_as_base64_an_hmac_md5_and_a_digest_holding_the_secret_are_checked() {
    let run = |r: Result<Verdict, Refused>| matches!(r, Ok(Verdict::Run(_)));
    // Follow Up Boss: HMAC-SHA256, in hex, of the body written as Base64, with the system's key.
    let body = r#"{"eventId":"e-1","event":"peopleCreated","resourceIds":[101]}"#;
    let fub = "20cc55be43e3294c50b4ce3736c286dd1bcb37ee7880c115b2eda4aef303d640";
    let sent = |secret: &str, signature: &str, body: &str| {
        check(
            "body_base64",
            secret,
            &[("fub-signature", signature)],
            "application/json",
            body,
            0,
        )
    };
    assert!(run(sent("made-up-system-key", fub, body)));
    let of_body = hex(&mac(hmac::HMAC_SHA256, b"made-up-system-key", body));
    assert!(
        refusal(sent("made-up-system-key", &of_body, body))
            .1
            .contains("does not match")
    );
    assert!(
        refusal(sent("another-key", fub, body))
            .1
            .contains("does not match")
    );
    // Patreon: HMAC-MD5 of the body, in hex, with the webhook's secret.
    let body = r#"{"data":{"id":"1"}}"#;
    let patreon = "d77a19230f2f65f8faa748d45d7b67fa";
    let sent = |secret: &str, signature: &str, body: &str| {
        check(
            "md5",
            secret,
            &[("x-patreon-signature", signature)],
            "application/json",
            body,
            0,
        )
    };
    assert!(run(sent("made-up-patreon-secret", patreon, body)));
    assert!(
        refusal(sent("made-up-patreon-secret", patreon, r#"{"data":{"id":"2"}}"#))
            .1
            .contains("does not match")
    );
    // Cloudinary's example: SHA-1, in hex, of the body, the time and the API secret run together.
    let (body, time, at) = ("{public_id: 'sample'}", "1315060510", 1_315_060_510);
    let cloudinary = "25f7e91709c858b97d688ce8da799dedb290d9ef";
    let sent = |secret: &str, at: i64| {
        check(
            "digest",
            secret,
            &[("x-cld-signature", cloudinary), ("x-cld-timestamp", time)],
            "application/json",
            body,
            at,
        )
    };
    assert!(run(sent("abcd", at)));
    assert!(
        run(sent("abcd", at + 3_000)),
        "within the hour the trigger allows"
    );
    assert!(refusal(sent("abce", at)).1.contains("does not match"));
    assert!(refusal(sent("abcd", at + 3_700)).1.contains("too long ago"));
}
