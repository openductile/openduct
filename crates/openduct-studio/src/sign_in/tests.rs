// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The pages and answers of signing in: which requests are SAML's forms, a refusal's page (escaped, and saying the
//! way back), a redirect's cookies.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use http_body_util::BodyExt as _;

use super::*;

#[test]
fn only_a_saml_answer_is_read_as_a_form() {
    assert!(takes_form(&Method::POST, "/sso/corp/acs"));
    assert!(!takes_form(&Method::GET, "/sso/corp/acs"));
    assert!(!takes_form(&Method::POST, "/sso/corp/ldap"));
    assert!(!takes_form(&Method::POST, "/sso/corp/x/acs"));
    assert!(!takes_form(&Method::POST, "/api/sso/corp/acs"));
    assert!(is_sign_in("/sso/corp/start") && !is_sign_in("/api/sign-in"));
}

#[tokio::test]
async fn a_refusal_is_a_page_that_says_what_to_do() {
    let answer = page(
        StatusCode::FORBIDDEN,
        "your account <b>here</b> was removed: ask an administrator",
        &["openduct_sso=; Max-Age=0".to_owned()],
    );
    assert_eq!(answer.status(), StatusCode::FORBIDDEN);
    assert_eq!(answer.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(answer.headers()[header::SET_COOKIE], "openduct_sso=; Max-Age=0");
    let body = answer.into_body().collect().await.unwrap().to_bytes();
    let html = String::from_utf8(body.to_vec()).unwrap();
    assert!(
        html.contains("Your account &lt;b&gt;here&lt;/b&gt; was removed: ask an administrator."),
        "{html}"
    );
    assert!(html.contains("<a href=\"/\">Back to signing in</a>"));
    let sent = redirect("/", &["a=1".to_owned(), "b=2".to_owned()]);
    assert_eq!(sent.status(), StatusCode::SEE_OTHER);
    assert_eq!(sent.headers()[header::LOCATION], "/");
    assert_eq!(sent.headers().get_all(header::SET_COOKIE).iter().count(), 2);
}
