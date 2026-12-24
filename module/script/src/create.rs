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

//! The tab "Create a script": scripts made of blocks, without code.
//!
//! The user builds an event from blocks (show a text, ask a question, give an item, start a battle, go to a map...). Blocks can be inside
//! blocks: "If" has a list for the true case and a list for the other case, and a question with choices has a list for each choice.
//!
//! Studio keeps the blocks in `event_source/<n>.json` (on the computer only) and writes the file that the plugin reads as
//! `event/<n>.bin` (see `create_model::compile`). The event `n` is the script `32100 + n`: a sign, a trigger or a character that has this
//! script number starts it. The plugin reads the file each time that the event starts, so a change is used at once.
//!
//! An event can also run before or after a script of the game, which stays: `event/attached.bin` lists these events.

use crate::create_model::{self as model, Block, Compare, Condition, Event, COUNT, FIRST_SCRIPT, MAX_STEPS};
use gen6_core::SdCard;
use gen6_ui::theme::color;
use gen6_ui::{egui, widget};
use std::path::PathBuf;

fn source_path(number: usize) -> String {
    format!("event_source/{number}.json")
}

fn file_path(number: usize) -> String {
    format!("event/{number}.bin")
}

/// What a list of blocks asks after it was drawn.
enum Change {
    Up(usize),
    Down(usize),
    Remove(usize),
}

/// The state of the tab.
pub struct Creator {
    opened_for: Option<PathBuf>,
    events: Vec<Event>,
    saved: Vec<Event>,
    chosen: usize,
    status: Option<(bool, String)>,
    /// Undo and redo of the events.
    history: gen6_ui::history::History<Vec<Event>>,
}

impl Default for Creator {
    fn default() -> Self {
        Creator { opened_for: None, events: vec![Event::default(); COUNT], saved: vec![Event::default(); COUNT], chosen: 0, status: None, history: Default::default() }
    }
}

impl Creator {
    /// True when an event has changes that are not saved.
    pub fn unsaved(&self) -> bool {
        self.events != self.saved
    }

    fn open(&mut self, sd: &SdCard) {
        self.history.clear();
        self.opened_for = Some(sd.root().to_path_buf());
        self.status = None;
        for number in 0..COUNT {
            let event = sd.read(&source_path(number)).and_then(|bytes| serde_json::from_slice::<Event>(&bytes).ok()).unwrap_or_default();
            self.events[number] = event.clone();
            self.saved[number] = event;
        }
        self.chosen = self.events.iter().position(|e| !e.is_empty()).unwrap_or(0);
    }

    /// Gives a name to an event, like the box of the name.
    #[cfg(test)]
    pub(crate) fn rename(&mut self, number: usize, name: &str) {
        self.events[number].name = name.to_string();
    }

    /// Writes every event that changed.
    pub fn save_changes(&mut self, sd: &SdCard) {
        for number in 0..self.events.len() {
            if self.events[number] != self.saved[number] {
                self.save(sd, number);
            }
        }
    }

    fn save(&mut self, sd: &SdCard, number: usize) {
        let event = self.events[number].clone();
        let result = if event.is_empty() && event.name.trim().is_empty() {
            sd.remove(&source_path(number)).and_then(|_| sd.remove(&file_path(number))).map(|_| ())
        } else {
            model::compile(&event).and_then(|bytes| {
                let json = serde_json::to_vec_pretty(&event).map_err(|e| e.to_string())?;
                sd.write(&source_path(number), &json)?;
                if event.is_empty() {
                    sd.remove(&file_path(number))?;
                } else {
                    sd.write(&file_path(number), &bytes)?;
                }
                Ok(())
            })
        };
        let result = result.and_then(|_| {
            // The list of the events that run with scripts of the game, as they are on the card after this save.
            let mut on_card = self.saved.clone();
            on_card[number] = event.clone();
            let path = "event/attached.bin";
            match model::attached_file(&on_card)? {
                Some(bytes) if sd.read(path).as_deref() != Some(&bytes) => sd.write(path, &bytes).and_then(|_| sd.mark_changed(path)),
                None if sd.read(path).is_some() => sd.remove(path).and_then(|_| sd.mark_changed(path)),
                _ => Ok(()),
            }
        });
        self.status = Some(match result {
            Ok(()) => {
                self.saved[number] = event;
                (true, "Saved. The game reads the event each time that it starts.".to_string())
            }
            Err(message) => (false, message),
        });
    }

