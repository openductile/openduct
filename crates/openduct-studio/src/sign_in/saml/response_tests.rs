// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! SAML responses made and signed here, with keys made for these tests: one that passes, and one for every reason a
//! response is refused - no signature, another key's, changed after it was signed, wrapped around another
//! assertion, cut short by a comment, for another audience or address, too early or too late, an answer to another
//! request, SHA-1, a DTD, encrypted, not a success.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use bergshamra::{DsigContext, KeysManager};

use super::*;

pub(crate) const IDP: &str = "https://idp.example.com/metadata";
pub(crate) const SP: &str = "https://flows.example.com/sso/corp/metadata";
pub(crate) const ACS: &str = "https://flows.example.com/sso/corp/acs";
pub(crate) const REQUEST: &str = "_4f1c2a9e0b7d4e3f8a6c5b2d1e0f9a8b7c6d5e4f";
const NOW: i64 = 1_800_000_000;

/// A key of the provider's: its PEM, and its certificate's DER.
pub(crate) struct Signer {
    pub key_pem: String,
    pub cert_der: Vec<u8>,
}

impl Signer {
    pub(crate) fn new() -> Self {
        let key = rcgen::KeyPair::generate().unwrap();
        let cert = rcgen::CertificateParams::new(vec!["idp.example.com".to_owned()])
            .unwrap()
            .self_signed(&key)
            .unwrap();
        Self {
            key_pem: key.serialize_pem(),
            cert_der: cert.der().to_vec(),
        }
    }

    /// `template` with its (first) signature made.
    pub(crate) fn sign(&self, template: &str) -> String {
        let mut keys = KeysManager::new();
        keys.add_key(bergshamra::keys::loader::load_pem_auto(self.key_pem.as_bytes(), None).unwrap());
        bergshamra::sign(&DsigContext::new(keys), template).unwrap()
    }
}

fn time(at: i64) -> String {
    chrono::DateTime::from_timestamp(at, 0)
        .unwrap()
        .format("%Y-%m-%dT%H:%M:%SZ")
        .to_string()
}

/// A signature template covering the element whose ID is `id`.
pub(crate) fn signature(id: &str, digest: &str) -> String {
    format!(
        r##"<ds:Signature xmlns:ds="http://www.w3.org/2000/09/xmldsig#"><ds:SignedInfo><ds:CanonicalizationMethod Algorithm="http://www.w3.org/2001/10/xml-exc-c14n#"/><ds:SignatureMethod Algorithm="http://www.w3.org/2001/04/xmldsig-more#ecdsa-sha256"/><ds:Reference URI="#{id}"><ds:Transforms><ds:Transform Algorithm="http://www.w3.org/2000/09/xmldsig#enveloped-signature"/><ds:Transform Algorithm="http://www.w3.org/2001/10/xml-exc-c14n#"/></ds:Transforms><ds:DigestMethod Algorithm="{digest}"/><ds:DigestValue></ds:DigestValue></ds:Reference></ds:SignedInfo><ds:SignatureValue></ds:SignatureValue></ds:Signature>"##
    )
}

pub(crate) const SHA256: &str = "http://www.w3.org/2001/04/xmlenc#sha256";

/// What a response made here says; each test changes what it needs.
#[derive(Clone)]
pub(crate) struct Made {
    pub response_id: String,
    pub assertion_id: String,
    pub destination: String,
    pub recipient: String,
    pub audience: String,
    pub issuer: String,
    pub in_response_to: Option<String>,
    pub name_id: String,
    pub not_before: i64,
    pub not_after: i64,
    pub status: String,
    pub groups: Vec<String>,
    /// Sign the response (else the assertion).
    pub sign_response: bool,
    pub digest: String,
}

