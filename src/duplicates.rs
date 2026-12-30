// Copyright (C) 2026 Shawn Johnson
// SPDX-License-Identifier: GPL-3.0-only

//! Finds copies of the same Kontakt library, and archives or deletes the ones the user picks.
//!
//! This is the only part of the app that changes instrument files. A copy is deleted only after
//! every file in it was compared, byte for byte, with the copy that is kept.

use crate::{
    backup::read_registry,
    model::RegValue,
    paths, scan,
    system::System,
    vendor::{self, Vendor},
};
use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, Local};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs::{self, File},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::SystemTime,
};
use walkdir::WalkDir;

const SAMPLES: [&str; 9] = [
    "ncw", "nkx", "nks", "nkc", "wav", "aif", "aiff", "flac", "ogg",
];
/// Files Windows and macOS add to folders by themselves.
const CLUTTER: [&str; 3] = ["desktop.ini", "thumbs.db", ".ds_store"];

#[derive(Clone, Debug, Default)]
pub(crate) struct Inventory {
    /// Lower-case relative path, then the real relative path and size.
    pub(crate) files: BTreeMap<String, (PathBuf, u64)>,
    clutter: Vec<PathBuf>,
    newest: Option<SystemTime>,
    /// The folder holds the samples its instruments need.
    complete: bool,
    library_file: Option<String>,
    /// Why this folder must not be changed.
    pub(crate) problem: Option<String>,
}

