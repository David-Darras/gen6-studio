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

//! The lines of the files of texts of the game that a page shows in text boxes and changes, in the eight languages.

use crate::{egui, widget};
use crate::theme::color;
use sango_core::text::{self, TextFile, LANGUAGES};
use sango_core::{Dump, Garc, SdCard};
use std::collections::HashMap;

/// The lines of the files of texts that a page changes, in the eight languages: the SD card first, then the romfs. A file that was changed
/// goes back on the SD card with the layout of the romfs.
#[derive(Default)]
pub struct TextLines {
    archives: Vec<Option<Garc>>,
    files: HashMap<(usize, usize), TextFile>,
    saved: HashMap<(usize, usize), TextFile>,
    buffers: HashMap<(usize, usize, usize), String>,
    errors: HashMap<(usize, usize, usize), String>,
    /// The language of the boxes (0 to 7).
    pub language: usize,
}

impl TextLines {
    pub fn open(&mut self, dump: &Dump) {
        self.archives = LANGUAGES.iter().map(|language| Garc::open(&dump.archive(language.archive)).ok()).collect();
        self.language = crate::language::preferred();
        self.reload();
    }

    pub fn reload(&mut self) {
        self.files.clear();
        self.saved.clear();
        self.buffers.clear();
        self.errors.clear();
    }

    pub fn load(&mut self, sd: Option<&SdCard>, language: usize, file: usize) {
        if self.files.contains_key(&(language, file)) {
            return;
        }
        let on_card = sd.and_then(|sd| sd.read(&text::sd_path(language, file))).and_then(|bytes| TextFile::from_bytes(&bytes).ok());
        let found = on_card.or_else(|| self.archives.get(language)?.as_ref()?.first_file(sango_core::text::native(file)).and_then(|bytes| TextFile::from_bytes(bytes).ok()));
        if let Some(found) = found {
            self.saved.insert((language, file), found.clone());
            self.files.insert((language, file), found);
        }
    }

    pub fn text(&mut self, sd: Option<&SdCard>, language: usize, file: usize, line: usize) -> Option<String> {
        self.load(sd, language, file);
        self.files.get(&(language, file))?.text(line)
    }

    pub fn changed(&self) -> bool {
        self.files.iter().any(|(key, file)| self.saved.get(key) != Some(file))
    }

    pub fn save(&mut self, sd: &SdCard) -> Result<(), String> {
        let mut changed: Vec<(usize, usize)> = self.files.iter().filter(|(key, file)| self.saved.get(*key) != Some(*file)).map(|(key, _)| *key).collect();
        changed.sort_unstable();
        for key in changed {
            let path = text::sd_path(key.0, key.1);
            sd.write(&path, &self.files[&key].to_bytes()).and_then(|_| sd.mark_changed(&path))?;
            self.saved.insert(key, self.files[&key].clone());
        }
        Ok(())
    }

    /// A text box for a line of a file, in the chosen language.
    pub fn edit(&mut self, ui: &mut egui::Ui, sd: Option<&SdCard>, file: usize, line: usize, rows: usize) {
        let language = self.language;
        self.load(sd, language, file);
        let key = (language, file, line);
        let Some(found) = self.files.get_mut(&(language, file)) else {
            ui.label(widget::hint("This text is not in the files that were read."));
            return;
        };
        let Some(original) = found.text(line) else {
            ui.label(widget::hint("This text has no line in this file."));
            return;
        };
        let buffer = self.buffers.entry(key).or_insert(original);
        let response = crate::game_text::edit(ui, key, buffer, rows, (ui.available_width() - 34.0).clamp(150.0, 520.0));
        if response.changed() {
            match found.set_text(line, buffer) {
                Ok(()) => {
                    self.errors.remove(&key);
                }
                Err(message) => {
                    self.errors.insert(key, message);
                }
            }
        }
        if let Some(message) = self.errors.get(&key) {
            ui.label(egui::RichText::new(format!("{message} The change is not kept until the text is right.")).color(color::ROSE).size(13.0));
        }
    }
}

