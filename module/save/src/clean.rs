//! Takes out of a save what Gen6 Studio does not have any more: a species or a form of a pack that was removed, a new item, move or
//! ability that was deleted. The game must never read such a number.
//!
//! Only the numbers that the studio adds are looked at. A number of the game is never changed.
//!
//! - A Pokémon whose species is gone leaves the party and the boxes. A party never becomes empty: Bulbasaur takes the first place.
//! - A form that is gone becomes the normal form.
//! - A held item or an item of the Bag that is gone leaves.
//! - A move that is gone leaves. A Pokémon without a move learns Pound.
//! - An ability that is gone becomes the ability of the species in the same place.

use crate::context::GameData;
use crate::data::{self, BOX_COUNT, BOX_SLOTS};
use crate::editor;
use crate::format::{self, Save};
use crate::pokemon::Pokemon;
use crate::{bank, live};
use gen6_core::{Dump, SdCard};
use gen6_species_base::extras;
use std::path::Path;

/// The species that takes the first place of a party whose Pokémon are all gone, and the move of a Pokémon that has none.
pub(crate) const DEFAULT_SPECIES: u16 = 1;
pub(crate) const DEFAULT_MOVE: u16 = 1;
/// The first numbers that the studio gives to a new move; the items and the abilities have them in [`gen6_core`].
const FIRST_NEW_MOVE: u16 = 900;
const LAST_NEW_MOVE: u16 = 931;
/// The save slots of the plugin.
const SLOTS: usize = 9;

/// Says which numbers are gone.
pub(crate) struct Gone<'a> {
    pub species: &'a dyn Fn(u16) -> bool,
    pub form: &'a dyn Fn(u16, u8) -> bool,
    pub item: &'a dyn Fn(u16) -> bool,
    pub move_: &'a dyn Fn(u16) -> bool,
    pub ability: &'a dyn Fn(u8) -> bool,
}

/// What a cleaning changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Report {
    pub pokemon: usize,
    pub forms: usize,
    pub items: usize,
    pub moves: usize,
    pub abilities: usize,
}

impl Report {
    pub fn is_empty(&self) -> bool {
        *self == Report::default()
    }

    fn add(&mut self, other: Report) {
        self.pokemon += other.pokemon;
        self.forms += other.forms;
        self.items += other.items;
        self.moves += other.moves;
        self.abilities += other.abilities;
    }

    pub fn message(&self) -> String {
        let parts = [(self.pokemon, "Pokémon removed or replaced"), (self.forms, "forms reset"), (self.items, "items removed"), (self.moves, "moves removed"), (self.abilities, "abilities changed")];
        let found: Vec<String> = parts.iter().filter(|part| part.0 > 0).map(|(number, what)| format!("{number} {what}")).collect();
        found.join(", ")
    }
}

/// Cleans one Pokémon whose species is there. True when it changed.
fn clean_pokemon(game: &mut GameData, gone: &Gone, pokemon: &mut Pokemon, report: &mut Report) -> bool {
    let before = *pokemon;
    if (gone.form)(pokemon.species(), pokemon.form()) {
        editor::change_species(game, pokemon, pokemon.species(), 0);
        report.forms += 1;
    }
    if pokemon.item() != 0 && (gone.item)(pokemon.item()) {
        pokemon.set_item(0);
        report.items += 1;
    }
    let known: Vec<(u16, u8, u8)> = (0..4).map(|slot| (pokemon.move_id(slot), pokemon.pp(slot), pokemon.pp_ups(slot))).collect();
    let kept: Vec<(u16, u8, u8)> = known.iter().copied().filter(|&(id, _, _)| id != 0 && !(gone.move_)(id)).collect();
    let removed = known.iter().filter(|&&(id, _, _)| id != 0).count() - kept.len();
    if removed > 0 {
        report.moves += removed;
        for slot in 0..4 {
            let (id, points, ups) = kept.get(slot).copied().unwrap_or((0, 0, 0));
            pokemon.set_move_id(slot, id);
            pokemon.set_pp(slot, points);
            pokemon.set_pp_ups(slot, ups);
        }
        if kept.is_empty() {
            pokemon.set_move_id(0, DEFAULT_MOVE);
            pokemon.set_pp(0, game.full_points(DEFAULT_MOVE, 0));
        }
    }
    if (gone.ability)(pokemon.ability()) {
        if let Some(found) = game.species(pokemon.species(), pokemon.form()) {
            let slot = match pokemon.ability_slot() {
                2 => found.ability_2,
                4 => found.ability_hidden,
                _ => found.ability_1,
            };
            pokemon.set_ability(slot);
            report.abilities += 1;
        }
    }
    *pokemon != before
}

