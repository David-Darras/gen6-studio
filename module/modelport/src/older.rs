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

//! A model of Omega Ruby and Alpha Sapphire, written again in the form of X and Y.
//!
//! The vertices, the indices, the drawing commands and the pixels are the same for the two pairs of games: only the files around
//! them differ. A material of X and Y needs a program that its file carries, so each material comes from a template of X or Y
//! and then takes the values of the source (colors, mix steps, blending, depth, culling, texture places). The motions of the
//! skeleton and the settings have the same format in the four games, and the animations of the materials and of the meshes are
//! written again (see `crate::older_motion`).

use crate::convert::Templates;
use crate::geometry::Face;
use crate::older_motion;
use crate::model::{write_model_file_with, Layout, MaterialSpec, MeshSpec, ModelSpec, Unit, PROGRAM_NAME, SET_NAMES};
use crate::skeleton::Joint;
use crate::template::Template;
use crate::texture::Texture;
use std::collections::{BTreeMap, HashMap};

/// The places of the values of a material that the source gives to the material of the template: the colors of the light, the
/// constant colors and the color that each mix step takes. The three texture units are before them, 0x18 bytes each.
const VALUES: &[std::ops::Range<usize>] = &[0x54..0x84, 0xA4..0xC4];
/// Three colors that the newer files leave opaque black where X and Y have zero.
const UNUSED_COLORS: [usize; 3] = [0x58, 0x64, 0x68];
/// The byte of the layer settings that only the newer files use.
const NEWER_LAYER_BYTE: usize = 0xA5;
/// The most memory that a model of X and Y asks the game to keep for it: the two sizes of its header. The newer files give none.
const WORK_SIZES: [u32; 2] = [11368, 33872];
/// The places of the names of the three lookup tables that a material reads.
const TABLE_NAMES: std::ops::RangeInclusive<usize> = 0xF8..=0x100;
const UNIT_VALUES: usize = 0x0C;
/// Where the values of a material stop and the places of its commands start.
const CONTENT_VALUES_END: usize = 0xC8;
/// The places of the names in the values of a material.
const NAMES_OF_A_MATERIAL: std::ops::RangeInclusive<usize> = 0xE0..=0x108;
/// The registers that decide the color of a pixel: culling, the mix steps, blending, the alpha test, the depth and the access to
/// the picture of the screen.
const PIXEL_REGISTERS: [std::ops::RangeInclusive<u16>; 9] = [0x40..=0x40, 0xC0..=0xC4, 0xC8..=0xCC, 0xD0..=0xD4, 0xD8..=0xE0, 0xF0..=0xF4, 0xF8..=0xFD, 0x100..=0x107, 0x110..=0x115];

/// True when the model file has the form of X and Y.
pub fn is_older(model: &[u8]) -> bool {
    model.get(4).is_some_and(|&version| version < 0x21)
}

/// The word of the header that gives the start of the raw data.
fn raw_start(file: &Template) -> usize {
    u32::from_le_bytes([file.d[20], file.d[21], file.d[22], file.d[23]]) as usize
}

fn bytes_at<'a>(data: &'a [u8], at: usize, length: usize) -> Result<&'a [u8], String> {
    data.get(at..at + length).ok_or_else(|| "The model file is cut.".to_string())
}

/// The names of the entries of a dictionary of the contents.
pub(crate) fn dictionary(file: &Template, at: usize, count: usize) -> Vec<String> {
    (0..count).map(|i| file.string(file.c32(at + 12 * (i + 1) + 8))).collect()
}

