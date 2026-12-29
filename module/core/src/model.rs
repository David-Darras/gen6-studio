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

//! The 3D models of the Pokémon: the model files (BCH) and their pictures.
//!
//! A model file has five parts. The header at the start gives the place of the others:
//!
//! | Offset | Content |
//! | --- | --- |
//! | 8 | The content: the tables of models, pictures, and so on. |
//! | 12 | The names (text that ends with a 0). |
//! | 16 | The commands of the graphics chip: how to draw each mesh. |
//! | 20 | The raw data: the vertices, the lists of triangles and the pixels of the pictures. |
//! | 28 | The table that says which words of the file hold a place (the game corrects them when it loads the file). |
//!
//! **The first model of the content** (its first 4 bytes are flags) has these fields, from its start:
//!
//! | Offset | Content |
//! | --- | --- |
//! | 0x34 | The materials (an array of 0x2c bytes each), then their number (0x38) and their names (0x3c). |
//! | 0x40 | The meshes: an array of 0x38 bytes each, then their number (0x44). |
//! | 0x70 | The bones: an array of 0x64 bytes each, then their number (0x74). |
//!
//! **A bone** has: flags (u32), the number of its parent (u16, 0xFFFF for the first one), then at 8 its scale,
//! at 20 its rotation (three angles in radians) and at 32 its translation (three floats each), at 0x2c the matrix
//! of its rest pose (12 floats), and at 0x5c the place of its name.
//!
//! **A mesh** has the number of its material (u16), the place of the commands that describe its vertices (0x08, 0x0c),
//! and its parts (0x10, 0x14). A part has at its start a flag, the number of bones that it uses (u16 at 2),
//! then those bones (up to 20 numbers of 16 bits, from 4), and at 0x2c the commands of its triangles.
//! The vertices of a mesh are stored one after the other. Each vertex has these fields, in this order:
//! the position (3 floats), the normal (3 floats), the texture position (2 floats), the tangent (3 floats), then,
//! depending on the mesh: a color (4 bytes), and the bones that move the vertex with their weights in percent.
//! A bone number of a vertex is a place in the list of bones of its part.

use std::collections::{HashMap, HashSet};

/// A bone of the skeleton.
#[derive(Clone, Debug, PartialEq)]
pub struct Bone {
    pub name: String,
    /// The number of the parent bone. `None` for the first bone.
    pub parent: Option<usize>,
    pub scale: [f32; 3],
    /// The rotation: three angles in radians, around x, y and z.
    pub rotation: [f32; 3],
    pub translation: [f32; 3],
    /// True when the scale of the parent only moves the bone: the bone does not take its size. Else the bone takes it.
    pub compensates: bool,
}

/// A vertex.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    /// The second and the third texture position, and the direction of the surface along the first one.
    pub uv1: [f32; 2],
    pub uv2: [f32; 2],
    pub tangent: [f32; 3],
    /// The color of the vertex (red, green, blue, alpha).
    pub color: [u8; 4],
    /// The bones that move the vertex, as places in the skeleton. A weight of 0 means that the slot is not used.
    pub bones: [u16; 4],
    /// The weights of the bones, from 0 to 1.
    pub weights: [f32; 4],
    /// `normal` and `tangent` as the file gives them: a pose turns the other ones, not these.
    pub rest: [[f32; 3]; 2],
}

/// A material: what a mesh is painted with.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Material {
    pub name: String,
    /// The name of the picture, or an empty text.
    pub texture: String,
    /// How the texture position of the mesh becomes a place in the picture: the scale and the translation.
    /// A picture that holds several frames (the eyes) is cut by this: the place in the picture is
    /// `scale * (position - translation)`.
    pub texture_scale: [f32; 2],
    pub texture_translation: [f32; 2],
    /// What happens to a place outside the picture, horizontally and vertically: 0 the edge color goes on,
    /// 1 the same with a border color, 2 the picture repeats, 3 the picture repeats turned over (mirror).
    pub texture_wrap: [u8; 2],
    /// True when the game draws the material with the opacity of its picture: the places of the picture
    /// with no opacity are not drawn, whatever their color (the iris of the eyes, for example).
    /// The bit comes from the second word of the values of the material.
    pub transparent: bool,
    /// True when the light does not touch the material (the file gives it no reflection): the flames, the gas.
    pub unlit: bool,
    /// The three pictures of the material (a material mixes up to three pictures) and how each one is placed.
    pub units: [Unit; 3],
    /// The steps that mix the pictures, the color of the vertices and the light into the color of a pixel.
    /// Empty when the file gives none.
    pub stages: Vec<Stage>,
    /// The steps without the glow that an attack adds (see `crate::glow`): when it is set, the viewer adds to a lit material the
    /// difference between the steps and these ones, so the glow shows on a surface that the light touches.
    pub glow_base: Option<Vec<Stage>>,
    /// How the game draws the material: blending, depth, alpha test and culling.
    pub state: RenderState,
    /// The color that the steps can use as a value of their own, from the file (red, green, blue, alpha).
    pub buffer_color: [u8; 4],
    /// The color of the material (0 to 5) that each step takes: a motion changes the colors of the material.
    pub colour_slots: [u8; 6],
    /// What the graphics chip does for each pixel (see `crate::gpu`): `None` for a material that is not read from a file.
    pub gpu: Option<std::sync::Arc<crate::gpu::Gpu>>,
}

/// How the game draws a material, from the data that the file adds to the material (the optional data named "PrivateMod").
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderState {
    /// True when the file gives the state (else the values are the ones of an opaque material).
    pub known: bool,
    /// True when the color of a pixel is mixed with the color behind it (else it replaces it).
    pub blend: bool,
    /// The factors of the mix: of the color and of the opacity, for the new pixel (source) and for the pixel behind
    /// (destination): 0 zero, 1 one, 2 color of the source, 3 one minus it, 4 color of the destination, 5 one minus it,
    /// 6 opacity of the source, 7 one minus it, 8 opacity of the destination, 9 one minus it.
    pub color_source: u8,
    pub color_destination: u8,
    pub alpha_source: u8,
    pub alpha_destination: u8,
    /// True when the pixel changes the depth of the picture.
    pub depth_write: bool,
    /// How the depth of a pixel is compared with the depth that is there: 0 never, 1 always, 2 equal, 3 not equal, 4 less,
    /// 5 less or equal, 6 greater, 7 greater or equal.
    pub depth_test: u8,
    /// The test of the opacity: `None` when the material has none, else how to compare (as the depth) and the value (0 to 255).
    pub alpha_test: Option<(u8, u8)>,
    /// The faces that are not drawn: 0 the front ones, 1 the back ones, 2 none.
    pub cull: u8,
}

impl Default for RenderState {
    fn default() -> RenderState {
        RenderState { known: false, blend: false, color_source: 1, color_destination: 0, alpha_source: 1, alpha_destination: 0, depth_write: true, depth_test: 5, alpha_test: None, cull: 2 }
    }
}

/// One of the three pictures of a material.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Unit {
    /// The name of the picture, or an empty text when the unit has none.
    pub texture: String,
    pub scale: [f32; 2],
    pub translation: [f32; 2],
    /// The turn of the picture around its middle, in radians.
    pub rotation: f32,
    /// See `Material::texture_wrap`.
    pub wrap: [u8; 2],
}

/// The place in a picture of a texture position: the position turns around the middle of the picture, then it is moved and
/// scaled. With no turn, this is `scale * (position - translation)`.
pub fn place_in_picture(scale: [f32; 2], rotation: f32, translation: [f32; 2], uv: [f32; 2]) -> [f32; 2] {
    let (sin, cos) = rotation.sin_cos();
    let turned = [cos * (uv[0] - 0.5) - sin * (uv[1] - 0.5) + 0.5, sin * (uv[0] - 0.5) + cos * (uv[1] - 0.5) + 0.5];
    [scale[0] * (turned[0] - translation[0]), scale[1] * (turned[1] - translation[1])]
}

impl Unit {
    /// The place in the picture of this unit of a texture position of a mesh.
    pub fn place(&self, uv: [f32; 2]) -> [f32; 2] {
        place_in_picture(self.scale, self.rotation, self.translation, uv)
    }
}

/// One step of the mix that gives the color of a pixel. The graphics chip has up to six steps, one after the other:
/// each one takes up to three values (a source and an operand for each) and gives a color and an opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stage {
    /// Where each of the three values of the color comes from: 0 the color of the vertex, 1 the light of the
    /// surface, 2 the shine of the surface, 3 to 5 the pictures 0 to 2, 13 the value that a step saved, 14 the color
    /// of the step itself, 15 the result of the step before.
    pub color_source: [u8; 3],
    /// What is taken from a source for the color: 0 the color, 1 one minus the color, 2 the opacity, 3 one minus the
    /// opacity, 4 red, 5 one minus red, 8 green, 9 one minus green, 12 blue, 13 one minus blue.
    pub color_operand: [u8; 3],
    pub alpha_source: [u8; 3],
    /// What is taken from a source for the opacity: 0 the opacity, 1 one minus it, 2 red, 3 one minus red, 4 green,
    /// 5 one minus green, 6 blue, 7 one minus blue.
    pub alpha_operand: [u8; 3],
    /// How the values make the result: 0 the first value, 1 first times second, 2 first plus second, 3 the same minus a
    /// half, 4 a mix of the first and the second by the third, 5 first minus second, 6 and 7 a dot product,
    /// 8 first times second plus third, 9 first plus second, times third.
    pub color_mode: u8,
    pub alpha_mode: u8,
    /// The result is multiplied by 1 (0), 2 (1) or 4 (2).
    pub color_scale: u8,
    pub alpha_scale: u8,
    /// The color of the step itself, from the file (red, green, blue, alpha).
    pub constant: [u8; 4],
    /// True when the step saves its input color, or its input opacity, for the later steps.
    pub save_color: bool,
    pub save_alpha: bool,
}

impl Default for Stage {
    /// A step that does nothing: the result is the result of the step before.
    fn default() -> Stage {
        Stage { color_source: [15; 3], color_operand: [0; 3], alpha_source: [15; 3], alpha_operand: [0; 3], color_mode: 0, alpha_mode: 0, color_scale: 0, alpha_scale: 0, constant: [255; 4], save_color: false, save_alpha: false }
    }
}

/// A mesh part: some triangles that use one material.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Mesh {
    /// The place of the material in `Model::materials`.
    pub material: usize,
    pub vertices: Vec<Vertex>,
    /// Three places in `vertices` for each triangle.
    pub triangles: Vec<[u32; 3]>,
    /// The name of the node of the mesh: a motion shows and hides the meshes by it.
    pub node: String,
    /// The order of the drawing: the layer (high byte), then the priority.
    pub order: u16,
    /// The switches that the vertex program of the game gets for this part.
    pub switches: u16,
    /// True when the mesh is not drawn: the file says it, or the motion of the frame.
    pub hidden: bool,
}

/// A picture, with the first row at the top.
#[derive(Clone, Debug, PartialEq)]
pub struct Texture {
    pub name: String,
    pub width: usize,
    pub height: usize,
    /// 4 bytes for each pixel: red, green, blue, alpha.
    pub rgba: Vec<u8>,
}

/// A model: its skeleton, its materials and its meshes.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Model {
    pub bones: Vec<Bone>,
    pub materials: Vec<Material>,
    pub meshes: Vec<Mesh>,
}

