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

//! The Script page: the scripts of the game, as assembly that can be changed and built again.
//!
//! The game runs compiled scripts (the Pawn language). The page opens a script file of the game, shows its code as assembly (every jump has a
//! name, so the user can add and remove instructions), checks the text, builds the file again and writes it on the SD card (`script/<kind>/<n>.bin`,
//! compressed as in the archive). The plugin reads that file instead of the file of the game. The page also lists the scripts that the file holds, the
//! native functions that it calls, and the whole list of the native functions with what each one does and what it takes.
//!
//! The scripts of the maps are in the files of the maps (see [`crate::zone`]).
//!
//! In the Pawn text, a click on a name then the key N renames it everywhere (see [`crate::symbols`]). Ctrl+F searches the code.

use crate::amx::{self, Amx};
use crate::highlight::{self, Mode};
use crate::symbols::{self, Renames};
use crate::zone::{self, Part};
use crate::{assembly, decompile, files, natives};
use gen6_core::{Dump, Garc, SdCard};
use gen6_ui::picker::{picker, Group};
use gen6_ui::theme::color;
use gen6_ui::{egui, widget, Module, Session};
use std::collections::HashMap;

/// The kinds of script files: the archive, the folder of the SD card and the name. The two last kinds are in the files of the maps.
const KINDS: [(usize, &str, &str); 5] = [(29, "field", "Field scripts"), (7, "ai", "Trainer battle AI"), (89, "amie", "Pokémon-Amie"), (zone::ARCHIVE, "map", "Map scripts"), (zone::ARCHIVE, "map_entry", "Map entry scripts")];

/// The part of the file of a map that a kind is, None for a kind that has its own files.
fn map_part(kind: usize) -> Option<Part> {
    match kind {
        3 => Some(Part::Map),
        4 => Some(Part::Entry),
        _ => None,
    }
}

/// The tabs of the page.
const TABS: [&str; 3] = ["Code", "Native functions", "Create a script"];

/// The place of the tab that makes scripts from blocks.
const CREATE_TAB: usize = 2;

/// The search in the code (Ctrl+F).
#[derive(Default)]
struct Find {
    query: String,
    /// The side that is searched: the assembly, or the Pawn text.
    assembly: bool,
    /// The place that is shown, among the places that were found.
    at: usize,
    /// True when the field of the search takes the keys at the next frame.
    focus: bool,
    /// True when the views must go to the place at this frame.
    jump: bool,
}

/// The window that renames a name of the Pawn text (the key N).
struct Renaming {
    key: (String, String),
    text: String,
    error: Option<String>,
    focus: bool,
}

/// The color behind the places of the search and of the chosen word.
const FOUND: egui::Color32 = egui::Color32::from_rgba_premultiplied(90, 70, 0, 90);
/// The color behind the place of the search that is shown.
const FOUND_NOW: egui::Color32 = egui::Color32::from_rgba_premultiplied(130, 70, 0, 130);

/// The rectangle of some characters of a row of a text. `origin` is where the text is drawn.
fn text_rect(row: &egui::epaint::text::Row, origin: egui::Vec2, from: usize, length: usize) -> egui::Rect {
    egui::Rect::from_min_max(egui::pos2(row.x_offset(from), row.rect.top()), egui::pos2(row.x_offset(from + length), row.rect.bottom())).translate(origin)
}

/// A script file that the user can open.
struct Item {
    kind: usize,
    index: usize,
    label: String,
    group: &'static str,
}

/// The page.
pub struct ScriptPage {
    /// Undo and redo of the text of the open script.
    history: gen6_ui::history::History<String>,
    /// The window of the button Reset.
    reset_open: bool,
    root: Option<std::path::PathBuf>,
    /// The SD card that the list of the maps was made with: it holds the maps that the studio made.
    card: Option<std::path::PathBuf>,
    error: Option<String>,
    garcs: Vec<Option<Garc>>,
    items: Vec<Item>,
    chosen: usize,
    tab: usize,
    /// The text of the open script, and the text as it was loaded or saved.
    text: String,
    baseline: String,
    /// The script read from the text the last time that it was checked.
    built: Option<Amx>,
    status: Option<(bool, String)>,
    search: String,
    names: HashMap<u32, String>,
    /// The lines of the Pawn-like text with the address of each one, the address of each line of the assembly, and the text of the assembly
    /// that they were made from.
    pawn: Vec<(String, Option<usize>)>,
    assembly_lines: Vec<Option<usize>>,
    pawn_from: String,
    pawn_error: Option<String>,
    /// The address of the instruction that the user chose (a click in the assembly or in the Pawn text): the two sides show it.
    selected: Option<usize>,
    /// The numbers of the scripts of the text, with the address of each one.
    scripts: Vec<(u16, usize)>,
    /// What starts each script of the open map, by its number.
    starters: HashMap<u16, Vec<String>>,
    /// The script that the user chose in the list.
    script: Option<u16>,
    /// The Pawn text with the names that are made up: `pawn` has the names of the user.
    plain: Vec<String>,
    /// The names of the user for the open script, and the folder of their files.
    renames: Renames,
    names_folder: Option<std::path::PathBuf>,
    /// The word that was clicked in the Pawn text, with its line.
    word: Option<(usize, String)>,
    renaming: Option<Renaming>,
    find: Option<Find>,
    /// The side that must scroll to the choice at the next frame.
    scroll_pawn: bool,
    scroll_assembly: bool,
    /// The line of the cursor of the assembly at the last frame: a new line is a new choice.
    cursor_line: Option<usize>,
    /// True when the last frame showed a line of the choice in the Pawn text.
    #[cfg(test)]
    pawn_visible: bool,
    /// The tab "Create a script".
    creator: crate::create::Creator,
}

