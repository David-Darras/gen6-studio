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

//! The Static Pokémon page: the Pokémon that the game gives or puts in front of the player, without a wild table.
//!
//! The game has three tables of them:
//!
//! - **Starters**: the three Pokémon of the starter choice. They are the first three gift Pokémon.
//! - **Gift Pokémon**: the Pokémon that a character gives (the starters of the other regions, the fossils, the Eggs, Latios and Latias...).
//! - **Static encounters**: the Pokémon that stand in the world or in the story (the Poochyena of the first battle, the legendary Pokémon,
//!   Kecleon, Voltorb...).
//!
//! A table that the page changed has a file on the SD card: `static/encounters.csv` and `static/gifts.csv`. A line has the number of an entry
//! and its values; an entry without a line is the one of the game. The plugin reads the files when the game starts.

mod lists;
mod vanilla;
mod vanilla_x_y;

use gen6_core::SdCard;
use gen6_ui::picker::{picker, Group};
use gen6_ui::theme::color;
use gen6_ui::{egui, widget, Module, Session};

/// The number of static encounters and of gift Pokémon of Omega Ruby and Alpha Sapphire.
pub const ENCOUNTER_COUNT: usize = 59;
pub const GIFT_COUNT: usize = 37;
/// The same numbers for X and Y.
pub const ENCOUNTER_COUNT_X_Y: usize = 13;
pub const GIFT_COUNT_X_Y: usize = 19;

fn is_x_y() -> bool {
    gen6_core::game::Game::current().is_x_y()
}

/// The number of static encounters of the game that is open.
pub fn encounter_count() -> usize {
    if is_x_y() {
        ENCOUNTER_COUNT_X_Y
    } else {
        ENCOUNTER_COUNT
    }
}

/// The number of gift Pokémon of the game that is open.
pub fn gift_count() -> usize {
    if is_x_y() {
        GIFT_COUNT_X_Y
    } else {
        GIFT_COUNT
    }
}

/// The static encounters, the names of the encounters and the gifts as the game that is open has them.
fn game_encounters() -> &'static [Encounter] {
    if is_x_y() {
        &vanilla_x_y::ENCOUNTERS
    } else {
        &vanilla::ENCOUNTERS
    }
}

fn game_encounter_names() -> &'static [&'static str] {
    if is_x_y() {
        &vanilla_x_y::ENCOUNTER_NAMES
    } else {
        &vanilla::ENCOUNTER_NAMES
    }
}

fn game_gifts() -> &'static [Gift] {
    if is_x_y() {
        &vanilla_x_y::GIFTS
    } else {
        &vanilla::GIFTS
    }
}

/// The paths of the files of the SD card.
pub const ENCOUNTER_PATH: &str = "static/encounters.csv";
pub const GIFT_PATH: &str = "static/gifts.csv";

/// The first gifts are the starters of the choice.
const STARTERS: usize = 3;

/// A static encounter: a row of the table of the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Encounter {
    pub species: u16,
    pub form: u8,
    pub level: u8,
    /// The held item, or 65535 for none.
    pub item: u16,
    /// 0 random, 1 always shiny, 2 never shiny.
    pub shiny: u8,
    /// 0 random, 1 male, 2 female.
    pub gender: u8,
    /// 0 random, 1 first ability, 2 second ability, 3 hidden ability.
    pub ability: u8,
    /// How the game runs the encounter, from 0 to 5 (see [`KINDS`]).
    pub kind: u8,
    pub background: u8,
    pub ground: u8,
    pub animation: u8,
}

/// A gift Pokémon: a row of the table of the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gift {
    pub species: u16,
    pub form: u8,
    pub level: u8,
    /// 0 random, 1 always shiny, 2 never shiny.
    pub shiny: u8,
    /// -1 random, else the slot of the ability: 0, 1 or 2 (the hidden one).
    pub ability: i8,
    /// -1 random, else the number of the nature.
    pub nature: i8,
    /// The held item, or -1 for none.
    pub item: i32,
    /// 0 random, 1 male, 2 female.
    pub gender: u8,
    /// The place where the Egg was received, or 65535 when the gift is not an Egg.
    pub egg_place: u16,
    /// A move that the Pokémon knows, or 0.
    pub move_id: u16,
    /// The six IVs, or -1 for a random one.
    pub iv: [i8; 6],
    pub contest: [u8; 6],
}

