// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! NATS sign-in with keys: a user's NKey (an Ed25519 key, written as a seed starting `SU`) signs the nonce the
//! server sends, and a `.creds` file holds a user's JWT and its NKey seed together. The encoding is NATS's own:
//! base32 (RFC 4648, no padding) of a prefix byte or two, the 32 key bytes, and a CRC-16 (XMODEM) of them, low byte
//! first.

use base64::Engine;
use ring::signature::{Ed25519KeyPair, KeyPair};

/// The prefix of a seed, before the key's own prefix is folded in.
const SEED: u8 = 18 << 3;
/// The prefix of a user's key: `U`.
const USER: u8 = 20 << 3;
const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// A user's key pair, from its seed. The seed itself is never shown.
pub(crate) struct UserKey {
    pair: Ed25519KeyPair,
}

impl std::fmt::Debug for UserKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UserKey").field("public", &self.public()).finish()
    }
}

impl UserKey {
    /// A user's seed (`SU...`), checked.
    pub(crate) fn from_seed(seed: &str) -> Result<Self, String> {
        let raw = base32_decode(seed.trim()).ok_or("is not an NKey seed (it starts SU)")?;
        if raw.len() > 2 && checked(&raw) && raw.first().is_some_and(|b| b & 0b1111_1000 != SEED) {
            return Err("is an NKey, not its seed (a seed starts S)".to_owned());
        }
        let raw: [u8; 36] = raw
            .try_into()
            .ok()
            .filter(|raw: &[u8; 36]| checked(raw))
            .ok_or("is not an NKey seed (it starts SU): its length or checksum is wrong")?;
        let [b0, b1, key @ .., _, _] = raw;
        if b0 & 0b1111_1000 != SEED {
            return Err("is an NKey, not its seed (a seed starts S)".to_owned());
        }
        let prefix = ((b0 & 0b0000_0111) << 5) | ((b1 & 0b1111_1000) >> 3);
        if prefix != USER {
            return Err("is the seed of an operator's or an account's key, not a user's (SU...)".to_owned());
        }
        let key: [u8; 32] = key;
        let pair = Ed25519KeyPair::from_seed_unchecked(&key)
            .map_err(|_| "is not an NKey seed: its key is not accepted".to_owned())?;
        Ok(Self { pair })
    }

    /// The public key, as NATS writes it: `U...`.
    pub(crate) fn public(&self) -> String {
        let mut raw = vec![USER];
        raw.extend_from_slice(self.pair.public_key().as_ref());
        with_crc(&mut raw);
        base32_encode(&raw)
    }

    /// The server's nonce, signed, as `CONNECT` sends it (base64 for URLs, no padding).
    pub(crate) fn sign(&self, nonce: &str) -> String {
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(self.pair.sign(nonce.as_bytes()).as_ref())
    }
}

/// A `.creds` file's user JWT and NKey seed.
pub(crate) fn creds(text: &str) -> Result<(String, UserKey), String> {
    let after = |marker: &str| {
        let mut lines = text.lines().map(str::trim);
        lines.find(|l| l.starts_with("---") && l.contains("BEGIN") && l.contains(marker))?;
        lines
            .find(|l| !l.is_empty())
            .filter(|l| !l.starts_with("---"))
            .map(str::to_owned)
    };
    let jwt = after("JWT").ok_or("is not a NATS .creds file: no user JWT in it")?;
    let seed = after("NKEY SEED").ok_or("is not a NATS .creds file: no NKey seed in it")?;
    if jwt.split('.').count() != 3 {
        return Err("is not a NATS .creds file: its user JWT is not a JWT".to_owned());
    }
    let key = UserKey::from_seed(&seed).map_err(|why| format!("holds a seed that {why}"))?;
    Ok((jwt, key))
}

fn checked(raw: &[u8]) -> bool {
    raw.split_last_chunk::<2>()
        .is_some_and(|(body, crc)| crc16(body).to_le_bytes() == *crc)
}

fn with_crc(raw: &mut Vec<u8>) {
    let crc = crc16(raw);
    raw.extend_from_slice(&crc.to_le_bytes());
}

