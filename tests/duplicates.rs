// Copyright (C) 2026 Shawn Johnson
// SPDX-License-Identifier: GPL-3.0-only

//! Finding, archiving and deleting duplicate libraries on a scratch folder. Windows only, because
//! the checks depend on how Windows treats open files, junctions and drive letters.
#![cfg(windows)]

use keeper::{
    duplicates::{Action, Match, ORIGINS, Report, Set, apply, find},
    model::{RegKey, RegRoot, RegValue},
    registry, scan,
    system::System,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};
use winreg::{RegKey as Key, enums::HKEY_CURRENT_USER};

struct Scratch {
    dir: PathBuf,
    key: String,
    sys: System,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let id = format!("keeper-dup-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(&id);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let key = format!("Software\\{id}");
        Self {
            sys: System::sandbox(&dir.join("pc"), &key),
            dir,
            key,
        }
    }

    fn at(&self, rel: &str) -> PathBuf {
        rel.split('/')
            .fold(self.dir.clone(), |p, part| p.join(part))
    }

    fn put(&self, rel: &str, data: &str) {
        let p = self.at(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, data).unwrap();
    }

    fn library(&self, rel: &str) {
        let name = rel.rsplit('/').next().unwrap();
        self.put(&format!("{rel}/{name}.nicnt"), "marker");
        self.put(&format!("{rel}/Instruments/Main.nki"), "instrument");
        self.put(&format!("{rel}/Samples/a.ncw"), "sample a");
    }

    fn register(&self, name: &str, rel: &str) {
        let values = vec![RegValue::string(
            "ContentDir",
            &format!("{}\\", self.at(rel).display()),
        )];
        registry::write_key(
            &self.sys,
            &RegKey {
                root: RegRoot::MachineNi,
                path: name.into(),
                values,
            },
        )
        .unwrap();
    }

    fn find(&self) -> Vec<Set> {
        find(
            &self.sys,
            &[self.at("K"), self.at("D")],
            &|_| {},
            &AtomicBool::new(false),
        )
        .unwrap()
    }

    fn apply(&self, sets: &[Set]) -> Report {
        apply(
            &self.sys,
            sets,
            &self.at("D"),
            &|_| {},
            &AtomicBool::new(false),
        )
        .unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
        let _ = Key::predef(HKEY_CURRENT_USER).delete_subkey_all(&self.key);
    }
}

fn tree(p: &Path) -> Vec<PathBuf> {
    let mut v: Vec<_> = walkdir::WalkDir::new(p)
        .into_iter()
        .flatten()
        .map(|e| e.into_path())
        .collect();
    v.sort();
    v
}

fn choose(set: &mut Set, path: &Path, action: Action) {
    let i = set.copies.iter().position(|c| c.path == path).unwrap();
    set.actions[i] = action;
}

#[test]
fn deletes_a_true_copy_and_keeps_the_registered_one() {
    let t = Scratch::new("delete");
    for l in [
        "K/NI/Noire",
        "K/NI/Una Corda",
        "D/Old/Noire",
        "D/Renamed Noire",
    ] {
        t.library(l);
    }
    fs::remove_file(t.at("D/Renamed Noire/Renamed Noire.nicnt")).unwrap();
    t.put("D/Renamed Noire/Noire.nicnt", "marker");
    t.put("D/Old/Noire/desktop.ini", "windows");
    // The registered copy is on D here, so location order alone would pick the wrong one.
    t.register("Noire", "D/Old/Noire");
    let mut sets = t.find();
    assert_eq!(sets.len(), 1, "{sets:?}");
    let set = &mut sets[0];
    assert_eq!(set.copies.len(), 3);
    assert_eq!(set.copies[set.keep].path, t.at("D/Old/Noire"));
    assert!(set.actions.iter().all(|a| *a == Action::Leave));
    choose(set, &t.at("K/NI/Noire"), Action::Delete);
    choose(set, &t.at("D/Renamed Noire"), Action::Delete);
    let (kept, other) = (tree(&t.at("D/Old/Noire")), tree(&t.at("K/NI/Una Corda")));
    let r = t.apply(&sets);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(r.deleted.len(), 2);
    assert!(!t.at("K/NI/Noire").exists() && !t.at("K/NI/Noire.removing").exists());
    assert_eq!(
        (tree(&t.at("D/Old/Noire")), tree(&t.at("K/NI/Una Corda"))),
        (kept, other)
    );
    assert!(t.find().is_empty());
}

#[test]
fn same_size_but_other_contents_is_never_deleted() {
    let t = Scratch::new("bytes");
    t.library("K/Noire");
    t.library("D/Noire");
    t.put("D/Noire/Samples/a.ncw", "sample b");
    let mut sets = t.find();
    assert_eq!(sets[0].compare(1 - sets[0].keep), Match::Same);
    choose(&mut sets[0], &t.at("D/Noire"), Action::Delete);
    let before = tree(&t.dir);
    let r = t.apply(&sets);
    assert!(
        r.deleted.is_empty() && r.errors[0].contains("contents of"),
        "{:?}",
        r.errors
    );
    assert_eq!(tree(&t.dir), before);
}

