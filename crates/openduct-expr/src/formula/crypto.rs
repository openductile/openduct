// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Digests, signatures and chance: `Hash` (SHA-256, SHA-1, SHA-384, SHA-512 or MD5, in hex or Base64), `Md5`, `Hmac`
//! with any of them, `RandomText` from the operating system's randomness, and `Totp`, the six-digit code an
//! authenticator app shows (RFC 6238). See [`super::helpers`] for the rules they share.

use std::fmt::Write as _;

use chrono::Utc;
use hmac::{KeyInit, Mac, SimpleHmac};
use md5::Md5;
use openduct_value::Value;
use rust_decimal::prelude::ToPrimitive;
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha384, Sha512};

use super::helpers::{Helper, arg, h, joinable, needs_number, text_of, whole};
use super::more::{base64, time_of};

pub(super) const CRYPTO: &[Helper] = &[
    h("hash", "fx_hash", 1, 3, hash),
    h("md5", "fx_md5", 1, 1, |a| digest_text(a, "md5", "hex")),
    h("hmac", "fx_hmac", 2, 4, hmac),
    h("randomtext", "fx_randomtext", 1, 2, random_text),
    h("totp", "fx_totp", 1, 4, totp),
];

/// The digests a formula names: in lower case, `-` left out (`SHA-512` is `sha512`).
const HOWS: &str = "sha256, sha1, sha384, sha512 or md5";

