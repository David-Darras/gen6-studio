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

//! The pictures of the items: 30 × 30 pixels, in the archive 92 (see `gen6_core::item_icons` for the table).
//! This module adds the pictures that the user changed: they are on the SD card, or not saved yet.

use gen6_core::{Clim, Dump, Garc, SdCard};
use gen6_ui::egui;
use std::collections::{HashMap, HashSet};

pub use gen6_core::item_icons::SIZE;

/// The folder of the pictures that the user changed, on the SD card.
pub const SD_FOLDER: &str = "item/icon";

/// Where the picture file of the archive is on the SD card (a compressed file, as in the archive).
pub fn sd_path(file: usize) -> String {
    format!("{SD_FOLDER}/{file}.bin")
}

/// The pictures of the items: the file of the archive, or the one of the SD card, or the one that the user changed and
/// did not save. The textures are decoded at the first display and then kept.
#[derive(Default)]
pub struct ItemIcons {
    garc: Option<Garc>,
    /// The files of the SD card, and the changes that were not saved: the compressed bytes of each file.
    overrides: HashMap<usize, Vec<u8>>,
    /// The files that changed and were not saved.
    pending: HashSet<usize>,
    textures: HashMap<usize, Option<egui::TextureHandle>>,
    /// The textures that were forgotten: they live on a few frames, because the frame may still draw them.
    retired: gen6_ui::retired::Retired,
    /// The pictures of the new items (the files `item/custom/<id>.bclim`: an image of the game, not compressed), and the ones
    /// that were not saved.
    custom: HashMap<usize, Vec<u8>>,
    custom_pending: HashSet<usize>,
    /// The item of the game whose picture a new item shows while it has no picture of its own.
    fallbacks: HashMap<usize, usize>,
    /// The state of the pictures of the SD card that were read (see [`gen6_ui::item_menu::set_card`]).
    card: u32,
}

impl ItemIcons {
    /// Opens the archive of a dump.
    pub fn open(&mut self, dump: &Dump) {
        self.garc = Garc::open(&dump.archive(gen6_core::item_icons::ARCHIVE)).ok();
        self.overrides.clear();
        self.pending.clear();
        self.custom.clear();
        self.custom_pending.clear();
        self.retired.forget_all(&mut self.textures);
    }

    /// True for a new item: it has a picture of its own, or shows the one of an item of the game.
    pub fn is_custom(item: usize) -> bool {
        item >= gen6_core::custom_item::FIRST_ID
    }

    /// True when the item has a picture of its own that the user can export and import.
    pub fn has_own(item: usize) -> bool {
        Self::is_custom(item) || Self::file_of(item).is_some()
    }

    /// Tells which item of the game a new item shows while it has no picture.
    pub fn set_fallback(&mut self, item: usize, shown: usize) {
        if self.fallbacks.insert(item, shown) != Some(shown) {
            self.retired.forget(&mut self.textures, &item);
        }
    }

    /// Reads the pictures of the SD card again, and forgets the changes that were not saved.
    pub fn load_card(&mut self, sd: Option<&SdCard>) {
        self.overrides.clear();
        self.pending.clear();
        self.custom.clear();
        self.custom_pending.clear();
        self.retired.forget_all(&mut self.textures);
        let Some(sd) = sd else { return };
        for path in sd.files_in("item/custom") {
            let id = path.rsplit('/').next().and_then(|name| name.strip_suffix(".bclim")).and_then(|n| n.parse::<usize>().ok());
            if let (Some(id), Some(bytes)) = (id, sd.read(&path)) {
                if Clim::parse(&bytes).is_ok() {
                    self.custom.insert(id, bytes);
                }
            }
        }
        for path in sd.files_in(SD_FOLDER) {
            let file = path.rsplit('/').next().and_then(|name| name.strip_suffix(".bin")).and_then(|n| n.parse::<usize>().ok());
            if let (Some(file), Some(bytes)) = (file, sd.read(&path)) {
                if decode(&bytes).is_ok() {
                    self.overrides.insert(file, bytes);
                }
            }
        }
    }

