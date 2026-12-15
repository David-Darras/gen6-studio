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

//! The tabs of the page: the party, the boxes, the Bag, the map, the events and the settings.

use crate::controls::{self, menu, text_field, Cell};
use crate::data::{self, Place, Trainer, BOX_COUNT, BOX_SLOTS, PARTY_SLOTS, POCKETS, TILE};
use crate::editor::{self, Origin};
use crate::{event_names, events};
use crate::format::{self, Save};
use crate::page::SavePage;
use crate::pokemon::Pokemon;
use crate::badges::Badges;
use crate::wallpaper::Wallpapers;
use sango_species::menus;
use sango_ui::picker::{picker, Group};
use sango_ui::theme::color;
use sango_ui::{egui, widget};

const BADGES: [&str; 8] = ["Stone", "Knuckle", "Dynamo", "Heat", "Balance", "Feather", "Mind", "Rain"];
const GENDERS: [&str; 2] = ["Boy", "Girl"];
/// The sides that the player can look at, in the order of the numbers of the game.
const FACINGS: [&str; 8] = ["Up", "Down", "Left", "Right", "Up-left", "Up-right", "Down-left", "Down-right"];
/// The species that the button "+ New Pokémon" gives: the user then chooses another one.
const FIRST_SPECIES: u16 = 25;
/// The tabs of the party and of the boxes.
const PARTY_TAB: usize = 0;
const BOX_TAB: usize = 4;

/// A map as the lists of the program show a thing: its number, then its name.
fn map_label(id: u16, name: &str) -> String {
    format!("#{id:03} {name}")
}

/// The name of a line, blue with ↺ when the value is not the one of the file. Gives true at the click on ↺.
fn name(ui: &mut egui::Ui, text: &str, changed: bool) -> bool {
    ui.horizontal(|ui| widget::field_name(ui, text, changed).1).inner
}

/// A line of the trainer: the name, then the control, for one value.
macro_rules! value {
    ($ui:expr, $label:expr, $now:ident, $file:ident, $field:ident, $control:expr) => {{
        if name($ui, $label, $now.$field != $file.$field) {
            $now.$field = $file.$field.clone();
        }
        $control;
        $ui.end_row();
    }};
}

/// The units of an item that "Give all items" gives: below the most, so that the game can still give some.
const GIVEN_UNITS: u16 = 900;

/// Moves an entry of a list to another place; the entries between them close the gap.
fn move_entry<T>(entries: &mut Vec<T>, from: usize, to: usize) {
    if from < entries.len() && to < entries.len() && from != to {
        let entry = entries.remove(from);
        entries.insert(to, entry);
    }
}

/// The handle of a row of the Bag, to drag it with the mouse.
fn handle(ui: &mut egui::Ui) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(16.0, ui.spacing().interact_size.y), egui::Sense::drag());
    let tint = if response.hovered() || response.dragged() { color::ACCENT } else { color::MUTED };
    for line in [-4.0, 0.0, 4.0] {
        ui.painter().hline(rect.center().x - 6.0..=rect.center().x + 6.0, rect.center().y + line, egui::Stroke::new(1.5_f32, tint));
    }
    response.on_hover_and_drag_cursor(egui::CursorIcon::Grab).on_hover_text("Drag the item to another place in the pocket")
}

/// The wallpaper of a box: the list and the picture of the one that is chosen.
fn wallpaper_card(ui: &mut egui::Ui, wallpapers: &mut Wallpapers, sd: Option<&sango_core::SdCard>, loaded: &Save, work: &mut Save, number: usize) -> Option<(bool, String)> {
    let mut status = None;
    widget::card(ui, |ui| {
        let old = data::wallpaper(loaded, number);
        if name(ui, "Wallpaper", data::wallpaper(work, number) != old) {
            data::set_wallpaper(work, number, old);
        }
        let mut at = usize::from(data::wallpaper(work, number));
        if menu(ui, "wallpaper", &mut at, &wallpapers.names, 208.0) {
            data::set_wallpaper(work, number, at as u8);
        }
        if let Some(picture) = wallpapers.picture(ui.ctx(), at) {
            ui.add(egui::Image::new(picture).fit_to_exact_size(egui::vec2(220.0, 210.0)));
        }
        // The picture belongs to the game, not to the save: Import writes the file of the pictures on the SD card at once.
        ui.horizontal(|ui| {
            if widget::button(ui, "Export") {
                if let Some(path) = rfd::FileDialog::new().set_title("Export the wallpaper").set_file_name(format!("wallpaper_{}.png", at + 1)).add_filter("PNG", &["png"]).save_file() {
                    status = Some(match wallpapers.export(at, &path) {
                        Ok(()) => (true, format!("Exported to {}.", path.display())),
                        Err(e) => (false, e),
                    });
                }
            }
            ui.add_enabled_ui(sd.is_some(), |ui| {
                if widget::button(ui, "Import") {
                    if let Some(path) = rfd::FileDialog::new().set_title("Import a wallpaper (PNG)").add_filter("PNG", &["png"]).pick_file() {
                        status = Some(match wallpapers.import(at, &path).and_then(|bytes| sd.ok_or("No SD card".to_string())?.write(Wallpapers::card_path(), &bytes).map(|_| ())) {
                            Ok(()) => (true, "The wallpaper is replaced in the file of the screen of the boxes.".to_string()),
                            Err(e) => (false, e),
                        });
                    }
                }
            });
        });
    });
    status
}

