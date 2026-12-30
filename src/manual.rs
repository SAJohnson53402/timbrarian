// Copyright (C) 2026 Shawn Johnson
// SPDX-License-Identifier: GPL-3.0-only

//! The instruction manual. Its text and screenshots are part of the program, so it is always there.
//!
//! The text is in `assets/manual.md`, in a small part of Markdown: `##` starts a section, `>` a
//! note and `> !` a warning. Pictures name a file of [`PICTURES`].

use crate::theme::{self, WARN, card, page_title, primary};
use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Frame, Margin, Sense, Stroke, TextFormat, Ui,
    text::LayoutJob,
};
use std::collections::HashMap;

#[cfg(windows)]
const TEXT: &str = include_str!("../assets/manual.md");
#[cfg(not(windows))]
const TEXT: &str = include_str!("../assets/manual-mac.md");
const PICTURES: [(&str, &[u8]); 9] = [
    ("backup", include_bytes!("../assets/manual/backup.png")),
    ("restore", include_bytes!("../assets/manual/restore.png")),
    ("dup", include_bytes!("../assets/manual/dup.png")),
    ("review", include_bytes!("../assets/manual/review.png")),
    ("agree", include_bytes!("../assets/manual/agree.png")),
    ("actions", include_bytes!("../assets/manual/actions.png")),
    ("archive", include_bytes!("../assets/manual/archive.png")),
    ("archived", include_bytes!("../assets/manual/archived.png")),
    ("vendor", include_bytes!("../assets/manual/vendor.png")),
];
const SIZE: f32 = 15.0;

#[derive(Debug, PartialEq)]
enum Block {
    Heading(&'static str),
    Text(&'static str),
    Note {
        warning: bool,
        text: &'static str,
    },
    /// The mark, such as `1.`, and the text of each item.
    List(Vec<(String, &'static str)>),
    /// The first row is the header.
    Table(Vec<Vec<&'static str>>),
    Picture {
        about: &'static str,
        name: &'static str,
    },
}

struct Section {
    title: &'static str,
    blocks: Vec<Block>,
}

pub(crate) struct State {
    sections: Vec<Section>,
    open: usize,
    /// Pictures are unpacked when they are first shown.
    pictures: HashMap<&'static str, egui::TextureHandle>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            sections: parse(TEXT),
            open: 0,
            pictures: HashMap::new(),
        }
    }
}

fn parse(text: &'static str) -> Vec<Section> {
    let mut sections: Vec<Section> = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(title) = line.strip_prefix("## ") {
            sections.push(Section {
                title,
                blocks: Vec::new(),
            });
            continue;
        }
        let Some(section) = sections.last_mut() else {
            continue;
        };
        let blocks = &mut section.blocks;
        let item = line
            .strip_prefix("- ")
            .map(|t| ("•".to_string(), t))
            .or_else(|| {
                let (n, t) = line.split_once(". ")?;
                n.parse::<u32>().ok().map(|n| (format!("{n}."), t))
            });
        if let Some(title) = line.strip_prefix("### ") {
            blocks.push(Block::Heading(title));
        } else if let Some(text) = line.strip_prefix("> ! ") {
            blocks.push(Block::Note {
                warning: true,
                text,
            });
        } else if let Some(text) = line.strip_prefix("> ") {
            blocks.push(Block::Note {
                warning: false,
                text,
            });
        } else if let Some(item) = item {
            match blocks.last_mut() {
                // A list that starts at 1 again is a new one.
                Some(Block::List(items)) if item.0 != "1." => items.push(item),
                _ => blocks.push(Block::List(vec![item])),
            }
        } else if line.starts_with('|') {
            if line.starts_with("| ---") {
                continue;
            }
            let row = line.trim_matches('|').split('|').map(str::trim).collect();
            match blocks.last_mut() {
                Some(Block::Table(rows)) => rows.push(row),
                _ => blocks.push(Block::Table(vec![row])),
            }
        } else if let Some((about, name)) = line
            .strip_prefix("![")
            .and_then(|l| l.strip_suffix(')'))
            .and_then(|l| l.split_once("]("))
        {
            blocks.push(Block::Picture { about, name });
        } else {
            blocks.push(Block::Text(line));
        }
    }
    sections
}

/// Text with `**bold**`, `*italic*` and `` `code` `` parts.
fn styled(text: &str, color: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let mut rest = text;
    while !rest.is_empty() {
        let mark = ["**", "*", "`"]
            .into_iter()
            .find(|m| rest.starts_with(m) && rest[m.len()..].contains(m));
        let (mark, part) = match mark {
            Some(m) => {
                let end = rest[m.len()..].find(m).unwrap_or_default();
                let part = &rest[m.len()..m.len() + end];
                rest = &rest[end + 2 * m.len()..];
                (m, part)
            }
            None => {
                let first = rest.chars().next().map_or(0, char::len_utf8);
                let end = rest[first..]
                    .find(['*', '`'])
                    .map_or(rest.len(), |i| i + first);
                let part = &rest[..end];
                rest = &rest[end..];
                ("", part)
            }
        };
        let mut format = TextFormat::simple(FontId::proportional(SIZE), color);
        format.line_height = Some(SIZE * 1.45);
        match mark {
            "**" => {
                format.font_id.family = FontFamily::Name("bold".into());
                format.color = Color32::WHITE;
            }
            "*" => format.italics = true,
            "`" => {
                format.font_id = FontId::monospace(SIZE - 1.0);
                format.background = theme::RAISED;
            }
            _ => {}
        }
        job.append(part, 0.0, format);
    }
    job
}

fn paragraph(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(styled(text, theme::TEXT)).wrap());
}

fn unpack(png: &[u8]) -> Result<egui::ColorImage, png::DecodingError> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    let mut data = vec![0; reader.output_buffer_size().unwrap_or_default()];
    let info = reader.next_frame(&mut data)?;
    data.truncate(info.buffer_size());
    let size = [info.width as usize, info.height as usize];
    let pixels = match info.color_type {
        png::ColorType::Rgba => egui::ColorImage::from_rgba_unmultiplied(size, &data),
        _ => egui::ColorImage::from_rgb(size, &data),
    };
    Ok(pixels)
}

