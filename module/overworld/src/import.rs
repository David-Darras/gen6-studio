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

//! Makes a new map from a map of the other pair of games: a map of X and Y in Omega Ruby and Alpha Sapphire, and the
//! opposite.
//!
//! The new map gets the ground, the walls, the tiles, the tall grass, the props (houses, trees), the pictures and the camera
//! zones of the source. It has no character and no warp. The other things of a map come from the map of the world where the
//! new one is made.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use gen6_core::game::Game;
use gen6_core::model_version::{convert, ORAS, XY};

use crate::bch_edit::TextureBlob;
use crate::edit::Prop;
use crate::events::{self, MapEvents, MatrixLayout};
use crate::props;
use crate::transfer::{self, Target};

/// The parts of a tileset pack, and the part of a block pack that lists the props.
const PROP_PICTURES: usize = 1;
const CAMERA_PART: usize = 3;
const WILD_PART: usize = 3;
const PROPS_PART: usize = 3;
/// The part of a block that starts with its row and its column in the world.
const PLACE_PART: usize = 4;

/// The files of the other pair of games, in the folder of their RomFS.
pub struct SourceGame {
    pub folder: PathBuf,
    pub is_x_y: bool,
}

/// A map of the source that can be imported.
#[derive(Clone, Debug)]
pub struct SourceMap {
    pub map: usize,
    pub name: String,
    /// The number of its blocks.
    pub blocks: usize,
}

/// Where the new map goes.
pub struct Place<'a> {
    /// The folder of the RomFS of the open game.
    pub arc_dir: &'a str,
    pub sd_dir: &'a str,
    /// The number of the matrix of the world, and this matrix.
    pub matrix: usize,
    pub layout: &'a MatrixLayout,
    /// The empty cell (column, row) of the first block.
    pub cell: (usize, usize),
    /// A map of this world: the new map takes its settings and its tileset.
    pub world_map: usize,
    /// The name of the place. Empty: the one of `world_map`.
    pub name: &'a str,
}

/// What an import made.
pub struct Imported {
    pub map: usize,
    pub blocks: Vec<usize>,
    pub layout: MatrixLayout,
    pub message: String,
}

fn plain(file: &[u8]) -> Result<Vec<u8>, String> {
    if file.first() == Some(&0x11) {
        gen6_core::lz::decompress(file)
    } else {
        Ok(file.to_vec())
    }
}

fn parts(pack: &[u8]) -> Result<Vec<&[u8]>, String> {
    Ok(gen6_core::bundle::split(pack)?.1)
}

impl SourceGame {
    /// Opens the folder of the RomFS of a game.
    pub fn open(folder: &Path) -> Result<SourceGame, String> {
        if !folder.join("a/0/1/3").is_file() {
            return Err(format!("{} is not the folder of the files of a game (it has no a/0/1/3).", folder.display()));
        }
        // X and Y stop at the archive 270.
        Ok(SourceGame { folder: folder.to_path_buf(), is_x_y: !folder.join("a/2/7/1").is_file() })
    }

    /// The folder of a game of the other pair that this computer has: the files that the studio took from a game file, else
    /// a dump of the emulator.
    pub fn find(target_is_x_y: bool) -> Option<PathBuf> {
        let mut bases = vec![gen6_core::cart::cache_folder()];
        if let Some(data) = std::env::var_os("APPDATA") {
            bases.push(Path::new(&data).join("Azahar/dump/romfs"));
        }
        Game::ALL.iter().filter(|game| game.is_x_y() != target_is_x_y).flat_map(|game| bases.iter().flat_map(|base| [base.join(game.title_id()).join("romfs"), base.join(game.title_id())])).find(|folder| SourceGame::open(folder).is_ok_and(|source| source.is_x_y != target_is_x_y))
    }

    /// The number of the archive of the models of the props.
    fn prop_archive(&self) -> usize {
        if self.is_x_y {
            24
        } else {
            23
        }
    }

    fn files(&self, archive: usize) -> Result<gen6_core::Garc, String> {
        gen6_core::Garc::open(&self.folder.join(format!("a/{}/{}/{}", archive / 100, archive / 10 % 10, archive % 10)))
    }

    /// The numbers of the archives of the maps, the tilesets, the blocks and the matrices.
    fn archives(&self) -> [usize; 4] {
        if self.is_x_y {
            [12, 13, 41, 42]
        } else {
            [13, 14, 39, 40]
        }
    }

    fn file(archive: &gen6_core::Garc, number: usize) -> Result<Vec<u8>, String> {
        plain(archive.first_file(number).ok_or_else(|| format!("The game has no file {number}."))?)
    }

    /// The settings of a map: the numbers of its tileset and of its matrix.
    fn settings(maps: &gen6_core::Garc, map: usize) -> Option<(usize, usize)> {
        let pack = SourceGame::file(maps, map).ok()?;
        let settings = parts(&pack).ok()?.first().filter(|part| part.len() >= 6)?.to_vec();
        Some((usize::from(u16::from_le_bytes([settings[2], settings[3]])), usize::from(u16::from_le_bytes([settings[4], settings[5]]))))
    }

