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

//! The Battle Maison page: the Trainers and the Pokémon sets of the Battle Maison.
//!
//! The Battle Maison has a Normal rank and a Super rank. Each rank has Trainers, and each Trainer has a list of Pokémon sets: at each battle
//! the game draws the Pokémon of the Trainer from that list. A Pokémon set is a Pokémon with its moves, its item, its nature and its EVs, at
//! level 50. The Inverse Battles have their own list of sets. See [`data`] for the files.
//!
//! The page has two tabs: the Trainers (their class, their name and their list of sets) and the Pokémon sets. The files that changed go on
//! the SD card, one file for each Trainer or set (see [`data::Maison::write`]). The plugin reads them when the game starts.

mod data;

use data::{Maison, Set, MOST_SETS, NAME_FILES, SETS};
use sango_core::SdCard;
use sango_ui::picker::{picker, Group};
use sango_ui::text_lines::TextLines;
use sango_ui::theme::color;
use sango_ui::{egui, widget, Module, Session};

const ENGLISH: usize = 2;
const RANKS: [&str; 2] = ["Normal", "Super"];
const POOLS: [&str; 3] = ["Normal", "Super", "Inverse"];
const STATS: [&str; 6] = ["HP", "Attack", "Defense", "Speed", "Sp. Atk", "Sp. Def"];

fn species_label(species: u16, form: u16) -> String {
    let name = sango_species::species_name(species as usize);
    if form == 0 { name } else { format!("{name} (form {form})") }
}

fn item_label(item: u16) -> String {
    if item == 0 { "No item".to_string() } else { (item as usize).checked_sub(1).and_then(|at| sango_species::ITEM_NAMES.get(at)).map_or_else(|| format!("Item {item}"), |n| n.to_string()) }
}

/// A short text for a set: its number, its Pokémon and its item.
fn set_label(number: usize, set: &Set) -> String {
    format!("#{:03} {} @ {}", number + 1, species_label(set.species, set.form), item_label(set.item))
}

fn choice(ui: &mut egui::Ui, id: &str, value: &mut u16, names: &[String], width: f32) -> bool {
    let shown = sango_ui::picker::numbered(*value, names.len(), names.get(*value as usize).map_or("Unknown", String::as_str));
    picker(ui, id, &shown, width, value, None, || vec![Group { title: String::new(), entries: names.iter().enumerate().map(|(at, name)| (at as u16, sango_ui::picker::numbered(at, names.len(), name))).collect() }])
}

/// The page.
pub struct MaisonPage {
    /// 0 for the Trainers, 1 for the Pokémon sets.
    tab: usize,
    /// The rank of the Trainers (Normal, Super) and the list of the sets (Normal, Super, Inverse) that are open.
    rank: usize,
    pool: usize,
    selected_trainer: [u16; 2],
    selected_set: [u16; 3],
    /// The set that the picker "Add" has.
    to_add: u16,
    data: Option<Maison>,
    game: Option<Maison>,
    saved: Option<Maison>,
    texts: TextLines,
    /// The names of the classes in English, from the class 0.
    classes: Vec<String>,
    nature_names: Vec<String>,
    loaded_for: Option<std::path::PathBuf>,
    history: sango_ui::history::History<Option<Maison>>,
    history_key: u64,
    status: Option<(bool, String)>,
}

impl Default for MaisonPage {
    fn default() -> Self {
        MaisonPage {
            tab: 0,
            rank: 0,
            pool: 0,
            selected_trainer: [0; 2],
            selected_set: [0; 3],
            to_add: 0,
            data: None,
            game: None,
            saved: None,
            texts: TextLines::default(),
            classes: Vec::new(),
            nature_names: sango_core::natures::GAME_NATURE_NAMES[0].iter().map(|n| n.to_string()).collect(),
            loaded_for: None,
            history: Default::default(),
            history_key: 0,
            status: None,
        }
    }
}

impl MaisonPage {
    fn changed(&self) -> bool {
        self.data != self.saved || self.texts.changed()
    }

    fn save(&mut self, sd: &SdCard) {
        let (Some(data), Some(game)) = (&self.data, &self.game) else { return };
        let result = data.write(game, sd).and_then(|()| self.texts.save(sd));
        self.status = Some(match result {
            Ok(()) => {
                self.saved = self.data.clone();
                (true, "Saved. The game reads the Battle Maison when it starts.".to_string())
            }
            Err(message) => (false, message),
        });
    }

