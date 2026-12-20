// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An LDAP stand-in, with BER of its own (not the client's): StartTLS, a simple bind checked against one service
//! account (or a person's own `userPassword`), and a directory in memory searched (equality, presence, substrings, and/or/not; base, one level and
//! subtree; a size limit), added to, changed and deleted from. Requests before StartTLS are refused when it is told
//! to want TLS, as a directory that requires it does. What a real directory does is its own.

use std::sync::{Arc, Mutex};

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpListener;

pub const BIND_DN: &str = "cn=openduct,ou=services,dc=example,dc=com";
pub const PASSWORD: &str = "made-up-directory-secret";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub dn: String,
    pub attrs: Vec<(String, Vec<String>)>,
}

impl Entry {
    pub fn new(dn: &str, attrs: &[(&str, &[&str])]) -> Self {
        Self {
            dn: dn.to_owned(),
            attrs: attrs
                .iter()
                .map(|(n, vs)| ((*n).to_owned(), vs.iter().map(|v| (*v).to_owned()).collect()))
                .collect(),
        }
    }

    pub fn get(&self, name: &str) -> Vec<String> {
        self.attrs
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    }
}

#[derive(Debug, Default)]
pub struct Directory {
    pub entries: Vec<Entry>,
    /// What was asked, in order: `bind <dn>`, `starttls`, `search <base>`, `add <dn>`, ...
    pub log: Vec<String>,
}

// BER, as small as the stand-in needs.
#[derive(Debug, Clone)]
enum B {
    P(u8, Vec<u8>),
    C(u8, Vec<B>),
}

impl B {
    fn tag(&self) -> u8 {
        match self {
            B::P(t, _) | B::C(t, _) => *t,
        }
    }
    fn kids(&self) -> &[B] {
        match self {
            B::C(_, k) => k,
            B::P(..) => &[],
        }
    }
    fn raw(&self) -> &[u8] {
        match self {
            B::P(_, b) => b,
            B::C(..) => &[],
        }
    }
    fn s(&self) -> String {
        String::from_utf8_lossy(self.raw()).into_owned()
    }
    fn int(&self) -> i64 {
        let b = self.raw();
        let mut n: i64 = if b.first().is_some_and(|f| f & 0x80 != 0) {
            -1
        } else {
            0
        };
        for x in b {
            n = (n << 8) | i64::from(*x);
        }
        n
    }
    fn bytes(&self) -> Vec<u8> {
        let (tag, body) = match self {
            B::P(t, b) => (*t, b.clone()),
            B::C(t, k) => (*t, k.iter().flat_map(B::bytes).collect()),
        };
        let mut out = vec![tag];
        let n = body.len();
        if n < 128 {
            out.push(n as u8);
        } else {
            let l = (n as u32).to_be_bytes();
            let skip = l.iter().take_while(|b| **b == 0).count();
            out.push(0x80 | (4 - skip) as u8);
            out.extend_from_slice(&l[skip..]);
        }
        out.extend(body);
        out
    }
}

fn parse(b: &[u8]) -> (B, usize) {
    let tag = b[0];
    let (len, start) = if b[1] < 128 {
        (usize::from(b[1]), 2)
    } else {
        let k = usize::from(b[1] & 0x7f);
        (
            b[2..2 + k].iter().fold(0usize, |n, d| (n << 8) | usize::from(*d)),
            2 + k,
        )
    };
    let body = &b[start..start + len];
    let node = if tag & 0x20 != 0 {
        let mut kids = Vec::new();
        let mut at = 0;
        while at < body.len() {
            let (k, used) = parse(&body[at..]);
            kids.push(k);
            at += used;
        }
        B::C(tag, kids)
    } else {
        B::P(tag, body.to_vec())
    };
    (node, start + len)
}

fn int(tag: u8, n: i64) -> B {
    let mut b = n.to_be_bytes().to_vec();
    while b.len() > 1 && ((b[0] == 0 && b[1] & 0x80 == 0) || (b[0] == 0xff && b[1] & 0x80 != 0)) {
        b.remove(0);
    }
    B::P(tag, b)
}

fn octets(s: &str) -> B {
    B::P(0x04, s.as_bytes().to_vec())
}

fn result(tag: u8, code: i64, message: &str) -> B {
    B::C(tag, vec![int(0x0a, code), octets(""), octets(message)])
}

fn under(dn: &str, base: &str, scope: i64) -> bool {
    let (dn, base) = (dn.to_ascii_lowercase(), base.to_ascii_lowercase());
    match scope {
        0 => dn == base,
        1 => dn.split_once(',').is_some_and(|(_, parent)| parent == base),
        _ => dn == base || dn.ends_with(&format!(",{base}")),
    }
}

