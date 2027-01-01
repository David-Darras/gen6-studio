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

//! A reader for the model files (BCH) of the 3DS.
//!
//! It finds the meshes of the first model: for each mesh, the name of its
//! material, the vertices and the triangles.

use std::collections::HashMap;

use gen6_core::bytes::u32_at;
use gen6_core::posing::Affine;

/// How a mesh mixes its color with the one behind it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mix {
    Opaque,
    /// By its opacity: water, glass, the shadows.
    Through,
    /// Added to what is behind: the lights.
    Added,
}

/// What the material of a mesh asks the graphics chip, for the drawing of the page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// What the picture does outside of itself, for each axis (see `gen6_core::model::Material::texture_wrap`).
    pub wrap: [u8; 2],
    pub mix: Mix,
    /// The test of the opacity: how to compare and the value (0 to 255). None draws every pixel.
    pub alpha_test: Option<(u8, u8)>,
    /// Where each of the three pictures goes: the scale and the translation of the texture position.
    pub place: [[f32; 4]; 3],
    /// The turn of each picture around its middle, in radians.
    pub turns: [f32; 3],
    /// Which of the three texture positions of the vertices each picture reads.
    pub positions: [u8; 3],
    /// The steps that mix the pictures and the color of the vertices, for a material with several pictures.
    pub layers: Option<([gen6_core::model::Stage; 6], usize, [u8; 4])>,
}

impl Default for Look {
    fn default() -> Look {
        Look { wrap: [2, 2], mix: Mix::Opaque, alpha_test: Some((6, 127)), place: [[1.0, 1.0, 0.0, 0.0]; 3], turns: [0.0; 3], positions: [0; 3], layers: None }
    }
}

impl Look {
    fn of(material: &gen6_core::model::Material) -> Look {
        let mut look = Look::default();
        for (place, unit) in look.place.iter_mut().zip(&material.units) {
            if !unit.texture.is_empty() {
                *place = [unit.scale[0], unit.scale[1], unit.translation[0], unit.translation[1]];
            }
        }
        look.turns = std::array::from_fn(|unit| material.units[unit].rotation);
        if let Some(gpu) = &material.gpu {
            // A picture that follows the eye (a reflection) reads the first position here.
            look.positions = gpu.mappings.map(|mapping| match mapping {
                gen6_core::gpu::Mapping::Position(number) => number.min(2),
                _ => 0,
            });
        }
        if material.units.iter().filter(|unit| !unit.texture.is_empty()).count() > 1 && !material.stages.is_empty() {
            let mut steps = [material.stages[0]; 6];
            let count = material.stages.len().min(6);
            steps[..count].copy_from_slice(&material.stages[..count]);
            look.layers = Some((steps, count, material.buffer_color));
        }
        let state = &material.state;
        if !state.known {
            return look;
        }
        look.wrap = material.units[0].wrap;
        look.mix = match (state.blend, state.color_source, state.color_destination) {
            (true, 6, 7) => Mix::Through,
            (true, 6, 1) => Mix::Added,
            _ => Mix::Opaque,
        };
        look.alpha_test = state.alpha_test;
        look
    }
}

/// One mesh of a model.
#[derive(Default, Clone)]
pub struct Mesh {
    /// The name of the material. In a map block it also names the kind of
    /// object (ground type, wall of a house, and so on).
    pub material: String,
    /// The name of the picture that the material uses.
    pub texture: String,
    /// True for the tall grass of the encounters.
    pub encounter: bool,
    /// The number of the material in the table of the materials of the model.
    pub material_index: usize,
    /// Where the first texture position of each vertex is, from the start of the part (two numbers).
    pub uv_offsets: Vec<usize>,
    /// What its material asks for the drawing.
    pub look: Look,
    /// The second and the third picture of its material, and their ways of repeating.
    pub more_pictures: [(String, [u8; 2]); 2],
    /// The second and the third texture position of each vertex. Empty when they are the first one.
    pub uvs1: Vec<[f32; 2]>,
    pub uvs2: Vec<[f32; 2]>,
    /// The group of drawing of the object (0 to 3) in the table of the objects.
    pub group: usize,
    /// The bones of the face of the mesh (a model of a character): the number
    /// of the bone of the skeleton for each number that a vertex gives.
    pub bones: Vec<u16>,
    pub positions: Vec<[f32; 3]>,
    /// For a part whose vertices the file gives in the space of a bone: the matrix that moves each vertex to the space of
    /// the model. Empty when the file gives them in the space of the model. `positions` and `normals` are always in the
    /// space of the model.
    pub spaces: Vec<Affine>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub colors: Vec<[u8; 4]>,
    /// Where the three numbers of each position are in the file, so that
    /// a tool can change them in place.
    pub position_offsets: Vec<usize>,
    /// Where the color of each vertex is, from the start of the part (four bytes).
    pub color_offsets: Vec<usize>,
    /// Where the three numbers of each normal are in the file.
    pub normal_offsets: Vec<usize>,
    /// Where the lists of the mesh are in the file. A tool changes them to
    /// remove or add triangles.
    pub places: Places,
    /// Three indices for each triangle.
    pub indices: Vec<u32>,
}

