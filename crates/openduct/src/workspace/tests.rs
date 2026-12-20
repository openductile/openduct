// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

#![allow(clippy::unwrap_used)]

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::place::{self, Chosen, Machine, System};
use super::{How, Layout, Purpose, Where, resolve_on};

/// A machine described: the folders there, those this account may write in, and those it may make.
struct World {
    there: RefCell<BTreeSet<PathBuf>>,
    writable: BTreeSet<PathBuf>,
    /// Folders under which this account may make new ones.
    may_make_under: Vec<PathBuf>,
    logs: BTreeSet<PathBuf>,
}

impl World {
    fn new() -> Self {
        Self {
            there: RefCell::new(BTreeSet::new()),
            writable: BTreeSet::new(),
            may_make_under: Vec::new(),
            logs: BTreeSet::new(),
        }
    }

    fn resolve(
        &self,
        system: System,
        home: Option<&str>,
        given: &Where,
        purpose: Purpose,
    ) -> Result<Layout, String> {
        let exists = |p: &Path| self.there.borrow().contains(p);
        let writable = |p: &Path| self.writable.contains(p);
        let make = |p: &Path| {
            let ok = self
                .may_make_under
                .iter()
                .any(|top| p.to_string_lossy().starts_with(top.to_string_lossy().as_ref()));
            if ok {
                self.there.borrow_mut().insert(p.to_path_buf());
            }
            ok
        };
        let machine = Machine {
            system,
            home: home.map(PathBuf::from),
            drive: (system == System::Windows).then(|| "D:".to_owned()),
            exists: &exists,
            writable: &writable,
            make: &make,
        };
        let holds = |p: &Path| self.logs.contains(p);
        resolve_on(given, purpose, &machine, Path::new("/srv/here"), &holds)
    }
}

fn nothing() -> Where {
    Where::default()
}

fn top(layout: &Layout) -> String {
    layout.top().to_string_lossy().into_owned()
}

#[test]
fn a_service_on_linux_works_in_opt_and_a_person_in_their_home() {
    // root, or a service whose folder was made for it: /opt/openduct/workspace.
    let mut service = World::new();
    service.may_make_under.push(PathBuf::from("/opt"));
    let layout = service
        .resolve(System::Linux, Some("/root"), &nothing(), Purpose::Use)
        .unwrap();
    assert_eq!(top(&layout), "/opt/openduct/workspace");
    assert_eq!(layout.data, PathBuf::from("/opt/openduct/workspace/data"));
    assert_eq!(layout.keys, PathBuf::from("/opt/openduct/workspace/keys"));
    assert_eq!(layout.how, How::Default(Chosen::Machine(System::Linux)));
    assert!(
        layout.said().contains("the default for a service on Linux"),
        "{}",
        layout.said()
    );

    // A container: the image made the folder, writable by its user.
    let mut image = World::new();
    image
        .there
        .borrow_mut()
        .insert(PathBuf::from("/opt/openduct/workspace"));
    image.writable.insert(PathBuf::from("/opt/openduct/workspace"));
    let layout = image
        .resolve(System::Linux, None, &nothing(), Purpose::Use)
        .unwrap();
    assert_eq!(top(&layout), "/opt/openduct/workspace");

    // A person without rights to /opt.
    let person = World::new();
    let layout = person
        .resolve(System::Linux, Some("/home/ada"), &nothing(), Purpose::Use)
        .unwrap();
    assert_eq!(top(&layout), "/home/ada/OpenDuct/workspace");
    assert_eq!(layout.how, How::Default(Chosen::Person(System::Linux)));

    // A service's folder there, but not this account's to write: the person's own, not the service's.
    let theirs = World::new();
    theirs
        .there
        .borrow_mut()
        .insert(PathBuf::from("/opt/openduct/workspace"));
    let layout = theirs
        .resolve(System::Linux, Some("/home/ada"), &nothing(), Purpose::Use)
        .unwrap();
    assert_eq!(top(&layout), "/home/ada/OpenDuct/workspace");
    // ... though looking (status, backup) finds the service's.
    let layout = theirs
        .resolve(System::Linux, Some("/home/ada"), &nothing(), Purpose::Look)
        .unwrap();
    assert_eq!(top(&layout), "/opt/openduct/workspace");

    // No rights, and no home: said, with what to do.
    let e = person
        .resolve(System::Linux, None, &nothing(), Purpose::Use)
        .unwrap_err();
    assert!(e.contains("--workspace"), "{e}");
}

