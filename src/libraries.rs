// Copyright (C) 2026 Shawn Johnson
// SPDX-License-Identifier: GPL-3.0-only

//! Moves a library that NI software uses to another drive, or archives it and takes it off NI's
//! list. An archived library can be restored, because its records are kept with it.
//!
//! Files on another drive are compared after the copy. NI's records change only when all files are
//! in the new place, and the originals are removed last.

use crate::{
    backup::{self, classify, is_product_record, read_registry},
    duplicates::{
        self, Inventory, archive_target, inside, inventory, lower, overlap, stopped, transfer,
    },
    model::*,
    paths, registry,
    restore::{owner, repoint},
    scan,
    system::System,
    vendor::{self, Vendor},
};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};
use walkdir::WalkDir;

const RECORD_VERSION: u32 = 1;
const RECORD_END: &str = ".nilibrary.json";
const PRODUCT_ROOTS: [FileRoot; 3] = [
    FileRoot::InstalledProducts,
    FileRoot::ServiceCenter,
    FileRoot::ServiceCenter32,
];

/// A library folder that NI software is set up to use.
#[derive(Clone, Debug)]
pub struct Installed {
    /// The product names registered with this folder. Nearly always one.
    pub names: Vec<String>,
    pub dir: PathBuf,
    pub bytes: u64,
    pub files: usize,
    pub vendor: Option<Vendor>,
    /// Why it can't be moved or archived.
    pub problem: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct ProductFile {
    root: FileRoot,
    /// Path below the root, with forward slashes.
    rel: String,
    /// Base64 of the contents.
    data: String,
}

/// What NI software knows about some products.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Records {
    keys: Vec<RegKey>,
    files: Vec<ProductFile>,
}

/// Saved in the dated archive folder, so that the library can be restored on any PC.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct ArchiveRecord {
    version: u32,
    names: Vec<String>,
    original: String,
    /// The archived folder, below the folder that holds this file. With forward slashes.
    folder: String,
    archived: DateTime<Local>,
    /// Every file, with its size.
    contents: Vec<(String, u64)>,
    records: Records,
}

#[derive(Clone, Debug)]
pub struct Archived {
    pub names: Vec<String>,
    /// Where the library was.
    pub original: PathBuf,
    /// Where it is in the archive.
    pub folder: PathBuf,
    pub archived: DateTime<Local>,
    pub bytes: u64,
    pub vendor: Option<Vendor>,
    record: PathBuf,
}

/// What a finished move, archive or restore did.
#[derive(Clone, Debug)]
pub struct Done {
    pub name: String,
    pub from: PathBuf,
    pub to: PathBuf,
    pub bytes: u64,
    pub notes: Vec<String>,
}

/// Every NI registry key. Fails when a part can't be read, because then a library may be missed.
fn all_keys(sys: &System) -> Result<Vec<RegKey>> {
    let mut warnings = Vec::new();
    let mut keys = read_registry(sys, &mut warnings);
    ensure!(
        warnings.is_empty(),
        "NI's list of libraries could not be read: {}",
        warnings.join("; ")
    );
    keys.retain(|k| k.root.is_ni());
    Ok(keys)
}

fn content_dirs(keys: &[RegKey]) -> impl Iterator<Item = (&str, PathBuf)> {
    keys.iter().flat_map(|k| {
        k.values
            .iter()
            .filter(|v| v.name.eq_ignore_ascii_case("ContentDir"))
            .filter_map(RegValue::as_text)
            .filter(|d| !d.trim().is_empty())
            .map(|d| (k.product(), PathBuf::from(paths::normalize(&d))))
    })
}

/// Checks what the registry and the folder's place say. Doesn't look at the files in it.
fn block(sys: &System, keys: &[RegKey], names: &[String], dir: &Path) -> Option<String> {
    if !dir.is_dir() {
        return Some("Folder not found".into());
    }
    if dir.parent().is_none() || dir.file_name().is_none() {
        return Some("The library is a whole drive, not a folder".into());
    }
    if sys.program_folders().iter().any(|f| overlap(dir, f)) {
        return Some("The library is in a Windows program folder".into());
    }
    let real = fs::canonicalize(dir).ok()?;
    content_dirs(keys)
        .filter(|(product, _)| !names.iter().any(|n| n.eq_ignore_ascii_case(product)))
        .find(|(_, other)| {
            overlap(other, dir) || fs::canonicalize(other).is_ok_and(|o| overlap(&o, &real))
        })
        .map(|(product, _)| format!("{product} uses the same folder, or one inside it"))
        .or_else(|| {
            // One product can have other folders for other users or program versions.
            content_dirs(keys)
                .filter(|(product, _)| names.iter().any(|n| n.eq_ignore_ascii_case(product)))
                .find(|(_, other)| lower(other) != lower(dir) && other.is_dir())
                .map(|(_, other)| format!("NI also lists it in {}", other.display()))
        })
}

