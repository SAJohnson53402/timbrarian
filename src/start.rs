// Copyright (C) 2026 Shawn Johnson
// SPDX-License-Identifier: GPL-3.0-only

//! Opens the window. A graphics driver can fail in ways that end the whole program, so the program
//! starts itself once per way of drawing until a window appears, and keeps a log of what happened.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use eframe::egui_wgpu::{WgpuSetup, WgpuSetupCreateNew};
use eframe::{NativeOptions, Renderer, egui, wgpu};

use crate::app;

/// Picks one way of drawing instead of trying each.
const RENDERER: &str = "TIMBRARIAN_RENDERER";
/// The file in which a started copy says how far it got: `GRAPHICS`, then `DRAWN`.
const READY: &str = "TIMBRARIAN_READY";
/// Direct3D 12, OpenGL, Vulkan, and Direct3D without a graphics card.
#[cfg(windows)]
const RENDERERS: [&str; 4] = ["dx12", "gl", "vulkan", "software"];
#[cfg(not(windows))]
const RENDERERS: [&str; 2] = ["metal", "gl"];
const GRAPHICS: &str = "graphics";
const DRAWN: &str = "drawn";
/// How long the graphics driver may take. A driver that hangs never answers.
const DRIVER_PATIENCE: Duration = Duration::from_secs(15);
/// How long a window may take to appear, with a slow drive to wake up for example.
const PATIENCE: Duration = Duration::from_secs(60);
/// How long a window must last before it counts as working.
const SETTLE: Duration = Duration::from_secs(4);
const MOST_LOG_LINES: usize = 400;

static LOG: OnceLock<PathBuf> = OnceLock::new();
static OPEN: AtomicBool = AtomicBool::new(false);

pub fn main() {
    let folder = keeper::system::System::current().app_folder();
    let _ = std::fs::create_dir_all(&folder);
    let _ = LOG.set(folder.join("startup.log"));
    report_panics();

    let chosen = std::env::var(RENDERER).ok();
    if let Some(ready) = std::env::var_os(READY) {
        let renderer = chosen.unwrap_or_default();
        if let Err(error) = open(&renderer, Some(ready.into())) {
            note(&format!("{renderer}: {error}"));
            std::process::exit(1);
        }
        return;
    }

    let _ = std::fs::remove_file(log_file());
    note(&format!(
        "Timbrarian {} on {}",
        env!("CARGO_PKG_VERSION"),
        system_version()
    ));
    // Metal is on every Mac this runs on, and a second copy would show a second icon in the Dock.
    #[cfg(not(windows))]
    if chosen.is_none() {
        match open(RENDERERS[0], None) {
            Ok(()) => return,
            Err(error) => note(&format!("{}: {error}", RENDERERS[0])),
        }
    }
    let remembered = folder.join("renderer.txt");
    let last = std::fs::read_to_string(&remembered).unwrap_or_default();
    for renderer in order(chosen.as_deref(), last.trim()) {
        match try_open(
            renderer,
            &folder.join(format!("window-{}.open", std::process::id())),
        ) {
            Ok(()) => {
                note(&format!("{renderer}: the window opened"));
                let _ = std::fs::write(&remembered, renderer);
                return;
            }
            Err(Failure::Window(why)) => note(&format!("{renderer}: {why}")),
            Err(Failure::Start(why)) => {
                // Security software can stop a program from starting another one.
                note(&format!("{renderer}: could not start a second copy: {why}"));
                match open(renderer, None) {
                    Ok(()) => return,
                    Err(error) => note(&format!("{renderer}: {error}")),
                }
                break;
            }
        }
    }
    show_error("Timbrarian could not open its window. Updating the graphics driver may help.");
}

/// The way that worked last time comes first. A choice made with the environment variable is the only one.
fn order<'a>(chosen: Option<&'a str>, last: &str) -> Vec<&'a str> {
    if let Some(chosen) = chosen.filter(|c| RENDERERS.contains(c)) {
        return vec![chosen];
    }
    let mut order = RENDERERS.to_vec();
    order.sort_by_key(|r| *r != last);
    order
}

enum Failure {
    /// The second copy did not start.
    Start(std::io::Error),
    /// It started, but no window stayed open.
    Window(String),
}

fn try_open(renderer: &str, ready: &Path) -> Result<(), Failure> {
    let _ = std::fs::remove_file(ready);
    let mut child = std::env::current_exe()
        .and_then(|exe| {
            Command::new(exe)
                .env(RENDERER, renderer)
                .env(READY, ready)
                .spawn()
        })
        .map_err(Failure::Start)?;
    let result = watch(&mut child, ready).map_err(Failure::Window);
    let _ = std::fs::remove_file(ready);
    result
}

