// Copyright (C) 2026 Shawn Johnson
// SPDX-License-Identifier: GPL-3.0-only

//! Where things are on this PC. Tests point this at a scratch folder and a scratch registry key.

use crate::model::FileRoot;
use std::path::{Path, PathBuf};

/// What people call the computer.
pub const COMPUTER: &str = if cfg!(windows) { "PC" } else { "Mac" };

/// Whether this version may change NI's records and library folders. The Mac version doesn't yet,
/// until it is known from real Macs that it reads the records correctly.
pub const CAN_CHANGE: bool = cfg!(windows);

/// The installer puts this next to the app.
const UNINSTALLER: &str = "uninstall.exe";

#[derive(Clone, Debug)]
pub struct System {
    public_documents: PathBuf,
    user_documents: PathBuf,
    program_files: PathBuf,
    program_files_x86: PathBuf,
    local_app_data: PathBuf,
    #[cfg_attr(not(windows), allow(dead_code))]
    roaming_app_data: PathBuf,
    /// When set, every registry tree is placed below this key of HKEY_CURRENT_USER.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) registry_sandbox: Option<String>,
    /// On a Mac: the folder of settings and preferences for all users, and for this user.
    #[cfg(not(windows))]
    libraries: [PathBuf; 2],
}

impl System {
    #[cfg(windows)]
    pub fn current() -> Self {
        let dir = |name: &str, default: &str| {
            std::env::var_os(name)
                .map(PathBuf::from)
                .unwrap_or_else(|| default.into())
        };
        Self {
            public_documents: dir("PUBLIC", r"C:\Users\Public").join("Documents"),
            user_documents: user_documents(),
            program_files: dir("ProgramFiles", r"C:\Program Files"),
            program_files_x86: dir("ProgramFiles(x86)", r"C:\Program Files (x86)"),
            local_app_data: dir("LOCALAPPDATA", r"C:\Users\Default\AppData\Local"),
            roaming_app_data: dir("APPDATA", r"C:\Users\Default\AppData\Roaming"),
            registry_sandbox: None,
        }
    }

    #[cfg(not(windows))]
    pub fn current() -> Self {
        let home = home();
        let library = home.join("Library");
        Self {
            public_documents: "/Users/Shared".into(),
            user_documents: home.join("Documents"),
            program_files: "/Applications".into(),
            program_files_x86: "/System".into(),
            local_app_data: library.join("Application Support"),
            roaming_app_data: PathBuf::new(),
            registry_sandbox: None,
            libraries: ["/Library".into(), library],
        }
    }

    pub fn sandbox(folder: &Path, registry_key: &str) -> Self {
        Self {
            public_documents: folder.join("PublicDocuments"),
            user_documents: folder.join("Documents"),
            program_files: folder.join("ProgramFiles"),
            program_files_x86: folder.join("ProgramFilesX86"),
            local_app_data: folder.join("Local"),
            roaming_app_data: folder.join("Roaming"),
            registry_sandbox: Some(registry_key.to_string()),
            #[cfg(not(windows))]
            libraries: [folder.join("Library"), folder.join("UserLibrary")],
        }
    }

    /// The folder, or on a Mac an empty path for one that only Windows has.
    #[cfg(not(windows))]
    pub fn folder(&self, root: FileRoot) -> PathBuf {
        let ni = "Native Instruments";
        let [all, user] = &self.libraries;
        let support = all.join("Application Support").join(ni);
        match root {
            FileRoot::InstalledProducts => {
                self.public_documents.join(ni).join("installed_products")
            }
            FileRoot::ServiceCenter => support.join("Service Center"),
            FileRoot::Ntk => support.join("NTK"),
            FileRoot::PublicDocuments => self.public_documents.join(ni),
            FileRoot::UserDocuments => self.user_documents.join(ni),
            FileRoot::LocalSettings => self.local_app_data.join(ni),
            FileRoot::MacPreferences => all.join("Preferences"),
            FileRoot::MacUserPreferences => user.join("Preferences"),
            FileRoot::ServiceCenter32 | FileRoot::RoamingSettings => PathBuf::new(),
        }
    }

    #[cfg(not(windows))]
    pub(crate) fn volumes(&self) -> crate::registry::Volumes {
        crate::registry::Volumes {
            start: volume_name(Path::new("/")),
        }
    }

    /// The folder, or an empty path for one that only a Mac has.
    #[cfg(windows)]
    pub fn folder(&self, root: FileRoot) -> PathBuf {
        let ni = "Native Instruments";
        match root {
            FileRoot::InstalledProducts => {
                self.public_documents.join(ni).join("installed_products")
            }
            FileRoot::ServiceCenter => self
                .program_files
                .join("Common Files")
                .join(ni)
                .join("Service Center"),
            FileRoot::ServiceCenter32 => self
                .program_files_x86
                .join("Common Files")
                .join(ni)
                .join("Service Center"),
            FileRoot::Ntk => self.program_files.join("Common Files").join(ni).join("NTK"),
            FileRoot::PublicDocuments => self.public_documents.join(ni),
            FileRoot::UserDocuments => self.user_documents.join(ni),
            FileRoot::LocalSettings => self.local_app_data.join(ni),
            FileRoot::RoamingSettings => self.roaming_app_data.join(ni),
            FileRoot::MacPreferences | FileRoot::MacUserPreferences => PathBuf::new(),
        }
    }