pub const NOT_AN_EGG: u16 = 65535;

/// The kinds of static encounter.
pub const KINDS: [&str; 6] = [
    "Wild battle",
    "Pokémon on the map",
    "Legendary, one battle",
    "Legendary, can come back",
    "Rescue of the professor",
    "Legendary, cannot be lost",
];
const SHINY: [&str; 3] = ["Random", "Always shiny", "Never shiny"];
const GENDER: [&str; 3] = ["Random", "Male", "Female"];
const ABILITY: [&str; 4] = ["Random", "First ability", "Second ability", "Hidden ability"];

/// Both tables.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tables {
    pub encounters: Vec<Encounter>,
    pub gifts: Vec<Gift>,
}

impl Tables {
    /// The tables of the game.
    pub fn game() -> Tables {
        Tables { encounters: game_encounters().to_vec(), gifts: game_gifts().to_vec() }
    }
}

/// The text of the table: all the lines for an export, or only the ones that are not of the game.
fn encounter_text(entries: &[Encounter], all: bool) -> String {
    let mut text = String::from("# number,species,form,level,item,shiny,gender,ability,kind,background,ground,animation\n");
    for (at, (now, game)) in entries.iter().zip(game_encounters().iter()).enumerate() {
        if all || now != game {
            text.push_str(&format!("{at},{},{},{},{},{},{},{},{},{},{},{}\n", now.species, now.form, now.level, now.item, now.shiny, now.gender, now.ability, now.kind, now.background, now.ground, now.animation));
        }
    }
    text
}

/// The text of the table: all the lines for an export, or only the ones that are not of the game.
fn gift_text(entries: &[Gift], all: bool) -> String {
    let mut text = String::from("# number,species,form,level,shiny,ability,nature,item,gender,egg_place,move,iv x6,contest x6\n");
    for (at, (now, game)) in entries.iter().zip(game_gifts().iter()).enumerate() {
        if all || now != game {
            let iv: Vec<String> = now.iv.iter().map(i8::to_string).collect();
            let contest: Vec<String> = now.contest.iter().map(u8::to_string).collect();
            text.push_str(&format!("{at},{},{},{},{},{},{},{},{},{},{},{},{}\n", now.species, now.form, now.level, now.shiny, now.ability, now.nature, now.item, now.gender, now.egg_place, now.move_id, iv.join(","), contest.join(",")));
        }
    }
    text
}

/// The numbers of the lines of a file, without the comments and the lines that are not numbers.
fn numbers(text: &str) -> Vec<Vec<i64>> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|line| line.split(',').map(|word| word.trim().parse::<i64>().ok()).collect::<Option<Vec<i64>>>())
        .collect()
}

/// Puts the lines of a file over the encounters of `entries`. A line with a wrong number of values or a value out of range is skipped.
/// Gives how many lines are good.
pub fn read_encounters(text: &str, entries: &mut [Encounter]) -> usize {
    let mut count = 0;
    for line in numbers(text) {
        let [at, species, form, level, item, shiny, gender, ability, kind, background, ground, animation] = line[..] else { continue };
        let fits = |value: i64, last: i64| (0..=last).contains(&value);
        if !(fits(at, encounter_count() as i64 - 1) && fits(species, 65535) && fits(form, 255) && fits(level, 100) && fits(item, 65535) && fits(shiny, 2) && fits(gender, 2) && fits(ability, 3) && fits(kind, 5) && fits(background, 255) && fits(ground, 255) && fits(animation, 255)) {
            continue;
        }
        entries[at as usize] = Encounter { species: species as u16, form: form as u8, level: level as u8, item: item as u16, shiny: shiny as u8, gender: gender as u8, ability: ability as u8, kind: kind as u8, background: background as u8, ground: ground as u8, animation: animation as u8 };
        count += 1;
    }
    count
}

