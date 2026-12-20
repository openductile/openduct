// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The other workflows a test run may run, read from a folder of this machine: `openduct workflow test
//! --workflows-dir <dir>`. A `run_workflow` step names a workflow by its id in a studio; in a folder of files it is
//! named as a push of the folder reads it - by the workflow's name - or by its file's name without the ending. The
//! workflow found runs as a test run too: nothing is sent.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;

use openduct_expr::Value;

/// The endings a workflow file has.
const ENDINGS: &[&str] = &["yaml", "yml", "json"];

/// The workflow files of one folder (not of the folders in it).
#[derive(Debug)]
struct Folder {
    dir: PathBuf,
}

/// The workflows of the files in `dir`, for a test run's `run_workflow` steps.
pub(crate) fn of(dir: &Path) -> Arc<dyn openduct_flow::Workflows> {
    Arc::new(Folder {
        dir: dir.to_path_buf(),
    })
}

impl openduct_flow::Workflows for Folder {
    fn definition<'a>(
        &'a self,
        id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>> {
        Box::pin(async move { find(&self.dir, id).map(|d| Value::from_json(&d)) })
    }
}

/// The definition of a workflow file.
fn read(path: &Path) -> Result<serde_json::Value, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    Ok(openduct_studio::workflow_files::read(&path.display().to_string(), &text)?.definition)
}

/// Every workflow file of `dir` with its definition, in the order of their names: a file that is not a workflow is
/// left out.
pub(crate) fn every(dir: &Path) -> Result<Vec<(PathBuf, serde_json::Value)>, String> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("cannot read {}: {e}", dir.display()))?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| ENDINGS.contains(&e.to_ascii_lowercase().as_str()))
        })
        .collect();
    files.sort();
    Ok(files
        .into_iter()
        .filter_map(|path| read(&path).ok().map(|definition| (path, definition)))
        .collect())
}

/// The definition of the workflow `said` names in `dir`: the file called `<said>.yaml` (or .yml, .json), or else the
/// one file whose workflow has that name.
pub(crate) fn find(dir: &Path, said: &str) -> Result<serde_json::Value, String> {
    let said = said.trim();
    // A name that could leave the folder is no file's name; it may still be a workflow's.
    let plain = !said.is_empty() && !said.contains(['/', '\\']) && !said.starts_with('.');
    if plain {
        for ending in ENDINGS {
            let path = dir.join(format!("{said}.{ending}"));
            if path.is_file() {
                return read(&path);
            }
        }
    }
    let mut named: Vec<(PathBuf, serde_json::Value)> = every(dir)?
        .into_iter()
        .filter(|(_, definition)| {
            definition
                .get("name")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                == Some(said)
        })
        .collect();
    match named.len() {
        0 => Err(format!(
            "there is no workflow {said:?} in {}: a file called {said}.yaml, or one whose name is {said:?}",
            dir.display()
        )),
        1 => Ok(named.remove(0).1),
        n => Err(format!(
            "{n} files in {} hold a workflow called {said:?} ({}): name the one meant by its file",
            dir.display(),
            named
                .iter()
                .filter_map(|(p, _)| p.file_name().map(|f| f.to_string_lossy().into_owned()))
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn a_workflow_is_found_by_its_files_name_or_its_own_and_nowhere_else() {
        let dir = tempfile::tempdir().unwrap();
        let write = |file: &str, text: &str| std::fs::write(dir.path().join(file), text).unwrap();
        write(
            "price-an-order.yaml",
            "name: Price an order\ntrigger: manual\nsteps: []\n",
        );
        write(
            "ship.yml",
            "name: Ship it\non: true\ntrigger: manual\nsteps: []\n",
        );
        write("notes.yaml", "- not\n- a workflow\n");
        write("copy-one.yaml", "name: Twice\ntrigger: manual\nsteps: []\n");
        write("copy-two.yaml", "name: Twice\ntrigger: manual\nsteps: []\n");
        std::fs::create_dir(dir.path().join("inner")).unwrap();
        std::fs::write(
            dir.path().join("inner/deep.yaml"),
            "name: Deep\ntrigger: manual\nsteps: []\n",
        )
        .unwrap();

        let by_file = find(dir.path(), "price-an-order").unwrap();
        assert_eq!(by_file["name"], "Price an order");
        assert_eq!(find(dir.path(), " Price an order ").unwrap(), by_file);
        let shipped = find(dir.path(), "Ship it").unwrap();
        assert!(
            shipped.get("on").is_none(),
            "the file's own on is not the workflow's"
        );
        assert!(find(dir.path(), "Deep").unwrap_err().contains("no workflow"));
        assert!(find(dir.path(), "../x").unwrap_err().contains("no workflow"));
        assert!(find(dir.path(), "inner/deep").is_err());
        let twice = find(dir.path(), "Twice").unwrap_err();
        assert!(
            twice.contains("copy-one.yaml") && twice.contains("copy-two.yaml"),
            "{twice}"
        );
        assert_eq!(find(dir.path(), "copy-two").unwrap()["name"], "Twice");
    }
}
