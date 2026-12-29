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

//! The page: a tab for each kind of settings, and a widget for each setting.

use crate::list::{self, Choices, Kind, Setting, Value, GAMEPLAY, NEW_GAME_PART, PARTS, PATH, SETTINGS, TABS, TITLE_KEYS};
use crate::new_game::{self, StartMap};
use gen6_character::names;
use gen6_ui::picker::{picker, Group};
use gen6_core::{Dump, SdCard};
use gen6_ui::history::History;
use gen6_ui::theme::color;
use gen6_ui::{egui, focus, widget, Module, Session};
use std::path::PathBuf;

pub struct FeaturePage {
    /// The SD card that the page read.
    card: Option<PathBuf>,
    /// The settings that the page changes, and the ones of the card.
    choices: Choices,
    saved: Choices,
    tab: usize,
    /// The part of the open tab that shows.
    part: usize,
    status: Option<(bool, String)>,
    reset_open: bool,
    /// What the button Reset puts back: the open tab, every setting.
    reset_parts: [bool; 2],
    history: History<Choices>,
    /// The dump of the game, to build the menu of the Dynamax button.
    dump: Option<Dump>,
    /// The maps of the game, for the part New game: read when it shows, for one dump.
    maps: Option<(PathBuf, Vec<StartMap>)>,
}

impl Default for FeaturePage {
    fn default() -> Self {
        FeaturePage { card: None, choices: Choices::new(), saved: Choices::new(), tab: 0, part: 0, status: None, reset_open: false, reset_parts: [true, false], history: History::default(), dump: None, maps: None }
    }
}

fn read(sd: &SdCard) -> Choices {
    sd.read(PATH).map_or_else(Choices::new, |bytes| list::parse(&String::from_utf8_lossy(&bytes)).0)
}

/// True for a setting of the page Features: the others are on the page Title Screen, which writes the same file.
fn on_features(key: &str) -> bool {
    !key.starts_with(TITLE_KEYS)
}

/// The settings of the file that a page shows.
pub(crate) fn read_some(sd: &SdCard, shown: fn(&str) -> bool) -> Choices {
    let mut choices = read(sd);
    choices.retain(|key, _| shown(key));
    choices
}

/// Writes the settings of one page and keeps the ones of the other page. Removes the file when no setting changes.
pub(crate) fn write_some(sd: &SdCard, shown: fn(&str) -> bool, mine: &Choices) -> Result<(), String> {
    let mut choices = read(sd);
    choices.retain(|key, _| !shown(key));
    choices.extend(mine.iter().filter(|(key, _)| shown(key)).map(|(key, value)| (key.clone(), *value)));
    if choices.is_empty() {
        if sd.read(PATH).is_none() {
            return Ok(());
        }
        sd.remove(PATH).map(|_| ())?;
    } else {
        sd.write(PATH, list::format(&choices).as_bytes()).map(|_| ())?;
    }
    sd.mark_changed(PATH)
}

/// A menu of the names of a choice.
fn choice_menu(ui: &mut egui::Ui, key: &str, value: &mut i32, names: &[&str]) {
    let shown = usize::try_from(*value).ok().and_then(|at| names.get(at)).map_or_else(|| gen6_ui::picker::numbered(*value, names.len(), "Unknown"), |name| gen6_ui::picker::numbered(*value, names.len(), name));
    let combo = gen6_ui::menu::ComboBox::from_id_salt(("feature", key)).selected_text(shown).width(260.0).height(360.0).show_ui(ui, |ui| {
        for (at, name) in names.iter().enumerate() {
            gen6_ui::widget::menu_value(ui, value, at as i32, &gen6_ui::picker::numbered(at, names.len(), name));
        }
    });
    let values: Vec<i32> = (0..names.len() as i32).collect();
    focus::combo_arrows(ui, &combo.response, value, &values);
}

/// A menu of the characters of the overworld, with a search.
fn character_menu(ui: &mut egui::Ui, key: &str, value: &mut i32) {
    let mut model = u16::try_from(*value).unwrap_or(0);
    let shown = names::NAMES.iter().find(|(id, _)| *id == model).map_or_else(|| gen6_ui::picker::numbered(model, gen6_ui::picker::max_of(names::NAMES.iter().map(|(id, _)| *id)), "Unknown"), |(_, name)| gen6_ui::picker::numbered(model, gen6_ui::picker::max_of(names::NAMES.iter().map(|(id, _)| *id)), name));
    let build = || vec![Group { title: String::new(), entries: names::NAMES.iter().filter(|(id, _)| *id != 0).map(|(id, name)| (*id, gen6_ui::picker::numbered(id, gen6_ui::picker::max_of(names::NAMES.iter().map(|(id, _)| *id)), name))).collect() }];
    if picker(ui, &format!("feature_character_{key}"), &shown, 260.0, &mut model, None, build) {
        *value = i32::from(model);
    }
}

