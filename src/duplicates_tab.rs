// Copyright (C) 2026 Shawn Johnson
// SPDX-License-Identifier: GPL-3.0-only

use crate::{
    app::{App, Outcome, details},
    theme::{self, BAD, GOOD, WARN, card, page_title, primary},
    vendor_ui::{self, Request},
};
use eframe::egui::{self, Color32, RichText, Ui};
use keeper::{
    duplicates::{self, Action, Match, Report, Set},
    scan, system,
    vendor::{Edits, folder_key},
};
use std::path::PathBuf;

const YELLOW: Color32 = Color32::from_rgb(250, 204, 21);
/// What has to be typed, exactly, before anything is deleted.
const AGREE: &str = "AGREE";
const LIGHT_YELLOW: Color32 = Color32::from_rgb(255, 245, 157);
const RED: Color32 = Color32::from_rgb(200, 30, 30);

#[derive(Default)]
pub(crate) struct State {
    sets: Option<Vec<Set>>,
    archive_in: Option<PathBuf>,
    report: Option<Report>,
    /// Open while asking for confirmation. Holds the NI programs that must be closed first.
    confirm: Option<Vec<String>>,
    /// Open while asking for a typed agreement to delete. Holds what was typed so far.
    agree: Option<String>,
    /// Archive All was used, so say which copies it left alone.
    archived_all: bool,
}

impl State {
    pub fn found(&mut self, sets: Vec<Set>) {
        self.sets = Some(sets);
        self.archived_all = false;
    }

    pub fn cleaned(&mut self, report: Report) {
        self.sets = None;
        self.report = Some(report);
    }

    pub fn clear(&mut self) {
        self.sets = None;
    }

    /// The copies that `wanted` accepts.
    fn chosen(&self, wanted: impl Fn(&Set, usize) -> bool) -> Chosen {
        let mut out = Chosen::default();
        for set in self.sets.iter().flatten() {
            for (i, copy) in set
                .copies
                .iter()
                .enumerate()
                .filter(|(i, _)| wanted(set, *i))
            {
                let path = copy.path.display().to_string();
                out.bytes += copy.bytes;
                out.lines.push(match set.compare(i) {
                    Match::Different {
                        only_here,
                        other_size,
                    } => {
                        format!(
                            "{path}  (files only here: {only_here}, with another size: {other_size})"
                        )
                    }
                    _ => path,
                });
            }
        }
        out
    }
}

/// Copies picked for the same action.
#[derive(Default)]
struct Chosen {
    lines: Vec<String>,
    bytes: u64,
}

fn differs(set: &Set, i: usize) -> bool {
    matches!(set.compare(i), Match::Different { .. })
}

pub(crate) fn size(bytes: u64) -> String {
    match bytes {
        b if b >= 1 << 30 => format!("{:.1} GB", b as f64 / (1u64 << 30) as f64),
        b if b >= 1 << 20 => format!("{:.0} MB", b as f64 / (1u64 << 20) as f64),
        b => format!("{} KB", b.div_ceil(1024)),
    }
}

impl App {
    pub(crate) fn duplicates_tab(&mut self, ui: &mut Ui) {
        page_title(
            ui,
            "Duplicates",
            "Find libraries that are in more than one place, then archive or delete the extra copies.",
        );
        card(ui, |ui| {
            self.locations_ui(ui, "Drives or folders to search.")
        });
        let ready = !self.locations.is_empty();
        if ui.add_enabled(ready, primary("Find duplicates")).clicked() {
            self.duplicates.sets = None;
            self.duplicates.report = None;
            let (sys, locations) = (self.system.clone(), self.locations.clone());
            self.start_stoppable(ui.ctx(), move |p, stop| {
                duplicates::find(&sys, &locations, p, stop).map(Outcome::Compared)
            });
        }
        ui.add_space(8.0);
        let state = &mut self.duplicates;
        if let Some(r) = &state.report {
            card(ui, |ui| report_ui(ui, r));
        }
        match &state.sets {
            None => return,
            Some(sets) if sets.is_empty() => {
                card(ui, |ui| {
                    ui.colored_label(
                        GOOD,
                        "No duplicate libraries were found in these locations.",
                    )
                });
                return;
            }
            Some(_) => {}
        }
        card(ui, |ui| state.actions_ui(ui));
        let mut request = None;
        for (n, set) in state.sets.iter_mut().flatten().enumerate() {
            card(ui, |ui| {
                let changed = set_ui(ui, n, set, &mut state.archive_in, &self.vendors);
                request = request.take().or(changed);
            });
        }
        if let Some(request) = request {
            self.edit_vendor(request);
        }
    }

