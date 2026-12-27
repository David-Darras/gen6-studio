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

//! A whole model of Ultra Sun and Ultra Moon written as a model of Omega Ruby and Alpha Sapphire: the meshes with their vertices and
//! triangles, the skeleton, the materials, the pictures, the motions and the settings.
//!
//! The two games drive the same graphics chip: the vertex and index buffers go as they are, and the color steps of a material are the
//! same registers.

use crate::convert::Templates;
use crate::gen7::{animation, joints, motion_pack, BATTLE_FILE, FILES_PER_MODEL, REFRESH_FILE};
use crate::gen7_anims;
use crate::geometry::Face;
use crate::model::{write_model_file_with, Layout, MaterialSpec, MeshSpec, ModelSpec, Unit};
use crate::template::Template;
use crate::texture::Texture;
use std::collections::{BTreeMap, HashMap};

/// The places of the files among the 9 files of a model of the source.
const MODEL_FILE: usize = 0;
const PICTURE_FILE: usize = 1;
const SHINY_FILE: usize = 2;
const ZONE_FILE: usize = 3;
/// The first bytes of a motion of the source.
const MOTION_START: [u8; 4] = [0, 0, 6, 0];
/// The slot of the second motion pack that holds the animation that always runs.
const ALWAYS_SLOT: usize = 33;
/// The entries of the pack of the eyes and the mouth.
const EXPRESSION_ENTRIES: usize = 31;
const SETTINGS_FILE: usize = 8;
/// The most that the pictures of a model weigh, close to the biggest models of the game.
const PICTURE_BUDGET: usize = 1664 * 1024;

/// The files of a model of Omega Ruby and Alpha Sapphire that the source does not give: they come from a model of that game.
pub struct Borrowed<'a> {
    /// The battle motion pack and the Pokémon-Amie motion pack.
    pub battle: &'a [u8],
    pub amie: &'a [u8],
}

fn cut() -> String {
    "A file of a model of Ultra Sun and Ultra Moon is cut.".to_string()
}

fn bytes(data: &[u8], at: usize, length: usize) -> Result<&[u8], String> {
    at.checked_add(length).and_then(|end| data.get(at..end)).ok_or_else(cut)
}

