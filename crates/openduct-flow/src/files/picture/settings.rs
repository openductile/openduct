// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Reading a `picture` step's settings: the file, its actions in order (a preset read as the actions it stands for),
//! the new file's name and whether its metadata is kept - every mistake said where it is, before anything runs.

use openduct_expr::Compiled;
use serde_json::{Map, Value as Json};

use super::{
    Action, Compress, Convert, Corner, Crop, Fill, Fit, Format, Length, MAX_ACTIONS, MAX_SIDE, Overlay, Pad,
    PictureStep, Ratios, Resize, presets,
};
use crate::template::Template;

/// The lowest quality a JPEG is made to fit a size, unless the step says.
pub(super) const MIN_QUALITY: u8 = 60;
/// The narrowest a picture is made to fit a size, unless the step says (the narrowest a phone shows full width).
pub(super) const MIN_WIDTH: u32 = 320;
pub(super) const WHITE: [u8; 4] = [255, 255, 255, 255];

const SETTINGS: &[&str] = &["file", "actions", "name", "keep_metadata"];
const ACTIONS: &str = "info, strip_metadata, resize, crop, pad, rotate, convert, compress, overlay or preset";

fn settings<'a>(v: &'a Json, at: &str, allowed: &[&str]) -> Result<&'a Map<String, Json>, String> {
    let s = v
        .as_object()
        .ok_or_else(|| format!("{at}: its settings ({})", allowed.join(", ")))?;
    match s.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(k) => Err(format!(
            "{at}.{k}: not one of its settings ({})",
            allowed.join(", ")
        )),
        None => Ok(s),
    }
}

/// A whole number from 1 to `most`, given as a number or as its digits.
fn whole(v: &Json, at: &str, most: u64) -> Result<u64, String> {
    let n = match v {
        Json::Number(n) => n.as_u64(),
        Json::String(s) => s.trim().parse().ok(),
        _ => None,
    };
    n.filter(|n| (1..=most).contains(n))
        .ok_or_else(|| format!("{at}: a whole number from 1 to {most}"))
}

fn side(v: &Json, at: &str) -> Result<u32, String> {
    // At most MAX_SIDE: it fits.
    whole(v, at, u64::from(MAX_SIDE)).map(|n| u32::try_from(n).unwrap_or(MAX_SIDE))
}

fn flag(v: Option<&Json>, at: &str) -> Result<bool, String> {
    match v {
        None | Some(Json::Null) => Ok(false),
        Some(Json::Bool(b)) => Ok(*b),
        Some(_) => Err(format!("{at}: true or false")),
    }
}

/// One ratio: `4:5`, `1.91:1`, or a number (`0.8`).
fn one_ratio(text: &str) -> Option<f64> {
    let r = match text.split_once(':') {
        Some((w, h)) => w.trim().parse::<f64>().ok()? / h.trim().parse::<f64>().ok()?,
        None => text.trim().parse().ok()?,
    };
    (r.is_finite() && (0.01..=100.0).contains(&r)).then_some(r)
}

/// A ratio of width to height, or a range of them: `4:5`, `4:5 to 1.91:1`, a number, or a list of two.
fn ratios(v: &Json, at: &str) -> Result<Ratios, String> {
    let bad = || format!("{at}: a width to a height, as \"4:5\", or a range, as \"4:5 to 1.91:1\"");
    let ends: Vec<f64> = match v {
        Json::Number(n) => vec![n.as_f64().ok_or_else(bad)?],
        Json::String(s) => s
            .split(" to ")
            .map(|r| one_ratio(r).ok_or_else(bad))
            .collect::<Result<_, _>>()?,
        Json::Array(list) => list
            .iter()
            .map(|r| match r {
                Json::String(s) => one_ratio(s).ok_or_else(bad),
                Json::Number(n) => n.as_f64().ok_or_else(bad),
                _ => Err(bad()),
            })
            .collect::<Result<_, _>>()?,
        _ => return Err(bad()),
    };
    match ends[..] {
        [one] if (0.01..=100.0).contains(&one) => Ok(Ratios { low: one, high: one }),
        [a, b] if (0.01..=100.0).contains(&a) && (0.01..=100.0).contains(&b) => Ok(Ratios {
            low: a.min(b),
            high: a.max(b),
        }),
        _ => Err(bad()),
    }
}

