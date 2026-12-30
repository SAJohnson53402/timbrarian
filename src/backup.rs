// Copyright (C) 2026 Shawn Johnson
// SPDX-License-Identifier: GPL-3.0-only

//! Collects the records and saves them as one zip file.

use crate::{
    model::*,
    paths, registry, report, scan,
    system::System,
    vendor::{self, Edits},
};
use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Local, NaiveDateTime};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};
use walkdir::WalkDir;
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

/// Folder created on the library drive to hold the backups.
pub const FOLDER: &str = "_Timbrarian";
/// Its names in version 1.0, and while the app was called Timbrary and NI Library Keeper.
pub const OLD_FOLDERS: [&str; 3] = ["Timbrarian", "Timbrary", "NI Library Keeper"];
/// Start of the names of the copies made before each restore.
const SAFETY: &str = "before-restore";
const MANIFEST: &str = "backup.json";
pub const REPORT: &str = "report.html";
const MAX_FILE: u64 = 1 << 30;

/// Whether a key describes something put in place by an installer, such as Kontakt itself.
fn is_program(key: &RegKey, content_dir: Option<&str>) -> bool {
    key.values.iter().any(|v| {
        let name = v.name.to_lowercase();
        let dir = v.as_text().unwrap_or_default();
        name.starts_with("install")
            && name.ends_with("dir")
            && !dir.trim().is_empty()
            && !content_dir.is_some_and(|c| paths::same(c, &dir))
    })
}

/// Splits the registered products into libraries (content only) and programs (need an installer).
pub fn classify(registry: &[RegKey]) -> (Vec<Library>, Vec<String>) {
    let mut content: BTreeMap<String, Library> = BTreeMap::new();
    let mut programs: BTreeMap<String, String> = BTreeMap::new();
    for key in registry
        .iter()
        .filter(|k| k.root.is_ni() && !k.path.is_empty() && !k.path.contains('\\'))
    {
        let id = key.path.to_lowercase();
        let dir = key
            .values
            .iter()
            .find(|v| v.name.eq_ignore_ascii_case("ContentDir"))
            .and_then(RegValue::as_text);
        if is_program(key, dir.as_deref()) {
            programs.insert(id.clone(), key.path.clone());
        }
        if let Some(dir) = dir.filter(|d| !d.trim().is_empty()) {
            content.entry(id).or_insert(Library {
                name: key.path.clone(),
                content_dir: dir,
                vendor: None,
            });
        }
    }
    content.retain(|id, _| !programs.contains_key(id));
    (
        content.into_values().collect(),
        programs.into_values().collect(),
    )
}

/// Native Access keeps its sign-in and session state under this name. It is never backed up.
fn is_native_access(path: &str) -> bool {
    path.split(['\\', '/'])
        .next()
        .is_some_and(|p| p.to_lowercase().starts_with("native access"))
}

pub fn read_registry(sys: &System, warnings: &mut Vec<String>) -> Vec<RegKey> {
    RegRoot::ALL
        .into_iter()
        .flat_map(|r| registry::read_tree(sys, r, warnings))
        .filter(|k| !(k.root.is_ni() && is_native_access(&k.path)))
        .collect()
}

/// Why a file is in the backup.
#[derive(Clone, Copy, PartialEq)]
enum Group {
    /// Library records and settings.
    Normal,
    Activation,
}

/// Instruments, samples and installers. The backup records where they are and leaves them there.
const CONTENT: [&str; 23] = [
    "nki", "nkm", "nkb", "ncw", "nkx", "nks", "nkc", "nkr", "nicnt", "wav", "aif", "aiff", "flac",
    "mp3", "ogg", "rx2", "iso", "zip", "rar", "7z", "msi", "dmg", "pkg",
];

fn is_content(rel: &str) -> bool {
    rel.rsplit_once('.')
        .is_some_and(|(_, e)| CONTENT.contains(&e.to_lowercase().as_str()))
}

/// Logs, crash reports and caches, which are of no use on another day.
fn is_disposable(lower: &str) -> bool {
    lower.ends_with(".log")
        || lower.ends_with(".dmp")
        || lower
            .split('/')
            .any(|p| p.contains("cache") || p == "logs" || p.starts_with("crash"))
}

