// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A proxy's settings and presets, each wrong one saying what to fix; who a request is from - a signed token checked
//! against keys served by the provider of `stand_in.rs` (valid, expired, for another audience or issuer, forged, of a
//! key not listed, of a key the proxy rotated to), plain headers believed from a trusted address alone; and what a
//! session is bound to.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::net::IpAddr;

use bytes::Bytes;
use hyper::Method;
use serde_json::{Value, json};

use super::*;
use crate::sign_in::settings::{self, Base, Kind};
use crate::sign_in::stand_in::Provider;

fn read(settings: Value) -> Result<Proxy, String> {
    Proxy::read(&settings)
}

fn signed(p: &Proxy) -> &Signed {
    match &p.form {
        Form::Signed(s) => s,
        Form::Headers(_) => panic!("plain headers"),
    }
}

fn plain(p: &Proxy) -> &Headers {
    match &p.form {
        Form::Headers(h) => h,
        Form::Signed(_) => panic!("a signed token"),
    }
}

#[test]
fn the_signed_presets_say_where_the_token_is_and_whose_keys_sign_it() {
    for team in [
        "example",
        "example.cloudflareaccess.com",
        "https://Example.cloudflareaccess.com/",
    ] {
        let p = read(
            json!({ "preset": "cloudflare-access", "team_domain": team, "audience": "4714c1358e65fe4b" }),
        )
        .unwrap();
        let s = signed(&p);
        assert_eq!(s.header, "cf-access-jwt-assertion");
        assert_eq!(s.issuer, "https://example.cloudflareaccess.com", "{team}");
        assert_eq!(
            s.keys_url,
            "https://example.cloudflareaccess.com/cdn-cgi/access/certs"
        );
        assert_eq!(s.audiences, ["4714c1358e65fe4b"]);
        assert_eq!(s.claims[3], "custom.groups");
        assert_eq!(p.sign_out.as_deref(), Some("/cdn-cgi/access/logout"));
        assert!(!p.names_its_addresses());
    }
    let p = read(json!({ "preset": "google-iap", "audience": "/projects/12/global/backendServices/34" }))
        .unwrap();
    let s = signed(&p);
    assert_eq!(
        (s.header.as_str(), s.issuer.as_str(), s.keys_url.as_str()),
        (
            "x-goog-iap-jwt-assertion",
            "https://cloud.google.com/iap",
            "https://www.gstatic.com/iap/verify/public_key-jwk"
        )
    );
    assert_eq!(p.sign_out, None);
    let p = read(json!({ "preset": "pomerium", "domain": "flows.example.com" })).unwrap();
    let s = signed(&p);
    assert_eq!(s.header, "x-pomerium-jwt-assertion");
    assert_eq!(s.issuer, "flows.example.com");
    assert_eq!(s.audiences, ["flows.example.com"]);
    assert_eq!(
        s.keys_url,
        "https://flows.example.com/.well-known/pomerium/jwks.json"
    );
    assert_eq!(p.sign_out.as_deref(), Some("/.pomerium/sign_out"));
    // Any setting a preset gives may be given instead.
    let p = read(json!({
        "preset": "pomerium", "domain": "flows.example.com", "issuer": "authenticate.example.com",
        "audience": ["flows.example.com", "flows.internal"], "sign_out_url": "https://auth.example.com/logout",
        "trusted_proxies": ["10.0.0.5", "10.0.1.0/24"],
    }))
    .unwrap();
    assert_eq!(signed(&p).issuer, "authenticate.example.com");
    assert_eq!(signed(&p).audiences.len(), 2);
    assert_eq!(p.sign_out.as_deref(), Some("https://auth.example.com/logout"));
    assert!(p.names_its_addresses());
    // By hand.
    let p = read(json!({
        "header": "X-Auth-Assertion", "issuer": "https://auth.example.com", "audience": "openduct",
        "keys_url": "https://auth.example.com/jwks.json", "groups_claim": "roles", "subject_claim": "uid",
    }))
    .unwrap();
    let s = signed(&p);
    assert_eq!(s.header, "x-auth-assertion");
    assert_eq!(s.claims, ["uid", "email", "name", "roles"].map(str::to_owned));
    assert_eq!(p.headers(), ["x-auth-assertion"]);
    // A token passed on as `Authorization: Bearer` (a proxy that passes the ID token on).
    assert!(
        read(
            json!({ "header": "Authorization", "issuer": "https://a.example.com", "audience": "o",
            "keys_url": "https://a.example.com/k" })
        )
        .is_ok()
    );
}

