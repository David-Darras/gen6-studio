// Copyright (C) 2026  David Darras
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

//! A view of bytes in hexadecimal: the offset, sixteen bytes, and the same bytes as text. Each field that Studio knows (see
//! [`crate::fields`]) has a color, and a list below the bytes gives its name and its value. A click, or the arrows, choose a byte.

use crate::fields::{Field, Layout};
use sango_ui::egui::{self, TextStyle};
use sango_ui::theme::color;
use sango_ui::widget;

/// The number of bytes on one line.
const WIDTH: usize = 16;

/// The text of one line: the offset, the bytes in two groups of eight, and the characters.
pub fn line(bytes: &[u8], row: usize) -> String {
    let start = row * WIDTH;
    let chunk = &bytes[start.min(bytes.len())..(start + WIDTH).min(bytes.len())];
    let mut text = format!("{start:08x}  ");
    for i in 0..WIDTH {
        match chunk.get(i) {
            Some(b) => text.push_str(&format!("{b:02x} ")),
            None => text.push_str("   "),
        }
        if i == 7 {
            text.push(' ');
        }
    }
    text.push_str(" ");
    for &b in chunk {
        text.push(if (0x20..0x7f).contains(&b) { b as char } else { '.' });
    }
    text
}

/// The number of lines of a list of bytes.
pub fn line_count(bytes: &[u8]) -> usize {
    bytes.len().div_ceil(WIDTH)
}

/// The column of the first digit of a byte of a line (see [`line`]).
fn hex_column(place: usize) -> usize {
    10 + 3 * place + usize::from(place >= 8)
}

/// The column of the character of a byte.
fn text_column(place: usize) -> usize {
    10 + 3 * WIDTH + 2 + place
}

/// The byte of a line that a column shows.
fn byte_of_column(column: f32) -> Option<usize> {
    let column = column.floor().max(0.0) as usize;
    (0..WIDTH).find(|&place| column == text_column(place) || (hex_column(place)..hex_column(place) + 2).contains(&column))
}

/// The colors of the fields, one after the other.
const PALETTE: [[u8; 3]; 6] = [[255, 196, 196], [255, 222, 160], [200, 236, 170], [170, 232, 232], [190, 208, 255], [232, 196, 248]];

fn field_color(index: usize, strong: bool) -> egui::Color32 {
    let [r, g, b] = PALETTE[index % PALETTE.len()];
    let shade = |c: u8| if strong { (f32::from(c) * 0.78) as u8 } else { c };
    egui::Color32::from_rgb(shade(r), shade(g), shade(b))
}

/// What the view remembers: the byte that is chosen and the lines on the screen.
#[derive(Default)]
pub struct State {
    pub selected: Option<usize>,
    visible: std::ops::Range<usize>,
    /// The line to bring on the screen.
    scroll_to: Option<usize>,
    /// The chosen byte at the last frame: when it changes, the list of the fields shows its field.
    listed: Option<usize>,
}

impl State {
    /// Moves the chosen byte, and brings its line on the screen.
    fn move_by(&mut self, step: isize, length: usize) {
        if length == 0 {
            return;
        }
        let byte = self.selected.map_or(0, |b| b.saturating_add_signed(step)).min(length - 1);
        self.selected = Some(byte);
        if !self.visible.contains(&(byte / WIDTH)) || byte / WIDTH + 1 >= self.visible.end {
            self.scroll_to = Some(byte / WIDTH);
        }
    }
}

/// The name, the type and the value of a field.
fn describe(ui: &mut egui::Ui, field: &Field) {
    ui.horizontal(|ui| {
        if let Some([r, g, b]) = field.swatch {
            let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(14.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, 3.0, egui::Color32::from_rgb(r, g, b));
        }
        ui.label(egui::RichText::new(&field.name).strong());
        ui.label(widget::hint(&format!("{} · {} byte(s) at {:#x}", field.kind, field.end - field.start, field.start)));
    });
}

/// A value on a few lines, cut when it is long.
fn short(value: &str) -> String {
    let line = value.replace('\n', "  ·  ");
    match line.char_indices().nth(240) {
        Some((end, _)) => format!("{}…", &line[..end]),
        None => line,
    }
}

