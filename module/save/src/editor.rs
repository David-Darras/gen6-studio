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

//! The editor of one Pokémon, the same for the party and for the boxes, and the changes that go together: a new species also
//! changes the name, the ability, the gender and the experience.

use crate::context::GameData;
use crate::controls::{menu_showing, reachable, text_box};
use crate::data::Trainer;
use crate::pokemon::{self, Pokemon, MAX_EV, MAX_EV_TOTAL, STAT_NAMES};
use crate::sets::{self, HIDDEN_POWER_TYPES};
use gen6_species::{live, menus};
use gen6_ui::item_menu::{self, ItemList};
use gen6_ui::picker::{picker, Group};
use gen6_ui::theme::color;
use gen6_ui::{egui, game_text, widget};
use std::sync::{Arc, Mutex};

/// The balls of the game, from the number 1.
pub const BALLS: [&str; 25] = [
    "Master Ball", "Ultra Ball", "Great Ball", "Poké Ball", "Safari Ball", "Net Ball", "Dive Ball", "Nest Ball", "Repeat Ball",
    "Timer Ball", "Luxury Ball", "Premier Ball", "Dusk Ball", "Heal Ball", "Quick Ball", "Cherish Ball", "Fast Ball", "Level Ball",
    "Lure Ball", "Heavy Ball", "Love Ball", "Friend Ball", "Moon Ball", "Sport Ball", "Dream Ball",
];
const GENDERS: [&str; 3] = ["Male", "Female", "No gender"];
/// The most steps of an Egg and the most friendship.
const MOST: f64 = 255.0;

/// The item of each ball, in the order of [`BALLS`].
const BALL_ITEMS: [usize; 25] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 492, 493, 494, 495, 496, 497, 498, 499, 576];

/// The names that the menus of the editor show, and what the tools keep between two frames.
pub struct Lists {
    /// The abilities, from the number 1.
    pub abilities: Vec<String>,
    /// On: the menus of the abilities and of the moves show what the species can have in Gen 6, and the effort values follow the rules.
    pub legal: bool,
    /// The text of the box "Import Showdown text", and whether the box is open.
    pub text: String,
    pub show_text: bool,
    /// What the last tool did.
    pub message: Option<(bool, String)>,
}

impl Default for Lists {
    fn default() -> Lists {
        Lists { abilities: Vec::new(), legal: true, text: String::new(), show_text: false, message: None }
    }
}

/// A number that changes each time: for the personality values of a new Pokémon.
pub fn random() -> u32 {
    use std::hash::{BuildHasher, Hasher};
    // Each new state of the library has other keys.
    std::collections::hash_map::RandomState::new().build_hasher().finish() as u32
}

/// The year (from 2000), the month and the day of today (UTC).
pub fn today() -> (u8, u8, u8) {
    let days = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86_400);
    date_of(days as i64)
}

/// The date of a number of days after the 1st of January 1970.
fn date_of(days: i64) -> (u8, u8, u8) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = if month_from_march < 10 { month_from_march + 3 } else { month_from_march - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    ((year - 2000).clamp(0, 255) as u8, month as u8, day as u8)
}

/// The genders that the species can have.
pub(crate) fn genders(ratio: u8) -> &'static [u8] {
    match ratio {
        0 => &[0],
        254 => &[1],
        255 => &[2],
        _ => &[0, 1],
    }
}

/// The entry of the species menu that shows a Pokémon: its species and form, and for the normal form of a species that has a form for
/// its gender, that form.
fn menu_entry(pokemon: &Pokemon) -> (usize, usize) {
    let species = usize::from(pokemon.species());
    let form = usize::from(pokemon.form());
    if form == 0 {
        if let Some(entry) = gen6_species_base::extras::form_of_gender_number(species, pokemon.gender()) {
            return (species, entry);
        }
    }
    (species, form)
}

/// Applies a choice of the species menu: an entry that belongs to a gender gives the normal form and that gender (the game gives the
/// Pokémon the stats and the model of the entry from its gender).
fn choose_entry(data: &mut GameData, pokemon: &mut Pokemon, species: u16, form: u8) {
    match gen6_species_base::extras::gender_number_of_form(usize::from(species), usize::from(form)) {
        Some(gender) => {
            change_species(data, pokemon, species, 0);
            pokemon.set_gender(gender);
        }
        None => change_species(data, pokemon, species, form),
    }
}

