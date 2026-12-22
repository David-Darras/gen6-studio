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

//! The check of the maps: what the game would do wrong with the events and the tiles that the user changed.
//!
//! Only what differs from the game is looked at: the game itself has events that these rules would report.

use std::collections::{BTreeMap, BTreeSet};

use super::*;
use crate::edit::EditableBlock;

/// A problem of a map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapProblem {
    pub map: usize,
    pub text: String,
}

struct Game<'a> {
    arc_dir: &'a str,
    sd_dir: &'a str,
    zones: Vec<Vec<Vec<u8>>>,
    blocks: BTreeMap<usize, Option<Vec<u32>>>,
}

impl Game<'_> {
    /// The parts of the file of a map: the one of the SD card, else the one of the game.
    fn parts(&self, map: usize) -> Option<Vec<Vec<u8>>> {
        let own = std::fs::read(crate::plugin_dir::maps(self.sd_dir, "zone").join(format!("{map}.bin")));
        let raw = match own {
            Ok(bytes) => bytes,
            Err(_) => self.zones.get(map)?.first()?.clone(),
        };
        map_parts(&raw).ok()
    }

    fn events(&self, map: usize) -> Option<MapEvents> {
        MapEvents::parse(self.parts(map)?.get(1)?).ok()
    }

    /// The events of the game: none for a map that the game does not have.
    fn game_events(&self, map: usize) -> MapEvents {
        let parts = self.zones.get(map).and_then(|f| f.first()).and_then(|raw| map_parts(raw).ok());
        parts.and_then(|p| MapEvents::parse(p.get(1)?).ok()).unwrap_or_default()
    }

    /// The kinds of the tiles of a block, row after row (40 x 40).
    fn tiles(&mut self, block: usize) -> Option<&Vec<u32>> {
        let (arc_dir, sd_dir) = (self.arc_dir, self.sd_dir);
        self.blocks
            .entry(block)
            .or_insert_with(|| {
                let own = crate::plugin_dir::maps(sd_dir, "land").join(format!("{block}.bin"));
                let loaded = if own.is_file() { EditableBlock::from_file(&own, block) } else { EditableBlock::load_game(arc_dir, block) };
                let attributes = loaded.ok()?.attributes().ok()?;
                (attributes.width == BLOCK_TILES && attributes.cells.len() >= BLOCK_TILES * BLOCK_TILES).then_some(attributes.cells)
            })
            .as_ref()
    }
}

/// The numbers of the files of a folder of maps of the SD card.
fn own_files(sd_dir: &str, folder: &str) -> BTreeSet<usize> {
    let entries = std::fs::read_dir(crate::plugin_dir::maps(sd_dir, folder));
    entries.into_iter().flatten().flatten().filter_map(|e| e.file_name().to_str()?.strip_suffix(".bin")?.parse().ok()).collect()
}

/// Why a warp does not lead anywhere, if it does not.
fn warp_problem(game: &Game, warp: &Warp) -> Option<String> {
    let map = warp.map as usize;
    let Some(events) = game.events(map) else { return Some(format!("leads to the map {map}, which does not exist")) };
    (warp.exit as usize >= events.warps.len()).then(|| format!("leads to the door {} of the map {map}, which has {} doors", warp.exit, events.warps.len()))
}

/// The tile of the map where a thing is, and the block that holds it (None out of the blocks of the matrix).
fn place_of(layout: &MatrixLayout, (x, z): (usize, usize)) -> Option<usize> {
    let (column, row) = (x / BLOCK_TILES, z / BLOCK_TILES);
    if column >= layout.width || row >= layout.height {
        return None;
    }
    Some(layout.ids[row * layout.width + column] as usize).filter(|&id| is_block(id))
}

