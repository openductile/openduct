// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A run's file shared by link (`share_file`): kept by the installation and served at an address nobody can guess,
//! for a while - off until the installation's admin turns it on (`--file-links`).
//!
//! **Where a link is kept.** Each link's file is a topic of its own, `__openduct.file-links.<id>`, written in parts of
//! 512 KiB: deleting that topic takes the file off every node's disk at once, so a file goes exactly when its link
//! ends - it expires, it is revoked, or its downloads are used up. What the links are is one topic every node reads,
//! [`INDEX`]: a record when a link is made (its token's SHA-256, never the token; its workspace, workflow and step;
//! the file's name, type, size and SHA-256; when it expires; how many downloads), one for each fetch that counts
//! against its downloads, one when it is revoked, and one when its file is gone. Both are the broker's own topics,
//! replicated as every other: in a cluster any node answers a link, whichever node made it.
//!
//! **Who decides.** The log does, the same on every node: a link counts against the installation's bound in the order
//! its record was written, and a fetch against a link's downloads in the order its record was written - so two nodes
//! taking the last download at once give it to one. Every request reads what the others wrote first.
//!
//! **Bounds.** At most [`MOST_LINKS`] links at once and the admin's bound on their bytes (`--file-links-disk-mib`,
//! [`DEFAULT_DISK_MIB`] unless set): a link beyond either is refused, saying so. The index keeps a record for
//! [`INDEX_RETENTION_MS`] - past the longest link - and then the store takes it away.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use base64::Engine as _;
use bytes::Bytes;
use kafka_protocol::records::RecordBatchDecoder;
use openduct_broker::client::{ClientError, EARLIEST, LATEST, Outgoing, Routed, Shared, records};
use openduct_flow::files::share::{Links, Made, NewLink, TOKEN_PREFIX};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Mutex;

pub(crate) mod api;
pub(crate) mod serve;
#[cfg(test)]
mod tests;

/// The topic every node reads to know the links.
pub(crate) const INDEX: &str = "__openduct.file-links";
/// The size of a part of a link's file.
const PART: usize = 512 * 1024;
/// The bound on the bytes the installation's links hold, unless its admin sets one.
pub const DEFAULT_DISK_MIB: u64 = 1024;
/// The most links at once.
pub(crate) const MOST_LINKS: usize = 1_000;
const DAY_MS: i64 = 86_400_000;
/// How long the index keeps a record: past the longest link, with a day to spare.
pub(crate) const INDEX_RETENTION_MS: i64 = 8 * DAY_MS;
/// How often a node looks for links that ended, to take their files away.
pub(crate) const SWEEP_EVERY: Duration = Duration::from_secs(30);
/// The most bytes one read of the index asks for.
const READ_BYTES: i32 = 4 * 1024 * 1024;

/// What the installation's admin set (`--file-links`, `--file-links-url`, `--file-links-address`,
/// `--file-links-disk-mib`).
#[derive(Debug, Clone, Default)]
pub struct Settings {
    /// Whether links are made and served.
    pub on: bool,
    /// The address links start with (`https://files.example.net`); none: the studio's public address.
    pub url: Option<String>,
    /// A listener of their own for links, which serves nothing else; none: the studio's own port serves them.
    pub listen: Option<SocketAddr>,
    /// The bound on the bytes the links hold, in MiB.
    pub disk_mib: Option<u64>,
}

/// A link as the index keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Link {
    pub id: String,
    /// The SHA-256 of its token, as hex: the token itself is kept nowhere.
    pub hash: String,
    pub workspace: String,
    pub workflow: String,
    pub step: String,
    pub name: String,
    #[serde(rename = "type")]
    pub media_type: String,
    pub size: u64,
    pub sha256: String,
    /// When it was made and when it stops working, in milliseconds since 1970.
    pub made: i64,
    pub expires: i64,
    /// The most times its file may be fetched; none: as often as it is asked for until it expires.
    pub downloads: Option<u64>,
}

/// A link, and what has happened to it so far.
#[derive(Debug, Clone)]
pub(crate) struct Entry {
    pub link: Link,
    /// Where its record is in the index: what decides its place against the bound.
    at: i64,
    /// The fetches counted against its downloads: where each record is, and how many bytes it took.
    fetches: Vec<(i64, u64)>,
    pub revoked: bool,
}

