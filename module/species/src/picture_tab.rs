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

//! The picture card of the General tab: the picture of a species or a form that the Pokédex shows.
//!
//! The pictures are the files of the archive 263: images of 120 × 120 pixels (a picture of the model), compressed with LZ11. A species has
//! a picture for each form and gender, and the same pictures with the other colors (the shiny Pokémon), `SHINY_OFFSET` files after. The
//! user imports a PNG image of 120 × 120 pixels, or makes the picture from the 3D model. The studio writes the compressed file on the
//! SD card as `species/picture/<file>.bin`, where the plugin reads it in place of the file of the game.
//!
//! When a model is imported, the card makes the pictures of the model by itself (the user can turn this off).

use crate::model_tab::ModelTab;
use crate::picture_files::{PICTURES, SHINY_OFFSET};
use gen6_core::{lz, Clim, Dump, Garc, SdCard};
use gen6_ui::theme::color;
use gen6_ui::{egui, widget, Session};
use std::collections::{HashMap, HashSet};

/// The archive of the pictures.
pub const ARCHIVE: usize = 263;

/// True when the open game has pictures of the Pokédex: X and Y have none, their Pokédex draws the model.
pub(crate) fn in_game() -> bool {
    !gen6_core::game::Game::current().is_x_y()
}
/// The size of a picture, in pixels.
pub const SIZE: usize = 120;

/// The pictures of a form of a species: a form that has no picture shows the picture of the first form, as the game does.
fn of_form(species: usize, form: usize) -> Vec<(u8, usize)> {
    let list = |form: usize| -> Vec<(u8, usize)> { PICTURES.iter().filter(|(s, f, _, _)| usize::from(*s) == species && usize::from(*f) == form).map(|(_, _, gender, file)| (*gender, usize::from(*file))).collect() };
    let own = list(form);
    if own.is_empty() {
        list(0)
    } else {
        own
    }
}

/// The file of the picture of the first species of the packs: the file of a species is this number plus its place. The files are after
/// the files of the archive, and the plugin reads them from the SD card (the same number is in `SpeciesPacks::kFirstPictureFile`).
pub const FIRST_PACK_PICTURE: usize = 2100;

/// The file of the picture of the first form that a pack adds (the same number is in `SpeciesPacks::kFirstFormPictureFile`).
pub const FIRST_FORM_PICTURE: usize = gen6_pack::library::FIRST_FORM_PICTURE as usize;

/// The file of the picture (with the normal colors) of a species, a form and a gender. A species of a pack has one picture for all its
/// forms and both genders. None for a species that has no picture.
pub fn picture_file(species: usize, form: usize, female: bool) -> Option<usize> {
    let first_pack = usize::from(gen6_pack::table::FIRST_SPECIES);
    if species >= first_pack && species < first_pack + gen6_pack::library::MAX_SPECIES {
        return Some(FIRST_PACK_PICTURE + species - first_pack);
    }
    // A form that a pack adds has its own picture file, after the pictures of the species: its place is the one of its icon in the table.
    if form > 0 {
        if let Some(icon) = gen6_species_base::mapped_icon(species, form).filter(|icon| *icon >= usize::from(gen6_pack::library::FIRST_FORM_ICON)) {
            return Some(FIRST_FORM_PICTURE + icon - usize::from(gen6_pack::library::FIRST_FORM_ICON));
        }
    }
    let pictures = of_form(species, form);
    let wanted = if female { b'f' } else { b'm' };
    pictures.iter().find(|(gender, _)| *gender == wanted).or_else(|| pictures.first()).map(|(_, file)| *file)
}

/// True when the form of the species has a picture of its own for the females.
pub fn has_female_picture(species: usize, form: usize) -> bool {
    of_form(species, form).iter().any(|(gender, _)| *gender == b'f')
}

/// The place on the SD card of a picture file.
pub fn sd_path(file: usize) -> String {
    format!("species/picture/{file}.bin")
}