fn how_of(value: &Value, default: &str) -> String {
    let named = joinable(value).trim().to_lowercase().replace(['-', '_'], "");
    if named.is_empty() {
        default.to_owned()
    } else {
        named
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
}

/// The bytes written as `encoding` says: `hex` (the default) or `base64`.
fn written(bytes: &[u8], encoding: &Value) -> Result<Value, String> {
    match how_of(encoding, "hex").as_str() {
        "hex" => text_of(hex(bytes)),
        "base64" => text_of(base64(bytes)),
        other => Err(format!("{other} is not an encoding: hex or base64")),
    }
}

fn digest(how: &str, bytes: &[u8]) -> Result<Vec<u8>, String> {
    Ok(match how {
        "sha256" => Sha256::digest(bytes).to_vec(),
        "sha1" => Sha1::digest(bytes).to_vec(),
        "sha384" => Sha384::digest(bytes).to_vec(),
        "sha512" => Sha512::digest(bytes).to_vec(),
        "md5" => Md5::digest(bytes).to_vec(),
        other => return Err(format!("{other} is not a digest: {HOWS}")),
    })
}

fn digest_text(args: &[Value], how: &str, encoding: &str) -> Result<Value, String> {
    if arg(args, 0).is_null() {
        return Ok(Value::Null);
    }
    written(
        &digest(how, joinable(arg(args, 0)).as_bytes())?,
        &Value::text(encoding),
    )
}

/// `Hash(text, how?, encoding?)`: the text's digest - SHA-256 unless `how` says - in hex, or in Base64.
fn hash(args: &[Value]) -> Result<Value, String> {
    if arg(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let how = how_of(arg(args, 1), "sha256");
    written(&digest(&how, joinable(arg(args, 0)).as_bytes())?, arg(args, 2))
}

fn mac<D>(key: &[u8], text: &[u8]) -> Result<Vec<u8>, String>
where
    D: Digest + hmac::digest::common::BlockSizeUser,
{
    let mut signer = SimpleHmac::<D>::new_from_slice(key).map_err(|_| "this key cannot sign".to_owned())?;
    signer.update(text);
    Ok(signer.finalize().into_bytes().to_vec())
}

/// `Hmac(text, key, how?, encoding?)`: the text signed with the key (RFC 2104) - with SHA-256 unless `how` says - in
/// hex, or in Base64.
fn hmac(args: &[Value]) -> Result<Value, String> {
    if arg(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let (text, key) = (joinable(arg(args, 0)), joinable(arg(args, 1)));
    let (text, key) = (text.as_bytes(), key.as_bytes());
    let signed = match how_of(arg(args, 2), "sha256").as_str() {
        "sha256" => mac::<Sha256>(key, text)?,
        "sha1" => mac::<Sha1>(key, text)?,
        "sha384" => mac::<Sha384>(key, text)?,
        "sha512" => mac::<Sha512>(key, text)?,
        "md5" => mac::<Md5>(key, text)?,
        other => return Err(format!("{other} is not a digest: {HOWS}")),
    };
    written(&signed, arg(args, 3))
}

/// The longest random text.
const MOST_RANDOM: usize = 1024;

/// `RandomText(length, kind?)`: characters chosen by chance, from the operating system's randomness: `alphanumeric`
/// (letters and digits, the default), `letters`, `digits`, `hex` or `password` (letters, digits and signs).
fn random_text(args: &[Value]) -> Result<Value, String> {
    let length = whole(arg(args, 0), "a random text's length")?;
    if !(1..=MOST_RANDOM).contains(&length) {
        return Err(format!("a random text is 1 to {MOST_RANDOM} characters"));
    }
    let alphabet: &[u8] = match how_of(arg(args, 1), "alphanumeric").as_str() {
        "alphanumeric" => b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",
        "letters" => b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz",
        "digits" => b"0123456789",
        "hex" => b"0123456789abcdef",
        "password" => b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!#$%&*+-=?@^_~",
        other => {
            return Err(format!(
                "{other} is not a kind of random text: alphanumeric, letters, digits, hex or password"
            ));
        }
    };
    // A byte is taken only when it falls below the largest multiple of the alphabet's size: no character is likelier.
    let size = alphabet.len();
    let fair = 256 - 256 % size;
    let mut out = String::with_capacity(length);
    let mut pool = [0_u8; 64];
    while out.len() < length {
        getrandom::fill(&mut pool).map_err(|e| format!("no random text could be made: {e}"))?;
        for b in pool.iter().map(|b| usize::from(*b)).filter(|b| *b < fair) {
            if out.len() == length {
                break;
            }
            out.push(char::from(alphabet.get(b % size).copied().unwrap_or(b'A')));
        }
    }
    text_of(out)
}

/// Base32 (RFC 4648) as an authenticator's secret is written: either case, spaces and `=` left out. Also what the
/// studio's two-factor sign-in reads a secret with.
pub fn base32(text: &str) -> Result<Vec<u8>, String> {
    let (mut out, mut buffer, mut bits) = (Vec::new(), 0_u32, 0_u32);
    for c in text
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '=' && *c != '-')
    {
        let value = match c.to_ascii_uppercase() {
            l @ 'A'..='Z' => u32::from(l) - u32::from('A'),
            d @ '2'..='7' => u32::from(d) - u32::from('2') + 26,
            _ => return Err("the secret is not Base32 (letters A to Z and digits 2 to 7)".to_owned()),
        };
        buffer = (buffer << 5) | value;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push(u8::try_from((buffer >> bits) & 0xff).unwrap_or(0));
        }
        buffer &= (1 << bits) - 1;
    }
    if out.is_empty() || out.len() > 128 {
        return Err("the secret is 1 to 128 bytes of Base32".to_owned());
    }
    Ok(out)
}

/// `Totp(secret, digits?, period?, at?)`: the code an authenticator app shows for a Base32 secret (RFC 6238, SHA-1):
/// 6 digits unless said (6 to 8), a new one each 30 seconds unless said (1 to 300), for now or the time `at`.
fn totp(args: &[Value]) -> Result<Value, String> {
    if arg(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let secret = base32(&joinable(arg(args, 0)))?;
    let digits = match arg(args, 1) {
        Value::Null => 6,
        v => whole(v, "a code's digits")?,
    };
    if !(6..=8).contains(&digits) {
        return Err("a code has 6 to 8 digits".to_owned());
    }
    let period = match arg(args, 2) {
        Value::Null => 30,
        v => whole(v, "a code's period, in seconds")?,
    };
    if !(1..=300).contains(&period) {
        return Err("a code lasts 1 to 300 seconds".to_owned());
    }
    let at = match arg(args, 3) {
        Value::Null => Utc::now().timestamp(),
        Value::Number(_) => needs_number(arg(args, 3))?
            .trunc()
            .to_i64()
            .ok_or("the time is out of range")?,
        other => time_of(other)?.ok_or("a time to make the code for")?.timestamp(),
    };
    let step =
        u64::try_from(at).map_err(|_| "a time after 1970".to_owned())? / u64::try_from(period).unwrap_or(30);
    text_of(authenticator_code(
        &secret,
        step,
        u32::try_from(digits).unwrap_or(6),
    )?)
}

/// The code an authenticator app shows for `secret` in time step `step` (RFC 4226 over RFC 6238's steps, SHA-1),
/// `digits` long (6 to 8): text, as its leading zeros are part of it. `Totp` in formulas and the studio's two-factor
/// sign-in both make their codes here.
pub fn authenticator_code(secret: &[u8], step: u64, digits: u32) -> Result<String, String> {
    if !(6..=8).contains(&digits) {
        return Err("a code has 6 to 8 digits".to_owned());
    }
    let signed = mac::<Sha1>(secret, &step.to_be_bytes())?;
    let offset = usize::from(signed.last().copied().unwrap_or(0) & 0x0f);
    let part = signed
        .get(offset..offset + 4)
        .and_then(|b| <[u8; 4]>::try_from(b).ok())
        .ok_or("the code could not be made")?;
    let number = u32::from_be_bytes(part) & 0x7fff_ffff;
    let modulus = 10_u32.pow(digits);
    let width = usize::try_from(digits).unwrap_or(6);
    Ok(format!("{:0width$}", number % modulus))
}
