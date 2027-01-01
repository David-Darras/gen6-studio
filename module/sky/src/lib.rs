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


//! The page Sky: the colors and the pictures of the sky.
//!
//! The sky is a 3D box around the camera, and the maps and the battles use the same one. Its color comes from one small picture (see
//! [`picture`]): the page changes this picture, for the four moments of the day. The clouds and the stars are pictures too: the page saves
//! and replaces each one. The sky is in three files of one archive; a changed file goes on the SD card (`sky/<number>.bin`), and the plugin
//! reads it in place of the file of the game.
//!
//! X and Y have no picture of the color: the game takes the color of the sky and of the horizon from its code. The page writes these
//! colors in `sky/colors.bin` (see [`XyColors`]), and the plugin reads it when the game starts. The pictures of the sun, of the clouds,
//! of the stars and of the moon are files, as on Alpha Sapphire.

pub mod picture;

use gen6_core::{Garc, SdCard};
use gen6_ui::theme::color;
use gen6_ui::{egui, widget, Module, Session};
use picture::{HEIGHT, HEIGHTS, MOMENTS, WIDTH};

/// The archive of the sky.
const ARCHIVE: usize = 10;
/// The files of the sky: the models that all the skies share, then the pictures of the usual sky, then the ones of the starry sky.
const FILES: &[usize] = &[0, 1, 2];
/// The same for X and Y, with the file of the moon.
const FILES_X_Y: &[usize] = &[0, 1, 2, 5];

/// The files of the sky of the open game.
fn files() -> &'static [usize] {
    if is_x_y() {
        FILES_X_Y
    } else {
        FILES
    }
}

fn is_x_y() -> bool {
    gen6_core::game::Game::current().is_x_y()
}

/// The file of the colors of X and Y on the SD card.
const COLORS_FILE: &str = "sky/colors.bin";

/// The colors of the sky of X and Y: for the night, the morning, the day and the evening, the color of the sky then the color of the
/// horizon. The file of the SD card has these 24 bytes.
type XyColors = [[[u8; 3]; 2]; 4];

/// The colors that the game has in its code.
const GAME_COLORS: XyColors = [
    [[0, 26, 64], [128, 128, 128]],
    [[153, 219, 227], [255, 255, 255]],
    [[26, 89, 191], [255, 255, 255]],
    [[222, 133, 107], [255, 255, 255]],
];

/// The moments of [`XyColors`], in the order of the page.
const XY_MOMENTS: [(&str, usize); 4] = [("Morning", 1), ("Day", 2), ("Evening", 3), ("Night", 0)];

fn colors_from(bytes: &[u8]) -> Option<XyColors> {
    (bytes.len() == 24).then(|| std::array::from_fn(|m| std::array::from_fn(|part| std::array::from_fn(|c| bytes[m * 6 + part * 3 + c]))))
}

fn colors_bytes(colors: &XyColors) -> Vec<u8> {
    colors.iter().flatten().flatten().copied().collect()
}
/// The picture of the color of the sky, in the file 0.
const PICTURE: &str = "sky_test";

/// The name of a picture in the game, and its name on the page.
const NAMES: &[(&str, &str)] = &[
    ("hare_kumo_yoko", "Clouds around"),
    ("kumo_yoko_a1", "Small clouds 1"),
    ("kumo_yoko_a2", "Small clouds 2"),
    ("hare_kumo_ue", "Clouds above"),
    ("kumori_ue", "Cloudy above"),
    ("hare_kumo_oh_ame", "Heavy rain clouds"),
    ("hare_kumo_oh_hideri", "Harsh sun clouds"),
    ("star", "Star"),
    ("hosizora_01", "Starry sky"),
    ("hosizora_b", "Starry sky glow"),
    ("nagare_00", "Shooting star"),
    // X and Y.
    ("taiyou_asa", "Morning sun"),
    ("taiyou_hiru", "Day sun"),
    ("taiyou_yoru", "Evening sun"),
    ("horizon", "Horizon glow"),
    ("yoru_tenkyu", "Night sky"),
    ("yoru2_tenkyu", "Starry night sky"),
    ("tuki01", "Moon"),
];

/// The file of the SD card of a file of the sky.
fn sd_file(file: usize) -> String {
    format!("sky/{file}.bin")
}

