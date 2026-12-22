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


//! What the bytes of a file of the game mean: its fields, with their names, their types and their values. A file is
//! known by its signature, or by the archive that holds it.

mod interface;
mod records;
pub use records::part_name;

use gen6_core::bch_map::{self, Content};
use gen6_core::{bundle, lz, text, Dump, Garc};

/// A field of a file.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub start: usize,
    pub end: usize,
    pub name: String,
    /// The type of the value, in words: `u16`, `string`, `color`...
    pub kind: &'static str,
    pub value: String,
    /// The color, for a field that is one.
    pub swatch: Option<[u8; 3]>,
}

/// The fields of a file, in the order of the bytes, without overlap.
#[derive(Clone, Debug, Default)]
pub struct Layout {
    /// The format, in words. Empty when it is not known.
    pub format: String,
    pub fields: Vec<Field>,
}

impl Layout {
    /// The place of the field of a byte in the list.
    pub fn field_at(&self, byte: usize) -> Option<usize> {
        let next = self.fields.partition_point(|f| f.start <= byte);
        next.checked_sub(1).filter(|&i| byte < self.fields[i].end)
    }
}

/// Where a file comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Origin {
    pub archive: usize,
    pub file: usize,
    /// The part of a bundle, when only that part is shown.
    pub part: Option<usize>,
}

/// The English names that the values of the fields use.
#[derive(Default)]
pub struct Names {
    species: Vec<String>,
    moves: Vec<String>,
    items: Vec<String>,
    abilities: Vec<String>,
    places: Vec<String>,
    classes: Vec<String>,
    trainers: Vec<String>,
    messages: Vec<String>,
    /// For each trainer: what the Pokémon of the team hold (0 to 3) and their number.
    teams: Vec<(u8, u8)>,
}

impl Names {
    pub fn read(dump: &Dump) -> Names {
        let archive = Garc::open(&dump.archive(text::LANGUAGES[2].archive)).ok();
        let lines = |file: usize| -> Vec<String> {
            let found = archive.as_ref().and_then(|g| g.first_file(gen6_core::text::native(file))).and_then(|b| text::TextFile::from_bytes(b).ok());
            found.map_or_else(Vec::new, |f| (0..f.len()).map(|i| f.text(i).unwrap_or_default()).collect())
        };
        let trainers = Garc::open(&dump.archive(gen6_core::trainer::DATA_ARCHIVE)).ok();
        let teams = trainers.map_or_else(Vec::new, |g| (0..g.file_count()).map(|i| g.first_file(i).and_then(|b| gen6_core::trainer::TrainerData::from_bytes(b).ok()).map_or((0, 0), |data| (data.data_type, data.pokemon_count))).collect());
        Names { species: lines(98), moves: lines(15), items: lines(116), abilities: lines(37), places: lines(90), classes: lines(21), trainers: lines(22), messages: lines(gen6_core::trainer::MESSAGE_TEXT), teams }
    }

    /// The name of a number, or the number when it has none.
    fn plain(list: &[String], number: usize) -> &str {
        list.get(number).map_or("?", String::as_str)
    }

    fn named(list: &[String], number: usize) -> String {
        match list.get(number).filter(|name| !name.is_empty() && number > 0) {
            Some(name) => format!("{number} ({name})"),
            // The number 0 is no species, no move, no item and no ability.
            None if number == 0 => "0 (none)".to_string(),
            None => number.to_string(),
        }
    }
}

/// The type of a value that a field holds.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Value {
    U8,
    U16,
    U32,
    Species,
    Move,
    Item,
    Type,
    Ability,
}

fn type_name(number: u32) -> String {
    gen6_species_base::TYPE_NAMES.get(number as usize).map_or_else(|| number.to_string(), |name| format!("{number} ({name})"))
}

/// Builds the fields of a file, which starts at `base` in the shown bytes.
struct Reader<'a> {
    data: &'a [u8],
    base: usize,
    names: &'a Names,
    out: Vec<Field>,
}

