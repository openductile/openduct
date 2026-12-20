// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What an installation's log holds, counted: workflows, their versions, runs, credentials, schedules and data
//! tables, with the newest version saved and the newest run kept. Counted the same way from a backup's files as
//! from a running broker - what a backup notes in its BACKUP.json, and what a restore drill finds again in the copy
//! it started.
//!
//! Each counted topic is read as the studio reads it: the last record of a key is its value, and a record with no
//! value takes the key away. So a count is of what is there now - a workflow deleted is not counted, nor a run its
//! workflow's history no longer keeps - and it stays the same however often the log has been compacted.
//!
//! Credentials are only ever opened to see that they open: their values are dropped at once, never kept, shown or
//! written. What is said of one that does not open is its name.

use std::collections::{BTreeMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Duration;

use bytes::Bytes;
use kafka_protocol::records::RecordBatchDecoder;
use openduct_broker::client::{EARLIEST, LATEST, Routed, records};
use serde::{Deserialize, Serialize};

use crate::model::{
    CREDENTIALS, CredentialRecord, DEFINITIONS, TRIGGERS, TriggerRecord, VERSIONS, Version, WORKFLOWS,
    WorkflowRecord, definition_key, version_key,
};

/// The data tables' topic.
const TABLES: &str = crate::tables::store::TOPIC;
/// How long a connection to the broker may take.
const CONNECT: Duration = Duration::from_secs(10);
/// The most bytes one read asks for.
const READ_BYTES: i32 = 4 * 1024 * 1024;
/// The most names of credentials that do not open said: enough to start looking.
const NAMED: usize = 10;

/// What is counted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    pub workflows: u64,
    pub versions: u64,
    pub runs: u64,
    pub credentials: u64,
    /// Schedules that are on.
    pub schedules: u64,
    /// Data tables, and their rows.
    pub tables: u64,
    pub rows: u64,
    /// The newest version saved: the last change made to any workflow.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub newest_version: Option<NewestVersion>,
    /// The newest run kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub newest_run: Option<NewestRun>,
}

/// The newest version saved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewestVersion {
    /// The workflow's id and name.
    pub workflow: String,
    pub name: String,
    pub version: u64,
    /// Its definition's hash: what the version holds, not just its number.
    pub hash: String,
    /// When it was saved, in milliseconds since 1970 (to the second: versions keep no finer).
    pub saved: u64,
}

/// The newest run kept: the last written to any workflow's history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewestRun {
    /// The workflow's id, and the run's.
    pub workflow: String,
    pub run: String,
    /// When it was kept, in milliseconds since 1970.
    pub kept: i64,
}

/// Whether `topic` is one counted.
pub fn counted(topic: &str) -> bool {
    matches!(
        topic,
        WORKFLOWS | VERSIONS | DEFINITIONS | CREDENTIALS | TRIGGERS | TABLES
    ) || runs_of(topic).is_some()
}

/// The workflow whose history `topic` is.
fn runs_of(topic: &str) -> Option<&str> {
    topic
        .strip_prefix(openduct_flow::runner::PREFIX)?
        .strip_suffix(".runs")
}

/// A key's hash: what is held of the keys there may be millions of (runs, rows).
fn hashed(parts: &[&[u8]]) -> u64 {
    let mut h = DefaultHasher::new();
    parts.hash(&mut h);
    h.finish()
}

/// The records read so far, as they stand.
#[derive(Debug, Default)]
pub struct Tally {
    workflows: BTreeMap<String, WorkflowRecord>,
    versions: BTreeMap<String, Version>,
    definitions: HashSet<String>,
    credentials: BTreeMap<String, CredentialRecord>,
    triggers: BTreeMap<String, TriggerRecord>,
    tables: HashSet<String>,
    rows: HashSet<u64>,
    runs: HashSet<u64>,
    newest_run: Option<NewestRun>,
    /// Records that are not what their topic holds: said, not counted.
    unread: u64,
}