impl Default for ScriptPage {
    fn default() -> Self {
        ScriptPage { history: Default::default(), reset_open: false, root: None, card: None, error: None, garcs: Vec::new(), items: Vec::new(), chosen: 0, tab: 0, text: String::new(), baseline: String::new(), built: None, status: None, search: String::new(), names: HashMap::new(), pawn: Vec::new(), assembly_lines: Vec::new(), pawn_from: String::new(), pawn_error: None, selected: None, scripts: Vec::new(), starters: HashMap::new(), script: None, plain: Vec::new(), renames: Renames::new(), names_folder: gen6_core::setting::own_folder().map(|folder| folder.join("script_names")), word: None, renaming: None, find: None, scroll_pawn: false, scroll_assembly: false, cursor_line: None, creator: Default::default(), #[cfg(test)] pawn_visible: false }
    }
}

fn path(kind: usize, index: usize) -> String {
    format!("script/{}/{index}.bin", KINDS[kind].1)
}

/// True for the bytes of a script.
pub(crate) fn is_script(bytes: &[u8]) -> bool {
    bytes.len() > 8 && u16::from_le_bytes([bytes[4], bytes[5]]) == amx::MAGIC
}

/// The script of a file. The files of the game are not compressed; the older versions of the studio wrote compressed files on
/// the SD card. A script can start with the byte of a compressed file, so the script is looked for first.
fn plain(bytes: Vec<u8>) -> Option<Vec<u8>> {
    if is_script(&bytes) || !gen6_core::lz::is_compressed(&bytes) {
        Some(bytes)
    } else {
        gen6_core::lz::decompress(&bytes).ok()
    }
}

/// The name that a group of native functions has in the page.
fn group_name(group: &str) -> &str {
    match group {
        "Common" => "General",
        "Init" => "Data, flags and time",
        "ProgField" => "Secret Bases and Berries",
        "BattleInst" => "Battle facilities",
        "Fashion" => "Fashion",
        "Gimmick" => "Map devices",
        "Interactive" => "Interactive characters",
        "AI" => "Characters moved by the AI",
        "Pokecen" => "Pokémon Center",
        "Prog" => "Engine",
        "Item" => "Items",
        other => other,
    }
}

/// The name of a native with its parameters: `WordSetNumber(buffer, number, digits, display)`.
fn signature(native: &natives::Native) -> String {
    if !native.known {
        return format!("{}(...)", native.alias);
    }
    format!("{}({})", native.alias, native.params.iter().map(|p| p.name).collect::<Vec<_>>().join(", "))
}

/// A list of values: the number, the name of the enumerator of the plugin and what it means.
fn values_list(ui: &mut egui::Ui, what: &str, list: &natives::ValueList, id: (&str, &str)) {
    let title = if list.enums.is_empty() { format!("      {what} ({})", list.items.len()) } else { format!("      {what} ({}, {})", list.items.len(), list.enums) };
    egui::CollapsingHeader::new(egui::RichText::new(title).size(13.0).color(color::muted())).id_salt(id).show(ui, |ui| {
        for (value, name, text) in list.items {
            let line = if name.is_empty() { format!("{value} — {text}") } else { format!("{value} — {name} — {text}") };
            ui.label(egui::RichText::new(line).monospace().size(12.5));
        }
    });
}

/// A native: its name with the parameters, what it does, and what each parameter takes.
fn native_card(ui: &mut egui::Ui, native: &natives::Native, calls: Option<usize>) {
    ui.label(egui::RichText::new(signature(native)).monospace().strong());
    if native.alias != native.name {
        ui.label(widget::hint(&format!("Name in the game: {}", native.name)));
    }
    ui.label(widget::hint(if native.help.is_empty() { "No description yet." } else { native.help }));
    let games_note = match crate::games::games(native.name) {
        crate::games::Games::OmegaRubyAlphaSapphire => Some("Only in Omega Ruby and Alpha Sapphire: X and Y do not have this function."),
        crate::games::Games::XY => Some("Only in X and Y."),
        crate::games::Games::All => None,
    };
    if let Some(note) = games_note {
        ui.label(widget::hint(note));
    }
    if !native.known {
        ui.label(widget::hint("The parameters of this function are not documented."));
    } else if native.params.is_empty() {
        ui.label(widget::hint("Takes no parameter."));
    }
    for param in native.params {
        let line = if param.help.is_empty() { format!("   {} — {}", param.name, param.kind) } else { format!("   {} — {}. {}", param.name, param.kind, param.help) };
        ui.label(egui::RichText::new(line).size(13.0));
        if let Some(list) = natives::list(param.list) {
            values_list(ui, &format!("values of {}", param.name), list, (native.name, param.name));
        }
    }
    if !native.returns.is_empty() {
        ui.label(egui::RichText::new(format!("   returns — {}", native.returns)).size(13.0));
    }
    if let Some(list) = natives::list(native.returns_list) {
        values_list(ui, "values that it gives", list, (native.name, "@return"));
    }
    if let Some(calls) = calls {
        ui.label(widget::hint(&format!("The scripts of the game call it {calls} time(s).")));
    }
    ui.add_space(6.0);
}

/// What a choice marks in the code: the address of its line of the Pawn-like text, and the first address of the instructions of that
/// line. The instructions that push the parameters of a call come before the call: they are a part of its line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Chosen {
    from: usize,
    line: usize,
}

/// The mark of the instruction at an address: its line is the first one that ends at this address or after it.
fn chosen_range(at: usize, pawn: &[(String, Option<usize>)]) -> Option<Chosen> {
    let mut ends: Vec<usize> = pawn.iter().filter_map(|(_, at)| *at).collect();
    ends.sort_unstable();
    ends.dedup();
    let place = ends.partition_point(|&end| end < at).min(ends.len().checked_sub(1)?);
    let line = ends[place];
    // The first line of a function is only the instruction that starts it.
    let starts_a_function = pawn.iter().any(|(text, end)| *end == Some(line) && !text.starts_with(' ') && text.ends_with('{'));
    let from = if starts_a_function { line } else { place.checked_sub(1).map_or(0, |before| ends[before] + 1) };
    Some(Chosen { from, line })
}

/// The word of a text around a character: letters, digits and underlines.
fn word_at(text: &str, index: usize) -> &str {
    let part = |c: char| c.is_alphanumeric() || c == '_';
    let Some((byte, _)) = text.char_indices().nth(index).filter(|(_, c)| part(*c)) else { return "" };
    let from = text[..byte].rfind(|c| !part(c)).map_or(0, |at| at + text[at..].chars().next().map_or(1, char::len_utf8));
    let to = text[byte..].find(|c| !part(c)).map_or(text.len(), |at| byte + at);
    &text[from..to]
}

/// When the pointer is over the name of a function of the game, shows what the function does. `at` is the place of the pointer in the
/// picture of the text.
fn function_help(response: &egui::Response, galley: &egui::Galley, at: egui::Pos2, text: &str) {
    let Some(row) = galley.rows.iter().find(|row| row.rect.y_range().contains(at.y)) else { return };
    if at.x > row.rect.right() {
        return;
    }
    let cursor = galley.cursor_from_pos(at.to_vec2());
    let Some(native) = natives::find(word_at(text, cursor.ccursor.index)) else { return };
    response.clone().on_hover_ui_at_pointer(|ui| {
        ui.set_max_width(460.0);
        native_card(ui, native, None);
    });
}