#[test]
fn macos_shares_the_unix_place_and_windows_has_its_own() {
    // macOS: /opt/openduct/workspace, as on Linux, once an administrator has made /opt.
    let mut admin = World::new();
    admin.may_make_under.push(PathBuf::from("/opt"));
    let layout = admin
        .resolve(System::MacOs, Some("/var/root"), &nothing(), Purpose::Use)
        .unwrap();
    assert_eq!(top(&layout), "/opt/openduct/workspace");
    let person = World::new();
    let layout = person
        .resolve(System::MacOs, Some("/home/ada"), &nothing(), Purpose::Use)
        .unwrap();
    assert_eq!(top(&layout), "/home/ada/OpenDuct/workspace");

    // Windows: the system's drive (here D:), or the person's profile; written with Windows' separator.
    let mut windows = World::new();
    windows.may_make_under.push(PathBuf::from("D:\\"));
    let layout = windows
        .resolve(System::Windows, Some("D:\\Users\\ada"), &nothing(), Purpose::Use)
        .unwrap();
    assert_eq!(top(&layout), "D:\\OpenDuct\\workspace");
    let locked = World::new();
    let layout = locked
        .resolve(
            System::Windows,
            Some("C:\\Users\\ada\\"),
            &nothing(),
            Purpose::Use,
        )
        .unwrap();
    assert_eq!(top(&layout), "C:\\Users\\ada\\OpenDuct\\workspace");
    assert_eq!(
        place::machine_place(System::Windows, None),
        PathBuf::from("C:\\OpenDuct\\workspace")
    );
    assert_eq!(
        place::machine_place(System::Windows, Some("not a drive")),
        PathBuf::from("C:\\OpenDuct\\workspace")
    );
    assert_eq!(
        place::machine_place(System::OtherUnix, None),
        PathBuf::from("/opt/openduct/workspace")
    );
}

#[test]
fn no_default_is_under_usr_and_a_workspace_given_there_is_refused() {
    for system in [System::Linux, System::MacOs, System::OtherUnix] {
        let p = place::machine_place(system, None);
        assert!(!p.starts_with("/usr"), "{}", p.display());
    }
    let world = World::new();
    for bad in ["/usr", "/usr/share/openduct", "/usr/lib/openduct/workspace"] {
        let given = Where {
            workspace: Some(PathBuf::from(bad)),
            data_dir: None,
        };
        let e = world
            .resolve(System::Linux, None, &given, Purpose::Use)
            .unwrap_err();
        assert!(e.contains("never under /usr"), "{bad}: {e}");
    }
    let local = Where {
        workspace: Some(PathBuf::from("/usr/local/var/openduct")),
        data_dir: None,
    };
    assert!(world.resolve(System::Linux, None, &local, Purpose::Use).is_ok());
}

#[test]
fn a_data_directory_alone_is_kept_exactly_as_it_was() {
    let world = World::new();
    let given = Where {
        workspace: None,
        data_dir: Some(PathBuf::from("/var/lib/openduct")),
    };
    let layout = world.resolve(System::Linux, None, &given, Purpose::Use).unwrap();
    assert_eq!(layout.workspace, None, "no workspace folder is made");
    assert_eq!(layout.data, PathBuf::from("/var/lib/openduct"));
    assert_eq!(layout.keys, PathBuf::from("/var/lib/openduct/studio"));
    assert_eq!(layout.logs, PathBuf::from("/var/lib/openduct/logs"));
    assert_eq!(layout.packages(), PathBuf::from("/var/lib/openduct/packages"));
    assert_eq!(layout.workflows(), None);
    assert_eq!(layout.backups(), None);
    // A relative one is where it always was: in the folder OpenDuct started in.
    let relative = Where {
        workspace: None,
        data_dir: Some(PathBuf::from("mine")),
    };
    let layout = world
        .resolve(System::Linux, None, &relative, Purpose::Use)
        .unwrap();
    assert_eq!(layout.data, PathBuf::from("/srv/here/mine"));
}

#[test]
fn a_data_directory_with_a_workspace_keeps_its_log_keys_and_log_files() {
    let mut world = World::new();
    world.logs.insert(PathBuf::from("/var/lib/openduct"));
    let given = Where {
        workspace: Some(PathBuf::from("/opt/openduct/workspace")),
        data_dir: Some(PathBuf::from("/var/lib/openduct")),
    };
    let layout = world.resolve(System::Linux, None, &given, Purpose::Use).unwrap();
    assert_eq!(layout.how, How::Both);
    assert_eq!(layout.data, PathBuf::from("/var/lib/openduct"));
    assert_eq!(layout.keys, PathBuf::from("/var/lib/openduct/studio"));
    assert_eq!(layout.logs, PathBuf::from("/var/lib/openduct/logs"));
    assert_eq!(
        layout.workflows(),
        Some(PathBuf::from("/opt/openduct/workspace/workflows"))
    );
    // A new data directory: the keys and log files in the workspace.
    let fresh = World::new();
    let layout = fresh.resolve(System::Linux, None, &given, Purpose::Use).unwrap();
    assert_eq!(layout.keys, PathBuf::from("/opt/openduct/workspace/keys"));
    assert_eq!(layout.data, PathBuf::from("/var/lib/openduct"));
}