/// The number of parts of a file: a file that is not a pack (the moon) is one part.
fn part_count(pack: &[u8]) -> usize {
    match pack.get(..4) {
        Some([b'S', b'B', a, b]) => u16::from_le_bytes([*a, *b]) as usize,
        _ => 1,
    }
}

/// The start and the end of a part of a file.
fn part_of(pack: &[u8], part: usize) -> Option<(usize, usize)> {
    if pack.get(..2) != Some(b"SB") {
        return (part == 0).then_some((0, pack.len()));
    }
    let at = |n: usize| pack.get(4 + 4 * n..8 + 4 * n).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let (start, end) = (at(part)?, at(part + 1)?);
    (start < end && end <= pack.len()).then_some((start, end))
}

/// Turns a picture upside down: the picture of a 3D model starts from the bottom row.
fn flip_rows(rgba: &[u8], width: usize) -> Vec<u8> {
    rgba.chunks(width * 4).rev().flatten().copied().collect()
}

/// A picture of the sky.
struct Picture {
    name: String,
    /// Where the picture is: the file and the part. The two packs of the clouds have the same pictures.
    places: Vec<(usize, usize)>,
    width: usize,
    height: usize,
    /// The picture with its top row first.
    rgba: Vec<u8>,
}

/// The pictures of the files. A picture that two packs have is listed once.
fn read_pictures(packs: &[Vec<u8>]) -> Result<Vec<Picture>, String> {
    let mut list: Vec<Picture> = Vec::new();
    for (file, pack) in packs.iter().enumerate() {
        for part in 0..part_count(pack) {
            let Some((start, end)) = part_of(pack, part) else { continue };
            let Ok(textures) = gen6_core::model::parse_textures(&pack[start..end]) else { continue };
            for texture in textures {
                // The 8 x 8 pictures are empty places.
                if texture.width <= 8 {
                    continue;
                }
                match list.iter_mut().find(|p| p.name == texture.name) {
                    Some(picture) => picture.places.push((file, part)),
                    None => list.push(Picture { rgba: flip_rows(&texture.rgba, texture.width), name: texture.name, places: vec![(file, part)], width: texture.width, height: texture.height }),
                }
            }
        }
    }
    if !is_x_y() && !list.iter().any(|p| p.name == PICTURE && p.width == WIDTH && p.height == HEIGHT) {
        return Err("The picture of the color of the sky is not in the file.".to_string());
    }
    Ok(list)
}

/// Puts a picture in each pack that has it. Gives the files that were changed.
fn put_picture(packs: &mut [Vec<u8>], picture: &Picture) -> Result<Vec<usize>, String> {
    let mut files = Vec::new();
    for &(file, part) in &picture.places {
        let (start, end) = part_of(&packs[file], part).ok_or("The picture is not in the file.")?;
        let new = gen6_core::model::replace_texture(&packs[file][start..end], &picture.name, &flip_rows(&picture.rgba, picture.width))?;
        if new.len() != end - start {
            return Err("The new picture has another size.".to_string());
        }
        packs[file][start..end].copy_from_slice(&new);
        files.push(file);
    }
    Ok(files)
}

/// The open sky.
struct Open {
    /// The dump and the SD card that the sky was read from.
    made_for: String,
    /// The files of the game, not compressed.
    game: Vec<Vec<u8>>,
    /// The files as they are on the page.
    packs: Vec<Vec<u8>>,
    pictures: Vec<Picture>,
    /// The colors of X and Y.
    colors: XyColors,
}

impl Open {
    /// The place of the picture of the color of the sky.
    fn color(&self) -> usize {
        self.pictures.iter().position(|p| p.name == PICTURE).unwrap_or(0)
    }
}

/// The page Sky.
#[derive(Default)]
pub struct SkyPage {
    open: Option<Open>,
    textures: Vec<egui::TextureHandle>,
    retired: gen6_ui::retired::Retired,
    /// The pictures that are not in the files of the SD card yet.
    changed: Vec<usize>,
    status: Option<(bool, String)>,
}

