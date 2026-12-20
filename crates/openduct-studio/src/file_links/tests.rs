// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The links' index as every node folds it, and two nodes on one broker - two nodes of a cluster - making, finding,
//! fetching, revoking and taking away links: what one made the other answers, a link's downloads are counted across
//! both, and the installation's bound holds.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::sync::Arc;
use std::time::Duration;

use openduct_broker::client::{ClientSecurity, Shared};
use openduct_broker::{Broker, BrokerConfig};
use openduct_flow::files::FileData;
use openduct_storage::MemoryStore;

use super::*;

fn link(id: &str, size: u64, expires: i64, downloads: Option<u64>) -> Link {
    Link {
        id: id.to_owned(),
        hash: format!("hash-{id}"),
        workspace: "w".to_owned(),
        workflow: "post".to_owned(),
        step: "link".to_owned(),
        name: "photo.jpg".to_owned(),
        media_type: "image/jpeg".to_owned(),
        size,
        sha256: String::new(),
        made: 0,
        expires,
        downloads,
    }
}

fn fold(index: &mut Index, key: &str, value: &Value, offset: i64) {
    index.fold(key, Some(value.to_string().as_bytes()), offset);
}

#[test]
fn downloads_are_counted_in_bytes_in_the_order_the_log_gives_them() {
    let mut index = Index::default();
    fold(&mut index, "link/a", &json!(link("a", 100, 10_000, Some(2))), 0);
    // A fetch of a part counts its bytes: two whole downloads are 200 bytes, in any parts.
    fold(&mut index, "fetch/a", &json!({ "bytes": 100 }), 1);
    fold(&mut index, "fetch/a", &json!({ "bytes": 50 }), 2);
    let entry = &index.entries["a"];
    assert_eq!(entry.fetched_before(2), 100);
    assert!(!entry.used_up());
    assert_eq!(entry.downloads_left(), Some(1));
    fold(&mut index, "fetch/a", &json!({ "bytes": 50 }), 3);
    let entry = &index.entries["a"];
    assert!(entry.used_up() && entry.ended(0));
    // The fetch at 3 was the last allowed: one written after it is not.
    assert!(entry.fetched_before(3) < entry.allowance().unwrap());
    fold(&mut index, "fetch/a", &json!({ "bytes": 1 }), 4);
    assert!(index.entries["a"].fetched_before(4) >= index.entries["a"].allowance().unwrap());
}

#[test]
fn a_link_ends_when_it_expires_or_is_revoked_and_goes_when_its_file_is_gone() {
    let mut index = Index::default();
    fold(&mut index, "link/a", &json!(link("a", 10, 5_000, None)), 0);
    fold(&mut index, "link/b", &json!(link("b", 10, 5_000, None)), 1);
    // A second record for an id already known is not taken: the first made it.
    let mut other = link("a", 99, 9_999, None);
    other.hash = "another".to_owned();
    fold(&mut index, "link/a", &json!(other), 2);
    assert_eq!(index.entries["a"].link.size, 10);
    assert!(!index.by_hash.contains_key("another"));
    assert!(!index.entries["a"].ended(4_999) && index.entries["a"].ended(5_000));
    fold(&mut index, "revoked/b", &json!({}), 3);
    assert!(index.entries["b"].ended(0));
    fold(&mut index, "gone/b", &json!({}), 4);
    assert!(!index.entries.contains_key("b") && !index.by_hash.contains_key("hash-b"));
    // A record under a key not its own, or of no kind known, changes nothing.
    fold(&mut index, "link/c", &json!(link("d", 1, 1, None)), 5);
    fold(&mut index, "what/a", &json!({}), 6);
    assert_eq!(index.entries.len(), 1);
}

#[test]
fn the_bound_counts_the_links_made_before_that_still_hold_a_file() {
    let mut index = Index::default();
    fold(&mut index, "link/a", &json!(link("a", 600, 10_000, None)), 0);
    fold(&mut index, "link/b", &json!(link("b", 300, 10_000, None)), 1);
    fold(&mut index, "link/c", &json!(link("c", 50, 100, None)), 2);
    assert_eq!(index.held_before(1, 0), (1, 600));
    assert_eq!(index.held_before(i64::MAX, 0), (3, 950));
    // An expired link holds nothing against the bound, whether or not its file is taken away yet.
    assert_eq!(index.held_before(i64::MAX, 100), (2, 900));
    fold(&mut index, "revoked/a", &json!({}), 3);
    assert_eq!(index.held_before(i64::MAX, 100), (1, 300));
}