impl ScriptPage {
    fn open(&mut self, dump: &Dump, sd: Option<&SdCard>) {
        self.error = None;
        self.garcs = KINDS.iter().map(|(archive, _, _)| Garc::open(&dump.archive(*archive)).ok()).collect();
        self.names = natives::display_names();
        self.items.clear();
        // The field scripts, in the order of their numbers.
        for file in files::FILES {
            let label = if file.help.is_empty() { format!("Scripts {} to {}", file.first, file.last) } else { format!("{} (scripts {} to {})", file.help, file.first, file.last) };
            self.items.push(Item { kind: 0, index: file.index, label, group: KINDS[0].2 });
        }
        for (kind, (_, _, group)) in KINDS.iter().enumerate().skip(1) {
            let Some(garc) = self.garcs[kind].as_ref() else { continue };
            if let Some(part) = map_part(kind) {
                // The maps of the game (the last files of the archive are not maps: two, or one in X and Y), then those of the studio.
                let others = if gen6_core::game::Game::current().is_x_y() { 1 } else { 2 };
                let made = sd.map_or_else(Vec::new, |sd| gen6_overworld::names::made_maps(&sd.overworld_folder().join("zone")));
                for map in (0..garc.file_count().saturating_sub(others)).chain(made) {
                    if zone::script(garc, sd, map, part).is_some() {
                        self.items.push(Item { kind, index: map, label: gen6_overworld::names::map_label(map), group });
                    }
                }
                continue;
            }
            for index in 0..garc.file_count() {
                if garc.first_file(index).and_then(|b| plain(b.to_vec())).is_some_and(|b| is_script(&b)) {
                    self.items.push(Item { kind, index, label: gen6_ui::picker::numbered(index + 1, garc.file_count(), group), group });
                }
            }
        }
        self.chosen = 0;
        self.history.clear();
        self.text.clear();
        self.built = None;
    }

    /// Reads the open script: the SD card first, then the game.
    fn load(&mut self, sd: Option<&SdCard>) {
        let Some(item) = self.items.get(self.chosen) else { return };
        let (kind, index) = (item.kind, item.index);
        let bytes = match map_part(kind) {
            Some(part) => self.garcs[kind].as_ref().and_then(|g| zone::script(g, sd, index, part)),
            None => sd.and_then(|sd| sd.read(&path(kind, index))).or_else(|| self.garcs[kind].as_ref().and_then(|g| g.first_file(index)).map(<[u8]>::to_vec)).and_then(plain),
        };
        self.starters = match (map_part(kind), self.garcs[kind].as_ref()) {
            (Some(Part::Map), Some(garc)) => zone::starters(garc, sd, index),
            _ => HashMap::new(),
        };
        (self.script, self.selected, self.word, self.renaming) = (None, None, None, None);
        self.renames = self.names_file().map_or_else(Renames::new, |file| symbols::load(&file));
        self.pawn_from.clear();
        let names = &self.names;
        match bytes.map(|b| Amx::parse(&b)) {
            // The assembly has the names of the Pawn-like text: the functions and the variables.
            Some(Ok(amx)) => match assembly::to_text_named(&amx, &|h| names.get(&h).cloned(), crate::decompile::names(&amx, &|h| names.get(&h).cloned()).ok().as_ref()) {
                Ok(text) => {
                    self.baseline = text.clone();
                    self.text = text;
                    self.built = Some(amx);
                    self.status = None;
                }
                Err(message) => self.fail(message),
            },
            Some(Err(message)) => self.fail(message),
            None => self.fail("This script is not in the archive.".to_string()),
        }
    }

    /// The file of the names of the user for the open script.
    fn names_file(&self) -> Option<std::path::PathBuf> {
        let item = self.items.get(self.chosen)?;
        Some(self.names_folder.as_ref()?.join(format!("{}_{}.csv", KINDS[item.kind].1, item.index)))
    }

    fn fail(&mut self, message: String) {
        self.text.clear();
        self.baseline.clear();
        self.built = None;
        self.status = Some((false, message));
    }

    fn dirty(&self) -> bool {
        self.text != self.baseline
    }

    /// Reads the text: tells if it is right, and keeps the script for the lists.
    fn check(&mut self) -> Option<Amx> {
        match assembly::from_text(&self.text) {
            Ok(amx) => {
                self.status = Some((true, format!("The text is right: {} cells of code, {} cells of data, {} natives.", amx.code.len(), amx.data.len(), amx.natives.len())));
                self.built = Some(amx.clone());
                Some(amx)
            }
            Err(message) => {
                self.status = Some((false, message));
                None
            }
        }
    }

    fn save(&mut self, sd: &SdCard) {
        let Some(item) = self.items.get(self.chosen) else { return };
        let (kind, index) = (item.kind, item.index);
        let Some(amx) = self.check() else { return };
        let bytes = amx.to_bytes();
        // The files of the game are not compressed, and the plugin gives the file of the card to the game as it is.
        let written = match (map_part(kind), self.garcs[kind].as_ref()) {
            (Some(part), Some(garc)) => zone::save(garc, sd, index, part, &bytes).map(|_| ()),
            _ => sd.write(&path(kind, index), &bytes).map(|_| ()),
        };
        match written {
            Ok(()) => {
                self.baseline = self.text.clone();
                self.status = Some((true, format!("Saved ({} bytes).", bytes.len())));
            }
            Err(message) => self.status = Some((false, message)),
        }
    }

    fn reset(&mut self, sd: &SdCard) {
        let Some(item) = self.items.get(self.chosen) else { return };
        let removed = match (map_part(item.kind), self.garcs[item.kind].as_ref()) {
            (Some(part), Some(garc)) => zone::reset(garc, sd, item.index, part),
            _ => sd.remove(&path(item.kind, item.index)).map(|_| ()),
        };
        match removed {
            Ok(()) => {
                self.load(Some(sd));
                self.status = Some((true, "The script of the game is back.".to_string()));
            }
            Err(message) => self.status = Some((false, message)),
        }
    }