/// Puts every item of the game in the Bag. Gives the number of items added and the number that did not fit.
fn give_all(work: &mut Save, rows: &[(String, u8)]) -> (usize, usize) {
    let (mut added, mut cut) = (0, 0);
    for (at, &(_, number, _, room)) in POCKETS.iter().enumerate() {
        // A Key Item or a machine is one unit; the other things are a full stack.
        let units = if number == 4 || number == 2 { 1 } else { GIVEN_UNITS };
        let mut entries = data::pocket(work, at);
        for (item, (name, pocket)) in rows.iter().enumerate().skip(1) {
            if *pocket != number || name.is_empty() || name == "-" || name.starts_with('?') {
                continue;
            }
            if let Some(entry) = entries.iter_mut().find(|e| usize::from(e.0) == item) {
                entry.1 = entry.1.max(units);
            } else if entries.len() < room {
                entries.push((item as u16, units));
                added += 1;
            } else {
                cut += 1;
            }
        }
        data::set_pocket(work, at, &entries);
    }
    (added, cut)
}

fn first_free_box_place(save: &Save, from: usize) -> Option<(usize, usize)> {
    (0..BOX_COUNT).map(|n| (from + n) % BOX_COUNT).flat_map(|number| (0..BOX_SLOTS).map(move |slot| (number, slot))).find(|&(number, slot)| data::boxed(save, number, slot).is_empty())
}

impl SavePage {
    /// The name of a Pokémon in a place of a grid.
    fn cell(&mut self, ctx: &egui::Context, pokemon: &Pokemon, level: bool, changed: bool) -> Cell {
        if pokemon.is_empty() {
            return Cell { icon: None, text: String::new(), changed };
        }
        let sd = self.data.as_ref().and_then(|data| data.sd());
        let icon = self.icons.get(ctx, sd, usize::from(pokemon.species()), usize::from(pokemon.form()), pokemon.gender() == 1).cloned();
        let mut text = if pokemon.is_egg() { "Egg".to_string() } else { pokemon.nickname() };
        // A name can be made of spaces only: the grid then shows the species.
        if text.chars().all(|c| c.is_whitespace() || c.is_control()) {
            let species = pokemon.species();
            text = self.data.as_mut().map_or_else(String::new, |data| data.species_name(species, pokemon.language()));
        }
        if level && !pokemon.is_egg() {
            text += &format!("  Lv.{}", pokemon.level());
        }
        Cell { icon, text, changed }
    }

    /// What a new Pokémon says about the game of the player.
    fn origin_of(&self, save: &Save) -> Origin {
        let who = save.block(format::TRAINER);
        let trainer = Trainer::read(save);
        // The country and the region of the console are in the Pokémon that the player caught.
        let mine = data::party(save).into_iter().find(|p| p.trainer_id() == trainer.trainer_id && p.secret_id() == trainer.secret_id);
        let (country, console) = mine.map_or((0, who[0x2C]), |p| (p.data[0xE0], p.data[0xE2]));
        let map = data::place(save).map;
        let place = self.data.as_ref().and_then(|d| d.map(map)).map_or(0, |m| m.place);
        Origin { version: who[4], country, region: who[0x2C], console, language: Trainer::language_in(save), place }
    }

    /// True when the button "+ New Pokémon" has a free place.
    pub(crate) fn can_add(&self) -> bool {
        let Some(save) = &self.edited else { return false };
        match self.tab {
            PARTY_TAB => data::party_count(save) < PARTY_SLOTS,
            BOX_TAB => data::boxed(save, self.box_number, self.box_slot).is_empty(),
            _ => false,
        }
    }

    pub(crate) fn can_delete(&self) -> bool {
        let Some(save) = &self.edited else { return false };
        match self.tab {
            // The game needs one Pokémon in the party.
            PARTY_TAB => self.party_slot < data::party_count(save) && data::party_count(save) > 1,
            BOX_TAB => !data::boxed(save, self.box_number, self.box_slot).is_empty(),
            _ => false,
        }
    }

    pub(crate) fn add(&mut self) {
        let Some(save) = self.edited.clone() else { return };
        if !self.can_add() {
            return;
        }
        let origin = self.origin_of(&save);
        let trainer = Trainer::read(&save);
        let Some(game) = self.data.as_mut() else { return };
        let new = editor::new_pokemon(game, &trainer, origin, FIRST_SPECIES);
        self.put(new);
    }

    /// Puts a Pokémon in the chosen place of the open tab: at the end of the party, or in the place of the box.
    fn put(&mut self, mut pokemon: Pokemon) {
        let Some(save) = self.edited.as_mut() else { return };
        if self.tab == PARTY_TAB {
            let mut party = data::party(save);
            if let Some(game) = &self.data {
                game.calculate(&mut pokemon);
            }
            if self.party_slot < party.len() {
                party[self.party_slot] = pokemon;
            } else if party.len() < PARTY_SLOTS {
                self.party_slot = party.len();
                party.push(pokemon);
            }
            data::set_party(save, &party);
        } else {
            data::set_boxed(save, self.box_number, self.box_slot, &pokemon);
        }
    }

    pub(crate) fn delete(&mut self) {
        if !self.can_delete() {
            return;
        }
        let Some(save) = self.edited.as_mut() else { return };
        if self.tab == PARTY_TAB {
            let mut party = data::party(save);
            party.remove(self.party_slot);
            self.party_slot = self.party_slot.min(party.len() - 1);
            data::set_party(save, &party);
        } else {
            data::set_boxed(save, self.box_number, self.box_slot, &Pokemon::empty());
        }
    }

