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

//! What the page needs from the game: the data of the species and of the moves, the names, and the places of the maps. The files
//! of the SD card come first, then the dump, so the page follows the changes of the other pages.

use crate::data::Place;
use crate::pokemon::{self, Pokemon};
use gen6_core::experience::{self, Curve};
use gen6_core::learnset::{self, LevelUp};
use gen6_core::natures::NatureTable;
use gen6_core::text::{TextFile, LANGUAGES};
use gen6_core::{moves, Dump, Garc, SdCard};
use gen6_species_base::data::SpeciesData;
use gen6_species_base::extras;
use std::collections::HashMap;

/// The files of the texts that have the names of the species and of the items.
const SPECIES_NAMES: usize = 98;

/// A map of the game, as the menu shows it.
pub struct Map {
    pub id: u16,
    pub name: String,
    /// The number of the name of its place: the game keeps it for a Pokémon that is met there.
    pub place: u16,
    /// Where the game puts a player who arrives on the map without a door.
    pub start: Place,
    /// Where Fly lands from this map: it can be on another map.
    pub fly: Place,
}

/// The data of the game that the page reads.
pub struct GameData {
    dump: Dump,
    sd: Option<SdCard>,
    species: Garc,
    experience: Garc,
    learnsets: Garc,
    moves: Option<moves::MoveTable>,
    pub natures: NatureTable,
    /// The names of the species in each language that was read.
    names: HashMap<usize, Option<TextFile>>,
    pub maps: Vec<Map>,
    /// The class and the name of each trainer (English), from the number 1: "Youngster Joey". Empty for a number with no name.
    pub trainers: Vec<String>,
    /// The wallpapers of the boxes.
    pub wallpapers: crate::wallpaper::Wallpapers,
    /// The pictures of the badges.
    pub badges: crate::badges::Badges,
}

/// The language of the player of a save file: its place in the list of the languages of the game.
pub fn language_of(file: &std::path::Path) -> Option<usize> {
    let save = crate::format::Save::read(file).ok()?;
    Some(language_index(crate::data::Trainer::language_in(&save)))
}

/// The place of the list of the languages of the language of a Pokémon or of a player.
fn language_index(language: u8) -> usize {
    match language {
        1 => 0,
        3 => 3,
        4 => 4,
        5 => 5,
        7 => 6,
        8 => 7,
        _ => 2,
    }
}

impl GameData {
    pub fn open(dump: &Dump, sd: Option<&SdCard>) -> Result<GameData, String> {
        let open = |number: usize| Garc::open(&dump.archive(number));
        extras::refresh(sd);
        gen6_species::custom_moves::refresh(sd);
        let natures = sd.and_then(|sd| sd.read("nature/natures.csv")).and_then(|b| NatureTable::parse(&String::from_utf8_lossy(&b)).ok()).unwrap_or_else(NatureTable::game);
        Ok(GameData {
            dump: dump.clone(),
            sd: sd.cloned(),
            species: open(gen6_species::ARCHIVE)?,
            experience: open(experience::ARCHIVE)?,
            learnsets: open(learnset::LEVEL_UP_ARCHIVE)?,
            moves: moves::MoveTable::from_garc(&open(moves::ARCHIVE)?).ok(),
            natures,
            names: HashMap::new(),
            maps: read_maps(dump, sd),
            trainers: read_trainers(dump, sd),
            wallpapers: crate::wallpaper::Wallpapers::read(dump, sd),
            badges: crate::badges::Badges::read(dump, sd),
        })
    }

    /// The files of the SD card that the page reads first.
    pub fn dump(&self) -> &Dump {
        &self.dump
    }

    pub fn sd(&self) -> Option<&SdCard> {
        self.sd.as_ref()
    }

    fn card(&self, path: &str) -> Option<Vec<u8>> {
        self.sd.as_ref().and_then(|sd| sd.read(path))
    }

    /// The number of the file of a species or of a form in the archives of the learnsets and of the evolutions.
    pub(crate) fn species_file(&self, species: u16, form: u8) -> usize {
        gen6_species_base::file_index(&self.species, usize::from(species), usize::from(form))
    }

    /// The data of a species or of a form without the changes of the user.
    pub(crate) fn original_species(&self, species: u16, form: u8) -> Option<SpeciesData> {
        let (species, form) = (usize::from(species), usize::from(form));
        gen6_species_base::game_data(&self.species, species, form).or_else(|| extras::data(species, form))
    }

