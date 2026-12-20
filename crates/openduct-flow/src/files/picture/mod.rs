// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The `picture` step: a picture of the run made again - turned upright, cropped, padded, resized, given a logo,
//! written as JPEG, PNG, WebP or GIF and made smaller than a number of bytes - with its metadata (the place it was
//! taken, the camera, the time) left out unless the workflow keeps it; or only its details read.
//!
//! JPEG, PNG, WebP and GIF are read (a moving GIF or WebP as its first frame); nothing else is - not HEIC or AVIF,
//! whose decoders need C code or large libraries. A picture is bounded before it is decoded (its file, its pixels,
//! the memory decoding takes) and so is every picture made from it; the work is done off the run's own thread within
//! a time, and the picture steps of a machine hold only so many pixels at a time, a step waiting for room.
//!
//! A step that changes nothing in the pixels - a picture already small enough, or only its metadata to go - gives
//! the same picture with its metadata cut out of the file, never decoded and written again: no quality lost, a
//! moving GIF still moving.

use std::sync::Arc;

use openduct_expr::{Compiled, Env, Record, Value};

use super::RunFiles;
use crate::run::Effects;
use crate::template::Template;

mod container;
mod geometry;
mod pixels;
mod presets;
mod settings;
mod work;

#[cfg(test)]
mod tests;

pub(crate) use settings::read;

/// The most pixels a picture read or made may have.
pub const MAX_PIXELS: u64 = 50_000_000;
/// The longest side a picture read or made may have.
pub const MAX_SIDE: u32 = 20_000;
/// The most actions one step takes.
pub const MAX_ACTIONS: usize = 20;
/// The quality a JPEG is written at when the step does not say.
pub const QUALITY: u8 = 90;

/// A picture's format: the four read and written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Jpeg,
    Png,
    Webp,
    Gif,
}

impl Format {
    pub(crate) fn parse(text: &str) -> Option<Self> {
        Some(match text.trim().to_ascii_lowercase().as_str() {
            "jpeg" | "jpg" => Self::Jpeg,
            "png" => Self::Png,
            "webp" => Self::Webp,
            "gif" => Self::Gif,
            _ => return None,
        })
    }

    /// Its name in a step's result: `jpeg`, `png`, `webp` or `gif`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Jpeg => "jpeg",
            Self::Png => "png",
            Self::Webp => "webp",
            Self::Gif => "gif",
        }
    }

    pub(crate) fn media_type(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
            Self::Webp => "image/webp",
            Self::Gif => "image/gif",
        }
    }

    pub(crate) fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::Webp => "webp",
            Self::Gif => "gif",
        }
    }
}

/// A `picture` step, as read.
#[derive(Debug, Clone)]
pub struct PictureStep {
    /// The picture: a file of the run.
    pub file: Compiled,
    /// What is done to it, in order; none: its details only.
    pub actions: Vec<Action<Compiled>>,
    /// The new file's name; by default the picture's own, with the extension of its format.
    pub name: Option<Template>,
    /// Its EXIF data kept (turned upright) when it is written again; left out unless this says.
    pub keep_metadata: bool,
}

/// A width over a height, or a range of them (`low` = `high` for one ratio).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ratios {
    pub low: f64,
    pub high: f64,
}

