// Copyright (C) 2026 Shawn Johnson
// SPDX-License-Identifier: GPL-3.0-only

//! Reads and writes the registry trees named by [`RegRoot`].

use crate::model::{RegKey, RegRoot, RegValue};
use base64::{Engine, engine::general_purpose::STANDARD as B64};

pub const REG_SZ: u32 = 1;
pub const REG_EXPAND_SZ: u32 = 2;

impl RegValue {
    pub fn string(name: &str, text: &str) -> Self {
        Self::from_bytes(name, REG_SZ, &encode(text))
    }

    pub fn from_bytes(name: &str, kind: u32, bytes: &[u8]) -> Self {
        let text = matches!(kind, REG_SZ | REG_EXPAND_SZ).then(|| decode(bytes));
        Self {
            name: name.to_string(),
            kind,
            data: B64.encode(bytes),
            text,
        }
    }

    pub fn bytes(&self) -> anyhow::Result<Vec<u8>> {
        Ok(B64.decode(&self.data)?)
    }

    /// The text of a string value, decoded from the stored bytes.
    pub fn as_text(&self) -> Option<String> {
        matches!(self.kind, REG_SZ | REG_EXPAND_SZ)
            .then(|| self.bytes().ok().map(|b| decode(&b)))?
    }

    /// The same value with other text.
    pub fn with_text(&self, text: &str) -> Self {
        Self::from_bytes(&self.name, self.kind, &encode(text))
    }
}

fn encode(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

fn decode(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .collect();
    let end = units.iter().position(|u| *u == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

impl RegRoot {
    fn full_name(self) -> &'static str {
        match self {
            Self::MachineNi => r"HKEY_LOCAL_MACHINE\SOFTWARE\Native Instruments",
            Self::MachineNi32 => r"HKEY_LOCAL_MACHINE\SOFTWARE\WOW6432Node\Native Instruments",
            Self::UserNi => r"HKEY_CURRENT_USER\SOFTWARE\Native Instruments",
            Self::MachineVst => r"HKEY_LOCAL_MACHINE\SOFTWARE\VST",
            Self::MachineVst32 => r"HKEY_LOCAL_MACHINE\SOFTWARE\WOW6432Node\VST",
        }
    }
}

/// The key in the format of a Windows `.reg` file.
pub fn to_reg_text(key: &RegKey) -> String {
    let sep = if key.path.is_empty() { "" } else { "\\" };
    let mut out = format!("\r\n[{}{sep}{}]\r\n", key.root.full_name(), key.path);
    for v in &key.values {
        let quoted = |s: &str| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""));
        let name = if v.name.is_empty() {
            "@".to_string()
        } else {
            quoted(&v.name)
        };
        let bytes = v.bytes().unwrap_or_default();
        let plain = v
            .as_text()
            .filter(|t| v.kind == REG_SZ && encode(t) == bytes && !t.contains(['\r', '\n']));
        let data = match plain {
            Some(t) => quoted(&t),
            None => {
                let hex: Vec<String> = bytes.iter().map(|b| format!("{b:02x}")).collect();
                format!("hex({:x}):{}", v.kind, hex.join(","))
            }
        };
        out += &format!("{name}={data}\r\n");
    }
    out
}

#[cfg(windows)]
mod imp {
    use super::*;
    use crate::system::System;
    use anyhow::{Context, Result, ensure};
    use std::io::ErrorKind;
    use winreg::{
        RegKey as Key, RegValue as RawValue,
        enums::{
            HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_ALL_ACCESS, KEY_READ, KEY_WOW64_64KEY,
            KEY_WRITE,
        },
    };

    fn locate(sys: &System, root: RegRoot) -> (Key, String) {
        let (machine, path) = match root {
            RegRoot::MachineNi => (true, r"SOFTWARE\Native Instruments"),
            RegRoot::MachineNi32 => (true, r"SOFTWARE\WOW6432Node\Native Instruments"),
            RegRoot::UserNi => (false, r"SOFTWARE\Native Instruments"),
            RegRoot::MachineVst => (true, r"SOFTWARE\VST"),
            RegRoot::MachineVst32 => (true, r"SOFTWARE\WOW6432Node\VST"),
        };
        match &sys.registry_sandbox {
            Some(base) => (Key::predef(HKEY_CURRENT_USER), format!("{base}\\{root:?}")),
            None if machine => (Key::predef(HKEY_LOCAL_MACHINE), path.to_string()),
            None => (Key::predef(HKEY_CURRENT_USER), path.to_string()),
        }
    }