/// The text of a color: `#rrggbb`.
fn hex_text(rgb: u32) -> String {
    format!("#{:06x}", rgb & 0xFF_FFFF)
}

/// A color from a text such as `#ff00ff` (the `#` is optional).
fn parse_hex(text: &str) -> Option<u32> {
    let digits = text.trim().trim_start_matches('#');
    (digits.len() == 6 && digits.chars().all(|c| c.is_ascii_hexdigit())).then(|| u32::from_str_radix(digits, 16).ok()).flatten()
}

/// The text box of a color. With the keys: Enter starts to type, and Enter again stops. A text that is not a color is not applied.
fn hex_field(ui: &mut egui::Ui, key: &str, rgb: &mut u32) {
    let id = ui.make_persistent_id(("feature_hex", key));
    let text_id = id.with("text");
    let mut text: String = ui.data_mut(|d| d.get_temp(text_id)).unwrap_or_else(|| hex_text(*rgb));
    let response = ui.add(egui::TextEdit::singleline(&mut text).id(id).char_limit(7).desired_width(70.0));
    widget::register_focusable(ui, id, response.rect);
    if response.clicked() || response.has_focus() {
        widget::set_active_id(ui, id);
    }
    if widget::is_active(ui, id) && widget::page_has_focus(ui) && !response.has_focus() && !response.lost_focus() && !ui.ctx().wants_keyboard_input() {
        widget::glow(ui, response.rect, 6.0);
        widget::scroll_active_into_view(ui, &response);
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
            response.request_focus();
        }
    }
    if response.changed() {
        if let Some(color) = parse_hex(&text) {
            *rgb = color;
        }
    }
    // Out of the box, it shows the color as it is (the picker may have changed it).
    if !response.has_focus() {
        text = hex_text(*rgb);
    }
    ui.data_mut(|d| d.insert_temp(text_id, text));
}

/// The widget of a setting.
fn value_widget(ui: &mut egui::Ui, setting: &Setting, value: &mut Value) {
    match (setting.kind, value) {
        (Kind::Switch(_), Value::Switch(on)) => {
            let word = if *on { "On" } else { "Off" };
            widget::checkbox(ui, on, word);
        }
        (Kind::Whole { min, max, .. }, Value::Whole(number)) => {
            widget::spin(ui, number, f64::from(min), f64::from(max));
        }
        (Kind::Choice { names, .. }, Value::Whole(number)) => choice_menu(ui, setting.key, number, names),
        (Kind::Character(_), Value::Whole(number)) => character_menu(ui, setting.key, number),
        (Kind::Species(_), Value::Whole(number)) => {
            let mut chosen = ((*number).max(1) as usize, 0);
            // The plugin takes a species: the first form of each one.
            if gen6_species::menus::pokemon_menu(ui, setting.key, &mut chosen, 260.0, Some(&|_, form| form == 0), None) && chosen.0 != 0 {
                *number = chosen.0 as i32;
            }
        }
        (Kind::Decimal { min, max, step, .. }, Value::Decimal(number)) => {
            if widget::decimal(ui, number, step, min..=max).changed() {
                // Steps of 0.1 give long numbers: three decimals are enough.
                *number = (*number * 1000.0).round() / 1000.0;
            }
        }
        (Kind::Color(_), Value::Color(rgb)) => {
            // A row of the height of the number fields: the widgets then stay on one line.
            ui.allocate_ui_with_layout(egui::vec2(380.0, 40.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let mut picked = [(*rgb >> 16) as u8, (*rgb >> 8) as u8, *rgb as u8];
                if ui.color_edit_button_srgb(&mut picked).on_hover_text("Choose the color").changed() {
                    *rgb = u32::from(picked[0]) << 16 | u32::from(picked[1]) << 8 | u32::from(picked[2]);
                }
                hex_field(ui, setting.key, rgb);
            });
        }
        // The value of a line always has the kind of its setting.
        _ => {}
    }
}

