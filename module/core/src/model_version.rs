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

//! Writes a model file (BCH) of X and Y in the form of Omega Ruby and Alpha Sapphire, and the opposite.
//!
//! The two forms hold the same structures. The differences are:
//!
//! - The header of the newer form has a second block of raw data.
//! - A material of the older form holds the three samplers of its pictures. A material of the newer form holds their place.
//! - The newer form relocates the base address of the buffers of the vertices.
//! - The list of commands of a picture of the newer form has 12 words: the older one has 8, with no level of detail.
//! - A curve of an animation of the older form gives a segment that holds its keys. A curve of the newer form holds them.

use std::collections::{BTreeMap, BTreeSet};

/// The form of the files of X and Y.
pub const XY: u8 = 0x07;
/// The form of the files of Omega Ruby and Alpha Sapphire.
pub const ORAS: u8 = 0x21;

const CONTENT: u32 = 0;
const STRINGS: u32 = 1;
const COMMANDS: u32 = 2;
/// The first target in the block of raw data.
const RAW: u32 = 4;
/// The last target in the block of raw data: the targets of the second block follow, in the same order.
const RAW_LAST: u32 = 8;
const RAW_EXT: u32 = 9;
const RAW_EXT_LAST: u32 = 13;
const BASE_ADDRESS: u32 = 14;
/// The target of the address of the data of a picture, in each form.
const OLD_PICTURE: u32 = 4;
const NEW_PICTURE: u32 = 5;
/// The dictionary of the pictures, among the ones at the start of the contents.
const PICTURE_DICTIONARY: usize = 3;

/// The dictionaries at the start of the contents: models, materials, shaders, textures, tables, lights, cameras, fogs, six
/// kinds of animations and the scenes.
const ROOT_DICTIONARIES: usize = 15;
/// The dictionaries of the animations of the bones, of the materials and of the shown meshes.
const ANIMATIONS: std::ops::Range<usize> = 8..11;
/// The dictionaries of the animations of the lights, of the cameras and of the fogs.
const OTHER_ANIMATIONS: std::ops::Range<usize> = 11..14;
/// The sizes of a curve. The older one has its segment at `SEGMENT`.
const OLD_CURVE: usize = 0x34;
const NEW_CURVE: usize = 0x24;
const SEGMENT: usize = 0x14;
const SAMPLERS: usize = 48;
const OLD_MATERIAL: usize = 0x58;
const NEW_MATERIAL: usize = 0x2c;
/// The register of the graphics chip that gives the base address of the buffers of the vertices.
const BUFFER_BASE: u32 = 0x200;
/// The value of this register in the models of X and Y: the address of the video memory, divided by 8.
const BASE_OF_BUFFERS: u32 = 0x0300_0000;

/// The places that hold an address: (block of the place, place in this block) to the block that the address is in.
type Pointers = BTreeMap<(u32, usize), u32>;

struct Parts {
    content: Vec<u8>,
    strings: Vec<u8>,
    commands: Vec<u8>,
    raw: Vec<u8>,
    raw_ext: Vec<u8>,
    pointers: Pointers,
    uninit_commands: u32,
}

/// Writes `data` in the form `version` (`XY` or `ORAS`). A file that has this form is given back with no change.
pub fn convert(data: &[u8], version: u8) -> Result<Vec<u8>, String> {
    if data.get(..4) != Some(b"BCH\0") || data.len() < 0x44 {
        return Err("This is not a model file.".into());
    }
    if version != XY && version != ORAS {
        return Err(format!("The form {version:#x} of the model files is not known."));
    }
    let old = data[4] < ORAS;
    if old == (version < ORAS) {
        return Ok(data.to_vec());
    }
    let mut parts = read(data, old)?;
    empty_dictionaries(&mut parts, version)?;
    materials(&mut parts, version)?;
    curves(&mut parts, version)?;
    // The blocks of raw data are joined before the pictures take their new target: the address of a picture of the second
    // block moves with it.
    if version == XY {
        fix_buffer_bases(&mut parts)?;
        join_raw(&mut parts)?;
    }
    pictures(&mut parts, version)?;
    if version == ORAS {
        add_buffer_bases(&mut parts)?;
    }
    Ok(write(&parts, version))
}

