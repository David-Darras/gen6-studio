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

//! What the pages need to show an item in a list: its picture, its price and its pocket.
//!
//! The picture of an item is a file of the archive 92 ([`ICON_FILES`] gives the file of each item). Several items have no
//! picture: they use the empty file [`NO_ICON`]. The price and the pocket are in the file of the item data (the archive
//! 197); the names are in the file 116 of the texts.


/// The archive of the pictures of the items.
pub const ARCHIVE: usize = 92;

/// The archive of the data of the items.
pub const DATA_ARCHIVE: usize = 197;

/// The file of texts with the names of the items.
pub const NAME_FILE: usize = 116;

/// The number of items (without the item 0, which is no item).
pub const COUNT: usize = 775;

/// The file for an item that has no picture.
pub const NO_ICON: u16 = 629;

/// The size of a picture, in pixels.
pub const SIZE: usize = 30;

/// The file of the picture of each item, from the item 0 (no item) to the item 775.
pub const ICON_FILES: [u16; 776] = [
    629, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18,
    19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38,
    39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58,
    59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72, 73, 74, 75, 76, 77, 78,
    79, 80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94, 95, 96, 97, 98,
    99, 100, 101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 629, 629, 629, 112, 113, 114, 115,
    629, 629, 629, 629, 629, 629, 629, 629, 629, 629, 629, 629, 629, 629, 116, 117, 118, 119, 120, 121,
    122, 123, 124, 125, 126, 127, 128, 129, 130, 131, 132, 133, 134, 135, 136, 137, 138, 139, 140, 141,
    142, 143, 144, 145, 146, 147, 148, 149, 150, 151, 152, 153, 154, 155, 156, 157, 158, 159, 160, 161,
    162, 163, 164, 165, 166, 167, 168, 169, 170, 171, 172, 173, 174, 175, 176, 177, 178, 179, 180, 181,
    182, 183, 184, 185, 186, 187, 188, 189, 190, 191, 192, 193, 194, 195, 196, 197, 198, 199, 200, 201,
    202, 203, 204, 205, 206, 207, 208, 209, 210, 211, 212, 213, 214, 215, 216, 217, 218, 219, 220, 221,
    222, 223, 224, 225, 226, 227, 228, 229, 230, 231, 232, 233, 234, 235, 236, 237, 238, 239, 105, 240,
    241, 242, 243, 244, 245, 246, 247, 248, 249, 250, 251, 252, 253, 254, 255, 256, 257, 258, 259, 260,
    261, 262, 263, 264, 265, 266, 267, 268, 269, 270, 271, 272, 273, 274, 275, 276, 277, 278, 279, 280,
    281, 282, 283, 284, 285, 286, 287, 288, 289, 290, 291, 292, 293, 294, 295, 296, 297, 298, 299, 300,
    301, 302, 303, 304, 305, 306, 307, 308, 309, 310, 311, 311, 312, 313, 314, 315, 313, 312, 316, 309,
    314, 314, 312, 311, 312, 317, 323, 312, 312, 318, 319, 320, 320, 321, 312, 321, 311, 322, 315, 312,
    311, 313, 316, 313, 319, 316, 319, 323, 309, 312, 316, 311, 312, 309, 315, 312, 312, 316, 324, 315,
    318, 312, 317, 309, 320, 323, 316, 309, 316, 323, 309, 312, 322, 309, 312, 312, 319, 312, 319, 320,
    320, 324, 312, 325, 312, 321, 314, 319, 325, 310, 325, 313, 311, 318, 312, 312, 325, 312, 324, 311,
    326, 327, 328, 326, 328, 588, 629, 629, 329, 330, 331, 332, 333, 334, 335, 336, 337, 338, 339, 340,
    341, 342, 343, 344, 345, 346, 347, 348, 349, 350, 351, 352, 353, 354, 355, 356, 357, 358, 359, 360,
    361, 362, 363, 364, 365, 366, 367, 368, 369, 370, 371, 372, 373, 374, 375, 376, 377, 378, 379, 380,
    381, 382, 383, 384, 385, 386, 387, 388, 389, 390, 391, 392, 393, 394, 395, 396, 397, 398, 399, 400,
    401, 0, 402, 403, 404, 629, 629, 629, 629, 629, 629, 629, 629, 629, 629, 629, 629, 629, 629, 629,
    629, 629, 629, 629, 629, 629, 629, 629, 629, 629, 629, 629, 405, 406, 407, 408, 409, 410, 411, 412,
    413, 414, 415, 416, 417, 418, 419, 420, 421, 422, 423, 424, 425, 426, 427, 428, 429, 430, 431, 432,
    433, 434, 435, 436, 437, 438, 439, 440, 441, 442, 443, 444, 445, 446, 447, 448, 449, 450, 451, 452,
    453, 454, 455, 456, 457, 458, 459, 460, 461, 462, 463, 464, 465, 466, 467, 468, 469, 470, 471, 472,
    473, 474, 475, 476, 477, 478, 479, 480, 481, 482, 483, 484, 485, 486, 487, 488, 489, 490, 320, 312,
    309, 491, 492, 493, 0, 0, 494, 495, 496, 496, 497, 498, 499, 500, 501, 502, 491, 494, 503, 504,
    505, 506, 620, 507, 621, 508, 509, 510, 622, 623, 511, 624, 625, 626, 627, 628, 512, 513, 514, 515,
    516, 517, 518, 519, 520, 521, 522, 523, 524, 525, 526, 527, 528, 529, 530, 531, 532, 533, 534, 535,
    536, 537, 538, 539, 540, 541, 542, 543, 544, 545, 312, 309, 315, 546, 312, 547, 548, 549, 550, 551,
    552, 553, 554, 555, 556, 557, 558, 559, 560, 561, 562, 563, 564, 565, 566, 567, 568, 629, 569, 570,
    571, 572, 573, 574, 575, 576, 577, 578, 579, 580, 581, 582, 583, 584, 585, 586, 587, 328, 589, 590,
    591, 592, 593, 594, 595, 629, 629, 629, 629, 629, 629, 596, 597, 598, 599, 600, 601, 602, 603, 604,
    605, 606, 607, 608, 609, 610, 611, 612, 613, 614, 615, 616, 617, 629, 618, 619,
];

