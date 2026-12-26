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

//! The material and visibility animations of Omega Ruby and Alpha Sapphire, written again in the form of X and Y.
//!
//! These animations show the eyes, the mouth and the parts that are only there during a move. X and Y have the same content with
//! another header, other loop flags, keys that are not packed and a number for each element of a visibility animation.

use std::collections::{BTreeMap, HashMap};

/// The animation lists of a file: materials and visibility.
const MATERIAL_LIST: usize = 9;
const VISIBILITY_LIST: usize = 10;
const HEADER: usize = 0x38;
const POINTER: u32 = 0;
const STRING: u32 = 1;

struct File {
    content: Vec<u8>,
    strings: Vec<u8>,
    /// The places of the content that hold an offset, with the section that the offset is in.
    places: BTreeMap<usize, u32>,
}

fn word(data: &[u8], at: usize) -> Result<u32, String> {
    data.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).ok_or_else(|| "An animation file is cut.".to_string())
}

fn number(data: &[u8], at: usize) -> Result<f32, String> {
    word(data, at).map(f32::from_bits)
}

impl File {
    fn read(data: &[u8]) -> Result<File, String> {
        if data.len() < 0x44 || !data.starts_with(b"BCH") {
            return Err("This is not an animation file of Omega Ruby and Alpha Sapphire.".into());
        }
        let section = |offset: usize, length: usize| -> Result<Vec<u8>, String> {
            let start = word(data, offset)? as usize;
            let length = word(data, length)? as usize;
            data.get(start..start + length).map(<[u8]>::to_vec).ok_or_else(|| "A section of an animation file is out of the file.".to_string())
        };
        if word(data, 0x28)? != 0 || word(data, 0x2C)? != 0 {
            return Err("An animation file has data that only a model has.".into());
        }
        let mut places = BTreeMap::new();
        for entry in section(0x1C, 0x34)?.chunks_exact(4) {
            let value = u32::from_le_bytes([entry[0], entry[1], entry[2], entry[3]]);
            let (kind, place) = (value >> 25, (value & 0x01FF_FFFF) as usize);
            match kind {
                POINTER => places.insert(place * 4, kind),
                STRING => places.insert(place, kind),
                _ => return Err(format!("An animation file has a relocation of the kind {kind}.")),
            };
        }
        Ok(File { content: section(0x08, 0x20)?, strings: section(0x0C, 0x24)?, places })
    }

    fn word(&self, at: usize) -> Result<u32, String> {
        word(&self.content, at)
    }

