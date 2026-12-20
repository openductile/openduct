// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The picture step's actions on pictures made here - shapes of two colours and noise, never a photograph - in each
//! format: what each does, a picture already as asked left as it is, metadata gone unless kept, a picture turned by
//! its EXIF data, compressing that cannot reach its size, pictures too large or broken refused, and each preset.

use std::sync::Arc;
use std::time::{Duration, Instant};

use image::codecs::gif::GifEncoder;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::codecs::webp::WebPEncoder;
use image::metadata::Orientation;
use image::{DynamicImage, ExtendedColorType, Frame, ImageEncoder, Rgba, RgbaImage};

use super::container;
use super::work::{self, Info, Job, Made, Outcome};
use super::*;

type A = Action<Arc<Vec<u8>>>;

const RED: Rgba<u8> = Rgba([220, 30, 30, 255]);
const BLUE: Rgba<u8> = Rgba([30, 30, 220, 255]);

/// `w` x `h`, its left half red and its right half blue.
fn halves(w: u32, h: u32) -> RgbaImage {
    RgbaImage::from_fn(w, h, |x, _| if x < w / 2 { RED } else { BLUE })
}

/// Noise, the same each time: a picture that compresses badly.
fn noise(w: u32, h: u32) -> RgbaImage {
    let mut s: u32 = 7;
    RgbaImage::from_fn(w, h, |_, _| {
        s = s.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        let v = s.to_be_bytes();
        Rgba([v[0], v[1], v[2], 255])
    })
}

fn rgb(p: &RgbaImage) -> Vec<u8> {
    DynamicImage::ImageRgba8(p.clone()).to_rgb8().into_raw()
}

fn jpeg(p: &RgbaImage, exif: Option<Vec<u8>>) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = JpegEncoder::new_with_quality(&mut out, 90);
    if let Some(x) = exif {
        e.set_exif_metadata(x).unwrap();
    }
    e.encode(&rgb(p), p.width(), p.height(), ExtendedColorType::Rgb8)
        .unwrap();
    out
}

fn png(p: &RgbaImage, exif: Option<Vec<u8>>) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = PngEncoder::new(&mut out);
    if let Some(x) = exif {
        e.set_exif_metadata(x).unwrap();
    }
    e.write_image(p.as_raw(), p.width(), p.height(), ExtendedColorType::Rgba8)
        .unwrap();
    out
}

fn webp(p: &RgbaImage, exif: Option<Vec<u8>>) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = WebPEncoder::new_lossless(&mut out);
    if let Some(x) = exif {
        e.set_exif_metadata(x).unwrap();
    }
    e.write_image(p.as_raw(), p.width(), p.height(), ExtendedColorType::Rgba8)
        .unwrap();
    out
}

fn gif(frames: &[RgbaImage]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut e = GifEncoder::new(&mut out);
        e.encode_frames(frames.iter().map(|f| Frame::new(f.clone())))
            .unwrap();
    }
    out
}

/// EXIF data (little-endian TIFF) saying how to turn the picture, and pointing to GPS data: a place.
fn exif(orientation: u16) -> Vec<u8> {
    let mut t = b"II*\0".to_vec();
    t.extend(8u32.to_le_bytes());
    t.extend(2u16.to_le_bytes());
    for (tag, kind, value) in [(0x0112u16, 3u16, u32::from(orientation)), (0x8825, 4, 38)] {
        t.extend(tag.to_le_bytes());
        t.extend(kind.to_le_bytes());
        t.extend(1u32.to_le_bytes());
        t.extend(value.to_le_bytes());
    }
    t.extend(0u32.to_le_bytes());
    // The GPS directory, at 38: north.
    t.extend(1u16.to_le_bytes());
    t.extend([1, 0, 2, 0, 2, 0, 0, 0, b'N', 0, 0, 0]);
    t.extend(0u32.to_le_bytes());
    t
}

/// A JPEG with a comment segment after its start.
fn with_comment(jpeg: &[u8]) -> Vec<u8> {
    let mut out = jpeg[..2].to_vec();
    out.extend([0xFF, 0xFE, 0, 7]);
    out.extend(b"hello");
    out.extend(&jpeg[2..]);
    out
}

fn has(bytes: &[u8], part: &[u8]) -> bool {
    bytes.windows(part.len()).any(|w| w == part)
}

fn decode(bytes: &[u8]) -> RgbaImage {
    image::load_from_memory(bytes).unwrap().into_rgba8()
}

