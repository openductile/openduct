// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A picture file's own structure, read without decoding it: which of the four formats it is (by its bytes, never
//! its name), and the same file with its metadata cut out - EXIF and XMP (camera, time, the place it was taken),
//! IPTC, comments, texts, and anything after its end - the parts that draw it kept as they are, its colour profile
//! among them. A file whose structure is broken is refused here, before any decoder sees it.

use super::Format;

/// What a file is, from its first bytes: one of the four, or why it is refused.
pub(super) fn sniff(bytes: &[u8], name: &str) -> Result<Format, String> {
    let starts = |magic: &[u8]| bytes.starts_with(magic);
    if starts(&[0xFF, 0xD8, 0xFF]) {
        return Ok(Format::Jpeg);
    }
    if starts(b"\x89PNG\r\n\x1a\n") {
        return Ok(Format::Png);
    }
    if starts(b"GIF87a") || starts(b"GIF89a") {
        return Ok(Format::Gif);
    }
    if starts(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        return Ok(Format::Webp);
    }
    let brand = bytes.get(4..12).unwrap_or_default();
    let what = if brand.starts_with(b"ftyp")
        && ["heic", "heix", "heim", "heis", "mif1", "msf1", "hevc"]
            .iter()
            .any(|b| brand.get(4..8) == Some(b.as_bytes()))
    {
        "a HEIC picture, which is not read: its decoder needs C code - have it saved as JPEG where it is made \
         (an iPhone's camera settings: Most Compatible)"
    } else if brand.starts_with(b"ftyp") && [b"avif", b"avis"].iter().any(|b| brand.get(4..8) == Some(&b[..]))
    {
        "an AVIF picture, which is not read: its decoder needs C code or a large library"
    } else if starts(b"II*\0") || starts(b"MM\0*") {
        "a TIFF picture, which is not read"
    } else if starts(b"BM") {
        "a BMP picture, which is not read"
    } else if starts(b"%PDF") {
        "a PDF, not a picture"
    } else if is_svg(bytes) {
        "an SVG drawing, which is not read: it is text, not pixels"
    } else if bytes.is_empty() {
        "empty"
    } else {
        "not a picture this step reads"
    };
    Err(format!("{name} is {what}: JPEG, PNG, WebP and GIF are read"))
}

fn is_svg(bytes: &[u8]) -> bool {
    let start = String::from_utf8_lossy(bytes.get(..512).unwrap_or(bytes)).to_ascii_lowercase();
    start.trim_start().starts_with("<svg") || (start.contains("<?xml") && start.contains("<svg"))
}

/// A file read for its structure: the same file with its metadata cut out, and what it held.
#[derive(Debug, Default)]
pub(super) struct Scan {
    /// The file without its metadata: what the step gives when it changes nothing in the pixels.
    pub cleaned: Vec<u8>,
    /// It holds metadata: EXIF, XMP, IPTC, comments, texts, or bytes after its end.
    pub metadata: bool,
    /// Its EXIF data or XMP names a place.
    pub location: bool,
    /// It has more than one frame.
    pub animated: bool,
}

/// Reads a file of `format` for its structure; a broken one is refused as damaged.
pub(super) fn scan(format: Format, bytes: &[u8]) -> Result<Scan, String> {
    match format {
        Format::Jpeg => jpeg(bytes),
        Format::Png => png(bytes),
        Format::Webp => webp(bytes),
        Format::Gif => gif(bytes),
    }
}

const SHORT: &str = "it ends before its end";

fn u16_be(bytes: &[u8], at: usize) -> Option<usize> {
    let b = bytes.get(at..at.checked_add(2)?)?;
    Some(usize::from(u16::from_be_bytes([*b.first()?, *b.get(1)?])))
}

fn u32_at(bytes: &[u8], at: usize, big: bool) -> Option<usize> {
    let b: [u8; 4] = bytes.get(at..at.checked_add(4)?)?.try_into().ok()?;
    let n = if big {
        u32::from_be_bytes(b)
    } else {
        u32::from_le_bytes(b)
    };
    usize::try_from(n).ok()
}