    /// Writes the assembly of the open script in a text file that the user chooses.
    fn export_text(&mut self) {
        let name = self.items.get(self.chosen).map_or("script".to_string(), |i| format!("script_{}_{}", KINDS[i.kind].1, i.index));
        let Some(path) = gen6_ui::dialog::FileDialog::new().set_title("Export the assembly").set_file_name(format!("{name}.txt")).add_filter("Text", &["txt"]).save_file() else { return };
        self.status = Some(match std::fs::write(&path, &self.text) {
            Ok(()) => (true, format!("Exported to {}.", path.display())),
            Err(e) => (false, format!("{}: {e}", path.display())),
        });
    }

    /// Reads a text file of assembly in place of the text of the open script. Save builds it.
    fn import_text(&mut self) {
        let Some(path) = gen6_ui::dialog::FileDialog::new().set_title("Import an assembly").add_filter("Text", &["txt"]).pick_file() else { return };
        self.status = Some(match std::fs::read_to_string(&path) {
            Ok(text) => {
                self.text = text;
                (true, "Imported. Check it, then save.".to_string())
            }
            Err(e) => (false, format!("{}: {e}", path.display())),
        });
    }

    fn tool_bar(&mut self, ui: &mut egui::Ui, session: &Session) {
        let dirty = self.dirty();
        // The scripts of a map that the studio made are only on the SD card: there is nothing to reset them to.
        let made = self.items.get(self.chosen).is_some_and(|i| map_part(i.kind).is_some() && self.garcs[i.kind].as_ref().is_some_and(|g| i.index >= g.file_count()));
        let from_card = made || self.items.get(self.chosen).is_some_and(|i| {
            session.sd.as_ref().is_some_and(|sd| match (map_part(i.kind), self.garcs[i.kind].as_ref()) {
                (Some(part), Some(garc)) => zone::changed(garc, sd, i.index, part),
                _ => sd.read(&path(i.kind, i.index)).is_some(),
            })
        });
        widget::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let shown = self.items.get(self.chosen).map_or("(none)".to_string(), |i| i.label.clone());
                let mut value = self.chosen as u16;
                let changed = picker(ui, "script_file", &shown, 420.0, &mut value, None, || {
                    let mut groups: Vec<Group> = Vec::new();
                    for (place, item) in self.items.iter().enumerate() {
                        match groups.iter_mut().find(|g| g.title == item.group) {
                            Some(group) => group.entries.push((place as u16, item.label.clone())),
                            None => groups.push(Group { title: item.group.to_string(), entries: vec![(place as u16, item.label.clone())] }),
                        }
                    }
                    groups
                });
                if changed && (value as usize) < self.items.len() {
                    self.chosen = value as usize;
                    self.load(session.sd.as_ref());
                }
                let has_card = session.sd.is_some();
                let clicks = widget::action_bar(ui, widget::ActionBar { export: Some(true), import: Some(true), reset: Some(has_card && from_card && !made), ..Default::default() });
                self.history.buttons(ui, !self.text.is_empty());
                if widget::button(ui, "Check") {
                    self.check();
                }
                if clicks.export {
                    self.export_text();
                }
                if clicks.import {
                    self.import_text();
                }
                self.reset_open |= clicks.reset;
                if dirty {
                    widget::badge(ui, "Not saved", color::amber());
                } else if from_card {
                    widget::badge(ui, "From the SD card", color::TEAL);
                } else {
                    widget::badge(ui, "From the romfs", color::GREEN);
                }
            });
            if let Some(item) = self.items.get(self.chosen) {
                match map_part(item.kind) {
                    Some(Part::Map) => drop(ui.label(widget::hint("The scripts that the characters, the signs and the squares of this map start."))),
                    Some(Part::Entry) => drop(ui.label(widget::hint("The script that runs each time the player enters this map."))),
                    None => {}
                }
                if item.kind == 0 {
                    if let Some(file) = files::FILES.iter().find(|f| f.index == item.index) {
                        ui.label(widget::hint(&format!("Holds the scripts {} to {}. {}", file.first, file.last, file.help)));
                    }
                }
            }
            if session.sd.is_none() {
                ui.label(egui::RichText::new("The SD card is not chosen: you can read the scripts, but nothing can be saved.").color(color::amber()));
            }
            if let Some((good, message)) = &self.status {
                ui.label(egui::RichText::new(message).color(if *good { color::GREEN } else { color::ROSE }));
            }
        });
        let what = self.items.get(self.chosen).map_or(String::new(), |i| format!("The script file {}", i.label));
        if widget::reset_window(ui.ctx(), &mut self.reset_open, &what, &mut []) {
            if let Some(sd) = session.sd.as_ref() {
                self.reset(sd);
            }
        }
    }

    /// Makes the Pawn-like text and the addresses of the lines again when the assembly changed.
    fn refresh_pawn(&mut self) {
        if self.pawn_from == self.text {
            return;
        }
        self.pawn_from = self.text.clone();
        let names = &self.names;
        // The assembly of the text, as it is now (the text may have a mistake).
        match assembly::from_text_with_lines(&self.text).and_then(|(amx, lines)| decompile::to_pawn_lines(&amx, &|h| names.get(&h).cloned()).map(|pawn| (amx, pawn, lines))) {
            Ok((amx, pawn, lines)) => {
                self.scripts = decompile::scripts(&amx);
                self.plain = pawn.iter().map(|line| line.0.clone()).collect();
                self.pawn = symbols::renamed(&self.plain, &self.renames).into_iter().zip(pawn).map(|(text, line)| (text, line.1)).collect();
                self.assembly_lines = lines;
                self.pawn_error = None;
            }
            Err(message) => {
                self.scripts.clear();
                self.pawn.clear();
                self.plain.clear();
                self.assembly_lines.clear();
                self.pawn_error = Some(message);
            }
        }
    }

    /// The part of the code that the choice covers.
    fn selected_range(&self) -> Option<Chosen> {
        chosen_range(self.selected?, &self.pawn)
    }

    /// The list of the scripts of the file: a choice shows the code of the script on both sides.
    fn script_list(&mut self, ui: &mut egui::Ui) {
        if self.scripts.is_empty() {
            return;
        }
        let label = |number: u16| match self.starters.get(&number) {
            Some(by) => gen6_ui::picker::numbered(number, self.scripts.iter().map(|s| s.0).max().unwrap_or(0) as usize, &format!("Script: {}", by.join("; "))),
            None => gen6_ui::picker::numbered(number, self.scripts.iter().map(|s| s.0).max().unwrap_or(0) as usize, "Script"),
        };
        ui.horizontal(|ui| {
            ui.label(widget::hint("Script")).on_hover_text("The game starts a script by its number: the characters, the signs and the squares of a map have the number of theirs.");
            let shown = self.script.map_or_else(|| format!("Go to a script ({})", self.scripts.len()), label);
            let mut value = self.script.unwrap_or(self.scripts[0].0);
            let chosen = picker(ui, "script_number", &shown, 560.0, &mut value, None, || vec![Group { title: String::new(), entries: self.scripts.iter().map(|&(number, _)| (number, label(number))).collect() }]);
            if chosen {
                if let Some(&(number, at)) = self.scripts.iter().find(|s| s.0 == value) {
                    self.script = Some(number);
                    self.selected = Some(at);
                    (self.scroll_pawn, self.scroll_assembly) = (true, true);
                }
            }
        });
    }

    /// Ctrl+F opens the search, Escape closes it, and N renames the word that was clicked.
    fn code_keys(&mut self, ui: &mut egui::Ui) {
        let in_assembly = ui.memory(|m| m.has_focus(egui::Id::new("script_assembly_editor")));
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F)) {
            let word = self.word.as_ref().map(|w| w.1.clone());
            let find = self.find.get_or_insert_with(Find::default);
            find.query = word.unwrap_or_else(|| find.query.clone());
            (find.assembly, find.focus, find.jump) = (in_assembly, true, true);
        }
        if self.renaming.is_none() && self.find.is_some() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.find = None;
        }
        // N is a letter: it renames only while no text takes the keys.
        if self.renaming.is_none() && !ui.ctx().wants_keyboard_input() && self.word.is_some() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::N)) {
            // The letter must not go in the field of the window.
            ui.input_mut(|i| i.events.retain(|event| !matches!(event, egui::Event::Text(_))));
            let (row, word) = self.word.clone().unwrap_or_default();
            match symbols::key_of(&self.plain, &self.renames, row, &word) {
                Some(key) => self.renaming = Some(Renaming { key, text: word, error: None, focus: true }),
                None => self.status = Some((false, format!("{word} cannot be renamed: it is a function of the game, or not a name."))),
            }
        }
    }

    /// The window of a new name. Enter takes it, Escape closes the window.
    fn rename_window(&mut self, ctx: &egui::Context) {
        let Some(mut renaming) = self.renaming.take() else { return };
        let (mut apply, mut close) = (false, false);
        egui::Window::new("Rename").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO).show(ctx, |ui| {
            let what = if renaming.key.0.is_empty() { "In the whole file".to_string() } else { format!("In the function {}", renaming.key.0) };
            ui.label(widget::hint(&format!("{what}. An empty name gives {} back.", renaming.key.1)));
            let field = ui.add(egui::TextEdit::singleline(&mut renaming.text).desired_width(320.0).font(egui::TextStyle::Monospace));
            if renaming.focus {
                renaming.focus = false;
                field.request_focus();
            }
            apply = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if let Some(message) = &renaming.error {
                ui.label(egui::RichText::new(message).color(color::ROSE));
            }
            ui.horizontal(|ui| {
                apply |= widget::button(ui, "Rename");
                close = widget::button(ui, "Cancel");
            });
        });
        close |= ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        if apply {
            match symbols::rename(&self.plain, &mut self.renames, &renaming.key, &renaming.text) {
                Ok(()) => {
                    if let Some(Err(message)) = self.names_file().map(|file| symbols::save(&file, &self.renames)) {
                        self.status = Some((false, message));
                    }
                    let new = self.renames.get(&renaming.key).unwrap_or(&renaming.key.1).clone();
                    if let Some(word) = self.word.as_mut() {
                        word.1 = new;
                    }
                    // The Pawn text is made again, with the new name.
                    self.pawn_from.clear();
                    close = true;
                }
                Err(message) => (renaming.error, renaming.focus) = (Some(message), true),
            }
        }
        if !close {
            self.renaming = Some(renaming);
        }
        ctx.request_repaint();
    }

    /// The bar of the search, and the places that it finds (line, first character).
    fn find_bar(&mut self, ui: &mut egui::Ui) -> Vec<(usize, usize)> {
        let Some(mut find) = self.find.take() else { return Vec::new() };
        let places = |find: &Find, page: &Self| {
            if find.assembly {
                symbols::search(page.text.split('\n'), &find.query)
            } else {
                symbols::search(page.pawn.iter().map(|line| line.0.as_str()), &find.query)
            }
        };
        let (mut step, mut close) = (0isize, false);
        ui.horizontal(|ui| {
            ui.label(widget::hint("🔍"));
            let field = ui.add(egui::TextEdit::singleline(&mut find.query).id(egui::Id::new("script_find")).hint_text("Search the code").desired_width(300.0));
            if find.focus {
                find.focus = false;
                field.request_focus();
                // The word that is there is selected: a new one takes its place.
                let mut state = egui::text_edit::TextEditState::load(ui.ctx(), field.id).unwrap_or_default();
                state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(find.query.chars().count()))));
                state.store(ui.ctx(), field.id);
            }
            if field.changed() {
                (find.at, find.jump) = (0, true);
            }
            if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                step = if ui.input(|i| i.modifiers.shift) { -1 } else { 1 };
                field.request_focus();
            }
            let count = places(&find, self).len();
            ui.label(widget::hint(&if count == 0 { "Nothing found".to_string() } else { format!("{} of {count}", find.at.min(count - 1) + 1) }));
            if widget::button(ui, "Previous") {
                step = -1;
            }
            if widget::button(ui, "Next") {
                step = 1;
            }
            for (assembly, name) in [(false, "Pawn"), (true, "Assembly")] {
                if ui.selectable_label(find.assembly == assembly, name).clicked() {
                    (find.assembly, find.at, find.jump) = (assembly, 0, true);
                }
            }
            close = widget::button(ui, "Close");
        });
        let found = places(&find, self);
        if step != 0 && !found.is_empty() {
            find.at = (find.at.min(found.len() - 1) as isize + step).rem_euclid(found.len() as isize) as usize;
            find.jump = true;
        }
        if !close {
            self.find = Some(find);
        }
        found
    }

    /// The Code tab: the assembly on the left (it can be changed) and the Pawn-like text on the right (to read). A click on a line of one side
    /// chooses its instruction: the other side shows it, and both mark it.
    fn code_tab(&mut self, ui: &mut egui::Ui) {
        self.refresh_pawn();
        self.code_keys(ui);
        self.rename_window(ui.ctx());
        self.refresh_pawn();
        self.script_list(ui);
        let found = self.find_bar(ui);
        // The search: its side, the place that is shown, its length, and whether the view goes there.
        let (in_assembly, now, length, jump) = self.find.as_mut().map_or((false, None, 0, false), |find| {
            let jump = std::mem::take(&mut find.jump);
            (find.assembly, found.get(find.at).copied(), find.query.chars().count(), jump)
        });
        let range = self.selected_range();
        let mark = ui.visuals().selection.bg_fill.gamma_multiply(0.45);
        ui.columns(2, |columns| {
            // The assembly.
            let ui = &mut columns[0];
            ui.label(widget::hint("Assembly")).on_hover_text("Assembly: one instruction on each line. \"name:\" is an address that the jumps use; \".native Name\" adds a native, \"sysreq.c Name\" calls it.");
            egui::ScrollArea::both().id_salt("script_text").auto_shrink([false, false]).show(ui, |ui| {
                let dark = ui.visuals().dark_mode;
                let plain = ui.visuals().text_color();
                let font = egui::TextStyle::Monospace.resolve(ui.style());
                // No wrap: each line of the text is one row of the picture, so the rows of the choice are found by their number.
                let mut layouter = |ui: &egui::Ui, text: &str, _wrap_width: f32| {
                    let mut job = highlight::job(text, Mode::Assembly, dark, plain, &font);
                    job.wrap.max_width = f32::INFINITY;
                    ui.fonts(|f| f.layout_job(job))
                };
                let editor_id = egui::Id::new("script_assembly_editor");
                let output = egui::TextEdit::multiline(&mut self.text).id(editor_id).font(egui::TextStyle::Monospace).code_editor().layouter(&mut layouter).desired_width(f32::INFINITY).desired_rows(40).lock_focus(true).show(ui);
                if let Some(at) = output.response.hover_pos() {
                    function_help(&output.response, &output.galley, at - output.galley_pos.to_vec2(), &self.text);
                }
                // The line of the cursor: a new line chooses its instruction.
                if let Some(cursor) = output.cursor_range {
                    let line = cursor.primary.pcursor.paragraph;
                    if self.cursor_line != Some(line) && output.response.has_focus() {
                        self.cursor_line = Some(line);
                        if let Some(at) = self.assembly_lines.get(..=line.min(self.assembly_lines.len().saturating_sub(1))).and_then(|lines| lines.iter().rev().find_map(|a| *a)) {
                            self.selected = Some(at);
                            self.scroll_pawn = true;
                            // The other side was drawn with the old choice: draw it again now.
                            ui.ctx().request_repaint();
                        }
                    }
                }
                if in_assembly {
                    for &(row, column) in &found {
                        let Some(galley_row) = output.galley.rows.get(row) else { continue };
                        let rect = text_rect(galley_row, output.galley_pos.to_vec2(), column, length);
                        let shown = now == Some((row, column));
                        ui.painter().rect_filled(rect, 2.0, if shown { FOUND_NOW } else { FOUND });
                        if shown && jump {
                            let line = egui::Rect::from_x_y_ranges(ui.clip_rect().x_range(), rect.y_range());
                            ui.scroll_to_rect(line, Some(egui::Align::Center));
                        }
                    }
                }
                // The lines of the choice: a color behind them.
                if let Some(chosen) = range {
                    let mut target = None;
                    for (row, at) in self.assembly_lines.iter().enumerate() {
                        let Some(at) = at else { continue };
                        if *at < chosen.from || *at > chosen.line {
                            continue;
                        }
                        if let Some(galley_row) = output.galley.rows.get(row) {
                            let rect = galley_row.rect.translate(output.galley_pos.to_vec2());
                            let rect = egui::Rect::from_min_max(egui::pos2(output.response.rect.left(), rect.top()), egui::pos2(output.response.rect.right(), rect.bottom()));
                            ui.painter().rect_filled(rect, 2.0, mark);
                            target.get_or_insert(rect);
                        }
                    }
                    if self.scroll_assembly {
                        if let Some(rect) = target {
                            // Only up and down: the line is as wide as the text, and the view must stay at the left.
                            let rect = egui::Rect::from_x_y_ranges(ui.clip_rect().x_range(), rect.y_range());
                            ui.scroll_to_rect(rect, Some(egui::Align::Center));
                        }
                        self.scroll_assembly = false;
                    }
                }
            });

            // The Pawn-like text.
            let ui = &mut columns[1];
            if let Some(message) = &self.pawn_error {
                ui.label(egui::RichText::new(format!("The assembly has a mistake, so the Pawn text cannot be made: {message}")).color(color::ROSE));
                return;
            }
            ui.label(widget::hint("Pawn (read only): click a name, then N renames it")).on_hover_text("A function takes its new name in the whole file, a variable in its function. The names are kept on this computer and change nothing in the script.");
            // The choice can come from the click of this frame in the assembly: the one of the start of the frame is old.
            let range = self.selected_range();
            let height = ui.text_style_height(&egui::TextStyle::Monospace);
            let dark = ui.visuals().dark_mode;
            let plain = ui.visuals().text_color();
            let font = egui::TextStyle::Monospace.resolve(ui.style());
            let mut area = egui::ScrollArea::both().id_salt("script_pawn").auto_shrink([false, false]);
            if self.scroll_pawn {
                self.scroll_pawn = false;
                if let Some(chosen) = range {
                    if let Some(row) = self.pawn.iter().position(|(_, at)| *at == Some(chosen.line)) {
                        // The line goes in the middle of the view. The rows have a space between them.
                        let step = height + ui.spacing().item_spacing.y;
                        area = area.vertical_scroll_offset((row as f32 * step - (ui.available_height() - step) / 2.0).max(0.0));
                    }
                }
            }
            if let Some((row, _)) = now.filter(|_| jump && !in_assembly) {
                let step = height + ui.spacing().item_spacing.y;
                area = area.vertical_scroll_offset((row as f32 * step - (ui.available_height() - step) / 2.0).max(0.0));
            }
            // The chosen word is marked where it is: in the whole file for a function, else in its function.
            let marked = self.word.as_ref().and_then(|(row, word)| {
                let key = symbols::key_of(&self.plain, &self.renames, *row, word)?;
                Some((key.0, word.clone()))
            });
            let scopes = symbols::scopes(&self.plain);
            let mut picked = None;
            let mut clicked = None;
            #[cfg(test)]
            {
                self.pawn_visible = false;
            }
            area.show_rows(ui, height, self.pawn.len(), |ui, rows| {
                for row in rows {
                    let (line, at) = &self.pawn[row];
                    let chosen = range.is_some_and(|chosen| *at == Some(chosen.line));
                    let galley = pawn_line(ui, line, dark, plain, &font);
                    let response = ui.add(egui::Label::new(galley.clone()).sense(egui::Sense::click()));
                    if let Some(at) = response.hover_pos() {
                        function_help(&response, &galley, at - response.rect.min.to_vec2(), line);
                    }
                    if chosen {
                        let rect = egui::Rect::from_min_max(egui::pos2(ui.min_rect().left(), response.rect.top()), egui::pos2(ui.max_rect().right(), response.rect.bottom()));
                        ui.painter().rect_filled(rect, 2.0, mark);
                        #[cfg(test)]
                        {
                            self.pawn_visible |= ui.clip_rect().y_range().contains(response.rect.center().y);
                        }
                    }
                    if let Some(galley_row) = galley.rows.first() {
                        let origin = response.rect.min.to_vec2();
                        if let Some((function, word)) = &marked {
                            if function.is_empty() || scopes.get(row) == Some(function) {
                                for column in symbols::word_places(line, word) {
                                    ui.painter().rect_filled(text_rect(galley_row, origin, column, word.len()), 2.0, FOUND);
                                }
                            }
                        }
                        if !in_assembly {
                            for &(_, column) in found.iter().filter(|place| place.0 == row) {
                                ui.painter().rect_filled(text_rect(galley_row, origin, column, length), 2.0, if now == Some((row, column)) { FOUND_NOW } else { FOUND });
                            }
                        }
                    }
                    if response.clicked() {
                        if let Some(at) = response.interact_pointer_pos() {
                            let index = galley.cursor_from_pos(at - response.rect.min).ccursor.index;
                            let word = word_at(line, index);
                            picked = Some((!word.is_empty()).then(|| (row, word.to_string())));
                        }
                        // A line without instruction (a brace) chooses the line above it that has one.
                        clicked = self.pawn[..=row].iter().rev().find_map(|(_, a)| *a);
                    }
                }
            });
            if let Some(word) = picked {
                self.word = word;
                ui.ctx().request_repaint();
            }
            if let Some(at) = clicked {
                self.selected = Some(at);
                self.scroll_assembly = true;
                ui.ctx().request_repaint();
                // The cursor of the assembly goes to the first line of the instruction.
                if let Some(line) = self.assembly_lines.iter().position(|a| *a == Some(at)) {
                    let place: usize = self.text.lines().take(line).map(|l| l.chars().count() + 1).sum();
                    let id = egui::Id::new("script_assembly_editor");
                    let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
                    state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(place))));
                    state.store(ui.ctx(), id);
                    self.cursor_line = Some(line);
                }
            }
        });
    }

    fn api_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(widget::hint("🔍"));
            ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Search a function or what it does…").desired_width(320.0));
        });
        let needle = gen6_ui::picker::simple(&self.search);
        ui.add_space(4.0);
        egui::ScrollArea::vertical().id_salt("script_api").auto_shrink([false, false]).show(ui, |ui| {
            let mut groups: Vec<&str> = Vec::new();
            for native in natives::NATIVES {
                if !groups.contains(&native.group) {
                    groups.push(native.group);
                }
            }
            for group in groups {
                let shown: Vec<&natives::Native> = natives::NATIVES.iter().filter(|n| n.group == group && (needle.is_empty() || gen6_ui::picker::simple(&format!("{} {}", n.alias.replace('_', " "), n.name)).contains(&needle) || gen6_ui::picker::simple(n.help).contains(&needle))).collect();
                if shown.is_empty() {
                    continue;
                }
                egui::CollapsingHeader::new(format!("{} ({})", group_name(group), shown.len())).id_salt(("script_group", group)).default_open(!needle.is_empty()).show(ui, |ui| {
                    for native in shown {
                        native_card(ui, native, None);
                    }
                });
            }
        });
    }
}

