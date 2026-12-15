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

//! The help to build a Pokémon: a set as Showdown text (copy and paste), the sets of the players, and Hidden Power.
//!
//! The text format and the data of Gen 6 are the ones of the team builder of the Trainer page.

use crate::context::GameData;
use crate::editor;
use crate::pokemon::Pokemon;
use sango_core::trainer::{BattleExtras, PokemonExtras, Team, TrainerPokemon};
use sango_trainer::{gen6::Set, showdown};

pub use sango_trainer::HIDDEN_POWER_TYPES;

fn ivs_of(pokemon: &Pokemon) -> [u8; 6] {
    std::array::from_fn(|stat| pokemon.iv(stat))
}

/// The type of Hidden Power of a Pokémon: the last bit of each individual value gives it.
pub fn hidden_power_type(pokemon: &Pokemon) -> usize {
    sango_trainer::hidden_power_type(&ivs_of(pokemon))
}

/// Changes the individual values so that Hidden Power has the type. Each value changes by one at most, so the best values stay the best.
pub fn set_hidden_power(pokemon: &mut Pokemon, kind: usize) {
    let mut ivs = ivs_of(pokemon);
    sango_trainer::set_hidden_power(&mut ivs, kind);
    for (stat, iv) in ivs.into_iter().enumerate() {
        pokemon.set_iv(stat, iv);
    }
}

/// The type that a line of a Showdown set asks for: "- Hidden Power Fire" gives the number of Fire.
fn hidden_power_of(text: &str) -> Option<usize> {
    text.lines().filter_map(|line| line.trim().strip_prefix('-')).find_map(|line| {
        let rest = showdown::simple(line.trim().strip_prefix("Hidden Power").or_else(|| line.trim().strip_prefix("hidden power"))?);
        HIDDEN_POWER_TYPES.iter().position(|name| showdown::simple(name) == rest)
    })
}

/// The ability slot (1, 2 or 4) of an ability in the abilities of a species, or `None`.
fn slot_of(data: &GameData, pokemon: &Pokemon, ability: u8) -> Option<u8> {
    let found = data.species(pokemon.species(), pokemon.form())?;
    [found.ability_1, found.ability_2, found.ability_hidden].iter().position(|&a| a == ability).map(|at| 1 << at)
}

/// Gives a Pokémon the ability. The slot follows when the species has the ability.
pub fn give_ability(data: &GameData, pokemon: &mut Pokemon, ability: u8) {
    pokemon.set_ability(ability);
    if let Some(slot) = slot_of(data, pokemon, ability) {
        pokemon.set_ability_slot(slot);
    }
}

/// The Pokémon as a set of Showdown text.
pub fn export(data: &GameData, pokemon: &Pokemon) -> String {
    let level = data.level(pokemon.species(), pokemon.form(), pokemon.experience()).unwrap_or(100);
    let mut one = TrainerPokemon::new(pokemon.species(), u16::from(level));
    one.form = u16::from(pokemon.form());
    one.item = pokemon.item();
    one.gender = match pokemon.gender() {
        0 => 1,
        1 => 2,
        _ => 0,
    };
    for slot in 0..4 {
        one.moves[slot] = pokemon.move_id(slot);
    }
    let mut more = PokemonExtras::none();
    more.nature = pokemon.nature();
    more.shiny = pokemon.is_shiny();
    more.ability = u16::from(pokemon.ability());
    for stat in 0..6 {
        more.evs[stat] = pokemon.ev(stat);
        more.ivs[stat] = pokemon.iv(stat);
    }
    if pokemon.has_nickname() {
        more.nickname = pokemon.nickname();
    }
    let team = Team { pokemon: vec![one], moves: true, items: true };
    let extras = BattleExtras { weather: 255, terrain: 0, field: 0, modes: 0, pokemon: vec![more] };
    showdown::export(&team, &extras, &|_, _| 0)
}