/// Makes the Pokédex pictures of the species of a pack from their 3D models and puts them in a new pack file: the picture with the
/// normal colors (`<key>`) and the one with the other colors (`<key>.shiny`), in the format of the files of the game. A species that
/// shows a model of the game has none. Returns the number of species that got pictures.
pub fn make_pack_pictures(pack_file: &std::path::Path, dump_root: &str, out_file: &std::path::Path) -> Result<usize, String> {
    let mut pack = gen6_pack::Pack::open(pack_file)?;
    let dump = Dump::open(dump_root)?;
    if !in_game() {
        return Ok(0);
    }
    let archive = Garc::open(&dump.archive(ARCHIVE))?;
    let template = Clim::parse(&lz::decompress(archive.first_file(1).ok_or("The picture 1 of the game is not there.")?)?)?;
    let mut count = 0;
    let first = usize::from(gen6_pack::table::FIRST_SPECIES);
    for (place, species) in pack.species.clone().iter().enumerate() {
        let gen6_pack::ModelRef::File { file } = &species.model else { continue };
        let files = pack.read_model(file)?;
        for shiny in [false, true] {
            let rgba = ModelTab::picture_of_files(files.clone(), first + place, shiny).map_err(|e| format!("{}: {e}", species.name))?;
            let bytes = lz::compress_lz11(&template.with_rgba(&rgba)?.to_bytes());
            let key = gen6_pack::pack::cry_key(&species.name);
            pack.picture_files.insert(if shiny { format!("{key}.shiny") } else { key }, bytes);
        }
        count += 1;
    }
    for form in pack.forms.clone().iter() {
        let Some(gen6_pack::ModelRef::File { file }) = &form.model else { continue };
        let files = pack.read_model(file)?;
        let number = match &form.species {
            gen6_pack::Ref::Game(number) => usize::from(*number),
            gen6_pack::Ref::Key(_) => first,
        };
        let key = gen6_pack::pack::form_picture_key(&form.species, form.form);
        let mut normal = Vec::new();
        for shiny in [false, true] {
            let rgba = ModelTab::picture_of_files(files.clone(), number, shiny).map_err(|e| format!("{} form {}: {e}", key, form.form))?;
            let bytes = lz::compress_lz11(&template.with_rgba(&rgba)?.to_bytes());
            pack.picture_files.insert(if shiny { format!("{key}.shiny") } else { key.clone() }, bytes);
            if !shiny {
                normal = rgba;
            }
        }
        count += 1;
        // A form with no icon gets one made from its picture: the picture fits in the 30 pixels of height.
        if !pack.icons.iter().any(|i| i.species == form.species && i.form == form.form) {
            let side = SIZE as u32;
            let image = image::RgbaImage::from_raw(side, side, normal).ok_or("The picture has a wrong size.")?;
            let small = image::imageops::resize(&image, 30, 30, image::imageops::FilterType::Lanczos3);
            let mut icon = image::RgbaImage::new(40, 30);
            image::imageops::overlay(&mut icon, &small, 5, 0);
            let mut png = Vec::new();
            icon.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).map_err(|e| e.to_string())?;
            let name = key.clone();
            pack.icon_files.insert(name.clone(), png);
            pack.icons.push(gen6_pack::pack::PackIcon { species: form.species.clone(), form: form.form, file: name, game_file: None, label: if form.name.is_empty() { format!("Form {}", form.form) } else { form.name.clone() } });
        }
    }
    for file in pack.files.clone() {
        let bytes = pack.read_file(&file.file)?;
        pack.file_data.insert(file.file.clone(), bytes);
    }
    let source = pack.clone();
    pack.save_with_models(out_file, &mut source.models())?;
    Ok(count)
}

/// The state of the picture card.
#[derive(Default)]
pub struct PictureTab {
    garc: Option<Garc>,
    /// The files that the user changed and did not save: the compressed bytes of each.
    pending: HashMap<usize, Vec<u8>>,
    /// The files that were read from the SD card, or written on it.
    from_card: HashSet<usize>,
    /// True for the picture of the females, and for the picture with the other colors.
    female: bool,
    shiny: bool,
    /// True when the picture is not made from a model that is imported (the card makes it by itself by default).
    manual: bool,
    /// Asks the user for a picture: None is the file window of the system (the tests give a file without it).
    pick: Option<fn() -> Option<std::path::PathBuf>>,
    /// What the picture shows: the file, and the compressed bytes that it was made from.
    shown: Option<(usize, Vec<u8>)>,
    texture: Option<egui::TextureHandle>,
    /// The textures that were forgotten: they live on a few frames, because a frame that is being drawn may still use them.
    retired: gen6_ui::retired::Retired,
    /// What happened at the last click: true for a success.
    status: Option<(bool, String)>,
}