impl Module for ScriptPage {
    fn save_changes(&mut self, _ctx: &egui::Context, session: &mut Session) {
        if let Some(sd) = session.sd.as_ref() {
            if self.dirty() {
                self.save(sd);
            }
            self.creator.save_changes(sd);
        }
    }

    fn unsaved(&self) -> bool {
        self.dirty() || self.creator.unsaved()
    }

    fn title(&self) -> &str {
        "Script"
    }

    fn icon(&self) -> &str {
        "📜"
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        ui.add_space(8.0);
        ui.heading("Script");
        ui.add_space(8.0);
        let Some(dump) = session.dump.as_ref() else {
            widget::missing_card(ui, session.missing().unwrap_or("Choose the dump of the game on the Home page."));
            return;
        };
        let root = dump.root().to_path_buf();
        let card = session.sd.as_ref().map(|sd| sd.overworld_folder());
        if self.root.as_deref() != Some(root.as_path()) || self.card != card {
            (self.root, self.card) = (Some(root), card);
            self.open(dump, session.sd.as_ref());
        }
        if let Some(message) = &self.error {
            ui.label(egui::RichText::new(message).color(color::ROSE));
            return;
        }
        if self.text.is_empty() && self.status.is_none() {
            self.load(session.sd.as_ref());
        }
        if self.tab != CREATE_TAB {
            self.tool_bar(ui, session);
            ui.add_space(8.0);
        }
        widget::tabs(ui, "script", &TABS, &mut self.tab);
        ui.add_space(6.0);
        if self.tab == CREATE_TAB {
            self.creator.ui(ui, session.sd.as_ref());
            return;
        }
        match self.tab {
            0 => self.code_tab(ui),
            _ => self.api_tab(ui),
        }
        // Ctrl+Z, Ctrl+Y and the buttons on the text (the editor keeps the keys while it has them).
        self.history.track(ui, self.chosen as u64, &mut self.text);
    }
}