/// CRC-16/XMODEM: polynomial 0x1021, starting at 0.
fn crc16(bytes: &[u8]) -> u16 {
    let mut crc: u16 = 0;
    for b in bytes {
        crc ^= u16::from(*b) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

fn base32_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 5 / 8);
    let (mut bits, mut have) = (0u32, 0u32);
    for c in text.bytes() {
        let v = u32::try_from(ALPHABET.iter().position(|a| *a == c)?).ok()?;
        bits = (bits << 5) | v;
        have += 5;
        if have >= 8 {
            have -= 8;
            out.push(u8::try_from((bits >> have) & 0xff).ok()?);
        }
    }
    (text.len() <= 128).then_some(out)
}

fn base32_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 8 / 5 + 1);
    let (mut bits, mut have) = (0u32, 0u32);
    for b in bytes {
        bits = (bits << 8) | u32::from(*b);
        have += 8;
        while have >= 5 {
            have -= 5;
            out.push(letter(bits >> have));
        }
    }
    if have > 0 {
        out.push(letter(bits << (5 - have)));
    }
    out
}

/// The base32 letter of the low five bits.
fn letter(bits: u32) -> char {
    ALPHABET.get((bits & 31) as usize).map_or('A', |b| char::from(*b))
}

#[cfg(test)]
mod tests {
    use ring::signature::{ED25519, UnparsedPublicKey};

    use super::*;

    /// A user's seed made from 32 bytes, as NATS's tools write one.
    fn seed_of(key: [u8; 32]) -> String {
        let mut raw = vec![SEED | (USER >> 5), (USER & 31) << 3];
        raw.extend_from_slice(&key);
        with_crc(&mut raw);
        base32_encode(&raw)
    }

    #[test]
    fn crc16_is_xmodem() {
        assert_eq!(crc16(b"123456789"), 0x31C3);
    }

    #[test]
    fn base32_goes_both_ways() {
        for bytes in [&b""[..], b"f", b"fo", b"foo", b"foob", b"fooba", b"foobar"] {
            assert_eq!(base32_decode(&base32_encode(bytes)).unwrap(), bytes);
        }
        assert_eq!(base32_encode(b"foobar"), "MZXW6YTBOI");
        assert_eq!(base32_decode("not base32!"), None);
    }

    #[test]
    fn a_user_seed_signs_what_its_public_key_verifies() {
        let seed = seed_of([7; 32]);
        assert!(seed.starts_with("SU"), "{seed}");
        let key = UserKey::from_seed(&seed).unwrap();
        let public = key.public();
        assert!(public.starts_with('U') && public.len() == 56, "{public}");
        let raw = base32_decode(&public).unwrap();
        assert!(checked(&raw));
        let sig = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(key.sign("abcd-nonce"))
            .unwrap();
        UnparsedPublicKey::new(&ED25519, &raw[1..33])
            .verify(b"abcd-nonce", &sig)
            .unwrap();
        assert!(!format!("{key:?}").contains(&seed), "the seed is never shown");
    }

    #[test]
    fn wrong_seeds_are_refused() {
        let mut seed = seed_of([1; 32]);
        seed.replace_range(10..11, if &seed[10..11] == "A" { "B" } else { "A" });
        assert!(UserKey::from_seed(&seed).unwrap_err().contains("checksum"));
        let public = UserKey::from_seed(&seed_of([1; 32])).unwrap().public();
        assert!(UserKey::from_seed(&public).unwrap_err().contains("not its seed"));
        assert!(UserKey::from_seed("hello").is_err());
    }

    #[test]
    fn a_creds_file_gives_its_jwt_and_seed() {
        let seed = seed_of([3; 32]);
        let text = format!(
            "-----BEGIN NATS USER JWT-----\neyJ0eXAiOiJKV1QifQ.eyJzdWIiOiJVIn0.c2ln\n------END NATS USER JWT------\n\n\
             ************************* IMPORTANT *************************\n\n\
             -----BEGIN USER NKEY SEED-----\n{seed}\n------END USER NKEY SEED------\n"
        );
        let (jwt, key) = creds(&text).unwrap();
        assert_eq!(jwt, "eyJ0eXAiOiJKV1QifQ.eyJzdWIiOiJVIn0.c2ln");
        assert_eq!(key.public(), UserKey::from_seed(&seed).unwrap().public());
        assert!(creds("just text").unwrap_err().contains("no user JWT"));
    }
}