/// The number of items in X and Y (without the item 0), and the file for an item that has no picture there.
pub const COUNT_X_Y: usize = 717;
pub const NO_ICON_X_Y: u16 = 577;

/// The file of the picture of each item in X and Y, from the item 0 to the item 717. The numbers come from the table of the game and
/// agree with the pictures that Omega Ruby and Alpha Sapphire share.
pub const ICON_FILES_X_Y: [u16; 718] = [
    577, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18,
    19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38,
    39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58,
    59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72, 73, 74, 75, 76, 77, 78,
    79, 80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94, 95, 96, 97, 98,
    99, 100, 101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 577, 577, 577, 112, 113, 114, 115,
    577, 577, 577, 577, 577, 577, 577, 577, 577, 577, 577, 577, 577, 577, 116, 117, 118, 119, 120, 121,
    122, 123, 124, 125, 126, 127, 128, 129, 130, 131, 132, 133, 134, 135, 136, 137, 138, 139, 140, 141,
    142, 143, 144, 145, 146, 147, 148, 149, 150, 151, 152, 153, 154, 155, 156, 157, 158, 159, 160, 161,
    162, 163, 164, 165, 166, 167, 168, 169, 170, 171, 172, 173, 174, 175, 176, 177, 178, 179, 180, 181,
    182, 183, 184, 185, 186, 187, 188, 189, 190, 191, 192, 193, 194, 195, 196, 197, 198, 199, 200, 201,
    202, 203, 204, 205, 206, 207, 208, 209, 210, 211, 212, 213, 214, 215, 216, 217, 218, 219, 220, 221,
    222, 223, 224, 225, 226, 227, 228, 229, 230, 231, 232, 233, 234, 235, 236, 237, 238, 239, 105, 240,
    241, 242, 243, 244, 245, 246, 247, 248, 249, 250, 251, 252, 253, 254, 255, 256, 257, 258, 259, 260,
    261, 262, 263, 264, 265, 266, 267, 268, 269, 270, 271, 272, 273, 274, 275, 276, 277, 278, 279, 280,
    281, 282, 283, 284, 285, 286, 287, 288, 289, 290, 291, 292, 293, 294, 295, 296, 297, 298, 299, 300,
    301, 302, 303, 304, 305, 306, 307, 308, 309, 310, 311, 311, 312, 313, 314, 315, 313, 312, 316, 309,
    314, 314, 312, 311, 312, 317, 323, 312, 312, 318, 319, 320, 320, 321, 312, 321, 311, 322, 315, 312,
    311, 313, 316, 313, 319, 316, 319, 323, 309, 312, 316, 311, 312, 309, 315, 312, 312, 316, 324, 315,
    318, 312, 317, 309, 320, 323, 316, 309, 316, 323, 309, 312, 322, 309, 312, 312, 319, 312, 319, 320,
    320, 324, 312, 325, 312, 321, 314, 319, 325, 310, 325, 313, 311, 318, 312, 312, 325, 312, 324, 311,
    326, 327, 328, 326, 328, 0, 577, 577, 329, 330, 331, 332, 333, 334, 335, 336, 337, 338, 339, 340,
    341, 342, 343, 344, 345, 346, 347, 348, 349, 350, 351, 352, 353, 354, 355, 356, 357, 358, 359, 360,
    361, 362, 363, 364, 365, 366, 367, 368, 369, 370, 371, 372, 373, 374, 375, 376, 377, 378, 379, 380,
    381, 382, 383, 384, 385, 386, 387, 388, 389, 390, 391, 392, 393, 394, 395, 396, 397, 398, 399, 400,
    401, 0, 402, 403, 404, 577, 577, 577, 577, 577, 577, 577, 577, 577, 577, 577, 577, 577, 577, 577,
    577, 577, 577, 577, 577, 577, 577, 577, 577, 577, 577, 577, 405, 406, 407, 408, 409, 410, 411, 412,
    413, 414, 415, 416, 417, 418, 419, 420, 421, 422, 423, 424, 425, 426, 427, 428, 429, 430, 431, 432,
    433, 434, 435, 436, 437, 438, 439, 440, 441, 442, 443, 444, 445, 446, 447, 448, 449, 450, 451, 452,
    453, 454, 455, 456, 457, 458, 459, 460, 461, 462, 463, 464, 465, 466, 467, 468, 469, 470, 471, 472,
    473, 474, 475, 476, 477, 478, 479, 480, 481, 482, 483, 484, 485, 486, 487, 488, 489, 490, 320, 315,
    309, 491, 492, 493, 0, 0, 494, 495, 496, 496, 497, 498, 499, 500, 501, 502, 491, 494, 503, 504,
    505, 506, 568, 507, 569, 508, 509, 510, 570, 571, 511, 572, 573, 574, 575, 576, 512, 513, 514, 515,
    516, 517, 518, 519, 520, 521, 522, 523, 524, 525, 526, 527, 528, 529, 530, 531, 532, 533, 534, 535,
    536, 537, 538, 539, 540, 541, 542, 543, 544, 545, 312, 309, 315, 546, 312, 547, 548, 549, 550, 551,
    552, 553, 554, 555, 556, 557, 558, 559, 560, 561, 562, 563, 564, 565, 566, 567, 577, 577,
];