    fn put(&mut self, at: usize, value: u32) {
        self.content[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn push(&mut self, value: u32) {
        self.content.extend_from_slice(&value.to_le_bytes());
    }

    /// The file again in the form that it was read from: the header of `data` with the new sections.
    fn write_as_read(&self, data: &[u8]) -> Vec<u8> {
        let start = |at: usize| word(data, at).unwrap_or(0) as usize;
        let content_at = start(0x08);
        let strings_at = content_at + self.content.len();
        let commands_at = (strings_at + self.strings.len()).next_multiple_of(4);
        let raw_at = commands_at.next_multiple_of(0x80);
        let relocations = self.places.len() * 4;
        let mut out = data[..content_at].to_vec();
        out.extend_from_slice(&self.content);
        out.extend_from_slice(&self.strings);
        out.resize(raw_at, 0);
        for (&place, &kind) in &self.places {
            let place = if kind == POINTER { place / 4 } else { place };
            out.extend_from_slice(&(kind << 25 | place as u32).to_le_bytes());
        }
        for (at, value) in [(0x0C, strings_at), (0x10, commands_at), (0x14, raw_at), (0x18, raw_at), (0x1C, raw_at), (0x20, self.content.len()), (0x24, self.strings.len()), (0x34, relocations)] {
            out[at..at + 4].copy_from_slice(&(value as u32).to_le_bytes());
        }
        out.resize(out.len().next_multiple_of(0x80), 0);
        out
    }

    /// The text that the word at `at` points to.
    fn text(&self, at: usize) -> Result<String, String> {
        let start = self.word(at)? as usize;
        let text = self.strings.get(start..).and_then(|rest| rest.split(|&b| b == 0).next()).ok_or_else(|| "A name of an animation file is out of the file.".to_string())?;
        Ok(String::from_utf8_lossy(text).into_owned())
    }

    fn write(&self) -> Vec<u8> {
        let strings_at = HEADER + self.content.len();
        let commands_at = strings_at + self.strings.len();
        let raw_at = commands_at.next_multiple_of(0x80);
        let relocations = self.places.len() * 4;
        let mut out = b"BCH\0".to_vec();
        out.extend_from_slice(&[0x07, 0x07, 0x0D, 0x97]);
        for value in [HEADER, strings_at, commands_at, raw_at, raw_at, self.content.len(), self.strings.len(), 0, 0, relocations, 0, 0] {
            out.extend_from_slice(&(value as u32).to_le_bytes());
        }
        out.extend_from_slice(&self.content);
        out.extend_from_slice(&self.strings);
        out.resize(raw_at, 0);
        for (&place, &kind) in &self.places {
            let place = if kind == POINTER { place / 4 } else { place };
            out.extend_from_slice(&(kind << 25 | place as u32).to_le_bytes());
        }
        out.resize(out.len().next_multiple_of(0x80), 0);
        out
    }
}

/// The keys of a curve as frame, value and two slopes.
fn keys(data: &[u8], at: usize, packing: u32, count: usize, scale: f32, offset: f32, frame_scale: f32) -> Result<Vec<[f32; 4]>, String> {
    let bytes = |from: usize, length: usize| data.get(from..from + length).ok_or_else(|| "The keys of a curve are cut.".to_string());
    (0..count)
        .map(|k| {
            let value = |raw: u32| raw as f32 * scale + offset;
            let (frame, value, left, right) = match packing {
                0 => {
                    let from = at + 16 * k;
                    return Ok([number(data, from)?, number(data, from + 4)?, number(data, from + 8)?, number(data, from + 12)?]);
                }
                // A frame on 12 bits, a value on 20 bits, two slopes on 16 bits.
                1 => {
                    let first = word(data, at + 8 * k)?;
                    let slopes = word(data, at + 8 * k + 4)?;
                    (first & 0xFFF, value(first >> 12), f32::from(slopes as u16 as i16) / 256.0, f32::from((slopes >> 16) as u16 as i16) / 256.0)
                }
                // A frame on 8 bits, a value on 16 bits, two slopes on 12 bits.
                2 => {
                    let b = bytes(at + 6 * k, 6)?;
                    let slope = |raw: u32| (((raw << 20) as i32) >> 20) as f32 / 32.0;
                    let left = u32::from(b[3]) | u32::from(b[4] & 0x0F) << 8;
                    let right = u32::from(b[4] >> 4) | u32::from(b[5]) << 4;
                    (u32::from(b[0]), value(u32::from(u16::from_le_bytes([b[1], b[2]]))), slope(left), slope(right))
                }
                // One slope for both sides. The frame is not scaled.
                3 => {
                    let from = at + 12 * k;
                    let slope = number(data, from + 8)?;
                    return Ok([number(data, from)?, number(data, from + 4)?, slope, slope]);
                }
                // A frame with 5 bits after the point, a value on 16 bits, one slope on 16 bits.
                4 => {
                    let b = bytes(at + 6 * k, 6)?;
                    let short = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
                    let slope = f32::from(short(4) as i16) / 256.0;
                    return Ok([f32::from(short(0) as i16) / 32.0 * frame_scale, value(u32::from(short(2))), slope, slope]);
                }
                5 => {
                    let raw = word(data, at + 4 * k)?;
                    let slope = ((raw as i32) >> 20) as f32 / 32.0;
                    (raw & 0xFF, value(raw >> 8 & 0xFFF), slope, slope)
                }
                _ => return Err(format!("A curve has keys of the unknown packing {packing}.")),
            };
            Ok([frame as f32 * frame_scale, value, left, right])
        })
        .collect()
}

/// Writes the curve at `at` again at the end of the content, with keys that are not packed. Returns its new place.
fn unpacked_curve(file: &mut File, at: usize) -> Result<usize, String> {
    let (start, end, repeat, flags) = (file.word(at)?, file.word(at + 4)?, file.word(at + 8)?, file.word(at + 12)?);
    let (scale, offset, frame_scale) = (number(&file.content, at + 16)?, number(&file.content, at + 20)?, number(&file.content, at + 24)?);
    let step = file.word(at + 28)?;
    let (interpolation, packing, count) = (flags & 0xFF, flags >> 8 & 0xFF, (flags >> 16) as usize);
    if interpolation != 2 {
        return Err(format!("A curve has the unknown interpolation {interpolation}."));
    }
    let data = file.word(at + 32)? as usize;
    let keys = keys(&file.content, data, packing, count, scale, offset, frame_scale)?;
    file.places.remove(&(at + 32));

    let new = file.content.len().next_multiple_of(4);
    file.content.resize(new, 0);
    for value in [start, end, repeat] {
        file.push(value);
    }
    file.places.insert(new + 12, POINTER);
    file.push((new + 20) as u32);
    for value in [1, start, end, interpolation | (count as u32) << 16, step, 1.0f32.to_bits(), 0, 1.0f32.to_bits()] {
        file.push(value);
    }
    file.places.insert(new + 48, POINTER);
    file.push((new + 52) as u32);
    for key in keys {
        for value in key {
            file.push(value.to_bits());
        }
    }
    Ok(new)
}

fn animations(file: &File, list: usize) -> Result<Vec<usize>, String> {
    let (table, count) = (file.word(12 * list)? as usize, file.word(12 * list + 4)? as usize);
    (0..count).map(|k| file.word(table + 4 * k).map(|a| a as usize)).collect()
}

/// The kinds of the elements that move the picture of a material, one for each texture unit.
const TRANSLATIONS: [u32; 3] = [0x20015, 0x20018, 0x2001B];
/// The word of an element whose two values are constant.
const BOTH_CONSTANT: u32 = 0xC03;

/// The elements of the material animations of a file that move a picture, as (material, texture unit).
pub fn moved_pictures(data: &[u8]) -> Result<Vec<(String, usize)>, String> {
    let file = File::read(data)?;
    let mut moved = Vec::new();
    for anim in animations(&file, MATERIAL_LIST)? {
        let (table, count) = (file.word(anim + 12)? as usize, file.word(anim + 16)? as usize);
        for place in 0..count {
            let element = file.word(table + 4 * place)? as usize;
            let kind = file.word(element + 4)?;
            if let Some(unit) = TRANSLATIONS.iter().position(|&k| k == kind) {
                moved.push((file.text(element)?, unit));
            }
        }
    }
    Ok(moved)
}

/// The resting animation of a motion pack, where each picture of `resting` (material, texture unit, place) that it does not
/// move is held at its place. X and Y get the materials that they animate ready from this animation only: without it the
/// pictures of the other animations never move.
pub fn hold_pictures(data: &[u8], resting: &[(String, usize, [f32; 2])]) -> Result<Vec<u8>, String> {
    let moved = moved_pictures(data)?;
    let mut file = File::read(data)?;
    let missing: Vec<_> = resting.iter().filter(|(name, unit, _)| !moved.iter().any(|(n, u)| n == name && u == unit)).collect();
    let Some(&anim) = animations(&file, MATERIAL_LIST)?.first() else { return Ok(data.to_vec()) };
    if missing.is_empty() {
        return Ok(data.to_vec());
    }
    let (table, count) = (file.word(anim + 12)? as usize, file.word(anim + 16)? as usize);
    let mut elements = (0..count).map(|place| file.word(table + 4 * place)).collect::<Result<Vec<_>, _>>()?;
    for (name, unit, place) in missing {
        let text = file.strings.len() as u32;
        file.strings.extend_from_slice(name.as_bytes());
        file.strings.push(0);
        file.content.resize(file.content.len().next_multiple_of(4), 0);
        let element = file.content.len();
        file.places.insert(element, STRING);
        for value in [text, TRANSLATIONS[*unit], BOTH_CONSTANT, place[0].to_bits(), place[1].to_bits()] {
            file.push(value);
        }
        elements.push(element as u32);
    }
    let list = file.content.len();
    for (place, &element) in elements.iter().enumerate() {
        file.places.insert(list + 4 * place, POINTER);
        file.push(element);
    }
    file.places.insert(anim + 12, POINTER);
    file.put(anim + 12, list as u32);
    file.put(anim + 16, elements.len() as u32);
    Ok(file.write_as_read(data))
}

/// The animation file in the form of X and Y. A file without material or visibility animation keeps its content.
pub fn animation(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut file = File::read(data)?;
    let mut curves: HashMap<usize, usize> = HashMap::new();
    for list in [MATERIAL_LIST, VISIBILITY_LIST] {
        for anim in animations(&file, list)? {
            // The kind of the animation moves to the low byte and the loop bit to the next one.
            let flags = file.word(anim + 4)?;
            let low = flags & 0xFFFF;
            // A visibility animation also carries the number of its elements in the high half.
            let high = if list == VISIBILITY_LIST { file.word(anim + 16)? << 16 } else { flags & 0xFFFF_0000 };
            file.put(anim + 4, high | low >> 8 | (low & 1) << 8);
            // X and Y leave no pointer to an empty list.
            // Only a material animation has a second list.
            let lists: &[(usize, usize)] = if list == MATERIAL_LIST { &[(12, 16), (24, 28)] } else { &[(12, 16)] };
            for &(pointer, count) in lists {
                if file.word(anim + count)? == 0 && file.places.remove(&(anim + pointer)).is_some() {
                    file.put(anim + pointer, 0);
                }
            }
            let (table, count) = (file.word(anim + 12)? as usize, file.word(anim + 16)? as usize);
            for place in 0..count {
                let element = file.word(table + 4 * place)? as usize;
                let kind = file.word(element + 4)?;
                if list == VISIBILITY_LIST {
                    file.put(element + 16, (place as u32) << 16);
                    continue;
                }
                let slots = match kind >> 16 {
                    0 => 1,
                    2 => 2,
                    other => return Err(format!("A material animation has an element of the unknown type {other}.")),
                };
                if kind == 0 {
                    file.put(element + 4, 0x15);
                }
                for slot in 0..slots {
                    let at = element + 12 + 4 * slot;
                    if file.places.get(&at) != Some(&POINTER) {
                        continue; // a constant value
                    }
                    let curve = file.word(at)? as usize;
                    let new = match curves.get(&curve) {
                        Some(&new) => new,
                        None => {
                            let new = unpacked_curve(&mut file, curve)?;
                            curves.insert(curve, new);
                            new
                        }
                    };
                    file.put(at, new as u32);
                }
            }
        }
    }
    file.content.resize(file.content.len().next_multiple_of(4), 0);
    Ok(file.write())
}
