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

//! The props (houses, trees, doors) of a map of the other pair of games.
//!
//! A block has a list of props: the number of a model and a place in the world. The tileset of the world has one record
//! for each model that its maps can use, and the pictures of these models. The game loads all the models of the records
//! when it loads the world. The model of the number `n` is the file `n` of the archive of the props.
//!
//! A prop of the source takes a new number, after the files of the two games. Its model goes to the folder
//! `overworld/prop` of the card, its record goes to the tileset of the world, and its pictures too.

use std::collections::BTreeMap;
use std::path::Path;

use gen6_core::model_version::convert;

use crate::edit::{Prop, PROP_SIZE};

/// The number of the first new prop: the two pairs of games have 380 props.
pub const FIRST_NEW: u32 = 400;
/// The number of new props that the plugin reads.
const NEW_MAX: u32 = 512;
/// The size of a record of a tileset.
const RECORD: usize = 80;
/// The places of the values of a record: the number, the model file, the program, the shadow of the animations and the
/// parameter of the shake, then the part of the pack of each animation and the number of the child model.
const PROGRAM: usize = 4;
const ANIMATED: usize = 7;
const SHAKE: usize = 9;
const ANIMATIONS: usize = 12;
const ANIMATION_COUNT: usize = 16;
const CHILD: usize = 44;
const NONE: u16 = 0xFFFF;
/// The size of the models of the props of one world that the game expects at most.
pub const MODELS_MAX: usize = 0x150000;

fn half(bytes: &[u8], at: usize) -> u16 {
    bytes.get(at..at + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]))
}

fn set_half(bytes: &mut [u8], at: usize, value: u16) {
    bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

/// The records of the props of a tileset (the part 0 of its pack), by the number of the prop.
pub fn records(part: &[u8]) -> BTreeMap<u32, Vec<u8>> {
    let count = usize::from(half(part, 0));
    part.get(4..).unwrap_or_default().chunks_exact(RECORD).take(count).map(|record| (u32::from(half(record, 0)), record.to_vec())).collect()
}

/// The part 0 of a tileset with these records.
pub fn records_part(records: &BTreeMap<u32, Vec<u8>>) -> Vec<u8> {
    let mut part = (records.len() as u32).to_le_bytes().to_vec();
    records.values().for_each(|record| part.extend_from_slice(record));
    part.resize(part.len().next_multiple_of(gen6_core::bundle::ALIGNMENT), 0);
    part
}

/// The list of the props of a block (the part 3 of its pack).
pub fn list_part(props: &[Prop]) -> Vec<u8> {
    let mut part = (props.len() as u32).to_le_bytes().to_vec();
    for prop in props {
        part.extend(prop.kind.to_le_bytes());
        for value in prop.scale.iter().chain(&prop.turn).chain(&[prop.x, prop.y, prop.z]) {
            part.extend(value.to_bits().to_le_bytes());
        }
        part.extend(prop.tail.to_le_bytes());
    }
    debug_assert_eq!(part.len(), 4 + props.len() * PROP_SIZE);
    part.resize(part.len().next_multiple_of(gen6_core::bundle::ALIGNMENT), 0);
    part
}

/// A prop of the source in the form of the target: its model, its animations and its record.
pub struct Converted {
    pub pack: Vec<u8>,
    pub record: Vec<u8>,
}

/// Converts the pack and the record of a prop. An animation that cannot be converted is left out. `rename` changes the
/// names of the pictures of the pack.
pub fn convert_prop(pack: &[u8], record: &[u8], version: u8, rename: impl Fn(&mut [u8])) -> Result<Converted, String> {
    if record.len() != RECORD {
        return Err("The record of the prop is cut.".into());
    }
    let mut pack = if pack.first() == Some(&0x11) { gen6_core::lz::decompress(pack)? } else { pack.to_vec() };
    let count = gen6_core::bundle::ranges(&pack)?.len();
    let mut lost = Vec::new();
    for index in 0..count {
        let (start, end) = gen6_core::bundle::ranges(&pack)?[index];
        if !pack[start..end].starts_with(b"BCH\0") {
            continue;
        }
        let mut part = pack[start..end].to_vec();
        rename(&mut part);
        let mut made = match convert(&part, version) {
            Ok(made) => made,
            Err(error) if index == 0 => return Err(error),
            Err(_) => {
                lost.push(index as u16);
                continue;
            }
        };
        made.resize(made.len().next_multiple_of(gen6_core::bundle::ALIGNMENT), 0);
        pack = gen6_core::bundle::replace_part(&pack, index, &made)?;
    }
    // The programs, the shakes and the child models are tables of the source game.
    let mut record = record.to_vec();
    record[PROGRAM] = 0;
    record[SHAKE] = 0;
    set_half(&mut record, CHILD, NONE);
    let mut animated = false;
    for k in 0..ANIMATION_COUNT {
        let at = ANIMATIONS + 2 * k;
        if lost.contains(&half(&record, at)) {
            set_half(&mut record, at, NONE);
        }
        animated |= half(&record, at) != NONE;
    }
    if !animated {
        record[ANIMATED] = 0;
    }
    // The files of the archive of the props are compressed.
    Ok(Converted { pack: gen6_core::lz::compress_lz11(&pack), record })
}

/// Gives a record the number of a prop.
pub fn set_number(record: &mut [u8], number: u32) {
    set_half(record, 0, number as u16);
    set_half(record, 2, number as u16);
}

/// The number of a new prop whose file has these bytes: the one of the card that has them, else the first free one that
/// `taken` does not have.
pub fn number_for(folder: &Path, bytes: &[u8], taken: impl Fn(u32) -> bool) -> Result<u32, String> {
    let file = |number: u32| folder.join(format!("{number}.bin"));
    let numbers = FIRST_NEW..FIRST_NEW + NEW_MAX;
    if let Some(same) = numbers.clone().find(|&number| std::fs::read(file(number)).is_ok_and(|there| there == bytes)) {
        return Ok(same);
    }
    numbers.into_iter().find(|&number| !taken(number) && !file(number).is_file()).ok_or_else(|| "No number of prop is free.".into())
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn records_and_lists_are_read_back() {
        let mut record = vec![0u8; RECORD];
        set_number(&mut record, 401);
        let made = records(&records_part(&BTreeMap::from([(401, record.clone())])));
        assert_eq!(made.get(&401), Some(&record));
        let prop = Prop { kind: 401, scale: [1.0; 3], turn: [0.0; 3], x: 8361.0, y: 71.0, z: 7965.0, tail: 3 };
        assert_eq!(crate::edit::props_of(&list_part(std::slice::from_ref(&prop))), vec![prop]);
    }
}