fn is_red(p: &Rgba<u8>) -> bool {
    p[0] > 150 && p[2] < 100
}

fn is_blue(p: &Rgba<u8>) -> bool {
    p[2] > 150 && p[0] < 100
}

fn run(bytes: &[u8], actions: Vec<A>, keep: bool) -> Result<Outcome, String> {
    let job = Job {
        bytes: Arc::new(bytes.to_vec()),
        name: "photo.jpg".to_owned(),
        actions,
        keep_metadata: keep,
    };
    work::whole(&job, Instant::now() + Duration::from_secs(120))
}

fn made(bytes: &[u8], actions: Vec<A>) -> Made {
    made_keeping(bytes, actions, false)
}

fn made_keeping(bytes: &[u8], actions: Vec<A>, keep: bool) -> Made {
    match run(bytes, actions, keep) {
        Ok(Outcome::Made(m)) => m,
        other => panic!("{other:?}"),
    }
}

fn info(bytes: &[u8]) -> Info {
    match run(bytes, Vec::new(), false) {
        Ok(Outcome::Info(i)) => i,
        other => panic!("{other:?}"),
    }
}

fn refused(bytes: &[u8], actions: Vec<A>) -> String {
    match run(bytes, actions, false) {
        Err(e) => e,
        Ok(other) => panic!("not refused: {other:?}"),
    }
}

fn within(w: Option<u32>, h: Option<u32>) -> A {
    Action::Resize(Resize {
        width: w,
        height: h,
        fit: Fit::Within,
        enlarge: false,
    })
}

fn sized(w: u32, h: u32, fit: Fit, enlarge: bool) -> A {
    Action::Resize(Resize {
        width: Some(w),
        height: Some(h),
        fit,
        enlarge,
    })
}

fn ratios(low: f64, high: f64) -> Ratios {
    Ratios { low, high }
}

fn to(format: Format) -> A {
    Action::Convert(Convert {
        format,
        quality: None,
        background: settings::WHITE,
    })
}

fn under(bytes: u64, min_width: u32) -> A {
    Action::Compress(Compress {
        under: bytes,
        min_quality: 60,
        min_width,
    })
}

#[test]
fn the_four_formats_are_known_by_their_bytes_and_others_refused_saying_why() {
    let p = halves(8, 8);
    for (bytes, format) in [
        (jpeg(&p, None), Format::Jpeg),
        (png(&p, None), Format::Png),
        (webp(&p, None), Format::Webp),
        (gif(std::slice::from_ref(&p)), Format::Gif),
    ] {
        assert_eq!(container::sniff(&bytes, "x").unwrap(), format);
        let i = info(&bytes);
        assert_eq!((i.width, i.height, i.format), (8, 8, format));
    }
    for (bytes, says) in [
        (b"\0\0\0\x18ftypheic\0\0\0\0".to_vec(), "HEIC"),
        (b"\0\0\0\x18ftypavif\0\0\0\0".to_vec(), "AVIF"),
        (b"II*\0\x08\0\0\0".to_vec(), "TIFF"),
        (b"BM\0\0\0\0".to_vec(), "BMP"),
        (b"%PDF-1.7".to_vec(), "a PDF"),
        (b"<svg xmlns='http://www.w3.org/2000/svg'/>".to_vec(), "SVG"),
        (Vec::new(), "empty"),
        (b"hello, world".to_vec(), "not a picture"),
    ] {
        let e = refused(&bytes, Vec::new());
        assert!(
            e.contains(says) && e.contains("JPEG, PNG, WebP and GIF are read"),
            "{e}"
        );
    }
}

#[test]
fn info_gives_size_format_transparency_motion_and_metadata() {
    let photo = jpeg(&halves(40, 20), Some(exif(1)));
    let i = info(&photo);
    assert_eq!((i.width, i.height, i.format), (40, 20, Format::Jpeg));
    assert!(!i.transparent && !i.animated && i.metadata && i.location);
    let value: serde_json::Value =
        serde_json::from_str(&i.value("photo.jpg", photo.len()).to_json()).unwrap();
    assert_eq!(value["size"], photo.len());
    assert_eq!(value["type"], "image/jpeg");

    let mut clear = halves(10, 10);
    clear.put_pixel(0, 0, Rgba([0, 0, 0, 0]));
    assert!(info(&png(&clear, None)).transparent, "a pixel that shows nothing");
    let i = info(&png(&halves(10, 10), None));
    assert!(
        !i.transparent && !i.metadata,
        "an alpha channel, every pixel opaque"
    );
    let moving = gif(&[halves(10, 10), noise(10, 10)]);
    assert!(info(&moving).animated);
    assert!(!info(&gif(&[halves(10, 10)])).animated);
}