    /// The numbers of the events that the list shows.
    fn shown(&self) -> Vec<usize> {
        (0..COUNT).filter(|&n| !self.events[n].is_empty() || !self.saved[n].is_empty() || n == self.chosen).collect()
    }

    /// The two big buttons above the list: a new script, and the delete of the chosen one (it asks a second click).
    fn list_buttons(&mut self, ui: &mut egui::Ui, sd: &SdCard) {
        let number = self.chosen;
        let used = !self.saved[number].is_empty() || !self.events[number].is_empty();
        ui.scope(|ui| {
            // Every button of the two is as wide as the list and tall enough to hit easily.
            ui.spacing_mut().interact_size.y = 36.0;
            ui.spacing_mut().button_padding = egui::vec2(12.0, 8.0);
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.with_layout(egui::Layout::top_down_justified(egui::Align::Center), |ui| {
                if widget::button_styled(ui, egui::RichText::new("+ New script").color(color::WHITE).strong(), Some(color::ACCENT)) {
                    if let Some(free) = (0..COUNT).find(|&n| self.events[n].is_empty() && self.saved[n].is_empty() && n != self.chosen) {
                        self.chosen = free;
                        self.status = None;
                    } else {
                        self.status = Some((false, "All the scripts are used.".to_string()));
                    }
                }
                ui.add_enabled_ui(used, |ui| {
                    if widget::confirm_button(ui, "Delete this script", "Click again to delete it") {
                        self.events[number] = Event::default();
                        self.save(sd, number);
                    }
                });
            });
        });
        ui.add_space(8.0);
    }

