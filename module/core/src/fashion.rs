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

//! The outfit of the player of X and Y: 16 bytes of the block of the trainer.
//!
//! The bytes are fields of bits, from the low bit. A piece of clothing is 0 for no piece, else its place in its
//! category, from 1. The two characters do not use the same fields.

use crate::text::TextFile;
use crate::{Dump, Garc};
use crate::SdCard;
use std::collections::HashMap;

/// The place of the outfit in the block of the trainer.
pub const OUTFIT_AT: usize = 0x30;
pub const OUTFIT_SIZE: usize = 16;
/// The field with the character of the outfit: 0 girl, 1 boy.
const CHARACTER: (usize, usize) = (3, 3);

/// The text files of the English texts of X and Y: the colors, and the names of the clothes.
const COLOR_TEXTS: usize = 143;
const NAME_TEXTS: usize = 144;
/// The archive of X and Y with the table of the boutiques, the part of the table and the size of one record.
const BOUTIQUE_ARCHIVE: usize = 103;
const BOUTIQUE_PART: usize = 2;
const RECORD: usize = 22;
/// The archive of the English texts of X and Y.
const TEXT_ARCHIVE: usize = 74;

/// What the values of a field are.
#[derive(Clone, Copy)]
pub enum Values {
    /// A piece of clothing: the number of the first one, and how many. With `true`, the field can be empty.
    Piece(u16, u8),
    /// A color: the colors of the list.
    Color(&'static [[u8; 3]]),
    /// A make-up or a paint: the names, with "None" before them.
    Choice(&'static [&'static str]),
}

/// One field: its name, its first bit, its number of bits and its values.
#[derive(Clone, Copy)]
pub struct Field {
    pub name: &'static str,
    pub bit: usize,
    pub width: usize,
    pub values: Values,
}

const fn field(name: &'static str, bit: usize, width: usize, values: Values) -> Field {
    Field { name, bit, width, values }
}

const GIRL_SKIN: &[[u8; 3]] = &[[255, 255, 255], [252, 231, 230], [247, 220, 209], [206, 164, 144]];
const GIRL_HAIR: &[[u8; 3]] = &[[63, 73, 75], [107, 81, 64], [203, 168, 114], [222, 146, 95], [249, 240, 194]];
const GIRL_EYES: &[[u8; 3]] = &[[163, 115, 81], [223, 199, 100], [115, 127, 141], [60, 181, 138], [111, 207, 255]];
const GIRL_MASCARA: &[[u8; 3]] = &[[56, 53, 47], [96, 71, 50], [207, 170, 115], [214, 147, 77], [210, 201, 155]];
const GIRL_SHADOW: &[[u8; 3]] = &[[150, 90, 5], [50, 80, 0], [70, 120, 180], [110, 70, 150], [250, 100, 90]];
const GIRL_CHEEK: &[[u8; 3]] = &[[255, 180, 60], [255, 160, 185], [250, 145, 135], [255, 145, 210], [210, 201, 155]];
const GIRL_LIP: &[[u8; 3]] = &[[255, 190, 150], [255, 170, 190], [255, 120, 230], [190, 0, 55], [210, 201, 155]];
const GIRL_FRECKLES: &[[u8; 3]] = &[[200, 165, 150], [96, 71, 50], [207, 170, 115], [214, 147, 77], [210, 201, 155]];
const BOY_SKIN: &[[u8; 3]] = &[[255, 255, 255], [239, 216, 213], [248, 221, 209], [193, 151, 131]];
const BOY_HAIR: &[[u8; 3]] = &[[85, 84, 84], [106, 82, 73], [196, 171, 123], [198, 143, 96], [233, 232, 195]];
const BOY_EYES: &[[u8; 3]] = &[[160, 113, 81], [221, 195, 110], [115, 127, 141], [124, 196, 140], [111, 207, 255]];
const BOY_OTHER: &[[u8; 3]] = &[[56, 53, 47], [96, 71, 50], [207, 170, 115], [214, 147, 77], [210, 201, 155]];
const BOY_BEARD: &[[u8; 3]] = &[[200, 165, 150], [96, 71, 50], [207, 170, 115], [214, 147, 77], [210, 201, 155]];

const PAINTS: &[&str] = &["Ball", "Eye black", "Cheeks", "Naughty", "Tape", "Tears", "Whiskers"];

/// Where the colors of the two characters are on the SD card: the colors of the girl (39) then the ones of the boy
/// (44), three bytes for each. The game keeps them in this order in its code, and the plugin changes them there.
pub const COLORS_FILE: &str = "player/colors.bin";

