// Copyright (C) 2026 Shawn Johnson
// SPDX-License-Identifier: GPL-3.0-only

//! Tells who made a library or plug-in: from its own files, or else by a guess from known names.
//! What the user enters wins over both, and is kept by the app. No library or plug-in is changed.

use crate::{
    model::{FileRoot, Item},
    paths,
    system::System,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};
use walkdir::WalkDir;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vendor {
    pub name: String,
    /// From a file or folder name, not from data inside a file.
    pub guess: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// Entered by the user.
    Edited,
    /// Written in the library's or plug-in's own files.
    File,
    Guess,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Self::Edited => "Edited",
            Self::File => "File",
            Self::Guess => "Guess",
        }
    }
}

/// The user's own vendor names, by [`key`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Edits(BTreeMap<String, String>);

/// File that holds the edits, in the app's own folder and next to the backups.
pub const FILE: &str = "vendors.json";

impl Edits {
    pub fn load(file: &Path) -> Option<Self> {
        serde_json::from_slice(&fs::read(file).ok()?).ok()
    }

    pub fn save(&self, file: &Path) -> anyhow::Result<()> {
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        // Written under another name first, so a crash can't leave half a file.
        let partial = file.with_extension("partial");
        fs::write(&partial, serde_json::to_vec_pretty(self)?)?;
        fs::rename(&partial, file)?;
        Ok(())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.values().map(String::as_str)
    }

    pub fn has(&self, key: &str) -> bool {
        self.0.contains_key(key)
    }

    /// Sets the vendor, or with `None` goes back to what was found.
    pub fn set(&mut self, key: &str, name: Option<&str>) {
        match name.map(str::trim).filter(|n| !n.is_empty()) {
            Some(name) => self.0.insert(key.into(), name.into()),
            None => self.0.remove(key),
        };
    }

    /// The vendor to show for something with this key.
    pub fn shown<'a>(&'a self, key: &str, found: Option<&'a Vendor>) -> Option<(&'a str, Source)> {
        if let Some(name) = self.0.get(key) {
            return Some((name, Source::Edited));
        }
        found.map(|v| {
            let source = if v.guess { Source::Guess } else { Source::File };
            (&v.name[..], source)
        })
    }
}

fn file_name(path: &Path) -> Option<String> {
    path.file_name().map(|n| n.to_string_lossy().into_owned())
}

/// What an edit is stored under. It is the folder's own name, so an edit holds for every copy of a
/// library and after a move to another drive.
pub fn folder_key(dir: &Path) -> String {
    let Some(name) = file_name(dir) else {
        return format!("folder:{}", dir.to_string_lossy().to_lowercase());
    };
    // `Kontakt` or `Instruments` says nothing without the folder it is in.
    let above = dir
        .parent()
        .and_then(file_name)
        .filter(|_| is_general(&name));
    match above {
        Some(above) => format!("folder:{above}/{name}"),
        None => format!("folder:{name}"),
    }
    .to_lowercase()
}

/// The VST, VST3, CLAP and AAX forms of one plug-in share a key.
pub fn plugin_key(name: &str) -> String {
    format!("plugin:{}", name.to_lowercase())
}

pub fn item_key(item: &Item) -> String {
    if item.kind.is_folder() {
        folder_key(&item.path)
    } else {
        plugin_key(&item.name)
    }
}

pub fn of_item(item: &Item) -> Option<Vendor> {
    if item.kind.is_folder() {
        of_folder(&item.path)
    } else {
        plugin_company(&item.path)
            .and_then(|c| from_file(&c))
            .or_else(|| guess_plugin(&item.name, &item.path))
    }
}

/// The vendor of a library or a folder with instruments.
pub fn of_folder(dir: &Path) -> Option<Vendor> {
    folder_tag(dir).or_else(|| guess_folder("", dir))
}