impl PictureTab {
    /// Chooses the gender that the card shows: a form that belongs to a gender shows the assets of that gender.
    pub fn set_female(&mut self, female: bool) {
        self.female = female;
    }

    /// Opens the archive of a dump.
    pub fn open(&mut self, dump: &Dump) {
        self.garc = Garc::open(&dump.archive(ARCHIVE)).ok();
        self.reload();
    }

    /// The compressed file as the romfs has it.
    fn romfs(&self, file: usize) -> Option<Vec<u8>> {
        self.garc.as_ref()?.first_file(file).map(|bytes| bytes.to_vec())
    }

    /// The compressed file as the user sees it: the changes first, then the SD card, then the romfs.
    fn current(&mut self, sd: Option<&SdCard>, file: usize) -> Option<Vec<u8>> {
        if let Some(bytes) = self.pending.get(&file) {
            return Some(bytes.clone());
        }
        if let Some(bytes) = sd.and_then(|sd| sd.read(&sd_path(file))).filter(|bytes| decode(bytes).is_ok()) {
            self.from_card.insert(file);
            return Some(bytes);
        }
        self.romfs(file)
    }

    /// True when a picture changed and was not saved.
    pub fn changed(&self) -> bool {
        !self.pending.is_empty()
    }

    /// True when a picture that was read comes from the SD card.
    pub fn from_card(&self) -> bool {
        !self.from_card.is_empty()
    }

    /// True when a model that is imported gives its picture to the Pokédex.
    pub fn is_automatic(&self) -> bool {
        !self.manual
    }

    /// Shows what happened, in the card.
    pub fn set_status(&mut self, status: (bool, String)) {
        self.status = Some(status);
    }

    /// Writes the pictures that changed on the SD card, and tells the game. Returns the paths that were written.
    pub fn save(&mut self, sd: &SdCard) -> Result<Vec<String>, String> {
        let mut files: Vec<usize> = self.pending.keys().copied().collect();
        files.sort_unstable();
        let mut written = Vec::new();
        for file in files {
            let path = sd_path(file);
            sd.write(&path, &self.pending[&file]).and_then(|_| sd.mark_changed(&path))?;
            self.pending.remove(&file);
            self.from_card.insert(file);
            written.push(path);
        }
        Ok(written)
    }

    /// Forgets the changes that were not saved and what was read from the SD card: the next display reads the files again.
    pub fn reload(&mut self) {
        self.pending.clear();
        self.from_card.clear();
        self.shown = None;
        if let Some(old) = self.texture.take() {
            self.retired.keep(old);
        }
    }

    /// Gives a picture its new pixels (`SIZE` × `SIZE` of RGBA), in the format of the file that the game has. Returns the compressed file.
    fn make_file(&self, file: usize, rgba: &[u8]) -> Result<Vec<u8>, String> {
        // A picture of a pack has no file in the game: any picture of the game gives the format.
        let template = self.romfs(if file >= FIRST_PACK_PICTURE { 1 } else { file }).ok_or("The picture of the game is not there.")?;
        let image = Clim::parse(&lz::decompress(&template)?)?;
        Ok(lz::compress_lz11(&image.with_rgba(rgba)?.to_bytes()))
    }

    /// Reads a PNG file and makes it the picture of a file of the archive.
    fn import(&mut self, path: &std::path::Path, file: usize) -> Result<(), String> {
        let image = image::open(path).map_err(|error| format!("{}: {error}", path.display()))?.to_rgba8();
        if image.width() as usize != SIZE || image.height() as usize != SIZE {
            return Err(format!("The picture must have {SIZE} × {SIZE} pixels. This image has {} × {}.", image.width(), image.height()));
        }
        let bytes = self.make_file(file, image.as_raw())?;
        self.pending.insert(file, bytes);
        Ok(())
    }