impl Entry {
    /// The bytes its downloads allow, fetched in whole or in parts; none when they are not limited.
    fn allowance(&self) -> Option<u64> {
        self.link
            .downloads
            .map(|d| d.saturating_mul(self.link.size.max(1)))
    }

    /// The bytes fetched before the record at `offset`.
    fn fetched_before(&self, offset: i64) -> u64 {
        self.fetches
            .iter()
            .filter(|(at, _)| *at < offset)
            .map(|(_, n)| *n)
            .sum()
    }

    pub(crate) fn used_up(&self) -> bool {
        self.allowance()
            .is_some_and(|a| self.fetched_before(i64::MAX) >= a)
    }

    /// Whether it no longer works: expired, revoked or its downloads used up.
    pub(crate) fn ended(&self, now: i64) -> bool {
        self.revoked || now >= self.link.expires || self.used_up()
    }

    /// How many whole downloads are left, when they are limited.
    fn downloads_left(&self) -> Option<u64> {
        let size = self.link.size.max(1);
        self.allowance()
            .map(|a| a.saturating_sub(self.fetched_before(i64::MAX)).div_ceil(size))
    }
}

/// What a node knows of the links: the index, read as far as `next`.
#[derive(Debug, Default)]
struct Index {
    entries: HashMap<String, Entry>,
    by_hash: HashMap<String, String>,
    next: i64,
}

impl Index {
    /// One record of the index, at `offset`, taken in.
    fn fold(&mut self, key: &str, value: Option<&[u8]>, offset: i64) {
        let Some((kind, id)) = key.split_once('/') else {
            return;
        };
        let value: Value = value
            .and_then(|v| serde_json::from_slice(v).ok())
            .unwrap_or(Value::Null);
        match kind {
            "link" => {
                let Ok(link) = serde_json::from_value::<Link>(value) else {
                    return;
                };
                if link.id != id || self.entries.contains_key(id) {
                    return;
                }
                self.by_hash.insert(link.hash.clone(), id.to_owned());
                self.entries.insert(
                    id.to_owned(),
                    Entry {
                        link,
                        at: offset,
                        fetches: Vec::new(),
                        revoked: false,
                    },
                );
            }
            "fetch" => {
                if let (Some(e), Some(n)) = (
                    self.entries.get_mut(id),
                    value.get("bytes").and_then(Value::as_u64),
                ) {
                    e.fetches.push((offset, n));
                }
            }
            "revoked" => {
                if let Some(e) = self.entries.get_mut(id) {
                    e.revoked = true;
                }
            }
            "gone" => {
                if let Some(e) = self.entries.remove(id) {
                    self.by_hash.remove(&e.link.hash);
                }
            }
            _ => {}
        }
    }

    /// The links still kept, made before the record at `offset`: how many, and their bytes.
    fn held_before(&self, offset: i64, now: i64) -> (usize, u64) {
        self.entries
            .values()
            .filter(|e| e.at < offset && !e.ended(now))
            .fold((0, 0), |(n, bytes), e| (n + 1, bytes.saturating_add(e.link.size)))
    }
}

/// The installation's links: made, found, counted, revoked and taken away.
#[derive(Debug)]
pub(crate) struct FileLinks {
    shared: Arc<Shared>,
    /// What links start with, when they are on.
    base: Option<String>,
    /// Whether a listener of their own serves them: the studio's own port then serves none.
    own_listener: bool,
    disk: u64,
    index: Mutex<Index>,
    ready: AtomicBool,
    /// What guards their addresses on this node.
    pub(crate) guard: serve::Guard,
}

/// `--file-links-url`, checked: an http or https address with no query, fragment or user name.
fn checked_url(url: &str) -> Result<String, String> {
    let url = url.trim().trim_end_matches('/');
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"));
    let fine = rest.is_some_and(|r| !r.is_empty() && !r.starts_with('/'))
        && !url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '?' | '#' | '@' | '\\'));
    if fine {
        Ok(url.to_owned())
    } else {
        Err(format!(
            "--file-links-url {url:?}: the address links are reached at, as https://files.example.net"
        ))
    }
}

