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

//! Pictures of blocks seen from above, drawn by the processor: the small map of the corner of the 3D view, and the picture
//! of a block or of a whole world that the user exports.

use std::collections::HashMap;

use crate::bch::{Bch, Texture};
use crate::events::{self, MatrixLayout};
use crate::garc;

/// The units of the side of a block.
pub(crate) const BLOCK_UNITS: f32 = 720.0;
/// The longest side of an exported picture, in pixels.
const LARGEST: usize = 6144;

/// Draws blocks. It reads the archives once, and keeps the pictures of the tilesets.
pub(crate) struct TopView {
    arc_dir: String,
    sd_dir: String,
    blocks: gen6_core::Garc,
    textures: HashMap<usize, HashMap<String, Texture>>,
    tilesets: HashMap<usize, Option<usize>>,
}

impl TopView {
    pub(crate) fn open(arc_dir: &str, sd_dir: &str) -> Result<Self, String> {
        let blocks = gen6_core::Garc::open(&garc::locate(arc_dir, garc::Archive::Blocks))?;
        Ok(Self { arc_dir: arc_dir.to_string(), sd_dir: sd_dir.to_string(), blocks, textures: Default::default(), tilesets: Default::default() })
    }

    /// The tileset of a map.
    pub(crate) fn tileset_of(&mut self, map: usize) -> Option<usize> {
        let arc = &self.arc_dir;
        *self.tilesets.entry(map).or_insert_with(|| events::map_tileset(arc, map))
    }

    fn pictures(&mut self, tileset: usize) -> &HashMap<String, Texture> {
        let (arc, sd) = (&self.arc_dir, &self.sd_dir);
        self.textures.entry(tileset).or_insert_with(|| {
            let read = || -> Result<Vec<Texture>, String> {
                let (pack, _) = crate::data::tileset_pack_with_sd(arc, sd, tileset)?;
                let parts = crate::data::open_pack(&pack)?;
                Bch::parse(parts.get(crate::data::TILESET_PICTURES).ok_or("the tileset has no pictures")?)?.textures()
            };
            // A tileset that cannot be read leaves its meshes grey.
            read().unwrap_or_default().into_iter().map(|t| (t.name.clone(), t)).collect()
        })
    }

    /// The picture of a block, `side` pixels wide and high, 4 bytes for each pixel: `pack` is the block as it is being edited,
    /// else it is the one of the SD card or of the game. North is at the top.
    pub(crate) fn block(&mut self, id: usize, tileset: Option<usize>, pack: Option<&[u8]>, side: usize) -> Result<Vec<u8>, String> {
        let parts = match pack {
            Some(pack) => crate::data::open_pack(pack)?,
            None => match crate::edit::sd_block(id) {
                Some(file) => crate::data::open_pack(&std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?)?,
                None => {
                    let language = self.blocks.languages(id).into_iter().next().ok_or("no such block")?;
                    crate::data::open_pack(self.blocks.file(id, language).ok_or("no such block")?)?
                }
            },
        };
        let meshes = crate::data::block_meshes(&parts)?;
        let none = HashMap::new();
        let textures = match tileset {
            Some(tileset) => self.pictures(tileset),
            None => &none,
        };
        let mut rgba = vec![0u8; side * side * 4];
        let mut depth = vec![f32::MIN; side * side];
        let scale = side as f32 / BLOCK_UNITS;
        for mesh in &meshes {
            let texture = textures.get(crate::data::picture_of(mesh));
            for triangle in mesh.indices.chunks_exact(3) {
                let corner = |i: u32| -> Option<([f32; 3], [f32; 2])> {
                    let p = mesh.positions.get(i as usize)?;
                    let uv = mesh.uvs.get(i as usize).copied().unwrap_or([0.0, 0.0]);
                    Some(([(p[0] + BLOCK_UNITS / 2.0) * scale, p[1], (p[2] + BLOCK_UNITS / 2.0) * scale], uv))
                };
                let (Some(a), Some(b), Some(c)) = (corner(triangle[0]), corner(triangle[1]), corner(triangle[2])) else { continue };
                crate::photo::fill(&mut rgba, &mut depth, side, [a, b, c], texture);
            }
        }
        Ok(rgba)
    }
}

