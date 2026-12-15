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

//! The training bags of Super Training (Alpha Sapphire, version 1.4), as the game has them in its memory: the studio does not find them in
//! the files of the dump.

/// The 26 bags: the kind, the effect, the strength, the points that a use costs and the message of the success. The number of a bag is its
/// place plus 1.
pub const BAGS: [(u16, u16, f32, u16, u16); 26] = [
    (0, 0, 1.0, 2, 0),
    (0, 0, 4.0, 5, 0),
    (0, 0, 12.0, 10, 0),
    (1, 1, 1.0, 2, 1),
    (1, 1, 4.0, 5, 1),
    (1, 1, 12.0, 10, 1),
    (2, 2, 1.0, 2, 2),
    (2, 2, 4.0, 5, 2),
    (2, 2, 12.0, 10, 2),
    (1, 3, 1.0, 2, 3),
    (1, 3, 4.0, 5, 3),
    (1, 3, 12.0, 10, 3),
    (2, 4, 1.0, 2, 4),
    (2, 4, 4.0, 5, 4),
    (2, 4, 12.0, 10, 4),
    (3, 5, 1.0, 2, 5),
    (3, 5, 4.0, 5, 5),
    (3, 5, 12.0, 10, 5),
    (1, 6, 1.5, 2, 6),
    (2, 7, 1.5, 2, 7),
    (3, 8, 1.5, 2, 8),
    (0, 9, 1.5, 2, 9),
    (4, 10, 2.0, 2, 10),
    (5, 11, 0.0, 2, 11),
    (6, 12, 0.0, 20, 12),
    (7, 13, 20.0, 50, 13),
];
