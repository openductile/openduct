// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! SAML 2.0: the studio as a service provider (AD FS, Entra ID, Okta, Keycloak, Shibboleth and others).
//!
//! - **The provider's metadata** is read from a file, or from its address (HTTPS) and again after a day: its entity
//!   id, its signing certificates, and where requests go (the HTTP-Redirect binding).
//! - **Sign-in starts at the studio**: an `AuthnRequest` sent with the HTTP-Redirect binding - signed (RSA-SHA256)
//!   when the studio has a key (`key_file`) - and its id kept by the browser. The answer comes back by HTTP-POST to
//!   `/sso/<id>/acs` and is checked in full ([`response`]).
//! - **A sign-in the provider starts** (no request of the studio's) is refused unless `idp_initiated: true`: such an
//!   answer can be fed to anyone's browser.
//! - **The studio's own metadata** is at `/sso/<id>/metadata`, for the provider.
//! - **Signing out** at the provider too, where its metadata gives an address for it and the studio has a key: a
//!   signed `LogoutRequest`, with the HTTP-Redirect binding.

pub(crate) mod response;

use std::io::Write as _;
use std::sync::Mutex;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use bergshamra::xml::uppsala::{self, Document, NodeId};
use ring::signature::RsaKeyPair;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use serde::Deserialize;
use serde_json::Value;

use super::access::{Groups, Identity};
use super::settings::{Base, secret_file, text_file, typed};
use super::web::{Web, checked};
use response::{ASSERTION, Asserted};

const METADATA: &str = "urn:oasis:names:tc:SAML:2.0:metadata";
const DSIG: &str = "http://www.w3.org/2000/09/xmldsig#";
const REDIRECT: &str = "urn:oasis:names:tc:SAML:2.0:bindings:HTTP-Redirect";
const POST: &str = "urn:oasis:names:tc:SAML:2.0:bindings:HTTP-POST";
const RSA_SHA256: &str = "http://www.w3.org/2001/04/xmldsig-more#rsa-sha256";
const EMAIL_FORMAT: &str = "urn:oasis:names:tc:SAML:1.1:nameid-format:emailAddress";
const TRANSIENT: &str = "urn:oasis:names:tc:SAML:2.0:nameid-format:transient";
/// How long metadata read from an address is kept, in seconds.
const KEPT: u64 = 24 * 3600;

/// The attributes an address, a name and groups are looked for in, when the settings do not say.
const EMAILS: &[&str] = &[
    "email",
    "mail",
    "emailaddress",
    "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/emailaddress",
    "urn:oid:0.9.2342.19200300.100.1.3",
];
const NAMES: &[&str] = &[
    "displayname",
    "name",
    "cn",
    "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/name",
    "urn:oid:2.16.840.1.113730.3.1.241",
];
const GROUPS: &[&str] = &[
    "groups",
    "group",
    "memberof",
    "role",
    "http://schemas.microsoft.com/ws/2008/06/identity/claims/groups",
    "http://schemas.xmlsoap.org/claims/group",
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    #[serde(default)]
    idp_metadata_file: Option<String>,
    #[serde(default)]
    idp_metadata_url: Option<String>,
    #[serde(default)]
    idp_entity_id: Option<String>,
    #[serde(default)]
    entity_id: Option<String>,
    #[serde(default)]
    key_file: Option<String>,
    #[serde(default)]
    certificate_file: Option<String>,
    #[serde(default)]
    email_attribute: Option<String>,
    #[serde(default)]
    name_attribute: Option<String>,
    #[serde(default)]
    groups_attribute: Option<String>,
    #[serde(default)]
    idp_initiated: bool,
    #[serde(default)]
    ca_file: Option<String>,
}

/// What the provider's metadata says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Idp {
    pub entity_id: String,
    /// Its signing certificates (DER).
    pub certificates: Vec<Vec<u8>>,
    /// Where requests go, and where signing out goes (HTTP-Redirect).
    pub sign_in: String,
    pub sign_out: Option<String>,
    pub wants_signed_requests: bool,
}

