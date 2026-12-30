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

//! Adds an object (a mesh) to a model file (BCH).
//!
//! The file has four sections: the content (the tables and the structures),
//! the strings, the commands for the graphics chip, and the raw data (the
//! vertices and the indices). A table says which words the game corrects when
//! it loads the file: for each one, a kind and the place of the word, counted
//! in words from the start of its section.
//!
//! The tool adds an object by copying an object that the model already has:
//! its structures keep their form, and the tool only changes what must change.
//! The new data goes at the end of each section. The sections after it move,
//! and the header follows. Every pointer that the tool writes gets its entry in
//! the table of relocation.

use crate::bch::register_places;
use crate::dict;

/// The kind of the entries of the table of relocation for the words of the
/// commands: those words are in the commands, and the kinds are 0x20 and more.
const COMMANDS_KIND: u8 = 0x20;
/// The entries for the pointers to the strings (kind 1) count their place in
/// bytes. The other entries count it in words of 4 bytes.
const STRING_KIND: u8 = 1;
/// A list of 16 bit indices, and a list of 8 bit indices.
const INDEX16: u8 = 0x27;
const INDEX8: u8 = 0x28;
/// The size of an entry of the table of the objects, in bytes.
const OBJECT_SIZE: usize = 0x38;
/// The size of the structure of the content that an object has, when the file does not
/// show another one (the objects have 0xd0 bytes, or a little less).
const BLOCK_SIZE: usize = 0xd0;
/// The alignment of the sections and of the new data.
const ALIGNMENT: usize = 0x80;
/// The size of what a material owns in the content: the block of the
/// parameters (0x110 bytes), the block of the pictures (0x30 bytes) and the
/// dictionary of the parameters of the shader. The materials of the buildings
/// all have this size (44 words of commands).
const MATERIAL_REGION: usize = 0x418;
/// The size of a material in the table of the materials of the model.
const MATERIAL_SIZE: usize = 0x2c;
/// The number of words of the main list of commands of a material.
const MATERIAL_COMMAND_WORDS: usize = 44;

/// Everything that a material is, taken from a model file, so that another
/// model file can get the same material. It has data of the game.
#[derive(Clone, Debug)]
pub struct MaterialBlob {
    /// The name of the material, and the name that the game gives to its
    /// parameters (the name with the name of the block).
    pub name: String,
    pub label: String,
    /// Where the block of the parameters was in the file that it comes from.
    pub params_at: usize,
    /// The bytes of the material in the table of the model.
    pub header: Vec<u8>,
    /// The words of the header that the game corrects: the kind and the place.
    pub header_entries: Vec<(u8, usize)>,
    /// The words of the header that name a string: the place and the text.
    pub header_strings: Vec<(usize, String)>,
    pub region: Vec<u8>,
    pub region_entries: Vec<(u8, usize)>,
    pub region_strings: Vec<(usize, String)>,
    /// The two lists of commands, one after the other: the second list (the
    /// longest) and the main list of 44 words.
    pub commands: Vec<u8>,
    /// The number of words of the second list.
    pub second_words: usize,
}

/// Where a material of a model and its block of parameters have their parts.
struct MaterialForm {
    /// The size of the material in the table of the model, and the place of its name in it.
    header: usize,
    name_at: usize,
    /// The size of the block of parameters, and the bytes of it that come before the address that the material has
    /// (the files of X and Y keep there a value that the block points to).
    region: usize,
    inside: usize,
}

impl MaterialForm {
    fn of(older: bool) -> MaterialForm {
        if older {
            MaterialForm { header: 0x58, name_at: 0x54, region: 0x3e8, inside: 8 }
        } else {
            MaterialForm { header: MATERIAL_SIZE, name_at: 0x28, region: MATERIAL_REGION, inside: 0 }
        }
    }
}

/// The geometry of the new object.
pub struct NewGeometry {
    /// The vertices, one after the other, in the format of the object that is
    /// copied.
    pub vertices: Vec<u8>,
    pub indices: Vec<u32>,
    /// The size of an index: 1 or 2 bytes.
    pub width: usize,
    /// The centre of the box of the object.
    pub centre: [f32; 3],
}

/// The place of the word of an entry of the table, in bytes from the start of
/// its section.
fn place_of(entry: u32) -> usize {
    let counted = (entry & 0x01ff_ffff) as usize;
    if (entry >> 25) as u8 == STRING_KIND { counted } else { counted * 4 }
}

fn read(b: &[u8], p: usize) -> usize {
    u32::from_le_bytes([b[p], b[p + 1], b[p + 2], b[p + 3]]) as usize
}

fn write(b: &mut [u8], p: usize, v: usize) {
    b[p..p + 4].copy_from_slice(&(v as u32).to_le_bytes());
}

use crate::edit::align;

/// A model file that grows.
struct Builder {
    /// The file as it was. The words that already exist change in it.
    bytes: Vec<u8>,
    content: usize,
    strings: usize,
    commands: usize,
    raw: usize,
    /// The end of the first block of raw data: the second block, or the table of places in X and Y.
    raw_ext: usize,
    reloc: usize,
    /// The older form of the files, the one of X and Y.
    older: bool,
    entries: Vec<u32>,
    content_extra: Vec<u8>,
    commands_extra: Vec<u8>,
    raw_extra: Vec<u8>,
    strings_extra: Vec<u8>,
    added: Vec<u32>,
}

/// True for a model file in the form of X and Y (see `gen6_core::model::Layout`).
fn is_older_form(part: &[u8]) -> bool {
    gen6_core::model::Layout::of(part).raw_second.is_none()
}

impl Builder {
    fn new(part: &[u8]) -> Result<Builder, String> {
        if part.get(..4) != Some(b"BCH\0") || part.len() < 0x44 {
            return Err("not a model file".into());
        }
        let older = is_older_form(part);
        let form = gen6_core::model::Layout::of(part);
        let reloc = read(part, form.relocation);
        let raw_ext = if older { reloc } else { read(part, 24) };
        // The newer form has a second block of raw data: the tool can grow a file where it is empty.
        if !older && (raw_ext != reloc || read(part, 48) != 0) {
            return Err("this model has a layout that the tool cannot grow".into());
        }
        let reloc_length = read(part, form.relocation_length);
        let entries = (0..reloc_length / 4).map(|i| read(part, reloc + 4 * i) as u32).collect();
        Ok(Builder {
            bytes: part.to_vec(),
            content: read(part, 8),
            strings: read(part, 12),
            commands: read(part, 16),
            raw: read(part, 20),
            raw_ext,
            reloc,
            older,
            entries,
            content_extra: Vec::new(),
            commands_extra: Vec::new(),
            raw_extra: Vec::new(),
            strings_extra: Vec::new(),
            added: Vec::new(),
        })
    }

    fn content_span(&self) -> usize {
        self.strings - self.content
    }

    fn commands_span(&self) -> usize {
        self.raw - self.commands
    }

    fn strings_span(&self) -> usize {
        self.commands - self.strings
    }

