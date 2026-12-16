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

//! The properties of the pane that is chosen: what the pane is (place, size, opacity), and what it shows (the colors of its corners,
//! its material, its image, its text, its window).

use super::{Action, Open};
use crate::bclyt::Kind;
use sango_ui::{egui, focus, widget};

const WIDE: std::ops::RangeInclusive<f32> = -100000.0..=100000.0;

/// A line with a label and some decimal numbers.
fn numbers(ui: &mut egui::Ui, label: &str, values: &mut [f32], names: &[&str], step: f32) {
    ui.horizontal(|ui| {
        ui.label(label);
        for (v, name) in values.iter_mut().zip(names) {
            if !name.is_empty() {
                ui.label(widget::hint(name));
            }
            widget::decimal(ui, v, step, WIDE);
        }
    });
}

/// A color with its opacity: the picker and the code `#RRGGBB`, then the opacity from 0 to 255. A value changes only when the user
/// changes it.
fn edit_color(ui: &mut egui::Ui, c: &mut [u8; 4]) {
    let id = ui.next_auto_id();
    let mut rgb = [c[0], c[1], c[2]];
    if widget::color_edit(ui, id, &mut rgb) {
        c[..3].copy_from_slice(&rgb);
    }
    ui.label(widget::hint("opacity"));
    let mut opacity = i32::from(c[3]);
    if widget::value_bar_sized(ui, &mut opacity, 0, 255, 70.0) {
        c[3] = opacity as u8;
    }
}

/// A color with its opacity: one button that opens the picker, and the four numbers.
fn color_button(ui: &mut egui::Ui, label: &str, c: &mut [u8; 4]) {
    ui.horizontal(|ui| {
        ui.label(label);
        edit_color(ui, c);
    });
}

/// A menu of names that the keys reach.
fn menu(ui: &mut egui::Ui, id: &str, label: &str, value: &mut usize, names: &[String]) -> bool {
    let current = names.get(*value).map_or_else(|| sango_ui::picker::numbered(*value, names.len(), "Unknown"), |name| sango_ui::picker::numbered(*value, names.len(), name));
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(label);
        let combo = sango_ui::menu::ComboBox::from_id_salt(id).selected_text(current).width(200.0).show_ui(ui, |ui| {
            egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                for (i, name) in names.iter().enumerate() {
                    if sango_ui::widget::menu_row(ui, *value == i, sango_ui::picker::numbered(i, names.len(), name)).clicked() {
                        *value = i;
                        changed = true;
                    }
                }
            });
        });
        let all: Vec<usize> = (0..names.len()).collect();
        changed |= focus::combo_arrows(ui, &combo.response, value, &all);
    });
    changed
}

/// What every pane has: it is seen or not, where it is, how big, how turned, how opaque.
pub(super) fn pane(ui: &mut egui::Ui, open: &mut Open, b: usize) {
    let mut visible = open.layout.visible(b);
    if widget::checkbox(ui, &mut visible, "Visible").changed() {
        open.layout.set_visible(b, visible);
    }
    let mut inherits = open.layout.influenced_alpha(b);
    if widget::checkbox(ui, &mut inherits, "The opacity of the parent counts").on_hover_text("When it is on, this pane is as transparent as its parent too.").changed() {
        open.layout.set_influenced_alpha(b, inherits);
    }
    let mut pos = open.layout.position(b);
    numbers(ui, "Position", &mut pos, &["x", "y", "z"], 0.5);
    open.layout.set_position(b, pos);
    let mut size = open.layout.size(b);
    numbers(ui, "Size", &mut size, &["w", "h"], 0.5);
    open.layout.set_size(b, size);
    let mut scale = open.layout.scale(b);
    numbers(ui, "Scale", &mut scale, &["x", "y"], 0.01);
    open.layout.set_scale(b, scale);
    let mut rot = open.layout.rotation(b);
    numbers(ui, "Turn (degrees)", &mut rot, &["x", "y", "z"], 0.5);
    open.layout.set_rotation(b, rot);
    let mut alpha = open.layout.alpha(b) as i32;
    ui.horizontal(|ui| {
        ui.label("Opacity");
        if widget::value_bar(ui, &mut alpha, 0, 255) {
            open.layout.set_alpha(b, alpha as u8);
        }
        ui.label(widget::hint(&format!("{} %", (alpha as f32 / 2.55).round())));
    });
    let (c, r) = open.layout.origin(b);
    ui.horizontal(|ui| {
        ui.label("Origin");
        egui::Grid::new("origin_grid").spacing([2.0, 2.0]).show(ui, |ui| {
            for row in 0..3u8 {
                for column in 0..3u8 {
                    if ui.selectable_label(c == column && r == row, "•").clicked() && !(c == column && r == row) {
                        open.layout.set_origin(b, column, row);
                    }
                }
                ui.end_row();
            }
        });
    });
}

