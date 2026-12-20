// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The ways an app signs in beyond a key and the vendor's one OAuth address: a sign-in at a service of one's own,
//! whose addresses the credential names; each checked for where it may send a secret.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use std::collections::BTreeMap;

use super::AppDef;
use super::oauth;
use crate::apps::Credential;

fn credential(kind: &str, fields: &[(&str, &str)]) -> Credential {
    Credential {
        kind: kind.to_owned(),
        fields: fields
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect::<BTreeMap<_, _>>(),
    }
}

fn body_of(r: &crate::run::HttpRequest) -> String {
    String::from_utf8(r.body.clone().unwrap().1).unwrap()
}

/// A help desk each customer runs at an address of their own, hosted (`*.desk.example`) or self-hosted (`url`).
const DESK: &str = r#"
app: desk_test
name: Desk
hosts: ["*.desk.example"]
base_url: "https://{{ credential.instance }}.desk.example/api"
base_url_field: url
sign_in:
  - id: desk_test
    label: Sign in at your Desk
    fields:
      - { name: instance, label: Your Desk's name }
      - { name: client_id, label: The client's id }
      - { name: client_secret, label: The client's secret, secret: true }
    oauth2:
      authorize: "https://{{ credential.instance }}.desk.example/oauth/authorize"
      token: "https://{{ credential.instance }}.desk.example/oauth/token"
      scopes: [tickets]
    headers: { Authorization: "Bearer {{ credential.access_token }}" }
  - id: desk_test_own
    label: Sign in at a Desk of your own
    fields:
      - { name: url, label: Its address }
      - { name: client_id, label: The client's id }
      - { name: client_secret, label: The client's secret, secret: true }
    oauth2:
      authorize: "{{ credential.url }}/oauth/authorize"
      token: "{{ credential.url }}/oauth/token"
    headers: { Authorization: "Bearer {{ credential.access_token }}" }
actions:
  tickets: { label: Tickets, method: GET, path: /tickets }
"#;

#[test]
fn a_sign_in_at_an_instance_goes_to_the_address_the_credential_names() {
    let app = AppDef::parse(DESK, "desk.yaml").unwrap();
    let sign_in = app.sign_in("desk_test").unwrap();
    let o = sign_in.oauth2.as_ref().unwrap();
    assert!(o.own_client);
    assert_eq!(sign_in.asked, ["instance", "client_id", "client_secret"]);
    let c = credential(
        "desk_test",
        &[
            ("instance", "acme"),
            ("client_id", "cid"),
            ("client_secret", "hush-hush"),
        ],
    );
    let url = oauth::authorize_url(
        o,
        &c,
        "cid",
        "https://flows.example.com/oauth/callback",
        "s",
        "ch",
    )
    .unwrap();
    assert!(
        url.starts_with("https://acme.desk.example/oauth/authorize?response_type=code&client_id=cid"),
        "{url}"
    );
    assert!(url.contains("scope=tickets"), "{url}");
    let r = oauth::exchange(
        o,
        &c,
        "cid",
        "hush-hush",
        "code-1",
        "https://flows.example.com/oauth/callback",
        "v",
    )
    .unwrap();
    assert_eq!(r.url, "https://acme.desk.example/oauth/token");
    // The client is the credential's own: no registration of the install's is asked for, or used.
    assert_eq!(
        oauth::client(sign_in, &c, None).unwrap(),
        ("cid".to_owned(), "hush-hush".to_owned())
    );
    let mut connected = c.clone();
    connected
        .fields
        .insert("refresh_token".to_owned(), "r1".to_owned());
    let r = oauth::refresh(sign_in, &connected, None).unwrap();
    assert_eq!(r.url, "https://acme.desk.example/oauth/token");
    let body = body_of(&r);
    assert!(
        body.contains("grant_type=refresh_token")
            && body.contains("client_id=cid")
            && body.contains("client_secret=hush-hush"),
        "{body}"
    );
    // A field that steers the person, or the secret, elsewhere is refused before anything is sent.
    let away = credential(
        "desk_test",
        &[
            ("instance", "evil.example/x?"),
            ("client_id", "cid"),
            ("client_secret", "hush-hush"),
            ("refresh_token", "r1"),
        ],
    );
    for refused in [
        oauth::authorize_url(o, &away, "cid", "https://f.example/oauth/callback", "s", "ch").unwrap_err(),
        oauth::exchange(
            o,
            &away,
            "cid",
            "hush-hush",
            "code-1",
            "https://f.example/oauth/callback",
            "v",
        )
        .unwrap_err(),
        oauth::refresh(sign_in, &away, None).unwrap_err(),
    ] {
        assert!(
            refused.contains("evil.example") && refused.contains("not one of the app's hosts"),
            "{refused}"
        );
        assert!(
            !refused.contains("hush-hush"),
            "the secret is not in what is said: {refused}"
        );
    }
}

#[test]
fn a_sign_in_at_a_service_of_one_s_own_goes_only_to_the_address_the_credential_gives() {
    let app = AppDef::parse(DESK, "desk.yaml").unwrap();
    let sign_in = app.sign_in("desk_test_own").unwrap();
    let o = sign_in.oauth2.as_ref().unwrap();
    let own = |url: &str| {
        credential(
            "desk_test_own",
            &[("url", url), ("client_id", "cid"), ("client_secret", "hush-hush")],
        )
    };
    let c = own("https://desk.acme.example");
    assert_eq!(
        oauth::exchange(
            o,
            &c,
            "cid",
            "hush-hush",
            "code-1",
            "https://f.example/oauth/callback",
            "v"
        )
        .unwrap()
        .url,
        "https://desk.acme.example/oauth/token"
    );
    assert!(
        oauth::authorize_url(o, &c, "cid", "https://f.example/oauth/callback", "s", "ch")
            .unwrap()
            .starts_with("https://desk.acme.example/oauth/authorize?")
    );
    // Over https only (this machine apart, for a stand-in), and nothing that is not an address.
    for (url, why) in [
        ("http://desk.acme.example", "https"),
        ("desk.acme.example", "not an address"),
        ("", "not an address"),
    ] {
        let e = oauth::refresh(
            sign_in,
            &{
                let mut c = own(url);
                c.fields.insert("refresh_token".to_owned(), "r1".to_owned());
                c
            },
            None,
        )
        .unwrap_err();
        assert!(e.contains(why), "{url}: {e}");
    }
    assert!(
        oauth::exchange(
            o,
            &own("http://127.0.0.1:9"),
            "cid",
            "hush-hush",
            "c",
            "http://f/oauth/callback",
            "v"
        )
        .is_ok(),
        "a stand-in on this machine"
    );
}

#[test]
fn a_sign_in_s_addresses_that_name_fields_are_checked_when_the_app_is_read() {
    let wrong = |from: &str, to: &str| AppDef::parse(&DESK.replace(from, to), "desk.yaml").unwrap_err();
    // Fields are for a sign-in whose addresses name them.
    let e = wrong(
        "authorize: \"https://{{ credential.instance }}.desk.example/oauth/authorize\"\n      token: \"https://{{ credential.instance }}.desk.example/oauth/token\"",
        "authorize: \"https://desk.example/oauth/authorize\"\n      token: \"https://desk.example/oauth/token\"",
    );
    assert!(e.contains("has no fields"), "{e}");
    let e = wrong(
        "authorize: \"{{ credential.url }}/oauth/authorize\"",
        "authorize: \"http://{{ credential.url }}/oauth/authorize\"",
    );
    assert!(e.contains("oauth2.authorize: an https:// address"), "{e}");
    let e = wrong(
        "token: \"{{ credential.url }}/oauth/token\"",
        "token: \"{{ input.url }}/oauth/token\"",
    );
    assert!(e.contains("oauth2.token: reads input"), "{e}");
    // A client of the credential's own is both its id and its secret.
    let e = wrong(
        "      - { name: url, label: Its address }\n      - { name: client_id, label: The client's id }\n",
        "      - { name: url, label: Its address }\n",
    );
    assert!(e.contains("both a client_id and a client_secret"), "{e}");
    // With neither hosts nor an address of the credential's own, there is nothing to check a filled-in address
    // against.
    let e = AppDef::parse(
        &DESK
            .replace("hosts: [\"*.desk.example\"]\n", "")
            .replace("base_url_field: url\n", ""),
        "desk.yaml",
    )
    .unwrap_err();
    assert!(e.contains("hosts"), "{e}");
}

/// A CRM whose token answer says where the account's requests go.
const CRM: &str = r#"
app: crm_test
name: Crm
hosts: ["*.crm.example"]
base_url: "{{ credential.api_domain }}/api/v2"
sign_in:
  - id: crm_test
    label: Sign in with Crm
    oauth2:
      authorize: https://oauth.crm.example/authorize
      token: https://oauth.crm.example/token
      keep: { api_domain: value.api_domain, company: "string(value.company.id)" }
    headers: { Authorization: "Bearer {{ credential.access_token }}" }
actions:
  deals: { label: Deals, method: GET, path: /deals }
"#;

#[test]
fn what_a_token_answer_says_beside_the_token_is_kept_and_read_by_later_requests() {
    use openduct_expr::Value;
    use serde_json::json;
    let app = AppDef::parse(CRM, "crm.yaml").unwrap();
    let sign_in = app.sign_in("crm_test").unwrap();
    // The kept fields are the credential's, and not for a person to type: only the client of their app is.
    assert!(
        sign_in
            .fields
            .iter()
            .any(|f| f.name == "api_domain" && f.optional)
    );
    assert_eq!(sign_in.asked, ["client_id", "client_secret"]);
    let before = credential("crm_test", &[("refresh_token", "r1")]);
    let answer = |body: serde_json::Value| Value::from_json(&json!({ "status": 200, "body": body }));
    let got = oauth::tokens_of(
        sign_in,
        &answer(json!({
            "access_token": "at-1", "expires_in": 3600,
            "api_domain": "https://acme.crm.example", "company": { "id": 77 },
        })),
        &before,
    )
    .unwrap();
    assert_eq!(got["api_domain"], "https://acme.crm.example");
    assert_eq!(got["company"], "77");
    assert_eq!(
        got["refresh_token"], "r1",
        "a refresh token not sent again is kept"
    );
    let mut connected = before.clone();
    connected.fields.extend(got);
    let (_, deals) = app.action(Some("deals")).unwrap();
    let r = super::request(&app, deals, &connected, &Value::Null, &Value::Null).unwrap();
    assert_eq!(r.url, "https://acme.crm.example/api/v2/deals");

    // A renewal that says it again keeps the new one; one that does not leaves what was kept.
    let moved = oauth::tokens_of(
        sign_in,
        &answer(json!({ "access_token": "at-2", "api_domain": "https://eu.crm.example" })),
        &connected,
    )
    .unwrap();
    assert_eq!(moved["api_domain"], "https://eu.crm.example");
    let silent = oauth::tokens_of(sign_in, &answer(json!({ "access_token": "at-3" })), &connected).unwrap();
    assert!(!silent.contains_key("api_domain") && !silent.contains_key("company"));

    // What was kept is still only an address of the app's, over https: an answer cannot send the token elsewhere.
    for (kept, why) in [
        ("https://evil.example", "not one of the app's hosts"),
        ("http://acme.crm.example", "not asked over https"),
        ("acme.crm.example", "is not an address"),
    ] {
        let mut c = connected.clone();
        c.fields.insert("api_domain".to_owned(), kept.to_owned());
        let e = super::request(&app, deals, &c, &Value::Null, &Value::Null).unwrap_err();
        assert!(e.contains(why), "{kept}: {e}");
    }
    // A kept field is not the token's own, and reads the answer alone.
    let wrong = |from: &str, to: &str| AppDef::parse(&CRM.replace(from, to), "crm.yaml").unwrap_err();
    assert!(
        wrong("api_domain: value.api_domain", "access_token: value.other").contains("not the token's own")
    );
    assert!(
        wrong(
            "api_domain: value.api_domain",
            "api_domain: credential.api_domain"
        )
        .contains("reads credential")
    );
}

/// A board that gives a token for a name and a password, at the hosted address or a server of one's own.
const BOARD: &str = r#"
app: board_test
name: Board
hosts: [api.board.example]
base_url: https://api.board.example/v1
base_url_field: url
sign_in:
  - id: board_test
    label: A user name and password
    fields:
      - { name: username, label: The user name }
      - { name: password, label: The password, secret: true }
    login:
      url: https://api.board.example/v1/auth
      send: { type: normal, username: "{{ credential.username }}", password: "{{ credential.password }}" }
      token: value.auth_token
      lasts: 12h
      keep: { user_id: "string(value.id)" }
    headers: { Authorization: "Bearer {{ credential.access_token }}" }
  - id: board_test_own
    label: A database's account, on a server of your own
    fields:
      - { name: url, label: The server's address }
      - { name: database, label: The database }
      - { name: username, label: The account's name }
      - { name: password, label: The password, secret: true }
    login:
      url: "{{ credential.url }}/databases/{{ credential.database }}/sessions"
      basic: { username: "{{ credential.username }}", password: "{{ credential.password }}" }
      token: value.response.token
      expires_in: value.response.lasts
    headers: { Authorization: "Bearer {{ credential.access_token }}" }
actions:
  cards: { label: Cards, method: GET, path: /cards }
"#;

#[test]
fn a_name_and_a_password_are_traded_for_a_token_that_is_asked_for_again_as_it_runs_out() {
    use openduct_expr::Value;
    use serde_json::json;
    let app = AppDef::parse(BOARD, "board.yaml").unwrap();
    let sign_in = app.sign_in("board_test").unwrap();
    let mut c = credential("board_test", &[("username", "ann"), ("password", "hush-hush")]);
    assert!(oauth::wanted(sign_in, &c, false), "it has no token yet");
    let r = oauth::refresh(sign_in, &c, None).unwrap();
    assert_eq!(
        (r.method.as_str(), r.url.as_str(), r.read),
        ("POST", "https://api.board.example/v1/auth", true)
    );
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&body_of(&r)).unwrap(),
        json!({ "type": "normal", "username": "ann", "password": "hush-hush" })
    );
    let answer =
        |status: u64, body: serde_json::Value| Value::from_json(&json!({ "status": status, "body": body }));
    let got = oauth::tokens_of(
        sign_in,
        &answer(200, json!({ "auth_token": "t-1", "id": 42 })),
        &c,
    )
    .unwrap();
    assert_eq!(got["access_token"], "t-1");
    assert_eq!(got["user_id"], "42");
    let ends: u64 = got["expires_at"].parse().unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    assert!(
        (ends - now).abs_diff(12 * 3600) < 5,
        "twelve hours, as the sign-in says"
    );
    c.fields.extend(got);
    assert!(!oauth::wanted(sign_in, &c, false));
    // A token the app no longer takes (a 401): asked for again.
    assert!(oauth::wanted(sign_in, &c, true));
    let (_, cards) = app.action(Some("cards")).unwrap();
    let sent = super::request(&app, cards, &c, &Value::Null, &Value::Null).unwrap();
    assert!(
        sent.headers
            .contains(&("authorization".to_owned(), "Bearer t-1".to_owned()))
    );
    assert!(
        body_of_or_empty(&sent).is_empty(),
        "the password goes to the sign-in alone"
    );

    // A refusal says the app's words, and never what was sent.
    let e = oauth::tokens_of(
        sign_in,
        &answer(401, json!({ "_error_message": "No active account found" })),
        &c,
    )
    .unwrap_err();
    assert_eq!(e, "the app gave no token (401): No active account found");
    let e = oauth::tokens_of(sign_in, &answer(200, json!({ "ok": true })), &c).unwrap_err();
    assert!(
        e.contains("no token in its answer") && !e.contains("hush-hush"),
        "{e}"
    );

    // A server of one's own: its address from the credential, the name and password as HTTP basic, an empty
    // record for a body, and how long the token lasts from the answer.
    let own = app.sign_in("board_test_own").unwrap();
    let with = |url: &str| {
        credential(
            "board_test_own",
            &[
                ("url", url),
                ("database", "Stock"),
                ("username", "ann"),
                ("password", "hush-hush"),
            ],
        )
    };
    let r = oauth::refresh(own, &with("https://files.acme.example"), None).unwrap();
    assert_eq!(r.url, "https://files.acme.example/databases/Stock/sessions");
    assert_eq!(body_of(&r), "{}");
    assert!(r.headers.contains(&(
        "authorization".to_owned(),
        "Basic YW5uOmh1c2gtaHVzaA==".to_owned()
    )));
    let got = oauth::tokens_of(
        own,
        &answer(200, json!({ "response": { "token": "s-9", "lasts": 900 } })),
        &with("https://files.acme.example"),
    )
    .unwrap();
    assert_eq!(got["access_token"], "s-9");
    assert!((got["expires_at"].parse::<u64>().unwrap() - now).abs_diff(900) < 5);
    // The password goes only to the address the credential gives, over https.
    let mut split = with("https://files.acme.example");
    split
        .fields
        .insert("database".to_owned(), "x/../../@evil.example/".to_owned());
    assert_eq!(
        reqwest::Url::parse(&oauth::refresh(own, &split, None).unwrap().url)
            .unwrap()
            .host_str(),
        Some("files.acme.example")
    );
    let e = oauth::refresh(own, &with("http://files.acme.example"), None).unwrap_err();
    assert!(e.contains("https") && !e.contains("hush-hush"), "{e}");

    // Mistakes in the definition are found with where they are.
    let wrong = |from: &str, to: &str| AppDef::parse(&BOARD.replace(from, to), "board.yaml").unwrap_err();
    assert!(
        wrong("token: value.auth_token", "token: credential.password")
            .contains("login.token: reads credential")
    );
    assert!(wrong("lasts: 12h", "lasts: 90d").contains("login.lasts"));
    assert!(
        wrong(
            "url: https://api.board.example/v1/auth",
            "url: http://api.board.example/v1/auth"
        )
        .contains("login.url")
    );
    assert!(
        wrong("    login:\n      url: https://api.board.example/v1/auth", "    oauth2: { grant: client_credentials, token: \"https://api.board.example/t\" }\n    login:\n      url: https://api.board.example/v1/auth")
            .contains("one way")
    );
}

fn body_of_or_empty(r: &crate::run::HttpRequest) -> String {
    r.body
        .as_ref()
        .map(|(_, b)| String::from_utf8_lossy(b).into_owned())
        .unwrap_or_default()
}

#[test]
fn a_token_address_that_takes_json_is_sent_json() {
    let text = CRM.replace(
        "token: https://oauth.crm.example/token",
        "token: https://oauth.crm.example/token\n      token_body: json",
    );
    let app = AppDef::parse(&text, "crm.yaml").unwrap();
    let sign_in = app.sign_in("crm_test").unwrap();
    let o = sign_in.oauth2.as_ref().unwrap();
    let none = credential("crm_test", &[]);
    let r = oauth::exchange(
        o,
        &none,
        "cid",
        "hush-hush",
        "code-1",
        "https://f.example/oauth/callback",
        "v",
    )
    .unwrap();
    assert_eq!(r.body.as_ref().unwrap().0, "application/json");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&body_of(&r)).unwrap(),
        serde_json::json!({
            "grant_type": "authorization_code", "code": "code-1", "code_verifier": "v",
            "redirect_uri": "https://f.example/oauth/callback", "client_id": "cid", "client_secret": "hush-hush",
        })
    );
    let reg = credential(
        "oauth_registration",
        &[("client_id", "cid"), ("client_secret", "hush-hush")],
    );
    let r = oauth::refresh(
        sign_in,
        &credential("crm_test", &[("refresh_token", "r1")]),
        Some(&reg),
    )
    .unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&body_of(&r)).unwrap(),
        serde_json::json!({
            "grant_type": "refresh_token", "refresh_token": "r1", "client_id": "cid", "client_secret": "hush-hush",
        })
    );
    let e = AppDef::parse(&text.replace("token_body: json", "token_body: xml"), "crm.yaml").unwrap_err();
    assert!(e.contains("oauth2.token_body: form or json"), "{e}");
}

#[test]
fn what_a_vendor_wants_beside_the_client_is_the_credential_s_or_an_earlier_registration_s() {
    use openduct_expr::Value;
    let text = CRM
        .replace(
            "      keep: { api_domain: value.api_domain, company: \"string(value.company.id)\" }\n",
            "      registration:\n        - { name: developer_token, label: The developer token, secret: true }\n",
        )
        .replace("base_url: \"{{ credential.api_domain }}/api/v2\"", "base_url: https://api.crm.example/api/v2")
        .replace(
            "headers: { Authorization: \"Bearer {{ credential.access_token }}\" }",
            "headers: { Authorization: \"Bearer {{ credential.access_token }}\", developer-token: \"{{ credential.developer_token }}\" }",
        );
    let app = AppDef::parse(&text, "crm.yaml").unwrap();
    let sign_in = app.sign_in("crm_test").unwrap();
    // Asked with the client, as the credential's own.
    assert_eq!(sign_in.asked, ["client_id", "client_secret", "developer_token"]);
    let own = credential(
        "crm_test",
        &[("access_token", "at-1"), ("developer_token", "mine")],
    );
    let reg = credential("oauth_registration", &[("developer_token", "dev-7")]);
    assert_eq!(
        oauth::with_registration(sign_in, &own, Some(&reg)).fields["developer_token"],
        "mine"
    );
    // One connected before it was the credential's reads the installation's earlier registration.
    let connected = credential("crm_test", &[("access_token", "at-1")]);
    let reg = credential(
        "oauth_registration",
        &[
            ("client_id", "cid"),
            ("client_secret", "hush-hush"),
            ("developer_token", "dev-7"),
        ],
    );
    let with = oauth::with_registration(sign_in, &connected, Some(&reg));
    assert_eq!(with.fields["developer_token"], "dev-7");
    assert!(
        !with.fields.contains_key("client_secret"),
        "the client's secret is not for a request"
    );
    assert!(
        !connected.fields.contains_key("developer_token"),
        "the credential itself is as it was"
    );
    let (_, deals) = app.action(Some("deals")).unwrap();
    let r = super::request(&app, deals, &with, &Value::Null, &Value::Null).unwrap();
    assert!(
        r.headers
            .contains(&("developer-token".to_owned(), "dev-7".to_owned()))
    );
    // Neither: none is sent.
    let bare = oauth::with_registration(sign_in, &connected, None);
    let r = super::request(&app, deals, &bare, &Value::Null, &Value::Null).unwrap();
    assert!(!r.headers.iter().any(|(k, _)| k == "developer-token"));
    // Its name is a new one: not the client's, nor the token's.
    let wrong = |from: &str, to: &str| AppDef::parse(&text.replace(from, to), "crm.yaml").unwrap_err();
    assert!(wrong("name: developer_token", "name: client_secret").contains("oauth2.registration"));
    assert!(wrong("name: developer_token", "name: access_token").contains("oauth2.registration"));
}

/// A marketplace whose sign-in is sent back to the callback registered under a name (eBay's RuName), which it is
/// given as `redirect_uri` in place of an address.
const MARKET: &str = r#"
app: market_test
name: Market
hosts: [api.market.example, auth.market.example]
base_url: https://api.market.example
sign_in:
  - id: market_test
    label: Sign in at Market
    oauth2:
      authorize: https://auth.market.example/oauth2/authorize
      token: https://api.market.example/identity/v1/oauth2/token
      client_auth: basic
      scopes: [https://api.market.example/oauth/api_scope]
      redirect_uri: "{{ credential.runame }}"
      registration:
        - { name: runame, label: "Your app's RuName" }
    headers: { Authorization: "Bearer {{ credential.access_token }}" }
actions:
  orders: { label: Orders, method: GET, path: /orders }
"#;

#[test]
fn a_sign_in_may_give_the_vendor_a_redirect_uri_of_its_own() {
    let app = AppDef::parse(MARKET, "market.yaml").unwrap();
    let sign_in = app.sign_in("market_test").unwrap();
    let o = sign_in.oauth2.as_ref().unwrap();
    let callback = "https://flows.example.com/oauth/callback";
    let registered = credential(
        "oauth_registration",
        &[
            ("client_id", "Acme-Flows-PRD-1a2b3c4d5-e6f7a8b9"),
            ("client_secret", "PRD-made-up-secret"),
            ("runame", "Acme_Inc-AcmeInc-Flows--abcdefgh"),
        ],
    );
    let c = oauth::with_registration(sign_in, &credential("market_test", &[]), Some(&registered));
    // The RuName goes where the callback address would, in the sign-in's address and in the code's exchange.
    let url = oauth::authorize_url(o, &c, "Acme-Flows-PRD-1a2b3c4d5-e6f7a8b9", callback, "s", "ch").unwrap();
    assert!(
        url.contains("&redirect_uri=Acme_Inc-AcmeInc-Flows--abcdefgh&"),
        "{url}"
    );
    let r = oauth::exchange(o, &c, "cid", "secret", "code-1", callback, "v").unwrap();
    let body = body_of(&r);
    assert!(
        body.contains("redirect_uri=Acme_Inc-AcmeInc-Flows--abcdefgh") && !body.contains("flows.example.com"),
        "{body}"
    );
    // A registration without one: said, before the person is sent anywhere.
    let none = oauth::with_registration(sign_in, &credential("market_test", &[]), None);
    let e = oauth::authorize_url(o, &none, "cid", callback, "s", "ch").unwrap_err();
    assert!(e.contains("redirect_uri came empty"), "{e}");
    // It reads the credential alone, and is for a person's sign-in at the vendor only.
    let wrong = |from: &str, to: &str| AppDef::parse(&MARKET.replace(from, to), "market.yaml").unwrap_err();
    assert!(
        wrong("{{ credential.runame }}", "{{ input.runame }}")
            .contains("sign_in[0].oauth2.redirect_uri: reads input")
    );
    let e = wrong(
        "      client_auth: basic\n",
        "      client_auth: basic\n      grant: client_credentials\n",
    );
    assert!(e.contains("only a person's sign-in"), "{e}");
}

/// A vendor that names the client's id its own way (TikTok's `client_key`), where a person signs in and at its
/// token address, and takes its scopes joined by commas (one entry).
const CLIP: &str = r#"
app: clip_test
name: Clip
hosts: [open.clip.example, www.clip.example]
base_url: https://open.clip.example
sign_in:
  - id: clip_test
    label: Connect Clip
    oauth2:
      authorize: https://www.clip.example/v2/auth/authorize/
      token: https://open.clip.example/v2/oauth/token/
      scopes: ["user.info.basic,video.publish"]
      client_id_name: client_key
    headers: { Authorization: "Bearer {{ credential.access_token }}" }
actions:
  me: { label: Me, method: GET, path: /v2/user/info/ }
"#;

#[test]
fn a_client_id_under_the_vendor_s_own_name_goes_where_a_person_signs_in_and_to_the_token_address() {
    let app = AppDef::parse(CLIP, "clip.yaml").unwrap();
    let sign_in = app.sign_in("clip_test").unwrap();
    let o = sign_in.oauth2.as_ref().unwrap();
    assert!(o.own_client);
    let c = credential("clip_test", &[("client_id", "ck1"), ("client_secret", "cs1")]);
    let url = oauth::authorize_url(
        o,
        &c,
        "ck1",
        "https://flows.example.com/oauth/callback",
        "s",
        "ch",
    )
    .unwrap();
    assert!(
        url.starts_with("https://www.clip.example/v2/auth/authorize/?response_type=code&client_key=ck1&"),
        "{url}"
    );
    assert!(!url.contains("client_id="), "{url}");
    assert!(url.contains("scope=user.info.basic%2Cvideo.publish"), "{url}");
    let r = oauth::exchange(
        o,
        &c,
        "ck1",
        "cs1",
        "code-1",
        "https://flows.example.com/oauth/callback",
        "v",
    )
    .unwrap();
    let body = body_of(&r);
    assert!(
        body.contains("client_key=ck1") && body.contains("client_secret=cs1"),
        "{body}"
    );
    assert!(!body.contains("client_id="), "{body}");
    let mut connected = c.clone();
    connected
        .fields
        .insert("refresh_token".to_owned(), "r1".to_owned());
    let body = body_of(&oauth::refresh(sign_in, &connected, None).unwrap());
    assert!(
        body.contains("grant_type=refresh_token")
            && body.contains("refresh_token=r1")
            && body.contains("client_key=ck1"),
        "{body}"
    );
    // Only a name, and only where the client goes in the form.
    for (from, to) in [
        ("client_id_name: client_key\n", "client_id_name: \"client key\"\n"),
        (
            "client_id_name: client_key\n",
            "client_id_name: client_key\n      client_auth: basic\n",
        ),
    ] {
        let e = AppDef::parse(&CLIP.replace(from, to), "clip.yaml").err().unwrap();
        assert!(e.contains("client_id_name"), "{e}");
    }
}
