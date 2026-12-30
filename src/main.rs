// Copyright (C) 2026 Shawn Johnson
// SPDX-License-Identifier: GPL-3.0-only

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod duplicates_tab;
mod libraries_tab;
mod manual;
mod start;
mod theme;
mod vendor_ui;

fn main() {
    start::main();
}