impl Tally {
    /// The records of `batches` (one or more record batches of `topic`, as stored) from offset `from` on; answers
    /// the offset after the last record read (`from` when there was none). A batch cut short at the end - a read's
    /// last - is left for the next read, once another was read before it.
    pub fn add(&mut self, topic: &str, mut batches: Bytes, from: i64) -> Result<i64, String> {
        let mut next = from;
        let mut read_one = false;
        while !batches.is_empty() {
            let set = match RecordBatchDecoder::decode_with_custom_compression(
                &mut batches,
                Some(records::decompress),
            ) {
                Ok(set) => set,
                Err(_) if read_one => break,
                Err(e) => return Err(format!("a record batch of {topic} does not read: {e}")),
            };
            read_one = true;
            for record in set.records {
                if record.offset < next || record.control {
                    continue;
                }
                next = record.offset + 1;
                let Some(key) = record.key.as_ref() else {
                    continue;
                };
                self.apply(topic, key, record.value.as_ref(), record.timestamp);
            }
        }
        Ok(next)
    }

    /// One record: `value` the key's value now, or none to take it away.
    fn apply(&mut self, topic: &str, key: &[u8], value: Option<&Bytes>, at: i64) {
        let text = String::from_utf8_lossy(key).into_owned();
        if let Some(workflow) = runs_of(topic) {
            let h = hashed(&[topic.as_bytes(), key]);
            if value.is_some() {
                self.runs.insert(h);
                if self.newest_run.as_ref().is_none_or(|n| at >= n.kept) {
                    self.newest_run = Some(NewestRun {
                        workflow: workflow.to_owned(),
                        run: text,
                        kept: at,
                    });
                }
            } else {
                self.runs.remove(&h);
            }
            return;
        }
        if topic == TABLES {
            match (text.strip_prefix("t/"), text.starts_with("r/"), value) {
                (Some(_), _, Some(_)) => {
                    self.tables.insert(text);
                }
                (Some(_), _, None) => {
                    self.tables.remove(&text);
                }
                (None, true, Some(_)) => {
                    self.rows.insert(hashed(&[key]));
                }
                (None, true, None) => {
                    self.rows.remove(&hashed(&[key]));
                }
                _ => {}
            }
            return;
        }
        let Some(value) = value else {
            match topic {
                WORKFLOWS => drop(self.workflows.remove(&text)),
                VERSIONS => drop(self.versions.remove(&text)),
                DEFINITIONS => drop(self.definitions.remove(&text)),
                CREDENTIALS => drop(self.credentials.remove(&text)),
                TRIGGERS => drop(self.triggers.remove(&text)),
                _ => {}
            }
            return;
        };
        let read = match topic {
            WORKFLOWS => serde_json::from_slice(value).map(|r| drop(self.workflows.insert(text, r))),
            VERSIONS => serde_json::from_slice(value).map(|r| drop(self.versions.insert(text, r))),
            // What a definition holds is not counted: only that it is there.
            DEFINITIONS => {
                self.definitions.insert(text);
                Ok(())
            }
            CREDENTIALS => serde_json::from_slice(value).map(|r| drop(self.credentials.insert(text, r))),
            TRIGGERS => serde_json::from_slice(value).map(|r| drop(self.triggers.insert(text, r))),
            _ => Ok(()),
        };
        if read.is_err() {
            self.unread += 1;
        }
    }

