// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The studio over HTTPS (`--studio-tls-cert`, `--studio-tls-key`): TLS 1.3 answers, TLS 1.2 and plain HTTP are
//! refused, cookies are Secure, a restart takes a renewed certificate, `openduct start` refuses half a pair or a file
//! it cannot read - and without them the studio speaks plain HTTP as it always did.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, ProtocolVersion, SupportedProtocolVersion};
use studio::{JSON, OPENDUCT, OWNER, http, start_with, stop};

/// An authority, and a certificate it signed for `localhost` and 127.0.0.1 with its key, all as PEM.
struct Pair {
    ca: String,
    cert: String,
    key: String,
    der: Vec<u8>,
}

fn pair() -> Pair {
    use rcgen::{
        BasicConstraints, CertificateParams, CertifiedIssuer, ExtendedKeyUsagePurpose, IsCa, KeyPair,
    };
    let mut ca = CertificateParams::new(Vec::<String>::new()).unwrap();
    ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let ca = CertifiedIssuer::self_signed(ca, KeyPair::generate().unwrap()).unwrap();
    let key = KeyPair::generate().unwrap();
    let mut leaf = CertificateParams::new(vec!["localhost".to_owned(), "127.0.0.1".to_owned()]).unwrap();
    leaf.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let leaf = leaf.signed_by(&key, &*ca).unwrap();
    Pair {
        ca: ca.pem(),
        cert: leaf.pem(),
        key: key.serialize_pem(),
        der: leaf.der().to_vec(),
    }
}

/// The pair's certificate and key written as files in `dir`.
fn files(dir: &Path, pair: &Pair) -> (PathBuf, PathBuf) {
    let (cert, key) = (dir.join("studio.pem"), dir.join("studio.key"));
    std::fs::write(&cert, &pair.cert).unwrap();
    std::fs::write(&key, &pair.key).unwrap();
    (cert, key)
}

fn args<'a>(cert: &'a Path, key: &'a Path) -> Vec<&'a str> {
    vec![
        "--listen",
        "127.0.0.1:0",
        "--studio-listen",
        "127.0.0.1:0",
        "--studio-tls-cert",
        cert.to_str().unwrap(),
        "--studio-tls-key",
        key.to_str().unwrap(),
    ]
}

/// A client that trusts `ca` and speaks only `versions`, offering HTTP/2 and HTTP/1.1.
fn client(ca: &str, versions: &[&'static SupportedProtocolVersion]) -> Arc<ClientConfig> {
    let mut roots = rustls::RootCertStore::empty();
    for c in CertificateDer::pem_slice_iter(ca.as_bytes()) {
        roots.add(c.unwrap()).unwrap();
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut config = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(versions)
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    Arc::new(config)
}

/// What came back over HTTPS, and what the handshake agreed.
struct Secured {
    status: u16,
    head: String,
    body: serde_json::Value,
    version: Option<ProtocolVersion>,
    alpn: Option<Vec<u8>>,
    certificate: Vec<u8>,
}

/// One request over TLS; `Err` with the reason when the handshake fails.
fn https(
    addr: &str,
    config: Arc<ClientConfig>,
    method: &str,
    path: &str,
    extra: &[&str],
    body: Option<&str>,
) -> Result<Secured, String> {
    let mut tcp = TcpStream::connect(addr).unwrap();
    tcp.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    let mut tls = rustls::ClientConnection::new(config, ServerName::try_from("localhost").unwrap()).unwrap();
    while tls.is_handshaking() {
        tls.complete_io(&mut tcp).map_err(|e| e.to_string())?;
    }
    let version = tls.protocol_version();
    let alpn = tls.alpn_protocol().map(<[u8]>::to_vec);
    let certificate = tls.peer_certificates().unwrap()[0].to_vec();
    let mut stream = rustls::StreamOwned::new(tls, tcp);
    let body = body.unwrap_or_default();
    let mut request = format!("{method} {path} HTTP/1.1\r\nconnection: close\r\nhost: {addr}\r\n");
    for header in extra {
        request.push_str(header);
        request.push_str("\r\n");
    }
    request.push_str(&format!("content-length: {}\r\n\r\n{body}", body.len()));
    stream.write_all(request.as_bytes()).unwrap();
    let mut raw = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => raw.extend_from_slice(&buf[..n]),
            // A peer that closes without its TLS goodbye, once it has answered.
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(e.to_string()),
        }
    }
    let raw = String::from_utf8_lossy(&raw).into_owned();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap();
    Ok(Secured {
        status: head.split(' ').nth(1).unwrap().parse().unwrap(),
        head: head.to_owned(),
        body: serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
        version,
        alpn,
        certificate,
    })
}