/// Like [`of_folder`], for a library that was in `original` before it was archived.
pub fn of_archived(folder: &Path, original: &Path) -> Option<Vendor> {
    folder_tag(folder).or_else(|| guess_folder("", original))
}

/// Like [`of_folder`], for a library that NI software knows by `name`.
pub fn of_library(sys: &System, name: &str, dir: &Path) -> Option<Vendor> {
    folder_tag(dir)
        .or_else(|| {
            // NI keeps a copy of the library's description here.
            [FileRoot::ServiceCenter, FileRoot::ServiceCenter32]
                .into_iter()
                .find_map(|root| {
                    let xml = fs::read(sys.folder(root).join(format!("{name}.xml"))).ok()?;
                    from_file(&company(&xml)?)
                })
        })
        .or_else(|| guess_folder(name, dir))
}

/// Reads at most this much of one file. The data looked for is near the start.
const MOST: u64 = 4 << 20;

fn head(path: &Path) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    File::open(path)
        .ok()?
        .take(MOST)
        .read_to_end(&mut data)
        .ok()?;
    Some(data)
}

/// The vendor named inside the library's `.nicnt` file, or else in one of its first instruments.
fn folder_tag(dir: &Path) -> Option<Vendor> {
    const INSTRUMENTS: usize = 4;
    const ENTRIES: usize = 3000;
    let marker = fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("nicnt"))
        });
    if let Some(vendor) = marker
        .and_then(|p| company(&head(&p)?))
        .and_then(|c| from_file(&c))
    {
        return Some(vendor);
    }
    WalkDir::new(dir)
        .max_depth(5)
        .sort_by_file_name()
        .into_iter()
        .take(ENTRIES)
        .flatten()
        .filter(|e| {
            e.file_type().is_file()
                && e.path().extension().is_some_and(|x| {
                    ["nki", "nkm", "nksn", "nksf"]
                        .iter()
                        .any(|w| x.eq_ignore_ascii_case(w))
                })
        })
        .take(INSTRUMENTS)
        .find_map(|e| from_file(&instrument_vendor(&head(e.path())?)?))
}

fn find(data: &[u8], what: &[u8]) -> Option<usize> {
    data.windows(what.len()).position(|w| w == what)
}

/// `<Company>` in the product description that `.nicnt` and Service Center files hold.
fn company(data: &[u8]) -> Option<String> {
    let start = find(data, b"<Company>")? + b"<Company>".len();
    let rest = &data[start..];
    let text = String::from_utf8_lossy(&rest[..find(rest, b"</Company>")?]);
    Some(
        text.replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&amp;", "&"),
    )
}

/// The vendor field of a Kontakt 5 or later instrument, or of an NKS preset.
fn instrument_vendor(data: &[u8]) -> Option<String> {
    if data.get(12..16) == Some(b"hsin") {
        sound_info_vendor(data)
    } else if data.starts_with(b"RIFF") {
        nks_vendor(data)
    } else {
        None
    }
}

fn u32_at(data: &[u8], at: usize) -> Option<usize> {
    let bytes = data.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?) as usize)
}