    /// The counts, as the records read stand.
    pub fn counts(&self) -> Counts {
        let workflows = self.workflows.values().filter(|w| w.deleted.is_none());
        let newest_version = self
            .versions
            .values()
            .max_by_key(|v| (v.created, v.number))
            .map(|v| NewestVersion {
                workflow: v.workflow.clone(),
                name: self
                    .workflows
                    .get(&v.workflow)
                    .map(|w| w.name.clone())
                    .unwrap_or_default(),
                version: v.number,
                hash: v.hash.clone(),
                saved: v.created.saturating_mul(1000),
            });
        let len = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
        Counts {
            workflows: len(workflows.count()),
            versions: len(self.versions.len()),
            runs: len(self.runs.len()),
            credentials: len(self.live_credentials().count()),
            schedules: len(self
                .triggers
                .values()
                .filter(|t| t.active && t.kind == "schedule")
                .count()),
            tables: len(self.tables.len()),
            rows: len(self.rows.len()),
            newest_version,
            newest_run: self.newest_run.clone(),
        }
    }

    /// Records that did not read as their topic's: none, in a log OpenDuct wrote.
    pub fn unread(&self) -> u64 {
        self.unread
    }

    fn live_credentials(&self) -> impl Iterator<Item = (&String, &CredentialRecord)> {
        self.credentials.iter().filter(|(_, c)| c.deleted.is_none())
    }

    /// Opens every credential with `key`, to see that it opens - its values are dropped at once.
    pub fn credentials_open(&self, key: &[u8]) -> Result<Opened, String> {
        let vault = crate::credentials::Vault::from_key(key)?;
        let mut opened = Opened::default();
        for (bound, record) in self.live_credentials() {
            // One made but never given its values holds nothing to open.
            if record.sealed.is_empty() {
                opened.empty += 1;
                continue;
            }
            if vault.open(bound, &record.sealed).is_some() {
                opened.opened += 1;
            } else {
                opened.not_opened += 1;
                if opened.named.len() < NAMED {
                    opened.named.push(bound.clone());
                }
            }
        }
        Ok(opened)
    }

    /// Whether the newest version a backup noted is here, as it was: the version, of the same definition, with the
    /// definition itself.
    pub fn has_version(&self, newest: &NewestVersion) -> bool {
        let Some(version) = self.versions.get(&version_key(&newest.workflow, newest.version)) else {
            return false;
        };
        let workspace = self
            .workflows
            .get(&newest.workflow)
            .map(|w| w.workspace.as_str())
            .unwrap_or_default();
        version.hash == newest.hash
            && self
                .definitions
                .contains(&definition_key(workspace, &newest.hash))
    }

    /// Whether the newest run a backup noted is here.
    pub fn has_run(&self, newest: &NewestRun) -> bool {
        let topic = openduct_flow::runner::Topics::of(&newest.workflow).runs;
        self.runs
            .contains(&hashed(&[topic.as_bytes(), newest.run.as_bytes()]))
    }

    /// The workflows whose newest version's definition is missing: none, when the log is whole.
    pub fn without_definition(&self) -> Vec<String> {
        self.workflows
            .values()
            .filter(|w| w.deleted.is_none() && !w.hash.is_empty())
            .filter(|w| !self.definitions.contains(&definition_key(&w.workspace, &w.hash)))
            .map(|w| w.name.clone())
            .collect()
    }
}

/// What opening the credentials found. Never a value: counts, and the names of those that did not open.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Opened {
    pub opened: u64,
    pub not_opened: u64,
    /// Made, never given values: nothing to open.
    pub empty: u64,
    /// `workspace/environment/name` of the first that did not open.
    pub named: Vec<String>,
}

