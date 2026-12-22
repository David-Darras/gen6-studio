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

//! The card of the settings of a model: the colors of the shiny Pokémon (the flames and the gas change by them) and the numbers of the
//! model (height, hitbox, camera, waiting motions). See `gen6_core::model_settings` for the file.

use gen6_core::model_settings::{ColorChange, ModelNumbers};
use gen6_core::shading::Shadow;
use gen6_pack::library::{BaseColor, ModelEdit};
use gen6_ui::{egui, widget};

/// What the user did in the card.
pub enum Action {
    Nothing,
    /// A value changed: the picture of the model must be made again.
    Preview,
}

/// The state of the card for one model.
pub struct SettingsCard {
    /// The species and the slot of the model.
    pub key: (u16, u8),
    /// What the game has.
    original: (ModelNumbers, Vec<ColorChange>),
    numbers: ModelNumbers,
    changes: Vec<ColorChange>,
    /// What was last sent to the SD card (or was there when the card opened).
    applied: Option<ModelEdit>,
    /// The time of the last change that is not on the SD card yet.
    touched: Option<f64>,
    tab: usize,
    /// The place of the material in the list of the model that the next color change gets, and its constant color.
    new_material: usize,
    new_constant: u8,
    /// The colors of the model itself that the user set.
    base_changes: Vec<BaseColor>,
    /// The shadow of the model of the game, when its body has one, and the shadow that the user set.
    game_shadow: Option<Shadow>,
    shadow: Option<Shadow>,
}

/// The normal colors of the constant colors of the materials of the model: the material, the number and the color.
pub type Bases = [(String, u8, [u8; 3])];

const SIZES: [&str; 3] = ["Small", "Medium", "Large"];

impl SettingsCard {
    pub fn new(key: (u16, u8), original: (ModelNumbers, Vec<ColorChange>), game_shadow: Option<Shadow>, edit: Option<&ModelEdit>) -> SettingsCard {
        let numbers = edit.and_then(|e| e.numbers).unwrap_or(original.0);
        let changes = edit.and_then(|e| e.colors.clone()).unwrap_or_else(|| original.1.clone());
        SettingsCard { game_shadow, shadow: edit.and_then(|e| e.shadow), key, original, numbers, changes, applied: edit.cloned(), touched: None, tab: 0, new_material: 0, new_constant: 3, base_changes: edit.and_then(|e| e.base_colors.clone()).unwrap_or_default() }
    }

    /// The numbers that the card shows (the hitbox is drawn from them).
    pub fn numbers(&self) -> &ModelNumbers {
        &self.numbers
    }

    /// The colors of the model itself that the user set (material, number of the constant color, color).
    pub fn base_colors(&self) -> Vec<(String, u8, [u8; 3])> {
        self.base_changes.iter().map(|c| (c.material.clone(), c.constant, c.rgb)).collect()
    }


    /// The shadow that the user set.
    pub fn shadow(&self) -> Option<Shadow> {
        self.shadow
    }

    /// The colors that the shiny model shows.
    pub fn changes(&self) -> &[ColorChange] {
        &self.changes
    }

    /// What differs from the game, as the registry keeps it.
    fn edit(&self) -> Option<ModelEdit> {
        let numbers = (self.numbers != self.original.0).then_some(self.numbers);
        let colors = (self.changes != self.original.1).then(|| self.changes.clone());
        let base_colors = (!self.base_changes.is_empty()).then(|| self.base_changes.clone());
        let shadow = self.shadow;
        (numbers.is_some() || colors.is_some() || base_colors.is_some() || shadow.is_some()).then(|| ModelEdit { species: self.key.0, slot: self.key.1, numbers, colors, base_colors, shadow })
    }

    /// Everything that the card shows, for a model that has no file of the game to go back to.
    pub fn whole(&self) -> ModelEdit {
        let base_colors = (!self.base_changes.is_empty()).then(|| self.base_changes.clone());
        ModelEdit { species: self.key.0, slot: self.key.1, numbers: Some(self.numbers), colors: Some(self.changes.clone()), base_colors, shadow: self.shadow }
    }

