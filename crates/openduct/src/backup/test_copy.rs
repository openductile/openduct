// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A restore's test copy: its marker, and `openduct go-live`, which takes it off.
//!
//! `openduct restore --test-copy` (and every restore drill) writes `test-copy.json` beside the log, in the same step
//! that puts the log in place: there is no moment when the copy is there without it. Every start reads it - `openduct
//! start` or `serve`, whatever flags or settings it is given - and starts the copy paused (openduct-studio's
//! `installation::test_copy` says what that means), on ports of its own unless told others, with no backups or drills
//! on a schedule (they would write to, and delete from, the real installation's backups). It stays a test copy
//! until `openduct go-live` takes the marker off, which a running copy refuses: it goes live at its next start.
//!
//! The marker is in the data folder, not the workspace's notes, so that the copy is found to be one however it is
//! named: `--workspace` or `--data-dir`.

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::path::Path;

use clap::Args;
use serde_json::{Value, json};

use crate::workspace::{Layout, Purpose, Where, resolve};

/// The marker's file, beside the log.
pub(crate) const MARKER: &str = "test-copy.json";

/// The ports a test copy listens on when not told others: the defaults' own, plus 10,000 - so it runs beside the
/// installation it was copied from.
pub(crate) const BROKER: SocketAddr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 19092));
pub(crate) const STUDIO: SocketAddr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 15480));
/// The defaults it moves from.
pub(crate) const DEFAULT_BROKER: SocketAddr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 9092));
#[cfg(feature = "studio")]
pub(crate) const DEFAULT_STUDIO: SocketAddr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 5480));

/// What the marker says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Marker {
    /// The backup put back: its file name, and when it was made.
    pub backup: String,
    pub made: String,
    /// When it was put back.
    pub restored: String,
    /// Put back by a restore drill, which takes the copy away when it is done.
    pub drill: bool,
}

impl Marker {
    fn json(&self) -> Value {
        json!({ "backup": self.backup, "made": self.made, "restored": self.restored, "drill": self.drill })
    }

    fn of_json(value: &Value) -> Option<Self> {
        let text = |name: &str| value.get(name)?.as_str().map(str::to_owned);
        Some(Self {
            backup: text("backup")?,
            made: text("made")?,
            restored: text("restored")?,
            drill: value.get("drill").and_then(Value::as_bool).unwrap_or(false),
        })
    }

    /// A marker for the backup `archive` (made `made`), put back now.
    pub(crate) fn now(archive: &Path, made: &str, drill: bool) -> Self {
        Self {
            backup: archive
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            made: made.to_owned(),
            restored: super::iso(super::now_ms()),
            drill,
        }
    }

    /// What the studio is told of it.
    #[cfg(feature = "studio")]
    pub(crate) fn shown(&self, layout: &Layout) -> openduct_studio::TestCopy {
        openduct_studio::TestCopy {
            backup: self.backup.clone(),
            made: self.made.clone(),
            restored: self.restored.clone(),
            go_live: go_live_command(layout),
        }
    }
}

/// The marker in the data folder `data`, if there is one. One that cannot be read is still a marker: a copy is never
/// started live because its marker was damaged.
pub(crate) fn read(data: &Path) -> Option<Marker> {
    let path = data.join(MARKER);
    let text = match std::fs::read(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(_) => Vec::new(),
    };
    let read = serde_json::from_slice::<Value>(&text).ok();
    Some(read.as_ref().and_then(Marker::of_json).unwrap_or_else(|| Marker {
        backup: "(its marker could not be read)".to_owned(),
        made: "?".to_owned(),
        restored: "?".to_owned(),
        drill: false,
    }))
}

/// Writes the marker into the data folder `data`.
pub(crate) fn write(data: &Path, marker: &Marker) -> Result<(), String> {
    std::fs::create_dir_all(data).map_err(|e| format!("{}: {e}", data.display()))?;
    let path = data.join(MARKER);
    let text = serde_json::to_vec_pretty(&marker.json()).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))
}

/// The command that takes the marker off, as it is typed for the copy laid out as `layout`.
pub(crate) fn go_live_command(layout: &Layout) -> String {
    match &layout.workspace {
        Some(w) if layout.data == w.join("data") => format!("openduct go-live --workspace {}", w.display()),
        _ => format!("openduct go-live --data-dir {}", layout.data.display()),
    }
}

