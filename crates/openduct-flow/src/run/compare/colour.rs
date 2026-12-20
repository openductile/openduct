// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Colours compared: hex (`#0b5fbf`, `#fff`, with alpha too), `rgb()` and `rgba()`, and the CSS names. Alike when
//! they are the same colour; with `within`, when they are at most that far apart in Oklab - a space in which equal
//! distances look about equally different - counted so that black is 100 from white, and 2 is hard to see.

use openduct_expr::Value;
use rust_decimal::prelude::ToPrimitive;

use crate::data::Within;

/// The CSS colour names, each with its red, green and blue.
const NAMED: &str = "aliceblue f0f8ff antiquewhite faebd7 aqua 00ffff aquamarine 7fffd4 azure f0ffff beige f5f5dc \
    bisque ffe4c4 black 000000 blanchedalmond ffebcd blue 0000ff blueviolet 8a2be2 brown a52a2a burlywood deb887 \
    cadetblue 5f9ea0 chartreuse 7fff00 chocolate d2691e coral ff7f50 cornflowerblue 6495ed cornsilk fff8dc \
    crimson dc143c cyan 00ffff darkblue 00008b darkcyan 008b8b darkgoldenrod b8860b darkgray a9a9a9 \
    darkgreen 006400 darkgrey a9a9a9 darkkhaki bdb76b darkmagenta 8b008b darkolivegreen 556b2f \
    darkorange ff8c00 darkorchid 9932cc darkred 8b0000 darksalmon e9967a darkseagreen 8fbc8f \
    darkslateblue 483d8b darkslategray 2f4f4f darkslategrey 2f4f4f darkturquoise 00ced1 darkviolet 9400d3 \
    deeppink ff1493 deepskyblue 00bfff dimgray 696969 dimgrey 696969 dodgerblue 1e90ff firebrick b22222 \
    floralwhite fffaf0 forestgreen 228b22 fuchsia ff00ff gainsboro dcdcdc ghostwhite f8f8ff gold ffd700 \
    goldenrod daa520 gray 808080 green 008000 greenyellow adff2f grey 808080 honeydew f0fff0 hotpink ff69b4 \
    indianred cd5c5c indigo 4b0082 ivory fffff0 khaki f0e68c lavender e6e6fa lavenderblush fff0f5 \
    lawngreen 7cfc00 lemonchiffon fffacd lightblue add8e6 lightcoral f08080 lightcyan e0ffff \
    lightgoldenrodyellow fafad2 lightgray d3d3d3 lightgreen 90ee90 lightgrey d3d3d3 lightpink ffb6c1 \
    lightsalmon ffa07a lightseagreen 20b2aa lightskyblue 87cefa lightslategray 778899 lightslategrey 778899 \
    lightsteelblue b0c4de lightyellow ffffe0 lime 00ff00 limegreen 32cd32 linen faf0e6 magenta ff00ff \
    maroon 800000 mediumaquamarine 66cdaa mediumblue 0000cd mediumorchid ba55d3 mediumpurple 9370db \
    mediumseagreen 3cb371 mediumslateblue 7b68ee mediumspringgreen 00fa9a mediumturquoise 48d1cc \
    mediumvioletred c71585 midnightblue 191970 mintcream f5fffa mistyrose ffe4e1 moccasin ffe4b5 \
    navajowhite ffdead navy 000080 oldlace fdf5e6 olive 808000 olivedrab 6b8e23 orange ffa500 \
    orangered ff4500 orchid da70d6 palegoldenrod eee8aa palegreen 98fb98 paleturquoise afeeee \
    palevioletred db7093 papayawhip ffefd5 peachpuff ffdab9 peru cd853f pink ffc0cb plum dda0dd \
    powderblue b0e0e6 purple 800080 rebeccapurple 663399 red ff0000 rosybrown bc8f8f royalblue 4169e1 \
    saddlebrown 8b4513 salmon fa8072 sandybrown f4a460 seagreen 2e8b57 seashell fff5ee sienna a0522d \
    silver c0c0c0 skyblue 87ceeb slateblue 6a5acd slategray 708090 slategrey 708090 snow fffafa \
    springgreen 00ff7f steelblue 4682b4 tan d2b48c teal 008080 thistle d8bfd8 tomato ff6347 \
    turquoise 40e0d0 violet ee82ee wheat f5deb3 white ffffff whitesmoke f5f5f5 yellow ffff00 \
    yellowgreen 9acd32";

/// A colour: red, green, blue and alpha, each 0 to 1.
type Rgba = [f64; 4];