/// The sound information block: its type, the block nested in it, then a version and the texts
/// name, author and vendor.
fn sound_info_vendor(data: &[u8]) -> Option<String> {
    let mut at = find(data, b"DSIN\x6c\0\0\0\x01\0\0\0")? + 12;
    at = at.checked_add(u32_at(data, at)?)?;
    // The format's version, and the three parts of the information's own version.
    at = at.checked_add(16)?;
    for _ in 0..2 {
        at = u32_at(data, at)?.checked_mul(2)?.checked_add(at + 4)?;
    }
    let end = u32_at(data, at)?.checked_mul(2)?.checked_add(at + 4)?;
    let units: Vec<u16> = data
        .get(at + 4..end)?
        .chunks_exact(2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .collect();
    Some(String::from_utf16_lossy(&units))
}

/// `vendor` in the summary of an NKS preset, which is stored as MessagePack.
fn nks_vendor(data: &[u8]) -> Option<String> {
    let info = &data[find(data, b"NISI")?..];
    let info = &info[find(info, b"\xa6vendor")? + 7..];
    let (start, length) = match *info.first()? {
        b @ 0xa0..=0xbf => (1, usize::from(b & 0x1f)),
        0xd9 => (2, usize::from(*info.get(1)?)),
        _ => return None,
    };
    Some(String::from_utf8_lossy(info.get(start..start + length)?).into_owned())
}

/// The company a plug-in names in its own files.
fn plugin_company(path: &Path) -> Option<String> {
    if !path.is_dir() {
        return file_company(path);
    }
    // A VST3 or AAX plug-in can be a folder that holds the real file.
    let contents = path.join("Contents");
    let extension = path.extension()?;
    let binary = WalkDir::new(&contents)
        .max_depth(2)
        .into_iter()
        .flatten()
        .find(|e| e.file_type().is_file() && e.path().extension() == Some(extension));
    module_vendor(&contents)
        .or_else(|| bundle_company(&contents))
        .or_else(|| file_company(binary?.path()))
}

/// `"Vendor"` in the description some VST3 plug-ins come with.
fn module_vendor(contents: &Path) -> Option<String> {
    let text = [contents.join("Resources"), contents.to_path_buf()]
        .iter()
        .find_map(|d| fs::read_to_string(d.join("moduleinfo.json")).ok())?;
    let rest = text.split_once("\"Vendor\"")?.1.split_once('"')?.1;
    Some(rest.split_once('"')?.0.into())
}

/// The maker in the description that every Mac plug-in has.
#[cfg(not(windows))]
fn bundle_company(contents: &Path) -> Option<String> {
    use plist::Value;
    let info = Value::from_file(contents.join("Info.plist")).ok()?;
    let info = info.as_dictionary()?;
    // An Audio Unit is named `Maker: Plug-in`.
    let unit = || {
        let unit = info.get("AudioComponents")?.as_array()?.first()?;
        let name = unit.as_dictionary()?.get("name")?.as_string()?;
        Some(name.split_once(':')?.0.trim().to_string())
    };
    let text = |key: &str| info.get(key).and_then(Value::as_string);
    // `com.fabfilter.Pro-Q` names the maker's web address, which is only of use for a known maker.
    let address = || exactly(text("CFBundleIdentifier")?.split('.').nth(1)?);
    let rights = || {
        ["NSHumanReadableCopyright", "CFBundleGetInfoString"]
            .into_iter()
            .find_map(|k| mentioned(text(k)?))
    };
    unit().or_else(|| address().or_else(rights).map(String::from))
}

#[cfg(windows)]
fn bundle_company(_: &Path) -> Option<String> {
    None
}

/// The company in the version details that File Explorer shows for a program file.
#[cfg(windows)]
fn file_company(path: &Path) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    };
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: `name` is nul-terminated, and the unused result may be null.
    let size = unsafe { GetFileVersionInfoSizeW(name.as_ptr(), std::ptr::null_mut()) };
    if size == 0 {
        return None;
    }
    // Aligned for the 32-bit values in it.
    let mut info = vec![0u32; (size as usize).div_ceil(4)];
    // SAFETY: `info` has room for `size` bytes.
    if unsafe { GetFileVersionInfoW(name.as_ptr(), 0, size, info.as_mut_ptr().cast()) } == 0 {
        return None;
    }
    let query = |what: &str| -> Option<Vec<u16>> {
        let what = wide(what);
        let mut value = std::ptr::null_mut();
        let mut length = 0;
        // SAFETY: `info` was filled in above and `what` is nul-terminated.
        let ok =
            unsafe { VerQueryValueW(info.as_ptr().cast(), what.as_ptr(), &mut value, &mut length) };
        if ok == 0 || value.is_null() || length == 0 {
            return None;
        }
        let units = if what.starts_with(&wide(r"\VarFileInfo")[..12]) {
            length as usize / 2 // Counted in bytes, unlike a text.
        } else {
            length as usize
        };
        // SAFETY: Windows returned a value of this length inside `info`, which is still alive.
        Some(unsafe { std::slice::from_raw_parts(value.cast::<u16>(), units) }.to_vec())
    };
    let mut languages: Vec<(u16, u16)> = query(r"\VarFileInfo\Translation")
        .unwrap_or_default()
        .chunks_exact(2)
        .map(|c| (c[0], c[1]))
        .collect();
    languages.extend([(0x409, 0x4b0), (0x409, 0x4e4), (0, 0x4b0)]);
    languages.into_iter().find_map(|(language, page)| {
        let text = query(&format!(
            r"\StringFileInfo\{language:04x}{page:04x}\CompanyName"
        ))?;
        let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
        let text = String::from_utf16_lossy(&text[..end]);
        (!text.trim().is_empty()).then_some(text)
    })
}

