// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Records a DeleteRecords takes away leave the disk, the segment being written to included: what an installation
//! that keeps no record values relies on.

use super::*;
use crate::batch::tests::batch;

/// A batch of one record whose bytes hold `canary`.
fn holding(canary: &[u8], timestamp: i64) -> Bytes {
    let mut b = batch(1, -1, -1, -1, timestamp).to_vec();
    let at = b.len() - canary.len();
    b[at..].copy_from_slice(canary);
    // The checksum covers everything from the attributes on.
    let crc = crc32c::crc32c(&b[21..]);
    b[17..21].copy_from_slice(&crc.to_be_bytes());
    Bytes::from(b)
}

/// Whether any file under `dir` holds `needle`.
fn on_disk(dir: &std::path::Path, needle: &[u8]) -> bool {
    std::fs::read_dir(dir).unwrap().any(|entry| {
        let path = entry.unwrap().path();
        if path.is_dir() {
            on_disk(&path, needle)
        } else {
            std::fs::read(&path)
                .unwrap()
                .windows(needle.len())
                .any(|w| w == needle)
        }
    })
}

fn segments(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir.join("topics/k/0"))
        .unwrap()
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".log")
        })
        .count()
}

fn one_partition(store: &FileStore) {
    store
        .create_topic(
            "k",
            TopicConfig {
                partitions: 1,
                retention_ms: None,
            },
        )
        .unwrap();
}

#[test]
fn records_deleted_to_the_end_leave_the_disk_and_offsets_go_on_across_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    {
        let store = FileStore::open(dir.path(), FileStoreConfig::default()).unwrap();
        one_partition(&store);
        store.append("k", 0, holding(b"canary-end-00001", 10)).unwrap();
        store.append("k", 0, holding(b"another-one-0002", 20)).unwrap();
        assert!(on_disk(dir.path(), b"canary-end-00001"));
        assert_eq!(store.delete_records("k", 0, -1).unwrap(), 2);
        assert!(!on_disk(dir.path(), b"canary-end-00001"));
        assert!(!on_disk(dir.path(), b"another-one-0002"));
        assert_eq!(segments(dir.path()), 1, "one empty segment, where the log ends");
    }
    let store = FileStore::open(dir.path(), FileStoreConfig::default()).unwrap();
    let offsets = store.offsets("k", 0).unwrap();
    assert_eq!((offsets.log_start, offsets.high_watermark), (2, 2));
    assert_eq!(
        store
            .append("k", 0, holding(b"after-restart-03", 30))
            .unwrap()
            .base_offset,
        2
    );
}

#[test]
fn records_deleted_from_the_segment_being_written_leave_it_once_a_later_delete_passes_its_end() {
    let dir = tempfile::tempdir().unwrap();
    let store = FileStore::open(dir.path(), FileStoreConfig::default()).unwrap();
    one_partition(&store);
    store.append("k", 0, holding(b"canary-the-first", 10)).unwrap();
    store.append("k", 0, holding(b"still-to-be-read", 20)).unwrap();
    // The first goes; the second is still to be read, in the same segment: that segment is closed.
    assert_eq!(store.delete_records("k", 0, 1).unwrap(), 1);
    assert_eq!(segments(dir.path()), 2);
    let read = store.read("k", 0, 1, 1 << 20).unwrap();
    assert_eq!(
        read.batches.len(),
        1,
        "the record after the start is read as before"
    );
    // What comes next goes to a segment of its own, so passing the closed one's end takes it from the disk.
    store.append("k", 0, holding(b"written-after-it", 30)).unwrap();
    assert!(on_disk(dir.path(), b"canary-the-first"));
    assert_eq!(store.delete_records("k", 0, 2).unwrap(), 2);
    assert!(!on_disk(dir.path(), b"canary-the-first"));
    assert!(!on_disk(dir.path(), b"still-to-be-read"));
    assert!(on_disk(dir.path(), b"written-after-it"));
    assert_eq!(store.read("k", 0, 2, 1 << 20).unwrap().batches.len(), 1);
}

#[test]
fn a_delete_that_stays_before_the_segment_being_written_leaves_it_open() {
    let dir = tempfile::tempdir().unwrap();
    let small = FileStoreConfig {
        segment_bytes: 1,
        fsync: FsyncPolicy::Never,
    };
    let store = FileStore::open(dir.path(), small).unwrap();
    one_partition(&store);
    for i in 0..3 {
        store.append("k", 0, batch(1, -1, -1, -1, i)).unwrap();
    }
    assert_eq!(segments(dir.path()), 3);
    // Offsets 0 and 1 are in closed segments: they go, and the one being written (offset 2) is not closed.
    assert_eq!(store.delete_records("k", 0, 2).unwrap(), 2);
    assert_eq!(segments(dir.path()), 1);
    assert_eq!(
        store.append("k", 0, batch(1, -1, -1, -1, 9)).unwrap().base_offset,
        3
    );
}
