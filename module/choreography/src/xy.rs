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

//! The choreography files of X and Y. Their step types have other numbers than in Omega Ruby and Alpha Sapphire, and some have fewer
//! parameters. The Studio reads them into the numbers of its list of types and writes them back with the numbers of the file.

/// For each number of a file of X and Y, the number of the type in the list of the Studio. 255: a type that no file of the game uses.
const KINDS: [u8; 186] = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 29, 30, 31, 32,
    33, 34, 36, 37, 38, 40, 42, 43, 45, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55, 56, 58, 59, 60, 61, 62, 63, 64, 65, 66,
    67, 68, 69, 70, 71, 72, 73, 74, 75, 77, 78, 79, 80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 91, 92, 93, 94, 95, 96, 97,
    98, 99, 100, 101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 112, 113, 114, 115, 116, 117, 118, 119, 120,
    121, 122, 123, 124, 125, 126, 127, 128, 129, 130, 131, 132, 133, 134, 135, 136, 137, 138, 139, 140, 141, 142, 143,
    144, 145, 146, 147, 148, 149, 150, 151, 152, 153, 154, 155, 156, 157, 158, 159, 160, 161, 162, 163, 164, 166, 167,
    168, 169, 170, 171, 255, 255, 191, 192, 193, 194, 195, 196, 197, 198, 199, 200, 201, 202, 203, 204, 205, 206, 207,
    208, 209, 210, 211, 212,
];

/// For each number of a file of X and Y, the size of the parameters.
const SIZES: [u8; 186] = [
    0, 20, 16, 32, 4, 24, 20, 12, 16, 8, 4, 8, 8, 8, 8, 8, 36, 4, 24, 0, 32, 32, 48, 8, 56, 8, 4, 8, 16, 20, 20, 28, 4,
    8, 4, 4, 12, 0, 12, 16, 12, 24, 28, 16, 36, 20, 12, 16, 16, 20, 20, 12, 4, 0, 20, 0, 24, 4, 16, 12, 24, 28, 16, 36,
    16, 16, 12, 4, 20, 20, 4, 52, 12, 8, 8, 8, 8, 4, 16, 4, 0, 20, 0, 0, 28, 8, 8, 8, 8, 4, 24, 24, 4, 16, 16, 24, 20,
    20, 16, 12, 0, 8, 4, 8, 4, 8, 8, 0, 20, 16, 4, 8, 8, 0, 76, 16, 12, 24, 16, 16, 12, 24, 24, 24, 24, 24, 80, 80, 8,
    8, 20, 0, 48, 4, 8, 8, 4, 4, 4, 0, 4, 0, 16, 16, 8, 8, 12, 8, 4, 12, 0, 16, 0, 4, 4, 8, 28, 28, 24, 48, 4, 0, 8,
    32, 28, 8, 0, 4, 0, 0, 16, 4, 4, 16, 4, 12, 96, 0, 36, 40, 12, 12, 0, 0, 0, 0,
];

const NONE: u8 = 255;

/// The type and the size of the parameters of a number of the file.
pub fn read(file_kind: u16) -> Option<(u16, usize)> {
    let at = usize::from(file_kind);
    let kind = *KINDS.get(at)?;
    (kind != NONE).then(|| (u16::from(kind), usize::from(SIZES[at])))
}

/// The number in the file and the size of the parameters of a type, when the game has this type.
pub fn written(kind: u16) -> Option<(u16, usize)> {
    let at = KINDS.iter().position(|&k| k != NONE && u16::from(k) == kind)?;
    Some((at as u16, usize::from(SIZES[at])))
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::schema::STEP_SIZES;

    #[test]
    fn each_type_goes_to_the_file_and_back() {
        for file_kind in 0..KINDS.len() as u16 {
            let Some((kind, size)) = read(file_kind) else { continue };
            assert_eq!(written(kind), Some((file_kind, size)));
            // X and Y never have more parameters, but for the header of the first family.
            assert!(kind == 0 || size <= usize::from(STEP_SIZES[usize::from(kind)]), "{file_kind}");
        }
    }
}
