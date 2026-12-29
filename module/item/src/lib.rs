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

//! The item editor.
//!
//! The page edits the data of one item (the file of the archive 197), its picture, and its texts in the eight
//! languages. The files that the user changes go on the SD card, in the folders `item/data` and `text`: the romfs is
//! never changed. Every field has a note: what it means, how the game reads it (from the code of the game), and a
//! page of Bulbapedia. A field that no code reads is not in the page: it is in the card "Not used by the game".

mod csv;
mod custom;
pub mod data;
mod icons;
pub mod pockets;
mod texts;
mod tools;

use data::{count, Def, Group, ItemData, DEFS, UNUSED};
use gen6_core::{Dump, Garc};
use gen6_ui::theme::color;
use gen6_ui::{egui, widget, Module, Session};
use std::path::PathBuf;


/// The width of one column of groups, in points.
const COLUMN_MIN: f32 = 320.0;
/// From this width of a column, the lines of the HP and of the PP that an item restores also have a bar.
const WIDE_COLUMN: f32 = 400.0;
const COLUMN_MAX: f32 = 460.0;
/// The room between two cards.
const GAP: f32 = 8.0;

/// The items of the romfs, to show examples in the notes.
struct Index {
    /// The data of each item (the item 0 is empty).
    items: Vec<Option<ItemData>>,
    /// The English name of each item.
    names: Vec<String>,
}

impl Index {
    /// The names of some items that have the same value in a field, not counting the item that is open.
    fn examples(&self, def: &Def, value: i32, current: usize) -> (Vec<&str>, usize) {
        let same: Vec<usize> = (1..=count()).filter(|&n| n != current && self.items.get(n).and_then(|i| i.as_ref()).is_some_and(|i| def.get(&i.bytes) == value)).collect();
        let shown = same.iter().take(4).map(|&n| self.names.get(n).map_or("", |s| s.as_str())).collect();
        (shown, same.len().saturating_sub(4))
    }
}

pub struct Item {
    /// The dump that the archive comes from.
    root: Option<PathBuf>,
    garc: Option<Garc>,
    /// The archive of the battle pockets.
    pocket_garc: Option<Garc>,
    item: usize,
    /// The data of the item.
    data: Option<ItemData>,
    /// The data as it was loaded or saved: to know what changed.
    baseline: Option<ItemData>,
    /// The battle pockets of all the items (one byte each), as the user has them, and as they were loaded or saved.
    pockets: Vec<u8>,
    pockets_baseline: Vec<u8>,
    /// The battle pockets of all the items as the romfs has them.
    pockets_game: Vec<u8>,
    /// Undo and redo of the open item: its data and its battle pockets.
    history: gen6_ui::history::History<(ItemData, Vec<u8>)>,
    /// True when the data came from the SD card.
    from_sd: bool,
    /// The item that `data` is for.
    loaded: Option<usize>,
    /// The item that the user chose while the open one had changes that were not saved: the window asks first.
    pending_open: Option<usize>,
    /// What happened at the last click: true for a success.
    status: Option<(bool, String)>,
    /// The pixel editor of the icon of the item, when it is open.
    pixel_editor: Option<gen6_ui::pixel_editor::PixelEditor>,
    /// The names of the items in the list, as the user has them.
    list_names: Option<Vec<String>>,
    /// The entries that are not the same as in the game, found again from time to time.
    modified: gen6_core::modified::Cache,
    index: Option<Index>,
    /// False until the pictures of the SD card are read.
    icons_ready: bool,
    texts: texts::ItemTexts,
    icons: icons::ItemIcons,
    tools: tools::Tools,
    store: custom::Store,
    /// The width of the column of cards that is being drawn: the bars follow it.
    column: f32,
    /// The language of the texts of a new item.
    custom_language: usize,
    /// The rules that replace the code of the held items of the game.
    game_rules: gen6_rules::game_files::Store,
    /// The reaction of the game as rules, for the open item of the game that has no file yet. It goes in `game_rules` at the
    /// first change.
    draft: Option<(u16, Vec<gen6_rules::Rule>)>,
}

impl Default for Item {
    fn default() -> Self {
        Item {
            root: None,
            garc: None,
            pocket_garc: None,
            item: 1,
            data: None,
            baseline: None,
            pockets: Vec::new(),
            pockets_baseline: Vec::new(),
            pockets_game: Vec::new(),
            history: Default::default(),
            from_sd: false,
            loaded: None,
            pending_open: None,
            status: None,
            pixel_editor: None,
            list_names: None,
            modified: Default::default(),
            index: None,
            icons_ready: false,
            texts: texts::ItemTexts::default(),
            icons: icons::ItemIcons::default(),
            tools: tools::Tools::default(),
            store: custom::Store::default(),
            column: COLUMN_MAX,
            custom_language: gen6_ui::language::preferred(),
            game_rules: gen6_rules::game_files::Store::new(&gen6_rules::game_files::ITEMS),
            draft: None,
        }
    }
}

impl Item {
    /// Opens the archives of a dump.
    fn open(&mut self, dump: &Dump) {
        self.root = Some(dump.root().to_path_buf());
        self.garc = Garc::open(&dump.archive(data::ARCHIVE)).ok();
        self.pocket_garc = Garc::open(&dump.archive(pockets::ARCHIVE)).ok();
        self.pockets_game = pockets::romfs(self.pocket_garc.as_ref());
        self.texts.open(dump);
        self.icons.open(dump);
        self.icons_ready = false;
        gen6_species_base::battle_icons::load(dump);
        self.list_names = None;
        self.loaded = None;
        let items = (0..=count()).map(|n| self.garc.as_ref().and_then(|g| g.first_file(n)).and_then(|b| ItemData::from_bytes(b).ok())).collect();
        let rom_names = self.texts.romfs(texts::ENGLISH, texts::FIELDS[0].file);
        let names = (0..=count()).map(|n| rom_names.as_ref().and_then(|f| f.text(n)).unwrap_or_default()).collect();
        self.index = Some(Index { items, names });
        if self.garc.is_none() {
            self.status = Some((false, "The archive of the items is not open.".into()));
        }
    }

