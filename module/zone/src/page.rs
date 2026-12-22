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

//! The Map Properties page: a map is chosen at the top, and tabs show its values.

use crate::data::{self, Camera, Edit, Field, Settings, Store, CAMERA_COUNT, CAMERA_VALUES};
use crate::lists::{self, BATTLE_BACKGROUNDS, MAP_CHANGES, NAME_WINDOWS, WEATHERS};
use gen6_core::text::TextFile;
use gen6_core::{Dump, SdCard};
use gen6_ui::history::History;
use gen6_ui::picker::{picker, Group};
use gen6_ui::theme::color;
use gen6_ui::{egui, focus, widget, Module, Session};
use std::path::PathBuf;

/// The narrowest and the widest column of cards.
const COLUMN_MIN: f32 = 320.0;
const COLUMN_MAX: f32 = 440.0;
/// The cards of the page, in their order.
/// The cards, in the stacks that the page shows: the places, the rules and the look, each with the cards of its own.
const STACKS: [&[usize]; 3] = [&[0, 4, 5], &[1, 6, 3], &[2, 7]];
/// The room of the names of the settings in a card.
const NAMES_WIDTH: f32 = 150.0;
/// The length of a tile of a map.
const TILE: i64 = 18;
/// The English language, for the lists.
const ENGLISH: usize = 2;
const FIRST_ZONE: usize = 6;

pub struct ZonePage {
    opened_for: Option<(PathBuf, PathBuf)>,
    store: Option<Store>,
    error: Option<String>,
    zone: usize,
    /// The map as the page has it, as it is on the card, and as it is in the game.
    edit: Option<Edit>,
    saved: Option<Edit>,
    game: Option<Edit>,
    changed: Vec<usize>,
    /// The files of the names of the places, as they are on the card.
    name_files: Vec<Option<TextFile>>,
    /// The cameras of the game for the area of the Camera tab: the area, the camera that it uses, the cameras.
    game_cameras: Option<(usize, u16, Vec<Camera>)>,
    /// The names of the places in English, by their line, for the menu.
    places: Vec<(u16, String)>,
    musics: Vec<(i64, String)>,
    /// The musics that the user added in the page Music.
    added_musics: Vec<(i64, String)>,
    language: usize,
    /// The camera that the Camera tab shows.
    camera_shown: usize,
    status: Option<(bool, String)>,
    reset_open: bool,
    /// What the button Reset puts back: the settings, the water, the camera, the name.
    reset_parts: [bool; 4],
    /// The map that the user chose while the open one had changes: the window asks first.
    pending: Option<usize>,
    /// The map that the pages of the maps share.
    shared_map: widget::SharedMap,
    history: History<Option<Edit>>,
}

impl Default for ZonePage {
    fn default() -> Self {
        ZonePage { opened_for: None, store: None, error: None, zone: FIRST_ZONE, edit: None, saved: None, game: None, changed: Vec::new(), name_files: Vec::new(), game_cameras: None, places: Vec::new(), musics: lists::musics(None), added_musics: Vec::new(), language: gen6_ui::language::preferred(), camera_shown: 0, status: None, reset_open: false, reset_parts: [true; 4], pending: None, history: History::default(), shared_map: Default::default() }
    }
}

/// The name of a map in the menus.
fn map_label(zone: usize) -> String {
    gen6_overworld::names::map_label(zone)
}

/// The name of a value with its ↺ when it is not the one of the game.
fn name_cell(ui: &mut egui::Ui, label: &str, note: &str, settings: &mut Settings, game: &Settings, field: Field) {
    let changed = settings.get(field) != game.get(field);
    let back = ui
        .horizontal(|ui| {
            let (name, back) = widget::field_name(ui, label, changed);
            if !note.is_empty() {
                name.on_hover_text(note);
                widget::help(ui, note);
            }
            back
        })
        .inner;
    if back {
        settings.set(field, game.get(field));
    }
}

/// A line of a grid: a menu of the names of a list. `hints` says what each entry does, in the same order (empty: nothing to say).
fn list_row(ui: &mut egui::Ui, label: &str, note: &str, settings: &mut Settings, game: &Settings, field: Field, entries: &[(i64, String)], hints: &[&str]) {
    name_cell(ui, label, note, settings, game, field);
    let mut value = settings.get(field);
    let shown = entries.iter().find(|(v, _)| *v == value).map_or_else(|| gen6_ui::picker::numbered(value, gen6_ui::picker::max_of(entries.iter().map(|(v, _)| *v)), "Unknown"), |(v, name)| if name.starts_with('#') { name.clone() } else { gen6_ui::picker::numbered(v, gen6_ui::picker::max_of(entries.iter().map(|(v, _)| *v)), name) });
    let width = menu_width(ui);
    let combo = gen6_ui::menu::ComboBox::from_id_salt(("zone_list", field.key)).selected_text(shown.clone()).width(width).height(360.0).show_ui(ui, |ui| {
        for (place, (v, name)) in entries.iter().enumerate() {
            let text = if name.starts_with('#') { name.clone() } else { gen6_ui::picker::numbered(v, gen6_ui::picker::max_of(entries.iter().map(|(v, _)| *v)), name) };
            let mut row = gen6_ui::widget::menu_row(ui, *v == value, text);
            if let Some(hint) = hints.get(place) {
                row = row.on_hover_text(*hint);
            }
            if row.clicked() {
                value = *v;
            }
        }
    });
    if let Some(hint) = entries.iter().position(|(v, _)| *v == value).and_then(|place| hints.get(place)) {
        combo.response.clone().on_hover_text(*hint);
    } else if hints.is_empty() {
        // A long name is cut in the closed menu: the whole name shows under the pointer.
        combo.response.clone().on_hover_text(shown);
    }
    let values: Vec<i64> = entries.iter().map(|(v, _)| *v).collect();
    focus::combo_arrows(ui, &combo.response, &mut value, &values);
    settings.set(field, value);
    ui.end_row();
}