fn content_problem(inv: &Inventory) -> Option<String> {
    let marked: BTreeSet<&Path> = inv
        .files
        .keys()
        .filter(|f| f.ends_with(".nicnt"))
        .filter_map(|f| Path::new(f).parent())
        .collect();
    if inv.files.is_empty() {
        Some("The folder is empty".into())
    } else if marked.len() > 1 {
        Some("The folder holds more than one library".into())
    } else {
        inv.problem.clone()
    }
}

/// Lists the libraries NI software uses, by name.
pub fn list(sys: &System, progress: &dyn Fn(&str), stop: &AtomicBool) -> Result<Vec<Installed>> {
    progress("Reading NI's list of libraries");
    let keys = all_keys(sys)?;
    let (libraries, _) = classify(&keys);
    let mut folders: BTreeMap<PathBuf, (PathBuf, Vec<String>)> = BTreeMap::new();
    for lib in libraries {
        let dir = PathBuf::from(paths::normalize(&lib.content_dir));
        let entry = folders.entry(lower(&dir)).or_insert((dir, Vec::new()));
        entry.1.push(lib.name);
    }
    let mut out = Vec::new();
    for (dir, names) in folders.into_values() {
        stopped(stop)?;
        progress(&dir.display().to_string());
        let mut problem = block(sys, &keys, &names, &dir);
        let mut lib = Installed {
            names,
            dir,
            bytes: 0,
            files: 0,
            vendor: None,
            problem: None,
        };
        if lib.dir.is_dir() {
            let inv = inventory(&lib.dir);
            lib.vendor = vendor::of_library(sys, &lib.names[0], &lib.dir);
            lib.bytes = size(&inv);
            lib.files = inv.files.len();
            problem = problem.or_else(|| content_problem(&inv));
        }
        lib.problem = problem;
        out.push(lib);
    }
    out.sort_by_key(|l| l.names[0].to_lowercase());
    Ok(out)
}

fn size(inv: &Inventory) -> u64 {
    inv.files.values().map(|f| f.1).sum()
}

fn text_of(data: &str) -> Option<String> {
    String::from_utf8(B64.decode(data).ok()?).ok()
}

/// The records of these products, and the names of other product files that mention the folder.
fn read_records(
    sys: &System,
    keys: &[RegKey],
    names: &[String],
    dir: &Path,
) -> Result<(Records, Vec<ProductFile>)> {
    let ours = |product: &str| names.iter().any(|n| n.eq_ignore_ascii_case(product));
    let (libraries, programs) = classify(keys);
    let known: Vec<String> = libraries
        .into_iter()
        .map(|l| l.name)
        .chain(programs)
        .collect();
    let mut records = Records {
        keys: keys.iter().filter(|k| ours(k.product())).cloned().collect(),
        files: Vec::new(),
    };
    let mut others = Vec::new();
    let dir = dir.to_string_lossy();
    for root in PRODUCT_ROOTS {
        let folder = sys.folder(root);
        if !folder.is_dir() {
            continue;
        }
        for entry in WalkDir::new(&folder) {
            let entry = entry.context("NI's product records could not be read")?;
            let Ok(rel) = entry.path().strip_prefix(&folder) else {
                continue;
            };
            let rel = rel.to_string_lossy().replace('\\', "/");
            if !entry.file_type().is_file() || !is_product_record(root, &rel) {
                continue;
            }
            let data = fs::read(entry.path())
                .with_context(|| format!("Could not read {}", entry.path().display()))?;
            let text = String::from_utf8_lossy(&data).into_owned();
            let file = ProductFile {
                root,
                rel,
                data: B64.encode(&data),
            };
            let named = names.iter().chain(&known).map(String::as_str);
            if owner(&file.rel, &text, named).is_some_and(ours) {
                records.files.push(file);
            } else if paths::replace_folder(&text, &dir, "") != text {
                others.push(file);
            }
        }
    }
    Ok((records, others))
}