fn word(bytes: &[u8], at: usize) -> Result<u32, String> {
    bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).ok_or_else(|| format!("The model file stops at {at:#x}."))
}

fn set_word(bytes: &mut [u8], at: usize, value: u32) -> Result<(), String> {
    bytes.get_mut(at..at + 4).ok_or_else(|| format!("The model file stops at {at:#x}."))?.copy_from_slice(&value.to_le_bytes());
    Ok(())
}

fn read(data: &[u8], old: bool) -> Result<Parts, String> {
    // The header: the places of the blocks, then their lengths, in the same order.
    let names: &[usize] = if old { &[0, 1, 2, 3, 5] } else { &[0, 1, 2, 3, 4, 5] };
    let count = names.len();
    let mut places = [0usize; 6];
    let mut lengths = [0usize; 6];
    for (k, &block) in names.iter().enumerate() {
        places[block] = word(data, 8 + 4 * k)? as usize;
        lengths[block] = word(data, 8 + 4 * (count + k))? as usize;
    }
    let block = |number: usize| -> Result<Vec<u8>, String> {
        if lengths[number] == 0 {
            return Ok(Vec::new());
        }
        data.get(places[number]..places[number] + lengths[number]).map(<[u8]>::to_vec).ok_or_else(|| "A part of the model file is outside the file.".into())
    };
    let mut pointers = Pointers::new();
    for entry in 0..lengths[5] / 4 {
        let value = word(data, places[5] + 4 * entry)?;
        let (place, target, source) = ((value & 0x01ff_ffff) as usize, (value >> 25) & 0xf, value >> 29);
        let place = if target == STRINGS { place } else { place * 4 };
        pointers.insert((source, place), target);
    }
    Ok(Parts {
        content: block(0)?,
        strings: block(1)?,
        commands: block(2)?,
        raw: block(3)?,
        raw_ext: block(4)?,
        pointers,
        uninit_commands: word(data, 8 + 4 * (2 * count + 1))?,
    })
}

/// Sets the address at `place` of the contents, with the block that it is in.
fn point(parts: &mut Parts, place: usize, target: u32, value: usize) -> Result<(), String> {
    parts.pointers.insert((CONTENT, place), target);
    set_word(&mut parts.content, place, value as u32)
}

/// An empty dictionary of the older form gives the place of its values, an empty one of the newer form does not.
fn empty_dictionaries(parts: &mut Parts, version: u8) -> Result<(), String> {
    for k in 0..ROOT_DICTIONARIES {
        let at = 12 * k;
        if word(&parts.content, at + 4)? != 0 {
            if OTHER_ANIMATIONS.contains(&k) {
                return Err("The model file animates a light, a camera or a fog: this conversion is not available.".into());
            }
            continue;
        }
        if version == ORAS {
            parts.pointers.remove(&(CONTENT, at));
            set_word(&mut parts.content, at, 0)?;
        } else if parts.pointers.contains_key(&(CONTENT, at + 8)) {
            let tree = word(&parts.content, at + 8)? as usize;
            point(parts, at, CONTENT, tree + 12)?;
        }
    }
    Ok(())
}

