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

//! The Story Text page: the texts that the characters, the signs and the scripts show, in the eight languages of the game.
//!
//! The game has one archive of story texts for each language (the archives 79 to 86, see `gen6_core::text::story_archive`). Each file
//! of the archive holds the texts of one map: the setting `script_text_file` of the map names it. Some files belong to no map: they are
//! shared by several scripts. A file has the same lines in all the languages.
//!
//! A file that the page changed is on the SD card: `story_text/<language>/<file>.bin`, with the layout of the romfs. The plugin reads it when
//! the game asks for the text. A line is written in the plain form of `gen6_core::text`: the letters, `[page]` for a new page, and
//! `[tag ...]` for the names and numbers that the game fills in.

use gen6_core::csv_text;
use gen6_core::text::{self, TextFile, LANGUAGES};
use gen6_core::{Dump, Garc, SdCard};
use gen6_ui::picker::{picker, Group};
use gen6_ui::theme::color;
use gen6_ui::{egui, game_text, widget, Module, Session};
use gen6_zone::data::{Store, PLACE_NAME, SCRIPT_TEXT};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

/// A file of the archive of the story texts, with the maps that use it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub file: usize,
    /// The maps that use the file, from the lowest number.
    pub zones: Vec<usize>,
    /// The number of lines.
    pub lines: usize,
    /// The words of the menu.
    pub label: String,
}

/// The files of the archive that have lines, with the maps that use them. `names` is the name of each place of the game, by the number of
/// the map.
pub fn entries(archive: &Garc, zones: &BTreeMap<usize, usize>, names: &HashMap<usize, String>) -> Vec<Entry> {
    let mut by_file: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (&zone, &file) in zones {
        by_file.entry(file).or_default().push(zone);
    }
    let mut found = Vec::new();
    let max = archive.file_count();
    for file in 0..archive.file_count().saturating_sub(1) {
        let lines = archive.first_file(file).and_then(|bytes| TextFile::from_bytes(bytes).ok()).map_or(0, |file| file.len());
        if lines == 0 {
            continue;
        }
        let maps = by_file.get(&file).cloned().unwrap_or_default();
        let label = match maps.first() {
            Some(zone) => {
                let place = names.get(zone).filter(|name| !name.is_empty()).cloned().unwrap_or_else(|| "Map".to_string());
                let more = if maps.len() > 1 { format!(" and {} more", maps.len() - 1) } else { String::new() };
                gen6_ui::picker::numbered(file, max, &format!("{place} - map {zone}{more} ({lines} lines)"))
            }
            None => gen6_ui::picker::numbered(file, max, &format!("Shared texts ({lines} lines)")),
        };
        found.push(Entry { file, zones: maps, lines, label });
    }
    found
}

/// The plain form of a file for a CSV: a line `number,text` for each line.
pub fn csv_of(file: &TextFile) -> String {
    let mut out = String::from("line,text\n");
    for line in 0..file.len() {
        out.push_str(&format!("{line},{}\n", csv_text::quote(&file.text(line).unwrap_or_default())));
    }
    out
}

/// Reads a CSV of `number,text` into a file: the lines that the CSV names change, the others stay. A header line is skipped. Returns the
/// number of lines that changed.
pub fn apply_csv(file: &mut TextFile, text: &str) -> Result<usize, String> {
    let mut changed = 0;
    for (at, fields) in csv_text::records(text)? {
        let Some(number) = fields.first().and_then(|word| word.trim().parse::<usize>().ok()) else { continue };
        let Some(new) = fields.get(1) else { return Err(format!("Line {at}: the text is missing.")) };
        if number >= file.len() {
            return Err(format!("Line {at}: the file has no line {number}."));
        }
        if file.text(number).as_ref() != Some(new) {
            file.set_text(number, new).map_err(|message| format!("Line {at}: {message}"))?;
            changed += 1;
        }
    }
    Ok(changed)
}

/// The height of the row of a text that has this number of lines, before the page measured it.
fn estimated_height(rows: usize) -> f32 {
    24.0 + 16.0 * rows.clamp(1, 8) as f32
}