#[cfg(not(windows))]
fn file_company(_: &Path) -> Option<String> {
    None
}

/// Makers, as they write their names, with other spellings. Names after `=` are also ordinary words
/// or names of instruments, so they count only when they stand alone in a file or folder name.
const KNOWN: &[(&str, &[&str])] = &[
    ("8Dio", &["8dio", "8dio productions"]),
    ("Abbey Road", &["abbey road studios"]),
    ("Ableton", &["ableton"]),
    (
        "Applied Acoustics Systems",
        &["applied acoustics systems", "applied acoustics", "=aas"],
    ),
    ("Arturia", &["arturia"]),
    ("Audio Damage", &["audio damage"]),
    ("Audio Imperia", &["audio imperia"]),
    ("Audio Modeling", &["audio modeling"]),
    ("Audio Ollie", &["audio ollie"]),
    ("Audiobro", &["audiobro"]),
    ("Baby Audio", &["baby audio"]),
    ("Best Service", &["best service"]),
    ("Big Fish Audio", &["big fish audio"]),
    ("Blue Cat Audio", &["blue cat audio"]),
    ("Bolder Sounds", &["bolder sounds"]),
    ("Brainworx", &["brainworx"]),
    ("Cableguys", &["cableguys"]),
    ("Celemony", &["celemony"]),
    ("Chris Hein", &["chris hein"]),
    ("Cherry Audio", &["cherry audio"]),
    ("CineSamples", &["cinesamples"]),
    ("Cinematic Studio Series", &["cinematic studio series"]),
    ("Cinematique Instruments", &["cinematique instruments"]),
    ("Cytomic", &["cytomic"]),
    ("Decomposer", &["=decomposer"]),
    ("DHPlugins", &["dhplugins"]),
    ("Drumdrops", &["drumdrops"]),
    ("e-instruments", &["e instruments"]),
    ("EastWest", &["eastwest", "east west", "quantum leap"]),
    ("Embertone", &["embertone"]),
    ("Evolution Series", &["evolution series"]),
    ("Eventide", &["=eventide", "eventide audio"]),
    ("FabFilter", &["fabfilter", "fab filter"]),
    ("Fluffy Audio", &["fluffy audio"]),
    ("ForteScoreWorks", &["fortescoreworks"]),
    ("Fracture Sounds", &["fracture sounds"]),
    ("Frozen Plain", &["frozen plain", "frozenplain"]),
    ("Future Audio Workshop", &["future audio workshop"]),
    ("GForce Software", &["gforce", "gforce software"]),
    ("Goldbaby", &["goldbaby"]),
    ("Handheld Sound", &["handheld sound"]),
    ("Heavyocity", &["heavyocity"]),
    ("IK Multimedia", &["ik multimedia"]),
    ("ILIO", &["ilio"]),
    ("Image-Line", &["image line"]),
    ("Impact Soundworks", &["impact soundworks"]),
    ("Indiginus", &["indiginus"]),
    ("iZotope", &["izotope"]),
    ("Karanyi Sounds", &["karanyi sounds", "karanyi"]),
    ("Keepforest", &["keepforest"]),
    ("Klevgrand", &["klevgrand"]),
    ("Korg", &["=korg"]),
    ("Kilohearts", &["kilohearts"]),
    ("KV331 Audio", &["kv331 audio", "kv331"]),
    ("Lennar Digital", &["lennar digital", "lennardigital"]),
    ("LFO Store", &["lfo store"]),
    ("Loopmasters", &["loopmasters"]),
    (
        "MeldaProduction",
        &["meldaproduction", "melda production", "=melda"],
    ),
    ("Modartt", &["modartt"]),
    ("Moog Music", &["moog music"]),
    ("Musical Sampling", &["musical sampling"]),
    ("Native Instruments", &["native instruments", "=ni"]),
    ("Newfangled Audio", &["newfangled audio"]),
    ("Nomad Factory", &["nomad factory"]),
    ("Novation", &["=novation"]),
    ("Orange Tree Samples", &["orange tree samples"]),
    ("Orchestral Tools", &["orchestral tools"]),
    ("Output", &["=output"]),
    ("Performance Samples", &["performance samples"]),
    ("Plugin Alliance", &["plugin alliance"]),
    ("Project SAM", &["projectsam", "project sam"]),
    ("ProSoundz", &["prosoundz"]),
    ("PSPaudioware", &["pspaudioware"]),
    ("Pulse Setter-Sounds", &["pulse setter sounds"]),
    ("Puremagnetik", &["puremagnetik"]),
    ("Realitone", &["realitone"]),
    ("Realivox", &["realivox"]),
    ("Reveal Sound", &["reveal sound"]),
    ("Rigid Audio", &["rigid audio"]),
    ("Rob Papen", &["rob papen"]),
    ("Roland", &["=roland", "roland cloud"]),
    ("Samplelogic", &["sample logic", "samplelogic"]),
    ("Sampletekk", &["sampletekk"]),
    ("Slate Digital", &["slate digital"]),
    ("Softube", &["softube"]),
    ("Sonible", &["sonible"]),
    ("Sonic Academy", &["sonic academy"]),
    ("Sonic Faction", &["sonic faction"]),
    ("Sonic Charge", &["sonic charge"]),
    ("Sonokinetic", &["sonokinetic"]),
    ("Soniccouture", &["soniccouture", "sonic couture"]),
    ("Sonnox", &["sonnox"]),
    ("Sonuscore", &["sonuscore"]),
    ("Soundiron", &["soundiron"]),
    ("Soundtoys", &["soundtoys"]),
    ("Spectrasonics", &["spectrasonics"]),
    ("Spitfire Audio", &["spitfire audio", "=spitfire"]),
    ("Steinberg", &["=steinberg"]),
    ("Straight Ahead Samples", &["straight ahead samples"]),
    ("Strezov Sampling", &["strezov sampling"]),
    ("Strix Instruments", &["strix instruments"]),
    ("Sugar Bytes", &["sugar bytes"]),
    ("Synapse Audio", &["synapse audio"]),
    ("Teletone Audio", &["teletone audio"]),
    ("Tokyo Dawn Labs", &["tokyo dawn labs"]),
    ("Toontrack", &["toontrack"]),
    ("Tone2", &["tone2"]),
    ("Tracktion", &["tracktion"]),
    ("u-he", &["=u he"]),
    ("Umlaut Audio", &["umlaut audio"]),
    ("Universal Audio", &["universal audio", "=uad"]),
    ("UJAM", &["ujam"]),
    ("UVI", &["=uvi"]),
    ("Valhalla DSP", &["valhalla dsp"]),
    ("Vengeance Sound", &["vengeance sound"]),
    (
        "Vienna Symphonic Library",
        &["vienna symphonic library", "=vsl"],
    ),
    ("Vir2 Instruments", &["vir2", "vir2 instruments"]),
    ("Voxos", &["=voxos"]),
    ("Waldorf Music", &["waldorf music", "=waldorf"]),
    ("Waves", &["=waves", "waves audio"]),
    ("Wavesfactory", &["wavesfactory"]),
    ("Wide Blue Sound", &["wide blue sound"]),
    ("XLN Audio", &["xln audio"]),
    ("Xfer Records", &["xfer records"]),
    ("Zero-G", &["zero g"]),
    ("Zynaptiq", &["zynaptiq"]),
];

