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

//! The card to share the changes of the open game, and to install the ones of another player (see [`gen6_check::package`]).

use gen6_check::{changes, package};
use gen6_core::SdCard;
use gen6_ui::theme::color;
use gen6_ui::{egui, task::Task, widget};
use std::path::PathBuf;

#[derive(Default)]
pub(crate) struct Share {
    task: Option<Task>,
    /// The archive that waits for the answer of the user, and its number of files.
    asked: Option<(PathBuf, usize)>,
    status: Option<(bool, String)>,
}

impl Share {
    /// Draws the card. `sd` is the folder of the studio on the SD card.
    pub(crate) fn card(&mut self, ui: &mut egui::Ui, sd: &SdCard) {
        // The folder of the game that is open now.
        let Ok(sd) = SdCard::open_again(&sd.root().to_string_lossy()) else { return };
        if let Some(result) = self.task.as_mut().and_then(|task| task.show(ui.ctx())) {
            self.status = Some(result);
            self.task = None;
        }
        let game = sd.game();
        widget::card(ui, |ui| {
            ui.set_width(680.0_f32.min(ui.available_width()));
            ui.label(widget::title("Share your changes"));
            ui.label(widget::hint(&format!("The zip holds your changes only: no game, no save. The other player needs their own copy of {}.", game.name())));
            if let Some((path, count)) = self.asked.clone() {
                let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
                ui.label(format!("Install {name} ({count} files)? It replaces your changes of {}. They are kept first on the page Versions.", game.name()));
                ui.horizontal(|ui| {
                    if widget::button(ui, "Install") {
                        let card = sd.clone();
                        self.task = Some(Task::start("Installing the changes", move |progress| package::install(&card, &path, progress)));
                        self.asked = None;
                    }
                    if widget::button(ui, "Cancel") {
                        self.asked = None;
                    }
                });
            } else {
                ui.horizontal(|ui| {
                    if widget::button(ui, "Export...") {
                        self.export(&sd);
                    }
                    if widget::button(ui, "Import...") {
                        if let Some(path) = gen6_ui::dialog::FileDialog::new().add_filter("Archive", &["zip"]).pick_file() {
                            self.ask(path, &sd);
                        }
                    }
                });
            }
            if let Some((good, text)) = &self.status {
                ui.colored_label(if *good { color::GREEN } else { color::ROSE }, text);
            }
        });
        ui.add_space(8.0);
    }

    fn export(&mut self, sd: &SdCard) {
        let name = format!("hack-{}.zip", sd.game().name().replace("Pokémon ", "").replace(' ', "-").to_lowercase());
        let Some(path) = gen6_ui::dialog::FileDialog::new().set_file_name(name).add_filter("Archive", &["zip"]).save_file() else { return };
        let card = sd.clone();
        self.status = None;
        self.task = Some(Task::start("Making the zip", move |progress| {
            package::write(&package::files(&card)?, card.game(), &changes::export_text(&card), &path, progress)
        }));
    }

    /// Checks the archive before the question, so that an archive for another game is refused at once.
    fn ask(&mut self, path: PathBuf, sd: &SdCard) {
        match package::check(&path, sd.game()) {
            Ok(names) => (self.asked, self.status) = (Some((path, names.len())), None),
            Err(message) => (self.asked, self.status) = (None, Some((false, message))),
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn frame(ctx: &egui::Context, share: &mut Share, sd: &SdCard, key: Option<egui::Key>) -> Option<egui::Id> {
        let events = key.map(|key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() });
        let mut active = None;
        let _ = ctx.run(egui::RawInput { events: events.into_iter().collect(), ..Default::default() }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                widget::set_page_focus(ctx, true);
                widget::update_navigation(ui);
                share.card(ui, sd);
                active = widget::active_id(ui);
            });
        });
        active
    }

    #[test]
    fn the_question_of_the_import_is_answered_with_the_keys() {
        let folder = std::env::temp_dir().join(format!("gen6_share_card_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open_with(&folder.to_string_lossy(), None).unwrap();
        let ctx = egui::Context::default();
        let mut share = Share { asked: Some((folder.join("hack.zip"), 3)), ..Default::default() };
        for _ in 0..2 {
            frame(&ctx, &mut share, &sd, None);
        }
        let install = frame(&ctx, &mut share, &sd, None);
        assert!(install.is_some());
        frame(&ctx, &mut share, &sd, Some(egui::Key::ArrowRight));
        assert_ne!(frame(&ctx, &mut share, &sd, None), install, "the arrow goes to Cancel");
        frame(&ctx, &mut share, &sd, Some(egui::Key::Enter));
        frame(&ctx, &mut share, &sd, None);
        assert!(share.asked.is_none() && share.task.is_none(), "Enter pressed Cancel");
        let _ = std::fs::remove_dir_all(folder);
    }
}
