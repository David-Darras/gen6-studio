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

//! The Training Battles page: the stages, the bosses, the minions and the attacks of the Super Training battles.
//!
//! The page has one tab for each kind of record (see [`data`]). A record is a list of numbers, shown in cards. The numbers of the records are
//! the ones that the other records use, so they begin at 0: a stage names its bosses, a boss names its AI and its moves, a move names a missile
//! or a fire pattern. The records that changed go on the SD card, one file for each record. The plugin reads them when the game starts.

pub mod data;

use data::{Battles, Field, Kind, Show, Table};
use gen6_core::SdCard;
use gen6_ui::picker::{picker, Group};
use gen6_ui::text_lines::TextLines;
use gen6_ui::theme::color;
use gen6_ui::{egui, widget, Module, Session};

fn choice(ui: &mut egui::Ui, id: &str, value: &mut u16, names: &[(u16, &str)], width: f32) -> bool {
    let shown = gen6_ui::picker::numbered(*value, gen6_ui::picker::max_of(names.iter().map(|(v, _)| *v)), names.iter().find(|(v, _)| v == value).map_or("Unknown", |(_, n)| n));
    picker(ui, id, &shown, width, value, None, || vec![Group { title: String::new(), entries: names.iter().map(|(v, n)| (*v, gen6_ui::picker::numbered(v, gen6_ui::picker::max_of(names.iter().map(|(v, _)| *v)), n))).collect() }])
}

/// The page.
pub struct TrainingBattlePage {
    tables: Vec<Table>,
    tab: usize,
    selected: Vec<u16>,
    texts: TextLines,
    data: Option<Battles>,
    game: Option<Battles>,
    saved: Option<Battles>,
    loaded_for: Option<std::path::PathBuf>,
    history: gen6_ui::history::History<Option<Battles>>,
    history_key: u64,
    status: Option<(bool, String)>,
}

impl Default for TrainingBattlePage {
    fn default() -> Self {
        let tables = data::tables();
        TrainingBattlePage {
            selected: vec![0; tables.len()],
            tables,
            tab: 0,
            texts: TextLines::default(),
            data: None,
            game: None,
            saved: None,
            loaded_for: None,
            history: Default::default(),
            history_key: 0,
            status: None,
        }
    }
}

impl TrainingBattlePage {
    fn changed(&self) -> bool {
        self.data != self.saved
    }

    fn save(&mut self, sd: &SdCard) {
        let (Some(data), Some(game)) = (&self.data, &self.game) else { return };
        self.status = Some(match data.write(game, &self.tables, sd) {
            Ok(()) => {
                self.saved = self.data.clone();
                (true, "Saved. The game reads the Training Battles when it starts.".to_string())
            }
            Err(message) => (false, message),
        });
    }

    fn export(&mut self) {
        let Some(data) = &self.data else { return };
        let table = &self.tables[self.tab];
        let name = format!("training_battle_{}.csv", table.name.to_lowercase().replace(' ', "_"));
        if let Some(path) = gen6_ui::dialog::FileDialog::new().set_file_name(name).add_filter("CSV", &["csv"]).save_file() {
            self.status = Some(match gen6_core::csv_text::write_file(&path, data.text(self.tab, table)) {
                Ok(()) => (true, format!("Saved {}.", path.display())),
                Err(error) => (false, error.to_string()),
            });
        }
    }