fn group(root: FileRoot, rel: &str) -> Option<Group> {
    let lower = rel.to_lowercase();
    let normal = match root {
        FileRoot::InstalledProducts => lower.ends_with(".json"),
        FileRoot::ServiceCenter | FileRoot::ServiceCenter32 => {
            lower.ends_with(".xml")
                && !matches!(lower.as_str(), "nativeaccess.xml" | "native access.xml")
        }
        FileRoot::LocalSettings | FileRoot::RoamingSettings => {
            !is_native_access(rel) && !lower.split('/').any(|p| p == "ras3")
        }
        FileRoot::Ntk | FileRoot::PublicDocuments | FileRoot::UserDocuments => false,
        FileRoot::MacPreferences | FileRoot::MacUserPreferences => {
            const START: &str = "com.native-instruments.";
            match lower.strip_prefix(START) {
                Some(product) if lower.ends_with(".plist") && !is_native_access(product) => true,
                _ => return None,
            }
        }
    };
    if is_disposable(&lower)
        || (root == FileRoot::PublicDocuments && lower.starts_with("installed_products/"))
    {
        None
    } else if normal {
        Some(Group::Normal)
    } else {
        Some(Group::Activation)
    }
}

/// Whether a file is one of the records that tell NI software which products are installed.
pub(crate) fn is_product_record(root: FileRoot, rel: &str) -> bool {
    matches!(
        root,
        FileRoot::InstalledProducts | FileRoot::ServiceCenter | FileRoot::ServiceCenter32
    ) && group(root, rel) == Some(Group::Normal)
}

/// Programs are left to their installers, and a backup file is never a way to plant one.
pub(crate) fn is_executable(rel: &str) -> bool {
    let ext = rel
        .rsplit_once('.')
        .map(|(_, e)| e.trim_end_matches([' ', '.']).to_lowercase())
        .unwrap_or_default();
    [
        "exe", "dll", "sys", "com", "scr", "bat", "cmd", "ps1", "vbs", "js", "lnk", "vst3", "ocx",
        "cpl",
    ]
    .contains(&ext.as_str())
}