    pub(crate) fn settings_tab(&mut self, ui: &mut egui::Ui, loaded: &Save, work: &mut Save) {
        let file = Trainer::read(loaded);
        let mut now = Trainer::read(work);
        // Two columns: the player and the time on the left, the badges, the Mega Evolution and the options on the right.
        ui.columns(2, |columns| {
            let (left, right) = columns.split_at_mut(1);
            let (left, right) = (&mut left[0], &mut right[0]);
            widget::card(left, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(widget::title("Trainer")).on_hover_text("The Pokémon of the player stay theirs only with the same name and the same two numbers.");
                egui::Grid::new("save_trainer").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                    value!(ui, "Name", now, file, name, text_field(ui, "player_name", &mut now.name, data::NAME_LENGTH, 180.0));
                    value!(ui, "Gender", now, file, gender, {
                        let names: Vec<String> = GENDERS.iter().map(|g| g.to_string()).collect();
                        let mut at = usize::from(now.gender);
                        if menu(ui, "player_gender", &mut at, &names, 180.0) {
                            now.gender = at as u8;
                        }
                    });
                    value!(ui, "Trainer ID", now, file, trainer_id, widget::spin(ui, &mut now.trainer_id, 0.0, 65_535.0));
                    value!(ui, "Secret ID", now, file, secret_id, widget::spin(ui, &mut now.secret_id, 0.0, 65_535.0));
                    value!(ui, "Money", now, file, money, widget::spin(ui, &mut now.money, 0.0, f64::from(data::MAX_MONEY.max(file.money))));
                    value!(ui, "Battle Points", now, file, battle_points, widget::spin(ui, &mut now.battle_points, 0.0, f64::from(data::MAX_POINTS.max(file.battle_points))));
                });
            });
            widget::card(left, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(widget::title("Play time"));
                egui::Grid::new("save_time").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                    value!(ui, "Hours", now, file, hours, widget::spin(ui, &mut now.hours, 0.0, f64::from(data::MAX_HOURS.max(u32::from(file.hours)) as u16)));
                    value!(ui, "Minutes", now, file, minutes, widget::spin(ui, &mut now.minutes, 0.0, f64::from(file.minutes.max(59))));
                    value!(ui, "Seconds", now, file, seconds, widget::spin(ui, &mut now.seconds, 0.0, f64::from(file.seconds.max(59))));
                });
            });
            widget::card(right, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(widget::title("Badges"));
                if name(ui, "Badges won", now.badges != file.badges) {
                    now.badges = file.badges;
                }
                let sd = self.data.as_ref().and_then(|data| data.sd()).cloned();
                if let Some(game) = self.data.as_mut() {
                    if let Some(done) = badge_grid(ui, &mut game.badges, sd.as_ref(), &mut now.badges) {
                        self.status = Some(done);
                    }
                } else {
                    egui::Grid::new("save_badges").num_columns(4).spacing([14.0, 6.0]).show(ui, |ui| {
                        for (at, badge) in BADGES.iter().enumerate() {
                            let mut on = now.badges & (1 << at) != 0;
                            if widget::checkbox(ui, &mut on, badge).changed() {
                                now.badges ^= 1 << at;
                            }
                            if at % 4 == 3 {
                                ui.end_row();
                            }
                        }
                    });
                }
            });
            widget::card(right, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(widget::title("Mega Evolution"));
                if name(ui, "What the player can do", now.mega != file.mega) {
                    now.mega = file.mega;
                }
                for (bit, text) in ["The player has the Mega Ring", "Rayquaza can Mega Evolve"].iter().enumerate() {
                    let mut on = now.mega & (1 << bit) != 0;
                    if widget::checkbox(ui, &mut on, text).changed() {
                        now.mega ^= 1 << bit;
                    }
                }
            });
            widget::card(right, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(widget::title("Options of the game"));
                egui::Grid::new("save_options").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                    if name(ui, "Language", now.language != file.language) {
                        now.language = file.language;
                    }
                    // The same menu as the pages of texts, with the tag of the language. The number of the save is not the place in the
                    // list of the studio.
                    let mut place = data::LANGUAGE_PLACES.iter().find(|(number, _)| *number == now.language).map_or(sango_ui::language::ENGLISH, |(_, place)| *place);
                    if sango_ui::language::menu(ui, "save_language", &mut place, Some(150.0)).changed() {
                        if let Some((number, _)) = data::LANGUAGE_PLACES.iter().find(|(_, of)| *of == place) {
                            now.language = *number;
                        }
                    }
                    ui.end_row();
                    // The game reads the language when it starts.
                    if now.language != file.language {
                        ui.label("");
                        ui.label(widget::hint("At the next start of the game"));
                        ui.end_row();
                    }
                    for option in data::OPTIONS {
                        let old = option.get(file.options);
                        if name(ui, option.name, option.get(now.options) != old) {
                            option.set(&mut now.options, old);
                        }
                        let names: Vec<String> = option.values.iter().map(|v| v.to_string()).collect();
                        let mut at = option.get(now.options) as usize;
                        if menu(ui, option.name, &mut at, &names, 150.0) {
                            option.set(&mut now.options, at as u32);
                        }
                        ui.end_row();
                    }
                });
            });
        });
        now.write(work);
    }

    pub(crate) fn party_tab(&mut self, ui: &mut egui::Ui, loaded: &Save, work: &mut Save) {
        let mut party = data::party(work);
        let before = party.clone();
        let old = data::party(loaded);
        self.party_slot = self.party_slot.min(PARTY_SLOTS - 1);
        ui.horizontal_wrapped(|ui| {
            let slot = self.party_slot;
            let chosen = slot < party.len();
            if widget::button(ui, "Heal the party") {
                if let Some(game) = self.data.as_mut() {
                    party.iter_mut().for_each(|p| editor::heal(game, p));
                }
            }
            ui.add_enabled_ui(chosen && slot > 0, |ui| {
                if widget::button(ui, "Move left") {
                    party.swap(slot, slot - 1);
                    self.party_slot -= 1;
                }
            });
            ui.add_enabled_ui(slot + 1 < party.len(), |ui| {
                if widget::button(ui, "Move right") {
                    party.swap(slot, slot + 1);
                    self.party_slot += 1;
                }
            });
            let free = first_free_box_place(work, self.box_number);
            ui.add_enabled_ui(chosen && party.len() > 1 && free.is_some(), |ui| {
                if widget::button(ui, "Send to a box") {
                    if let Some((number, place)) = free {
                        data::set_boxed(work, number, place, &party.remove(slot));
                        self.status = Some((true, format!("Sent to {}, place {}.", data::box_name(work, number), place + 1)));
                    }
                }
            });
            ui.add_enabled_ui(chosen, |ui| {
                if widget::button(ui, "Copy") {
                    self.copied = party.get(slot).copied();
                }
            });
            ui.add_enabled_ui(self.copied.is_some(), |ui| {
                if widget::button(ui, "Paste") {
                    if let (Some(mut copy), Some(game)) = (self.copied, self.data.as_ref()) {
                        game.calculate(&mut copy);
                        if slot < party.len() {
                            party[slot] = copy;
                        } else {
                            self.party_slot = party.len();
                            party.push(copy);
                        }
                    }
                }
            });
        });
        ui.add_space(4.0);
        let cells: Vec<Cell> = (0..PARTY_SLOTS)
            .map(|at| {
                let pokemon = party.get(at).copied().unwrap_or_else(Pokemon::empty);
                let changed = party.get(at).map(|p| p.data) != old.get(at).map(|p| p.data);
                self.cell(ui.ctx(), &pokemon, true, changed)
            })
            .collect();
        controls::grid(ui, "party", &cells, PARTY_SLOTS, &mut self.party_slot);
        ui.add_space(4.0);
        let slot = self.party_slot;
        if let (Some(&pokemon), Some(game)) = (party.get(slot), self.data.as_mut()) {
            let mut edited = pokemon;
            let file = old.iter().find(|p| p.key() == pokemon.key() && !p.is_empty());
            ui.push_id(("party_editor", slot), |ui| editor::show(ui, game, &mut self.lists, &self.items, &mut edited, file, true));
            if edited.data != pokemon.data {
                game.calculate(&mut edited);
            }
            party[slot] = edited;
        } else {
            ui.label(widget::hint("This place is empty. Press + New Pokémon, or Paste."));
        }
        if party != before {
            data::set_party(work, &party);
        }
    }

    pub(crate) fn boxes_tab(&mut self, ui: &mut egui::Ui, loaded: &Save, work: &mut Save) {
        ui.horizontal_wrapped(|ui| {
            if widget::button(ui, "<") {
                self.box_number = (self.box_number + BOX_COUNT - 1) % BOX_COUNT;
            }
            let names: Vec<String> = (0..BOX_COUNT).map(|n| format!("{}.  {}", n + 1, data::box_name(work, n))).collect();
            menu(ui, "box", &mut self.box_number, &names, 220.0);
            if widget::button(ui, ">") {
                self.box_number = (self.box_number + 1) % BOX_COUNT;
            }
            let number = self.box_number;
            if name(ui, "Name", data::box_name(work, number) != data::box_name(loaded, number)) {
                data::set_box_name(work, number, &data::box_name(loaded, number));
            }
            let mut text = data::box_name(work, number);
            if text_field(ui, "box_name", &mut text, data::BOX_NAME_LENGTH, 160.0) {
                data::set_box_name(work, number, &text);
            }
        });
        let number = self.box_number;
        self.box_slot = self.box_slot.min(BOX_SLOTS - 1);
        ui.horizontal_wrapped(|ui| {
            let pokemon = data::boxed(work, number, self.box_slot);
            let filled = !pokemon.is_empty();
            // A Pokémon of a species that the studio does not know has no statistics: it stays in its box.
            let known = self.data.as_ref().is_some_and(|d| d.species(pokemon.species(), pokemon.form()).is_some());
            ui.add_enabled_ui(filled && known && data::party_count(work) < PARTY_SLOTS, |ui| {
                if widget::button(ui, "Send to the party") {
                    let mut party = data::party(work);
                    let mut moved = pokemon;
                    if let Some(game) = &self.data {
                        game.calculate(&mut moved);
                    }
                    party.push(moved);
                    data::set_party(work, &party);
                    data::set_boxed(work, number, self.box_slot, &Pokemon::empty());
                    self.status = Some((true, format!("Sent to the party, place {}.", party.len())));
                }
            });
            ui.add_enabled_ui(filled, |ui| {
                if widget::button(ui, "Copy") {
                    self.copied = Some(pokemon);
                }
            });
            ui.add_enabled_ui(self.copied.is_some(), |ui| {
                if widget::button(ui, "Paste") {
                    if let Some(copy) = self.copied {
                        data::set_boxed(work, number, self.box_slot, &copy);
                    }
                }
            });
        });
        ui.add_space(4.0);
        let cells: Vec<Cell> = (0..BOX_SLOTS)
            .map(|slot| {
                let pokemon = data::boxed(work, number, slot);
                let changed = pokemon.data != data::boxed(loaded, number, slot).data;
                self.cell(ui.ctx(), &pokemon, false, changed)
            })
            .collect();
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| controls::grid(ui, "box", &cells, 6, &mut self.box_slot));
            ui.add_space(8.0);
            let Some(game) = self.data.as_mut() else { return };
            let sd = game.sd().cloned();
            if let Some(done) = ui.vertical(|ui| wallpaper_card(ui, &mut game.wallpapers, sd.as_ref(), loaded, work, number)).inner {
                self.status = Some(done);
            }
        });
        ui.add_space(4.0);
        let slot = self.box_slot;
        let pokemon = data::boxed(work, number, slot);
        let Some(game) = self.data.as_mut() else { return };
        if pokemon.is_empty() {
            ui.label(widget::hint("This place is empty. Press + New Pokémon, or Paste."));
            return;
        }
        let mut edited = pokemon;
        let file = Some(data::boxed(loaded, number, slot)).filter(|p| p.key() == pokemon.key() && !p.is_empty());
        ui.push_id(("box_editor", number, slot), |ui| editor::show(ui, game, &mut self.lists, &self.items, &mut edited, file.as_ref(), false));
        if edited.data != pokemon.data {
            data::set_boxed(work, number, slot, &edited);
        }
    }

    pub(crate) fn bag_tab(&mut self, ui: &mut egui::Ui, work: &mut Save) {
        let items = self.items.clone();
        let rows: Vec<(String, u8)> = items.lock().map(|list| list.rows.iter().map(|row| (row.name.clone(), row.pocket)).collect()).unwrap_or_default();
        ui.horizontal(|ui| {
            ui.label("Add an item").on_hover_text("The item goes in its pocket. An item that is already there gets one more.");
            let mut item = 0u16;
            if menus::item_menu(ui, "save_add_item", &mut item, 260.0, true) && item != 0 {
                // An item goes in its own pocket, where the game looks for it.
                let number = rows.get(usize::from(item)).map_or(0, |row| row.1);
                self.pocket = POCKETS.iter().position(|p| p.1 == number).unwrap_or(0);
                let mut entries = data::pocket(work, self.pocket);
                if let Some(entry) = entries.iter_mut().find(|e| e.0 == item) {
                    entry.1 = (entry.1 + 1).min(data::MAX_ITEM_COUNT);
                } else if entries.len() < POCKETS[self.pocket].3 {
                    entries.push((item, 1));
                } else {
                    self.status = Some((false, "This pocket is full.".to_string()));
                }
                data::set_pocket(work, self.pocket, &entries);
            }
            ui.add_space(16.0);
            let (give, clicked) = widget::button_response(ui, "Give all items", None);
            give.on_hover_text("Every item of the game, each in its pocket: 900 units, or one for a Key Item or a machine. An item that is already there keeps its quantity when it is higher.");
            if clicked {
                let (added, cut) = give_all(work, &rows);
                self.status = Some((cut == 0, format!("{added} items added to the Bag.{}", if cut > 0 { format!(" {cut} did not fit: a pocket is full.") } else { String::new() })));
            }
            if widget::button(ui, "Remove all items") {
                for at in 0..POCKETS.len() {
                    data::set_pocket(work, at, &[]);
                }
                self.status = Some((true, "The Bag is empty. Undo gives the items back.".to_string()));
            }
        });
        ui.add_space(4.0);
        let names: Vec<String> = (0..POCKETS.len()).map(|at| format!("{} ({})", POCKETS[at].0, data::pocket(work, at).len())).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        widget::tabs(ui, "save_pockets", &names, &mut self.pocket);
        ui.add_space(4.0);
        let pocket = self.pocket.min(POCKETS.len() - 1);
        let mut entries = data::pocket(work, pocket);
        let before = entries.clone();
        let mut removed = None;
        let mut replaced = None;
        let mut moved = None;
        // The arrow that moved an item keeps the keys on the same item, at its new place.
        let follow_key = egui::Id::new("save_bag_follow");
        let follow = ui.data_mut(|data| data.remove_temp::<(usize, usize)>(follow_key));
        let mut rows_at = Vec::with_capacity(entries.len());
        let mut dragged = None;
        if entries.is_empty() {
            ui.label(widget::hint("This pocket is empty."));
        }
        let count = entries.len();
        egui::Grid::new(("save_bag", pocket)).num_columns(6).striped(true).min_col_width(0.0).spacing([8.0, 4.0]).show(ui, |ui| {
            for (at, (item, quantity)) in entries.iter_mut().enumerate() {
                let grip = handle(ui);
                rows_at.push(grip.rect);
                if grip.dragged() || grip.drag_stopped() {
                    dragged = Some((at, grip.drag_stopped()));
                }
                // The item is a menu: another item replaces this one, in its own pocket.
                let mut chosen = *item;
                if menus::item_menu(ui, &format!("save_bag_item_{pocket}_{at}"), &mut chosen, 300.0, false) && chosen != *item {
                    replaced = Some((at, chosen));
                }
                ui.push_id(at, |ui| {
                    let (least, most) = (f64::from((*quantity).min(1)), f64::from((*quantity).max(data::MAX_ITEM_COUNT)));
                    widget::spin(ui, quantity, least, most);
                });
                for (way, (arrow, help)) in [("▲", "Move the item up"), ("▼", "Move the item down")].into_iter().enumerate() {
                    let (response, clicked) = widget::button_response(ui, arrow, None);
                    if follow == Some((at, way)) {
                        widget::set_active_id(ui, response.id);
                    }
                    response.on_hover_text(help);
                    let to = if way == 0 { at.checked_sub(1) } else { Some(at + 1).filter(|&to| to < count) };
                    if let (true, Some(to)) = (clicked, to) {
                        moved = Some((at, to));
                        ui.data_mut(|data| data.insert_temp(follow_key, (to, way)));
                    }
                }
                if widget::button(ui, "Remove") {
                    removed = Some(at);
                }
                ui.end_row();
            }
        });
        #[cfg(test)]
        ui.data_mut(|data| data.insert_temp(egui::Id::new("save_bag_handles"), rows_at.clone()));
        // A line shows where the dragged item goes: the row under the mouse.
        if let (Some((from, dropped)), Some(mouse)) = (dragged, ui.ctx().pointer_interact_pos()) {
            let to = rows_at.iter().position(|row| mouse.y < row.bottom()).unwrap_or(rows_at.len().saturating_sub(1));
            if dropped {
                moved = Some((from, to));
            } else if let Some(row) = rows_at.get(to) {
                let line = if to > from { row.bottom() + 2.0 } else { row.top() - 2.0 };
                ui.painter().hline(row.left()..=row.left() + 460.0, line, egui::Stroke::new(2.0_f32, color::ACCENT));
                // The list follows the mouse past its top or its bottom.
                ui.scroll_to_rect(egui::Rect::from_center_size(mouse, egui::vec2(1.0, 48.0)), None);
            }
        }
        if let Some((from, to)) = moved {
            move_entry(&mut entries, from, to);
        }
        if let Some(at) = removed {
            entries.remove(at);
        }
        if let Some((at, item)) = replaced {
            let quantity = entries[at].1;
            let number = rows.get(usize::from(item)).map_or(POCKETS[pocket].1, |row| row.1);
            let target = POCKETS.iter().position(|p| p.1 == number).unwrap_or(pocket);
            if target == pocket {
                // The item that is already in the pocket gets the units; else the entry changes its item.
                match entries.iter().position(|e| e.0 == item) {
                    Some(other) => {
                        entries[other].1 = (entries[other].1 + quantity).min(data::MAX_ITEM_COUNT);
                        entries.remove(at);
                    }
                    None => entries[at].0 = item,
                }
            } else {
                let mut there = data::pocket(work, target);
                let mut fits = true;
                if let Some(entry) = there.iter_mut().find(|e| e.0 == item) {
                    entry.1 = (entry.1 + quantity).min(data::MAX_ITEM_COUNT);
                } else if there.len() < POCKETS[target].3 {
                    there.push((item, quantity));
                } else {
                    fits = false;
                    self.status = Some((false, format!("The pocket {} is full.", POCKETS[target].0)));
                }
                if fits {
                    entries.remove(at);
                    data::set_pocket(work, target, &there);
                    self.pocket = target;
                }
            }
        }
        if entries != before && data::pocket(work, pocket) == before {
            data::set_pocket(work, pocket, &entries);
        }
    }

    pub(crate) fn events_tab(&mut self, ui: &mut egui::Ui, loaded: &Save, work: &mut Save) {
        let groups = event_names::GROUPS;
        // The last kind is made from the trainers of the game: the flag of a trainer is its number after the first one.
        let mut names: Vec<String> = groups.iter().map(|g| g.name.to_string()).collect();
        names.push("Trainers defeated".to_string());
        self.events_group = self.events_group.min(groups.len());
        let trainers: Vec<(u16, String)> = self.data.as_ref().map_or_else(Vec::new, |game| {
            let label = |id: usize| game.trainers.get(id).cloned().unwrap_or_default();
            (1..game.trainers.len())
                .filter(|&id| !label(id).is_empty())
                .map(|id| {
                    let same = (1..game.trainers.len()).filter(|&other| label(other) == label(id)).count();
                    let name = if same > 1 { format!("Defeated {} (number {id})", label(id)) } else { format!("Defeated {}", label(id)) };
                    (events::TRAINER_FLAGS + id as u16, name)
                })
                .collect()
        });
        widget::card(ui, |ui| {
            ui.label(widget::title("Events of the game")).on_hover_text("An event that is set already happened in the game. Clear it to play it again, or set it to skip it. Only the events that have a name are here.");
            ui.horizontal(|ui| {
                ui.label("Kind");
                menu(ui, "events_group", &mut self.events_group, &names, 240.0);
                ui.label("Search");
                text_field(ui, "events_search", &mut self.events_search, 40, 220.0);
            });
        });
        ui.add_space(8.0);
        let search = self.events_search.trim().to_lowercase();
        // A search looks in all the kinds; without it, the page shows the chosen kind.
        let named = groups.iter().flat_map(|g| g.events.iter()).map(|e| (e.flag, e.name.to_string()));
        let shown: Vec<(u16, String)> = if search.is_empty() {
            match groups.get(self.events_group) {
                Some(group) => group.events.iter().map(|e| (e.flag, e.name.to_string())).collect(),
                None => trainers,
            }
        } else {
            named.chain(trainers).filter(|(_, name)| name.to_lowercase().contains(&search)).collect()
        };
        widget::card(ui, |ui| {
            let set = shown.iter().filter(|(flag, _)| events::is_set(work, *flag)).count();
            ui.horizontal(|ui| {
                ui.label(widget::hint(&format!("{set} of {} are set", shown.len())));
                if widget::button(ui, "Set all") {
                    for (flag, _) in &shown {
                        events::set(work, *flag, true);
                    }
                }
                if widget::button(ui, "Clear all") {
                    for (flag, _) in &shown {
                        events::set(work, *flag, false);
                    }
                }
            });
            ui.add_space(4.0);
            egui::Grid::new("save_events").num_columns(3).spacing([24.0, 6.0]).show(ui, |ui| {
                for (at, (flag, name)) in shown.iter().enumerate() {
                    let mut on = events::is_set(work, *flag);
                    let changed = on != events::is_set(loaded, *flag);
                    let label = if changed { format!("{name} ↺") } else { name.clone() };
                    if widget::checkbox(ui, &mut on, &label).changed() {
                        events::set(work, *flag, on);
                    }
                    if at % 3 == 2 {
                        ui.end_row();
                    }
                }
            });
        });
    }

    pub(crate) fn map_tab(&mut self, ui: &mut egui::Ui, loaded: &Save, work: &mut Save) {
        let Some(game) = self.data.as_ref() else { return };
        let describe = |place: Place| {
            let map = game.map(place.map).map_or_else(|| format!("Map {}", place.map), |m| map_label(m.id, &m.name));
            format!("{map}, Tile X {:.1}, Tile Z {:.1}, Height {:.0}", place.x / TILE, place.z / TILE, place.y)
        };
        let place = data::place(work);
        let in_file = data::place(loaded);
        let pending = data::moves_at_continue(work);
        widget::card(ui, |ui| {
            ui.label(widget::title(if pending { "Where the player goes" } else { "Where the player is" }));
            ui.label(describe(place));
            if pending {
                widget::badge(ui, "Moves at the next \"Continue\", or at once in a running game", color::TEAL);
            }
            if data::place(work) != in_file || data::moves_at_continue(work) != data::moves_at_continue(loaded) {
                ui.label(widget::hint(&format!("In the file: {}", describe(in_file))));
                if widget::button(ui, "Do not move") {
                    let old = loaded.block(format::POSITION).to_vec();
                    work.block_mut(format::POSITION).copy_from_slice(&old);
                }
            }
        });
        // A click on "Do not move" already put the place of the file back.
        let place = data::place(work);
        ui.add_space(8.0);
        let mut to = place;
        widget::card(ui, |ui| {
            ui.label(widget::title("Move the player")).on_hover_text("A choice of a map puts the player where Fly lands on that map, looking down. Change the tiles only when you know the map: a player in a wall cannot move.");
            ui.horizontal(|ui| {
                egui::Grid::new("save_map").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                    ui.label("Map");
                    let mut map = place.map;
                    let shown = game.map(map).map_or_else(|| format!("Map {map}"), |m| map_label(m.id, &m.name));
                    picker(ui, "save_map_choice", &shown, 340.0, &mut map, None, || {
                        vec![Group { title: String::new(), entries: game.maps.iter().map(|m| (m.id, map_label(m.id, &m.name))).collect() }]
                    });
                    // A new map starts where Fly lands on it, looking down, so the player is never in a wall. A map that Fly does not land on
                    // starts at the point that the game uses to arrive on it.
                    if map != place.map {
                        if let Some(found) = game.map(map) {
                            to = if found.fly.map == map { found.fly } else { found.start };
                            to.facing = 1;
                        }
                    }
                    ui.end_row();

                    ui.label("Height");
                    widget::decimal(ui, &mut to.y, 1.0, -100_000.0..=100_000.0);
                    ui.end_row();

                    ui.label("The player looks");
                    let names: Vec<String> = FACINGS.iter().map(|f| f.to_string()).collect();
                    let mut at = usize::from(to.facing.min(7));
                    if menu(ui, "facing", &mut at, &names, 150.0) {
                        to.facing = at as u8;
                    }
                    ui.end_row();
                });
            ui.add_space(24.0);
            // The place is chosen on the plane of the map: a click puts the player there, the right button moves the view.
            let marks: Vec<(&str, f32, f32)> = game.map(to.map).map(|m| vec![("Arrival", m.start.x / TILE, m.start.z / TILE), ("Fly", m.fly.x / TILE, m.fly.z / TILE)]).unwrap_or_default();
            ui.vertical(|ui| {
                ui.label(widget::hint(&format!("Tile X {:.1}, Tile Z {:.1}", to.x / TILE, to.z / TILE)));
                position_picker(ui, to.map, &mut to, &marks);
            });
            });
        });
        if to != place {
            data::move_player(work, to);
        }
    }
}