    /// Reads the pictures of the SD card again when another part of the studio changed them (a pack). The changes that are not
    /// saved stay.
    pub fn follow_card(&mut self, sd: Option<&SdCard>) {
        let card = gen6_ui::item_menu::card_generation();
        if card == self.card {
            return;
        }
        self.card = card;
        let changed: Vec<(usize, Vec<u8>)> = self.pending.iter().filter_map(|file| Some((*file, self.overrides.get(file)?.clone()))).collect();
        let new_items: Vec<(usize, Vec<u8>)> = self.custom_pending.iter().filter_map(|id| Some((*id, self.custom.get(id)?.clone()))).collect();
        self.load_card(sd);
        for (file, bytes) in changed {
            self.overrides.insert(file, bytes);
            self.pending.insert(file);
        }
        for (id, bytes) in new_items {
            self.custom.insert(id, bytes);
            self.custom_pending.insert(id);
        }
    }

    /// True when a picture changed and was not saved.
    pub fn changed(&self) -> bool {
        !self.pending.is_empty() || !self.custom_pending.is_empty()
    }

    /// True when a picture comes from the SD card.
    pub fn from_card(&self) -> bool {
        self.overrides.keys().any(|file| !self.pending.contains(file)) || self.custom.keys().any(|id| !self.custom_pending.contains(id))
    }

    /// The file of the picture of an item, when it has one of its own.
    pub fn file_of(item: usize) -> Option<usize> {
        gen6_core::item_icons::file_of(item)
    }

    /// The compressed file as the user sees it: the changes first, then the SD card, then the archive.
    fn compressed(&self, file: usize) -> Option<Vec<u8>> {
        self.overrides.get(&file).cloned().or_else(|| self.garc.as_ref()?.first_file(file).map(|bytes| bytes.to_vec()))
    }

    /// The decoded picture of an item (30 × 30 pixels of RGBA), when it has one.
    pub fn rgba(&self, item: usize) -> Option<Vec<u8>> {
        if Self::is_custom(item) {
            let own = self.custom.get(&item).and_then(|bytes| Clim::parse(bytes).ok()).and_then(|clim| clim.to_rgba().ok());
            return own.or_else(|| self.fallbacks.get(&item).and_then(|shown| self.rgba(*shown)));
        }
        decode(&self.compressed(Self::file_of(item)?)?).ok()
    }

    /// The texture of an item picture.
    pub fn texture(&mut self, ctx: &egui::Context, item: usize) -> Option<egui::TextureHandle> {
        self.retired.tick(ctx);
        if let Some(found) = self.textures.get(&item) {
            return found.clone();
        }
        let made = self.rgba(item).map(|rgba| gen6_ui::textures::load(ctx, format!("item_icon_{item}"), egui::ColorImage::from_rgba_unmultiplied([SIZE, SIZE], &rgba), gen6_ui::textures::icon_filter(&rgba)));
        self.textures.insert(item, made.clone());
        made
    }

    /// Gives the picture of an item a new look: a PNG file of 30 × 30 pixels. The change is kept until it is saved.
    pub fn import(&mut self, item: usize, path: &std::path::Path) -> Result<(), String> {
        if !Self::has_own(item) {
            return Err("This item has no picture of its own.".into());
        }
        let image = image::open(path).map_err(|error| format!("{}: {error}", path.display()))?.to_rgba8();
        if image.width() as usize != SIZE || image.height() as usize != SIZE {
            return Err(format!("The picture must have {SIZE} × {SIZE} pixels. This image has {} × {}.", image.width(), image.height()));
        }
        self.import_rgba(item, image.as_raw())
    }

    /// Gives an item a picture from its pixels (RGBA, 30 × 30). Save writes it.
    pub fn import_rgba(&mut self, item: usize, rgba: &[u8]) -> Result<(), String> {
        if !Self::has_own(item) {
            return Err("This item has no picture of its own.".into());
        }
        let clim = Clim::from_rgba_icon(SIZE, SIZE, rgba)?;
        if Self::is_custom(item) {
            self.custom.insert(item, clim.to_bytes());
            self.custom_pending.insert(item);
            self.retired.forget(&mut self.textures, &item);
            return Ok(());
        }
        let file = Self::file_of(item).ok_or("This item has no picture of its own.")?;
        self.overrides.insert(file, gen6_core::lz::compress_lz11(&clim.to_bytes()));
        self.pending.insert(file);
        self.retired.forget_all(&mut self.textures);
        Ok(())
    }

