// Copyright (C) 2026 Shawn Johnson
// SPDX-License-Identifier: GPL-3.0-only

use crate::{
    app::{App, Outcome},
    duplicates_tab::size,
    theme::{self, BAD, GOOD, WARN, card, page_title, primary},
    vendor_ui::{self, Request},
};
use eframe::egui::{self, RichText, Ui};
use egui_extras::{Column, TableBuilder};
use keeper::{
    libraries::{self, Archived, Done, Installed},
    scan, system,
    vendor::{Edits, Vendor, folder_key},
};
use std::path::{Path, PathBuf};

/// One change, waiting for the user's yes.
#[derive(Clone)]
enum Change {
    Move(Installed, PathBuf),
    Archive(Installed, PathBuf),
    /// The library and its new folder.
    Restore(Archived, PathBuf),
}

#[derive(Default)]
pub(crate) struct State {
    lists: Option<(Vec<Installed>, Vec<Archived>)>,
    /// Read the lists again as soon as nothing else runs.
    pub refresh: bool,
    filter: String,
    archive_in: Option<PathBuf>,
    /// Folders the user pointed to, to look for archives in.
    extra: Vec<PathBuf>,
    /// The change to confirm, and the NI programs that must be closed first.
    confirm: Option<(Change, Vec<String>)>,
    /// What was done, such as "Archived".
    report: Option<(&'static str, Done)>,
    /// The library whose vendor is to be changed.
    vendor: Option<Request>,
}

impl State {
    pub fn found(&mut self, installed: Vec<Installed>, archived: Vec<Archived>) {
        self.lists = Some((installed, archived));
    }

    pub fn changed(&mut self, what: &'static str, done: Done) {
        self.report = Some((what, done));
        self.refresh = true;
    }

    fn ask(&mut self, change: Change) {
        self.confirm = Some((change, system::running_ni_programs()));
    }
}

fn pick(title: String) -> Option<PathBuf> {
    rfd::FileDialog::new().set_title(title).pick_folder()
}

impl App {
    /// Whether the lists have been read at least once.
    pub(crate) fn libraries_opened(&mut self) {
        if self.libraries.lists.is_none() {
            self.libraries.refresh = true;
        }
    }

    pub(crate) fn read_libraries(&mut self, ctx: &egui::Context) {
        self.libraries.refresh = false;
        let sys = self.system.clone();
        let mut places = system::drives();
        places.extend(self.libraries.extra.clone());
        places.extend(self.libraries.archive_in.clone());
        self.start_stoppable(ctx, move |p, stop| {
            let installed = libraries::list(&sys, p, stop)?;
            p("Looking for archived libraries");
            Ok(Outcome::Libraries(
                installed,
                libraries::find_archived(&places),
            ))
        });
    }

    pub(crate) fn libraries_tab(&mut self, ui: &mut Ui) {
        page_title(
            ui,
            "Library Actions",
            "Move libraries that NI software uses to another drive, or archive them to save space.",
        );
        let state = &mut self.libraries;
        if let Some((what, done)) = &state.report {
            card(ui, |ui| done_ui(ui, what, done));
        }
        let lists = state.lists.take();
        if let Some((installed, archived)) = &lists {
            card(ui, |ui| state.installed_ui(ui, installed, &self.vendors));
            card(ui, |ui| state.archived_ui(ui, archived, &self.vendors));
        }
        if state.lists.is_none() {
            state.lists = lists;
        }
        if ui.button("Refresh the lists").clicked() {
            state.refresh = true;
        }
        if let Some(request) = state.vendor.take() {
            self.edit_vendor(request);
        }
    }

    pub(crate) fn libraries_confirm(&mut self, ctx: &egui::Context) {
        let Some((change, running)) = self.libraries.confirm.clone() else {
            return;
        };
        let (mut cancel, mut go) = (false, false);
        egui::Modal::new(egui::Id::unique("libraries"))
            .frame(theme::dialog())
            .show(ctx, |ui| {
                ui.set_width(620.0);
                let action = if running.is_empty() {
                    change_ui(ui, &change)
                } else {
                    ui.label(theme::bold("Close these programs first").size(20.0));
                    ui.label(running.join(", "));
                    ui.label("They may be using the library. Close your music software too.");
                    "Check again"
                };
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let plain = egui::Button::new("Cancel").min_size(egui::vec2(0.0, 34.0));
                    cancel = ui.add(plain).clicked();
                    go = ui.add(primary(action)).clicked();
                });
            });
        if cancel {
            self.libraries.confirm = None;
        } else if go {
            let now = system::running_ni_programs();
            if running.is_empty() && now.is_empty() {
                self.libraries.confirm = None;
                self.begin_change(ctx, change);
            } else {
                self.libraries.confirm = Some((change, now));
            }
        }
    }

    fn begin_change(&mut self, ctx: &egui::Context, change: Change) {
        self.libraries.report = None;
        let sys = self.system.clone();
        self.start_stoppable(ctx, move |p, stop| {
            let (what, done) = match &change {
                Change::Move(lib, into) => ("Moved", libraries::move_to(&sys, lib, into, p, stop)?),
                Change::Archive(lib, into) => {
                    ("Archived", libraries::archive(&sys, lib, into, p, stop)?)
                }
                Change::Restore(lib, to) => {
                    ("Restored", libraries::restore(&sys, lib, to, p, stop)?)
                }
            };
            Ok(Outcome::Changed(what, done))
        });
    }
}