impl Records {
    /// The same records with every path in the old folder pointing to the new one.
    fn moved(&self, old: &Path, new: &Path) -> Self {
        let (old, new) = (old.to_string_lossy(), new.to_string_lossy());
        Self {
            keys: self.keys.iter().map(|k| repoint(k, &old, &new)).collect(),
            files: self
                .files
                .iter()
                .map(|f| match text_of(&f.data) {
                    Some(t) => ProductFile {
                        data: B64.encode(paths::replace_folder(&t, &old, &new)),
                        ..f.clone()
                    },
                    None => f.clone(),
                })
                .collect(),
        }
    }

    fn write(&self, sys: &System) -> Result<()> {
        for key in &self.keys {
            registry::write_key(sys, key)?;
        }
        for f in &self.files {
            let target = sys.folder(f.root).join(&f.rel);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&target, B64.decode(&f.data)?)
                .with_context(|| format!("Could not write {}", target.display()))?;
        }
        Ok(())
    }

    fn erase(&self, sys: &System, names: &[String]) -> Result<()> {
        for f in &self.files {
            let target = sys.folder(f.root).join(&f.rel);
            match fs::remove_file(&target) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    return Err(e)
                        .with_context(|| format!("Could not remove {}", target.display()));
                }
                _ => {}
            }
        }
        for name in names {
            for root in RegRoot::ALL.into_iter().filter(|r| r.is_ni()) {
                registry::delete_product(sys, root, name)?;
            }
        }
        Ok(())
    }

    /// Whether these records only touch these products. They may come from an edited file.
    fn check(&self, names: &[String]) -> Result<()> {
        let ours = |product: &str| names.iter().any(|n| n.eq_ignore_ascii_case(product));
        ensure!(
            self.keys
                .iter()
                .all(|k| k.root.is_ni() && ours(k.product()))
                && self.files.iter().all(|f| {
                    is_product_record(f.root, &f.rel)
                        && paths::is_safe_relative(&f.rel)
                        && !backup::is_executable(&f.rel)
                }),
            "The saved records are damaged"
        );
        Ok(())
    }
}

/// Puts the records back after a failed change and says so when that fails too.
fn undo(sys: &System, before: &Records, e: anyhow::Error) -> anyhow::Error {
    match before.write(sys) {
        Ok(()) => e.context("NI's records could not be changed and are as they were"),
        Err(back) => e.context(format!(
            "NI's records could not be changed, and putting them back failed ({back:#}). Restore your last backup"
        )),
    }
}

/// Reads everything again, since the list may be hours old.
fn check(sys: &System, lib: &Installed) -> Result<(Vec<RegKey>, Inventory)> {
    let keys = all_keys(sys)?;
    for name in &lib.names {
        ensure!(
            content_dirs(&keys)
                .any(|(p, d)| p.eq_ignore_ascii_case(name) && lower(&d) == lower(&lib.dir)),
            "NI no longer lists {name} in this folder. Refresh the list"
        );
    }
    if let Some(why) = block(sys, &keys, &lib.names, &lib.dir) {
        bail!(why);
    }
    let inv = inventory(&lib.dir);
    if let Some(why) = content_problem(&inv) {
        bail!(why);
    }
    Ok((keys, inv))
}

/// Fails for places where a library must not go.
fn check_place(sys: &System, keys: &[RegKey], names: &[String], target: &Path) -> Result<()> {
    ensure!(
        !sys.program_folders().iter().any(|f| overlap(target, f)),
        "Choose a folder outside the Windows program folders"
    );
    ensure!(
        !target.components().any(|c| scan::is_archive(c.as_os_str())),
        "Choose a folder outside the archive"
    );
    if let Some((product, _)) = content_dirs(keys)
        .filter(|(p, _)| !names.iter().any(|n| n.eq_ignore_ascii_case(p)))
        .find(|(_, d)| inside(target, d))
    {
        bail!("That folder belongs to the library {product}");
    }
    Ok(())
}