    /// Where the app keeps its own settings on this PC.
    pub fn app_folder(&self) -> PathBuf {
        self.local_app_data.join("Timbrarian")
    }

    /// Folders that belong to installed programs. Libraries in them are left to their installers.
    pub fn program_folders(&self) -> [&Path; 2] {
        [&self.program_files, &self.program_files_x86]
    }

    /// Folders where Mac plug-ins are installed by default. Always searched.
    #[cfg(not(windows))]
    pub fn standard_plugin_folders(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for library in &self.libraries {
            let plugins = library.join("Audio/Plug-Ins");
            out.extend(["VST", "VST3", "Components", "CLAP"].map(|p| plugins.join(p)));
            out.push(library.join("Application Support/Avid/Audio/Plug-Ins"));
        }
        out
    }

    /// Folders where Windows plug-ins are installed by default. Always searched.
    #[cfg(windows)]
    pub fn standard_plugin_folders(&self) -> Vec<PathBuf> {
        let mut out = vec![
            self.local_app_data
                .join("Programs")
                .join("Common")
                .join("VST3"),
        ];
        for pf in [&self.program_files, &self.program_files_x86] {
            let common = pf.join("Common Files");
            out.extend(
                [
                    "VST2",
                    "VST3",
                    "CLAP",
                    r"Avid\Audio\Plug-Ins",
                    r"Steinberg\VST2",
                ]
                .map(|p| common.join(p)),
            );
            out.extend(
                [
                    "VSTPlugins",
                    r"Steinberg\VSTPlugins",
                    r"Native Instruments\VSTPlugins 64 bit",
                    r"Native Instruments\VSTPlugins 32 bit",
                ]
                .map(|p| pf.join(p)),
            );
        }
        out
    }
}

/// The app's folder when it was put there by the installer. That holds after a PC reset too, when
/// the folder is on another drive.
pub fn installed_folder() -> Option<PathBuf> {
    let folder = std::env::current_exe().ok()?.parent()?.to_path_buf();
    folder.join(UNINSTALLER).is_file().then_some(folder)
}

/// Whether a folder is on the drive that a reset erases.
#[cfg(not(windows))]
pub fn on_system_drive(folder: &Path) -> bool {
    folder.is_absolute() && crate::paths::volume_root(folder) == Path::new("/")
}

/// Whether a folder is on the drive that a PC reset erases.
#[cfg(windows)]
pub fn on_system_drive(folder: &Path) -> bool {
    let windows = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    crate::paths::split_drive(&folder.to_string_lossy())
        .is_some_and(|(drive, _)| drive.eq_ignore_ascii_case(&windows))
}

#[cfg(not(windows))]
fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| "/Users/Shared".into(), PathBuf::from)
}

/// The folder for new backups when a drive or folder has been chosen to search.
pub fn backup_folder(location: &Path) -> PathBuf {
    use crate::backup::FOLDER;
    // Nobody may write at the top of a Mac's start drive.
    #[cfg(not(windows))]
    if on_system_drive(location) {
        return home().join(FOLDER);
    }
    location.join(FOLDER)
}

/// Where to look for earlier backups.
pub fn backup_places() -> Vec<PathBuf> {
    #[cfg_attr(windows, allow(unused_mut))]
    let mut out = drives();
    // Only this folder: a look in the others would make macOS ask for permission.
    #[cfg(not(windows))]
    out.push(home().join(crate::backup::FOLDER));
    out
}

/// The Documents folder, which may have been moved to another drive or to OneDrive.
#[cfg(windows)]
fn user_documents() -> PathBuf {
    {
        use winreg::{RegKey, enums::HKEY_CURRENT_USER};
        // Holds the path with its variables already filled in.
        let folders = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders";
        let path = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(folders)
            .and_then(|k| k.get_value::<String, _>("Personal"));
        if let Some(path) = path.ok().filter(|p| !p.is_empty()) {
            return path.into();
        }
    }
    PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_else(|| r"C:\Users\Default".into()))
        .join("Documents")
}

/// Roots of the fixed and removable drives, such as `K:\`.
#[cfg(windows)]
pub fn drives() -> Vec<PathBuf> {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    const REMOVABLE: u32 = 2;
    const FIXED: u32 = 3;
    // SAFETY: takes no arguments.
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| format!("{}:\\", (b'A' + i) as char))
        .filter(|d| {
            let wide: Vec<u16> = d.encode_utf16().chain([0]).collect();
            // SAFETY: `wide` is a nul-terminated string that outlives the call.
            matches!(unsafe { GetDriveTypeW(wide.as_ptr()) }, REMOVABLE | FIXED)
        })
        .map(PathBuf::from)
        .collect()
}