/// Draws the bytes with their fields. Only the lines that are on the screen are made, so a big file costs nothing.
pub fn show(ui: &mut egui::Ui, bytes: &[u8], layout: &Layout, state: &mut State) {
    let id = egui::Id::new("archive_hex");
    if state.selected.is_some_and(|b| b >= bytes.len()) {
        state.selected = None;
    }
    // The chosen field: its whole value is above the bytes (a line of the list cuts a long one).
    let shown = state.selected.and_then(|byte| layout.field_at(byte));
    ui.horizontal(|ui| {
        ui.label(widget::title(if layout.format.is_empty() { "Unknown format" } else { &layout.format }));
        widget::help(ui, "Each color is a field of the file. Click a byte or a line of the list, then move with the arrows.");
    });
    ui.allocate_ui(egui::vec2(ui.available_width(), 56.0), |ui| {
        ui.set_min_height(56.0);
        match shown.map(|i| &layout.fields[i]) {
            Some(field) => {
                describe(ui, field);
                ui.add(egui::Label::new(egui::RichText::new(short(&field.value)).monospace()).wrap());
            }
            None => {
                let help = if layout.fields.is_empty() {
                    "Studio does not know the fields of this file."
                } else if state.selected.is_some() {
                    "Studio does not know what this byte is."
                } else {
                    "Click a byte or a field to read its whole value."
                };
                ui.label(widget::hint(help));
            }
        }
    });

    let font = TextStyle::Monospace.resolve(ui.style());
    let height = ui.text_style_height(&TextStyle::Monospace) + 2.0;
    // Measured on a long line: the place of each glyph is rounded to the pixels.
    let char_width = ui.fonts(|f| f.layout_no_wrap("0".repeat(100), font.clone(), color::text()).size().x) / 100.0;
    let width = char_width * (text_column(WIDTH) as f32 + 1.0);
    let active = widget::is_active(ui, id) && widget::page_has_focus(ui);
    if active {
        let keys = [(egui::Key::ArrowLeft, -1), (egui::Key::ArrowRight, 1), (egui::Key::ArrowUp, -(WIDTH as isize)), (egui::Key::ArrowDown, WIDTH as isize)];
        for (key, step) in keys {
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key)) {
                state.move_by(step, bytes.len());
            }
        }
    }
    // The bytes take at most half of the room when there are fields: the list of the fields is below them.
    let room = ui.available_height();
    let hex_height = if layout.fields.is_empty() { room } else { (line_count(bytes) as f32 * (height + 2.0) + 12.0).min((room * 0.5).max(100.0)) };
    let mut area = egui::ScrollArea::both().id_salt("archive_hex_scroll").auto_shrink([false, false]).max_height(hex_height);
    if let Some(row) = state.scroll_to.take() {
        area = area.vertical_scroll_offset(row.saturating_sub(3) as f32 * (height + 2.0));
    }
    let mut view = ui.available_rect_before_wrap();
    view.set_height(hex_height);
    widget::register_focusable(ui, id, view);
    area.show_rows(ui, height, line_count(bytes), |ui, rows| {
        ui.spacing_mut().item_spacing.y = 2.0;
        state.visible = rows.start..rows.start + (view.height() / (height + 2.0)) as usize;
        for row in rows {
            let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());
            let x = |column: usize| rect.left() + column as f32 * char_width;
            let start = row * WIDTH;
            let end = (start + WIDTH).min(bytes.len());
            // The colors of the fields of the line: one block for the bytes of a field, in the digits and in the text.
            let mut byte = start;
            while byte < end {
                let Some(index) = layout.field_at(byte) else {
                    byte += 1;
                    continue;
                };
                let last = layout.fields[index].end.min(end) - 1;
                let fill = field_color(index, shown == Some(index));
                for (from, to) in [(x(hex_column(byte - start)) - 2.0, x(hex_column(last - start) + 2) + 2.0), (x(text_column(byte - start)), x(text_column(last - start) + 1))] {
                    ui.painter().rect_filled(egui::Rect::from_min_max(egui::pos2(from, rect.top()), egui::pos2(to, rect.bottom())), 3.0, fill);
                }
                byte = last + 1;
            }
            if let Some(chosen) = state.selected.filter(|b| (start..end).contains(b)) {
                let place = chosen - start;
                let cell = egui::Rect::from_min_max(egui::pos2(x(hex_column(place)) - 2.0, rect.top()), egui::pos2(x(hex_column(place) + 2) + 2.0, rect.bottom()));
                ui.painter().rect_stroke(cell, 3.0, egui::Stroke::new(2.0_f32, color::ACCENT));
            }
            ui.painter().text(rect.left_center(), egui::Align2::LEFT_CENTER, line(bytes, row), font.clone(), color::text());
            let under = |pos: egui::Pos2| byte_of_column((pos.x - rect.left()) / char_width).map(|place| start + place).filter(|&b| b < end);
            if let Some(byte) = response.clicked().then(|| response.interact_pointer_pos()).flatten().and_then(under) {
                state.selected = Some(byte);
                widget::set_active_id(ui, id);
            }
        }
    });
    if !layout.fields.is_empty() {
        list(ui, layout, state);
    }
}