    /// Makes the pictures of a species, a form and a gender from the 3D model: the one with the normal colors and the one with the other
    /// colors. With a card, the files are written at once; without it, they wait for the save.
    pub fn from_model(&mut self, models: &ModelTab, sd: Option<&SdCard>, species: usize, form: usize, female: bool) -> (bool, String) {
        let Some(normal) = picture_file(species, form, female) else { return (true, "The Pokédex has no picture for this species.".to_string()) };
        let result = (|| -> Result<(), String> {
            for (file, shiny) in [(normal, false), (normal + SHINY_OFFSET, true)] {
                let rgba = models.pokedex_picture(species, form, female, shiny)?;
                let bytes = self.make_file(file, &rgba)?;
                match sd {
                    Some(sd) => {
                        let path = sd_path(file);
                        sd.write(&path, &bytes).and_then(|_| sd.mark_changed(&path))?;
                        self.pending.remove(&file);
                        self.from_card.insert(file);
                    }
                    None => {
                        self.pending.insert(file, bytes);
                    }
                }
            }
            self.shown = None;
            Ok(())
        })();
        match result {
            Ok(()) if sd.is_some() => (true, "The pictures are made from the model, and written.".to_string()),
            Ok(()) => (true, "The pictures are made from the model.".to_string()),
            Err(message) => (false, message),
        }
    }

