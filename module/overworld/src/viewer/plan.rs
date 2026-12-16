//! The plan: a picture (the map of another game, a sketch) shown over the ground while one draws, to trace it tile by
//! tile. It stays at its place in the world when one goes from a block to another.

use eframe::egui;
use glam::Vec4;

use super::{chrome, Viewer, BLOCK_HALF, TILE, TILE_LIFT};
use crate::events::BLOCK_TILES;

/// The widest side of the picture that is given to the graphic card.
const MAX_SIDE: u32 = 4096;

pub(super) struct Plan {
    texture: egui::TextureHandle,
    /// The size of the picture, in its own pixels.
    size: [f32; 2],
    /// The pixels of the picture for one tile of the map.
    per_tile: f32,
    /// The tile of the world where the top left corner of the picture is.
    origin: [i32; 2],
    /// How much the picture hides the map, in percent.
    opacity: u8,
    shown: bool,
}

/// The part of the picture that covers a tile of the world: the share of the tile (from, to) on one axis, and the places
/// in the picture (0 to 1) of these two ends. None when the picture does not touch the tile.
fn covered(tile: i32, origin: i32, size: f32, per_tile: f32) -> Option<([f32; 2], [f32; 2])> {
    let length = size / per_tile;
    let start = (tile - origin) as f32;
    let (from, to) = (start.max(0.0), (start + 1.0).min(length));
    (to > from).then(|| ([from - start, to - start], [from / length, to / length]))
}

impl Viewer {
    /// The tile of the world of the first tile of the block that is shown.
    fn block_origin(&self) -> [i32; 2] {
        self.ev.at().map_or([0, 0], |at| [(at.column * BLOCK_TILES) as i32, (at.row * BLOCK_TILES) as i32])
    }

