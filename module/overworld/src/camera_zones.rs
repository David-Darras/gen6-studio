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

//! The camera zones of a tileset: rectangles of the world where the camera takes another view. They have the places of one
//! world, so a map that is copied needs its zones at its new place.
//!
//! The part is a number, then 100 bytes for each zone. The rectangle of a zone is at byte 52: the first and the last row of
//! tiles, then the first and the last column.

const ZONE: usize = 100;
const RECT_AT: usize = 52;
/// The tiles of the side of a block.
const BLOCK: i32 = 40;

fn zones(part: &[u8]) -> Vec<&[u8]> {
    let count = part.get(..4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    part.get(4..).unwrap_or_default().chunks_exact(ZONE).take(count).collect()
}

/// [first row, last row, first column, last column], in tiles of the world.
fn rect(zone: &[u8]) -> [i32; 4] {
    std::array::from_fn(|i| i32::from(u16::from_le_bytes([zone[RECT_AT + 2 * i], zone[RECT_AT + 2 * i + 1]])))
}

/// The tiles of the rectangle around these blocks (column, row), in the order of `rect`.
fn around(blocks: &[(usize, usize)]) -> Option<[i32; 4]> {
    let (columns, rows) = (blocks.iter().map(|b| b.0 as i32), blocks.iter().map(|b| b.1 as i32));
    Some([rows.clone().min()? * BLOCK, rows.max()? * BLOCK + BLOCK - 1, columns.clone().min()? * BLOCK, columns.max()? * BLOCK + BLOCK - 1])
}

/// Copies into `dest` the zones of `source` that are over the blocks `from` (column, row). The first of these blocks goes to
/// `to`, and the zones move with it. A zone of `dest` that is all inside the new place goes away (an older copy). Returns the
/// new part and the number of zones that came, or None when there is nothing to change.
pub fn copy(source: &[u8], dest: &[u8], from: &[(usize, usize)], to: (usize, usize)) -> Option<(Vec<u8>, usize)> {
    let first = *from.first()?;
    let old = around(from)?;
    let (rows, columns) = ((to.1 as i32 - first.1 as i32) * BLOCK, (to.0 as i32 - first.0 as i32) * BLOCK);
    let new = [old[0] + rows, old[1] + rows, old[2] + columns, old[3] + columns];
    let came: Vec<Vec<u8>> = zones(source)
        .into_iter()
        .filter_map(|zone| {
            let r = rect(zone);
            // The part of the zone that is over the blocks.
            let cut = [r[0].max(old[0]), r[1].min(old[1]), r[2].max(old[2]), r[3].min(old[3])];
            if cut[0] > cut[1] || cut[2] > cut[3] {
                return None;
            }
            let mut zone = zone.to_vec();
            for (i, value) in [cut[0] + rows, cut[1] + rows, cut[2] + columns, cut[3] + columns].into_iter().enumerate() {
                zone[RECT_AT + 2 * i..RECT_AT + 2 * i + 2].copy_from_slice(&(value.max(0) as u16).to_le_bytes());
            }
            Some(zone)
        })
        .collect();
    let before = zones(dest);
    let mut all: Vec<&[u8]> = before
        .iter()
        .copied()
        .filter(|zone| {
            let r = rect(zone);
            !(r[0] >= new[0] && r[1] <= new[1] && r[2] >= new[2] && r[3] <= new[3])
        })
        .collect();
    let removed = before.len() - all.len();
    if came.is_empty() && removed == 0 {
        return None;
    }
    all.extend(came.iter().map(Vec::as_slice));
    let mut part = (all.len() as u32).to_le_bytes().to_vec();
    part.extend(all.concat());
    part.resize(part.len().div_ceil(sango_core::bundle::ALIGNMENT) * sango_core::bundle::ALIGNMENT, 0);
    Some((part, came.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(rects: &[[u16; 4]]) -> Vec<u8> {
        let mut out = (rects.len() as u32).to_le_bytes().to_vec();
        for r in rects {
            let mut zone = [7u8; ZONE];
            for (i, v) in r.iter().enumerate() {
                zone[RECT_AT + 2 * i..RECT_AT + 2 * i + 2].copy_from_slice(&v.to_le_bytes());
            }
            out.extend(zone);
        }
        out
    }

    #[test]
    fn the_zones_move_with_the_blocks() {
        // Two blocks at (3, 3) and (4, 3) go to (0, 2): 120 columns at the left, 40 rows up.
        let source = part(&[[125, 157, 140, 199], [125, 157, 120, 139], [0, 10, 0, 10]]);
        let dest = part(&[[80, 119, 80, 115], [90, 100, 5, 30]]);
        let (made, came) = copy(&source, &dest, &[(3, 3), (4, 3)], (0, 2)).unwrap();
        let rects: Vec<[i32; 4]> = zones(&made).into_iter().map(rect).collect();
        // The zone of Oldale stays, the old one of the new place goes, the two of the map come.
        assert_eq!((came, rects), (2, vec![[80, 119, 80, 115], [85, 117, 20, 79], [85, 117, 0, 19]]));
        assert_eq!(copy(&part(&[]), &part(&[]), &[(3, 3)], (0, 0)), None);
    }
}
