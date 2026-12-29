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

//! The objects of a map (the doors, the lifts, the machines): where they are, and the animations that the scripts start.

use crate::edit::{props_of, sd_block, Prop};
use crate::events::{self, BLOCK_TILES, TILE};
use crate::garc::{locate, Archive};
use gen6_core::animation::Look;
use gen6_core::model::Model;
use gen6_core::posing::{posed_by_values, BoneValues};
use gen6_core::{skeletal, Garc};
use std::collections::HashMap;
use std::rc::Rc;

/// The size of the record of an object in the pack of a tileset, and the animations that it can have.
const RECORD: usize = 80;
const ANIMATIONS: usize = 16;
/// The animations that always play, then the ones that the scripts start.
const ALWAYS: std::ops::Range<usize> = 0..3;
const EVENTS: std::ops::Range<usize> = 3..7;
const NONE: u16 = 0xFFFF;
/// How far from the middle of a tile the game looks for the object of this tile, in units.
const REACH: f32 = 36.0;

/// The sounds of the opening and of the closing, by the kind of the object.
const SOUNDS: &[(u8, &str, &str)] = &[
    (1, "SEQ_SE_FLD_023", "SEQ_SE_FLD_024"),
    (2, "SEQ_SE_FLD_023", "SEQ_SE_FLD_024"),
    (3, "SEQ_SE_FLD_183", "SEQ_SE_FLD_184"),
    (4, "SEQ_SE_FLD_124", "SEQ_SE_FLD_124"),
    (5, "SEQ_SE_FLD_077", "SEQ_SE_FLD_078"),
    (6, "SEQ_SE_FLD_076", "SEQ_SE_FLD_076"),
    (7, "SEQ_SE_FLD_107", "SEQ_SE_FLD_108"),
    (8, "SEQ_SE_FLD_001", "SEQ_SE_FLD_002"),
    (9, "SEQ_SE_FLD_179", "SEQ_SE_FLD_180"),
    (10, "SEQ_SE_FLD_181", "SEQ_SE_FLD_182"),
    (11, "SEQ_SE_FLD_201", "SEQ_SE_FLD_201"),
    (12, "SEQ_SE_FLD_216", "SEQ_SE_FLD_217"),
    (13, "SEQ_SE_FLD_018", "SEQ_SE_FLD_018"),
];

/// An object of a map.
#[derive(Clone, Debug, PartialEq)]
pub struct MapObject {
    /// The number of its model.
    pub kind: u32,
    /// Its place, in units of the world.
    pub place: [f32; 3],
    /// The frames of each animation that a script can start, and if it plays again and again.
    pub motions: Vec<Option<(f32, bool)>>,
    /// The sounds of the opening and of the closing.
    pub sounds: Option<(&'static str, &'static str)>,
}

/// What a script did to the object of a tile, at a moment.
#[derive(Clone, Debug, PartialEq)]
pub struct ObjectState {
    pub column: u16,
    pub row: u16,
    pub hidden: bool,
    /// The animations that always play are stopped.
    pub still: bool,
    /// The animations that a script started, each one with its frame.
    pub motions: Vec<(usize, f32)>,
}

/// An animation of an object: its bones, and its materials and its meshes.
struct Motion {
    bones: Vec<skeletal::Animation>,
    look: Look,
    frames: f32,
    repeats: bool,
}

struct Record {
    sound: u8,
    animations: Vec<u16>,
}

/// The files of the objects, each one read when it is needed.
pub(crate) struct ObjectFiles {
    arc_dir: String,
    archives: HashMap<usize, Option<Garc>>,
    records: HashMap<usize, Rc<HashMap<u32, Record>>>,
    /// The parts of the pack of an object, then its model and its animations.
    models: HashMap<u32, Option<Rc<Model>>>,
    motions: HashMap<(u32, u16), Option<Rc<Motion>>>,
    /// The matrix and the tileset of a map, and the objects of a block.
    maps: HashMap<usize, Option<(Rc<events::MatrixLayout>, usize)>>,
    blocks: HashMap<usize, Rc<Vec<Prop>>>,
}

fn opened(raw: &[u8]) -> Option<Vec<u8>> {
    if raw.first() == Some(&0x11) { gen6_core::lz::decompress(raw).ok() } else { Some(raw.to_vec()) }
}

fn half(bytes: &[u8], at: usize) -> u16 {
    bytes.get(at..at + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]))
}

/// The records of the objects of a tileset, by the number of the object.
fn records_of(part: &[u8]) -> HashMap<u32, Record> {
    let count = usize::from(half(part, 0));
    part.get(4..)
        .unwrap_or_default()
        .chunks_exact(RECORD)
        .take(count)
        .map(|record| (u32::from(half(record, 0)), Record { sound: record[4], animations: (0..ANIMATIONS).map(|k| half(record, 12 + 2 * k)).collect() }))
        .collect()
}

