// Copyright (C) 2026 Shawn Johnson
// SPDX-License-Identifier: GPL-3.0-only

use crate::{
    theme::{self, BAD, GOOD, WARN, card, page_title, primary},
    vendor_ui::{self, Request},
};
use eframe::egui::{self, Color32, RichText, Ui};
use egui_extras::{Column, TableBuilder};
use keeper::{
    backup, duplicates, libraries,
    model::{Backup, ItemKind},
    paths::{holds, volume_root},
    restore::{self, Plan, Report, Status},
    scan,
    system::{self, COMPUTER, System},
    vendor::{Edits, folder_key, item_key},
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, TryRecvError, channel},
    },
    time::{Duration, Instant},
};

/// The app's icon as raw pixels.
pub(crate) const ICON: &[u8] = include_bytes!("../assets/icon-128.rgba");
pub(crate) const ICON_SIZE: u32 = 128;
const VERSION: &str = if cfg!(windows) {
    concat!("Version ", env!("CARGO_PKG_VERSION"))
} else {
    concat!("Mac test version 1, from ", env!("CARGO_PKG_VERSION"))
};
const DONATE: &str = "https://ko-fi.com/shawnjohnson11464";
const SOURCE: &str = "https://github.com/SAJohnson53402/timbrarian";
const LICENSE: &str = "https://www.gnu.org/licenses/gpl-3.0.html";
const CONTACT: &str = "timbrarian@gmail.com";

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Backup,
    Restore,
    Duplicates,
    Libraries,
    Manual,
}

pub(crate) enum Outcome {
    Saved(PathBuf, Backup),
    Planned(PathBuf, Backup, Plan),
    Restored(Report),
    Compared(Vec<duplicates::Set>),
    Cleaned(duplicates::Report),
    Drives(Vec<scan::Drive>),
    Libraries(Vec<libraries::Installed>, Vec<libraries::Archived>),
    /// The test report was saved.
    #[cfg(not(windows))]
    Checked(PathBuf),
    /// What was done to one library.
    Changed(&'static str, libraries::Done),
}

pub(crate) struct Job {
    stop: Arc<AtomicBool>,
    /// Whether the work can end early without harm.
    can_stop: bool,
    progress: Arc<Mutex<String>>,
    result: Receiver<anyhow::Result<Outcome>>,
}

pub struct App {
    pub(crate) system: System,
    tab: Tab,
    pub(crate) locations: Vec<PathBuf>,
    /// Drives that hold NI content, after a search.
    drives: Option<Vec<scan::Drive>>,
    /// Volume names by drive, and when each was read.
    volumes: HashMap<PathBuf, (Option<String>, Instant)>,
    /// Folder for new backups.
    pub(crate) destination: PathBuf,
    /// Name of the next backup, and whether the user changed it.
    name: (String, bool),
    backups: Vec<PathBuf>,
    /// How each backup is shown in the list.
    labels: HashMap<PathBuf, String>,
    chosen: Option<PathBuf>,
    saved: Option<(PathBuf, Backup)>,
    plan: Option<(PathBuf, Backup, Plan)>,
    settings: bool,
    /// Whether a new backup includes the activation files.
    save_activation: bool,
    /// Whether a restore puts them back.
    restore_activation: bool,
    confirm: Option<Vec<String>>,
    report: Option<Report>,
    error: Option<String>,
    job: Option<Job>,
    pub(crate) duplicates: crate::duplicates_tab::State,
    pub(crate) libraries: crate::libraries_tab::State,
    manual: crate::manual::State,
    filter: String,
    /// Vendor names the user entered.
    pub(crate) vendors: Edits,
    pub(crate) vendor_dialog: Option<vendor_ui::Dialog>,
    about: bool,
    #[cfg(not(windows))]
    checked: Option<PathBuf>,
    logo: egui::TextureHandle,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::apply(&cc.egui_ctx);
        let side = ICON_SIZE as usize;
        let logo = cc.egui_ctx.load_texture(
            "logo",
            egui::ColorImage::from_rgba_unmultiplied([side, side], ICON),
            egui::TextureOptions::LINEAR,
        );
        let installed = system::installed_folder();
        let mut places = system::backup_places();
        places.extend(installed.clone());
        let backups = backup::find_backups(&places);
        let labels = backups.iter().map(|b| (b.clone(), label(b))).collect();
        let previous = backups.first().and_then(|p| backup::load(p).ok());
        let edits = previous.as_ref().map(|b| b.vendor_edits.clone());
        let mut locations: Vec<PathBuf> = previous
            .map(|b| b.locations.into_iter().filter(|l| l.is_dir()).collect())
            .unwrap_or_default();
        // The drive the backup is on is where the libraries live, even if its letter changed.
        if let Some(drive) = backups
            .first()
            .map(|p| volume_root(p).to_path_buf())
            // On a Mac that would be the whole start drive.
            && (cfg!(windows) || !system::on_system_drive(&drive))
            && !locations.iter().any(|l| holds(l, &drive))
        {
            locations.push(drive);
        }
        let k = PathBuf::from("K:\\");
        if locations.is_empty() && k.is_dir() {
            locations.push(k);
        }
        let destination = installed
            .or_else(|| backups.first().and_then(|p| backup::next_home(p)))
            .or_else(|| locations.first().map(|l| system::backup_folder(l)))
            .unwrap_or_default();
        let mut app = Self {
            system: System::current(),
            tab: if backups.is_empty() || !system::CAN_CHANGE {
                Tab::Backup
            } else {
                Tab::Restore
            },
            locations,
            drives: None,
            volumes: HashMap::new(),
            destination,
            name: Default::default(),
            labels,
            chosen: backups.first().cloned(),
            backups,
            saved: None,
            plan: None,
            settings: true,
            save_activation: true,
            restore_activation: false,
            confirm: None,
            report: None,
            error: None,
            job: None,
            duplicates: Default::default(),
            libraries: Default::default(),
            manual: Default::default(),
            filter: String::new(),
            vendors: Edits::default(),
            vendor_dialog: None,
            about: false,
            #[cfg(not(windows))]
            checked: None,
            logo,
        };
        app.load_vendors(edits);
        app
    }