impl State {
    fn vendor_cell(
        &mut self,
        ui: &mut Ui,
        names: &[String],
        dir: &Path,
        found: &Option<Vendor>,
        edits: &Edits,
    ) {
        let key = folder_key(dir);
        if vendor_ui::cell(ui, edits.shown(&key, found.as_ref())) {
            self.vendor = Some(Request {
                keys: vec![key],
                name: names.join(", "),
                found: found.clone(),
            });
        }
    }

    fn installed_ui(&mut self, ui: &mut Ui, installed: &[Installed], edits: &Edits) {
        let total = installed.iter().map(|l| l.bytes).sum();
        ui.label(theme::bold(format!(
            "Used by Native Instruments software: {} ({})",
            installed.len(),
            size(total)
        )));
        ui.label(
            RichText::new("Move keeps a library playable from its new drive. Archive takes it off NI's list until you restore it.")
                .weak(),
        );
        ui.horizontal(|ui| {
            ui.label("Find");
            ui.text_edit_singleline(&mut self.filter);
        });
        let wanted = self.filter.to_lowercase();
        let shown: Vec<&Installed> = installed
            .iter()
            .filter(|l| {
                let vendor = edits.shown(&folder_key(&l.dir), l.vendor.as_ref());
                let vendor = vendor.map_or("", |v| v.0);
                format!("{} {vendor} {}", l.names.join(" "), l.dir.display())
                    .to_lowercase()
                    .contains(&wanted)
            })
            .collect();
        table(
            ui,
            "installed",
            420.0,
            178.0,
            shown.len(),
            |i, ui, column| {
                let lib = shown[i];
                match column {
                    0 => text(ui, &lib.names.join(", ")),
                    1 => self.vendor_cell(ui, &lib.names, &lib.dir, &lib.vendor, edits),
                    2 => text(ui, &size(lib.bytes)),
                    3 => {
                        ui.add_enabled_ui(lib.problem.is_none(), |ui| {
                            let why = lib.problem.as_deref().unwrap_or_default();
                            let button = ui.small_button("Move…").on_disabled_hover_text(why);
                            if button.clicked()
                                && let Some(into) =
                                    pick(format!("Folder or drive to move {} to", lib.names[0]))
                            {
                                self.ask(Change::Move(lib.clone(), into));
                            }
                            let button = ui.small_button("Archive…").on_disabled_hover_text(why);
                            if button.clicked()
                                && let Some(into) =
                                    pick(format!("Where to keep the archive of {}", lib.names[0]))
                            {
                                self.archive_in = Some(into.clone());
                                self.ask(Change::Archive(lib.clone(), into));
                            }
                        });
                    }
                    _ => match &lib.problem {
                        Some(why) => {
                            let all = format!("{why}: {}", lib.dir.display());
                            ui.add(egui::Label::new(RichText::new(&all).color(WARN)).truncate())
                                .on_hover_text(all);
                        }
                        None => text(ui, &lib.dir.display().to_string()),
                    },
                };
            },
        );
    }