    fn list(&mut self, ui: &mut egui::Ui) {
        // The arrows go to the next or the previous event, when no text is being edited.
        if widget::page_has_focus(ui) && !ui.ctx().wants_keyboard_input() {
            let step = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) as isize - i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) as isize);
            if step != 0 {
                let shown = self.shown();
                if let Some(at) = shown.iter().position(|&n| n == self.chosen) {
                    if let Some(&to) = shown.get((at as isize + step).max(0) as usize) {
                        self.chosen = to;
                        self.status = None;
                    }
                }
            }
        }
        egui::ScrollArea::vertical().id_salt("create_list").auto_shrink([false, false]).show(ui, |ui| {
            for number in self.shown() {
                let mut label = format!("{}  {}", number + 1, self.events[number].label());
                if self.events[number] != self.saved[number] {
                    label.push_str("  *");
                }
                let row = ui.selectable_label(self.chosen == number, label);
                widget::scroll_to_chosen(ui, &row, self.chosen == number);
                if row.clicked() {
                    self.chosen = number;
                    self.status = None;
                }
            }
        });
    }

    fn tool_bar(&mut self, ui: &mut egui::Ui) {
        widget::card(ui, |ui| {
            let number = self.chosen;
            ui.horizontal_wrapped(|ui| {
                let changed = self.events[number] != self.saved[number];
                self.history.buttons(ui, true);
                if changed {
                    widget::badge(ui, "Not saved", color::amber());
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(widget::hint("Name"));
                ui.add(egui::TextEdit::singleline(&mut self.events[number].name).desired_width(240.0).hint_text("(optional)"));
                ui.label(widget::hint(&format!("Script number {}", FIRST_SCRIPT as usize + number)));
            });
            ui.horizontal_wrapped(|ui| {
                let event = &mut self.events[number];
                ui.label(widget::hint("Add to a script of the game")).on_hover_text("The number of a script of the game (0: none). The script of the game stays.");
                widget::spin(ui, &mut event.script, 0.0, f64::from(FIRST_SCRIPT - 1));
                if event.script != 0 {
                    ui.selectable_value(&mut event.after, false, "Before it");
                    ui.selectable_value(&mut event.after, true, "After it");
                }
            });
            match model::step_count(&self.events[number]) {
                Ok(count) => {
                    ui.label(widget::hint(&format!("{count} of {MAX_STEPS} steps.")));
                }
                Err(message) => {
                    ui.label(egui::RichText::new(message).color(color::ROSE));
                }
            }
            if let Some((ok, message)) = &self.status {
                ui.label(egui::RichText::new(message).color(if *ok { color::GREEN } else { color::ROSE }));
            }
        });
    }

    /// Draws the tab.
    pub fn ui(&mut self, ui: &mut egui::Ui, sd: Option<&SdCard>) {
        ui.add_space(6.0);
        let Some(sd) = sd else {
            widget::missing_card(ui, "Choose the SD card on the Home page to create scripts.");
            return;
        };
        if self.opened_for.as_deref() != Some(sd.root().as_path()) {
            self.open(sd);
        }
        ui.horizontal_top(|ui| {
            ui.allocate_ui(egui::vec2(230.0, ui.available_height()), |ui| {
                ui.set_width(230.0);
                self.list_buttons(ui, sd);
                self.list(ui);
            });
            ui.vertical(|ui| {
                self.tool_bar(ui);
                ui.add_space(6.0);
                let number = self.chosen;
                egui::ScrollArea::vertical().id_salt("create_blocks").auto_shrink([false, false]).show(ui, |ui| {
                    blocks_ui(ui, &mut self.events[number].blocks);
                });
            });
        });
        // Ctrl+Z, Ctrl+Y and the buttons on the events.
        self.history.track(ui, 0, &mut self.events);
    }
}

/// A picker of the items of the game.
fn item_field(ui: &mut egui::Ui, value: &mut u32) {
    let mut number = (*value).min(u32::from(u16::MAX)) as u16;
    if gen6_species::menus::item_menu(ui, "item", &mut number, 280.0, true) {
        *value = u32::from(number);
    }
}

/// A picker of the species of the game and of the packs, and of their forms: each form is a Pokémon of its own ("Rotom-Heat").
fn species_field(ui: &mut egui::Ui, species: &mut u32, form: &mut u32) {
    let mut value = (*species as usize, *form as usize);
    if gen6_species::menus::pokemon_menu(ui, "species", &mut value, 280.0, None, None) {
        *species = value.0 as u32;
        *form = value.1 as u32;
    }
}

fn number_field(ui: &mut egui::Ui, label: &str, value: &mut u32, max: u32) {
    ui.label(widget::hint(label));
    widget::spin(ui, value, 0.0, f64::from(max));
}

fn flag_field(ui: &mut egui::Ui, flag: &mut u32, save: &mut bool) {
    ui.label(widget::hint("Flag"));
    widget::spin(ui, flag, 0.0, 4095.0);
    ui.selectable_value(save, true, "of Gen6");
    ui.selectable_value(save, false, "of the game");
}

