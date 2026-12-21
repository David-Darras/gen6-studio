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

//! The move editor.
//!
//! The page edits the data of one move (a resource of the file 0 of the archive 189) and its texts in the eight
//! languages. The files that the user changes go on the SD card, in the folders `move/data` and `text`: the romfs is
//! never changed. Every field has a note: what it means, how the game reads it (from the code of the game), and a page of
//! Bulbapedia when one fits. A field that no code reads shows only the word "unused".

mod csv;
mod custom;
pub mod data;
mod picker;
mod rules;
mod texts;
mod tools;

use data::{count, Def, Group, Kind, MoveData, DEFS, UNUSED};
use sango_core::{Bundle, Dump, Garc};
use sango_species_base::battle_icons;
use sango_ui::theme::color;
use sango_ui::{egui, widget, Module, Session};
use std::path::PathBuf;
use sango_species::SpeciesTable;

/// The narrowest and the widest column of cards, in points.
const COLUMN_MIN: f32 = 300.0;
const COLUMN_MAX: f32 = 430.0;
/// The room between two cards.
const GAP: f32 = 8.0;
/// The room of the names of the settings in a column, with the room around the card.
const NAMES_WIDTH: f32 = 142.0;

/// The moves of the romfs, to show examples in the notes.
struct Index {
    /// The data of each move (the move 0 is empty).
    moves: Vec<Option<MoveData>>,
    /// The English name of each move.
    names: Vec<String>,
}

impl Index {
    /// The names of some moves that have the same value in a field, not counting the move that is open.
    fn examples(&self, def: &Def, value: i32, current: usize) -> (Vec<&str>, usize) {
        let same: Vec<usize> = (1..=count()).filter(|&n| n != current && self.moves.get(n).and_then(|m| m.as_ref()).is_some_and(|m| def.get(&m.bytes) == value)).collect();
        let shown = same.iter().take(4).map(|&n| self.names.get(n).map_or("", |s| s.as_str())).collect();
        (shown, same.len().saturating_sub(4))
    }
}

/// The room of the card of the Pokémon that learn the move.
const LEARNERS_WIDTH: f32 = SpeciesTable::ICONS_WIDTH + 30.0;

pub struct Move {
    /// The dump that the archive comes from.
    root: Option<PathBuf>,
    /// The resources of the archive: one for each move.
    bundle: Option<Bundle>,
    id: usize,
    /// The data of the move.
    data: Option<MoveData>,
    /// The data as it was loaded or saved: to know what changed.
    baseline: Option<MoveData>,
    /// True when the data came from the SD card.
    from_sd: bool,
    /// The move that `data` is for.
    loaded: Option<usize>,
    /// The move that the user chose while the open one had changes that were not saved: the window asks first.
    pending_open: Option<usize>,
    /// What happened at the last click: true for a success.
    status: Option<(bool, String)>,
    /// The names of the moves in the list, as the user has them.
    list_names: Option<Vec<String>>,
    /// The entries that are not the same as in the game, found again from time to time.
    modified: sango_core::modified::Cache,
    /// The rows of the romfs for the list: the data without the names.
    rows: Vec<picker::Row>,
    index: Option<Index>,
    texts: texts::MoveTexts,
    tools: tools::Tools,
    store: custom::Store,
    /// The language of the texts of a new move.
    custom_language: usize,
    /// Who learns each move, and the dump, the SD card and the number of changes of the files that it was read with.
    learners: Result<std::collections::BTreeMap<u16, sango_species::Learners>, String>,
    learners_of: Option<(Option<PathBuf>, Option<PathBuf>, u64)>,
    /// The icons of the Pokémon that learn the move.
    species_table: SpeciesTable,
    /// The width of a column of cards, from the room of the window.
    column: f32,
    /// What the choreography of the animation card starts from.
    animation_start: sango_choreography::Start,
    /// What happened at the last click of the animation card: true for a success.
    animation_status: Option<(bool, String)>,
    /// How much higher than its room the page was at the last draw, in points: 0 when all of it shows.
    #[cfg(test)]
    overflow: f32,
    /// The rules that replace the code of the moves of the game.
    game_rules: sango_rules::game_files::Store,
    /// The reaction of the game as rules, for the open move of the game that has no file yet. It goes in `game_rules` at the
    /// first change.
    draft: Option<(u16, Vec<sango_rules::Rule>)>,
    /// Undo and redo of the data of the open move.
    history: sango_ui::history::History<MoveData>,
    /// The last value that the user changed, and what the move was before.
    rule_edit: Option<RuleEdit>,
}

/// A value that the user changed. While the same value changes (a bar that is dragged, the arrows in a list), the rules apply
/// to the move as it was before: going back to the first value gives the whole move back.
struct RuleEdit {
    id: usize,
    key: &'static str,
    before: MoveData,
    after: MoveData,
}

impl Default for Move {
    fn default() -> Self {
        Move {
            root: None,
            bundle: None,
            id: 1,
            data: None,
            baseline: None,
            from_sd: false,
            loaded: None,
            pending_open: None,
            status: None,
            list_names: None,
            modified: Default::default(),
            rows: Vec::new(),
            index: None,
            texts: texts::MoveTexts::default(),
            tools: tools::Tools::default(),
            store: custom::Store::default(),
            custom_language: sango_ui::language::preferred(),
            learners: Ok(Default::default()),
            learners_of: None,
            species_table: Default::default(),
            column: COLUMN_MIN,
            animation_start: Default::default(),
            animation_status: None,
            #[cfg(test)]
            overflow: 0.0,
            game_rules: sango_rules::game_files::Store::new(&sango_rules::game_files::MOVES),
            draft: None,
            history: Default::default(),
            rule_edit: None,
        }
    }
}

impl Move {
    /// Opens the archives of a dump.
    fn open(&mut self, dump: &Dump) {
        self.root = Some(dump.root().to_path_buf());
        self.bundle = Garc::open(&dump.archive(data::ARCHIVE)).ok().and_then(|garc| sango_core::moves::bundle_bytes(&garc)).and_then(|bytes| Bundle::parse(bytes).ok());
        self.texts.open(dump);
        battle_icons::load(dump);
        self.list_names = None;
        self.loaded = None;
        let moves: Vec<Option<MoveData>> = (0..=count()).map(|n| self.bundle.as_ref().and_then(|b| b.resource(n)).and_then(|b| MoveData::from_bytes(b).ok())).collect();
        let rom_names = self.texts.romfs(texts::ENGLISH, texts::FIELDS[0].file);
        let names: Vec<String> = (0..=count()).map(|n| rom_names.as_ref().and_then(|f| f.text(n)).unwrap_or_default()).collect();
        self.rows = (0..=count()).map(|n| Self::row(moves[n].as_ref(), names[n].clone())).collect();
        self.index = Some(Index { moves, names });
        if self.bundle.is_none() {
            self.status = Some((false, "The archive of the moves is not open.".into()));
        }
    }

