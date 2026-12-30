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

#[cfg(not(windows))]
mod imp {
    use super::*;
    use crate::system::System;

    pub fn read_tree(_: &System, _: RegRoot, _: &mut Vec<String>) -> Vec<RegKey> {
        Vec::new()
    }

    pub fn delete_product(_: &System, _: RegRoot, _: &str) -> anyhow::Result<()> {
        anyhow::bail!("The registry exists only on Windows")
    }

    pub fn write_key(_: &System, _: &RegKey) -> anyhow::Result<()> {
        anyhow::bail!("The registry exists only on Windows")
    }
}

pub use imp::{delete_product, read_tree, write_key};