/// Writes the materials of each model again, at the end of the contents, with the size of the form `version`.
fn materials(parts: &mut Parts, version: u8) -> Result<(), String> {
    let (from, to) = if version == ORAS { (OLD_MATERIAL, NEW_MATERIAL) } else { (NEW_MATERIAL, OLD_MATERIAL) };
    let (models, count) = (word(&parts.content, 0)? as usize, word(&parts.content, 4)? as usize);
    for m in 0..count {
        let model = word(&parts.content, models + 4 * m)? as usize;
        let (old_start, materials) = (word(&parts.content, model + 0x34)? as usize, word(&parts.content, model + 0x38)? as usize);
        if materials == 0 {
            continue;
        }
        if old_start + from * materials > parts.content.len() {
            return Err("The materials are outside the model file.".into());
        }
        while parts.content.len() % 16 != 0 {
            parts.content.push(0);
        }
        let new_start = parts.content.len();
        parts.content.resize(new_start + to * materials, 0);
        // The places of the fields of one material: the same ones, then the samplers or their place, then the names.
        let moved = |offset: usize| -> Option<usize> {
            match version {
                ORAS if offset < 0x18 => Some(offset),
                ORAS if offset < 0x18 + SAMPLERS => None,
                ORAS => Some(offset - SAMPLERS + 4),
                _ if offset < 0x18 => Some(offset),
                _ if offset < 0x1c => None,
                _ => Some(offset - 4 + SAMPLERS),
            }
        };
        let samplers_after = old_start + from * materials;
        for i in 0..materials {
            let (old, new) = (old_start + from * i, new_start + to * i);
            for offset in (0..from).step_by(4) {
                let Some(place) = moved(offset) else { continue };
                let value = word(&parts.content, old + offset)?;
                set_word(&mut parts.content, new + place, value)?;
            }
            let fields: Vec<(usize, u32)> = parts.pointers.range((CONTENT, old)..(CONTENT, old + from)).map(|(&(_, at), &target)| (at - old, target)).collect();
            for (offset, target) in fields {
                parts.pointers.remove(&(CONTENT, old + offset));
                if let Some(place) = moved(offset) {
                    parts.pointers.insert((CONTENT, new + place), target);
                }
            }
            if version == ORAS {
                // The samplers stay where they are, in the material that is not used any more.
                point(parts, new + 0x18, CONTENT, old + 0x18)?;
            } else {
                let samplers = word(&parts.content, old + 0x18)? as usize;
                let bytes = parts.content.get(samplers..samplers + SAMPLERS).ok_or("The samplers are outside the model file.")?.to_vec();
                parts.content[new + 0x18..new + 0x18 + SAMPLERS].copy_from_slice(&bytes);
            }
        }
        // Each address of one of the old materials gives the new one.
        let places: Vec<(u32, usize)> = parts.pointers.iter().filter(|(_, &target)| target == CONTENT).map(|(&place, _)| place).collect();
        for (source, place) in places {
            let bytes = if source == CONTENT { &mut parts.content } else { &mut parts.commands };
            let value = word(bytes, place)? as usize;
            let is_sampler = version == ORAS && value >= old_start + 0x18 && value < samplers_after && (value - old_start) % from == 0x18;
            if value >= old_start && value < samplers_after && (value - old_start) % from == 0 && !is_sampler {
                let index = (value - old_start) / from;
                set_word(bytes, place, (new_start + to * index) as u32)?;
            }
        }
    }
    Ok(())
}

/// The places of the addresses of the curves in the elements of the animations.
fn curve_places(parts: &Parts) -> Result<Vec<usize>, String> {
    let content = &parts.content;
    let mut places = Vec::new();
    for table in ANIMATIONS {
        let (list, count) = (word(content, 12 * table)? as usize, word(content, 12 * table + 4)? as usize);
        for k in 0..count {
            let animation = word(content, list + 4 * k)? as usize;
            let (elements, length) = (word(content, animation + 0x0c)? as usize, word(content, animation + 0x10)? as usize);
            for e in 0..length {
                let element = word(content, elements + 4 * e)? as usize;
                // The kind of the values says how many numbers can be curves.
                let numbers = match word(content, element + 4)? >> 16 {
                    0 | 6 => 1,
                    2 => 2,
                    3 => 3,
                    4 => 9,
                    5 => 4,
                    _ => 0,
                };
                // A number that is constant holds its value, not an address.
                places.extend((0..numbers).map(|n| element + 0x0c + 4 * n).filter(|&at| parts.pointers.contains_key(&(CONTENT, at))));
            }
        }
    }
    Ok(places)
}

/// Writes each curve of the animations in the form `version`.
fn curves(parts: &mut Parts, version: u8) -> Result<(), String> {
    let mut done: BTreeMap<usize, usize> = BTreeMap::new();
    for place in curve_places(parts)? {
        let curve = word(&parts.content, place)? as usize;
        let new = match done.get(&curve) {
            Some(&new) => new,
            None => {
                let new = if version == ORAS { newer_curve(parts, curve)? } else { older_curve(parts, curve)? };
                done.insert(curve, new);
                new
            }
        };
        point(parts, place, CONTENT, new)?;
    }
    Ok(())
}