    /// The row of the list for the data of a move.
    fn row(data: Option<&MoveData>, name: String) -> picker::Row {
        let get = |key: &str| data.and_then(|d| d.get(key)).unwrap_or(0);
        picker::Row { name, kind: get("type") as u8, damage_kind: get("damage_kind") as u8, power: get("power") as u8, accuracy: get("accuracy") as u8, pp: get("pp") as u8, modified: false }
    }

    /// Reads the data of the chosen move: the SD card first, then the romfs.
    fn load(&mut self, session: &Session) {
        self.loaded = Some(self.id);
        let found = self.current(session.sd.as_ref(), self.id);
        self.from_sd = self.is_custom() || session.sd.as_ref().is_some_and(|sd| sd.read(&data::sd_path(self.id)).is_some());
        match found {
            Some(data) => {
                self.baseline = Some(data.clone());
                self.data = Some(data);
                self.status = None;
            }
            None => {
                self.data = None;
                self.baseline = None;
                self.status = Some((false, format!("The data of the move {} is missing.", self.id)));
            }
        }
    }

    /// The data of a move as the user has it: the SD card first, then the romfs.
    fn current(&self, sd: Option<&sango_core::SdCard>, id: usize) -> Option<MoveData> {
        if id >= sango_core::custom_item::FIRST_ID {
            return self.store.find(id).map(|c| c.data.clone());
        }
        let on_card = sd.and_then(|sd| sd.read(&data::sd_path(id))).and_then(|b| MoveData::from_bytes(&b).ok());
        on_card.or_else(|| self.bundle.as_ref().and_then(|b| b.resource(id)).and_then(|b| MoveData::from_bytes(b).ok()))
    }

    /// The moves whose data or texts are not the same as in the game (the files of the SD card compared with the romfs).
    fn modified_moves(&mut self, session: &Session) -> std::collections::HashSet<usize> {
        let Some(sd) = session.sd.as_ref() else { return Default::default() };
        let (bundle, texts) = (&self.bundle, &self.texts);
        self.modified
            .get(|| {
                let romfs = |name: &str| name.parse::<usize>().ok().and_then(|id| bundle.as_ref()?.resource(id)).map(|bytes| bytes.to_vec());
                let mut set: std::collections::HashSet<usize> = sango_core::modified::changed_files(sd, data::SD_FOLDER, &romfs).iter().filter_map(|name| name.parse().ok()).collect();
                let files: Vec<usize> = texts::FIELDS.iter().map(|field| field.file).collect();
                set.extend(sango_core::modified::changed_text_lines(sd, &files, &|language, file| texts.romfs(language, file)));
                set
            })
            .clone()
    }

    /// The rows of the move list as the user has them: the names and the data of the SD card and the romfs.
    fn menu_rows(&mut self, session: &Session) -> Vec<picker::Row> {
        let sd = session.sd.as_ref();
        if self.list_names.is_none() {
            let names = (0..=count()).map(|n| self.texts.name(sd, n)).collect();
            self.list_names = Some(names);
        }
        let names = self.list_names.clone().unwrap_or_default();
        let mut rows: Vec<picker::Row> = (0..=count()).map(|n| Self::row(self.current(sd, n).as_ref(), names.get(n).cloned().unwrap_or_default())).collect();
        let changed = self.modified_moves(session);
        let with_rules = self.game_rules.ids();
        for (id, row) in rows.iter_mut().enumerate() {
            row.modified = changed.contains(&id) || with_rules.contains(&(id as u16));
        }
        // The new moves come after the moves of the game, at their numbers: a number between is a row without a name that the list skips.
        if let Some(last) = self.store.ids().into_iter().max() {
            rows.resize(last + 1, picker::Row::default());
            for id in self.store.ids() {
                if let Some(entry) = self.store.find(id) {
                    rows[id] = Self::row(Some(&entry.data), entry.names[custom::ENGLISH].clone());
                }
            }
        }
        rows
    }

    /// True when the open move is a new move of the user (not a move of the game).
    fn is_custom(&self) -> bool {
        self.id >= sango_core::custom_item::FIRST_ID
    }

    /// The highest number that the list shows: the last move of the game, or the last new move.
    fn last_move(&self) -> usize {
        self.store.ids().into_iter().max().unwrap_or(count()).max(count())
    }

    /// Makes a new move that starts with the data of the open move. The move is then edited like the other moves.
    fn add_move(&mut self) {
        let template = self.data.clone();
        match self.store.add(template.as_ref()) {
            Ok(id) => {
                self.id = id;
                self.loaded = None;
                self.status = Some((true, format!("The new move {id} starts like the move that was open. Change its name at the top of the page.")));
            }
            Err(message) => self.status = Some((false, message)),
        }
    }

    /// Deletes the open move when it is a new move.
    fn delete_move(&mut self, session: &Session) {
        let Some(sd) = session.sd.as_ref() else { return };
        if !self.is_custom() {
            return;
        }
        let id = self.id;
        match self.store.delete(sd, id) {
            Ok(()) => {
                self.id = 1;
                self.loaded = None;
                self.list_names = None;
                self.status = Some((true, format!("The new move {id} was deleted.")));
            }
            Err(message) => self.status = Some((false, message)),
        }
    }

    /// Writes the data and the texts on the SD card, and tells the plugin.
    fn save(&mut self, session: &Session) {
        let Some(sd) = session.sd.as_ref() else { return };
        let mut result: Result<(), String> = Ok(());
        if self.is_custom() {
            // A new move keeps its data in its own file, with its texts and its reactions.
            if let (Some(data), Some(entry)) = (&self.data, self.store.find_mut(self.id)) {
                entry.data = data.clone();
            }
            result = self.store.save(sd).map(|_| ());
        } else if let Some(data) = &self.data {
            if self.baseline.as_ref() != Some(data) {
                let path = data::sd_path(self.id);
                result = sd.write(&path, &data.to_bytes()).and_then(|_| sd.mark_changed(&path));
            }
        }
        if result.is_ok() {
            result = self.game_rules.save(sd).map(|_| ());
        }
        if result.is_ok() {
            result = self.texts.save(sd).map(|_| ());
        }
        match result {
            Ok(()) => {
                self.baseline = self.data.clone();
                self.from_sd = true;
                self.list_names = None;
                self.status = Some((true, format!("Saved move {}. The files are on the SD card.", self.id)));
            }
            Err(message) => self.status = Some((false, message)),
        }
    }

    /// True when something changed and was not saved.
    fn dirty(&self) -> bool {
        self.data != self.baseline || self.texts.changed() || self.store.changed() || self.game_rules.changed()
    }

    /// The reactions of a move of the game: the code of the game as rules, or why there are none (see
    /// `sango_rules::game_files`).
    fn game_reactions_tab(&mut self, ui: &mut egui::Ui, session: &Session) {
        let id = self.id as u16;
        let preset = sango_rules::presets::game_move_rules(id);
        let reason = sango_rules::reasons::move_reason(id);
        if let Some(status) = sango_rules::game_files::reactions_tab(ui, &mut self.game_rules, &mut self.draft, id, preset, &reason, session.sd.as_ref()) {
            self.status = Some(status);
        }
    }

