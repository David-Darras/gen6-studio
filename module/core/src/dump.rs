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

use std::path::{Path, PathBuf};

use crate::game::Game;

/// The number given for an archive that the game does not have: no file has this number.
const NO_ARCHIVE: usize = 9999;

/// The path of an archive in a folder that holds the folder `a`: `archive_path(root, 277)` is `root/a/2/7/7`.
pub fn archive_path(root: &Path, number: usize) -> PathBuf {
    root.join("a").join((number / 100).to_string()).join((number / 10 % 10).to_string()).join((number % 10).to_string())
}

/// A dump of the romfs of the game: a folder that has the folder `a`.
#[derive(Clone, Debug)]
pub struct Dump {
    root: PathBuf,
    /// The game of the dump.
    game: Game,
    /// The folder `romfs` of the update: the game reads its archives in place of the ones of the base game.
    update: Option<PathBuf>,
    /// A folder whose archives are read in place of the ones of the dump (see [`crate::mods`]).
    layer: Option<PathBuf>,
}

impl Dump {
    /// Checks a folder. The folder can be the romfs itself, or hold a folder `romfs`.
    pub fn open(path: &str) -> Result<Dump, String> {
        let path = path.trim().trim_matches('"');
        if path.is_empty() {
            return Err("Give the folder of the romfs dump.".into());
        }
        let base = Path::new(path);
        if crate::cart::is_game_file(base) {
            return Self::open_game_file(base);
        }
        if !base.is_dir() {
            return Err("This folder does not exist.".into());
        }
        let root = if base.join("a").is_dir() {
            base.to_path_buf()
        } else if base.join("romfs").join("a").is_dir() {
            base.join("romfs")
        } else {
            return Err("There is no folder \"a\" here: choose the folder of the romfs dump.".into());
        };
        // The game: its number in the path, else the number of the archives (X and Y have fewer).
        let game = Game::from_title_id(&root.to_string_lossy()).unwrap_or_else(|| Game::from_last_archive(last_archive(&root)));
        let missing: Vec<String> = required_files(game).into_iter().filter(|file| !root.join(file).is_file()).collect();
        if !missing.is_empty() {
            return Err(format!("The dump is not complete: {} is missing.", missing.join(", ")));
        }
        let update = update_next_to(&root, game);
        Game::set_current(game);
        Ok(Dump { root, game, update, layer: None })
    }