fn numbered(list: &[&str]) -> Vec<(i64, String)> {
    list.iter().enumerate().map(|(n, name)| (n as i64, name.to_string())).collect()
}

/// A line of a grid: a check box.
fn flag_row(ui: &mut egui::Ui, label: &str, note: &str, settings: &mut Settings, game: &Settings, field: Field) {
    name_cell(ui, label, note, settings, game, field);
    let mut on = settings.get(field) != 0;
    widget::checkbox(ui, &mut on, "").on_hover_text(note);
    settings.set(field, i64::from(on));
    ui.end_row();
}

/// A line of a grid: a number.
fn number_row(ui: &mut egui::Ui, label: &str, note: &str, settings: &mut Settings, game: &Settings, field: Field) {
    name_cell(ui, label, note, settings, game, field);
    let mut value = settings.get(field);
    let (low, high) = Settings::range(field);
    widget::spin(ui, &mut value, low as f64, high as f64);
    settings.set(field, value);
    ui.end_row();
}

/// A place of a map, with the widget of the places (the picture, the map, the tiles, the height). The file keeps distances: a tile is
/// [`TILE`] long, and the place inside the tile stays as it was. Without `map_field` the map is `own_map`, and it is not a choice.
fn place_card(ui: &mut egui::Ui, id: &str, settings: &mut Settings, game: &Settings, map_field: Option<Field>, [x, z, height]: [Field; 3], maps: Option<&[(u16, String)]>, own_map: u16) {
    let map = map_field.map_or(own_map, |field| settings.get(field) as u16);
    let (tile_x, tile_z) = (settings.get(x).div_euclid(TILE) as i32, settings.get(z).div_euclid(TILE) as i32);
    let mut fields = gen6_overworld::PlaceFields { map, x: tile_x, z: tile_z, height: settings.get(height) as f32 };
    let shows = gen6_overworld::PlaceShows { lock_map: map_field.is_none(), height: true };
    if gen6_overworld::place_widget_with(ui, id, "Map Properties", &mut fields, maps, true, shows) {
        if let Some(field) = map_field {
            settings.set(field, i64::from(fields.map));
        }
        let moved = |field: Field, tile: i32, was: i32, settings: &mut Settings| {
            if tile != was {
                settings.set(field, i64::from(tile) * TILE + settings.get(field).rem_euclid(TILE));
            }
        };
        moved(x, fields.x, tile_x, settings);
        moved(z, fields.z, tile_z, settings);
        settings.set(height, fields.height as i64);
    }
    let all = map_field.into_iter().chain([x, z, height]);
    if all.clone().any(|field| settings.get(field) != game.get(field)) {
        ui.horizontal(|ui| {
            ui.label(widget::hint("Not the place of the game."));
            if widget::button(ui, "Back to the game") {
                for field in all {
                    settings.set(field, game.get(field));
                }
            }
        });
    }
}

/// A grid of two columns.
fn grid(ui: &mut egui::Ui, id: &str, rows: impl FnOnce(&mut egui::Ui)) {
    egui::Grid::new(id).num_columns(2).spacing(egui::vec2(8.0, 4.0)).show(ui, rows);
}

/// The width of a menu in a card: what the card has beside the names.
fn menu_width(ui: &egui::Ui) -> f32 {
    // In a cell of a grid, the room of the card is not known: the size of the card comes from the card itself.
    ui.data(|d| d.get_temp::<f32>(egui::Id::new("zone_card_width"))).map_or(220.0, |width| (width - NAMES_WIDTH).clamp(130.0, 300.0))
}

impl ZonePage {
    fn open(&mut self, dump: &Dump, sd: Option<&SdCard>) {
        self.edit = None;
        self.status = None;
        self.pending = None;
        self.game_cameras = None;
        match Store::open(dump) {
            Ok(store) => {
                self.store = Some(store);
                self.error = None;
                self.refresh_names(sd);
                self.refresh_changed(sd);
                self.load(sd, self.zone);
            }
            Err(message) => (self.store, self.error) = (None, Some(message)),
        }
    }

    /// Reads the names of the places again, and makes the list of the places for the menu.
    fn refresh_names(&mut self, sd: Option<&SdCard>) {
        let Some(store) = &self.store else { return };
        self.name_files = store.name_files(sd);
        // A name, then its second text, for each place.
        self.places = self.name_files.get(ENGLISH).and_then(Option::as_ref).map_or_else(Vec::new, |file| {
            let lines = (0..file.len().min(1024) as u16).step_by(2);
            lines.filter_map(|line| file.text(line as usize).filter(|name| !name.is_empty()).map(|name| (line, gen6_ui::picker::numbered(line, 1024, &name)))).collect()
        });
    }