/// A model file in memory, with the places of its parts.
pub(crate) struct File<'a> {
    pub(crate) data: &'a [u8],
    pub(crate) layout: Layout,
    pub(crate) content: usize,
    strings: usize,
    pub(crate) commands: usize,
    raw: usize,
    /// The start of the second block of raw data (see `is_second_block`).
    raw_second: usize,
    /// The kind of each word of the commands that the table of places marks (0x27 and 0x28 give the width of the
    /// indices), by the place of the word from the start of the commands.
    marked: HashMap<usize, u8>,
    /// The words of the contents that hold the place 0 of the texts for a real text: the same word with no mark holds nothing.
    first_text: HashSet<usize>,
}

/// Where the header and the table of the materials of a model file have their fields. The files of X and Y have the older
/// form: a shorter header (no second block of raw data) and longer materials.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    /// The word of the header that gives the second block of raw data.
    pub raw_second: Option<usize>,
    pub relocation: usize,
    pub strings_length: usize,
    pub relocation_length: usize,
    /// The size of a material of a model.
    pub material_size: usize,
    /// Where the places of the names of the three pictures start in a material.
    pub material_pictures: usize,
}

impl Layout {
    /// True when the word of the picture number `unit` of a material names a picture. A word of 0 is no name, except for the
    /// first picture of an older file, where the name can be the first one of the table of the names.
    pub fn names_picture(&self, unit: usize, offset: u32) -> bool {
        offset != 0 || (unit == 0 && self.raw_second.is_none())
    }
}

impl Layout {
    pub fn of(data: &[u8]) -> Layout {
        if data.get(4).is_some_and(|&version| version < 0x21) {
            Layout { raw_second: None, relocation: 24, strings_length: 32, relocation_length: 44, material_size: 0x58, material_pictures: 0x48 }
        } else {
            Layout { raw_second: Some(24), relocation: 28, strings_length: 36, relocation_length: 52, material_size: 0x2c, material_pictures: 0x1c }
        }
    }
}

/// True for a kind of the table of places that marks an address in the second block of raw data (it starts at the word at
/// 24 of the file), and not in the first one. Some pictures of the game are there (the flames, the gas).
pub fn is_second_block(kind: u8) -> bool {
    (0x29..=0x2d).contains(&kind)
}

impl<'a> File<'a> {
    pub(crate) fn new(data: &'a [u8]) -> Result<File<'a>, String> {
        if data.get(..4) != Some(b"BCH\0") {
            return Err("This is not a model file.".into());
        }
        let mut file = File { data, layout: Layout::of(data), content: 0, strings: 0, commands: 0, raw: 0, raw_second: 0, marked: HashMap::new(), first_text: HashSet::new() };
        file.content = file.u32(8)? as usize;
        file.strings = file.u32(12)? as usize;
        file.commands = file.u32(16)? as usize;
        file.raw = file.u32(20)? as usize;
        if let Some(at) = file.layout.raw_second {
            file.raw_second = file.u32(at)? as usize;
        }
        let (table, length) = (file.u32(file.layout.relocation)? as usize, file.u32(file.layout.relocation_length)? as usize);
        for entry in 0..length / 4 {
            let value = file.u32(table + 4 * entry)?;
            let kind = (value >> 25) as u8;
            if kind >= 0x20 {
                file.marked.insert((value & 0x01ff_ffff) as usize * 4, kind);
            } else if kind == 1 && file.u32(file.content + (value & 0x01ff_ffff) as usize).is_ok_and(|text| text == 0) {
                file.first_text.insert((value & 0x01ff_ffff) as usize);
            }
        }
        Ok(file)
    }

    /// The place of the 16 bytes that say how the picture number `unit` of a material is used. A file of the new form has
    /// there the place of these blocks, one after the other. An older file (X and Y) has the blocks in the material itself.
    pub(crate) fn sampler_at(&self, material: usize, unit: usize) -> Result<usize, String> {
        let first = if self.layout.raw_second.is_none() { material + 0x18 } else { self.content + self.u32(material + 0x18)? as usize };
        Ok(first + 16 * unit)
    }

    pub(crate) fn u32(&self, at: usize) -> Result<u32, String> {
        self.data.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).ok_or_else(|| format!("The model file stops at {at:#x}."))
    }

    pub(crate) fn u16(&self, at: usize) -> Result<u16, String> {
        self.data.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]])).ok_or_else(|| format!("The model file stops at {at:#x}."))
    }

    pub(crate) fn f32(&self, at: usize) -> Result<f32, String> {
        Ok(f32::from_bits(self.u32(at)?))
    }

    fn vec3(&self, at: usize) -> Result<[f32; 3], String> {
        Ok([self.f32(at)?, self.f32(at + 4)?, self.f32(at + 8)?])
    }

    /// A name: the offset is from the start of the names.
    pub(crate) fn name(&self, offset: u32) -> String {
        let tail = self.data.get(self.strings + offset as usize..).unwrap_or(&[]);
        let end = tail.iter().position(|&b| b == 0).unwrap_or(tail.len()).min(80);
        String::from_utf8_lossy(&tail[..end]).into_owned()
    }

    /// The start of the block of raw data that an address counts from: `word` is the place of the word that holds the
    /// address, from the start of the commands.
    fn raw_block(&self, word: usize) -> usize {
        match self.marked.get(&word) {
            Some(&kind) if is_second_block(kind) && self.layout.raw_second.is_some() => self.raw_second,
            _ => self.raw,
        }
    }

    /// The words of a list of commands: the place is from the start of the commands.
    pub(crate) fn words(&self, offset: usize, count: usize) -> Result<Vec<u32>, String> {
        (0..count).map(|i| self.u32(self.commands + offset + 4 * i)).collect()
    }
}

use crate::pica::{fixed_attributes, registers};

/// What an attribute of a vertex is, from its place among the attributes and its format.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Field {
    Position,
    Normal,
    Uv,
    Uv1,
    Uv2,
    Tangent,
    Color,
    BoneIndex,
    BoneWeight,
    /// An attribute that the reader does not use.
    Other,
}

/// The format of one attribute: the type (0 signed byte, 1 unsigned byte, 2 short, 3 float) and the count.
#[derive(Clone, Copy, Debug)]
struct Format {
    kind: u32,
    count: usize,
}

impl Format {
    fn size(self) -> usize {
        self.count * match self.kind {
            3 => 4,
            2 => 2,
            _ => 1,
        }
    }
}

/// What each attribute of a mesh is, from the name that the file gives to each place of the vertex: 0 the position, 1 the
/// normal, 2 the tangent, 3 the color, 4 the texture position, 7 the numbers of the bones and 8 their weights.
fn fields(names: &[u32]) -> Vec<Field> {
    names
        .iter()
        .map(|name| match name {
            0 => Field::Position,
            1 => Field::Normal,
            2 => Field::Tangent,
            3 => Field::Color,
            4 => Field::Uv,
            5 => Field::Uv1,
            6 => Field::Uv2,
            7 => Field::BoneIndex,
            8 => Field::BoneWeight,
            _ => Field::Other,
        })
        .collect()
}

/// The name of the first bone of the first model of a model file (it tells which model the file holds), without reading the
/// rest of the file.
pub fn first_bone_name(data: &[u8]) -> Option<String> {
    let file = File::new(data).ok()?;
    let table = file.content + file.u32(file.content).ok()? as usize;
    let model = file.content + file.u32(table).ok()? as usize;
    let bones = file.content + file.u32(model + 0x70).ok()? as usize;
    Some(file.name(file.u32(bones + 0x5c).ok()?))
}


/// The alignment that the graphics chip needs for each kind of buffer of the raw data of a model: 16 bytes for the vertices, 4 for the indices.
fn buffer_alignment(kind: u32) -> usize {
    if kind == 0x26 {
        16
    } else {
        4
    }
}

/// Rewrites a model file (BCH) so that every vertex buffer starts on 16 bytes and every index buffer on 4 bytes, and the raw data ends on 16
/// bytes, as the models of the game do. The graphics chip of the console can lock up on a buffer that is not aligned, where an emulator does
/// not care. Returns `None` when the file is already right.
pub fn align_buffers(data: &[u8]) -> Result<Option<Vec<u8>>, String> {
    if Layout::of(data).raw_second.is_none() {
        return Ok(None);
    }
    let file = File::new(data)?;
    let word = |index: usize| file.u32(4 * index);
    let (commands, raw, reloc_table) = (file.commands, file.raw, word(7)? as usize);
    let (raw_length, reloc_length) = (word(11)? as usize, word(13)? as usize);
    // The words of the commands that hold an address in the raw data: the place of the word, the address, the kind.
    let mut words: Vec<(usize, usize, u32)> = Vec::new();
    for entry in 0..reloc_length / 4 {
        let value = file.u32(reloc_table + 4 * entry)?;
        let kind = value >> 25;
        if (0x26..=0x28).contains(&kind) {
            let place = commands + (value & 0x01ff_ffff) as usize * 4;
            words.push((place, (file.u32(place)? & 0x7fff_ffff) as usize, kind));
        }
    }
    if words.is_empty() {
        return Ok(None);
    }
    // The buffers: from one address to the next.
    let mut starts: Vec<(usize, u32)> = Vec::new();
    for &(_, address, kind) in &words {
        match starts.iter_mut().find(|(a, _)| *a == address) {
            Some(found) => {
                if buffer_alignment(kind) > buffer_alignment(found.1) {
                    found.1 = kind;
                }
            }
            None => starts.push((address, kind)),
        }
    }
    starts.sort_unstable();
    if starts.last().is_some_and(|&(a, _)| a >= raw_length) {
        return Err("A buffer starts after the end of the raw data.".into());
    }
    let mut new_raw: Vec<u8> = Vec::with_capacity(raw_length + 64);
    let mut moved: HashMap<usize, usize> = HashMap::new();
    // Data before the first buffer stays where it is.
    let first = starts[0].0;
    new_raw.extend_from_slice(file.data.get(raw..raw + first).ok_or("The raw data stops too early.")?);
    for (k, &(address, kind)) in starts.iter().enumerate() {
        let end = starts.get(k + 1).map_or(raw_length, |&(a, _)| a);
        let alignment = buffer_alignment(kind);
        while new_raw.len() % alignment != 0 {
            new_raw.push(0);
        }
        moved.insert(address, new_raw.len());
        new_raw.extend_from_slice(file.data.get(raw + address..raw + end).ok_or("A buffer is outside the file.")?);
    }
    while new_raw.len() % 16 != 0 {
        new_raw.push(0);
    }
    if new_raw.len() == raw_length && moved.iter().all(|(old, new)| old == new) {
        return Ok(None);
    }
    // The file again: the parts before the raw data stay, the addresses in the commands change, the table of addresses moves.
    let reloc_new = (raw + new_raw.len() + 0xff) & !0xff;
    let mut out = file.data[..raw].to_vec();
    out.extend_from_slice(&new_raw);
    out.resize(reloc_new, 0);
    out.extend_from_slice(file.data.get(reloc_table..reloc_table + reloc_length).ok_or("The table of addresses is outside the file.")?);
    while out.len() % 128 != 0 {
        out.push(0);
    }
    for &(place, address, _) in &words {
        let flag = file.u32(place)? & 0x8000_0000;
        let value = moved[&address] as u32 | flag;
        out[place..place + 4].copy_from_slice(&value.to_le_bytes());
    }
    let set = |out: &mut Vec<u8>, index: usize, value: u32| out[4 * index..4 * index + 4].copy_from_slice(&value.to_le_bytes());
    set(&mut out, 11, new_raw.len() as u32);
    set(&mut out, 6, reloc_new as u32);
    set(&mut out, 7, reloc_new as u32);
    Ok(Some(out))
}