/// The registry records as a file that Windows itself can import, without this app.
fn reg_file(sys: &System, activation: bool, warnings: &mut Vec<String>) -> Vec<u8> {
    let mut text = String::from("\u{feff}Windows Registry Editor Version 5.00\r\n");
    for root in RegRoot::ALL {
        for key in registry::read_tree(sys, root, warnings) {
            if !activation && root.is_ni() && is_native_access(&key.path) {
                continue;
            }
            text += &registry::to_reg_text(&key);
        }
    }
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// Collects and writes a backup under a name that passed [`check_name`]. Returns the zip path and what it holds.
pub fn create(
    sys: &System,
    locations: &[PathBuf],
    destination: &Path,
    name: &str,
    activation: bool,
    edits: &Edits,
    progress: &dyn Fn(&str),
) -> Result<(PathBuf, Backup)> {
    let name = check_name(name)?;
    ensure!(
        !destination.join(&name).exists(),
        "There is already a backup or folder named {name}. Choose another name."
    );
    progress("Searching the chosen locations");
    let mut folders = locations.to_vec();
    folders.extend(
        sys.standard_plugin_folders()
            .into_iter()
            .filter(|f| f.is_dir()),
    );
    let found = scan::scan(&folders, progress);
    let mut warnings = found.warnings;
    write(
        sys,
        locations,
        found.items,
        &found.library_folders,
        found.unrecognized,
        &mut warnings,
        destination,
        &name,
        activation,
        Some(edits),
        progress,
    )
}

/// Saves the current records without a search. Made before each restore.
pub fn create_safety_copy(
    sys: &System,
    destination: &Path,
    progress: &dyn Fn(&str),
) -> Result<PathBuf> {
    Ok(write(
        sys,
        &[],
        Vec::new(),
        &[],
        Vec::new(),
        &mut Vec::new(),
        destination,
        &format!("{SAFETY}-{}", Local::now().format("%Y-%m-%d-%H%M%S")),
        true,
        None,
        progress,
    )?
    .0)
}

#[allow(clippy::too_many_arguments)]
fn write(
    sys: &System,
    locations: &[PathBuf],
    items: Vec<Item>,
    library_folders: &[PathBuf],
    unrecognized: Vec<PathBuf>,
    warnings: &mut Vec<String>,
    destination: &Path,
    name: &str,
    activation: bool,
    edits: Option<&Edits>,
    progress: &dyn Fn(&str),
) -> Result<(PathBuf, Backup)> {
    progress("Reading the library records");
    let registry = read_registry(sys, warnings);
    let (mut libraries, programs) = classify(&registry);
    if edits.is_some() {
        for l in &mut libraries {
            progress(&l.content_dir);
            l.vendor = vendor::of_library(sys, &l.name, Path::new(&l.content_dir));
        }
    }
    let created = Local::now();
    let folder = destination.join(name);
    fs::create_dir_all(&folder)
        .with_context(|| format!("Could not create {}", folder.display()))?;
    let target = folder.join(format!("{name}.zip"));
    // Written under another name first, so an interrupted backup never looks like a finished one.
    let partial = target.with_extension("partial");
    let mut zip = ZipWriter::new(
        File::create(&partial)
            .with_context(|| format!("Could not create {}", partial.display()))?,
    );
    let options = SimpleFileOptions::default();

    let mut files = Vec::new();
    let content_dirs: Vec<String> = libraries
        .iter()
        .map(|l| paths::normalize(&l.content_dir).to_lowercase())
        .collect();
    for root in FileRoot::ALL {
        let folder = sys.folder(root);
        if !folder.is_dir() {
            continue;
        }
        // A library folder can be inside one of these folders. Its contents stay where they are.
        let depth = if root.is_shared() { 1 } else { usize::MAX };
        let walk = WalkDir::new(&folder)
            .max_depth(depth)
            .into_iter()
            .filter_entry(|e| {
                !e.file_type().is_dir()
                    || !content_dirs
                        .contains(&paths::normalize(&e.path().to_string_lossy()).to_lowercase())
            });
        for entry in walk {
            let entry = match entry {
                Ok(e) => e,
                Err(e) => {
                    warnings.push(format!("Could not read: {e}"));
                    continue;
                }
            };
            if !entry.file_type().is_file() {
                continue;
            }
            let Ok(rel) = entry.path().strip_prefix(&folder) else {
                continue;
            };
            let rel = rel.to_string_lossy().replace('\\', "/");
            let Some(group) = group(root, &rel) else {
                continue;
            };
            let is_activation = group == Group::Activation;
            if is_activation && (!activation || is_content(&rel)) {
                continue;
            }
            progress(&rel);
            let data = match entry.metadata() {
                Ok(m) if m.len() > MAX_FILE => {
                    Err(format!("it is larger than {} MB", MAX_FILE >> 20))
                }
                _ => fs::read(entry.path()).map_err(|e| e.to_string()),
            };
            match data {
                Ok(data) => {
                    let stored = format!("files/{root:?}/{rel}");
                    zip.start_file(&stored, options)?;
                    zip.write_all(&data)?;
                    files.push(FileEntry {
                        root,
                        rel,
                        stored,
                        size: data.len() as u64,
                        activation: is_activation,
                    });
                }
                Err(why) => warnings.push(format!("Skipped {}: {why}", entry.path().display())),
            }
        }
    }

    let unregistered = unregistered(library_folders, &libraries);
    let backup = Backup {
        format_version: FORMAT_VERSION,
        platform: Platform::HERE,
        created,
        locations: locations.to_vec(),
        libraries,
        programs,
        unregistered,
        items,
        registry,
        files,
        unrecognized,
        vendor_edits: edits.cloned().unwrap_or_default(),
        warnings: std::mem::take(warnings),
    };
    if cfg!(windows) {
        let registry_file = reg_file(sys, activation, &mut Vec::new());
        zip.start_file("registry.reg", options)?;
        zip.write_all(&registry_file)?;
    }
    zip.start_file("locations.csv", options)?;
    zip.write_all(csv(&backup).as_bytes())?;
    let report = report::html(&backup);
    zip.start_file(REPORT, options)?;
    zip.write_all(report.as_bytes())?;
    zip.start_file(MANIFEST, options)?;
    zip.write_all(&serde_json::to_vec_pretty(&backup)?)?;
    zip.finish()?.sync_all()?;
    fs::rename(&partial, &target)?;
    // Read it back now, while the originals still exist.
    let check = load(&target).context("The new backup could not be read back")?;
    ensure!(
        check.registry == backup.registry && check.files == backup.files,
        "The new backup does not match what was read"
    );
    // Copies for reading without opening the zip. The backup is already complete without them.
    let _ = fs::write(folder.join(REPORT), report);
    let _ = fs::write(folder.join("locations.csv"), csv(&backup));
    Ok((target, backup))
}

pub fn load(path: &Path) -> Result<Backup> {
    let mut zip = open(path)?;
    let mut text = String::new();
    zip.by_name(MANIFEST)
        .context("This is not a Timbrarian backup")?
        .read_to_string(&mut text)?;
    let backup: Backup = serde_json::from_str(&text).context("The backup is damaged")?;
    ensure!(
        backup.format_version <= FORMAT_VERSION,
        "This backup was made by a newer version of the app"
    );
    ensure!(
        backup.platform == Platform::HERE,
        "This backup was made on {}. NI's records are different there, so it can't be used here",
        match backup.platform {
            Platform::Windows => "a Windows PC",
            Platform::Mac => "a Mac",
        }
    );
    Ok(backup)
}

pub(crate) fn open(path: &Path) -> Result<ZipArchive<File>> {
    let file = File::open(path).with_context(|| format!("Could not open {}", path.display()))?;
    ZipArchive::new(file).with_context(|| format!("{} is not a valid backup", path.display()))
}

/// The folder that holds all backups, for one of them. Before version 0.4 the zip files were
/// directly in it.
pub fn home(zip: &Path) -> Option<PathBuf> {
    let folder = zip.parent()?;
    let in_own_folder = folder.file_name() == zip.file_stem() || folder.join(REPORT).is_file();
    if in_own_folder {
        folder.parent()
    } else {
        Some(folder)
    }
    .map(Path::to_path_buf)
}

/// Where new backups go after an earlier one: the same place, under the app's present name.
pub fn next_home(zip: &Path) -> Option<PathBuf> {
    let home = home(zip)?;
    let old = home
        .file_name()
        .is_some_and(|n| OLD_FOLDERS.iter().any(|old| n.eq_ignore_ascii_case(old)));
    Some(if old {
        home.with_file_name(FOLDER)
    } else {
        home
    })
}

/// The name a backup gets when the user doesn't choose one.
pub fn default_name(now: DateTime<Local>) -> String {
    format!("backup-{}", now.format("%Y-%m-%d-%H%M%S"))
}

/// Checks a name for a new backup, and removes what Windows would drop from it.
pub fn check_name(name: &str) -> Result<String> {
    let name = name.trim();
    let end = name.len().saturating_sub(4);
    let name = match name.get(end..) {
        Some(e) if e.eq_ignore_ascii_case(".zip") => &name[..end],
        _ => name,
    }
    .trim_end_matches(['.', ' ']);
    ensure!(!name.is_empty(), "Enter a name for the backup");
    ensure!(
        !name
            .chars()
            .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c)),
        r#"The backup name can't have any of these: < > : " / \ | ? *"#
    );
    // The name is used twice in the path, for the folder and for the zip file.
    ensure!(name.chars().count() <= 80, "The backup name is too long");
    let first = name.split('.').next().unwrap_or_default().trim_end();
    let device = ["CON", "PRN", "AUX", "NUL"]
        .iter()
        .any(|d| first.eq_ignore_ascii_case(d))
        || (first.chars().count() == 4
            && first
                .get(..3)
                .is_some_and(|f| f.eq_ignore_ascii_case("COM") || f.eq_ignore_ascii_case("LPT")));
    ensure!(!device, "Windows doesn't allow this backup name");
    ensure!(
        !name.to_lowercase().starts_with(SAFETY),
        "Names that start with \"{SAFETY}\" are for the copies made before a restore"
    );
    Ok(name.into())
}

