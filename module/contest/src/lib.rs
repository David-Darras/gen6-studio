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

//! The Contests page: the contestants of the computer, the contest moves, the appeals and the gifts of the fans.
//!
//! The page has one tab for each kind of record (see [`data`]). A record is a list of numbers, shown in cards. The files that changed go on the
//! SD card, in `contest/`. The plugin reads them when the game starts.

pub mod data;

use data::{Contests, Field, Show, Table, CONTEST_TYPES, RANKS};
use gen6_core::SdCard;
use gen6_ui::picker::{picker, Group};
use gen6_ui::text_lines::TextLines;
use gen6_ui::theme::color;
use gen6_ui::{egui, widget, Module, Session};

/// The language of the names that the page shows.
const ENGLISH: usize = 2;
/// The file of the texts that tell what an appeal does, one line for each appeal.
const APPEAL_TEXTS: usize = 13;
/// The width of a column of cards.
const CARD_WIDTH: f32 = 350.0;

fn choice(ui: &mut egui::Ui, id: &str, value: &mut u16, names: &[(u16, &str)], width: f32) -> bool {
    let shown = gen6_ui::picker::numbered(*value, gen6_ui::picker::max_of(names.iter().map(|(v, _)| *v)), names.iter().find(|(v, _)| v == value).map_or("Unknown", |(_, n)| n));
    picker(ui, id, &shown, width, value, None, || vec![Group { title: String::new(), entries: names.iter().map(|(v, n)| (*v, gen6_ui::picker::numbered(*v, gen6_ui::picker::max_of(names.iter().map(|(v, _)| *v)), n))).collect() }])
}

/// The words that an appeal shows to the player: the first line of its text, cut short.
fn short(text: &str) -> String {
    let line = text.split(['\n', '[']).next().unwrap_or("").trim();
    let line: String = line.chars().take(46).collect();
    line
}

/// The names that the pickers need.
#[derive(Default)]
struct Names {
    appeals: Vec<(u16, String)>,
    classes: Vec<(u16, String)>,
}

/// The page.
pub struct ContestPage {
    tables: Vec<Table>,
    tab: usize,
    selected: Vec<u16>,
    texts: TextLines,
    names: Names,
    data: Option<Contests>,
    game: Option<Contests>,
    saved: Option<Contests>,
    loaded_for: Option<std::path::PathBuf>,
    history: gen6_ui::history::History<Option<Contests>>,
    history_key: u64,
    status: Option<(bool, String)>,
}