    /// The picker, the buttons and the state.
    fn top_bar(&mut self, ui: &mut egui::Ui, session: &Session) {
        let before = self.id;
        let mut reset_more = false;
        let mut export = false;
        let mut import = false;
        let mut add = false;
        let mut delete = false;
        widget::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.heading("Move");
                ui.add_space(6.0);
                let rows = self.menu_rows(session);
                let mut chosen = self.id;
                picker::move_menu(ui, "move_menu", &mut chosen, 280.0, &rows);
                self.id = chosen.clamp(1, self.last_move());
                if self.is_custom() {
                    ui.label(widget::hint("new move"));
                }
                let has_card = session.sd.is_some() && self.bundle.is_some();
                let own = self.is_custom();
                let clicks = widget::action_bar(
                    ui,
                    widget::ActionBar {
                        new: Some(("+ New move", has_card)),
                        delete: Some(has_card && own),
                        export: Some(self.bundle.is_some()),
                        import: Some(has_card),
                        reset: Some(has_card && !own),
                        notes: widget::ActionNotes {
                            new: "Adds a move that starts like this one (the same data). Then you change it like the other moves.",
                            delete: "Deletes this new move.",
                            export: "Writes the CSV files of all the moves.",
                            import: "Reads the CSV files of all the moves.",
                            reset: "Reset one move or all the moves, for the parts that you choose.",
                        },
                        all: false,
                    },
                );
                (add, delete, export, import, reset_more) = (clicks.new, clicks.delete, clicks.export, clicks.import, clicks.reset);
                self.history.buttons(ui, self.loaded.is_some() && self.data.is_some());
                if self.data.is_some() && self.dirty() {
                    widget::badge(ui, "Not saved", color::amber());
                } else if self.from_sd || self.texts.from_card() {
                    widget::badge(ui, "From the SD card", color::TEAL);
                } else if self.data.is_some() {
                    widget::badge(ui, "From the romfs", color::GREEN);
                }
            });
            if let Some((ok, message)) = &self.status {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(message).color(if *ok { color::GREEN } else { color::ROSE }).size(13.5));
            }
        });
        if add {
            self.add_move();
        }
        if delete {
            self.delete_move(session);
        }
        if self.id != before {
            if self.data.is_some() && self.data != self.baseline {
                // The data of the open move would be lost: the window asks first.
                self.pending_open = Some(self.id);
                self.id = before;
            } else {
                self.loaded = None;
            }
        }
        if reset_more {
            self.tools.reset_open = true;
        }
        if export {
            self.tools.export_open = true;
        }
        if import {
            self.tools.import_open = true;
        }
    }

    /// The definition of a field.
    fn def(key: &str) -> &'static Def {
        DEFS.iter().find(|d| d.key == key).expect("a field of the table")
    }

    /// The data of the open move as the game has it. None for a new move of the user.
    fn game(&self) -> Option<&MoveData> {
        if self.is_custom() {
            return None;
        }
        self.index.as_ref()?.moves.get(self.id)?.as_ref()
    }

    /// The value of the game of a field, when it is not the value now.
    fn game_value(&self, data: &MoveData, def: &Def) -> Option<i32> {
        let game = def.get(&self.game()?.bytes);
        (game != def.get(&data.bytes)).then_some(game)
    }

    /// The name of a field with its note: what it means, how the game reads it, examples, and Bulbapedia. The name is blue when the
    /// value is not as in the game, and ↺ puts back the value of the game.
    fn label(&self, ui: &mut egui::Ui, data: &mut MoveData, def: &Def) {
        let game = self.game_value(data, def);
        let back = ui
            .horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let (_, back) = widget::field_name(ui, def.label, game.is_some());
                let info = if def.url.is_empty() { ui.label(egui::RichText::new("ℹ").color(color::ACCENT)) } else { ui.hyperlink_to("ℹ", def.url) };
                info.on_hover_ui(|ui| self.note(ui, data, def));
                back
            })
            .inner;
        if let (true, Some(value)) = (back, game) {
            def.set(&mut data.bytes, value);
        }
    }

    /// The text of the note of a field.
    fn note(&self, ui: &mut egui::Ui, data: &MoveData, def: &Def) {
        ui.set_max_width(320.0);
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.label(egui::RichText::new(def.label).strong());
        ui.label(def.summary);
        ui.label(widget::hint(&format!("In the game: {}", def.code)));
        if let Some(index) = &self.index {
            let (shown, more) = index.examples(def, def.get(&data.bytes), self.id);
            if !shown.is_empty() {
                let more = if more > 0 { format!(" and {more} more") } else { String::new() };
                ui.label(widget::hint(&format!("Same value: {}{more}.", shown.join(", "))));
            }
        }
        if !def.url.is_empty() {
            ui.separator();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.label(widget::hint("Learn more on"));
                ui.hyperlink_to("Bulbapedia ↗", def.url);
            });
        }
    }

    /// A line of a grid: the name of the field, then what `add` draws for its value. The value is written back when it
    /// changed.
    fn line(&self, ui: &mut egui::Ui, data: &mut MoveData, key: &str, add: impl FnOnce(&mut egui::Ui, &mut i32, &Def)) {
        let def = Self::def(key);
        self.label(ui, data, def);
        ui.horizontal(|ui| {
            let mut value = def.get(&data.bytes);
            let before = value;
            add(ui, &mut value, def);
            if value != before {
                def.set(&mut data.bytes, value);
            }
        });
        ui.end_row();
    }

    /// A line with a bar and the number: for a value that has a usual range. The number can go beyond the bar.
    fn bar_line(&self, ui: &mut egui::Ui, data: &mut MoveData, key: &str, bar_min: i32, bar_max: i32, meaning: &dyn Fn(i32) -> &'static str) {
        let width = (self.column - NAMES_WIDTH - 70.0).max(70.0);
        self.line(ui, data, key, |ui, value, def| {
            widget::value_bar_sized(ui, value, bar_min, bar_max, width);
            widget::spin(ui, value, def.min() as f64, def.max() as f64);
            // A short meaning shows after the number; a long one is a note on a mark.
            let text = meaning(*value);
            if text == "%" {
                ui.label(widget::hint(text));
            } else if !text.is_empty() {
                widget::help(ui, text);
            }
        });
    }

    /// A number that is a code of the game, with some moves that have it.
    fn code_line(&self, ui: &mut egui::Ui, data: &mut MoveData, key: &str) {
        self.line(ui, data, key, |ui, value, def| {
            widget::spin(ui, value, def.min() as f64, def.max() as f64);
            if let Some(index) = &self.index {
                let (shown, more) = index.examples(def, *value, self.id);
                if !shown.is_empty() {
                    let more = if more > 0 { format!(" +{more}") } else { String::new() };
                    widget::help(ui, &format!("Same value: {}{more}.", shown.join(", ")));
                }
            }
        });
    }

    /// A choice in a list of values that have a name each.
    fn named_line(&self, ui: &mut egui::Ui, data: &mut MoveData, key: &str) {
        self.line(ui, data, key, |ui, value, def| {
            let Kind::Named(list) = def.kind else { return };
            let text = list.iter().find(|(v, _)| v == value).map_or_else(|| sango_ui::picker::numbered(*value, sango_ui::picker::max_of(list.iter().map(|(v, _)| *v)), "Unknown"), |(v, name)| sango_ui::picker::numbered(v, sango_ui::picker::max_of(list.iter().map(|(v, _)| *v)), name));
            let place = list.iter().position(|(v, _)| v == value);
            let combo = sango_ui::menu::ComboBox::from_id_salt(def.key).selected_text(text).width(self.column - NAMES_WIDTH - 12.0).height(360.0).show_ui(ui, |ui| {
                for (number, name) in list.iter() {
                    let row = widget::menu_row(ui, *value == *number, sango_ui::picker::numbered(number, sango_ui::picker::max_of(list.iter().map(|(v, _)| *v)), name));
                    if row.clicked() {
                        *value = *number;
                    }
                }
            });
            // The arrows move in the list, not in the numbers.
            let mut at = place.unwrap_or(0) as i32;
            let before = at;
            focus_combo(ui, &combo.response, &mut at, list.len() as i32 - 1);
            if at != before {
                *value = list[at as usize].0;
            }
        });
    }

    /// A choice in a list of names.
    fn choice_line(&self, ui: &mut egui::Ui, data: &mut MoveData, key: &str) {
        self.line(ui, data, key, |ui, value, def| {
            let Kind::Choice(list) = def.kind else { return };
            let text = list.get(*value as usize).map_or_else(|| sango_ui::picker::numbered(*value, list.len(), "Unknown"), |s| sango_ui::picker::numbered(*value, list.len(), s));
            let combo = sango_ui::menu::ComboBox::from_id_salt(def.key).selected_text(text).width(self.column - NAMES_WIDTH - 12.0).show_ui(ui, |ui| {
                for (place, name) in list.iter().enumerate() {
                    let row = widget::menu_row(ui, *value == place as i32, sango_ui::picker::numbered(place, list.len(), name));
                    if row.clicked() {
                        *value = place as i32;
                    }
                }
            });
            focus_combo(ui, &combo.response, value, list.len() as i32 - 1);
        });
    }

    /// A row of pills for flags.
    fn chips(&self, ui: &mut egui::Ui, data: &mut MoveData, keys: &[&str]) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
            for key in keys {
                let def = Self::def(key);
                let mut on = def.get(&data.bytes) != 0;
                let response = widget::chip(ui, def.label, &mut on);
                response.on_hover_ui(|ui| self.note(ui, data, def));
                def.set(&mut data.bytes, on as i32);
                let game = self.game_value(data, def);
                if let (true, Some(value)) = (widget::reset_mark(ui, game.is_some()), game) {
                    def.set(&mut data.bytes, value);
                }
            }
        });
    }

    /// A card of a group: the title, what `add` draws, and the word "unused" for the fields of the group that no code reads.
    fn card(&self, ui: &mut egui::Ui, group: Group, add: impl FnOnce(&mut egui::Ui)) {
        let unused: Vec<&str> = UNUSED.iter().filter(|u| u.show == Some(group)).map(|u| u.label).collect();
        widget::card(ui, |ui| {
            ui.set_width(self.column - 22.0);
            ui.horizontal(|ui| {
                ui.label(widget::title(group.title()));
                if !unused.is_empty() {
                    widget::help(ui, &format!("No code of the game reads: {}.", unused.join(", ")));
                }
            });
            add(ui);
        });
    }

    /// The group "Basics".
    fn basics_group(&self, ui: &mut egui::Ui, data: &mut MoveData) {
        self.card(ui, Group::Basics, |ui| {
            egui::Grid::new("move_basics").num_columns(2).spacing([8.0, 3.0]).show(ui, |ui| {
                self.line(ui, data, "type", |ui, value, _| {
                    let mut kind = (*value).clamp(0, 31) as u8;
                    sango_species_base::type_menu(ui, "move_type", &mut kind, None);
                    *value = kind as i32;
                    widget::link(ui, "Type", kind as usize);
                });
                self.choice_line(ui, data, "category");
                self.line(ui, data, "damage_kind", |ui, value, _| {
                    ui.horizontal(|ui| {
                        let kinds = [("Status", sango_core::moves::Category::Status), ("Physical", sango_core::moves::Category::Physical), ("Special", sango_core::moves::Category::Special)];
                        for (place, (name, category)) in kinds.iter().enumerate() {
                            let mut on = *value == place as i32;
                            let before = on;
                            if let Some(texture) = battle_icons::category_texture(ui.ctx(), *category) {
                                let (rect, response) = ui.allocate_exact_size(battle_icons::ICON_SIZE, egui::Sense::click());
                                let full = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                                ui.painter().image(texture.id(), rect, full, if on { egui::Color32::WHITE } else { egui::Color32::from_white_alpha(110) });
                                if response.clicked() {
                                    on = true;
                                }
                                if on {
                                    widget::glow(ui, rect, 8.0);
                                }
                            } else {
                                widget::chip(ui, name, &mut on);
                            }
                            if on && !before {
                                *value = place as i32;
                            }
                        }
                    });
                });
                self.bar_line(ui, data, "power", 0, 250, &|v| match v {
                    0 => "no damage",
                    1 => "varies",
                    _ => "",
                });
                self.bar_line(ui, data, "accuracy", 0, 101, &|v| if v >= 101 { "never misses" } else { "%" });
                self.bar_line(ui, data, "pp", 0, 40, &|_| "");
                self.bar_line(ui, data, "priority", -7, 5, &|_| "");
            });
        });
    }

    /// The group "Damage and recovery".
    fn damage_group(&self, ui: &mut egui::Ui, data: &mut MoveData) {
        self.card(ui, Group::Damage, |ui| {
            egui::Grid::new("move_damage").num_columns(2).spacing([8.0, 3.0]).show(ui, |ui| {
                self.bar_line(ui, data, "max_hits", 0, 6, &|v| if v == 0 { "one hit" } else { "" });
                self.bar_line(ui, data, "crit_stage", 0, 6, &|v| if v >= 6 { "always" } else { "" });
                self.bar_line(ui, data, "flinch", 0, 100, &|_| "%");
                self.bar_line(ui, data, "drain", -100, 100, &|v| match v {
                    1..=127 => "% of the damage given back",
                    -128..=-1 => "% of the damage as recoil",
                    _ => "",
                });
                self.bar_line(ui, data, "hp_change", -100, 100, &|v| match v {
                    1..=127 => "% of the HP recovered",
                    -128..=-1 => "% of the HP lost",
                    _ => "",
                });
            });
        });
    }

    /// The group "Status condition".
    fn status_group(&self, ui: &mut egui::Ui, data: &mut MoveData) {
        self.card(ui, Group::Status, |ui| {
            egui::Grid::new("move_status").num_columns(2).spacing([8.0, 3.0]).show(ui, |ui| {
                self.named_line(ui, data, "status");
                self.bar_line(ui, data, "status_chance", 0, 100, &|_| "%");
                self.choice_line(ui, data, "status_duration");
                self.bar_line(ui, data, "status_turns_min", 0, 15, &|_| "");
                self.bar_line(ui, data, "status_turns_max", 0, 15, &|_| "");
            });
        });
    }

    /// The group "Stat changes": three slots, one on each line.
    fn stats_group(&self, ui: &mut egui::Ui, data: &mut MoveData) {
        self.card(ui, Group::Stats, |ui| {
            let list_width = (self.column - 195.0).max(90.0);
            egui::Grid::new("move_stats").num_columns(3).spacing([8.0, 3.0]).show(ui, |ui| {
                for (name, note) in [("Stat", "The stat that the move changes."), ("Stages", "How many stages: below zero, the stat goes down."), ("Chance", "The chance of the change, in percent. 0 means always for a move that only changes stats.")] {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.label(widget::hint(name));
                        widget::help(ui, note);
                    });
                }
                ui.end_row();
                for (stat, stages, chance) in [("stat_1", "stat_1_stages", "stat_1_chance"), ("stat_2", "stat_2_stages", "stat_2_chance"), ("stat_3", "stat_3_stages", "stat_3_chance")] {
                    self.cell(ui, data, stat, |ui, value, def| {
                        let Kind::Choice(list) = def.kind else { return };
                        let text = list.get(*value as usize).map_or_else(|| sango_ui::picker::numbered(*value, list.len(), "Unknown"), |s| sango_ui::picker::numbered(*value, list.len(), s));
                        let combo = sango_ui::menu::ComboBox::from_id_salt(def.key).selected_text(text).width(list_width).show_ui(ui, |ui| {
                            for (place, name) in list.iter().enumerate() {
                                let row = widget::menu_row(ui, *value == place as i32, sango_ui::picker::numbered(place, list.len(), name));
                                if row.clicked() {
                                    *value = place as i32;
                                }
                            }
                        });
                        focus_combo(ui, &combo.response, value, list.len() as i32 - 1);
                    });
                    for key in [stages, chance] {
                        self.cell(ui, data, key, |ui, value, def| {
                            widget::spin(ui, value, def.min() as f64, def.max() as f64);
                        });
                    }
                    ui.end_row();
                }
            });
        });
    }

    /// A value of a table, with the mark that puts the value of the game back. The note of the field shows on the value.
    fn cell(&self, ui: &mut egui::Ui, data: &mut MoveData, key: &str, add: impl FnOnce(&mut egui::Ui, &mut i32, &Def)) {
        let def = Self::def(key);
        let game = self.game_value(data, def);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            let mut value = def.get(&data.bytes);
            let before = value;
            add(ui, &mut value, def);
            if value != before {
                def.set(&mut data.bytes, value);
            }
            if let (true, Some(value)) = (widget::reset_mark(ui, game.is_some()), game) {
                def.set(&mut data.bytes, value);
            }
        });
    }

    /// The group "Target and AI".
    fn target_group(&self, ui: &mut egui::Ui, data: &mut MoveData) {
        self.card(ui, Group::Target, |ui| {
            egui::Grid::new("move_target").num_columns(2).spacing([8.0, 3.0]).show(ui, |ui| {
                self.choice_line(ui, data, "target");
                self.code_line(ui, data, "ai_script");
            });
        });
    }

    /// The group "Properties": the 16 flags of the move.
    fn properties_group(&self, ui: &mut egui::Ui, data: &mut MoveData) {
        self.card(ui, Group::Properties, |ui| {
            let keys: Vec<&str> = DEFS.iter().filter(|d| d.group == Group::Properties).map(|d| d.key).collect();
            self.chips(ui, data, &keys);
        });
    }

    /// One group, drawn in its card.
    fn group(&self, ui: &mut egui::Ui, data: &mut MoveData, group: Group) {
        match group {
            Group::Basics => self.basics_group(ui, data),
            Group::Damage => self.damage_group(ui, data),
            Group::Status => self.status_group(ui, data),
            Group::Stats => self.stats_group(ui, data),
            Group::Target => self.target_group(ui, data),
            Group::Properties => self.properties_group(ui, data),
        }
    }

    /// The texts of the open move: a new move keeps them in its own file.
    fn texts_card(&mut self, ui: &mut egui::Ui, session: &Session) {
        let id = self.id;
        let width = self.column - 54.0;
        widget::card(ui, |ui| {
            ui.set_width(self.column - 22.0);
            ui.horizontal(|ui| {
                ui.label("Language").on_hover_text("The language of the texts that the page shows and changes.");
                if self.store.find(id).is_some() {
                    sango_ui::language::menu(ui, "move_new_language", &mut self.custom_language, None);
                } else {
                    sango_ui::language::menu(ui, "move_text_language", &mut self.texts.language, None);
                }
            });
            if let Some(entry) = self.store.find_mut(id) {
                let mut language = self.custom_language;
                custom::texts_ui(ui, entry, &mut language, width);
                self.custom_language = language;
            } else {
                self.texts.compact_ui(ui, session.sd.as_ref(), id, width);
                // A new move has a card for its choreography instead (see `animation_card`).
                ui.horizontal(|ui| {
                    ui.label("Choreography").on_hover_text("The animation of the move in battle.");
                    widget::link(ui, "Choreography", sango_choreography::file_of_move(id));
                });
            }
        });
    }

    /// The animation of a new move, in a card of `width` points: its choreography (made, opened, removed) and the animation that the
    /// Pokémon plays. The game plays the choreography of the file `119 + the number of the move`; without one a new move plays Tackle.
    fn animation_card(&mut self, ui: &mut egui::Ui, session: &Session, width: f32) {
        let id = self.id;
        widget::card(ui, |ui| {
            ui.set_width(width - 22.0);
            ui.label(widget::title("Animation"));
            let Some(sd) = session.sd.as_ref() else {
                ui.label(widget::hint("The SD card is not chosen."));
                return;
            };
            if !sango_choreography::has_move_file(sd, id) {
                ui.label(widget::hint("This move has no choreography yet: in battle it plays the animation of Tackle."));
                ui.horizontal_wrapped(|ui| {
                    ui.label("Start from");
                    self.animation_start.ui(ui, "move_animation");
                    if widget::button(ui, "Make the choreography") {
                        self.animation_status = Some(match sango_choreography::create_for_move(sd, session.dump.as_ref(), id, self.animation_start.source()) {
                            Ok(()) => (true, "The choreography is made. Open it to add its steps.".to_string()),
                            Err(message) => (false, message),
                        });
                    }
                });
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("Choreography: the file {}", sango_choreography::file_of_move(id)));
                    if widget::button(ui, "Edit the choreography") {
                        sango_choreography::request_file(ui.ctx(), sango_choreography::file_of_move(id));
                        widget::open_page(ui.ctx(), "Choreography");
                    }
                    if widget::confirm_button(ui, "Remove", "Click again to remove") {
                        self.animation_status = Some(match sango_choreography::remove_for_move(sd, id) {
                            Ok(()) => (true, "The choreography is removed.".to_string()),
                            Err(message) => (false, message),
                        });
                    }
                });
                // The animation that the Pokémon plays: the first step of the choreography that gives it.
                if let Some(mut choreography) = sango_choreography::read_move_choreography(sd, id) {
                    let poses = sango_choreography::animations();
                    let now = choreography.attacker_animation();
                    let shown = now.and_then(|pose| poses.iter().find(|(number, _)| *number == pose).map(|(_, name)| name.to_string())).unwrap_or_else(|| if now.is_some() { "Another animation".to_string() } else { "Not chosen".to_string() });
                    ui.horizontal(|ui| {
                        ui.label("The Pokémon plays").on_hover_text("The animation of the Pokémon that uses the move: Idle, Idle B, an attack... The choreography has a step for it at its first frame.");
                        let mut chosen = None;
                        let combo = sango_ui::menu::ComboBox::from_id_salt("move_animation_pose").selected_text(shown).width(200.0).height(360.0).show_ui(ui, |ui| {
                            for (number, name) in &poses {
                                if sango_ui::widget::menu_row(ui, now == Some(*number), sango_ui::picker::numbered(number, sango_ui::picker::max_of(poses.iter().map(|(n, _)| *n)), name)).clicked() {
                                    chosen = Some(*number);
                                }
                            }
                        });
                        let numbers: Vec<i32> = poses.iter().map(|(number, _)| *number).collect();
                        // A pose that is not in the list stays until the first arrow, which starts from the first row.
                        let mut arrow = now.unwrap_or_else(|| numbers.first().copied().unwrap_or(0));
                        if sango_ui::focus::combo_arrows(ui, &combo.response, &mut arrow, &numbers) {
                            chosen = Some(arrow);
                        }
                        if let Some(pose) = chosen {
                            choreography.set_attacker_animation(pose);
                            self.animation_status = Some(match sango_choreography::write_move_choreography(sd, id, &mut choreography) {
                                Ok(()) => (true, "The Pokémon plays this animation.".to_string()),
                                Err(message) => (false, message),
                            });
                        }
                    });
                }
            }
            if let Some((ok, message)) = &self.animation_status {
                ui.label(egui::RichText::new(message).color(if *ok { color::GREEN } else { color::ROSE }));
            }
        });
    }

    /// What the move does besides its data, in a card of `width` points under the others: it can grow with its rules and
    /// pushes nothing down. Rules wider than the card scroll sideways.
    fn reactions_card(&mut self, ui: &mut egui::Ui, session: &Session, width: f32) {
        widget::card(ui, |ui| {
            ui.set_width(width - 22.0);
            ui.label(widget::title("Reactions"));
            egui::ScrollArea::horizontal().id_salt("move_reactions").show(ui, |ui| self.reactions_ui(ui, session));
        });
    }

    /// The reactions of the open move: a new move keeps them in its own file.
    fn reactions_ui(&mut self, ui: &mut egui::Ui, session: &Session) {
        match self.store.find_mut(self.id) {
            Some(entry) => custom::reactions_ui(ui, entry),
            None => self.game_reactions_tab(ui, session),
        }
    }

    /// The page: columns of small cards, as many as the window has room for, and the Pokémon that learn the move in a column of
    /// their own. All of it shows at once in a window of a usual size.
    fn page_view(&mut self, ui: &mut egui::Ui, session: &Session) {
        let Some(mut data) = self.data.take() else { return };
        let drawn = data.clone();
        let height = ui.available_height();
        let _shown = egui::ScrollArea::vertical().id_salt("move_page").auto_shrink([false, false]).show(ui, |ui| {
            let all = ui.available_width();
            let side = LEARNERS_WIDTH + GAP;
            let room_for = |count: usize| count as f32 * COLUMN_MIN + (count - 1) as f32 * GAP;
            let (columns, beside) = if all >= room_for(3) + side {
                (3, true)
            } else if all >= room_for(2) + side {
                (2, true)
            } else if all >= room_for(2) {
                (2, false)
            } else {
                (1, false)
            };
            let room = if beside { all - side } else { all };
            self.column = ((room - (columns - 1) as f32 * GAP) / columns as f32).floor().clamp(COLUMN_MIN, COLUMN_MAX);
            let layout: &[&[Block]] = match columns {
                3 => &[&[Block::Texts, Block::Data(Group::Basics)], &[Block::Data(Group::Damage), Block::Data(Group::Status), Block::Data(Group::Target)], &[Block::Data(Group::Stats), Block::Data(Group::Properties)]],
                2 => &[&[Block::Texts, Block::Data(Group::Basics), Block::Data(Group::Damage)], &[Block::Data(Group::Status), Block::Data(Group::Target), Block::Data(Group::Stats), Block::Data(Group::Properties)]],
                _ => &[&[Block::Texts, Block::Data(Group::Basics), Block::Data(Group::Damage), Block::Data(Group::Status), Block::Data(Group::Target), Block::Data(Group::Stats), Block::Data(Group::Properties)]],
            };
            let width = columns as f32 * self.column + (columns - 1) as f32 * GAP;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                // The settings in their columns, and the reactions under them.
                ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = GAP;
                        for column in layout {
                            ui.vertical(|ui| {
                                ui.set_width(self.column);
                                for &block in *column {
                                    match block {
                                        Block::Texts => self.texts_card(ui, session),
                                        Block::Data(group) => self.group(ui, &mut data, group),
                                    }
                                }
                            });
                        }
                    });
                    if self.is_custom() {
                        self.animation_card(ui, session, width);
                    }
                    self.reactions_card(ui, session, width);
                });
                if beside {
                    ui.vertical(|ui| self.learners_card(ui, session, height));
                }
            });
            if !beside {
                self.learners_card(ui, session, 420.0);
            }
        });
        #[cfg(test)]
        {
            self.overflow = (_shown.content_size.y - _shown.inner_rect.height()).max(0.0);
        }
        // A reset or an import reads the files again: the data of this frame is then forgotten.
        if self.loaded.is_some() {
            self.keep_coherent(&drawn, &mut data);
            // Ctrl+Z and Ctrl+Y on the data of the open move.
            self.history.track(ui, self.id as u64, &mut data);
            self.data = Some(data);
        }
    }

    /// When the user changed one value, the other values follow it (see [`rules`]). `drawn` is the move before the change.
    fn keep_coherent(&mut self, drawn: &MoveData, data: &mut MoveData) {
        let mut changed = DEFS.iter().filter(|d| d.get(&drawn.bytes) != d.get(&data.bytes));
        let (Some(def), None) = (changed.next(), changed.next()) else { return };
        let before = match &self.rule_edit {
            Some(edit) if edit.id == self.id && edit.key == def.key && edit.after == *drawn => edit.before.clone(),
            _ => drawn.clone(),
        };
        let after = rules::follow(&before, def.key, def.get(&data.bytes));
        let others: Vec<&str> = DEFS.iter().filter(|d| d.key != def.key && d.get(&drawn.bytes) != d.get(&after.bytes)).map(|d| d.label).collect();
        if !others.is_empty() {
            self.status = Some((true, format!("Also changed to match: {}.", others.join(", "))));
        }
        *data = after.clone();
        self.rule_edit = Some(RuleEdit { id: self.id, key: def.key, before, after });
    }

    /// The card of the Pokémon that learn the open move, for each way to learn it, in `height` points.
    fn learners_card(&mut self, ui: &mut egui::Ui, session: &Session, height: f32) {
        // The files are read again after a change: a learnset of the Species page counts at once.
        let key = (session.dump.as_ref().map(|dump| dump.root().to_path_buf()), session.sd.as_ref().map(|sd| sd.root().to_path_buf()), sango_core::change_count());
        if self.learners_of.as_ref() != Some(&key) {
            self.learners_of = Some(key);
            self.learners = sango_species::move_learners(session);
            self.species_table.load(session);
        }
        widget::card(ui, |ui| {
            ui.set_width(LEARNERS_WIDTH - 22.0);
            let found = match &self.learners {
                Ok(all) => all.get(&(self.id as u16)).cloned().unwrap_or_default(),
                Err(message) => {
                    ui.label(widget::title("Pokémon that learn this move"));
                    ui.label(egui::RichText::new(message).color(color::ROSE));
                    return;
                }
            };
            let mut everyone: Vec<(usize, usize)> = found.iter().flatten().copied().collect();
            everyone.sort_unstable();
            everyone.dedup();
            ui.horizontal(|ui| {
                ui.label(widget::title(&format!("Pokémon that learn this move ({})", everyone.len())));
                widget::help(ui, "A click on a Pokémon opens it in the Species page, where its moves are chosen. The data of the SD card counts.");
            });
            if everyone.is_empty() {
                ui.label(widget::hint("No Pokémon learns it."));
            }
            // The lines of icons that fit: a short list takes its lines, the long ones share the rest.
            let needed: Vec<usize> = found.iter().map(|list| list.len().div_ceil(SpeciesTable::ICONS_PER_ROW)).collect();
            let ways = needed.iter().filter(|&&rows| rows > 0).count();
            let room = height - 70.0 - ways as f32 * 24.0;
            let rows = shared_rows(&needed, (room / SpeciesTable::ICON_ROW_HEIGHT).max(0.0) as usize);
            for (way, title) in sango_species::LEARNING_WAYS.iter().enumerate() {
                let list = &found[way];
                if list.is_empty() {
                    continue;
                }
                ui.label(egui::RichText::new(format!("{title} ({})", list.len())).strong());
                let clicked = ui.push_id(way, |ui| self.species_table.icons(ui, "move_learners", list, rows[way] as f32 * SpeciesTable::ICON_ROW_HEIGHT)).inner;
                if let Some((species, form)) = clicked {
                    sango_species_base::open_species_form(ui.ctx(), species, form);
                }
            }
        });
    }
}