fn hex(digits: &str) -> Option<Rgba> {
    if !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let channel = |s: &str| u8::from_str_radix(s, 16).ok().map(|n| f64::from(n) / 255.0);
    let doubled = |i: usize| digits.get(i..=i).map(|c| c.repeat(2));
    let parts: Vec<String> = match digits.len() {
        3 | 4 => (0..digits.len()).map(doubled).collect::<Option<_>>()?,
        6 | 8 => (0..digits.len() / 2)
            .map(|i| digits.get(i * 2..i * 2 + 2).map(str::to_owned))
            .collect::<Option<_>>()?,
        _ => return None,
    };
    let mut out = [0.0, 0.0, 0.0, 1.0];
    for (slot, part) in out.iter_mut().zip(&parts) {
        *slot = channel(part)?;
    }
    Some(out)
}

/// `rgb(11, 95, 191)`, `rgba(11, 95, 191, 0.5)`, `rgb(11 95 191 / 50%)`.
fn functional(inside: &str) -> Option<Rgba> {
    let parts: Vec<&str> = inside
        .split(|c: char| c == ',' || c == '/' || c.is_whitespace())
        .filter(|p| !p.is_empty())
        .collect();
    if !(3..=4).contains(&parts.len()) {
        return None;
    }
    let read = |p: &str, whole: f64| -> Option<f64> {
        let n = match p.strip_suffix('%') {
            Some(share) => share.parse::<f64>().ok()? / 100.0,
            None => p.parse::<f64>().ok()? / whole,
        };
        (0.0..=1.0).contains(&n).then_some(n)
    };
    let mut out = [0.0, 0.0, 0.0, 1.0];
    for (i, (slot, part)) in out.iter_mut().zip(&parts).enumerate() {
        *slot = read(part, if i < 3 { 255.0 } else { 1.0 })?;
    }
    Some(out)
}

fn named(name: &str) -> Option<Rgba> {
    if name == "transparent" {
        return Some([0.0, 0.0, 0.0, 0.0]);
    }
    let mut words = NAMED.split_whitespace();
    while let (Some(n), Some(value)) = (words.next(), words.next()) {
        if n == name {
            return hex(value);
        }
    }
    None
}

/// The colour a value says, if it says one.
fn parse(value: &Value) -> Option<Rgba> {
    let Value::Text(t) = value else { return None };
    let t = t.trim().to_ascii_lowercase();
    if let Some(digits) = t.strip_prefix('#') {
        return hex(digits);
    }
    for open in ["rgba(", "rgb("] {
        if let Some(rest) = t.strip_prefix(open) {
            return functional(rest.strip_suffix(')')?);
        }
    }
    named(&t)
}

fn linear(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// A colour in Oklab (Björn Ottosson, 2020): lightness and two axes of hue.
fn oklab([r, g, b, _]: Rgba) -> [f64; 3] {
    let (r, g, b) = (linear(r), linear(g), linear(b));
    let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
    let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
    let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
    [
        0.210_454_255_3 * l + 0.793_617_785 * m - 0.004_072_046_8 * s,
        1.977_998_495_1 * l - 2.428_592_205 * m + 0.450_593_709_9 * s,
        0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766 * s,
    ]
}

/// How far apart two colours are: 0 for the same, 100 for black and white.
pub(super) fn distance(a: Rgba, b: Rgba) -> f64 {
    let (x, y) = (oklab(a), oklab(b));
    let d: f64 = x.iter().zip(&y).map(|(p, q)| (p - q).powi(2)).sum::<f64>() + (a[3] - b[3]).powi(2);
    d.sqrt() * 100.0
}

/// Each channel as a byte: two ways of writing one colour are alike.
fn bytes(c: Rgba) -> [u8; 4] {
    c.map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)
}

/// Whether two values are the same colour, or within `within` of each other. A value that is not a colour is
/// compared as trimmed text, capitals aside.
pub(super) fn alike(before: &Value, after: &Value, within: Option<Within>) -> bool {
    match (parse(before), parse(after)) {
        (Some(b), Some(a)) => match within {
            Some(Within::Amount(most) | Within::Share(most)) => {
                distance(b, a) <= most.to_f64().unwrap_or_default() + 1e-9
            }
            None => bytes(b) == bytes(a),
        },
        _ => {
            let text = |v: &Value| crate::template::as_text(v).trim().to_ascii_lowercase();
            text(before) == text(after)
        }
    }
}

/// The colour a text says, for a test.
#[cfg(test)]
pub(super) fn of(text: &str) -> Option<Rgba> {
    parse(&Value::text(text))
}