/// The words a test copy is started with.
pub(crate) fn said(marker: &Marker, layout: &Layout) -> String {
    format!(
        "A restore TEST COPY of {} (made {}): every trigger is paused and steps reach nothing outside. To make it \
         live, stop it and run: {}",
        marker.backup,
        marker.made,
        go_live_command(layout)
    )
}

#[derive(Debug, Args)]
pub(crate) struct GoLiveArgs {
    /// The test copy: --workspace, or --data-dir.
    #[command(flatten)]
    place: Where,
}

/// `openduct go-live`: the test copy's marker taken off. It is live from its next start.
pub(crate) fn go_live(args: &GoLiveArgs) -> Result<(), String> {
    if args.place.workspace.is_none() && args.place.data_dir.is_none() {
        return Err(
            "say which test copy goes live: --workspace <its folder>, or --data-dir <its data folder>"
                .to_owned(),
        );
    }
    let layout = resolve(&args.place, Purpose::Look)?;
    let Some(marker) = read(&layout.data) else {
        return Err(format!(
            "{} is not a restore test copy: it is live already",
            layout.top().display()
        ));
    };
    if crate::status_cmd::running(&layout.data) {
        return Err(format!(
            "the test copy at {} is running: stop it first, then run this again - it goes live at its next start",
            layout.top().display()
        ));
    }
    let path = layout.data.join(MARKER);
    std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let start = match &layout.workspace {
        Some(w) => format!("openduct start --workspace {}", w.display()),
        None => format!("openduct start --data-dir {}", layout.data.display()),
    };
    println!(
        "{} is no longer a test copy of {}. From its next start it is live: its schedules fire, its webhooks and \
         forms start runs, and its steps reach the systems they name. Make sure the installation it was copied \
         from is stopped, unless both are meant to run.",
        layout.top().display(),
        marker.backup
    );
    println!("Start it: {start}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::How;

    #[test]
    fn a_marker_is_read_as_written_and_a_damaged_one_still_holds() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read(dir.path()), None);
        let marker = Marker::now(
            Path::new("/b/openduct-backup-20261213-213501Z.tar.gz"),
            "2026-12-13T21:35:01Z",
            false,
        );
        assert_eq!(marker.backup, "openduct-backup-20261213-213501Z.tar.gz");
        write(dir.path(), &marker).unwrap();
        assert_eq!(read(dir.path()), Some(marker));
        // Damaged: still a test copy, never started live by mistake.
        std::fs::write(dir.path().join(MARKER), b"{ half").unwrap();
        assert!(read(dir.path()).is_some());
    }

    #[test]
    fn the_command_that_takes_it_off_names_the_copy_as_it_is_reached() {
        let ws = Layout::of_workspace(Path::new("/srv/copy"), How::Given);
        assert_eq!(go_live_command(&ws), "openduct go-live --workspace /srv/copy");
        let dd = Layout::of_data_dir(Path::new("/srv/data"), How::DataDir);
        assert_eq!(go_live_command(&dd), "openduct go-live --data-dir /srv/data");
        let marker = Marker::now(Path::new("b.tar.gz"), "then", false);
        let words = said(&marker, &ws);
        assert!(words.contains("TEST COPY") && words.contains("openduct go-live --workspace /srv/copy"));
    }

    #[test]
    fn go_live_takes_the_marker_off_once_and_only_from_a_copy() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("copy").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("meta.json"), b"{}").unwrap();
        write(&data, &Marker::now(Path::new("b.tar.gz"), "then", false)).unwrap();
        let args = GoLiveArgs {
            place: Where {
                workspace: Some(dir.path().join("copy")),
                data_dir: None,
            },
        };
        go_live(&args).unwrap();
        assert_eq!(read(&data), None);
        assert!(go_live(&args).unwrap_err().contains("live already"));
        let nowhere = GoLiveArgs {
            place: Where {
                workspace: None,
                data_dir: None,
            },
        };
        assert!(go_live(&nowhere).unwrap_err().contains("say which test copy"));
    }
}
