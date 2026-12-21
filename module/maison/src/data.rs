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

//! The data of the Battle Maison, read from the archives of the game and written for the SD card.
//!
//! The game has five archives:
//! - the Pokémon sets of the Normal Maison (182), of the Super Maison (184) and of the Inverse Battles (186): 999 files of 16 bytes each;
//! - the Trainers of the Normal Maison (183, 129 files; 123 in X and Y) and of the Super Maison (185, 217 files; 211 in X and Y).
//!
//! A Pokémon set is a Pokémon with its moves, its item and its nature: `u16` species, 4 × `u16` moves, `u8` EV bits, `u8` nature, `u16` item
//! and `u16` form. The Pokémon are always at level 50. The EV bits are one for each stat (HP, Attack, Defense, Speed, Sp. Atk, Sp. Def):
//! the game gives 510 EVs, shared between the stats that are on, 255 at most to each.
//!
//! A Trainer is a class (`u16`), the number of sets that it can use (`u16`) and the list of the numbers of these sets (`u16` each). Some files
//! of the game end with `0xFFFF` as padding: the page does not write it, the game reads only the number of sets that the file says. At each
//! battle the game draws the Pokémon of the Trainer from its list.
//!
//! A file that changed goes on the SD card with the bytes of the file of the archive, in `maison/<folder>/<file>.bin`.

use sango_core::{Dump, Garc, SdCard};

/// The archives of the sets: Normal, Super, Inverse.
pub const SET_ARCHIVES: [usize; 3] = [182, 184, 186];
/// The archives of the Trainers: Normal, Super.
pub const TRAINER_ARCHIVES: [usize; 2] = [183, 185];
pub const SET_FOLDERS: [&str; 3] = ["maison/set_normal", "maison/set_super", "maison/set_inverse"];
pub const TRAINER_FOLDERS: [&str; 2] = ["maison/trainer_normal", "maison/trainer_super"];
/// The files of texts with the names of the Trainers: Normal, Super.
pub const NAME_FILES: [usize; 2] = [154, 153];
/// The number of sets in an archive of sets.
pub const SETS: usize = 999;
pub const SET_SIZE: usize = 16;
/// The most sets that a Trainer can have in its list.
pub const MOST_SETS: usize = 400;

/// A Pokémon set.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Set {
    pub species: u16,
    pub moves: [u16; 4],
    /// The bits of the stats that get EVs: 0 HP, 1 Attack, 2 Defense, 3 Speed, 4 Sp. Atk, 5 Sp. Def.
    pub evs: u8,
    pub nature: u8,
    pub item: u16,
    pub form: u16,
}

impl Set {
    pub fn from_bytes(bytes: &[u8]) -> Option<Set> {
        if bytes.len() != SET_SIZE {
            return None;
        }
        let u16_at = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
        Some(Set { species: u16_at(0), moves: [u16_at(2), u16_at(4), u16_at(6), u16_at(8)], evs: bytes[10], nature: bytes[11], item: u16_at(12), form: u16_at(14) })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(SET_SIZE);
        out.extend_from_slice(&self.species.to_le_bytes());
        for m in self.moves {
            out.extend_from_slice(&m.to_le_bytes());
        }
        out.push(self.evs);
        out.push(self.nature);
        out.extend_from_slice(&self.item.to_le_bytes());
        out.extend_from_slice(&self.form.to_le_bytes());
        out
    }
}

/// A Trainer of the Battle Maison.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Trainer {
    pub class: u16,
    /// The numbers of the sets that the Trainer can use (0 is the first set of the archive).
    pub sets: Vec<u16>,
}

impl Trainer {
    pub fn from_bytes(bytes: &[u8]) -> Option<Trainer> {
        if bytes.len() < 4 {
            return None;
        }
        let count = u16::from_le_bytes([bytes[2], bytes[3]]) as usize;
        if 4 + count * 2 > bytes.len() {
            return None;
        }
        Some(Trainer { class: u16::from_le_bytes([bytes[0], bytes[1]]), sets: (0..count).map(|i| u16::from_le_bytes([bytes[4 + i * 2], bytes[5 + i * 2]])).collect() })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + self.sets.len() * 2);
        out.extend_from_slice(&self.class.to_le_bytes());
        out.extend_from_slice(&(self.sets.len() as u16).to_le_bytes());
        for s in &self.sets {
            out.extend_from_slice(&s.to_le_bytes());
        }
        out
    }
}

/// All the data of the page.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Maison {
    pub sets: [Vec<Set>; 3],
    pub trainers: [Vec<Trainer>; 2],
}

fn files(dump: &Dump, archive: usize) -> Result<Vec<Vec<u8>>, String> {
    let garc = Garc::open(&dump.archive(archive))?;
    Ok((0..garc.file_count()).map(|i| garc.first_file(i).map(<[u8]>::to_vec).unwrap_or_default()).collect())
}

