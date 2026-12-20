// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A place away from the machine that whole files are kept in - an S3 bucket (or a store that speaks S3) or a folder
//! on an SFTP server - reached as the storage steps reach them: what `openduct backup` writes its archives to.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use super::paths::Rel;
use super::{Places, s3, sftp};
use crate::{Credential, Effects, Live, Secrets};

/// The size of each part an S3 upload is sent in, and each range read back.
pub const PART_BYTES: usize = 8 * 1024 * 1024;

/// Which kind of place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    S3,
    Sftp,
}

/// An SFTP server's key seen when none was given: kept to be told, never trusted.
#[derive(Debug, Default)]
struct Seen(Mutex<Option<String>>);

impl Secrets for Seen {
    fn get(&self, _name: &str) -> Option<Credential> {
        None
    }

    fn keep<'a>(&'a self, _name: &'a str, fields: BTreeMap<String, String>) -> crate::effects::Pending<'a> {
        if let Ok(mut seen) = self.0.lock() {
            *seen = fields.get("host_key").cloned();
        }
        Box::pin(async { Err("not trusted".to_owned()) })
    }
}

/// A place off the machine, and how to reach it.
pub struct OffSite {
    kind: Kind,
    credential: Credential,
    effects: Live,
    seen: Arc<Seen>,
    part: usize,
}

impl std::fmt::Debug for OffSite {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OffSite")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

impl OffSite {
    /// `fields` as a storage credential of the kind holds them: S3's `bucket`, `prefix`, `access_key`,
    /// `secret_key`, `region`, `endpoint`, `path_style`, `session_token`; SFTP's `host`, `port`, `username`,
    /// `password` or `private_key`, `host_key` (required here: a backup never trusts a key it has not been told),
    /// `folder`. Servers on this machine's own network may be reached: a backup goes where it is told.
    pub fn new(kind: Kind, fields: BTreeMap<String, String>) -> Result<Self, String> {
        let seen = Arc::new(Seen::default());
        let effects = Live::new("", true)?.with_secrets(Arc::clone(&seen) as Arc<dyn Secrets>);
        Ok(Self {
            kind,
            credential: Credential {
                kind: match kind {
                    Kind::S3 => "s3".to_owned(),
                    Kind::Sftp => "sftp".to_owned(),
                },
                fields,
            },
            effects,
            seen,
            part: PART_BYTES,
        })
    }

    /// The size of the parts S3 is sent in (at least 5 MiB, S3's least).
    #[must_use]
    pub fn with_part_bytes(mut self, bytes: usize) -> Self {
        self.part = bytes.max(5 * 1024 * 1024);
        self
    }

    fn rel(name: &str) -> Result<Rel, String> {
        Rel::parse(name, false)
    }

    fn s3(&self) -> Result<s3::Session<'_>, String> {
        s3::Session::new(&self.effects as &dyn Effects, &self.credential, None)
    }

    async fn sftp(&self) -> Result<sftp::Session, String> {
        let places = Places {
            allow_private: true,
            ..Places::default()
        };
        if self
            .credential
            .fields
            .get("host_key")
            .is_none_or(|k| k.trim().is_empty())
        {
            let tried = sftp::Session::open(&self.effects, "backup", &self.credential, &places).await;
            let seen = self.seen.0.lock().ok().and_then(|s| s.clone());
            return Err(match (tried, seen) {
                (_, Some(key)) => format!(
                    "the server's host key was not given: add host_key={key} once it is checked to be the server's \
                     (on the server: ssh-keygen -lf of its host key)"
                ),
                (Err(e), None) => e,
                (Ok(_), None) => "host_key: the server's host key".to_owned(),
            });
        }
        sftp::Session::open(&self.effects, "backup", &self.credential, &places).await
    }

    /// Writes the file `local` as `name`.
    pub async fn put(&self, local: &Path, name: &str) -> Result<(), String> {
        let rel = Self::rel(name)?;
        match self.kind {
            Kind::S3 => {
                let s = self.s3()?;
                s.put_file(&rel.under(&s.base), local, self.part).await
            }
            Kind::Sftp => {
                let mut s = self.sftp().await?;
                let at = rel.under(&s.base);
                let done = s.put_file(&at, local).await;
                s.close().await;
                done
            }
        }
    }

    /// Reads `name` into the new file `local`: its size.
    pub async fn get(&self, name: &str, local: &Path) -> Result<u64, String> {
        let rel = Self::rel(name)?;
        match self.kind {
            Kind::S3 => {
                let s = self.s3()?;
                s.get_file(&rel.under(&s.base), local, self.part).await
            }
            Kind::Sftp => {
                let mut s = self.sftp().await?;
                let at = rel.under(&s.base);
                let done = s.get_file(&at, local).await;
                s.close().await;
                done
            }
        }
    }

    /// The files at the top of the place: each name and size.
    pub async fn list(&self) -> Result<Vec<(String, u64)>, String> {
        let listed = match self.kind {
            Kind::S3 => {
                let s = self.s3()?;
                s.list(&s.base.clone(), false, super::MOST_LIST_ITEMS).await?.0
            }
            Kind::Sftp => {
                let mut s = self.sftp().await?;
                let base = s.base.clone();
                let done = s.list(&base, 0, super::MOST_LIST_ITEMS).await;
                s.close().await;
                done?.0
            }
        };
        Ok(listed
            .into_iter()
            .filter(|l| !l.folder)
            .filter_map(|l| l.rel.name().map(|n| (n.to_owned(), l.size)))
            .collect())
    }

    /// Deletes `name`.
    pub async fn delete(&self, name: &str) -> Result<(), String> {
        let rel = Self::rel(name)?;
        match self.kind {
            Kind::S3 => {
                let s = self.s3()?;
                s.delete(&rel.under(&s.base)).await.map(|_| ())
            }
            Kind::Sftp => {
                let mut s = self.sftp().await?;
                let at = rel.under(&s.base);
                let done = s.delete(&at).await.map(|_| ());
                s.close().await;
                done
            }
        }
    }
}