#[test]
fn a_picture_is_turned_upright_by_its_exif_data() {
    // Stored 40 wide and 20 high, red on the left; EXIF 6 says a quarter turn clockwise: upright, red on top.
    let photo = jpeg(&halves(40, 20), Some(exif(6)));
    let i = info(&photo);
    assert_eq!(
        (i.width, i.height),
        (20, 40),
        "its details are of the picture upright"
    );
    let m = made(&photo, vec![to(Format::Png)]);
    assert_eq!((m.width, m.height), (20, 40));
    let p = decode(&m.bytes);
    assert_eq!(p.dimensions(), (20, 40));
    assert!(
        is_red(p.get_pixel(10, 5)) && is_blue(p.get_pixel(10, 35)),
        "red above, blue below"
    );
    // Only its metadata to go - but that says to turn it: turned for real, and written again.
    let m = made(&photo, vec![Action::StripMetadata]);
    assert_eq!((m.width, m.height), (20, 40));
    assert!(!has(&m.bytes, b"Exif\0\0") && !m.metadata);
    assert_eq!(decode(&m.bytes).dimensions(), (20, 40));
    // Kept, as it is: the data still turns it.
    let m = made_keeping(&photo, vec![Action::StripMetadata], true);
    assert_eq!(m.bytes, photo);
    // Kept, written again: upright, its data no longer saying to turn it.
    let m = made_keeping(&photo, vec![to(Format::Png)], true);
    let back = image::load_from_memory(&m.bytes).unwrap();
    assert_eq!((back.width(), back.height()), (20, 40));
    let mut d = image::ImageReader::new(std::io::Cursor::new(&m.bytes))
        .with_guessed_format()
        .unwrap()
        .into_decoder()
        .unwrap();
    use image::ImageDecoder;
    assert_eq!(d.orientation().unwrap(), Orientation::NoTransforms);
    assert!(m.metadata && m.location, "kept: the place too");
}

#[test]
fn metadata_goes_by_default_without_writing_the_picture_again() {
    let plain = jpeg(&halves(32, 16), None);
    let photo = with_comment(&jpeg(&halves(32, 16), Some(exif(1))));
    assert!(has(&photo, b"Exif\0\0") && has(&photo, b"hello"));
    let m = made(&photo, vec![Action::StripMetadata]);
    assert!(!has(&m.bytes, b"Exif\0\0") && !has(&m.bytes, b"hello"));
    assert!(
        !m.metadata && !m.location && m.quality.is_none(),
        "not written again"
    );
    assert_eq!(
        m.bytes, plain,
        "the same picture, byte for byte, without its EXIF segment and comment"
    );
    let i = info(&m.bytes);
    assert!(!i.metadata && !i.location);
    // Something after its end - a second picture with its own data - goes too.
    let mut trailing = plain.clone();
    trailing.extend(jpeg(&halves(4, 4), Some(exif(1))));
    assert!(info(&trailing).metadata);
    assert_eq!(made(&trailing, vec![Action::StripMetadata]).bytes, plain);

    // PNG: its EXIF chunk and a text go; WebP: its EXIF chunk and the flag that says it is there.
    let mut with_text = png(&halves(16, 8), Some(exif(1)));
    let end = with_text.len() - 12;
    let mut text = 9u32.to_be_bytes().to_vec();
    text.extend(b"tEXtAuthor\0Me!");
    text.truncate(4 + 4 + 9);
    let crc = crc32fast::hash(&text[4..]);
    text.extend(crc.to_be_bytes());
    with_text.splice(end..end, text);
    assert!(info(&with_text).metadata && info(&with_text).location);
    let m = made(&with_text, vec![Action::StripMetadata]);
    assert!(!has(&m.bytes, b"eXIf") && !has(&m.bytes, b"tEXt"));
    assert_eq!(decode(&m.bytes), decode(&with_text), "the same pixels");
    let w = webp(&halves(16, 8), Some(exif(1)));
    assert!(info(&w).location);
    let m = made(&w, vec![Action::StripMetadata]);
    assert!(!has(&m.bytes, b"EXIF") && !info(&m.bytes).metadata);
    assert_eq!(decode(&m.bytes), decode(&w));

    // GIF: a comment goes; a moving one still moves, never decoded.
    let moving = gif(&[halves(10, 10), noise(10, 10)]);
    // After the screen and its colour table, if it has one.
    let start = 13
        + if moving[10] & 0x80 != 0 {
            3 << ((moving[10] & 7) + 1)
        } else {
            0
        };
    let mut commented = moving[..start].to_vec();
    commented.extend([0x21, 0xFE, 5]);
    commented.extend(b"hello");
    commented.push(0);
    commented.extend(&moving[start..]);
    assert!(info(&commented).metadata);
    let m = made(&commented, vec![Action::StripMetadata]);
    assert_eq!(m.bytes, moving);
    assert!(info(&m.bytes).animated);
}

