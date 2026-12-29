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

//! The events of a map: signs, characters, warps and triggers.
//!
//! The game keeps the events of a map in the part 1 of the map pack. The
//! part starts with 12 bytes (the size, the number of signs, characters, warps
//! and triggers, and 4 bytes that are not used). The records follow in this
//! order, and each kind has its own size. A tile is 18 units wide, and the
//! tiles are counted from the corner of the map.
//!
//! The plugin reads the changes of the characters and the decorations in the file
//! `overworld/events.bin` of the SD card (see [`ChangeRecord`]).

mod check;
pub use check::{check_maps, MapProblem};

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::garc;

/// The size of a tile, and of a block in tiles.
pub const TILE: f32 = 18.0;
pub const BLOCK_TILES: usize = 40;

/// A sign: a place where the player presses A to start a script.
#[derive(Clone, Debug, PartialEq)]
pub struct Sign {
    /// The bytes of the record in the game (the bytes that the tool does not
    /// know stay the same when the record is written again).
    pub raw: Vec<u8>,
    pub id: u16,
    pub kind: u16,
    pub facing: u8,
    pub x: i16,
    pub z: i16,
    pub width: u16,
    pub depth: u16,
    pub height: i32,
}

/// A trigger: a place that starts a script when the player walks on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Trigger {
    /// The bytes of the record in the game (the bytes that the tool does not
    /// know stay the same when the record is written again).
    pub raw: Vec<u8>,
    pub id: u16,
    pub param: u16,
    pub work_id: u16,
    pub check_kind: u16,
    pub x: u16,
    pub z: u16,
    pub width: u16,
    pub depth: u16,
    pub height: i16,
}

/// A warp: a place that takes the player to another map.
#[derive(Clone, Debug, PartialEq)]
pub struct Warp {
    /// The bytes of the record in the game (the bytes that the tool does not
    /// know stay the same when the record is written again).
    pub raw: Vec<u8>,
    pub map: u16,
    pub exit: u16,
    pub facing: u8,
    pub kind: u8,
    /// The middle of the first tile of the place, the one of the smallest column and row, in units (a tile is 18 units).
    pub x: i16,
    pub y: i16,
    pub z: i16,
    /// The size in tiles.
    pub width: u16,
    pub depth: u16,
}

/// A character of the map.
#[derive(Clone, Debug, PartialEq)]
pub struct Character {
    /// The bytes of the record in the game (the bytes that the tool does not
    /// know stay the same when the record is written again).
    pub raw: Vec<u8>,
    pub local_id: u16,
    pub model: u16,
    pub movement: u16,
    pub interaction: u16,
    pub hide_flag: u16,
    pub script: u16,
    pub facing: u8,
    pub param: [u16; 3],
    pub trigger: [i16; 4],
    /// The three numbers of map that the record keeps, and the kind of position.
    pub maps: [u16; 3],
    pub alias: u16,
    pub position_kind: u32,
    pub x: u16,
    pub z: u16,
    pub height: f32,
}

/// A Secret Base decoration that is on a map. The game does not have it: the plugin puts it there from a line `D+` of the file.
#[derive(Clone, Debug, PartialEq)]
pub struct Decoration {
    pub x: u16,
    pub z: u16,
    pub height: f32,
    /// The facing of the game: 0 up, 1 down, 2 left, 3 right.
    pub facing: u8,
    /// The number of the decoration (see `decoration::NAMES`).
    pub id: u16,
}

