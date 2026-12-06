// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An `oauth1` credential: each request signed as OAuth 1.0a says (RFC 5849) - its method, its address and every
//! value it sends (the query's, and a form body's) signed with the consumer secret and the token secret, by
//! HMAC-SHA1 (the default), HMAC-SHA256 or PLAINTEXT, and the signature sent in the `Authorization` header.

use base64::Engine as _;
use ring::rand::{SecureRandom, SystemRandom};

use crate::apps::Credential;
use crate::run::HttpRequest;

/// The ways a request is signed.
const METHODS: &[&str] = &["HMAC-SHA1", "HMAC-SHA256", "PLAINTEXT"];

/// `text` as OAuth 1.0a writes a value: letters, digits and `-._~` as they are, every other byte as %XX.
fn pct(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The pairs of a query or a form body, decoded (`+` a space, `%XX` a byte).
fn decoded(text: &str) -> Vec<(String, String)> {
    reqwest::Url::parse("http://form.invalid/")
        .map(|mut url| {
            url.set_query(Some(text));
            url.query_pairs()
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect()
        })
        .unwrap_or_default()
}

/// The request's address as it is signed: its scheme and host in lowercase, its port when not the scheme's own,
/// its path; no query.
fn base_address(url: &reqwest::Url) -> String {
    let scheme = url.scheme().to_ascii_lowercase();
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
    format!("{scheme}://{host}{port}{}", url.path())
}

/// What is signed: the method, the address, and every value sent (`oauth` among them), each written as OAuth writes
/// it and in order.
fn base_string(request: &HttpRequest, oauth: &[(String, String)]) -> Result<String, String> {
    let url = reqwest::Url::parse(&request.url).map_err(|e| format!("{:?}: {e}", request.url))?;
    let mut values: Vec<(String, String)> = url
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    values.extend(request.query.iter().cloned());
    if let Some((kind, bytes)) = &request.body
        && kind.starts_with("application/x-www-form-urlencoded")
    {
        values.extend(decoded(&String::from_utf8_lossy(bytes)));
    }
    values.extend(oauth.iter().cloned());
    let mut written: Vec<(String, String)> = values.iter().map(|(k, v)| (pct(k), pct(v))).collect();
    written.sort();
    let joined: Vec<String> = written.iter().map(|(k, v)| format!("{k}={v}")).collect();
    Ok(format!(
        "{}&{}&{}",
        request.method.to_ascii_uppercase(),
        pct(&base_address(&url)),
        pct(&joined.join("&"))
    ))
}

/// The `Authorization` header for `request`, signed at `timestamp` with `nonce`.
fn header_at(
    request: &HttpRequest,
    credential: &Credential,
    timestamp: u64,
    nonce: &str,
) -> Result<String, String> {
    let method = credential
        .fields
        .get("signature")
        .map(|s| s.trim().to_ascii_uppercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "HMAC-SHA1".to_owned());
    if !METHODS.contains(&method.as_str()) {
        return Err(format!(
            "signature: {method:?} is not a way OAuth 1.0a signs ({})",
            METHODS.join(", ")
        ));
    }
    let given = |name: &str| credential.fields.get(name).cloned().unwrap_or_default();
    let mut oauth = vec![
        ("oauth_consumer_key".to_owned(), given("consumer_key")),
        ("oauth_signature_method".to_owned(), method.clone()),
        ("oauth_timestamp".to_owned(), timestamp.to_string()),
        ("oauth_nonce".to_owned(), nonce.to_owned()),
    ];
    let token = given("token");
    if !token.is_empty() {
        oauth.push(("oauth_token".to_owned(), token));
    }
    let key = format!(
        "{}&{}",
        pct(&given("consumer_secret")),
        pct(&given("token_secret"))
    );
    let signature = match method.as_str() {
        "PLAINTEXT" => key,
        other => {
            let algorithm = if other == "HMAC-SHA256" {
                ring::hmac::HMAC_SHA256
            } else {
                ring::hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY
            };
            let base = base_string(request, &oauth)?;
            let tag = ring::hmac::sign(&ring::hmac::Key::new(algorithm, key.as_bytes()), base.as_bytes());
            base64::engine::general_purpose::STANDARD.encode(tag.as_ref())
        }
    };
    oauth.push(("oauth_signature".to_owned(), signature));
    let mut parts: Vec<String> = Vec::new();
    let realm = given("realm");
    if !realm.is_empty() {
        parts.push(format!("realm=\"{}\"", pct(&realm)));
    }
    parts.extend(oauth.iter().map(|(k, v)| format!("{k}=\"{}\"", pct(v))));
    Ok(format!("OAuth {}", parts.join(", ")))
}

/// Signs `request` with an `oauth1` credential: its `Authorization` header, in place of any it had. In a test run,
/// which reads no secret, the header says where the signature would go.
pub(crate) fn sign(request: &mut HttpRequest, credential: &Credential) -> Result<(), String> {
    let header = if credential.fields.values().any(|v| v == crate::apps::MASK) {
        format!("OAuth oauth_signature=\"{}\"", crate::apps::MASK)
    } else {
        let mut random = [0u8; 16];
        SystemRandom::new()
            .fill(&mut random)
            .map_err(|_| "the system gave no random bytes".to_owned())?;
        let nonce: String = random.iter().map(|b| format!("{b:02x}")).collect();
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        header_at(request, credential, timestamp, &nonce)?
    };
    request
        .headers
        .retain(|(k, _)| !k.eq_ignore_ascii_case("authorization"));
    request.headers.push(("authorization".to_owned(), header));
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use std::time::Duration;

    use super::*;

    fn request(method: &str, url: &str, query: &[(&str, &str)], form: Option<&str>) -> HttpRequest {
        HttpRequest {
            read: method == "GET",
            method: method.to_owned(),
            url: url.to_owned(),
            headers: Vec::new(),
            query: query
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            body: form.map(|f| {
                (
                    "application/x-www-form-urlencoded".to_owned(),
                    f.as_bytes().to_vec(),
                )
            }),
            timeout: Duration::from_secs(30),
        }
    }

    fn credential(fields: &[(&str, &str)]) -> Credential {
        Credential {
            kind: "oauth1".to_owned(),
            fields: fields
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
        }
    }

    #[test]
    fn the_signed_text_is_the_standard_s_own_example() {
        // RFC 5849, 3.4.1.1: values from the address and the form body, decoded, written again and ordered.
        let r = request(
            "POST",
            "http://example.com/request?b5=%3D%253D&a3=a&c%40=&a2=r%20b",
            &[],
            Some("c2&a3=2+q"),
        );
        let oauth: Vec<(String, String)> = [
            ("oauth_consumer_key", "9djdj82h48djs9d2"),
            ("oauth_token", "kkk9d7dh3k39sjv7"),
            ("oauth_signature_method", "HMAC-SHA1"),
            ("oauth_timestamp", "137131201"),
            ("oauth_nonce", "7d8f3e4a"),
        ]
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
        assert_eq!(
            base_string(&r, &oauth).unwrap(),
            "POST&http%3A%2F%2Fexample.com%2Frequest&a2%3Dr%2520b%26a3%3D2%2520q%26a3%3Da%26b5%3D%253D%25253D%26c%2540%3D\
             %26c2%3D%26oauth_consumer_key%3D9djdj82h48djs9d2%26oauth_nonce%3D7d8f3e4a%26oauth_signature_method%3DHMAC-SHA1\
             %26oauth_timestamp%3D137131201%26oauth_token%3Dkkk9d7dh3k39sjv7"
        );
        assert_eq!(
            base_address(&reqwest::Url::parse("HTTPS://Api.Example.com:8443/a/b?x=1").unwrap()),
            "https://api.example.com:8443/a/b"
        );
        assert_eq!(
            base_address(&reqwest::Url::parse("https://api.example.com:443/a").unwrap()),
            "https://api.example.com/a"
        );
    }

    #[test]
    fn a_request_is_signed_as_the_standard_s_example_is() {
        // RFC 5849, 1.2: the photos example's keys, time and nonce give its signature - the query in the address or
        // in the step's query alike.
        let c = credential(&[
            ("consumer_key", "dpf43f3p2l4k3l03"),
            ("consumer_secret", "kd94hf93k423kf44"),
            ("token", "nnch734d00sl2jdk"),
            ("token_secret", "pfkkdhi9sl3r4s00"),
            ("realm", "Photos"),
        ]);
        for r in [
            request(
                "GET",
                "http://photos.example.net/photos?file=vacation.jpg&size=original",
                &[],
                None,
            ),
            request(
                "GET",
                "http://photos.example.net/photos",
                &[("file", "vacation.jpg"), ("size", "original")],
                None,
            ),
        ] {
            let header = header_at(&r, &c, 137_131_202, "chapoH").unwrap();
            assert!(
                header.starts_with("OAuth realm=\"Photos\", oauth_consumer_key=\"dpf43f3p2l4k3l03\""),
                "{header}"
            );
            assert!(header.contains("oauth_token=\"nnch734d00sl2jdk\""), "{header}");
            assert!(
                header.ends_with("oauth_signature=\"MdpQcU8iPSUjWoN%2FUDMsK2sui9I%3D\""),
                "{header}"
            );
        }
    }

    #[test]
    fn other_ways_to_sign_and_refusals() {
        let r = request("GET", "https://api.example.com/items", &[], None);
        let plain = credential(&[
            ("consumer_key", "ck"),
            ("consumer_secret", "c s"),
            ("signature", "plaintext"),
        ]);
        let header = header_at(&r, &plain, 1, "n").unwrap();
        assert!(header.ends_with("oauth_signature=\"c%2520s%26\""), "{header}");
        assert!(!header.contains("oauth_token"), "no token, none sent: {header}");
        let sha256 = credential(&[
            ("consumer_key", "ck"),
            ("consumer_secret", "cs"),
            ("signature", "HMAC-SHA256"),
        ]);
        let header = header_at(&r, &sha256, 1, "n").unwrap();
        let signature = header
            .rsplit("oauth_signature=\"")
            .next()
            .unwrap()
            .trim_end_matches('"');
        assert_eq!(
            signature, "WK0soUteXuF5w320U%2BYJ3xT%2FdGbJpeN5mr7XbPwefjI%3D",
            "a SHA-256 tag: {header}"
        );
        let e = header_at(&r, &credential(&[("signature", "RSA-SHA1")]), 1, "n").unwrap_err();
        assert!(e.contains("not a way OAuth 1.0a signs"), "{e}");
        // Signed: the header replaced; a nonce and a time of its own each time.
        let mut signed = request("GET", "https://api.example.com/items", &[], None);
        signed
            .headers
            .push(("Authorization".to_owned(), "old".to_owned()));
        let c = credential(&[("consumer_key", "ck"), ("consumer_secret", "cs")]);
        sign(&mut signed, &c).unwrap();
        assert_eq!(signed.headers.len(), 1);
        assert!(signed.headers[0].1.starts_with("OAuth oauth_consumer_key=\"ck\""));
        let mut again = request("GET", "https://api.example.com/items", &[], None);
        sign(&mut again, &c).unwrap();
        assert_ne!(signed.headers, again.headers);
        // A test run reads no secret.
        let mut test = request("GET", "https://api.example.com/items", &[], None);
        sign(&mut test, &c.masked()).unwrap();
        assert_eq!(test.headers[0].1, "OAuth oauth_signature=\"•••\"");
    }
}