    /// Opens a game file (`.cci`, `.3ds` or `.cia`, decrypted): its romfs goes to the cache of the studio. The update next to it, the file
    /// that is named with the number of the update, comes with it.
    fn open_game_file(file: &Path) -> Result<Dump, String> {
        let title = crate::cart::title_of(file)?;
        if let (Some(game), Some(folder)) = (Game::from_title_id(&title), file.parent()) {
            let update = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path()).find(|path| {
                crate::cart::is_game_file(path) && path.file_stem().is_some_and(|name| name.eq_ignore_ascii_case(game.update_id()))
            });
            if let Some(update) = update.filter(|update| update != file) {
                let _ = crate::cart::romfs_folder(&update);
            }
        }
        let root = crate::cart::romfs_folder(file)?;
        Dump::open(&root.to_string_lossy())
    }

    /// Takes a folder as the dump of the update. An empty path: the update that is next to the dump, when there is one.
    pub fn set_update(&mut self, path: &str) -> Result<(), String> {
        let path = path.trim().trim_matches('"');
        if path.is_empty() {
            self.update = update_next_to(&self.root, self.game);
            return Ok(());
        }
        let base = Path::new(path);
        let from_file = if crate::cart::is_game_file(base) { Some(crate::cart::romfs_folder(base)?) } else { None };
        let base = from_file.as_deref().unwrap_or(base);
        let folder = [base.to_path_buf(), base.join("romfs")].into_iter().find(|folder| folder.join("a").is_dir()).ok_or("There is no folder \"a\" here: choose the folder of the romfs of the update.")?;
        if required_files(self.game).iter().all(|file| folder.join(file).is_file()) {
            return Err("This is the dump of the base game, not the one of the update.".into());
        }
        self.update = Some(folder);
        Ok(())
    }

    /// The game of the dump. The pages give the numbers of the archives as Alpha Sapphire numbers them: the dump finds the file in
    /// the folder of its game.
    pub fn game(&self) -> Game {
        self.game
    }

    /// The folder of the dump of the update, when there is one.
    pub fn update(&self) -> Option<&Path> {
        self.update.as_deref()
    }

    /// The folder that holds the folder `a`.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The numbers of the archives that the dump has, as Alpha Sapphire numbers them. The archives that Alpha Sapphire does not
    /// have are not in the list.
    pub fn archive_numbers(&self) -> Vec<usize> {
        let mut numbers: Vec<usize> = self.own_archive_numbers().into_iter().filter_map(|own| self.game.oras_archive(own)).collect();
        numbers.sort_unstable();
        numbers
    }

    /// The numbers of the archives that the dump has in its own game: the files `a/x/y/z` give the number `xyz`.
    pub fn own_archive_numbers(&self) -> Vec<usize> {
        fn digits(folder: &Path) -> Vec<(usize, PathBuf)> {
            let mut list: Vec<(usize, PathBuf)> = std::fs::read_dir(folder)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|entry| {
                    let name = entry.file_name().to_string_lossy().to_string();
                    (name.len() == 1).then(|| name.parse::<usize>().ok()).flatten().map(|d| (d, entry.path()))
                })
                .collect();
            list.sort();
            list
        }
        let mut numbers = Vec::new();
        for (a, a_path) in digits(&self.root.join("a")) {
            for (b, b_path) in digits(&a_path) {
                for (c, c_path) in digits(&b_path) {
                    if c_path.is_file() {
                        numbers.push(a * 100 + b * 10 + c);
                    }
                }
            }
        }
        numbers.sort_unstable();
        numbers
    }

    /// The path of an archive: `archive(277)` is `a/2/7/7`. It is the file of the folder over the dump when that folder has one
    /// (an archive that the user imported), else the file of the dump.
    pub fn archive(&self, number: usize) -> PathBuf {
        let number = self.game.archive(number).unwrap_or(NO_ARCHIVE);
        let over = self.layer.as_deref().map(|layer| archive_path(layer, number)).filter(|path| path.is_file());
        over.unwrap_or_else(|| self.original_own(number))
    }

    /// The path of an archive of the game as it runs, also when another file is over it: the file of the update when the update
    /// has this archive, else the one of the base game.
    pub fn original(&self, number: usize) -> PathBuf {
        self.original_own(self.game.archive(number).unwrap_or(NO_ARCHIVE))
    }

    /// The same, from the number of the archive in the game of the dump.
    fn original_own(&self, number: usize) -> PathBuf {
        let newer = self.update.as_deref().map(|update| archive_path(update, number)).filter(|path| path.is_file());
        newer.unwrap_or_else(|| archive_path(&self.root, number))
    }

    /// Puts a folder over the dump: its archives are read in place of the ones of the dump.
    pub fn set_layer(&mut self, folder: Option<PathBuf>) {
        if self.layer != folder {
            self.layer = folder;
        }
    }
}

/// The files that a dump of the game must have, with the numbers of the game.
fn required_files(game: Game) -> Vec<String> {
    game.required_archives()
        .iter()
        .filter_map(|&oras| game.archive(oras))
        .map(|number| format!("a/{}/{}/{}", number / 100, number / 10 % 10, number % 10))
        .collect()
}

/// The number of the last archive of a folder that holds the folder `a`: the largest `xyz` of the files `a/x/y/z`.
fn last_archive(root: &Path) -> usize {
    let digit = |folder: &Path| -> Vec<(usize, PathBuf)> {
        std::fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| entry.file_name().to_string_lossy().parse::<usize>().ok().filter(|d| *d < 10).map(|d| (d, entry.path())))
            .collect()
    };
    let mut last = 0;
    for (a, a_path) in digit(&root.join("a")) {
        for (b, b_path) in digit(&a_path) {
            for (c, c_path) in digit(&b_path) {
                if c_path.is_file() {
                    last = last.max(a * 100 + b * 10 + c);
                }
            }
        }
    }
    last
}

/// The dump of the update next to the one of the game, as the emulator puts them: `.../000400000011C500` and
/// `.../0004000E0011C500`, with or without a folder `romfs` inside.
fn update_next_to(root: &Path, game: Game) -> Option<PathBuf> {
    let is_game = |folder: &Path| folder.file_name().is_some_and(|name| name.eq_ignore_ascii_case(game.title_id()));
    let found = if is_game(root) {
        root.parent()?.join(game.update_id())
    } else if root.parent().is_some_and(is_game) {
        root.parent()?.parent()?.join(game.update_id()).join(root.file_name()?)
    } else {
        return None;
    };
    found.join("a").is_dir().then_some(found)
}

#[cfg(test)]
mod test {
    use super::Dump;
    use std::fs;
    use std::path::Path;