    /// The blocks of a map with their places in its world.
    fn cells(layout: &MatrixLayout, map: usize) -> Vec<(usize, usize, u16)> {
        // A world with no grid of maps is the world of one map.
        if layout.zones.is_empty() {
            (0..layout.ids.len()).filter(|&at| events::is_block(usize::from(layout.ids[at]))).map(|at| (at % layout.width, at / layout.width, layout.ids[at])).collect()
        } else {
            crate::viewer::map_cells(layout, map)
        }
    }

    /// The maps of the game that have blocks.
    pub fn maps(&self) -> Result<Vec<SourceMap>, String> {
        let [maps, _, _, matrices] = self.archives();
        let (maps, matrices) = (self.files(maps)?, self.files(matrices)?);
        let names = crate::names::map_names_of(self.is_x_y);
        let mut layouts: BTreeMap<usize, Option<MatrixLayout>> = BTreeMap::new();
        let mut found = Vec::new();
        for (map, name) in names.iter().enumerate() {
            let Some((_, matrix)) = SourceGame::settings(&maps, map) else { continue };
            let layout = layouts.entry(matrix).or_insert_with(|| matrices.first_file(matrix).and_then(|raw| events::parse_matrix(raw).ok()));
            let blocks = layout.as_ref().map_or(0, |layout| SourceGame::cells(layout, map).len());
            if blocks > 0 {
                found.push(SourceMap { map, name: (*name).to_string(), blocks });
            }
        }
        Ok(found)
    }
}

/// The offset in a model file of the word that gives the length of its texts.
fn strings_length(data: &[u8]) -> usize {
    gen6_core::model::Layout::of(data).strings_length
}

/// Changes a name of a model file for another one of the same length.
fn rename(data: &mut [u8], old: &str, new: &str) {
    let word = |data: &[u8], at: usize| data.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let (Some(mut at), Some(length)) = (word(data, 12), word(data, strings_length(data))) else { return };
    let end = (at + length).min(data.len());
    while at < end {
        let size = data[at..end].iter().position(|&b| b == 0).unwrap_or(end - at);
        if &data[at..at + size] == old.as_bytes() && new.len() == old.len() {
            data[at..at + size].copy_from_slice(new.as_bytes());
        }
        at += size + 1;
    }
}

/// A name of the length of `name` that no picture has: its last letters change.
fn free_name(name: &str, taken: &BTreeSet<String>) -> Result<String, String> {
    const MARKS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut bytes = name.as_bytes().to_vec();
    let last = bytes.len().checked_sub(2).ok_or_else(|| format!("The picture {name} cannot take another name."))?;
    bytes[last] = b'~';
    for &mark in MARKS {
        bytes[last + 1] = mark;
        let new = String::from_utf8_lossy(&bytes).into_owned();
        if !taken.contains(&new) {
            return Ok(new);
        }
    }
    Err(format!("The picture {name} cannot take another name."))
}

/// The pictures that the materials of a model name.
fn pictures_of_model(model: &[u8], names: &mut BTreeSet<String>) -> Result<(), String> {
    for material in gen6_core::model::parse_model(model)?.materials {
        names.extend(material.units.into_iter().map(|unit| unit.texture));
        names.insert(material.texture);
    }
    names.remove("");
    Ok(())
}

/// The pictures that the meshes of a block name.
fn pictures_of(block: &[u8], names: &mut BTreeSet<String>) -> Result<(), String> {
    let parts = crate::data::read_block_from_bytes(block)?;
    for mesh in crate::data::block_meshes(&parts)? {
        names.insert(crate::data::picture_of(&mesh).to_string());
        names.extend(mesh.more_pictures.iter().map(|(name, _)| name.clone()));
    }
    names.remove("");
    Ok(())
}

/// Adds all the names that the models of a bundle write. A material names pictures that the list of the meshes does not
/// give, such as the one of the shadows: the other names find no picture, so they do no harm.
fn names_in_models(bundle: &[u8], names: &mut BTreeSet<String>) {
    let Ok(parts) = parts(bundle) else { return };
    for part in parts.iter().filter(|part| part.starts_with(b"BCH\0")) {
        let word = |at: usize| part.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
        let text = part.get(word(12)..word(16)).unwrap_or_default();
        names.extend(text.split(|&byte| byte == 0).filter(|name| !name.is_empty()).map(|name| String::from_utf8_lossy(name).into_owned()));
    }
}

/// Writes in a block its place in the world. The game keeps four blocks at most and takes one out by this place: with the
/// place that the block had in another world, it takes none out, and it stops on the fifth.
fn set_place(block: &mut [u8], column: usize, row: usize) -> Result<(), String> {
    let &(start, end) = gen6_core::bundle::ranges(block)?.get(PLACE_PART).ok_or("A block has no place in a world.")?;
    let place = block.get_mut(start..end).and_then(|part| part.get_mut(..2)).ok_or("A block has no place in a world.")?;
    place.copy_from_slice(&[u8::try_from(row).map_err(|e| e.to_string())?, u8::try_from(column).map_err(|e| e.to_string())?]);
    Ok(())
}

/// Puts `part` in place of a part of `pack`.
fn put(pack: &mut Vec<u8>, index: usize, mut part: Vec<u8>) -> Result<(), String> {
    part.resize(part.len().next_multiple_of(gen6_core::bundle::ALIGNMENT), 0);
    *pack = gen6_core::bundle::replace_part(pack, index, &part)?;
    Ok(())
}

