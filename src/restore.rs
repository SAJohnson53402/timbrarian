// Copyright (C) 2026 Shawn Johnson
// SPDX-License-Identifier: GPL-3.0-only

//! Works out where each library is now, then puts its records back.

use crate::{
    backup::{self, classify, read_registry},
    model::*,
    paths, registry,
    system::System,
};
use anyhow::{Context, Result};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
};
use walkdir::WalkDir;

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// Already registered on this PC, with its folder in place.
    Registered,
    /// Found at the same path as in the backup.
    Ready,
    /// Found at another path.
    Moved,
    /// More than one folder has this library's name.
    Ambiguous,
    Missing,
}

#[derive(Clone, Debug)]
pub struct PlannedLibrary {
    pub name: String,
    pub old_dir: String,
    /// Where the library is now. `None` when it was not found.
    pub new_dir: Option<String>,
    pub status: Status,
    pub selected: bool,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub libraries: Vec<PlannedLibrary>,
    /// Programs in the backup that are not installed here.
    pub programs: Vec<String>,
    /// Plug-ins and instrument folders in the backup that are not on this PC.
    pub missing_items: Vec<Item>,
}

#[derive(Default, Debug)]
pub struct Report {
    pub restored: Vec<String>,
    pub settings_files: usize,
    pub activation_files: usize,
    /// Programs in the backup, such as the NI service. Their installers put them back.
    pub programs_left_out: usize,
    pub notes: Vec<String>,
    pub errors: Vec<String>,
    pub safety_copy: PathBuf,
}

/// Folder names below the chosen locations, for finding libraries that moved.
fn index_folders(locations: &[PathBuf], progress: &dyn Fn(&str)) -> HashMap<String, Vec<PathBuf>> {
    const DEPTH: usize = 5;
    let mut out: HashMap<String, Vec<PathBuf>> = HashMap::new();
    let mut seen = HashSet::new();
    for loc in locations {
        let walk = WalkDir::new(loc)
            .max_depth(DEPTH)
            .into_iter()
            .filter_entry(|e| e.file_type().is_dir());
        for entry in walk.flatten() {
            if seen.insert(entry.path().to_string_lossy().to_lowercase()) {
                if entry.depth() == 1 {
                    progress(&entry.path().display().to_string());
                }
                let name = entry.file_name().to_string_lossy().to_lowercase();
                out.entry(name).or_default().push(entry.into_path());
            }
        }
    }
    out
}

/// Number of folder names, from the end, that two paths share.
fn shared_tail(a: &str, b: &str) -> usize {
    let parts = |p: &str| -> Vec<String> {
        paths::normalize(p)
            .to_lowercase()
            .split('\\')
            .map(str::to_string)
            .collect()
    };
    parts(a)
        .iter()
        .rev()
        .zip(parts(b).iter().rev())
        .take_while(|(x, y)| x == y)
        .count()
}

fn locate(
    old: &str,
    locations: &[PathBuf],
    index: &HashMap<String, Vec<PathBuf>>,
) -> (Status, Option<String>) {
    let old = paths::normalize(old);
    if Path::new(&old).is_dir() {
        return (Status::Ready, Some(old));
    }
    let Some((_, parts)) = paths::split_drive(&old).filter(|(_, p)| !p.is_empty()) else {
        return (Status::Missing, None);
    };
    // Same path on another drive letter is the usual case after a reset.
    for loc in locations {
        if let Some((drive, _)) = paths::split_drive(&loc.to_string_lossy()) {
            let moved = format!("{drive}\\{}", parts.join("\\"));
            if Path::new(&moved).is_dir() {
                return (Status::Moved, Some(moved));
            }
        }
    }
    let name = parts.last().map(|s| s.to_lowercase()).unwrap_or_default();
    let mut hits: Vec<(usize, String)> = index
        .get(&name)
        .into_iter()
        .flatten()
        .map(|p| p.to_string_lossy().into_owned())
        .map(|p| (shared_tail(&old, &p), p))
        .collect();
    hits.sort_by_key(|h| std::cmp::Reverse(h.0));
    match hits.as_slice() {
        [] => (Status::Missing, None),
        [a, b, ..] if a.0 == b.0 => (Status::Ambiguous, None),
        [a, ..] => (Status::Moved, Some(paths::normalize(&a.1))),
    }
}

