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

//! The Rest Camera page: where the camera of a battle stands when a Pokémon comes out and while the player chooses a move.
//!
//! The game keeps nine places for this camera: one for each pair of size classes (small, medium, large) of the Pokémon near the
//! camera and of the Pokémon far from it. A larger Pokémon needs a camera that is further and higher. The page changes the numbers of
//! the nine places. They go on the SD card as `battle/rest_camera.csv`; the plugin writes them in the table of the game. The file
//! does not exist while the page has the numbers of the game.

use sango_core::SdCard;
use sango_stage::{default_camera, CameraPreview, Shot};
use sango_ui::theme::color;
use sango_ui::{egui, widget, Session};

const FILE: &str = "battle/rest_camera.csv";
const SIZES: [&str; 3] = ["Small", "Medium", "Large"];

type Place = [[f32; 3]; 2];

/// The nine places: `[near][far]`, each with the position of the camera and the point that it looks at.
#[derive(Clone, Debug, PartialEq)]
struct Places([[Place; 3]; 3]);

impl Places {
    /// The numbers of the game.
    fn game() -> Places {
        let mut places = [[[[0.0; 3]; 2]; 3]; 3];
        for (near, row) in places.iter_mut().enumerate() {
            for (far, place) in row.iter_mut().enumerate() {
                let camera = default_camera(near, far);
                *place = [camera.position, camera.target];
            }
        }
        Places(places)
    }

    /// The text of the file: a line for each place, `near,far,x,y,z,target_x,target_y,target_z`.
    fn text(&self) -> String {
        let mut text = String::from("# near,far,x,y,z,target_x,target_y,target_z\n");
        for (near, row) in self.0.iter().enumerate() {
            for (far, place) in row.iter().enumerate() {
                let n: Vec<String> = place.iter().flatten().map(|v| format!("{}", v.round() as i32)).collect();
                text += &format!("{near},{far},{}\n", n.join(","));
            }
        }
        text
    }

    /// Reads the text of a file. A line that is not valid leaves the place as it was.
    fn read(text: &str, mut places: Places) -> Places {
        for line in text.lines().filter(|l| !l.trim_start().starts_with('#')) {
            let n: Vec<i32> = line.split(',').filter_map(|v| v.trim().parse().ok()).collect();
            if let [near, far, a, b, c, d, e, f] = n[..] {
                if (0..3).contains(&near) && (0..3).contains(&far) {
                    places.0[near as usize][far as usize] = [[a as f32, b as f32, c as f32], [d as f32, e as f32, f as f32]];
                }
            }
        }
        places
    }
}

/// The cameras that stay: the camera of a battle at rest.
pub(crate) struct Static {
    places: Places,
    saved: Places,
    loaded_for: Option<std::path::PathBuf>,
    near: usize,
    far: usize,
    preview: CameraPreview,
    status: Option<(bool, String)>,
}

impl Default for Static {
    fn default() -> Self {
        Static { places: Places::game(), saved: Places::game(), loaded_for: None, near: 1, far: 1, preview: CameraPreview::default(), status: None }
    }
}

impl Static {
    fn load(&mut self, sd: &SdCard) {
        self.loaded_for = Some(sd.root().to_path_buf());
        let text = sd.read(FILE).map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
        self.places = text.map_or_else(Places::game, |text| Places::read(&text, Places::game()));
        self.saved = self.places.clone();
        self.status = None;
    }

    fn save(&mut self, sd: &SdCard) {
        let result = if self.places == Places::game() { sd.remove(FILE).map(|_| ()) } else { sd.write(FILE, self.places.text().as_bytes()).map(|_| ()) };
        self.status = Some(match result.and_then(|_| sd.mark_changed(FILE)) {
            Ok(()) => {
                self.saved = self.places.clone();
                (true, "Saved. The next battle uses the numbers.".to_string())
            }
            Err(message) => (false, message),
        });
    }

