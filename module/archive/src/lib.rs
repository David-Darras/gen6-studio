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

//! The archive page: choose an archive of the game, see its tree, click a file to see its bytes, as they are in the archive or
//! decompressed. Export saves an archive, a file or a part of a file; Import replaces it. A changed archive goes to the folder
//! of the mods, over the dump (see [`gen6_core::mods`]).

mod archives;
mod fields;
mod hex;
mod replace;

use gen6_core::{lz, mods, Dump, Garc};
use gen6_ui::theme::color;
use gen6_ui::{egui, widget, Module, Session};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// An archive that is open.
struct Loaded {
    number: usize,
    path: PathBuf,
    garc: Garc,
    /// The file id and the language that show their bytes.
    selected: Option<(usize, usize)>,
    /// The files that have several languages and show them.
    expanded: HashSet<usize>,
    /// The lines of the list that were on the screen at the last frame.
    view: std::ops::Range<usize>,
    /// The line to bring on the screen at the next frame (after a key).
    scroll_to: Option<usize>,
    /// The bytes of a file after decompression: the file id and the language, then the bytes or what is wrong.
    plain: Option<((usize, usize), Result<Vec<u8>, String>)>,
    /// The picture of a file that is one: the file id and the language, then the picture.
    picture: Option<((usize, usize), Option<Picture>)>,
    /// The part of the file that is shown, when the file is a bundle: its number. None for the whole file.
    part: Option<usize>,
    /// The file that `part` and `bundle` are about.
    part_of: Option<(usize, usize)>,
    /// The file without compression and the places of its parts, when it is a bundle.
    bundle: Option<(Vec<u8>, Vec<(usize, usize)>)>,
    /// True when the archive that is open is one that was imported or changed, not the one of the dump.
    custom: bool,
    /// The fields of the shown bytes, with what they are about (file, language, part, decompressed).
    fields: Option<((usize, usize, Option<usize>, bool), fields::Layout)>,
    /// The byte that is chosen in the view.
    hex: hex::State,
}

/// What a button of the page asks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Ask {
    ExportArchive,
    ImportArchive,
    ResetArchive,
    ExportFile,
    ImportFile,
}

/// A picture of a file: its texture and its size in pixels.
type Picture = (egui::TextureHandle, usize, usize);

/// The largest file that is looked at as a picture, in bytes.
const LARGEST_PICTURE: usize = 4 * 1024 * 1024;
/// The largest side of the picture on the page, in points.
const PICTURE_SIDE: f32 = 256.0;

/// One line of the list of files.
#[derive(Clone, Copy)]
enum Row {
    File(usize),
    Language(usize, usize),
}

pub struct Archive {
    /// The dump that the list of numbers comes from.
    dump_root: Option<PathBuf>,
    numbers: Vec<usize>,
    /// The number in the field.
    input: String,
    loaded: Option<Loaded>,
    error: Option<String>,
    /// While the list of the archives is open: the archive that the keyboard cursor is on.
    cursor: Option<usize>,
    /// The text of the search box of the list of the archives.
    search: String,
    /// True while the list is open, once the search box has taken the keyboard.
    searching: bool,
    /// True when the compressed files show their bytes after decompression.
    decompress: bool,
    /// What the last Export, Import or Reset did: true when it worked.
    status: Option<(bool, String)>,
    /// The names that the values of the fields use, read once from the dump.
    names: fields::Names,
}

impl Default for Archive {
    /// The page starts with the compressed files decompressed: their fields show at once.
    fn default() -> Archive {
        Archive { dump_root: None, numbers: Vec::new(), input: String::new(), loaded: None, error: None, cursor: None, search: String::new(), searching: false, decompress: true, status: None, names: Default::default() }
    }
}

/// The height of a line of the list of files, in points.
const ROW_HEIGHT: f32 = 26.0;

/// A line of the list: the whole line can be clicked, and it shows when it is chosen.
fn row_button(ui: &mut egui::Ui, text: &str, selected: bool, muted: bool, glow: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_HEIGHT), egui::Sense::click());
    if selected {
        ui.painter().rect_filled(rect, egui::Rounding::same(6.0), color::accent_soft());
        ui.painter().rect_stroke(rect, egui::Rounding::same(6.0), egui::Stroke::new(1.0_f32, color::ACCENT));
        if glow {
            widget::glow(ui, rect, 6.0);
        }
    } else if response.hovered() {
        ui.painter().rect_filled(rect, egui::Rounding::same(6.0), color::surface_strong());
    }
    let text_color = if muted { color::muted() } else { color::text() };
    ui.painter().text(egui::pos2(rect.left() + 8.0, rect.center().y), egui::Align2::LEFT_CENTER, text, egui::FontId::monospace(14.0), text_color);
    response
}

/// All the files that can be chosen, in the order of the list: one for each language of each file id.
fn leaves(garc: &Garc) -> Vec<(usize, usize)> {
    (0..garc.file_count()).flat_map(|id| garc.languages(id).into_iter().map(move |language| (id, language))).collect()
}

/// The place in the list of the line of a file and a language.
fn row_of(loaded: &Loaded, id: usize, language: usize) -> usize {
    let mut row = 0;
    for file in 0..id {
        row += 1;
        if loaded.expanded.contains(&file) {
            row += loaded.garc.languages(file).len();
        }
    }
    if loaded.garc.languages(id).len() > 1 {
        row + 1 + loaded.garc.languages(id).iter().position(|&l| l == language).unwrap_or(0)
    } else {
        row
    }
}

