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

//! The small map of a corner of the 3D view: the block and the blocks around it, seen from above, with what the view shows.
//! A click goes there. The same drawing gives the pictures that the user exports.

use std::collections::HashMap;

use eframe::egui;
use glam::Vec3;

use super::{Viewer, BLOCK_HALF};
use crate::top_view::{self, TopView, BLOCK_UNITS};

/// The side of the small map and of one of its blocks, in points.
const SIDE: f32 = 192.0;
const BLOCK_PIXELS: usize = 96;

#[derive(Default)]
pub(super) struct Minimap {
    pub(super) shown: bool,
    view: Option<TopView>,
    blocks: HashMap<usize, egui::TextureHandle>,
}

impl Minimap {
    /// The block was changed: it is drawn again.
    pub(super) fn forget(&mut self, block: usize) {
        self.blocks.remove(&block);
    }
}

/// The point of the ground (x, z of the open block) under a point of the small map, which shows 3 x 3 blocks.
fn ground_at(map: egui::Rect, pos: egui::Pos2) -> (f32, f32) {
    let part = (pos - map.min) / map.width();
    (part.x * BLOCK_UNITS * 3.0 - BLOCK_UNITS * 1.5, part.y * BLOCK_UNITS * 3.0 - BLOCK_UNITS * 1.5)
}

fn point_at(map: egui::Rect, x: f32, z: f32) -> egui::Pos2 {
    map.min + egui::vec2(x + BLOCK_UNITS * 1.5, z + BLOCK_UNITS * 1.5) * (map.width() / (BLOCK_UNITS * 3.0))
}

impl Viewer {
    /// The block as it is being edited, when it is open in the window.
    fn edited_pack(&self, id: usize) -> Option<Vec<u8>> {
        if id == self.editor.block_id() {
            return self.editor.current_pack().ok();
        }
        self.world.get(&id).and_then(|editor| editor.current_pack().ok())
    }

    pub(super) fn minimap_overlay(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        if !self.minimap.shown {
            return;
        }
        let (Some(at), Some(layout)) = (self.ev.at().cloned(), self.ev.matrix.clone()) else { return };
        if self.minimap.view.is_none() {
            match TopView::open(&self.arc_dir, &crate::events::sd_dir().unwrap_or_default()) {
                Ok(view) => self.minimap.view = Some(view),
                Err(message) => {
                    self.minimap.shown = false;
                    self.status = format!("The small map cannot be drawn: {message}");
                    return;
                }
            }
        }
        let map = egui::Rect::from_min_size(rect.right_bottom() - egui::vec2(SIDE + 12.0, SIDE + 12.0), egui::vec2(SIDE, SIDE));
        let painter = ui.painter_at(map);
        painter.rect_filled(map, 4.0, egui::Color32::from_black_alpha(170));
        // While the button is held, the block is not drawn again: a stroke of a brush stays fast.
        let busy = ui.input(|i| i.pointer.primary_down());
        for row in 0..3usize {
            for column in 0..3usize {
                let (Some(c), Some(r)) = ((at.column + column).checked_sub(1), (at.row + row).checked_sub(1)) else { continue };
                if c >= layout.width || r >= layout.height {
                    continue;
                }
                let id = layout.ids[r * layout.width + c] as usize;
                if !crate::events::is_block(id) {
                    continue;
                }
                if !self.minimap.blocks.contains_key(&id) && !busy {
                    let pack = self.edited_pack(id);
                    let Some(view) = self.minimap.view.as_mut() else { return };
                    let tileset = view.tileset_of(at.map);
                    let pixels = view.block(id, tileset, pack.as_deref(), BLOCK_PIXELS).unwrap_or_else(|_| vec![0; BLOCK_PIXELS * BLOCK_PIXELS * 4]);
                    let image = egui::ColorImage::from_rgba_unmultiplied([BLOCK_PIXELS, BLOCK_PIXELS], &pixels);
                    let texture = gen6_ui::textures::load(ui.ctx(), format!("minimap_{id}"), image, egui::TextureOptions::LINEAR);
                    self.minimap.blocks.insert(id, texture);
                }
                if let Some(texture) = self.minimap.blocks.get(&id) {
                    let square = egui::Rect::from_min_size(map.min + egui::vec2(column as f32, row as f32) * (SIDE / 3.0), egui::Vec2::splat(SIDE / 3.0));
                    painter.image(texture.id(), square, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                }
            }
        }
        // What the view shows: where the corners of the view meet the ground.
        let ground = self.target.y;
        let corners: Vec<egui::Pos2> = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()]
            .into_iter()
            .map(|corner| {
                let (origin, direction): (Vec3, Vec3) = self.ray(rect, corner);
                // A ray that does not come down stops far away.
                let far = BLOCK_HALF * 6.0;
                let t = if direction.y < -0.01 { ((ground - origin.y) / direction.y).clamp(0.0, far) } else { far };
                let p = origin + direction * t;
                point_at(map, p.x, p.z)
            })
            .collect();
        painter.add(egui::Shape::closed_line(corners, egui::Stroke::new(1.5_f32, egui::Color32::WHITE)));
        painter.circle_filled(point_at(map, self.target.x, self.target.z), 3.0, egui::Color32::from_rgb(255, 230, 60));
        let response = ui.interact(map, ui.id().with("minimap"), egui::Sense::click_and_drag()).on_hover_text("Click to go there");
        if response.clicked() || response.dragged() {
            if let Some(pos) = response.interact_pointer_pos() {
                let (x, z) = ground_at(map, pos);
                self.target = Vec3::new(x, self.target.y, z);
                self.cam_goal = None;
                self.cameras.preview = false;
            }
        }
    }

    /// Asks for a file and writes the picture of the open block, or of the whole world of the open map.
    pub(super) fn export_picture(&mut self, world: bool) {
        let (Some(at), Some(layout)) = (self.ev.at().cloned(), self.ev.matrix.clone()) else {
            self.status = "This block is in no world: it has no picture.".into();
            return;
        };
        let area = if world { top_view::extent(&layout) } else { Some([at.column, at.row, 1, 1]) };
        let Some(area) = area else { return };
        let name = if world { format!("world_{}.png", at.map) } else { format!("block_{}.png", self.editor.block_id()) };
        let Some(path) = gen6_ui::dialog::FileDialog::new().set_title("Export the picture of the map").set_file_name(name).add_filter("Picture", &["png"]).save_file() else { return };
        let made = TopView::open(&self.arc_dir, &crate::events::sd_dir().unwrap_or_default()).and_then(|mut view| {
            let own = |id: usize| self.edited_pack(id);
            let (width, height, rgba) = top_view::blocks_picture(&mut view, &layout, area, at.map, &own)?;
            top_view::write_png(&path, width, height, &rgba)?;
            Ok(format!("Picture written: {width} \u{d7} {height} pixels."))
        });
        self.status = made.unwrap_or_else(|message| format!("The picture was not written: {message}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_of_the_small_map_is_a_point_of_the_ground() {
        let map = egui::Rect::from_min_size(egui::pos2(100.0, 50.0), egui::vec2(SIDE, SIDE));
        assert_eq!(ground_at(map, map.center()), (0.0, 0.0));
        assert_eq!(ground_at(map, map.min), (-1080.0, -1080.0));
        assert_eq!(point_at(map, 0.0, 0.0), map.center());
    }
}
