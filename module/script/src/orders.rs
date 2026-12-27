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

//! The movement orders of the characters: a turn, a walk, a jump, a gesture...
//!
//! X and Y do not number them like Omega Ruby and Alpha Sapphire. The editor thinks with one number for each order (the one of Omega
//! Ruby and Alpha Sapphire, and 1000 more than its own number for an order that only X and Y have).

use gen6_core::game::Game;

/// The number that is added to the orders that only X and Y have.
const ONLY_X_Y: i32 = 1000;

/// For each order of X and Y, its common number.
const FROM_X_Y: &[i32] = &[
    0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20,
    21, 22, 23, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 41, 42, 43,
    44, 45, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63,
    64, 65, 66, 67, 68, 69, 70, 71, 72, 73, 74, 75, 76, 77, 78, 79, 1076, 1077, 1078, 102,
    103, 104, 105, 106, 107, 108, 109, 110, 112, 113, 114, 115, 116, 117, 118, 119, 120, 121, 122, 123,
    124, 125, 126, 127, 128, 129, 130, 131, 132, 133, 1110, 1111, 1112, 134, 135, 136, 137, 138, 139, 140,
    141, 142, 143, 144, 1124, 1125, 1126, 145, 146, 147, 148, 149, 150, 154, 155, 1135, 1136, 1137, 1138, 174,
    175, 176, 177, 157, 160, 161, 162, 163, 164, 166, 167, 168, 169, 170, 171, 172, 1156, 1157, 1158, 180,
    181, 182, 183, 1163, 1164, 1165, 1166, 198, 199, 200, 201, 204, 205, 206, 207, 1175, 1176, 1177, 1178, 178,
    184, 1181, 179, 185, 1184, 202, 208, 1187, 203, 209, 1190, 229, 230, 231, 232, 233, 234, 235, 236, 237,
    238, 1201, 239, 240, 241, 243, 244, 245, 246, 247, 248, 249,
];

/// An order that plays a motion of the character.
struct Gesture {
    order: i32,
    /// The motion of the character in each pair of games. Negative: the games do not have the order.
    x_y: i32,
    oras: i32,
    /// The next order starts when the motion is over.
    waits: bool,
    repeats: bool,
    /// False for a motion that stays at its first frame.
    moves: bool,
}

