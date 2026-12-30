// Copyright (C) 2026 Shawn Johnson
// SPDX-License-Identifier: GPL-3.0-only

//! The readable report that comes with each backup.

use crate::model::{Backup, FileRoot, ItemKind, RegRoot};
use crate::system::COMPUTER;
use crate::vendor::Source;
use std::path::Path;

const STYLE: &str = "body{font:15px/1.5 'Segoe UI',system-ui,sans-serif;max-width:1100px;margin:32px auto;padding:0 20px;color:#1c1f23}\
h1{font-size:26px;margin-bottom:0}h2{font-size:18px;margin-top:32px}\
table{border-collapse:collapse;width:100%}th,td{text-align:left;padding:5px 10px;border-bottom:1px solid #dde1e6;vertical-align:top;overflow-wrap:anywhere}\
th{font-weight:600}.n{text-align:right;white-space:nowrap}.bad{color:#b3261e}.note{color:#5b636d}";

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// A titled table. Cells are plain text. Numeric columns are listed in `numbers`.
fn table(out: &mut String, title: &str, head: &[&str], numbers: &[usize], rows: &[Vec<String>]) {
    *out += &format!("<h2>{} ({})</h2>", escape(title), rows.len());
    if rows.is_empty() {
        *out += "<p class=note>None.</p>";
        return;
    }
    let class = |i: usize| if numbers.contains(&i) { " class=n" } else { "" };
    *out += "<table><tr>";
    for (i, h) in head.iter().enumerate() {
        *out += &format!("<th{}>{}</th>", class(i), escape(h));
    }
    *out += "</tr>";
    for row in rows {
        *out += "<tr>";
        for (i, cell) in row.iter().enumerate() {
            *out += &format!("<td{}>{}</td>", class(i), escape(cell));
        }
        *out += "</tr>";
    }
    *out += "</table>";
}

fn size(bytes: u64) -> String {
    if bytes >= 1 << 20 {
        format!("{:.1} MB", bytes as f64 / (1u64 << 20) as f64)
    } else {
        format!("{} KB", bytes.div_ceil(1024))
    }
}

fn folder_name(root: FileRoot) -> &'static str {
    match root {
        FileRoot::InstalledProducts => "Installed products",
        FileRoot::ServiceCenter => "Service Center",
        FileRoot::ServiceCenter32 => "Service Center (32-bit)",
        FileRoot::LocalSettings => "AppData Local",
        FileRoot::RoamingSettings => "AppData Roaming",
        FileRoot::Ntk => "NTK",
        FileRoot::PublicDocuments => "Public Documents",
        FileRoot::UserDocuments => "Documents",
        FileRoot::MacPreferences => "Preferences, all users",
        FileRoot::MacUserPreferences => "Preferences, this user",
    }
}

fn key_name(root: RegRoot) -> &'static str {
    if cfg!(not(windows)) {
        return match root {
            RegRoot::UserNi => "Preferences, this user",
            _ => "Preferences, all users",
        };
    }
    match root {
        RegRoot::MachineNi => r"HKEY_LOCAL_MACHINE\SOFTWARE\Native Instruments",
        RegRoot::MachineNi32 => r"HKEY_LOCAL_MACHINE\SOFTWARE\WOW6432Node\Native Instruments",
        RegRoot::UserNi => r"HKEY_CURRENT_USER\SOFTWARE\Native Instruments",
        RegRoot::MachineVst => r"HKEY_LOCAL_MACHINE\SOFTWARE\VST",
        RegRoot::MachineVst32 => r"HKEY_LOCAL_MACHINE\SOFTWARE\WOW6432Node\VST",
    }
}

/// The vendor's name. A guess says so.
fn vendor(found: Option<(&str, Source)>) -> String {
    match found {
        Some((name, Source::Guess)) => format!("{name} (guess)"),
        Some((name, _)) => name.into(),
        None => String::new(),
    }
}

