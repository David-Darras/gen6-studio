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

//! The tools that work on many files at once: the CSV files of all the species, the reset of the data to the romfs,
//! and the undo of both.
//!
//! The data that the studio changes is in files of the SD card. The files of the romfs are never changed. A reset
//! removes the files of the SD card (the game then reads the romfs) or, for the texts, puts the romfs text back
//! in the files. Before a reset or an import, the tools keep a copy of the files of the parts that the operation
//! touches: Undo puts the files back as they were.
//!
//! | Part | Folder or file of the SD card |
//! | --- | --- |
//! | Data | `species/data`, `species/pokedex_data.bin` |
//! | Moves | `species/level_up_moves`, `species/egg_moves` |
//! | Evolutions | `species/evolution` |
//! | Texts | `text` |
//! | Icons | `species/icon` |

use crate::bulk;
use crate::pokedex_data::{self, PokedexData};
use crate::text_csv;
use crate::text_tab::FIELDS;
use crate::{csv, icon_tab, Species};
use sango_core::text::{self, TextFile, LANGUAGES};
use sango_core::{evolution, learnset, Backup, Garc, SdCard};
use sango_ui::task::Task;
use sango_ui::theme::color;
use sango_ui::{egui, widget, Session};
use std::collections::BTreeSet;
use std::path::Path;

/// How many undo steps are kept.
const HISTORY: usize = 20;

/// A kind of data that has its own files and its own tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Data,
    Moves,
    Evolutions,
    Texts,
    Icons,
    Cries,
    Mega,
}

impl Part {
    pub const ALL: [Part; 7] = [Part::Data, Part::Moves, Part::Evolutions, Part::Texts, Part::Icons, Part::Cries, Part::Mega];

    /// The parts of each tab of the page, for the reset window.
    pub const BY_TAB: [(&'static str, &'static [Part]); 3] = [
        ("General", &[Part::Data, Part::Texts, Part::Icons, Part::Cries]),
        ("Learnset", &[Part::Moves]),
        ("Evolution", &[Part::Evolutions, Part::Mega]),
    ];

    fn label(self) -> &'static str {
        match self {
            Part::Data => "Data",
            Part::Moves => "Moves",
            Part::Evolutions => "Evolutions",
            Part::Texts => "Texts",
            Part::Icons => "Icons",
            Part::Cries => "Cries",
            Part::Mega => "Mega Evolutions",
        }
    }

    /// What the part holds, for the help text.
    fn hint(self) -> &'static str {
        match self {
            Part::Data => "Stats, types, abilities, items, shape and the other fields.",
            Part::Moves => "Level-up moves and egg moves.",
            Part::Evolutions => "The evolutions.",
            Part::Texts => "Name, category, description, form name, height and weight, in every language.",
            Part::Icons => "The pictures of the species in the lists.",
            Part::Cries => "The sound of the species.",
            Part::Mega => "The Mega Evolutions of the game for the species (all its forms).",
        }
    }

    /// The folders of the SD card that the part uses.
    fn folders(self) -> &'static [&'static str] {
        match self {
            Part::Data => &["species/data"],
            Part::Moves => &["species/level_up_moves", "species/egg_moves"],
            Part::Evolutions => &["species/evolution", "species/evolution_form"],
            Part::Texts => &["game_text"],
            Part::Icons => &["species/icon"],
            Part::Cries => &["species/cry"],
            Part::Mega => &["species/mega_evolution"],
        }
    }

    /// The single files of the SD card that the part uses.
    fn files(self) -> &'static [&'static str] {
        match self {
            Part::Data => &[pokedex_data::SD_PATH],
            _ => &[],
        }
    }
}

/// The part that a tab of the page shows, when it has one.
pub fn tab_part(tab: usize) -> Option<Part> {
    match tab {
        0 => Some(Part::Data),
        2 => Some(Part::Moves),
        3 => Some(Part::Evolutions),
        _ => None,
    }
}

