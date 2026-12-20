// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Where the workspace is when no `--workspace` is given: worked out from what is known of the machine and of the
//! account OpenDuct runs as, with nothing read from the system here - so every system's answer is tested on any.
//!
//! | System | A service, or an account that may write there | A person without rights to that folder |
//! |---|---|---|
//! | Linux and macOS (and other Unix systems), in a container too | `/opt/openduct/workspace` | `~/OpenDuct/workspace` |
//! | Windows | `C:\OpenDuct\workspace` (the system's drive) | `%USERPROFILE%\OpenDuct\workspace` |
//!
//! One place on every Unix system, so a workspace is found the same way on each. A Mac has no `/opt` until an
//! administrator makes it, and only an administrator may make folders there - unlike the Mac's Shared folder (beside
//! the accounts' home folders), where every account of the Mac may make folders, so another account could make
//! `OpenDuct` there first and hold what the service then keeps in it, keys included.

use std::path::{Path, PathBuf};

/// The kind of system OpenDuct runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum System {
    Linux,
    MacOs,
    Windows,
    /// Another Unix system (a BSD): as Linux.
    OtherUnix,
}

impl System {
    pub(crate) fn this() -> Self {
        if cfg!(target_os = "linux") {
            Self::Linux
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(windows) {
            Self::Windows
        } else {
            Self::OtherUnix
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Linux => "Linux",
            Self::MacOs => "macOS",
            Self::Windows => "Windows",
            Self::OtherUnix => "this system",
        }
    }
}

/// Which of the two places a default workspace is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Chosen {
    /// The machine's: a service's, or an account's that may write there.
    Machine(System),
    /// The account's own, in its home folder.
    Person(System),
}

impl Chosen {
    /// Why this place, in words.
    pub(crate) fn said(self) -> String {
        match self {
            Self::Machine(s) => format!("the default for a service on {}", s.name()),
            Self::Person(s) => format!(
                "the default for a person on {}: no rights to the machine's own place",
                s.name()
            ),
        }
    }
}

/// What is known of the machine and of the account OpenDuct runs as.
pub(crate) struct Machine<'a> {
    pub system: System,
    /// The account's home folder (`HOME`, or `USERPROFILE` on Windows).
    pub home: Option<PathBuf>,
    /// Windows: the drive the system is on (`SystemDrive`, as `C:`).
    pub drive: Option<String>,
    /// Whether a folder is there.
    pub exists: &'a dyn Fn(&Path) -> bool,
    /// Whether this account may write in a folder that is there.
    pub writable: &'a dyn Fn(&Path) -> bool,
    /// Makes a folder and those above it; false when this account may not.
    pub make: &'a dyn Fn(&Path) -> bool,
}

impl std::fmt::Debug for Machine<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Machine")
            .field("system", &self.system)
            .field("home", &self.home)
            .field("drive", &self.drive)
            .finish_non_exhaustive()
    }
}

/// A drive as Windows names one: a letter and a colon.
fn drive_ok(drive: &str) -> bool {
    let b = drive.as_bytes();
    b.len() == 2 && b.first().is_some_and(u8::is_ascii_alphabetic) && b.get(1) == Some(&b':')
}

/// The machine's own place for a workspace on `system`.
pub(crate) fn machine_place(system: System, drive: Option<&str>) -> PathBuf {
    match system {
        System::Linux | System::MacOs | System::OtherUnix => PathBuf::from("/opt/openduct/workspace"),
        System::Windows => {
            let drive = drive.map(str::trim).filter(|d| drive_ok(d)).unwrap_or("C:");
            PathBuf::from(format!("{}\\OpenDuct\\workspace", drive.to_ascii_uppercase()))
        }
    }
}

/// A person's own place for a workspace, in their home folder.
pub(crate) fn person_place(system: System, home: &Path) -> PathBuf {
    match system {
        // Written with Windows' own separator, whichever system works it out.
        System::Windows => PathBuf::from(format!(
            "{}\\OpenDuct\\workspace",
            home.to_string_lossy().trim_end_matches(['\\', '/'])
        )),
        _ => home.join("OpenDuct").join("workspace"),
    }
}

fn home_of(m: &Machine<'_>) -> Option<PathBuf> {
    m.home
        .as_ref()
        .filter(|h| !h.as_os_str().is_empty() && (h.is_absolute() || m.system == System::Windows))
        .map(|h| person_place(m.system, h))
}

/// Where a workspace goes that OpenDuct is about to use (`start`, `serve`, `restore`): the machine's place when it is
/// there and this account may write in it, or when this account may make it; else the account's own.
pub(crate) fn to_use(m: &Machine<'_>) -> Result<(PathBuf, Chosen), String> {
    let machine = machine_place(m.system, m.drive.as_deref());
    let usable = if (m.exists)(&machine) {
        (m.writable)(&machine)
    } else {
        (m.make)(&machine)
    };
    if usable {
        return Ok((machine, Chosen::Machine(m.system)));
    }
    home_of(m)
        .map(|p| (p, Chosen::Person(m.system)))
        .ok_or_else(|| {
            format!(
                "{} cannot be used by this account and it has no home folder: give the workspace with --workspace \
                 (or OPENDUCT_WORKSPACE)",
                machine.display()
            )
        })
}

/// The workspace already on this machine, for a command that looks at one (`status`, `backup`): the machine's place
/// when it is there, else the account's own when that is.
pub(crate) fn in_use(m: &Machine<'_>) -> Option<(PathBuf, Chosen)> {
    let machine = machine_place(m.system, m.drive.as_deref());
    if (m.exists)(&machine) {
        return Some((machine, Chosen::Machine(m.system)));
    }
    home_of(m)
        .filter(|p| (m.exists)(p))
        .map(|p| (p, Chosen::Person(m.system)))
}

/// The places looked in, in order: what a command says when it finds none.
pub(crate) fn looked_in(m: &Machine<'_>) -> Vec<PathBuf> {
    let mut out = vec![machine_place(m.system, m.drive.as_deref())];
    out.extend(home_of(m));
    out
}

/// A workspace may not be in a folder of the system's own software: `/usr` is read-only by convention (only
/// `/usr/local`, the machine's own additions, is the administrator's).
pub(crate) fn refused(path: &Path) -> Option<String> {
    let under = |top: &str| path == Path::new(top) || path.starts_with(top);
    (under("/usr") && !under("/usr/local")).then(|| {
        format!(
            "{}: a workspace is never under /usr, the system's own software (read-only by convention): use \
             /opt/openduct/workspace, or a folder of your own",
            path.display()
        )
    })
}
