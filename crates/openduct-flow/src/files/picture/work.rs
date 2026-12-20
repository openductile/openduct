// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A picture step's work, in two parts. First its look - off the run's thread, cheap: the file's format and
//! structure, its size from its header (a picture too large refused here, before it is decoded), and the size each
//! action makes. A step that changes no pixel ends there, with the file's metadata cut out. Then, with room for its
//! pixels among the machine's picture steps, its making: decoded, turned upright, each action done, written - and,
//! to fit a number of bytes, written again at a lower quality and then a smaller size until it does.

use std::io::Cursor;
use std::sync::Arc;
use std::time::{Duration, Instant};

use image::codecs::gif::GifEncoder;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType as PngFilter, PngEncoder};
use image::codecs::webp::WebPEncoder;
use image::metadata::Orientation;
use image::{
    DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageError, ImageFormat, ImageReader,
    Limits, RgbaImage,
};
use openduct_expr::{Record, Value};
use tokio::sync::Semaphore;

use super::container::{self, Scan};
use super::geometry::{self, allowed};
use super::pixels::{self, Deadline, Filter};
use super::settings::WHITE;
use super::{Action, Compress, Fill, Format, MAX_PIXELS, MAX_SIDE, QUALITY};

/// How long a step's work may take, its wait for room included.
pub(super) const WORK_TIME: Duration = Duration::from_secs(60);
/// The most memory decoding one picture may take.
const MAX_DECODED: u64 = 256 * 1024 * 1024;
/// The pixels the picture steps of this process hold at a time, in millions: each takes what it needs, or waits.
const IN_HAND: u32 = 64;
static ROOM: Semaphore = Semaphore::const_new(IN_HAND as usize);
/// How many times a picture is made smaller to fit a number of bytes.
const SHRINKS: u32 = 8;

/// A step's picture, its actions with their overlays' bytes, and whether its metadata is kept.
#[derive(Debug)]
pub(super) struct Job {
    pub bytes: Arc<Vec<u8>>,
    pub name: String,
    pub actions: Vec<Action<Arc<Vec<u8>>>>,
    pub keep_metadata: bool,
}

#[derive(Debug)]
pub(super) enum Outcome {
    Info(Info),
    Made(Made),
}

/// A picture's details.
#[derive(Debug, Clone, Copy)]
pub(super) struct Info {
    pub width: u32,
    pub height: u32,
    pub format: Format,
    pub transparent: bool,
    pub animated: bool,
    pub metadata: bool,
    pub location: bool,
}

impl Info {
    pub(super) fn value(&self, name: &str, size: usize) -> Value {
        Value::from_json(&serde_json::json!({
            "name": name,
            "type": self.format.media_type(),
            "size": size,
            "width": self.width,
            "height": self.height,
            "format": self.format.name(),
            "transparent": self.transparent,
            "animated": self.animated,
            "metadata": self.metadata,
            "location": self.location,
        }))
    }
}

/// A picture made, and what it is.
#[derive(Debug)]
pub(super) struct Made {
    pub bytes: Vec<u8>,
    pub format: Format,
    pub width: u32,
    pub height: u32,
    /// A JPEG written again: its quality.
    pub quality: Option<u8>,
    pub metadata: bool,
    pub location: bool,
    /// The picture it was made from: its width, height and format, upright, and its size in bytes.
    pub original: (u32, u32, Format, usize),
}

impl Made {
    /// Its details, added to its file's record.
    pub(super) fn describe(&self, out: &mut Record) {
        let (w, h, format, size) = self.original;
        let more = serde_json::json!({
            "width": self.width,
            "height": self.height,
            "format": self.format.name(),
            "quality": self.quality,
            "metadata": self.metadata,
            "location": self.location,
            "original": { "width": w, "height": h, "format": format.name(), "size": size },
        });
        if let Value::Record(fields) = Value::from_json(&more) {
            for (k, v) in fields.iter() {
                out.insert(k.clone(), v.clone());
            }
        }
    }
}

