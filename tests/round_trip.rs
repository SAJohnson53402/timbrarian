// Copyright (C) 2026 Shawn Johnson
// SPDX-License-Identifier: GPL-3.0-only

//! Runs a whole backup and restore against real registry calls, inside a scratch registry key and a
//! scratch folder. Windows only.
#![cfg(windows)]

use keeper::{
    backup,
    model::{FileRoot, Item, ItemKind, RegKey, RegRoot, RegValue},
    registry,
    restore::{self, Status},
    system::System,
    vendor::{self, Edits, Source},
};
use std::{
    fs,
    path::{Path, PathBuf},
};
use winreg::{RegKey as Key, enums::HKEY_CURRENT_USER};

/// A default name that no other backup in the same test has.
fn name() -> String {
    static LAST: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
    let next = LAST.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    backup::default_name(chrono::Local::now() + chrono::Duration::seconds(next))
}

struct Scratch {
    dir: PathBuf,
    key: String,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let id = format!("keeper-test-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(&id);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self {
            dir,
            key: format!("Software\\{id}"),
        }
    }

    /// A PC of its own: separate folders and registry.
    fn pc(&self, name: &str) -> System {
        System::sandbox(&self.dir.join(name), &format!("{}\\{name}", self.key))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
        let _ = Key::predef(HKEY_CURRENT_USER).delete_subkey_all(&self.key);
    }
}

fn put(path: PathBuf, data: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
}

fn key(sys: &System, root: RegRoot, path: &str, values: Vec<RegValue>) {
    registry::write_key(
        sys,
        &RegKey {
            root,
            path: path.into(),
            values,
        },
    )
    .unwrap();
}

fn read(sys: &System, root: RegRoot, path: &str) -> Option<Vec<RegValue>> {
    registry::read_tree(sys, root, &mut Vec::new())
        .into_iter()
        .find(|k| k.path == path)
        .map(|k| k.values)
}

fn text(values: &[RegValue], name: &str) -> String {
    values
        .iter()
        .find(|v| v.name == name)
        .unwrap()
        .as_text()
        .unwrap()
}

fn s(p: &Path) -> String {
    p.display().to_string()
}

/// Registers `name` the way Native Access does: registry key, product JSON and Service Center XML.
fn install(sys: &System, name: &str, dir: &Path) {
    put(dir.join("Instruments").join("Main.nki"), "sample");
    put(dir.join(format!("{name}.nicnt")), "marker");
    key(
        sys,
        RegRoot::MachineNi,
        name,
        vec![
            RegValue::string("ContentDir", &format!("{}\\", s(dir))),
            RegValue::string("ContentVersion", "1.0.0"),
            RegValue::from_bytes("Visibility", 4, &3u32.to_le_bytes()),
            RegValue::from_bytes("Blob", 3, &[0, 255, 7]),
        ],
    );
    let json = serde_json::json!({"name": name, "path": s(dir)}).to_string();
    put(
        sys.folder(FileRoot::InstalledProducts)
            .join(format!("{name}.json")),
        json,
    );
    let xml = format!("<Product><RegKey>{name}</RegKey></Product>");
    put(
        sys.folder(FileRoot::ServiceCenter)
            .join(format!("{}.xml", name.replace(' ', "_"))),
        xml,
    );
}