#[test]
fn the_plain_presets_name_their_headers_and_need_the_proxy_s_addresses() {
    let trusted = json!(["10.0.0.5"]);
    for (preset, user, email, name, groups, out) in [
        (
            "remote-user",
            "remote-user",
            Some("remote-email"),
            Some("remote-name"),
            Some("remote-groups"),
            None,
        ),
        (
            "oauth2-proxy",
            "x-auth-request-user",
            Some("x-auth-request-email"),
            None,
            Some("x-auth-request-groups"),
            Some("/oauth2/sign_out"),
        ),
        (
            "x-forwarded-user",
            "x-forwarded-user",
            Some("x-forwarded-email"),
            None,
            Some("x-forwarded-groups"),
            None,
        ),
        (
            "tailscale",
            "tailscale-user-login",
            Some("tailscale-user-login"),
            Some("tailscale-user-name"),
            None,
            None,
        ),
    ] {
        let p = read(json!({ "preset": preset, "trusted_proxies": trusted })).unwrap();
        let h = plain(&p);
        assert_eq!(
            (
                h.user.as_str(),
                h.email.as_deref(),
                h.name.as_deref(),
                h.groups.as_deref()
            ),
            (user, email, name, groups),
            "{preset}"
        );
        assert_eq!(p.sign_out.as_deref(), out, "{preset}");
        assert!(matches!(p.form, Form::Headers(_)));
        // Without the proxy's addresses: refused, saying why.
        let why = read(json!({ "preset": preset })).unwrap_err();
        assert!(
            why.starts_with("trusted_proxies:") && why.contains("anyone could send"),
            "{preset}: {why}"
        );
    }
    // By hand, and a preset's header named otherwise.
    let p = read(json!({
        "user_header": "X-authentik-uid", "email_header": "X-authentik-email", "name_header": "X-authentik-name",
        "groups_header": "X-authentik-groups", "groups_separator": "|", "trusted_proxies": "10.0.0.5, 10.0.0.6",
    }))
    .unwrap();
    assert_eq!(plain(&p).user, "x-authentik-uid");
    assert_eq!(plain(&p).separator, '|');
    assert_eq!(
        p.headers(),
        [
            "x-authentik-uid",
            "x-authentik-email",
            "x-authentik-name",
            "x-authentik-groups"
        ]
    );
    let p = read(json!({ "preset": "remote-user", "groups_header": "X-Groups", "trusted_proxies": trusted }))
        .unwrap();
    assert_eq!(plain(&p).groups.as_deref(), Some("x-groups"));
}