#[test]
fn an_earlier_installation_is_used_where_it_is() {
    // The command line's old default, in the folder OpenDuct starts in.
    let mut cli = World::new();
    cli.logs.insert(PathBuf::from("/srv/here/openduct-data"));
    cli.may_make_under.push(PathBuf::from("/opt"));
    let layout = cli
        .resolve(System::Linux, None, &nothing(), Purpose::Use)
        .unwrap();
    assert_eq!(layout.how, How::Earlier);
    assert_eq!(layout.data, PathBuf::from("/srv/here/openduct-data"));
    assert!(layout.said().contains("earlier release"), "{}", layout.said());
    // The container image's, on Linux only.
    let mut image = World::new();
    image.logs.insert(PathBuf::from("/data"));
    let layout = image
        .resolve(System::Linux, None, &nothing(), Purpose::Use)
        .unwrap();
    assert_eq!(layout.data, PathBuf::from("/data"));
    let layout = image
        .resolve(System::MacOs, Some("/home/ada"), &nothing(), Purpose::Use)
        .unwrap();
    assert_eq!(top(&layout), "/home/ada/OpenDuct/workspace");
    // Given anything, the earlier one is not looked for.
    let given = Where {
        workspace: Some(PathBuf::from("/srv/ws")),
        data_dir: None,
    };
    assert_eq!(
        top(&cli.resolve(System::Linux, None, &given, Purpose::Use).unwrap()),
        "/srv/ws"
    );
}

#[test]
fn a_data_directory_given_as_a_workspace_is_refused_not_started_empty() {
    let mut world = World::new();
    world.logs.insert(PathBuf::from("/var/lib/openduct"));
    let given = Where {
        workspace: Some(PathBuf::from("/var/lib/openduct")),
        data_dir: None,
    };
    let e = world
        .resolve(System::Linux, None, &given, Purpose::Use)
        .unwrap_err();
    assert!(e.contains("--data-dir /var/lib/openduct"), "{e}");
}

#[test]
fn looking_finds_none_and_says_where_it_looked() {
    let world = World::new();
    let e = world
        .resolve(System::Linux, Some("/home/ada"), &nothing(), Purpose::Look)
        .unwrap_err();
    assert!(
        e.contains("/opt/openduct/workspace") && e.contains("/home/ada/OpenDuct/workspace"),
        "{e}"
    );
    // Looking never makes a folder.
    assert!(world.there.borrow().is_empty());
}

#[test]
fn a_workspace_is_made_with_its_folders_and_readme_and_a_data_directory_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let layout = Layout::of_workspace(&dir.path().join("ws"), How::Given);
    layout.prepare().unwrap();
    for part in [
        "workflows",
        "pipelines",
        "files",
        "backups",
        "keys",
        "logs",
        ".openduct",
    ] {
        assert!(dir.path().join("ws").join(part).is_dir(), "{part}");
    }
    let readme = std::fs::read_to_string(dir.path().join("ws/README.txt")).unwrap();
    assert!(readme.contains("credentials.key") && readme.contains("openduct status"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.path().join("ws/keys"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0, "the keys are this account's alone");
    }
    // A README of the person's own is never written over.
    std::fs::write(dir.path().join("ws/README.txt"), "mine").unwrap();
    layout.prepare().unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.path().join("ws/README.txt")).unwrap(),
        "mine"
    );

    let data = dir.path().join("data");
    std::fs::create_dir(&data).unwrap();
    Layout::of_data_dir(&data, How::DataDir).prepare().unwrap();
    assert_eq!(
        std::fs::read_dir(&data).unwrap().count(),
        0,
        "nothing new in a data directory"
    );
}

#[test]
fn sizes_are_counted_and_said() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("a/b")).unwrap();
    std::fs::write(dir.path().join("a/one"), [0u8; 10]).unwrap();
    std::fs::write(dir.path().join("a/b/two"), [0u8; 20]).unwrap();
    assert_eq!(super::size_of(dir.path()), (2, 30));
    assert_eq!(super::bytes_said(512), "512 B");
    assert_eq!(super::bytes_said(49_152), "48.0 KiB");
    assert_eq!(super::bytes_said(3 * 1024 * 1024 * 1024 / 2), "1.5 GiB");
}