/// A number of bytes: a number, or with its unit - `500 KB`, `1 MB` (a thousand and a million bytes), `1 MiB`.
fn bytes(v: &Json, at: &str) -> Result<u64, String> {
    let bad = || format!("{at}: a number of bytes, as 1000000, \"800 KB\" or \"1 MB\"");
    let n = match v {
        Json::Number(n) => n.as_f64().ok_or_else(bad)?,
        Json::String(s) => {
            let s = s.trim();
            let split = s.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(s.len());
            let (number, unit) = s.split_at(split);
            let times = match unit.trim().to_ascii_lowercase().as_str() {
                "" | "b" | "bytes" => 1.0,
                "kb" => 1e3,
                "mb" => 1e6,
                "kib" => 1024.0,
                "mib" => 1_048_576.0,
                _ => return Err(bad()),
            };
            number.trim().parse::<f64>().map_err(|_| bad())? * times
        }
        _ => return Err(bad()),
    };
    if !(1.0..=1e12).contains(&n) {
        return Err(bad());
    }
    // Within 1 ..= 1e12: the cast drops only the fraction.
    Ok(n.round() as u64)
}

/// A length: pixels (a number), or a share of a side (`"20%"`).
fn length(v: &Json, at: &str, zero: bool) -> Result<Length, String> {
    let bad = || format!("{at}: pixels, as 40, or a share, as \"5%\"");
    match v {
        Json::String(s) if s.trim().ends_with('%') => {
            let n: f64 = s.trim().trim_end_matches('%').trim().parse().map_err(|_| bad())?;
            if (zero && n == 0.0) || (n > 0.0 && n <= 100.0) {
                Ok(Length::Share(n / 100.0))
            } else {
                Err(bad())
            }
        }
        Json::Number(n) if zero && n.as_u64() == Some(0) => Ok(Length::Pixels(0)),
        _ => side(v, at).map(Length::Pixels).map_err(|_| bad()),
    }
}

/// A colour: `#rgb`, `#rrggbb`, `#rrggbbaa`, white, black or transparent.
fn colour(v: &Json, at: &str) -> Result<[u8; 4], String> {
    let bad = || format!("{at}: a colour, as \"#ffffff\", white, black or transparent");
    let text = v.as_str().ok_or_else(bad)?.trim().to_ascii_lowercase();
    match text.as_str() {
        "white" => return Ok(WHITE),
        "black" => return Ok([0, 0, 0, 255]),
        "transparent" => return Ok([0, 0, 0, 0]),
        _ => {}
    }
    let hex = text.strip_prefix('#').ok_or_else(bad)?;
    let digits: Vec<u8> = hex
        .chars()
        .map(|c| c.to_digit(16).and_then(|d| u8::try_from(d).ok()))
        .collect::<Option<_>>()
        .ok_or_else(bad)?;
    // Each digit is at most 15: a pair is at most 255.
    let digit = |i: usize| digits.get(i).copied().unwrap_or(0);
    let pair = |i: usize| digit(i) * 16 + digit(i + 1);
    match digits.len() {
        3 => Ok([digit(0) * 17, digit(1) * 17, digit(2) * 17, 255]),
        6 => Ok([pair(0), pair(2), pair(4), 255]),
        8 => Ok([pair(0), pair(2), pair(4), pair(6)]),
        _ => Err(bad()),
    }
}

fn format(v: &Json, at: &str) -> Result<Format, String> {
    v.as_str()
        .and_then(Format::parse)
        .ok_or_else(|| format!("{at}: jpeg, png, webp or gif"))
}

fn quality(v: Option<&Json>, at: &str) -> Result<Option<u8>, String> {
    v.filter(|v| !v.is_null())
        .map(|v| whole(v, at, 100).map(|q| u8::try_from(q).unwrap_or(100)))
        .transpose()
}