    /// The data of a species or of a form.
    pub fn species(&self, species: u16, form: u8) -> Option<SpeciesData> {
        let (species, form) = (usize::from(species), usize::from(form));
        let on_card = self.card(&gen6_species_base::sd_path(species, form)).and_then(|b| SpeciesData::from_bytes(&b).ok());
        on_card.or_else(|| gen6_species_base::game_data(&self.species, species, form)).or_else(|| extras::data(species, form))
    }

    /// The number of forms of a species, with the forms of the packs.
    pub fn form_count(&self, species: u16) -> usize {
        let species = usize::from(species);
        let game = if species <= gen6_species_base::SPECIES_COUNT { gen6_species_base::form_count(&self.species, species) } else { 1 };
        extras::form_count(species, game)
    }

    /// The experience table of a species.
    fn curve(&self, data: &SpeciesData) -> Option<Curve> {
        let rate = usize::from(data.leveling_rate);
        let bytes = self.card(&experience::sd_path(rate)).or_else(|| self.experience.first_file(rate).map(<[u8]>::to_vec))?;
        Curve::from_bytes(&bytes).ok()
    }

    /// The experience that a Pokémon has when it reaches a level.
    pub fn experience(&self, species: u16, form: u8, level: u8) -> Option<u32> {
        self.curve(&self.species(species, form)?)?.experience(usize::from(level.clamp(1, 100)))
    }

    /// The level that a number of experience points gives.
    pub fn level(&self, species: u16, form: u8, points: u32) -> Option<u8> {
        let curve = self.curve(&self.species(species, form)?)?;
        Some((1..=100u8).rev().find(|&level| curve.experience(usize::from(level)).is_some_and(|needed| needed <= points)).unwrap_or(1))
    }

    /// The power points of a move without a PP Up.
    pub fn move_points(&self, id: u16) -> u8 {
        if id == 0 {
            return 0;
        }
        if let Some(changed) = self.card(&format!("move/data/{id}.bin")).filter(|b| b.len() == moves::ENTRY_SIZE) {
            return changed[5];
        }
        gen6_species::custom_moves::info_of(id).or_else(|| self.moves.as_ref().and_then(|table| table.get(usize::from(id)).copied())).map_or(5, |m| m.pp)
    }

    /// The most power points of a move with a number of PP Ups.
    pub fn full_points(&self, id: u16, ups: u8) -> u8 {
        let points = u32::from(self.move_points(id));
        (points * (5 + u32::from(ups.min(3))) / 5).min(255) as u8
    }

    /// The four last moves that a species learns at a level or before it.
    pub fn moves_at(&self, species: u16, form: u8, level: u8) -> Vec<u16> {
        let file = gen6_species_base::file_index(&self.species, usize::from(species), usize::from(form));
        let bytes = self.card(&learnset::level_up_sd_path(file)).or_else(|| self.learnsets.first_file(file).map(<[u8]>::to_vec));
        // A species of a pack has no file of the game: its moves are in the pack.
        let own = gen6_species_base::extras::pack_form_moves(usize::from(species), usize::from(form));
        let learned: Vec<(u16, u16)> = match bytes.and_then(|b| LevelUp::from_bytes(&b).ok()) {
            _ if own.is_some() => own.unwrap_or_default().into_iter().map(|(id, level)| (id, u16::from(level))).collect(),
            Some(table) => table.moves.iter().map(|m| (m.id, m.level)).collect(),
            // A form of such a species learns the same moves, like in the game.
            None => gen6_species_base::extras::pack_species(usize::from(species)).map_or(Vec::new(), |s| s.moves.iter().map(|&(id, level)| (id, u16::from(level))).collect()),
        };
        let mut known: Vec<u16> = Vec::new();
        for &(id, _) in learned.iter().filter(|&&(_, at)| at <= u16::from(level)) {
            known.retain(|&other| other != id);
            known.push(id);
        }
        known.split_off(known.len().saturating_sub(4))
    }

    /// The name of a species in the language of a Pokémon: the name that it has without a nickname.
    pub fn species_name(&mut self, species: u16, language: u8) -> String {
        let index = language_index(language);
        let (dump, sd) = (&self.dump, &self.sd);
        let file = self.names.entry(index).or_insert_with(|| {
            let on_card = sd.as_ref().and_then(|sd| sd.read(&gen6_core::text::sd_path(index, SPECIES_NAMES)));
            let bytes = on_card.or_else(|| Garc::open(&dump.archive(LANGUAGES[index].archive)).ok()?.first_file(gen6_core::text::native(SPECIES_NAMES)).map(<[u8]>::to_vec))?;
            TextFile::from_bytes(&bytes).ok()
        });
        file.as_ref()
            .and_then(|file| file.text(usize::from(species)))
            .filter(|name| !name.is_empty() && usize::from(species) <= extras::GAME_SPECIES)
            .unwrap_or_else(|| extras::species_name(usize::from(species)))
    }