/// Whether EXIF data (TIFF, with or without its `Exif\0\0` header) names a place: its first directory points to GPS
/// data.
pub(super) fn exif_has_place(exif: &[u8]) -> bool {
    let tiff = exif.strip_prefix(b"Exif\0\0").unwrap_or(exif);
    let big = match tiff.get(..2) {
        Some(b"MM") => true,
        Some(b"II") => false,
        _ => return false,
    };
    let u16_of = |at: usize| -> Option<u16> {
        let b: [u8; 2] = tiff.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if big {
            u16::from_be_bytes(b)
        } else {
            u16::from_le_bytes(b)
        })
    };
    let Some(first) = u32_at(tiff, 4, big) else {
        return false;
    };
    let Some(count) = u16_of(first) else { return false };
    (0..usize::from(count).min(512)).any(|i| {
        let entry = first.saturating_add(2 + i * 12);
        u16_of(entry) == Some(0x8825) && u32_at(tiff, entry.saturating_add(8), big).is_some_and(|at| at != 0)
    })
}

fn xmp_has_place(xmp: &[u8]) -> bool {
    let text = String::from_utf8_lossy(xmp);
    text.contains("GPSLatitude") || text.contains("GPSLongitude")
}

/// A JPEG: its segments, the metadata ones left out; the coded data copied as it is; nothing after its end.
fn jpeg(bytes: &[u8]) -> Result<Scan, String> {
    let mut scan = Scan {
        cleaned: Vec::with_capacity(bytes.len()),
        ..Scan::default()
    };
    scan.cleaned.extend_from_slice(&[0xFF, 0xD8]);
    let mut at = 2;
    loop {
        if bytes.get(at) != Some(&0xFF) {
            return Err(if at >= bytes.len() {
                SHORT.to_owned()
            } else {
                "a part of it is not where it should be".to_owned()
            });
        }
        while bytes.get(at) == Some(&0xFF) {
            at += 1;
        }
        let marker = *bytes.get(at).ok_or(SHORT)?;
        at += 1;
        match marker {
            0xD9 => {
                scan.cleaned.extend_from_slice(&[0xFF, 0xD9]);
                // What follows the end: more pictures (a phone's depth or gain maps), each with its own metadata.
                scan.metadata |= bytes.get(at..).is_some_and(|rest| rest.iter().any(|b| *b != 0));
                return Ok(scan);
            }
            0xD0..=0xD7 | 0x01 => scan.cleaned.extend_from_slice(&[0xFF, marker]),
            0x00 | 0xD8 => return Err("a part of it is not where it should be".to_owned()),
            _ => {
                let length = u16_be(bytes, at).ok_or(SHORT)?;
                let segment = bytes.get(at..at + length).filter(|_| length >= 2).ok_or(SHORT)?;
                let body = segment.get(2..).unwrap_or_default();
                if keeps_segment(marker, body, &mut scan) {
                    scan.cleaned.extend_from_slice(&[0xFF, marker]);
                    scan.cleaned.extend_from_slice(segment);
                }
                at += length;
                if marker == 0xDA {
                    let end = coded_end(bytes, at).ok_or(SHORT)?;
                    scan.cleaned.extend_from_slice(bytes.get(at..end).ok_or(SHORT)?);
                    at = end;
                }
            }
        }
    }
}

/// Whether a JPEG keeps a segment: those that draw it - and of the application segments only JFIF, the colour
/// profile and Adobe's colour transform. What the others hold is noted.
fn keeps_segment(marker: u8, body: &[u8], scan: &mut Scan) -> bool {
    match marker {
        0xE0 => body.starts_with(b"JFIF\0") || body.starts_with(b"JFXX\0"),
        0xE2 if body.starts_with(b"ICC_PROFILE\0") => true,
        // A multi-picture index: it names the pictures after the end, which go.
        0xE2 if body.starts_with(b"MPF\0") => false,
        0xEE if body.starts_with(b"Adobe") => true,
        0xE1..=0xEF | 0xFE => {
            scan.metadata = true;
            if marker == 0xE1 {
                scan.location |= if body.starts_with(b"Exif\0\0") {
                    exif_has_place(body)
                } else {
                    xmp_has_place(body)
                };
            }
            false
        }
        _ => true,
    }
}