impl Made {
    pub(crate) fn new(now: i64) -> Self {
        Self {
            response_id: "_r1".to_owned(),
            assertion_id: "_a1".to_owned(),
            destination: ACS.to_owned(),
            recipient: ACS.to_owned(),
            audience: SP.to_owned(),
            issuer: IDP.to_owned(),
            in_response_to: Some(REQUEST.to_owned()),
            name_id: "ann@example.com".to_owned(),
            not_before: now - 30,
            not_after: now + 300,
            status: "urn:oasis:names:tc:SAML:2.0:status:Success".to_owned(),
            groups: vec!["engineering".to_owned(), "/staff".to_owned()],
            sign_response: true,
            digest: SHA256.to_owned(),
        }
    }

    pub(crate) fn assertion(&self, now: i64) -> String {
        let irt = self
            .in_response_to
            .as_ref()
            .map_or_else(String::new, |r| format!(r#" InResponseTo="{r}""#));
        let signature = if self.sign_response {
            String::new()
        } else {
            signature(&self.assertion_id, &self.digest)
        };
        let groups: String = self
            .groups
            .iter()
            .map(|g| format!("<saml:AttributeValue>{g}</saml:AttributeValue>"))
            .collect();
        format!(
            r#"<saml:Assertion xmlns:saml="{ASSERTION}" ID="{id}" Version="2.0" IssueInstant="{at}"><saml:Issuer>{issuer}</saml:Issuer>{signature}<saml:Subject><saml:NameID Format="urn:oasis:names:tc:SAML:1.1:nameid-format:emailAddress">{name_id}</saml:NameID><saml:SubjectConfirmation Method="urn:oasis:names:tc:SAML:2.0:cm:bearer"><saml:SubjectConfirmationData{irt} NotOnOrAfter="{until}" Recipient="{recipient}"/></saml:SubjectConfirmation></saml:Subject><saml:Conditions NotBefore="{from}" NotOnOrAfter="{until}"><saml:AudienceRestriction><saml:Audience>{audience}</saml:Audience></saml:AudienceRestriction></saml:Conditions><saml:AuthnStatement AuthnInstant="{at}" SessionIndex="s-77"><saml:AuthnContext><saml:AuthnContextClassRef>urn:oasis:names:tc:SAML:2.0:ac:classes:Password</saml:AuthnContextClassRef></saml:AuthnContext></saml:AuthnStatement><saml:AttributeStatement><saml:Attribute Name="displayName"><saml:AttributeValue>Ann Lee</saml:AttributeValue></saml:Attribute><saml:Attribute Name="groups">{groups}</saml:Attribute></saml:AttributeStatement></saml:Assertion>"#,
            id = self.assertion_id,
            at = time(now),
            issuer = self.issuer,
            name_id = self.name_id,
            until = time(self.not_after),
            from = time(self.not_before),
            recipient = self.recipient,
            audience = self.audience,
        )
    }

    /// The response, its signature still to be made.
    pub(crate) fn template(&self, now: i64) -> String {
        let irt = self
            .in_response_to
            .as_ref()
            .map_or_else(String::new, |r| format!(r#" InResponseTo="{r}""#));
        let signature = if self.sign_response {
            signature(&self.response_id, &self.digest)
        } else {
            String::new()
        };
        format!(
            r#"<samlp:Response xmlns:samlp="{PROTOCOL}" xmlns:saml="{ASSERTION}" ID="{id}" Version="2.0" IssueInstant="{at}" Destination="{destination}"{irt}><saml:Issuer>{issuer}</saml:Issuer>{signature}<samlp:Status><samlp:StatusCode Value="{status}"/></samlp:Status>{assertion}</samlp:Response>"#,
            id = self.response_id,
            at = time(now),
            destination = self.destination,
            issuer = self.issuer,
            status = self.status,
            assertion = self.assertion(now),
        )
    }

    pub(crate) fn signed(&self, signer: &Signer, now: i64) -> String {
        signer.sign(&self.template(now))
    }
}

fn expect(answering: Answering<'_>) -> Expect<'_> {
    Expect {
        idp: IDP,
        sp: SP,
        acs: ACS,
        answering,
        now: NOW,
    }
}

fn checked_with(xml: &str, signer: &Signer) -> Result<Asserted, String> {
    check(
        xml,
        std::slice::from_ref(&signer.cert_der),
        &expect(Answering::Request(Some(REQUEST))),
    )
}

#[test]
fn a_signed_response_for_this_studio_passes() {
    let signer = Signer::new();
    let made = Made::new(NOW);
    let asserted = checked_with(&made.signed(&signer, NOW), &signer).unwrap();
    assert_eq!(asserted.id, "_a1");
    assert_eq!(asserted.name_id, "ann@example.com");
    assert_eq!(asserted.in_response_to.as_deref(), Some(REQUEST));
    assert_eq!(asserted.session.as_deref(), Some("s-77"));
    assert_eq!(asserted.until, NOW + 300);
    assert!(asserted.attributes.contains(&(
        "groups".to_owned(),
        None,
        vec!["engineering".to_owned(), "/staff".to_owned()]
    )));
    // Its assertion signed instead of the whole response: as good.
    let made = Made {
        sign_response: false,
        ..Made::new(NOW)
    };
    assert!(checked_with(&made.signed(&signer, NOW), &signer).is_ok());
    // Matched later, to the request the browser holds.
    let later = check(
        &Made::new(NOW).signed(&signer, NOW),
        std::slice::from_ref(&signer.cert_der),
        &expect(Answering::Request(None)),
    );
    assert!(later.is_ok());
}

fn refused(xml: &str, signer: &Signer, says: &str) {
    let why = checked_with(xml, signer).unwrap_err();
    assert!(why.contains(says), "wanted {says:?}, got {why:?}");
}

#[test]
fn an_unsigned_or_wrongly_signed_response_is_refused() {
    let signer = Signer::new();
    let made = Made::new(NOW);
    // No signature at all.
    let bare = made.template(NOW).replace(&signature("_r1", SHA256), "");
    refused(&bare, &signer, "not signed");
    // Signed by a key the provider's metadata does not hold (the document's own KeyInfo is never used).
    let stranger = Signer::new();
    refused(&made.signed(&stranger, NOW), &signer, "not the provider's");
    // Changed after it was signed.
    let signed = made.signed(&signer, NOW);
    refused(
        &signed.replace("ann@example.com", "admin@example.com"),
        &signer,
        "not the provider's",
    );
    // A signature over the template's empty values (never made).
    refused(&made.template(NOW), &signer, "not the provider's");
    // SHA-1.
    let sha1 = Made {
        digest: "http://www.w3.org/2000/09/xmldsig#sha1".to_owned(),
        ..Made::new(NOW)
    };
    refused(&sha1.signed(&signer, NOW), &signer, "SHA-1");
}

#[test]
fn signature_wrapping_is_refused() {
    let signer = Signer::new();
    // The provider signed ann's assertion alone; an attacker adds an assertion of their own beside it, or wraps the
    // signed one inside theirs.
    let made = Made {
        sign_response: false,
        ..Made::new(NOW)
    };
    let signed = made.signed(&signer, NOW);
    let start = signed.find("<saml:Assertion").unwrap();
    let end = signed.find("</saml:Assertion>").unwrap() + "</saml:Assertion>".len();
    let original = &signed[start..end];
    let evil = Made {
        assertion_id: "_evil".to_owned(),
        name_id: "admin@example.com".to_owned(),
        sign_response: true, // no signature inside
        ..Made::new(NOW)
    }
    .assertion(NOW);
    let beside = signed.replace(original, &format!("{evil}{original}"));
    refused(&beside, &signer, "exactly one assertion");
    let inside = signed.replace(
        original,
        &evil.replace(
            "</saml:Assertion>",
            &format!("<saml:Advice>{original}</saml:Advice></saml:Assertion>"),
        ),
    );
    refused(&inside, &signer, "exactly one assertion");
    // Signed response moved into an extension, an unsigned one in its place.
    let response = Made::new(NOW).signed(&signer, NOW);
    let assertion_start = response.find("<saml:Assertion").unwrap();
    let assertion_end = response.find("</saml:Assertion>").unwrap() + "</saml:Assertion>".len();
    let swapped = format!(
        "{}{}{}",
        &response[..assertion_start],
        evil,
        &response[assertion_end..]
    );
    refused(&swapped, &signer, "not the provider's");
    // Two elements with one id.
    let twice = signed.replace(
        "<samlp:Status>",
        r#"<samlp:Extensions><x ID="_a1" xmlns="urn:x"/></samlp:Extensions><samlp:Status>"#,
    );
    assert!(checked_with(&twice, &signer).is_err());
}

#[test]
fn a_comment_cannot_cut_a_value_short() {
    let signer = Signer::new();
    let made = Made {
        name_id: "admin@example.com<!---->.evil.example".to_owned(),
        ..Made::new(NOW)
    };
    let asserted = checked_with(&made.signed(&signer, NOW), &signer).unwrap();
    assert_eq!(
        asserted.name_id, "admin@example.com.evil.example",
        "read whole, as it was signed"
    );
}

#[test]
fn a_response_for_another_service_or_time_is_refused() {
    let signer = Signer::new();
    let cases: Vec<(Made, &str)> = vec![
        (
            Made {
                audience: "https://other.example.com".to_owned(),
                ..Made::new(NOW)
            },
            "for another service",
        ),
        (
            Made {
                recipient: "https://other.example.com/acs".to_owned(),
                ..Made::new(NOW)
            },
            "not confirmed",
        ),
        (
            Made {
                destination: "https://other.example.com/acs".to_owned(),
                ..Made::new(NOW)
            },
            "another address",
        ),
        (
            Made {
                issuer: "https://evil.example.com".to_owned(),
                ..Made::new(NOW)
            },
            "another provider",
        ),
        (
            Made {
                not_after: NOW - 300,
                ..Made::new(NOW)
            },
            "not confirmed",
        ),
        (
            Made {
                not_before: NOW + 600,
                ..Made::new(NOW)
            },
            "not valid yet",
        ),
        (
            Made {
                in_response_to: Some("_another".to_owned()),
                ..Made::new(NOW)
            },
            "a request of this studio's",
        ),
        (
            Made {
                in_response_to: None,
                ..Made::new(NOW)
            },
            "a request of this studio's",
        ),
        (
            Made {
                status: "urn:oasis:names:tc:SAML:2.0:status:Requester".to_owned(),
                ..Made::new(NOW)
            },
            "did not sign the person in (Requester)",
        ),
    ];
    for (made, says) in cases {
        refused(&made.signed(&signer, NOW), &signer, says);
    }
    // A sign-in the provider started: taken only where allowed.
    let unasked = Made {
        in_response_to: None,
        ..Made::new(NOW)
    }
    .signed(&signer, NOW);
    let allowed = check(
        &unasked,
        std::slice::from_ref(&signer.cert_der),
        &expect(Answering::Either),
    )
    .unwrap();
    assert_eq!(allowed.in_response_to, None);
}

#[test]
fn what_is_never_read() {
    let signer = Signer::new();
    let made = Made::new(NOW);
    let with_dtd = format!("<!DOCTYPE r [<!ENTITY e \"x\">]>{}", made.signed(&signer, NOW));
    refused(&with_dtd, &signer, "DTD");
    let encrypted = made.template(NOW).replace(
        &made.assertion(NOW),
        &format!(r#"<saml:EncryptedAssertion xmlns:saml="{ASSERTION}"/>"#),
    );
    refused(&encrypted, &signer, "encrypted");
    refused("<x/>", &signer, "not a SAML response");
    refused(&"a".repeat(MAX_XML + 1), &signer, "too large");
}