/// Puts the first set of a Showdown text in a Pokémon. Gives what the game does not know, or an error when the text has no set.
pub fn import(data: &mut GameData, pokemon: &mut Pokemon, text: &str) -> Result<Vec<String>, String> {
    let (found, problems) = showdown::import(text);
    let Some(one) = found.into_iter().next() else {
        return Err(problems.into_iter().next().unwrap_or_else(|| "There is no Pokémon in this text.".to_string()));
    };
    let species = one.pokemon.species;
    let form = if species == pokemon.species() { pokemon.form() } else { 0 };
    editor::change_species(data, pokemon, species, form);
    apply(data, pokemon, &one.pokemon, &one.more, true);
    if let Some(kind) = hidden_power_of(text) {
        set_hidden_power(pokemon, kind);
    }
    data.calculate(pokemon);
    Ok(problems)
}

/// Puts a set of the players (the data of Gen 6) in a Pokémon: level 50 and 3 PP Ups on each move.
pub fn load_set(data: &mut GameData, pokemon: &mut Pokemon, set: &Set) {
    let mut one = TrainerPokemon::new(pokemon.species(), 100);
    one.item = set.item;
    one.moves = set.moves;
    let mut more = PokemonExtras::none();
    more.ability = set.ability;
    more.nature = set.nature;
    more.evs = set.evs;
    more.ivs = set.ivs;
    // The gender and the name stay as they are.
    apply(data, pokemon, &one, &more, false);
    // The sets of the players are for the battles of level 50, with the PP of the moves at the most.
    if let Some(points) = data.experience(pokemon.species(), pokemon.form(), SET_LEVEL) {
        pokemon.set_experience(points);
    }
    for slot in 0..4 {
        let id = pokemon.move_id(slot);
        let ups = if id == 0 { 0 } else { SET_PP_UPS };
        pokemon.set_pp_ups(slot, ups);
        let points = data.full_points(id, ups);
        pokemon.set_pp(slot, points);
    }
    data.calculate(pokemon);
}

/// The level that a set of the players gives.
const SET_LEVEL: u8 = 50;
/// The PP Ups that a set of the players gives to each move.
const SET_PP_UPS: u8 = 3;

/// Gives a Pokémon a legal set when no set exists for its species: the last four moves that it learns by level (a species of a pack
/// uses the moves of its pack), an ability that it can have, 252 effort values in its best attacking statistic and in its next best
/// statistic, the best individual values, 3 PP Ups on each move, a nature that raises one of them and a Life Orb when it holds no item. The level, the
/// gender and the name stay.
pub fn auto_set(data: &mut GameData, pokemon: &mut Pokemon) {
    let Some(found) = data.species(pokemon.species(), pokemon.form()) else { return };
    let physical = found.base_attack >= found.base_special_attack;
    let moves = data.moves_at(pokemon.species(), pokemon.form(), 100);
    for slot in 0..4 {
        let id = moves.get(slot).copied().unwrap_or(0);
        pokemon.set_move_id(slot, id);
        let ups = if id == 0 { 0 } else { 3 };
        pokemon.set_pp_ups(slot, ups);
        let points = data.full_points(id, ups);
        pokemon.set_pp(slot, points);
    }
    let abilities = [found.ability_1, found.ability_2, found.ability_hidden];
    if !abilities.contains(&pokemon.ability()) {
        give_ability(data, pokemon, found.ability_1);
    }
    // The two best base statistics get 252 effort values: the best attacking one, then the best of the others.
    let base = [found.base_hp, found.base_attack, found.base_defense, found.base_special_attack, found.base_special_defense, found.base_speed];
    let attack = if physical { 1 } else { 3 };
    let second = [5usize, 0, 2, 4].into_iter().max_by_key(|&stat| (base[stat], stat == 5)).unwrap_or(5);
    let third = [0usize, 2, 4, 5].into_iter().filter(|&stat| stat != second).max_by_key(|&stat| base[stat]).unwrap_or(0);
    for stat in 0..6 {
        pokemon.set_ev(stat, if stat == attack || stat == second { 252 } else if stat == third { 4 } else { 0 });
        pokemon.set_iv(stat, 31);
    }
    // The nature raises the second statistic when that is Speed, else the attacking one; it lowers the unused attack.
    // Natures: Adamant 3, Modest 15, Jolly 13 (+Spe -Sp. Atk), Timid 10 (+Spe -Atk), Impish 8, Calm 20, Bold 5, Careful 23.
    let nature = match (second, physical) {
        (5, true) => 13,
        (5, false) => 10,
        (_, true) => 3,
        (_, false) => 15,
    };
    pokemon.set_nature(nature);
    // An attacker without an item holds a Life Orb.
    if pokemon.item() == 0 {
        pokemon.set_item(270);
    }
    data.calculate(pokemon);
}

