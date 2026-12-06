// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The setup token: what the first account of a studio other machines can reach is made with.
//!
//! A studio with no account yet gives its admin's account to whoever asks first. On this machine alone
//! (`127.0.0.1`, `::1`) that is the person who started it. A studio that listens on any other address can be
//! reached before that person gets there, so its first account also needs a token only they can read: one OpenDuct
//! makes at its start and writes to its own output, or one they gave it in a file (`--studio-setup-token-file`).
//! A token given in a file is asked for on any address. The nodes of a cluster, which serve one studio, all make the
//! same token - from the secret they share - so whichever node a first visit reaches takes the one any of them wrote.
//!
//! The token is used once: when an account exists, setup is refused whatever is sent, and nothing asks for the token
//! again. It is kept in memory only.

use std::net::SocketAddr;
use std::path::Path;

use ring::hmac;
use ring::rand::{SecureRandom, SystemRandom};

/// The shortest token a file may give.
const MIN_TOKEN: usize = 16;

/// The setup token, read from the file `path` names: one line, of at least 16 characters, with no space.
pub fn read(path: &Path) -> Result<String, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("--studio-setup-token-file {}: {e}", path.display()))?;
    let token = text.trim();
    if token.chars().count() < MIN_TOKEN || token.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(format!(
            "--studio-setup-token-file {}: a token of at least {MIN_TOKEN} characters, on one line, with no space",
            path.display()
        ));
    }
    Ok(token.to_owned())
}

/// The token the first account needs: the one `given`; else, for a studio that listens beyond this machine, one made
/// now - or, in a cluster, the one every node makes from the secret they share; else none.
pub(crate) fn needed(
    listen: SocketAddr,
    given: Option<String>,
    cluster_secret: Option<&str>,
) -> Result<Option<String>, String> {
    match (given, cluster_secret) {
        (Some(token), _) => Ok(Some(token)),
        (None, _) if listen.ip().is_loopback() => Ok(None),
        (None, Some(secret)) => {
            let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
            Ok(Some(written(
                hmac::sign(&key, b"openduct studio setup token").as_ref(),
            )))
        }
        (None, None) => {
            let mut bytes = [0u8; 32];
            SystemRandom::new()
                .fill(&mut bytes)
                .map_err(|_| "the system gave no random bytes for the setup token".to_owned())?;
            Ok(Some(written(&bytes)))
        }
    }
}

/// A token from 32 bytes: 160 of their bits, as 32 letters and digits in groups of four.
fn written(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 32] = b"abcdefghjkmnpqrstuvwxyz023456789";
    let mut token = String::with_capacity(39);
    for (i, b) in bytes.iter().take(32).enumerate() {
        if i > 0 && i % 4 == 0 {
            token.push('-');
        }
        token.push(char::from(
            LETTERS.get(usize::from(b & 31)).copied().unwrap_or(b'a'),
        ));
    }
    token
}

/// Whether `sent` is the token, compared in constant time; spaces around it, as a copy brings, are not counted.
pub(crate) fn is(token: &str, sent: &str) -> bool {
    let key = hmac::Key::new(hmac::HMAC_SHA256, b"compare");
    hmac::verify(
        &key,
        sent.trim().as_bytes(),
        hmac::sign(&key, token.as_bytes()).as_ref(),
    )
    .is_ok()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn a_studio_on_this_machine_needs_none_and_one_others_reach_makes_its_own() {
        for local in ["127.0.0.1:5480", "[::1]:5480", "127.0.0.9:1"] {
            assert_eq!(
                needed(local.parse().unwrap(), None, None).unwrap(),
                None,
                "{local}"
            );
        }
        for open in ["0.0.0.0:5480", "[::]:5480", "10.0.0.4:5480", "192.0.2.7:80"] {
            let token = needed(open.parse().unwrap(), None, None).unwrap().unwrap();
            assert_eq!(token.len(), 39, "{token}");
            assert!(
                token
                    .chars()
                    .all(|c| c == '-' || c.is_ascii_lowercase() || c.is_ascii_digit()),
                "{token}"
            );
            assert_ne!(
                token,
                needed(open.parse().unwrap(), None, None).unwrap().unwrap(),
                "each start makes a new one"
            );
            // A cluster's nodes all make the same one, from the secret they share; another cluster another.
            let ours = needed(open.parse().unwrap(), None, Some("the-secret-the-nodes-share")).unwrap();
            assert_eq!(
                ours,
                needed(open.parse().unwrap(), None, Some("the-secret-the-nodes-share")).unwrap()
            );
            assert_ne!(
                ours,
                needed(open.parse().unwrap(), None, Some("another-cluster-s-secret")).unwrap()
            );
            let ours = ours.unwrap();
            assert_eq!(ours.len(), 39);
            assert!(!ours.contains("secret"));
        }
        // A cluster's node on this machine alone asks for none.
        assert_eq!(
            needed(
                "127.0.0.1:5480".parse().unwrap(),
                None,
                Some("the-secret-the-nodes-share")
            )
            .unwrap(),
            None
        );
        // One given is the one asked for, on any address.
        for listen in ["127.0.0.1:5480", "0.0.0.0:5480"] {
            assert_eq!(
                needed(
                    listen.parse().unwrap(),
                    Some("given-by-its-admin".to_owned()),
                    Some("s")
                )
                .unwrap(),
                Some("given-by-its-admin".to_owned())
            );
        }
    }

    #[test]
    fn only_the_token_itself_is_taken() {
        let token = "abcd-efgh-jkmn-pqrs";
        assert!(is(token, token));
        assert!(is(token, "  abcd-efgh-jkmn-pqrs\n"), "as a copy brings it");
        for wrong in [
            "",
            "abcd-efgh-jkmn-pqr",
            "abcd-efgh-jkmn-pqrsx",
            "ABCD-EFGH-JKMN-PQRS",
            "null",
        ] {
            assert!(!is(token, wrong), "{wrong:?}");
        }
    }

    #[test]
    fn a_token_file_holds_one_line_long_enough() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("setup-token");
        std::fs::write(&file, "a-setup-token-of-my-own\n").unwrap();
        assert_eq!(read(&file).unwrap(), "a-setup-token-of-my-own");
        for bad in ["short", "two words that are long enough", ""] {
            std::fs::write(&file, bad).unwrap();
            let why = read(&file).unwrap_err();
            assert!(why.contains("at least 16 characters"), "{why}");
        }
        let why = read(&dir.path().join("none")).unwrap_err();
        assert!(why.starts_with("--studio-setup-token-file"), "{why}");
    }
}
