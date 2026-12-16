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

//! The tools that work on many files at once: the CSV files of the types, the reset to the romfs, and the undo.
//!
//! The files that the studio changes are on the SD card. A reset removes the files of the SD card (the game then reads the
//! romfs and the plugin uses the chart of the game). Before a reset or an import, the tools keep a copy of the files of the
//! parts that the operation touches: Undo puts the files back.
//!
//! | Part | Files of the SD card |
//! | --- | --- |
//! | Chart | `type/chart.bin` |
//! | Types | `type/types.csv`, the folder `type/icon` |
//! | Names | the file of the names of the types, `text/<language>/18.bin` |

use crate::icons::{self, TypeIcons};
use crate::{chart, texts, types, Type, GAME_TYPES};
use sango_core::text::LANGUAGES;
use sango_core::{Backup, SdCard};
use sango_ui::theme::color;
use sango_ui::{egui, widget, Session};
use std::path::Path;

/// How many undo steps are kept.
const HISTORY: usize = 20;

/// Where the chart is on the SD card.
pub const CHART_PATH: &str = "type/chart.bin";

/// A kind of data that has its own files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Chart,
    Types,
    Names,
}

impl Part {
    const ALL: [Part; 3] = [Part::Chart, Part::Types, Part::Names];

    fn label(self) -> &'static str {
        match self {
            Part::Chart => "Chart",
            Part::Types => "Types",
            Part::Names => "Names",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Part::Chart => "The effect of each type against each type.",
            Part::Types => "The new types and the icons of all the types, in every language.",
            Part::Names => "The names of the types of the game, in every language.",
        }
    }

    /// The files of the SD card that the part uses: the folders, and the single files.
    fn files(self) -> (Vec<&'static str>, Vec<String>) {
        match self {
            Part::Chart => (Vec::new(), vec![CHART_PATH.to_string()]),
            Part::Types => (vec![icons::SD_FOLDER], vec![types::SD_PATH.to_string()]),
            Part::Names => (Vec::new(), (0..sango_core::text::LANGUAGES.len()).map(|l| sango_core::text::sd_path(l, texts::FILE)).collect()),
        }
    }
}

/// The state of the tools.
pub struct Tools {
    /// The copies for Undo, the last one at the end.
    pub history: Vec<Backup>,
    pub reset_open: bool,
    /// The parts of the reset window: Chart, Types, Names.
    pub parts: [bool; 3],
    /// The parts of the CSV files: Types, Chart, Names.
    pub csv_parts: [bool; 3],
    /// The windows of the buttons Export all and Import all.
    pub export_open: bool,
    pub import_open: bool,
    /// True when a window just opened: its first check box takes the keys.
    pub focus_window: bool,
    /// True when these windows take the icons too.
    pub icons: bool,
}

impl Default for Tools {
    fn default() -> Self {
        Tools { history: Vec::new(), reset_open: false, parts: [true, false, false], csv_parts: [true; 3], export_open: false, import_open: false, focus_window: false, icons: true }
    }
}

/// The CSV parts: the part, the name of the file, and the label. The types come first: the chart needs them.
const CSV_PARTS: [(Part, &str, &str); 3] = [(Part::Types, "types.csv", "Types"), (Part::Chart, "type_chart.csv", "Chart"), (Part::Names, "type_texts.csv", "Names")];

/// The folder of the pictures of the icons, in the folder of an export.
const ICON_FOLDER: &str = "type_icons";

/// The type and the language of the name of a picture of an export, as in `type_9_en.png`.
fn icon_named(path: &Path) -> Option<(usize, usize)> {
    if !path.extension()?.to_str()?.eq_ignore_ascii_case("png") {
        return None;
    }
    let (id, folder) = path.file_stem()?.to_str()?.strip_prefix("type_")?.split_once('_')?;
    Some((id.parse().ok()?, LANGUAGES.iter().position(|language| language.folder == folder)?))
}