#[test]
fn metadata_is_kept_only_when_asked() {
    let photo = jpeg(&halves(64, 32), Some(exif(1)));
    let gone = made(&photo, vec![within(Some(32), None)]);
    assert!(!has(&gone.bytes, b"Exif\0\0") && !gone.metadata);
    let kept = made_keeping(&photo, vec![within(Some(32), None)], true);
    assert!(has(&kept.bytes, b"Exif\0\0") && kept.metadata && kept.location);
    assert_eq!((kept.width, kept.height), (32, 16));
    // Unchanged and kept: the very file.
    assert_eq!(
        made_keeping(&photo, vec![within(Some(100), None)], true).bytes,
        photo
    );
    // A GIF holds no EXIF data: none is said to be kept.
    let as_gif = made_keeping(&photo, vec![to(Format::Gif)], true);
    assert!(!as_gif.metadata);
}

#[test]
fn resize_fits_fills_or_is_exact_and_never_enlarges_unless_asked() {
    let p = png(&halves(400, 300), None);
    let m = made(&p, vec![within(Some(200), None)]);
    assert_eq!((m.width, m.height), (200, 150));
    assert_eq!(decode(&m.bytes).dimensions(), (200, 150));
    let m = made(&p, vec![within(Some(300), Some(100))]);
    assert_eq!((m.width, m.height), (133, 100));
    // Already within: the picture as it is.
    let m = made(&p, vec![within(Some(1000), None)]);
    assert_eq!((m.width, m.height), (400, 300));
    assert_eq!(decode(&m.bytes), decode(&p));
    let m = made(
        &p,
        vec![Action::Resize(Resize {
            width: Some(800),
            height: None,
            fit: Fit::Within,
            enlarge: true,
        })],
    );
    assert_eq!((m.width, m.height), (800, 600));

    let m = made(&p, vec![sized(100, 100, Fit::Fill, false)]);
    assert_eq!((m.width, m.height), (100, 100));
    let middle = decode(&m.bytes);
    assert!(
        is_red(middle.get_pixel(10, 50)) && is_blue(middle.get_pixel(90, 50)),
        "cut centred"
    );
    // Not enlarged: only cut to the box's shape.
    let m = made(&p, vec![sized(1000, 1000, Fit::Fill, false)]);
    assert_eq!((m.width, m.height), (300, 300));

    let m = made(&p, vec![sized(200, 200, Fit::Exact, false)]);
    assert_eq!((m.width, m.height), (200, 200));
    let e = refused(&p, vec![sized(500, 500, Fit::Exact, false)]);
    assert!(e.contains("enlarge: true"), "{e}");
    let m = made(&p, vec![sized(500, 500, Fit::Exact, true)]);
    assert_eq!((m.width, m.height), (500, 500));

    // A transparent edge stays clean: no dark fringe where the colour meets nothing.
    let mut edge = RgbaImage::from_pixel(64, 64, Rgba([0, 0, 0, 0]));
    for y in 0..64 {
        for x in 0..32 {
            edge.put_pixel(x, y, Rgba([255, 255, 255, 255]));
        }
    }
    let small = decode(&made(&png(&edge, None), vec![within(Some(16), None)]).bytes);
    for x in 0..16 {
        let px = small.get_pixel(x, 8);
        assert!(px[3] < 8 || px[0] > 245, "{x}: {px:?}");
    }
}

#[test]
fn a_large_picture_made_small_is_averaged_first_and_still_right() {
    let p = png(&halves(1200, 900), None);
    let m = made(&p, vec![within(Some(100), None)]);
    assert_eq!((m.width, m.height), (100, 75));
    let small = decode(&m.bytes);
    assert!(is_red(small.get_pixel(20, 40)) && is_blue(small.get_pixel(80, 40)));
}