    /// Reads the data of the chosen item: the SD card first, then the romfs.
    fn load(&mut self, session: &Session) {
        self.loaded = Some(self.item);
        self.pockets = pockets::current(self.pocket_garc.as_ref(), session.sd.as_ref());
        self.pockets_baseline = self.pockets.clone();
        let found = self.current(session.sd.as_ref(), self.item);
        self.from_sd = self.is_custom() || session.sd.as_ref().is_some_and(|sd| sd.read(&data::sd_path(self.item)).is_some());
        if self.is_custom() {
            // A new item shows the picture of the item that it was copied from, until it has its own.
            let shown = self.store.find(self.item).map_or(0, |c| c.icon_item as usize);
            self.icons.set_fallback(self.item, shown);
        }
        match found {
            Some(item) => {
                self.baseline = Some(item.clone());
                self.data = Some(item);
                self.status = None;
            }
            None => {
                self.data = None;
                self.baseline = None;
                self.status = Some((false, format!("The file {} is missing.", self.item)));
            }
        }
    }

    /// The data of an item as the user has it: the SD card first, then the romfs.
    fn current(&self, sd: Option<&gen6_core::SdCard>, item: usize) -> Option<ItemData> {
        if item >= gen6_core::custom_item::FIRST_ID {
            return self.store.find(item).map(|c| c.data.clone());
        }
        let on_card = sd.and_then(|sd| sd.read(&data::sd_path(item))).and_then(|b| ItemData::from_bytes(&b).ok());
        on_card.or_else(|| self.garc.as_ref().and_then(|g| g.first_file(item)).and_then(|b| ItemData::from_bytes(b).ok()))
    }

    /// True when the open item is a new item of the user (not an item of the game).
    fn is_custom(&self) -> bool {
        self.item >= gen6_core::custom_item::FIRST_ID
    }

    /// The highest number that the list shows: the last item of the game, or the last new item.
    fn last_item(&self) -> usize {
        self.store.ids().into_iter().max().unwrap_or(count()).max(count())
    }

    /// Makes a new item that starts with the data of the open item (the same price, pocket, effects...). The item is then edited
    /// like the other items.
    fn add_item(&mut self, session: &Session) {
        let template = self.data.clone();
        let shown = if self.is_custom() { self.store.find(self.item).map_or(0, |c| c.icon_item) } else { self.item as u16 };
        match self.store.add(template.as_ref().map(|data| (data, shown))) {
            Ok(id) => {
                self.item = id;
                self.loaded = None;
                self.status = Some((true, format!("The new item {id} starts like the item that was open. Change its name and its icon in the page.")));
                let _ = session;
            }
            Err(message) => self.status = Some((false, message)),
        }
    }

    /// Deletes the open item when it is a new item.
    fn delete_item(&mut self, session: &Session) {
        let Some(sd) = session.sd.as_ref() else { return };
        if !self.is_custom() {
            return;
        }
        let id = self.item;
        match self.store.delete(sd, id) {
            Ok(()) => {
                self.icons.forget_custom(id);
                self.item = 1;
                self.loaded = None;
                self.list_names = None;
                self.status = Some((true, format!("The new item {id} was deleted.")));
                gen6_core::content_removed();
            }
            Err(message) => self.status = Some((false, message)),
        }
    }

    /// The names of all the items for the list, read once.
    fn names(&mut self, session: &Session) -> Vec<String> {
        if self.list_names.is_none() {
            let sd = session.sd.as_ref();
            let names = (0..=count()).map(|n| self.texts.name(sd, n)).collect();
            self.list_names = Some(names);
        }
        self.list_names.clone().unwrap_or_default()
    }

    /// The reactions of a held item of the game: the code of the game as rules, or why there are none (see
    /// `gen6_rules::game_files`).
    fn game_reactions_tab(&mut self, ui: &mut egui::Ui, session: &Session) {
        let id = self.item as u16;
        let preset = gen6_rules::presets::game_item_rules(id);
        let reason = gen6_rules::reasons::item_reason(id);
        if let Some(status) = gen6_rules::game_files::reactions_tab(ui, &mut self.game_rules, &mut self.draft, id, preset, &reason, session.sd.as_ref()) {
            self.status = Some(status);
        }
    }

    /// Writes the data and the texts on the SD card, and tells the plugin.
    fn save(&mut self, session: &Session) {
        let Some(sd) = session.sd.as_ref() else { return };
        let mut result: Result<(), String> = Ok(());
        if self.is_custom() {
            // A new item keeps its data in its own file, with its texts and its reactions.
            if let (Some(data), Some(entry)) = (&self.data, self.store.find_mut(self.item)) {
                entry.data = data.clone();
            }
            result = self.store.save(sd).map(|_| ());
        } else if let Some(item) = &self.data {
            if self.baseline.as_ref() != Some(item) {
                let path = data::sd_path(self.item);
                result = sd.write(&path, &item.to_bytes()).and_then(|_| sd.mark_changed(&path));
            }
        }
        if result.is_ok() {
            result = self.game_rules.save(sd).map(|_| ());
        }
        if result.is_ok() && self.pockets != self.pockets_baseline {
            result = pockets::write(sd, &self.pockets);
        }
        if result.is_ok() {
            result = self.texts.save(sd).map(|_| ());
        }
        if result.is_ok() {
            result = self.icons.save(sd);
        }
        match result {
            Ok(()) => {
                self.baseline = self.data.clone();
                self.pockets_baseline = self.pockets.clone();
                self.from_sd = true;
                self.list_names = None;
                self.status = Some((true, format!("Saved item {}. The files are on the SD card.", self.item)));
            }
            Err(message) => self.status = Some((false, message)),
        }
    }