    /// The text at a place of the strings (a text ends with a zero byte).
    fn text_at(&self, offset: usize) -> String {
        let all = &self.bytes[self.strings..self.commands];
        let tail = all.get(offset..).unwrap_or(&[]);
        let end = tail.iter().position(|&c| c == 0).unwrap_or(tail.len());
        String::from_utf8_lossy(&tail[..end]).into_owned()
    }

    /// The place of a text in the strings: the one that is there, or a new
    /// one at the end.
    fn string_offset(&mut self, text: &str) -> usize {
        // The texts that are there start after a zero byte (or at the start).
        let all = &self.bytes[self.strings..self.commands];
        let mut start = 0;
        for (at, &c) in all.iter().enumerate() {
            if c == 0 {
                if at > start && &all[start..at] == text.as_bytes() {
                    return start;
                }
                start = at + 1;
            }
        }
        // A text that was added before.
        let mut start = 0;
        let extra = &self.strings_extra;
        for (at, &c) in extra.iter().enumerate() {
            if c == 0 {
                if at > start && &extra[start..at] == text.as_bytes() {
                    return self.strings_span() + start;
                }
                start = at + 1;
            }
        }
        let at = self.strings_span() + self.strings_extra.len();
        self.strings_extra.extend_from_slice(text.as_bytes());
        self.strings_extra.push(0);
        at
    }

    /// The place that the next data of the content will have.
    fn next_content(&self) -> usize {
        align(self.content_span() + self.content_extra.len(), 16)
    }

    /// The place that the next data of the commands will have.
    fn next_commands(&self) -> usize {
        align(self.commands_span() + self.commands_extra.len(), 16)
    }

    fn raw_first(&self) -> usize {
        self.raw_ext - self.raw
    }

    fn content_word(&self, offset: usize) -> usize {
        read(&self.bytes, self.content + offset)
    }

    fn set_content_word(&mut self, offset: usize, value: usize) {
        write(&mut self.bytes, self.content + offset, value);
    }

    /// Adds data at the end of the content. Returns the place of the data,
    /// from the start of the content.
    fn push_content(&mut self, data: &[u8]) -> usize {
        while (self.content_span() + self.content_extra.len()) % 16 != 0 {
            self.content_extra.push(0);
        }
        let at = self.content_span() + self.content_extra.len();
        self.content_extra.extend_from_slice(data);
        at
    }

    fn push_commands(&mut self, data: &[u8]) -> usize {
        while (self.commands_span() + self.commands_extra.len()) % 16 != 0 {
            self.commands_extra.push(0);
        }
        let at = self.commands_span() + self.commands_extra.len();
        self.commands_extra.extend_from_slice(data);
        at
    }

    fn push_raw(&mut self, data: &[u8]) -> usize {
        while (self.raw_first() + self.raw_extra.len()) % 16 != 0 {
            self.raw_extra.push(0);
        }
        let at = self.raw_first() + self.raw_extra.len();
        self.raw_extra.extend_from_slice(data);
        at
    }

    /// The entries of the table of relocation for words of one section, in a
    /// range of bytes from the start of the section: the kind and the place.
    fn entries_in(&self, commands: bool, from: usize, to: usize) -> Vec<(u8, usize)> {
        self.entries
            .iter()
            .filter_map(|&e| {
                let kind = (e >> 25) as u8;
                let place = place_of(e);
                ((kind >= COMMANDS_KIND) == commands && place >= from && place < to).then_some((kind, place))
            })
            .collect()
    }

    fn add_entry(&mut self, kind: u8, place: usize) {
        let counted = if kind == STRING_KIND { place } else { place / 4 };
        self.added.push((u32::from(kind) << 25) | counted as u32);
    }

    /// Builds the new file.
    fn finish(self) -> Vec<u8> {
        let content_pad = align(self.content_extra.len(), ALIGNMENT);
        let strings_pad = align(self.strings_extra.len(), ALIGNMENT);
        let commands_pad = align(self.commands_extra.len(), ALIGNMENT);
        let old = &self.bytes;
        let mut out = old[..self.strings].to_vec();
        out.extend_from_slice(&self.content_extra);
        out.resize(self.strings + content_pad, 0);
        let strings = out.len();
        out.extend_from_slice(&old[self.strings..self.commands]);
        out.extend_from_slice(&self.strings_extra);
        out.resize(strings + self.strings_span() + strings_pad, 0);
        let commands = out.len();
        out.extend_from_slice(&old[self.commands..self.raw]);
        out.extend_from_slice(&self.commands_extra);
        out.resize(commands + self.commands_span() + commands_pad, 0);
        let raw = out.len();
        out.extend_from_slice(&old[self.raw..self.raw_ext]);
        out.extend_from_slice(&self.raw_extra);
        let raw_length = self.raw_first() + self.raw_extra.len();
        out.resize(align(raw + raw_length, ALIGNMENT), 0);
        let reloc = out.len();

        // The entries of the commands come first, in the order of their place.
        let mut entries: Vec<u32> = self.entries.iter().chain(&self.added).copied().collect();
        let (mut in_commands, in_content): (Vec<u32>, Vec<u32>) = entries.drain(..).partition(|e| (e >> 25) as u8 >= COMMANDS_KIND);
        in_commands.sort_by_key(|e| e & 0x01ff_ffff);
        for e in in_commands.iter().chain(&in_content) {
            out.extend_from_slice(&e.to_le_bytes());
        }
        let reloc_length = 4 * (in_commands.len() + in_content.len());
        out.resize(align(out.len(), ALIGNMENT), 0);

        write(&mut out, 12, strings);
        write(&mut out, 16, commands);
        write(&mut out, 20, raw);
        // The places of the header: the older form has one word less, for the second block of raw data.
        let older = usize::from(self.older);
        write(&mut out, 24, reloc);
        if !self.older {
            write(&mut out, 28, reloc);
        }
        write(&mut out, 32 - 4 * older, self.content_span() + content_pad);
        if !self.strings_extra.is_empty() {
            write(&mut out, 36 - 4 * older, self.strings_span() + self.strings_extra.len());
        }
        write(&mut out, 40 - 4 * older, self.commands_span() + commands_pad);
        write(&mut out, 44 - 4 * older, raw_length);
        write(&mut out, 52 - 8 * older, reloc_length);
        let _ = self.reloc;
        out
    }
}

/// Adds an object to the model that is in `part`. The new object is a copy of
/// the object number `source`, with the geometry that is given: it has the same
/// material and goes at the end of the group of the source in the table of the
/// objects. Returns the new file and the number of the new object in the table.
pub fn add_object(part: &[u8], source: usize, geometry: &NewGeometry) -> Result<(Vec<u8>, usize), String> {
    add_object_with(part, source, None, geometry, None)
}

