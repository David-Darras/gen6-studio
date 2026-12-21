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

//! The folder of the files that replace whole files of the romfs (LayeredFS). The console (Luma3DS, with "game patching" on)
//! and the emulator read these files in place of the ones of the game, without the plugin.

use std::path::{Path, PathBuf};

/// The folder of the romfs of the mod, from the folder of the studio on the SD card. For the folder `sdmc` of the emulator it
/// is `load/mods/<game>/romfs` next to it; for the SD card of a console it is `luma/titles/<game>/romfs`.
pub fn romfs_folder(card: &Path, game: crate::game::Game) -> PathBuf {
    let title_id = game.title_id();
    let name_is = |folder: &Path, name: &str| folder.file_name().is_some_and(|found| found.eq_ignore_ascii_case(name));
    // The folder of a game in the folder of the studio: the folder of the studio is the one above it.
    let card = match card.parent() {
        Some(parent) if crate::game::Game::ALL.iter().any(|game| name_is(card, game.title_id())) => parent,
        _ => card,
    };
    let sd = match card.parent() {
        Some(parent) if name_is(card, crate::sd::SD_FOLDER_NAME) => parent,
        _ => card,
    };
    match sd.parent() {
        Some(emulator) if name_is(sd, "sdmc") && emulator.join("load").is_dir() => emulator.join("load").join("mods").join(title_id).join("romfs"),
        _ => sd.join("luma").join("titles").join(title_id).join("romfs"),
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::game::Game;

    #[test]
    fn the_emulator_and_the_console_have_their_own_folder() {
        let root = std::env::temp_dir().join(format!("sango_mods_{}", std::process::id()));
        std::fs::create_dir_all(root.join("emulator").join("load")).unwrap();
        let emulator = root.join("emulator").join("sdmc").join("sango-studio");
        assert_eq!(romfs_folder(&emulator, Game::Y), root.join("emulator").join("load").join("mods").join(Game::Y.title_id()).join("romfs"));
        let console = root.join("card").join("sango-studio");
        assert_eq!(romfs_folder(&console, Game::Y), root.join("card").join("luma").join("titles").join(Game::Y.title_id()).join("romfs"));
        assert_eq!(romfs_folder(&emulator.join(Game::Y.title_id()), Game::Y), romfs_folder(&emulator, Game::Y));
        let _ = std::fs::remove_dir_all(&root);
    }
}