impl Reader<'_> {
    fn number(&self, at: usize, width: usize) -> Option<u32> {
        let bytes = self.data.get(at..at + width)?;
        Some(bytes.iter().rev().fold(0u32, |value, &b| value << 8 | u32::from(b)))
    }

    fn push(&mut self, at: usize, length: usize, name: impl Into<String>, kind: &'static str, value: String) {
        if length > 0 && at + length <= self.data.len() {
            self.out.push(Field { start: self.base + at, end: self.base + at + length, name: name.into(), kind, value, swatch: None });
        }
    }

    fn field(&mut self, at: usize, name: impl Into<String>, kind: Value) {
        let (width, label) = match kind {
            Value::U8 => (1, "u8"),
            Value::Type => (1, "u8, type"),
            Value::U16 => (2, "u16"),
            Value::Species => (2, "u16, species"),
            Value::Move => (2, "u16, move"),
            Value::Item => (2, "u16, item"),
            Value::Ability => (1, "u8, ability"),
            Value::U32 => (4, "u32"),
        };
        let Some(number) = self.number(at, width) else { return };
        let value = match kind {
            Value::Species => Names::named(&self.names.species, number as usize),
            Value::Move => Names::named(&self.names.moves, number as usize),
            Value::Item => Names::named(&self.names.items, number as usize),
            Value::Type => type_name(number),
            Value::Ability => Names::named(&self.names.abilities, number as usize),
            Value::U32 => format!("{number} ({number:#x})"),
            _ => number.to_string(),
        };
        self.push(at, width, name, label, value);
    }

    fn text(&mut self, at: usize, length: usize, name: impl Into<String>) {
        let Some(bytes) = self.data.get(at..at + length) else { return };
        let value = format!("\"{}\"", String::from_utf8_lossy(bytes).trim_end_matches('\0'));
        self.push(at, length, name, "string", value);
    }

    /// A text that ends with a 0, before `limit`.
    fn zero_text(&mut self, at: usize, limit: usize, name: impl Into<String>) {
        let Some(bytes) = self.data.get(at..limit) else { return };
        let length = bytes.iter().position(|&b| b == 0).map_or(bytes.len(), |n| n + 1);
        self.text(at, length, name);
    }

    fn float(&mut self, at: usize, name: impl Into<String>) {
        let Some(bits) = self.number(at, 4) else { return };
        self.push(at, 4, name, "f32", f32::from_bits(bits).to_string());
    }

    fn color(&mut self, at: usize, name: impl Into<String>) {
        let Some(&[red, green, blue, opacity]) = self.data.get(at..at + 4).and_then(|c| <&[u8; 4]>::try_from(c).ok()) else { return };
        self.push(at, 4, name, "color (red, green, blue, opacity)", format!("#{red:02X}{green:02X}{blue:02X}, opacity {opacity}"));
        if let Some(field) = self.out.last_mut() {
            field.swatch = Some([red, green, blue]);
        }
    }

    /// A part that has no field of its own.
    fn block(&mut self, at: usize, length: usize, name: impl Into<String>, note: impl Into<String>) {
        self.push(at, length, name, "data", note.into());
    }
}

/// What a value of the data of an item means.
fn item_value(def: &gen6_item::data::Def, value: i64, _: &Names) -> String {
    use gen6_item::data::Kind;
    match def.kind {
        Kind::Flag if def.bits == 1 || value <= 1 => format!("{value} ({})", if value != 0 { "yes" } else { "no" }),
        Kind::Choice(list) => list.get(value as usize).map_or_else(|| value.to_string(), |name| format!("{value} ({name})")),
        Kind::Type => type_name(value as u32),
        Kind::Number { scale } if def.key == "price" => format!("{value} ({} Poké Dollars)", value * i64::from(scale)),
        Kind::Number { scale } if scale > 1 => format!("{value} (shown {})", value * i64::from(scale)),
        _ => value.to_string(),
    }
}

