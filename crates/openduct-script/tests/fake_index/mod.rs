// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A package index and a registry on this machine, for the tests: Python wheels behind a simple index (PEP 503) and
//! npm packages behind a registry, each made here, so no test reaches the internet. A test may change a file it
//! serves, as a package published again would be.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    dead_code,
    unreachable_pub
)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncReadExt, AsyncWriteExt};

type Files = Arc<Mutex<HashMap<String, (String, Vec<u8>)>>>;

/// What the index serves, by path.
#[derive(Clone)]
pub struct Index {
    pub base: String,
    files: Files,
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for byte in data {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn base64(data: &[u8], url: bool) -> String {
    let table: &[u8] = if url {
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"
    } else {
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
    };
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(table[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else if !url {
                out.push('=');
            }
        }
    }
    out
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

fn digest(algorithm: &'static ring::digest::Algorithm, data: &[u8]) -> Vec<u8> {
    ring::digest::digest(algorithm, data).as_ref().to_vec()
}

pub fn sha256_hex(data: &[u8]) -> String {
    hex(&digest(&ring::digest::SHA256, data))
}

/// A zip of `files`, each stored as it is.
fn zip(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in files {
        let offset = out.len() as u32;
        let crc = crc32(data);
        let size = data.len() as u32;
        let mut head = Vec::new();
        head.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04, 20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0]);
        head.extend_from_slice(&crc.to_le_bytes());
        head.extend_from_slice(&size.to_le_bytes());
        head.extend_from_slice(&size.to_le_bytes());
        head.extend_from_slice(&(name.len() as u16).to_le_bytes());
        head.extend_from_slice(&[0, 0]);
        out.extend_from_slice(&head);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        central.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02, 20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0]);
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        central.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xa4, 0x81]);
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let at = out.len() as u32;
    let count = files.len() as u16;
    out.extend_from_slice(&central);
    out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0]);
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&at.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out
}

/// A wheel of a pure-Python package: `module/__init__.py` holding `code`, and the metadata naming `requires`.
pub fn wheel(name: &str, version: &str, code: &str, requires: &[&str]) -> (String, Vec<u8>) {
    let info = format!("{name}-{version}.dist-info");
    let mut metadata = format!("Metadata-Version: 2.1\nName: {name}\nVersion: {version}\n");
    for r in requires {
        metadata.push_str(&format!("Requires-Dist: {r}\n"));
    }
    let wheel_file =
        "Wheel-Version: 1.0\nGenerator: openduct-tests\nRoot-Is-Purelib: true\nTag: py3-none-any\n";
    let mut files: Vec<(String, Vec<u8>)> = vec![
        (format!("{name}/__init__.py"), code.as_bytes().to_vec()),
        (format!("{info}/METADATA"), metadata.into_bytes()),
        (format!("{info}/WHEEL"), wheel_file.as_bytes().to_vec()),
    ];
    let mut record = String::new();
    for (path, data) in &files {
        record.push_str(&format!(
            "{path},sha256={},{}\n",
            base64(&digest(&ring::digest::SHA256, data), true),
            data.len()
        ));
    }
    record.push_str(&format!("{info}/RECORD,,\n"));
    files.push((format!("{info}/RECORD"), record.into_bytes()));
    (format!("{name}-{version}-py3-none-any.whl"), zip(&files))
}

/// A tar of `files` under `package/`, gzipped (its data stored, not compressed).
fn tgz(files: &[(&str, String)]) -> Vec<u8> {
    let mut tar = Vec::new();
    for (name, text) in files {
        let mut head = [0u8; 512];
        let path = format!("package/{name}");
        head[..path.len()].copy_from_slice(path.as_bytes());
        head[100..108].copy_from_slice(b"0000644\0");
        head[108..116].copy_from_slice(b"0000000\0");
        head[116..124].copy_from_slice(b"0000000\0");
        head[124..136].copy_from_slice(format!("{:011o}\0", text.len()).as_bytes());
        head[136..148].copy_from_slice(b"00000000000\0");
        head[148..156].copy_from_slice(b"        ");
        head[156] = b'0';
        head[257..263].copy_from_slice(b"ustar\0");
        head[263..265].copy_from_slice(b"00");
        let sum: u32 = head.iter().map(|b| u32::from(*b)).sum();
        head[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        tar.extend_from_slice(&head);
        tar.extend_from_slice(text.as_bytes());
        tar.resize(tar.len().div_ceil(512) * 512, 0);
    }
    tar.resize(tar.len() + 1024, 0);
    let mut out = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
    let blocks: Vec<&[u8]> = tar.chunks(65_535).collect();
    for (i, block) in blocks.iter().enumerate() {
        out.push(u8::from(i + 1 == blocks.len()));
        let len = block.len() as u16;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(block);
    }
    out.extend_from_slice(&crc32(&tar).to_le_bytes());
    out.extend_from_slice(&(tar.len() as u32).to_le_bytes());
    out
}

/// An npm package: its `package.json` (with `extra` fields) and its `index.js`.
pub struct NodePackage<'a> {
    pub name: &'a str,
    pub version: &'a str,
    pub dependencies: &'a [(&'a str, &'a str)],
    pub index: &'a str,
    pub module: bool,
}

