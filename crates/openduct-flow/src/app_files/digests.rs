// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A delivery's signature that is no HMAC of SHA's: HMAC with MD5 (RFC 2104 over RFC 1321; Patreon signs so), and a
//! plain SHA-1 or SHA-256 digest of what is signed, the secret among it (Cloudinary's: the body, the time and the
//! API secret, run together). One of the signatures the delivery carries must be it.

use md5::{Digest, Md5};

use super::hook::{Refused, refused, same};
use super::triggers::Algorithm;

/// MD5's block, in bytes.
const BLOCK: usize = 64;

/// HMAC-MD5 of `message` with `key`, as RFC 2104 makes it.
fn hmac_md5(key: &[u8], message: &[u8]) -> Vec<u8> {
    // The key, hashed first when it is longer than a block, then filled out with zeros.
    let hashed;
    let key = if key.len() > BLOCK {
        hashed = Md5::digest(key);
        hashed.as_slice()
    } else {
        key
    };
    let mut block = [0u8; BLOCK];
    for (b, k) in block.iter_mut().zip(key) {
        *b = *k;
    }
    let pad = |byte: u8| block.iter().map(|b| b ^ byte).collect::<Vec<u8>>();
    let mut inner = Md5::new();
    inner.update(pad(0x36));
    inner.update(message);
    let mut outer = Md5::new();
    outer.update(pad(0x5c));
    outer.update(inner.finalize());
    outer.finalize().to_vec()
}

/// Checks the signatures `given` (decoded) against `message`: an HMAC-MD5 made with `key`, or a digest of the message
/// itself, which holds the secret.
pub(super) fn check(
    algorithm: Algorithm,
    key: &[u8],
    message: &[u8],
    given: &[Vec<u8>],
) -> Result<(), Refused> {
    let expected = match algorithm {
        Algorithm::HmacMd5 => hmac_md5(key, message),
        Algorithm::Sha1 => ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, message)
            .as_ref()
            .to_vec(),
        _ => ring::digest::digest(&ring::digest::SHA256, message)
            .as_ref()
            .to_vec(),
    };
    if given.iter().any(|g| same(g, &expected)) {
        Ok(())
    } else {
        Err(refused(
            401,
            "the delivery's signature does not match: it was not sent by the app, or the secret is another",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn hmac_md5_is_rfc_2202_s() {
        // RFC 2202, section 2: test cases 1, 2 and 6 (a key longer than a block).
        assert_eq!(
            hex(&hmac_md5(&[0x0b; 16], b"Hi There")),
            "9294727a3638bb1c13f48ef8158bfc9d"
        );
        assert_eq!(
            hex(&hmac_md5(b"Jefe", b"what do ya want for nothing?")),
            "750c783e6ab0b503eaa86e310a5db738"
        );
        assert_eq!(
            hex(&hmac_md5(
                &[0xaa; 80],
                b"Test Using Larger Than Block-Size Key - Hash Key First"
            )),
            "6b1ab7fe4bd7bf8f0b62e6ce61b9d0cd"
        );
    }
}
