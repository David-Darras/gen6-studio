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

//! Banks of boxes: more boxes than the 31 of the save. The save holds one bank, the one in use. The other banks are files of
//! the SD card, `save/banks/<number>.bin`; `save/banks/current` says the number of the bank in use. The plugin changes the bank
//! in use while the game runs.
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

/// The number of banks, the one in use with them.
pub const BANKS: usize = 8;
const SIGNATURE: &[u8; 4] = b"GBNK";
const VERSION: u32 = 1;
const HEADER: usize = 16;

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

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// The boxes of a bank in a copy of the save. A bank with no file has empty boxes with the names of the save.
pub fn read(folder: &Path, number: usize, save: &Save) -> Result<Save, String> {
    let mut bank = save.clone();
    let path = path(folder, number);
    let Ok(bytes) = std::fs::read(&path) else {
        for number in 0..BOX_COUNT {
            for slot in 0..BOX_SLOTS {
                data::set_boxed(&mut bank, number, slot, &Pokemon::empty());
            }
        }
        return Ok(bank);
    };
    let word = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let (boxes, names) = (bank.block(bank.boxes()).len(), bank.block(format::BOX_NAMES).len());
    if bytes.get(..4) != Some(&SIGNATURE[..]) || word(4) != Some(VERSION as usize) || word(8) != Some(boxes) || word(12) != Some(names) || bytes.len() != HEADER + boxes + names {
        return Err(format!("{} is not a bank of this game.", path.display()));
    }
    let block = bank.boxes();
    bank.block_mut(block).copy_from_slice(&bytes[HEADER..HEADER + boxes]);
    bank.block_mut(format::BOX_NAMES).copy_from_slice(&bytes[HEADER + boxes..]);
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

    /// Replaces the boxes of the save with one Pokémon of each species and form. The ones that do not fit go in the next banks,
    /// whose boxes are replaced too.
    fn give_every_pokemon(&mut self, work: &mut Save) {
        let folder = self.banks_folder();
        let origin = self.origin_of(work);
        let trainer = Trainer::read(work);
        let Some(game) = self.data.as_mut() else { return };
        let list = all::every_pokemon(game, &trainer, origin);
        let count = list.len();
        let mut list = list.into_iter().peekable();
        let mut added = all::fill(work, &mut list);
        let mut banks = Vec::new();
        if let Some(folder) = &folder {
            let used = current(folder);
            for number in (1..=BANKS).filter(|&number| number != used) {
                if list.peek().is_none() {
                    break;
                }
                let mut bank = work.clone();
                let put = all::fill(&mut bank, &mut list);
                if let Err(error) = write(folder, number, &bank) {
                    self.status = Some((false, error));
                    return;
                }
                added += put;
                banks.push(number.to_string());
            }
        }
        self.other_bank = None;
        let mut message = format!("{added} Pokémon in the boxes.");
        if !banks.is_empty() {
            message += &format!(" The next ones are in the banks {}.", banks.join(", "));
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
                ui.label("Bank").on_hover_text("31 more boxes each. In the game, the menu Save > Box Banks changes the bank in use.");
                for number in 1..=BANKS {
                    let text = if number == used { format!("{number} (in use)") } else { number.to_string() };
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
            ui.label(widget::hint("One of each species and form, level 50, not shiny. Replaces all the boxes, and the next banks when one is not enough."));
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