/// When a backup was made: from its default name, or else from what is in it.
pub fn made(zip: &Path) -> Option<DateTime<Local>> {
    #[derive(serde::Deserialize)]
    struct Head {
        created: DateTime<Local>,
    }
    let name = zip.file_stem()?.to_string_lossy();
    let from_name = name
        .strip_prefix("backup-")
        .and_then(|d| NaiveDateTime::parse_from_str(d, "%Y-%m-%d-%H%M%S").ok())
        .and_then(|d| d.and_local_timezone(Local).earliest());
    from_name.or_else(|| {
        let mut zip = open(zip).ok()?;
        let manifest = zip.by_name(MANIFEST).ok()?;
        let head: Head = serde_json::from_reader(std::io::BufReader::new(manifest)).ok()?;
        Some(head.created)
    })
}

/// Whether a zip file under any name is a backup. Copies made before a restore don't count.
fn is_backup(zip: &Path) -> bool {
    let named = |start: &str| {
        zip.file_name()
            .is_some_and(|n| n.to_string_lossy().to_lowercase().starts_with(start))
    };
    !named(SAFETY)
        && (named("backup-") || open(zip).is_ok_and(|z| z.index_for_name(MANIFEST).is_some()))
}

/// Backups in the app's folder at the root of a drive or chosen location, newest first.
pub fn find_backups(folders: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = BTreeSet::new();
    let places = |f: &PathBuf| {
        let names = std::iter::once(FOLDER).chain(OLD_FOLDERS);
        let mut all: Vec<PathBuf> = names.map(|n| f.join(n)).collect();
        all.push(f.clone());
        all
    };
    let list = |folder: &Path| {
        let entries = fs::read_dir(folder).into_iter().flatten().flatten();
        entries.map(|e| e.path()).collect::<Vec<_>>()
    };
    let is_zip = |p: &Path| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"));
    for folder in folders.iter().flat_map(places) {
        for path in list(&folder) {
            let zips = if !path.is_dir() {
                vec![path]
            } else if paths::volume_root(&folder) != folder {
                // The user may have renamed the backup's folder, or only the zip file.
                list(&path)
            } else {
                // Not every folder on the drive is searched for zip files.
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                vec![path.join(format!("{name}.zip"))]
            };
            let zips = zips.into_iter().filter(|z| is_zip(z) && z.is_file());
            out.extend(zips.filter(|z| is_backup(z)));
        }
    }
    let mut out: Vec<PathBuf> = out.into_iter().collect();
    out.sort_by_cached_key(|z| std::cmp::Reverse(made(z)));
    out
}

