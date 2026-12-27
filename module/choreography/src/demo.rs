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

//! The steps of the cutscenes of the game (the opening, the title screen, the introduction, the truck, the evolution, the
//! hatching, the trades...): the files of the archive 162. They have the same file format as the choreographies of the moves, with other
//! types of steps (see `gen6_core::sequence_commands`). The steps that the studio knows have names and typed values; the other ones show
//! their values as numbers.

use crate::schema::{Param, ParamKind, StepKind};
use gen6_core::sequence_commands::{self, Kind, SIZES};
use std::cell::Cell;
use std::sync::OnceLock;

/// The archive of the cutscenes of the game.
pub const ARCHIVE: usize = 162;
/// The folder of the SD card: the same one as the title screen.
pub const FOLDER: &str = "title/sequence";

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
}

/// True while the page of the sequences draws: the types of steps are the ones of the cutscenes of the game.
pub fn active() -> bool {
    ACTIVE.with(Cell::get)
}

/// Makes the types of steps the ones of the cutscenes of the game until the guard is dropped.
pub struct Mode(bool);

impl Mode {
    pub fn enter(on: bool) -> Mode {
        Mode(ACTIVE.with(|active| active.replace(on)))
    }
}

impl Drop for Mode {
    fn drop(&mut self) {
        ACTIVE.with(|active| active.set(self.0));
    }
}

fn leak(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

/// The types of steps of the cutscenes of the game that is open, by their number. X and Y have fewer types, and some have fewer values.
pub fn kinds() -> &'static [StepKind] {
    static ORAS: OnceLock<Vec<StepKind>> = OnceLock::new();
    static X_Y: OnceLock<Vec<StepKind>> = OnceLock::new();
    let x_y = gen6_core::game::Game::current().is_x_y();
    if x_y { &X_Y } else { &ORAS }.get_or_init(|| {
        (0..SIZES.len())
            .filter_map(|number| {
                let size = if x_y { written_x_y(number as u16)?.1 } else { SIZES[number] };
                let known = sequence_commands::command(number as u16);
                let mut params: Vec<Param> = Vec::new();
                let mut offset = 0;
                if let Some(command) = known {
                    for (name, kind) in command.values {
                        let (kind, bytes) = match kind {
                            Kind::Bool => (ParamKind::Bool, 4),
                            Kind::Float => (ParamKind::Float, 4),
                            Kind::Vec3 => (ParamKind::Vec3, 12),
                            Kind::Text(size) => (ParamKind::Text(*size), *size),
                            Kind::Choice(list) => (ParamKind::List(list), 4),
                            Kind::Int | Kind::Locked(_) => (ParamKind::Int, 4),
                        };
                        if offset + bytes <= size {
                            params.push(Param { name, kind, offset, size: bytes });
                            offset += bytes;
                        }
                    }
                }
                // The bytes that the studio does not know: numbers.
                while offset + 4 <= size {
                    params.push(Param { name: leak(format!("Value {}", params.len() + 1)), kind: ParamKind::Int, offset, size: 4 });
                    offset += 4;
                }
                let name = known.map_or_else(|| leak(format!("Step {number}")), |command| command.name);
                Some(StepKind { number: number as u16, name, size, params: Box::leak(params.into_boxed_slice()) })
            })
            .collect()
    })
}

/// The size of the values of a type of step.
pub fn size_of(kind: u16) -> Option<usize> {
    SIZES.get(kind as usize).copied()
}

/// The number that no type has: a type of step that no cutscene file of X and Y uses.
const X_Y_NONE: u8 = 255;

/// For each number of a cutscene file of X and Y, the number of the type in the list of Omega Ruby and Alpha Sapphire.
const X_Y_KINDS: &[u8] = &[
    0, 1, 3, 255, 255, 6, 7, 8, 9, 10, 255, 255, 13, 14, 15, 16, 255, 20, 255, 22, 24, 255, 255, 255, 28, 29, 30, 31,
    255, 33, 34, 255, 36, 37, 255, 39, 40, 41, 255, 48, 49, 50, 255, 255, 255, 255, 255, 255, 255, 58, 59, 60, 61, 62,
    63, 64, 255, 66, 67, 255, 69, 255, 71, 72, 73, 255, 75, 76, 77, 78, 255, 81, 255, 255, 255, 85, 86, 255, 89, 255,
    255, 255, 93, 94, 95, 255, 255, 98, 255, 255, 101, 102, 103, 104, 255, 106, 255, 108, 109, 255, 111, 112, 114, 115,
    116, 117, 118, 119, 120, 255, 122, 124, 125, 255, 255, 255, 255, 255, 131, 255, 255, 135, 136, 137, 138, 139, 255,
    255, 255, 146, 255, 148, 255, 152, 255,
];