pub fn html(b: &Backup) -> String {
    let mut out = format!(
        "<!DOCTYPE html><html lang=en><meta charset=utf-8><title>Timbrarian report</title><style>{STYLE}</style>\
         <h1>Timbrarian report</h1><p class=note>Backup made {}</p>\
         <p>This lists what the backup holds and where your content was found. Instruments, samples and plug-ins stay in their own folders and are not in the backup.</p>",
        b.created.format("%B %-d, %Y at %H:%M")
    );
    let missing = b
        .libraries
        .iter()
        .filter(|l| !Path::new(&l.content_dir).is_dir())
        .count();
    if missing > 0 {
        out += &format!(
            "<p class=bad>Registered libraries whose folder was not found: {missing}.</p>"
        );
    }
    let paths = |list: &[std::path::PathBuf]| {
        list.iter()
            .map(|p| vec![p.display().to_string()])
            .collect::<Vec<_>>()
    };
    table(
        &mut out,
        "Locations searched",
        &["Location"],
        &[],
        &paths(&b.locations),
    );
    let libraries: Vec<_> = b
        .libraries
        .iter()
        .map(|l| {
            let state = if Path::new(&l.content_dir).is_dir() {
                "Found"
            } else {
                "Folder not found"
            };
            vec![
                l.name.clone(),
                vendor(b.library_vendor(l)),
                l.content_dir.clone(),
                state.into(),
            ]
        })
        .collect();
    table(
        &mut out,
        "Registered NI libraries",
        &["Library", "Vendor", "Location", "Status"],
        &[],
        &libraries,
    );
    table(
        &mut out,
        &format!("Library folders not registered on this {COMPUTER}"),
        &["Location"],
        &[],
        &paths(&b.unregistered),
    );
    let programs: Vec<_> = b.programs.iter().map(|p| vec![p.clone()]).collect();
    table(
        &mut out,
        "NI programs to reinstall after a reset",
        &["Program"],
        &[],
        &programs,
    );
    for kind in ItemKind::ALL {
        let rows: Vec<_> = b
            .items
            .iter()
            .filter(|i| i.kind == kind)
            .map(|i| {
                let mut row = vec![
                    i.name.clone(),
                    vendor(b.item_vendor(i)),
                    i.path.display().to_string(),
                ];
                if kind.is_folder() {
                    row.push(i.count.to_string());
                }
                row
            })
            .collect();
        if kind.is_folder() {
            table(
                &mut out,
                &format!("{} folders", kind.label()),
                &["Name", "Vendor", "Location", "Files"],
                &[3],
                &rows,
            );
        } else if !rows.is_empty() {
            table(
                &mut out,
                &format!("{} plug-ins", kind.label()),
                &["Name", "Vendor", "Location"],
                &[],
                &rows,
            );
        }
    }
    let keys: Vec<_> = RegRoot::ALL
        .into_iter()
        .map(|r| (r, b.registry.iter().filter(|k| k.root == r).count()))
        .filter(|(_, n)| *n > 0)
        .map(|(r, n)| vec![key_name(r).to_string(), n.to_string()])
        .collect();
    table(
        &mut out,
        if cfg!(windows) {
            "Registry keys saved"
        } else {
            "NI preference files read"
        },
        if cfg!(windows) {
            &["Key", "Keys inside"]
        } else {
            &["Folder", "Files"]
        },
        &[1],
        &keys,
    );
    let files: Vec<_> = b
        .files
        .iter()
        .map(|f| {
            let purpose = if f.activation {
                "License and activation folders"
            } else {
                "Library records and settings"
            };
            vec![
                folder_name(f.root).into(),
                f.rel.clone(),
                purpose.into(),
                size(f.size),
            ]
        })
        .collect();
    table(
        &mut out,
        "Files saved",
        &["Folder", "File", "Saved for", "Size"],
        &[3],
        &files,
    );
    if !b.unrecognized.is_empty() {
        table(
            &mut out,
            "Files that don't look like real Kontakt instruments",
            &["Location"],
            &[],
            &paths(&b.unrecognized),
        );
    }
    let warnings: Vec<_> = b.warnings.iter().map(|w| vec![w.clone()]).collect();
    table(&mut out, "Warnings", &["Warning"], &[], &warnings);
    out + "</html>"
}
