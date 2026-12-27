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

//! A BCH file of the game that the importer takes materials and metadata from (a *template*): a reader of the structures that the writer
//! clones.

use std::collections::HashMap;

/// The size of a material of a model, then where the names of its three pictures and its own name are in it. In the older form
/// (X and Y) the material holds the settings of its pictures, from 0x18.
pub fn material_places(old: bool) -> (usize, usize, usize) {
    if old {
        (0x58, 0x48, 0x54)
    } else {
        (0x2c, 0x1c, 0x28)
    }
}

/// A BCH file, read.
pub struct Template {
    pub d: Vec<u8>,
    /// True for the older form of the files, the one of X and Y.
    pub old: bool,
    /// The start of the contents, of the strings and of the commands.
    pub c: usize,
    pub s: usize,
    pub cm: usize,
    /// The places of the contents that are pointers: the offset of the pointer and its kind (1 = a string).
    pub relocs: HashMap<usize, u32>,
    /// The marks of the commands (kinds 0x20 and higher: the width of the indices), by the place of the word from the start of
    /// the commands.
    pub marks: HashMap<usize, u32>,
}

impl Template {
    pub fn open(bytes: &[u8]) -> Result<Template, String> {
        if bytes.len() < 0x44 || !bytes.starts_with(b"BCH") {
            return Err("This is not a BCH file.".into());
        }
        let u32_at = |at: usize| u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize;
        // The older form has one block of raw data less, and so its table of places is named one word earlier.
        let old = bytes[4] < 0x21;
        let (r, r_len) = if old { (u32_at(24), u32_at(44)) } else { (u32_at(28), u32_at(52)) };
        let (c, s, cm) = (u32_at(8), u32_at(12), u32_at(16));
        let (mut relocs, mut marks) = (HashMap::new(), HashMap::new());
        for i in 0..r_len / 4 {
            let v = u32::from_le_bytes(bytes.get(r + 4 * i..r + 4 * i + 4).ok_or("The relocation table is cut.")?.try_into().unwrap());
            let (kind, location) = (v >> 25, (v & 0x1FF_FFFF) as usize);
            if kind < 0x20 {
                relocs.insert(if kind == 1 { location } else { location * 4 }, kind);
            } else {
                marks.insert(location * 4, kind);
            }
        }
        Ok(Template { d: bytes.to_vec(), old, c, s, cm, relocs, marks })
    }

    /// The size of a material of a model, then where the names of its three pictures and its own name are in it.
    pub fn material_places(&self) -> (usize, usize, usize) {
        material_places(self.old)
    }

    /// The programs that the file carries for its materials (X and Y only): the name and the 0x30 bytes of each entry.
    pub fn programs(&self) -> Vec<(String, usize)> {
        if !self.old {
            return Vec::new();
        }
        let (list, count) = (self.c32(24), self.c32(28));
        (0..count).map(|i| self.c32(list + 4 * i)).map(|entry| (self.string(self.c32(entry + 0x28)), entry)).collect()
    }

    /// The two sizes of the memory that the game keeps for the file while it uses it (older form).
    pub fn work_sizes(&self) -> (u32, u32) {
        let at = |place: usize| u32::from_le_bytes([self.d[place], self.d[place + 1], self.d[place + 2], self.d[place + 3]]);
        if self.old {
            (at(0x30), at(0x34))
        } else {
            (0, 0)
        }
    }

    /// The word at an offset of the contents.
    pub fn c32(&self, offset: usize) -> usize {
        let at = self.c + offset;
        u32::from_le_bytes([self.d[at], self.d[at + 1], self.d[at + 2], self.d[at + 3]]) as usize
    }

    /// The text at an offset of the strings.
    pub fn string(&self, offset: usize) -> String {
        self.d[self.s + offset..].iter().take_while(|&&b| b != 0).map(|&b| b as char).collect()
    }

    /// The `count` words of the list of commands at an offset.
    pub fn cmd(&self, offset: usize, count: usize) -> Vec<u32> {
        (0..count)
            .map(|i| {
                let at = self.cm + offset + 4 * i;
                u32::from_le_bytes([self.d[at], self.d[at + 1], self.d[at + 2], self.d[at + 3]])
            })
            .collect()
    }

    /// The metadata of a map at an offset of the contents: for each entry, the name, the type and the words.
    pub fn metadata(&self, map_off: usize) -> Vec<(String, u32, Vec<u32>)> {
        // Some models have no metadata: the place 0 is the start of the file.
        if map_off == 0 {
            return Vec::new();
        }
        let c = |offset: usize| self.c32(offset);
        let (p, count) = (c(map_off), c(map_off + 4));
        (0..count)
            .map(|i| {
                let e = p + 12 * i;
                let name = self.string(c(e));
                let kind = (c(e + 4) & 0xFF) as u32;
                let word_count = c(e + 4) >> 16;
                let data = c(e + 8);
                (name, kind, (0..word_count).map(|k| c(data + 4 * k) as u32).collect())
            })
            .collect()
    }
}