/// Gives a Pokémon another species or form: its level stays, and what depends on the species follows.
pub fn change_species(data: &mut GameData, pokemon: &mut Pokemon, species: u16, form: u8) {
    let level = data.level(pokemon.species(), pokemon.form(), pokemon.experience()).unwrap_or(5);
    let new_species = species != pokemon.species();
    pokemon.set_species(species);
    pokemon.set_form(form);
    let Some(found) = data.species(species, form) else { return };
    if let Some(points) = data.experience(species, form, level) {
        pokemon.set_experience(points);
    }
    if new_species && !pokemon.has_nickname() {
        let name = data.species_name(species, pokemon.language());
        pokemon.set_nickname(&name);
    }
    let slot = match pokemon.ability_slot() {
        2 => 1,
        4 => 2,
        _ => 0,
    };
    pokemon.set_ability([found.ability_1, found.ability_2, found.ability_hidden][slot]);
    let allowed = genders(found.gender_ratio);
    if !allowed.contains(&pokemon.gender()) {
        pokemon.set_gender(allowed[0]);
    }
}

/// A new Pokémon of the player: level 100, the best friendship and individual values, and the last moves of its levels with
/// the most PP Ups. It says that it was met at level 5.
pub fn new_pokemon(data: &mut GameData, trainer: &Trainer, origin: Origin, species: u16) -> Pokemon {
    made_pokemon(data, trainer, origin, species, 0, 100)
}

/// The same, with a form and a level. The Pokémon is not shiny.
pub fn made_pokemon(data: &mut GameData, trainer: &Trainer, origin: Origin, species: u16, form: u8, level: u8) -> Pokemon {
    const MET_LEVEL: u8 = 5;
    const PP_UPS: u8 = 3;
    let mut new = Pokemon::empty();
    new.set_key(random());
    new.set_personality(random());
    new.set_trainer_id(trainer.trainer_id);
    new.set_secret_id(trainer.secret_id);
    new.set_shiny(false);
    new.set_language(origin.language);
    new.set_origin(origin.version, origin.country, origin.region, origin.console, origin.language);
    new.set_species(species);
    new.set_form(form);
    new.set_ability_slot(1);
    let name = data.species_name(species, origin.language);
    new.set_nickname(&name);
    if let Some(found) = data.species(species, form) {
        new.set_ability(found.ability_1);
        new.set_friendship(u8::MAX);
        let allowed = genders(found.gender_ratio);
        let female = allowed.len() > 1 && (random() & 0xFF) < u32::from(found.gender_ratio);
        new.set_gender(if female { 1 } else { allowed[0] });
    }
    if let Some(points) = data.experience(species, form, level) {
        new.set_experience(points);
    }
    new.set_nature((random() % 25) as u8);
    for stat in 0..6 {
        new.set_iv(stat, 31);
    }
    for (slot, id) in data.moves_at(species, form, level).into_iter().enumerate() {
        new.set_move_id(slot, id);
        new.set_pp_ups(slot, PP_UPS);
        let points = data.full_points(id, PP_UPS);
        new.set_pp(slot, points);
    }
    new.set_trainer_name(&trainer.name);
    new.set_trainer_gender(trainer.gender);
    new.set_ball(4);
    new.set_met_level(MET_LEVEL.min(level));
    new.set_met_date(today());
    new.set_met_location(origin.place);
    data.calculate(&mut new);
    new
}

/// What a new Pokémon says about the game where it comes from.
#[derive(Clone, Copy, Debug, Default)]
pub struct Origin {
    pub version: u8,
    pub country: u8,
    pub region: u8,
    pub console: u8,
    pub language: u8,
    /// The number of the name of the place where it is met.
    pub place: u16,
}

/// The name of a line, blue with ↺ when the value is not the one of the file. Gives true at the click on ↺.
fn name(ui: &mut egui::Ui, text: &str, changed: bool) -> bool {
    ui.horizontal(|ui| widget::field_name(ui, text, changed).1).inner
}

/// A line of the grid: the name with its mark, then the control. A click on ↺ puts back the value of the file.
macro_rules! line {
    ($ui:expr, $label:expr, $pokemon:ident, $file:expr, $get:ident, $set:ident, $control:expr) => {{
        let old = $file.map(|f| f.$get());
        if name($ui, $label, old.as_ref().is_some_and(|old| *old != $pokemon.$get())) {
            if let Some(old) = old {
                $pokemon.$set(old);
            }
        }
        $control;
        $ui.end_row();
    }};
}

