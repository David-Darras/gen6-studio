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

//! One Pokémon of each species and form in the boxes.

use crate::context::GameData;
use crate::data::{self, Trainer, BOX_COUNT, BOX_SLOTS};
use crate::editor::{self, Origin};
use crate::format::Save;
use crate::pokemon::Pokemon;
use gen6_species_base::extras;

const LEVEL: u8 = 50;

/// The item that a form of the game needs to stay: the Griseous Orb, the plates and the drives. 0 for none.
fn item_of(species: u16, form: u8) -> u16 {
    /// The plates in the order of the forms of Arceus, from the form 1.
    const PLATES: &[u16] = &[303, 306, 304, 305, 309, 308, 310, 313, 298, 299, 301, 300, 307, 302, 311, 312, 644];
    const DRIVES: &[u16] = &[116, 117, 118, 119];
    let at = usize::from(form).wrapping_sub(1);
    match species {
        487 if form == 1 => 112,
        493 => PLATES.get(at).copied().unwrap_or(0),
        649 => DRIVES.get(at).copied().unwrap_or(0),
        _ => 0,
    }
}

/// Every species and form, the ones of a battle too: first the ones that the game has by itself, then the ones that the packs add, each
/// part by number and by form. A form that looks like another one and is not offered any more is left out.
pub fn entries(game: &GameData) -> Vec<(u16, u8)> {
    let mut all = Vec::new();
    for species in extras::species_ids() {
        let species = species as u16;
        for form in 0..game.form_count(species).min(256) {
            let form = form as u8;
            if game.species(species, form).is_some() && !extras::is_retired(usize::from(species), usize::from(form)) {
                all.push((species, form));
            }
        }
    }
    all.sort_by_key(|&(species, form)| extras::data(species.into(), form.into()).is_some());
    all
}

/// A Pokémon of an entry. A form of a pack that belongs to a gender is the normal form of that gender.
fn pokemon_of(game: &mut GameData, trainer: &Trainer, origin: Origin, species: u16, form: u8) -> Pokemon {
    let gender = extras::gender_number_of_form(usize::from(species), usize::from(form));
    let form_kept = if gender.is_some() { 0 } else { form };
    let mut new = editor::made_pokemon(game, trainer, origin, species, form_kept, LEVEL);
    if let Some(gender) = gender {
        new.set_gender(gender);
    }
    new.set_item(item_of(species, form));
    game.calculate(&mut new);
    new
}

/// One Pokémon of each species and form, in the order of [`entries`].
pub fn every_pokemon(game: &mut GameData, trainer: &Trainer, origin: Origin) -> Vec<Pokemon> {
    entries(game)
        .into_iter()
        .map(|(species, form)| {
            let mut new = pokemon_of(game, trainer, origin, species, form);
            // The normal form of a species with a form of one gender has the other gender.
            let has = |gender| extras::form_of_gender_number(usize::from(species), gender).is_some();
            if form == 0 && (has(0) || has(1)) {
                new.set_gender(u8::from(has(0)));
            }
            new
        })
        .collect()
}

/// Replaces all the boxes of a save with the next Pokémon of a list. The places after the last one are empty.
/// The boxes get the names "BOX 1", "BOX 2" and so on: `first` is the number that the PC shows for the first box of the save.
pub fn fill(save: &mut Save, list: &mut impl Iterator<Item = Pokemon>, first: usize) -> usize {
    let mut added = 0;
    for number in 0..BOX_COUNT {
        data::set_box_name(save, number, &format!("BOX {}", first + number));
        for slot in 0..BOX_SLOTS {
            let next = list.next();
            added += usize::from(next.is_some());
            data::set_boxed(save, number, slot, &next.unwrap_or_else(Pokemon::empty));
        }
    }
    added
}
