// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use std::path::PathBuf;

use super::archive::{self, Writer};
use super::iso;
use super::make::{self, MANIFEST, fingerprint, read_key};
use super::place::{self, Dest};
use super::serving::parse_every;

#[test]
fn times_are_said_in_utc() {
    assert_eq!(iso(0), "1970-01-01T00:00:00Z");
    assert_eq!(iso(1_709_164_800_000), "2024-02-29T00:00:00Z");
    assert_eq!(iso(1_797_197_701_999), "2026-12-13T21:35:01Z");
    assert_eq!(make::stamp(1_797_197_701_000), "20261213-213501Z");
    assert!(make::is_backup_name("openduct-backup-20261213-213501Z.tar.gz"));
    assert!(!make::is_backup_name("notes.tar.gz"));
    assert!(!make::is_backup_name("../openduct-backup-x.tar.gz"));
}

fn packed(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = Writer::new(Vec::new());
    for (path, bytes) in files {
        w.add_bytes(path, bytes).unwrap();
    }
    w.finish().unwrap()
}

fn unpacked(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut out = Vec::new();
    archive::read(bytes, |path, _, r| {
        let mut body = Vec::new();
        r.read_to_end(&mut body).map_err(|e| e.to_string())?;
        out.push((path.to_owned(), body));
        Ok(())
    })?;
    Ok(out)
}

#[test]
fn an_archive_reads_back_as_written_long_paths_and_all() {
    let long = format!("data/topics/{}/0/00000000000000000000.log", "t".repeat(140));
    let longer = format!("files/{}x.csv", "deep/".repeat(80));
    let big = vec![7u8; 700_000];
    let bytes = packed(&[
        ("README.txt", b"hello"),
        (&long, b"one"),
        (&longer, &big),
        ("empty", b""),
    ]);
    let back = unpacked(&bytes).unwrap();
    let paths: Vec<&str> = back.iter().map(|(p, _)| p.as_str()).collect();
    assert_eq!(paths, ["README.txt", long.as_str(), longer.as_str(), "empty"]);
    assert_eq!(back[2].1, big);
    // What tar itself reads, too: the system's tar lists the same files.
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.tar.gz");
    std::fs::write(&file, &bytes).unwrap();
    if let Ok(out) = std::process::Command::new("tar").arg("-tzf").arg(&file).output() {
        let listed = String::from_utf8_lossy(&out.stdout);
        assert!(listed.contains(&longer), "{listed}");
    }
}

#[test]
fn a_damaged_or_cut_archive_and_one_that_would_leave_its_folder_are_refused() {
    let bytes = packed(&[("a", &vec![1u8; 100_000]), ("b", b"two")]);
    // Cut short.
    assert!(
        unpacked(&bytes[..bytes.len() / 2])
            .unwrap_err()
            .contains("damaged")
    );
    // A byte changed in the middle: gzip's own check, or the tar header's, finds it.
    let mut changed = bytes.clone();
    let at = changed.len() / 2;
    changed[at] ^= 0x55;
    assert!(unpacked(&changed).is_err());
    // A path out of the folder, written by another tool.
    let mut header = [0u8; 512];
    header[..10].copy_from_slice(b"../evil.sh");
    header[100..108].copy_from_slice(b"0000644\0");
    header[124..136].copy_from_slice(b"00000000000\0");
    header[156] = b'0';
    header[257..263].copy_from_slice(b"ustar\0");
    header[148..156].copy_from_slice(b"        ");
    let sum: u32 = header.iter().map(|b| u32::from(*b)).sum();
    header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    let mut raw = header.to_vec();
    raw.extend([0u8; 1024]);
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    std::io::Write::write_all(&mut gz, &raw).unwrap();
    let evil = gz.finish().unwrap();
    assert!(unpacked(&evil).unwrap_err().contains("leave the folder"));
    // A link is not a file.
    for bad in ["/etc/passwd", "a/../../b", "c:/x", "a\\b", ""] {
        assert!(!archive::path_ok(bad), "{bad}");
    }
}

/// A backup's archive as `make` writes one, from files given.
fn backup_of(files: &[(&str, &[u8])], tamper: impl Fn(&mut serde_json::Value)) -> Vec<u8> {
    let mut w = Writer::new(Vec::new());
    for (path, bytes) in files {
        w.add_bytes(path, bytes).unwrap();
    }
    let listed: Vec<serde_json::Value> = w
        .entries
        .iter()
        .map(|e| serde_json::json!({ "path": e.path, "size": e.size, "sha256": e.sha256 }))
        .collect();
    let mut manifest = serde_json::json!({ "format": make::FORMAT, "version": 1, "files": listed });
    tamper(&mut manifest);
    w.add_bytes(MANIFEST, manifest.to_string().as_bytes()).unwrap();
    w.finish().unwrap()
}