const GESTURES: &[Gesture] = &[
    Gesture { order: 120, x_y: 31, oras: 45, waits: true, repeats: false, moves: true },
    Gesture { order: 121, x_y: 32, oras: 46, waits: true, repeats: false, moves: true },
    Gesture { order: 122, x_y: 39, oras: 53, waits: false, repeats: true, moves: true },
    Gesture { order: 123, x_y: 27, oras: 41, waits: true, repeats: false, moves: true },
    Gesture { order: 124, x_y: 28, oras: 42, waits: true, repeats: false, moves: true },
    Gesture { order: 125, x_y: 29, oras: 43, waits: true, repeats: false, moves: true },
    Gesture { order: 126, x_y: 30, oras: 44, waits: true, repeats: false, moves: true },
    Gesture { order: 127, x_y: 37, oras: 51, waits: true, repeats: false, moves: true },
    Gesture { order: 128, x_y: 38, oras: 52, waits: true, repeats: false, moves: true },
    Gesture { order: 129, x_y: 40, oras: 54, waits: true, repeats: false, moves: true },
    Gesture { order: 130, x_y: 41, oras: 55, waits: true, repeats: false, moves: true },
    Gesture { order: 131, x_y: 42, oras: 56, waits: true, repeats: false, moves: true },
    Gesture { order: 132, x_y: 43, oras: 57, waits: true, repeats: false, moves: true },
    Gesture { order: 133, x_y: 46, oras: 60, waits: true, repeats: false, moves: true },
    Gesture { order: 134, x_y: 71, oras: 85, waits: false, repeats: true, moves: true },
    Gesture { order: 135, x_y: 72, oras: 86, waits: true, repeats: false, moves: true },
    Gesture { order: 136, x_y: 73, oras: 87, waits: true, repeats: false, moves: true },
    Gesture { order: 138, x_y: 74, oras: 88, waits: true, repeats: false, moves: true },
    Gesture { order: 139, x_y: 75, oras: 89, waits: true, repeats: false, moves: true },
    Gesture { order: 140, x_y: 76, oras: 90, waits: true, repeats: false, moves: true },
    Gesture { order: 141, x_y: 78, oras: 92, waits: true, repeats: false, moves: true },
    Gesture { order: 142, x_y: 77, oras: 91, waits: true, repeats: false, moves: true },
    Gesture { order: 143, x_y: 79, oras: 93, waits: true, repeats: false, moves: true },
    Gesture { order: 144, x_y: 14, oras: 28, waits: true, repeats: true, moves: true },
    Gesture { order: 145, x_y: 84, oras: 98, waits: true, repeats: false, moves: true },
    Gesture { order: 146, x_y: 85, oras: 99, waits: false, repeats: true, moves: true },
    Gesture { order: 147, x_y: 86, oras: 100, waits: true, repeats: false, moves: true },
    Gesture { order: 148, x_y: 87, oras: 101, waits: true, repeats: false, moves: true },
    Gesture { order: 149, x_y: 88, oras: 102, waits: true, repeats: false, moves: true },
    Gesture { order: 150, x_y: 89, oras: 103, waits: true, repeats: false, moves: true },
    Gesture { order: 151, x_y: -1, oras: 170, waits: true, repeats: false, moves: true },
    Gesture { order: 152, x_y: -1, oras: 169, waits: true, repeats: false, moves: true },
    Gesture { order: 153, x_y: -1, oras: 171, waits: true, repeats: false, moves: true },
    Gesture { order: 154, x_y: 83, oras: 97, waits: true, repeats: false, moves: true },
    Gesture { order: 155, x_y: 83, oras: 97, waits: false, repeats: false, moves: false },
    Gesture { order: 156, x_y: -1, oras: 236, waits: true, repeats: false, moves: true },
    Gesture { order: 160, x_y: 98, oras: 108, waits: false, repeats: true, moves: true },
    Gesture { order: 161, x_y: 111, oras: 121, waits: true, repeats: false, moves: true },
    Gesture { order: 163, x_y: 87, oras: 101, waits: false, repeats: false, moves: true },
    Gesture { order: 164, x_y: 89, oras: 103, waits: false, repeats: false, moves: true },
    Gesture { order: 174, x_y: 94, oras: 178, waits: true, repeats: true, moves: true },
    Gesture { order: 175, x_y: 95, oras: 176, waits: true, repeats: false, moves: true },
    Gesture { order: 176, x_y: 96, oras: 177, waits: false, repeats: false, moves: true },
    Gesture { order: 177, x_y: 97, oras: 179, waits: true, repeats: false, moves: true },
    Gesture { order: 178, x_y: 97, oras: 179, waits: true, repeats: false, moves: true },
    Gesture { order: 179, x_y: 140, oras: 180, waits: false, repeats: false, moves: true },
    Gesture { order: 180, x_y: 144, oras: 183, waits: true, repeats: true, moves: true },
    Gesture { order: 181, x_y: 141, oras: 181, waits: true, repeats: false, moves: true },
    Gesture { order: 182, x_y: 145, oras: 182, waits: false, repeats: false, moves: true },
    Gesture { order: 183, x_y: 143, oras: 184, waits: true, repeats: false, moves: true },
    Gesture { order: 184, x_y: 143, oras: 184, waits: true, repeats: false, moves: true },
    Gesture { order: 185, x_y: 142, oras: 185, waits: false, repeats: false, moves: true },
    Gesture { order: 186, x_y: -1, oras: 188, waits: true, repeats: true, moves: true },
    Gesture { order: 187, x_y: -1, oras: 186, waits: true, repeats: false, moves: true },
    Gesture { order: 188, x_y: -1, oras: 187, waits: false, repeats: false, moves: true },
    Gesture { order: 189, x_y: -1, oras: 189, waits: true, repeats: false, moves: true },
    Gesture { order: 190, x_y: -1, oras: 189, waits: true, repeats: false, moves: true },
    Gesture { order: 191, x_y: -1, oras: 190, waits: false, repeats: false, moves: true },
    Gesture { order: 192, x_y: -1, oras: 193, waits: true, repeats: true, moves: true },
    Gesture { order: 193, x_y: -1, oras: 191, waits: true, repeats: false, moves: true },
    Gesture { order: 194, x_y: -1, oras: 192, waits: false, repeats: false, moves: true },
    Gesture { order: 195, x_y: -1, oras: 194, waits: true, repeats: false, moves: true },
    Gesture { order: 196, x_y: -1, oras: 194, waits: true, repeats: false, moves: true },
    Gesture { order: 197, x_y: -1, oras: 195, waits: false, repeats: false, moves: true },
    Gesture { order: 198, x_y: 94, oras: 178, waits: true, repeats: true, moves: true },
    Gesture { order: 199, x_y: 95, oras: 176, waits: true, repeats: false, moves: true },
    Gesture { order: 200, x_y: 96, oras: 177, waits: false, repeats: false, moves: true },
    Gesture { order: 201, x_y: 97, oras: 179, waits: true, repeats: false, moves: true },
    Gesture { order: 202, x_y: 97, oras: 179, waits: true, repeats: false, moves: true },
    Gesture { order: 203, x_y: 140, oras: 180, waits: false, repeats: false, moves: true },
    Gesture { order: 204, x_y: 144, oras: 183, waits: true, repeats: true, moves: true },
    Gesture { order: 205, x_y: 141, oras: 181, waits: true, repeats: false, moves: true },
    Gesture { order: 206, x_y: 145, oras: 182, waits: false, repeats: false, moves: true },
    Gesture { order: 207, x_y: 143, oras: 184, waits: true, repeats: false, moves: true },
    Gesture { order: 208, x_y: 143, oras: 184, waits: true, repeats: false, moves: true },
    Gesture { order: 209, x_y: 142, oras: 185, waits: false, repeats: false, moves: true },
    Gesture { order: 210, x_y: -1, oras: 188, waits: true, repeats: true, moves: true },
    Gesture { order: 211, x_y: -1, oras: 186, waits: true, repeats: false, moves: true },
    Gesture { order: 212, x_y: -1, oras: 187, waits: false, repeats: false, moves: true },
    Gesture { order: 213, x_y: -1, oras: 189, waits: true, repeats: false, moves: true },
    Gesture { order: 214, x_y: -1, oras: 189, waits: true, repeats: false, moves: true },
    Gesture { order: 215, x_y: -1, oras: 190, waits: false, repeats: false, moves: true },
    Gesture { order: 216, x_y: -1, oras: 193, waits: true, repeats: true, moves: true },
    Gesture { order: 217, x_y: -1, oras: 191, waits: true, repeats: false, moves: true },
    Gesture { order: 218, x_y: -1, oras: 192, waits: false, repeats: false, moves: true },
    Gesture { order: 219, x_y: -1, oras: 194, waits: true, repeats: false, moves: true },
    Gesture { order: 220, x_y: -1, oras: 194, waits: true, repeats: false, moves: true },
    Gesture { order: 221, x_y: -1, oras: 195, waits: false, repeats: false, moves: true },
    Gesture { order: 222, x_y: -1, oras: 172, waits: true, repeats: false, moves: true },
    Gesture { order: 223, x_y: -1, oras: 173, waits: false, repeats: true, moves: true },
    Gesture { order: 224, x_y: -1, oras: 174, waits: true, repeats: false, moves: true },
    Gesture { order: 225, x_y: -1, oras: 172, waits: true, repeats: false, moves: true },
    Gesture { order: 226, x_y: -1, oras: 173, waits: false, repeats: true, moves: true },
    Gesture { order: 227, x_y: -1, oras: 174, waits: true, repeats: false, moves: true },
    Gesture { order: 228, x_y: -1, oras: 175, waits: true, repeats: false, moves: true },
    Gesture { order: 231, x_y: 171, oras: 158, waits: true, repeats: false, moves: true },
    Gesture { order: 234, x_y: 103, oras: 113, waits: true, repeats: false, moves: true },
    Gesture { order: 235, x_y: 104, oras: 114, waits: true, repeats: false, moves: true },
    Gesture { order: 236, x_y: 105, oras: 115, waits: true, repeats: false, moves: true },
    Gesture { order: 237, x_y: 106, oras: 116, waits: true, repeats: false, moves: true },
    Gesture { order: 238, x_y: 107, oras: 117, waits: true, repeats: false, moves: true },
    Gesture { order: 1112, x_y: 63, oras: -1, waits: true, repeats: false, moves: true },
    Gesture { order: 1124, x_y: 80, oras: -1, waits: true, repeats: false, moves: true },
    Gesture { order: 1125, x_y: 81, oras: -1, waits: true, repeats: false, moves: true },
    Gesture { order: 1126, x_y: 82, oras: -1, waits: true, repeats: false, moves: true },
    Gesture { order: 1137, x_y: 92, oras: -1, waits: true, repeats: false, moves: true },
    Gesture { order: 1138, x_y: 93, oras: -1, waits: true, repeats: false, moves: true },
    Gesture { order: 1163, x_y: 149, oras: -1, waits: true, repeats: true, moves: true },
    Gesture { order: 1164, x_y: 146, oras: -1, waits: true, repeats: false, moves: true },
    Gesture { order: 1165, x_y: 150, oras: -1, waits: false, repeats: false, moves: true },
    Gesture { order: 1166, x_y: 148, oras: -1, waits: true, repeats: false, moves: true },
    Gesture { order: 1175, x_y: 149, oras: -1, waits: true, repeats: true, moves: true },
    Gesture { order: 1176, x_y: 146, oras: -1, waits: true, repeats: false, moves: true },
    Gesture { order: 1177, x_y: 150, oras: -1, waits: false, repeats: false, moves: true },
    Gesture { order: 1178, x_y: 148, oras: -1, waits: true, repeats: false, moves: true },
    Gesture { order: 1181, x_y: 148, oras: -1, waits: true, repeats: false, moves: true },
    Gesture { order: 1184, x_y: 147, oras: -1, waits: false, repeats: false, moves: true },
    Gesture { order: 1187, x_y: 148, oras: -1, waits: true, repeats: false, moves: true },
    Gesture { order: 1190, x_y: 147, oras: -1, waits: false, repeats: false, moves: true },
];