fn section(ui: &mut egui::Ui, title: &str, content: impl FnOnce(&mut egui::Ui)) {
    ui.vertical(|ui| {
        widget::card(ui, |ui| {
            // The tightest rows: a page of the editor fits the window without a scroll.
            ui.spacing_mut().item_spacing.y = 3.0;
            ui.label(widget::title(title));
            content(ui);
        });
    });
}

/// The editor of a Pokémon that is not empty. `file` is the same Pokémon as the file has it.
#[allow(clippy::too_many_arguments)]
pub fn show(ui: &mut egui::Ui, data: &mut GameData, lists: &mut Lists, items: &Arc<Mutex<ItemList>>, pokemon: &mut Pokemon, file: Option<&Pokemon>, in_party: bool) {
    if !pokemon.sound {
        widget::badge(ui, "The checksum of this Pokémon is wrong: the game shows a bad Egg. A change writes a good checksum.", color::ROSE);
    }
    if data.species(pokemon.species(), pokemon.form()).is_none() {
        widget::badge(ui, "Species not known: its pack is not on the SD card", color::amber());
    }
    tools(ui, data, lists, pokemon);
    ui.add_space(3.0);
    let legal = lists.legal;
    // Two columns, so that the page fits without a side scroll: the Pokémon on the left, its moves and statistics on the right.
    // Each column is as wide as its cards: no empty space at the right of a card. A narrow window puts the cards one under the other.
    if ui.available_width() >= 880.0 {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.vertical(|ui| section(ui, "Pokémon", |ui| identity(ui, data, lists, items, pokemon, file, legal)));
            ui.vertical(|ui| {
                section(ui, "Moves", |ui| moves(ui, data, pokemon, file, legal));
                ui.add_space(3.0);
                section(ui, "Statistics", |ui| statistics(ui, data, pokemon, file, in_party, legal));
            });
        });
    } else {
        section(ui, "Pokémon", |ui| identity(ui, data, lists, items, pokemon, file, legal));
        ui.add_space(3.0);
        section(ui, "Moves", |ui| moves(ui, data, pokemon, file, legal));
        ui.add_space(3.0);
        section(ui, "Statistics", |ui| statistics(ui, data, pokemon, file, in_party, legal));
    }
}

/// The row of help to build a Pokémon: the Legal switch, the text of Showdown, the sets of the players and Hidden Power.
fn tools(ui: &mut egui::Ui, data: &mut GameData, lists: &mut Lists, pokemon: &mut Pokemon) {
    widget::card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(widget::title("Build"));
            widget::chip(ui, "Legal", &mut lists.legal).on_hover_text("On: the menus show only the abilities and the moves that the species can have in Gen 6, and the effort values follow the rules (252 for a statistic, 510 in all).\nOff: any ability, any move and any value, the legal ones first.");
            if widget::button(ui, "Export") {
                ui.ctx().copy_text(sets::export(data, pokemon));
                lists.message = Some((true, "The set is copied as Showdown text: paste it in the team builder of Pokémon Showdown.".to_string()));
            }
            if widget::button(ui, if lists.show_text { "Close the import" } else { "Import" }) {
                lists.show_text = !lists.show_text;
            }
            let species = usize::from(pokemon.species());
            let sets_of_species = gen6_trainer::sets_of(species);
            if !sets_of_species.is_empty() {
                let mut chosen = 0u16;
                let entries: Vec<(u16, String)> = sets_of_species.iter().enumerate().map(|(at, set)| (at as u16 + 1, gen6_ui::picker::numbered(at + 1, sets_of_species.len(), &format!("{} — {}", set.name, live::item_name(usize::from(set.item)))))).collect();
                if picker(ui, "save_popular_set", "Popular set", 230.0, &mut chosen, None, || vec![Group { title: "Sets of Smogon".to_string(), entries: entries.clone() }]) && chosen > 0 {
                    sets::load_set(data, pokemon, &sets_of_species[usize::from(chosen) - 1]);
                    lists.message = Some((true, "The set is loaded, at level 50 with 3 PP Ups on each move. The gender and the name stay.".to_string()));
                }
            }
            if sets_of_species.is_empty() && widget::button(ui, "Legal set") {
                sets::auto_set(data, pokemon);
                lists.message = Some((true, "A legal set is loaded.".to_string()));
            }
            let mut kind = sets::hidden_power_type(pokemon) as u16;
            let shown = format!("Hidden Power: {}", gen6_ui::picker::numbered(kind, HIDDEN_POWER_TYPES.len() - 1, HIDDEN_POWER_TYPES[usize::from(kind)]));
            if picker(ui, "save_hidden_power", &shown, 210.0, &mut kind, None, || vec![Group { title: "Type of Hidden Power".to_string(), entries: HIDDEN_POWER_TYPES.iter().enumerate().map(|(at, name)| (at as u16, gen6_ui::picker::numbered(at, HIDDEN_POWER_TYPES.len() - 1, name))).collect() }]) {
                sets::set_hidden_power(pokemon, usize::from(kind));
                lists.message = Some((true, format!("The individual values now give a Hidden Power of type {}.", HIDDEN_POWER_TYPES[usize::from(kind)])));
            }
        });
        if lists.show_text {
            ui.add_space(4.0);
            ui.label(widget::hint("Paste a set of Showdown text. It replaces the species, the item, the ability, the nature, the moves, the effort values and the individual values."));
            text_box(ui, "showdown_text", &mut lists.text, 6, 460.0);
            ui.horizontal(|ui| {
                if widget::button(ui, "Apply") {
                    let text = std::mem::take(&mut lists.text);
                    lists.message = Some(match sets::import(data, pokemon, &text) {
                        Ok(problems) if problems.is_empty() => (true, "The set is applied.".to_string()),
                        Ok(problems) => (false, format!("The set is applied. {}", problems.join(" "))),
                        Err(message) => {
                            lists.text = text;
                            (false, message)
                        }
                    });
                    lists.show_text = !lists.text.is_empty();
                }
                if widget::button(ui, "Clear the text") {
                    lists.text.clear();
                }
            });
        }
        if let Some((good, message)) = &lists.message {
            ui.label(egui::RichText::new(message).color(if *good { color::GREEN } else { color::ROSE }));
        }
    });
}