    fn archived_ui(&mut self, ui: &mut Ui, archived: &[Archived], edits: &Edits) {
        ui.label(theme::bold(format!(
            "Archived libraries: {}",
            archived.len()
        )));
        ui.label(
            RichText::new(
                "Restore puts a library back on NI's list, in its old folder or another one.",
            )
            .weak(),
        );
        if !archived.is_empty() {
            table(
                ui,
                "archived",
                300.0,
                225.0,
                archived.len(),
                |i, ui, column| {
                    let lib = &archived[i];
                    match column {
                        0 => text(ui, &lib.names.join(", ")),
                        1 => self.vendor_cell(ui, &lib.names, &lib.original, &lib.vendor, edits),
                        2 => text(ui, &size(lib.bytes)),
                        3 => {
                            let button = ui
                                .small_button("Restore…")
                                .on_hover_text(format!("To {}", lib.original.display()));
                            if button.clicked() {
                                self.ask(Change::Restore(lib.clone(), lib.original.clone()));
                            }
                            let button = ui.small_button("Restore to…");
                            if button.clicked()
                                && let Some(into) =
                                    pick(format!("Folder or drive to put {} in", lib.names[0]))
                                && let Some(name) = lib.original.file_name()
                            {
                                self.ask(Change::Restore(lib.clone(), into.join(name)));
                            }
                        }
                        _ => text(ui, &lib.folder.display().to_string()),
                    };
                },
            );
        }
        if ui
            .button("Look in another folder…")
            .on_hover_text("For an archive that is not near the top of a drive")
            .clicked()
            && let Some(folder) = pick("Folder that holds the archive".into())
        {
            self.extra.push(folder);
            self.refresh = true;
        }
    }
}

fn text(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(text).truncate());
}

/// Name, vendor, size, buttons and folder.
fn table(
    ui: &mut Ui,
    id: &str,
    height: f32,
    buttons: f32,
    rows: usize,
    mut cell: impl FnMut(usize, &mut Ui, usize),
) {
    TableBuilder::new(ui)
        .id_salt(id)
        .striped(true)
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .max_scroll_height(height)
        .column(Column::initial(180.0).resizable(true).clip(true))
        .column(Column::initial(150.0).resizable(true).clip(true))
        .column(Column::exact(70.0))
        .column(Column::exact(buttons))
        .column(Column::remainder().clip(true))
        .header(20.0, |mut h| {
            for t in ["Library", "Vendor", "Size", "", "Folder"] {
                h.col(|ui| {
                    ui.strong(t);
                });
            }
        })
        .body(|body| {
            body.rows(28.0, rows, |mut row| {
                let i = row.index();
                for column in 0..5 {
                    row.col(|ui| cell(i, ui, column));
                }
            });
        });
}

fn from_to(ui: &mut Ui, from: &Path, to: &Path) {
    egui::Grid::new("from-to").num_columns(2).show(ui, |ui| {
        for (label, path) in [("From", from), ("To", to)] {
            ui.label(RichText::new(label).weak());
            ui.add(egui::Label::new(path.display().to_string()).wrap());
            ui.end_row();
        }
    });
}

/// Explains the change and returns the name of its button.
fn change_ui(ui: &mut Ui, change: &Change) -> &'static str {
    let title = |ui: &mut Ui, what: &str, names: &[String], bytes| {
        let text = format!("{what} {} ({})?", names.join(", "), size(bytes));
        ui.label(theme::bold(text).size(20.0));
    };
    let action = match change {
        Change::Move(lib, into) => {
            title(ui, "Move", &lib.names, lib.bytes);
            from_to(
                ui,
                &lib.dir,
                &into.join(lib.dir.file_name().unwrap_or_default()),
            );
            ui.add_space(6.0);
            ui.label("NI software is pointed to the new folder. Music projects may ask once where the samples are.");
            "Move"
        }
        Change::Archive(lib, into) => {
            title(ui, "Archive", &lib.names, lib.bytes);
            from_to(ui, &lib.dir, &into.join(scan::ARCHIVE));
            ui.add_space(6.0);
            ui.label("The library comes off NI's list, and projects that use it won't find its sounds until you restore it.");
            ui.colored_label(
                WARN,
                "Native Access may offer to install it again, and may ask you to activate it after a restore. Try this with one library first.",
            );
            "Archive"
        }
        Change::Restore(lib, to) => {
            title(ui, "Restore", &lib.names, lib.bytes);
            from_to(ui, &lib.folder, to);
            ui.add_space(6.0);
            ui.label("The library goes back on NI's list and leaves the archive.");
            "Restore"
        }
    };
    ui.label("On another drive, each copied file is compared with the original before the original is removed.");
    action
}

fn done_ui(ui: &mut Ui, what: &str, done: &Done) {
    ui.colored_label(
        if done.notes.is_empty() { GOOD } else { WARN },
        format!("{what}: {} ({})", done.name, size(done.bytes)),
    );
    from_to(ui, &done.from, &done.to);
    for note in &done.notes {
        ui.colored_label(BAD, note);
    }
    ui.label("Open Native Access and Kontakt to check that they show it as you expect.");
}
