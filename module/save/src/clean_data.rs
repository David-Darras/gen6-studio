//! Takes out of the files of the studio what it does not have any more (see [`crate::clean`]): a species that learns a move that
//! was deleted, a trainer that holds an item that is gone, a shop that sells a Pokémon of a pack that was removed.
//!
//! Only the files that the studio wrote are read: the files of the game never name a number of the studio.

use crate::clean::{with_gone, Gone, DEFAULT_MOVE, DEFAULT_SPECIES};
use crate::context::GameData;
use gen6_core::evolution::{argument_of, Argument, Evolutions, SLOTS};
use gen6_core::learnset::{EggMoves, LevelUp, LevelUpMove};
use gen6_core::mega_evolution::{MegaEntry, MegaEvolutionTable, MegaMethod};
use gen6_core::{Dump, SdCard};
use gen6_species_base::data::SpeciesData;
use std::collections::{BTreeSet, HashMap};

/// The value that keeps the form of the game in a file of the target forms of the evolutions.
const KEEP_FORM: u8 = 0xFF;

/// The files that changed: the parts of the studio that have them, and how many they are.
struct Changes<'a> {
    sd: &'a SdCard,
    areas: BTreeSet<&'static str>,
    files: usize,
}

impl Changes<'_> {
    /// Says that a file changed, to the plugin too.
    fn note(&mut self, area: &'static str, path: &str) -> Result<(), String> {
        self.areas.insert(area);
        self.files += 1;
        self.sd.mark_changed(path)
    }

    fn write(&mut self, area: &'static str, path: &str, bytes: &[u8]) -> Result<(), String> {
        self.sd.write(path, bytes)?;
        self.note(area, path)
    }
}

/// The numbers in the name of a file like `species/data/25_1.bin`.
fn numbers_of(path: &str) -> Vec<usize> {
    path.rsplit('/').next().and_then(|name| name.strip_suffix(".bin")).map_or(Vec::new(), |name| name.split('_').filter_map(|part| part.parse().ok()).collect())
}

/// What a line of a text file becomes.
enum Line {
    Keep,
    Change,
    Drop,
}

/// Changes the lines of a CSV file of the studio. `edit` gets the columns of a line. A file that has no line left is removed: the
/// plugin then uses the data of the game.
fn edit_csv(changes: &mut Changes, area: &'static str, path: &str, mut edit: impl FnMut(&mut Vec<String>) -> Line) -> Result<(), String> {
    let Some(text) = changes.sd.read(path).and_then(|bytes| String::from_utf8(bytes).ok()) else { return Ok(()) };
    let (mut out, mut changed, mut lines) = (String::new(), false, 0);
    for line in text.lines() {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            out += line;
            out.push('\n');
            continue;
        }
        let mut columns: Vec<String> = line.split(',').map(|column| column.trim().to_string()).collect();
        match edit(&mut columns) {
            Line::Keep => out += line,
            Line::Change => {
                out += &columns.join(",");
                changed = true;
            }
            Line::Drop => {
                changed = true;
                continue;
            }
        }
        out.push('\n');
        lines += 1;
    }
    if !changed {
        return Ok(());
    }
    if lines == 0 {
        changes.sd.remove(path)?;
        changes.note(area, path)
    } else {
        changes.write(area, path, out.as_bytes())
    }
}

/// The number of a column. A column that is not there or is not a number is 0.
fn column(columns: &[String], at: usize) -> u16 {
    columns.get(at).and_then(|text| text.parse().ok()).unwrap_or(0)
}

/// True for a form that a species does not have any more.
fn form_gone(game: &GameData, gone: &Gone, species: u16, form: u8) -> bool {
    form != 0 && !(gone.species)(species) && usize::from(form) >= game.form_count(species)
}