/// How much a reset reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// The chosen species and form.
    Form,
    /// The chosen species, all its forms.
    Species,
    /// All the species.
    All,
}

/// Copies the files of some parts.
fn snapshot(sd: &SdCard, parts: &[Part], label: String) -> Backup {
    let folders: Vec<&str> = parts.iter().flat_map(|part| part.folders().iter().copied()).collect();
    let loose: Vec<&str> = parts.iter().flat_map(|part| part.files().iter().copied()).collect();
    Backup::snapshot(sd, &folders, &loose, label)
}

/// What a reset needs to know about the romfs.
pub struct RomLibrary<'a> {
    /// The archive of the species data.
    pub species: &'a Garc,
    /// The Pokédex data of the romfs: the shapes and the places of the forms.
    pub pokedex: Option<&'a PokedexData>,
    /// A file of texts as the romfs has it: the language and the file.
    pub texts: &'a dyn Fn(usize, usize) -> Option<TextFile>,
}

/// Puts the files of the parts back to the romfs, for a scope. The files of the SD card are removed, except the
/// Pokédex data and the files of texts that hold other species too: their lines are put back.
pub fn reset(sd: &SdCard, scope: Scope, parts: &[Part], species: usize, form: usize, library: &RomLibrary) -> Result<(), String> {
    let forms: Vec<usize> = match scope {
        Scope::Form => vec![form],
        Scope::Species => (0..csv::form_count(library.species, species)).collect(),
        Scope::All => Vec::new(),
    };
    let remove = |paths: Vec<String>| -> Result<(), String> {
        for path in paths {
            sd.remove(&path)?;
        }
        Ok(())
    };
    for part in parts {
        match (part, scope) {
            (Part::Data, Scope::All) => {
                remove(sd.files_in("species/data"))?;
                remove(vec![pokedex_data::SD_PATH.to_string()])?;
            }
            (Part::Data, _) => {
                remove(forms.iter().map(|&f| crate::sd_path(species, f)).collect())?;
                reset_shapes(sd, species, &forms, library)?;
            }
            (Part::Moves, Scope::All) => {
                remove(sd.files_in("species/level_up_moves"))?;
                remove(sd.files_in("species/egg_moves"))?;
            }
            (Part::Moves, _) => {
                // A species of a pack has no file in the archive.
                remove(forms.iter().filter(|_| species <= crate::SPECIES.len()).map(|&f| learnset::level_up_sd_path(crate::file_index(library.species, species, f))).collect())?;
                // The egg moves belong to the species: the first form takes them with it.
                if forms.contains(&0) {
                    remove(vec![learnset::egg_sd_path(species)])?;
                }
            }
            (Part::Evolutions, Scope::All) => {
                remove(sd.files_in("species/evolution"))?;
                remove(sd.files_in("species/evolution_form"))?;
            }
            (Part::Evolutions, _) => {
                remove(forms.iter().map(|&f| crate::evolution::form_path(species, f)).collect())?;
                remove(forms.iter().filter(|_| species <= crate::SPECIES.len()).map(|&f| evolution::sd_path(crate::file_index(library.species, species, f))).collect())?;
            }
            (Part::Icons, Scope::All) => remove(sd.files_in("species/icon"))?,
            (Part::Icons, _) => {
                // A form that a pack adds has no file of the game: the file of the first form stays.
                let files: BTreeSet<usize> = forms.iter().filter(|&&f| !icon_tab::added_form(species, f)).flat_map(|&f| [false, true].into_iter().filter_map(move |female| icon_tab::icon_file(species, f, female))).collect();
                remove(files.into_iter().map(icon_tab::sd_path).collect())?;
            }
            (Part::Texts, Scope::All) => {
                for language in 0..LANGUAGES.len() {
                    remove(FIELDS.iter().map(|field| text::sd_path(language, field.file)).collect())?;
                }
            }
            (Part::Texts, _) => reset_texts(sd, species, &forms, library)?,
            (Part::Mega, Scope::All) => remove(sd.files_in("species/mega_evolution"))?,
            (Part::Mega, _) => remove(vec![sango_core::mega_evolution::sd_path(species)])?,
            (Part::Cries, Scope::All) => remove(sd.files_in("species/cry"))?,
            (Part::Cries, _) => {
                let waves: BTreeSet<u32> = forms.iter().flat_map(|&f| (0..sango_cry::table::KINDS.len()).filter_map(move |kind| sango_cry::table::voice(species, f, kind))).map(|voice| voice.wave).collect();
                remove(waves.into_iter().map(crate::cry_tab::cry_path).collect())?;
            }
        }
    }
    Ok(())
}