/// The colors of the game, in the order of [`COLORS_FILE`].
pub fn game_colors() -> Vec<u8> {
    let girl = [GIRL_SKIN, GIRL_HAIR, GIRL_EYES, GIRL_MASCARA, GIRL_SHADOW, GIRL_CHEEK, GIRL_LIP, GIRL_FRECKLES];
    let boy = [BOY_SKIN, BOY_HAIR, BOY_EYES, BOY_OTHER, BOY_OTHER, BOY_OTHER, BOY_OTHER, BOY_BEARD, BOY_OTHER];
    girl.iter().chain(boy.iter()).flat_map(|colors| colors.iter().flatten().copied()).collect()
}

/// The place in [`game_colors`] of the first color of a field, counted in colors. `None` for a field that the game
/// gives no colors of its own.
pub fn color_slot(boy: bool, name: &str) -> Option<usize> {
    let slots: &[(&str, usize)] = if boy {
        &[("Skin", 39), ("Hair color", 43), ("Eye color", 48), ("Beard color", 73), ("Left paint color", 78), ("Right paint color", 78)]
    } else {
        &[("Skin", 0), ("Hair color", 4), ("Eye color", 9), ("Mascara color", 14), ("Eye shadow color", 19), ("Cheek color", 24), ("Lip color", 29), ("Freckle color", 34)]
    };
    slots.iter().find(|(field, _)| *field == name).map(|&(_, slot)| slot)
}

/// The fields of the girl, in the order of the page.
pub const GIRL: &[Field] = &[
    field("Skin", 6, 2, Values::Color(GIRL_SKIN)),
    field("Hair color", 8, 3, Values::Color(GIRL_HAIR)),
    field("Hairstyle", 20, 4, Values::Piece(33, 6)),
    field("Fringe", 17, 3, Values::Piece(31, 2)),
    field("Face", 24, 3, Values::Piece(39, 4)),
    field("Hat", 11, 6, Values::Piece(0, 31)),
    field("Hat accessory", 69, 5, Values::Piece(204, 24)),
    field("Top", 32, 6, Values::Piece(43, 35)),
    field("Bottom", 38, 7, Values::Piece(78, 45)),
    field("Dress", 45, 4, Values::Piece(123, 10)),
    field("Socks", 49, 5, Values::Piece(133, 27)),
    field("Shoes", 54, 6, Values::Piece(160, 27)),
    field("Bag", 64, 5, Values::Piece(187, 16)),
    field("Bracelet", 27, 2, Values::Piece(203, 1)),
    field("Stand", 29, 2, Values::Piece(228, 1)),
    field("Hook", 60, 2, Values::Piece(229, 1)),
    field("Contact lenses", 74, 1, Values::Choice(&["Worn"])),
    field("Eye color", 83, 3, Values::Color(GIRL_EYES)),
    field("Mascara", 75, 2, Values::Choice(&["Mascara 1", "Mascara 2"])),
    field("Mascara color", 86, 3, Values::Color(GIRL_MASCARA)),
    field("Eye shadow", 77, 2, Values::Choice(&["Worn"])),
    field("Eye shadow color", 89, 3, Values::Color(GIRL_SHADOW)),
    field("Cheeks", 79, 2, Values::Choice(&["Worn"])),
    field("Cheek color", 92, 3, Values::Color(GIRL_CHEEK)),
    field("Lips", 81, 2, Values::Choice(&["Worn"])),
    field("Lip color", 96, 3, Values::Color(GIRL_LIP)),
    field("Freckles", 99, 2, Values::Choice(&["Worn"])),
    field("Freckle color", 101, 3, Values::Color(GIRL_FRECKLES)),
];

/// The fields of the boy, in the order of the page.
pub const BOY: &[Field] = &[
    field("Skin", 6, 2, Values::Color(BOY_SKIN)),
    field("Hair color", 8, 3, Values::Color(BOY_HAIR)),
    field("Hairstyle", 19, 4, Values::Piece(24, 4)),
    field("Fringe", 16, 3, Values::Piece(23, 1)),
    field("Face", 23, 3, Values::Piece(28, 4)),
    field("Hat", 11, 5, Values::Piece(0, 23)),
    field("Hat accessory", 55, 4, Values::Piece(110, 12)),
    field("Top", 32, 6, Values::Piece(32, 35)),
    field("Bottom", 38, 5, Values::Piece(67, 17)),
    field("Socks", 43, 3, Values::Piece(84, 5)),
    field("Shoes", 46, 5, Values::Piece(89, 13)),
    field("Bag", 51, 4, Values::Piece(102, 7)),
    field("Bracelet", 26, 2, Values::Piece(109, 1)),
    field("Stand", 28, 2, Values::Piece(122, 1)),
    field("Hook", 59, 2, Values::Piece(123, 1)),
    field("Contact lenses", 64, 1, Values::Choice(&["Worn"])),
    field("Eye color", 68, 3, Values::Color(BOY_EYES)),
    field("Freckles", 89, 2, Values::Choice(&["Worn"])),
    field("Freckle color", 91, 3, Values::Color(BOY_OTHER)),
    field("Beard", 65, 3, Values::Choice(&["Beard", "Mustache"])),
    field("Beard color", 71, 3, Values::Color(BOY_BEARD)),
    field("Left face paint", 74, 4, Values::Choice(PAINTS)),
    field("Left paint color", 82, 3, Values::Color(BOY_OTHER)),
    field("Right face paint", 78, 4, Values::Choice(PAINTS)),
    field("Right paint color", 85, 3, Values::Color(BOY_OTHER)),
];