    fn import(&mut self) {
        let Some(path) = gen6_ui::dialog::FileDialog::new().add_filter("CSV", &["csv"]).pick_file() else { return };
        let Some(data) = &mut self.data else { return };
        match gen6_core::csv_text::read_file(&path) {
            Ok(text) => {
                let read = data.read(self.tab, &self.tables[self.tab], &text);
                self.status = Some(if read > 0 { (true, format!("{read} lines were read.")) } else { (false, "This is not a CSV file of the table that is open.".to_string()) });
            }
            Err(error) => self.status = Some((false, error)),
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

    /// The name of a record in the list.
    fn label(&self, data: &Battles, t: usize, i: usize) -> String {
        let record = &data.records[t][i];
        match self.tables[t].archive {
            117 => gen6_ui::picker::numbered(i, data.records[t].len(), &format!("(level {})", self.tables[t].fields[0].get(record).unwrap_or(0.0))),
            118 | 119 => {
                let species = self.tables[t].fields[0].get(record).unwrap_or(65535.0) as usize;
                if species == 65535 { gen6_ui::picker::numbered(i, data.records[t].len(), "(no Pokémon)") } else { gen6_ui::picker::numbered(i, data.records[t].len(), &gen6_species::species_name(species)) }
            }
            _ => gen6_ui::picker::numbered(i, data.records[t].len(), ""),
        }
    }

    fn record_ui(&mut self, ui: &mut egui::Ui, sd: &SdCard) {
        let t = self.tab;
        let count = self.data.as_ref().map_or(0, |d| d.records[t].len());
        if count == 0 {
            return;
        }
        let number = usize::from(self.selected[t]).min(count - 1);
        let (Some(data), Some(game)) = (&self.data, &self.game) else { return };
        let entries: Vec<(u16, String)> = (0..count).map(|i| (i as u16, format!("{}{}", self.label(data, t, i), if data.records[t][i] != game.records[t][i] { "  *" } else { "" }))).collect();
        let shown = entries[number].1.clone();
        widget::card(ui, |ui| {
            ui.set_width(430.0);
            ui.label(widget::title("Record"));
            ui.horizontal(|ui| {
                picker(ui, "training_battle_record", &shown, 370.0, &mut self.selected[t], None, || vec![Group { title: String::new(), entries: entries.clone() }]);
                widget::help(ui, "The number of a record is the one that the other records use. A star marks a record that is not the one of the game.");
            });
        });
        let number = usize::from(self.selected[t]).min(count - 1);
        let (Some(data), Some(game)) = (&mut self.data, &self.game) else { return };
        let table = &self.tables[t];
        let was = &game.records[t][number];
        let record = &mut data.records[t][number];
        let length = record.len();
        let goods: Vec<(u16, String)> = (1..=26u16).map(|id| (id, self.texts.text(Some(sd), 2, 24, usize::from(id)).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("Goods {id}")))).collect();
        let form = table.fields.iter().find(|g| g.show == Show::Hidden && g.offset + g.kind.size() <= length);
        let mut groups: Vec<&str> = Vec::new();
        for f in &table.fields {
            if f.offset + f.kind.size() <= length && f.show != Show::Hidden && !groups.contains(&f.group.as_str()) {
                groups.push(&f.group);
            }
        }
        egui::ScrollArea::vertical().id_salt(("training_battle_scroll", t)).auto_shrink([false, false]).show(ui, |ui| {
            for group in groups {
                widget::card(ui, |ui| {
                    ui.set_width(430.0);
                    ui.label(widget::title(group));
                    egui::Grid::new(("training_battle_group", t, group)).num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                        for (n, f) in table.fields.iter().enumerate().filter(|(_, f)| f.group == group && f.offset + f.kind.size() <= length && f.show != Show::Hidden) {
                            field_ui(ui, t, n, f, record, was, form, &goods);
                            ui.end_row();
                        }
                    });
                });
            }
        });
    }
}

