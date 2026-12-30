// Copyright (C) 2026 Shawn Johnson
// SPDX-License-Identifier: GPL-3.0-only

//! Path helpers that work on text, because the paths come from NI's records.

use std::path::Path;

/// Where a Mac puts every drive except the one it starts from.
const VOLUMES: &str = "/Volumes";

/// Folder path without trailing separators, with backslashes on Windows. A drive root keeps its
/// separator.
pub fn normalize(path: &str) -> String {
    if cfg!(not(windows)) {
        // A name may start or end with a space here.
        let trimmed = path.trim_end_matches('/');
        return if trimmed.is_empty() && !path.is_empty() {
            "/".into()
        } else {
            trimmed.into()
        };
    }
    let p = path.trim().replace('/', "\\");
    let trimmed = p.trim_end_matches('\\');
    if trimmed.len() == 2 && trimmed.ends_with(':') {
        format!("{trimmed}\\")
    } else {
        trimmed.to_string()
    }
}

pub fn same(a: &str, b: &str) -> bool {
    normalize(a).to_lowercase() == normalize(b).to_lowercase()
}

/// Compared in any letter case, like all paths here.
fn is_volumes(folder: &Path) -> bool {
    folder.as_os_str().eq_ignore_ascii_case(VOLUMES)
}

/// The top folder of the drive that holds `path`: `K:\`, or on a Mac `/Volumes/Samples` or `/`.
pub fn volume_root(path: &Path) -> &Path {
    let mut last = path;
    for folder in path.ancestors() {
        if cfg!(not(windows)) && folder.parent().is_some_and(is_volumes) {
            return folder;
        }
        last = folder;
    }
    last
}

/// Whether `folder` holds `path`. On a Mac, the start drive doesn't hold the other drives, although
/// their paths are below it.
pub fn holds(folder: &Path, path: &Path) -> bool {
    path.starts_with(folder)
        && (cfg!(windows) || folder.parent().is_some() || volume_root(path) == volume_root(folder))
}

/// Splits `K:\a\b` into (`K:`, [`a`, `b`]).
pub fn split_drive(path: &str) -> Option<(String, Vec<String>)> {
    let p = normalize(path);
    let (drive, rest) = p.split_at_checked(2)?;
    if !drive.ends_with(':') {
        return None;
    }
    Some((
        drive.to_string(),
        rest.split('\\')
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect(),
    ))
}

/// Replaces folder `from` with `to` in text that may hold the path plainly, with forward slashes,
/// or with escaped backslashes (JSON). Matches whole folder names only, in any letter case.
pub fn replace_folder(text: &str, from: &str, to: &str) -> String {
    let (from, to) = (normalize(from), normalize(to));
    let mut out = text.to_string();
    for sep in ["\\\\", "\\", "/"] {
        out = replace_whole(&out, &from.replace('\\', sep), &to.replace('\\', sep));
    }
    out
}

fn replace_whole(text: &str, from: &str, to: &str) -> String {
    let needle: Vec<char> = from.chars().collect();
    let hay: Vec<char> = text.chars().collect();
    let eq = |a: char, b: char| a == b || a.to_lowercase().eq(b.to_lowercase());
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < hay.len() {
        let end = i + needle.len();
        let hit = !needle.is_empty()
            && end <= hay.len()
            && needle.iter().zip(&hay[i..end]).all(|(a, b)| eq(*a, *b))
            && hay
                .get(end)
                .is_none_or(|c| matches!(c, '\\' | '/' | '"' | '<' | '\'' | '\r' | '\n'));
        if hit {
            out.push_str(to);
            i = end;
        } else {
            out.push(hay[i]);
            i += 1;
        }
    }
    out
}

/// Whether `rel` stays inside the folder it is joined to.
pub fn is_safe_relative(rel: &str) -> bool {
    !rel.is_empty()
        && !rel.contains([':', '\\', '\0'])
        && rel
            .split('/')
            .all(|p| !p.is_empty() && p != "." && p != "..")
}

#[cfg(all(test, not(windows)))]
mod mac_tests {
    use super::*;

    #[test]
    fn keeps_drives_apart() {
        let root = |p: &str| volume_root(Path::new(p)).display().to_string();
        assert_eq!(root("/Volumes/My SSD/NI/Noire"), "/Volumes/My SSD");
        assert_eq!(root("/Volumes/My SSD"), "/Volumes/My SSD");
        assert_eq!(root("/Users/Shared/Noire"), "/");
        assert_eq!(root("/"), "/");
        let holds = |a: &str, b: &str| holds(Path::new(a), Path::new(b));
        assert!(holds("/", "/Users/Shared"));
        assert!(holds("/", "/"));
        assert!(!holds("/", "/Volumes/My SSD/NI"));
        assert!(holds("/Volumes/My SSD", "/Volumes/My SSD/NI"));
        assert!(!holds("/Volumes/My SSD", "/Volumes/My SSD 2/NI"));
        assert_eq!(normalize("/Users/Shared/Noire/"), "/Users/Shared/Noire");
        assert_eq!(normalize("/"), "/");
        assert!(same("/Users/shared/noire/", "/Users/Shared/Noire"));
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn replaces_every_spelling_but_not_longer_names() {
        let t = r#"{"a":"K:\\NI\\Una Corda","b":"K:/NI/Una Corda/x","c":"K:\\NI\\Una Corda 2"} <D>k:\ni\una corda</D>"#;
        let r = replace_folder(t, r"K:\NI\Una Corda\", r"E:\Lib\Una Corda");
        assert_eq!(
            r,
            r#"{"a":"E:\\Lib\\Una Corda","b":"E:/Lib/Una Corda/x","c":"K:\\NI\\Una Corda 2"} <D>E:\Lib\Una Corda</D>"#
        );
    }

    #[test]
    fn rejects_paths_that_escape() {
        assert!(is_safe_relative("Kontakt 8/komplete.db3"));
        for bad in ["", "../x", "a/../b", "/x", "C:/x", "a\\b", "a//b"] {
            assert!(!is_safe_relative(bad), "{bad}");
        }
    }

    #[test]
    fn splits_drives() {
        assert_eq!(
            split_drive("K:/a/b/"),
            Some(("K:".into(), vec!["a".into(), "b".into()]))
        );
        assert_eq!(split_drive(r"\\server\x"), None);
        assert_eq!(normalize("K:"), "K:\\");
    }
}