/// Where a JPEG's coded data from `at` ends: at the first marker that is not a restart or a stuffed byte.
fn coded_end(bytes: &[u8], mut at: usize) -> Option<usize> {
    loop {
        let found = memchr::memchr(0xFF, bytes.get(at..)?)?;
        let ff = at + found;
        match bytes.get(ff + 1)? {
            0x00 | 0xD0..=0xD7 => at = ff + 2,
            0xFF => at = ff + 1,
            _ => return Some(ff),
        }
    }
}

/// The PNG chunks kept besides the critical ones: those that say how it is drawn, and a moving PNG's frames.
const PNG_KEPT: &[&[u8; 4]] = &[
    b"tRNS", b"gAMA", b"cHRM", b"sRGB", b"iCCP", b"sBIT", b"bKGD", b"pHYs", b"hIST", b"sPLT", b"cICP",
    b"mDCV", b"cLLI", b"acTL", b"fcTL", b"fdAT",
];

/// A PNG: its chunks to its end, the metadata ones (EXIF, texts, its time, and any not known) left out.
fn png(bytes: &[u8]) -> Result<Scan, String> {
    let mut scan = Scan {
        cleaned: Vec::with_capacity(bytes.len()),
        ..Scan::default()
    };
    scan.cleaned.extend_from_slice(bytes.get(..8).ok_or(SHORT)?);
    let mut at = 8;
    let mut first = true;
    loop {
        let length = u32_at(bytes, at, true).ok_or(SHORT)?;
        let kind: [u8; 4] = bytes
            .get(at + 4..at + 8)
            .and_then(|k| k.try_into().ok())
            .ok_or(SHORT)?;
        let end = (at + 12).checked_add(length).ok_or(SHORT)?;
        let chunk = bytes.get(at..end).ok_or(SHORT)?;
        if first && &kind != b"IHDR" {
            return Err("it does not start with its header".to_owned());
        }
        first = false;
        let data = chunk.get(8..8 + length).unwrap_or_default();
        let critical = kind.first().is_some_and(u8::is_ascii_uppercase);
        if critical || PNG_KEPT.contains(&&kind) {
            scan.cleaned.extend_from_slice(chunk);
        } else {
            scan.metadata = true;
            scan.location |= match &kind {
                b"eXIf" => exif_has_place(data),
                b"iTXt" | b"tEXt" | b"zTXt" => xmp_has_place(data),
                _ => false,
            };
        }
        if &kind == b"acTL" {
            scan.animated = u32_at(data, 0, true).is_some_and(|frames| frames > 1);
        }
        at = end;
        if &kind == b"IEND" {
            scan.metadata |= bytes.len() > at;
            return Ok(scan);
        }
    }
}