    /// Draws the card.
    pub fn ui(&mut self, ui: &mut egui::Ui, session: &Session, models: &ModelTab, species: usize, form: usize) {
        self.retired.tick(ui.ctx());
        let sd = session.sd.as_ref();
        if !has_female_picture(species, form) {
            self.female = false;
        }
        let Some(base) = picture_file(species, form, self.female) else {
            widget::card(ui, |ui| {
                ui.label(widget::title("Pokédex picture"));
                ui.label(widget::hint("The Pokédex shows only the species of the game."));
            });
            return;
        };
        let file = if self.shiny { base + SHINY_OFFSET } else { base };
        let bytes = self.current(sd, file);
        // The picture is made again when the file or its bytes change.
        let same = matches!((&self.shown, &bytes), (Some((shown_file, shown_bytes)), Some(now)) if *shown_file == file && shown_bytes == now);
        if !same || self.texture.is_none() {
            if let Some(old) = self.texture.take() {
                self.retired.keep(old);
            }
            self.texture = bytes.as_deref().and_then(|bytes| decode(bytes).ok()).map(|rgba| gen6_ui::textures::load(ui.ctx(), "species_pokedex_picture", egui::ColorImage::from_rgba_unmultiplied([SIZE, SIZE], &rgba), egui::TextureOptions::LINEAR));
            self.shown = bytes.clone().map(|bytes| (file, bytes));
        }
        widget::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(widget::title("Pokédex picture"));
                if self.pending.contains_key(&file) {
                    widget::badge(ui, "Not saved", color::amber());
                } else if self.from_card.contains(&file) {
                    widget::badge(ui, "From the SD card", color::TEAL);
                }
            });
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        if has_female_picture(species, form) {
                            widget::checkbox(ui, &mut self.female, "Female");
                        }
                        widget::checkbox(ui, &mut self.shiny, "Shiny");
                    });
                    ui.horizontal(|ui| {
                        if widget::button(ui, "Export") {
                            self.status = Some(self.export(species, form, bytes.as_deref()));
                        }
                        let (response, clicked) = widget::button_response(ui, "Import", None);
                        response.on_hover_text(format!("A PNG image of {SIZE} × {SIZE} pixels."));
                        if clicked {
                            let path = match self.pick {
                                Some(pick) => pick(),
                                None => gen6_ui::dialog::FileDialog::new().add_filter("PNG image", &["png"]).pick_file(),
                            };
                            if let Some(path) = path {
                                self.status = Some(match self.import(&path, file) {
                                    Ok(()) => (true, "The picture is changed.".to_string()),
                                    Err(message) => (false, message),
                                });
                            }
                        }
                        let has_change = self.pending.contains_key(&file) || self.from_card.contains(&file);
                        ui.add_enabled_ui(has_change, |ui| {
                            if widget::button(ui, "Reset") {
                                self.status = Some(self.reset(file, sd));
                            }
                        });
                    });
                    if widget::button(ui, "From the model") {
                        let female = self.female;
                        self.status = Some(self.from_model(models, None, species, form, female));
                    }
                });
                ui.add_space(12.0);
                let (rect, _) = ui.allocate_exact_size(egui::vec2(SIZE as f32 + 8.0, SIZE as f32 + 8.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, egui::Rounding::same(10.0), color::surface_strong());
                if let Some(texture) = &self.texture {
                    let full = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                    ui.painter().image(texture.id(), egui::Rect::from_center_size(rect.center(), egui::vec2(SIZE as f32, SIZE as f32)), full, egui::Color32::WHITE);
                }
            });
            let mut automatic = self.is_automatic();
            if widget::checkbox(ui, &mut automatic, "Make it from the model when a model is imported").changed() {
                self.manual = !automatic;
            }
            if let Some((ok, message)) = &self.status {
                ui.add_space(6.0);
                ui.label(egui::RichText::new(message).color(if *ok { color::GREEN } else { color::ROSE }).size(13.5));
            }
        });
    }

    /// Puts the picture of the game back: forgets the change and removes the file of the SD card.
    fn reset(&mut self, file: usize, sd: Option<&SdCard>) -> (bool, String) {
        self.pending.remove(&file);
        self.from_card.remove(&file);
        self.shown = None;
        if let Some(sd) = sd {
            let path = sd_path(file);
            match sd.remove(&path) {
                Ok(true) => {
                    if let Err(message) = sd.mark_changed(&path) {
                        return (false, message);
                    }
                }
                Ok(false) => {}
                Err(message) => return (false, message),
            }
        }
        (true, "The picture of the game is back.".to_string())
    }

    /// Writes the picture as a PNG file that the user chooses.
    fn export(&self, species: usize, form: usize, bytes: Option<&[u8]>) -> (bool, String) {
        let Some(rgba) = bytes.and_then(|bytes| decode(bytes).ok()) else { return (false, "The picture cannot be read.".into()) };
        let name = format!("picture_{species:04}_{form}{}{}.png", if self.female { "_f" } else { "" }, if self.shiny { "_other_colours" } else { "" });
        let Some(path) = gen6_ui::dialog::FileDialog::new().add_filter("PNG image", &["png"]).set_file_name(name).save_file() else { return (true, String::new()) };
        match image::save_buffer(&path, &rgba, SIZE as u32, SIZE as u32, image::ColorType::Rgba8) {
            Ok(()) => (true, format!("Exported to {}.", path.display())),
            Err(error) => (false, format!("{}: {error}", path.display())),
        }
    }
}