    /// True when something changed and was not saved.
    fn dirty(&self) -> bool {
        self.data != self.baseline || self.pockets != self.pockets_baseline || self.texts.changed() || self.icons.changed() || self.store.changed() || self.game_rules.changed()
    }

    /// The rows of the item list: the names as the user has them, with the price and the pocket of the romfs.
    fn menu_rows(&mut self, session: &Session) -> Vec<gen6_ui::item_menu::Row> {
        let names = self.names(session);
        let mut rows: Vec<gen6_ui::item_menu::Row> = (0..=count())
            .map(|n| {
                let item = self.index.as_ref().and_then(|i| i.items.get(n)).and_then(|i| i.as_ref());
                gen6_ui::item_menu::Row { name: if n == 0 { "None".to_string() } else { names.get(n).cloned().unwrap_or_default() }, pocket: item.and_then(|i| i.get("pocket")).unwrap_or(0) as u8, price: item.and_then(|i| i.get("price")).unwrap_or(0) as u32 * 10, modified: false }
            })
            .collect();
        let changed = self.modified_items(session);
        let with_rules = self.game_rules.ids();
        for (item, row) in rows.iter_mut().enumerate() {
            row.modified = changed.contains(&item) || with_rules.contains(&(item as u16));
        }
        // The new items come after the items of the game, at their numbers: a number between is a row without a name that the list skips.
        if let Some(last) = self.store.ids().into_iter().max() {
            rows.resize(last + 1, gen6_ui::item_menu::Row::default());
            for id in self.store.ids() {
                if let Some(entry) = self.store.find(id) {
                    rows[id] = gen6_ui::item_menu::Row { name: entry.names[custom::ENGLISH].clone(), pocket: entry.data.get("pocket").unwrap_or(0) as u8, price: entry.data.get("price").unwrap_or(0) as u32 * 10, modified: false };
                }
            }
        }
        rows
    }

    /// The items whose data or texts are not the same as in the game (the files of the SD card compared with the romfs).
    fn modified_items(&mut self, session: &Session) -> std::collections::HashSet<usize> {
        let Some(sd) = session.sd.as_ref() else { return Default::default() };
        let (garc, texts) = (&self.garc, &self.texts);
        self.modified
            .get(|| {
                let romfs = |name: &str| name.parse::<usize>().ok().and_then(|item| garc.as_ref()?.first_file(item)).map(|bytes| bytes.to_vec());
                let mut set: std::collections::HashSet<usize> = gen6_core::modified::changed_files(sd, data::SD_FOLDER, &romfs).iter().filter_map(|name| name.parse().ok()).collect();
                let files: Vec<usize> = texts::FIELDS.iter().map(|field| field.file).collect();
                set.extend(gen6_core::modified::changed_text_lines(sd, &files, &|language, file| texts.romfs(language, file)));
                set
            })
            .clone()
    }