pub(crate) fn inventory(folder: &Path) -> Inventory {
    let mut inv = Inventory::default();
    for entry in WalkDir::new(folder) {
        let entry = match entry {
            Ok(e) => e,
            Err(e) => {
                inv.problem = Some(format!("Part of the folder can't be read: {e}"));
                continue;
            }
        };
        if entry.path_is_symlink() {
            inv.problem = Some("The folder contains a link to another folder".into());
            continue;
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let Ok(rel) = entry.path().strip_prefix(folder).map(Path::to_path_buf) else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if CLUTTER.contains(&name.as_str()) {
            inv.clutter.push(rel);
            continue;
        }
        let ext = name.rsplit_once('.').map(|(_, e)| e).unwrap_or_default();
        inv.complete |= SAMPLES.contains(&ext) || ext == "nicnt";
        if ext == "nicnt" && entry.depth() == 1 {
            inv.library_file = Some(name.clone());
        }
        match entry.metadata() {
            Ok(m) => {
                inv.newest = inv.newest.max(m.modified().ok());
                inv.files
                    .insert(rel.to_string_lossy().to_lowercase(), (rel, m.len()));
            }
            Err(e) => inv.problem = Some(format!("A file can't be read: {e}")),
        }
    }
    inv
}

impl Inventory {
    fn same_as(&self, other: &Self) -> bool {
        self.files.len() == other.files.len()
            && self
                .files
                .iter()
                .zip(&other.files)
                .all(|(a, b)| a.0 == b.0 && a.1.1 == b.1.1)
    }

    fn signature(&self) -> Vec<(&str, u64)> {
        self.files.iter().map(|(k, v)| (k.as_str(), v.1)).collect()
    }

    /// Whether at least half the files of the smaller folder are also in the other one.
    fn overlaps(&self, other: &Self) -> bool {
        let (small, big) = if self.files.len() <= other.files.len() {
            (self, other)
        } else {
            (other, self)
        };
        let shared = small
            .files
            .keys()
            .filter(|k| big.files.contains_key(*k))
            .count();
        shared > 0 && shared * 2 >= small.files.len()
    }
}

/// How a copy compares with the one that is kept, by file names and sizes.
#[derive(Clone, Debug, PartialEq)]
pub enum Match {
    Same,
    /// Everything in this copy is in the kept copy, which has more.
    Contained,
    Different {
        only_here: usize,
        other_size: usize,
    },
}

#[derive(Clone, Debug)]
pub struct Copy {
    pub path: PathBuf,
    pub bytes: u64,
    pub files: usize,
    pub newest: Option<DateTime<Local>>,
    /// Native Instruments software is set up to use this folder.
    pub registered: bool,
    inv: Inventory,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Leave,
    Archive,
    Delete,
}

#[derive(Clone, Debug)]
pub struct Set {
    pub name: String,
    pub copies: Vec<Copy>,
    pub vendor: Option<Vendor>,
    /// Index of the copy to keep.
    pub keep: usize,
    pub actions: Vec<Action>,
}

impl Set {
    pub fn compare(&self, i: usize) -> Match {
        let (kept, this) = (&self.copies[self.keep].inv, &self.copies[i].inv);
        if this.same_as(kept) {
            return Match::Same;
        }
        let only_here = this
            .files
            .keys()
            .filter(|k| !kept.files.contains_key(*k))
            .count();
        let other_size = this
            .files
            .iter()
            .filter(|(k, v)| kept.files.get(*k).is_some_and(|o| o.1 != v.1))
            .count();
        if only_here + other_size == 0 {
            Match::Contained
        } else {
            Match::Different {
                only_here,
                other_size,
            }
        }
    }

    /// The copies in the order to show them: the one to keep, then the rest from new to old.
    pub fn order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.copies.len()).collect();
        order.sort_by_key(|&i| (i != self.keep, std::cmp::Reverse(self.copies[i].newest)));
        order
    }

    /// Chooses Archive for every copy but the one to keep. Returns how many can't be archived.
    pub fn archive_all(&mut self) -> usize {
        let mut skipped = 0;
        for i in (0..self.copies.len()).filter(|&i| i != self.keep) {
            if self.archive_block(i).is_none() {
                self.actions[i] = Action::Archive;
            } else {
                self.actions[i] = Action::Leave;
                skipped += 1;
            }
        }
        skipped
    }

    /// Why a copy can't be archived. `None` when it can.
    pub fn archive_block(&self, i: usize) -> Option<String> {
        if i == self.keep {
            return Some("This is the copy you keep".into());
        }
        if self.copies[i].registered {
            return Some("Native Instruments software uses this copy. To remove it, first point the library to another copy in Native Access".into());
        }
        self.copies[i].inv.problem.clone()
    }

    /// Why a copy can't be deleted. `None` when it can.
    pub fn delete_block(&self, i: usize) -> Option<String> {
        self.archive_block(i).or_else(|| {
            if let Match::Different { .. } = self.compare(i) {
                Some("Some files here are not in the copy you keep. You can archive it instead".into())
            } else if !self.copies[i].inv.complete {
                Some("The samples for these instruments are in another folder. You can archive it instead".into())
            } else {
                None
            }
        })
    }

    /// Changes which copy is kept and drops the actions that are no longer allowed.
    pub fn set_keep(&mut self, keep: usize) {
        self.keep = keep;
        for i in 0..self.copies.len() {
            let allowed = match self.actions[i] {
                Action::Leave => true,
                Action::Archive => self.archive_block(i).is_none(),
                Action::Delete => self.delete_block(i).is_none(),
            };
            if !allowed {
                self.actions[i] = Action::Leave;
            }
        }
    }
}

pub(crate) fn lower(path: &Path) -> PathBuf {
    PathBuf::from(paths::normalize(&path.to_string_lossy()).to_lowercase())
}

pub(crate) fn inside(path: &Path, folder: &Path) -> bool {
    lower(path).starts_with(lower(folder))
}

pub(crate) fn overlap(a: &Path, b: &Path) -> bool {
    inside(a, b) || inside(b, a)
}

/// Every content folder named in the registry, for any user or program version.
fn registered_folders(sys: &System) -> Result<Vec<PathBuf>> {
    let mut warnings = Vec::new();
    let folders = read_registry(sys, &mut warnings)
        .iter()
        .filter(|k| k.root.is_ni())
        .flat_map(|k| &k.values)
        .filter(|v| v.name.eq_ignore_ascii_case("ContentDir"))
        .filter_map(RegValue::as_text)
        .filter(|d| !d.trim().is_empty())
        .map(PathBuf::from)
        .collect();
    ensure!(
        warnings.is_empty(),
        "The list of registered libraries could not be read: {}",
        warnings.join("; ")
    );
    Ok(folders)
}