/// The step's work: looked at, then - if it changes pixels - made when there is room, all within [`WORK_TIME`].
pub(super) async fn run(job: Job) -> Result<Outcome, String> {
    let deadline = Deadline(Instant::now() + WORK_TIME);
    let job = Arc::new(job);
    let looking = Arc::clone(&job);
    let weight = match off_thread(deadline, move || look(&looking)).await? {
        Looked::Done(outcome) => return Ok(outcome),
        Looked::Work(weight) => weight,
    };
    let left = deadline.0.saturating_duration_since(Instant::now());
    let room = match tokio::time::timeout(left, ROOM.acquire_many(weight)).await {
        Ok(Ok(room)) => room,
        Ok(Err(_)) => return Err("the picture could not be worked on".to_owned()),
        Err(_) => {
            return Err(format!(
                "the picture waited more than {}s for other pictures to be done",
                WORK_TIME.as_secs()
            ));
        }
    };
    // The room is held by the work itself: if the step stops waiting for it, it is given back when the work ends.
    off_thread(deadline, move || {
        let _room = room;
        make(&job, deadline)
    })
    .await
}

/// The step's work on this thread, without waiting for room: for tests.
#[cfg(test)]
pub(super) fn whole(job: &Job, deadline: Instant) -> Result<Outcome, String> {
    match look(job)? {
        Looked::Done(outcome) => Ok(outcome),
        Looked::Work(_) => make(job, Deadline(deadline)),
    }
}

async fn off_thread<T: Send + 'static>(
    deadline: Deadline,
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let left = deadline.0.saturating_duration_since(Instant::now());
    match tokio::time::timeout(left, tokio::task::spawn_blocking(work)).await {
        Ok(Ok(done)) => done,
        Ok(Err(_)) => Err("the picture could not be read".to_owned()),
        Err(_) => Err(format!("the picture took more than {}s", WORK_TIME.as_secs())),
    }
}

fn image_format(format: Format) -> ImageFormat {
    match format {
        Format::Jpeg => ImageFormat::Jpeg,
        Format::Png => ImageFormat::Png,
        Format::Webp => ImageFormat::WebP,
        Format::Gif => ImageFormat::Gif,
    }
}

fn too_large(name: &str) -> String {
    format!("{name} is larger than this step reads: at most {MAX_PIXELS} pixels, {MAX_SIDE} a side")
}

fn said(e: ImageError, name: &str) -> String {
    match e {
        ImageError::Limits(_) => too_large(name),
        ImageError::Decoding(e) => format!("{name} is damaged: {e}"),
        ImageError::IoError(e) => format!("{name} is damaged: {e}"),
        other => format!("{name} cannot be read: {other}"),
    }
}

/// A decoder for the picture, its size and memory bounded before it decodes anything.
fn decoder<'a>(bytes: &'a [u8], format: Format, name: &str) -> Result<impl ImageDecoder + 'a, String> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), image_format(format));
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_DECODED);
    reader.limits(limits);
    let decoder = reader.into_decoder().map_err(|e| said(e, name))?;
    let (w, h) = decoder.dimensions();
    if u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err(format!(
            "{name} is {w}x{h} pixels: at most {MAX_PIXELS} pixels are read - it is refused before it is decoded"
        ));
    }
    if decoder.total_bytes() > MAX_DECODED {
        return Err(too_large(name));
    }
    Ok(decoder)
}

fn turns(orientation: Orientation) -> bool {
    matches!(
        orientation,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    )
}

/// A picture's file read without decoding it: its format, structure, upright size and orientation.
struct Header {
    format: Format,
    width: u32,
    height: u32,
    upright: bool,
    alpha: bool,
    scan: Scan,
}

fn header(bytes: &[u8], name: &str) -> Result<Header, String> {
    let format = container::sniff(bytes, name)?;
    let scan = container::scan(format, bytes).map_err(|e| format!("{name} is damaged: {e}"))?;
    let mut decoder = decoder(bytes, format, name)?;
    let (w, h) = decoder.dimensions();
    // Turning data that cannot be read leaves the picture as it is.
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let (width, height) = if turns(orientation) { (h, w) } else { (w, h) };
    Ok(Header {
        format,
        width,
        height,
        upright: orientation == Orientation::NoTransforms,
        alpha: decoder.color_type().has_alpha(),
        scan,
    })
}

/// What looking at a step's work found: it is done, or it needs this many million pixels of room.
enum Looked {
    Done(Outcome),
    Work(u32),
}

fn millions(pixels: u64) -> u32 {
    u32::try_from(pixels.div_ceil(1_000_000))
        .unwrap_or(IN_HAND)
        .clamp(1, IN_HAND)
}

fn area(w: u32, h: u32) -> u64 {
    u64::from(w) * u64::from(h)
}