#[test]
fn a_wrong_proxy_setting_says_what_to_fix() {
    let trusted = json!(["10.0.0.5"]);
    for (settings, says) in [
        (json!({}), "preset: cloudflare-access"),
        (json!({ "preset": "nginx" }), "not \"nginx\""),
        (json!({ "colour": "blue" }), "unknown field"),
        (
            json!({ "preset": "cloudflare-access", "audience": "x" }),
            "team_domain",
        ),
        (
            json!({ "preset": "cloudflare-access", "team_domain": "example" }),
            "Application Audience (AUD) tag",
        ),
        (json!({ "preset": "google-iap" }), "backendServices"),
        (json!({ "preset": "pomerium" }), "domain:"),
        (
            json!({ "preset": "google-iap", "team_domain": "x", "audience": "a" }),
            "team_domain: for preset: cloudflare-access",
        ),
        (
            json!({ "preset": "remote-user", "domain": "x", "trusted_proxies": trusted }),
            "domain: for preset: pomerium",
        ),
        (
            json!({ "preset": "remote-user", "issuer": "x", "trusted_proxies": trusted }),
            "for a signed token",
        ),
        (
            json!({ "preset": "google-iap", "user_header": "X-User" }),
            "for plain headers",
        ),
        (
            json!({ "header": "X-T", "user_header": "X-User", "trusted_proxies": trusted }),
            "not both",
        ),
        (
            json!({ "header": "X-T", "audience": "a", "keys_url": "https://a.example.com/k" }),
            "issuer:",
        ),
        (
            json!({ "header": "X-T", "issuer": "i", "keys_url": "https://a.example.com/k" }),
            "audience:",
        ),
        (
            json!({ "header": "X-T", "issuer": "i", "audience": "a" }),
            "keys_url:",
        ),
        (
            json!({ "header": "X-T", "issuer": "i", "audience": "a", "keys_url": "http://keys.example.com/k" }),
            "https://",
        ),
        (
            json!({ "issuer": "i", "audience": "a", "keys_url": "https://a.example.com/k" }),
            "header:",
        ),
        (
            json!({ "header": "X Bad", "issuer": "i", "audience": "a", "keys_url": "https://a.example.com/k" }),
            "a header's name",
        ),
        (
            json!({ "header": "Cookie", "issuer": "i", "audience": "a", "keys_url": "https://a.example.com/k" }),
            "the studio reads for itself",
        ),
        (
            json!({ "user_header": "X-OpenDuct-Workspace", "trusted_proxies": trusted }),
            "the studio reads for itself",
        ),
        (
            json!({ "user_header": "Authorization", "trusted_proxies": trusted }),
            "the studio reads for itself",
        ),
        (
            json!({ "email_header": "X-Email", "trusted_proxies": trusted }),
            "user_header:",
        ),
        (
            json!({ "preset": "remote-user", "trusted_proxies": ["0.0.0.0/0"] }),
            "every address",
        ),
        (
            json!({ "preset": "remote-user", "trusted_proxies": ["::/0"] }),
            "every address",
        ),
        (
            json!({ "preset": "remote-user", "trusted_proxies": ["proxy.example.com"] }),
            "not an address",
        ),
        (
            json!({ "preset": "remote-user", "trusted_proxies": trusted, "groups_separator": "ab" }),
            "groups_separator",
        ),
        (
            json!({ "preset": "remote-user", "trusted_proxies": trusted, "sign_out_url": "//evil.example.com" }),
            "sign_out_url",
        ),
        (
            json!({ "preset": "remote-user", "trusted_proxies": trusted, "sign_out_url": "javascript:alert(1)" }),
            "sign_out_url",
        ),
        (
            json!({ "preset": "remote-user", "trusted_proxies": trusted, "sign_out_url": "http://auth.example.com/x" }),
            "sign_out_url",
        ),
    ] {
        let why = read(settings.clone()).unwrap_err();
        assert!(why.contains(says), "{settings}: {why}");
    }
    assert!(
        read(
            json!({ "preset": "remote-user", "trusted_proxies": trusted, "sign_out_url": "/logout?rd=%2F" })
        )
        .is_ok()
    );
}

#[test]
fn a_proxy_needs_no_studio_address_and_is_the_only_one() {
    let proxy = |id: &str| {
        json!({ "id": id, "name": "The proxy", "proxy": { "preset": "remote-user", "trusted_proxies": ["127.0.0.1"] },
            "roles": [{ "group": "*", "workspace": "Everyone", "role": "viewer" }] })
    };
    let read = settings::parse(&json!({ "providers": [proxy("edge")] }), None).unwrap();
    assert_eq!(read[0].kind_name(), "proxy");
    assert!(matches!(read[0].kind, Kind::Proxy(_)));
    let base = Base {
        url: "https://flows.example.com".to_owned(),
    };
    let why = settings::parse(
        &json!({ "providers": [proxy("edge"), proxy("other")] }),
        Some(&base),
    )
    .unwrap_err();
    assert!(why.contains("one proxy provider at most"), "{why}");
    // The other kinds still need it.
    let ldap = json!({ "id": "corp", "name": "Corp",
        "ldap": { "url": "ldaps://dc1.example.com", "user_base": "dc=example,dc=com" },
        "roles": [{ "group": "*", "workspace": "Everyone", "role": "viewer" }] });
    let why = settings::parse(&json!({ "providers": [proxy("edge"), ldap] }), None).unwrap_err();
    assert!(why.contains("--studio-url"), "{why}");
}

fn request(peer: &str, headers: &[(&str, &str)]) -> Call {
    Call {
        method: Method::GET,
        path: "/api/session".into(),
        query: String::new(),
        peer: peer.parse::<IpAddr>().unwrap(),
        cookie: None,
        csrf: None,
        workspace: None,
        body: Value::Null,
        raw: Bytes::new(),
        content_type: String::new(),
        headers: headers
            .iter()
            .map(|(k, v)| (k.to_ascii_lowercase(), (*v).to_owned()))
            .collect(),
        host: "localhost".into(),
        proxy: None,
    }
}

