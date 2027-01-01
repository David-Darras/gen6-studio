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

//! The panel of the floors: the floor and the edge that the brush puts.

use eframe::egui;
use gen6_ui::widget;

const PREVIEW: usize = 216;

impl super::Viewer {
    /// The picture of the floor, repeated as on three tiles by three.
    fn floor_preview(&mut self, ctx: &egui::Context, index: usize) -> Option<egui::TextureHandle> {
        if self.draw.floor_preview.as_ref().map_or(true, |p| p.0 != index) {
            let floor = &crate::editor::floors()[index];
            let handle = self.take_picture(floor.picture).ok().and_then(|()| self.textures.get(floor.picture)).map(|t| {
                let scale = 3.0 / floor.repeat / PREVIEW as f32;
                let mut pixels = Vec::with_capacity(PREVIEW * PREVIEW * 4);
                for y in 0..PREVIEW {
                    for x in 0..PREVIEW {
                        let tx = ((x as f32 * scale).fract() * t.width as f32) as usize;
                        let ty = ((y as f32 * scale).fract() * t.height as f32) as usize;
                        pixels.extend_from_slice(&t.rgba[(ty * t.width + tx) * 4..][..3]);
                        pixels.push(255);
                    }
                }
                let image = egui::ColorImage::from_rgba_unmultiplied([PREVIEW, PREVIEW], &pixels);
                gen6_ui::textures::load(ctx, "floor_preview".to_string(), image, egui::TextureOptions::LINEAR)
            });
            self.draw.floor_preview = Some((index, handle));
        }
        self.draw.floor_preview.as_ref()?.1.clone()
    }

    pub(super) fn floor_ui(&mut self, ui: &mut egui::Ui) {
        let floors = crate::editor::floors();
        let all: Vec<usize> = (0..floors.len()).collect();
        let mut index = self.draw.floor.min(floors.len() - 1);
        ui.label(egui::RichText::new("Floor").weak());
        let combo = gen6_ui::menu::ComboBox::from_id_salt("floor").selected_text(floors[index].name).width(200.0).show_ui(ui, |ui| {
            for &i in &all {
                widget::menu_value(ui, &mut index, i, floors[i].name);
            }
        });
        gen6_ui::focus::combo_arrows(ui, &combo.response.on_hover_text("The floor that the brush puts"), &mut index, &all);
        self.draw.floor = index;
        if let Some(preview) = self.floor_preview(ui.ctx(), index) {
            ui.image((preview.id(), egui::vec2(PREVIEW as f32, PREVIEW as f32))).on_hover_text("Three tiles by three");
        }
        ui.label(egui::RichText::new("Edge").weak());
        let edges = crate::editor::Edge::ALL;
        let mut edge = self.draw.edge;
        let combo = gen6_ui::menu::ComboBox::from_id_salt("floor_edge").selected_text(edge.name()).width(200.0).show_ui(ui, |ui| {
            for &value in edges {
                widget::menu_value(ui, &mut edge, value, value.name());
            }
        });
        gen6_ui::focus::combo_arrows(ui, &combo.response.on_hover_text("What goes along the sides of the floor"), &mut edge, edges);
        self.draw.edge = edge;
        widget::help(ui, "Draw the tiles: the corners become round. The eraser takes the floor away. A floor has one edge in a map: the last one that you used.");
    }
}
