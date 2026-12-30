// Copyright (C) 2026 Shawn Johnson
// SPDX-License-Identifier: GPL-3.0-only

//! Reads made-up NI records laid out as on a Mac, in a scratch folder.
#![cfg(not(windows))]

use keeper::{
    backup, checkup,
    model::{FileRoot, ItemKind, Platform},
    scan,
    system::System,
    vendor::Edits,
};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("keeper-mac-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        // The temporary folder is behind a link on a Mac.
        Self(dir.canonicalize().unwrap())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn put(path: PathBuf, data: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
}

fn plist(path: PathBuf, values: &[(&str, &str)], binary: bool) {
    let mut d = plist::Dictionary::new();
    for (k, v) in values {
        d.insert(k.to_string(), plist::Value::String(v.to_string()));
    }
    d.insert("Visibility".into(), plist::Value::Integer(3.into()));
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    if binary {
        plist::to_file_binary(path, &d).unwrap();
    } else {
        plist::to_file_xml(path, &d).unwrap();
    }
}

/// Every file below a folder, with its contents and date.
fn state(dir: &Path) -> BTreeMap<PathBuf, (Vec<u8>, SystemTime)> {
    walkdir::WalkDir::new(dir)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .map(|e| {
            let date = e.metadata().unwrap().modified().unwrap();
            (e.path().into(), (fs::read(e.path()).unwrap(), date))
        })
        .collect()
}

/// A Mac with two libraries, Kontakt, and plug-ins.
fn mac(s: &Scratch) -> System {
    let sys = System::sandbox(&s.0.join("mac"), "");
    let ssd = s.0.join("ssd");
    let prefs = sys.folder(FileRoot::MacPreferences);
    for lib in ["Noire", "Una Corda"] {
        put(ssd.join(lib).join("Instruments/Main.nki"), "sample");
        put(
            ssd.join(lib).join(format!("{lib}.nicnt")),
            "<Company>Galaxy Instruments</Company>",
        );
    }
    let file = |n: &str| prefs.join(format!("com.native-instruments.{n}.plist"));
    let dir = |n: &str| ssd.join(n).display().to_string();
    plist(
        file("Noire"),
        &[
            ("ContentDir", &format!("{}/", dir("Noire"))),
            ("SN", "SECRET-SERIAL"),
        ],
        true,
    );
    // The way older NI installers write folders. The start drive has no name in this test.
    let old = format!("Macintosh HD{}:", dir("Una Corda").replace('/', ":"));
    plist(
        file("Una Corda"),
        &[("ContentDir", &old), ("InstallDir", "")],
        false,
    );
    plist(
        file("Kontakt 8"),
        &[("InstallDir", "/Applications/NI/Kontakt 8")],
        true,
    );
    plist(file("Native Access"), &[("token", "SECRET-TOKEN")], true);
    plist(
        prefs.join("com.apple.finder.plist"),
        &[("x", "OTHER-PROGRAM")],
        true,
    );
    put(file("Broken"), "no plist");
    put(
        sys.folder(FileRoot::ServiceCenter).join("Noire.xml"),
        "<Product><RegKey>Noire</RegKey><JDX>SECRET-JDX</JDX></Product>",
    );
    put(
        sys.folder(FileRoot::InstalledProducts).join("Noire.json"),
        r#"{"name":"Noire","serial":"SECRET-JSON"}"#,
    );
    let plugins = &sys.standard_plugin_folders();
    let bundle = |folder: &Path, name: &str, values: &[(&str, &str)]| {
        plist(folder.join(name).join("Contents/Info.plist"), values, true);
        put(folder.join(name).join("Contents/MacOS/x"), "code");
    };
    bundle(
        &plugins[0],
        "Echo.vst",
        &[("CFBundleIdentifier", "com.fabfilter.Echo.Vst")],
    );
    bundle(
        &plugins[1],
        "Echo.vst3",
        &[("CFBundleIdentifier", "com.nobodyknown.Echo")],
    );
    bundle(
        &plugins[2],
        "Echo.component",
        &[("NSHumanReadableCopyright", "Copyright 2026 Soundtoys Inc.")],
    );
    sys
}

#[test]
fn backs_up_without_changing_anything() {
    let s = Scratch::new("backup");
    let sys = mac(&s);
    let before = state(&s.0);
    let out = s.0.join("out");
    let (zip, b) = backup::create(
        &sys,
        &[s.0.join("ssd")],
        &out,
        "test",
        true,
        &Edits::default(),
        &|_| {},
    )
    .unwrap();

    let libraries: Vec<_> = b
        .libraries
        .iter()
        .map(|l| (l.name.as_str(), Path::new(&l.content_dir).is_dir()))
        .collect();
    assert_eq!(libraries, [("Noire", true), ("Una Corda", true)]);
    assert_eq!(
        b.libraries[0].vendor.as_ref().unwrap().name,
        "Galaxy Instruments"
    );
    assert_eq!(b.programs, ["Kontakt 8"]);
    assert_eq!(b.unregistered, [] as [PathBuf; 0]);
    let plugins: Vec<_> = b
        .items
        .iter()
        .filter(|i| !i.kind.is_folder())
        .map(|i| (i.kind, i.vendor.as_ref().map(|v| v.name.as_str())))
        .collect();
    assert_eq!(
        plugins,
        [
            (ItemKind::Vst2, Some("FabFilter")),
            (ItemKind::Vst3, None),
            (ItemKind::AudioUnit, Some("Soundtoys")),
        ]
    );
    // The preference files are saved as they are, for a later restore.
    let saved: Vec<_> = b
        .files
        .iter()
        .filter(|f| f.root == FileRoot::MacPreferences)
        .map(|f| f.rel.trim_start_matches("com.native-instruments."))
        .collect();
    assert_eq!(saved.len(), 4, "{saved:?}");
    assert!(
        !saved
            .iter()
            .any(|n| n.contains("Native Access") || n.contains("apple"))
    );
    assert_eq!(b.warnings.len(), 1, "{:?}", b.warnings);
    assert!(b.warnings[0].contains("Broken"));
    assert_eq!(b.platform, Platform::Mac);
    assert_eq!(backup::load(&zip).unwrap().libraries, b.libraries);

    let mut after = state(&s.0);
    after.retain(|p, _| !p.starts_with(&out));
    assert!(before == after, "a backup changed a file");
}

#[test]
fn the_test_report_holds_no_secrets() {
    let s = Scratch::new("report");
    let sys = mac(&s);
    let before = state(&s.0);
    let text = checkup::text(&sys);
    for hidden in ["SECRET", "OTHER-PROGRAM"] {
        assert!(!text.contains(hidden), "{text}");
    }
    for shown in [
        "SN: text, 13 characters",
        "Macintosh HD:",
        "RegKey: text \"Noire\"",
        "JDX: text, 10 characters",
        "Libraries as Timbrarian reads them: 2",
        "(found)",
    ] {
        assert!(text.contains(shown), "{shown} is not in:\n{text}");
    }
    assert!(before == state(&s.0));
}

#[test]
fn leaves_out_folders_of_other_programs() {
    let s = Scratch::new("skip");
    for place in [
        "Library/Containers/x",
        "Library/CloudStorage/x",
        "Synth.app/Contents",
        ".Trashes/501",
        "Music/Kept",
    ] {
        put(s.0.join(place).join("Library.nicnt"), "");
    }
    let found = scan::scan(std::slice::from_ref(&s.0), &|_| {});
    assert_eq!(found.library_folders, [s.0.join("Music/Kept")]);
}
