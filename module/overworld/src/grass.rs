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

//! The sorts of tall grass that the tool puts: the ones of the game, flowers made from the drawings of the grass picture, and
//! a model of the user (a .glb file).
//!
//! All the grass of a scenery uses one picture. A sort of grass is a model whose vertices point at one drawing of this
//! picture. The places below are in eighths of the picture: column, row, end column, end row.

use std::collections::HashMap;

use crate::bch::Texture;
use crate::catalog::PreviewPart;
use crate::edit::{Portable, PortablePart, NO_ORIGIN};
use crate::editor::Editor;
use crate::gltf_export::{self, Object, Part};
use crate::gltf_import::Triangles;

/// A sort of tall grass.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Sort {
    #[default]
    Grass,
    Long,
    Ash,
    Yellow,
    Red,
    Purple,
    /// The model that the user imported.
    Custom,
}

impl Sort {
    /// The sorts of the game that is open (without the model of the user).
    pub fn all() -> Vec<Sort> {
        let mut sorts = vec![Sort::Grass, Sort::Long, Sort::Yellow, Sort::Red, Sort::Purple];
        if !gen6_core::game::Game::current().is_x_y() {
            sorts.insert(2, Sort::Ash);
        }
        sorts
    }

    pub fn name(self) -> &'static str {
        match self {
            Sort::Grass => "Grass",
            Sort::Long => "Long grass",
            Sort::Ash => "Ash grass",
            Sort::Yellow => "Yellow flowers",
            Sort::Red => "Red flowers",
            Sort::Purple => "Purple flowers",
            Sort::Custom => "My grass",
        }
    }

    /// The kind that the tiles of this grass get: it says which wild Pokémon appear.
    pub fn ground(self) -> u32 {
        match self {
            Sort::Long => 39,
            Sort::Ash => 31,
            _ => 32,
        }
    }

    /// The drawing of the sort in the grass picture. None: the model says it itself.
    pub fn drawing(self) -> Option<[u32; 4]> {
        match self {
            Sort::Grass => Some([6, 6, 8, 8]),
            Sort::Long => Some([6, 0, 8, 4]),
            Sort::Ash => Some([2, 2, 4, 4]),
            Sort::Yellow => Some([2, 4, 4, 8]),
            Sort::Red => Some([4, 4, 6, 8]),
            Sort::Purple => Some([0, 4, 2, 8]),
            Sort::Custom => None,
        }
    }

    /// For a sort that the game has: the block to take a tile from, where its vertices point, and what the tile must
    /// have. Only X and Y have grass with flowers.
    fn source(self) -> Option<(usize, [u32; 4], Option<[u32; 4]>)> {
        let x_y = gen6_core::game::Game::current().is_x_y();
        // A tile with flowers is taken whole: its tuft of grass and its flower.
        let whole = [0, 0, 8, 8];
        match self {
            Sort::Grass => Some((if x_y { 67 } else { 9 }, [5, 6, 9, 8], None)),
            Sort::Long => Some((if x_y { 143 } else { 93 }, [6, 0, 8, 4], None)),
            Sort::Ash if !x_y => Some((72, [1, 2, 5, 4], None)),
            Sort::Yellow | Sort::Red if x_y => Some((20, whole, self.drawing())),
            Sort::Purple if x_y => Some((46, whole, self.drawing())),
            _ => None,
        }
    }

    /// True when the picture has the drawing of the sort (the ash grass is only in the picture of some sceneries).
    pub fn is_in(self, picture: &Texture) -> bool {
        let Some([left, top, right, bottom]) = self.drawing() else { return true };
        let at = |eighths: u32, size: usize| eighths as usize * size / 8;
        let (left, right, top, bottom) = (at(left, picture.width), at(right, picture.width), at(top, picture.height), at(bottom, picture.height));
        let opaque = (top..bottom).flat_map(|y| (left..right).map(move |x| (y * picture.width + x) * 4 + 3)).filter(|&i| picture.rgba.get(i).is_some_and(|&a| a > 127)).count();
        opaque * 20 > (right - left) * (bottom - top)
    }
}

/// The side of a tile.
const TILE: f32 = 18.0;

