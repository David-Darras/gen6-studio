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

//! The romfs of a game file: a decrypted `.cci` (`.3ds`) or `.cia`.
//!
//! The pages read the romfs as a folder. A game file is opened once: its romfs goes to a folder of the cache, `<cache>/<title id>/romfs`,
//! and the next openings use that folder. The cache is made again when the file changes (its size or its date).

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// The size of a media unit: the offsets of the headers are counted in them.
const UNIT: u64 = 0x200;
const NONE: u32 = 0xFFFF_FFFF;

/// True for the name of a file that this module opens.
pub fn is_game_file(path: &Path) -> bool {
    path.is_file() && path.extension().and_then(|e| e.to_str()).is_some_and(|e| ["cci", "3ds", "cia"].iter().any(|k| e.eq_ignore_ascii_case(k)))
}

/// The folder of the cache of the studio on the computer.
pub fn cache_folder() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config"))).unwrap_or_else(std::env::temp_dir);
    base.join("SangoStudio").join("game_files")
}

fn read_at(file: &mut File, at: u64, size: usize) -> Result<Vec<u8>, String> {
    file.seek(SeekFrom::Start(at)).map_err(|e| e.to_string())?;
    let mut bytes = vec![0; size];
    file.read_exact(&mut bytes).map_err(|_| "The file is too short.".to_string())?;
    Ok(bytes)
}

fn le32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn le64(bytes: &[u8], at: usize) -> u64 {
    u64::from(le32(bytes, at)) | u64::from(le32(bytes, at + 4)) << 32
}

fn be16(bytes: &[u8], at: usize) -> u64 {
    u64::from(bytes[at]) << 8 | u64::from(bytes[at + 1])
}

fn be32(bytes: &[u8], at: usize) -> u64 {
    be16(bytes, at) << 16 | be16(bytes, at + 2)
}

fn align(value: u64, to: u64) -> u64 {
    value.div_ceil(to) * to
}

/// Where the main program of a file starts: in a `.cci` the first partition, in a `.cia` the first content.
fn program_start(file: &mut File) -> Result<u64, String> {
    let head = read_at(file, 0, 0x200)?;
    if &head[0x100..0x104] == b"NCSD" {
        let start = u64::from(le32(&head, 0x120)) * UNIT;
        return if start == 0 { Err("The file has no program.".into()) } else { Ok(start) };
    }
    // A cia: the sizes of its parts, each part starts on a multiple of 64. The contents come after the list of the contents.
    let header = le32(&head, 0) as u64;
    if header != 0x2020 {
        return Err("This is not a .cci or a .cia file.".into());
    }
    let (certs, ticket, tmd) = (u64::from(le32(&head, 8)), u64::from(le32(&head, 0xC)), u64::from(le32(&head, 0x10)));
    let tmd_start = align(align(align(header, 64) + certs, 64) + ticket, 64);
    let content_start = align(tmd_start + tmd, 64);
    // The first chunk of the list of the contents is the program. The signature before the header of the list has a size by its kind.
    let signature = match be32(&read_at(file, tmd_start, 4)?, 0) {
        0x10000 | 0x10003 => 0x240,
        0x10001 | 0x10004 => 0x140,
        0x10002 | 0x10005 => 0x80,
        _ => return Err("The list of the contents of the file is not known.".into()),
    };
    let chunk = read_at(file, tmd_start + signature + 0xC4 + 0x900, 0x30)?;
    if be16(&chunk, 6) & 1 != 0 {
        return Err("This file is encrypted: use a decrypted one.".into());
    }
    Ok(content_start)
}

/// A file of the romfs: its place in the data and its size.
struct Entry {
    path: String,
    at: u64,
    size: u64,
}