/// The data of the species and of their forms: the items that they hold and their abilities.
fn species_data(changes: &mut Changes, game: &GameData, gone: &Gone) -> Result<(), String> {
    for path in changes.sd.files_in("species/data") {
        let Some(mut data) = changes.sd.read(&path).and_then(|bytes| SpeciesData::from_bytes(&bytes).ok()) else { continue };
        let numbers = numbers_of(&path);
        let original = match numbers.as_slice() {
            [species, form] => game.original_species(*species as u16, *form as u8),
            _ => None,
        };
        let mut changed = false;
        for item in [&mut data.item_50, &mut data.item_5] {
            if *item != 0 && (gone.item)(*item) {
                *item = 0;
                changed = true;
            }
        }
        let abilities = [data.ability_1, data.ability_2, data.ability_hidden];
        if abilities.iter().any(|&id| (gone.ability)(id)) {
            // The ability of the game in the same place, else one that the species keeps, else the first ability.
            let kept = abilities.iter().copied().find(|&id| id != 0 && !(gone.ability)(id)).unwrap_or(1);
            let original = original.map_or([0; 3], |found| [found.ability_1, found.ability_2, found.ability_hidden]);
            let fixed: Vec<u8> = abilities.iter().zip(original).map(|(&id, game)| if !(gone.ability)(id) { id } else if game != 0 && !(gone.ability)(game) { game } else { kept }).collect();
            (data.ability_1, data.ability_2, data.ability_hidden) = (fixed[0], fixed[1], fixed[2]);
            changed = true;
        }
        if changed {
            changes.write("species", &path, &data.to_bytes())?;
        }
    }
    Ok(())
}

/// The moves that the species learn: by level and from the Egg.
fn learnsets(changes: &mut Changes, gone: &Gone) -> Result<(), String> {
    for path in changes.sd.files_in("species/level_up_moves") {
        let Some(mut table) = changes.sd.read(&path).and_then(|bytes| LevelUp::from_bytes(&bytes).ok()) else { continue };
        let before = table.moves.len();
        table.moves.retain(|learned| !(gone.move_)(learned.id));
        if table.moves.len() != before {
            if table.moves.is_empty() {
                table.moves.push(LevelUpMove { id: DEFAULT_MOVE, level: 1 });
            }
            changes.write("learned moves", &path, &table.to_bytes())?;
        }
    }
    for path in changes.sd.files_in("species/egg_moves") {
        let Some(mut table) = changes.sd.read(&path).and_then(|bytes| EggMoves::from_bytes(&bytes).ok()) else { continue };
        let before = table.moves.len();
        table.moves.retain(|&id| !(gone.move_)(id));
        if table.moves.len() != before {
            changes.write("Egg moves", &path, &table.to_bytes())?;
        }
    }
    Ok(())
}

