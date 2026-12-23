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

//! The GARC format: the archives of the game.
//!
//! An archive holds many files. Each file has a number: its file id.
//! A file can have one version for each language.
//!
//! An archive has four blocks, one after the other:
//!
//! | Block | Signature | What it holds |
//! | --- | --- | --- |
//! | Header | `GARC` | The version, the sizes and the offset of the data. |
//! | Offset table | `FATO` | For each file id: where its entry is in the range table. |
//! | Range table | `FATB` | For each file id: its languages, and the range of each one. |
//! | Data block | `FIMB` | The bytes of all the files. |
//!
//! All the numbers are little-endian.
//! The signature of a block is a number. Its bytes read backward: `GARC` is stored as `CRAG`.
//!
//! # The header (28 bytes)
//!
//! | Offset | Size | Name | Meaning |
//! | --- | --- | --- | --- |
//! | 0 | 4 | signature | `CRAG` |
//! | 4 | 4 | header size | The size of this block: 28. |
//! | 8 | 2 | byte order | `0xFEFF` for little-endian. |
//! | 10 | 2 | version | `0x0400` for the archives of the game. |
//! | 12 | 2 | block count | The number of blocks after the header: 4 in the archives of the game. |
//! | 14 | 2 | padding | Not used. |
//! | 16 | 4 | data offset | The offset of the first byte of the data, from the start of the archive. |
//! | 20 | 4 | archive size | The size of the whole archive. |
//! | 24 | 4 | largest file size | The biggest real size of a file, without the padding. |
//!
//! # The offset table
//!
//! A header of 12 bytes (signature, block size, number of file ids, padding), then one `u32` for each
//! file id. The `u32` is an offset. It starts after the header of the range table.
//!
//! # The range table
//!
//! A header of 12 bytes (signature, block size, number of ranges), then the entries.
//! An entry starts with a `u32`: the language mask. One bit is one language.
//! After the mask, there is one range for each bit that is set, in the order of the bits.
//! A range has three `u32`:
//!
//! | Name | Meaning |
//! | --- | --- |
//! | start | The offset of the first byte of the file, from the data offset. |
//! | end | The offset after the last byte of the file. It includes the padding. |
//! | real size | The size of the file, without the padding. |
//!
//! # The data block
//!
//! A header of 12 bytes (signature, block size, size of the data), then the data.
//! The data offset of the archive header points to the first byte of the data.
//!
//! Only version `0x0400` is supported. The game also has older archive versions that do not have
//! the real size in the ranges.

use std::path::Path;

/// The number of languages that a file id can have: one bit each.
pub const LANGUAGE_COUNT: usize = 32;

/// The only version of the format that this code reads.
pub const SUPPORTED_VERSION: u16 = 0x0400;

/// The version of the archives of Ultra Sun and Ultra Moon. Studio only reads them: the tables are at the same places.
pub const NEWER_VERSION: u16 = 0x0600;

const SIGNATURE: &[u8; 4] = b"CRAG";
const OFFSET_TABLE_SIGNATURE: &[u8; 4] = b"OTAF";
const RANGE_TABLE_SIGNATURE: &[u8; 4] = b"BTAF";
const DATA_BLOCK_SIGNATURE: &[u8; 4] = b"BMIF";

/// The byte order mark of a little-endian archive.
const BYTE_ORDER: u16 = 0xFEFF;

/// The size of the header of the range table: signature, block size, number of ranges.
const RANGE_TABLE_HEADER_SIZE: usize = 12;

/// The size of the header of the data block: signature, block size, size of the data.
const DATA_BLOCK_HEADER_SIZE: usize = 12;

/// The size of one range: start, end and real size.
const RANGE_SIZE: usize = 12;

/// The place of the bytes of one file.
///
/// The offsets start at the data offset of the archive, not at the start of the archive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileRange {
    /// The offset of the first byte of the file.
    pub start: u32,
    /// The offset after the last byte of the file. It includes the padding.
    pub end: u32,
    /// The size of the file in bytes, without the padding.
    pub real_size: u32,
}

