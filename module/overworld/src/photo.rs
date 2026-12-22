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

//! A small picture of a place of a map, seen from above: the ground of the block of the place and of the blocks around it, drawn by
//! the processor. The pages that ask for a place show it, and a click on it opens the page World.

use gen6_ui::egui;
use gen6_ui::picker::{picker, Group};
use gen6_ui::theme::color;

use crate::bch::Mesh;
use crate::events::{self, BLOCK_TILES, TILE};

/// The side of the picture, in pixels.
pub const PHOTO_SIZE: usize = 200;
/// The half of the side that the picture shows, in tiles.
const HALF_TILES: f32 = 12.0;

/// The root of the dump of the game, given by the application at each frame: the pictures of the places need it before the page World is open.
static DUMP_ROOT: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Gives the dump of the game to the pictures of the places.
pub fn set_dump(root: Option<&std::path::Path>) {
    if let Ok(mut held) = DUMP_ROOT.lock() {
        *held = root.map(|root| root.to_string_lossy().into_owned());
    }
}

/// The picture: 4 bytes for each pixel, row by row from the top. The place is in the middle. A pixel without ground is transparent.
pub struct Photo {
    pub size: usize,
    pub rgba: Vec<u8>,
}

/// The picture of the place (`tile_x`, `tile_z`: the tiles of the map, as the pages count them) of a map, seen from above. The north of
/// the map is at the top: the Z of the tiles grows toward the bottom.
pub fn place_photo(dump_root: Option<&str>, map: usize, tile_x: f32, tile_z: f32) -> Result<Photo, String> {
    let arc = crate::config::archives(dump_root)?;
    let sd = events::sd_dir().unwrap_or_default();
    let world = events::list_worlds(&arc)?.into_iter().find(|world| world.maps.contains(&map)).ok_or("the map has no world")?;
    let layout = events::read_matrix(&arc, &sd, world.matrix)?;
    let (column, row) = ((tile_x / BLOCK_TILES as f32).floor() as i32, (tile_z / BLOCK_TILES as f32).floor() as i32);
    let id_at = |c: i32, r: i32| -> Option<usize> {
        if c < 0 || r < 0 || c as usize >= layout.width || r as usize >= layout.height {
            return None;
        }
        Some(usize::from(layout.ids[r as usize * layout.width + c as usize])).filter(|&id| events::is_block(id))
    };
    let centre = id_at(column, row).ok_or("there is no ground at this place")?;
    let scene = crate::data::load_scene(&arc, centre, crate::events::map_tileset(&arc, map))?;

    // The block of the place and the eight around it, shifted to the place of the block: a block is 720 units wide.
    let mut blocks: Vec<(f32, f32, Vec<Mesh>)> = Vec::new();
    for dr in -1..=1 {
        for dc in -1..=1 {
            let Some(id) = id_at(column + dc, row + dr) else { continue };
            let meshes = if id == centre { scene.meshes.clone() } else { crate::data::read_block(&arc, id).and_then(|parts| crate::data::block_meshes(&parts)).unwrap_or_default() };
            blocks.push((dc as f32 * 720.0, dr as f32 * 720.0, meshes));
        }
    }
    // The place, in the units of its block, and the units that the picture shows.
    let local = (events::tile_to_local(tile_x, column.max(0) as usize), events::tile_to_local(tile_z, row.max(0) as usize));
    let half = HALF_TILES * TILE;
    let scale = PHOTO_SIZE as f32 / (2.0 * half);

    let size = PHOTO_SIZE;
    let mut rgba = vec![0u8; size * size * 4];
    let mut depth = vec![f32::MIN; size * size];
    for (shift_x, shift_z, meshes) in &blocks {
        for mesh in meshes {
            let picture = crate::data::picture_of(mesh);
            let texture = scene.textures.get(picture);
            for triangle in mesh.indices.chunks_exact(3) {
                let corner = |i: u32| -> Option<([f32; 3], [f32; 2])> {
                    let p = mesh.positions.get(i as usize)?;
                    let uv = mesh.uvs.get(i as usize).copied().unwrap_or([0.0, 0.0]);
                    Some((
                        [(p[0] + shift_x - local.0 + half) * scale, p[1], (p[2] + shift_z - local.1 + half) * scale],
                        uv,
                    ))
                };
                let (Some(a), Some(b), Some(c)) = (corner(triangle[0]), corner(triangle[1]), corner(triangle[2])) else { continue };
                fill(&mut rgba, &mut depth, size, [a, b, c], texture);
            }
        }
    }
    Ok(Photo { size, rgba })
}

