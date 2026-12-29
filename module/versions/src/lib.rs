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

//! The Versions page: numbered and dated versions of the files of the studio (see [`gen6_core::Version`]). The user makes a version
//! when the hack works, and restores it after a problem.

use std::path::PathBuf;

use gen6_core::{Saves, SdCard, Version};
use gen6_ui::theme::color;
use gen6_ui::{egui, focus, widget, Module, Session};

/// The page.
#[derive(Default)]
pub struct VersionsPage {
    /// The note of the next version.
    note: String,
    /// The versions, the newest first, and the folder that they come from.
    list: Vec<Version>,
    folder: Option<PathBuf>,
    /// The place of the chosen version in the list.
    chosen: usize,
    /// True when New version and Restore take the saves too.
    with_saves: bool,
    status: Option<(bool, String)>,
}

/// A size for people.
fn size_text(bytes: u64) -> String {
    match bytes {
        0..=1023 => format!("{bytes} B"),
        1024..=1_048_575 => format!("{:.1} KB", bytes as f64 / 1024.0),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}

/// The line of a version in the list.
fn line_of(version: &Version) -> String {
    let note = if version.note.is_empty() { String::new() } else { format!("{}   ", version.note) };
    let files = if version.files == 1 { "file" } else { "files" };
    let saves = if version.saves { ", with saves" } else { "" };
    format!("#{}   {}   {note}({} {files}, {}, {} new{saves})", version.number, version.date, version.files, size_text(version.bytes), size_text(version.added))
}

impl VersionsPage {
    fn read(&mut self, sd: &SdCard) {
        self.list = sd.versions();
        self.folder = Some(sd.versions_folder());
        self.chosen = self.chosen.min(self.list.len().saturating_sub(1));
    }

    fn create(&mut self, sd: &SdCard, saves: Option<&Saves>) {
        self.status = Some(match sd.create_version(&self.note, saves) {
            Ok(version) => {
                self.note.clear();
                self.chosen = 0;
                (true, format!("Version {} is made.", version.number))
            }
            Err(error) => (false, error),
        });
        self.read(sd);
    }

    fn restore(&mut self, sd: &SdCard, number: u32, saves: Option<&Saves>) {
        let has_saves = self.list.iter().any(|version| version.number == number && version.saves);
        let about_saves = match (saves.is_some(), has_saves) {
            (true, true) => " The saves are restored too.",
            (true, false) => " It has no saves: they did not change.",
            (false, _) => " The saves did not change.",
        };
        self.status = Some(match sd.restore_version(number, saves) {
            Ok(done) => (true, format!("Version {number} is restored: {} files written, {} removed.{about_saves} Version {} has the state from before.", done.written, done.removed, done.backup)),
            Err(error) => (false, error),
        });
        self.read(sd);
    }

    fn delete(&mut self, sd: &SdCard, number: u32) {
        self.status = Some(match sd.delete_version(number) {
            Ok(()) => (true, format!("Version {number} is deleted.")),
            Err(error) => (false, error),
        });
        self.read(sd);
    }
}

impl Module for VersionsPage {
    fn title(&self) -> &str {
        "Versions"
    }

    fn icon(&self) -> &str {
        "🕘"
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        ui.heading("Versions");
        let Some(sd) = session.sd.as_ref() else {
            widget::missing_card(ui, "Choose the SD card folder in Home first.");
            return;
        };
        if self.folder.as_ref() != Some(&sd.versions_folder()) {
            self.status = None;
            self.read(sd);
        }
        ui.label(widget::hint("A version keeps every change for this game: species, moves, texts, maps, 3D models, music, imported archives. The logs and the menu settings of the plugin are left out."));
        let chosen = self.list.get(self.chosen).map(|version| version.number);
        let (mut create, mut restore, mut delete) = (false, false, false);
        ui.horizontal_wrapped(|ui| {
            let id = ui.make_persistent_id("version_note");
            let field = ui.add(egui::TextEdit::singleline(&mut self.note).id(id).hint_text("Note (optional)").char_limit(80).desired_width(260.0));
            // Enter on the field (reached with the arrows) types in it, and Enter in it makes the version.
            create = field.lost_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
            if focus::focus(ui, id, field.rect, field.clicked(), true, Some(&field)) && !field.has_focus() && !field.lost_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
                field.request_focus();
            }
            widget::checkbox(ui, &mut self.with_saves, "Include the saves").on_hover_text("New version keeps the save of the game, the PC banks and the save slots. Restore puts them back when the version has them: close the game first.");
            let clicks = widget::action_bar(
                ui,
                widget::ActionBar {
                    new: Some(("+ New version", true)),
                    delete: Some(chosen.is_some()),
                    notes: widget::ActionNotes { new: "Keeps the current state in a new version.", delete: "Deletes the chosen version.", ..Default::default() },
                    ..Default::default()
                },
            );
            create |= clicks.new;
            delete = clicks.delete;
            ui.add_enabled_ui(chosen.is_some(), |ui| restore = widget::confirm_button(ui, "Restore", "Click again to restore"));
        });
        if let Some((good, text)) = &self.status {
            ui.colored_label(if *good { color::GREEN } else { color::ROSE }, text);
        }
        widget::card(ui, |ui| {
            ui.set_width(ui.available_width());
            if self.list.is_empty() {
                ui.label(widget::title("No version yet"));
                ui.label(widget::hint("Make a version when your hack works: you can then go back to it."));
                return;
            }
            // The whole list is one widget for the keys: the arrows choose the version.
            let id = ui.make_persistent_id("version_list");
            let mut clicked = false;
            let mut moved = false;
            if widget::is_active(ui, id) && widget::page_has_focus(ui) {
                if let Some(to) = focus::stepped(self.chosen, focus::steps(ui, false), self.list.len()) {
                    self.chosen = to;
                    moved = true;
                }
            }
            let area = egui::ScrollArea::vertical().id_salt("versions_scroll").auto_shrink([false, true]).show(ui, |ui| {
                for (place, version) in self.list.iter().enumerate() {
                    let row = ui.selectable_label(place == self.chosen, line_of(version));
                    if row.clicked() {
                        self.chosen = place;
                        clicked = true;
                    }
                    if moved && place == self.chosen {
                        row.scroll_to_me(None);
                    }
                }
            });
            focus::focus(ui, id, area.inner_rect, clicked, true, None);
        });
        let chosen = self.list.get(self.chosen).map(|version| version.number);
        let saves = self.with_saves.then(|| Saves { main: session.save_file.clone() });
        if create {
            self.create(sd, saves.as_ref());
        }
        if let (true, Some(number)) = (restore, chosen) {
            self.restore(sd, number, saves.as_ref());
        }
        if let (true, Some(number)) = (delete, chosen) {
            self.delete(sd, number);
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// The page with a card in a temporary folder, driven by keys only.
    #[test]
    fn the_keys_make_restore_and_delete_a_version() {
        let folder = std::env::temp_dir().join(format!("gen6_versions_page_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("sdmc")).unwrap();
        let sd = SdCard::open_with(folder.join("sdmc").to_str().unwrap(), Some(folder.join("work"))).unwrap();
        sd.write("species/table.bin", b"works").unwrap();
        let mut session = Session { sd: Some(sd.clone()), ..Session::default() };
        let mut page = VersionsPage::default();
        let ctx = egui::Context::default();
        let mut time = 0.0;
        let mut frame = |page: &mut VersionsPage, events: Vec<egui::Event>, modifiers: egui::Modifiers| {
            time += 0.1;
            let input = egui::RawInput { time: Some(time), events, modifiers, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 700.0))), ..Default::default() };
            let _ = ctx.run(input, |ctx| {
                widget::set_page_focus(ctx, true);
                egui::CentralPanel::default().show(ctx, |ui| {
                    widget::update_navigation(ui);
                    page.ui(ui, &mut session);
                });
            });
        };
        let mut press = |page: &mut VersionsPage, key: egui::Key, modifiers: egui::Modifiers| {
            frame(page, vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }], modifiers);
            frame(page, Vec::new(), egui::Modifiers::NONE);
        };
        let none = egui::Modifiers::NONE;
        press(&mut page, egui::Key::Escape, none);
        press(&mut page, egui::Key::N, egui::Modifiers::COMMAND);
        assert_eq!(page.list.len(), 1, "Ctrl+N makes a version");
        sd.write("species/table.bin", b"broken").unwrap();

        // From the note to Include the saves, + New version, Delete, then Restore, which asks twice.
        press(&mut page, egui::Key::ArrowRight, egui::Modifiers::COMMAND);
        press(&mut page, egui::Key::Space, none);
        assert!(page.with_saves, "Space checks the box");
        for _ in 0..3 {
            press(&mut page, egui::Key::ArrowRight, egui::Modifiers::COMMAND);
        }
        press(&mut page, egui::Key::Enter, none);
        assert_eq!(sd.read("species/table.bin").unwrap(), b"broken", "the first Enter only asks");
        press(&mut page, egui::Key::Enter, none);
        assert_eq!(sd.read("species/table.bin").unwrap(), b"works", "{:?}", page.status);
        assert_eq!(page.list.len(), 2);

        // Down to the list, the arrow chooses the older version, up to Delete, which asks twice.
        press(&mut page, egui::Key::ArrowDown, egui::Modifiers::COMMAND);
        press(&mut page, egui::Key::ArrowDown, none);
        assert_eq!(page.chosen, 1, "the arrow chooses in the list");
        press(&mut page, egui::Key::ArrowUp, egui::Modifiers::COMMAND);
        for _ in 0..4 {
            press(&mut page, egui::Key::ArrowLeft, egui::Modifiers::COMMAND);
        }
        for _ in 0..3 {
            press(&mut page, egui::Key::ArrowRight, egui::Modifiers::COMMAND);
        }
        press(&mut page, egui::Key::Enter, none);
        press(&mut page, egui::Key::Enter, none);
        assert_eq!(page.list.iter().map(|v| v.number).collect::<Vec<_>>(), [2], "{:?}", page.status);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