/// One card of the page.
#[derive(Clone, Copy)]
enum Block {
    Texts,
    Data(Group),
}

/// Shares `room` lines between lists that need some lines each: from the shortest list on, each one takes what it needs, or an
/// equal part of what is left. A list always has two lines when it needs them.
fn shared_rows(needed: &[usize], room: usize) -> Vec<usize> {
    let mut given = vec![0; needed.len()];
    let mut order: Vec<usize> = (0..needed.len()).filter(|&at| needed[at] > 0).collect();
    order.sort_by_key(|&at| needed[at]);
    let mut left = room;
    for (done, &at) in order.iter().enumerate() {
        let part = left / (order.len() - done);
        given[at] = needed[at].min(part.max(2));
        left = left.saturating_sub(given[at]);
    }
    given
}

/// Lets the page focus a menu: a click or the arrows of the page make it active, then Up and Down change the choice.
/// `last` is the largest value.
fn focus_combo(ui: &egui::Ui, response: &egui::Response, value: &mut i32, last: i32) {
    let id = response.id;
    widget::register_focusable(ui, id, response.rect);
    if response.clicked() {
        widget::set_active_id(ui, id);
    }
    if widget::is_active(ui, id) && widget::page_has_focus(ui) {
        widget::glow(ui, response.rect, 6.0);
        widget::scroll_active_into_view(ui, response);
        ui.input_mut(|i| {
            let mut step = 0;
            if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                step += 1;
            }
            if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                step -= 1;
            }
            if step != 0 {
                *value = (*value + step).clamp(0, last);
            }
        });
    }
}