    fn folder(name: &str, files: &[&str]) -> String {
        let root = std::env::temp_dir().join(format!("sango_dump_test_{name}"));
        let _ = fs::remove_dir_all(&root);
        for file in files {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"x").unwrap();
        }
        fs::create_dir_all(&root).unwrap();
        root.to_string_lossy().to_string()
    }

    #[test]
    fn the_update_is_read_over_the_game() {
        let base = folder("update", &["000400000011C500/a/0/1/3", "000400000011C500/a/0/3/9", "000400000011C500/a/2/7/7", "000400000011C500/a/0/7/1", "0004000E0011C500/a/0/7/1", "other/a/0/7/1"]);
        let game = Path::new(&base).join("000400000011C500");
        let mut dump = Dump::open(game.to_str().unwrap()).unwrap();
        let update = Path::new(&base).join("0004000E0011C500");
        assert_eq!(dump.update(), Some(update.as_path()), "found next to the game");
        assert!(dump.archive(71).starts_with(&update));
        assert!(dump.archive(277).starts_with(&game));
        assert!(dump.set_update(game.to_str().unwrap()).unwrap_err().contains("base game"));
        let other = Path::new(&base).join("other");
        dump.set_update(other.to_str().unwrap()).unwrap();
        assert!(dump.archive(71).starts_with(&other));
        dump.set_update("").unwrap();
        assert_eq!(dump.update(), Some(update.as_path()));
    }

    #[test]
    fn a_complete_dump_opens() {
        let path = folder("complete", &["a/0/1/3", "a/0/3/9", "a/2/7/7"]);
        let dump = Dump::open(&path).unwrap();
        assert_eq!(dump.archive(277), dump.root().join("a").join("2").join("7").join("7"));
    }

    #[test]
    fn a_folder_that_holds_the_romfs_opens() {
        let path = folder("holder", &["romfs/a/0/1/3", "romfs/a/0/3/9", "romfs/a/2/7/7"]);
        assert!(Dump::open(&path).is_ok());
    }

    #[test]
    fn a_missing_archive_is_said() {
        let base = folder("missing", &["000400000011C500/a/0/1/3"]);
        let message = Dump::open(Path::new(&base).join("000400000011C500").to_str().unwrap()).unwrap_err();
        assert!(message.contains("a/0/3/9") && message.contains("a/2/7/7"), "{message}");
        // In X the same archives have other numbers.
        let base = folder("missing_x", &["0004000000055D00/a/0/1/2"]);
        let message = Dump::open(Path::new(&base).join("0004000000055D00").to_str().unwrap()).unwrap_err();
        assert!(message.contains("a/0/4/1") && message.contains("a/2/1/2"), "{message}");
    }

    #[test]
    fn a_folder_without_a_is_refused() {
        let path = folder("empty", &["other/file"]);
        assert!(Dump::open(&path).is_err());
        assert!(Dump::open("").is_err());
    }

    #[test]
    fn the_game_of_a_dump_is_found_from_its_folder() {
        use crate::game::Game;
        let ruby = folder("000400000011C400", &["a/0/1/3", "a/0/3/9", "a/2/7/7"]);
        let ruby_dump = Path::new(&ruby).join("000400000011C400");
        fs::create_dir_all(ruby_dump.join("a/0/1")).unwrap();
        for file in ["a/0/1/3", "a/0/3/9", "a/2/7/7"] {
            fs::create_dir_all(ruby_dump.join(file).parent().unwrap()).unwrap();
            fs::write(ruby_dump.join(file), b"x").unwrap();
        }
        assert_eq!(Dump::open(ruby_dump.to_str().unwrap()).unwrap().game(), Game::OmegaRuby);
    }

    #[test]
    fn a_dump_of_x_is_read_with_its_own_numbers() {
        use crate::game::Game;
        // The zones, the maps and the moves have other numbers in X: 12, 41 and 212.
        let base = folder("x", &["0004000000055D00/a/0/1/2", "0004000000055D00/a/0/4/1", "0004000000055D00/a/2/1/2", "0004000E00055D00/a/0/0/7"]);
        let game = Path::new(&base).join("0004000000055D00");
        let dump = Dump::open(game.to_str().unwrap()).unwrap();
        assert_eq!(dump.game(), Game::X);
        // The pages ask for 13 (the zones of Alpha Sapphire) and 8 (the models of the Pokémon).
        assert_eq!(dump.archive(13), game.join("a").join("0").join("1").join("2"));
        assert!(dump.archive(8).starts_with(Path::new(&base).join("0004000E00055D00")));
        assert_eq!(dump.archive_numbers(), vec![13, 39, 189]);
        // An archive that X does not have gives a file that does not exist.
        assert!(!dump.archive(277).exists());
    }

    /// With a game file (SANGO_CART): the dump opens from it, and the update that is next to it comes with it.
    #[test]
    fn a_game_file_opens_like_a_dump() {
        let Ok(path) = std::env::var("SANGO_CART") else { return };
        let dump = Dump::open(&path).unwrap();
        assert!(dump.root().join("a").is_dir());
        assert!(crate::game::Game::from_title_id(&dump.root().to_string_lossy()).is_some());
        assert!(dump.update().is_some_and(|update| update.join("a").is_dir()));
    }
}