impl Decoration {
    /// The tiles that it covers, with its facing: width, depth.
    pub fn size(&self) -> (u8, u8) {
        let (w, d) = crate::decoration::SIZES.get(self.id as usize).copied().unwrap_or((1, 1));
        if self.facing >= 2 { (d, w) } else { (w, d) }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapEvents {
    pub signs: Vec<Sign>,
    pub characters: Vec<Character>,
    /// Only in the file of the plugin: never in the map of the game.
    pub decorations: Vec<Decoration>,
    pub warps: Vec<Warp>,
    pub triggers: Vec<Trigger>,
    /// What follows the triggers (the interrupts): kept as it is.
    pub tail: Vec<u8>,
    /// The first 12 bytes of the part, as they are in the game.
    pub head: [u8; 12],
}

fn put16(b: &mut [u8], at: usize, v: u16) {
    b[at..at + 2].copy_from_slice(&v.to_le_bytes());
}
fn put32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

/// The bytes of a record: the bytes of the game, with the known fields on top.
fn record_bytes(raw: &[u8], size: usize) -> Vec<u8> {
    let mut b = raw.to_vec();
    b.resize(size, 0);
    b
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
fn i16_at(b: &[u8], at: usize) -> i16 {
    u16_at(b, at) as i16
}
fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

impl MapEvents {
    /// The part 1 of a map pack: the head with the new numbers, the records,
    /// and what follows them in the game (the interrupts and the scripts).
    pub fn to_bytes(&self) -> Vec<u8> {
        let old_records = 20 * self.head[4] as usize + 48 * self.head[5] as usize + 24 * self.head[6] as usize + 24 * self.head[7] as usize;
        let new_records = 20 * self.signs.len() + 48 * self.characters.len() + 24 * self.warps.len() + 24 * self.triggers.len();
        let old_size = u32::from_le_bytes([self.head[0], self.head[1], self.head[2], self.head[3]]) as usize;
        let mut head = self.head;
        put32(&mut head, 0, (old_size + new_records - old_records.min(old_size + new_records)) as u32);
        head[4] = self.signs.len() as u8;
        head[5] = self.characters.len() as u8;
        head[6] = self.warps.len() as u8;
        head[7] = self.triggers.len() as u8;
        let mut out = head.to_vec();
        for s in &self.signs {
            let mut b = record_bytes(&s.raw, 20);
            put16(&mut b, 0, s.id);
            put16(&mut b, 2, s.kind);
            b[4] = s.facing;
            put16(&mut b, 8, s.x as u16);
            put16(&mut b, 10, s.z as u16);
            put16(&mut b, 12, s.width);
            put16(&mut b, 14, s.depth);
            put32(&mut b, 16, s.height as u32);
            out.extend_from_slice(&b);
        }
        for c in &self.characters {
            let mut b = record_bytes(&c.raw, 48);
            put16(&mut b, 0, c.local_id);
            put16(&mut b, 2, c.model);
            put16(&mut b, 4, c.movement);
            put16(&mut b, 6, c.interaction);
            put16(&mut b, 8, c.hide_flag);
            put16(&mut b, 10, c.script);
            b[12] = c.facing;
            for k in 0..3 {
                put16(&mut b, 14 + 2 * k, c.param[k]);
            }
            for k in 0..4 {
                put16(&mut b, 20 + 2 * k, c.trigger[k] as u16);
            }
            for k in 0..3 {
                put16(&mut b, 28 + 2 * k, c.maps[k]);
            }
            put16(&mut b, 34, c.alias);
            put32(&mut b, 36, c.position_kind);
            put16(&mut b, 40, c.x);
            put16(&mut b, 42, c.z);
            put32(&mut b, 44, c.height.to_bits());
            out.extend_from_slice(&b);
        }
        for w in &self.warps {
            let mut b = record_bytes(&w.raw, 24);
            put16(&mut b, 0, w.map);
            put16(&mut b, 2, w.exit);
            b[4] = w.facing;
            b[5] = w.kind;
            put16(&mut b, 8, w.x as u16);
            put16(&mut b, 10, w.y as u16);
            put16(&mut b, 12, w.z as u16);
            put16(&mut b, 14, w.width);
            put16(&mut b, 16, w.depth);
            out.extend_from_slice(&b);
        }
        for t in &self.triggers {
            let mut b = record_bytes(&t.raw, 24);
            put16(&mut b, 0, t.id);
            put16(&mut b, 2, t.param);
            put16(&mut b, 4, t.work_id);
            put16(&mut b, 6, t.check_kind);
            put16(&mut b, 12, t.x);
            put16(&mut b, 14, t.z);
            put16(&mut b, 16, t.width);
            put16(&mut b, 18, t.depth);
            put16(&mut b, 20, t.height as u16);
            out.extend_from_slice(&b);
        }
        out.extend_from_slice(&self.tail);
        while out.len() % 4 != 0 {
            out.push(0);
        }
        out
    }

    /// Reads the part 1 of a map pack.
    pub fn parse(part: &[u8]) -> Result<MapEvents, String> {
        if part.len() < 12 {
            return Err("the events of the map are too short".into());
        }
        let (signs, characters, warps, triggers) = (part[4] as usize, part[5] as usize, part[6] as usize, part[7] as usize);
        let needed = 12 + 20 * signs + 48 * characters + 24 * warps + 24 * triggers;
        if part.len() < needed {
            return Err("the events of the map are cut".into());
        }
        let mut at = 12;
        let mut out = MapEvents::default();
        out.head.copy_from_slice(&part[..12]);
        for _ in 0..signs {
            out.signs.push(Sign {
                raw: part[at..at + 20].to_vec(),
                id: u16_at(part, at),
                kind: u16_at(part, at + 2),
                facing: part[at + 4],
                x: i16_at(part, at + 8),
                z: i16_at(part, at + 10),
                width: u16_at(part, at + 12),
                depth: u16_at(part, at + 14),
                height: u32_at(part, at + 16) as i32,
            });
            at += 20;
        }
        for _ in 0..characters {
            out.characters.push(Character {
                raw: part[at..at + 48].to_vec(),
                local_id: u16_at(part, at),
                model: u16_at(part, at + 2),
                movement: u16_at(part, at + 4),
                interaction: u16_at(part, at + 6),
                hide_flag: u16_at(part, at + 8),
                script: u16_at(part, at + 10),
                facing: part[at + 12],
                param: [u16_at(part, at + 14), u16_at(part, at + 16), u16_at(part, at + 18)],
                trigger: [i16_at(part, at + 20), i16_at(part, at + 22), i16_at(part, at + 24), i16_at(part, at + 26)],
                maps: [u16_at(part, at + 28), u16_at(part, at + 30), u16_at(part, at + 32)],
                alias: u16_at(part, at + 34),
                position_kind: u32_at(part, at + 36),
                x: u16_at(part, at + 40),
                z: u16_at(part, at + 42),
                height: f32::from_bits(u32_at(part, at + 44)),
            });
            at += 48;
        }
        for _ in 0..warps {
            out.warps.push(Warp {
                raw: part[at..at + 24].to_vec(),
                map: u16_at(part, at),
                exit: u16_at(part, at + 2),
                facing: part[at + 4],
                kind: part[at + 5],
                x: i16_at(part, at + 8),
                y: i16_at(part, at + 10),
                z: i16_at(part, at + 12),
                width: u16_at(part, at + 14),
                depth: u16_at(part, at + 16),
            });
            at += 24;
        }
        for _ in 0..triggers {
            out.triggers.push(Trigger {
                raw: part[at..at + 24].to_vec(),
                id: u16_at(part, at),
                param: u16_at(part, at + 2),
                work_id: u16_at(part, at + 4),
                check_kind: u16_at(part, at + 6),
                x: u16_at(part, at + 12),
                z: u16_at(part, at + 14),
                width: u16_at(part, at + 16),
                depth: u16_at(part, at + 18),
                height: i16_at(part, at + 20),
            });
            at += 24;
        }
        out.tail = part[at..].to_vec();
        Ok(out)
    }
}

/// A map that has the block, and where.
#[derive(Clone, Debug)]
pub struct MapAt {
    pub map: usize,
    pub matrix: usize,
    pub column: usize,
    pub row: usize,
    pub width: usize,
    pub height: usize,
}

fn unpack(raw: &[u8]) -> Result<Vec<u8>, String> {
    if raw.first() == Some(&0x11) { gen6_core::lz::decompress(raw) } else { Ok(raw.to_vec()) }
}

/// The folder of the SD card where the tool writes: the maps and the matrices that it wrote there
/// are read instead of the ones of the game.
static SD_FOLDER: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub fn set_sd_dir(folder: &str) {
    if let Ok(mut slot) = SD_FOLDER.lock() {
        *slot = Some(folder.to_string());
    }
}

/// The number of blocks of the game. A new block takes a number after them: the game reads its blocks one by one through the
/// functions that the plugin replaces, so it takes the file of the SD card.
pub fn game_blocks() -> usize {
    if is_x_y() {
        1030
    } else {
        857
    }
}

/// The numbers of the new blocks end here. The plugin has room for 1024 files of blocks.
fn block_numbers_end() -> usize {
    if is_x_y() {
        2048
    } else {
        1024
    }
}

fn is_x_y() -> bool {
    gen6_core::game::Game::current().is_x_y()
}

/// True for the number of a block in a cell of a world (65535 is an empty cell).
pub fn is_block(id: usize) -> bool {
    id < 0xFFFF
}

pub(crate) fn sd_dir() -> Option<String> {
    SD_FOLDER.lock().ok().and_then(|slot| slot.clone())
}

/// The file of a map: the one that the tool wrote on the SD card, else the one of the game.
fn zone_bytes(maps: &[Vec<Vec<u8>>], map: usize) -> Option<Vec<u8>> {
    if let Some(sd) = sd_dir() {
        if let Ok(bytes) = std::fs::read(crate::plugin_dir::maps(sd, "zone").join(format!("{map}.bin"))) {
            return Some(bytes);
        }
    }
    maps.get(map).and_then(|f| f.first()).cloned()
}

/// The file of a matrix: the one that the tool wrote, else the one of the game.
fn matrix_bytes(matrices: &[Vec<Vec<u8>>], matrix: usize) -> Option<Vec<u8>> {
    if let Some(sd) = sd_dir() {
        if let Ok(bytes) = std::fs::read(crate::plugin_dir::maps(sd, "matrix").join(format!("{matrix}.bin"))) {
            return Some(bytes);
        }
    }
    matrices.get(matrix).and_then(|f| f.first()).cloned()
}

/// True when the tool made the map: its file on the SD card is the whole map, not a change of the game.
pub fn is_made(map: usize) -> bool {
    made_maps().contains(&map)
}

/// The maps that the tool made (a list in the folder `zone`): the game has no events for them.
fn made_maps() -> Vec<usize> {
    let Some(sd) = sd_dir() else { return Vec::new() };
    std::fs::read_to_string(crate::plugin_dir::maps(sd, "zone").join("made.txt"))
        .map(|text| text.lines().filter_map(|l| l.trim().parse().ok()).collect())
        .unwrap_or_default()
}

fn set_made_maps(sd_dir: &str, list: &[usize]) {
    let folder = crate::plugin_dir::maps(sd_dir, "zone");
    let file = folder.join("made.txt");
    if list.is_empty() {
        let _ = std::fs::remove_file(&file);
    } else {
        let _ = std::fs::create_dir_all(&folder);
        let _ = std::fs::write(&file, list.iter().map(|m| m.to_string()).collect::<Vec<_>>().join("\n"));
    }
}

/// The blocks of a matrix, row after row.
fn matrix_blocks(raw: &[u8]) -> Result<(usize, usize, Vec<u16>), String> {
    let data = unpack(raw)?;
    if data.len() < 24 || &data[..2] != b"MM" {
        return Err("not a matrix".into());
    }
    let (width, height) = (u16_at(&data, 20) as usize, u16_at(&data, 22) as usize);
    if data.len() < 24 + 2 * width * height {
        return Err("a matrix is cut".into());
    }
    Ok((width, height, (0..width * height).map(|i| u16_at(&data, 24 + 2 * i)).collect()))
}

/// The parts of the pack of a map.
fn map_parts(raw: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    let data = unpack(raw)?;
    let (_, parts) = gen6_core::bundle::split(&data)?;
    Ok(parts.into_iter().map(|p| p.to_vec()).collect())
}

/// The maps that have a block in their matrix.
pub fn maps_of_block(arc_dir: &str, block: usize) -> Result<Vec<MapAt>, String> {
    let maps = garc::read(&crate::garc::locate(arc_dir, crate::garc::Archive::Maps))?;
    let matrices = garc::read(&crate::garc::locate(arc_dir, crate::garc::Archive::Matrices))?;
    let mut cache: BTreeMap<usize, Option<(usize, usize, Vec<u16>)>> = BTreeMap::new();
    let mut found = Vec::new();
    for map in 0..MAP_LIMIT {
        let Some(raw) = zone_bytes(&maps, map) else { continue };
        let Ok(parts) = map_parts(&raw) else { continue };
        let Some(settings) = parts.first().filter(|p| p.len() >= 6) else { continue };
        let matrix = u16_at(settings, 4) as usize;
        let entry = cache.entry(matrix).or_insert_with(|| matrix_bytes(&matrices, matrix).and_then(|r| matrix_blocks(&r).ok()));
        let Some((width, height, ids)) = entry else { continue };
        if let Some(at) = ids.iter().position(|&b| b as usize == block) {
            found.push(MapAt { map, matrix, column: at % *width, row: at / *width, width: *width, height: *height });
        }
    }
    Ok(found)
}

/// A world: the maps that share a matrix (the same grid of blocks).
#[derive(Clone, Debug)]
pub struct WorldInfo {
    pub matrix: usize,
    pub maps: Vec<usize>,
}

/// All the worlds of the game, by number of matrix.
pub fn list_worlds(arc_dir: &str) -> Result<Vec<WorldInfo>, String> {
    let maps = garc::read(&crate::garc::locate(arc_dir, crate::garc::Archive::Maps))?;
    let mut by_matrix: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for map in 0..MAP_LIMIT {
        let Some(raw) = zone_bytes(&maps, map) else { continue };
        let Ok(parts) = map_parts(&raw) else { continue };
        let Some(settings) = parts.first().filter(|p| p.len() >= 6) else { continue };
        by_matrix.entry(u16_at(settings, 4) as usize).or_default().push(map);
    }
    Ok(by_matrix.into_iter().map(|(matrix, maps)| WorldInfo { matrix, maps }).collect())
}

/// The number of the tileset pack of a map (its pictures and its light).
pub fn map_tileset(arc_dir: &str, map: usize) -> Option<usize> {
    let maps = garc::read(&crate::garc::locate(arc_dir, crate::garc::Archive::Maps)).ok()?;
    let parts = map_parts(&zone_bytes(&maps, map)?).ok()?;
    let settings = parts.first().filter(|p| p.len() >= 4)?;
    Some(u16_at(settings, 2) as usize)
}

/// The tileset and the matrix of a map: the file that the tool wrote, else the one of an archive of the game.
pub(crate) fn map_world(game: Option<&gen6_core::Garc>, map: usize) -> Option<(usize, usize)> {
    let own = sd_dir().and_then(|sd| std::fs::read(crate::plugin_dir::maps(sd, "zone").join(format!("{map}.bin"))).ok());
    let raw = own.or_else(|| game?.first_file(map).map(<[u8]>::to_vec))?;
    let parts = map_parts(&raw).ok()?;
    let settings = parts.first().filter(|part| part.len() >= 6)?;
    Some((u16_at(settings, 2) as usize, u16_at(settings, 4) as usize))
}

/// The blocks of a matrix: the width and the height in blocks, and the number
/// of the block of each place (row after row).
#[derive(Clone, Debug, PartialEq)]
pub struct MatrixLayout {
    pub width: usize,
    pub height: usize,
    pub ids: Vec<u16>,
    /// The map (zone) of each cell of 4 x 4 for each block: `width * 4` columns, `height * 4` rows
    /// (empty when the file has no such grid). 65535 is no map.
    pub zones: Vec<u16>,
}

/// Reads a matrix, from the file that the tool wrote on the SD card if there
/// is one, else from the archive.
pub fn read_matrix(arc_dir: &str, sd_dir: &str, matrix: usize) -> Result<MatrixLayout, String> {
    let own = crate::plugin_dir::maps(sd_dir, "matrix").join(format!("{matrix}.bin"));
    // An empty folder name means "the archive only".
    let found = if sd_dir.is_empty() { None } else { std::fs::read(&own).ok() };
    let raw = match found {
        Some(bytes) => bytes,
        None => {
            let files = garc::read(&crate::garc::locate(arc_dir, crate::garc::Archive::Matrices))?;
            files.get(matrix).and_then(|f| f.first()).ok_or("no such matrix")?.clone()
        }
    };
    parse_matrix(&raw)
}

/// The blocks and the grid of maps of the file of a matrix.
pub fn parse_matrix(raw: &[u8]) -> Result<MatrixLayout, String> {
    let (width, height, ids) = matrix_blocks(raw)?;
    // After the blocks: the map of each cell (4 x 4 for each block), when the number at the start of the grid says that the file
    // has one. A world of one map has none: the bytes there are something else.
    let data = unpack(raw)?;
    let has_zones = u16_at(&data, 16) != 0;
    let cells = width * 4 * height * 4;
    let from = 24 + 2 * width * height;
    let zones = if has_zones && data.len() >= from + 2 * cells { (0..cells).map(|i| u16_at(&data, from + 2 * i)).collect() } else { Vec::new() };
    Ok(MatrixLayout { width, height, ids, zones })
}

/// Changes two places of a matrix: the block of each goes to the other, with the maps of its cells. With an empty place, this
/// moves the block.
pub fn swap_places(layout: &mut MatrixLayout, a: (usize, usize), b: (usize, usize)) {
    let (width, height) = (layout.width, layout.height);
    if a.0 >= width || b.0 >= width || a.1 >= height || b.1 >= height {
        return;
    }
    layout.ids.swap(a.1 * width + a.0, b.1 * width + b.0);
    if layout.zones.len() == width * 4 * height * 4 {
        for row in 0..4 {
            for column in 0..4 {
                let cell = |(c, r): (usize, usize)| (r * 4 + row) * width * 4 + c * 4 + column;
                layout.zones.swap(cell(a), cell(b));
            }
        }
    }
}

/// Makes the events follow [`swap_places`]: what stands on one of the two places goes to the same tile of the other one.
pub fn swap_events(events: &mut MapEvents, a: (usize, usize), b: (usize, usize)) {
    // The tiles to add to an event at the tile (x, z), if it stands on one of the two places.
    let shift = |x: f32, z: f32| -> Option<(i32, i32)> {
        if x < 0.0 || z < 0.0 {
            return None;
        }
        let place = (x as usize / BLOCK_TILES, z as usize / BLOCK_TILES);
        let to = if place == a { b } else if place == b { a } else { return None };
        let tiles = |from: usize, to: usize| (to as i32 - from as i32) * BLOCK_TILES as i32;
        Some((tiles(place.0, to.0), tiles(place.1, to.1)))
    };
    for s in &mut events.signs {
        if let Some((x, z)) = shift(s.x as f32, s.z as f32) {
            (s.x, s.z) = ((s.x as i32 + x) as i16, (s.z as i32 + z) as i16);
        }
    }
    for t in &mut events.triggers {
        if let Some((x, z)) = shift(t.x as f32, t.z as f32) {
            (t.x, t.z) = ((t.x as i32 + x) as u16, (t.z as i32 + z) as u16);
        }
    }
    for c in &mut events.characters {
        if let Some((x, z)) = shift(c.x as f32, c.z as f32) {
            (c.x, c.z) = ((c.x as i32 + x) as u16, (c.z as i32 + z) as u16);
        }
    }
    // (The warps are in game units, not in tiles.)
    for w in &mut events.warps {
        if let Some((x, z)) = shift(w.x as f32 / TILE, w.z as f32 / TILE) {
            (w.x, w.z) = ((w.x as i32 + x * TILE as i32) as i16, (w.z as i32 + z * TILE as i32) as i16);
        }
    }
}

#[cfg(test)]
mod swap_test {
    use super::*;

    #[test]
    fn a_moved_block_takes_its_maps_and_goes_back() {
        // A world of 3 x 2 places: the block 7 with the map 4 at (0, 0).
        let mut layout = MatrixLayout { width: 3, height: 2, ids: vec![0xFFFF; 6], zones: vec![0xFFFF; 96] };
        layout.ids[0] = 7;
        layout.zones[13] = 4;
        let before = layout.clone();
        swap_places(&mut layout, (0, 0), (2, 1));
        assert_eq!((layout.ids[0], layout.ids[5]), (0xFFFF, 7));
        // The cell (1, 1) of the block is now the cell (9, 5) of the grid of 12 columns.
        assert_eq!((layout.zones[13], layout.zones[5 * 12 + 9]), (0xFFFF, 4));
        swap_places(&mut layout, (0, 0), (2, 1));
        assert_eq!(layout, before);
    }
}

/// Writes a matrix with other blocks in the folder `matrix` of the SD card.
pub fn write_matrix_override(arc_dir: &str, sd_dir: &str, matrix: usize, layout: &MatrixLayout) -> Result<String, String> {
    let files = garc::read(&crate::garc::locate(arc_dir, crate::garc::Archive::Matrices))?;
    let raw = files.get(matrix).and_then(|f| f.first()).ok_or("no such matrix")?;
    let compressed = raw.first() == Some(&0x11);
    let mut data = unpack(raw)?;
    if data.len() < 24 + 2 * layout.ids.len() {
        return Err("the matrix is too short".into());
    }
    let added: Vec<(usize, usize)> = layout.ids.iter().enumerate().filter(|&(i, &id)| id != u16::MAX && id != u16_at(&data, 24 + 2 * i)).map(|(i, _)| (i % layout.width, i / layout.width)).collect();
    // The second part is the frame of the camera: it must have room for the new blocks.
    let frame = gen6_core::bundle::split(&data).ok().filter(|(_, parts)| parts.len() > 1).map(|(_, parts)| parts[1].to_vec());
    if let Some(mut frame) = frame {
        let from = u32::from_le_bytes([data[8], data[9], data[10], data[11]]) as usize;
        crate::camera_zones::let_in(&mut frame, &added);
        data[from..from + frame.len()].copy_from_slice(&frame);
    }
    for (i, id) in layout.ids.iter().enumerate() {
        put16(&mut data, 24 + 2 * i, *id);
    }
    // The maps of the cells go after the blocks.
    let from = 24 + 2 * layout.width * layout.height;
    if !layout.zones.is_empty() && data.len() >= from + 2 * layout.zones.len() {
        for (i, zone) in layout.zones.iter().enumerate() {
            put16(&mut data, from + 2 * i, *zone);
        }
    }
    let bytes = if compressed { gen6_core::lz::compress_lz11(&data) } else { data };
    let folder = crate::plugin_dir::maps(sd_dir, "matrix");
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let path = folder.join(format!("{matrix}.bin"));
    gen6_core::write_whole(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    crate::edit::write_index(&folder, matrix, bytes.len())?;
    Ok(format!("{} ({} bytes)", path.display(), bytes.len()))
}

/// The number of the first map that a new map can have: the archive of the maps has the maps 0 to 535, then the table of the
/// settings of all the maps (file 536) and one more file. X and Y have the maps 0 to 359, then the table (file 360).
pub fn first_new_map() -> usize {
    if is_x_y() {
        361
    } else {
        538
    }
}
/// One more than the number of the last map: the table of the settings of the maps has room for so many maps, and the plugin
/// patches the game to accept them.
pub const MAP_LIMIT: usize = 1024;

/// The numbers for a new map, in the order in which they are taken: the ones after the maps of the game.
pub fn new_map_numbers(sd_dir: &str) -> Vec<usize> {
    let zone = crate::plugin_dir::maps(sd_dir, "zone");
    (first_new_map()..MAP_LIMIT).filter(|map| !zone.join(format!("{map}.bin")).exists()).collect()
}

/// The numbers that a new block can take: first the blocks that only the test world (matrix 0) uses, then the numbers
/// after the last block of the game that have no file on the SD card.
pub fn recyclable_blocks(arc_dir: &str) -> Vec<usize> {
    let Ok(files) = garc::read(&crate::garc::locate(arc_dir, crate::garc::Archive::Matrices)) else { return Vec::new() };
    let mut test_world: std::collections::BTreeSet<u16> = Default::default();
    let mut real_worlds: std::collections::BTreeSet<u16> = Default::default();
    for (matrix, file) in files.iter().enumerate() {
        let Some(raw) = file.first() else { continue };
        let Ok((_, _, ids)) = matrix_blocks(raw) else { continue };
        for id in ids {
            if matrix == 0 {
                test_world.insert(id);
            } else {
                real_worlds.insert(id);
            }
        }
    }
    test_world.into_iter().filter(|b| (*b as usize) < game_blocks() && !real_worlds.contains(b)).map(|b| b as usize).collect()
}

/// The numbers for a new block, in the order in which they are taken: the ones after the last block of the game. A block
/// of the game is never taken, also not one that only the test world has (block 0 is the one of the first test maps).
pub fn new_block_numbers(sd_dir: &str) -> Vec<usize> {
    let land = crate::plugin_dir::maps(sd_dir, "land");
    (game_blocks()..block_numbers_end()).filter(|id| !land.join(format!("{id}.bin")).exists()).collect()
}

/// Writes the file of a map (a zone) on the SD card for a map that the tool makes. It is a copy of the
/// file of a real map (`template`): its settings, its scripts, its encounters... A zone of the test
/// world cannot be used as it is: it has no scripts, and the game stops when the player comes in.
/// The events are the ones that are given.
pub fn write_zone_pack(arc_dir: &str, sd_dir: &str, map: usize, template: usize, place: usize, events: &MapEvents) -> Result<String, String> {
    let maps = garc::read(&crate::garc::locate(arc_dir, crate::garc::Archive::Maps))?;
    let raw = zone_bytes(&maps, template).ok_or("no such map to copy")?;
    let compressed = raw.first() == Some(&0x11);
    let pack_bytes = unpack(&raw)?;
    // The part of the events ends with a small script (the interrupts of the map): the game loads it
    // for every map and stops when it is missing. A map without script takes the one of the map that
    // it copies, with the head that goes with it.
    let mut events = events.clone();
    if events.tail.is_empty() {
        let template_part = gen6_core::bundle::split(&pack_bytes).ok().and_then(|(_, p)| p.get(1).map(|x| x.to_vec()));
        if let Some(base) = template_part.and_then(|part| MapEvents::parse(&part).ok()) {
            events.tail = base.tail;
            events.head = base.head;
        }
    }
    let with_events = gen6_core::bundle::replace_part_with(&pack_bytes, 1, &events.to_bytes(), 4)?;
    // The settings of the copy: the group of the map is the map itself, as for every map of the game
    // (the group is the first map of the group: a map with the group of another map, which has a
    // bigger number, makes a negative size in the game, and the game stops); the number of the
    // event data is the one that the map had.
    let (_, parts) = gen6_core::bundle::split(&with_events)?;
    let mut settings = parts.first().ok_or("the map has no settings")?.to_vec();
    if settings.len() < 28 {
        return Err("the settings of the map are too short".into());
    }
    let own_event_data = maps
        .get(map)
        .and_then(|f| f.first())
        .and_then(|r| unpack(r).ok())
        .and_then(|data| gen6_core::bundle::split(&data).ok().and_then(|(_, p)| p.first().map(|s| s.to_vec())))
        .filter(|s| s.len() >= 28)
        .map(|s| u16_at(&s, 24));
    if let Some(id) = own_event_data {
        put16(&mut settings, 24, id);
    }
    put16(&mut settings, 26, map as u16);
    // The copy can come from another world: the tileset and the world are the ones of the place of the new map (a map of
    // the world where it is made).
    let here = zone_bytes(&maps, place).and_then(|r| map_parts(&r).ok()).and_then(|p| p.first().map(|s| s.to_vec())).filter(|s| s.len() >= 6).ok_or("the world of the new map has no settings")?;
    settings[2..6].copy_from_slice(&here[2..6]);
    let pack_new = gen6_core::bundle::replace_part_with(&with_events, 0, &settings, 4)?;
    let bytes = if compressed { gen6_core::lz::compress_lz11(&pack_new) } else { pack_new };
    let folder = crate::plugin_dir::maps(sd_dir, "zone");
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let path = folder.join(format!("{map}.bin"));
    gen6_core::write_whole(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    crate::edit::write_index(&folder, map, bytes.len())?;
    let mut made = made_maps();
    if !made.contains(&map) {
        made.push(map);
        set_made_maps(sd_dir, &made);
    }
    Ok(format!("{} ({} bytes)", path.display(), bytes.len()))
}

/// The file of the texts that has the names of the places: a name, then its second text, for each place.
const PLACE_NAMES: usize = 90;

/// The line of a place name, in the files of all the languages: the line that has this text in one of them, else two new
/// lines after the last one (the name and its second text). A name of the game is never changed: other maps use it.
pub(crate) fn place_name_line(files: &mut [gen6_core::text::TextFile], name: &str) -> Result<usize, String> {
    for file in files.iter() {
        if let Some(line) = (0..file.len()).step_by(2).find(|&line| file.text(line).as_deref() == Some(name)) {
            return Ok(line);
        }
    }
    // The same place in every language, also when a file is shorter than the others.
    let line = files.iter().map(|file| file.len()).max().ok_or("the game has no file of place names")?.next_multiple_of(2);
    // The number of the name has 10 bits in the settings of a map.
    if line + 1 > 1023 {
        return Err("there is no room for one more place name".into());
    }
    for file in files {
        file.set_text_growing(line, name)?;
        file.set_text_growing(line + 1, "")?;
    }
    Ok(line)
}

/// Gives a map of the SD card a place name. A name that the game does not have is added to the texts of the eight
/// languages. Call it before [`write_zone_table`].
pub fn set_place_name(arc_dir: &str, sd_dir: &str, map: usize, name: &str) -> Result<(), String> {
    use gen6_core::text::{sd_path, TextFile, LANGUAGES};
    let dump = gen6_core::Dump::open(arc_dir)?;
    let sd = gen6_core::SdCard::open_again(sd_dir)?;
    let mut languages = Vec::new();
    let mut files = Vec::new();
    for (language, entry) in LANGUAGES.iter().enumerate() {
        let Ok(garc) = gen6_core::Garc::open(&dump.archive(entry.archive)) else { continue };
        let bytes = sd.read(&sd_path(language, PLACE_NAMES)).or_else(|| garc.first_file(gen6_core::text::native(PLACE_NAMES)).map(<[u8]>::to_vec)).ok_or("the file of the place names is missing")?;
        files.push(TextFile::from_bytes(&bytes)?);
        languages.push(language);
    }
    let before: Vec<Vec<u8>> = files.iter().map(TextFile::to_bytes).collect();
    let line = place_name_line(&mut files, name)?;
    for ((language, file), old) in languages.into_iter().zip(&files).zip(before) {
        let bytes = file.to_bytes();
        if bytes != old {
            let path = sd_path(language, PLACE_NAMES);
            sd.write(&path, &bytes)?;
            sd.mark_changed(&path)?;
        }
    }
    // The settings of the map: the number of the name is in the low 10 bits of the half word at 28.
    let folder = crate::plugin_dir::maps(sd_dir, "zone");
    let path = folder.join(format!("{map}.bin"));
    let raw = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let pack = unpack(&raw)?;
    let (_, parts) = gen6_core::bundle::split(&pack)?;
    let mut settings = parts.first().filter(|part| part.len() >= 30).ok_or("the settings of the map are too short")?.to_vec();
    let value = (u16_at(&settings, 28) & !0x3ff) | line as u16;
    put16(&mut settings, 28, value);
    let pack = gen6_core::bundle::replace_part_with(&pack, 0, &settings, 4)?;
    let bytes = if raw.first() == Some(&0x11) { gen6_core::lz::compress_lz11(&pack) } else { pack };
    gen6_core::write_whole(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    crate::edit::write_index(&folder, map, bytes.len())
}

/// Writes the settings of a map of the SD card in the table of all the maps (the file before the last one of the
/// archive). The game reads the settings of a map (its world, its scenery, its name...) from this table when it starts, not
/// from the file of the map: without it, a new map keeps the world of the map of the game that had its number.
pub fn write_zone_table(arc_dir: &str, sd_dir: &str, map: usize) -> Result<(), String> {
    const SIZE: usize = 56;
    let maps = garc::read(&crate::garc::locate(arc_dir, crate::garc::Archive::Maps))?;
    let number = maps.len().checked_sub(if is_x_y() { 1 } else { 2 }).ok_or("the archive of the maps has no table")?;
    let game = maps[number].first().ok_or("the table of the maps is empty")?;
    let folder = crate::plugin_dir::maps(sd_dir, "zone");
    let pack = std::fs::read(folder.join(format!("{map}.bin"))).map_err(|e| format!("the file of the map {map}: {e}"))?;
    let pack = unpack(&pack)?;
    let (_, parts) = gen6_core::bundle::split(&pack)?;
    let settings = parts.first().and_then(|part| part.get(..SIZE)).ok_or("the settings of the map are too short")?;
    // The table that was already changed (the page Map Data writes it too), else the one of the game.
    let compressed = game.first() == Some(&0x11);
    let mut table = match std::fs::read(folder.join(format!("{number}.bin"))) {
        Ok(bytes) if compressed => unpack(&bytes)?,
        Ok(bytes) => bytes,
        Err(_) if compressed => unpack(game)?,
        Err(_) => game.clone(),
    };
    // A map after the maps of the game: the table has room for MAP_LIMIT maps (the plugin accepts this size only).
    if map >= number && table.len() < MAP_LIMIT * SIZE {
        table.resize(MAP_LIMIT * SIZE, 0);
    }
    table.get_mut(map * SIZE..(map + 1) * SIZE).ok_or("the table of the maps is too short")?.copy_from_slice(settings);
    let bytes = if compressed { gen6_core::lz::compress_lz11(&table) } else { table };
    let path = folder.join(format!("{number}.bin"));
    gen6_core::write_whole(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    crate::edit::write_index(&folder, number, bytes.len())?;
    if let Some(name) = english_place_name(arc_dir, sd_dir, usize::from(u16_at(settings, 28) & 0x3ff)) {
        put_map_name(&folder, map, &name)?;
    }
    Ok(())
}

/// The list of the names of the new maps (`<map>,<name>`) in the folder `zone`: the plugin shows these names in its list
/// of the maps, in place of the name of the map of the game that had the number.
const MAP_NAMES: &str = "names.bin";
/// The path of the table, which says what its columns are.
const MAP_NAMES_TABLE: &str = "overworld/zone/names.csv";

/// The list of the names of the new maps of a folder, as text.
pub fn map_names(folder: &std::path::Path) -> String {
    let sections = std::fs::read(folder.join(MAP_NAMES)).ok().and_then(|bytes| gen6_core::tables::parse(&bytes).ok()).unwrap_or_default();
    sections.get("overworld/zone/names").and_then(|rows| gen6_core::tables::text_of(MAP_NAMES_TABLE, rows)).unwrap_or_default()
}

fn put_map_name(folder: &std::path::Path, map: usize, name: &str) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let path = folder.join(MAP_NAMES);
    let start = format!("{map},");
    let mut lines: Vec<String> = map_names(folder).lines().filter(|l| !l.starts_with(&start)).map(str::to_string).collect();
    lines.push(format!("{start}{name}"));
    let rows = gen6_core::tables::rows_of(MAP_NAMES_TABLE, &lines.join("\n")).unwrap_or_default();
    let sections = gen6_core::tables::Sections::from([("overworld/zone/names".to_string(), rows)]);
    gen6_core::write_whole(&path, gen6_core::tables::to_bytes(&sections)).map_err(|e| format!("{}: {e}", path.display()))
}

/// Changes the name of a new map in the list of the plugin. A map that is not in the list stays out of it.
pub fn rename_map(folder: &std::path::Path, map: usize, name: &str) -> Result<(), String> {
    let list = map_names(folder);
    if list.lines().any(|l| l.starts_with(&format!("{map},"))) {
        put_map_name(folder, map, name)?;
    }
    Ok(())
}

/// The English place name of a line: the file of the SD card, else the one of the game.
fn english_place_name(arc_dir: &str, sd_dir: &str, line: usize) -> Option<String> {
    use gen6_core::text::{sd_path, TextFile, LANGUAGES};
    const ENGLISH: usize = 2;
    let on_card = gen6_core::SdCard::open_again(sd_dir).ok().and_then(|sd| sd.read(&sd_path(ENGLISH, PLACE_NAMES)));
    let bytes = on_card.or_else(|| {
        let dump = gen6_core::Dump::open(arc_dir).ok()?;
        let garc = gen6_core::Garc::open(&dump.archive(LANGUAGES[ENGLISH].archive)).ok()?;
        garc.first_file(gen6_core::text::native(PLACE_NAMES)).map(<[u8]>::to_vec)
    })?;
    TextFile::from_bytes(&bytes).ok()?.text(line).filter(|name| !name.is_empty())
}

/// Gives a matrix its blocks of the game again.
pub fn reset_matrix(sd_dir: &str, matrix: usize) -> Result<(), String> {
    let folder = crate::plugin_dir::maps(sd_dir, "matrix");
    let file = folder.join(format!("{matrix}.bin"));
    if file.exists() {
        std::fs::remove_file(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        crate::edit::remove_index(&folder, matrix)?;
    }
    Ok(())
}

/// The blocks of a world where a map has events, as the game has them. A map
/// has no block of its own: this is the part of the world that it lives in.
pub fn blocks_of_map(arc_dir: &str, matrix: usize, map: usize) -> Vec<usize> {
    // (A folder that does not exist: the matrix of the game, not the one of the user.)
    let nowhere = std::env::temp_dir().join("gen6_editor_no_such_folder");
    let (Ok(layout), Ok(events)) = (read_matrix(arc_dir, &nowhere.to_string_lossy(), matrix), read_map_events(arc_dir, map)) else { return Vec::new() };
    let mut cells: std::collections::BTreeSet<(usize, usize)> = Default::default();
    let mut add = |tx: f32, tz: f32| {
        if tx >= 0.0 && tz >= 0.0 {
            cells.insert((tx as usize / BLOCK_TILES, tz as usize / BLOCK_TILES));
        }
    };
    for s in &events.signs {
        add(s.x as f32, s.z as f32);
    }
    for t in &events.triggers {
        add(t.x as f32, t.z as f32);
    }
    for w in &events.warps {
        add(w.x as f32 / TILE, w.z as f32 / TILE);
    }
    for c in &events.characters {
        add(c.x as f32, c.z as f32);
    }
    let mut blocks: Vec<usize> = Vec::new();
    for (column, row) in cells {
        if column < layout.width && row < layout.height {
            let id = layout.ids[row * layout.width + column] as usize;
            if is_block(id) && !blocks.contains(&id) {
                blocks.push(id);
            }
        }
    }
    blocks
}

/// The maps that use a matrix.
pub fn maps_of_matrix(arc_dir: &str, matrix: usize) -> Result<Vec<usize>, String> {
    let maps = garc::read(&crate::garc::locate(arc_dir, crate::garc::Archive::Maps))?;
    let mut found = Vec::new();
    for map in 0..MAP_LIMIT {
        let Some(raw) = zone_bytes(&maps, map) else { continue };
        let Ok(parts) = map_parts(&raw) else { continue };
        if parts.first().filter(|p| p.len() >= 6).map_or(false, |p| u16_at(p, 4) as usize == matrix) {
            found.push(map);
        }
    }
    Ok(found)
}

/// The events of a map, as the game has them.
pub fn read_map_events(arc_dir: &str, map: usize) -> Result<MapEvents, String> {
    // A map that the tool made has no event of the game.
    if made_maps().contains(&map) {
        return Ok(MapEvents::default());
    }
    let maps = garc::read(&crate::garc::locate(arc_dir, crate::garc::Archive::Maps))?;
    let raw = maps.get(map).and_then(|f| f.first()).ok_or("no such map")?;
    let parts = map_parts(raw)?;
    MapEvents::parse(parts.get(1).ok_or("the map has no events")?)
}

/// For each number of model: the character of the game that uses it most
/// often (with the same movement and the same kind of interaction). The tool
/// gives a new character these values.
pub fn character_templates(arc_dir: &str) -> Result<BTreeMap<u16, Character>, String> {
    let maps = garc::read(&crate::garc::locate(arc_dir, crate::garc::Archive::Maps))?;
    let mut counts: BTreeMap<(u16, u16, u16, u8), (usize, Character)> = BTreeMap::new();
    for file in &maps {
        let Some(raw) = file.first() else { continue };
        let Ok(parts) = map_parts(raw) else { continue };
        let Some(Ok(events)) = parts.get(1).map(|p| MapEvents::parse(p)) else { continue };
        for c in events.characters {
            let key = (c.model, c.movement, c.interaction, c.facing);
            counts.entry(key).and_modify(|e| e.0 += 1).or_insert((1, c));
        }
    }
    let mut best: BTreeMap<u16, (usize, Character)> = BTreeMap::new();
    for ((model, ..), (n, c)) in counts {
        if best.get(&model).map_or(true, |(m, _)| n > *m) {
            best.insert(model, (n, c));
        }
    }
    Ok(best.into_iter().map(|(m, (_, c))| (m, c)).collect())
}

/// Reads the events from the file of a map that the tool wrote on the SD
/// card, if there is one.
pub fn read_map_override(sd_dir: &str, map: usize) -> Option<MapEvents> {
    let raw = std::fs::read(crate::plugin_dir::maps(sd_dir, "zone").join(format!("{map}.bin"))).ok()?;
    let parts = map_parts(&raw).ok()?;
    MapEvents::parse(parts.get(1)?).ok()
}

/// The events with the script that runs at the entry of the map as the file has it now: the Script page edits it, and a change of the
/// events keeps it.
fn with_entry_script_of(events: &MapEvents, pack: &[u8]) -> MapEvents {
    let mut events = events.clone();
    let now = gen6_core::bundle::split(pack).ok().and_then(|(_, parts)| parts.get(1).and_then(|part| MapEvents::parse(part).ok()));
    if let Some(now) = now {
        (events.tail, events.head) = (now.tail, now.head);
    }
    events
}

/// Writes the pack of a map with new events in the folder `map` of the SD
/// card (the plugin gives it to the game in place of the pack of the archive).
pub fn write_map_override(arc_dir: &str, sd_dir: &str, map: usize, events: &MapEvents) -> Result<String, String> {
    let maps = garc::read(&crate::garc::locate(arc_dir, crate::garc::Archive::Maps))?;
    let raw = zone_bytes(&maps, map).ok_or("no such map")?;
    let compressed = raw.first() == Some(&0x11);
    let pack_bytes = unpack(&raw)?;
    let pack_new = gen6_core::bundle::replace_part_with(&pack_bytes, 1, &with_entry_script_of(events, &pack_bytes).to_bytes(), 4)?;
    let bytes = if compressed { gen6_core::lz::compress_lz11(&pack_new) } else { pack_new };
    let folder = crate::plugin_dir::maps(sd_dir, "zone");
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let path = folder.join(format!("{map}.bin"));
    gen6_core::write_whole(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    crate::edit::write_index(&folder, map, bytes.len())?;
    Ok(format!("{} ({} bytes)", path.display(), bytes.len()))
}

/// Gives the file of a map on the SD card its events of the game again. The rest of the file (the settings, the water and the wild
/// Pokémon, that other pages edit) stays: the file leaves the card only when all of it is again the one of the game. True when the
/// events of the file changed.
fn restore_game_events(arc_dir: &str, sd_dir: &str, map: usize) -> Result<bool, String> {
    let folder = crate::plugin_dir::maps(sd_dir, "zone");
    let file = folder.join(format!("{map}.bin"));
    let Ok(raw) = std::fs::read(&file) else { return Ok(false) };
    let maps = garc::read(&crate::garc::locate(arc_dir, crate::garc::Archive::Maps))?;
    let game = maps.get(map).and_then(|f| f.first()).ok_or("no such map")?;
    let events = map_parts(game)?.get(1).cloned().ok_or("the map has no events")?;
    let current = unpack(&raw)?;
    let events = with_entry_script_of(&MapEvents::parse(&events)?, &current).to_bytes();
    let restored = gen6_core::bundle::replace_part_with(&current, 1, &events, 4)?;
    if restored == unpack(game)? {
        std::fs::remove_file(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        crate::edit::remove_index(&folder, map)?;
        return Ok(true);
    }
    if restored == current {
        return Ok(false);
    }
    let bytes = if raw.first() == Some(&0x11) { gen6_core::lz::compress_lz11(&restored) } else { restored };
    gen6_core::write_whole(&file, &bytes).map_err(|e| format!("{}: {e}", file.display()))?;
    crate::edit::write_index(&folder, map, bytes.len())?;
    Ok(true)
}

/// Gives the map its events of the game again: in the file of the map on the
/// SD card, and the records of the map leave `overworld/events.bin`.
pub fn reset_map(arc_dir: &str, sd_dir: &str, map: usize) -> Result<String, String> {
    // The file of a map that the tool made is the whole map (the game has only an empty one for it): it stays.
    if made_maps().contains(&map) {
        return Ok("this map was made by the tool: its file stays".into());
    }
    let mut done = Vec::new();
    if restore_game_events(arc_dir, sd_dir, map)? {
        done.push("the events of the file of the map");
    }
    let path = file_path(sd_dir);
    if let Ok(old) = std::fs::read(&path) {
        if read_records(&old).iter().any(|record| usize::from(record.map) == map) {
            let empty = MapEvents::default();
            put_records(&path, merge_file(&old, map, &empty, &empty))?;
            done.push("its records of overworld/events.bin");
        }
    }
    Ok(if done.is_empty() { "there was nothing to remove".to_string() } else { format!("removed {}", done.join(" and ")) })
}

/// True when `overworld/events.bin` has a record for the map.
pub fn map_has_records(sd_dir: &str, map: usize) -> bool {
    std::fs::read(file_path(sd_dir)).is_ok_and(|bytes| read_records(&bytes).iter().any(|record| usize::from(record.map) == map))
}

/// Gives the file of a map on the SD card its signs, its triggers and its warps of the game again (see [`restore_game_events`]).
pub fn remove_map_events(arc_dir: &str, sd_dir: &str, map: usize) -> Result<(), String> {
    // The file of a map that the tool made is the whole map: it stays.
    if made_maps().contains(&map) {
        return Ok(());
    }
    restore_game_events(arc_dir, sd_dir, map).map(|_| ())
}

/// Writes the records of the characters of a map in `overworld/events.bin`: a change for a character of
/// the game, a new record for a new one. The plugin puts them on the map when it loads it, with
/// their models. The records of the other maps stay; the file goes away when it has no record left.
pub fn write_character_records(sd_dir: &str, map: usize, base: &MapEvents, now: &MapEvents) -> Result<(), String> {
    let path = file_path(sd_dir);
    let old = std::fs::read(&path).unwrap_or_default();
    // Only the characters make records (the file of the map has the rest).
    let mut same_but_characters = base.clone();
    same_but_characters.signs = now.signs.clone();
    same_but_characters.triggers = now.triggers.clone();
    same_but_characters.warps = now.warps.clone();
    same_but_characters.decorations = Vec::new();
    put_records(&path, merge_file(&old, map, &same_but_characters, now))
}

/// Writes the file, or removes it when there is nothing to write.
fn put_records(path: &std::path::Path, bytes: Vec<u8>) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("{}: {e}", path.display());
    if bytes.is_empty() {
        return if path.exists() { std::fs::remove_file(path).map_err(fail) } else { Ok(()) };
    }
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(fail)?;
    }
    gen6_core::write_whole(path, bytes).map_err(fail)
}

/// The first bytes of `overworld/events.bin`, then the version of the format.
const SIGNATURE: &[u8; 4] = b"MEVT";
const VERSION: u16 = 1;
/// The sizes of the header (signature, version, number of records) and of a record.
const HEADER_SIZE: usize = 8;
const RECORD_SIZE: usize = 72;

/// One change of a map: 72 bytes, little-endian. The map (2 bytes), the kind (`S` sign, `T` trigger, `W` warp, `C` character,
/// `D` decoration), 1 for a new event, the number of the event (2 bytes), 2 bytes that are not used, then 16 numbers of 4 bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChangeRecord {
    pub map: u16,
    pub kind: u8,
    pub add: bool,
    pub index: u16,
    pub fields: [i32; 16],
}

/// The records of a file. A file of another format has none.
pub fn read_records(bytes: &[u8]) -> Vec<ChangeRecord> {
    if bytes.len() < HEADER_SIZE || &bytes[..4] != SIGNATURE || u16::from_le_bytes([bytes[4], bytes[5]]) != VERSION {
        return Vec::new();
    }
    let count = u16::from_le_bytes([bytes[6], bytes[7]]) as usize;
    let half = |r: &[u8], at: usize| u16::from_le_bytes([r[at], r[at + 1]]);
    bytes[HEADER_SIZE..]
        .chunks_exact(RECORD_SIZE)
        .take(count)
        .map(|r| ChangeRecord {
            map: half(r, 0),
            kind: r[2],
            add: r[3] != 0,
            index: half(r, 4),
            fields: std::array::from_fn(|i| i32::from_le_bytes([r[8 + 4 * i], r[9 + 4 * i], r[10 + 4 * i], r[11 + 4 * i]])),
        })
        .collect()
}

/// The bytes of a file with these records: nothing without a record.
fn write_records(records: &[ChangeRecord]) -> Vec<u8> {
    if records.is_empty() {
        return Vec::new();
    }
    let mut bytes = Vec::with_capacity(HEADER_SIZE + records.len() * RECORD_SIZE);
    bytes.extend_from_slice(SIGNATURE);
    bytes.extend_from_slice(&VERSION.to_le_bytes());
    bytes.extend_from_slice(&(records.len() as u16).to_le_bytes());
    for record in records {
        bytes.extend_from_slice(&record.map.to_le_bytes());
        bytes.push(record.kind);
        bytes.push(u8::from(record.add));
        bytes.extend_from_slice(&record.index.to_le_bytes());
        bytes.extend_from_slice(&[0, 0]);
        for field in record.fields {
            bytes.extend_from_slice(&field.to_le_bytes());
        }
    }
    bytes
}

fn sign_from(f: &[i32; 16]) -> Sign {
    Sign {
        raw: Vec::new(),
        x: f[0] as i16,
        z: f[1] as i16,
        width: f[2] as u16,
        depth: f[3] as u16,
        height: f[4] as i32,
        id: f[5] as u16,
        facing: f[6] as u8,
        kind: f[7] as u16,
    }
}

fn trigger_from(f: &[i32; 16]) -> Trigger {
    Trigger {
        raw: Vec::new(),
        x: f[0] as u16,
        z: f[1] as u16,
        width: f[2] as u16,
        depth: f[3] as u16,
        height: f[4] as i16,
        id: f[5] as u16,
        work_id: f[6] as u16,
        param: f[7] as u16,
        check_kind: f[8] as u16,
    }
}

fn warp_from(f: &[i32; 16]) -> Warp {
    Warp {
        raw: Vec::new(),
        x: f[0] as i16,
        y: f[1] as i16,
        z: f[2] as i16,
        width: f[3] as u16,
        depth: f[4] as u16,
        map: f[5] as u16,
        exit: f[6] as u16,
        facing: f[7] as u8,
        kind: f[8] as u8,
    }
}

fn apply_character(c: &mut Character, f: &[i32; 16]) {
    c.x = f[0] as u16;
    c.z = f[1] as u16;
    c.height = f[2] as f32;
    c.facing = f[3] as u8;
    c.script = f[4] as u16;
    c.movement = f[5] as u16;
    c.interaction = f[6] as u16;
    c.param = [f[7] as u16, f[8] as u16, f[9] as u16];
    c.hide_flag = f[10] as u16;
    c.model = f[11] as u16;
    c.trigger = [f[12] as i16, f[13] as i16, f[14] as i16, f[15] as i16];
}

/// A character that does not come from the game: the same fields as a record
/// of the game, with the usual values.
#[allow(unused_variables)]
pub fn new_character(map: u16, local_id: u16, x: u16, z: u16, height: f32) -> Character {
    Character {
        raw: Vec::new(),
        local_id,
        model: 0,
        movement: 0,
        interaction: 0,
        hide_flag: 0,
        script: 65535,
        facing: 0,
        param: [0; 3],
        // As the characters of the game have them: a box of one tile, no map in the three numbers of map, alias 0.
        trigger: [0, 0, 1, 1],
        maps: [65535; 3],
        alias: 0,
        position_kind: 0,
        x,
        z,
        height,
    }
}

/// Applies the records of the file that are for a map to its events.
pub fn apply_file(map: usize, events: &mut MapEvents, bytes: &[u8]) {
    let shipped = (events.signs.len(), events.triggers.len(), events.warps.len(), events.characters.len());
    for record in read_records(bytes).iter().filter(|record| usize::from(record.map) == map) {
        let (index, f) = (usize::from(record.index), &record.fields);
        match (record.kind, record.add) {
            (b'S', false) if index < shipped.0 => {
                // The bytes of the record of the game that the file does not give stay.
                let raw = std::mem::take(&mut events.signs[index].raw);
                events.signs[index] = Sign { raw, ..sign_from(f) };
            }
            (b'S', true) => events.signs.push(sign_from(f)),
            (b'T', false) if index < shipped.1 => {
                let raw = std::mem::take(&mut events.triggers[index].raw);
                events.triggers[index] = Trigger { raw, ..trigger_from(f) };
            }
            (b'T', true) => events.triggers.push(trigger_from(f)),
            (b'W', false) if index < shipped.2 => {
                let raw = std::mem::take(&mut events.warps[index].raw);
                events.warps[index] = Warp { raw, ..warp_from(f) };
            }
            (b'W', true) => events.warps.push(warp_from(f)),
            (b'C', false) if index < shipped.3 => apply_character(&mut events.characters[index], f),
            (b'C', true) => {
                let mut c = new_character(map as u16, events.characters.len() as u16, 0, 0, 0.0);
                apply_character(&mut c, f);
                events.characters.push(c);
            }
            (b'D', true) => events.decorations.push(Decoration { x: f[0] as u16, z: f[1] as u16, height: f[2] as f32, facing: f[3] as u8, id: f[4] as u16 }),
            _ => {}
        }
    }
}

/// The 16 numbers of a record: `values`, then zeros.
fn fields(values: &[i32]) -> [i32; 16] {
    std::array::from_fn(|i| values.get(i).copied().unwrap_or(0))
}

fn sign_fields(s: &Sign) -> [i32; 16] {
    fields(&[s.x.into(), s.z.into(), s.width.into(), s.depth.into(), s.height, s.id.into(), s.facing.into(), s.kind.into()])
}

fn trigger_fields(t: &Trigger) -> [i32; 16] {
    fields(&[t.x.into(), t.z.into(), t.width.into(), t.depth.into(), t.height.into(), t.id.into(), t.work_id.into(), t.param.into(), t.check_kind.into()])
}

fn warp_fields(w: &Warp) -> [i32; 16] {
    fields(&[w.x.into(), w.y.into(), w.z.into(), w.width.into(), w.depth.into(), w.map.into(), w.exit.into(), w.facing.into(), w.kind.into()])
}

fn character_fields(c: &Character) -> [i32; 16] {
    let [a, b, d] = c.param.map(i32::from);
    let [e, f, g, h] = c.trigger.map(i32::from);
    fields(&[c.x.into(), c.z.into(), c.height as i32, c.facing.into(), c.script.into(), c.movement.into(), c.interaction.into(), a, b, d, c.hide_flag.into(), c.model.into(), e, f, g, h])
}

fn decoration_fields(d: &Decoration) -> [i32; 16] {
    fields(&[d.x.into(), d.z.into(), d.height as i32, d.facing.into(), d.id.into()])
}

/// The file with the changes of a map: the records of the other maps stay, and the records of this map are written again from
/// the difference between the events of the game (`base`) and the events now. Nothing when no record is left.
pub fn merge_file(old: &[u8], map: usize, base: &MapEvents, now: &MapEvents) -> Vec<u8> {
    let mut records = read_records(old);
    records.retain(|record| usize::from(record.map) != map);
    let mut push = |kind: u8, add: bool, index: usize, fields: [i32; 16]| records.push(ChangeRecord { map: map as u16, kind, add, index: index as u16, fields });
    for (i, s) in now.signs.iter().enumerate() {
        if i >= base.signs.len() {
            push(b'S', true, i - base.signs.len(), sign_fields(s));
        } else if *s != base.signs[i] {
            push(b'S', false, i, sign_fields(s));
        }
    }
    for (i, t) in now.triggers.iter().enumerate() {
        if i >= base.triggers.len() {
            push(b'T', true, i - base.triggers.len(), trigger_fields(t));
        } else if *t != base.triggers[i] {
            push(b'T', false, i, trigger_fields(t));
        }
    }
    for (i, w) in now.warps.iter().enumerate() {
        if i >= base.warps.len() {
            push(b'W', true, i - base.warps.len(), warp_fields(w));
        } else if *w != base.warps[i] {
            push(b'W', false, i, warp_fields(w));
        }
    }
    for (i, c) in now.characters.iter().enumerate() {
        if i >= base.characters.len() {
            push(b'C', true, i - base.characters.len(), character_fields(c));
        } else if *c != base.characters[i] {
            push(b'C', false, i, character_fields(c));
        }
    }
    for (i, d) in now.decorations.iter().enumerate() {
        push(b'D', true, i, decoration_fields(d));
    }
    write_records(&records)
}

/// The place of the file: `events.bin` in the folder of the maps.
pub fn file_path(sd_dir: &str) -> PathBuf {
    crate::plugin_dir::maps(sd_dir, "events.bin")
}

/// The place in a block (units, from the middle of the block) of a tile of the
/// map, for the block that is at (`column`, `row`) of the matrix.
pub fn tile_to_local(tile: f32, block_index: usize) -> f32 {
    (tile - (block_index * BLOCK_TILES) as f32) * TILE - 360.0
}

/// The tile of the map that is at a place of the block.
pub fn local_to_tile(local: f32, block_index: usize) -> f32 {
    (local + 360.0) / TILE + (block_index * BLOCK_TILES) as f32
}

#[cfg(test)]
mod matrix_test {
    /// With the dump of the game: the world of Slateport City has one map and no grid of maps; the one of the region has one.
    #[test]
    fn only_a_world_of_several_maps_has_a_grid_of_maps() {
        let Ok(dir) = std::env::var("GEN6_DUMP") else { return };
        // The dump tells the game, and so the numbers of the archives.
        gen6_core::Dump::open(&dir).unwrap();
        // The matrix 13 is the one of Slateport City in Omega Ruby and Alpha Sapphire.
        if !gen6_core::game::Game::current().is_x_y() {
            let city = super::read_matrix(&dir, "", 13).unwrap();
            assert_eq!((city.width, city.height, city.zones.len()), (2, 2, 0));
        }
        let worlds = super::list_worlds(&dir).unwrap();
        let grids = (0..worlds.len().min(40)).filter_map(|m| super::read_matrix(&dir, "", m).ok()).filter(|m| !m.zones.is_empty()).count();
        assert!(grids > 0);
    }
}

#[cfg(test)]
mod zone_pack_test {
    use super::*;

    /// With the dump of the game: a copy of a map of another world takes the tileset and the world of its new place.
    #[test]
    fn a_copy_of_a_map_of_another_world_takes_the_world_of_its_place() {
        let Ok(dir) = std::env::var("GEN6_DUMP") else { return };
        let worlds = list_worlds(&dir).unwrap();
        let (from, here) = (worlds.iter().find(|w| w.matrix == 13).unwrap().maps[0], worlds.iter().find(|w| w.matrix != 13 && w.matrix != 0).unwrap().maps[0]);
        let sd = std::env::temp_dir().join("gen6_zone_pack_test");
        write_zone_pack(&dir, sd.to_str().unwrap(), 1, from, here, &MapEvents::default()).unwrap();
        let written = std::fs::read(crate::plugin_dir::maps(sd.to_str().unwrap(), "zone").join("1.bin")).unwrap();
        let new = map_parts(&written).unwrap()[0].clone();
        let maps = garc::read(&crate::garc::locate(&dir, crate::garc::Archive::Maps)).unwrap();
        let place = map_parts(&zone_bytes(&maps, here).unwrap()).unwrap()[0].clone();
        assert_eq!(new[2..6], place[2..6]);
        assert_eq!(u16_at(&new, 26), 1);
        std::fs::remove_dir_all(sd).unwrap();
    }
}

#[cfg(test)]
mod new_block_test {
    use super::*;

    /// With the dump of the game: a new block has the number after the game, and its file of the SD card is read back.
    #[test]
    fn a_new_block_is_read_from_the_sd_card() {
        let Ok(dir) = std::env::var("GEN6_DUMP") else { return };
        let sd = std::env::temp_dir().join(format!("gen6_new_block_{}", std::process::id()));
        let numbers = new_block_numbers(sd.to_str().unwrap());
        assert_eq!(numbers[..2], [game_blocks(), game_blocks() + 1]);
        let mut copy = crate::edit::EditableBlock::load_game(&dir, 1).unwrap();
        copy.id = game_blocks();
        let file = copy.save(sd.to_str().unwrap()).unwrap();
        let again = crate::edit::EditableBlock::from_file(&file, game_blocks()).unwrap();
        assert_eq!(again.to_bytes().unwrap(), copy.to_bytes().unwrap());
        assert!(!new_block_numbers(sd.to_str().unwrap()).contains(&game_blocks()));
        std::fs::remove_dir_all(sd).unwrap();
    }
}

#[cfg(test)]
mod place_name_tests {
    use gen6_core::text::TextFile;

    #[test]
    fn a_new_place_name_goes_after_the_last_line_of_every_language() {
        let mut files = vec![TextFile::with_empty_lines(4), TextFile::with_empty_lines(4)];
        files[0].set_text(2, "Route 101").unwrap();
        // A name of the game keeps its line.
        assert_eq!(super::place_name_line(&mut files, "Route 101").unwrap(), 2);
        let line = super::place_name_line(&mut files, "Route 1").unwrap();
        assert_eq!(line, 4);
        for file in &files {
            assert_eq!((file.len(), file.text(line).as_deref()), (6, Some("Route 1")));
        }
        assert_eq!(super::place_name_line(&mut files, "Route 1").unwrap(), 4);
    }
}

#[cfg(test)]
mod map_after_the_game_test {
    use super::*;

    /// With the dump of the game: a map after the maps of the game has its file, and the table of the settings grows to the
    /// size that the plugin accepts.
    #[test]
    fn a_map_after_the_game_makes_the_table_grow() {
        let Ok(dir) = std::env::var("GEN6_DUMP") else { return };
        gen6_core::Dump::open(&dir).unwrap();
        // The table of the settings is the file after the maps of the game.
        let table_file = if is_x_y() { 360 } else { 536 };
        let sd = std::env::temp_dir().join(format!("gen6_new_map_{}", std::process::id()));
        let sd_text = sd.to_str().unwrap();
        assert_eq!(new_map_numbers(sd_text)[0], first_new_map());
        write_zone_pack(&dir, sd_text, first_new_map(), 6, 6, &MapEvents::default()).unwrap();
        write_zone_table(&dir, sd_text, first_new_map()).unwrap();
        // The card puts the files of Omega Ruby and Alpha Sapphire in the folder of the game. It does not move them for X and Y.
        let files = if is_x_y() { sd.clone() } else { sd.join(gen6_core::game::Game::current().title_id()) };
        let table = std::fs::read(files.join(format!("zone/{table_file}.bin"))).unwrap();
        assert_eq!(table.len(), MAP_LIMIT * 56);
        let pack = unpack(&std::fs::read(files.join(format!("zone/{}.bin", first_new_map()))).unwrap()).unwrap();
        let (_, parts) = gen6_core::bundle::split(&pack).unwrap();
        assert_eq!(&table[first_new_map() * 56..first_new_map() * 56 + 56], &parts[0][..56]);
        // The map before it is the one of the game.
        assert_eq!(new_map_numbers(files.to_str().unwrap())[0], first_new_map() + 1);
        let index = std::fs::read(files.join("zone/index.bin")).unwrap();
        assert!(gen6_core::file_lists::parse_index(&index).unwrap().contains(&(table_file, (MAP_LIMIT * 56) as u32)));
        std::fs::remove_dir_all(sd).unwrap();
    }
}

#[cfg(test)]
mod decoration_test {
    use super::*;

    #[test]
    fn a_decoration_goes_to_the_file_and_comes_back() {
        let base = MapEvents::default();
        let mut now = MapEvents::default();
        now.decorations.push(Decoration { x: 12, z: 30, height: 74.0, facing: 1, id: 3 });
        now.decorations.push(Decoration { x: 5, z: 6, height: 0.0, facing: 2, id: 100 });
        let bytes = merge_file(&[], 9, &base, &now);
        // The plugin reads this layout: 8 bytes, then 72 for each record.
        assert_eq!((&bytes[..8], bytes.len()), (&b"MEVT\x01\x00\x02\x00"[..], 8 + 2 * 72));
        assert_eq!(&bytes[8..20], &[9, 0, b'D', 1, 0, 0, 0, 0, 12, 0, 0, 0]);
        let mut back = MapEvents::default();
        apply_file(9, &mut back, &bytes);
        assert_eq!(back.decorations, now.decorations);
        // The records of another map do not come in, and stay when this map changes.
        let mut other = MapEvents::default();
        apply_file(10, &mut other, &bytes);
        assert!(other.decorations.is_empty());
        assert_eq!(read_records(&merge_file(&bytes, 10, &base, &now)).len(), 4);
        assert!(merge_file(&bytes, 9, &base, &base).is_empty(), "no record, no file");
        // The turn swaps the tiles: a desk of 3 by 1 faces the side with 1 by 3.
        let desk = Decoration { x: 0, z: 0, height: 0.0, facing: 2, id: 2 };
        assert_eq!(desk.size(), (1, 3));
        assert_eq!(crate::decoration::NAMES.len(), crate::decoration::SIZES.len());
    }

    #[test]
    fn each_kind_of_event_keeps_its_values() {
        let base = MapEvents::default();
        let mut now = MapEvents::default();
        now.signs.push(Sign { raw: Vec::new(), x: -2, z: 3, width: 1, depth: 2, height: -90000, id: 65535, facing: 4, kind: 1 });
        now.triggers.push(Trigger { raw: Vec::new(), x: 1, z: 2, width: 3, depth: 4, height: -5, id: 6, work_id: 7, param: 8, check_kind: 9 });
        now.warps.push(Warp { raw: Vec::new(), x: -1, y: 2, z: 3, width: 4, depth: 5, map: 6, exit: 7, facing: 8, kind: 9 });
        let mut character = new_character(3, 0, 10, 11, 12.0);
        (character.script, character.param, character.trigger) = (32100, [1, 2, 3], [-1, -2, 3, 4]);
        now.characters.push(character);
        let mut back = MapEvents::default();
        apply_file(3, &mut back, &merge_file(&[], 3, &base, &now));
        assert!(back == now);
    }
}