/// Where the provider's metadata comes from.
#[derive(Debug)]
enum Source {
    Read(Idp),
    Address {
        url: String,
        idp_entity: Option<String>,
        kept: Mutex<Option<(Idp, u64)>>,
    },
}

/// A SAML identity provider, and the studio as its service provider.
#[derive(Debug)]
pub(crate) struct Saml {
    source: Source,
    /// The studio's entity id, its address for answers, for signing out, and of its metadata.
    pub entity_id: String,
    pub acs: String,
    signed_out: String,
    key: Option<RsaKeyPair>,
    certificate: Option<String>,
    email_attribute: Option<String>,
    name_attribute: Option<String>,
    groups_attribute: Option<String>,
    pub idp_initiated: bool,
    web: Web,
}

/// `text` written where XML puts text or an attribute's value.
pub(crate) fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn element_is(doc: &Document<'_>, id: NodeId, ns: &str, local: &str) -> bool {
    doc.element_qname_parts(id)
        .is_some_and(|(n, _, l)| n == Some(ns) && l == local)
}

fn children_of(doc: &Document<'_>, id: NodeId, ns: &str, local: &str) -> Vec<NodeId> {
    doc.children(id)
        .into_iter()
        .filter(|c| element_is(doc, *c, ns, local))
        .collect()
}

/// The identity providers a metadata document describes: an `EntityDescriptor`, or an `EntitiesDescriptor` of them.
pub(crate) fn read_metadata(xml: &str, entity: Option<&str>) -> Result<Idp, String> {
    let doc = uppsala::Parser::new()
        .with_forbid_dtd(true)
        .parse(xml)
        .map_err(|_| "the provider's metadata is not XML this studio reads".to_owned())?;
    let root = doc.document_element().ok_or("the provider's metadata is empty")?;
    let entities = if element_is(&doc, root, METADATA, "EntityDescriptor") {
        vec![root]
    } else if element_is(&doc, root, METADATA, "EntitiesDescriptor") {
        children_of(&doc, root, METADATA, "EntityDescriptor")
    } else {
        return Err("the provider's metadata holds no EntityDescriptor".to_owned());
    };
    let providers: Vec<(NodeId, NodeId)> = entities
        .into_iter()
        .filter_map(|e| {
            children_of(&doc, e, METADATA, "IDPSSODescriptor")
                .first()
                .map(|d| (e, *d))
        })
        .filter(|(e, _)| entity.is_none_or(|want| doc.get_attribute(*e, "entityID") == Some(want)))
        .collect();
    let (entity, descriptor) = match providers.as_slice() {
        [one] => *one,
        [] => {
            return Err(
                "the provider's metadata describes no identity provider (IDPSSODescriptor) by that id"
                    .to_owned(),
            );
        }
        _ => {
            return Err(
                "the provider's metadata describes several identity providers: give idp_entity_id".to_owned(),
            );
        }
    };
    let entity_id = doc
        .get_attribute(entity, "entityID")
        .unwrap_or_default()
        .to_owned();
    if entity_id.is_empty() {
        return Err("the provider's metadata names no entityID".to_owned());
    }
    let mut certificates = Vec::new();
    for key in children_of(&doc, descriptor, METADATA, "KeyDescriptor") {
        if doc.get_attribute(key, "use").is_some_and(|u| u != "signing") {
            continue;
        }
        for info in children_of(&doc, key, DSIG, "KeyInfo") {
            for data in children_of(&doc, info, DSIG, "X509Data") {
                for cert in children_of(&doc, data, DSIG, "X509Certificate") {
                    let b64: String = doc.text_content_deep(cert).split_whitespace().collect();
                    let der = STANDARD
                        .decode(b64)
                        .map_err(|_| "a certificate in the provider's metadata is not Base64".to_owned())?;
                    bergshamra::keys::loader::load_x509_cert_der(&der)
                        .map_err(|_| "a certificate in the provider's metadata cannot be read".to_owned())?;
                    certificates.push(der);
                }
            }
        }
    }
    if certificates.is_empty() {
        return Err("the provider's metadata gives no signing certificate".to_owned());
    }
    let service = |local: &str| {
        children_of(&doc, descriptor, METADATA, local)
            .into_iter()
            .find(|s| doc.get_attribute(*s, "Binding") == Some(REDIRECT))
            .and_then(|s| doc.get_attribute(s, "Location"))
            .map(str::to_owned)
    };
    let sign_in = service("SingleSignOnService")
        .ok_or("the provider's metadata gives no SingleSignOnService for the HTTP-Redirect binding")?;
    checked(&sign_in, "SingleSignOnService")?;
    let sign_out = service("SingleLogoutService").filter(|s| checked(s, "SingleLogoutService").is_ok());
    Ok(Idp {
        entity_id,
        certificates,
        sign_in,
        sign_out,
        wants_signed_requests: doc.get_attribute(descriptor, "WantAuthnRequestsSigned") == Some("true"),
    })
}

