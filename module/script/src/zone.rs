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

//! The scripts of the maps. Each map has two of them, inside its own file (the archive 13, `overworld/zone/<map>.bin` on the SD card):
//! the scripts that its characters, signs and squares start, and the script that runs each time the player enters the map.
//!
//! The file of a map is shared with other pages (its settings, its events, its wild Pokémon): a save changes one script and keeps the
//! rest as it is.

use gen6_core::{bundle, lz, Garc, SdCard};
use std::collections::HashMap;
use std::path::PathBuf;

/// The archive of the files of the maps.
pub const ARCHIVE: usize = 13;

/// One of the two scripts of a map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The scripts that the game starts by their number.
    Map,
    /// The script that runs when the player enters the map.
    Entry,
}

/// The part of the file of a map that has its events: the entry script is after them.
const EVENTS: usize = 1;
/// The part of the file of a map that has its scripts.
const SCRIPTS: usize = 2;

/// Where the entry script starts in the part of the events: after the size at its start and the events.
fn entry_start(events: &[u8]) -> Option<usize> {
    let size = u32::from_le_bytes(events.get(..4)?.try_into().ok()?) as usize;
    Some(size.checked_add(4)?).filter(|&start| start <= events.len())
}

/// The bytes of a script in the file of a map (not compressed). None when the map does not have it.
pub fn script_of(pack: &[u8], part: Part) -> Option<Vec<u8>> {
    let (_, parts) = bundle::split(pack).ok()?;
    let bytes = match part {
        Part::Map => parts.get(SCRIPTS)?,
        Part::Entry => {
            let events = parts.get(EVENTS)?;
            events.get(entry_start(events)?..)?
        }
    };
    crate::page::is_script(bytes).then(|| bytes.to_vec())
}

/// What starts each script of a map, by the number of the script: its characters, its signs and its squares.
fn starters_of(pack: &[u8]) -> HashMap<u16, Vec<String>> {
    let mut out: HashMap<u16, Vec<String>> = HashMap::new();
    let Some(events) = bundle::split(pack).ok().and_then(|(_, parts)| parts.get(EVENTS).copied()).filter(|events| events.len() >= 12) else { return out };
    let word = |record: &[u8], at: usize| u16::from_le_bytes([record[at], record[at + 1]]);
    let mut at = 12;
    // The counts of the signs, the characters, the warps and the squares, then their records in this order.
    let mut records = |count: u8, size: usize| {
        let from = at;
        at += size * usize::from(count);
        events.get(from..at).unwrap_or_default().chunks_exact(size)
    };
    for sign in records(events[4], 20) {
        out.entry(word(sign, 0)).or_default().push(format!("sign ({}, {})", word(sign, 8), word(sign, 10)));
    }
    for character in records(events[5], 48) {
        out.entry(word(character, 10)).or_default().push(format!("character {} ({}, {})", word(character, 0), word(character, 40), word(character, 42)));
    }
    // The warps start no script.
    let _ = records(events[6], 24);
    for square in records(events[7], 24) {
        out.entry(word(square, 0)).or_default().push(format!("square ({}, {}) when variable 0x{:04X} is {}", word(square, 12), word(square, 14), word(square, 4), word(square, 2)));
    }
    out
}

/// What starts each script of a map, with the changes of the SD card.
pub fn starters(garc: &Garc, sd: Option<&SdCard>, map: usize) -> HashMap<u16, Vec<String>> {
    pack(garc, sd, map).map_or_else(HashMap::new, |(bytes, _)| starters_of(&bytes))
}

/// The file of a map with another script.
fn with_script(pack: &[u8], part: Part, script: &[u8]) -> Result<Vec<u8>, String> {
    let index = match part {
        Part::Map => SCRIPTS,
        Part::Entry => EVENTS,
    };
    let mut new = match part {
        Part::Map => script.to_vec(),
        Part::Entry => {
            let (_, parts) = bundle::split(pack)?;
            let events = parts.get(EVENTS).ok_or("This map has no events.")?;
            let start = entry_start(events).ok_or("The events of this map are damaged.")?;
            [&events[..start], script].concat()
        }
    };
    // The size of a part of the file is a multiple of 4.
    new.resize(new.len().next_multiple_of(4), 0);
    bundle::replace_part_with(pack, index, &new, 4)
}