/// The evolutions and the Mega Evolutions.
fn evolutions(changes: &mut Changes, game: &GameData, gone: &Gone) -> Result<(), String> {
    // The places that stay in each file of evolutions: the target forms follow them.
    let mut places: HashMap<usize, Vec<usize>> = HashMap::new();
    for path in changes.sd.files_in("species/evolution") {
        let Some(table) = changes.sd.read(&path).and_then(|bytes| Evolutions::from_bytes(&bytes).ok()) else { continue };
        let kept: Vec<usize> = (0..table.list.len())
            .filter(|&at| {
                let evolution = table.list[at];
                let argument = evolution.argument;
                !(gone.species)(evolution.species)
                    && !match argument_of(evolution.method) {
                        Argument::Item => (gone.item)(argument),
                        Argument::Move => (gone.move_)(argument),
                        Argument::Species => (gone.species)(argument),
                        _ => false,
                    }
            })
            .collect();
        if kept.len() != table.list.len() {
            let fixed = Evolutions { list: kept.iter().map(|&at| table.list[at]).collect() };
            changes.write("evolutions", &path, &fixed.to_bytes())?;
            if let [file] = numbers_of(&path).as_slice() {
                places.insert(*file, kept);
            }
        }
    }
    for path in changes.sd.files_in("species/evolution_form") {
        let [species, form] = numbers_of(&path)[..] else { continue };
        let Some(forms) = changes.sd.read(&path) else { continue };
        let Some(kept) = places.get(&game.species_file(species as u16, form as u8)) else { continue };
        let fixed: Vec<u8> = (0..SLOTS.max(forms.len())).map(|at| kept.get(at).and_then(|&old| forms.get(old)).copied().unwrap_or(KEEP_FORM)).take(forms.len()).collect();
        if fixed != forms {
            changes.write("evolutions", &path, &fixed)?;
        }
    }
    for path in changes.sd.files_in("species/mega_evolution") {
        let Some(mut table) = changes.sd.read(&path).and_then(|bytes| MegaEvolutionTable::from_bytes(&bytes).ok()) else { continue };
        let species = numbers_of(&path).first().map_or(0, |&species| species as u16);
        let mut changed = false;
        for entry in &mut table.entries {
            let lost = match entry.method {
                MegaMethod::Item => (gone.item)(entry.argument),
                MegaMethod::Move => (gone.move_)(entry.argument),
                MegaMethod::None => false,
            };
            if !entry.is_empty() && (lost || form_gone(game, gone, species, entry.evolved_form as u8)) {
                *entry = MegaEntry::empty();
                changed = true;
            }
        }
        if changed {
            changes.write("Mega Evolutions", &path, &table.to_bytes())?;
        }
    }
    Ok(())
}

/// The teams of the trainers, their items and what their Pokémon have more.
fn trainers(changes: &mut Changes, dump: &Dump, game: &GameData, gone: &Gone) -> Result<(), String> {
    let ids: BTreeSet<usize> = ["trainer/data", "trainer/pokemon", "trainer/extra"].iter().flat_map(|folder| changes.sd.files_in(folder)).filter_map(|path| numbers_of(&path).first().copied()).filter(|_| true).collect();
    if ids.is_empty() {
        return Ok(());
    }
    let store = gen6_trainer::store::Store::open(dump)?;
    let mut any = false;
    for id in ids {
        let Ok((mut trainer, mut team)) = store.trainer(Some(changes.sd), id) else { continue };
        let mut extras = store.extras(Some(changes.sd), id, team.pokemon.len());
        let (before, extras_before) = ((trainer, team.clone()), extras.clone());
        for item in trainer.items.iter_mut().chain([&mut trainer.gift_item]) {
            if *item != 0 && (gone.item)(*item) {
                *item = 0;
            }
        }
        for extra in &mut extras.pokemon {
            if u8::try_from(extra.ability).is_ok_and(|ability| (gone.ability)(ability)) {
                extra.ability = 0;
            }
        }
        let kept: Vec<usize> = (0..team.pokemon.len()).filter(|&at| !(gone.species)(team.pokemon[at].species)).collect();
        if kept.len() != team.pokemon.len() {
            if kept.is_empty() {
                // A trainer needs a Pokémon: the default species takes the place of the first one, at its level.
                let level = team.pokemon.first().map_or(5, |pokemon| pokemon.level);
                team.pokemon = vec![gen6_core::trainer::TrainerPokemon::new(DEFAULT_SPECIES, level)];
                extras.pokemon = vec![gen6_core::trainer::PokemonExtras::none()];
            } else {
                team.pokemon = kept.iter().map(|&at| team.pokemon[at]).collect();
                extras.pokemon = kept.iter().map(|&at| extras.pokemon[at].clone()).collect();
            }
        }
        for pokemon in &mut team.pokemon {
            if form_gone(game, gone, pokemon.species, pokemon.form as u8) {
                pokemon.form = 0;
            }
            if pokemon.item != 0 && (gone.item)(pokemon.item) {
                pokemon.item = 0;
            }
            if pokemon.moves.iter().any(|&id| id != 0 && (gone.move_)(id)) {
                let mut moves: Vec<u16> = pokemon.moves.iter().copied().filter(|&id| id != 0 && !(gone.move_)(id)).collect();
                if moves.is_empty() {
                    moves.push(DEFAULT_MOVE);
                }
                moves.resize(4, 0);
                pokemon.moves.copy_from_slice(&moves);
            }
        }
        let team_changed = (trainer, &team) != (before.0, &before.1);
        if team_changed {
            store.save_trainer(changes.sd, id, &trainer, &team)?;
        }
        if extras != extras_before && changes.sd.read(&format!("trainer/extra/{id}.bin")).is_some() {
            store.save_extras(changes.sd, id, &extras)?;
        }
        if team_changed || extras != extras_before {
            changes.areas.insert("trainers");
            changes.files += 1;
            any = true;
        }
    }
    if any {
        changes.sd.mark_changed("trainer/data/index.bin")?;
    }
    Ok(())
}