/// Like `add_object`. The new object can go in another group of drawing than
/// the group of the object that is copied, and it can have a material that the
/// model does not have: the model then gets it too.
pub fn add_object_with(
    part: &[u8],
    source: usize,
    group_to_use: Option<usize>,
    geometry: &NewGeometry,
    material: Option<&MaterialBlob>,
) -> Result<(Vec<u8>, usize), String> {
    let mut b = Builder::new(part)?;
    let table = b.content_word(0);
    let model = b.content_word(table);
    let objects = b.content_word(model + 0x40);
    let count = b.content_word(model + 0x44);
    if source >= count {
        return Err("no such object".into());
    }
    let old_entry = |b: &Builder, i: usize| -> Vec<usize> { (0..14).map(|j| b.content_word(objects + OBJECT_SIZE * i + 4 * j)).collect() };
    let entry = old_entry(&b, source);

    // The groups of the table: the model keeps the start and the end of each.
    let bounds: Vec<usize> = (0..8).map(|k| b.content_word(model + 0x48 + 4 * k)).collect();
    let source_place = objects + OBJECT_SIZE * source;
    let group = match group_to_use {
        Some(g) if g < 4 => g,
        _ => (0..4)
            .find(|&g| bounds[2 * g] <= source_place && source_place < bounds[2 * g + 1])
            .ok_or("the object is in no group")?,
    };
    let insert_place = bounds[2 * group + 1];
    let insert_at = (insert_place - objects) / OBJECT_SIZE;

    // The size of the structure of the content of an object.
    let mut starts: Vec<usize> = (0..count).map(|i| old_entry(&b, i)[4]).collect();
    starts.sort_unstable();
    let block_size = starts.iter().find(|&&s| s > entry[4]).map_or(BLOCK_SIZE, |&next| next - entry[4]);
    // The last object of the original model is followed by other data before the objects that
    // were added: that gap is not its structure, which has the usual size.
    let block_size = if block_size > 4 * BLOCK_SIZE { BLOCK_SIZE } else { block_size };

    // 1. The data of the geometry, in the raw data.
    let vertices_at = b.push_raw(&geometry.vertices);
    let mut index_bytes = Vec::new();
    for &i in &geometry.indices {
        if geometry.width == 2 {
            index_bytes.extend_from_slice(&(i as u16).to_le_bytes());
        } else {
            index_bytes.push(i as u8);
        }
    }
    let indices_at = b.push_raw(&index_bytes);

    // 2. The commands of the vertices: the same, with the place of the new
    // vertices.
    let (vertex_commands, vertex_words) = (entry[2], entry[3]);
    let words_of = |b: &Builder, at: usize, words: usize| -> Vec<u32> {
        (0..words).map(|k| read(&b.bytes, b.commands + at + 4 * k) as u32).collect()
    };
    let mut vertex_list = words_of(&b, vertex_commands, vertex_words);
    let places = register_places(&vertex_list);
    let start_word = *places.get(&0x203).ok_or("the commands have no place for the vertices")?;
    vertex_list[start_word] = vertices_at as u32;
    let new_vertex_commands = b.push_commands(&to_bytes(&vertex_list));
    for (kind, place) in b.entries_in(true, vertex_commands, vertex_commands + 4 * vertex_words) {
        b.add_entry(kind, new_vertex_commands + (place - vertex_commands));
    }

    // 3. The commands that follow the drawing.
    let (end_commands, end_words) = (entry[6], entry[7]);
    let end_list = words_of(&b, end_commands, end_words);
    let new_end_commands = b.push_commands(&to_bytes(&end_list));
    for (kind, place) in b.entries_in(true, end_commands, end_commands + 4 * end_words) {
        b.add_entry(kind, new_end_commands + (place - end_commands));
    }

    // 4. The structure of the face, and its commands.
    let face_commands = b.content_word(entry[4] + 0x2c);
    let face_words = b.content_word(entry[4] + 0x30);
    let mut face_list = words_of(&b, face_commands, face_words);
    let places = register_places(&face_list);
    face_list[*places.get(&0x227).ok_or("no place for the indices")?] = indices_at as u32;
    face_list[*places.get(&0x228).ok_or("no place for the number of indices")?] = geometry.indices.len() as u32;
    let new_face_commands = b.push_commands(&to_bytes(&face_list));
    let index_kind = if geometry.width == 2 { INDEX16 } else { INDEX8 };
    for (kind, place) in b.entries_in(true, face_commands, face_commands + 4 * face_words) {
        let kind = if kind == INDEX16 || kind == INDEX8 { index_kind } else { kind };
        b.add_entry(kind, new_face_commands + (place - face_commands));
    }
    let mut block = b.bytes[b.content + entry[4]..b.content + entry[4] + block_size].to_vec();
    let content_entries = b.entries_in(false, entry[4], entry[4] + block_size);
    // The pointers that stay inside the structure follow the copy.
    let new_block = b.content_span() + b.content_extra.len();
    let new_block = new_block.div_ceil(16) * 16;
    for &(kind, place) in &content_entries {
        let inside = place - entry[4];
        let value = read(&block, inside);
        if kind == 0 && value >= entry[4] && value < entry[4] + block_size {
            write(&mut block, inside, value - entry[4] + new_block);
        }
    }
    write(&mut block, 0x2c, new_face_commands);
    let placed = b.push_content(&block);
    debug_assert_eq!(placed, new_block);
    for &(kind, place) in &content_entries {
        b.add_entry(kind, new_block + (place - entry[4]));
    }

    // 5. The entry of the new object.
    let mut new_entry = entry.clone();
    if let Some(blob) = material {
        let index = add_material(&mut b, model, blob)?;
        new_entry[0] = (entry[0] & 0xffff_0000) | index;
    }
    new_entry[2] = new_vertex_commands;
    new_entry[4] = new_block;
    new_entry[6] = new_end_commands;
    if entry[13] >= entry[4] && entry[13] < entry[4] + block_size {
        new_entry[13] = entry[13] - entry[4] + new_block;
    }
    for (k, c) in geometry.centre.iter().enumerate() {
        new_entry[8 + k] = c.to_bits() as usize;
    }

    // 6. The new table of the objects, with the new object after the last
    // object of its group.
    let mut table_bytes = Vec::with_capacity((count + 1) * OBJECT_SIZE);
    for i in 0..=count {
        let words = if i == insert_at {
            new_entry.clone()
        } else {
            old_entry(&b, if i > insert_at { i - 1 } else { i })
        };
        for w in words {
            table_bytes.extend_from_slice(&(w as u32).to_le_bytes());
        }
    }
    let new_table = b.push_content(&table_bytes);
    // The words of the table that the game corrects.
    let table_entries = b.entries_in(false, objects, objects + count * OBJECT_SIZE);
    for &(kind, place) in &table_entries {
        let (index, inside) = ((place - objects) / OBJECT_SIZE, (place - objects) % OBJECT_SIZE);
        let new_index = if index >= insert_at { index + 1 } else { index };
        b.add_entry(kind, new_table + new_index * OBJECT_SIZE + inside);
    }
    for (kind, place) in table_entries.iter().filter(|(_, p)| (p - objects) / OBJECT_SIZE == source) {
        b.add_entry(*kind, new_table + insert_at * OBJECT_SIZE + (place - objects) % OBJECT_SIZE);
    }

    // 7. The header of the model: the table, the number of objects and the
    // groups.
    // The game keeps a little memory for each object while it draws: the
    // header says how much (8 bytes) and how many addresses (2). Both grow with
    // the number of objects. If they do not, the game writes outside its
    // memory.
    // The maps of X and Y keep no such sizes in their header (it is shorter: these places are in the content).
    if !b.older {
        let memory = read(&b.bytes, 56);
        write(&mut b.bytes, 56, memory + 8);
        let addresses = u16::from_le_bytes([b.bytes[66], b.bytes[67]]);
        b.bytes[66..68].copy_from_slice(&(addresses + 2).to_le_bytes());
    }
    b.set_content_word(model + 0x40, new_table);
    b.set_content_word(model + 0x44, count + 1);
    for (k, &p) in bounds.iter().enumerate() {
        let shifted = if p >= insert_place { p + OBJECT_SIZE } else { p };
        b.set_content_word(model + 0x48 + 4 * k, new_table + (shifted - objects));
    }
    Ok((b.finish(), insert_at))
}