fn word(data: &[u8], at: usize) -> Result<u32, String> {
    bytes(data, at, 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn size(data: &[u8], at: usize) -> Result<usize, String> {
    word(data, at).map(|v| v as usize)
}

fn float(data: &[u8], at: usize) -> Result<f32, String> {
    word(data, at).map(f32::from_bits)
}

fn words(data: &[u8], at: usize, length: usize) -> Result<Vec<u32>, String> {
    Ok(bytes(data, at, length & !3)?.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect())
}

/// A text that ends at the first zero byte of a field.
fn fixed_text(data: &[u8], at: usize, length: usize) -> Result<String, String> {
    let field = bytes(data, at, length)?;
    Ok(String::from_utf8_lossy(field.split(|&b| b == 0).next().unwrap_or_default()).into_owned())
}

/// A text with 4 bytes of hash and its length before it. Returns the text and the place after it.
fn hashed_text(data: &[u8], at: usize) -> Result<(String, usize), String> {
    let length = usize::from(bytes(data, at + 4, 1)?[0]);
    let text = bytes(data, at + 5, length)?;
    Ok((String::from_utf8_lossy(text).trim_end_matches('\0').to_string(), at + 5 + length))
}

/// The registers that a list of graphics commands writes, with the first value of each write.
fn registers(commands: &[u32]) -> Vec<(u16, Vec<u32>)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < commands.len() {
        let header = commands[i + 1];
        let extra = (header >> 20 & 0x7FF) as usize;
        let mut values = vec![commands[i]];
        values.extend(commands.iter().skip(i + 2).take(extra));
        out.push(((header & 0xFFFF) as u16, values));
        i += 2 + extra + (extra & 1);
    }
    out
}

/// The hash that the source keeps in place of the name of a table.
fn name_hash(name: &str) -> u32 {
    name.bytes().fold(0x0100_0193, |v: u32, b| v.wrapping_mul(0x0100_0193) ^ u32::from(b))
}

/// The lighting tables that a model file carries after its bones, by the hash of their name. Each is the list of commands that loads
/// it; the game selects the table itself, so the first command of the source is left out.
fn lighting_tables(section: &[u8]) -> Result<HashMap<u32, Vec<u32>>, String> {
    // Four lists of names, the box and the matrix, the block of the user and the bones.
    let at = {
        let mut q = 0;
        for _ in 0..4 {
            q += 4 + 68 * size(section, q)?;
        }
        q += 96;
        q += 16 + size(section, q)? + size(section, q + 4)?;
        let count = size(section, q)?;
        q += 16;
        for _ in 0..count.min(1024) {
            q += 1 + usize::from(bytes(section, q, 1)?[0]);
            q += 1 + usize::from(bytes(section, q, 1)?[0]) + 1 + 36;
        }
        q
    }
    .next_multiple_of(16);
    let mut out = HashMap::new();
    if at + 16 > section.len() {
        return Ok(out);
    }
    let (count, length) = (size(section, at)?, size(section, at + 4)?);
    if count == 0 || count >= 64 || length < 16 || length % 4 != 0 {
        return Ok(out);
    }
    let mut q = at + 16;
    for _ in 0..count {
        let Ok(commands) = words(section, q + 16, length) else { break };
        let hash = word(section, q)?;
        q += 16 + length;
        if commands[1] & 0xFFFF != 0x1C5 || commands[3] & 0xFFFF != 0x1C8 {
            continue;
        }
        let used = 2 + (commands[3] >> 20 & 0x7FF) as usize;
        let Some(body) = commands.get(2..2 + used) else { continue };
        let mut body = body.to_vec();
        body.resize(body.len().next_multiple_of(2), 0);
        body.extend([1, 0x000F_023D]);
        out.insert(hash, body);
    }
    Ok(out)
}

/// The tables that a material reads: the last three words of its tail that are all names of tables of the model.
fn material_tables(c: &[u8], known: &HashMap<u32, Vec<u32>>) -> [u32; 3] {
    let at = |i: usize| word(c, i).unwrap_or(0);
    (0..c.len().saturating_sub(11))
        .step_by(4)
        .rev()
        .map(|i| [at(i), at(i + 4), at(i + 8)])
        .find(|t| t[0] != 0 && t.iter().all(|h| *h == 0 || known.contains_key(h)))
        .unwrap_or_default()
}

/// The sections of a file: the content of each, after a header of 16 bytes (a name of 8 bytes, the length, 4 bytes).
fn sections(data: &[u8]) -> Result<Vec<(Vec<u8>, usize, usize)>, String> {
    let mut at = 16;
    let mut out = Vec::new();
    for _ in 0..size(data, 4)? {
        let name = bytes(data, at, 8)?.split(|&b| b == 0).next().unwrap_or_default().to_vec();
        let length = size(data, at + 8)?;
        out.push((name, at + 16, length));
        at += 16 + length;
    }
    Ok(out)
}

/// A material of the source.
struct Material {
    name: String,
    /// The name of the program that mixes its colors.
    program: String,
    bump: i8,
    /// The constant color that each of the six color steps reads.
    constants: [u8; 6],
    colors: [u32; 12],
    units: BTreeMap<usize, (String, [f64; 5], Unit)>,
    /// Which texture position each unit reads.
    sources: [f64; 4],
    priority: u32,
    layer: u32,
    registers: HashMap<u16, u32>,
    /// The kind of outline: 0 from the normals and the color of the vertices, 1 from the color of the vertices, 2 none.
    edge: u32,
    /// The power and the strength of the light at the rim, then the ones of the shine (the bits of 4 numbers).
    rim: [u32; 4],
    /// The hashes of the names of the lighting tables that the red, the green and the blue reflection read.
    tables: [u32; 3],
}

fn material(c: &[u8]) -> Result<Material, String> {
    let (name, mut at) = hashed_text(c, 0)?;
    for _ in 0..2 {
        at = hashed_text(c, at)?.1;
    }
    let (program, mut at) = hashed_text(c, at)?;
    at += 16;
    let bump = bytes(c, at, 1)?[0] as i8;
    at += 1;
    let mut constants = [0; 6];
    constants.copy_from_slice(bytes(c, at, 6)?);
    at += 7;
    let mut colors = [0; 12];
    for (k, color) in colors.iter_mut().enumerate() {
        *color = word(c, at + 4 * k)?;
    }
    let edge = word(c, at + 48)?;
    let rim = [word(c, at + 64)?, word(c, at + 68)?, word(c, at + 72)?, word(c, at + 76)?];
    at += 48 + 16 + 16 + 4 + 4 + 36 + 4 + 16;
    let count = size(c, at)?;
    at += 4;
    let mut units = BTreeMap::new();
    for _ in 0..count.min(8) {
        let (picture, next) = hashed_text(c, at)?;
        let (unit, mapping) = (usize::from(bytes(c, next, 2)?[0]), bytes(c, next, 2)?[1]);
        let mut place = [0.0; 5];
        for (k, value) in place.iter_mut().enumerate() {
            *value = f64::from(float(c, next + 2 + 4 * k)?);
        }
        let mut sampler = [0; 5];
        for (k, value) in sampler.iter_mut().enumerate() {
            *value = word(c, next + 22 + 4 * k)? as u8;
        }
        let [wrap_u, wrap_v, mag, min, lod] = sampler;
        units.insert(unit, (picture, place, Unit { wrap: (wrap_u, wrap_v), mag, min, lod, border: None, mapping: u32::from(mapping) }));
        at = next + 42;
    }
    at = at.next_multiple_of(16);
    let length = size(c, at)?;
    let (priority, layer) = (word(c, at + 4)?, word(c, at + 12)?);
    at += 4 + 4 * 7;
    let mut sources = [0.0; 4];
    let mut own = HashMap::new();
    let mut index = 0;
    for (register, values) in registers(&words(c, at, length)?) {
        if !(0x2C0..=0x2C8).contains(&register) {
            own.entry(register).or_insert(values[0]);
        }
        let data = match register {
            0x81 | 0x91 | 0x99 => {
                let unit = match register {
                    0x81 => 0,
                    0x91 => 1,
                    _ => 2,
                };
                if let Some((_, _, u)) = units.get_mut(&unit) {
                    u.border = Some(values[0]);
                }
                continue;
            }
            0x2C0 => {
                index = values[0] & 0xFF;
                &values[1..]
            }
            0x2C1..=0x2C8 => &values[..],
            _ => continue,
        };
        for chunk in data.chunks_exact(4) {
            if index == 0 {
                // Sent in the order w, z, y, x.
                sources = std::array::from_fn(|k| f64::from(f32::from_bits(chunk[3 - k])));
            }
            index += 1;
        }
    }
    Ok(Material { name, program, bump, constants, colors, units, sources, priority, layer, registers: own, tables: [0; 3], edge, rim })
}

/// A draw of a mesh of the source.
struct Draw {
    material: String,
    face: Face,
}

struct Mesh {
    name: String,
    low: [f64; 3],
    high: [f64; 3],
    draws: Vec<Draw>,
}

fn mesh(data: &[u8], at: usize) -> Result<Mesh, String> {
    let name = fixed_text(data, at + 4, 64)?;
    let mut bounds = [0.0; 8];
    for (k, value) in bounds.iter_mut().enumerate() {
        *value = f64::from(float(data, at + 72 + 4 * k)?);
    }
    let count = size(data, at + 104)?;
    if count > 256 {
        return Err(cut());
    }
    let mut q = at + 128;
    // For each draw: the commands that set up the vertices, the ones that end them and the ones that draw.
    let mut commands = Vec::with_capacity(count);
    for _ in 0..count {
        let mut blocks: [Vec<u32>; 3] = Default::default();
        for block in &mut blocks {
            let length = size(data, q)?;
            q += 16;
            *block = words(data, q, length)?;
            q += length;
        }
        commands.push(blocks);
    }
    let mut draws = Vec::with_capacity(count);
    let mut sizes = Vec::with_capacity(count);
    for cmds in commands {
        let length = size(data, q + 4)?;
        let material = fixed_text(data, q + 8, length)?;
        q += 8 + length;
        let joint_count = usize::from(bytes(data, q, 1)?[0]).min(31);
        let joints = bytes(data, q + 1, joint_count)?.iter().map(|&j| usize::from(j)).collect();
        q += 32;
        let (vertices, indices, vb, ib) = (size(data, q)?, size(data, q + 4)?, size(data, q + 8)?, size(data, q + 12)?);
        q += 16;
        sizes.push((vb, ib));
        draws.push(Draw { material: material.clone(), face: Face { material, joints, vertices, indices, vb: Vec::new(), ib: Vec::new(), cmds, own_values: false } });
    }
    for (draw, (vb, ib)) in draws.iter_mut().zip(sizes) {
        draw.face.vb = bytes(data, q, vb)?.to_vec();
        q += vb;
        draw.face.ib = bytes(data, q, ib)?.to_vec();
        q += ib;
    }
    // The source can move a draw with more joints than the game.
    let mut fitting = Vec::with_capacity(count);
    for draw in draws {
        fitting.extend(crate::geometry::split_draw(draw.face)?.into_iter().map(|face| Draw { material: draw.material.clone(), face }));
    }
    let (low, high) = ([bounds[0], bounds[1], bounds[2]], [bounds[4], bounds[5], bounds[6]]);
    Ok(Mesh { name, low, high, draws: fitting })
}

/// The box of the vertices of the draws, for a mesh whose box is empty. The position is the first value of a vertex.
fn vertex_box(draws: &[Draw]) -> ([f64; 3], [f64; 3]) {
    let (mut low, mut high) = ([f64::MAX; 3], [f64::MIN; 3]);
    for draw in draws {
        let stride = draw.face.vb.len().checked_div(draw.face.vertices).unwrap_or(0).max(12);
        for vertex in draw.face.vb.chunks_exact(stride) {
            for k in 0..3 {
                let v = f64::from(f32::from_le_bytes([vertex[4 * k], vertex[4 * k + 1], vertex[4 * k + 2], vertex[4 * k + 3]]));
                low[k] = low[k].min(v);
                high[k] = high[k].max(v);
            }
        }
    }
    (low, high)
}

/// The color steps of each program of a pack of programs, by name.
fn programs(pack: &[u8]) -> Result<HashMap<String, Vec<u32>>, String> {
    let mut out = HashMap::new();
    let count = usize::from(u16::from_le_bytes([bytes(pack, 2, 2)?[0], bytes(pack, 2, 2)?[1]]));
    for i in 0..count {
        let start = size(pack, 4 + 4 * i)?;
        if start == 0 || start >= size(pack, 8 + 4 * i)? {
            continue;
        }
        let at = (start + 8).next_multiple_of(16) + 16;
        let name = fixed_text(pack, at, 64)?;
        let at = (at + 72).next_multiple_of(16);
        let length = size(pack, at)?;
        out.insert(name, words(pack, at + 16 + 64, length)?);
    }
    Ok(out)
}

/// The texture of a picture file.
fn texture(data: &[u8]) -> Result<Texture, String> {
    let name = fixed_text(data, 0x28, 64)?;
    let name = name.rsplit_once('.').map_or(name.as_str(), |(stem, _)| stem).to_string();
    let half = |at: usize| -> Result<usize, String> { bytes(data, at, 2).map(|b| usize::from(u16::from_le_bytes([b[0], b[1]]))) };
    let (width, height, kind, mips) = (half(0x68)?, half(0x6A)?, half(0x6C)?, half(0x6E)?);
    let format = match kind {
        2 => 3,
        3 => 1,
        4 => 0,
        21 => 2,
        22 => 4,
        34 => 1,
        35..=43 => kind as u32 - 30,
        other => return Err(format!("A picture has the unknown format {other}.")),
    };
    let bits = [32, 24, 16, 16, 16, 16, 16, 8, 8, 8, 4, 4, 4, 8][format as usize];
    let (mut w, mut h, mut length) = (width, height, 0);
    for _ in 0..mips.max(1) {
        length += w * h * bits / 8;
        (w, h) = ((w / 2).max(8), (h / 2).max(8));
    }
    Ok(Texture { name, width, height, format, mips: mips as u32, pixels: bytes(data, 0x80, length)?.to_vec() })
}

fn textures(pack: &[u8]) -> Result<Vec<Texture>, String> {
    crate::pc::entries(pack)?.into_iter().filter(|e| !e.is_empty()).map(texture).collect()
}

/// The meshes that are shown most of the time in a motion: the model hides the others at rest.
fn shown(motion: &[u8]) -> Result<HashMap<String, bool>, String> {
    let mut frames = 0;
    let mut start = None;
    for k in 0..size(motion, 4)? {
        let (kind, at) = (word(motion, 8 + 12 * k)?, size(motion, 16 + 12 * k)?);
        match kind {
            0 => frames = size(motion, at)?.min(usize::from(u16::MAX)),
            6 => start = Some(at),
            _ => {}
        }
    }
    let Some(start) = start else { return Ok(HashMap::new()) };
    let (count, names_length) = (size(motion, start)?, size(motion, start + 4)?);
    let mut at = start + 8;
    let mut names = Vec::new();
    for _ in 0..count {
        let length = usize::from(bytes(motion, at, 1)?[0]);
        names.push(String::from_utf8_lossy(bytes(motion, at + 1, length)?).trim_end_matches('\0').to_string());
        at += 1 + length;
    }
    let mut at = start + 8 + names_length;
    let each = (frames + 1).div_ceil(8);
    let mut out = HashMap::new();
    for own in names {
        let set: u32 = bytes(motion, at, each)?.iter().map(|b| b.count_ones()).sum();
        out.insert(own, set as usize * 2 > frames + 1);
        at += each;
    }
    Ok(out)
}

/// What a model of the source says about its materials, by their names.
#[derive(Default)]
pub struct SourceLooks {
    /// The names of its pictures: they say which model of the source a converted model comes from.
    pub pictures: Vec<String>,
    /// The kind of outline of each material.
    pub kinds: HashMap<String, u32>,
    /// The numbers of the light at the rim and of the shine of each material.
    pub rims: HashMap<String, [u32; 4]>,
}

/// What a model of the source (its model file, a pack of files) says about its materials.
pub fn outline_kinds(model_pack: &[u8]) -> Result<SourceLooks, String> {
    let data = *crate::pc::entries(model_pack)?.first().ok_or("The pack of the model is empty.")?;
    let mut out = SourceLooks::default();
    for (name, at, length) in sections(data)? {
        if name.as_slice() != b"material" {
            continue;
        }
        let found = material(bytes(data, at, length)?)?;
        out.pictures.extend(found.units.values().map(|(picture, ..)| picture.rsplit_once('.').map_or(picture.as_str(), |(stem, _)| stem).to_string()));
        out.rims.insert(found.name.clone(), found.rim);
        out.kinds.insert(found.name, found.edge);
    }
    Ok(out)
}

/// The model file of the game from a model file of the source and its programs.
fn model(data: &[u8], programs_pack: &[u8], textures: &[Texture], hidden: &HashMap<String, bool>, templates: &[Template], model_name: &str) -> Result<Vec<u8>, String> {
    let mut materials = Vec::new();
    let mut meshes = Vec::new();
    let mut known = HashMap::new();
    let mut picture_names = Vec::new();
    for (name, at, length) in sections(data)? {
        match name.as_slice() {
            b"gfmodel" => {
                let section = bytes(data, at, length)?;
                known = lighting_tables(section)?;
                let shaders = size(section, 0)?;
                let textures = 4 + 68 * shaders;
                for k in 0..size(section, textures)?.min(256) {
                    picture_names.push(fixed_text(section, textures + 4 + 68 * k + 4, 64)?);
                }
            }
            b"material" => {
                let c = bytes(data, at, length)?;
                let mut made = material(c)?;
                made.tables = material_tables(c, &known);
                materials.push(made);
            }
            b"mesh" => meshes.push(mesh(data, at)?),
            _ => {}
        }
    }
    // A table has the name of the picture it comes from, with `.hafl` when only the upper half of the picture was read.
    let mut table_names: HashMap<u32, String> = HashMap::new();
    for picture in &picture_names {
        for name in [picture.clone(), format!("{picture}.hafl")] {
            if known.contains_key(&name_hash(&name)) {
                table_names.entry(name_hash(&name)).or_insert(name);
            }
        }
    }
    let set = templates.first().and_then(|t| {
        let list = t.c32(12 * 4);
        (t.c32(12 * 4 + 4) != 0).then(|| t.string(t.c32(t.c32(list) + 8)))
    });
    let joints = joints(data)?;
    let programs = programs(programs_pack)?;

    // Every picture that the model carries keeps its name; the writer takes the others for the white picture.
    let mut texture_names: HashMap<String, String> = textures.iter().map(|t| (format!("{}.tga", t.name), t.name.clone())).collect();
    let specs: Vec<MaterialSpec> = materials
        .iter()
        .map(|m| {
            let slot = |k: usize| m.units.get(&k).map(|(picture, ..)| picture.clone());
            for (picture, ..) in m.units.values() {
                let stem = picture.rsplit_once('.').map_or(picture.as_str(), |(stem, _)| stem);
                if textures.iter().any(|t| t.name == stem) {
                    texture_names.insert(picture.clone(), stem.to_string());
                }
            }
            let units = m.units.iter().map(|(&k, (_, _, unit))| (k, unit.clone())).collect();
            let see_through = m.program.contains("Tra") || m.name.contains("Glow");
            MaterialSpec {
                name: m.name.clone(),
                slots: [slot(0), slot(1), slot(2)],
                uv: std::array::from_fn(|k| m.units.get(&k).map(|(_, place, _)| *place)),
                blend: vec![m.program.ends_with("GRE"), see_through],
                layout: Layout { units, sources: m.sources, priority: m.priority, layer: m.layer },
                finish: None,
                as_it_is: true,
                own: false,
                names: set.iter().flat_map(|set| {
                    m.tables.iter().enumerate().filter_map(|(k, hash)| table_names.get(hash).map(|name| (k, name))).flat_map(move |(k, name)| [(0xE0 + 4 * k, set.clone()), (0xF8 + 4 * k, name.clone())])
                })
                .collect(),
            }
        })
        .collect();

    let mut all = ([f64::MAX; 3], [f64::MIN; 3]);
    let mesh_specs: Vec<MeshSpec> = meshes
        .iter()
        .map(|m| {
            let aabb = if m.low.iter().chain(&m.high).all(|&v| v == 0.0) { vertex_box(&m.draws) } else { (m.low, m.high) };
            for k in 0..3 {
                all.0[k] = all.0[k].min(aabb.0[k]);
                all.1[k] = all.1[k].max(aabb.1[k]);
            }
            MeshSpec { name: m.name.clone(), aabb, faces: m.draws.iter().map(|d| d.face.clone()).collect() }
        })
        .collect();
    if meshes.iter().any(|m| m.draws.iter().any(|d| !materials.iter().any(|x| x.name == d.material))) {
        return Err("A mesh uses a material that is not in the file.".into());
    }
    let tables = table_names.iter().filter_map(|(hash, name)| known.get(hash).map(|words| (name.clone(), words.clone()))).collect::<BTreeMap<_, _>>();
    let spec = ModelSpec { aabb: all, joints, materials: specs, meshes: mesh_specs, tables: tables.into_iter().collect() };
    let mut made = write_model_file_with(&spec, templates, model_name, &texture_names, &[], None)?;
    put_colors(&mut made, &materials, &programs, &spec)?;
    // The template gives its own kind of outline: the source says it for each material (the layers of the eyes have none).
    crate::outline::set_kinds(&mut made, &materials.iter().map(|m| (m.name.clone(), m.edge)).collect())?;
    see_through_rim(&mut made, &materials.iter().map(|m| (m.name.clone(), m.rim)).collect())?;
    put_visibility(&mut made, &spec, hidden)?;
    Ok(made)
}

/// The switch of the vertex program that adds the shine to the color of a vertex.
const SHINE_SWITCH: u32 = 0x08;

/// True when a step of the opacity reads the blue of the color of the vertex: the vertex program puts the shine there.
fn reads_shine_opacity(source: u32, operand: u32, mode: u32) -> bool {
    let arguments = match mode >> 16 & 0xF {
        0 => 1,
        4 | 8 | 9 => 3,
        _ => 2,
    };
    (0..arguments).any(|k| source >> (16 + 4 * k) & 0xF == 0 && (operand >> (12 + 4 * k) & 0x7) & !1 == 6)
}

/// Makes the vertex program compute the color of the vertices for the see-through materials whose opacity reads the shine
/// (a bubble of water). Without it the color stays white and the material is opaque. `rims` gives the numbers of the light of
/// each material, by its name. Gives the number of meshes that changed. The file keeps its size.
pub fn see_through_rim(made: &mut [u8], rims: &HashMap<String, [u32; 4]>) -> Result<usize, String> {
    let mut words: Vec<(usize, u32)> = Vec::new();
    let mut meshes = 0;
    {
        let file = Template::open(made)?;
        let model = file.c32(file.c32(0));
        let (stride, _, name_at) = file.material_places();
        let list = file.c32(model + 0x34);
        let mut chosen = HashMap::new();
        for index in 0..file.c32(model + 0x38) {
            let md = list + stride * index;
            let Some(rim) = rims.get(&file.string(file.c32(md + name_at))) else { continue };
            let content = file.c32(md);
            let registers = gen6_core::pica::registers(&file.cmd(file.c32(content + 0xC8), file.c32(content + 0xCC)));
            let get = |register: u16| registers.get(&register).map_or(0, |v| v.0);
            // The blending register: a material that does not mix with the picture behind it is opaque.
            let see_through = get(0x101) & 0xFFFF_0000 != 0x0001_0000;
            if !see_through || !STEPS.iter().any(|&base| reads_shine_opacity(get(base), get(base + 1), get(base + 2))) {
                continue;
            }
            chosen.insert(index, f32::from_bits(rim[3]) > 0.0);
            // The numbers of the light, in the metadata of the material.
            let map = file.c32(content + 0x10C);
            let (entries_at, count) = (file.c32(map), file.c32(map + 4));
            for k in 0..count {
                let e = entries_at + 12 * k;
                let key = file.string(file.c32(e));
                if let Some(n) = ["$RimPow", "$RimScale", "$PhongPow", "$PhongScale"].iter().position(|name| *name == key) {
                    words.push((file.c + file.c32(e + 8), rim[n]));
                }
            }
        }
        for mesh in 0..file.c32(model + 17 * 4) {
            let entry = file.c32(model + 16 * 4) + 56 * mesh;
            let Some(&shines) = chosen.get(&(file.c32(entry) & 0xFFFF)) else { continue };
            let sub = file.c32(entry + 16);
            let (start, length) = (file.c32(sub + 44), file.c32(sub + 48));
            if let Some(&(value, place)) = gen6_core::pica::registers(&file.cmd(start, length)).get(&0x2B0) {
                words.push((file.cm + start + 4 * place, value | RIM_SWITCHES | if shines { SHINE_SWITCH } else { 0 }));
                meshes += 1;
            }
        }
    }
    for (at, value) in words {
        made.get_mut(at..at + 4).ok_or_else(cut)?.copy_from_slice(&value.to_le_bytes());
    }
    Ok(meshes)
}

/// Clears the bit of each mesh node that the source hides at rest.
fn put_visibility(made: &mut [u8], spec: &ModelSpec, shown: &HashMap<String, bool>) -> Result<(), String> {
    let file = Template::open(made)?;
    let model = file.c32(file.c32(0));
    let at = file.c + file.c32(model + 31 * 4);
    for (node, mesh) in spec.meshes.iter().enumerate() {
        let place = at + 4 * (node / 32);
        let mut bits = word(made, place)?;
        if shown.get(&mesh.name) == Some(&false) {
            bits &= !(1 << (node % 32));
        }
        made.get_mut(place..place + 4).ok_or_else(cut)?.copy_from_slice(&bits.to_le_bytes());
    }
    Ok(())
}

/// The places of the six color steps among the registers.
const STEPS: [u16; 6] = [0xC0, 0xC8, 0xD0, 0xD8, 0xF0, 0xF8];
/// The registers of the drawing state: culling, blending, the alpha test, the depth and the access to the screen.
const STATE: [u16; 13] = [0x40, 0x100, 0x101, 0x104, 0x105, 0x106, 0x107, 0x110, 0x111, 0x112, 0x113, 0x114, 0x115];

/// Puts the colors, the color steps and the drawing state of the source materials over the ones of the templates.
fn put_colors(made: &mut [u8], materials: &[Material], programs: &HashMap<String, Vec<u32>>, spec: &ModelSpec) -> Result<(), String> {
    let file = Template::open(made)?;
    let model = file.c32(file.c32(0));
    let (stride, _, _) = file.material_places();
    let list = file.c32(model + 0x34);
    // The materials that take the opacity of the color of the vertex: the program makes it for the light of the rim.
    let mut rimmed = Vec::new();
    for (index, m) in materials.iter().enumerate() {
        let Some(program) = programs.get(&m.program) else { continue };
        let content = file.c32(list + stride * index);
        let block = file.c + content;
        // The vertex program of the game does not read the vertex colors: their mean opacity goes to the diffuse color.
        let alpha = vertex_opacity(spec, &m.name);
        let diffuse = m.colors[11] & 0x00FF_FFFF | u32::from(alpha) << 24;
        let c = m.colors;
        let places: [(usize, u32); 12] = [(0x58, c[9]), (0x5C, c[10]), (0x60, diffuse), (0x64, c[6]), (0x68, c[7]), (0x6C, c[0]), (0x70, c[1]), (0x74, c[2]), (0x78, c[3]), (0x7C, c[4]), (0x80, c[5]), (0x84, c[8])];
        for (at, value) in places {
            made.get_mut(block + at..block + at + 4).ok_or_else(cut)?.copy_from_slice(&value.to_le_bytes());
        }
        let constants = (0..6).fold(0u32, |v, k| v | u32::from(m.constants[k] & 0xF) << (4 * k));
        made[block + 0xC0..block + 0xC4].copy_from_slice(&constants.to_le_bytes());
        for (at, register) in [(0xA8, 0x1D0), (0xB0, 0x1D1), (0xB8, 0x1D2)] {
            if let Some(value) = m.registers.get(&register) {
                made[block + at..block + at + 4].copy_from_slice(&value.to_le_bytes());
            }
        }
        made[block + 0xA6] = u8::from(m.bump >= 0);
        made[block + 0xA7] = m.bump.max(0) as u8;

        // The values of the registers: the steps of the program, each with the color that the material gives it.
        let mut own: HashMap<u16, u32> = HashMap::new();
        let mut steps = [[0u32; 5]; 6];
        for (register, values) in registers(program) {
            for (k, &value) in values.iter().enumerate() {
                let register = register + k as u16;
                for (step, &base) in STEPS.iter().enumerate() {
                    if (base..base + 5).contains(&register) {
                        steps[step][usize::from(register - base)] = value;
                    }
                }
                if register == 0xE0 || register == 0xFD {
                    own.insert(register, value);
                }
            }
        }
        // A program whose alpha test always passes is opaque: its last step gives the alpha 1.
        let opaque = m.program.ends_with("ALW") && !m.program.contains("Tra");
        for (step, &base) in STEPS.iter().enumerate() {
            let [mut source, operand, mut combiner, _, scale] = steps[step];
            let mut color = if m.constants[step] < 6 { m.colors[usize::from(m.constants[step])] } else { 0 };
            if opaque && step == 5 {
                source = source & 0xFFFF | 0x0EEE_0000;
                combiner &= 0xFFFF;
                color |= 0xFF00_0000;
            }
            for (k, value) in [source, operand, combiner, color, scale].into_iter().enumerate() {
                own.insert(base + k as u16, value);
            }
        }
        if steps.iter().any(|step| reads_vertex_opacity(step[0], step[1], step[2])) {
            rimmed.push(index);
        }
        for register in STATE {
            if let Some(&value) = m.registers.get(&register) {
                own.insert(register, value);
            }
        }
        let (start, length) = (file.c32(content + 0xC8), file.c32(content + 0xCC));
        let places = gen6_core::pica::registers(&file.cmd(start, length));
        for (register, value) in own {
            if let Some(&(_, place)) = places.get(&register) {
                let at = file.cm + start + 4 * place;
                made.get_mut(at..at + 4).ok_or_else(cut)?.copy_from_slice(&value.to_le_bytes());
            }
        }
        // The two vertex values of the light: the ambient color and the diffuse color.
        let commands = file.cmd(start, length);
        for (place, rgba, w) in [(0x14u32, m.colors[10], 1.0f32), (0x15, diffuse, f32::from(alpha) / 255.0)] {
            if let Some(i) = (0..commands.len().saturating_sub(5)).find(|&i| commands[i] == 0x8000_0000 | place && commands[i + 1] & 0xFFFF == 0x2C0) {
                let channel = |shift: u32| (rgba >> shift & 0xFF) as f32 / 255.0;
                for (k, value) in [w, channel(16), channel(8), channel(0)].into_iter().enumerate() {
                    let at = file.cm + start + 4 * (i + 2 + k);
                    made.get_mut(at..at + 4).ok_or_else(cut)?.copy_from_slice(&value.to_bits().to_le_bytes());
                }
            }
        }
    }
    // Without these switches the opacity of the vertex is 1 everywhere, and the light of the rim covers the whole body.
    for mesh in 0..file.c32(model + 17 * 4) {
        let entry = file.c32(model + 16 * 4) + 56 * mesh;
        if !rimmed.contains(&(file.c32(entry) & 0xFFFF)) {
            continue;
        }
        let sub = file.c32(entry + 16);
        let (start, length) = (file.c32(sub + 44), file.c32(sub + 48));
        if let Some(&(value, place)) = gen6_core::pica::registers(&file.cmd(start, length)).get(&0x2B0) {
            let at = file.cm + start + 4 * place;
            made.get_mut(at..at + 4).ok_or_else(cut)?.copy_from_slice(&(value | RIM_SWITCHES).to_le_bytes());
        }
    }
    Ok(())
}

/// The switches of the vertex program that make it compute a color, with the light of the rim as its opacity.
const RIM_SWITCHES: u32 = 0x50;

/// True when a color step (its sources, operands and mode registers) reads the opacity of the color of the vertex.
fn reads_vertex_opacity(source: u32, operand: u32, mode: u32) -> bool {
    let arguments = match mode & 0xF {
        0 => 1,
        4 | 8 | 9 => 3,
        _ => 2,
    };
    (0..arguments).any(|k| source >> (4 * k) & 0xF == 0 && (operand >> (4 * k) & 0xF) & !1 == 2)
}

/// The mean opacity of the vertex colors of the draws of a material, 255 when they have none.
fn vertex_opacity(spec: &ModelSpec, material: &str) -> u8 {
    let (mut sum, mut count) = (0u64, 0u64);
    for face in spec.meshes.iter().flat_map(|m| &m.faces).filter(|f| f.material == material) {
        let Some((offset, stride)) = crate::model::color_place(&face.cmds[0]) else { continue };
        for vertex in face.vb.chunks_exact(stride.max(1)) {
            if let Some(&alpha) = vertex.get(offset + 3) {
                sum += u64::from(alpha);
                count += 1;
            }
        }
    }
    sum.checked_div(count).map_or(255, |v| v as u8)
}

/// The settings files of the game: the size and box of the model, then the changes of color of the shiny model.
fn settings(pack: &[u8]) -> Result<Vec<u8>, String> {
    let entries = crate::pc::entries(pack)?;
    let setting = entries.first().ok_or("A model has no settings.")?;
    // The source holds 4 more bytes after the first 8 than the game.
    let mut own = [bytes(setting, 0, 8)?, bytes(setting, 12, setting.len().min(64).saturating_sub(12))?].concat();
    own.resize(64, 0);
    let mut rare = entries.get(1).map(|e| e[..e.len().min(8)].to_vec()).unwrap_or_default();
    rare.resize(8, 0);
    Ok(crate::pc::pack(&[own, rare]))
}

/// The scale and the translation of each picture of each material of a model file.
fn rest_places(data: &[u8]) -> Result<HashMap<(String, u32), [f32; 4]>, String> {
    let mut out = HashMap::new();
    for (name, at, length) in sections(data)? {
        if name.as_slice() == b"material" {
            let material = material(bytes(data, at, length)?)?;
            for (unit, (_, place, _)) in material.units {
                out.insert((material.name.clone(), unit as u32), [place[0] as f32, place[1] as f32, place[3] as f32, place[4] as f32]);
            }
        }
    }
    Ok(out)
}

/// The pack of the eyes and the mouth: the expressions of up to two eyes and of the mouth, and the animation that always runs
/// (flames and gases).
fn expression_pack(battle: &[u8], refresh: &[u8], rest: &HashMap<(String, u32), [f32; 4]>, model_name: &str) -> Result<Vec<u8>, String> {
    // The pictures that a motion of the source moves, by material.
    let mut moved: BTreeMap<String, std::collections::BTreeSet<u32>> = BTreeMap::new();
    let mut always = None;
    for (file, pack) in [battle, refresh].into_iter().enumerate() {
        for (slot, motion) in crate::pc::entries(pack)?.into_iter().enumerate() {
            if !motion.starts_with(&MOTION_START) {
                continue;
            }
            let extras = gen7_anims::read(motion, rest)?;
            if file == 1 && slot == ALWAYS_SLOT {
                always = Some(extras);
                continue;
            }
            for track in extras.pictures.iter().filter(|t| t.translation.iter().any(Option::is_some)) {
                moved.entry(track.material.clone()).or_default().insert(track.unit);
            }
        }
    }
    let mut entries = vec![Vec::new(); EXPRESSION_ENTRIES];
    let units = |name: &str| moved.get(name).map(|u| u.iter().copied().collect::<Vec<_>>()).unwrap_or_default();
    // The right eye is before the left eye.
    let mut eyes: Vec<&String> = moved.keys().filter(|n| n.contains("Eye")).collect();
    eyes.sort_by_key(|n| n.starts_with('L'));
    for (k, eye) in eyes.iter().take(2).enumerate() {
        entries[3 * k] = gen7_anims::expressions(&format!("{model_name}_eye{:02}", k + 1), eye, &units(eye), rest);
    }
    let mouth = moved.keys().find(|n| n.contains("Mouth"));
    let mouth_name = format!("{model_name}_mouth01");
    match mouth {
        Some(mouth) => entries[9] = gen7_anims::expressions(&mouth_name, mouth, &units(mouth), rest),
        None => {
            let still = gen7_anims::Extras { frames: 70, looping: false, pictures: Vec::new(), meshes: Vec::new() };
            entries[9] = gen7_anims::material_animation(&mouth_name, &still, rest);
            entries[11] = entries[9].clone();
        }
    }
    if let Some(mut always) = always {
        let name = format!("{model_name}_loop01");
        entries[18] = gen7_anims::material_animation(&name, &always, rest);
        always.pictures.clear();
        entries[20] = gen7_anims::material_animation(&name, &always, rest);
    }
    Ok(crate::pc::pack(&entries))
}

/// The pack of the touch zones: the settings, no model, and the pictures that say which part is touched.
fn touch_zones(pack: &[u8]) -> Result<Vec<u8>, String> {
    let entries = crate::pc::entries(pack)?;
    let Some((settings, pictures)) = entries.split_first() else { return Ok(crate::pc::pack(&[Vec::new(), Vec::new(), Vec::new()])) };
    let mut pictures = pictures.iter().filter(|e| !e.is_empty()).map(|e| texture(e)).collect::<Result<Vec<_>, _>>()?;
    for picture in &mut pictures {
        // The game finds the zones of a texture by its name with this ending.
        if !picture.name.ends_with("Id") {
            picture.name.push_str("Id");
        }
    }
    let pictures = if pictures.is_empty() { Vec::new() } else { crate::texture::write_texture_bch_as_it_is(&pictures, false) };
    Ok(crate::pc::pack(&[settings.to_vec(), Vec::new(), pictures]))
}

/// Where the motions of a motion file of the source go in a file of the game. The motions with a name have the same place
/// in the two games. The motions after them (the loops of the eyes, of the flames...) do not: `others` gives, for a place
/// of the game, the place of the source. A motion of the source that is not listed is left out.
struct Places {
    named: usize,
    others: &'static [(usize, usize)],
}

const BATTLE_PLACES: Places = Places { named: 18, others: &[(18, 25), (22, 19), (25, 22)] };
const AMIE_PLACES: Places = Places { named: 26, others: &[(26, 33), (30, 27), (33, 30)] };

/// The motion file of the source with each motion at its place in the game.
fn game_places(source: &[u8], places: &Places) -> Result<Vec<u8>, String> {
    let entries = crate::pc::entries(source)?;
    let count = places.others.iter().map(|&(place, _)| place + 1).fold(entries.len(), usize::max);
    let moved: Vec<Vec<u8>> = (0..count)
        .map(|place| {
            let from = if place < places.named { Some(place) } else { places.others.iter().find(|p| p.0 == place).map(|p| p.1) };
            from.and_then(|from| entries.get(from)).map_or_else(Vec::new, |entry| entry.to_vec())
        })
        .collect();
    Ok(crate::pc::pack(&moved))
}

/// A motion pack of the game with the motions of the source. Its entries are the skeleton motions, the points of the model, then for
/// each slot: the visibility animations, the material animations, a second material animation and the sounds.
fn with_motions(template: &[u8], joints: &[crate::skeleton::Joint], source: &[u8], places: &Places, box_bytes: &[u8], rest: &HashMap<(String, u32), [f32; 4]>, model_name: &str) -> Result<Vec<u8>, String> {
    let source = &game_places(source, places)?;
    let mut entries: Vec<Vec<u8>> = crate::pc::entries(template)?.into_iter().map(<[u8]>::to_vec).collect();
    let slots = entries.len().saturating_sub(2) / 4;
    let first = entries.first_mut().ok_or("A motion pack is empty.")?;
    *first = motion_pack(first, joints, source)?;
    let gmp = gen6_core::motion::MotionPack::parse(first)?;
    let motions = crate::pc::entries(source)?;
    let is_motion = |e: &&[u8]| e.starts_with(&MOTION_START);
    let fallback = motions.iter().copied().find(is_motion);
    for slot in 0..slots {
        let own = motions.get(slot).copied().filter(is_motion);
        // A slot that only the pack of the game has plays the first motion: it takes its animations too.
        let motion = own.or_else(|| gmp.motion(slot).ok().and(fallback));
        let name = format!("{model_name}_motion{slot:02}");
        // The second material animation of a slot moves nothing in the game.
        let mut still = Vec::new();
        let (visibility, materials) = match motion {
            Some(motion) => {
                let extras = gen7_anims::read(motion, rest)?;
                let visibility = if extras.meshes.is_empty() { Vec::new() } else { gen7_anims::visibility_animation(&name, &extras) };
                let none = gen7_anims::Extras { pictures: Vec::new(), ..extras };
                still = gen7_anims::material_animation(&name, &none, rest);
                (visibility, gen7_anims::material_animation(&name, &gen7_anims::Extras { pictures: extras.pictures, ..none }, rest))
            }
            None => (Vec::new(), Vec::new()),
        };
        entries[2 + slot] = visibility;
        entries[2 + slots + slot] = materials;
        entries[2 + 2 * slots + slot] = still;
    }
    // The sounds of the template are the ones of another Pokémon: each slot gets the list with no sound.
    let silent = entries.iter().skip(2 + 3 * slots).find(|e| e.starts_with(b"SESD") && e.len() == 20).cloned().unwrap_or_default();
    for entry in entries.iter_mut().skip(2 + 3 * slots) {
        entry.clone_from(&silent);
    }
    crate::points::fit(&mut entries, box_bytes)?;
    Ok(crate::pc::pack(&entries))
}

/// The 8 files of a model of Omega Ruby and Alpha Sapphire from the 9 files of a model of Ultra Sun and Ultra Moon.
///
/// `templates` and `borrowed` come from Omega Ruby and Alpha Sapphire; `model_name` is the name of the model in the files (for example
/// `pm0906_00`).
pub fn model_files(files: &[Vec<u8>], templates: &Templates, borrowed: &Borrowed, model_name: &str) -> Result<Vec<Vec<u8>>, String> {
    if files.len() != FILES_PER_MODEL {
        return Err("A model of Ultra Sun and Ultra Moon has 9 files.".into());
    }
    let common = crate::pc::entries(&files[MODEL_FILE])?;
    let [body, shadow, body_programs, shadow_programs, ..] = common.as_slice() else { return Err("The pack of the model is not complete.".into()) };
    let normal = textures(&files[PICTURE_FILE])?;
    let shiny = textures(&files[SHINY_FILE])?;
    let skeleton = joints(body)?;
    // The first battle motion says which meshes are hidden at rest.
    let battle = crate::pc::entries(&files[BATTLE_FILE])?;
    let hidden = match battle.first() {
        Some(first) if !first.is_empty() => {
            animation(first, &skeleton, "rest")?;
            shown(first)?
        }
        _ => HashMap::new(),
    };
    let body_data = *body;
    let body = model(body, body_programs, &normal, &hidden, &templates.models, model_name)?;
    let shadow = model(shadow, shadow_programs, &normal, &HashMap::new(), std::slice::from_ref(&templates.shadow), &format!("{model_name}_shadow"))?;
    // The pictures keep their size: they get smaller only past what the biggest models of the game carry.
    // What each picture of each material is at rest: its scale and translation.
    let rest = rest_places(body_data)?;
    let touch = touch_zones(&files[ZONE_FILE])?;
    let picture_pack = |mut textures: Vec<Texture>| {
        crate::texture::fit_budget_to(&mut textures, PICTURE_BUDGET);
        crate::pc::pack(&[crate::texture::write_texture_bch_as_it_is(&textures, false)])
    };
    let settings = settings(&files[SETTINGS_FILE])?;
    let box_bytes = bytes(crate::pc::entries(&settings)?.first().ok_or("A model has no settings.")?, 12, 24)?.to_vec();
    Ok(vec![
        crate::pc::pack(&[body, shadow]),
        expression_pack(&files[BATTLE_FILE], &files[REFRESH_FILE], &rest, model_name)?,
        picture_pack(normal),
        picture_pack(shiny),
        touch,
        crate::motion::short_entrance(&with_motions(borrowed.battle, &skeleton, &files[BATTLE_FILE], &BATTLE_PLACES, &box_bytes, &rest, model_name)?)?,
        with_motions(borrowed.amie, &skeleton, &files[REFRESH_FILE], &AMIE_PLACES, &box_bytes, &rest, model_name)?,
        settings,
    ])
}
