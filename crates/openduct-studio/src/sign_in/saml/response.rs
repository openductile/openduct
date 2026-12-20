// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A SAML 2.0 `Response`, checked as the Web Browser SSO profile asks, before a word of it is believed:
//!
//! - **Parsed safely**: no DTD (so no entity of any kind), at most 512 KiB.
//! - **Signed by the identity provider**: the whole response, or its assertion, by a key of the provider's metadata
//!   alone - a key the document carries is never used. Every signature in it must hold; one must cover the response
//!   (the root) or the assertion, enveloped in the element it covers; SHA-1 is refused; only the enveloped-signature
//!   and canonicalization transforms are taken.
//! - **Signature wrapping**: the document holds exactly one assertion, a child of the response; two elements with
//!   one id are refused (by the signature check); and every value is read from that assertion's own element - the
//!   one the signature covers - with the text of an element read whole, comments and all, so a comment cannot cut a
//!   value short.
//! - **For this studio, now**: the response's `Destination` and the bearer confirmation's `Recipient` are the
//!   studio's address for answers; the audience is the studio's entity id; `NotBefore` and `NotOnOrAfter` (of the
//!   conditions and of the confirmation) hold now, with two minutes' leeway; the issuer is the provider's; the status
//!   is success; `InResponseTo` is the request this browser sent (or absent, for a sign-in the provider started).
//!   Taking the assertion's id once, so it cannot be played again, is the caller's.

use bergshamra::xml::uppsala::{self, Document, NodeId};
use bergshamra::{DsigContext, KeysManager, VerifyResult};

pub(crate) const PROTOCOL: &str = "urn:oasis:names:tc:SAML:2.0:protocol";
pub(crate) const ASSERTION: &str = "urn:oasis:names:tc:SAML:2.0:assertion";
const DSIG: &str = "http://www.w3.org/2000/09/xmldsig#";
const SUCCESS: &str = "urn:oasis:names:tc:SAML:2.0:status:Success";
const BEARER: &str = "urn:oasis:names:tc:SAML:2.0:cm:bearer";
/// The largest response taken, as XML.
pub(crate) const MAX_XML: usize = 512 * 1024;
/// The clocks' leeway, in seconds.
const LEEWAY: i64 = 120;
/// The transforms a signature of a response may use.
const TRANSFORMS: &[&str] = &[
    "http://www.w3.org/2000/09/xmldsig#enveloped-signature",
    "http://www.w3.org/2001/10/xml-exc-c14n#",
    "http://www.w3.org/2001/10/xml-exc-c14n#WithComments",
    "http://www.w3.org/TR/2001/REC-xml-c14n-20010315",
    "http://www.w3.org/TR/2001/REC-xml-c14n-20010315#WithComments",
    "http://www.w3.org/2006/12/xml-c14n11",
];

/// What the response must be answering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Answering<'a> {
    /// A request of the studio's: `InResponseTo` must be present, and be this one (`Some`), or is matched later
    /// (`None`: to the request the browser holds).
    Request(Option<&'a str>),
    /// Either: a request's answer (matched later), or a sign-in the provider started (no `InResponseTo`).
    Either,
}

/// What a response must say.
#[derive(Debug, Clone)]
pub(crate) struct Expect<'a> {
    pub idp: &'a str,
    pub sp: &'a str,
    pub acs: &'a str,
    pub answering: Answering<'a>,
    /// Now, in seconds.
    pub now: i64,
}

/// What a response that passed says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Asserted {
    /// The assertion's id, and until when it could be taken (to take it once).
    pub id: String,
    pub until: i64,
    /// The request it answers, if one.
    pub in_response_to: Option<String>,
    pub name_id: String,
    pub name_id_format: Option<String>,
    pub session: Option<String>,
    /// Each attribute's name (and friendly name), and its values.
    pub attributes: Vec<(String, Option<String>, Vec<String>)>,
}

fn element_is(doc: &Document<'_>, id: NodeId, ns: &str, local: &str) -> bool {
    doc.element_qname_parts(id)
        .is_some_and(|(n, _, l)| n == Some(ns) && l == local)
}