impl Index {
    /// Serves nothing yet, on a port of this machine.
    pub async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let files: Files = Arc::default();
        let served = Arc::clone(&files);
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let files = Arc::clone(&served);
                tokio::spawn(async move {
                    let mut head = Vec::new();
                    let mut byte = [0u8; 1];
                    while !head.ends_with(b"\r\n\r\n") && head.len() < 64 * 1024 {
                        if socket.read(&mut byte).await.unwrap_or(0) == 0 {
                            return;
                        }
                        head.push(byte[0]);
                    }
                    let text = String::from_utf8_lossy(&head);
                    let path = text.split_whitespace().nth(1).unwrap_or("/").to_owned();
                    let path = path
                        .split('?')
                        .next()
                        .unwrap_or("")
                        .replace("%2f", "/")
                        .replace("%2F", "/");
                    let found = files.lock().unwrap().get(&path).cloned();
                    let (status, kind, body) = match found {
                        Some((kind, body)) => ("200 OK", kind, body),
                        None => (
                            "404 Not Found",
                            "application/json".to_owned(),
                            b"{\"error\":\"Not found\"}".to_vec(),
                        ),
                    };
                    let answer = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = socket.write_all(answer.as_bytes()).await;
                    let _ = socket.write_all(&body).await;
                    let _ = socket.shutdown().await;
                });
            }
        });
        Self { base, files }
    }

    pub fn put(&self, path: &str, kind: &str, body: Vec<u8>) {
        self.files
            .lock()
            .unwrap()
            .insert(path.to_owned(), (kind.to_owned(), body));
    }

    /// The simple index's address, for pip.
    pub fn simple(&self) -> String {
        format!("{}/simple/", self.base)
    }

    /// The registry's address, for npm.
    pub fn registry(&self) -> String {
        format!("{}/npm/", self.base)
    }

    /// A project's wheels, listed on its page with their SHA-256.
    pub fn python(&self, project: &str, wheels: &[(String, Vec<u8>)]) {
        let mut page = String::from("<!DOCTYPE html><html><body>\n");
        for (file, data) in wheels {
            page.push_str(&format!(
                "<a href=\"/files/{file}#sha256={}\">{file}</a><br/>\n",
                sha256_hex(data)
            ));
            self.put(
                &format!("/files/{file}"),
                "application/octet-stream",
                data.clone(),
            );
        }
        page.push_str("</body></html>\n");
        self.put(&format!("/simple/{project}/"), "text/html", page.into_bytes());
    }

    /// A package's versions, each with its tarball and integrity.
    pub fn node(&self, versions: &[NodePackage<'_>]) {
        let Some(first) = versions.first() else { return };
        let name = first.name;
        let mut all = serde_json::Map::new();
        for p in versions {
            let dependencies: serde_json::Map<String, serde_json::Value> = p
                .dependencies
                .iter()
                .map(|(n, v)| ((*n).to_owned(), serde_json::json!(v)))
                .collect();
            let mut manifest = serde_json::json!({ "name": p.name, "version": p.version, "main": "index.js", "dependencies": dependencies });
            if p.module {
                manifest["type"] = serde_json::json!("module");
                manifest["exports"] = serde_json::json!("./index.js");
            }
            let tarball = tgz(&[
                ("package.json", manifest.to_string()),
                ("index.js", p.index.to_owned()),
            ]);
            let file = format!("/npm/{name}/-/{name}-{}.tgz", p.version);
            let mut entry = manifest.clone();
            entry["dist"] = serde_json::json!({
                "tarball": format!("{}{file}", self.base),
                "integrity": format!("sha512-{}", base64(&digest(&ring::digest::SHA512, &tarball), false)),
                "shasum": hex(&digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, &tarball)),
            });
            all.insert(p.version.to_owned(), entry);
            self.put(&file, "application/octet-stream", tarball);
        }
        let latest = versions.last().map_or("", |p| p.version);
        let packument =
            serde_json::json!({ "name": name, "dist-tags": { "latest": latest }, "versions": all });
        self.put(
            &format!("/npm/{name}"),
            "application/json",
            packument.to_string().into_bytes(),
        );
    }
}