    /// The picker, the buttons and the state.
    fn top_bar(&mut self, ui: &mut egui::Ui, session: &Session) {
        let before = self.item;
        let mut reset_more = false;
        let mut export = false;
        let mut import = false;
        let mut add = false;
        let mut delete = false;
        widget::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let rows = self.menu_rows(session);
                let icons = &mut self.icons;
                let mut chosen = self.item;
                gen6_ui::item_menu::item_menu(ui, "item_menu", &mut chosen, 260.0, &rows, &mut |ctx, n| icons.texture(ctx, n), false);
                self.item = chosen.clamp(1, self.last_item());
                if self.is_custom() {
                    ui.label(widget::hint("new item"));
                }
                let has_card = session.sd.is_some() && self.garc.is_some();
                let own = self.is_custom();
                let clicks = widget::action_bar(
                    ui,
                    widget::ActionBar {
                        new: Some(("+ New item", has_card)),
                        delete: Some(has_card && own),
                        export: Some(self.garc.is_some()),
                        import: Some(has_card),
                        reset: Some(has_card && !own),
                        notes: widget::ActionNotes {
                            new: "Adds an item that starts like this one (the same data). Then you change it like the other items.",
                            delete: "Deletes this new item.",
                            export: "Writes the CSV files of all the items.",
                            import: "Reads the CSV files of all the items.",
                            reset: "Reset one item or all the items, for the parts that you choose.",
                        },
                        all: false,
                    },
                );
                (add, delete, export, import, reset_more) = (clicks.new, clicks.delete, clicks.export, clicks.import, clicks.reset);
                self.history.buttons(ui, self.loaded.is_some() && self.data.is_some());
                if self.data.is_some() && self.dirty() {
                    widget::badge(ui, "Not saved", color::amber());
                } else if self.from_sd || self.texts.from_card() || self.icons.from_card() {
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
            self.add_item(session);
        }
        if delete {
            self.delete_item(session);
        }
        if self.item != before {
            if self.data.is_some() && self.data != self.baseline {
                // The data of the open item would be lost: the window asks first.
                self.pending_open = Some(self.item);
                self.item = before;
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

    /// The data of the open item as the game has it. None for a new item of the user.
    fn game(&self) -> Option<&ItemData> {
        if self.is_custom() {
            return None;
        }
        self.index.as_ref()?.items.get(self.item)?.as_ref()
    }

    /// True when one of the fields `keys` is not as in the game.
    fn changed(&self, item: &ItemData, keys: &[&str]) -> bool {
        self.game().is_some_and(|game| keys.iter().any(|k| Self::def(k).get(&game.bytes) != Self::def(k).get(&item.bytes)))
    }

    /// Puts back the values of the game in the fields `keys`.
    fn put_back(&self, item: &mut ItemData, keys: &[&str]) {
        if let Some(game) = self.game() {
            for k in keys {
                let def = Self::def(k);
                def.set(&mut item.bytes, def.get(&game.bytes));
            }
        }
    }

    /// The name of a field with its note: what it means, how the game reads it, examples, and Bulbapedia. The name is blue when the
    /// field (and the fields `with`, that the same line shows) is not as in the game, and ↺ puts back the values of the game.
    fn label(&self, ui: &mut egui::Ui, item: &mut ItemData, def: &Def, with: &[&str]) {
        let current = self.item;
        let keys: Vec<&str> = std::iter::once(def.key).chain(with.iter().copied()).collect();
        let changed = self.changed(item, &keys);
        let back = ui
            .horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let (_, back) = widget::field_name(ui, def.label, changed);
                let info = if def.url.is_empty() { ui.label(egui::RichText::new("ℹ").color(color::ACCENT)) } else { ui.hyperlink_to("ℹ", def.url) };
                info.on_hover_ui(|ui| self.note(ui, item, def, current));
                back
            })
            .inner;
        if back {
            self.put_back(item, &keys);
        }
    }

    /// The text of the note of a field.
    fn note(&self, ui: &mut egui::Ui, item: &ItemData, def: &Def, current: usize) {
        ui.set_max_width(320.0);
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.label(egui::RichText::new(def.label).strong());
        ui.label(def.summary);
        ui.label(widget::hint(&format!("In the game: {}", def.code)));
        if let Some(index) = &self.index {
            let (shown, more) = index.examples(def, def.get(&item.bytes), current);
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
    fn line(&self, ui: &mut egui::Ui, item: &mut ItemData, key: &str, add: impl FnOnce(&mut egui::Ui, &mut i32, &Def)) {
        let def = Self::def(key);
        self.label(ui, item, def, &[]);
        ui.horizontal(|ui| {
            let mut value = def.get(&item.bytes);
            let before = value;
            add(ui, &mut value, def);
            if value != before {
                def.set(&mut item.bytes, value);
            }
        });
        ui.end_row();
    }

    /// A line with a bar and the number: for a value that has a usual range. The number can go beyond the bar.
    fn bar_line(&self, ui: &mut egui::Ui, item: &mut ItemData, key: &str, bar_min: i32, bar_max: i32) {
        let bar_width = (self.column - 250.0).clamp(50.0, 180.0);
        self.line(ui, item, key, |ui, value, def| {
            widget::value_bar_sized(ui, value, bar_min, bar_max, bar_width);
            widget::spin(ui, value, def.min() as f64, def.max() as f64);
        });
    }

    /// A line with a bar for an amount that makes its flag: the flag is on when the amount is not 0.
    fn amount_line(&self, ui: &mut egui::Ui, item: &mut ItemData, key: &str, flag: &str, bar_min: i32, bar_max: i32) {
        let before = Self::def(key).get(&item.bytes);
        self.bar_line(ui, item, key, bar_min, bar_max);
        let now = Self::def(key).get(&item.bytes);
        if now != before {
            Self::def(flag).set(&mut item.bytes, (now != 0) as i32);
        }
    }

    /// A number that is a code of the game, with some items that have it.
    fn code_line(&self, ui: &mut egui::Ui, item: &mut ItemData, key: &str) {
        self.line(ui, item, key, |ui, value, def| {
            widget::spin(ui, value, def.min() as f64, def.max() as f64);
            if let Some(index) = &self.index {
                let (shown, more) = index.examples(def, *value, self.item);
                if !shown.is_empty() {
                    let more = if more > 0 { format!(" +{more}") } else { String::new() };
                    widget::help(ui, &format!("Same value: {}{more}.", shown.join(", ")));
                }
            }
        });
    }

    /// A choice in a list of names.
    fn choice_line(&self, ui: &mut egui::Ui, item: &mut ItemData, key: &str, list: &[&str]) {
        self.line(ui, item, key, |ui, value, def| {
            let text = list.get(*value as usize).map_or_else(|| gen6_ui::picker::numbered(*value, list.len(), "Unknown"), |s| gen6_ui::picker::numbered(*value, list.len(), s));
            let combo = gen6_ui::menu::ComboBox::from_id_salt(def.key).selected_text(text).width(140.0).show_ui(ui, |ui| {
                for (place, name) in list.iter().enumerate() {
                    let row = widget::menu_row(ui, *value == place as i32, gen6_ui::picker::numbered(place, list.len(), name));
                    if row.clicked() {
                        *value = place as i32;
                    }
                }
            });
            focus_combo(ui, &combo.response, value, list.len() as i32 - 1);
        });
    }

    /// A row of pills for flags.
    fn chips(&self, ui: &mut egui::Ui, item: &mut ItemData, keys: &[&str]) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
            for key in keys {
                let def = Self::def(key);
                let mut on = def.get(&item.bytes) != 0;
                let response = widget::chip(ui, def.label, &mut on);
                response.on_hover_ui(|ui| self.note(ui, item, def, self.item));
                def.set(&mut item.bytes, on as i32);
                if widget::reset_mark(ui, self.changed(item, &[key])) {
                    self.put_back(item, &[key]);
                }
            }
        });
    }