/// Every field of the file with its value, one on each line. A click chooses the field in the bytes.
fn list(ui: &mut egui::Ui, layout: &Layout, state: &mut State) {
    ui.separator();
    ui.label(widget::title(&format!("Fields ({})", layout.fields.len())));
    let height = ui.text_style_height(&TextStyle::Body) + 6.0;
    let step = height + ui.spacing().item_spacing.y;
    let chosen = state.selected.and_then(|byte| layout.field_at(byte));
    let mut area = egui::ScrollArea::vertical().id_salt("archive_field_list").auto_shrink([false, false]);
    if state.listed != state.selected {
        state.listed = state.selected;
        if let Some(index) = chosen {
            area = area.vertical_scroll_offset(index.saturating_sub(2) as f32 * step);
        }
    }
    area.show_rows(ui, height, layout.fields.len(), |ui, rows| {
        for index in rows {
            let field = &layout.fields[index];
            let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), height), egui::Sense::click());
            if chosen == Some(index) {
                ui.painter().rect_filled(rect, 4.0, color::accent_soft());
            }
            let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
            painter.rect_filled(egui::Rect::from_center_size(egui::pos2(rect.left() + 10.0, rect.center().y), egui::Vec2::splat(10.0)), 2.0, field_color(index, false));
            let mut left = rect.left() + 22.0;
            let font = TextStyle::Monospace.resolve(ui.style());
            left = painter.text(egui::pos2(left, rect.center().y), egui::Align2::LEFT_CENTER, format!("{:06x}", field.start), font, color::muted()).right() + 10.0;
            let font = TextStyle::Body.resolve(ui.style());
            left = painter.text(egui::pos2(left, rect.center().y), egui::Align2::LEFT_CENTER, &field.name, font.clone(), color::muted()).right() + 12.0;
            if let Some([r, g, b]) = field.swatch {
                painter.rect_filled(egui::Rect::from_center_size(egui::pos2(left + 6.0, rect.center().y), egui::Vec2::splat(12.0)), 2.0, egui::Color32::from_rgb(r, g, b));
                left += 18.0;
            }
            painter.text(egui::pos2(left, rect.center().y), egui::Align2::LEFT_CENTER, short(&field.value), font, color::text());
            if response.clicked() {
                state.selected = Some(field.start);
                state.listed = state.selected;
                state.scroll_to = Some(field.start / WIDTH);
                widget::set_active_id(ui, egui::Id::new("archive_hex"));
            }
        }
    });
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn a_full_line_has_the_offset_the_bytes_and_the_text() {
        let bytes: Vec<u8> = (0x41..0x51).collect();
        let text = line(&bytes, 0);
        assert!(text.starts_with("00000000  41 42 43 44 45 46 47 48  49 4a"));
        assert!(text.ends_with("ABCDEFGHIJKLMNOP"));
    }

    #[test]
    fn a_short_last_line_is_padded_and_the_unprintable_bytes_are_dots() {
        let bytes = [0x00, 0x41, 0xff];
        let text = line(&bytes, 0);
        assert!(text.starts_with("00000000  00 41 ff "));
        assert!(text.ends_with(".A."));
        assert_eq!(line_count(&bytes), 1);
        assert_eq!(line_count(&[0u8; 17]), 2);
        assert_eq!(line_count(&[]), 0);
    }

    #[test]
    fn a_column_gives_its_byte() {
        let text = line(&(0x41..0x51).collect::<Vec<u8>>(), 0);
        for place in 0..WIDTH {
            assert_eq!(&text[hex_column(place)..hex_column(place) + 2], format!("{:02x}", 0x41 + place));
            assert_eq!(text.as_bytes()[text_column(place)], 0x41 + place as u8);
            assert_eq!(byte_of_column(hex_column(place) as f32 + 1.5), Some(place));
            assert_eq!(byte_of_column(text_column(place) as f32 + 0.5), Some(place));
        }
        assert_eq!(byte_of_column(3.0), None);
    }

    #[test]
    fn the_arrows_move_the_chosen_byte() {
        let bytes = [0u8; 40];
        let ctx = egui::Context::default();
        let mut state = State::default();
        let layout = Layout::default();
        use egui::Key::{ArrowDown, ArrowRight, ArrowUp};
        for key in [None, None, Some(ArrowRight), Some(ArrowRight), Some(ArrowDown), Some(ArrowDown), Some(ArrowDown), Some(ArrowUp), None] {
            let mut input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 600.0))), ..Default::default() };
            input.events.extend(key.map(|key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }));
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    widget::set_page_focus(ctx, true);
                    widget::update_navigation(ui);
                    show(ui, &bytes, &layout, &mut state);
                });
            });
        }
        // The first arrow chooses the byte 0; down stops at the last byte.
        assert_eq!(state.selected, Some(23));
    }

    #[test]
    fn the_offset_follows_the_row() {
        let bytes = [0u8; 40];
        assert!(line(&bytes, 2).starts_with("00000020  "));
    }
}