    /// Writes the picture of an item as a PNG file.
    pub fn export(&self, item: usize, path: &std::path::Path) -> Result<(), String> {
        let rgba = self.rgba(item).ok_or("This item has no picture of its own.")?;
        image::save_buffer(path, &rgba, SIZE as u32, SIZE as u32, image::ColorType::Rgba8).map_err(|error| format!("{}: {error}", path.display()))
    }

    /// Writes the pictures that changed on the SD card, and tells the game.
    pub fn save(&mut self, sd: &SdCard) -> Result<(), String> {
        let mut files: Vec<usize> = self.pending.iter().copied().collect();
        files.sort_unstable();
        for file in files {
            let path = sd_path(file);
            sd.write(&path, &self.overrides[&file]).and_then(|_| sd.mark_changed(&path))?;
            self.pending.remove(&file);
        }
        // The pictures of the new items.
        let mut custom: Vec<usize> = self.custom_pending.iter().copied().collect();
        custom.sort_unstable();
        for id in custom {
            let path = format!("item/custom/{id}.bclim");
            sd.write(&path, &self.custom[&id]).and_then(|_| sd.mark_changed(&path))?;
            self.custom_pending.remove(&id);
        }
        Ok(())
    }

    /// Forgets the picture of a new item that was deleted.
    pub fn forget_custom(&mut self, item: usize) {
        self.custom.remove(&item);
        self.custom_pending.remove(&item);
        self.fallbacks.remove(&item);
        self.retired.forget(&mut self.textures, &item);
    }
}

use gen6_core::item_icons::decode;

#[cfg(test)]
mod test {
    use super::*;
    use gen6_core::item_icons::{ICON_FILES, ICON_FILES_X_Y, NO_ICON, NO_ICON_X_Y};

    #[test]
    fn the_pictures_of_the_items_are_found_changed_and_saved() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let mut icons = ItemIcons::default();
        icons.open(&Dump::open(&root).unwrap());
        // The Master Ball and the Potion have a picture of 30 × 30 pixels with some pixels that show. The last item is one of the
        // newest of each game.
        let newest = if gen6_core::game::Game::current().is_x_y() { 700 } else { 775 };
        for item in [1, 17, 50, newest] {
            let rgba = icons.rgba(item).unwrap_or_else(|| panic!("the item {item} has a picture"));
            assert_eq!(rgba.len(), SIZE * SIZE * 4);
            assert!(rgba.chunks(4).filter(|p| p[3] > 200).count() > 100, "the picture of the item {item} is not empty");
        }
        assert!(icons.rgba(0).is_none(), "no item, no picture");
        let (table, none): (&[u16], u16) = if gen6_core::game::Game::current().is_x_y() { (&ICON_FILES_X_Y, NO_ICON_X_Y) } else { (&ICON_FILES, NO_ICON) };
        let missing = (1..table.len()).filter(|&i| table[i] != none && icons.rgba(i).is_none()).count();
        assert_eq!(missing, 0, "every picture of the table is in the archive");

        // Export, change a pixel, import, save, read the SD card again.
        let folder = std::env::temp_dir().join(format!("gen6_item_icons_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open(folder.to_str().unwrap()).unwrap();
        let png = folder.join("potion.png");
        icons.export(17, &png).unwrap();
        let mut picture = image::open(&png).unwrap().to_rgba8();
        assert_eq!(picture.as_raw(), &icons.rgba(17).unwrap());
        picture.put_pixel(15, 15, image::Rgba([248, 0, 0, 255]));
        picture.save(&png).unwrap();
        icons.import(17, &png).unwrap();
        assert!(icons.changed());
        assert_eq!(icons.rgba(17).unwrap()[(15 * SIZE + 15) * 4..][..4], [255, 0, 0, 255]);
        icons.save(&sd).unwrap();
        assert!(!icons.changed());
        let mut again = ItemIcons::default();
        again.open(&Dump::open(&root).unwrap());
        again.load_card(Some(&sd));
        assert!(again.from_card());
        assert_eq!(again.rgba(17), icons.rgba(17));
        // A picture of another size, and an item without a picture, are refused.
        let wrong = folder.join("wrong.png");
        image::RgbaImage::new(10, 10).save(&wrong).unwrap();
        assert!(again.import(17, &wrong).unwrap_err().contains("30 × 30"));
        assert!(again.import(0, &png).is_err());
        let _ = std::fs::remove_dir_all(&folder);
    }
}