/// What a merge of pictures made.
struct Merged {
    /// The pictures of the world, with the new ones.
    pictures: Vec<u8>,
    added: usize,
    /// The pictures that took another name: the old one and the new one.
    renamed: Vec<(String, String)>,
}

/// Gives the pictures `needed` of `source` (a part of a tileset) to the pictures of the world. A picture whose name the
/// world has with other data takes another name: the models that name it must take it too.
fn merge_pictures(source: &[u8], world: &[u8], needed: BTreeSet<String>, target: u8) -> Result<Merged, String> {
    // Through the older form: it has one block of raw data, and the pictures can only be added to such a file.
    let one_block = |part: &[u8]| convert(&convert(part, XY)?, ORAS);
    let source = one_block(source)?;
    let world_new = one_block(world)?;
    let needed: Vec<String> = needed.into_iter().collect();
    let there: BTreeSet<String> = crate::bch_edit::texture_names(&world_new)?.into_iter().collect();
    let known = crate::bch_edit::read_textures(&world_new, &needed)?;
    let mut taken = there.clone();
    taken.extend(crate::bch_edit::texture_names(&source)?);
    let mut added: Vec<TextureBlob> = Vec::new();
    let mut renamed = Vec::new();
    for mut picture in crate::bch_edit::read_textures(&source, &needed)? {
        if there.contains(&picture.name) {
            if known.iter().any(|p| p.name == picture.name && p.raw == picture.raw && p.kind_word == picture.kind_word) {
                continue;
            }
            let new = free_name(&picture.name, &taken)?;
            renamed.push((picture.name.clone(), new.clone()));
            taken.insert(new.clone());
            picture.name = new;
        }
        added.push(picture);
    }
    if added.is_empty() {
        return Ok(Merged { pictures: world.to_vec(), added: 0, renamed });
    }
    let bigger = crate::bch_edit::add_textures(&world_new, &added)?;
    Ok(Merged { pictures: convert(&bigger, target)?, added: added.len(), renamed })
}

/// Gives the part `to` of `pack` the pictures of `needed` that it does not have, from the part `from` of the source. A
/// model can name a picture, such as the one of the shadows, that the tileset of the source keeps in the other part only:
/// without it the game cannot make the model, and it stops on a black screen.
fn borrow_pictures(pack: &mut Vec<u8>, source_parts: &[&[u8]], from: usize, to: usize, needed: &BTreeSet<String>, version: u8) -> Result<usize, String> {
    let world = parts(pack)?.get(to).ok_or("The tileset of the world has no pictures.")?.to_vec();
    let there: BTreeSet<String> = crate::bch_edit::texture_names(&world)?.into_iter().collect();
    let missing: BTreeSet<String> = needed.difference(&there).cloned().collect();
    if missing.is_empty() {
        return Ok(0);
    }
    let source = source_parts.get(from).ok_or("The tileset of the source has no pictures.")?;
    let merged = merge_pictures(source, &world, missing, version)?;
    if merged.added > 0 {
        put(pack, to, merged.pictures)?;
    }
    Ok(merged.added)
}

/// Changes the names of the pictures of a model file.
fn rename_all(data: &mut [u8], renamed: &[(String, String)]) {
    renamed.iter().for_each(|(old, new)| rename(data, old, new));
}

/// The middle value of a list of heights.
fn middle(heights: &mut [f32]) -> Option<f32> {
    heights.sort_by(f32::total_cmp);
    heights.get(heights.len() / 2).copied()
}