/// The name of the picture of a material, as `crate::data::picture_of` gives it for a mesh of the editor.
pub(crate) fn picture_name(material: &gen6_core::model::Material) -> &str {
    if material.texture.is_empty() { material.name.split(['@', '-']).next().unwrap_or(&material.name) } else { &material.texture }
}

/// The place in the picture of a material of the texture position of a vertex.
pub(crate) fn picture_place(material: &gen6_core::model::Material, uv: [f32; 2]) -> [f32; 2] {
    material.units.iter().find(|unit| unit.texture == material.texture).map_or(uv, |unit| unit.place(uv))
}

/// The object of a list that the game takes for a tile: the nearest one to its middle.
pub(crate) fn nearest(places: impl Iterator<Item = (f32, f32)>, column: u16, row: u16) -> Option<usize> {
    let (x, z) = ((f32::from(column) + 0.5) * TILE, (f32::from(row) + 0.5) * TILE);
    let far = places.enumerate().map(|(k, (px, pz))| (k, (px - x).hypot(pz - z)));
    far.filter(|(_, far)| *far < REACH).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(k, _)| k)
}

impl ObjectFiles {
    pub fn new(arc_dir: &str) -> Self {
        ObjectFiles { arc_dir: arc_dir.to_string(), archives: HashMap::new(), records: HashMap::new(), models: HashMap::new(), motions: HashMap::new(), maps: HashMap::new(), blocks: HashMap::new() }
    }

    fn file(&mut self, archive: Archive, number: usize) -> Option<Vec<u8>> {
        // The import of a map adds props and changes tilesets: the files of the card come first.
        let folder = match archive {
            Archive::Props => Some("prop"),
            Archive::Tilesets => Some("area"),
            _ => None,
        };
        if let Some(folder) = folder {
            let file = crate::plugin_dir::maps(events::sd_dir().unwrap_or_default(), folder).join(format!("{number}.bin"));
            if let Some(bytes) = file.is_absolute().then(|| std::fs::read(&file).ok()).flatten().filter(|bytes| !bytes.is_empty()) {
                return opened(&bytes);
            }
        }
        let dir = &self.arc_dir;
        let garc = self.archives.entry(archive.number()).or_insert_with(|| Garc::open(&locate(dir, archive)).ok());
        opened(garc.as_ref()?.first_file(number)?)
    }

    fn records(&mut self, tileset: usize) -> Rc<HashMap<u32, Record>> {
        if !self.records.contains_key(&tileset) {
            let pack = self.file(Archive::Tilesets, tileset);
            let records = pack.as_ref().and_then(|pack| gen6_core::bundle::split(pack).ok()).and_then(|(_, parts)| parts.first().map(|part| records_of(part)));
            self.records.insert(tileset, Rc::new(records.unwrap_or_default()));
        }
        self.records[&tileset].clone()
    }

    fn part(&mut self, kind: u32, part: usize) -> Option<Vec<u8>> {
        let pack = self.file(Archive::Props, kind as usize)?;
        gen6_core::bundle::split(&pack).ok()?.1.get(part).map(|part| part.to_vec())
    }

    fn model(&mut self, kind: u32) -> Option<Rc<Model>> {
        if !self.models.contains_key(&kind) {
            let model = self.part(kind, 0).and_then(|bytes| gen6_core::model::parse_model(&bytes).ok()).map(Rc::new);
            self.models.insert(kind, model);
        }
        self.models[&kind].clone()
    }

    fn motion(&mut self, kind: u32, part: u16) -> Option<Rc<Motion>> {
        if part == NONE {
            return None;
        }
        if !self.motions.contains_key(&(kind, part)) {
            let motion = self.part(kind, usize::from(part)).filter(|bytes| bytes.starts_with(b"BCH\0")).map(|bytes| {
                let bones = skeletal::read(&bytes).unwrap_or_default();
                let mut look = Look::default();
                // A file with only the bones is not an error.
                let _ = look.add(&bytes);
                let frames = bones.iter().map(|bones| bones.frames).fold(look.length, f32::max);
                Rc::new(Motion { frames, repeats: gen6_core::animation::repeats(&bytes), bones, look })
            });
            self.motions.insert((kind, part), motion);
        }
        self.motions[&(kind, part)].clone()
    }

