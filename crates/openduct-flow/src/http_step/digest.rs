// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A `digest` credential: HTTP digest sign-in (RFC 7616). The request goes first without a sign-in; when the service
//! answers 401 with a digest challenge, it goes again with the answer to it - the password never sent, only a hash
//! of it with the challenge's nonce. MD5 (the default), MD5-sess, SHA-256 and SHA-256-sess; quality of protection
//! `auth`, or none.

use md5::Digest as _;
use openduct_expr::Value;
use ring::rand::{SecureRandom, SystemRandom};

use crate::apps::Credential;
use crate::run::HttpRequest;

/// The longest challenge read.
const MAX_CHALLENGE: usize = 4 * 1024;

/// A service's digest challenge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Challenge {
    realm: String,
    nonce: String,
    opaque: Option<String>,
    /// `auth` when the service offers it; none when it names no quality of protection.
    qop: Option<String>,
    algorithm: String,
}

/// The `name=value` and `name="value"` pairs of a challenge, from `text` on; where they end (the next scheme).
fn params(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = text.trim_start();
    loop {
        rest = rest.trim_start_matches([',', ' ', '\t']);
        let Some(eq) = rest.find('=') else { break };
        let name = rest.get(..eq).unwrap_or_default().trim();
        if name.is_empty() || name.contains([' ', ',', '"']) {
            break; // the next scheme's name: this challenge is over
        }
        let after = rest.get(eq + 1..).unwrap_or_default().trim_start();
        let (value, next) = if let Some(quoted) = after.strip_prefix('"') {
            let mut value = String::new();
            let mut chars = quoted.char_indices();
            let mut end = quoted.len();
            while let Some((i, c)) = chars.next() {
                match c {
                    '\\' => {
                        if let Some((_, escaped)) = chars.next() {
                            value.push(escaped);
                        }
                    }
                    '"' => {
                        end = i + 1;
                        break;
                    }
                    other => value.push(other),
                }
            }
            (value, quoted.get(end..).unwrap_or_default())
        } else {
            let end = after.find(',').unwrap_or(after.len());
            (
                after.get(..end).unwrap_or_default().trim().to_owned(),
                after.get(end..).unwrap_or_default(),
            )
        };
        out.push((name.to_ascii_lowercase(), value));
        rest = next;
    }
    out
}

/// The digest challenge in an answer of 401 (`{status, headers, body}`): none when it is no 401 or asks for no
/// digest; refused when it asks for one in a way not answered here.
pub(crate) fn challenge(answer: &Value) -> Option<Result<Challenge, String>> {
    let Value::Record(r) = answer else { return None };
    if !matches!(r.get("status"), Some(Value::Number(n)) if n.to_string() == "401") {
        return None;
    }
    let Some(Value::Record(headers)) = r.get("headers") else {
        return None;
    };
    let header = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("www-authenticate"))
        .map(|(_, v)| crate::template::as_text(v))?;
    let header = header.get(..header.len().min(MAX_CHALLENGE)).unwrap_or_default();
    let lower = header.to_ascii_lowercase();
    let at = lower.match_indices("digest").map(|(i, _)| i).find(|i| {
        (*i == 0 || lower.get(i - 1..*i).is_some_and(|c| c == " " || c == ","))
            && lower.get(i + 6..i + 7).is_some_and(|c| c == " ")
    });
    let Some(at) = at else {
        return Some(Err(format!(
            "the service asks to sign in another way ({}): a digest credential answers only a digest challenge",
            header.chars().take(80).collect::<String>()
        )));
    };
    let params = params(header.get(at + 7..).unwrap_or_default());
    let given = |name: &str| params.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone());
    let (Some(realm), Some(nonce)) = (given("realm"), given("nonce")) else {
        return Some(Err(
            "the service's digest challenge has no realm or nonce".to_owned()
        ));
    };
    let algorithm = given("algorithm")
        .unwrap_or_else(|| "MD5".to_owned())
        .to_ascii_uppercase();
    if !["MD5", "MD5-SESS", "SHA-256", "SHA-256-SESS"].contains(&algorithm.as_str()) {
        return Some(Err(format!(
            "the service asks for a digest by {algorithm}: MD5 and SHA-256 are answered"
        )));
    }
    let qop = match given("qop") {
        None => None,
        Some(offered) => {
            if !offered.split(',').any(|q| q.trim().eq_ignore_ascii_case("auth")) {
                return Some(Err(format!(
                    "the service asks for a digest with qop {offered}: auth is answered"
                )));
            }
            Some("auth".to_owned())
        }
    };
    Some(Ok(Challenge {
        realm,
        nonce,
        opaque: given("opaque"),
        qop,
        algorithm,
    }))
}

