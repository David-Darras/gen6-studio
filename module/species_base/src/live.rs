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

//! The names as the user has them now: the names of the game, with the ones that the user changed and the new moves, items and
//! abilities. Every page takes its names here (the species from [`crate::species_name`]).
//!
//! The names that the user changed are the lines of the English files of texts on the SD card that are not the ones of the game.
//! [`refresh`] reads them again after a change of the files. The names are kept for each thread: the interface has one.

use crate::names;
use sango_core::natures::NatureTable;
use sango_core::text::{self, TextFile};
use sango_core::{Garc, SdCard};
use sango_ui::Session;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

/// The files of English texts with the names.
const SPECIES_FILE: usize = 98;
const MOVE_FILE: usize = 15;
const ITEM_FILE: usize = 116;
const ABILITY_FILE: usize = 37;
/// The table of the natures that the Nature page writes.
const NATURES_FILE: &str = "nature/natures.csv";
/// The place of English in the languages of the texts.
const ENGLISH: usize = 2;

/// A list of names: the name of the number `n` is at the place `n - 1`. A number without a name has an empty text.
pub type Names = Rc<Vec<String>>;

#[derive(Clone)]
struct Live {
    /// The names of the species that the user changed, by number.
    species: HashMap<usize, String>,
    moves: Names,
    items: Names,
    abilities: Names,
    /// The natures of the game and the new ones, with what they change.
    natures: Rc<NatureTable>,
}

impl Live {
    fn game() -> Live {
        let list = |names: &[&str]| Rc::new(names.iter().map(|name| name.to_string()).collect::<Vec<_>>());
        Live { species: HashMap::new(), moves: list(&crate::move_names::MOVE), items: list(&names::ITEM), abilities: list(&names::ABILITY), natures: Rc::new(NatureTable::game()) }
    }
}

struct State {
    /// The SD card, the dump and the number of changes of the files at the last read.
    read: Option<(Option<PathBuf>, Option<PathBuf>, u64)>,
    live: Live,
    /// Grows each time that a name changes.
    generation: u64,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State { read: None, live: Live::game(), generation: 0 });
}

/// Reads the names again when the files changed. It costs nothing when they did not.
pub fn refresh(session: &Session) {
    refresh_from(session.sd.as_ref(), session.dump.as_ref().map(|dump| dump.archive(text::LANGUAGES[ENGLISH].archive)));
}

/// [`refresh`] with the SD card and the archive of the English texts of the dump.
fn refresh_from(sd: Option<&SdCard>, archive: Option<PathBuf>) {
    let key = (sd.map(|sd| sd.root().to_path_buf()), archive.clone(), sango_core::change_count());
    if STATE.with(|state| state.borrow().read.as_ref() == Some(&key)) {
        return;
    }
    let live = read(sd, archive);
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.read = Some(key);
        let old = &state.live;
        if old.species != live.species || old.moves != live.moves || old.items != live.items || old.abilities != live.abilities || old.natures != live.natures {
            state.generation += 1;
        }
        state.live = live;
    });
}

/// A name with the usual signs: the texts of the game have their own ones for the apostrophe and for male and female.
fn plain(name: &str) -> String {
    name.replace('’', "'").replace('\u{E08E}', "♂").replace('\u{E08F}', "♀")
}

/// The lines of a file of texts that the user changed: the number of the line and its name, for the lines 1 to `last`.
fn changed_lines(sd: &SdCard, game: Option<&Garc>, file: usize, list: &[&str]) -> Vec<(usize, String)> {
    let Some(card) = text::on_card(sd, file) else { return Vec::new() };
    let original: Option<TextFile> = game.and_then(|garc| garc.first_file(sango_core::text::native(file))).and_then(|bytes| TextFile::from_bytes(bytes).ok());
    (1..=list.len())
        .filter_map(|line| {
            let name = card.text(line).filter(|name| !name.is_empty())?;
            let same = match &original {
                Some(original) => original.text(line).as_ref() == Some(&name),
                None => plain(&name) == list[line - 1],
            };
            (!same).then(|| (line, plain(&name)))
        })
        .collect()
}

fn read(sd: Option<&SdCard>, archive: Option<PathBuf>) -> Live {
    let mut live = Live::game();
    let Some(sd) = sd else { return live };
    let game = archive.and_then(|path| Garc::open(&path).ok());
    live.species = changed_lines(sd, game.as_ref(), SPECIES_FILE, &names::SPECIES).into_iter().collect();
    let new_moves = sango_core::custom_item::moves(sd).into_iter().map(|c| (c.id, c.name)).collect();
    let new_items = sango_core::custom_item::items(sd).into_iter().map(|c| (c.id, c.name)).collect();
    let new_abilities = sango_core::custom_ability::names(sd);
    live.moves = with_changes(live.moves, changed_lines(sd, game.as_ref(), MOVE_FILE, &crate::move_names::MOVE), new_moves);
    live.items = with_changes(live.items, changed_lines(sd, game.as_ref(), ITEM_FILE, &names::ITEM), new_items);
    live.abilities = with_changes(live.abilities, changed_lines(sd, game.as_ref(), ABILITY_FILE, &names::ABILITY), new_abilities);
    if let Some(table) = sd.read(NATURES_FILE).and_then(|bytes| NatureTable::parse(&String::from_utf8_lossy(&bytes)).ok()) {
        live.natures = Rc::new(table);
    }
    live
}

/// A list with the names that changed, then the new ones at their numbers.
fn with_changes(mut list: Names, changed: Vec<(usize, String)>, new: Vec<(usize, String)>) -> Names {
    let names = Rc::make_mut(&mut list);
    for (number, name) in changed.into_iter().chain(new) {
        if number == 0 {
            continue;
        }
        if number > names.len() {
            names.resize(number, String::new());
        }
        names[number - 1] = name;
    }
    list
}