/// Puts the lines of a file over the gifts of `entries`.
pub fn read_gifts(text: &str, entries: &mut [Gift]) -> usize {
    let mut count = 0;
    for line in numbers(text) {
        if line.len() != 23 {
            continue;
        }
        let fits = |value: i64, first: i64, last: i64| (first..=last).contains(&value);
        let ok = fits(line[0], 0, gift_count() as i64 - 1)
            && fits(line[1], 0, 65535)
            && fits(line[2], 0, 255)
            && fits(line[3], 0, 100)
            && fits(line[4], 0, 2)
            && fits(line[5], -1, 2)
            && fits(line[6], -1, 24)
            && fits(line[7], -1, i32::MAX as i64)
            && fits(line[8], 0, 2)
            && fits(line[9], 0, 65535)
            && fits(line[10], 0, 65535)
            && line[11..17].iter().all(|&value| fits(value, -1, 31))
            && line[17..23].iter().all(|&value| fits(value, 0, 255));
        if !ok {
            continue;
        }
        let mut iv = [0i8; 6];
        let mut contest = [0u8; 6];
        for k in 0..6 {
            iv[k] = line[11 + k] as i8;
            contest[k] = line[17 + k] as u8;
        }
        entries[line[0] as usize] = Gift { species: line[1] as u16, form: line[2] as u8, level: line[3] as u8, shiny: line[4] as u8, ability: line[5] as i8, nature: line[6] as i8, item: line[7] as i32, gender: line[8] as u8, egg_place: line[9] as u16, move_id: line[10] as u16, iv, contest };
        count += 1;
    }
    count
}

/// The tables as the SD card has them.
pub fn load(sd: Option<&SdCard>) -> Tables {
    let mut tables = Tables::game();
    if let Some(sd) = sd {
        if let Some(bytes) = sd.read(ENCOUNTER_PATH) {
            read_encounters(&String::from_utf8_lossy(&bytes), &mut tables.encounters);
        }
        if let Some(bytes) = sd.read(GIFT_PATH) {
            read_gifts(&String::from_utf8_lossy(&bytes), &mut tables.gifts);
        }
    }
    tables
}

/// Writes the tables. A table that is the one of the game removes its file.
pub fn save(sd: &SdCard, tables: &Tables) -> Result<(), String> {
    let game = Tables::game();
    let put = |path: &str, text: Option<String>| -> Result<(), String> {
        match text {
            Some(text) => sd.write(path, text.as_bytes()).map(|_| ())?,
            None => {
                sd.remove(path)?;
            }
        }
        sd.mark_changed(path)
    };
    put(ENCOUNTER_PATH, (tables.encounters != game.encounters).then(|| encounter_text(&tables.encounters, false)))?;
    put(GIFT_PATH, (tables.gifts != game.gifts).then(|| gift_text(&tables.gifts, false)))
}

/// The key of a gift in the menu: the static encounters come first.
fn gift_key(at: usize) -> u16 {
    (encounter_count() + at) as u16
}

fn species_name(species: u16) -> String {
    gen6_species::species_name(species as usize)
}

fn label(key: usize, tables: &Tables) -> String {
    if key < encounter_count() {
        format!("{} - {}", game_encounter_names()[key], species_name(tables.encounters[key].species))
    } else {
        let at = (key - encounter_count()).min(gift_count() - 1);
        if at < STARTERS {
            format!("Starter {} - {}", at + 1, species_name(tables.gifts[at].species))
        } else {
            format!("Gift {} - {}", at + 1 - STARTERS, species_name(tables.gifts[at].species))
        }
    }
}

/// A menu of named choices: a number that is not in the list shows as "Unknown".
fn choice(ui: &mut egui::Ui, id: &str, value: &mut u16, names: &[&str], width: f32) -> bool {
    let shown = gen6_ui::picker::numbered(*value, names.len(), names.get(*value as usize).copied().unwrap_or("Unknown"));
    picker(ui, id, &shown, width, value, None, || vec![Group { title: String::new(), entries: names.iter().enumerate().map(|(at, name)| (at as u16, gen6_ui::picker::numbered(at, names.len(), name))).collect() }])
}