pub fn fields(boy: bool) -> &'static [Field] {
    if boy { BOY } else { GIRL }
}

pub fn get(outfit: &[u8], bit: usize, width: usize) -> usize {
    (0..width).map(|i| usize::from(outfit[(bit + i) / 8] >> ((bit + i) % 8) & 1) << i).sum()
}

pub fn set(outfit: &mut [u8], bit: usize, width: usize, value: usize) {
    for i in 0..width {
        let (byte, mask) = ((bit + i) / 8, 1 << ((bit + i) % 8));
        outfit[byte] = if value >> i & 1 == 1 { outfit[byte] | mask } else { outfit[byte] & !mask };
    }
}

/// True when the outfit is one of the character (0 girl, 1 boy): the game gives the first outfit in place of the other.
pub fn is_of(outfit: &[u8], boy: bool) -> bool {
    get(outfit, 0, 3) == 0 && get(outfit, CHARACTER.0, CHARACTER.1) == usize::from(boy)
}

/// An outfit of the character with the first piece of each thing that the character must wear.
pub fn first_outfit(boy: bool) -> [u8; OUTFIT_SIZE] {
    let mut outfit = [0; OUTFIT_SIZE];
    set(&mut outfit, CHARACTER.0, CHARACTER.1, usize::from(boy));
    for field in fields(boy) {
        // The first face and the first skin are the ones of the dummies of the boutiques. The game gives a new player
        // the third skin and the fourth color of hair.
        if field.name == "Skin" {
            set(&mut outfit, field.bit, field.width, 2);
        } else if field.name == "Hair color" {
            set(&mut outfit, field.bit, field.width, 3);
        } else if field.name == "Face" {
            set(&mut outfit, field.bit, field.width, 2);
        } else if matches!(field.name, "Fringe" | "Hairstyle" | "Top" | "Bottom" | "Socks" | "Shoes" | "Bracelet" | "Contact lenses") {
            set(&mut outfit, field.bit, field.width, 1);
        }
    }
    outfit
}

/// The outfits that the code of X and Y holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Clothes {
    /// The clothes of a new player.
    Start,
    /// The clothes of the first scene, in the bedroom.
    Night,
    /// The rival: the character that the player did not choose.
    Rival,
    /// The rival with the Mega Ring.
    RivalWithRing,
}

/// An outfit of the game (see [`Clothes`]).
pub fn game_outfit(boy: bool, clothes: Clothes) -> [u8; OUTFIT_SIZE] {
    let start: &[u8] = match (boy, clothes) {
        (true, Clothes::Start) => &[0x88, 0x60, 0x09, 0x01, 0x01, 0xcb, 0x08, 0x03, 0x21],
        (true, Clothes::Night) => &[0x88, 0x00, 0x09, 0x01, 0x0a, 0x6a, 0x00, 0x00, 0x21],
        (true, Clothes::Rival) => &[0x88, 0x00, 0x09, 0x02, 0x01, 0xcb, 0x08, 0x00, 0x21],
        (true, Clothes::RivalWithRing) => &[0x88, 0x00, 0x09, 0x06, 0x01, 0xcb, 0x08, 0x00, 0x21],
        (false, Clothes::Start) => &[0x80, 0x3a, 0x24, 0x02, 0x00, 0x20, 0x13, 0x03, 0x41, 0x05, 0x10],
        (false, Clothes::Night) => &[0x80, 0x02, 0x24, 0x02, 0x4c, 0x05, 0x90, 0x02, 0x00, 0x04, 0x10],
        (false, Clothes::Rival) => &[0x80, 0x02, 0x44, 0x04, 0x00, 0x20, 0x13, 0x03, 0x01, 0x04, 0x10],
        (false, Clothes::RivalWithRing) => &[0x80, 0x02, 0x44, 0x0c, 0x00, 0x20, 0x13, 0x03, 0x01, 0x04, 0x10],
    };
    let mut outfit = [0; OUTFIT_SIZE];
    outfit[..start.len()].copy_from_slice(start);
    outfit
}

