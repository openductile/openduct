// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The picture step in a workflow: a picture given as Base64 made a file, then read for its details, made into a
//! square thumbnail, given a logo, and fitted to three platforms by their presets - each result a file a later step
//! reads; a picture that cannot be read, or cannot be made small enough, stops the run saying why.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::io::Cursor;

use base64::Engine as _;
use image::codecs::jpeg::JpegEncoder;
use image::{ExtendedColorType, ImageEncoder, Rgba, RgbaImage};
use openduct_expr::Value;
use openduct_flow::{DryRun, Effects, Event, Outcome, RunRecord, Workflow, run};
use serde_json::{Value as Json, json};

fn go(workflow: &str, value: Json, effects: &dyn Effects) -> RunRecord {
    let workflow = Workflow::parse(workflow).unwrap_or_else(|e| panic!("{e}"));
    let event = Event {
        value: Value::from_json(&value),
        details: Value::Null,
    };
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
        .block_on(run(&workflow, &event, effects))
}

fn result(record: &RunRecord, step: &str) -> Json {
    let found = record
        .steps
        .iter()
        .rev()
        .find(|s| s.name == step)
        .unwrap_or_else(|| panic!("no step {step}"));
    serde_json::from_str(&found.result.to_json()).unwrap()
}

fn error(record: &RunRecord) -> String {
    let Outcome::Failed { error, .. } = &record.outcome else {
        panic!("not failed: {}", record.to_json());
    };
    error.clone()
}

/// A wide picture - a sky over a field, with a sun - as a JPEG carrying EXIF data, Base64.
fn photo(w: u32, h: u32) -> String {
    let picture = RgbaImage::from_fn(w, h, |x, y| {
        let (dx, dy) = (x as i64 - i64::from(w) * 3 / 4, y as i64 - i64::from(h) / 4);
        if dx * dx + dy * dy < i64::from(h * h / 64) {
            Rgba([250, 210, 40, 255])
        } else if y < h / 2 {
            Rgba([90, 150, 230, 255])
        } else {
            Rgba([40, 140, 60, 255])
        }
    });
    let rgb = image::DynamicImage::ImageRgba8(picture).to_rgb8();
    let mut out = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut out, 95);
    // EXIF data: no turn, and a pointer to GPS data - where it was taken.
    let mut exif = b"II*\0\x08\0\0\0\x02\0".to_vec();
    exif.extend([0x12, 0x01, 3, 0, 1, 0, 0, 0, 1, 0, 0, 0]);
    exif.extend([0x25, 0x88, 4, 0, 1, 0, 0, 0, 38, 0, 0, 0]);
    exif.extend([
        0, 0, 0, 0, 1, 0, 1, 0, 2, 0, 2, 0, 0, 0, b'N', 0, 0, 0, 0, 0, 0, 0,
    ]);
    encoder.set_exif_metadata(exif).unwrap();
    encoder
        .write_image(rgb.as_raw(), w, h, ExtendedColorType::Rgb8)
        .unwrap();
    base64::engine::general_purpose::STANDARD.encode(out)
}

/// A logo: a red disc on nothing, as a PNG, Base64.
fn logo() -> String {
    let picture = RgbaImage::from_fn(64, 64, |x, y| {
        let (dx, dy) = (x as i64 - 32, y as i64 - 32);
        if dx * dx + dy * dy < 900 {
            Rgba([200, 20, 20, 255])
        } else {
            Rgba([0, 0, 0, 0])
        }
    });
    let mut out = Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
    base64::engine::general_purpose::STANDARD.encode(out.into_inner())
}

const STEPS: &str = r#"format: 2
name: pictures
steps:
  - name: photo
    convert: { format: base64, base64: '{{ value.photo }}', name: field.jpg }
  - name: logo
    convert: { format: base64, base64: '{{ value.logo }}', name: logo.png }
  - name: about
    picture: '{{ steps.photo }}'
  - name: thumbnail
    picture:
      file: '{{ steps.photo }}'
      name: '{{ "thumb-" & value.id & ".webp" }}'
      actions: [{ resize: { width: 160, height: 160, fit: fill } }, { convert: webp }]
  - name: branded
    picture:
      file: '{{ steps.photo }}'
      actions: [{ overlay: { picture: '{{ steps.logo }}', at: bottom_right, size: 10% } }, { convert: png }]
  - name: instagram
    picture: { file: '{{ steps.photo }}', actions: [{ preset: instagram }] }
  - name: bluesky
    picture: { file: '{{ steps.photo }}', actions: [{ preset: bluesky }] }
  - name: linkedin
    picture: { file: '{{ steps.photo }}', actions: [{ preset: linkedin }] }
  - name: kept
    picture: { file: '{{ steps.photo }}', keep_metadata: true, actions: [{ resize: { width: 300 } }] }
  - name: clean
    picture: '{{ steps.instagram }}'
  - name: check
    picture: '{{ steps.kept }}'
