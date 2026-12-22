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

//! The camera zones of the open map: their list and their settings in the panel, their rectangles on the map, and the view
//! from their camera.

use std::collections::HashMap;

use eframe::egui;
use gen6_ui::theme::color;
use gen6_ui::widget;
use glam::{Mat4, Vec3, Vec4};

use super::{chrome, Viewer, BLOCK_HALF, TILE, TILE_LIFT};
use crate::camera_zones::{self, Direction, View, Zone, NO_PRIORITY};
use crate::events::BLOCK_TILES;

/// The part of a tileset pack that holds the camera zones.
const PART: usize = 3;
const BLOCK: i32 = BLOCK_TILES as i32;

/// The zones of one tileset.
struct Set {
    zones: Vec<Zone>,
    /// The zones as they are in the files: the same list when there is nothing to write.
    written: Vec<Zone>,
}

/// The camera zones of the maps that were opened, and what the panel shows.
#[derive(Default)]
pub(super) struct Cameras {
    sets: HashMap<usize, Set>,
    /// The open map and its tileset (None when the zones cannot be read).
    open: Option<(usize, Option<usize>)>,
    pub(super) shown: bool,
    selected: Option<usize>,
    /// Where the player is in the selected zone for the preview, in percent.
    walk: u32,
    pub(super) preview: bool,
    /// The tileset and its zones before the change that goes on: what the undo puts back.
    before: Option<(usize, Vec<Zone>)>,
}

/// The part of a pack with the zones, and true when the pack was compressed.
fn read_zones(arc_dir: &str, sd_dir: &str, tileset: usize) -> Option<Vec<Zone>> {
    let (pack, _) = crate::data::tileset_pack_with_sd(arc_dir, sd_dir, tileset).ok()?;
    let (_, parts) = gen6_core::bundle::split(&pack).ok()?;
    parts.get(PART).map(|part| camera_zones::read(part))
}

fn write_zones(arc_dir: &str, sd_dir: &str, tileset: usize, zones: &[Zone]) -> Result<(), String> {
    let folder = crate::plugin_dir::maps(sd_dir, "area");
    let file = folder.join(format!("{tileset}.bin"));
    // The file of the SD card may have pictures that were added: only the part of the zones changes.
    let (pack, compressed) = match std::fs::read(&file) {
        Ok(bytes) if bytes.first() == Some(&0x11) => (gen6_core::lz::decompress(&bytes)?, true),
        Ok(bytes) if !bytes.is_empty() => (bytes, false),
        _ => crate::data::tileset_pack(arc_dir, tileset)?,
    };
    let made = gen6_core::bundle::replace_part(&pack, PART, &camera_zones::write(zones))?;
    let bytes = if compressed { gen6_core::lz::compress_lz11(&made) } else { made };
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    gen6_core::write_whole(&file, &bytes).map_err(|e| format!("{}: {e}", file.display()))?;
    crate::edit::write_index(&folder, tileset, bytes.len())
}

impl Cameras {
    /// Reads the zones of the tileset of a map when it is another map than before.
    pub(super) fn open_map(&mut self, arc_dir: &str, sd_dir: &str, map: usize) {
        if self.open.is_some_and(|(open, _)| open == map) {
            return;
        }
        let tileset = crate::events::map_tileset(arc_dir, map);
        if let Some(tileset) = tileset {
            if !self.sets.contains_key(&tileset) {
                if let Some(zones) = read_zones(arc_dir, sd_dir, tileset) {
                    self.sets.insert(tileset, Set { written: zones.clone(), zones });
                }
            }
        }
        self.open = Some((map, tileset.filter(|tileset| self.sets.contains_key(tileset))));
        (self.selected, self.preview, self.before) = (None, false, None);
    }

    /// Forgets the zones that have no change: a file was written by another part of the page.
    pub(super) fn forget_written(&mut self) {
        self.sets.retain(|_, set| set.zones != set.written);
        self.open = None;
    }

    fn tileset(&self) -> Option<usize> {
        self.open.and_then(|(_, tileset)| tileset)
    }

    fn zones(&self) -> &[Zone] {
        self.tileset().and_then(|tileset| self.sets.get(&tileset)).map_or(&[], |set| set.zones.as_slice())
    }