/// A number that grows each time that a name changes: a page that keeps names in its rows makes them again.
pub fn generation() -> u64 {
    STATE.with(|state| state.borrow().generation)
}

/// The name that the user gave to a species of the game, when there is one.
pub fn renamed_species(species: usize) -> Option<String> {
    STATE.with(|state| state.borrow().live.species.get(&species).cloned())
}

/// The names of the moves, from the move 1 on.
pub fn moves() -> Names {
    STATE.with(|state| state.borrow().live.moves.clone())
}

/// The names of the items, from the item 1 on.
pub fn items() -> Names {
    STATE.with(|state| state.borrow().live.items.clone())
}

/// The names of the abilities, from the ability 1 on.
pub fn abilities() -> Names {
    STATE.with(|state| state.borrow().live.abilities.clone())
}

/// The natures as the user has them: the 25 of the game, then the new ones.
pub fn natures() -> Rc<NatureTable> {
    STATE.with(|state| state.borrow().live.natures.clone())
}

/// The name of a number in a list, or "?" for a number without a name.
pub fn name_in(list: &[String], number: usize) -> String {
    number.checked_sub(1).and_then(|place| list.get(place)).filter(|name| !name.is_empty()).cloned().unwrap_or_else(|| "?".to_string())
}

/// The name of a move.
pub fn move_name(id: usize) -> String {
    name_in(&moves(), id)
}

/// The name of an item.
pub fn item_name(id: usize) -> String {
    name_in(&items(), id)
}

/// The name of an ability.
pub fn ability_name(id: usize) -> String {
    name_in(&abilities(), id)
}

#[cfg(test)]
mod test {
    use super::*;

    fn card(name: &str) -> SdCard {
        let folder = std::env::temp_dir().join(format!("sango_live_names_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        SdCard::open_with(folder.to_str().unwrap(), None).unwrap()
    }

    /// A file of texts with these lines.
    fn texts(lines: &[&str]) -> Vec<u8> {
        let mut body = Vec::new();
        let mut table = Vec::new();
        for (line, text) in lines.iter().enumerate() {
            let mut chars = text::text_to_chars(text).unwrap();
            chars.push(0);
            let mut key = 0x7C89u16.wrapping_add(0x2983u16.wrapping_mul(line as u16));
            table.extend(((4 + 8 * lines.len() + body.len()) as u32).to_le_bytes());
            table.extend((chars.len() as u16).to_le_bytes());
            table.extend(0u16.to_le_bytes());
            for character in &chars {
                body.extend((character ^ key).to_le_bytes());
                key = key.rotate_left(3);
            }
            if chars.len() % 2 == 1 {
                body.extend([0, 0]);
            }
        }
        let length = (4 + table.len() + body.len()) as u32;
        let mut bytes = Vec::new();
        bytes.extend(1u16.to_le_bytes());
        bytes.extend((lines.len() as u16).to_le_bytes());
        bytes.extend(length.to_le_bytes());
        bytes.extend(0u32.to_le_bytes());
        bytes.extend(16u32.to_le_bytes());
        bytes.extend(length.to_le_bytes());
        bytes.extend(table);
        bytes.extend(body);
        bytes
    }

    #[test]
    fn a_changed_name_takes_the_place_of_the_one_of_the_game() {
        let sd = card("changed");
        refresh_from(Some(&sd), None);
        assert_eq!((move_name(1), crate::species_name(1)), ("Pound".to_string(), "Bulbasaur".to_string()));
        let before = generation();
        sd.write(&text::sd_path(ENGLISH, SPECIES_FILE), &texts(&["-----", "Leafling", "Ivysaur"])).unwrap();
        sd.write(&text::sd_path(ENGLISH, MOVE_FILE), &texts(&["-----", "Big Pound"])).unwrap();
        sd.write(&text::sd_path(ENGLISH, ITEM_FILE), &texts(&["None", "Master Ball", "Great Orb"])).unwrap();
        refresh_from(Some(&sd), None);
        assert_eq!((crate::species_name(1), crate::species_name(2), crate::species_name(3)), ("Leafling".to_string(), "Ivysaur".to_string(), "Venusaur".to_string()));
        assert_eq!((move_name(1), move_name(2)), ("Big Pound".to_string(), "Karate Chop".to_string()));
        assert_eq!((item_name(1), item_name(2), item_name(0), ability_name(1)), ("Master Ball".to_string(), "Great Orb".to_string(), "?".to_string(), "Stench".to_string()));
        assert!(generation() > before);
        // Without an SD card, the names of the game come back.
        refresh_from(None, None);
        assert_eq!((crate::species_name(1), move_name(1)), ("Bulbasaur".to_string(), "Pound".to_string()));
    }

    #[test]
    fn a_new_nature_is_in_the_natures() {
        let sd = card("natures");
        sd.write(NATURES_FILE, b"number,attack,defense,special_attack,special_defense,speed,name\n3,50,0,0,0,0,Fierce\n25,0,0,0,0,30,Cosmic\n").unwrap();
        refresh_from(Some(&sd), None);
        let natures = natures();
        assert_eq!((natures.natures.len(), natures.natures[3].name.as_str(), natures.natures[25].name.as_str(), natures.natures[25].change[4]), (26, "Fierce", "Cosmic", 30));
        refresh_from(None, None);
    }

    #[test]
    fn the_signs_of_the_game_are_the_usual_ones() {
        assert_eq!(plain("Farfetch’d \u{E08E}\u{E08F}"), "Farfetch'd ♂♀");
    }
}
