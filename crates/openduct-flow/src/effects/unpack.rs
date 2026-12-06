// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An answer's body unpacked as its `Content-Encoding` says - gzip, deflate or br, the encodings a request asks for
//! when it names none itself - so an app's action, an HTTP step and a file fetched read the answer, not its packed
//! bytes. Bounded: a body is unpacked to at most the most an answer may be, so a few kilobytes cannot unpack into
//! gigabytes. An answer packed another way is refused, plainly: its bytes would read as nothing a step could use. A
//! request that names its own Accept-Encoding is not unpacked: what it asked for, it reads as it came.

use std::io::Read;

use serde_json::Value as Json;

/// What a request asks for when it names no `Accept-Encoding` of its own: what [`unpacked`] reads.
pub(crate) const ACCEPTED: &str = "gzip, deflate, br";

/// The most encodings one answer may be packed with, one over the other.
const MOST_LAYERS: usize = 2;

/// The encodings `headers` say the body is packed with, in the order they were applied (`identity` is none).
fn encodings(headers: &serde_json::Map<String, Json>) -> Vec<String> {
    headers
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case("content-encoding"))
        .filter_map(|(_, v)| v.as_str())
        .flat_map(|v| v.split(','))
        .map(|e| e.trim().to_ascii_lowercase())
        .filter(|e| !e.is_empty() && e != "identity")
        .collect()
}

/// `body` unpacked as `headers` say, at most `most` bytes; the headers then say what the body now is - no
/// `Content-Encoding`, and no `Content-Length` of the packed bytes. A body packed as nothing, or empty (an answer to
/// HEAD, a 204), is as it came.
pub(crate) fn unpacked(
    headers: &mut serde_json::Map<String, Json>,
    body: Vec<u8>,
    most: usize,
) -> Result<Vec<u8>, String> {
    let packed = encodings(headers);
    if packed.is_empty() || body.is_empty() {
        return Ok(body);
    }
    if let Some(other) = packed
        .iter()
        .find(|e| !matches!(e.as_str(), "gzip" | "x-gzip" | "deflate" | "br"))
    {
        return Err(not_read(other));
    }
    if packed.len() > MOST_LAYERS {
        return Err(format!(
            "the answer is packed {} times over ({}): OpenDuct unpacks at most {MOST_LAYERS}",
            packed.len(),
            packed.join(", ")
        ));
    }
    // The last packing applied is the first undone.
    let mut out = body;
    for encoding in packed.iter().rev() {
        out = layer(encoding, &out, most)?;
    }
    headers.retain(|k, _| {
        !k.eq_ignore_ascii_case("content-encoding") && !k.eq_ignore_ascii_case("content-length")
    });
    Ok(out)
}

/// One packing undone, at most `most` bytes.
fn layer(encoding: &str, bytes: &[u8], most: usize) -> Result<Vec<u8>, String> {
    let reader: Box<dyn Read + '_> = match encoding {
        // Several gzip members one after another are one body, as browsers read them.
        "gzip" | "x-gzip" => Box::new(flate2::read::MultiGzDecoder::new(bytes)),
        // HTTP's deflate is zlib's wrapping of it (RFC 9110); some servers send it bare.
        "deflate" if zlib_header(bytes) => Box::new(flate2::read::ZlibDecoder::new(bytes)),
        "deflate" => Box::new(flate2::read::DeflateDecoder::new(bytes)),
        "br" => Box::new(brotli_decompressor::Decompressor::new(bytes, 4096)),
        other => return Err(not_read(other)),
    };
    let mut out = Vec::new();
    reader
        .take(u64::try_from(most).unwrap_or(u64::MAX).saturating_add(1))
        .read_to_end(&mut out)
        .map_err(|e| format!("the answer's {encoding} cannot be unpacked: {e}"))?;
    if out.len() > most {
        return Err(format!("an answer of more than {most} bytes once unpacked"));
    }
    Ok(out)
}

fn not_read(encoding: &str) -> String {
    format!(
        "the answer is packed as {encoding:?}, which OpenDuct does not unpack: it reads gzip, deflate and br"
    )
}

