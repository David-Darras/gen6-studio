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

//! The scripts that several maps share. The game has a table of them: the numbers of the scripts, the file of the archive that
//! holds them, and the file of their texts. The tables below are the ones of the games.

use gen6_core::{Garc, SdCard};
use gen6_script::Amx;

/// The archive of the shared scripts.
pub const ARCHIVE: usize = 29;

/// The first number, the last number, the script file and the text file.
type Range = (u16, u16, u16, u16);

/// Omega Ruby and Alpha Sapphire.
const ORAS: &[Range] = &[
    (2000, 2099, 15, 458), (2100, 2199, 63, 234), (2200, 2224, 77, 125), (2225, 2249, 59, 238),
    (2250, 2259, 34, 125), (2260, 2299, 62, 231), (2500, 2799, 4, 155), (2800, 2819, 53, 260),
    (3000, 4999, 81, 458), (5000, 6999, 81, 458), (7000, 7998, 39, 260), (7999, 7999, 45, 260),
    (9600, 9699, 51, 458), (9720, 9729, 12, 499), (9730, 9739, 2, 634), (9740, 9749, 3, 625),
    (9750, 9759, 13, 493), (9760, 9769, 14, 492), (9770, 9779, 5, 618), (9780, 9789, 7, 601),
    (9790, 9799, 8, 585), (9800, 9809, 9, 572), (9810, 9819, 10, 565), (9820, 9829, 11, 534),
    (9830, 9839, 28, 444), (9840, 9849, 30, 330), (9850, 9859, 31, 330), (9860, 9869, 55, 242),
    (9870, 9879, 67, 173), (9880, 9889, 78, 66), (10050, 10089, 46, 254), (10090, 10093, 64, 258),
    (10094, 10096, 43, 256), (10097, 10099, 42, 257), (10105, 10109, 80, 10), (10110, 10159, 75, 128),
    (10160, 10179, 36, 263), (10200, 10249, 35, 264), (10250, 10269, 57, 458), (10270, 10279, 32, 461),
    (10280, 10289, 40, 244), (10290, 10309, 41, 259), (10310, 10314, 54, 246), (10315, 10324, 69, 460),
    (10325, 10329, 50, 250), (10330, 10349, 33, 458), (10350, 10379, 76, 126), (10380, 10389, 49, 251),
    (10390, 10399, 60, 237), (10400, 10409, 66, 227), (10410, 10424, 33, 458), (10425, 10429, 70, 134),
    (10430, 10439, 79, 11), (10440, 10449, 29, 373), (10450, 10469, 68, 141), (10470, 10479, 6, 607),
    (10480, 10489, 83, 7), (10490, 10499, 52, 249), (10500, 10509, 56, 241), (10510, 10519, 74, 129),
    (10520, 10539, 27, 446), (10540, 10579, 38, 262), (10580, 10609, 47, 253), (10640, 10649, 61, 79),
    (10650, 10654, 82, 19), (10660, 10684, 65, 18), (10780, 10784, 44, 255), (10830, 10839, 58, 239),
    (10840, 10844, 1, 635), (10845, 10864, 37, 164), (10865, 10879, 71, 133), (10880, 10899, 73, 130),
    (10900, 11099, 72, 132), (12000, 12009, 16, 457), (12010, 12019, 17, 456), (12020, 12029, 18, 455),
    (12030, 12039, 19, 454), (12040, 12049, 20, 453), (12050, 12059, 21, 452), (12060, 12069, 22, 451),
    (12070, 12079, 23, 450), (12080, 12089, 24, 449), (12090, 12099, 25, 448), (12100, 12109, 26, 447),
    (20000, 20009, 0, 636), (20010, 20010, 84, 636),
];

/// X and Y.
const XY: &[Range] = &[
    (2000, 2099, 10, 219), (2100, 2199, 43, 97), (2200, 2224, 53, 58), (2225, 2249, 38, 115),
    (2250, 2259, 13, 58), (2260, 2299, 42, 94), (2500, 2799, 2, 132), (2800, 2819, 33, 142),
    (3000, 4999, 55, 219), (5000, 6999, 55, 219), (7000, 7799, 17, 142), (8000, 8799, 26, 142),
    (9600, 9699, 32, 219), (9700, 9729, 19, 141), (9730, 9759, 20, 140), (9760, 9789, 21, 139),
    (9790, 9819, 22, 138), (9820, 9849, 23, 137), (9850, 9879, 24, 136), (9880, 9929, 28, 219),
    (10000, 10089, 27, 130), (10090, 10099, 44, 98), (10105, 10109, 54, 1), (10110, 10159, 51, 60),
    (10160, 10179, 15, 144), (10200, 10249, 14, 145), (10250, 10259, 12, 219), (10260, 10269, 12, 219),
    (10270, 10279, 11, 221), (10280, 10289, 18, 118), (10290, 10309, 12, 219), (10310, 10314, 34, 120),
    (10315, 10324, 49, 220), (10325, 10329, 31, 122), (10330, 10349, 12, 219), (10350, 10379, 52, 59),
    (10380, 10389, 30, 128), (10390, 10399, 40, 114), (10400, 10409, 46, 91), (10410, 10424, 12, 219),
    (10425, 10429, 50, 61), (10430, 10434, 12, 219), (10435, 10439, 35, 119), (10440, 10469, 9, 222),
    (10470, 10479, 12, 219), (10480, 10529, 39, 142), (10530, 10569, 56, 142), (10640, 10649, 41, 65),
    (10650, 10654, 57, 18), (10660, 10699, 45, 62), (10700, 10719, 36, 142), (10720, 10739, 29, 129),
    (10740, 10759, 48, 62), (10760, 10779, 8, 223), (10780, 10784, 25, 131), (10785, 10789, 6, 396),
    (10790, 10794, 7, 395), (10795, 10799, 4, 398), (10800, 10809, 5, 397), (10810, 10829, 3, 399),
    (10830, 10839, 37, 116), (10840, 10844, 1, 422), (10845, 10864, 16, 140), (10865, 10884, 47, 84),
    (20000, 20009, 0, 423), (20010, 20010, 58, 423),
];

/// The script file and the text file of a script number.
pub fn find(x_y: bool, script: i32) -> Option<(usize, usize)> {
    let script = u16::try_from(script).ok()?;
    let table = if x_y { XY } else { ORAS };
    table.iter().find(|r| (r.0..=r.1).contains(&script)).map(|r| (usize::from(r.2), usize::from(r.3)))
}

/// A shared script, ready to run.
pub struct Shared {
    pub amx: Amx,
    /// The address where the script starts.
    pub start: usize,
    /// The file of its texts.
    pub texts: usize,
}

/// Reads the shared script of a number. `None` when the game has no such script, or when its file does not choose it by a
/// table of cases.
pub fn load(garc: &Garc, sd: Option<&SdCard>, x_y: bool, script: i32) -> Option<Shared> {
    let (file, texts) = find(x_y, script)?;
    let amx = Amx::parse(&gen6_script::field_script(garc, sd, file)?).ok()?;
    let start = gen6_script::script_numbers(&amx).into_iter().find(|(number, _)| i32::from(*number) == script)?.1;
    Some(Shared { amx, start, texts })
}
