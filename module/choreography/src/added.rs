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

//! The files that the user added to the files of the cutscenes: the characters of the maps and their motions. The game does not know these
//! numbers, so a list on the SD card says what each one is.

use gen6_core::{csv_text, SdCard};

/// The list of the added files.
const LIST: &str = "title/added.csv";

/// The path of a file of the cutscenes on the SD card.
pub fn path(number: usize) -> String {
    format!("title/data/{number}.bin")
}

/// A file that the user added.
#[derive(Clone, Debug, PartialEq)]
pub struct Added {
    pub number: usize,
    /// The character of the maps that the file comes from.
    pub character: usize,
    /// The motion of the character. `None` for its model.
    pub motion: Option<usize>,
    pub name: String,
}

/// The added files, in the order of their numbers.
pub fn read(sd: Option<&SdCard>) -> Vec<Added> {
    let text = sd.and_then(|sd| sd.read(LIST)).map(|bytes| csv_text::decode(&bytes)).unwrap_or_default();
    let mut found: Vec<Added> = csv_text::records(&text)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(_, row)| {
            let [number, character, motion, name] = row.get(..4)? else { return None };
            Some(Added { number: number.trim().parse().ok()?, character: character.trim().parse().ok()?, motion: motion.trim().parse().ok(), name: name.clone() })
        })
        .collect();
    found.sort_by_key(|added| added.number);
    found
}

fn write(sd: &SdCard, list: &[Added]) -> Result<(), String> {
    let mut text = "file,character,motion,name\n".to_string();
    for added in list {
        let motion = added.motion.map_or_else(String::new, |motion| motion.to_string());
        text += &format!("{},{},{motion},{}\n", added.number, added.character, csv_text::quote(&added.name));
    }
    sd.write(LIST, text.as_bytes()).map(|_| ())
}

/// The number of the file of a character, or of one of its motions. The file is made the first time only: `first` is the first number that
/// the game does not use, and `make` gives the bytes.
pub fn number_of(sd: &SdCard, first: usize, character: usize, motion: Option<usize>, name: &str, make: impl FnOnce() -> Result<Vec<u8>, String>) -> Result<usize, String> {
    let mut list = read(Some(sd));
    let known = list.iter().find(|added| (added.character, added.motion) == (character, motion)).map(|added| added.number);
    if let Some(number) = known.filter(|&number| sd.read(&path(number)).is_some()) {
        return Ok(number);
    }
    let taken = |number: usize| list.iter().any(|added| added.number == number) || sd.read(&path(number)).is_some();
    let number = known.or_else(|| (first..first + ROOM).find(|&number| !taken(number))).ok_or_else(|| format!("The cutscenes can have {ROOM} added files, and they are all used."))?;
    sd.write(&path(number), &make()?)?;
    sd.mark_changed(&path(number))?;
    if known.is_none() {
        list.push(Added { number, character, motion, name: name.to_string() });
        list.sort_by_key(|added| added.number);
        write(sd, &list)?;
    }
    Ok(number)
}

/// The most files that the user can add.
pub const ROOM: usize = 192;