    fn refresh_changed(&mut self, sd: Option<&SdCard>) {
        if let Some(store) = &self.store {
            self.changed = store.changed_zones(sd);
        }
    }

    fn load(&mut self, sd: Option<&SdCard>, zone: usize) {
        let Some(store) = &self.store else { return };
        self.zone = zone;
        self.history.clear();
        // A new map is not in the game: its values are compared with themselves.
        let new = zone >= store.zone_count();
        match store.edit(sd, zone).and_then(|edit| {
            let game = if new { edit.clone() } else { store.edit(None, zone)? };
            Ok((edit, game))
        }) {
            Ok((edit, game)) => {
                self.camera_shown = edit.camera as usize;
                (self.saved, self.edit, self.game) = (Some(edit.clone()), Some(edit), Some(game));
            }
            Err(message) => {
                (self.saved, self.edit, self.game) = (None, None, None);
                self.status = Some((false, message));
            }
        }
    }

    /// True when the open map is not as it is on the card. A name counts only when its text is not the one of the card.
    fn dirty(&self) -> bool {
        let (Some(edit), Some(saved)) = (&self.edit, &self.saved) else { return false };
        (edit.settings, edit.water, edit.area, edit.camera) != (saved.settings, saved.water, saved.area, saved.camera)
            || edit.cameras != saved.cameras
            || edit.names.iter().any(|(&(language, line), name)| data::name_of(&self.name_files, language, line).as_ref() != Some(name))
    }

    fn save(&mut self, sd: &SdCard) {
        let (Some(store), Some(edit)) = (&self.store, &self.edit) else { return };
        match store.save(sd, edit) {
            Ok(()) => {
                self.saved = self.edit.clone();
                self.status = Some((true, "Saved.".to_string()));
                self.refresh_names(Some(sd));
                self.refresh_changed(Some(sd));
            }
            Err(message) => self.status = Some((false, message)),
        }
    }

    /// Puts the parts that are checked back to the game, and writes the map.
    fn reset(&mut self, sd: &SdCard) {
        let (Some(store), Some(edit), Some(game)) = (&self.store, &mut self.edit, &self.game) else { return };
        let [settings, water, camera, name] = self.reset_parts;
        if settings {
            edit.settings = game.settings;
        }
        if water {
            edit.water = game.water;
        }
        // The cameras are the ones of the area of the settings.
        let area = edit.settings.get(data::AREA) as usize;
        if camera || area != edit.area {
            match store.cameras(if camera { None } else { Some(sd) }, area) {
                Ok((used, cameras)) => (edit.area, edit.camera, edit.cameras) = (area, used, cameras),
                Err(message) => {
                    self.status = Some((false, message));
                    return;
                }
            }
        }
        if name {
            for (&(language, line), text) in edit.names.iter_mut() {
                if let Some(original) = store.game_name_file(language).and_then(|file| file.text(line)) {
                    *text = original;
                }
            }
        }
        data::add_names(&self.name_files, edit);
        self.save(sd);
    }

    fn export(&mut self, sd: Option<&SdCard>) {
        let Some(store) = &self.store else { return };
        let Some(path) = gen6_ui::dialog::FileDialog::new().set_title("Export the settings of all the maps").set_file_name("maps.csv").add_filter("CSV", &["csv"]).save_file() else { return };
        let result = store.to_csv(sd).and_then(|csv| std::fs::write(&path, csv).map_err(|e| e.to_string()));
        self.status = Some(match result {
            Ok(()) => (true, format!("Exported to {}.", path.display())),
            Err(message) => (false, format!("{}: {message}", path.display())),
        });
    }

