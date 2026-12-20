// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Where a backup goes: a folder, a file, an S3 bucket or an SFTP server - and the newest few kept there.

use std::path::{Path, PathBuf};

use super::make::is_backup_name;

/// A place a backup is written to, or read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Dest {
    /// A folder: each backup a file in it, named by its time.
    Folder(PathBuf),
    /// One file, written over each time.
    File(PathBuf),
    /// `s3://bucket/prefix`
    S3 { bucket: String, prefix: String },
    /// `sftp://user@host:port/folder`
    Sftp {
        user: String,
        host: String,
        port: u16,
        folder: String,
    },
}

impl Dest {
    /// A place as it is written: `s3://bucket/prefix`, `sftp://user@host[:port]/folder`, a file ending `.tar.gz`, or
    /// a folder.
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        if let Some(rest) = text.strip_prefix("s3://") {
            let (bucket, prefix) = rest.split_once('/').unwrap_or((rest, ""));
            if bucket.is_empty() {
                return Err("s3://<bucket>/<prefix>: the bucket".to_owned());
            }
            return Ok(Self::S3 {
                bucket: bucket.to_owned(),
                prefix: prefix.trim_matches('/').to_owned(),
            });
        }
        if let Some(rest) = text.strip_prefix("sftp://") {
            let (place, folder) = rest.split_once('/').unwrap_or((rest, ""));
            let (user, host) = place
                .rsplit_once('@')
                .ok_or("sftp://<user>@<host>[:<port>]/<folder>: the user")?;
            let (host, port) = match host.rsplit_once(':') {
                Some((h, p)) if !h.ends_with(']') || h.starts_with('[') => (
                    h,
                    p.parse::<u16>()
                        .map_err(|_| format!("sftp://: {p:?} is not a port"))?,
                ),
                _ => (host, 22),
            };
            if user.is_empty() || host.is_empty() {
                return Err("sftp://<user>@<host>[:<port>]/<folder>".to_owned());
            }
            return Ok(Self::Sftp {
                user: user.to_owned(),
                host: host.trim_matches(['[', ']']).to_owned(),
                port,
                folder: folder.trim_end_matches('/').to_owned(),
            });
        }
        if text.contains("://") {
            return Err(format!(
                "{text}: a folder, a file ending .tar.gz, s3://bucket/prefix or sftp://user@host/folder"
            ));
        }
        if text.is_empty() {
            return Err("where: a folder, a file, s3:// or sftp://".to_owned());
        }
        let path = std::path::absolute(text).map_err(|e| format!("{text}: {e}"))?;
        Ok(if text.ends_with(".tar.gz") || text.ends_with(".tgz") {
            Self::File(path)
        } else {
            Self::Folder(path)
        })
    }

    /// The place in words, with no secret in it.
    pub(crate) fn said(&self) -> String {
        match self {
            Self::Folder(p) | Self::File(p) => p.display().to_string(),
            Self::S3 { bucket, prefix } if prefix.is_empty() => format!("s3://{bucket}"),
            Self::S3 { bucket, prefix } => format!("s3://{bucket}/{prefix}"),
            Self::Sftp {
                user,
                host,
                port,
                folder,
            } => format!("sftp://{user}@{host}:{port}/{folder}"),
        }
    }
}

/// The secrets of a place off the machine, from a file of `NAME=value` lines only its owner may read.
#[cfg(feature = "studio")]
fn fields(dest: &Dest, secrets: Option<&Path>) -> Result<std::collections::BTreeMap<String, String>, String> {
    let mut out: std::collections::BTreeMap<String, String> = match secrets {
        Some(file) => crate::secrets_file::read(file)?
            .into_iter()
            .map(|(k, v)| (k.to_ascii_lowercase(), v))
            .collect(),
        None => std::collections::BTreeMap::new(),
    };
    match dest {
        Dest::S3 { bucket, prefix } => {
            out.insert("bucket".to_owned(), bucket.clone());
            out.insert("prefix".to_owned(), prefix.clone());
            for need in ["access_key", "secret_key"] {
                if !out.contains_key(need) {
                    return Err(format!(
                        "{}: S3 needs {need} (and region, and endpoint for a store other than AWS) in --secrets-file",
                        dest.said()
                    ));
                }
            }
        }
        Dest::Sftp {
            user,
            host,
            port,
            folder,
        } => {
            out.insert("username".to_owned(), user.clone());
            out.insert("host".to_owned(), host.clone());
            out.insert("port".to_owned(), port.to_string());
            out.insert("folder".to_owned(), format!("/{folder}"));
            if !out.contains_key("password") && !out.contains_key("private_key") {
                return Err(format!(
                    "{}: SFTP needs password or private_key, and host_key, in --secrets-file",
                    dest.said()
                ));
            }
        }
        Dest::Folder(_) | Dest::File(_) => {}
    }
    Ok(out)
}

#[cfg(feature = "studio")]
fn off_site(
    dest: &Dest,
    secrets: Option<&Path>,
) -> Result<openduct_flow::storage::off_site::OffSite, String> {
    use openduct_flow::storage::off_site::{Kind, OffSite};
    let kind = match dest {
        Dest::S3 { .. } => Kind::S3,
        _ => Kind::Sftp,
    };
    OffSite::new(kind, fields(dest, secrets)?)
}

#[cfg(not(feature = "studio"))]
fn no_remote(dest: &Dest) -> String {
    format!(
        "{}: this build of OpenDuct writes backups to folders and files only",
        dest.said()
    )
}