/// The pictures of a file of textures, with their pixels as they are.
pub fn read_textures(data: &[u8]) -> Result<Vec<Texture>, String> {
    let file = Template::open(data)?;
    let (list, count) = (file.c32(0x24), file.c32(0x28));
    let raw = raw_start(&file);
    (0..count)
        .map(|i| {
            let header = file.c32(list + 4 * i);
            let registers = gen6_core::pica::registers(&file.cmd(file.c32(header), file.c32(header + 4)));
            let value = |register: u16| registers.get(&register).map(|&(value, _)| value).ok_or_else(|| "A picture has no address.".to_string());
            let size = value(0x82)?;
            let (width, height) = ((size >> 16) as usize, (size & 0xFFFF) as usize);
            let address = value(0x85)? as usize;
            let packed = file.c32(header + 24) as u32;
            let (format, mips) = (packed & 0xFF, (packed >> 8).max(1));
            let length = (0..mips).map(|level| gen6_core::model::texture_size(format, width >> level, height >> level)).sum();
            Ok(Texture { name: file.string(file.c32(header + 28)), width, height, format, mips, pixels: bytes_at(&file.d, raw + address, length)?.to_vec() })
        })
        .collect()
}

/// The same pictures in a file of X and Y.
pub fn textures(data: &[u8]) -> Result<Vec<u8>, String> {
    Ok(crate::texture::write_texture_bch_as_it_is(&read_textures(data)?, true))
}

/// The draws of one mesh of the source.
pub(crate) fn faces(file: &Template, mesh: usize, material: &str) -> Result<Vec<Face>, String> {
    let raw = raw_start(file);
    let enable = file.cmd(file.c32(mesh + 8), file.c32(mesh + 12));
    let disable = file.cmd(file.c32(mesh + 24), file.c32(mesh + 28));
    let registers = gen6_core::pica::registers(&enable);
    let value = |register: u16| registers.get(&register).map(|&(value, _)| value).ok_or_else(|| "A mesh has no vertex setup.".to_string());
    let vertex_address = value(0x203)? as usize;
    let stride = ((value(0x205)? >> 16) & 0xFF) as usize;
    // The shader values of the source stay: they give the scale of each number of its vertices (the bone weights are in percent
    // for some meshes, the positions are not packed for others).
    let setup = enable.clone();
    let own_values = setup.windows(2).any(|w| w == [0x8000_0006, 0x804F_02C0]);
    let (list, count) = (file.c32(mesh + 16), file.c32(mesh + 20));
    (0..count)
        .map(|i| {
            let sub = list + 52 * i;
            let joint_count = file.c32(sub) >> 16;
            let joints = (0..joint_count).map(|k| (file.c32(sub + 4 + (k / 2) * 4) >> (16 * (k % 2))) & 0xFFFF).collect();
            let draw = file.cmd(file.c32(sub + 44), file.c32(sub + 48));
            // The first register of the list (the shader switches) is written again by the writer.
            let mut draw = draw.get(2..).ok_or("A mesh has no draw.")?.to_vec();
            let registers = gen6_core::pica::registers(&draw);
            let value = |register: u16| registers.get(&register).copied().ok_or_else(|| "A mesh has no index buffer.".to_string());
            let ((address, place), (indices, _)) = (value(0x227)?, value(0x228)?);
            let indices = indices as usize;
            // The mark of the file gives the width; the writer takes it from the highest bit of the address.
            let wide = file.marks.get(&(file.c32(sub + 44) + 4 * (place + 2))) != Some(&0x28);
            draw[place] = address & 0x7FFF_FFFF | u32::from(wide) << 31;
            let ib = bytes_at(&file.d, raw + (address & 0x7FFF_FFFF) as usize, indices * if wide { 2 } else { 1 })?.to_vec();
            let last = if wide { ib.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize).max() } else { ib.iter().map(|&b| b as usize).max() };
            let vertices = last.map_or(0, |last| last + 1);
            let vb = bytes_at(&file.d, raw + vertex_address, vertices * stride)?.to_vec();
            Ok(Face { material: material.to_string(), joints, vertices, indices, vb, ib, cmds: [setup.clone(), disable.clone(), draw], own_values })
        })
        .collect()
}

