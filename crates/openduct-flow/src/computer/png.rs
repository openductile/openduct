// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A desktop's picture as a PNG, and made smaller for a model: a model reads a picture best near the size it was
//! trained to act on, and answers with places in the picture it was sent - which are turned back into the desktop's.

use std::io::Write;

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&u32::try_from(data.len()).unwrap_or(0).to_be_bytes());
    let mut hasher = crc32fast::Hasher::new();
    hasher.update(kind);
    hasher.update(data);
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    out.extend_from_slice(&hasher.finalize().to_be_bytes());
}

/// RGB bytes, `width` by `height`, as a PNG.
pub(crate) fn encode(rgb: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let row = usize::try_from(width).unwrap_or(0) * 3;
    if row == 0 || rgb.len() != row * usize::try_from(height).unwrap_or(0) {
        return Err("a picture's bytes are not its size".to_owned());
    }
    let mut packer = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    for line in rgb.chunks_exact(row) {
        // Each row as it is (filter 0).
        packer
            .write_all(&[0])
            .and_then(|()| packer.write_all(line))
            .map_err(|e| format!("a picture could not be packed: {e}"))?;
    }
    let packed = packer
        .finish()
        .map_err(|e| format!("a picture could not be packed: {e}"))?;
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = Vec::with_capacity(13);
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &packed);
    chunk(&mut out, b"IEND", &[]);
    Ok(out)
}

/// The size a picture of `width` by `height` is shown at: whole when it fits `most`, else smaller, in proportion.
pub(crate) fn shown_size(width: u32, height: u32, most: (u32, u32)) -> (u32, u32) {
    if width <= most.0 && height <= most.1 {
        return (width, height);
    }
    // The smaller of the two ratios, in whole numbers.
    let by_width = u64::from(height) * u64::from(most.0) <= u64::from(width) * u64::from(most.1);
    let (w, h) = if by_width {
        (
            u64::from(most.0),
            u64::from(height) * u64::from(most.0) / u64::from(width),
        )
    } else {
        (
            u64::from(width) * u64::from(most.1) / u64::from(height),
            u64::from(most.1),
        )
    };
    (
        u32::try_from(w.max(1)).unwrap_or(1),
        u32::try_from(h.max(1)).unwrap_or(1),
    )
}

/// RGB bytes made `to` in size, each pixel the one nearest it.
pub(crate) fn scaled(rgb: &[u8], (width, height): (u32, u32), to: (u32, u32)) -> Vec<u8> {
    if (width, height) == to {
        return rgb.to_vec();
    }
    let mut out = Vec::with_capacity(usize::try_from(to.0 * to.1 * 3).unwrap_or(0));
    for y in 0..to.1 {
        let from_y = u64::from(y) * u64::from(height) / u64::from(to.1);
        for x in 0..to.0 {
            let from_x = u64::from(x) * u64::from(width) / u64::from(to.0);
            let at = usize::try_from((from_y * u64::from(width) + from_x) * 3).unwrap_or(0);
            out.extend_from_slice(rgb.get(at..at + 3).unwrap_or(&[0, 0, 0]));
        }
    }
    out
}

/// A place in the picture shown, as the desktop's own.
pub(crate) fn to_desktop(at: (i64, i64), shown: (u32, u32), desktop: (u32, u32)) -> (u16, u16) {
    let one = |v: i64, shown: u32, real: u32| {
        let v = u64::try_from(v.max(0))
            .unwrap_or(0)
            .min(u64::from(shown.saturating_sub(1)));
        // The middle of the pixel shown, in the desktop's pixels.
        let real_at = (v * 2 + 1) * u64::from(real) / (u64::from(shown.max(1)) * 2);
        u16::try_from(real_at.min(u64::from(real.saturating_sub(1)))).unwrap_or(0)
    };
    (one(at.0, shown.0, desktop.0), one(at.1, shown.1, desktop.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_a_png_a_reader_would_take() {
        let png = encode(&[255, 0, 0, 0, 255, 0, 0, 0, 255, 9, 9, 9], 2, 2).unwrap_or_default();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(png.get(12..16), Some(&b"IHDR"[..]));
        assert_eq!(png.get(16..24), Some(&[0, 0, 0, 2, 0, 0, 0, 2][..]));
        assert!(png.ends_with(&[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82]));
        // The rows come back out of it as they went in.
        let at = png.windows(4).position(|w| w == b"IDAT").unwrap_or(0);
        let length = u32::from_be_bytes([png[at - 4], png[at - 3], png[at - 2], png[at - 1]]) as usize;
        let mut rows = Vec::new();
        std::io::Read::read_to_end(
            &mut flate2::read::ZlibDecoder::new(&png[at + 4..at + 4 + length]),
            &mut rows,
        )
        .unwrap_or_default();
        assert_eq!(rows, [0, 255, 0, 0, 0, 255, 0, 0, 0, 0, 255, 9, 9, 9]);
        assert!(encode(&[1, 2, 3], 2, 2).is_err());
    }

    #[test]
    fn a_large_desktop_is_shown_smaller_and_places_are_turned_back() {
        assert_eq!(shown_size(1024, 768, (1280, 800)), (1024, 768));
        assert_eq!(shown_size(1920, 1080, (1280, 800)), (1280, 720));
        assert_eq!(shown_size(1200, 1600, (1280, 800)), (600, 800));
        assert_eq!(to_desktop((640, 360), (1280, 720), (1920, 1080)), (960, 540));
        assert_eq!(to_desktop((0, 0), (1280, 720), (1920, 1080)), (0, 0));
        assert_eq!(to_desktop((5000, -3), (1280, 720), (1920, 1080)), (1919, 0));
        assert_eq!(to_desktop((10, 20), (800, 600), (800, 600)), (10, 20));
        let small = scaled(&[1, 1, 1, 2, 2, 2, 3, 3, 3, 4, 4, 4], (2, 2), (1, 1));
        assert_eq!(small, [1, 1, 1]);
    }
}