impl FileLinks {
    /// The links as the admin set them; `studio_url` is the studio's public address (`--studio-url`).
    pub(crate) fn new(
        shared: Arc<Shared>,
        settings: &Settings,
        studio_url: Option<&str>,
    ) -> Result<Self, String> {
        let base = match (settings.on, settings.url.as_deref(), settings.listen) {
            (false, ..) => None,
            (true, Some(url), _) => Some(checked_url(url)?),
            (true, None, Some(_)) => {
                return Err(
                    "--file-links-address needs --file-links-url: the address people and services reach that \
                     listener by (https://files.example.net)"
                        .to_owned(),
                );
            }
            (true, None, None) => Some(studio_url.map(str::to_owned).ok_or(
                "--file-links needs the address links are reached at: the studio's public address (--studio-url), \
                 or one of their own (--file-links-url)",
            )?),
        };
        let mib = settings.disk_mib.unwrap_or(DEFAULT_DISK_MIB);
        Ok(Self {
            shared,
            base,
            own_listener: settings.listen.is_some(),
            disk: mib.saturating_mul(1024 * 1024),
            index: Mutex::new(Index::default()),
            ready: AtomicBool::new(false),
            guard: serve::Guard::default(),
        })
    }

    /// Whether links are made and served.
    pub(crate) fn on(&self) -> bool {
        self.base.is_some()
    }

    /// Whether the studio's own port serves links (rather than a listener of their own).
    pub(crate) fn on_studio_port(&self) -> bool {
        self.on() && !self.own_listener
    }

    async fn client(&self) -> Result<openduct_broker::client::Lease, String> {
        self.shared
            .lend()
            .await
            .map_err(|e| format!("cannot reach the broker: {e}"))
    }

    /// The index topic, made the first time.
    async fn ready(&self, client: &mut Routed) -> Result<(), String> {
        if self.ready.load(Ordering::Relaxed) {
            return Ok(());
        }
        let segment = DAY_MS.to_string();
        match client
            .create_topic_with(INDEX, 1, Some(INDEX_RETENTION_MS), &[("segment.ms", &segment)])
            .await
        {
            Ok(()) | Err(ClientError::Refused { code: 36, .. }) => {}
            Err(e) => return Err(format!("cannot make the topic of file links: {e}")),
        }
        self.ready.store(true, Ordering::Relaxed);
        Ok(())
    }

    /// Reads what the index holds past what this node has read.
    pub(crate) async fn refresh(&self) -> Result<(), String> {
        let mut client = self.client().await?;
        self.ready(&mut client).await?;
        let mut index = self.index.lock().await;
        read_index(&mut client, &mut index).await
    }

    /// Writes a record to the index: where it is.
    async fn write(&self, key: &str, value: &Value) -> Result<i64, String> {
        let mut client = self.client().await?;
        self.ready(&mut client).await?;
        let record = Outgoing {
            key: Some(Bytes::from(key.as_bytes().to_vec())),
            value: Some(Bytes::from(value.to_string().into_bytes())),
            headers: Vec::new(),
        };
        client
            .produce(INDEX, 0, &[record], crate::workflows::now_ms())
            .await
            .map_err(|e| format!("cannot keep the link: {e}"))
    }

