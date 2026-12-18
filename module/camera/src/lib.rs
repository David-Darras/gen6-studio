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

//! The Camera page: the camera animations of the battles (the archive 3 of the game).
//!
//! The game moves the camera of a battle with these files: the camera that waits while the player chooses a move, the shots when a
//! Pokémon comes out, the shots of the cutscenes of a battle. Each file has a start place, a point that the camera looks at and an
//! angle, and curves of key frames that move them. The page draws the path of a file from above and from the side, and changes its
//! numbers. A changed file goes on the SD card as `battle/camera/<number>.bin`; the plugin reads it in place of the file of the game.
//! The files of the game do not tell what each shot is for, so the list shows where each one starts.

use sango_core::camera_file::{CameraFile, Track, ANGLE_TRACK, TRACK_NAMES, TWIST_TRACK};
use sango_core::{Garc, SdCard};
use sango_stage::{CameraClip, CameraPreview};
use sango_ui::theme::color;
use sango_ui::{egui, widget, Session};
use std::path::PathBuf;

mod page;
mod rest;
pub use page::CameraPage;

/// The archive of the camera animations.
const ARCHIVE: usize = 3;
/// The folder of the files on the SD card.
const FOLDER: &str = "battle/camera";
/// The size of the two pictures of the path.
const PLOT: f32 = 300.0;
/// The smallest picture of the path.
const PLOT_MIN: f32 = 150.0;
/// The groups of the numbers that an animation moves: the name and the places in `TRACK_NAMES`.
const GROUPS: [(&str, std::ops::Range<usize>); 5] = [("Position", 0..3), ("Target", 3..6), ("Up", 6..9), ("Twist", 9..10), ("Angle", 10..11)];

/// The cameras that move: the camera animations of the battles.
pub(crate) struct Dynamic {
    opened_for: Option<(PathBuf, PathBuf)>,
    archive: Option<Garc>,
    /// The files that are cameras, with the text that the list shows.
    entries: Vec<(u16, String)>,
    chosen: u16,
    loaded: Option<u16>,
    /// The file as the game has it, the file that the page changes, and the file that is saved.
    game: Vec<u8>,
    file: Option<CameraFile>,
    saved: Option<CameraFile>,
    from_card: bool,
    history: sango_ui::history::History<Option<CameraFile>>,
    frame: i32,
    tab: usize,
    preview: CameraPreview,
    status: Option<(bool, String)>,
}

impl Default for Dynamic {
    fn default() -> Self {
        Dynamic { opened_for: None, archive: None, entries: Vec::new(), chosen: 0, loaded: None, game: Vec::new(), file: None, saved: None, from_card: false, history: Default::default(), frame: 0, tab: 0, preview: CameraPreview::default(), status: None }
    }
}

/// The text of a file in the list: its number, its frames and where it starts.
fn describe(id: usize, max: usize, bytes: &[u8]) -> Option<String> {
    let clip = CameraClip::parse(bytes)?;
    let start = clip.at(0.0).position;
    Some(sango_ui::picker::numbered(id, max, &format!("{} frames  ·  starts at {:.0}, {:.0}, {:.0}", clip.frames.round() as i32, start[0], start[1], start[2])))
}

impl Dynamic {
    fn open(&mut self, session: &Session) {
        let (Some(dump), Some(sd)) = (session.dump.as_ref(), session.sd.as_ref()) else { return };
        self.opened_for = Some((dump.root().to_path_buf(), sd.root().to_path_buf()));
        self.archive = Garc::open(&dump.archive(ARCHIVE)).ok();
        self.entries = match &self.archive {
            Some(archive) => (0..archive.file_count()).filter_map(|id| Some((u16::try_from(id).ok()?, describe(id, archive.file_count(), archive.first_file(id)?)?))).collect(),
            None => Vec::new(),
        };
        self.loaded = None;
        self.file = None;
        self.saved = None;
        self.chosen = self.entries.first().map_or(0, |entry| entry.0);
        self.status = None;
    }