/// The names of a dictionary (a tree of names) and the places of the names in
/// the strings, in the order of the table: the node k + 1 is the name k.
fn read_dictionary(b: &Builder, at: usize, count: usize) -> Vec<(String, u32)> {
    (1..=count)
        .map(|k| {
            let offset = b.content_word(at + 12 * k + 8);
            (b.text_at(offset), offset as u32)
        })
        .collect()
}

/// Puts the nodes of a dictionary in the content and gives their entries in
/// the table of relocation: each name is a string. Returns the place.
fn push_dictionary(b: &mut Builder, names: &[(String, u32)]) -> usize {
    let texts: Vec<&[u8]> = names.iter().map(|(n, _)| n.as_bytes()).collect();
    let offsets: Vec<u32> = names.iter().map(|(_, o)| *o).collect();
    let nodes = dict::build(&texts, &offsets);
    let bytes: Vec<u8> = nodes.iter().flat_map(|n| n.to_bytes()).collect();
    let at = b.push_content(&bytes);
    for k in 1..nodes.len() {
        b.add_entry(STRING_KIND, at + 12 * k + 8);
    }
    at
}

/// Gives the model a material that it does not have: the blob comes from
/// another model. Returns the number of the new material.
fn add_material(b: &mut Builder, model: usize, blob: &MaterialBlob) -> Result<usize, String> {
    let n = b.content_word(model + 0x38);
    let old_headers = b.content_word(model + 0x34);
    // The tables at the top of the content: the materials are the second kind,
    // with a table of pointers to their blocks of parameters, and a dictionary.
    let (top_pointers, top_count, top_dictionary) = (b.content_word(12), b.content_word(16), b.content_word(20));
    if top_count != n {
        return Err("the model has two different numbers of materials".into());
    }
    let form = MaterialForm::of(b.older);
    if blob.region.len() != form.region || blob.header.len() != form.header {
        return Err("the material has a size that the tool does not know".into());
    }

    // The block of the material in the content.
    let region_at = b.next_content();
    let second_at = b.next_commands();
    let main_at = second_at + 4 * blob.second_words;
    let mut region = blob.region.clone();
    for &(kind, at) in &blob.region_entries {
        let value = read(&region, at);
        match kind {
            0 => {
                if value < blob.params_at || value >= blob.params_at + form.region {
                    return Err("a pointer of the material goes outside of its block".into());
                }
                write(&mut region, at, value - blob.params_at + region_at);
            }
            2 | 3 => write(&mut region, at, second_at),
            _ => {}
        }
    }
    for (at, text) in &blob.region_strings {
        // The name of a picture of X and Y can be the first of the table, at 0.
        let offset = if read(&region, *at) == 0 && !b.older { 0 } else { b.string_offset(text) };
        write(&mut region, *at, offset);
    }
    let placed = b.push_content(&region);
    debug_assert_eq!(placed, region_at);
    for &(kind, at) in &blob.region_entries {
        b.add_entry(kind, region_at + at);
    }
    let placed = b.push_commands(&blob.commands);
    debug_assert_eq!(placed, second_at);

    // The entry of the material in the table of the model.
    let mut header = blob.header.clone();
    write(&mut header, 0, region_at + form.inside);
    write(&mut header, 0x10, main_at);
    // The older form keeps the settings of its pictures in the material itself.
    if !b.older {
        write(&mut header, 0x18, region_at + 0x110);
    }
    for (at, text) in &blob.header_strings {
        let offset = if read(&header, *at) == 0 && !b.older { 0 } else { b.string_offset(text) };
        write(&mut header, *at, offset);
    }

    // The table of the materials of the model, with the new one at the end.
    let mut table: Vec<u8> = b.bytes[b.content + old_headers..b.content + old_headers + n * form.header].to_vec();
    table.extend_from_slice(&header);
    let new_headers = b.push_content(&table);
    for (kind, place) in b.entries_in(false, old_headers, old_headers + n * form.header) {
        b.add_entry(kind, new_headers + (place - old_headers));
    }
    for &(kind, at) in &blob.header_entries {
        b.add_entry(kind, new_headers + n * form.header + at);
    }

    // The table of pointers at the top: the old blocks, then the new one.
    let mut pointers: Vec<u32> = (0..n).map(|i| b.content_word(top_pointers + 4 * i) as u32).collect();
    pointers.push((region_at + form.inside) as u32);
    let new_pointers = b.push_content(&to_bytes(&pointers));
    for i in 0..pointers.len() {
        b.add_entry(0, new_pointers + 4 * i);
    }

    // The two dictionaries: the names of the parameters (at the top) and the
    // names of the materials (in the model).
    let label_offset = b.string_offset(&blob.label) as u32;
    let mut labels = read_dictionary(b, top_dictionary, n);
    labels.push((blob.label.clone(), label_offset));
    let new_top = push_dictionary(b, &labels);
    let local_tree = b.content_word(model + 0x3c);
    let name_offset = b.string_offset(&blob.name) as u32;
    let mut names = read_dictionary(b, local_tree, n);
    names.push((blob.name.clone(), name_offset));
    let new_local = push_dictionary(b, &names);

    b.set_content_word(12, new_pointers);
    b.set_content_word(16, n + 1);
    b.set_content_word(20, new_top);
    b.set_content_word(model + 0x34, new_headers);
    b.set_content_word(model + 0x38, n + 1);
    b.set_content_word(model + 0x3c, new_local);
    Ok(n)
}

/// A picture of a file of pictures (the part 11 of an tileset pack), with what
/// another file needs to get the same picture. It has data of the game.
#[derive(Clone, Debug)]
pub struct TextureBlob {
    pub name: String,
    /// The word of the structure of the picture that tells its kind.
    pub kind_word: u32,
    /// The three lists of commands of the picture (0x30 bytes each).
    pub commands: Vec<u8>,
    /// The data of the picture (and of its smaller copies, when it has some).
    pub raw: Vec<u8>,
}