/// A request's id: `_` and 40 hex digits (an XML name, as SAML asks).
fn request_id() -> Result<String, String> {
    let mut bytes = [0u8; 20];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes)
        .map_err(|_| "the system gave no random bytes".to_owned())?;
    Ok(format!(
        "_{}",
        bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()
    ))
}

fn instant() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

impl Saml {
    /// The settings of a `saml` provider `id`.
    pub(crate) fn read(value: &Value, id: &str, base: &Base) -> Result<Self, String> {
        let raw: Raw = typed(value)?;
        let ca = raw
            .ca_file
            .as_deref()
            .map(|f| text_file(f, "ca_file"))
            .transpose()?;
        let wanted = raw
            .idp_entity_id
            .as_deref()
            .map(str::trim)
            .filter(|e| !e.is_empty());
        let source = match (&raw.idp_metadata_file, &raw.idp_metadata_url) {
            (Some(file), None) => {
                Source::Read(read_metadata(&text_file(file, "idp_metadata_file")?, wanted)?)
            }
            (None, Some(url)) => {
                checked(url, "idp_metadata_url")?;
                Source::Address {
                    url: url.trim().to_owned(),
                    idp_entity: wanted.map(str::to_owned),
                    kept: Mutex::new(None),
                }
            }
            _ => {
                return Err(
                    "one of idp_metadata_file and idp_metadata_url: the provider's metadata".to_owned(),
                );
            }
        };
        let key = match &raw.key_file {
            Some(file) => {
                let pem = secret_file(file, "key_file")?;
                let der = PrivateKeyDer::from_pem_slice(pem.reveal().as_bytes())
                    .map_err(|_| format!("key_file {file}: not a PEM private key"))?;
                let pair = match &der {
                    PrivateKeyDer::Pkcs8(k) => RsaKeyPair::from_pkcs8(k.secret_pkcs8_der()),
                    PrivateKeyDer::Pkcs1(k) => RsaKeyPair::from_der(k.secret_pkcs1_der()),
                    _ => return Err(format!("key_file {file}: an RSA key (PKCS#8 or PKCS#1)")),
                }
                .map_err(|_| format!("key_file {file}: an RSA key of 2048 bits or more"))?;
                Some(pair)
            }
            None => None,
        };
        let certificate = match &raw.certificate_file {
            Some(file) => {
                let pem = text_file(file, "certificate_file")?;
                let cert = CertificateDer::from_pem_slice(pem.as_bytes())
                    .map_err(|_| format!("certificate_file {file}: not a PEM certificate"))?;
                Some(STANDARD.encode(cert.as_ref()))
            }
            None => None,
        };
        if certificate.is_some() != key.is_some() {
            return Err(
                "key_file and certificate_file go together: the studio's key, and its certificate".to_owned(),
            );
        }
        if let Source::Read(idp) = &source
            && idp.wants_signed_requests
            && key.is_none()
        {
            return Err("the provider wants signed requests: give key_file and certificate_file".to_owned());
        }
        let entity_id = raw
            .entity_id
            .map(|e| e.trim().to_owned())
            .filter(|e| !e.is_empty())
            .unwrap_or_else(|| base.at(&format!("/sso/{id}/metadata")));
        let attribute = |a: Option<String>| a.map(|a| a.trim().to_lowercase()).filter(|a| !a.is_empty());
        Ok(Self {
            source,
            entity_id,
            acs: base.at(&format!("/sso/{id}/acs")),
            signed_out: base.at(&format!("/sso/{id}/signed-out")),
            key,
            certificate,
            email_attribute: attribute(raw.email_attribute),
            name_attribute: attribute(raw.name_attribute),
            groups_attribute: attribute(raw.groups_attribute),
            idp_initiated: raw.idp_initiated,
            web: Web::new(ca.as_deref())?,
        })
    }