/// Cleans the party, the boxes and the Bag of a save.
pub(crate) fn clean(save: &mut Save, game: &mut GameData, gone: &Gone) -> Report {
    let mut report = Report::default();
    let party = data::party(save);
    let mut kept = Vec::new();
    let mut changed = false;
    for mut pokemon in party.iter().copied() {
        // A record with a wrong checksum is left as it is.
        if !pokemon.sound || pokemon.is_empty() {
            kept.push(pokemon);
        } else if (gone.species)(pokemon.species()) {
            report.pokemon += 1;
            changed = true;
        } else {
            if clean_pokemon(game, gone, &mut pokemon, &mut report) {
                game.calculate(&mut pokemon);
                changed = true;
            }
            kept.push(pokemon);
        }
    }
    // The game needs a Pokémon in the party.
    if kept.is_empty() {
        if let Some(mut first) = party.first().copied() {
            editor::change_species(game, &mut first, DEFAULT_SPECIES, 0);
            clean_pokemon(game, gone, &mut first, &mut report);
            game.calculate(&mut first);
            first.heal();
            kept.push(first);
        }
    }
    if changed {
        data::set_party(save, &kept);
    }
    for number in 0..BOX_COUNT {
        for slot in 0..BOX_SLOTS {
            let mut pokemon = data::boxed(save, number, slot);
            if !pokemon.sound || pokemon.is_empty() {
                continue;
            }
            if (gone.species)(pokemon.species()) {
                report.pokemon += 1;
                data::set_boxed(save, number, slot, &Pokemon::empty());
            } else if clean_pokemon(game, gone, &mut pokemon, &mut report) {
                data::set_boxed(save, number, slot, &pokemon);
            }
        }
    }
    for pocket in 0..data::pockets(save).len() {
        let entries = data::pocket(save, pocket);
        let kept: Vec<(u16, u16)> = entries.iter().copied().filter(|&(item, _)| !(gone.item)(item)).collect();
        report.items += entries.len() - kept.len();
        data::set_pocket(save, pocket, &kept);
    }
    report
}

/// Runs `with` with the numbers that are gone for the files of the studio now.
pub(crate) fn with_gone<R>(sd: &SdCard, with: impl FnOnce(&Gone) -> R) -> R {
    let missing = |folder: &str, id: usize| sd.read(&format!("{folder}/{id}.bin")).is_none();
    let species = |id: u16| id != 0 && !extras::is_species(usize::from(id));
    let item = |id: u16| {
        let id = usize::from(id);
        (gen6_core::custom_item::FIRST_ID..=gen6_core::custom_item::LAST_ID).contains(&id) && missing("item/custom", id)
    };
    let move_ = |id: u16| (FIRST_NEW_MOVE..=LAST_NEW_MOVE).contains(&id) && missing("move/custom", usize::from(id));
    let ability = |id: u8| usize::from(id) >= gen6_core::custom_ability::FIRST_ID && missing("ability", usize::from(id));
    // The forms are asked with the data of the game.
    let form = |_: u16, _: u8| false;
    with(&Gone { species: &species, form: &form, item: &item, move_: &move_, ability: &ability })
}

/// Cleans a save in memory with the files of the studio.
pub(crate) fn clean_save(save: &mut Save, game: &mut GameData, sd: &SdCard) -> Report {
    extras::invalidate();
    extras::refresh(Some(sd));
    with_gone(sd, |gone| {
        // The number of forms of each species that the save can have.
        let mut counts = std::collections::HashMap::new();
        let mut all = data::party(save);
        all.extend((0..BOX_COUNT).flat_map(|number| (0..BOX_SLOTS).map(move |slot| (number, slot))).map(|(number, slot)| data::boxed(save, number, slot)));
        for pokemon in all.iter().filter(|pokemon| !pokemon.is_empty()) {
            counts.entry(pokemon.species()).or_insert_with(|| game.form_count(pokemon.species()));
        }
        let form = |species: u16, form: u8| form != 0 && counts.get(&species).is_some_and(|&count| usize::from(form) >= count);
        clean(save, game, &Gone { form: &form, ..*gone })
    })
}

/// Cleans one save file and keeps a copy of it first.
fn clean_file(path: &Path, game: &mut GameData, sd: &SdCard) -> Result<(Report, Option<(Save, Vec<usize>)>), String> {
    let loaded = Save::read(path)?;
    let mut edited = loaded.clone();
    let report = clean_save(&mut edited, game, sd);
    if report.is_empty() {
        return Ok((report, None));
    }
    let written = format::write_changes(path, &loaded, &edited, Some(&gen6_core::setting::save_copies_folder()))?;
    Ok((report, Some(written)))
}