    /// Calculates the level and the statistics of a Pokémon of the party from its experience.
    pub fn calculate(&self, pokemon: &mut Pokemon) {
        let (species, form) = (pokemon.species(), pokemon.form());
        let Some(data) = self.species(species, form) else { return };
        let level = self.level(species, form, pokemon.experience()).unwrap_or(1);
        let base = [data.base_hp, data.base_attack, data.base_defense, data.base_special_attack, data.base_special_defense, data.base_speed];
        let plain = pokemon::plain_stats(species, base, pokemon, level);
        let mut values = [0u16; 6];
        // The table of the natures has the five statistics after the HP, in the order of the studio.
        for (stat, value) in values.iter_mut().enumerate() {
            let with_nature = if stat == 0 { plain[0] } else { self.natures.apply(usize::from(pokemon.nature()), stat - 1, plain[stat]) };
            *value = with_nature.min(u32::from(u16::MAX)) as u16;
        }
        pokemon.set_calculated(level, values);
    }

    pub fn map(&self, id: u16) -> Option<&Map> {
        self.maps.iter().find(|map| map.id == id)
    }
}

/// The English class and name of each trainer. The texts of the SD card come first.
fn read_trainers(dump: &Dump, sd: Option<&SdCard>) -> Vec<String> {
    use gen6_core::trainer::{CLASS_NAMES, DATA_ARCHIVE, TRAINER_NAMES};
    const ENGLISH: usize = 2;
    let archive = Garc::open(&dump.archive(LANGUAGES[ENGLISH].archive)).ok();
    let text = |file: usize| {
        let on_card = sd.and_then(|sd| sd.read(&gen6_core::text::sd_path(ENGLISH, file)));
        let bytes = on_card.or_else(|| archive.as_ref()?.first_file(gen6_core::text::native(file)).map(<[u8]>::to_vec))?;
        TextFile::from_bytes(&bytes).ok()
    };
    let (classes, names) = (text(CLASS_NAMES), text(TRAINER_NAMES));
    let data = Garc::open(&dump.archive(DATA_ARCHIVE)).ok();
    (0..gen6_core::trainer::trainer_count())
        .map(|id| {
            let name = names.as_ref().and_then(|file| file.text(id)).unwrap_or_default();
            let class = data
                .as_ref()
                .and_then(|data| data.first_file(id))
                .and_then(|bytes| gen6_core::trainer::TrainerData::from_bytes(bytes).ok())
                .and_then(|trainer| classes.as_ref()?.text(usize::from(trainer.class)))
                .unwrap_or_default();
            format!("{class} {name}").trim().to_string()
        })
        .collect()
}

fn read_maps(dump: &Dump, sd: Option<&SdCard>) -> Vec<Map> {
    use gen6_zone::data::{self as zone, Store};
    let Ok(store) = Store::open(dump) else { return Vec::new() };
    let names = store.name_files(sd);
    let settings: Vec<Option<zone::Settings>> = (0..store.zone_count()).map(|id| store.settings(sd, id).ok().map(|(settings, _)| settings)).collect();
    let point = |settings: &zone::Settings, map: u16, fields: [zone::Field; 3]| {
        let [x, y, z] = fields.map(|field| settings.get(field) as f32);
        // The game looks down when a player arrives on a map without a door.
        Place { map, x, y, z, facing: 1 }
    };
    settings
        .iter()
        .enumerate()
        .filter_map(|(id, found)| {
            let found = found.as_ref()?;
            let id = id as u16;
            let name = zone::name_of(&names, 2, found.get(zone::PLACE_NAME) as usize).filter(|n| !n.is_empty()).unwrap_or_else(|| "(no name)".to_string());
            let start = point(found, id, [zone::START_X, zone::START_Y, zone::START_Z]);
            let fly = point(found, found.get(zone::FLY_MAP) as u16, [zone::FLY_X, zone::FLY_Y, zone::FLY_Z]);
            Some(Map { id, name, place: found.get(zone::PLACE_NAME) as u16, start, fly })
        })
        .collect()
}