/// What a set gives to a Pokémon. `whole` is true for a text, which also gives the level, the gender, the name and the shiny state.
fn apply(data: &mut GameData, pokemon: &mut Pokemon, one: &TrainerPokemon, more: &PokemonExtras, whole: bool) {
    if whole {
        let level = one.level.clamp(1, 100) as u8;
        if let Some(points) = data.experience(pokemon.species(), pokemon.form(), level) {
            pokemon.set_experience(points);
        }
        let allowed = data.species(pokemon.species(), pokemon.form()).map_or(&[0u8, 1, 2][..], |s| editor::genders(s.gender_ratio));
        let gender = match one.gender {
            1 => Some(0),
            2 => Some(1),
            _ => None,
        };
        if let Some(gender) = gender.filter(|g| allowed.contains(g)) {
            pokemon.set_gender(gender);
        }
        if more.nickname.is_empty() {
            let name = data.species_name(pokemon.species(), pokemon.language());
            pokemon.set_nickname(&name);
            pokemon.set_has_nickname(false);
        } else {
            pokemon.set_nickname(&more.nickname);
            pokemon.set_has_nickname(true);
        }
        pokemon.set_shiny(more.shiny);
    }
    pokemon.set_item(one.item);
    for (slot, &id) in one.moves.iter().enumerate() {
        pokemon.set_move_id(slot, id);
        pokemon.set_pp_ups(slot, 0);
        let points = data.move_points(id);
        pokemon.set_pp(slot, points);
    }
    if more.ability != 0 && more.ability <= u16::from(u8::MAX) {
        give_ability(data, pokemon, more.ability as u8);
    }
    if more.nature != 255 {
        pokemon.set_nature(more.nature);
    }
    for stat in 0..6 {
        pokemon.set_ev(stat, more.evs[stat]);
        // A set that does not say the individual values has the best ones.
        pokemon.set_iv(stat, if more.ivs[stat] == 255 { 31 } else { more.ivs[stat].min(31) });
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn hidden_power_has_the_type_that_was_asked() {
        let mut pokemon = Pokemon::empty();
        for stat in 0..6 {
            pokemon.set_iv(stat, 31);
        }
        // All the values odd: Dark.
        assert_eq!(hidden_power_type(&pokemon), 15);
        for kind in 0..16 {
            set_hidden_power(&mut pokemon, kind);
            assert_eq!(hidden_power_type(&pokemon), kind, "{}", HIDDEN_POWER_TYPES[kind]);
            // The values stay as high as they can be.
            assert!((0..6).all(|stat| pokemon.iv(stat) >= 30));
        }
        // Low values keep their size.
        for stat in 0..6 {
            pokemon.set_iv(stat, 10);
        }
        set_hidden_power(&mut pokemon, 8);
        assert_eq!(hidden_power_type(&pokemon), 8);
        assert!((0..6).all(|stat| pokemon.iv(stat) == 10 || pokemon.iv(stat) == 11));
    }

    #[test]
    fn a_hidden_power_line_of_a_set_names_its_type() {
        assert_eq!(hidden_power_of("Garchomp\n- Earthquake\n- Hidden Power Fire\n"), Some(8));
        assert_eq!(hidden_power_of("Garchomp\n- Earthquake\n"), None);
    }
}