/// For each number of a cutscene file of X and Y, the size of the values. It is the start of the values of Omega Ruby and Alpha
/// Sapphire: some types have more values there.
const X_Y_SIZES: &[u8] = &[
    0, 12, 12, 0, 0, 12, 12, 12, 12, 12, 0, 0, 12, 12, 4, 20, 0, 20, 0, 28, 12, 0, 0, 0, 12, 0, 4, 12, 0, 12, 20, 0,
    28, 16, 0, 48, 20, 20, 0, 8, 8, 8, 0, 0, 0, 0, 0, 0, 0, 12, 8, 8, 4, 8, 12, 12, 0, 12, 4, 0, 32, 0, 16, 12, 12, 0,
    28, 12, 4, 24, 0, 12, 0, 0, 0, 12, 68, 0, 20, 0, 0, 0, 16, 12, 8, 0, 0, 12, 0, 0, 8, 4, 8, 4, 0, 0, 0, 4, 16, 0,
    24, 12, 8, 8, 8, 24, 8, 8, 8, 0, 4, 24, 24, 0, 0, 0, 0, 0, 16, 0, 0, 8, 16, 24, 4, 48, 0, 0, 0, 8, 0, 8, 0, 0, 0,
];

/// The type and the size of the values of a number of a cutscene file of X and Y.
pub fn read_x_y(file_kind: u16) -> Option<(u16, usize)> {
    let at = usize::from(file_kind);
    let kind = *X_Y_KINDS.get(at)?;
    (kind != X_Y_NONE).then(|| (u16::from(kind), usize::from(X_Y_SIZES[at])))
}

/// The number in a cutscene file of X and Y and the size of the values of a type, when X and Y have this type.
pub fn written_x_y(kind: u16) -> Option<(u16, usize)> {
    let at = X_Y_KINDS.iter().position(|&k| k != X_Y_NONE && u16::from(k) == kind)?;
    Some((at as u16, usize::from(X_Y_SIZES[at])))
}

/// The names of the files of X and Y, by their number.
pub const X_Y_FILE_NAMES: &[&str] = &[
    "Pokémon display 1 (not used)",
    "Pokémon display 2, from black (not used)",
    "Pokémon display 3, from black with a sound (not used)",
    "Pokémon display",
    "Flying in the sky",
    "Badge 1",
    "Badge 2",
    "Badge 3",
    "Badge 4",
    "Badge 5",
    "Badge 6",
    "Badge 7",
    "Badge 8",
    "Introduction: the road to the bedroom",
    "Professor Sycamore appears",
    "Fireworks at the palace",
    "Looker chapter 1",
    "Looker chapter 2",
    "Looker chapter 3",
    "Looker chapter 4",
    "Looker chapter 5",
    "Looker chapter 6",
    "Parade, before the battle",
    "Parade, after the battle",
    "The rival appears",
    "Title screen X",
    "Title screen X, bottom screen",
    "Title screen X, old version 1 (not used)",
    "Title screen Y",
    "Title screen Y, bottom screen",
    "Title screen Y, old version 1 (not used)",
    "Prism Tower lights up",
    "Trade: download",
    "Trade: upload",
    "Trade: infrared",
    "Trade: normal",
    "The ultimate weapon fires, X",
    "Xerneas wakes up",
    "The ultimate weapon fires, Y",
    "Yveltal wakes up",
    "Team Flare appears",
    "Ending, X",
    "Ending, Y",
    "Gym 1 entrance",
    "Gym 2 entrance",
    "Gym 3 entrance",
    "Gym 4 entrance",
    "Gym 5 entrance",
    "Gym 6 entrance",
    "Gym 7 entrance",
    "Gym 8 entrance",
    "Gym entrance: fade",
    "Hatching an egg",
    "Evolution",
    "Evolution: before",
    "Evolution: after",
    "Field cut-in",
    "Field cut-in with a flash",
    "Looker chapter 7",
    "The story of AZ, X",
    "The story of AZ, Y",
    "The ultimate weapon appears, X",
    "The ultimate weapon appears, Y",
    "Title screen X, old version 2 (not used)",
    "Title screen Y, old version 2 (not used)",
    "Trade: exchange",
];

