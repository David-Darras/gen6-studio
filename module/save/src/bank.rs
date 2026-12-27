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

//! The boxes after the box 31: files of the SD card with 31 boxes each, `save/banks/<number>.bin`. With the feature "More PC
//! boxes", the PC of the game shows them after the boxes of the save: 32 to 62, then 63 to 93, up to 248.
//! `save/banks/current` says the number of the file whose boxes are in the save (1 without it), and this file is not used.
//!
//! A file: the signature `GBNK`, the version 1, the size of the boxes, the size of the names, then the block of the boxes and
//! the block of their names, as in the save.

use crate::all;
use crate::data::{self, Trainer, BOX_COUNT, BOX_SLOTS};
use crate::format::{self, Save};
use crate::page::SavePage;
use crate::pokemon::Pokemon;
use gen6_ui::{egui, widget};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The number of banks, the one of the save with them.
pub const BANKS: usize = 8;
const SIGNATURE: &[u8; 4] = b"GBNK";
const VERSION: u32 = 1;
const HEADER: usize = 16;
/// The bytes of the name of a box: 16 characters and the end.
const NAME_SIZE: usize = 34;

/// A bank that is not the one of the save: the save of the player with the boxes of the bank.
pub struct Shown {
    pub number: usize,
    pub save: Save,
    /// The bank as the file had it when it was read, for the marks of the changes.
    loaded: Save,
    modified: Option<SystemTime>,
}

fn path(folder: &Path, number: usize) -> PathBuf {
    folder.join(format!("{number}.bin"))
}

/// The number of the bank that the save holds.
pub fn current(folder: &Path) -> usize {
    std::fs::read_to_string(folder.join("current")).ok().and_then(|text| text.trim().parse().ok()).filter(|n| (1..=BANKS).contains(n)).unwrap_or(1)
}

/// The banks in the order of the PC: the one of the save first.
fn order(folder: &Path) -> Vec<usize> {
    let used = current(folder);
    std::iter::once(used).chain((1..=BANKS).filter(|&number| number != used)).collect()
}

/// The numbers of the first and the last box of a place in the order of the PC.
fn box_numbers(place: usize) -> (usize, usize) {
    (place * BOX_COUNT + 1, (place + 1) * BOX_COUNT)
}

