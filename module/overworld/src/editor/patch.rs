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

//! A piece of terrain: a rectangle of tiles with their ground, their kind, their tall grass and the objects that stand on
//! them. It is copied from a block and pasted in this block or in another one, as it is or turned by quarter turns.
//!
//! A raise or a drop made with the height tool is not copied: the ground comes at its height in the game.

use super::*;

const SIDE: f32 = 18.0;
/// Where the first tile of a block starts, on both axes.
const EDGE: f32 = -360.0;

/// A thing of the patch: a piece of ground or an object.
#[derive(Clone)]
struct Item {
    object: Portable,
    /// The point of the object (x and z) that goes to `place`; the object turns around its own middle.
    anchor: [f32; 2],
    /// Where the anchor is, from the north west corner of the patch.
    place: [f32; 2],
    yaw: f32,
    scale: [f32; 3],
    /// How much higher than in the object.
    lift: f32,
    /// The tile (column, row) of the patch that a piece of ground takes the place of. None for an object.
    tile: Option<(usize, usize)>,
}

/// A copied piece of terrain.
#[derive(Clone)]
pub struct Patch {
    pub width: usize,
    pub height: usize,
    /// The kind of each tile, row after row.
    kinds: Vec<u32>,
    items: Vec<Item>,
    /// The height of the ground of the first tile that has some.
    level: f32,
}

fn is_grass(kind: u32) -> bool {
    (31..=37).contains(&(kind >> 24))
}

fn middle(object: &Portable) -> [f32; 2] {
    [(object.low[0] + object.high[0]) / 2.0, (object.low[2] + object.high[2]) / 2.0]
}

fn turned(yaw: f32, [x, z]: [f32; 2]) -> [f32; 2] {
    let (sin, cos) = yaw.sin_cos();
    [cos * x - sin * z, sin * x + cos * z]
}

const MAGIC: &[u8] = b"G6STAMP1";

/// Reads the numbers of a stamp one after the other; a file that is cut gives an error.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn bytes(&mut self, count: usize) -> Result<&'a [u8], String> {
        if count > self.0.len() {
            return Err("the stamp file is cut".into());
        }
        let (head, rest) = self.0.split_at(count);
        self.0 = rest;
        Ok(head)
    }

    fn number(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.bytes(4)?.try_into().unwrap_or_default()))
    }

    fn float(&mut self) -> Result<f32, String> {
        Ok(f32::from_bits(self.number()?))
    }
}

impl Patch {
    /// The bytes of a stamp file.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        let number = |out: &mut Vec<u8>, v: u32| out.extend_from_slice(&v.to_le_bytes());
        number(&mut out, self.width as u32);
        number(&mut out, self.height as u32);
        number(&mut out, self.level.to_bits());
        for &kind in &self.kinds {
            number(&mut out, kind);
        }
        number(&mut out, self.items.len() as u32);
        for item in &self.items {
            for v in [item.anchor[0], item.anchor[1], item.place[0], item.place[1], item.yaw, item.scale[0], item.scale[1], item.scale[2], item.lift] {
                number(&mut out, v.to_bits());
            }
            let (column, row) = item.tile.map_or((u32::MAX, u32::MAX), |(c, r)| (c as u32, r as u32));
            number(&mut out, column);
            number(&mut out, row);
            let object = item.object.to_bytes();
            number(&mut out, object.len() as u32);
            out.extend_from_slice(&object);
        }
        out
    }

    pub fn from_bytes(data: &[u8]) -> Result<Patch, String> {
        let mut reader = Reader(data.strip_prefix(MAGIC).ok_or("this is not a stamp file")?);
        let (width, height) = (reader.number()? as usize, reader.number()? as usize);
        // A block has 40 x 40 tiles.
        if width == 0 || height == 0 || width > 40 || height > 40 {
            return Err("the stamp file has a wrong size".into());
        }
        let level = reader.float()?;
        let kinds = (0..width * height).map(|_| reader.number()).collect::<Result<Vec<_>, _>>()?;
        let mut items = Vec::new();
        for _ in 0..reader.number()? {
            let mut v = [0.0; 9];
            for value in &mut v {
                *value = reader.float()?;
            }
            let (column, row) = (reader.number()?, reader.number()?);
            let length = reader.number()? as usize;
            let object = Portable::from_bytes(reader.bytes(length)?)?;
            let tile = (column != u32::MAX).then_some((column as usize, row as usize));
            if tile.is_some_and(|(c, r)| c >= width || r >= height) {
                return Err("the stamp file has a tile out of its size".into());
            }
            items.push(Item { object, anchor: [v[0], v[1]], place: [v[2], v[3]], yaw: v[4], scale: [v[5], v[6], v[7]], lift: v[8], tile });
        }
        Ok(Patch { width, height, kinds, items, level })
    }

    /// The patch turned by a quarter turn, clockwise seen from above.
    pub fn turned(&self) -> Patch {
        let (width, height) = (self.width, self.height);
        let mut kinds = vec![0; width * height];
        for row in 0..height {
            for column in 0..width {
                // The new patch has `height` columns.
                kinds[column * height + (height - 1 - row)] = self.kinds[row * width + column];
            }
        }
        let quarter = std::f32::consts::FRAC_PI_2;
        let items = self
            .items
            .iter()
            .map(|item| Item {
                place: [SIDE * height as f32 - item.place[1], item.place[0]],
                yaw: (item.yaw + quarter + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI,
                tile: item.tile.map(|(column, row)| (height - 1 - row, column)),
                ..item.clone()
            })
            .collect();
        Patch { width: height, height: width, kinds, items, level: self.level }
    }

    pub fn objects(&self) -> usize {
        self.items.iter().filter(|item| item.tile.is_none()).count()
    }
}