/// Whatever comes back to `bytes` sent in the clear, as text.
fn plain(addr: &str, bytes: &[u8]) -> String {
    let mut tcp = TcpStream::connect(addr).unwrap();
    tcp.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    tcp.write_all(bytes).unwrap();
    let mut raw = Vec::new();
    let _ = tcp.read_to_end(&mut raw);
    String::from_utf8_lossy(&raw).into_owned()
}

#[test]
fn over_https_tls_1_3_answers_and_tls_1_2_and_plain_http_are_refused() {
    let data = tempfile::tempdir().unwrap();
    let keys = tempfile::tempdir().unwrap();
    let pair = pair();
    let (cert, key) = files(keys.path(), &pair);
    let running = start_with(data.path(), &args(&cert, &key), &[]);
    let studio = running.studio.clone();

    // TLS 1.3: the studio answers, over HTTP/1.1 though the client offers HTTP/2 first.
    let tls13 = client(&pair.ca, &[&rustls::version::TLS13]);
    let status = https(&studio, Arc::clone(&tls13), "GET", "/api/status", &[], None).unwrap();
    assert_eq!(status.status, 200, "{}", status.head);
    assert_eq!(status.body["setup"], true);
    assert_eq!(status.version, Some(ProtocolVersion::TLSv1_3));
    assert_eq!(status.alpn.as_deref(), Some(&b"http/1.1"[..]));
    assert_eq!(status.certificate, pair.der, "the certificate given");
    // A client that speaks both is held to TLS 1.3.
    let both = client(&pair.ca, rustls::ALL_VERSIONS);
    let either = https(&studio, both, "GET", "/api/status", &[], None).unwrap();
    assert_eq!(either.version, Some(ProtocolVersion::TLSv1_3));

    // The owner's session cookie goes over HTTPS only: Secure, with no flag saying so.
    let made = https(
        &studio,
        Arc::clone(&tls13),
        "POST",
        "/api/setup",
        &[JSON],
        Some(OWNER),
    )
    .unwrap();
    assert_eq!(made.status, 201, "{}", made.body);
    let set = made
        .head
        .lines()
        .find(|l| l.to_ascii_lowercase().starts_with("set-cookie:"))
        .unwrap();
    assert!(set.to_ascii_lowercase().contains("; secure"), "{set}");
    let cookie = format!(
        "cookie: {}",
        set["set-cookie:".len()..].trim().split(';').next().unwrap()
    );
    let session = https(
        &studio,
        Arc::clone(&tls13),
        "GET",
        "/api/session",
        &[&cookie],
        None,
    )
    .unwrap();
    assert_eq!(session.status, 200, "{}", session.body);
    assert_eq!(session.body["account"]["admin"], true);

    // TLS 1.2 is refused at the handshake.
    let tls12 = client(&pair.ca, &[&rustls::version::TLS12]);
    let refused = https(&studio, tls12, "GET", "/api/status", &[], None)
        .err()
        .unwrap();
    assert!(refused.to_ascii_lowercase().contains("protocol"), "{refused}");

    // Plain HTTP is refused, saying so, and nothing is served.
    let answer = plain(
        &studio,
        format!("GET /api/status HTTP/1.1\r\nhost: {studio}\r\nconnection: close\r\n\r\n").as_bytes(),
    );
    assert!(answer.starts_with("HTTP/1.1 400"), "{answer}");
    assert!(answer.contains("HTTPS only"), "{answer}");
    assert!(!answer.contains("\"setup\""), "{answer}");
    let webhook = plain(
        &studio,
        format!("POST /hooks/anything HTTP/1.1\r\nhost: {studio}\r\ncontent-length: 2\r\n\r\n{{}}")
            .as_bytes(),
    );
    assert!(webhook.starts_with("HTTP/1.1 400"), "{webhook}");
    // Bytes that are neither: closed, unanswered past the refusal.
    let garbage = plain(&studio, b"\x16\x03\x01\x00\x05hello");
    assert!(!garbage.contains("200"), "{garbage}");
    // A connection that says nothing does not hold the studio: it still answers.
    let silent = TcpStream::connect(&studio).unwrap();
    let again = https(&studio, tls13, "GET", "/api/status", &[], None).unwrap();
    assert_eq!(again.status, 200);
    drop(silent);
    stop(running);
}

#[test]
fn a_restart_takes_a_renewed_certificate() {
    let data = tempfile::tempdir().unwrap();
    let keys = tempfile::tempdir().unwrap();
    let first = pair();
    let (cert, key) = files(keys.path(), &first);
    let running = start_with(data.path(), &args(&cert, &key), &[]);
    let served = https(
        &running.studio,
        client(&first.ca, &[&rustls::version::TLS13]),
        "GET",
        "/api/status",
        &[],
        None,
    )
    .unwrap();
    assert_eq!(served.certificate, first.der);
    stop(running);

    // The certificate is renewed in place; the restart reads it.
    let renewed = pair();
    files(keys.path(), &renewed);
    let running = start_with(data.path(), &args(&cert, &key), &[]);
    let served = https(
        &running.studio,
        client(&renewed.ca, &[&rustls::version::TLS13]),
        "GET",
        "/api/status",
        &[],
        None,
    )
    .unwrap();
    assert_eq!(served.certificate, renewed.der, "the renewed certificate");
    assert_ne!(renewed.der, first.der);
    stop(running);
}