    pub(super) fn unsaved(&self) -> bool {
        self.sets.values().any(|set| set.zones != set.written)
    }

    pub(super) fn save(&mut self, arc_dir: &str, sd_dir: &str) -> Result<(), String> {
        for (&tileset, set) in &mut self.sets {
            if set.zones != set.written {
                write_zones(arc_dir, sd_dir, tileset, &set.zones)?;
                set.written = set.zones.clone();
            }
        }
        Ok(())
    }

    /// The change that just ended, as (tileset, zones before, zones after). A drag is one change.
    pub(super) fn take_change(&mut self, dragging: bool) -> Option<(usize, Vec<Zone>, Vec<Zone>)> {
        let tileset = self.tileset()?;
        let now = self.zones();
        match &self.before {
            Some((of, zones)) if *of == tileset && zones != now => {
                if dragging {
                    return None;
                }
                let change = (tileset, zones.clone(), now.to_vec());
                self.before = Some((tileset, change.2.clone()));
                Some(change)
            }
            Some((of, _)) if *of == tileset => None,
            _ => {
                self.before = Some((tileset, now.to_vec()));
                None
            }
        }
    }

    /// Puts back the zones of a tileset (undo and redo).
    pub(super) fn restore(&mut self, tileset: usize, zones: &[Zone]) {
        if let Some(set) = self.sets.get_mut(&tileset) {
            set.zones = zones.to_vec();
            self.selected = self.selected.filter(|&at| at < zones.len());
            self.before = None;
        }
    }

    /// The selected zone, the place of the player in it for the preview (column and row of the world, in tiles) and the
    /// camera at this place.
    fn preview_place(&self) -> Option<([f32; 2], View)> {
        let zone = self.zones().get(self.selected?)?;
        let [top, bottom, left, right] = zone.bounds().map(|v| v as f32);
        let along = self.walk as f32 / 100.0;
        let mut at = [(left + right + 1.0) / 2.0, (top + bottom + 1.0) / 2.0];
        match zone.direction() {
            Direction::Across => at[0] = left + (right + 1.0 - left) * along,
            Direction::Down => at[1] = top + (bottom + 1.0 - top) * along,
            _ => {}
        }
        Some((at, zone.view_at(along)))
    }

