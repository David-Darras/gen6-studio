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
/// The beginnings and the parts of the names of the forms of the packs that a Pokémon only has in a battle.
const BATTLE_NAMES: &[&str] = &["Mega", "Gigantamax", "Eternamax", "Busted", "Gorging", "Gulping", "Hangry", "Noice", "School", "Stellar", "Terastal", "Hero", "Zen", "Ultra", "Complete", "Ash", "Crowned"];

/// True when a box can keep a Pokémon of this form: not a form of a battle, and not a form that the game takes away in a box.
fn stays_in_a_box(species: u16, form: u8) -> bool {
    if form == 0 {
        return true;
    }
    // Castform, Cherrim, Darmanitan, Meloetta, Aegislash (battle); Shaymin, Furfrou, Hoopa (the box takes the form away).
    if matches!(species, 351 | 421 | 555 | 648 | 681 | 492 | 676 | 720) && usize::from(form) < game_forms(species) {
        return false;
    }
    let (species, form) = (usize::from(species), usize::from(form));
    if gen6_species_base::is_battle_form(species, form) {
        return false;
    }
    let name = extras::pack_form_name(species, form).unwrap_or_default();
    // "Totem Busted" and "Galarian Zen" end with the name of the form of the battle.
    !BATTLE_NAMES.iter().any(|&battle| name.split(' ').any(|word| word == battle)) && !name.ends_with(" Core")
}

/// The number of forms that the game itself has for a species of the list above.
fn game_forms(species: u16) -> usize {
    match species {
        351 => 4,
        676 => 10,
        _ => 2,
    }
}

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

/// Every species and form that a box can keep, in the order of the numbers.
fn entries(game: &GameData) -> Vec<(u16, u8)> {
    let mut all = Vec::new();
    for species in extras::species_ids() {
        let species = species as u16;
        for form in 0..game.form_count(species).min(256) {
            let form = form as u8;
            if stays_in_a_box(species, form) && game.species(species, form).is_some() {
                all.push((species, form));
            }
        }
    }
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

/// One Pokémon of each species and form that a box can keep.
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
pub fn fill(save: &mut Save, list: &mut impl Iterator<Item = Pokemon>) -> usize {
    let mut added = 0;
    for number in 0..BOX_COUNT {
        for slot in 0..BOX_SLOTS {
            let next = list.next();
            added += usize::from(next.is_some());
            data::set_boxed(save, number, slot, &next.unwrap_or_else(Pokemon::empty));
        }
    }
    added
}