impl Module for Move {
    fn save_changes(&mut self, _ctx: &egui::Context, session: &mut Session) {
        self.save(session);
    }

    fn discard_changes(&mut self) -> bool {
        let id = self.id;
        *self = Self::default();
        self.id = id;
        true
    }

    fn unsaved(&self) -> bool {
        self.data.is_some() && self.dirty()
    }

    fn title(&self) -> &str {
        "Move"
    }

    fn icon(&self) -> &str {
        "💥"
    }

    fn entry(&self) -> Option<usize> {
        Some(self.id)
    }

    fn show_entry(&mut self, entry: usize) {
        if entry != self.id {
            self.id = entry;
            self.loaded = None;
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        widget::set_page_focus(ui.ctx(), session.focus_page);
        widget::update_navigation(ui);
        ui.add_space(2.0);
        let (None, Some(dump)) = (session.missing(), session.dump.clone()) else {
            ui.heading("Move");
            if let Some(message) = session.missing() {
                widget::missing_card(ui, message);
            }
            return;
        };
        if self.root.as_deref() != Some(dump.root()) {
            self.open(&dump);
        }
        self.store.ensure(session.sd.as_ref());
        self.game_rules.ensure(session.sd.as_ref());
        if self.bundle.is_some() && self.loaded != Some(self.id) {
            self.load(session);
        }
        let session: &Session = session;
        sango_species_base::battle_icons::refresh_custom_types(session.sd.as_ref());
        self.top_bar(ui, session);
        if let Some(target) = self.pending_open {
            let what = format!("the move {}", self.id);
            match widget::unsaved_window(ui.ctx(), &what) {
                Some(widget::Unsaved::Save) => {
                    self.save(session);
                    if self.data == self.baseline {
                        self.id = target;
                        self.loaded = None;
                    }
                    self.pending_open = None;
                }
                Some(widget::Unsaved::Discard) => {
                    self.id = target;
                    self.loaded = None;
                    self.pending_open = None;
                }
                Some(widget::Unsaved::Stay) => self.pending_open = None,
                None => {}
            }
        }
        self.reset_window(ui.ctx(), session);
        self.csv_windows(ui.ctx(), session);
        ui.add_space(4.0);
        if self.data.is_none() && self.loaded.is_some() {
            return;
        }
        self.page_view(ui, session);
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// With the dump of the game: the page draws for some moves, with the texts, the reactions and the data, and the notes find their examples.
    #[test]
    fn the_page_draws_for_some_moves() {
        let Ok(root) = std::env::var("SANGO_DUMP") else { return };
        let folder = std::env::temp_dir().join(format!("sango_move_page_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut session = Session { dump: Some(Dump::open(&root).unwrap()), sd: Some(sango_core::SdCard::open(folder.to_str().unwrap()).unwrap()), ..Session::default() };
        let mut page = Move::default();
        let ctx = egui::Context::default();
        let frame = |page: &mut Move, session: &mut Session| {
            let _ = ctx.run(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0))), ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, session));
            });
        };
        for (id, _tab) in [(1, 0), (24, 0), (50, 1), (621, 0), (1, 1)] {
            page.id = id;
            frame(&mut page, &mut session);
            frame(&mut page, &mut session);
        }
        assert!(page.data.is_some());
        let index = page.index.as_ref().unwrap();
        let power = DEFS.iter().find(|d| d.key == "power").unwrap();
        let (shown, more) = index.examples(power, 40, 1);
        assert!(!shown.is_empty() && shown.len() + more > 1, "other moves have the power 40");
        let _ = std::fs::remove_dir_all(&folder);
    }
}

