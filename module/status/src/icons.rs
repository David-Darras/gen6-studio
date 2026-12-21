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

//! The icons of the status conditions.
//!
//! The game has six icons: paralysis, sleep, freeze, burn, poison and bad poison. Each language has its own files. The user can give
//! any of them another picture: a PNG file that has the size of the icon of the game. It goes on the SD card as a BCLIM file of the
//! format RGBA4, the format that the layouts read, in `status/icon/<number>.bclim` (English) or
//! `status/icon/<language>/<number>.bclim`.

use gen6_core::text::LANGUAGES;
use gen6_core::{Clim, SdCard};
use gen6_species_base::battle_icons;
use gen6_ui::egui;
use std::collections::{HashMap, HashSet};

/// The folder of the icons on the SD card.
pub const SD_FOLDER: &str = "status/icon";
/// The place of English in `LANGUAGES`.
pub const ENGLISH: usize = 2;
/// The number of icons.
pub const COUNT: usize = battle_icons::STATUS_ICONS;

/// Where an icon is on the SD card: the number is 1 to 7 (7 is the new condition), the language is its place in `LANGUAGES`.
pub fn sd_path(number: usize, language: usize) -> String {
    match LANGUAGES.get(language) {
        Some(other) if language != ENGLISH => format!("{SD_FOLDER}/{}/{number}.bclim", other.folder),
        _ => format!("{SD_FOLDER}/{number}.bclim"),
    }
}

fn parse_path(path: &str) -> Option<(usize, usize)> {
    let parts: Vec<&str> = path.strip_prefix(SD_FOLDER)?.trim_start_matches('/').split('/').collect();
    let number = |name: &str| name.strip_suffix(".bclim").and_then(|n| n.parse::<usize>().ok()).filter(|n| (1..=crate::custom::ICON).contains(n));
    match parts.as_slice() {
        [file] => number(file).map(|n| (n, ENGLISH)),
        [folder, file] => Some((number(file)?, LANGUAGES.iter().position(|language| language.folder == *folder)?)),
        _ => None,
    }
}

/// An icon of the user: the number (1 to 6) and the language.
type Key = (usize, usize);

/// The icons that the user changed, and their textures.
#[derive(Default)]
pub struct StatusIcons {
    overrides: HashMap<Key, Vec<u8>>,
    pending: HashSet<Key>,
    removed: HashSet<Key>,
    textures: HashMap<Key, Option<egui::TextureHandle>>,
    retired: gen6_ui::retired::Retired,
}

/// The size of an icon of the game: the pictures of the user must have it.
pub fn game_size(number: usize) -> Option<(usize, usize)> {
    if number == crate::custom::ICON {
        return Some((crate::draw::WIDTH, crate::draw::HEIGHT));
    }
    battle_icons::status_rgba_in(number, ENGLISH).map(|(w, h, _)| (w, h))
}

impl StatusIcons {
    /// Reads the icons of the SD card again, and forgets the changes that were not saved.
    pub fn load_card(&mut self, sd: Option<&SdCard>) {
        self.overrides.clear();
        self.pending.clear();
        self.removed.clear();
        self.retired.forget_all(&mut self.textures);
        let Some(sd) = sd else { return };
        for path in sd.files_in(SD_FOLDER) {
            if let (Some(key), Some(bytes)) = (parse_path(&path), sd.read(&path)) {
                if Self::decode(key.0, &bytes).is_ok() {
                    self.overrides.insert(key, bytes);
                }
            }
        }
    }

    fn decode(number: usize, bytes: &[u8]) -> Result<Vec<u8>, String> {
        let (width, height) = game_size(number).ok_or("The icons of the game are not loaded.")?;
        gen6_core::clim::decode_sized(bytes, width, height)
    }

    /// True when an icon changed and was not saved.
    pub fn changed(&self) -> bool {
        !self.pending.is_empty() || !self.removed.is_empty()
    }

    /// True when an icon comes from the SD card.
    pub fn from_card(&self) -> bool {
        self.overrides.keys().any(|key| !self.pending.contains(key))
    }

    /// True when the icon has a picture of the user in this language.
    pub fn has_override(&self, number: usize, language: usize) -> bool {
        self.overrides.contains_key(&(number, language))
    }

    /// The pixels of an icon: the picture of the user, or the picture of the game.
    pub fn rgba(&self, number: usize, language: usize) -> Option<Vec<u8>> {
        if let Some(bytes) = self.overrides.get(&(number, language)) {
            return Self::decode(number, bytes).ok();
        }
        battle_icons::status_rgba_in(number, language).map(|(_, _, rgba)| rgba)
    }

    /// The texture of an icon.
    pub fn texture(&mut self, ctx: &egui::Context, number: usize, language: usize) -> Option<egui::TextureHandle> {
        self.retired.tick(ctx);
        if let Some(found) = self.textures.get(&(number, language)) {
            return found.clone();
        }
        let size = game_size(number)?;
        let made = self.rgba(number, language).map(|rgba| gen6_ui::textures::load(ctx, format!("status_icon_{number}_{language}"), egui::ColorImage::from_rgba_unmultiplied([size.0, size.1], &rgba), egui::TextureOptions::NEAREST));
        self.textures.insert((number, language), made.clone());
        made
    }

