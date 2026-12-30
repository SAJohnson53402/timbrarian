// Copyright (C) 2026 Shawn Johnson
// SPDX-License-Identifier: GPL-3.0-only

//! Recognizes Native Instruments files by their first bytes, not only by their names.

use std::{fs::File, io::Read, path::Path};

/// First four bytes of older Kontakt and Battery files, as saved on Windows. Files saved on an
/// older Mac have them reversed.
const KONTAKT: [[u8; 4]; 4] = [
    [0x5e, 0xe5, 0x6e, 0xb3], // Kontakt 1 instrument
    [0x5a, 0xe5, 0xd6, 0xa4], // Kontakt 1 multi
    [0x12, 0x90, 0xa8, 0x7f], // Kontakt 2 to 4.1 instrument
    [0x01, 0xef, 0x85, 0xab], // Kontakt 2 to 4.1 multi
];
/// Kontakt resource and monolith container.
const RESOURCE: [u8; 4] = [0x54, 0xac, 0x70, 0x5e];
/// Newer container that holds several files in one.
const CONTAINER: &[u8] = b"/\\ NI FC MTD";

/// Whether the file starts the way Native Instruments files do. `None` when it can't be read.
pub fn is_native_instruments(path: &Path) -> Option<bool> {
    let mut head = Vec::with_capacity(16);
    File::open(path)
        .ok()?
        .take(16)
        .read_to_end(&mut head)
        .ok()?;
    Some(matches_header(&head))
}

fn matches_header(head: &[u8]) -> bool {
    let first: Option<[u8; 4]> = head.get(..4).and_then(|b| b.try_into().ok());
    let Some(first) = first else { return false };
    let reversed = [first[3], first[2], first[1], first[0]];
    head.get(12..16) == Some(b"hsin")
        || head.starts_with(CONTAINER)
        || KONTAKT.contains(&first)
        || KONTAKT.contains(&reversed)
        || first == RESOURCE
        || reversed == RESOURCE
        // NKS sounds and snapshots.
        || (&first == b"RIFF" && head.get(8..12) == Some(b"NIKS"))
}

#[cfg(test)]
mod tests {
    use super::matches_header;

    #[test]
    fn knows_each_header() {
        for good in [
            &b"\x10\0\0\0\0\0\0\0\x01\0\0\0hsin"[..],
            b"/\\ NI FC MTD  /\\",
            b"\x12\x90\xa8\x7f\0\0",
            b"\x7f\xa8\x90\x12\0\0",
            b"RIFF\x10\0\0\0NIKS",
        ] {
            assert!(matches_header(good), "{good:?}");
        }
        for bad in [
            &b""[..],
            b"MZ",
            b"RIFF\x10\0\0\0WAVE",
            b"<?xml version=\"1.0\"?>",
        ] {
            assert!(!matches_header(bad), "{bad:?}");
        }
    }
}
