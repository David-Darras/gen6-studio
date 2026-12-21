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

//! The wallpapers of the boxes: their names and their pictures, from the files of the game.

use sango_core::text::{TextFile, LANGUAGES};
use sango_core::{Dump, Garc, SdCard};
use sango_layout::bundle::Bundle;
use sango_ui::egui;
use std::collections::HashMap;

/// The number of wallpapers that a box can have.
pub const COUNT: usize = 24;

/// The archive of the screen of the boxes: its first file has the pictures.
const ARCHIVE: usize = 103;
/// The same file on the SD card, when the page Layout changed it.
const ON_CARD: &str = "layout/103/0.bin";
/// The file of the texts of the screen of the boxes, and the line of the name of the first wallpaper.
const NAMES: usize = 152;
const FIRST_NAME: usize = 51;

/// The wallpapers of the game.
#[derive(Default)]
pub struct Wallpapers {
    pub names: Vec<String>,
    /// The picture files, in the order of the numbers.
    files: Vec<Vec<u8>>,
    /// The file of the pictures, to write it again with another picture.
    bundle: Option<Bundle>,
    textures: HashMap<usize, egui::TextureHandle>,
}

/// A text in capitals as a name: "POKÉ CENTER" gives "Poké Center".
fn as_name(text: &str) -> String {
    let words = text.split(' ').map(|word| {
        let mut letters = word.chars();
        letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters.flat_map(char::to_lowercase)).collect())
    });
    words.collect::<Vec<String>>().join(" ")
}

impl Wallpapers {
    /// Reads the names (English) and the picture files. A name or a picture that is not there stays empty.
    pub fn read(dump: &Dump, sd: Option<&SdCard>) -> Wallpapers {
        const ENGLISH: usize = 2;
        let on_card = sd.and_then(|sd| sd.read(&sango_core::text::sd_path(ENGLISH, NAMES)));
        let text = on_card
            .or_else(|| Garc::open(&dump.archive(LANGUAGES[ENGLISH].archive)).ok()?.first_file(sango_core::text::native(NAMES)).map(<[u8]>::to_vec))
            .and_then(|bytes| TextFile::from_bytes(&bytes).ok());
        let names = (0..COUNT)
            .map(|n| text.as_ref().and_then(|file| file.text(FIRST_NAME + n)).map_or_else(|| format!("Wallpaper {}", n + 1), |name| as_name(&name)))
            .collect();
        let bundle = sd
            .and_then(|sd| sd.read(ON_CARD))
            .or_else(|| Garc::open(&dump.archive(ARCHIVE)).ok()?.first_file(0).map(<[u8]>::to_vec))
            .and_then(|bytes| Bundle::parse(&bytes).ok());
        let files = (0..COUNT)
            .map(|n| bundle.as_ref().and_then(|bundle| bundle.darc.find(&format!("box_wp{:02}.bclim", n + 1))).map_or_else(Vec::new, |file| file.data.clone()))
            .collect();
        Wallpapers { names, files, bundle, textures: HashMap::new() }
    }

    /// Writes the picture of a wallpaper in a PNG file.
    pub fn export(&self, number: usize, path: &std::path::Path) -> Result<(), String> {
        export_picture(self.files.get(number).ok_or("No picture")?, path)
    }

    /// Takes a PNG file as the picture of a wallpaper (the picture is made to fit the size of the game). Gives the bytes of the file
    /// of the screen of the boxes, to write on the SD card at [`ON_CARD`].
    pub fn import(&mut self, number: usize, path: &std::path::Path) -> Result<Vec<u8>, String> {
        let original = self.files.get(number).filter(|file| !file.is_empty()).ok_or("This wallpaper has no picture to replace")?.clone();
        let bundle = self.bundle.as_mut().ok_or("The file of the pictures is not there")?;
        let bytes = replace_picture(bundle, &format!("box_wp{:02}.bclim", number + 1), &original, path)?;
        self.files[number] = bytes;
        self.textures.remove(&number);
        Ok(bundle.to_bytes())
    }

    /// The place of the file of the pictures on the SD card.
    pub const fn card_path() -> &'static str {
        ON_CARD
    }

    /// The picture of a wallpaper.
    pub fn picture(&mut self, ctx: &egui::Context, number: usize) -> Option<&egui::TextureHandle> {
        if !self.textures.contains_key(&number) {
            let picture = sango_layout::tex::decode(self.files.get(number)?).ok()?;
            let image = egui::ColorImage::from_rgba_unmultiplied([picture.width, picture.height], &picture.rgba);
            self.textures.insert(number, sango_ui::textures::load(ctx, format!("box_wallpaper_{number}"), image, egui::TextureOptions::LINEAR));
        }
        self.textures.get(&number)
    }
}

/// Writes a `.bclim` picture in a PNG file.
pub(crate) fn export_picture(file: &[u8], path: &std::path::Path) -> Result<(), String> {
    let picture = sango_layout::tex::decode(file)?;
    let image = image::RgbaImage::from_raw(picture.width as u32, picture.height as u32, picture.rgba).ok_or("The picture is not whole")?;
    image.save_with_format(path, image::ImageFormat::Png).map_err(|e| e.to_string())
}

/// Puts a PNG file in a file of a bundle, in the format and the size of the picture that was there. Gives the new `.bclim` bytes.
pub(crate) fn replace_picture(bundle: &mut Bundle, name: &str, original: &[u8], path: &std::path::Path) -> Result<Vec<u8>, String> {
    let size = sango_layout::tex::decode(original)?;
    let image = image::open(path).map_err(|e| e.to_string())?.to_rgba8();
    let image = if image.dimensions() == (size.width as u32, size.height as u32) {
        image
    } else {
        image::imageops::resize(&image, size.width as u32, size.height as u32, image::imageops::FilterType::Lanczos3)
    };
    let bytes = sango_layout::tex::encode(original, image.as_raw())?;
    if !bundle.darc.replace(name, bytes.clone()) {
        return Err("The file of the pictures has no such picture".to_string());
    }
    Ok(bytes)
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn the_game_has_a_name_and_a_picture_for_each_wallpaper() {
        let Ok(root) = std::env::var("SANGO_DUMP") else { return };
        let wallpapers = Wallpapers::read(&Dump::open(&root).unwrap(), None);
        assert_eq!((wallpapers.names[0].as_str(), wallpapers.names[12].as_str(), wallpapers.names[23].as_str()), ("Forest", "Poké Center", "Special 8"));
        for file in &wallpapers.files {
            let picture = sango_layout::tex::decode(file).unwrap();
            assert_eq!((picture.width, picture.height), (220, 210));
        }
    }
}