/// The RGBA pixels of a compressed picture file.
fn decode(bytes: &[u8]) -> Result<Vec<u8>, String> {
    gen6_core::clim::decode_sized(bytes, SIZE, SIZE)
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn each_form_and_gender_has_its_file() {
        // The first species, a species with a female picture, and a form.
        assert_eq!(picture_file(1, 0, false), Some(1));
        assert_eq!(picture_file(3, 0, false), Some(3));
        assert_eq!(picture_file(3, 0, true), Some(4));
        assert_eq!(picture_file(3, 1, false), Some(5));
        assert!(has_female_picture(3, 0) && !has_female_picture(1, 0));
        // A form that does not exist shows the first form, as the game does; a species of a pack has one picture file, after the files of the game.
        assert_eq!(picture_file(3, 9, false), Some(3));
        assert_eq!(picture_file(724, 0, false), Some(2100));
        assert_eq!(picture_file(725, 3, true), Some(2101));
        assert_eq!(picture_file(0, 0, false), None);
        // Each file of the normal pictures is used once, and the other colors come after them.
        let mut files: Vec<u16> = PICTURES.iter().map(|(_, _, _, file)| *file).collect();
        files.sort_unstable();
        assert_eq!(files, (1..=1008).collect::<Vec<u16>>());
        assert_eq!(SHINY_OFFSET, 1008);
        assert_eq!(sd_path(7), "species/picture/7.bin");
    }

    /// The files of the game decode to 120 × 120 pixels, and a picture that is made from pixels comes back as it was.
    #[test]
    fn a_picture_of_the_game_is_changed_and_read_again() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        // X and Y have no Pokédex pictures.
        if gen6_core::game::Game::current().is_x_y() {
            return;
        }
        let dump = Dump::open(&root).unwrap();
        let mut tab = PictureTab::default();
        tab.open(&dump);
        for file in [1, 25, 600, 1008, 1009, 2016] {
            decode(&tab.romfs(file).unwrap()).unwrap_or_else(|e| panic!("file {file}: {e}"));
        }
        let mut rgba = decode(&tab.romfs(25).unwrap()).unwrap();
        for pixel in rgba.chunks_exact_mut(4).take(100) {
            pixel.copy_from_slice(&[255, 0, 0, 255]);
        }
        let file = tab.make_file(25, &rgba).unwrap();
        assert!(lz::is_compressed(&file));
        assert_eq!(decode(&file).unwrap()[..4], [255, 0, 0, 255]);
        assert!(tab.make_file(25, &rgba[..40]).is_err());
        // Between the files of the archive and those of the packs there is no picture. A picture of a pack takes the format of the game.
        assert!(tab.make_file(FIRST_PACK_PICTURE - 1, &rgba).is_err());
        assert!(tab.make_file(FIRST_PACK_PICTURE, &rgba).is_ok());

        // A PNG of the right size is imported, saved, and read again from the SD card. One of the wrong size is refused.
        let folder = std::env::temp_dir().join(format!("gen6_picture_test_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open(folder.to_str().unwrap()).unwrap();
        let png = folder.join("new.png");
        image::save_buffer(&png, &rgba, SIZE as u32, SIZE as u32, image::ColorType::Rgba8).unwrap();
        tab.import(&png, 25).unwrap();
        assert!(tab.changed());
        let wrong = folder.join("wrong.png");
        image::RgbaImage::new(10, 10).save(&wrong).unwrap();
        assert!(tab.import(&wrong, 25).unwrap_err().contains("120 × 120"));
        assert_eq!(tab.save(&sd).unwrap(), [sd_path(25)]);
        assert!(!tab.changed());
        let mut again = PictureTab::default();
        again.open(&dump);
        assert_eq!(decode(&again.current(Some(&sd), 25).unwrap()).unwrap()[..4], [255, 0, 0, 255]);
        assert!(again.from_card());
        // The list of the folder is there for the plugin.
        assert!(sd.read("species/picture/index.bin").is_some());
        again.reload();
        assert!(!again.from_card() && !again.changed());
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// A picture that is made from the model of the game: the two files are written, with the format and the size of the files of the game.
    #[test]
    fn the_pictures_are_made_from_the_model() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        // X and Y have no Pokédex pictures.
        if gen6_core::game::Game::current().is_x_y() {
            return;
        }
        let dump = Dump::open(&root).unwrap();
        let mut models = ModelTab::default();
        models.open(&dump);
        let mut tab = PictureTab::default();
        tab.open(&dump);
        let folder = std::env::temp_dir().join(format!("gen6_picture_model_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open(folder.to_str().unwrap()).unwrap();
        let (ok, message) = tab.from_model(&models, Some(&sd), 25, 0, false);
        assert!(ok, "{message}");
        let pikachu = picture_file(25, 0, false).unwrap();
        for file in [pikachu, pikachu + SHINY_OFFSET] {
            let bytes = sd.read(&sd_path(file)).unwrap();
            let rgba = decode(&bytes).unwrap();
            let drawn = rgba.chunks_exact(4).filter(|pixel| pixel[3] > 0).count();
            assert!(drawn > 500 && drawn < SIZE * SIZE, "the model is drawn on a clear background: {drawn} pixels");
            // The same format and size of data as the file of the game.
            let game = lz::decompress(&tab.romfs(file).unwrap()).unwrap();
            assert_eq!(lz::decompress(&bytes).unwrap().len(), game.len());
            if let Ok(out) = std::env::var("GEN6_PICTURE_OUT") {
                image::save_buffer(format!("{out}/picture_{file}.png"), &rgba, SIZE as u32, SIZE as u32, image::ColorType::Rgba8).unwrap();
            }
        }
        // A species that the Pokédex does not show gets no file.
        assert_eq!(tab.from_model(&models, Some(&sd), 0, 0, false).0, true);
        assert!(sd.read(&sd_path(0)).is_none());
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Draws a card in a new window (the focus is on its first button), then presses the keys one after the other.
    fn press(keys: &[egui::Key], mut card: impl FnMut(&mut egui::Ui)) {
        let ctx = egui::Context::default();
        for key in [None, None].into_iter().chain(keys.iter().flat_map(|&key| [Some(key), None])) {
            let mut input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0))), ..Default::default() };
            input.events.extend(key.map(|key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }));
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    widget::set_page_focus(ctx, true);
                    widget::update_navigation(ui);
                    card(ui);
                });
            });
        }
    }

    fn test_folder() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("gen6_picture_keys_{}", std::process::id()))
    }

    fn pick_picture() -> Option<std::path::PathBuf> {
        Some(test_folder().join("picture.png"))
    }

    /// The card draws for a species of the game and for a species that has no picture, and its buttons answer to the keys.
    #[test]
    fn the_card_is_used_with_the_keys_only() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        // X and Y have no Pokédex pictures.
        if gen6_core::game::Game::current().is_x_y() {
            return;
        }
        let dump = Dump::open(&root).unwrap();
        std::fs::create_dir_all(test_folder().join("sd")).unwrap();
        let session = Session { dump: Some(Dump::open(&root).unwrap()), sd: Some(SdCard::open(test_folder().join("sd").to_str().unwrap()).unwrap()), ..Session::default() };
        let mut picture = image::RgbaImage::new(SIZE as u32, SIZE as u32);
        for pixel in picture.pixels_mut().take(300) {
            *pixel = image::Rgba([0, 255, 0, 255]);
        }
        picture.save(pick_picture().unwrap()).unwrap();
        let models = ModelTab::default();
        let mut tab = PictureTab { pick: Some(pick_picture), ..PictureTab::default() };
        tab.open(&dump);
        // The controls: the check box "Other colors" on the first row, Export and Import on the second row (the focus starts on the first control).
        use egui::Key::{ArrowDown, ArrowRight, Enter};
        press(&[ArrowDown, ArrowRight, Enter], |ui| tab.ui(ui, &session, &models, 1, 0));
        assert!(tab.changed(), "the key Enter on Import makes a change: {:?}", tab.status);
        assert!(tab.texture.is_some());
        // A species that has no picture: the card says so and does not fail.
        press(&[], |ui| tab.ui(ui, &session, &models, 724, 0));
        let _ = std::fs::remove_dir_all(test_folder());
    }

    /// A form that a pack adds has its own picture file, found from its icon in the table.
    #[test]
    fn a_form_of_a_pack_has_a_picture_file_of_its_own() {
        let _alone = crate::ICON_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let folder = std::env::temp_dir().join(format!("gen6_form_picture_{}", std::process::id()));
        std::fs::create_dir_all(folder.join("species")).unwrap();
        let sd = SdCard::open(folder.to_str().unwrap()).unwrap();
        let mut map = b"SICM".to_vec();
        map.extend_from_slice(&1u32.to_le_bytes());
        for value in [6u16, 2, 7003] {
            map.extend_from_slice(&value.to_le_bytes());
        }
        sd.write(gen6_pack::library::ICON_MAP_PATH, &map).unwrap();
        // The other tests open other cards at the same time: the table of this card is asked again when one of them comes between.
        assert!((0..50).any(|_| {
            gen6_species_base::refresh_icons(Some(&sd));
            picture_file(6, 2, false) == Some(FIRST_FORM_PICTURE + 3)
        }));
        assert_eq!(picture_file(6, 0, false), picture_file(6, 0, true).or(picture_file(6, 0, false)));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