/// The Story Text page.
pub struct StoryPage {
    archives: Vec<Option<Garc>>,
    entries: Vec<Entry>,
    opened_for: Option<PathBuf>,
    /// The file that is open: a number of the archive.
    selected: u16,
    /// The map that the pages of the maps share, and the map of the open file that was chosen: several maps can use one file.
    shared_map: widget::SharedMap,
    map: Option<usize>,
    language: usize,
    /// The files that were read, with the changes. The key is the language and the file.
    files: HashMap<(usize, usize), TextFile>,
    /// The files as the SD card or the game has them.
    saved: HashMap<(usize, usize), TextFile>,
    from_card: HashSet<(usize, usize)>,
    /// The text of the boxes that were touched, and what is wrong in them. They are for `buffers_of`.
    buffers: HashMap<usize, String>,
    errors: HashMap<usize, String>,
    buffers_of: Option<(usize, usize)>,
    /// The height of the rows that were drawn, for the open file.
    heights: HashMap<usize, f32>,
    filter: String,
    history: gen6_ui::history::History<TextFile>,
    status: Option<(bool, String)>,
}

impl Default for StoryPage {
    fn default() -> Self {
        StoryPage {
            archives: Vec::new(),
            entries: Vec::new(),
            opened_for: None,
            selected: 0,
            shared_map: Default::default(),
            map: None,
            language: gen6_ui::language::preferred(),
            files: HashMap::new(),
            saved: HashMap::new(),
            from_card: HashSet::new(),
            buffers: HashMap::new(),
            errors: HashMap::new(),
            buffers_of: None,
            heights: HashMap::new(),
            filter: String::new(),
            history: Default::default(),
            status: None,
        }
    }
}

impl StoryPage {
    /// The map of the open file. A file of shared texts has none.
    fn shown_map(&self) -> Option<usize> {
        let entry = self.entries.iter().find(|entry| entry.file == self.selected as usize)?;
        self.map.filter(|map| entry.zones.contains(map)).or_else(|| entry.zones.first().copied())
    }

    /// Reads the list of files and the names of the maps.
    fn open(&mut self, dump: &Dump, sd: &SdCard) {
        self.archives = (0..LANGUAGES.len()).map(|language| Garc::open(&dump.archive(text::story_archive(language))).ok()).collect();
        self.files.clear();
        self.saved.clear();
        self.from_card.clear();
        self.buffers.clear();
        self.errors.clear();
        self.history.clear();
        let mut zones = BTreeMap::new();
        let mut names = HashMap::new();
        if let Ok(store) = Store::open(dump) {
            let name_files = store.name_files(Some(sd));
            for zone in 0..store.zone_count() {
                if let Ok((settings, _)) = store.settings(Some(sd), zone) {
                    zones.insert(zone, settings.get(SCRIPT_TEXT) as usize);
                    names.insert(zone, gen6_zone::data::name_of(&name_files, 2, settings.get(PLACE_NAME) as usize).unwrap_or_default());
                }
            }
        }
        self.entries = match self.archives.get(2).and_then(Option::as_ref) {
            Some(english) => entries(english, &zones, &names),
            None => Vec::new(),
        };
        if !self.entries.iter().any(|entry| entry.file == self.selected as usize) {
            self.selected = self.entries.first().map_or(0, |entry| entry.file as u16);
        }
    }

    /// The file of the game for a language.
    fn romfs(&self, language: usize, file: usize) -> Option<TextFile> {
        self.archives.get(language)?.as_ref()?.first_file(file).and_then(|bytes| TextFile::from_bytes(bytes).ok())
    }

    /// Reads a file if it is not read yet: the SD card first, then the game.
    fn load(&mut self, sd: &SdCard, language: usize, file: usize) {
        if self.files.contains_key(&(language, file)) {
            return;
        }
        let on_card = sd.read(&text::story_sd_path(language, file)).and_then(|bytes| TextFile::from_bytes(&bytes).ok());
        let from_card = on_card.is_some();
        if let Some(found) = on_card.or_else(|| self.romfs(language, file)) {
            if from_card {
                self.from_card.insert((language, file));
            }
            self.saved.insert((language, file), found.clone());
            self.files.insert((language, file), found);
        }
    }

    fn changed_keys(&self) -> Vec<(usize, usize)> {
        let mut found: Vec<(usize, usize)> = self.files.iter().filter(|(key, file)| self.saved.get(*key) != Some(*file)).map(|(key, _)| *key).collect();
        found.sort_unstable();
        found
    }

    /// Writes the files that changed. A file that is the one of the game removes its file of the SD card.
    fn save(&mut self, sd: &SdCard) {
        let mut failed = None;
        for key in self.changed_keys() {
            let path = text::story_sd_path(key.0, key.1);
            let file = self.files[&key].clone();
            let result = if self.romfs(key.0, key.1).as_ref() == Some(&file) {
                sd.remove(&path).map(|_| ()).and_then(|()| sd.mark_changed(&path)).map(|()| self.from_card.remove(&key))
            } else {
                sd.write(&path, &file.to_bytes()).and_then(|_| sd.mark_changed(&path)).map(|()| self.from_card.insert(key))
            };
            match result {
                Ok(_) => {
                    self.saved.insert(key, file);
                }
                Err(message) => failed = Some(message),
            }
        }
        self.status = Some(match failed {
            None => (true, "Saved. The game reads a text when it shows it.".to_string()),
            Some(message) => (false, message),
        });
    }

