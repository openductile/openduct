// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What a crash leaves at the end of a partition's newest segment - zeros where data never reached the device, half a
//! frame, half a frame header - is cut off on open and the log goes on; damage with data after it is still refused.

use super::*;
use crate::batch::tests::batch;

const TOPIC: &str = "t";

fn left_to_the_system() -> FileStoreConfig {
    FileStoreConfig {
        fsync: FsyncPolicy::Never,
        ..FileStoreConfig::default()
    }
}

/// A store with `batches` batches of two records each in one partition, closed again: its only segment, and the
/// batches as stored.
fn written(dir: &std::path::Path, batches: usize) -> (PathBuf, Vec<Bytes>) {
    let store = FileStore::open(dir, left_to_the_system()).unwrap();
    store
        .create_topic(
            TOPIC,
            TopicConfig {
                partitions: 1,
                retention_ms: None,
            },
        )
        .unwrap();
    for i in 0..batches {
        store.append(TOPIC, 0, batch(2, -1, -1, -1, i as i64)).unwrap();
    }
    let stored = store.read(TOPIC, 0, 0, usize::MAX).unwrap().batches;
    assert_eq!(stored.len(), batches);
    (
        dir.join("topics").join(TOPIC).join("0").join(segment_name(0)),
        stored,
    )
}

/// The store opens, serves exactly `kept`, has cut the segment to them, and goes on right after them - across
/// another restart too.
fn recovers_to(dir: &std::path::Path, segment: &std::path::Path, kept: &[Bytes]) {
    let good: u64 = kept.iter().map(|b| (FRAME_HEADER + b.len()) as u64).sum();
    let next = 2 * kept.len() as i64;
    let added;
    {
        let store = FileStore::open(dir, left_to_the_system()).unwrap();
        assert_eq!(fs::metadata(segment).unwrap().len(), good, "the segment is cut");
        let read = store.read(TOPIC, 0, 0, usize::MAX).unwrap();
        assert_eq!(read.batches, kept);
        assert_eq!(read.offsets.high_watermark, next);
        assert_eq!(
            store
                .append(TOPIC, 0, batch(1, -1, -1, -1, 99))
                .unwrap()
                .base_offset,
            next
        );
        added = store.read(TOPIC, 0, next, usize::MAX).unwrap().batches;
        assert_eq!(added.len(), 1);
        assert_eq!(
            fs::metadata(segment).unwrap().len(),
            good + (FRAME_HEADER + added[0].len()) as u64,
            "the new batch lands right after the last whole one"
        );
    }
    let store = FileStore::open(dir, left_to_the_system()).unwrap();
    let read = store.read(TOPIC, 0, 0, usize::MAX).unwrap();
    assert_eq!(read.batches, [kept, &added[..]].concat());
    assert_eq!(read.offsets.high_watermark, next + 1);
}

fn refuses(dir: &std::path::Path) -> String {
    match FileStore::open(dir, left_to_the_system()) {
        Err(StoreError::Corrupt(why)) => why,
        other => panic!("the store must refuse to open, not {:?}", other.map(|_| "open")),
    }
}

#[test]
fn zeros_after_the_last_whole_frame_are_cut_off_and_the_log_goes_on() {
    // A few bytes, the 575 once met, a whole frame's worth, many blocks: the file grew, its data never arrived.
    for zeros in [1usize, 7, 8, 68, 69, 575, 4096, 300_000] {
        let dir = tempfile::tempdir().unwrap();
        let (segment, stored) = written(dir.path(), 3);
        let mut f = OpenOptions::new().append(true).open(&segment).unwrap();
        f.write_all(&vec![0u8; zeros]).unwrap();
        drop(f);
        recovers_to(dir.path(), &segment, &stored);
    }
}

#[test]
fn a_segment_of_nothing_but_zeros_is_emptied_and_written_from_its_start() {
    let dir = tempfile::tempdir().unwrap();
    let (segment, _) = written(dir.path(), 2);
    let len = fs::read(&segment).unwrap().len();
    fs::write(&segment, vec![0u8; len + 1000]).unwrap();
    recovers_to(dir.path(), &segment, &[]);
}

#[test]
fn a_last_frame_cut_in_half_is_cut_off_and_the_log_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    let (segment, stored) = written(dir.path(), 3);
    let whole = fs::metadata(&segment).unwrap().len();
    let half = (FRAME_HEADER + stored[2].len()) as u64 / 2;
    let f = OpenOptions::new().write(true).open(&segment).unwrap();
    f.set_len(whole - half).unwrap();
    drop(f);
    recovers_to(dir.path(), &segment, &stored[..2]);
}

#[test]
fn a_frame_header_cut_short_is_cut_off_and_the_log_goes_on() {
    for header_bytes in 1..FRAME_HEADER as u64 {
        let dir = tempfile::tempdir().unwrap();
        let (segment, stored) = written(dir.path(), 3);
        let whole = fs::metadata(&segment).unwrap().len();
        let last = (FRAME_HEADER + stored[2].len()) as u64;
        let f = OpenOptions::new().write(true).open(&segment).unwrap();
        f.set_len(whole - last + header_bytes).unwrap();
        drop(f);
        recovers_to(dir.path(), &segment, &stored[..2]);
    }
}

