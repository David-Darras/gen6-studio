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

//! The names of the PSS icons (the files of the archive 108). The files 1 to 76 are the icons that the PSS shows. The files after
//! them are the pieces of the avatars of X and Y (body, face, eyes, hair, hat): the game of this studio keeps them for the players
//! of X and Y.

use gen6_core::game::Game;

/// The names of the files 1 to 76.
const NAMES: [&str; 76] = [
    "Player of X and Y, girl (empty)", "Player of X and Y, boy (empty)", "Professor Sycamore", "Diantha", "Wikstrom", "Malva", "Drasna", "Siebold",
    "Viola", "Grant", "Korrina", "Ramos", "Clemont", "Valerie", "Olympia", "Wulfric",
    "Youngster", "Twins (empty)", "Lass", "Lady", "Schoolgirl", "Battle Girl", "Schoolboy", "Rich Boy",
    "Ace Trainer (female)", "Veteran (female, empty)", "Pokémon Ranger (female)", "Ace Trainer (male)", "Pokémon Ranger (male)", "Madame", "Monsieur", "Black Belt",
    "Roughneck", "Fairy Tale Girl", "Shauna", "Tierno", "Trevor", "Brendan", "May", "Icon 40 (empty)",
    "Hiker", "Aroma Lady", "School Kid (male)", "School Kid (female)", "Black Belt (2)", "Battle Girl (2)", "Pokémaniac", "Fairy Tale Girl (2)",
    "Pokéfan (male)", "Pokéfan (female)", "Pokémon Ranger (male, 2)", "Pokémon Ranger (female, 2)", "Swimmer (male)", "Hex Maniac", "Ace Trainer (male, 2)", "Ace Trainer (female, 2)",
    "Street Thug", "Punk Girl", "Expert (male)", "Expert (female)", "Lady (2)", "Rich Boy (2)", "Ninja Boy", "Beauty",
    "Guitarist", "Lass (2)", "Pokémon Breeder (male)", "Pokémon Breeder (female)", "Camper", "Picnicker", "Wally", "Steven",
    "Maxie", "Archie", "Event: Pokémon Center", "Event: gift",
];

/// The number of icons of the trainers in X and Y.
const X_Y_TRAINERS: usize = 37;

/// The first file of the pieces of the avatars of X and Y.
const FIRST_PIECE: usize = NAMES.len() + 1;

/// The name of an icon for the menus: the number of the file, then its name.
///
/// X and Y have the icons of the trainers 1 to 37 at the same numbers, then two event icons, then the pieces of the avatars.
pub fn label(file: usize, max: usize) -> String {
    if Game::current().is_x_y() && file > X_Y_TRAINERS {
        let name = match file - X_Y_TRAINERS {
            1 => NAMES[NAMES.len() - 2].to_string(),
            2 => NAMES[NAMES.len() - 1].to_string(),
            piece => format!("Avatar piece {}", piece - 2),
        };
        return gen6_ui::picker::numbered(file, max, &name);
    }
    match file.checked_sub(1).and_then(|place| NAMES.get(place)) {
        Some(name) => gen6_ui::picker::numbered(file, max, name),
        None => gen6_ui::picker::numbered(file, max, &format!("Avatar piece of X and Y {}", file.saturating_sub(FIRST_PIECE) + 1)),
    }
}