impl Mesh {
    /// The matrix that moves the stored numbers of a vertex to the space of the model, when the file gives them in the space of a bone.
    pub fn space(&self, vertex: usize) -> Option<&Affine> {
        self.spaces.get(vertex)
    }

    /// The numbers that the file stores for a vertex that is at a place of the model.
    pub fn stored(&self, vertex: usize, position: [f32; 3]) -> [f32; 3] {
        self.space(vertex).and_then(Affine::inverse).map_or(position, |matrix| matrix.point(position))
    }

    /// The place in the model of a vertex from the numbers that the file stores.
    pub fn placed(&self, vertex: usize, stored: [f32; 3]) -> [f32; 3] {
        self.space(vertex).map_or(stored, |matrix| matrix.point(stored))
    }
}

/// Where the data of a mesh is in the file (offsets from the start of the
/// file).
#[derive(Default, Clone, Debug)]
pub struct Places {
    /// The word that gives the number of indices.
    pub index_count_at: usize,
    /// The word that gives where the list of indices is (from the raw data).
    pub index_start_at: usize,
    /// The word that gives where the vertices are (from the raw data).
    pub vertex_start_at: usize,
    /// The start of the list of indices.
    pub indices_at: usize,
    /// The start of the vertices.
    pub vertices_at: usize,
    /// 1 or 2 bytes for an index.
    pub index_width: usize,
    /// Says how a vertex is made: two meshes can exchange vertices only when
    /// this text is the same.
    pub layout: String,
    /// The size of a vertex, in bytes.
    pub stride: usize,
}

/// A picture, with the first row at the top.
#[derive(Clone)]
pub struct Texture {
    pub name: String,
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

/// A file read in memory, with the addresses of its sections.
pub struct Bch<'a> {
    pub data: &'a [u8],
    pub content: usize,
    pub strings: usize,
    pub strings_length: usize,
    pub commands: usize,
    pub raw_data: usize,
    /// The table that says which words of the file the game corrects when it
    /// loads the file, and how.
    pub relocation: usize,
    pub relocation_length: usize,
    /// How many times the table of relocation and the shape of the triangles
    /// did not agree on the width of the indices (for the checks of the tool).
    pub width_conflicts: std::cell::Cell<usize>,
    pub conflict_notes: std::cell::RefCell<Vec<String>>,
}

/// The registers of a list of commands of the graphics chip.
pub(crate) fn registers(words: &[u32]) -> HashMap<u16, u32> {
    gen6_core::pica::registers(words).into_iter().map(|(register, (value, _))| (register, value)).collect()
}

/// The place of the value of each register in a list of commands: the index
/// of the word. A tool needs it to change a value in the file.
pub(crate) fn register_places(words: &[u32]) -> HashMap<u16, usize> {
    gen6_core::pica::registers(words).into_iter().map(|(register, (_, place))| (register, place)).collect()
}

/// What an attribute of a vertex means. The file does not say it, so the
/// kind comes from the format.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Field {
    Position,
    Normal,
    Uv,
    Color,
    /// The place of the bone of the vertex in the list of bones of its part.
    BoneIndex,
    Other,
}