fn matches(e: &Entry, f: &B) -> bool {
    let eq = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    match f.tag() {
        0xa0 => f.kids().iter().all(|k| matches(e, k)),
        0xa1 => f.kids().iter().any(|k| matches(e, k)),
        0xa2 => !matches(e, &f.kids()[0]),
        0xa3 => {
            let want = f.kids()[1].s();
            e.get(&f.kids()[0].s()).iter().any(|v| eq(v, &want))
        }
        0x87 => !e.get(&f.s()).is_empty(),
        0xa4 => {
            let values = e.get(&f.kids()[0].s());
            values.iter().any(|v| {
                let v = v.to_ascii_lowercase();
                let mut at = 0;
                f.kids()[1].kids().iter().all(|part| {
                    let p = part.s().to_ascii_lowercase();
                    match part.tag() {
                        0x80 => {
                            v.starts_with(&p) && {
                                at = p.len();
                                true
                            }
                        }
                        0x82 => v[at..].ends_with(&p),
                        _ => v[at..].find(&p).is_some_and(|i| {
                            at += i + p.len();
                            true
                        }),
                    }
                })
            })
        }
        _ => false,
    }
}

fn entry_ber(e: &Entry, wanted: &[String]) -> B {
    let all = wanted.is_empty() || wanted.iter().any(|w| w == "*");
    let attrs = e
        .attrs
        .iter()
        .filter(|(n, _)| all || wanted.iter().any(|w| w.eq_ignore_ascii_case(n)))
        .map(|(n, vs)| {
            B::C(
                0x30,
                vec![octets(n), B::C(0x31, vs.iter().map(|v| octets(v)).collect())],
            )
        })
        .collect();
    B::C(0x64, vec![octets(&e.dn), B::C(0x30, attrs)])
}

fn values(set: &B) -> Vec<String> {
    set.kids().iter().map(B::s).collect()
}

/// The tag of the answer to a request of tag `t`.
fn done(t: u8) -> u8 {
    match t {
        0x63 => 0x65,
        0x4a => 0x6b,
        t => t + 1,
    }
}

/// The answers to one request: each an operation, sent under the request's id.
fn answer(dir: &mut Directory, op: &B, bound: bool) -> Vec<B> {
    if !bound {
        return vec![result(done(op.tag()), 50, "sign in first")];
    }
    match op.tag() {
        0x63 => {
            let k = op.kids();
            let (base, scope, limit, filter) = (k[0].s(), k[1].int(), k[3].int(), &k[6]);
            let wanted: Vec<String> = k[7].kids().iter().map(B::s).collect();
            dir.log.push(format!("search {base}"));
            let found: Vec<&Entry> = dir
                .entries
                .iter()
                .filter(|e| under(&e.dn, &base, scope) && matches(e, filter))
                .collect();
            let limit = if limit == 0 { usize::MAX } else { limit as usize };
            let mut out: Vec<B> = found.iter().take(limit).map(|e| entry_ber(e, &wanted)).collect();
            out.push(result(0x65, if found.len() > limit { 4 } else { 0 }, ""));
            out
        }
        0x68 => {
            let k = op.kids();
            let dn = k[0].s();
            dir.log.push(format!("add {dn}"));
            if dir.entries.iter().any(|e| e.dn.eq_ignore_ascii_case(&dn)) {
                return vec![result(0x69, 68, "Entry Already Exists")];
            }
            let attrs = k[1]
                .kids()
                .iter()
                .map(|a| (a.kids()[0].s(), values(&a.kids()[1])))
                .collect();
            dir.entries.push(Entry { dn, attrs });
            vec![result(0x69, 0, "")]
        }
        0x66 => {
            let k = op.kids();
            let dn = k[0].s();
            dir.log.push(format!("change {dn}"));
            let Some(e) = dir.entries.iter_mut().find(|e| e.dn.eq_ignore_ascii_case(&dn)) else {
                return vec![result(0x67, 32, "No Such Object")];
            };
            for c in k[1].kids() {
                let (how, attr) = (c.kids()[0].int(), &c.kids()[1]);
                let (name, vals) = (attr.kids()[0].s(), values(&attr.kids()[1]));
                let at = e.attrs.iter().position(|(n, _)| n.eq_ignore_ascii_case(&name));
                match (how, at) {
                    (0, Some(i)) => e.attrs[i].1.extend(vals),
                    (0, None) | (2, None) => e.attrs.push((name, vals)),
                    (1, Some(i)) if vals.is_empty() => {
                        e.attrs.remove(i);
                    }
                    (1, Some(i)) => e.attrs[i].1.retain(|v| !vals.contains(v)),
                    (1, None) => return vec![result(0x67, 16, "No Such Attribute")],
                    (_, Some(i)) => e.attrs[i].1 = vals,
                    _ => {}
                }
            }
            e.attrs.retain(|(_, v)| !v.is_empty());
            vec![result(0x67, 0, "")]
        }
        0x4a => {
            let dn = op.s();
            dir.log.push(format!("delete {dn}"));
            let before = dir.entries.len();
            dir.entries.retain(|e| !e.dn.eq_ignore_ascii_case(&dn));
            vec![result(0x6b, if dir.entries.len() < before { 0 } else { 32 }, "")]
        }
        t => vec![result(done(t), 53, "not here")],
    }
}

