// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The studio's key from a file (`--studio-key-file`), instead of keys kept in the data directory: the key credentials
//! are sealed with, and - derived from it - the one sessions are signed with. A copy of the data directory (a backup,
//! a disk's snapshot) then holds credentials no one can open without the file, kept elsewhere.
//!
//! The file is never made: it holds 32 random bytes, as they are or written as base64 or hex
//! (`openssl rand -base64 32`). The key that sealed the credentials of a studio that ran without the flag
//! (`<data>/studio/credentials.key`) may be the file, so they keep opening.
//!
//! Started with a file, the studio keeps a check beside the credentials - a value sealed with the key - and from then
//! on starts only with the key that opens it, and refuses to start without a file at all. A wrong or missing key is
//! said in plain words before anything is served: credentials are never sealed again under a new key unnoticed.

use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use ring::hkdf::{HKDF_SHA256, Salt};

use crate::credentials::{INSTALL, Vault};
use crate::model::{CredentialRecord, Model, PRODUCTION, SCHEMA, credential_key, now};

/// The check's name, beside the installation's own registrations with vendors.
const CHECK: &str = "__studio-key";
/// What the check is, as its kind.
const KIND: &str = "studio-key-file";

/// The key in `file`: 32 bytes, as they are, or as base64 or hex text.
pub(crate) fn read(file: &Path) -> Result<[u8; 32], String> {
    let shown = file.display();
    let bytes = std::fs::read(file).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => format!(
            "--studio-key-file {shown}: there is no such file. It holds the key credentials are sealed with: made \
             once (openssl rand -base64 32 > {shown}), kept outside the data directory, and never made by OpenDuct"
        ),
        _ => format!("--studio-key-file {shown}: cannot read it ({e})"),
    })?;
    if let Ok(raw) = <[u8; 32]>::try_from(bytes.as_slice()) {
        return Ok(raw);
    }
    let text = std::str::from_utf8(&bytes).unwrap_or_default().trim();
    let decoded = if text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit()) {
        (0..32)
            .map(|i| {
                text.get(i * 2..i * 2 + 2)
                    .and_then(|h| u8::from_str_radix(h, 16).ok())
            })
            .collect::<Option<Vec<u8>>>()
    } else {
        [STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD]
            .iter()
            .find_map(|engine| engine.decode(text).ok())
    };
    decoded
        .and_then(|key| <[u8; 32]>::try_from(key.as_slice()).ok())
        .ok_or_else(|| {
            format!(
                "--studio-key-file {shown}: not a key. It holds 32 random bytes, as base64 (openssl rand -base64 32) \
                 or hex (openssl rand -hex 32)"
            )
        })
}

/// The key sessions are signed with, derived from the file's (HKDF-SHA256): never the same as the credentials' own.
pub(crate) fn session_key(key: &[u8; 32]) -> Result<Vec<u8>, String> {
    let mut out = [0u8; 32];
    Salt::new(HKDF_SHA256, b"openduct studio key file")
        .extract(key)
        .expand(&[b"signing sessions"], HKDF_SHA256)
        .and_then(|okm| okm.fill(&mut out))
        .map_err(|_| "cannot derive the session key from the studio key".to_owned())?;
    Ok(out.to_vec())
}

/// Checked before the studio serves anything: with a key file, that it is the key the credentials kept here were
/// sealed with (the check made the first time); without one, that the installation was never set up with one.
pub(crate) async fn check(model: &Model, vault: &Vault, file: Option<&Path>) -> Result<(), String> {
    model.credentials.refresh().await?;
    let key = credential_key(INSTALL, PRODUCTION, CHECK);
    let made = model.credentials.get(&key).await.filter(|r| r.deleted.is_none());
    match (file, made) {
        (None, None) => Ok(()),
        (None, Some(_)) => Err(
            "this installation's credentials are sealed with a key kept in a file: start it with --studio-key-file \
             (or OPENDUCT_STUDIO_KEY_FILE) naming that file. Nothing was changed"
                .to_owned(),
        ),
        (Some(file), Some(check)) => match vault.open(&key, &check.sealed) {
            Some(_) => Ok(()),
            None => Err(format!(
                "--studio-key-file {}: not the key this installation's credentials are sealed with. Give the file it \
                 was first started with. Nothing was changed",
                file.display()
            )),
        },
        (Some(file), None) => {
            // The first start with a file: credentials kept before must open with it.
            let kept: Vec<(String, CredentialRecord)> = model
                .credentials
                .all()
                .await
                .into_iter()
                .filter(|(_, r)| r.deleted.is_none())
                .collect();
            if !kept.is_empty() && !kept.iter().any(|(k, r)| vault.open(k, &r.sealed).is_some()) {
                return Err(format!(
                    "--studio-key-file {}: the credentials kept here were sealed with another key (without the flag, \
                     the one in the data directory, studio/credentials.key): put that key in the file to keep them. \
                     Nothing was changed",
                    file.display()
                ));
            }
            let record = CredentialRecord {
                schema: SCHEMA,
                workspace: INSTALL.to_owned(),
                environment: PRODUCTION.to_owned(),
                name: CHECK.to_owned(),
                kind: KIND.to_owned(),
                fields: Vec::new(),
                sealed: vault.seal(&key, &std::collections::BTreeMap::new())?,
                updated: now(),
                by: "installation".to_owned(),
                deleted: None,
                created: Some(now()),
                changed: None,
                first_seen: None,
                production: false,
                owner: None,
                people: Vec::new(),
                workspaces: Vec::new(),
            };
            model.credentials.put(&key, &record).await?;
            tracing::info!(file = %file.display(), "credentials are sealed with the key from the studio key file");
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn file(bytes: &[u8]) -> tempfile::NamedTempFile {
        let f = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(f.path(), bytes).unwrap();
        f
    }

    #[test]
    fn a_key_is_read_as_bytes_base64_or_hex() {
        let key: [u8; 32] = std::array::from_fn(|i| u8::try_from(i * 7 % 256).unwrap());
        assert_eq!(read(file(&key).path()).unwrap(), key);
        let b64 = format!("{}\n", STANDARD.encode(key));
        assert_eq!(read(file(b64.as_bytes()).path()).unwrap(), key);
        assert_eq!(
            read(file(URL_SAFE_NO_PAD.encode(key).as_bytes()).path()).unwrap(),
            key
        );
        let hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(read(file(hex.as_bytes()).path()).unwrap(), key);
    }

    #[test]
    fn what_is_not_a_key_and_a_missing_file_are_said() {
        let short = read(file(b"too short").path()).unwrap_err();
        assert!(
            short.contains("not a key") && short.contains("openssl rand"),
            "{short}"
        );
        let long = read(file(STANDARD.encode([1u8; 48]).as_bytes()).path()).unwrap_err();
        assert!(long.contains("not a key"), "{long}");
        let dir = tempfile::tempdir().unwrap();
        let missing = read(&dir.path().join("studio.key")).unwrap_err();
        assert!(
            missing.contains("no such file") && missing.contains("never made by OpenDuct"),
            "{missing}"
        );
        assert!(!dir.path().join("studio.key").exists(), "never made");
    }

    #[test]
    fn the_session_key_is_derived_and_differs_from_the_credentials_key() {
        let key = [9u8; 32];
        let session = session_key(&key).unwrap();
        assert_eq!(session.len(), 32);
        assert_ne!(session, key.to_vec());
        assert_eq!(session, session_key(&key).unwrap(), "the same each start");
        assert_ne!(session, session_key(&[8u8; 32]).unwrap());
    }
}