/// How the vertices of one mesh are stored.
struct Layout {
    stride: usize,
    buffer_offset: usize,
    slots: Vec<usize>,
    formats: Vec<u32>,
    kinds: Vec<Field>,
}

struct RawMesh {
    mesh: Mesh,
    layout: Layout,
    index_offset: usize,
    index_count: usize,
    index_count_at: usize,
    index_start_at: usize,
    vertex_start_at: usize,
    /// For a part that does not mix bones: its flags and the bones of its list.
    bound: Option<(u8, Vec<u16>)>,
    /// The place in the list when all the vertices have the same one.
    fixed_bone: usize,
    /// The width that the table of relocation gave, when it gave one.
    width_from_table: std::cell::Cell<Option<usize>>,
}

impl<'a> Bch<'a> {
    pub fn parse(data: &'a [u8]) -> Result<Self, String> {
        if data.get(..4) != Some(b"BCH\0") {
            return Err("not a BCH file".into());
        }
        let layout = gen6_core::model::Layout::of(data);
        Ok(Bch {
            data,
            content: u32_at(data, 8)? as usize,
            strings: u32_at(data, 12)? as usize,
            commands: u32_at(data, 16)? as usize,
            raw_data: u32_at(data, 20)? as usize,
            strings_length: u32_at(data, layout.strings_length)? as usize,
            relocation: u32_at(data, layout.relocation)? as usize,
            relocation_length: u32_at(data, layout.relocation_length)? as usize,
            width_conflicts: std::cell::Cell::new(0),
            conflict_notes: std::cell::RefCell::new(Vec::new()),
        })
    }

    /// The kind of correction that the game does on a word of the commands:
    /// 0x26 a place in the vertex data, 0x27 a list of 16 bit indices, 0x28 a
    /// list of 8 bit indices (the numbers of the table of relocation). The
    /// position is the offset of the word from the start of the commands.
    /// The table counts in words of 4 bytes.
    pub fn command_word_kind(&self, command_offset: usize) -> Option<u8> {
        let words = self.relocation_length / 4;
        (0..words).find_map(|i| {
            let entry = self.u32(self.relocation + 4 * i).ok()?;
            let kind = (entry >> 25) as u8;
            (kind >= 0x20 && (entry & 0x01ff_ffff) as usize * 4 == command_offset).then_some(kind)
        })
    }

    fn u32(&self, pos: usize) -> Result<u32, String> {
        u32_at(self.data, pos)
    }

    fn text_at(&self, pos: usize) -> String {
        let tail = self.data.get(pos..).unwrap_or(&[]);
        let end = tail.iter().position(|&b| b == 0).unwrap_or(tail.len()).min(80);
        String::from_utf8_lossy(&tail[..end]).into_owned()
    }

    /// All the names of the file.
    pub fn names(&self) -> Vec<String> {
        let end = (self.strings + self.strings_length).min(self.data.len());
        self.data[self.strings..end]
            .split(|&b| b == 0)
            .filter(|s| !s.is_empty())
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .collect()
    }