#[test]
fn restores_after_a_reset_when_the_folder_moved() {
    let t = Scratch::new("moved");
    let old_pc = t.pc("old");
    let old_drive = t.dir.join("K");
    install(
        &old_pc,
        "Una Corda",
        &old_drive.join("NI").join("Una Corda"),
    );
    install(
        &old_pc,
        "Gone Library",
        &old_drive.join("NI").join("Gone Library"),
    );
    key(
        &old_pc,
        RegRoot::MachineNi,
        "Kontakt 8",
        vec![
            RegValue::string(
                "InstallDir",
                r"C:\Program Files\Native Instruments\Kontakt 8",
            ),
            RegValue::string("ContentDir", r"C:\Content"),
        ],
    );
    put(
        old_pc
            .folder(FileRoot::InstalledProducts)
            .join("Kontakt 8.json"),
        "{}",
    );
    put(
        old_pc
            .folder(FileRoot::InstalledProducts)
            .join("Mystery.json"),
        "{}",
    );
    key(
        &old_pc,
        RegRoot::UserNi,
        "Kontakt Application",
        vec![RegValue::string("Theme", "dark")],
    );
    key(
        &old_pc,
        RegRoot::UserNi,
        "Native Access",
        vec![RegValue::string("Session", "secret")],
    );
    let local = old_pc.folder(FileRoot::LocalSettings);
    put(
        local.join("Kontakt 8").join("user_config.db3"),
        "user paths",
    );
    put(local.join("Kontakt 8").join("komplete.db3"), "old paths");
    put(
        old_pc
            .folder(FileRoot::RoamingSettings)
            .join("Native Access")
            .join("Cookies"),
        "secret",
    );
    put(
        old_drive.join("NI").join("Unlisted").join("Unlisted.nicnt"),
        "x",
    );
    put(
        old_drive.join("Loose").join("Instruments").join("Pad.nki"),
        "x",
    );
    put(
        old_drive
            .join("Synth.vst3")
            .join("Contents")
            .join("Synth.vst3"),
        "x",
    );
    put(old_drive.join("NotAPlugin.dll"), "x");

    let (zip, b) = backup::create(
        &old_pc,
        std::slice::from_ref(&old_drive),
        &old_drive.join(backup::FOLDER),
        &name(),
        false,
        &Default::default(),
        &|_| {},
    )
    .unwrap();
    assert_eq!(
        b.libraries.iter().map(|l| &l.name[..]).collect::<Vec<_>>(),
        ["Gone Library", "Una Corda"]
    );
    assert_eq!(b.programs, ["Kontakt 8"]);
    assert_eq!(b.unregistered, [old_drive.join("NI").join("Unlisted")]);
    let of = |k| {
        b.items
            .iter()
            .filter(|i| i.kind == k)
            .map(|i| &i.name[..])
            .collect::<Vec<_>>()
    };
    assert_eq!(of(ItemKind::Vst3), ["Synth"]);
    assert_eq!(
        of(ItemKind::Kontakt),
        ["Gone Library", "Loose", "Una Corda"]
    );
    assert!(of(ItemKind::Vst2).is_empty());
    assert!(
        !serde_json::to_string(&b).unwrap().contains("ession"),
        "sign-in data must stay out"
    );
    assert!(b.files.iter().all(|f| !f.rel.contains("Cookies")));

    // The reset PC sees the same disk under another path, without one of the libraries.
    let new_drive = t.dir.join("E");
    fs::rename(&old_drive, &new_drive).unwrap();
    fs::remove_dir_all(new_drive.join("NI").join("Gone Library")).unwrap();
    let new_pc = t.pc("new");
    let found = backup::find_backups(std::slice::from_ref(&new_drive));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].file_name(), zip.file_name());
    let b = backup::load(&found[0]).unwrap();
    let plan = restore::plan(&new_pc, &b, std::slice::from_ref(&new_drive), &|_| {});
    assert_eq!(plan.libraries[0].status, Status::Missing);
    assert_eq!(plan.libraries[1].status, Status::Moved);
    assert_eq!(plan.programs, ["Kontakt 8"]);

    let report = restore::apply(
        &new_pc,
        &found[0],
        &plan,
        true,
        false,
        &new_drive.join(backup::FOLDER),
        &|_| {},
    )
    .unwrap();
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(report.restored, ["Una Corda"]);
    assert!(report.safety_copy.is_file());
    assert!(
        report.notes.iter().any(|n| n.contains("Mystery.json")),
        "{:?}",
        report.notes
    );

    let lib = new_drive.join("NI").join("Una Corda");
    let v = read(&new_pc, RegRoot::MachineNi, "Una Corda").unwrap();
    assert_eq!(text(&v, "ContentDir"), format!("{}\\", s(&lib)));
    let old = read(&old_pc, RegRoot::MachineNi, "Una Corda").unwrap();
    for name in ["ContentVersion", "Visibility", "Blob"] {
        let get = |vs: &[RegValue]| vs.iter().find(|x| x.name == name).cloned();
        assert_eq!(get(&v), get(&old), "{name}");
    }
    let json = fs::read(
        new_pc
            .folder(FileRoot::InstalledProducts)
            .join("Una Corda.json"),
    )
    .unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&json).unwrap()["path"],
        s(&lib)
    );
    assert!(
        new_pc
            .folder(FileRoot::ServiceCenter)
            .join("Una_Corda.xml")
            .is_file()
    );

    // Nothing may claim that a program or an absent library is installed.
    assert!(read(&new_pc, RegRoot::MachineNi, "Kontakt 8").is_none());
    assert!(read(&new_pc, RegRoot::MachineNi, "Gone Library").is_none());
    for f in ["Kontakt 8.json", "Gone Library.json"] {
        assert!(
            !new_pc.folder(FileRoot::InstalledProducts).join(f).exists(),
            "{f}"
        );
    }
    let settings = new_pc.folder(FileRoot::LocalSettings).join("Kontakt 8");
    assert_eq!(
        fs::read(settings.join("user_config.db3")).unwrap(),
        b"user paths"
    );
    assert!(!settings.join("komplete.db3").exists());
    assert_eq!(
        text(
            &read(&new_pc, RegRoot::UserNi, "Kontakt Application").unwrap(),
            "Theme"
        ),
        "dark"
    );

    let again = restore::plan(&new_pc, &b, &[new_drive], &|_| {});
    assert_eq!(again.libraries[1].status, Status::Registered);
    assert!(!again.libraries[1].selected);
}

