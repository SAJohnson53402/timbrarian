// Copyright (C) 2026 Shawn Johnson
// SPDX-License-Identifier: GPL-3.0-only

//! Moving, archiving and restoring libraries that NI software uses, with real registry calls in a
//! scratch key. Windows only. Set KEEPER_SECOND_DRIVE to a folder on another drive to test copies
//! between drives too.
#![cfg(windows)]

use keeper::{
    libraries::{Archived, Installed, archive, find_archived, list, move_to, restore},
    model::{FileRoot, RegKey, RegRoot, RegValue},
    registry, scan,
    system::System,
};
use std::{
    fs,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};
use winreg::{RegKey as Key, enums::HKEY_CURRENT_USER};

static GO: AtomicBool = AtomicBool::new(false);

struct Scratch {
    dir: PathBuf,
    /// The place to move to. On another drive when there is one.
    second: PathBuf,
    key: String,
    sys: System,
}

type Snapshot = (Vec<RegKey>, Vec<(PathBuf, Vec<u8>)>);

impl Scratch {
    /// Two registered libraries, a registered program, and their product files.
    fn new(name: &str) -> Self {
        let id = format!("keeper-lib-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(&id);
        let second = std::env::var_os("KEEPER_SECOND_DRIVE")
            .map_or_else(|| dir.join("E"), |d| PathBuf::from(d).join(&id));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir_all(&second).unwrap();
        let key = format!("Software\\{id}");
        let sys = System::sandbox(&dir.join("pc"), &key);
        let t = Self {
            dir,
            second,
            key,
            sys,
        };
        for lib in ["Amber Piano", "Noire"] {
            let folder = t.lib(lib);
            t.put(&folder.join(format!("{lib}.nicnt")), "marker");
            t.put(&folder.join("Instruments").join("Main.nki"), "instrument");
            t.put(&folder.join("Samples").join("a.ncw"), lib);
            let content = format!("{}\\", folder.display());
            t.key(
                RegRoot::MachineNi,
                lib,
                vec![
                    RegValue::string("ContentDir", &content),
                    RegValue::string("ContentVersion", "1.0.0"),
                ],
            );
            t.key(
                RegRoot::UserNi,
                &format!("{lib}\\View"),
                vec![RegValue::string("Order", "3")],
            );
            let json = serde_json::json!({"Name": lib, "ContentDir": content});
            t.put(&t.product(&format!("{lib}.json")), &json.to_string());
        }
        t.key(
            RegRoot::MachineNi,
            "Kontakt 8",
            vec![RegValue::string("InstallDir", "C:\\K8")],
        );
        t.put(&t.product("Kontakt 8.json"), "{}");
        t
    }

    fn lib(&self, name: &str) -> PathBuf {
        self.dir
            .join("K")
            .join(format!("Retro - {name} [Native Instruments]"))
    }

    fn product(&self, file: &str) -> PathBuf {
        self.sys.folder(FileRoot::InstalledProducts).join(file)
    }

    fn put(&self, file: &Path, data: &str) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, data).unwrap();
    }

    fn key(&self, root: RegRoot, path: &str, values: Vec<RegValue>) {
        let path = path.into();
        registry::write_key(&self.sys, &RegKey { root, path, values }).unwrap();
    }

    fn list(&self) -> Vec<Installed> {
        list(&self.sys, &|_| {}, &GO).unwrap()
    }

    fn installed(&self, name: &str) -> Installed {
        self.list().into_iter().find(|l| l.names == [name]).unwrap()
    }

    fn archived(&self) -> Vec<Archived> {
        find_archived(std::slice::from_ref(&self.second))
    }

    /// All NI records, and every file outside the second place.
    fn state(&self) -> Snapshot {
        let mut keys: Vec<RegKey> = RegRoot::ALL
            .into_iter()
            .flat_map(|r| registry::read_tree(&self.sys, r, &mut Vec::new()))
            .filter(|k| !k.path.is_empty())
            .collect();
        keys.sort_by_key(|k| (format!("{:?}", k.root), k.path.clone()));
        let files = walkdir::WalkDir::new(&self.dir)
            .sort_by_file_name()
            .into_iter()
            .flatten()
            .filter(|e| e.file_type().is_file() && !e.path().starts_with(&self.second))
            .map(|e| (e.path().to_path_buf(), fs::read(e.path()).unwrap()))
            .collect();
        (keys, files)
    }

    fn files_in_second(&self) -> usize {
        let walk = walkdir::WalkDir::new(&self.second).into_iter().flatten();
        walk.filter(|e| e.file_type().is_file()).count()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
        let _ = fs::remove_dir_all(&self.second);
        let _ = Key::predef(HKEY_CURRENT_USER).delete_subkey_all(&self.key);
    }
}

#[test]
fn archive_then_restore_brings_everything_back_unchanged() {
    let t = Scratch::new("round");
    let before = t.state();
    let lib = t.installed("Amber Piano");
    assert_eq!((lib.files, &lib.problem), (3, &None));

    let done = archive(&t.sys, &lib, &t.second, &|_| {}, &GO).unwrap();
    assert!(done.notes.is_empty(), "{:?}", done.notes);
    assert!(!lib.dir.exists() && !t.product("Amber Piano.json").exists());
    assert!(done.to.join("Samples").join("a.ncw").is_file());
    // Off NI's list, while the other library and the program are still on it.
    let (keys, _) = t.state();
    assert!(!keys.iter().any(|k| k.path.contains("Amber")));
    assert!(keys.iter().any(|k| k.path == "Kontakt 8"));
    assert_eq!(t.list().len(), 1);

    let found = t.archived();
    assert_eq!(found.len(), 1);
    assert_eq!(
        (&found[0].names[0][..], &found[0].original),
        ("Amber Piano", &lib.dir)
    );
    let done = restore(&t.sys, &found[0], &lib.dir, &|_| {}, &GO).unwrap();
    assert!(done.notes.is_empty(), "{:?}", done.notes);
    assert_eq!(t.state(), before);
    assert!(t.archived().is_empty());
}