/// What a value of the data of a move means.
fn move_value(def: &gen6_move::data::Def, value: i64, _: &Names) -> String {
    use gen6_move::data::Kind;
    match def.kind {
        Kind::Flag => format!("{value} ({})", if value != 0 { "yes" } else { "no" }),
        Kind::Choice(list) => list.get(value as usize).map_or_else(|| value.to_string(), |name| format!("{value} ({name})")),
        Kind::Named(list) => list.iter().find(|(number, _)| i64::from(*number) == value).map_or_else(|| value.to_string(), |(_, name)| format!("{value} ({name})")),
        Kind::Type => type_name(value as u32),
        _ => value.to_string(),
    }
}

/// The fields of an item or of a move, from the table of the editor.
macro_rules! definitions {
    ($r:ident, $base:expr, $defs:expr, $shown:ident) => {
        for def in $defs.iter() {
            let Some(raw) = $r.number($base + def.offset, usize::from(def.width)) else { continue };
            let bits = (raw >> def.shift) & ((1u32 << def.bits) - 1);
            let value = if def.signed && bits >= 1 << (def.bits - 1) { i64::from(bits) - (1i64 << def.bits) } else { i64::from(bits) };
            let part = def.bits < 8 * def.width;
            // Several fields can share the bytes: one field of the view holds them all.
            let (start, end) = ($r.base + $base + def.offset, $r.base + $base + def.offset + usize::from(def.width));
            let value = $shown(def, value, $r.names);
            let line = format!("{}: {value}", def.label);
            match $r.out.iter_mut().find(|f| f.start == start) {
                Some(field) => {
                    field.name = "Several values".into();
                    field.kind = "bits";
                    field.value = format!("{}\n{line}", field.value);
                }
                None => {
                    let (name, value) = if part { (def.label.to_string(), line) } else { (def.label.to_string(), value) };
                    $r.out.push(Field { start, end, name, kind: if part { "bits" } else if def.width == 2 { "u16" } else if def.signed { "i8" } else { "u8" }, value, swatch: None });
                }
            }
        }
    };
}

fn level_up_moves(r: &mut Reader) {
    for k in 0..r.data.len() / 4 {
        if r.number(4 * k, 4) == Some(0xffff_ffff) {
            r.block(4 * k, 4, "End of the list", "FFFF FFFF");
            break;
        }
        r.field(4 * k, format!("Move {}", k + 1), Value::Move);
        r.shown(4 * k + 2, 2, format!("Level of the move {}", k + 1), "u16, level", |n, _| format!("level {n}"));
    }
}

fn egg_moves(r: &mut Reader) {
    r.field(0, "Number of moves", Value::U16);
    for k in 0..r.number(0, 2).unwrap_or(0) as usize {
        r.field(2 + 2 * k, format!("Egg move {}", k + 1), Value::Move);
    }
}

/// A file of texts of the game. True when the bytes are one.
fn texts(r: &mut Reader) -> bool {
    let Ok(file) = text::TextFile::from_bytes(r.data) else { return false };
    r.field(0, "Number of sections", Value::U16);
    r.field(2, "Number of lines", Value::U16);
    r.shown(4, 4, "Size of the section", "u32", |n, _| format!("{n} bytes"));
    r.field(8, "Always 0", Value::U32);
    r.field(12, "Offset of the section", Value::U32);
    r.shown(16, 4, "Size of the section", "u32", |n, _| format!("{n} bytes"));
    for line in 0..file.len() {
        let entry = 20 + 8 * line;
        r.field(entry, format!("Line {line}: offset in the section"), Value::U32);
        r.field(entry + 4, format!("Line {line}: number of characters"), Value::U16);
        r.field(entry + 6, format!("Line {line}: flag"), Value::U16);
        let (Some(start), Some(length)) = (r.number(entry, 4), r.number(entry + 4, 2)) else { continue };
        r.push(16 + start as usize, 2 * length as usize, format!("Line {line}"), "string, UTF-16 hidden with a key", format!("\"{}\"", file.text(line).unwrap_or_default()));
    }
    true
}