    /// One column of cards.
    fn column_of(&mut self, ui: &mut egui::Ui, session: &Session, item: &mut ItemData, pockets_table: &mut [u8], cards: &[Card]) {
        ui.vertical(|ui| {
            ui.set_width(self.column);
            for &card in cards {
                match card {
                    Card::Texts => widget::card(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        self.texts_ui(ui, session);
                    }),
                    Card::Icon => self.icon_card(ui, session),
                    Card::Data(group) => self.group(ui, item, pockets_table, group),
                }
            }
        });
    }

    /// A card of a group: the title, what `add` draws, and the word "unused" for the fields of the group that no code reads.
    fn card(&self, ui: &mut egui::Ui, group: Group, add: impl FnOnce(&mut egui::Ui)) {
        widget::card(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(widget::title(group.title()));
            ui.add_space(4.0);
            add(ui);
            for unused in UNUSED.iter().filter(|u| u.show == Some(group)) {
                ui.horizontal(|ui| {
                    ui.label(widget::hint(unused.label));
                    ui.label(widget::hint("unused"));
                });
            }
        });
    }

    /// The group "Shop and Bag".
    fn shop_group(&self, ui: &mut egui::Ui, item: &mut ItemData) {
        self.card(ui, Group::Shop, |ui| {
            egui::Grid::new("item_shop").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                self.line(ui, item, "price", |ui, value, def| {
                    widget::spin(ui, value, def.min() as f64, def.max() as f64);
                    ui.label(widget::hint(&format!("× 10 = {}", *value * 10))).on_hover_text("The price in Poké Dollars.");
                });
                self.choice_line(ui, item, "pocket", &data::POCKETS);
                self.choice_line(ui, item, "category", &data::CATEGORIES);
                self.line(ui, item, "sort_number", |ui, value, def| {
                    widget::spin(ui, value, def.min() as f64, def.max() as f64);
                });
            });
            ui.add_space(6.0);
            self.chips(ui, item, &["key_item", "registrable"]);
        });
    }

    /// The group "Held item".
    fn held_group(&self, ui: &mut egui::Ui, item: &mut ItemData) {
        self.card(ui, Group::Held, |ui| {
            egui::Grid::new("item_held").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                self.code_line(ui, item, "hold_effect");
                self.bar_line(ui, item, "hold_power", 0, 100);
                self.code_line(ui, item, "fling_effect");
                self.bar_line(ui, item, "fling_power", 0, 130);
                self.bar_line(ui, item, "natural_gift_power", 0, 100);
                self.line(ui, item, "natural_gift_type", |ui, value, _| {
                    let mut kind = *value as u8;
                    type_picker(ui, "natural_gift_type", &mut kind);
                    *value = kind as i32;
                });
            });
            ui.add_space(6.0);
            self.chips(ui, item, &["consumed"]);
        });
    }

    /// The group "Use".
    fn use_group(&self, ui: &mut egui::Ui, item: &mut ItemData, pockets_table: &mut [u8]) {
        let item_number = self.item;
        self.card(ui, Group::Use, |ui| {
            egui::Grid::new("item_use").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                self.code_line(ui, item, "field_use");
                self.choice_line(ui, item, "battle_use", &data::BATTLE_USES);
            });
            ui.add_space(6.0);
            self.chips(ui, item, &["use_on_pokemon", "keep_when_used"]);
            ui.add_space(8.0);
            if item_number >= gen6_core::custom_item::FIRST_ID {
                // The pockets of the battle Bag are in an archive with one byte for each item of the game.
                return;
            }
            let game_byte = self.pockets_game.get(item_number).copied();
            let byte = pockets_table.get(item_number).copied().unwrap_or(0);
            let changed = game_byte.is_some_and(|g| g != byte);
            let back = ui
                .horizontal(|ui| {
                    ui.label(egui::RichText::new("Pockets of the battle Bag").strong().color(if changed { color::ACCENT } else { ui.visuals().strong_text_color() }))
                        .on_hover_text("The game reads the battle pockets in their own archive (one byte for each item), not in the file of the item. An item can be in two pockets.");
                    widget::reset_mark(ui, changed)
                })
                .inner;
            if let (true, Some(game), Some(slot)) = (back, game_byte, pockets_table.get_mut(item_number)) {
                *slot = game;
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                let byte = pockets_table.get(item_number).copied().unwrap_or(0);
                let mut now = byte;
                for (bit, (name, text)) in pockets::BITS.iter().enumerate() {
                    let mut on = byte & (1 << bit) != 0;
                    widget::chip(ui, name, &mut on).on_hover_text(*text);
                    if on {
                        now |= 1 << bit;
                    } else {
                        now &= !(1 << bit);
                    }
                }
                if now != byte {
                    if let Some(slot) = pockets_table.get_mut(item_number) {
                        *slot = now;
                    }
                }
            });
        });
    }

    /// The group "Effects on a Pokémon".
    fn effects_group(&self, ui: &mut egui::Ui, item: &mut ItemData) {
        self.card(ui, Group::Effects, |ui| {
            ui.label(egui::RichText::new("Cures").strong());
            self.chips(ui, item, &["cure_sleep", "cure_poison", "cure_burn", "cure_freeze", "cure_paralysis", "cure_confusion", "cure_infatuation"]);
            ui.add_space(6.0);
            ui.label(egui::RichText::new("Also").strong());
            self.chips(ui, item, &["revive", "revive_all", "level_up", "evolve", "pp_up", "pp_max", "guard_stat_stages"]);
            ui.add_space(8.0);
            ui.label(egui::RichText::new("Stat stages in battle").strong());
            egui::Grid::new("item_stages").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                for key in ["raise_attack", "raise_defense", "raise_sp_atk", "raise_sp_def", "raise_speed", "raise_accuracy"] {
                    self.bar_line(ui, item, key, 0, 6);
                }
                self.bar_line(ui, item, "raise_critical", 0, 3);
            });
            ui.add_space(8.0);
            ui.label(egui::RichText::new("Restores").strong());
            egui::Grid::new("item_restore").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                self.hp_line(ui, item);
                self.pp_line(ui, item);
            });
        });
    }

    /// The line of the HP that the item restores: the pill, the bar, the number and what the number means.
    fn hp_line(&self, ui: &mut egui::Ui, item: &mut ItemData) {
        let hp = Self::def("hp_restore");
        let flag = Self::def("restore_hp");
        self.label(ui, item, hp, &["restore_hp"]);
        ui.horizontal(|ui| {
            let mut on = flag.get(&item.bytes) != 0;
            widget::chip(ui, "On", &mut on).on_hover_text("The item restores HP.");
            flag.set(&mut item.bytes, on as i32);
            let mut value = hp.get(&item.bytes);
            let before = value;
            if self.column >= WIDE_COLUMN {
                widget::value_bar_sized(ui, &mut value, 0, 200, (self.column - 300.0).clamp(50.0, 180.0));
            }
            widget::spin(ui, &mut value, hp.min() as f64, hp.max() as f64);
            ui.label(widget::hint(match value {
                255 => "all the HP",
                254 => "half the HP",
                253 => "a quarter of the HP",
                _ => "HP",
            }));
            if value != before {
                hp.set(&mut item.bytes, value);
            }
        });
        ui.end_row();
    }

    /// The line of the PP that the item restores: one move or all the moves, the bar and the number.
    fn pp_line(&self, ui: &mut egui::Ui, item: &mut ItemData) {
        const MODES: [&str; 3] = ["No PP", "One move", "All moves"];
        let pp = Self::def("pp_restore");
        self.label(ui, item, pp, &["restore_pp", "restore_all_pp"]);
        ui.horizontal(|ui| {
            let mode = if Self::def("restore_all_pp").get(&item.bytes) != 0 { 2 } else { Self::def("restore_pp").get(&item.bytes) as usize };
            let mut chosen = mode;
            let combo = gen6_ui::menu::ComboBox::from_id_salt("pp_mode").selected_text(MODES[mode]).width(80.0).show_ui(ui, |ui| {
                for (place, name) in MODES.iter().enumerate() {
                    let row = widget::menu_row(ui, chosen == place, *name);
                    if row.clicked() {
                        chosen = place;
                    }
                }
            });
            let mut stepped = chosen as i32;
            focus_combo(ui, &combo.response, &mut stepped, MODES.len() as i32 - 1);
            chosen = stepped as usize;
            if chosen != mode {
                Self::def("restore_pp").set(&mut item.bytes, (chosen == 1) as i32);
                Self::def("restore_all_pp").set(&mut item.bytes, (chosen == 2) as i32);
            }
            let mut value = pp.get(&item.bytes);
            let before = value;
            if self.column >= WIDE_COLUMN {
                widget::value_bar_sized(ui, &mut value, 0, 20, (self.column - 300.0).clamp(50.0, 180.0));
            }
            widget::spin(ui, &mut value, pp.min() as f64, pp.max() as f64);
            ui.label(widget::hint(if value == 127 { "all the PP" } else { "PP" }));
            if value != before {
                pp.set(&mut item.bytes, value);
            }
        });
        ui.end_row();
    }

    /// The group "Effort values".
    fn ev_group(&self, ui: &mut egui::Ui, item: &mut ItemData) {
        self.card(ui, Group::Evs, |ui| {
            egui::Grid::new("item_evs").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                for (value, flag) in [("ev_hp_value", "ev_hp"), ("ev_attack_value", "ev_attack"), ("ev_defense_value", "ev_defense"), ("ev_sp_atk_value", "ev_sp_atk"), ("ev_sp_def_value", "ev_sp_def"), ("ev_speed_value", "ev_speed")] {
                    self.amount_line(ui, item, value, flag, -30, 30);
                }
            });
            ui.add_space(6.0);
            self.chips(ui, item, &["ev_limit_control"]);
        });
    }

    /// The group "Friendship".
    fn friendship_group(&self, ui: &mut egui::Ui, item: &mut ItemData) {
        self.card(ui, Group::Friendship, |ui| {
            egui::Grid::new("item_friendship").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                for (value, flag) in [("friendship_1_value", "friendship_1"), ("friendship_2_value", "friendship_2"), ("friendship_3_value", "friendship_3")] {
                    self.amount_line(ui, item, value, flag, -20, 20);
                }
            });
        });
    }

    /// One group, drawn in its card.
    fn group(&self, ui: &mut egui::Ui, item: &mut ItemData, pockets_table: &mut [u8], group: Group) {
        match group {
            Group::Shop => self.shop_group(ui, item),
            Group::Held => self.held_group(ui, item),
            Group::Use => self.use_group(ui, item, pockets_table),
            Group::Effects => self.effects_group(ui, item),
            Group::Evs => self.ev_group(ui, item),
            Group::Friendship => self.friendship_group(ui, item),
        }
    }

    /// The texts of the open item: a new item keeps them in its own file.
    fn texts_ui(&mut self, ui: &mut egui::Ui, session: &Session) {
        let id = self.item;
        ui.horizontal(|ui| {
            ui.label("Language").on_hover_text("The language of the texts that the page shows and changes.");
            if self.store.find(id).is_some() {
                gen6_ui::language::menu(ui, "item_new_language", &mut self.custom_language, None);
            } else {
                gen6_ui::language::menu(ui, "item_text_language", &mut self.texts.language, None);
            }
        });
        if let Some(entry) = self.store.find_mut(id) {
            let mut language = self.custom_language;
            custom::texts_ui(ui, entry, &mut language);
            self.custom_language = language;
        } else {
            self.texts.compact_ui(ui, session.sd.as_ref(), id);
        }
    }

    /// The reactions of the open item: a new item keeps them in its own file.
    fn reactions_ui(&mut self, ui: &mut egui::Ui, session: &Session) {
        match self.store.find_mut(self.item) {
            Some(entry) => custom::reactions_ui(ui, entry),
            None => self.game_reactions_tab(ui, session),
        }
    }

    /// The page: columns of cards, as many as the window has room for. The reactions are under the first two columns, which
    /// are short: they can grow there and stay in sight.
    fn page_view(&mut self, ui: &mut egui::Ui, session: &Session) {
        use Card::{Data, Icon, Texts};
        let Some(mut item) = self.data.take() else { return };
        let mut pockets_table = std::mem::take(&mut self.pockets);
        egui::ScrollArea::vertical().id_salt("item_page").auto_shrink([false, false]).show(ui, |ui| {
            let room = ui.available_width();
            let columns = (((room + GAP) / (COLUMN_MIN + GAP)).floor() as usize).clamp(1, 4);
            self.column = ((room - (columns - 1) as f32 * GAP) / columns as f32).floor().min(COLUMN_MAX);
            // The columns that have the reactions under them, then the other ones.
            let (first, others): (&[&[Card]], &[&[Card]]) = match columns {
                4 => (&[&[Texts, Data(Group::Friendship)], &[Icon, Data(Group::Use)]], &[&[Data(Group::Shop), Data(Group::Effects)], &[Data(Group::Held), Data(Group::Evs)]]),
                3 => (&[&[Texts, Data(Group::Friendship), Data(Group::Evs)], &[Icon, Data(Group::Use), Data(Group::Held)]], &[&[Data(Group::Shop), Data(Group::Effects)]]),
                2 => (&[&[Texts, Data(Group::Friendship), Data(Group::Held), Data(Group::Evs)], &[Icon, Data(Group::Use), Data(Group::Shop), Data(Group::Effects)]], &[]),
                _ => (&[&[Texts, Icon, Data(Group::Use), Data(Group::Friendship), Data(Group::Shop), Data(Group::Held), Data(Group::Effects), Data(Group::Evs)]], &[]),
            };
            let width = first.len() as f32 * self.column + (first.len() - 1) as f32 * GAP;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = GAP;
                        for column in first {
                            self.column_of(ui, session, &mut item, &mut pockets_table, column);
                        }
                    });
                    widget::card(ui, |ui| {
                        ui.set_width(width - 22.0);
                        ui.label(widget::title("Reactions"));
                        egui::ScrollArea::horizontal().id_salt("item_reactions").show(ui, |ui| self.reactions_ui(ui, session));
                    });
                });
                for column in others {
                    self.column_of(ui, session, &mut item, &mut pockets_table, column);
                }
            });
        });
        // A reset or an import reads the files again: the data of this frame is then forgotten.
        if self.loaded.is_some() {
            // Ctrl+Z and Ctrl+Y: the data and the battle pockets of the open item.
            let number = self.item;
            let mut state = (item, pockets_table.get(number).copied().map_or_else(Vec::new, |b| vec![b]));
            if self.history.track(ui, number as u64, &mut state) {
                if let (Some(&b), Some(slot)) = (state.1.first(), pockets_table.get_mut(number)) {
                    *slot = b;
                }
            }
            self.data = Some(state.0);
            self.pockets = pockets_table;
        }
    }
}