impl FeaturePage {
    fn load(&mut self, sd: Option<&SdCard>) {
        self.saved = sd.map_or_else(Choices::new, |sd| read_some(sd, on_features));
        self.choices = self.saved.clone();
        self.history.clear();
        self.status = None;
    }

    /// The Dynamax and Tera buttons are in a layout file of the SD card: it is there when one of the two settings is on, and gone
    /// when both are off.
    fn sync_dynamax_menu(&self, sd: &SdCard) -> Result<(), String> {
        let is_on = |key: &str| matches!(self.choices.get(key), Some(Value::Switch(true)));
        if is_on("battle.dynamax") || is_on("battle.terastallize") {
            let dump = self.dump.as_ref().ok_or("Choose the dump of the game on the Home page first.")?;
            gen6_layout::dynamax::install(dump, sd)
        } else {
            gen6_layout::dynamax::uninstall(sd)
        }
    }

    fn save(&mut self, sd: &SdCard) {
        match write_some(sd, on_features, &self.choices) {
            Ok(()) => {
                let menu = self.sync_dynamax_menu(sd);
                self.saved = self.choices.clone();
                self.status = match menu {
                    Ok(()) => Some((true, "Saved. A running game uses the change in a few seconds. Some changes show at the next map or battle.".to_string())),
                    Err(message) => Some((false, format!("Saved, but the Dynamax menu was not written: {message}"))),
                };
            }
            Err(message) => self.status = Some((false, message)),
        }
    }

    fn export(&mut self) {
        let Some(path) = gen6_ui::dialog::FileDialog::new().set_title("Export the settings of the plugin").set_file_name(PATH).add_filter("Settings", &["ini"]).save_file() else { return };
        self.status = Some(match std::fs::write(&path, list::format(&self.choices)) {
            Ok(()) => (true, format!("Exported to {}.", path.display())),
            Err(error) => (false, format!("{}: {error}", path.display())),
        });
    }

    fn import(&mut self) {
        let Some(path) = gen6_ui::dialog::FileDialog::new().set_title("Import settings of the plugin").add_filter("Settings", &["ini"]).pick_file() else { return };
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let (mut choices, wrong) = list::parse(&text);
                choices.retain(|key, _| on_features(key));
                self.choices = choices;
                let note = if wrong == 0 { String::new() } else { format!(" {wrong} line(s) that are not understood are left out.") };
                self.status = Some((true, format!("Imported.{note}")));
            }
            Err(error) => self.status = Some((false, format!("{}: {error}", path.display()))),
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui, sd: Option<&SdCard>) {
        let dirty = self.choices != self.saved;
        let mut clicks = widget::ActionClicks::default();
        widget::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let card = sd.is_some();
                clicks = widget::action_bar(
                    ui,
                    widget::ActionBar {
                        export: Some(true),
                        import: Some(true),
                        reset: Some(card),
                        notes: widget::ActionNotes { export: "Writes the settings that you changed in a file.", import: "Reads a file of settings.", reset: "Gives settings the value of the game again: choose them in the window.", ..Default::default() },
                        ..Default::default()
                    },
                );
                self.history.buttons(ui, true);
                if dirty {
                    widget::badge(ui, "Not saved", color::amber());
                } else if !self.saved.is_empty() {
                    widget::badge(ui, "From the SD card", color::TEAL);
                } else {
                    widget::badge(ui, "The game", color::GREEN);
                }
                if !self.choices.is_empty() {
                    ui.label(widget::hint(&format!("{} setting(s) changed", self.choices.len())));
                }
            });
            if sd.is_none() {
                ui.label(egui::RichText::new("The SD card is not chosen: nothing can be saved.").color(color::amber()));
            }
            if let Some((good, message)) = &self.status {
                ui.label(egui::RichText::new(message).color(if *good { color::GREEN } else { color::ROSE }));
            }
        });
        if clicks.export {
            self.export();
        }
        if clicks.import {
            self.import();
        }
        if clicks.reset {
            self.reset_parts = [true, false];
            self.reset_open = true;
        }
        let [tab, all] = &mut self.reset_parts;
        let open_tab = format!("The tab {}", TABS[self.tab]);
        if widget::reset_window(ui.ctx(), &mut self.reset_open, "The settings of the plugin", &mut [(&open_tab, tab), ("Every setting", all)]) {
            if let Some(sd) = sd {
                self.reset(sd);
            }
        }
    }

    fn reset(&mut self, sd: &SdCard) {
        let [tab, all] = self.reset_parts;
        let open = self.tab;
        self.choices.retain(|key, _| !(all || tab && list::find(key).is_some_and(|setting| setting.tab == open)));
        self.save(sd);
    }

    /// The cards of the open tab: one for each group of settings.
    fn settings(&mut self, ui: &mut egui::Ui) {
        let in_part = |group: &str| PARTS[self.tab].get(self.part).is_none_or(|(_, groups)| groups.contains(&group));
        let shown: Vec<&Setting> = SETTINGS.iter().filter(|setting| setting.tab == self.tab && in_part(setting.group)).collect();
        let maps = self.maps.as_ref().map_or(&[][..], |(_, maps)| maps);
        setting_cards(ui, &shown, &mut self.choices, maps);
    }
}

