// Copyright (C) 2026 Shawn Johnson
// SPDX-License-Identifier: GPL-3.0-only

//! Back up and restore Native Instruments library registrations and plug-in locations.
//!
//! Sample content is never copied. A backup holds the records that tell Native Access and Kontakt
//! where the content is, plus a list of where plug-ins and Kontakt instruments were found.

pub mod backup;
#[cfg(not(windows))]
pub mod checkup;
pub mod duplicates;
pub mod libraries;
pub mod model;
pub mod paths;
pub mod registry;
pub mod report;
pub mod restore;
pub mod scan;
pub mod signature;
pub mod system;
pub mod vendor;