    /// Reads the file that is chosen: the one of the SD card when there is one, else the one of the game.
    fn load(&mut self, sd: &SdCard) {
        self.loaded = Some(self.chosen);
        self.frame = 0;
        self.tab = 0;
        self.status = None;
        self.game = self.archive.as_ref().and_then(|a| a.first_file(usize::from(self.chosen))).map(<[u8]>::to_vec).unwrap_or_default();
        let card = sd.read(&format!("{FOLDER}/{}.bin", self.chosen));
        self.from_card = card.is_some();
        self.file = CameraFile::parse(card.unwrap_or_else(|| self.game.clone())).or_else(|| CameraFile::parse(self.game.clone()));
        self.saved = self.file.clone();
    }

    fn save(&mut self, sd: &SdCard) {
        let Some(file) = &self.file else { return };
        let path = format!("{FOLDER}/{}.bin", self.chosen);
        let result = if file.bytes() == self.game.as_slice() { sd.remove(&path).map(|_| ()) } else { sd.write(&path, file.bytes()).map(|_| ()) };
        self.status = Some(match result.and_then(|_| sd.mark_changed(&path)) {
            Ok(()) => {
                self.saved = self.file.clone();
                self.from_card = file.bytes() != self.game.as_slice();
                (true, "Saved. The next battle uses the file.".to_string())
            }
            Err(message) => (false, message),
        });
    }

    fn export(&mut self) {
        let Some(file) = &self.file else { return };
        let Some(path) = sango_ui::dialog::FileDialog::new().set_file_name(format!("{}.bin", self.chosen)).save_file() else { return };
        self.status = Some(match std::fs::write(&path, file.bytes()) {
            Ok(()) => (true, format!("Exported to {}.", path.display())),
            Err(error) => (false, format!("{}: {error}", path.display())),
        });
    }