/// The bits of the flags of a bone that tell the engine that its scale is one. The models of the game set them on every bone that
/// has the scale 1 (the bits for a rotation or a translation of zero are set only on a few bones: they are left as they are).
const BONE_SCALE_ONE: u32 = 0x0280_0000;
/// The bit of a bone that is computed with the rule of Maya (the scale of the parent does not reach the rotation of the bone).
const BONE_SEGMENT_SCALE_COMPENSATE: u32 = 0x0040_0000;

/// Puts in a model file (BCH) the fields that the engine reads in the way that the models of the game have them, without changing the
/// size of the file. Returns `None` when the file has nothing to change (the models of the game, a file of textures).
///
/// - The flags of the bones say that the scale is one when it is (`BONE_SCALE_ONE`).
/// - The rule that scales the skeleton is the one of the game (Maya) when the bones are those of Maya and every bone has the scale 1:
///   the rule does not change a pose then.
/// - The type of skinning of the meshes is the mixed one (0), as the engine chooses the skinning for each sub-mesh.
/// - The booleans of the vertex shader (register 0x2B0) say which texture coordinates the shader writes: a material that turns on the
///   texture unit 1 or 2 needs the bit 13 or 14, as in every model of the game (a material can have more bits than units, never
///   fewer). A texture unit that is on without its coordinates reads values that nobody wrote. The bits that are set stay.
pub fn normalize_for_engine(data: &[u8]) -> Result<Option<Vec<u8>>, String> {
    let lists = align_command_lists(data)?;
    // The files of X and Y need only the lists: their models have the other fields in more than one way.
    if Layout::of(data).raw_second.is_none() {
        return Ok(lists);
    }
    let base = lists.as_deref().unwrap_or(data);
    let fields = normalize_fields(base)?;
    Ok(fields.or(lists))
}

/// The size of a list of commands that the graphics chip runs from the memory: a multiple of 16 bytes, and the list starts on 16 bytes.
const LIST_ALIGNMENT: usize = 16;

/// Moves every list of commands of a model file (BCH) to an address that is a multiple of 16 and makes its size a multiple of 16 bytes (4 words),
/// as every model of the game has it. The console runs a list that does not have them in a way that never ends (the graphics chip does not
/// send its signal and the game waits for ever), where an emulator does not care. The padding is zero words, which write nothing. Returns `None`
/// when the lists are right (the models of the game).
pub fn align_command_lists(data: &[u8]) -> Result<Option<Vec<u8>>, String> {
    let file = File::new(data)?;
    let word = |index: usize| file.u32(4 * index);
    let (content, commands, raw) = (file.content, file.commands, file.raw);
    // The older header (X and Y) has no second block of raw data: its words after the first six are one place earlier, and the
    // ones of the lengths two places earlier.
    let older = file.layout.raw_second.is_none();
    let reloc_word = if older { 6 } else { 7 };
    let commands_word = if older { 9 } else { 10 };
    let reloc_table = word(reloc_word)? as usize;
    let raw_extra = if older { reloc_table } else { word(6)? as usize };
    let (commands_length, raw_length, reloc_length) = (word(commands_word)? as usize, word(commands_word + 1)? as usize, word(file.layout.relocation_length / 4)? as usize);
    if reloc_table < raw_extra || reloc_table + reloc_length > data.len() {
        return Err("The table of addresses is outside the file.".into());
    }
    let entries: Vec<u32> = (0..reloc_length / 4).map(|i| file.u32(reloc_table + 4 * i)).collect::<Result<_, _>>()?;
    // The places in the content that hold the start of a list: the table of addresses says which words are such places (kind 2).
    let mut starts: Vec<usize> = Vec::new();
    for &entry in &entries {
        if entry >> 25 == 2 {
            starts.push(file.u32(content + (entry & 0x01ff_ffff) as usize * 4)? as usize);
        }
    }
    starts.sort_unstable();
    starts.dedup();
    if starts.is_empty() {
        return Ok(None);
    }
    // The shift of each list: the lists that are not on 16 bytes move up, and every list after them with them.
    let mut shifts: Vec<(usize, usize)> = Vec::with_capacity(starts.len());
    let mut shift = 0;
    for &start in &starts {
        let moved = (start + shift).next_multiple_of(LIST_ALIGNMENT);
        shift = moved - start;
        shifts.push((start, shift));
    }
    let shift_of = |offset: usize| shifts.iter().rev().find(|&&(start, _)| start <= offset).map_or(0, |&(_, shift)| shift);
    // The sizes in words that are not a multiple of 4: the places of the sizes in the content, with the start of their list.
    let mut sizes: Vec<usize> = Vec::new();
    let table = content + file.u32(content)? as usize;
    let model = content + file.u32(table)? as usize;
    let material_table = content + file.u32(model + 0x34)? as usize;
    for i in 0..file.u32(model + 0x38)? as usize {
        let material = content + file.u32(material_table + file.layout.material_size * i)? as usize;
        sizes.extend([material + 0xcc, material + 0xd4]);
    }
    let mesh_table = content + file.u32(model + 0x40)? as usize;
    for i in 0..file.u32(model + 0x44)? as usize {
        let mesh = mesh_table + 0x38 * i;
        sizes.push(mesh + 12);
        let parts = content + file.u32(mesh + 16)? as usize;
        for part in 0..file.u32(mesh + 20)? as usize {
            sizes.push(parts + 0x34 * part + 0x30);
        }
    }
    let lut_sets = file.u32(content + 12 * 4 + 4)? as usize;
    if lut_sets > 0 {
        let list = content + file.u32(content + 12 * 4)? as usize;
        for i in 0..lut_sets {
            let set = content + file.u32(list + 4 * i)? as usize;
            for sampler in 0..file.u32(set + 4)? as usize {
                sizes.push(set + 0xc + 0x10 * sampler + 8);
            }
        }
    }
    let padded: Vec<(usize, u32)> = sizes
        .iter()
        .filter_map(|&at| file.u32(at).ok().filter(|&words| words > 0 && words % 4 != 0).map(|words| (at, words.next_multiple_of(4))))
        .collect();
    if shift == 0 && padded.is_empty() {
        return Ok(None);
    }
    // The new commands.
    let old_commands = data.get(commands..commands + commands_length).ok_or("The commands are outside the file.")?;
    let mut new_commands: Vec<u8> = Vec::with_capacity(commands_length + shift + 64);
    let mut previous = 0;
    for &(start, shift) in &shifts {
        new_commands.extend_from_slice(&old_commands[previous..start]);
        new_commands.resize(start + shift, 0);
        previous = start;
    }
    new_commands.extend_from_slice(&old_commands[previous..]);
    while new_commands.len() % LIST_ALIGNMENT != 0 {
        new_commands.push(0);
    }
    // The file again: the parts before the commands stay, the raw data keeps its place on 128 bytes.
    let new_raw_at = (commands + new_commands.len()).next_multiple_of(128);
    let mut out = data[..commands].to_vec();
    out.extend_from_slice(&new_commands);
    out.resize(new_raw_at, 0);
    out.extend_from_slice(data.get(raw..raw + raw_length).ok_or("The raw data is outside the file.")?);
    let extra_at = out.len();
    out.extend_from_slice(data.get(raw_extra..reloc_table).ok_or("The extra raw data is outside the file.")?);
    let reloc_at = out.len();
    let new_entries: Vec<u32> = entries
        .iter()
        .map(|&entry| {
            // The words of the table that are in the commands (the kinds 0x20 to 0x2f) move with their list.
            if (0x20..0x30).contains(&(entry >> 25)) {
                let place = (entry & 0x01ff_ffff) as usize * 4;
                (entry & !0x01ff_ffff) | ((place + shift_of(place)) / 4) as u32
            } else {
                entry
            }
        })
        .collect();
    for entry in &new_entries {
        out.extend_from_slice(&entry.to_le_bytes());
    }
    out.extend_from_slice(data.get(reloc_table + reloc_length..).unwrap_or(&[]));
    let set = |out: &mut Vec<u8>, index: usize, value: u32| out[4 * index..4 * index + 4].copy_from_slice(&value.to_le_bytes());
    set(&mut out, commands_word, new_commands.len() as u32);
    set(&mut out, 5, new_raw_at as u32);
    if !older {
        set(&mut out, 6, extra_at as u32);
    }
    set(&mut out, reloc_word, reloc_at as u32);
    while out.len() % 128 != 0 {
        out.push(0);
    }
    // The pointers to the lists in the content, and the sizes.
    for &entry in &entries {
        if entry >> 25 == 2 {
            let at = content + (entry & 0x01ff_ffff) as usize * 4;
            let start = file.u32(at)? as usize;
            out[at..at + 4].copy_from_slice(&((start + shift_of(start)) as u32).to_le_bytes());
        }
    }
    for &(at, words) in &padded {
        out[at..at + 4].copy_from_slice(&words.to_le_bytes());
    }
    Ok(Some(out))
}

fn normalize_fields(data: &[u8]) -> Result<Option<Vec<u8>>, String> {
    let file = File::new(data)?;
    let content = file.content;
    if file.u32(content + 4)? == 0 {
        return Ok(None);
    }
    let table = content + file.u32(content)? as usize;
    let model = content + file.u32(table)? as usize;
    let mut out = data.to_vec();
    let mut changed = false;
    let put32 = |out: &mut Vec<u8>, at: usize, value: u32, changed: &mut bool| {
        if out[at..at + 4] != value.to_le_bytes() {
            out[at..at + 4].copy_from_slice(&value.to_le_bytes());
            *changed = true;
        }
    };

    // The bones.
    let bone_table = content + file.u32(model + 0x70)? as usize;
    let bone_count = file.u32(model + 0x74)? as usize;
    let mut all_scales_one = true;
    let mut compensates = false;
    for i in 0..bone_count {
        let at = bone_table + 0x64 * i;
        let flags = file.u32(at)?;
        let scale = file.vec3(at + 8)?;
        compensates |= flags & BONE_SEGMENT_SCALE_COMPENSATE != 0;
        let mut new = flags;
        if scale == [1.0; 3] {
            new |= BONE_SCALE_ONE;
        } else {
            all_scales_one = false;
        }
        put32(&mut out, at, new, &mut changed);
    }
    // The rule of the scale of the skeleton: the second byte of the model. A bone that compensates the scale of its parent is a bone
    // of the rule of Maya.
    if compensates && all_scales_one && out[model + 1] == 0 {
        out[model + 1] = 1;
        changed = true;
    }

    // The texture units that each material turns on.
    let material_table = content + file.u32(model + 0x34)? as usize;
    let material_count = file.u32(model + 0x38)? as usize;
    let mut units: Vec<Option<u32>> = Vec::with_capacity(material_count);
    for i in 0..material_count {
        let at = material_table + 0x2c * i;
        let words = file.words(file.u32(at + 16)? as usize, file.u32(at + 20)? as usize)?;
        units.push(registers(&words).get(&0x80).map(|(value, _)| *value & 7));
    }

    // The meshes and their draws.
    let mesh_table = content + file.u32(model + 0x40)? as usize;
    let mesh_count = file.u32(model + 0x44)? as usize;
    for i in 0..mesh_count {
        let at = mesh_table + 0x38 * i;
        if out[at + 2] != 0 {
            out[at + 2] = 0;
            changed = true;
        }
        let material = (file.u32(at)? & 0xffff) as usize;
        let parts = file.u32(at + 20)? as usize;
        for part in 0..parts.clamp(1, 16) {
            let header = content + file.u32(at + 16)? as usize + 0x34 * part;
            let (commands, words) = (file.u32(header + 0x2c)? as usize, file.u32(header + 0x30)? as usize);
            let found = registers(&file.words(commands, words)?);
            let (Some(&(value, place)), Some(Some(on))) = (found.get(&0x2b0), units.get(material)) else { continue };
            let bits = ((on >> 1) & 3) << 13;
            put32(&mut out, file.commands + commands + 4 * place, value | bits, &mut changed);
        }
    }
    Ok(changed.then_some(out))
}