fn identity(ui: &mut egui::Ui, data: &mut GameData, lists: &Lists, items: &Arc<Mutex<ItemList>>, pokemon: &mut Pokemon, file: Option<&Pokemon>, legal: bool) {
    egui::Grid::new("save_identity").num_columns(2).spacing([10.0, 2.0]).show(ui, |ui| {
        let old = file.map(|f| (f.species(), f.form()));
        if name(ui, "Species", old.is_some_and(|old| old != (pokemon.species(), pokemon.form()))) {
            if let Some((species, form)) = old {
                change_species(data, pokemon, species, form);
            }
        }
        // A Pokémon of a species with a Male or Female entry keeps the normal form: its gender picks the entry.
        let mut value = menu_entry(pokemon);
        if menus::pokemon_menu(ui, "save_species", &mut value, 260.0, None, None) && value.0 != 0 {
            choose_entry(data, pokemon, value.0 as u16, value.1 as u8);
        }
        ui.end_row();

        line!(ui, "Nickname", pokemon, file, nickname_value, set_nickname_value, ui.horizontal(|ui| {
            let mut given = pokemon.has_nickname();
            if widget::checkbox(ui, &mut given, "Given").changed() {
                pokemon.set_has_nickname(given);
                if !given {
                    let name = data.species_name(pokemon.species(), pokemon.language());
                    pokemon.set_nickname(&name);
                }
            }
            if name_field(ui, pokemon) {
                pokemon.set_has_nickname(true);
            }
        }));

        let level = data.level(pokemon.species(), pokemon.form(), pokemon.experience());
        let old = file.and_then(|f| data.level(f.species(), f.form(), f.experience()));
        if name(ui, "Level", old.is_some() && old != level) {
            if let Some(file) = file {
                pokemon.set_experience(file.experience());
            }
        }
        match level {
            Some(level) => {
                let mut chosen = level;
                if widget::spin(ui, &mut chosen, 1.0, 100.0) && chosen != level {
                    if let Some(points) = data.experience(pokemon.species(), pokemon.form(), chosen) {
                        pokemon.set_experience(points);
                    }
                }
            }
            None => {
                ui.label("—");
            }
        }
        ui.end_row();

        line!(ui, "Experience", pokemon, file, experience, set_experience, {
            let most = data.experience(pokemon.species(), pokemon.form(), 100).unwrap_or(u32::MAX).max(pokemon.experience());
            let mut points = pokemon.experience();
            if widget::spin(ui, &mut points, 0.0, f64::from(most)) {
                pokemon.set_experience(points);
            }
        });

        let egg = pokemon.is_egg();
        line!(ui, if egg { "Egg steps left" } else { "Friendship" }, pokemon, file, friendship, set_friendship, {
            let mut value = pokemon.friendship();
            if widget::spin(ui, &mut value, 0.0, MOST) {
                pokemon.set_friendship(value);
            }
        });

        line!(ui, "Shiny", pokemon, file, is_shiny, set_shiny, {
            let mut shiny = pokemon.is_shiny();
            if widget::checkbox(ui, &mut shiny, "Shiny").changed() {
                pokemon.set_shiny(shiny);
            }
        });

        line!(ui, "Egg", pokemon, file, is_egg, set_egg, {
            let mut egg = pokemon.is_egg();
            if widget::checkbox(ui, &mut egg, "Still in its Egg").changed() {
                pokemon.set_egg(egg);
            }
        });

        line!(ui, "Gender", pokemon, file, gender, set_gender, {
            let allowed = data.species(pokemon.species(), pokemon.form()).map_or(&[0u8, 1, 2][..], |s| genders(s.gender_ratio));
            // One button for each gender that the species can have: the chosen one has the color of its sign.
            ui.horizontal(|ui| {
                for &gender in allowed {
                    let (sign, color) = match gender {
                        0 => ("\u{2642}", egui::Color32::from_rgb(0x5B, 0x9B, 0xF0)),
                        1 => ("\u{2640}", egui::Color32::from_rgb(0xEC, 0x6A, 0xB0)),
                        _ => ("None", egui::Color32::from_gray(0xB0)),
                    };
                    let chosen = pokemon.gender() == gender;
                    let (response, clicked) = widget::button_response(ui, egui::RichText::new(sign).size(16.0), chosen.then_some(color));
                    response.on_hover_text(GENDERS[usize::from(gender)]);
                    if clicked {
                        pokemon.set_gender(gender);
                    }
                }
            });
        });

        line!(ui, "Nature", pokemon, file, nature, set_nature, {
            let names: Vec<String> = data.natures.natures.iter().enumerate().map(|(at, n)| gen6_ui::picker::numbered(at, data.natures.natures.len(), &format!("{}  ({})", n.name, n.summary()))).collect();
            let mut at = usize::from(pokemon.nature());
            let shown = data.natures.natures.get(at).map_or_else(|| gen6_ui::picker::numbered(at, data.natures.natures.len(), "Unknown"), |n| gen6_ui::picker::numbered(at, data.natures.natures.len(), &n.name));
            if menu_showing(ui, "nature", &mut at, &names, &shown, 150.0) {
                pokemon.set_nature(at as u8);
            }
        });

        line!(ui, "Ability", pokemon, file, ability, set_ability, {
            let slots = data.species(pokemon.species(), pokemon.form()).map_or([pokemon.ability(); 3], |s| [s.ability_1, s.ability_2, s.ability_hidden]);
            let name = |id: u8| gen6_ui::picker::numbered(id, lists.abilities.len(), lists.abilities.get(usize::from(id).wrapping_sub(1)).map_or("Unknown", String::as_str));
            let mut own: Vec<(u16, String)> = Vec::new();
            for (at, &id) in slots.iter().enumerate() {
                if id != 0 && !own.iter().any(|(known, _)| *known == u16::from(id)) {
                    own.push((u16::from(id), if at == 2 { format!("{} (hidden)", name(id)) } else { name(id) }));
                }
            }
            let mut shown = name(pokemon.ability());
            if !slots.contains(&pokemon.ability()) {
                shown += " (not of this species)";
            }
            let mut value = u16::from(pokemon.ability());
            if picker(ui, "save_ability", &shown, 260.0, &mut value, None, || {
                let mut groups = vec![Group { title: "Abilities of the species".to_string(), entries: own.clone() }];
                if !legal {
                    let others = (1..=lists.abilities.len() as u16).filter(|id| !own.iter().any(|(known, _)| known == id) && !lists.abilities[usize::from(*id) - 1].is_empty());
                    groups.push(Group { title: "Other abilities (not legal)".to_string(), entries: others.map(|id| (id, gen6_ui::picker::numbered(id, lists.abilities.len(), &lists.abilities[usize::from(id) - 1]))).collect() });
                }
                groups
            }) && value != 0 && value <= 255 {
                sets::give_ability(data, pokemon, value as u8);
            }
        });

        line!(ui, "Held item", pokemon, file, item, set_item, {
            let mut item = pokemon.item();
            if menus::item_menu(ui, "save_held", &mut item, 260.0, true) {
                pokemon.set_item(item);
            }
        });

        line!(ui, "Ball", pokemon, file, ball, set_ball, {
            // The same list as the held item, with only the balls: the other rows have no name, so the list hides them.
            let mut chosen = BALL_ITEMS.get(usize::from(pokemon.ball()).wrapping_sub(1)).copied().unwrap_or(0);
            if let Ok(mut list) = items.lock() {
                let ItemList { rows, icons, .. } = &mut *list;
                let mut balls = vec![item_menu::Row::default(); rows.len()];
                for (number, &item) in BALL_ITEMS.iter().enumerate().filter(|(_, &item)| item < rows.len()) {
                    balls[item] = item_menu::Row { name: BALLS[number].to_string(), ..rows[item].clone() };
                }
                if item_menu::item_menu(ui, "save_ball", &mut chosen, 260.0, &balls, &mut |ctx, n| icons.texture(ctx, n), false) {
                    if let Some(number) = BALL_ITEMS.iter().position(|&item| item == chosen) {
                        pokemon.set_ball(number as u8 + 1);
                    }
                }
            }
        });
    });
}