fn check_events(game: &mut Game, map: usize, layout: &MatrixLayout, found: &mut Vec<MapProblem>) {
    let Some(events) = game.events(map) else { return };
    let before = game.game_events(map);
    let mut add = |text: String| found.push(MapProblem { map, text });
    for warp in events.warps.iter().filter(|w| !before.warps.contains(w)) {
        let (x, z) = (warp.x as f32 / TILE, warp.z as f32 / TILE);
        if let Some(why) = warp_problem(game, warp) {
            add(format!("The door at the tile {}, {} {why}: the game can stop there.", x as usize, z as usize));
        }
    }
    let mut places: Vec<(&str, usize, usize, bool)> = Vec::new();
    for c in events.characters.iter().filter(|c| !before.characters.iter().any(|b| (b.x, b.z) == (c.x, c.z))) {
        places.push(("character", c.x as usize, c.z as usize, true));
    }
    for s in events.signs.iter().filter(|s| !before.signs.contains(s)) {
        places.push(("sign", s.x.max(0) as usize, s.z.max(0) as usize, false));
    }
    for t in events.triggers.iter().filter(|t| !before.triggers.contains(t)) {
        places.push(("trigger", t.x as usize, t.z as usize, false));
    }
    for w in events.warps.iter().filter(|w| !before.warps.contains(w)) {
        places.push(("door", (w.x as f32 / TILE).max(0.0) as usize, (w.z as f32 / TILE).max(0.0) as usize, false));
    }
    for (what, x, z, walks) in places {
        let Some(block) = place_of(layout, (x, z)) else {
            add(format!("A {what} is at the tile {x}, {z}, out of the map: the player cannot reach it."));
            continue;
        };
        let kind = game.tiles(block).map(|tiles| tiles[(z % BLOCK_TILES) * BLOCK_TILES + x % BLOCK_TILES]);
        if walks && kind.is_some_and(|k| k >> 24 == 1) {
            add(format!("A {what} stands on the blocked tile {x}, {z}."));
        }
    }
}

/// Tall grass needs a table of wild Pokémon on its map.
fn check_grass(game: &mut Game, map: usize, layout: &MatrixLayout, found: &mut Vec<MapProblem>) {
    if game.parts(map).is_some_and(|parts| parts.get(3).is_some_and(|table| table.iter().any(|&b| b != 0))) {
        return;
    }
    let own = own_files(game.sd_dir, "land");
    for (place, &block) in layout.ids.iter().enumerate() {
        let block = block as usize;
        if !own.contains(&block) {
            continue;
        }
        let (column, row) = (place % layout.width, place / layout.width);
        // The cells of 4 x 4 of the block that belong to this map.
        let mine: Vec<(usize, usize)> = (0..16)
            .map(|i| (i % 4, i / 4))
            .filter(|&(x, z)| layout.zones.get((row * 4 + z) * layout.width * 4 + column * 4 + x).is_some_and(|&m| m as usize == map))
            .collect();
        let grass = game.tiles(block).is_some_and(|tiles| {
            mine.iter().any(|&(x, z)| (0..10).any(|dz| (0..10).any(|dx| (31..=35).contains(&(tiles[(z * 10 + dz) * BLOCK_TILES + x * 10 + dx] >> 24)))))
        });
        if grass {
            found.push(MapProblem { map, text: format!("The block {block} has tall grass, and the map has no wild Pok\u{e9}mon: nothing appears there.") });
            return;
        }
    }
}

