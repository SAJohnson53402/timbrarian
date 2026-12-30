// Copyright (C) 2026 Shawn Johnson
// SPDX-License-Identifier: GPL-3.0-only

//! Finds plug-ins, Kontakt instruments and Kontakt library folders.

use crate::{
    backup,
    model::{Item, ItemKind},
    paths, signature,
    system::System,
    vendor,
};
use object::{
    Object, ReadCache,
    read::pe::{PeFile32, PeFile64},
};
use std::{
    collections::{BTreeMap, HashSet},
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use walkdir::WalkDir;

/// Folder that archived copies are moved to. Never searched, so they don't come up again.
pub const ARCHIVE: &str = "Timbrarian Archive";
/// The folder's names while the app was called Timbrary and, before that, NI Library Keeper.
pub const OLD_ARCHIVES: [&str; 2] = ["Timbrary Archive", "NI Library Keeper Archive"];

/// Whether a folder with this name holds archived copies, from this or an earlier version.
pub fn is_archive(name: &std::ffi::OsStr) -> bool {
    name.eq_ignore_ascii_case(ARCHIVE)
        || OLD_ARCHIVES
            .iter()
            .any(|old| name.eq_ignore_ascii_case(old))
}

#[derive(Default, Debug)]
pub struct Found {
    pub items: Vec<Item>,
    /// Folders with a `.nicnt` file, which marks a library made for Kontakt's library browser.
    pub library_folders: Vec<PathBuf>,
    /// Files named like Kontakt instruments that don't start like one.
    pub unrecognized: Vec<PathBuf>,
    pub warnings: Vec<String>,
}

const SKIP: [&str; 6] = [
    "windows",
    "$recycle.bin",
    "system volume information",
    "windowsapps",
    "winsxs",
    "$windows.~bt",
];

/// Folders of macOS itself, by their full path.
const MAC_SKIP: [&str; 6] = [
    "/System",
    "/Volumes",
    "/private",
    "/dev",
    "/cores",
    "/Applications",
];
/// Folders that Macs keep on every drive.
const MAC_SKIP_NAMES: [&str; 7] = [
    ".trashes",
    ".trash",
    ".spotlight-v100",
    ".fseventsd",
    ".documentrevisions-v100",
    ".temporaryitems",
    "backups.backupdb",
];
/// Folders in a user's `Library` that belong to other programs or to online storage. A look in them
/// makes macOS ask for permission, or download files.
const MAC_SKIP_LIBRARY: [&str; 6] = [
    "containers",
    "group containers",
    "mobile documents",
    "cloudstorage",
    "caches",
    "mail",
];

/// Whether a search on a Mac leaves this folder out. `name` is in lower case.
fn mac_skips(path: &Path, name: &str) -> bool {
    let in_library = || {
        path.parent()
            .and_then(Path::file_name)
            .is_some_and(|n| n.eq_ignore_ascii_case("library"))
    };
    MAC_SKIP.iter().any(|s| path == Path::new(s))
        || MAC_SKIP_NAMES.contains(&name)
        // Programs, photo libraries, and the days in a Time Machine backup.
        || [".app", ".photoslibrary", ".backup", ".previous", ".inprogress"]
            .iter()
            .any(|e| name.ends_with(e))
        || (MAC_SKIP_LIBRARY.contains(&name) && in_library())
}

fn ext(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// NI content apart from Kontakt instruments. Some of these extensions are also used by other
/// programs, so a file counts only when it has an NI signature.
const NI_CONTENT: [&str; 17] = [
    "nksf", "nksn", "nkl", "nbkt", "kt2", "kt3", "ens", "nrkt", "ism", "mxgrp", "mxsnd", "mxprj",
    "nmsv", "nfm8", "nabs", "ngrr", "nkr",
];

/// What a search looks for, besides Kontakt libraries and instruments.
#[derive(Clone, Copy)]
struct Wanted {
    plugins: bool,
    /// Other NI content, and the signatures of Kontakt instruments.
    ni_content: bool,
}

/// Searches the folders and everything below them. `progress` gets the folder being read.
pub fn scan(folders: &[PathBuf], progress: &dyn Fn(&str)) -> Found {
    search(
        folders,
        Wanted {
            plugins: true,
            ni_content: true,
        },
        progress,
        &AtomicBool::new(false),
    )
}

/// Like [`scan`], for Kontakt libraries and instruments only. Ends early when `stop` is set.
pub fn scan_libraries(folders: &[PathBuf], progress: &dyn Fn(&str), stop: &AtomicBool) -> Found {
    search(
        folders,
        Wanted {
            plugins: false,
            ni_content: false,
        },
        progress,
        stop,
    )
}

/// What one drive holds.
#[derive(Clone, Debug)]
pub struct Drive {
    pub path: PathBuf,
    /// Libraries registered with NI software.
    pub registered: usize,
    /// Kontakt library and instrument folders.
    pub kontakt: usize,
    /// Folders with other NI content.
    pub other: usize,
}

/// Searches whole drives and tells which ones hold NI content.
pub fn find_drives(
    sys: &System,
    drives: &[PathBuf],
    progress: &dyn Fn(&str),
    stop: &AtomicBool,
) -> anyhow::Result<Vec<Drive>> {
    let (libraries, _) = backup::classify(&backup::read_registry(sys, &mut Vec::new()));
    let mut out = Vec::new();
    for drive in drives {
        let found = search(
            std::slice::from_ref(drive),
            Wanted {
                plugins: false,
                ni_content: true,
            },
            progress,
            stop,
        );
        anyhow::ensure!(!stop.load(Ordering::Relaxed), "Stopped");
        let count = |kind| found.items.iter().filter(|i| i.kind == kind).count();
        let on_drive = |dir: &str| paths::holds(drive, Path::new(dir));
        let summary = Drive {
            registered: libraries
                .iter()
                .filter(|l| on_drive(&l.content_dir))
                .count(),
            kontakt: count(ItemKind::Kontakt),
            other: count(ItemKind::NiContent),
            path: drive.clone(),
        };
        if summary.registered + summary.kontakt + summary.other > 0 {
            out.push(summary);
        }
    }
    Ok(out)
}

fn search(
    folders: &[PathBuf],
    wanted: Wanted,
    progress: &dyn Fn(&str),
    stop: &AtomicBool,
) -> Found {
    let mut found = Found::default();
    let mut seen = HashSet::new();
    let mut instruments: BTreeMap<PathBuf, u32> = BTreeMap::new();
    let mut content: BTreeMap<PathBuf, u32> = BTreeMap::new();

    for folder in outermost(folders) {
        let mut walk = WalkDir::new(folder).into_iter();
        while let Some(entry) = walk.next() {
            if stop.load(Ordering::Relaxed) {
                return found;
            }
            let entry = match entry {
                Ok(e) => e,
                // Protected system folders on a whole-drive search are expected; a chosen folder
                // that can't be opened at all is not.
                Err(e) => {
                    if e.depth() == 0 {
                        found
                            .warnings
                            .push(format!("Could not search {}: {e}", folder.display()));
                    }
                    continue;
                }
            };
            let path = entry.path();
            let kind = match ext(path).as_str() {
                "vst3" => Some(ItemKind::Vst3),
                "clap" => Some(ItemKind::Clap),
                "aaxplugin" => Some(ItemKind::Aax),
                "vst" if cfg!(not(windows)) && entry.file_type().is_dir() => Some(ItemKind::Vst2),
                "component" if cfg!(not(windows)) && entry.file_type().is_dir() => {
                    Some(ItemKind::AudioUnit)
                }
                _ => None,
            };
            if entry.file_type().is_dir() {
                let name = entry.file_name().to_string_lossy().to_lowercase();
                if entry.depth() > 0
                    && (SKIP.contains(&name.as_str())
                        || is_archive(entry.file_name())
                        || (cfg!(not(windows)) && mac_skips(path, &name)))
                {
                    walk.skip_current_dir();
                    continue;
                }
                progress(&path.display().to_string());
                if entry.depth() == 0 || kind.is_none() {
                    continue;
                }
                // VST3 and AAX plug-ins can be folders. Their contents are not separate plug-ins.
                walk.skip_current_dir();
            }
            if !seen.insert(path.to_string_lossy().to_lowercase()) {
                continue;
            }
            if let Some(kind) = kind {
                found.items.push(Item {
                    kind,
                    name: stem(path),
                    path: path.into(),
                    count: 1,
                    vendor: None,
                });
                continue;
            }
            match ext(path).as_str() {
                "dll" if wanted.plugins && is_vst2(path) => {
                    found.items.push(Item {
                        kind: ItemKind::Vst2,
                        name: stem(path),
                        path: path.into(),
                        count: 1,
                        vendor: None,
                    });
                }
                "nicnt" => found
                    .library_folders
                    .extend(path.parent().map(Path::to_path_buf)),
                "nki" | "nkm" | "nkb" => {
                    if let Some(p) = path.parent() {
                        *instruments.entry(p.into()).or_default() += 1;
                    }
                    if wanted.ni_content && signature::is_native_instruments(path) == Some(false) {
                        found.unrecognized.push(path.into());
                    }
                }
                e if wanted.ni_content && NI_CONTENT.contains(&e) => {
                    if let Some(p) = path.parent()
                        && signature::is_native_instruments(path) == Some(true)
                    {
                        *content.entry(p.into()).or_default() += 1;
                    }
                }
                _ => {}
            }
        }
    }

    found.library_folders.sort();
    found.library_folders.dedup();
    let mut grouped: BTreeMap<PathBuf, u32> = BTreeMap::new();
    for (folder, count) in instruments {
        *grouped
            .entry(instrument_home(&folder, &found.library_folders))
            .or_default() += count;
    }
    found.items.extend(
        grouped
            .into_iter()
            .map(|(path, count)| folder_item(ItemKind::Kontakt, path, count)),
    );
    // A library's own snapshots and presets are not listed apart from the library.
    let listed: HashSet<PathBuf> = found
        .library_folders
        .iter()
        .cloned()
        .chain(found.items.iter().map(|i| i.path.clone()))
        .collect();
    let mut grouped: BTreeMap<PathBuf, u32> = BTreeMap::new();
    for (folder, count) in content {
        let home = content_home(&folder);
        if !home.ancestors().any(|a| listed.contains(a)) {
            *grouped.entry(home).or_default() += count;
        }
    }
    found.items.extend(
        grouped
            .into_iter()
            .map(|(path, count)| folder_item(ItemKind::NiContent, path, count)),
    );
    if wanted.plugins {
        for item in &mut found.items {
            progress(&item.path.display().to_string());
            item.vendor = vendor::of_item(item);
        }
    }
    found
        .items
        .sort_by_cached_key(|i| (i.kind, i.name.to_lowercase(), i.path.clone()));
    found
}

fn folder_item(kind: ItemKind, path: PathBuf, count: u32) -> Item {
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    Item {
        kind,
        name,
        path,
        count,
        vendor: None,
    }
}

/// The product folder that NI content in `folder` belongs to: the one above its `Sounds`,
/// `Presets` or similar folder, else the folder itself.
fn content_home(folder: &Path) -> PathBuf {
    const PARTS: [&str; 11] = [
        "sounds",
        "presets",
        "samples",
        "groups",
        "projects",
        "patterns",
        "ensembles",
        "kits",
        "snapshots",
        "instruments",
        "sequences",
    ];
    let is_part = |p: &Path| {
        p.file_name()
            .is_some_and(|n| PARTS.contains(&n.to_string_lossy().to_lowercase().as_str()))
    };
    let Some(mut part) = folder.ancestors().find(|a| is_part(a)) else {
        return folder.into();
    };
    while let Some(parent) = part.parent().filter(|p| is_part(p)) {
        part = parent;
    }
    // A folder such as `K:\Presets` belongs to no product.
    part.parent()
        .filter(|p| p.parent().is_some())
        .unwrap_or(folder)
        .into()
}

/// The folder to list for instruments in `folder`: the library that holds them, else the parent of
/// an `Instruments` folder, else the folder itself.
fn instrument_home(folder: &Path, libraries: &[PathBuf]) -> PathBuf {
    if let Some(lib) = folder
        .ancestors()
        .find(|a| libraries.iter().any(|l| l == a))
    {
        return lib.into();
    }
    let is_instruments = |p: &Path| {
        p.file_name()
            .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("instruments"))
    };
    let parent = folder
        .ancestors()
        .find(|a| is_instruments(a))
        .and_then(Path::parent);
    match parent {
        // A drive or a general folder named "Instruments" holds many libraries. One library's
        // folder has the instruments directly in it, or samples next to it.
        Some(p)
            if p.parent().is_some() && (is_instruments(folder) || p.join("Samples").is_dir()) =>
        {
            p.into()
        }
        _ => folder.into(),
    }
}

/// A VST 2 plug-in is a DLL that exports the VST entry point.
fn is_vst2(path: &Path) -> bool {
    let is_vst = |names: Vec<&[u8]>| {
        names.contains(&b"VSTPluginMain".as_slice()) || names.contains(&b"main".as_slice())
    };
    let Ok(mut f) = File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 2];
    if f.read_exact(&mut magic).is_err() || &magic != b"MZ" {
        return false;
    }
    // Reads only the parts of the file that are asked for.
    let data = ReadCache::new(f);
    let exports = |r: object::Result<Vec<object::Export>>| {
        r.map(|e| is_vst(e.iter().map(|x| x.name()).collect()))
            .unwrap_or(false)
    };
    if let Ok(pe) = PeFile64::parse(&data) {
        return exports(pe.exports());
    }
    PeFile32::parse(&data).is_ok_and(|pe| exports(pe.exports()))
}

/// Drops folders that are inside another folder of the list, so nothing is read twice.
fn outermost(folders: &[PathBuf]) -> Vec<&PathBuf> {
    let key = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    let mut out: Vec<&PathBuf> = Vec::new();
    for (i, f) in folders.iter().enumerate() {
        let k = key(f);
        let covered = folders.iter().enumerate().any(|(j, o)| {
            let o = key(o);
            paths::holds(&o, &k) && (k != o || j < i)
        });
        if !covered {
            out.push(f);
        }
    }
    out
}
