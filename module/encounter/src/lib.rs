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

//! The Encounter page: the wild Pokémon of each map, place by place, and the screen of the DexNav.
//!
//! The user chooses a map in a menu, then a kind of place (the grass, the water, the fishing rods, the hordes...), and gives a Pokémon, a form
//! and two levels to each place of the table. The page shows the chance that the game gives to each place. The table goes in the file of the map
//! on the SD card (`overworld/zone/<map>.bin`, with the events that the World page wrote), and the game reads it instead of its own.
//! The DexNav shows the same table.

pub mod data;
pub mod dexnav;
mod navi_parts;
mod navi_view;

use data::{methods, Encounter, RateKind, Slot, Zones};
use gen6_species_base::{form_key, from_form_key, species_form_name, SpeciesIcons};
use gen6_ui::picker::{picker, Group};
use gen6_ui::theme::color;
use gen6_ui::{egui, widget, Module, Session};
use std::path::PathBuf;

/// The tabs after the kinds of places: the summary, then the DexNav.
fn summary_at() -> usize {
    methods().len()
}

fn dexnav_at() -> usize {
    summary_at() + 1
}


/// The Encounter page.
pub struct EncounterPage {
    /// The window of the button Reset.
    reset_open: bool,
    zones: Option<Zones>,
    opened_for: Option<(PathBuf, PathBuf)>,
    error: Option<String>,
    /// The name of each map, with a number when two maps have the same name.
    names: Vec<String>,
    /// The maps that have a table in the game.
    with_table: Vec<usize>,
    /// The maps whose table is not the one of the game.
    changed: Vec<usize>,
    zone: usize,
    /// The table of the map that is open, and the table that is saved (on the SD card or in the game).
    table: Option<Encounter>,
    saved: Option<Encounter>,
    from_sd: bool,
    tab: usize,
    /// The table of the open map as the game has it, to show the places that are not as in the game.
    game: Option<Encounter>,
    /// Undo and redo of the table of the open map.
    history: gen6_ui::history::History<Option<Encounter>>,
    status: Option<(bool, String)>,
    icons: SpeciesIcons,
    /// The Pokémon for the button "Fill the table".
    /// The Pokémon of "Fill every place with": a species and a form (see `form_key`).
    fill_species: u16,
    fill_levels: (u8, u8),
    /// The map to open when the user agrees to lose the changes.
    pending: Option<usize>,
    /// The map that the pages of the maps share.
    shared_map: widget::SharedMap,
    navi: navi_view::NaviView,
}

impl Default for EncounterPage {
    fn default() -> Self {
        EncounterPage {
            reset_open: false,
            zones: None,
            opened_for: None,
            error: None,
            names: Vec::new(),
            with_table: Vec::new(),
            changed: Vec::new(),
            zone: 0,
            table: None,
            saved: None,
            from_sd: false,
            tab: 0,
            game: None,
            history: Default::default(),
            status: None,
            icons: SpeciesIcons::default(),
            fill_species: form_key(1, 0),
            fill_levels: (5, 5),
            pending: None,
            shared_map: Default::default(),
            navi: navi_view::NaviView::default(),
        }
    }
}

/// The names of the maps: two maps with the same name get a number.
fn map_names(count: usize) -> Vec<String> {
    let name_of = |zone: usize| gen6_overworld::names::map_label(zone);
    let mut total: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for zone in 0..count {
        *total.entry(name_of(zone)).or_default() += 1;
    }
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    (0..count)
        .map(|zone| {
            let name = name_of(zone);
            if total[&name] > 1 {
                let nth = seen.entry(name.clone()).or_default();
                *nth += 1;
                format!("{name} ({nth})")
            } else {
                name
            }
        })
        .collect()
}

/// The name of a species and a form in the menus ("#0479 Rotom-Heat").
fn pokemon_label(species: u16, form: u8) -> String {
    match species {
        0 => "No Pokémon".to_string(),
        n => format!("#{:03} {}", n, species_form_name(n as usize, form as usize)),
    }
}