/// The same for a pack of model files (`PC`): every part that is a model is changed, the other parts stay.
pub fn normalize_pack_for_engine(pack: &[u8]) -> Result<Option<Vec<u8>>, String> {
    let (_, parts) = crate::bundle::split(pack)?;
    let mut result: Option<Vec<u8>> = None;
    for (index, part) in parts.iter().enumerate() {
        if part.get(..4) != Some(b"BCH ") {
            continue;
        }
        if let Some(new) = normalize_for_engine(part)? {
            let base = result.as_deref().unwrap_or(pack);
            result = Some(crate::bundle::replace_part_with(base, index, &new, 128)?);
        }
    }
    Ok(result)
}


/// Reads the first model of a model file.
pub fn parse_model(data: &[u8]) -> Result<Model, String> {
    let file = File::new(data)?;
    let content = file.content;
    let table = content + file.u32(content)? as usize;
    let model = content + file.u32(table)? as usize;

    // The materials and the name of their picture. A material has 3 places for pictures: a place can hold a picture
    // that the game replaces while it runs, so the first real one is taken.
    let material_count = file.u32(model + 0x38)? as usize;
    let material_table = content + file.u32(model + 0x34)? as usize;
    let name_table = content + file.u32(model + 0x3c)? as usize;
    let tables = crate::gpu::Tables::read(&file);
    let (stride, pictures) = (file.layout.material_size, file.layout.material_pictures);
    let mut materials = Vec::with_capacity(material_count);
    for i in 0..material_count {
        let name = file.name(file.u32(name_table + 12 * (i + 1) + 8)?);
        let (unit, texture) = (0..3)
            .filter_map(|unit| file.u32(material_table + stride * i + pictures + 4 * unit).ok().map(|offset| (unit, offset)))
            .filter(|&(unit, offset)| file.layout.names_picture(unit, offset))
            .map(|(unit, offset)| (unit, file.name(offset)))
            .find(|(_, name)| !name.is_empty() && !name.to_lowercase().contains("dummy"))
            .unwrap_or((0, String::new()));
        // The values of the material: at its start the place of a block of 0x110 bytes, where the three
        // texture coordinates start at 0x0c (24 bytes each: 4 of flags, the scale, the rotation, the translation).
        let block = content + file.u32(material_table + stride * i)? as usize + 0x0c + 24 * unit;
        let finite = |value: f32| if value.is_finite() { value } else { 0.0 };
        let (scale, translation) = match (file.vec3(block + 4), file.f32(block + 16), file.f32(block + 20)) {
            (Ok(s), Ok(tx), Ok(ty)) => ([finite(s[0]), finite(s[1])], [finite(tx), finite(ty)]),
            _ => ([1.0, 1.0], [0.0, 0.0]),
        };
        // The way the picture is used: the byte 1 is the wrap horizontally and the byte 2 vertically.
        let sampler = file.sampler_at(material_table + stride * i, unit)?;
        let wrap = match (file.data.get(sampler + 1), file.data.get(sampler + 2)) {
            (Some(&s), Some(&t)) => [s, t],
            _ => [2, 2],
        };
        // The second word of the values holds the flags of the material.
        let flags = file.u32(content + file.u32(material_table + stride * i)? as usize + 4).unwrap_or(0);
        let params = content + file.u32(material_table + stride * i)? as usize;
        let units = std::array::from_fn(|unit| {
            let word = material_table + stride * i + pictures + 4 * unit;
            let offset = file.u32(word).unwrap_or(0);
            let is_set = offset != 0 || file.first_text.contains(&(word - content));
            let name = if is_set && file.layout.names_picture(unit, offset) { file.name(offset) } else { String::new() };
            let transform = params + 0x0c + 24 * unit;
            let (scale, translation) = match (file.vec3(transform + 4), file.f32(transform + 16), file.f32(transform + 20)) {
                (Ok(s), Ok(tx), Ok(ty)) => ([finite(s[0]), finite(s[1])], [finite(tx), finite(ty)]),
                _ => ([1.0, 1.0], [0.0, 0.0]),
            };
            let sampler = file.sampler_at(material_table + stride * i, unit).unwrap_or(content);
            let wrap = match (file.data.get(sampler + 1), file.data.get(sampler + 2)) {
                (Some(&s), Some(&t)) => [s, t],
                _ => [2, 2],
            };
            let rotation = file.f32(transform + 12).map_or(0.0, finite);
            Unit { texture: name, scale, translation, rotation, wrap }
        });
        // The steps of the mix: a list of commands of the graphics chip, at 0xc8 of the values of the material (the
        // place, from the start of the commands, then the number of words).
        let words = match (file.u32(params + 0xc8), file.u32(params + 0xcc)) {
            (Ok(place), Ok(count)) => file.words(place as usize, count as usize).unwrap_or_default(),
            _ => Vec::new(),
        };
        let commands = registers(&words);
        let gpu = crate::gpu::Gpu::read(&file, params, &words, &tables).map(std::sync::Arc::new);
        let (stages, buffer_color) = read_stages(&commands);
        // The materials that the game blends with what is behind them (the iris of the eyes): the factors of the mix
        // (register 0x101) are not "all of the new color, none of the old one".
        let transparent = commands.get(&0x101).is_some_and(|&(factors, _)| ((factors >> 16) & 0xf, (factors >> 20) & 0xf) != (1, 0));
        let state = read_state(&file, params).unwrap_or_default();
        // Four bits for each step at 0xc0: the color of the material that the step takes.
        let assigned = file.u32(params + 0xc0).unwrap_or(0);
        let colour_slots = std::array::from_fn(|step| (assigned >> (4 * step) & 0xf) as u8);
        materials.push(Material { name, texture, texture_scale: scale, texture_translation: translation, texture_wrap: wrap, transparent, unlit: flags & 0x0010_0000 == 0, units, stages, glow_base: None, buffer_color, colour_slots, state, gpu });
    }

    // The skeleton.
    let bone_table = content + file.u32(model + 0x70)? as usize;
    let bone_count = file.u32(model + 0x74)? as usize;
    // The second byte of the model is the rule of the scale of its skeleton. Only the rule of Maya lets a bone leave the size of its parent.
    let maya = file.data.get(model + 1) == Some(&MAYA_SCALING);
    let mut bones = Vec::with_capacity(bone_count);
    for i in 0..bone_count {
        let at = bone_table + 0x64 * i;
        let parent = file.u16(at + 4)?;
        bones.push(Bone {
            name: file.name(file.u32(at + 0x5c)?),
            parent: (parent != 0xFFFF).then_some(parent as usize),
            scale: file.vec3(at + 8)?,
            rotation: file.vec3(at + 20)?,
            translation: file.vec3(at + 32)?,
            compensates: maya && file.u32(at)? & BONE_SEGMENT_SCALE_COMPENSATE != 0,
        });
    }

    // The nodes of the meshes: their names, and the bits of the ones that are shown (0x7c, their number at 0x80). The
    // names are in a tree of 12 bytes for each node, after a first one with no name (0x8c, the number at 0x88).
    // A model with no table that can be read shows all its meshes.
    let word = |at: usize| file.u32(at).unwrap_or(0) as usize;
    let (bits, shown_count) = (content + word(model + 0x7c), word(model + 0x80));
    let (node_count, tree) = (word(model + 0x88), content + word(model + 0x8c));
    let nodes: Vec<(String, bool)> = (0..node_count.min(256))
        .map(|i| {
            let name = file.u32(tree + 12 * (i + 1) + 8).map_or_else(|_| String::new(), |offset| file.name(offset));
            let hidden = i < shown_count && file.u32(bits + 4 * (i / 32)).is_ok_and(|shown| shown >> (i % 32) & 1 == 0);
            (name, hidden)
        })
        .collect();

    // The meshes. In a model with a skeleton, the vertices of a part that does not mix bones are given in the space of their bone.
    let skeletal = file.data.get(model).is_some_and(|&flags| flags & MODEL_HAS_SKELETON != 0);
    let worlds = crate::posing::rest_worlds(&bones);
    let mesh_table = content + file.u32(model + 0x40)? as usize;
    let mesh_count = file.u32(model + 0x44)? as usize;
    let mut meshes = Vec::new();
    for i in 0..mesh_count {
        let at = mesh_table + 0x38 * i;
        let material = (file.u32(at)? & 0xffff) as usize;
        let parts = file.u32(at + 20)? as usize;
        let vertex_registers = registers(&file.words(file.u32(at + 8)? as usize, file.u32(at + 12)? as usize)?);
        let get = |register: u16| vertex_registers.get(&register).map(|(value, _)| *value).ok_or(format!("The mesh {i} has no register {register:#x}."));
        let (low, high, buffer, order, info) = (get(0x201)?, get(0x202)?, get(0x203)? as usize, get(0x204)?, get(0x205)?);
        let formats: Vec<Format> = (0..12).map(|k| if k < 8 { (low >> (4 * k)) & 0xf } else { (high >> (4 * (k - 8))) & 0xf }).map(|f| Format { kind: f & 3, count: ((f >> 2) + 1) as usize }).collect();
        let slots: Vec<Format> = (0..(info >> 28) as usize).map(|k| formats[((order >> (4 * k)) & 0xf) as usize]).collect();
        let stride = ((info >> 16) & 0xff) as usize;
        // The name of each place of the vertex: the registers of the permutation of the attributes give the name of each
        // attribute, the order of the buffer says which attribute is at each place.
        let permutation = vertex_registers.get(&0x2bb).map_or(0, |(v, _)| *v as u64) | (vertex_registers.get(&0x2bc).map_or(0, |(v, _)| *v as u64) << 32);
        let names: Vec<u32> = (0..slots.len()).map(|k| ((permutation >> (4 * ((order >> (4 * k)) & 0xf))) & 0xf) as u32).collect();
        let kinds = fields(&names);
        // The fixed attributes (the bits 16 to 27 of the formats): one value for all the vertices of the mesh.
        let values = fixed_attributes(&file.words(file.u32(at + 8)? as usize, file.u32(at + 12)? as usize)?);
        let fixed: Vec<(Field, [f32; 4])> = (0..12)
            .filter(|&attribute| high >> (16 + attribute) & 1 != 0)
            .filter_map(|attribute| Some((fields(&[((permutation >> (4 * attribute)) & 0xf) as u32])[0], values[attribute]?)))
            .collect();
        for part in 0..parts.clamp(1, 16) {
            let header = content + file.u32(at + 16)? as usize + 0x34 * part;
            let bone_slots = (file.u16(header + 2)? as usize).min(20);
            let palette: Vec<u16> = (0..bone_slots).map(|k| file.u16(header + 4 + 2 * k)).collect::<Result<_, _>>()?;
            let (commands, words) = (file.u32(header + 0x2c)? as usize, file.u32(header + 0x30)? as usize);
            let registers = registers(&file.words(commands, words)?);
            let (Some(&(start, start_word)), Some(&(count, _))) = (registers.get(&0x227), registers.get(&0x228)) else { continue };
            let width = match file.marked.get(&(commands + 4 * start_word)) {
                Some(0x27) => 2,
                Some(0x28) => 1,
                _ => 2,
            };
            let mode = registers.get(&0x25e).map_or(0, |(value, _)| (value >> 8) & 3);
            let (start, count) = ((start & 0x7fff_ffff) as usize, count as usize);
            let index_at = file.raw + start;
            let index = |k: usize| -> Result<u32, String> {
                let bytes = file.data.get(index_at + width * k..index_at + width * (k + 1)).ok_or("An index is outside the file.")?;
                Ok(if width == 2 { u16::from_le_bytes([bytes[0], bytes[1]]) as u32 } else { bytes[0] as u32 })
            };
            let indexes: Vec<u32> = (0..count).map(index).collect::<Result<_, _>>()?;
            // The vertices of this part: each place that the triangles use, in the order of the first use.
            let (node, hidden) = nodes.get(usize::from(file.u16(at + 4)?)).cloned().unwrap_or_default();
            let order = file.u16(at + 6)?;
            let switches = registers.get(&0x2b0).map_or(0, |(value, _)| *value as u16);
            let mut mesh = Mesh { material, node, hidden, order, switches, ..Mesh::default() };
            let mut place: HashMap<u32, u32> = HashMap::new();
            let mut local = |vertex: u32, mesh: &mut Mesh| -> Result<u32, String> {
                if let Some(&found) = place.get(&vertex) {
                    return Ok(found);
                }
                let read = read_vertex(&file, buffer + vertex as usize * stride, &slots, &kinds, &fixed, &palette)?;
                mesh.vertices.push(read);
                place.insert(vertex, mesh.vertices.len() as u32 - 1);
                Ok(mesh.vertices.len() as u32 - 1)
            };
            let triangle_places: Vec<[u32; 3]> = match mode {
                1 => (0..indexes.len().saturating_sub(2)).map(|k| if k % 2 == 0 { [indexes[k], indexes[k + 1], indexes[k + 2]] } else { [indexes[k + 1], indexes[k], indexes[k + 2]] }).collect(),
                2 => (1..indexes.len().saturating_sub(1)).map(|k| [indexes[0], indexes[k], indexes[k + 1]]).collect(),
                _ => indexes.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect(),
            };
            for corners in triangle_places {
                // A triangle with two equal corners is a gap in a strip.
                if corners[0] == corners[1] || corners[1] == corners[2] || corners[0] == corners[2] {
                    continue;
                }
                let triangle = [local(corners[0], &mut mesh)?, local(corners[1], &mut mesh)?, local(corners[2], &mut mesh)?];
                mesh.triangles.push(triangle);
            }
            let kind = file.data.get(header).copied().unwrap_or(0);
            if skeletal && kind & PART_MIXES_BONES == 0 {
                // A part with one bone for each vertex, or with one bone for all of them.
                let one_for_all = (kind & PART_ONE_BONE_EACH == 0).then(|| palette.first().copied().unwrap_or(0));
                for vertex in &mut mesh.vertices {
                    if let Some(bone) = one_for_all {
                        (vertex.bones, vertex.weights) = ([bone, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]);
                    }
                    if let Some(world) = worlds.get(usize::from(vertex.bones[0])) {
                        to_model_space(vertex, world);
                    }
                }
            }
            meshes.push(mesh);
        }
    }
    Ok(Model { bones, materials, meshes })
}