/// A WebP: its RIFF chunks, EXIF and XMP left out and the header's flags for them cleared.
fn webp(bytes: &[u8]) -> Result<Scan, String> {
    let declared = u32_at(bytes, 4, false).ok_or(SHORT)?;
    let end = declared
        .checked_add(8)
        .filter(|e| *e <= bytes.len())
        .ok_or(SHORT)?;
    let mut scan = Scan::default();
    let mut chunks: Vec<u8> = Vec::with_capacity(end);
    let mut at = 12;
    while at < end {
        let kind: [u8; 4] = bytes
            .get(at..at + 4)
            .and_then(|k| k.try_into().ok())
            .ok_or(SHORT)?;
        let length = u32_at(bytes, at + 4, false).ok_or(SHORT)?;
        let next = (at + 8)
            .checked_add(length)
            .map(|n| n + (length & 1))
            .filter(|n| *n <= end || (*n == end + 1 && length & 1 == 1))
            .ok_or(SHORT)?;
        let chunk = bytes.get(at..next.min(end)).ok_or(SHORT)?;
        let data = chunk.get(8..8 + length).unwrap_or_default();
        match &kind {
            b"VP8X" => {
                let mut header = chunk.to_vec();
                if let Some(flags) = header.get_mut(8) {
                    scan.animated = *flags & 0x02 != 0;
                    // EXIF and XMP: their chunks go, and so do the flags that say they are there.
                    *flags &= !0x0C;
                }
                chunks.extend_from_slice(&header);
            }
            b"ICCP" | b"ANIM" | b"ANMF" | b"ALPH" | b"VP8 " | b"VP8L" => chunks.extend_from_slice(chunk),
            _ => {
                scan.metadata = true;
                scan.location |= match &kind {
                    b"EXIF" => exif_has_place(data),
                    b"XMP " => xmp_has_place(data),
                    _ => false,
                };
            }
        }
        at = next;
    }
    if chunks.len() % 2 == 1 {
        chunks.push(0);
    }
    let size = u32::try_from(chunks.len() + 4).map_err(|_| SHORT.to_owned())?;
    scan.cleaned = Vec::with_capacity(chunks.len() + 12);
    scan.cleaned.extend_from_slice(b"RIFF");
    scan.cleaned.extend_from_slice(&size.to_le_bytes());
    scan.cleaned.extend_from_slice(b"WEBP");
    scan.cleaned.extend_from_slice(&chunks);
    scan.metadata |= bytes.len() > end + 1;
    Ok(scan)
}

/// A GIF's sub-blocks from `at`: where they end (after the empty one).
fn sub_blocks_end(bytes: &[u8], mut at: usize) -> Option<usize> {
    loop {
        let size = usize::from(*bytes.get(at)?);
        at += 1 + size;
        if size == 0 {
            return Some(at);
        }
        if at > bytes.len() {
            return None;
        }
    }
}

/// A GIF: its blocks to its end, comments and application blocks (but the loop count) left out.
fn gif(bytes: &[u8]) -> Result<Scan, String> {
    let mut scan = Scan {
        cleaned: Vec::with_capacity(bytes.len()),
        ..Scan::default()
    };
    let packed = *bytes.get(10).ok_or(SHORT)?;
    let mut at = 13;
    if packed & 0x80 != 0 {
        at += 3 << ((packed & 0x07) + 1);
    }
    scan.cleaned.extend_from_slice(bytes.get(..at).ok_or(SHORT)?);
    let mut frames = 0usize;
    loop {
        match *bytes.get(at).ok_or(SHORT)? {
            0x3B => {
                scan.cleaned.push(0x3B);
                scan.metadata |= bytes.len() > at + 1;
                scan.animated = frames > 1;
                return Ok(scan);
            }
            0x2C => {
                let local = *bytes.get(at + 9).ok_or(SHORT)?;
                let mut data = at + 10;
                if local & 0x80 != 0 {
                    data += 3 << ((local & 0x07) + 1);
                }
                // The LZW code size, then the picture's sub-blocks.
                let end = sub_blocks_end(bytes, data + 1).ok_or(SHORT)?;
                scan.cleaned.extend_from_slice(bytes.get(at..end).ok_or(SHORT)?);
                frames += 1;
                at = end;
            }
            0x21 => {
                let label = *bytes.get(at + 1).ok_or(SHORT)?;
                let end = sub_blocks_end(bytes, at + 2).ok_or(SHORT)?;
                let block = bytes.get(at..end).ok_or(SHORT)?;
                let application = block.get(3..14).unwrap_or_default();
                let loops = label == 0xFF && (application == b"NETSCAPE2.0" || application == b"ANIMEXTS1.0");
                if matches!(label, 0xF9 | 0x01) || loops {
                    scan.cleaned.extend_from_slice(block);
                } else {
                    scan.metadata = true;
                    scan.location |= label == 0xFF && xmp_has_place(block);
                }
                at = end;
            }
            _ => return Err("a part of it is not where it should be".to_owned()),
        }
    }
}