fn left_behind(folder: &Path, why: Option<String>) -> Vec<String> {
    why.map(|w| {
        format!(
            "The old files could not all be removed, so you can delete them yourself. They are in {} or in a folder next to it that ends in .removing. {w}",
            folder.display()
        )
    })
    .into_iter()
    .collect()
}

/// Moves a library into the folder `into` and points NI software to it.
pub fn move_to(
    sys: &System,
    lib: &Installed,
    into: &Path,
    progress: &dyn Fn(&str),
    stop: &AtomicBool,
) -> Result<Done> {
    let (keys, inv) = check(sys, lib)?;
    let target = into.join(lib.dir.file_name().context("The folder has no name")?);
    check_place(sys, &keys, &lib.names, &target)?;
    let (mut before, others) = read_records(sys, &keys, &lib.names, &lib.dir)?;
    before.files.extend(others);
    let after = before.moved(&lib.dir, &target);
    let left = transfer(&lib.dir, &inv, &target, progress, stop, || {
        progress("Updating NI's records");
        after.write(sys).map_err(|e| undo(sys, &before, e))
    })?;
    Ok(Done {
        name: lib.names.join(", "),
        from: lib.dir.clone(),
        to: target,
        bytes: size(&inv),
        notes: left_behind(&lib.dir, left),
    })
}

/// Moves a library to the archive below `archive_in` and takes it off NI's list.
pub fn archive(
    sys: &System,
    lib: &Installed,
    archive_in: &Path,
    progress: &dyn Fn(&str),
    stop: &AtomicBool,
) -> Result<Done> {
    let (keys, inv) = check(sys, lib)?;
    let now = Local::now();
    let day = archive_in
        .join(scan::ARCHIVE)
        .join(now.format("%Y-%m-%d").to_string());
    let target = archive_target(&lib.dir, &day);
    let (records, others) = read_records(sys, &keys, &lib.names, &lib.dir)?;
    let slashes = |p: &Path| p.to_string_lossy().replace('\\', "/");
    let record = ArchiveRecord {
        version: RECORD_VERSION,
        names: lib.names.clone(),
        original: lib.dir.display().to_string(),
        folder: slashes(target.strip_prefix(&day)?),
        archived: now,
        contents: inv.files.values().map(|(p, n)| (slashes(p), *n)).collect(),
        records: records.clone(),
    };
    let folder_name = lib.dir.file_name().unwrap_or_default().to_string_lossy();
    let mut file = day.join(format!("{folder_name}{RECORD_END}"));
    let mut n = 2;
    while file.exists() {
        file = day.join(format!("{folder_name} ({n}){RECORD_END}"));
        n += 1;
    }
    let left = transfer(&lib.dir, &inv, &target, progress, stop, || {
        progress("Saving the library's records");
        let text = serde_json::to_vec_pretty(&record)?;
        fs::write(&file, &text)
            .and_then(|()| fs::read(&file))
            .map_err(anyhow::Error::from)
            .and_then(|saved| {
                ensure!(saved == text, "The saved file did not match");
                Ok(())
            })
            .with_context(|| format!("Could not save {}", file.display()))
            .inspect_err(|_| {
                let _ = fs::remove_file(&file);
            })?;
        progress("Updating NI's records");
        records.erase(sys, &lib.names).map_err(|e| {
            let _ = fs::remove_file(&file);
            undo(sys, &records, e)
        })
    })?;
    let mut notes = left_behind(&lib.dir, left);
    notes.extend(others.iter().map(|f| {
        format!(
            "Another NI record still mentions the old folder and was left alone: {}",
            f.rel
        )
    }));
    let how = "Use Restore on the Library Actions page of Timbrarian";
    let written = duplicates::note_origin(&day, &lib.dir, &target, &inv, how).and_then(|()| {
        let done = "Archived and taken off NI's list";
        duplicates::log(archive_in, done, &lib.dir, Some(&target), Path::new(""))
    });
    if let Err(e) = written {
        notes.push(format!(
            "The list of original locations could not be written: {e:#}"
        ));
    }
    Ok(Done {
        name: lib.names.join(", "),
        from: lib.dir.clone(),
        to: target,
        bytes: size(&inv),
        notes,
    })
}

