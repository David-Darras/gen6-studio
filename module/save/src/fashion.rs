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

//! The tab Outfit of the Save page: the clothes of the player of X and Y.

use crate::controls::menu;
use crate::format::{self, Save};
use crate::page::SavePage;
pub use gen6_core::fashion::*;
use gen6_ui::{egui, widget};

pub fn outfit(save: &Save) -> &[u8] {
    &save.block(format::TRAINER)[OUTFIT_AT..OUTFIT_AT + OUTFIT_SIZE]
}

/// The outfit of the player of a save of X and Y, with true for the boy.
pub fn outfit_of_file(path: &std::path::Path) -> Result<(bool, [u8; OUTFIT_SIZE]), String> {
    let save = Save::read(path)?;
    if !save.is_x_y() {
        return Err("This is not a save of X or Y.".to_string());
    }
    let boy = save.block(format::TRAINER)[crate::data::GENDER_AT] == 0;
    let mut found = [0; OUTFIT_SIZE];
    found.copy_from_slice(outfit(&save));
    if !is_of(&found, boy) {
        return Err("The outfit of this save is not one of its character.".to_string());
    }
    Ok((boy, found))
}

/// Gives a character and its outfit to the player of a save file of X and Y, with the pieces that the player wears as
/// owned. A copy of the file is kept first. The map loads again at the next "Continue": the save keeps the clothes of
/// the player that stands on it.
pub fn give_outfit_to_file(path: &std::path::Path, boy: bool, worn: &[u8; OUTFIT_SIZE], backups: &std::path::Path) -> Result<(), String> {
    let loaded = Save::read(path)?;
    if !loaded.is_x_y() {
        return Err("This is not a save of X or Y.".to_string());
    }
    let mut edited = loaded.clone();
    give_outfit(&mut edited, boy, worn);
    format::write_changes(path, &loaded, &edited, Some(backups)).map(drop)
}

/// The changes of [`give_outfit_to_file`] in a save.
pub(crate) fn give_outfit(save: &mut Save, boy: bool, worn: &[u8; OUTFIT_SIZE]) {
    let trainer = save.block_mut(format::TRAINER);
    let gender = u8::from(!boy);
    if trainer[crate::data::GENDER_AT] == gender && trainer[OUTFIT_AT..OUTFIT_AT + OUTFIT_SIZE] == worn[..] {
        return;
    }
    trainer[crate::data::GENDER_AT] = gender;
    trainer[OUTFIT_AT..OUTFIT_AT + OUTFIT_SIZE].copy_from_slice(worn);
    let owned = save.block_mut(format::FASHION);
    for field in fields(boy) {
        let Values::Piece(first, _) = field.values else { continue };
        if let Some(place) = get(worn, field.bit, field.width).checked_sub(1) {
            let piece = usize::from(first) + place;
            owned[piece / 8] |= 1 << (piece % 8);
        }
    }
    if !crate::data::moves_at_continue(save) {
        let here = crate::data::place(save);
        crate::data::move_player(save, here);
    }
}

/// Gives the player every piece of its character. The block of the clothes starts with one bit for each number of a
/// piece: the pieces that the player owns.
pub fn unlock_all(owned: &mut [u8], boy: bool) {
    for field in fields(boy) {
        let Values::Piece(first, count) = field.values else { continue };
        for piece in usize::from(first)..usize::from(first) + usize::from(count) {
            if let Some(byte) = owned.get_mut(piece / 8) {
                *byte |= 1 << (piece % 8);
            }
        }
    }
}

impl SavePage {
    pub(crate) fn outfit_tab(&mut self, ui: &mut egui::Ui, work: &mut Save) {
        let Some(data) = &self.data else { return };
        let names = self.clothes.get_or_insert_with(|| Names::read(data.dump()));
        let boy = work.block(format::TRAINER)[crate::data::GENDER_AT] == 0;
        let mut now = [0; OUTFIT_SIZE];
        now.copy_from_slice(outfit(work));
        if !is_of(&now, boy) {
            ui.label("The outfit of this save is not one of its character: the game shows the first outfit.");
            if widget::button(ui, "Make a new outfit") {
                work.block_mut(format::TRAINER)[OUTFIT_AT..OUTFIT_AT + OUTFIT_SIZE].copy_from_slice(&first_outfit(boy));
            }
            return;
        }
        // In X and Y only: the tab is not there in the other games.
        if widget::button(ui, "Unlock all the clothes") {
            unlock_all(work.block_mut(format::FASHION), boy);
        }
        ui.add_space(6.0);
        let before = now;
        let all = fields(boy);
        // The look, the clothes, then the face.
        let parts = [("Look", 0..5), ("Clothes", 5..15), ("Face and make-up", 15..all.len())];
        ui.horizontal_top(|ui| {
            for (title, range) in parts {
                widget::card(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.strong(title);
                        egui::Grid::new(("outfit", title)).show(ui, |ui| {
                            for field in &all[range] {
                                let list: Vec<String> = match field.values {
                                    Values::Piece(first, count) => std::iter::once("None".to_string())
                                        .chain((0..usize::from(count)).map(|place| names.piece(boy, field, first + place as u16, place)))
                                        .collect(),
                                    Values::Color(colors) => (1..=colors.len()).map(|at| format!("Color {at}")).collect(),
                                    Values::Choice(choices) => std::iter::once("None").chain(choices.iter().copied()).map(str::to_string).collect(),
                                };
                                let mut at = get(&now, field.bit, field.width);
                                ui.label(field.name);
                                ui.horizontal(|ui| {
                                    if menu(ui, field.name, &mut at, &list, 190.0) {
                                        set(&mut now, field.bit, field.width, at);
                                    }
                                    if let Values::Color(colors) = field.values {
                                        let [r, g, b] = colors[at.min(colors.len() - 1)];
                                        let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                                        ui.painter().rect_filled(rect, 4.0, egui::Color32::from_rgb(r, g, b));
                                    }
                                });
                                ui.end_row();
                            }
                        });
                    });
                });
            }
        });
        if now != before {
            work.block_mut(format::TRAINER)[OUTFIT_AT..OUTFIT_AT + OUTFIT_SIZE].copy_from_slice(&now);
        }
    }
}
