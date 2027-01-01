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

//! Ponds, as in the game: the ground of a tile goes one level down (the walls are the ones of the cliffs), the water
//! of the game is laid a little under the banks, and the tile is a tile of water, which one crosses with Surf.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::cliff::{ground_zero, is_path_x_y, LEVEL};
use super::{Cluster, Editor, Instance};
use crate::edit::{reshape, EditableBlock, Portable, PortablePart, NO_ORIGIN};

const WATER_MARK: (usize, usize) = (NO_ORIGIN, 7);
/// How far the surface is above the bed: about half a level under the banks, as in most ponds of the game. No water
/// of the game has this very height: it says which water is of this tool.
const ABOVE_BED: f32 = 8.9375;
/// How far under the surface the second layer of X and Y is (its waves).
const UNDER: f32 = 0.5;
/// The kind of the ground of a tile of water.
const WATER_KIND: u32 = 0x3D;

/// A layer of water of the game: the block that has it, its material, how far under the surface it is, and the color of
/// its vertices.
struct Layer {
    block: usize,
    material: &'static str,
    under: f32,
    color: [u8; 4],
}

fn layers() -> &'static [Layer] {
    if gen6_core::game::Game::current().is_x_y() {
        // The waves, then the blue water that one sees them through.
        &[Layer { block: 50, material: "bm_w_river_1", under: UNDER, color: [255; 4] }, Layer { block: 34, material: "bm_w_mizu", under: 0.0, color: [0, 242, 255, 255] }]
    } else {
        &[Layer { block: 7, material: "water1", under: 0.0, color: [0, 137, 215, 200] }]
    }
}

/// The pictures of the water.
pub fn water_pictures() -> &'static [&'static str] {
    if gen6_core::game::Game::current().is_x_y() {
        &["bm_w_river.1", "bm_w_mizu"]
    } else {
        &["chip_river_a", "chip_river_b"]
    }
}

/// The places of the pictures of a vertex: where they are in its bytes.
fn picture_places(layout: &str) -> Vec<usize> {
    let mut at = 0;
    let mut places = Vec::new();
    for code in layout.rsplit(':').next().unwrap_or("").trim_matches(['[', ']']).split(',').filter_map(|c| c.trim().parse::<u32>().ok()) {
        match code {
            11 => at += 12,
            7 => {
                places.push(at);
                at += 8;
            }
            _ => at += 4,
        }
    }
    places
}

