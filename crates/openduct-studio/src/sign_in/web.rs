// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What the studio asks an identity provider over the web: its settings, its keys, tokens for a code, who a person
//! is. Over HTTPS - or plain HTTP to this machine's own address alone (a provider beside the studio, as in a test) -
//! trusting what the operating system trusts, or only the CA the sign-in file gives. No redirect is followed, every
//! answer is bounded in size and time, and the provider may be on the installation's own network: its admin named it.

use std::sync::Arc;
use std::time::Duration;

use reqwest::Url;
use rustls::pki_types::CertificateDer;
use rustls::pki_types::pem::PemObject;
use rustls_platform_verifier::BuilderVerifierExt;
use serde_json::Value;

/// The largest answer read.
const MAX_ANSWER: usize = 1024 * 1024;
/// How long one request may take.
const TIME: Duration = Duration::from_secs(15);

/// A client for one provider.
#[derive(Debug, Clone)]
pub(crate) struct Web {
    client: reqwest::Client,
}

/// Whether `url` is an address a provider may be asked at: HTTPS, or HTTP to this machine's own address.
pub(crate) fn checked(url: &str, what: &str) -> Result<Url, String> {
    let parsed = Url::parse(url.trim()).map_err(|_| format!("{what}: {url:?} is not an address"))?;
    let local = matches!(parsed.host(), Some(url::Host::Domain("localhost")))
        || matches!(parsed.host(), Some(url::Host::Ipv4(ip)) if ip.is_loopback())
        || matches!(parsed.host(), Some(url::Host::Ipv6(ip)) if ip.is_loopback());
    let fine = match parsed.scheme() {
        "https" => true,
        "http" => local,
        _ => false,
    };
    if !fine {
        return Err(format!(
            "{what}: {url:?} - an https:// address (plain http:// only to this machine's own address)"
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() || parsed.fragment().is_some() {
        return Err(format!("{what}: {url:?} - an address without a user name or a #"));
    }
    Ok(parsed)
}

impl Web {
    /// A client that trusts `ca` (PEM) alone, or what the operating system trusts.
    pub(crate) fn new(ca: Option<&str>) -> Result<Self, String> {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let builder =
            rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .map_err(|e| format!("cannot set up TLS: {e}"))?;
        let builder = match ca.map(str::trim).filter(|c| !c.is_empty()) {
            Some(pem) => {
                let mut roots = rustls::RootCertStore::empty();
                for cert in CertificateDer::pem_slice_iter(pem.as_bytes()) {
                    let cert = cert.map_err(|_| "ca_file: not PEM certificates".to_owned())?;
                    roots
                        .add(cert)
                        .map_err(|e| format!("ca_file: a certificate was not accepted: {e}"))?;
                }
                if roots.is_empty() {
                    return Err("ca_file: holds no certificate".to_owned());
                }
                builder.with_root_certificates(roots)
            }
            None => builder
                .with_platform_verifier()
                .map_err(|e| format!("cannot set up TLS: {e}"))?,
        };
        let tls = builder.with_no_client_auth();
        let client = reqwest::Client::builder()
            .use_preconfigured_tls(tls)
            .connect_timeout(Duration::from_secs(10))
            .timeout(TIME)
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("openduct/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| format!("cannot set up HTTPS: {e}"))?;
        Ok(Self { client })
    }

    /// The JSON at `url`.
    pub(crate) async fn json(&self, url: &str, bearer: Option<&str>) -> Result<Value, String> {
        let mut request = self.client.get(url).header("accept", "application/json");
        if let Some(token) = bearer {
            request = request.bearer_auth(token);
        }
        let (status, body) = read(request.send().await, url).await?;
        if !(200..300).contains(&status) {
            return Err(format!("{} answered {status}", host_of(url)));
        }
        serde_json::from_slice(&body).map_err(|_| format!("{} did not answer with JSON", host_of(url)))
    }

    /// The text at `url` (a provider's SAML metadata).
    pub(crate) async fn text(&self, url: &str) -> Result<String, String> {
        let (status, body) = read(self.client.get(url).send().await, url).await?;
        if !(200..300).contains(&status) {
            return Err(format!("{} answered {status}", host_of(url)));
        }
        String::from_utf8(body).map_err(|_| format!("{} did not answer with text", host_of(url)))
    }

    /// A form sent to `url`, with HTTP basic sign-in when `basic` is given: the status, and the answer as JSON.
    pub(crate) async fn form(
        &self,
        url: &str,
        form: &[(&str, &str)],
        basic: Option<(&str, &str)>,
    ) -> Result<(u16, Value), String> {
        let body: String = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(form.iter().copied())
            .finish();
        let mut request = self
            .client
            .post(url)
            .header("content-type", "application/x-www-form-urlencoded")
            .header("accept", "application/json")
            .body(body);
        if let Some((id, secret)) = basic {
            // RFC 6749, 2.3.1: each part form-encoded before it is joined.
            let enc = |s: &str| url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>();
            request = request.basic_auth(enc(id), Some(enc(secret)));
        }
        let (status, body) = read(request.send().await, url).await?;
        let json = serde_json::from_slice(&body).unwrap_or(Value::Null);
        Ok((status, json))
    }
}

/// The host of `url`, for a message.
pub(crate) fn host_of(url: &str) -> String {
    Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_else(|| "the provider".to_owned())
}

async fn read(sent: Result<reqwest::Response, reqwest::Error>, url: &str) -> Result<(u16, Vec<u8>), String> {
    let mut response = sent.map_err(|e| {
        let why = if e.is_timeout() {
            "did not answer in time".to_owned()
        } else if e.is_connect() {
            "cannot be reached".to_owned()
        } else {
            "could not be asked".to_owned()
        };
        format!("{} {why}", host_of(url))
    })?;
    let status = response.status().as_u16();
    if response.content_length().is_some_and(|n| n > MAX_ANSWER as u64) {
        return Err(format!("{} answered with too much", host_of(url)));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| format!("{} stopped answering", host_of(url)))?
    {
        if body.len() + chunk.len() > MAX_ANSWER {
            return Err(format!("{} answered with too much", host_of(url)));
        }
        body.extend_from_slice(&chunk);
    }
    Ok((status, body))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn a_provider_is_asked_over_https_or_on_this_machine() {
        for fine in [
            "https://login.example.com/realms/x",
            "http://localhost:8080/realms/x",
            "http://127.0.0.1:9000",
            "http://[::1]:9000/x",
        ] {
            assert!(checked(fine, "issuer").is_ok(), "{fine}");
        }
        for (wrong, says) in [
            ("http://login.example.com", "https://"),
            ("ftp://login.example.com", "https://"),
            ("https://user:pw@login.example.com", "without a user name"),
            ("https://login.example.com/#x", "without a user name or a #"),
            ("login.example.com", "not an address"),
        ] {
            let why = checked(wrong, "issuer").unwrap_err();
            assert!(why.contains(says), "{wrong}: {why}");
        }
    }
}