#[test]
fn archives_from_before_the_rename_still_restore() {
    let t = Scratch::new("renamed");
    let before = t.state();
    for name in scan::OLD_ARCHIVES {
        let lib = t.installed("Noire");
        archive(&t.sys, &lib, &t.second, &|_| {}, &GO).unwrap();
        let old = t.second.join(name);
        fs::rename(t.second.join(scan::ARCHIVE), &old).unwrap();
        let stop = AtomicBool::new(false);
        let places = std::slice::from_ref(&t.second);
        assert!(
            scan::scan_libraries(places, &|_| {}, &stop)
                .library_folders
                .is_empty()
        );
        let found = t.archived();
        assert!(found[0].folder.starts_with(&old));
        restore(&t.sys, &found[0], &lib.dir, &|_| {}, &GO).unwrap();
        assert_eq!(t.state(), before);
    }
}

#[test]
fn restore_to_another_folder_points_ni_there() {
    let t = Scratch::new("elsewhere");
    let lib = t.installed("Noire");
    archive(&t.sys, &lib, &t.second, &|_| {}, &GO).unwrap();
    let target = t.dir.join("New").join("Noire");
    restore(&t.sys, &t.archived()[0], &target, &|_| {}, &GO).unwrap();
    assert_eq!(t.installed("Noire").dir, target);
    let json: serde_json::Value =
        serde_json::from_slice(&fs::read(t.product("Noire.json")).unwrap()).unwrap();
    assert_eq!(json["ContentDir"], format!("{}\\", target.display()));
}

#[test]
fn move_points_ni_to_the_new_folder() {
    let t = Scratch::new("move");
    let lib = t.installed("Noire");
    let other = t.lib("Amber Piano");
    let done = move_to(&t.sys, &lib, &t.second, &|_| {}, &GO).unwrap();
    assert!(done.notes.is_empty(), "{:?}", done.notes);
    assert!(!lib.dir.exists() && done.to.join("Noire.nicnt").is_file());
    let now = t.installed("Noire");
    assert_eq!((&now.dir, &now.problem), (&done.to, &None));
    assert_eq!(t.installed("Amber Piano").dir, other);
    let json = fs::read_to_string(t.product("Noire.json")).unwrap();
    assert!(
        json.contains(&done.to.display().to_string().replace('\\', "\\\\")),
        "{json}"
    );
}

#[test]
fn a_failure_leaves_everything_as_it_was() {
    let t = Scratch::new("fail");
    let before = t.state();
    let lib = t.installed("Noire");
    {
        // Another program holds the product file, so NI's records can't be changed.
        let _held = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(t.product("Noire.json"))
            .unwrap();
        assert!(archive(&t.sys, &lib, &t.second, &|_| {}, &GO).is_err());
        assert!(move_to(&t.sys, &lib, &t.second, &|_| {}, &GO).is_err());
    }
    {
        // A sample is in use.
        let _held = fs::File::open(lib.dir.join("Samples").join("a.ncw")).unwrap();
        assert!(archive(&t.sys, &lib, &t.second, &|_| {}, &GO).is_err());
    }
    assert_eq!(t.state(), before);
    assert_eq!(t.files_in_second(), 0);
}

#[test]
fn refuses_shared_folders_and_damaged_archives() {
    let t = Scratch::new("refuse");
    let lib = t.installed("Noire");
    // Two names for one folder are handled together.
    let content = lib.dir.display().to_string();
    t.key(
        RegRoot::MachineNi,
        "Noire 2",
        vec![RegValue::string("ContentDir", &content)],
    );
    let both = t.list().into_iter().find(|l| l.dir == lib.dir).unwrap();
    assert_eq!((both.names.len(), &both.problem), (2, &None));
    // The old list knows only one of them.
    assert!(archive(&t.sys, &lib, &t.second, &|_| {}, &GO).is_err());
    // A library inside another one.
    let inner = lib.dir.join("Samples").display().to_string();
    t.key(
        RegRoot::MachineNi,
        "Inner",
        vec![RegValue::string("ContentDir", &inner)],
    );
    assert!(
        t.list()
            .iter()
            .filter(|l| l.dir != t.lib("Amber Piano"))
            .all(|l| l.problem.is_some())
    );

    let trap = t.installed("Amber Piano");
    let done = archive(&t.sys, &trap, &t.second, &|_| {}, &GO).unwrap();
    let before = t.state();
    fs::write(done.to.join("Samples").join("a.ncw"), "short").unwrap();
    let found = t.archived();
    let e = restore(&t.sys, &found[0], &trap.dir, &|_| {}, &GO).unwrap_err();
    assert!(format!("{e:#}").contains("another size"), "{e:#}");
    assert_eq!(t.state(), before);

    // A record that names another product's key is not used.
    let day = t.second.join(scan::ARCHIVE);
    let record = walkdir::WalkDir::new(day)
        .into_iter()
        .flatten()
        .find(|e| e.path().to_string_lossy().ends_with(".nilibrary.json"))
        .unwrap()
        .into_path();
    let text = fs::read_to_string(&record).unwrap();
    fs::write(
        &record,
        text.replacen("\"path\": \"Amber Piano\"", "\"path\": \"Kontakt 8\"", 1),
    )
    .unwrap();
    assert!(t.archived().is_empty());
}