/// The badges as the game draws them: a click on a picture gives or takes the badge (a badge that is not won is grey). Export and Import
/// change the picture itself, in the file of the Trainer Card on the SD card. Gives the answer of an Export or of an Import.
fn badge_grid(ui: &mut egui::Ui, badges: &mut Badges, sd: Option<&sango_core::SdCard>, won: &mut u32) -> Option<(bool, String)> {
    let mut status = None;
    egui::Grid::new("save_badges").num_columns(4).spacing([16.0, 10.0]).show(ui, |ui| {
        for (at, badge) in BADGES.iter().enumerate() {
            ui.vertical(|ui| {
                let on = *won & (1 << at) != 0;
                if let Some(picture) = badges.picture(ui.ctx(), at) {
                    let tint = if on { egui::Color32::WHITE } else { egui::Color32::from_gray(90).gamma_multiply(0.6) };
                    let response = ui.add(egui::Image::new(picture).fit_to_exact_size(egui::vec2(48.0, 48.0)).tint(tint).sense(egui::Sense::click()));
                    if response.on_hover_text("Click: give or take this badge").clicked() {
                        *won ^= 1 << at;
                    }
                } else {
                    let mut on = on;
                    if widget::checkbox(ui, &mut on, badge).changed() {
                        *won ^= 1 << at;
                    }
                }
                ui.label(egui::RichText::new(*badge).color(if on { color::TEXT } else { color::MUTED }));
                ui.horizontal(|ui| {
                    if widget::button(ui, "Export") {
                        if let Some(path) = rfd::FileDialog::new().set_title("Export the badge").set_file_name(format!("badge_{}.png", at + 1)).add_filter("PNG", &["png"]).save_file() {
                            status = Some(match badges.export(at, &path) {
                                Ok(()) => (true, format!("Exported to {}.", path.display())),
                                Err(e) => (false, e),
                            });
                        }
                    }
                    ui.add_enabled_ui(sd.is_some(), |ui| {
                        if widget::button(ui, "Import") {
                            if let Some(path) = rfd::FileDialog::new().set_title("Import a badge (PNG)").add_filter("PNG", &["png"]).pick_file() {
                                status = Some(match badges.import(at, &path).and_then(|bytes| sd.ok_or("No SD card".to_string())?.write(Badges::card_path(), &bytes).map(|_| ())) {
                                    Ok(()) => (true, "The badge is replaced in the file of the Trainer Card.".to_string()),
                                    Err(e) => (false, e),
                                });
                            }
                        }
                    });
                });
            });
            if at % 4 == 3 {
                ui.end_row();
            }
        }
    });
    status
}