#[test]
fn same_path_restores_everything_unchanged() {
    let t = Scratch::new("same");
    let (old_pc, new_pc) = (t.pc("old"), t.pc("new"));
    // Two chosen locations, as when libraries are spread over drives.
    let (k, d) = (t.dir.join("K"), t.dir.join("D"));
    install(&old_pc, "Una Corda", &k.join("Una Corda"));
    install(&old_pc, "Noire", &d.join("Noire"));
    put(
        old_pc
            .folder(FileRoot::LocalSettings)
            .join("Kontakt 8")
            .join("komplete.db3"),
        "db",
    );
    let (zip, _) = backup::create(
        &old_pc,
        &[k.clone(), d.clone()],
        &k,
        &name(),
        true,
        &Default::default(),
        &|_| {},
    )
    .unwrap();
    let b = backup::load(&zip).unwrap();
    let plan = restore::plan(&new_pc, &b, &[k.clone(), d], &|_| {});
    assert!(plan.libraries.iter().all(|l| l.status == Status::Ready));
    let report = restore::apply(&new_pc, &zip, &plan, true, false, &k, &|_| {}).unwrap();
    assert_eq!(report.restored.len(), 2);
    for name in ["Una Corda", "Noire"] {
        assert_eq!(
            read(&new_pc, RegRoot::MachineNi, name),
            read(&old_pc, RegRoot::MachineNi, name)
        );
    }
    assert!(
        new_pc
            .folder(FileRoot::LocalSettings)
            .join("Kontakt 8")
            .join("komplete.db3")
            .is_file()
    );
}

#[test]
fn two_folders_with_one_name_are_left_to_the_user() {
    let t = Scratch::new("twice");
    let pc = t.pc("old");
    let k = t.dir.join("K");
    install(&pc, "Noire", &k.join("Noire"));
    let (zip, _) = backup::create(
        &pc,
        std::slice::from_ref(&k),
        &t.dir,
        &name(),
        true,
        &Default::default(),
        &|_| {},
    )
    .unwrap();
    fs::remove_dir_all(&k).unwrap();
    for p in ["a", "b"] {
        fs::create_dir_all(t.dir.join("E").join(p).join("Noire")).unwrap();
    }
    let plan = restore::plan(
        &t.pc("new"),
        &backup::load(&zip).unwrap(),
        &[t.dir.join("E")],
        &|_| {},
    );
    assert_eq!(plan.libraries[0].status, Status::Ambiguous);
    assert!(!plan.libraries[0].selected);
}

#[test]
fn recognizes_vst2_by_its_entry_point() {
    let t = Scratch::new("vst2");
    let fixture = |name: &str| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join(name)
    };
    fs::copy(fixture("vst2.dll"), t.dir.join("My Synth.dll")).unwrap();
    fs::copy(fixture("other.dll"), t.dir.join("helper.dll")).unwrap();
    let found = keeper::scan::scan(&[t.dir.clone(), t.dir.clone()], &|_| {});
    assert_eq!(found.items.len(), 1);
    assert_eq!(
        (found.items[0].kind, &found.items[0].name[..]),
        (ItemKind::Vst2, "My Synth")
    );
}