impl SkyPage {
    fn read(session: &Session) -> Result<Open, String> {
        let dump = session.dump.as_ref().ok_or("Choose the dump of the game on the Home page.")?;
        let garc = Garc::open(&dump.archive(ARCHIVE))?;
        let (mut game, mut packs) = (Vec::new(), Vec::new());
        for &file in files() {
            let bytes = garc.first_file_decompressed(file).ok_or("The sky is not in the dump.")?;
            let own = session.sd.as_ref().and_then(|sd| sd.read(&sd_file(file))).and_then(|b| gen6_core::lz::decompress(&b).ok()).filter(|b| b.len() == bytes.len());
            packs.push(own.unwrap_or_else(|| bytes.clone()));
            game.push(bytes);
        }
        let pictures = read_pictures(&packs)?;
        let colors = session.sd.as_ref().and_then(|sd| sd.read(COLORS_FILE)).and_then(|b| colors_from(&b)).unwrap_or(GAME_COLORS);
        Ok(Open { made_for: Self::stamp(session), game, packs, pictures, colors })
    }

    fn stamp(session: &Session) -> String {
        let sizes: Vec<_> = files().iter().map(|&file| session.sd.as_ref().and_then(|sd| sd.read(&sd_file(file))).map(|b| b.len())).collect();
        let colors = session.sd.as_ref().and_then(|sd| sd.read(COLORS_FILE));
        format!("{:?} {sizes:?} {colors:?}", session.dump.as_ref().map(|d| d.archive(ARCHIVE)))
    }

    /// Makes the files of the SD card from the changed pictures. A file that is the one of the game again is removed.
    fn write(&mut self, sd: &SdCard) {
        let Some(open) = &mut self.open else { return };
        let result = (|| -> Result<(), String> {
            let mut slots = Vec::new();
            for &at in &self.changed {
                slots.extend(put_picture(&mut open.packs, &open.pictures[at])?);
            }
            slots.sort_unstable();
            slots.dedup();
            for slot in slots {
                let file = sd_file(files()[slot]);
                if open.packs[slot] == open.game[slot] {
                    sd.remove(&file)?;
                } else {
                    sd.write(&file, &gen6_core::lz::compress_lz11(&open.packs[slot]))?;
                }
            }
            Ok(())
        })();
        self.status = result.err().map(|message| (false, message));
        self.changed.clear();
    }

    /// Makes the file of the colors of X and Y. The colors of the game need no file.
    fn write_colors(&mut self, sd: &SdCard) {
        let Some(open) = &self.open else { return };
        let result = if open.colors == GAME_COLORS { sd.remove(COLORS_FILE).map(|_| ()) } else { sd.write(COLORS_FILE, &colors_bytes(&open.colors)).map(|_| ()) };
        self.status = result.err().map(|message| (false, message));
    }

    fn change(&mut self, at: usize) {
        if !self.changed.contains(&at) {
            self.changed.push(at);
        }
    }

    fn show_picture(&mut self, ctx: &egui::Context, at: usize) {
        let Some(picture) = self.open.as_ref().and_then(|open| open.pictures.get(at)) else { return };
        let image = egui::ColorImage::from_rgba_unmultiplied([picture.width, picture.height], &picture.rgba);
        let handle = gen6_ui::textures::load(ctx, format!("sky/{}", picture.name), image, egui::TextureOptions::LINEAR);
        match self.textures.get_mut(at) {
            Some(old) => self.retired.keep(std::mem::replace(old, handle)),
            None => self.textures.push(handle),
        }
    }

    /// Reads the sky again.
    fn reload(&mut self, ctx: &egui::Context, session: &Session) -> Result<(), String> {
        self.open = Some(Self::read(session)?);
        for old in self.textures.drain(..) {
            self.retired.keep(old);
        }
        for at in 0..self.open.as_ref().map_or(0, |open| open.pictures.len()) {
            self.show_picture(ctx, at);
        }
        Ok(())
    }

    fn export(&mut self, at: usize) {
        let Some(picture) = self.open.as_ref().and_then(|open| open.pictures.get(at)) else { return };
        let Some(path) = gen6_ui::dialog::FileDialog::new().set_file_name(format!("{}.png", picture.name)).add_filter("PNG picture", &["png"]).save_file() else { return };
        let result = image::RgbaImage::from_raw(picture.width as u32, picture.height as u32, picture.rgba.clone()).ok_or("Bad picture.".to_string()).and_then(|img| img.save(&path).map_err(|e| e.to_string()));
        self.status = Some(match result {
            Ok(()) => (true, format!("Saved {}.", path.display())),
            Err(message) => (false, message),
        });
    }