#[test]
fn crop_to_a_box_or_into_a_range_of_shapes_centred() {
    let p = png(&halves(400, 300), None);
    let square = made(&p, vec![Action::Crop(Crop::Ratio(ratios(1.0, 1.0)))]);
    assert_eq!((square.width, square.height), (300, 300));
    let social = Action::Crop(Crop::Ratio(ratios(0.8, 1.91)));
    let tall = png(&halves(400, 1000), None);
    let m = made(&tall, vec![social.clone()]);
    assert_eq!((m.width, m.height), (400, 500));
    let wide = png(&halves(2000, 500), None);
    let m = made(&wide, vec![social.clone()]);
    assert_eq!((m.width, m.height), (955, 500));
    assert!(f64::from(m.width) / f64::from(m.height) <= 1.91);
    // Within the range already: as it is.
    let m = made(&p, vec![social]);
    assert_eq!((m.width, m.height), (400, 300));

    let boxed = Crop::Box {
        x: 10,
        y: 20,
        width: 100,
        height: 50,
    };
    let m = made(&p, vec![Action::Crop(boxed)]);
    assert_eq!((m.width, m.height), (100, 50));
    let over = Crop::Box {
        x: 350,
        y: 0,
        width: 100,
        height: 50,
    };
    assert_eq!(made(&p, vec![Action::Crop(over)]).width, 50, "cut at the edge");
    let outside = Crop::Box {
        x: 500,
        y: 0,
        width: 10,
        height: 10,
    };
    assert!(refused(&p, vec![Action::Crop(outside)]).contains("outside the picture"));
}

#[test]
fn pad_to_a_shape_with_a_colour_or_the_picture_blurred() {
    let p = png(&halves(400, 300), None);
    let green = Action::Pad(Pad {
        ratio: ratios(1.0, 1.0),
        fill: Fill::Color([0, 200, 0, 255]),
    });
    let m = made(&p, vec![green]);
    assert_eq!((m.width, m.height), (400, 400));
    let out = decode(&m.bytes);
    assert_eq!(out.get_pixel(200, 10), &Rgba([0, 200, 0, 255]), "the new space");
    assert!(
        is_red(out.get_pixel(50, 200)) && is_blue(out.get_pixel(350, 200)),
        "the picture, centred"
    );
    let blurred = made(
        &p,
        vec![Action::Pad(Pad {
            ratio: ratios(0.8, 0.8),
            fill: Fill::Blur,
        })],
    );
    assert_eq!((blurred.width, blurred.height), (400, 500));
    let out = decode(&blurred.bytes);
    assert!(
        is_red(out.get_pixel(5, 10)) && is_blue(out.get_pixel(395, 10)),
        "the picture behind, enlarged"
    );
    let clear = Action::Pad(Pad {
        ratio: ratios(1.0, 1.0),
        fill: Fill::Color([0, 0, 0, 0]),
    });
    let out = decode(&made(&p, vec![clear]).bytes);
    assert_eq!(out.get_pixel(200, 10)[3], 0, "a PNG keeps the space transparent");
}

#[test]
fn rotate_turns_it_clockwise() {
    let p = png(&halves(40, 20), None);
    let m = made(&p, vec![Action::Rotate(90)]);
    assert_eq!((m.width, m.height), (20, 40));
    let out = decode(&m.bytes);
    assert!(is_red(out.get_pixel(10, 5)), "the left side on top");
    let m = made(&p, vec![Action::Rotate(180)]);
    assert_eq!((m.width, m.height), (40, 20));
    assert!(is_blue(decode(&m.bytes).get_pixel(5, 10)));
}

#[test]
fn convert_writes_each_format_and_a_transparent_part_becomes_the_background() {
    let mut clear = halves(20, 20);
    for y in 0..20 {
        clear.put_pixel(19, y, Rgba([0, 0, 0, 0]));
    }
    let p = png(&clear, None);
    let m = made(&p, vec![to(Format::Jpeg)]);
    assert_eq!((m.format, m.quality), (Format::Jpeg, Some(QUALITY)));
    let out = decode(&m.bytes);
    assert!(
        out.get_pixel(19, 10)[0] > 240 && out.get_pixel(19, 10)[1] > 240,
        "white where it was clear"
    );
    let black = Action::Convert(Convert {
        format: Format::Jpeg,
        quality: Some(80),
        background: [0, 0, 0, 255],
    });
    let m = made(&p, vec![black]);
    assert_eq!(m.quality, Some(80));
    assert!(
        decode(&m.bytes).get_pixel(19, 10)[1] < 20,
        "black where it was clear"
    );

    let photo = jpeg(&halves(20, 20), None);
    let m = made(&photo, vec![to(Format::Webp)]);
    assert_eq!(container::sniff(&m.bytes, "x").unwrap(), Format::Webp);
    assert_eq!(
        decode(&m.bytes),
        decode(&photo),
        "lossless WebP: every pixel as it was"
    );
    let m = made(&photo, vec![to(Format::Gif)]);
    assert_eq!(decode(&m.bytes).dimensions(), (20, 20));
    let m = made(&photo, vec![to(Format::Png)]);
    assert_eq!(decode(&m.bytes), decode(&photo));
    // The same format, said again: nothing to do.
    assert!(made(&photo, vec![to(Format::Jpeg)]).quality.is_none());
}