    /// Reads a whole tree. A tree that does not exist is empty; unreadable keys go to `warnings`.
    pub fn read_tree(sys: &System, root: RegRoot, warnings: &mut Vec<String>) -> Vec<RegKey> {
        let (hive, base) = locate(sys, root);
        let mut out = Vec::new();
        match hive.open_subkey_with_flags(&base, KEY_READ | KEY_WOW64_64KEY) {
            Ok(key) => walk(&key, root, String::new(), &mut out, warnings),
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => warnings.push(format!("Could not read registry key {base}: {e}")),
        }
        out
    }

    fn walk(
        key: &Key,
        root: RegRoot,
        path: String,
        out: &mut Vec<RegKey>,
        warnings: &mut Vec<String>,
    ) {
        let mut values = Vec::new();
        for v in key.enum_values() {
            match v {
                Ok((name, raw)) => {
                    values.push(RegValue::from_bytes(&name, raw.vtype as u32, &raw.bytes))
                }
                Err(e) => warnings.push(format!("Could not read a registry value in {path}: {e}")),
            }
        }
        out.push(RegKey {
            root,
            path: path.clone(),
            values,
        });
        for name in key.enum_keys().flatten() {
            let child = if path.is_empty() {
                name.clone()
            } else {
                format!("{path}\\{name}")
            };
            match key.open_subkey_with_flags(&name, KEY_READ | KEY_WOW64_64KEY) {
                Ok(k) => walk(&k, root, child, out, warnings),
                Err(e) => warnings.push(format!("Could not read registry key {child}: {e}")),
            }
        }
    }

    /// Creates the key if needed and sets the given values. Other values are left alone.
    pub fn write_key(sys: &System, key: &RegKey) -> Result<()> {
        ensure!(
            key.path.split('\\').all(|p| p != ".."),
            "unexpected registry path {}",
            key.path
        );
        let (hive, base) = locate(sys, key.root);
        let path = if key.path.is_empty() {
            base
        } else {
            format!("{base}\\{}", key.path)
        };
        let (k, _) = hive
            .create_subkey_with_flags(&path, KEY_READ | KEY_WRITE | KEY_WOW64_64KEY)
            .with_context(|| format!("Could not create registry key {path}"))?;
        for v in &key.values {
            let raw = RawValue {
                bytes: v.bytes()?.into(),
                vtype: reg_type(v.kind)?,
            };
            k.set_raw_value(&v.name, &raw)
                .with_context(|| format!("Could not write {} in {path}", v.name))?;
        }
        Ok(())
    }

    /// Removes a product's key and everything below it. A key that does not exist is fine.
    pub fn delete_product(sys: &System, root: RegRoot, product: &str) -> Result<()> {
        // An empty name would stand for the whole tree.
        ensure!(
            root.is_ni() && !product.trim().is_empty() && !product.contains(['\\', '/', '\0']),
            "unexpected product name {product:?}"
        );
        let (hive, base) = locate(sys, root);
        let parent = match hive.open_subkey_with_flags(&base, KEY_ALL_ACCESS | KEY_WOW64_64KEY) {
            Ok(k) => k,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e).with_context(|| format!("Could not open registry key {base}")),
        };
        match parent.delete_subkey_all(product) {
            Err(e) if e.kind() != ErrorKind::NotFound => {
                Err(e).with_context(|| format!("Could not remove registry key {base}\\{product}"))
            }
            _ => Ok(()),
        }
    }

    fn reg_type(kind: u32) -> Result<winreg::enums::RegType> {
        use winreg::enums::*;
        Ok(match kind {
            0 => REG_NONE,
            1 => REG_SZ,
            2 => REG_EXPAND_SZ,
            3 => REG_BINARY,
            4 => REG_DWORD,
            5 => REG_DWORD_BIG_ENDIAN,
            7 => REG_MULTI_SZ,
            11 => REG_QWORD,
            other => anyhow::bail!("Registry value type {other} is not supported"),
        })
    }
}

/// A Mac has no registry. NI's preference files hold the same values, one file for each product.
#[cfg(not(windows))]
mod imp {
    use super::*;
    use crate::{model::FileRoot, system::System};
    use anyhow::{Result, bail};
    use plist::Value;
    use std::{collections::BTreeMap, fs, io::ErrorKind, path::Path};

    const REG_BINARY: u32 = 3;

    /// The product a preference file belongs to: `Noire` for `com.native-instruments.Noire.plist`.
    pub fn product(file_name: &str) -> Option<&str> {
        const START: &str = "com.native-instruments.";
        const END: &str = ".plist";
        let start = file_name.get(..START.len())?;
        let end = file_name.get(file_name.len().checked_sub(END.len())?..)?;
        (start.eq_ignore_ascii_case(START) && end.eq_ignore_ascii_case(END))
            .then(|| file_name.get(START.len()..file_name.len() - END.len()))?
            .filter(|p| !p.is_empty())
    }

