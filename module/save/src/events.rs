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

//! The event flags of the save: one bit for each event that happened in the game.
//!
//! The block of the events starts with the 376 numbers of the game (two bytes each), then the flags: the flag `n` is the bit
//! `n % 8` (from the lowest bit) of the byte `n / 8` after them.

use crate::format::{self, Save};

/// The flag of the trainer 0: the flag of a trainer is this number plus the number of the trainer.
pub const TRAINER_FLAGS: u16 = 1740;

/// Where the flags start in the block.
const FLAGS_AT: usize = 0x2F0;

/// The place of a flag: its byte in the block and its bit.
fn place(flag: u16) -> (usize, u8) {
    (FLAGS_AT + usize::from(flag >> 3), 1 << (flag & 7))
}

/// True when the event happened.
pub fn is_set(save: &Save, flag: u16) -> bool {
    let (byte, bit) = place(flag);
    save.block(format::EVENTS).get(byte).is_some_and(|value| value & bit != 0)
}

/// Sets or clears an event.
pub fn set(save: &mut Save, flag: u16, on: bool) {
    let (byte, bit) = place(flag);
    if let Some(value) = save.block_mut(format::EVENTS).get_mut(byte) {
        if on {
            *value |= bit;
        } else {
            *value &= !bit;
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::event_names::GROUPS;

    #[test]
    fn a_flag_is_one_bit_after_the_numbers() {
        // The flag 2965 is the bit 5 of the byte 370 after the numbers.
        assert_eq!(place(2965), (0x2F0 + 370, 1 << 5));
        let mut save = format::empty_for_test();
        assert!(!is_set(&save, 2965));
        set(&mut save, 2965, true);
        assert!(is_set(&save, 2965) && !is_set(&save, 2964) && !is_set(&save, 2966));
        assert_eq!(save.block(format::EVENTS)[0x2F0 + 370], 1 << 5);
        set(&mut save, 2965, false);
        assert!(!is_set(&save, 2965));
    }

    #[test]
    fn the_events_of_x_and_y_are_in_the_block_once() {
        let save = format::empty_x_y_for_test();
        let mut seen = std::collections::HashSet::new();
        for event in crate::event_names::GROUPS_X_Y.iter().flat_map(|g| g.events.iter()) {
            assert!(seen.insert(event.flag), "{} is twice", event.name);
            assert!(place(event.flag).0 < save.block(format::EVENTS).len());
        }
    }

    /// With a save of X or Y that finished the game: the story flags are set.
    #[test]
    fn the_events_of_a_real_save_of_x_and_y_say_the_story_is_finished() {
        let Ok(path) = std::env::var("SANGO_SAVE_X_Y") else { return };
        let save = Save::read(std::path::Path::new(&path)).unwrap();
        assert!(is_set(&save, 2640) && is_set(&save, 2642));
    }

    #[test]
    fn every_named_event_is_in_the_block_once() {
        let mut seen = std::collections::HashSet::new();
        let save = format::empty_for_test();
        for event in GROUPS.iter().flat_map(|g| g.events.iter()) {
            assert!(seen.insert(event.flag), "{} is twice", event.name);
            let (byte, _) = place(event.flag);
            assert!(byte < save.block(format::EVENTS).len(), "{} is outside of the block", event.name);
        }
        assert!(seen.len() > 100);
    }
}