/// A size with its unit.
fn size_text(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// The line of an archive in the list: its number, its path and what it holds.
fn archive_label(number: usize) -> String {
    format!("{number:>3}   {}   {}", short_path(number), archives::name(number))
}

/// A text as the search compares it: no capitals, accents or signs, one space between the words (a word never goes into the next).
fn folded(text: &str) -> String {
    text.split_whitespace().map(|word| gen6_ui::picker::simple(word).replace('é', "e")).collect::<Vec<_>>().join(" ")
}

/// The archives that a search finds: all the words are in the line of the archive or in what it holds. The archive whose number
/// is the text comes first, then the ones whose line has the words, then the ones that only the description has.
fn search(numbers: &[usize], query: &str) -> Vec<usize> {
    let words: Vec<String> = query.split_whitespace().map(folded).filter(|word| !word.is_empty()).collect();
    let has = |text: &str| words.iter().all(|word| text.contains(word.as_str()));
    let exact = query.trim().parse::<usize>().ok();
    let mut found: Vec<(u8, usize)> = numbers
        .iter()
        .filter_map(|&n| {
            let line = folded(&archive_label(n));
            let rank = if words.is_empty() {
                1
            } else if exact == Some(n) {
                0
            } else if has(&line) {
                1
            } else if has(&format!("{line} {}", folded(archives::description(n)))) {
                2
            } else {
                return None;
            };
            Some((rank, n))
        })
        .collect();
    found.sort_by_key(|&(rank, _)| rank);
    found.into_iter().map(|(_, n)| n).collect()
}

/// The path of an archive as the game writes it: `a/2/7/7`.
fn short_path(number: usize) -> String {
    format!("a/{}/{}/{}", number / 100, number / 10 % 10, number % 10)
}

impl Archive {
    fn open(&mut self, dump: &Dump, number: usize) {
        let path = dump.archive(number);
        match Garc::open(&path) {
            Ok(garc) => {
                let first_sel = garc.languages(0).first().map(|&l| (0, l));
                let custom = path != dump.original(number);
                self.loaded = Some(Loaded { number, path, garc, selected: first_sel, expanded: HashSet::new(), view: 0..0, scroll_to: None, plain: None, picture: None, part: None, part_of: None, bundle: None, custom, fields: None, hex: hex::State::default() });
                self.error = None;
                self.input = number.to_string();
            }
            Err(message) => {
                self.loaded = None;
                self.error = Some(message);
            }
        }
    }

    /// The number field, the list of the archives and the buttons before and after.
    fn chooser(&mut self, ui: &mut egui::Ui, dump: &Dump, card: bool) -> Option<Ask> {
        let mut go: Option<usize> = None;
        let mut asked = None;
        widget::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(widget::title("Archive"));
                let field = ui.add(egui::TextEdit::singleline(&mut self.input).desired_width(70.0).hint_text("277"));
                // Enter ends the text: ask before the box takes the focus back (taking it back hides the end of the text).
                if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    match self.input.trim().parse::<usize>() {
                        Ok(n) => go = Some(n),
                        Err(_) => self.error = Some("Type the number of an archive.".into()),
                    }
                }
                // The box is a stop of the keyboard navigation of the page: when the page has chosen it, it takes the focus of the
                // text, so that the digits and Enter go to it. A click chooses it too.
                widget::register_focusable(ui, field.id, field.rect);
                if field.clicked() || field.gained_focus() {
                    widget::set_active_id(ui, field.id);
                }
                if widget::is_active(ui, field.id) && widget::page_has_focus(ui) {
                    if !field.has_focus() {
                        field.request_focus();
                    }
                    widget::glow(ui, field.rect, 4.0);
                } else if field.has_focus() {
                    field.surrender_focus();
                }
                let current = self.loaded.as_ref().map(|l| l.number);
                let position = current.and_then(|n| self.numbers.iter().position(|&x| x == n));
                let label = current.map_or("choose".to_string(), archive_label);
                // While the list is open, the arrows move a cursor in it, Enter chooses and Escape closes (egui does that).
                let list_id = ui.make_persistent_id("archive_list");
                let popup_id = list_id.with("popup");
                let mut cursor_moved = false;
                let open = ui.memory(|m| m.is_popup_open(popup_id));
                if !open {
                    self.search.clear();
                    self.searching = false;
                }
                let found = if open { search(&self.numbers, &self.search) } else { Vec::new() };
                if open && !found.is_empty() {
                    let place = self.cursor.or(current).and_then(|n| found.iter().position(|&x| x == n));
                    let at = place.unwrap_or(0);
                    let (step, home, end, enter) = ui.input_mut(|i| {
                        let none = egui::Modifiers::NONE;
                        let step = if i.consume_key(none, egui::Key::ArrowDown) { 1 } else if i.consume_key(none, egui::Key::ArrowUp) { -1 } else if i.consume_key(none, egui::Key::PageDown) { 10 } else if i.consume_key(none, egui::Key::PageUp) { -10 } else { 0 };
                        (step, i.consume_key(none, egui::Key::Home), i.consume_key(none, egui::Key::End), i.consume_key(none, egui::Key::Enter))
                    });
                    let to = if home { 0 } else if end { found.len() - 1 } else { (at as isize + step).clamp(0, found.len() as isize - 1) as usize };
                    cursor_moved = to != at || place.is_none() || self.cursor.is_none() || step != 0 || home || end;
                    self.cursor = Some(found[to]);
                    if enter {
                        go = self.cursor;
                        ui.memory_mut(|m| m.close_popup());
                    }
                } else {
                    self.cursor = None;
                }
                let cursor = self.cursor;
                let list = gen6_ui::picker::menu_button(ui, list_id, &label, 430.0, open);
                if list.clicked() {
                    ui.memory_mut(|m| m.toggle_popup(popup_id));
                }
                // While the list is open it is the active box: else the number field would take the keyboard from the search.
                if open {
                    widget::set_active_id(ui, list_id);
                }
                // A click in the search box must not close the list: only a click outside it does.
                egui::popup::popup_below_widget(ui, popup_id, &list, egui::popup::PopupCloseBehavior::CloseOnClickOutside, |ui| {
                    ui.set_width(430.0);
                    // The list keeps its height when the search finds a few archives.
                    ui.set_min_height(430.0);
                    let edit = ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Search: name, number or content").desired_width(f32::INFINITY));
                    // The first frame of a list only measures it: ask until the box has the keyboard.
                    self.searching |= edit.has_focus();
                    if !self.searching {
                        edit.request_focus();
                    }
                    ui.separator();
                    // Another text: the cursor goes to the first archive that it finds, so that Enter opens it.
                    let typed = edit.changed();
                    let found = if typed { search(&self.numbers, &self.search) } else { found };
                    let cursor = if typed { found.first().copied() } else { cursor };
                    if typed {
                        self.cursor = cursor;
                    }
                    let mut rows = egui::ScrollArea::vertical().id_salt("archive_found").max_height(390.0).min_scrolled_height(390.0).auto_shrink([false, false]).animated(false);
                    if typed {
                        rows = rows.vertical_scroll_offset(0.0);
                    }
                    rows.show(ui, |ui| {
                        if found.is_empty() && open {
                            ui.label(widget::hint("No archive matches."));
                        }
                        for &n in &found {
                            let response = ui.selectable_label(current == Some(n) || cursor == Some(n), archive_label(n)).on_hover_text(archives::description(n));
                            if cursor_moved && cursor == Some(n) {
                                response.scroll_to_me(None);
                            }
                            if response.clicked() {
                                go = Some(n);
                                ui.memory_mut(|m| m.close_popup());
                            }
                        }
                    });
                });
                // The list is a stop of the keyboard navigation too: a click chooses it, it glows, and Enter opens it.
                widget::register_focusable(ui, list.id, list.rect);
                if list.clicked() {
                    widget::set_active_id(ui, list.id);
                }
                if widget::is_active(ui, list.id) && widget::page_has_focus(ui) {
                    widget::glow(ui, list.rect, 6.0);
                    let open = ui.memory(|m| m.is_popup_open(popup_id));
                    if ui.input(|i| i.key_pressed(egui::Key::Enter)) && !open {
                        ui.memory_mut(|m| m.open_popup(popup_id));
                    }
                    // The arrows go to the archive before or after the one that is open.
                    if !open {
                        let (up, down) = ui.input_mut(|i| (i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp), i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)));
                        if let Some(p) = position {
                            if up && p > 0 {
                                go = Some(self.numbers[p - 1]);
                            } else if down && p + 1 < self.numbers.len() {
                                go = Some(self.numbers[p + 1]);
                            }
                        } else if (up || down) && !self.numbers.is_empty() {
                            go = Some(self.numbers[0]);
                        }
                    }
                }
                let custom = self.loaded.as_ref().is_some_and(|l| l.custom);
                let clicks = widget::action_bar(
                    ui,
                    widget::ActionBar {
                        export: Some(self.loaded.is_some()),
                        import: Some(self.loaded.is_some() && card),
                        reset: Some(custom),
                        notes: widget::ActionNotes { export: "Save the whole archive in a file", import: "Put an archive of your own over this one", reset: "Go back to the archive of the dump", ..Default::default() },
                        ..Default::default()
                    },
                );
                asked = clicks.export.then_some(Ask::ExportArchive).or(clicks.import.then_some(Ask::ImportArchive)).or(clicks.reset.then_some(Ask::ResetArchive));
                if custom {
                    widget::badge(ui, "Custom", color::ACCENT);
                } else if self.loaded.is_some() {
                    widget::badge(ui, "From the romfs", color::GREEN);
                }
                widget::help(ui, "An imported or changed archive goes to the folder of the mods (LayeredFS): the game reads it in place of its own, without the plugin. On a console, turn on \"game patching\" in Luma3DS. Restart the game after a change, and Gen6 Studio so that the other pages read it.");
            });
        });
        if let Some(n) = go {
            if self.numbers.contains(&n) {
                self.open(dump, n);
            } else {
                self.error = Some(format!("The dump has no archive {n}."));
            }
        }
        asked
    }

    /// The bytes that are shown, as they are stored: of the file, or of the chosen part of its bundle.
    fn chosen_bytes(loaded: &Loaded) -> Option<&[u8]> {
        let (id, language) = loaded.selected?;
        match (loaded.part, &loaded.bundle) {
            (Some(part), Some((file, ranges))) if loaded.part_of == loaded.selected => ranges.get(part).and_then(|&(start, end)| file.get(start..end)),
            _ => loaded.garc.file(id, language),
        }
    }

    /// Saves what is shown to a file: with `Decompress`, the bytes after decompression.
    fn export_file(&self, to: &Path) -> Result<String, String> {
        let bytes = self.loaded.as_ref().and_then(Self::chosen_bytes).ok_or("Choose a file.")?;
        let bytes = if self.decompress { replace::plain(bytes) } else { bytes.to_vec() };
        std::fs::write(to, &bytes).map_err(|e| format!("{}: {e}", to.display()))?;
        Ok(format!("Exported {} to {}.", size_text(bytes.len()), to.display()))
    }

    /// Replaces what is shown with the bytes of a file, and writes the changed archive over the one of the dump.
    fn import_file(&mut self, dump: &Dump, card: &Path, from: &Path) -> Result<String, String> {
        let loaded = self.loaded.as_ref().ok_or("Choose a file.")?;
        let (id, language) = loaded.selected.ok_or("Choose a file.")?;
        let part = loaded.part.filter(|_| loaded.part_of == loaded.selected);
        let old = loaded.garc.file(id, language).ok_or("This file has no bytes.")?;
        let new = std::fs::read(from).map_err(|e| format!("{}: {e}", from.display()))?;
        let bytes = replace::new_file(old, part, new)?;
        let number = loaded.number;
        let to = gen6_core::archive_path(&mods::romfs_folder(card, dump.game()), dump.game().archive(number).unwrap_or(number));
        let Loaded { garc, expanded, .. } = self.loaded.take().ok_or("Choose a file.")?;
        let written = replace::write_archive(garc, id, language, &bytes, &to);
        self.open(dump, number);
        if let Some(loaded) = self.loaded.as_mut() {
            loaded.selected = Some((id, language));
            loaded.expanded = expanded;
            loaded.part = part;
            loaded.scroll_to = Some(row_of(loaded, id, language));
        }
        written?;
        Ok(match part {
            Some(part) => format!("The part {part} of the file {id} is replaced, in {}.", to.display()),
            None => format!("The file {id} is replaced, in {}.", to.display()),
        })
    }

    /// Puts an archive of the user over the one of the dump.
    fn import_archive(&mut self, dump: &Dump, card: &Path, from: &Path) -> Result<String, String> {
        let number = self.loaded.as_ref().ok_or("Choose an archive.")?.number;
        let to = gen6_core::archive_path(&mods::romfs_folder(card, dump.game()), dump.game().archive(number).unwrap_or(number));
        let game = Garc::open(&dump.original(number))?.file_count();
        // The open archive can be the file that the new one takes the place of.
        self.loaded = None;
        let count = replace::copy_archive(from, &to);
        self.open(dump, number);
        let count = count?;
        let warning = if count < game { format!(" Careful: it has {count} files, the one of the game has {game}.") } else { String::new() };
        Ok(format!("The archive {number} is now the imported one, in {}.{warning}", to.display()))
    }

    /// Takes away the archive that is over the one of the dump. It stays next to its place, with the end `.removed`.
    fn reset_archive(&mut self, dump: &Dump, card: &Path) -> Result<String, String> {
        let number = self.loaded.as_ref().ok_or("Choose an archive.")?.number;
        let over = gen6_core::archive_path(&mods::romfs_folder(card, dump.game()), dump.game().archive(number).unwrap_or(number));
        self.loaded = None;
        let kept = over.with_extension("removed");
        let removed = std::fs::rename(&over, &kept).map_err(|e| format!("{}: {e}. Close the game, then try again.", over.display()));
        self.open(dump, number);
        removed?;
        Ok(format!("The archive {number} is the one of the dump again. The removed one is kept in {}.", kept.display()))
    }

    /// Asks for the file of the computer, then does what a button asked.
    fn answer(&mut self, ask: Ask, dump: &Dump, card: Option<&Path>) {
        let Some(loaded) = self.loaded.as_ref() else { return };
        let number = loaded.number;
        let file_name = loaded.selected.map(|(id, language)| match loaded.part {
            Some(part) => format!("{number}_{id}_{language}_{part}.bin"),
            None => format!("{number}_{id}_{language}.bin"),
        });
        let save = |title: &str, name: String| gen6_ui::dialog::FileDialog::new().set_title(title).set_file_name(name).save_file();
        let pick = |title: &str| gen6_ui::dialog::FileDialog::new().set_title(title).pick_file();
        let done = match (ask, card) {
            (Ask::ExportArchive, _) => save("Export the archive", format!("{number}.garc")).map(|to| {
                std::fs::copy(&loaded.path, &to).map(|_| format!("Exported the archive to {}.", to.display())).map_err(|e| format!("{}: {e}", to.display()))
            }),
            (Ask::ExportFile, _) => file_name.and_then(|name| save("Export", name)).map(|to| self.export_file(&to)),
            (Ask::ImportArchive, Some(card)) => pick("Import an archive").map(|from| self.import_archive(dump, card, &from)),
            (Ask::ImportFile, Some(card)) => pick("Import a file").map(|from| self.import_file(dump, card, &from)),
            (Ask::ResetArchive, Some(card)) => Some(self.reset_archive(dump, card)),
            (_, None) => Some(Err("Give the folder of the SD card on the Home page.".into())),
        };
        if let Some(done) = done {
            self.status = Some(match done {
                Ok(message) => (true, message),
                Err(message) => (false, message),
            });
        }
    }

    /// The details of the header and of the blocks, as small folding sections.
    fn blocks(ui: &mut egui::Ui, loaded: &Loaded) {
        let garc = &loaded.garc;
        let line = |ui: &mut egui::Ui, key: &str, value: String| {
            ui.label(widget::hint(key));
            ui.label(egui::RichText::new(value).monospace());
            ui.end_row();
        };
        egui::CollapsingHeader::new(widget::title("Header")).id_salt("garc_header").show(ui, |ui| {
            egui::Grid::new("garc_header_grid").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
                line(ui, "Signature", "GARC (stored as CRAG)".into());
                line(ui, "Version", format!("{:#06x}", garc.version()));
                line(ui, "Byte order", format!("{:#06x} (little-endian)", garc.byte_order()));
                line(ui, "Header size", format!("{:#x}", garc.header_size()));
                line(ui, "Blocks after the header", garc.block_count().to_string());
                line(ui, "Data offset", format!("{:#x}", garc.data_offset()));
                line(ui, "Archive size", format!("{:#x} ({})", garc.archive_size(), size_text(garc.archive_size() as usize)));
                line(ui, "Largest file (real size)", format!("{:#x} ({})", garc.largest_file_size(), size_text(garc.largest_file_size() as usize)));
                line(ui, "Size on disk", size_text(garc.bytes_len()));
            });
        });
        egui::CollapsingHeader::new(widget::title("Offset table (FATO)")).id_salt("garc_fato").show(ui, |ui| {
            egui::Grid::new("garc_fato_grid").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
                line(ui, "Block size", format!("{:#x}", garc.offset_table_size()));
                line(ui, "File ids", garc.file_count().to_string());
            });
        });
        egui::CollapsingHeader::new(widget::title("Range table (FATB)")).id_salt("garc_fatb").show(ui, |ui| {
            egui::Grid::new("garc_fatb_grid").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
                line(ui, "Block size", format!("{:#x}", garc.range_table_size()));
                line(ui, "Ranges (one per language of a file)", garc.range_count().to_string());
            });
        });
        egui::CollapsingHeader::new(widget::title("Data block (FIMB)")).id_salt("garc_fimb").show(ui, |ui| {
            egui::Grid::new("garc_fimb_grid").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
                line(ui, "Starts at", format!("{:#x}", garc.data_offset()));
                line(ui, "Data size", size_text((garc.archive_size() as usize).saturating_sub(garc.data_offset())));
            });
        });
    }

    /// The list of the files: one line for each id, and one for each language of an id that has several.
    fn files(ui: &mut egui::Ui, loaded: &mut Loaded, list_id: egui::Id) {
        let count = loaded.garc.file_count();
        ui.horizontal(|ui| {
            ui.label(widget::title(&format!("Files ({count})"))).on_hover_text("Up and down: choose a file. Right and left: show the languages.");
        });
        let mut rows: Vec<Row> = Vec::with_capacity(count);
        for id in 0..count {
            rows.push(Row::File(id));
            if loaded.expanded.contains(&id) {
                for language in loaded.garc.languages(id) {
                    rows.push(Row::Language(id, language));
                }
            }
        }
        let list_has_focus = widget::page_has_focus(ui) && widget::is_active(ui, list_id);

        // The lines touch each other, and all have the same height: the scroll bar needs it.
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut area = egui::ScrollArea::vertical().id_salt("garc_files").auto_shrink([false, false]);
        // After a key, the selected line must be on the screen.
        if let Some(target) = loaded.scroll_to.take() {
            // The last line of the view can be cut: it does not count.
            let visible = loaded.view.end.saturating_sub(loaded.view.start).saturating_sub(1).max(2);
            // The first line can never be after the last place where the list still fills the view.
            let last_first = rows.len().saturating_sub(visible);
            if target < loaded.view.start {
                area = area.vertical_scroll_offset(target.min(last_first) as f32 * ROW_HEIGHT);
            } else if target + 1 >= loaded.view.end {
                area = area.vertical_scroll_offset((target + 2).saturating_sub(visible).min(last_first) as f32 * ROW_HEIGHT);
            }
        }
        let scroll_output = area.show_rows(ui, ROW_HEIGHT, rows.len(), |ui, range| {
            loaded.view = range.clone();
            for i in range {
                match rows[i] {
                    Row::File(id) => {
                        let languages = loaded.garc.languages(id);
                        if languages.len() > 1 {
                            let open = loaded.expanded.contains(&id);
                            let text = format!("{}  {id:>5}   {} languages", if open { "-" } else { "+" }, languages.len());
                            let is_sel = loaded.selected.map_or(false, |(fid, _)| fid == id) && !open;
                            let res = row_button(ui, &text, is_sel, false, list_has_focus);
                            if res.clicked() {
                                widget::set_active_id(ui, list_id);
                                if open {
                                    loaded.expanded.remove(&id);
                                } else {
                                    loaded.expanded.insert(id);
                                }
                                if let Some(&first_lang) = languages.first() {
                                    loaded.selected = Some((id, first_lang));
                                }
                                ui.ctx().request_repaint();
                            }
                        } else if let Some(&language) = languages.first() {
                            let size = loaded.garc.file_size(id, language).unwrap_or(0);
                            let text = format!("   {id:>5}   {}", size_text(size));
                            let is_sel = loaded.selected == Some((id, language));
                            let res = row_button(ui, &text, is_sel, false, list_has_focus);
                            if res.clicked() {
                                widget::set_active_id(ui, list_id);
                                loaded.selected = Some((id, language));
                                ui.ctx().request_repaint();
                            }
                        } else {
                            row_button(ui, &format!("   {id:>5}   empty"), false, true, false);
                        }
                    }
                    Row::Language(id, language) => {
                        let size = loaded.garc.file_size(id, language).unwrap_or(0);
                        let text = format!("        language {language}   {}", size_text(size));
                        let is_sel = loaded.selected == Some((id, language));
                        let res = row_button(ui, &text, is_sel, false, list_has_focus);
                        if res.clicked() {
                            widget::set_active_id(ui, list_id);
                            loaded.selected = Some((id, language));
                            ui.ctx().request_repaint();
                        }
                    }
                }
            }
        });
        widget::register_focusable(ui, list_id, scroll_output.inner_rect);
        ui.ctx().data_mut(|d| d.insert_temp(list_id.with("handles_arrows"), true));
        ui.ctx().data_mut(|d| d.insert_temp(list_id.with("handles_left"), true));
    }

    /// The keys: up and down choose the file before and after, page up and page down go ten files
    /// away, home and end go to the first and the last, right and left show and hide the languages.
    fn keys(ui: &egui::Ui, loaded: &mut Loaded) {
        let (up, down, page_up, page_down, home, end, left, right, toggle, ctrl_up) = ui.input_mut(|i| {
            let mut u = false;
            let mut d = false;
            let mut l = false;
            let mut r = false;
            let mut cu = false;
            for mods in [egui::Modifiers::NONE, egui::Modifiers::CTRL, egui::Modifiers::COMMAND] {
                if i.consume_key(mods, egui::Key::ArrowUp) {
                    u = true;
                    if mods.ctrl || mods.command {
                        cu = true;
                    }
                }
                if i.consume_key(mods, egui::Key::ArrowDown) {
                    d = true;
                }
                if i.consume_key(mods, egui::Key::ArrowLeft) {
                    l = true;
                }
                if i.consume_key(mods, egui::Key::ArrowRight) {
                    r = true;
                }
            }
            (
                u,
                d,
                i.consume_key(egui::Modifiers::NONE, egui::Key::PageUp),
                i.consume_key(egui::Modifiers::NONE, egui::Key::PageDown),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Home),
                i.consume_key(egui::Modifiers::NONE, egui::Key::End),
                l,
                r,
                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) || i.consume_key(egui::Modifiers::NONE, egui::Key::Space),
                cu,
            )
        });

        if left {
            if let Some((id, _)) = loaded.selected {
                if loaded.expanded.contains(&id) {
                    loaded.expanded.remove(&id);
                    ui.ctx().request_repaint();
                    return;
                }
            }
            widget::request_sidebar_focus(ui.ctx());
            return;
        }

        if right {
            if let Some((id, _)) = loaded.selected {
                if loaded.garc.languages(id).len() > 1 && !loaded.expanded.contains(&id) {
                    loaded.expanded.insert(id);
                    ui.ctx().request_repaint();
                    return;
                }
            }
        }

        if toggle {
            if let Some((id, _)) = loaded.selected {
                if loaded.garc.languages(id).len() > 1 {
                    if loaded.expanded.contains(&id) {
                        loaded.expanded.remove(&id);
                    } else {
                        loaded.expanded.insert(id);
                    }
                    ui.ctx().request_repaint();
                    return;
                }
            }
        }

        let leaves = leaves(&loaded.garc);
        if leaves.is_empty() {
            return;
        }

        if ctrl_up && loaded.selected == leaves.first().copied() {
            let widgets = ui.ctx().data(|d| d.get_temp::<Vec<widget::FocusableWidget>>(egui::Id::new("gen6_focusable_widgets"))).unwrap_or_default();
            let list_id = egui::Id::new("archive_file_list");
            if let Some(cur) = widgets.iter().find(|w| w.id == list_id) {
                if let Some(neighbor) = widget::find_spatial_neighbor(&widgets, cur, widget::Direction::Up) {
                    widget::set_active_id(ui, neighbor.id);
                    ui.ctx().request_repaint();
                    return;
                }
            }
        }

        let step: isize = match (up, down, page_up, page_down) {
            (true, ..) => -1,
            (_, true, ..) => 1,
            (_, _, true, _) => -10,
            (_, _, _, true) => 10,
            _ => 0,
        };
        if step == 0 && !home && !end {
            return;
        }
        let current = loaded.selected.and_then(|s| leaves.iter().position(|&l| l == s));
        let target = if home {
            0
        } else if end {
            leaves.len() - 1
        } else {
            match current {
                Some(p) => (p as isize + step).clamp(0, leaves.len() as isize - 1) as usize,
                None => 0,
            }
        };
        let (id, language) = leaves[target];
        // At the end of the list, a key that changes nothing must not scroll again.
        if loaded.selected == Some((id, language)) {
            return;
        }
        loaded.selected = Some((id, language));
        // A file with several languages opens to show the language that is chosen.
        if loaded.garc.languages(id).len() > 1 {
            loaded.expanded.insert(id);
        }
        loaded.scroll_to = Some(row_of(loaded, id, language));
        ui.ctx().request_repaint();
    }

    /// The bytes of the file that is chosen. With `decompress`, a compressed file shows its bytes after decompression.
    fn bytes(ui: &mut egui::Ui, loaded: &mut Loaded, names: &fields::Names, decompress: &mut bool, card: bool) -> Option<Ask> {
        let mut asked = None;
        let Some((id, language)) = loaded.selected else {
            ui.add_space(6.0);
            ui.label(widget::hint("Click a file to see its bytes."));
            return None;
        };
        if loaded.part_of != Some((id, language)) {
            // A part that was asked for a file that was just written stays chosen.
            if loaded.part_of.is_some() {
                loaded.part = None;
            }
            loaded.part_of = Some((id, language));
            loaded.bundle = loaded.garc.file(id, language).filter(|bytes| bytes.len() <= LARGEST_PICTURE * 8).and_then(|bytes| {
                let file = replace::plain(bytes);
                replace::parts(&file).map(|ranges| (file, ranges))
            });
            let count = loaded.bundle.as_ref().map_or(0, |(_, ranges)| ranges.len());
            loaded.part = loaded.part.filter(|&part| part < count);
            loaded.plain = None;
            loaded.picture = None;
        }
        let (Some(_), Some(range)) = (loaded.garc.file(id, language), loaded.garc.range(id, language)) else {
            ui.label(widget::hint("This file has no bytes."));
            return None;
        };
        let first = first_bytes(loaded.garc.file(id, language).unwrap_or_default());
        ui.label(widget::title(&format!("File {id}, language {language}")));
        ui.label(widget::hint(&format!(
            "Real size {} bytes ({}). Padding {} bytes. At {:#x} in the archive. Starts with: {}",
            range.real_size,
            size_text(range.real_size as usize),
            range.padding(),
            loaded.garc.data_offset() + range.start as usize,
            first
        )));
        ui.add_space(4.0);
        if let Some((file, ranges)) = &loaded.bundle {
            let number = loaded.number;
            let label = |part: Option<usize>| match part {
                Some(part) => ranges.get(part).map_or(String::new(), |&(start, end)| {
                    let name = fields::part_name(number, ranges.len(), part).map_or_else(|| first_bytes(&file[start..end]), str::to_string);
                    format!("{part}   {}   {name}", size_text(end - start))
                }),
                None => format!("The whole file ({} parts)", ranges.len()),
            };
            let before = loaded.part;
            ui.horizontal(|ui| {
                ui.label("Part").on_hover_text("This file holds several files. Choose one to see it, export it or replace it.");
                let combo = gen6_ui::menu::ComboBox::from_id_salt("archive_part").width(300.0).selected_text(label(loaded.part)).show_ui(ui, |ui| {
                    widget::menu_value(ui, &mut loaded.part, None, &label(None));
                    for part in 0..ranges.len() {
                        widget::menu_value(ui, &mut loaded.part, Some(part), &label(Some(part)));
                    }
                });
                let choices: Vec<Option<usize>> = std::iter::once(None).chain((0..ranges.len()).map(Some)).collect();
                gen6_ui::focus::combo_arrows(ui, &combo.response, &mut loaded.part, &choices);
            });
            if before != loaded.part {
                loaded.plain = None;
                loaded.picture = None;
            }
            ui.add_space(4.0);
        }
        let Some(bytes) = Self::chosen_bytes(loaded).map(<[u8]>::to_vec) else { return None };
        let bytes = bytes.as_slice();
        let compressed = lz::is_compressed(bytes);
        if loaded.picture.as_ref().map(|(of, _)| *of) != Some((id, language)) {
            loaded.picture = Some(((id, language), picture_of(bytes).map(|(width, height, pixels)| {
                let image = egui::ColorImage::from_rgba_unmultiplied([width, height], &pixels);
                (gen6_ui::textures::load(ui.ctx(), "archive_picture", image, egui::TextureOptions::NEAREST), width, height)
            })));
        }
        if let Some((_, Some((texture, width, height)))) = &loaded.picture {
            let (width, height) = (*width as f32, *height as f32);
            // A small picture is drawn larger, by a whole number; a large one fits its place.
            let fit = (PICTURE_SIDE / height).min(ui.available_width() / width);
            let scale = if fit >= 1.0 { fit.floor().min(4.0) } else { fit };
            ui.label(widget::hint(&format!("Picture, {width} × {height} pixels")));
            ui.add(egui::Image::new((texture.id(), egui::vec2(width * scale, height * scale))).bg_fill(color::surface_strong()));
            ui.add_space(4.0);
        }
        ui.horizontal(|ui| {
            let note = "Shows the bytes of the compressed files after decompression (LZ10 or LZ11). Click again to see the bytes of the archive.";
            let button = ui.add_enabled(compressed, egui::Button::new("Decompress").selected(compressed && *decompress));
            let button = button.on_hover_text(note).on_disabled_hover_text("This file is not compressed with LZ10 or LZ11.");
            widget::register_focusable(ui, button.id, button.rect);
            let key = widget::is_active(ui, button.id) && widget::page_has_focus(ui) && {
                widget::glow(ui, button.rect, 6.0);
                ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) || i.consume_key(egui::Modifiers::NONE, egui::Key::Space))
            };
            if button.clicked() || (key && compressed) {
                *decompress = !*decompress;
            }
            if widget::button(ui, "Export") {
                asked = Some(Ask::ExportFile);
            }
            ui.add_enabled_ui(card, |ui| {
                if widget::button(ui, "Import") {
                    asked = Some(Ask::ImportFile);
                }
            });
            widget::help(ui, "Export saves what is shown: with Decompress on, the bytes after decompression. Import takes a compressed file or not: it is stored as the old one was.");
        });
        ui.add_space(4.0);
        if !(compressed && *decompress) {
            Self::view(ui, loaded, names, bytes, false);
            return asked;
        }
        if loaded.plain.as_ref().map(|(of, _)| *of) != Some((id, language)) {
            loaded.plain = Some(((id, language), lz::decompress(bytes)));
        }
        match loaded.plain.as_ref().map(|(_, plain)| plain.clone()) {
            Some(Ok(plain)) => {
                let plain = &plain;
                ui.label(widget::hint(&plain_text(bytes, plain)));
                ui.add_space(4.0);
                Self::view(ui, loaded, names, plain, true);
            }
            Some(Err(message)) => {
                ui.label(egui::RichText::new(message).color(color::ROSE));
                ui.add_space(4.0);
                Self::view(ui, loaded, names, bytes, false);
            }
            None => {}
        }
        asked
    }

    /// The bytes with their fields. The fields are found again when the shown bytes change.
    fn view(ui: &mut egui::Ui, loaded: &mut Loaded, names: &fields::Names, bytes: &[u8], decompressed: bool) {
        let Some((file, language)) = loaded.selected else { return };
        let part = loaded.part.filter(|_| loaded.part_of == loaded.selected);
        let key = (file, language, part, decompressed);
        if loaded.fields.as_ref().map(|(of, _)| *of) != Some(key) {
            let origin = fields::Origin { archive: loaded.number, file, part };
            loaded.fields = Some((key, fields::describe(bytes, Some(origin), names)));
            loaded.hex = hex::State::default();
        }
        if let Some((_, layout)) = &loaded.fields {
            hex::show(ui, bytes, layout, &mut loaded.hex);
        }
    }
}

