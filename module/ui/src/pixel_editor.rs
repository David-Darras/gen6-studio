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

//! A small editor for the pixels of an icon: draw, erase, fill, pick a color. It works in RGBA5551 (the format of the icons of the
//! game): five bits for each color, and a pixel is clear or solid.
//!
//! A page opens the editor with [`PixelEditor::new`] from the pixels of an icon, shows it at each frame with [`PixelEditor::show`],
//! and takes the result: [`Outcome::Apply`] gives the new pixels (RGBA, 8 bits for each channel, already rounded to five bits).
//!
//! The keys do everything the pointer does. Arrows move the cursor, Space uses the tool at the cursor, D / E / F / P choose the tool
//! (draw, erase, fill, pick), R / G / B give more of a color (with Shift, less), comma and period go through the colors of the picture,
//! U and Y undo and redo, Enter keeps the picture and Escape closes the editor.

use crate::theme::color;
use eframe::egui;

/// The colors that the editor offers at once (eight bits for each channel; the editor keeps five).
const BASIC_COLOURS: [[u8; 3]; 16] = [
    [0, 0, 0],
    [88, 88, 88],
    [168, 168, 168],
    [255, 255, 255],
    [216, 40, 40],
    [248, 144, 40],
    [248, 216, 48],
    [152, 208, 56],
    [48, 160, 72],
    [56, 184, 176],
    [64, 152, 232],
    [56, 72, 200],
    [136, 72, 200],
    [232, 96, 176],
    [136, 88, 48],
    [248, 200, 160],
];

/// What the pointer or the keys do on a pixel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Draw,
    Erase,
    Fill,
    Pick,
}

impl Tool {
    const ALL: [(Tool, &'static str, &'static str, egui::Key); 4] = [
        (Tool::Draw, "Draw", "Puts the color on a pixel. Keep the button down to draw a line. Key: D", egui::Key::D),
        (Tool::Erase, "Erase", "Makes a pixel clear. Key: E", egui::Key::E),
        (Tool::Fill, "Fill", "Gives the color to the pixels of the same color that touch the one you click. Key: F", egui::Key::F),
        (Tool::Pick, "Pick", "Takes the color of a pixel. Key: P", egui::Key::P),
    ];
}

/// What the editor tells the page after a frame.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The editor is open.
    Open,
    /// The user keeps the picture: RGBA pixels.
    Apply(Vec<u8>),
    /// The user closed the editor.
    Cancel,
}

/// The editor of one picture.
pub struct PixelEditor {
    title: String,
    width: usize,
    height: usize,
    /// RGBA, with the five-bit colors spread over eight bits. A clear pixel is `[0, 0, 0, 0]`.
    pixels: Vec<u8>,
    start: Vec<u8>,
    tool: Tool,
    /// The color of the brush, five bits for each channel.
    colour: [u8; 3],
    /// The same color as the picker shows it: the hue, the saturation and the value, each from 0 to 1.
    hsv: [f32; 3],
    cursor: (usize, usize),
    undo: Vec<Vec<u8>>,
    redo: Vec<Vec<u8>>,
    /// True while a stroke is on: the pixels that the pointer crosses get the color, and the stroke is one step of undo.
    stroking: bool,
}