    pub(crate) fn duplicates_confirm(&mut self, ctx: &egui::Context) {
        if self.duplicates.agree.is_some() {
            self.agree_ui(ctx);
            return;
        }
        let Some(running) = self.duplicates.confirm.clone() else {
            return;
        };
        let state = &self.duplicates;
        let delete = state.chosen(|s, i| s.actions[i] == Action::Delete);
        let different = state.chosen(|s, i| s.actions[i] == Action::Archive && differs(s, i));
        let archive = state.chosen(|s, i| s.actions[i] == Action::Archive && !differs(s, i));
        let no_archive = different.lines.is_empty() && archive.lines.is_empty();
        egui::Modal::new(egui::Id::unique("duplicates")).frame(theme::dialog()).show(ctx, |ui| {
            ui.set_width(680.0);
            if running.is_empty() {
                ui.label(theme::bold("Change these folders?").size(20.0));
                chosen_ui(ui, "Delete for good", BAD, &delete);
                chosen_ui(ui, "Archive: different from the copy you keep", WARN, &different);
                if !different.lines.is_empty() {
                    ui.label("These may be another version or have files of your own. Check that you want to keep the other copy.");
                }
                chosen_ui(ui, "Archive: same file names and sizes as in the copy you keep", Color32::WHITE, &archive);
                ui.add_space(6.0);
                if !delete.lines.is_empty() {
                    ui.colored_label(
                        BAD,
                        "Deleted copies don't go to the Recycle Bin. Each file is first compared with the copy you keep, which can take a while.",
                    );
                }
                self.duplicates.skipped_ui(ui);
                ui.label("Music projects that use one of these copies may ask you where its samples are.");
            } else {
                ui.label(theme::bold("Close these programs first").size(20.0));
                ui.label(running.join(", "));
                ui.label("They may be using the libraries. Close your music software too.");
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let action = match (running.is_empty(), delete.lines.is_empty(), no_archive) {
                    (false, ..) => "Check again",
                    (_, true, _) => "Archive",
                    (_, _, true) => "Delete…",
                    _ => "Delete and archive…",
                };
                if ui.add(egui::Button::new("Cancel").min_size(egui::vec2(0.0, 34.0))).clicked() {
                    self.duplicates.confirm = None;
                } else if ui.add(primary(action)).clicked() {
                    self.duplicates.confirm = Some(system::running_ni_programs()).filter(|r| !r.is_empty());
                    if self.duplicates.confirm.is_none() && running.is_empty() {
                        if delete.lines.is_empty() {
                            self.begin_cleanup(ui.ctx());
                        } else {
                            self.duplicates.agree = Some(String::new());
                        }
                    } else if self.duplicates.confirm.is_none() {
                        self.duplicates.confirm = Some(Vec::new());
                    }
                }
            });
        });
    }

    /// The last step before a delete: the user has to type the word.
    fn agree_ui(&mut self, ctx: &egui::Context) {
        let Some(mut typed) = self.duplicates.agree.take() else {
            return;
        };
        let delete = self
            .duplicates
            .chosen(|s, i| s.actions[i] == Action::Delete);
        let archives = self
            .duplicates
            .chosen(|s, i| s.actions[i] == Action::Archive)
            .lines
            .len();
        let (mut cancel, mut go) = (false, false);
        egui::Modal::new(egui::Id::unique("agree"))
            .frame(theme::dialog())
            .show(ctx, |ui| {
                ui.set_width(560.0);
                ui.label(theme::bold("Delete these files for good?").size(20.0));
                chosen_ui(ui, "Library copies to delete", BAD, &delete);
                ui.add_space(6.0);
                ui.label(
                    theme::bold(
                        "These files will NOT go to the Recycle Bin. You can't get them back.",
                    )
                    .color(BAD),
                );
                if archives > 0 {
                    ui.label(format!(
                        "Copies that will be archived in the same step: {archives}"
                    ));
                }
                ui.add_space(6.0);
                ui.label(format!("To delete them, type {AGREE} in capital letters:"));
                let field = ui.add(egui::TextEdit::singleline(&mut typed).desired_width(200.0));
                if typed.is_empty() && ui.memory(|m| m.focused().is_none()) {
                    field.request_focus();
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    cancel = ui
                        .add(egui::Button::new("Cancel").min_size(egui::vec2(0.0, 34.0)))
                        .clicked();
                    let button = egui::Button::new(theme::bold("Delete for good").size(15.5))
                        .fill(RED)
                        .min_size(egui::vec2(0.0, 34.0));
                    go = ui.add_enabled(typed.trim() == AGREE, button).clicked();
                });
            });
        if go {
            // An NI program may have been opened in the meantime.
            let running = system::running_ni_programs();
            if running.is_empty() {
                self.begin_cleanup(ctx);
            } else {
                self.duplicates.confirm = Some(running);
            }
        } else if !cancel {
            self.duplicates.agree = Some(typed);
        }
    }

    fn begin_cleanup(&mut self, ctx: &egui::Context) {
        let Some(sets) = self.duplicates.sets.clone() else {
            return;
        };
        // Without an archive folder nothing is archived, and only the log needs a place.
        let place = self
            .duplicates
            .archive_in
            .clone()
            .or_else(|| self.locations.first().cloned());
        let Some(place) = place else { return };
        let sys = self.system.clone();
        self.start_stoppable(ctx, move |p, stop| {
            duplicates::apply(&sys, &sets, &place, p, stop).map(Outcome::Cleaned)
        });
    }
}

