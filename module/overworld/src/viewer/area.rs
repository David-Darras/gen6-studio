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

//! The selection of tiles of the Free mode: a rectangle of the block that is copied with its ground, its kinds and its
//! objects, pasted elsewhere, turned or emptied.

use std::path::Path;

use eframe::egui;
use gen6_ui::widget;
use glam::{Vec3, Vec4};

use super::{chrome, draw, tile_under, Frame, Viewer, BLOCK_HALF, TILE, TILE_LIFT};
use crate::editor::Patch;
use crate::stamps;

/// What the panel or a key asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Command {
    Copy,
    Paste,
    Turn,
    Empty,
}

/// The selection and what was copied.
#[derive(Default)]
pub(super) struct Area {
    pub(super) on: bool,
    /// The first column and row of the rectangle, then its width and height, in tiles.
    pub(super) rect: Option<[usize; 4]>,
    /// The tile where the rectangle started.
    anchor: Option<(usize, usize)>,
    dragging: bool,
    patch: Option<Patch>,
    /// The names of the stamps, read when the panel is first shown.
    stamps: Option<Vec<String>>,
    name: String,
    /// The stamp whose "Delete" button was pressed once.
    deleting: Option<String>,
}

/// The rectangle that holds two tiles.
fn between(a: (usize, usize), b: (usize, usize)) -> [usize; 4] {
    [a.0.min(b.0), a.1.min(b.1), a.0.abs_diff(b.0) + 1, a.1.abs_diff(b.1) + 1]
}

/// The rectangle moved by some tiles, kept in the grid.
fn moved([column, row, width, height]: [usize; 4], (across, down): (isize, isize), grid: (usize, usize)) -> [usize; 4] {
    let at = |v: usize, by: isize, size: usize, end: usize| v.saturating_add_signed(by).min(end.saturating_sub(size));
    [at(column, across, width, grid.0), at(row, down, height, grid.1), width, height]
}

/// The rectangle made wider or higher by some tiles, kept in the grid.
fn resized([column, row, width, height]: [usize; 4], (across, down): (isize, isize), grid: (usize, usize)) -> [usize; 4] {
    let by = |size: usize, change: isize, start: usize, end: usize| size.saturating_add_signed(change).clamp(1, end - start);
    [column, row, by(width, across, column, grid.0), by(height, down, row, grid.1)]
}

impl Area {
    pub(super) fn ui(&mut self, ui: &mut egui::Ui, grid: (usize, usize), folder: &Path) -> Option<Command> {
        ui.label(chrome::section_title("Tiles"));
        widget::checkbox(ui, &mut self.on, "Select tiles").on_hover_text("Drag on the map to select a rectangle; Shift and a click make it larger. Arrows move it, Shift and arrows resize it.");
        if !self.on {
            return None;
        }
        let mut command = None;
        if let Some(rect) = &mut self.rect {
            let [column, row, width, height] = rect;
            egui::Grid::new("area_rect").num_columns(2).show(ui, |ui| {
                for (name, value, min, max) in [("Column", column, 0, grid.0 - 1), ("Row", row, 0, grid.1 - 1), ("Width", width, 1, grid.0), ("Height", height, 1, grid.1)] {
                    ui.label(name);
                    ui.push_id(name, |ui| widget::spin(ui, value, min as f64, max as f64));
                    ui.end_row();
                }
            });
            *rect = resized(moved(*rect, (0, 0), grid), (0, 0), grid);
        } else {
            ui.label(widget::hint("Drag on the map to select tiles."));
            if widget::button(ui, "Select the block") {
                self.rect = Some([0, 0, grid.0, grid.1]);
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(self.rect.is_some(), |ui| {
                if widget::button(ui, "Copy") {
                    command = Some(Command::Copy);
                }
                ui.add_enabled_ui(self.patch.is_some(), |ui| {
                    if widget::button(ui, "Paste here") {
                        command = Some(Command::Paste);
                    }
                });
                if widget::button_tip(ui, "Empty", "Removes the objects and the pieces that were put on these tiles") {
                    command = Some(Command::Empty);
                }
            });
            ui.add_enabled_ui(self.patch.is_some(), |ui| {
                if widget::button_tip(ui, "Turn the copy", "A quarter turn to the right, before it is pasted (R)") {
                    command = Some(Command::Turn);
                }
            });
        });
        match &self.patch {
            Some(patch) => ui.label(widget::hint(&format!("Copied: {} \u{d7} {} tiles, {} objects. The events are not copied.", patch.width, patch.height, patch.objects()))),
            None => ui.label(widget::hint("Nothing is copied.")),
        };
        self.stamps_ui(ui, folder);
        command
    }

