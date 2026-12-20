// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Signing in through an identity provider, end to end: `openduct start --sign-in-file`, the test acting as the
//! browser, and providers on this machine - an OpenID Connect provider (crates/openduct-studio/src/sign_in/
//! stand_in.rs), SAML responses signed here with a key made for the test, and an LDAP directory over StartTLS
//! (crates/openduct-flow/tests/stand_in/ldap.rs). An account made at a first sign-in with the roles its groups give,
//! taken away when the groups no longer give them; every answer that is wrong, replayed, another browser's or
//! unsigned refused; passwords working beside them. A directory's password is one factor: with two-factor sign-in
//! on, a code follows it.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

#[path = "../../openduct-studio/src/sign_in/stand_in.rs"]
mod oidc;

#[path = "../../openduct-flow/tests/stand_in/ldap.rs"]
#[allow(dead_code, unreachable_pub)]
mod ldap;

use std::io::Read as _;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use studio::{Answer, JSON, call, http, owner, start_with};

fn header(answer: &Answer, name: &str) -> Option<String> {
    answer.headers.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim().eq_ignore_ascii_case(name).then(|| v.trim().to_owned())
    })
}

/// The cookies an answer sets, as `name=value` (a cleared one with an empty value).
fn set_cookies(answer: &Answer) -> Vec<String> {
    answer
        .headers
        .lines()
        .filter_map(|l| l.split_once(':'))
        .filter(|(k, _)| k.trim().eq_ignore_ascii_case("set-cookie"))
        .map(|(_, v)| v.trim().split(';').next().unwrap().to_owned())
        .collect()
}

fn cookie_named(answer: &Answer, name: &str) -> Option<String> {
    set_cookies(answer)
        .into_iter()
        .find(|c| c.starts_with(&format!("{name}=")) && c.len() > name.len() + 1)
}

fn get(studio: &str, path: &str, cookies: &[&str]) -> Answer {
    let jar = format!("cookie: {}", cookies.join("; "));
    let headers: Vec<&str> = if cookies.is_empty() {
        vec![]
    } else {
        vec![jar.as_str()]
    };
    http(studio, "GET", path, &headers, None)
}

fn session_of(studio: &str, session: &str) -> Answer {
    get(studio, "/api/session", &[session])
}

fn write(dir: &std::path::Path, name: &str, text: &str) -> String {
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    path.to_str().unwrap().to_owned()
}

fn studio_with(data: &std::path::Path, sign_in: &Value) -> studio::Running {
    let file = write(data, "sign-in.json", &sign_in.to_string());
    start_with(
        data,
        &[
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
            "--sign-in-file",
            &file,
        ],
        &[],
    )
}