    /// Reads the index at least as far as `offset`.
    async fn read_past(&self, offset: i64) -> Result<(), String> {
        let mut client = self.client().await?;
        let mut index = self.index.lock().await;
        // A record is read once the cluster holds it: at once on one node, within moments on several.
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        while tokio::time::Instant::now() < deadline {
            read_index(&mut client, &mut index).await?;
            if index.next > offset {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        Err("the index of file links did not answer in time".to_owned())
    }

    /// The link whose token hashes to `hash`, as far as the index says now.
    pub(crate) async fn find(&self, hash: &str) -> Option<Entry> {
        let index = self.index.lock().await;
        let id = index.by_hash.get(hash)?;
        index.entries.get(id).cloned()
    }

    /// Keeps `link`'s file and makes its link, for workspace `workspace`.
    pub(crate) async fn make(&self, workspace: &str, link: NewLink) -> Result<Made, String> {
        let Some(base) = self.base.clone() else {
            return Err(openduct_flow::files::share::OFF.to_owned());
        };
        let now = crate::workflows::now_ms();
        let size = u64::try_from(link.file.bytes.len()).unwrap_or(u64::MAX);
        self.refresh().await?;
        {
            let index = self.index.lock().await;
            self.within_bounds(&index, i64::MAX, now, size)?;
        }
        let id = random_hex(8)?;
        let token = new_token()?;
        let expires = now.saturating_add(i64::try_from(link.expires.as_millis()).unwrap_or(i64::MAX));
        self.keep_file(&id, &link.file.bytes, expires.saturating_sub(now))
            .await?;
        let record = Link {
            id: id.clone(),
            hash: hash_of(&token),
            workspace: workspace.to_owned(),
            workflow: link.workflow,
            step: link.step,
            name: link.file.name.clone(),
            media_type: link.file.media_type.clone(),
            size,
            sha256: sha256_hex(&link.file.bytes),
            made: now,
            expires,
            downloads: link.downloads,
        };
        let at = match self.write(&format!("link/{id}"), &json!(record)).await {
            Ok(at) => at,
            Err(e) => {
                self.take_away(&id, false).await;
                return Err(e);
            }
        };
        // The bound, as the log orders the links of every node.
        self.read_past(at).await?;
        let over = {
            let index = self.index.lock().await;
            self.within_bounds(&index, at, now, size).err()
        };
        if let Some(why) = over {
            self.take_away(&id, true).await;
            return Err(why);
        }
        Ok(Made {
            url: format!("{base}/links/{token}/{}", path_segment(&link.file.name)),
            id,
            expires_at: expires,
        })
    }

    /// Whether one more link of `size` bytes fits beside those made before `offset`.
    fn within_bounds(&self, index: &Index, offset: i64, now: i64, size: u64) -> Result<(), String> {
        let (count, bytes) = index.held_before(offset, now);
        if count >= MOST_LINKS {
            return Err(format!(
                "this installation holds {MOST_LINKS} links already, the most it keeps at once: wait for one to \
                 expire, or revoke one"
            ));
        }
        if bytes.saturating_add(size) > self.disk {
            return Err(format!(
                "this installation's links hold {} MiB of the {} MiB they may (--file-links-disk-mib): wait for one \
                 to expire, revoke one, or give via: a storage credential",
                bytes.div_ceil(1024 * 1024),
                self.disk / (1024 * 1024)
            ));
        }
        Ok(())
    }

    /// Writes a link's file to its own topic.
    async fn keep_file(&self, id: &str, bytes: &[u8], lasts_ms: i64) -> Result<(), String> {
        let topic = bytes_topic(id);
        let mut client = self.client().await?;
        client
            .create_topic(&topic, 1, Some(lasts_ms.saturating_add(DAY_MS)))
            .await
            .map_err(|e| format!("cannot keep the file for its link: {e}"))?;
        let parts: Vec<Outgoing> = if bytes.is_empty() {
            vec![part(Bytes::new())]
        } else {
            bytes
                .chunks(PART)
                .map(|c| part(Bytes::copy_from_slice(c)))
                .collect()
        };
        if let Err(e) = client
            .produce(&topic, 0, &parts, crate::workflows::now_ms())
            .await
        {
            let _ = client.delete_topic(&topic).await;
            return Err(format!("cannot keep the file for its link: {e}"));
        }
        Ok(())
    }

    /// A link's file, read back and checked to be the one kept.
    pub(crate) async fn load(&self, entry: &Entry) -> Result<Vec<u8>, String> {
        let topic = bytes_topic(&entry.link.id);
        let size = usize::try_from(entry.link.size).unwrap_or(usize::MAX);
        let count = size.div_ceil(PART).max(1);
        let mut client = self.client().await?;
        let mut parts: Vec<Option<Bytes>> = vec![None; count];
        let end = i64::try_from(count).unwrap_or(0);
        let mut next = 0;
        while next < end {
            let most = i32::try_from(PART * count + 64 * 1024).unwrap_or(i32::MAX);
            let fetched = client
                .fetch(&topic, &[(0, next)], 0, most)
                .await
                .map_err(|e| format!("cannot read the file: {e}"))?;
            let Some(answer) = fetched.into_iter().next() else {
                break;
            };
            if answer.error_code != 0 {
                return Err("its file is gone".to_owned());
            }
            let before = next;
            let mut batches = answer.batches;
            while !batches.is_empty() {
                let Ok(set) = RecordBatchDecoder::decode_with_custom_compression(
                    &mut batches,
                    Some(records::decompress),
                ) else {
                    break;
                };
                for record in set.records {
                    if record.offset >= next && record.offset < end {
                        let at = usize::try_from(record.offset).unwrap_or(usize::MAX);
                        if let Some(slot) = parts.get_mut(at) {
                            *slot = Some(record.value.unwrap_or_default());
                        }
                        next = record.offset + 1;
                    }
                }
            }
            if next == before {
                break;
            }
        }
        let mut out = Vec::with_capacity(size);
        for part in parts {
            out.extend_from_slice(&part.ok_or("a part of its file is missing")?);
        }
        if sha256_hex(&out) != entry.link.sha256 {
            return Err("its file is not the one kept".to_owned());
        }
        Ok(out)
    }

    /// Counts a fetch of `bytes` against `entry`'s downloads, in the order the log gives every node's fetches:
    /// whether it is allowed.
    pub(crate) async fn take_download(&self, entry: &Entry, bytes: u64) -> Result<bool, String> {
        let Some(allowance) = entry.allowance() else {
            return Ok(true);
        };
        let id = &entry.link.id;
        let at = self
            .write(&format!("fetch/{id}"), &json!({ "bytes": bytes.max(1) }))
            .await?;
        self.read_past(at).await?;
        let index = self.index.lock().await;
        Ok(index
            .entries
            .get(id)
            .is_some_and(|e| !e.revoked && e.fetched_before(at) < allowance))
    }

    /// Revokes link `id` of workspace `workspace`, and takes its file away: whether there was such a link.
    pub(crate) async fn revoke(&self, workspace: &str, id: &str, by: &str) -> Result<bool, String> {
        self.refresh().await?;
        let known = {
            let index = self.index.lock().await;
            index
                .entries
                .get(id)
                .is_some_and(|e| e.link.workspace == workspace)
        };
        if !known {
            return Ok(false);
        }
        let at = crate::workflows::now_ms();
        self.write(&format!("revoked/{id}"), &json!({ "by": by, "at": at }))
            .await?;
        self.take_away(id, true).await;
        Ok(true)
    }

    /// Takes a link's file away: its topic deleted, and - when its record was written - the index told.
    async fn take_away(&self, id: &str, told: bool) {
        if let Ok(mut client) = self.client().await
            && let Err(e) = client.delete_topic(&bytes_topic(id)).await
            && !matches!(e, ClientError::Refused { code: 3, .. })
        {
            tracing::warn!(link = id, error = %e, "cannot take a link's file away yet: tried again later");
            return;
        }
        if told && let Err(e) = self.write(&format!("gone/{id}"), &json!({})).await {
            tracing::warn!(link = id, error = %e, "a link's file was taken away, and the index not told yet");
        }
    }

    /// One look for links that ended: their files taken away. How many.
    pub(crate) async fn sweep(&self) -> Result<usize, String> {
        self.refresh().await?;
        let now = crate::workflows::now_ms();
        let ended: Vec<String> = {
            let index = self.index.lock().await;
            index
                .entries
                .values()
                .filter(|e| e.ended(now))
                .map(|e| e.link.id.clone())
                .collect()
        };
        for id in &ended {
            self.take_away(id, true).await;
        }
        Ok(ended.len())
    }

    /// Every link revoked and its file taken away, and the index emptied: what turning keeping off does.
    pub(crate) async fn forget_all(&self) -> Result<usize, String> {
        self.refresh().await?;
        let ids: Vec<String> = self.index.lock().await.entries.keys().cloned().collect();
        for id in &ids {
            self.write(&format!("revoked/{id}"), &json!({ "by": "keep nothing" }))
                .await?;
            self.take_away(id, true).await;
        }
        let mut client = self.client().await?;
        let end = client
            .list_offset(INDEX, 0, LATEST)
            .await
            .map_err(|e| format!("cannot read the index of file links: {e}"))?;
        client
            .delete_records_before(INDEX, 0, end)
            .await
            .map_err(|e| format!("cannot empty the index of file links: {e}"))?;
        Ok(ids.len())
    }

    /// A workspace's links that still work, newest first, as the studio shows them: never a token.
    pub(crate) async fn list(&self, workspace: &str) -> Vec<Value> {
        let now = crate::workflows::now_ms();
        let index = self.index.lock().await;
        let mut found: Vec<&Entry> = index
            .entries
            .values()
            .filter(|e| e.link.workspace == workspace && !e.ended(now))
            .collect();
        found.sort_by_key(|e| std::cmp::Reverse(e.link.made));
        found.into_iter().map(shown).collect()
    }
}

/// A link as the studio shows it.
fn shown(e: &Entry) -> Value {
    let iso = openduct_flow::runner::iso;
    json!({
        "id": e.link.id, "workflow": e.link.workflow, "step": e.link.step, "name": e.link.name,
        "type": e.link.media_type, "size": e.link.size, "made": iso(e.link.made), "expires_at": iso(e.link.expires),
        "downloads": e.link.downloads, "downloads_left": e.downloads_left(),
    })
}

fn part(bytes: Bytes) -> Outgoing {
    Outgoing {
        key: None,
        value: Some(bytes),
        headers: Vec::new(),
    }
}

/// Reads the index from where `index` stopped to its end, taking each record in.
async fn read_index(client: &mut Routed, index: &mut Index) -> Result<(), String> {
    loop {
        let fetched = client
            .fetch(INDEX, &[(0, index.next)], 0, READ_BYTES)
            .await
            .map_err(|e| format!("cannot read the index of file links: {e}"))?;
        let Some(answer) = fetched.into_iter().next() else {
            return Ok(());
        };
        if answer.error_code == 1 {
            // Past what the store took away: on from where it starts now.
            let start = client.list_offset(INDEX, 0, EARLIEST).await.unwrap_or(0);
            if start <= index.next {
                return Ok(());
            }
            // The links whose records went are gone too: expired days ago, or emptied with all that was kept.
            index.entries.retain(|_, e| e.at >= start);
            let hashes: std::collections::HashSet<&String> =
                index.entries.values().map(|e| &e.link.hash).collect();
            let kept: HashMap<String, String> = index
                .by_hash
                .iter()
                .filter(|(h, _)| hashes.contains(h))
                .map(|(h, id)| (h.clone(), id.clone()))
                .collect();
            index.by_hash = kept;
            index.next = start;
            continue;
        }
        if answer.error_code != 0 {
            return Err(format!(
                "cannot read the index of file links (error {})",
                answer.error_code
            ));
        }
        let before = index.next;
        let mut batches = answer.batches;
        while !batches.is_empty() {
            let Ok(set) =
                RecordBatchDecoder::decode_with_custom_compression(&mut batches, Some(records::decompress))
            else {
                break;
            };
            for record in set.records {
                if record.offset < index.next {
                    continue;
                }
                let key = record
                    .key
                    .as_ref()
                    .map(|k| String::from_utf8_lossy(k).into_owned())
                    .unwrap_or_default();
                index.fold(&key, record.value.as_deref(), record.offset);
                index.next = record.offset + 1;
            }
        }
        if index.next == before || index.next >= answer.high_watermark {
            return Ok(());
        }
    }
}

/// The topic a link's file is kept in.
fn bytes_topic(id: &str) -> String {
    format!("{INDEX}.{id}")
}

/// A new token: the prefix, and 256 random bits as base64url.
fn new_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes)
        .map_err(|_| "the system gave no random bytes".to_owned())?;
    Ok(format!(
        "{TOKEN_PREFIX}{}",
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
    ))
}