/// The switch that cannot be on with this one.
fn other_mount(key: &str) -> Option<&'static str> {
    match key {
        "flight.enabled" => Some("ride.enabled"),
        "ride.enabled" => Some("flight.enabled"),
        _ => None,
    }
}

/// The cards of a list of settings: one for each group.
pub(crate) fn setting_cards(ui: &mut egui::Ui, settings: &[&Setting], choices: &mut Choices, maps: &[StartMap]) {
    let used: Vec<&Setting> = settings.iter().copied().filter(|setting| setting.is_used()).collect();
    for group in used.chunk_by(|a, b| a.group == b.group) {
        widget::card(ui, |ui| {
            ui.set_width(720.0_f32.min(ui.available_width()));
            ui.label(widget::title(group[0].group));
            ui.add_space(4.0);
            egui::Grid::new(("features", group[0].tab, group[0].group)).num_columns(2).spacing(egui::vec2(18.0, 8.0)).min_col_width(300.0).show(ui, |ui| {
                for setting in group {
                    // The first map, the tiles and the height are one widget, as on the other pages of places.
                    if setting.key == new_game::MAP {
                        ui.label("First place");
                        new_game::place_widget(ui, choices, maps);
                        ui.end_row();
                        continue;
                    }
                    if new_game::PLACE[..3].contains(&setting.key) {
                        continue;
                    }
                    let normal = new_game::game_value(setting, choices, maps);
                    let changed = choices.contains_key(setting.key);
                    let back = ui
                        .horizontal(|ui| {
                            let (name, back) = widget::field_name(ui, setting.name, changed);
                            let note = setting.note_in_game();
                            if !note.is_empty() {
                                name.on_hover_text(note);
                                widget::help(ui, note);
                            }
                            back
                        })
                        .inner;
                    let before = choices.get(setting.key).copied().unwrap_or(normal);
                    let mut value = before;
                    if !new_game::value_widget(ui, setting, &mut value, maps) {
                        value_widget(ui, setting, &mut value);
                    } else if setting.key == new_game::MAP && value != before {
                        // The tile and the direction were the ones of the other map.
                        for key in new_game::PLACE {
                            choices.remove(key);
                        }
                    }
                    // Only a value that is not the one of the game goes in the file.
                    if back || value == normal {
                        choices.remove(setting.key);
                    } else {
                        choices.insert(setting.key.to_string(), value);
                        // The game cannot fly and ride at the same time.
                        if let Some(other) = other_mount(setting.key).filter(|_| value != before) {
                            choices.remove(other);
                        }
                    }
                    ui.end_row();
                }
            });
        });
        ui.add_space(10.0);
    }
}

impl Module for FeaturePage {
    fn title(&self) -> &str {
        "Features"
    }

    fn icon(&self) -> &str {
        "🔧"
    }

    fn unsaved(&self) -> bool {
        self.choices != self.saved
    }

    fn save_changes(&mut self, _ctx: &egui::Context, session: &mut Session) {
        if let Some(sd) = session.sd.as_ref() {
            self.save(sd);
        }
    }