/// The Static Pokémon page.
pub struct FixedPage {
    tables: Tables,
    saved: Tables,
    /// The entry that is open: a number of the encounters, then the gifts.
    selected: u16,
    loaded_for: Option<std::path::PathBuf>,
    /// True when the tables are the ones of X and Y.
    x_y: bool,
    history: gen6_ui::history::History<Tables>,
    history_key: u64,
    status: Option<(bool, String)>,
}

impl Default for FixedPage {
    fn default() -> Self {
        FixedPage { tables: Tables::game(), saved: Tables::game(), selected: gift_key(0), loaded_for: None, x_y: is_x_y(), history: Default::default(), history_key: 0, status: None }
    }
}

impl FixedPage {
    fn changed(&self) -> bool {
        self.tables != self.saved
    }

    /// True when the open entry is not the one of the game.
    fn entry_differs(&self) -> bool {
        let key = self.selected as usize;
        if key < encounter_count() {
            self.tables.encounters[key] != game_encounters()[key]
        } else {
            let at = (key - encounter_count()).min(gift_count() - 1);
            self.tables.gifts[at] != game_gifts()[at]
        }
    }

    fn save(&mut self, sd: &SdCard) {
        self.status = Some(match save(sd, &self.tables) {
            Ok(()) => {
                self.saved = self.tables.clone();
                (true, "Saved. A game that runs reads the tables when it loads a map.".to_string())
            }
            Err(message) => (false, message),
        });
    }

    fn export(&mut self) {
        let key = self.selected as usize;
        let (name, text) = if key < encounter_count() { ("static_encounters.csv", encounter_text(&self.tables.encounters, true)) } else { ("static_gifts.csv", gift_text(&self.tables.gifts, true)) };
        if let Some(path) = gen6_ui::dialog::FileDialog::new().set_file_name(name).add_filter("CSV", &["csv"]).save_file() {
            self.status = Some(match gen6_core::csv_text::write_file(&path, text) {
                Ok(()) => (true, format!("Saved {}.", path.display())),
                Err(error) => (false, error.to_string()),
            });
        }
    }

    fn import(&mut self) {
        let Some(path) = gen6_ui::dialog::FileDialog::new().add_filter("CSV", &["csv"]).pick_file() else { return };
        // The lines that have 12 numbers are encounters, the ones that have 23 are gifts.
        let read = gen6_core::csv_text::read_file(&path).map(|text| read_encounters(&text, &mut self.tables.encounters) + read_gifts(&text, &mut self.tables.gifts));
        self.status = Some(match read {
            Ok(0) => (false, "The file has no line of a static encounter or of a gift.".to_string()),
            Ok(count) => (true, format!("{count} lines were read.")),
            Err(error) => (false, error),
        });
    }