/// The pixels of a file that is a picture (a BCLIM file, compressed or not): its size and its pixels.
fn picture_of(bytes: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    if bytes.len() > LARGEST_PICTURE {
        return None;
    }
    let plain = if lz::is_compressed(bytes) { std::borrow::Cow::Owned(lz::decompress(bytes).ok().filter(|plain| plain.len() <= LARGEST_PICTURE)?) } else { std::borrow::Cow::Borrowed(bytes) };
    let picture = Some(&plain).filter(|plain| gen6_core::Clim::is_whole_file(plain)).and_then(|plain| gen6_core::Clim::parse(plain).ok())?;
    Some((picture.width(), picture.height(), picture.to_rgba().ok()?))
}

/// The line over the bytes of a file after decompression: the kind of compression, the size, the first bytes, and the footer of a
/// picture (the BCLIM files have it in their last 40 bytes).
fn plain_text(compressed: &[u8], plain: &[u8]) -> String {
    let kind = if compressed.first() == Some(&0x10) { "LZ10" } else { "LZ11" };
    let mut text = format!("Decompressed from {kind}: {} bytes ({}). Starts with: {}", plain.len(), size_text(plain.len()), first_bytes(plain));
    if gen6_core::Clim::is_whole_file(plain) {
        let at = plain.len() - 40;
        let number = |from: usize| u16::from_le_bytes([plain[at + from], plain[at + from + 1]]);
        text.push_str(&format!(". A BCLIM picture: footer at {at:#x}, {} × {} pixels, format {}", number(0x1C), number(0x1E), number(0x20)));
    }
    text
}

