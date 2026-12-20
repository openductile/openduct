// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Work on a picture's pixels, eight bits a channel, red, green, blue and alpha: resizing, a blurred backdrop, one
//! picture over another, transparency made a colour.
//!
//! Resizing is OpenDuct's own: Lanczos (three lobes) one direction at a time, through a picture of whole bytes, the
//! narrower way round first - so it holds at most the picture, the half-made one and the result, never a copy in
//! floating point four times the size. A picture made much smaller is first averaged down in blocks, which is as
//! good and far quicker; one with transparent parts is resized with its colours weighted by their alpha, so no dark
//! fringe shows round them. Every row checks the time left.

use std::time::Instant;

use image::{Rgba, RgbaImage};

use super::geometry::{self, Area};
use super::{Crop, Ratios};

/// When the step's work must be done by.
#[derive(Debug, Clone, Copy)]
pub(super) struct Deadline(pub Instant);

impl Deadline {
    pub(super) fn check(self) -> Result<(), String> {
        if Instant::now() > self.0 {
            Err(format!(
                "the picture took more than {}s",
                super::work::WORK_TIME.as_secs()
            ))
        } else {
            Ok(())
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Filter {
    /// Sharp: for the picture itself.
    Lanczos,
    /// Soft: for a backdrop made large from a few pixels.
    Triangle,
}

impl Filter {
    fn reach(self) -> f64 {
        match self {
            Self::Lanczos => 3.0,
            Self::Triangle => 1.0,
        }
    }

    fn weight(self, x: f64) -> f64 {
        let x = x.abs();
        match self {
            Self::Lanczos if x < 3.0 => sinc(x) * sinc(x / 3.0),
            Self::Triangle if x < 1.0 => 1.0 - x,
            _ => 0.0,
        }
    }
}

fn sinc(x: f64) -> f64 {
    if x < 1e-9 {
        1.0
    } else {
        let a = x * std::f64::consts::PI;
        a.sin() / a
    }
}

/// The source pixels one pixel of the result is made of: the first, and each one's weight.
struct Taps {
    start: usize,
    weights: Vec<f32>,
}

fn taps(from: usize, to: usize, filter: Filter) -> Vec<Taps> {
    let scale = from as f64 / to.max(1) as f64;
    let wide = scale.max(1.0);
    let reach = filter.reach() * wide;
    (0..to)
        .map(|i| {
            let centre = (i as f64 + 0.5) * scale;
            let left = (centre - reach).floor().max(0.0) as usize;
            let left = left.min(from.saturating_sub(1));
            let right = ((centre + reach).ceil().max(0.0) as usize).clamp(left + 1, from.max(left + 1));
            let mut weights: Vec<f32> = (left..right)
                .map(|j| filter.weight((j as f64 + 0.5 - centre) / wide) as f32)
                .collect();
            let sum: f32 = weights.iter().sum();
            if sum.abs() > f32::EPSILON {
                weights.iter_mut().for_each(|w| *w /= sum);
            } else {
                let even = 1.0 / weights.len().max(1) as f32;
                weights.iter_mut().for_each(|w| *w = even);
            }
            Taps { start: left, weights }
        })
        .collect()
}

fn byte(v: f32) -> u8 {
    // Clamped to 0 ..= 255 first: the cast keeps it.
    v.round().clamp(0.0, 255.0) as u8
}

/// Each row made `taps.len()` pixels wide.
fn across(src: &[u8], width: usize, taps: &[Taps], deadline: Deadline) -> Result<Vec<u8>, String> {
    let stride = taps.len() * 4;
    let rows = src.len() / (width * 4).max(1);
    let mut out = vec![0u8; stride * rows];
    for (row, made) in src.chunks_exact(width * 4).zip(out.chunks_exact_mut(stride)) {
        deadline.check()?;
        for (tap, px) in taps.iter().zip(made.as_chunks_mut::<4>().0) {
            let mut sum = [0f32; 4];
            let span = row
                .get(tap.start * 4..(tap.start + tap.weights.len()) * 4)
                .unwrap_or_default();
            for (p, w) in span.as_chunks::<4>().0.iter().zip(&tap.weights) {
                for (s, v) in sum.iter_mut().zip(p) {
                    *s += f32::from(*v) * w;
                }
            }
            for (o, s) in px.iter_mut().zip(sum) {
                *o = byte(s);
            }
        }
    }
    Ok(out)
}

/// The picture made `taps.len()` rows high.
fn down(src: &[u8], width: usize, taps: &[Taps], deadline: Deadline) -> Result<Vec<u8>, String> {
    let stride = width * 4;
    let mut out = vec![0u8; stride * taps.len()];
    let mut sum = vec![0f32; stride];
    for (tap, made) in taps.iter().zip(out.chunks_exact_mut(stride)) {
        deadline.check()?;
        sum.fill(0.0);
        let rows = src
            .get(tap.start * stride..(tap.start + tap.weights.len()) * stride)
            .unwrap_or_default();
        for (row, w) in rows.chunks_exact(stride).zip(&tap.weights) {
            for (s, v) in sum.iter_mut().zip(row) {
                *s += f32::from(*v) * w;
            }
        }
        for (o, s) in made.iter_mut().zip(&sum) {
            *o = byte(*s);
        }
    }
    Ok(out)
}

/// The average of each block of `kx` x `ky` pixels (those at the edges as large as they are).
fn averaged(src: &[u8], width: usize, height: usize, kx: usize, ky: usize) -> (Vec<u8>, usize, usize) {
    let (w, h) = (width.div_ceil(kx), height.div_ceil(ky));
    let mut out = vec![0u8; w * h * 4];
    let mut sums = vec![0u32; w * 4];
    for (by, made) in out.chunks_exact_mut(w * 4).enumerate() {
        sums.fill(0);
        let (top, bottom) = (by * ky, (by * ky + ky).min(height));
        for row in src
            .get(top * width * 4..bottom * width * 4)
            .unwrap_or_default()
            .chunks_exact(width * 4)
        {
            for (x, p) in row.as_chunks::<4>().0.iter().enumerate() {
                if let Some(s) = sums.get_mut((x / kx) * 4..(x / kx) * 4 + 4) {
                    for (s, v) in s.iter_mut().zip(p) {
                        *s += u32::from(*v);
                    }
                }
            }
        }
        for (bx, (px, s)) in made
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(sums.as_chunks::<4>().0)
            .enumerate()
        {
            let cols = (bx * kx + kx).min(width) - bx * kx;
            let n = u32::try_from(cols * (bottom - top)).unwrap_or(1).max(1);
            for (o, s) in px.iter_mut().zip(s) {
                *o = u8::try_from((s + n / 2) / n).unwrap_or(255);
            }
        }
    }
    (out, w, h)
}

/// Colours weighted by their alpha, so a transparent pixel's colour counts for nothing when pixels are mixed.
fn premultiply(data: &mut [u8]) {
    for [r, g, b, a] in data.as_chunks_mut::<4>().0 {
        let alpha = u16::from(*a);
        for c in [r, g, b] {
            *c = u8::try_from((u16::from(*c) * alpha + 127) / 255).unwrap_or(255);
        }
    }
}

fn unpremultiply(data: &mut [u8]) {
    for [r, g, b, a] in data.as_chunks_mut::<4>().0 {
        if *a > 0 && *a < 255 {
            let alpha = u32::from(*a);
            for c in [r, g, b] {
                *c = u8::try_from(((u32::from(*c) * 255 + alpha / 2) / alpha).min(255)).unwrap_or(255);
            }
        }
    }
}

/// Whether any pixel is not wholly opaque.
pub(super) fn transparent(picture: &RgbaImage) -> bool {
    picture
        .as_raw()
        .as_chunks::<4>()
        .0
        .iter()
        .any(|[.., a]| *a != 255)
}

/// The picture made `width` x `height`.
pub(super) fn resize(
    picture: &RgbaImage,
    width: u32,
    height: u32,
    filter: Filter,
    deadline: Deadline,
) -> Result<RgbaImage, String> {
    let (w, h) = (picture.width() as usize, picture.height() as usize);
    let (nw, nh) = (width.max(1) as usize, height.max(1) as usize);
    if (w, h) == (nw, nh) {
        return Ok(picture.clone());
    }
    let alpha = transparent(picture);
    let mut owned: Option<Vec<u8>> = None;
    if alpha {
        let mut weighted = picture.as_raw().clone();
        premultiply(&mut weighted);
        owned = Some(weighted);
    }
    let (mut w, mut h) = (w, h);
    // Much smaller: blocks averaged first, to within twice the size wanted.
    let (kx, ky) = ((w / nw / 2).max(1), (h / nh / 2).max(1));
    if kx > 1 || ky > 1 {
        let (fewer, fw, fh) = averaged(owned.as_deref().unwrap_or(picture.as_raw()), w, h, kx, ky);
        (owned, w, h) = (Some(fewer), fw, fh);
        deadline.check()?;
    }
    let data: &[u8] = owned.as_deref().unwrap_or(picture.as_raw());
    let (along, then) = (taps(w, nw, filter), taps(h, nh, filter));
    let mut done = if nw * h <= w * nh {
        let wide = across(data, w, &along, deadline)?;
        down(&wide, nw, &then, deadline)?
    } else {
        let tall = down(data, w, &then, deadline)?;
        across(&tall, w, &along, deadline)?
    };
    if alpha {
        unpremultiply(&mut done);
    }
    RgbaImage::from_raw(width.max(1), height.max(1), done)
        .ok_or_else(|| "the picture could not be resized".to_owned())
}

/// A part of the picture, as a picture of its own.
pub(super) fn cut(picture: &RgbaImage, area: Area) -> RgbaImage {
    image::imageops::crop_imm(picture, area.x, area.y, area.width, area.height).to_image()
}

/// The picture, its shape changed to the canvas's, enlarged to cover `width` x `height` and blurred.
pub(super) fn blurred_cover(
    picture: &RgbaImage,
    width: u32,
    height: u32,
    deadline: Deadline,
) -> Result<RgbaImage, String> {
    let shape = f64::from(width) / f64::from(height);
    let part = geometry::crop(
        picture.width(),
        picture.height(),
        &Crop::Ratio(Ratios {
            low: shape,
            high: shape,
        }),
    )?;
    let part = part.map(|area| cut(picture, area));
    let from = part.as_ref().unwrap_or(picture);
    // A few pixels across, smoothed, then stretched over the canvas: a blur that costs almost nothing.
    let small = resize(
        from,
        (width / 24).max(1),
        (height / 24).max(1),
        Filter::Lanczos,
        deadline,
    )?;
    let small = box_blur(&small, 2);
    resize(&small, width, height, Filter::Triangle, deadline)
}

/// Each pixel the average of those within `radius` of it, across and then down.
fn box_blur(picture: &RgbaImage, radius: usize) -> RgbaImage {
    let (w, h) = (picture.width() as usize, picture.height() as usize);
    let pass = |src: &[u8], step: usize, count: usize, lines: usize, line_step: usize| -> Vec<u8> {
        let mut out = src.to_vec();
        for line in 0..lines {
            for i in 0..count {
                let (from, to) = (i.saturating_sub(radius), (i + radius).min(count - 1));
                let mut sum = [0u32; 4];
                for j in from..=to {
                    let at = line * line_step + j * step;
                    if let Some(p) = src.get(at..at + 4) {
                        for (s, v) in sum.iter_mut().zip(p) {
                            *s += u32::from(*v);
                        }
                    }
                }
                let n = u32::try_from(to - from + 1).unwrap_or(1);
                let at = line * line_step + i * step;
                if let Some(p) = out.get_mut(at..at + 4) {
                    for (o, s) in p.iter_mut().zip(sum) {
                        *o = u8::try_from((s + n / 2) / n).unwrap_or(255);
                    }
                }
            }
        }
        out
    };
    let across = pass(picture.as_raw(), 4, w, h, w * 4);
    let both = pass(&across, w * 4, h, w, 4);
    RgbaImage::from_raw(picture.width(), picture.height(), both).unwrap_or_else(|| picture.clone())
}

/// `top` laid over `base` with its top left at `x`, `y`, its alpha (times `opacity`) saying how much shows.
pub(super) fn lay_over(base: &mut RgbaImage, top: &RgbaImage, x: u32, y: u32, opacity: f32) {
    let (bw, tw) = (base.width() as usize, top.width() as usize);
    let (x, y) = (x as usize, y as usize);
    let width = tw.min(bw.saturating_sub(x));
    let raw: &mut [u8] = base;
    let base_rows = raw.chunks_exact_mut(bw * 4).skip(y);
    for (row, over) in base_rows.zip(top.as_raw().chunks_exact(tw * 4)) {
        let (Some(row), Some(over)) = (row.get_mut(x * 4..(x + width) * 4), over.get(..width * 4)) else {
            continue;
        };
        for ([dr, dg, db, da], [sr, sg, sb, sa]) in
            row.as_chunks_mut::<4>().0.iter_mut().zip(over.as_chunks::<4>().0)
        {
            let a = f32::from(*sa) / 255.0 * opacity;
            if a <= 0.0 {
                continue;
            }
            let under = f32::from(*da) / 255.0 * (1.0 - a);
            let out = a + under;
            for (c, v) in [(dr, sr), (dg, sg), (db, sb)] {
                *c = byte((f32::from(*v) * a + f32::from(*c) * under) / out);
            }
            *da = byte(out * 255.0);
        }
    }
}

/// A canvas of one colour.
pub(super) fn canvas(width: u32, height: u32, colour: [u8; 4]) -> RgbaImage {
    RgbaImage::from_pixel(width, height, Rgba(colour))
}

/// The picture's red, green and blue, its transparent parts made `background`: what a JPEG, which has no alpha,
/// holds.
pub(super) fn flattened(picture: &RgbaImage, background: [u8; 4]) -> Vec<u8> {
    let mut out = Vec::with_capacity(picture.as_raw().len() / 4 * 3);
    for [r, g, b, a] in picture.as_raw().as_chunks::<4>().0 {
        let a = f32::from(*a) / 255.0;
        for (v, bg) in [r, g, b].into_iter().zip(background) {
            out.push(byte(f32::from(*v) * a + f32::from(bg) * (1.0 - a)));
        }
    }
    out
}

/// The picture's red, green and blue alone (it has no transparency).
pub(super) fn opaque_rgb(picture: &RgbaImage) -> Vec<u8> {
    let mut out = Vec::with_capacity(picture.as_raw().len() / 4 * 3);
    for [r, g, b, _] in picture.as_raw().as_chunks::<4>().0 {
        out.extend([*r, *g, *b]);
    }
    out
}