    fn bar(&mut self, ui: &mut egui::Ui) {
        widget::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let changed = self.places != self.saved;
                let clicks = widget::action_bar(ui, widget::ActionBar { reset: Some(self.places != Places::game()), ..Default::default() });
                if clicks.reset {
                    self.places = Places::game();
                    self.status = Some((true, "The numbers of the game are back.".to_string()));
                }
                if changed {
                    widget::badge(ui, "Not saved", color::amber());
                } else if self.places == Places::game() {
                    widget::badge(ui, "Numbers of the game", color::GREEN);
                } else {
                    widget::badge(ui, "From the SD card", color::TEAL);
                }
                if let Some((ok, message)) = &self.status {
                    ui.label(egui::RichText::new(message).color(if *ok { color::GREEN } else { color::ROSE }));
                }
            });
        });
    }

    /// The nine places as buttons: the rows are the size of the Pokémon near the camera, the columns the size of the far one.
    fn chooser(&mut self, ui: &mut egui::Ui) {
        widget::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(widget::title("Sizes"));
                widget::help(ui, "The game chooses the place from the size class of your Pokémon (in front, near the camera) and of the opponent (at the back). A large Pokémon needs a camera that is further and higher. Rows: your Pokémon. Columns: the opponent.");
            });
            egui::Grid::new("rest_camera_sizes").spacing([8.0, 6.0]).show(ui, |ui| {
                ui.label(widget::hint("Yours / Opponent"));
                for name in SIZES {
                    ui.label(widget::hint(name));
                }
                ui.end_row();
                for (near, name) in SIZES.iter().enumerate() {
                    ui.label(*name);
                    for far in 0..3 {
                        let different = self.places.0[near][far] != Places::game().0[near][far];
                        let text = if different { "changed" } else { "game" };
                        if ui.selectable_label(self.near == near && self.far == far, text).clicked() {
                            self.near = near;
                            self.far = far;
                        }
                    }
                    ui.end_row();
                }
            });
        });
    }

    /// The camera of the chosen place seen from above and from the side.
    fn paths(&mut self, ui: &mut egui::Ui) {
        let place = self.places.0[self.near][self.far];
        let shot = Shot { position: place[0], target: place[1], up: [0.0, 1.0, 0.0], angle: 0.0 };
        widget::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(widget::title("Place"));
                crate::legend(ui);
                widget::help(ui, "The line joins the camera to what it looks at. The cross is the middle of the battle. Left: from above (x across, z down). Right: from the side (z across, y up).");
            });
            let size = ((ui.available_width() - 24.0) / 2.0).clamp(150.0, 300.0);
            ui.horizontal(|ui| {
                crate::plot(ui, "From above", &[shot], shot, 0, 2, false, size);
                crate::plot(ui, "From the side", &[shot], shot, 2, 1, true, size);
            });
        });
    }

    fn numbers(&mut self, ui: &mut egui::Ui) {
        let (near, far) = (self.near, self.far);
        let game = Places::game().0[near][far];
        widget::card(ui, |ui| {
            ui.label(widget::title(&format!("Yours: {}  ·  Opponent: {}", SIZES[near].to_lowercase(), SIZES[far].to_lowercase())));
            egui::Grid::new("rest_camera_numbers").num_columns(4).spacing([10.0, 4.0]).show(ui, |ui| {
                for (row, name) in ["Camera", "Looks at"].iter().enumerate() {
                    ui.label(*name);
                    for axis in 0..3 {
                        let mut value = self.places.0[near][far][row][axis];
                        if widget::decimal(ui, &mut value, 1.0, -5000.0..=5000.0).changed() {
                            self.places.0[near][far][row][axis] = value.round();
                        }
                    }
                    ui.end_row();
                }
            });
            if self.places.0[near][far] != game && ui.button("This place as the game").clicked() {
                self.places.0[near][far] = game;
            }
        });
    }
}

impl Static {
    pub(crate) fn unsaved(&self) -> bool {
        self.places != self.saved
    }

    pub(crate) fn save_changes(&mut self, session: &mut Session) {
        if let Some(sd) = session.sd.as_ref() {
            self.save(sd);
        }
    }

    pub(crate) fn discard_changes(&mut self) {
        self.places = self.saved.clone();
    }