fn person(seen: Seen) -> Identity {
    match seen {
        Seen::Person(identity) => identity,
        other => panic!("not a person: {other:?}"),
    }
}

fn refused(seen: Seen) -> Refused {
    match seen {
        Seen::Refused(why) => why,
        other => panic!("not refused: {other:?}"),
    }
}

#[tokio::test]
async fn plain_headers_are_believed_from_the_proxy_s_addresses_alone() {
    let p = read(json!({ "preset": "remote-user", "trusted_proxies": ["10.0.0.0/24", "::1"] })).unwrap();
    let headers = [
        ("Remote-User", "ann"),
        ("Remote-Email", "Ann@Example.com"),
        ("Remote-Name", "Ann Lée"),
        ("Remote-Groups", "Admins, /engineering,,  Data "),
    ];
    let ann = person(p.seen("edge", &request("10.0.0.7", &headers)).await);
    assert_eq!(
        ann,
        Identity {
            subject: "ann".to_owned(),
            email: "ann@example.com".to_owned(),
            email_trusted: true,
            name: "Ann Lée".to_owned(),
            groups: Groups::Known(vec![
                "admins".to_owned(),
                "engineering".to_owned(),
                "data".to_owned()
            ]),
            name_id: None,
            session: None,
        }
    );
    assert!(matches!(
        p.seen("edge", &request("::1", &headers)).await,
        Seen::Person(_)
    ));
    // An IPv4 address written in IPv6, as a dual-stack listener sees it.
    assert!(matches!(
        p.seen("edge", &request("::ffff:10.0.0.9", &headers)).await,
        Seen::Person(_)
    ));
    // From anywhere else: ignored, and each address logged once.
    for peer in ["203.0.113.7", "10.0.1.7", "203.0.113.7", "127.0.0.1"] {
        assert_eq!(
            p.seen("edge", &request(peer, &headers)).await,
            Seen::Nobody,
            "{peer}"
        );
    }
    assert_eq!(p.ignored.lock().unwrap().len(), 3);
    // No headers of the proxy's: no one.
    assert_eq!(p.seen("edge", &request("10.0.0.7", &[])).await, Seen::Nobody);
    // Groups or an address without a name: no one either.
    assert_eq!(
        p.seen("edge", &request("10.0.0.7", &[("Remote-Groups", "admins")]))
            .await,
        Seen::Nobody
    );
    // A name that is an address, with no address header: the address too.
    let only = person(
        p.seen("edge", &request("10.0.0.7", &[("Remote-User", "Bo@Example.com")]))
            .await,
    );
    assert_eq!(
        (only.subject.as_str(), only.email.as_str()),
        ("Bo@Example.com", "bo@example.com")
    );
}

#[tokio::test]
async fn plain_headers_sent_twice_or_wrong_are_refused() {
    let p = read(json!({ "preset": "remote-user", "trusted_proxies": ["10.0.0.1"] })).unwrap();
    // A header the client sent, and the proxy's beside it: never one of them picked.
    let why = refused(
        p.seen(
            "edge",
            &request(
                "10.0.0.1",
                &[
                    ("Remote-User", "ann"),
                    ("Remote-Groups", "admins"),
                    ("Remote-Groups", "staff"),
                ],
            ),
        )
        .await,
    );
    assert!(
        why.detail.contains("remote-groups came more than once"),
        "{why:?}"
    );
    assert!(why.words.contains("ask your administrator"));
    let long = "x".repeat(300);
    for headers in [[("Remote-User", long.as_str())], [("Remote-User", "ann\u{7}")]] {
        let why = refused(p.seen("edge", &request("10.0.0.1", &headers)).await);
        assert!(why.detail.contains("holds what no proxy writes"), "{why:?}");
    }
}

fn claims(provider: &Provider, extra: &Value) -> Value {
    let t = crate::model::now();
    let mut claims = json!({
        "iss": provider.issuer, "aud": "openduct-proxy", "sub": "user-7", "iat": t, "exp": t + 300,
        "email": "Ann@Example.com", "name": "Ann Lee", "groups": ["Engineering"],
    });
    for (k, v) in extra.as_object().unwrap() {
        claims[k] = v.clone();
    }
    claims
}