/// One card of the page.
#[derive(Clone, Copy)]
enum Card {
    Texts,
    Icon,
    Data(Group),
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

/// A picker of the type of Natural Gift: the icons of the 18 types, and "None" for the other values.
fn type_picker(ui: &mut egui::Ui, id: &str, value: &mut u8) {
    use gen6_species_base::battle_icons;
    let names = gen6_species_base::TYPE_NAMES;
    let has_icons = battle_icons::type_texture(ui.ctx(), 0).is_some();
    let text = match (*value < 18, has_icons) {
        (true, true) => String::new(),
        (true, false) => names[*value as usize].to_string(),
        _ => "None".to_string(),
    };
    let combo = gen6_ui::menu::ComboBox::from_id_salt(id).selected_text(text).width(battle_icons::ICON_SIZE.x + 12.0).show_ui(ui, |ui| {
        if gen6_ui::widget::menu_row(ui, *value >= 18, "None").clicked() {
            *value = 31;
        }
        let shown: Vec<usize> = (0..names.len()).filter(|&place| gen6_ui::menu::matches(ui, names[place])).collect();
        for row in shown.chunks(3) {
            ui.horizontal(|ui| {
                for &place in row {
                    let size = battle_icons::ICON_SIZE + egui::vec2(6.0, 4.0);
                    let response = gen6_ui::menu::entry(ui, names[place], *value == place as u8, |ui| {
                        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
                        if *value == place as u8 {
                            widget::glow(ui, rect, 5.0);
                        } else if response.hovered() {
                            ui.painter().rect_filled(rect, 4.0, color::muted().gamma_multiply(0.25));
                        }
                        if battle_icons::paint_type(ui.painter(), place as u8, rect.left_center() + egui::vec2(3.0, 0.0)).is_none() {
                            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, names[place], egui::FontId::proportional(12.0), color::text());
                        }
                        response
                    });
                    if response.is_some_and(|response| response.clicked()) {
                        *value = place as u8;
                    }
                }
            });
        }
    });
    let mut stepped = (*value).min(17) as i32;
    let before = stepped;
    focus_combo(ui, &combo.response, &mut stepped, 17);
    if stepped != before {
        *value = stepped as u8;
    }
    if *value < 18 && has_icons {
        let rect = combo.response.rect;
        battle_icons::paint_type(ui.painter(), *value, egui::pos2(rect.left() + 6.0, rect.center().y));
    }
}