impl EncounterPage {
    fn open(&mut self, session: &Session) {
        self.error = None;
        self.zones = None;
        self.table = None;
        self.saved = None;
        self.history.clear();
        let (Some(dump), Some(sd)) = (session.dump.as_ref(), session.sd.as_ref()) else {
            self.opened_for = session.dump.as_ref().map(|d| (d.root().to_path_buf(), PathBuf::new()));
            if let Some(dump) = session.dump.as_ref() {
                self.icons.open(dump);
            }
            return;
        };
        self.opened_for = Some((dump.root().to_path_buf(), sd.root().to_path_buf()));
        self.icons.open(dump);
        match Zones::open(dump, &sd.overworld_folder()) {
            Ok(zones) => {
                self.names = map_names(zones.game_count());
                let (with_table, changed) = zones.with_tables();
                self.with_table = with_table;
                self.changed = changed;
                self.zones = Some(zones);
                let first = self.with_table.first().copied().unwrap_or(0);
                self.load(first);
            }
            Err(message) => self.error = Some(message),
        }
    }

    /// The name of a map in the menus.
    fn name_of(&self, zone: usize) -> String {
        self.names.get(zone).cloned().unwrap_or_else(|| gen6_overworld::names::map_label(zone))
    }

    /// True for a map of the game, and for a map that Gen6 Studio made.
    fn knows(&self, zone: usize) -> bool {
        zone < self.names.len() || self.zones.as_ref().is_some_and(|zones| zones.made_maps().contains(&zone))
    }

    /// Opens the table of a map.
    fn load(&mut self, zone: usize) {
        let Some(zones) = self.zones.as_ref() else { return };
        self.zone = zone;
        self.history.clear();
        self.game = zones.game_table(zone).ok().flatten();
        match zones.pack(zone).and_then(|pack| zones.table(zone).map(|table| (table, pack.from_sd))) {
            Ok((table, from_sd)) => {
                self.table = table.clone();
                self.saved = table;
                self.from_sd = from_sd;
            }
            Err(message) => {
                self.table = None;
                self.saved = None;
                self.status = Some((false, message));
            }
        }
    }

    fn dirty(&self) -> bool {
        self.table != self.saved
    }

    fn save(&mut self, session: &Session) {
        let (Some(zones), Some(table)) = (self.zones.as_ref(), self.table.as_ref()) else { return };
        match zones.write(self.zone, table) {
            Ok(size) => {
                if let Some(sd) = session.sd.as_ref() {
                    let _ = sd.mark_changed(&format!("overworld/zone/{}.bin", self.zone));
                }
                self.saved = self.table.clone();
                self.from_sd = true;
                self.refresh_changed();
                self.status = Some((true, format!("Saved ({size} bytes). Leave and enter the map to see the new Pokémon, or turn on \"Reload the map after a change\" in Features.")));
            }
            Err(message) => self.status = Some((false, message)),
        }
    }

    fn reset(&mut self, session: &Session) {
        let Some(zones) = self.zones.as_ref() else { return };
        match zones.reset(self.zone) {
            Ok(()) => {
                if let Some(sd) = session.sd.as_ref() {
                    let _ = sd.mark_changed(&format!("overworld/zone/{}.bin", self.zone));
                }
                let zone = self.zone;
                self.refresh_changed();
                self.load(zone);
                self.status = Some((true, if self.game.is_some() { "The wild Pokémon of the game are back." } else { "The map has no wild Pokémon, as in the game." }.to_string()));
            }
            Err(message) => self.status = Some((false, message)),
        }
    }

    fn refresh_changed(&mut self) {
        if let Some(zones) = self.zones.as_ref() {
            self.changed = zones.with_tables().1;
        }
    }

    /// Changes the table of the open map through `edit` (the history of the page sees the change).
    fn change(&mut self, edit: impl FnOnce(&mut Encounter)) {
        if let Some(table) = self.table.as_mut() {
            edit(table);
        }
    }