/// Writes a curve of the older form in the newer one, at the same place: the newer one is shorter.
fn newer_curve(parts: &mut Parts, curve: usize) -> Result<usize, String> {
    if word(&parts.content, curve + 0x10)? != 1 || word(&parts.content, curve + 0x0c)? as usize != curve + SEGMENT {
        return Err("A curve of the model file has more than one segment.".into());
    }
    let segment = curve + SEGMENT;
    // The way, the form and the number of the keys, then the scale, the start, the scale of the frames and the inverse of
    // the length.
    let mut fields = [0u32; 5];
    for (field, offset) in fields.iter_mut().zip([0x08, 0x10, 0x14, 0x18, 0x0c]) {
        *field = word(&parts.content, segment + offset)?;
    }
    let keys = word(&parts.content, segment + 0x1c)? as usize;
    parts.pointers.remove(&(CONTENT, curve + 0x0c));
    parts.pointers.remove(&(CONTENT, segment + 0x1c));
    for (k, field) in fields.iter().enumerate() {
        set_word(&mut parts.content, curve + 0x0c + 4 * k, *field)?;
    }
    point(parts, curve + 0x20, CONTENT, keys)?;
    Ok(curve)
}

/// Writes a curve of the newer form in the older one, at the end of the contents: the older one is longer.
fn older_curve(parts: &mut Parts, curve: usize) -> Result<usize, String> {
    if curve + NEW_CURVE > parts.content.len() {
        return Err("A curve is outside the model file.".into());
    }
    let mut fields = [0u32; 8];
    for (k, field) in fields.iter_mut().enumerate() {
        *field = word(&parts.content, curve + 4 * k)?;
    }
    let [start, end, repeat, head, scale, offset, frame_scale, inverse] = fields;
    let keys = word(&parts.content, curve + 0x20)? as usize;
    parts.content.resize(parts.content.len().next_multiple_of(4), 0);
    let new = parts.content.len();
    parts.content.resize(new + OLD_CURVE, 0);
    for (k, value) in [start, end, repeat, 0, 1, start, end, head, inverse, scale, offset, frame_scale].into_iter().enumerate() {
        set_word(&mut parts.content, new + 4 * k, value)?;
    }
    point(parts, new + 0x0c, CONTENT, new + SEGMENT)?;
    point(parts, new + SEGMENT + 0x1c, CONTENT, keys)?;
    Ok(new)
}

/// Writes the lists of commands of the pictures in the form `version`, at the end of the commands.
///
/// A list is a row of pairs (a value, then its register). The newer form has one more pair after the first one, for the level
/// of detail. A list of a flat picture also has a pair of zeros before its last pair (a list of a cube has it in both forms).
fn pictures(parts: &mut Parts, version: u8) -> Result<(), String> {
    const FLAT_OLD: usize = 8;
    const FLAT_NEW: usize = 12;
    let at = 12 * PICTURE_DICTIONARY;
    let (table, count) = (word(&parts.content, at)? as usize, word(&parts.content, at + 4)? as usize);
    let target = if version == ORAS { NEW_PICTURE } else { OLD_PICTURE };
    let mut done: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
    for i in 0..count {
        let picture = word(&parts.content, table + 4 * i)? as usize;
        // One list for each unit of the graphics chip that can read the picture. A cube has the first one only.
        for unit in 0..3 {
            let place = picture + 8 * unit;
            let size = word(&parts.content, place + 4)? as usize;
            if size == 0 {
                continue;
            }
            let old = word(&parts.content, place)? as usize;
            let (new, words) = match done.get(&old) {
                Some(&new) => new,
                None => {
                    let mut list: Vec<(u32, Option<usize>)> = (0..size).map(|k| Ok((word(&parts.commands, old + 4 * k)?, Some(k)))).collect::<Result<_, String>>()?;
                    if version == ORAS {
                        // The register of the level of detail of the unit: 2 after the one of the size of the picture.
                        let detail = 0x0004_0000 | ((list.get(1).ok_or("A list of a picture is empty.")?.0 & 0xffff) + 2);
                        list.splice(2..2, [(0, None), (detail, None)]);
                        if size == FLAT_OLD {
                            list.splice(list.len() - 2..list.len() - 2, [(0, None), (0, None)]);
                        }
                    } else {
                        if list.len() < 4 || list[3].0 & 0xffff_0000 != 0x0004_0000 {
                            return Err("A picture of the model file has a list of commands that is not known.".into());
                        }
                        list.drain(2..4);
                        if size == FLAT_NEW {
                            list.drain(list.len() - 4..list.len() - 2);
                        }
                    }
                    parts.commands.resize(parts.commands.len().next_multiple_of(16), 0);
                    let new = parts.commands.len();
                    for (k, &(value, from)) in list.iter().enumerate() {
                        parts.commands.extend_from_slice(&value.to_le_bytes());
                        // The addresses of the data go with their words.
                        if let Some(from) = from {
                            if parts.pointers.remove(&(COMMANDS, old + 4 * from)).is_some() {
                                parts.pointers.insert((COMMANDS, new + 4 * k), target);
                            }
                        }
                    }
                    done.insert(old, (new, list.len()));
                    (new, list.len())
                }
            };
            set_word(&mut parts.content, place, new as u32)?;
            set_word(&mut parts.content, place + 4, words as u32)?;
        }
    }
    Ok(())
}