    /// Gives an icon a picture: the pixels (RGBA) must have the size of the icon of the game. The change is kept until it is saved.
    pub fn import_rgba(&mut self, number: usize, language: usize, pixels: &[u8]) -> Result<(), String> {
        let (width, height) = game_size(number).ok_or("The icons of the game are not loaded.")?;
        let clim = Clim::from_rgba4(width, height, pixels)?;
        self.overrides.insert((number, language), clim.to_bytes());
        self.pending.insert((number, language));
        self.removed.remove(&(number, language));
        self.retired.forget(&mut self.textures, &(number, language));
        Ok(())
    }

    /// Gives an icon a picture in every language (the new condition has no icon in the game: every language needs the file).
    pub fn import_rgba_everywhere(&mut self, number: usize, pixels: &[u8]) -> Result<(), String> {
        for language in 0..LANGUAGES.len() {
            self.import_rgba(number, language, pixels)?;
        }
        Ok(())
    }

    /// Gives an icon a PNG file.
    pub fn import(&mut self, number: usize, language: usize, path: &std::path::Path) -> Result<(), String> {
        let (width, height) = game_size(number).ok_or("The icons of the game are not loaded.")?;
        let image = image::open(path).map_err(|error| format!("{}: {error}", path.display()))?.to_rgba8();
        if image.width() as usize != width || image.height() as usize != height {
            return Err(format!("The icon must have {width} × {height} pixels. This image has {} × {}.", image.width(), image.height()));
        }
        self.import_rgba(number, language, &image.into_raw())
    }

    /// Writes an icon as a PNG file.
    pub fn export(&self, number: usize, language: usize, path: &std::path::Path) -> Result<(), String> {
        let (width, height) = game_size(number).ok_or("The icons of the game are not loaded.")?;
        let rgba = self.rgba(number, language).ok_or("This icon cannot be read.")?;
        image::save_buffer(path, &rgba, width as u32, height as u32, image::ColorType::Rgba8).map_err(|error| format!("{}: {error}", path.display()))
    }

    /// Takes the picture of the user away in a language: the icon of the game comes back.
    pub fn reset(&mut self, number: usize, language: usize) {
        if self.overrides.remove(&(number, language)).is_some() {
            self.pending.remove(&(number, language));
            self.removed.insert((number, language));
            self.retired.forget(&mut self.textures, &(number, language));
        }
    }

    /// Takes all the pictures of the user away.
    pub fn reset_all(&mut self) {
        let keys: Vec<Key> = self.overrides.keys().copied().collect();
        for (number, language) in keys {
            self.reset(number, language);
        }
    }

    /// Writes the icons that changed on the SD card, removes the ones that were reset, and tells the game.
    pub fn save(&mut self, sd: &SdCard) -> Result<(), String> {
        let mut changed: Vec<Key> = self.pending.iter().copied().collect();
        changed.sort_unstable();
        for key in changed {
            let path = sd_path(key.0, key.1);
            sd.write(&path, &self.overrides[&key]).and_then(|_| sd.mark_changed(&path))?;
            self.pending.remove(&key);
        }
        let mut removed: Vec<Key> = self.removed.iter().copied().collect();
        removed.sort_unstable();
        for key in removed {
            sd.remove(&sd_path(key.0, key.1))?;
            self.removed.remove(&key);
        }
        Ok(())
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn the_paths_go_both_ways() {
        let spanish = LANGUAGES.iter().position(|language| language.folder != LANGUAGES[ENGLISH].folder).unwrap();
        assert_eq!(sd_path(3, ENGLISH), "status/icon/3.bclim");
        for (number, language) in [(1, ENGLISH), (6, spanish)] {
            assert_eq!(parse_path(&sd_path(number, language)), Some((number, language)));
        }
        assert_eq!(parse_path("status/icon/7.bclim"), Some((7, ENGLISH)));
        assert_eq!(parse_path("status/icon/8.bclim"), None);
        assert_eq!(parse_path("status/icon/0.bclim"), None);
    }

    /// With the dump of the game: the six icons are read, one is changed, saved, read again and reset.
    #[test]
    fn an_icon_is_changed_saved_and_reset() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        battle_icons::load(&gen6_core::Dump::open(&root).unwrap());
        for number in 1..=COUNT {
            let (width, height) = game_size(number).unwrap_or_else(|| panic!("icon {number} is missing"));
            println!("status icon {number}: {width} x {height}");
        }
        let folder = std::env::temp_dir().join(format!("gen6_status_icons_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open(folder.to_str().unwrap()).unwrap();
        let (width, height) = game_size(1).unwrap();
        let red = [255u8, 0, 0, 255].repeat(width * height);
        let mut icons = StatusIcons::default();
        icons.import_rgba(1, ENGLISH, &red).unwrap();
        assert!(icons.changed() && icons.has_override(1, ENGLISH));
        icons.save(&sd).unwrap();
        assert!(!icons.changed() && sd.read("status/icon/1.bclim").is_some());
        let mut again = StatusIcons::default();
        again.load_card(Some(&sd));
        assert!(again.from_card());
        assert_eq!(again.rgba(1, ENGLISH).unwrap()[..4], [255, 0, 0, 255]);
        again.reset_all();
        again.save(&sd).unwrap();
        assert!(sd.read("status/icon/1.bclim").is_none());
        let wrong = folder.join("wrong.png");
        image::RgbaImage::new(3, 3).save(&wrong).unwrap();
        assert!(again.import(1, ENGLISH, &wrong).unwrap_err().contains("pixels"));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