    fn import(&mut self, sd: &SdCard) {
        let Some(path) = gen6_ui::dialog::FileDialog::new().set_title("Import settings of maps").add_filter("CSV", &["csv"]).pick_file() else { return };
        let Some(store) = &self.store else { return };
        let result = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display())).and_then(|csv| store.import_csv(sd, &csv));
        match result {
            Ok(count) => {
                self.refresh_changed(Some(sd));
                self.load(Some(sd), self.zone);
                self.status = Some((true, format!("Imported: {count} map(s) changed.")));
            }
            Err(message) => self.status = Some((false, message)),
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui, sd: Option<&SdCard>) {
        let dirty = self.dirty();
        let mut chosen = self.zone;
        let mut clicks = widget::ActionClicks::default();
        widget::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(widget::hint("Map"));
                let count = self.store.as_ref().map_or(0, Store::zone_count);
                let changed = self.changed.clone();
                let made = sd.map(Store::made_maps).unwrap_or_default();
                let new = self.zone >= count;
                let mut value = self.zone as u16;
                picker(ui, "zone_map", &map_label(self.zone), 360.0, &mut value, None, || {
                    let entry = |zone: usize| (zone as u16, map_label(zone));
                    let mut groups = Vec::new();
                    if !made.is_empty() {
                        groups.push(Group { title: "Made by you".to_string(), entries: made.iter().map(|&z| entry(z)).collect() });
                    }
                    if !changed.is_empty() {
                        groups.push(Group { title: "Changed by you".to_string(), entries: changed.iter().map(|&z| entry(z)).collect() });
                    }
                    groups.push(Group { title: "Maps of the game".to_string(), entries: (0..count).map(entry).collect() });
                    groups
                });
                chosen = value as usize;
                let card = sd.is_some() && self.edit.is_some();
                clicks = widget::action_bar(
                    ui,
                    widget::ActionBar {
                        export: Some(self.store.is_some()),
                        import: Some(card),
                        reset: Some(card && !new),
                        notes: widget::ActionNotes { export: "Writes the settings of all the maps in a CSV file.", import: "Reads a CSV file of settings of maps and writes the maps that change.", reset: "Puts this map back to the game: choose the parts in the window.", ..Default::default() },
                        ..Default::default()
                    },
                );
                self.history.buttons(ui, self.edit.is_some());
                if dirty {
                    widget::badge(ui, "Not saved", color::amber());
                } else if new || self.changed.contains(&self.zone) {
                    widget::badge(ui, "From the SD card", color::TEAL);
                } else {
                    widget::badge(ui, "From the romfs", color::GREEN);
                }
            });
            if sd.is_none() {
                ui.label(egui::RichText::new("The SD card is not chosen: you can look and export, but nothing can be saved.").color(color::amber()));
            }
            if let Some((good, message)) = &self.status {
                ui.label(egui::RichText::new(message).color(if *good { color::GREEN } else { color::ROSE }));
            }
        });
        if chosen != self.zone {
            if dirty {
                self.pending = Some(chosen);
            } else {
                self.status = None;
                self.load(sd, chosen);
            }
        }
        if clicks.export {
            self.export(sd);
        }
        if let (true, Some(sd)) = (clicks.import, sd) {
            self.import(sd);
        }
        self.reset_open |= clicks.reset;
    }

    fn windows(&mut self, ctx: &egui::Context, sd: Option<&SdCard>) {
        if let Some(zone) = self.pending {
            let what = format!("the map {}", map_label(self.zone));
            match widget::unsaved_window(ctx, &what) {
                Some(widget::Unsaved::Save) => {
                    if let Some(sd) = sd {
                        self.save(sd);
                    }
                    if !self.dirty() {
                        self.load(sd, zone);
                    }
                    self.pending = None;
                }
                Some(widget::Unsaved::Discard) => {
                    self.load(sd, zone);
                    self.pending = None;
                }
                Some(widget::Unsaved::Stay) => self.pending = None,
                None => {}
            }
        }
        let what = format!("The map {}", map_label(self.zone));
        let [settings, water, camera, name] = &mut self.reset_parts;
        let mut parts = vec![("Settings", settings), ("Name of the place", name)];
        // X and Y have no water and no edited camera.
        if !gen6_core::game::Game::current().is_x_y() {
            parts.insert(1, ("Water", water));
            parts.insert(2, ("Camera of its scenery", camera));
        }
        if widget::reset_window(ctx, &mut self.reset_open, &what, &mut parts) {
            if let Some(sd) = sd {
                self.reset(sd);
            }
        }
    }

    fn place_tab(&mut self, ui: &mut egui::Ui, edit: &mut Edit, game: &Edit) {
        let places = self.places.clone();
        let musics: Vec<(i64, String)> = self.added_musics.iter().chain(&self.musics).cloned().collect();
        grid(ui, "zone_place", |ui| {
            name_cell(ui, "Place", "The name that the game shows for this map. Many maps can use the same place.", &mut edit.settings, &game.settings, data::PLACE_NAME);
            let mut line = edit.settings.get(data::PLACE_NAME) as u16;
            let shown = places.iter().find(|(l, _)| *l == line).map_or_else(|| gen6_ui::picker::numbered(line, 1024, "Unknown"), |(_, name)| name.clone());
            picker(ui, "zone_place_name", &shown, menu_width(ui), &mut line, None, || vec![Group { title: String::new(), entries: places.clone() }]);
            edit.settings.set(data::PLACE_NAME, i64::from(line));
            ui.end_row();

            // The language of the name of the place.
            ui.label(widget::hint("Language")).on_hover_text("The language of the texts that the page shows and changes.");
            gen6_ui::language::menu(ui, "zone_language", &mut self.language, Some(menu_width(ui)));
            ui.end_row();

            data::add_names(&self.name_files, edit);
            let line = edit.settings.get(data::PLACE_NAME) as usize;
            let language = self.language;
            let original = self.store.as_ref().and_then(|s| s.game_name_file(language)).and_then(|file| file.text(line));
            let changed = original.is_some() && edit.names.get(&(language, line)) != original.as_ref();
            let back = ui
                .horizontal(|ui| {
                    let (name, back) = widget::field_name(ui, "Name of the place", changed);
                    name.on_hover_text("A change of this text shows on every map that uses this place.");
                    back
                })
                .inner;
            ui.horizontal(|ui| {
                let key = (self.language, line);
                if let Some(text) = edit.names.get_mut(&key) {
                    gen6_ui::game_text::edit_line(ui, ("zone_name", key), text, menu_width(ui) - 30.0);
                }
            });
            if back {
                if let Some(original) = original {
                    edit.names.insert((language, line), original);
                }
            }
            ui.end_row();

            list_row(ui, "Name window", "How the name shows when the player comes in.", &mut edit.settings, &game.settings, data::NAME_WINDOW, &numbered(&NAME_WINDOWS), &[]);
            list_row(ui, "Music", "The music of the map.", &mut edit.settings, &game.settings, data::MUSIC, &musics, &[]);
            list_row(ui, "Weather", "The weather when the player comes in. Scripts can change it.", &mut edit.settings, &game.settings, data::WEATHER, &numbered(&WEATHERS), &[]);
            list_row(ui, "Battle background", "The place that shows behind the Pokémon in a battle on this map.", &mut edit.settings, &game.settings, data::BATTLE_BACKGROUND, &numbered(&BATTLE_BACKGROUNDS), &[]);
            let changes: Vec<(i64, String)> = MAP_CHANGES.iter().map(|&(value, name, _)| (value, name.to_string())).collect();
            let hints = MAP_CHANGES.map(|(_, _, hint)| hint);
            let note = "The fade of the screen when the player goes through a door or an exit. The game looks at this value of the two maps. Maps that touch have no fade.";
            list_row(ui, "Door fade", note, &mut edit.settings, &game.settings, data::MAP_CHANGE, &changes, &hints);
        });
    }

    fn rules_tab(ui: &mut egui::Ui, edit: &mut Edit, game: &Edit) {
        let (settings, game) = (&mut edit.settings, &game.settings);
        grid(ui, "zone_rules", |ui| {
            flag_row(ui, "Fly", "The player can use Fly from this map.", settings, game, data::FLY);
            flag_row(ui, "Bicycle", "The player can ride a Bicycle.", settings, game, data::BICYCLE);
            flag_row(ui, "Bicycle music", "The music changes while the player rides the Bicycle.", settings, game, data::BICYCLE_MUSIC);
            flag_row(ui, "Running", "The player can run.", settings, game, data::RUNNING);
            flag_row(ui, "Roller Skates", "The player can use Roller Skates (X and Y).", settings, game, data::ROLLER_SKATES);
            flag_row(ui, "Escape Rope", "The player can leave with an Escape Rope or Dig.", settings, game, data::ESCAPE_ROPE);
            flag_row(ui, "Dowsing Machine", "The player can use the Dowsing Machine.", settings, game, data::DOWSING);
            flag_row(ui, "Communication", "The functions that talk to other players work.", settings, game, data::COMMUNICATION);
        });
    }

    fn look_tab(ui: &mut egui::Ui, edit: &mut Edit, game: &Edit) {
        let (settings, game_settings) = (&mut edit.settings, &game.settings);
        grid(ui, "zone_look", |ui| {
            flag_row(ui, "Sky", "The sky is drawn around the map.", settings, game_settings, data::SKY);
            flag_row(ui, "Glow", "The bright things shine around them.", settings, game_settings, data::BLOOM);
            flag_row(ui, "Dark cave", "The map is dark until the player uses Flash.", settings, game_settings, data::FLASH);
            flag_row(ui, "Echo", "The sounds have an echo.", settings, game_settings, data::REVERB);
            flag_row(ui, "3D", "The map shows in relief on the console, with its 3D slider.", settings, game_settings, data::STEREO);
            flag_row(ui, "Idle motions", "The player moves a little while standing.", settings, game_settings, data::IDLE_MOTION);
            flag_row(ui, "Visible breath", "The breath of the player shows in the cold.", settings, game_settings, data::BREATH);
            number_row(ui, "Lights", "How many lights can light the map at the same time. The game uses 4 everywhere: keep 4 if you are not sure.", settings, game_settings, data::LIGHTS);
        });
    }

    fn water_card(ui: &mut egui::Ui, edit: &mut Edit, game: &Edit) {
        grid(ui, "zone_water", |ui| {
            for surface in 0..4 {
                let changed = edit.water.on(surface) != game.water.on(surface) || edit.water.height(surface) != game.water.height(surface);
                let back = ui.horizontal(|ui| widget::field_name(ui, &format!("Surface {}", surface + 1), changed).1).inner;
                ui.horizontal(|ui| {
                    let mut on = edit.water.on(surface);
                    widget::checkbox(ui, &mut on, "On");
                    edit.water.set_on(surface, on);
                    let mut height = edit.water.height(surface);
                    ui.label(widget::hint("Height"));
                    widget::spin(ui, &mut height, f64::from(i16::MIN), f64::from(i16::MAX));
                    edit.water.set_height(surface, height);
                });
                if back {
                    edit.water.set_on(surface, game.water.on(surface));
                    edit.water.set_height(surface, game.water.height(surface));
                }
                ui.end_row();
            }
        });
    }

    fn fly_card(ui: &mut egui::Ui, edit: &mut Edit, game: &Edit, count: usize) {
        let list: Vec<(u16, String)> = (0..count).map(|z| (z as u16, map_label(z))).collect();
        let fields = [data::FLY_X, data::FLY_Z, data::FLY_Y];
        place_card(ui, "zone_fly", &mut edit.settings, &game.settings, Some(data::FLY_MAP), fields, Some(&list), edit.zone as u16);
    }

    fn start_card(ui: &mut egui::Ui, edit: &mut Edit, game: &Edit) {
        // The player starts on this map: its number is not a choice.
        let fields = [data::START_X, data::START_Z, data::START_Y];
        place_card(ui, "zone_start", &mut edit.settings, &game.settings, None, fields, None, edit.zone as u16);
    }

    fn camera_tab(&mut self, ui: &mut egui::Ui, edit: &mut Edit, game: &Edit) {
        let maps = self.store.as_ref().map_or(0, |store| store.maps_of_area(edit.area));
        ui.label(widget::hint(&format!("Scenery {}: its cameras are shared by {maps} map(s).", edit.area)));
        ui.add_space(6.0);
        // The game values are the ones of the same area (the area of the map can be changed).
        if self.game_cameras.as_ref().map(|c| c.0) != Some(edit.area) {
            self.game_cameras = self.store.as_ref().and_then(|store| store.cameras(None, edit.area).ok()).map(|(used, cameras)| (edit.area, used, cameras));
        }
        let (original_used, original) = self.game_cameras.as_ref().map_or((game.camera, &game.cameras), |c| (c.1, &c.2));
        let mut shown_camera = self.camera_shown;
        let entries: Vec<(usize, String)> = (0..CAMERA_COUNT).map(|n| (n, gen6_ui::picker::numbered(n, CAMERA_COUNT, "Camera"))).collect();
        let menu = |ui: &mut egui::Ui, id: &str, value: &mut usize| {
            let combo = gen6_ui::menu::ComboBox::from_id_salt(id).selected_text(gen6_ui::picker::numbered(*value, CAMERA_COUNT, "Camera")).width(130.0).height(420.0).show_ui(ui, |ui| {
                for (n, name) in &entries {
                    gen6_ui::widget::menu_value(ui, value, *n, name);
                }
            });
            let values: Vec<usize> = entries.iter().map(|(n, _)| *n).collect();
            focus::combo_arrows(ui, &combo.response, value, &values);
        };
        grid(ui, "zone_camera_choice", |ui| {
            let back = ui
                .horizontal(|ui| {
                    let (name, back) = widget::field_name(ui, "Camera of the scenery", edit.camera != original_used);
                    name.on_hover_text("The camera that the maps of this scenery use.");
                    back
                })
                .inner;
            let mut used = usize::from(edit.camera);
            menu(ui, "zone_camera_used", &mut used);
            if back {
                used = usize::from(original_used);
            }
            if used != usize::from(edit.camera) {
                shown_camera = used;
            }
            edit.camera = used as u16;
            ui.end_row();
            ui.label(widget::hint("Values of")).on_hover_text("A scenery has 16 cameras. Scripts and places of a map can ask for another one.");
            menu(ui, "zone_camera_shown", &mut shown_camera);
            ui.end_row();
        });
        ui.add_space(8.0);
        let shown = shown_camera.min(CAMERA_COUNT - 1);
        let (Some(camera), Some(game_camera)) = (edit.cameras.get_mut(shown), original.get(shown)) else { return };
        grid(ui, "zone_camera_values", |ui| {
            for value in &CAMERA_VALUES {
                let changed = camera.value(value.at) != game_camera.value(value.at);
                let back = ui
                    .horizontal(|ui| {
                        let (name, back) = widget::field_name(ui, value.name, changed);
                        name.on_hover_text(value.note);
                        back
                    })
                    .inner;
                let mut number = camera.value(value.at);
                if widget::decimal(ui, &mut number, value.speed as f32, f32::MIN..=f32::MAX).on_hover_text(value.note).changed() {
                    camera.set_value(value.at, number);
                }
                if back {
                    camera.set_value(value.at, game_camera.value(value.at));
                }
                ui.end_row();
            }
            let changed = camera.blend_frames() != game_camera.blend_frames();
            let back = ui
                .horizontal(|ui| {
                    let (name, back) = widget::field_name(ui, "Move time", changed);
                    name.on_hover_text("The number of frames that the game takes to move to this camera.");
                    back
                })
                .inner;
            let mut frames = camera.blend_frames();
            widget::spin(ui, &mut frames, 0.0, 600.0);
            camera.set_blend_frames(if back { game_camera.blend_frames() } else { frames });
            ui.end_row();
        });
        self.camera_shown = shown_camera;
    }

    fn advanced_tab(&self, ui: &mut egui::Ui, edit: &mut Edit, game: &Edit) {
        ui.label(egui::RichText::new("These values choose the files of the map. A wrong value can stop the game.").color(color::amber()));
        let areas = self.store.as_ref().map_or(0, Store::area_count) as i64;
        let (settings, game) = (&mut edit.settings, &game.settings);
        grid(ui, "zone_advanced", |ui| {
            number_row(ui, "Scenery", "The textures, the objects, the lights and the cameras. Several maps can share one.", settings, game, data::AREA);
            number_row(ui, "Matrix", "The blocks of ground of the map.", settings, game, data::MATRIX);
            number_row(ui, "Text file of the scripts", "", settings, game, data::SCRIPT_TEXT);
            number_row(ui, "Event file", "", settings, game, data::EVENT_FILE);
            number_row(ui, "Town Map group", "The first map of the group of maps that share a point on the Town Map. A group with a higher number than the map stops the game.", settings, game, data::GROUP);
            number_row(ui, "Special sequence", "A sequence of the field for some maps. 65535: none.", settings, game, data::UNIQUE_SEQUENCE);
            number_row(ui, "Pokémon memory", "The place that a Pokémon remembers when it is met or does something here.", settings, game, data::MEMORY);
            number_row(ui, "Resource kind", "", settings, game, data::RESOURCE_KIND);
            number_row(ui, "Character model set", "", settings, game, data::MODEL_SET);
        });
        if areas > 0 && settings.get(data::AREA) >= areas {
            settings.set(data::AREA, areas - 1);
        }
    }

    /// All the settings of the map in small cards, in as many columns as the window has room for.
    fn cards(&mut self, ui: &mut egui::Ui, sd: Option<&SdCard>) {
        let (Some(mut edit), Some(game)) = (self.edit.take(), self.game.clone()) else { return };
        let count = self.store.as_ref().map_or(0, Store::zone_count);
        self.added_musics = sd.map(lists::added_musics).unwrap_or_default();
        egui::ScrollArea::vertical().id_salt("zone_cards").auto_shrink([false, false]).show(ui, |ui| {
            widget::card_stacks(ui, "zone_cards", COLUMN_MIN, COLUMN_MAX, &STACKS, |ui, number| {
                widget::card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    let width = ui.available_width();
                    ui.data_mut(|d| d.insert_temp(egui::Id::new("zone_card_width"), width));
                    let title = ["Place", "Rules", "Look", "Water", "Default position", "Fly", "Camera", "Files"][number];
                    let label = ui.label(widget::title(title));
                    let xy = gen6_core::game::Game::current().is_x_y();
                    match number {
                        3 | 6 if xy => {
                            ui.label(widget::hint(if number == 3 { "The file of a map of X and Y has no water." } else { "The cameras of X and Y are not edited yet." }));
                        }
                        4 | 5 if xy => {
                            ui.label(widget::hint("X and Y keep this position in another way: it is not edited yet."));
                        }
                        0 => self.place_tab(ui, &mut edit, &game),
                        1 => ZonePage::rules_tab(ui, &mut edit, &game),
                        2 => ZonePage::look_tab(ui, &mut edit, &game),
                        3 => ZonePage::water_card(ui, &mut edit, &game),
                        4 => {
                            label.on_hover_text("Where the game puts the player on this map when it gives no exact place: a new game, the return after the Hall of Fame, and a change of map without an arrival point.");
                            ZonePage::start_card(ui, &mut edit, &game);
                        }
                        5 => {
                            label.on_hover_text("Where the player arrives with Fly, when this map is chosen on the Town Map.");
                            ZonePage::fly_card(ui, &mut edit, &game, count);
                        }
                        6 => self.camera_tab(ui, &mut edit, &game),
                        _ => self.advanced_tab(ui, &mut edit, &game),
                    }
                });
            });
        });
        // Another area: its cameras come with it.
        let area = edit.settings.get(data::AREA) as usize;
        if area != edit.area {
            if let Some(Ok((used, cameras))) = self.store.as_ref().map(|store| store.cameras(sd, area)) {
                (edit.area, edit.camera, edit.cameras) = (area, used, cameras);
            }
        }
        data::add_names(&self.name_files, &mut edit);
        self.edit = Some(edit);
    }
}