    /// What the provider's metadata says: as read, or read again from its address after a day.
    pub(crate) async fn idp(&self) -> Result<Idp, String> {
        match &self.source {
            Source::Read(idp) => Ok(idp.clone()),
            Source::Address {
                url,
                idp_entity,
                kept,
            } => {
                if let Ok(kept) = kept.lock()
                    && let Some((idp, at)) = &*kept
                    && crate::model::now() < at.saturating_add(KEPT)
                {
                    return Ok(idp.clone());
                }
                let xml = self.web.text(url).await?;
                let idp = read_metadata(&xml, idp_entity.as_deref())?;
                if idp.wants_signed_requests && self.key.is_none() {
                    return Err(
                        "the provider wants signed requests: give key_file and certificate_file".to_owned(),
                    );
                }
                if let Ok(mut kept) = kept.lock() {
                    *kept = Some((idp.clone(), crate::model::now()));
                }
                Ok(idp)
            }
        }
    }

    /// `xml` sent to `to` with the HTTP-Redirect binding: deflated, and signed when the studio has a key.
    fn redirect(&self, to: &str, xml: &str) -> Result<String, String> {
        let mut deflater = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        deflater
            .write_all(xml.as_bytes())
            .map_err(|_| "cannot pack the request".to_owned())?;
        let packed = deflater
            .finish()
            .map_err(|_| "cannot pack the request".to_owned())?;
        let enc = |s: &str| url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>();
        let mut query = format!("SAMLRequest={}", enc(&STANDARD.encode(packed)));
        if let Some(key) = &self.key {
            query.push_str(&format!("&SigAlg={}", enc(RSA_SHA256)));
            let mut signature = vec![0u8; key.public().modulus_len()];
            key.sign(
                &ring::signature::RSA_PKCS1_SHA256,
                &ring::rand::SystemRandom::new(),
                query.as_bytes(),
                &mut signature,
            )
            .map_err(|_| "cannot sign the request".to_owned())?;
            query.push_str(&format!("&Signature={}", enc(&STANDARD.encode(signature))));
        }
        let joiner = if to.contains('?') { '&' } else { '?' };
        Ok(format!("{to}{joiner}{query}"))
    }

    /// Where a person signing in is sent, and the id of the request the browser keeps.
    pub(crate) async fn start(&self) -> Result<(String, String), String> {
        let idp = self.idp().await?;
        let id = request_id()?;
        let xml = format!(
            r#"<samlp:AuthnRequest xmlns:samlp="{protocol}" xmlns:saml="{assertion}" ID="{id}" Version="2.0" IssueInstant="{now}" Destination="{to}" AssertionConsumerServiceURL="{acs}" ProtocolBinding="{POST}"><saml:Issuer>{sp}</saml:Issuer><samlp:NameIDPolicy AllowCreate="true"/></samlp:AuthnRequest>"#,
            protocol = response::PROTOCOL,
            assertion = ASSERTION,
            now = instant(),
            to = escape(&idp.sign_in),
            acs = escape(&self.acs),
            sp = escape(&self.entity_id),
        );
        Ok((self.redirect(&idp.sign_in, &xml)?, id))
    }