/// The color of the picker as five bits for each channel.
fn hsv_to_rgb(hsv: [f32; 3]) -> [u8; 3] {
    let [h, s, v] = hsv;
    let sector = (h.rem_euclid(1.0) * 6.0).min(5.999);
    let (i, f) = (sector.floor() as i32, sector.fract());
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    let (r, g, b) = match i {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    [r, g, b].map(|channel| (channel * 31.0).round().clamp(0.0, 31.0) as u8)
}

/// The place of a color of five bits in the picker. A grey keeps the hue that it is given.
fn rgb_to_hsv(colour: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = colour.map(|channel| f32::from(channel) / 31.0);
    let (high, low) = (r.max(g).max(b), r.min(g).min(b));
    let delta = high - low;
    let hue = if delta == 0.0 {
        0.0
    } else if high == r {
        ((g - b) / delta).rem_euclid(6.0) / 6.0
    } else if high == g {
        ((b - r) / delta + 2.0) / 6.0
    } else {
        ((r - g) / delta + 4.0) / 6.0
    };
    [hue, if high == 0.0 { 0.0 } else { delta / high }, high]
}

fn five(value: u8) -> u8 {
    value >> 3
}

fn spread(value: u8) -> u8 {
    (value << 3) | (value >> 2)
}

impl PixelEditor {
    /// An editor for a picture of `width` × `height` pixels of RGBA. The colors are rounded to five bits, and a pixel is clear when its
    /// alpha is under 128, like the file of the game does.
    pub fn new(title: &str, width: usize, height: usize, rgba: &[u8]) -> PixelEditor {
        let mut pixels = vec![0u8; width * height * 4];
        for (place, pixel) in pixels.chunks_exact_mut(4).enumerate() {
            let from = rgba.get(place * 4..place * 4 + 4).unwrap_or(&[0, 0, 0, 0]);
            if from[3] >= 128 {
                pixel.copy_from_slice(&[spread(five(from[0])), spread(five(from[1])), spread(five(from[2])), 255]);
            }
        }
        let colour = pixels.chunks_exact(4).find(|p| p[3] != 0).map_or([31, 0, 0], |p| [five(p[0]), five(p[1]), five(p[2])]);
        PixelEditor { title: title.to_string(), width, height, start: pixels.clone(), pixels, tool: Tool::Draw, colour, hsv: rgb_to_hsv(colour), cursor: (0, 0), undo: Vec::new(), redo: Vec::new(), stroking: false }
    }

    /// The pixels now: RGBA.
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    pub fn tool(&self) -> Tool {
        self.tool
    }

    pub fn colour(&self) -> [u8; 3] {
        self.colour
    }

    pub fn cursor(&self) -> (usize, usize) {
        self.cursor
    }

    /// Gives the brush a color, and the picker follows it.
    fn use_colour(&mut self, colour: [u8; 3]) {
        if colour != self.colour {
            self.colour = colour;
            self.hsv = rgb_to_hsv(colour);
        }
    }

    /// Makes every pixel clear. One step of undo.
    pub fn clear_all(&mut self) {
        if self.pixels.iter().any(|&value| value != 0) {
            self.remember();
            self.pixels.fill(0);
        }
    }

    fn brush(&self) -> [u8; 4] {
        [spread(self.colour[0]), spread(self.colour[1]), spread(self.colour[2]), 255]
    }

    fn at(&self, x: usize, y: usize) -> [u8; 4] {
        let start = (y * self.width + x) * 4;
        [self.pixels[start], self.pixels[start + 1], self.pixels[start + 2], self.pixels[start + 3]]
    }

    fn set(&mut self, x: usize, y: usize, value: [u8; 4]) {
        let start = (y * self.width + x) * 4;
        self.pixels[start..start + 4].copy_from_slice(&value);
    }

    /// Keeps the picture for an undo, before a change.
    fn remember(&mut self) {
        self.undo.push(self.pixels.clone());
        self.redo.clear();
    }

    pub fn undo(&mut self) {
        if let Some(before) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.pixels, before));
        }
    }

    pub fn redo(&mut self) {
        if let Some(after) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.pixels, after));
        }
    }

    /// Uses the tool on a pixel. A stroke of the pencil or of the eraser is one step of undo: `new_step` is true for its first pixel.
    pub fn apply_tool(&mut self, x: usize, y: usize, new_step: bool) {
        if x >= self.width || y >= self.height {
            return;
        }
        match self.tool {
            Tool::Draw | Tool::Erase => {
                let value = if self.tool == Tool::Draw { self.brush() } else { [0, 0, 0, 0] };
                if self.at(x, y) == value {
                    return;
                }
                if new_step {
                    self.remember();
                }
                self.set(x, y, value);
            }
            Tool::Fill => {
                let (old, new) = (self.at(x, y), self.brush());
                if old == new {
                    return;
                }
                self.remember();
                let mut waiting = vec![(x, y)];
                while let Some((x, y)) = waiting.pop() {
                    if self.at(x, y) != old {
                        continue;
                    }
                    self.set(x, y, new);
                    if x > 0 {
                        waiting.push((x - 1, y));
                    }
                    if y > 0 {
                        waiting.push((x, y - 1));
                    }
                    if x + 1 < self.width {
                        waiting.push((x + 1, y));
                    }
                    if y + 1 < self.height {
                        waiting.push((x, y + 1));
                    }
                }
            }
            Tool::Pick => {
                let pixel = self.at(x, y);
                if pixel[3] == 0 {
                    self.tool = Tool::Erase;
                } else {
                    self.use_colour([five(pixel[0]), five(pixel[1]), five(pixel[2])]);
                    self.tool = Tool::Draw;
                }
            }
        }
    }

    /// The colors of the picture, the most used first (at most 32).
    fn palette(&self) -> Vec<[u8; 3]> {
        let mut counts: Vec<([u8; 3], usize)> = Vec::new();
        for pixel in self.pixels.chunks_exact(4).filter(|p| p[3] != 0) {
            let colour = [five(pixel[0]), five(pixel[1]), five(pixel[2])];
            match counts.iter_mut().find(|(known, _)| *known == colour) {
                Some((_, count)) => *count += 1,
                None => counts.push((colour, 1)),
            }
        }
        counts.sort_by_key(|&(_, count)| std::cmp::Reverse(count));
        counts.into_iter().take(32).map(|(colour, _)| colour).collect()
    }

    /// Goes to the next or to the previous color of the picture.
    fn step_palette(&mut self, forward: bool) {
        let palette = self.palette();
        if palette.is_empty() {
            return;
        }
        let at = palette.iter().position(|&c| c == self.colour);
        let to = match (at, forward) {
            (Some(at), true) => (at + 1) % palette.len(),
            (Some(at), false) => (at + palette.len() - 1) % palette.len(),
            (None, true) => 0,
            (None, false) => palette.len() - 1,
        };
        self.use_colour(palette[to]);
        if self.tool != Tool::Fill {
            self.tool = Tool::Draw;
        }
    }

    /// The keys. Gives true for Enter (keep the picture) and false for Escape (close), nothing otherwise.
    fn keys(&mut self, ctx: &egui::Context) -> Option<bool> {
        let none = egui::Modifiers::NONE;
        let (mut moved, mut act) = ((0isize, 0isize), false);
        let mut answer = None;
        ctx.input_mut(|input| {
            for (key, dx, dy) in [(egui::Key::ArrowLeft, -1, 0), (egui::Key::ArrowRight, 1, 0), (egui::Key::ArrowUp, 0, -1), (egui::Key::ArrowDown, 0, 1)] {
                if input.consume_key(none, key) {
                    moved = (moved.0 + dx, moved.1 + dy);
                }
            }
            act = input.consume_key(none, egui::Key::Space);
            for (tool, _, _, key) in Tool::ALL {
                if input.consume_key(none, key) {
                    self.tool = tool;
                }
            }
            for (channel, key) in [egui::Key::R, egui::Key::G, egui::Key::B].into_iter().enumerate() {
                // With Shift first: a plain test could take the key of both.
                let mut colour = self.colour;
                if input.consume_key(egui::Modifiers::SHIFT, key) {
                    colour[channel] = colour[channel].saturating_sub(1);
                } else if input.consume_key(none, key) {
                    colour[channel] = (colour[channel] + 1).min(31);
                }
                self.use_colour(colour);
            }
            if input.consume_key(none, egui::Key::Comma) {
                self.step_palette(false);
            }
            if input.consume_key(none, egui::Key::Period) {
                self.step_palette(true);
            }
            if input.consume_key(egui::Modifiers::COMMAND, egui::Key::Z) || input.consume_key(none, egui::Key::U) {
                self.undo();
            }
            if input.consume_key(egui::Modifiers::COMMAND, egui::Key::Y) || input.consume_key(none, egui::Key::Y) {
                self.redo();
            }
            if input.consume_key(none, egui::Key::Delete) {
                self.clear_all();
            }
            if input.consume_key(none, egui::Key::Enter) {
                answer = Some(true);
            }
            if input.consume_key(none, egui::Key::Escape) {
                answer = Some(false);
            }
        });
        if moved != (0, 0) {
            let x = (self.cursor.0 as isize + moved.0).clamp(0, self.width as isize - 1) as usize;
            let y = (self.cursor.1 as isize + moved.1).clamp(0, self.height as isize - 1) as usize;
            self.cursor = (x, y);
        }
        if act {
            self.apply_tool(self.cursor.0, self.cursor.1, true);
        }
        answer
    }

    /// Draws the picture, and uses the pointer on it.
    fn canvas(&mut self, ui: &mut egui::Ui) {
        let cell = ((380 / self.width.max(1)).min(300 / self.height.max(1)) as f32).clamp(4.0, 24.0);
        let size = egui::vec2(self.width as f32 * cell, self.height as f32 * cell);
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        // The clear pixels show a chessboard.
        for y in 0..self.height {
            for x in 0..self.width {
                let corner = rect.min + egui::vec2(x as f32 * cell, y as f32 * cell);
                let place = egui::Rect::from_min_size(corner, egui::vec2(cell, cell));
                let pixel = self.at(x, y);
                let chess = if (x + y) % 2 == 0 { egui::Color32::from_gray(224) } else { egui::Color32::from_gray(246) };
                painter.rect_filled(place, 0.0, chess);
                if pixel[3] != 0 {
                    painter.rect_filled(place, 0.0, egui::Color32::from_rgb(pixel[0], pixel[1], pixel[2]));
                }
            }
        }
        let line = egui::Stroke::new(0.5_f32, egui::Color32::from_black_alpha(40));
        for x in 0..=self.width {
            let at = rect.min.x + x as f32 * cell;
            painter.line_segment([egui::pos2(at, rect.min.y), egui::pos2(at, rect.max.y)], line);
        }
        for y in 0..=self.height {
            let at = rect.min.y + y as f32 * cell;
            painter.line_segment([egui::pos2(rect.min.x, at), egui::pos2(rect.max.x, at)], line);
        }
        let cursor = egui::Rect::from_min_size(rect.min + egui::vec2(self.cursor.0 as f32 * cell, self.cursor.1 as f32 * cell), egui::vec2(cell, cell));
        painter.rect_stroke(cursor, 0.0, egui::Stroke::new(2.0_f32, color::ACCENT));
        let cell_at = |position: egui::Pos2| {
            let relative = position - rect.min;
            let (x, y) = ((relative.x / cell).floor(), (relative.y / cell).floor());
            (x >= 0.0 && y >= 0.0 && (x as usize) < self.width && (y as usize) < self.height).then_some((x as usize, y as usize))
        };
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        let pointer = response.interact_pointer_pos().and_then(cell_at);
        if let Some((x, y)) = pointer {
            let line_tool = matches!(self.tool, Tool::Draw | Tool::Erase);
            if response.drag_started() || response.clicked() && !self.stroking {
                self.cursor = (x, y);
                self.apply_tool(x, y, true);
                self.stroking = line_tool && response.drag_started();
            } else if response.dragged() && self.stroking {
                self.cursor = (x, y);
                self.apply_tool(x, y, false);
            }
        }
        if !response.dragged() {
            self.stroking = false;
        }
    }

    fn swatch(ui: &mut egui::Ui, colour: [u8; 3], size: f32) -> egui::Response {
        let (rect, response) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click());
        ui.painter().rect_filled(rect, 3.0, egui::Color32::from_rgb(spread(colour[0]), spread(colour[1]), spread(colour[2])));
        ui.painter().rect_stroke(rect, 3.0, egui::Stroke::new(1.0_f32, color::border()));
        response
    }

    /// The picker: a square (saturation to the right, value up) and a bar for the hue. A click or a drag gives the brush a color.
    fn picker(&mut self, ui: &mut egui::Ui) {
        const SQUARE: egui::Vec2 = egui::vec2(180.0, 120.0);
        const STEPS: (usize, usize) = (36, 24);
        let (square, response) = ui.allocate_exact_size(SQUARE, egui::Sense::click_and_drag());
        let painter = ui.painter_at(square);
        let hue = self.hsv[0];
        let cell = egui::vec2(SQUARE.x / STEPS.0 as f32, SQUARE.y / STEPS.1 as f32);
        for column in 0..STEPS.0 {
            for row in 0..STEPS.1 {
                let (s, v) = ((column as f32 + 0.5) / STEPS.0 as f32, 1.0 - (row as f32 + 0.5) / STEPS.1 as f32);
                let shown = hsv_to_rgb([hue, s, v]);
                let place = egui::Rect::from_min_size(square.min + egui::vec2(column as f32 * cell.x, row as f32 * cell.y), cell + egui::vec2(0.5, 0.5));
                painter.rect_filled(place, 0.0, egui::Color32::from_rgb(spread(shown[0]), spread(shown[1]), spread(shown[2])));
            }
        }
        if let (true, Some(at)) = (response.clicked() || response.dragged(), response.interact_pointer_pos()) {
            self.hsv[1] = ((at.x - square.min.x) / SQUARE.x).clamp(0.0, 1.0);
            self.hsv[2] = 1.0 - ((at.y - square.min.y) / SQUARE.y).clamp(0.0, 1.0);
            self.colour = hsv_to_rgb(self.hsv);
        }
        let mark = square.min + egui::vec2(self.hsv[1] * SQUARE.x, (1.0 - self.hsv[2]) * SQUARE.y);
        painter.circle_stroke(mark, 5.0, egui::Stroke::new(2.0_f32, egui::Color32::WHITE));
        painter.circle_stroke(mark, 6.5, egui::Stroke::new(1.0_f32, egui::Color32::BLACK));
        ui.add_space(4.0);
        let (bar, response) = ui.allocate_exact_size(egui::vec2(SQUARE.x, 16.0), egui::Sense::click_and_drag());
        let painter = ui.painter_at(bar);
        let parts = 48;
        for part in 0..parts {
            let shown = hsv_to_rgb([(part as f32 + 0.5) / parts as f32, 1.0, 1.0]);
            let place = egui::Rect::from_min_size(bar.min + egui::vec2(part as f32 * SQUARE.x / parts as f32, 0.0), egui::vec2(SQUARE.x / parts as f32 + 0.5, bar.height()));
            painter.rect_filled(place, 0.0, egui::Color32::from_rgb(spread(shown[0]), spread(shown[1]), spread(shown[2])));
        }
        if let (true, Some(at)) = (response.clicked() || response.dragged(), response.interact_pointer_pos()) {
            self.hsv[0] = ((at.x - bar.min.x) / SQUARE.x).clamp(0.0, 0.999);
            self.colour = hsv_to_rgb(self.hsv);
        }
        let x = bar.min.x + self.hsv[0] * SQUARE.x;
        painter.rect_stroke(egui::Rect::from_min_max(egui::pos2(x - 2.0, bar.min.y - 1.0), egui::pos2(x + 2.0, bar.max.y + 1.0)), 2.0, egui::Stroke::new(2.0_f32, egui::Color32::WHITE));
        painter.rect_stroke(egui::Rect::from_min_max(egui::pos2(x - 3.0, bar.min.y - 2.0), egui::pos2(x + 3.0, bar.max.y + 2.0)), 2.0, egui::Stroke::new(1.0_f32, egui::Color32::BLACK));
    }

    /// Shows the editor in a window. Call it at the start of the frame of the page, before the widgets of the page: it takes the
    /// keys, and tells the page to leave them alone.
    pub fn show(&mut self, ctx: &egui::Context) -> Outcome {
        crate::widget::set_page_focus(ctx, false);
        crate::widget::claim_arrows(ctx);
        let mut outcome = match self.keys(ctx) {
            Some(true) => Outcome::Apply(self.pixels.clone()),
            Some(false) => Outcome::Cancel,
            None => Outcome::Open,
        };
        let mut open = true;
        let title = self.title.clone();
        egui::Window::new(title).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)).show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                self.canvas(ui);
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.set_width(210.0);
                    ui.horizontal_wrapped(|ui| {
                        for (tool, name, help, _) in Tool::ALL {
                            if ui.add(egui::Button::new(name).fill(if self.tool == tool { color::accent_soft() } else { color::surface_strong() })).on_hover_text(help).clicked() {
                                self.tool = tool;
                            }
                        }
                    });
                    ui.add_space(6.0);
                    self.picker(ui);
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let colour = self.colour;
                        Self::swatch(ui, colour, 30.0);
                        ui.label(widget_hint("The color that Draw and Fill use"));
                    });
                    ui.add_space(4.0);
                    ui.label(widget_hint("Basic colors"));
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(3.0, 3.0);
                        for base in BASIC_COLOURS {
                            let colour = base.map(|channel| channel >> 3);
                            if Self::swatch(ui, colour, 18.0).clicked() {
                                self.use_colour(colour);
                                if self.tool != Tool::Fill {
                                    self.tool = Tool::Draw;
                                }
                            }
                        }
                    });
                    ui.add_space(4.0);
                    ui.label(widget_hint("Colors of the picture"));
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(3.0, 3.0);
                        for colour in self.palette() {
                            if Self::swatch(ui, colour, 18.0).clicked() {
                                self.use_colour(colour);
                                if self.tool != Tool::Fill {
                                    self.tool = Tool::Draw;
                                }
                            }
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.add_enabled(!self.undo.is_empty(), egui::Button::new("Undo")).on_hover_text("Key: U").clicked() {
                            self.undo();
                        }
                        if ui.add_enabled(!self.redo.is_empty(), egui::Button::new("Redo")).on_hover_text("Key: Y").clicked() {
                            self.redo();
                        }
                        if ui.add_enabled(self.pixels.iter().any(|&value| value != 0), egui::Button::new("Clear all")).on_hover_text("Makes every pixel clear. Key: Delete. Undo brings the picture back.").clicked() {
                            self.clear_all();
                        }
                        if ui.add_enabled(self.pixels != self.start, egui::Button::new("Start again")).on_hover_text("Puts the picture back as it was when the editor opened.").clicked() {
                            self.remember();
                            self.pixels = self.start.clone();
                        }
                    });
                });
            });
            ui.add_space(6.0);
            ui.label(widget_hint("Arrows move, Space uses the tool, D E F P choose it, R G B change the color (Shift: less), comma and period go through the colors, Delete clears everything. Enter keeps the picture, Escape closes."));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(egui::RichText::new("Use this picture").color(color::WHITE)).fill(color::ACCENT)).clicked() {
                    outcome = Outcome::Apply(self.pixels.clone());
                }
                if ui.button("Cancel").clicked() {
                    outcome = Outcome::Cancel;
                }
            });
        });
        if !open {
            outcome = Outcome::Cancel;
        }
        outcome
    }
}

