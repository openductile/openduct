// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An OpenID Connect provider for tests, on this machine: discovery, a key set (keys made for the test, rotated on
//! request), an authorization endpoint the test answers for the person, a token endpoint that checks the client's
//! secret, the code, its redirect address and its PKCE verifier, userinfo, and an address for signing out. It can be
//! told to answer wrongly - another audience, an expired token, another nonce, a key it does not list - to show
//! each is refused. What a real provider does is its own.

#![allow(
    dead_code,
    unreachable_pub,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::missing_panics_doc
)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use jsonwebtoken::jwk::Jwk;
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

pub const CLIENT_ID: &str = "openduct-studio";
pub const CLIENT_SECRET: &str = "made-up-client-secret";

/// How the next ID token is wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wrong {
    Nothing,
    Audience,
    Issuer,
    Expired,
    Nonce,
    /// Signed with a key the provider does not list.
    UnlistedKey,
    /// Signed with HMAC and the client's secret.
    Hmac,
    /// The token endpoint refuses the code.
    Refuses,
}

struct Key {
    kid: String,
    encoding: EncodingKey,
    public: Jwk,
}

fn key(kid: &str) -> Key {
    let pair = rcgen::KeyPair::generate().unwrap();
    let encoding = EncodingKey::from_ec_der(&pair.serialize_der());
    let mut public = Jwk::from_encoding_key(&encoding, Algorithm::ES256).unwrap();
    public.common.key_id = Some(kid.to_owned());
    Key {
        kid: kid.to_owned(),
        encoding,
        public,
    }
}

struct Grant {
    claims: Value,
    nonce: String,
    challenge: String,
    redirect: String,
}

struct Inner {
    /// The issuer's path, every address of the provider's under it.
    prefix: String,
    issuer: String,
    keys: Vec<Key>,
    unlisted: Key,
    codes: HashMap<String, Grant>,
    wrong: Wrong,
    /// Claims put in the userinfo only, not in the ID token.
    userinfo_only: Vec<String>,
    /// What was asked: `token`, `jwks`, `userinfo`.
    pub log: Vec<String>,
    next: u64,
}

/// The provider, running.
#[derive(Clone)]
pub struct Provider {
    pub issuer: String,
    inner: Arc<Mutex<Inner>>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

impl Provider {
    pub async fn start() -> Self {
        Self::start_at("/realm").await
    }

    /// A provider whose issuer is `http://127.0.0.1:<port><path>` (Entra ID's: `/<tenant>/v2.0`).
    pub async fn start_at(path: &str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let issuer = format!("http://127.0.0.1:{}{path}", listener.local_addr().unwrap().port());
        let prefix = path.to_owned();
        let inner = Arc::new(Mutex::new(Inner {
            prefix,
            issuer: issuer.clone(),
            keys: vec![key("k1")],
            unlisted: key("k1"),
            codes: HashMap::new(),
            wrong: Wrong::Nothing,
            userinfo_only: Vec::new(),
            log: Vec::new(),
            next: 1,
        }));
        let kept = Arc::clone(&inner);
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let inner = Arc::clone(&kept);
                tokio::spawn(async move {
                    let Some((method, path, headers, body)) = read(&mut stream).await else {
                        return;
                    };
                    let (status, answer) = serve(&inner, &method, &path, &headers, &body);
                    let reply = format!(
                        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: \
                         close\r\n\r\n{answer}",
                        answer.len()
                    );
                    let _ = stream.write_all(reply.as_bytes()).await;
                });
            }
        });
        Self { issuer, inner }
    }

    /// The next token is wrong as `how` says.
    pub fn wrong(&self, how: Wrong) {
        self.inner.lock().unwrap().wrong = how;
    }

    /// A new key signs from now on; the set lists both.
    pub fn rotate(&self, kid: &str) {
        let mut inner = self.inner.lock().unwrap();
        inner.keys.insert(0, key(kid));
    }

    /// `claims` are given by the userinfo alone.
    pub fn userinfo_only(&self, claims: &[&str]) {
        self.inner.lock().unwrap().userinfo_only = claims.iter().map(|c| (*c).to_owned()).collect();
    }

    pub fn log(&self) -> Vec<String> {
        self.inner.lock().unwrap().log.clone()
    }

    /// The address of its key set.
    pub fn keys_url(&self) -> String {
        format!("{}/jwks", self.issuer)
    }

    /// A token of `claims` as a proxy passes one on: signed with the key it signs with now, or (`unlisted`) with one
    /// its set does not list, under a name the set does not have.
    pub fn sign(&self, claims: &Value, unlisted: bool) -> String {
        let inner = self.inner.lock().unwrap();
        let (signer, kid) = if unlisted {
            (&inner.unlisted, "k-unlisted".to_owned())
        } else {
            (&inner.keys[0], inner.keys[0].kid.clone())
        };
        let mut header = Header::new(Algorithm::ES256);
        header.kid = Some(kid);
        jsonwebtoken::encode(&header, claims, &signer.encoding).unwrap()
    }

    /// The person `claims` signs in at the authorization address `url` and is sent back: the address they are sent
    /// to, with a code and the state.
    pub fn authorize(&self, url: &str, claims: Value) -> String {
        let query = url.split_once('?').unwrap().1;
        let params: HashMap<String, String> = url::form_urlencoded::parse(query.as_bytes())
            .into_owned()
            .collect();
        assert_eq!(params["response_type"], "code");
        assert_eq!(params["client_id"], CLIENT_ID);
        assert_eq!(params["code_challenge_method"], "S256");
        assert!(params["scope"].split(' ').any(|s| s == "openid"));
        let mut inner = self.inner.lock().unwrap();
        let code = format!("code-{}", inner.next);
        inner.next += 1;
        inner.codes.insert(
            code.clone(),
            Grant {
                claims,
                nonce: params["nonce"].clone(),
                challenge: params["code_challenge"].clone(),
                redirect: params["redirect_uri"].clone(),
            },
        );
        let state = url::form_urlencoded::byte_serialize(params["state"].as_bytes()).collect::<String>();
        format!("{}?code={code}&state={state}", params["redirect_uri"])
    }
}

