// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The provider's metadata read, the studio's request and metadata written, a signed request's signature, and who
//! an assertion says a person is.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::io::Read as _;

use serde_json::json;

use super::response::tests::Signer;
use super::*;

pub(crate) fn idp_metadata(cert_der: &[u8], sso: &str) -> String {
    format!(
        r#"<?xml version="1.0"?><md:EntityDescriptor xmlns:md="{METADATA}" entityID="https://idp.example.com/metadata"><md:IDPSSODescriptor WantAuthnRequestsSigned="false" protocolSupportEnumeration="urn:oasis:names:tc:SAML:2.0:protocol"><md:KeyDescriptor use="signing"><ds:KeyInfo xmlns:ds="{DSIG}"><ds:X509Data><ds:X509Certificate>
{}
</ds:X509Certificate></ds:X509Data></ds:KeyInfo></md:KeyDescriptor><md:KeyDescriptor use="encryption"><ds:KeyInfo xmlns:ds="{DSIG}"><ds:X509Data><ds:X509Certificate>bm90IGEga2V5</ds:X509Certificate></ds:X509Data></ds:KeyInfo></md:KeyDescriptor><md:SingleLogoutService Binding="{REDIRECT}" Location="{sso}/logout"/><md:SingleSignOnService Binding="{POST}" Location="{sso}/post"/><md:SingleSignOnService Binding="{REDIRECT}" Location="{sso}"/></md:IDPSSODescriptor></md:EntityDescriptor>"#,
        STANDARD.encode(cert_der)
    )
}

fn base() -> Base {
    Base {
        url: "https://flows.example.com".to_owned(),
    }
}

fn settings(dir: &std::path::Path, extra: Value) -> Value {
    let signer = Signer::new();
    let file = dir.join("idp.xml");
    std::fs::write(
        &file,
        idp_metadata(&signer.cert_der, "https://idp.example.com/sso"),
    )
    .unwrap();
    let mut v = json!({ "idp_metadata_file": file.to_str().unwrap() });
    for (k, x) in extra.as_object().unwrap() {
        v[k] = x.clone();
    }
    v
}

#[test]
fn the_providers_metadata_is_read_for_its_signing_keys_and_addresses() {
    let signer = Signer::new();
    let idp = read_metadata(
        &idp_metadata(&signer.cert_der, "https://idp.example.com/sso"),
        None,
    )
    .unwrap();
    assert_eq!(idp.entity_id, "https://idp.example.com/metadata");
    assert_eq!(
        idp.certificates,
        vec![signer.cert_der.clone()],
        "the signing key alone"
    );
    assert_eq!(
        idp.sign_in, "https://idp.example.com/sso",
        "the redirect binding's"
    );
    assert_eq!(
        idp.sign_out.as_deref(),
        Some("https://idp.example.com/sso/logout")
    );
    assert!(!idp.wants_signed_requests);
    let plain = idp_metadata(&signer.cert_der, "http://idp.example.com/sso");
    assert!(read_metadata(&plain, None).unwrap_err().contains("https://"));
    let wrong_entity = read_metadata(
        &idp_metadata(&signer.cert_der, "https://idp.example.com/sso"),
        Some("x"),
    );
    assert!(wrong_entity.unwrap_err().contains("by that id"));
    assert!(read_metadata("<!DOCTYPE x []><x/>", None).is_err(), "no DTD");
    let keyless = idp_metadata(&signer.cert_der, "https://idp.example.com/sso").replace(
        r#"<md:KeyDescriptor use="signing">"#,
        r#"<md:KeyDescriptor use="encryption">"#,
    );
    assert!(read_metadata(&keyless, None).is_err());
}