/// How a picture is resized into a box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// As large as fits within the box, its shape kept.
    Within,
    /// The whole box covered, its shape kept, and what is over cut off, centred.
    Fill,
    /// Exactly the box, stretched if its shape differs.
    Exact,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Resize {
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fit: Fit,
    /// Made larger when the box is larger than the picture; never unless this says.
    pub enlarge: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Crop {
    /// A box of the picture, in pixels from its top left.
    Box { x: u32, y: u32, width: u32, height: u32 },
    /// The largest centred part whose shape is within the ratios.
    Ratio(Ratios),
}

/// What fills a padded picture's new space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fill {
    /// A colour, as red, green, blue and alpha.
    Color([u8; 4]),
    /// The picture itself, enlarged to cover the space and blurred.
    Blur,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pad {
    pub ratio: Ratios,
    pub fill: Fill,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Convert {
    pub format: Format,
    /// A JPEG's quality, 1 to 100; [`QUALITY`] when not said.
    pub quality: Option<u8>,
    /// What a transparent part becomes in a JPEG (which has none): white unless said.
    pub background: [u8; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Compress {
    /// The file made is smaller than this many bytes.
    pub under: u64,
    /// A JPEG's quality is lowered no further than this.
    pub min_quality: u8,
    /// The picture is made no narrower than this (nor than it is).
    pub min_width: u32,
}

/// A length on a picture: pixels, or a share of a side.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Length {
    Pixels(u32),
    Share(f64),
}

/// Where an overlay goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Center,
}

/// A second picture - a logo - put over the first.
#[derive(Debug, Clone)]
pub struct Overlay<P> {
    /// The picture put over: an expression as read, its bytes as run.
    pub picture: P,
    pub at: Corner,
    /// Its width: pixels, or a share of the picture's width.
    pub size: Length,
    /// Its distance from the edges: pixels, or a share of the picture's shorter side.
    pub margin: Length,
    /// 0 to 1: how much of it shows.
    pub opacity: f32,
}

/// One thing done to a picture. `P` is how an overlay's picture is given: an expression as read, its bytes as run.
#[derive(Debug, Clone)]
pub enum Action<P> {
    /// Its details only: width, height, format, size, transparency, metadata.
    Info,
    /// Its metadata left out - as it is unless `keep_metadata`: said for a step that does nothing else.
    StripMetadata,
    Resize(Resize),
    Crop(Crop),
    Pad(Pad),
    /// Turned clockwise: 90, 180 or 270 degrees.
    Rotate(u16),
    Convert(Convert),
    /// Made smaller than a number of bytes: always the last action.
    Compress(Compress),
    Overlay(Overlay<P>),
    /// A preset's: written as JPEG unless it is one of these formats.
    Formats(&'static [Format]),
    /// A preset's: made smaller until it has at most this many pixels.
    MostPixels(u64),
}

impl<P> Action<P> {
    /// The same action with another kind of overlay picture; `None` for an overlay.
    fn plain<Q>(&self) -> Option<Action<Q>> {
        Some(match self {
            Self::Info => Action::Info,
            Self::StripMetadata => Action::StripMetadata,
            Self::Resize(r) => Action::Resize(*r),
            Self::Crop(c) => Action::Crop(*c),
            Self::Pad(p) => Action::Pad(*p),
            Self::Rotate(d) => Action::Rotate(*d),
            Self::Convert(c) => Action::Convert(*c),
            Self::Compress(c) => Action::Compress(*c),
            Self::Formats(f) => Action::Formats(f),
            Self::MostPixels(n) => Action::MostPixels(*n),
            Self::Overlay(_) => return None,
        })
    }
}

impl PictureStep {
    /// Runs the step: the new picture's file and what it is, or the picture's details.
    pub(crate) async fn run(
        &self,
        effects: &dyn Effects,
        files: &RunFiles,
        env: &Env<'_>,
    ) -> Result<Value, String> {
        let given = self.file.evaluate(env).map_err(|e| format!("file: {e}"))?;
        let file = files
            .read(effects, &given)
            .await
            .map_err(|e| format!("file: {e}"))?;
        let mut actions = Vec::with_capacity(self.actions.len());
        for (i, action) in self.actions.iter().enumerate() {
            actions.push(match (action.plain(), action) {
                (Some(plain), _) => plain,
                (None, Action::Overlay(o)) => {
                    let at = format!("actions[{i}].overlay.picture");
                    let logo = o.picture.evaluate(env).map_err(|e| format!("{at}: {e}"))?;
                    let logo = files
                        .read(effects, &logo)
                        .await
                        .map_err(|e| format!("{at}: {e}"))?;
                    Action::Overlay(Overlay {
                        picture: logo.bytes,
                        at: o.at,
                        size: o.size,
                        margin: o.margin,
                        opacity: o.opacity,
                    })
                }
                (None, _) => return Err("an action could not be read".to_owned()),
            });
        }
        let name = file.name.clone();
        let job = work::Job {
            bytes: Arc::clone(&file.bytes),
            name: name.clone(),
            actions,
            keep_metadata: self.keep_metadata,
        };
        match work::run(job).await? {
            work::Outcome::Info(info) => Ok(info.value(&name, file.bytes.len())),
            work::Outcome::Made(mut made) => {
                let named = match &self.name {
                    Some(t) => t.render(env).map_err(|e| format!("name: {e}"))?,
                    None => renamed(&name, made.format),
                };
                let bytes = std::mem::take(&mut made.bytes);
                let size = bytes.len();
                if size > super::MAX_FILE {
                    return Err(format!(
                        "the picture made is {size} bytes as {}: more than a file may be ({} bytes) - make it \
                         smaller (resize, compress) or write it as JPEG",
                        made.format.name(),
                        super::MAX_FILE
                    ));
                }
                let file_value = files
                    .make(effects, &named, made.format.media_type(), bytes)
                    .await?;
                let Value::Record(fields) = file_value else {
                    return Err("the picture could not be kept".to_owned());
                };
                let mut out: Record = (*fields).clone();
                made.describe(&mut out);
                Ok(Value::record(out))
            }
        }
    }
}

/// A file's name with the extension of `format` in place of its own.
fn renamed(name: &str, format: Format) -> String {
    let stem = match name.rsplit_once('.') {
        Some((stem, extension))
            if !stem.is_empty()
                && extension.len() <= 5
                && extension.chars().all(|c| c.is_ascii_alphanumeric()) =>
        {
            stem
        }
        _ => name,
    };
    format!("{stem}.{}", format.extension())
}