    fn import(&mut self) {
        let Some(path) = sango_ui::dialog::FileDialog::new().pick_file() else { return };
        self.status = Some(match std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display())).and_then(|bytes| CameraFile::parse(bytes).ok_or_else(|| "This is not a camera file of the game.".to_string())) {
            Ok(file) => {
                self.file = Some(file);
                (true, format!("Imported {}.", path.display()))
            }
            Err(message) => (false, message),
        });
    }

    fn tool_bar(&mut self, ui: &mut egui::Ui) {
        widget::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let changed = self.file != self.saved;
                let different = self.file.as_ref().is_some_and(|f| f.bytes() != self.game.as_slice());
                let clicks = widget::action_bar(ui, widget::ActionBar { export: Some(self.file.is_some()), import: Some(self.file.is_some()), reset: Some(different), ..Default::default() });
                self.history.buttons(ui, true);
                if clicks.export {
                    self.export();
                }
                if clicks.import {
                    self.import();
                }
                if clicks.reset {
                    self.file = CameraFile::parse(self.game.clone());
                    self.status = Some((true, "The file of the game is back.".to_string()));
                }
                if changed {
                    widget::badge(ui, "Not saved", color::amber());
                } else if self.from_card {
                    widget::badge(ui, "From the SD card", color::TEAL);
                } else {
                    widget::badge(ui, "From the game", color::GREEN);
                }
            });
            ui.horizontal(|ui| {
                ui.label("Camera");
                let shown = self.entries.iter().find(|e| e.0 == self.chosen).map_or(String::new(), |e| e.1.clone());
                let entries = self.entries.clone();
                sango_ui::picker::picker(ui, "camera_file", &shown, 380.0, &mut self.chosen, None, || vec![sango_ui::picker::Group { title: String::new(), entries: entries.clone() }]);
                if let Some((ok, message)) = &self.status {
                    ui.label(egui::RichText::new(message).color(if *ok { color::GREEN } else { color::ROSE }));
                }
                widget::help(ui, "A camera animation of the battles. The game does not tell what each one is for: look at the path and the numbers. The ones that start behind the Pokémon of the player and stay put are the cameras of the choice of the moves.");
            });
        });
    }

    /// The two pictures of the path of the camera (from above, from the side) and the frame that is shown.
    fn paths(&mut self, ui: &mut egui::Ui) {
        let Some(file) = &self.file else { return };
        let Some(clip) = CameraClip::parse(file.bytes()) else { return };
        let frames = file.frames.max(1.0).round() as i32;
        let shots: Vec<_> = (0..=frames).map(|f| clip.at(f as f32)).collect();
        self.frame = self.frame.clamp(0, frames);
        let now = shots[self.frame as usize];
        widget::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(widget::title("Path"));
                legend(ui);
                widget::help(ui, "The lines are the path of the whole animation. The dots are the frame below, the cross is the middle of the battle. Left: from above (x across, z down). Right: from the side (z across, y up).");
            });
            let size = ((ui.available_width() - 24.0) / 2.0).clamp(PLOT_MIN, PLOT);
            ui.horizontal(|ui| {
                plot(ui, "From above", &shots, now, 0, 2, false, size);
                plot(ui, "From the side", &shots, now, 2, 1, true, size);
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Frame");
                widget::value_bar(ui, &mut self.frame, 0, frames);
                ui.label(widget::hint(&format!(
                    "position {:.0}, {:.0}, {:.0}  ·  target {:.0}, {:.0}, {:.0}  ·  angle {:.1}°",
                    now.position[0], now.position[1], now.position[2], now.target[0], now.target[1], now.target[2], now.angle
                )));
            });
        });
    }

    /// The two Pokémon seen from the camera at the frame of the page.
    fn preview_card(&mut self, ui: &mut egui::Ui, session: &Session) {
        let Some(clip) = self.file.as_ref().and_then(|file| CameraClip::parse(file.bytes())) else { return };
        let shot = clip.at(self.frame as f32);
        widget::card(ui, |ui| {
            ui.label(widget::title("Preview"));
            self.preview.ui(ui, session, shot, 380.0);
        });
    }

    /// The start of the camera.
    fn start(&mut self, ui: &mut egui::Ui) {
        let Some(file) = self.file.as_mut() else { return };
        widget::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(widget::title("Start"));
                widget::help(ui, "Where the camera begins, when a number has no curve.");
            });
            let rows = [("Position", file.start_position, 1.0, 5.0), ("Target", file.start_target, 1.0, 5.0)];
            egui::Grid::new("camera_start").num_columns(4).spacing([10.0, 4.0]).show(ui, |ui| {
                for (name, at, scale, step) in rows {
                    ui.label(name);
                    for axis in 0..3 {
                        edit(ui, file, at + 4 * axis, scale, step);
                    }
                    ui.end_row();
                }
                ui.label("Angle (°)");
                edit(ui, file, file.start_angle, 180.0 / std::f32::consts::PI, 0.5);
                ui.end_row();
            });
        });
    }

    /// The keys of each number that the animation moves.
    fn moves(&mut self, ui: &mut egui::Ui) {
        let Some(file) = self.file.as_mut() else { return };
        let present: Vec<usize> = (0..GROUPS.len()).filter(|&g| file.tracks.iter().any(|t| GROUPS[g].1.contains(&t.number))).collect();
        widget::card(ui, |ui| {
            ui.label(widget::title("Moves"));
            if present.is_empty() {
                ui.label(widget::hint("This camera does not move: it keeps its start."));
                return;
            }
            let names: Vec<&str> = present.iter().map(|&g| GROUPS[g].0).collect();
            self.tab = self.tab.min(names.len() - 1);
            widget::tabs(ui, "camera_moves", &names, &mut self.tab);
            let group = present[self.tab];
            let tracks: Vec<Track> = file.tracks.iter().filter(|t| GROUPS[group].1.contains(&t.number)).cloned().collect();
            egui::ScrollArea::vertical().id_salt("camera_keys_scroll").auto_shrink([false, false]).show(ui, |ui| {
            for track in tracks {
                let scale = if track.number == ANGLE_TRACK || track.number == TWIST_TRACK { 180.0 / std::f32::consts::PI } else { 1.0 };
                let step = if scale > 1.0 { 0.5 } else { 5.0 };
                ui.add_space(4.0);
                ui.label(TRACK_NAMES[track.number]);
                if let Some(at) = track.fixed {
                    ui.horizontal(|ui| {
                        ui.label(widget::hint("Fixed value"));
                        edit(ui, file, at, scale, step);
                    });
                    continue;
                }
                egui::Grid::new(("camera_keys", track.number)).num_columns(5).spacing([10.0, 3.0]).striped(true).show(ui, |ui| {
                    for head in ["Key", "Frame", "Value", "Slope before", "Slope after"] {
                        ui.label(widget::hint(head));
                    }
                    ui.end_row();
                    for (number, &key) in track.keys.iter().enumerate() {
                        ui.label(format!("{}", number + 1));
                        edit(ui, file, key, 1.0, 1.0);
                        edit(ui, file, key + 4, scale, step);
                        edit(ui, file, key + 8, scale, step / 5.0);
                        edit(ui, file, key + 12, scale, step / 5.0);
                        ui.end_row();
                    }
                });
            }
            });
        });
    }
}