/// `openduct start` with `args` and `env`, which must stop at once: what it said on stderr.
fn refused(data: &Path, args: &[&str], env: &[(&str, &str)]) -> String {
    let mut child = Command::new(OPENDUCT)
        .arg("start")
        .args(["--listen", "127.0.0.1:0", "--studio-listen", "127.0.0.1:0"])
        .args(args)
        .arg("--data-dir")
        .arg(data)
        .envs(env.iter().copied())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("openduct start {args:?} did not stop");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let out = child.wait_with_output().unwrap();
    assert!(!out.status.success(), "{args:?} started");
    assert!(
        !String::from_utf8_lossy(&out.stdout).contains("OpenDuct is running"),
        "{args:?}"
    );
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn start_is_refused_without_both_files_or_with_ones_it_cannot_use() {
    let data = tempfile::tempdir().unwrap();
    let keys = tempfile::tempdir().unwrap();
    let pair = pair();
    let (cert, key) = files(keys.path(), &pair);
    let (cert, key) = (cert.to_str().unwrap(), key.to_str().unwrap());

    let said = refused(data.path(), &["--studio-tls-cert", cert], &[]);
    assert!(
        said.contains("--studio-tls-cert needs --studio-tls-key"),
        "{said}"
    );
    let said = refused(data.path(), &["--studio-tls-key", key], &[]);
    assert!(
        said.contains("--studio-tls-key needs --studio-tls-cert"),
        "{said}"
    );
    // The same from the environment.
    let said = refused(data.path(), &[], &[("OPENDUCT_STUDIO_TLS_CERT", cert)]);
    assert!(
        said.contains("--studio-tls-cert needs --studio-tls-key"),
        "{said}"
    );

    let missing = keys.path().join("nowhere.pem");
    let missing = missing.to_str().unwrap();
    let said = refused(
        data.path(),
        &["--studio-tls-cert", missing, "--studio-tls-key", key],
        &[],
    );
    assert!(
        said.contains("cannot read the studio's certificate") && said.contains("nowhere.pem"),
        "{said}"
    );
    let said = refused(
        data.path(),
        &["--studio-tls-cert", cert, "--studio-tls-key", missing],
        &[],
    );
    assert!(said.contains("cannot read the studio's private key"), "{said}");
    // A folder is not a file it can read.
    let said = refused(
        data.path(),
        &[
            "--studio-tls-cert",
            keys.path().to_str().unwrap(),
            "--studio-tls-key",
            key,
        ],
        &[],
    );
    assert!(said.contains("cannot read the studio's certificate"), "{said}");

    // Files it reads, but cannot serve with.
    let said = refused(
        data.path(),
        &["--studio-tls-cert", key, "--studio-tls-key", key],
        &[],
    );
    assert!(said.contains("holds no certificate"), "{said}");
    let said = refused(
        data.path(),
        &["--studio-tls-cert", cert, "--studio-tls-key", cert],
        &[],
    );
    assert!(said.contains("the studio's private key"), "{said}");
    let other = tempfile::tempdir().unwrap();
    let (_, other_key) = files(other.path(), &self::pair());
    let said = refused(
        data.path(),
        &[
            "--studio-tls-cert",
            cert,
            "--studio-tls-key",
            other_key.to_str().unwrap(),
        ],
        &[],
    );
    assert!(said.contains("do not go together"), "{said}");
}

#[test]
fn without_a_certificate_the_studio_speaks_plain_http_as_before() {
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
        data.path(),
        &["--listen", "127.0.0.1:0", "--studio-listen", "127.0.0.1:0"],
        &[],
    );
    let studio = running.studio.clone();
    let status = http(&studio, "GET", "/api/status", &[], None);
    assert_eq!(status.status, 200);
    let made = http(&studio, "POST", "/api/setup", &[JSON], Some(OWNER));
    assert_eq!(made.status, 201, "{}", made.body);
    assert!(
        !made.headers.to_ascii_lowercase().contains("; secure"),
        "{}",
        made.headers
    );
    // A TLS client finds no TLS there.
    let pair = pair();
    let refused = https(
        &studio,
        client(&pair.ca, &[&rustls::version::TLS13]),
        "GET",
        "/api/status",
        &[],
        None,
    );
    assert!(refused.is_err());
    stop(running);
}
