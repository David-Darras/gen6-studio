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

//! The material and visibility animations of a motion of Ultra Sun and Ultra Moon, written as animations of Omega Ruby and Alpha
//! Sapphire.
//!
//! A motion of the source holds, beside the bones, the move of each picture of each material (this is how the eyes and the mouth
//! change) and the frames where each mesh is shown. The game keeps them in two files beside the motion.

use crate::bch::{build, main_header, write_dict, Section, Strings};
use std::collections::HashMap;

/// The sections of a motion file.
const HEADER_SECTION: u32 = 0;
const MATERIAL_SECTION: u32 = 3;
const VISIBILITY_SECTION: u32 = 6;
/// The places of the lists of animations of a file of the game.
const MATERIAL_LIST: usize = 9;
const VISIBILITY_LIST: usize = 10;
/// The kinds of animations.
const MATERIAL_ANIMATION: u32 = 1;
const VISIBILITY_ANIMATION: u32 = 2;
/// The targets of the scale and of the translation of the first picture; the next picture is 3 further.
const SCALE_TARGET: u32 = 0x13;
const TRANSLATION_TARGET: u32 = 0x15;
const PICTURE_STEP: u32 = 3;
/// The value of two numbers.
const PAIR: u32 = 2 << 16;
/// The flags of a pair that has no third and fourth number, and the flags of its constant numbers.
const NO_MORE_NUMBERS: u32 = 0xC00;
/// The target of the visibility of a mesh node, with its kind of value (a bit for each frame).
const MESH_VISIBILITY: u32 = 47 | 8 << 16;

/// The frames of the list of expressions of an eye or of a mouth.
const EXPRESSION_FRAMES: usize = 80;

/// A move of a picture: the value of each frame for the two numbers of its scale and of its translation. `None` when the number
/// keeps the value of the material.
pub struct PictureTrack {
    pub material: String,
    pub unit: u32,
    pub scale: [Option<Vec<f32>>; 2],
    pub translation: [Option<Vec<f32>>; 2],
}

/// The animations of a motion file.
pub struct Extras {
    pub frames: usize,
    pub looping: bool,
    pub pictures: Vec<PictureTrack>,
    /// The mesh nodes and, for each frame, whether they are shown.
    pub meshes: Vec<(String, Vec<bool>)>,
}

fn bytes(data: &[u8], at: usize, length: usize) -> Result<&[u8], String> {
    at.checked_add(length).and_then(|end| data.get(at..end)).ok_or_else(|| "A motion file of Ultra Sun and Ultra Moon is cut.".to_string())
}