fn hash(algorithm: &str, text: &str) -> String {
    let bytes: Vec<u8> = if algorithm.starts_with("SHA-256") {
        ring::digest::digest(&ring::digest::SHA256, text.as_bytes())
            .as_ref()
            .to_vec()
    } else {
        md5::Md5::digest(text.as_bytes()).to_vec()
    };
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The request's address as it is sent, from its path on: the path and the query (the step's query added).
fn uri_of(request: &HttpRequest) -> Result<String, String> {
    let mut url = reqwest::Url::parse(&request.url).map_err(|e| format!("{:?}: {e}", request.url))?;
    if !request.query.is_empty() {
        url.query_pairs_mut()
            .extend_pairs(request.query.iter().map(|(k, v)| (k.as_str(), v.as_str())));
    }
    Ok(match url.query() {
        Some(q) => format!("{}?{q}", url.path()),
        None => url.path().to_owned(),
    })
}

/// The `Authorization` header that answers `challenge` for `request`, with the client's nonce `cnonce`.
fn answer_with(
    challenge: &Challenge,
    request: &HttpRequest,
    credential: &Credential,
    cnonce: &str,
) -> Result<String, String> {
    let user = credential.field("username");
    let algorithm = challenge.algorithm.as_str();
    let mut ha1 = hash(
        algorithm,
        &format!("{user}:{}:{}", challenge.realm, credential.field("password")),
    );
    if algorithm.ends_with("-SESS") {
        ha1 = hash(algorithm, &format!("{ha1}:{}:{cnonce}", challenge.nonce));
    }
    let uri = uri_of(request)?;
    let ha2 = hash(
        algorithm,
        &format!("{}:{uri}", request.method.to_ascii_uppercase()),
    );
    let nc = "00000001";
    let response = match &challenge.qop {
        Some(qop) => hash(
            algorithm,
            &format!("{ha1}:{}:{nc}:{cnonce}:{qop}:{ha2}", challenge.nonce),
        ),
        None => hash(algorithm, &format!("{ha1}:{}:{ha2}", challenge.nonce)),
    };
    let quoted = |v: &str| v.replace('\\', "\\\\").replace('"', "\\\"");
    let mut parts = vec![
        format!("username=\"{}\"", quoted(&user)),
        format!("realm=\"{}\"", quoted(&challenge.realm)),
        format!("nonce=\"{}\"", quoted(&challenge.nonce)),
        format!("uri=\"{}\"", quoted(&uri)),
        format!("algorithm={}", challenge.algorithm),
        format!("response=\"{response}\""),
    ];
    if let Some(qop) = &challenge.qop {
        parts.push(format!("qop={qop}, nc={nc}, cnonce=\"{cnonce}\""));
    }
    if let Some(opaque) = &challenge.opaque {
        parts.push(format!("opaque=\"{}\"", quoted(opaque)));
    }
    Ok(format!("Digest {}", parts.join(", ")))
}

