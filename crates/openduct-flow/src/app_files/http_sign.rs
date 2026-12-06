// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An HTTP step signed in with an app's credential: for a request the app has no action for. The step gives the
//! whole address, or a path from the app's address (`/repos/acme/site/issues`); the app's sign-in adds what it adds
//! to its own actions (its headers, a key in the query, a signature, a user name and password, an AWS signature), in
//! place of any the step gave of the same name. Such a credential goes only where the app does: to one of the app's
//! hosts, or to the address the credential itself names (a copy of the app on its owner's server), over https. Its
//! token is kept fresh by the HTTP step, as an app's steps keep theirs (`crate::http_step::tokens`).

use base64::Engine as _;
use openduct_expr::Value;

use super::definition::{AppDef, SignIn, host_matches};
use super::engine::{credential_env, render};
use crate::apps::Credential;
use crate::run::HttpRequest;

/// Where the app's requests go with this credential: its base address, and whether the credential gave it (a copy
/// of the app on its owner's server) rather than the app's file.
fn base_of(
    app: &AppDef,
    sign_in: &SignIn,
    credential: &Credential,
    names: &[(String, Value)],
) -> Result<(String, bool), String> {
    let given = |field: &String| {
        credential
            .fields
            .get(field)
            .map(|b| b.trim().trim_end_matches('/').to_owned())
            .filter(|b| !b.is_empty())
    };
    if let Some(base) = sign_in.url_field.as_ref().and_then(given) {
        return Ok((base, true));
    }
    if let Some(base) = app.base_url_field.as_ref().and_then(given) {
        return Ok((base, true));
    }
    let base = render(sign_in.base.as_ref().unwrap_or(&app.base), names)?;
    Ok((base.trim_end_matches('/').to_owned(), false))
}

/// Makes the step's address whole (a path is from the app's base address), and refuses one that is not the app's:
/// the credential is sent nowhere else, and over https only (but to its own address, or this machine).
fn only_the_apps_hosts(
    app: &AppDef,
    sign_in: &SignIn,
    credential: &Credential,
    names: &[(String, Value)],
    request: &mut HttpRequest,
) -> Result<(), String> {
    let (base, own) = base_of(app, sign_in, credential, names)?;
    if request.url.starts_with('/') {
        request.url = format!("{base}{}", request.url);
    }
    let url = reqwest::Url::parse(&request.url)
        .map_err(|e| format!("{:?} is not an address of {}'s: {e}", request.url, app.name))?;
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    let own_host = own
        .then(|| reqwest::Url::parse(&base).ok())
        .flatten()
        .and_then(|b| b.host_str().map(str::to_ascii_lowercase));
    if own_host.as_deref() != Some(host.as_str()) && !app.hosts.iter().any(|h| host_matches(h, &host)) {
        let hosts: Vec<String> = own_host.into_iter().chain(app.hosts.iter().cloned()).collect();
        let hosts = if hosts.is_empty() {
            "the address its credential names".to_owned()
        } else {
            hosts.join(", ")
        };
        return Err(format!(
            "a {} credential goes only to {hosts}: {host} is not one of them",
            app.name
        ));
    }
    let local = crate::effects::literal_ip(&host).is_some_and(|ip| ip.is_loopback()) || host == "localhost";
    if url.scheme() != "https" && own_host.is_none() && !local {
        return Err(format!("a {} credential is sent over https only", app.name));
    }
    Ok(())
}

/// Puts `value` in `pairs` under `name`, in place of any value of that name (a header's in any case).
fn replace(pairs: &mut Vec<(String, String)>, name: &str, value: String, any_case: bool) {
    pairs.retain(|(k, _)| {
        if any_case {
            !k.eq_ignore_ascii_case(name)
        } else {
            k != name
        }
    });
    pairs.push((name.to_owned(), value));
}

/// Adds the sign-in of `credential` (one of `app`'s) to an HTTP step's request, its address made whole first.
pub(crate) fn sign(
    app: &AppDef,
    sign_in: &SignIn,
    credential: &Credential,
    request: &mut HttpRequest,
) -> Result<(), String> {
    let names = credential_env(sign_in, credential)?;
    only_the_apps_hosts(app, sign_in, credential, &names, request)?;
    for (k, t) in &sign_in.headers {
        let v = render(t, &names)?;
        if !v.is_empty() {
            replace(&mut request.headers, &k.to_ascii_lowercase(), v, true);
        }
    }
    for (k, t) in &sign_in.query {
        let v = render(t, &names)?;
        if !v.is_empty() {
            replace(&mut request.query, k, v, false);
        }
    }
    // A signature of the query, the sign-in's own part of it included.
    if let Some(signature) = &sign_in.sign {
        let (name, value) = signature.header(&names, &request.url, &request.query)?;
        replace(&mut request.headers, &name, value, true);
    }
    if let Some((user, password)) = &sign_in.basic {
        let pair = format!("{}:{}", render(user, &names)?, render(password, &names)?);
        let basic = format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(pair));
        replace(&mut request.headers, "authorization", basic, true);
    }
    // AWS's signature covers the whole request, the step's headers and body among it: made last.
    if let Some(aws) = &sign_in.aws {
        aws.sign(&names, request, chrono::Utc::now())?;
    }
    Ok(())
}