impl Module for ZonePage {
    fn title(&self) -> &str {
        "Map Properties"
    }

    fn icon(&self) -> &str {
        "🧭"
    }

    fn unsaved(&self) -> bool {
        self.dirty()
    }

    fn save_changes(&mut self, _ctx: &egui::Context, session: &mut Session) {
        if let Some(sd) = session.sd.as_ref() {
            self.save(sd);
        }
    }

    fn discard_changes(&mut self) -> bool {
        self.edit = self.saved.clone();
        self.history.clear();
        true
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        widget::set_page_focus(ui.ctx(), session.focus_page);
        widget::update_navigation(ui);
        ui.add_space(8.0);
        ui.heading("Map Properties");
        ui.add_space(8.0);
        let Some(dump) = session.dump.as_ref() else {
            widget::missing_card(ui, session.missing().unwrap_or("Choose the dump of the game on the Home page."));
            return;
        };
        let sd = session.sd.clone();
        let now = (dump.root().to_path_buf(), sd.as_ref().map(|sd| sd.root().to_path_buf()).unwrap_or_default());
        if self.opened_for.as_ref() != Some(&now) {
            self.opened_for = Some(now);
            self.musics = lists::musics(Some(dump.root()));
            self.open(dump, sd.as_ref());
        }
        if let Some(message) = &self.error {
            ui.label(egui::RichText::new(message).color(color::ROSE));
            return;
        }
        let visible = ui.is_visible();
        if visible {
            let count = self.store.as_ref().map_or(0, Store::zone_count);
            if let Some(map) = self.shared_map.follow(ui.ctx(), Some(self.zone)).filter(|&map| map < count && !self.dirty()) {
                self.status = None;
                self.load(sd.as_ref(), map);
            }
        }
        self.top_bar(ui, sd.as_ref());
        if visible {
            self.shared_map.share(ui.ctx(), Some(self.zone));
        }
        self.windows(ui.ctx(), sd.as_ref());
        ui.add_space(8.0);
        self.cards(ui, sd.as_ref());
        // Ctrl+Z, Ctrl+Y and the buttons on the open map. A drag is one step.
        if !ui.input(|i| i.pointer.any_down()) {
            self.history.track(ui, self.zone as u64, &mut self.edit);
        }
    }
}

