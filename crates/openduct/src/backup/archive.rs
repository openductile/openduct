// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A backup's archive: a tar file (POSIX ustar, with a pax header for a long path or a large file) packed with gzip,
//! so `tar -xzf` opens it anywhere. Written and read as a stream, a file at a time, each one's SHA-256 taken as it
//! passes; nothing in it but plain files.

use std::collections::BTreeMap;
use std::io::{self, Read, Write};

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use ring::digest;

const BLOCK: usize = 512;
/// The largest size a ustar header's eleven octal digits hold.
const USTAR_MOST: u64 = 0o77_777_777_777;

/// One file of an archive: its path, its size and its SHA-256 (hex).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A path as an archive may hold it: plain parts joined with `/`, never a root, `..` or a backslash.
pub(crate) fn path_ok(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 1024
        && !path.starts_with('/')
        && !path.contains('\\')
        && !path.contains('\0')
        && path.split('/').all(|p| !p.is_empty() && p != "." && p != "..")
        && !(path.len() >= 2 && path.as_bytes().get(1) == Some(&b':'))
}

/// Writes an archive.
pub(crate) struct Writer<W: Write> {
    gz: GzEncoder<W>,
    pub entries: Vec<Entry>,
}

impl<W: Write> std::fmt::Debug for Writer<W> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Writer")
            .field("entries", &self.entries.len())
            .finish()
    }
}

fn octal(field: &mut [u8], value: u64) {
    let width = field.len() - 1;
    let text = format!("{value:0width$o}");
    let bytes = text.as_bytes();
    let start = bytes.len().saturating_sub(width);
    for (slot, b) in field.iter_mut().zip(bytes.get(start..).unwrap_or_default()) {
        *slot = *b;
    }
    if let Some(last) = field.last_mut() {
        *last = 0;
    }
}

fn put(field: &mut [u8], text: &[u8]) {
    for (slot, b) in field.iter_mut().zip(text) {
        *slot = *b;
    }
}

/// A ustar header; the name cut to what it holds (a pax header before it carries the whole).
fn header(name: &str, size: u64, kind: u8) -> [u8; BLOCK] {
    let mut h = [0u8; BLOCK];
    let (prefix, short) = split_name(name).unwrap_or(("", name));
    put(
        &mut h[..100],
        short.as_bytes().get(..100.min(short.len())).unwrap_or_default(),
    );
    octal(&mut h[100..108], 0o600);
    octal(&mut h[108..116], 0);
    octal(&mut h[116..124], 0);
    octal(&mut h[124..136], size.min(USTAR_MOST));
    octal(&mut h[136..148], 0);
    h[156] = kind;
    put(&mut h[257..263], b"ustar\0");
    put(&mut h[263..265], b"00");
    put(
        &mut h[345..500],
        prefix.as_bytes().get(..155.min(prefix.len())).unwrap_or_default(),
    );
    h[148..156].copy_from_slice(b"        ");
    let sum: u32 = h.iter().map(|b| u32::from(*b)).sum();
    octal(&mut h[148..155], u64::from(sum));
    h[155] = b' ';
    h
}

/// A name split as ustar holds a long one: a prefix of at most 155 bytes and a name of at most 100, at a `/`.
fn split_name(name: &str) -> Option<(&str, &str)> {
    if name.len() <= 100 {
        return Some(("", name));
    }
    name.char_indices()
        .filter(|(_, c)| *c == '/')
        .map(|(i, _)| i)
        .find(|&i| i <= 155 && name.len() - i - 1 <= 100 && i > 0)
        .map(|i| (&name[..i], &name[i + 1..]))
}

/// One pax record: `<length> <key>=<value>\n`, the length counting itself.
fn pax_record(key: &str, value: &str) -> String {
    let body = format!(" {key}={value}\n");
    let mut len = body.len() + 1;
    while len.to_string().len() + body.len() != len {
        len += 1;
    }
    format!("{len}{body}")
}

/// `n` zero bytes, at most a block.
fn zeros(n: usize) -> &'static [u8] {
    const ZEROS: [u8; BLOCK] = [0; BLOCK];
    ZEROS.get(..n).unwrap_or_default()
}