/// The rule of the scale of a skeleton that is the one of Maya.
const MAYA_SCALING: u8 = 1;
/// The bit of the flags of a model that has a skeleton.
const MODEL_HAS_SKELETON: u8 = 2;
/// The bits of the flags of a mesh part: its vertices mix bones, or each one follows one bone.
const PART_MIXES_BONES: u8 = 1;
const PART_ONE_BONE_EACH: u8 = 2;

/// Moves a vertex that is given in the space of its bone to the space of the model, with the rest matrix of the bone.
fn to_model_space(vertex: &mut Vertex, bone: &crate::posing::Affine) {
    let unit = |d: [f32; 3]| {
        let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        if length > 1e-6 { d.map(|v| v / length) } else { d }
    };
    vertex.position = bone.point(vertex.position);
    vertex.normal = unit(bone.direction(vertex.normal));
    vertex.tangent = unit(bone.direction(vertex.tangent));
    vertex.rest = [vertex.normal, vertex.tangent];
}

/// The way the game draws a material. The values of the material hold the place of a list of named optional data (at
/// 0x10c). The one named "PrivateMod" has two numbers. The first has the faces that are not drawn (bits 6 and 7) and the
/// place of the steps of the mix (bits 8 to 15). The second has four places (8 bits each, 255 means none): the stencil
/// test, the test of the opacity, the depth and color mask, and the blend. Each place is a number of words from the
/// start of the commands of the material, and holds the command of the graphics chip for it.
fn read_state(file: &File, params: usize) -> Option<RenderState> {
    let strings = file.data.get(file.strings..)?;
    let name_at = strings.windows(11).position(|w| w == b"PrivateMod\0")? as u32;
    let list = file.content + file.u32(params + 0x10c).ok()? as usize;
    // The entry: the place of the name, then the kind (0 for numbers) and the count, then the place of the numbers.
    let entry = (0..0x100).map(|k| list + 4 * k).find(|&at| file.u32(at).ok() == Some(name_at) && file.u32(at + 4).is_ok_and(|v| v & 0xffff == 0 && (1..=8).contains(&(v >> 16))))?;
    let numbers = file.content + file.u32(entry + 8).ok()? as usize;
    let (first, second) = (file.u32(numbers).ok()?, file.u32(numbers + 4).ok()?);
    let commands = file.commands + file.u32(params + 0xc8).ok()? as usize;
    let word = |index: u32, k: usize| file.u32(commands + 4 * (index as usize + k)).ok();
    let mut state = RenderState { known: true, cull: ((first >> 6) & 3) as u8, ..RenderState::default() };
    if first & 1 == 0 {
        return Some(state);
    }
    // The command that starts at a place gives the value of one register: the value, then the header with the register.
    let at = |index: u32, register: u16| -> Option<u32> {
        if index >= 255 {
            return None;
        }
        (word(index, 1)? & 0xffff == register as u32).then(|| word(index, 0)).flatten()
    };
    let (alpha_place, depth_place, blend_place) = ((second >> 8) & 0xff, (second >> 16) & 0xff, (second >> 24) & 0xff);
    if let Some(operation) = at(blend_place, 0x100) {
        state.blend = operation & 0x100 != 0;
        if let Some(function) = word(blend_place, 2).filter(|_| word(blend_place, 3).is_some_and(|h| h & 0xffff == 0x101)) {
            state.color_source = ((function >> 16) & 0xf) as u8;
            state.color_destination = ((function >> 20) & 0xf) as u8;
            state.alpha_source = ((function >> 24) & 0xf) as u8;
            state.alpha_destination = ((function >> 28) & 0xf) as u8;
        }
    }
    if let Some(test) = at(alpha_place, 0x104).filter(|t| t & 1 != 0) {
        state.alpha_test = Some((((test >> 4) & 7) as u8, ((test >> 8) & 0xff) as u8));
    }
    if let Some(mask) = at(depth_place, 0x107) {
        state.depth_test = if mask & 1 != 0 { ((mask >> 4) & 7) as u8 } else { 1 };
        state.depth_write = mask & 0x1000 != 0;
    }
    Some(state)
}

/// The steps of the mix of a list of commands of a material, with the color of the saved value.
pub fn combiner_of(words: &[u32]) -> (Vec<Stage>, [u8; 4]) {
    read_stages(&registers(words))
}

/// The steps of the mix of a material, from the registers of the graphics chip that its commands set. The six steps have
/// their registers at 0xc0, 0xc8, 0xd0, 0xd8, 0xf0 and 0xf8: the sources, the operands, the modes, the color and the
/// scale. The register 0xe0 tells which steps save their input, and 0xfd gives the color of the saved value.
fn read_stages(registers: &HashMap<u16, (u32, usize)>) -> (Vec<Stage>, [u8; 4]) {
    let value = |register: u16| registers.get(&register).map(|(value, _)| *value);
    let rgba = |word: u32| [word as u8, (word >> 8) as u8, (word >> 16) as u8, (word >> 24) as u8];
    if value(0xc0).is_none() {
        return (Vec::new(), [255; 4]);
    }
    let saves = value(0xe0).unwrap_or(0);
    let mut stages = Vec::new();
    for (number, base) in [0xc0u16, 0xc8, 0xd0, 0xd8, 0xf0, 0xf8].into_iter().enumerate() {
        let Some(source) = value(base) else {
            stages.push(Stage::default());
            continue;
        };
        let (operand, mode, constant, scale) = (value(base + 1).unwrap_or(0), value(base + 2).unwrap_or(0), value(base + 3).unwrap_or(0xffff_ffff), value(base + 4).unwrap_or(0));
        stages.push(Stage {
            color_source: std::array::from_fn(|k| ((source >> (4 * k)) & 0xf) as u8),
            color_operand: std::array::from_fn(|k| ((operand >> (4 * k)) & 0xf) as u8),
            alpha_source: std::array::from_fn(|k| ((source >> (16 + 4 * k)) & 0xf) as u8),
            alpha_operand: std::array::from_fn(|k| ((operand >> (12 + 4 * k)) & 7) as u8),
            color_mode: (mode & 0xf) as u8,
            alpha_mode: ((mode >> 16) & 0xf) as u8,
            color_scale: (scale & 3) as u8,
            alpha_scale: ((scale >> 16) & 3) as u8,
            constant: rgba(constant),
            save_color: (1..=4).contains(&number) && saves & (0x100 << (number - 1)) != 0,
            save_alpha: (1..=4).contains(&number) && saves & (0x1000 << (number - 1)) != 0,
        });
    }
    (stages, rgba(value(0xfd).unwrap_or(0xffff_ffff)))
}