/// Gives the shapes of the forms the value of the romfs, in the Pokédex data of the SD card (when it is there).
fn reset_shapes(sd: &SdCard, species: usize, forms: &[usize], library: &RomLibrary) -> Result<(), String> {
    let Some(mut on_card) = sd.read(pokedex_data::SD_PATH).and_then(|bytes| PokedexData::from_bytes(bytes).ok()) else { return Ok(()) };
    let Some(rom) = library.pokedex else { return Ok(()) };
    for &form in forms {
        if let Some(shape) = rom.shape(species, form) {
            on_card.set_shape(species, form, shape);
        }
    }
    sd.write(pokedex_data::SD_PATH, &on_card.to_bytes())?;
    sd.mark_changed(pokedex_data::SD_PATH)
}

/// Puts the texts of the forms back to the romfs text in the files of the SD card. A file that is the romfs file
/// again is removed.
fn reset_texts(sd: &SdCard, species: usize, forms: &[usize], library: &RomLibrary) -> Result<(), String> {
    let mut lines: BTreeSet<(usize, usize)> = BTreeSet::new();
    for &form in forms {
        let place = library.pokedex.map_or(species, |pokedex| pokedex.place(species, form));
        for field in &FIELDS {
            lines.insert((field.file, crate::text_tab::TextTab::line_of(field, species, place)));
        }
    }
    for language in 0..LANGUAGES.len() {
        let files: BTreeSet<usize> = lines.iter().map(|(file, _)| *file).collect();
        for file in files {
            let path = text::sd_path(language, file);
            let Some(mut on_card) = sd.read(&path).and_then(|bytes| TextFile::from_bytes(&bytes).ok()) else { continue };
            let Some(rom) = (library.texts)(language, file) else { continue };
            for &(_, line) in lines.iter().filter(|(f, _)| *f == file) {
                if let Some(original) = rom.text(line) {
                    on_card.set_text(line, &original)?;
                }
            }
            if on_card == rom {
                sd.remove(&path)?;
            } else {
                sd.write(&path, &on_card.to_bytes())?;
                sd.mark_changed(&path)?;
            }
        }
    }
    Ok(())
}

/// The state of the tools.
pub struct Tools {
    /// The copies for Undo, the last one at the end.
    pub history: Vec<Backup>,
    pub reset_open: bool,
    pub scope: Scope,
    pub parts: [bool; 7],
    /// The parts of the CSV files: Data, Moves, Evolutions, Texts.
    pub csv_parts: [bool; 4],
    /// The windows of the buttons Export all and Import all.
    pub export_open: bool,
    pub import_open: bool,
    /// True when a window just opened: its first check box takes the keys.
    pub focus_window: bool,
    /// The icons, the cries and the models of these windows.
    pub files: bulk::Choice,
    /// The export or the import of these files, while it runs.
    pub bulk: Option<Task>,
    /// True when this work is an import: the files are then read again.
    bulk_import: bool,
    /// What the CSV files of the same click did.
    bulk_before: String,
}

impl Default for Tools {
    fn default() -> Self {
        Tools { history: Vec::new(), reset_open: false, scope: Scope::Form, parts: [false; 7], csv_parts: [true; 4], export_open: false, import_open: false, focus_window: false, files: bulk::Choice::default(), bulk: None, bulk_import: false, bulk_before: String::new() }
    }
}

