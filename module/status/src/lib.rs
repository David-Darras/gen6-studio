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

//! The Status Condition page.
//!
//! The page has the status conditions of the game. For each one it shows the icon of the game (six conditions have one, in each language)
//! and the numbers of its reactions in a battle: the chance to thaw, the speed of a paralyzed Pokémon, the HP lost at each turn and so on.
//! The user changes them, and the files go on the SD card, in the folder `status`: the romfs is never changed. The game has no reaction
//! of a status condition in the world.

mod custom;
mod draw;
mod icons;
pub mod reaction;

use custom::Custom;
use icons::{StatusIcons, COUNT};
use reaction::{Reactions, CONDITIONS};
use gen6_core::{Dump, SdCard};
use gen6_species_base::battle_icons;
use gen6_ui::theme::color;
use gen6_ui::{egui, picker, widget, Module, Session};
use std::path::PathBuf;

/// The words that the icons of the game show (as far as the bar has room for them), for the window that draws an icon.
const WORDS: [&str; 6] = ["PARALYZE", "ASLEEP", "FROZEN", "BURNED", "POISONED", "TOXIC"];

/// How many times the icon is enlarged in the big view.
const ZOOM: f32 = 4.0;

pub struct StatusPage {
    root: Option<PathBuf>,
    loaded: bool,
    icons: StatusIcons,
    reactions: Reactions,
    saved_reactions: Reactions,
    /// The status condition that the user added, and the one that is on the SD card.
    custom: Option<Custom>,
    saved_custom: Option<Custom>,
    /// The condition that is open.
    chosen: usize,
    /// The language of the icons that the page shows (the place in the languages of the game).
    language: usize,
    reset_open: bool,
    /// Which window of Export or Import is open: 1 export, 2 import. The choice: false is what is shown, true is all.
    transfer: u8,
    transfer_all: bool,
    /// The parts of the window of Reset: the icon that is shown, all the icons, the reactions that are shown, all the reactions.
    reset_parts: [bool; 4],
    status: Option<(bool, String)>,
    /// The window that draws an icon.
    drawer: Option<Drawer>,
}

/// The small window that draws an icon: the name, the two colors and a preview.
struct Drawer {
    number: usize,
    language: usize,
    text: String,
    colour: [i32; 3],
}

impl Default for StatusPage {
    fn default() -> Self {
        StatusPage {
            root: None,
            loaded: false,
            icons: StatusIcons::default(),
            reactions: Reactions::default(),
            saved_reactions: Reactions::default(),
            custom: None,
            saved_custom: None,
            chosen: 0,
            language: icons::ENGLISH,
            reset_open: false,
            transfer: 0,
            transfer_all: false,
            reset_parts: [true, false, true, false],
            status: None,
            drawer: None,
        }
    }
}

impl StatusPage {
    fn open(&mut self, dump: &Dump) {
        self.root = Some(dump.root().to_path_buf());
        battle_icons::load(dump);
        self.loaded = false;
    }

    fn load(&mut self, sd: Option<&SdCard>) {
        self.icons.load_card(sd);
        let mut problem = None;
        self.reactions = match sd.and_then(|sd| sd.read(reaction::SD_PATH)) {
            Some(bytes) => Reactions::from_csv(&String::from_utf8_lossy(&bytes)).unwrap_or_else(|message| {
                problem = Some(format!("The reaction file of the SD card is not used. {message}"));
                Reactions::default()
            }),
            None => Reactions::default(),
        };
        self.saved_reactions = self.reactions.clone();
        self.custom = match sd.and_then(|sd| sd.read(custom::SD_PATH)) {
            Some(bytes) => Custom::from_csv(&String::from_utf8_lossy(&bytes)).map_err(|message| problem = Some(format!("The file of the new condition is not used. {message}"))).ok(),
            None => None,
        };
        if let (Some(custom), Some(bytes)) = (self.custom.as_mut(), sd.and_then(|sd| sd.read(custom::RULES_PATH))) {
            match Custom::read_rules(&bytes) {
                Ok(rules) => custom.rules = rules,
                Err(message) => problem = Some(format!("The rules of the new condition are not used. {message}")),
            }
        }
        self.saved_custom = self.custom.clone();
        self.status = problem.map(|message| (false, message));
        self.loaded = true;
    }