/// Whether a registered folder is this folder, under any drive letter.
fn uses(registered: &[PathBuf], path: &Path) -> bool {
    let real = fs::canonicalize(path);
    registered.iter().any(|r| {
        overlap(r, path)
            || fs::canonicalize(r).is_ok_and(|r| real.as_ref().is_ok_and(|p| overlap(&r, p)))
    })
}

pub(crate) fn stopped(stop: &AtomicBool) -> Result<()> {
    ensure!(!stop.load(Ordering::Relaxed), "Stopped");
    Ok(())
}

/// Finds libraries that are in more than one place.
pub fn find(
    sys: &System,
    locations: &[PathBuf],
    progress: &dyn Fn(&str),
    stop: &AtomicBool,
) -> Result<Vec<Set>> {
    progress("Looking for libraries");
    let registered = registered_folders(sys)?;
    let found = scan::scan_libraries(locations, progress, stop);
    stopped(stop)?;

    let marked: BTreeSet<PathBuf> = found.library_folders.into_iter().collect();
    // A drive, a chosen location, or a folder that programs live in is never one library. The
    // exception is a chosen folder that is marked as a library itself.
    let allowed = |p: &Path| {
        p.parent().is_some()
            && p.file_name().is_some()
            && !locations
                .iter()
                .any(|l| inside(l, p) && !(lower(l) == lower(p) && marked.contains(p)))
            && !sys.program_folders().iter().any(|f| overlap(p, f))
    };
    let mut folders: BTreeSet<PathBuf> = marked.clone();
    folders.extend(found.items.into_iter().map(|i| i.path));
    folders.retain(|p| allowed(p));
    // The same folder can be reached through two drive letters. It is one copy, not two. Use the
    // path that NI software uses, or else the one in the first location.
    let place = |p: &Path| {
        locations
            .iter()
            .position(|l| inside(p, l))
            .unwrap_or(usize::MAX)
    };
    let mut ordered: Vec<PathBuf> = folders.into_iter().collect();
    ordered.sort_by_cached_key(|p| {
        (
            !registered.iter().any(|r| overlap(r, p)),
            place(p),
            p.clone(),
        )
    });
    let mut real = HashSet::new();
    let folders: BTreeSet<PathBuf> = ordered
        .into_iter()
        .filter(|p| fs::canonicalize(p).is_ok_and(|c| real.insert(lower(&c))))
        .collect();
    // A folder that holds other libraries is a collection.
    let folders: Vec<PathBuf> = folders
        .iter()
        .filter(|p| !folders.iter().any(|o| o != *p && o.starts_with(p)))
        .cloned()
        .collect();

    let mut units: Vec<(PathBuf, Inventory)> = Vec::new();
    for f in folders {
        stopped(stop)?;
        progress(&f.display().to_string());
        let inv = inventory(&f);
        if !inv.files.is_empty() {
            units.push((f, inv));
        }
    }
    widen(&mut units, |p| {
        allowed(p) && !marked.iter().any(|m| m.starts_with(p))
    });

    // Join the folders that are copies of each other.
    let mut group: Vec<usize> = (0..units.len()).collect();
    let mut buckets: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, (path, inv)) in units.iter().enumerate() {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        buckets.entry(format!("name:{name}")).or_default().push(i);
        buckets
            .entry(format!("same:{:?}", inv.signature()))
            .or_default()
            .push(i);
        if let Some(f) = &inv.library_file {
            buckets.entry(format!("library:{f}")).or_default().push(i);
        }
    }
    for (key, members) in &buckets {
        for (n, &a) in members.iter().enumerate() {
            for &b in &members[n + 1..] {
                if !key.starts_with("name:") || units[a].1.overlaps(&units[b].1) {
                    let (from, to) = (group[b], group[a]);
                    group
                        .iter_mut()
                        .filter(|g| **g == from)
                        .for_each(|g| *g = to);
                }
            }
        }
    }

    let mut sets: BTreeMap<usize, Vec<Copy>> = BTreeMap::new();
    for ((path, inv), g) in units.into_iter().zip(group) {
        sets.entry(g).or_default().push(Copy {
            registered: uses(&registered, &path),
            bytes: inv.files.values().map(|f| f.1).sum(),
            files: inv.files.len(),
            newest: inv.newest.map(DateTime::from),
            path,
            inv,
        });
    }
    let mut sets: Vec<Set> = sets
        .into_values()
        .filter(|c| c.len() > 1)
        .map(|mut copies| {
            copies.sort_by_key(|c| {
                (
                    !c.registered,
                    std::cmp::Reverse(c.files),
                    place(&c.path),
                    c.path.clone(),
                )
            });
            Set {
                vendor: copies.iter().find_map(|c| vendor::of_folder(&c.path)),
                name: copies[0]
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                actions: vec![Action::Leave; copies.len()],
                // The best copy to keep comes first.
                keep: 0,
                copies,
            }
        })
        .collect();
    sets.sort_by_cached_key(|s| {
        let newest = s.copies.iter().map(|c| c.newest).max();
        (std::cmp::Reverse(newest), s.name.to_lowercase())
    });
    Ok(sets)
}