#[test]
fn activation_files_come_back_only_when_asked() {
    let t = Scratch::new("activation");
    let old_pc = t.pc("old");
    let k = t.dir.join("K");
    install(&old_pc, "Noire", &k.join("Noire"));
    let public = old_pc.folder(FileRoot::PublicDocuments);
    // A library kept inside the shared folder, as on a default installation.
    install(&old_pc, "Inside", &public.join("Inside"));
    put(public.join("Inside").join("license.txt"), "library file");
    let token = Path::new("Native Access").join("ras3").join("token.jwt");
    put(public.join(&token), "token");
    put(public.join("big.ncw"), "sample");
    put(
        old_pc
            .folder(FileRoot::ServiceCenter)
            .join("NativeAccess.xml"),
        "na",
    );
    put(old_pc.folder(FileRoot::Ntk).join("NTKDaemon.exe"), "MZ");
    put(old_pc.folder(FileRoot::Ntk).join("daemon.conf"), "conf");
    let docs = old_pc.folder(FileRoot::UserDocuments);
    put(docs.join("Kontakt").join("a.nksn"), "old snapshot");
    put(docs.join("Kontakt").join("b.nksn"), "snapshot");
    put(docs.join("Kontakt").join("mine.nki"), "instrument");
    put(
        old_pc
            .folder(FileRoot::RoamingSettings)
            .join("Native Access")
            .join("session.json"),
        "signed in",
    );
    put(
        old_pc
            .folder(FileRoot::RoamingSettings)
            .join("Native Access")
            .join("Cache")
            .join("x"),
        "junk",
    );

    let (zip, b) = backup::create(
        &old_pc,
        std::slice::from_ref(&k),
        &t.dir.join("without"),
        &name(),
        false,
        &Default::default(),
        &|_| {},
    )
    .unwrap();
    assert!(zip.is_file() && b.files.iter().all(|f| !f.activation));

    let (zip, b) = backup::create(
        &old_pc,
        std::slice::from_ref(&k),
        &k,
        &name(),
        true,
        &Default::default(),
        &|_| {},
    )
    .unwrap();
    let mut kept: Vec<_> = b
        .files
        .iter()
        .filter(|f| f.activation)
        .map(|f| &f.rel[..])
        .collect();
    kept.sort();
    assert_eq!(
        kept,
        [
            "Kontakt/a.nksn",
            "Kontakt/b.nksn",
            "NTKDaemon.exe",
            "Native Access/ras3/token.jwt",
            "Native Access/session.json",
            "NativeAccess.xml",
            "daemon.conf",
        ]
    );

    let new_pc = t.pc("new");
    let new_docs = new_pc.folder(FileRoot::UserDocuments).join("Kontakt");
    put(new_docs.join("a.nksn"), "newer snapshot");
    let plan = restore::plan(&new_pc, &b, std::slice::from_ref(&k), &|_| {});
    let token = new_pc.folder(FileRoot::PublicDocuments).join(token);
    let r = restore::apply(&new_pc, &zip, &plan, true, false, &k, &|_| {}).unwrap();
    assert_eq!((r.activation_files, r.restored.len()), (0, 2));
    assert!(!token.exists());

    let r = restore::apply(&new_pc, &zip, &plan, false, true, &k, &|_| {}).unwrap();
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!((r.activation_files, r.programs_left_out), (5, 1));
    assert_eq!(fs::read(&token).unwrap(), b"token");
    assert!(!new_pc.folder(FileRoot::Ntk).join("NTKDaemon.exe").exists());
    assert_eq!(
        fs::read(new_docs.join("a.nksn")).unwrap(),
        b"newer snapshot"
    );
    assert_eq!(fs::read(new_docs.join("b.nksn")).unwrap(), b"snapshot");
}

/// The first bytes of a current Native Instruments file.
const NI_FILE: &[u8] = b"\x20\0\0\0\0\0\0\0\x01\0\0\0hsin\x01\0\0\0";

#[test]
fn finds_other_ni_content_by_signature() {
    let t = Scratch::new("signature");
    let k = t.dir.join("K");
    let expansion = k.join("Expansions").join("Neon Drive");
    put(
        expansion.join("Sounds").join("Bass").join("a.nksf"),
        b"RIFF\x10\0\0\0NIKS",
    );
    put(expansion.join("Groups").join("b.mxgrp"), NI_FILE);
    // Another program's file with the same extension.
    put(k.join("Science").join("model.ens"), b"NetCDF ensemble data");
    put(k.join("Loose").join("real.nki"), NI_FILE);
    put(k.join("Loose").join("damaged.nki"), "");
    // A Kontakt library's own snapshots belong to the library.
    put(k.join("Noire").join("Noire.nicnt"), "marker");
    put(k.join("Noire").join("Snapshots").join("c.nksn"), NI_FILE);

    let found = keeper::scan::scan(std::slice::from_ref(&k), &|_| {});
    let ni: Vec<_> = found
        .items
        .iter()
        .filter(|i| i.kind == ItemKind::NiContent)
        .collect();
    assert_eq!(ni.len(), 1, "{ni:?}");
    assert_eq!((&ni[0].path, ni[0].count), (&expansion, 2));
    assert_eq!(found.unrecognized, [k.join("Loose").join("damaged.nki")]);

    let empty = t.dir.join("Empty");
    fs::create_dir_all(&empty).unwrap();
    let pc = t.pc("pc");
    install(&pc, "Una Corda", &k.join("Una Corda"));
    let stop = std::sync::atomic::AtomicBool::new(false);
    let drives = keeper::scan::find_drives(&pc, &[k.clone(), empty], &|_| {}, &stop).unwrap();
    assert_eq!(drives.len(), 1);
    assert_eq!(
        (drives[0].registered, drives[0].kontakt, drives[0].other),
        (1, 2, 1)
    );
}