impl Module for Item {
    fn save_changes(&mut self, _ctx: &egui::Context, session: &mut Session) {
        self.save(session);
    }

    fn discard_changes(&mut self) -> bool {
        let item = self.item;
        *self = Self::default();
        self.item = item;
        true
    }

    fn unsaved(&self) -> bool {
        self.data.is_some() && self.dirty()
    }

    fn title(&self) -> &str {
        "Item"
    }

    fn icon(&self) -> &str {
        "🎒"
    }

    fn entry(&self) -> Option<usize> {
        Some(self.item)
    }

    fn show_entry(&mut self, entry: usize) {
        if entry != self.item {
            self.item = entry;
            self.loaded = None;
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        widget::set_page_focus(ui.ctx(), session.focus_page);
        self.icon_editor_window(ui.ctx());
        widget::update_navigation(ui);
        ui.add_space(8.0);
        ui.heading("Item");
        ui.add_space(8.0);
        let (None, Some(dump)) = (session.missing(), session.dump.clone()) else {
            if let Some(message) = session.missing() {
                widget::missing_card(ui, message);
            }
            return;
        };
        if self.root.as_deref() != Some(dump.root()) {
            self.open(&dump);
        }
        // A new item that came from another page brings its picture.
        if self.store.ensure(session.sd.as_ref()) && !self.icons.changed() {
            self.icons_ready = false;
        }
        self.game_rules.ensure(session.sd.as_ref());
        if !self.icons_ready {
            self.icons.load_card(session.sd.as_ref());
            self.icons_ready = true;
        }
        self.icons.follow_card(session.sd.as_ref());
        if self.garc.is_some() && self.loaded != Some(self.item) {
            self.load(session);
        }
        let session: &Session = session;
        self.top_bar(ui, session);
        if let Some(target) = self.pending_open {
            let what = format!("the item {}", self.item);
            match widget::unsaved_window(ui.ctx(), &what) {
                Some(widget::Unsaved::Save) => {
                    self.save(session);
                    if self.data == self.baseline {
                        self.item = target;
                        self.loaded = None;
                    }
                    self.pending_open = None;
                }
                Some(widget::Unsaved::Discard) => {
                    self.item = target;
                    self.loaded = None;
                    self.pending_open = None;
                }
                Some(widget::Unsaved::Stay) => self.pending_open = None,
                None => {}
            }
        }
        self.reset_window(ui.ctx(), session);
        self.csv_windows(ui.ctx(), session);
        ui.add_space(8.0);
        if self.data.is_none() && self.loaded.is_some() {
            return;
        }
        self.page_view(ui, session);
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// With the dump of the game: the page draws for some items, with the texts, the reactions and the data, and the notes find their examples.
    #[test]
    fn the_page_draws_for_some_items() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let folder = std::env::temp_dir().join(format!("gen6_item_page_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut session = Session { dump: Some(Dump::open(&root).unwrap()), sd: Some(gen6_core::SdCard::open(folder.to_str().unwrap()).unwrap()), ..Session::default() };
        let mut page = Item::default();
        let ctx = egui::Context::default();
        let frame = |page: &mut Item, session: &mut Session| {
            let _ = ctx.run(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0))), ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, session));
            });
        };
        for (item, _tab) in [(1, 0), (17, 0), (50, 1), (775, 0), (1, 1)] {
            page.item = item;
            frame(&mut page, &mut session);
            frame(&mut page, &mut session);
        }
        assert!(page.data.is_some());
        let index = page.index.as_ref().unwrap();
        let hp = DEFS.iter().find(|d| d.key == "hp_restore").unwrap();
        let (shown, more) = index.examples(hp, 20, 17);
        assert!(!shown.is_empty() && shown.len() + more > 1, "other items restore 20 HP");
        let _ = std::fs::remove_dir_all(&folder);
    }
}

