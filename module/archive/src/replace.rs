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

//! What the Export and Import buttons of the page work on: a file of an archive, one part of a bundle, or the whole archive.
//! A changed archive goes to the folder of the mods (see [`gen6_core::mods`]): the dump stays as it is.

use gen6_core::{bundle, lz, Garc};
use std::io::Write;
use std::path::Path;

/// The places of the parts of a file that is a bundle (two letters, a number, then the places). None for another file.
pub fn parts(file: &[u8]) -> Option<Vec<(usize, usize)>> {
    if !file.get(..2)?.iter().all(u8::is_ascii_uppercase) {
        return None;
    }
    let ranges = bundle::ranges(file).ok()?;
    let table = 4 + 4 * (ranges.len() + 1);
    let in_order = ranges.iter().all(|&(start, end)| start >= table && end >= start && end <= file.len());
    let follow = ranges.windows(2).all(|pair| pair[0].1 == pair[1].0);
    // The last part ends at the end of the file (some files have a padding after it).
    let whole = ranges.last().is_some_and(|&(_, end)| file.len().checked_sub(end).is_some_and(|rest| rest < bundle::ALIGNMENT));
    (!ranges.is_empty() && in_order && follow && whole).then_some(ranges)
}

/// The bytes as they are, or decompressed when they are compressed.
pub fn plain(bytes: &[u8]) -> Vec<u8> {
    if lz::is_compressed(bytes) {
        if let Ok(plain) = lz::decompress(bytes) {
            return plain;
        }
    }
    bytes.to_vec()
}

/// The new bytes, stored as the old ones were: compressed when the old ones were, else not. The game expects it so.
fn stored(new: Vec<u8>, old: &[u8]) -> Vec<u8> {
    let compressed = |bytes: &[u8]| lz::is_compressed(bytes) && lz::decompress(bytes).is_ok();
    match (compressed(old), compressed(&new)) {
        (true, false) => lz::compress_lz11(&new),
        (false, true) => plain(&new),
        _ => new,
    }
}

/// The bytes of a file of an archive when `new` replaces it, or replaces one part of the bundle that it holds.
pub fn new_file(old: &[u8], part: Option<usize>, new: Vec<u8>) -> Result<Vec<u8>, String> {
    let Some(part) = part else { return Ok(stored(new, old)) };
    let file = plain(old);
    let ranges = parts(&file).ok_or("This file has no parts.")?;
    let &(start, end) = ranges.get(part).ok_or("This file has no such part.")?;
    // The parts all start at a multiple of the same power of two.
    let alignment = ranges.iter().fold(bundle::ALIGNMENT, |a, &(start, _)| if start == 0 { a } else { a.min(1 << start.trailing_zeros().min(7)) });
    let mut new = stored(new, &file[start..end]);
    new.resize(new.len().next_multiple_of(alignment), 0);
    Ok(stored(bundle::replace_part_with(&file, part, &new, alignment)?, old))
}

/// Writes a file in one go: first next to it, then it takes the place. `fill` writes the bytes.
fn write_in_place(to: &Path, fill: impl FnOnce(&mut dyn Write) -> Result<(), String>, before_the_swap: impl FnOnce()) -> Result<(), String> {
    let error = |e: std::io::Error| format!("{}: {e}", to.display());
    if let Some(folder) = to.parent() {
        std::fs::create_dir_all(folder).map_err(error)?;
    }
    let beside = to.with_extension("gen6_new");
    let written = std::fs::File::create(&beside).map_err(error).and_then(|file| {
        let mut out = std::io::BufWriter::new(file);
        fill(&mut out)?;
        out.flush().map_err(error)
    });
    before_the_swap();
    let done = written.and_then(|()| std::fs::rename(&beside, to).map_err(|e| format!("{}: {e}. Close the game, then try again.", to.display())));
    if done.is_err() {
        let _ = std::fs::remove_file(&beside);
    }
    done
}

/// Writes at `to` the archive `garc` with new bytes for one of its files. The archive is closed (`garc` is dropped) before the
/// new one takes its place: the archive that was open can be the one at `to`.
pub fn write_archive(garc: Garc, id: usize, language: usize, bytes: &[u8], to: &Path) -> Result<(), String> {
    let garc = std::cell::RefCell::new(Some(garc));
    write_in_place(to, |out| garc.borrow().as_ref().expect("the archive is open").write_with_file(id, language, bytes, out), || drop(garc.borrow_mut().take()))
}

/// Copies a whole archive that the user chose to `to`, after a check that it is an archive of the game. Gives the number of its
/// files.
pub fn copy_archive(from: &Path, to: &Path) -> Result<usize, String> {
    let count = Garc::open(from)?.file_count();
    write_in_place(
        to,
        |out| {
            let mut file = std::fs::File::open(from).map_err(|e| format!("{}: {e}", from.display()))?;
            std::io::copy(&mut file, out).map(|_| ()).map_err(|e| format!("{}: {e}", to.display()))
        },
        || (),
    )?;
    Ok(count)
}

#[cfg(test)]
mod test {
    use super::*;

    /// A bundle of two parts.
    fn two_parts(first: &[u8], second: &[u8]) -> Vec<u8> {
        let mut out = b"PC\x02\x00".to_vec();
        let start = 0x80;
        for offset in [start, start + first.len(), start + first.len() + second.len()] {
            out.extend_from_slice(&(offset as u32).to_le_bytes());
        }
        out.resize(start, 0);
        out.extend_from_slice(first);
        out.extend_from_slice(second);
        out
    }

    #[test]
    fn a_new_file_is_stored_as_the_old_one_was() {
        let old = vec![5u8; 64];
        let packed = lz::compress_lz11(&old);
        assert_eq!(plain(&new_file(&packed, None, vec![9; 32]).unwrap()), [9u8; 32]);
        assert!(lz::is_compressed(&new_file(&packed, None, vec![9; 32]).unwrap()));
        assert_eq!(new_file(&old, None, lz::compress_lz11(&[9; 32])).unwrap(), [9u8; 32]);
        assert_eq!(new_file(&old, None, vec![9; 32]).unwrap(), [9u8; 32]);
    }

    #[test]
    fn a_table_that_ends_after_the_file_is_not_a_bundle() {
        // Two letters and one part that would end far after the file, as some files of the game look.
        assert!(parts(b"AB\x01\x00\x0c\x00\x00\x00\xff\xff\x00\x00data").is_none());
    }

    #[test]
    fn one_part_of_a_bundle_is_replaced() {
        let file = two_parts(&[1; 0x80], &[2; 0x80]);
        assert_eq!(parts(&file).unwrap(), [(0x80, 0x100), (0x100, 0x180)]);
        assert!(parts(b"GARC and bytes that are not a bundle").is_none());
        for old in [file.clone(), lz::compress_lz11(&file)] {
            let new = new_file(&old, Some(0), vec![7; 0x90]).unwrap();
            assert_eq!(lz::is_compressed(&new), lz::is_compressed(&old));
            let new = plain(&new);
            let ranges = parts(&new).unwrap();
            assert_eq!(&new[ranges[0].0..ranges[0].0 + 0x90], [7u8; 0x90]);
            assert_eq!(&new[ranges[1].0..ranges[1].1], [2u8; 0x80]);
        }
    }
}