/// The CSV parts and the name of their file.
const CSV_PARTS: [(Part, &str, &str); 4] = [
    (Part::Data, "species.csv", "Species data"),
    (Part::Moves, "learnsets.csv", "Moves"),
    (Part::Evolutions, "evolutions.csv", "Evolutions"),
    (Part::Texts, "texts.csv", "Texts"),
];

impl Species {
    /// Reads again everything that the files of the SD card can change.
    fn files_changed(&mut self) {
        self.loaded = None;
        self.list_rows = None;
        self.text.reload();
        self.icon_tab.reload();
    }

    /// Keeps a backup when the operation changed files, and says what happened.
    fn finish(&mut self, backup: Backup, session: &Session, done: &str) {
        let Some(sd) = session.sd.as_ref() else { return };
        let count = backup.changes(sd);
        self.files_changed();
        if count == 0 {
            self.status = Some((true, "Nothing changed: the files are already like this.".into()));
            return;
        }
        self.tools.history.push(backup);
        if self.tools.history.len() > HISTORY {
            self.tools.history.remove(0);
        }
        self.status = Some((true, format!("{done} {count} file(s) changed.")));
    }

    /// The parts that a reset window has ticked.
    fn ticked_parts(&self) -> Vec<Part> {
        Part::ALL.iter().zip(self.tools.parts).filter(|(_, on)| *on).map(|(part, _)| *part).collect()
    }

    /// Puts the files of some parts back to the romfs, for a scope.
    pub fn run_reset(&mut self, session: &Session, scope: Scope, parts: &[Part]) {
        let (Some(sd), Some(garc)) = (session.sd.as_ref(), self.garc.as_ref()) else {
            self.status = Some((false, "Choose the folder of the SD card first.".into()));
            return;
        };
        if parts.is_empty() {
            return;
        }
        let names_of: Vec<&str> = parts.iter().map(|part| part.label()).collect();
        let place = match scope {
            Scope::Form => format!("#{:03} {} form {}", self.species, crate::species_name(self.species), self.form),
            Scope::Species => format!("#{:03} {}", self.species, crate::species_name(self.species)),
            Scope::All => "all the species".to_string(),
        };
        let label = format!("Reset {} of {place}", names_of.join(", "));
        let backup = snapshot(sd, parts, label);
        let rom_pokedex = self.read_pokedex_romfs().ok();
        let result = {
            let text = &self.text;
            let texts = |language: usize, file: usize| text.romfs(language, file);
            let library = RomLibrary { species: garc, pokedex: rom_pokedex.as_ref(), texts: &texts };
            reset(sd, scope, parts, self.species, self.form, &library)
        };
        match result {
            Ok(()) => {
                let done = format!("Reset of {} ({place}).", names_of.join(", "));
                self.finish(backup, session, &done);
            }
            Err(message) => {
                // What was done before the error can be undone.
                self.finish(backup, session, "Reset stopped.");
                self.status = Some((false, format!("{message}")));
            }
        }
    }