/// The four corners of a picture or of the content of a window, in a square of buttons.
fn corners(ui: &mut egui::Ui, colors: &mut [[u8; 4]; 4]) {
    ui.label(widget::hint("The colors of the corners are multiplied with the image. The opacity of a corner goes with it."));
    egui::Grid::new(ui.next_auto_id()).num_columns(2).spacing([14.0, 4.0]).show(ui, |ui| {
        for (row, names) in [["top left", "top right"], ["bottom left", "bottom right"]].iter().enumerate() {
            for (column, name) in names.iter().enumerate() {
                let k = row * 2 + column;
                ui.horizontal(|ui| {
                    edit_color(ui, &mut colors[k]);
                    ui.label(widget::hint(name));
                });
            }
            ui.end_row();
        }
    });
    ui.horizontal(|ui| {
        if widget::button(ui, "Same color everywhere") {
            let first = colors[0];
            *colors = [first; 4];
        }
        if widget::button(ui, "Top color to the bottom") {
            colors[2] = colors[0];
            colors[3] = colors[1];
        }
    });
}

/// How many panes use the material.
fn users(open: &Open, material: usize) -> usize {
    open.layout.nodes().iter().filter(|n| open.layout.material_index(n.block) == Some(material) || open.layout.window_material(n.block) == Some(material)).count()
}

/// A material: its colors, its image, the way the image goes outside of the pane, the matrix of the image.
fn material(ui: &mut egui::Ui, open: &mut Open, m: usize, action: &mut Option<Action>) {
    let shared = users(open, m);
    ui.label(egui::RichText::new(format!("Material {}", open.layout.material_name(m))).strong());
    if shared > 1 {
        ui.label(widget::hint(&format!("{shared} panes use this material: they all change.")));
    }
    let mut colors = open.layout.material_colors(m);
    ui.label(widget::hint("The pixels of the image go from the black to the white. A white that is not white gives the color to the image."));
    color_button(ui, "Black", &mut colors[0]);
    color_button(ui, "White", &mut colors[1]);
    egui::CollapsingHeader::new("Constant colors").id_salt(("constants", m)).default_open(false).show(ui, |ui| {
        ui.label(widget::hint("Only the blending stages of the material use them."));
        for k in 2..7 {
            color_button(ui, &format!("Color {}", k - 2), &mut colors[k]);
        }
    });
    for (k, c) in colors.iter().enumerate() {
        open.layout.set_material_color(m, k, *c);
    }
    let (maps, srts, stages) = open.layout.material_counts(m);
    if stages > 0 {
        ui.label(widget::hint(&format!("This material has {stages} blending stage(s): the screen shows the plain mix of the image and the colors.")));
    }
    if maps == 0 {
        ui.label(widget::hint("This material has no image: it is the color only."));
        return;
    }
    let images = open.layout.textures();
    let current = open.layout.materials().get(m).and_then(|x| x.texture).unwrap_or(0);
    let mut chosen = current;
    if menu(ui, "image_menu", "Image", &mut chosen, &images) && chosen != current {
        open.layout.set_material_texture(m, chosen);
    }
    if let Some(name) = images.get(chosen).cloned() {
        let wrap = open.layout.materials().get(m).map(|x| x.wrap).unwrap_or((0, 0));
        if let Some(handle) = open.texture(ui.ctx(), &name, wrap) {
            let size = handle.size_vec2();
            let scale = (160.0 / size.x.max(size.y)).min(2.0);
            ui.add(egui::Image::new((handle.id(), size * scale)));
        } else {
            ui.label(widget::hint("The game gives this image while it runs, or its format is not drawn yet."));
        }
        ui.horizontal(|ui| {
            if widget::button(ui, "Export") {
                *action = Some(Action::ExportImage(name.clone()));
            }
            if widget::button(ui, "Import") {
                *action = Some(Action::ReplaceImage(name.clone()));
            }
        });
        ui.label(widget::hint("Export writes the image as a PNG file, Import reads one. Every pane that uses this image changes."));
    }
    let wraps = ["Stops at the edge".to_string(), "Repeats".to_string(), "Repeats mirrored".to_string()];
    let (mut wx, mut wy) = open.layout.materials().get(m).map(|x| (x.wrap.0 as usize, x.wrap.1 as usize)).unwrap_or((0, 0));
    let (before_x, before_y) = (wx, wy);
    menu(ui, "wrap_x", "Horizontally", &mut wx, &wraps);
    menu(ui, "wrap_y", "Vertically", &mut wy, &wraps);
    if (wx, wy) != (before_x, before_y) {
        open.layout.set_material_wrap(m, (wx.min(2) as u8, wy.min(2) as u8));
        open.forget_textures(None);
    }
    if srts >= 1 {
        let mut srt = open.layout.materials().get(m).and_then(|x| x.srt).unwrap_or([0.0, 0.0, 0.0, 1.0, 1.0]);
        numbers(ui, "Image move", &mut srt[0..2], &["x", "y"], 0.01);
        numbers(ui, "Image turn", &mut srt[2..3], &[""], 0.5);
        numbers(ui, "Image scale", &mut srt[3..5], &["x", "y"], 0.01);
        open.layout.set_material_srt(m, srt);
    }
}