/// The makers a guess can come from, in alphabetical order.
pub fn known() -> impl Iterator<Item = &'static str> {
    KNOWN.iter().map(|k| k.0)
}

/// Lower case, with single spaces instead of everything that is no letter or digit.
fn plain(text: &str) -> String {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// A known maker whose name is all of `text`.
fn exactly(text: &str) -> Option<&'static str> {
    let text = plain(text).replace(' ', "");
    KNOWN
        .iter()
        .find(|(name, others)| {
            plain(name).replace(' ', "") == text
                || others
                    .iter()
                    .any(|o| o.trim_start_matches('=').replace(' ', "") == text)
        })
        .map(|k| k.0)
}

/// A known maker named somewhere in a file or folder name.
fn mentioned(name: &str) -> Option<&'static str> {
    let whole = name
        .split(['[', ']', '(', ')', '_'])
        .flat_map(|p| p.split(" - "))
        .find_map(|p| Some(p).filter(|p| !plain(p).is_empty()).and_then(exactly));
    whole.or_else(|| {
        let text = format!(" {} ", plain(name));
        KNOWN
            .iter()
            .find(|(_, names)| {
                names
                    .iter()
                    .any(|n| !n.starts_with('=') && text.contains(&format!(" {n} ")))
            })
            .map(|k| k.0)
    })
}