    /// Keeps the copy under a name, and takes a kept one back as the copy.
    fn stamps_ui(&mut self, ui: &mut egui::Ui, folder: &Path) {
        let mut names = self.stamps.take().unwrap_or_else(|| stamps::list(folder));
        let mut message = None;
        if let Some(patch) = &self.patch {
            ui.horizontal(|ui| {
                let field = ui.add(egui::TextEdit::singleline(&mut self.name).hint_text("Name of the stamp").desired_width(180.0));
                widget::register_focusable(ui, field.id, field.rect);
                if widget::button_tip(ui, "Keep as stamp", "The stamp of the same name is replaced") {
                    match stamps::save(folder, &self.name, patch) {
                        Ok(_) => {
                            names = stamps::list(folder);
                            self.name.clear();
                        }
                        Err(error) => message = Some(error),
                    }
                }
            });
        }
        let mut removed = false;
        egui::ScrollArea::vertical().id_salt("stamps").max_height(130.0).show(ui, |ui| {
            for name in &names {
                ui.push_id(name, |ui| {
                    ui.horizontal(|ui| {
                        if widget::button_tip(ui, "Use", "This stamp becomes the copy") {
                            match stamps::load(folder, name) {
                                Ok(patch) => self.patch = Some(patch),
                                Err(error) => message = Some(error),
                            }
                        }
                        let asked = self.deleting.as_deref() == Some(name);
                        if widget::button(ui, if asked { "Delete it?" } else { "Delete" }) {
                            if asked {
                                match stamps::delete(folder, name) {
                                    Ok(()) => removed = true,
                                    Err(error) => message = Some(error),
                                }
                                self.deleting = None;
                            } else {
                                self.deleting = Some(name.clone());
                            }
                        }
                        ui.add(egui::Label::new(name).truncate());
                    });
                });
            }
        });
        if removed {
            names = stamps::list(folder);
        }
        self.stamps = Some(names);
        if let Some(message) = message {
            ui.colored_label(gen6_ui::theme::color::ROSE, message);
        }
    }

    /// The keys of the selection, when no field has the keyboard.
    fn keys(&mut self, input: &egui::InputState, grid: (usize, usize)) -> Option<Command> {
        let copy = input.events.iter().any(|e| matches!(e, egui::Event::Copy)) || (input.modifiers.command && input.key_pressed(egui::Key::C));
        let paste = input.events.iter().any(|e| matches!(e, egui::Event::Paste(_))) || (input.modifiers.command && input.key_pressed(egui::Key::V));
        if copy {
            return Some(Command::Copy);
        }
        if paste {
            return Some(Command::Paste);
        }
        if input.key_pressed(egui::Key::Delete) || input.key_pressed(egui::Key::Backspace) {
            return Some(Command::Empty);
        }
        if input.key_pressed(egui::Key::Escape) {
            self.rect = None;
        }
        if input.key_pressed(egui::Key::R) && !input.modifiers.command {
            return Some(Command::Turn);
        }
        for (key, by) in [(egui::Key::ArrowLeft, (-1, 0)), (egui::Key::ArrowRight, (1, 0)), (egui::Key::ArrowUp, (0, -1)), (egui::Key::ArrowDown, (0, 1))] {
            if input.key_pressed(key) && !input.modifiers.command {
                let rect = self.rect.unwrap_or([0, 0, 1, 1]);
                self.rect = Some(if input.modifiers.shift { resized(rect, by, grid) } else { moved(rect, by, grid) });
            }
        }
        None
    }