    /// The panel. `origin` is the tile of the world (column, row) of the block that is shown. Gives the zones as the game
    /// has them when the user asks for them.
    pub(super) fn ui(&mut self, ui: &mut egui::Ui, origin: (i32, i32), game: impl FnOnce(usize) -> Option<Vec<Zone>>) {
        ui.label(chrome::section_title("Camera zones"));
        widget::checkbox(ui, &mut self.shown, "Show on the map").on_hover_text("The rectangles of the world where the camera takes another view");
        let Some(tileset) = self.tileset() else {
            ui.label(widget::hint("This map has no camera zone to edit."));
            return;
        };
        let Some(set) = self.sets.get_mut(&tileset) else { return };
        self.selected = self.selected.filter(|&at| at < set.zones.len());
        ui.horizontal_wrapped(|ui| {
            if widget::button(ui, "New") {
                let (column, row) = (origin.0 + BLOCK / 2, origin.1 + BLOCK / 2);
                set.zones.push(Zone::new(&format!("zone_{}", set.zones.len() + 1), [row - 3, row + 2, column - 3, column + 2]));
                self.selected = Some(set.zones.len() - 1);
                self.shown = true;
            }
            ui.add_enabled_ui(self.selected.is_some(), |ui| {
                if widget::button(ui, "Duplicate") {
                    if let Some(at) = self.selected {
                        let copy = set.zones[at].clone();
                        set.zones.insert(at + 1, copy);
                        self.selected = Some(at + 1);
                    }
                }
                if widget::button(ui, "Delete") {
                    if let Some(at) = self.selected.take() {
                        set.zones.remove(at);
                        self.preview = false;
                    }
                }
            });
            if widget::button_response(ui, "As in the game", None).0.on_hover_text("Puts back all the zones of this set of pictures").clicked() {
                if let Some(zones) = game(tileset) {
                    set.zones = zones;
                    self.selected = None;
                    self.preview = false;
                }
            }
        });
        // After the buttons: they add and remove zones.
        let here: Vec<usize> = (0..set.zones.len()).filter(|&i| set.zones[i].touches(origin, BLOCK)).collect();
        if here.is_empty() {
            ui.label(widget::hint("No zone over this block."));
        }
        for &i in &here {
            let zone = &set.zones[i];
            let name = if zone.name().is_empty() { format!("zone {}", i + 1) } else { zone.name() };
            if widget::tab_button(ui, &format!("{}. {name}", i + 1), self.selected == Some(i), false).clicked() {
                self.selected = Some(i);
            }
        }
        let Some(zone) = self.selected.and_then(|at| set.zones.get_mut(at)) else { return };
        ui.add_space(6.0);
        let mut name = zone.name();
        ui.horizontal(|ui| {
            ui.label("Name");
            let response = ui.add(egui::TextEdit::singleline(&mut name).desired_width(140.0));
            widget::register_focusable(ui, response.id, response.rect);
            if response.changed() {
                zone.set_name(&name);
            }
        });
        let mut rect = zone.rect();
        egui::Grid::new("camera_rect").num_columns(2).show(ui, |ui| {
            for (value, (name, help)) in rect.iter_mut().zip([
                ("First row", "The north side, in tiles of the world"),
                ("Last row", "The south side, in tiles of the world"),
                ("First column", "The west side, in tiles of the world"),
                ("Last column", "The east side, in tiles of the world"),
            ]) {
                number(ui, name, help, value, 0.0, 65535.0);
            }
        });
        if rect != zone.rect() {
            zone.set_rect(rect);
        }
        let direction = zone.direction();
        ui.horizontal_wrapped(|ui| {
            ui.label("Camera").on_hover_text("Fixed, or one that changes while the player walks in the zone");
            for (value, name) in [(Direction::Fixed, "Fixed"), (Direction::Across, "West to east"), (Direction::Down, "North to south")] {
                if widget::tab_button(ui, name, direction == value, false).clicked() {
                    zone.set_direction(value);
                }
            }
        });
        if let Direction::Other(value) = direction {
            ui.label(widget::hint(&format!("This zone has the value {value}, whose effect is not known. It stays until you choose another one.")));
        }
        let mut frames = i32::from(zone.duration());
        let mut priority = i32::from(zone.priority());
        egui::Grid::new("camera_times").num_columns(2).show(ui, |ui| {
            number(ui, "Change (frames)", "The time that the camera takes to come. Not checked in the game.", &mut frames, 0.0, 255.0);
            number(ui, "Priority", &format!("{NO_PRIORITY}: none. Its effect is not checked in the game."), &mut priority, 0.0, 255.0);
        });
        (zone.set_duration(frames as u8), zone.set_priority(priority as u8));
        let mut check = zone.height().is_some();
        if widget::checkbox(ui, &mut check, "Only at one height").on_hover_text("The zone counts only when the player is at this height: for a bridge and the way under it").changed() {
            zone.set_height(check.then(|| zone.height().unwrap_or(0)));
        }
        if let Some(height) = zone.height() {
            let mut height = i32::from(height);
            egui::Grid::new("camera_height").num_columns(2).show(ui, |ui| number(ui, "Height", "The height of the ground: a tile is 18.", &mut height, -32768.0, 32767.0));
            zone.set_height(Some(height as i16));
        }
        if direction != Direction::Fixed {
            let mut usual = zone.start().is_none();
            if widget::checkbox(ui, &mut usual, "Start from the camera of the map").changed() {
                zone.set_start((!usual).then_some(&View::USUAL));
            }
            if let Some(mut view) = zone.start() {
                ui.label(widget::title("Camera at the start"));
                if view_ui(ui, "camera_start", &mut view) {
                    zone.set_start(Some(&view));
                }
            }
            let mut usual = zone.ends_normal();
            if widget::checkbox(ui, &mut usual, "End on the camera of the map").changed() {
                zone.set_ends_normal(usual);
            }
        }
        if direction == Direction::Fixed || !zone.ends_normal() {
            ui.label(widget::title(if direction == Direction::Fixed { "Camera" } else { "Camera at the end" }));
            let mut view = zone.end();
            if view_ui(ui, "camera_end", &mut view) {
                zone.set_end(&view);
            }
        }
        ui.add_space(6.0);
        widget::checkbox(ui, &mut self.preview, "Look from this camera").on_hover_text("Close to the game: the yellow mark is the player. Move the view to leave.");
        if direction != Direction::Fixed {
            egui::Grid::new("camera_walk").num_columns(2).show(ui, |ui| number(ui, "Walk (%)", "Where the player is in the zone", &mut self.walk, 0.0, 100.0));
        }
    }
}