/// The motion of an order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Motion {
    /// Its number in the motions of a character.
    pub number: usize,
    /// The next order starts when the motion is over.
    pub waits: bool,
    pub repeats: bool,
    pub moves: bool,
}

/// The common number of an order of a script of the current game.
pub fn common(order: i32) -> i32 {
    if !Game::current().is_x_y() {
        return order;
    }
    usize::try_from(order).ok().and_then(|k| FROM_X_Y.get(k)).copied().unwrap_or(order)
}

/// The number that the current game gives to an order, from its common number. `None` when the game does not have the order.
pub fn own(common: i32) -> Option<i32> {
    if !Game::current().is_x_y() {
        return (common < ONLY_X_Y).then_some(common);
    }
    FROM_X_Y.iter().position(|&order| order == common).map(|k| k as i32)
}

/// The motion that an order plays (its common number), in the current game.
pub fn motion(common: i32) -> Option<Motion> {
    let found = GESTURES.iter().find(|g| g.order == common)?;
    let number = if Game::current().is_x_y() { found.x_y } else { found.oras };
    Some(Motion { number: usize::try_from(number).ok()?, waits: found.waits, repeats: found.repeats, moves: found.moves })
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn an_order_of_x_and_y_has_one_common_number() {
        let mut seen = std::collections::HashSet::new();
        assert!(FROM_X_Y.iter().all(|order| seen.insert(*order)));
        // The walk of 8 frames, the talk and the mark "!" with its sound.
        assert_eq!((FROM_X_Y[12], FROM_X_Y[122], FROM_X_Y[53]), (13, 143, 57));
    }

    #[test]
    fn an_order_goes_back_to_its_number() {
        for order in 0..FROM_X_Y.len() as i32 {
            let there = common(order);
            assert_eq!(own(there), (there < ONLY_X_Y || Game::current().is_x_y()).then_some(order));
        }
    }
}