    /// The change to write on the SD card, once the user has stopped for a moment: `Some(None)` puts the file of the game back.
    pub fn due(&mut self, now: f64) -> Option<Option<ModelEdit>> {
        let touched = self.touched?;
        if now - touched < 0.8 {
            return None;
        }
        self.touched = None;
        let edit = self.edit();
        if edit == self.applied {
            return None;
        }
        self.applied = edit.clone();
        Some(edit)
    }

    /// True when a change waits for the SD card.
    pub fn waits(&self) -> bool {
        self.touched.is_some()
    }

    /// Draws the card. `materials` are the names of the materials of the model. `shiny` tells which colors the Colors tab shows: the
    /// colors of the shiny Pokémon, or the normal ones. The changes are written on the SD card by themselves (see [`SettingsCard::due`]).
    pub fn show(&mut self, ui: &mut egui::Ui, materials: &[String], bases: &Bases, shiny: bool) -> Action {
        let mut action = Action::Nothing;
        widget::card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(widget::title("Colors and numbers"));
                widget::help(ui, "Colors: the colors of the model. When Shiny is ticked, the colors of the shiny Pokémon: the game adds them to the normal colors. The flames of Ponyta and the gas of Gastly are made this way. Numbers: the height, the size, the hitbox, the camera of the Pokédex and of the Pokémon-Amie and the chances of the waiting motions. Shadow: where the shadow of the body starts and how soft its edge is (the color of the shadow is in Colors: most often color 0). Studio writes the files on the SD card by itself. Restart the game to see them.");
            });
            widget::tabs(ui, "model_settings_tab", &["Colors", "Numbers", "Shadow"], &mut self.tab);
            ui.add_space(4.0);
            let preview = match (self.tab, shiny) {
                (0, true) => self.colors(ui, materials, bases),
                (0, false) => self.base_page(ui, bases),
                (2, _) => self.shadow_page(ui),
                _ => self.numbers_page(ui),
            };
            if preview {
                action = Action::Preview;
                self.touched = Some(ui.input(|i| i.time));
            }
            ui.add_space(4.0);
            let changed = self.edit().is_some();
            ui.horizontal(|ui| {
                if (changed || self.applied.is_some()) && widget::confirm_button(ui, "Reset to the game", "Confirm") {
                    self.numbers = self.original.0;
                    self.changes = self.original.1.clone();
                    self.base_changes.clear();
                    self.shadow = None;
                    self.touched = Some(ui.input(|i| i.time));
                    action = Action::Preview;
                }
                if self.waits() {
                    ui.label(widget::hint("Writing…"));
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
                } else if !changed && self.applied.is_none() {
                    ui.label(widget::hint("The model has the settings of the game."));
                }
            });
        });
        action
    }

    /// The list of the color changes. Gives true when one changed.
    fn colors(&mut self, ui: &mut egui::Ui, materials: &[String], bases: &Bases) -> bool {
        let mut changed = false;
        let mut remove = None;
        let base_changes = self.base_changes.clone();
        if self.changes.is_empty() {
            ui.label(widget::hint("The colors of this model do not change when it is shiny. Add one below."));
        }
        for (place, change) in self.changes.iter_mut().enumerate() {
            let base = base_of(&base_changes, bases, &change.material, change.constant);
            let mut target: [u8; 3] = std::array::from_fn(|k| (f32::from(base[k]) + change.offset[k] * 255.0).round().clamp(0.0, 255.0) as u8);
            let before = target;
            // The color of the game stays the same when the normal color changes: the numbers of the file follow.
            let original = self.original.1.iter().find(|c| c.material == change.material && c.constant == change.constant);
            let game = original.map(|original| {
                let first = base_of(&[], bases, &change.material, change.constant);
                let mut offset = original.offset;
                for k in 0..3 {
                    offset[k] = (offset[k] - (f32::from(base[k]) - f32::from(first[k])) / 255.0).clamp(-1.0, 1.0);
                }
                offset
            });
            let mut back = false;
            ui.horizontal(|ui| {
                ui.label(format!("{} · color {}", change.material, change.constant));
                // The normal color, then the color of the shiny Pokémon: a picker and a hex code.
                swatch(ui, base);
                ui.label(widget::hint("→"));
                widget::color_edit(ui, ("shiny", place), &mut target);
                back = widget::reset_mark(ui, game.is_some_and(|game| (0..4).any(|k| (change.offset[k] - game[k]).abs() > 0.001)));
                if widget::button(ui, "Remove") {
                    remove = Some(place);
                }
            });
            if target != before {
                for k in 0..3 {
                    change.offset[k] = (f32::from(target[k]) - f32::from(base[k])) / 255.0;
                }
                changed = true;
            }
            if let (true, Some(game)) = (back, game) {
                change.offset = game;
                changed = true;
            }
        }
        if let Some(place) = remove {
            self.changes.remove(place);
            changed = true;
        }
        if !materials.is_empty() {
            ui.horizontal(|ui| {
                ui.label("Material");
                widget::spin(ui, &mut self.new_material, 0.0, (materials.len() - 1) as f64);
                ui.label(widget::hint(materials.get(self.new_material).map_or("", String::as_str)));
                ui.label("Color");
                widget::spin(ui, &mut self.new_constant, 0.0, 5.0);
                if widget::button(ui, "Add") {
                    if let Some(material) = materials.get(self.new_material) {
                        if !self.changes.iter().any(|c| &c.material == material && c.constant == self.new_constant) {
                            self.changes.push(ColorChange { material: material.clone(), constant: self.new_constant, offset: [0.0; 4] });
                            changed = true;
                        }
                    }
                }
            });
        }
        ui.label(widget::hint("Choose the color of the shiny Pokémon. The picture on the left is the normal color. Tick Shiny to see it on the model."));
        changed
    }

    /// The colors of the model itself: one row for each constant color that a material uses. Gives true when one changed.
    fn base_page(&mut self, ui: &mut egui::Ui, bases: &Bases) -> bool {
        let mut changed = false;
        if bases.is_empty() {
            ui.label(widget::hint("This model has no constant color."));
        }
        egui::ScrollArea::vertical().max_height(520.0).id_salt("model_base_colors").show(ui, |ui| {
            for (place, (material, constant, original)) in bases.iter().enumerate() {
                let current = base_of(&self.base_changes, bases, material, *constant);
                let mut target = current;
                ui.horizontal(|ui| {
                    ui.label(format!("{material} · color {constant}"));
                    swatch(ui, *original);
                    ui.label(widget::hint("→"));
                    widget::color_edit(ui, ("base", place), &mut target);
                    if widget::reset_mark(ui, current != *original) {
                        target = *original;
                    }
                });
                if target != current {
                    // The shiny color keeps its value: its numbers follow the change of the normal color.
                    for shiny in self.changes.iter_mut().filter(|c| &c.material == material && c.constant == *constant) {
                        for k in 0..3 {
                            shiny.offset[k] = (shiny.offset[k] - (f32::from(target[k]) - f32::from(current[k])) / 255.0).clamp(-1.0, 1.0);
                        }
                    }
                    self.base_changes.retain(|c| !(&c.material == material && c.constant == *constant));
                    if target != *original {
                        self.base_changes.push(BaseColor { material: material.clone(), constant: *constant, rgb: target });
                    }
                    changed = true;
                }
            }
        });
        ui.label(widget::hint("The color of the model itself. The shiny colors of the same material keep their value when this color changes."));
        changed
    }

    /// The shadow of the body. Gives true when it changed.
    fn shadow_page(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(game) = self.game_shadow else {
            ui.label(widget::hint("This model has no shadow of a body."));
            return false;
        };
        let before = self.shadow;
        let mut now = self.shadow.unwrap_or(game);
        ui.horizontal(|ui| {
            ui.label("Size of the shadow");
            widget::decimal(ui, &mut now.start, 0.01, -0.5..=0.9);
            back(ui, &mut now.start, game.start);
        });
        ui.horizontal(|ui| {
            ui.label("Softness of the edge");
            widget::decimal(ui, &mut now.softness, 0.01, 0.01..=1.0);
            back(ui, &mut now.softness, game.softness);
        });
        // A field only clamps a value of the game that is out of its range: that is not a change of the user.
        let clamped = Shadow { start: game.start.clamp(-0.5, 0.9), softness: game.softness.clamp(0.01, 1.0) };
        self.shadow = (now != game && now != clamped).then_some(now);
        self.shadow != before
    }

    fn numbers_page(&mut self, ui: &mut egui::Ui) -> bool {
        let before = self.numbers;
        let game = self.original.0;
        let n = &mut self.numbers;
        ui.horizontal(|ui| {
            ui.label("Height (cm)");
            widget::spin(ui, &mut n.height, 1.0, 2000.0);
            back(ui, &mut n.height, game.height);
            ui.label("Displayed height (cm)");
            widget::spin(ui, &mut n.display_height, 0.0, 2000.0);
            back(ui, &mut n.display_height, game.display_height);
        });
        ui.horizontal(|ui| {
            ui.label("Size");
            let mut size = n.size.min(2);
            let combo = gen6_ui::menu::ComboBox::from_id_salt("model_size").width(120.0).selected_text(SIZES[size as usize]).show_ui(ui, |ui| {
                for (value, name) in SIZES.iter().enumerate() {
                    widget::menu_value(ui, &mut size, value as u32, *name);
                }
            });
            gen6_ui::focus::combo_arrows(ui, &combo.response, &mut size, &[0, 1, 2]);
            n.size = size;
            back(ui, &mut n.size, game.size);
        });
        for (label, values, first) in [("Hitbox, lowest corner", &mut n.box_min, game.box_min), ("Hitbox, highest corner", &mut n.box_max, game.box_max)] {
            ui.horizontal(|ui| {
                ui.label(label);
                for value in values.iter_mut() {
                    widget::decimal(ui, value, 0.5, -1000.0..=1000.0);
                }
                back(ui, values, first);
            });
        }
        for (label, place) in [("Frame size (1 = whole frame)", 0), ("Frame height offset", 1), ("Turn of the model (degrees)", 2), ("Extra turn on the right (degrees)", 3), ("Camera tilt (degrees)", 4)] {
            ui.horizontal(|ui| {
                ui.label(label);
                widget::decimal(ui, &mut n.camera[place], 0.1, -1000.0..=1000.0);
                back(ui, &mut n.camera[place], game.camera[place]);
            });
        }
        ui.label(widget::hint("The frame and the turns place the Pokémon in the pictures of the Pokédex, the Pokémon-Amie and the cutscenes."));
        ui.horizontal(|ui| {
            ui.label("Waiting motion B (%)");
            widget::spin(ui, &mut n.wait_chance[0], 0.0, 100.0);
            back(ui, &mut n.wait_chance[0], game.wait_chance[0]);
            ui.label("C (%)");
            widget::spin(ui, &mut n.wait_chance[1], 0.0, 100.0);
            back(ui, &mut n.wait_chance[1], game.wait_chance[1]);
        });
        self.numbers != before
    }
}

/// The ↺ button of a number: it puts back the value of the game.
fn back<T: PartialEq>(ui: &mut egui::Ui, value: &mut T, game: T) {
    if widget::reset_mark(ui, *value != game) {
        *value = game;
    }
}

/// The color of a constant color of a material with the change of the user (see `SettingsCard::base_of`).
fn base_of(changes: &[BaseColor], bases: &Bases, material: &str, constant: u8) -> [u8; 3] {
    changes.iter().find(|c| c.material == material && c.constant == constant).map(|c| c.rgb).or_else(|| bases.iter().find(|b| b.0 == material && b.1 == constant).map(|b| b.2)).unwrap_or([0; 3])
}

/// A small square of a color.
fn swatch(ui: &mut egui::Ui, color: [u8; 3]) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 3.0, egui::Color32::from_rgb(color[0], color[1], color[2]));
}