/// Instrument folders without their samples are part of a library. When the folders around them
/// are copies too, use those, so that a library is never cut in two.
fn widen(units: &mut Vec<(PathBuf, Inventory)>, allowed: impl Fn(&Path) -> bool) {
    const LEVELS: usize = 4;
    for _ in 0..LEVELS {
        let mut parents: Vec<(PathBuf, Inventory)> = Vec::new();
        for (path, inv) in units.iter() {
            let has_copy = units.iter().any(|(p, i)| p != path && i.same_as(inv));
            let Some(parent) = path
                .parent()
                .filter(|p| !inv.complete && has_copy && allowed(p))
            else {
                continue;
            };
            if !parents.iter().any(|(p, _)| p == parent) {
                parents.push((parent.into(), inventory(parent)));
            }
        }
        let grown: Vec<(PathBuf, Inventory)> = parents
            .iter()
            .filter(|(p, i)| parents.iter().any(|(o, j)| o != p && i.same_as(j)))
            .cloned()
            .collect();
        if grown.is_empty() {
            return;
        }
        units.retain(|(p, _)| !grown.iter().any(|(g, _)| p.starts_with(g)));
        units.extend(grown);
    }
}

#[derive(Default, Debug)]
pub struct Report {
    pub deleted: Vec<PathBuf>,
    /// Where each archived copy was and is now.
    pub archived: Vec<(PathBuf, PathBuf)>,
    pub freed: u64,
    pub errors: Vec<String>,
}

/// Archives and deletes the chosen copies, one at a time. A copy that fails a check is left alone.
pub fn apply(
    sys: &System,
    sets: &[Set],
    archive_in: &Path,
    progress: &dyn Fn(&str),
    stop: &AtomicBool,
) -> Result<Report> {
    ensure!(
        crate::system::CAN_CHANGE,
        "This version can't change libraries on a Mac yet"
    );
    let mut report = Report::default();
    // One date for the whole run, also when it goes on past midnight.
    let archive_day = archive_in
        .join(scan::ARCHIVE)
        .join(Local::now().format("%Y-%m-%d").to_string());
    let registered = registered_folders(sys)?;
    for set in sets {
        for (i, action) in set.actions.iter().enumerate() {
            if *action == Action::Leave {
                continue;
            }
            if stop.load(Ordering::Relaxed) {
                report
                    .errors
                    .push("Stopped before all copies were done".into());
                return Ok(report);
            }
            let (path, kept) = (&set.copies[i].path, &set.copies[set.keep].path);
            let result = check(set, i, *action, &registered).and_then(|inv| match action {
                Action::Archive => archive(path, &inv, &archive_day, progress, stop).map(|to| {
                    let note = note_origin(&archive_day, path, &to, &inv, "Move the folder back to its original location");
                    if let Err(e) = note {
                        report.errors.push(format!("{} was archived, but its original location could not be written down: {e:#}", path.display()));
                    }
                    Some(to)
                }),
                _ => delete(path, &inv, kept, progress, stop).map(|()| None),
            });
            match result {
                Ok(moved_to) => {
                    let done = if moved_to.is_some() {
                        "Archived"
                    } else {
                        "Deleted"
                    };
                    if let Err(e) = log(archive_in, done, path, moved_to.as_deref(), kept) {
                        report
                            .errors
                            .push(format!("Could not write the log: {e:#}"));
                    }
                    match moved_to {
                        Some(to) => report.archived.push((path.clone(), to)),
                        None => {
                            report.deleted.push(path.clone());
                            report.freed += set.copies[i].bytes;
                        }
                    }
                }
                Err(e) => report.errors.push(format!("{}: {e:#}", path.display())),
            }
        }
    }
    Ok(report)
}