/// The wild Pokémon of the maps.
fn encounters(changes: &mut Changes, dump: &Dump, game: &GameData, gone: &Gone) -> Result<(), String> {
    let files = changes.sd.files_in("overworld/zone");
    if files.is_empty() {
        return Ok(());
    }
    let zones = gen6_encounter::data::Zones::open(dump, &changes.sd.root().join("overworld"))?;
    for zone in files.iter().filter_map(|path| numbers_of(path).first().copied()) {
        let Ok(Some(mut table)) = zones.table(zone) else { continue };
        let before = table.clone();
        for method in table.methods() {
            // Another Pokémon of the same place takes the free places, so the chances stay right.
            let places = table.places_mut(method);
            let other = places.iter().find(|slot| slot.species != 0 && !(gone.species)(slot.species)).map(|slot| (slot.species, slot.form));
            let (species, form) = other.unwrap_or((DEFAULT_SPECIES, 0));
            for slot in places.iter_mut() {
                if slot.species != 0 && (gone.species)(slot.species) {
                    (slot.species, slot.form) = (species, form);
                }
                if form_gone(game, gone, slot.species, slot.form) {
                    slot.form = 0;
                }
            }
        }
        if table != before {
            zones.write(zone, &table)?;
            changes.note("wild Pokémon", &format!("overworld/zone/{zone}.bin"))?;
        }
    }
    Ok(())
}

