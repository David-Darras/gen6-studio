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

//! The soft dirt path: a layer of dirt on the ground whose opacity goes down toward its sides, so that it melts into
//! the grass. It is one object of the block, made again from its tiles at each change.

use std::collections::{BTreeMap, HashSet};

use super::{Cluster, Editor, Instance};
use crate::edit::{EditableBlock, Portable, PortablePart, NO_ORIGIN};

/// The material of the layer, made from the one of the dirt of the game.
const MATERIAL: &str = "gen6_soil";
/// The dirt of the game that gives its material and its picture.
fn donor_material() -> &'static str {
    if gen6_core::game::Game::current().is_x_y() {
        "su_michi01"
    } else {
        "chip_soil"
    }
}
/// The picture of the dirt.
pub fn soft_picture() -> &'static str {
    if gen6_core::game::Game::current().is_x_y() {
        "su_michi01"
    } else {
        "chip_soil_a"
    }
}
/// A block that has this dirt.
fn donor_block() -> usize {
    if gen6_core::game::Game::current().is_x_y() {
        88
    } else {
        4
    }
}
/// The group of drawing of what shows the picture behind it: the game draws it after the ground.
pub(super) const SEE_THROUGH: usize = 1;
const SOFT_MARK: (usize, usize) = (NO_ORIGIN, 5);
/// How a vertex of the layer is made: a position, a place in the picture, a color.
pub(super) const LAYOUT: &str = "24:[0, 1, 2]:[11, 7, 13]";
/// The picture repeats every this many tiles.
const PICTURE_TILES: f32 = 4.0;
/// How far the layer is above the ground.
const LIFT: f32 = 0.3;
/// The side of a piece of the layer, in tiles, when the block has no mesh that takes it whole.
pub(super) const PIECE: usize = 7;

/// The dirt of the game, ready to be the layer: its material gets the name of the layer and mixes with the ground
/// by its opacity.
pub fn soft_piece(arc_dir: &str) -> Result<Portable, String> {
    let donor = Editor::new_from_game(arc_dir, donor_block())?;
    let (index, (_, mesh)) = donor
        .original
        .meshes
        .iter()
        .enumerate()
        .find(|(_, (part, m))| *part == 1 && m.material == donor_material() && m.places.layout == LAYOUT && !m.indices.is_empty())
        .ok_or("the dirt is not in the block that should have it")?;
    let first: Vec<usize> = mesh.indices[..3].iter().map(|&i| i as usize).collect();
    let mut piece = donor.original.portable((NO_ORIGIN, 0), &[(index, first)], [0.0; 3], [0.0; 3])?;
    let part = &mut piece.parts[0];
    if part.layout != LAYOUT {
        return Err("the dirt of the game is not made as expected".into());
    }
    let blob = part.blob.as_mut().ok_or("the material of the dirt cannot be copied")?;
    crate::bch_edit::rename_material(blob, MATERIAL);
    crate::bch_edit::mix_by_opacity(blob)?;
    part.material = MATERIAL.to_string();
    part.group = SEE_THROUGH;
    piece.origin = SOFT_MARK;
    Ok(piece)
}

/// Takes the layer out of a block that was saved, to keep it as the object that the tool draws again.
pub(super) fn take_saved(original: &mut EditableBlock) -> Result<Option<Portable>, String> {
    let mut groups = Vec::new();
    for (index, (part, mesh)) in original.meshes.iter().enumerate() {
        if *part == 1 && mesh.material == MATERIAL && !mesh.indices.is_empty() {
            let used: std::collections::BTreeSet<usize> = mesh.indices.iter().map(|&i| i as usize).collect();
            groups.push((index, used.into_iter().collect::<Vec<_>>()));
        }
    }
    if groups.is_empty() {
        return Ok(None);
    }
    let mut saved = original.portable(SOFT_MARK, &groups, [0.0; 3], [0.0; 3])?;
    saved.origin = SOFT_MARK;
    for (index, vertices) in &groups {
        original.delete_group(*index, vertices)?;
    }
    Ok(Some(saved))
}