/// Reads one vertex: the attributes of the buffer, then the values of the fixed attributes. `palette` gives the skeleton place
/// of each bone number of the part.
fn read_vertex(file: &File, start: usize, slots: &[Format], kinds: &[Field], fixed: &[(Field, [f32; 4])], palette: &[u16]) -> Result<Vertex, String> {
    let mut vertex = Vertex { color: [255; 4], weights: [0.0; 4], ..Vertex::default() };
    let mut at = file.raw + start;
    let mut raw_bones = [0u16; 4];
    for &(kind, values) in fixed {
        match kind {
            Field::Normal => vertex.normal = [values[0], values[1], values[2]],
            Field::Uv => vertex.uv = [values[0], values[1]],
            Field::Uv1 => vertex.uv1 = [values[0], values[1]],
            Field::Uv2 => vertex.uv2 = [values[0], values[1]],
            Field::Tangent => vertex.tangent = [values[0], values[1], values[2]],
            // A fixed color is a fraction (0 to 1).
            Field::Color => vertex.color = values.map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8),
            Field::BoneIndex => raw_bones = values.map(|v| v as u16),
            // The weights are fractions, and there are three of them: the fourth number only fills the place.
            Field::BoneWeight => vertex.weights = [values[0], values[1], values[2], 0.0],
            Field::Position | Field::Other => {}
        }
    }
    for (format, kind) in slots.iter().zip(kinds) {
        let mut values = [0f32; 4];
        for (component, value) in values.iter_mut().enumerate().take(format.count.min(4)) {
            let place = at + component * format.size() / format.count;
            *value = match format.kind {
                3 => file.f32(place)?,
                2 => file.u16(place)? as i16 as f32,
                1 => *file.data.get(place).ok_or("A vertex is outside the file.")? as f32,
                _ => *file.data.get(place).ok_or("A vertex is outside the file.")? as i8 as f32,
            };
        }
        at += format.size();
        match kind {
            Field::Position => vertex.position = [values[0], values[1], values[2]],
            Field::Normal => vertex.normal = [values[0], values[1], values[2]],
            Field::Uv => vertex.uv = [values[0], values[1]],
            Field::Uv1 => vertex.uv1 = [values[0], values[1]],
            Field::Uv2 => vertex.uv2 = [values[0], values[1]],
            Field::Tangent => vertex.tangent = [values[0], values[1], values[2]],
            Field::Other => {}
            Field::Color => vertex.color = [values[0] as u8, values[1] as u8, values[2] as u8, values[3] as u8],
            Field::BoneIndex => raw_bones = [values[0] as u16, values[1] as u16, values[2] as u16, values[3] as u16],
            Field::BoneWeight => vertex.weights = [values[0] / 100.0, values[1] / 100.0, values[2] / 100.0, values[3] / 100.0],
        }
    }
    vertex.rest = [vertex.normal, vertex.tangent];
    let has = |field: Field| kinds.contains(&field) || fixed.iter().any(|&(kind, _)| kind == field);
    let (has_index, has_weight) = (has(Field::BoneIndex), has(Field::BoneWeight));
    match (has_index, has_weight) {
        // The bones are the bones of the part, in order, and the vertex gives their weights.
        (false, true) => raw_bones = [0, 1, 2, 3],
        // The vertex names one bone.
        (true, false) => vertex.weights = [1.0, 0.0, 0.0, 0.0],
        _ => {}
    }
    for k in 0..4 {
        vertex.bones[k] = palette.get(raw_bones[k] as usize).copied().unwrap_or(0);
    }
    if !has_index && !has_weight {
        vertex.weights = [1.0, 0.0, 0.0, 0.0];
        vertex.bones = [palette.first().copied().unwrap_or(0), 0, 0, 0];
    }
    Ok(vertex)
}

/// The size in bytes of a picture of the graphics chip: the format, then its width and height.
pub fn texture_size(format: u32, width: usize, height: usize) -> usize {
    let pixels = width * height;
    match format {
        0 => pixels * 4,
        1 => pixels * 3,
        2..=6 => pixels * 2,
        7..=9 => pixels,
        0xa..=0xc => pixels / 2,
        _ => pixels,
    }
}

/// The pictures of a model file, decoded. A picture with a format that is not known is left out.
pub fn parse_textures(data: &[u8]) -> Result<Vec<Texture>, String> {
    let file = File::new(data)?;
    let table = file.content + file.u32(file.content + 36)? as usize;
    let count = file.u32(file.content + 40)? as usize;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let description = file.content + file.u32(table + 4 * i)? as usize;
        let list = file.u32(description)? as usize;
        let words = file.words(list, file.u32(description + 4)? as usize)?;
        let registers = registers(&words);
        let (Some(&(dimension, _)), Some(&(address, word)), Some(&(kind, _))) = (registers.get(&0x82), registers.get(&0x85), registers.get(&0x8e)) else { continue };
        let (width, height) = ((dimension >> 16) as usize, (dimension & 0xffff) as usize);
        let format = kind & 0xf;
        let start = file.raw_block(list + 4 * word) + address as usize;
        let Some(bytes) = file.data.get(start..start + texture_size(format, width, height)) else { continue };
        if let Some(rgba) = decode_texture(format, width, height, bytes) {
            out.push(Texture { name: file.name(file.u32(description + 28)?), width, height, rgba });
        }
    }
    Ok(out)
}

/// Where the pixels of each picture of a model file are: the name, the first byte, the number of bytes, the size in pixels
/// and the format.
pub fn texture_places(data: &[u8]) -> Result<Vec<(String, usize, usize, usize, usize, u32)>, String> {
    let file = File::new(data)?;
    let table = file.content + file.u32(file.content + 36)? as usize;
    let count = file.u32(file.content + 40)? as usize;
    let mut out = Vec::new();
    for i in 0..count.min(512) {
        let description = file.content + file.u32(table + 4 * i)? as usize;
        let name = file.name(file.u32(description + 28)?);
        let Ok((start, format, width, height)) = find_texture(data, &name) else { continue };
        out.push((name, start, texture_size(format, width, height), width, height, format));
    }
    Ok(out)
}

/// The place, the format and the size of a picture of a model file, by its name.
fn find_texture(data: &[u8], name: &str) -> Result<(usize, u32, usize, usize), String> {
    let file = File::new(data)?;
    let table = file.content + file.u32(file.content + 36)? as usize;
    let count = file.u32(file.content + 40)? as usize;
    for i in 0..count {
        let description = file.content + file.u32(table + 4 * i)? as usize;
        if file.name(file.u32(description + 28)?) != name {
            continue;
        }
        let list = file.u32(description)? as usize;
        let words = file.words(list, file.u32(description + 4)? as usize)?;
        let registers = registers(&words);
        let (Some(&(dimension, _)), Some(&(address, word)), Some(&(kind, _))) = (registers.get(&0x82), registers.get(&0x85), registers.get(&0x8e)) else {
            return Err(format!("The picture {name} has no description."));
        };
        return Ok((file.raw_block(list + 4 * word) + address as usize, kind & 0xf, (dimension >> 16) as usize, (dimension & 0xffff) as usize));
    }
    Err(format!("The model file has no picture named {name}."))
}

/// Gives the bytes of a model file where a picture has new pixels. The picture keeps its size and its format, so the file keeps its size and
/// every other byte: `rgba` has `width` × `height` pixels, the first row at the top. The error tells the size that the picture has.
pub fn replace_texture(data: &[u8], name: &str, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let (start, format, width, height) = find_texture(data, name)?;
    if rgba.len() != width * height * 4 {
        return Err(format!("The picture {name} has {width} × {height} pixels: the new picture must have the same size."));
    }
    let bytes = encode_texture(format, width, height, rgba).ok_or_else(|| format!("The format {format} of the picture {name} cannot be written."))?;
    let mut out = data.to_vec();
    out.get_mut(start..start + bytes.len()).ok_or("The picture is outside of the file.")?.copy_from_slice(&bytes);
    Ok(out)
}

/// Gives the bytes of a model file where a picture has again the bytes that it has in another copy of the same file, so the
/// picture comes back without a loss.
pub fn copy_texture(data: &[u8], from: &[u8], name: &str) -> Result<Vec<u8>, String> {
    let (start, format, width, height) = find_texture(data, name)?;
    let (source, from_format, from_width, from_height) = find_texture(from, name)?;
    if (format, width, height) != (from_format, from_width, from_height) {
        return Err(format!("The picture {name} is not the same in the two files."));
    }
    let size = texture_size(format, width, height);
    let bytes = from.get(source..source + size).ok_or("The picture is outside of the file.")?;
    let mut out = data.to_vec();
    out.get_mut(start..start + size).ok_or("The picture is outside of the file.")?.copy_from_slice(bytes);
    Ok(out)
}

/// Decodes a block of 4 × 4 pixels of ETC1, row after row.
fn etc1_block(block: u64) -> [[u8; 3]; 16] {
    let mut out = [[0u8; 3]; 16];
    crate::clim::etc1_block(u64::MAX, block, |x, y, rgba| out[y * 4 + x] = [rgba[0], rgba[1], rgba[2]]);
    out
}

/// A value of `bits` bits as a byte.
fn expand(value: u32, bits: u32) -> u8 {
    (value * 255 / ((1u32 << bits) - 1)) as u8
}

/// Decodes a picture of the graphics chip to RGBA, with the first row at the top. The chip stores a picture in tiles
/// of 8 × 8 pixels, with the first row of tiles at the bottom. `None` for a format that is not known.
pub fn decode_texture(format: u32, width: usize, height: usize, data: &[u8]) -> Option<Vec<u8>> {
    if width == 0 || height == 0 || width % 8 != 0 || height % 8 != 0 || data.len() < texture_size(format, width, height) {
        return None;
    }
    let mut out = vec![0u8; width * height * 4];
    let mut put = |x: usize, y: usize, rgba: [u8; 4]| {
        let at = ((height - 1 - y) * width + x) * 4;
        out[at..at + 4].copy_from_slice(&rgba);
    };
    let (tiles_x, tiles_y) = (width / 8, height / 8);
    let mut at = 0;
    match format {
        0xc | 0xd => {
            let block_size = if format == 0xc { 8 } else { 16 };
            for ty in 0..tiles_y {
                for tx in 0..tiles_x {
                    for n in 0..4 {
                        let chunk = &data[at..at + block_size];
                        at += block_size;
                        let colors = etc1_block(u64::from_le_bytes(chunk[block_size - 8..].try_into().ok()?));
                        let alpha = if format == 0xd { u64::from_le_bytes(chunk[..8].try_into().ok()?) } else { 0 };
                        for py in 0..4 {
                            for px in 0..4 {
                                let c = colors[py * 4 + px];
                                let a = if format == 0xd { expand(((alpha >> (4 * (px * 4 + py))) & 15) as u32, 4) } else { 255 };
                                put(tx * 8 + (n & 1) * 4 + px, ty * 8 + (n >> 1) * 4 + py, [c[0], c[1], c[2], a]);
                            }
                        }
                    }
                }
            }
        }
        _ => {
            let mut nibble = false;
            for ty in 0..tiles_y {
                for tx in 0..tiles_x {
                    for n in 0..64 {
                        let (x, y) = crate::clim::morton_position(n);
                        let rgba = match format {
                            0 => {
                                let p = &data[at..at + 4];
                                at += 4;
                                [p[3], p[2], p[1], p[0]]
                            }
                            1 => {
                                let p = &data[at..at + 3];
                                at += 3;
                                [p[2], p[1], p[0], 255]
                            }
                            2..=4 => {
                                let v = u16::from_le_bytes([data[at], data[at + 1]]) as u32;
                                at += 2;
                                match format {
                                    2 => [expand(v >> 11, 5), expand((v >> 6) & 31, 5), expand((v >> 1) & 31, 5), if v & 1 == 1 { 255 } else { 0 }],
                                    3 => [expand(v >> 11, 5), expand((v >> 5) & 63, 6), expand(v & 31, 5), 255],
                                    _ => [expand(v >> 12, 4), expand((v >> 8) & 15, 4), expand((v >> 4) & 15, 4), expand(v & 15, 4)],
                                }
                            }
                            5 => {
                                let (a, l) = (data[at], data[at + 1]);
                                at += 2;
                                [l, l, l, a]
                            }
                            7 => {
                                at += 1;
                                [data[at - 1], data[at - 1], data[at - 1], 255]
                            }
                            8 => {
                                at += 1;
                                [255, 255, 255, data[at - 1]]
                            }
                            9 => {
                                let v = data[at];
                                at += 1;
                                let (l, a) = (expand((v >> 4) as u32, 4), expand((v & 15) as u32, 4));
                                [l, l, l, a]
                            }
                            0xa | 0xb => {
                                let byte = data[at];
                                let v = if nibble { byte >> 4 } else { byte & 15 };
                                if nibble {
                                    at += 1;
                                }
                                nibble = !nibble;
                                let e = expand(v as u32, 4);
                                if format == 0xa { [e, e, e, 255] } else { [255, 255, 255, e] }
                            }
                            _ => return None,
                        };
                        put(tx * 8 + x, ty * 8 + y, rgba);
                    }
                }
            }
        }
    }
    Some(out)
}

/// A value of 0 to 255 as a number of `bits` bits.
fn reduce(value: u8, bits: u32) -> u32 {
    let max = (1u32 << bits) - 1;
    (u32::from(value) * max + 127) / 255
}

