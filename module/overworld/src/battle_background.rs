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

//! The pictures of the battle backgrounds of a map that comes from the other pair of games.
//!
//! A background is made of pieces (the ground, the plate under the Pokémon, the far ground), one file of an archive for each
//! piece. Each game has a table for each kind of piece: the file of each scenery of a battle. The maps and the tiles give the
//! sceneries. For each scenery of the source map, the piece that the open game reads for the new map gets a new file with the
//! models of the source. The plugin reads it in place of the piece of the game while the player is on the map.
//!
//! The files of the folder `battle/map_background`:
//! - `<file>.bin`: a new file of the archive, and `index.bin` with their numbers and sizes;
//! - `map_<map>.bin`: the number of pairs, then for each one the piece of the game and its new file (16 bits each).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use gen6_core::model_version::{convert, ORAS, XY};

/// The first number of the new files: after the files of the two games, and after the ones of the pack of the pieces.
const FIRST_NEW_FILE: usize = 512;
/// The new files of the pieces with six parts come after the other ones: a piece has the number of parts of the piece that it
/// replaces.
const SIX_PARTS: usize = 256;
/// The places of the parts in a file of several models are multiples of this.
const ALIGNMENT: usize = 0x80;

/// The files of one game that give its pieces.
struct Game {
    archive: &'static str,
    /// The files of the grass, of the forest and of the shore (the sceneries 1, 4 and 5) in the table of each kind of piece,
    /// and the module that has this table.
    tables: [(&'static str, [u32; 3]); 3],
}

const X_Y: Game = Game { archive: "a/1/4/6", tables: [("DllBackGround.cro", [26, 57, 55]), ("DllBattle.cro", [123, 125, 113]), ("DllBackGround.cro", [3, 11, 10])] };
const OMEGA_ALPHA: Game = Game { archive: "a/1/3/6", tables: [("DllBackGround.cro", [94, 97, 88]), ("DllBattle.cro", [150, 151, 135]), ("DllBackGround.cro", [11, 13, 8])] };

/// The number of sceneries of a table that the import can read.
const SCENERIES: usize = 64;

/// The table of a module that gives these files to the sceneries 1, 4 and 5: the file of each scenery from 0.
fn find_table(module: &[u8], [grass, forest, shore]: [u32; 3]) -> Option<Vec<u32>> {
    let words: Vec<u32> = module.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    let at = words.windows(6).position(|w| w[1] == grass && w[4] == forest && w[5] == shore)?;
    Some(words[at..].iter().copied().take(SCENERIES).collect())
}

/// The tables of the grounds, the plates and the far grounds of a game.
fn tables(game: &Game, folder: &Path) -> Result<Vec<Vec<u32>>, String> {
    game.tables
        .iter()
        .map(|&(module, files)| {
            let path = folder.join(module);
            let data = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            find_table(&data, files).ok_or_else(|| format!("{}: the table of the backgrounds is not found.", path.display()))
        })
        .collect()
}

fn plain(file: &[u8]) -> Result<Vec<u8>, String> {
    if file.first() == Some(&0x11) {
        gen6_core::lz::decompress(file)
    } else {
        Ok(file.to_vec())
    }
}

/// The kind of the plates in the tables of a game, and the scenery of the grass.
const PLATE: usize = 1;
const GRASS: usize = 1;

/// The parts of one side of a plate: a model, then its two animations.
const SIDE_PARTS: usize = 3;

/// The piece `source` in the form `version`, with the parts of the piece `own` that it replaces.
///
/// A plate keeps its animations: with the converted ones, the game does not show it. A large plate has one model for each
/// side, and the second model cannot draw the lines of the first one: a large plate that takes a source with only one model
/// takes the second one from `second`, a large plate of the game of the source.
fn piece_for(source: &[u8], own: &[u8], version: u8, second: &[u8]) -> Result<Vec<u8>, String> {
    let model = |part: &[u8]| if part.starts_with(b"BCH\0") { convert(part, version) } else { Ok(part.to_vec()) };
    if !own.starts_with(b"BG") {
        return model(source);
    }
    let parts = gen6_core::bundle::split(source)?.1;
    let count = gen6_core::bundle::split(own)?.1.len();
    let second = if count == 6 && parts.len() == 3 { gen6_core::bundle::split(second)?.1 } else { Vec::new() };
    let mut pack = own.to_vec();
    let plate = count % SIDE_PARTS == 0;
    for index in 0..count {
        if plate && index % SIDE_PARTS != 0 {
            continue;
        }
        let large = if index >= parts.len() { second.get(index) } else { None };
        let mut part = model(large.or_else(|| parts.get(index % parts.len())).ok_or("A background has no parts.")?)?;
        part.resize(part.len().next_multiple_of(ALIGNMENT), 0);
        pack = gen6_core::bundle::replace_part_with(&pack, index, &part, ALIGNMENT)?;
    }
    Ok(pack)
}

/// Writes `index.bin`: the numbers and the sizes of the new files of the folder.
fn write_index(folder: &Path) -> Result<(), String> {
    let mut files = BTreeMap::new();
    for entry in std::fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))?.flatten() {
        let number = entry.path().file_stem().and_then(|stem| stem.to_str()?.parse::<u32>().ok());
        if let (Some(number), Ok(data)) = (number, entry.metadata()) {
            files.insert(number, data.len() as u32);
        }
    }
    let mut data = (files.len() as u32).to_le_bytes().to_vec();
    data.extend(files.iter().flat_map(|(file, size)| [file.to_le_bytes(), size.to_le_bytes()].concat()));
    let path = folder.join("index.bin");
    gen6_core::write_whole(&path, &data).map_err(|e| format!("{}: {e}", path.display()))
}

