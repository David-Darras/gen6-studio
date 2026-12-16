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

//! An icon of the game on a page, with its buttons: Export (a PNG file), Import (a PNG file of the same size), Edit (the pixel editor) and Reset
//! (the icon of the game). The page gives the pixels and keeps the file; the box draws, asks for the PNG files and says what the user chose.

use crate::theme::color;
use crate::{egui, widget};

/// What the user chose in a [`PictureBox`].
#[derive(Debug, PartialEq, Eq)]
pub enum Choice {
    /// A PNG file to read in place of the picture (its pixels, RGBA, with the size of the picture).
    Import(Vec<u8>),
    /// The user wants the pixel editor: the page opens a [`crate::pixel_editor::PixelEditor`] with the pixels.
    Edit,
    /// The picture of the game is back.
    Reset,
}

/// The state of a box: the texture of the picture that shows.
#[derive(Default)]
pub struct PictureBox {
    texture: Option<(String, egui::TextureHandle)>,
    message: Option<(bool, String)>,
}

/// Writes a picture as a PNG file.
pub fn write_png(path: &std::path::Path, rgba: &[u8], width: usize, height: usize) -> Result<(), String> {
    image::save_buffer(path, rgba, width as u32, height as u32, image::ColorType::Rgba8).map_err(|error| format!("{}: {error}", path.display()))
}

/// Reads a PNG file that must have the size `width` × `height`: its RGBA pixels.
pub fn read_png(path: &std::path::Path, width: usize, height: usize) -> Result<Vec<u8>, String> {
    let image = image::open(path).map_err(|error| format!("{}: {error}", path.display()))?.to_rgba8();
    if image.width() as usize != width || image.height() as usize != height {
        return Err(format!("The picture must have {width} × {height} pixels. This image has {} × {}.", image.width(), image.height()));
    }
    Ok(image.into_raw())
}

impl PictureBox {
    /// Draws the picture (`rgba`, `width` × `height`, shown `scale` times larger) and the three buttons. `key` changes when the pixels change:
    /// it makes the texture again. `file_name` is the name that the export proposes. `changed` is true when the picture is not the one of the
    /// game (Reset is then on). Gives what the user chose.
    pub fn show(&mut self, ui: &mut egui::Ui, key: &str, file_name: &str, rgba: Option<&[u8]>, size: (usize, usize), scale: f32, changed: bool) -> Option<Choice> {
        let mut choice = None;
        ui.horizontal(|ui| {
            match rgba {
                Some(rgba) if rgba.len() == size.0 * size.1 * 4 => {
                    if self.texture.as_ref().map(|(k, _)| k.as_str()) != Some(key) {
                        let image = egui::ColorImage::from_rgba_unmultiplied([size.0, size.1], rgba);
                        let handle = crate::textures::load(ui.ctx(), format!("picture_box/{key}"), image, crate::textures::icon_filter(rgba));
                        self.texture = Some((key.to_string(), handle));
                    }
                    if let Some((_, handle)) = &self.texture {
                        let shown = egui::vec2(size.0 as f32 * scale, size.1 as f32 * scale);
                        let (rect, _) = ui.allocate_exact_size(shown + egui::vec2(8.0, 8.0), egui::Sense::hover());
                        ui.painter().rect_filled(rect, 4.0, egui::Color32::from_gray(0x80));
                        ui.painter().image(handle.id(), rect.shrink(4.0), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                    }
                }
                _ => {
                    ui.label(widget::hint("No picture"));
                }
            }
            ui.vertical(|ui| {
                ui.add_enabled_ui(rgba.is_some(), |ui| {
                    if widget::button(ui, "Export") {
                        if let (Some(rgba), Some(path)) = (rgba, crate::dialog::FileDialog::new().set_file_name(file_name).add_filter("PNG", &["png"]).save_file()) {
                            self.message = Some(match write_png(&path, rgba, size.0, size.1) {
                                Ok(()) => (true, format!("Saved {}.", path.display())),
                                Err(error) => (false, error),
                            });
                        }
                    }
                    if widget::button(ui, "Edit") {
                        choice = Some(Choice::Edit);
                    }
                    if widget::button(ui, "Import") {
                        if let Some(path) = crate::dialog::FileDialog::new().add_filter("PNG", &["png"]).pick_file() {
                            match read_png(&path, size.0, size.1) {
                                Ok(pixels) => {
                                    self.message = Some((true, "The picture is read.".to_string()));
                                    choice = Some(Choice::Import(pixels));
                                }
                                Err(error) => self.message = Some((false, error)),
                            }
                        }
                    }
                });
                ui.add_enabled_ui(changed, |ui| {
                    if widget::button(ui, "Reset") {
                        self.message = Some((true, "The picture of the game is back.".to_string()));
                        choice = Some(Choice::Reset);
                    }
                });
            });
        });
        if let Some((ok, message)) = &self.message {
            ui.label(egui::RichText::new(message).color(if *ok { color::GREEN } else { color::ROSE }).size(13.0));
        }
        choice
    }
}