#[test]
fn overlay_puts_a_logo_in_a_corner_at_a_share_of_the_width() {
    let base = png(&RgbaImage::from_pixel(400, 300, Rgba([255, 255, 255, 255])), None);
    let logo = Arc::new(png(&RgbaImage::from_pixel(100, 50, Rgba([200, 0, 0, 255])), None));
    let corner = |opacity: f32| {
        Action::Overlay(Overlay {
            picture: Arc::clone(&logo),
            at: Corner::BottomRight,
            size: Length::Share(0.25),
            margin: Length::Pixels(10),
            opacity,
        })
    };
    let out = decode(&made(&base, vec![corner(1.0)]).bytes);
    // 100 wide (a quarter of 400), 50 high, 10 from the right and the bottom.
    assert_eq!(out.get_pixel(300, 250), &Rgba([200, 0, 0, 255]));
    assert_eq!(out.get_pixel(389, 289), &Rgba([200, 0, 0, 255]));
    assert_eq!(out.get_pixel(391, 291), &Rgba([255, 255, 255, 255]));
    assert_eq!(out.get_pixel(289, 239), &Rgba([255, 255, 255, 255]));
    let faint = decode(&made(&base, vec![corner(0.5)]).bytes);
    let px = faint.get_pixel(340, 270);
    assert!(px[0] > 220 && px[1] > 110 && px[1] < 145, "half of each: {px:?}");
    let broken = Action::Overlay(Overlay {
        picture: Arc::new(b"not a picture".to_vec()),
        at: Corner::Center,
        size: Length::Share(0.2),
        margin: Length::Pixels(0),
        opacity: 1.0,
    });
    assert!(refused(&base, vec![broken]).contains("the overlay picture is not a picture"));
}

#[test]
fn compress_lowers_quality_then_size_and_says_when_it_cannot() {
    let photo = jpeg(&noise(400, 300), None);
    assert!(photo.len() > 100_000, "{}", photo.len());
    // Lower quality alone fits.
    let target = photo.len() as u64 * 3 / 4;
    let m = made(&photo, vec![under(target, 320)]);
    assert!(m.bytes.len() as u64 <= target);
    assert_eq!((m.width, m.height), (400, 300), "the size kept");
    let q = m.quality.unwrap();
    assert!((60..QUALITY).contains(&q), "{q}");
    // Not even at the lowest quality: made narrower too - then at the highest quality that fits.
    let m = made(&photo, vec![under(30_000, 100)]);
    assert!(
        m.bytes.len() <= 30_000 && m.width < 400 && m.width >= 100,
        "{} {}",
        m.bytes.len(),
        m.width
    );
    assert!((60..=QUALITY).contains(&m.quality.unwrap()));
    // It cannot: said plainly, with what it came to.
    let e = refused(&photo, vec![under(2_000, 400)]);
    assert!(
        e.contains("cannot be made 2000 bytes or smaller") && e.contains("min_width"),
        "{e}"
    );
    // Already small enough: the picture as it is, never written again.
    let m = made(&photo, vec![under(10_000_000, 320)]);
    assert_eq!(m.bytes, photo);
    assert!(m.quality.is_none());
    // A PNG has no quality to lower: made narrower.
    let p = png(&noise(200, 200), None);
    let m = made(&p, vec![under(40_000, 50)]);
    assert!(m.bytes.len() <= 40_000 && m.width < 200 && m.format == Format::Png);
}