/// Draws a triangle, seen from above: the highest point of a pixel wins.
pub(crate) fn fill(rgba: &mut [u8], depth: &mut [f32], size: usize, t: [([f32; 3], [f32; 2]); 3], texture: Option<&crate::bch::Texture>) {
    let (p0, p1, p2) = (t[0].0, t[1].0, t[2].0);
    let area = (p1[0] - p0[0]) * (p2[2] - p0[2]) - (p2[0] - p0[0]) * (p1[2] - p0[2]);
    if area.abs() < 1e-6 {
        return;
    }
    let low = |f: fn(f32, f32) -> f32, axis: usize| f(f(p0[axis], p1[axis]), p2[axis]);
    let (x0, x1) = (low(f32::min, 0).floor().max(0.0) as usize, (low(f32::max, 0).ceil().min(size as f32 - 1.0)).max(0.0) as usize);
    let (z0, z1) = (low(f32::min, 2).floor().max(0.0) as usize, (low(f32::max, 2).ceil().min(size as f32 - 1.0)).max(0.0) as usize);
    if low(f32::max, 0) < 0.0 || low(f32::max, 2) < 0.0 || low(f32::min, 0) > size as f32 || low(f32::min, 2) > size as f32 {
        return;
    }
    for y in z0..=z1 {
        for x in x0..=x1 {
            let (px, pz) = (x as f32 + 0.5, y as f32 + 0.5);
            let w0 = ((p1[0] - px) * (p2[2] - pz) - (p2[0] - px) * (p1[2] - pz)) / area;
            let w1 = ((p2[0] - px) * (p0[2] - pz) - (p0[0] - px) * (p2[2] - pz)) / area;
            let w2 = 1.0 - w0 - w1;
            if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                continue;
            }
            let height = w0 * p0[1] + w1 * p1[1] + w2 * p2[1];
            let at = y * size + x;
            if height <= depth[at] {
                continue;
            }
            let u = w0 * t[0].1[0] + w1 * t[1].1[0] + w2 * t[2].1[0];
            let v = w0 * t[0].1[1] + w1 * t[1].1[1] + w2 * t[2].1[1];
            let color = match texture {
                Some(texture) if texture.width > 0 && texture.height > 0 => {
                    let (u, v) = (u - u.floor(), v - v.floor());
                    let tx = ((u * texture.width as f32) as usize).min(texture.width - 1);
                    let ty = (((1.0 - v) * texture.height as f32) as usize).min(texture.height - 1);
                    let o = (ty * texture.width + tx) * 4;
                    [texture.rgba[o], texture.rgba[o + 1], texture.rgba[o + 2], texture.rgba[o + 3]]
                }
                _ => [150, 150, 150, 255],
            };
            if color[3] < 16 {
                continue;
            }
            depth[at] = height;
            rgba[at * 4..at * 4 + 4].copy_from_slice(&[color[0], color[1], color[2], 255]);
        }
    }
}

/// A place of a map, as the pages show it: the map, the two tiles, the height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaceFields {
    pub map: u16,
    pub x: i32,
    pub z: i32,
    pub height: f32,
}

/// The widget of a place, the same on every page: the picture of the place on the left (a click opens the page World to choose the place
/// on the ground, and the application comes back to the page `back`), and on the right the list of the maps, Tile X, Tile Z and
/// Height. The picture is drawn again when a field changes. `maps` is the list of the maps that the user can choose (`None`: all of
/// them). With `whole_height` the height is a whole number. Gives true when the place changed.
pub fn place_widget(ui: &mut egui::Ui, id: &str, back: &str, place: &mut PlaceFields, maps: Option<&[(u16, String)]>, whole_height: bool) -> bool {
    place_widget_with(ui, id, back, place, maps, whole_height, PlaceShows::default())
}

/// What a page shows of the widget of a place: a page of a map that is chosen elsewhere locks the map, a place without a height hides it.
#[derive(Clone, Copy)]
pub struct PlaceShows {
    pub lock_map: bool,
    pub height: bool,
}

impl Default for PlaceShows {
    fn default() -> Self {
        PlaceShows { lock_map: false, height: true }
    }
}

