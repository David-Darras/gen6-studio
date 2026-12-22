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

//! The four games that the studio works with, and what changes from one to the other.
//!
//! The pages give the number of an archive as Alpha Sapphire numbers it. [`Game::archive`] gives the number in the chosen game.

use crate::game_archives::XY_FROM_ORAS;
use crate::game_texts::XY_FROM_ORAS as TEXTS_XY_FROM_ORAS;
use std::sync::atomic::{AtomicU8, Ordering};

/// The game of the dump that is open. The formats of the files depend on it.
static CURRENT: AtomicU8 = AtomicU8::new(3);

/// A game of the studio.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Game {
    X,
    Y,
    OmegaRuby,
    AlphaSapphire,
}

/// The number of the last archive of X and Y. Omega Ruby and Alpha Sapphire have more.
const LAST_X_Y_ARCHIVE: usize = 270;

impl Game {
    /// The game of the dump that is open (Alpha Sapphire while there is none).
    pub fn current() -> Game {
        Game::ALL[usize::from(CURRENT.load(Ordering::Relaxed)).min(3)]
    }

    /// The first file of the model number `model` in the archive of the Pokémon models of the open game. Each model has 8
    /// files. They start after the list of the species (file 0) and the two files of all the models, three in X and Y.
    pub fn model_file(model: usize) -> usize {
        model * 8 + if Game::current().is_x_y() { 4 } else { 3 }
    }

    /// The name of the sound archive of the open game, in the folder `sound` of its files. It is a file of the game: its name
    /// does not follow the name of this project.
    pub fn sound_archive() -> &'static str {
        if Game::current().is_x_y() {
            "xy_sound.bcsar"
        } else {
            "sango_sound.bcsar"
        }
    }

    /// Takes this game as the open one. A dump does it when it opens.
    pub fn set_current(game: Game) {
        CURRENT.store(Game::ALL.iter().position(|&g| g == game).unwrap_or(3) as u8, Ordering::Relaxed);
    }

    /// The four games.
    pub const ALL: &'static [Game] = &[Game::X, Game::Y, Game::OmegaRuby, Game::AlphaSapphire];

    /// The name of the game.
    pub fn name(self) -> &'static str {
        match self {
            Game::X => "Pokémon X",
            Game::Y => "Pokémon Y",
            Game::OmegaRuby => "Pokémon Omega Ruby",
            Game::AlphaSapphire => "Pokémon Alpha Sapphire",
        }
    }

    /// True for X and Y: they number their archives and keep some data in another way than Omega Ruby and Alpha Sapphire.
    pub fn is_x_y(self) -> bool {
        matches!(self, Game::X | Game::Y)
    }

    /// The number of the game, as the folders of the emulator and of the console write it.
    pub fn title_id(self) -> &'static str {
        match self {
            Game::X => "0004000000055D00",
            Game::Y => "0004000000055E00",
            Game::OmegaRuby => "000400000011C400",
            Game::AlphaSapphire => "000400000011C500",
        }
    }

    /// The number of the update of the game (the folder of its dump).
    pub fn update_id(self) -> &'static str {
        match self {
            Game::X => "0004000E00055D00",
            Game::Y => "0004000E00055E00",
            Game::OmegaRuby => "0004000E0011C400",
            Game::AlphaSapphire => "0004000E0011C500",
        }
    }

    /// The game of a number of the folders of the emulator (the case does not matter), when the text has one.
    pub fn from_title_id(text: &str) -> Option<Game> {
        let text = text.to_ascii_uppercase();
        Game::ALL.iter().copied().find(|game| text.contains(game.title_id()) || text.contains(game.update_id()))
    }

    /// The game of a dump from its archives, when the folder does not say it: X and Y have fewer archives. Between X and Y, and
    /// between Omega Ruby and Alpha Sapphire, the archives do not tell: the first of each pair is taken.
    pub fn from_last_archive(last: usize) -> Game {
        if last > LAST_X_Y_ARCHIVE {
            Game::AlphaSapphire
        } else {
            Game::X
        }
    }

    /// The number of an archive in this game, from its number in Alpha Sapphire. None when the game has no such archive.
    pub fn archive(self, oras: usize) -> Option<usize> {
        if !self.is_x_y() {
            return Some(oras);
        }
        let index = XY_FROM_ORAS.binary_search_by_key(&oras, |&(from, _)| usize::from(from)).ok()?;
        Some(usize::from(XY_FROM_ORAS[index].1))
    }

    /// The number of a text file in this game, from its number in Alpha Sapphire. None when the game has no such file (or when
    /// the match of the two games is not known).
    pub fn text_file(self, oras: usize) -> Option<usize> {
        if !self.is_x_y() {
            return Some(oras);
        }
        // Each game of the pair has its own descriptions of the Pokédex, in two files that both have.
        if oras == POKEDEX_ENTRY_FILE {
            return Some(if self == Game::Y { 6 } else { 7 });
        }
        let index = TEXTS_XY_FROM_ORAS.binary_search_by_key(&oras, |&(from, _)| usize::from(from)).ok()?;
        Some(usize::from(TEXTS_XY_FROM_ORAS[index].1))
    }

    /// The number in Alpha Sapphire of an archive of this game. None when Alpha Sapphire has no such archive.
    pub fn oras_archive(self, own: usize) -> Option<usize> {
        if !self.is_x_y() {
            return Some(own);
        }
        XY_FROM_ORAS.iter().find(|&&(_, to)| usize::from(to) == own).map(|&(from, _)| usize::from(from))
    }

    /// The archives that a dump of this game must have, as Alpha Sapphire numbers them: the zones, the maps and one more.
    pub fn required_archives(self) -> &'static [usize] {
        if self.is_x_y() {
            &[13, 39, 189]
        } else {
            &[13, 39, 277]
        }
    }
}