/// Every counted topic of the broker at `broker`, read from its start to its end as it is now.
pub async fn of_broker(broker: &str) -> Result<Tally, String> {
    let unreachable = |e: openduct_broker::client::ClientError| format!("the copy's broker: {e}");
    let mut client = Routed::connect(broker, CONNECT).await.map_err(unreachable)?;
    let topics = client.topics().await.map_err(unreachable)?;
    let mut tally = Tally::default();
    for topic in topics.iter().filter(|t| counted(&t.name)) {
        for p in 0..i32::try_from(topic.partitions).unwrap_or(i32::MAX) {
            let end = client
                .list_offset(&topic.name, p, LATEST)
                .await
                .map_err(unreachable)?;
            let mut next = client
                .list_offset(&topic.name, p, EARLIEST)
                .await
                .map_err(unreachable)?;
            while next < end {
                let fetched = client
                    .fetch(&topic.name, &[(p, next)], 0, READ_BYTES)
                    .await
                    .map_err(unreachable)?;
                let Some(answer) = fetched.into_iter().next() else {
                    return Err(format!("the copy's broker gave nothing of {}", topic.name));
                };
                if answer.error_code != 0 {
                    return Err(format!(
                        "the copy's broker cannot read {} (error code {})",
                        topic.name, answer.error_code
                    ));
                }
                let moved = tally.add(&topic.name, answer.batches, next)?;
                if moved <= next {
                    // Nothing more to read below the end: offsets compaction left out.
                    break;
                }
                next = moved;
            }
        }
    }
    Ok(tally)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kafka_protocol::records::{
        Compression, Record, RecordBatchEncoder, RecordEncodeOptions, TimestampType,
    };

    fn batch(base: i64, records: &[(&str, Option<String>)]) -> Bytes {
        let records: Vec<Record> = records
            .iter()
            .enumerate()
            .map(|(i, (key, value))| Record {
                transactional: false,
                control: false,
                partition_leader_epoch: 0,
                producer_id: -1,
                producer_epoch: -1,
                timestamp_type: TimestampType::Creation,
                offset: base + i64::try_from(i).unwrap(),
                sequence: i32::try_from(i).unwrap().wrapping_sub(1),
                timestamp: 1_000 + base + i64::try_from(i).unwrap(),
                key: Some(Bytes::from(key.as_bytes().to_vec())),
                value: value.clone().map(|v| Bytes::from(v.into_bytes())),
                headers: Default::default(),
                delete_horizon: false,
            })
            .collect();
        let mut out = bytes::BytesMut::new();
        RecordBatchEncoder::encode(
            &mut out,
            &records,
            &RecordEncodeOptions {
                version: 2,
                compression: Compression::None,
            },
        )
        .unwrap();
        out.freeze()
    }

    fn workflow(id: &str, hash: &str, deleted: bool) -> String {
        serde_json::json!({
            "schema": 1, "id": id, "workspace": "w", "environment": "production", "name": format!("{id} name"),
            "version": 1, "hash": hash, "active": true, "hook": "h", "created": 1, "updated": 1, "by": "u",
            "deleted": if deleted { Some(5) } else { None },
        })
        .to_string()
    }

    #[test]
    fn what_is_there_now_is_counted_and_the_newest_found_again() {
        let mut t = Tally::default();
        let next = t
            .add(
                WORKFLOWS,
                batch(
                    0,
                    &[
                        ("a", Some(workflow("a", "h1", false))),
                        ("b", Some(workflow("b", "h2", false))),
                    ],
                ),
                0,
            )
            .unwrap();
        assert_eq!(next, 2);
        // b deleted, then a record before `from` is not read again.
        t.add(WORKFLOWS, batch(2, &[("b", Some(workflow("b", "h2", true)))]), 2)
            .unwrap();
        t.add(WORKFLOWS, batch(0, &[("c", Some(workflow("c", "h3", false)))]), 1)
            .unwrap();
        let version = |wf: &str, n: u64, hash: &str, at: u64| {
            serde_json::json!({ "schema": 1, "workflow": wf, "number": n, "hash": hash, "created": at, "by": "u" })
                .to_string()
        };
        t.add(
            VERSIONS,
            batch(
                0,
                &[
                    ("a/0000000001", Some(version("a", 1, "h1", 10))),
                    ("b/0000000001", Some(version("b", 1, "h2", 5))),
                ],
            ),
            0,
        )
        .unwrap();
        t.add(DEFINITIONS, batch(0, &[("w/h1", Some("{}".to_owned()))]), 0)
            .unwrap();
        let runs = "__openduct.flow.a.runs";
        t.add(
            runs,
            batch(
                0,
                &[
                    ("r1", Some("{}".to_owned())),
                    ("r2", Some("{}".to_owned())),
                    ("r1", None),
                ],
            ),
            0,
        )
        .unwrap();
        t.add(
            TABLES,
            batch(
                0,
                &[
                    ("t/x", Some("{}".to_owned())),
                    ("r/x/00000000000000000001", Some("{}".to_owned())),
                    ("n/x", Some("1".to_owned())),
                ],
            ),
            0,
        )
        .unwrap();
        let counts = t.counts();
        assert_eq!(
            (
                counts.workflows,
                counts.versions,
                counts.runs,
                counts.tables,
                counts.rows
            ),
            (1, 2, 1, 1, 1)
        );
        let newest = counts.newest_version.clone().unwrap();
        assert_eq!(
            (newest.workflow.as_str(), newest.version, newest.name.as_str()),
            ("a", 1, "a name")
        );
        assert!(t.has_version(&newest));
        let run = counts.newest_run.clone().unwrap();
        assert_eq!((run.workflow.as_str(), run.run.as_str()), ("a", "r2"));
        assert!(t.has_run(&run));
        // Another copy, without them: not found.
        let other = Tally::default();
        assert!(!other.has_version(&newest) && !other.has_run(&run));
        // A version whose definition is gone is not the version as it was.
        let mut changed = newest;
        changed.hash = "h9".to_owned();
        assert!(!t.has_version(&changed));
        // The same counts, read back as JSON (what BACKUP.json holds).
        let back: Counts = serde_json::from_value(serde_json::to_value(&counts).unwrap()).unwrap();
        assert_eq!(back, counts);
    }

    #[test]
    fn credentials_open_with_their_key_and_only_names_are_said() {
        let key = [7u8; 32];
        let vault = crate::credentials::Vault::from_key(&key).unwrap();
        let fields: BTreeMap<String, String> = [("token".to_owned(), "invented-value".to_owned())].into();
        let sealed = vault.seal("w/production/shop", &fields).unwrap();
        let record = |name: &str, sealed: &str| {
            serde_json::json!({
                "schema": 1, "workspace": "w", "environment": "production", "name": name, "kind": "api_key",
                "fields": ["token"], "sealed": sealed, "updated": 1, "by": "u",
            })
            .to_string()
        };
        let mut t = Tally::default();
        t.add(
            CREDENTIALS,
            batch(
                0,
                &[
                    ("w/production/shop", Some(record("shop", &sealed))),
                    // Sealed for another name: it does not open under this one.
                    ("w/production/moved", Some(record("moved", &sealed))),
                    ("w/production/new", Some(record("new", ""))),
                ],
            ),
            0,
        )
        .unwrap();
        assert_eq!(t.counts().credentials, 3);
        let opened = t.credentials_open(&key).unwrap();
        assert_eq!((opened.opened, opened.not_opened, opened.empty), (1, 1, 1));
        assert_eq!(opened.named, ["w/production/moved"]);
        let said = serde_json::to_string(&opened).unwrap();
        assert!(!said.contains("invented-value"));
        let wrong = t.credentials_open(&[8u8; 32]).unwrap();
        assert_eq!((wrong.opened, wrong.not_opened), (0, 2));
    }

    #[test]
    fn only_the_topics_a_backup_counts_are_counted() {
        for topic in [
            WORKFLOWS,
            VERSIONS,
            CREDENTIALS,
            TRIGGERS,
            TABLES,
            "__openduct.flow.abc.runs",
        ] {
            assert!(counted(topic), "{topic}");
        }
        for topic in [
            "__openduct.flow.abc.in",
            "__openduct.model.users",
            "orders",
            "__openduct.flow.x.runs.y",
        ] {
            assert!(!counted(topic), "{topic}");
        }
    }
}