/// The child elements of `id` that are `ns:local`.
fn children(doc: &Document<'_>, id: NodeId, ns: &str, local: &str) -> Vec<NodeId> {
    doc.children(id)
        .into_iter()
        .filter(|c| element_is(doc, *c, ns, local))
        .collect()
}

/// The one child `ns:local` of `id`, or none; two are refused.
fn one(doc: &Document<'_>, id: NodeId, ns: &str, local: &str) -> Result<Option<NodeId>, String> {
    match children(doc, id, ns, local).as_slice() {
        [] => Ok(None),
        [c] => Ok(Some(*c)),
        _ => Err(format!("it has more than one {local}")),
    }
}

/// Every element `ns:local` in the document, however deep.
fn everywhere(doc: &Document<'_>, ns: &str, local: &str) -> usize {
    let mut count = 0;
    let mut stack = vec![doc.root()];
    while let Some(id) = stack.pop() {
        if element_is(doc, id, ns, local) {
            count += 1;
        }
        stack.extend(doc.children(id));
    }
    count
}

/// The whole text of an element: every text in it, so a comment inside cannot cut it short.
fn text(doc: &Document<'_>, id: NodeId) -> String {
    doc.text_content_deep(id).trim().to_owned()
}

/// A time as SAML writes it (`2026-12-13T10:00:00Z`), in seconds.
fn time(text: &str, what: &str) -> Result<i64, String> {
    chrono::DateTime::parse_from_rfc3339(text.trim())
        .map(|t| t.timestamp())
        .map_err(|_| format!("its {what} is not a time"))
}

fn attr<'d>(doc: &'d Document<'_>, id: NodeId, name: &str) -> Option<&'d str> {
    doc.get_attribute(id, name)
}

/// Checks `xml`, signed by a key of `certificates` (DER), as `expect` says.
pub(crate) fn check(xml: &str, certificates: &[Vec<u8>], expect: &Expect<'_>) -> Result<Asserted, String> {
    if xml.len() > MAX_XML {
        return Err("it is too large".to_owned());
    }
    let doc = uppsala::Parser::new()
        .with_forbid_dtd(true)
        .parse(xml)
        .map_err(|_| "it is not XML this studio reads (a DTD is never taken)".to_owned())?;
    let root = doc.document_element().ok_or("it is empty")?;
    if !element_is(&doc, root, PROTOCOL, "Response") {
        return Err("it is not a SAML response".to_owned());
    }
    if attr(&doc, root, "Version") != Some("2.0") {
        return Err("it is not SAML 2.0".to_owned());
    }
    if everywhere(&doc, ASSERTION, "EncryptedAssertion") > 0 {
        return Err(
            "its assertion is encrypted, which this studio does not read: turn off encrypting assertions \
                    for it at the provider"
                .to_owned(),
        );
    }
    if everywhere(&doc, ASSERTION, "Assertion") != 1 {
        return Err("it does not hold exactly one assertion".to_owned());
    }
    let assertion =
        one(&doc, root, ASSERTION, "Assertion")?.ok_or("its assertion is not where SAML puts it")?;
    let response_signed = signed(&doc, root, assertion, certificates)?;
    // The response: for this studio, from the provider, a success, answering what it should.
    match attr(&doc, root, "Destination") {
        Some(d) if d != expect.acs => return Err("it was sent to another address".to_owned()),
        None if response_signed => return Err("it is signed but names no Destination".to_owned()),
        _ => {}
    }
    if let Some(issuer) = one(&doc, root, ASSERTION, "Issuer")?
        && text(&doc, issuer) != expect.idp
    {
        return Err("it was issued by another provider".to_owned());
    }
    let status = one(&doc, root, PROTOCOL, "Status")?.ok_or("it has no status")?;
    let code = one(&doc, status, PROTOCOL, "StatusCode")?.ok_or("it has no status code")?;
    let code = attr(&doc, code, "Value").unwrap_or_default();
    if code != SUCCESS {
        let short: String = code
            .rsplit(':')
            .next()
            .unwrap_or_default()
            .chars()
            .take(60)
            .collect();
        return Err(format!("the provider did not sign the person in ({short})"));
    }
    let in_response_to = attr(&doc, root, "InResponseTo").map(str::to_owned);
    match (expect.answering, &in_response_to) {
        (Answering::Request(Some(asked)), Some(given)) if asked == given => {}
        (Answering::Request(None) | Answering::Either, Some(_)) | (Answering::Either, None) => {}
        (Answering::Request(_), _) => return Err("it does not answer a request of this studio's".to_owned()),
    }
    assertion_of(&doc, assertion, expect, in_response_to)
}

