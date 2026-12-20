// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The sizes and boxes each action makes, worked out from a picture's size alone: the same numbers decide, before a
//! picture is decoded, whether the step changes it and how large it grows - and then where its pixels go.

use super::{Corner, Crop, Fit, Length, MAX_PIXELS, MAX_SIDE, Ratios, Resize};

/// A part of a picture: its left, top, width and height.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Area {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// What a resize does: scale to a size, then (for `fill`) cut out a box of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Resized {
    pub scale_to: Option<(u32, u32)>,
    pub cut: Option<Area>,
}

/// A picture made may have at most [`MAX_SIDE`] a side and [`MAX_PIXELS`] in all.
pub(super) fn allowed(width: u32, height: u32, what: &str) -> Result<(), String> {
    if width == 0 || height == 0 {
        return Err(format!("{what} would have no pixels"));
    }
    if width > MAX_SIDE || height > MAX_SIDE || u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(format!(
            "{what} would be {width}x{height} pixels: at most {MAX_PIXELS} pixels and {MAX_SIDE} a side"
        ));
    }
    Ok(())
}

fn ratio(width: u32, height: u32) -> f64 {
    f64::from(width) / f64::from(height.max(1))
}

/// A whole number of pixels from a computed one, at least 1 and at most [`MAX_SIDE`] + 1 (so a size too large is
/// still refused by [`allowed`]).
fn pixels(value: f64) -> u32 {
    if value.is_nan() || value < 1.0 {
        1
    } else if value > f64::from(MAX_SIDE) {
        MAX_SIDE + 1
    } else {
        // Within 1 ..= MAX_SIDE: the cast drops only the fraction.
        value as u32
    }
}

/// The centred box of a `width` x `height` picture with this size.
fn centred(width: u32, height: u32, w: u32, h: u32) -> Area {
    Area {
        x: (width.saturating_sub(w)) / 2,
        y: (height.saturating_sub(h)) / 2,
        width: w.min(width),
        height: h.min(height),
    }
}

/// The part a crop keeps; `None` when it keeps the whole picture.
pub(super) fn crop(width: u32, height: u32, crop: &Crop) -> Result<Option<Area>, String> {
    let area = match *crop {
        Crop::Box {
            x,
            y,
            width: w,
            height: h,
        } => {
            if x >= width || y >= height {
                return Err(format!(
                    "crop: the box starts at {x},{y}, outside the picture ({width}x{height})"
                ));
            }
            // A box running over the edge is cut at it.
            Area {
                x,
                y,
                width: w.min(width - x),
                height: h.min(height - y),
            }
        }
        Crop::Ratio(Ratios { low, high }) => {
            let r = ratio(width, height);
            if r < low {
                // Too tall: rows go, top and bottom.
                centred(width, height, width, pixels((f64::from(width) / low).floor()))
            } else if r > high {
                // Too wide: columns go, left and right.
                centred(width, height, pixels((f64::from(height) * high).floor()), height)
            } else {
                return Ok(None);
            }
        }
    };
    Ok((area.width != width || area.height != height).then_some(area))
}

/// The canvas a pad makes, and where the picture goes on it; `None` when its shape is within the ratios already.
pub(super) fn pad(width: u32, height: u32, ratios: Ratios) -> Option<((u32, u32), (u32, u32))> {
    let r = ratio(width, height);
    let (w, h) = if r < ratios.low {
        (pixels((f64::from(height) * ratios.low).ceil()), height)
    } else if r > ratios.high {
        (width, pixels((f64::from(width) / ratios.high).ceil()))
    } else {
        return None;
    };
    ((w, h) != (width, height)).then_some(((w, h), ((w - width.min(w)) / 2, (h - height.min(h)) / 2)))
}