/// Cleans the extra boxes of the plugin (the banks) and its save slots.
pub(crate) fn clean_others(game: &mut GameData, sd: &SdCard, main: Option<&Save>) -> Result<Report, String> {
    let mut report = Report::default();
    for slot in 0..SLOTS {
        let path = sd.root().join("saves").join(slot.to_string()).join("main");
        if path.is_file() {
            report.add(clean_file(&path, game, sd)?.0);
        }
    }
    let banks = sd.root().join("save/banks");
    if let Some(main) = main {
        // The boxes of the bank in use are the ones of the save.
        let used = bank::current(&banks);
        for number in (0..bank::BANKS).filter(|&number| number != used) {
            if !banks.join(format!("{number}.bin")).is_file() {
                continue;
            }
            let mut boxes = bank::read(&banks, number, main)?;
            // Only the boxes come from the bank: the party and the Bag of the save are not counted again.
            data::set_party(&mut boxes, &[]);
            for pocket in 0..data::pockets(&boxes).len() {
                data::set_pocket(&mut boxes, pocket, &[]);
            }
            let found = clean_save(&mut boxes, game, sd);
            if !found.is_empty() {
                bank::write(&banks, number, &boxes)?;
                report.add(found);
            }
        }
    }
    Ok(report)
}

/// Cleans the data of the studio, the save file of the game, then the files of the plugin. Gives what changed, or `None` when nothing did.
pub fn clean_files(dump: &Dump, sd: &SdCard, save_file: Option<&Path>) -> Result<Option<String>, String> {
    // A list of the packs that does not read must not take every Pokémon of a pack out of the save.
    gen6_pack::Library::open(sd)?;
    extras::invalidate();
    extras::refresh(Some(sd));
    let mut game = GameData::open(dump, Some(sd))?;
    // The data of the studio first: the save reads the moves of the species.
    let data = crate::clean_data::clean(dump, sd, &mut game)?;
    let mut report = Report::default();
    let mut main = None;
    if let Some(path) = save_file.filter(|path| path.is_file()) {
        let (found, written) = clean_file(path, &mut game, sd)?;
        report.add(found);
        if let Some((now, changed)) = written {
            // A running game takes the change too.
            live::send(sd, &now, &changed, None)?;
        }
        main = Some(Save::read(path)?);
    }
    report.add(clean_others(&mut game, sd, main.as_ref())?);
    let save = (!report.is_empty()).then(|| format!("The save was cleaned: {}. A copy of each file was kept.", report.message()));
    let found: Vec<String> = data.into_iter().chain(save).collect();
    Ok((!found.is_empty()).then(|| found.join("\n")))
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn what_is_gone_leaves_the_save() {
        let Some(dump) = crate::tests::dump() else { return };
        let mut game = GameData::open(&dump, None).unwrap();
        let mut save = if gen6_core::game::Game::current().is_x_y() { format::empty_x_y_for_test() } else { format::empty_for_test() };
        let pokemon = |species: u16, item: u16, moves: [u16; 2]| {
            let mut new = Pokemon::empty();
            new.set_species(species);
            new.set_item(item);
            for (slot, id) in moves.into_iter().enumerate() {
                new.set_move_id(slot, id);
                new.set_pp(slot, 7);
            }
            new
        };
        data::set_party(&mut save, &[pokemon(800, 0, [33, 45])]);
        data::set_boxed(&mut save, 0, 0, &pokemon(25, 901, [900, 84]));
        data::set_boxed(&mut save, 0, 1, &pokemon(800, 0, [33, 0]));
        data::set_boxed(&mut save, 0, 2, &pokemon(25, 4, [900, 0]));
        data::set_pocket(&mut save, 0, &[(901, 3), (4, 5)]);
        let gone = Gone { species: &|id| id == 800, form: &|_, _| false, item: &|id| id == 901, move_: &|id| id == 900, ability: &|_| false };
        let report = clean(&mut save, &mut game, &gone);
        assert_eq!((report.pokemon, report.items, report.moves), (2, 2, 2));
        // The party keeps one Pokémon: the default one.
        assert_eq!(data::party(&save).iter().map(Pokemon::species).collect::<Vec<_>>(), [DEFAULT_SPECIES]);
        let first = data::boxed(&save, 0, 0);
        assert_eq!((first.item(), first.move_id(0), first.pp(0), first.move_id(1)), (0, 84, 7, 0));
        assert!(data::boxed(&save, 0, 1).is_empty());
        assert_eq!((data::boxed(&save, 0, 2).move_id(0), data::boxed(&save, 0, 2).item()), (DEFAULT_MOVE, 4));
        assert_eq!(data::pocket(&save, 0), [(4, 5)]);
        // A second cleaning finds nothing.
        assert!(clean(&mut save, &mut game, &gone).is_empty());
    }
}