fn widget_hint(text: &str) -> egui::RichText {
    crate::widget::hint(text)
}

#[cfg(test)]
mod test {
    use super::*;

    fn picture() -> Vec<u8> {
        // 4 × 3: the left column is red, the rest is clear.
        let mut rgba = vec![0u8; 4 * 3 * 4];
        for y in 0..3 {
            rgba[y * 16..y * 16 + 4].copy_from_slice(&[255, 0, 0, 255]);
        }
        rgba
    }

    fn key(ctx: &egui::Context, editor: &mut PixelEditor, key: egui::Key, shift: bool) -> Outcome {
        let modifiers = if shift { egui::Modifiers::SHIFT } else { egui::Modifiers::NONE };
        let input = egui::RawInput { modifiers, events: vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }], ..Default::default() };
        let mut outcome = Outcome::Open;
        let _ = ctx.run(input, |ctx| outcome = editor.show(ctx));
        outcome
    }

    #[test]
    fn the_colours_are_rounded_to_five_bits() {
        let editor = PixelEditor::new("Test", 4, 3, &picture());
        assert_eq!(editor.pixels()[..4], [255, 0, 0, 255]);
        let mixed = PixelEditor::new("Test", 1, 1, &[100, 150, 200, 255]);
        // 100 >> 3 = 12, spread: 12 << 3 | 12 >> 2 = 99; 200 gives 206.
        assert_eq!(mixed.pixels(), &[99, 148, 206, 255]);
        // A pixel that is nearly clear is clear.
        assert_eq!(PixelEditor::new("Test", 1, 1, &[10, 20, 30, 100]).pixels(), &[0, 0, 0, 0]);
    }

    #[test]
    fn the_tools_draw_erase_fill_and_pick() {
        let mut editor = PixelEditor::new("Test", 4, 3, &picture());
        editor.colour = [0, 31, 0];
        editor.apply_tool(1, 1, true);
        assert_eq!(editor.at(1, 1), [0, 255, 0, 255]);
        editor.tool = Tool::Erase;
        editor.apply_tool(0, 0, true);
        assert_eq!(editor.at(0, 0), [0, 0, 0, 0]);
        // The fill goes through the clear pixels that touch: all but the red and the green pixels.
        editor.tool = Tool::Fill;
        editor.colour = [0, 0, 31];
        editor.apply_tool(3, 2, true);
        let blue = editor.pixels().chunks(4).filter(|p| p == &[0, 0, 255, 255]).count();
        assert_eq!(blue, 12 - 2 - 1);
        // Pick takes the color of a pixel and goes back to the pencil; on a clear pixel it takes the eraser.
        editor.tool = Tool::Pick;
        editor.apply_tool(1, 1, true);
        assert_eq!((editor.colour(), editor.tool()), ([0, 31, 0], Tool::Draw));
        editor.tool = Tool::Erase;
        editor.apply_tool(0, 0, true);
        editor.tool = Tool::Pick;
        editor.apply_tool(0, 0, true);
        assert_eq!(editor.tool(), Tool::Erase);
    }

    #[test]
    fn a_stroke_is_one_step_of_undo() {
        let mut editor = PixelEditor::new("Test", 4, 3, &picture());
        editor.colour = [0, 31, 0];
        editor.apply_tool(1, 0, true);
        editor.apply_tool(2, 0, false);
        editor.apply_tool(3, 0, false);
        assert_eq!(editor.undo.len(), 1);
        editor.undo();
        assert_eq!(editor.pixels(), PixelEditor::new("Test", 4, 3, &picture()).pixels());
        editor.redo();
        assert_eq!(editor.at(3, 0), [0, 255, 0, 255]);
    }

    #[test]
    fn the_keys_do_everything() {
        let ctx = egui::Context::default();
        let mut editor = PixelEditor::new("Test", 4, 3, &picture());
        assert_eq!(key(&ctx, &mut editor, egui::Key::ArrowRight, false), Outcome::Open);
        key(&ctx, &mut editor, egui::Key::ArrowDown, false);
        assert_eq!(editor.cursor(), (1, 1));
        // The color: more green, then a pixel.
        key(&ctx, &mut editor, egui::Key::G, false);
        assert_eq!(editor.colour(), [31, 1, 0]);
        key(&ctx, &mut editor, egui::Key::G, true);
        assert_eq!(editor.colour(), [31, 0, 0]);
        key(&ctx, &mut editor, egui::Key::B, false);
        key(&ctx, &mut editor, egui::Key::Space, false);
        assert_eq!(editor.at(1, 1), [255, 0, 8, 255]);
        key(&ctx, &mut editor, egui::Key::E, false);
        key(&ctx, &mut editor, egui::Key::Space, false);
        assert_eq!(editor.at(1, 1), [0, 0, 0, 0]);
        key(&ctx, &mut editor, egui::Key::U, false);
        assert_eq!(editor.at(1, 1), [255, 0, 8, 255]);
        key(&ctx, &mut editor, egui::Key::F, false);
        key(&ctx, &mut editor, egui::Key::ArrowRight, false);
        key(&ctx, &mut editor, egui::Key::Space, false);
        assert_eq!(editor.at(3, 2), [255, 0, 8, 255]);
        // Enter keeps the picture, Escape closes.
        assert!(matches!(key(&ctx, &mut editor, egui::Key::Enter, false), Outcome::Apply(pixels) if pixels.len() == 48));
        assert_eq!(key(&ctx, &mut editor, egui::Key::Escape, false), Outcome::Cancel);
    }
    #[test]
    fn the_picker_and_the_colour_agree() {
        // Every color of five bits goes to the picker and comes back the same.
        for r in (0..32).step_by(3) {
            for g in (0..32).step_by(3) {
                for b in (0..32).step_by(3) {
                    assert_eq!(hsv_to_rgb(rgb_to_hsv([r, g, b])), [r, g, b]);
                }
            }
        }
        let mut editor = PixelEditor::new("Test", 4, 3, &picture());
        editor.use_colour([0, 31, 0]);
        assert!((editor.hsv[0] - 1.0 / 3.0).abs() < 0.01 && editor.hsv[1] == 1.0 && editor.hsv[2] == 1.0);
    }

    #[test]
    fn clear_all_is_one_step_of_undo() {
        let mut editor = PixelEditor::new("Test", 4, 3, &picture());
        editor.clear_all();
        assert!(editor.pixels().iter().all(|&value| value == 0));
        editor.undo();
        assert_eq!(editor.pixels(), PixelEditor::new("Test", 4, 3, &picture()).pixels());
        // The key Delete does the same.
        let ctx = egui::Context::default();
        key(&ctx, &mut editor, egui::Key::Delete, false);
        assert!(editor.pixels().iter().all(|&value| value == 0));
    }
}
