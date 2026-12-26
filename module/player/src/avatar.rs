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

//! The PSS icon of the character of X and Y: the game puts several pictures one over the other, chosen by the outfit.
//!
//! The file 0 of the archive of the icons says which picture goes with which piece and color.

use gen6_core::fashion::{self, Values};

/// The color of each top of the girl as the icon draws it: four bits for each number of a piece, the even one first.
const GIRL_BODY_COLORS: &[u8] = &[
    0, 33, 53, 153, 167, 84, 160, 103, 9, 80, 49, 131, 16, 67, 103, 8, 0, 0, 0, 0,
    0, 144, 122, 0, 149, 186, 16, 64, 201, 69, 50, 121, 200, 123, 137, 41, 86, 138, 103, 101,
    176, 164, 97, 53, 64, 85, 71, 44, 86, 0, 65, 149, 122, 66, 121, 129, 33, 58, 1, 185,
    101, 147, 53, 144, 153, 0, 1, 65, 101, 121, 0, 97, 146, 52, 1, 9, 3, 176, 88, 137,
    9, 33, 51, 3, 0, 0, 121, 8, 19, 83, 64, 24, 169, 144, 180, 23, 84, 169, 48, 131,
    129, 6, 146, 120, 156, 121, 26, 84, 119, 1, 64, 81, 9, 100, 0,
];
/// The color of each top of the boy as the icon draws it: four bits for each number of a piece, the even one first.
const BOY_BODY_COLORS: &[u8] = &[
    0, 69, 6, 49, 4, 64, 96, 3, 1, 139, 166, 1, 0, 0, 0, 0, 69, 6, 176, 64,
    10, 72, 154, 36, 16, 166, 7, 145, 26, 107, 117, 64, 72, 160, 65, 82, 10, 0, 134, 53,
    67, 38, 64, 134, 0, 0, 52, 48, 0, 65, 117, 73, 171, 11, 3, 146, 120, 28, 84, 7,
    100, 0,
];

/// The layers, from the back to the front.
pub const LAYERS: [&str; 8] = ["Back hair", "Body", "Face", "Front hair", "Fringe", "Eyes", "Hat", "Hat accessory"];

/// The blocks of the table of one character: the choices that have no picture, then the hair (four numbers for each
/// line), the body, the face, the fringe, the eyes, the hats and their accessories.
const NONE: usize = 0;
const HAIR: usize = 1;
const BODY: usize = 2;
const FACE: usize = 3;
const FRONT: usize = 4;
const EYE: usize = 5;
const HAT: usize = 6;
const ACCESSORY: usize = 7;
/// What the table writes in place of the number of a piece for the body and the eyes.
const BODY_PIECE: i16 = -2;
const EYE_PIECE: i16 = -3;

fn word(bytes: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize)
}

/// The lines of a block of the table of one character.
fn lines(table: &[u8], boy: bool, block: usize, numbers: usize) -> Vec<Vec<i16>> {
    let read = || {
        let character = word(table, if boy { 8 } else { 4 })?;
        let (start, end) = (word(table, character + block * 4)?, word(table, character + block * 4 + 4)?);
        table.get(character + start..character + end)
    };
    read().unwrap_or_default().chunks_exact(numbers * 2).map(|line| line.chunks_exact(2).map(|n| i16::from_le_bytes([n[0], n[1]])).collect()).collect()
}

/// The picture of each layer of an outfit: a file of the archive of the icons, or nothing.
pub fn layers(table: &[u8], boy: bool, outfit: &[u8]) -> [Option<usize>; 8] {
    let fields = fashion::fields(boy);
    let value = |name: &str| fields.iter().find(|field| field.name == name).map_or(0, |field| fashion::get(outfit, field.bit, field.width)) as i16;
    let piece = |name: &str| {
        let first = fields.iter().find(|field| field.name == name).and_then(|field| match field.values {
            Values::Piece(first, _) => Some(first as i16),
            _ => None,
        });
        first.filter(|_| value(name) > 0).map(|first| first + value(name) - 1)
    };
    let (skin, hair, eyes) = (value("Skin"), value("Hair color"), value("Eye color"));
    let none = lines(table, boy, NONE, 3);
    let find = |block: usize, id: i16, color: Option<i16>| {
        if none.iter().any(|line| line[0] == id && line[1] == color.unwrap_or(-1) && line[2] == -1) {
            return None;
        }
        lines(table, boy, block, 3).iter().find(|line| line[1] == id && color.map_or(true, |color| line[2] == color)).and_then(|line| usize::try_from(line[0]).ok())
    };
    // The hair has a picture behind the body (1) and one in front of the face (0).
    let hair_layer = |place: i16| {
        let id = piece("Hairstyle")?;
        if none.iter().any(|line| line[0] == id && line[1] == hair && line[2] == place) {
            return None;
        }
        lines(table, boy, HAIR, 4).iter().find(|line| line[1] == id && line[2] == hair && line[3] == place).and_then(|line| usize::try_from(line[0]).ok())
    };
    let dress = piece("Dress");
    let top = dress.or_else(|| piece("Top"));
    let colors = if boy { BOY_BODY_COLORS } else { GIRL_BODY_COLORS };
    let body_color = top.and_then(|id| colors.get(id as usize / 2).map(|&two| if id % 2 == 0 { two & 0x0F } else { two >> 4 })).map_or(0, i16::from);
    let hat = piece("Hat");
    [
        hair_layer(1),
        find(BODY, BODY_PIECE, Some(body_color)),
        piece("Face").and_then(|id| find(FACE, id, Some(skin))),
        hair_layer(0),
        piece("Fringe").and_then(|id| find(FRONT, id, Some(hair))),
        find(EYE, EYE_PIECE, Some(eyes)),
        hat.and_then(|id| find(HAT, id, None)),
        hat.and_then(|_| piece("Hat accessory")).and_then(|id| find(ACCESSORY, id, None)),
    ]
}

/// Puts a picture over another one of the same size, by its alpha.
pub fn over(under: &mut [u8], picture: &[u8]) {
    for (under, over) in under.chunks_exact_mut(4).zip(picture.chunks_exact(4)) {
        let (top, bottom) = (u32::from(over[3]), u32::from(under[3]));
        let alpha = top * 255 + bottom * (255 - top);
        if alpha == 0 {
            continue;
        }
        for k in 0..3 {
            under[k] = ((u32::from(over[k]) * top * 255 + u32::from(under[k]) * bottom * (255 - top)) / alpha) as u8;
        }
        under[3] = (alpha / 255) as u8;
    }
}