/// A model file. True when the bytes are one.
fn model(r: &mut Reader) -> bool {
    let Ok((fields, sections)) = bch_map::regions(r.data) else { return false };
    let mut taken: Vec<(usize, usize)> = Vec::new();
    for region in fields {
        let (at, length, end) = (region.start, region.length, region.start + region.length);
        if taken.iter().any(|&(a, b)| at < b && a < end) {
            continue;
        }
        taken.push((at, end));
        match region.content {
            Content::Text => r.text(at, length, region.name),
            Content::U8 => r.field(at, region.name, Value::U8),
            Content::U16 => r.field(at, region.name, Value::U16),
            Content::U32 => r.field(at, region.name, Value::U32),
            Content::Color => r.color(at, region.name),
            Content::Data(note) => r.block(at, length, region.name, note),
        }
    }
    // The sections cover what no field describes.
    taken.sort_unstable();
    for section in sections {
        let end = section.start + section.length;
        let mut at = section.start;
        for &(a, b) in taken.iter().filter(|&&(a, b)| b > section.start && a < end) {
            if a > at {
                r.block(at, a - at, section.name.clone(), format!("Section {}", section.name));
            }
            at = at.max(b);
        }
        if end > at {
            r.block(at, end - at, section.name.clone(), format!("Section {}", section.name));
        }
    }
    true
}

/// An effect or model file of the other kind of the system (CGFX).
fn cgfx(r: &mut Reader) {
    r.text(0, 4, "Signature");
    r.field(4, "Byte order mark", Value::U16);
    r.shown(6, 2, "Size of the header", "u16", |n, _| format!("{n} bytes"));
    r.field(8, "Version", Value::U32);
    r.shown(12, 4, "Size of the file", "u32", |n, _| format!("{n} bytes"));
    r.field(16, "Number of blocks", Value::U32);
    if r.data.get(20..24) == Some(b"DATA") {
        r.text(20, 4, "Signature of the data block");
        r.shown(24, 4, "Size of the data block", "u32", |n, _| format!("{n} bytes"));
        dictionaries(r);
    }
    // The emitters, the particles, the materials and the textures: the module of the effects reads them.
    if let Ok(effect) = gen6_effect::Effect::parse(r.data) {
        for part in effect.describe() {
            if part.at + part.len <= r.data.len() {
                r.out.push(Field { start: r.base + part.at, end: r.base + part.at + part.len, name: part.name, kind: part.kind, value: part.value, swatch: part.swatch });
            }
        }
    }
}

/// The lists of the things of a CGFX file: for each kind, its number of things and their names.
fn dictionaries(r: &mut Reader) {
    const KINDS: [&str; 16] = ["Models", "Textures", "Lookup tables", "Materials", "Shaders", "Cameras", "Lights", "Fogs", "Scenes", "Skeleton animations", "Material animations", "Visibility animations", "Camera animations", "Light animations", "Particle animations", "Emitters"];
    // The offset at a place, from that place.
    let target = |data: &[u8], at: usize| {
        let bytes = data.get(at..at + 4)?;
        let to = at as i64 + i64::from(i32::from_le_bytes(bytes.try_into().ok()?));
        (to >= 0 && (to as usize) < data.len()).then_some(to as usize)
    };
    for (k, kind) in KINDS.iter().enumerate() {
        let at = 28 + 8 * k;
        let Some(count) = r.number(at, 4) else { return };
        // The lists are there while their number is small; a file with fewer lists ends here with other data.
        let dictionary = target(r.data, at + 4).filter(|&d| r.data.get(d..d + 4) == Some(b"DICT"));
        if count != 0 && dictionary.is_none() {
            return;
        }
        r.shown(at, 4, format!("{kind}: number"), "u32", |n, _| n.to_string());
        r.shown(at + 4, 4, format!("{kind}: offset of the list"), "offset from here", move |n, _| if n == 0 { "0 (no list)".into() } else { format!("{n} bytes after this field") });
        let Some(dictionary) = dictionary else { continue };
        r.text(dictionary, 4, format!("{kind}: signature of the list"));
        r.shown(dictionary + 4, 4, format!("{kind}: size of the list"), "u32", |n, _| format!("{n} bytes"));
        r.shown(dictionary + 8, 4, format!("{kind}: things in the list"), "u32", |n, _| n.to_string());
        // After the root node, one node of 16 bytes for each thing: the search bit, two neighbors, the name and the data.
        for i in 0..count.min(4096) as usize {
            let node = dictionary + 28 + 16 * i;
            for (offset, label) in [(8, "name"), (12, "data")] {
                let Some(to) = target(r.data, node + offset) else { continue };
                let value = if offset == 8 {
                    let text: Vec<u8> = r.data[to..].iter().take(128).take_while(|&&b| b != 0).copied().collect();
                    format!("\"{}\"", String::from_utf8_lossy(&text))
                } else {
                    format!("to {to:#x}")
                };
                if r.data.len() >= node + offset + 4 {
                    r.out.push(Field { start: r.base + node + offset, end: r.base + node + offset + 4, name: format!("{kind} {}: {label}", i + 1), kind: "offset from here", value, swatch: None });
                }
            }
        }
    }
}