/// Copies a file whole: beside its place first, then renamed into it.
fn copy_whole(from: &Path, to: &Path) -> Result<(), String> {
    let dir = to.parent().ok_or("no folder")?;
    // A folder made for backups is this account's alone: they hold the accounts' password hashes.
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
        .create(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    let name = to
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let part = dir.join(format!(".{name}.part"));
    let _ = std::fs::remove_file(&part);
    if std::fs::rename(from, &part).is_err() {
        std::fs::copy(from, &part).map_err(|e| format!("{}: {e}", part.display()))?;
        std::fs::File::open(&part)
            .and_then(|f| f.sync_all())
            .map_err(|e| format!("{}: {e}", part.display()))?;
    }
    std::fs::rename(&part, to).map_err(|e| {
        let _ = std::fs::remove_file(&part);
        format!("{}: {e}", to.display())
    })
}

/// What is kept at a place: backups, or restore drills' reports of one kind - each kept, and deleted, apart from the
/// other, and nothing else there ever touched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kept {
    Backups,
    /// Reports whose names end so: `.json` or `.txt`.
    #[cfg(feature = "studio")]
    Reports(&'static str),
}

impl Kept {
    fn ours(self, name: &str) -> bool {
        match self {
            Self::Backups => is_backup_name(name),
            #[cfg(feature = "studio")]
            Self::Reports(ext) => super::report::is_report_name(name, ext),
        }
    }
}

/// `name` numbered `n`, when one of that name is there already: before its extension.
fn numbered(name: &str, n: usize) -> String {
    if let Some(stem) = name.strip_suffix(".tar.gz") {
        return format!("{stem}-{n}.tar.gz");
    }
    match name.rsplit_once('.') {
        Some((stem, ext)) => format!("{stem}-{n}.{ext}"),
        None => format!("{name}-{n}"),
    }
}

/// The backups at a place: each name and size, oldest first.
pub(crate) async fn list(dest: &Dest, secrets: Option<&Path>) -> Result<Vec<(String, u64)>, String> {
    list_of(dest, secrets, Kept::Backups).await
}

/// What is kept at a place, of the kind `kept`: each name and size, oldest first.
pub(crate) async fn list_of(
    dest: &Dest,
    secrets: Option<&Path>,
    kept: Kept,
) -> Result<Vec<(String, u64)>, String> {
    let mut out: Vec<(String, u64)> = match dest {
        Dest::Folder(dir) => match std::fs::read_dir(dir) {
            Ok(entries) => entries
                .flatten()
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    let size = e.metadata().ok().filter(std::fs::Metadata::is_file)?.len();
                    Some((name, size))
                })
                .collect(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(format!("{}: {e}", dir.display())),
        },
        Dest::File(path) => std::fs::metadata(path)
            .map(|m| vec![(path.display().to_string(), m.len())])
            .unwrap_or_default(),
        #[cfg(feature = "studio")]
        _ => off_site(dest, secrets)?.list().await?,
        #[cfg(not(feature = "studio"))]
        _ => return Err(no_remote(dest)),
    };
    let _ = secrets;
    out.retain(|(name, _)| matches!(dest, Dest::File(_)) || kept.ours(name));
    out.sort();
    Ok(out)
}

/// Puts the checked archive `archive` (`name`) at the place; with `keep`, the oldest backups beyond the newest `keep`
/// there are deleted after. Where it went, and what was deleted.
pub(crate) async fn deliver(
    archive: &Path,
    name: &str,
    dest: &Dest,
    secrets: Option<&Path>,
    keep: Option<usize>,
) -> Result<(String, Vec<String>), String> {
    deliver_kept(archive, name, dest, secrets, keep, Kept::Backups).await
}

/// [`deliver`], for what is kept of the kind `kept`.
pub(crate) async fn deliver_kept(
    archive: &Path,
    name: &str,
    dest: &Dest,
    secrets: Option<&Path>,
    keep: Option<usize>,
    kept: Kept,
) -> Result<(String, Vec<String>), String> {
    let at = match dest {
        Dest::Folder(dir) => {
            let mut to = dir.join(name);
            let mut n = 2;
            while to.exists() {
                to = dir.join(numbered(name, n));
                n += 1;
            }
            copy_whole(archive, &to)?;
            to.display().to_string()
        }
        Dest::File(path) => {
            copy_whole(archive, path)?;
            path.display().to_string()
        }
        #[cfg(feature = "studio")]
        _ => {
            off_site(dest, secrets)?.put(archive, name).await?;
            format!("{}/{name}", dest.said().trim_end_matches('/'))
        }
        #[cfg(not(feature = "studio"))]
        _ => return Err(no_remote(dest)),
    };
    let mut removed = Vec::new();
    if let Some(keep) = keep.filter(|_| !matches!(dest, Dest::File(_))) {
        let all = list_of(dest, secrets, kept).await?;
        let extra = all.len().saturating_sub(keep.max(1));
        for (old, _) in all.into_iter().take(extra) {
            match dest {
                Dest::Folder(dir) => {
                    std::fs::remove_file(dir.join(&old)).map_err(|e| format!("{old}: {e}"))?
                }
                #[cfg(feature = "studio")]
                _ => off_site(dest, secrets)?.delete(&old).await?,
                #[cfg(not(feature = "studio"))]
                _ => {}
            }
            removed.push(old);
        }
    }
    Ok((at, removed))
}

/// Fetches the backup `name` from a place off the machine into the new file `local`.
pub(crate) async fn fetch(
    dest: &Dest,
    name: &str,
    secrets: Option<&Path>,
    local: &Path,
) -> Result<u64, String> {
    #[cfg(feature = "studio")]
    {
        off_site(dest, secrets)?.get(name, local).await
    }
    #[cfg(not(feature = "studio"))]
    {
        let _ = (name, secrets, local);
        Err(no_remote(dest))
    }
}