async fn read(stream: &mut tokio::net::TcpStream) -> Option<(String, String, Vec<(String, String)>, String)> {
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    let head_end = loop {
        let n = stream.read(&mut buf).await.ok()?;
        if n == 0 {
            return None;
        }
        raw.extend_from_slice(&buf[..n]);
        if let Some(i) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
    };
    let head = String::from_utf8_lossy(&raw[..head_end]).into_owned();
    let mut lines = head.lines();
    let first = lines.next()?;
    let mut parts = first.split(' ');
    let (method, path) = (parts.next()?.to_owned(), parts.next()?.to_owned());
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect();
    let length: usize = headers
        .iter()
        .find(|(k, _)| k == "content-length")
        .and_then(|(_, v)| v.parse().ok())
        .unwrap_or(0);
    let mut body = raw[head_end + 4..].to_vec();
    while body.len() < length {
        let n = stream.read(&mut buf).await.ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&buf[..n]);
    }
    Some((method, path, headers, String::from_utf8_lossy(&body).into_owned()))
}

fn serve(
    inner: &Mutex<Inner>,
    method: &str,
    path: &str,
    headers: &[(String, String)],
    body: &str,
) -> (u16, String) {
    let mut inner = inner.lock().unwrap();
    let issuer = inner.issuer.clone();
    let path = path.split('?').next().unwrap_or_default();
    let prefix = inner.prefix.clone();
    match (method, path.strip_prefix(prefix.as_str()).unwrap_or(path)) {
        ("GET", "/.well-known/openid-configuration") => (
            200,
            json!({
                "issuer": issuer,
                "authorization_endpoint": format!("{issuer}/authorize"),
                "token_endpoint": format!("{issuer}/token"),
                "jwks_uri": format!("{issuer}/jwks"),
                "userinfo_endpoint": format!("{issuer}/userinfo"),
                "end_session_endpoint": format!("{issuer}/logout"),
                "token_endpoint_auth_methods_supported": ["client_secret_basic", "client_secret_post"],
            })
            .to_string(),
        ),
        ("GET", "/jwks") => {
            inner.log.push("jwks".to_owned());
            let keys: Vec<Value> = inner
                .keys
                .iter()
                .map(|k| {
                    let mut v = serde_json::to_value(&k.public).unwrap();
                    v["use"] = json!("sig");
                    v
                })
                // A key for encryption and a secret key: neither ever checks a signature.
                .chain([json!({ "kty": "oct", "k": "c2VjcmV0", "kid": "k1", "alg": "HS256" })])
                .collect();
            (200, json!({ "keys": keys }).to_string())
        }
        ("POST", "/token") => {
            inner.log.push("token".to_owned());
            token(&mut inner, headers, body)
        }
        ("GET", "/userinfo") => {
            inner.log.push("userinfo".to_owned());
            let bearer = headers
                .iter()
                .find(|(k, _)| k == "authorization")
                .map(|(_, v)| v.clone())
                .unwrap_or_default();
            match bearer.strip_prefix("Bearer at-") {
                Some(code) => match inner.codes.get(&format!("code-{code}")) {
                    Some(grant) => (200, grant.claims.to_string()),
                    None => (401, "{}".to_owned()),
                },
                None => (401, "{}".to_owned()),
            }
        }
        _ => (404, "{}".to_owned()),
    }
}