    fn u16(&self, at: usize) -> Result<u16, String> {
        let b = self.data.get(at..at + 2).ok_or("the file is cut")?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn command_words(&self, offset: usize, count: usize) -> Result<Vec<u32>, String> {
        (0..count).map(|i| self.u32(self.commands + offset + 4 * i)).collect()
    }

    /// The meshes of the first model, one mesh for each face of each object
    /// (a model of a character has several faces in an object, each with its
    /// own bones).
    pub fn meshes_with_faces(&self) -> Result<Vec<Mesh>, String> {
        self.meshes_impl(true)
    }

    /// The meshes of the first model.
    pub fn meshes(&self) -> Result<Vec<Mesh>, String> {
        self.meshes_impl(false)
    }

    fn meshes_impl(&self, all_faces: bool) -> Result<Vec<Mesh>, String> {
        let table = self.content + self.u32(self.content)? as usize;
        let model = self.content + self.u32(table)? as usize;
        let material_count = self.u32(model + 0x38)? as usize;
        let name_table = self.content + self.u32(model + 0x3c)? as usize;
        let object_table = self.content + self.u32(model + 0x40)? as usize;
        let object_count = self.u32(model + 0x44)? as usize;

        // The names are in a tree: the first entry is the root.
        let material_names: Vec<String> = (0..material_count)
            .map(|i| {
                let entry = name_table + 12 * (i + 1);
                self.u32(entry + 8).map(|o| self.text_at(self.strings + o as usize)).unwrap_or_default()
            })
            .collect();

        let material_table = self.content + self.u32(model + 0x34)? as usize;
        let layout = gen6_core::model::Layout::of(self.data);
        // A material has three places for a picture. A place can hold a
        // dummy picture that the game replaces at run time (for example the
        // picture of a projected shadow), so the first real one is taken.
        let texture_names: Vec<String> = (0..material_count)
            .map(|i| {
                (0..3)
                    .filter_map(|unit| self.u32(material_table + layout.material_size * i + layout.material_pictures + 4 * unit).ok().map(|offset| (unit, offset)))
                    .filter(|&(unit, offset)| layout.names_picture(unit, offset))
                    .map(|(_, offset)| self.text_at(self.strings + offset as usize))
                    .find(|name| !name.is_empty() && !name.contains("dummy"))
                    .unwrap_or_default()
            })
            .collect();

        let mut raws = Vec::with_capacity(object_count);
        for i in 0..object_count {
            let pos = object_table + 0x38 * i;
            let faces = if all_faces { (self.u32(pos + 20)? as usize).clamp(1, 16) } else { 1 };
            for face in 0..faces {
                raws.push(self.read_object(pos, &material_names, &texture_names, face)?);
            }
        }
        // The shared reader gives the skeleton. A model that it cannot read keeps the stored numbers.
        let shared = gen6_core::model::parse_model(self.data).ok();
        let skeletal = self.data.get(model).is_some_and(|&flags| flags & 2 != 0);
        let worlds = shared.as_ref().filter(|_| skeletal).map(|shared| gen6_core::posing::rest_worlds(&shared.bones)).unwrap_or_default();
        self.read_indices(&mut raws, &worlds)?;
        let mut meshes: Vec<Mesh> = raws.into_iter().map(|r| r.mesh).collect();
        // The groups of drawing: the model keeps the start and the end of each.
        let table_start = self.u32(model + 0x40)? as usize;
        let bounds: Vec<usize> = (0..8).map(|k| self.u32(model + 0x48 + 4 * k).map(|v| v as usize)).collect::<Result<_, _>>()?;
        for (i, mesh) in meshes.iter_mut().enumerate() {
            let place = table_start + 0x38 * i;
            mesh.group = (0..4).find(|&g| bounds[2 * g] <= place && place < bounds[2 * g + 1]).unwrap_or(0);
        }
        // The materials say how each mesh is drawn; a file that cannot be read that way keeps the plain drawing.
        if let Some(model) = shared {
            for mesh in &mut meshes {
                if let Some(material) = model.materials.iter().find(|m| m.name == mesh.material) {
                    mesh.look = Look::of(material);
                    mesh.more_pictures = [1, 2].map(|k| (material.units[k].texture.clone(), material.units[k].wrap));
                }
                // The shared reader gives the other texture positions: the mesh with the same vertices is this one.
                let same = model.meshes.iter().find(|other| {
                    model.materials[other.material].name == mesh.material
                        && other.vertices.len() >= mesh.positions.len()
                        && mesh.positions.iter().zip(&other.vertices).all(|(a, b)| (0..3).all(|k| (a[k] - b.position[k]).abs() < 0.01))
                });
                if let Some(other) = same.filter(|_| mesh.look.layers.is_some()) {
                    let vertices = &other.vertices[..mesh.positions.len()];
                    mesh.uvs1 = vertices.iter().map(|v| v.uv1).collect();
                    mesh.uvs2 = vertices.iter().map(|v| v.uv2).collect();
                }
            }
        }
        Ok(meshes)
    }

    /// The pictures of the file, decoded to RGBA. A picture with a format
    /// that is not known is left out.
    pub fn textures(&self) -> Result<Vec<Texture>, String> {
        let table = self.content + self.u32(self.content + 36)? as usize;
        let count = self.u32(self.content + 40)? as usize;
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let desc = self.content + self.u32(table + 4 * i)? as usize;
            let words = self.u32(desc + 4)? as usize;
            let list = self.u32(desc)? as usize;
            let commands = self.command_words(list, words)?;
            let regs = registers(&commands);
            let (Some(&dim), Some(&address), Some(&kind)) = (regs.get(&0x82), regs.get(&0x85), regs.get(&0x8e)) else {
                continue;
            };
            let (width, height) = ((dim >> 16) as usize, (dim & 0xffff) as usize);
            let format = kind & 0xf;
            let name = self.text_at(self.strings + self.u32(desc + 28)? as usize);
            // The table of relocation says from which block of raw data the address counts.
            let second = register_places(&commands)
                .get(&0x85)
                .and_then(|&word| self.command_word_kind(list + 4 * word))
                .is_some_and(gen6_core::model::is_second_block);
            let block = if second { self.u32(24)? as usize } else { self.raw_data };
            let start = block + address as usize;
            let size = gen6_core::model::texture_size(format, width, height);
            let Some(bytes) = self.data.get(start..start + size) else { continue };
            if let Some(rgba) = gen6_core::model::decode_texture(format, width, height, bytes) {
                out.push(Texture { name, width, height, rgba });
            }
        }
        Ok(out)
    }