fn folder(sd: &SdCard) -> PathBuf {
    sd.overworld_folder().join("zone")
}

/// The file of a map as the game has it, not compressed, and true when the game has it compressed.
fn game_pack(garc: &Garc, map: usize) -> Option<(Vec<u8>, bool)> {
    plain_pack(garc.file_or_first(map, 0)?.to_vec())
}

fn plain_pack(raw: Vec<u8>) -> Option<(Vec<u8>, bool)> {
    if lz::is_compressed(&raw) {
        Some((lz::decompress(&raw).ok()?, true))
    } else {
        Some((raw, false))
    }
}

/// The file of a map: the one of the SD card, else the one of the game.
fn pack(garc: &Garc, sd: Option<&SdCard>, map: usize) -> Option<(Vec<u8>, bool)> {
    match sd.and_then(|sd| std::fs::read(folder(sd).join(format!("{map}.bin"))).ok()) {
        Some(raw) => plain_pack(raw),
        None => game_pack(garc, map),
    }
}

/// A script of a map: the one of the SD card, else the one of the game.
pub fn script(garc: &Garc, sd: Option<&SdCard>, map: usize, part: Part) -> Option<Vec<u8>> {
    script_of(&pack(garc, sd, map)?.0, part)
}

/// True when the SD card has another script than the game. A map that the studio made has no script of the game.
pub fn changed(garc: &Garc, sd: &SdCard, map: usize, part: Part) -> bool {
    let game = game_pack(garc, map).and_then(|(bytes, _)| script_of(&bytes, part));
    game.is_some() && script(garc, Some(sd), map, part) != game
}

/// Writes the file of a map on the SD card with another script, and tells the game. Returns the size of the file.
pub fn save(garc: &Garc, sd: &SdCard, map: usize, part: Part, script: &[u8]) -> Result<usize, String> {
    let (now, compressed) = pack(garc, Some(sd), map).ok_or("This map is not in the archive.")?;
    let new = with_script(&now, part, script)?;
    write_pack(sd, map, new, compressed)
}