    /// The folder of the newest backup.
    pub(crate) fn newest_home(&self) -> Option<PathBuf> {
        self.backups.first().and_then(|b| backup::home(b))
    }

    /// The backup made since the app was opened.
    pub(crate) fn saved_backup(&self) -> Option<&Backup> {
        self.saved.as_ref().map(|s| &s.1)
    }

    pub(crate) fn show_error(&mut self, text: String) {
        self.error = Some(text);
    }

    /// Shows the user's vendor names in the list on the Back up page too.
    pub(crate) fn vendors_changed(&mut self) {
        if let Some((_, b)) = &mut self.saved {
            b.vendor_edits = self.vendors.clone();
        }
    }

    fn start(
        &mut self,
        ctx: &egui::Context,
        work: impl FnOnce(&dyn Fn(&str)) -> anyhow::Result<Outcome> + Send + 'static,
    ) {
        self.start_stoppable(ctx, move |p, _| work(p));
        if let Some(job) = &mut self.job {
            job.can_stop = false;
        }
    }

    pub(crate) fn start_stoppable(
        &mut self,
        ctx: &egui::Context,
        work: impl FnOnce(&dyn Fn(&str), &AtomicBool) -> anyhow::Result<Outcome> + Send + 'static,
    ) {
        self.error = None;
        let progress = Arc::new(Mutex::new(String::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let (send, result) = channel();
        let (shared, ctx) = (progress.clone(), ctx.clone());
        std::thread::spawn(move || {
            let report = |text: &str| *shared.lock().unwrap() = text.to_string();
            let _ = send.send(work(&report, &flag));
            ctx.request_repaint();
        });
        self.job = Some(Job {
            progress,
            result,
            stop,
            can_stop: true,
        });
    }

    fn poll(&mut self) {
        let Some(job) = &self.job else { return };
        let outcome = match job.result.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                Err(anyhow::anyhow!("Something went wrong and the work stopped"))
            }
            Ok(r) => r,
        };
        self.job = None;
        match outcome {
            Ok(Outcome::Saved(path, backup)) => {
                self.labels.insert(path.clone(), label(&path));
                self.backups.insert(0, path.clone());
                self.name.1 = false;
                self.chosen = Some(path.clone());
                self.plan = None;
                self.saved = Some((path, backup));
            }
            Ok(Outcome::Planned(path, backup, plan)) => {
                // On a reset PC, take over the vendor names from the backup.
                if self.vendors.is_empty() {
                    self.vendors = backup.vendor_edits.clone();
                }
                self.plan = Some((path, backup, plan));
            }
            Ok(Outcome::Restored(report)) => {
                self.plan = None;
                self.report = Some(report);
            }
            #[cfg(not(windows))]
            Ok(Outcome::Checked(file)) => self.checked = Some(file),
            Ok(Outcome::Compared(sets)) => self.duplicates.found(sets),
            Ok(Outcome::Cleaned(report)) => self.duplicates.cleaned(report),
            Ok(Outcome::Libraries(installed, archived)) => {
                self.libraries.found(installed, archived);
            }
            Ok(Outcome::Changed(what, done)) => {
                self.libraries.changed(what, done);
                // Other pages may show the old folder.
                self.duplicates.clear();
                self.plan = None;
            }
            Ok(Outcome::Drives(drives)) => {
                for d in &drives {
                    if !self.locations.iter().any(|l| holds(&d.path, l)) {
                        self.add_location(d.path.clone());
                    }
                }
                self.drives = Some(drives);
            }
            Err(e) => self.error = Some(format!("{e:#}")),
        }
    }