/// Whether a folder name only says what kind of files are in it.
fn is_general(name: &str) -> bool {
    const WORDS: &[&str] = &[
        "aax",
        "all",
        "and",
        "archive",
        "archives",
        "audio",
        "avid",
        "backup",
        "bit",
        "clap",
        "collection",
        "common",
        "components",
        "content",
        "data",
        "documents",
        "downloads",
        "drive",
        "drums",
        "files",
        "folder",
        "free",
        "hdd",
        "instrument",
        "instruments",
        "kontakt",
        "libraries",
        "library",
        "libs",
        "misc",
        "more",
        "music",
        "my",
        "new",
        "ni",
        "nki",
        "old",
        "other",
        "plug",
        "plugin",
        "plugins",
        "presets",
        "program",
        "programs",
        "public",
        "sample",
        "samples",
        "shared",
        "snapshots",
        "sound",
        "sounds",
        "ssd",
        "stuff",
        "synths",
        "temp",
        "the",
        "third",
        "party",
        "user",
        "users",
        "vst",
        "vst2",
        "vst3",
        "vsti",
        "vstplugins",
        "win",
        "x64",
        "x86",
        "x86x64",
    ];
    plain(name)
        .split(' ')
        .all(|w| WORDS.contains(&w) || w.chars().all(|c| c.is_ascii_digit()))
}

fn guess(name: &str) -> Vendor {
    Vendor {
        name: name.into(),
        guess: true,
    }
}

/// Names of the folders around `path`, the nearest first. Not the drive.
fn around(path: &Path) -> Vec<String> {
    let drive = paths::volume_root(path);
    path.ancestors()
        .skip(1)
        .take_while(|a| *a != drive)
        .filter_map(file_name)
        .collect()
}

/// As a last resort, the folder a library or plug-in is in is often named after its maker.
fn by_place(around: &[String]) -> Option<Vendor> {
    let parent = around.first()?;
    let is_user = around
        .get(1)
        .is_some_and(|n| n.eq_ignore_ascii_case("users"));
    (!is_user && !is_general(parent)).then(|| guess(parent.trim()))
}