/// The light of a color.
fn light(rgba: &[u8]) -> u8 {
    ((u32::from(rgba[0]) * 299 + u32::from(rgba[1]) * 587 + u32::from(rgba[2]) * 114 + 500) / 1000) as u8
}

/// Writes a block of 4 x 4 pixels as ETC1 (8 bytes): the best of the two directions and of the two ways to write the colors. `pixels` has the
/// color of the pixel (x, y) at the place y * 4 + x.
pub(crate) fn etc1_encode_block(pixels: &[[u8; 3]; 16]) -> u64 {
    let mut best = (u64::MAX, 0u64);
    for flipped in [false, true] {
        let half_of = |x: usize, y: usize| usize::from(if flipped { y >= 2 } else { x >= 2 });
        let mut average = [[0u32; 3]; 2];
        for y in 0..4 {
            for x in 0..4 {
                for c in 0..3 {
                    average[half_of(x, y)][c] += u32::from(pixels[y * 4 + x][c]);
                }
            }
        }
        for half in &mut average {
            for c in half.iter_mut() {
                *c = (*c + 4) / 8;
            }
        }
        for differential in [false, true] {
            let mut codes = [[0i32; 3]; 2];
            let mut bases = [[0i32; 3]; 2];
            for c in 0..3 {
                if differential {
                    let first = reduce(average[0][c] as u8, 5) as i32;
                    let second = (reduce(average[1][c] as u8, 5) as i32).clamp(first - 4, first + 3).clamp(0, 31);
                    codes[0][c] = first;
                    codes[1][c] = second;
                    bases[0][c] = first << 3 | first >> 2;
                    bases[1][c] = second << 3 | second >> 2;
                } else {
                    let (first, second) = (reduce(average[0][c] as u8, 4) as i32, reduce(average[1][c] as u8, 4) as i32);
                    codes[0][c] = first;
                    codes[1][c] = second;
                    bases[0][c] = first * 17;
                    bases[1][c] = second * 17;
                }
            }
            if differential && (0..3).any(|c| !(-4..=3).contains(&(codes[1][c] - codes[0][c]))) {
                continue;
            }
            // For each half, the table and the choice of each pixel that give the least error.
            let mut tables = [0usize; 2];
            let mut choices = [0u8; 16];
            let mut total = 0u64;
            for half in 0..2 {
                let mut half_best = (u64::MAX, 0usize, [0u8; 16]);
                for (table, modifiers) in crate::clim::ETC1_MODIFIERS.iter().enumerate() {
                    let mut error = 0u64;
                    let mut picked = [0u8; 16];
                    for y in 0..4 {
                        for x in 0..4 {
                            if half_of(x, y) != half {
                                continue;
                            }
                            let pixel = pixels[y * 4 + x];
                            let mut pixel_best = (u64::MAX, 0u8);
                            for choice in 0..4u8 {
                                let modifier = modifiers[(choice & 1) as usize] * if choice & 2 != 0 { -1 } else { 1 };
                                let e: u64 = (0..3).map(|c| (((bases[half][c] + modifier).clamp(0, 255) - i32::from(pixel[c])).pow(2)) as u64).sum();
                                if e < pixel_best.0 {
                                    pixel_best = (e, choice);
                                }
                            }
                            error += pixel_best.0;
                            picked[y * 4 + x] = pixel_best.1;
                        }
                    }
                    if error < half_best.0 {
                        half_best = (error, table, picked);
                    }
                }
                total += half_best.0;
                tables[half] = half_best.1;
                for y in 0..4 {
                    for x in 0..4 {
                        if half_of(x, y) == half {
                            choices[y * 4 + x] = half_best.2[y * 4 + x];
                        }
                    }
                }
            }
            if total >= best.0 {
                continue;
            }
            let mut word = 0u64;
            for c in 0..3 {
                if differential {
                    let shift = 59 - c * 8;
                    word |= (codes[0][c] as u64) << shift;
                    word |= ((codes[1][c] - codes[0][c]) as u64 & 7) << (shift - 3);
                } else {
                    let shift = 60 - c * 8;
                    word |= (codes[0][c] as u64) << shift;
                    word |= (codes[1][c] as u64) << (shift - 4);
                }
            }
            word |= (tables[0] as u64) << 37 | (tables[1] as u64) << 34;
            word |= u64::from(differential) << 33 | u64::from(flipped) << 32;
            for y in 0..4 {
                for x in 0..4 {
                    let (bit, choice) = (x * 4 + y, choices[y * 4 + x]);
                    word |= u64::from(choice & 1) << bit | u64::from(choice >> 1) << (16 + bit);
                }
            }
            best = (total, word);
        }
    }
    best.1
}

/// A compressed picture (ETC1, or ETC1A4 with `alpha`) two times smaller on each side. Each side of the result has to be a
/// multiple of 8. None when the data is too short.
pub fn halve_etc1(alpha: bool, width: usize, height: usize, data: &[u8]) -> Option<Vec<u8>> {
    let (small_width, small_height) = (width / 2, height / 2);
    if small_width % 8 != 0 || small_height % 8 != 0 {
        return None;
    }
    let pixels = decode_texture(if alpha { 0xD } else { 0xC }, width, height, data)?;
    // The decoded picture has its lines in the opposite order of the data.
    let average = |x: usize, y: usize| -> [u8; 4] {
        let line = height - 2 - 2 * y;
        std::array::from_fn(|c| {
            let sum: u32 = [(0, 0), (1, 0), (0, 1), (1, 1)].iter().map(|&(dx, dy)| u32::from(pixels[((line + dy) * width + 2 * x + dx) * 4 + c])).sum();
            ((sum + 2) / 4) as u8
        })
    };
    let mut out = Vec::new();
    for tile_y in (0..small_height).step_by(8) {
        for tile_x in (0..small_width).step_by(8) {
            for block in 0..4 {
                let (left, top) = (tile_x + (block & 1) * 4, tile_y + (block >> 1) * 4);
                let (mut colors, mut levels) = ([[0u8; 3]; 16], 0u64);
                for py in 0..4 {
                    for px in 0..4 {
                        let pixel = average(left + px, top + py);
                        colors[py * 4 + px] = [pixel[0], pixel[1], pixel[2]];
                        levels |= u64::from(pixel[3] >> 4) << (4 * (px * 4 + py));
                    }
                }
                if alpha {
                    out.extend_from_slice(&levels.to_le_bytes());
                }
                out.extend_from_slice(&etc1_encode_block(&colors).to_le_bytes());
            }
        }
    }
    Some(out)
}