    /// A press or a drag on a tile of the map.
    fn point(&mut self, under: Option<(usize, usize)>, pressed: bool, down: bool, extend: bool) {
        if pressed && under.is_some() {
            self.dragging = true;
            if !extend || self.anchor.is_none() {
                self.anchor = under;
            }
        }
        if let (true, Some(anchor), Some(tile)) = (self.dragging, self.anchor, under) {
            self.rect = Some(between(anchor, tile));
        }
        if !down {
            self.dragging = false;
        }
    }
}

impl Viewer {
    /// The keys of the selection of tiles: true when it is on.
    pub(super) fn area_keys(&mut self, ctx: &egui::Context, frame: &Frame) -> bool {
        if !self.area.on {
            return false;
        }
        let grid = self.editor.grid();
        if let Some(command) = ctx.input(|i| self.area.keys(i, grid)) {
            self.area_command(command, frame);
        }
        true
    }

    pub(super) fn area_pointer(&mut self, pointer: draw::Pointer, extend: bool) {
        let grid = self.editor.grid();
        let under = pointer.ray.and_then(|(origin, direction)| {
            let heights = self.draw_heights();
            tile_under(grid, heights, origin, direction)
        });
        self.area.point(under, pointer.pressed, pointer.down, extend);
    }

    pub(super) fn area_command(&mut self, command: Command, frame: &Frame) {
        let at = self.area.rect;
        let result = match command {
            Command::Turn => match &self.area.patch {
                Some(patch) => {
                    let turned = patch.turned();
                    let size = format!("The copy is turned: {} \u{d7} {} tiles.", turned.width, turned.height);
                    self.area.patch = Some(turned);
                    Ok(size)
                }
                None => Err("Copy some tiles first.".to_string()),
            },
            Command::Copy => match at {
                Some([column, row, width, height]) => self.editor.copy_patch((column, row), (width, height)).map(|patch| {
                    let message = format!("{width} \u{d7} {height} tiles are copied, with {} objects.", patch.objects());
                    self.area.patch = Some(patch);
                    message
                }),
                None => Err("Select some tiles first.".to_string()),
            },
            Command::Paste => match (at, self.area.patch.clone()) {
                (Some([column, row, _, _]), Some(patch)) => self.editor.paste_patch(&patch, (column, row)).map(|left_out| {
                    let grid = self.editor.grid();
                    self.area.rect = Some([column, row, patch.width.min(grid.0 - column), patch.height.min(grid.1 - row)]);
                    match left_out {
                        0 => "Pasted. Ctrl+Z to go back.".to_string(),
                        n => format!("Pasted, but {n} things that this block cannot show stayed out. Ctrl+Z to go back."),
                    }
                }),
                (_, None) => Err("Copy some tiles first.".to_string()),
                (None, _) => Err("Select the tile where the copy goes.".to_string()),
            },
            Command::Empty => match at {
                Some([column, row, width, height]) => {
                    let cells = (row..row + height).flat_map(|r| (column..column + width).map(move |c| (c, r))).collect();
                    self.editor.erase_tiles(&cells).map(|n| format!("{n} things are removed. Ctrl+Z to go back."))
                }
                None => Err("Select some tiles first.".to_string()),
            },
        };
        self.status = result.unwrap_or_else(|message| message);
        if matches!(command, Command::Paste | Command::Empty) {
            self.selected.clear();
            self.refresh(frame);
        }
    }