    /// Reads the vertices of one mesh. The indices come later.
    fn read_object(&self, pos: usize, material_names: &[String], texture_names: &[String], face: usize) -> Result<RawMesh, String> {
        let material = (self.u32(pos)? & 0xffff) as usize;
        let vertex_commands = self.u32(pos + 8)? as usize;
        let vertex_words = self.u32(pos + 12)? as usize;
        let face_header = self.content + self.u32(pos + 16)? as usize + 0x34 * face;

        let regs = registers(&self.command_words(vertex_commands, vertex_words)?);
        let get = |r: u16| regs.get(&r).copied().ok_or(format!("register {r:#x} is missing"));
        let format_low = get(0x201)?;
        let format_high = get(0x202)?;
        let buffer_offset = get(0x203)? as usize;
        let order = get(0x204)?;
        let info = get(0x205)?;
        let stride = ((info >> 16) & 0xff) as usize;
        let attribute_count = (info >> 28) as usize;

        let formats: Vec<u32> = (0..8)
            .map(|k| (format_low >> (4 * k)) & 0xf)
            .chain((0..4).map(|k| (format_high >> (4 * k)) & 0xf))
            .collect();
        let slots: Vec<usize> = (0..attribute_count).map(|k| ((order >> (4 * k)) & 0xf) as usize).collect();

        // The kind of each attribute, from its format.
        let mut kinds = Vec::new();
        let (mut has_normal, mut has_uv) = (false, false);
        // The name of each attribute: 7 is the bone of the vertex, 8 the weights of its bones.
        let permutation = u64::from(regs.get(&0x2bb).copied().unwrap_or(0)) | u64::from(regs.get(&0x2bc).copied().unwrap_or(0)) << 32;
        for (n, &slot) in slots.iter().enumerate() {
            let f = formats[slot];
            let (ty, count) = (f & 3, (f >> 2) + 1);
            let name = (permutation >> (4 * slot)) & 0xf;
            kinds.push(match (ty, count) {
                _ if name == 7 => Field::BoneIndex,
                _ if name == 8 => Field::Other,
                (3, 3) if n == 0 => Field::Position,
                (3, 3) if !has_normal => { has_normal = true; Field::Normal }
                (3, 2) if !has_uv => { has_uv = true; Field::Uv }
                (1, 4) => Field::Color,
                _ => Field::Other,
            });
        }

        let kind = self.data.get(face_header).copied().unwrap_or(0);
        let bound = (kind & 1 == 0).then(|| {
            let count = usize::from(self.u16(face_header + 2).unwrap_or(0)).min(20);
            (kind, (0..count).map(|k| self.u16(face_header + 4 + 2 * k).unwrap_or(0)).collect::<Vec<_>>())
        });
        // A bone that all the vertices share is a fixed attribute.
        let fixed = gen6_core::pica::fixed_attributes(&self.command_words(vertex_commands, vertex_words)?);
        let fixed_bone = (0..12)
            .filter(|&attribute| format_high >> (16 + attribute) & 1 != 0 && (permutation >> (4 * attribute)) & 0xf == 7)
            .find_map(|attribute| fixed[attribute])
            .map_or(0, |values| values[0] as usize);

        // The commands of the face give the indices.
        let face_commands = self.u32(face_header + 0x2c)? as usize;
        let face_words = self.u32(face_header + 0x30)? as usize;
        let face_list = self.command_words(face_commands, face_words)?;
        let face_places = register_places(&face_list);
        let vertex_places = register_places(&self.command_words(vertex_commands, vertex_words)?);
        let word_at = |base: usize, places: &HashMap<u16, usize>, reg: u16| {
            places.get(&reg).map(|w| self.commands + base + 4 * w).ok_or(format!("register {reg:#x} is missing"))
        };
        let index_count_at = word_at(face_commands, &face_places, 0x228)?;
        let index_start_at = word_at(face_commands, &face_places, 0x227)?;
        let vertex_start_at = word_at(vertex_commands, &vertex_places, 0x203)?;
        let face_regs = registers(&face_list);
        let index_offset = (face_regs.get(&0x227).copied().ok_or("no index register")? & 0x7fff_ffff) as usize;
        let index_count = face_regs.get(&0x228).copied().ok_or("no index count")? as usize;

        // The vertex count is known only with the indices, so the vertices
        // are read later.
        let mesh = Mesh {
            material: material_names.get(material).cloned().unwrap_or_else(|| format!("material{material}")),
            texture: texture_names.get(material).cloned().unwrap_or_default(),
            material_index: material,
            bones: (0..20).map(|k| self.u16(face_header + 2 * k).unwrap_or(0)).collect(),
            ..Default::default()
        };
        Ok(RawMesh {
            mesh,
            layout: Layout { stride, buffer_offset, slots, formats, kinds },
            bound,
            fixed_bone,
            index_offset,
            index_count,
            index_count_at,
            index_start_at,
            vertex_start_at,
            width_from_table: std::cell::Cell::new(None),
        })
    }

