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

//! The pictures of the eight badges: the file of the Trainer Card has them, the page shows them and replaces them.

use crate::wallpaper::{export_picture, replace_picture};
use sango_core::{Dump, Garc, SdCard};
use sango_layout::bundle::Bundle;
use sango_ui::egui;
use std::collections::HashMap;

/// The number of badges.
pub const COUNT: usize = 8;
/// The archive of the Trainer Card: its first file has the pictures.
const ARCHIVE: usize = 109;
/// The same file on the SD card, when the page Layout changed it.
const ON_CARD: &str = "layout/109/0.bin";

/// The badges of the game.
#[derive(Default)]
pub struct Badges {
    files: Vec<Vec<u8>>,
    bundle: Option<Bundle>,
    textures: HashMap<usize, egui::TextureHandle>,
}

fn file_name(number: usize) -> String {
    format!("badge_{:02}.bclim", number + 1)
}

impl Badges {
    /// Reads the picture files. A picture that is not there stays empty.
    pub fn read(dump: &Dump, sd: Option<&SdCard>) -> Badges {
        let bundle = sd
            .and_then(|sd| sd.read(ON_CARD))
            .or_else(|| Garc::open(&dump.archive(ARCHIVE)).ok()?.first_file(0).map(<[u8]>::to_vec))
            .and_then(|bytes| Bundle::parse(&bytes).ok());
        let files = (0..COUNT).map(|n| bundle.as_ref().and_then(|bundle| bundle.darc.find(&file_name(n))).map_or_else(Vec::new, |file| file.data.clone())).collect();
        Badges { files, bundle, textures: HashMap::new() }
    }

    /// The picture of a badge.
    pub fn picture(&mut self, ctx: &egui::Context, number: usize) -> Option<&egui::TextureHandle> {
        if !self.textures.contains_key(&number) {
            let picture = sango_layout::tex::decode(self.files.get(number)?).ok()?;
            let image = egui::ColorImage::from_rgba_unmultiplied([picture.width, picture.height], &picture.rgba);
            self.textures.insert(number, sango_ui::textures::load(ctx, format!("badge_{number}"), image, egui::TextureOptions::LINEAR));
        }
        self.textures.get(&number)
    }

    /// Writes the picture of a badge in a PNG file.
    pub fn export(&self, number: usize, path: &std::path::Path) -> Result<(), String> {
        export_picture(self.files.get(number).ok_or("No picture")?, path)
    }

    /// Takes a PNG file as the picture of a badge. Gives the bytes of the file of the Trainer Card, to write on the SD card at
    /// [`Badges::card_path`].
    pub fn import(&mut self, number: usize, path: &std::path::Path) -> Result<Vec<u8>, String> {
        let original = self.files.get(number).filter(|file| !file.is_empty()).ok_or("This badge has no picture to replace")?.clone();
        let bundle = self.bundle.as_mut().ok_or("The file of the pictures is not there")?;
        let bytes = replace_picture(bundle, &file_name(number), &original, path)?;
        self.files[number] = bytes;
        self.textures.remove(&number);
        Ok(bundle.to_bytes())
    }

    /// The place of the file of the pictures on the SD card.
    pub const fn card_path() -> &'static str {
        ON_CARD
    }
}