    /// The path with the name of its drive, such as `K:\  (Samples)`.
    fn with_volume(&mut self, path: &Path) -> String {
        const REFRESH: Duration = Duration::from_secs(10);
        let drive = volume_root(path).to_path_buf();
        let fresh = self
            .volumes
            .get(&drive)
            .filter(|(_, read)| read.elapsed() < REFRESH);
        let name = match fresh {
            Some((name, _)) => name.clone(),
            None => {
                let name = system::volume_name(&drive);
                self.volumes.insert(drive, (name.clone(), Instant::now()));
                name
            }
        };
        match name {
            Some(name) => format!("{}  ({name})", path.display()),
            None => path.display().to_string(),
        }
    }

    pub(crate) fn locations_ui(&mut self, ui: &mut Ui, hint: &str) {
        ui.label(theme::bold("Locations"));
        ui.label(RichText::new(hint).weak());
        let mut remove = None;
        for (i, loc) in self.locations.clone().iter().enumerate() {
            let text = self.with_volume(loc);
            ui.horizontal(|ui| {
                if ui.small_button("Remove").clicked() {
                    remove = Some(i);
                }
                ui.monospace(text);
                if !loc.is_dir() {
                    ui.colored_label(BAD, "not found");
                }
            });
        }
        if let Some(i) = remove {
            self.locations.remove(i);
            self.plan = None;
            self.duplicates.clear();
        }
        ui.horizontal(|ui| {
            if ui.button("Add folders…").clicked() {
                let picked = rfd::FileDialog::new()
                    .set_title("Choose one or more folders")
                    .pick_folders();
                for f in picked.unwrap_or_default() {
                    self.add_location(f);
                }
            }
            ui.menu_button("Add a drive", |ui| {
                for d in system::drives() {
                    if ui.button(self.with_volume(&d)).clicked() {
                        self.add_location(d);
                        ui.close();
                    }
                }
            });
            if ui
                .button("Find my NI drives")
                .on_hover_text(
                    "Searches every local drive for NI content. Nothing on the drives is changed.",
                )
                .clicked()
            {
                self.drives = None;
                let sys = self.system.clone();
                self.start_stoppable(ui.ctx(), move |p, stop| {
                    scan::find_drives(&sys, &system::drives(), p, stop).map(Outcome::Drives)
                });
            }
        });
        let Some(drives) = self.drives.clone() else {
            return;
        };
        if drives.is_empty() {
            ui.colored_label(WARN, "No NI content was found on the local drives.");
        }
        for d in drives {
            // A drive counts as used when it, or a folder on it, is in the list above.
            let mut used = self.locations.iter().any(|l| holds(&d.path, l));
            let text = format!(
                "{}   NI libraries: {}. Kontakt folders: {}. Other NI folders: {}.",
                self.with_volume(&d.path),
                d.registered,
                d.kontakt,
                d.other
            );
            if ui.checkbox(&mut used, text).changed() {
                if used {
                    self.add_location(d.path);
                } else {
                    self.locations.retain(|l| !holds(&d.path, l));
                    self.plan = None;
                    self.duplicates.clear();
                }
            }
        }
    }

    fn add_location(&mut self, folder: PathBuf) {
        if !self.locations.contains(&folder) {
            self.locations.push(folder);
            self.plan = None;
            self.duplicates.clear();
        }
        if self.destination.as_os_str().is_empty() {
            self.destination = system::backup_folder(&self.locations[0]);
        }
    }

