// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Turning keeping off, confirmed: what was kept of runs' values is taken from the broker's disk at once - every
//! workflow's history and set-aside failures, the keys of its webhook's calls and their answers, the data tables and
//! workflows' state, agents' memories, the files runs made - the runs still waiting written again sealed, and every other topic trimmed as Keep nothing trims it. The
//! runs' traces and lineage beside the log, which hold the words of their errors, are emptied too. Configuration
//! (workflows, credentials, files uploaded, settings), the audit log and the program's own log are not touched.
//!
//! This is the one list of what is deleted: a new store of runs' values is added here.

use openduct_flow::runner::PREFIX;

use crate::State;

/// Whether `topic` holds what runs kept of their values.
fn holds_kept_values(topic: &str) -> bool {
    let a_workflows = topic.strip_prefix(PREFIX).is_some_and(|rest| {
        [".runs", ".failed", ".steps", ".keys"]
            .iter()
            .any(|end| rest.ends_with(end))
    });
    a_workflows
        || topic == crate::tables::store::TOPIC
        || topic == openduct_flow::agent::MEMORY_TOPIC
        || topic.starts_with("__openduct.run-files.")
        || topic.starts_with(crate::file_links::INDEX)
}

/// Deletes what was kept: how many partitions it emptied.
pub(super) async fn delete_kept(state: &State) -> Result<usize, String> {
    // Files shared by link: every link revoked, its file's topic deleted, the index emptied.
    let links = state.file_links.forget_all().await?;
    let mut client = state
        .shared
        .lend()
        .await
        .map_err(|e| format!("cannot reach the broker: {e}"))?;
    let topics = client
        .topics()
        .await
        .map_err(|e| format!("cannot list topics: {e}"))?;
    let mut emptied = 0;
    for topic in topics.iter().filter(|t| holds_kept_values(&t.name)) {
        for partition in 0..i32::try_from(topic.partitions).unwrap_or(0) {
            client
                .delete_records_before(&topic.name, partition, -1)
                .await
                .map_err(|e| format!("{}: {e}", topic.name))?;
            emptied += 1;
        }
    }
    drop(client);
    if let Some(dir) = &state.log_dir {
        emptied += emptied_files(&dir.join("traces")) + emptied_files(&dir.join("lineage"));
    }
    state.waits.compact_now().await?;
    let readers = super::readers(state).await;
    openduct_flow::keep_values::trim::sweep(&state.shared, crate::workflows::now_ms(), &readers).await?;
    tracing::warn!(
        partitions = emptied,
        links,
        "what runs kept of their values is deleted"
    );
    Ok(emptied + links)
}

/// Empties every file in `dir` (one still being written to goes on from nothing): how many.
fn emptied_files(dir: &std::path::Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut emptied = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            match std::fs::OpenOptions::new()
                .write(true)
                .open(&path)
                .and_then(|f| f.set_len(0))
            {
                Ok(()) => emptied += 1,
                Err(e) => {
                    tracing::warn!(file = %path.display(), error = %e, "a file runs kept could not be emptied")
                }
            }
        }
    }
    emptied
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_runs_kept_of_their_values_is_deleted() {
        for deleted in [
            "__openduct.flow.orders.runs",
            "__openduct.flow.orders.failed",
            "__openduct.flow.orders.steps",
            "__openduct.flow.orders.keys",
            "__openduct.model.tables",
            "__openduct.memory",
            "__openduct.run-files.ws-1",
            "__openduct.file-links",
            "__openduct.file-links.5f2c0a9e1b7d4c3a",
        ] {
            assert!(holds_kept_values(deleted), "{deleted}");
        }
        for kept in [
            "__openduct.flow.orders.in",
            "__openduct.flow.waits",
            "__openduct.model.workflows",
            "__openduct.model.credentials",
            "__openduct.model.file-bodies",
            "__openduct.model.keeping",
            "__openduct.audit.ws-1",
            "readings",
        ] {
            assert!(!holds_kept_values(kept), "{kept}");
        }
    }
}