/// A file made from a save counts its boxes from 1: "Box 1" gets the number that the PC shows, as in the plugin.
fn number_names(bank: &mut Save, place: usize) {
    let names = bank.block_mut(format::BOX_NAMES);
    for (index, name) in names.chunks_exact_mut(NAME_SIZE).take(BOX_COUNT).enumerate() {
        let units: Vec<u16> = name.chunks_exact(2).map(|unit| u16::from_le_bytes([unit[0], unit[1]])).take_while(|&unit| unit != 0).collect();
        let text = String::from_utf16_lossy(&units);
        let word = text.trim_end_matches(|c: char| c.is_ascii_digit());
        if text[word.len()..].parse() != Ok(index + 1) {
            continue;
        }
        let text: Vec<u16> = format!("{word}{}", place * BOX_COUNT + index + 1).encode_utf16().collect();
        if text.len() < NAME_SIZE / 2 {
            name.fill(0);
            for (unit, bytes) in text.iter().zip(name.chunks_exact_mut(2)) {
                bytes.copy_from_slice(&unit.to_le_bytes());
            }
        }
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// The boxes of a bank in a copy of the save. A bank with no file has empty boxes and the names of the save with other numbers.
pub fn read(folder: &Path, number: usize, save: &Save) -> Result<Save, String> {
    let mut bank = save.clone();
    let path = path(folder, number);
    let place = order(folder).iter().position(|&bank| bank == number).unwrap_or(0);
    let Ok(bytes) = std::fs::read(&path) else {
        for number in 0..BOX_COUNT {
            for slot in 0..BOX_SLOTS {
                data::set_boxed(&mut bank, number, slot, &Pokemon::empty());
            }
        }
        number_names(&mut bank, place);
        return Ok(bank);
    };
    let word = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let (boxes, names) = (bank.block(bank.boxes()).len(), bank.block(format::BOX_NAMES).len());
    if bytes.get(..4) != Some(&SIGNATURE[..]) || word(4) != Some(VERSION as usize) || word(8) != Some(boxes) || word(12) != Some(names) || bytes.len() != HEADER + boxes + names {
        return Err(format!("{} is not a file of boxes of this game.", path.display()));
    }
    let block = bank.boxes();
    bank.block_mut(block).copy_from_slice(&bytes[HEADER..HEADER + boxes]);
    bank.block_mut(format::BOX_NAMES).copy_from_slice(&bytes[HEADER + boxes..]);
    number_names(&mut bank, place);
    Ok(bank)
}

/// Writes the boxes of a save as a bank. The file that was there is kept as `.bak`.
pub fn write(folder: &Path, number: usize, save: &Save) -> Result<(), String> {
    let path = path(folder, number);
    let failed = |e: std::io::Error| format!("{}: {e}", path.display());
    std::fs::create_dir_all(folder).map_err(failed)?;
    let (boxes, names) = (save.block(save.boxes()), save.block(format::BOX_NAMES));
    let mut bytes = SIGNATURE.to_vec();
    for word in [VERSION, boxes.len() as u32, names.len() as u32] {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    bytes.extend_from_slice(boxes);
    bytes.extend_from_slice(names);
    if path.is_file() {
        std::fs::copy(&path, path.with_extension("bak")).map_err(failed)?;
    }
    let part = path.with_extension("part");
    std::fs::write(&part, bytes).map_err(failed)?;
    std::fs::rename(&part, &path).map_err(failed)
}

impl SavePage {
    /// The folder of the banks, in the folder of the game.
    fn banks_folder(&self) -> Option<PathBuf> {
        Some(self.data.as_ref()?.sd()?.root().join("save/banks"))
    }

    /// The save whose boxes the tab Boxes shows.
    pub(crate) fn shown_boxes<'a>(&'a self, save: &'a Save) -> &'a Save {
        self.other_bank.as_ref().map_or(save, |bank| &bank.save)
    }

    /// Changes the boxes that the tab shows.
    pub(crate) fn change_boxes(&mut self, change: impl FnOnce(&mut Save)) {
        let Some(mut bank) = self.other_bank.take() else {
            if let Some(save) = self.edited.as_mut() {
                change(save);
            }
            return;
        };
        change(&mut bank.save);
        self.keep_bank(bank);
    }

    fn keep_bank(&mut self, mut bank: Shown) {
        if let Some(folder) = self.banks_folder() {
            match write(&folder, bank.number, &bank.save) {
                Ok(()) => bank.modified = modified(&path(&folder, bank.number)),
                Err(error) => self.status = Some((false, error)),
            }
        }
        self.other_bank = Some(bank);
    }

    /// Reads the chosen bank when it is not the one of the save, and again when its file changed.
    fn open_bank(&mut self, folder: &Path, save: &Save) {
        let used = current(folder);
        if self.bank == 0 || self.bank == used {
            self.bank = 0;
            self.other_bank = None;
            return;
        }
        let file = modified(&path(folder, self.bank));
        if self.other_bank.as_ref().is_some_and(|bank| bank.number == self.bank && bank.modified == file) {
            return;
        }
        match read(folder, self.bank, save) {
            Ok(found) => self.other_bank = Some(Shown { number: self.bank, loaded: found.clone(), save: found, modified: file }),
            Err(error) => {
                self.status = Some((false, error));
                self.bank = 0;
                self.other_bank = None;
            }
        }
    }

    /// Replaces the boxes of the save with one Pokémon of each species and form. The ones that do not fit go in the boxes
    /// after the box 31, which are replaced too. Every replaced box gets the name "BOX" and its number.
    fn give_every_pokemon(&mut self, work: &mut Save) {
        let folder = self.banks_folder();
        let origin = self.origin_of(work);
        let trainer = Trainer::read(work);
        let Some(game) = self.data.as_mut() else { return };
        let list = all::every_pokemon(game, &trainer, origin);
        let count = list.len();
        let mut list = list.into_iter().peekable();
        let mut added = all::fill(work, &mut list, 1);
        let mut last = BOX_COUNT;
        if let Some(folder) = &folder {
            for (place, number) in order(folder).into_iter().enumerate().skip(1) {
                if list.peek().is_none() {
                    break;
                }
                let mut bank = work.clone();
                let put = all::fill(&mut bank, &mut list, box_numbers(place).0);
                if let Err(error) = write(folder, number, &bank) {
                    self.status = Some((false, error));
                    return;
                }
                added += put;
                last = box_numbers(place).1;
            }
        }
        self.other_bank = None;
        let mut message = format!("{added} Pokémon in the boxes.");
        if last > BOX_COUNT {
            message += &format!(" The next ones are in the boxes {} to {last}: turn on More PC boxes in Features to see them in the game.", BOX_COUNT + 1);
        }
        if added < count {
            message += &format!(" No room for {} of them.", count - added);
        }
        self.status = Some((added == count, message));
    }

    pub(crate) fn boxes_tab(&mut self, ui: &mut egui::Ui, loaded: &Save, work: &mut Save) {
        let folder = self.banks_folder();
        // Without the SD card there is no bank.
        if folder.is_none() {
            self.bank = 0;
            self.other_bank = None;
        }
        ui.horizontal_wrapped(|ui| {
            if let Some(folder) = &folder {
                let used = current(folder);
                let shown = if self.bank == 0 { used } else { self.bank };
                ui.label("Boxes").on_hover_text("The save has the boxes 1 to 31. The next ones are on the SD card: with More PC boxes in Features, L and R show them in the PC of the game after the box 31.");
                for (place, number) in order(folder).into_iter().enumerate() {
                    let (first, last) = box_numbers(place);
                    let text = format!("{first}–{last}");
                    if ui.selectable_label(number == shown, text).clicked() {
                        self.bank = number;
                    }
                }
                self.open_bank(folder, work);
                ui.separator();
            }
            if widget::confirm_button(ui, "Give every Pokémon", "Click again: it replaces every box") {
                self.give_every_pokemon(work);
            }
            ui.label(widget::hint("One of each species and form, level 50, not shiny. Replaces all the boxes, and the boxes after the box 31 when they are not enough."));
        });
        match self.other_bank.take() {
            None => self.boxes_grid(ui, loaded, work, true),
            Some(mut bank) => {
                let before = [bank.save.block(bank.save.boxes()).to_vec(), bank.save.block(format::BOX_NAMES).to_vec()];
                let original = bank.loaded.clone();
                self.boxes_grid(ui, &original, &mut bank.save, false);
                let changed = bank.save.block(bank.save.boxes()) != before[0] || bank.save.block(format::BOX_NAMES) != before[1];
                if changed {
                    self.keep_bank(bank);
                } else {
                    self.other_bank = Some(bank);
                }
            }
        }
    }
}