/// What a material of the source gives to the material of the template.
pub(crate) struct Values {
    /// The values of the material (0x110 bytes).
    block: Vec<u8>,
    /// Which of the three texture units have a picture.
    units: [bool; 3],
    /// The commands of the material.
    commands: Vec<u32>,
    /// The named numbers of the material: the outline, the drawing state.
    metadata: Vec<(String, u32, Vec<u32>)>,
}

/// The material of the source: what the writer needs to choose the template, and what goes over the template afterwards.
pub(crate) fn material(file: &Template, model: usize, index: usize, name: &str) -> Result<(MaterialSpec, Values), String> {
    let (stride, pictures, _) = file.material_places();
    let at = file.c32(model + 0x34) + stride * index;
    let content = file.c32(at);
    let block = bytes_at(&file.d, file.c + content, 0x110)?.to_vec();
    let commands = file.cmd(file.c32(content + 0xC8), file.c32(content + 0xCC));
    let registers = gen6_core::pica::registers(&commands);
    let value = |register: u16| registers.get(&register).map(|&(value, _)| value);
    let word = |offset: usize| u32::from_le_bytes([block[offset], block[offset + 1], block[offset + 2], block[offset + 3]]);
    let float = |offset: usize| f64::from(f32::from_bits(word(offset)));
    let samplers = if file.old { at + 0x18 } else { file.c32(at + 24) };
    let mut slots: [Option<String>; 3] = Default::default();
    let mut uv: [Option<[f64; 5]>; 3] = Default::default();
    let mut units = BTreeMap::new();
    for unit in 0..3 {
        if file.relocs.get(&(at + pictures + 4 * unit)) != Some(&1) {
            continue;
        }
        let picture = file.string(file.c32(at + pictures + 4 * unit));
        if picture.is_empty() {
            continue;
        }
        slots[unit] = Some(format!("{picture}.tga"));
        uv[unit] = Some(std::array::from_fn(|k| float(0x0C + 0x18 * unit + 4 * (k + 1))));
        let sampler = bytes_at(&file.d, file.c + samplers + 16 * unit, 16)?;
        let border = u32::from_le_bytes([sampler[12], sampler[13], sampler[14], sampler[15]]);
        units.insert(unit, Unit { wrap: (sampler[1], sampler[2]), mag: sampler[3], min: sampler[4], lod: sampler[5], border: Some(border), mapping: 0 });
    }
    // Which texture position each picture takes: the shader values of the vertices (c10, four numbers, the last one first).
    let mut sources = [0.0; 4];
    if let Some(i) = (0..commands.len().saturating_sub(5)).find(|&i| commands[i] == 0x8000_000A && commands[i + 1] & 0xFFFF == 0x2C0) {
        sources = std::array::from_fn(|k| f64::from(f32::from_bits(commands[i + 2 + 3 - k])));
    }
    let test = value(0x104).is_some_and(|v| v & 1 != 0);
    let blend = value(0x101).is_some_and(|v| v >> 24 != 0x01);
    let additive = value(0x101).is_some_and(|v| (v >> 20) & 0xF == 1 && v >> 24 != 1);
    let layout = Layout { units, sources, priority: 0, layer: 0 };
    let spec = MaterialSpec { name: name.to_string(), slots, uv, blend: vec![test, blend, additive], layout, finish: None, as_it_is: true, own: false, names: Vec::new() };
    let names = SET_NAMES.chain(TABLE_NAMES).chain([PROGRAM_NAME]).filter(|at| at % 4 == 0 && file.relocs.get(&(content + at)) == Some(&1)).map(|at| (at, file.string(file.c32(content + at)))).filter(|(_, name)| !name.is_empty()).collect();
    let spec = MaterialSpec { names, ..spec };
    let metadata = file.metadata(file.c32(content + 0x10C));
    let units = std::array::from_fn(|unit| spec.slots[unit].is_some());
    Ok((spec, Values { block, units, commands, metadata }))
}