/// Gives the file of a new map its wild Pokémon, in place of the ones of the map that it is a copy of.
fn set_wild(sd: &str, map: usize, table: &[u8]) -> Result<(), String> {
    let folder = crate::plugin_dir::maps(sd, "zone");
    let path = folder.join(format!("{map}.bin"));
    let raw = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let pack = gen6_core::bundle::replace_part_with(&plain(&raw)?, WILD_PART, table, 4)?;
    let bytes = if raw.first() == Some(&0x11) { gen6_core::lz::compress_lz11(&pack) } else { pack };
    gen6_core::write_whole(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    crate::edit::write_index(&folder, map, bytes.len())
}

/// The room that the form of Omega Ruby and Alpha Sapphire takes more than the one of X and Y, for the pictures of the
/// ground of a world and for the ones of its props.
const LONGER_GROUND: usize = 0x8000;
const LONGER_PROPS: usize = 0x2000;

/// Makes a new map in an empty place of a world from a map of the other pair of games.
pub fn run(source: &SourceGame, map: usize, place: &Place) -> Result<Imported, String> {
    let target_x_y = Game::current().is_x_y();
    if source.is_x_y == target_x_y {
        return Err("The source is a game of the same pair as the open one.".into());
    }
    let target = if target_x_y { Target::Xy } else { Target::Oras };
    let mut layout = place.layout.clone();
    if layout.zones.len() != layout.width * 4 * layout.height * 4 {
        return Err("This world has no grid of maps in its file.".into());
    }
    let (sd, arc) = (place.sd_dir, place.arc_dir);
    let [maps, tilesets, lands, matrices] = source.archives();
    let (maps, tilesets, lands, matrices) = (source.files(maps)?, source.files(tilesets)?, source.files(lands)?, source.files(matrices)?);
    let (tileset, matrix) = SourceGame::settings(&maps, map).ok_or("The source has no such map.")?;
    // The wild Pokémon of the map, in the form of the open game.
    let wild = SourceGame::file(&maps, map).ok().and_then(|pack| parts(&pack).ok()?.get(WILD_PART).map(|part| crate::wild::convert(part, target_x_y))).unwrap_or_default();
    let from = events::parse_matrix(matrices.first_file(matrix).ok_or("The source has no matrix for this map.")?)?;
    let cells = SourceGame::cells(&from, map);
    let places = crate::viewer::place_blocks(&cells, place.cell, layout.width, layout.height, &layout.ids)?;

    let zone = events::new_map_numbers(sd).into_iter().find(|z| !layout.zones.contains(&(*z as u16))).ok_or("No number of map is free.")?;
    let mut sources: Vec<u16> = cells.iter().map(|cell| cell.2).collect();
    sources.sort_unstable();
    sources.dedup();
    let numbers: Vec<usize> = events::new_block_numbers(sd).into_iter().filter(|b| !layout.ids.contains(&(*b as u16))).take(sources.len()).collect();
    if numbers.len() < sources.len() {
        return Err("No number of block is free.".into());
    }

    // The blocks, in the form of the open game.
    let game_blocks = crate::garc::read(&crate::garc::locate(arc, crate::garc::Archive::Blocks))?;
    let template = game_blocks.first().and_then(|f| f.first()).ok_or("The open game has no block.")?;
    // The props of each block, at their places in the new world. A prop has its place in the world, not in its block.
    let side = events::BLOCK_TILES as f32 * events::TILE;
    let mut blocks = Vec::new();
    let mut lists: Vec<Vec<Prop>> = Vec::new();
    for &block in &sources {
        let file = lands.first_file(usize::from(block)).ok_or_else(|| format!("The source has no block {block}."))?;
        blocks.push(transfer::block(file, template, target).map_err(|e| format!("Block {block}: {e}"))?);
        let &(column, row, _) = cells.iter().find(|cell| cell.2 == block).ok_or("A block is missing.")?;
        let &(x, z, _) = places.iter().find(|place| place.2 == block).ok_or("A block is missing.")?;
        let mut list = parts(&plain(file)?)?.get(PROPS_PART).map_or_else(Vec::new, |part| crate::edit::props_of(part));
        for prop in &mut list {
            prop.x += (x as f32 - column as f32) * side;
            prop.z += (z as f32 - row as f32) * side;
        }
        lists.push(list);
    }

    // The ground of the two games is not at the same height, and a world of X and Y has several: the new map takes the
    // height of the blocks next to it.
    let mut new_floors = Vec::new();
    for block in &blocks {
        new_floors.extend(crate::edit::EditableBlock::floors(block)?);
    }
    let land = crate::plugin_dir::maps(sd, "land");
    let near = |at: usize| places.iter().map(|p| p.0.abs_diff(at % layout.width) + p.1.abs_diff(at / layout.width)).min().unwrap_or(0);
    let taken: Vec<usize> = (0..layout.ids.len()).filter(|&at| events::is_block(usize::from(layout.ids[at]))).collect();
    let nearest = taken.iter().map(|&at| near(at)).min();
    let mut old_floors = Vec::new();
    for &at in taken.iter().filter(|&&at| Some(near(at)) == nearest) {
        let number = usize::from(layout.ids[at]);
        let file = std::fs::read(land.join(format!("{number}.bin"))).ok().or_else(|| game_blocks.get(number).and_then(|f| f.first()).cloned());
        if let Some(file) = file {
            old_floors.extend(crate::edit::EditableBlock::floors(&plain(&file)?).unwrap_or_default());
        }
    }
    let delta = match (middle(&mut old_floors), middle(&mut new_floors)) {
        (Some(old), Some(new)) => (old - new).round(),
        _ => 0.0,
    };
    if delta != 0.0 {
        for block in &mut blocks {
            *block = crate::edit::EditableBlock::raised(block, delta)?;
        }
        lists.iter_mut().flatten().for_each(|prop| prop.y += delta);
    }

    // The tileset of the world: the pictures of the blocks and the camera zones.
    let world_tileset = events::map_tileset(arc, place.world_map).ok_or("The tileset of the world is not found.")?;
    let (mut pack, compressed) = crate::data::tileset_pack_with_sd(arc, sd, world_tileset)?;
    let source_pack = SourceGame::file(&tilesets, tileset)?;
    let source_parts = parts(&source_pack)?;
    let source_pictures = source_parts.get(crate::data::TILESET_PICTURES).ok_or("The tileset of the source has no pictures.")?;
    let world_pictures = parts(&pack)?.get(crate::data::TILESET_PICTURES).ok_or("The tileset of the world has no pictures.")?.to_vec();
    let version = if target_x_y { XY } else { ORAS };
    let mut needed = BTreeSet::new();
    for block in &blocks {
        pictures_of(block, &mut needed)?;
    }
    let ground = merge_pictures(source_pictures, &world_pictures, needed.clone(), version)?;
    for block in &mut blocks {
        for (start, end) in gen6_core::bundle::ranges(block)? {
            if block[start..end].starts_with(b"BCH\0") {
                rename_all(&mut block[start..end], &ground.renamed);
            }
        }
    }
    let mut added = ground.added;
    if added > 0 {
        put(&mut pack, crate::data::TILESET_PICTURES, ground.pictures)?;
    }
    let mut named = needed;
    blocks.iter().for_each(|block| names_in_models(block, &mut named));
    for from in [crate::data::TILESET_PICTURES, PROP_PICTURES] {
        added += borrow_pictures(&mut pack, &source_parts, from, crate::data::TILESET_PICTURES, &named, version)?;
    }
    // X and Y have a limited room for these pictures: the ones that the worlds do not have become smaller when it is full.
    let mut smaller = 0;
    if target_x_y && added > 0 {
        let game = crate::data::tileset_pack(arc, world_tileset)?.0;
        let game_pictures = parts(&game)?.get(crate::data::TILESET_PICTURES).ok_or("The tileset of the world has no pictures.")?.to_vec();
        let now = parts(&pack)?.get(crate::data::TILESET_PICTURES).ok_or("The tileset of the world has no pictures.")?.to_vec();
        let (fitted, count) = crate::pictures::fit(&now, &game_pictures, crate::pictures::LIMIT_X_Y)?;
        if count > 0 {
            put(&mut pack, crate::data::TILESET_PICTURES, fitted)?;
            smaller = count;
        }
    }

    // The models of the props, their pictures and their records.
    let source_records = props::records(source_parts.first().ok_or("The tileset of the source is empty.")?);
    let kinds: BTreeSet<u32> = lists.iter().flatten().map(|prop| prop.kind).filter(|kind| source_records.contains_key(kind)).collect();
    let prop_archive = source.prop_archive();
    let prop_files = source.files(prop_archive)?;
    let mut packs = BTreeMap::new();
    let mut needed = BTreeSet::new();
    for &kind in &kinds {
        let file = SourceGame::file(&prop_files, kind as usize)?;
        pictures_of_model(parts(&file)?.first().ok_or("A prop has no model.")?, &mut needed)?;
        packs.insert(kind, file);
    }
    let mut records = props::records(parts(&pack)?.first().ok_or("The tileset of the world is empty.")?);
    let mut numbers_of_props = BTreeMap::new();
    let mut new_props = Vec::new();
    let mut models_size = 0;
    if !kinds.is_empty() {
        let source_pictures = source_parts.get(PROP_PICTURES).ok_or("The tileset of the source has no pictures of props.")?;
        let world_pictures = parts(&pack)?.get(PROP_PICTURES).ok_or("The tileset of the world has no pictures of props.")?.to_vec();
        let merged = merge_pictures(source_pictures, &world_pictures, needed.clone(), version)?;
        added += merged.added;
        if merged.added > 0 {
            put(&mut pack, PROP_PICTURES, merged.pictures)?;
        }
        let mut named = needed;
        packs.values().for_each(|file| names_in_models(file, &mut named));
        for from in [PROP_PICTURES, crate::data::TILESET_PICTURES] {
            added += borrow_pictures(&mut pack, &source_parts, from, PROP_PICTURES, &named, version)?;
        }
        let folder = crate::plugin_dir::maps(sd, "prop");
        for (&kind, file) in &packs {
            let made = props::convert_prop(file, &source_records[&kind], version, |part| rename_all(part, &merged.renamed)).map_err(|e| format!("Prop {kind}: {e}"))?;
            let taken = |number| records.contains_key(&number) || new_props.iter().any(|(other, _)| *other == number);
            let number = match new_props.iter().find(|(_, bytes)| *bytes == made.pack) {
                Some(&(number, _)) => number,
                None => {
                    let number = props::number_for(&folder, &made.pack, taken)?;
                    new_props.push((number, made.pack));
                    number
                }
            };
            let mut record = made.record;
            props::set_number(&mut record, number);
            records.insert(number, record);
            numbers_of_props.insert(kind, number);
        }
        put(&mut pack, 0, props::records_part(&records))?;
        // The sizes of the models that the world loads: the new ones of the card, and the ones that it had.
        let game_props = crate::garc::read(&crate::garc::locate(arc, crate::garc::Archive::Props)).unwrap_or_default();
        for &number in records.keys() {
            models_size += match new_props.iter().find(|(new, _)| *new == number) {
                Some((_, bytes)) => plain(bytes)?.len(),
                None => match std::fs::read(folder.join(format!("{number}.bin"))) {
                    Ok(bytes) => plain(&bytes)?.len(),
                    Err(_) => game_props.get(number as usize).and_then(|f| f.first()).and_then(|f| plain(f).ok()).map_or(0, |f| f.len()),
                },
            };
        }
    }
    // A prop with no record stops the game: it is left out.
    let mut props_made = 0;
    for (block, list) in blocks.iter_mut().zip(lists) {
        let list: Vec<Prop> = list.into_iter().filter_map(|prop| numbers_of_props.get(&prop.kind).map(|&kind| Prop { kind, ..prop })).collect();
        props_made += list.len();
        if !list.is_empty() {
            put(block, PROPS_PART, props::list_part(&list))?;
        }
    }
    let world_parts = parts(&pack)?;
    let zones = match (source_parts.get(CAMERA_PART), world_parts.get(CAMERA_PART)) {
        // X and Y need a zone for the camera to follow the player. The cameras of the other pair do not come.
        (_, Some(to_part)) if target_x_y => {
            let blocks: Vec<(usize, usize)> = places.iter().map(|place| (place.0, place.1)).collect();
            Some((crate::camera_zones::follow(to_part, &blocks), blocks.len()))
        }
        (Some(from_part), Some(to_part)) => {
            let from: Vec<(usize, usize)> = cells.iter().map(|cell| (cell.0, cell.1)).collect();
            crate::camera_zones::copy(from_part, to_part, &from, (places[0].0, places[0].1))
        }
        _ => None,
    };
    let camera = zones.as_ref().map_or(0, |(_, count)| *count);
    if let Some((mut part, count)) = zones {
        if !target_x_y {
            crate::camera_zones::raise_last(&mut part, count, delta);
        }
        put(&mut pack, CAMERA_PART, part)?;
    }
    // Omega Ruby and Alpha Sapphire have a limited room too, for the pictures of the ground and for the ones of the props.
    // The pictures are made smaller in the form of X and Y.
    if !target_x_y && added > 0 {
        let game = crate::data::tileset_pack(arc, world_tileset)?.0;
        for (index, limit) in [(crate::data::TILESET_PICTURES, crate::pictures::LIMIT_ORAS - LONGER_GROUND), (PROP_PICTURES, crate::pictures::LIMIT_ORAS_PROPS - LONGER_PROPS)] {
            let now = parts(&pack)?.get(index).ok_or("The tileset of the world has no pictures.")?.to_vec();
            if now.len() <= limit {
                continue;
            }
            let game_pictures = parts(&game)?.get(index).ok_or("The tileset of the world has no pictures.")?.to_vec();
            let (fitted, count) = crate::pictures::fit(&convert(&now, XY)?, &convert(&game_pictures, XY)?, limit)?;
            put(&mut pack, index, convert(&fitted, ORAS)?)?;
            smaller += count;
        }
    }
    let tileset_bytes = (added > 0 || camera > 0 || !kinds.is_empty()).then(|| if compressed { gen6_core::lz::compress_lz11(&pack) } else { pack });

    // Everything is ready: the files are written.
    let write = |kind: &str, number: usize, bytes: &[u8]| -> Result<(), String> {
        let folder = crate::plugin_dir::maps(sd, kind);
        std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let file = folder.join(format!("{number}.bin"));
        gen6_core::write_whole(&file, bytes).map_err(|e| format!("{}: {e}", file.display()))?;
        crate::edit::write_index(&folder, number, bytes.len())
    };
    let compress = template.first() == Some(&0x11);
    for (block, &source) in blocks.iter_mut().zip(&sources) {
        let &(column, row, _) = places.iter().find(|place| place.2 == source).ok_or("A block is missing.")?;
        set_place(block, column, row)?;
    }
    for (block, &number) in blocks.into_iter().zip(&numbers) {
        let bytes = if compress { gen6_core::lz::compress_lz11(&block) } else { block };
        write("land", number, &bytes)?;
    }
    if let Some(bytes) = &tileset_bytes {
        write("area", world_tileset, bytes)?;
    }
    for (number, bytes) in &new_props {
        write("prop", *number as usize, bytes)?;
    }
    for &(x, y, block) in &places {
        let of = sources.iter().position(|&s| s == block).ok_or("A block is missing.")?;
        layout.ids[y * layout.width + x] = numbers[of] as u16;
        for dz in 0..4 {
            for dx in 0..4 {
                layout.zones[(y * 4 + dz) * layout.width * 4 + x * 4 + dx] = zone as u16;
            }
        }
    }
    events::write_matrix_override(arc, sd, place.matrix, &layout)?;
    events::write_zone_pack(arc, sd, zone, place.world_map, place.world_map, &MapEvents::default())?;
    // A game does not have the musics of the other pair: the one of the source map comes with it.
    let music = bring_music(source, &maps, map, arc, sd, zone)?;
    set_wild(sd, zone, &wild)?;
    if !place.name.is_empty() {
        events::set_place_name(arc, sd, zone, place.name)?;
    }
    // The sceneries of the battles: the one of the map first, then the ones of the tiles of its blocks.
    let mut sceneries = Vec::new();
    sceneries.extend(bring_background(&maps, map, sd, zone, target_x_y)?);
    let mut tiles = BTreeSet::new();
    for &block in &sources {
        let file = SourceGame::file(&lands, usize::from(block))?;
        let grid = parts(&file)?.first().and_then(|grid| grid.get(4..)).unwrap_or_default().to_vec();
        for tile in grid.chunks_exact(4) {
            tiles.extend(crate::tile::scenery_of_tile(u32::from_le_bytes([tile[0], tile[1], tile[2], tile[3]]), source.is_x_y));
        }
    }
    sceneries.extend(tiles.into_iter().map(|(scenery, kind)| (scenery, crate::tile::tile_scenery(scenery, kind, target_x_y))).filter(|pair| pair.1 != 0));
    // The pictures of the backgrounds need the modules of the two games: without them, the map keeps the ones of the game.
    let pictures = crate::battle_background::bring(Path::new(arc), &source.folder, target_x_y, sd, zone, &sceneries);
    events::write_zone_table(arc, sd, zone)?;

    let wild_text = if wild.is_empty() { "" } else { " It has the wild Pokémon of the source." };
    let size = tileset_bytes.as_ref().map_or(0, Vec::len);
    let mut warning = String::new();
    if smaller > 0 {
        warning.push_str(&format!(" {smaller} pictures are two times smaller, because the world has a limited room for them."));
    }
    if !target_x_y && size > 860_000 {
        warning.push_str(" The tileset may be too big for the game.");
    }
    if models_size > props::MODELS_MAX {
        warning.push_str(&format!(" The props of this world take {} KB: the game may not have enough memory.", models_size / 1024));
    }
    if let Err(error) = &pictures {
        warning.push_str(&format!(" The pictures of its battles did not come: {error}"));
    }
    let music_text = music.map_or_else(String::new, |name| format!(" It has the music {name}."));
    let message = format!(
        "The map {zone} is made with {} blocks, {props_made} props, {added} pictures and {camera} camera zones.{wild_text}{music_text} It has no character and no warp.{warning} Start the game again.",
        numbers.len()
    );
    Ok(Imported { map: zone, blocks: numbers, layout, message })
}

/// The place of the music in the settings of a map (the first part of its file).
const MUSIC_AT: std::ops::Range<usize> = 8..12;

/// Copies the music of the map `map` of the source to the SD card and gives it to the new map `zone`. The result is its name.
fn bring_music(source: &SourceGame, maps: &gen6_core::Garc, map: usize, arc: &str, sd: &str, zone: usize) -> Result<Option<String>, String> {
    let settings = parts(&SourceGame::file(maps, map)?)?.first().and_then(|part| part.get(MUSIC_AT).map(<[u8]>::to_vec));
    let Some(music) = settings.and_then(|bytes| bytes.try_into().ok()).map(u32::from_le_bytes) else { return Ok(None) };
    let card = gen6_core::SdCard::open(sd)?;
    let Some((value, name)) = gen6_music::custom::copy_from_game(&card, &source.folder.join("sound"), &Path::new(arc).join("sound"), music)? else { return Ok(None) };
    let path = crate::plugin_dir::maps(sd, "zone").join(format!("{zone}.bin"));
    let file = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let pack = plain(&file)?;
    let mut first = parts(&pack)?.first().ok_or("The new map has no settings.")?.to_vec();
    first.get_mut(MUSIC_AT).ok_or("The new map has no settings.")?.copy_from_slice(&value.to_le_bytes());
    let pack = gen6_core::bundle::replace_part_with(&pack, 0, &first, 4)?;
    let bytes = if file.first() == Some(&0x11) { gen6_core::lz::compress_lz11(&pack) } else { pack };
    gen6_core::write_whole(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    crate::edit::write_index(&crate::plugin_dir::maps(sd, "zone"), zone, bytes.len())?;
    Ok(Some(name))
}

/// The background of the battles in the settings of a map: 7 bits of the word at this place.
const BACKGROUND_AT: std::ops::Range<usize> = 30..32;
const BACKGROUND_SHIFT: u32 = 7;
const BACKGROUND_MASK: u16 = 127;

/// Gives the new map `zone` the battle background of the map `map` of the source. The result is the scenery of the source and
/// the one of the new map.
fn bring_background(maps: &gen6_core::Garc, map: usize, sd: &str, zone: usize, target_x_y: bool) -> Result<Option<(u32, u32)>, String> {
    let settings = SourceGame::file(maps, map)?;
    let Some(value) = parts(&settings)?.first().and_then(|part| part.get(BACKGROUND_AT)).map(|b| u16::from_le_bytes([b[0], b[1]])) else { return Ok(None) };
    // A background that the open game does not have is grass: its pictures still come from the source.
    let of_source = u32::from((value >> BACKGROUND_SHIFT) & BACKGROUND_MASK);
    let found = if target_x_y { crate::tile::scenery_of_x_y(of_source) } else { crate::tile::scenery_of_oras(of_source) };
    let background = found.unwrap_or(1) as u16;
    let path = crate::plugin_dir::maps(sd, "zone").join(format!("{zone}.bin"));
    let file = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let pack = plain(&file)?;
    let mut first = parts(&pack)?.first().ok_or("The new map has no settings.")?.to_vec();
    let place = first.get_mut(BACKGROUND_AT).ok_or("The new map has no settings.")?;
    let now = u16::from_le_bytes([place[0], place[1]]);
    place.copy_from_slice(&((now & !(BACKGROUND_MASK << BACKGROUND_SHIFT)) | (background << BACKGROUND_SHIFT)).to_le_bytes());
    let pack = gen6_core::bundle::replace_part_with(&pack, 0, &first, 4)?;
    let bytes = if file.first() == Some(&0x11) { gen6_core::lz::compress_lz11(&pack) } else { pack };
    gen6_core::write_whole(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    crate::edit::write_index(&crate::plugin_dir::maps(sd, "zone"), zone, bytes.len())?;
    Ok(Some((of_source, u32::from(background))))
}

#[cfg(test)]
mod test {
    use super::*;

    /// With the dumps of the two pairs of games (`GEN6_DUMP_XY`, `GEN6_DUMP_ORAS`): maps of each pair go to a world of the
    /// other one on a card of the computer, and each mesh of their blocks finds its picture.
    #[test]
    #[ignore = "it sets the folders of the maps for the whole program: run it alone"]
    fn a_map_of_each_pair_is_made_in_the_other_one() {
        let (Ok(xy), Ok(oras)) = (std::env::var("GEN6_DUMP_XY"), std::env::var("GEN6_DUMP_ORAS")) else { return };
        let before = Game::current();
        make_maps(&xy, &oras, Game::AlphaSapphire);
        make_maps(&oras, &xy, Game::X);
        Game::set_current(before);
    }

    /// Imports maps of the game of `from` in the game of `into`.
    fn make_maps(from: &str, into: &str, game: Game) {
        Game::set_current(game);
        let card = std::env::temp_dir().join("gen6_import_test");
        let _ = std::fs::remove_dir_all(&card);
        std::fs::create_dir_all(&card).unwrap();
        let sd = card.to_string_lossy().into_owned();
        events::set_sd_dir(&sd);
        // The folders of the maps are in the folder of the game, where the card has all its files.
        crate::plugin_dir::set_maps(&card.join(game.title_id()).join("overworld"));
        let source = SourceGame::open(Path::new(from)).unwrap();
        assert!(source.is_x_y != game.is_x_y());
        let maps = source.maps().unwrap();
        println!("{} maps to take in {}", maps.len(), game.name());
        let (mut made, mut tried) = (0, 0);
        let mut missing = BTreeSet::new();
        // Every twelfth map, each in its own card.
        for chosen in maps.iter().step_by(12) {
            let _ = std::fs::remove_dir_all(&card);
            // The first place of a world where the map fits.
            let spot = events::list_worlds(into).unwrap().into_iter().find_map(|world| {
                let layout = events::read_matrix(into, &sd, world.matrix).ok()?;
                if layout.zones.is_empty() {
                    return None;
                }
                let [_, _, _, matrices] = source.archives();
                let [maps, ..] = source.archives();
                let (_, matrix) = SourceGame::settings(&source.files(maps).ok()?, chosen.map)?;
                let from = events::parse_matrix(source.files(matrices).ok()?.first_file(matrix)?).ok()?;
                let cells = SourceGame::cells(&from, chosen.map);
                let cell = (0..layout.ids.len()).map(|at| (at % layout.width, at / layout.width)).find(|&cell| crate::viewer::place_blocks(&cells, cell, layout.width, layout.height, &layout.ids).is_ok())?;
                Some((world, layout, cell))
            });
            let Some((world, layout, cell)) = spot else { continue };
            tried += 1;
            let place = Place { arc_dir: into, sd_dir: &sd, matrix: world.matrix, layout: &layout, cell, world_map: world.maps[0], name: "Imported" };
            let imported = run(&source, chosen.map, &place).unwrap_or_else(|e| panic!("map {} {}: {e}", chosen.map, chosen.name));
            // The ground of the new map is at the height of the world, and its collision model is still read.
            let heights: Vec<f32> = imported.blocks.iter().flat_map(|&block| {
                let file = std::fs::read(crate::plugin_dir::maps(&sd, "land").join(format!("{block}.bin"))).unwrap();
                crate::edit::EditableBlock::floors(&plain(&file).unwrap()).unwrap()
            }).collect();
            println!("ground at {:?}", middle(&mut heights.clone()));
            let tileset = events::map_tileset(into, imported.map).unwrap();
            let textures = crate::data::tileset_textures(into, tileset).unwrap();
            for &block in &imported.blocks {
                let scene = crate::data::load_scene(into, block, Some(tileset)).unwrap();
                // A mesh with no picture has no name to find.
                for mesh in scene.meshes.iter().filter(|mesh| !mesh.texture.is_empty()) {
                    let picture = mesh.texture.as_str();
                    assert!(textures.contains_key(picture), "map {} {}: the picture {picture} of the block {block} is missing", chosen.map, chosen.name);
                }
            }
            // Each prop has its record, its model and the pictures of its meshes.
            let pack = crate::data::tileset_pack_with_sd(into, &sd, tileset).unwrap().0;
            let records = props::records(parts(&pack).unwrap()[0]);
            let mut bank = crate::models::ModelBank::new(into);
            for &block in &imported.blocks {
                let file = std::fs::read(crate::plugin_dir::maps(&sd, "land").join(format!("{block}.bin"))).unwrap();
                for prop in crate::edit::props_of(parts(&plain(&file).unwrap()).unwrap()[PROPS_PART]) {
                    assert!(records.contains_key(&prop.kind), "map {} {}: the prop {} has no record", chosen.map, chosen.name, prop.kind);
                    let model = bank.load_prop(prop.kind, tileset).unwrap_or_else(|| panic!("map {} {}: the prop {} is not read", chosen.map, chosen.name, prop.kind));
                    for mesh in model.meshes.iter().filter(|mesh| !mesh.picture.is_empty()) {
                        // No tileset of the two games has the pictures of the screens of the Pokemon Center.
                        if !model.textures.contains_key(&mesh.picture) && !mesh.picture.contains("pokecen_dummy") {
                            missing.insert(format!("{} {}: prop {} picture {}", chosen.map, chosen.name, prop.kind, mesh.picture));
                        }
                    }
                }
            }
            println!("{} {}: {}", chosen.map, chosen.name, imported.message);
            made += 1;
        }
        assert!(made > 10, "{made} maps made of {tried}");
        assert!(missing.is_empty(), "{} pictures of props are missing: {:?}", missing.len(), missing.iter().take(20).collect::<Vec<_>>());
    }
}