/// The name of a file of the archive of the cutscenes in the current game, when it is known.
pub fn file_name(file: usize) -> Option<&'static str> {
    if gen6_core::game::Game::current().is_x_y() {
        X_Y_FILE_NAMES.get(file).copied()
    } else {
        FILE_NAMES.get(file).copied()
    }
}

/// The names of the files of the archive of the cutscenes, by their number.
pub const FILE_NAMES: [&str; 87] = [
    "Opening, Omega Ruby",
    "Opening, Alpha Sapphire",
    "Title screen, Omega Ruby",
    "Title screen, Alpha Sapphire",
    "Introduction 1",
    "Introduction 2",
    "Introduction 3",
    "Getting out of the truck",
    "Meeting the rival",
    "Dewford Town",
    "Steven",
    "Cable car 1",
    "Cable car 2",
    "Flight with Latias or Latios, Omega Ruby",
    "Flight with Latias or Latios, Alpha Sapphire",
    "Release",
    "Rebirth, Omega Ruby",
    "Rebirth, Alpha Sapphire",
    "Special event, Omega Ruby",
    "Special event, Alpha Sapphire",
    "Ride, Omega Ruby",
    "Ride, Alpha Sapphire",
    "Event 70, Omega Ruby",
    "Event 70, Alpha Sapphire",
    "Ending 1",
    "Ending 2",
    "Ending 3",
    "Ending 4",
    "Ending 5",
    "Space, Omega Ruby",
    "Space, Alpha Sapphire",
    "Deoxys",
    "Diving in",
    "Diving out",
    "Hatching an egg",
    "Falling down",
    "Falling up",
    "Field cut-in",
    "Field cut-in with a flash",
    "Pokémon display",
    "Pokémon display: Beauty",
    "Pokémon display: Smart",
    "Pokémon display: Cute",
    "Pokémon display: sound",
    "Pokémon display: Tough",
    "Pokémon display: Cool",
    "Exhibit",
    "Flying in the sky",
    "Gym 1 (field)",
    "Gym 2 (field)",
    "Gym 3 (field)",
    "Gym 4 (field)",
    "Gym 5 (field)",
    "Gym 6 (field)",
    "Gym 7 (field)",
    "Gym 8 (field)",
    "Pokéblock event",
    "Soar: start, top screen",
    "Soar: start, bottom screen",
    "Soar: end, top screen",
    "Soar: end, bottom screen",
    "Evolution",
    "Evolution: after",
    "Evolution: before",
    "Trade: download",
    "Trade: exchange",
    "Trade: upload",
    "Trade: infrared",
    "Trade: normal",
    "Gym 1 entrance",
    "Gym 2 entrance",
    "Gym 3 entrance",
    "Gym 4 entrance",
    "Gym 5 entrance",
    "Gym 6 entrance",
    "Gym 7 entrance",
    "Gym 8 entrance",
    "Delta Episode: start, Omega Ruby",
    "Delta Episode: start, Alpha Sapphire",
    "Delta Episode: end, Omega Ruby",
    "Delta Episode: end, Alpha Sapphire",
    "Looker 5",
    "Looker 6",
    "Looker 7",
    "Exhibit with the time",
    "Title screen, bottom screen, Omega Ruby",
    "Title screen, bottom screen, Alpha Sapphire",
];

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn every_step_type_has_its_values_in_its_size() {
        for kind in kinds() {
            let used: usize = kind.params.iter().map(|param| param.size).sum();
            assert_eq!(used, kind.size / 4 * 4, "{}", kind.name);
            assert!(kind.params.iter().all(|param| param.offset + param.size <= kind.size));
        }
        assert_eq!(kinds().iter().find(|kind| kind.number == 21).unwrap().name, "Pokémon: show");
    }

    /// Each type of a file of X and Y has one type in the list, which has at least as many bytes.
    #[test]
    fn the_types_of_x_and_y_are_in_the_list() {
        assert_eq!(X_Y_KINDS.len(), X_Y_SIZES.len());
        let mut seen = std::collections::BTreeSet::new();
        for (number, (&kind, &size)) in X_Y_KINDS.iter().zip(X_Y_SIZES).enumerate() {
            if kind != X_Y_NONE {
                assert!(seen.insert(kind), "the type {kind} comes two times");
                assert!(usize::from(size) <= SIZES[usize::from(kind)], "the type {number} of X and Y is too long");
                assert_eq!(written_x_y(u16::from(kind)), Some((number as u16, usize::from(size))));
            }
        }
    }

    #[test]
    fn the_mode_comes_back() {
        assert!(!active());
        {
            let _mode = Mode::enter(true);
            assert!(active());
        }
        assert!(!active());
    }
}
