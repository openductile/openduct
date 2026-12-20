// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Presets: the limits a platform's own documentation states for a picture sent through its API - those, and nothing
//! guessed. Each names its page, quotes its words and says when they were read; a platform whose documentation
//! states no limit has no preset. "MB" is read as a million bytes, the smaller of its two readings, so a picture
//! made under it is under the limit either way.

use super::{Action, Compress, Convert, Crop, Fit, Format, Ratios, Resize};

/// A platform's preset, with where its limits come from.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Preset {
    pub name: &'static str,
    /// The page that states the limits. With its words and date, kept beside the limits they justify; a test holds
    /// the step's documentation to them.
    #[cfg_attr(not(test), allow(dead_code))]
    pub source: &'static str,
    /// Its words, as quoted.
    #[cfg_attr(not(test), allow(dead_code))]
    pub says: &'static str,
    /// When they were read (and, where the page dates them, their date).
    #[cfg_attr(not(test), allow(dead_code))]
    pub read: &'static str,
}

pub(crate) const PRESETS: &[Preset] = &[
    Preset {
        name: "instagram",
        source: "https://developers.facebook.com/docs/instagram-platform/instagram-graph-api/reference/ig-user/media",
        says: "Image Specifications - Format: JPEG. File size: 8 MB maximum. Aspect ratio: Must be within a 4:5 to \
               1.91:1 range. Minimum width: 320 (will be scaled up to the minimum if necessary). Maximum width: 1440 \
               (will be scaled down to the maximum if necessary).",
        read: "2026-12-13 (the page gives no date of its own)",
    },
    Preset {
        name: "bluesky",
        source: "https://github.com/bluesky-social/atproto/blob/main/packages/api/lexicons/app/bsky/embed/images.json",
        says: "app.bsky.embed.images: \"image\": { \"type\": \"blob\", \"description\": \"The raw image file. May be \
               up to 2 MB, formerly limited to 1 MB.\", \"accept\": [\"image/*\"], \"maxSize\": 2000000 }; at most 4 \
               images a post",
        read: "2026-12-13 (the limit raised from 1 MB to 2 MB on 2026-04-08)",
    },
    Preset {
        name: "x",
        source: "https://docs.x.com/x-api/media/quickstart/best-practices",
        says: "Image size: <= 5 MB. Supported image media types: JPG, PNG, GIF, WEBP.",
        read: "2026-12-13 (the page gives no date of its own)",
    },
    Preset {
        name: "facebook",
        source: "https://developers.facebook.com/docs/graph-api/reference/page/photos/",
        says: "Supported formats: .jpeg, .bmp, .png, .gif, .tiff. Files can not exceed 10MB.",
        read: "2026-12-13 (the page gives no date of its own)",
    },
    Preset {
        name: "linkedin",
        source: "https://learn.microsoft.com/en-us/linkedin/marketing/community-management/shares/images-api",
        says: "The Images API supports the following image pixel count and formats: Images with less than \
               36,152,320 pixels. JPG, GIF, and PNG formats.",
        read: "2026-12-13 (the page updated 2026-06-24, version 2026-11)",
    },
];

/// The formats each platform takes, of the four this step writes.
const JPEG_PNG_GIF: &[Format] = &[Format::Jpeg, Format::Png, Format::Gif];

fn under(bytes: u64, min_width: u32) -> Action<()> {
    Action::Compress(Compress {
        under: bytes,
        min_quality: super::settings::MIN_QUALITY,
        min_width,
    })
}

/// A preset's actions, by its name.
pub(super) fn actions<P>(name: &str) -> Option<Vec<Action<P>>> {
    let list: Vec<Action<()>> = match name {
        // Its shape within 4:5 to 1.91:1, at most 1440 wide, a JPEG, under 8 MB (never narrower than its 320).
        "instagram" => vec![
            Action::Crop(Crop::Ratio(Ratios {
                low: 4.0 / 5.0,
                high: 1.91,
            })),
            Action::Resize(Resize {
                width: Some(1440),
                height: None,
                fit: Fit::Within,
                enlarge: false,
            }),
            Action::Convert(Convert {
                format: Format::Jpeg,
                quality: None,
                background: super::settings::WHITE,
            }),
            under(8_000_000, 320),
        ],
        // A blob of at most 2,000,000 bytes, of any picture type.
        "bluesky" => vec![under(2_000_000, super::settings::MIN_WIDTH)],
        // At most 5 MB; JPEG, PNG, GIF and WebP are all taken.
        "x" => vec![under(5_000_000, super::settings::MIN_WIDTH)],
        // JPEG, PNG or GIF (a WebP is written as JPEG), at most 10 MB.
        "facebook" => vec![
            Action::Formats(JPEG_PNG_GIF),
            under(10_000_000, super::settings::MIN_WIDTH),
        ],
        // JPEG, PNG or GIF, fewer than 36,152,320 pixels.
        "linkedin" => vec![Action::Formats(JPEG_PNG_GIF), Action::MostPixels(36_152_319)],
        _ => return None,
    };
    list.iter().map(Action::plain).collect()
}

/// The presets' names, for a message.
pub(super) fn names() -> String {
    PRESETS.iter().map(|p| p.name).collect::<Vec<_>>().join(", ")
}