    fn forget_buffers(&mut self) {
        self.buffers.clear();
        self.errors.clear();
        self.heights.clear();
    }

    fn export(&mut self, key: (usize, usize)) {
        let Some(file) = self.files.get(&key) else { return };
        let name = format!("story_{}_{}.csv", LANGUAGES[key.0].folder, key.1);
        if let Some(path) = gen6_ui::dialog::FileDialog::new().set_file_name(name).add_filter("CSV", &["csv"]).save_file() {
            self.status = Some(match std::fs::write(&path, csv_of(file)) {
                Ok(()) => (true, format!("Saved {}.", path.display())),
                Err(error) => (false, error.to_string()),
            });
        }
    }

    fn import(&mut self, key: (usize, usize)) {
        let Some(path) = gen6_ui::dialog::FileDialog::new().add_filter("CSV", &["csv"]).pick_file() else { return };
        let result = std::fs::read_to_string(&path).map_err(|error| error.to_string()).and_then(|text| match self.files.get_mut(&key) {
            Some(file) => {
                let mut copy = file.clone();
                let changed = apply_csv(&mut copy, &text)?;
                *file = copy;
                Ok(changed)
            }
            None => Err("The file is not open.".to_string()),
        });
        self.forget_buffers();
        self.status = Some(match result {
            Ok(changed) => (true, format!("Read {changed} changed lines.")),
            Err(message) => (false, message),
        });
    }

    fn bar(&mut self, ui: &mut egui::Ui, key: (usize, usize)) {
        widget::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let different = match (self.files.get(&key), self.romfs(key.0, key.1)) {
                    (Some(now), Some(game)) => *now != game,
                    _ => false,
                };
                let any = !self.changed_keys().is_empty();
                let clicks = widget::action_bar(ui, widget::ActionBar { export: Some(true), import: Some(true), reset: Some(different), ..Default::default() });
                self.history.buttons(ui, true);
                if clicks.reset {
                    if let Some(game) = self.romfs(key.0, key.1) {
                        self.files.insert(key, game);
                        self.forget_buffers();
                        self.status = Some((true, "The texts of the game are back.".to_string()));
                    }
                }
                if clicks.export {
                    self.export(key);
                }
                if clicks.import {
                    self.import(key);
                }
                if any {
                    widget::badge(ui, "Not saved", color::amber());
                } else if self.from_card.contains(&key) {
                    widget::badge(ui, "From the SD card", color::TEAL);
                } else {
                    widget::badge(ui, "Texts of the game", color::GREEN);
                }
                if let Some((ok, message)) = &self.status {
                    ui.label(egui::RichText::new(message).color(if *ok { color::GREEN } else { color::ROSE }));
                }
            });
        });
    }

    fn picker_card(&mut self, ui: &mut egui::Ui) {
        widget::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(widget::title("Texts of"));
                let shown = self.entries.iter().find(|entry| entry.file == self.selected as usize).map_or("-".to_string(), |entry| entry.label.clone());
                let entries = &self.entries;
                picker(ui, "story_file", &shown, 460.0, &mut self.selected, None, || {
                    let maps: Vec<(u16, String)> = entries.iter().filter(|entry| !entry.zones.is_empty()).map(|entry| (entry.file as u16, entry.label.clone())).collect();
                    let shared: Vec<(u16, String)> = entries.iter().filter(|entry| entry.zones.is_empty()).map(|entry| (entry.file as u16, entry.label.clone())).collect();
                    vec![Group { title: "Maps".to_string(), entries: maps }, Group { title: "Shared texts".to_string(), entries: shared }]
                });
                widget::help(ui, "Choose the texts of a map. A file can be used by several maps. The shared texts belong to no map.");
                ui.label("Language");
                gen6_ui::language::menu(ui, "story_language", &mut self.language, None);
                ui.label("Search");
                ui.add(egui::TextEdit::singleline(&mut self.filter).desired_width(180.0));
            });
        });
    }

    /// The lines of the open file, one box each. Only the rows that show are drawn.
    fn lines(&mut self, ui: &mut egui::Ui, file: &mut TextFile) {
        let wanted = self.filter.trim().to_lowercase();
        let shown: Vec<usize> = (0..file.len()).filter(|&line| wanted.is_empty() || file.text(line).is_some_and(|text| text.to_lowercase().contains(&wanted))).collect();
        ui.label(widget::hint(&format!("{} of {} lines", shown.len(), file.len())));
        let width = (ui.available_width() - 70.0).max(200.0);
        egui::ScrollArea::vertical().id_salt("story_scroll").auto_shrink([false, false]).show_viewport(ui, |ui, view| {
            let mut y = 0.0;
            for &line in &shown {
                let rows = self.buffers.get(&line).map_or_else(|| file.text(line).unwrap_or_default(), Clone::clone).matches('\n').count() + 1;
                let height = self.heights.get(&line).copied().unwrap_or_else(|| estimated_height(rows));
                if y + height < view.min.y - 300.0 || y > view.max.y + 300.0 {
                    ui.allocate_exact_size(egui::vec2(1.0, height), egui::Sense::hover());
                } else {
                    let top = ui.cursor().min.y;
                    self.line_row(ui, file, line, rows, width);
                    self.heights.insert(line, ui.cursor().min.y - top);
                }
                y += height;
            }
        });
    }

    fn line_row(&mut self, ui: &mut egui::Ui, file: &mut TextFile, line: usize, rows: usize, width: f32) {
        ui.horizontal_top(|ui| {
            ui.add_sized([34.0, 20.0], egui::Label::new(widget::hint(&line.to_string())));
            ui.vertical(|ui| {
                let mut text = self.buffers.get(&line).cloned().or_else(|| file.text(line)).unwrap_or_default();
                let response = if rows <= 1 { game_text::edit_line(ui, ("story_line", line), &mut text, width) } else { game_text::edit(ui, ("story_line", line), &mut text, rows.min(8), width) };
                if response.changed() {
                    match file.set_text(line, &text) {
                        Ok(()) => {
                            self.errors.remove(&line);
                        }
                        Err(message) => {
                            self.errors.insert(line, message);
                        }
                    }
                    self.buffers.insert(line, text);
                }
                if let Some(message) = self.errors.get(&line) {
                    ui.label(egui::RichText::new(message).color(color::ROSE));
                }
            });
        });
    }
}