/// The older form does not relocate the base address of the buffers: the file itself gives it. A file of the newer form
/// has 0 there, and the graphics chip then reads the vertices at a wrong address: the model does not show.
fn fix_buffer_bases(parts: &mut Parts) -> Result<(), String> {
    let bases: Vec<(u32, usize)> = parts.pointers.iter().filter(|(_, &target)| target == BASE_ADDRESS).map(|(&place, _)| place).collect();
    for (source, place) in bases {
        let bytes = if source == CONTENT { &mut parts.content } else { &mut parts.commands };
        set_word(bytes, place, BASE_OF_BUFFERS)?;
        parts.pointers.remove(&(source, place));
    }
    Ok(())
}

/// The words of the commands that write the base address of the buffers: the newer form relocates them.
fn add_buffer_bases(parts: &mut Parts) -> Result<(), String> {
    let buffers: Vec<usize> = parts.pointers.iter().filter(|(&(source, _), &target)| source == COMMANDS && (RAW..=RAW_LAST).contains(&target)).map(|(&(_, at), _)| at).collect();
    let mut bases = BTreeSet::new();
    for place in buffers {
        // Each command is a value, then a header with the register and the number of other values. The base is the first
        // value of the command of the register, before the addresses of the buffers.
        let mut back = place;
        while back >= 4 {
            back -= 4;
            let header = word(&parts.commands, back)?;
            if header & 0xffff == BUFFER_BASE && header >> 31 == 1 && (header >> 16) & 0xf == 0xf {
                bases.insert(back - 4);
                break;
            }
            if place - back > 0x100 {
                break;
            }
        }
    }
    for base in bases {
        parts.pointers.insert((COMMANDS, base), BASE_ADDRESS);
    }
    Ok(())
}

/// Puts the second block of raw data after the first one: the older form has only one.
fn join_raw(parts: &mut Parts) -> Result<(), String> {
    let second = if parts.raw_ext.is_empty() {
        parts.raw.len()
    } else {
        parts.raw.resize(parts.raw.len().next_multiple_of(0x80), 0);
        parts.raw.len()
    };
    let places: Vec<(u32, usize, u32)> = parts.pointers.iter().filter(|(_, target)| (RAW_EXT..=RAW_EXT_LAST).contains(target)).map(|(&(source, at), &target)| (source, at, target)).collect();
    for (source, place, target) in places {
        let bytes = if source == CONTENT { &mut parts.content } else { &mut parts.commands };
        let value = word(bytes, place)?;
        set_word(bytes, place, value + second as u32)?;
        parts.pointers.insert((source, place), target - RAW_EXT + RAW);
    }
    let ext = std::mem::take(&mut parts.raw_ext);
    parts.raw.extend_from_slice(&ext);
    Ok(())
}