/// The named numbers that hold the drawing state of a material: the bits 6 and 7 of the first one are the culling, the other
/// numbers are places in the commands of the material, which are the ones of the template.
const DRAW_STATE: &str = "PrivateMod";
const CULL_BITS: u32 = 0xC0;

/// The shader switches of a draw of the source, as the programs of X and Y take them.
fn older_switches(switches: u32, absent_units: u32) -> u32 {
    // The bits 9 to 11 are clear for a texture unit that does not take the coordinates of the vertices as they are. The first
    // bit is set for every mesh but the gas of some species.
    if switches & 0xFFFF == 0x8282 {
        switches
    } else {
        switches | 1 | absent_units
    }
}

/// Puts the values of the source over the materials and the draws that the writer made from the templates, and the meshes that
/// the source hides at rest. `switches` has one value for each mesh of the file, in order.
fn put_values(made: Vec<u8>, values: &[Values], visibility: &[u32], switches: &[u32]) -> Result<Vec<u8>, String> {
    let file = Template::open(&made)?;
    let model = file.c32(file.c32(0));
    let (stride, _, _) = file.material_places();
    let materials = file.c32(model + 0x34);
    let (contents, commands) = (file.c, file.cm);
    let mut out = made.clone();
    let shown = contents + file.c32(model + 31 * 4);
    for (k, word) in visibility.iter().enumerate() {
        out[shown + 4 * k..shown + 4 * k + 4].copy_from_slice(&word.to_le_bytes());
    }
    for (index, &value) in switches.iter().enumerate() {
        let sub = file.c32(file.c32(model + 16 * 4) + 56 * index + 16);
        let (start, length) = (file.c32(sub + 44), file.c32(sub + 48));
        if let Some(&(_, word)) = gen6_core::pica::registers(&file.cmd(start, length)).get(&0x2B0) {
            let at = commands + start + 4 * word;
            out[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
    }
    for (index, source) in values.iter().enumerate() {
        let content = file.c32(materials + stride * index);
        let block = contents + content;
        let units = (0..3).filter(|&unit| source.units[unit]).map(|unit| UNIT_VALUES + 0x18 * unit..UNIT_VALUES + 0x18 * (unit + 1));
        for range in units.chain(VALUES.iter().cloned()) {
            out[block + range.start..block + range.end].copy_from_slice(&source.block[range]);
        }
        for at in UNUSED_COLORS {
            if out[block + at..block + at + 4] == [0, 0, 0, 0xFF] {
                out[block + at + 3] = 0;
            }
        }
        out[block + NEWER_LAYER_BYTE] = 0;
        // The light does not touch the material (the flames, the gas).
        let flags = |b: &[u8]| u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
        let lit = flags(&out[block..block + 8]) & !0x0010_0000 | flags(&source.block) & 0x0010_0000;
        out[block + 4..block + 8].copy_from_slice(&lit.to_le_bytes());
        let map = file.c32(content + 0x10C);
        let (entries, count) = (file.c32(map), file.c32(map + 4));
        for i in 0..count {
            let entry = entries + 12 * i;
            let name = file.string(file.c32(entry));
            let (kind, words, data) = (file.c32(entry + 4) as u32 & 0xFF, file.c32(entry + 4) >> 16, file.c32(entry + 8));
            let Some((_, _, given)) = source.metadata.iter().find(|(n, k, w)| *n == name && *k == kind && w.len() == words) else { continue };
            for (k, &word) in given.iter().enumerate() {
                let at = data + 4 * k;
                // A pointer (a text) stays the one of the template.
                if file.relocs.contains_key(&at) {
                    continue;
                }
                let word = if name == DRAW_STATE {
                    if k > 0 {
                        continue;
                    }
                    file.c32(at) as u32 & !CULL_BITS | word & CULL_BITS
                } else {
                    word
                };
                out[contents + at..contents + at + 4].copy_from_slice(&word.to_le_bytes());
            }
        }
        let (start, length) = (file.c32(content + 0xC8), file.c32(content + 0xCC));
        let own = gen6_core::pica::registers(&file.cmd(start, length));
        for (register, (value, _)) in gen6_core::pica::registers(&source.commands) {
            if !PIXEL_REGISTERS.iter().any(|range| range.contains(&register)) {
                continue;
            }
            if let Some(&(_, word)) = own.get(&register) {
                let at = commands + start + 4 * word;
                out[at..at + 4].copy_from_slice(&value.to_le_bytes());
            }
        }
    }
    set_identifiers(out)
}

/// The first word of a material: the game takes two materials with the same word for the same material, and then does not set the
/// second one. The word of the template is the same for every model made from it, so each material gets one from what it holds.
pub(crate) fn set_identifiers(made: Vec<u8>) -> Result<Vec<u8>, String> {
    let file = Template::open(&made)?;
    let model = file.c32(file.c32(0));
    let (stride, pictures, _) = file.material_places();
    let materials = file.c32(model + 0x34);
    let names = file.c32(model + 0x3C);
    let mut out = made.clone();
    for index in 0..file.c32(model + 0x38) {
        let at = materials + stride * index;
        let content = file.c32(at);
        let mut held = file.string(file.c32(names + 12 * (index + 1) + 8)).into_bytes();
        for unit in 0..3 {
            if file.relocs.get(&(at + pictures + 4 * unit)) == Some(&1) {
                held.push(0);
                held.extend(file.string(file.c32(at + pictures + 4 * unit)).into_bytes());
            }
        }
        // The values of the material, without the pointers.
        for word in (4..CONTENT_VALUES_END).step_by(4) {
            if !file.relocs.contains_key(&(content + word)) {
                held.extend((file.c32(content + word) as u32).to_le_bytes());
            }
        }
        for word in file.cmd(file.c32(content + 0xC8), file.c32(content + 0xCC)) {
            held.extend(word.to_le_bytes());
        }
        // The names that the material reads: its lookup tables and its program.
        for word in NAMES_OF_A_MATERIAL.step_by(4) {
            if file.relocs.get(&(content + word)) == Some(&1) {
                held.push(0);
                held.extend(file.string(file.c32(content + word)).into_bytes());
            }
        }
        // FNV-1a.
        let identifier = held.iter().fold(0x811C_9DC5u32, |hash, &byte| (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193));
        let place = file.c + content;
        out[place..place + 4].copy_from_slice(&identifier.to_le_bytes());
    }
    Ok(out)
}

/// The numbers that a model of the game keeps of its size and of the place of its parts, put over the ones that the writer
/// computed: the game scales and sorts the model by them.
pub(crate) fn put_sizes(made: Vec<u8>, source: &Template) -> Result<Vec<u8>, String> {
    let file = Template::open(&made)?;
    let model = file.c32(file.c32(0));
    let other = source.c32(source.c32(0));
    let contents = file.c;
    let mut out = made.clone();
    let mut put = |at: usize, value: u32| out[at..at + 4].copy_from_slice(&value.to_le_bytes());
    // The numbers of a list of named values, by their names. A pointer (a text) stays.
    let numbers = |map: usize, given: usize, put: &mut dyn FnMut(usize, u32)| {
        let given = source.metadata(given);
        let (entries, count) = (file.c32(map), file.c32(map + 4));
        for i in 0..count {
            let entry = entries + 12 * i;
            let name = file.string(file.c32(entry));
            let (words, data) = (file.c32(entry + 4) >> 16, file.c32(entry + 8));
            let Some((_, _, values)) = given.iter().find(|(n, _, v)| *n == name && v.len() == words) else { continue };
            for (k, &value) in values.iter().enumerate() {
                if !file.relocs.contains_key(&(data + 4 * k)) {
                    put(contents + data + 4 * k, value);
                }
            }
        }
    };
    put(contents + model, source.c32(other) as u32);
    numbers(file.c32(model + 0x94), source.c32(other + 0x94), &mut put);
    // A mesh of the writer is the one of the source with the same material, node and drawing order.
    let (list, count) = (file.c32(model + 16 * 4), file.c32(model + 17 * 4));
    let (other_list, other_count) = (source.c32(other + 16 * 4), source.c32(other + 17 * 4));
    let key = |f: &Template, mesh: usize| (f.c32(mesh) & 0xFFFF, f.c32(mesh + 4));
    let mut used = vec![false; other_count];
    for i in 0..count {
        let mesh = list + 56 * i;
        let Some(j) = (0..other_count).find(|&j| !used[j] && key(source, other_list + 56 * j) == key(&file, mesh)) else { continue };
        used[j] = true;
        let from = other_list + 56 * j;
        put(contents + mesh, (file.c32(mesh) & 0xFFFF | source.c32(from) & !0xFFFF) as u32);
        for word in (32..44).step_by(4) {
            put(contents + mesh + word, source.c32(from + word) as u32);
        }
        numbers(file.c32(mesh + 52), source.c32(from + 52), &mut put);
    }
    for (k, &size) in WORK_SIZES.iter().enumerate() {
        put(0x30 + 4 * k, size);
    }
    Ok(out)
}

/// A model file (the model itself or its shadow) in the form of X and Y. `templates` are models of X or Y.
pub fn model(data: &[u8], templates: &[Template]) -> Result<Vec<u8>, String> {
    written(data, templates, &[])
}

/// A model file that has its pictures in it (the battle models of the trainers) in the form of X and Y. `templates` are models
/// of the same kind of X or Y.
pub fn model_with_textures(data: &[u8], templates: &[Template]) -> Result<Vec<u8>, String> {
    written(data, templates, &read_textures(data)?)
}

fn written(data: &[u8], templates: &[Template], pictures: &[Texture]) -> Result<Vec<u8>, String> {
    let file = Template::open(data)?;
    let model = file.c32(file.c32(0));
    let model_name = file.string(file.c32(model + 33 * 4));
    let parsed = gen6_core::model::parse_model(data)?;

    let joints: Vec<Joint> = parsed
        .bones
        .iter()
        .map(|bone| Joint {
            name: bone.name.clone(),
            parent: bone.parent.map_or_else(String::new, |p| parsed.bones[p].name.clone()),
            scale: bone.scale,
            rot: bone.rotation.map(f64::from),
            trans: bone.translation,
        })
        .collect();

    let material_count = file.c32(model + 0x38);
    let names = dictionary(&file, file.c32(model + 0x3C), material_count);
    let mut materials = Vec::with_capacity(material_count);
    let mut values = Vec::with_capacity(material_count);
    for (index, name) in names.iter().enumerate() {
        let (spec, value) = material(&file, model, index, name)?;
        materials.push(spec);
        values.push(value);
    }

    // The mesh nodes, then their draws.
    let node_count = file.c32(model + 32 * 4);
    let mut meshes: Vec<MeshSpec> = dictionary(&file, file.c32(model + 35 * 4), node_count)
        .into_iter()
        .map(|name| MeshSpec { name, aabb: ([0.0; 3], [0.0; 3]), faces: Vec::new() })
        .collect();
    let mut bounds: Vec<Option<([f64; 3], [f64; 3])>> = vec![None; node_count];
    let grow = |bounds: &mut Option<([f64; 3], [f64; 3])>, p: [f32; 3]| {
        let p = p.map(f64::from);
        let (low, high) = bounds.get_or_insert((p, p));
        for k in 0..3 {
            low[k] = low[k].min(p[k]);
            high[k] = high[k].max(p[k]);
        }
    };
    let mut all = None;
    let mut switches = vec![Vec::new(); node_count];
    let (mesh_list, mesh_count) = (file.c32(model + 16 * 4), file.c32(model + 17 * 4));
    for i in 0..mesh_count {
        let mesh = mesh_list + 56 * i;
        let material = file.c32(mesh) & 0xFFFF;
        let node = file.c32(mesh + 4) & 0xFFFF;
        let order = (file.c32(mesh + 4) >> 16) as u32;
        let spec = materials.get_mut(material).ok_or("A mesh uses a material that is not in the file.")?;
        (spec.layout.priority, spec.layout.layer) = (order & 0xFF, (order >> 8) & 3);
        let name = spec.name.clone();
        let target = meshes.get_mut(node).ok_or("A mesh has a node that is not in the file.")?;
        let made = faces(&file, mesh, &name)?;
        let sub = file.c32(mesh + 16);
        for i in 0..made.len() {
            let draw = sub + 52 * i;
            let registers = gen6_core::pica::registers(&file.cmd(file.c32(draw + 44), file.c32(draw + 48)));
            // A unit without a picture takes the coordinates as they are.
            let absent = (0..3).filter(|&unit| !values[material].units[unit]).fold(0, |bits, unit| bits | 1 << (9 + unit));
            switches[node].push((order >> 8 & 3, older_switches(registers.get(&0x2B0).map_or(0, |v| v.0), absent)));
        }
        target.faces.extend(made);
        for vertex in parsed.meshes.get(i).map(|m| m.vertices.as_slice()).unwrap_or_default() {
            grow(&mut bounds[node], vertex.position);
            grow(&mut all, vertex.position);
        }
    }
    for (mesh, bounds) in meshes.iter_mut().zip(bounds) {
        mesh.aabb = bounds.unwrap_or_default();
    }

    // Every picture that a material names is in the pictures of the model; the writer takes the others for the white picture.
    let texture_names: HashMap<String, String> = materials.iter().flat_map(|m| m.slots.iter().flatten()).map(|s| (s.clone(), s.trim_end_matches(".tga").to_string())).collect();
    let spec = ModelSpec { aabb: all.unwrap_or_default(), joints, materials, meshes, tables: Vec::new() };
    let made = write_model_file_with(&spec, templates, &model_name, &texture_names, pictures, Some(&file))?;
    let shown = file.c32(model + 31 * 4);
    let visibility: Vec<u32> = (0..node_count.div_ceil(32)).map(|k| file.c32(shown + 4 * k) as u32).collect();
    // The meshes of the file are in the order of the layers.
    let mut switches = switches.concat();
    switches.sort_by_key(|&(layer, _)| layer);
    let switches: Vec<u32> = switches.into_iter().map(|(_, value)| value).collect();
    let made = put_values(made, &values, &visibility, &switches)?;
    put_sizes(made, &file)
}

fn owned(pack: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    Ok(crate::pc::entries(pack)?.into_iter().map(<[u8]>::to_vec).collect())
}

/// A pack of motions or of face animations: the motions of the skeleton as they are, the animations of the meshes and of the
/// materials in the form of X and Y.
fn animations(pack: &[u8]) -> Result<Vec<u8>, String> {
    let entries = owned(pack)?
        .into_iter()
        .map(|entry| if entry.starts_with(b"BCH") && !is_older(&entry) { older_motion::animation(&entry) } else { Ok(entry) })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(crate::pc::pack(&entries))
}

/// Where each picture of the materials of a model is at rest, by the name of the material: one place for each texture unit.
fn resting_places(model: &[u8]) -> Result<Vec<(String, [[f32; 2]; 3])>, String> {
    let file = Template::open(model)?;
    let model = file.c32(file.c32(0));
    let (stride, _, _) = file.material_places();
    let count = file.c32(model + 0x38);
    let names = dictionary(&file, file.c32(model + 0x3C), count);
    Ok(names
        .into_iter()
        .enumerate()
        .map(|(index, name)| {
            let content = file.c32(file.c32(model + 0x34) + stride * index);
            let place = |unit: usize| std::array::from_fn(|axis| f32::from_bits(file.c32(content + UNIT_VALUES + 0x18 * unit + 16 + 4 * axis) as u32));
            (name, std::array::from_fn(place))
        })
        .collect())
}

/// A pack of motions, with the pictures that its motions move held at rest by the first material animation (see
/// `older_motion::hold_pictures`). The pack holds the skeleton, the points, then 4 blocks of the same size: the visibility, the
/// material animations, the second material animations and the sounds.
fn motions(pack: &[u8], places: &[(String, [[f32; 2]; 3])]) -> Result<Vec<u8>, String> {
    let mut entries = owned(pack)?;
    let slots = entries.len().saturating_sub(2) / 4;
    let first = 2 + slots;
    let newer = |entry: &[u8]| entry.starts_with(b"BCH") && !is_older(entry);
    if slots > 0 && newer(&entries[first]) {
        let mut moved = Vec::new();
        for entry in entries[first..first + slots].iter().filter(|e| newer(e)) {
            moved.extend(older_motion::moved_pictures(entry)?);
        }
        moved.sort();
        moved.dedup();
        let resting: Vec<_> = moved
            .into_iter()
            .filter_map(|(name, unit)| places.iter().find(|(n, _)| *n == name).map(|(_, at)| (name, unit, at[unit])))
            .collect();
        entries[first] = older_motion::hold_pictures(&entries[first], &resting)?;
    }
    animations(&crate::pc::pack(&entries))
}

/// The pack of the touch zones: it holds the model that finds the touched place, beside pictures. `templates` is the touch model of X or Y.
fn touch_pack(pack: &[u8], templates: &[Template]) -> Result<Vec<u8>, String> {
    let entries = owned(pack)?
        .into_iter()
        .map(|entry| {
            if !entry.starts_with(b"BCH") || is_older(&entry) {
                Ok(entry)
            } else if holds_model(&entry)? {
                if templates.is_empty() {
                    return Err("The touch model needs a touch model of X or Y.".to_string());
                }
                let mut made = model(&entry, templates)?;
                // The touch model of X and Y asks the game to keep no memory.
                made.get_mut(0x30..0x38).ok_or("A model is too short.")?.fill(0);
                Ok(made)
            } else {
                textures(&entry)
            }
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(crate::pc::pack(&entries))
}

/// True when the list of the models of the file is not empty.
fn holds_model(data: &[u8]) -> Result<bool, String> {
    let file = Template::open(data)?;
    Ok(file.c32(4) != 0)
}

/// The 8 files of a model of Omega Ruby and Alpha Sapphire, in the form of X and Y. `templates` come from X or Y.
pub fn model_files(files: &[Vec<u8>], templates: &Templates) -> Result<Vec<Vec<u8>>, String> {
    let [common, face, normal, shiny, ids, battle, amie, settings] = files else { return Err("A model has 8 files.".into()) };
    let parts = owned(common)?;
    let [body, shadow, ..] = parts.as_slice() else { return Err("The pack of the model has no shadow model.".into()) };
    let places = resting_places(body)?;
    let body = model(body, &templates.models)?;
    let shadow = model(shadow, std::slice::from_ref(&templates.shadow))?;

    let picture_pack = |pack: &[u8]| -> Result<Vec<u8>, String> {
        let entries = owned(pack)?
            .into_iter()
            .map(|entry| if entry.starts_with(b"BCH") { textures(&entry) } else { Ok(entry) })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(crate::pc::pack(&entries))
    };
    Ok(vec![
        crate::pc::pack(&[body, shadow]),
        animations(face)?,
        picture_pack(normal)?,
        picture_pack(shiny)?,
        touch_pack(ids, &templates.touch)?,
        motions(battle, &places)?,
        motions(amie, &places)?,
        settings.clone(),
    ])
}