/// The problems of the maps that have a file on the SD card, or a block with one.
pub fn check_maps(arc_dir: &str, sd_dir: &str) -> Result<Vec<MapProblem>, String> {
    let (maps, blocks) = (own_files(sd_dir, "zone"), own_files(sd_dir, "land"));
    if maps.is_empty() && blocks.is_empty() {
        return Ok(Vec::new());
    }
    let zones = garc::read(&crate::garc::locate(arc_dir, crate::garc::Archive::Maps))?;
    let mut game = Game { arc_dir, sd_dir, zones, blocks: BTreeMap::new() };
    let mut layouts: BTreeMap<usize, MatrixLayout> = BTreeMap::new();
    let mut found = Vec::new();
    for map in 0..MAP_LIMIT {
        // The first part of the file of a map gives its matrix.
        let Some(matrix) = game.parts(map).and_then(|p| p.first().filter(|head| head.len() >= 6).map(|head| u16_at(head, 4) as usize)) else { continue };
        if !layouts.contains_key(&matrix) {
            let Ok(layout) = read_matrix(arc_dir, sd_dir, matrix) else { continue };
            layouts.insert(matrix, layout);
        }
        let layout = &layouts[&matrix];
        if maps.contains(&map) {
            check_events(&mut game, map, layout, &mut found);
        }
        if maps.contains(&map) || layout.zones.iter().any(|&m| m as usize == map) && layout.ids.iter().any(|&id| blocks.contains(&(id as usize))) {
            check_grass(&mut game, map, layout, &mut found);
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With the dump: nothing is reported for the game as it is, and a broken door and a lost sign are.
    #[test]
    fn the_changes_of_a_map_are_checked() {
        let Ok(dir) = std::env::var("GEN6_DUMP") else { return };
        gen6_core::Dump::open(&dir).unwrap();
        let card = std::env::temp_dir().join(format!("gen6_map_check_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&card);
        let sd = card.to_string_lossy().to_string();
        assert!(check_maps(&dir, &sd).unwrap().is_empty());
        let zones = garc::read(&crate::garc::locate(&dir, crate::garc::Archive::Maps)).unwrap();
        let folder = crate::plugin_dir::maps(&sd, "zone");
        std::fs::create_dir_all(&folder).unwrap();
        // A map of the game with doors, as it is.
        let map = (0..zones.len()).find(|&m| zones[m].first().and_then(|raw| map_parts(raw).ok()).and_then(|p| MapEvents::parse(p.get(1)?).ok()).is_some_and(|e| !e.warps.is_empty() && !e.signs.is_empty())).unwrap();
        let raw = unpack(&zones[map][0]).unwrap();
        std::fs::write(folder.join(format!("{map}.bin")), &raw).unwrap();
        assert_eq!(check_maps(&dir, &sd).unwrap(), Vec::new(), "the file of the game has nothing to report");
        // A door to nowhere, and a sign far away.
        let (_, parts) = gen6_core::bundle::split(&raw).unwrap();
        let mut events = MapEvents::parse(parts[1]).unwrap();
        events.warps[0].exit = 200;
        events.signs[0].x = 5000;
        let mut part = events.to_bytes();
        part.resize(part.len().div_ceil(gen6_core::bundle::ALIGNMENT) * gen6_core::bundle::ALIGNMENT, 0);
        std::fs::write(folder.join(format!("{map}.bin")), gen6_core::bundle::replace_part(&raw, 1, &part).unwrap()).unwrap();
        let found = check_maps(&dir, &sd).unwrap();
        assert!(found.iter().any(|p| p.map == map && p.text.contains("which has")), "{found:?}");
        assert!(found.iter().any(|p| p.text.contains("out of the map")), "{found:?}");
        // A map with tall grass whose table of wild Pokémon is emptied.
        let mut game = Game { arc_dir: &dir, sd_dir: &sd, zones, blocks: BTreeMap::new() };
        let is_grass = |k: &u32| (31..=35).contains(&(k >> 24));
        let (map, block) = (0..game.zones.len())
            .find_map(|m| {
                let matrix = game.parts(m).and_then(|p| p.first().filter(|h| h.len() >= 6).map(|h| u16_at(h, 4) as usize))?;
                let layout = read_matrix(&dir, "", matrix).ok()?;
                // A block whose four corners are of this map.
                let place = (0..layout.ids.len()).find(|&place| {
                    let (column, row) = (place % layout.width, place / layout.width);
                    let all = (0..16).all(|i| layout.zones.get((row * 4 + i / 4) * layout.width * 4 + column * 4 + i % 4).is_some_and(|&z| z as usize == m));
                    all && game.tiles(layout.ids[place] as usize).is_some_and(|t| t.iter().any(is_grass))
                })?;
                Some((m, layout.ids[place] as usize))
            })
            .unwrap();
        let land = crate::plugin_dir::maps(&sd, "land");
        std::fs::create_dir_all(&land).unwrap();
        let blocks = garc::read(&crate::garc::locate(&dir, crate::garc::Archive::Blocks)).unwrap();
        std::fs::write(land.join(format!("{block}.bin")), &blocks[block][0]).unwrap();
        let raw = unpack(&game.zones[map][0]).unwrap();
        let empty = vec![0u8; gen6_core::bundle::ALIGNMENT];
        std::fs::write(folder.join(format!("{map}.bin")), gen6_core::bundle::replace_part(&raw, 3, &empty).unwrap()).unwrap();
        let found = check_maps(&dir, &sd).unwrap();
        assert!(found.iter().any(|p| p.map == map && p.text.contains("tall grass")), "{map} {block} {found:?}");
        let zones = game.zones;
        // How many doors of the game itself the rule would report.
        let game = Game { arc_dir: &dir, sd_dir: "no_such_folder", zones, blocks: BTreeMap::new() };
        let (mut doors, mut odd) = (0, 0);
        for m in 0..game.zones.len() {
            for warp in game.game_events(m).warps {
                doors += 1;
                odd += usize::from(warp_problem(&game, &warp).is_some());
            }
        }
        println!("{odd} of the {doors} doors of the game lead nowhere for this rule");
        let _ = std::fs::remove_dir_all(card);
    }
}
