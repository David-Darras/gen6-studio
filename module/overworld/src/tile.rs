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

//! The 32 bits of a tile of a block, field by field, and their form in each pair of games.
//!
//! | Field | X and Y | Omega Ruby and Alpha Sapphire |
//! |---|---|---|
//! | Flags | bits 0 to 10 | bits 0 to 11 |
//! | Sound of the steps | bits 11 to 15 | bits 12 to 16 |
//! | Scenery of a battle | bits 16 to 23 | bits 17 to 23 |
//! | Kind of the ground | bits 24 to 31 | bits 24 to 31 |

/// The first bit and the number of bits of each field.
struct Layout {
    flags: (u32, u32),
    steps: (u32, u32),
    scenery: (u32, u32),
    kind: (u32, u32),
}

const XY: Layout = Layout { flags: (0, 11), steps: (11, 5), scenery: (16, 8), kind: (24, 8) };
const ORAS: Layout = Layout { flags: (0, 12), steps: (12, 5), scenery: (17, 7), kind: (24, 8) };

/// The flags that stay at their place from one pair to the other: bits 0 to 6. The two pairs read the ones for no entry,
/// water, wild Pokémon, moves on a slant, shadow and no way for the trainers. Bit 4 goes through with no name, because only
/// one pair is seen to read it.
const SHARED_FLAGS: u32 = 0x7F;
const NO_ENTRY: u32 = 0x01;

/// The kinds of the ground that only Omega Ruby and Alpha Sapphire have.
const ONLY_ORAS: &[u32] = &[
    0x09, 0x0A, 0x1F, 0x2B, 0x2D, 0x41, 0x42, 0x60, 0x61, 0x69, 0x6A, 0x6B, 0x6C, 0x6D, 0x6E, 0x6F, 0x94, 0x95, 0x96, 0x97, 0xDF, 0xF7,
    0xF8, 0xF9, 0xFA, 0xFB, 0xFC, 0xFD, 0xFE,
];
/// The ash grass, which X and Y show as the green grass.
const ASH_GRASS: u32 = 0x1F;
const GREEN_GRASS: u32 = 0x20;
const WATER: u32 = 0x3D;
/// The value of a tile that has no data.
const NO_TILE: u32 = u32::MAX;

/// The scenery of a battle of X and Y for one of Omega Ruby and Alpha Sapphire, when X and Y have it. A map and a tile use
/// the same numbers. The first five are the same (grass, factory, cave, forest, shore), then X and Y have more kinds between
/// them: snow before the mountain, one before the palace, one before the cave of ice.
pub fn scenery_of_x_y(scenery: u32) -> Option<u32> {
    match scenery {
        1..=5 => Some(scenery),
        // Mountain, room, city, town.
        6..=9 => Some(scenery + 1),
        // Palace, link battle, water, sea.
        10..=13 => Some(scenery + 2),
        // The cave of ice, the cave of mirrors.
        14 => Some(17),
        15 => Some(20),
        // The gyms.
        16..=23 => Some(scenery + 8),
        _ => None,
    }
}

/// The opposite of [`scenery_of_x_y`]. The grass of the routes of X and Y (42) is grass.
pub fn scenery_of_oras(scenery: u32) -> Option<u32> {
    match scenery {
        42 => Some(1),
        _ => (1..=23).find(|&oras| scenery_of_x_y(oras) == Some(scenery)),
    }
}

/// The scenery of a tile in the form of the target. 0 is the scenery of the map. Water of a kind that the target does not
/// have takes the sea.
pub fn tile_scenery(scenery: u32, kind: u32, to_x_y: bool) -> u32 {
    if scenery == 0 {
        return 0;
    }
    let (found, sea) = if to_x_y { (scenery_of_x_y(scenery), 15) } else { (scenery_of_oras(scenery), 13) };
    found.unwrap_or(if kind == WATER { sea } else { 0 })
}

/// The scenery and the kind of the ground of a tile of X and Y (`x_y`) or of the other pair, when it has a scenery.
pub fn scenery_of_tile(tile: u32, x_y: bool) -> Option<(u32, u32)> {
    let layout = if x_y { XY } else { ORAS };
    let scenery = read(tile, layout.scenery);
    (tile != NO_TILE && scenery != 0).then(|| (scenery, read(tile, layout.kind)))
}

fn read(tile: u32, (first, length): (u32, u32)) -> u32 {
    (tile >> first) & ((1 << length) - 1)
}

/// The field with this value, or 0 when the value does not fit.
fn field(value: u32, (first, length): (u32, u32)) -> u32 {
    if value < 1 << length {
        value << first
    } else {
        0
    }
}

/// A tile of one pair in the form of the other: in the form of X and Y (`to_x_y`) or of the other pair. A kind that X and Y
/// do not have becomes plain ground, open or closed as the tile was.
pub fn convert(tile: u32, to_x_y: bool) -> u32 {
    if tile == NO_TILE {
        return tile;
    }
    let (from, to) = if to_x_y { (ORAS, XY) } else { (XY, ORAS) };
    let flags = read(tile, from.flags) & SHARED_FLAGS;
    let mut kind = read(tile, from.kind);
    if to_x_y && ONLY_ORAS.contains(&kind) {
        kind = match kind {
            ASH_GRASS => GREEN_GRASS,
            _ => u32::from(flags & NO_ENTRY != 0),
        };
    }
    let scenery = tile_scenery(read(tile, from.scenery), kind, to_x_y);
    field(flags, to.flags) | field(read(tile, from.steps), to.steps) | field(scenery, to.scenery) | field(kind, to.kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_water_of_a_battle_keeps_its_scenery() {
        // Water with the scenery of a pond: 12 in Omega Ruby and Alpha Sapphire, 14 in X and Y.
        let (oras, xy) = (0x3D00_0000 | 12 << 17, 0x3D00_0000 | 14 << 16);
        assert_eq!((convert(oras, true), convert(xy, false)), (xy, oras));
    }

    #[test]
    fn each_field_goes_to_its_place() {
        // Tall grass, long grass, a wall with a shadow and open ground with a shadow.
        for (xy, oras) in [(0x2000_2004, 0x2000_4004), (0x2700_2804, 0x2700_5004), (0x0100_0021, 0x0100_0021), (0x20, 0x20)] {
            assert_eq!((convert(oras, true), convert(xy, false)), (xy, oras), "{oras:#010x}");
        }
        // A flag and a kind that X and Y do not have.
        assert_eq!(convert(0x6000_0801, true), 0x0100_0001);
        assert_eq!(convert(NO_TILE, true), NO_TILE);
    }
}