/// A square of tiles seen from above, to choose where the player stands: a click or a drag with the left button puts the player there,
/// a drag with the right button moves the view. The marks are the places that the game itself uses on the map.
fn position_picker(ui: &mut egui::Ui, map: u16, to: &mut Place, marks: &[(&str, f32, f32)]) {
    const SIZE: f32 = 300.0;
    const SCALE: f32 = 6.0;
    let state = ui.make_persistent_id(("save_position_view", map));
    // The view starts on the player; it follows the choice of a map, which has its own number.
    let mut center: egui::Vec2 = ui.data(|d| d.get_temp(state)).unwrap_or_else(|| egui::vec2(to.x / TILE, to.z / TILE));
    let (rect, response) = ui.allocate_exact_size(egui::vec2(SIZE, SIZE), egui::Sense::click_and_drag());
    let view = center;
    let at = move |x: f32, z: f32| rect.center() + (egui::vec2(x, z) - view) * SCALE;
    let painter = ui.painter_at(rect);
    painter.rect(rect, 4.0, color::SURFACE, egui::Stroke::new(1.0_f32, color::FIELD_BORDER));
    // The grid: a line each 5 tiles, the lines of the origin stronger.
    let half = SIZE / SCALE / 2.0;
    let first = |from: f32| (from / 5.0).floor() as i32 * 5;
    for line in (first(center.x - half)..=first(center.x + half) + 5).step_by(5) {
        let x = at(line as f32, 0.0).x;
        painter.vline(x, rect.y_range(), egui::Stroke::new(if line == 0 { 1.5_f32 } else { 0.5_f32 }, color::MUTED.gamma_multiply(if line == 0 { 0.9 } else { 0.35 })));
        painter.text(egui::pos2(x + 2.0, rect.bottom() - 2.0), egui::Align2::LEFT_BOTTOM, line.to_string(), egui::FontId::proportional(9.0), color::MUTED);
    }
    for line in (first(center.y - half)..=first(center.y + half) + 5).step_by(5) {
        let y = at(0.0, line as f32).y;
        painter.hline(rect.x_range(), y, egui::Stroke::new(if line == 0 { 1.5_f32 } else { 0.5_f32 }, color::MUTED.gamma_multiply(if line == 0 { 0.9 } else { 0.35 })));
        painter.text(egui::pos2(rect.left() + 2.0, y - 1.0), egui::Align2::LEFT_BOTTOM, line.to_string(), egui::FontId::proportional(9.0), color::MUTED);
    }
    for (name, x, z) in marks {
        let spot = at(*x, *z);
        painter.circle_filled(spot, 3.5, color::AMBER);
        painter.text(spot + egui::vec2(6.0, -2.0), egui::Align2::LEFT_BOTTOM, *name, egui::FontId::proportional(10.0), color::AMBER);
    }
    if response.dragged_by(egui::PointerButton::Secondary) {
        center -= response.drag_delta() / SCALE;
    } else if response.clicked_by(egui::PointerButton::Primary) || response.dragged_by(egui::PointerButton::Primary) {
        if let Some(pointer) = response.interact_pointer_pos() {
            // Half a tile: the player stands in the middle of a tile.
            let tile = (pointer - rect.center()) / SCALE + center;
            to.x = (tile.x - 0.5).round() * TILE + TILE / 2.0;
            to.z = (tile.y - 0.5).round() * TILE + TILE / 2.0;
        }
    }
    ui.data_mut(|d| d.insert_temp(state, center));
    // The player: a plus.
    let player = at(to.x / TILE, to.z / TILE);
    let stroke = egui::Stroke::new(2.5_f32, color::ACCENT);
    painter.line_segment([player - egui::vec2(7.0, 0.0), player + egui::vec2(7.0, 0.0)], stroke);
    painter.line_segment([player - egui::vec2(0.0, 7.0), player + egui::vec2(0.0, 7.0)], stroke);
    response.on_hover_text("Click: put the player here.\nRight button and drag: move the view.");
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn give_all_fills_each_pocket_and_counts_what_does_not_fit() {
        let mut save = format::empty_for_test();
        // Row 0 is "no item"; the others are in the pocket 4 (Key Items) with the room of 96, or in the pocket 0.
        let mut rows = vec![(String::new(), 0u8)];
        rows.extend((1..=100).map(|n| (format!("Key {n}"), 4u8)));
        rows.push(("Ball".to_string(), 0));
        rows.push((String::new(), 0));
        let (added, cut) = give_all(&mut save, &rows);
        assert_eq!((added, cut), (97, 4));
        assert_eq!(data::pocket(&save, 4).len(), 96);
        assert_eq!(data::pocket(&save, 0), [(101, 900)]);
        assert_eq!(data::pocket(&save, 4)[0], (1, 1));
        // A second time adds nothing and keeps a higher quantity.
        data::set_pocket(&mut save, 0, &[(101, 5)]);
        let (added, _) = give_all(&mut save, &rows);
        assert_eq!(added, 0);
        assert_eq!(data::pocket(&save, 0), [(101, 900)]);
        data::set_pocket(&mut save, 0, &[(101, data::MAX_ITEM_COUNT)]);
        give_all(&mut save, &rows);
        assert_eq!(data::pocket(&save, 0), [(101, data::MAX_ITEM_COUNT)]);
    }

    #[test]
    fn an_entry_moves_and_the_others_close_the_gap() {
        let mut list = vec![1, 2, 3, 4];
        move_entry(&mut list, 0, 2);
        assert_eq!(list, [2, 3, 1, 4]);
        move_entry(&mut list, 3, 0);
        assert_eq!(list, [4, 2, 3, 1]);
        move_entry(&mut list, 1, 9);
        assert_eq!(list, [4, 2, 3, 1]);
    }

    #[test]
    fn the_party_is_the_first_tab_and_the_settings_the_last() {
        assert_eq!((crate::page::TABS[PARTY_TAB], crate::page::TABS[BOX_TAB], crate::page::TABS[5]), ("Party", "Boxes", "Settings"));
        assert_eq!(&crate::page::TABS[1..4], ["Map", "Events", "Bag"]);
    }
}