/// How a picture of a file of pictures is described: the words of each of its three lists of commands, and the place
/// (in bytes, from the start of a list) of the word that holds the place of the data.
struct TextureForm {
    words: usize,
    address_at: usize,
    /// The kind of the mark of this word in the table of relocation.
    kind: u8,
}

impl TextureForm {
    /// The files of X and Y have shorter lists.
    fn of(older: bool) -> TextureForm {
        if older {
            TextureForm { words: 8, address_at: 8, kind: 0x24 }
        } else {
            TextureForm { words: 12, address_at: 16, kind: 0x25 }
        }
    }

    /// The size of one list, in bytes.
    fn size(&self) -> usize {
        4 * self.words
    }
}

/// Takes the pictures with these names out of a file of pictures.
pub fn read_textures(part: &[u8], wanted: &[String]) -> Result<Vec<TextureBlob>, String> {
    let b = Builder::new(part)?;
    let form = TextureForm::of(b.older);
    let table = b.content_word(0x24);
    let count = b.content_word(0x28);
    let raw_length = b.raw_ext - b.raw;
    // The place of the data of each picture, to know how long each one is.
    let mut places = Vec::new();
    for i in 0..count {
        let desc = b.content_word(table + 4 * i);
        let list = b.commands + b.content_word(desc);
        places.push(read(&b.bytes, list + form.address_at));
    }
    let mut found = Vec::new();
    for i in 0..count {
        let desc = b.content_word(table + 4 * i);
        let name = b.text_at(b.content_word(desc + 28));
        if !wanted.contains(&name) || found.iter().any(|t: &TextureBlob| t.name == name) {
            continue;
        }
        // A cube of pictures (the reflections) has the list of the first unit only, with its six faces. It is not copied: the
        // models take the one of the same name that the world has.
        if b.content_word(desc + 12) == 0 {
            continue;
        }
        let mut commands = Vec::new();
        for k in 0..3 {
            if b.content_word(desc + 8 * k + 4) != form.words {
                return Err(format!("the picture {name} has a list of commands of another size"));
            }
            let at = b.commands + b.content_word(desc + 8 * k);
            commands.extend_from_slice(b.bytes.get(at..at + form.size()).ok_or("a list of commands is cut")?);
        }
        let start = places[i];
        let end = places.iter().copied().filter(|&p| p > start).min().unwrap_or(raw_length);
        let raw = b.bytes.get(b.raw + start..b.raw + end).ok_or("the data of a picture is cut")?.to_vec();
        found.push(TextureBlob { name, kind_word: b.content_word(desc + 24) as u32, commands, raw });
    }
    Ok(found)
}

/// The names of the pictures of a file of pictures.
pub fn texture_names(part: &[u8]) -> Result<Vec<String>, String> {
    let b = Builder::new(part)?;
    let count = b.content_word(0x28);
    Ok(read_dictionary(&b, b.content_word(0x2c), count).into_iter().map(|(n, _)| n).collect())
}

/// Gives a file of pictures the pictures that it does not have.
pub fn add_textures(part: &[u8], blobs: &[TextureBlob]) -> Result<Vec<u8>, String> {
    let mut b = Builder::new(part)?;
    let form = TextureForm::of(b.older);
    let count = b.content_word(0x28);
    let old_table = b.content_word(0x24);
    let mut names = read_dictionary(&b, b.content_word(0x2c), count);
    let mut table: Vec<u32> = (0..count).map(|i| b.content_word(old_table + 4 * i) as u32).collect();
    let mut added = 0;
    for blob in blobs {
        if names.iter().any(|(n, _)| *n == blob.name) {
            continue;
        }
        if blob.commands.len() != 3 * form.size() {
            return Err(format!("the picture {} has no lists of commands", blob.name));
        }
        // The data of the picture, with the alignment that the graphics chip likes.
        while (b.raw_first() + b.raw_extra.len()) % 0x80 != 0 {
            b.raw_extra.push(0);
        }
        let raw_at = b.push_raw(&blob.raw);
        let mut commands = blob.commands.clone();
        for k in 0..3 {
            write(&mut commands, form.size() * k + form.address_at, raw_at);
        }
        let commands_at = b.push_commands(&commands);
        for k in 0..3 {
            b.add_entry(form.kind, commands_at + form.size() * k + form.address_at);
        }
        let name_at = b.string_offset(&blob.name);
        let words = [
            commands_at as u32,
            form.words as u32,
            (commands_at + form.size()) as u32,
            form.words as u32,
            (commands_at + 2 * form.size()) as u32,
            form.words as u32,
            blob.kind_word,
            name_at as u32,
        ];
        let desc_at = b.push_content(&to_bytes(&words));
        for k in 0..3 {
            b.add_entry(2, desc_at + 8 * k);
        }
        b.add_entry(STRING_KIND, desc_at + 28);
        table.push(desc_at as u32);
        names.push((blob.name.clone(), name_at as u32));
        added += 1;
    }
    if added == 0 {
        return Ok(part.to_vec());
    }
    let new_table = b.push_content(&to_bytes(&table));
    for i in 0..table.len() {
        b.add_entry(0, new_table + 4 * i);
    }
    let new_dictionary = push_dictionary(&mut b, &names);
    b.set_content_word(0x24, new_table);
    b.set_content_word(0x28, table.len());
    b.set_content_word(0x2c, new_dictionary);
    let older = b.older;
    let mut out = b.finish();
    // The header of the files of X and Y does not give these numbers.
    if older {
        return Ok(out);
    }
    // Two numbers of the header grow with the pictures: 12 for each (word 56)
    // and 3 for each (half word 66). The game reads them when it loads the file.
    let words = read(&out, 56) + 12 * added;
    write(&mut out, 56, words);
    let halves = u16::from_le_bytes([out[66], out[67]]) as usize + 3 * added;
    out[66..68].copy_from_slice(&(halves as u16).to_le_bytes());
    Ok(out)
}

/// Gives the first picture of the material `from` the one of the material `like`, in place: only the name that the
/// material has for it changes.
pub fn use_texture(part: &mut [u8], from: usize, like: usize) -> Result<(), String> {
    let (from_at, like_at) = {
        let b = Builder::new(part)?;
        let model = b.content_word(b.content_word(0));
        let count = b.content_word(model + 0x38);
        if from >= count || like >= count {
            return Err("no such material".into());
        }
        let form = gen6_core::model::Layout::of(part);
        let place = |index: usize| b.content + b.content_word(model + 0x34) + form.material_size * index + form.material_pictures;
        (place(from), place(like))
    };
    if from_at.max(like_at) + 4 > part.len() {
        return Err("the material is cut".into());
    }
    part.copy_within(like_at..like_at + 4, from_at);
    Ok(())
}