#[test]
fn a_request_goes_by_the_redirect_binding_and_is_signed_with_the_studios_key() {
    let dir = tempfile::tempdir().unwrap();
    let saml = Saml::read(&settings(dir.path(), json!({})), "corp", &base()).unwrap();
    assert_eq!(saml.entity_id, "https://flows.example.com/sso/corp/metadata");
    assert_eq!(saml.acs, "https://flows.example.com/sso/corp/acs");
    let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let (to, id) = runtime.block_on(saml.start()).unwrap();
    assert!(id.starts_with('_') && id.len() == 41, "{id}");
    let url = reqwest::Url::parse(&to).unwrap();
    assert_eq!(url.host_str(), Some("idp.example.com"));
    let packed = url.query_pairs().find(|(k, _)| k == "SAMLRequest").unwrap().1;
    let mut xml = String::new();
    flate2::read::DeflateDecoder::new(&STANDARD.decode(packed.as_bytes()).unwrap()[..])
        .read_to_string(&mut xml)
        .unwrap();
    assert!(xml.contains(&format!(r#"ID="{id}""#)), "{xml}");
    assert!(xml.contains(r#"AssertionConsumerServiceURL="https://flows.example.com/sso/corp/acs""#));
    assert!(xml.contains("<saml:Issuer>https://flows.example.com/sso/corp/metadata</saml:Issuer>"));
    assert!(
        url.query_pairs().all(|(k, _)| k != "Signature"),
        "no key, no signature"
    );
    let metadata = saml.metadata();
    assert!(metadata.contains(r#"AuthnRequestsSigned="false""#) && !metadata.contains("SingleLogoutService"));

    // With the studio's key: the query signed, RSA-SHA256, as the binding says.
    let key = rcgen::KeyPair::from_pem(&std::fs::read_to_string(RSA_KEY).unwrap()).unwrap();
    let cert = rcgen::CertificateParams::new(vec!["flows.example.com".to_owned()])
        .unwrap()
        .self_signed(&key)
        .unwrap();
    let (key_file, cert_file) = (dir.path().join("sp.key"), dir.path().join("sp.crt"));
    std::fs::copy(RSA_KEY, &key_file).unwrap();
    std::fs::write(&cert_file, cert.pem()).unwrap();
    let signed = Saml::read(
        &settings(
            dir.path(),
            json!({ "key_file": key_file.to_str().unwrap(), "certificate_file": cert_file.to_str().unwrap() }),
        ),
        "corp",
        &base(),
    )
    .unwrap();
    let (to, _) = runtime.block_on(signed.start()).unwrap();
    let query = to.split_once('?').unwrap().1;
    let (signed_part, signature) = query.rsplit_once("&Signature=").unwrap();
    assert!(signed_part.contains("&SigAlg=http%3A%2F%2Fwww.w3.org%2F2001%2F04%2Fxmldsig-more%23rsa-sha256"));
    let signature: String = url::form_urlencoded::parse(format!("s={signature}").as_bytes())
        .next()
        .unwrap()
        .1
        .into_owned();
    let public = ring::signature::UnparsedPublicKey::new(
        &ring::signature::RSA_PKCS1_2048_8192_SHA256,
        signed.key.as_ref().unwrap().public().as_ref().to_vec(),
    );
    public
        .verify(signed_part.as_bytes(), &STANDARD.decode(signature).unwrap())
        .expect("the request's signature holds");
    let metadata = signed.metadata();
    assert!(metadata.contains(r#"AuthnRequestsSigned="true""#));
    assert!(metadata.contains("https://flows.example.com/sso/corp/signed-out"));
    assert!(metadata.contains(&STANDARD.encode(cert.der())));
}

const RSA_KEY: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../openduct-flow/tests/fixtures/jwt/rsa.pem"
);

#[test]
fn wrong_settings_say_what_to_fix() {
    let dir = tempfile::tempdir().unwrap();
    for (extra, says) in [
        (
            json!({ "idp_metadata_url": "https://idp.example.com/md" }),
            "one of idp_metadata_file",
        ),
        (
            json!({ "key_file": "/nonexistent/sp.key" }),
            "key_file /nonexistent/sp.key: cannot read it",
        ),
        (json!({ "flavour": "x" }), "unknown field"),
    ] {
        let why = Saml::read(&settings(dir.path(), extra.clone()), "corp", &base()).unwrap_err();
        assert!(why.contains(says), "{extra}: {why}");
    }
    let key_file = dir.path().join("sp.key");
    std::fs::copy(RSA_KEY, &key_file).unwrap();
    let why = Saml::read(
        &settings(dir.path(), json!({ "key_file": key_file.to_str().unwrap() })),
        "corp",
        &base(),
    )
    .unwrap_err();
    assert!(why.contains("go together"), "{why}");
    let url_only = json!({ "idp_metadata_url": "http://idp.example.com/md" });
    assert!(
        Saml::read(&url_only, "corp", &base())
            .unwrap_err()
            .contains("https://")
    );
}

#[test]
fn who_an_assertion_says_the_person_is() {
    let dir = tempfile::tempdir().unwrap();
    let saml = Saml::read(&settings(dir.path(), json!({})), "corp", &base()).unwrap();
    let mut asserted = Asserted {
        id: "_a1".to_owned(),
        until: 0,
        in_response_to: None,
        name_id: "Ann@Example.com".to_owned(),
        name_id_format: Some(EMAIL_FORMAT.to_owned()),
        session: Some("s-1".to_owned()),
        attributes: vec![
            ("displayName".to_owned(), None, vec!["Ann Lee".to_owned()]),
            (
                "groups".to_owned(),
                None,
                vec!["/Engineering".to_owned(), "staff".to_owned()],
            ),
        ],
    };
    let person = saml.identity(&asserted);
    assert_eq!(person.subject, "Ann@Example.com");
    assert_eq!(
        (person.email.as_str(), person.email_trusted),
        ("ann@example.com", true)
    );
    assert_eq!(person.name, "Ann Lee");
    assert_eq!(
        person.groups,
        Groups::Known(vec!["engineering".to_owned(), "staff".to_owned()])
    );
    assert_eq!(person.session.as_deref(), Some("s-1"));
    // A transient NameID: the person is their address.
    asserted.name_id_format = Some(TRANSIENT.to_owned());
    asserted.attributes.push((
        "urn:oid:0.9.2342.19200300.100.1.3".to_owned(),
        Some("mail".to_owned()),
        vec!["ann@example.com".to_owned()],
    ));
    let person = saml.identity(&asserted);
    assert_eq!(person.subject, "email:ann@example.com");
    assert_eq!(person.email, "ann@example.com");
    assert_eq!(
        escape(r#"<a href="x">&'"#),
        "&lt;a href=&quot;x&quot;&gt;&amp;&apos;"
    );
}