/// Like [`place_widget`], with the choice of what the widget shows.
pub fn place_widget_with(ui: &mut egui::Ui, id: &str, back: &str, place: &mut PlaceFields, maps: Option<&[(u16, String)]>, whole_height: bool, shows: PlaceShows) -> bool {
    let before = *place;
    // The ground that the user clicked in the page World.
    if let Some(picked) = gen6_ui::widget::take_picked_place(ui.ctx()) {
        if picked.map != place.map {
            place.map = picked.map;
        }
        place.x = picked.tile_x.floor() as i32;
        place.z = picked.tile_z.floor() as i32;
        if !whole_height {
            place.height = picked.height;
        }
    }
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        photo_square(ui, id, back, place);
        ui.vertical(|ui| {
            egui::Grid::new((id, "place_fields")).num_columns(2).spacing([14.0, 6.0]).show(ui, |ui| {
                ui.label("Map");
                let shown = crate::names::map_label(usize::from(place.map));
                let all = || vec![Group { title: String::new(), entries: match maps {
                    Some(list) => list.to_vec(),
                    None => (0..crate::names::game_map_names().len()).map(|m| (m as u16, crate::names::map_label(m))).collect(),
                } }];
                let shown = maps.and_then(|list| list.iter().find(|(m, _)| *m == place.map)).map_or(shown, |(_, name)| name.clone());
                if shows.lock_map {
                    ui.label(shown);
                } else {
                    picker(ui, &format!("{id}_map"), &shown, 260.0, &mut place.map, None, all);
                }
                ui.end_row();
                ui.label("Tile X");
                gen6_ui::widget::spin(ui, &mut place.x, -2000.0, 4000.0);
                ui.end_row();
                ui.label("Tile Z");
                gen6_ui::widget::spin(ui, &mut place.z, -2000.0, 4000.0);
                ui.end_row();
                if !shows.height {
                    return;
                }
                ui.label("Height");
                if whole_height {
                    let mut height = place.height.round() as i32;
                    if gen6_ui::widget::spin(ui, &mut height, -32768.0, 32767.0) {
                        place.height = height as f32;
                    }
                } else {
                    gen6_ui::widget::decimal(ui, &mut place.height, 1.0, -100_000.0..=100_000.0);
                }
                ui.end_row();
            });
        });
    });
    *place != before
}

/// The picture of the place. It is drawn once for each place: the one of the last frame stays while the place does not change.
fn photo_square(ui: &mut egui::Ui, id: &str, back: &str, place: &PlaceFields) {
    let dump = DUMP_ROOT.lock().ok().and_then(|held| held.clone());
    let key = egui::Id::new((id, "place_photo"));
    let wanted = (dump.clone(), place.map, place.x, place.z);
    let cached: Option<((Option<String>, u16, i32, i32), Result<egui::TextureHandle, String>)> = ui.data(|d| d.get_temp(key));
    let texture = match cached {
        Some((was, texture)) if was == wanted => texture,
        _ => {
            let drawn = place_photo(dump.as_deref(), usize::from(place.map), place.x as f32 + 0.5, place.z as f32 + 0.5).map(|photo| {
                let image = egui::ColorImage::from_rgba_unmultiplied([photo.size, photo.size], &photo.rgba);
                gen6_ui::textures::load(ui.ctx(), format!("{id} place"), image, egui::TextureOptions::LINEAR)
            });
            ui.data_mut(|d| d.insert_temp(key, (wanted, drawn.clone())));
            drawn
        }
    };
    let side = 132.0;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::click());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, color::field_border().gamma_multiply(0.25));
    match &texture {
        Ok(texture) => {
            painter.image(texture.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
            // The place is in the middle of the picture.
            painter.circle(rect.center(), 4.0, egui::Color32::from_rgb(230, 70, 70), egui::Stroke::new(1.5_f32, egui::Color32::WHITE));
        }
        Err(reason) => {
            // Why: the tile is not on the ground of the map, or the files of the game are not there.
            let text = if reason.contains("no ground") { "Outside the map" } else { "No picture" };
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, text, egui::FontId::proportional(12.0), color::field_border());
        }
    }
    let stroke = if response.hovered() { egui::Stroke::new(2.0_f32, color::ACCENT) } else { egui::Stroke::new(1.0_f32, color::field_border()) };
    painter.rect_stroke(rect, 4.0, stroke);
    let why = texture.as_ref().err().map_or(String::new(), |reason| format!("\n{reason}"));
    let response = response.on_hover_text(format!("Click to choose the place on the map{why}")).on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.clicked() {
        gen6_ui::widget::request_place(ui.ctx(), place.map, back);
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// With the dump of the game (`GEN6_DUMP`) and a folder for the picture (`GEN6_PHOTO`): the picture of a place is not empty.
    #[test]
    fn a_place_of_littleroot_has_a_picture() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let photo = place_photo(Some(&root), 225, 8.5, 16.5).unwrap();
        let covered = photo.rgba.chunks_exact(4).filter(|p| p[3] != 0).count();
        assert!(covered > photo.size * photo.size / 4, "the ground covers a part of the picture: {covered}");
        if let Ok(path) = std::env::var("GEN6_PHOTO") {
            let mut bytes = Vec::new();
            bytes.extend_from_slice(&photo.rgba);
            std::fs::write(path, bytes).unwrap();
        }
    }
}