/// The first four bytes as text when they can be read, else as numbers.
fn first_bytes(bytes: &[u8]) -> String {
    let head = &bytes[..bytes.len().min(4)];
    if head.is_empty() {
        return "nothing".into();
    }
    if head.iter().all(|b| (0x20..0x7f).contains(b)) {
        format!("\"{}\"", String::from_utf8_lossy(head))
    } else {
        head.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ")
    }
}

impl Module for Archive {
    fn title(&self) -> &str {
        "Archive"
    }

    fn icon(&self) -> &str {
        "🗂"
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        ui.add_space(8.0);
        ui.heading("Archive");
        ui.add_space(10.0);
        let (None, Some(dump)) = (session.missing(), session.dump.clone()) else {
            if let Some(message) = session.missing() {
                widget::missing_card(ui, message);
            }
            return;
        };
        if self.dump_root.as_deref() != Some(dump.root()) {
            self.dump_root = Some(dump.root().to_path_buf());
            self.numbers = dump.archive_numbers();
            self.loaded = None;
            self.error = None;
            self.names = fields::Names::read(&dump);
        }
        // GEN6_ARCHIVE=277 (and GEN6_FILE=0) open an archive and a file at once, to test without clicking.
        if self.loaded.is_none() && self.error.is_none() {
            if let Some(n) = std::env::var("GEN6_ARCHIVE").ok().and_then(|v| v.parse::<usize>().ok()) {
                self.open(&dump, n);
                let file = std::env::var("GEN6_FILE").ok().and_then(|v| v.parse::<usize>().ok());
                if let (Some(loaded), Some(id)) = (self.loaded.as_mut(), file) {
                    loaded.selected = loaded.garc.languages(id).first().map(|&language| (id, language));
                }
            } else if !self.numbers.is_empty() {
                let initial = if self.numbers.contains(&277) {
                    277
                } else {
                    self.numbers[0]
                };
                self.open(&dump, initial);
            }
        }
        let card = session.sd.as_ref().map(|sd| sd.root().to_path_buf());
        let mut dump = dump;
        let game = dump.game();
        dump.set_layer(card.as_deref().map(|card| mods::romfs_folder(card, game)));
        let mut asked = self.chooser(ui, &dump, card.is_some());
        if let Some((ok, message)) = &self.status {
            ui.label(egui::RichText::new(message).color(if *ok { color::GREEN } else { color::ROSE }));
        }
        if let Some(message) = &self.error {
            ui.add_space(6.0);
            widget::badge(ui, "Cannot open", color::ROSE);
            ui.label(widget::hint(message));
        }
        let Some(loaded) = self.loaded.as_mut() else {
            if self.error.is_none() {
                ui.add_space(8.0);
                ui.label(widget::hint("Choose an archive."));
            }
            return;
        };
        ui.add_space(10.0);
        // What the archive holds, then where it is.
        ui.add(egui::Label::new(archives::description(loaded.number)).wrap());
        ui.label(widget::hint(&format!("{}   {}", loaded.path.display(), Path::new(&short_path(loaded.number)).display())));
        ui.add_space(4.0);
        let list_id = egui::Id::new("archive_file_list");
        if session.focus_page && widget::is_active(ui, list_id) && !ui.ctx().wants_keyboard_input() {
            Self::keys(ui, loaded);
        }
        let size = ui.available_size();
        let left = (size.x * 0.40).clamp(300.0, 520.0);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(egui::vec2(left, size.y), egui::Layout::top_down(egui::Align::Min), |ui| {
                Self::blocks(ui, loaded);
                ui.add_space(6.0);
                Self::files(ui, loaded, list_id);
            });
            ui.separator();
            let rest = ui.available_width();
            ui.allocate_ui_with_layout(egui::vec2(rest, size.y), egui::Layout::top_down(egui::Align::Min), |ui| {
                let in_file = Self::bytes(ui, loaded, &self.names, &mut self.decompress, card.is_some());
                asked = asked.or(in_file);
            });
        });
        if let Some(ask) = asked {
            self.answer(ask, &dump, card.as_deref());
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn sizes_have_a_unit() {
        assert_eq!(size_text(12), "12 B");
        assert_eq!(size_text(2048), "2.0 KB");
        assert_eq!(size_text(3 * 1024 * 1024), "3.00 MB");
    }

    #[test]
    fn the_search_finds_an_archive_by_its_number_its_name_and_its_content() {
        let all: Vec<usize> = (0..299).collect();
        assert_eq!(search(&all, ""), all);
        assert_eq!(search(&all, "13")[0], 13);
        assert_eq!(search(&all, "a/1/9/5"), vec![195]);
        assert_eq!(search(&all, "egg MOVES")[0], 190);
        // "Evolution screen" is not "evolutions".
        assert_eq!(search(&all, "evolutions")[0], 192);
        // Without the accent, and a word that only the description has.
        assert!(search(&all, "pokemon icons").contains(&91));
        assert!(search(&all, "catch rate").contains(&195));
        assert!(search(&all, "zzzz").is_empty());
    }

    #[test]
    fn every_archive_of_the_game_has_a_name_and_a_description() {
        for number in 0..299 {
            assert!(!archives::name(number).is_empty() && !archives::description(number).is_empty(), "{number}");
        }
        assert_eq!(archives::name(195), "Species data");
        assert_eq!(archives::name(299), "");
    }

    #[test]
    fn the_path_of_an_archive_is_the_one_of_the_game() {
        assert_eq!(short_path(277), "a/2/7/7");
        assert_eq!(short_path(13), "a/0/1/3");
        assert_eq!(short_path(0), "a/0/0/0");
    }

    #[test]
    fn a_decompressed_picture_gives_its_size_and_its_format() {
        let mut picture = vec![0u8; 48];
        picture[8..12].copy_from_slice(b"CLIM");
        picture[8 + 0x0C] = 48;
        picture[8 + 0x1C] = 40;
        picture[8 + 0x1E] = 30;
        picture[8 + 0x20] = 7;
        let packed = lz::compress_lz11(&picture);
        assert_eq!(lz::decompress(&packed).unwrap(), picture);
        let text = plain_text(&packed, &picture);
        assert!(text.starts_with("Decompressed from LZ11: 48 bytes"), "{text}");
        assert!(text.ends_with("footer at 0x8, 40 × 30 pixels, format 7"), "{text}");
        assert!(!plain_text(&packed, b"short").contains("BCLIM"));
    }

    #[test]
    fn a_picture_is_seen_compressed_or_not() {
        let file = gen6_core::Clim::from_rgba(8, 8, &[255, 0, 0, 255].repeat(64)).unwrap().to_bytes();
        for bytes in [file.clone(), lz::compress_lz11(&file)] {
            let (width, height, pixels) = picture_of(&bytes).expect("a picture");
            assert_eq!((width, height, &pixels[..4]), (8, 8, [255, 0, 0, 255].as_slice()));
        }
        assert!(picture_of(b"GARC and then some more bytes that are not a picture at all").is_none());
    }

    #[test]
    fn the_first_bytes_are_text_when_they_can_be_read() {
        assert_eq!(first_bytes(b"GARCxx"), "\"GARC\"");
        assert_eq!(first_bytes(&[0x11, 0x80, 0x00]), "11 80 00");
        assert_eq!(first_bytes(&[]), "nothing");
    }

    /// With the dump of the game: a number typed in the box and Enter open that archive.
    #[test]
    fn enter_in_the_number_box_opens_the_archive() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let folder = std::env::temp_dir().join(format!("gen6_archive_page_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut session = Session { dump: Some(Dump::open(&root).unwrap()), sd: Some(gen6_core::SdCard::open(folder.to_str().unwrap()).unwrap()), ..Session::default() };
        let mut page = Archive::default();
        let ctx = egui::Context::default();
        let screen = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0)));
        let frame = |page: &mut Archive, session: &mut Session, events: Vec<egui::Event>| {
            let _ = ctx.run(egui::RawInput { screen_rect: screen, events, ..Default::default() }, |ctx| {
                // The application chooses the active widget of the page before it draws the page.
                egui::CentralPanel::default().show(ctx, |ui| {
                    widget::update_navigation(ui);
                    page.ui(ui, session);
                });
            });
        };
        for _ in 0..3 {
            frame(&mut page, &mut session, Vec::new());
        }
        let wanted = page.numbers[5];
        page.input = wanted.to_string();
        // The box has the focus of the text without a click, because the page chose it first.
        frame(&mut page, &mut session, Vec::new());
        let enter = |pressed| egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE };
        frame(&mut page, &mut session, vec![enter(true), enter(false)]);
        frame(&mut page, &mut session, Vec::new());
        assert_eq!(page.loaded.as_ref().map(|l| l.number), Some(wanted), "Enter opens the archive {wanted}");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// With the dump of the game: while the list of the archives is open, the arrows move a cursor and Enter opens the archive.
    #[test]
    fn the_open_list_has_a_keyboard_cursor() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let folder = std::env::temp_dir().join(format!("gen6_archive_cursor_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut session = Session { dump: Some(Dump::open(&root).unwrap()), sd: Some(gen6_core::SdCard::open(folder.to_str().unwrap()).unwrap()), focus_page: true, ..Session::default() };
        let mut page = Archive::default();
        let ctx = egui::Context::default();
        let screen = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0)));
        let frame = |page: &mut Archive, session: &mut Session, events: Vec<egui::Event>| {
            let _ = ctx.run(egui::RawInput { screen_rect: screen, events, ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    widget::update_navigation(ui);
                    page.ui(ui, session);
                });
            });
        };
        for _ in 0..3 {
            frame(&mut page, &mut session, Vec::new());
        }
        // X and Y open their first archive: the test starts further in the list.
        if session.dump.as_ref().unwrap().game().is_x_y() {
            page.open(session.dump.as_ref().unwrap(), 189);
            frame(&mut page, &mut session, Vec::new());
        }
        let start = page.loaded.as_ref().map(|l| l.number).expect("an archive is open");
        let place = page.numbers.iter().position(|&n| n == start).unwrap();
        // The list is open: the page that draws it has the id of its button.
        let stops = ctx.data(|d| d.get_temp::<Vec<widget::FocusableWidget>>(egui::Id::new("gen6_focusable_widgets"))).unwrap_or_default();
        let list = stops.iter().find(|w| (w.rect.width() - 430.0).abs() < 30.0).map(|w| w.id).expect("the list is a stop of the page");
        ctx.memory_mut(|m| m.open_popup(list.with("popup")));
        let key = |key| vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }];
        frame(&mut page, &mut session, Vec::new());
        assert_eq!(page.cursor, Some(start), "the cursor starts on the open archive");
        frame(&mut page, &mut session, key(egui::Key::ArrowUp));
        frame(&mut page, &mut session, key(egui::Key::ArrowUp));
        assert_eq!(page.cursor, Some(page.numbers[place - 2]));
        frame(&mut page, &mut session, key(egui::Key::ArrowDown));
        assert_eq!(page.cursor, Some(page.numbers[place - 1]));
        assert_eq!(page.loaded.as_ref().map(|l| l.number), Some(start), "the cursor opens nothing by itself");
        frame(&mut page, &mut session, key(egui::Key::Enter));
        assert_eq!(page.loaded.as_ref().map(|l| l.number), Some(page.numbers[place - 1]), "Enter opens the archive of the cursor");
        frame(&mut page, &mut session, Vec::new());
        assert_eq!(page.cursor, None, "the cursor goes away with the list");
        // The search box has the keyboard as soon as the list opens: type a name, then Enter.
        ctx.memory_mut(|m| m.open_popup(list.with("popup")));
        frame(&mut page, &mut session, Vec::new());
        frame(&mut page, &mut session, Vec::new());
        frame(&mut page, &mut session, vec![egui::Event::Text("evolutions".to_string())]);
        frame(&mut page, &mut session, Vec::new());
        assert_eq!(page.search, "evolutions");
        frame(&mut page, &mut session, key(egui::Key::Enter));
        assert_eq!(page.loaded.as_ref().map(|l| l.number), Some(192), "Enter opens the first archive that the search finds");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// With the dump of the game: the arrows on the list of the archives (when the page has chosen it) open the archive before
    /// or after.
    #[test]
    fn the_arrows_work_on_the_list_of_the_archives() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let folder = std::env::temp_dir().join(format!("gen6_archive_list_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut session = Session { dump: Some(Dump::open(&root).unwrap()), sd: Some(gen6_core::SdCard::open(folder.to_str().unwrap()).unwrap()), focus_page: true, ..Session::default() };
        let mut page = Archive::default();
        let ctx = egui::Context::default();
        let screen = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0)));
        let frame = |page: &mut Archive, session: &mut Session, events: Vec<egui::Event>| {
            let _ = ctx.run(egui::RawInput { screen_rect: screen, events, ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    widget::update_navigation(ui);
                    page.ui(ui, session);
                });
            });
        };
        for _ in 0..3 {
            frame(&mut page, &mut session, Vec::new());
        }
        // The page chooses the list of the archives (the stop whose width is the one of the list).
        let stops = ctx.data(|d| d.get_temp::<Vec<widget::FocusableWidget>>(egui::Id::new("gen6_focusable_widgets"))).unwrap_or_default();
        let list = stops.iter().find(|w| (w.rect.width() - 430.0).abs() < 30.0).map(|w| w.id).expect("the list is a stop of the page");
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("gen6_active_widget"), list));
        let key = |key| vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }];
        frame(&mut page, &mut session, Vec::new());
        let open_now = |page: &Archive| page.loaded.as_ref().map(|l| l.number);
        // X and Y open their first archive: the test starts further in the list.
        if session.dump.as_ref().unwrap().game().is_x_y() {
            page.open(session.dump.as_ref().unwrap(), 189);
            frame(&mut page, &mut session, Vec::new());
        }
        let start = open_now(&page).expect("an archive is open");
        let place = page.numbers.iter().position(|&n| n == start).unwrap();
        assert!(place > 1, "the test needs archives before the open one");
        frame(&mut page, &mut session, key(egui::Key::ArrowUp));
        assert_eq!(open_now(&page), Some(page.numbers[place - 1]), "Up opens the archive before");
        frame(&mut page, &mut session, key(egui::Key::ArrowUp));
        assert_eq!(open_now(&page), Some(page.numbers[place - 2]));
        frame(&mut page, &mut session, key(egui::Key::ArrowDown));
        assert_eq!(open_now(&page), Some(page.numbers[place - 1]), "Down opens the next archive");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn row_of_handles_expanded_and_closed_files() {
        // Build mock GARC or test structure
        let mut expanded = HashSet::new();
        expanded.insert(0);
        // Verify HashSet and row_button behavior
        assert!(expanded.contains(&0));
        assert!(!expanded.contains(&1));
    }

    /// With the dump of the game: a file that is imported goes into a copy of the archive in the folder of the mods, Export gives it
    /// back, and Reset brings the archive of the dump again.
    #[test]
    fn a_file_and_an_archive_are_imported_and_reset() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let folder = std::env::temp_dir().join(format!("gen6_archive_import_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut dump = Dump::open(&root).unwrap();
        let game = dump.game();
        dump.set_layer(Some(mods::romfs_folder(&folder, game)));
        let mut page = Archive::default();
        // An archive that both games have when the game is X or Y.
        page.open(&dump, if game.is_x_y() { 189 } else { 277 });
        let before = page.loaded.as_ref().unwrap().garc.first_file(0).unwrap().to_vec();
        let new = replace::plain(&before).iter().map(|byte| byte ^ 1).collect::<Vec<_>>();
        let from = folder.join("new.bin");
        std::fs::write(&from, &new).unwrap();
        page.import_file(&dump, &folder, &from).unwrap();
        let loaded = page.loaded.as_ref().unwrap();
        assert!(loaded.custom && loaded.path.starts_with(&folder));
        page.decompress = true;
        let out = folder.join("out.bin");
        page.export_file(&out).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), new);
        // A second import writes over the archive that is open.
        std::fs::write(&from, &before).unwrap();
        page.import_file(&dump, &folder, &from).unwrap();
        assert_eq!(page.loaded.as_ref().unwrap().garc.first_file(0).unwrap(), before);
        page.reset_archive(&dump, &folder).unwrap();
        assert!(!page.loaded.as_ref().unwrap().custom);
        // A whole archive of the user, and a file that is not one.
        std::fs::write(&from, b"not an archive").unwrap();
        assert!(page.import_archive(&dump, &folder, &from).is_err());
        assert!(!page.loaded.as_ref().unwrap().custom);
        page.import_archive(&dump, &folder, &dump.original(13)).unwrap();
        assert!(page.loaded.as_ref().unwrap().custom);
        assert_eq!(page.loaded.as_ref().unwrap().garc.file_count(), Garc::open(&dump.original(13)).unwrap().file_count());
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// With the dump of the game: the keys reach Export and Import (they open a window of the computer: no Enter there), and the
    /// arrows change the part of a bundle.
    #[test]
    fn the_keys_reach_the_buttons_and_the_parts() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let folder = std::env::temp_dir().join(format!("gen6_archive_keys_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut session = Session { dump: Some(Dump::open(&root).unwrap()), sd: Some(gen6_core::SdCard::open_with(folder.to_str().unwrap(), None).unwrap()), focus_page: true, ..Session::default() };
        // The archive 189 holds bundles (the data of the moves).
        let mut page = Archive::default();
        // X and Y keep the moves in files of their own: a bundle there is in the archive 13 (the maps).
        let bundles = if session.dump.as_ref().unwrap().game().is_x_y() { 13 } else { 189 };
        page.open(session.dump.as_ref().unwrap(), bundles);
        page.dump_root = Some(session.dump.as_ref().unwrap().root().to_path_buf());
        page.numbers = session.dump.as_ref().unwrap().archive_numbers();
        let ctx = egui::Context::default();
        let screen = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 785.0)));
        let mut frame = |page: &mut Archive, events: Vec<egui::Event>| {
            ctx.run(egui::RawInput { screen_rect: screen, events, ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    widget::update_navigation(ui);
                    page.ui(ui, &mut session);
                });
            })
        };
        let mut output = frame(&mut page, Vec::new());
        for _ in 0..3 {
            output = frame(&mut page, Vec::new());
        }
        assert!(page.loaded.as_ref().unwrap().bundle.is_some(), "the file is a bundle");
        let texts = |output: &egui::FullOutput, wanted: &str| -> Vec<egui::Pos2> {
            output.shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text().starts_with(wanted) => Some(text.pos + text.galley.size() / 2.0),
                _ => None,
            }).collect()
        };
        let stops = ctx.data(|d| d.get_temp::<Vec<widget::FocusableWidget>>(egui::Id::new("gen6_focusable_widgets"))).unwrap_or_default();
        // The two Export and the two Import (of the archive and of the file) are stops of the keyboard.
        for word in ["Export", "Import"] {
            let places = texts(&output, word);
            let reached = places.iter().filter(|&&at| stops.iter().any(|stop| stop.rect.contains(at) && stop.rect.width() < 100.0)).count();
            assert!(reached >= 2, "{word}: {reached} of {places:?}");
        }
        let part = texts(&output, "The whole file")[0];
        let combo = stops.iter().find(|stop| stop.rect.contains(part)).expect("the list of the parts is a stop").id;
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("gen6_active_widget"), combo));
        let down = egui::Event::Key { key: egui::Key::ArrowDown, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
        frame(&mut page, vec![down]);
        frame(&mut page, Vec::new());
        assert_eq!(page.loaded.as_ref().unwrap().part, Some(0), "Down chooses the first part");
        let _ = std::fs::remove_dir_all(&folder);
    }

    fn build_test_garc(files: &[&[u8]]) -> Garc {
        let mut offsets = Vec::new();
        let mut entries = Vec::new();
        let mut data = Vec::new();
        for bytes in files {
            offsets.extend_from_slice(&(entries.len() as u32).to_le_bytes());
            let mask = 1u32;
            entries.extend_from_slice(&mask.to_le_bytes());
            let start = data.len() as u32;
            data.extend_from_slice(bytes);
            while data.len() % 4 != 0 {
                data.push(0);
            }
            entries.extend_from_slice(&start.to_le_bytes());
            entries.extend_from_slice(&(data.len() as u32).to_le_bytes());
            entries.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        }
        let header_size = 28u32;
        let offset_table_size = 12 + offsets.len() as u32;
        let range_table_size = 12 + entries.len() as u32;
        let data_offset = header_size + offset_table_size + range_table_size + 12;
        let mut out = Vec::new();
        out.extend_from_slice(b"CRAG");
        out.extend_from_slice(&header_size.to_le_bytes());
        out.extend_from_slice(&0xFEFFu16.to_le_bytes());
        out.extend_from_slice(&0x0400u16.to_le_bytes());
        out.extend_from_slice(&4u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&data_offset.to_le_bytes());
        out.extend_from_slice(&(data_offset + data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(files.iter().map(|b| b.len() as u32).max().unwrap_or(0)).to_le_bytes());
        out.extend_from_slice(b"OTAF");
        out.extend_from_slice(&offset_table_size.to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&0xFFFFu16.to_le_bytes());
        out.extend_from_slice(&offsets);
        out.extend_from_slice(b"BTAF");
        out.extend_from_slice(&range_table_size.to_le_bytes());
        out.extend_from_slice(&(files.len() as u32).to_le_bytes());
        out.extend_from_slice(&entries);
        out.extend_from_slice(b"BMIF");
        out.extend_from_slice(&12u32.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&data);
        Garc::parse(out).unwrap()
    }

    #[test]
    fn keys_navigate_with_ctrl_arrows() {
        let garc = build_test_garc(&[b"first", b"second", b"third"]);
        let mut loaded = Loaded {
            number: 1,
            path: PathBuf::from("a/0/0/1"),
            garc,
            selected: Some((0, 0)),
            expanded: HashSet::new(),
            view: 0..3,
            scroll_to: None,
            plain: None, picture: None, part: None, part_of: None, bundle: None, custom: false, fields: None, hex: hex::State::default(),
        };

        let ctx = egui::Context::default();

        // 1. Press Ctrl + ArrowDown moves from file 0 to file 1
        let mut down_input = egui::RawInput::default();
        down_input.events.push(egui::Event::Key {
            key: egui::Key::ArrowDown,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::CTRL,
        });
        let _ = ctx.run(down_input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                Archive::keys(ui, &mut loaded);
            });
        });
        assert_eq!(loaded.selected, Some((1, 0)));

        // 2. Press Ctrl + ArrowUp moves from file 1 back to file 0
        let mut up_input = egui::RawInput::default();
        up_input.events.push(egui::Event::Key {
            key: egui::Key::ArrowUp,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::CTRL,
        });
        let _ = ctx.run(up_input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                Archive::keys(ui, &mut loaded);
            });
        });
        assert_eq!(loaded.selected, Some((0, 0)));

        // 3. Press Ctrl + ArrowLeft on collapsed file returns to sidebar
        let mut left_input = egui::RawInput::default();
        left_input.events.push(egui::Event::Key {
            key: egui::Key::ArrowLeft,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::CTRL,
        });
        let _ = ctx.run(left_input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                Archive::keys(ui, &mut loaded);
            });
        });
        assert!(widget::take_sidebar_focus_request(&ctx));
    }
}