/// The sizes each action makes, worked out from the header alone.
fn look(job: &Job) -> Result<Looked, String> {
    let head = header(&job.bytes, &job.name)?;
    let info = Info {
        width: head.width,
        height: head.height,
        format: head.format,
        transparent: false,
        animated: head.scan.animated,
        metadata: head.scan.metadata,
        location: head.scan.location,
    };
    let input = area(head.width, head.height);
    if job.actions.iter().all(|a| matches!(a, Action::Info)) {
        // Transparency is in the pixels: only a picture with an alpha channel is decoded to look.
        return Ok(if head.alpha {
            Looked::Work(millions(input))
        } else {
            Looked::Done(Outcome::Info(info))
        });
    }
    let (mut w, mut h, mut format) = (head.width, head.height, head.format);
    let mut changes = !head.upright && !job.keep_metadata;
    let (mut largest, mut overlays) = (input, 0u64);
    for action in &job.actions {
        let (before, was) = ((w, h), format);
        match action {
            Action::Info | Action::StripMetadata | Action::Compress(_) => {}
            Action::Resize(r) => {
                if let Some(resized) = geometry::resize(w, h, r)? {
                    if let Some((sw, sh)) = resized.scale_to {
                        allowed(sw, sh, "the resized picture")?;
                        largest = largest.max(area(sw, sh));
                        (w, h) = (sw, sh);
                    }
                    if let Some(cut) = resized.cut {
                        (w, h) = (cut.width, cut.height);
                    }
                    changes = true;
                }
            }
            Action::Crop(c) => {
                if let Some(a) = geometry::crop(w, h, c)? {
                    (w, h) = (a.width, a.height);
                }
            }
            Action::Pad(p) => {
                if let Some(((cw, ch), _)) = geometry::pad(w, h, p.ratio) {
                    allowed(cw, ch, "the padded picture")?;
                    largest = largest.max(area(cw, ch));
                    (w, h) = (cw, ch);
                }
            }
            Action::Rotate(d) => {
                (w, h) = geometry::rotated(w, h, *d);
                changes = true;
            }
            Action::Convert(c) => {
                changes |= c.quality.is_some();
                format = c.format;
            }
            Action::Formats(list) => {
                if !list.contains(&format) {
                    format = Format::Jpeg;
                }
            }
            Action::MostPixels(most) => {
                if let Some(to) = geometry::most_pixels(w, h, *most) {
                    (w, h) = to;
                }
            }
            Action::Overlay(o) => {
                let logo = header(&o.picture, "the overlay picture")?;
                overlays = overlays.max(area(logo.width, logo.height));
                changes = true;
            }
        }
        changes |= before != (w, h) || was != format;
    }
    if !changes {
        let bytes = if job.keep_metadata {
            job.bytes.to_vec()
        } else {
            head.scan.cleaned
        };
        let fits = match job.actions.last() {
            Some(Action::Compress(c)) => bytes.len() as u64 <= c.under,
            _ => true,
        };
        if fits {
            return Ok(Looked::Done(Outcome::Made(Made {
                original: (head.width, head.height, head.format, job.bytes.len()),
                format,
                width: w,
                height: h,
                quality: None,
                metadata: job.keep_metadata && head.scan.metadata,
                location: job.keep_metadata && head.scan.location,
                bytes,
            })));
        }
    }
    Ok(Looked::Work(millions(input + largest + overlays)))
}

/// What a picture written again carries: its colour profile always, its EXIF data when kept.
struct Carried {
    icc: Option<Vec<u8>>,
    exif: Option<Vec<u8>>,
}

/// The picture decoded and turned upright, with its colour profile and (when kept) its EXIF data, the turn taken
/// out of it.
fn decoded(bytes: &[u8], name: &str, keep: bool) -> Result<(RgbaImage, Carried), String> {
    let format = container::sniff(bytes, name)?;
    let mut decoder = decoder(bytes, format, name)?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let icc = decoder.icc_profile().ok().flatten();
    let exif = if keep {
        decoder.exif_metadata().ok().flatten().map(|mut exif| {
            // Turned upright here: the data no longer says to turn it.
            let _ = Orientation::remove_from_exif_chunk(&mut exif);
            exif
        })
    } else {
        None
    };
    let mut picture = DynamicImage::from_decoder(decoder).map_err(|e| said(e, name))?;
    picture.apply_orientation(orientation);
    Ok((picture.into_rgba8(), Carried { icc, exif }))
}