fn resize(v: &Json, at: &str) -> Result<Resize, String> {
    let s = settings(v, at, &["width", "height", "fit", "enlarge"])?;
    let get = |k: &str| s.get(k).filter(|v| !v.is_null());
    let fit = match get("fit").map(|f| f.as_str().unwrap_or_default()) {
        None | Some("within") => Fit::Within,
        Some("fill") => Fit::Fill,
        Some("exact") => Fit::Exact,
        Some(_) => return Err(format!("{at}.fit: within, fill or exact")),
    };
    let r = Resize {
        width: get("width")
            .map(|w| side(w, &format!("{at}.width")))
            .transpose()?,
        height: get("height")
            .map(|h| side(h, &format!("{at}.height")))
            .transpose()?,
        fit,
        enlarge: flag(get("enlarge"), &format!("{at}.enlarge"))?,
    };
    match (r.fit, r.width, r.height) {
        (Fit::Within, None, None) => Err(format!("{at}: a width, a height or both")),
        (Fit::Fill | Fit::Exact, w, h) if w.is_none() || h.is_none() => Err(format!(
            "{at}: fit {} needs a width and a height",
            if r.fit == Fit::Fill { "fill" } else { "exact" }
        )),
        _ => Ok(r),
    }
}

fn crop(v: &Json, at: &str) -> Result<Crop, String> {
    if !v.is_object() {
        return ratios(v, at).map(Crop::Ratio);
    }
    let s = settings(v, at, &["ratio", "x", "y", "width", "height"])?;
    if let Some(r) = s.get("ratio") {
        if s.len() > 1 {
            return Err(format!(
                "{at}: a ratio, or a box (x, y, width, height) - not both"
            ));
        }
        return ratios(r, &format!("{at}.ratio")).map(Crop::Ratio);
    }
    let corner = |k: &str| match s.get(k) {
        None | Some(Json::Null) => Ok(0),
        Some(Json::Number(n)) if n.as_u64() == Some(0) => Ok(0),
        Some(v) => side(v, &format!("{at}.{k}")),
    };
    let size = |k: &str| {
        s.get(k)
            .ok_or_else(|| format!("{at}.{k}: the box's {k}, in pixels"))
            .and_then(|v| side(v, &format!("{at}.{k}")))
    };
    Ok(Crop::Box {
        x: corner("x")?,
        y: corner("y")?,
        width: size("width")?,
        height: size("height")?,
    })
}

fn pad(v: &Json, at: &str) -> Result<Pad, String> {
    if !v.is_object() {
        return Ok(Pad {
            ratio: ratios(v, at)?,
            fill: Fill::Color(WHITE),
        });
    }
    let s = settings(v, at, &["ratio", "fill"])?;
    let ratio = ratios(
        s.get("ratio")
            .ok_or_else(|| format!("{at}.ratio: the shape to pad to, as \"1:1\""))?,
        &format!("{at}.ratio"),
    )?;
    let fill = match s.get("fill") {
        None | Some(Json::Null) => Fill::Color(WHITE),
        Some(Json::String(f)) if f.trim().eq_ignore_ascii_case("blur") => Fill::Blur,
        Some(c) => Fill::Color(colour(c, &format!("{at}.fill")).map_err(|e| format!("{e}, or blur"))?),
    };
    Ok(Pad { ratio, fill })
}

fn convert(v: &Json, at: &str) -> Result<Convert, String> {
    if !v.is_object() {
        return Ok(Convert {
            format: format(v, at)?,
            quality: None,
            background: WHITE,
        });
    }
    let s = settings(v, at, &["format", "quality", "background"])?;
    let c = Convert {
        format: format(
            s.get("format")
                .ok_or_else(|| format!("{at}.format: jpeg, png, webp or gif"))?,
            &format!("{at}.format"),
        )?,
        quality: quality(s.get("quality"), &format!("{at}.quality"))?,
        background: match s.get("background") {
            None | Some(Json::Null) => WHITE,
            Some(c) => colour(c, &format!("{at}.background"))?,
        },
    };
    if c.quality.is_some() && c.format != Format::Jpeg {
        return Err(format!(
            "{at}.quality: a JPEG's alone (PNG, lossless WebP and GIF lose nothing)"
        ));
    }
    Ok(c)
}