/// What a resize does to a `width` x `height` picture; `None` when it leaves it as it is.
pub(super) fn resize(width: u32, height: u32, r: &Resize) -> Result<Option<Resized>, String> {
    let (w, h) = (f64::from(width), f64::from(height));
    let scaled = |s: f64| (pixels((w * s).round()), pixels((h * s).round()));
    match (r.fit, r.width, r.height) {
        (Fit::Within, None, None) => Err("resize: a width, a height or both".to_owned()),
        (Fit::Within, box_w, box_h) => {
            let by_w = box_w.map_or(f64::INFINITY, |b| f64::from(b) / w);
            let by_h = box_h.map_or(f64::INFINITY, |b| f64::from(b) / h);
            let s = by_w.min(by_h);
            if s >= 1.0 && !r.enlarge {
                return Ok(None);
            }
            let to = scaled(s);
            Ok((to != (width, height)).then_some(Resized {
                scale_to: Some(to),
                cut: None,
            }))
        }
        (Fit::Fill, Some(bw), Some(bh)) => {
            let s = (f64::from(bw) / w).max(f64::from(bh) / h);
            if s > 1.0 && !r.enlarge {
                // Not made larger: only cut to the box's shape.
                let wanted = Crop::Ratio(Ratios {
                    low: ratio(bw, bh),
                    high: ratio(bw, bh),
                });
                return Ok(crop(width, height, &wanted)?.map(|cut| Resized {
                    scale_to: None,
                    cut: Some(cut),
                }));
            }
            let (sw, sh) = scaled(s);
            let (sw, sh) = (sw.max(bw), sh.max(bh));
            let to = ((sw, sh) != (width, height)).then_some((sw, sh));
            let cut = ((sw, sh) != (bw, bh)).then(|| centred(sw, sh, bw, bh));
            Ok((to.is_some() || cut.is_some()).then_some(Resized { scale_to: to, cut }))
        }
        (Fit::Exact, Some(bw), Some(bh)) => {
            if (bw > width || bh > height) && !r.enlarge {
                return Err(format!(
                    "resize: the picture is {width}x{height}; {bw}x{bh} would make it larger - set enlarge: true"
                ));
            }
            Ok(((bw, bh) != (width, height)).then_some(Resized {
                scale_to: Some((bw, bh)),
                cut: None,
            }))
        }
        _ => Err("resize: fill and exact need a width and a height".to_owned()),
    }
}

/// The size a picture with more than `most` pixels is made, its shape kept; `None` when it has no more.
pub(super) fn most_pixels(width: u32, height: u32, most: u64) -> Option<(u32, u32)> {
    let have = u64::from(width) * u64::from(height);
    if have <= most {
        return None;
    }
    let s = (most as f64 / have as f64).sqrt();
    let (mut w, mut h) = (
        pixels((f64::from(width) * s).floor()),
        pixels((f64::from(height) * s).floor()),
    );
    while u64::from(w) * u64::from(h) > most && w > 1 && h > 1 {
        if w >= h {
            w -= 1;
        } else {
            h -= 1;
        }
    }
    Some((w, h))
}

/// A length in pixels: as given, or a share of `of`.
fn length(l: Length, of: u32) -> u32 {
    match l {
        Length::Pixels(n) => n,
        Length::Share(s) => pixels((f64::from(of) * s).round()).min(of),
    }
}

/// Where an overlay of `logo` (its width and height) goes on a `width` x `height` picture, and its size.
pub(super) fn overlay(
    width: u32,
    height: u32,
    logo: (u32, u32),
    at: Corner,
    size: Length,
    margin: Length,
) -> Area {
    let (lw, lh) = (logo.0.max(1), logo.1.max(1));
    let mut w = length(size, width).clamp(1, width);
    let mut h = pixels((f64::from(lh) * f64::from(w) / f64::from(lw)).round());
    if h > height {
        h = height;
        w = pixels((f64::from(lw) * f64::from(h) / f64::from(lh)).round()).min(width);
    }
    let m = length(margin, width.min(height));
    let right = width.saturating_sub(w).saturating_sub(m);
    let bottom = height.saturating_sub(h).saturating_sub(m);
    let (x, y) = match at {
        Corner::TopLeft => (m, m),
        Corner::TopRight => (right, m),
        Corner::BottomLeft => (m, bottom),
        Corner::BottomRight => (right, bottom),
        Corner::Center => ((width - w) / 2, (height - h) / 2),
    };
    Area {
        x: x.min(width - w),
        y: y.min(height - h),
        width: w,
        height: h,
    }
}

/// The width and height after turning by `degrees`.
pub(super) fn rotated(width: u32, height: u32, degrees: u16) -> (u32, u32) {
    if degrees == 90 || degrees == 270 {
        (height, width)
    } else {
        (width, height)
    }
}