#[test]
fn a_picture_too_large_is_refused_before_it_is_decoded() {
    // A PNG's header claiming its size, and almost nothing after it.
    let header = |w: u32, h: u32| {
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut chunk = |kind: &[u8], data: &[u8]| {
            out.extend(u32::try_from(data.len()).unwrap().to_be_bytes());
            let mut typed = kind.to_vec();
            typed.extend(data);
            out.extend(&typed);
            out.extend(crc32fast::hash(&typed).to_be_bytes());
        };
        let mut ihdr = w.to_be_bytes().to_vec();
        ihdr.extend(h.to_be_bytes());
        ihdr.extend([8, 6, 0, 0, 0]);
        chunk(b"IHDR", &ihdr);
        chunk(b"IDAT", &[0x78, 0x9C, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01]);
        chunk(b"IEND", &[]);
        out
    };
    let started = Instant::now();
    let e = refused(&header(15_000, 15_000), vec![within(Some(100), None)]);
    assert!(
        e.contains("15000x15000") && e.contains("before it is decoded"),
        "{e}"
    );
    let e = refused(&header(60_000, 10), Vec::new());
    assert!(e.contains("larger than this step reads"), "{e}");
    // A GIF whose screen is as large as a GIF's can be.
    let mut g = b"GIF89a".to_vec();
    g.extend([0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0]);
    g.extend([
        0x2C, 0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0, 2, 2, 0x4C, 0x01, 0, 0x3B,
    ]);
    assert!(refused(&g, Vec::new()).contains("larger than this step reads"));
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "refused at once: {:?}",
        started.elapsed()
    );
    // A size made too large by an action is refused before any pixel is made.
    let p = png(&halves(20_000, 2), None);
    let e = refused(
        &p,
        vec![Action::Pad(Pad {
            ratio: ratios(1.0, 1.0),
            fill: Fill::Color(settings::WHITE),
        })],
    );
    assert!(e.contains("20000x20000"), "{e}");
}

#[test]
fn a_damaged_file_is_refused_as_damaged() {
    let photo = jpeg(&noise(64, 64), None);
    for (bytes, what) in [
        (photo[..photo.len() / 2].to_vec(), "cut in half"),
        (
            [&photo[..3], b"garbage that is no segment".as_slice()].concat(),
            "no segments",
        ),
        (
            [&png(&halves(8, 8), None)[..20], b"\0\0".as_slice()].concat(),
            "a PNG cut short",
        ),
        (
            b"RIFF\xff\xff\0\0WEBPVP8 ".to_vec(),
            "a WebP shorter than it says",
        ),
        (b"GIF89a\x01\0\x01\0\0\0\0\x2C".to_vec(), "a GIF cut short"),
    ] {
        let e = refused(&bytes, vec![to(Format::Png)]);
        assert!(e.contains("is damaged"), "{what}: {e}");
    }
    // Its structure whole, its picture data nonsense: the decoder says so.
    let mut broken = png(&noise(16, 16), None);
    let at = broken.windows(4).position(|w| w == b"IDAT").unwrap() + 8;
    for b in &mut broken[at..at + 20] {
        *b ^= 0x5A;
    }
    let e = refused(&broken, vec![to(Format::Jpeg)]);
    assert!(e.contains("damaged") || e.contains("cannot be read"), "{e}");
}