impl FileRange {
    /// Returns the size of the file with its padding.
    pub fn padded_size(&self) -> u32 {
        self.end.saturating_sub(self.start)
    }

    /// Returns the size of the padding after the file.
    pub fn padding(&self) -> u32 {
        self.padded_size().saturating_sub(self.real_size)
    }
}

/// What the range table says about one file id.
#[derive(Clone, Debug)]
struct Entry {
    /// One bit for each language that has a file for this id.
    language_mask: u32,
    /// One range for each set bit, in the order of the bits.
    ranges: Vec<FileRange>,
}

impl Entry {
    /// Returns the range of a language.
    ///
    /// The place of the range is the number of set bits below the language.
    fn range(&self, language: usize) -> Option<FileRange> {
        if language >= LANGUAGE_COUNT || self.language_mask & (1 << language) == 0 {
            return None;
        }
        let below = (self.language_mask & ((1u32 << language) - 1)).count_ones() as usize;
        self.ranges.get(below).copied()
    }
}

/// An archive file that is bigger than this is mapped in memory, not read. The system then reads only the parts that the
/// program uses: the archive of the Pokémon models is 1 GB.
const MAP_FROM_SIZE: u64 = 4 * 1024 * 1024;

/// The bytes of an archive: read in memory, or mapped from the file.
enum Bytes {
    Read(Vec<u8>),
    /// The files of the dump do not change while the studio is open: the map stays correct.
    Mapped(memmap2::Mmap),
}

impl std::ops::Deref for Bytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            Bytes::Read(data) => data,
            Bytes::Mapped(map) => map,
        }
    }
}

impl std::fmt::Debug for Bytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Bytes::Read(data) => write!(f, "Read({} bytes)", data.len()),
            Bytes::Mapped(map) => write!(f, "Mapped({} bytes)", map.len()),
        }
    }
}

/// An archive of the game, in memory.
#[derive(Debug)]
pub struct Garc {
    data: Bytes,
    version: u16,
    header_size: usize,
    block_count: u16,
    archive_size: u32,
    data_offset: usize,
    largest_file_size: u32,
    offset_table_size: usize,
    range_table_size: usize,
    entries: Vec<Entry>,
}

use crate::bytes::{u16_at, u32_at};

impl Garc {
    /// Reads an archive from its bytes.
    ///
    /// The function checks the signatures, the version and the place of every file.
    pub fn parse(data: Vec<u8>) -> Result<Garc, String> {
        Garc::parse_bytes(Bytes::Read(data))
    }