/// The file of the English names of the clothes: the one of the SD card, else the one of the game.
fn names_file(dump: &Dump, sd: Option<&SdCard>) -> Option<TextFile> {
    if let Some(file) = sd.and_then(|sd| sd.read(&names_path())).and_then(|bytes| TextFile::from_bytes(&bytes).ok()) {
        return Some(file);
    }
    let texts = Garc::open(&crate::archive_path(dump.root(), TEXT_ARCHIVE)).ok()?;
    TextFile::from_bytes(texts.first_file(NAME_TEXTS)?).ok()
}

/// The names that the game gives to the clothes, by character and number of the piece.
#[derive(Default)]
pub struct Names {
    found: HashMap<(bool, u16), String>,
    /// The line of the name of each piece in the file of the names.
    lines: HashMap<(bool, u16), usize>,
}

/// Where the English names of the clothes are on the SD card.
fn names_path() -> String {
    format!("game_text/en/{NAME_TEXTS}.bin")
}

impl Names {
    pub fn read(dump: &Dump) -> Names {
        Names::read_with(dump, None)
    }

    /// The same, with the names that the SD card changes.
    pub fn read_with(dump: &Dump, sd: Option<&SdCard>) -> Names {
        Names::try_read(dump, sd).unwrap_or_default()
    }

    /// The name of a piece without its color, when a boutique sells it: the one that can be changed.
    pub fn name(&self, dump: &Dump, sd: Option<&SdCard>, boy: bool, number: u16) -> Option<String> {
        let line = *self.lines.get(&(boy, number))?;
        names_file(dump, sd)?.text(line).map(|name| name.replace("\n", " "))
    }

    /// Changes the English name of a piece on the SD card. The pieces that differ only by their color share it.
    pub fn rename(&self, dump: &Dump, sd: &SdCard, boy: bool, number: u16, name: &str) -> Result<(), String> {
        let line = *self.lines.get(&(boy, number)).ok_or("No boutique sells this piece: it has no name in the game.")?;
        let mut names = names_file(dump, Some(sd)).ok_or("The names of the clothes cannot be read.")?;
        names.set_text(line, name)?;
        sd.write(&names_path(), &names.to_bytes()).map(drop)
    }

    fn try_read(dump: &Dump, sd: Option<&SdCard>) -> Option<Names> {
        let open = |number: usize| Garc::open(&crate::archive_path(dump.root(), number)).ok();
        let (texts, shop) = (open(TEXT_ARCHIVE)?, open(BOUTIQUE_ARCHIVE)?);
        let text = |file: usize| TextFile::from_bytes(texts.first_file(file)?).ok();
        let (colors, names) = (text(COLOR_TEXTS)?, names_file(dump, sd)?);
        let table = shop.first_file(BOUTIQUE_PART)?;
        let mut found = HashMap::new();
        let mut lines = HashMap::new();
        for record in table.chunks_exact(RECORD) {
            let at = |i: usize| u16::from_le_bytes([record[i], record[i + 1]]);
            let Some(name) = names.text(usize::from(at(4))) else { continue };
            let color = colors.text(usize::from(at(12))).filter(|_| at(12) != u16::MAX);
            let name = name.replace("\n", " ");
            let name = match color {
                Some(color) => format!("{name} ({color})"),
                None => name,
            };
            found.insert((at(0) == 1, at(2)), name);
            lines.insert((at(0) == 1, at(2)), usize::from(at(4)));
        }
        Some(Names { found, lines })
    }

    pub fn len(&self) -> usize {
        self.found.len()
    }

    pub fn is_empty(&self) -> bool {
        self.found.is_empty()
    }

    /// The name of a piece. A piece that no boutique sells has its place in the category.
    pub fn piece(&self, boy: bool, field: &Field, number: u16, place: usize) -> String {
        if let Some(name) = self.found.get(&(boy, number)) {
            return name.clone();
        }
        let styles: &[&str] = match (field.name, boy) {
            ("Fringe", false) => &["Down", "Up"],
            ("Fringe", true) => &["Up"],
            ("Hairstyle", false) => &["Bob", "Long", "Medium", "Ponytail", "Short", "Pigtails"],
            ("Hairstyle", true) => &["Medium", "Wavy", "Short", "Very short"],
            _ => &[],
        };
        match styles.get(place) {
            Some(style) => style.to_string(),
            None => format!("{} {}", field.name, place + 1),
        }
    }
}