    /// The mean length of the edges of the first triangles of a mesh, when
    /// its indices have this width (1 or 2 bytes). A very large value means
    /// that the width is wrong.
    fn edge_length(&self, raw: &RawMesh, width: usize) -> f32 {
        let layout = &raw.layout;
        let mut inside = 0;
        for (n, &slot) in layout.slots.iter().enumerate() {
            if layout.kinds[n] == Field::Position {
                break;
            }
            let format = layout.formats[slot];
            let size = match format & 3 {
                3 => 4,
                2 => 2,
                _ => 1,
            };
            inside += size * ((format >> 2) as usize + 1);
        }
        let start = self.raw_data + raw.index_offset;
        let index = |k: usize| -> Option<usize> {
            if width == 2 {
                let b = self.data.get(start + 2 * k..start + 2 * k + 2)?;
                Some(u16::from_le_bytes([b[0], b[1]]) as usize)
            } else {
                self.data.get(start + k).map(|&b| b as usize)
            }
        };
        let position = |v: usize| -> Option<[f32; 3]> {
            let at = self.raw_data + layout.buffer_offset + v * layout.stride + inside;
            let b = self.data.get(at..at + 12)?;
            let f = |o: usize| f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
            Some([f(0), f(4), f(8)])
        };
        let distance = |a: [f32; 3], b: [f32; 3]| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
        let mut total = 0.0f32;
        let mut edges = 0;
        for t in 0..(raw.index_count / 3).min(200) {
            let corners: Option<Vec<[f32; 3]>> = (0..3).map(|c| index(3 * t + c).and_then(position)).collect();
            let Some(p) = corners else { return f32::MAX };
            total += distance(p[0], p[1]) + distance(p[1], p[2]) + distance(p[2], p[0]);
            edges += 3;
        }
        if edges == 0 {
            return 0.0;
        }
        let mean = total / edges as f32;
        if mean.is_finite() { mean } else { f32::MAX }
    }