fn word(data: &[u8], at: usize) -> Result<u32, String> {
    bytes(data, at, 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// A list of names with their lengths: returns the names and the place after the list, whose length is given.
fn names(data: &[u8], at: usize, count: usize, length: usize) -> Result<(Vec<String>, usize), String> {
    let mut next = at;
    let mut out = Vec::new();
    for _ in 0..count {
        let size = usize::from(bytes(data, next, 1)?[0]);
        out.push(String::from_utf8_lossy(bytes(data, next + 1, size)?).trim_end_matches('\0').to_string());
        next += 1 + size;
    }
    Ok((out, at + length))
}

/// Reads the material and visibility animations of a motion file. `rest` gives the scale and translation that each picture of each
/// material has at rest.
pub fn read(motion: &[u8], rest: &HashMap<(String, u32), [f32; 4]>) -> Result<Extras, String> {
    let mut sections = HashMap::new();
    for k in 0..word(motion, 4)? as usize {
        sections.insert(word(motion, 8 + 12 * k)?, word(motion, 16 + 12 * k)? as usize);
    }
    let head = *sections.get(&HEADER_SECTION).ok_or("A motion file has no header.")?;
    let frames = (word(motion, head)? as usize).min(usize::from(u16::MAX));
    let looping = bytes(motion, head + 4, 1)?[0] & 1 != 0;
    let mut pictures = Vec::new();
    if let Some(&start) = sections.get(&MATERIAL_SECTION) {
        let (count, length) = (word(motion, start)? as usize, word(motion, start + 4)? as usize);
        if count > 256 {
            return Err("A motion file has too many materials.".into());
        }
        let units = (0..count).map(|i| word(motion, start + 8 + 4 * i)).collect::<Result<Vec<_>, _>>()?;
        let (materials, mut at) = names(motion, start + 8 + 4 * count, count, length)?;
        for (material, &units) in materials.iter().zip(&units) {
            for _ in 0..units.min(8) {
                let (unit, flags, size) = (word(motion, at)?, word(motion, at + 4)?, word(motion, at + 8)? as usize);
                let mut inside = at + 12;
                at = inside + size;
                let rest = rest.get(&(material.clone(), unit)).copied().unwrap_or([1.0, 1.0, 0.0, 0.0]);
                // The scale, the rotation and the translation: five curves, coded as the curves of the bones.
                let mut curves = Vec::with_capacity(5);
                for k in 0..5 {
                    curves.push(crate::gen7::curve(motion, &mut inside, (flags >> (3 * k) & 7) as usize, frames)?);
                }
                let column = |k: usize, rest: f32| -> Option<Vec<f32>> {
                    if matches!(curves[k], crate::gen7::Source::Rest) {
                        return None;
                    }
                    let values: Vec<f32> = (0..=frames).map(|f| curves[k].at(f).map_or(rest, |v| v as f32)).collect();
                    values.iter().any(|&v| (v - rest).abs() > 1e-5).then_some(values)
                };
                let track = PictureTrack { material: material.clone(), unit, scale: [column(0, rest[0]), column(1, rest[1])], translation: [column(3, rest[2]), column(4, rest[3])] };
                if track.scale.iter().chain(&track.translation).any(Option::is_some) {
                    pictures.push(track);
                }
            }
        }
    }
    let mut meshes = Vec::new();
    if let Some(&start) = sections.get(&VISIBILITY_SECTION) {
        let (count, length) = (word(motion, start)? as usize, word(motion, start + 4)? as usize);
        let (own, mut at) = names(motion, start + 8, count.min(1024), length)?;
        let each = (frames + 1).div_ceil(8);
        for mesh in own {
            let bits = bytes(motion, at, each)?;
            meshes.push((mesh, (0..=frames).map(|f| bits[f / 8] >> (f % 8) & 1 == 1).collect()));
            at += each;
        }
    }
    Ok(Extras { frames, looping, pictures, meshes })
}

/// The list of one animation: writes its dictionary and its place, and returns the place of the pointer to the animation.
fn list(sec: &mut Section, strs: &mut Strings, place: usize, name: &str) -> usize {
    let dictionary = write_dict(sec, strs, &[name]);
    let at = sec.tell();
    sec.u32(0);
    sec.patch_ptr(12 * place, 0, at as u32);
    sec.patch(12 * place + 4, 1);
    sec.patch_ptr(12 * place + 8, 0, dictionary as u32);
    at
}

/// The keys of a curve that holds each value until the frame before the next change: the frame and the value.
fn keys(values: &[f32]) -> Vec<(usize, f32)> {
    let last = values.len() - 1;
    (0..=last).filter(|&f| f == 0 || f == last || values[f] != values[f - 1] || values[f] != values[f + 1]).map(|f| (f, values[f])).collect()
}

/// The material animation file of a motion. A file without any track is a valid animation that moves nothing.
pub fn material_animation(name: &str, extras: &Extras, rest: &HashMap<(String, u32), [f32; 4]>) -> Vec<u8> {
    let (mut sec, mut strs) = (Section::new(), Strings::new());
    main_header(&mut sec, &[MATERIAL_LIST]);
    let pointer = list(&mut sec, &mut strs, MATERIAL_LIST, name);
    // The elements: a material, a target, and the two numbers.
    let mut elements: Vec<(&str, u32, [Option<&Vec<f32>>; 2], [f32; 2])> = Vec::new();
    for track in &extras.pictures {
        let rest = rest.get(&(track.material.clone(), track.unit)).copied().unwrap_or([1.0, 1.0, 0.0, 0.0]);
        for (target, numbers, own) in [(SCALE_TARGET, &track.scale, [rest[0], rest[1]]), (TRANSLATION_TARGET, &track.translation, [rest[2], rest[3]])] {
            if numbers.iter().any(Option::is_some) {
                elements.push((&track.material, target + PICTURE_STEP * track.unit, [numbers[0].as_ref(), numbers[1].as_ref()], own));
            }
        }
    }
    let moves = |values: &Vec<f32>| values.iter().any(|&v| v != values[0]);
    let curves: usize = elements.iter().map(|e| e.2.iter().filter(|v| v.is_some_and(moves)).count()).sum();
    let animation = sec.tell();
    sec.patch_ptr(pointer, 0, animation as u32);
    sec.ptr(1, strs.get(name));
    let loops = if extras.looping { 3 } else { 0 };
    sec.u32((curves as u32) << 16 | MATERIAL_ANIMATION << 8 | loops);
    sec.u32((extras.frames as f32).to_bits());
    for _ in 0..5 {
        sec.u32(0);
    }
    let table = sec.tell();
    for _ in &elements {
        sec.u32(0);
    }
    sec.patch_ptr(animation + 12, 0, table as u32);
    sec.patch(animation + 16, elements.len() as u32);
    sec.patch_ptr(animation + 24, 0, table as u32);
    let mut written = 0u32;
    for (i, (material, target, numbers, own)) in elements.iter().enumerate() {
        let element = sec.tell();
        sec.patch_ptr(table + 4 * i, 0, element as u32);
        sec.ptr(1, strs.get(material));
        sec.u32(PAIR | target);
        let mut flags = NO_MORE_NUMBERS;
        for (k, values) in numbers.iter().enumerate() {
            if !values.is_some_and(moves) {
                flags |= 1 << k;
            }
        }
        sec.u32(flags);
        let slots = sec.tell();
        for k in 0..2 {
            let constant = numbers[k].map_or(own[k], |v| v[0]);
            sec.u32(constant.to_bits());
        }
        for (k, values) in numbers.iter().enumerate() {
            let Some(values) = values.filter(|v| moves(v)) else { continue };
            let curve = sec.tell();
            sec.patch_ptr(slots + 4 * k, 0, curve as u32);
            let keys = keys(values);
            sec.u32(0);
            sec.u32((extras.frames as f32).to_bits());
            sec.u32(written << 16);
            written += 1;
            // Curves of keys of four numbers: the frame, the value and two slopes.
            sec.u32(2 | (keys.len() as u32) << 16);
            for value in [1.0f32, 0.0, 1.0, 1.0 / extras.frames.max(1) as f32] {
                sec.u32(value.to_bits());
            }
            let data = sec.tell() + 4;
            sec.ptr(0, data as u32);
            for (j, &(frame, value)) in keys.iter().enumerate() {
                // Flat on each side of a change, and straight down to the next value in one frame.
                let step = |a: usize, b: usize| (keys[b].1 - keys[a].1) / (keys[b].0 - keys[a].0) as f32;
                let left = if j > 0 && keys[j].0 - keys[j - 1].0 == 1 { step(j - 1, j) } else { 0.0 };
                let right = if j + 1 < keys.len() && keys[j + 1].0 - keys[j].0 == 1 { step(j, j + 1) } else { 0.0 };
                for number in [frame as f32, value, left, right] {
                    sec.u32(number.to_bits());
                }
            }
        }
    }
    build(&mut sec, &strs, &Section::new(), &Section::new())
}

/// The visibility animation file of a motion.
pub fn visibility_animation(name: &str, extras: &Extras) -> Vec<u8> {
    let (mut sec, mut strs) = (Section::new(), Strings::new());
    main_header(&mut sec, &[VISIBILITY_LIST]);
    let pointer = list(&mut sec, &mut strs, VISIBILITY_LIST, name);
    let animation = sec.tell();
    sec.patch_ptr(pointer, 0, animation as u32);
    sec.ptr(1, strs.get(name));
    let loops = if extras.looping { 3 } else { 2 };
    sec.u32(VISIBILITY_ANIMATION << 8 | loops);
    sec.u32((extras.frames as f32).to_bits());
    sec.u32(0);
    sec.u32(extras.meshes.len() as u32);
    sec.u32(0);
    let table = sec.tell();
    for _ in &extras.meshes {
        sec.u32(0);
    }
    sec.patch_ptr(animation + 12, 0, table as u32);
    let mut bit_places = Vec::new();
    for (i, (mesh, bits)) in extras.meshes.iter().enumerate() {
        let element = sec.tell();
        sec.patch_ptr(table + 4 * i, 0, element as u32);
        sec.ptr(1, strs.get(mesh));
        sec.u32(MESH_VISIBILITY);
        let constant = bits.iter().all(|&b| b == bits[0]);
        sec.u32(0);
        sec.u32((if constant { 0.0 } else { extras.frames as f32 }).to_bits());
        sec.u32(0xFFFF_0000);
        sec.u32(0);
        sec.u32(if constant { 1 } else { bits.len() as u32 });
        bit_places.push((element + 20, if constant { &bits[..1] } else { &bits[..] }));
    }
    for (place, bits) in bit_places {
        sec.align(4);
        let at = sec.tell();
        sec.patch_ptr(place, 0, at as u32);
        for chunk in bits.chunks(32) {
            sec.u32(chunk.iter().enumerate().fold(0, |word, (i, &b)| word | u32::from(b) << i));
        }
    }
    build(&mut sec, &strs, &Section::new(), &Section::new())
}

/// The expressions of an eye or of a mouth: the 8 pictures of its sheet, in 2 columns of 4, each held for 10 frames. The game
/// picks an expression by its frame. `units` are the pictures of the material that move.
pub fn expressions(name: &str, material: &str, units: &[u32], rest: &HashMap<(String, u32), [f32; 4]>) -> Vec<u8> {
    let pictures = units
        .iter()
        .map(|&unit| {
            let rest = rest.get(&(material.to_string(), unit)).copied().unwrap_or([1.0, 1.0, 0.0, 0.0]);
            let column: Vec<f32> = (0..=EXPRESSION_FRAMES).map(|f| rest[2] - 0.5 * ((f / 10).min(7) / 4) as f32).collect();
            let row: Vec<f32> = (0..=EXPRESSION_FRAMES).map(|f| rest[3] + 0.25 * ((f / 10).min(7) % 4) as f32).collect();
            PictureTrack { material: material.to_string(), unit, scale: [None, None], translation: [Some(column), Some(row)] }
        })
        .collect();
    material_animation(name, &Extras { frames: EXPRESSION_FRAMES, looping: false, pictures, meshes: Vec::new() }, rest)
}