#[test]
fn a_different_version_can_be_archived_but_not_deleted() {
    let t = Scratch::new("version");
    t.library("K/Noire");
    t.library("D/Noire");
    t.put("D/Noire/Instruments/Mine.nki", "my own");
    let mut sets = t.find();
    let k = sets[0]
        .copies
        .iter()
        .position(|c| c.path == t.at("K/Noire"))
        .unwrap();
    sets[0].set_keep(k);
    let i = 1 - sets[0].keep;
    assert_eq!(
        sets[0].compare(i),
        Match::Different {
            only_here: 1,
            other_size: 0
        }
    );
    assert!(sets[0].delete_block(i).is_some() && sets[0].archive_block(i).is_none());
    // Even if the window let it through.
    sets[0].actions[i] = Action::Delete;
    assert_eq!(t.apply(&sets).deleted.len(), 0);
    assert!(t.at("D/Noire/Instruments/Mine.nki").is_file());

    sets[0].actions[i] = Action::Archive;
    let r = t.apply(&sets);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let to = &r.archived[0].1;
    // Dated folder, with a text file that says where each file was.
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let origins = t.at("D").join(scan::ARCHIVE).join(&today).join(ORIGINS);
    let origins = fs::read_to_string(origins).unwrap();
    for old in ["D/Noire", "D/Noire/Instruments/Mine.nki"] {
        let line = t.at(old).display().to_string().replace('/', "\\");
        assert!(
            origins
                .lines()
                .any(|l| l.replace('/', "\\").ends_with(&line)),
            "{line} in {origins}"
        );
    }
    assert!(
        to.starts_with(t.at("D").join(scan::ARCHIVE).join(&today))
            && to.join("Instruments").join("Mine.nki").is_file()
    );
    assert!(!t.at("D/Noire").exists());
    assert!(
        t.find().is_empty(),
        "archived copies must not come up again"
    );
}

#[test]
fn refuses_when_the_disk_or_registry_changed_since_the_search() {
    let t = Scratch::new("changed");
    t.library("K/Noire");
    t.library("D/Noire");
    let mut sets = t.find();
    let keep = sets[0].copies[sets[0].keep].path.clone();
    let other = sets[0].copies[1 - sets[0].keep].path.clone();
    choose(&mut sets[0], &other, Action::Delete);

    fs::write(other.join("new.nki"), "added later").unwrap();
    assert!(t.apply(&sets).errors[0].contains("changed"));
    fs::remove_file(other.join("new.nki")).unwrap();

    let away = t.at("elsewhere");
    fs::rename(&keep, &away).unwrap();
    assert!(t.apply(&sets).errors[0].contains("no longer there"));
    fs::rename(&away, &keep).unwrap();

    let rel = if other.starts_with(t.at("K")) {
        "K/Noire"
    } else {
        "D/Noire"
    };
    t.register("Noire", rel);
    assert!(t.apply(&sets).errors[0].contains("now uses this copy"));
    assert!(other.join("Samples").join("a.ncw").is_file());
}

#[test]
fn stop_leaves_everything_and_read_only_files_can_be_deleted() {
    let t = Scratch::new("stop");
    t.library("K/Noire");
    t.library("D/Noire");
    let mut sets = t.find();
    let other = sets[0].copies[1 - sets[0].keep].path.clone();
    choose(&mut sets[0], &other, Action::Delete);
    let stop = AtomicBool::new(true);
    let r = apply(&t.sys, &sets, &t.dir, &|_| {}, &stop).unwrap();
    assert!(r.deleted.is_empty() && other.is_dir());
    let mut ro = fs::metadata(other.join("Samples").join("a.ncw"))
        .unwrap()
        .permissions();
    ro.set_readonly(true);
    fs::set_permissions(other.join("Samples").join("a.ncw"), ro).unwrap();
    let r = t.apply(&sets);
    assert!(
        r.errors.is_empty() && !other.exists(),
        "read-only files must not block: {:?}",
        r.errors
    );
}

#[test]
fn an_open_file_stops_a_delete_before_it_starts() {
    let t = Scratch::new("open");
    t.library("K/Noire");
    t.library("D/Noire");
    let mut sets = t.find();
    let other = sets[0].copies[1 - sets[0].keep].path.clone();
    choose(&mut sets[0], &other, Action::Delete);
    let before = tree(&other);
    let held = fs::File::open(other.join("Samples").join("a.ncw")).unwrap();
    let r = t.apply(&sets);
    drop(held);
    assert!(
        r.deleted.is_empty() && r.errors[0].contains("in use"),
        "{:?}",
        r.errors
    );
    assert_eq!(tree(&other), before);
}

