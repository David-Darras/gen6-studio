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

//! The preview of the title screen: the top screen and the bottom screen, played together from the sequences that the page has (with the
//! changes that are not saved yet).

use crate::sequence::Sequence;
use crate::store::Store;
use gen6_core::{SdCard, Session};
use gen6_stage::{whole_frames, Cutscene, Library, Stage, BOTTOM, FRAMES_PER_SECOND, TOP};
use gen6_ui::theme::color;
use gen6_ui::{egui, widget};

pub struct Preview {
    library: Library,
    cutscenes: [Cutscene; 2],
    /// The bytes of the two sequences that the cutscenes were read from.
    read_from: [Vec<u8>; 2],
    frame: i32,
    /// The part of a frame that has passed.
    rest: f32,
    playing: bool,
    repeat: bool,
    last_tick: Option<std::time::Instant>,
    textures: [Option<egui::TextureHandle>; 2],
    drawn: Option<(i32, [Vec<u8>; 2], u64)>,
}

impl Default for Preview {
    fn default() -> Self {
        Preview { library: Library::default(), cutscenes: [false, true].map(|bottom| Cutscene::on(Stage::title(bottom))), read_from: Default::default(), frame: 0, rest: 0.0, playing: true, repeat: true, last_tick: None, textures: [None, None], drawn: None }
    }
}

impl Preview {
    /// Draws the card of the preview for the title screen `version`.
    pub fn ui(&mut self, ui: &mut egui::Ui, session: &Session, _sd: Option<&SdCard>, _store: &Store, _version: usize, sequences: &[Sequence; 2]) {
        if self.library.use_session(session) {
            self.cutscenes.iter_mut().for_each(Cutscene::forget);
            self.drawn = None;
        }
        // The files that the other pages or this one changed are read again.
        let stamp = gen6_core::change_count();
        let bytes = [sequences[0].to_bytes(), sequences[1].to_bytes()];
        for screen in 0..2 {
            if self.read_from[screen] != bytes[screen] || self.drawn.as_ref().is_some_and(|(_, _, known)| *known != stamp) {
                self.read_from[screen] = bytes[screen].clone();
                self.cutscenes[screen].read_steps(sequences[screen].steps.iter().map(|s| (s.start, s.end, s.group, s.condition, s.kind, s.data.clone())));
                self.cutscenes[screen].forget();
                self.library.forget();
                self.drawn = None;
            }
        }
        let length = self.cutscenes.iter().map(Cutscene::length).max().unwrap_or(0).max(1);
        widget::card(ui, |ui| {
            ui.spacing_mut().slider_width = 80.0;
            ui.horizontal_wrapped(|ui| {
                ui.label(widget::title("Preview"));
                if widget::button(ui, if self.playing { "Pause" } else { "Play" }) {
                    self.playing = !self.playing;
                    self.last_tick = None;
                }
                if widget::button(ui, "Start") {
                    self.frame = 0;
                }
                ui.checkbox(&mut self.repeat, "Repeat");
                let mut frame = self.frame;
                if ui.add(egui::Slider::new(&mut frame, 0..=length).text("frame").integer()).changed() {
                    self.frame = frame;
                    self.playing = false;
                }
                ui.label(widget::hint(&format!("{:.1} s", self.frame as f32 / FRAMES_PER_SECOND)));
            });
            let now = std::time::Instant::now();
            if self.playing {
                let seconds = self.last_tick.map_or(0.0, |t| now.duration_since(t).as_secs_f32().min(0.25));
                self.frame += whole_frames(&mut self.rest, seconds);
                if self.frame > length {
                    self.frame = if self.repeat { 0 } else { length };
                    self.playing = self.repeat;
                }
                ui.ctx().request_repaint();
            }
            self.last_tick = Some(now);
            let key = (self.frame, bytes.clone(), stamp);
            if self.drawn.as_ref() != Some(&key) || self.textures.iter().any(Option::is_none) {
                for screen in 0..2 {
                    let canvas = self.cutscenes[screen].picture(&mut self.library, session, self.frame, screen as i32 + 1);
                    let image = egui::ColorImage::from_rgba_unmultiplied([canvas.width, canvas.height], &canvas.rgba());
                    self.textures[screen] = Some(gen6_ui::textures::load(ui.ctx(), format!("title_preview_{screen}"), image, egui::TextureOptions::LINEAR));
                }
                self.drawn = Some(key);
            }
            // The top screen, then the bottom screen under it, as on the console.
            ui.set_max_width(330.0);
            let scale = ((ui.available_height() - 60.0) / (TOP.1 + BOTTOM.1) as f32).clamp(0.6, 1.6).min((ui.available_width() - 8.0) / TOP.0 as f32);
            ui.vertical_centered(|ui| {
                for (screen, size) in [TOP, BOTTOM].into_iter().enumerate() {
                    if let Some(texture) = &self.textures[screen] {
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(size.0 as f32 * scale, size.1 as f32 * scale), egui::Sense::hover());
                        ui.painter().image(texture.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                        ui.painter().rect_stroke(rect, 0.0, egui::Stroke::new(1.0_f32, color::border()));
                    }
                }
            });
        });
    }
}