    fn backup_tab(&mut self, ui: &mut Ui) {
        page_title(
            ui,
            "Back up",
            "Save where your libraries and plug-ins are, with your NI settings. No instruments are copied.",
        );
        card(ui, |ui| {
            self.locations_ui(
                ui,
                "Drives or folders with your NI libraries, VST, VST3 and Kontakt files. The standard plug-in folders are always included.",
            );
        });
        card(ui, |ui| {
            ui.label(theme::bold("Save backups in"));
            ui.horizontal(|ui| {
                ui.monospace(self.destination.display().to_string());
                if ui.button("Change…").clicked()
                    && let Some(f) = rfd::FileDialog::new().pick_folder()
                {
                    self.destination = f;
                }
            });
            if system::on_system_drive(&self.destination) {
                ui.colored_label(
                    WARN,
                    if cfg!(windows) {
                        "A PC reset can erase this drive, because Windows is on it. Choose another drive."
                    } else {
                        "Erasing this Mac also erases this folder. Choose another drive if you have one."
                    },
                );
            }
            ui.add_space(4.0);
            self.name_ui(ui);
            ui.add_space(4.0);
            ui.checkbox(
                &mut self.save_activation,
                "Include license and activation files",
            );
            ui.label(
                RichText::new("In case Native Instruments' servers go away. They don't replace a license. Keep the backup private: these files belong to your account.")
                    .weak(),
            );
        });
        let ready = !self.locations.is_empty()
            && !self.destination.as_os_str().is_empty()
            && backup::check_name(&self.name.0).is_ok();
        if ui.add_enabled(ready, primary("Back up now")).clicked() {
            self.saved = None;
            let (sys, locs, dest) = (
                self.system.clone(),
                self.locations.clone(),
                self.destination.clone(),
            );
            if !self.name.1 {
                self.name.0 = backup::default_name(chrono::Local::now());
            }
            let name = self.name.0.clone();
            let activation = self.save_activation;
            let edits = self.vendors.clone();
            self.start(ui.ctx(), move |p| {
                backup::create(&sys, &locs, &dest, &name, activation, &edits, p)
                    .map(|(path, b)| Outcome::Saved(path, b))
            });
        }
        if self.saved.is_some() {
            ui.add_space(8.0);
            card(ui, |ui| self.saved_ui(ui));
        }
        #[cfg(not(windows))]
        card(ui, |ui| self.checkup_ui(ui));
    }

    /// For the people who test the Mac version.
    #[cfg(not(windows))]
    fn checkup_ui(&mut self, ui: &mut Ui) {
        ui.label(theme::bold("Test report"));
        ui.label(
            RichText::new("Shows how NI's records look on this Mac, so that Restore can be built safely. It has product names, folder names and the names of settings. Serial numbers, license data and your user name are left out. Nothing is sent: you choose who gets the file.")
                .weak(),
        );
        if ui.button("Save test report…").clicked()
            && let Some(f) = rfd::FileDialog::new()
                .set_file_name("Timbrarian test report.txt")
                .save_file()
        {
            let sys = self.system.clone();
            self.start(ui.ctx(), move |p| {
                p("Reading NI's records");
                std::fs::write(&f, keeper::checkup::text(&sys))?;
                Ok(Outcome::Checked(f))
            });
        }
        if let Some(f) = &self.checked {
            ui.colored_label(GOOD, format!("Saved {}", f.display()));
            if ui.button("Open the test report").clicked() {
                system::open(f);
            }
        }
    }

    fn name_ui(&mut self, ui: &mut Ui) {
        ui.label(theme::bold("Backup name"));
        let id = ui.make_persistent_id("backup name");
        let (name, changed) = &mut self.name;
        // The default name has the time in it, so it is kept up to date until the user edits it.
        if !*changed && !ui.memory(|m| m.has_focus(id)) {
            *name = backup::default_name(chrono::Local::now());
        }
        ui.horizontal(|ui| {
            let field = egui::TextEdit::singleline(name).id(id).desired_width(420.0);
            if ui.add(field).changed() {
                *changed = true;
            }
            if *changed && ui.button("Use the default").clicked() {
                *changed = false;
            }
        });
        if let Err(e) = backup::check_name(name) {
            ui.colored_label(BAD, e.to_string());
        }
    }