fn write(parts: &Parts, version: u8) -> Vec<u8> {
    let old = version < ORAS;
    let header = if old { 0x38 } else { 0x44 };
    let content = header;
    let strings = content + parts.content.len();
    let commands = (strings + parts.strings.len()).next_multiple_of(0x10);
    let raw = (commands + parts.commands.len()).next_multiple_of(0x80);
    let raw_ext = (raw + parts.raw.len()).next_multiple_of(if old { 1 } else { 0x80 });
    let relocation = raw_ext + parts.raw_ext.len();

    let mut table = Vec::with_capacity(4 * parts.pointers.len());
    for (&(source, place), &target) in &parts.pointers {
        let place = if target == STRINGS { place } else { place / 4 };
        table.extend_from_slice(&(place as u32 | target << 25 | source << 29).to_le_bytes());
    }
    // The addresses in the raw data: the engine keeps a word for each one.
    let buffers = parts.pointers.values().filter(|target| (RAW..=RAW_EXT_LAST).contains(target)).count();

    let mut out = b"BCH\0".to_vec();
    out.extend_from_slice(&[version, version]);
    out.extend_from_slice(&if old { 0x970d_u16 } else { 0xa66f_u16 }.to_le_bytes());
    let mut push = |value: usize| out.extend_from_slice(&(value as u32).to_le_bytes());
    for place in [content, strings, commands, raw] {
        push(place);
    }
    if !old {
        push(raw_ext);
    }
    push(relocation);
    for length in [parts.content.len(), parts.strings.len(), parts.commands.len(), parts.raw.len()] {
        push(length);
    }
    if !old {
        push(parts.raw_ext.len());
    }
    push(table.len());
    push(if old { 0 } else { 4 * buffers });
    push(parts.uninit_commands as usize);
    if !old {
        // The flags (1: written by the newer tool), then the number of buffers.
        push(1 | buffers << 16);
    }
    out.extend_from_slice(&parts.content);
    out.extend_from_slice(&parts.strings);
    out.resize(commands, 0);
    out.extend_from_slice(&parts.commands);
    out.resize(raw, 0);
    out.extend_from_slice(&parts.raw);
    out.resize(raw_ext, 0);
    out.extend_from_slice(&parts.raw_ext);
    out.extend_from_slice(&table);
    out.resize(out.len().next_multiple_of(0x80), 0);
    out
}

#[cfg(test)]
mod test {
    use super::*;

    fn models(data: &[u8], found: &mut Vec<Vec<u8>>) {
        if data.starts_with(b"BCH\0") {
            found.push(data.to_vec());
        } else if data.first() == Some(&0x11) {
            if let Ok(plain) = crate::lz::decompress(data) {
                models(&plain, found);
            }
        } else if data.len() > 4 && data[..2].iter().all(u8::is_ascii_uppercase) {
            if let Ok(bundle) = crate::Bundle::parse(data.to_vec()) {
                for i in 0.. {
                    let Some(part) = bundle.resource(i) else { break };
                    models(part, found);
                }
            }
        }
    }

    /// The pictures and the meshes of a model file, to compare two forms.
    fn content(data: &[u8]) -> (usize, usize, usize) {
        let pictures = crate::model::parse_textures(data).map_or(0, |t| t.iter().map(|t| t.rgba.iter().map(|&b| b as usize).sum::<usize>()).sum());
        match crate::model::parse_model(data) {
            Ok(model) => (model.meshes.len(), model.meshes.iter().map(|m| m.vertices.len()).sum(), pictures),
            Err(_) => (0, 0, pictures),
        }
    }

    /// The animations of a model file: the ones of the materials and of the meshes, then the ones of the bones.
    fn animations(data: &[u8]) -> (String, String) {
        let mut look = crate::animation::Look::default();
        let materials = format!("{:?}", look.add(data).map(|()| look));
        let bones = format!("{:?}", crate::skeletal::read(data));
        (materials, bones)
    }