/// The meaning of the colors of the pictures of a path.
pub(crate) fn legend(ui: &mut egui::Ui) {
    ui.label(egui::RichText::new("● Camera").color(color::GREEN));
    ui.label(egui::RichText::new("● What it looks at").color(color::ROSE));
}

/// A number of the file: shown multiplied by `scale` (degrees for an angle), changed with the keys by `step`.
fn edit(ui: &mut egui::Ui, file: &mut CameraFile, at: usize, scale: f32, step: f32) {
    let mut value = file.get(at) * scale;
    if widget::decimal(ui, &mut value, step, -100000.0..=100000.0).changed() {
        file.set(at, value / scale);
    }
}

/// One picture of the path: the position and the target of every frame, on two axes.
pub(crate) fn plot(ui: &mut egui::Ui, title: &str, shots: &[sango_stage::Shot], now: sango_stage::Shot, across: usize, up: usize, flip: bool, size: f32) {
    ui.vertical(|ui| {
        ui.label(widget::hint(title));
        let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size * 0.75), egui::Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 6.0, color::surface());
        let points = |pick: &dyn Fn(&sango_stage::Shot) -> [f32; 3]| -> Vec<[f32; 2]> { shots.iter().map(|s| [pick(s)[across], pick(s)[up]]).collect() };
        let position = points(&|s| s.position);
        let target = points(&|s| s.target);
        let all: Vec<[f32; 2]> = position.iter().chain(target.iter()).copied().chain([[0.0, 0.0]]).collect();
        let (mut low, mut high) = ([f32::MAX; 2], [f32::MIN; 2]);
        for p in &all {
            for k in 0..2 {
                low[k] = low[k].min(p[k]);
                high[k] = high[k].max(p[k]);
            }
        }
        let span = (high[0] - low[0]).max(high[1] - low[1]).max(50.0) * 1.1;
        let centre = [(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0];
        let scale = rect.width().min(rect.height()) / span;
        let at = |p: [f32; 2]| {
            let x = rect.center().x + (p[0] - centre[0]) * scale;
            // From above, z grows toward the viewer (down the picture); from the side, y grows up.
            let y = if flip { rect.center().y - (p[1] - centre[1]) * scale } else { rect.center().y + (p[1] - centre[1]) * scale };
            egui::pos2(x, y)
        };
        let line = |points: &[[f32; 2]], stroke_color: egui::Color32| {
            let shape: Vec<egui::Pos2> = points.iter().map(|&p| at(p)).collect();
            painter.add(egui::Shape::line(shape, egui::Stroke::new(1.5_f32, stroke_color)));
        };
        line(&position, color::GREEN);
        line(&target, color::ROSE);
        let cross = at([0.0, 0.0]);
        painter.line_segment([cross + egui::vec2(-5.0, 0.0), cross + egui::vec2(5.0, 0.0)], egui::Stroke::new(1.0_f32, color::muted()));
        painter.line_segment([cross + egui::vec2(0.0, -5.0), cross + egui::vec2(0.0, 5.0)], egui::Stroke::new(1.0_f32, color::muted()));
        let (p, t) = (at([now.position[across], now.position[up]]), at([now.target[across], now.target[up]]));
        painter.line_segment([p, t], egui::Stroke::new(1.0_f32, color::muted()));
        painter.circle_filled(p, 4.0, color::GREEN);
        painter.circle_filled(t, 4.0, color::ROSE);
    });
}

impl Dynamic {
    pub(crate) fn unsaved(&self) -> bool {
        self.file != self.saved
    }

    pub(crate) fn save_changes(&mut self, session: &mut Session) {
        if let Some(sd) = session.sd.as_ref() {
            self.save(sd);
        }
    }

    pub(crate) fn discard_changes(&mut self) {
        self.file = self.saved.clone();
    }