/// The tile of grass of a sort, for the blocks of the game that is open.
pub fn sample(arc_dir: &str, sort: Sort) -> Result<Portable, String> {
    if let Some((block, place, with)) = sort.source() {
        let mut tile = Editor::new_from_game(arc_dir, block)?.grass_of(place, with).ok_or_else(|| format!("The block {block} has no {}.", sort.name().to_lowercase()))?;
        if sort == Sort::Long {
            quarter_turn(&mut tile);
        }
        return Ok(tile);
    }
    let drawing = sort.drawing().ok_or("Import a model first.")?;
    // As on the maps of X and Y: a tuft of grass with one tall flower.
    let mut tile = sample(arc_dir, Sort::Grass)?;
    let mut made = build(&tile, &flower(drawing))?;
    let (base, flowers) = (tile.parts.first_mut().ok_or("The grass of the game has no vertices.")?, made.parts.remove(0));
    let first = (base.vertices.len() / base.stride) as u32;
    base.vertices.extend(flowers.vertices);
    base.indices.extend(flowers.indices.iter().map(|&i| i + first));
    tile.high[1] = tile.high[1].max(made.high[1]);
    Ok(tile)
}

/// Turns a tile of grass by a quarter turn around its middle (the long grass: its blades then go the right way).
fn quarter_turn(tile: &mut Portable) {
    let centre = [(tile.low[0] + tile.high[0]) / 2.0, (tile.low[2] + tile.high[2]) / 2.0];
    for part in &mut tile.parts {
        for vertex in part.vertices.chunks_exact_mut(part.stride) {
            // The place of the vertex, and its normal when it has one.
            for (at, centre) in [(Some(part.position_inside), centre), (part.normal_inside, [0.0; 2])] {
                let Some(at) = at else { continue };
                let read = |axis: usize| f32::from_le_bytes([vertex[at + 4 * axis], vertex[at + 4 * axis + 1], vertex[at + 4 * axis + 2], vertex[at + 4 * axis + 3]]);
                let (x, z) = (read(0) - centre[0], read(2) - centre[1]);
                vertex[at..at + 4].copy_from_slice(&(centre[0] + z).to_le_bytes());
                vertex[at + 8..at + 12].copy_from_slice(&(centre[1] - x).to_le_bytes());
            }
        }
    }
}

/// One tall flower in the middle of a tile: two cards that cross, each with the drawing of the flower. The sizes are the
/// ones of the flowers of X and Y.
fn flower([left, top, right, bottom]: [u32; 4]) -> Triangles {
    let [u0, v0, u1, v1] = [left, top, right, bottom].map(|n| n as f32 / 8.0);
    const HALF: f32 = 7.0;
    const HEAD: f32 = 28.0;
    let mut out = Triangles::default();
    let front = [[-HALF, 0.0, 2.0], [HALF, 0.0, 2.0], [HALF, HEAD, -4.0], [-HALF, HEAD, -4.0]];
    let side = [[-2.0, 0.0, HALF], [-2.0, 0.0, -HALF], [2.0, HEAD, -HALF], [2.0, HEAD, HALF]];
    for card in [front, side] {
        let uvs = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]];
        for face in [[0, 1, 2], [0, 2, 3], [2, 1, 0], [3, 2, 0]] {
            out.corners.extend(face.map(|i| (card[i], uvs[i])));
        }
    }
    out
}

/// A tile of grass made of triangles. The places are counted from the middle of the tile, on the ground. The vertices are
/// made as the ones of `template`, a tile of grass of the game.
pub fn build(template: &Portable, triangles: &Triangles) -> Result<Portable, String> {
    const MOST: usize = 600;
    if triangles.corners.is_empty() || triangles.corners.len() > MOST * 3 {
        return Err(format!("The grass of a tile has 1 to {MOST} triangles."));
    }
    let part = template.parts.first().ok_or("The grass of the game has no vertices.")?;
    let uv_at = crate::edit::picture_offset(&part.layout).ok_or("The vertices of the grass have no place in the picture.")?;
    let read = |vertex: &[u8], at: usize| f32::from_le_bytes([vertex[at], vertex[at + 1], vertex[at + 2], vertex[at + 3]]);
    let height = |vertex: &&[u8]| read(vertex, part.position_inside + 4);
    // The other values of a vertex (its shade) come from a vertex at the foot or at the top of the grass of the game.
    let foot = part.vertices.chunks_exact(part.stride).min_by(|a, b| height(a).total_cmp(&height(b))).ok_or("The grass of the game is empty.")?;
    let top = part.vertices.chunks_exact(part.stride).max_by(|a, b| height(a).total_cmp(&height(b))).ok_or("The grass of the game is empty.")?;
    let centre = [(template.low[0] + template.high[0]) / 2.0, (template.low[2] + template.high[2]) / 2.0];
    let ground = template.low[1];
    let highest = triangles.corners.iter().map(|c| c.0[1]).fold(0.0f32, f32::max);
    let (mut vertices, mut indices) = (Vec::new(), Vec::new());
    let mut made: HashMap<[u32; 5], u32> = HashMap::new();
    for &(place, uv) in &triangles.corners {
        if place[0].abs() > TILE * 2.0 || place[2].abs() > TILE * 2.0 || place[1].abs() > TILE * 4.0 {
            return Err("The grass must stay on its tile (18 units) around the middle of the file.".into());
        }
        let key = [place[0], place[1], place[2], uv[0], uv[1]].map(f32::to_bits);
        let next = made.len() as u32;
        let index = *made.entry(key).or_insert_with(|| {
            let mut vertex = if place[1] > highest / 2.0 { top.to_vec() } else { foot.to_vec() };
            let position = [centre[0] + place[0], ground + place[1], centre[1] + place[2]];
            for (axis, value) in position.into_iter().enumerate() {
                vertex[part.position_inside + 4 * axis..][..4].copy_from_slice(&value.to_le_bytes());
            }
            for (axis, value) in uv.into_iter().enumerate() {
                vertex[uv_at + 4 * axis..][..4].copy_from_slice(&value.to_le_bytes());
            }
            vertices.extend(vertex);
            next
        });
        indices.push(index);
    }
    Ok(Portable {
        origin: (NO_ORIGIN, 0),
        low: [centre[0] - TILE / 2.0, ground, centre[1] - TILE / 2.0],
        high: [centre[0] + TILE / 2.0, ground + highest, centre[1] + TILE / 2.0],
        parts: vec![PortablePart { vertices, indices, ..part.clone() }],
    })
}