/// A number from 0 to 1 that depends only on the place: the same path always has the same ragged sides.
pub(super) fn ragged(x: usize, z: usize, salt: u32) -> f32 {
    let mut n = (x as u32).wrapping_mul(0x9E37_79B1) ^ (z as u32).wrapping_mul(0x85EB_CA77) ^ salt;
    n ^= n >> 15;
    n = n.wrapping_mul(0x2C1B_3C6D);
    n ^= n >> 13;
    (n & 0xffff) as f32 / 65535.0
}

/// The vertices and the triangles of the layer, for the tiles of one piece of the block. A point is named in half
/// tiles.
struct Shape<'a> {
    tiles: &'a HashSet<(usize, usize)>,
    grid: (usize, usize),
    vertices: Vec<u8>,
    indices: Vec<u32>,
    known: BTreeMap<(usize, usize), u32>,
}

impl Shape<'_> {
    /// The share of the tiles around a point that are of the path: 1 inside, 0 outside, between them on a side.
    fn cover(&self, x: usize, z: usize) -> f32 {
        let along = |v: usize, len: usize| if v % 2 == 1 { vec![v / 2] } else { [(v / 2).checked_sub(1), Some(v / 2)].into_iter().flatten().filter(|&t| t < len).collect() };
        let (columns, rows) = (along(x, self.grid.0), along(z, self.grid.1));
        let count = columns.len() * rows.len();
        let inside = columns.iter().flat_map(|&c| rows.iter().map(move |&r| (c, r))).filter(|t| self.tiles.contains(t)).count();
        inside as f32 / count.max(1) as f32
    }

    fn vertex(&mut self, x: usize, z: usize, ground: &impl Fn(f32, f32) -> f32) -> u32 {
        if let Some(&known) = self.known.get(&(x, z)) {
            return known;
        }
        let cover = self.cover(x, z);
        let side = cover > 0.0 && cover < 1.0;
        let opacity = if side { (cover + (ragged(x, z, 1) - 0.5) * 0.6).clamp(0.05, 0.95) } else { cover };
        // The sides move a little, so that they are not the lines of the grid.
        let shift = |salt: u32, at: usize, end: usize| if side && at > 0 && at < end { (ragged(x, z, salt) - 0.5) * 6.0 } else { 0.0 };
        let px = -360.0 + 9.0 * x as f32 + shift(2, x, 2 * self.grid.0);
        let pz = -360.0 + 9.0 * z as f32 + shift(3, z, 2 * self.grid.1);
        // The height between the corners of the tile.
        let (fx, fz) = (x as f32 / 2.0, z as f32 / 2.0);
        let (ax, az) = (fx.fract(), fz.fract());
        let at = |i: f32, j: f32| ground(i, j);
        let top = at(fx.floor(), fz.floor()) * (1.0 - ax) + at(fx.ceil(), fz.floor()) * ax;
        let bottom = at(fx.floor(), fz.ceil()) * (1.0 - ax) + at(fx.ceil(), fz.ceil()) * ax;
        let height = top * (1.0 - az) + bottom * az + LIFT;
        let number = self.known.len() as u32;
        for value in [px, height, pz, px / (18.0 * PICTURE_TILES), -pz / (18.0 * PICTURE_TILES)] {
            self.vertices.extend_from_slice(&value.to_le_bytes());
        }
        self.vertices.extend_from_slice(&[255, 255, 255, (opacity * 255.0).round() as u8]);
        self.known.insert((x, z), number);
        number
    }

    /// The four squares of half a tile of a tile, where the layer shows.
    fn tile(&mut self, column: usize, row: usize, ground: &impl Fn(f32, f32) -> f32) {
        for (x, z) in [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(i, j)| (2 * column + i, 2 * row + j)) {
            let corners = [(x, z), (x + 1, z), (x, z + 1), (x + 1, z + 1)];
            if corners.iter().all(|&(i, j)| self.cover(i, j) == 0.0) {
                continue;
            }
            let [a, b, c, d] = corners.map(|(i, j)| self.vertex(i, j, ground));
            self.indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
}

/// The layer of the tiles of the path, as the parts of one object. With `whole`, one part for all the block.
fn layer(like: &PortablePart, tiles: &HashSet<(usize, usize)>, grid: (usize, usize), whole: bool, ground: &impl Fn(f32, f32) -> f32) -> Vec<PortablePart> {
    let side = if whole { grid.0.max(grid.1) } else { PIECE };
    let mut parts = Vec::new();
    for top in (0..grid.1).step_by(side) {
        for left in (0..grid.0).step_by(side) {
            let mut shape = Shape { tiles, grid, vertices: Vec::new(), indices: Vec::new(), known: BTreeMap::new() };
            for row in top..(top + side).min(grid.1) {
                for column in left..(left + side).min(grid.0) {
                    shape.tile(column, row, ground);
                }
            }
            if !shape.indices.is_empty() {
                parts.push(PortablePart { layout: LAYOUT.to_string(), stride: 24, position_inside: 0, normal_inside: None, vertices: shape.vertices, indices: shape.indices, ..like.clone() });
            }
        }
    }
    parts
}

impl Editor {
    /// True for the object of the soft path, of a floor or of the water: it is not picked nor marked as an object.
    pub fn cluster_is_soft(&self, cluster: usize) -> bool {
        self.cluster_is_floor(cluster) || self.cluster_is_water(cluster) || self.cluster_is_dirt(cluster)
    }

    fn cluster_is_dirt(&self, cluster: usize) -> bool {
        self.clusters.get(cluster).is_some_and(|c| c.foreign.as_ref().is_some_and(|o| o.origin == SOFT_MARK))
    }

    /// The tiles of the soft path of the block: the ones whose middle is fully covered.
    pub fn soft_tiles(&self) -> HashSet<(usize, usize)> {
        let mut tiles = HashSet::new();
        for (part, mesh) in self.meshes() {
            if *part != 1 || mesh.material != MATERIAL {
                continue;
            }
            for &i in &mesh.indices {
                let (Some(p), Some(color)) = (mesh.positions.get(i as usize), mesh.colors.get(i as usize)) else { continue };
                let (x, z) = ((p[0] + 360.0) / 18.0 - 0.5, (p[2] + 360.0) / 18.0 - 0.5);
                if color[3] == 255 && (x - x.round()).abs() < 0.01 && (z - z.round()).abs() < 0.01 && x >= 0.0 && z >= 0.0 {
                    tiles.insert((x.round() as usize, z.round() as usize));
                }
            }
        }
        tiles
    }

    /// Makes the soft path the one of these tiles. `piece` is the dirt of [`soft_piece`], `ground` the height of a
    /// corner of the tiles.
    pub fn set_soft_path(&mut self, piece: &Portable, tiles: &HashSet<(usize, usize)>, ground: impl Fn(f32, f32) -> f32) -> Result<(), String> {
        let like = piece.parts.first().ok_or("the dirt has no vertices")?;
        // One mesh for all the path when the block has a mesh that can hold it, else several small ones.
        let whole = self.original.meshes.iter().any(|(part, m)| *part == 1 && m.places.layout == LAYOUT && m.places.index_width == 2);
        let parts = layer(like, tiles, self.grid, whole, &ground);
        let old: Vec<bool> = (0..self.clusters.len()).map(|c| self.cluster_is_dirt(c)).collect();
        let cluster = (!parts.is_empty()).then(|| {
            let object = Portable { origin: SOFT_MARK, low: [0.0; 3], high: [0.0; 3], parts };
            self.clusters.push(Cluster { parts: Vec::new(), low: object.low, high: object.high, foreign: Some(object) });
            self.clusters.len() - 1
        });
        self.change(|v| {
            for i in v.iter_mut() {
                if old.get(i.cluster) == Some(&true) {
                    i.deleted = true;
                }
            }
            if let Some(cluster) = cluster {
                v.push(Instance { cluster, offset: [0.0; 3], yaw: 0.0, scale: crate::edit::ONE, copy: true, deleted: false, only: None, replaces: None });
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(from: usize, to: usize) -> HashSet<(usize, usize)> {
        (from..to).flat_map(|c| (from..to).map(move |r| (c, r))).collect()
    }

    #[test]
    fn the_path_fades_toward_its_sides() {
        let tiles = square(2, 4);
        let shape = Shape { tiles: &tiles, grid: (8, 8), vertices: Vec::new(), indices: Vec::new(), known: BTreeMap::new() };
        // The middle of a tile of the path, the middle of its side, and the middle of the tile beside it.
        assert_eq!((shape.cover(5, 5), shape.cover(4, 5), shape.cover(3, 5)), (1.0, 0.5, 0.0));
    }

    #[test]
    fn the_path_is_drawn_saved_and_found_again() {
        let Ok(dir) = std::env::var("GEN6_DUMP") else { return };
        // The dump tells the game, and so the numbers of the archives.
        gen6_core::Dump::open(&dir).unwrap();
        let piece = soft_piece(&dir).unwrap();
        let mut editor = Editor::new_from_game(&dir, donor_block()).unwrap();
        let tiles = square(10, 14);
        editor.set_soft_path(&piece, &tiles, |_, _| 0.0).unwrap();
        assert_eq!(editor.soft_tiles(), tiles);
        for part in [1] {
            let problems = editor.built.problems(part);
            assert!(problems.is_empty(), "{problems:?}");
        }
        let file = std::env::temp_dir().join("gen6_soft_path.bin");
        std::fs::write(&file, editor.built.to_bytes().unwrap()).unwrap();
        let again = EditableBlock::from_file(&file, donor_block()).unwrap();
        let mut again = Editor::from_block(again, &dir, false).unwrap();
        // Opening and saving again does not make the block grow.
        let size = again.built.compacted_pack().unwrap().len();
        std::fs::write(&file, again.built.to_bytes().unwrap()).unwrap();
        let third = Editor::from_block(EditableBlock::from_file(&file, donor_block()).unwrap(), &dir, false).unwrap();
        assert_eq!(third.built.compacted_pack().unwrap().len(), size);
        // The order of drawing of each object is the number of its group.
        let written = third.built.compacted_pack().unwrap();
        let (start, end) = gen6_core::bundle::ranges(&written).unwrap()[1];
        let part = &written[start..end];
        let word = |at: usize| u32::from_le_bytes([part[at], part[at + 1], part[at + 2], part[at + 3]]) as usize;
        let content = word(8);
        let header = content + word(content + word(content));
        for object in 0..word(header + 0x44) {
            let at = content + word(header + 0x40) + 56 * object;
            let group = (0..4).find(|g| (content + word(header + 0x48 + 8 * g)..content + word(header + 0x4c + 8 * g)).contains(&at)).unwrap();
            assert_eq!(word(at + 4) >> 24, group, "object {object}");
        }
        assert_eq!(again.soft_tiles(), tiles);
        // The layer mixes by its opacity, and the game draws it after the ground.
        let model = gen6_core::model::parse_model(&again.built.part(1)).unwrap();
        let state = model.materials.iter().find(|m| m.name == MATERIAL).unwrap().state;
        assert!(state.blend && (state.color_source, state.color_destination) == (6, 7), "{state:?}");
        assert!(again.meshes().iter().all(|(_, m)| m.material != MATERIAL || m.group == SEE_THROUGH));
        // Fewer tiles: the path of before goes.
        let less = square(10, 12);
        again.set_soft_path(&piece, &less, |_, _| 0.0).unwrap();
        assert_eq!(again.soft_tiles(), less);
        // The mesh of before is empty now: it is written with one triangle, never with none.
        let written = again.built.compacted_pack().unwrap();
        for range in [1, 5].map(|p| gen6_core::bundle::ranges(&written).unwrap()[p]) {
            let part = &written[range.0..range.1];
            if part.starts_with(b"BCH\0") {
                assert!(crate::bch::Bch::parse(part).unwrap().meshes().unwrap().iter().all(|m| !m.indices.is_empty()));
            }
        }
        let _ = std::fs::remove_file(&file);
    }
}