    fn discard_changes(&mut self) -> bool {
        self.choices = self.saved.clone();
        self.history.clear();
        true
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        widget::set_page_focus(ui.ctx(), session.focus_page);
        widget::update_navigation(ui);
        ui.add_space(8.0);
        ui.heading("Features");
        ui.add_space(8.0);
        let sd = session.sd.clone();
        self.dump = session.dump.clone();
        let now = sd.as_ref().map(|sd| sd.root().to_path_buf());
        // The first frame reads the card, and again when the user chooses another one.
        if self.card != now {
            self.card = now;
            self.load(sd.as_ref());
        }
        if self.tab == GAMEPLAY && self.part == NEW_GAME_PART {
            if let Some(dump) = &self.dump {
                if self.maps.as_ref().map(|(root, _)| root.as_path()) != Some(dump.root()) {
                    self.maps = Some((dump.root().to_path_buf(), new_game::read_maps(dump, sd.as_ref())));
                }
            }
        }
        self.top_bar(ui, sd.as_ref());
        ui.add_space(8.0);
        if widget::tabs(ui, "features", &TABS, &mut self.tab) {
            self.part = 0;
        }
        ui.add_space(6.0);
        if !PARTS[self.tab].is_empty() {
            let names: Vec<&str> = PARTS[self.tab].iter().map(|(name, _)| *name).collect();
            widget::tabs(ui, "features_part", &names, &mut self.part);
            ui.add_space(6.0);
        }
        egui::ScrollArea::vertical().id_salt(("features_scroll", self.tab, self.part)).auto_shrink([false, false]).show(ui, |ui| self.settings(ui));
        if !ui.input(|i| i.pointer.any_down()) {
            self.history.track(ui, 0, &mut self.choices);
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn card(name: &str) -> (SdCard, PathBuf) {
        let folder = std::env::temp_dir().join(format!("gen6_feature_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        (SdCard::open_with(&folder.to_string_lossy(), Some(folder.join("work"))).unwrap(), folder)
    }

    #[test]
    fn a_colour_is_read_from_its_text() {
        assert_eq!(parse_hex("#ff00ff"), Some(0xFF00FF));
        assert_eq!(parse_hex("00FF80"), Some(0x00FF80));
        assert_eq!(parse_hex(" #123456 "), Some(0x123456));
        assert_eq!(parse_hex("#ff00f"), None);
        assert_eq!(parse_hex("#gg0000"), None);
        assert_eq!(hex_text(0xFF00FF), "#ff00ff");
    }

    #[test]
    fn a_change_is_saved_and_the_values_of_the_game_remove_the_file() {
        let (sd, folder) = card("save");
        let mut page = FeaturePage::default();
        page.choices.insert("battle.hp_gradient".to_string(), Value::Switch(true));
        page.choices.insert("system.game_speed".to_string(), Value::Whole(2));
        page.save(&sd);
        assert_eq!(read(&sd), page.choices);
        assert!(sd.root().join(gen6_core::tables::FEATURES_FILE).exists(), "the plugin reads the file of the SD card");
        // The open tab goes back to the game, the other ones stay.
        page.tab = list::find("battle.hp_gradient").unwrap().tab;
        page.reset_parts = [true, false];
        page.reset(&sd);
        assert_eq!(page.choices.keys().collect::<Vec<_>>(), ["system.game_speed"]);
        page.reset_parts = [false, true];
        page.reset(&sd);
        assert!(sd.read(PATH).is_none() && !folder.join(PATH).exists());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn each_page_keeps_the_settings_of_the_other() {
        let (sd, folder) = card("parts");
        let mut title = crate::TitleOptions::default();
        title.read(Some(&sd));
        title.choices.insert("title.skip_screen".to_string(), Value::Switch(true));
        let mut page = FeaturePage::default();
        page.load(Some(&sd));
        page.choices.insert("battle.hp_gradient".to_string(), Value::Switch(true));
        title.save(&sd).unwrap();
        // The page Features read the card before the other save: it still keeps it.
        page.save(&sd);
        assert_eq!(read(&sd).keys().collect::<Vec<_>>(), ["battle.hp_gradient", "title.skip_screen"]);
        title.reset();
        title.save(&sd).unwrap();
        assert_eq!(read(&sd).keys().collect::<Vec<_>>(), ["battle.hp_gradient"]);
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// With the dump: on the tab New game, an arrow on the list of the directions changes the one of the game.
    #[test]
    fn the_keys_choose_the_direction_of_a_new_game() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let (sd, folder) = card("facing");
        let mut session = Session { dump: Some(Dump::open(&root).unwrap()), sd: Some(sd), focus_page: true, ..Session::default() };
        let mut page = FeaturePage { tab: GAMEPLAY, part: NEW_GAME_PART, ..FeaturePage::default() };
        let ctx = egui::Context::default();
        let mut frame = |page: &mut FeaturePage, key: Option<egui::Key>| {
            for key in [key, None] {
                let events = key.map(|key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() });
                let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0))), events: events.into_iter().collect(), ..Default::default() };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, &mut session));
                });
            }
        };
        frame(&mut page, None);
        assert!(page.choices.is_empty(), "the page shows the game and changes nothing: {:?}", page.choices);
        let widgets = ctx.data(|d| d.get_temp::<Vec<widget::FocusableWidget>>(egui::Id::new("gen6_focusable_widgets"))).unwrap();
        let chosen = widgets.iter().any(|one| {
            page.choices.clear();
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("gen6_active_widget"), one.id));
            frame(&mut page, None);
            // An arrow changes a value and opens no window.
            frame(&mut page, Some(egui::Key::ArrowUp));
            // Up from the direction of the game: Left is before Right; X and Y start from "The one of the game", after Right.
            let before = if gen6_core::game::Game::current().is_x_y() { 3 } else { 2 };
            page.choices.get("new_game.start_facing") == Some(&Value::Whole(before))
        });
        assert!(chosen, "no list gives the direction with the keys");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// With the keys alone: the ride goes on and turns the flight off.
    #[test]
    fn the_ride_turns_the_flight_off() {
        let (sd, folder) = card("mounts");
        let mut session = Session { sd: Some(sd), focus_page: true, ..Session::default() };
        let mut page = FeaturePage { tab: list::PLAYER, part: 2, ..FeaturePage::default() };
        let ctx = egui::Context::default();
        let mut frame = |page: &mut FeaturePage, key: Option<egui::Key>| {
            for key in [key, None] {
                let events = key.map(|key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() });
                let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 2000.0))), events: events.into_iter().collect(), ..Default::default() };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, &mut session));
                });
            }
        };
        frame(&mut page, None);
        let widgets = ctx.data(|d| d.get_temp::<Vec<widget::FocusableWidget>>(egui::Id::new("gen6_focusable_widgets"))).unwrap();
        // Under the tabs only: the buttons of the top bar open windows.
        let chosen = widgets.iter().filter(|one| one.rect.top() > 200.0).any(|one| {
            page.choices = [("flight.enabled".to_string(), Value::Switch(true))].into();
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("gen6_active_widget"), one.id));
            frame(&mut page, None);
            frame(&mut page, Some(egui::Key::Space));
            page.choices.get("ride.enabled") == Some(&Value::Switch(true)) && !page.choices.contains_key("flight.enabled")
        });
        assert!(chosen, "no box turns the ride on and the flight off");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// With the keys alone: every tab opens without a change, Down goes to a setting, Space changes it, and Ctrl+Z takes it back.
    #[test]
    fn the_keys_reach_the_settings() {
        let (sd, folder) = card("keys");
        let mut session = Session { sd: Some(sd), focus_page: true, ..Session::default() };
        let mut page = FeaturePage::default();
        let ctx = egui::Context::default();
        let mut frame = |page: &mut FeaturePage, input: egui::RawInput| {
            for input in [input, Default::default()] {
                let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0))), ..input };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, &mut session));
                });
            }
        };
        let key = |key| egui::RawInput { events: vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }], ..Default::default() };
        for tab in 0..TABS.len() {
            page.tab = tab;
            frame(&mut page, Default::default());
            assert!(!page.unsaved(), "tab {}: the page changes nothing by itself: {:?}", TABS[tab], page.choices);
        }
        page.tab = 0;
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("gen6_active_widget"), widget::tab_id("features", 0)));
        frame(&mut page, Default::default());
        frame(&mut page, key(egui::Key::ArrowRight));
        frame(&mut page, key(egui::Key::ArrowLeft));
        assert_eq!(page.tab, 0, "the arrows open the tabs");
        page.tab = list::PLUGIN;
        frame(&mut page, Default::default());
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("gen6_active_widget"), widget::tab_id("features", list::PLUGIN)));
        frame(&mut page, Default::default());
        // The first setting of the tab Plugin is a check box.
        frame(&mut page, key(egui::Key::ArrowDown));
        frame(&mut page, key(egui::Key::Space));
        assert_eq!(page.choices.get("system.performance"), Some(&Value::Switch(true)), "{:?}", page.choices);
        frame(&mut page, gen6_ui::history::test_keys(egui::Key::Z));
        assert!(page.choices.is_empty(), "undone: {:?}", page.choices);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