/// One line of a number with its name.
fn number<T: egui::emath::Numeric>(ui: &mut egui::Ui, name: &str, help: &str, value: &mut T, min: f64, max: f64) {
    ui.label(name).on_hover_text(help);
    ui.push_id(name, |ui| widget::spin(ui, value, min, max));
    ui.end_row();
}

/// A decimal number of a camera.
fn decimal(ui: &mut egui::Ui, name: &str, help: &str, value: &mut f32, step: f32, range: std::ops::RangeInclusive<f32>) -> bool {
    ui.label(name).on_hover_text(help);
    let changed = ui.push_id(name, |ui| widget::decimal(ui, value, step, range).changed()).inner;
    ui.end_row();
    changed
}

fn view_ui(ui: &mut egui::Ui, id: &str, view: &mut View) -> bool {
    let mut changed = false;
    egui::Grid::new(id).num_columns(2).show(ui, |ui| {
        changed |= decimal(ui, "Angle down", "Degrees. Negative looks down on the player.", &mut view.tilt, 1.0, -89.0..=89.0);
        changed |= decimal(ui, "Turn", "Degrees around the player. 0 looks to the north.", &mut view.turn, 5.0, -180.0..=180.0);
        changed |= decimal(ui, "Distance", "From the player: a tile is 18.", &mut view.distance, 5.0, 10.0..=3000.0);
        changed |= decimal(ui, "Field of view", "Degrees.", &mut view.field, 1.0, 5.0..=120.0);
        changed |= decimal(ui, "Raise", "How much the eye is raised.", &mut view.raise, 1.0, -500.0..=500.0);
    });
    changed
}

/// The colour of a zone on the map.
fn tint(direction: Direction) -> egui::Color32 {
    match direction {
        Direction::Fixed => egui::Color32::from_rgb(70, 140, 255),
        Direction::Across => egui::Color32::from_rgb(255, 150, 40),
        Direction::Down => egui::Color32::from_rgb(60, 200, 110),
        Direction::Other(_) => egui::Color32::from_rgb(170, 170, 170),
    }
}

impl Viewer {
    /// The panel of the camera zones, for the block that is shown.
    pub(super) fn camera_list_ui(&mut self, ui: &mut egui::Ui) {
        let origin = self.first_tile();
        let arc_dir = self.arc_dir.clone();
        self.cameras.ui(ui, origin, |tileset| {
            let (pack, _) = crate::data::tileset_pack(&arc_dir, tileset).ok()?;
            gen6_core::bundle::split(&pack).ok()?.1.get(PART).map(|part| camera_zones::read(part))
        });
    }

    /// The tile of the world (column, row) of the first tile of the block that is shown.
    fn first_tile(&self) -> (i32, i32) {
        self.ev.at().map_or((0, 0), |at| ((at.column * BLOCK_TILES) as i32, (at.row * BLOCK_TILES) as i32))
    }

    /// The point of the block at a tile of the world (a column and a row, whole or not), on the ground.
    fn ground_point(heights: &[f32], grid: (usize, usize), origin: (i32, i32), at: [f32; 2]) -> Vec3 {
        let (x, z) = (at[0] - origin.0 as f32, at[1] - origin.1 as f32);
        let (column, row) = ((x.round().max(0.0) as usize).min(grid.0), (z.round().max(0.0) as usize).min(grid.1));
        let y = heights.get(row * (grid.0 + 1) + column).copied().unwrap_or(0.0);
        Vec3::new(-BLOCK_HALF + TILE * x, y, -BLOCK_HALF + TILE * z)
    }