#[cfg(not(windows))]
pub fn drives() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir("/Volumes")
        .into_iter()
        .flatten()
        .flatten()
        // The start drive is in the list as a link to `/`. Hidden ones are for Time Machine.
        .filter(|e| {
            e.file_type().is_ok_and(|t| t.is_dir())
                && !e.file_name().to_string_lossy().starts_with('.')
        })
        .map(|e| e.path())
        .collect();
    out.sort();
    out.insert(0, "/".into());
    out
}

/// The name of the volume that holds `path`, as File Explorer shows it. `None` when it has none.
#[cfg(windows)]
pub fn volume_name(path: &Path) -> Option<String> {
    use windows_sys::Win32::{
        Storage::FileSystem::GetVolumeInformationW,
        System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetThreadErrorMode},
    };
    let (drive, _) = crate::paths::split_drive(&path.to_string_lossy())?;
    let root: Vec<u16> = format!("{drive}\\").encode_utf16().chain([0]).collect();
    let mut name = [0u16; 261];
    let mut before = 0;
    // SAFETY: `root` is nul-terminated, `name` is writable for the length given, and the results
    // that are not needed are null, which the function allows. The error mode, which keeps Windows
    // from asking for a disk when a card reader is empty, is put back afterwards.
    let ok = unsafe {
        SetThreadErrorMode(SEM_FAILCRITICALERRORS, &mut before);
        let ok = GetVolumeInformationW(
            root.as_ptr(),
            name.as_mut_ptr(),
            name.len() as u32,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            0,
        );
        SetThreadErrorMode(before, std::ptr::null_mut());
        ok
    };
    let end = name.iter().position(|c| *c == 0)?;
    (ok != 0 && end > 0).then(|| String::from_utf16_lossy(&name[..end]))
}

#[cfg(not(windows))]
pub fn volume_name(path: &Path) -> Option<String> {
    // The names of other drives are in their paths.
    if crate::paths::volume_root(path) != Path::new("/") {
        return None;
    }
    std::fs::read_dir("/Volumes")
        .ok()?
        .flatten()
        .find(|e| std::fs::read_link(e.path()).is_ok_and(|to| to == Path::new("/")))
        .map(|e| e.file_name().to_string_lossy().into_owned())
}

/// Free bytes on the drive that holds `folder`, when Windows can tell.
#[cfg(windows)]
pub fn free_space(folder: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0u64;
    // SAFETY: `wide` is nul-terminated, `free` is writable, and the other results are optional.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(free)
}

#[cfg(not(windows))]
pub fn free_space(_: &Path) -> Option<u64> {
    None
}

/// Opens a file, folder or address with its usual program. On Windows, going through Explorer keeps
/// that program from getting this app's administrator rights.
fn launch(what: &std::ffi::OsStr) {
    let opener = if cfg!(windows) { "explorer" } else { "open" };
    let _ = std::process::Command::new(opener).arg(what).spawn();
}

/// Opens a file with its usual program.
pub fn open(file: &Path) {
    launch(file.as_os_str());
}

/// Opens the mail program with a new message to `address`.
pub fn write_mail(address: &str) {
    launch(format!("mailto:{address}").as_ref());
}

/// Opens a web page in the browser.
pub fn open_web(address: &str) {
    launch(address.as_ref());
}

/// Native Instruments programs that are open and could overwrite restored records.
pub fn running_ni_programs() -> Vec<String> {
    let mut cmd = std::process::Command::new("tasklist");
    cmd.args(["/fo", "csv", "/nh"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let Ok(out) = cmd.output() else {
        return Vec::new();
    };
    parse_tasklist(&String::from_utf8_lossy(&out.stdout))
}

fn parse_tasklist(csv: &str) -> Vec<String> {
    let mut found: Vec<String> = csv
        .lines()
        .filter_map(|l| l.trim_start_matches('"').split('"').next())
        .filter(|n| {
            let n = n.to_lowercase();
            ["native access", "kontakt", "komplete kontrol", "maschine"]
                .iter()
                .any(|p| n.starts_with(p))
        })
        .map(str::to_string)
        .collect();
    found.sort();
    found.dedup();
    found
}

#[cfg(test)]
mod tests {
    #[test]
    fn finds_open_programs() {
        let csv = "\"explorer.exe\",\"4\",\"Console\"\r\n\"Kontakt 8.exe\",\"9\"\r\n\"Native Access.exe\",\"7\"\r\n\"Native Access.exe\",\"8\"\r\n";
        assert_eq!(
            super::parse_tasklist(csv),
            ["Kontakt 8.exe", "Native Access.exe"]
        );
    }
}