    /// A square on each tile of the kind that the table of the "Ground type" tool shows.
    pub(super) fn kind_overlay(&mut self, painter: &egui::Painter, rect: egui::Rect) {
        let Some(kind) = self.shown_kind.filter(|_| self.ground_mode) else { return };
        let grid = self.editor.grid();
        let matrix = self.matrix;
        let painter = painter.with_clip_rect(rect);
        let cells: Vec<(usize, usize)> = self.editor.tiles.iter().enumerate().filter(|&(_, &k)| k == kind).map(|(i, _)| (i % grid.0, i / grid.0)).collect();
        let heights = self.draw_heights();
        for (column, row) in cells {
            let corners = [(column, row), (column + 1, row), (column + 1, row + 1), (column, row + 1)];
            let points: Vec<egui::Pos2> = corners
                .iter()
                .filter_map(|&(i, j)| {
                    let y = heights.get(j * (grid.0 + 1) + i).copied().unwrap_or(0.0) + TILE_LIFT;
                    let p = matrix * Vec4::from((Vec3::new(-BLOCK_HALF + TILE * i as f32, y, -BLOCK_HALF + TILE * j as f32), 1.0));
                    (p.w > 0.0).then(|| egui::pos2(rect.center().x + p.x / p.w * rect.width() / 2.0, rect.center().y - p.y / p.w * rect.height() / 2.0))
                })
                .collect();
            if points.len() == 4 {
                painter.add(egui::Shape::closed_line(points, egui::Stroke::new(2.0_f32, egui::Color32::from_rgb(255, 230, 60))));
            }
        }
    }

