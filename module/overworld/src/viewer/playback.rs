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

//! A map that is only looked at, from a camera that the caller gives (the preview of the scenes).

use super::cover::CoverCallback;
use crate::events::{self, BLOCK_TILES};
use super::events_view::ALL_BLOCKS;
use super::{Frame, Gpus, SceneCallback, Viewer, BLOCK_HALF, TILE};
use crate::{Cast, Cover, Ground, Person, Shot};
use eframe::{egui, egui_wgpu};
use glam::{Mat4, Vec3};

impl Viewer {
    /// Draws the map in `rect` as the camera of `shot` sees it, in the units of the world of the game. Without a shot the view
    /// is the one of the editor. False while the map is being opened.
    pub(crate) fn playback(&mut self, ui: &mut egui::Ui, rect: egui::Rect, map: usize, scene: &mut dyn FnMut(Ground) -> (Option<Shot>, Option<std::sync::Arc<Cover>>)) -> bool {
        let mut frame = Frame { state: Some(self.state.clone()) };
        if !self.ev.loaded {
            self.events_enter();
            if let Some(map) = self.wanted_map.take() {
                if let Some(place) = self.ev.maps.iter().position(|at| at.map == map) {
                    self.switch_map(place);
                }
            }
            self.refresh(&mut frame);
        }
        if self.current_map() != Some(map) {
            self.go_to_map(map, &frame);
            ui.ctx().request_repaint();
            if self.current_map() != Some(map) {
                return false;
            }
            self.fit_map_iso();
        }
        // The whole world is drawn around the map: a camera of a scene sees farther than its own map.
        self.ev.only_map = false;
        self.ev.neigh_radius = ALL_BLOCKS;
        self.refresh_neighbours(&frame);
        if self.ev.neigh_key.is_none() {
            // Some blocks of the world are still to be opened.
            ui.ctx().request_repaint();
        }
        // The first block of the view is at the middle of the editor: the camera of the game moves with it.
        let origin = self.ev.at().map_or(Vec3::ZERO, |at| Vec3::new(at.column as f32, 0.0, at.row as f32) * (BLOCK_TILES as f32 * TILE));
        let shift = origin + Vec3::new(BLOCK_HALF, 0.0, BLOCK_HALF);
        let (shot, cover) = {
            let at = self.ev.at().cloned();
            let ground = |x: f32, z: f32, from: f32| {
                let Some(at) = &at else { return 0.0 };
                let (x, z) = (events::tile_to_local(x, at.column), events::tile_to_local(z, at.row));
                // A little above the height: the ground of the level where the character stands, not a roof.
                self.pick(Vec3::new(x, from + 2.0 * TILE, z), Vec3::NEG_Y, true).map(|hit| hit.point.y).or_else(|| self.ground_at(x, z)).unwrap_or(0.0)
            };
            scene(&ground)
        };
        const NEAR: f32 = 4.0;
        const FAR: f32 = 60_000.0;
        let matrix = match shot {
            Some(shot) => {
                let (eye, target) = (Vec3::from(shot.eye) - shift, Vec3::from(shot.target) - shift);
                Mat4::perspective_rh(shot.field.clamp(5.0, 120.0).to_radians(), rect.width() / rect.height().max(1.0), NEAR, FAR) * Mat4::look_at_rh(eye, target, Vec3::from(shot.up))
            }
            None => self.view_matrix(rect),
        };
        self.draw_actors();
        self.seen = Some((matrix, rect));
        ui.painter().rect_filled(rect, 0.0, egui::Color32::from_rgb(30, 35, 52));
        ui.painter().add(egui_wgpu::Callback::new_paint_callback(
            rect,
            SceneCallback { show_characters: true, key: self.key, matrix, visible: self.visible.clone(), direct_v: self.direct_v, show_tiles: false, show_events: false, show_neighbours: self.draws_around() },
        ));
        if let Some(cover) = cover {
            let format = self.state.target_format;
            ui.painter().add(egui_wgpu::Callback::new_paint_callback(rect, CoverCallback { cover, format, near: NEAR, far: FAR }));
        }
        true
    }

    /// Takes the characters of the events away from the graphics card: the picture over the map has them. The doors stay.
    fn draw_actors(&mut self) {
        let characters = std::mem::replace(&mut self.ev.show[3], false);
        let placed = self.placed_meshes();
        self.ev.show[3] = characters;
        let state = self.state.clone();
        let mut renderer = state.renderer.write();
        let Some(gpu) = renderer.callback_resources.get_mut::<Gpus>().and_then(|all| all.0.get_mut(&self.key)) else { return };
        gpu.set_placed_models(&state.device, &state.queue, &placed);
    }

    /// The place of the ground under a point of the last view.
    pub(crate) fn ground_under(&self, at: egui::Pos2) -> Option<(f32, f32, f32)> {
        let (matrix, rect) = self.seen?;
        let block = self.ev.at()?;
        let (x, y) = ((at.x - rect.left()) / rect.width() * 2.0 - 1.0, 1.0 - (at.y - rect.top()) / rect.height() * 2.0);
        let back = matrix.inverse();
        let near = back.project_point3(Vec3::new(x, y, 0.0));
        let far = back.project_point3(Vec3::new(x, y, 1.0));
        let point = self.pick(near, (far - near).normalize(), true)?.point;
        Some((events::local_to_tile(point.x, block.column), point.y, events::local_to_tile(point.z, block.row)))
    }

    /// Who is on the map that is shown.
    pub(crate) fn cast(&mut self) -> Option<Cast> {
        let map = self.current_map()?;
        let now = &self.ev.now;
        let models = &mut self.models;
        let people = now.characters.iter().map(|c| Person { number: c.local_id, model: c.model, pack: models.pack_of(c.model), x: c.x, z: c.z, height: c.height, facing: c.facing, script: c.script, hide_flag: c.hide_flag }).collect();
        let starts = now.triggers.iter().map(|t| (t.id, t.x, t.z)).collect();
        Some(Cast { map, people, starts })
    }
}