/// Takes a material out of a model file, to give it to another one.
pub fn read_material(part: &[u8], index: usize) -> Result<MaterialBlob, String> {
    let b = Builder::new(part)?;
    let table = b.content_word(0);
    let model = b.content_word(table);
    let n = b.content_word(model + 0x38);
    if index >= n {
        return Err("no such material".into());
    }
    let form = MaterialForm::of(b.older);
    let place = b.content_word(model + 0x34) + form.header * index;
    let header: Vec<u8> = b.bytes[b.content + place..b.content + place + form.header].to_vec();
    if read(&header, 0x14) != MATERIAL_COMMAND_WORDS {
        return Err("this material is not one of the buildings (it has another list of commands)".into());
    }
    let params = read(&header, 0).checked_sub(form.inside).ok_or("the block of the material is cut")?;
    if params + form.region > b.content_span() {
        return Err("the block of the material is cut".into());
    }
    let region: Vec<u8> = b.bytes[b.content + params..b.content + params + form.region].to_vec();
    let (second_off, second_words) = (read(&region, form.inside + 0xc8), read(&region, form.inside + 0xcc));
    let main_off = read(&header, 0x10);
    // The two lists of X and Y are in two places: the copy puts them one after the other.
    if !b.older && second_off + 4 * second_words != main_off {
        return Err("the two lists of commands of the material do not follow each other".into());
    }
    let end = main_off + 4 * MATERIAL_COMMAND_WORDS;
    if b.commands + end > b.raw || b.commands + second_off + 4 * second_words > b.raw {
        return Err("the commands of the material are cut".into());
    }
    let mut commands = b.bytes[b.commands + second_off..b.commands + second_off + 4 * second_words].to_vec();
    commands.extend_from_slice(&b.bytes[b.commands + main_off..b.commands + end]);

    let text_of = |word: usize| b.text_at(word);
    let header_entries: Vec<(u8, usize)> = b
        .entries_in(false, place, place + form.header)
        .into_iter()
        .map(|(k, p)| (k, p - place))
        .collect();
    let region_entries: Vec<(u8, usize)> = b
        .entries_in(false, params, params + form.region)
        .into_iter()
        .map(|(k, p)| (k, p - params))
        .collect();
    let strings_of = |entries: &[(u8, usize)], bytes: &[u8]| -> Vec<(usize, String)> {
        entries.iter().filter(|(k, _)| *k == STRING_KIND).map(|(_, at)| (*at, text_of(read(bytes, *at)))).collect()
    };
    Ok(MaterialBlob {
        name: text_of(read(&header, form.name_at)),
        label: text_of(read(&region, form.inside + 0x108)),
        params_at: params,
        header_strings: strings_of(&header_entries, &header),
        header_entries,
        region_strings: strings_of(&region_entries, &region),
        region_entries,
        header,
        region,
        commands,
        second_words,
    })
}

/// The kinds of the entries whose word is a place in the raw data: the vertices and the indices.
const RAW_KINDS: [u8; 4] = [0x26, INDEX16, INDEX8, 0x2e];

/// The model file without the data that no object draws from: each change of an object writes new data at the end and
/// leaves the old one, and the game has little room for a block. None when nothing can be taken away, or when the
/// file points into its raw data in a way that the tool does not know.
pub fn compact(part: &[u8]) -> Result<Option<Vec<u8>>, String> {
    let b = Builder::new(part)?;
    // The data that is drawn from: where it starts in the raw data, and its length.
    let mut used: std::collections::BTreeMap<usize, usize> = Default::default();
    for mesh in crate::bch::Bch::parse(part)?.meshes_with_faces()? {
        let stride: usize = mesh.places.layout.split(':').next().and_then(|s| s.parse().ok()).ok_or("a mesh has no layout")?;
        for (at, length) in [(mesh.places.vertices_at, mesh.positions.len() * stride), (mesh.places.indices_at, mesh.indices.len() * mesh.places.index_width)] {
            let start = at.checked_sub(b.raw).ok_or("data outside of the raw data")?;
            let known = used.entry(start).or_insert(0);
            *known = (*known).max(length);
        }
    }
    let mut pointers = Vec::new();
    for &e in &b.entries {
        let kind = (e >> 25) as u8;
        if kind < 0x24 {
            continue;
        }
        if !RAW_KINDS.contains(&kind) {
            return Ok(None);
        }
        let at = b.commands + place_of(e);
        let word = read(part, at);
        if !used.contains_key(&(word & 0x7fff_ffff)) {
            return Ok(None);
        }
        pointers.push((at, word));
    }
    let mut raw = Vec::new();
    let mut moved = std::collections::HashMap::new();
    for (&start, &length) in &used {
        raw.resize(align(raw.len(), 16), 0);
        moved.insert(start, raw.len());
        // A mesh without a triangle keeps a place that exists.
        let length = length.max(16);
        raw.extend_from_slice(part.get(b.raw + start..(b.raw + start + length).min(b.raw_ext)).ok_or("data outside of the raw data")?);
    }
    // The places of the header: one word sooner in X and Y, two for the length of the table of relocation.
    let form = gen6_core::model::Layout::of(part);
    let length_at = 44 - 4 * usize::from(b.older);
    if align(raw.len(), ALIGNMENT) >= align(read(part, length_at), ALIGNMENT) {
        return Ok(None);
    }
    let mut out = part[..b.raw].to_vec();
    for (at, word) in pointers {
        write(&mut out, at, moved[&(word & 0x7fff_ffff)] | (word & 0x8000_0000));
    }
    let raw_length = raw.len();
    out.extend_from_slice(&raw);
    out.resize(align(out.len(), ALIGNMENT), 0);
    let reloc = out.len();
    out.extend_from_slice(part.get(b.reloc..b.reloc + read(part, form.relocation_length)).ok_or("the table of relocation is cut")?);
    out.resize(align(out.len(), ALIGNMENT), 0);
    write(&mut out, 24, reloc);
    if !b.older {
        write(&mut out, 28, reloc);
    }
    write(&mut out, length_at, raw_length);
    Ok(Some(out))
}

/// Gives a material that was taken from a file another name, so that it can go beside the one that it comes from.
pub fn rename_material(blob: &mut MaterialBlob, name: &str) {
    let label = blob.label.replace(&blob.name, name);
    // In the header, only the name of the material changes: a picture can have the same name and keeps it.
    let name_at = MaterialForm::of(blob.header.len() != MATERIAL_SIZE).name_at;
    let header = blob.header_strings.iter_mut().filter(|(at, _)| *at == name_at);
    for (_, text) in header.chain(blob.region_strings.iter_mut()) {
        if *text == blob.name {
            *text = name.to_string();
        } else if *text == blob.label {
            *text = label.clone();
        }
    }
    (blob.name, blob.label) = (name.to_string(), label);
}

/// Makes a material mix with what is behind it by its opacity.
pub fn mix_by_opacity(blob: &mut MaterialBlob) -> Result<(), String> {
    // The register of the factors of the mix: the opacity of the new pixel, and one minus it for the one behind.
    const FACTORS: u16 = 0x101;
    const BY_OPACITY: u32 = 0x7676_0000;
    let words: Vec<u32> = blob.commands.chunks_exact(4).map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]])).collect();
    let second = blob.second_words.min(words.len());
    let mut found = false;
    for (from, list) in [(0, &words[..second]), (second, &words[second..])] {
        if let Some(&at) = register_places(list).get(&FACTORS) {
            blob.commands[4 * (from + at)..4 * (from + at + 1)].copy_from_slice(&BY_OPACITY.to_le_bytes());
            found = true;
        }
    }
    if found { Ok(()) } else { Err("the material does not say how it mixes".into()) }
}