/// Repeats every check on the disk as it is now, since the search may be hours old.
fn check(set: &Set, i: usize, action: Action, registered: &[PathBuf]) -> Result<Inventory> {
    let block = if action == Action::Delete {
        set.delete_block(i)
    } else {
        set.archive_block(i)
    };
    if let Some(why) = block {
        bail!(why);
    }
    let (path, kept) = (&set.copies[i].path, &set.copies[set.keep].path);
    ensure!(path.is_dir(), "The folder is no longer there");
    ensure!(
        kept.is_dir(),
        "The copy you keep, {}, is no longer there",
        kept.display()
    );
    let (real, real_kept) = (fs::canonicalize(path)?, fs::canonicalize(kept)?);
    ensure!(
        !overlap(&real, &real_kept),
        "This is the same folder as the copy you keep, or one is inside the other"
    );
    ensure!(
        !uses(registered, path),
        "Native Instruments software now uses this copy"
    );
    let inv = inventory(path);
    if let Some(p) = &inv.problem {
        bail!(p.clone());
    }
    ensure!(
        inv.same_as(&set.copies[i].inv),
        "The folder changed since the search. Search again"
    );
    Ok(inv)
}

fn delete(
    path: &Path,
    inv: &Inventory,
    kept: &Path,
    progress: &dyn Fn(&str),
    stop: &AtomicBool,
) -> Result<()> {
    let keep = inventory(kept);
    for (n, (key, (rel, _))) in inv.files.iter().enumerate() {
        stopped(stop)?;
        progress(&format!(
            "Comparing {} of {}: {}",
            n + 1,
            inv.files.len(),
            rel.display()
        ));
        let Some((kept_rel, _)) = keep.files.get(key) else {
            bail!(
                "Nothing was deleted, because {} is not in the copy you keep",
                rel.display()
            );
        };
        let (a, b) = (path.join(rel), kept.join(kept_rel));
        ensure!(
            !same_file::is_same_file(&a, &b)?,
            "Nothing was deleted, because both folders hold the same files on disk"
        );
        ensure!(
            same_contents(&a, &b, stop)?,
            "Nothing was deleted, because the contents of {} differ from the copy you keep",
            rel.display()
        );
    }
    remove(path, inv, progress)
}

fn removing_name(path: &Path) -> Result<PathBuf> {
    let mut name = path
        .file_name()
        .context("The folder has no name")?
        .to_os_string();
    name.push(".removing");
    let out = path.with_file_name(name);
    ensure!(!out.exists(), "{} is in the way", out.display());
    Ok(out)
}

/// Fails when another program has one of the files open.
fn ensure_unused(folder: &Path, inv: &Inventory) -> Result<()> {
    for (rel, _) in inv.files.values() {
        let mut options = fs::OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 0);
        options
            .open(folder.join(rel))
            .with_context(|| format!("{} is in use by another program", rel.display()))?;
    }
    Ok(())
}

/// Deletes the listed files, then the folders left empty. Files that are not listed stay.
fn remove(path: &Path, inv: &Inventory, progress: &dyn Fn(&str)) -> Result<()> {
    // Both checks come before the first deletion, so that nothing is half deleted.
    ensure_unused(path, inv).context("Nothing was deleted")?;
    let doomed = removing_name(path)?;
    fs::rename(path, &doomed)
        .context("Nothing was deleted, because the folder is in use or protected")?;
    for rel in inv.files.values().map(|f| &f.0).chain(&inv.clutter) {
        progress(&format!("Deleting {}", rel.display()));
        let file = doomed.join(rel);
        remove_file(&file).with_context(|| {
            format!(
                "Could not delete {}. The rest is in that folder",
                file.display()
            )
        })?;
    }
    for entry in WalkDir::new(&doomed)
        .contents_first(true)
        .into_iter()
        .flatten()
    {
        if entry.file_type().is_dir() {
            // Fails when a file was added meanwhile, which then stays.
            let _ = fs::remove_dir(entry.path());
        }
    }
    ensure!(
        !doomed.exists(),
        "Some files were added while deleting and are still in {}",
        doomed.display()
    );
    Ok(())
}