/// Each action done to the picture, in order; then written.
fn make(job: &Job, deadline: Deadline) -> Result<Outcome, String> {
    let format_in = container::sniff(&job.bytes, &job.name)?;
    let (mut picture, carried) = decoded(&job.bytes, &job.name, job.keep_metadata)?;
    deadline.check()?;
    if job.actions.iter().all(|a| matches!(a, Action::Info)) {
        let scan =
            container::scan(format_in, &job.bytes).map_err(|e| format!("{} is damaged: {e}", job.name))?;
        return Ok(Outcome::Info(Info {
            width: picture.width(),
            height: picture.height(),
            format: format_in,
            transparent: pixels::transparent(&picture),
            animated: scan.animated,
            metadata: scan.metadata,
            location: scan.location,
        }));
    }
    let original = (picture.width(), picture.height(), format_in, job.bytes.len());
    let (mut format, mut quality, mut background) = (format_in, None, WHITE);
    let mut compress = None;
    for action in &job.actions {
        deadline.check()?;
        let (w, h) = picture.dimensions();
        match action {
            Action::Info | Action::StripMetadata => {}
            Action::Resize(r) => {
                if let Some(resized) = geometry::resize(w, h, r)? {
                    if let Some((sw, sh)) = resized.scale_to {
                        picture = pixels::resize(&picture, sw, sh, Filter::Lanczos, deadline)?;
                    }
                    if let Some(cut) = resized.cut {
                        picture = pixels::cut(&picture, cut);
                    }
                }
            }
            Action::Crop(c) => {
                if let Some(a) = geometry::crop(w, h, c)? {
                    picture = pixels::cut(&picture, a);
                }
            }
            Action::Pad(p) => {
                if let Some(((cw, ch), (x, y))) = geometry::pad(w, h, p.ratio) {
                    let mut canvas = match p.fill {
                        Fill::Color(c) => pixels::canvas(cw, ch, c),
                        Fill::Blur => pixels::blurred_cover(&picture, cw, ch, deadline)?,
                    };
                    pixels::lay_over(&mut canvas, &picture, x, y, 1.0);
                    picture = canvas;
                }
            }
            Action::Rotate(d) => {
                picture = match d {
                    90 => image::imageops::rotate90(&picture),
                    180 => image::imageops::rotate180(&picture),
                    _ => image::imageops::rotate270(&picture),
                };
            }
            Action::Convert(c) => {
                (format, quality, background) = (c.format, c.quality, c.background);
            }
            Action::Formats(list) => {
                if !list.contains(&format) {
                    format = Format::Jpeg;
                }
            }
            Action::MostPixels(most) => {
                if let Some((nw, nh)) = geometry::most_pixels(w, h, *most) {
                    picture = pixels::resize(&picture, nw, nh, Filter::Lanczos, deadline)?;
                }
            }
            Action::Overlay(o) => {
                let (logo, _) = decoded(&o.picture, "the overlay picture", false)?;
                let at = geometry::overlay(w, h, logo.dimensions(), o.at, o.size, o.margin);
                let logo = pixels::resize(&logo, at.width, at.height, Filter::Lanczos, deadline)?;
                pixels::lay_over(&mut picture, &logo, at.x, at.y, o.opacity);
            }
            Action::Compress(c) => compress = Some(*c),
        }
    }
    let quality = quality.unwrap_or(QUALITY);
    let (bytes, picture, quality) = match compress {
        None => (
            encode(&picture, format, quality, background, &carried)?,
            picture,
            quality,
        ),
        Some(c) => squeeze(picture, format, quality, background, &carried, c, deadline)?,
    };
    let kept = carried.exif.as_ref().filter(|_| format != Format::Gif);
    Ok(Outcome::Made(Made {
        bytes,
        format,
        width: picture.width(),
        height: picture.height(),
        quality: (format == Format::Jpeg).then_some(quality),
        metadata: kept.is_some(),
        location: kept.is_some_and(|e| container::exif_has_place(e)),
        original,
    }))
}

