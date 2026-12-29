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

//! Takes the files of a map of one pair of games (X and Y, or Omega Ruby and Alpha Sapphire) for the other pair.
//!
//! Each function takes the file of the source and a file of the same kind of the target, that gives the parts that the
//! transfer does not take from the source.

use gen6_core::model_version::{convert, ORAS, XY};

/// The parts of a block.
const ATTRIBUTES: usize = 0;
const MODEL: usize = 1;
const COLLISION: usize = 2;
const PROPS: usize = 3;
const HEIGHTS: usize = 4;
const GRASS: usize = 5;

/// The parts of a tileset pack that go from the source: the pictures of the props, the animations of the pictures, the
/// camera zones and the pictures of the ground.
const PROP_PICTURES: usize = 1;
const PICTURE_ANIMATIONS: usize = 2;
const CAMERA_ZONES: usize = 3;
const PICTURES: usize = 11;

/// Writes the tiles of a grid in the form of the target. The grid is the two sizes of the block (4 bytes), then 4 bytes for
/// each tile.
fn convert_tiles(grid: &mut [u8], target: Target) {
    for tile in grid.get_mut(4..).unwrap_or_default().chunks_exact_mut(4) {
        let new = crate::tile::convert(u32::from_le_bytes([tile[0], tile[1], tile[2], tile[3]]), target == Target::Xy);
        tile.copy_from_slice(&new.to_le_bytes());
    }
}

/// The pair of games that gets the files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Xy,
    Oras,
}

impl Target {
    fn version(self) -> u8 {
        match self {
            Target::Xy => XY,
            Target::Oras => ORAS,
        }
    }
}

fn plain(file: &[u8]) -> Result<Vec<u8>, String> {
    if file.first() == Some(&0x11) {
        gen6_core::lz::decompress(file)
    } else {
        Ok(file.to_vec())
    }
}

/// A part of the source in the form of the target: a model file is converted, the other bytes stay.
fn for_target(part: &[u8], target: Target) -> Result<Vec<u8>, String> {
    if part.starts_with(b"BCH\0") {
        convert(part, target.version())
    } else {
        Ok(part.to_vec())
    }
}

/// Puts `part` in place of a part of `pack`.
fn put(pack: &mut Vec<u8>, index: usize, mut part: Vec<u8>) -> Result<(), String> {
    part.resize(part.len().next_multiple_of(gen6_core::bundle::ALIGNMENT), 0);
    *pack = gen6_core::bundle::replace_part(pack, index, &part)?;
    Ok(())
}

/// The file of a block for the target, from the file of the source and a block of the target. The result is not compressed.
///
/// The block has no props: the numbers of the models of the props are not the same in the two pairs of games. The import
/// of a map gives them new numbers.
pub fn block(source: &[u8], template: &[u8], target: Target) -> Result<Vec<u8>, String> {
    let source = plain(source)?;
    let (_, parts) = gen6_core::bundle::split(&source)?;
    if parts.len() <= GRASS {
        return Err("This is not a block of a map.".into());
    }
    let mut pack = plain(template)?;
    let mut grid = parts[ATTRIBUTES].to_vec();
    convert_tiles(&mut grid, target);
    put(&mut pack, ATTRIBUTES, grid)?;
    for index in [COLLISION, HEIGHTS] {
        put(&mut pack, index, parts[index].to_vec())?;
    }
    for index in [MODEL, GRASS] {
        // A block with no tall grass has a part of zeros.
        put(&mut pack, index, for_target(parts[index], target)?)?;
    }
    put(&mut pack, PROPS, vec![0; gen6_core::bundle::ALIGNMENT])?;
    Ok(pack)
}

/// The tileset pack for the target, from the pack of the source and a pack of the target. The result is not compressed.
///
/// The light, the fog, the weather and the list of the props stay the ones of the pack of the target.
pub fn tileset(source: &[u8], template: &[u8], target: Target) -> Result<Vec<u8>, String> {
    let source = plain(source)?;
    let (_, parts) = gen6_core::bundle::split(&source)?;
    if parts.len() <= PICTURES {
        return Err("This is not a tileset of a map.".into());
    }
    let mut pack = plain(template)?;
    for index in [PROP_PICTURES, PICTURE_ANIMATIONS, CAMERA_ZONES, PICTURES] {
        put(&mut pack, index, for_target(parts[index], target)?)?;
    }
    Ok(pack)
}