/// Whether the path exists, as it was or on the drive of a chosen location.
fn is_here(path: &Path, locations: &[PathBuf]) -> bool {
    path.exists()
        || paths::split_drive(&path.to_string_lossy()).is_some_and(|(_, parts)| {
            locations
                .iter()
                .filter_map(|l| paths::split_drive(&l.to_string_lossy()))
                .any(|(drive, _)| Path::new(&format!("{drive}\\{}", parts.join("\\"))).exists())
        })
}

pub fn plan(sys: &System, backup: &Backup, locations: &[PathBuf], progress: &dyn Fn(&str)) -> Plan {
    progress("Looking for the libraries");
    let (current, programs_here) = classify(&read_registry(sys, &mut Vec::new()));
    let index = index_folders(locations, progress);
    let libraries = backup
        .libraries
        .iter()
        .map(|lib| {
            let here = current.iter().find(|c| {
                c.name.eq_ignore_ascii_case(&lib.name) && Path::new(&c.content_dir).is_dir()
            });
            let (status, new_dir) = match here {
                Some(c) => (Status::Registered, Some(c.content_dir.clone())),
                None => locate(&lib.content_dir, locations, &index),
            };
            let selected = matches!(status, Status::Ready | Status::Moved);
            PlannedLibrary {
                name: lib.name.clone(),
                old_dir: lib.content_dir.clone(),
                new_dir,
                status,
                selected,
            }
        })
        .collect();
    Plan {
        libraries,
        programs: backup
            .programs
            .iter()
            .filter(|p| !programs_here.iter().any(|h| h.eq_ignore_ascii_case(p)))
            .cloned()
            .collect(),
        missing_items: backup
            .items
            .iter()
            .filter(|i| !is_here(&i.path, locations))
            .cloned()
            .collect(),
    }
}

/// Letters and digits only, so `Una_Corda Library.json` can match `Una Corda Library`.
fn loose(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The library a product file belongs to, by file name or by the `RegKey` it names.
pub(crate) fn owner<'a>(
    rel: &str,
    text: &str,
    names: impl Iterator<Item = &'a str>,
) -> Option<&'a str> {
    let file = rel.rsplit('/').next().unwrap_or(rel);
    let stem = loose(file.rsplit_once('.').map_or(file, |(s, _)| s));
    let reg_key = text
        .split_once("<RegKey>")
        .and_then(|(_, rest)| rest.split_once("</RegKey>"))
        .map(|(k, _)| loose(k));
    names.into_iter().find(|n| {
        let name = loose(n);
        name == stem || reg_key.as_ref() == Some(&name)
    })
}