    fn bar(&mut self, ui: &mut egui::Ui) {
        widget::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let different = self.tables != Tables::game();
                let clicks = widget::action_bar(ui, widget::ActionBar { export: Some(true), import: Some(true), reset: Some(self.entry_differs()), ..Default::default() });
                self.history.buttons(ui, true);
                if clicks.reset {
                    let key = self.selected as usize;
                    if key < encounter_count() {
                        self.tables.encounters[key] = game_encounters()[key];
                    } else {
                        let at = (key - encounter_count()).min(gift_count() - 1);
                        self.tables.gifts[at] = game_gifts()[at];
                    }
                    self.status = Some((true, "The entry of the game is back.".to_string()));
                }
                if clicks.export {
                    self.export();
                }
                if clicks.import {
                    self.import();
                }
                if self.changed() {
                    widget::badge(ui, "Not saved", color::amber());
                } else if different {
                    widget::badge(ui, "From the SD card", color::TEAL);
                } else {
                    widget::badge(ui, "Tables of the game", color::GREEN);
                }
                if let Some((ok, message)) = &self.status {
                    ui.label(egui::RichText::new(message).color(if *ok { color::GREEN } else { color::ROSE }));
                }
            });
        });
    }

    fn picker_card(&mut self, ui: &mut egui::Ui) {
        let game = Tables::game();
        let tables = self.tables.clone();
        let star = |key: usize| {
            let different = if key < encounter_count() { tables.encounters[key] != game.encounters[key] } else { tables.gifts[key - encounter_count()] != game.gifts[key - encounter_count()] };
            if different {
                "  *"
            } else {
                ""
            }
        };
        let shown = format!("{}{}", label(self.selected as usize, &tables), star((self.selected as usize).min(encounter_count() + gift_count() - 1)));
        widget::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(widget::title("Pokémon"));
                picker(ui, "fixed_menu", &shown, 380.0, &mut self.selected, None, || {
                    let entry = |key: usize| (key as u16, format!("{}{}", label(key, &tables), star(key)));
                    vec![
                        Group { title: "Starters".to_string(), entries: (0..STARTERS).map(|at| entry(encounter_count() + at)).collect() },
                        Group { title: "Gift Pokémon".to_string(), entries: (STARTERS..gift_count()).map(|at| entry(encounter_count() + at)).collect() },
                        Group { title: "Static encounters".to_string(), entries: (0..encounter_count()).map(entry).collect() },
                    ]
                });
                widget::help(ui, "Choose a Pokémon that the game gives or shows. A star marks one that is not the one of the game.");
            });
        });
    }

    fn encounter_card(&mut self, ui: &mut egui::Ui, at: usize) {
        let game = game_encounters()[at];
        let entry = &mut self.tables.encounters[at];
        widget::card(ui, |ui| {
            ui.label(widget::title(game_encounter_names()[at]));
            egui::Grid::new("fixed_encounter").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("Pokémon");
                let mut value = (entry.species as usize, entry.form as usize);
                if gen6_species::menus::pokemon_menu(ui, "fixed_species", &mut value, 260.0, None, None) {
                    entry.species = value.0.min(65535) as u16;
                    entry.form = value.1.min(255) as u8;
                }
                ui.end_row();
                ui.label("Level");
                widget::spin(ui, &mut entry.level, 1.0, 100.0);
                ui.end_row();
                ui.label("Held item");
                let mut item = if entry.item == 65535 { 0 } else { entry.item };
                if gen6_species::menus::item_menu(ui, "fixed_item", &mut item, 260.0, true) {
                    entry.item = if item == 0 { 65535 } else { item };
                }
                ui.end_row();
                ui.label("Shiny");
                let mut shiny = entry.shiny as u16;
                if choice(ui, "fixed_shiny", &mut shiny, &SHINY, 260.0) {
                    entry.shiny = shiny as u8;
                }
                ui.end_row();
                ui.label("Gender");
                let mut gender = entry.gender as u16;
                if choice(ui, "fixed_gender", &mut gender, &GENDER, 260.0) {
                    entry.gender = gender as u8;
                }
                ui.end_row();
                ui.label("Ability");
                let mut ability = entry.ability as u16;
                if choice(ui, "fixed_ability", &mut ability, &ABILITY, 260.0) {
                    entry.ability = ability as u8;
                }
                ui.end_row();
                ui.label("Kind");
                let mut kind = entry.kind as u16;
                if choice(ui, "fixed_kind", &mut kind, &KINDS, 260.0) {
                    entry.kind = kind as u8;
                }
                ui.end_row();
                ui.label("Battle background");
                let mut background = entry.background as u16;
                if choice(ui, "fixed_background", &mut background, &lists::BACKGROUNDS, 260.0) {
                    entry.background = background as u8;
                }
                ui.end_row();
                ui.label("Battle ground");
                let mut ground = entry.ground as u16;
                if choice(ui, "fixed_ground", &mut ground, &lists::GROUNDS, 260.0) {
                    entry.ground = ground as u8;
                }
                ui.end_row();
                ui.label("Entrance animation");
                let mut animation = entry.animation as u16;
                if choice(ui, "fixed_animation", &mut animation, &lists::ANIMATIONS, 260.0) {
                    entry.animation = animation as u8;
                }
                ui.end_row();
            });
            if *entry != game {
                ui.label(widget::hint(&format!("The game: {} at level {}.", species_name(game.species), game.level)));
            }
        });
    }

    fn gift_card(&mut self, ui: &mut egui::Ui, at: usize) {
        let game = game_gifts()[at];
        let x_y = is_x_y();
        let mut natures: Vec<&str> = vec!["Random"];
        natures.extend(gen6_core::natures::GAME_NATURE_NAMES[0].iter().copied());
        let entry = &mut self.tables.gifts[at];
        widget::card(ui, |ui| {
            ui.label(widget::title(&if at < STARTERS { format!("Starter {}", at + 1) } else { format!("Gift {}", at + 1 - STARTERS) }));
            egui::Grid::new("fixed_gift").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("Pokémon");
                let mut value = (entry.species as usize, entry.form as usize);
                if gen6_species::menus::pokemon_menu(ui, "fixed_species", &mut value, 260.0, None, None) {
                    entry.species = value.0.min(65535) as u16;
                    entry.form = value.1.min(255) as u8;
                }
                ui.end_row();
                ui.label("Level");
                widget::spin(ui, &mut entry.level, 1.0, 100.0);
                ui.end_row();
                if !x_y {
                    ui.label("Egg");
                    ui.horizontal(|ui| {
                        let mut egg = entry.egg_place != NOT_AN_EGG;
                        if widget::checkbox(ui, &mut egg, "The Pokémon is an Egg").changed() {
                            entry.egg_place = if egg { 60004 } else { NOT_AN_EGG };
                        }
                    });
                    ui.end_row();
                }
                ui.label("Held item");
                let mut item = if entry.item < 0 { 0 } else { entry.item.min(65535) as u16 };
                if gen6_species::menus::item_menu(ui, "fixed_item", &mut item, 260.0, true) {
                    entry.item = if item == 0 { -1 } else { item as i32 };
                }
                ui.end_row();
                if !x_y {
                    ui.label("Move");
                    gen6_species::menus::move_menu(ui, "fixed_move", &mut entry.move_id, 260.0);
                    ui.end_row();
                }
                ui.label("Shiny");
                let mut shiny = entry.shiny as u16;
                if choice(ui, "fixed_shiny", &mut shiny, &SHINY, 260.0) {
                    entry.shiny = shiny as u8;
                }
                ui.end_row();
                ui.label("Gender");
                let mut gender = entry.gender as u16;
                if choice(ui, "fixed_gender", &mut gender, &GENDER, 260.0) {
                    entry.gender = gender as u8;
                }
                ui.end_row();
                ui.label("Ability");
                let mut ability = (entry.ability + 1).max(0) as u16;
                if choice(ui, "fixed_ability", &mut ability, &ABILITY, 260.0) {
                    entry.ability = ability as i8 - 1;
                }
                ui.end_row();
                ui.label("Nature");
                let mut nature = (entry.nature + 1).max(0) as u16;
                if choice(ui, "fixed_nature", &mut nature, &natures, 260.0) {
                    entry.nature = nature as i8 - 1;
                }
                ui.end_row();
            });
            ui.add_space(6.0);
            ui.label(widget::title(if x_y { "IVs" } else { "IVs and contest stats" }));
            egui::Grid::new("fixed_stats").num_columns(4).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("");
                ui.label(widget::hint("IV"));
                ui.label("");
                if !x_y {
                    ui.label(widget::hint("Contest"));
                }
                ui.end_row();
                for (k, name) in ["HP", "Attack", "Defense", "Speed", "Sp. Atk", "Sp. Def"].into_iter().enumerate() {
                    ui.label(name);
                    ui.horizontal(|ui| {
                        let mut random = entry.iv[k] < 0;
                        if widget::checkbox(ui, &mut random, "Random").changed() {
                            entry.iv[k] = if random { -1 } else { 31 };
                        }
                        if !random {
                            widget::spin(ui, &mut entry.iv[k], 0.0, 31.0);
                        }
                    });
                    ui.label("");
                    if !x_y {
                        widget::spin(ui, &mut entry.contest[k], 0.0, 255.0);
                    }
                    ui.end_row();
                }
            });
            if *entry != game {
                ui.label(widget::hint(&format!("The game: {} at level {}.", species_name(game.species), game.level)));
            }
        });
    }
}