/// The picture written in `format`; a JPEG at `quality`, its transparent parts made `background`.
fn encode(
    picture: &RgbaImage,
    format: Format,
    quality: u8,
    background: [u8; 4],
    carried: &Carried,
) -> Result<Vec<u8>, String> {
    let (w, h) = picture.dimensions();
    let opaque = !pixels::transparent(picture);
    let failed = |e: ImageError| format!("the picture could not be written as {}: {e}", format.name());
    let mut out = Vec::new();
    match format {
        Format::Jpeg => {
            let rgb = if opaque {
                pixels::opaque_rgb(picture)
            } else {
                pixels::flattened(picture, background)
            };
            let mut encoder = JpegEncoder::new_with_quality(&mut out, quality.clamp(1, 100));
            carry(&mut encoder, carried);
            encoder
                .encode(&rgb, w, h, ExtendedColorType::Rgb8)
                .map_err(failed)?;
        }
        Format::Png | Format::Webp => {
            let rgb;
            let (data, colour): (&[u8], _) = if opaque {
                rgb = pixels::opaque_rgb(picture);
                (&rgb, ExtendedColorType::Rgb8)
            } else {
                (picture.as_raw(), ExtendedColorType::Rgba8)
            };
            if format == Format::Png {
                let mut encoder =
                    PngEncoder::new_with_quality(&mut out, CompressionType::Default, PngFilter::Adaptive);
                carry(&mut encoder, carried);
                encoder.write_image(data, w, h, colour).map_err(failed)?;
            } else {
                let mut encoder = WebPEncoder::new_lossless(&mut out);
                carry(&mut encoder, carried);
                encoder.write_image(data, w, h, colour).map_err(failed)?;
            }
        }
        Format::Gif => {
            GifEncoder::new_with_speed(&mut out, 10)
                .encode(picture.as_raw(), w, h, ExtendedColorType::Rgba8)
                .map_err(failed)?;
        }
    }
    Ok(out)
}

fn carry(encoder: &mut impl ImageEncoder, carried: &Carried) {
    // A format that cannot hold one goes without it.
    if let Some(icc) = &carried.icc {
        encoder.set_icc_profile(icc.clone()).ok();
    }
    if let Some(exif) = &carried.exif {
        encoder.set_exif_metadata(exif.clone()).ok();
    }
}

/// The picture written in at most `c.under` bytes: a JPEG at the highest quality from `start` down to
/// `c.min_quality` that fits; failing that - or for the other formats - made narrower, step by step, down to
/// `c.min_width`. Refused, saying what it came to, when even that does not fit.
fn squeeze(
    base: RgbaImage,
    format: Format,
    start: u8,
    background: [u8; 4],
    carried: &Carried,
    c: Compress,
    deadline: Deadline,
) -> Result<(Vec<u8>, RgbaImage, u8), String> {
    let fits = |b: &[u8]| b.len() as u64 <= c.under;
    let floor = c.min_width.min(base.width());
    let start = start.max(c.min_quality);
    let mut picture = base.clone();
    let mut shrinks = 0;
    loop {
        deadline.check()?;
        let write = |q: u8| encode(&picture, format, q, background, carried);
        let first = write(start)?;
        if fits(&first) {
            return Ok((first, picture, start));
        }
        let mut last = first.len();
        if format == Format::Jpeg && c.min_quality < start {
            let lowest = write(c.min_quality)?;
            if fits(&lowest) {
                // The highest quality that fits, by halves: `lo` fits, `hi` does not.
                let (mut lo, mut hi, mut best) = (c.min_quality, start, lowest);
                while hi - lo > 1 {
                    deadline.check()?;
                    let mid = lo + (hi - lo) / 2;
                    let tried = write(mid)?;
                    if fits(&tried) {
                        (lo, best) = (mid, tried);
                    } else {
                        hi = mid;
                    }
                }
                return Ok((best, picture, lo));
            }
            last = lowest.len();
        }
        let (w, h) = picture.dimensions();
        if w <= floor || shrinks >= SHRINKS {
            let at = if format == Format::Jpeg {
                format!(" and quality {}", c.min_quality)
            } else {
                String::new()
            };
            return Err(format!(
                "compress: the picture cannot be made {} bytes or smaller - at {w}x{h} pixels{at} it is still {last} \
                 bytes; allow a lower min_quality or a smaller min_width (now {floor})",
                c.under
            ));
        }
        // Narrower by the share of bytes still over, and a little more; at least a pixel, never under the floor.
        let scale = ((c.under as f64 / last as f64).sqrt() * 0.95).clamp(0.5, 0.95);
        let narrower = ((f64::from(w) * scale).floor() as u32).clamp(floor, w - 1).max(1);
        let lower = ((f64::from(base.height()) * f64::from(narrower) / f64::from(base.width())).round()
            as u32)
            .max(1);
        picture = pixels::resize(&base, narrower, lower, Filter::Lanczos, deadline)?;
        shrinks += 1;
    }
}