/// Whether the response is signed by the provider (else its assertion is: one of them must be), and every
/// signature holds.
fn signed(
    doc: &Document<'_>,
    root: NodeId,
    assertion: NodeId,
    certificates: &[Vec<u8>],
) -> Result<bool, String> {
    let mut keys = KeysManager::new();
    for der in certificates {
        let key = bergshamra::keys::loader::load_x509_cert_der(der)
            .map_err(|_| "the provider's certificate cannot be read".to_owned())?;
        keys.add_key(key);
    }
    // Keys of the provider's metadata alone; references only where SAML puts them.
    let ctx = DsigContext::new(keys);
    let results = bergshamra::dsig::verify::verify_all_document(&ctx, doc)
        .map_err(|_| "it is not signed, or its signature cannot be read".to_owned())?;
    let (mut response, mut assertion_signed) = (false, false);
    for result in results {
        let VerifyResult::Valid {
            signature_node,
            references,
            ..
        } = result
        else {
            return Err("its signature is not the provider's".to_owned());
        };
        algorithms_fine(doc, signature_node)?;
        let parent = doc.parent(signature_node);
        for reference in references.iter().filter(|r| r.digest_verified) {
            match reference.resolved_node {
                Some(n) if n == root && parent == Some(root) => response = true,
                Some(n) if n == assertion && parent == Some(assertion) => assertion_signed = true,
                _ => {}
            }
        }
    }
    if !response && !assertion_signed {
        return Err("neither it nor its assertion is signed by the provider".to_owned());
    }
    Ok(response)
}

/// SHA-1 is not taken, nor any transform but SAML's.
fn algorithms_fine(doc: &Document<'_>, signature: NodeId) -> Result<(), String> {
    let mut stack = vec![signature];
    while let Some(id) = stack.pop() {
        let local = doc
            .element_qname_parts(id)
            .filter(|(n, _, _)| *n == Some(DSIG))
            .map(|(_, _, l)| l);
        let algorithm = attr(doc, id, "Algorithm").unwrap_or_default();
        match local {
            Some("SignatureMethod" | "DigestMethod") if algorithm.ends_with("sha1") => {
                return Err(
                    "it is signed with SHA-1, which is not taken: have the provider sign with SHA-256"
                        .to_owned(),
                );
            }
            Some("Transform") if !TRANSFORMS.contains(&algorithm) => {
                return Err("its signature uses a transform SAML does not".to_owned());
            }
            _ => {}
        }
        stack.extend(doc.children(id));
    }
    Ok(())
}

