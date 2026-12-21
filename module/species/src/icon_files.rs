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

//! The files of the icons that are not the first male icon of a species.
//!
//! The icon of a species and a form is one of the files of the archive 91. This table lists the files for the
//! forms and for the females. The first male icon of each species is in `icons::ICON_FILES`.
//! The numbers come from the tables of the game.

/// The icon of each form of the species that have different icons for their forms: the species, and the file of each form,
/// from the form 0.
pub const FORMS: [(u16, &[u16]); 83] = [
    (3, &[4, 3]),
    (6, &[9, 7, 8]),
    (9, &[13, 12]),
    (15, &[20, 19]),
    (18, &[24, 23]),
    (25, &[37, 39, 31, 35, 33, 38, 34]),
    (65, &[86, 85]),
    (80, &[102, 101]),
    (94, &[117, 116]),
    (115, &[140, 139]),
    (127, &[153, 152]),
    (130, &[157, 156]),
    (142, &[170, 169]),
    (150, &[180, 178, 179]),
    (181, &[215, 214]),
    (201, &[239, 240, 242, 244, 246, 248, 250, 252, 254, 255, 257, 259, 261, 263, 265, 266, 268, 270, 272, 274, 276, 277, 279, 280, 281, 282, 236, 237]),
    (208, &[291, 290]),
    (212, &[296, 295]),
    (214, &[299, 298]),
    (229, &[317, 316]),
    (248, &[338, 337]),
    (254, &[345, 344]),
    (257, &[349, 348]),
    (260, &[353, 352]),
    (282, &[376, 375]),
    (302, &[397, 396]),
    (303, &[399, 398]),
    (306, &[403, 402]),
    (308, &[406, 405]),
    (310, &[409, 408]),
    (319, &[420, 419]),
    (323, &[425, 424]),
    (334, &[437, 436]),
    (351, &[456, 460, 457, 458]),
    (354, &[464, 463]),
    (359, &[471, 469]),
    (362, &[476, 475]),
    (373, &[488, 487]),
    (376, &[492, 491]),
    (380, &[498, 497]),
    (381, &[500, 499]),
    (382, &[502, 501]),
    (383, &[503, 504]),
    (384, &[506, 505]),
    (386, &[510, 508, 509, 511]),
    (412, &[541, 542, 540]),
    (413, &[545, 544, 543]),
    (421, &[553, 554]),
    (422, &[556, 555]),
    (423, &[558, 557]),
    (428, &[564, 563]),
    (445, &[582, 581]),
    (448, &[586, 585]),
    (460, &[599, 598]),
    (475, &[617, 616]),
    (479, &[625, 624, 626, 621, 623, 622]),
    (487, &[635, 636]),
    (492, &[641, 642]),
    (493, &[644, 644, 644, 644, 644, 644, 644, 644, 644, 644, 644, 644, 644, 644, 644, 644, 644, 644]),
    (531, &[689, 688]),
    (550, &[710, 711]),
    (555, &[716, 717]),
    (585, &[751, 752, 750, 753]),
    (586, &[755, 756, 754, 757]),
    (641, &[822, 821]),
    (642, &[824, 823]),
    (645, &[828, 827]),
    (646, &[829, 833, 831]),
    (647, &[835, 836]),
    (648, &[839, 838]),
    (649, &[845, 841, 844, 842, 843]),
    (666, &[874, 876, 877, 878, 879, 880, 881, 882, 883, 864, 865, 866, 867, 868, 869, 870, 871, 872, 873, 875]),
    (669, &[890, 892, 889, 888, 891]),
    (670, &[896, 898, 895, 893, 897, 894]),
    (671, &[901, 903, 900, 899, 902]),
    (676, &[851, 849, 854, 847, 855, 850, 848, 846, 852, 853]),
    (678, &[924, 923]),
    (681, &[937, 936]),
    (710, &[925, 925, 925, 925]),
    (711, &[926, 926, 926, 926]),
    (716, &[963, 964]),
    (719, &[969, 968]),
    (720, &[972, 971]),
];

/// The species whose female has its own icon: the species, and the file of the female icon.
pub const FEMALE: [(u16, u16); 4] = [
    (521, 675),
    (592, 764),
    (593, 766),
    (668, 860),
];

/// The forms with their own icon in the game that is open.
pub fn form_icons() -> &'static [(u16, &'static [u16])] {
    if sango_core::game::Game::current().is_x_y() {
        &sango_species_base::icons_x_y::FORMS
    } else {
        &FORMS
    }
}

/// The species whose female has an icon of its own in the game that is open.
pub fn female_icons() -> &'static [(u16, u16)] {
    if sango_core::game::Game::current().is_x_y() {
        &sango_species_base::icons_x_y::FEMALE
    } else {
        &FEMALE
    }
}