    /// With a dump (`GEN6_DUMP`) and the archives to read (`GEN6_DUMP_ARCHIVES`, numbers with commas): each model goes to
    /// the other form and back, with the same meshes and pictures.
    #[test]
    fn the_models_of_the_dump_go_to_the_other_form_and_back() {
        let (Ok(root), Ok(archives)) = (std::env::var("GEN6_DUMP"), std::env::var("GEN6_DUMP_ARCHIVES")) else { return };
        let dump = crate::Dump::open(&root).unwrap();
        let (mut total, mut animated, mut wrong) = (0, 0, Vec::new());
        for number in archives.split(',').map(|n| n.parse::<usize>().unwrap()) {
            let garc = crate::Garc::open(&dump.archive(number)).unwrap();
            for file in (0..).step_by(7) {
                let Some(bytes) = garc.first_file(file) else { break };
                let mut found = Vec::new();
                models(bytes, &mut found);
                for (i, model) in found.iter().enumerate() {
                    let (here, there) = if model[4] < ORAS { (XY, ORAS) } else { (ORAS, XY) };
                    let converted = match convert(model, there) {
                        Ok(converted) => converted,
                        Err(error) => {
                            wrong.push(format!("{number}/{file}/{i}: {error}"));
                            continue;
                        }
                    };
                    total += 1;
                    let back = convert(&converted, here).unwrap();
                    let wanted = content(model);
                    let moves = animations(model);
                    if moves.0.len() > 100 || moves.1.len() > 100 {
                        animated += 1;
                    }
                    if animations(&converted) != moves || animations(&back) != moves {
                        wrong.push(format!("{number}/{file}/{i}: the animations change"));
                    }
                    if content(&converted) != wanted || content(&back) != wanted {
                        wrong.push(format!("{number}/{file}/{i}: {wanted:?} {:?} {:?}", content(&converted), content(&back)));
                    }
                }
            }
        }
        println!("{total} models converted, {animated} with animations, {} wrong", wrong.len());
        assert!(wrong.is_empty() && total > 0, "{:?}", &wrong[..wrong.len().min(20)]);
    }

    /// With a dump of Alpha Sapphire (`GEN6_DUMP_ORAS`): the flames of Charizard are in the second block of raw data. The
    /// older form has one block, and the pictures stay the same.
    #[test]
    fn a_picture_of_the_second_block_stays() {
        let Ok(root) = std::env::var("GEN6_DUMP_ORAS") else { return };
        let path = std::path::Path::new(&root).join("a/0/0/8");
        let garc = crate::Garc::open(&path).unwrap();
        let list = garc.first_file(0).unwrap();
        // Three files of the two models of all the Pokémon come after the list, then 8 files for each model.
        let first = usize::from(u16::from_le_bytes([list[20], list[21]])) * 8 + 3;
        let bytes = crate::lz::decompress(garc.first_file(first + 2).unwrap()).unwrap();
        let part = crate::Bundle::parse(bytes).unwrap().resource(0).unwrap().to_vec();
        let pictures = |data: &[u8]| crate::model::parse_textures(data).unwrap().into_iter().map(|t| (t.name, t.rgba)).collect::<Vec<_>>();
        let wanted = pictures(&part);
        assert!(wanted.iter().any(|(name, _)| name.ends_with("FireCoreA1")));
        let older = convert(&part, XY).unwrap();
        assert!(pictures(&older) == wanted, "the pictures change in the older form");
        assert!(pictures(&convert(&older, ORAS).unwrap()) == wanted, "the pictures change back");
    }

    #[test]
    fn the_older_form_has_the_base_of_the_buffers_in_the_file() {
        let mut parts = Parts { content: Vec::new(), strings: Vec::new(), commands: vec![0; 8], raw: Vec::new(), raw_ext: Vec::new(), pointers: Pointers::from([((COMMANDS, 4), BASE_ADDRESS)]), uninit_commands: 0 };
        fix_buffer_bases(&mut parts).unwrap();
        assert_eq!(word(&parts.commands, 4).unwrap(), 0x0300_0000);
        assert!(parts.pointers.is_empty());
    }

    #[test]
    fn a_file_that_is_not_a_model_is_refused() {
        assert!(convert(b"nope", XY).is_err());
    }
}
