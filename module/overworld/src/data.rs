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

//! Loads the data of the game that the tool shows.

use std::collections::{HashMap, HashSet};

use crate::bch::{Bch, Mesh, Texture};
use crate::garc;

/// The part of a block that holds the model of the ground and the objects.
const BLOCK_MODEL_PART: usize = 1;
/// The part of a block that holds the model of the tall grass of the
/// encounters. Many blocks have no such model.
const BLOCK_GRASS_PART: usize = 5;
/// The part of an tileset pack that holds the pictures.
const TILESET_TEXTURE_PART: usize = 11;

/// A block with the pictures that its meshes need.
pub struct Scene {
    pub meshes: Vec<Mesh>,
    /// The pictures by name.
    pub textures: HashMap<String, Texture>,
    pub tileset: Option<usize>,
}

pub(crate) fn open_pack(raw: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    let data = if raw.first() == Some(&0x11) { gen6_core::lz::decompress(raw)? } else { raw.to_vec() };
    let (_, parts) = gen6_core::bundle::split(&data)?;
    Ok(parts.into_iter().map(|p| p.to_vec()).collect())
}

/// Reads the parts of one block of the land archive.
pub fn read_block(arc_dir: &str, block: usize) -> Result<Vec<Vec<u8>>, String> {
    if let Some(file) = crate::edit::sd_block(block) {
        return open_pack(&std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?);
    }
    let files = garc::read(&crate::garc::locate(arc_dir, crate::garc::Archive::Blocks))?;
    let raw = files.get(block).and_then(|f| f.first()).ok_or("no such block")?;
    open_pack(raw)
}

/// The meshes of the model of a block.
pub fn block_meshes(parts: &[Vec<u8>]) -> Result<Vec<Mesh>, String> {
    let part = parts.get(BLOCK_MODEL_PART).ok_or("the block has no model")?;
    let mut meshes = Bch::parse(part)?.meshes()?;
    if let Some(grass) = parts.get(BLOCK_GRASS_PART).filter(|p| p.starts_with(b"BCH\0")) {
        for mut mesh in Bch::parse(grass)?.meshes()? {
            mesh.encounter = true;
            meshes.push(mesh);
        }
    }
    Ok(meshes)
}

/// The name of the picture of a mesh. When the material does not name one,
/// the name of the material is used without the marks that the tools add.
pub fn picture_of(mesh: &Mesh) -> &str {
    if mesh.texture.is_empty() {
        mesh.material.split(['@', '-']).next().unwrap_or(&mesh.material)
    } else {
        &mesh.texture
    }
}

/// Finds the tileset pack that has most of the pictures that the meshes need.
fn find_tileset(files: &[Vec<Vec<u8>>], wanted: &HashSet<&str>) -> Option<usize> {
    let mut best: Option<(usize, usize)> = None;
    for (index, file) in files.iter().enumerate() {
        let Some(raw) = file.first() else { continue };
        let Ok(parts) = open_pack(raw) else { continue };
        let Some(part) = parts.get(TILESET_TEXTURE_PART) else { continue };
        let Ok(model) = Bch::parse(part) else { continue };
        let names = model.names();
        let hits = names.iter().filter(|n| wanted.contains(n.as_str())).count();
        if best.map_or(true, |(h, _)| hits > h) {
            best = Some((hits, index));
        }
    }
    best.filter(|(hits, _)| *hits > 0).map(|(_, i)| i)
}

/// The meshes of the model of several blocks (the archive is read once).
pub fn blocks_meshes(arc_dir: &str, ids: &[usize]) -> Result<Vec<(usize, Vec<Mesh>)>, String> {
    let files = garc::read(&crate::garc::locate(arc_dir, crate::garc::Archive::Blocks))?;
    let mut out = Vec::new();
    for &id in ids {
        let Some(raw) = files.get(id).and_then(|f| f.first()) else { continue };
        let Ok(parts) = open_pack(raw) else { continue };
        if let Ok(meshes) = block_meshes(&parts) {
            out.push((id, meshes));
        }
    }
    Ok(out)
}

/// The names of the pictures of every tileset pack, in the order of the archive.
pub fn tileset_pictures(arc_dir: &str) -> Result<Vec<HashSet<String>>, String> {
    let files = garc::read(&crate::garc::locate(arc_dir, crate::garc::Archive::Tilesets))?;
    Ok(files
        .iter()
        .map(|file| {
            let names = file
                .first()
                .and_then(|raw| open_pack(raw).ok())
                .and_then(|parts| parts.get(TILESET_TEXTURE_PART).and_then(|p| Bch::parse(p).ok().map(|m| m.names())));
            names.unwrap_or_default().into_iter().collect()
        })
        .collect())
}

/// The pictures of a tileset as the tool can copy them (see `bch_edit`), for the
/// names that are asked.
pub fn tileset_texture_blobs(arc_dir: &str, tileset: usize, names: &[String]) -> Result<Vec<crate::bch_edit::TextureBlob>, String> {
    let tilesets = garc::read(&crate::garc::locate(arc_dir, crate::garc::Archive::Tilesets))?;
    let raw = tilesets.get(tileset).and_then(|f| f.first()).ok_or("no such tileset")?;
    let parts = open_pack(raw)?;
    let part = parts.get(TILESET_TEXTURE_PART).ok_or("the tileset has no pictures")?;
    crate::bch_edit::read_textures(part, names)
}

/// A tileset that has a picture: the one of Oldale Town, else the first one of the maps of the game that has it.
pub fn tileset_with(arc_dir: &str, picture: &str) -> Option<usize> {
    let has = |tileset: &usize| crate::data::tileset_textures(arc_dir, *tileset).is_ok_and(|textures| textures.contains_key(picture));
    let mut tried = std::collections::HashSet::new();
    let maps = crate::events::list_worlds(arc_dir).ok()?.into_iter().flat_map(|world| world.maps);
    std::iter::once(crate::editor::BORDER_MAP).chain(maps).filter_map(|map| crate::events::map_tileset(arc_dir, map)).filter(|&t| tried.insert(t)).find(has)
}