impl Module for StoryPage {
    fn title(&self) -> &str {
        "Story Text"
    }

    fn icon(&self) -> &str {
        "💬"
    }

    fn unsaved(&self) -> bool {
        !self.changed_keys().is_empty()
    }

    fn save_changes(&mut self, _ctx: &egui::Context, session: &mut Session) {
        if let Some(sd) = session.sd.clone() {
            self.save(&sd);
        }
    }

    fn discard_changes(&mut self) -> bool {
        self.files = self.saved.clone();
        self.forget_buffers();
        self.history.clear();
        true
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        ui.heading("Story Text");
        let (Some(dump), Some(sd)) = (session.dump.clone(), session.sd.clone()) else {
            widget::missing_card(ui, "Choose the romfs dump and the SD card on the Home page to change the story texts.");
            return;
        };
        if self.opened_for.as_deref() != Some(dump.root()) {
            self.opened_for = Some(dump.root().to_path_buf());
            self.open(&dump, &sd);
        }
        let visible = ui.is_visible();
        if visible {
            if let Some(map) = self.shared_map.follow(ui.ctx(), self.shown_map()) {
                if let Some(entry) = self.entries.iter().find(|entry| entry.zones.contains(&map)) {
                    (self.selected, self.map) = (entry.file as u16, Some(map));
                }
            }
        }
        let key = (self.language, self.selected as usize);
        self.load(&sd, key.0, key.1);
        if self.buffers_of != Some(key) {
            self.buffers_of = Some(key);
            self.forget_buffers();
        }
        self.bar(ui, key);
        ui.add_space(6.0);
        self.picker_card(ui);
        if visible {
            self.shared_map.share(ui.ctx(), self.shown_map());
        }
        // The language or the file may have changed in the card: the page draws the new one in the next frame.
        let key = (self.language, self.selected as usize);
        if self.buffers_of != Some(key) {
            ui.ctx().request_repaint();
            return;
        }
        let Some(mut file) = self.files.get(&key).cloned() else {
            ui.label(widget::hint("The game has no texts for this language in this file."));
            return;
        };
        widget::card(ui, |ui| self.lines(ui, &mut file));
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        key.hash(&mut hasher);
        let before = file.clone();
        if self.history.track(ui, hasher.finish(), &mut file) && file != before {
            self.forget_buffers();
        }
        self.files.insert(key, file);
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// A file of two lines.
    fn file() -> TextFile {
        let mut file = TextFile::with_empty_lines(2);
        file.set_text(0, "Hello").unwrap();
        file
    }

    #[test]
    fn a_file_goes_through_a_csv() {
        let mut file = file();
        file.set_text(1, "Two\nlines, \"quoted\"").unwrap();
        let text = csv_of(&file);
        assert!(text.starts_with("line,text\n0,Hello\n1,\"Two\nlines, \"\"quoted\"\"\"\n"));
        let mut other = TextFile::with_empty_lines(2);
        assert_eq!(apply_csv(&mut other, &text), Ok(2));
        assert_eq!(other.text(1).unwrap(), "Two\nlines, \"quoted\"");
        assert_eq!(apply_csv(&mut other, &text), Ok(0), "the same text changes nothing");
        assert!(apply_csv(&mut other, "5,Nope\n").is_err(), "a line that the file does not have");
    }

    /// With the dump: a page draws, a text is changed and saved, and the file of the SD card is read back.
    #[test]
    fn a_text_is_changed_saved_and_read_back() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let folder = std::env::temp_dir().join(format!("gen6_story_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let mut session = Session { dump: Some(Dump::open(&root).unwrap()), sd: Some(SdCard::open(folder.to_str().unwrap()).unwrap()), ..Session::default() };
        let mut page = StoryPage::default();
        page.selected = 25;
        page.language = 2;
        let ctx = egui::Context::default();
        let frame = |page: &mut StoryPage, session: &mut Session, input: egui::RawInput| {
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, session));
            });
        };
        frame(&mut page, &mut session, egui::RawInput::default());
        // X and Y have fewer files of story texts.
        let least = if gen6_core::game::Game::current().is_x_y() { 300 } else { 400 };
        assert!(page.entries.len() > least, "{} files", page.entries.len());
        // The biggest file draws without trouble, and the keys undo a change.
        let biggest = page.entries.iter().max_by_key(|entry| entry.lines).unwrap().clone();
        println!("biggest file: {} with {} lines", biggest.file, biggest.lines);
        page.selected = biggest.file as u16;
        frame(&mut page, &mut session, egui::RawInput::default());
        frame(&mut page, &mut session, egui::RawInput::default());
        page.selected = 25;
        frame(&mut page, &mut session, egui::RawInput::default());
        frame(&mut page, &mut session, egui::RawInput::default());
        let key = (2, 25);
        assert!(page.files.contains_key(&key));
        let before = page.files[&key].clone();
        page.files.get_mut(&key).unwrap().set_text(1, "Changed").unwrap();
        frame(&mut page, &mut session, egui::RawInput::default());
        frame(&mut page, &mut session, gen6_ui::history::test_keys(egui::Key::Z));
        assert_eq!(page.files[&key], before, "Ctrl+Z gives the text back");
        page.files.get_mut(&key).unwrap().set_text(0, "A new text for the sea.").unwrap();
        assert!(page.unsaved());
        let sd = session.sd.clone().unwrap();
        page.save(&sd);
        assert!(!page.unsaved());
        assert!(sd.read("story_text/en/25.bin").is_some());
        assert!(sd.read("story_text/en/index.bin").is_some(), "the list of the files is written for the plugin");
        let mut again = StoryPage::default();
        again.open(session.dump.as_ref().unwrap(), &sd);
        again.load(&sd, 2, 25);
        assert_eq!(again.files[&key].text(0).unwrap(), "A new text for the sea.");
        // The texts of the game remove the file.
        again.files.insert(key, again.romfs(2, 25).unwrap());
        again.save(&sd);
        assert!(sd.read("story_text/en/25.bin").is_none());
    }

    /// With the dump: the file of a map has lines, and the files are listed with the maps that use them.
    #[test]
    fn the_files_of_the_game_are_listed() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        // The file and its words are the ones of Alpha Sapphire.
        if dump.game().is_x_y() {
            return;
        }
        let english = Garc::open(&dump.archive(text::story_archive(2))).unwrap();
        let mut zones = BTreeMap::new();
        zones.insert(5, 12);
        let mut names = HashMap::new();
        names.insert(5, "Littleroot Town".to_string());
        let list = entries(&english, &zones, &names);
        let littleroot = list.iter().find(|entry| entry.file == 12).unwrap();
        assert_eq!(littleroot.zones, vec![5]);
        assert!(littleroot.label.starts_with("#012 Littleroot Town - map 5"));
        assert!(list.iter().any(|entry| entry.zones.is_empty()), "texts that no map uses");
        assert!(list.iter().all(|entry| entry.lines > 0));
        // The English file 25 says what the sea between Pacifidlog and Slateport has.
        let file = TextFile::from_bytes(english.first_file(25).unwrap()).unwrap();
        assert!(file.text(0).unwrap().contains("Pacifidlog"));
    }
}