impl Pokemon {
    /// The name and the switch "a name of the player" go together.
    fn nickname_value(&self) -> (String, bool) {
        (self.nickname(), self.has_nickname())
    }

    fn set_nickname_value(&mut self, (name, given): (String, bool)) {
        self.set_nickname(&name);
        self.set_has_nickname(given);
    }
}

/// True when a species can learn a move in Gen 6. A species or a move that the data does not have is not refused.
fn learnable(species: u16, id: u16) -> bool {
    gen6_trainer::learns(usize::from(species), usize::from(id)) != Some(false)
}

/// The menu of a move, the list of the Moves page with all its details. With Legal on it shows only the moves of the species; with
/// Legal off it shows all of them, and a cross marks a move that the species does not learn. Gives true when the move changed.
fn move_choice(ui: &mut egui::Ui, id_salt: &str, species: u16, id: &mut u16, legal: bool) -> bool {
    let allowed = |m: u16| learnable(species, m);
    let changed = menus::move_menu_of(ui, id_salt, id, 220.0, if legal { Some(&allowed) } else { None });
    if !legal && *id != 0 && !learnable(species, *id) {
        ui.label(egui::RichText::new("✖").color(color::ROSE)).on_hover_text("The species does not learn this move in Gen 6.");
    }
    changed
}