impl Module for FixedPage {
    fn title(&self) -> &str {
        "Static Pokémon"
    }

    fn icon(&self) -> &str {
        "🎁"
    }

    fn unsaved(&self) -> bool {
        self.changed()
    }

    fn save_changes(&mut self, _ctx: &egui::Context, session: &mut Session) {
        if let Some(sd) = session.sd.clone() {
            self.save(&sd);
        }
    }

    fn discard_changes(&mut self) -> bool {
        self.tables = self.saved.clone();
        self.history.clear();
        true
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        ui.heading("Static Pokémon");
        let Some(sd) = session.sd.clone() else {
            widget::missing_card(ui, "Choose the SD card on the Home page to change the static Pokémon.");
            return;
        };
        gen6_species_base::live::refresh(session);
        if self.x_y != is_x_y() {
            self.x_y = is_x_y();
            self.loaded_for = None;
            self.selected = gift_key(0);
        }
        if self.loaded_for.as_deref() != Some(sd.root().as_path()) {
            self.loaded_for = Some(sd.root().to_path_buf());
            self.tables = load(Some(&sd));
            self.saved = self.tables.clone();
            self.history.clear();
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            sd.root().hash(&mut hasher);
            self.history_key = hasher.finish();
        }
        self.bar(ui);
        ui.add_space(6.0);
        self.picker_card(ui);
        ui.add_space(6.0);
        egui::ScrollArea::vertical().id_salt("fixed_scroll").auto_shrink([false, false]).show(ui, |ui| {
            let key = self.selected as usize;
            if key < encounter_count() {
                self.encounter_card(ui, key);
            } else {
                self.gift_card(ui, (key - encounter_count()).min(gift_count() - 1));
            }
        });
        self.history.track(ui, self.history_key, &mut self.tables);
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn card(name: &str) -> SdCard {
        let folder = std::env::temp_dir().join(format!("gen6_fixed_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        SdCard::open(folder.to_str().unwrap()).unwrap()
    }

    #[test]
    fn the_game_tables_are_the_known_ones() {
        let game = Tables::game();
        assert_eq!((game.encounters.len(), game.gifts.len()), (encounter_count(), gift_count()));
        // The first static encounter is the Poochyena of the rescue, the first three gifts are the starters of Hoenn.
        assert_eq!((game.encounters[0].species, game.encounters[0].level, game.encounters[0].kind), (261, 3, 4));
        assert_eq!(game.gifts[..3].iter().map(|gift| gift.species).collect::<Vec<_>>(), vec![252, 255, 258]);
        assert_eq!(game_encounter_names()[26], "Kyogre");
        assert_eq!(game.encounters[26].species, 382);
    }

    #[test]
    fn the_tables_are_written_and_read_again() {
        let sd = card("round");
        assert_eq!(load(Some(&sd)), Tables::game(), "no file: the tables of the game");
        let mut tables = Tables::game();
        tables.encounters[0].species = 263;
        tables.encounters[0].level = 5;
        tables.gifts[1].species = 25;
        tables.gifts[1].iv = [31, 31, -1, -1, 0, 0];
        tables.gifts[1].item = 50;
        save(&sd, &tables).unwrap();
        assert!(sd.read(ENCOUNTER_PATH).is_some() && sd.read(GIFT_PATH).is_some());
        assert_eq!(load(Some(&sd)), tables);
        // Only the entries that changed have a line.
        let text = String::from_utf8(sd.read(GIFT_PATH).unwrap()).unwrap();
        assert_eq!(text.lines().filter(|line| !line.starts_with('#')).count(), 1);
        // A table of the game removes its file.
        save(&sd, &Tables::game()).unwrap();
        assert!(sd.read(ENCOUNTER_PATH).is_none() && sd.read(GIFT_PATH).is_none());
    }

    #[test]
    fn an_export_gives_all_the_lines_back() {
        let mut tables = Tables::game();
        tables.encounters[0].species = 263;
        tables.gifts[1].iv = [31, 31, -1, -1, 0, 0];
        // Over tables with other changes: the file wins for each line.
        let mut other = Tables::game();
        other.encounters[4].level = 99;
        other.gifts[2].item = 50;
        assert_eq!(read_encounters(&encounter_text(&tables.encounters, true), &mut other.encounters), encounter_count());
        assert_eq!(read_gifts(&gift_text(&tables.gifts, true), &mut other.gifts), gift_count());
        assert_eq!(other, tables);
        assert_eq!(read_encounters("name,power\n1,2\n", &mut other.encounters), 0, "a file of another page");
    }

    #[test]
    fn a_bad_line_is_skipped() {
        let mut encounters = Tables::game().encounters;
        read_encounters("# note\n0,999999,0,5,65535,0,0,0,4,1,1,1\n99,1,0,5,65535,0,0,0,0,0,0,0\nx\n1,25,0,50,65535,1,0,0,0,61,61,18\n", &mut encounters);
        assert_eq!(encounters[0], game_encounters()[0], "a species out of range");
        assert_eq!(encounters[1].species, 25);
        assert_eq!(encounters[1].shiny, 1);
    }

    #[test]
    fn a_frame_draws_and_the_keys_undo_a_change() {
        let sd = card("frame");
        let mut session = Session { sd: Some(sd), ..Session::default() };
        let mut page = FixedPage::default();
        let ctx = egui::Context::default();
        let frame = |page: &mut FixedPage, session: &mut Session, input: egui::RawInput| {
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, session));
            });
        };
        for selected in [gift_key(0), gift_key(10), 0, 26, 58] {
            page.selected = selected;
            frame(&mut page, &mut session, egui::RawInput::default());
        }
        page.selected = gift_key(1);
        frame(&mut page, &mut session, egui::RawInput::default());
        page.tables.gifts[1].level = 9;
        frame(&mut page, &mut session, egui::RawInput::default());
        frame(&mut page, &mut session, gen6_ui::history::test_keys(egui::Key::Z));
        assert_eq!(page.tables.gifts[1].level, game_gifts()[1].level, "Ctrl+Z gives the level back");
    }
}

