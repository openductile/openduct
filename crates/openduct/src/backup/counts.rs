// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What a backup holds, counted at the moment it caught: its BACKUP.json's `inventory`, which a restore drill checks
//! against what comes back.
//!
//! Counted from the caught files themselves, each read up to the length it had when caught - what the archive holds
//! of it - so the counts are those of that moment, however busy OpenDuct was. A partition's records before where
//! its log starts (`start.json`, once DeleteRecords has moved it) are not counted: a broker does not serve them.

use std::collections::BTreeMap;
use std::io::BufReader;
use std::path::Path;

use openduct_storage::{ManifestFile, checked_path, segment_batches};
use openduct_studio::inventory::{Counts, Tally, counted};

/// Where a partition's log starts, from its `start.json` (`{"format": 1, "value": <offset>}`).
fn start_of(caught: &Path, path: &str) -> Result<i64, String> {
    let file = caught.join(checked_path(path).map_err(|e| e.to_string())?);
    let text = std::fs::read(&file).map_err(|e| format!("{path}: {e}"))?;
    serde_json::from_slice::<serde_json::Value>(&text)
        .ok()
        .and_then(|v| v.get("value")?.as_i64())
        .ok_or_else(|| format!("{path}: not where a log starts"))
}

/// The counts of the caught files `files` in the folder `caught`.
pub(crate) fn of_checkpoint(caught: &Path, files: &[ManifestFile]) -> Result<Counts, String> {
    // Each counted partition's segments, in the order of their first offsets (their names), and where it starts.
    let mut partitions: BTreeMap<(String, String), (i64, Vec<&ManifestFile>)> = BTreeMap::new();
    for f in files {
        let mut parts = f.path.split('/');
        let (Some("topics"), Some(topic), Some(partition), Some(name), None) = (
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
        ) else {
            continue;
        };
        if !counted(topic) {
            continue;
        }
        let entry = partitions
            .entry((topic.to_owned(), partition.to_owned()))
            .or_default();
        if name.ends_with(".log") {
            entry.1.push(f);
        } else if name == "start.json" {
            entry.0 = start_of(caught, &f.path)?;
        }
    }
    let mut tally = Tally::default();
    for ((topic, _), (start, mut segments)) in partitions {
        segments.sort_by(|a, b| a.path.cmp(&b.path));
        let mut next = start;
        for f in segments {
            let path = caught.join(checked_path(&f.path).map_err(|e| e.to_string())?);
            let file = std::fs::File::open(&path).map_err(|e| format!("{}: {e}", f.path))?;
            segment_batches(&mut BufReader::new(file), f.len, |batch| {
                next = tally.add(&topic, batch, next)?;
                Ok(())
            })
            .map_err(|e| format!("{}: {e}", f.path))?;
        }
    }
    if tally.unread() > 0 {
        tracing::warn!(
            records = tally.unread(),
            "records the backup's counts could not read were left out of them"
        );
    }
    Ok(tally.counts())
}