#[test]
fn a_backup_changes_nothing_and_comes_with_a_report() {
    let t = Scratch::new("report");
    let (pc, k) = (t.pc("pc"), t.dir.join("K"));
    install(
        &pc,
        "Una <Corda> & Co".replace(['<', '>'], "").as_str(),
        &k.join("Una"),
    );
    put(
        pc.folder(FileRoot::PublicDocuments)
            .join("Native Access")
            .join("ras3")
            .join("t.jwt"),
        "secret token",
    );
    let state = || {
        let mut v: Vec<_> = walkdir::WalkDir::new(&t.dir)
            .into_iter()
            .flatten()
            .filter(|e| e.file_type().is_file() && !e.path().starts_with(t.dir.join("out")))
            .map(|e| {
                (
                    e.path().to_path_buf(),
                    fs::read(e.path()).unwrap(),
                    e.metadata().unwrap().modified().unwrap(),
                )
            })
            .collect();
        v.sort();
        v
    };
    let (before, keys) = (
        state(),
        registry::read_tree(&pc, RegRoot::MachineNi, &mut Vec::new()),
    );
    let out = t.dir.join("out");
    let (zip, _) = backup::create(
        &pc,
        std::slice::from_ref(&k),
        &out,
        &name(),
        true,
        &Default::default(),
        &|_| {},
    )
    .unwrap();
    assert!(
        before == state(),
        "a backup must not change any original file"
    );
    assert_eq!(
        keys,
        registry::read_tree(&pc, RegRoot::MachineNi, &mut Vec::new())
    );

    let folder = zip.parent().unwrap();
    assert_eq!(folder.file_name(), zip.file_stem());
    assert_eq!(backup::home(&zip), Some(out.clone()));
    let report = fs::read_to_string(folder.join(backup::REPORT)).unwrap();
    assert!(report.contains("Una Corda &amp; Co") && report.contains("t.jwt"));
    assert!(!report.contains("secret token"));

    // A backup from an earlier version, directly in the folder.
    let old = out.join("backup-2026-01-01-000000.zip");
    fs::copy(&zip, &old).unwrap();
    assert_eq!(
        backup::find_backups(std::slice::from_ref(&out)),
        [zip.clone(), old.clone()]
    );
    assert_eq!(backup::home(&old), Some(out));

    // Backups from before the app was renamed are found, and new ones go under the new name.
    for name in backup::OLD_FOLDERS {
        let drive = t.dir.join("Renamed from").join(name);
        let old = drive.join(name).join("backup-2026-01-01-000000");
        let old_zip = old.join("backup-2026-01-01-000000.zip");
        fs::create_dir_all(&old).unwrap();
        fs::copy(folder.join(zip.file_name().unwrap()), &old_zip).unwrap();
        assert_eq!(
            backup::find_backups(std::slice::from_ref(&drive)),
            std::slice::from_ref(&old_zip)
        );
        assert_eq!(
            backup::next_home(&old_zip),
            Some(drive.join(backup::FOLDER))
        );
    }
}