impl Maison {
    /// Reads the five archives of the romfs.
    pub fn from_dump(dump: &Dump) -> Result<Maison, String> {
        let mut maison = Maison::default();
        for (n, archive) in SET_ARCHIVES.iter().enumerate() {
            maison.sets[n] = files(dump, *archive)?.iter().map(|b| Set::from_bytes(b)).collect::<Option<Vec<_>>>().ok_or_else(|| format!("The archive {archive} has a file that is not a Pokémon set."))?;
        }
        for (n, archive) in TRAINER_ARCHIVES.iter().enumerate() {
            maison.trainers[n] = files(dump, *archive)?.iter().map(|b| Trainer::from_bytes(b)).collect::<Option<Vec<_>>>().ok_or_else(|| format!("The archive {archive} has a file that is not a Trainer."))?;
        }
        Ok(maison)
    }

    /// The data of the SD card over the data of the game: a file that is not there or not right is the one of the game.
    pub fn from_card(game: &Maison, sd: &SdCard) -> Maison {
        let mut maison = game.clone();
        for (n, folder) in SET_FOLDERS.iter().enumerate() {
            for (i, set) in maison.sets[n].iter_mut().enumerate() {
                if let Some(found) = sd.read(&format!("{folder}/{i}.bin")).and_then(|b| Set::from_bytes(&b)) {
                    *set = found;
                }
            }
        }
        for (n, folder) in TRAINER_FOLDERS.iter().enumerate() {
            for (i, trainer) in maison.trainers[n].iter_mut().enumerate() {
                if let Some(found) = sd.read(&format!("{folder}/{i}.bin")).and_then(|b| Trainer::from_bytes(&b)) {
                    *trainer = found;
                }
            }
        }
        maison
    }

    /// Writes the files that differ from the game, removes the ones that are as in the game, and tells the game.
    pub fn write(&self, game: &Maison, sd: &SdCard) -> Result<(), String> {
        let one = |path: String, now: Vec<u8>, was: Vec<u8>| -> Result<(), String> {
            if now == was { sd.remove(&path).map(|_| ()) } else { sd.write(&path, &now).map(|_| ()) }.and_then(|()| sd.mark_changed(&path))
        };
        for (n, folder) in SET_FOLDERS.iter().enumerate() {
            for (i, (now, was)) in self.sets[n].iter().zip(&game.sets[n]).enumerate() {
                if now != was || sd.read(&format!("{folder}/{i}.bin")).is_some() {
                    one(format!("{folder}/{i}.bin"), now.to_bytes(), was.to_bytes())?;
                }
            }
        }
        for (n, folder) in TRAINER_FOLDERS.iter().enumerate() {
            for (i, (now, was)) in self.trainers[n].iter().zip(&game.trainers[n]).enumerate() {
                if now != was || sd.read(&format!("{folder}/{i}.bin")).is_some() {
                    one(format!("{folder}/{i}.bin"), now.to_bytes(), was.to_bytes())?;
                }
            }
        }
        Ok(())
    }

    /// The CSV text of the sets of a pool (0 Normal, 1 Super, 2 Inverse).
    pub fn sets_text(&self, pool: usize) -> String {
        let mut out = String::from("number,species,form,move1,move2,move3,move4,item,nature,evs\n");
        for (i, s) in self.sets[pool].iter().enumerate() {
            out += &format!("{},{},{},{},{},{},{},{},{},{}\n", i + 1, s.species, s.form, s.moves[0], s.moves[1], s.moves[2], s.moves[3], s.item, s.nature, s.evs);
        }
        out
    }

    /// Puts the lines of a CSV text over the sets of a pool. A line that is not right is left out. Gives how many were read.
    pub fn read_sets(&mut self, pool: usize, text: &str) -> usize {
        let mut read = 0;
        let count = self.sets[pool].len() as u64;
        for line in text.lines().skip(1) {
            let n: Vec<u64> = line.split(',').filter_map(|f| f.trim().parse().ok()).collect();
            if n.len() == 10 && (1..=count).contains(&n[0]) && n[1] <= 65535 && n[2] <= 65535 && n[3..7].iter().all(|v| *v <= 65535) && n[7] <= 65535 && n[8] <= 24 && n[9] <= 63 {
                self.sets[pool][n[0] as usize - 1] = Set { species: n[1] as u16, form: n[2] as u16, moves: [n[3] as u16, n[4] as u16, n[5] as u16, n[6] as u16], item: n[7] as u16, nature: n[8] as u8, evs: n[9] as u8 };
                read += 1;
            }
        }
        read
    }

    /// The CSV text of the Trainers of a rank (0 Normal, 1 Super): the sets are separated by spaces.
    pub fn trainers_text(&self, rank: usize) -> String {
        let mut out = String::from("number,class,sets\n");
        for (i, t) in self.trainers[rank].iter().enumerate() {
            let sets: Vec<String> = t.sets.iter().map(|s| (s + 1).to_string()).collect();
            out += &format!("{},{},{}\n", i + 1, t.class, sets.join(" "));
        }
        out
    }