/// A picture of the 2D layouts (BCLIM): the description is at the end. True when the bytes are one.
fn picture(r: &mut Reader) -> bool {
    let Some(footer) = r.data.len().checked_sub(40) else { return false };
    if !gen6_core::Clim::is_whole_file(r.data) {
        return false;
    }
    r.block(0, footer, "Pixels", "The pixels of the picture, in tiles");
    r.text(footer, 4, "Signature");
    r.field(footer + 4, "Byte order mark", Value::U16);
    r.shown(footer + 6, 2, "Size of the header", "u16", |n, _| format!("{n} bytes"));
    r.field(footer + 8, "Version", Value::U32);
    r.shown(footer + 12, 4, "Size of the file", "u32", |n, _| format!("{n} bytes"));
    r.field(footer + 16, "Number of blocks", Value::U32);
    r.text(footer + 20, 4, "Signature of the picture block");
    r.shown(footer + 24, 4, "Size of the picture block", "u32", |n, _| format!("{n} bytes"));
    r.field(footer + 28, "Width (pixels)", Value::U16);
    r.field(footer + 30, "Height (pixels)", Value::U16);
    r.field(footer + 32, "Alignment", Value::U16);
    r.field(footer + 34, "Format of the pixels", Value::U8);
    r.shown(footer + 36, 4, "Size of the pixels", "u32", |n, _| format!("{n} bytes"));
    true
}

/// A compressed file (LZ10 or LZ11). True when the bytes are one.
fn compressed(r: &mut Reader) -> bool {
    if !lz::is_compressed(r.data) || lz::decompress(r.data).is_err() {
        return false;
    }
    let kind = if r.data[0] == 0x10 { "LZ10" } else { "LZ11" };
    r.push(0, 1, "Compression", "u8", format!("{:#04x} ({kind})", r.data[0]));
    let Some(size) = r.number(1, 3) else { return true };
    r.push(1, 3, "Size after decompression", "u24", format!("{size} bytes"));
    r.block(4, r.data.len() - 4, "Compressed data", "A flag byte, then 8 items: a byte to copy, or a copy of bytes written before. Press Decompress to see the fields of the file.");
    true
}