fn random_hex(n: usize) -> Result<String, String> {
    let mut bytes = vec![0u8; n];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes)
        .map_err(|_| "the system gave no random bytes".to_owned())?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn sha256_hex(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// What the index keeps of a token: its SHA-256.
pub(crate) fn hash_of(token: &str) -> String {
    sha256_hex(token.as_bytes())
}

/// A file's name as the last part of a link's path: what a service that reads the type from the address sees.
fn path_segment(name: &str) -> String {
    name.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b".-_~".contains(&b) {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// A workspace's runs' links: what its effects make links with.
#[derive(Debug)]
pub(crate) struct WorkspaceLinks {
    pub links: Arc<FileLinks>,
    pub workspace: String,
}

impl Links for WorkspaceLinks {
    fn make<'a>(
        &'a self,
        link: NewLink,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<Made, String>> + Send + 'a>> {
        Box::pin(self.links.make(&self.workspace, link))
    }
}

/// Looks for links that ended every [`SWEEP_EVERY`], on every node, until `stop`: their files taken away - so a file
/// is gone within that of its link's end, whichever node made it, and with links turned off too.
pub(crate) async fn keep_sweeping(links: Arc<FileLinks>, mut stop: tokio::sync::watch::Receiver<bool>) {
    loop {
        if let Err(e) = links.sweep().await {
            tracing::debug!(error = %e, "file links: no sweep this time");
        }
        tokio::select! {
            () = tokio::time::sleep(SWEEP_EVERY) => {}
            _ = stop.changed() => return,
        }
    }
}
