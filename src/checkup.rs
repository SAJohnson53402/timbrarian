// Copyright (C) 2026 Shawn Johnson
// SPDX-License-Identifier: GPL-3.0-only

//! A text for the people who test the Mac version. It shows how NI's records look on their Mac,
//! without serial numbers, license data or the user's name. Only reads.

use crate::{
    backup::{classify, read_registry},
    model::FileRoot,
    registry,
    system::System,
};
use std::{fs, path::Path, process::Command};

/// How many product records of each kind are shown in full. They all look alike.
const EXAMPLES: usize = 8;

fn ask(program: &str, args: &[&str]) -> String {
    Command::new(program)
        .args(args)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// The version of macOS and the kind of chip.
pub fn system() -> String {
    format!(
        "macOS {} on {}, app built for {}",
        ask("sw_vers", &["-productVersion"]),
        ask("sysctl", &["-n", "machdep.cpu.brand_string"]),
        std::env::consts::ARCH
    )
}

/// Whether a setting with this name may be shown. Any other may hold a serial number or a token.
fn is_open(name: &str) -> bool {
    let n = name.to_lowercase();
    ["dir", "path", "version", "visibility"]
        .iter()
        .any(|e| n.ends_with(e))
        || ["name", "regkey", "company", "type"].contains(&n.as_str())
}

fn text_value(name: &str, text: &str) -> String {
    if is_open(name) {
        format!("text \"{text}\"")
    } else {
        format!("text, {} characters", text.chars().count())
    }
}

fn plist_value(name: &str, value: &plist::Value) -> String {
    use plist::Value;
    match value {
        Value::String(t) => text_value(name, t),
        Value::Boolean(_) => "yes or no".into(),
        Value::Integer(n) if is_open(name) => format!("number {n}"),
        Value::Integer(_) | Value::Real(_) => "number".into(),
        Value::Data(d) => format!("data, {} bytes", d.len()),
        Value::Array(a) => format!("list of {}", a.len()),
        Value::Dictionary(d) => format!("group of {}", d.len()),
        _ => "other".into(),
    }
}

fn json_value(name: &str, value: &serde_json::Value) -> String {
    use serde_json::Value;
    match value {
        Value::String(t) => text_value(name, t),
        Value::Array(a) => format!("list of {}", a.len()),
        Value::Object(o) => format!("group of {}", o.len()),
        Value::Number(_) => "number".into(),
        Value::Bool(_) => "yes or no".into(),
        Value::Null => "empty".into(),
    }
}

/// The elements of a product description that hold only text.
fn xml_lines(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in text.split('<').skip(1) {
        let Some((tag, value)) = part.split_once('>') else {
            continue;
        };
        if tag.starts_with(['/', '?', '!']) || value.trim().is_empty() {
            continue;
        }
        let name = tag.split_whitespace().next().unwrap_or_default();
        out.push(format!("{name}: {}", text_value(name, value.trim())));
    }
    out
}

fn names(folder: &Path) -> Result<Vec<String>, std::io::Error> {
    let mut out: Vec<String> = fs::read_dir(folder)?
        .flatten()
        .map(|e| {
            let end = if e.path().is_dir() { "/" } else { "" };
            format!("{}{end}", e.file_name().to_string_lossy())
        })
        .collect();
    out.sort_by_key(|n| n.to_lowercase());
    Ok(out)
}

/// Replaces the user's name where it is a whole word, such as a folder.
fn hide(text: &str, user: &str) -> String {
    if user.is_empty() {
        return text.into();
    }
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(user) {
        let (before, after) = (&rest[..at], &rest[at + user.len()..]);
        let whole = !before.ends_with(char::is_alphanumeric)
            && !after.starts_with(char::is_alphanumeric)
            // Nothing before it here, but maybe before this part of the text.
            && !(before.is_empty() && out.ends_with(char::is_alphanumeric));
        out += before;
        out += if whole { "USER" } else { user };
        rest = after;
    }
    out + rest
}

pub fn text(sys: &System) -> String {
    let user = std::env::var("USER").unwrap_or_default();
    hide(&collect(sys), &user)
}

fn collect(sys: &System) -> String {
    let mut out =
        vec![
        format!("Timbrarian test report, version {}", env!("CARGO_PKG_VERSION")),
        system(),
        "Serial numbers, license data and other values are left out. Only their length is shown."
            .into(),
    ];
    let mut warnings = Vec::new();
    let volumes = sys.volumes();
    out.push(format!(
        "Start drive: {}",
        volumes.start.as_deref().unwrap_or("unknown")
    ));
    let (libraries, programs) = classify(&read_registry(sys, &mut warnings));
    out.push(format!(
        "\n== Libraries as Timbrarian reads them: {} ==",
        libraries.len()
    ));
    for l in &libraries {
        let state = match fs::metadata(&l.content_dir) {
            Ok(m) if m.is_dir() => "found".to_string(),
            Ok(_) => "not a folder".into(),
            Err(e) => e.to_string(),
        };
        out.push(format!("{}: {} ({state})", l.name, l.content_dir));
    }
    out.push(format!("\n== Programs: {} ==", programs.len()));
    out.extend(programs);

    for root in [FileRoot::MacPreferences, FileRoot::MacUserPreferences] {
        let folder = sys.folder(root);
        out.push(format!("\n== {} ==", folder.display()));
        let list = names(&folder).unwrap_or_else(|e| {
            out.push(format!("could not be read: {e}"));
            Vec::new()
        });
        for name in list {
            if registry::product(&name).is_none() {
                // Other files that may be NI's, under a name that isn't expected.
                if name
                    .to_lowercase()
                    .replace('-', "")
                    .contains("nativeinstruments")
                {
                    out.push(format!("[{name}] not read"));
                }
                continue;
            }
            out.push(format!("[{name}]"));
            match plist::Value::from_file(folder.join(&name)) {
                Ok(plist::Value::Dictionary(d)) => {
                    out.extend(
                        d.iter()
                            .map(|(k, v)| format!("  {k}: {}", plist_value(k, v))),
                    );
                }
                Ok(_) => out.push("  not a group of settings".into()),
                Err(e) => out.push(format!("  could not be read: {e}")),
            }
        }
    }

    for root in [FileRoot::InstalledProducts, FileRoot::ServiceCenter] {
        let folder = sys.folder(root);
        out.push(format!("\n== {} ==", folder.display()));
        let list = match names(&folder) {
            Ok(l) => l,
            Err(e) => {
                out.push(format!("could not be read: {e}"));
                continue;
            }
        };
        let is_record = |n: &&String| {
            let n = n.to_lowercase();
            n.ends_with(".json") || n.ends_with(".xml")
        };
        for name in list.iter().filter(is_record).take(EXAMPLES) {
            out.push(format!("[{name}]"));
            let data = fs::read(folder.join(name)).unwrap_or_default();
            if let Ok(serde_json::Value::Object(o)) = serde_json::from_slice(&data) {
                out.extend(
                    o.iter()
                        .map(|(k, v)| format!("  {k}: {}", json_value(k, v))),
                );
            } else {
                let lines = xml_lines(&String::from_utf8_lossy(&data));
                out.extend(lines.iter().take(60).map(|l| format!("  {l}")));
            }
        }
        out.push(format!("All {} files: {}", list.len(), list.join(", ")));
    }

    let service_center = sys.folder(FileRoot::ServiceCenter);
    let shared = service_center.parent().unwrap_or(&service_center);
    for folder in [
        shared.to_path_buf(),
        sys.folder(FileRoot::PublicDocuments),
        sys.folder(FileRoot::LocalSettings),
    ] {
        out.push(format!("\n== Names in {} ==", folder.display()));
        match names(&folder) {
            Ok(l) => out.extend(l),
            Err(e) => out.push(format!("could not be read: {e}")),
        }
    }
    out.push(format!("\n== Warnings: {} ==", warnings.len()));
    out.extend(warnings);
    out.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_only_whole_names() {
        assert_eq!(
            hide("/Users/ann/Lib ann:x Joann annual annann", "ann"),
            "/Users/USER/Lib USER:x Joann annual annann"
        );
        assert_eq!(hide("abc", ""), "abc");
    }

    #[test]
    fn shows_no_secrets() {
        let lines = xml_lines(
            "<?xml?><P><RegKey>Noire</RegKey><Serial>12345</Serial><Auth><JDX>ABCD</JDX></Auth></P>",
        );
        assert_eq!(
            lines,
            [
                "RegKey: text \"Noire\"",
                "Serial: text, 5 characters",
                "JDX: text, 4 characters"
            ]
        );
    }
}