    fn parse_bytes(data: Bytes) -> Result<Garc, String> {
        if data.is_empty() {
            return Err("The archive file is empty.".into());
        }
        if data.get(..4) != Some(SIGNATURE) {
            return Err("This is not an archive of the game.".into());
        }
        let header_size = u32_at(&data, 4)? as usize;
        if u16_at(&data, 8)? != BYTE_ORDER {
            return Err("This archive is not little-endian.".into());
        }
        let version = u16_at(&data, 10)?;
        if version != SUPPORTED_VERSION && version != NEWER_VERSION {
            return Err(format!("This archive has version {version:#06x}. Only version {SUPPORTED_VERSION:#06x} is supported."));
        }
        let block_count = u16_at(&data, 12)?;
        let data_offset = u32_at(&data, 16)? as usize;
        let archive_size = u32_at(&data, 20)?;
        let largest_file_size = u32_at(&data, 24)?;

        // The offset table.
        let offset_table = header_size;
        if data.get(offset_table..offset_table + 4) != Some(OFFSET_TABLE_SIGNATURE) {
            return Err("The offset table of the archive is missing.".into());
        }
        let offset_table_size = u32_at(&data, offset_table + 4)? as usize;
        let id_count = u16_at(&data, offset_table + 8)? as usize;
        let mut offsets = Vec::with_capacity(id_count);
        for i in 0..id_count {
            offsets.push(u32_at(&data, offset_table + 12 + 4 * i)? as usize);
        }

        // The range table.
        let range_table = offset_table + offset_table_size;
        if data.get(range_table..range_table + 4) != Some(RANGE_TABLE_SIGNATURE) {
            return Err("The range table of the archive is missing.".into());
        }
        let range_table_size = u32_at(&data, range_table + 4)? as usize;
        let first_entry = range_table + RANGE_TABLE_HEADER_SIZE;
        let mut entries = Vec::with_capacity(id_count);
        for offset in offsets {
            let mut at = first_entry + offset;
            let language_mask = u32_at(&data, at)?;
            at += 4;
            let mut ranges = Vec::with_capacity(language_mask.count_ones() as usize);
            for _ in 0..language_mask.count_ones() {
                ranges.push(FileRange { start: u32_at(&data, at)?, end: u32_at(&data, at + 4)?, real_size: u32_at(&data, at + 8)? });
                at += RANGE_SIZE;
            }
            entries.push(Entry { language_mask, ranges });
        }

        // The data block. Every file must be inside the archive.
        let header_at = data_offset.checked_sub(DATA_BLOCK_HEADER_SIZE);
        if header_at.and_then(|at| data.get(at..at + 4)) != Some(DATA_BLOCK_SIGNATURE) {
            return Err("The data block of the archive is missing.".into());
        }
        for (id, entry) in entries.iter().enumerate() {
            for range in &entry.ranges {
                let from = data_offset + range.start as usize;
                if data.get(from..from + range.real_size as usize).is_none() {
                    return Err(format!("The file {id} is outside the archive."));
                }
            }
        }
        Ok(Garc { data, version, header_size, block_count, archive_size, data_offset, largest_file_size, offset_table_size, range_table_size, entries })
    }

