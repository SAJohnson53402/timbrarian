// Copyright (C) 2026 Shawn Johnson
// SPDX-License-Identifier: GPL-3.0-only

//! Colors, fonts and the few shapes every page is built from.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin,
    RichText, Stroke, TextStyle, Ui, Vec2, Visuals,
};
use std::sync::Arc;

pub const BACK: Color32 = Color32::from_rgb(21, 23, 26);
pub const SIDE: Color32 = Color32::from_rgb(27, 30, 34);
pub const CARD: Color32 = Color32::from_rgb(33, 37, 42);
pub const RAISED: Color32 = Color32::from_rgb(47, 53, 60);
pub const LINE: Color32 = Color32::from_rgb(52, 58, 65);
pub const TEXT: Color32 = Color32::from_rgb(214, 218, 223);
pub const WEAK: Color32 = Color32::from_rgb(150, 159, 170);
pub const ACCENT: Color32 = Color32::from_rgb(53, 182, 200);
pub const GOOD: Color32 = Color32::from_rgb(84, 200, 145);
pub const WARN: Color32 = Color32::from_rgb(244, 164, 78);
pub const BAD: Color32 = Color32::from_rgb(255, 118, 118);

const BOLD: &str = "bold";

pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_fonts(fonts());
    ctx.all_styles_mut(|s| {
        s.visuals = visuals();
        s.spacing.item_spacing = Vec2::new(8.0, 7.0);
        s.spacing.button_padding = Vec2::new(11.0, 5.0);
        s.spacing.interact_size.y = 26.0;
        s.text_styles = [
            (
                TextStyle::Heading,
                FontId::new(24.0, FontFamily::Name(BOLD.into())),
            ),
            (TextStyle::Body, FontId::proportional(14.5)),
            (TextStyle::Button, FontId::proportional(14.5)),
            (TextStyle::Small, FontId::proportional(12.5)),
            (TextStyle::Monospace, FontId::monospace(13.5)),
        ]
        .into();
    });
}

/// The system's own fonts, so the app looks at home. Falls back to the built-in ones.
fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let folder = if cfg!(windows) {
        std::env::var_os("WINDIR")
            .map(|w| std::path::PathBuf::from(w).join("Fonts"))
            .unwrap_or_default()
    } else {
        "/System/Library/Fonts/Supplemental".into()
    };
    let [text, bold, code] = if cfg!(windows) {
        ["segoeui.ttf", "seguisb.ttf", "consola.ttf"]
    } else {
        ["Arial.ttf", "Arial Bold.ttf", "Andale Mono.ttf"]
    };
    let fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    fonts
        .families
        .insert(FontFamily::Name(BOLD.into()), fallback);
    for (file, family) in [
        (text, FontFamily::Proportional),
        (code, FontFamily::Monospace),
        (text, FontFamily::Name(BOLD.into())),
        (bold, FontFamily::Name(BOLD.into())),
    ] {
        if let Ok(data) = std::fs::read(folder.join(file)) {
            fonts
                .font_data
                .insert(file.into(), Arc::new(FontData::from_owned(data)));
            fonts
                .families
                .entry(family)
                .or_default()
                .insert(0, file.into());
        }
    }
    fonts
}

fn visuals() -> Visuals {
    let mut v = Visuals::dark();
    v.override_text_color = None;
    v.weak_text_color = Some(WEAK);
    v.hyperlink_color = ACCENT;
    v.panel_fill = BACK;
    v.window_fill = CARD;
    v.window_stroke = Stroke::new(1.0, LINE);
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(8);
    v.extreme_bg_color = BACK;
    v.faint_bg_color = Color32::from_rgb(38, 42, 48);
    v.warn_fg_color = WARN;
    v.error_fg_color = BAD;
    v.selection.bg_fill = ACCENT.gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    let w = &mut v.widgets;
    for (state, fill, border, text) in [
        (&mut w.noninteractive, CARD, LINE, TEXT),
        (&mut w.inactive, RAISED, Color32::TRANSPARENT, TEXT),
        (
            &mut w.hovered,
            Color32::from_rgb(60, 67, 76),
            ACCENT,
            Color32::WHITE,
        ),
        (
            &mut w.active,
            Color32::from_rgb(70, 78, 88),
            ACCENT,
            Color32::WHITE,
        ),
        (&mut w.open, RAISED, LINE, Color32::WHITE),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, border);
        state.fg_stroke = Stroke::new(1.0, text);
        state.corner_radius = CornerRadius::same(6);
        state.expansion = 0.0;
    }
    // Checkboxes and radio buttons need to stand out from the card.
    w.inactive.bg_fill = Color32::from_rgb(82, 91, 102);
    v
}

pub fn bold(text: impl Into<String>) -> RichText {
    RichText::new(text)
        .family(FontFamily::Name(BOLD.into()))
        .color(Color32::WHITE)
}

/// The title of a page and a line on what it is for.
pub fn page_title(ui: &mut Ui, title: &str, purpose: &str) {
    ui.label(bold(title).size(24.0));
    ui.label(RichText::new(purpose).color(WEAK));
    ui.add_space(6.0);
}

pub fn card<R>(ui: &mut Ui, contents: impl FnOnce(&mut Ui) -> R) -> R {
    let result = Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(10)
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            contents(ui)
        });
    ui.add_space(6.0);
    result.inner
}

/// The main button of a page.
pub fn primary(text: impl Into<String>) -> egui::Button<'static> {
    let label = RichText::new(text)
        .family(FontFamily::Name(BOLD.into()))
        .size(15.5)
        .color(Color32::from_rgb(10, 26, 30));
    egui::Button::new(label)
        .fill(ACCENT)
        .min_size(Vec2::new(0.0, 34.0))
}

/// The frame of a dialog box.
pub fn dialog() -> Frame {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(12)
        .inner_margin(Margin::same(20))
}