fn float(bytes: &[u8], at: usize) -> f32 {
    f32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// The water of the game, ready to be laid: one part for each layer, with one triangle that says how its pictures lie.
pub fn water_piece(arc_dir: &str) -> Result<Portable, String> {
    let mut piece: Option<Portable> = None;
    for layer in layers() {
        let donor = Editor::new_from_game(arc_dir, layer.block)?;
        let missing = || format!("the water {} is not in the block {}", layer.material, layer.block);
        let (index, (_, mesh)) = donor.original.meshes.iter().enumerate().find(|(_, (part, m))| *part == 1 && m.material == layer.material).ok_or_else(missing)?;
        // A triangle that has a surface, seen from above.
        let first = mesh
            .indices
            .chunks_exact(3)
            .find(|t| {
                let [a, b, c] = [0, 1, 2].map(|k| mesh.positions[t[k] as usize]);
                ((b[0] - a[0]) * (c[2] - a[2]) - (c[0] - a[0]) * (b[2] - a[2])).abs() > 1.0
            })
            .ok_or_else(missing)?
            .iter()
            .map(|&i| i as usize)
            .collect::<Vec<_>>();
        let one = donor.original.portable((NO_ORIGIN, 0), &[(index, first)], [0.0; 3], [0.0; 3])?;
        match &mut piece {
            Some(piece) => piece.parts.extend(one.parts),
            None => piece = Some(one),
        }
    }
    let mut piece = piece.ok_or("this game has no water")?;
    piece.origin = WATER_MARK;
    Ok(piece)
}

/// The layer of one material over some tiles (with the height of their surface).
fn lay(like: &PortablePart, layer: &Layer, tiles: &[((usize, usize), f32)]) -> Result<PortablePart, String> {
    let (stride, place) = (like.stride, like.position_inside);
    let corners: Vec<&[u8]> = like.vertices.chunks_exact(stride).take(3).collect();
    let [a, b, c] = [0, 1, 2].map(|i| corners.get(i).map(|v| (float(v, place), float(v, place + 8), *v)));
    let (Some(a), Some(b), Some(c)) = (a, b, c) else { return Err("the water has no triangle".into()) };
    let area = (b.0 - a.0) * (c.1 - a.1) - (c.0 - a.0) * (b.1 - a.1);
    let places = picture_places(&like.layout);
    let (mut vertices, mut indices) = (Vec::new(), Vec::new());
    for (number, &((column, row), surface)) in tiles.iter().enumerate() {
        let (x0, z0) = (-360.0 + 18.0 * column as f32, -360.0 + 18.0 * row as f32);
        for (x, z) in [(x0, z0), (x0 + 18.0, z0), (x0, z0 + 18.0), (x0 + 18.0, z0 + 18.0)] {
            let mut vertex = a.2.to_vec();
            for (at, value) in [(place, x), (place + 4, surface - layer.under), (place + 8, z)] {
                vertex[at..at + 4].copy_from_slice(&value.to_le_bytes());
            }
            // The pictures go on as in the block of the water: each of their numbers is a plane over the map.
            let (s, t) = (((x - a.0) * (c.1 - a.1) - (c.0 - a.0) * (z - a.1)) / area, ((b.0 - a.0) * (z - a.1) - (x - a.0) * (b.1 - a.1)) / area);
            for at in places.iter().flat_map(|&p| [p, p + 4]) {
                let value = float(a.2, at) + s * (float(b.2, at) - float(a.2, at)) + t * (float(c.2, at) - float(a.2, at));
                vertex[at..at + 4].copy_from_slice(&value.to_le_bytes());
            }
            if like.layout.contains("13]") {
                vertex[stride - 4..].copy_from_slice(&layer.color);
            }
            vertices.extend(vertex);
        }
        let first = 4 * number as u32;
        indices.extend([0, 2, 1, 1, 2, 3].map(|i| first + i));
    }
    Ok(PortablePart { vertices, indices, ..like.clone() })
}

/// True for the height of a vertex of water of this tool, and for its surface.
fn ours(y: f32) -> bool {
    let above = (y - ground_zero()).rem_euclid(LEVEL);
    (above - ABOVE_BED).abs() < 0.001 || (above - (ABOVE_BED - UNDER)).abs() < 0.001
}

fn is_surface(y: f32) -> bool {
    ((y - ground_zero()).rem_euclid(LEVEL) - ABOVE_BED).abs() < 0.001
}

/// Takes the water of the tool out of a block that was saved, to keep it as the object that the tool draws again.
pub(super) fn take_saved(original: &mut EditableBlock) -> Result<Option<Portable>, String> {
    let mut groups = Vec::new();
    for (index, (part, mesh)) in original.meshes.iter().enumerate() {
        if *part == 1 && layers().iter().any(|l| l.material == mesh.material) {
            let used: std::collections::BTreeSet<usize> = mesh.indices.iter().map(|&i| i as usize).filter(|&i| mesh.positions.get(i).is_some_and(|p| ours(p[1]))).collect();
            if !used.is_empty() {
                groups.push((index, used.into_iter().collect::<Vec<_>>()));
            }
        }
    }
    if groups.is_empty() {
        return Ok(None);
    }
    let mut saved = original.portable(WATER_MARK, &groups, [0.0; 3], [0.0; 3])?;
    saved.origin = WATER_MARK;
    for (index, vertices) in &groups {
        original.delete_group(*index, vertices)?;
    }
    Ok(Some(saved))
}

impl Editor {
    /// True for the object of the water of this tool.
    pub(super) fn cluster_is_water(&self, cluster: usize) -> bool {
        self.clusters.get(cluster).is_some_and(|c| c.foreign.as_ref().is_some_and(|o| o.origin == WATER_MARK))
    }

    /// The tiles of the ponds, with the height of their surface.
    pub fn water_tiles(&self) -> HashMap<(usize, usize), f32> {
        let mut tiles = HashMap::new();
        for instance in self.instances.iter().filter(|i| !i.deleted && self.cluster_is_water(i.cluster)) {
            let Some(object) = &self.clusters[instance.cluster].foreign else { continue };
            for part in &object.parts {
                for vertex in part.vertices.chunks_exact(part.stride) {
                    let [x, y, z] = [0, 4, 8].map(|k| float(vertex, part.position_inside + k));
                    // The first corner of each tile.
                    if is_surface(y) {
                        let (column, row) = (((x + 360.0) / 18.0).round() as usize, ((z + 360.0) / 18.0).round() as usize);
                        let found = tiles.entry((column, row)).or_insert((0u8, y));
                        found.0 += 1;
                    }
                }
            }
        }
        // A tile has its first corner and the three that it shares: it is the one whose four corners are there.
        let all: HashSet<(usize, usize)> = tiles.keys().copied().collect();
        tiles
            .into_iter()
            .filter(|&((c, r), _)| [(c + 1, r), (c, r + 1), (c + 1, r + 1)].iter().all(|k| all.contains(k)))
            .map(|(k, v)| (k, v.1))
            .collect()
    }

    /// Makes the water the one of these tiles, each at the height of its bed.
    fn set_water(&mut self, water: &Portable, tiles: &HashSet<(usize, usize)>) -> Result<(), String> {
        let levels = self.tile_levels();
        let mut list: Vec<((usize, usize), f32)> = tiles.iter().map(|&(c, r)| ((c, r), levels[r * self.grid.0 + c] as f32 * LEVEL + ground_zero() + ABOVE_BED)).collect();
        list.sort_by_key(|t| (t.0 .1, t.0 .0));
        let mut parts = Vec::new();
        if !list.is_empty() {
            for (like, layer) in water.parts.iter().zip(layers()) {
                // The mesh is made like the one that the block has for this water. A block without it takes the
                // form of a ground with one picture, which most blocks have: the water of the game uses one place in
                // its pictures.
                let known = self.original.meshes.iter().find(|(part, m)| *part == 1 && m.material == layer.material).map(|(_, m)| m.places.layout.clone());
                let shaped = reshape(like, known.as_deref().unwrap_or(super::soft::LAYOUT)).ok_or("the water cannot take the form of the block")?;
                parts.push(lay(&shaped, layer, &list)?);
            }
        }
        let old: Vec<bool> = (0..self.clusters.len()).map(|c| self.cluster_is_water(c)).collect();
        let cluster = (!parts.is_empty()).then(|| {
            let object = Portable { origin: WATER_MARK, low: [0.0; 3], high: [0.0; 3], parts };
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

    /// Moves the ground of tiles by one level, each from its own level. Returns the tiles that moved.
    fn dig(&mut self, wall: &Portable, cells: &HashSet<(usize, usize)>, step: i32) -> Result<HashSet<(usize, usize)>, String> {
        // The heights are read in the built block: it follows each step, also in the middle of a drag.
        let width = self.grid.0;
        self.refresh_built()?;
        let before = self.tile_levels();
        let mut by_level: BTreeMap<i32, HashSet<(usize, usize)>> = BTreeMap::new();
        for &(c, r) in cells {
            by_level.entry(before[r * width + c]).or_default().insert((c, r));
        }
        for (level, cells) in by_level {
            self.set_level(wall, &cells, level + step, None)?;
            self.refresh_built()?;
        }
        let after = self.tile_levels();
        Ok(cells.iter().copied().filter(|&(c, r)| after[r * width + c] != before[r * width + c]).collect())
    }

    /// Builds the block now when the changes of a group wait for its end.
    fn refresh_built(&mut self) -> Result<(), String> {
        if self.deferred {
            self.rebuild()?;
        }
        Ok(())
    }

    /// True when a path of X and Y lies over the middle of the tile: it is a model of its own, which a pond would leave
    /// in the air.
    fn under_a_path(&self, column: usize, row: usize) -> bool {
        let (x, z) = (-360.0 + 18.0 * (column as f32 + 0.5), -360.0 + 18.0 * (row as f32 + 0.5));
        self.built.meshes.iter().filter(|(part, m)| *part == 1 && is_path_x_y(&m.material)).any(|(_, m)| {
            m.indices.chunks_exact(3).any(|t| {
                let [a, b, c] = [0, 1, 2].map(|k| m.positions.get(t[k] as usize).copied().unwrap_or([0.0; 3]));
                let area = (b[0] - a[0]) * (c[2] - a[2]) - (c[0] - a[0]) * (b[2] - a[2]);
                let u = ((x - a[0]) * (c[2] - a[2]) - (c[0] - a[0]) * (z - a[2])) / area;
                let v = ((b[0] - a[0]) * (z - a[2]) - (x - a[0]) * (b[2] - a[2])) / area;
                area.abs() > 1.0 && u >= 0.0 && v >= 0.0 && u + v <= 1.0
            })
        })
    }

    /// Makes ponds of tiles. `wall` is the wall of [`super::wall_piece`], `water` the one of [`water_piece`], `value`
    /// the value of a tile of water. Returns the number of tiles of water of the block.
    pub fn paint_water(&mut self, wall: &Portable, water: &Portable, cells: &[(usize, usize)], value: u32) -> Result<usize, String> {
        let (width, height) = self.grid;
        let mut tiles: HashSet<(usize, usize)> = self.water_tiles().into_keys().collect();
        let new: HashSet<(usize, usize)> = cells.iter().copied().filter(|&(c, r)| c < width && r < height && !tiles.contains(&(c, r)) && !self.under_a_path(c, r)).collect();
        tiles.extend(self.dig(wall, &new, -1)?);
        self.set_water(water, &tiles)?;
        // The walls block the tiles at their foot, which are in the water.
        for &(column, row) in &tiles {
            self.paint(column, row, 1, value);
        }
        Ok(tiles.len())
    }

    /// Fills ponds again. `plain` is the value of a plain tile. Returns the tiles that had water.
    pub fn erase_water(&mut self, wall: &Portable, water: &Portable, cells: &HashSet<(usize, usize)>, plain: u32) -> Result<HashSet<(usize, usize)>, String> {
        let mut tiles: HashSet<(usize, usize)> = self.water_tiles().into_keys().collect();
        let gone: HashSet<(usize, usize)> = tiles.intersection(cells).copied().collect();
        if gone.is_empty() {
            return Ok(gone);
        }
        let value = tiles.iter().next().map(|&(c, r)| self.tiles[r * self.grid.0 + c]);
        tiles.retain(|t| !gone.contains(t));
        self.set_water(water, &tiles)?;
        self.dig(wall, &gone, 1)?;
        for &(column, row) in &gone {
            self.paint(column, row, 1, plain);
        }
        for &(column, row) in &tiles {
            if let Some(value) = value {
                self.paint(column, row, 1, value);
            }
        }
        Ok(gone)
    }
}

/// The value that the game gives to its tiles of water.
pub fn water_value(arc_dir: &str) -> Result<u32, String> {
    let found = crate::data::attribute_values(arc_dir)?.into_iter().map(|v| v.0).find(|v| v >> 24 == WATER_KIND);
    found.ok_or_else(|| "the game has no tile of water".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pond_is_dug_saved_and_filled_again() {
        let Ok(dir) = std::env::var("GEN6_DUMP") else { return };
        // The dump tells the game, and so the numbers of the archives.
        gen6_core::Dump::open(&dir).unwrap();
        let (wall, water, value) = (super::super::wall_piece(&dir).unwrap(), water_piece(&dir).unwrap(), water_value(&dir).unwrap());
        // Flat grass, as for the cliffs.
        let (column, row) = if gen6_core::game::Game::current().is_x_y() { (22, 31) } else { (6, 19) };
        let cells: Vec<(usize, usize)> = (column..column + 3).flat_map(|c| (row..row + 3).map(move |r| (c, r))).collect();
        let mut editor = Editor::new_from_game(&dir, 4).unwrap();
        let width = editor.grid.0;
        let low = editor.tile_levels()[(row + 1) * width + column + 1];
        assert_eq!(editor.grouped(|e| e.paint_water(&wall, &water, &cells, value).map(|n| assert_eq!(n, 9))), Ok(()));
        assert_eq!(editor.water_tiles().len(), 9);
        assert!(cells.iter().all(|&(c, r)| editor.tiles[r * width + c] == value && editor.tile_levels()[r * width + c] == low - 1));
        let file = std::env::temp_dir().join(format!("gen6_water_{}.bin", std::process::id()));
        std::fs::write(&file, editor.built.to_bytes().unwrap()).unwrap();
        let mut again = Editor::from_block(EditableBlock::from_file(&file, 4).unwrap(), &dir, false).unwrap();
        assert_eq!(again.water_tiles().len(), 9);
        let all: HashSet<(usize, usize)> = cells.iter().copied().collect();
        let plain = 0x20;
        again.grouped(|e| e.erase_water(&wall, &water, &all, plain).map(|g| assert_eq!(g.len(), 9))).unwrap();
        assert!(again.water_tiles().is_empty());
        assert!(cells.iter().all(|&(c, r)| again.tile_levels()[r * width + c] == low));
        let _ = std::fs::remove_file(&file);
    }
}