/// The triangles of a tile of grass that use `picture`, to draw a small picture of it.
pub fn preview(grass: &Portable, picture: &str) -> Option<Vec<PreviewPart>> {
    grass
        .parts
        .iter()
        .map(|part| {
            let uv_at = crate::edit::picture_offset(&part.layout)?;
            let read = |vertex: &[u8], at: usize| f32::from_le_bytes([vertex[at], vertex[at + 1], vertex[at + 2], vertex[at + 3]]);
            let positions = part.vertices.chunks_exact(part.stride).map(|v| [0, 1, 2].map(|a| read(v, part.position_inside + 4 * a))).collect();
            let uvs = part.vertices.chunks_exact(part.stride).map(|v| [read(v, uv_at), read(v, uv_at + 4)]).collect();
            Some(PreviewPart { picture: picture.to_string(), positions, uvs, indices: part.indices.clone() })
        })
        .collect()
}

/// The small picture of a tile of grass, `size` pixels wide. `block` is the name of the grass picture of the open block
/// in `textures`. A block without grass, or a scenery that does not have the drawing of the sort, takes the picture of
/// the block that the sort comes from.
pub fn picture(arc_dir: &str, sort: Sort, grass: &Portable, block: Option<&str>, textures: &HashMap<String, Texture>, size: usize) -> Option<Vec<u8>> {
    if let Some(name) = block.filter(|name| textures.get(*name).is_some_and(|picture| sort.is_in(picture))) {
        return Some(crate::thumb::render(&preview(grass, name)?, textures, size));
    }
    let of = sort.source().or(Sort::Grass.source())?.0;
    let name = Editor::new_from_game(arc_dir, of).ok()?.grass_picture()?;
    let scene = crate::data::load_scene(arc_dir, of, None).ok()?;
    Some(crate::thumb::render(&preview(grass, &name)?, &scene.textures, size))
}

/// The .glb file of a tile of grass, with the grass picture of the scenery.
pub fn export(grass: &Portable, picture: &Texture) -> Result<Vec<u8>, String> {
    let centre = [(grass.low[0] + grass.high[0]) / 2.0, grass.low[1], (grass.low[2] + grass.high[2]) / 2.0];
    let mut parts = Vec::new();
    for part in &grass.parts {
        let uv_at = crate::edit::picture_offset(&part.layout).ok_or("The vertices of the grass have no place in the picture.")?;
        let read = |vertex: &[u8], at: usize| f32::from_le_bytes([vertex[at], vertex[at + 1], vertex[at + 2], vertex[at + 3]]);
        let positions: Vec<[f32; 3]> = part.vertices.chunks_exact(part.stride).map(|v| [0, 1, 2].map(|a| read(v, part.position_inside + 4 * a) - centre[a])).collect();
        let uvs: Vec<[f32; 2]> = part.vertices.chunks_exact(part.stride).map(|v| [read(v, uv_at), read(v, uv_at + 4)]).collect();
        let colours = vec![[255; 4]; positions.len()];
        parts.push(Part { picture: picture.name.clone(), colour: [255; 4], positions, uvs, colours, indices: part.indices.clone() });
    }
    let textures = HashMap::from([(picture.name.clone(), picture.clone())]);
    gltf_export::glb(&[Object { name: "grass".into(), parts }], &textures)
}