    /// Asks for a picture and puts its top left corner on the one of the block.
    fn load_plan(&mut self, ctx: &egui::Context) {
        let Some(path) = sango_ui::dialog::FileDialog::new().set_title("Picture to trace").add_filter("Picture", &["png", "jpg", "jpeg"]).pick_file() else { return };
        let picture = match image::open(&path) {
            Ok(picture) => picture,
            Err(error) => {
                self.status = format!("Cannot read {}: {error}", path.display());
                return;
            }
        };
        let size = [picture.width() as f32, picture.height() as f32];
        let picture = if picture.width().max(picture.height()) > MAX_SIDE { picture.thumbnail(MAX_SIDE, MAX_SIDE) } else { picture };
        let rgba = picture.to_rgba8();
        let pixels = egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw());
        let texture = sango_ui::textures::load(ctx, "plan_to_trace", pixels, egui::TextureOptions::NEAREST);
        let before = self.draw.plan.as_ref().map(|plan| (plan.per_tile, plan.opacity));
        let (per_tile, opacity) = before.unwrap_or((16.0, 50));
        self.draw.plan = Some(Plan { texture, size, per_tile, origin: self.block_origin(), opacity, shown: true });
        self.status = "The picture is on the map. Set its scale and its place in the panel.".into();
    }

    pub(super) fn plan_ui(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let mut load = false;
        let mut remove = false;
        ui.horizontal(|ui| {
            load = ui.button(if self.draw.plan.is_some() { "Change the picture" } else { "Load a picture" }).on_hover_text("A picture to trace: it is shown over the map, only here").clicked();
            if self.draw.plan.is_some() {
                remove = ui.button("Remove the picture").clicked();
            }
        });
        let block = self.block_origin();
        if let Some(plan) = &mut self.draw.plan {
            // Folded away once it is set, to leave the room to the catalogue.
            egui::CollapsingHeader::new("Settings of the picture").default_open(true).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut plan.shown, "Show");
                    ui.label("Opacity");
                    chrome::spin_with(ui, &mut plan.opacity, 10.0, 100.0, |d| d.suffix(" %"));
                });
                ui.horizontal(|ui| {
                    ui.label("Pixels per tile").on_hover_text("The scale of the picture: how many of its pixels make one tile");
                    chrome::spin_with(ui, &mut plan.per_tile, 1.0, 256.0, |d| d);
                });
                // Shown from the corner of the block, kept in the world.
                let (mut left, mut top) = (plan.origin[0] - block[0], plan.origin[1] - block[1]);
                ui.horizontal(|ui| {
                    ui.label("Left").on_hover_text("The tile of the block where the left side of the picture is");
                    chrome::spin_with(ui, &mut left, -400.0, 400.0, |d| d);
                    ui.label("Top").on_hover_text("The tile of the block where the top of the picture is");
                    chrome::spin_with(ui, &mut top, -400.0, 400.0, |d| d);
                });
                plan.origin = [block[0] + left, block[1] + top];
            });
        }
        if remove {
            self.draw.plan = None;
        }
        if load {
            self.load_plan(ctx);
        }
    }

    /// Draws the part of the plan that is over the block, on the ground.
    pub(super) fn plan_overlay(&mut self, painter: &egui::Painter, rect: egui::Rect) {
        let block = self.block_origin();
        let Some((texture, size, per_tile, origin, opacity)) = self.draw.plan.as_ref().filter(|p| p.shown).map(|p| (p.texture.id(), p.size, p.per_tile, p.origin, p.opacity)) else { return };
        let grid = self.editor.grid();
        let matrix = self.matrix;
        let heights = self.draw_heights();
        let tint = egui::Color32::from_white_alpha((u32::from(opacity) * 255 / 100) as u8);
        let mut mesh = egui::Mesh::with_texture(texture);
        for r in 0..grid.1 {
            let Some((down, v)) = covered(block[1] + r as i32, origin[1], size[1], per_tile) else { continue };
            for c in 0..grid.0 {
                let Some((across, u)) = covered(block[0] + c as i32, origin[0], size[0], per_tile) else { continue };
                // A point of the tile: its height comes from the four corners.
                let project = |x: f32, z: f32| {
                    let at = |i: usize, j: usize| heights.get(j * (grid.0 + 1) + i).copied().unwrap_or(0.0);
                    let top = at(c, r) * (1.0 - x) + at(c + 1, r) * x;
                    let bottom = at(c, r + 1) * (1.0 - x) + at(c + 1, r + 1) * x;
                    let y = top * (1.0 - z) + bottom * z + TILE_LIFT;
                    let p = matrix * Vec4::new(-BLOCK_HALF + TILE * (c as f32 + x), y, -BLOCK_HALF + TILE * (r as f32 + z), 1.0);
                    (p.w > 0.0).then(|| egui::pos2(rect.center().x + p.x / p.w * rect.width() / 2.0, rect.center().y - p.y / p.w * rect.height() / 2.0))
                };
                let corners = [(0, 0), (1, 0), (1, 1), (0, 1)].map(|(i, j): (usize, usize)| project(across[i], down[j]).map(|pos| (pos, egui::pos2(u[i], v[j]))));
                let [Some(a), Some(b), Some(d), Some(e)] = corners else { continue };
                let first = mesh.vertices.len() as u32;
                for (pos, uv) in [a, b, d, e] {
                    mesh.vertices.push(egui::epaint::Vertex { pos, uv, color: tint });
                }
                mesh.indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
            }
        }
        painter.with_clip_rect(rect).add(egui::Shape::mesh(mesh));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plan_covers_the_tiles_of_its_picture() {
        // 40 pixels at 16 pixels per tile: two tiles and a half, from tile 10 of the world.
        assert_eq!(covered(9, 10, 40.0, 16.0), None);
        assert_eq!(covered(10, 10, 40.0, 16.0), Some(([0.0, 1.0], [0.0, 0.4])));
        assert_eq!(covered(12, 10, 40.0, 16.0), Some(([0.0, 0.5], [0.8, 1.0])));
        assert_eq!(covered(13, 10, 40.0, 16.0), None);
    }
}
