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

//! The pictures of an archive of Pokémon-Amie where each file is a compressed picture of the game: the Poké Puffs (the archive 146, one file
//! for each Poké Puff) and the backgrounds (the archive 145). A picture that the user changed goes on the SD card with the bytes of the file
//! of the archive, in `<folder>/<file>.bin`.

use sango_core::{Clim, Dump, Garc, SdCard};
use std::collections::{HashMap, HashSet};

pub const PUFF_ARCHIVE: usize = 146;
pub const PUFF_FOLDER: &str = "amie/puff";
pub const BACKGROUND_ARCHIVE: usize = 145;
pub const BACKGROUND_FOLDER: &str = "amie/background";

/// The pictures of an archive: the ones of the game, the ones of the SD card and the changes that are not saved.
pub struct Pictures {
    archive: usize,
    folder: &'static str,
    garc: Option<Garc>,
    /// The files of the SD card, and the changes: the compressed bytes of each file.
    overrides: HashMap<usize, Vec<u8>>,
    /// The files that changed and are not saved yet.
    pending: HashSet<usize>,
    /// Counts the changes: the box of the picture makes its texture again.
    pub generation: u64,
}

impl Pictures {
    pub fn new(archive: usize, folder: &'static str) -> Pictures {
        Pictures { archive, folder, garc: None, overrides: HashMap::new(), pending: HashSet::new(), generation: 0 }
    }

    fn path(&self, file: usize) -> String {
        format!("{}/{file}.bin", self.folder)
    }

    /// The number of files of the archive.
    pub fn count(&self) -> usize {
        self.garc.as_ref().map_or(0, |g| g.file_count())
    }

    /// Opens the archive of a dump and reads the files of the SD card.
    pub fn open(&mut self, dump: &Dump, sd: &SdCard) {
        self.garc = Garc::open(&dump.archive(self.archive)).ok();
        self.overrides.clear();
        self.pending.clear();
        for file in 0..self.count() {
            if let Some(bytes) = sd.read(&self.path(file)) {
                if Self::decode(&bytes).is_ok() {
                    self.overrides.insert(file, bytes);
                }
            }
        }
        self.generation += 1;
    }

    fn decode(compressed: &[u8]) -> Result<Clim, String> {
        let bytes = if sango_core::lz::is_compressed(compressed) { sango_core::lz::decompress(compressed)? } else { compressed.to_vec() };
        Clim::parse(&bytes)
    }

    fn game_bytes(&self, file: usize) -> Option<Vec<u8>> {
        self.garc.as_ref()?.first_file(file).map(<[u8]>::to_vec)
    }

    /// The picture as the user has it: its size and its RGBA pixels.
    pub fn rgba(&self, file: usize) -> Option<(usize, usize, Vec<u8>)> {
        let bytes = self.overrides.get(&file).cloned().or_else(|| self.game_bytes(file))?;
        let clim = Self::decode(&bytes).ok()?;
        Some((clim.width(), clim.height(), clim.to_rgba().ok()?))
    }

    /// True when the picture is not the one of the game.
    pub fn differs(&self, file: usize) -> bool {
        self.overrides.get(&file).is_some_and(|bytes| Some(bytes) != self.game_bytes(file).as_ref())
    }