impl State {
    pub(crate) fn show(&mut self, ui: &mut Ui) {
        page_title(
            ui,
            "Manual",
            "How Timbrarian works, and what to watch out for.",
        );
        let mut goto = None;
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (i, s) in self.sections.iter().enumerate() {
                    if ui.selectable_label(i == self.open, s.title).clicked() {
                        goto = Some(i);
                    }
                }
            });
        });
        let section = &self.sections[self.open];
        card(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            ui.label(theme::bold(section.title).size(21.0));
            for (i, block) in section.blocks.iter().enumerate() {
                ui.push_id((self.open, i), |ui| block_ui(ui, block, &mut self.pictures));
            }
        });
        ui.horizontal(|ui| {
            let size = egui::vec2(0.0, 34.0);
            if self.open > 0 {
                let title = self.sections[self.open - 1].title;
                if ui
                    .add(egui::Button::new(format!("Back: {title}")).min_size(size))
                    .clicked()
                {
                    goto = Some(self.open - 1);
                }
            }
            if let Some(next) = self.sections.get(self.open + 1)
                && ui.add(primary(format!("Next: {}", next.title))).clicked()
            {
                goto = Some(self.open + 1);
            }
        });
        if let Some(i) = goto {
            self.open = i;
            // The new section starts at its top.
            ui.scroll_with_delta_animation(
                egui::vec2(0.0, f32::INFINITY),
                egui::style::ScrollAnimation::none(),
            );
        }
    }
}