fn remove_file(file: &Path) -> std::io::Result<()> {
    fs::remove_file(file).or_else(|e| {
        let mut permissions = fs::metadata(file)?.permissions();
        if !permissions.readonly() {
            return Err(e);
        }
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        fs::set_permissions(file, permissions)?;
        fs::remove_file(file)
    })
}

/// Moves a copy to `<archive_day>\<drive>\<old path>`.
fn archive(
    path: &Path,
    inv: &Inventory,
    archive_day: &Path,
    progress: &dyn Fn(&str),
    stop: &AtomicBool,
) -> Result<PathBuf> {
    let target = archive_target(path, archive_day);
    match transfer(path, inv, &target, progress, stop, || Ok(()))? {
        None => Ok(target),
        Some(left) => bail!(
            "The archive copy in {} is complete, but the original is still there: {left}",
            target.display()
        ),
    }
}

/// An unused place for a folder: `<archive_day>\<drive>\<old path>`.
pub(crate) fn archive_target(path: &Path, archive_day: &Path) -> PathBuf {
    let mut target = archive_day.to_path_buf();
    for part in path.components() {
        match part {
            Component::Prefix(p) => {
                let drive: String = p
                    .as_os_str()
                    .to_string_lossy()
                    .chars()
                    .filter(|c| c.is_alphanumeric())
                    .collect();
                target.push(drive);
            }
            Component::Normal(n) => target.push(n),
            _ => {}
        }
    }
    let base = target.clone();
    let mut n = 2;
    while target.exists() {
        let mut name = base.file_name().unwrap_or_default().to_os_string();
        name.push(format!(" ({n})"));
        target = base.with_file_name(name);
        n += 1;
    }
    target
}

/// Moves a folder. `commit` runs when the files are in the new place and before the originals are
/// removed. When it fails, the files stay where they were. Returns why the originals could not be
/// removed, if so.
pub(crate) fn transfer(
    path: &Path,
    inv: &Inventory,
    target: &Path,
    progress: &dyn Fn(&str),
    stop: &AtomicBool,
    commit: impl Fn() -> Result<()>,
) -> Result<Option<String>> {
    ensure!(!target.exists(), "{} is already there", target.display());
    ensure!(
        !inside(target, path),
        "The new folder is inside the old one"
    );
    let parent = target.parent().context("The new folder has no parent")?;
    fs::create_dir_all(parent).with_context(|| format!("Could not create {}", parent.display()))?;
    ensure_unused(path, inv).context("Nothing was moved")?;
    progress(&format!("Moving {}", path.display()));
    // Windows reports a move to another drive in more than one way, so compare the drives too.
    let drive =
        |p: &Path| fs::canonicalize(p).map(|c| c.components().next().map(|d| lower(d.as_ref())));
    let same_drive = drive(path)? == drive(parent)?;
    match fs::rename(path, target) {
        Ok(()) => {
            return match commit() {
                Ok(()) => Ok(None),
                Err(e) => match fs::rename(target, path) {
                    Ok(()) => Err(e.context("Nothing was moved")),
                    Err(back) => Err(e.context(format!(
                        "The files are in {}, because they could not be moved back ({back})",
                        target.display()
                    ))),
                },
            };
        }
        Err(e) if !same_drive || e.kind() == std::io::ErrorKind::CrossesDevices => {}
        Err(e) => {
            return Err(e).context("Nothing was moved, because the folder is in use or protected");
        }
    }
    // Find out now, not after a long copy, whether the original can be removed.
    let probe = removing_name(path)?;
    fs::rename(path, &probe)
        .context("Nothing was moved, because the folder is in use or protected")?;
    fs::rename(&probe, path)
        .with_context(|| format!("The folder is now named {}", probe.display()))?;

    let bytes: u64 = inv.files.values().map(|f| f.1).sum();
    if let Some(free) = crate::system::free_space(parent) {
        ensure!(free > bytes, "There is not enough free space on that drive");
    }
    let copied = inv
        .files
        .values()
        .map(|f| &f.0)
        .chain(&inv.clutter)
        .enumerate()
        .try_for_each(|(n, rel)| {
            stopped(stop)?;
            progress(&format!(
                "Copying {} of {}: {}",
                n + 1,
                inv.files.len(),
                rel.display()
            ));
            let (from, to) = (path.join(rel), target.join(rel));
            fs::create_dir_all(to.parent().unwrap_or(target))?;
            fs::copy(&from, &to).with_context(|| format!("Could not copy {}", from.display()))?;
            ensure!(
                same_contents(&from, &to, stop)?,
                "The copy of {} did not match",
                rel.display()
            );
            Ok(())
        })
        // A program may have opened the library during a long copy.
        .and_then(|()| ensure_unused(path, inv))
        .and_then(|()| commit());
    if let Err(e) = copied {
        // The target was made by this call, so only our own unfinished copy is removed.
        let _ = fs::remove_dir_all(target);
        return Err(e.context("Nothing was moved"));
    }
    Ok(remove(path, inv, progress).err().map(|e| format!("{e:#}")))
}