    /// Reads every NI preference file of all users or of this user.
    pub fn read_tree(sys: &System, root: RegRoot, warnings: &mut Vec<String>) -> Vec<RegKey> {
        let folder = sys.folder(match root {
            RegRoot::MachineNi => FileRoot::MacPreferences,
            RegRoot::UserNi => FileRoot::MacUserPreferences,
            _ => return Vec::new(),
        });
        let entries = match fs::read_dir(&folder) {
            Ok(e) => e,
            Err(e) if e.kind() == ErrorKind::NotFound => return Vec::new(),
            Err(e) => {
                warnings.push(format!("Could not read {}: {e}", folder.display()));
                return Vec::new();
            }
        };
        let volumes = sys.volumes();
        let mut out = BTreeMap::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(product) = product(&name) else {
                continue;
            };
            match read_file(&entry.path(), &volumes) {
                Ok(values) => {
                    out.insert(
                        name.clone(),
                        RegKey {
                            root,
                            path: product.into(),
                            values,
                        },
                    );
                }
                Err(e) => {
                    warnings.push(format!("Could not read {}: {e}", entry.path().display()));
                }
            }
        }
        out.into_values().collect()
    }

    fn read_file(path: &Path, volumes: &Volumes) -> Result<Vec<RegValue>> {
        let Value::Dictionary(values) = Value::from_file(path)? else {
            bail!("it holds no settings");
        };
        let mut out = Vec::new();
        for (name, value) in values {
            out.push(match value {
                Value::String(text) if name.to_lowercase().ends_with("dir") => {
                    RegValue::string(&name, &volumes.path(&text))
                }
                Value::String(text) => RegValue::string(&name, &text),
                other => {
                    let mut xml = Vec::new();
                    other.to_writer_xml(&mut xml)?;
                    RegValue::from_bytes(&name, REG_BINARY, &xml)
                }
            });
        }
        Ok(out)
    }

    /// The drives, for reading paths that start with a drive's name.
    #[derive(Default)]
    pub struct Volumes {
        /// The name of the drive the Mac starts from.
        pub start: Option<String>,
    }

    impl Volumes {
        /// NI may write a folder the old way, as `Macintosh HD:Users:Shared:Noire:`. Gives the
        /// present form, `/Users/Shared/Noire`. Other text stays the same.
        pub fn path(&self, text: &str) -> String {
            if text.starts_with(['/', '~']) || !text.contains(':') {
                return text.into();
            }
            // In the old form a slash is an ordinary letter, which now is written as a colon.
            let mut parts = text.split(':').filter(|p| !p.is_empty());
            let Some(drive) = parts.next() else {
                return text.into();
            };
            let rest: Vec<String> = parts.map(|p| p.replace('/', ":")).collect();
            let start = self.start.as_deref().unwrap_or("Macintosh HD");
            if drive.eq_ignore_ascii_case(start) {
                format!("/{}", rest.join("/"))
            } else {
                let mut out = format!("/Volumes/{}", drive.replace('/', ":"));
                for p in rest {
                    out = format!("{out}/{p}");
                }
                out
            }
        }
    }

    pub fn delete_product(_: &System, _: RegRoot, _: &str) -> Result<()> {
        bail!("This version doesn't change NI's records on a Mac")
    }

    pub fn write_key(_: &System, _: &RegKey) -> Result<()> {
        bail!("This version doesn't change NI's records on a Mac")
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn reads_old_paths() {
            let v = Volumes {
                start: Some("Mac Studio".into()),
            };
            for (old, new) in [
                ("Mac Studio:Users:Shared:Noire:", "/Users/Shared/Noire"),
                ("My SSD:NI:Una Corda", "/Volumes/My SSD/NI/Una Corda"),
                ("My SSD:NI:Drums 1/2:", "/Volumes/My SSD/NI/Drums 1:2"),
                ("My SSD:", "/Volumes/My SSD"),
                ("/Volumes/My SSD/A:B/", "/Volumes/My SSD/A:B/"),
                ("", ""),
            ] {
                assert_eq!(v.path(old), new);
            }
            assert_eq!(Volumes::default().path("Macintosh HD:A"), "/A");
        }

        #[test]
        fn names_the_product() {
            let of = product;
            assert_eq!(
                of("com.native-instruments.Una Corda.plist"),
                Some("Una Corda")
            );
            assert_eq!(
                of("com.native-instruments.Kontakt 8.plist"),
                Some("Kontakt 8")
            );
            assert_eq!(of("com.native-instruments..plist"), None);
            assert_eq!(of("com.apple.finder.plist"), None);
            assert_eq!(of("é.plist"), None);
        }
    }
}

#[cfg(not(windows))]
pub use imp::{Volumes, product};
pub use imp::{delete_product, read_tree, write_key};