fn moves(ui: &mut egui::Ui, data: &mut GameData, pokemon: &mut Pokemon, file: Option<&Pokemon>, legal: bool) {
    egui::Grid::new("save_moves").num_columns(4).spacing([8.0, 2.0]).show(ui, |ui| {
        ui.label(widget::hint("Move"));
        ui.label("");
        ui.label(widget::hint("PP left"));
        ui.label(widget::hint("PP Ups"));
        ui.end_row();
        for slot in 0..4 {
            let read = |p: &Pokemon| (p.move_id(slot), p.pp(slot), p.pp_ups(slot));
            let old = file.map(read);
            if name(ui, &format!("{}", slot + 1), old.is_some_and(|old| old != read(pokemon))) {
                if let Some((id, pp, ups)) = old {
                    pokemon.set_move_id(slot, id);
                    pokemon.set_pp(slot, pp);
                    pokemon.set_pp_ups(slot, ups);
                }
            }
            let mut id = pokemon.move_id(slot);
            ui.horizontal(|ui| {
                if move_choice(ui, &format!("save_move_{slot}"), pokemon.species(), &mut id, legal) {
                    pokemon.set_move_id(slot, id);
                    pokemon.set_pp_ups(slot, 0);
                    let points = data.move_points(id);
                    pokemon.set_pp(slot, points);
                }
                if id != 0 && widget::button(ui, "Remove") {
                    // The moves after it move up: the game does not leave a hole.
                    for at in slot..4 {
                        let next = (at + 1 < 4).then(|| (pokemon.move_id(at + 1), pokemon.pp(at + 1), pokemon.pp_ups(at + 1))).unwrap_or_default();
                        pokemon.set_move_id(at, next.0);
                        pokemon.set_pp(at, next.1);
                        pokemon.set_pp_ups(at, next.2);
                    }
                }
            });
            let most = data.full_points(pokemon.move_id(slot), pokemon.pp_ups(slot)).max(pokemon.pp(slot));
            let mut pp = pokemon.pp(slot);
            if widget::spin(ui, &mut pp, 0.0, f64::from(most)) {
                pokemon.set_pp(slot, pp);
            }
            let mut ups = pokemon.pp_ups(slot);
            let most_ups = f64::from(ups.max(3));
            if widget::spin(ui, &mut ups, 0.0, most_ups) && ups != pokemon.pp_ups(slot) {
                pokemon.set_pp_ups(slot, ups);
                let full = data.full_points(pokemon.move_id(slot), ups);
                pokemon.set_pp(slot, full);
            }
            ui.end_row();
        }
    });
}

