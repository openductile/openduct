// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

#![allow(clippy::unwrap_used)]

use std::path::Path;

use super::{Entry, Notes, Step, decide, folder_names, under, write_whole};
use crate::model::Workspace;

fn kept(sha: &str) -> Entry {
    Entry {
        sha256: sha.to_owned(),
        ..Entry::default()
    }
}

#[test]
fn each_copy_is_written_kept_taken_in_or_set_aside_and_never_lost() {
    // Missing (never written, or removed by hand): written.
    assert_eq!(decide("new", None, Some(&kept("old"))), Step::Write);
    assert_eq!(decide("new", None, None), Step::Write);
    // As it should be.
    assert_eq!(decide("same", Some("same"), None), Step::Same);
    // Changed in the studio, untouched here: written again.
    assert_eq!(decide("new", Some("old"), Some(&kept("old"))), Step::Write);
    // Changed here, not in the studio: taken in.
    assert_eq!(decide("old", Some("edited"), Some(&kept("old"))), Step::Take);
    // ... and once it could not be, left until it changes again.
    let mut stuck = kept("old");
    stuck.problem_sha256 = Some("edited".to_owned());
    assert_eq!(decide("old", Some("edited"), Some(&stuck)), Step::Stuck);
    assert_eq!(decide("old", Some("edited again"), Some(&stuck)), Step::Take);
    // Changed here and in the studio: the person's moved aside, never written over.
    assert_eq!(decide("new", Some("edited"), Some(&kept("old"))), Step::Aside);
    // A file OpenDuct never wrote where a copy goes: moved aside too.
    assert_eq!(decide("new", Some("theirs"), None), Step::Aside);
}

fn ws(id: &str, name: &str, created: u64) -> Workspace {
    Workspace {
        schema: 1,
        id: id.to_owned(),
        name: name.to_owned(),
        created,
        updated: created,
        deleted: None,
        alerts: Vec::new(),
        two_factor_required: false,
    }
}

#[test]
fn each_studio_workspace_has_a_folder_of_its_own_name() {
    let mut gone = ws("d", "Gone", 0);
    gone.deleted = Some(1);
    let named = folder_names(&[
        ws("b", "Sales Team", 2),
        ws("a", "sales team", 1),
        ws("c", "!!", 3),
        gone,
    ]);
    let names: Vec<(&str, &str)> = named.iter().map(|(w, n)| (w.id.as_str(), n.as_str())).collect();
    assert_eq!(
        names,
        [("a", "sales-team"), ("b", "sales-team-2"), ("c", "workspace")]
    );
}

#[test]
fn a_copy_is_never_written_above_the_folder() {
    let top = Path::new("/w");
    assert_eq!(
        under(top, "workflows/a/b.yaml").unwrap(),
        Path::new("/w/workflows/a/b.yaml")
    );
    for bad in ["../x", "workflows/../../x", "/abs", "a//b", "a/./b", "a\\..\\b"] {
        assert!(under(top, bad).is_none(), "{bad}");
    }
}

#[test]
fn a_file_is_written_whole_and_the_notes_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a/b/c.yaml");
    write_whole(&path, b"one").unwrap();
    write_whole(&path, b"two").unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"two");
    assert_eq!(
        std::fs::read_dir(dir.path().join("a/b")).unwrap().count(),
        1,
        "no file left beside it"
    );
    let mut notes = Notes::default();
    notes.files.insert("workflows/x/y.yaml".to_owned(), kept("abc"));
    notes.write(dir.path());
    assert_eq!(Notes::read(dir.path()), notes);
    assert_eq!(Notes::read(&dir.path().join("none")), Notes::default());
}