    fn changed(&self) -> bool {
        self.icons.changed() || self.reactions != self.saved_reactions || self.custom != self.saved_custom
    }

    fn save(&mut self, session: &Session) {
        let Some(sd) = session.sd.as_ref() else { return };
        let result = (|| -> Result<(), String> {
            self.icons.save(sd)?;
            if self.reactions != self.saved_reactions {
                if self.reactions.is_game() {
                    sd.remove(reaction::SD_PATH)?;
                } else {
                    sd.write(reaction::SD_PATH, self.reactions.to_csv().as_bytes()).and_then(|_| sd.mark_changed(reaction::SD_PATH))?;
                }
                self.saved_reactions = self.reactions.clone();
            }
            if self.custom != self.saved_custom {
                match &self.custom {
                    Some(custom) => {
                        let problems = gen6_rules::problems(&custom.rules, gen6_rules::Context::Ability);
                        if let Some(first) = problems.first() {
                            return Err(first.clone());
                        }
                        sd.write(custom::SD_PATH, custom.to_csv().as_bytes()).and_then(|_| sd.mark_changed(custom::SD_PATH))?;
                        sd.write(custom::RULES_PATH, &custom.rules_bytes()).and_then(|_| sd.mark_changed(custom::RULES_PATH))?;
                    }
                    None => {
                        sd.remove(custom::SD_PATH)?;
                        sd.remove(custom::RULES_PATH)?;
                    }
                }
                self.saved_custom = self.custom.clone();
            }
            Ok(())
        })();
        self.status = Some(match result {
            Ok(()) => (true, "Saved. The files are on the SD card.".into()),
            Err(message) => (false, message),
        });
    }

    /// The number of the icon of the condition that is open.
    fn icon(&self) -> Option<usize> {
        match CONDITIONS.get(self.chosen) {
            Some(condition) => condition.icon,
            None => self.custom.as_ref().map(|_| custom::ICON),
        }
    }

    /// True when the condition that is open is the one that the user added.
    fn is_custom(&self) -> bool {
        self.chosen >= CONDITIONS.len() && self.custom.is_some()
    }

    /// The name of the condition that is open.
    fn shown_name(&self) -> String {
        match (CONDITIONS.get(self.chosen), &self.custom) {
            (Some(condition), _) => gen6_ui::picker::numbered(self.chosen, CONDITIONS.len(), condition.name),
            (None, Some(custom)) => gen6_ui::picker::numbered(self.chosen, CONDITIONS.len(), &custom.name),
            _ => String::new(),
        }
    }

    /// Removes the condition that the user added, with its icons.
    fn delete_custom(&mut self) {
        for language in 0..gen6_core::text::LANGUAGES.len() {
            self.icons.reset(custom::ICON, language);
        }
        self.custom = None;
        self.chosen = 0;
        self.status = Some((true, "The condition was removed.".into()));
    }

    fn file_name(number: usize) -> String {
        match CONDITIONS.get(number - 1) {
            Some(condition) => format!("status_{}_{}.png", number, condition.name.to_lowercase().replace(' ', "_")),
            None => format!("status_{number}_new.png"),
        }
    }