fn field_ui(ui: &mut egui::Ui, t: usize, n: usize, f: &Field, record: &mut [u8], was: &[u8], form: Option<&Field>, goods: &[(u16, String)]) {
    let now = f.get(record).unwrap_or(0.0);
    let different = f.get(was).map_or(false, |w| w != now)
        || (f.show == Show::Species && form.map_or(false, |g| g.get(was) != g.get(record)));
    ui.horizontal(|ui| {
        let back = widget::field_name(ui, &f.name, different).1;
        if !f.note.is_empty() {
            widget::help(ui, f.note);
        }
        if back {
            if let Some(w) = f.get(was) {
                f.set(record, w);
            }
            if let (Some(g), true) = (form, f.show == Show::Species) {
                if let Some(w) = g.get(was) {
                    g.set(record, w);
                }
            }
        }
    });
    ui.horizontal(|ui| {
        let mut is_none = f.none && now == f.none_value();
        if f.none && widget::checkbox(ui, &mut is_none, if f.name.starts_with("If ") { "Never" } else { "None" }).changed() {
            f.set(record, if is_none { f.none_value() } else { 0.0 });
        }
        if is_none {
            return;
        }
        let now = f.get(record).unwrap_or(0.0);
        if f.show == Show::Species {
            let mut pair = (now as usize, form.and_then(|g| g.get(record)).unwrap_or(0.0) as usize);
            if gen6_species::menus::pokemon_menu(ui, &format!("training_battle_species_{t}_{n}"), &mut pair, 220.0, None, None) {
                f.set(record, pair.0 as f64);
                if let Some(g) = form {
                    g.set(record, pair.1 as f64);
                }
            }
        } else if f.show == Show::Item {
            let mut item = now as u16;
            if gen6_species::menus::item_menu(ui, &format!("training_battle_item_{t}_{n}"), &mut item, 220.0, false) {
                f.set(record, f64::from(item));
            }
        } else if f.show == Show::Goods {
            let mut id = now as u16;
            let shown = goods.iter().find(|(v, _)| *v == id).map_or_else(|| gen6_ui::picker::numbered(id, gen6_ui::picker::max_of(goods.iter().map(|(v, _)| *v)), "Unknown"), |(_, name)| gen6_ui::picker::numbered(id, gen6_ui::picker::max_of(goods.iter().map(|(v, _)| *v)), name));
            if picker(ui, &format!("training_battle_goods_{t}_{n}"), &shown, 220.0, &mut id, None, || vec![Group { title: String::new(), entries: goods.iter().map(|(v, name)| (*v, gen6_ui::picker::numbered(v, gen6_ui::picker::max_of(goods.iter().map(|(v, _)| *v)), name))).collect() }]) {
                f.set(record, f64::from(id));
            }
        } else if !f.choices.is_empty() {
            let mut v = now as u16;
            if choice(ui, &format!("training_battle_choice_{t}_{n}"), &mut v, f.choices, 220.0) {
                f.set(record, f64::from(v));
            }
        } else if f.kind == Kind::F32 {
            let mut v = now as f32;
            if widget::spin(ui, &mut v, -1.0e6, 1.0e6) {
                f.set(record, f64::from(v));
            }
        } else {
            let (low, high) = f.kind.range();
            let mut v = now as i64;
            if widget::spin(ui, &mut v, low, high) {
                f.set(record, v as f64);
            }
        }
    });
}

impl Module for TrainingBattlePage {
    fn title(&self) -> &str {
        "Training Battles"
    }

    fn icon(&self) -> &str {
        "🥊"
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
        self.history.clear();
        true
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        ui.heading("Training Battles");
        let (Some(sd), Some(dump)) = (session.sd.clone(), session.dump.clone()) else {
            widget::missing_card(ui, "Choose the SD card and the dump on the Home page to change the Training Battles.");
            return;
        };
        if self.loaded_for.as_deref() != Some(sd.root().as_path()) {
            self.loaded_for = Some(sd.root().to_path_buf());
            match Battles::from_dump(&dump, &self.tables) {
                Ok(game) => {
                    self.data = Some(game.from_card(&self.tables, &sd));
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
        let names: Vec<&str> = self.tables.iter().map(|t| t.name).collect();
        widget::tabs(ui, "training_battle_tabs", &names, &mut self.tab);
        ui.add_space(6.0);
        self.record_ui(ui, &sd);
        self.history.track(ui, self.history_key, &mut self.data);
    }
}