#[cfg(test)]
mod animation_names {
    use super::lists::ANIMATIONS;

    #[test]
    fn the_tables_of_x_and_y_are_the_ones_of_the_game() {
        assert_eq!((crate::vanilla_x_y::ENCOUNTERS.len(), crate::vanilla_x_y::ENCOUNTER_NAMES.len(), crate::vanilla_x_y::GIFTS.len()), (crate::ENCOUNTER_COUNT_X_Y, crate::ENCOUNTER_COUNT_X_Y, crate::GIFT_COUNT_X_Y));
        // The starters of Kalos: Chespin, Fennekin, Froakie.
        assert_eq!(crate::vanilla_x_y::GIFTS[..3].iter().map(|gift| gift.species).collect::<Vec<_>>(), vec![650, 653, 656]);
        assert_eq!(crate::vanilla_x_y::ENCOUNTER_NAMES[6], "Articuno");
        assert!(crate::vanilla_x_y::GIFTS.iter().all(|gift| gift.egg_place == crate::NOT_AN_EGG && gift.move_id == 0));
    }

    #[test]
    fn the_animation_numbers_name_the_right_entry() {
        for (number, name) in [(0, "Wild Generic"), (27, "Kyogre"), (30, "Regirock"), (33, "Regigigas"), (34, "Deoxys"), (35, "Trainer Normal 2d"), (36, "Trainer Normal 3d"), (64, "Champion")] {
            assert_eq!(ANIMATIONS[number], name, "animation {number}");
        }
    }
}