    /// Reads an archive from a file. A big file is mapped in memory (see `MAP_FROM_SIZE`).
    pub fn open(path: &Path) -> Result<Garc, String> {
        let error = |e: std::io::Error| format!("{}: {e}", path.display());
        let file = std::fs::File::open(path).map_err(error)?;
        let size = file.metadata().map_err(error)?.len();
        let data = if size > MAP_FROM_SIZE {
            // SAFETY: the map is read only, and the files of the dump do not change while the studio is open.
            Bytes::Mapped(unsafe { memmap2::Mmap::map(&file) }.map_err(error)?)
        } else {
            Bytes::Read(std::fs::read(path).map_err(error)?)
        };
        Garc::parse_bytes(data).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Returns the version of the format.
    pub fn version(&self) -> u16 {
        self.version
    }

    /// Returns the byte order mark: `0xFEFF` for little-endian.
    pub fn byte_order(&self) -> u16 {
        BYTE_ORDER
    }

    /// Returns the size of the header block.
    pub fn header_size(&self) -> usize {
        self.header_size
    }

    /// Returns the number of blocks after the header, as the header says.
    pub fn block_count(&self) -> u16 {
        self.block_count
    }

    /// Returns the size of the archive, as the header says.
    pub fn archive_size(&self) -> u32 {
        self.archive_size
    }

    /// Returns the number of bytes that the archive has in memory.
    pub fn bytes_len(&self) -> usize {
        self.data.len()
    }

    /// Returns the offset of the first byte of the data, from the start of the archive.
    pub fn data_offset(&self) -> usize {
        self.data_offset
    }

    /// Returns the biggest real size of a file, without the padding.
    pub fn largest_file_size(&self) -> u32 {
        self.largest_file_size
    }

    /// Returns the size of the offset table block.
    pub fn offset_table_size(&self) -> usize {
        self.offset_table_size
    }

    /// Returns the size of the range table block.
    pub fn range_table_size(&self) -> usize {
        self.range_table_size
    }

    /// Returns the number of file ids.
    pub fn file_count(&self) -> usize {
        self.entries.len()
    }

    /// Returns the number of ranges: one for each language of each file id.
    pub fn range_count(&self) -> usize {
        self.entries.iter().map(|e| e.ranges.len()).sum()
    }

    /// Returns the language mask of a file id. One bit is one language.
    pub fn language_mask(&self, id: usize) -> Option<u32> {
        self.entries.get(id).map(|e| e.language_mask)
    }

    /// Returns the numbers of the languages that a file id has.
    pub fn languages(&self, id: usize) -> Vec<usize> {
        let mask = self.language_mask(id).unwrap_or(0);
        (0..LANGUAGE_COUNT).filter(|bit| mask & (1 << bit) != 0).collect()
    }

    /// Returns the range of a file for a language.
    ///
    /// The result is `None` when the file id has no file for this language.
    pub fn range(&self, id: usize, language: usize) -> Option<FileRange> {
        self.entries.get(id)?.range(language)
    }

    /// Returns the range of a file for a language, as the game does.
    ///
    /// When the language has no file, the game uses the first file of the id.
    pub fn range_or_first(&self, id: usize, language: usize) -> Option<FileRange> {
        let entry = self.entries.get(id)?;
        entry.range(language).or_else(|| entry.ranges.first().copied())
    }

    /// Returns the real size of a file in bytes.
    pub fn file_size(&self, id: usize, language: usize) -> Option<usize> {
        self.range(id, language).map(|r| r.real_size as usize)
    }

    /// Returns the bytes of a file for a language.
    ///
    /// The file can be compressed.
    pub fn file(&self, id: usize, language: usize) -> Option<&[u8]> {
        self.bytes_of(self.range(id, language)?)
    }

    /// Returns the bytes of a file for a language, as the game does.
    ///
    /// When the language has no file, the function returns the first file of the id.
    pub fn file_or_first(&self, id: usize, language: usize) -> Option<&[u8]> {
        self.bytes_of(self.range_or_first(id, language)?)
    }

    /// The first file of an entry, decompressed when it is compressed. None when the entry has no file or the data is wrong.
    pub fn first_file_decompressed(&self, id: usize) -> Option<Vec<u8>> {
        let bytes = self.first_file(id)?;
        if crate::lz::is_compressed(bytes) {
            crate::lz::decompress(bytes).ok()
        } else {
            Some(bytes.to_vec())
        }
    }

    /// Returns the bytes of a file in the first language that it has.
    pub fn first_file(&self, id: usize) -> Option<&[u8]> {
        let mask = self.language_mask(id)?;
        if mask == 0 {
            return None;
        }
        self.file(id, mask.trailing_zeros() as usize)
    }

    /// Writes a copy of the archive where the file of an id and a language has new bytes. The other files keep their bytes and
    /// their padding; the places after the changed file move. The copy goes to `out` piece by piece: the archive of the models
    /// is 1 GB.
    pub fn write_with_file(&self, id: usize, language: usize, bytes: &[u8], out: &mut dyn std::io::Write) -> Result<(), String> {
        let entry = self.entries.get(id).filter(|entry| entry.range(language).is_some()).ok_or("The archive has no such file.")?;
        let changed = entry.range(language).ok_or("The archive has no such file.")?;
        let changed_slot = (entry.language_mask & ((1u32 << language) - 1)).count_ones() as usize;
        // The places of the files in the data, each one once.
        let mut places: Vec<(u32, u32)> = self.entries.iter().flat_map(|e| e.ranges.iter().map(|r| (r.start, r.end))).collect();
        places.sort_unstable();
        places.dedup();
        // The files of an archive all start at a multiple of the same power of two.
        let alignment = places.iter().fold(0x80u32, |a, &(start, end)| [start, end].iter().fold(a, |a, &v| if v == 0 { a } else { a.min(1 << v.trailing_zeros().min(7)) })).max(4);
        let filler = self
            .entries
            .iter()
            .flat_map(|e| e.ranges.iter())
            .find(|r| r.padding() > 0)
            .and_then(|r| self.data.get(self.data_offset + (r.start + r.real_size) as usize).copied())
            .unwrap_or(0xFF);
        let new_size = u32::try_from(bytes.len()).map_err(|_| "The file is too big.")?;
        let padded = new_size.checked_next_multiple_of(alignment).ok_or("The file is too big.")?;
        // Two files can share one place: then the other one keeps it, and the new bytes go at the end.
        let shared = self.entries.iter().flat_map(|e| e.ranges.iter()).filter(|r| r.start == changed.start && r.end == changed.end).count() > 1;
        let mut moved = std::collections::HashMap::new();
        let mut at = 0u32;
        for &place in &places {
            let replaced = !shared && place == (changed.start, changed.end);
            let size = if replaced { padded } else { place.1.saturating_sub(place.0) };
            moved.insert(place, (at, at.checked_add(size).ok_or("The archive is too big.")?));
            at += size;
        }
        let end_place = (at, at.checked_add(if shared { padded } else { 0 }).ok_or("The archive is too big.")?);
        let data_size = end_place.1;

        let mut head = self.data.get(..self.data_offset).ok_or("The archive is cut.")?.to_vec();
        let first_entry = self.header_size + self.offset_table_size + RANGE_TABLE_HEADER_SIZE;
        for (file, entry) in self.entries.iter().enumerate() {
            let offset = u32_at(&head, self.header_size + 12 + 4 * file)? as usize;
            for (slot, range) in entry.ranges.iter().enumerate() {
                let field = first_entry + offset + 4 + RANGE_SIZE * slot;
                let (mut start, mut end) = moved[&(range.start, range.end)];
                let mut size = range.real_size;
                if (file == id && slot == changed_slot) || (!shared && (range.start, range.end) == (changed.start, changed.end)) {
                    if shared {
                        (start, end) = end_place;
                    }
                    size = new_size;
                }
                for (i, value) in [start, end, size].into_iter().enumerate() {
                    crate::bytes::put32(&mut head, field + 4 * i, value);
                }
            }
        }
        crate::bytes::put32(&mut head, 20, (self.data_offset as u32).checked_add(data_size).ok_or("The archive is too big.")?);
        crate::bytes::put32(&mut head, 24, self.largest_file_size.max(new_size));
        crate::bytes::put32(&mut head, self.data_offset - 4, data_size);

        let error = |e: std::io::Error| format!("Cannot write the archive: {e}");
        let new_bytes = |out: &mut dyn std::io::Write| -> std::io::Result<()> {
            out.write_all(bytes)?;
            out.write_all(&vec![filler; (padded - new_size) as usize])
        };
        out.write_all(&head).map_err(error)?;
        for &(start, end) in &places {
            if !shared && (start, end) == (changed.start, changed.end) {
                new_bytes(out).map_err(error)?;
            } else {
                let from = self.data_offset + start as usize;
                out.write_all(self.data.get(from..self.data_offset + end as usize).ok_or("A file is outside the archive.")?).map_err(error)?;
            }
        }
        if shared {
            new_bytes(out).map_err(error)?;
        }
        Ok(())
    }

    fn bytes_of(&self, range: FileRange) -> Option<&[u8]> {
        let from = self.data_offset + range.start as usize;
        self.data.get(from..from + range.real_size as usize)
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::Dump;

    /// With the dump of the game: a file that is written again with its own bytes gives the same archive, and a longer file
    /// leaves the other files as they were.
    #[test]
    fn a_file_of_an_archive_of_the_game_is_written_again() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        let mut done = 0;
        for number in dump.archive_numbers() {
            let path = dump.archive(number);
            if std::fs::metadata(&path).unwrap().len() > 8 * 1024 * 1024 {
                continue;
            }
            let Ok(garc) = Garc::open(&path) else { continue };
            let files: Vec<(usize, usize)> = (0..garc.file_count()).flat_map(|id| garc.languages(id).into_iter().map(move |language| (id, language))).collect();
            let Some(&(id, language)) = files.get(files.len() / 2) else { continue };
            let bytes = garc.file(id, language).unwrap().to_vec();
            let mut same = Vec::new();
            garc.write_with_file(id, language, &bytes, &mut same).unwrap();
            assert!(same == std::fs::read(&path).unwrap(), "archive {number}: the same bytes give another archive");
            let longer = [bytes.as_slice(), &[7; 301]].concat();
            let mut changed = Vec::new();
            garc.write_with_file(id, language, &longer, &mut changed).unwrap();
            let again = Garc::parse(changed).unwrap();
            assert_eq!(again.file(id, language), Some(longer.as_slice()), "archive {number}");
            for &(other, of) in &files {
                if again.range(other, of).unwrap().start != again.range(id, language).unwrap().start {
                    assert!(again.file(other, of) == garc.file(other, of), "archive {number}: file {other}");
                }
            }
            done += 1;
        }
        println!("{done} archives");
        assert!(done > 100, "{done}");
    }

    /// Builds an archive: one list of (language, bytes) for each file id.
    fn build(files: &[Vec<(usize, Vec<u8>)>]) -> Vec<u8> {
        let mut offsets = Vec::new();
        let mut entries = Vec::new();
        let mut data = Vec::new();
        for file in files {
            offsets.extend_from_slice(&(entries.len() as u32).to_le_bytes());
            let mut mask = 0u32;
            for (language, _) in file {
                mask |= 1 << language;
            }
            entries.extend_from_slice(&mask.to_le_bytes());
            let mut sorted: Vec<&(usize, Vec<u8>)> = file.iter().collect();
            sorted.sort_by_key(|(language, _)| *language);
            for (_, bytes) in sorted {
                let start = data.len() as u32;
                data.extend_from_slice(bytes);
                while data.len() % 4 != 0 {
                    data.push(0);
                }
                entries.extend_from_slice(&start.to_le_bytes());
                entries.extend_from_slice(&(data.len() as u32).to_le_bytes());
                entries.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            }
        }
        let header_size = 28u32;
        let offset_table_size = 12 + offsets.len() as u32;
        let range_table_size = 12 + entries.len() as u32;
        let data_offset = header_size + offset_table_size + range_table_size + 12;
        let mut out = Vec::new();
        out.extend_from_slice(b"CRAG");
        out.extend_from_slice(&header_size.to_le_bytes());
        out.extend_from_slice(&0xFEFFu16.to_le_bytes());
        out.extend_from_slice(&0x0400u16.to_le_bytes());
        out.extend_from_slice(&4u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&data_offset.to_le_bytes());
        out.extend_from_slice(&(data_offset + data.len() as u32).to_le_bytes());
        out.extend_from_slice(&files.iter().flatten().map(|(_, b)| b.len() as u32).max().unwrap_or(0).to_le_bytes());
        out.extend_from_slice(b"OTAF");
        out.extend_from_slice(&offset_table_size.to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&0xFFFFu16.to_le_bytes());
        out.extend_from_slice(&offsets);
        out.extend_from_slice(b"BTAF");
        out.extend_from_slice(&range_table_size.to_le_bytes());
        out.extend_from_slice(&(files.len() as u32).to_le_bytes());
        out.extend_from_slice(&entries);
        out.extend_from_slice(b"BMIF");
        out.extend_from_slice(&12u32.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&data);
        out
    }

    #[test]
    fn files_are_read_back() {
        let bytes = build(&[vec![(0, b"first".to_vec())], vec![(0, b"second file".to_vec())], vec![(0, Vec::new())]]);
        let garc = Garc::parse(bytes).unwrap();
        assert_eq!(garc.file_count(), 3);
        assert_eq!(garc.version(), 0x0400);
        assert_eq!(garc.file(0, 0), Some(&b"first"[..]));
        assert_eq!(garc.file(1, 0), Some(&b"second file"[..]));
        assert_eq!(garc.file_size(1, 0), Some(11));
        assert_eq!(garc.file(2, 0), Some(&b""[..]));
        assert_eq!(garc.largest_file_size(), 11);
    }

    #[test]
    fn the_padding_is_not_part_of_the_file() {
        let garc = Garc::parse(build(&[vec![(0, b"abcde".to_vec())]])).unwrap();
        let range = garc.range(0, 0).unwrap();
        assert_eq!(range.real_size, 5);
        assert_eq!(range.padded_size(), 8);
        assert_eq!(range.padding(), 3);
        assert_eq!(garc.file(0, 0).unwrap().len(), 5);
    }

    #[test]
    fn a_file_with_several_languages_has_one_range_for_each() {
        let bytes = build(&[vec![(0, b"en".to_vec()), (2, b"fr".to_vec()), (5, b"de".to_vec())]]);
        let garc = Garc::parse(bytes).unwrap();
        assert_eq!(garc.language_mask(0), Some(0b100101));
        assert_eq!(garc.languages(0), vec![0, 2, 5]);
        assert_eq!(garc.file(0, 0), Some(&b"en"[..]));
        assert_eq!(garc.file(0, 2), Some(&b"fr"[..]));
        assert_eq!(garc.file(0, 5), Some(&b"de"[..]));
        assert_eq!(garc.file(0, 1), None);
        assert_eq!(garc.first_file(0), Some(&b"en"[..]));
        assert_eq!(garc.range_count(), 3);
    }

    #[test]
    fn a_missing_language_uses_the_first_file_like_the_game() {
        let garc = Garc::parse(build(&[vec![(0, b"en".to_vec()), (2, b"fr".to_vec())]])).unwrap();
        assert_eq!(garc.file(0, 1), None);
        assert_eq!(garc.file_or_first(0, 1), Some(&b"en"[..]));
        assert_eq!(garc.file_or_first(0, 2), Some(&b"fr"[..]));
        assert_eq!(garc.file_or_first(5, 0), None);
    }

    #[test]
    fn a_missing_file_gives_none() {
        let garc = Garc::parse(build(&[vec![(0, b"x".to_vec())]])).unwrap();
        assert_eq!(garc.file(1, 0), None);
        assert_eq!(garc.file(0, 40), None);
    }

    #[test]
    fn a_bad_archive_is_refused() {
        assert!(Garc::parse(Vec::new()).unwrap_err().contains("empty"));
        assert!(Garc::parse(b"not an archive".to_vec()).is_err());
        let mut bytes = build(&[vec![(0, b"data".to_vec())]]);
        bytes.truncate(bytes.len() - 6);
        assert!(Garc::parse(bytes).is_err());
        let mut bytes = build(&[vec![(0, b"data".to_vec())]]);
        bytes[0] = b'X';
        assert!(Garc::parse(bytes).is_err());
    }

    #[test]
    fn an_old_version_is_refused() {
        let mut bytes = build(&[vec![(0, b"data".to_vec())]]);
        bytes[10..12].copy_from_slice(&0x0300u16.to_le_bytes());
        assert!(Garc::parse(bytes).unwrap_err().contains("0x0400"));
    }

    /// With the dump of the game: set `GEN6_DUMP` to the folder that has the folder `a`.
    ///
    /// The test checks what the format says on every archive of the dump.
    #[test]
    fn every_archive_of_the_dump_has_the_known_layout() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        let mut checked = 0;
        for number in dump.archive_numbers() {
            let bytes = std::fs::read(dump.archive(number)).unwrap();
            if bytes.is_empty() {
                continue; // The dump has one empty archive file.
            }
            let garc = Garc::parse(bytes.clone()).unwrap_or_else(|e| panic!("archive {number}: {e}"));
            assert_eq!(garc.version(), SUPPORTED_VERSION, "archive {number}");
            // The data starts after the header, the two tables and the header of the data block.
            let before_data = garc.header_size() + garc.offset_table_size() + garc.range_table_size() + DATA_BLOCK_HEADER_SIZE;
            assert_eq!(garc.data_offset(), before_data, "archive {number}");
            assert_eq!(garc.archive_size() as usize, bytes.len(), "archive {number}");
            // The largest size is the biggest real size, without the padding.
            let mut biggest = 0;
            for id in 0..garc.file_count() {
                for language in garc.languages(id) {
                    let range = garc.range(id, language).unwrap();
                    assert!(range.end >= range.start + range.real_size, "archive {number} file {id}");
                    biggest = biggest.max(range.real_size);
                }
            }
            assert_eq!(garc.largest_file_size(), biggest, "archive {number}");
            checked += 1;
        }
        assert!(checked > 100, "only {checked} archives checked");
    }
}