    fn export(&mut self) {
        let Some(data) = &self.data else { return };
        let (name, text) = if self.tab == 0 {
            (format!("maison_trainers_{}.csv", RANKS[self.rank].to_lowercase()), data.trainers_text(self.rank))
        } else {
            (format!("maison_sets_{}.csv", POOLS[self.pool].to_lowercase()), data.sets_text(self.pool))
        };
        if let Some(path) = sango_ui::dialog::FileDialog::new().set_file_name(name).add_filter("CSV", &["csv"]).save_file() {
            self.status = Some(match std::fs::write(&path, text) {
                Ok(()) => (true, format!("Saved {}.", path.display())),
                Err(error) => (false, error.to_string()),
            });
        }
    }

    fn import(&mut self) {
        let Some(path) = sango_ui::dialog::FileDialog::new().add_filter("CSV", &["csv"]).pick_file() else { return };
        let (tab, rank, pool) = (self.tab, self.rank, self.pool);
        let Some(data) = &mut self.data else { return };
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let read = if tab == 0 { data.read_trainers(rank, &text) } else { data.read_sets(pool, &text) };
                self.status = Some((read > 0, format!("{read} lines were read.")));
            }
            Err(error) => self.status = Some((false, error.to_string())),
        }
    }

    fn bar(&mut self, ui: &mut egui::Ui) {
        widget::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let different = self.data != self.game;
                let clicks = widget::action_bar(ui, widget::ActionBar { export: Some(true), import: Some(true), reset: Some(different), ..Default::default() });
                self.history.buttons(ui, true);
                if clicks.export {
                    self.export();
                }
                if clicks.import {
                    self.import();
                }
                if clicks.reset {
                    self.data = self.game.clone();
                    self.status = Some((true, "The data of the game are back.".to_string()));
                }
                if self.changed() {
                    widget::badge(ui, "Not saved", color::amber());
                } else if different {
                    widget::badge(ui, "From the SD card", color::TEAL);
                } else {
                    widget::badge(ui, "Data of the game", color::GREEN);
                }
                if let Some((ok, message)) = &self.status {
                    ui.label(egui::RichText::new(message).color(if *ok { color::GREEN } else { color::ROSE }));
                }
            });
        });
    }

    fn class_name(&self, class: u16) -> String {
        self.classes.get(class as usize).filter(|n| !n.is_empty()).cloned().unwrap_or_else(|| format!("Class {class}"))
    }

    fn trainers_ui(&mut self, ui: &mut egui::Ui, sd: &SdCard) {
        let rank = self.rank;
        let file = NAME_FILES[rank];
        let count = self.data.as_ref().map_or(0, |d| d.trainers[rank].len());
        if count == 0 {
            return;
        }
        let number = usize::from(self.selected_trainer[rank]).min(count - 1);
        let names: Vec<String> = (0..count).map(|i| self.texts.text(Some(sd), ENGLISH, file, i).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("Trainer {}", i + 1))).collect();
        let (Some(data), Some(game)) = (&self.data, &self.game) else { return };
        let entries: Vec<(u16, String)> = (0..count)
            .map(|i| {
                let star = if data.trainers[rank][i] != game.trainers[rank][i] { "  *" } else { "" };
                (i as u16, sango_ui::picker::numbered(i + 1, count, &format!("{} - {}{star}", names[i], self.class_name(data.trainers[rank][i].class))))
            })
            .collect();
        let shown = entries[number].1.clone();
        widget::card(ui, |ui| {
            ui.set_width(430.0);
            ui.label(widget::title("Trainer"));
            ui.horizontal(|ui| {
                picker(ui, "maison_trainer_menu", &shown, 370.0, &mut self.selected_trainer[rank], None, || vec![Group { title: String::new(), entries: entries.clone() }]);
                widget::help(ui, "Choose a Trainer of the Battle Maison. A star marks one that is not the one of the game.");
            });
        });
        let number = usize::from(self.selected_trainer[rank]).min(count - 1);
        let class_names: Vec<String> = (0..sango_core::trainer::class_count() as u16).map(|c| self.class_name(c)).collect();
        let (Some(data), Some(game)) = (&mut self.data, &self.game) else { return };
        let was = game.trainers[rank][number].clone();
        let trainer = &mut data.trainers[rank][number];
        widget::card(ui, |ui| {
            ui.set_width(430.0);
            ui.label(widget::title("Class and name"));
            egui::Grid::new("maison_trainer_fields").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                if ui
                    .horizontal(|ui| {
                        let back = widget::field_name(ui, "Class", trainer.class != was.class).1;
                        widget::help(ui, "The class of the Trainer (Ace Trainer, Hiker...). It gives the model of the Trainer in the room, the title before the name and the look in battle.");
                        back
                    })
                    .inner
                {
                    trainer.class = was.class;
                }
                choice(ui, "maison_class", &mut trainer.class, &class_names, 260.0);
                ui.end_row();
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(widget::hint("Name"));
                sango_ui::language::menu(ui, "maison_text_language", &mut self.texts.language, None);
            });
            self.texts.edit(ui, Some(sd), file, number, 1);
        });
        let pool = rank;
        let all: Vec<(u16, String)> = data.sets[pool].iter().enumerate().map(|(i, s)| (i as u16, set_label(i, s))).collect();
        widget::card(ui, |ui| {
            ui.set_width(430.0);
            ui.horizontal(|ui| {
                ui.label(widget::title(&format!("Pokémon sets ({})", trainer.sets.len())));
                widget::help(ui, "At each battle the game draws the Pokémon of the Trainer from this list. Add the same set once only.");
            });
            ui.horizontal(|ui| {
                let shown = all.get(usize::from(self.to_add)).map_or_else(|| "Choose a set".to_string(), |(_, label)| label.clone());
                picker(ui, "maison_add_set", &shown, 300.0, &mut self.to_add, None, || vec![Group { title: String::new(), entries: all.clone() }]);
                let can = !trainer.sets.contains(&self.to_add) && trainer.sets.len() < MOST_SETS;
                ui.add_enabled_ui(can, |ui| {
                    if widget::button(ui, "Add") {
                        trainer.sets.push(self.to_add);
                    }
                });
            });
            let mut remove = None;
            egui::ScrollArea::vertical().id_salt("maison_trainer_sets").max_height(240.0).show(ui, |ui| {
                for (at, set) in trainer.sets.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if widget::button(ui, "✕") {
                            remove = Some(at);
                        }
                        ui.label(all.get(usize::from(*set)).map_or_else(|| format!("Set {}", set + 1), |(_, label)| label.clone()));
                    });
                }
            });
            if let Some(at) = remove {
                trainer.sets.remove(at);
            }
            if trainer.sets.is_empty() {
                ui.label(egui::RichText::new("A Trainer without a set cannot battle.").color(color::ROSE));
            }
        });
    }

    fn sets_ui(&mut self, ui: &mut egui::Ui) {
        let pool = self.pool;
        let (Some(data), Some(game)) = (&mut self.data, &self.game) else { return };
        let number = usize::from(self.selected_set[pool]).min(SETS - 1);
        let entries: Vec<(u16, String)> = data.sets[pool].iter().enumerate().map(|(i, s)| (i as u16, format!("{}{}", set_label(i, s), if *s != game.sets[pool][i] { "  *" } else { "" }))).collect();
        let shown = entries[number].1.clone();
        widget::card(ui, |ui| {
            ui.set_width(430.0);
            ui.label(widget::title("Pokémon set"));
            ui.horizontal(|ui| {
                picker(ui, "maison_set_menu", &shown, 370.0, &mut self.selected_set[pool], None, || vec![Group { title: String::new(), entries: entries.clone() }]);
                widget::help(ui, "Choose a set, with the search field. A star marks one that is not the one of the game.");
            });
        });
        let number = usize::from(self.selected_set[pool]).min(SETS - 1);
        let was = game.sets[pool][number];
        let set = &mut data.sets[pool][number];
        let natures = &self.nature_names;
        widget::card(ui, |ui| {
            ui.set_width(430.0);
            ui.label(widget::title("Pokémon"));
            egui::Grid::new("maison_set_fields").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                let row = |ui: &mut egui::Ui, name: &str, note: &str, same: bool| -> bool {
                    ui.horizontal(|ui| {
                        let back = widget::field_name(ui, name, !same).1;
                        widget::help(ui, note);
                        back
                    })
                    .inner
                };
                if row(ui, "Pokémon", "The Pokémon of the set. The game puts it at level 50.", set.species == was.species && set.form == was.form) {
                    set.species = was.species;
                    set.form = was.form;
                }
                let mut value = (set.species as usize, set.form as usize);
                if sango_species::menus::pokemon_menu(ui, "maison_species", &mut value, 260.0, None, None) {
                    set.species = value.0.min(65535) as u16;
                    set.form = value.1.min(65535) as u16;
                }
                ui.end_row();
                if row(ui, "Item", "The item that the Pokémon holds. The game does not give the same item twice in one team.", set.item == was.item) {
                    set.item = was.item;
                }
                sango_species::menus::item_menu(ui, "maison_item", &mut set.item, 260.0, true);
                ui.end_row();
                if row(ui, "Nature", "The nature of the Pokémon.", set.nature == was.nature) {
                    set.nature = was.nature;
                }
                let mut nature = u16::from(set.nature);
                if choice(ui, "maison_nature", &mut nature, natures, 260.0) {
                    set.nature = nature as u8;
                }
                ui.end_row();
                for slot in 0..4 {
                    if row(ui, &format!("Move {}", slot + 1), "One of the four moves of the Pokémon.", set.moves[slot] == was.moves[slot]) {
                        set.moves[slot] = was.moves[slot];
                    }
                    sango_species::menus::move_menu(ui, &format!("maison_move_{slot}"), &mut set.moves[slot], 260.0);
                    ui.end_row();
                }
            });
        });
        widget::card(ui, |ui| {
            ui.set_width(430.0);
            ui.horizontal(|ui| {
                ui.label(widget::title("EVs"));
                widget::help(ui, "The game gives 510 EVs, shared between the stats that are ticked (255 at most to each one). The Pokémon are at level 50.");
            });
            ui.horizontal_wrapped(|ui| {
                for (bit, name) in STATS.iter().enumerate() {
                    let mut on = set.evs & (1 << bit) != 0;
                    if widget::checkbox(ui, &mut on, name).changed() {
                        set.evs = if on { set.evs | (1 << bit) } else { set.evs & !(1 << bit) };
                    }
                }
            });
            let ticked = (0..6).filter(|b| set.evs & (1 << b) != 0).count();
            ui.label(widget::hint(&if ticked == 0 { "No EV.".to_string() } else { format!("{} EVs for each ticked stat.", (510 / ticked).min(255)) }));
            if set.evs != was.evs {
                ui.label(widget::hint("Not the same as in the game."));
            }
        });
    }
}