fn workspace(studio: &str, signed: &[String], name: &str) -> String {
    let made = call(
        studio,
        signed,
        "POST",
        "/api/workspaces",
        Some(&json!({ "name": name }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    made.body["id"].as_str().unwrap().to_owned()
}

/// The person `claims` signs in at the provider, the test as their browser: the session cookie, or the answer that
/// refused them.
fn oidc_sign_in(studio: &str, provider: &oidc::Provider, claims: Value) -> Result<String, Answer> {
    sign_in_through(studio, "kc", provider, claims)
}

/// As [`oidc_sign_in`], through the provider whose id is `id`.
fn sign_in_through(
    studio: &str,
    id: &str,
    provider: &oidc::Provider,
    claims: Value,
) -> Result<String, Answer> {
    let started = get(studio, &format!("/sso/{id}/start"), &[]);
    assert_eq!(started.status, 303, "{}", started.headers);
    let to = header(&started, "location").unwrap();
    assert!(to.starts_with(&provider.issuer), "{to}");
    let pending = cookie_named(&started, "openduct_sso").unwrap();
    let back = provider.authorize(&to, claims);
    let path = &back[back.find("/sso/").unwrap()..];
    let answer = get(studio, path, &[&pending]);
    match cookie_named(&answer, "openduct_session") {
        Some(session) if answer.status == 303 => Ok(session),
        _ => Err(answer),
    }
}

/// The session cookie of a sign-in that must work.
fn admitted(signed: Result<String, Answer>) -> String {
    match signed {
        Ok(session) => session,
        Err(answer) => panic!("refused: {} {}", answer.status, answer.headers),
    }
}

fn person(groups: &[&str]) -> Value {
    json!({ "sub": "user-7", "email": "Ann@Example.com", "email_verified": true, "name": "Ann Lee", "groups": groups })
}

#[test]
fn people_sign_in_through_an_openid_connect_provider() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let provider = runtime.block_on(oidc::Provider::start());
    let data = tempfile::tempdir().unwrap();
    let secret = write(data.path(), "client-secret", oidc::CLIENT_SECRET);
    let running = studio_with(
        data.path(),
        &json!({ "providers": [{
            "id": "kc", "name": "Keycloak",
            "oidc": { "issuer": provider.issuer, "client_id": oidc::CLIENT_ID, "client_secret_file": secret },
            "roles": [
                { "group": "admins", "admin": true },
                { "group": "engineering", "workspace": "Engineering", "role": "editor" },
            ],
        }] }),
    );
    let studio = running.studio.clone();
    // The owner's password goes on working: the way in when a provider is down.
    let ada = owner(&studio);
    let engineering = workspace(&studio, &ada, "Engineering");
    let status = http(&studio, "GET", "/api/status", &[], None);
    assert_eq!(
        status.body["providers"],
        json!([{ "id": "kc", "name": "Keycloak", "kind": "oidc" }])
    );
    assert!(!status.body.to_string().contains(oidc::CLIENT_SECRET));

    // A first sign-in: an account, and the role the group gives.
    let session = admitted(oidc_sign_in(&studio, &provider, person(&["engineering"])));
    let me = session_of(&studio, &session);
    assert_eq!(me.status, 200, "{}", me.body);
    assert_eq!(me.body["account"]["email"], "ann@example.com");
    assert_eq!(me.body["account"]["admin"], false);
    assert_eq!(
        me.body["workspaces"],
        json!([{
            "id": engineering, "name": "Engineering", "role": "editor", "two_factor_required": false,
            "permissions": ["edit_workflows", "publish_workflows", "run_workflows", "edit_credentials", "edit_data"],
            "custom_role": false,
        }])
    );
    let max_age = |answer: &Answer| answer.headers.contains("Max-Age=43200");
    let again = {
        let started = get(&studio, "/sso/kc/start", &[]);
        let pending = cookie_named(&started, "openduct_sso").unwrap();
        let back = provider.authorize(&header(&started, "location").unwrap(), person(&["engineering"]));
        let path = back[back.find("/sso/").unwrap()..].to_owned();
        let first = get(&studio, &path, &[&pending]);
        assert_eq!(first.status, 303);
        assert!(
            max_age(&first),
            "a session through a provider lasts 12 hours unless said: {}",
            first.headers
        );
        assert!(first.headers.contains("SameSite=Strict"));
        // The same answer again, from the same browser: refused.
        let replayed = get(&studio, &path, &[&pending]);
        assert_eq!(replayed.status, 400);
        assert!(cookie_named(&replayed, "openduct_session").is_none());
        path
    };
    // An answer without the browser's own sign-in, or with another state: refused.
    assert_eq!(get(&studio, &again, &[]).status, 400);
    let started = get(&studio, "/sso/kc/start", &[]);
    let pending = cookie_named(&started, "openduct_sso").unwrap();
    let forged = again.replace("state=", "state=x");
    assert_eq!(get(&studio, &forged, &[&pending]).status, 400);
    // The provider says no.
    let started = get(&studio, "/sso/kc/start", &[]);
    let pending = cookie_named(&started, "openduct_sso").unwrap();
    let to = header(&started, "location").unwrap();
    let state = url::form_urlencoded::parse(to.split_once('?').unwrap().1.as_bytes())
        .find(|(k, _)| k == "state")
        .unwrap()
        .1
        .into_owned();
    let denied = get(
        &studio,
        &format!(
            "/sso/kc/callback?error=access_denied&state={}",
            url::form_urlencoded::byte_serialize(state.as_bytes()).collect::<String>()
        ),
        &[&pending],
    );
    assert_eq!(denied.status, 403);
    // A token that is wrong in any way.
    for wrong in [
        oidc::Wrong::Audience,
        oidc::Wrong::Expired,
        oidc::Wrong::Nonce,
        oidc::Wrong::UnlistedKey,
    ] {
        provider.wrong(wrong);
        let refused = oidc_sign_in(&studio, &provider, person(&["engineering"])).unwrap_err();
        assert_eq!(refused.status, 403, "{wrong:?}");
    }

    // Groups the provider makes an admin of.
    let admin = admitted(oidc_sign_in(
        &studio,
        &provider,
        person(&["engineering", "admins"]),
    ));
    assert_eq!(session_of(&studio, &admin).body["account"]["admin"], true);

    // The provider takes Ann out of every group the rules name: refused, and everything it gave is taken back -
    // her sessions end, her role in Engineering goes, she is no longer the admin.
    let refused = oidc_sign_in(&studio, &provider, person(&["sales"])).unwrap_err();
    assert_eq!(refused.status, 403);
    assert_eq!(session_of(&studio, &admin).status, 401, "her sessions ended");
    let back = admitted(oidc_sign_in(&studio, &provider, person(&["engineering"])));
    let me = session_of(&studio, &back);
    assert_eq!(me.body["account"]["admin"], false);
    assert_eq!(me.body["workspaces"][0]["role"], "editor");

    // A role a workspace's admin gives by hand is theirs: the provider leaves it alone.
    let mine = workspace(&studio, &ada, "Design");
    let ann_id = me.body["account"]["id"].as_str().unwrap().to_owned();
    let added = call(
        &studio,
        &ada,
        "POST",
        &format!("/api/workspaces/{mine}/members"),
        Some(&json!({ "email": "ann@example.com", "role": "viewer" }).to_string()),
    );
    assert_eq!(added.status, 201, "{}", added.body);
    let again = admitted(oidc_sign_in(&studio, &provider, person(&["engineering"])));
    let roles = session_of(&studio, &again).body["workspaces"].clone();
    assert!(roles.to_string().contains("Design"), "{roles}");
    assert!(!ann_id.is_empty());

    // Signing out ends the session here, and says where to sign out at the provider.
    let csrf = session_of(&studio, &again).body["csrf"]
        .as_str()
        .unwrap()
        .to_owned();
    let out = http(
        &studio,
        "POST",
        "/api/sign-out",
        &[
            &format!("cookie: {again}"),
            &format!("x-openduct-csrf: {csrf}"),
            JSON,
        ],
        None,
    );
    assert_eq!(out.status, 200, "{}", out.body);
    assert!(
        out.body["sign_out_at"]
            .as_str()
            .unwrap()
            .starts_with(&format!("{}/logout?", provider.issuer))
    );
    assert_eq!(session_of(&studio, &again).status, 401);

    // The installation's audit log holds each sign-in through the provider, and each refused.
    let audit = call(&studio, &ada, "GET", "/api/audit?scope=installation", None);
    let text = audit.body.to_string();
    assert!(
        text.contains("account.signed-in") && text.contains("account.sign-in-refused"),
        "{text}"
    );
    assert!(text.contains(r#""provider":"kc""#), "{text}");
    assert!(!text.contains("code-"), "no code is kept");
}

#[test]
fn people_sign_in_through_entra_id() {
    const TENANT: &str = "72f988bf-86f1-41af-91ab-2d7cd011db47";
    const FINANCE: &str = "0a9b8c7d-6e5f-4a3b-2c1d-0e9f8a7b6c5d";
    let runtime = tokio::runtime::Runtime::new().unwrap();
    // Entra ID's addresses, on this machine: its tenant's issuer is <cloud>/<tenant>/v2.0.
    let provider = runtime.block_on(oidc::Provider::start_at(&format!("/{TENANT}/v2.0")));
    let cloud = provider
        .issuer
        .trim_end_matches(&format!("/{TENANT}/v2.0"))
        .to_owned();
    let data = tempfile::tempdir().unwrap();
    let secret = write(data.path(), "client-secret", oidc::CLIENT_SECRET);
    let running = studio_with(
        data.path(),
        &json!({ "providers": [{
            "id": "ms", "name": "Microsoft",
            "entra": { "tenant": TENANT, "client_id": oidc::CLIENT_ID, "client_secret_file": secret, "cloud": cloud },
            "roles": [{ "group": FINANCE, "workspace": "My workspace", "role": "editor" }],
        }] }),
    );
    let studio = running.studio.clone();
    owner(&studio);
    let person = |oid: &str, upn: &str, tid: &str, more: Value| {
        let mut p = json!({ "sub": format!("pairwise-{oid}"), "tid": tid, "oid": oid, "preferred_username": upn,
                            "name": "Ann Lee", "groups": [FINANCE] });
        for (k, v) in more.as_object().unwrap() {
            p[k] = v.clone();
        }
        p
    };
    let session = admitted(sign_in_through(
        &studio,
        "ms",
        &provider,
        person("oid-1", "Ann@Contoso.com", TENANT, json!({})),
    ));
    let me = session_of(&studio, &session);
    assert_eq!(me.body["account"]["email"], "ann@contoso.com");
    assert_eq!(me.body["workspaces"][0]["role"], "editor");
    // More groups than a token holds: Entra ID leaves them out, and says so.
    let overage = json!({ "groups": null, "_claim_names": { "groups": "src1" },
                          "_claim_sources": { "src1": { "endpoint": "https://graph.windows.net/x/getMemberObjects" } } });
    let refused = sign_in_through(
        &studio,
        "ms",
        &provider,
        person("oid-2", "bob@contoso.com", TENANT, overage),
    )
    .unwrap_err();
    assert_eq!(refused.status, 403);
    // Another tenant's person, and a guest whose address the tenant does not vouch for.
    let other = "11111111-2222-3333-4444-555555555555";
    let refused = sign_in_through(
        &studio,
        "ms",
        &provider,
        person("oid-3", "eve@other.example", other, json!({})),
    )
    .unwrap_err();
    assert_eq!(refused.status, 403);
    let guest = person(
        "oid-4",
        "eve_other.example#EXT#@contoso.onmicrosoft.com",
        TENANT,
        json!({}),
    );
    assert_eq!(
        sign_in_through(&studio, "ms", &provider, guest)
            .unwrap_err()
            .status,
        403
    );
    let log = std::fs::read_to_string(data.path().join("openduct.log")).unwrap();
    assert!(
        log.contains("Entra ID did not list your groups"),
        "the overage said plainly"
    );
    assert!(log.contains("which is not allowed"), "another tenant refused");
}

/// A signature template over the element whose ID is `id`.
fn signature(id: &str) -> String {
    format!(
        r##"<ds:Signature xmlns:ds="http://www.w3.org/2000/09/xmldsig#"><ds:SignedInfo><ds:CanonicalizationMethod Algorithm="http://www.w3.org/2001/10/xml-exc-c14n#"/><ds:SignatureMethod Algorithm="http://www.w3.org/2001/04/xmldsig-more#ecdsa-sha256"/><ds:Reference URI="#{id}"><ds:Transforms><ds:Transform Algorithm="http://www.w3.org/2000/09/xmldsig#enveloped-signature"/><ds:Transform Algorithm="http://www.w3.org/2001/10/xml-exc-c14n#"/></ds:Transforms><ds:DigestMethod Algorithm="http://www.w3.org/2001/04/xmlenc#sha256"/><ds:DigestValue></ds:DigestValue></ds:Reference></ds:SignedInfo><ds:SignatureValue></ds:SignatureValue></ds:Signature>"##
    )
}

const IDP: &str = "https://idp.example.com/metadata";

/// A response of the provider's, answering `request`, for the studio at `base`, signed with `key` (PEM).
fn saml_response(key: &str, base: &str, request: &str, assertion: &str, email: &str) -> String {
    let fmt = |t: chrono::DateTime<chrono::Utc>| t.format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let now = chrono::Utc::now();
    let (at, until) = (fmt(now), fmt(now + chrono::Duration::minutes(5)));
    let acs = format!("{base}/sso/corp/acs");
    let template = format!(
        r#"<samlp:Response xmlns:samlp="urn:oasis:names:tc:SAML:2.0:protocol" xmlns:saml="urn:oasis:names:tc:SAML:2.0:assertion" ID="_r{assertion}" Version="2.0" IssueInstant="{at}" Destination="{acs}" InResponseTo="{request}"><saml:Issuer>{IDP}</saml:Issuer>{sig}<samlp:Status><samlp:StatusCode Value="urn:oasis:names:tc:SAML:2.0:status:Success"/></samlp:Status><saml:Assertion ID="{assertion}" Version="2.0" IssueInstant="{at}"><saml:Issuer>{IDP}</saml:Issuer><saml:Subject><saml:NameID Format="urn:oasis:names:tc:SAML:1.1:nameid-format:emailAddress">{email}</saml:NameID><saml:SubjectConfirmation Method="urn:oasis:names:tc:SAML:2.0:cm:bearer"><saml:SubjectConfirmationData InResponseTo="{request}" NotOnOrAfter="{until}" Recipient="{acs}"/></saml:SubjectConfirmation></saml:Subject><saml:Conditions NotBefore="{at}" NotOnOrAfter="{until}"><saml:AudienceRestriction><saml:Audience>{base}/sso/corp/metadata</saml:Audience></saml:AudienceRestriction></saml:Conditions><saml:AuthnStatement AuthnInstant="{at}" SessionIndex="s-1"/><saml:AttributeStatement><saml:Attribute Name="groups"><saml:AttributeValue>staff</saml:AttributeValue></saml:Attribute></saml:AttributeStatement></saml:Assertion></samlp:Response>"#,
        sig = signature(&format!("_r{assertion}")),
    );
    let mut keys = bergshamra::KeysManager::new();
    keys.add_key(bergshamra::keys::loader::load_pem_auto(key.as_bytes(), None).unwrap());
    bergshamra::sign(&bergshamra::DsigContext::new(keys), &template).unwrap()
}

/// The browser posts the provider's answer (no cookie comes with another site's form), then comes back to the same
/// address with its own sign-in: the answer to that.
fn post_answer(studio: &str, xml: &str) -> Answer {
    let form = format!(
        "SAMLResponse={}",
        url::form_urlencoded::byte_serialize(STANDARD.encode(xml).as_bytes()).collect::<String>()
    );
    http(
        studio,
        "POST",
        "/sso/corp/acs",
        &[
            "content-type: application/x-www-form-urlencoded",
            "origin: https://idp.example.com",
        ],
        Some(&form),
    )
}

fn saml_start(studio: &str) -> (String, String) {
    let started = get(studio, "/sso/corp/start", &[]);
    assert_eq!(started.status, 303, "{}", started.headers);
    let to = header(&started, "location").unwrap();
    assert!(to.starts_with("https://idp.example.com/sso?SAMLRequest="), "{to}");
    let packed = url::form_urlencoded::parse(to.split_once('?').unwrap().1.as_bytes())
        .find(|(k, _)| k == "SAMLRequest")
        .unwrap()
        .1
        .into_owned();
    let mut xml = String::new();
    flate2::read::DeflateDecoder::new(&STANDARD.decode(packed).unwrap()[..])
        .read_to_string(&mut xml)
        .unwrap();
    let id = xml
        .split(r#" ID=""#)
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap()
        .to_owned();
    (id, cookie_named(&started, "openduct_sso").unwrap())
}

#[test]
fn people_sign_in_through_a_saml_provider() {
    let key = rcgen::KeyPair::generate().unwrap();
    let cert = rcgen::CertificateParams::new(vec!["idp.example.com".to_owned()])
        .unwrap()
        .self_signed(&key)
        .unwrap();
    let key = key.serialize_pem();
    let data = tempfile::tempdir().unwrap();
    let metadata = format!(
        r#"<md:EntityDescriptor xmlns:md="urn:oasis:names:tc:SAML:2.0:metadata" entityID="{IDP}"><md:IDPSSODescriptor protocolSupportEnumeration="urn:oasis:names:tc:SAML:2.0:protocol"><md:KeyDescriptor use="signing"><ds:KeyInfo xmlns:ds="http://www.w3.org/2000/09/xmldsig#"><ds:X509Data><ds:X509Certificate>{}</ds:X509Certificate></ds:X509Data></ds:KeyInfo></md:KeyDescriptor><md:SingleSignOnService Binding="urn:oasis:names:tc:SAML:2.0:bindings:HTTP-Redirect" Location="https://idp.example.com/sso"/></md:IDPSSODescriptor></md:EntityDescriptor>"#,
        STANDARD.encode(cert.der())
    );
    let metadata = write(data.path(), "idp.xml", &metadata);
    let running = studio_with(
        data.path(),
        &json!({ "providers": [{
            "id": "corp", "name": "Corp", "saml": { "idp_metadata_file": metadata },
            "roles": [{ "group": "staff", "workspace": "My workspace", "role": "viewer" }],
        }] }),
    );
    let studio = running.studio.clone();
    let ada = owner(&studio);
    let base = format!("http://localhost:{}", studio.rsplit(':').next().unwrap());

    // The studio's metadata, for the provider.
    let md = get(&studio, "/sso/corp/metadata", &[]);
    assert_eq!(md.status, 200);
    assert!(md.headers.contains("application/samlmetadata+xml"));

    // A sign-in: the request, the provider's answer posted, then matched to this browser's request.
    let (request, pending) = saml_start(&studio);
    let posted = post_answer(
        &studio,
        &saml_response(&key, &base, &request, "_a1", "ann@example.com"),
    );
    assert_eq!(posted.status, 303, "{}", posted.headers);
    assert_eq!(header(&posted, "location").as_deref(), Some("/sso/corp/acs"));
    let done = cookie_named(&posted, "openduct_sso_done").unwrap();
    assert!(
        cookie_named(&posted, "openduct_session").is_none(),
        "not before the browser's request is matched"
    );
    let finished = get(&studio, "/sso/corp/acs", &[&pending, &done]);
    assert_eq!(finished.status, 303, "{}", finished.headers);
    let session = cookie_named(&finished, "openduct_session").unwrap();
    let me = session_of(&studio, &session);
    assert_eq!(me.body["account"]["email"], "ann@example.com");
    assert_eq!(me.body["workspaces"][0]["role"], "viewer");
    // The same browser coming back again: its request was answered.
    assert_eq!(get(&studio, "/sso/corp/acs", &[&pending, &done]).status, 400);

    // The same answer posted again: its assertion was taken.
    let (request2, _) = saml_start(&studio);
    let answer = saml_response(&key, &base, &request2, "_a2", "ann@example.com");
    assert_eq!(post_answer(&studio, &answer).status, 303);
    assert_eq!(post_answer(&studio, &answer).status, 403, "replayed");

    // An answer to one browser's request, brought by another browser: refused.
    let (theirs, _) = saml_start(&studio);
    let (_, mine) = saml_start(&studio);
    let posted = post_answer(
        &studio,
        &saml_response(&key, &base, &theirs, "_a3", "ann@example.com"),
    );
    let done = cookie_named(&posted, "openduct_sso_done").unwrap();
    let refused = get(&studio, "/sso/corp/acs", &[&mine, &done]);
    assert_eq!(refused.status, 400);
    assert!(cookie_named(&refused, "openduct_session").is_none());

    // Changed after signing, signed by another key, or not signed: refused.
    let (request, _) = saml_start(&studio);
    let signed = saml_response(&key, &base, &request, "_a4", "ann@example.com");
    assert_eq!(
        post_answer(&studio, &signed.replace("ann@example.com", "ada@example.com")).status,
        403
    );
    let other = rcgen::KeyPair::generate().unwrap().serialize_pem();
    assert_eq!(
        post_answer(
            &studio,
            &saml_response(&other, &base, &request, "_a5", "ann@example.com")
        )
        .status,
        403
    );
    let unsigned = signed.split("<ds:Signature").next().unwrap().to_owned()
        + &signed[signed.find("</ds:Signature>").unwrap() + "</ds:Signature>".len()..];
    assert_eq!(post_answer(&studio, &unsigned).status, 403);
    // The owner's password still works.
    assert_eq!(call(&studio, &ada, "GET", "/api/session", None).status, 200);
}

#[test]
#[allow(clippy::too_many_lines)]
fn people_sign_in_with_their_directory_password() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (ca, cert) = ldap::certificates();
    let people = vec![
        ldap::Entry::new(
            "uid=ann,ou=people,dc=example,dc=com",
            &[
                ("objectClass", &["inetOrgPerson"]),
                ("uid", &["ann"]),
                ("cn", &["Ann Lee"]),
                ("mail", &["ann@example.com"]),
                ("userPassword", &["ann's directory password"]),
            ],
        ),
        ldap::Entry::new(
            "uid=bob,ou=people,dc=example,dc=com",
            &[
                ("objectClass", &["inetOrgPerson"]),
                ("uid", &["bob"]),
                ("cn", &["Bob Ray"]),
                ("mail", &["bob@example.com"]),
                ("userPassword", &["bob's directory password"]),
            ],
        ),
        ldap::Entry::new(
            "cn=engineering,ou=groups,dc=example,dc=com",
            &[
                ("objectClass", &["groupOfNames"]),
                ("cn", &["engineering"]),
                ("member", &["uid=ann,ou=people,dc=example,dc=com"]),
            ],
        ),
    ];
    let (port, dir) = runtime.block_on(ldap::start(people, cert, true, false));
    let data = tempfile::tempdir().unwrap();
    let password = write(data.path(), "bind-password", ldap::PASSWORD);
    let ca = write(data.path(), "ca.pem", &ca);
    let running = studio_with(
        data.path(),
        &json!({ "providers": [{
            "id": "corp", "name": "Company directory",
            "ldap": {
                "url": format!("ldap://localhost:{port}"), "ca_file": ca,
                "bind_dn": ldap::BIND_DN, "bind_password_file": password, "user_base": "dc=example,dc=com",
            },
            "roles": [{ "group": "engineering", "workspace": "My workspace", "role": "editor" }],
        }] }),
    );
    let studio = running.studio.clone();
    owner(&studio);
    let sign_in = |name: &str, password: &str| {
        http(
            &studio,
            "POST",
            "/sso/corp/ldap",
            &[JSON],
            Some(&json!({ "username": name, "password": password }).to_string()),
        )
    };
    let signed = sign_in("ann", "ann's directory password");
    assert_eq!(signed.status, 200, "{}", signed.body);
    assert_eq!(signed.body["account"]["email"], "ann@example.com");
    assert_eq!(signed.body["workspaces"][0]["role"], "editor");
    assert!(signed.headers.contains("Max-Age=43200"));
    // Over StartTLS, the service account first, then Ann herself.
    let log = dir.lock().unwrap().log.clone();
    assert!(log.contains(&"starttls".to_owned()), "{log:?}");
    assert!(
        log.contains(&"bind uid=ann,ou=people,dc=example,dc=com".to_owned()),
        "{log:?}"
    );
    // A wrong password and an unknown name: one answer, after the same time.
    let wrong = sign_in("ann", "not it");
    let unknown = sign_in("nobody", "not it");
    assert_eq!((wrong.status, unknown.status), (401, 401));
    assert_eq!(wrong.body, unknown.body);
    assert_eq!(wrong.body["error"], "the user name or the password is wrong");
    assert_eq!(sign_in("*)(uid=*", "x").status, 401, "a name is only ever a name");
    assert_eq!(sign_in("ann", "").status, 401, "an empty password is never sent");
    // From another site: refused before anything is asked.
    let from_elsewhere = http(
        &studio,
        "POST",
        "/sso/corp/ldap",
        &[JSON, "origin: https://evil.example.com"],
        Some(&json!({ "username": "ann", "password": "ann's directory password" }).to_string()),
    );
    assert_eq!(from_elsewhere.status, 403);

    // Two-factor sign-in: a directory's password is one factor, and the session says so.
    assert_eq!(signed.body["account"]["signed_in_with"], "ldap");
    assert_eq!(signed.body["account"]["directory"], true);
    let ann = vec![
        format!("cookie: {}", signed.cookie()),
        format!("x-openduct-csrf: {}", signed.body["csrf"].as_str().unwrap()),
        JSON.to_owned(),
    ];
    // Turned on with Ann's own user name and password at the directory: not a wrong one, not another person's.
    let start = |name: &str, password: &str| {
        call(
            &studio,
            &ann,
            "POST",
            "/api/two-factor/start",
            Some(&json!({ "username": name, "password": password }).to_string()),
        )
    };
    assert_eq!(start("ann", "not it").status, 401);
    let bob = start("bob", "bob's directory password");
    assert_eq!(
        bob.status, 401,
        "another person's directory password: {}",
        bob.body
    );
    let started = start("ann", "ann's directory password");
    assert_eq!(started.status, 200, "{}", started.body);
    let key = started.body["key"].as_str().unwrap().to_owned();
    let on = call(
        &studio,
        &ann,
        "POST",
        "/api/two-factor/confirm",
        Some(&json!({ "code": authenticator_code(&key, 0) }).to_string()),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    assert!(
        on.headers.contains("Max-Age=43200"),
        "the directory's session length: {}",
        on.headers
    );
    // The next sign-in with the directory answers a ticket; the code after it signs in, for the directory's time.
    let first = sign_in("ann", "ann's directory password");
    assert_eq!(first.status, 202, "{}", first.body);
    assert!(
        !first.headers.to_lowercase().contains("set-cookie"),
        "no session yet"
    );
    let next = http(
        &studio,
        "POST",
        "/api/sign-in/code",
        &[JSON],
        Some(&json!({ "ticket": first.body["ticket"], "code": authenticator_code(&key, 1) }).to_string()),
    );
    assert_eq!(next.status, 200, "{}", next.body);
    assert_eq!(next.body["account"]["signed_in_with"], "code");
    assert!(
        next.headers.contains("Max-Age=43200"),
        "not the studio's week: {}",
        next.headers
    );
}

/// The code an authenticator app shows for `key`, `ahead` steps from now.
fn authenticator_code(key: &str, ahead: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let secret = openduct_expr::formula::base32(key).unwrap();
    openduct_expr::formula::authenticator_code(&secret, now / 30 + ahead, 6).unwrap()
}

#[test]
fn a_sign_in_file_that_is_wrong_stops_the_start_saying_why() {
    let data = tempfile::tempdir().unwrap();
    let file = write(
        data.path(),
        "sign-in.json",
        &json!({ "providers": [{ "id": "corp", "name": "Corp",
            "ldap": { "url": "ldaps://ldap.example.com", "user_base": "dc=example,dc=com", "insecure_plain_ldap": true },
            "roles": [{ "group": "*", "workspace": "W", "role": "viewer" }] }] })
        .to_string(),
    );
    let out = std::process::Command::new(studio::OPENDUCT)
        .args([
            "start",
            "--memory",
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
            "--sign-in-file",
            &file,
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(
        said.contains("insecure_plain_ldap: only for an ldap:// address"),
        "{said}"
    );
}