/// Gives each object of the model the order of drawing of its group, as in all the models of the game: an object that
/// keeps the order of the one that it was copied from is drawn among the objects of another group.
pub fn order_by_group(part: &mut [u8]) {
    let word = |part: &[u8], at: usize| part.get(at..at + 4).map_or(0, |w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]) as usize);
    let content = word(part, 8);
    let model = content + word(part, content + word(part, content));
    let (objects, count) = (content + word(part, model + 0x40), word(part, model + 0x44));
    for object in 0..count {
        let at = objects + OBJECT_SIZE * object;
        let group = (0..4).find(|g| (content + word(part, model + 0x48 + 8 * g)..content + word(part, model + 0x4c + 8 * g)).contains(&at));
        if let (Some(group), Some(order)) = (group, part.get_mut(at + 7)) {
            *order = group as u8;
        }
    }
}

fn to_bytes(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

/// Looks for what is wrong in a model file, without the game: every word that
/// the table of relocation names must point inside its target section, and every
/// object must have the same words in the table as the others. Returns the
/// problems that it found.
pub fn validate(part: &[u8]) -> Vec<String> {
    let mut problems = Vec::new();
    let b = match Builder::new(part) {
        Ok(b) => b,
        Err(message) => return vec![message],
    };
    let (content_span, commands_span) = (b.content_span(), b.commands_span());
    // The lengths of the header: one word sooner in X and Y.
    let older = 4 * usize::from(b.older);
    let raw_length = read(part, 44 - older);
    if read(part, 32 - older) > content_span || read(part, 40 - older) > commands_span {
        problems.push("a length in the header is bigger than its section".into());
    }
    for &e in &b.entries {
        let kind = (e >> 25) as u8;
        let place = place_of(e);
        let (limit, name) = if kind >= COMMANDS_KIND { (commands_span, "commands") } else { (content_span, "content") };
        if place + 4 > limit {
            problems.push(format!("an entry of kind {kind:#x} is outside the {name}: {place:#x}"));
            continue;
        }
        let word = if kind >= COMMANDS_KIND { read(part, b.commands + place) } else { read(part, b.content + place) };
        let bad = match kind {
            0 => word > content_span,
            2 => word > commands_span,
            1 => word > b.commands - b.strings,
            0x26 | 0x27 | 0x28 | 0x2e => word > raw_length,
            _ => false,
        };
        if bad {
            problems.push(format!("a word of kind {kind:#x} at {name}+{place:#x} points outside: {word:#x}"));
        }
    }
    // The memory that the header gives for the objects (the maps of X and Y give none).
    if !b.older {
        let table = b.content_word(0);
        let model = b.content_word(table);
        let objects = b.content_word(model + 0x44);
        let addresses = u16::from_le_bytes([part[66], part[67]]) as usize;
        if read(part, 56) != 8 * objects || addresses != 2 * objects {
            problems.push(format!(
                "the header gives {} bytes and {} addresses for {} objects, not {} and {}",
                read(part, 56), addresses, objects, 8 * objects, 2 * objects
            ));
        }
    }
    // The materials: the table at the top of the content and the table of the
    // model name the same blocks, and the two dictionaries are the ones that
    // the game builds from their names.
    {
        let table = b.content_word(0);
        let model = b.content_word(table);
        let n = b.content_word(model + 0x38);
        let (top_pointers, top_count, top_dictionary) = (b.content_word(12), b.content_word(16), b.content_word(20));
        let headers = b.content_word(model + 0x34);
        if top_count != n {
            problems.push(format!("the model has {n} materials and the table at the top {top_count}"));
        } else {
            let size = gen6_core::model::Layout::of(part).material_size;
            for i in 0..n {
                let (top, local) = (b.content_word(top_pointers + 4 * i), b.content_word(headers + size * i));
                // A material of X and Y has no place of its parameters at its start.
                if b.older {
                    break;
                }
                if top != local {
                    problems.push(format!("material {i}: the table at the top says {top:#x}, the table of the model {local:#x}"));
                    break;
                }
            }
            for (at, what) in [(top_dictionary, "top"), (b.content_word(model + 0x3c), "model")] {
                if b.content + at + 12 * (n + 1) > b.strings {
                    problems.push(format!("the {what} dictionary is cut"));
                    continue;
                }
                let nodes: Vec<dict::Node> = (0..=n)
                    .map(|k| dict::Node::from_bytes(&b.bytes[b.content + at + 12 * k..b.content + at + 12 * k + 12]))
                    .collect();
                let names = read_dictionary(&b, at, n);
                let texts: Vec<&[u8]> = names.iter().map(|(t, _)| t.as_bytes()).collect();
                let offsets: Vec<u32> = names.iter().map(|(_, o)| *o).collect();
                if dict::build(&texts, &offsets) != nodes {
                    problems.push(format!("the {what} dictionary is not the one that the game builds from its names"));
                }
            }
        }
    }
    // The objects must have the same flagged words.
    let table = b.content_word(0);
    let model = b.content_word(table);
    let objects = b.content_word(model + 0x40);
    let count = b.content_word(model + 0x44);
    let flagged = |object: usize| -> Vec<(usize, u8)> {
        let from = objects + object * OBJECT_SIZE;
        let mut found: Vec<(usize, u8)> =
            b.entries_in(false, from, from + OBJECT_SIZE).into_iter().map(|(k, p)| ((p - from) / 4, k)).collect();
        found.sort_unstable();
        found
    };
    let first = flagged(0);
    for i in 0..count {
        if flagged(i) != first {
            problems.push(format!("object {i} has other relocated words than object 0: {:?}", flagged(i)));
        }
        let entry: Vec<usize> = (0..14).map(|j| b.content_word(objects + OBJECT_SIZE * i + 4 * j)).collect();
        // Each object must have its three entries for the commands of the
        // vertices (the place of the vertices) and one for the indices.
        let (vc, vw) = (entry[2], entry[3]);
        // The files of X and Y have one such word, the other ones two.
        let expected = if b.older { 1 } else { 2 };
        if b.entries_in(true, vc, vc + 4 * vw).len() != expected {
            problems.push(format!("object {i}: its vertex commands have {} relocated words, not {expected}", b.entries_in(true, vc, vc + 4 * vw).len()));
        }
        let face = b.content_word(entry[4] + 0x2c);
        let words = b.content_word(entry[4] + 0x30);
        let index_entries = b.entries_in(true, face, face + 4 * words);
        if index_entries.len() != 1 || !matches!(index_entries[0].0, INDEX16 | INDEX8) {
            problems.push(format!("object {i}: its face commands have {index_entries:?} as relocated words, not one list of indices"));
        }
    }
    problems
}

#[cfg(test)]
mod older_form_test {
    use super::*;

    /// With a dump of X or Y: an object of each map block is copied, and the file that grew is read with the new object.
    #[test]
    fn an_object_is_added_to_the_maps_of_x_and_y() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = gen6_core::Dump::open(&root).unwrap();
        if !dump.game().is_x_y() {
            return;
        }
        let blocks = crate::garc::read(&crate::garc::locate(&root, crate::garc::Archive::Blocks)).unwrap();
        let (mut done, mut wrong) = (0, Vec::new());
        for (number, files) in blocks.iter().enumerate().step_by(7) {
            let Some(raw) = files.first() else { continue };
            let data = if gen6_core::lz::is_compressed(raw) { gen6_core::lz::decompress(raw).unwrap() } else { raw.clone() };
            let Ok((_, parts)) = gen6_core::bundle::split(&data) else { continue };
            let Some(model) = parts.iter().find(|p| p.starts_with(b"BCH\0")) else { continue };
            let Ok(meshes) = crate::bch::Bch::parse(model).and_then(|bch| bch.meshes()) else { continue };
            let Some(mesh) = meshes.first().filter(|m| !m.indices.is_empty()) else { continue };
            let stride: usize = mesh.places.layout.split(':').next().unwrap().parse().unwrap();
            let at = mesh.places.vertices_at;
            let geometry = NewGeometry { vertices: model[at..at + 3 * stride].to_vec(), indices: vec![0, 1, 2], width: 1, centre: [0.0; 3] };
            match add_object(model, 0, &geometry) {
                Ok((made, _)) => {
                    let again = crate::bch::Bch::parse(&made).and_then(|bch| bch.meshes()).unwrap_or_else(|e| panic!("block {number}: {e}"));
                    assert_eq!(again.len(), meshes.len() + 1, "block {number}");
                    for (old, new) in meshes.iter().zip(again.iter().filter(|m| m.indices.len() != 3 || m.positions.len() != 3)) {
                        assert_eq!(old.material, new.material, "block {number}");
                    }
                    let (before, after) = (validate(model), validate(&made));
                    assert!(after.len() <= before.len(), "block {number}: {after:?}");
                    done += 1;
                }
                Err(error) => wrong.push((number, error)),
            }
        }
        assert!(done > 50 && wrong.is_empty(), "{done} done, wrong: {:?}", &wrong[..wrong.len().min(5)]);
    }
}