#[cfg(test)]
mod add_test {
    use super::*;

    /// With the dump of the game: a new move is added from the open move, edited in the same page, saved, and found by another
    /// page; it is deleted.
    #[test]
    fn a_new_move_is_made_and_edited_like_the_others() {
        let Ok(root) = std::env::var("SANGO_DUMP") else { return };
        let folder = std::env::temp_dir().join(format!("sango_move_add_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut session = Session { dump: Some(Dump::open(&root).unwrap()), sd: Some(sango_core::SdCard::open(folder.to_str().unwrap()).unwrap()), ..Session::default() };
        let mut page = Move::default();
        let ctx = egui::Context::default();
        let frame = |page: &mut Move, session: &mut Session| {
            let _ = ctx.run(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0))), ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, session));
            });
        };
        page.id = 85;
        frame(&mut page, &mut session);
        frame(&mut page, &mut session);
        let power = page.data.as_ref().unwrap().get("power").unwrap();
        page.add_move();
        assert_eq!(page.id, 900);
        for _ in [0, 1, 2] {
            frame(&mut page, &mut session);
            frame(&mut page, &mut session);
        }
        assert_eq!(page.data.as_ref().unwrap().get("power"), Some(power), "the new move starts with the data of the open move");
        page.data.as_mut().unwrap().set("power", 77);
        page.save(&session);
        assert!(matches!(page.status, Some((true, _))), "{:?}", page.status);
        let mut other = Move::default();
        other.id = 900;
        frame(&mut other, &mut session);
        frame(&mut other, &mut session);
        assert_eq!(other.data.as_ref().unwrap().get("power"), Some(77));
        let rows = other.menu_rows(&session);
        assert_eq!(rows[900].name, "New move");
        assert!(rows[800].name.is_empty());
        // The animation card: a choreography copied from a move of the game, then the animation that the Pokémon plays.
        let sd = session.sd.clone().unwrap();
        frame(&mut other, &mut session);
        assert!(!sango_choreography::has_move_file(&sd, 900));
        assert_eq!(other.overflow, 0.0, "the card that offers the templates fits the window too");
        sango_choreography::create_for_move(&sd, session.dump.as_ref(), 900, Some(1)).unwrap();
        frame(&mut other, &mut session);
        frame(&mut other, &mut session);
        assert_eq!(other.overflow, 0.0, "the page with the animation card still fits the window");
        let mut choreography = sango_choreography::read_move_choreography(&sd, 900).unwrap();
        choreography.set_attacker_animation(21);
        sango_choreography::write_move_choreography(&sd, 900, &mut choreography).unwrap();
        assert_eq!(sango_choreography::read_move_choreography(&sd, 900).unwrap().attacker_animation(), Some(21));
        other.delete_move(&session);
        assert!(other.store.find(900).is_none() && session.sd.as_ref().unwrap().read("move/custom/900.bin").is_none());
        let _ = std::fs::remove_dir_all(&folder);
    }
}