/// The number of items (without the item 0) in the game that is open.
pub fn count() -> usize {
    if crate::game::Game::current().is_x_y() {
        COUNT_X_Y
    } else {
        COUNT
    }
}

/// The file that an item without a picture has in the game that is open.
pub fn no_icon() -> u16 {
    if crate::game::Game::current().is_x_y() {
        NO_ICON_X_Y
    } else {
        NO_ICON
    }
}

/// The file of the picture of an item, when it has one of its own.
pub fn file_of(item: usize) -> Option<usize> {
    let (table, none): (&[u16], u16) = if crate::game::Game::current().is_x_y() { (&ICON_FILES_X_Y, NO_ICON_X_Y) } else { (&ICON_FILES, NO_ICON) };
    table.get(item).copied().filter(|&file| file != none).map(|file| file as usize)
}

/// The file of X and Y for a file of the pictures of Omega Ruby and Alpha Sapphire (the numbers of the packs): the one of the
/// same item, when X and Y have the item.
pub fn x_y_file(oras: u16) -> Option<u16> {
    ICON_FILES.iter().zip(ICON_FILES_X_Y.iter()).find(|&(&from, &to)| from == oras && from != NO_ICON && to != NO_ICON_X_Y).map(|(_, &to)| to)
}

/// The RGBA pixels of a picture file (compressed or not).
pub fn decode(bytes: &[u8]) -> Result<Vec<u8>, String> {
    crate::clim::decode_sized(bytes, SIZE, SIZE)
}

/// The price in Poké Dollars and the number of the pocket of the Bag, from the file of the data of an item. The file keeps
/// the price in tens of Poké Dollars.
pub fn price_and_pocket(file: &[u8]) -> (u32, u8) {
    if file.len() < 10 {
        return (0, 0);
    }
    let price = u16::from_le_bytes([file[0], file[1]]) as u32 * 10;
    let pocket = ((u16::from_le_bytes([file[8], file[9]]) >> 7) & 0xF) as u8;
    (price, pocket)
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn the_icon_table_of_x_and_y_is_whole() {
        assert_eq!(ICON_FILES_X_Y.len(), COUNT_X_Y + 1);
        assert_eq!((ICON_FILES_X_Y[0], ICON_FILES_X_Y[1], ICON_FILES_X_Y[2]), (NO_ICON_X_Y, 0, 1));
        assert!(ICON_FILES_X_Y.iter().all(|&file| file <= NO_ICON_X_Y));
        // The Poké Ball and the first Mega Stone-free items share their pictures with the other games.
        assert_eq!(ICON_FILES_X_Y[1], ICON_FILES[1]);
    }

    #[test]
    fn the_price_and_the_pocket_are_read_from_the_file() {
        let mut file = [0u8; 36];
        file[0] = 30;
        file[8] = 0x9f;
        file[9] = 0x20;
        assert_eq!(price_and_pocket(&file), (300, 1));
        assert_eq!(price_and_pocket(&[0; 4]), (0, 0));
        assert_eq!(file_of(0), None);
        assert_eq!(file_of(1), Some(0));
    }
}