fn signed_proxy(provider: &Provider, extra: &Value) -> Proxy {
    let mut settings = json!({
        "header": "X-Proxy-Assertion", "issuer": provider.issuer, "audience": "openduct-proxy",
        "keys_url": provider.keys_url(),
    });
    for (k, v) in extra.as_object().unwrap() {
        settings[k] = v.clone();
    }
    read(settings).unwrap()
}

#[tokio::test]
async fn a_signed_token_is_checked_on_every_request() {
    let provider = Provider::start().await;
    let p = signed_proxy(&provider, &json!({}));
    let seen = |token: String| {
        let p = &p;
        async move {
            p.seen("edge", &request("203.0.113.7", &[("X-Proxy-Assertion", &token)]))
                .await
        }
    };
    let ann = person(seen(provider.sign(&claims(&provider, &json!({})), false)).await);
    assert_eq!(
        (
            ann.subject.as_str(),
            ann.email.as_str(),
            ann.name.as_str(),
            ann.email_trusted
        ),
        ("user-7", "ann@example.com", "Ann Lee", true)
    );
    assert_eq!(ann.groups, Groups::Known(vec!["engineering".to_owned()]));
    // As `Bearer <token>` too.
    let bearer = format!("Bearer {}", provider.sign(&claims(&provider, &json!({})), false));
    assert!(matches!(seen(bearer).await, Seen::Person(_)));
    let t = crate::model::now();
    for (extra, says) in [
        (json!({ "exp": t - 3600, "iat": t - 7200 }), "it has expired"),
        (json!({ "aud": "someone-else" }), "another audience"),
        (
            json!({ "iss": "https://evil.example.com" }),
            "issued by someone else",
        ),
        (json!({ "nbf": t + 3600 }), "not valid yet"),
    ] {
        let why = refused(seen(provider.sign(&claims(&provider, &extra), false)).await);
        assert!(why.detail.contains(says), "{extra}: {why:?}");
        assert!(why.words.contains("could not be checked"), "{why:?}");
    }
    // Within a minute's leeway, an expired token still passes (clocks differ).
    assert!(matches!(
        seen(provider.sign(&claims(&provider, &json!({ "exp": t - 20 })), false)).await,
        Seen::Person(_)
    ));
    // A signature that is not the proxy's: the token changed after it was signed.
    let token = provider.sign(&claims(&provider, &json!({})), false);
    let mut parts: Vec<&str> = token.split('.').collect();
    let forged_claims = {
        use base64::Engine as _;
        B64.encode(claims(&provider, &json!({ "sub": "admin" })).to_string())
    };
    parts[1] = &forged_claims;
    let why = refused(seen(parts.join(".")).await);
    assert!(why.detail.contains("signature is not the provider's"), "{why:?}");
    // Signed with a key the proxy does not list: its keys are read again, and the token still refused.
    let why = refused(seen(provider.sign(&claims(&provider, &json!({})), true)).await);
    assert!(why.detail.contains("a key the proxy does not list"), "{why:?}");
    // Signed with HMAC, or not at all: never taken.
    let hmac = jsonwebtoken::encode(
        &jsonwebtoken::Header::new(jsonwebtoken::Algorithm::HS256),
        &claims(&provider, &json!({})),
        &jsonwebtoken::EncodingKey::from_secret(b"anything").unwrap(),
    )
    .unwrap();
    assert!(refused(seen(hmac).await).detail.contains("which is not taken"));
    assert!(
        refused(seen("not-a-token".to_owned()).await)
            .detail
            .contains("not a signed token")
    );
    // A token naming no person (a service token's): no one.
    assert_eq!(
        seen(provider.sign(&claims(&provider, &json!({ "sub": "" })), false)).await,
        Seen::Nobody
    );
    // Twice: refused.
    let one = provider.sign(&claims(&provider, &json!({})), false);
    let why = refused(
        p.seen(
            "edge",
            &request(
                "203.0.113.7",
                &[("x-proxy-assertion", &one), ("x-proxy-assertion", &one)],
            ),
        )
        .await,
    );
    assert!(why.detail.contains("more than once"), "{why:?}");
}