    fn export(&mut self, all: bool) {
        let result = if all {
            gen6_ui::dialog::FileDialog::new().pick_folder().map(|folder| {
                let last = if self.custom.is_some() { custom::ICON } else { COUNT };
                let failed: Vec<String> = (1..=last).filter_map(|n| self.icons.export(n, self.language, &folder.join(Self::file_name(n))).err()).collect();
                let written = gen6_core::csv_text::write_file(folder.join("reaction.csv"), self.reactions.to_csv()).map_err(|e| e.to_string()).and_then(|_| match &self.custom {
                    Some(custom) => gen6_core::csv_text::write_file(folder.join("custom.csv"), custom.to_csv()).map_err(|e| e.to_string()),
                    None => Ok(()),
                });
                match (failed.first(), written) {
                    (Some(message), _) => (false, message.clone()),
                    (None, Err(message)) => (false, message),
                    _ => (true, format!("The icons and the reactions are in {}.", folder.display())),
                }
            })
        } else if let Some(number) = self.icon() {
            gen6_ui::dialog::FileDialog::new().set_file_name(Self::file_name(number)).add_filter("PNG picture", &["png"]).save_file().map(|path| match self.icons.export(number, self.language, &path) {
                Ok(()) => (true, format!("The icon is in {}.", path.display())),
                Err(message) => (false, message),
            })
        } else {
            Some((false, "This condition has no icon.".to_string()))
        };
        if result.is_some() {
            self.status = result;
        }
    }

    /// Gives an icon a PNG file. The new condition gets it in every language.
    fn import_icon(&mut self, number: usize, path: &std::path::Path) -> Result<(), String> {
        if number != custom::ICON {
            return self.icons.import(number, self.language, path);
        }
        let image = image::open(path).map_err(|error| format!("{}: {error}", path.display()))?.to_rgba8();
        if image.width() as usize != draw::WIDTH || image.height() as usize != draw::HEIGHT {
            return Err(format!("The icon must have {} × {} pixels. This image has {} × {}.", draw::WIDTH, draw::HEIGHT, image.width(), image.height()));
        }
        self.icons.import_rgba_everywhere(number, &image.into_raw())
    }

    fn import(&mut self, all: bool) {
        let result = if all {
            gen6_ui::dialog::FileDialog::new().pick_folder().map(|folder| {
                let mut done = 0;
                if let Ok(text) = gen6_core::csv_text::read_file(folder.join("custom.csv")) {
                    match Custom::from_csv(&text) {
                        Ok(custom) => {
                            self.custom = Some(custom);
                            done += 1;
                        }
                        Err(message) => return (false, message),
                    }
                }
                let last = if self.custom.is_some() { custom::ICON } else { COUNT };
                for n in 1..=last {
                    let path = folder.join(Self::file_name(n));
                    if path.exists() {
                        if let Err(message) = self.icons.import(n, self.language, &path) {
                            return (false, message);
                        }
                        done += 1;
                    }
                }
                if let Ok(text) = gen6_core::csv_text::read_file(folder.join("reaction.csv")) {
                    match Reactions::from_csv(&text) {
                        Ok(reactions) => {
                            self.reactions = reactions;
                            done += 1;
                        }
                        Err(message) => return (false, message),
                    }
                }
                (done > 0, if done > 0 { format!("{done} files were read.") } else { format!("The folder has no file named like {}.", Self::file_name(1)) })
            })
        } else if let Some(number) = self.icon() {
            gen6_ui::dialog::FileDialog::new().add_filter("PNG picture", &["png"]).pick_file().map(|path| match self.import_icon(number, &path) {
                Ok(()) => (true, "The icon was changed.".to_string()),
                Err(message) => (false, message),
            })
        } else {
            Some((false, "This condition has no icon.".to_string()))
        };
        if result.is_some() {
            self.status = result;
        }
    }