    pub(crate) fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        let (Some(dump), Some(sd)) = (session.dump.as_ref(), session.sd.clone()) else {
            widget::missing_card(ui, "Choose the dump and the SD card on the Home page to change the cameras.");
            return;
        };
        if self.opened_for.as_ref() != Some(&(dump.root().to_path_buf(), sd.root().to_path_buf())) {
            self.open(session);
        }
        if self.loaded != Some(self.chosen) && !self.entries.is_empty() {
            self.load(&sd);
        }
        self.tool_bar(ui);
        if self.file.is_none() {
            ui.add_space(6.0);
            widget::missing_card(ui, "The archive of the cameras is not in the dump.");
            return;
        }
        ui.add_space(6.0);
        ui.columns(2, |columns| {
            self.paths(&mut columns[0]);
            columns[0].add_space(6.0);
            self.start(&mut columns[0]);
            self.preview_card(&mut columns[1], session);
            columns[1].add_space(6.0);
            self.moves(&mut columns[1]);
        });
        self.history.track(ui, u64::from(self.chosen), &mut self.file);
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// With the dump of the game: the list has the cameras, and a file reads, changes and comes back with the same size.
    #[test]
    fn the_cameras_of_the_dump_are_listed() {
        let Ok(root) = std::env::var("SANGO_DUMP") else { return };
        let archive = Garc::open(&sango_core::archive_path(std::path::Path::new(&root), ARCHIVE)).unwrap();
        let listed = (0..archive.file_count()).filter(|&id| archive.first_file(id).and_then(|b| describe(id, archive.file_count(), b)).is_some()).count();
        assert!(listed >= 100, "{listed} cameras");
    }

    /// With the dump of the game: the left column of the page (the path and the start) fits a window of 1326 x 785 points, with no scroll.
    #[test]
    fn the_page_fits_one_screen() {
        let Ok(root) = std::env::var("SANGO_DUMP") else { return };
        let folder = std::env::temp_dir().join(format!("sango_camera_fit_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("sdmc/sango-studio")).unwrap();
        let sd = SdCard::open_with(folder.join("sdmc/sango-studio").to_str().unwrap(), None).unwrap();
        let mut session = Session { dump: sango_core::Dump::open(&root).ok(), sd: Some(sd), save_file: None, focus_page: false };
        let mut page = Dynamic::default();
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
        assert!(page.file.is_some());
        assert!(bottom <= 785.0, "the page is {bottom} points tall");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// With the dump of the game: the page draws, a changed number is saved with the list of the plugin, and the file of the game is
    /// back when the change is undone.
    #[test]
    fn a_changed_camera_goes_on_the_sd_card() {
        let Ok(root) = std::env::var("SANGO_DUMP") else { return };
        let folder = std::env::temp_dir().join(format!("sango_camera_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("sdmc/sango-studio")).unwrap();
        let sd = SdCard::open_with(folder.join("sdmc/sango-studio").to_str().unwrap(), None).unwrap();
        let mut session = Session { dump: sango_core::Dump::open(&root).ok(), sd: Some(sd.clone()), save_file: None, focus_page: false };
        let mut page = Dynamic::default();
        let ctx = egui::Context::default();
        for _ in 0..3 {
            let _ = ctx.run(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1300.0, 900.0))), ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, &mut session));
            });
        }
        assert!(page.entries.len() >= 100 && page.file.is_some());
        let id = page.chosen;
        let key = page.file.as_ref().unwrap().tracks.iter().find_map(|t| t.keys.first().copied()).or(Some(page.file.as_ref().unwrap().start_position)).unwrap();
        let old = page.file.as_ref().unwrap().get(key + 4);
        page.file.as_mut().unwrap().set(key + 4, old + 10.0);
        assert!(page.unsaved());
        page.save(&sd);
        assert!(!page.unsaved());
        let written = sd.read(&format!("{FOLDER}/{id}.bin")).expect("the file is on the card");
        assert_eq!(written.len(), page.game.len());
        assert!(sd.read(&format!("{FOLDER}/index.bin")).is_some(), "the list for the plugin");
        // The page reads the file of the card the next time.
        page.loaded = None;
        let mut again = Dynamic::default();
        again.open(&session);
        again.chosen = id;
        again.load(&sd);
        assert!(again.from_card);
        assert_eq!(again.file.as_ref().unwrap().bytes(), written.as_slice());
        // The file of the game goes away from the card.
        page.file.as_mut().unwrap().set(key + 4, old);
        page.save(&sd);
        assert!(sd.read(&format!("{FOLDER}/{id}.bin")).is_none());
        let _ = std::fs::remove_dir_all(&folder);
    }
}
