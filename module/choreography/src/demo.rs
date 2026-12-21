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

static KINDS: OnceLock<Vec<StepKind>> = OnceLock::new();

/// The types of steps of the cutscenes of the game, by their number.
pub fn kinds() -> &'static [StepKind] {
    KINDS.get_or_init(|| {
        (0..SIZES.len())
            .map(|number| {
                let size = SIZES[number];
                let known = sequence_commands::command(number as u16);
                let mut params: Vec<Param> = Vec::new();
                let mut offset = 0;
                if let Some(command) = known {
                    for (name, kind) in command.values {
                        let (kind, bytes) = match kind {
                            Kind::Bool => (ParamKind::Bool, 4),
                            Kind::Float => (ParamKind::Float, 4),
                            Kind::Vec3 => (ParamKind::Vec3, 12),
                            Kind::Int | Kind::Choice(_) | Kind::Locked(_) => (ParamKind::Int, 4),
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
                StepKind { number: number as u16, name, size, params: Box::leak(params.into_boxed_slice()) }
            })
            .collect()
    })
}

/// The size of the values of a type of step.
pub fn size_of(kind: u16) -> Option<usize> {
    SIZES.get(kind as usize).copied()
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
        assert_eq!(kinds().len(), SIZES.len());
        assert_eq!(kinds()[21].name, "Pokémon: show");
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