impl State {
    fn actions_ui(&mut self, ui: &mut Ui) {
        let count = self.sets.iter().flatten().count();
        ui.label(theme::bold(format!(
            "Libraries with more than one copy: {count}"
        )));
        ui.label(RichText::new("Nothing changes until you review and confirm.").weak());
        ui.horizontal(|ui| {
            ui.label("Archive folder:");
            match &self.archive_in {
                Some(f) => ui.monospace(f.join(scan::ARCHIVE).display().to_string()),
                None => ui.label(RichText::new("not chosen").weak()),
            };
            if ui.button("Choose…").clicked()
                && let Some(f) = pick_archive_folder()
            {
                self.archive_in = Some(f);
            }
        });
        let delete = self.chosen(|s, i| s.actions[i] == Action::Delete);
        let archive = self.chosen(|s, i| s.actions[i] == Action::Archive);
        let any = !delete.lines.is_empty() || !archive.lines.is_empty();
        ui.horizontal(|ui| {
            if ui.add_enabled(any, primary("Review changes…")).clicked() {
                self.confirm = Some(system::running_ni_programs());
            }
            let all = egui::Button::new(RichText::new("Archive All…").color(Color32::BLACK))
                .fill(YELLOW)
                .min_size(egui::vec2(0.0, 34.0));
            if ui
                .add(all)
                .on_hover_text("Chooses Archive for every copy not marked Keep, then shows you the list to confirm.")
                .clicked()
            {
                self.archive_all();
            }
            let clear = egui::Button::new("Clear choices").min_size(egui::vec2(0.0, 34.0));
            if ui.add_enabled(any, clear).clicked() {
                for set in self.sets.iter_mut().flatten() {
                    set.actions.fill(Action::Leave);
                }
                self.archived_all = false;
            }
            if any {
                ui.label(format!(
                    "Delete: {} ({}). Archive: {} ({}).",
                    delete.lines.len(),
                    size(delete.bytes),
                    archive.lines.len(),
                    size(archive.bytes)
                ));
            }
        });
        self.skipped_ui(ui);
    }

    fn skipped_ui(&self, ui: &mut Ui) {
        if !self.archived_all {
            return;
        }
        let blocked = |s: &Set, i| i != s.keep && s.archive_block(i).is_some();
        let skipped = self.chosen(blocked);
        if !skipped.lines.is_empty() {
            ui.colored_label(
                WARN,
                format!("Copies left alone, because NI software uses them or they can't be moved safely: {}", skipped.lines.len()),
            )
            .on_hover_text(skipped.lines.join("\n"));
        }
    }

    fn archive_all(&mut self) {
        if self.archive_in.is_none() {
            self.archive_in = pick_archive_folder();
        }
        if self.archive_in.is_none() {
            return;
        }
        self.sets.iter_mut().flatten().for_each(|s| {
            s.archive_all();
        });
        self.archived_all = true;
        if !self
            .chosen(|s, i| s.actions[i] == Action::Archive)
            .lines
            .is_empty()
        {
            self.confirm = Some(system::running_ni_programs());
        }
    }
}

/// One group of the list to confirm.
fn chosen_ui(ui: &mut Ui, title: &str, color: Color32, chosen: &Chosen) {
    if chosen.lines.is_empty() {
        return;
    }
    ui.add_space(6.0);
    ui.label(
        theme::bold(format!(
            "{title}: {} ({})",
            chosen.lines.len(),
            size(chosen.bytes)
        ))
        .color(color),
    );
    egui::ScrollArea::vertical()
        .id_salt(title)
        .max_height(110.0)
        .show(ui, |ui| {
            for line in &chosen.lines {
                ui.add(egui::Label::new(line).truncate())
                    .on_hover_text(line);
            }
        });
}