#[cfg(test)]
mod menu_test {
    use super::*;

    /// A name that is longer than the menu does not make the closed menu wider.
    #[test]
    fn a_long_name_does_not_widen_the_menu() {
        let widths = |name: &str| {
            let ctx = egui::Context::default();
            let entries = vec![(0, name.to_string())];
            let mut used = 0.0;
            for _ in 0..3 {
                let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0))), ..Default::default() };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let grid = egui::Grid::new("menu_test").show(ui, |ui| {
                            let mut settings = Settings([0; crate::data::SETTINGS_SIZE]);
                            let game = Settings([0; crate::data::SETTINGS_SIZE]);
                            list_row(ui, "Music", "", &mut settings, &game, data::MUSIC, &entries, &[]);
                        });
                        used = grid.response.rect.width();
                    });
                });
            }
            used
        };
        assert_eq!(widths("Short"), widths("Pokemon Black and White Music - Route 1, the long version of the whole game (yours)"));
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// With the dump: every tab of some maps draws without a change of the map, and a change is undone with the keys.
    #[test]
    fn the_page_draws_every_tab_and_undoes_a_change() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let folder = std::env::temp_dir().join(format!("gen6_zone_page_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open_with(&folder.to_string_lossy(), Some(folder.join("work"))).unwrap();
        let card = sd.clone();
        let mut session = Session { dump: Some(Dump::open(&root).unwrap()), sd: Some(sd), focus_page: true, ..Session::default() };
        let mut page = ZonePage::default();
        let ctx = egui::Context::default();
        let mut frame = |page: &mut ZonePage, input: egui::RawInput| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0))), ..input };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, &mut session));
            });
        };
        frame(&mut page, Default::default());
        let last = page.store.as_ref().unwrap().zone_count() - 1;
        for zone in [0, 6, 100, 300, last] {
            let sd = None;
            page.load(sd, zone);
            for _ in 0..4 {
                frame(&mut page, Default::default());
            }
            assert!(page.edit == page.saved, "map {zone}: the page changed the map by itself");
        }
        page.load(None, 6);
        frame(&mut page, Default::default());
        let fly = page.edit.as_ref().unwrap().settings.get(data::FLY);
        page.edit.as_mut().unwrap().settings.set(data::FLY, 1 - fly);
        frame(&mut page, Default::default());
        assert!(page.unsaved());
        frame(&mut page, gen6_ui::history::test_keys(egui::Key::Z));
        assert!(!page.unsaved(), "undone");
        // A new name is a change; after the save it is not, and it can be undone.
        frame(&mut page, Default::default());
        let line = page.edit.as_ref().unwrap().settings.get(data::PLACE_NAME) as usize;
        let old = page.edit.as_ref().unwrap().names[&(ENGLISH, line)].clone();
        page.edit.as_mut().unwrap().names.insert((ENGLISH, line), "Test Town".to_string());
        frame(&mut page, Default::default());
        assert!(page.unsaved());
        page.save(&card);
        frame(&mut page, Default::default());
        assert!(!page.unsaved(), "saved");
        assert!(page.places.iter().any(|(at, name)| usize::from(*at) == line && name.contains("Test Town")));
        frame(&mut page, gen6_ui::history::test_keys(egui::Key::Z));
        assert_eq!(page.edit.as_ref().unwrap().names[&(ENGLISH, line)], old);
        assert!(page.unsaved(), "the card has the new name");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// With the dump: with the keys alone, a check box of a card is reached and changes.
    #[test]
    fn the_keys_reach_the_check_boxes() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let folder = std::env::temp_dir().join(format!("gen6_zone_keys_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open_with(&folder.to_string_lossy(), Some(folder.join("work"))).unwrap();
        let mut session = Session { dump: Some(Dump::open(&root).unwrap()), sd: Some(sd), focus_page: true, ..Session::default() };
        let mut page = ZonePage::default();
        let ctx = egui::Context::default();
        let mut frame = |page: &mut ZonePage, key: Option<(egui::Key, egui::Modifiers)>| {
            let events = key.map(|(key, modifiers)| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers });
            let modifiers = key.map_or_else(Default::default, |(_, modifiers)| modifiers);
            let screen = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0)));
            for input in [egui::RawInput { screen_rect: screen, events: events.into_iter().collect(), modifiers, ..Default::default() }, egui::RawInput { screen_rect: screen, ..Default::default() }] {
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, &mut session));
                });
            }
        };
        for _ in 0..3 {
            frame(&mut page, None);
        }
        let flags = [data::FLY, data::BICYCLE, data::BICYCLE_MUSIC, data::RUNNING, data::ESCAPE_ROPE, data::SKY, data::BLOOM];
        let read = |page: &ZonePage| flags.map(|flag| page.edit.as_ref().unwrap().settings.get(flag));
        let before = read(&page);
        // Ctrl and an arrow walk from widget to widget; Space changes a check box. Down into the first card, right to the
        // rules, then down their lines.
        for step in 0..30 {
            let way = if step == 2 { egui::Key::ArrowRight } else { egui::Key::ArrowDown };
            frame(&mut page, Some((way, egui::Modifiers::CTRL)));
            frame(&mut page, Some((egui::Key::Space, egui::Modifiers::NONE)));
            if read(&page) != before {
                break;
            }
            // Space opened a menu: Escape closes it.
            frame(&mut page, Some((egui::Key::Escape, egui::Modifiers::NONE)));
        }
        assert_ne!(read(&page), before, "a check box changes with the keys");
        let _ = std::fs::remove_dir_all(&folder);
    }
}