fn compress(v: &Json, at: &str) -> Result<Compress, String> {
    if !v.is_object() {
        return Ok(Compress {
            under: bytes(v, at)?,
            min_quality: MIN_QUALITY,
            min_width: MIN_WIDTH,
        });
    }
    let s = settings(v, at, &["under", "min_quality", "min_width"])?;
    Ok(Compress {
        under: bytes(
            s.get("under")
                .ok_or_else(|| format!("{at}.under: the size, as \"1 MB\""))?,
            &format!("{at}.under"),
        )?,
        min_quality: quality(s.get("min_quality"), &format!("{at}.min_quality"))?.unwrap_or(MIN_QUALITY),
        min_width: match s.get("min_width") {
            None | Some(Json::Null) => MIN_WIDTH,
            Some(w) => side(w, &format!("{at}.min_width"))?,
        },
    })
}

fn overlay<E>(v: &Json, at: &str, expression: &E) -> Result<Overlay<Compiled>, String>
where
    E: Fn(&Json, &str) -> Result<Compiled, String>,
{
    let s = settings(v, at, &["picture", "at", "size", "margin", "opacity"])?;
    let picture = expression(
        s.get("picture")
            .ok_or_else(|| format!("{at}.picture: the picture laid over, as '{{{{ steps.logo.body }}}}'"))?,
        &format!("{at}.picture"),
    )?;
    let place = match s.get("at").and_then(Json::as_str).unwrap_or("bottom_right") {
        "top_left" => Corner::TopLeft,
        "top_right" => Corner::TopRight,
        "bottom_left" => Corner::BottomLeft,
        "bottom_right" => Corner::BottomRight,
        "center" | "centre" => Corner::Center,
        _ => {
            return Err(format!(
                "{at}.at: top_left, top_right, bottom_left, bottom_right or center"
            ));
        }
    };
    let opacity = match s.get("opacity") {
        None | Some(Json::Null) => 1.0,
        Some(o) => o
            .as_f64()
            .filter(|o| *o > 0.0 && *o <= 1.0)
            .ok_or_else(|| format!("{at}.opacity: more than 0, at most 1"))?,
    };
    Ok(Overlay {
        picture,
        at: place,
        size: match s.get("size") {
            None | Some(Json::Null) => Length::Share(0.2),
            Some(l) => length(l, &format!("{at}.size"), false)?,
        },
        margin: match s.get("margin") {
            None | Some(Json::Null) => Length::Share(0.03),
            Some(l) => length(l, &format!("{at}.margin"), true)?,
        },
        // A share from 0 to 1: as a float it loses nothing that shows.
        opacity: opacity as f32,
    })
}