    /// The border of the selected rectangle, on the ground.
    pub(super) fn area_overlay(&mut self, painter: &egui::Painter, rect: egui::Rect) {
        let Some([column, row, width, height]) = self.area.rect.filter(|_| self.area.on) else { return };
        let grid = self.editor.grid();
        let matrix = self.matrix;
        let heights = self.draw_heights();
        let project = |i: usize, j: usize| {
            let y = heights.get(j.min(grid.1) * (grid.0 + 1) + i.min(grid.0)).copied().unwrap_or(0.0) + TILE_LIFT;
            let p = matrix * Vec4::from((Vec3::new(-BLOCK_HALF + TILE * i as f32, y, -BLOCK_HALF + TILE * j as f32), 1.0));
            (p.w > 0.0).then(|| egui::pos2(rect.center().x + p.x / p.w * rect.width() / 2.0, rect.center().y - p.y / p.w * rect.height() / 2.0))
        };
        let top = (column..=column + width).map(|i| (i, row));
        let right = (row..=row + height).map(|j| (column + width, j));
        let bottom = (column..=column + width).rev().map(|i| (i, row + height));
        let left = (row..=row + height).rev().map(|j| (column, j));
        let points: Vec<egui::Pos2> = top.chain(right).chain(bottom).chain(left).filter_map(|(i, j)| project(i, j)).collect();
        painter.with_clip_rect(rect).add(egui::Shape::line(points, egui::Stroke::new(2.5_f32, egui::Color32::from_rgb(80, 220, 255))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rectangle_is_made_moved_and_resized_in_the_grid() {
        assert_eq!(between((5, 7), (2, 9)), [2, 7, 4, 3]);
        assert_eq!(moved([38, 0, 4, 2], (1, -1), (40, 40)), [36, 0, 4, 2]);
        assert_eq!(resized([36, 0, 4, 1], (1, -1), (40, 40)), [36, 0, 4, 1]);
        let mut area = Area::default();
        area.point(Some((3, 3)), true, true, false);
        area.point(Some((5, 4)), false, true, false);
        area.point(None, false, false, false);
        assert_eq!(area.rect, Some([3, 3, 3, 2]));
        // Shift and a click: from the tile where it started.
        area.point(Some((1, 6)), true, true, true);
        assert_eq!(area.rect, Some([1, 3, 3, 4]));
    }

    /// The copy is kept as a stamp with the keys only.
    #[test]
    fn a_stamp_is_kept_with_the_keys() {
        let folder = std::env::temp_dir().join(format!("gen6_stamps_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let Ok(dir) = std::env::var("GEN6_DUMP") else { return };
        gen6_core::Dump::open(&dir).unwrap();
        let patch = crate::editor::Editor::new_from_game(&dir, 4).unwrap().copy_patch((10, 10), (2, 2)).unwrap();
        let mut area = Area { on: true, rect: Some([0, 0, 1, 1]), patch: Some(patch), name: "House".into(), ..Area::default() };
        let press = |ctx: &egui::Context, area: &mut Area, key: Option<(egui::Modifiers, egui::Key)>| {
            let mut input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(360.0, 700.0))), ..Default::default() };
            if let Some((modifiers, key)) = key {
                input.modifiers = modifiers;
                input.events.push(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers });
            }
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    widget::set_page_focus(ctx, true);
                    widget::update_navigation(ui);
                    area.ui(ui, (40, 40), &folder);
                });
            });
        };
        // A new page starts on the check box: down to each row in turn, then to its right end, until the button that keeps the
        // stamp is under the keys.
        for down in 5..14 {
            if !stamps::list(&folder).is_empty() {
                break;
            }
            let ctx = egui::Context::default();
            press(&ctx, &mut area, None);
            press(&ctx, &mut area, None);
            for (modifiers, key) in std::iter::repeat_n((egui::Modifiers::CTRL, egui::Key::ArrowDown), down).chain([(egui::Modifiers::CTRL, egui::Key::ArrowRight), (egui::Modifiers::NONE, egui::Key::Space)]) {
                press(&ctx, &mut area, Some((modifiers, key)));
                press(&ctx, &mut area, None);
            }
        }
        assert_eq!(stamps::list(&folder), ["House"]);
        assert_eq!(stamps::load(&folder, "House").unwrap().width, 2);
        let _ = std::fs::remove_dir_all(folder);
    }

    /// The panel is used with the keys only.
    #[test]
    fn the_tiles_are_selected_with_the_keys() {
        fn draw(ctx: &egui::Context, key: Option<(egui::Modifiers, egui::Key)>, area: &mut Area) -> Option<Command> {
            let mut input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(320.0, 600.0))), ..Default::default() };
            if let Some((modifiers, key)) = key {
                input.modifiers = modifiers;
                input.events.push(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers });
            }
            let mut command = None;
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    widget::set_page_focus(ctx, true);
                    widget::update_navigation(ui);
                    command = area.ui(ui, (40, 40), Path::new("no_such_folder")).or(command);
                });
            });
            command
        }
        use egui::Key::{ArrowDown, ArrowLeft, ArrowUp, Space};
        let (plain, ctrl) = (egui::Modifiers::NONE, egui::Modifiers::CTRL);
        let mut area = Area::default();
        let ctx = egui::Context::default();
        let press = |area: &mut Area, key| {
            let command = draw(&ctx, Some(key), area);
            draw(&ctx, None, area).or(command)
        };
        draw(&ctx, None, &mut area);
        draw(&ctx, None, &mut area);
        press(&mut area, (plain, Space));
        assert!(area.on, "the check box is the first widget");
        press(&mut area, (ctrl, ArrowDown));
        press(&mut area, (plain, Space));
        assert_eq!(area.rect, Some([0, 0, 40, 40]), "Select the block");
        // Back to the check box, then down to the width.
        press(&mut area, (ctrl, ArrowUp));
        for _ in 0..3 {
            press(&mut area, (ctrl, ArrowDown));
        }
        press(&mut area, (plain, ArrowDown));
        assert_eq!(area.rect, Some([0, 0, 39, 40]), "the width");
        for _ in 0..2 {
            press(&mut area, (ctrl, ArrowDown));
        }
        for _ in 0..3 {
            press(&mut area, (ctrl, ArrowLeft));
        }
        assert_eq!(press(&mut area, (plain, Space)), Some(Command::Copy));
    }
}