    /// The small window that asks what Export or Import is for.
    fn transfer_window(&mut self, ctx: &egui::Context) {
        if self.transfer == 0 {
            return;
        }
        let import = self.transfer == 2;
        let (mut run, mut close) = (false, false);
        egui::Window::new(if import { "Import" } else { "Export" }).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.radio_value(&mut self.transfer_all, false, "The icon that is shown");
            ui.radio_value(&mut self.transfer_all, true, "All the icons and the reactions");
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                run = widget::button(ui, if import { "Import" } else { "Export" });
                close = widget::button(ui, "Cancel");
            });
        });
        if run {
            self.transfer = 0;
            if import {
                self.import(self.transfer_all);
            } else {
                self.export(self.transfer_all);
            }
        } else if close {
            self.transfer = 0;
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui, session: &Session) {
        let mut clicks = widget::ActionClicks::default();
        widget::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let has_card = session.sd.is_some();
                clicks = widget::action_bar(
                    ui,
                    widget::ActionBar {
                        new: Some(("+ New status condition", has_card && self.custom.is_none())),
                        delete: Some(self.is_custom()),
                        export: Some(true),
                        import: Some(has_card),
                        reset: Some(has_card),
                        all: true,
                        notes: widget::ActionNotes {
                            new: "Adds a status condition of your own, with an icon. There is one at most.",
                            delete: "Removes the status condition that you added.",
                            export: "Writes the icons as PNG files and the reactions as a CSV file.",
                            import: "Reads PNG files and a CSV file, in the language that is shown.",
                            reset: "Puts the icons and the reactions of the game back.",
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                );
                if self.changed() {
                    widget::badge(ui, "Not saved", color::amber());
                } else if self.icons.from_card() || !self.reactions.is_game() {
                    widget::badge(ui, "From the SD card", color::TEAL);
                } else {
                    widget::badge(ui, "Game", color::GREEN);
                }
            });
            if let Some((ok, message)) = &self.status {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(message).color(if *ok { color::GREEN } else { color::ROSE }).size(13.5));
            }
        });
        if clicks.new {
            let custom = Custom::new();
            let _ = self.icons.import_rgba_everywhere(custom::ICON, &draw::make_icon("bleeding", custom::BLEED_ICON));
            self.custom = Some(custom);
            self.chosen = CONDITIONS.len();
            self.status = Some((true, "Bleed is ready. Change it as you want.".into()));
        }
        if clicks.delete && self.is_custom() {
            self.delete_custom();
        }
        if clicks.export {
            self.transfer = 1;
        }
        if clicks.import {
            self.transfer = 2;
        }
        if clicks.reset {
            self.reset_open = true;
        }
    }

    fn reset_window(&mut self, ctx: &egui::Context) {
        let [mut icon, mut icons_all, mut reaction, mut reactions_all] = self.reset_parts;
        let confirmed = widget::reset_window(
            ctx,
            &mut self.reset_open,
            "Status conditions",
            &mut [("The icon that is shown, in this language", &mut icon), ("All the icons, in all the languages", &mut icons_all), ("The reactions that are shown", &mut reaction), ("All the reactions", &mut reactions_all)],
        );
        self.reset_parts = [icon, icons_all, reaction, reactions_all];
        if confirmed {
            if icons_all {
                self.icons.reset_all();
            } else if let (true, Some(number)) = (icon, self.icon()) {
                self.icons.reset(number, self.language);
            }
            if reactions_all {
                self.reactions = Reactions::default();
            } else if reaction && self.chosen < CONDITIONS.len() {
                self.reactions.reset_condition(self.chosen);
            }
            self.status = Some((true, "The numbers of the game are back.".into()));
        }
    }

    /// The small window that draws an icon: the word, the color and a preview.
    fn draw_window(&mut self, ctx: &egui::Context) {
        let Some(mut drawer) = self.drawer.take() else { return };
        let mut open = true;
        let mut done = false;
        egui::Window::new("Draw an icon").open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)).show(ctx, |ui| {
            let pixels = draw::make_icon(&drawer.text, drawer.colour.map(|c| c as u8));
            let texture = gen6_ui::textures::load(ctx, "status_icon_draw".to_string(), egui::ColorImage::from_rgba_unmultiplied([draw::WIDTH, draw::HEIGHT], &pixels), egui::TextureOptions::NEAREST);
            ui.image((texture.id(), egui::vec2(draw::WIDTH as f32 * 6.0, draw::HEIGHT as f32 * 6.0)));
            ui.add_space(6.0);
            egui::Grid::new("status_draw_grid").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                ui.label("Word");
                gen6_ui::game_text::edit_line(ui, "status_draw_name", &mut drawer.text, 180.0);
                ui.end_row();
                ui.label("Color");
                widget::color_edit_numbers(ui, "status_draw_color", &mut drawer.colour);
                ui.end_row();
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if widget::button(ui, "Use this icon") {
                    let result = if drawer.number == custom::ICON { self.icons.import_rgba_everywhere(drawer.number, &pixels) } else { self.icons.import_rgba(drawer.number, drawer.language, &pixels) };
                    self.status = Some(match result {
                        Ok(()) => (true, "Icon drawn.".to_string()),
                        Err(message) => (false, message),
                    });
                    done = true;
                }
                if widget::button(ui, "Cancel") {
                    done = true;
                }
            });
        });
        if open && !done {
            self.drawer = Some(drawer);
        }
    }

    fn icon_card(&mut self, ui: &mut egui::Ui, number: usize) {
        let language = self.language;
        widget::card(ui, |ui| {
            if let (Some(texture), Some((width, height))) = (self.icons.texture(ui.ctx(), number, language), icons::game_size(number)) {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(width as f32, height as f32) * ZOOM, egui::Sense::hover());
                ui.painter().rect_filled(rect, 4.0, color::border());
                ui.painter().image(texture.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
            }
            ui.add_space(4.0);
            if widget::button(ui, "Draw an icon") {
                let colour = self.icons.rgba(number, language).and_then(|rgba| draw::colour_of(&rgba)).unwrap_or([60, 90, 160]);
                let text = match (WORDS.get(number - 1), &self.custom) {
                    (Some(word), _) => word.to_string(),
                    (None, Some(custom)) => draw::letters(&custom.name),
                    _ => String::new(),
                };
                self.drawer = Some(Drawer { number, language, text, colour });
            }
            if self.icons.has_override(number, language) {
                ui.add_space(4.0);
                widget::badge(ui, "Changed in this language", color::amber());
            }
        });
    }

    /// The name and the place of the condition that the user added.
    fn custom_card(&mut self, ui: &mut egui::Ui) {
        let Some(custom) = self.custom.as_mut() else { return };
        widget::card(ui, |ui| {
            egui::Grid::new("status_custom_grid").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                ui.label("Name");
                let mut name = custom.name.clone();
                if gen6_ui::game_text::edit_line(ui, "status_custom_name", &mut name, 180.0).changed() {
                    let clean = Custom::clean_name(&name);
                    custom.name = if clean.is_empty() { name.chars().take(custom::MAX_NAME).collect() } else { clean };
                }
                ui.end_row();
                ui.label("Place").on_hover_text("The rules give and test the condition with the name of this place. The game uses the place for its own condition: choose one that your moves do not use.");
                let list = custom::slots();
                let mut slot = custom.slot;
                let shown = list.iter().find(|(v, _)| *v == slot).map(|(_, name)| *name).unwrap_or("?");
                let combo = gen6_ui::menu::ComboBox::from_id_salt("status_custom_slot").selected_text(shown).show_ui(ui, |ui| {
                    for (value, name) in &list {
                        gen6_ui::widget::menu_value(ui, &mut slot, *value, *name);
                    }
                });
                let values: Vec<i16> = list.iter().map(|(v, _)| *v).collect();
                gen6_ui::focus::combo_arrows(ui, &combo.response, &mut slot, &values);
                ui.end_row();
                if slot != custom.slot {
                    custom.set_slot(slot);
                }
            });
            widget::checkbox(ui, &mut custom.stops_healing, "Stops the healing");
            widget::checkbox(ui, &mut custom.cancels_boosts, "Cancels the stat boosts");
        });
    }

    fn reaction_card(&mut self, ui: &mut egui::Ui) {
        if self.is_custom() {
            self.custom_card(ui);
            ui.add_space(8.0);
            if let Some(custom) = self.custom.as_mut() {
                egui::ScrollArea::vertical().id_salt("status_rules_scroll").max_height(ui.available_height().max(200.0)).show(ui, |ui| gen6_rules::editor::rules_editor(ui, "status_rules", &mut custom.rules, gen6_rules::Context::Ability));
            }
            return;
        }
        let condition = &CONDITIONS[self.chosen];
        widget::card(ui, |ui| {
            for (n, def) in condition.defs.iter().enumerate() {
                let changed = self.reactions.is_changed(self.chosen, n);
                ui.horizontal(|ui| {
                    let (name, back) = widget::field_name(ui, def.label, changed);
                    name.on_hover_text(def.note);
                    if back {
                        self.reactions.set(self.chosen, n, def.game);
                        self.keep_turns_in_order(n);
                    }
                    let mut value = self.reactions.get(self.chosen, n);
                    if widget::spin(ui, &mut value, def.min as f64, def.max as f64) {
                        self.reactions.set(self.chosen, n, value);
                        self.keep_turns_in_order(n);
                    }
                });
            }
        });
    }

    /// The shortest number of turns never goes over the longest one: the other number follows the one that the user changed.
    fn keep_turns_in_order(&mut self, changed: usize) {
        let condition = &CONDITIONS[self.chosen];
        let at = |key: &str| condition.defs.iter().position(|d| d.key == key);
        if let (Some(low), Some(high)) = (at("min_turns"), at("max_turns")) {
            let (a, b) = (self.reactions.get(self.chosen, low), self.reactions.get(self.chosen, high));
            if a > b {
                if changed == low {
                    self.reactions.set(self.chosen, high, a);
                } else {
                    self.reactions.set(self.chosen, low, b);
                }
            }
        }
    }
}