impl Module for MaisonPage {
    fn title(&self) -> &str {
        "Battle Maison"
    }

    fn icon(&self) -> &str {
        "🏰"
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
        self.data = self.saved.clone();
        self.texts.reload();
        self.history.clear();
        true
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        ui.heading("Battle Maison");
        let (Some(sd), Some(dump)) = (session.sd.clone(), session.dump.clone()) else {
            widget::missing_card(ui, "Choose the SD card and the dump on the Home page to change the Battle Maison.");
            return;
        };
        if self.loaded_for.as_deref() != Some(sd.root().as_path()) {
            self.loaded_for = Some(sd.root().to_path_buf());
            match Maison::from_dump(&dump) {
                Ok(game) => {
                    self.data = Some(Maison::from_card(&game, &sd));
                    self.saved = self.data.clone();
                    self.game = Some(game);
                    self.status = None;
                }
                Err(message) => {
                    self.data = None;
                    self.game = None;
                    self.saved = None;
                    self.status = Some((false, message));
                }
            }
            self.texts.open(&dump);
            self.classes = (0..sango_core::trainer::class_count()).map(|c| self.texts.text(Some(&sd), ENGLISH, sango_core::trainer::CLASS_NAMES, c).unwrap_or_default()).collect();
            self.history.clear();
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            sd.root().hash(&mut hasher);
            self.history_key = hasher.finish();
        }
        if self.data.is_none() {
            if let Some((_, message)) = &self.status {
                ui.label(egui::RichText::new(message).color(color::ROSE));
            }
            return;
        }
        self.bar(ui);
        ui.add_space(6.0);
        widget::tabs(ui, "maison_tabs", &["Trainers", "Pokémon sets"], &mut self.tab);
        ui.add_space(4.0);
        if self.tab == 0 {
            widget::tabs(ui, "maison_ranks", &RANKS, &mut self.rank);
        } else {
            widget::tabs(ui, "maison_pools", &POOLS, &mut self.pool);
        }
        ui.add_space(6.0);
        if self.tab == 0 {
            self.trainers_ui(ui, &sd);
        } else {
            self.sets_ui(ui);
        }
        self.history.track(ui, self.history_key, &mut self.data);
    }
}