#[cfg(test)]
mod add_test {
    use super::*;

    /// With the dump of the game: a new item is added from the open item, edited in the same page, saved, and found by another
    /// page; it is deleted.
    #[test]
    fn a_new_item_is_made_and_edited_like_the_others() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let folder = std::env::temp_dir().join(format!("gen6_item_add_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut session = Session { dump: Some(Dump::open(&root).unwrap()), sd: Some(gen6_core::SdCard::open(folder.to_str().unwrap()).unwrap()), ..Session::default() };
        let mut page = Item::default();
        let ctx = egui::Context::default();
        let frame = |page: &mut Item, session: &mut Session| {
            let _ = ctx.run(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0))), ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, session));
            });
        };
        page.item = 17;
        frame(&mut page, &mut session);
        frame(&mut page, &mut session);
        let potion_price = page.data.as_ref().unwrap().get("price").unwrap();
        page.add_item(&session);
        assert_eq!(page.item, 900);
        for _ in [0, 1, 2] {
            frame(&mut page, &mut session);
            frame(&mut page, &mut session);
        }
        // The new item starts with the data of the Potion, and shows its picture.
        assert_eq!(page.data.as_ref().unwrap().get("price"), Some(potion_price));
        assert!(page.icons.rgba(900).is_some());
        // It is edited like the others: a field of the data, then Save.
        page.data.as_mut().unwrap().set("price", 77);
        page.save(&session);
        assert!(matches!(page.status, Some((true, _))), "{:?}", page.status);
        let mut other = Item::default();
        other.item = 900;
        frame(&mut other, &mut session);
        frame(&mut other, &mut session);
        assert_eq!(other.data.as_ref().unwrap().get("price"), Some(77));
        let rows = other.menu_rows(&session);
        assert_eq!(rows[900].name, "New item");
        assert!(rows[800].name.is_empty());
        other.delete_item(&session);
        assert!(other.store.find(900).is_none() && session.sd.as_ref().unwrap().read("item/custom/900.bin").is_none());
        let _ = std::fs::remove_dir_all(&folder);
    }
}

#[cfg(test)]
mod game_rules_test {
    use super::*;

    fn draw(page: &mut Item, session: &Session) {
        let ctx = egui::Context::default();
        for _ in 0..2 {
            let _ = ctx.run(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0))), ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| page.game_reactions_tab(ui, session));
            });
        }
    }

    /// The reaction of the game shows as rules and changes nothing; the first change puts the rules in the list to save.
    #[test]
    fn a_game_item_reaction_goes_to_the_store_at_the_first_change() {
        let session = Session::default();
        let mut page = Item { item: 234, ..Item::default() };
        draw(&mut page, &session);
        assert!(!page.game_rules.changed(), "drawing the reaction of the game changes nothing");
        assert_eq!(page.draft.as_ref().map(|d| d.1.clone()), gen6_rules::presets::game_item_rules(234));
        page.draft.as_mut().unwrap().1[0].actions[0].a = 12;
        draw(&mut page, &session);
        assert!(page.game_rules.changed() && page.draft.is_none());
        assert_eq!(page.game_rules.ids(), vec![234]);
        // An item without rules of the game (Choice Band) shows no rules.
        page.item = 220;
        draw(&mut page, &session);
        assert!(page.draft.is_none());
    }
}
