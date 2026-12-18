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

//! The preview of the Camera page: two Pokémon on the stage as at the start of a battle, seen from the camera that the page gives.

use crate::assets::{Choice, Library};
use crate::clip::Shot;
use crate::scene::{picture, PLACES};
use crate::sim::{Run, Setup};
use crate::viewer::StageViewer;
use sango_choreography::{MoveChoreography, FILE_OF_NO_MOVE};
use sango_core::Session;
use sango_ui::theme::color;
use sango_ui::{egui, retired::Retired};

/// The size of the top screen, in pixels.
const SCREEN: (usize, usize) = (400, 240);

/// What the picture was drawn from.
#[derive(PartialEq, Clone, Copy)]
struct Drawn {
    run: u32,
    camera: [u32; 10],
    width: usize,
}

/// Two Pokémon and the camera of a battle at rest.
pub struct CameraPreview {
    library: Library,
    cast: [Choice; 2],
    run: Option<Run>,
    made: Option<[Choice; 2]>,
    runs: u32,
    texture: Option<egui::TextureHandle>,
    drawn: Option<Drawn>,
    retired: Retired,
    error: Option<String>,
    /// A number that tells the last picture (for the tests).
    hash: u64,
    names: Vec<String>,
}

impl Default for CameraPreview {
    fn default() -> Self {
        // A Blaziken near the camera, a Sceptile far from it.
        CameraPreview { library: Library::default(), cast: [Choice::new(257), Choice::new(254)], run: None, made: None, runs: 0, texture: None, drawn: None, retired: Default::default(), error: None, hash: 0, names: Vec::new() }
    }
}

impl CameraPreview {
    /// A number that tells the last picture that was drawn: another picture gives another number.
    pub fn picture_hash(&self) -> u64 {
        self.hash
    }

    /// Draws the choice of the Pokémon and the picture seen from the camera `shot` (an angle of 0 keeps the angle of the game), at
    /// most `widest` points wide. Gives the size classes (near, far) of the two Pokémon when the user chose other ones.
    pub fn ui(&mut self, ui: &mut egui::Ui, session: &Session, shot: Shot, widest: f32) -> Option<(usize, usize)> {
        self.retired.tick(ui.ctx());
        if session.dump.is_none() {
            return None;
        }
        if self.library.use_session(session) {
            self.made = None;
        }
        if self.names.is_empty() {
            sango_species_base::extras::refresh(session.sd.as_ref());
            self.names = (1..=sango_species_base::max_species()).map(sango_species_base::species_name).map(|name| if name == "-" { String::new() } else { name }).collect();
        }
        egui::Grid::new("rest_camera_pokemon").num_columns(5).spacing([10.0, 6.0]).show(ui, |ui| {
            let names: Vec<&str> = self.names.iter().map(String::as_str).collect();
            let [near, far] = &mut self.cast;
            StageViewer::pokemon_row(ui, "Yours", &names, near);
            StageViewer::pokemon_row(ui, "Opponent", &names, far);
        });
        let mut classes = None;
        if self.made != Some(self.cast) {
            match self.cast.map(|choice| self.library.pokemon(session, choice)) {
                [Ok(near), Ok(far)] => {
                    let mut run = Run::new(&mut self.library, FILE_OF_NO_MOVE, MoveChoreography::empty(), Setup::default(), [near.clone(), far.clone()]);
                    run.seek(&mut self.library, session.sd.as_ref(), run.first);
                    self.run = Some(run);
                    self.error = None;
                    self.runs += 1;
                    classes = Some((near.size.min(2), far.size.min(2)));
                }
                [Err(message), _] | [_, Err(message)] => {
                    self.run = None;
                    self.error = Some(message);
                }
            }
            self.made = Some(self.cast);
        }
        if let Some(message) = &self.error {
            ui.label(egui::RichText::new(message).color(color::ROSE));
        }
        let wide = ui.available_width().min(widest);
        let width = ((wide * ui.ctx().pixels_per_point()).round() as usize).clamp(SCREEN.0, 1280);
        let drawn = Drawn { run: self.runs, camera: [shot.position[0], shot.position[1], shot.position[2], shot.target[0], shot.target[1], shot.target[2], shot.up[0], shot.up[1], shot.up[2], shot.angle].map(f32::to_bits), width };
        if let Some(run) = self.run.as_mut().filter(|_| self.drawn != Some(drawn) || self.texture.is_none()) {
            run.state.camera.position = shot.position;
            run.state.camera.target = shot.target;
            run.state.camera.up = shot.up;
            if shot.angle > 0.0 {
                run.state.camera.angle = shot.angle;
            }
            let canvas = picture(run, &mut self.library, session.sd.as_ref(), &PLACES[0], width, width * SCREEN.1 / SCREEN.0);
            let rgba = canvas.rgba();
            self.hash = rgba.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, &v| (h ^ u64::from(v)).wrapping_mul(0x0100_0000_01b3));
            let image = egui::ColorImage::from_rgba_unmultiplied([canvas.width, canvas.height], &rgba);
            let texture = sango_ui::textures::load(ui.ctx(), "rest_camera/stage", image, egui::TextureOptions::LINEAR);
            if let Some(old) = self.texture.replace(texture) {
                self.retired.keep(old);
            }
            self.drawn = Some(drawn);
        }
        let size = egui::vec2(wide, wide * SCREEN.1 as f32 / SCREEN.0 as f32);
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        match &self.texture {
            Some(texture) => {
                ui.painter().image(texture.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
            }
            None => {
                ui.painter().rect_filled(rect, 6.0, color::surface_strong());
            }
        }
        classes
    }
}