fn condition_fields(ui: &mut egui::Ui, condition: &mut Condition) {
    let mut kind = condition.kind();
    let combo = gen6_ui::menu::ComboBox::from_id_salt("condition").selected_text(condition.label()).show_ui(ui, |ui| {
        for place in 0..Condition::KINDS {
            if gen6_ui::widget::menu_row(ui, kind == place, Condition::of_kind(place).label()).clicked() {
                kind = place;
            }
        }
    });
    let kinds: Vec<_> = (0..Condition::KINDS).collect();
    gen6_ui::focus::combo_arrows(ui, &combo.response, &mut kind, &kinds);
    if kind != condition.kind() {
        *condition = Condition::of_kind(kind);
    }
    match condition {
        Condition::Flag { flag, save } => flag_field(ui, flag, save),
        Condition::Item { item, count } => {
            item_field(ui, item);
            number_field(ui, "times", count, 999);
        }
        Condition::Money { amount } => number_field(ui, "money or more:", amount, 999_999),
        Condition::Variable { variable, compare, value } => {
            number_field(ui, "variable", variable, 511);
            let combo = gen6_ui::menu::ComboBox::from_id_salt("compare").selected_text(compare.label()).show_ui(ui, |ui| {
                for option in Compare::ALL {
                    gen6_ui::widget::menu_value(ui, compare, option, option.label());
                }
            });
            gen6_ui::focus::combo_arrows(ui, &combo.response, compare, &Compare::ALL);
            number_field(ui, "", value, 65535);
        }
        Condition::Ask => {
            ui.label(widget::hint("Asks the text of the block before."));
        }
    }
}

/// The fields of a block that has no blocks inside.
fn fields(ui: &mut egui::Ui, block: &mut Block) {
    match block {
        Block::Say { text, talk } => {
            ui.vertical(|ui| {
                gen6_ui::game_text::edit(ui, ("script_text", text as *const String as usize), text, 2, 420.0).on_hover_text("The text. It uses the readable form of the text editor of the plugin.");
                ui.horizontal(|ui| {
                    ui.selectable_value(talk, true, "Conversation window");
                    ui.selectable_value(talk, false, "Sign window");
                });
            });
        }
        Block::GiveItem { item, count } | Block::TakeItem { item, count } => {
            item_field(ui, item);
            number_field(ui, "times", count, 999);
        }
        Block::Money { amount, take } => {
            number_field(ui, "Amount", amount, 999_999);
            ui.selectable_value(take, false, "Give");
            ui.selectable_value(take, true, "Take");
        }
        Block::SetFlag { flag, save, on } => {
            flag_field(ui, flag, save);
            ui.selectable_value(on, true, "Set");
            ui.selectable_value(on, false, "Clear");
        }
        Block::SetVariable { variable, value } => {
            number_field(ui, "Variable of Gen6", variable, 511);
            number_field(ui, "gets", value, 65535);
        }
        Block::Sound { sound } | Block::Jingle { sound } => number_field(ui, "Sound number", sound, 65535),
        Block::Wait { frames } => number_field(ui, "Frames (60 is one second)", frames, 3600),
        Block::RunScript { script } => number_field(ui, "Script number", script, 65535),
        Block::GivePokemon { species, level, form } | Block::WildBattle { species, level, form } => {
            species_field(ui, species, form);
            number_field(ui, "level", level, 100);
        }
        Block::TrainerBattle { trainer } => number_field(ui, "Trainer number", trainer, 65535),
        Block::Warp { map, x, z } => {
            let mut fields = gen6_overworld::PlaceFields { map: (*map).min(65535) as u16, x: *x as i32, z: *z as i32, height: 0.0 };
            let id = format!("script_warp_{:p}", map as *const u32);
            let shows = gen6_overworld::PlaceShows { lock_map: false, height: false };
            if gen6_overworld::place_widget_with(ui, &id, "Script", &mut fields, None, true, shows) {
                *map = u32::from(fields.map);
                *x = fields.x.clamp(0, 65535) as u32;
                *z = fields.z.clamp(0, 65535) as u32;
            }
        }
        Block::Fade { out } => {
            ui.selectable_value(out, true, "Fade out");
            ui.selectable_value(out, false, "Fade in");
        }
        Block::Heal | Block::Stop | Block::If { .. } | Block::Choice { .. } => {}
    }
}