/// `request`, signed in with the answer to `challenge`.
pub(crate) fn answered(
    challenge: &Challenge,
    request: &HttpRequest,
    credential: &Credential,
) -> Result<HttpRequest, String> {
    let mut random = [0u8; 16];
    SystemRandom::new()
        .fill(&mut random)
        .map_err(|_| "the system gave no random bytes".to_owned())?;
    let cnonce: String = random.iter().map(|b| format!("{b:02x}")).collect();
    let mut signed = request.clone();
    signed
        .headers
        .retain(|(k, _)| !k.eq_ignore_ascii_case("authorization"));
    signed.headers.push((
        "authorization".to_owned(),
        answer_with(challenge, request, credential, &cnonce)?,
    ));
    Ok(signed)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use std::time::Duration;

    use serde_json::json;

    use super::*;

    fn asked(header: &str) -> Option<Result<Challenge, String>> {
        challenge(&Value::from_json(
            &json!({ "status": 401, "headers": { "www-authenticate": header }, "body": "" }),
        ))
    }

    fn get(url: &str) -> HttpRequest {
        HttpRequest {
            read: true,
            method: "GET".to_owned(),
            url: url.to_owned(),
            headers: Vec::new(),
            query: Vec::new(),
            body: None,
            timeout: Duration::from_secs(30),
        }
    }

    fn mufasa() -> Credential {
        Credential {
            kind: "digest".to_owned(),
            fields: [("username", "Mufasa"), ("password", "Circle of Life")]
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
        }
    }

    #[test]
    fn the_standard_s_examples_are_answered_alike() {
        // RFC 7616, 3.9.1: the same challenge, by MD5 and by SHA-256.
        let header = |algorithm: &str| {
            format!(
                "Digest realm=\"http-auth@example.org\", qop=\"auth, auth-int\", algorithm={algorithm}, \
                 nonce=\"7ypf/xlj9XXwfDPEoM4URrv/xwf94BcCAzFZH4GiTo0v\", \
                 opaque=\"FQhe/qaU925kfnzjCev0ciny7QMkPqMAFRtzCUYo5tdS\""
            )
        };
        let cnonce = "f2/wE4q74E6zIJEtWaHKaf5wv/H5QzzpXusqGemxURZJ";
        let r = get("http://www.example.org/dir/index.html");
        let md5 = asked(&header("MD5")).unwrap().unwrap();
        assert_eq!(md5.qop.as_deref(), Some("auth"));
        let said = answer_with(&md5, &r, &mufasa(), cnonce).unwrap();
        assert!(
            said.contains("response=\"8ca523f5e9506fed4657c9700eebdbec\""),
            "{said}"
        );
        assert!(said.contains("uri=\"/dir/index.html\""), "{said}");
        assert!(said.contains("qop=auth, nc=00000001"), "{said}");
        assert!(
            said.contains("opaque=\"FQhe/qaU925kfnzjCev0ciny7QMkPqMAFRtzCUYo5tdS\""),
            "{said}"
        );
        let sha = asked(&header("SHA-256")).unwrap().unwrap();
        let said = answer_with(&sha, &r, &mufasa(), cnonce).unwrap();
        assert!(
            said.contains("response=\"753927fa0e85d155564e2e272a28d1802ca10daf4496794697cf8db5856cb6c1\""),
            "{said}"
        );
    }

    #[test]
    fn challenges_are_read_whatever_else_the_header_says() {
        // RFC 2617, 3.5: no algorithm (MD5); then a Basic challenge after it.
        let c = asked(
            "Digest realm=\"testrealm@host.com\", qop=\"auth,auth-int\", nonce=\"dcd98b7102dd2f0e8b11d0f600bfb0c093\", \
             opaque=\"5ccc069c403ebaf9f0171e9517f40e41\", Basic realm=\"x\"",
        )
        .unwrap()
        .unwrap();
        assert_eq!(c.algorithm, "MD5");
        assert_eq!(c.realm, "testrealm@host.com");
        let credential = Credential {
            kind: "digest".to_owned(),
            fields: [("username", "Mufasa"), ("password", "Circle Of Life")]
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
        };
        let said = answer_with(
            &c,
            &get("http://www.example.com/dir/index.html"),
            &credential,
            "0a4f113b",
        )
        .unwrap();
        assert!(
            said.contains("response=\"6629fae49393a05397450978507c4ef1\""),
            "{said}"
        );
        // A quoted value with an escaped quote; no qop at all.
        let c = asked(r#"Basic realm="a", Digest realm="say \"hi\"", nonce=abc"#)
            .unwrap()
            .unwrap();
        assert_eq!(
            (c.realm.as_str(), c.nonce.as_str(), c.qop.clone()),
            ("say \"hi\"", "abc", None)
        );
        let said = answer_with(&c, &get("https://api.example.com/a?b=c"), &mufasa(), "n").unwrap();
        assert!(said.contains("uri=\"/a?b=c\""), "{said}");
        assert!(!said.contains("qop"), "{said}");
    }

    #[test]
    fn what_is_not_a_digest_challenge_or_cannot_be_answered() {
        let ok = Value::from_json(&json!({ "status": 200, "headers": {}, "body": "" }));
        assert!(challenge(&ok).is_none());
        let no_header = Value::from_json(&json!({ "status": 401, "headers": {}, "body": "" }));
        assert!(challenge(&no_header).is_none());
        for (header, said) in [
            ("Basic realm=\"x\"", "sign in another way"),
            ("Digest nonce=\"n\"", "no realm or nonce"),
            (
                "Digest realm=\"r\", nonce=\"n\", algorithm=SHA-512-256",
                "MD5 and SHA-256",
            ),
            (
                "Digest realm=\"r\", nonce=\"n\", qop=\"auth-int\"",
                "auth is answered",
            ),
        ] {
            let e = asked(header).unwrap().unwrap_err();
            assert!(e.contains(said), "{header}: {e}");
        }
        // The step's own query is part of the address answered for.
        let mut r = get("https://api.example.com/items");
        r.query.push(("q".to_owned(), "a b".to_owned()));
        assert_eq!(uri_of(&r).unwrap(), "/items?q=a+b");
        // Signed: a header of its own in place of any other.
        let c = asked("Digest realm=\"r\", nonce=\"n\", qop=auth")
            .unwrap()
            .unwrap();
        r.headers.push(("Authorization".to_owned(), "old".to_owned()));
        let signed = answered(&c, &r, &mufasa()).unwrap();
        assert_eq!(signed.headers.len(), 1);
        assert!(signed.headers[0].1.starts_with("Digest username=\"Mufasa\""));
    }
}