    fn tool_bar(&mut self, ui: &mut egui::Ui, session: &Session) {
        let dirty = self.dirty();
        widget::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(widget::hint("Map"));
                let shown = self.name_of(self.zone);
                let made = self.zones.as_ref().map(Zones::made_maps).unwrap_or_default();
                let mut value = self.zone as u16;
                let with_table = self.with_table.clone();
                let changed = self.changed.clone();
                let names = self.names.clone();
                let picked = picker(ui, "encounter_map", &shown, 360.0, &mut value, None, || {
                    let entry = |zone: usize| (zone as u16, names.get(zone).cloned().unwrap_or_else(|| gen6_overworld::names::map_label(zone)));
                    let mut groups = Vec::new();
                    if !made.is_empty() {
                        groups.push(Group { title: "Made by you".to_string(), entries: made.iter().map(|&z| entry(z)).collect() });
                    }
                    if !changed.is_empty() {
                        groups.push(Group { title: "Changed by you".to_string(), entries: changed.iter().map(|&z| entry(z)).collect() });
                    }
                    groups.push(Group { title: "With wild Pokémon".to_string(), entries: with_table.iter().map(|&z| entry(z)).collect() });
                    let others: Vec<(u16, String)> = (0..names.len()).filter(|z| !with_table.contains(z)).map(entry).collect();
                    groups.push(Group { title: "Without wild Pokémon in the game".to_string(), entries: others });
                    groups
                });
                if picked && value as usize != self.zone && self.knows(value as usize) {
                    if dirty {
                        self.pending = Some(value as usize);
                    } else {
                        self.load(value as usize);
                    }
                }
                let has_card = session.sd.is_some();
                let clicks = widget::action_bar(ui, widget::ActionBar { export: Some(self.table.is_some()), import: Some(true), reset: Some(has_card && self.from_sd && self.zone < self.names.len()), ..Default::default() });
                self.history.buttons(ui, self.tab != dexnav_at() && self.table.is_some());
                if clicks.export {
                    self.export_csv();
                }
                if clicks.import {
                    self.import_csv();
                }
                self.reset_open |= clicks.reset;
                if dirty {
                    widget::badge(ui, "Not saved", color::amber());
                } else if self.from_sd {
                    widget::badge(ui, "From the SD card", color::TEAL);
                } else {
                    widget::badge(ui, "From the romfs", color::GREEN);
                }
            });
            if session.sd.is_none() {
                ui.label(widget::hint("Choose the SD card on the Home page to save."));
            }
            if let Some((good, message)) = &self.status {
                ui.label(egui::RichText::new(message).color(if *good { color::GREEN } else { color::ROSE }));
            }
        });
    }

    /// Writes the table of the open map as a CSV file that the user chooses.
    fn export_csv(&mut self) {
        let Some(table) = self.table.as_ref() else { return };
        let name = format!("wild_{}.csv", self.zone);
        let Some(path) = gen6_ui::dialog::FileDialog::new().set_title("Export the wild Pokémon").set_file_name(name).add_filter("CSV", &["csv"]).save_file() else { return };
        self.status = Some(match std::fs::write(&path, table.to_csv()) {
            Ok(()) => (true, format!("Exported to {}.", path.display())),
            Err(e) => (false, format!("{}: {e}", path.display())),
        });
    }

    /// Reads a CSV file of the wild Pokémon in place of the table of the open map. Save writes it.
    fn import_csv(&mut self) {
        let Some(path) = gen6_ui::dialog::FileDialog::new().set_title("Import the wild Pokémon").add_filter("CSV", &["csv"]).pick_file() else { return };
        let base = self.table.clone().unwrap_or_default();
        self.status = Some(match std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display())).and_then(|text| data::Encounter::from_csv(&text, &base)) {
            Ok(table) => {
                self.table = Some(table);
                (true, "Imported.".to_string())
            }
            Err(message) => (false, message),
        });
    }

    /// The window of the button Reset: the table of the game comes back for the open map.
    fn reset_dialog(&mut self, ctx: &egui::Context, session: &Session) {
        let what = format!("The wild Pokémon of {}", self.name_of(self.zone));
        if widget::reset_window(ctx, &mut self.reset_open, &what, &mut []) {
            self.reset(session);
        }
    }

    /// Writes the table and opens the other map. The question comes only when the table cannot be written.
    fn pending_dialog(&mut self, ctx: &egui::Context, session: &Session) {
        let Some(target) = self.pending else { return };
        if session.sd.is_some() && !matches!(self.status, Some((false, _))) {
            self.save(session);
            if !self.dirty() {
                self.load(target);
                self.pending = None;
                return;
            }
        }
        let mut done = false;
        egui::Window::new("Changes that are not saved").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.label("The table of this map has changes that are not saved.");
            ui.horizontal(|ui| {
                if widget::button_styled(ui, egui::RichText::new("Save and go").color(color::WHITE), Some(color::ACCENT)) && session.sd.is_some() {
                    self.save(session);
                    self.load(target);
                    done = true;
                }
                if widget::button(ui, "Go without saving") {
                    self.load(target);
                    done = true;
                }
                if widget::button(ui, "Stay here") {
                    done = true;
                }
            });
        });
        if done {
            self.pending = None;
        }
    }

    fn kind_tabs(&mut self, ui: &mut egui::Ui) {
        // The kinds of places, then the two other tabs (see `summary_at` and `dexnav_at`).
        let kinds = methods();
        let mut names: Vec<&str> = kinds.iter().map(|method| method.name).chain(["Summary", "DexNav"]).collect();
        // X and Y have no DexNav: its tab, the last one, is left out.
        if gen6_core::game::Game::current().is_x_y() {
            names.pop();
        }
        // A kind of place that has wild Pokémon glows.
        let table = self.table.as_ref();
        widget::marked_tabs(ui, "encounter", &names, |place| kinds.get(place).zip(table).is_some_and(|(method, table)| table.rates[method.rate_at] > 0), &mut self.tab);
    }

    /// The rate of a kind of place: the chance of a meeting, or the table that the game uses.
    fn rate_row(&mut self, ui: &mut egui::Ui, method: &data::Method) {
        let Some(rate) = self.table.as_ref().map(|t| t.rates[method.rate_at]) else { return };
        let mut value = rate;
        let game_rate = self.game.as_ref().map(|g| g.rates[method.rate_at]);
        let mut back = false;
        ui.horizontal(|ui| match method.rate_kind() {
            RateKind::Chance => {
                ui.label(widget::hint("Chance of a meeting at each step (0 for no wild Pokémon here)"));
                widget::spin(ui, &mut value, 0.0, 100.0);
                if value > 0 {
                    ui.label(widget::hint("%"));
                }
                back = widget::reset_mark(ui, game_rate.is_some_and(|g| g != rate));
            }
            RateKind::Table(names) => {
                ui.label(widget::hint(if method.rate_at == 2 { "The game adds these places to" } else { "The rocks give" }));
                let mut choice = value as u16;
                let shown = if value == 0 { "Nothing".to_string() } else { gen6_ui::picker::numbered(value, names.len(), names.get(value as usize - 1).copied().unwrap_or("?")) };
                picker(ui, &format!("encounter_rate_{}", method.rate_at), &shown, 160.0, &mut choice, Some("Nothing"), || {
                    vec![Group { title: "Choice".to_string(), entries: names.iter().enumerate().map(|(i, n)| (i as u16 + 1, gen6_ui::picker::numbered(i + 1, names.len(), n))).collect() }]
                });
                value = choice.min(names.len() as u16) as u8;
                back = widget::reset_mark(ui, game_rate.is_some_and(|g| g != rate));
            }
        });
        if let (true, Some(game)) = (back, game_rate) {
            value = game;
        }
        if value != rate {
            self.change(|t| t.rates[method.rate_at] = value);
        }
    }

    fn method_tab(&mut self, ui: &mut egui::Ui, place: usize) {
        let Some(&method) = methods().get(place) else { return };
        ui.label(widget::hint(method.help));
        ui.add_space(4.0);
        self.rate_row(ui, &method);
        ui.add_space(6.0);
        let Some(table) = self.table.as_ref() else { return };
        if table.rates[method.rate_at] == 0 && table.places(&method).iter().all(|s| s.species == 0) {
            ui.label(widget::hint("No wild Pokémon here: give a rate above 0 to add some."));
        }
        // The places, with the chance of each one.
        let mut edits: Vec<(usize, Slot)> = Vec::new();
        let slots: Vec<Slot> = table.places(&method).to_vec();
        for (at, slot) in slots.iter().enumerate() {
            if method.group != method.count && at % method.group == 0 {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(format!("Horde {} — chance {} %", at / method.group + 1, method.chance(at / method.group))).strong());
            }
            let mut edited = *slot;
            let game_slot = self.game.as_ref().and_then(|g| g.places(&method).get(at).copied());
            let changed = game_slot.is_some_and(|g| g != *slot);
            ui.horizontal(|ui| {
                let chance = if method.group == method.count { format!("{:>3} %", method.chance(at)) } else { "     ".to_string() };
                let text = egui::RichText::new(chance).monospace();
                ui.add_sized([46.0, 22.0], egui::Label::new(if changed { text.color(color::ACCENT) } else { text }));
                // One menu for the species and the form: each form is a Pokémon of its own ("Rotom-Heat").
                let mut value = (edited.species as usize, edited.form as usize);
                if gen6_species::menus::pokemon_menu(ui, &format!("encounter_species_{place}_{at}"), &mut value, 260.0, None, Some("No Pokémon")) {
                    let (species, form) = value;
                    if species != edited.species as usize && species != 0 && edited.min_level == 0 {
                        edited.min_level = 5;
                        edited.max_level = 5;
                    }
                    edited.species = species as u16;
                    edited.form = form as u8;
                }
                if edited.species != 0 {
                    ui.label(widget::hint("Level"));
                    widget::spin(ui, &mut edited.min_level, 1.0, 100.0);
                    ui.label(widget::hint("to"));
                    widget::spin(ui, &mut edited.max_level, 1.0, 100.0);
                    if edited.max_level < edited.min_level {
                        if edited.min_level != slot.min_level {
                            edited.max_level = edited.min_level;
                        } else {
                            edited.min_level = edited.max_level;
                        }
                    }
                }
                if let (true, Some(game)) = (widget::reset_mark(ui, changed), game_slot) {
                    edited = game;
                }
            });
            if edited != *slot {
                edits.push((at, edited));
            }
        }
        if !edits.is_empty() {
            self.change(|t| {
                for (at, slot) in edits {
                    t.places_mut(&method)[at] = slot;
                }
            });
        }
        ui.add_space(8.0);
        self.fill_row(ui, place);
    }

    /// Gives one Pokémon to all the places of a kind, or empties them.
    fn fill_row(&mut self, ui: &mut egui::Ui, place: usize) {
        let Some(&method) = methods().get(place) else { return };
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label(widget::hint("Fill every place with"));
            let mut fill = from_form_key(self.fill_species);
            if gen6_species::menus::pokemon_menu(ui, &format!("encounter_fill_{place}"), &mut fill, 260.0, None, None) {
                self.fill_species = form_key(fill.0, fill.1);
            }
            ui.label(widget::hint("level"));
            widget::spin(ui, &mut self.fill_levels.0, 1.0, 100.0);
            ui.label(widget::hint("to"));
            widget::spin(ui, &mut self.fill_levels.1, 1.0, 100.0);
            if self.fill_levels.1 < self.fill_levels.0 {
                self.fill_levels.1 = self.fill_levels.0;
            }
            if widget::button(ui, "Fill") {
                let ((species, form), (low, high)) = (from_form_key(self.fill_species), self.fill_levels);
                self.change(|t| {
                    for slot in t.places_mut(&method) {
                        *slot = Slot { species: species as u16, form: form as _, min_level: low, max_level: high };
                    }
                });
            }
            if widget::confirm_button(ui, "Empty the places", "Click again to empty") {
                self.change(|t| {
                    for slot in t.places_mut(&method) {
                        *slot = Slot::default();
                    }
                    t.rates[method.rate_at] = 0;
                });
            }
        });
    }

    /// All the Pokémon of the map, for each kind of place, with their total chance.
    fn summary_tab(&mut self, ui: &mut egui::Ui) {
        let Some(table) = self.table.as_ref() else { return };
        for method in table.methods() {
            let found = table.species_of(method);
            if found.is_empty() {
                continue;
            }
            ui.add_space(6.0);
            let rate = table.rates[method.rate_at];
            let active = match method.rate_kind() {
                RateKind::Chance => format!("{rate} % at each step"),
                RateKind::Table(names) => if rate == 0 { "off".to_string() } else { names.get(rate as usize - 1).copied().unwrap_or("?").to_string() },
            };
            ui.label(egui::RichText::new(format!("{} ({active})", method.name)).strong());
            for (species, form, chance) in found {
                ui.label(format!("   {}: {chance} %", pokemon_label(species, form as u8)));
            }
        }
    }
}