/// The folders and the files of the romfs, from its tables.
fn list(file: &mut File, base: u64) -> Result<Vec<Entry>, String> {
    let header = read_at(file, base, 0x28)?;
    if le32(&header, 0) != 0x28 {
        return Err("The romfs of the file is not in the form that the studio knows.".into());
    }
    let (dir_at, dir_size, file_at, file_size, data) = (u64::from(le32(&header, 0xC)), le32(&header, 0x10) as usize, u64::from(le32(&header, 0x1C)), le32(&header, 0x20) as usize, u64::from(le32(&header, 0x24)));
    if dir_size > 0x400_0000 || file_size > 0x400_0000 {
        return Err("The tables of the romfs are too big.".into());
    }
    let dirs = read_at(file, base + dir_at, dir_size)?;
    let files = read_at(file, base + file_at, file_size)?;
    let name = |bytes: &[u8], at: usize, header: usize| -> Result<String, String> {
        let length = le32(bytes, at + header - 4) as usize;
        let raw = bytes.get(at + header..at + header + length).ok_or("A name of the romfs is cut.")?;
        Ok(String::from_utf16_lossy(&raw.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()))
    };
    let mut found = Vec::new();
    let mut stack = vec![(0usize, String::new())];
    let mut guard = 0;
    while let Some((dir, path)) = stack.pop() {
        guard += 1;
        if guard > 200_000 {
            return Err("The tables of the romfs loop.".into());
        }
        let mut file_at = le32(&dirs, dir + 12);
        while file_at != NONE {
            let at = file_at as usize;
            if at + 0x20 > files.len() {
                return Err("A file of the romfs is out of its table.".into());
            }
            found.push(Entry { path: format!("{path}{}", name(&files, at, 0x20)?), at: data + le64(&files, at + 8), size: le64(&files, at + 16) });
            file_at = le32(&files, at + 4);
        }
        let mut child = le32(&dirs, dir + 8);
        while child != NONE {
            let at = child as usize;
            if at + 0x18 > dirs.len() {
                return Err("A folder of the romfs is out of its table.".into());
            }
            stack.push((at, format!("{path}{}/", name(&dirs, at, 0x18)?)));
            child = le32(&dirs, at + 4);
        }
    }
    Ok(found)
}

/// The title number of a game file and the place where its romfs starts.
fn romfs_of(file: &mut File) -> Result<(String, u64), String> {
    let start = program_start(file)?;
    let head = read_at(file, start, 0x200)?;
    if &head[0x100..0x104] != b"NCCH" {
        return Err("The program of the file is not readable: it must be decrypted.".into());
    }
    if head[0x18F] & 4 == 0 {
        return Err("This file is encrypted: use a decrypted one.".into());
    }
    let title = format!("{:016X}", le64(&head, 0x118));
    let (at, size) = (u64::from(le32(&head, 0x1B0)) * UNIT, le32(&head, 0x1B4));
    if size == 0 {
        return Err("The file has no romfs.".into());
    }
    let romfs = start + at;
    let ivfc = read_at(file, romfs, 0x60)?;
    if &ivfc[0..4] != b"IVFC" {
        return Err("The romfs of the file is not in the form that the studio knows.".into());
    }
    let block = 1u64 << le32(&ivfc, 0x4C).clamp(9, 24);
    Ok((title, romfs + align(0x60 + u64::from(le32(&ivfc, 8)), block)))
}

/// The title number of a game file, without extracting it.
pub fn title_of(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(romfs_of(&mut file)?.0)
}

/// Gives the folder with the romfs of a game file: `<cache>/<title id>/romfs`. The files come out of the game file the first time, or
/// when the file changed.
pub fn romfs_folder(path: &Path) -> Result<PathBuf, String> {
    let mut file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    let (title, base) = romfs_of(&mut file)?;
    let stamp = format!("{}:{}", meta.len(), meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs()));
    let folder = cache_folder().join(&title);
    let target = folder.join("romfs");
    let marker = folder.join("source.txt");
    let wanted = format!("{}\n{stamp}", path.display());
    if target.join("a").is_dir() && std::fs::read_to_string(&marker).is_ok_and(|text| text == wanted) {
        return Ok(target);
    }
    let entries = list(&mut file, base)?;
    if !entries.iter().any(|e| e.path.starts_with("a/")) {
        return Err("The romfs of the file has no folder \"a\": this is not a game of the studio.".into());
    }
    let _ = std::fs::remove_dir_all(&folder);
    let mut buffer = vec![0u8; 1 << 20];
    for entry in &entries {
        let to = target.join(&entry.path);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        let mut out = File::create(&to).map_err(|e| format!("{}: {e}", to.display()))?;
        file.seek(SeekFrom::Start(base + entry.at)).map_err(|e| e.to_string())?;
        let mut left = entry.size;
        while left > 0 {
            let part = left.min(buffer.len() as u64) as usize;
            file.read_exact(&mut buffer[..part]).map_err(|_| "The file is too short.".to_string())?;
            out.write_all(&buffer[..part]).map_err(|e| format!("{}: {e}", to.display()))?;
            left -= part as u64;
        }
    }
    std::fs::write(&marker, wanted).map_err(|e| format!("{}: {e}", marker.display()))?;
    Ok(target)
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn a_game_file_is_known_by_its_extension() {
        assert!(!is_game_file(Path::new("nothing.cci")));
    }

    #[test]
    fn a_game_file_gives_its_romfs() {
        let Ok(path) = std::env::var("SANGO_CART") else { return };
        let path = PathBuf::from(path);
        let title = title_of(&path).unwrap();
        let romfs = romfs_folder(&path).unwrap();
        assert!(romfs.join("a").is_dir(), "{title}");
        assert!(romfs.ends_with(Path::new(&title).join("romfs")));
    }
}