/// The tileset pack as the archive has it: the data (not compressed) and whether
/// the archive compresses it.
pub fn tileset_pack(arc_dir: &str, tileset: usize) -> Result<(Vec<u8>, bool), String> {
    let tilesets = garc::read(&crate::garc::locate(arc_dir, crate::garc::Archive::Tilesets))?;
    let raw = tilesets.get(tileset).and_then(|f| f.first()).ok_or("no such tileset")?;
    if raw.first() == Some(&0x11) { Ok((gen6_core::lz::decompress(raw)?, true)) } else { Ok((raw.clone(), false)) }
}

/// The tileset pack as the SD card has it (a file that the tool wrote, with the pictures that it
/// added), else as the archive has it.
pub fn tileset_pack_with_sd(arc_dir: &str, sd_dir: &str, tileset: usize) -> Result<(Vec<u8>, bool), String> {
    let file = crate::plugin_dir::maps(sd_dir, "area").join(format!("{tileset}.bin"));
    // Without the folder of the SD card, the path is not a full one: there is no file to read.
    if let Some(bytes) = file.is_absolute().then(|| std::fs::read(&file).ok()).flatten() {
        if !bytes.is_empty() {
            return if bytes.first() == Some(&0x11) { Ok((gen6_core::lz::decompress(&bytes)?, true)) } else { Ok((bytes, false)) };
        }
    }
    tileset_pack(arc_dir, tileset)
}

/// The part of an tileset pack that holds the pictures.
pub const TILESET_PICTURES: usize = TILESET_TEXTURE_PART;

/// The pictures of one tileset pack, by name.
pub fn tileset_textures(arc_dir: &str, tileset: usize) -> Result<HashMap<String, Texture>, String> {
    // With the pictures that the tool added on the SD card.
    let (pack, _) = tileset_pack_with_sd(arc_dir, &crate::events::sd_dir().unwrap_or_default(), tileset)?;
    let parts = open_pack(&pack)?;
    let part = parts.get(TILESET_TEXTURE_PART).ok_or("the tileset has no pictures")?;
    Ok(Bch::parse(part)?.textures()?.into_iter().map(|t| (t.name.clone(), t)).collect())
}

/// Loads a block with its pictures. Without an tileset number, the tool looks
/// for the tileset pack that fits.
pub fn load_scene(arc_dir: &str, block: usize, tileset: Option<usize>) -> Result<Scene, String> {
    load_scene_from(arc_dir, block, tileset, None)
}

/// Like `load_scene`. With a file, the block comes from this file (a block
/// that the tool wrote) and not from the archive.
pub fn load_scene_from(
    arc_dir: &str,
    block: usize,
    tileset: Option<usize>,
    land_file: Option<&str>,
) -> Result<Scene, String> {
    let parts = match land_file {
        Some(path) => open_pack(&std::fs::read(path).map_err(|e| format!("{path}: {e}"))?)?,
        None => read_block(arc_dir, block)?,
    };
    let meshes = block_meshes(&parts)?;
    let tilesets = garc::read(&crate::garc::locate(arc_dir, crate::garc::Archive::Tilesets))?;
    let tileset = tileset.or_else(|| {
        let wanted: HashSet<&str> = meshes.iter().map(|m| picture_of(m)).collect();
        find_tileset(&tilesets, &wanted)
    });
    let mut textures = HashMap::new();
    if let Some(index) = tileset {
        let raw = match tileset_pack_with_sd(arc_dir, &crate::events::sd_dir().unwrap_or_default(), index) {
            Ok((pack, _)) => pack,
            Err(_) => tilesets.get(index).and_then(|f| f.first()).ok_or("no such tileset")?.clone(),
        };
        let tileset_parts = open_pack(&raw)?;
        let part = tileset_parts.get(TILESET_TEXTURE_PART).ok_or("the tileset has no pictures")?;
        for texture in Bch::parse(part)?.textures()? {
            textures.insert(texture.name.clone(), texture);
        }
    }
    Ok(Scene { meshes, textures, tileset })
}

/// The attributes of the tiles of all the blocks, with how many tiles have
/// each, from the most common. The tool offers them to the brush.
pub fn attribute_values(arc_dir: &str) -> Result<Vec<(u32, usize)>, String> {
    let files = garc::read(&crate::garc::locate(arc_dir, crate::garc::Archive::Blocks))?;
    let mut counts: HashMap<u32, usize> = HashMap::new();
    for file in &files {
        let Some(raw) = file.first() else { continue };
        let Ok(parts) = open_pack(raw) else { continue };
        let Some(grid) = parts.first() else { continue };
        if grid.len() < 4 {
            continue;
        }
        let cells = u16::from_le_bytes([grid[0], grid[1]]) as usize * u16::from_le_bytes([grid[2], grid[3]]) as usize;
        for i in 0..cells.min((grid.len() - 4) / 4) {
            let value = u32::from_le_bytes([grid[4 + 4 * i], grid[5 + 4 * i], grid[6 + 4 * i], grid[7 + 4 * i]]);
            *counts.entry(value).or_default() += 1;
        }
    }
    let mut list: Vec<(u32, usize)> = counts.into_iter().collect();
    list.sort_by_key(|(value, n)| (std::cmp::Reverse(*n), *value));
    Ok(list)
}

/// The parts of a block from the bytes of its file.
pub fn read_block_from_bytes(raw: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    open_pack(raw)
}