    fn saved_ui(&mut self, ui: &mut Ui) {
        let Some((path, b)) = &self.saved else { return };
        ui.colored_label(GOOD, format!("Saved {}", path.display()));
        if let Some(report) = path
            .parent()
            .map(|p| p.join(backup::REPORT))
            .filter(|r| r.is_file())
            && ui.button("Open the full report").clicked()
        {
            system::open(&report);
        }
        summary(ui, b);
        if b.libraries.is_empty() {
            ui.colored_label(
                WARN,
                format!(
                    "No registered Native Instruments libraries were found on this {COMPUTER}."
                ),
            );
        }
        details(
            ui,
            &format!(
                "Library folders found but not registered here: {}",
                b.unregistered.len()
            ),
            &b.unregistered
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>(),
        );
        details(
            ui,
            &format!(
                "Files that don't look like real Kontakt instruments: {}",
                b.unrecognized.len()
            ),
            &b.unrecognized
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>(),
        );
        details(ui, &format!("Warnings: {}", b.warnings.len()), &b.warnings);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Find");
            ui.text_edit_singleline(&mut self.filter);
            if ui.button("Save list for Excel…").clicked()
                && let Some(f) = rfd::FileDialog::new()
                    .set_file_name("locations.csv")
                    .add_filter("CSV", &["csv"])
                    .save_file()
                && let Err(e) = std::fs::write(&f, backup::csv(b))
            {
                self.error = Some(format!("Could not save {}: {e}", f.display()));
            }
        });
        if let Some(request) = items_table(ui, b, &self.filter.to_lowercase()) {
            self.edit_vendor(request);
        }
    }

    fn restore_tab(&mut self, ui: &mut Ui) {
        page_title(
            ui,
            "Restore",
            "After a reset, find your libraries again and put their records back.",
        );
        card(ui, |ui| {
            self.backup_picker(ui);
            ui.add_space(8.0);
            self.locations_ui(
                ui,
                "Where to look for the libraries now. A changed drive letter or folder is fine.",
            );
        });
        if let Some(backup_path) = self.chosen.clone()
            && ui.add(primary("Find my libraries")).clicked()
        {
            self.report = None;
            let (sys, locs) = (self.system.clone(), self.locations.clone());
            self.start(ui.ctx(), move |p| {
                let b = backup::load(&backup_path)?;
                let plan = restore::plan(&sys, &b, &locs, p);
                Ok(Outcome::Planned(backup_path, b, plan))
            });
        }
        if let Some(r) = &self.report {
            ui.add_space(8.0);
            card(ui, |ui| report_ui(ui, r));
        }
        if self.plan.is_some() {
            ui.add_space(8.0);
            card(ui, |ui| self.plan_ui(ui));
        }
    }

    fn backup_picker(&mut self, ui: &mut Ui) {
        ui.label(theme::bold("Backup"));
        ui.horizontal(|ui| {
            let name = |p: &Path| match self.labels.get(p) {
                Some(label) => label.clone(),
                None => file_name(p),
            };
            let current = self
                .chosen
                .as_deref()
                .map_or("None found".to_string(), name);
            let before = self.chosen.clone();
            egui::ComboBox::from_id_salt("backup")
                .selected_text(current)
                .width(320.0)
                .show_ui(ui, |ui| {
                    for b in &self.backups {
                        ui.selectable_value(&mut self.chosen, Some(b.clone()), name(b))
                            .on_hover_text(b.display().to_string());
                    }
                });
            if ui.button("Open another…").clicked()
                && let Some(f) = rfd::FileDialog::new()
                    .add_filter("Backup", &["zip"])
                    .pick_file()
            {
                self.chosen = Some(f);
            }
            if self.chosen != before {
                self.plan = None;
                self.report = None;
            }
        });
    }

    fn plan_ui(&mut self, ui: &mut Ui) {
        let Some((_, b, plan)) = &mut self.plan else {
            return;
        };
        ui.label(format!(
            "Backup made {}",
            b.created.format("%B %-d, %Y at %H:%M")
        ));
        let selected = plan.libraries.iter().filter(|l| l.selected).count();
        ui.horizontal(|ui| {
            let can = selected > 0 || self.settings || self.restore_activation;
            let text = if selected == 0 { "Restore without libraries".to_string() } else { format!("Restore selected ({selected})") };
            if ui.add_enabled(can, primary(text)).clicked() {
                self.confirm = Some(system::running_ni_programs());
            }
            ui.checkbox(&mut self.settings, "Also restore Kontakt and other NI settings")
                .on_hover_text("Includes the folders you added to Kontakt yourself. Replaces the current settings.");
        });
        if b.files.iter().any(|f| f.activation) {
            ui.checkbox(
                &mut self.restore_activation,
                "Also restore license and activation files",
            );
            ui.label(
                RichText::new(
                    "Use this only if Native Access can't activate your products online. You still need your own valid licenses.",
                )
                .weak(),
            );
        } else {
            self.restore_activation = false;
        }
        details(
            ui,
            &format!(
                "Programs to install with Native Access: {}",
                plan.programs.len()
            ),
            &plan.programs,
        );
        let missing: Vec<String> = plan
            .missing_items
            .iter()
            .map(|i| format!("{}: {}", i.kind.label(), i.path.display()))
            .collect();
        details(
            ui,
            &format!(
                "Plug-ins and instrument folders that are missing: {}",
                missing.len()
            ),
            &missing,
        );
        ui.add_space(4.0);
        plan_table(ui, plan);
    }

    fn confirm_ui(&mut self, ctx: &egui::Context) {
        let Some(running) = self.confirm.clone() else {
            return;
        };
        egui::Modal::new(egui::Id::unique("confirm"))
            .frame(theme::dialog())
            .show(ctx, |ui| {
                ui.set_width(420.0);
                if running.is_empty() {
                    ui.label(theme::bold("Restore now?").size(20.0));
                    ui.label(
                        "The current records are saved first. Your sample files are not touched.",
                    );
                } else {
                    ui.label(theme::bold("Close these programs first").size(20.0));
                    ui.label(running.join(", "));
                    ui.label("They can overwrite the restored records while they are open.");
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let action = if running.is_empty() {
                        "Restore"
                    } else {
                        "Check again"
                    };
                    if ui.add(primary(action)).clicked() {
                        self.confirm =
                            Some(system::running_ni_programs()).filter(|r| !r.is_empty());
                        if self.confirm.is_none() {
                            self.begin_restore(ui.ctx());
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        self.confirm = None;
                    }
                });
            });
    }

    fn begin_restore(&mut self, ctx: &egui::Context) {
        let Some((path, _, plan)) = &self.plan else {
            return;
        };
        let activation = self.restore_activation;
        let (sys, path, plan, settings) = (
            self.system.clone(),
            path.clone(),
            plan.clone(),
            self.settings,
        );
        let safety = backup::home(&path).unwrap_or_else(|| self.destination.clone());
        self.start(ctx, move |p| {
            restore::apply(&sys, &path, &plan, settings, activation, &safety, p)
                .map(Outcome::Restored)
        });
    }
}