    /// Puts the lines of a CSV text over the Trainers of a rank. Gives how many were read.
    pub fn read_trainers(&mut self, rank: usize, text: &str) -> usize {
        let mut read = 0;
        let (count, sets) = (self.trainers[rank].len() as u64, self.sets[rank.min(1)].len() as u64);
        for line in text.lines().skip(1) {
            let mut parts = line.splitn(3, ',');
            let (Some(number), Some(class), Some(list)) = (parts.next(), parts.next(), parts.next()) else { continue };
            let (Ok(number), Ok(class)) = (number.trim().parse::<u64>(), class.trim().parse::<u64>()) else { continue };
            let numbers: Option<Vec<u64>> = list.split_whitespace().map(|s| s.parse::<u64>().ok()).collect();
            let Some(numbers) = numbers else { continue };
            if (1..=count).contains(&number) && class <= 65535 && !numbers.is_empty() && numbers.len() <= MOST_SETS && numbers.iter().all(|s| (1..=sets).contains(s)) {
                self.trainers[rank][number as usize - 1] = Trainer { class: class as u16, sets: numbers.iter().map(|s| *s as u16 - 1).collect() };
                read += 1;
            }
        }
        read
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn sample() -> Maison {
        let set = Set { species: 6, moves: [1, 2, 3, 4], evs: 0b101, nature: 3, item: 100, form: 1 };
        Maison { sets: [vec![set; 5], vec![set; 5], vec![set; 5]], trainers: [vec![Trainer { class: 7, sets: vec![0, 1, 2] }; 3], vec![Trainer { class: 9, sets: vec![4, 3] }; 2]] }
    }

    fn card() -> (std::path::PathBuf, SdCard) {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let folder = std::env::temp_dir().join(format!("sango_maison_{}_{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open(folder.to_str().unwrap()).unwrap();
        (folder, sd)
    }

    #[test]
    fn a_set_and_a_trainer_keep_their_bytes() {
        let set = sample().sets[0][0];
        assert_eq!(Set::from_bytes(&set.to_bytes()), Some(set));
        assert!(Set::from_bytes(&[0; 15]).is_none());
        let odd = Trainer { class: 2, sets: vec![1, 2, 3] };
        let mut bytes = odd.to_bytes();
        assert_eq!(bytes.len(), 10);
        bytes.extend_from_slice(&[0xFF, 0xFF]);
        assert_eq!(Trainer::from_bytes(&bytes), Some(odd));
        assert!(Trainer::from_bytes(&[0, 0, 9, 0]).is_none());
    }

    #[test]
    fn only_the_files_that_changed_are_written() {
        let (folder, sd) = card();
        let game = sample();
        let mut now = game.clone();
        now.sets[1][2].item = 7;
        now.trainers[0][1].sets.push(4);
        now.write(&game, &sd).unwrap();
        assert!(sd.read("maison/set_super/2.bin").is_some() && sd.read("maison/set_super/1.bin").is_none());
        assert!(sd.read("maison/trainer_normal/1.bin").is_some() && sd.read("maison/trainer_normal/0.bin").is_none());
        assert_eq!(Maison::from_card(&game, &sd), now);
        game.write(&game, &sd).unwrap();
        assert!(sd.read("maison/set_super/2.bin").is_none());
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn the_csv_files_are_read_again() {
        let mut data = sample();
        let sets = data.sets_text(1);
        let trainers = data.trainers_text(0);
        let mut other = sample();
        other.sets[1][0].species = 99;
        other.trainers[0][0].sets.clear();
        other.trainers[0][0].sets.push(1);
        assert_eq!(other.read_sets(1, &sets), 5);
        assert_eq!(other.read_trainers(0, &trainers), 3);
        assert_eq!(other, data);
        assert_eq!(data.read_sets(0, "number,x\n1,2\n99,1,1,1,1,1,1,1,1,1\n"), 0);
        assert_eq!(data.read_trainers(0, "number,class,sets\n1,5,99\n2,5,\n"), 0);
    }

    /// With the dump (SANGO_DUMP): the files of the game are read and written back with the same content.
    #[test]
    fn the_files_of_the_game_are_written_back_as_they_are() {
        let Ok(root) = std::env::var("SANGO_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        for archive in SET_ARCHIVES {
            let all = files(&dump, archive).unwrap();
            assert_eq!(all.len(), SETS);
            for (i, bytes) in all.iter().enumerate() {
                assert_eq!(&Set::from_bytes(bytes).unwrap().to_bytes(), bytes, "set {i} of the archive {archive}");
            }
        }
        let counts = if dump.game().is_x_y() { [123, 211] } else { [129, 217] };
        for (archive, count) in TRAINER_ARCHIVES.iter().zip(counts) {
            let all = files(&dump, *archive).unwrap();
            assert_eq!(all.len(), count);
            for (i, bytes) in all.iter().enumerate() {
                let trainer = Trainer::from_bytes(bytes).unwrap();
                let written = trainer.to_bytes();
                assert!(bytes.starts_with(&written) && bytes[written.len()..].iter().all(|b| *b == 0xFF), "trainer {i} of the archive {archive}");
                assert!(trainer.sets.iter().all(|s| (*s as usize) < SETS));
            }
        }
        assert!(Maison::from_dump(&dump).is_ok());
    }
}
