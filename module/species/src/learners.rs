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

//! Who learns each move: by level, as an egg move, from a TM or an HM, or from a tutor.

use crate::learnset::{machine_is_set, Slot};
use crate::machines::{load_moves, refresh as refresh_machines, tutor_slot, ALL, MACHINES};
use gen6_core::learnset::{self, EggMoves, LevelUp};
use gen6_core::Garc;
use gen6_species_base::{data::SpeciesData, extras, file_index, game_data, sd_path, SPECIES_COUNT};
use gen6_ui::Session;
use std::collections::BTreeMap;

/// The ways to learn a move, in the order of the groups of [`Learners`].
pub const WAYS: [&str; 4] = ["Level up", "Egg moves", "TM/HM", "Tutor"];

/// The species and forms that learn one move, for each way of [`WAYS`].
pub type Learners = [Vec<(usize, usize)>; 4];

/// Who learns each move: the files of the SD card first, then the ones of the game. A move that nobody learns is not in the list.
pub fn move_learners(session: &Session) -> Result<BTreeMap<u16, Learners>, String> {
    let dump = session.dump.as_ref().ok_or("The dump is not open.")?;
    let species_garc = Garc::open(&dump.archive(gen6_species_base::ARCHIVE))?;
    let level_garc = Garc::open(&dump.archive(learnset::LEVEL_UP_ARCHIVE))?;
    let egg_garc = Garc::open(&dump.archive(learnset::EGG_ARCHIVE))?;
    let sd = session.sd.as_ref();
    let on_card = |path: String| sd.and_then(|sd| sd.read(&path));
    extras::refresh(sd);
    refresh_machines(sd);
    let machines = load_moves(sd);
    let machines = &machines[..MACHINES.len()];
    let tutors = Slot::all();
    let mut found: BTreeMap<u16, Learners> = BTreeMap::new();
    let mut add = |id: u16, way: usize, who: (usize, usize)| {
        let list = &mut found.entry(id).or_default()[way];
        // The Pokémon come one after the other: a move that a file names twice is next to itself.
        if list.last() != Some(&who) {
            list.push(who);
        }
    };
    for species in extras::species_ids() {
        let of_game = species <= SPECIES_COUNT;
        let game_forms = species_garc.first_file(species).filter(|_| of_game).and_then(|b| SpeciesData::from_bytes(b).ok()).map_or(1, |b| (b.total_form_count as usize).max(1));
        // The forms of a species have its egg moves.
        let eggs = on_card(learnset::egg_sd_path(species))
            .and_then(|b| EggMoves::from_bytes(&b).ok())
            .or_else(|| egg_garc.first_file(species).filter(|_| of_game).and_then(|b| EggMoves::from_bytes(b).ok()));
        for form in 0..extras::form_count(species, game_forms) {
            let who = (species, form);
            let file = file_index(&species_garc, species, form);
            let level_up = on_card(learnset::level_up_sd_path(file))
                .and_then(|b| LevelUp::from_bytes(&b).ok())
                .or_else(|| level_garc.first_file(file).filter(|_| of_game).and_then(|b| LevelUp::from_bytes(b).ok()));
            match level_up {
                Some(level_up) => level_up.moves.iter().for_each(|learned| add(learned.id, 0, who)),
                // A species of a pack has its moves in the pack.
                None if form == 0 && !of_game => extras::pack_species(species).iter().flat_map(|record| &record.moves).for_each(|&(id, _)| add(id, 0, who)),
                None => {}
            }
            eggs.iter().flat_map(|eggs| &eggs.moves).for_each(|&id| add(id, 1, who));
            let data = on_card(sd_path(species, form)).and_then(|b| SpeciesData::from_bytes(&b).ok()).or_else(|| game_data(&species_garc, species, form));
            if let Some(data) = data {
                machines.iter().enumerate().filter(|(bit, _)| machine_is_set(&data, *bit)).for_each(|(_, &id)| add(id, 2, who));
                tutors.iter().filter(|(slot, _)| slot.is_set(&data)).for_each(|&(_, id)| add(id, 3, who));
            }
        }
    }
    Ok(found)
}

/// The species and forms that can learn each TM, each HM and each tutor move, by the number of the machine (0 for TM01, 100 for HM01,
/// 107 for the first move of the first tutor).

pub fn machine_learners(session: &Session) -> Result<Vec<Vec<(usize, usize)>>, String> {
    let dump = session.dump.as_ref().ok_or("The dump is not open.")?;
    let species_garc = Garc::open(&dump.archive(gen6_species_base::ARCHIVE))?;
    let sd = session.sd.as_ref();
    extras::refresh(sd);
    let mut found = vec![Vec::new(); ALL];
    for species in extras::species_ids() {
        let of_game = species <= SPECIES_COUNT;
        let game_forms = species_garc.first_file(species).filter(|_| of_game).and_then(|b| SpeciesData::from_bytes(b).ok()).map_or(1, |b| (b.total_form_count as usize).max(1));
        for form in 0..extras::form_count(species, game_forms) {
            let data = sd.and_then(|sd| sd.read(&sd_path(species, form))).and_then(|b| SpeciesData::from_bytes(&b).ok()).or_else(|| game_data(&species_garc, species, form));
            if let Some(data) = data {
                for (bit, list) in found.iter_mut().enumerate() {
                    let set = if bit < MACHINES.len() {
                        machine_is_set(&data, bit)
                    } else {
                        let (tutor, at) = tutor_slot(bit);
                        Slot::Bp(tutor, at).is_set(&data)
                    };
                    if set {
                        list.push((species, form));
                    }
                }
            }
        }
    }
    Ok(found)
}

#[cfg(test)]
mod test {
    use super::*;

    /// With the dump: Bulbasaur learns Tackle by level, and Toxic from its TM.
    #[test]
    fn the_moves_of_bulbasaur_are_found() {
        let Ok(path) = std::env::var("GEN6_DUMP") else { return };
        let session = Session { dump: Some(gen6_core::Dump::open(&path).unwrap()), sd: None, save_file: None, focus_page: false };
        let learners = move_learners(&session).unwrap();
        assert!(learners[&33][0].contains(&(1, 0)), "Tackle by level");
        assert!(learners[&92][2].contains(&(1, 0)), "Toxic from a TM");
        assert!(learners[&92][2].len() > 400, "{}", learners[&92][2].len());
    }
}
