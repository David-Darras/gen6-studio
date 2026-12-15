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

//! The pictures of the Poké Puffs: the 26 files of the archive 146 (a compressed picture of the game, one file for each Poké Puff). A picture
//! that the user changed goes on the SD card with the bytes of the file of the archive, in `amie/puff/<file>.bin`.

use sango_core::{Clim, Dump, Garc, SdCard};
use std::collections::{HashMap, HashSet};

pub const ARCHIVE: usize = 146;
pub const FOLDER: &str = "amie/puff";

fn path(file: usize) -> String {
    format!("{FOLDER}/{file}.bin")
}

/// The pictures of the Poké Puffs: the ones of the game, the ones of the SD card and the changes that are not saved.
#[derive(Default)]
pub struct PuffPictures {
    garc: Option<Garc>,
    /// The files of the SD card, and the changes: the compressed bytes of each file.
    overrides: HashMap<usize, Vec<u8>>,
    /// The files that changed and are not saved yet.
    pending: HashSet<usize>,
    /// Counts the changes: the box of the picture makes its texture again.
    pub generation: u64,
}

impl PuffPictures {
    /// Opens the archive of a dump and reads the files of the SD card.
    pub fn open(&mut self, dump: &Dump, sd: &SdCard) {
        self.garc = Garc::open(&dump.archive(ARCHIVE)).ok();
        self.overrides.clear();
        self.pending.clear();
        for file in 0..self.garc.as_ref().map_or(0, |g| g.file_count()) {
            if let Some(bytes) = sd.read(&path(file)) {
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
            let place = path(file);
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
            match sd.read(&path(file)) {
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
        let mut pictures = PuffPictures::default();
        pictures.open(&dump, &sd);
        let (width, height, mut rgba) = pictures.rgba(0).expect("the first Poké Puff has a picture");
        assert!(width > 8 && height > 8, "{width} x {height}");
        let at = (height / 2 * width + width / 2) * 4;
        rgba[at..at + 4].copy_from_slice(&[255, 0, 0, 255]);
        pictures.import(0, &rgba).unwrap();
        assert!(pictures.differs(0) && pictures.changed());
        pictures.save(&sd).unwrap();
        assert!(sd.read(&path(0)).is_some() && !pictures.changed());
        let mut again = PuffPictures::default();
        again.open(&dump, &sd);
        assert_eq!(again.rgba(0).unwrap().2[at..at + 4], [255, 0, 0, 255]);
        again.reset(0);
        again.save(&sd).unwrap();
        assert!(sd.read(&path(0)).is_none() && !again.differs(0));
        let _ = std::fs::remove_dir_all(folder);
    }
}