/// Gives the map `map` the pictures of the battles of its source. `open` and `source` are the folders of the files of the open
/// game and of the game of the source; `to_x_y` tells that the open game is X or Y. Each pair of `sceneries` is a scenery of
/// the source and the one that the new map has in the open game: the first pair of a scenery of the open game wins.
pub fn bring(open: &Path, source: &Path, to_x_y: bool, sd: &str, map: usize, sceneries: &[(u32, u32)]) -> Result<usize, String> {
    let (own, other, version) = if to_x_y { (&X_Y, &OMEGA_ALPHA, XY) } else { (&OMEGA_ALPHA, &X_Y, ORAS) };
    let (own_tables, other_tables) = (tables(own, open)?, tables(other, source)?);
    let own_files = gen6_core::Garc::open(&open.join(own.archive))?;
    let other_files = gen6_core::Garc::open(&source.join(other.archive))?;
    let folder = Path::new(sd).join("battle").join("map_background");
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let grass_plate = other_tables.get(PLATE).and_then(|table| table.get(GRASS)).and_then(|&piece| other_files.first_file(piece as usize));
    let second = plain(grass_plate.ok_or("The plate of the grass is not found.")?)?;
    let mut pairs = Vec::new();
    let mut done = BTreeSet::new();
    for &(from, to) in sceneries {
        for (from_table, to_table) in other_tables.iter().zip(&own_tables) {
            let (Some(&piece), Some(&replaced)) = (from_table.get(from as usize), to_table.get(to as usize)) else { continue };
            if done.contains(&replaced) {
                continue;
            }
            let (Some(new), Some(raw)) = (other_files.first_file(piece as usize), own_files.first_file(replaced as usize)) else { continue };
            // A piece that cannot be converted stays the one of the game.
            let Ok((new, old)) = plain(new).and_then(|new| Ok((new, plain(raw)?))) else { continue };
            let Ok(made) = piece_for(&new, &old, version, &second) else { continue };
            let six = old.starts_with(b"BG") && gen6_core::bundle::split(&old)?.1.len() == 6;
            let number = FIRST_NEW_FILE + piece as usize + if six { SIX_PARTS } else { 0 };
            // The file is compressed when the one of the game is.
            let bytes = if raw.first() == Some(&0x11) { gen6_core::lz::compress_lz11(&made) } else { made };
            let path = folder.join(format!("{number}.bin"));
            gen6_core::write_whole(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            done.insert(replaced);
            pairs.extend([replaced as u16, number as u16]);
        }
    }
    write_index(&folder)?;
    let mut data = ((pairs.len() / 2) as u16).to_le_bytes().to_vec();
    data.extend(pairs.iter().flat_map(|number| number.to_le_bytes()));
    let path = folder.join(format!("map_{map}.bin"));
    gen6_core::write_whole(&path, &data).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(pairs.len() / 2)
}

#[cfg(test)]
mod test {
    use super::*;

    /// A bundle of parts that are not models.
    fn pack(parts: &[&[u8]]) -> Vec<u8> {
        let mut data = b"BG".to_vec();
        data.extend((parts.len() as u16).to_le_bytes());
        let mut at = 4 + 4 * (parts.len() + 1);
        for part in parts.iter().copied().chain([&[][..]]) {
            data.extend((at as u32).to_le_bytes());
            at += part.len();
        }
        data.extend(parts.concat());
        data
    }

    #[test]
    fn a_large_plate_takes_its_second_model_from_a_large_plate_and_keeps_its_animations() {
        let (small, own, large) = (pack(&[b"a", b"b", b"c"]), pack(&[b"0".as_slice(); 6]), pack(&[b"u", b"v", b"w", b"x", b"y", b"z"]));
        let made = piece_for(&small, &own, ORAS, &large).unwrap();
        let firsts: Vec<u8> = gen6_core::bundle::split(&made).unwrap().1.iter().map(|part| part[0]).collect();
        assert_eq!(firsts, b"a00x00");
    }

    #[test]
    fn a_table_is_found_by_the_files_of_three_sceneries() {
        let module: Vec<u8> = [9u32, 0, 0, 26, 26, 26, 35, 57, 55, 54].iter().flat_map(|word| word.to_le_bytes()).collect();
        assert_eq!(find_table(&module, [26, 57, 55]).map(|table| table[..6].to_vec()), Some(vec![26, 26, 26, 35, 57, 55]));
        assert_eq!(find_table(&module, [94, 97, 88]), None);
    }
}