fn padding(size: u64) -> usize {
    let rest = (size % BLOCK as u64) as usize;
    if rest == 0 { 0 } else { BLOCK - rest }
}

impl<W: Write> Writer<W> {
    pub(crate) fn new(out: W) -> Self {
        Self {
            gz: GzEncoder::new(out, Compression::fast()),
            entries: Vec::new(),
        }
    }

    /// Adds a file of `size` bytes read from `from`: an error if it gives fewer.
    pub(crate) fn add(&mut self, path: &str, size: u64, from: &mut dyn Read) -> io::Result<()> {
        if !path_ok(path) {
            return Err(io::Error::other(format!(
                "{path}: not a path an archive may hold"
            )));
        }
        let long = split_name(path).is_none();
        if long || size > USTAR_MOST {
            let mut records = String::new();
            if long {
                records.push_str(&pax_record("path", path));
            }
            if size > USTAR_MOST {
                records.push_str(&pax_record("size", &size.to_string()));
            }
            self.gz.write_all(&header("pax", records.len() as u64, b'x'))?;
            self.gz.write_all(records.as_bytes())?;
            self.gz.write_all(zeros(padding(records.len() as u64)))?;
        }
        let short: String = path
            .chars()
            .rev()
            .take(100)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        self.gz
            .write_all(&header(if long { &short } else { path }, size, b'0'))?;
        let mut sha = digest::Context::new(&digest::SHA256);
        let mut left = size;
        let mut buf = vec![0u8; 256 * 1024];
        while left > 0 {
            let want = usize::try_from(left.min(buf.len() as u64)).unwrap_or(buf.len());
            let n = from.read(buf.get_mut(..want).unwrap_or_default())?;
            if n == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    format!("{path}: shorter than {size} bytes"),
                ));
            }
            let chunk = buf.get(..n).unwrap_or_default();
            sha.update(chunk);
            self.gz.write_all(chunk)?;
            left -= n as u64;
        }
        self.gz.write_all(zeros(padding(size)))?;
        self.entries.push(Entry {
            path: path.to_owned(),
            size,
            sha256: hex(sha.finish().as_ref()),
        });
        Ok(())
    }

    pub(crate) fn add_bytes(&mut self, path: &str, bytes: &[u8]) -> io::Result<()> {
        self.add(path, bytes.len() as u64, &mut &bytes[..])
    }

    /// Ends the archive, and gives back what it was written to.
    pub(crate) fn finish(mut self) -> io::Result<W> {
        self.gz.write_all(&[0u8; BLOCK * 2])?;
        self.gz.finish()
    }
}

fn parse_octal(field: &[u8]) -> Option<u64> {
    let text: String = field
        .iter()
        .take_while(|b| **b != 0)
        .map(|b| char::from(*b))
        .collect();
    let text = text.trim();
    if text.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(text, 8).ok()
}

fn text_of(field: &[u8]) -> String {
    let end = field.iter().position(|b| *b == 0).unwrap_or(field.len());
    String::from_utf8_lossy(field.get(..end).unwrap_or_default()).into_owned()
}

fn pax_values(records: &[u8]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut rest = records;
    while let Some(space) = rest.iter().position(|b| *b == b' ') {
        let Some(len) = std::str::from_utf8(rest.get(..space).unwrap_or_default())
            .ok()
            .and_then(|l| l.parse::<usize>().ok())
        else {
            break;
        };
        let Some(record) = rest.get(space + 1..len) else {
            break;
        };
        let record = String::from_utf8_lossy(record);
        if let Some((k, v)) = record.trim_end_matches('\n').split_once('=') {
            out.insert(k.to_owned(), v.to_owned());
        }
        rest = rest.get(len..).unwrap_or_default();
    }
    out
}