"#;

#[test]
fn one_picture_made_into_a_thumbnail_a_branded_copy_and_one_for_each_platform() {
    let record = go(
        STEPS,
        json!({ "photo": photo(1200, 400), "logo": logo(), "id": "A-7" }),
        &DryRun::default(),
    );
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());

    let about = result(&record, "about");
    assert_eq!(
        (about["width"].as_u64(), about["height"].as_u64()),
        (Some(1200), Some(400))
    );
    assert_eq!(about["format"], "jpeg");
    assert_eq!(
        (about["metadata"].as_bool(), about["location"].as_bool()),
        (Some(true), Some(true))
    );
    assert_eq!(about["transparent"], false);

    let thumb = result(&record, "thumbnail");
    assert_eq!(thumb["name"], "thumb-A-7.webp");
    assert_eq!(thumb["type"], "image/webp");
    assert_eq!(
        (thumb["width"].as_u64(), thumb["height"].as_u64()),
        (Some(160), Some(160))
    );
    assert_eq!(thumb["original"]["width"], 1200);
    assert!(
        thumb["file"].as_str().unwrap().starts_with("m/"),
        "a file of the run: {thumb}"
    );

    let branded = result(&record, "branded");
    assert_eq!(branded["name"], "field.png");
    assert_eq!(branded["width"], 1200);

    // Instagram: within 4:5 to 1.91:1, a JPEG; the place gone.
    let insta = result(&record, "instagram");
    assert_eq!(
        (insta["width"].as_u64(), insta["height"].as_u64()),
        (Some(764), Some(400))
    );
    assert_eq!(
        (insta["type"].as_str(), insta["name"].as_str()),
        (Some("image/jpeg"), Some("field.jpg"))
    );
    assert_eq!(insta["location"], false);
    let clean = result(&record, "clean");
    assert_eq!(
        (clean["metadata"].as_bool(), clean["location"].as_bool()),
        (Some(false), Some(false))
    );
    // Bluesky and LinkedIn take it as it is - only its metadata cut out.
    let sky = result(&record, "bluesky");
    assert_eq!(
        (sky["width"].as_u64(), sky["quality"].as_u64()),
        (Some(1200), None)
    );
    assert!(sky["size"].as_u64().unwrap() < about["size"].as_u64().unwrap());
    assert_eq!(result(&record, "linkedin")["format"], "jpeg");
    // Kept when asked.
    let check = result(&record, "check");
    assert_eq!(
        (check["width"].as_u64(), check["location"].as_bool()),
        (Some(300), Some(true))
    );
}

#[test]
fn a_picture_that_cannot_be_read_or_made_small_enough_stops_the_run_saying_why() {
    let not = go(
        "format: 2\nname: x\nsteps:\n  - name: text\n    convert: { format: text, text: hello, name: note.png }\n  \
         - name: about\n    picture: '{{ steps.text }}'\n",
        json!({}),
        &DryRun::default(),
    );
    let e = error(&not);
    assert!(e.contains("note.png is not a picture"), "{e}");
    let heic = base64::engine::general_purpose::STANDARD.encode(b"\0\0\0\x18ftypheic\0\0\0\0mif1heic");
    let not = go(
        "format: 2\nname: x\nsteps:\n  - name: photo\n    convert: { format: base64, base64: '{{ value.p }}', name: IMG_1.HEIC }\n  \
         - name: about\n    picture: '{{ steps.photo }}'\n",
        json!({ "p": heic }),
        &DryRun::default(),
    );
    assert!(error(&not).contains("HEIC"));
    let tight = go(
        "format: 2\nname: x\nsteps:\n  - name: photo\n    convert: { format: base64, base64: '{{ value.p }}', name: a.jpg }\n  \
         - name: small\n    picture: { file: '{{ steps.photo }}', actions: [{ compress: { under: 300, min_width: 600 } }] }\n",
        json!({ "p": photo(800, 400) }),
        &DryRun::default(),
    );
    let e = error(&tight);
    assert!(e.contains("cannot be made 300 bytes or smaller"), "{e}");
    let wrong = Workflow::parse("format: 2\nname: x\nsteps:\n  - name: p\n    picture: { file: '{{ value.f }}', actions: [sharpen] }\n")
        .unwrap_err();
    assert!(wrong.contains("sharpen is not an action"), "{wrong}");
}
