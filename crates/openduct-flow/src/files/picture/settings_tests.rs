// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A picture step's settings as a workflow writes them: each action and its short forms, presets read as their
//! actions, and every mistake said where it is.

use super::super::{Action, Compress, Corner, Crop, Fill, Fit, Format, Length, PictureStep};
use crate::extra_steps::ExtraStep;
use crate::model::Kind;

fn step(settings: &str) -> Result<PictureStep, String> {
    let yaml = format!("format: 2\nname: p\nsteps:\n  - name: photo\n    picture:\n{settings}");
    let w = crate::Workflow::parse(&yaml)?;
    match &w.steps[0].kind {
        Kind::Extra(e) => match &**e {
            ExtraStep::Picture(p) => Ok((**p).clone()),
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

fn actions(list: &str) -> Result<Vec<Action<openduct_expr::Compiled>>, String> {
    step(&format!(
        "      file: \"{{{{ value.photo }}}}\"\n      actions:\n{list}"
    ))
    .map(|s| s.actions)
}

fn wrong(list: &str) -> String {
    actions(list).unwrap_err()
}

#[test]
fn every_action_reads_in_its_long_and_short_forms() {
    let read = actions(
        "        - resize: { width: 1080 }\n\
         \x20       - resize: { width: 1080, height: 1080, fit: fill, enlarge: true }\n\
         \x20       - crop: \"4:5 to 1.91:1\"\n\
         \x20       - crop: { x: 10, y: 0, width: 100, height: 50 }\n\
         \x20       - pad: { ratio: \"1:1\", fill: blur }\n\
         \x20       - pad: { ratio: 1, fill: \"#0f0\" }\n\
         \x20       - rotate: -90\n\
         \x20       - convert: { format: jpg, quality: 85, background: black }\n\
         \x20       - overlay: { picture: \"{{ steps.logo.body }}\", at: top_left, size: 120, margin: \"2%\", opacity: 0.5 }\n\
         \x20       - compress: 1.5 MB\n",
    )
    .unwrap();
    assert!(
        matches!(read[0], Action::Resize(r) if r.width == Some(1080) && r.height.is_none() && r.fit == Fit::Within && !r.enlarge)
    );
    assert!(matches!(read[1], Action::Resize(r) if r.fit == Fit::Fill && r.enlarge));
    assert!(
        matches!(read[2], Action::Crop(Crop::Ratio(r)) if (r.low - 0.8).abs() < 1e-9 && (r.high - 1.91).abs() < 1e-9)
    );
    assert!(matches!(
        read[3],
        Action::Crop(Crop::Box {
            x: 10,
            y: 0,
            width: 100,
            height: 50
        })
    ));
    assert!(matches!(read[4], Action::Pad(p) if p.fill == Fill::Blur));
    assert!(matches!(read[5], Action::Pad(p) if p.fill == Fill::Color([0, 255, 0, 255])));
    assert!(matches!(read[6], Action::Rotate(270)));
    assert!(
        matches!(read[7], Action::Convert(c) if c.format == Format::Jpeg && c.quality == Some(85) && c.background == [0, 0, 0, 255])
    );
    assert!(
        matches!(&read[8], Action::Overlay(o) if o.at == Corner::TopLeft && o.size == Length::Pixels(120) && o.margin == Length::Share(0.02))
    );
    assert!(matches!(
        read[9],
        Action::Compress(Compress {
            under: 1_500_000,
            min_quality: 60,
            min_width: 320
        })
    ));

    let short = actions("        - info\n").unwrap();
    assert!(matches!(short[..], [Action::Info]));
    let kept = step(
        "      file: \"{{ value.photo }}\"\n      keep_metadata: true\n      name: \"{{ value.id }}.jpg\"\n",
    )
    .unwrap();
    assert!(kept.keep_metadata && kept.name.is_some() && kept.actions.is_empty());
    let alone = step("      \"{{ value.photo }}\"\n").unwrap();
    assert!(alone.actions.is_empty() && !alone.keep_metadata);
    for (written, bytes) in [
        ("800 KB", 800_000),
        ("1 MiB", 1_048_576),
        ("2000000", 2_000_000),
        ("512KiB", 524_288),
    ] {
        let read = actions(&format!(
            "        - compress: {{ under: \"{written}\", min_quality: 40, min_width: 200 }}\n"
        ))
        .unwrap();
        assert!(
            matches!(read[..], [Action::Compress(c)] if c.under == bytes && c.min_quality == 40 && c.min_width == 200),
            "{written}"
        );
    }
}

#[test]
fn a_preset_reads_as_the_actions_it_stands_for() {
    let read = actions("        - preset: Instagram\n").unwrap();
    assert!(matches!(
        read[..],
        [
            Action::Crop(_),
            Action::Resize(_),
            Action::Convert(_),
            Action::Compress(_)
        ]
    ));
    let read =
        actions("        - pad: { ratio: \"4:5\", fill: blur }\n        - preset: linkedin\n").unwrap();
    assert_eq!(read.len(), 3);
    let e = wrong("        - preset: myspace\n");
    assert!(e.contains("instagram, bluesky, x, facebook, linkedin"), "{e}");
}

#[test]
fn mistakes_are_said_where_they_are() {
    for (list, says) in [
        ("        - sharpen: 2\n", "sharpen is not an action"),
        (
            "        - resize: { fit: fill, width: 10 }\n",
            "needs a width and a height",
        ),
        ("        - resize: { }\n", "a width, a height or both"),
        (
            "        - resize: { width: 0 }\n",
            "a whole number from 1 to 20000",
        ),
        (
            "        - resize: { width: 100, sideways: true }\n",
            "sideways: not one of its settings",
        ),
        ("        - crop: \"wide\"\n", "a width to a height"),
        ("        - crop: { ratio: \"1:1\", width: 10 }\n", "not both"),
        ("        - pad: { ratio: \"1:1\", fill: \"#12\" }\n", "a colour"),
        ("        - rotate: 45\n", "90, 180 or 270"),
        ("        - convert: tiff\n", "jpeg, png, webp or gif"),
        (
            "        - convert: { format: png, quality: 80 }\n",
            "a JPEG's alone",
        ),
        ("        - compress: lots\n", "a number of bytes"),
        (
            "        - compress: 1 MB\n        - resize: { width: 10 }\n",
            "compress comes once, last",
        ),
        (
            "        - preset: bluesky\n        - convert: png\n",
            "compress comes once, last",
        ),
        (
            "        - info\n        - rotate: 90\n",
            "info reads a picture's details, alone",
        ),
        ("        - overlay: { at: top_left }\n", "the picture laid over"),
        (
            "        - overlay: { picture: \"{{ steps.logo.body }}\", opacity: 2 }\n",
            "at most 1",
        ),
        (
            "        - { resize: { width: 1 }, crop: \"1:1\" }\n",
            "one action",
        ),
    ] {
        let e = wrong(list);
        assert!(e.contains(says) && e.contains("picture"), "{list}: {e}");
    }
    let e = step(
        "      file: \"{{ value.photo }}\"\n      keep_metadata: true\n      actions: [strip_metadata]\n",
    )
    .unwrap_err();
    assert!(e.contains("say the opposite"), "{e}");
    let e = step("      actions: [info]\n").unwrap_err();
    assert!(e.contains("file: the picture"), "{e}");
    let many = "        - rotate: 90\n".repeat(21);
    assert!(wrong(&many).contains("at most 20"));
}