/// One action of the list: one or, for a preset, the several it stands for.
fn action<E>(item: &Json, at: &str, expression: &E) -> Result<Vec<Action<Compiled>>, String>
where
    E: Fn(&Json, &str) -> Result<Compiled, String>,
{
    let (kind, v) = match item {
        Json::String(k) => (k.as_str(), &Json::Null),
        Json::Object(o) if o.len() == 1 => match o.iter().next() {
            Some((k, v)) => (k.as_str(), v),
            None => return Err(format!("{at}: one of {ACTIONS}")),
        },
        _ => {
            return Err(format!(
                "{at}: one action, as {{ resize: {{ width: 1080 }} }} - one of {ACTIONS}"
            ));
        }
    };
    let here = format!("{at}.{kind}");
    let needs = |v: &Json| {
        if v.is_null() {
            Err(format!("{here}: its settings"))
        } else {
            Ok(())
        }
    };
    let one = match kind {
        "info" | "strip_metadata" => {
            if !matches!(v, Json::Null | Json::Bool(true)) {
                return Err(format!("{here}: no settings"));
            }
            if kind == "info" {
                Action::Info
            } else {
                Action::StripMetadata
            }
        }
        "resize" => {
            needs(v)?;
            Action::Resize(resize(v, &here)?)
        }
        "crop" => {
            needs(v)?;
            Action::Crop(crop(v, &here)?)
        }
        "pad" => {
            needs(v)?;
            Action::Pad(pad(v, &here)?)
        }
        "rotate" => {
            let degrees = match v.as_i64() {
                Some(90) => 90,
                Some(180) => 180,
                Some(270 | -90) => 270,
                _ => return Err(format!("{here}: 90, 180 or 270 (degrees, clockwise)")),
            };
            Action::Rotate(degrees)
        }
        "convert" => {
            needs(v)?;
            Action::Convert(convert(v, &here)?)
        }
        "compress" => {
            needs(v)?;
            Action::Compress(compress(v, &here)?)
        }
        "overlay" => {
            needs(v)?;
            Action::Overlay(overlay(v, &here, expression)?)
        }
        "preset" => {
            let name = v.as_str().unwrap_or_default().trim().to_ascii_lowercase();
            return presets::actions(&name).ok_or_else(|| format!("{here}: one of {}", presets::names()));
        }
        other => return Err(format!("{at}: {other} is not an action: {ACTIONS}")),
    };
    Ok(vec![one])
}

/// Reads a `picture` step: `{file, actions, name, keep_metadata}`, or a file alone (its details).
pub(crate) fn read<E, T>(body: &Json, at: &str, expression: E, template: T) -> Result<PictureStep, String>
where
    E: Fn(&Json, &str) -> Result<Compiled, String>,
    T: Fn(&Json, &str) -> Result<Template, String>,
{
    if body.is_string() {
        return Ok(PictureStep {
            file: expression(body, at)?,
            actions: Vec::new(),
            name: None,
            keep_metadata: false,
        });
    }
    let s = settings(body, at, SETTINGS)?;
    let file = expression(
        s.get("file")
            .ok_or_else(|| format!("{at}.file: the picture, as '{{{{ value.photo }}}}'"))?,
        &format!("{at}.file"),
    )?;
    let keep_metadata = flag(s.get("keep_metadata"), &format!("{at}.keep_metadata"))?;
    let mut actions = Vec::new();
    match s.get("actions") {
        None | Some(Json::Null) => {}
        Some(Json::Array(list)) => {
            for (i, item) in list.iter().enumerate() {
                actions.extend(action(item, &format!("{at}.actions[{i}]"), &expression)?);
            }
        }
        Some(_) => {
            return Err(format!(
                "{at}.actions: a list, as [{{ resize: {{ width: 1080 }} }}, {{ convert: jpeg }}]"
            ));
        }
    }
    let place = format!("{at}.actions");
    if actions.len() > MAX_ACTIONS {
        return Err(format!(
            "{place}: at most {MAX_ACTIONS} (a preset counts as the actions it stands for)"
        ));
    }
    if actions.len() > 1 && actions.iter().any(|a| matches!(a, Action::Info)) {
        return Err(format!(
            "{place}: info reads a picture's details, alone - a step that changes it gives its size and format too"
        ));
    }
    if keep_metadata && actions.iter().any(|a| matches!(a, Action::StripMetadata)) {
        return Err(format!(
            "{place}: strip_metadata and keep_metadata: true say the opposite"
        ));
    }
    let compressing = actions
        .iter()
        .filter(|a| matches!(a, Action::Compress(_)))
        .count();
    if compressing > 1 || (compressing == 1 && !matches!(actions.last(), Some(Action::Compress(_)))) {
        return Err(format!(
            "{place}: compress comes once, last - it works on the picture as it is written (a preset that limits \
             the size compresses, so it is last too)"
        ));
    }
    Ok(PictureStep {
        file,
        actions,
        name: s
            .get("name")
            .map(|v| template(v, &format!("{at}.name")))
            .transpose()?,
        keep_metadata,
    })
}

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;