#[test]
fn a_last_frame_that_arrived_in_part_with_zeros_after_it_is_cut_off() {
    // Its first bytes reached the device, the rest of it and the space after it did not: zeros.
    for zeros_after in [0usize, 1, 575, 8192] {
        let dir = tempfile::tempdir().unwrap();
        let (segment, stored) = written(dir.path(), 3);
        let mut raw = fs::read(&segment).unwrap();
        let last = raw.len() - (FRAME_HEADER + stored[2].len());
        raw[last + FRAME_HEADER + 20..].fill(0);
        raw.extend(std::iter::repeat_n(0u8, zeros_after));
        fs::write(&segment, raw).unwrap();
        recovers_to(dir.path(), &segment, &stored[..2]);
    }
}

#[test]
fn a_damaged_frame_with_whole_frames_after_it_still_refuses_to_open() {
    let dir = tempfile::tempdir().unwrap();
    let (segment, stored) = written(dir.path(), 4);
    let before = fs::read(&segment).unwrap();
    let second = FRAME_HEADER + stored[0].len();
    // A bit flipped in the second frame's batch: its checksum no longer holds, and two whole frames follow.
    let mut raw = before.clone();
    raw[second + FRAME_HEADER + 30] ^= 0x01;
    fs::write(&segment, &raw).unwrap();
    let why = refuses(dir.path());
    assert!(
        why.contains("checksum") && why.contains(&format!("at byte {second}")),
        "{why}"
    );
    assert_eq!(
        fs::read(&segment).unwrap(),
        raw,
        "nothing is cut from a log that is refused"
    );
}

#[test]
fn zeros_in_the_middle_of_a_log_still_refuse_to_open() {
    let dir = tempfile::tempdir().unwrap();
    let (segment, stored) = written(dir.path(), 4);
    let second = FRAME_HEADER + stored[0].len();
    let third = second + FRAME_HEADER + stored[1].len();
    // The whole second frame reads as zeros; the third and fourth are there.
    let mut raw = fs::read(&segment).unwrap();
    raw[second..third].fill(0);
    fs::write(&segment, &raw).unwrap();
    let why = refuses(dir.path());
    assert!(
        why.contains("a frame length of 0") && why.contains(&format!("at byte {second}")),
        "{why}"
    );
    // And with the zeros reaching into a frame that has data after them.
    raw[third..third + 12].fill(0);
    fs::write(&segment, &raw).unwrap();
    refuses(dir.path());
    assert_eq!(
        fs::read(&segment).unwrap(),
        raw,
        "nothing is cut from a log that is refused"
    );
}

#[test]
fn a_damaged_frame_followed_by_anything_but_zeros_still_refuses_to_open() {
    let dir = tempfile::tempdir().unwrap();
    let (segment, stored) = written(dir.path(), 3);
    // The last frame is damaged, and after it lie zeros and then one byte that is not: not an unfinished end.
    let mut raw = fs::read(&segment).unwrap();
    let last = raw.len() - (FRAME_HEADER + stored[2].len());
    raw[last + FRAME_HEADER + 30] ^= 0x01;
    raw.extend(std::iter::repeat_n(0u8, 5000));
    raw.push(1);
    fs::write(&segment, &raw).unwrap();
    refuses(dir.path());
    // The same after whole frames only: zeros, then a byte that is not.
    let dir = tempfile::tempdir().unwrap();
    let (segment, _) = written(dir.path(), 3);
    let mut f = OpenOptions::new().append(true).open(&segment).unwrap();
    f.write_all(&[vec![0u8; 5000], vec![1u8]].concat()).unwrap();
    drop(f);
    refuses(dir.path());
}

#[test]
fn zeros_at_the_end_of_a_closed_segment_still_refuse_to_open() {
    let dir = tempfile::tempdir().unwrap();
    let first;
    {
        let store = FileStore::open(
            dir.path(),
            FileStoreConfig {
                segment_bytes: 1,
                fsync: FsyncPolicy::Never,
            },
        )
        .unwrap();
        store
            .create_topic(
                TOPIC,
                TopicConfig {
                    partitions: 1,
                    retention_ms: None,
                },
            )
            .unwrap();
        store.append(TOPIC, 0, batch(1, -1, -1, -1, 0)).unwrap();
        store.append(TOPIC, 0, batch(1, -1, -1, -1, 0)).unwrap();
        first = dir
            .path()
            .join("topics")
            .join(TOPIC)
            .join("0")
            .join(segment_name(0));
    }
    // The first segment's only frame reads as zeros, and a later segment holds what came after it: a hole.
    let len = fs::read(&first).unwrap().len();
    fs::write(&first, vec![0u8; len]).unwrap();
    refuses(dir.path());
}

#[test]
fn a_segment_is_flushed_before_the_next_one_is_created_whatever_the_flush_policy() {
    // Else a crash could leave a closed segment with an unfinished end and a newer one after it: refused on open.
    let dir = tempfile::tempdir().unwrap();
    let store = FileStore::open(
        dir.path(),
        FileStoreConfig {
            segment_bytes: 1,
            fsync: FsyncPolicy::Never,
        },
    )
    .unwrap();
    store
        .create_topic(
            TOPIC,
            TopicConfig {
                partitions: 1,
                retention_ms: None,
            },
        )
        .unwrap();
    let flushes = || {
        store
            .with_partition(TOPIC, 0, |p| Ok(p.commits.flushes()))
            .unwrap()
    };
    store.append(TOPIC, 0, batch(1, -1, -1, -1, 0)).unwrap();
    assert_eq!(flushes(), 0, "an append is left to the operating system");
    store.append(TOPIC, 0, batch(1, -1, -1, -1, 0)).unwrap();
    assert_eq!(flushes(), 1, "the first segment, as the second is started");
    store.append(TOPIC, 0, batch(1, -1, -1, -1, 0)).unwrap();
    assert_eq!(flushes(), 2);
}