fn statistics(ui: &mut egui::Ui, data: &mut GameData, pokemon: &mut Pokemon, file: Option<&Pokemon>, in_party: bool, legal: bool) {
    // A box does not keep the statistics: they are calculated for the page.
    let mut shown = *pokemon;
    data.calculate(&mut shown);
    let base = data.species(pokemon.species(), pokemon.form()).map_or([0u8; 6], |s| [s.base_hp, s.base_attack, s.base_defense, s.base_special_attack, s.base_special_defense, s.base_speed]);
    let nature = data.natures.natures.get(usize::from(pokemon.nature()));
    let change: Vec<i32> = (0..6usize).map(|stat| nature.and_then(|n| n.change.get(stat.wrapping_sub(1))).map_or(0, |&c| i32::from(c.signum()))).collect();
    let ev_most = if legal { MAX_EV } else { u8::MAX };
    egui::Grid::new("save_stats").num_columns(5).spacing([8.0, 2.0]).show(ui, |ui| {
        ui.label(widget::hint("Statistic"));
        ui.label(widget::hint("Base"));
        ui.label(widget::hint("Effort (EV)"));
        ui.label(widget::hint("Individual (IV)"));
        ui.label(widget::hint("Value"));
        ui.end_row();
        for (stat, stat_name) in STAT_NAMES.iter().enumerate() {
            let old = file.map(|f| (f.iv(stat), f.ev(stat)));
            // The nature raises one statistic (red) and lowers another (blue).
            let text = match change[stat] {
                1 => egui::RichText::new(format!("{stat_name} +")).color(color::ROSE).strong(),
                -1 => egui::RichText::new(format!("{stat_name} −")).color(color::ACCENT).strong(),
                _ => egui::RichText::new(*stat_name),
            };
            let changed = old.is_some_and(|old| old != (pokemon.iv(stat), pokemon.ev(stat)));
            ui.horizontal(|ui| {
                ui.label(text);
                if widget::reset_mark(ui, changed) {
                    if let Some((iv, ev)) = old {
                        pokemon.set_iv(stat, iv);
                        pokemon.set_ev(stat, ev);
                    }
                }
            });
            ui.label(egui::RichText::new(base[stat].to_string()).color(widget::stat_color(f32::from(base[stat]))));
            ui.horizontal(|ui| {
                let mut ev = pokemon.ev(stat);
                ui.spacing_mut().slider_width = 70.0;
                // A value that is over the rule stays possible to see and to lower.
                let most = ev_most.max(pokemon.ev(stat));
                ui.add(egui::Slider::new(&mut ev, 0..=most).show_value(false).trailing_fill(true));
                widget::spin(ui, &mut ev, 0.0, f64::from(most));
                if ev != pokemon.ev(stat) {
                    pokemon.set_ev(stat, ev);
                    if legal {
                        // The total follows the rule of the games: the last change gives back what is over.
                        let total = pokemon.ev_total();
                        if total > MAX_EV_TOTAL {
                            pokemon.set_ev(stat, (u32::from(ev).saturating_sub(total - MAX_EV_TOTAL)) as u8);
                        }
                    }
                }
            });
            let mut iv = pokemon.iv(stat);
            if widget::spin(ui, &mut iv, 0.0, 31.0) {
                pokemon.set_iv(stat, iv);
            }
            ui.label(egui::RichText::new(shown.stat(stat).to_string()).strong());
            ui.end_row();
        }
    });
    ui.horizontal(|ui| {
        let total = pokemon.ev_total();
        let text = format!("Total of the effort values: {total} / {MAX_EV_TOTAL}");
        if total > MAX_EV_TOTAL || (0..6).any(|stat| pokemon.ev(stat) > MAX_EV) {
            widget::badge(ui, &text, color::amber());
        } else {
            ui.label(widget::hint(&text));
        }
        ui.label(widget::hint(&format!("Base total {}", base.iter().map(|&v| u32::from(v)).sum::<u32>())));
    });
    ui.horizontal(|ui| {
        if widget::button(ui, "Best IVs") {
            (0..6).for_each(|stat| pokemon.set_iv(stat, 31));
        }
        if widget::button(ui, "No IVs") {
            (0..6).for_each(|stat| pokemon.set_iv(stat, 0));
        }
        if widget::button(ui, "No EVs") {
            (0..6).for_each(|stat| pokemon.set_ev(stat, 0));
        }
    });
    if in_party {
        ui.horizontal(|ui| {
            ui.label(widget::hint("HP now"));
            let mut hp = pokemon.hp();
            if widget::spin(ui, &mut hp, 0.0, f64::from(pokemon.stat(0).max(pokemon.hp()))) {
                pokemon.set_hp(hp);
            }
            ui.label(widget::hint(&format!("/ {}", pokemon.stat(0))));
            if pokemon.status() != 0 {
                widget::badge(ui, "Status condition", color::amber());
            }
            if widget::button(ui, "Heal") {
                heal(data, pokemon);
            }
        });
    }
}

