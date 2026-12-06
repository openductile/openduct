// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What a step's interpreter may read on Linux: the system's programs and libraries, the few files of `/etc` that
//! name servers, certificates, time zones and the system itself, the interpreter's own folder - and never a path
//! OpenDuct keeps its data or secrets in. A folder that holds one of those is opened up only around it, entry by
//! entry.

use std::path::{Path, PathBuf};

/// The system's programs and libraries.
const SYSTEM: &[&str] = &["/usr", "/lib", "/lib32", "/lib64", "/libx32", "/bin", "/sbin"];
/// Of `/etc`, only what reaching a server, checking its certificate, a time zone, loading libraries and naming the
/// system read.
const ETC: &[&str] = &[
    "/etc/ssl",
    "/etc/ca-certificates",
    "/etc/ca-certificates.conf",
    "/etc/pki",
    "/etc/crypto-policies",
    "/etc/resolv.conf",
    "/etc/hosts",
    "/etc/nsswitch.conf",
    "/etc/gai.conf",
    "/etc/host.conf",
    "/etc/services",
    "/etc/protocols",
    "/etc/localtime",
    "/etc/timezone",
    "/etc/passwd",
    "/etc/group",
    "/etc/mime.types",
    "/etc/ld.so.cache",
    "/etc/ld.so.conf",
    "/etc/ld.so.conf.d",
    "/etc/alternatives",
    // What names the system and its version: os-release, and the older files packaging tools still read. pip reads
    // debian_version, and fails on one it cannot read - every Python environment on Debian and Ubuntu with it.
    "/etc/os-release",
    "/etc/debian_version",
    "/etc/lsb-release",
    "/etc/redhat-release",
    "/etc/system-release",
];
/// What the kernel says of the process itself and the machine's size: not another process's.
const KERNEL: &[&str] = &[
    "/proc/self",
    "/proc/meminfo",
    "/proc/cpuinfo",
    "/proc/stat",
    "/proc/loadavg",
    "/proc/uptime",
    "/proc/version",
    "/proc/sys/kernel/osrelease",
    "/proc/sys/vm/overcommit_memory",
    "/sys/fs/cgroup",
    "/sys/devices/system/cpu",
];
/// Devices read and written.
pub(crate) const DEVICES: &[&str] = &[
    "/dev/null",
    "/dev/zero",
    "/dev/full",
    "/dev/random",
    "/dev/urandom",
];

fn real(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// `dir` as read, or - when it holds a private path - each of its entries that holds none, deeper as needed.
fn around(dir: &Path, private: &[PathBuf], out: &mut Vec<PathBuf>, depth: usize) {
    let dir = real(dir);
    if private.iter().any(|p| dir.starts_with(p)) {
        return;
    }
    if !private.iter().any(|p| p.starts_with(&dir)) {
        out.push(dir);
        return;
    }
    // Too deep to open up around: left out whole.
    if depth > 6 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    for entry in entries.flatten() {
        around(&entry.path(), private, out, depth + 1);
    }
}

/// Where an interpreter's own files are: the folder above its `bin`, unless that is the whole disk or holds a private
/// path whole (it is then opened around it).
pub(crate) fn prefix(program: &Path) -> Option<PathBuf> {
    let program = real(program);
    let bin = program.parent()?;
    let top = if bin.file_name().is_some_and(|n| n == "bin") {
        bin.parent()?
    } else {
        bin
    };
    (top.parent().is_some()).then(|| top.to_path_buf())
}

/// What an interpreter may read besides its step's own folders: the system's, and `own` (the interpreters' folders),
/// none of it inside or holding a `private` path but around it.
pub(crate) fn reads(own: &[PathBuf], private: &[PathBuf]) -> Vec<PathBuf> {
    let private: Vec<PathBuf> = private.iter().map(|p| real(p)).collect();
    let mut out = Vec::new();
    for path in SYSTEM
        .iter()
        .chain(ETC)
        .map(PathBuf::from)
        .chain(own.iter().cloned())
    {
        if path.exists() {
            around(&path, &private, &mut out, 0);
        }
    }
    // /proc/self is the process that reads it: the launcher, then the interpreter it becomes.
    out.extend(KERNEL.iter().map(PathBuf::from).filter(|p| p.exists()));
    out.sort();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_folder_holding_a_private_path_is_opened_only_around_it() {
        let top = std::env::temp_dir().join(format!("openduct-confine-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        for d in ["a/data/studio", "a/other", "b"] {
            std::fs::create_dir_all(top.join(d)).unwrap();
        }
        std::fs::write(top.join("a/key.pem"), "k").unwrap();
        let top = real(&top);
        let private = vec![top.join("a/data"), top.join("a/key.pem")];
        let mut out = Vec::new();
        around(&top, &private, &mut out, 0);
        out.sort();
        assert_eq!(out, vec![top.join("a/other"), top.join("b")]);
        let mut whole = Vec::new();
        around(&top.join("b"), &private, &mut whole, 0);
        assert_eq!(whole, vec![top.join("b")]);
        let mut none = Vec::new();
        around(&top.join("a/data/studio"), &private, &mut none, 0);
        assert!(none.is_empty());
        let _ = std::fs::remove_dir_all(&top);
    }

    #[test]
    fn an_interpreters_folder_is_the_one_above_its_bin() {
        assert_eq!(
            prefix(Path::new("/nowhere/x/bin/python3")),
            Some(PathBuf::from("/nowhere/x"))
        );
        assert_eq!(prefix(Path::new("/bin-less")), None);
    }
}