#[cfg(test)]
mod older_pictures_test {
    use super::*;

    /// With a dump of X or Y: the pictures of a tileset go in another one, and come out as they were.
    #[test]
    fn pictures_go_from_a_tileset_of_x_and_y_to_another() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = gen6_core::Dump::open(&root).unwrap();
        if !dump.game().is_x_y() {
            return;
        }
        let (first, second) = (crate::data::tileset_textures(&root, 1).unwrap(), crate::data::tileset_textures(&root, 4).unwrap());
        let names: Vec<String> = first.keys().filter(|name| !second.contains_key(*name)).take(3).cloned().collect();
        assert!(!names.is_empty());
        let blobs = crate::data::tileset_texture_blobs(&root, 1, &names).unwrap();
        let (pack, _) = crate::data::tileset_pack(&root, 4).unwrap();
        let part = gen6_core::bundle::split(&pack).unwrap().1[crate::data::TILESET_PICTURES].to_vec();
        let made = add_textures(&part, &blobs).unwrap();
        let back = read_textures(&made, &names).unwrap();
        assert_eq!(back.len(), blobs.len());
        for (blob, again) in blobs.iter().zip(&back) {
            assert_eq!(blob.name, again.name);
            assert!(again.raw.starts_with(&blob.raw[..blob.raw.len().min(again.raw.len())]), "{}", blob.name);
        }
        // The new words of data are marked as the ones of the game.
        let kinds = |part: &[u8]| Builder::new(part).unwrap().entries.iter().map(|e| (e >> 25) as u8).collect::<std::collections::BTreeSet<_>>();
        assert_eq!(kinds(&part), kinds(&made));
    }
}

#[cfg(test)]
mod older_material_test {
    use super::*;

    /// With a dump of X or Y: a material of a map goes in another map, and its names and pictures go with it.
    #[test]
    fn a_material_goes_from_a_map_of_x_and_y_to_another() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = gen6_core::Dump::open(&root).unwrap();
        if !dump.game().is_x_y() {
            return;
        }
        let blocks = crate::garc::read(&crate::garc::locate(&root, crate::garc::Archive::Blocks)).unwrap();
        let model = |number: usize| -> Option<Vec<u8>> {
            let raw = blocks[number].first()?;
            let data = if gen6_core::lz::is_compressed(raw) { gen6_core::lz::decompress(raw).unwrap() } else { raw.clone() };
            let (_, parts) = gen6_core::bundle::split(&data).ok()?;
            parts.iter().find(|p| p.starts_with(b"BCH\0")).map(|p| p.to_vec())
        };
        let (mut done, mut wrong) = (0, Vec::new());
        let target = model(4).unwrap();
        for number in (100..blocks.len()).step_by(23) {
            let Some(source) = model(number) else { continue };
            let blob = match read_material(&source, 0) {
                Ok(blob) => blob,
                Err(error) => {
                    wrong.push((number, error));
                    continue;
                }
            };
            let mut blob = blob;
            rename_material(&mut blob, "gen6_copy");
            let mesh = &crate::bch::Bch::parse(&target).unwrap().meshes().unwrap()[0];
            let stride: usize = mesh.places.layout.split(':').next().unwrap().parse().unwrap();
            let at = mesh.places.vertices_at;
            let geometry = NewGeometry { vertices: target[at..at + 3 * stride].to_vec(), indices: vec![0, 1, 2], width: 1, centre: [0.0; 3] };
            let (made, object) = add_object_with(&target, 0, None, &geometry, Some(&blob)).unwrap();
            assert_eq!(validate(&made), validate(&target), "block {number}");
            let meshes = crate::bch::Bch::parse(&made).unwrap().meshes().unwrap();
            let copy = meshes.iter().find(|m| m.material == "gen6_copy").unwrap_or_else(|| panic!("block {number}, object {object}"));
            let n = crate::bch::Bch::parse(&target).unwrap().meshes().unwrap().len();
            assert_eq!(meshes.len(), n + 1, "block {number}");
            let original = crate::bch::Bch::parse(&source).unwrap().meshes().unwrap().into_iter().find(|m| m.material == blob_source_name(&source));
            // A material with no picture has a zero there, which reads as the first name of the file.
            let with_picture = read_material(&source, 0).unwrap().header_strings.iter().any(|(at, _)| *at == 0x48);
            if let Some(original) = original.filter(|_| with_picture) {
                assert_eq!(copy.texture, original.texture, "block {number}");
            }
            done += 1;
        }
        assert!(done > 30 && wrong.len() * 20 < done, "{done} done, wrong: {:?}", &wrong[..wrong.len().min(5)]);
    }

    fn blob_source_name(source: &[u8]) -> String {
        read_material(source, 0).unwrap().name
    }
}
