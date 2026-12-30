// Copyright (C) 2026 Shawn Johnson
// SPDX-License-Identifier: GPL-3.0-only

use crate::vendor::{Edits, Vendor};
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const FORMAT_VERSION: u32 = 3;

/// The registry trees a backup may read or write. A backup names a tree by this id, never by a
/// free-form path, so a damaged or edited backup can't write anywhere else.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RegRoot {
    MachineNi,
    MachineNi32,
    UserNi,
    MachineVst,
    MachineVst32,
}

impl RegRoot {
    pub const ALL: [RegRoot; 5] = [
        Self::MachineNi,
        Self::MachineNi32,
        Self::UserNi,
        Self::MachineVst,
        Self::MachineVst32,
    ];

    pub fn is_ni(self) -> bool {
        !matches!(self, Self::MachineVst | Self::MachineVst32)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RegValue {
    pub name: String,
    pub kind: u32,
    /// Base64 of the raw registry bytes, so every value type survives unchanged.
    pub data: String,
    /// Readable form, for people who open the backup. Not used when restoring.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RegKey {
    pub root: RegRoot,
    /// Path below the root. Empty for the root itself.
    pub path: String,
    pub values: Vec<RegValue>,
}

impl RegKey {
    /// The product a key belongs to: the first part of its path.
    pub fn product(&self) -> &str {
        self.path.split('\\').next().unwrap_or("")
    }
}

/// The folders whose files a backup may read or write.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FileRoot {
    InstalledProducts,
    ServiceCenter,
    ServiceCenter32,
    LocalSettings,
    RoamingSettings,
    /// Native Instruments' background service.
    Ntk,
    /// The shared Native Instruments folder, without `installed_products`.
    PublicDocuments,
    /// The user's own Native Instruments folder: presets, snapshots and projects.
    UserDocuments,
    /// On a Mac, NI's preference files for all users. They say where each library is.
    MacPreferences,
    /// On a Mac, NI's preference files for one user.
    MacUserPreferences,
}

impl FileRoot {
    pub const ALL: [FileRoot; 10] = [
        Self::InstalledProducts,
        Self::ServiceCenter,
        Self::ServiceCenter32,
        Self::LocalSettings,
        Self::RoamingSettings,
        Self::Ntk,
        Self::PublicDocuments,
        Self::UserDocuments,
        Self::MacPreferences,
        Self::MacUserPreferences,
    ];

    /// Whether only the NI files directly in the folder count, because other programs use it too.
    pub fn is_shared(self) -> bool {
        matches!(self, Self::MacPreferences | Self::MacUserPreferences)
    }

    pub fn is_settings(self) -> bool {
        matches!(self, Self::LocalSettings | Self::RoamingSettings)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileEntry {
    pub root: FileRoot,
    /// Path below the root, with forward slashes.
    pub rel: String,
    /// Name of the entry inside the backup zip.
    pub stored: String,
    pub size: u64,
    /// Kept in case Native Instruments' servers go away. Restored only when asked for.
    #[serde(default)]
    pub activation: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ItemKind {
    Vst2,
    Vst3,
    Clap,
    Aax,
    /// An Audio Unit, which only Macs have.
    AudioUnit,
    /// A folder that holds Kontakt instruments.
    Kontakt,
    /// A folder with other NI content: Reaktor, Maschine, Battery, NKS sounds and presets.
    NiContent,
}

impl ItemKind {
    pub const ALL: [ItemKind; 7] = [
        Self::Vst2,
        Self::Vst3,
        Self::Clap,
        Self::Aax,
        Self::AudioUnit,
        Self::Kontakt,
        Self::NiContent,
    ];

    /// Whether an item is a folder with several files in it.
    pub fn is_folder(self) -> bool {
        matches!(self, Self::Kontakt | Self::NiContent)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Vst2 => "VST",
            Self::Vst3 => "VST3",
            Self::Clap => "CLAP",
            Self::Aax => "AAX",
            Self::AudioUnit => "AU",
            Self::Kontakt => "Kontakt",
            Self::NiContent => "NI content",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub kind: ItemKind,
    pub name: String,
    pub path: PathBuf,
    /// Number of instruments or other NI files in the folder; 1 for a plug-in.
    pub count: u32,
    /// Who made it, as found. What the user entered is in [`Backup::vendor_edits`].
    #[serde(default)]
    pub vendor: Option<Vendor>,
}

/// A library registered with Native Instruments software.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Library {
    pub name: String,
    pub content_dir: String,
    #[serde(default)]
    pub vendor: Option<Vendor>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Platform {
    #[default]
    Windows,
    Mac,
}

impl Platform {
    pub const HERE: Self = if cfg!(windows) {
        Self::Windows
    } else {
        Self::Mac
    };
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Backup {
    pub format_version: u32,
    /// NI keeps different records on each, so a backup works only where it was made. Backups from
    /// before the Mac version don't say.
    #[serde(default)]
    pub platform: Platform,
    pub created: DateTime<Local>,
    /// The folders the user chose to search.
    pub locations: Vec<PathBuf>,
    pub libraries: Vec<Library>,
    /// Installed programs and plug-ins. These need their installers, so they are only listed.
    pub programs: Vec<String>,
    /// Kontakt library folders that were found but are not registered on this PC.
    pub unregistered: Vec<PathBuf>,
    pub items: Vec<Item>,
    pub registry: Vec<RegKey>,
    pub files: Vec<FileEntry>,
    /// Files named like Kontakt instruments that don't start like one. They may be damaged.
    #[serde(default)]
    pub unrecognized: Vec<PathBuf>,
    /// Vendor names the user entered.
    #[serde(default)]
    pub vendor_edits: Edits,
    /// Things that could not be read, for the user to see.
    pub warnings: Vec<String>,
}