/// Whether `bytes` begin as zlib's wrapping does: deflate's method, and a check that holds (RFC 1950).
fn zlib_header(bytes: &[u8]) -> bool {
    match bytes {
        [cmf, flg, ..] => cmf & 0x0f == 8 && (u16::from(*cmf) * 256 + u16::from(*flg)) % 31 == 0,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use serde_json::json;

    use super::*;

    const TEXT: &[u8] =
        br#"{"items": [{"id": 1, "title": "An order that arrived twice"}], "has_more": false}"#;

    fn headers(encoding: &str) -> serde_json::Map<String, Json> {
        let mut h = serde_json::Map::new();
        h.insert("content-type".to_owned(), json!("application/json"));
        h.insert("content-encoding".to_owned(), json!(encoding));
        h.insert("content-length".to_owned(), json!("42"));
        h
    }

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        e.write_all(bytes).unwrap();
        e.finish().unwrap()
    }

    fn zlib(bytes: &[u8]) -> Vec<u8> {
        let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        e.write_all(bytes).unwrap();
        e.finish().unwrap()
    }

    fn raw_deflate(bytes: &[u8]) -> Vec<u8> {
        let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        e.write_all(bytes).unwrap();
        e.finish().unwrap()
    }

    fn br(bytes: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut w = brotli::CompressorWriter::new(&mut out, 4096, 5, 22);
            w.write_all(bytes).unwrap();
        }
        out
    }

    #[test]
    fn gzip_deflate_and_br_are_unpacked_and_the_headers_say_so() {
        for (encoding, packed) in [
            ("gzip", gzip(TEXT)),
            ("x-gzip", gzip(TEXT)),
            ("GZip", gzip(TEXT)),
            ("deflate", zlib(TEXT)),
            ("deflate", raw_deflate(TEXT)),
            ("br", br(TEXT)),
        ] {
            let mut h = headers(encoding);
            let got = unpacked(&mut h, packed, 1 << 20).unwrap_or_else(|e| panic!("{encoding}: {e}"));
            assert_eq!(got, TEXT, "{encoding}");
            assert!(!h.contains_key("content-encoding"), "{encoding}");
            assert!(!h.contains_key("content-length"), "{encoding}");
            assert_eq!(h["content-type"], "application/json");
        }
        // Several gzip members one after another: one body.
        let mut two = gzip(&TEXT[..10]);
        two.extend(gzip(&TEXT[10..]));
        assert_eq!(unpacked(&mut headers("gzip"), two, 1 << 20).unwrap(), TEXT);
        // Packed twice: undone last first.
        let twice = br(&gzip(TEXT));
        assert_eq!(unpacked(&mut headers("gzip, br"), twice, 1 << 20).unwrap(), TEXT);
    }

    #[test]
    fn an_answer_not_packed_or_empty_is_as_it_came() {
        let mut none = headers("identity");
        assert_eq!(unpacked(&mut none, TEXT.to_vec(), 1 << 20).unwrap(), TEXT);
        assert_eq!(none["content-length"], "42", "nothing unpacked, nothing changed");
        let mut plain = serde_json::Map::new();
        assert_eq!(unpacked(&mut plain, TEXT.to_vec(), 1 << 20).unwrap(), TEXT);
        // A HEAD's answer, or a 204: nothing to unpack.
        assert!(
            unpacked(&mut headers("gzip"), Vec::new(), 1 << 20)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn an_encoding_openduct_does_not_read_is_refused_plainly() {
        for encoding in ["zstd", "compress", "gzip, zstd", "snappy"] {
            let e = unpacked(&mut headers(encoding), TEXT.to_vec(), 1 << 20).unwrap_err();
            assert!(e.contains("which OpenDuct does not unpack"), "{encoding}: {e}");
            assert!(e.contains("gzip, deflate and br"), "{e}");
        }
        let e = unpacked(&mut headers("gzip, gzip, gzip"), gzip(TEXT), 1 << 20).unwrap_err();
        assert!(e.contains("packed 3 times over"), "{e}");
    }

    #[test]
    fn a_corrupt_body_is_said_to_be_one() {
        let mut cut = gzip(TEXT);
        cut.truncate(cut.len() / 2);
        let flipped = {
            let mut b = br(TEXT);
            let at = b.len() / 2;
            b[at] ^= 0xff;
            b.truncate(at + 1);
            b
        };
        for (encoding, bytes) in [
            ("gzip", cut),
            ("gzip", TEXT.to_vec()),
            ("deflate", b"\x78\x9c not deflate at all".to_vec()),
            ("br", flipped),
        ] {
            let e = unpacked(&mut headers(encoding), bytes, 1 << 20).unwrap_err();
            assert!(
                e.starts_with(&format!("the answer's {encoding} cannot be unpacked")),
                "{encoding}: {e}"
            );
        }
    }

    #[test]
    fn a_small_answer_that_unpacks_past_the_most_is_refused() {
        // 64 MiB of zeros packs into a few tens of kilobytes; it is stopped one byte past the most.
        let zeros = vec![0u8; 64 << 20];
        for (encoding, packed) in [
            ("gzip", gzip(&zeros)),
            ("deflate", zlib(&zeros)),
            ("br", br(&zeros)),
        ] {
            assert!(packed.len() < 1 << 20, "{encoding}: {}", packed.len());
            let e = unpacked(&mut headers(encoding), packed, 10 << 20).unwrap_err();
            assert_eq!(
                e,
                format!("an answer of more than {} bytes once unpacked", 10 << 20),
                "{encoding}"
            );
        }
        // Exactly the most is fine.
        let most = vec![b'a'; 4096];
        assert_eq!(
            unpacked(&mut headers("gzip"), gzip(&most), 4096).unwrap().len(),
            4096
        );
        assert!(unpacked(&mut headers("gzip"), gzip(&most), 4095).is_err());
    }
}