/// One line of the Pawn-like text, laid out here: a label of a column that fills its width would remove the spaces at the start of the line.
fn pawn_line(ui: &egui::Ui, line: &str, dark: bool, plain: egui::Color32, font: &egui::FontId) -> std::sync::Arc<egui::Galley> {
    let mut job = highlight::job(line, Mode::Pawn, dark, plain, font);
    job.wrap.max_width = f32::INFINITY;
    ui.fonts(|f| f.layout_job(job))
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn a_line_covers_the_instructions_that_push_its_parameters() {
        let line = |text: &str, at: usize| (text.to_string(), Some(at));
        let pawn = [line("main() {", 8), line("    One(1, 2);", 40), line("    two = 3;", 60), ("}".to_string(), None), line("other() {", 80), line("    return;", 96)];
        // A push of the call, and the call itself.
        assert_eq!(chosen_range(16, &pawn), Some(Chosen { from: 9, line: 40 }));
        assert_eq!(chosen_range(40, &pawn), Some(Chosen { from: 9, line: 40 }));
        assert_eq!(chosen_range(44, &pawn), Some(Chosen { from: 41, line: 60 }));
        // The start of a function is alone, and what comes after the last line belongs to it.
        assert_eq!(chosen_range(80, &pawn), Some(Chosen { from: 80, line: 80 }));
        assert_eq!(chosen_range(200, &pawn), Some(Chosen { from: 81, line: 96 }));
        assert_eq!(chosen_range(0, &[]), None);
    }

    #[test]
    fn the_word_under_the_pointer_is_found() {
        let text = "    sysreq.c Show_message, 8";
        assert_eq!(word_at(text, 13), "Show_message");
        assert_eq!(word_at(text, 24), "Show_message");
        assert_eq!(word_at(text, 25), "");
        assert_eq!(word_at("é abc", 3), "abc");
        assert_eq!(word_at("abc", 9), "");
    }

    /// With the dump: a script file opens, a line is added to its text, the file is built and saved, read back, and reset.
    #[test]
    fn the_lines_of_the_pawn_text_keep_their_indentation() {
        let ctx = egui::Context::default();
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.columns(2, |columns| {
                    let ui = &mut columns[1];
                    let font = egui::TextStyle::Monospace.resolve(ui.style());
                    for line in ["a;", "        b;"] {
                        let galley = pawn_line(ui, line, true, egui::Color32::WHITE, &font);
                        ui.add(egui::Label::new(galley).sense(egui::Sense::click()));
                    }
                });
            });
        });
        // Where the first letter of each line is on the screen.
        let places: Vec<f32> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(shape) => shape.galley.rows[0].glyphs.iter().find(|g| !g.chr.is_whitespace()).map(|g| shape.pos.x + g.pos.x),
                _ => None,
            })
            .collect();
        assert_eq!(places.len(), 2);
        assert!(places[1] - places[0] > 20.0, "{places:?}");
    }

    #[test]
    fn a_line_of_the_assembly_shows_its_pawn_line() {
        let mut page = ScriptPage::default();
        // A long script: the end of its text is far from the start.
        page.text = format!(".code\n    proc\n{}    zero.pri\n    retn\n", "    zero.pri\n    stor.pri 0\n".repeat(300));
        page.refresh_pawn();
        assert!(page.pawn_error.is_none(), "{:?}", page.pawn_error);
        let rows = page.pawn.len();
        assert!(rows > 200, "{rows}");
        let ctx = egui::Context::default();
        let frame = |page: &mut ScriptPage| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 600.0))), ..Default::default() };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| page.code_tab(ui));
            });
        };
        frame(&mut page);
        let editor = egui::Id::new("script_assembly_editor");
        // The cursor goes down in the assembly, then up again: the Pawn text follows at once.
        for part in [2, 3, 1] {
            let row = rows * part / 4;
            let at = page.pawn[..=row].iter().rev().find_map(|(_, at)| *at).unwrap();
            let line = page.assembly_lines.iter().position(|a| *a == Some(at)).unwrap();
            let place: usize = page.text.lines().take(line).map(|l| l.chars().count() + 1).sum();
            let mut state = egui::text_edit::TextEditState::load(&ctx, editor).unwrap_or_default();
            state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(place))));
            state.store(&ctx, editor);
            ctx.memory_mut(|memory| memory.request_focus(editor));
            for _ in 0..3 {
                frame(&mut page);
            }
            assert_eq!(page.cursor_line, Some(line));
            assert!(page.pawn_visible, "the Pawn line of the line {line} of the assembly is not in the view");
        }
    }

    #[test]
    fn a_script_is_changed_built_saved_and_reset() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let folder = std::env::temp_dir().join(format!("gen6_script_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open_with(&folder.to_string_lossy(), Some(folder.join("work"))).unwrap();
        let mut session = Session { dump: Some(Dump::open(&root).unwrap()), sd: Some(sd), focus_page: true, ..Session::default() };
        let mut page = ScriptPage::default();
        let ctx = egui::Context::default();
        for _ in 0..3 {
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, &mut session));
            });
        }
        assert!(page.text.contains(".code"), "a script is open");
        assert!(!page.dirty());
        // A new instruction at the start of the first function: the file is longer.
        let original = page.built.as_ref().unwrap().to_bytes().len();
        let at = page.text.find("    proc").expect("a function starts with proc");
        page.text.insert_str(at, "    nop\n");
        assert!(page.dirty());
        // Ctrl+Z and Ctrl+Y on the change.
        for (input, undone) in [(Default::default(), false), (gen6_ui::history::test_keys(egui::Key::Z), true), (gen6_ui::history::test_keys(egui::Key::Y), false)] {
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, &mut session));
            });
            assert_eq!(!page.dirty(), undone);
        }
        // The same on the scripts made of blocks.
        page.tab = CREATE_TAB;
        let frame = |page: &mut ScriptPage, session: &mut Session, input: egui::RawInput| {
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, session));
            });
        };
        frame(&mut page, &mut session, Default::default());
        assert!(!page.creator.unsaved());
        page.creator.rename(0, "A test");
        frame(&mut page, &mut session, Default::default());
        assert!(page.creator.unsaved());
        frame(&mut page, &mut session, gen6_ui::history::test_keys(egui::Key::Z));
        assert!(!page.creator.unsaved());
        page.tab = 0;
        page.save(session.sd.as_ref().unwrap());
        assert!(!page.dirty(), "{:?}", page.status);
        let index = page.items[page.chosen].index;
        let saved = session.sd.as_ref().unwrap().read(&path(0, index)).expect("the file is on the SD card");
        // The file of the card is a script that is not compressed, as the one of the game.
        assert!(is_script(&saved) && saved.len() > original);
        assert!(session.sd.as_ref().unwrap().read("script/field/index.bin").is_some(), "the list of the files is written");
        page.reset(session.sd.as_ref().unwrap());
        assert!(!page.dirty());
        assert_eq!(page.built.as_ref().unwrap().to_bytes().len(), original);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