/// The text file of the descriptions of the Pokédex in Omega Ruby and Alpha Sapphire.
const POKEDEX_ENTRY_FILE: usize = 6;

#[cfg(test)]
mod test {
    use super::Game;

    #[test]
    fn x_and_y_each_have_their_descriptions() {
        assert_eq!((Game::X.text_file(6), Game::Y.text_file(6), Game::AlphaSapphire.text_file(6)), (Some(7), Some(6), Some(6)));
    }

    #[test]
    fn omega_ruby_and_alpha_sapphire_keep_the_numbers() {
        assert_eq!(Game::AlphaSapphire.archive(189), Some(189));
        assert_eq!(Game::OmegaRuby.oras_archive(277), Some(277));
    }

    #[test]
    fn x_and_y_have_their_own_numbers() {
        // The models of the Pokémon, the zones and the moves.
        assert_eq!(Game::X.archive(8), Some(7));
        assert_eq!(Game::Y.archive(13), Some(12));
        assert_eq!(Game::X.archive(189), Some(212));
        assert_eq!(Game::X.oras_archive(212), Some(189));
    }

    #[test]
    fn an_archive_that_x_and_y_do_not_have_gives_nothing() {
        // The AI of the trainers is not an archive of the folder `a` in X and Y.
        assert_eq!(Game::X.archive(7), None);
        assert_eq!(Game::X.archive(277), None);
    }

    #[test]
    fn the_numbers_of_x_and_y_go_back_and_forth() {
        for oras in 0..=298 {
            if let Some(own) = Game::X.archive(oras) {
                assert_eq!(Game::X.oras_archive(own), Some(oras), "{oras}");
            }
        }
    }

    #[test]
    fn the_game_is_found_from_a_folder_name() {
        assert_eq!(Game::from_title_id("C:/dump/000400000011c400/romfs"), Some(Game::OmegaRuby));
        assert_eq!(Game::from_title_id("D:\\azahar\\0004000000055E00"), Some(Game::Y));
        assert_eq!(Game::from_title_id("D:\\azahar\\0004000E0011C500"), Some(Game::AlphaSapphire));
        assert_eq!(Game::from_title_id("D:\\dump"), None);
        assert_eq!(Game::from_last_archive(298), Game::AlphaSapphire);
        assert_eq!(Game::from_last_archive(277), Game::AlphaSapphire);
        assert_eq!(Game::from_last_archive(270), Game::X);
    }
}