impl Editor {
    /// The piece of ground that each tile of the block shows, with its height.
    fn ground_items(&self) -> std::collections::HashMap<(usize, usize), (Item, f32)> {
        let (width, height) = self.grid;
        let tile_middle = |column: usize, row: usize| [EDGE + SIDE * (column as f32 + 0.5), EDGE + SIDE * (row as f32 + 0.5)];
        let mut found = std::collections::HashMap::new();
        for piece in self.tile_objects(false) {
            let at = |low: f32, high: f32| (((low + high) / 2.0 - EDGE) / SIDE).floor();
            let (column, row) = (at(piece.low[0], piece.high[0]), at(piece.low[2], piece.high[2]));
            if column < 0.0 || row < 0.0 || column as usize >= width || row as usize >= height {
                continue;
            }
            let cell = (column as usize, row as usize);
            let Ok(object) = self.portable_of_catalog(&piece, 0) else { continue };
            let level = (piece.low[1] + piece.high[1]) / 2.0;
            found.insert(cell, (Item { object, anchor: tile_middle(cell.0, cell.1), place: [0.0; 2], yaw: 0.0, scale: ONE, lift: 0.0, tile: Some(cell) }, level));
        }
        // What was put on a tile hides the ground of the block.
        for instance in self.instances.iter().filter(|i| !i.deleted) {
            let Some((column, row)) = instance.replaces.filter(|&(c, r)| c < width && r < height) else { continue };
            let Some(object) = self.clusters[instance.cluster].foreign.as_ref().filter(|o| !o.parts.is_empty() && !grass_only(o)) else { continue };
            let base = middle(object);
            let centre = tile_middle(column, row);
            let from_base = [centre[0] - instance.offset[0] - base[0], centre[1] - instance.offset[2] - base[1]];
            let back = turned(-instance.yaw, from_base);
            let level = (object.low[1] + object.high[1]) / 2.0 + instance.offset[1];
            let item = Item { object: object.clone(), anchor: [base[0] + back[0], base[1] + back[1]], place: [0.0; 2], yaw: instance.yaw, scale: instance.scale, lift: instance.offset[1], tile: Some((column, row)) };
            found.insert((column, row), (item, level));
        }
        found
    }

    /// Copies the tiles of a rectangle: its first column and row, then its size.
    pub fn copy_patch(&self, (column, row): (usize, usize), (wide, high): (usize, usize)) -> Result<Patch, String> {
        let (width, height) = self.grid;
        let (wide, high) = (wide.min(width.saturating_sub(column)), high.min(height.saturating_sub(row)));
        if wide == 0 || high == 0 {
            return Err("no tile is selected".into());
        }
        let corner = [EDGE + SIDE * column as f32, EDGE + SIDE * row as f32];
        let mut ground = self.ground_items();
        let mut items = Vec::new();
        let mut kinds = Vec::with_capacity(wide * high);
        let mut level = None;
        for r in 0..high {
            for c in 0..wide {
                kinds.push(self.tiles[(row + r) * width + column + c]);
                let Some((mut item, height_here)) = ground.remove(&(column + c, row + r)) else { continue };
                level.get_or_insert(height_here);
                item.place = [SIDE * (c as f32 + 0.5), SIDE * (r as f32 + 0.5)];
                item.tile = Some((c, r));
                items.push(item);
            }
        }
        for (i, instance) in self.instances.iter().enumerate() {
            if instance.deleted || instance.replaces.is_some() {
                continue;
            }
            if self.clusters[instance.cluster].foreign.as_ref().is_some_and(|o| o.parts.is_empty()) {
                continue;
            }
            let (low, high_point) = self.instance_bounds(i);
            let at = |k: usize| ((low[k] + high_point[k]) / 2.0 - corner[k / 2]) / SIDE;
            let (x, z) = (at(0), at(2));
            if x < 0.0 || z < 0.0 || x >= wide as f32 || z >= high as f32 {
                continue;
            }
            let object = self.portable_of(i)?;
            let base = middle(&object);
            let place = [base[0] + instance.offset[0] - corner[0], base[1] + instance.offset[2] - corner[1]];
            items.push(Item { object, anchor: base, place, yaw: instance.yaw, scale: instance.scale, lift: instance.offset[1], tile: None });
        }
        Ok(Patch { width: wide, height: high, kinds, items, level: level.unwrap_or(0.0) })
    }