    /// Reads the indices and then the vertices of all the meshes.
    ///
    /// The index lists are in one tileset for 16 bit numbers and in one tileset for
    /// 8 bit numbers. The file does not tell which one a list uses, so the
    /// width comes from the distance to the next list.
    fn read_indices(&self, raws: &mut [RawMesh], worlds: &[Affine]) -> Result<(), String> {
        let mut order: Vec<usize> = (0..raws.len()).collect();
        order.sort_by_key(|&i| raws[i].index_offset);
        let mut width = vec![0usize; raws.len()];
        for pair in order.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let gap = raws[b].index_offset.saturating_sub(raws[a].index_offset);
            let count = raws[a].index_count;
            if gap >= count * 2 && gap <= count * 2 + 3 {
                width[a] = 2;
            } else if gap >= count && gap <= count + 3 {
                width[a] = 1;
            }
        }
        let boundary = (0..raws.len())
            .filter(|&i| width[i] == 1)
            .map(|i| raws[i].index_offset)
            .min()
            .unwrap_or(usize::MAX);
        for i in 0..raws.len() {
            if width[i] == 0 {
                width[i] = if raws[i].index_offset < boundary { 2 } else { 1 };
            }
        }

        // The geometry tells better than the distance between the lists: with
        // the right width the triangles are small. A file that a tool wrote
        // can have its lists in any order.
        for (i, raw) in raws.iter().enumerate() {
            let (narrow, wide) = (self.edge_length(raw, 1), self.edge_length(raw, 2));
            if narrow < 0.7 * wide {
                width[i] = 1;
            } else if wide < 0.7 * narrow {
                width[i] = 2;
            }
        }
        // The table of relocation says it: the word of the list of indices is
        // marked as a list of 16 bit or of 8 bit numbers.
        for (i, raw) in raws.iter().enumerate() {
            let from_table = match self.command_word_kind(raw.index_start_at - self.commands) {
                Some(0x27) => Some(2),
                Some(0x28) => Some(1),
                _ => None,
            };
            if let Some(w) = from_table {
                raw.width_from_table.set(Some(w));
                if w != width[i] {
                    self.width_conflicts.set(self.width_conflicts.get() + 1);
                    self.conflict_notes.borrow_mut().push(format!(
                        "{} count {}: table says {} bytes, shape says {} (edge with 1 byte {:.1}, with 2 bytes {:.1})",
                        raw.mesh.material, raw.index_count, w, width[i], self.edge_length(raw, 1), self.edge_length(raw, 2)
                    ));
                }
                width[i] = w;
            }
        }