#[tokio::test]
async fn a_proxy_s_new_key_is_read_when_a_token_names_it() {
    let provider = Provider::start().await;
    let p = signed_proxy(&provider, &json!({}));
    let seen = |token: String| {
        let p = &p;
        async move {
            p.seen("edge", &request("10.0.0.1", &[("x-proxy-assertion", &token)]))
                .await
        }
    };
    assert!(matches!(
        seen(provider.sign(&claims(&provider, &json!({})), false)).await,
        Seen::Person(_)
    ));
    let reads = |p: &Provider| p.log().iter().filter(|l| *l == "jwks").count();
    assert_eq!(reads(&provider), 1);
    // The same keys serve the next tokens: not read again.
    assert!(matches!(
        seen(provider.sign(&claims(&provider, &json!({})), false)).await,
        Seen::Person(_)
    ));
    assert_eq!(reads(&provider), 1);
    provider.rotate("k2");
    assert!(matches!(
        seen(provider.sign(&claims(&provider, &json!({})), false)).await,
        Seen::Person(_)
    ));
    assert_eq!(reads(&provider), 2, "read again for the key it names");
    // Unknown keys again within the minute: the set is not read again for them.
    let _ = seen(provider.sign(&claims(&provider, &json!({})), true)).await;
    let _ = seen(provider.sign(&claims(&provider, &json!({})), true)).await;
    assert_eq!(reads(&provider), 2);
}

#[tokio::test]
async fn a_signed_token_from_an_address_not_named_is_ignored_when_addresses_are_named() {
    let provider = Provider::start().await;
    let p = signed_proxy(&provider, &json!({ "trusted_proxies": ["10.0.0.1"] }));
    let token = provider.sign(&claims(&provider, &json!({})), false);
    let from = |peer: &'static str| request(peer, &[("x-proxy-assertion", &token)]);
    assert!(matches!(p.seen("edge", &from("10.0.0.1")).await, Seen::Person(_)));
    assert_eq!(p.seen("edge", &from("203.0.113.7")).await, Seen::Nobody);
}

#[tokio::test]
async fn groups_are_read_from_a_claim_s_path() {
    let provider = Provider::start().await;
    let p = signed_proxy(&provider, &json!({ "groups_claim": "custom.groups" }));
    let token = provider.sign(
        &claims(&provider, &json!({ "custom": { "groups": ["Admins", "Data"] } })),
        false,
    );
    let ann = person(
        p.seen("edge", &request("10.0.0.1", &[("x-proxy-assertion", &token)]))
            .await,
    );
    assert_eq!(
        ann.groups,
        Groups::Known(vec!["admins".to_owned(), "data".to_owned()])
    );
    // A claim whose name has a dot is read as it is first.
    let claims = json!({ "https://example.com/groups": ["x"], "a": { "b": "deep" } })
        .as_object()
        .unwrap()
        .clone();
    assert_eq!(claim(&claims, "https://example.com/groups"), Some(&json!(["x"])));
    assert_eq!(claim(&claims, "a.b"), Some(&json!("deep")));
    assert_eq!(claim(&claims, "a.c"), None);
}

#[test]
fn a_session_is_bound_to_who_the_proxy_says_the_person_is() {
    let ann = Identity {
        subject: "ann".to_owned(),
        email: "ann@example.com".to_owned(),
        email_trusted: true,
        name: "Ann".to_owned(),
        groups: Groups::Known(vec!["b".to_owned(), "a".to_owned()]),
        name_id: None,
        session: None,
    };
    let bound = binding("edge", &ann);
    assert!(
        bound
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
        "{bound}"
    );
    // The same groups in another order: the same.
    let mut same = ann.clone();
    same.groups = Groups::Known(vec!["a".to_owned(), "b".to_owned(), "a".to_owned()]);
    assert_eq!(binding("edge", &same), bound);
    // Another person, other groups, another address, another provider: another.
    let changed = |f: &dyn Fn(&mut Identity)| {
        let mut other = ann.clone();
        f(&mut other);
        binding("edge", &other)
    };
    assert_ne!(changed(&|i| i.subject = "bob".to_owned()), bound);
    assert_ne!(
        changed(&|i| i.groups = Groups::Known(vec!["a".to_owned()])),
        bound
    );
    assert_ne!(changed(&|i| i.email = "ann@elsewhere.example".to_owned()), bound);
    assert_ne!(binding("other", &ann), bound);
    // Parts are never run together: "ab" + "c" is not "a" + "bc".
    let mut one = ann.clone();
    one.subject = "ab".to_owned();
    one.email = "c".to_owned();
    let mut two = ann.clone();
    two.subject = "a".to_owned();
    two.email = "bc".to_owned();
    assert_ne!(binding("edge", &one), binding("edge", &two));
}