/// Gives their new icon to the types that the pictures of a folder name. A picture that looks like the icon of now changes
/// nothing. Gives the number of icons that changed.
fn import_icons(sd: &SdCard, folder: &Path) -> Result<usize, String> {
    // The types of the SD card (the table that was just imported, when it is ticked) tell which types exist.
    let list = sd.read(types::SD_PATH).and_then(|b| String::from_utf8(b).ok()).and_then(|t| types::TypeList::from_csv(&t).ok()).unwrap_or_default();
    let known = list.ids();
    let mut icons = TypeIcons::default();
    icons.load_card(Some(sd));
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))?.flatten().map(|entry| entry.path()).filter(|path| icon_named(path).is_some()).collect();
    // The English icons first: the other languages of a new type are compared with them.
    files.sort_by_key(|path| icon_named(path).map(|(id, language)| (id, language != icons::ENGLISH, language)));
    let mut changed = 0;
    for path in files {
        let Some((id, language)) = icon_named(&path) else { continue };
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if !known.contains(&id) {
            return Err(format!("{name}: there is no type {id}."));
        }
        let picture = image::open(&path).map_err(|e| format!("{name}: {e}"))?.to_rgba8();
        if icons.rgba(id, language).is_some_and(|now| now == *picture.as_raw()) {
            continue;
        }
        icons.import(id, language, &path).map_err(|message| format!("{name}: {message}"))?;
        changed += 1;
    }
    icons.save(sd)?;
    Ok(changed)
}

/// Copies the files of some parts.
fn snapshot(sd: &SdCard, parts: &[Part], label: String) -> Backup {
    let mut folders = Vec::new();
    let mut loose = Vec::new();
    for part in parts {
        let (f, l) = part.files();
        folders.extend(f);
        loose.extend(l);
    }
    let loose: Vec<&str> = loose.iter().map(|s| s.as_str()).collect();
    Backup::snapshot(sd, &folders, &loose, label)
}