/// The menu that adds a block to a list.
fn add_menu(ui: &mut egui::Ui, blocks: &mut Vec<Block>) {
    let mut added = None;
    ui.menu_button("+ Add a block", |ui| {
        for (name, block) in Block::kinds() {
            if ui.button(name).clicked() {
                added = Some(block);
                ui.close_menu();
            }
        }
    });
    if let Some(block) = added {
        blocks.push(block);
    }
}

/// Draws a list of blocks, with the buttons that move and remove them.
fn blocks_ui(ui: &mut egui::Ui, blocks: &mut Vec<Block>) {
    let mut change = None;
    let count = blocks.len();
    // The handle of each block drags it to another place of the list.
    let mut rows_at = Vec::with_capacity(count);
    let mut dragged = None;
    for (place, block) in blocks.iter_mut().enumerate() {
        ui.push_id(place, |ui| {
            let frame = egui::Frame::none().fill(color::surface()).rounding(6.0).inner_margin(egui::Margin::same(8.0)).stroke(egui::Stroke::new(1.0_f32, color::border())).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let grip = widget::drag_handle(ui, "Drag the block to another place");
                    if grip.dragged() || grip.drag_stopped() {
                        dragged = Some((place, grip.drag_stopped()));
                    }
                    ui.label(egui::RichText::new(block.title()).strong().color(color::ACCENT));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widget::button(ui, "✕") {
                            change = Some(Change::Remove(place));
                        }
                        ui.add_enabled_ui(place + 1 < count, |ui| {
                            if widget::button(ui, "↓") {
                                change = Some(Change::Down(place));
                            }
                        });
                        ui.add_enabled_ui(place > 0, |ui| {
                            if widget::button(ui, "↑") {
                                change = Some(Change::Up(place));
                            }
                        });
                    });
                });
                match block {
                    Block::If { condition, then, otherwise } => {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(widget::hint("When"));
                            condition_fields(ui, condition);
                        });
                        let (yes, no) = if matches!(condition, Condition::Ask) { ("Yes", "No") } else { ("Then", "Otherwise") };
                        ui.label(widget::hint(yes));
                        ui.indent("then", |ui| {
                            ui.push_id("then", |ui| blocks_ui(ui, then));
                        });
                        ui.label(widget::hint(no));
                        ui.indent("otherwise", |ui| {
                            ui.push_id("otherwise", |ui| blocks_ui(ui, otherwise));
                        });
                    }
                    Block::Choice { question, options } => {
                        gen6_ui::game_text::edit(ui, ("script_question", question as *const String as usize), question, 2, 420.0).on_hover_text("The question");
                        let mut remove = None;
                        let many = options.len() > 2;
                        for (index, (name, inside)) in options.iter_mut().enumerate() {
                            ui.push_id(("choice", index), |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(widget::hint(&format!("Choice {}", index + 1)));
                                    gen6_ui::game_text::edit(ui, ("script_choice", index), name, 1, 200.0);
                                    if many && widget::button(ui, "Remove the choice") {
                                        remove = Some(index);
                                    }
                                });
                                ui.indent("inside", |ui| blocks_ui(ui, inside));
                            });
                        }
                        if let Some(index) = remove {
                            options.remove(index);
                        }
                        if options.len() < 3 && widget::button(ui, "Add a choice") {
                            options.push((format!("Choice {}", options.len() + 1), Vec::new()));
                        }
                    }
                    other => {
                        ui.horizontal_wrapped(|ui| fields(ui, other));
                    }
                }
            });
            rows_at.push(frame.response.rect);
        });
        ui.add_space(4.0);
    }
    if let Some((from, to)) = widget::drag_rows(ui, &rows_at, dragged, 420.0) {
        widget::move_entry(blocks, from, to);
    }
    match change {
        Some(Change::Up(place)) => blocks.swap(place, place - 1),
        Some(Change::Down(place)) => blocks.swap(place, place + 1),
        Some(Change::Remove(place)) => {
            blocks.remove(place);
        }
        None => {}
    }
    add_menu(ui, blocks);
}