impl Module for StatusPage {
    fn title(&self) -> &str {
        "Status Condition"
    }

    fn icon(&self) -> &str {
        "💤"
    }

    fn unsaved(&self) -> bool {
        self.changed()
    }

    fn save_changes(&mut self, _ctx: &egui::Context, session: &mut Session) {
        self.save(session);
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        widget::set_page_focus(ui.ctx(), session.focus_page);
        widget::update_navigation(ui);
        ui.add_space(8.0);
        ui.heading("Status Condition");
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
        if !self.loaded {
            self.load(session.sd.as_ref());
        }
        if self.chosen >= CONDITIONS.len() && self.custom.is_none() {
            self.chosen = 0;
        }
        let session: &Session = session;
        self.top_bar(ui, session);
        self.reset_window(ui.ctx());
        self.transfer_window(ui.ctx());
        self.draw_window(ui.ctx());
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let mut value = self.chosen as u16;
            let shown = self.shown_name();
            let mut entries: Vec<(u16, String)> = CONDITIONS.iter().enumerate().map(|(i, c)| (i as u16, gen6_ui::picker::numbered(i, CONDITIONS.len(), c.name))).collect();
            if let Some(custom) = &self.custom {
                entries.push((CONDITIONS.len() as u16, gen6_ui::picker::numbered(CONDITIONS.len(), CONDITIONS.len(), &custom.name)));
            }
            let last = entries.len() - 1;
            if picker::picker(ui, "status_menu", &shown, 220.0, &mut value, None, || vec![picker::Group { title: "Status conditions".into(), entries: entries.clone() }]) {
                self.chosen = (value as usize).min(last);
            }
            ui.add_space(12.0);
            ui.label("Language");
            gen6_ui::language::menu(ui, "status_language", &mut self.language, None);
        });
        ui.add_space(8.0);
        ui.horizontal_top(|ui| {
            if let Some(number) = self.icon() {
                ui.vertical(|ui| self.icon_card(ui, number));
            }
            ui.vertical(|ui| self.reaction_card(ui));
        });
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// With the dump of the game: the page draws every condition, a reaction is changed and saved, read again and put back.
    #[test]
    fn the_page_draws_and_saves_the_reactions_and_an_icon() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let folder = std::env::temp_dir().join(format!("gen6_status_page_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut session = Session { dump: Some(Dump::open(&root).unwrap()), sd: Some(SdCard::open(folder.to_str().unwrap()).unwrap()), ..Session::default() };
        session.focus_page = true;
        let mut page = StatusPage::default();
        let ctx = egui::Context::default();
        let frame = |page: &mut StatusPage, session: &mut Session| {
            let _ = ctx.run(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1326.0, 785.0))), ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, session));
            });
        };
        for chosen in 0..CONDITIONS.len() {
            page.chosen = chosen;
            frame(&mut page, &mut session);
            frame(&mut page, &mut session);
            assert!(!page.unsaved(), "{}: the page changes nothing by itself", CONDITIONS[chosen].name);
        }
        assert!(icons::game_size(2).is_some());
        page.reactions.set(3, 0, 25);
        page.reactions.set(2, 0, 30);
        let (width, height) = icons::game_size(2).unwrap();
        page.icons.import_rgba(2, icons::ENGLISH, &[0u8, 255, 0, 255].repeat(width * height)).unwrap();
        assert!(page.unsaved());
        page.save(&session);
        assert!(!page.unsaved());
        let sd = session.sd.as_ref().unwrap();
        let text = String::from_utf8(sd.read(reaction::SD_PATH).unwrap()).unwrap();
        assert!(text.contains("burn.physical_damage_percent,25") && text.contains("freeze.thaw_percent,30"), "{text}");
        assert!(sd.read("status/icon/2.bclim").is_some());
        let mut again = StatusPage::default();
        again.load(session.sd.as_ref());
        assert_eq!(again.reactions, page.reactions);
        // The shortest sleep never goes over the longest one.
        page.chosen = 1;
        page.reactions.set(1, 0, 9);
        page.keep_turns_in_order(0);
        assert_eq!(page.reactions.get(1, 1), 9);
        page.reactions = Reactions::default();
        page.save(&session);
        assert!(session.sd.as_ref().unwrap().read(reaction::SD_PATH).is_none(), "the numbers of the game leave no file");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Without the dump of the game: a new condition is saved with its icon, read again and removed.
    #[test]
    fn a_new_condition_is_saved_read_again_and_removed() {
        let folder = std::env::temp_dir().join(format!("gen6_status_custom_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let session = Session { sd: Some(SdCard::open(folder.to_str().unwrap()).unwrap()), ..Session::default() };
        let mut page = StatusPage::default();
        page.custom = Some(Custom::new());
        page.chosen = CONDITIONS.len();
        assert!(page.is_custom() && page.icon() == Some(custom::ICON) && page.changed());
        page.icons.import_rgba_everywhere(custom::ICON, &draw::make_icon("BLEEDING", custom::BLEED_ICON)).unwrap();
        page.save(&session);
        assert!(!page.changed());
        let sd = session.sd.as_ref().unwrap();
        assert!(sd.read(custom::SD_PATH).is_some() && sd.read(custom::RULES_PATH).is_some() && sd.read("status/icon/7.bclim").is_some());
        assert!(sd.read("status/icon/french/7.bclim").is_some() || sd.files_in("status/icon").len() > 1, "every language has the icon");
        let mut again = StatusPage::default();
        again.load(session.sd.as_ref());
        assert_eq!(again.custom, page.custom);
        assert_eq!(again.custom.as_ref().unwrap().rules.len(), 4);
        assert!(again.icons.has_override(custom::ICON, icons::ENGLISH));
        again.delete_custom();
        again.save(&session);
        let sd = session.sd.as_ref().unwrap();
        assert!(sd.read(custom::SD_PATH).is_none() && sd.read(custom::RULES_PATH).is_none() && sd.read("status/icon/7.bclim").is_none());
        let _ = std::fs::remove_dir_all(&folder);
    }
}