    /// The matrix and the tileset of a map.
    fn map(&mut self, map: usize) -> Option<(Rc<events::MatrixLayout>, usize)> {
        if !self.maps.contains_key(&map) {
            let game = self.archives.entry(Archive::Maps.number()).or_insert_with(|| Garc::open(&locate(&self.arc_dir, Archive::Maps)).ok());
            let found = events::map_world(game.as_ref(), map).and_then(|(tileset, matrix)| Some((Rc::new(events::read_matrix(&self.arc_dir, &events::sd_dir().unwrap_or_default(), matrix).ok()?), tileset)));
            self.maps.insert(map, found);
        }
        self.maps[&map].clone()
    }

    fn block(&mut self, block: usize) -> Rc<Vec<Prop>> {
        if !self.blocks.contains_key(&block) {
            let pack = match sd_block(block) {
                Some(file) => std::fs::read(file).ok().and_then(|raw| opened(&raw)),
                None => self.file(Archive::Blocks, block),
            };
            let props = pack.as_ref().and_then(|pack| gen6_core::bundle::split(pack).ok()).and_then(|(_, parts)| parts.get(3).map(|part| props_of(part)));
            self.blocks.insert(block, Rc::new(props.unwrap_or_default()));
        }
        self.blocks[&block].clone()
    }

    /// The object of a tile of a map, as a script names it.
    pub fn at(&mut self, map: usize, column: u16, row: u16) -> Option<MapObject> {
        let (matrix, tileset) = self.map(map)?;
        // The object can stand in the block beside.
        let around = |tile: u16, count: usize| {
            let (low, high) = (usize::from(tile).saturating_sub(2) / BLOCK_TILES, (usize::from(tile) + 2) / BLOCK_TILES);
            low..=high.min(count.saturating_sub(1))
        };
        let mut props = Vec::new();
        for z in around(row, matrix.height) {
            for x in around(column, matrix.width) {
                let block = usize::from(*matrix.ids.get(z * matrix.width + x)?);
                if events::is_block(block) {
                    props.extend(self.block(block).iter().cloned());
                }
            }
        }
        let prop = props.get(nearest(props.iter().map(|prop| (prop.x, prop.z)), column, row)?)?;
        Some(self.object(prop, tileset))
    }

    /// The object of a map with a number of its own, as a script finds it.
    pub fn numbered(&mut self, map: usize, number: u32) -> Option<[f32; 3]> {
        let (matrix, _) = self.map(map)?;
        matrix.ids.iter().map(|id| usize::from(*id)).filter(|id| events::is_block(*id)).find_map(|block| self.block(block).iter().find(|prop| prop.tail == number).map(|prop| [prop.x, prop.y, prop.z]))
    }

    fn object(&mut self, prop: &Prop, tileset: usize) -> MapObject {
        let records = self.records(tileset);
        let record = records.get(&prop.kind);
        let motions = EVENTS.map(|k| record.and_then(|record| self.motion(prop.kind, record.animations[k])).map(|motion| (motion.frames, motion.repeats))).collect();
        let sounds = record.and_then(|record| SOUNDS.iter().find(|sound| sound.0 == record.sound)).map(|sound| (sound.1, sound.2));
        MapObject { kind: prop.kind, place: [prop.x, prop.y, prop.z], motions, sounds }
    }

    /// True when an object moves without a script.
    pub fn always_moves(&mut self, kind: u32, tileset: usize) -> bool {
        self.records(tileset).get(&kind).is_some_and(|record| ALWAYS.map(|k| record.animations[k]).any(|part| part != NONE))
    }

    /// The model of an object as its animations put it, or `None` when nothing moves it. `now` is the frame of the animations that
    /// always play.
    pub fn posed(&mut self, kind: u32, tileset: usize, state: Option<&ObjectState>, now: f32) -> Option<Model> {
        let records = self.records(tileset);
        let record = records.get(&kind)?;
        let mut playing: Vec<(Rc<Motion>, f32)> = Vec::new();
        if !state.is_some_and(|state| state.still) {
            for motion in ALWAYS.filter_map(|k| self.motion(kind, record.animations[k])) {
                let frame = if motion.frames > 0.0 { now.rem_euclid(motion.frames) } else { 0.0 };
                playing.push((motion, frame));
            }
        }
        for &(index, frame) in state.iter().flat_map(|state| &state.motions) {
            let part = EVENTS.clone().nth(index).map_or(NONE, |k| record.animations[k]);
            playing.extend(self.motion(kind, part).map(|motion| (motion, frame)));
        }
        if playing.is_empty() {
            return None;
        }
        let mut model = (*self.model(kind)?).clone();
        let mut values: Vec<Option<BoneValues>> = vec![None; model.bones.len()];
        for (motion, frame) in &playing {
            for bones in &motion.bones {
                for (value, new) in values.iter_mut().zip(bones.values(&model.bones, *frame)) {
                    *value = new.or(*value);
                }
            }
        }
        if values.iter().any(Option::is_some) {
            model = posed_by_values(&model, &values);
        }
        for (motion, frame) in &playing {
            motion.look.apply(&mut model, *frame);
        }
        Some(model)
    }
}