/// The blocks of a matrix that exist, as a rectangle: first column, first row, columns, rows.
pub(crate) fn extent(layout: &MatrixLayout) -> Option<[usize; 4]> {
    let places = || (0..layout.ids.len()).filter(|&i| events::is_block(layout.ids[i] as usize)).map(|i| (i % layout.width, i / layout.width));
    let (left, top) = (places().map(|p| p.0).min()?, places().map(|p| p.1).min()?);
    let (right, bottom) = (places().map(|p| p.0).max()?, places().map(|p| p.1).max()?);
    Some([left, top, right - left + 1, bottom - top + 1])
}

/// The side of a block in the picture of a rectangle of blocks.
pub(crate) fn side_for(columns: usize, rows: usize) -> usize {
    (LARGEST / columns.max(rows).max(1)).min(1280)
}

/// The picture of a rectangle of blocks of a matrix, with its width and height. `map` is the map of the places that the matrix
/// gives no map; `own` gives the blocks that are being edited.
pub(crate) fn blocks_picture(view: &mut TopView, layout: &MatrixLayout, [left, top, columns, rows]: [usize; 4], map: usize, own: &dyn Fn(usize) -> Option<Vec<u8>>) -> Result<(usize, usize, Vec<u8>), String> {
    let side = side_for(columns, rows);
    let (width, height) = (columns * side, rows * side);
    let mut rgba = vec![0u8; width * height * 4];
    for row in 0..rows {
        for column in 0..columns {
            let (c, r) = (left + column, top + row);
            if c >= layout.width || r >= layout.height {
                continue;
            }
            let id = layout.ids[r * layout.width + c] as usize;
            if !events::is_block(id) {
                continue;
            }
            let zone = layout.zones.get(r * 4 * layout.width * 4 + c * 4).map(|&z| z as usize).filter(|&z| z != 0xFFFF);
            let tileset = view.tileset_of(zone.unwrap_or(map));
            let block = view.block(id, tileset, own(id).as_deref(), side)?;
            for y in 0..side {
                let at = ((row * side + y) * width + column * side) * 4;
                rgba[at..at + side * 4].copy_from_slice(&block[y * side * 4..(y + 1) * side * 4]);
            }
        }
    }
    Ok((width, height, rgba))
}

/// Writes a picture in a PNG file.
pub(crate) fn write_png(path: &std::path::Path, width: usize, height: usize, rgba: &[u8]) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(rgba).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_extent_leaves_the_empty_places_out() {
        let mut layout = MatrixLayout { width: 4, height: 3, ids: vec![0xFFFF; 12], zones: Vec::new() };
        assert_eq!(extent(&layout), None);
        layout.ids[5] = 1;
        layout.ids[10] = 2;
        assert_eq!(extent(&layout), Some([1, 1, 2, 2]));
        assert_eq!((side_for(1, 1), side_for(48, 20)), (1280, 128));
    }

    /// With the dump: the first world is drawn from above and written.
    #[test]
    fn a_world_is_drawn_from_above() {
        let Ok(dir) = std::env::var("GEN6_DUMP") else { return };
        gen6_core::Dump::open(&dir).unwrap();
        let blocks = |w: &events::WorldInfo| events::read_matrix(&dir, "", w.matrix).ok().and_then(|l| extent(&l)).map_or(0, |r| r[2] * r[3]);
        let world = events::list_worlds(&dir).unwrap().into_iter().max_by_key(blocks).unwrap();
        let layout = events::read_matrix(&dir, "", world.matrix).unwrap();
        let rect = extent(&layout).unwrap();
        let mut view = TopView::open(&dir, "").unwrap();
        let start = std::time::Instant::now();
        let (width, height, rgba) = blocks_picture(&mut view, &layout, rect, world.maps[0], &|_| None).unwrap();
        println!("{} x {} blocks, {width} x {height} pixels, {:?}", rect[2], rect[3], start.elapsed());
        let drawn = rgba.chunks_exact(4).filter(|p| p[3] != 0).count();
        assert!(drawn > width * height / 10, "{drawn}");
        let path = std::env::temp_dir().join("gen6_world.png");
        write_png(&path, width, height, &rgba).unwrap();
        println!("{}", path.display());
    }
}