#[test]
fn a_backup_says_who_made_what() {
    let t = Scratch::new("vendors");
    let pc = t.pc("pc");
    let k = t.dir.join("K");
    // Named in its own file.
    install(&pc, "Noire", &k.join("Noire"));
    let marker = "<ProductHints><Product><Company>Acme Tones Ltd.</Company></Product>";
    put(k.join("Noire").join("Noire.nicnt"), marker);
    // Named in NI's description only.
    install(&pc, "Una", &k.join("Una"));
    put(pc.folder(FileRoot::ServiceCenter).join("Una.xml"), marker);
    // Named by its folder.
    put(k.join("Heavyocity").join("Hits").join("a.nki"), "sample");
    // Not named at all.
    put(k.join("Bells").join("a.nki"), "sample");
    // Named by the plug-in's description, and by nothing else.
    let bundle = k.join("Echo.vst3").join("Contents");
    let info = r#"{"Factory Info": {"Vendor": "Tiny Bells", "URL": ""}}"#;
    put(bundle.join("Resources").join("moduleinfo.json"), info);

    let mut edits = Edits::default();
    edits.set(&vendor::folder_key(&k.join("Bells")), Some("My Friend"));
    let (zip, _) = backup::create(
        &pc,
        std::slice::from_ref(&k),
        &k,
        &name(),
        true,
        &edits,
        &|_| {},
    )
    .unwrap();
    let b = backup::load(&zip).unwrap();
    let library = |name: &str| {
        let l = b.libraries.iter().find(|l| l.name == name).unwrap();
        b.library_vendor(l).unwrap()
    };
    assert_eq!(library("Noire"), ("Acme Tones", Source::File));
    assert_eq!(library("Una"), ("Acme Tones", Source::File));
    let item = |name: &str| {
        let i = b.items.iter().find(|i| i.name == name).unwrap();
        b.item_vendor(i)
    };
    assert_eq!(item("Hits"), Some(("Heavyocity", Source::Guess)));
    assert_eq!(item("Bells"), Some(("My Friend", Source::Edited)));
    assert_eq!(item("Echo"), Some(("Tiny Bells", Source::File)));
    let csv = backup::csv(&b);
    assert!(csv.contains("\"Hits\",\"Heavyocity\",Guess,"), "{csv}");

    // The names the user entered are kept, and a damaged file is not taken for an empty list.
    let file = t.dir.join("app").join(vendor::FILE);
    edits.save(&file).unwrap();
    assert_eq!(Edits::load(&file), Some(edits));
    put(file.clone(), "{");
    assert_eq!(Edits::load(&file), None);
}

/// The app itself is a program file with version details, like most plug-ins.
#[test]
#[cfg(windows)]
fn reads_the_company_of_a_program_file() {
    let item = Item {
        kind: ItemKind::Vst3,
        name: "Echo".into(),
        path: env!("CARGO_BIN_EXE_timbrarian").into(),
        count: 1,
        vendor: None,
    };
    let found = vendor::of_item(&item).unwrap();
    assert_eq!((&found.name[..], found.guess), ("Shawn Johnson", false));
}

#[test]
fn a_backup_with_its_own_name_is_found() {
    let t = Scratch::new("named");
    let pc = t.pc("pc");
    let k = t.dir.join("K");
    install(&pc, "Noire", &k.join("Noire"));
    let home = k.join(backup::FOLDER);
    let make = |name: &str| {
        let edits = Edits::default();
        backup::create(
            &pc,
            std::slice::from_ref(&k),
            &home,
            name,
            false,
            &edits,
            &|_| {},
        )
        .map(|made| made.0)
    };
    let first = make("backup-2026-01-02-030405").unwrap();
    let named = make(" Before v1.5 update.zip ").unwrap();
    assert_eq!(
        named,
        home.join("Before v1.5 update")
            .join("Before v1.5 update.zip")
    );
    // An existing backup is never replaced.
    let before = fs::read(&named).unwrap();
    assert!(make("before V1.5 update").is_err());
    assert_eq!(fs::read(&named).unwrap(), before);

    backup::create_safety_copy(&pc, &home, &|_| {}).unwrap();
    put(home.join("notes.zip"), "no backup");
    let found = |place: &Path| backup::find_backups(&[place.to_path_buf()]);
    assert_eq!(found(&k), [named.clone(), first.clone()]);
    assert_eq!(found(&home), [named.clone(), first.clone()]);

    // Renamed in File Explorer: only the folder.
    let moved = home.join("Old PC");
    fs::rename(named.parent().unwrap(), &moved).unwrap();
    let named = moved.join("Before v1.5 update.zip");
    assert_eq!(found(&k), [named.clone(), first]);
    assert_eq!(backup::home(&named), Some(home));

    for bad in [
        "",
        " . ",
        "a/b",
        r"..\a",
        "a:b",
        "what?",
        "CON",
        "nul.txt",
        "com1",
        "Before-Restore x",
    ] {
        assert!(backup::check_name(bad).is_err(), "{bad}");
    }
    assert!(backup::check_name(&"é".repeat(81)).is_err());
    assert_eq!(
        backup::check_name("Conference Müller.").unwrap(),
        "Conference Müller"
    );
}