/// Writes a picture in a format of the graphics chip: the inverse of [`decode_texture`]. `rgba` has the first row at the top. `None` for a
/// format that is not known (the HILO format) or a size that is not a multiple of 8.
pub fn encode_texture(format: u32, width: usize, height: usize, rgba: &[u8]) -> Option<Vec<u8>> {
    if width == 0 || height == 0 || width % 8 != 0 || height % 8 != 0 || rgba.len() < width * height * 4 || format == 6 || format > 13 {
        return None;
    }
    let pixel = |x: usize, y: usize| -> &[u8] {
        let at = ((height - 1 - y) * width + x) * 4;
        &rgba[at..at + 4]
    };
    let mut out = Vec::with_capacity(texture_size(format, width, height));
    let (tiles_x, tiles_y) = (width / 8, height / 8);
    if format == 0xc || format == 0xd {
        for ty in 0..tiles_y {
            for tx in 0..tiles_x {
                for n in 0..4 {
                    let (mut colors, mut alpha) = ([[0u8; 3]; 16], 0u64);
                    for py in 0..4 {
                        for px in 0..4 {
                            let p = pixel(tx * 8 + (n & 1) * 4 + px, ty * 8 + (n >> 1) * 4 + py);
                            colors[py * 4 + px] = [p[0], p[1], p[2]];
                            alpha |= u64::from(reduce(p[3], 4)) << (4 * (px * 4 + py));
                        }
                    }
                    if format == 0xd {
                        out.extend_from_slice(&alpha.to_le_bytes());
                    }
                    out.extend_from_slice(&etc1_encode_block(&colors).to_le_bytes());
                }
            }
        }
        return Some(out);
    }
    let mut half: Option<u8> = None;
    for ty in 0..tiles_y {
        for tx in 0..tiles_x {
            for n in 0..64 {
                let (x, y) = crate::clim::morton_position(n);
                let p = pixel(tx * 8 + x, ty * 8 + y);
                match format {
                    0 => out.extend_from_slice(&[p[3], p[2], p[1], p[0]]),
                    1 => out.extend_from_slice(&[p[2], p[1], p[0]]),
                    2 => out.extend_from_slice(&((reduce(p[0], 5) << 11 | reduce(p[1], 5) << 6 | reduce(p[2], 5) << 1 | u32::from(p[3] >= 128)) as u16).to_le_bytes()),
                    3 => out.extend_from_slice(&((reduce(p[0], 5) << 11 | reduce(p[1], 6) << 5 | reduce(p[2], 5)) as u16).to_le_bytes()),
                    4 => out.extend_from_slice(&((reduce(p[0], 4) << 12 | reduce(p[1], 4) << 8 | reduce(p[2], 4) << 4 | reduce(p[3], 4)) as u16).to_le_bytes()),
                    5 => out.extend_from_slice(&[p[3], light(p)]),
                    7 => out.push(light(p)),
                    8 => out.push(p[3]),
                    9 => out.push((reduce(light(p), 4) << 4 | reduce(p[3], 4)) as u8),
                    0xa | 0xb => {
                        let value = if format == 0xa { reduce(light(p), 4) } else { reduce(p[3], 4) } as u8;
                        match half.take() {
                            None => half = Some(value),
                            Some(low) => out.push(low | value << 4),
                        }
                    }
                    _ => return None,
                }
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod halve_test {
    use super::*;

    #[test]
    fn a_smaller_picture_keeps_its_places() {
        // A picture of 32 x 32 with one colour for each half of the data: it stays in the same half.
        let block = |value: u8| etc1_encode_block(&[[value; 3]; 16]).to_le_bytes();
        let data: Vec<u8> = (0..64).flat_map(|i| block(if i < 32 { 0 } else { 255 })).collect();
        let small = halve_etc1(false, 32, 32, &data).unwrap();
        assert_eq!(small.len(), 16 * 8);
        let (before, after) = (decode_texture(0xC, 32, 32, &data).unwrap(), decode_texture(0xC, 16, 16, &small).unwrap());
        assert_eq!((before[0] > 128, before[31 * 32 * 4] > 128), (after[0] > 128, after[15 * 16 * 4] > 128));
        assert!(after[0].abs_diff(after[15 * 16 * 4]) > 200);
    }
}

#[cfg(test)]
mod test {
    /// With a dump of X or Y: the pictures of the body of Charizard are repeated as in the other games (in a mirror from
    /// left to right), from the blocks that the older files keep in the material.
    #[test]
    fn an_older_model_says_how_its_pictures_repeat() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = crate::Dump::open(&root).unwrap();
        let archive = crate::Garc::open(&dump.archive(8)).unwrap();
        let list = archive.first_file(0).unwrap();
        let first = crate::game::Game::model_file(usize::from(u16::from_le_bytes([list[20], list[21]])));
        let pack = archive.first_file_decompressed(first).unwrap();
        let model = super::parse_model(crate::bundle::split(&pack).unwrap().1[0]).unwrap();
        let body = &model.materials[0];
        assert!(body.texture.starts_with("pm0006_00_BodyA"), "{}", body.texture);
        assert_eq!((body.texture_wrap, body.units[0].wrap), ([3, 2], [3, 2]));
    }

    use super::*;

    #[test]
    fn the_attributes_of_a_vertex_are_named_by_the_file() {
        let float3 = Format { kind: 3, count: 3 };
        let bytes4 = Format { kind: 1, count: 4 };
        assert_eq!(fields(&[0, 1, 4, 2]), [Field::Position, Field::Normal, Field::Uv, Field::Tangent]);
        assert_eq!(fields(&[3, 7, 8, 9]), [Field::Color, Field::BoneIndex, Field::BoneWeight, Field::Other]);
        assert_eq!((float3.size(), bytes4.size()), (12, 4));
    }

    #[test]
    fn a_register_list_gives_values_and_places() {
        // A value for the register 0x201 and one more for the next register (the header says 1 more and consecutive),
        // a word of padding, then one value for 0x204.
        let words = [10, 0x8010_0201, 11, 0, 20, 0x0000_0204];
        let found = registers(&words);
        assert_eq!(found[&0x201], (10, 0));
        assert_eq!(found[&0x202], (11, 2));
        assert_eq!(found[&0x204], (20, 4));
        assert!(!found.contains_key(&0x203));
    }

    #[test]
    fn a_picture_is_decoded_from_tiles() {
        // A picture of 8 × 8 pixels in format 7 (one byte of light for each pixel): the first byte is the bottom left.
        let mut data = vec![0u8; 64];
        data[0] = 200;
        let rgba = decode_texture(7, 8, 8, &data).unwrap();
        assert_eq!(&rgba[(7 * 8) * 4..][..4], &[200, 200, 200, 255]);
        assert_eq!(&rgba[..4], &[0, 0, 0, 255]);
        assert!(decode_texture(7, 7, 8, &data).is_none());
        assert!(decode_texture(99, 8, 8, &data).is_none());
        assert!(decode_texture(7, 8, 8, &data[..10]).is_none());
    }

    /// A picture written in each format and decoded again is the picture that the format can hold: writing it again gives the same bytes.
    #[test]
    fn a_picture_is_written_in_each_format_and_read_back() {
        let (width, height) = (16usize, 8usize);
        let rgba: Vec<u8> = (0..width * height).flat_map(|n| [(n * 7 % 256) as u8, (n * 13 % 256) as u8, (n * 29 % 256) as u8, if n % 5 == 0 { 40 } else { 255 }]).collect();
        for format in [0u32, 1, 2, 3, 4, 5, 7, 8, 9, 10, 11, 12, 13] {
            let bytes = encode_texture(format, width, height, &rgba).unwrap_or_else(|| panic!("format {format}"));
            assert_eq!(bytes.len(), texture_size(format, width, height), "format {format}");
            let decoded = decode_texture(format, width, height, &bytes).unwrap();
            if format < 12 {
                let again = encode_texture(format, width, height, &decoded).unwrap();
                assert_eq!(again, bytes, "format {format}: the picture that the format holds is stable");
            }
        }
        // ETC1 keeps a smooth picture close to what it was.
        let smooth: Vec<u8> = (0..width * height).flat_map(|n| { let (x, y) = (n % width, n / width); [(x * 14) as u8, (y * 30) as u8, (x * 7 + y * 9) as u8, 255] }).collect();
        for format in [12u32, 13] {
            let bytes = encode_texture(format, width, height, &smooth).unwrap();
            let decoded = decode_texture(format, width, height, &bytes).unwrap();
            let error: u32 = decoded.chunks(4).zip(smooth.chunks(4)).map(|(a, b)| (0..3).map(|c| u32::from(a[c].abs_diff(b[c]))).sum::<u32>()).sum();
            assert!(error as usize / (width * height * 3) < 12, "format {format}: mean error {}", error as usize / (width * height * 3));
        }
        // The format of 8 bits for each channel keeps the picture as it is.
        let bytes = encode_texture(0, width, height, &rgba).unwrap();
        assert_eq!(decode_texture(0, width, height, &bytes).unwrap(), rgba);
        assert!(encode_texture(6, 8, 8, &[0; 256]).is_none());
        assert!(encode_texture(7, 7, 8, &[0; 256]).is_none());
    }

    /// With the dump (`GEN6_DUMP`): the models of the game are already as the engine wants them, and a model with the
    /// booleans of the vertex shader that do not follow its texture units (`GEN6_CONVERTED_MODEL`: a pack of model files made by a
    /// converter) is changed once, keeps its geometry, and is then stable.
    #[test]
    fn the_fields_of_the_engine_are_the_ones_of_the_game() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = crate::Dump::open(&root).unwrap();
        let archive = crate::Garc::open(&dump.archive(8)).unwrap();
        // The model of every slot of the game.
        let mut checked = 0;
        for id in (3..archive.file_count()).step_by(8) {
            let Some(pack) = archive.first_file_decompressed(id) else { continue };
            if pack.get(..2) != Some(b"PC") {
                continue;
            }
            assert!(normalize_pack_for_engine(&pack).unwrap().is_none(), "the file {id} of the game stays as it is");
            checked += 1;
        }
        assert!(checked > 700, "{checked} models");
        let Ok(path) = std::env::var("GEN6_CONVERTED_MODEL") else { return };
        let bytes = std::fs::read(path).unwrap();
        let pack = &bytes[4..];
        let fixed = normalize_pack_for_engine(pack).unwrap().expect("the converted model changes");
        let (before, after) = (crate::bundle::split(pack).unwrap().1, crate::bundle::split(&fixed).unwrap().1);
        // The lists of commands are on 16 bytes and are a multiple of 16 bytes: a second pass has nothing to move.
        for part in &after {
            if part.get(..4) == Some(b"BCH\0") {
                assert!(align_command_lists(part).unwrap().is_none(), "the lists of commands are aligned");
            }
        }
        let (a, b) = (parse_model(before[0]).unwrap(), parse_model(after[0]).unwrap());
        assert_eq!(a.meshes.len(), b.meshes.len());
        for (x, y) in a.meshes.iter().zip(&b.meshes) {
            assert_eq!(x.triangles, y.triangles);
            assert_eq!(x.vertices.len(), y.vertices.len());
        }
        assert!(normalize_pack_for_engine(&fixed).unwrap().is_none(), "a second pass changes nothing");
    }

    /// A model file with one picture of 8 × 8 pixels of 4 bits, whose address is 0 and has the kind `kind` in the table of
    /// places. The first block of raw data is black and the second one is white.
    fn one_picture(kind: u32) -> Vec<u8> {
        const CONTENT: usize = 0x40;
        const STRINGS: usize = 0xc0;
        const COMMANDS: usize = 0xd0;
        const RAW: usize = 0x100;
        const SECOND: usize = 0x120;
        const TABLE: usize = 0x140;
        let mut data = vec![0u8; TABLE + 4];
        data[..4].copy_from_slice(b"BCH\0");
        // The version of the files of Omega Ruby and Alpha Sapphire: the older files have their fields in other places.
        data[4] = 0x21;
        let mut set = |at: usize, value: u32| data[at..at + 4].copy_from_slice(&value.to_le_bytes());
        for (at, value) in [(8, CONTENT), (12, STRINGS), (16, COMMANDS), (20, RAW), (24, SECOND), (28, TABLE), (52, 4)] {
            set(at, value as u32);
        }
        // The table of the pictures (one entry) and the description of the picture: its list of commands has 6 words.
        set(CONTENT + 36, 0x30);
        set(CONTENT + 40, 1);
        set(CONTENT + 0x30, 0x40);
        set(CONTENT + 0x40, 0);
        set(CONTENT + 0x44, 6);
        set(CONTENT + 0x40 + 28, 0);
        // The size, the address and the format (10: 4 bits of light).
        for (k, word) in [0x0008_0008u32, 0x000f_0082, 0, 0x000f_0085, 10, 0x000f_008e].into_iter().enumerate() {
            set(COMMANDS + 4 * k, word);
        }
        set(TABLE, kind << 25 | 2);
        data[STRINGS..STRINGS + 5].copy_from_slice(b"Fire\0");
        data[SECOND..SECOND + 32].fill(0xff);
        data
    }

    #[test]
    fn a_picture_is_read_from_the_block_that_the_table_names() {
        let light = |kind| parse_textures(&one_picture(kind)).unwrap()[0].rgba[0];
        assert_eq!(light(0x25), 0, "the first block of raw data");
        assert_eq!(light(0x2a), 255, "the second block of raw data");
        // A new picture is written where the old one is read.
        let changed = replace_texture(&one_picture(0x2a), "Fire", &[0; 8 * 8 * 4]).unwrap();
        assert_eq!(parse_textures(&changed).unwrap()[0].rgba[0], 0);
        assert_eq!(&changed[0x100..0x120], &one_picture(0x2a)[0x100..0x120], "the first block stays");
    }

    /// With the dump of the game: the flames of Charizard are shapes (black and white), not a plain white picture.
    #[test]
    fn the_flames_of_the_dump_are_read() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = crate::Dump::open(&root).unwrap();
        let garc = crate::Garc::open(&dump.archive(8)).unwrap();
        let list = garc.first_file(0).unwrap();
        let first = usize::from(u16::from_le_bytes([list[20], list[21]]));
        let first = crate::game::Game::model_file(first);
        let bytes = crate::lz::decompress(garc.first_file(first + 2).unwrap()).unwrap();
        let part = crate::Bundle::parse(bytes).unwrap().resource(0).unwrap().to_vec();
        let textures = parse_textures(&part).unwrap();
        let flame = textures.iter().find(|t| t.name.ends_with("FireCoreA1")).expect("the flame of Charizard");
        let mean = flame.rgba.chunks(4).map(|p| u64::from(p[0])).sum::<u64>() / (flame.width * flame.height) as u64;
        assert!((60..200).contains(&mean), "the mean light of the flame is {mean}");
    }

    /// With the dump of the game: every vertex has a normal and weights that make 1, also with fixed attributes (Mega Pinsir has
    /// fixed normals).
    #[test]
    fn the_fixed_attributes_of_the_dump_are_read() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = crate::Dump::open(&root).unwrap();
        let garc = crate::Garc::open(&dump.archive(8)).unwrap();
        let list = garc.first_file(0).unwrap();
        let (mut vertices, mut see_through) = (0, 0);
        for species in 1..=721usize {
            let entry = &list[(species - 1) * 4..species * 4];
            let first = u16::from_le_bytes([entry[0], entry[1]]) as usize;
            for slot in 0..entry[2] as usize {
                let bytes = crate::lz::decompress(garc.first_file(crate::game::Game::model_file(first + slot)).unwrap()).unwrap();
                let part = crate::Bundle::parse(bytes).unwrap().resource(0).unwrap().to_vec();
                let Ok(model) = parse_model(&part) else { continue };
                for v in model.meshes.iter().flat_map(|m| &m.vertices) {
                    let length = v.normal.iter().map(|n| n * n).sum::<f32>().sqrt();
                    assert!((length - 1.0).abs() < 0.05, "species {species} slot {slot}: a normal of length {length}");
                    let total: f32 = v.weights.iter().sum();
                    assert!((total - 1.0).abs() < 0.03, "species {species} slot {slot}: weights {:?}", v.weights);
                    see_through += usize::from(v.color[3] < 250);
                    vertices += 1;
                }
            }
        }
        assert!(vertices > 1_000_000 && see_through > 0, "{vertices} vertices");
    }

    #[test]
    fn a_file_that_is_not_a_model_is_refused() {
        assert!(parse_model(b"nope").is_err());
        assert!(parse_textures(&[0; 40]).is_err());
    }
}