/// Signs an HTTP step's `request` with `credential` when it is an app's ([`sign`]); `None` when it is not.
pub(crate) fn sign_http(request: &mut HttpRequest, credential: &Credential) -> Option<Result<(), String>> {
    let (app, sign_in) = super::by_credential(&credential.kind)?;
    Some(sign(app, sign_in, credential, request))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::MASK;
    use std::time::Duration;

    const APP: &str = r#"
app: acme_sign
name: Acme
category: crm
description: A stand-in.
docs: https://acme.example/docs
hosts: ["api.acme.example", "*.acme.example"]
base_url: "https://api.acme.example/v1"
sign_in:
  - id: acme_sign
    label: A key
    fields:
      - { name: key, label: The key, secret: true }
    headers: { Authorization: "Bearer {{ credential.key }}" }
actions:
  ping: { label: Ping, description: Says hello., method: GET, path: /ping }
"#;

    fn request(url: &str) -> HttpRequest {
        HttpRequest {
            read: true,
            method: "GET".to_owned(),
            url: url.to_owned(),
            headers: Vec::new(),
            query: Vec::new(),
            body: None,
            timeout: Duration::from_secs(5),
        }
    }

    fn credential(key: &str) -> Credential {
        Credential {
            kind: "acme_sign".to_owned(),
            fields: [("key".to_owned(), key.to_owned())].into(),
        }
    }

    #[test]
    fn an_app_s_credential_signs_a_request_to_the_app_s_hosts_only() {
        let app = AppDef::parse(APP, "acme.yaml").unwrap();
        let sign_in = app.sign_in("acme_sign").unwrap();
        let mut r = request("https://eu.acme.example/v1/things");
        sign(&app, sign_in, &credential("k-1"), &mut r).unwrap();
        assert_eq!(
            r.headers,
            vec![("authorization".to_owned(), "Bearer k-1".to_owned())]
        );

        // Another host never gets the key, and neither does plain http.
        let mut elsewhere = request("https://acme.example.evil.test/v1/things");
        let refused = sign(&app, sign_in, &credential("k-1"), &mut elsewhere).unwrap_err();
        assert!(refused.contains("goes only to"), "{refused}");
        assert!(elsewhere.headers.is_empty());
        let mut plain = request("http://api.acme.example/v1/things");
        assert!(
            sign(&app, sign_in, &credential("k-1"), &mut plain)
                .unwrap_err()
                .contains("https only")
        );
        assert!(plain.headers.is_empty());
    }

    #[test]
    fn a_test_run_shows_where_the_secret_would_go() {
        let app = AppDef::parse(APP, "acme.yaml").unwrap();
        let sign_in = app.sign_in("acme_sign").unwrap();
        let mut r = request("https://api.acme.example/v1/things");
        sign(&app, sign_in, &credential(MASK), &mut r).unwrap();
        assert_eq!(r.headers[0].1, format!("Bearer {MASK}"));
    }

    const SHOP: &str = r#"
app: http_shop_test
name: Shop
hosts: [api.shop.example, "*.shop.example"]
base_url: https://api.shop.example/v1
sign_in:
  - id: http_shop_test_key
    label: An API key
    fields:
      - { name: key, label: The key, secret: true }
    headers: { Authorization: "Bearer {{ credential.key }}" }
    query: { account: "{{ credential.key }}-acct" }
  - id: http_shop_test_basic
    label: A user and password
    fields:
      - { name: user, label: User }
      - { name: password, label: Password, secret: true }
    basic: { username: "{{ credential.user }}", password: "{{ credential.password }}" }
actions:
  orders: { label: Orders, method: GET, path: /orders }
"#;

    const SELF_HOSTED: &str = r#"
app: http_wiki_test
name: Wiki
hosts: [wiki.example]
base_url: https://wiki.example/api
base_url_field: url
sign_in:
  - id: http_wiki_test_token
    label: A token
    fields:
      - { name: url, label: Its address, optional: true }
      - { name: token, label: Token, secret: true }
    headers: { X-Token: "{{ credential.token }}" }
actions:
  pages: { label: Pages, method: GET, path: /pages }
"#;

    fn cred(kind: &str, fields: &[(&str, &str)]) -> Credential {
        Credential {
            kind: kind.to_owned(),
            fields: fields
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
        }
    }

    fn step_request(url: &str) -> HttpRequest {
        HttpRequest {
            read: true,
            method: "GET".to_owned(),
            url: url.to_owned(),
            headers: vec![("Authorization".to_owned(), "Bearer mine".to_owned())],
            query: vec![("account".to_owned(), "x".to_owned())],
            body: None,
            timeout: std::time::Duration::from_secs(30),
        }
    }

    #[test]
    fn an_app_s_sign_in_is_applied_to_any_of_its_addresses_in_place_of_the_step_s_own() {
        let app = AppDef::parse(SHOP, "shop.yaml").unwrap();
        let key = cred("http_shop_test_key", &[("key", "k1")]);
        let sign_in = app.sign_in("http_shop_test_key").unwrap();
        // A path: from the app's base address.
        let mut r = step_request("/reports/sales?month=11");
        sign(&app, sign_in, &key, &mut r).unwrap();
        assert_eq!(r.url, "https://api.shop.example/v1/reports/sales?month=11");
        assert_eq!(r.headers, [("authorization".to_owned(), "Bearer k1".to_owned())]);
        assert_eq!(r.query, [("account".to_owned(), "k1-acct".to_owned())]);
        // A whole address on one of its hosts (a subdomain the hosts allow).
        let mut r = step_request("https://eu.shop.example/v2/stock");
        sign(&app, sign_in, &key, &mut r).unwrap();
        assert_eq!(r.url, "https://eu.shop.example/v2/stock");
        // HTTP basic.
        let basic = cred("http_shop_test_basic", &[("user", "ann"), ("password", "pw")]);
        let mut r = step_request("/orders");
        sign(&app, app.sign_in("http_shop_test_basic").unwrap(), &basic, &mut r).unwrap();
        assert!(
            r.headers
                .contains(&("authorization".to_owned(), "Basic YW5uOnB3".to_owned()))
        );
    }

    #[test]
    fn an_app_s_credential_goes_to_no_other_host_and_only_over_https() {
        let app = AppDef::parse(SHOP, "shop.yaml").unwrap();
        let key = cred("http_shop_test_key", &[("key", "k1")]);
        let sign_in = app.sign_in("http_shop_test_key").unwrap();
        for away in [
            "https://evil.example/orders",
            "https://shop.example.evil.example/x",
            "https://api.shop.example.evil.example/x",
        ] {
            let e = sign(&app, sign_in, &key, &mut step_request(away)).unwrap_err();
            assert!(e.contains("is not one of them"), "{away}: {e}");
        }
        let e = sign(
            &app,
            sign_in,
            &key,
            &mut step_request("http://api.shop.example/v1/orders"),
        )
        .unwrap_err();
        assert!(e.contains("https only"), "{e}");
        let e = sign(&app, sign_in, &key, &mut step_request("orders")).unwrap_err();
        assert!(e.contains("is not an address of Shop's"), "{e}");
    }

    #[test]
    fn a_copy_of_the_app_on_its_owner_s_server_is_reached_at_the_address_the_credential_gives() {
        let app = AppDef::parse(SELF_HOSTED, "wiki.yaml").unwrap();
        let sign_in = app.sign_in("http_wiki_test_token").unwrap();
        let own = cred(
            "http_wiki_test_token",
            &[("url", "http://wiki.office.example:8080/"), ("token", "t1")],
        );
        let mut r = step_request("/pages/home");
        sign(&app, sign_in, &own, &mut r).unwrap();
        assert_eq!(r.url, "http://wiki.office.example:8080/pages/home");
        assert!(r.headers.contains(&("x-token".to_owned(), "t1".to_owned())));
        // Its own host, and the app's; no other.
        assert!(
            sign(
                &app,
                sign_in,
                &own,
                &mut step_request("https://wiki.example/api/x")
            )
            .is_ok()
        );
        let e = sign(&app, sign_in, &own, &mut step_request("https://other.example/x")).unwrap_err();
        assert!(e.contains("wiki.office.example, wiki.example"), "{e}");
        // Without an address of its own, the app's.
        let plain = cred("http_wiki_test_token", &[("token", "t1")]);
        let mut r = step_request("/pages");
        sign(&app, sign_in, &plain, &mut r).unwrap();
        assert_eq!(r.url, "https://wiki.example/api/pages");
    }

    #[test]
    fn a_test_run_s_credential_shows_where_its_secrets_go() {
        let app = AppDef::parse(SHOP, "shop.yaml").unwrap();
        // A test run's credential holds its secrets as ••• (Credential::masked).
        let masked = cred("http_shop_test_key", &[("key", crate::apps::MASK)]);
        let mut r = step_request("/orders");
        sign(&app, app.sign_in("http_shop_test_key").unwrap(), &masked, &mut r).unwrap();
        assert!(r.headers.contains(&(
            "authorization".to_owned(),
            format!("Bearer {}", crate::apps::MASK)
        )));
    }
}
