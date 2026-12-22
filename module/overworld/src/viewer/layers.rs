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

//! What the 3D view shows: the "View" button of its bar, with a key for each layer. The grid, the kinds of the tiles and the
//! walls are drawn over the map, in every tool.

use eframe::egui;
use gen6_ui::widget;
use glam::{Vec3, Vec4};

use super::{tile_style, Viewer, BLOCK_HALF, TILE, TILE_LIFT};

/// The layers, with their names and their keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Layer {
    Grid,
    Kinds,
    Walls,
    Events,
    Cameras,
    Minimap,
}

pub(super) const LAYERS: &[(Layer, &str, &str, egui::Key)] = &[
    (Layer::Grid, "Grid", "5", egui::Key::Num5),
    (Layer::Kinds, "Tile kinds", "6", egui::Key::Num6),
    (Layer::Walls, "Walls", "7", egui::Key::Num7),
    (Layer::Events, "Events", "8", egui::Key::Num8),
    (Layer::Cameras, "Camera zones", "9", egui::Key::Num9),
    (Layer::Minimap, "Minimap", "0", egui::Key::Num0),
];

/// The layers of the view that are its own (the camera zones and the small map keep theirs).
#[derive(Default)]
pub(super) struct Layers {
    pub(super) grid: bool,
    pub(super) kinds: bool,
    pub(super) walls: bool,
    pub(super) no_events: bool,
    /// The boxes of the layers are shown.
    pub(super) open: bool,
}

/// The boxes of the layers, under the button "View". Gives the layer whose box was changed.
pub(super) fn boxes(ui: &mut egui::Ui, shown: impl Fn(Layer) -> bool) -> Option<Layer> {
    let mut changed = None;
    for &(layer, name, key, _) in LAYERS {
        let mut on = shown(layer);
        if widget::checkbox(ui, &mut on, &format!("{name}  ({key})")).changed() {
            changed = Some(layer);
        }
    }
    changed
}

impl Viewer {
    pub(super) fn layer_shown(&self, layer: Layer) -> bool {
        match layer {
            Layer::Grid => self.layers.grid,
            Layer::Kinds => self.layers.kinds,
            Layer::Walls => self.layers.walls,
            Layer::Events => !self.layers.no_events,
            Layer::Cameras => self.cameras.shown,
            Layer::Minimap => self.minimap.shown,
        }
    }

    pub(super) fn toggle_layer(&mut self, layer: Layer) {
        let value = match layer {
            Layer::Grid => &mut self.layers.grid,
            Layer::Kinds => &mut self.layers.kinds,
            Layer::Walls => &mut self.layers.walls,
            Layer::Events => &mut self.layers.no_events,
            Layer::Cameras => &mut self.cameras.shown,
            Layer::Minimap => &mut self.minimap.shown,
        };
        *value = !*value;
    }

    /// The window of the boxes, at the top of the 3D view.
    pub(super) fn layers_window(&mut self, ctx: &egui::Context, rect: egui::Rect) {
        if !self.layers.open {
            return;
        }
        let mut chosen = None;
        egui::Area::new(egui::Id::new("view_layers")).fixed_pos(rect.left_top() + egui::vec2(12.0, 12.0)).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| chosen = boxes(ui, |layer| self.layer_shown(layer)));
        });
        if let Some(layer) = chosen {
            self.toggle_layer(layer);
        }
    }

    /// The tile kinds, the walls and the grid of the open block.
    pub(super) fn layers_overlay(&mut self, painter: &egui::Painter, rect: egui::Rect) {
        let Layers { grid: lines, kinds, walls, .. } = self.layers;
        if !(lines || kinds || walls) {
            return;
        }
        let grid = self.editor.grid();
        let matrix = self.matrix;
        let painter = painter.with_clip_rect(rect);
        // (Two copies: the heights are read with the whole viewer.)
        let tiles = self.editor.tiles.clone();
        let heights = self.draw_heights().to_vec();
        let point = |i: usize, j: usize| {
            let y = heights.get(j * (grid.0 + 1) + i).copied().unwrap_or(0.0) + TILE_LIFT;
            let p = matrix * Vec4::from((Vec3::new(-BLOCK_HALF + TILE * i as f32, y, -BLOCK_HALF + TILE * j as f32), 1.0));
            (p.w > 0.0).then(|| egui::pos2(rect.center().x + p.x / p.w * rect.width() / 2.0, rect.center().y - p.y / p.w * rect.height() / 2.0))
        };
        if kinds || walls {
            for (index, &kind) in tiles.iter().enumerate() {
                let wall = kind >> 24 == 1;
                // The free tiles stay clear.
                if kind >> 24 == 0 || !(kinds || (walls && wall)) {
                    continue;
                }
                let (column, row) = (index % grid.0, index / grid.0);
                let corners = [(column, row), (column + 1, row), (column + 1, row + 1), (column, row + 1)];
                let points: Vec<egui::Pos2> = corners.iter().filter_map(|&(i, j)| point(i, j)).collect();
                if points.len() == 4 {
                    let [r, g, b, a] = tile_style(kind).1;
                    painter.add(egui::Shape::convex_polygon(points, egui::Color32::from_rgba_unmultiplied(r, g, b, a), egui::Stroke::NONE));
                }
            }
        }
        if lines {
            let stroke = egui::Stroke::new(1.0_f32, egui::Color32::from_white_alpha(90));
            for row in 0..=grid.1 {
                painter.add(egui::Shape::line((0..=grid.0).filter_map(|i| point(i, row)).collect(), stroke));
            }
            for column in 0..=grid.0 {
                painter.add(egui::Shape::line((0..=grid.1).filter_map(|j| point(column, j)).collect(), stroke));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The boxes are used with the keys only.
    #[test]
    fn a_layer_is_chosen_with_the_keys() {
        let ctx = egui::Context::default();
        let press = |key: Option<(egui::Modifiers, egui::Key)>| {
            let mut input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 400.0))), ..Default::default() };
            if let Some((modifiers, key)) = key {
                input.modifiers = modifiers;
                input.events.push(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers });
            }
            let mut chosen = None;
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    widget::set_page_focus(ctx, true);
                    widget::update_navigation(ui);
                    chosen = boxes(ui, |_| false);
                });
            });
            chosen
        };
        let key = |modifiers, k| {
            let chosen = press(Some((modifiers, k)));
            press(None).or(chosen)
        };
        press(None);
        press(None);
        assert_eq!(key(egui::Modifiers::NONE, egui::Key::Space), Some(Layer::Grid));
        key(egui::Modifiers::CTRL, egui::Key::ArrowDown);
        assert_eq!(key(egui::Modifiers::NONE, egui::Key::Space), Some(Layer::Kinds));
    }
}