    /// All the tiles of a kind get another one; the tall grass goes and comes with it. One step for the undo. The number of tiles.
    pub fn replace_kind(&mut self, from: u32, to: u32) -> Result<usize, String> {
        let width = self.grid.0;
        let cells: Vec<(usize, usize)> = self.tiles.iter().enumerate().filter(|&(_, &kind)| kind == from && from != to).map(|(i, _)| (i % width, i / width)).collect();
        if cells.is_empty() {
            return Ok(0);
        }
        let ground = self.ground_items();
        let grass = self.grass_sample();
        self.grouped(|editor| {
            for &(column, row) in &cells {
                let level = ground.get(&(column, row)).map_or(0.0, |(_, level)| *level);
                if is_grass(to) {
                    if let (false, Some(sample)) = (is_grass(from), &grass) {
                        editor.stamp_grass(Some(sample), column, row, level)?;
                    }
                } else if is_grass(from) {
                    editor.stamp_grass(None, column, row, level)?;
                }
                editor.paint(column, row, 1, to);
            }
            Ok(())
        })?;
        Ok(cells.len())
    }

    /// True when the block can show this object.
    fn takes(&self, object: &Portable) -> bool {
        // The block has its meshes, or it can get them: they come with their material.
        self.original.can_host(object).is_ok() || (self.has_layouts(object) && object.parts.iter().all(|part| part.blob.is_some()))
    }

