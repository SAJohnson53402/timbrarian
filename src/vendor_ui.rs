// Copyright (C) 2026 Shawn Johnson
// SPDX-License-Identifier: GPL-3.0-only

//! Shows who made a library or plug-in, and lets the user change it.

use crate::{
    app::App,
    theme::{self, primary},
};
use eframe::egui::{self, RichText, Ui};
use keeper::vendor::{self, Edits, Source, Vendor};
use std::collections::BTreeSet;

/// A vendor to change.
pub(crate) struct Request {
    /// More than one when copies of a library have different folder names.
    pub keys: Vec<String>,
    /// Name of the library or plug-in.
    pub name: String,
    pub found: Option<Vendor>,
}

pub(crate) struct Dialog {
    request: Request,
    typed: String,
    /// Makers to choose from.
    makers: Vec<String>,
}

/// The vendor's name as a button. Returns whether it was clicked.
pub(crate) fn cell(ui: &mut Ui, shown: Option<(&str, Source)>) -> bool {
    let (text, why) = match shown {
        Some((name, Source::Edited)) => (RichText::new(name), "Entered by you"),
        Some((name, Source::File)) => (RichText::new(name), "Read from its own files"),
        Some((name, Source::Guess)) => (
            RichText::new(format!("{name} (guess)")).italics().weak(),
            "A guess from the file or folder name",
        ),
        None => (
            RichText::new("Unknown").italics().weak(),
            "Its files name no vendor",
        ),
    };
    let button = egui::Button::new(text).small().frame(false).truncate();
    ui.add(button)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!("{why}. Click to change it."))
        .clicked()
}

impl App {
    /// The user's vendor names, from this PC or else from the place that survives a reset.
    pub(crate) fn load_vendors(&mut self, in_backup: Option<Edits>) {
        let mut places = vendor::places(&self.system, &self.destination);
        // Next to the newest backup, which can be in a folder with one of the app's older names.
        places.extend(self.newest_home().map(|h| h.join(vendor::FILE)));
        self.vendors = places
            .iter()
            .find_map(|p| Edits::load(p))
            .or(in_backup)
            .unwrap_or_default();
    }

    pub(crate) fn edit_vendor(&mut self, request: Request) {
        let shown = request
            .keys
            .first()
            .and_then(|k| self.vendors.shown(k, request.found.as_ref()));
        let typed = shown.map(|s| s.0.to_string()).unwrap_or_default();
        let mut makers: BTreeSet<&str> = vendor::known().collect();
        makers.extend(self.vendors.names());
        if let Some(b) = self.saved_backup() {
            let libraries = b.libraries.iter().filter_map(|l| l.vendor.as_ref());
            let items = b.items.iter().filter_map(|i| i.vendor.as_ref());
            makers.extend(libraries.chain(items).map(|v| &v.name[..]));
        }
        let mut makers: Vec<String> = makers.into_iter().map(String::from).collect();
        makers.sort_by_key(|m| m.to_lowercase());
        self.vendor_dialog = Some(Dialog {
            request,
            typed,
            makers,
        });
    }

    pub(crate) fn vendor_ui(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.vendor_dialog else {
            return;
        };
        let edited = dialog.request.keys.iter().any(|k| self.vendors.has(k));
        // `Some(None)` goes back to what was found.
        let mut change: Option<Option<String>> = None;
        let mut close = false;
        let shown = egui::Modal::new(egui::Id::unique("vendor"))
            .frame(theme::dialog())
            .show(ctx, |ui| {
                ui.set_width(440.0);
                ui.label(theme::bold("Change the vendor").size(20.0));
                ui.add(egui::Label::new(&dialog.request.name).truncate());
                ui.add_space(6.0);
                ui.label("Type a name, or choose a known maker:");
                ui.add(
                    egui::TextEdit::singleline(&mut dialog.typed)
                        .desired_width(f32::INFINITY)
                        .hint_text("Vendor"),
                );
                let typed = dialog.typed.trim().to_lowercase();
                // A complete name still shows the whole list, to choose another one from.
                let complete = dialog.makers.iter().any(|m| m.to_lowercase() == typed);
                let matching: Vec<&String> = dialog
                    .makers
                    .iter()
                    .filter(|m| complete || m.to_lowercase().contains(&typed))
                    .collect();
                let mut picked = None;
                egui::ScrollArea::vertical()
                    .id_salt("makers")
                    .max_height(220.0)
                    .min_scrolled_height(220.0)
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        if matching.is_empty() {
                            ui.label(
                                RichText::new("No known maker has this name. You can still save it.")
                                    .weak(),
                            );
                        }
                        for maker in matching {
                            let open = maker.to_lowercase() == typed;
                            if ui.selectable_label(open, maker).clicked() {
                                picked = Some(maker.clone());
                            }
                        }
                    });
                if let Some(maker) = picked {
                    dialog.typed = maker;
                }
                ui.label(
                    RichText::new("Timbrarian remembers the name. The library or plug-in itself is not changed.")
                        .weak(),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let plain = |t: &str| egui::Button::new(t).min_size(egui::vec2(0.0, 34.0));
                    close = ui.add(plain("Cancel")).clicked();
                    let ready = !dialog.typed.trim().is_empty();
                    if ui.add_enabled(ready, primary("Save")).clicked() {
                        change = Some(Some(dialog.typed.clone()));
                    }
                    if edited && ui.add(plain("Undo my change")).clicked() {
                        change = Some(None);
                    }
                });
            });
        if let Some(name) = change {
            for key in &dialog.request.keys {
                self.vendors.set(key, name.as_deref());
            }
            self.vendor_dialog = None;
            self.save_vendors();
        } else if close || shown.should_close() {
            self.vendor_dialog = None;
        }
    }

    fn save_vendors(&mut self) {
        // The copy next to the backups is for after a reset. That drive may be unplugged now.
        for (i, place) in vendor::places(&self.system, &self.destination)
            .iter()
            .enumerate()
        {
            if let Err(e) = self.vendors.save(place) {
                let what = if i == 0 {
                    "The vendor could not be saved"
                } else {
                    "The vendor is saved on this computer, but not next to your backups"
                };
                self.show_error(format!("{what}: {e:#}"));
            }
        }
        self.vendors_changed();
    }
}