/// A container of several files: two letters, their number and their offsets. True when the bytes are one.
fn container(r: &mut Reader, origin: Option<Origin>, depth: usize) -> bool {
    let data = r.data;
    let letters = data.len() >= 8 && data[..2].iter().all(u8::is_ascii_uppercase);
    let Ok(ranges) = bundle::ranges(data) else { return false };
    let table = 4 + 4 * (ranges.len() + 1);
    let valid = letters && !ranges.is_empty() && ranges.iter().all(|&(a, b)| a >= table && a <= b && b <= data.len());
    if !valid {
        return false;
    }
    r.text(0, 2, "Signature");
    r.field(2, "Number of parts", Value::U16);
    for (i, &(start, end)) in ranges.iter().enumerate() {
        r.field(4 + 4 * i, format!("Offset of the part {i}"), Value::U32);
        let part = &data[start..end];
        let mut inner = Reader { data: part, base: r.base + start, names: r.names, out: Vec::new() };
        let part_origin = origin.map(|o| Origin { part: Some(i), ..o });
        if depth < 2 && !part.is_empty() && !describe_into(&mut inner, part_origin, depth + 1).is_empty() {
            r.out.append(&mut inner.out);
        } else {
            let name = origin.and_then(|o| records::part_name(o.archive, ranges.len(), i)).map_or_else(|| format!("Part {i}"), |name| format!("Part {i}: {name}"));
            r.block(start, end - start, name, format!("{} bytes", end - start));
        }
    }
    r.field(4 + 4 * ranges.len(), "End of the last part", Value::U32);
    // The zeros that put a part at its place.
    let mut end = table;
    for &(start, next) in &ranges {
        if start > end && data[end..start].iter().all(|&b| b == 0) {
            r.block(end, start - end, "Padding", "Zeros, so that the next part starts at a round offset");
        }
        end = end.max(next);
    }
    true
}

/// Adds the fields of a file. Gives the format, empty when it is not known.
fn describe_into(r: &mut Reader, origin: Option<Origin>, depth: usize) -> String {
    let size = r.data.len();
    // The records of the game have no signature: the archive tells what they are.
    if let Some(origin) = origin {
        let whole = origin.part.is_none();
        match origin.archive {
            195 if whole && size == gen6_species_base::data::file_size() => {
                records::species(r);
                return format!("Species data (file {})", origin.file);
            }
            191 if whole && size >= 4 && size % 4 == 0 => {
                level_up_moves(r);
                return format!("Level-up moves (file {})", origin.file);
            }
            190 if whole && size >= 2 => {
                egg_moves(r);
                return format!("Egg moves (file {})", origin.file);
            }
            197 if whole && size == 36 => {
                definitions!(r, 0, gen6_item::data::DEFS, item_value);
                return format!("Item data of {}", Names::named(&r.names.items, origin.file));
            }
            // Omega Ruby and Alpha Sapphire keep the moves in one bundle, X and Y in one file for each move.
            189 if size == 36 && (origin.part.is_some() || gen6_core::game::Game::current().is_x_y()) => {
                definitions!(r, 0, gen6_move::data::DEFS, move_value);
                return format!("Move data of {}", Names::named(&r.names.moves, origin.part.unwrap_or(origin.file)));
            }
            _ => {}
        }
        if let Some(format) = records::describe(r, origin) {
            return format;
        }
    }
    if r.data.starts_with(b"BCH\0") && model(r) {
        return "Model file (BCH)".into();
    }
    if r.data.starts_with(b"CGFX") {
        cgfx(r);
        return "Graphics file (CGFX)".into();
    }
    if records::script(r) {
        return "Script (AMX)".into();
    }
    if records::console_file(r) {
        return "Sound or font file".into();
    }
    if container(r, origin, depth) {
        return "Container of several files".into();
    }
    if interface::pack(r) {
        return "Interface pack (names and a darc archive)".into();
    }
    if interface::darc(r) {
        return "DARC archive".into();
    }
    if interface::layout(r) {
        return if r.data.starts_with(b"CLYT") { "Screen layout (BCLYT)" } else { "Layout animation (BCLAN)" }.into();
    }
    if picture(r) {
        return "Layout picture (BCLIM)".into();
    }
    if texts(r) {
        return "Game texts".into();
    }
    if compressed(r) {
        return "Compressed file".into();
    }
    String::new()
}

/// The largest file that is described: a larger one shows its bytes only.
const LARGEST: usize = 8 * 1024 * 1024;