fn watch(child: &mut Child, ready: &Path) -> Result<(), String> {
    let started = Instant::now();
    let mut opened: Option<Instant> = None;
    loop {
        let ended = child.try_wait().map_err(|e| e.to_string())?;
        let reached = std::fs::read_to_string(ready).unwrap_or_default();
        if opened.is_none() && reached == DRAWN {
            opened = Some(Instant::now());
        }
        if let Some(status) = ended {
            // Someone may close the window right after it opens.
            return if status.success() && opened.is_some() {
                Ok(())
            } else {
                Err(format!("ended before the window was usable ({status})"))
            };
        }
        let patience = if reached.is_empty() {
            DRIVER_PATIENCE
        } else {
            PATIENCE
        };
        match opened {
            Some(at) if at.elapsed() > SETTLE => return Ok(()),
            None if started.elapsed() > patience => {
                // Not waited for: a process that is stuck in a driver may never end.
                let _ = child.kill();
                return Err(format!("no window after {} seconds", patience.as_secs()));
            }
            _ => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

fn open(renderer: &str, ready: Option<PathBuf>) -> eframe::Result {
    if log::set_logger(&Log).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
    #[cfg(debug_assertions)]
    fail_on_purpose(renderer);
    let mut options = NativeOptions {
        renderer: if renderer == "gl" {
            Renderer::Glow
        } else {
            Renderer::Wgpu
        },
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1120.0, 780.0])
            .with_icon(egui::IconData {
                rgba: app::ICON.to_vec(),
                width: app::ICON_SIZE,
                height: app::ICON_SIZE,
            })
            .with_min_inner_size([860.0, 560.0]),
        ..Default::default()
    };
    options.wgpu_options.wgpu_setup = WgpuSetup::CreateNew(graphics(renderer));
    eframe::run_native(
        "Timbrarian",
        options,
        Box::new(|cc| {
            if let Some(ready) = &ready {
                let _ = std::fs::write(ready, GRAPHICS);
            }
            Ok(Box::new(Window {
                app: app::App::new(cc),
                frames: 0,
                ready,
            }))
        }),
    )
}

fn graphics(renderer: &str) -> WgpuSetupCreateNew {
    let mut setup = WgpuSetupCreateNew::without_display_handle();
    setup.instance_descriptor.backends = match renderer {
        "vulkan" => wgpu::Backends::VULKAN,
        "metal" => wgpu::Backends::METAL,
        _ => wgpu::Backends::DX12,
    };
    if renderer == "software" {
        setup.native_adapter_selector = Some(Arc::new(|adapters, _| {
            adapters
                .iter()
                .find(|a| a.get_info().device_type == wgpu::DeviceType::Cpu)
                .cloned()
                .ok_or_else(|| "Windows has no software renderer".to_string())
        }));
    }
    setup
}

/// The app, plus a sign to the copy that started it once a few frames have been drawn.
struct Window {
    app: app::App,
    frames: u32,
    ready: Option<PathBuf>,
}

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.app.ui(ui, frame);
        if OPEN.load(Ordering::Relaxed) {
            return;
        }
        self.frames += 1;
        ui.ctx().request_repaint();
        if self.frames > 3 {
            OPEN.store(true, Ordering::Relaxed);
            if self.ready.is_none() {
                note("the window opened");
            }
            log::set_max_level(log::LevelFilter::Error);
            if let Some(ready) = &self.ready {
                let _ = std::fs::write(ready, DRAWN);
            }
        }
    }
}

fn log_file() -> &'static Path {
    LOG.get().map_or(Path::new("startup.log"), |p| p)
}

fn note(text: &str) {
    static LINES: AtomicUsize = AtomicUsize::new(0);
    eprintln!("{text}");
    if LINES.fetch_add(1, Ordering::Relaxed) >= MOST_LOG_LINES {
        return;
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_file());
    if let Ok(mut file) = file {
        let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
        let _ = file.write_all(format!("{now}  {text}\r\n").as_bytes());
    }
}

/// Puts what the graphics libraries report in the log.
struct Log;

impl log::Log for Log {
    fn enabled(&self, about: &log::Metadata) -> bool {
        about.level() <= log::Level::Warn || about.target().starts_with("eg")
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            note(&format!("  {}: {}", record.target(), record.args()));
        }
    }

    fn flush(&self) {}
}

fn report_panics() {
    std::panic::set_hook(Box::new(|info| {
        note(&format!(
            "Error in Timbrarian {}: {info}\r\n{}",
            env!("CARGO_PKG_VERSION"),
            std::backtrace::Backtrace::force_capture()
        ));
        // Before the window opens, the copy that started this one reports the problem.
        let main = std::thread::current().name() == Some("main");
        if main && (OPEN.load(Ordering::Relaxed) || std::env::var_os(READY).is_none()) {
            show_error("Timbrarian has to close because of an error.");
        }
    }));
}

fn show_error(what: &str) {
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("Timbrarian")
        .set_description(format!(
            "{what}\n\nDetails are in this file:\n{}\n\nFor help, send it to timbrarian@gmail.com.",
            log_file().display()
        ))
        .show();
}

#[cfg(not(windows))]
fn system_version() -> String {
    keeper::checkup::system()
}

#[cfg(windows)]
fn system_version() -> String {
    {
        let key = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
            .open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
        if let Ok(key) = key {
            let value = |name| key.get_value::<String, _>(name).unwrap_or_default();
            return format!("{} build {}", value("ProductName"), value("CurrentBuild"));
        }
    }
    "an unknown Windows version".into()
}

/// For trying out the checks above: TIMBRARIAN_FAIL="dx12=panic gl=crash vulkan=hang software=quit".
#[cfg(debug_assertions)]
fn fail_on_purpose(renderer: &str) {
    let plan = std::env::var("TIMBRARIAN_FAIL").unwrap_or_default();
    let how = plan
        .split_whitespace()
        .filter_map(|p| p.split_once('='))
        .find(|p| p.0 == renderer)
        .map(|p| p.1);
    match how {
        Some("panic") => panic!("on purpose"),
        Some("crash") => std::process::abort(),
        Some("hang") => std::thread::sleep(PATIENCE * 2),
        Some("quit") => std::process::exit(0),
        _ => {}
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn tries_what_worked_last_time_first() {
        assert_eq!(order(None, ""), RENDERERS);
        assert_eq!(order(None, "gl"), ["gl", "dx12", "vulkan", "software"]);
        assert_eq!(order(Some("vulkan"), "gl"), ["vulkan"]);
        assert_eq!(order(Some("nonsense"), "?"), RENDERERS);
    }
}