impl Module for EncounterPage {
    fn save_changes(&mut self, _ctx: &egui::Context, session: &mut Session) {
        if self.dirty() {
            self.save(session);
        }
        self.navi.save_changes(session);
    }

    fn discard_changes(&mut self) -> bool {
        let zone = self.zone;
        self.load(zone);
        self.navi = Default::default();
        true
    }

    fn unsaved(&self) -> bool {
        self.dirty() || self.navi.unsaved()
    }

    fn title(&self) -> &str {
        "Encounter"
    }

    fn icon(&self) -> &str {
        "🌿"
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        ui.add_space(8.0);
        ui.heading("Encounter");
        ui.add_space(8.0);
        let Some(dump) = session.dump.as_ref() else {
            widget::missing_card(ui, session.missing().unwrap_or("Choose the dump of the game on the Home page."));
            return;
        };
        let now = (dump.root().to_path_buf(), session.sd.as_ref().map(|sd| sd.root().to_path_buf()).unwrap_or_default());
        if self.opened_for.as_ref() != Some(&now) {
            self.open(session);
        }
        if let Some(message) = &self.error {
            ui.label(egui::RichText::new(message).color(color::ROSE));
            return;
        }
        if self.zones.is_none() {
            ui.label(widget::hint("Choose the SD card on the Home page to open the wild Pokémon."));
            return;
        }
        // The dump of another game has other tabs.
        let last = if gen6_core::game::Game::current().is_x_y() { summary_at() } else { dexnav_at() };
        self.tab = self.tab.min(last);
        let visible = ui.is_visible();
        if visible {
            if let Some(map) = self.shared_map.follow(ui.ctx(), Some(self.zone)).filter(|&map| self.knows(map) && !self.dirty()) {
                self.status = None;
                self.load(map);
            }
        }
        self.tool_bar(ui, session);
        if visible {
            self.shared_map.share(ui.ctx(), Some(self.zone));
        }
        self.pending_dialog(ui.ctx(), session);
        self.reset_dialog(ui.ctx(), session);
        ui.add_space(8.0);
        if self.tab == dexnav_at() {
            self.kind_tabs(ui);
            ui.add_space(6.0);
            let (zone, table) = (self.zone, self.table.clone());
            let (navi, icons) = (&mut self.navi, &mut self.icons);
            egui::ScrollArea::vertical().id_salt("encounter_navi_scroll").auto_shrink([false, false]).show(ui, |ui| navi.ui(ui, session, zone, table.as_ref(), icons));
            return;
        }
        if self.table.is_none() {
            widget::card(ui, |ui| {
                ui.label("The game has no wild Pokémon on this map.");
                if session.sd.is_some() && widget::button(ui, "Add a table of wild Pokémon") {
                    self.table = Some(Encounter::default());
                }
            });
            return;
        }
        self.kind_tabs(ui);
        if self.tab == dexnav_at() {
            // The tab was just chosen: draw the DexNav on the next frame.
            ui.ctx().request_repaint();
            return;
        }
        ui.add_space(6.0);
        egui::ScrollArea::vertical().id_salt("encounter_scroll").auto_shrink([false, false]).show(ui, |ui| {
            widget::card(ui, |ui| {
                if self.tab == summary_at() {
                    self.summary_tab(ui);
                } else {
                    self.method_tab(ui, self.tab);
                }
            });
        });
        // Ctrl+Z and Ctrl+Y on the table of the open map.
        self.history.track(ui, self.zone as u64, &mut self.table);
    }
}