impl App {
    fn sidebar(&mut self, ui: &mut Ui) {
        let frame = egui::Frame::new()
            .fill(theme::SIDE)
            .inner_margin(egui::Margin::symmetric(14, 18));
        egui::Panel::left("pages")
            .exact_size(196.0)
            .resizable(false)
            .frame(frame)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.image((self.logo.id(), egui::vec2(36.0, 36.0)));
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.add_space(6.0);
                        ui.label(theme::bold("Timbrarian").size(18.0));
                    });
                });
                ui.add_space(18.0);
                ui.add_enabled_ui(self.job.is_none(), |ui| {
                    for (tab, name) in [
                        (Tab::Backup, "Back up"),
                        (Tab::Restore, "Restore"),
                        (Tab::Duplicates, "Duplicates"),
                        (Tab::Libraries, "Library Actions"),
                    ] {
                        if tab != Tab::Backup && !system::CAN_CHANGE {
                            continue;
                        }
                        if page_button(ui, name, self.tab == tab) {
                            self.tab = tab;
                            if tab == Tab::Libraries {
                                self.libraries_opened();
                            }
                        }
                    }
                });
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                    if page_button(ui, "About", false) {
                        self.about = true;
                    }
                    ui.add_enabled_ui(self.job.is_none(), |ui| {
                        if page_button(ui, "Manual", self.tab == Tab::Manual) {
                            self.tab = Tab::Manual;
                        }
                    });
                    if page_button(ui, "Donate", false) {
                        system::open_web(DONATE);
                    }
                });
            });
    }

    fn about_ui(&mut self, ctx: &egui::Context) {
        if !self.about {
            return;
        }
        let shown = egui::Modal::new(egui::Id::unique("about")).frame(theme::dialog()).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.vertical_centered(|ui| {
                ui.add_space(12.0);
                ui.image((self.logo.id(), egui::vec2(88.0, 88.0)));
                ui.add_space(6.0);
                ui.label(theme::bold("Timbrarian").size(22.0));
                ui.label(RichText::new(VERSION).weak());
                ui.add_space(10.0);
                ui.label(format!("Keeps track of your Native Instruments libraries and plug-ins, so a reset {COMPUTER} can find them again."));
                ui.add_space(10.0);
                ui.label(theme::bold("Copyright © 2026 Shawn Johnson"));
                if ui.link(CONTACT).on_hover_text("Write an email").clicked() {
                    system::write_mail(CONTACT);
                }
                ui.add_space(10.0);
                ui.label("Free software under the GNU General Public License, version 3. You may share and change it.");
                if ui.link("Read the license").clicked() {
                    system::open_web(LICENSE);
                }
                if ui.link("Get the source code").clicked() {
                    system::open_web(SOURCE);
                }
                if ui
                    .link("Donate")
                    .on_hover_text("Opens ko-fi.com in your browser. Donations are optional.")
                    .clicked()
                {
                    system::open_web(DONATE);
                }
                ui.add_space(10.0);
                ui.label("Use at your own risk, without any warranty. We are not responsible for lost libraries.");
                ui.label("Timbrarian does not get around or replace any licensing or activation.");
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Not made or endorsed by Native Instruments. Kontakt and Native Access are their products.")
                        .small()
                        .weak(),
                );
                ui.add_space(10.0);
                if ui.add(primary("Close")).clicked() {
                    self.about = false;
                }
                ui.add_space(6.0);
            });
        });
        if shown.should_close() {
            self.about = false;
        }
    }
}