    /// Puts a patch with its north west tile at (column, row), in place of what is there. What goes out of the block is left
    /// out. The patch stands on the height that the ground has there. One step for the undo. Gives the number of things that the block cannot
    /// show, and that stayed out.
    pub fn paste_patch(&mut self, patch: &Patch, (column, row): (usize, usize)) -> Result<usize, String> {
        let (width, height) = self.grid;
        if column >= width || row >= height {
            return Err("the place is out of the block".into());
        }
        let cells: std::collections::HashSet<(usize, usize)> = (row..(row + patch.height).min(height)).flat_map(|r| (column..(column + patch.width).min(width)).map(move |c| (c, r))).collect();
        let here = self.ground_items();
        let level = here.get(&(column, row)).map_or(patch.level, |(_, level)| *level);
        let rise = level - patch.level;
        let grass = self.grass_sample();
        let corner = [EDGE + SIDE * column as f32, EDGE + SIDE * row as f32];
        let clusters = self.clusters.len();
        let mut left_out = 0;
        let made = self.grouped(|editor| {
            editor.erase_tiles(&cells)?;
            let mut added = Vec::new();
            for item in &patch.items {
                let target = [corner[0] + item.place[0], corner[1] + item.place[1]];
                let replaces = match item.tile {
                    Some((c, r)) => {
                        let cell = (column + c, row + r);
                        if !cells.contains(&cell) {
                            continue;
                        }
                        Some(cell)
                    }
                    None => {
                        let inside = |v: f32, end: usize| v >= EDGE && v < EDGE + SIDE * end as f32;
                        if !inside(target[0], width) || !inside(target[1], height) {
                            continue;
                        }
                        None
                    }
                };
                if !editor.takes(&item.object) {
                    left_out += 1;
                    continue;
                }
                let base = middle(&item.object);
                let arm = turned(item.yaw, [base[0] - item.anchor[0], base[1] - item.anchor[1]]);
                let offset = [target[0] + arm[0] - base[0], item.lift + rise, target[1] + arm[1] - base[1]];
                let cluster = editor.clusters.len();
                editor.clusters.push(Cluster { parts: Vec::new(), low: item.object.low, high: item.object.high, foreign: Some(item.object.clone()) });
                added.push(Instance { cluster, offset, yaw: item.yaw, scale: item.scale, copy: true, deleted: false, only: None, replaces });
            }
            editor.change(|v| v.extend(added))?;
            for &(c, r) in &cells {
                let kind = patch.kinds[(r - row) * patch.width + (c - column)];
                let old = editor.tiles[r * width + c];
                if is_grass(kind) {
                    if let Some(sample) = &grass {
                        editor.stamp_grass(Some(sample), c, r, level)?;
                    }
                } else if is_grass(old) {
                    editor.stamp_grass(None, c, r, level)?;
                }
                editor.paint(c, r, 1, kind);
            }
            Ok(())
        });
        match made {
            Ok(()) => Ok(left_out),
            Err(message) => {
                self.clusters.truncate(clusters);
                Err(message)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(editor: &Editor, (column, row): (usize, usize), (wide, high): (usize, usize)) -> Vec<u32> {
        (row..row + high).flat_map(|r| (column..column + wide).map(move |c| (c, r))).map(|(c, r)| editor.tiles[r * editor.grid.0 + c]).collect()
    }

    #[test]
    fn a_kind_is_replaced_in_one_step() {
        let Ok(dir) = std::env::var("GEN6_DUMP") else { return };
        gen6_core::Dump::open(&dir).unwrap();
        let mut editor = (0..857).filter_map(|id| Editor::new_from_game(&dir, id).ok()).find(|e| e.tiles.iter().any(|&k| is_grass(k))).unwrap();
        let before = editor.tiles.clone();
        let grass = *before.iter().find(|&&k| is_grass(k)).unwrap();
        let count = before.iter().filter(|&&k| k == grass).count();
        assert_eq!(editor.replace_kind(grass, 0).unwrap(), count);
        assert!(!editor.tiles.contains(&grass));
        editor.undo().unwrap();
        assert_eq!(editor.tiles, before);
    }

    #[test]
    fn four_quarter_turns_give_the_patch_back() {
        let patch = Patch { width: 3, height: 2, kinds: (0..6).collect(), items: Vec::new(), level: 0.0 };
        let once = patch.turned();
        assert_eq!((once.width, once.height, once.kinds.clone()), (2, 3, vec![3, 0, 4, 1, 5, 2]));
        let back = once.turned().turned().turned();
        assert_eq!((back.width, back.kinds), (3, patch.kinds));
    }

    /// With the dump: a piece of a map with houses goes elsewhere in its block and in another block, turned too.
    #[test]
    fn a_piece_of_terrain_is_copied_and_pasted() {
        let Ok(dir) = std::env::var("GEN6_DUMP") else { return };
        gen6_core::Dump::open(&dir).unwrap();
        let mut blocks = (0..857).filter_map(|id| Editor::new_from_game(&dir, id).ok()).filter(|e| e.instances.len() > 5);
        let mut editor = blocks.next().unwrap();
        let mut other = blocks.next().unwrap();
        // A square around the first object.
        let (low, high) = editor.instance_bounds(0);
        let tile = |low: f32, high: f32| ((((low + high) / 2.0 - EDGE) / SIDE) as usize).saturating_sub(3).min(30);
        let from = (tile(low[0], high[0]), tile(low[2], high[2]));
        let patch = editor.copy_patch(from, (8, 6)).unwrap();
        assert!(patch.objects() > 0 && patch.items.len() > patch.objects(), "ground and objects");
        let to = if from.0 > 15 { (2, 2) } else { (28, 28) };
        let before = editor.built.to_bytes().unwrap();
        editor.paste_patch(&patch, to).unwrap();
        assert_eq!(kinds(&editor, to, (8, 6)), kinds(&editor, from, (8, 6)));
        // The same piece is found at its new place. A tile without its own piece of ground keeps the ground of the place.
        let again = editor.copy_patch(to, (8, 6)).unwrap();
        assert_eq!(again.objects(), patch.objects());
        for item in patch.items.iter().filter(|item| item.tile.is_some()) {
            assert!(again.items.iter().any(|other| other.tile == item.tile && (other.place[0] - item.place[0]).abs() < 0.1 && other.object.parts.len() == item.object.parts.len()), "{:?}", item.tile);
        }
        editor.undo().unwrap();
        assert_eq!(editor.built.to_bytes().unwrap(), before, "one undo takes it all back");
        // A stamp file gives the same piece back.
        let bytes = patch.to_bytes();
        let read = Patch::from_bytes(&bytes).unwrap();
        assert_eq!((read.to_bytes(), read.objects()), (bytes.clone(), patch.objects()));
        assert!(Patch::from_bytes(&bytes[..bytes.len() - 3]).is_err());
        // Turned, in its block and in another one.
        let turned = patch.turned();
        editor.paste_patch(&turned, to).unwrap();
        let found = editor.copy_patch(to, (6, 8)).unwrap();
        assert_eq!(found.kinds, turned.kinds);
        assert_eq!(found.objects(), turned.objects());
        let left_out = other.paste_patch(&patch, (4, 4)).unwrap();
        println!("{left_out} things of {} stayed out of the other block", patch.items.len());
        assert_eq!(kinds(&other, (4, 4), (8, 6)), patch.kinds);
    }
}