        for (i, raw) in raws.iter_mut().enumerate() {
            let Layout { stride, buffer_offset, slots, formats, kinds } = &raw.layout;
            let start = self.raw_data + raw.index_offset;
            let mut indices = Vec::with_capacity(raw.index_count);
            for k in 0..raw.index_count {
                let value = if width[i] == 2 {
                    let at = start + 2 * k;
                    let b = self.data.get(at..at + 2).ok_or("index outside the file")?;
                    u16::from_le_bytes([b[0], b[1]]) as u32
                } else {
                    *self.data.get(start + k).ok_or("index outside the file")? as u32
                };
                indices.push(value);
            }
            let vertex_count = indices.iter().max().map(|m| *m as usize + 1).unwrap_or(0);
            let mut mesh = Mesh {
                material: raw.mesh.material.clone(),
                texture: raw.mesh.texture.clone(),
                material_index: raw.mesh.material_index,
                bones: raw.mesh.bones.clone(),
                ..Default::default()
            };
            for v in 0..vertex_count {
                let mut at = self.raw_data + buffer_offset + v * stride;
                let mut bone = raw.fixed_bone;
                for (n, &slot) in slots.iter().enumerate() {
                    let f = formats[slot];
                    let (ty, count) = (f & 3, ((f >> 2) + 1) as usize);
                    let attribute_at = at;
                    let mut values = [0f32; 4];
                    for c in 0..count {
                        let (value, size) = match ty {
                            3 => (f32::from_le_bytes(self.take(at)?), 4),
                            2 => (i16::from_le_bytes([self.byte(at)?, self.byte(at + 1)?]) as f32, 2),
                            1 => (self.byte(at)? as f32, 1),
                            _ => (self.byte(at)? as i8 as f32, 1),
                        };
                        values[c] = value;
                        at += size;
                    }
                    match kinds[n] {
                        Field::Position => {
                            mesh.positions.push([values[0], values[1], values[2]]);
                            mesh.position_offsets.push(attribute_at);
                        }
                        Field::Normal => {
                            mesh.normals.push([values[0], values[1], values[2]]);
                            mesh.normal_offsets.push(attribute_at);
                        }
                        Field::Uv => {
                            mesh.uvs.push([values[0], values[1]]);
                            mesh.uv_offsets.push(attribute_at);
                        }
                        Field::Color => {
                            mesh.colors.push([values[0] as u8, values[1] as u8, values[2] as u8, values[3] as u8]);
                            mesh.color_offsets.push(attribute_at);
                        }
                        Field::BoneIndex => bone = values[0] as usize,
                        Field::Other => {}
                    }
                }
                // A part with one bone for each vertex takes it from the vertex, the other ones take the first of the list.
                if let Some((kind, bones)) = raw.bound.as_ref().filter(|_| !worlds.is_empty()) {
                    let place = if kind & 2 != 0 { bone } else { 0 };
                    let world = bones.get(place).and_then(|&bone| worlds.get(usize::from(bone))).copied().unwrap_or(Affine::IDENTITY);
                    mesh.spaces.push(world);
                }
            }
            if mesh.spaces.iter().all(|&space| space == Affine::IDENTITY) {
                mesh.spaces.clear();
            }
            for (v, space) in mesh.spaces.iter().enumerate() {
                if let Some(position) = mesh.positions.get_mut(v) {
                    *position = space.point(*position);
                }
                if let Some(normal) = mesh.normals.get_mut(v) {
                    let turned = space.direction(*normal);
                    let length = turned.iter().map(|n| n * n).sum::<f32>().sqrt();
                    *normal = if length > 1e-6 { turned.map(|n| n / length) } else { turned };
                }
            }
            mesh.indices = indices;
            mesh.places = Places {
                index_count_at: raw.index_count_at,
                index_start_at: raw.index_start_at,
                vertex_start_at: raw.vertex_start_at,
                indices_at: start,
                vertices_at: self.raw_data + buffer_offset,
                index_width: width[i],
                layout: format!(
                    "{}:{:?}:{:?}",
                    stride,
                    slots,
                    slots.iter().map(|&slot| formats[slot]).collect::<Vec<_>>()
                ),
                stride: *stride,
            };
            raw.mesh = mesh;
        }
        Ok(())
    }

    fn byte(&self, at: usize) -> Result<u8, String> {
        self.data.get(at).copied().ok_or_else(|| "vertex outside the file".to_string())
    }

    fn take(&self, at: usize) -> Result<[u8; 4], String> {
        let b = self.data.get(at..at + 4).ok_or("vertex outside the file")?;
        Ok([b[0], b[1], b[2], b[3]])
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// With the dump: the pictures of the areas are the ones that the shared reader of model files gives, also the pictures of the
    /// second block of raw data.
    #[test]
    fn the_pictures_of_the_areas_are_the_ones_of_the_shared_reader() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = gen6_core::Dump::open(&root).unwrap();
        let garc = gen6_core::Garc::open(&dump.archive(14)).unwrap();
        let mut compared = 0;
        for id in [0usize, 1, 2, 3, 6, 7, 39, 40] {
            let file = garc.first_file_decompressed(id).unwrap();
            let mut pending = vec![file];
            while let Some(data) = pending.pop() {
                if data.get(..4) == Some(b"BCH ") {
                    let ours = Bch::parse(&data).unwrap().textures().unwrap();
                    let shared = gen6_core::model::parse_textures(&data).unwrap();
                    assert_eq!(ours.len(), shared.len(), "file {id}");
                    for (a, b) in ours.iter().zip(&shared) {
                        assert!(a.name == b.name && a.rgba == b.rgba, "file {id}, picture {}", a.name);
                        compared += 1;
                    }
                } else if let Ok((_, parts)) = gen6_core::bundle::split(&data) {
                    pending.extend(parts.into_iter().filter(|part| part.len() < data.len()).map(|part| part.to_vec()));
                }
            }
        }
        assert!(compared > 20, "{compared} pictures");
    }
}