/// The characters of a name typed in the text box of the game, when the save can keep it: at most
/// [`pokemon::NAME_LENGTH`] characters, without a color or another code.
fn name_of(typed: &str) -> Result<Option<String>, ()> {
    let units = gen6_core::text::text_to_chars(typed).map_err(|_| ())?;
    // A color of the plugin is one character: it is a code too.
    let is_color = |unit: u16| (0xDD01..=0xDD0E).contains(&unit) || (0xE800..=0xF7FF).contains(&unit);
    let plain = units.len() <= pokemon::NAME_LENGTH && units.iter().all(|&unit| unit >= 0x20 && !is_color(unit));
    Ok(plain.then(|| String::from_utf16_lossy(&units)))
}

/// The box of the nickname: the text box of the game, with its keyboard. Gives true when the name changed.
fn name_field(ui: &mut egui::Ui, pokemon: &mut Pokemon) -> bool {
    let key = ui.make_persistent_id("save_nickname_typed");
    let units: Vec<u16> = pokemon.nickname().encode_utf16().collect();
    let saved = gen6_core::text::chars_to_text(&units);
    // A mark that is not finished (`[char E0`) stays in the box until it is whole.
    let mut text = ui.data(|data| data.get_temp::<(String, String)>(key)).filter(|(of, _)| *of == saved).map_or_else(|| saved.clone(), |(_, typed)| typed);
    let response = game_text::edit_line(ui, "save_nickname", &mut text, 150.0);
    reachable(ui, &response);
    #[cfg(test)]
    ui.data_mut(|data| data.insert_temp(egui::Id::new("save_nickname_box"), response.id));
    if !response.changed() {
        return false;
    }
    match name_of(&text) {
        Ok(Some(name)) => {
            ui.data_mut(|data| data.remove::<(String, String)>(key));
            let changed = name != pokemon.nickname();
            pokemon.set_nickname(&name);
            changed
        }
        // Too long: the name stays as it was.
        Ok(None) => false,
        Err(()) => {
            ui.data_mut(|data| data.insert_temp(key, (saved, text)));
            false
        }
    }
}

/// Gives back the HP and the PP, and removes the status condition.
pub fn heal(data: &mut GameData, pokemon: &mut Pokemon) {
    pokemon.heal();
    for slot in 0..4 {
        let full = data.full_points(pokemon.move_id(slot), pokemon.pp_ups(slot));
        pokemon.set_pp(slot, full);
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn a_nickname_has_twelve_characters_and_no_code() {
        assert_eq!(name_of("Pika"), Ok(Some("Pika".to_string())));
        assert_eq!(name_of("Abcdefghijkl"), Ok(Some("Abcdefghijkl".to_string())));
        assert_eq!(name_of("Abcdefghijklm"), Ok(None));
        // A sign of the game counts as one character.
        assert_eq!(name_of("Pika[char E08E]"), Ok(Some("Pika\u{E08E}".to_string())));
        assert_eq!(name_of("[red]Pika"), Ok(None));
        assert_eq!(name_of("Pika[char"), Err(()));
    }

    #[test]
    fn a_day_gives_its_date() {
        assert_eq!(date_of(0), (0, 1, 1));
        assert_eq!(date_of(11_016), (0, 2, 29));
        assert_eq!(date_of(20_783), (26, 11, 26));
    }
}