/// The matrix for the target: the same one with other numbers of blocks. `number` gives the number of the target of each
/// block of the source.
pub fn matrix(source: &[u8], number: impl Fn(u16) -> Option<u16>) -> Result<Vec<u8>, String> {
    let mut pack = plain(source)?;
    let (start, _) = *gen6_core::bundle::ranges(&pack)?.first().ok_or("The matrix is empty.")?;
    let size = |pack: &[u8], at: usize| pack.get(at..at + 2).map(|b| usize::from(u16::from_le_bytes([b[0], b[1]]))).ok_or("The matrix is cut.");
    let cells = size(&pack, start + 4)? * size(&pack, start + 6)?;
    for cell in 0..cells {
        let at = start + 8 + 2 * cell;
        let block = size(&pack, at)? as u16;
        if block == u16::MAX {
            continue;
        }
        let new = number(block).ok_or_else(|| format!("The block {block} of the matrix has no number in the target."))?;
        pack[at..at + 2].copy_from_slice(&new.to_le_bytes());
    }
    Ok(pack)
}

#[cfg(test)]
mod test {
    use super::*;

    /// The files of an archive of a dump, by its number in this dump.
    fn files(dump: &str, number: usize) -> Vec<Vec<u8>> {
        let path = std::path::Path::new(dump).join(format!("a/{}/{}/{}", number / 100, number / 10 % 10, number % 10));
        let garc = gen6_core::Garc::open(&path).unwrap();
        (0..).map_while(|i| garc.first_file(i).map(<[u8]>::to_vec)).collect()
    }

    /// The meshes and the vertices of the models of a block.
    fn shape(pack: &[u8]) -> (usize, usize) {
        let parts = crate::data::read_block_from_bytes(pack).unwrap();
        let meshes = crate::data::block_meshes(&parts).unwrap();
        (meshes.len(), meshes.iter().map(|m| m.positions.len()).sum())
    }

    fn one(source: &[Vec<u8>], template: &[u8], target: Target) -> (usize, Vec<String>) {
        let mut wrong = Vec::new();
        for (number, file) in source.iter().enumerate() {
            match block(file, template, target) {
                Ok(made) => {
                    let (before, after) = (shape(file), shape(&made));
                    if before != after {
                        wrong.push(format!("{number}: {before:?} {after:?}"));
                    }
                }
                Err(error) => wrong.push(format!("{number}: {error}")),
            }
        }
        (source.len(), wrong)
    }

    /// With the dumps of the two pairs of games (`GEN6_DUMP_XY`, `GEN6_DUMP_ORAS`): each block and each tileset goes to the
    /// other pair, with the same meshes.
    #[test]
    fn each_block_and_tileset_goes_to_the_other_games() {
        let (Ok(xy), Ok(oras)) = (std::env::var("GEN6_DUMP_XY"), std::env::var("GEN6_DUMP_ORAS")) else { return };
        let (xy_blocks, oras_blocks) = (files(&xy, 41), files(&oras, 39));
        for (source, template, target) in [(&xy_blocks, &oras_blocks[0], Target::Oras), (&oras_blocks, &xy_blocks[0], Target::Xy)] {
            let (total, wrong) = one(source, template, target);
            println!("{target:?}: {total} blocks, {} wrong", wrong.len());
            assert!(total > 800 && wrong.is_empty(), "{:?}", &wrong[..wrong.len().min(10)]);
        }
        let (xy_tilesets, oras_tilesets) = (files(&xy, 13), files(&oras, 14));
        for (source, template, target) in [(&xy_tilesets, &oras_tilesets[17], Target::Oras), (&oras_tilesets, &xy_tilesets[17], Target::Xy)] {
            let (mut made, mut skipped, mut largest, mut wrong) = (0, 0, 0, Vec::new());
            for (number, file) in source.iter().enumerate() {
                if !plain(file).is_ok_and(|data| data.starts_with(b"AD")) {
                    skipped += 1;
                    continue;
                }
                match tileset(file, template, target) {
                    Ok(pack) => {
                        made += 1;
                        largest = largest.max(gen6_core::lz::compress_lz11(&pack).len());
                    }
                    Err(error) => wrong.push(format!("{number}: {error}")),
                }
            }
            println!("{target:?}: {made} tilesets ({skipped} files are not tilesets), the largest is {largest} bytes compressed, {} wrong", wrong.len());
            assert!(made > 100 && wrong.is_empty(), "{:?}", &wrong[..wrong.len().min(10)]);
        }
    }
}