    /// The studio's metadata, for the provider.
    pub(crate) fn metadata(&self) -> String {
        let key = self.certificate.as_ref().map_or_else(String::new, |cert| {
            format!(
                r#"<md:KeyDescriptor use="signing"><ds:KeyInfo xmlns:ds="{DSIG}"><ds:X509Data><ds:X509Certificate>{cert}</ds:X509Certificate></ds:X509Data></ds:KeyInfo></md:KeyDescriptor>"#
            )
        });
        let sign_out = if self.key.is_some() {
            format!(
                r#"<md:SingleLogoutService Binding="{REDIRECT}" Location="{}"/>"#,
                escape(&self.signed_out)
            )
        } else {
            String::new()
        };
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<md:EntityDescriptor xmlns:md="{METADATA}" entityID="{entity}"><md:SPSSODescriptor AuthnRequestsSigned="{signed}" WantAssertionsSigned="true" protocolSupportEnumeration="{protocol}">{key}{sign_out}<md:AssertionConsumerService Binding="{POST}" Location="{acs}" index="0" isDefault="true"/></md:SPSSODescriptor></md:EntityDescriptor>
"#,
            entity = escape(&self.entity_id),
            signed = self.key.is_some(),
            protocol = response::PROTOCOL,
            acs = escape(&self.acs),
        )
    }

    /// Where a person signed in through this provider is sent to sign out there too: a signed `LogoutRequest`, when
    /// the provider has an address for it and the studio a key.
    pub(crate) async fn sign_out(&self, name_id: &str, session: Option<&str>) -> Option<String> {
        self.key.as_ref()?;
        let idp = self.idp().await.ok()?;
        let to = idp.sign_out?;
        let session = session.map_or_else(String::new, |s| {
            format!("<samlp:SessionIndex>{}</samlp:SessionIndex>", escape(s))
        });
        let xml = format!(
            r#"<samlp:LogoutRequest xmlns:samlp="{protocol}" xmlns:saml="{assertion}" ID="{id}" Version="2.0" IssueInstant="{now}" Destination="{dest}"><saml:Issuer>{sp}</saml:Issuer><saml:NameID>{name}</saml:NameID>{session}</samlp:LogoutRequest>"#,
            protocol = response::PROTOCOL,
            assertion = ASSERTION,
            id = request_id().ok()?,
            now = instant(),
            dest = escape(&to),
            sp = escape(&self.entity_id),
            name = escape(name_id),
        );
        self.redirect(&to, &xml).ok()
    }

    /// Who an assertion says the person is.
    pub(crate) fn identity(&self, asserted: &Asserted) -> Identity {
        let values = |wanted: Option<&String>, defaults: &[&str]| -> Vec<String> {
            let names: Vec<String> = match wanted {
                Some(w) => vec![w.clone()],
                None => defaults.iter().map(|d| (*d).to_owned()).collect(),
            };
            for name in names {
                let found: Vec<String> = asserted
                    .attributes
                    .iter()
                    .filter(|(n, f, _)| {
                        n.to_lowercase() == name || f.as_ref().is_some_and(|f| f.to_lowercase() == name)
                    })
                    .flat_map(|(_, _, v)| v.iter().cloned())
                    .filter(|v| !v.trim().is_empty())
                    .collect();
                if !found.is_empty() {
                    return found;
                }
            }
            Vec::new()
        };
        let email_format = asserted.name_id_format.as_deref() == Some(EMAIL_FORMAT);
        let email = match (&self.email_attribute, email_format) {
            (None, true) => Some(asserted.name_id.clone()),
            (wanted, _) => values(wanted.as_ref(), EMAILS).into_iter().next(),
        }
        .unwrap_or_default()
        .trim()
        .to_lowercase();
        let name = values(self.name_attribute.as_ref(), NAMES)
            .into_iter()
            .next()
            .unwrap_or_default();
        let mut groups: Vec<String> = values(self.groups_attribute.as_ref(), GROUPS)
            .iter()
            .map(|g| g.trim().trim_start_matches('/').to_lowercase())
            .collect();
        groups.truncate(5_000);
        // A transient NameID changes at every sign-in: the person is their address instead.
        let subject = if asserted.name_id_format.as_deref() == Some(TRANSIENT) {
            format!("email:{email}")
        } else {
            asserted.name_id.clone()
        };
        Identity {
            subject,
            email,
            // The organisation's own identity provider: its addresses are its own.
            email_trusted: true,
            name: name.trim().to_owned(),
            groups: Groups::Known(groups),
            name_id: Some(asserted.name_id.clone()),
            session: asserted.session.clone(),
        }
    }
}

#[cfg(test)]
#[path = "saml_tests.rs"]
mod tests;
