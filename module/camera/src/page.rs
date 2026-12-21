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

//! The Camera page: the cameras of the battles, in two parts.
//!
//! The static cameras are the places of the camera of a battle at rest (when a Pokémon comes out and while the player chooses a
//! move). The dynamic cameras are the camera animations of the game, files that move the camera in a shot.

use crate::rest::Static;
use crate::Dynamic;
use gen6_ui::{egui, widget, Module, Session};

/// The Camera page.
#[derive(Default)]
pub struct CameraPage {
    tab: usize,
    fixed: Static,
    moving: Dynamic,
}

impl Module for CameraPage {
    fn title(&self) -> &str {
        "Camera"
    }

    fn icon(&self) -> &str {
        "🎥"
    }

    fn unsaved(&self) -> bool {
        self.fixed.unsaved() || self.moving.unsaved()
    }

    fn save_changes(&mut self, _ctx: &egui::Context, session: &mut Session) {
        self.fixed.save_changes(session);
        self.moving.save_changes(session);
    }

    fn discard_changes(&mut self) -> bool {
        self.fixed.discard_changes();
        self.moving.discard_changes();
        true
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.heading("Camera");
            widget::tabs(ui, "camera_part", &["Static", "Dynamic"], &mut self.tab);
            widget::help(ui, "Static: the camera of a battle at rest, when a Pokémon comes out and while you choose a move. It depends on the sizes of the two Pokémon. Dynamic: the camera animations of the game, which move the camera in a shot.");
        });
        ui.add_space(4.0);
        if self.tab == 0 {
            self.fixed.ui(ui, session);
        } else {
            self.moving.ui(ui, session);
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// The two parts are saved and discarded together, and each tab draws in a window of 1326 x 785 points.
    #[test]
    fn the_two_parts_fit_one_screen() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let folder = std::env::temp_dir().join(format!("gen6_camera_page_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("sdmc/gen6-studio")).unwrap();
        let sd = gen6_core::SdCard::open_with(folder.join("sdmc/gen6-studio").to_str().unwrap(), None).unwrap();
        let mut session = Session { dump: gen6_core::Dump::open(&root).ok(), sd: Some(sd), save_file: None, focus_page: false };
        let mut page = CameraPage::default();
        let ctx = egui::Context::default();
        for tab in 0..2 {
            page.tab = tab;
            let mut bottom = 0.0_f32;
            for _ in 0..3 {
                let _ = ctx.run(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1326.0, 785.0))), ..Default::default() }, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        page.ui(ui, &mut session);
                        bottom = ui.min_rect().bottom();
                    });
                });
            }
            assert!(bottom > 100.0 && bottom <= 785.0, "the tab {tab} is {bottom} points tall");
        }
        assert!(!page.unsaved());
        let _ = std::fs::remove_dir_all(&folder);
    }
}