#[test]
fn each_preset_meets_the_limits_its_platform_states() {
    for p in presets::PRESETS {
        assert!(
            p.source.starts_with("https://") && p.read.starts_with("2026-12-13"),
            "{}",
            p.name
        );
        assert!(presets::actions::<()>(p.name).is_some(), "{}", p.name);
    }
    assert!(presets::actions::<()>("myspace").is_none());
    let preset = |name: &str| presets::actions::<Arc<Vec<u8>>>(name).unwrap();

    // Instagram: JPEG, 4:5 to 1.91:1, at most 1440 wide, at most 8 MB.
    for (w, h) in [(400, 1000), (3000, 1000), (500, 400)] {
        let m = made(&png(&halves(w, h), None), preset("instagram"));
        let shape = f64::from(m.width) / f64::from(m.height);
        assert_eq!(m.format, Format::Jpeg, "{w}x{h}");
        assert!(
            (0.8..=1.91).contains(&shape) && m.width <= 1440 && m.bytes.len() <= 8_000_000,
            "{w}x{h}"
        );
    }
    let m = made(&png(&halves(3000, 1000), None), preset("instagram"));
    assert_eq!((m.width, m.height), (1440, 754));
    assert!(
        matches!(preset("instagram").last(), Some(Action::Compress(c)) if c.under == 8_000_000 && c.min_width == 320)
    );

    // Bluesky: at most 2,000,000 bytes, any picture type; X: at most 5 MB, WebP taken as it is.
    assert!(matches!(preset("bluesky")[..], [Action::Compress(c)] if c.under == 2_000_000));
    let w = webp(&halves(64, 64), None);
    assert_eq!(made(&w, preset("bluesky")).format, Format::Webp);
    assert!(matches!(preset("x")[..], [Action::Compress(c)] if c.under == 5_000_000));
    assert_eq!(made(&w, preset("x")).format, Format::Webp);

    // Facebook: JPEG, PNG or GIF - a WebP becomes a JPEG - at most 10 MB.
    let m = made(&w, preset("facebook"));
    assert_eq!(m.format, Format::Jpeg);
    assert!(matches!(preset("facebook").last(), Some(Action::Compress(c)) if c.under == 10_000_000));
    assert_eq!(
        made(&png(&halves(64, 64), None), preset("facebook")).format,
        Format::Png
    );

    // LinkedIn: JPEG, PNG or GIF, fewer than 36,152,320 pixels.
    assert_eq!(made(&w, preset("linkedin")).format, Format::Jpeg);
    assert!(matches!(
        preset("linkedin")[..],
        [Action::Formats(_), Action::MostPixels(36_152_319)]
    ));
    let (lw, lh) = geometry::most_pixels(8000, 6000, 36_152_319).unwrap();
    assert!(
        u64::from(lw) * u64::from(lh) < 36_152_320
            && lw > 6900
            && (f64::from(lw) / f64::from(lh) - 4.0 / 3.0).abs() < 0.01
    );
    let small = made(&png(&noise(300, 200), None), vec![Action::MostPixels(30_000)]);
    assert!(u64::from(small.width) * u64::from(small.height) <= 30_000);
}

#[test]
fn the_documentation_quotes_each_preset_as_its_source_does() {
    let page = include_str!("../../../../../docs/studio/pictures.md");
    for p in presets::PRESETS {
        let row = page
            .lines()
            .find(|l| l.starts_with(&format!("| `{}` |", p.name)))
            .unwrap_or_else(|| panic!("no row for {}", p.name));
        assert!(row.contains(p.source), "{}: its page", p.name);
        // Every figure the source states, in the row that quotes it.
        for figure in p
            .says
            .split_whitespace()
            .filter(|w| w.contains(|c: char| c.is_ascii_digit()))
        {
            let figure = figure.trim_matches(|c: char| !c.is_ascii_alphanumeric());
            assert!(row.contains(figure), "{}: {figure}", p.name);
        }
    }
    assert!(page.contains("Read on 2026-12-13"));
}

#[test]
fn any_bytes_are_answered_or_refused_never_a_panic_or_a_hang() {
    // Pictures of each format, damaged a few bytes at a time - flipped, cut short, a run copied in - with a fixed
    // seed, so a failure is the same each time.
    let p = noise(24, 16);
    let mut clear = halves(16, 16);
    clear.put_pixel(3, 3, Rgba([0, 0, 0, 0]));
    let seeds = [
        jpeg(&p, Some(exif(6))),
        png(&clear, Some(exif(3))),
        webp(&p, Some(exif(1))),
        gif(&[halves(8, 8), noise(8, 8)]),
    ];
    let mut s: u64 = 0x5EED;
    let mut next = |n: usize| {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        usize::try_from(s % n.max(1) as u64).unwrap()
    };
    let started = Instant::now();
    for round in 0..400 {
        let mut bytes = seeds[round % seeds.len()].clone();
        for _ in 0..1 + next(4) {
            let at = next(bytes.len());
            match next(3) {
                0 => bytes[at] ^= 1 << next(8),
                1 => bytes.truncate(at.max(1)),
                _ => {
                    let from = next(bytes.len());
                    let run = bytes[from..(from + next(16)).min(bytes.len())].to_vec();
                    bytes.splice(at..at, run);
                }
            }
        }
        let _ = run(&bytes, Vec::new(), false);
        let _ = run(&bytes, vec![within(Some(8), None), to(Format::Jpeg)], false);
        let _ = run(&bytes, vec![Action::StripMetadata], true);
    }
    assert!(
        started.elapsed() < Duration::from_secs(60),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn names_follow_the_format_written() {
    assert_eq!(super::renamed("holiday.webp", Format::Jpeg), "holiday.jpg");
    assert_eq!(super::renamed("scan", Format::Png), "scan.png");
    assert_eq!(super::renamed("v1.2 final.JPG", Format::Webp), "v1.2 final.webp");
}
