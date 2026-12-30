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

//! Keeps the pictures of a world in the room that a game has for them. With more, the screen or the pictures are damaged in
//! the game, or it stops.

use crate::bch_edit::{add_textures, read_textures, texture_names, TextureBlob};

/// The size of the pictures of the ground of the largest tileset of X and Y.
pub const LIMIT_X_Y: usize = 1_519_872;
/// The room of Omega Ruby and Alpha Sapphire for the pictures of the ground, and for the ones of the props.
pub const LIMIT_ORAS: usize = 0x15E000;
pub const LIMIT_ORAS_PROPS: usize = 0x32000;
/// The two compressed formats that can be made smaller.
const ETC1: u32 = 0xC;
const ETC1_A4: u32 = 0xD;
/// The bytes of one list of commands of a picture of X and Y, and the places of its size and of its format.
const LIST: usize = 32;
const SIZE_AT: usize = 0;
const FORMAT_AT: usize = 16;

fn word(bytes: &[u8], at: usize) -> u32 {
    bytes.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Makes a picture two times smaller on each side. False when this is not possible.
fn halve(picture: &mut TextureBlob) -> bool {
    let size = word(&picture.commands, SIZE_AT);
    let (width, height) = ((size >> 16) as usize, (size & 0xFFFF) as usize);
    let format = word(&picture.commands, FORMAT_AT);
    if (format != ETC1 && format != ETC1_A4) || width % 16 != 0 || height % 16 != 0 {
        return false;
    }
    let Some(raw) = gen6_core::model::halve_etc1(format == ETC1_A4, width, height, &picture.raw) else { return false };
    picture.raw = raw;
    let size = (((width / 2) as u32) << 16 | (height / 2) as u32).to_le_bytes();
    for list in picture.commands.chunks_exact_mut(LIST) {
        list[SIZE_AT..SIZE_AT + 4].copy_from_slice(&size);
    }
    true
}

/// Gives the pictures of a world (`now`, in the form of X and Y) in `limit` bytes. `game` is the same file in the game: its
/// pictures stay as they are, and the largest of the other ones become smaller, one after the other. Also gives the number of
/// pictures that became smaller.
pub fn fit(now: &[u8], game: &[u8], limit: usize) -> Result<(Vec<u8>, usize), String> {
    if now.len() <= limit {
        return Ok((now.to_vec(), 0));
    }
    let kept = texture_names(game)?;
    let mut others = read_textures(now, &texture_names(now)?)?;
    others.retain(|picture| !kept.contains(&picture.name));
    let mut smaller = std::collections::BTreeSet::new();
    loop {
        let made = add_textures(game, &others)?;
        let over = made.len().saturating_sub(limit);
        if over == 0 {
            return Ok((made, smaller.len()));
        }
        // Enough pictures for what is over, so that the file is not made again for each one.
        others.sort_by_key(|picture| std::cmp::Reverse(picture.raw.len()));
        let mut saved = 0;
        for picture in &mut others {
            let before = picture.raw.len();
            if saved < over && halve(picture) {
                saved += before - picture.raw.len();
                smaller.insert(picture.name.clone());
            }
        }
        if saved == 0 {
            return Err("This world has no more room for pictures: take a map out of it, or choose another world.".into());
        }
    }
}