    /// True when a change is not saved.
    pub fn changed(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Gives the picture new pixels (the size of the picture). Save writes it.
    pub fn import(&mut self, file: usize, rgba: &[u8]) -> Result<(), String> {
        let bytes = self.overrides.get(&file).cloned().or_else(|| self.game_bytes(file)).ok_or("This Poké Puff has no picture.")?;
        let clim = Self::decode(&bytes)?.with_rgba(rgba)?;
        self.overrides.insert(file, sango_core::lz::compress_lz11(&clim.to_bytes()));
        self.pending.insert(file);
        self.generation += 1;
        Ok(())
    }

    /// Puts the picture of the game back. Save removes the file of the SD card.
    pub fn reset(&mut self, file: usize) {
        self.overrides.remove(&file);
        self.pending.insert(file);
        self.generation += 1;
    }

    /// Writes the pictures that changed on the SD card, and tells the game.
    pub fn save(&mut self, sd: &SdCard) -> Result<(), String> {
        let mut files: Vec<usize> = self.pending.iter().copied().collect();
        files.sort_unstable();
        for file in files {
            let place = self.path(file);
            match self.overrides.get(&file) {
                Some(bytes) => sd.write(&place, bytes).map(|_| ())?,
                None => sd.remove(&place).map(|_| ())?,
            }
            sd.mark_changed(&place)?;
            self.pending.remove(&file);
        }
        Ok(())
    }

    /// Forgets the changes that are not saved.
    pub fn discard(&mut self, sd: &SdCard) {
        let pending: Vec<usize> = self.pending.drain().collect();
        for file in pending {
            match sd.read(&self.path(file)) {
                Some(bytes) => self.overrides.insert(file, bytes),
                None => self.overrides.remove(&file),
            };
        }
        self.generation += 1;
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// With the dump (SANGO_DUMP): a picture is changed, saved, read again, then the picture of the game is put back.
    #[test]
    fn a_picture_is_changed_saved_and_put_back() {
        let Ok(root) = std::env::var("SANGO_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        let folder = std::env::temp_dir().join(format!("sango_amie_pictures_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open(folder.to_str().unwrap()).unwrap();
        let mut pictures = Pictures::new(PUFF_ARCHIVE, PUFF_FOLDER);
        pictures.open(&dump, &sd);
        let (width, height, mut rgba) = pictures.rgba(0).expect("the first Poké Puff has a picture");
        assert!(width > 8 && height > 8, "{width} x {height}");
        let at = (height / 2 * width + width / 2) * 4;
        rgba[at..at + 4].copy_from_slice(&[255, 0, 0, 255]);
        pictures.import(0, &rgba).unwrap();
        assert!(pictures.differs(0) && pictures.changed());
        pictures.save(&sd).unwrap();
        assert!(sd.read(&pictures.path(0)).is_some() && !pictures.changed());
        let mut again = Pictures::new(PUFF_ARCHIVE, PUFF_FOLDER);
        again.open(&dump, &sd);
        assert_eq!(again.rgba(0).unwrap().2[at..at + 4], [255, 0, 0, 255]);
        again.reset(0);
        again.save(&sd).unwrap();
        assert!(sd.read(&again.path(0)).is_none() && !again.differs(0));
        let _ = std::fs::remove_dir_all(folder);
    }

    /// With the dump (SANGO_DUMP): the compressed icon and the wallpaper of a background can be read, changed and read again.
    #[test]
    fn a_background_wallpaper_is_changed() {
        let Ok(root) = std::env::var("SANGO_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        let folder = std::env::temp_dir().join(format!("sango_amie_background_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open(folder.to_str().unwrap()).unwrap();
        let mut pictures = Pictures::new(BACKGROUND_ARCHIVE, BACKGROUND_FOLDER);
        pictures.open(&dump, &sd);
        assert_eq!(pictures.count(), 241);
        let (w, h, mut rgba) = pictures.rgba(1).unwrap();
        assert_eq!((w, h), (320, 240));
        assert_eq!(pictures.rgba(0).unwrap().0, 40);
        assert_eq!(pictures.rgba(145).unwrap().0, 40);
        assert_eq!(pictures.rgba(146).unwrap().0, 320);
        assert_eq!(pictures.rgba(2).unwrap().0, 38);
        assert_eq!(pictures.rgba(147).unwrap().0, 38);
        rgba[..4].copy_from_slice(&[255, 255, 255, 255]);
        pictures.import(1, &rgba).unwrap();
        pictures.save(&sd).unwrap();
        let mut again = Pictures::new(BACKGROUND_ARCHIVE, BACKGROUND_FOLDER);
        again.open(&dump, &sd);
        assert!(again.differs(1) && !again.differs(0));
        let _ = std::fs::remove_dir_all(folder);
    }
}