/// The shops, the hidden items, the Berry trees and the other lists.
fn lists(changes: &mut Changes, game: &GameData, gone: &Gone) -> Result<(), String> {
    let lose = |lost: bool| if lost { Line::Drop } else { Line::Keep };
    let item = |id: u16| id != 0 && (gone.item)(id);
    for path in changes.sd.files_in("shop") {
        let folder = path.split('/').nth(1).unwrap_or_default().to_string();
        edit_csv(changes, "shops", &path, |line| match folder.as_str() {
            "pokemon" => lose((gone.species)(column(line, 0))),
            "tutor" => lose((gone.move_)(column(line, 0))),
            "money" | "points" | "miles" => lose(item(column(line, 0))),
            _ => Line::Keep,
        })?;
    }
    edit_csv(changes, "hidden items", "hidden_item/items.csv", |line| lose(item(column(line, 1))))?;
    edit_csv(changes, "hidden items", "hidden_item/random.csv", |line| {
        let found: Vec<String> = line.iter().skip(6).filter(|text| !item(text.parse().unwrap_or(0))).cloned().collect();
        match (found.first(), line.len()) {
            (None, _) => Line::Drop,
            (Some(first), length) if length > 6 && found.len() != length - 6 => {
                let first = first.clone();
                for text in line.iter_mut().skip(6) {
                    if item(text.parse().unwrap_or(0)) {
                        text.clone_from(&first);
                    }
                }
                Line::Change
            }
            _ => Line::Keep,
        }
    })?;
    edit_csv(changes, "Berry trees", "berry_tree/trees.csv", |line| lose(item(column(line, 1))))?;
    edit_csv(changes, "TMs and HMs", "machine/moves.csv", |line| lose((gone.move_)(column(line, 1))))?;
    edit_csv(changes, "static Pokémon", "static/encounters.csv", |line| {
        if (gone.species)(column(line, 1)) {
            return Line::Drop;
        }
        if line.len() > 4 && column(line, 4) != u16::MAX && item(column(line, 4)) {
            line[4] = u16::MAX.to_string();
            return Line::Change;
        }
        Line::Keep
    })?;
    edit_csv(changes, "gift Pokémon", "static/gifts.csv", |line| {
        if (gone.species)(column(line, 1)) {
            return Line::Drop;
        }
        let mut result = Line::Keep;
        if line.len() > 7 && item(column(line, 7)) {
            line[7] = "-1".to_string();
            result = Line::Change;
        }
        if line.len() > 10 && (gone.move_)(column(line, 10)) {
            line[10] = "0".to_string();
            result = Line::Change;
        }
        result
    })?;
    let form = |line: &[String]| line.get(1).and_then(|text| text.parse::<u8>().ok()).is_some_and(|form| form_gone(game, gone, column(line, 0), form));
    edit_csv(changes, "idle effects", "species/idle_effects.csv", |line| lose((gone.species)(column(line, 0)) || form(line)))?;
    edit_csv(changes, "Egg designs", "species/egg_designs.csv", |line| lose((gone.species)(column(line, 0)) || (gone.species)(column(line, 2)) || form(line)))?;
    edit_csv(changes, "fusions", "species/fusions.csv", |line| lose((0..3).any(|at| (gone.species)(column(line, at)))))?;
    for variant in gen6_choreography::variants::read(changes.sd) {
        let (Ok(move_id), Ok(species)) = (u16::try_from(variant.move_id), u16::try_from(variant.species)) else { continue };
        if (gone.move_)(move_id) || (gone.species)(species) {
            gen6_choreography::variants::delete(changes.sd, variant.file)?;
            changes.note("choreographies", gen6_choreography::variants::LIST)?;
        }
    }
    Ok(())
}

/// The Pokémon sets of the Battle Maison, the contestants of the contests and the records of the Training Battles.
fn facilities(changes: &mut Changes, dump: &Dump, gone: &Gone) -> Result<(), String> {
    let has = |folder: &str| !changes.sd.files_in(folder).is_empty();
    let (maison_files, contest_files, training_files) = (has("maison"), has("contest"), has("training_battle"));
    if maison_files {
        use gen6_maison::data::Maison;
        let game = Maison::from_dump(dump)?;
        let mut now = Maison::from_card(&game, changes.sd);
        let before = now.clone();
        for set in now.sets.iter_mut().flatten() {
            if (gone.species)(set.species) {
                (set.species, set.form) = (DEFAULT_SPECIES, 0);
            }
            if set.item != 0 && (gone.item)(set.item) {
                set.item = 0;
            }
            for id in &mut set.moves {
                if *id != 0 && (gone.move_)(*id) {
                    *id = 0;
                }
            }
            if set.moves == [0; 4] {
                set.moves[0] = DEFAULT_MOVE;
            }
        }
        if now != before {
            now.write(&game, changes.sd)?;
            changes.areas.insert("Battle Maison");
            changes.files += 1;
        }
    }
    if contest_files {
        use gen6_contest::data::{tables, Contests, Show};
        let tables = tables();
        let game = Contests::from_dump(dump, &tables)?;
        let mut now = game.from_card(&tables, changes.sd);
        let before = now.clone();
        for (table, records) in tables.iter().zip(&mut now.records) {
            for record in records.iter_mut() {
                for field in &table.fields {
                    let Some(value) = field.get(record).map(|value| value as u16) else { continue };
                    let fixed = match field.show {
                        Show::Species if (gone.species)(value) => DEFAULT_SPECIES,
                        Show::Move if value != 0 && (gone.move_)(value) => DEFAULT_MOVE,
                        _ => continue,
                    };
                    field.set(record, f64::from(fixed));
                }
            }
        }
        if now != before {
            now.write(&game, &tables, changes.sd)?;
            changes.areas.insert("contests");
            changes.files += 1;
        }
    }
    if training_files {
        use gen6_training_battle::data::{tables, Battles, Show};
        let tables = tables();
        let game = Battles::from_dump(dump, &tables)?;
        let mut now = game.from_card(&tables, changes.sd);
        let before = now.clone();
        for (table, records) in tables.iter().zip(&mut now.records) {
            for record in records.iter_mut() {
                for field in &table.fields {
                    let Some(value) = field.get(record).map(|value| value as u16) else { continue };
                    let fixed = match field.show {
                        Show::Species if (gone.species)(value) => f64::from(DEFAULT_SPECIES),
                        Show::Item if value != 0 && (gone.item)(value) => field.none_value(),
                        _ => continue,
                    };
                    field.set(record, fixed);
                }
            }
        }
        if now != before {
            now.write(&game, &tables, changes.sd)?;
            changes.areas.insert("Training Battles");
            changes.files += 1;
        }
    }
    Ok(())
}