fn token(inner: &mut Inner, headers: &[(String, String)], body: &str) -> (u16, String) {
    let form: HashMap<String, String> = url::form_urlencoded::parse(body.as_bytes())
        .into_owned()
        .collect();
    let basic = headers
        .iter()
        .find(|(k, _)| k == "authorization")
        .and_then(|(_, v)| v.strip_prefix("Basic "))
        .and_then(|b| STANDARD.decode(b).ok())
        .map(|b| String::from_utf8_lossy(&b).into_owned());
    let client_ok = basic.as_deref() == Some(&format!("{CLIENT_ID}:{CLIENT_SECRET}"))
        || (form.get("client_id").map(String::as_str) == Some(CLIENT_ID)
            && form.get("client_secret").map(String::as_str) == Some(CLIENT_SECRET));
    if !client_ok {
        return (401, json!({ "error": "invalid_client" }).to_string());
    }
    if inner.wrong == Wrong::Refuses {
        inner.wrong = Wrong::Nothing;
        return (
            400,
            json!({ "error": "invalid_grant", "error_description": "no" }).to_string(),
        );
    }
    let code = form.get("code").cloned().unwrap_or_default();
    let Some(grant) = inner.codes.get(&code) else {
        return (400, json!({ "error": "invalid_grant" }).to_string());
    };
    let verifier = form.get("code_verifier").cloned().unwrap_or_default();
    let challenge = URL_SAFE_NO_PAD.encode(ring::digest::digest(&ring::digest::SHA256, verifier.as_bytes()));
    if challenge != grant.challenge || form.get("redirect_uri") != Some(&grant.redirect) {
        return (
            400,
            json!({ "error": "invalid_grant", "error_description": "pkce" }).to_string(),
        );
    }
    let wrong = std::mem::replace(&mut inner.wrong, Wrong::Nothing);
    let mut claims = grant.claims.clone();
    for c in &inner.userinfo_only {
        if let Some(o) = claims.as_object_mut() {
            o.remove(c);
        }
    }
    let t = now();
    claims["iss"] = json!(if wrong == Wrong::Issuer {
        "https://evil.example.com".to_owned()
    } else {
        inner.issuer.clone()
    });
    claims["aud"] = json!(if wrong == Wrong::Audience {
        "someone-else"
    } else {
        CLIENT_ID
    });
    claims["iat"] = json!(if wrong == Wrong::Expired { t - 7200 } else { t });
    claims["exp"] = json!(if wrong == Wrong::Expired {
        t - 3600
    } else {
        t + 300
    });
    claims["nonce"] = json!(if wrong == Wrong::Nonce {
        "another-nonce".to_owned()
    } else {
        grant.nonce.clone()
    });
    let id_token = match wrong {
        Wrong::Hmac => jsonwebtoken::encode(
            &Header::new(Algorithm::HS256),
            &claims,
            &EncodingKey::from_secret(CLIENT_SECRET.as_bytes()).unwrap(),
        )
        .unwrap(),
        _ => {
            let signer = if wrong == Wrong::UnlistedKey {
                &inner.unlisted
            } else {
                &inner.keys[0]
            };
            let mut header = Header::new(Algorithm::ES256);
            header.kid = Some(signer.kid.clone());
            jsonwebtoken::encode(&header, &claims, &signer.encoding).unwrap()
        }
    };
    let access = format!("at-{}", code.trim_start_matches("code-"));
    (
        200,
        json!({ "access_token": access, "token_type": "Bearer", "id_token": id_token, "expires_in": 300 })
            .to_string(),
    )
}
