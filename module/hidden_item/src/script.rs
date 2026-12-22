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

//! The script file of X and Y that has the items of the hidden items. Its data is a header of 9 numbers, then 3 numbers for each entry:
//! the item, the count and the number of the entry.

use gen6_core::{Dump, Garc, SdCard};
use gen6_script::Amx;

/// The script file of the hidden items, in the archive 29 of the scripts.
const FILE: usize = 26;
const ARCHIVE: usize = 29;
const PATH: &str = "script/field/26.bin";
const HEADER: usize = 9;
const ENTRY: usize = 3;

/// Writes the script file of the SD card with these items. It starts from the file of the SD card when there is one, so that the other
/// changes of the script stay. The file goes when it is the one of the game.
pub fn write(sd: &SdCard, dump: Option<&Dump>, items: &[u16], items_of_game: bool) -> Result<(), String> {
    let card = sd.read(PATH);
    // Nothing to write, and nothing to put back.
    if items_of_game && card.is_none() {
        return Ok(());
    }
    let dump = dump.ok_or("The dump of the game is not set: the items of X and Y are in a script of the game.")?;
    let archive = Garc::open(&dump.archive(ARCHIVE))?;
    let original = archive.file(FILE, 0).ok_or("The dump has no script of the hidden items.")?;
    let script = put(card.as_deref().unwrap_or(original), items)?;
    if Amx::parse(&script)? == Amx::parse(original)? {
        sd.remove(PATH).map(|_| ())?;
    } else {
        sd.write(PATH, &script).map(|_| ())?;
    }
    sd.mark_changed(PATH)
}

/// The script with the items.
fn put(script: &[u8], items: &[u16]) -> Result<Vec<u8>, String> {
    let mut amx = Amx::parse(script)?;
    for (i, &item) in items.iter().enumerate() {
        let at = HEADER + i * ENTRY;
        if amx.data.get(at + 2) != Some(&(i as i32 + 1)) {
            return Err("The script of the hidden items is not the one of the game.".to_string());
        }
        amx.data[at] = i32::from(item);
    }
    Ok(amx.to_bytes())
}

#[cfg(test)]
mod test {
    use super::*;

    /// With the dump of X or Y: the items of the table are the ones of the script, and the script keeps its bytes.
    #[test]
    fn the_script_of_the_game_has_the_items_of_the_table() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        if !dump.game().is_x_y() {
            return;
        }
        let archive = Garc::open(&dump.archive(ARCHIVE)).unwrap();
        let original = archive.file(FILE, 0).unwrap();
        let items: Vec<u16> = crate::game_xy::HIDDEN.iter().map(|row| row[0] as u16).collect();
        assert_eq!(put(original, &items).unwrap(), original);
    }
}