fn block_ui(ui: &mut Ui, block: &Block, pictures: &mut HashMap<&'static str, egui::TextureHandle>) {
    match block {
        Block::Heading(title) => {
            ui.add_space(6.0);
            ui.label(theme::bold(*title).size(17.0));
        }
        Block::Text(text) => paragraph(ui, text),
        Block::Note { warning, text } => {
            let color = if *warning { WARN } else { theme::ACCENT };
            Frame::new()
                .fill(color.gamma_multiply(0.12))
                .stroke(Stroke::new(1.0, color))
                .corner_radius(8)
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    paragraph(ui, text);
                });
        }
        Block::List(items) => {
            for (mark, text) in items {
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(24.0, SIZE * 1.45),
                        egui::Layout::right_to_left(egui::Align::Min),
                        |ui| ui.label(styled(mark, theme::ACCENT)),
                    );
                    paragraph(ui, text);
                });
            }
        }
        Block::Table(rows) => table(ui, rows),
        Block::Picture { about, name } => {
            if !pictures.contains_key(name)
                && let Some((_, png)) = PICTURES.iter().find(|p| p.0 == *name)
                && let Ok(image) = unpack(png)
            {
                let texture = ui
                    .ctx()
                    .load_texture(*name, image, egui::TextureOptions::LINEAR);
                pictures.insert(name, texture);
            }
            match pictures.get(name) {
                Some(texture) => {
                    let picture = egui::Image::new(texture)
                        .fit_to_original_size(1.0)
                        .max_width(ui.available_width().min(texture.resolution_vec2().x))
                        .corner_radius(CornerRadius::same(8))
                        .alt_text(*about)
                        .sense(Sense::hover());
                    let shown = ui.add(picture);
                    ui.painter().rect_stroke(
                        shown.rect,
                        8,
                        Stroke::new(1.0, theme::LINE),
                        egui::StrokeKind::Outside,
                    );
                }
                None => paragraph(ui, about),
            }
        }
    }
}

/// Columns get room by their longest text, and long texts wrap.
fn table(ui: &mut Ui, rows: &[Vec<&'static str>]) {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(1);
    let weight = |c: usize| {
        let longest = rows
            .iter()
            .filter_map(|r| r.get(c))
            .map(|t| t.chars().count())
            .max();
        (longest.unwrap_or(1) as f32).clamp(16.0, 60.0)
    };
    let total: f32 = (0..columns).map(weight).sum();
    const GAP: f32 = 16.0;
    let room = ui.available_width() - 20.0 - GAP * (columns - 1) as f32;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(GAP, 0.0);
        for (i, row) in rows.iter().enumerate() {
            let fill = match i {
                0 => theme::RAISED,
                i if i % 2 == 0 => theme::SIDE,
                _ => Color32::TRANSPARENT,
            };
            Frame::new()
                .fill(fill)
                .corner_radius(4)
                .inner_margin(Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        for (c, text) in row.iter().enumerate() {
                            let width = room * weight(c) / total;
                            ui.vertical(|ui| {
                                ui.set_width(width);
                                if i == 0 {
                                    ui.label(theme::bold(*text));
                                } else {
                                    paragraph(ui, text);
                                }
                            });
                        }
                    });
                });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_manual_is_complete() {
        let sections = parse(TEXT);
        assert_eq!(sections.len(), if cfg!(windows) { 13 } else { 7 });
        let blocks: Vec<&Block> = sections.iter().flat_map(|s| &s.blocks).collect();
        let mut shown: Vec<&str> = Vec::new();
        for block in &blocks {
            match block {
                Block::Picture { name, .. } => shown.push(name),
                Block::Table(rows) => {
                    assert!(rows.len() > 1 && rows.iter().all(|r| r.len() == rows[0].len()));
                }
                _ => {}
            }
        }
        if cfg!(windows) {
            assert_eq!(shown, PICTURES.map(|p| p.0));
        } else {
            assert_eq!(shown, [""; 0]);
        }
        for (name, png) in PICTURES {
            assert!(unpack(png).is_ok(), "{name}");
        }
        let text = |b: &&&Block| matches!(b, Block::Note { text, .. } if text.contains("own risk"));
        assert_eq!(blocks.iter().filter(text).count(), 1);
    }

    #[test]
    fn marks_are_not_shown() {
        let job = styled("a **b** `c\\d` *e* 2 * 3", Color32::WHITE);
        assert_eq!(job.text, "a b c\\d e 2 * 3");
    }
}