    /// The window of the reset: the scope and the parts.
    pub fn reset_window(&mut self, ctx: &egui::Context, session: &Session) {
        if !self.tools.reset_open {
            return;
        }
        let mut open = true;
        let mut run = false;
        let mut close = false;
        let species_name = crate::species_name(self.species);
        let species_name = species_name.as_str();
        egui::Window::new("Reset to the romfs").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).open(&mut open).show(ctx, |ui| {
            ui.set_max_width(520.0);
            ui.label(egui::RichText::new("How much").strong());
            ui.radio_value(&mut self.tools.scope, Scope::Form, format!("This form: #{:03} {species_name}, form {}", self.species, self.form));
            ui.radio_value(&mut self.tools.scope, Scope::Species, format!("This species, all its forms: #{:03} {species_name}", self.species));
            ui.radio_value(&mut self.tools.scope, Scope::All, "All the species");
            ui.add_space(8.0);
            ui.label(egui::RichText::new("What").strong());
            for (tab, parts) in Part::BY_TAB {
                ui.label(egui::RichText::new(tab).color(color::muted()).size(12.5));
                for part in parts {
                    let place = Part::ALL.iter().position(|p| p == part).unwrap_or(0);
                    ui.horizontal(|ui| {
                        ui.add_space(12.0);
                        ui.checkbox(&mut self.tools.parts[place], part.label());
                        ui.label(widget::hint(part.hint()));
                    });
                }
            }
            ui.horizontal(|ui| {
                if ui.small_button("All parts").clicked() {
                    self.tools.parts = [true; 7];
                }
                if ui.small_button("No part").clicked() {
                    self.tools.parts = [false; 7];
                }
            });
            ui.add_space(8.0);
            ui.label(widget::hint("The files of the SD card go back to the data of the romfs. The changes that are not saved are lost."));
            if self.tools.scope == Scope::All {
                ui.label(egui::RichText::new("This reaches every species.").color(color::ROSE));
            }
            ui.label(widget::hint("The game takes the removed files again at the next start."));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let any = self.tools.parts.iter().any(|on| *on) && session.sd.is_some();
                ui.add_enabled_ui(any, |ui| {
                    run = widget::button_styled(ui, egui::RichText::new("Reset").color(color::WHITE), Some(color::ROSE));
                });
                close = widget::button(ui, "Cancel");
            });
        });
        if run {
            let parts = self.ticked_parts();
            let scope = self.tools.scope;
            self.run_reset(session, scope, &parts);
            self.tools.reset_open = false;
        }
        if close || !open {
            self.tools.reset_open = false;
        }
    }

    /// The windows of the buttons Export all and Import all: what to write or to read, for all the species.
    pub fn csv_windows(&mut self, ctx: &egui::Context, session: &Session) {
        self.show_bulk(ctx);
        for import in [false, true] {
            let shown = if import { self.tools.import_open } else { self.tools.export_open };
            if !shown {
                continue;
            }
            let mut open = true;
            let mut run = false;
            let mut close = false;
            let title = if import { "Import all" } else { "Export all" };
            egui::Window::new(title).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).open(&mut open).show(ctx, |ui| {
                ui.set_width(300.0);
                ui.label(widget::title("Tables (CSV)"));
                for (place, (_, file, label)) in CSV_PARTS.iter().enumerate() {
                    let response = widget::checkbox(ui, &mut self.tools.csv_parts[place], label).on_hover_text(*file);
                    if place == 0 && std::mem::take(&mut self.tools.focus_window) {
                        widget::set_active_id(ui, response.id);
                    }
                }
                ui.add_space(6.0);
                ui.label(widget::title("Files"));
                for (kind, (label, folder)) in bulk::KINDS.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let note = match kind {
                            2 => format!("In the folder \"{folder}\". About 1000 models and 2.4 GB: the work takes some minutes."),
                            _ => format!("In the folder \"{folder}\"."),
                        };
                        widget::checkbox(ui, &mut self.tools.files.ticked[kind], label).on_hover_text(note);
                        if kind == 1 && !import {
                            let wav = &mut self.tools.files.wav;
                            let combo = sango_ui::menu::ComboBox::from_id_salt("bulk_cry_format").width(52.0).selected_text(if *wav { "WAV" } else { "MP3" }).show_ui(ui, |ui| {
                                sango_ui::widget::menu_value(ui, wav, false, "MP3");
                                sango_ui::widget::menu_value(ui, wav, true, "WAV");
                            });
                            sango_ui::focus::combo_arrows(ui, &combo.response, wav, &[false, true]);
                        }
                    });
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let any = self.tools.csv_parts.iter().chain(&self.tools.files.ticked).any(|on| *on);
                    ui.add_enabled_ui(any, |ui| {
                        let label = egui::RichText::new(if import { "Choose the folder and import" } else { "Choose the folder and export" }).color(color::WHITE);
                        run = widget::button_styled(ui, label, Some(color::ACCENT));
                    });
                    close = widget::button(ui, "Cancel");
                });
            });
            if run {
                let title = if import { "Folder of the files to import" } else { "Folder for the export" };
                if let Some(folder) = sango_ui::dialog::FileDialog::new().set_title(title).pick_folder() {
                    self.run_all(session, &folder, import);
                }
            }
            if run || close || !open {
                if import {
                    self.tools.import_open = false;
                } else {
                    self.tools.export_open = false;
                }
            }
        }
    }

    /// Writes or reads what is ticked: the tables at once, then the other files in a work that shows how far it is.
    pub fn run_all(&mut self, session: &Session, folder: &Path, import: bool) {
        let tables = self.tools.csv_parts.iter().any(|on| *on);
        let files = self.tools.files;
        let any_file = files.ticked.iter().any(|on| *on);
        self.status = None;
        if tables {
            if import {
                self.import_csv_files(session, folder, any_file);
            } else {
                self.export_csv_files(session, folder);
            }
        }
        // The tables that failed stop the whole work.
        if !any_file || self.status.as_ref().is_some_and(|(ok, _)| !ok) {
            return;
        }
        let Some(dump) = session.dump.clone() else {
            self.status = Some((false, "Choose the dump of the game on the Home page.".into()));
            return;
        };
        if import && session.sd.is_none() {
            self.status = Some((false, "Choose the SD card on the Home page.".into()));
            return;
        }
        let source = bulk::Source { dump, sd: session.sd.clone() };
        let folder = folder.to_path_buf();
        self.tools.bulk_before = self.status.take().map_or_else(String::new, |(_, message)| message);
        self.tools.bulk_import = import;
        self.tools.bulk = Some(Task::start(if import { "Import all" } else { "Export all" }, move |progress| {
            if import {
                bulk::import(&source, &folder, files, progress)
            } else {
                bulk::export(&source, &folder, files, progress)
            }
        }));
    }

    /// Shows how far the work on the files is, and takes its result.
    fn show_bulk(&mut self, ctx: &egui::Context) {
        let Some((ok, message)) = self.tools.bulk.as_mut().and_then(|task| task.show(ctx)) else { return };
        self.tools.bulk = None;
        if self.tools.bulk_import {
            crate::extras::invalidate();
            self.files_changed();
            self.cry_tab.forget();
            self.model_tab.files_changed();
        }
        let before = std::mem::take(&mut self.tools.bulk_before);
        self.status = Some((ok, format!("{before} {message}").trim().to_string()));
        ctx.request_repaint();
    }

    /// The texts library for the CSV functions.
    fn with_text_library<R>(&self, sd: Option<&SdCard>, call: impl FnOnce(&text_csv::Library) -> R) -> Option<R> {
        let garc = self.garc.as_ref()?;
        let texts = |language: usize, file: usize| self.text.romfs(language, file);
        let library = text_csv::Library { species: garc, pokedex: self.pokedex.as_ref(), sd, romfs: &texts };
        Some(call(&library))
    }

    /// Writes the CSV files of the ticked parts in a folder.
    fn export_csv_files(&mut self, session: &Session, folder: &Path) {
        let Some(garc) = &self.garc else { return };
        let sd = session.sd.as_ref();
        let mut written = Vec::new();
        let mut result: Result<(), String> = Ok(());
        for (place, (part, file, _)) in CSV_PARTS.iter().enumerate() {
            if !self.tools.csv_parts[place] {
                continue;
            }
            let text = match part {
                Part::Data => Some(csv::export(garc, sd, self.pokedex.as_ref())),
                Part::Moves => self.learnset.csv_export(sd),
                Part::Evolutions => self.evolution.csv_export(sd),
                _ => self.with_text_library(sd, text_csv::export),
            };
            let Some(text) = text else {
                result = Err(format!("{file}: the data is not open."));
                break;
            };
            let path = folder.join(file);
            if let Err(error) = std::fs::write(&path, &text) {
                result = Err(format!("{}: {error}", path.display()));
                break;
            }
            written.push(*file);
        }
        self.status = Some(match result {
            Ok(()) => (true, format!("Exported {} for all the species to {}.", written.join(", "), folder.display())),
            Err(message) => (false, message),
        });
    }

    /// Reads the CSV files of the ticked parts from a folder, checks them, and writes the changes. With `more`, other files are read
    /// after the tables: a folder without a table is then not a failure.
    fn import_csv_files(&mut self, session: &Session, folder: &Path, more: bool) {
        let Some(sd) = session.sd.as_ref() else { return };
        let parts: Vec<Part> = CSV_PARTS.iter().enumerate().filter(|(place, _)| self.tools.csv_parts[*place]).map(|(_, (part, _, _))| *part).collect();
        let backup = snapshot(sd, &parts, format!("Import of CSV files from {}", folder.display()));
        let mut report = Vec::new();
        let mut failure = None;
        for (place, (part, file, label)) in CSV_PARTS.iter().enumerate() {
            let path = folder.join(file);
            if !self.tools.csv_parts[place] || !Path::new(&path).is_file() {
                continue;
            }
            let outcome = std::fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display())).and_then(|text| self.import_one(*part, &text, sd));
            match outcome {
                Ok(count) => report.push(format!("{label} {count}")),
                Err(message) => {
                    failure = Some(format!("{file}: {message}"));
                    break;
                }
            }
        }
        if let Some(message) = failure {
            self.finish(backup, session, "Import stopped.");
            self.status = Some((false, format!("{message}")));
            return;
        }
        if report.is_empty() {
            if more {
                return;
            }
            self.status = Some((false, format!("No file of the ticked parts is in {}.", folder.display())));
            return;
        }
        let done = format!("Imported ({}).", report.join(", "));
        self.finish(backup, session, &done);
    }

    /// Checks and applies the text of one CSV file. Gives the number of files that were written.
    fn import_one(&mut self, part: Part, text: &str, sd: &SdCard) -> Result<usize, String> {
        match part {
            Part::Data => {
                let garc = self.garc.as_ref().ok_or("The archive is not open.")?;
                let rows = csv::parse(text)?;
                let report = csv::apply(&rows, garc, sd, &mut self.pokedex)?;
                // A file that is the same as the game is not a change: it goes away.
                let romfs = |name: &str| {
                    let (species, form) = name.split_once('_')?;
                    garc.first_file(crate::file_index(garc, species.parse().ok()?, form.parse().ok()?)).map(|bytes| bytes.to_vec())
                };
                sango_core::modified::remove_unchanged(sd, "species/data", &romfs)?;
                Ok(report.written + report.shape_written as usize)
            }
            Part::Moves => self.learnset.csv_import(sd, text),
            Part::Evolutions => self.evolution.csv_import(sd, text),
            _ => self
                .with_text_library(Some(sd), |library| text_csv::parse(text, library).and_then(|rows| text_csv::apply(&rows, library, sd)))
                .unwrap_or_else(|| Err("The archive is not open.".into())),
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn card(name: &str) -> SdCard {
        let path = std::env::temp_dir().join(format!("sango_tools_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        SdCard::open(path.to_str().unwrap()).unwrap()
    }

    /// With the dump of the game: the resets reach the scope that is asked, and only the parts that are asked.
    #[test]
    fn the_resets_reach_the_scope_and_the_parts() {
        let Ok(root) = std::env::var("SANGO_DUMP") else { return };
        let dump = sango_core::Dump::open(&root).unwrap();
        let species = Garc::open(&dump.archive(crate::ARCHIVE)).unwrap();
        let archives: Vec<Option<Garc>> = LANGUAGES.iter().map(|l| Garc::open(&dump.archive(l.archive)).ok()).collect();
        let texts = |language: usize, file: usize| archives.get(language)?.as_ref()?.first_file(sango_core::text::native(file)).and_then(|b| TextFile::from_bytes(b).ok());
        let rom_pokedex = Garc::open(&dump.archive(pokedex_data::ARCHIVE)).ok().and_then(|g| g.first_file(pokedex_data::FILE).and_then(|b| PokedexData::from_bytes(b.to_vec()).ok()));
        let library = RomLibrary { species: &species, pokedex: rom_pokedex.as_ref(), texts: &texts };
        let sd = card("reset");
        for file in ["species/data/1_0.bin", "species/data/2_0.bin", "species/level_up_moves/1.bin", "species/level_up_moves/2.bin", "species/evolution/1.bin"] {
            sd.write(file, b"x").unwrap();
        }
        // The data of one form only.
        reset(&sd, Scope::Form, &[Part::Data], 1, 0, &library).unwrap();
        assert!(sd.read("species/data/1_0.bin").is_none());
        assert!(sd.read("species/data/2_0.bin").is_some());
        assert!(sd.read("species/level_up_moves/1.bin").is_some(), "the moves are another part");
        // The moves of all the species.
        reset(&sd, Scope::All, &[Part::Moves], 1, 0, &library).unwrap();
        assert!(sd.files_in("species/level_up_moves").is_empty());
        assert!(sd.read("species/data/2_0.bin").is_some());
        // A text of one species goes back, the others stay.
        let mut file = TextFile::from_bytes(texts(2, 98).unwrap().to_bytes().as_slice()).unwrap();
        file.set_text(1, "Changed").unwrap();
        file.set_text(2, "Changed too").unwrap();
        sd.write(&text::sd_path(2, 98), &file.to_bytes()).unwrap();
        reset(&sd, Scope::Species, &[Part::Texts], 1, 0, &library).unwrap();
        let after = TextFile::from_bytes(&sd.read(&text::sd_path(2, 98)).unwrap()).unwrap();
        assert_eq!(after.text(1).as_deref(), Some("Bulbasaur"));
        assert_eq!(after.text(2).as_deref(), Some("Changed too"));
        // The last change goes back: the file is the romfs file again, so it is removed.
        reset(&sd, Scope::Species, &[Part::Texts], 2, 0, &library).unwrap();
        assert!(sd.read(&text::sd_path(2, 98)).is_none());
    }
}

#[cfg(test)]
mod test_all {
    use super::*;

    /// The window "Export all" takes the keys: Space changes its check boxes, and Ctrl and an arrow go from one to the next.
    #[test]
    fn the_keys_choose_what_goes_out() {
        let mut page = Species::default();
        page.tools.export_open = true;
        page.tools.focus_window = true;
        let session = Session::default();
        let ctx = egui::Context::default();
        let frame = |page: &mut Species, key: Option<(egui::Key, egui::Modifiers)>| {
            let events = key.map(|(key, modifiers)| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers });
            let modifiers = key.map_or_else(Default::default, |(_, modifiers)| modifiers);
            let screen = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0)));
            for input in [egui::RawInput { screen_rect: screen, events: events.into_iter().collect(), modifiers, ..Default::default() }, egui::RawInput { screen_rect: screen, ..Default::default() }] {
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        widget::set_page_focus(ctx, true);
                        widget::update_navigation(ui);
                        page.csv_windows(ui.ctx(), &session);
                    });
                });
            }
        };
        for _ in 0..3 {
            frame(&mut page, None);
        }
        frame(&mut page, Some((egui::Key::Space, egui::Modifiers::NONE)));
        assert_eq!(page.tools.csv_parts, [false, true, true, true], "the first box has the keys");
        // Down to the last box of the files: the models.
        for _ in 0..6 {
            frame(&mut page, Some((egui::Key::ArrowDown, egui::Modifiers::CTRL)));
        }
        frame(&mut page, Some((egui::Key::Space, egui::Modifiers::NONE)));
        assert_eq!(page.tools.files.ticked, [true, true, true], "the models are ticked");
        assert!(page.tools.export_open);
    }
}