impl Backup {
    /// Who made a library, and how that is known.
    pub fn library_vendor<'a>(&'a self, l: &'a Library) -> Option<(&'a str, vendor::Source)> {
        let key = vendor::folder_key(Path::new(&l.content_dir));
        self.vendor_edits.shown(&key, l.vendor.as_ref())
    }

    pub fn item_vendor<'a>(&'a self, i: &'a Item) -> Option<(&'a str, vendor::Source)> {
        self.vendor_edits
            .shown(&vendor::item_key(i), i.vendor.as_ref())
    }
}

/// Every location in the backup, for Excel.
pub fn csv(backup: &Backup) -> String {
    let quote = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
    let vendor = |v: Option<(&str, vendor::Source)>| match v {
        Some((name, source)) => format!("{},{}", quote(name), source.label()),
        None => ",".into(),
    };
    // The byte order mark makes Excel read accented names correctly.
    let mut out = String::from("\u{feff}Type,Name,Vendor,Vendor from,Location,Files\r\n");
    for l in &backup.libraries {
        out += &format!(
            "NI library,{},{},{},\r\n",
            quote(&l.name),
            vendor(backup.library_vendor(l)),
            quote(&l.content_dir)
        );
    }
    for i in &backup.items {
        let count = if i.kind.is_folder() {
            i.count.to_string()
        } else {
            String::new()
        };
        out += &format!(
            "{},{},{},{},{count}\r\n",
            i.kind.label(),
            quote(&i.name),
            vendor(backup.item_vendor(i)),
            quote(&i.path.display().to_string())
        );
    }
    out
}

/// Library folders in `found` that no registered library points to.
fn unregistered(found: &[PathBuf], libraries: &[Library]) -> Vec<PathBuf> {
    found
        .iter()
        .filter(|f| {
            !libraries
                .iter()
                .any(|l| paths::same(&l.content_dir, &f.to_string_lossy()))
        })
        .cloned()
        .collect()
}