fn same_contents(a: &Path, b: &Path, stop: &AtomicBool) -> Result<bool> {
    let open = |p: &Path| File::open(p).with_context(|| format!("Could not open {}", p.display()));
    let (mut a, mut b) = (open(a)?, open(b)?);
    if a.metadata()?.len() != b.metadata()?.len() {
        return Ok(false);
    }
    const BLOCK: u64 = 1 << 20;
    let (mut x, mut y) = (Vec::new(), Vec::new());
    loop {
        stopped(stop)?;
        x.clear();
        y.clear();
        (&mut a).take(BLOCK).read_to_end(&mut x)?;
        (&mut b).take(BLOCK).read_to_end(&mut y)?;
        if x != y {
            return Ok(false);
        }
        if x.is_empty() {
            return Ok(true);
        }
    }
}

/// Name of the text file in each dated archive folder.
pub const ORIGINS: &str = "Original locations.txt";

/// Adds an archived copy, and where each of its files came from, to the text file of that day.
pub(crate) fn note_origin(
    archive_day: &Path,
    from: &Path,
    to: &Path,
    inv: &Inventory,
    undo: &str,
) -> Result<()> {
    let file = archive_day.join(ORIGINS);
    let new = !file.exists();
    let mut text = String::new();
    if new {
        text += "\u{feff}Where the files in this archive folder came from.\r\n";
    }
    text += &format!(
        "\r\n{}\r\nArchived: {}\r\nOriginal location: {}\r\nNow in: {}\r\nTo undo: {undo}\r\nOriginal location of each file ({}):\r\n",
        "=".repeat(70),
        Local::now().format("%Y-%m-%d %H:%M"),
        from.display(),
        to.display(),
        inv.files.len() + inv.clutter.len()
    );
    for rel in inv.files.values().map(|f| &f.0).chain(&inv.clutter) {
        text += &format!("{}\r\n", from.join(rel).display());
    }
    let mut out = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)?;
    out.write_all(text.as_bytes())?;
    Ok(())
}

pub(crate) fn log(
    archive_in: &Path,
    done: &str,
    path: &Path,
    moved_to: Option<&Path>,
    kept: &Path,
) -> Result<()> {
    let folder = archive_in.join(scan::ARCHIVE);
    fs::create_dir_all(&folder)?;
    let file = folder.join("log.csv");
    let new = !file.exists();
    let mut out = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)?;
    if new {
        write!(out, "\u{feff}Date,Action,Folder,Moved to,Copy kept\r\n")?;
    }
    let to = moved_to
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    write!(
        out,
        "{},{done},\"{}\",\"{to}\",\"{}\"\r\n",
        Local::now().format("%Y-%m-%d %H:%M"),
        path.display(),
        kept.display()
    )?;
    Ok(())
}