#[test]
fn the_address_links_start_with_is_checked() {
    let shared = Arc::new(Shared::new(
        "127.0.0.1:9",
        Duration::from_secs(1),
        &ClientSecurity::default(),
    ));
    let make = |s: Settings, studio: Option<&str>| FileLinks::new(Arc::clone(&shared), &s, studio);
    let on = |url: Option<&str>, listen: Option<&str>| Settings {
        on: true,
        url: url.map(str::to_owned),
        listen: listen.map(|l| l.parse().unwrap()),
        disk_mib: None,
    };
    assert!(
        !make(Settings::default(), Some("https://flows.example.com"))
            .unwrap()
            .on()
    );
    let e = make(on(None, None), None).unwrap_err();
    assert!(
        e.contains("--studio-url") && e.contains("--file-links-url"),
        "{e}"
    );
    let studio = make(on(None, None), Some("https://flows.example.com")).unwrap();
    assert_eq!(studio.base.as_deref(), Some("https://flows.example.com"));
    assert!(studio.on_studio_port());
    let e = make(on(None, Some("0.0.0.0:5490")), Some("https://flows.example.com")).unwrap_err();
    assert!(e.contains("--file-links-url"), "{e}");
    let own = make(
        on(Some("https://files.example.net/"), Some("0.0.0.0:5490")),
        Some("https://flows.example.com"),
    )
    .unwrap();
    assert_eq!(own.base.as_deref(), Some("https://files.example.net"));
    assert!(own.on() && !own.on_studio_port());
    for bad in [
        "files.example.net",
        "https://",
        "https://files.example.net/?a=1",
        "https://u@files.example.net",
    ] {
        assert!(make(on(Some(bad), None), None).is_err(), "{bad}");
    }
}

#[test]
fn a_token_is_long_random_and_only_its_hash_is_kept() {
    let a = new_token().unwrap();
    let b = new_token().unwrap();
    assert_ne!(a, b);
    assert!(openduct_flow::files::share::is_token(&a), "{a}");
    assert_eq!(hash_of(&a).len(), 64);
    assert!(!hash_of(&a).contains(&a[4..]));
    assert_eq!(path_segment("my photo (1).jpg"), "my%20photo%20%281%29.jpg");
}

/// A broker in memory, and the links of two nodes on it.
async fn two_nodes(disk_mib: u64) -> (Broker, Arc<FileLinks>, Arc<FileLinks>) {
    let broker = Broker::start(
        BrokerConfig::new("127.0.0.1:0".parse().unwrap()),
        Arc::new(MemoryStore::new()),
    )
    .await
    .unwrap();
    let addr = broker.local_addr().to_string();
    let settings = Settings {
        on: true,
        url: None,
        listen: None,
        disk_mib: Some(disk_mib),
    };
    let node = || {
        let shared = Arc::new(Shared::new(
            &addr,
            Duration::from_secs(5),
            &ClientSecurity::default(),
        ));
        Arc::new(FileLinks::new(shared, &settings, Some("https://flows.example.com")).unwrap())
    };
    (broker, node(), node())
}

fn new_link(bytes: Vec<u8>, downloads: Option<u64>) -> NewLink {
    NewLink {
        file: FileData {
            name: "clip.mp4".to_owned(),
            media_type: "video/mp4".to_owned(),
            bytes: Arc::new(bytes),
        },
        expires: Duration::from_secs(3600),
        downloads,
        workflow: "post".to_owned(),
        step: "link".to_owned(),
    }
}

fn token_of(made: &Made) -> String {
    made.url
        .strip_prefix("https://flows.example.com/links/")
        .and_then(|rest| rest.split('/').next())
        .unwrap()
        .to_owned()
}