/// Restores the selected libraries and, if asked, the Kontakt and other NI settings.
pub fn apply(
    sys: &System,
    backup_path: &Path,
    plan: &Plan,
    settings: bool,
    activation: bool,
    safety_folder: &Path,
    progress: &dyn Fn(&str),
) -> Result<Report> {
    anyhow::ensure!(
        crate::system::CAN_CHANGE,
        "This version can't restore on a Mac yet"
    );
    let backup = backup::load(backup_path)?;
    let mut zip = backup::open(backup_path)?;
    let mut report = Report {
        safety_copy: backup::create_safety_copy(sys, safety_folder, progress)
            .context("Nothing was changed, because the current records could not be saved first")?,
        ..Default::default()
    };
    let chosen: Vec<&PlannedLibrary> = plan
        .libraries
        .iter()
        .filter(|l| l.selected && l.new_dir.is_some())
        .collect();
    let library_names: HashSet<String> = backup
        .libraries
        .iter()
        .map(|l| l.name.to_lowercase())
        .collect();
    let program_names: HashSet<String> = backup.programs.iter().map(|p| p.to_lowercase()).collect();
    let existing: HashSet<(RegRoot, String)> = read_registry(sys, &mut Vec::new())
        .into_iter()
        .map(|k| (k.root, k.path.to_lowercase()))
        .collect();
    let mut failed: HashSet<&str> = HashSet::new();

    for key in &backup.registry {
        let product = key.product().to_lowercase();
        let lib = chosen
            .iter()
            .find(|l| key.root.is_ni() && l.name.to_lowercase() == product);
        if let Some(lib) = lib {
            progress(&lib.name);
            let new = lib.new_dir.as_deref().unwrap_or(&lib.old_dir);
            if let Err(e) = registry::write_key(sys, &repoint(key, &lib.old_dir, new)) {
                failed.insert(&lib.name);
                report.errors.push(format!("{}: {e:#}", lib.name));
            }
            continue;
        }
        // Preferences: user settings and the shared VST folder. Installed programs are left to
        // their installers, or Native Access would believe they are already present.
        let preference = match key.root {
            RegRoot::MachineVst | RegRoot::MachineVst32 => true,
            RegRoot::UserNi => {
                !key.path.is_empty()
                    && !library_names.contains(&product)
                    && !program_names.contains(&product)
            }
            _ => false,
        };
        if settings
            && preference
            && !key.values.is_empty()
            && !existing.contains(&(key.root, key.path.to_lowercase()))
            && let Err(e) = registry::write_key(sys, key)
        {
            report.errors.push(format!("{}: {e:#}", key.path));
        }
    }

    let moved = chosen.iter().any(|l| {
        l.new_dir
            .as_deref()
            .is_some_and(|n| !paths::same(n, &l.old_dir))
    });
    let mut rebuilt = false;
    let mut unmatched = Vec::new();
    for entry in &backup.files {
        let wanted = if entry.activation {
            activation
        } else {
            settings || !entry.root.is_settings()
        };
        if !wanted {
            continue;
        }
        if !paths::is_safe_relative(&entry.rel) {
            report.errors.push(format!(
                "Skipped a file with an unexpected path: {}",
                entry.rel
            ));
            continue;
        }
        if backup::is_executable(&entry.rel) {
            report.programs_left_out += 1;
            continue;
        }
        // Kontakt's browser database holds the old paths. Kontakt builds a new one when it is gone.
        if entry.root.is_settings() && moved && entry.rel.to_lowercase().ends_with("komplete.db3") {
            rebuilt = true;
            continue;
        }
        let mut data = Vec::new();
        let read = zip
            .by_name(&entry.stored)
            .map_err(anyhow::Error::from)
            .and_then(|mut f| Ok(f.read_to_end(&mut data)?));
        if let Err(e) = read {
            report.errors.push(format!(
                "Could not read {} from the backup: {e:#}",
                entry.rel
            ));
            continue;
        }
        let mut lib_name = None;
        if !entry.root.is_settings() && !entry.activation {
            let text = String::from_utf8_lossy(&data).into_owned();
            let known = backup
                .libraries
                .iter()
                .map(|l| l.name.as_str())
                .chain(backup.programs.iter().map(String::as_str));
            let Some(name) = owner(&entry.rel, &text, known) else {
                unmatched.push(entry.rel.clone());
                continue;
            };
            let Some(lib) = chosen.iter().find(|l| l.name == name) else {
                continue;
            };
            lib_name = Some(lib.name.as_str());
            if let Some(new) = lib
                .new_dir
                .as_deref()
                .filter(|n| !paths::same(n, &lib.old_dir))
            {
                match std::str::from_utf8(&data) {
                    Ok(t) => data = paths::replace_folder(t, &lib.old_dir, new).into_bytes(),
                    Err(_) => report.notes.push(format!(
                        "{} was restored without updating its path",
                        entry.rel
                    )),
                }
            }
        }
        progress(&entry.rel);
        let target = sys.folder(entry.root).join(&entry.rel);
        // The user's own files may be newer than the backup.
        if entry.root == FileRoot::UserDocuments && target.exists() {
            continue;
        }
        let result = target
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::write(&target, &data));
        match result {
            Ok(()) if entry.activation => report.activation_files += 1,
            Ok(()) if entry.root.is_settings() => report.settings_files += 1,
            Ok(()) => {}
            Err(e) => {
                failed.extend(lib_name);
                report
                    .errors
                    .push(format!("Could not write {}: {e}", target.display()));
            }
        }
    }
    if rebuilt {
        report.notes.push(
            "Some libraries moved, so Kontakt's browser database was not restored. Kontakt builds a new one the first time it opens.".into(),
        );
    }
    if !unmatched.is_empty() {
        report.notes.push(format!(
            "These product records have no matching library entry, so they were not restored: {}",
            unmatched.join(", ")
        ));
    }
    report.restored = chosen
        .iter()
        .filter(|l| !failed.contains(l.name.as_str()))
        .map(|l| l.name.clone())
        .collect();
    Ok(report)
}

/// The same key with every path inside the library's old folder pointing to the new one.
pub(crate) fn repoint(key: &RegKey, old: &str, new: &str) -> RegKey {
    if paths::same(old, new) {
        return key.clone();
    }
    let values = key
        .values
        .iter()
        .map(|v| match v.as_text() {
            Some(t) => {
                let changed = paths::replace_folder(&t, old, new);
                if changed == t {
                    v.clone()
                } else {
                    v.with_text(&changed)
                }
            }
            None => v.clone(),
        })
        .collect();
    RegKey {
        values,
        ..key.clone()
    }
}