fn guess_folder(registered: &str, dir: &Path) -> Option<Vendor> {
    let around = around(dir);
    let own = file_name(dir).unwrap_or_default();
    mentioned(registered)
        .or_else(|| mentioned(&own))
        .or_else(|| around.iter().find_map(|n| mentioned(n)))
        .map(guess)
        .or_else(|| by_place(&around))
}

fn guess_plugin(name: &str, path: &Path) -> Option<Vendor> {
    // Above the plug-in folder there are only system folders, or the program that made it.
    let around: Vec<String> = around(path)
        .into_iter()
        .take_while(|n| !is_general(n))
        .collect();
    let in_plugin_folder = path.ancestors().skip(1).filter_map(file_name).any(|n| {
        let n = n.to_lowercase();
        ["vst", "clap", "plug-in", "plugin"]
            .iter()
            .any(|w| n.contains(w))
    });
    mentioned(name)
        .or_else(|| around.iter().find_map(|n| mentioned(n)))
        .map(guess)
        .or_else(|| in_plugin_folder.then(|| by_place(&around)).flatten())
}

/// Tidies a name found in a file. `None` when it names nobody.
fn from_file(text: &str) -> Option<Vendor> {
    const LEGAL: [&str; 14] = [
        "gmbh",
        "inc",
        "incorporated",
        "llc",
        "ltd",
        "limited",
        "corp",
        "corporation",
        "co",
        "ag",
        "ab",
        "oy",
        "bv",
        "pty",
    ];
    const NOBODY: [&str; 12] = [
        "null",
        "unknown",
        "none",
        "n a",
        "vendor",
        "company",
        "my company",
        "your company",
        "yourcompany",
        "company name",
        "microsoft",
        "default",
    ];
    let mut name = text.trim_matches(|c: char| c.is_whitespace() || c.is_control());
    while let Some((rest, last)) = name.rsplit_once([' ', ',']) {
        if !LEGAL.contains(&&plain(last)[..]) || plain(rest).is_empty() {
            break;
        }
        name = rest.trim_end_matches([' ', ',', '&']);
    }
    let bare = plain(name);
    if bare.is_empty() || bare.starts_with("todo") || NOBODY.contains(&&bare[..]) {
        return None;
    }
    Some(Vendor {
        name: exactly(name).unwrap_or(name).chars().take(80).collect(),
        guess: false,
    })
}