/// Reads an archive, calling `each` with every file's path, size and bytes (read as much as it likes; the rest is
/// passed over). Every file's SHA-256 is taken as it passes: the entries are given back, in order. A damaged or cut
/// archive, a header that does not add up, a kind of entry other than a file or a folder, or a path that would leave
/// the folder it is read into is an error.
pub(crate) fn read(
    from: impl Read,
    mut each: impl FnMut(&str, u64, &mut dyn Read) -> Result<(), String>,
) -> Result<Vec<Entry>, String> {
    let mut gz = GzDecoder::new(from);
    let mut entries = Vec::new();
    let mut pax: BTreeMap<String, String> = BTreeMap::new();
    let damaged = |e: io::Error| format!("the archive is damaged or cut short: {e}");
    loop {
        let mut h = [0u8; BLOCK];
        gz.read_exact(&mut h).map_err(damaged)?;
        if h.iter().all(|b| *b == 0) {
            // The end: a second empty block, then nothing - and gzip's own check of everything before it.
            let mut rest = Vec::new();
            gz.read_to_end(&mut rest).map_err(damaged)?;
            return Ok(entries);
        }
        let stated =
            parse_octal(&h[148..156]).ok_or("the archive is damaged: a header's sum is not a number")?;
        let mut copy = h;
        copy[148..156].copy_from_slice(b"        ");
        let sum: u64 = copy.iter().map(|b| u64::from(*b)).sum();
        if sum != stated {
            return Err("the archive is damaged: a header does not add up".to_owned());
        }
        let size = match pax.get("size") {
            Some(s) => s
                .parse::<u64>()
                .map_err(|_| "the archive is damaged: a size is not a number")?,
            None => parse_octal(&h[124..136]).ok_or("the archive is damaged: a size is not a number")?,
        };
        let name = match pax.remove("path") {
            Some(p) => p,
            None => {
                let prefix = text_of(&h[345..500]);
                let name = text_of(&h[..100]);
                if prefix.is_empty() {
                    name
                } else {
                    format!("{prefix}/{name}")
                }
            }
        };
        pax.clear();
        match h[156] {
            b'x' => {
                if size > 1024 * 1024 {
                    return Err("the archive is damaged: a header of more than a megabyte".to_owned());
                }
                let mut records = vec![0u8; usize::try_from(size).unwrap_or(0)];
                gz.read_exact(&mut records).map_err(damaged)?;
                skip(&mut gz, padding(size) as u64).map_err(damaged)?;
                pax = pax_values(&records);
                continue;
            }
            b'5' => continue,
            b'0' | 0 => {}
            other => {
                return Err(format!(
                    "{name}: an entry of kind {:?}; a backup holds only files",
                    char::from(other)
                ));
            }
        }
        let name = name.trim_end_matches('/').to_owned();
        if !path_ok(&name) {
            return Err(format!(
                "{name}: a path that would leave the folder it is read into"
            ));
        }
        let mut sha = digest::Context::new(&digest::SHA256);
        let mut limited = Hashing {
            inner: (&mut gz).take(size),
            sha: &mut sha,
        };
        each(&name, size, &mut limited)?;
        io::copy(&mut limited, &mut io::sink()).map_err(damaged)?;
        if limited.inner.limit() > 0 {
            return Err(damaged(io::Error::from(io::ErrorKind::UnexpectedEof)));
        }
        skip(&mut gz, padding(size) as u64).map_err(damaged)?;
        entries.push(Entry {
            path: name,
            size,
            sha256: hex(sha.finish().as_ref()),
        });
    }
}

fn skip(from: &mut impl Read, n: u64) -> io::Result<()> {
    let copied = io::copy(&mut from.take(n), &mut io::sink())?;
    if copied < n {
        return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
    }
    Ok(())
}

/// A reader that takes the SHA-256 of what passes.
struct Hashing<'a, R: Read> {
    inner: io::Take<R>,
    sha: &'a mut digest::Context,
}

impl<R: Read> Read for Hashing<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self
            .inner
            .read(buf)
            .map_err(|e| io::Error::new(e.kind(), format!("the archive is damaged or cut short: {e}")))?;
        self.sha.update(buf.get(..n).unwrap_or_default());
        Ok(n)
    }
}