/// The file of pictures `pictures` with `picture` in place of the picture that has its name.
pub fn replace_picture(pictures: &[u8], picture: &Texture) -> Result<Vec<u8>, String> {
    let blob = crate::bch_edit::read_textures(pictures, std::slice::from_ref(&picture.name))?.into_iter().next().ok_or("The scenery does not have this picture.")?;
    // The first of the three lists of commands of the picture: its size and its kind are in two registers.
    let words: Vec<u32> = blob.commands[..blob.commands.len() / 3].chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    let registers = crate::bch::registers(&words);
    let (Some(&size), Some(&kind)) = (registers.get(&0x82), registers.get(&0x8e)) else { return Err("The picture is not described.".into()) };
    let format = kind & 0xf;
    let (mut width, mut height) = ((size >> 16) as usize, (size & 0xFFFF) as usize);
    if (width, height) != (picture.width, picture.height) {
        return Err("The picture does not have the size of the one of the game.".into());
    }
    // The picture, then its smaller copies.
    let mut rgba = picture.rgba.clone();
    let mut made = Vec::new();
    while made.len() < blob.raw.len() {
        let Some(level) = gen6_core::model::encode_texture(format, width, height, &rgba) else { break };
        if made.len() + level.len() > blob.raw.len() {
            break;
        }
        made.extend(level);
        let mean = |x: usize, y: usize, c: usize| {
            let at = |dx: usize, dy: usize| u32::from(rgba[((2 * y + dy) * width + 2 * x + dx) * 4 + c]);
            ((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) / 4) as u8
        };
        rgba = (0..height / 2).flat_map(|y| (0..width / 2).flat_map(move |x| (0..4).map(move |c| (x, y, c)))).map(|(x, y, c)| mean(x, y, c)).collect();
        (width, height) = (width / 2, height / 2);
    }
    if made.is_empty() {
        return Err("The kind of this picture cannot be written.".into());
    }
    let at = pictures.windows(blob.raw.len()).position(|window| window == blob.raw).ok_or("The picture was not found in the scenery.")?;
    let mut out = pictures.to_vec();
    out[at..at + made.len()].copy_from_slice(&made);
    Ok(out)
}