/// Where the app keeps the edits on this PC, and the copy that survives a reset.
pub fn places(sys: &System, backups: &Path) -> Vec<PathBuf> {
    let mut out = vec![sys.app_folder().join(FILE)];
    if !backups.as_os_str().is_empty() {
        out.push(backups.join(FILE));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(t: &str) -> Vec<u8> {
        let units: Vec<u16> = t.encode_utf16().collect();
        let mut out = (units.len() as u32).to_le_bytes().to_vec();
        out.extend(units.iter().flat_map(|u| u.to_le_bytes()));
        out
    }

    /// Laid out like a file saved by Kontakt 6.8.
    fn instrument(vendor: &str) -> Vec<u8> {
        let mut data = vec![0u8; 12];
        data.extend(b"hsin");
        data.extend([7; 40]);
        data.extend(b"DSIN\x6c\0\0\0\x01\0\0\0");
        data.extend(24u64.to_le_bytes());
        data.extend([0; 16]);
        for n in [1u32, 2, 1, 0] {
            data.extend(n.to_le_bytes());
        }
        for t in ["Soft Piano", "Jürgen", vendor] {
            data.extend(text(t));
        }
        data
    }

    #[test]
    fn reads_the_vendor_fields() {
        let name = |d: &[u8]| from_file(&instrument_vendor(d)?).map(|v| v.name);
        assert_eq!(name(&instrument("Höfner Töne")).unwrap(), "Höfner Töne");
        assert_eq!(name(&instrument("")), None);
        let full = instrument("Heavyocity");
        for end in 0..full.len() {
            assert_eq!(name(&full[..end]), None, "cut at {end}");
        }
        let nks = b"RIFF\x40\0\0\0NIKSNISI\x20\0\0\0\x01\0\0\0\x82\xa4name\xa1x\xa6vendor\xa3UVI";
        assert_eq!(name(nks).unwrap(), "UVI");
        let xml = b"\0\0<Product><Company>Smith &amp; Sons Ltd.</Company></Product>";
        assert_eq!(
            from_file(&company(xml).unwrap()).unwrap().name,
            "Smith & Sons"
        );
    }

    #[test]
    fn tidies_names() {
        let name = |t| from_file(t).map(|v| v.name);
        assert_eq!(
            name("Native Instruments GmbH").unwrap(),
            "Native Instruments"
        );
        assert_eq!(
            name("FabFilter Software Instruments").unwrap(),
            "FabFilter Software Instruments"
        );
        assert_eq!(name("Acme Tones, Inc.").unwrap(), "Acme Tones");
        for nobody in [
            "",
            "  ",
            "TODO: <Company name>",
            "(null)",
            "Microsoft Corporation",
        ] {
            assert_eq!(name(nobody), None, "{nobody}");
        }
    }

    #[test]
    #[cfg(windows)]
    fn guesses_from_names() {
        let folder = |p: &str| guess_folder("", Path::new(p)).map(|v| v.name);
        let is = |p, name: &str| assert_eq!(folder(p).as_deref(), Some(name), "{p}");
        is(
            r"K:\Retro - Amber Piano [Native Instruments]",
            "Native Instruments",
        );
        is(r"K:\Kontakt\Spitfire Audio - Albion One", "Spitfire Audio");
        is(r"K:\8Dio\Kontakt Libraries\Lacrimosa", "8Dio");
        is(r"K:\Tiny Bells Co\Handbells", "Tiny Bells Co");
        is(r"K:\Output\Rev", "Output");
        for unknown in [
            r"K:\Handbells",
            r"K:\NI Libraries\Noire",
            r"D:\Old Samples\Output Tests Kit",
            r"C:\Users\ann\Handbells",
        ] {
            assert_eq!(folder(unknown), None, "{unknown}");
        }
        let plugin = |n, p: &str| guess_plugin(n, Path::new(p)).map(|v| v.name);
        let vst = r"C:\Program Files\Common Files\VST3";
        let is = |n, p: String, name: Option<&str>| assert_eq!(plugin(n, &p).as_deref(), name);
        is(
            "FabFilter Pro-Q 3",
            format!(r"{vst}\x.vst3"),
            Some("FabFilter"),
        );
        is(
            "Echo",
            format!(r"{vst}\Tiny Bells Co\Echo.vst3"),
            Some("Tiny Bells Co"),
        );
        is("Echo", format!(r"{vst}\Echo.vst3"), None);
        is(
            "Echo",
            r"C:\Program Files\Steinberg\VSTPlugins\Echo.dll".into(),
            None,
        );
    }

    #[test]
    #[cfg(windows)]
    fn an_edit_follows_the_folder_name() {
        let key = |p: &str| folder_key(Path::new(p));
        assert_eq!(key(r"K:\NI\Noire"), key(r"D:\Other\NOIRE\"));
        assert_ne!(
            key(r"K:\Noire\Instruments"),
            key(r"K:\Una Corda\Instruments")
        );
        let mut edits = Edits::default();
        let found = guess("Someone");
        let k = key(r"K:\NI\Noire");
        edits.set(&k, Some("  Galaxy  "));
        assert_eq!(
            edits.shown(&k, Some(&found)),
            Some(("Galaxy", Source::Edited))
        );
        edits.set(&k, None);
        assert_eq!(
            edits.shown(&k, Some(&found)),
            Some(("Someone", Source::Guess))
        );
    }
}