/// A wide button in the sidebar, marked when its page is open.
fn page_button(ui: &mut Ui, name: &str, open: bool) -> bool {
    let text = if open {
        theme::bold(name)
    } else {
        RichText::new(name).color(theme::TEXT)
    };
    let fill = if open {
        theme::RAISED
    } else {
        Color32::TRANSPARENT
    };
    let size = egui::vec2(ui.available_width(), 38.0);
    let button = egui::Button::new(text.size(15.5))
        .fill(fill)
        .min_size(size)
        .right_text("");
    let response = ui.add(button);
    if open {
        let bar =
            egui::Rect::from_min_size(response.rect.min, egui::vec2(4.0, response.rect.height()));
        ui.painter()
            .rect_filled(bar.shrink2(egui::vec2(0.0, 8.0)), 2.0, theme::ACCENT);
    }
    response.clicked()
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.poll();
        let ctx = ui.ctx().clone();
        self.sidebar(ui);
        if let Some(job) = &self.job {
            let text = job.progress.lock().unwrap().clone();
            egui::Panel::bottom("progress")
                .frame(egui::Frame::new().fill(theme::SIDE).inner_margin(12))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        if job.can_stop && ui.button("Stop").clicked() {
                            job.stop.store(true, Ordering::Relaxed);
                        }
                        ui.add(egui::Label::new(text).truncate());
                    });
                });
            ctx.request_repaint_after(Duration::from_millis(150));
        }
        let page = egui::Frame::new()
            .fill(theme::BACK)
            .inner_margin(egui::Margin {
                left: 24,
                right: 8,
                top: 18,
                bottom: 18,
            });
        egui::CentralPanel::default().frame(page).show(ui, |ui| {
            if let Some(e) = &self.error {
                ui.colored_label(BAD, e);
                ui.separator();
            }
            ui.add_enabled_ui(self.job.is_none(), |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        // Keeps the cards clear of the scroll bar.
                        ui.set_max_width(ui.available_width() - 16.0);
                        match self.tab {
                            Tab::Backup => self.backup_tab(ui),
                            Tab::Restore => self.restore_tab(ui),
                            Tab::Duplicates => self.duplicates_tab(ui),
                            Tab::Libraries => self.libraries_tab(ui),
                            Tab::Manual => self.manual.show(ui),
                        }
                    });
            });
        });
        self.confirm_ui(&ctx);
        self.duplicates_confirm(&ctx);
        self.libraries_confirm(&ctx);
        if self.libraries.refresh && self.job.is_none() {
            self.read_libraries(&ctx);
        }
        self.vendor_ui(&ctx);
        self.about_ui(&ctx);
    }
}

fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// The backup's file name, with its date when the user chose the name.
fn label(zip: &Path) -> String {
    let name = file_name(zip);
    match backup::made(zip) {
        Some(made) if !name.starts_with("backup-") => {
            format!("{name}  ({})", made.format("%b %-d, %Y"))
        }
        _ => name,
    }
}

fn summary(ui: &mut Ui, b: &Backup) {
    let mut parts = vec![
        format!("NI libraries: {}", b.libraries.len()),
        format!("NI programs: {}", b.programs.len()),
    ];
    for kind in ItemKind::ALL {
        let n = b.items.iter().filter(|i| i.kind == kind).count();
        if n > 0 {
            let what = if kind.is_folder() {
                "folders"
            } else {
                "plug-ins"
            };
            parts.push(format!("{} {what}: {n}", kind.label()));
        }
    }
    ui.label(parts.join("  ·  "));
}

pub(crate) fn details(ui: &mut Ui, title: &str, lines: &[String]) {
    if lines.is_empty() {
        return;
    }
    egui::CollapsingHeader::new(title)
        .id_salt(title)
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt(title)
                .max_height(160.0)
                .show_rows(ui, 16.0, lines.len(), |ui, rows| {
                    for l in &lines[rows] {
                        ui.add(egui::Label::new(l).truncate());
                    }
                });
        });
}