/// Cleans the files of the studio. Gives what changed, or `None` when nothing did.
pub(crate) fn clean(dump: &Dump, sd: &SdCard, game: &mut GameData) -> Result<Option<String>, String> {
    let mut changes = Changes { sd, areas: BTreeSet::new(), files: 0 };
    let game = &*game;
    with_gone(sd, |gone| -> Result<(), String> {
        species_data(&mut changes, game, gone)?;
        learnsets(&mut changes, gone)?;
        evolutions(&mut changes, game, gone)?;
        trainers(&mut changes, dump, game, gone)?;
        encounters(&mut changes, dump, game, gone)?;
        lists(&mut changes, game, gone)?;
        facilities(&mut changes, dump, gone)
    })?;
    let areas: Vec<&str> = changes.areas.iter().copied().collect();
    Ok((changes.files > 0).then(|| format!("The data of the studio were cleaned: {}.", areas.join(", "))))
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn what_is_gone_leaves_the_files() {
        let Some(dump) = crate::tests::dump() else { return };
        let folder = std::env::temp_dir().join(format!("gen6_clean_data_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open(folder.to_str().unwrap()).unwrap();
        let mut game = GameData::open(&dump, Some(&sd)).unwrap();
        let mut data = game.original_species(25, 0).unwrap();
        let ability = data.ability_1;
        (data.ability_1, data.item_5) = (200, 950);
        sd.write("species/data/25_0.bin", &data.to_bytes()).unwrap();
        sd.write("species/egg_moves/25.bin", &[2, 0, 33, 0, 0x84, 0x03]).unwrap();
        sd.write("shop/money/0.csv", b"# number,price\n4,10\n950,10\n").unwrap();
        sd.write("berry_tree/trees.csv", b"# number,item\n1,950,1,1,1,1,1\n").unwrap();
        sd.write("species/fusions.csv", b"800,25,26\n25,26,27\n").unwrap();
        let message = clean(&dump, &sd, &mut game).unwrap().unwrap();
        assert!(message.contains("shops"), "{message}");
        let now = SpeciesData::from_bytes(&sd.read("species/data/25_0.bin").unwrap()).unwrap();
        assert_eq!((now.ability_1, now.item_5), (ability, 0));
        assert_eq!(sd.read("species/egg_moves/25.bin").unwrap(), [1, 0, 33, 0]);
        assert_eq!(sd.read("shop/money/0.csv").unwrap(), b"# number,price (0: the price of the game)\n4,10\n");
        assert!(sd.read("berry_tree/trees.csv").is_none());
        assert_eq!(sd.read("species/fusions.csv").unwrap(), b"# body,parts,fusion\n25,26,27\n");
        assert_eq!(clean(&dump, &sd, &mut game).unwrap(), None);
        let _ = std::fs::remove_dir_all(folder);
    }
}