async fn message(s: &mut (impl AsyncRead + Unpin)) -> Option<B> {
    let mut head = [0u8; 2];
    s.read_exact(&mut head).await.ok()?;
    let mut all = head.to_vec();
    if head[1] & 0x80 != 0 {
        let mut more = vec![0u8; usize::from(head[1] & 0x7f)];
        s.read_exact(&mut more).await.ok()?;
        all.extend(more);
    }
    let len = if head[1] < 128 {
        usize::from(head[1])
    } else {
        all[2..].iter().fold(0usize, |n, d| (n << 8) | usize::from(*d))
    };
    let mut body = vec![0u8; len];
    s.read_exact(&mut body).await.ok()?;
    all.extend(body);
    Some(parse(&all).0)
}

async fn reply(s: &mut (impl AsyncWrite + Unpin), id: i64, op: B) -> bool {
    s.write_all(&B::C(0x30, vec![int(0x02, id), op]).bytes())
        .await
        .is_ok()
}

/// What one connection does until it is closed; `Some` when StartTLS asked for the connection to be upgraded.
async fn serve(
    s: &mut (impl AsyncRead + AsyncWrite + Unpin),
    dir: &Arc<Mutex<Directory>>,
    tls: bool,
    want_tls: bool,
    bound: &mut bool,
) -> Option<i64> {
    loop {
        let m = message(s).await?;
        let (id, op) = (m.kids()[0].int(), m.kids()[1].clone());
        match op.tag() {
            0x42 => return None,
            0x77 => {
                dir.lock().unwrap().log.push("starttls".to_owned());
                return Some(id);
            }
            0x60 => {
                let (dn, password) = (op.kids()[1].s(), op.kids()[2].s());
                dir.lock().unwrap().log.push(format!("bind {dn}"));
                // The service account, or a person whose entry holds the password (as userPassword).
                let ok = (dn == BIND_DN && password == PASSWORD)
                    || (!password.is_empty()
                        && dir.lock().unwrap().entries.iter().any(|e| {
                            e.dn.eq_ignore_ascii_case(&dn) && e.get("userPassword").contains(&password)
                        }));
                let code = if want_tls && !tls {
                    13
                } else if ok {
                    0
                } else {
                    49
                };
                *bound = code == 0;
                if !reply(
                    s,
                    id,
                    result(0x61, code, if ok { "" } else { "invalid credentials" }),
                )
                .await
                {
                    return None;
                }
            }
            _ => {
                let answers = if want_tls && !tls {
                    vec![result(done(op.tag()), 13, "TLS required")]
                } else {
                    answer(&mut dir.lock().unwrap(), &op, *bound)
                };
                for a in answers {
                    if !reply(s, id, a).await {
                        return None;
                    }
                }
            }
        }
    }
}

/// A directory on this machine holding `entries`, its certificate and key (DER) for StartTLS and `ldaps`, and
/// whether it refuses everything before TLS: its port and what it holds.
pub async fn start(
    entries: Vec<Entry>,
    tls: (Vec<u8>, Vec<u8>),
    want_tls: bool,
    ldaps: bool,
) -> (u16, Arc<Mutex<Directory>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = Arc::new(Mutex::new(Directory {
        entries,
        log: Vec::new(),
    }));
    let _ = rustls::crypto::ring::default_provider().install_default();
    let config = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(
            vec![rustls::pki_types::CertificateDer::from(tls.0)],
            rustls::pki_types::PrivateKeyDer::Pkcs8(tls.1.into()),
        )
        .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let kept = Arc::clone(&dir);
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let (dir, acceptor) = (Arc::clone(&kept), acceptor.clone());
            tokio::spawn(async move {
                let mut bound = false;
                if ldaps {
                    let Ok(mut s) = acceptor.accept(stream).await else {
                        return;
                    };
                    serve(&mut s, &dir, true, want_tls, &mut bound).await;
                    return;
                }
                if let Some(id) = serve(&mut stream, &dir, false, want_tls, &mut bound).await {
                    let started = B::C(0x78, vec![int(0x0a, 0), octets(""), octets("")]);
                    if !reply(&mut stream, id, started).await {
                        return;
                    }
                    let Ok(mut s) = acceptor.accept(stream).await else {
                        return;
                    };
                    serve(&mut s, &dir, true, want_tls, &mut bound).await;
                }
            });
        }
    });
    (port, dir)
}

/// A CA's certificate (PEM) and a certificate it signed for `localhost` (DER) with its key (PKCS#8 DER).
pub fn certificates() -> (String, (Vec<u8>, Vec<u8>)) {
    use rcgen::{
        BasicConstraints, CertificateParams, CertifiedIssuer, ExtendedKeyUsagePurpose, IsCa, KeyPair,
    };
    let mut ca = CertificateParams::new(Vec::<String>::new()).unwrap();
    ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let ca = CertifiedIssuer::self_signed(ca, KeyPair::generate().unwrap()).unwrap();
    let key = KeyPair::generate().unwrap();
    let mut server = CertificateParams::new(vec!["localhost".to_owned()]).unwrap();
    server.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let server = server.signed_by(&key, &*ca).unwrap();
    (ca.pem(), (server.der().to_vec(), key.serialize_der()))
}