fn write_pack(sd: &SdCard, map: usize, new: Vec<u8>, compressed: bool) -> Result<usize, String> {
    let bytes = if compressed { lz::compress_lz11(&new) } else { new };
    let folder = folder(sd);
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let path = folder.join(format!("{map}.bin"));
    gen6_core::write_whole(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    gen6_overworld::write_index(&folder, map, bytes.len())?;
    sd.mark_changed(&format!("overworld/zone/{map}.bin"))?;
    Ok(bytes.len())
}

/// Gives the character `number` of a map the script that talking to it starts. Gives the script that it had.
pub fn set_character_script(garc: &Garc, sd: &SdCard, map: usize, number: u16, script: u16) -> Result<u16, String> {
    let (now, compressed) = pack(garc, Some(sd), map).ok_or("This map is not in the archive.")?;
    let (_, parts) = bundle::split(&now)?;
    let mut events = parts.get(EVENTS).filter(|e| e.len() >= 12).ok_or("This map has no events.")?.to_vec();
    // The characters come after the signs.
    let first = 12 + 20 * usize::from(events[4]);
    let record = (0..usize::from(events[5]))
        .map(|k| first + 48 * k)
        .find(|&at| events.get(at..at + 2) == Some(&number.to_le_bytes()[..]))
        .ok_or_else(|| format!("The map has no character {number}."))?;
    let field = events.get_mut(record + 10..record + 12).ok_or("The events of this map are damaged.")?;
    let before = u16::from_le_bytes([field[0], field[1]]);
    field.copy_from_slice(&script.to_le_bytes());
    let new = bundle::replace_part_with(&now, EVENTS, &events, 4)?;
    write_pack(sd, map, new, compressed)?;
    Ok(before)
}

/// Gives a map its script of the game again. When the rest of the file is the one of the game, the file leaves the SD card.
pub fn reset(garc: &Garc, sd: &SdCard, map: usize, part: Part) -> Result<(), String> {
    let folder = folder(sd);
    let path = folder.join(format!("{map}.bin"));
    if !path.exists() {
        return Ok(());
    }
    let (game, _) = game_pack(garc, map).ok_or("This map is not in the archive.")?;
    let original = script_of(&game, part).ok_or("The game has no script here.")?;
    let (now, _) = pack(garc, Some(sd), map).ok_or("The file of the map cannot be read.")?;
    if with_script(&now, part, &original)? == game {
        std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        gen6_overworld::remove_index(&folder, map)?;
        sd.mark_changed(&format!("overworld/zone/{map}.bin"))
    } else {
        save(garc, sd, map, part, &original).map(|_| ())
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{amx::Amx, assembly};
    use gen6_core::Dump;

    /// With the dump: every script of every map is read, written as text and built again to the same bytes, and a change of one
    /// script goes on the SD card and back.
    #[test]
    fn the_scripts_of_the_maps_are_built_again_and_saved() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        let garc = Garc::open(&dump.archive(ARCHIVE)).unwrap();
        let (mut read, mut wrong) = (0, Vec::new());
        // The last files of the archive are not maps: two, or one in X and Y.
        let x_y = dump.game().is_x_y();
        for map in 0..garc.file_count() - if x_y { 1 } else { 2 } {
            for part in [Part::Map, Part::Entry] {
                let Some(bytes) = script(&garc, None, map, part) else { continue };
                let built = Amx::parse(&bytes).and_then(|amx| assembly::from_text(&assembly::to_text_named(&amx, &|_| None, None)?)).map(|amx| amx.to_bytes());
                read += 1;
                // The bytes after the script only fill the part.
                if !built.as_ref().is_ok_and(|built| bytes.starts_with(built) && bytes[built.len()..].iter().all(|&b| b == 0)) {
                    wrong.push((map, part, built.err()));
                }
            }
        }
        assert!(read > if x_y { 600 } else { 900 }, "{read}");
        assert!(wrong.is_empty(), "{} of {read}: {:?}", wrong.len(), &wrong[..wrong.len().min(5)]);

        // The names and the numbers of Littleroot Town are the ones of Omega Ruby and Alpha Sapphire.
        if !x_y {
            // Littleroot Town: its characters, signs and squares start scripts of the file, by their number.
            let amx = Amx::parse(&script(&garc, None, 6, Part::Map).unwrap()).unwrap();
            let numbers: Vec<u16> = crate::decompile::scripts(&amx).iter().map(|s| s.0).collect();
            assert_eq!(numbers, (1..=19).collect::<Vec<u16>>());
            let starters = starters(&garc, None, 6);
            assert_eq!(starters[&12].len(), 1);
            assert!(starters[&12][0].starts_with("square (99, 164) when variable 0x4070 is 5"), "{starters:?}");
            assert!(starters[&16].iter().any(|s| s.starts_with("sign ")) && starters[&14].iter().any(|s| s.starts_with("character ")), "{starters:?}");
        }

        let folder = std::env::temp_dir().join(format!("gen6_map_script_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open_with(&folder.to_string_lossy(), Some(folder.join("work"))).unwrap();
        for part in [Part::Map, Part::Entry] {
            let mut amx = Amx::parse(&script(&garc, None, 6, part).unwrap()).unwrap();
            amx.data.push(12345);
            save(&garc, &sd, 6, part, &amx.to_bytes()).unwrap();
            assert!(changed(&garc, &sd, 6, part));
            assert_eq!(Amx::parse(&script(&garc, Some(&sd), 6, part).unwrap()).unwrap().data.last(), Some(&12345));
        }
        reset(&garc, &sd, 6, Part::Map).unwrap();
        assert!(!changed(&garc, &sd, 6, Part::Map) && changed(&garc, &sd, 6, Part::Entry), "the other script stays");
        reset(&garc, &sd, 6, Part::Entry).unwrap();
        assert!(!sd.overworld_folder().join("zone/6.bin").exists(), "the file of the game is back");
        let _ = std::fs::remove_dir_all(&folder);
    }
}