async fn found(links: &FileLinks, token: &str) -> Option<Entry> {
    links.refresh().await.unwrap();
    links.find(&hash_of(token)).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_link_made_on_one_node_is_answered_by_the_other_and_its_downloads_are_counted_across_both() {
    let (_broker, a, b) = two_nodes(64).await;
    // More than one part, so the file is put back together in order.
    let bytes: Vec<u8> = (0..1_300_000u32).map(|i| (i % 251) as u8).collect();
    let made = a.make("w", new_link(bytes.clone(), Some(3))).await.unwrap();
    assert!(made.url.ends_with("/clip.mp4"), "{}", made.url);
    let token = token_of(&made);
    let entry = found(&b, &token).await.expect("the other node knows the link");
    assert_eq!(entry.link.size, 1_300_000);
    assert_eq!(b.load(&entry).await.unwrap(), bytes);
    assert!(found(&b, "odl_not-a-token").await.is_none());

    // Eight fetches at once, from both nodes, of a link that allows three: three are served.
    let mut fetches = Vec::new();
    for n in 0..8 {
        let links = Arc::clone(if n % 2 == 0 { &a } else { &b });
        let entry = entry.clone();
        fetches.push(tokio::spawn(async move {
            links.take_download(&entry, 1_300_000).await.unwrap()
        }));
    }
    let mut served = 0;
    for f in fetches {
        if f.await.unwrap() {
            served += 1;
        }
    }
    assert_eq!(served, 3);
    let entry = found(&a, &token).await.unwrap();
    assert!(entry.used_up() && entry.ended(0));

    // Used up: the sweep of either node takes its file away, and the link is forgotten on both.
    assert_eq!(b.sweep().await.unwrap(), 1);
    assert!(found(&a, &token).await.is_none() && found(&b, &token).await.is_none());
    let mut client = a.client().await.unwrap();
    let topics = client.topics().await.unwrap();
    assert!(
        !topics.iter().any(|t| t.name == bytes_topic(&made.id)),
        "its file's topic is deleted"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_revoked_link_is_gone_at_once_and_only_its_own_workspace_revokes_it() {
    let (_broker, a, b) = two_nodes(64).await;
    let made = a.make("w", new_link(b"hello".to_vec(), None)).await.unwrap();
    let token = token_of(&made);
    // The other node lists what its index holds once it has read it, as the list API does first.
    b.refresh().await.unwrap();
    assert_eq!(b.list("w").await.len(), 1);
    assert!(b.list("other").await.is_empty());
    assert!(!b.revoke("other", &made.id, "x@example.com").await.unwrap());
    assert!(found(&a, &token).await.is_some());
    assert!(b.revoke("w", &made.id, "x@example.com").await.unwrap());
    assert!(
        found(&a, &token).await.is_none(),
        "its file is taken away with it"
    );
    assert!(a.list("w").await.is_empty());
    assert!(!b.revoke("w", &made.id, "x@example.com").await.unwrap());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_installation_s_bound_holds_across_nodes_and_frees_as_links_end() {
    let (_broker, a, b) = two_nodes(1).await;
    let half = vec![7u8; 600 * 1024];
    let first = a.make("w", new_link(half.clone(), None)).await.unwrap();
    // 600 KiB of 1 MiB held: another 600 KiB is refused, on either node, saying what to do.
    let e = b.make("w", new_link(half.clone(), None)).await.unwrap_err();
    assert!(e.contains("--file-links-disk-mib") && e.contains("via:"), "{e}");
    let e = a.make("w", new_link(half.clone(), None)).await.unwrap_err();
    assert!(e.contains("1 MiB"), "{e}");
    // Revoked, its bytes are free again.
    assert!(a.revoke("w", &first.id, "x@example.com").await.unwrap());
    b.make("w", new_link(half, None)).await.unwrap();
    // A refused link left no file behind: one topic for the link that holds, and the index.
    let mut client = a.client().await.unwrap();
    let topics = client.topics().await.unwrap();
    let kept: Vec<_> = topics.iter().filter(|t| t.name.starts_with(INDEX)).collect();
    assert_eq!(kept.len(), 2, "{kept:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn turning_keeping_off_takes_every_link_and_its_file_away() {
    let (_broker, a, b) = two_nodes(64).await;
    let one = a.make("w", new_link(b"one".to_vec(), None)).await.unwrap();
    let two = b.make("v", new_link(b"two".to_vec(), Some(1))).await.unwrap();
    assert_eq!(a.forget_all().await.unwrap(), 2);
    for made in [&one, &two] {
        assert!(found(&a, &token_of(made)).await.is_none());
        assert!(found(&b, &token_of(made)).await.is_none());
    }
    let mut client = a.client().await.unwrap();
    let topics = client.topics().await.unwrap();
    let left: Vec<_> = topics
        .iter()
        .filter(|t| t.name.starts_with(&format!("{INDEX}.")))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn links_off_make_nothing() {
    let broker = Broker::start(
        BrokerConfig::new("127.0.0.1:0".parse().unwrap()),
        Arc::new(MemoryStore::new()),
    )
    .await
    .unwrap();
    let shared = Arc::new(Shared::new(
        &broker.local_addr().to_string(),
        Duration::from_secs(5),
        &ClientSecurity::default(),
    ));
    let off = FileLinks::new(shared, &Settings::default(), Some("https://flows.example.com")).unwrap();
    let e = off.make("w", new_link(b"x".to_vec(), None)).await.unwrap_err();
    assert!(e.contains("file links are off"), "{e}");
}