/// The objects of the maps, for the pages that run the scripts.
pub struct MapObjects(ObjectFiles);

impl MapObjects {
    pub fn open(dump: &gen6_core::Dump, sd: Option<&gen6_core::SdCard>) -> Option<MapObjects> {
        if let Some(sd) = sd {
            crate::plugin_dir::set_maps(&sd.overworld_folder());
            events::set_sd_dir(&crate::old_folder(sd).to_string_lossy());
        }
        Some(MapObjects(ObjectFiles::new(&crate::config::archives(Some(&dump.root().to_string_lossy())).ok()?)))
    }

    /// The object of a tile of a map, as a script names it.
    pub fn at(&mut self, map: usize, column: u16, row: u16) -> Option<MapObject> {
        self.0.at(map, column, row)
    }

    /// The tile of the object of a map with a number of its own.
    pub fn numbered(&mut self, map: usize, number: u32) -> Option<(u16, u16)> {
        self.0.numbered(map, number).map(|place| ((place[0] / TILE) as u16, (place[2] / TILE) as u16))
    }

    /// Who is on a map, without the 3D view.
    pub fn cast(&mut self, map: usize) -> Option<crate::Cast> {
        let dir = self.0.arc_dir.clone();
        let now = events::read_map_override(&events::sd_dir().unwrap_or_default(), map).or_else(|| events::read_map_events(&dir, map).ok())?;
        let mut models = crate::models::ModelBank::new(&dir);
        Some(crate::cast_of(map, &now, &mut models))
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// With the dump: the objects of the maps have their records, their animations are read, and a model that is put together from its
    /// animations at rest is the model of the editor.
    #[test]
    fn the_objects_of_the_maps_are_read() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = gen6_core::Dump::open(&root).unwrap();
        let mut objects = MapObjects::open(&dump, None).unwrap().0;
        let mut bank = crate::models::ModelBank::new(&objects.arc_dir.clone());
        let (mut count, mut events, mut loops, mut sounds, mut without, mut looped) = (0, 0, 0, 0, 0, 0);
        let mut seen = std::collections::HashSet::new();
        for map in 0..200 {
            let Some((matrix, tileset)) = objects.map(map) else { continue };
            for block in matrix.ids.iter().map(|id| usize::from(*id)).filter(|id| events::is_block(*id)).collect::<Vec<_>>() {
                for prop in objects.block(block).iter() {
                    if !seen.insert((prop.kind, tileset)) {
                        continue;
                    }
                    count += 1;
                    without += usize::from(!objects.records(tileset).contains_key(&prop.kind));
                    let object = objects.object(prop, tileset);
                    events += usize::from(object.motions.iter().any(Option::is_some));
                    looped += usize::from(object.motions.iter().flatten().any(|motion| motion.1));
                    sounds += usize::from(object.sounds.is_some());
                    if objects.always_moves(prop.kind, tileset) {
                        loops += 1;
                        assert!(objects.posed(prop.kind, tileset, None, 3.0).is_some(), "object {}", prop.kind);
                    }
                    let (Some(model), Some(loaded)) = (objects.model(prop.kind), bank.load_prop(prop.kind, tileset)) else { continue };
                    let vertices = |low: bool| {
                        let all = model.meshes.iter().filter(|_| low).flat_map(|mesh| &mesh.vertices).map(|v| v.position[1]).fold((f32::MAX, f32::MIN), |a, v| (a.0.min(v), a.1.max(v)));
                        let other = loaded.meshes.iter().flat_map(|mesh| &mesh.positions).map(|p| p[1]).fold((f32::MAX, f32::MIN), |a, v| (a.0.min(v), a.1.max(v)));
                        (all, other)
                    };
                    let (ours, editor) = vertices(true);
                    assert!((ours.0 - editor.0).abs() < 0.5 && (ours.1 - editor.1).abs() < 0.5, "object {}: {ours:?} {editor:?}", prop.kind);
                    for mesh in &model.meshes {
                        let name = picture_name(&model.materials[mesh.material]);
                        assert!(loaded.meshes.iter().any(|m| m.picture == name), "object {}: the picture {name}", prop.kind);
                    }
                }
            }
        }
        println!("{count} objects, {events} with an animation of the scripts ({looped} play again and again), {loops} always move, {sounds} with a sound, {without} without a record");
        assert!(count > 100 && events > 20 && loops > 0 && sounds > 5);
    }
}