fn assertion_of(
    doc: &Document<'_>,
    assertion: NodeId,
    expect: &Expect<'_>,
    in_response_to: Option<String>,
) -> Result<Asserted, String> {
    let now = expect.now;
    if attr(doc, assertion, "Version") != Some("2.0") {
        return Err("its assertion is not SAML 2.0".to_owned());
    }
    let id = attr(doc, assertion, "ID")
        .filter(|i| !i.is_empty())
        .ok_or("its assertion has no ID")?;
    let issuer = one(doc, assertion, ASSERTION, "Issuer")?.ok_or("its assertion names no issuer")?;
    if text(doc, issuer) != expect.idp {
        return Err("its assertion was issued by another provider".to_owned());
    }
    // The subject, confirmed as the bearer's, for this studio's address, now.
    let subject = one(doc, assertion, ASSERTION, "Subject")?.ok_or("its assertion has no subject")?;
    if one(doc, subject, ASSERTION, "EncryptedID")?.is_some() {
        return Err("its subject is encrypted, which this studio does not read".to_owned());
    }
    let name_id = one(doc, subject, ASSERTION, "NameID")?.ok_or("its subject has no NameID")?;
    let name_id_format = attr(doc, name_id, "Format").map(str::to_owned);
    let name_id = text(doc, name_id);
    if name_id.is_empty() {
        return Err("its NameID is empty".to_owned());
    }
    let mut until = None;
    for confirmation in children(doc, subject, ASSERTION, "SubjectConfirmation") {
        if attr(doc, confirmation, "Method") != Some(BEARER) {
            continue;
        }
        let Some(data) = one(doc, confirmation, ASSERTION, "SubjectConfirmationData")? else {
            continue;
        };
        let recipient = attr(doc, data, "Recipient");
        let not_after = attr(doc, data, "NotOnOrAfter")
            .map(|t| time(t, "NotOnOrAfter"))
            .transpose()?;
        let not_before = attr(doc, data, "NotBefore")
            .map(|t| time(t, "NotBefore"))
            .transpose()?;
        let answers = attr(doc, data, "InResponseTo");
        let fits = recipient == Some(expect.acs)
            && not_after.is_some_and(|t| now < t + LEEWAY)
            && not_before.is_none_or(|t| t <= now + LEEWAY)
            && answers == in_response_to.as_deref();
        if fits {
            until = not_after;
            break;
        }
    }
    let until = until.ok_or(
        "its subject is not confirmed for this studio now (Recipient, NotOnOrAfter or InResponseTo): check the \
         studio's address for answers at the provider, and both clocks",
    )?;
    let conditions =
        one(doc, assertion, ASSERTION, "Conditions")?.ok_or("its assertion has no conditions")?;
    if let Some(t) = attr(doc, conditions, "NotBefore")
        && time(t, "NotBefore")? > now + LEEWAY
    {
        return Err("its assertion is not valid yet: check both clocks".to_owned());
    }
    let ends = attr(doc, conditions, "NotOnOrAfter")
        .map(|t| time(t, "NotOnOrAfter"))
        .transpose()?;
    if ends.is_some_and(|t| now >= t + LEEWAY) {
        return Err("its assertion has expired".to_owned());
    }
    let restrictions = children(doc, conditions, ASSERTION, "AudienceRestriction");
    let for_us = |r: &NodeId| {
        children(doc, *r, ASSERTION, "Audience")
            .iter()
            .any(|a| text(doc, *a) == expect.sp)
    };
    if restrictions.is_empty() || !restrictions.iter().all(for_us) {
        return Err(
            "its assertion is for another service: check the studio's entity id at the provider".to_owned(),
        );
    }
    let authn = children(doc, assertion, ASSERTION, "AuthnStatement");
    let first = authn.first().ok_or("its assertion says nothing of a sign-in")?;
    if let Some(t) = attr(doc, *first, "SessionNotOnOrAfter")
        && time(t, "SessionNotOnOrAfter")? <= now
    {
        return Err("the sign-in it says of has ended".to_owned());
    }
    let session = attr(doc, *first, "SessionIndex").map(str::to_owned);
    let mut attributes = Vec::new();
    for statement in children(doc, assertion, ASSERTION, "AttributeStatement") {
        for a in children(doc, statement, ASSERTION, "Attribute") {
            let name = attr(doc, a, "Name").unwrap_or_default().to_owned();
            let friendly = attr(doc, a, "FriendlyName").map(str::to_owned);
            let values = children(doc, a, ASSERTION, "AttributeValue")
                .iter()
                .map(|v| text(doc, *v))
                .take(5_000)
                .collect();
            attributes.push((name, friendly, values));
        }
    }
    Ok(Asserted {
        id: id.to_owned(),
        until: until.max(ends.unwrap_or(until)),
        in_response_to,
        name_id,
        name_id_format,
        session,
        attributes,
    })
}

#[cfg(test)]
#[path = "response_tests.rs"]
pub(crate) mod tests;