#[test]
fn a_backup_is_checked_file_by_file_against_its_manifest() {
    let files: &[(&str, &[u8])] = &[
        ("README.txt", b"r"),
        ("data/meta.json", b"{}"),
        ("data/topics/t/0/0.log", b"log"),
    ];
    assert_eq!(make::check(&backup_of(files, |_| {})[..]).unwrap().files, 4);
    // A file not as written.
    let wrong = backup_of(files, |m| m["files"][2]["sha256"] = "00".into());
    assert!(make::check(&wrong[..]).unwrap_err().contains("damaged"));
    // A file missing.
    let missing = backup_of(files, |m| {
        m["files"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({ "path": "data/x", "size": 1, "sha256": "aa" }));
    });
    assert!(make::check(&missing[..]).unwrap_err().contains("missing"));
    // A file more than it lists.
    let extra = backup_of(files, |m| {
        m["files"].as_array_mut().unwrap().pop();
    });
    assert!(
        make::check(&extra[..])
            .unwrap_err()
            .contains("not in its BACKUP.json")
    );
    // No log; a later format; not a backup at all.
    let no_log: &[(&str, &[u8])] = &[("README.txt", b"r")];
    assert!(
        make::check(&backup_of(no_log, |_| {})[..])
            .unwrap_err()
            .contains("no log")
    );
    let later = backup_of(files, |m| m["version"] = 2.into());
    assert!(make::check(&later[..]).unwrap_err().contains("later OpenDuct"));
    assert!(
        make::check(&packed(&[("x", b"y")])[..])
            .unwrap_err()
            .contains("no BACKUP.json")
    );
}

#[test]
fn a_key_is_read_in_every_form_and_only_its_fingerprint_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let key: [u8; 32] = std::array::from_fn(|i| u8::try_from(i * 7 % 256).unwrap());
    let raw = dir.path().join("raw");
    std::fs::write(&raw, key).unwrap();
    let hex = dir.path().join("hex");
    std::fs::write(&hex, archive::hex(&key) + "\n").unwrap();
    let b64 = dir.path().join("b64");
    std::fs::write(&b64, "AAcOFRwjKjE4P0ZNVFtiaXB3foWMk5qhqK+2vcTL0tk=\n").unwrap();
    for file in [&raw, &hex, &b64] {
        assert_eq!(read_key(file).unwrap(), key, "{}", file.display());
    }
    let fp = fingerprint(&key);
    assert_eq!(fp.len(), 16);
    assert!(!fp.contains(&archive::hex(&key)[..16]), "never the key itself");
    assert_ne!(fingerprint(&[0; 32]), fp);
    std::fs::write(&raw, b"short").unwrap();
    assert!(read_key(&raw).is_err());
}

#[test]
fn places_are_read_as_written() {
    let cwd = std::env::current_dir().unwrap();
    assert_eq!(Dest::parse("backups").unwrap(), Dest::Folder(cwd.join("backups")));
    assert_eq!(
        Dest::parse("/srv/b/one.tar.gz").unwrap(),
        Dest::File(PathBuf::from("/srv/b/one.tar.gz"))
    );
    assert_eq!(
        Dest::parse("s3://my-bucket/openduct/nightly/").unwrap(),
        Dest::S3 {
            bucket: "my-bucket".into(),
            prefix: "openduct/nightly".into()
        }
    );
    assert_eq!(
        Dest::parse("sftp://backup@nas.example:2222/volume1/openduct").unwrap(),
        Dest::Sftp {
            user: "backup".into(),
            host: "nas.example".into(),
            port: 2222,
            folder: "volume1/openduct".into()
        }
    );
    assert_eq!(
        Dest::parse("sftp://backup@nas.example/b").unwrap(),
        Dest::Sftp {
            user: "backup".into(),
            host: "nas.example".into(),
            port: 22,
            folder: "b".into()
        }
    );
    for bad in ["s3://", "sftp://nas.example/b", "ftp://x/y", "sftp://u@h:x/y", ""] {
        assert!(Dest::parse(bad).is_err(), "{bad}");
    }
    assert_eq!(parse_every("30m").unwrap().as_secs(), 1800);
    assert_eq!(parse_every("1d").unwrap().as_secs(), 86_400);
    for bad in ["10s", "1w", "h", "-1h"] {
        assert!(parse_every(bad).is_err(), "{bad}");
    }
}

#[tokio::test]
async fn a_folder_keeps_the_newest_n_and_nothing_else_is_touched() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("backups");
    std::fs::create_dir(&folder).unwrap();
    for day in 1..=4 {
        std::fs::write(
            folder.join(format!("openduct-backup-2026010{day}-000000Z.tar.gz")),
            b"old",
        )
        .unwrap();
    }
    std::fs::write(folder.join("notes.txt"), b"mine").unwrap();
    let new = dir.path().join("new.tar.gz");
    std::fs::write(&new, b"new").unwrap();
    let dest = Dest::Folder(folder.clone());
    let (at, removed) = place::deliver(
        &new,
        "openduct-backup-20261213-000000Z.tar.gz",
        &dest,
        None,
        Some(2),
    )
    .await
    .unwrap();
    assert!(at.ends_with("openduct-backup-20261213-000000Z.tar.gz"));
    assert_eq!(removed.len(), 3);
    let mut left: Vec<String> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(
        left,
        [
            "notes.txt",
            "openduct-backup-20260104-000000Z.tar.gz",
            "openduct-backup-20261213-000000Z.tar.gz"
        ]
    );
    // A second in the same second is kept beside it, not over it.
    std::fs::write(&new, b"again").unwrap();
    let (at, _) = place::deliver(&new, "openduct-backup-20261213-000000Z.tar.gz", &dest, None, None)
        .await
        .unwrap();
    assert!(at.ends_with("openduct-backup-20261213-000000Z-2.tar.gz"), "{at}");
}