#[cfg(test)]
mod game_rules_test {
    use super::*;

    fn draw(page: &mut Move, session: &Session) {
        let ctx = egui::Context::default();
        for _ in 0..2 {
            let _ = ctx.run(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0))), ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| page.game_reactions_tab(ui, session));
            });
        }
    }

    /// The reaction of the game shows as rules and changes nothing; the first change puts the rules in the list to save.
    /// With the dump of the game: in a window of a usual size (a screen of 1536 x 864 points less the side bar), all the page
    /// shows at once, also for a move that many Pokémon learn or that has rules.
    #[test]
    fn the_page_fits_in_the_window() {
        let Ok(root) = std::env::var("SANGO_DUMP") else { return };
        let session = Session { dump: Some(sango_core::Dump::open(&root).unwrap()), sd: None, save_file: None, focus_page: true };
        let mut page = Move::default();
        let ctx = egui::Context::default();
        sango_ui::theme::apply(&ctx);
        // Pound, Toxic (nearly all the Pokémon learn it), Protect, Swords Dance.
        for id in [1, 92, 182, 14] {
            page.id = id;
            for _ in 0..4 {
                let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1300.0, 780.0))), ..Default::default() };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, &mut Session { dump: session.dump.clone(), sd: None, save_file: None, focus_page: true }));
                });
            }
            assert!(page.overflow < 1.0, "the move {id} is {} points higher than the window", page.overflow);
        }
    }

    #[test]
    fn the_lines_of_icons_are_shared() {
        assert_eq!(shared_rows(&[7, 0, 60, 1], 14), [6, 0, 7, 1]);
        assert_eq!(shared_rows(&[50, 50], 1), [2, 2]);
    }

    #[test]
    fn a_game_move_reaction_goes_to_the_store_at_the_first_change() {
        let session = Session::default();
        let mut page = Move { id: 506, ..Move::default() };
        draw(&mut page, &session);
        assert!(!page.game_rules.changed(), "drawing the reaction of the game changes nothing");
        assert_eq!(page.draft.as_ref().map(|d| d.1.clone()), sango_rules::presets::game_move_rules(506));
        page.draft.as_mut().unwrap().1[0].actions[0].b = 300;
        draw(&mut page, &session);
        assert!(page.game_rules.changed() && page.draft.is_none());
        assert_eq!(page.game_rules.ids(), vec![506]);
        // A move without rules of the game (Tackle) shows no rules.
        page.id = 33;
        draw(&mut page, &session);
        assert!(page.draft.is_none());
    }
}