    fn import(&mut self, ctx: &egui::Context, at: usize) {
        let Some(path) = gen6_ui::dialog::FileDialog::new().add_filter("PNG picture", &["png"]).pick_file() else { return };
        let Some(picture) = self.open.as_mut().and_then(|open| open.pictures.get_mut(at)) else { return };
        match image::open(&path).map_err(|e| e.to_string()) {
            Ok(new) if new.width() as usize == picture.width && new.height() as usize == picture.height => {
                picture.rgba = new.to_rgba8().into_raw();
                self.change(at);
                self.show_picture(ctx, at);
            }
            Ok(new) => self.status = Some((false, format!("The picture must be {} x {} pixels, not {} x {}.", picture.width, picture.height, new.width(), new.height()))),
            Err(message) => self.status = Some((false, message)),
        }
    }

    /// The clouds and the stars, with a button to save and a button to replace each one. Gives the one that was asked to be saved and the
    /// one that was asked to be replaced.
    fn pictures_grid(&self, ui: &mut egui::Ui, columns: usize, can_import: bool) -> (Option<usize>, Option<usize>) {
        let (mut export, mut import) = (None, None);
        let Some(open) = &self.open else { return (None, None) };
        egui::Grid::new("sky_pictures").num_columns(columns).spacing(egui::vec2(12.0, 8.0)).show(ui, |ui| {
            let mut shown = 0;
            for (at, (picture, texture)) in open.pictures.iter().zip(&self.textures).enumerate() {
                if picture.name == PICTURE {
                    continue;
                }
                let name = NAMES.iter().find(|n| n.0 == picture.name).map_or(picture.name.as_str(), |n| n.1);
                ui.horizontal(|ui| {
                    // A dark square: the clouds and the stars are light and see-through.
                    let (square, _) = ui.allocate_exact_size(egui::vec2(64.0, 64.0), egui::Sense::hover());
                    ui.painter().rect_filled(square, 4.0, egui::Color32::from_rgb(40, 50, 90));
                    let size = egui::vec2(picture.width as f32, picture.height as f32);
                    let size = size * (64.0 / size.x.max(size.y));
                    egui::Image::new((texture.id(), size)).paint_at(ui, egui::Rect::from_center_size(square.center(), size));
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(name).strong());
                        // The horizon picture has only a transparency: its color is the one of the table above.
                        let shape = if picture.name == "horizon" { ", shape only" } else { "" };
                        ui.label(widget::hint(&format!("{} x {}{shape}", picture.width, picture.height)));
                        ui.horizontal(|ui| {
                            if widget::button(ui, "Export") {
                                export = Some(at);
                            }
                            if can_import && widget::button(ui, "Import") {
                                import = Some(at);
                            }
                        });
                    });
                });
                shown += 1;
                if shown % columns == 0 {
                    ui.end_row();
                }
            }
        });
        (export, import)
    }
}

impl SkyPage {
    /// The page of X and Y: the colors of the game, then the pictures.
    fn x_y_ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        let has_sd = session.sd.is_some();
        let mut painted = false;
        if let Some(open) = &mut self.open {
            egui::Grid::new("sky_xy_colors").num_columns(3).spacing(egui::vec2(16.0, 8.0)).show(ui, |ui| {
                ui.label("");
                ui.label(egui::RichText::new("Sky").strong());
                ui.label(egui::RichText::new("Horizon").strong());
                ui.end_row();
                for (moment, at) in XY_MOMENTS {
                    ui.label(egui::RichText::new(moment).strong());
                    for (part, rgb) in open.colors[at].iter_mut().enumerate() {
                        painted |= widget::color_edit(ui, ("sky_xy", at, part), rgb);
                    }
                    ui.end_row();
                }
            });
        }
        ui.label(widget::hint("The game reads the colors when it starts. When the weather is cloudy, the sky is the gray one of the game."));
        ui.add_space(12.0);
        ui.label(egui::RichText::new("Sun, moon, clouds and stars").strong());
        let (export, import) = self.pictures_grid(ui, 4, has_sd);
        if let Some(at) = export {
            self.export(at);
        }
        if let Some(at) = import {
            self.import(ui.ctx(), at);
        }
        if let Some(sd) = &session.sd {
            let released = !ui.input(|i| i.pointer.any_down());
            // The colors are 24 bytes: they are written at each change.
            if painted {
                self.write_colors(sd);
            }
            if released && !self.changed.is_empty() {
                self.write(sd);
            }
        }
        if painted || import.is_some() {
            if let Some(open) = &mut self.open {
                open.made_for = Self::stamp(session);
            }
        }
        if !has_sd {
            ui.label(widget::hint("Choose the SD card folder on the Home page to keep a change."));
        }
        if let Some((good, message)) = &self.status {
            ui.label(egui::RichText::new(message).color(if *good { color::GREEN } else { color::ROSE }));
        }
    }
}