impl Type {
    /// Reads again everything that the files of the SD card can change.
    fn files_changed(&mut self) {
        self.loaded = false;
        self.texts.reload();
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

    /// Puts the files of some parts back to the romfs.
    pub fn run_reset(&mut self, session: &Session, parts: &[Part]) {
        let Some(sd) = session.sd.as_ref() else {
            self.status = Some((false, "Choose the folder of the SD card first.".into()));
            return;
        };
        if parts.is_empty() {
            return;
        }
        let names: Vec<&str> = parts.iter().map(|part| part.label()).collect();
        let backup = snapshot(sd, parts, format!("Reset {} of the types", names.join(", ")));
        let result = (|| -> Result<(), String> {
            for part in parts {
                let (folders, loose) = part.files();
                for folder in folders {
                    for path in sd.files_in(folder) {
                        sd.remove(&path)?;
                    }
                }
                for path in loose {
                    sd.remove(&path)?;
                }
            }
            Ok(())
        })();
        match result {
            Ok(()) => {
                let done = format!("Reset of {}.", names.join(", "));
                self.finish(backup, session, &done);
            }
            Err(message) => {
                self.finish(backup, session, "Reset stopped.");
                self.status = Some((false, format!("{message} The files that were already changed can be undone.")));
            }
        }
    }

    /// Gives back the files of the last operation.
    pub fn undo(&mut self, session: &Session) {
        let (Some(sd), Some(backup)) = (session.sd.as_ref(), self.tools.history.pop()) else { return };
        self.status = Some(match backup.restore(sd) {
            Ok(count) => (true, format!("Undone: {}. {count} file(s) put back.", backup.label)),
            Err(message) => (false, message),
        });
        self.files_changed();
    }

    /// The window of the reset: the parts.
    pub fn reset_window(&mut self, ctx: &egui::Context, session: &Session) {
        if !self.tools.reset_open {
            return;
        }
        let mut open = true;
        let mut run = false;
        let mut close = false;
        egui::Window::new("Reset to the romfs").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).open(&mut open).show(ctx, |ui| {
            ui.set_max_width(520.0);
            ui.label(egui::RichText::new("What").strong());
            for (place, part) in Part::ALL.iter().enumerate() {
                widget::chip(ui, part.label(), &mut self.tools.parts[place]).on_hover_text(part.hint());
                ui.label(widget::hint(part.hint()));
            }
            ui.add_space(8.0);
            ui.label(widget::hint("The files of the SD card go back to the data of the romfs and to the chart of the game. The changes that are not saved are lost."));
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
            let parts: Vec<Part> = Part::ALL.iter().zip(self.tools.parts).filter(|(_, on)| *on).map(|(part, _)| *part).collect();
            self.run_reset(session, &parts);
            self.tools.reset_open = false;
        }
        if close || !open {
            self.tools.reset_open = false;
        }
    }

    /// The windows of the buttons Export all and Import all: the CSV files and the icons of the types, for what the user ticks.
    pub fn csv_windows(&mut self, ctx: &egui::Context, session: &Session) {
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
                widget::checkbox(ui, &mut self.tools.icons, "Icons (PNG)").on_hover_text(format!("In the folder \"{ICON_FOLDER}\": one picture for each type and each language."));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let any = (self.tools.icons || self.tools.csv_parts.iter().any(|on| *on)) && (!import || session.sd.is_some());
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
                    if import {
                        self.import_all(session, &folder);
                    } else {
                        self.export_all(session, &folder);
                    }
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

    /// Writes what is ticked in a folder.
    pub fn export_all(&mut self, session: &Session, folder: &Path) {
        self.status = None;
        if self.tools.csv_parts.iter().any(|on| *on) {
            self.export_csv_files(session, folder);
        }
        if !self.tools.icons || self.status.as_ref().is_some_and(|(ok, _)| !ok) {
            return;
        }
        let before = self.status.take().map_or_else(String::new, |(_, message)| message);
        self.status = Some(match self.export_icons(&folder.join(ICON_FOLDER)) {
            Ok(count) => (true, format!("{before} {count} icons written.").trim().to_string()),
            Err(message) => (false, message),
        });
    }

    /// Writes every icon in a folder: the icons of the game, and the icons of the user.
    fn export_icons(&self, folder: &Path) -> Result<usize, String> {
        std::fs::create_dir_all(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
        let mut written = 0;
        for id in self.list.ids() {
            for (language, names) in LANGUAGES.iter().enumerate() {
                // A new type shows its English icon in a language that has none: it has no file there.
                let own = id < GAME_TYPES || self.icons.has_override(id, language);
                if own && self.icons.rgba(id, language).is_some() {
                    self.icons.export(id, language, &folder.join(format!("type_{id}_{}.png", names.folder)))?;
                    written += 1;
                }
            }
        }
        Ok(written)
    }

    /// Reads what is ticked from a folder, checks it, and writes the changes on the SD card. One Undo takes all of it back.
    pub fn import_all(&mut self, session: &Session, folder: &Path) {
        let Some(sd) = session.sd.as_ref() else { return };
        let mut parts: Vec<Part> = CSV_PARTS.iter().enumerate().filter(|(place, _)| self.tools.csv_parts[*place]).map(|(_, (part, _, _))| *part).collect();
        // The icons are among the files of the types.
        if self.tools.icons && !parts.contains(&Part::Types) {
            parts.push(Part::Types);
        }
        let backup = snapshot(sd, &parts, format!("Import from {}", folder.display()));
        let mut report = Vec::new();
        let mut failure = None;
        for (place, (part, file, label)) in CSV_PARTS.iter().enumerate() {
            let path = folder.join(file);
            if !self.tools.csv_parts[place] || !path.is_file() {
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
        let inside = folder.join(ICON_FOLDER);
        if failure.is_none() && self.tools.icons && inside.is_dir() {
            match import_icons(sd, &inside) {
                Ok(count) => report.push(format!("Icons {count}")),
                Err(message) => failure = Some(message),
            }
        }
        if let Some(message) = failure {
            self.finish(backup, session, "Import stopped.");
            self.status = Some((false, format!("{message} The files that were already written can be undone.")));
            return;
        }
        if report.is_empty() {
            self.status = Some((false, format!("No file of what is ticked is in {}.", folder.display())));
            return;
        }
        let done = format!("Imported ({}).", report.join(", "));
        self.finish(backup, session, &done);
    }

    /// Writes the CSV files of the ticked parts in a folder.
    fn export_csv_files(&mut self, session: &Session, folder: &Path) {
        let sd = session.sd.as_ref();
        let mut written = Vec::new();
        let mut result: Result<(), String> = Ok(());
        for (place, (part, file, _)) in CSV_PARTS.iter().enumerate() {
            if !self.tools.csv_parts[place] {
                continue;
            }
            let text = match part {
                Part::Types => self.list.to_csv(),
                Part::Chart => self.chart.to_csv(&self.list.ids()),
                Part::Names => {
                    let text = &self.texts;
                    let romfs = |language: usize, file: usize| text.romfs(language, file);
                    texts::export(&texts::Library { sd, romfs: &romfs })
                }
            };
            let path = folder.join(file);
            if let Err(error) = std::fs::write(&path, &text) {
                result = Err(format!("{}: {error}", path.display()));
                break;
            }
            written.push(*file);
        }
        self.status = Some(match result {
            Ok(()) => (true, format!("Exported {} to {}.", written.join(", "), folder.display())),
            Err(message) => (false, message),
        });
    }

    /// Checks and applies the text of one CSV file. Gives the number of files that were written.
    fn import_one(&self, part: Part, text: &str, sd: &SdCard) -> Result<usize, String> {
        match part {
            Part::Types => {
                let list = types::TypeList::from_csv(text)?;
                sd.write(types::SD_PATH, list.to_csv().as_bytes()).and_then(|_| sd.mark_changed(types::SD_PATH))?;
                // The chart of a type that is not in the list any more goes back to ×1.
                let mut chart = sd.read(CHART_PATH).and_then(|b| chart::Chart::from_bytes(&b).ok()).unwrap_or_else(chart::Chart::original);
                let before = chart.clone();
                for removed in self.list.custom.iter().filter(|c| list.find(c.id).is_none()) {
                    chart.clear_type(removed.id);
                }
                if chart != before {
                    sd.write(CHART_PATH, &chart.to_bytes()).and_then(|_| sd.mark_changed(CHART_PATH))?;
                }
                Ok(1)
            }
            Part::Chart => {
                // The types of the SD card (the file that was just imported, when it is ticked) tell which types exist.
                let list = sd.read(types::SD_PATH).and_then(|b| String::from_utf8(b).ok()).and_then(|t| types::TypeList::from_csv(&t).ok()).unwrap_or_default();
                let base = sd.read(CHART_PATH).and_then(|b| chart::Chart::from_bytes(&b).ok()).unwrap_or_else(chart::Chart::original);
                let next = base.with_csv(text, &list.ids())?;
                if next == base {
                    return Ok(0);
                }
                sd.write(CHART_PATH, &next.to_bytes()).and_then(|_| sd.mark_changed(CHART_PATH))?;
                Ok(1)
            }
            Part::Names => {
                let rows = texts::parse(text)?;
                let romfs = |language: usize, file: usize| self.texts.romfs(language, file);
                texts::apply(&rows, &texts::Library { sd: Some(sd), romfs: &romfs }, sd)
            }
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use sango_core::Dump;

    /// With the dump of the game: a reset reaches the parts that are asked, and an undo gives the files back.
    #[test]
    fn the_resets_reach_the_parts_and_can_be_undone() {
        let Ok(root) = std::env::var("SANGO_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        let folder = std::env::temp_dir().join(format!("sango_type_tools_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open(folder.to_str().unwrap()).unwrap();
        let session = Session { dump: Some(Dump::open(&root).unwrap()), sd: Some(SdCard::open(folder.to_str().unwrap()).unwrap()), ..Session::default() };
        let mut page = Type::default();
        page.open(&dump);
        let mut changed = chart::Chart::original();
        changed.set(9, 11, chart::HALF);
        sd.write(CHART_PATH, &changed.to_bytes()).unwrap();
        sd.write(types::SD_PATH, b"id,name,colour_type\n19,Cosmic,15\n").unwrap();
        sd.write("type/icon/19.bclim", b"x").unwrap();

        page.run_reset(&session, &[Part::Chart]);
        assert!(sd.read(CHART_PATH).is_none());
        assert!(sd.read(types::SD_PATH).is_some(), "the types are another part");
        page.run_reset(&session, &[Part::Types]);
        assert!(sd.read(types::SD_PATH).is_none() && sd.read("type/icon/19.bclim").is_none());
        page.undo(&session);
        assert!(sd.read(types::SD_PATH).is_some() && sd.read("type/icon/19.bclim").is_some());
        page.undo(&session);
        assert_eq!(chart::Chart::from_bytes(&sd.read(CHART_PATH).unwrap()).unwrap(), changed);
        assert!(page.tools.history.is_empty());
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// With the dump: the icons go out and come back without a change; another picture changes one icon, and an undo takes it back.
    #[test]
    fn the_icons_go_out_and_come_back() {
        let Ok(root) = std::env::var("SANGO_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        let outer = std::env::temp_dir().join(format!("sango_type_all_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&outer);
        std::fs::create_dir_all(outer.join("sd")).unwrap();
        std::fs::create_dir_all(outer.join("out")).unwrap();
        let sd = SdCard::open(outer.join("sd").to_str().unwrap()).unwrap();
        let session = Session { dump: Some(Dump::open(&root).unwrap()), sd: Some(SdCard::open(outer.join("sd").to_str().unwrap()).unwrap()), ..Session::default() };
        let mut page = Type::default();
        page.open(&dump);
        page.tools.csv_parts = [false; 3];
        page.export_all(&session, &outer.join("out"));
        let icons = outer.join("out").join(ICON_FOLDER);
        assert!(icons.join("type_0_en.png").is_file() && icons.join("type_17_fr.png").is_file(), "{:?}", page.status);
        page.import_all(&session, &outer.join("out"));
        assert!(page.status.as_ref().is_some_and(|(ok, message)| *ok && message.starts_with("Nothing changed")), "{:?}", page.status);
        image::RgbaImage::from_pixel(50, 20, image::Rgba([255, 0, 0, 255])).save(icons.join("type_9_en.png")).unwrap();
        page.import_all(&session, &outer.join("out"));
        assert!(sd.read("type/icon/9.bclim").is_some(), "{:?}", page.status);
        page.undo(&session);
        assert!(sd.read("type/icon/9.bclim").is_none());
        let _ = std::fs::remove_dir_all(&outer);
    }

    /// The window "Export all" takes the keys: Space changes its check boxes, and Ctrl and an arrow go from one to the next.
    #[test]
    fn the_keys_choose_what_goes_out() {
        let mut page = Type::default();
        page.tools.export_open = true;
        page.tools.focus_window = true;
        let session = Session::default();
        let ctx = egui::Context::default();
        let frame = |page: &mut Type, key: Option<(egui::Key, egui::Modifiers)>| {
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
        assert_eq!(page.tools.csv_parts, [false, true, true], "the first box has the keys");
        // Down to the box of the icons.
        for _ in 0..3 {
            frame(&mut page, Some((egui::Key::ArrowDown, egui::Modifiers::CTRL)));
        }
        frame(&mut page, Some((egui::Key::Space, egui::Modifiers::NONE)));
        assert!(!page.tools.icons && page.tools.export_open);
    }
}