#[test]
fn the_kept_copy_comes_first_then_the_newest() {
    let t = Scratch::new("order");
    let now = std::time::SystemTime::now();
    // (library, age in days)
    for (rel, days) in [
        ("K/Alpha", 30),
        ("D/Alpha", 20),
        ("K/Beta", 9),
        ("D/Beta", 3),
        ("K/Gamma", 25),
        ("D/Gamma", 40),
        ("D/More/Gamma", 35),
    ] {
        t.library(rel);
        for file in tree(&t.at(rel)).into_iter().filter(|p| p.is_file()) {
            let f = fs::OpenOptions::new().write(true).open(file).unwrap();
            f.set_modified(now - std::time::Duration::from_secs(days * 86400))
                .unwrap();
        }
    }
    let sets = t.find();
    assert_eq!(
        sets.iter().map(|s| &s.name[..]).collect::<Vec<_>>(),
        ["Beta", "Alpha", "Gamma"]
    );
    // K is the first location, so its copy is still the one suggested to keep.
    for s in &sets {
        assert!(s.copies[s.keep].path.starts_with(t.at("K")), "{s:?}");
    }
    let shown = |s: &Set| {
        s.order()
            .iter()
            .map(|&i| s.copies[i].path.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(&sets[0]), [t.at("K/Beta"), t.at("D/Beta")]);
    assert_eq!(
        shown(&sets[2]),
        [t.at("K/Gamma"), t.at("D/More/Gamma"), t.at("D/Gamma")]
    );
    // Another choice moves to the top.
    let mut gamma = sets[2].clone();
    let i = gamma
        .copies
        .iter()
        .position(|c| c.path == t.at("D/Gamma"))
        .unwrap();
    gamma.set_keep(i);
    assert_eq!(
        shown(&gamma),
        [t.at("D/Gamma"), t.at("K/Gamma"), t.at("D/More/Gamma")]
    );
}

#[test]
fn unrelated_folders_with_one_name_are_not_duplicates() {
    let t = Scratch::new("names");
    t.put("K/Strings/Patches/a.nki", "1");
    t.put("K/Strings/Patches/a.ncw", "1");
    t.put("D/Brass/Patches/b.nki", "2");
    t.put("D/Brass/Patches/b.ncw", "2");
    // Many libraries below a folder called Instruments are not one library.
    t.put("K/Instruments/One/x.nki", "1");
    t.put("K/Instruments/Two/y.nki", "2");
    assert!(t.find().is_empty());
}

#[test]
fn a_library_without_a_marker_is_handled_whole() {
    let t = Scratch::new("whole");
    for base in ["K/Libs/Old Piano", "D/Stuff/Old Piano"] {
        t.put(&format!("{base}/Patches/Soft/a.nki"), "soft");
        t.put(&format!("{base}/Patches/Loud/b.nki"), "loud");
        t.put(&format!("{base}/Samples/c.wav"), "sample");
    }
    let sets = t.find();
    assert_eq!(sets.len(), 1, "{sets:?}");
    let mut paths: Vec<_> = sets[0].copies.iter().map(|c| c.path.clone()).collect();
    paths.sort();
    assert_eq!(paths, [t.at("D/Stuff/Old Piano"), t.at("K/Libs/Old Piano")]);

    // Patches whose samples were left behind elsewhere can be archived only.
    fs::remove_dir_all(t.at("D/Stuff/Old Piano/Samples")).unwrap();
    for set in t.find() {
        for i in 0..set.copies.len() {
            assert!(set.delete_block(i).is_some(), "{set:?}");
        }
    }
}

#[test]
fn archive_all_leaves_the_kept_copy_and_the_ones_ni_uses() {
    let t = Scratch::new("all");
    for rel in ["K/Noire", "D/Noire", "D/Old/Noire", "K/Beta", "D/Beta"] {
        t.library(rel);
    }
    t.register("Noire", "K/Noire");
    let mut sets = t.find();
    // The user keeps a copy NI doesn't use, so NI's own copy has to be left alone.
    let noire = sets.iter_mut().find(|s| s.name == "Noire").unwrap();
    let mine = noire
        .copies
        .iter()
        .position(|c| c.path == t.at("D/Noire"))
        .unwrap();
    noire.set_keep(mine);
    let skipped: usize = sets.iter_mut().map(|s| s.archive_all()).sum();
    assert_eq!(skipped, 1);
    let r = t.apply(&sets);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!((r.archived.len(), r.deleted.len()), (2, 0));
    for (rel, there) in [
        ("K/Noire", true),
        ("D/Noire", true),
        ("D/Old/Noire", false),
        ("K/Beta", true),
        ("D/Beta", false),
    ] {
        assert_eq!(t.at(rel).exists(), there, "{rel}");
    }
}