impl Default for ContestPage {
    fn default() -> Self {
        let tables = data::tables();
        ContestPage {
            selected: vec![0; tables.len()],
            tables,
            tab: 0,
            texts: TextLines::default(),
            names: Names::default(),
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

impl ContestPage {
    fn changed(&self) -> bool {
        self.data != self.saved
    }

    fn save(&mut self, sd: &SdCard) {
        let (Some(data), Some(game)) = (&self.data, &self.game) else { return };
        self.status = Some(match data.write(game, &self.tables, sd) {
            Ok(()) => {
                self.saved = self.data.clone();
                (true, "Saved. The game reads the Contests when it starts.".to_string())
            }
            Err(message) => (false, message),
        });
    }

    fn export(&mut self) {
        let Some(data) = &self.data else { return };
        let table = &self.tables[self.tab];
        let name = format!("contest_{}.csv", table.name.to_lowercase().replace(' ', "_"));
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
    fn label(&self, data: &Contests, t: usize, i: usize) -> String {
        let record = &data.records[t][i];
        let table = &self.tables[t];
        match table.file {
            3 => {
                let species = table.fields[0].get(record).unwrap_or(0.0) as usize;
                let rank = RANKS.get(table.fields[11].get(record).unwrap_or(0.0) as usize).copied().unwrap_or("?");
                let kinds = table.fields[12].get(record).unwrap_or(0.0) as u32;
                let kinds: Vec<&str> = CONTEST_TYPES.iter().enumerate().filter(|(bit, _)| kinds >> bit & 1 == 1).map(|(_, name)| *name).collect();
                gen6_ui::picker::numbered(i, data.records[t].len(), &format!("{}  ({rank}, {})", gen6_species::species_name(species), if kinds.is_empty() { "no contest".to_string() } else { kinds.join(" ") }))
            }
            0 => {
                let number = i + 1;
                gen6_ui::picker::numbered(number, data.records[t].len(), &gen6_species::MOVE_NAMES.get(i).map_or_else(|| format!("Move {number}"), |name| name.to_string()))
            }
            1 => gen6_ui::picker::numbered(i, data.records[t].len(), self.names.appeals.get(i).map_or("", |(_, name)| name.as_str())),
            4 => {
                let item = table.fields[0].get(record).unwrap_or(0.0) as usize;
                gen6_ui::picker::numbered(i, data.records[t].len(), &item.checked_sub(1).and_then(|at| gen6_species::ITEM_NAMES.get(at)).map_or_else(|| format!("Item {item}"), |name| name.to_string()))
            }
            _ => gen6_ui::picker::numbered(i, data.records[t].len(), ""),
        }
    }

    fn record_ui(&mut self, ui: &mut egui::Ui) {
        let t = self.tab;
        let count = self.data.as_ref().map_or(0, |d| d.records[t].len());
        if count == 0 {
            return;
        }
        let number = usize::from(self.selected[t]).min(count - 1);
        let (Some(data), Some(game)) = (&self.data, &self.game) else { return };
        let entries: Vec<(u16, String)> = (0..count).map(|i| (i as u16, format!("{}{}", self.label(data, t, i), if data.records[t][i] != game.records[t][i] { "  *" } else { "" }))).collect();
        let shown = entries[number].1.clone();
        let help = if self.tables[t].file == 0 { "The number of a move is the one of the game. A star marks a record that is not the one of the game." } else { "A star marks a record that is not the one of the game." };
        let mut selected = self.selected[t];
        let is_move = self.tables[t].file == 0;
        let (Some(data), Some(game)) = (&mut self.data, &self.game) else { return };
        let table = &self.tables[t];
        let was = &game.records[t][number];
        let record = &mut data.records[t][number];
        let mut groups: Vec<&str> = Vec::new();
        for f in &table.fields {
            if f.show != Show::Hidden && !groups.contains(&f.group.as_str()) {
                groups.push(&f.group);
            }
        }
        // The cards go in three columns, each new card in the shortest column, so that the whole record is in the window.
        const COLUMNS: usize = 3;
        let mut weight = [3usize, 0, 0];
        let mut columns: Vec<Vec<&str>> = vec![Vec::new(); COLUMNS];
        for group in groups {
            let rows: usize = table.fields.iter().filter(|f| f.group == group && f.show != Show::Hidden).map(|f| if f.show == Show::Bits { f.bits.len().div_ceil(3) } else { 1 }).sum();
            let at = (0..COLUMNS).min_by_key(|c| weight[*c]).unwrap_or(0);
            weight[at] += rows + 1;
            columns[at].push(group);
        }
        let names = &self.names;
        ui.horizontal_top(|ui| {
            for (c, column) in columns.iter().enumerate() {
                ui.vertical(|ui| {
                    ui.set_width(CARD_WIDTH);
                    if c == 0 {
                        widget::card(ui, |ui| {
                            ui.set_width(CARD_WIDTH - 24.0);
                            ui.label(widget::title("Record"));
                            ui.horizontal(|ui| {
                                if is_move {
                                    // The same list as the page Moves: the number, the name, the type and the numbers of the move.
                                    let mut id = selected + 1;
                                    if gen6_species::menus::move_menu(ui, "contest_record_move", &mut id, CARD_WIDTH - 70.0) {
                                        selected = id.clamp(1, count as u16) - 1;
                                    }
                                } else {
                                    picker(ui, "contest_record", &shown, CARD_WIDTH - 70.0, &mut selected, None, || vec![Group { title: String::new(), entries: entries.clone() }]);
                                }
                                widget::help(ui, help);
                            });
                        });
                    }
                    for group in column {
                        widget::card(ui, |ui| {
                            ui.set_width(CARD_WIDTH - 24.0);
                            ui.label(widget::title(group));
                            egui::Grid::new(("contest_group", t, *group)).num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                                for (n, f) in table.fields.iter().enumerate().filter(|(_, f)| f.group == *group && f.show != Show::Hidden) {
                                    field_ui(ui, t, n, f, record, was, names);
                                    ui.end_row();
                                }
                            });
                        });
                    }
                });
            }
        });
        self.selected[t] = selected;
    }
}

fn field_ui(ui: &mut egui::Ui, t: usize, n: usize, f: &Field, record: &mut [u8], was: &[u8], names: &Names) {
    let now = f.get(record).unwrap_or(0.0);
    let different = f.get(was).map_or(false, |w| w != now);
    ui.horizontal(|ui| {
        let back = widget::field_name(ui, &f.name, different).1;
        if !f.note.is_empty() {
            widget::help(ui, f.note);
        }
        if back {
            if let Some(w) = f.get(was) {
                f.set(record, w);
            }
        }
    });
    let body = |ui: &mut egui::Ui| match f.show {
        Show::Species => {
            let mut pair = (now as usize, 0usize);
            if gen6_species::menus::pokemon_menu(ui, &format!("contest_species_{t}_{n}"), &mut pair, 180.0, None, None) {
                f.set(record, pair.0 as f64);
            }
        }
        Show::Item => {
            let mut item = now as u16;
            if gen6_species::menus::item_menu(ui, &format!("contest_item_{t}_{n}"), &mut item, 180.0, false) {
                f.set(record, f64::from(item));
            }
        }
        Show::Move => {
            let mut id = now as u16;
            if gen6_species::menus::move_menu(ui, &format!("contest_move_{t}_{n}"), &mut id, 180.0) {
                f.set(record, f64::from(id));
            }
        }
        Show::Appeal | Show::Class => {
            let list = if f.show == Show::Appeal { &names.appeals } else { &names.classes };
            let mut id = now as u16;
            let shown = list.iter().find(|(v, _)| *v == id).map_or_else(|| gen6_ui::picker::numbered(id, gen6_ui::picker::max_of(list.iter().map(|(v, _)| *v)), "Unknown"), |(v, name)| gen6_ui::picker::numbered(v, gen6_ui::picker::max_of(list.iter().map(|(v, _)| *v)), name));
            if picker(ui, &format!("contest_list_{t}_{n}"), &shown, 180.0, &mut id, None, || vec![Group { title: String::new(), entries: list.iter().map(|(v, name)| (*v, gen6_ui::picker::numbered(v, gen6_ui::picker::max_of(list.iter().map(|(v, _)| *v)), name))).collect() }]) {
                f.set(record, f64::from(id));
            }
        }
        Show::Bits => {
            let mut bits = now as u32;
            // Rows of three boxes: a wrapped line has no height that the next row can count on.
            ui.vertical(|ui| {
                for (row, names) in f.bits.chunks(3).enumerate() {
                    ui.horizontal(|ui| {
                        for (k, name) in names.iter().enumerate() {
                            let bit = row * 3 + k;
                            let mut on = bits >> bit & 1 == 1;
                            if widget::checkbox(ui, &mut on, name).changed() {
                                bits = if on { bits | 1 << bit } else { bits & !(1 << bit) };
                            }
                        }
                    });
                }
            });
            if f64::from(bits) != now {
                f.set(record, f64::from(bits));
            }
        }
        _ if !f.choices.is_empty() => {
            let mut v = now as u16;
            if choice(ui, &format!("contest_choice_{t}_{n}"), &mut v, f.choices, 180.0) {
                f.set(record, f64::from(v));
            }
        }
        _ => {
            let (low, high) = f.kind.range();
            let mut v = now as i64;
            if widget::spin(ui, &mut v, low, high) {
                f.set(record, v as f64);
            }
        }
    };
    // Rows of boxes need a vertical cell: a horizontal one is as high as one row, and the next row of the grid would overlap them.
    if f.show == Show::Bits {
        ui.vertical(body);
    } else {
        ui.horizontal(body);
    }
}

impl Module for ContestPage {
    fn in_game(&self) -> bool {
        !gen6_core::game::Game::current().is_x_y()
    }

    fn title(&self) -> &str {
        "Contests"
    }

    fn icon(&self) -> &str {
        "🎀"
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
        ui.heading("Contests");
        let (Some(sd), Some(dump)) = (session.sd.clone(), session.dump.clone()) else {
            widget::missing_card(ui, "Choose the SD card and the dump on the Home page to change the Contests.");
            return;
        };
        if self.loaded_for.as_deref() != Some(sd.root().as_path()) {
            self.loaded_for = Some(sd.root().to_path_buf());
            match Contests::from_dump(&dump, &self.tables) {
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
            self.names.appeals = (0..36u16).map(|i| (i, self.texts.text(Some(&sd), ENGLISH, APPEAL_TEXTS, usize::from(i)).map(|text| short(&text)).filter(|name| !name.is_empty()).unwrap_or_else(|| format!("Appeal {i}")))).collect();
            self.names.classes = (0..gen6_core::trainer::class_count() as u16).map(|c| (c, self.texts.text(Some(&sd), ENGLISH, gen6_core::trainer::CLASS_NAMES, usize::from(c)).filter(|name| !name.is_empty()).unwrap_or_else(|| format!("Class {c}")))).collect();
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
        widget::tabs(ui, "contest_tabs", &names, &mut self.tab);
        ui.add_space(6.0);
        self.record_ui(ui);
        self.history.track(ui, self.history_key, &mut self.data);
    }
}