pub(super) fn picture(ui: &mut egui::Ui, open: &mut Open, b: usize, action: &mut Option<Action>) {
    ui.separator();
    ui.label(widget::title("Corners"));
    let mut colors = open.layout.corner_colors(b);
    corners(ui, &mut colors);
    open.layout.set_corner_colors(b, colors);
    if open.layout.has_corner_uvs(b) {
        egui::CollapsingHeader::new("Which part of the image").id_salt(("uvs", b)).default_open(false).show(ui, |ui| {
            ui.label(widget::hint("0 is the left or top edge of the image, 1 the right or bottom edge."));
            let mut uvs = open.layout.corner_uvs(b);
            for (k, name) in ["top left", "top right", "bottom left", "bottom right"].iter().enumerate() {
                numbers(ui, name, &mut uvs[k], &["u", "v"], 0.01);
            }
            open.layout.set_corner_uvs(b, uvs);
        });
    }
    ui.separator();
    match open.layout.material_index(b) {
        Some(m) if m < open.layout.material_count() => material(ui, open, m, action),
        _ => {
            ui.label(widget::hint("This picture has no material."));
        }
    }
}

pub(super) fn text(ui: &mut egui::Ui, open: &mut Open, b: usize) {
    ui.separator();
    ui.label(widget::title("Text"));
    let mut text = open.layout.text(b);
    let room = open.layout.text_capacity(b);
    ui.horizontal(|ui| {
        ui.label("Text");
        if sango_ui::game_text::edit_plain(ui, ("layout_text", b), &mut text, 200.0, Some(room)) {
            open.layout.set_text(b, &text);
        }
    });
    ui.label(widget::hint(&format!("The game replaces this text while it runs, and keeps room for {room} characters.")));
    let mut size = open.layout.font_size(b);
    numbers(ui, "Character size", &mut size, &["w", "h"], 0.1);
    open.layout.set_font_size(b, size);
    let mut spacing = open.layout.text_spacing(b);
    numbers(ui, "Space", &mut spacing, &["characters", "lines"], 0.1);
    open.layout.set_text_spacing(b, spacing);
    let mut colors = open.layout.text_colors(b);
    color_button(ui, "Top color", &mut colors[0]);
    color_button(ui, "Bottom color", &mut colors[1]);
    open.layout.set_text_colors(b, colors);
    let aligns = ["Left".to_string(), "Center".to_string(), "Right".to_string(), "Justified".to_string(), "The game decides".to_string()];
    let mut align = open.layout.text_align(b) as usize;
    if menu(ui, "text_align", "Alignment", &mut align, &aligns) {
        open.layout.set_text_align(b, align as u8);
    }
}

pub(super) fn window(ui: &mut egui::Ui, open: &mut Open, b: usize, action: &mut Option<Action>) {
    ui.separator();
    ui.label(widget::title("Window"));
    let mut inflation = open.layout.window_inflation(b);
    numbers(ui, "Content grows", &mut inflation[0..2], &["left", "right"], 0.5);
    numbers(ui, "", &mut inflation[2..4], &["top", "bottom"], 0.5);
    open.layout.set_window_inflation(b, inflation);
    let mut colors = open.layout.window_colors(b);
    corners(ui, &mut colors);
    open.layout.set_window_colors(b, colors);
    if let Some(m) = open.layout.window_material(b).filter(|&m| m < open.layout.material_count()) {
        ui.separator();
        material(ui, open, m, action);
    }
    let frames = open.layout.window_frame_materials(b);
    if !frames.is_empty() {
        ui.label(widget::hint(&format!("The window has {} frame pieces (materials: {}). The screen draws the content only.", frames.len(), frames.iter().map(|m| open.layout.material_name(*m)).collect::<Vec<_>>().join(", "))));
    }
}

/// The part of the panel that depends on the kind of the pane.
pub(super) fn of_kind(ui: &mut egui::Ui, open: &mut Open, b: usize, kind: Kind, action: &mut Option<Action>) {
    match kind {
        Kind::Picture => picture(ui, open, b, action),
        Kind::Text => text(ui, open, b),
        Kind::Window => window(ui, open, b, action),
        _ => {}
    }
}