impl Module for SkyPage {
    fn title(&self) -> &str {
        "Sky"
    }

    fn icon(&self) -> &str {
        "🌅"
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        self.retired.tick(ui.ctx());
        ui.heading("Sky");
        if session.dump.is_none() {
            widget::missing_card(ui, session.missing().unwrap_or("Choose the dump of the game on the Home page."));
            return;
        }
        if self.open.as_ref().is_none_or(|open| open.made_for != Self::stamp(session)) && self.changed.is_empty() {
            if let Err(message) = self.reload(ui.ctx(), session) {
                widget::missing_card(ui, &message);
                return;
            }
        }
        let has_sd = session.sd.is_some();
        let x_y = is_x_y();
        let own = session.sd.as_ref().is_some_and(|sd| sd.read(COLORS_FILE).filter(|_| x_y).is_some() || files().iter().any(|&file| sd.read(&sd_file(file)).is_some()));
        let color_at = self.open.as_ref().map_or(0, Open::color);
        let clicks = ui
            .horizontal(|ui| {
                let notes = widget::ActionNotes { export: "Saves the picture of the color of the sky.", import: "Reads a color picture of 64 x 128 pixels.", reset: "The whole sky of the game.", ..Default::default() };
                widget::action_bar(ui, widget::ActionBar { new: None, delete: None, export: (!x_y).then_some(true), import: (!x_y).then_some(has_sd), reset: Some(own), all: false, notes })
            })
            .inner;
        if clicks.export {
            self.export(color_at);
        }
        if clicks.import {
            self.import(ui.ctx(), color_at);
        }
        if clicks.reset {
            if let Some(sd) = &session.sd {
                self.status = files().iter().map(|&file| sd_file(file)).chain(x_y.then(|| COLORS_FILE.to_string())).find_map(|file| sd.remove(&file).err()).map(|message| (false, message));
            }
            self.changed.clear();
            self.open = None;
            ui.ctx().request_repaint();
            return;
        }
        ui.label(widget::hint("The sky of the maps and of the battles. When the weather is cloudy, the game makes it darker and gray."));
        if x_y {
            self.x_y_ui(ui, session);
            return;
        }
        let mut painted = false;
        let (mut export, mut import) = (None, None);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                if let Some(open) = &mut self.open {
                    egui::Grid::new("sky_colors").num_columns(1 + HEIGHTS.len()).spacing(egui::vec2(16.0, 8.0)).show(ui, |ui| {
                        ui.label("");
                        for (height, _) in HEIGHTS {
                            ui.label(egui::RichText::new(height).strong());
                        }
                        ui.end_row();
                        for (moment, band) in MOMENTS {
                            ui.label(egui::RichText::new(moment).strong());
                            let rgba = &mut open.pictures[color_at].rgba;
                            let mut colors = picture::colors(rgba, band);
                            let mut changed = false;
                            for (place, rgb) in colors.iter_mut().enumerate() {
                                changed |= widget::color_edit(ui, ("sky", band, place), rgb);
                            }
                            if changed {
                                picture::paint(rgba, band, colors);
                                painted = true;
                            }
                            ui.end_row();
                        }
                    });
                }
                ui.add_space(12.0);
                ui.label(egui::RichText::new("Clouds and stars").strong());
                (export, import) = self.pictures_grid(ui, 3, has_sd);
            });
            ui.add_space(24.0);
            ui.vertical(|ui| {
                if let Some(texture) = self.textures.get(color_at) {
                    ui.add(egui::Image::new((texture.id(), egui::vec2(224.0, 384.0))));
                }
                ui.label(widget::hint("Night, evening, day, morning."));
            });
        });
        if painted {
            self.change(color_at);
            self.show_picture(ui.ctx(), color_at);
        }
        if let Some(at) = export {
            self.export(at);
        }
        if let Some(at) = import {
            self.import(ui.ctx(), at);
        }
        // The file is made when the mouse button is up: not at each move of a color.
        if !self.changed.is_empty() && !ui.input(|i| i.pointer.any_down()) {
            if let Some(sd) = &session.sd {
                self.write(sd);
                if let Some(open) = &mut self.open {
                    open.made_for = Self::stamp(session);
                }
            }
        }
        if !has_sd {
            ui.label(widget::hint("Choose the SD card folder on the Home page to keep a change."));
        }
        if let Some((good, message)) = &self.status {
            ui.label(egui::RichText::new(message).color(if *good { color::GREEN } else { color::ROSE }));
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use gen6_core::Dump;

    /// With the dump: the picture is read, painted, written on the SD card and read again; the keys alone reach a color.
    #[test]
    fn a_painted_sky_is_kept() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        gen6_core::game::Game::set_current(dump.game());
        let folder = std::env::temp_dir().join(format!("gen6_sky_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open_with(&folder.to_string_lossy(), Some(folder.join("work"))).unwrap();
        let mut session = Session { dump: Some(dump), sd: Some(sd), focus_page: true, ..Session::default() };
        let mut page = SkyPage::default();
        page.open = Some(SkyPage::read(&session).unwrap());
        let open = page.open.as_mut().unwrap();
        if !is_x_y() {
            let color_at = open.color();
            picture::paint(&mut open.pictures[color_at].rgba, MOMENTS[1].1, [[255, 0, 200]; 3]);
        }
        open.colors[2][0] = [255, 0, 200];
        // Every picture of the sun, of the clouds and of the stars can be replaced: it is painted black.
        assert!(open.pictures.iter().filter(|p| p.name != PICTURE).all(|p| NAMES.iter().any(|n| n.0 == p.name)), "{:?}", open.pictures.iter().map(|p| &p.name).collect::<Vec<_>>());
        for picture in open.pictures.iter_mut().filter(|p| p.name != PICTURE) {
            picture.rgba.chunks_mut(4).for_each(|p| p.copy_from_slice(&[0, 0, 0, 255]));
        }
        page.changed = (0..page.open.as_ref().unwrap().pictures.len()).collect();
        page.write(session.sd.as_ref().unwrap());
        if is_x_y() {
            page.write_colors(session.sd.as_ref().unwrap());
        }
        assert!(page.status.is_none(), "{:?}", page.status);
        let read = SkyPage::read(&session).unwrap();
        // The picture of the game is compressed: a color comes back close to the chosen one.
        let color = if is_x_y() { read.colors[2][0] } else { picture::colors(&read.pictures[read.color()].rgba, MOMENTS[1].1)[1] };
        assert!(color[0] > 230 && color[1] < 30 && color[2] > 170, "{color:?}");
        // The horizon picture has only a transparency: its color is not kept.
        for picture in read.pictures.iter().filter(|p| p.name != PICTURE && p.name != "horizon") {
            assert!(picture.rgba.chunks(4).all(|p| p[0] < 16 && p[1] < 16 && p[2] < 16), "{}", picture.name);
        }
        let ctx = egui::Context::default();
        for key in [None, None, None, Some(egui::Key::ArrowRight), Some(egui::Key::ArrowDown), None] {
            let events = key.map(|key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() });
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1326.0, 785.0))), events: events.into_iter().collect(), ..Default::default() };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    widget::update_navigation(ui);
                    page.ui(ui, &mut session);
                });
            });
        }
        assert!(ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("gen6_active_widget"))).is_some(), "a widget has the focus");
        let _ = std::fs::remove_dir_all(&folder);
    }
}