/// Returns the row whose vendor the user wants to change.
fn items_table(ui: &mut Ui, b: &Backup, filter: &str) -> Option<Request> {
    let libraries = b.libraries.iter().map(|l| {
        let key = folder_key(Path::new(&l.content_dir));
        let vendor = (b.library_vendor(l), &l.vendor);
        ("NI library", &l.name, vendor, l.content_dir.clone(), key)
    });
    let items = b.items.iter().map(|i| {
        let vendor = (b.item_vendor(i), &i.vendor);
        let path = i.path.display().to_string();
        (i.kind.label(), &i.name, vendor, path, item_key(i))
    });
    let rows: Vec<_> = libraries
        .chain(items)
        .filter(|(kind, name, (vendor, _), path, _)| {
            let vendor = vendor.map_or("", |v| v.0);
            [kind, &name[..], vendor, path]
                .iter()
                .any(|t| t.to_lowercase().contains(filter))
        })
        .collect();
    let mut request = None;
    TableBuilder::new(ui)
        .id_salt("items")
        .striped(true)
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .max_scroll_height(360.0)
        .column(Column::exact(80.0))
        .column(Column::initial(220.0).resizable(true).clip(true))
        .column(Column::initial(180.0).resizable(true).clip(true))
        .column(Column::remainder().clip(true))
        .header(20.0, |mut h| {
            for t in ["Type", "Name", "Vendor", "Location"] {
                h.col(|ui| {
                    ui.strong(t);
                });
            }
        })
        .body(|body| {
            body.rows(22.0, rows.len(), |mut row| {
                let (kind, name, (vendor, found), path, key) = &rows[row.index()];
                let text = |ui: &mut Ui, t: &str| {
                    ui.add(egui::Label::new(t).truncate());
                };
                row.col(|ui| text(ui, kind));
                row.col(|ui| text(ui, name));
                row.col(|ui| {
                    if vendor_ui::cell(ui, *vendor) {
                        request = Some(Request {
                            keys: vec![key.clone()],
                            name: name.to_string(),
                            found: (*found).clone(),
                        });
                    }
                });
                row.col(|ui| text(ui, path));
            });
        });
    request
}

fn plan_table(ui: &mut Ui, plan: &mut Plan) {
    TableBuilder::new(ui)
        .id_salt("plan")
        .striped(true)
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .max_scroll_height(420.0)
        .column(Column::exact(24.0))
        .column(Column::initial(260.0).resizable(true).clip(true))
        .column(Column::exact(130.0))
        .column(Column::remainder().clip(true))
        .header(20.0, |mut h| {
            for t in ["", "Library", "Status", "Location"] {
                h.col(|ui| {
                    ui.strong(t);
                });
            }
        })
        .body(|body| {
            body.rows(24.0, plan.libraries.len(), |mut row| {
                let lib = &mut plan.libraries[row.index()];
                let (text, color) = match lib.status {
                    Status::Registered => ("Already set up", GOOD),
                    Status::Ready => ("Found", GOOD),
                    Status::Moved => ("Found, moved", GOOD),
                    Status::Ambiguous => ("Found twice", WARN),
                    Status::Missing => ("Not found", BAD),
                };
                row.col(|ui| {
                    ui.add_enabled(
                        lib.new_dir.is_some(),
                        egui::Checkbox::without_text(&mut lib.selected),
                    );
                });
                row.col(|ui| {
                    ui.add(egui::Label::new(&lib.name).truncate());
                });
                row.col(|ui| {
                    ui.colored_label(color, text);
                });
                row.col(|ui| {
                    ui.horizontal(|ui| {
                        if ui.small_button("Locate…").clicked()
                            && let Some(f) = rfd::FileDialog::new()
                                .set_title(format!("Folder for {}", lib.name))
                                .pick_folder()
                        {
                            lib.new_dir = Some(f.display().to_string());
                            lib.status = Status::Moved;
                            lib.selected = true;
                        }
                        ui.add(
                            egui::Label::new(lib.new_dir.as_ref().unwrap_or(&lib.old_dir))
                                .truncate(),
                        );
                    });
                });
            });
        });
}

fn report_ui(ui: &mut Ui, r: &Report) {
    ui.colored_label(
        if r.errors.is_empty() { GOOD } else { WARN },
        format!(
            "Restored. Libraries: {}. Settings files: {}.",
            r.restored.len(),
            r.settings_files
        ),
    );
    if r.activation_files > 0 {
        ui.label(format!("Activation files: {}.", r.activation_files));
    }
    if r.programs_left_out > 0 {
        ui.label(format!(
            "Program files left for Native Access to install: {}. They are in the backup.",
            r.programs_left_out
        ));
    }
    ui.label("Restart the PC, then open Native Access and sign in.");
    ui.label(
        "Native Access may show Install for every library at first. Don't click it. Wait a minute or two until its list is up to date.",
    );
    ui.label(
        RichText::new(format!(
            "Earlier records saved in {}",
            r.safety_copy.display()
        ))
        .weak(),
    );
    for n in &r.notes {
        ui.label(n);
    }
    details(ui, &format!("Problems: {}", r.errors.len()), &r.errors);
}