fn load(file: &Path) -> Result<ArchiveRecord> {
    let record: ArchiveRecord = serde_json::from_slice(&fs::read(file)?)
        .with_context(|| format!("{} is damaged", file.display()))?;
    ensure!(
        record.version <= RECORD_VERSION,
        "{} was made by a newer version of this app",
        file.display()
    );
    ensure!(
        !record.names.is_empty() && paths::is_safe_relative(&record.folder),
        "{} is damaged",
        file.display()
    );
    record.records.check(&record.names)?;
    Ok(record)
}

/// Finds the archived libraries in archives up to a few folders below `places`.
pub fn find_archived(places: &[PathBuf]) -> Vec<Archived> {
    const DEPTH: usize = 3;
    let is_archive = |p: &Path| p.file_name().is_some_and(scan::is_archive);
    let mut archives: BTreeMap<PathBuf, PathBuf> = BTreeMap::new();
    for place in places {
        let mut walk = WalkDir::new(place).max_depth(DEPTH).into_iter();
        while let Some(entry) = walk.next() {
            let Ok(entry) = entry else { continue };
            if entry.file_type().is_dir() && is_archive(entry.path()) {
                walk.skip_current_dir();
                let real = fs::canonicalize(entry.path()).unwrap_or_default();
                archives.entry(lower(&real)).or_insert(entry.into_path());
            }
        }
    }
    let mut out = Vec::new();
    for archive in archives.into_values() {
        // The files are in the dated folders, one level down.
        let files = WalkDir::new(&archive).min_depth(2).max_depth(2);
        for entry in files.into_iter().flatten() {
            let path = entry.into_path();
            if !path.to_string_lossy().to_lowercase().ends_with(RECORD_END) {
                continue;
            }
            let Ok(r) = load(&path) else { continue };
            let folder = r.folder.split('/').fold(
                path.parent().unwrap_or(&archive).to_path_buf(),
                |p, part| p.join(part),
            );
            if folder.is_dir() {
                out.push(Archived {
                    vendor: vendor::of_archived(&folder, Path::new(&r.original)),
                    names: r.names,
                    original: PathBuf::from(r.original),
                    folder,
                    archived: r.archived,
                    bytes: r.contents.iter().map(|c| c.1).sum(),
                    record: path,
                });
            }
        }
    }
    out.sort_by_key(|a| (std::cmp::Reverse(a.archived), a.names[0].to_lowercase()));
    out
}

/// Moves an archived library to `target` and puts it back on NI's list.
pub fn restore(
    sys: &System,
    archived: &Archived,
    target: &Path,
    progress: &dyn Fn(&str),
    stop: &AtomicBool,
) -> Result<Done> {
    let record = load(&archived.record)?;
    let names = &record.names;
    let keys = all_keys(sys)?;
    if let Some((product, dir)) = content_dirs(&keys)
        .find(|(p, d)| names.iter().any(|n| n.eq_ignore_ascii_case(p)) && d.is_dir())
    {
        bail!("NI already lists {product} in {}", dir.display());
    }
    check_place(sys, &keys, names, target)?;
    let inv = inventory(&archived.folder);
    if let Some(why) = &inv.problem {
        bail!(why.clone());
    }
    let missing = record
        .contents
        .iter()
        .filter(|(rel, size)| {
            let key = rel
                .replace('/', std::path::MAIN_SEPARATOR_STR)
                .to_lowercase();
            inv.files.get(&key).is_none_or(|f| f.1 != *size)
        })
        .count();
    ensure!(
        missing == 0,
        "Files in the archive that are missing or have another size: {missing}. Nothing was changed"
    );
    let original = PathBuf::from(&record.original);
    let (before, _) = read_records(sys, &keys, names, &original)?;
    let after = record.records.moved(&original, target);
    let left = transfer(&archived.folder, &inv, target, progress, stop, || {
        progress("Updating NI's records");
        after.write(sys).map_err(|e| {
            let _ = after.erase(sys, names);
            undo(sys, &before, e)
        })
    })?;
    let mut notes = left_behind(&archived.folder, left);
    if let Err(e) = fs::remove_file(&archived.record) {
        notes.push(format!(
            "{} could not be removed: {e}",
            archived.record.display()
        ));
    }
    Ok(Done {
        name: names.join(", "),
        from: archived.folder.clone(),
        to: target.to_path_buf(),
        bytes: size(&inv),
        notes,
    })
}