/// Writes the scenery `tileset` on the SD card with `picture` in place of the one that has its name.
pub fn write_picture(arc_dir: &str, tileset: usize, picture: &Texture) -> Result<(), String> {
    let sd = crate::events::sd_dir().ok_or("Choose the SD card first.")?;
    let (pack, compressed) = crate::data::tileset_pack_with_sd(arc_dir, &sd, tileset)?;
    let (_, parts) = gen6_core::bundle::split(&pack)?;
    let pictures = parts.get(crate::data::TILESET_PICTURES).ok_or("The scenery has no pictures.")?;
    let pack = gen6_core::bundle::replace_part_with(&pack, crate::data::TILESET_PICTURES, &replace_picture(pictures, picture)?, 4)?;
    let bytes = if compressed { gen6_core::lz::compress_lz11(&pack) } else { pack };
    let folder = crate::plugin_dir::maps(&sd, "area");
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let file = folder.join(format!("{tileset}.bin"));
    gen6_core::write_whole(&file, &bytes).map_err(|e| format!("{}: {e}", file.display()))?;
    crate::edit::write_index(&folder, tileset, bytes.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With the dump of the game: each sort of grass makes a tile, goes on a block and comes back from a .glb file, and
    /// the grass picture can be written again.
    #[test]
    fn each_sort_of_grass_makes_a_tile_and_comes_back_from_a_file() {
        let Ok(dir) = std::env::var("GEN6_DUMP") else { return };
        gen6_core::Dump::open(&dir).unwrap();
        let block = if gen6_core::game::Game::current().is_x_y() { 67 } else { 9 };
        let scene = crate::data::load_scene(&dir, block, None).unwrap();
        let mut editor = Editor::new_from_game(&dir, block).unwrap();
        let picture = scene.textures.get(&editor.grass_picture().unwrap()).unwrap().clone();
        for sort in Sort::all() {
            let tile = sample(&dir, sort).unwrap_or_else(|e| panic!("{}: {e}", sort.name()));
            let drawn = crate::thumb::render(&preview(&tile, &picture.name).unwrap(), &scene.textures, 240);
            if matches!(sort, Sort::Yellow | Sort::Red | Sort::Purple) && !gen6_core::game::Game::current().is_x_y() {
                let grass = sample(&dir, Sort::Grass).unwrap();
                assert!(tile.parts.iter().map(|p| p.indices.len()).sum::<usize>() > grass.parts.iter().map(|p| p.indices.len()).sum::<usize>(), "{}: the grass is not under the flowers", sort.name());
                assert!(tile.parts[0].vertices.starts_with(&grass.parts[0].vertices), "{}", sort.name());
            }
            if sort.is_in(&picture) {
                assert!(drawn.chunks_exact(4).filter(|pixel| pixel[3] > 0).count() > 500, "{}: nothing is drawn", sort.name());
            }
            if let Ok(folder) = std::env::var("GEN6_GRASS_PICTURES") {
                std::fs::write(format!("{folder}/{}.rgba", sort.name()), &drawn).unwrap();
            }
            editor.stamp_grass(Some(&tile), 3, 3, 0.0).unwrap_or_else(|e| panic!("{}: {e}", sort.name()));
            let file = export(&tile, &picture).unwrap();
            let read = crate::gltf_import::read_triangles(&file).unwrap();
            let back = build(&sample(&dir, Sort::Grass).unwrap(), &read).unwrap_or_else(|e| panic!("{}: {e}", sort.name()));
            assert_eq!(back.parts[0].indices.len(), tile.parts.iter().map(|p| p.indices.len()).sum::<usize>(), "{}", sort.name());
        }
        // A block without grass shows the sorts too.
        for sort in Sort::all() {
            let drawn = super::picture(&dir, sort, &sample(&dir, sort).unwrap(), None, &HashMap::new(), 240).unwrap();
            assert!(drawn.chunks_exact(4).filter(|pixel| pixel[3] > 0).count() > 500, "{}: nothing is drawn without a block", sort.name());
        }
        // The ash grass is drawn with the picture of a scenery that has ash.
        if Sort::all().contains(&Sort::Ash) {
            let scene = crate::data::load_scene(&dir, 72, None).unwrap();
            let picture = scene.textures.get(&Editor::new_from_game(&dir, 72).unwrap().grass_picture().unwrap()).unwrap();
            assert!(Sort::Ash.is_in(picture));
            let drawn = crate::thumb::render(&preview(&sample(&dir, Sort::Ash).unwrap(), &picture.name).unwrap(), &scene.textures, 240);
            assert!(drawn.chunks_exact(4).filter(|pixel| pixel[3] > 0).count() > 500, "the ash grass is not drawn");
            if let Ok(folder) = std::env::var("GEN6_GRASS_PICTURES") {
                std::fs::write(format!("{folder}/Ash grass.rgba"), &drawn).unwrap();
            }
        }
        // A grass that is put on a tile with grass takes its place.
        let on_tile = |editor: &Editor, column: usize, row: usize| -> usize {
            let inside = |x: f32, at: usize| ((x + 360.0) / TILE).floor() as usize == at;
            editor.meshes().iter().filter(|(_, m)| crate::editor::is_grass_material(&m.material)).map(|(_, m)| m.indices.chunks_exact(3).filter(|t| {
                let mean = |a: usize| t.iter().map(|&i| m.positions[i as usize][a]).sum::<f32>() / 3.0;
                inside(mean(0), column) && inside(mean(2), row)
            }).count()).sum()
        };
        let mut editor = Editor::new_from_game(&dir, block).unwrap();
        let (column, row) = (0..40).flat_map(|r| (0..40).map(move |c| (c, r))).find(|&(c, r)| on_tile(&editor, c, r) > 0).unwrap();
        let flowers = sample(&dir, Sort::Yellow).unwrap();
        editor.stamp_grass(Some(&flowers), column, row, 0.0).unwrap();
        assert_eq!(on_tile(&editor, column, row), flowers.parts.iter().map(|p| p.indices.len()).sum::<usize>() / 3, "the grass of before stays");
        // The picture that is written again is read as it was (its kind loses a little).
        let tileset = scene.tileset.unwrap();
        let (pack, _) = crate::data::tileset_pack(&dir, tileset).unwrap();
        let (_, parts) = gen6_core::bundle::split(&pack).unwrap();
        let made = replace_picture(parts[crate::data::TILESET_PICTURES], &picture).unwrap();
        let read = crate::bch::Bch::parse(&made).unwrap().textures().unwrap().into_iter().find(|t| t.name == picture.name).unwrap();
        let apart: u64 = read.rgba.iter().zip(&picture.rgba).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
        assert!(apart / (picture.rgba.len() as u64) < 6, "{}", apart / picture.rgba.len() as u64);
    }
}