    pub(crate) fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        let Some(sd) = session.sd.clone() else {
            widget::missing_card(ui, "Choose the SD card on the Home page to change the camera.");
            return;
        };
        if self.loaded_for.as_deref() != Some(sd.root().as_path()) {
            self.load(&sd);
        }
        self.bar(ui);
        ui.add_space(6.0);
        ui.columns(2, |columns| {
            self.chooser(&mut columns[0]);
            columns[0].add_space(6.0);
            self.numbers(&mut columns[0]);
            columns[0].add_space(6.0);
            self.paths(&mut columns[0]);
            let place = self.places.0[self.near][self.far];
            let shot = Shot { position: place[0], target: place[1], up: [0.0, 1.0, 0.0], angle: 0.0 };
            widget::card(&mut columns[1], |ui| {
                ui.horizontal(|ui| {
                    ui.label(widget::title("Preview"));
                    widget::help(ui, "Two Pokémon seen from the camera of the place that is chosen. When you choose other Pokémon, the page chooses the place that their sizes use.");
                });
                if let Some((near, far)) = self.preview.ui(ui, session, shot, 640.0) {
                    self.near = near;
                    self.far = far;
                }
            });
        });
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn the_places_go_through_the_text() {
        let mut places = Places::game();
        assert_eq!(Places::read(&places.text(), Places::game()), places);
        places.0[2][1][0][1] = 321.0;
        assert_eq!(Places::read(&places.text(), Places::game()), places);
        // A line that is not valid leaves the game numbers.
        assert_eq!(Places::read("0,0,1,2\nx\n", Places::game()), Places::game());
    }

    #[test]
    fn a_changed_place_goes_on_the_sd_card_and_the_game_numbers_remove_it() {
        let folder = std::env::temp_dir().join(format!("sango_rest_camera_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("sdmc/sango-studio")).unwrap();
        let sd = SdCard::open_with(folder.join("sdmc/sango-studio").to_str().unwrap(), None).unwrap();
        let mut page = Static::default();
        page.load(&sd);
        page.places.0[0][0][0][2] += 40.0;
        assert!(page.unsaved());
        page.save(&sd);
        assert!(!page.unsaved());
        let text = String::from_utf8(sd.read(FILE).unwrap()).unwrap();
        assert!(text.contains("0,0,125,89,382,"), "{text}");
        let mut again = Static::default();
        again.load(&sd);
        assert_eq!(again.places, page.places);
        page.places = Places::game();
        page.save(&sd);
        assert!(sd.read(FILE).is_none());
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// The page fits a window of 1326 x 785 points.
    #[test]
    fn the_page_fits_one_screen() {
        let folder = std::env::temp_dir().join(format!("sango_rest_camera_fit_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("sdmc/sango-studio")).unwrap();
        let sd = SdCard::open_with(folder.join("sdmc/sango-studio").to_str().unwrap(), None).unwrap();
        let mut session = Session { dump: None, sd: Some(sd), save_file: None, focus_page: false };
        let mut page = Static::default();
        let ctx = egui::Context::default();
        let mut bottom = 0.0_f32;
        for _ in 0..3 {
            let _ = ctx.run(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1326.0, 785.0))), ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    page.ui(ui, &mut session);
                    bottom = ui.min_rect().bottom();
                });
            });
        }
        assert!(bottom > 100.0 && bottom <= 785.0, "the page is {bottom} points tall");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// With the dump of the game: the preview draws the two Pokémon, the page fits the window, and a farther camera changes the picture.
    #[test]
    fn the_preview_follows_the_camera() {
        let Ok(root) = std::env::var("SANGO_DUMP") else { return };
        let folder = std::env::temp_dir().join(format!("sango_rest_camera_view_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("sdmc/sango-studio")).unwrap();
        let sd = SdCard::open_with(folder.join("sdmc/sango-studio").to_str().unwrap(), None).unwrap();
        let mut session = Session { dump: sango_core::Dump::open(&root).ok(), sd: Some(sd), save_file: None, focus_page: false };
        let mut page = Static::default();
        let ctx = egui::Context::default();
        let frames = |page: &mut Static, session: &mut Session| -> f32 {
            let mut bottom = 0.0_f32;
            for _ in 0..3 {
                let _ = ctx.run(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1326.0, 785.0))), ..Default::default() }, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        page.ui(ui, session);
                        bottom = ui.min_rect().bottom();
                    });
                });
            }
            bottom
        };
        let bottom = frames(&mut page, &mut session);
        let first = page.preview.picture_hash();
        assert!(first != 0, "the preview drew nothing");
        assert!(bottom <= 785.0, "the page is {bottom} points tall");
        let (near, far) = (page.near, page.far);
        page.places.0[near][far][0][2] += 200.0;
        frames(&mut page, &mut session);
        assert_ne!(page.preview.picture_hash(), first, "a camera that is 200 farther gives the same picture");
        let _ = std::fs::remove_dir_all(&folder);
    }
}