    /// The matrix of the preview of the selected zone, when it is asked.
    pub(super) fn camera_preview_matrix(&mut self, rect: egui::Rect) -> Option<Mat4> {
        if !self.cameras.preview {
            return None;
        }
        let (at, view) = self.cameras.preview_place()?;
        let (grid, origin) = (self.editor.grid(), self.first_tile());
        let target = Self::ground_point(self.draw_heights(), grid, origin, at);
        let eye = Vec3::from(view.eye(target.into()));
        Some(Mat4::perspective_rh(view.field.to_radians(), rect.width() / rect.height().max(1.0), 4.0, 60000.0) * Mat4::look_at_rh(eye, target, Vec3::Y))
    }

    /// The rectangles of the zones on the map, the handles of the corners of the selected one, and the mark of the player
    /// in the preview.
    pub(super) fn camera_zones_overlay(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        let (grid, origin, matrix) = (self.editor.grid(), self.first_tile(), self.matrix);
        let screen = move |point: Vec3| {
            let p = matrix * Vec4::new(point.x, point.y + TILE_LIFT, point.z, 1.0);
            (p.w > 0.0).then(|| egui::pos2(rect.center().x + p.x / p.w * rect.width() / 2.0, rect.center().y - p.y / p.w * rect.height() / 2.0))
        };
        let painter = ui.painter().with_clip_rect(rect);
        if let Some((at, _)) = self.cameras.preview_place().filter(|_| self.cameras.preview) {
            if let Some(player) = screen(Self::ground_point(self.draw_heights(), grid, origin, at)) {
                painter.circle(player, 6.0, egui::Color32::YELLOW, egui::Stroke::new(1.5_f32, color::text()));
            }
            return;
        }
        if !self.cameras.shown {
            return;
        }
        let heights: Vec<f32> = self.draw_heights().to_vec();
        let selected = self.cameras.selected;
        for (i, zone) in self.cameras.zones().iter().enumerate().filter(|(_, zone)| zone.touches(origin, BLOCK)) {
            let [top, bottom, left, right] = zone.bounds();
            let (top, bottom, left, right) = (top as f32, bottom as f32 + 1.0, left as f32, right as f32 + 1.0);
            let stroke = egui::Stroke::new(if selected == Some(i) { 3.0_f32 } else { 1.5_f32 }, tint(zone.direction()));
            // Side by side, a tile at a time, so that the line follows the ground.
            for (from, to) in [([left, top], [right, top]), ([right, top], [right, bottom]), ([right, bottom], [left, bottom]), ([left, bottom], [left, top])] {
                let steps = (to[0] - from[0]).abs().max((to[1] - from[1]).abs()).max(1.0) as usize;
                let points: Vec<egui::Pos2> = (0..=steps)
                    .filter_map(|step| {
                        let share = step as f32 / steps as f32;
                        screen(Self::ground_point(&heights, grid, origin, [from[0] + (to[0] - from[0]) * share, from[1] + (to[1] - from[1]) * share]))
                    })
                    .collect();
                painter.add(egui::Shape::line(points, stroke));
            }
            if let Some(middle) = screen(Self::ground_point(&heights, grid, origin, [(left + right) / 2.0, (top + bottom) / 2.0])) {
                painter.text(middle, egui::Align2::CENTER_CENTER, zone.name(), egui::FontId::proportional(12.0), stroke.color);
            }
        }
        // The two corners of the selected zone can be dragged.
        let Some(at) = selected else { return };
        let Some(bounds) = self.cameras.zones().get(at).map(Zone::bounds) else { return };
        let [top, bottom, left, right] = bounds;
        for (corner, place) in [(0, [left as f32, top as f32]), (1, [right as f32 + 1.0, bottom as f32 + 1.0])] {
            let point = Self::ground_point(&heights, grid, origin, place);
            let Some(pos) = screen(point) else { continue };
            if !rect.contains(pos) {
                continue;
            }
            let response = ui.interact(egui::Rect::from_center_size(pos, egui::vec2(16.0, 16.0)), egui::Id::new(("camera_corner", corner)), egui::Sense::drag()).on_hover_cursor(egui::CursorIcon::Move);
            painter.rect_filled(egui::Rect::from_center_size(pos, egui::vec2(10.0, 10.0)), 2.0, egui::Color32::WHITE);
            let Some(pointer) = response.interact_pointer_pos().filter(|_| response.dragged()) else { continue };
            let (from, direction) = self.ray(rect, pointer);
            if direction.y.abs() < 1e-4 {
                continue;
            }
            let hit = from + direction * ((point.y - from.y) / direction.y);
            let column = origin.0 + ((hit.x + BLOCK_HALF) / TILE).round() as i32;
            let row = origin.1 + ((hit.z + BLOCK_HALF) / TILE).round() as i32;
            let mut now = bounds;
            if corner == 0 {
                (now[0], now[2]) = (row.min(bottom), column.min(right));
            } else {
                (now[1], now[3]) = ((row - 1).max(top), (column - 1).max(left));
            }
            if let Some(set) = self.cameras.tileset().and_then(|tileset| self.cameras.sets.get_mut(&tileset)) {
                set.zones[at].set_rect(now);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw(ctx: &egui::Context, key: Option<(egui::Modifiers, egui::Key)>, cameras: &mut Cameras) {
        let mut input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 900.0))), ..Default::default() };
        if let Some((modifiers, key)) = key {
            input.modifiers = modifiers;
            input.events.push(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers });
        }
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                widget::set_page_focus(ctx, true);
                widget::update_navigation(ui);
                cameras.ui(ui, (0, 0), |_| Some(Vec::new()));
            });
        });
    }

    /// Ctrl and these arrows, then `key`, in a new window (the keys start on the check box at the top).
    fn press(cameras: &mut Cameras, arrows: &[egui::Key], key: egui::Key) {
        let ctx = egui::Context::default();
        draw(&ctx, None, cameras);
        draw(&ctx, None, cameras);
        for &arrow in arrows {
            draw(&ctx, Some((egui::Modifiers::CTRL, arrow)), cameras);
            draw(&ctx, None, cameras);
        }
        draw(&ctx, Some((egui::Modifiers::NONE, key)), cameras);
        draw(&ctx, None, cameras);
    }

    fn opened() -> Cameras {
        let mut cameras = Cameras::default();
        cameras.sets.insert(7, Set { zones: Vec::new(), written: Vec::new() });
        cameras.open = Some((1, Some(7)));
        cameras
    }

    #[test]
    fn a_zone_is_made_and_removed_with_the_keys() {
        use egui::Key::{ArrowDown as Down, ArrowLeft as Left, ArrowRight as Right, Space};
        let mut cameras = opened();
        assert!(cameras.take_change(false).is_none());
        press(&mut cameras, &[], Space);
        assert!(cameras.shown, "the first widget is the check box");
        press(&mut cameras, &[Down, Left, Left], Space);
        assert_eq!(cameras.zones().len(), 1, "New");
        assert!(cameras.unsaved() && cameras.selected == Some(0));
        let (tileset, before, after) = cameras.take_change(false).unwrap();
        assert_eq!((tileset, before.len(), after.len()), (7, 0, 1));
        cameras.restore(tileset, &before);
        assert!(cameras.zones().is_empty() && !cameras.unsaved());
        cameras.restore(tileset, &after);
        cameras.selected = Some(0);
        press(&mut cameras, &[Down, Left, Left, Right], Space);
        assert_eq!(cameras.zones().len(), 2, "Duplicate");
        press(&mut cameras, &[Down, Left, Left, Right, Right], Space);
        assert_eq!(cameras.zones().len(), 1, "Delete");
    }

    #[test]
    fn the_preview_follows_the_player_of_the_zone() {
        let mut cameras = opened();
        let mut zone = Zone::new("a", [10, 19, 20, 29]);
        zone.set_direction(Direction::Across);
        cameras.sets.get_mut(&7).unwrap().zones.push(zone);
        cameras.selected = Some(0);
        for (walk, column) in [(0, 20.0), (50, 25.0), (100, 30.0)] {
            cameras.walk = walk;
            assert_eq!(cameras.preview_place().unwrap().0, [column, 15.0]);
        }
    }
}