/// Returns the set when the user wants to change its vendor.
fn set_ui(
    ui: &mut Ui,
    n: usize,
    set: &mut Set,
    archive_in: &mut Option<PathBuf>,
    edits: &Edits,
) -> Option<Request> {
    let mut keys: Vec<String> = set.copies.iter().map(|c| folder_key(&c.path)).collect();
    // A name entered for one copy counts for all of them.
    let shown = keys
        .iter()
        .find(|k| edits.has(k))
        .or(keys.first())
        .and_then(|k| edits.shown(k, set.vendor.as_ref()));
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.label(theme::bold(&set.name).size(16.0));
        ui.label(RichText::new("Vendor:").weak());
        clicked = ui
            .push_id(("vendor", n), |ui| vendor_ui::cell(ui, shown))
            .inner;
    });
    for i in set.order() {
        ui.push_id((n, i), |ui| copy_ui(ui, set, i, archive_in));
    }
    clicked.then(|| {
        keys.sort();
        keys.dedup();
        // The edited one first, so that the dialog starts with it.
        keys.sort_by_key(|k| !edits.has(k));
        Request {
            keys,
            name: set.name.clone(),
            found: set.vendor.clone(),
        }
    })
}

fn pick_archive_folder() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("Choose where to keep archived copies")
        .pick_folder()
}

/// Archive is yellow and Delete is red: pale when it can be chosen, solid when it is.
fn action_button(action: Action, label: &str, selected: bool, enabled: bool) -> egui::Button<'_> {
    let (color, text) = match action {
        Action::Leave => return egui::Button::selectable(selected, label),
        Action::Archive => (YELLOW, Color32::BLACK),
        Action::Delete => (RED, Color32::WHITE),
    };
    if selected {
        egui::Button::new(RichText::new(label).strong().color(text)).fill(color)
    } else if enabled {
        egui::Button::new(label)
            .fill(color.gamma_multiply(0.35))
            .stroke(egui::Stroke::new(1.0, color))
    } else {
        egui::Button::selectable(false, label)
    }
}

fn copy_ui(ui: &mut Ui, set: &mut Set, i: usize, archive_in: &mut Option<PathBuf>) {
    let copy = set.copies[i].clone();
    ui.horizontal(|ui| {
        if ui.radio(set.keep == i, "Keep").clicked() {
            set.set_keep(i);
        }
        let keep = set.keep == i;
        let (archive_block, delete_block) = (set.archive_block(i), set.delete_block(i));
        ui.add_enabled_ui(!keep, |ui| {
            for (action, label, block) in [
                (Action::Leave, "Leave", None),
                (Action::Archive, "Archive", archive_block),
                (Action::Delete, "Delete", delete_block),
            ] {
                let selected = !keep && set.actions[i] == action;
                let button = action_button(action, label, selected, block.is_none() && !keep);
                let response = ui.add_enabled(block.is_none(), button);
                if response.clicked() {
                    // Archiving needs a place to move the copy to.
                    if action == Action::Archive && archive_in.is_none() {
                        *archive_in = pick_archive_folder();
                    }
                    if action != Action::Archive || archive_in.is_some() {
                        set.actions[i] = action;
                    }
                }
                if let Some(why) = block {
                    response.on_disabled_hover_text(why);
                }
            }
        });
        ui.add(
            egui::Label::new(RichText::new(copy.path.display().to_string()).monospace()).truncate(),
        )
        .on_hover_text(copy.path.display().to_string());
    });
    ui.horizontal(|ui| {
        ui.add_space(24.0);
        let date = copy
            .newest
            .map(|d| d.format("%b %-d, %Y").to_string())
            .unwrap_or_default();
        ui.label(
            RichText::new(format!(
                "{}, {} files, newest {date}",
                size(copy.bytes),
                copy.files
            ))
            .weak(),
        );
        if copy.registered {
            ui.label(
                RichText::new("Used by Native Instruments software")
                    .italics()
                    .color(LIGHT_YELLOW),
            );
        }
        if set.keep != i {
            let (color, text) = match set.compare(i) {
                Match::Same => (GOOD, "Same file names and sizes".to_string()),
                Match::Contained => (GOOD, "All of it is also in the copy you keep".to_string()),
                Match::Different {
                    only_here,
                    other_size,
                } => (
                    WARN,
                    format!(
                        "Different. Files only here: {only_here}, with another size: {other_size}"
                    ),
                ),
            };
            ui.colored_label(color, text);
        }
    });
}

fn report_ui(ui: &mut Ui, r: &Report) {
    ui.colored_label(
        if r.errors.is_empty() { GOOD } else { WARN },
        format!(
            "Deleted: {} ({} freed). Archived: {}.",
            r.deleted.len(),
            size(r.freed),
            r.archived.len()
        ),
    );
    let moved: Vec<String> = r
        .archived
        .iter()
        .map(|(from, to)| format!("{} is now in {}", from.display(), to.display()))
        .collect();
    details(ui, &format!("Archived copies: {}", moved.len()), &moved);
    for e in &r.errors {
        ui.colored_label(BAD, e);
    }
    ui.label("Each change is listed in log.csv in the archive folder. Each dated folder has a text file with the original locations.");
}
