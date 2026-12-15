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

//! The designs of the training bags: the pictures `sand_bag00` to `sand_bag26` of the layout of the Super Training screens (the file 0 of the
//! archive 28). The picture 0 is the plain bag, the picture `n` is the design of the bag `n`. The pictures are 20 × 50 pixels.
//!
//! A design that the user changed goes on the SD card in `layout/28/0.bin`: the whole file of the layout, as the Layout page writes it.

use sango_core::{Dump, Garc, SdCard};
use sango_layout::bundle::Bundle;
use sango_layout::tex;

pub const ARCHIVE: usize = 28;
pub const PATH: &str = "layout/28/0.bin";

fn name(bag: usize) -> String {
    format!("sand_bag{bag:02}.bclim")
}

/// The designs of the bags: the layout of the game, the layout of the SD card and the changes that are not saved.
#[derive(Default)]
pub struct BagPictures {
    game: Option<Bundle>,
    now: Option<Bundle>,
    pending: bool,
    /// Counts the changes: the box of the picture makes its texture again.
    pub generation: u64,
}

impl BagPictures {
    /// Opens the archive of a dump and reads the file of the SD card.
    pub fn open(&mut self, dump: &Dump, sd: &SdCard) {
        self.game = Garc::open(&dump.archive(ARCHIVE)).ok().and_then(|garc| Bundle::parse(garc.first_file(0)?).ok());
        self.now = sd.read(PATH).and_then(|bytes| Bundle::parse(&bytes).ok()).or_else(|| self.game.clone());
        self.pending = false;
        self.generation += 1;
    }

    /// The design of a bag: its size and its RGBA pixels.
    pub fn rgba(&self, bag: usize) -> Option<(usize, usize, Vec<u8>)> {
        let file = self.now.as_ref()?.darc.find(&name(bag))?;
        let picture = tex::decode(&file.data).ok()?;
        Some((picture.width, picture.height, picture.rgba))
    }

    /// True when the design is not the one of the game.
    pub fn differs(&self, bag: usize) -> bool {
        let data = |bundle: &Option<Bundle>| bundle.as_ref().and_then(|b| b.darc.find(&name(bag)).map(|f| f.data.clone()));
        data(&self.now) != data(&self.game)
    }

    /// True when a change is not saved.
    pub fn changed(&self) -> bool {
        self.pending
    }

    /// Gives a bag a new design (the size of the picture). Save writes it.
    pub fn import(&mut self, bag: usize, rgba: &[u8]) -> Result<(), String> {
        let bundle = self.now.as_mut().ok_or("The layout of Super Training is not in the dump.")?;
        let original = bundle.darc.find(&name(bag)).ok_or("This bag has no design.")?.data.clone();
        let data = tex::encode(&original, rgba)?;
        bundle.darc.replace(&name(bag), data);
        self.pending = true;
        self.generation += 1;
        Ok(())
    }

    /// Puts the design of the game back.
    pub fn reset(&mut self, bag: usize) {
        let original = self.game.as_ref().and_then(|b| b.darc.find(&name(bag)).map(|f| f.data.clone()));
        if let (Some(bundle), Some(data)) = (self.now.as_mut(), original) {
            bundle.darc.replace(&name(bag), data);
            self.pending = true;
            self.generation += 1;
        }
    }

    /// Writes the layout on the SD card, or removes the file when it is the one of the game. Tells the game.
    pub fn save(&mut self, sd: &SdCard) -> Result<(), String> {
        if !self.pending {
            return Ok(());
        }
        let (Some(now), Some(game)) = (&self.now, &self.game) else { return Ok(()) };
        if now.to_bytes() == game.to_bytes() || now == game {
            sd.remove(PATH).map(|_| ())?;
        } else {
            sd.write(PATH, &now.to_bytes()).map(|_| ())?;
        }
        sd.mark_changed(PATH)?;
        self.pending = false;
        Ok(())
    }

    /// Forgets the changes that are not saved.
    pub fn discard(&mut self, sd: &SdCard) {
        if self.pending {
            self.now = sd.read(PATH).and_then(|bytes| Bundle::parse(&bytes).ok()).or_else(|| self.game.clone());
            self.pending = false;
            self.generation += 1;
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// With the dump (SANGO_DUMP): a design is changed, saved, read again, then the design of the game is put back.
    #[test]
    fn a_design_is_changed_saved_and_put_back() {
        let Ok(root) = std::env::var("SANGO_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        let folder = std::env::temp_dir().join(format!("sango_training_pictures_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open(folder.to_str().unwrap()).unwrap();
        let mut pictures = BagPictures::default();
        pictures.open(&dump, &sd);
        let (width, height, mut rgba) = pictures.rgba(3).expect("the bag 3 has a design");
        assert_eq!((width, height), (20, 50));
        let at = (25 * width + 10) * 4;
        rgba[at..at + 4].copy_from_slice(&[0, 255, 0, 255]);
        pictures.import(3, &rgba).unwrap();
        assert!(pictures.differs(3) && !pictures.differs(4) && pictures.changed());
        pictures.save(&sd).unwrap();
        assert!(sd.read(PATH).is_some());
        let mut again = BagPictures::default();
        again.open(&dump, &sd);
        assert_eq!(again.rgba(3).unwrap().2[at..at + 4], [0, 255, 0, 255]);
        again.reset(3);
        again.save(&sd).unwrap();
        assert!(sd.read(PATH).is_none());
        let _ = std::fs::remove_dir_all(folder);
    }
}