/// The fields of the shown bytes.
pub fn describe(data: &[u8], origin: Option<Origin>, names: &Names) -> Layout {
    if data.len() > LARGEST {
        return Layout::default();
    }
    let mut reader = Reader { data, base: 0, names, out: Vec::new() };
    let format = describe_into(&mut reader, origin, 0);
    let mut fields = reader.out;
    fields.sort_by_key(|f| (f.start, f.end));
    // No overlap: a field that starts inside the field before is left out.
    let mut end = 0;
    fields.retain(|f| {
        let free = f.start >= end;
        if free {
            end = f.end;
        }
        free
    });
    Layout { format, fields }
}

#[cfg(test)]
mod test {
    use super::*;

    fn field<'a>(layout: &'a Layout, name: &str) -> &'a Field {
        layout.fields.iter().find(|f| f.name == name).unwrap_or_else(|| panic!("no field {name}: {:?}", layout.fields.iter().take(12).collect::<Vec<_>>()))
    }

    #[test]
    fn a_container_gives_its_signature_and_its_parts() {
        let mut data = vec![b'P', b'C', 1, 0, 12, 0, 0, 0, 16, 0, 0, 0];
        data.extend([1, 2, 3, 4]);
        let layout = describe(&data, None, &Names::default());
        assert_eq!(field(&layout, "Signature").value, "\"PC\"");
        assert_eq!(field(&layout, "Number of parts").value, "1");
        assert_eq!((field(&layout, "Part 0").start, field(&layout, "Part 0").end), (12, 16));
        assert_eq!(layout.field_at(1), Some(0));
        assert_eq!(layout.field_at(16), None);
    }

    #[test]
    fn a_pack_that_ends_with_a_picture_is_not_a_picture() {
        let mut picture = vec![0u8; 48];
        picture[8..12].copy_from_slice(b"CLIM");
        picture[8 + 12..8 + 16].copy_from_slice(&48u32.to_le_bytes());
        assert_eq!(describe(&picture, None, &Names::default()).format, "Layout picture (BCLIM)");
        let mut pack = vec![0u8; 32];
        pack.extend(&picture);
        assert!(describe(&pack, None, &Names::default()).format.is_empty());
    }

    #[test]
    fn bytes_that_are_not_known_have_no_field() {
        assert!(describe(&[7; 5], None, &Names::default()).fields.is_empty());
        assert!(describe(&[], None, &Names::default()).format.is_empty());
    }

    /// With the dump of the game: the records that only their archive can tell are described with the meaning of their values.
    #[test]
    fn the_records_of_the_game_say_what_their_values_mean() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        let names = Names::read(&dump);
        let cases: [(usize, usize, Option<usize>); 25] = [(101, 0, None), (31, 1, None), (31, 300, None), (3, 0, None), (8, 0, None), (13, 25, Some(0)), (13, 25, Some(1)), (13, 25, Some(2)), (13, 25, Some(3)), (13, 536, None), (34, 120, None), (162, 1, None), (36, 1, None), (37, 1, None), (38, 1, None), (40, 1, Some(0)), (132, 1, Some(1)), (135, 1, None), (192, 133, None), (193, 6, None), (194, 0, None), (195, 25, None), (196, 25, None), (198, 0, None), (262, 0, None)];
        for (archive, file, part) in cases {
            // X and Y: a map has no cameras.
            if dump.game().is_x_y() && (archive, part) == (13, Some(3)) {
                continue;
            }
            // X and Y do not have some of these archives and files.
            let Ok(garc) = Garc::open(&dump.archive(archive)) else {
                assert!(dump.game().is_x_y(), "{archive}");
                continue;
            };
            let Some(first) = garc.first_file(file) else {
                assert!(dump.game().is_x_y(), "{archive}/{file}");
                continue;
            };
            let mut bytes = first.to_vec();
            if lz::is_compressed(&bytes) && lz::decompress(&bytes).is_ok() {
                bytes = lz::decompress(&bytes).unwrap();
            }
            if let Some(part) = part {
                let parts = bundle::split(&bytes).map(|split| split.1.iter().map(|one| one.to_vec()).collect::<Vec<_>>()).unwrap_or_default();
                let Some(one) = parts.get(part) else {
                    assert!(dump.game().is_x_y(), "{archive}/{file}/{part}");
                    continue;
                };
                bytes = one.clone();
            }
            let layout = describe(&bytes, Some(Origin { archive, file, part }), &names);
            println!("== {archive}/{file}/{part:?} ({} bytes): {} [{} fields]", bytes.len(), layout.format, layout.fields.len());
            for f in layout.fields.iter().take(60).step_by(7) {
                println!("   {:>5} {} = {}", f.start, f.name, f.value.chars().take(120).collect::<String>().replace('\n', " | "));
            }
            assert!(!layout.fields.is_empty(), "{archive}/{file}/{part:?}");
            assert!(layout.fields.windows(2).all(|w| w[0].end <= w[1].start));
        }
    }

    /// With the dump of the game: the files of the archives that the page knows are described.
    #[test]
    fn the_files_of_the_game_are_described() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        let names = Names::read(&dump);
        let layout = |archive: usize, file: usize, part: Option<usize>| {
            let garc = Garc::open(&dump.archive(archive)).unwrap();
            let mut bytes = garc.first_file(file).unwrap().to_vec();
            if lz::is_compressed(&bytes) && lz::decompress(&bytes).is_ok() {
                bytes = lz::decompress(&bytes).unwrap();
            }
            if let Some(part) = part {
                bytes = bundle::split(&bytes).unwrap().1[part].to_vec();
            }
            describe(&bytes, Some(Origin { archive, file, part }), &names)
        };
        let pikachu = layout(195, 25, None);
        assert_eq!(field(&pikachu, "Type 1").value, "12 (Electric)");
        assert_eq!(field(&layout(192, 25, None), "Evolution 1: becomes").value, "26 (Raichu)");
        assert!(field(&layout(191, 25, None), "Move 1").value.contains('('));
        assert_eq!(layout(197, 1, None).format, "Item data of 1 (Master Ball)");
        // X and Y have one file for each move, and their other files are not the ones of the rest of this test.
        if dump.game().is_x_y() {
            assert_eq!(layout(189, 33, None).format, "Move data of 33 (Tackle)");
            return;
        }
        assert_eq!(layout(189, 0, Some(33)).format, "Move data of 33 (Tackle)");
        let texts = layout(73, 98, None);
        assert_eq!(field(&texts, "Line 25").value, "\"Pikachu\"");
        // A pack of the interface: the names, the archive, then the screens and the pictures in it.
        let pack = layout(0, 6, None);
        assert_eq!(pack.format, "Interface pack (names and a darc archive)");
        assert_eq!(field(&pack, "File name 0").value, "\"memo.bclyt\"");
        assert!(pack.fields.iter().any(|f| f.value == "\"darc\""));
        for name in ["memo.bclyt › Width of the screen", "memo.bclyt › Name of the element"] {
            let found = field(&pack, name);
            println!("{name}: {}", found.value);
        }
        println!("{:?}", pack.fields.iter().filter(|f| f.name.contains(": name") || f.name.ends_with("Name of the element")).map(|f| f.value.as_str()).take(40).collect::<Vec<_>>());
        assert!(pack.fields.windows(2).all(|w| w[0].end <= w[1].start));
        // The model of Charizard: the container, then the model inside it.
        let list = Garc::open(&dump.archive(8)).unwrap().first_file(0).unwrap().to_vec();
        let first = gen6_core::game::Game::model_file(usize::from(u16::from_le_bytes([list[20], list[21]])));
        let model = layout(8, first, None);
        assert_eq!(model.format, "Container of several files");
        assert!(model.fields.iter().any(|f| f.value == "\"BCH\""));
        assert!(model.fields.iter().any(|f| f.name.starts_with("Material FireStenA: color")));
        assert!(model.fields.iter().any(|f| f.name.starts_with("Light table")));
        let pictures = layout(8, first + 2, None);
        assert!(pictures.fields.iter().any(|f| f.name.starts_with("Picture pm0006")));
        assert!(model.fields.windows(2).all(|w| w[0].end <= w[1].start));
    }
}
