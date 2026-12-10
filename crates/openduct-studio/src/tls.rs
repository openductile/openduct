// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The studio over HTTPS (`--studio-tls-cert`, `--studio-tls-key`): TLS 1.3 only, HTTP/1.1 inside it, the
//! certificate and key read once when the studio starts (a new pair is taken by a restart). With them, the studio
//! speaks HTTPS and nothing else: a plain HTTP request is answered with a refusal that says so, and never served.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use rustls::ServerConfig;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::server::TlsStream;

/// The first byte of every TLS connection: a handshake record.
const HANDSHAKE: u8 = 0x16;
/// What a plain HTTP request to the studio's HTTPS address is answered with.
const HTTPS_ONLY: &str = r#"{"error":"this studio speaks HTTPS only: open it with https://"}"#;

/// The studio's certificate and key, ready to accept connections.
#[derive(Clone)]
pub struct Tls {
    acceptor: TlsAcceptor,
}

impl std::fmt::Debug for Tls {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Tls(TLS 1.3)")
    }
}

impl Tls {
    /// From PEM files: the certificate (its chain, the studio's own first) and its private key.
    pub fn from_pem_files(cert: &Path, key: &Path) -> Result<Self, String> {
        let read = |what: &str, p: &Path| {
            std::fs::read(p).map_err(|e| format!("cannot read the studio's {what} {}: {e}", p.display()))
        };
        Self::from_pem(&read("certificate", cert)?, &read("private key", key)?)
    }

    pub fn from_pem(cert: &[u8], key: &[u8]) -> Result<Self, String> {
        let chain = CertificateDer::pem_slice_iter(cert)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("the studio's certificate: {e}"))?;
        if chain.is_empty() {
            return Err("the studio's certificate file holds no certificate".to_owned());
        }
        let key = PrivateKeyDer::from_pem_slice(key).map_err(|e| format!("the studio's private key: {e}"))?;
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let mut config = ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(|e| e.to_string())?
            .with_no_client_auth()
            .with_single_cert(chain, key)
            .map_err(|e| format!("the studio's certificate and key do not go together: {e}"))?;
        // The studio speaks HTTP/1.1.
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(Self {
            acceptor: TlsAcceptor::from(Arc::new(config)),
        })
    }

    /// The connection, once its handshake is done within `within`; `None` for one that is not TLS (answered with a
    /// refusal), whose handshake fails, or that takes too long.
    pub(crate) async fn accept(&self, stream: TcpStream, within: Duration) -> Option<TlsStream<TcpStream>> {
        let mut first = [0u8; 1];
        match tokio::time::timeout(within, stream.peek(&mut first)).await {
            Ok(Ok(1)) => {}
            _ => return None,
        }
        if first[0] != HANDSHAKE {
            refuse_plain(stream).await;
            return None;
        }
        match tokio::time::timeout(within, self.acceptor.accept(stream)).await {
            Ok(Ok(secured)) => Some(secured),
            Ok(Err(e)) => {
                tracing::debug!(error = %e, "a studio connection's TLS handshake failed");
                None
            }
            Err(_) => None,
        }
    }
}

/// A plain HTTP request on the HTTPS address: its head read, a refusal written, the connection closed.
async fn refuse_plain(mut stream: TcpStream) {
    let wait = Duration::from_secs(2);
    let mut head = [0u8; 8192];
    let _ = tokio::time::timeout(wait, stream.read(&mut head)).await;
    let answer = format!(
        "HTTP/1.1 400 Bad Request\r\ncontent-type: application/json\r\ncontent-length: {}\r\ncache-control: \
         no-store\r\nconnection: close\r\n\r\n{HTTPS_ONLY}",
        HTTPS_ONLY.len()
    );
    let _ = tokio::time::timeout(wait, stream.write_all(answer.as_bytes())).await;
    let _ = tokio::time::timeout(wait, stream.shutdown()).await;
    // What else the client sent is read and let go, so closing does not reset the connection before it reads the
    // answer.
    let _ = tokio::time::timeout(wait, async {
        while matches!(stream.read(&mut head).await, Ok(n) if n > 0) {}
    })
    .await;
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

    use super::*;

    fn pair(name: &str) -> (String, String) {
        let key = rcgen::KeyPair::generate().unwrap();
        let cert = rcgen::CertificateParams::new(vec![name.to_owned()])
            .unwrap()
            .self_signed(&key)
            .unwrap();
        (cert.pem(), key.serialize_pem())
    }

    #[test]
    fn a_certificate_and_its_key_are_taken() {
        let (cert, key) = pair("localhost");
        assert!(Tls::from_pem(cert.as_bytes(), key.as_bytes()).is_ok());
    }

    #[test]
    fn what_is_not_a_certificate_and_its_own_key_is_refused_in_plain_words() {
        let (cert, key) = pair("localhost");
        let (_, other_key) = pair("localhost");
        let refused = |c: &str, k: &str| Tls::from_pem(c.as_bytes(), k.as_bytes()).unwrap_err();
        assert!(refused("", &key).contains("holds no certificate"));
        assert!(refused("not a certificate", &key).contains("holds no certificate"));
        assert!(refused(&cert, "").contains("the studio's private key"));
        assert!(refused(&cert, &cert).contains("the studio's private key"));
        assert!(refused(&cert, &other_key).contains("do not go together"));
    }

    #[test]
    fn a_file_that_cannot_be_read_is_named() {
        let dir = tempfile::tempdir().unwrap();
        let (cert, _) = pair("localhost");
        std::fs::write(dir.path().join("cert.pem"), cert).unwrap();
        let missing = dir.path().join("key.pem");
        let e = Tls::from_pem_files(&dir.path().join("cert.pem"), &missing).unwrap_err();
        assert!(e.starts_with("cannot read the studio's private key"), "{e}");
        assert!(e.contains("key.pem"), "{e}");
    }
}
