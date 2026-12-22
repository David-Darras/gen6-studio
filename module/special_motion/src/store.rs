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

//! The special motions of the characters of the overworld: the archive 169.
//!
//! A scene of the game asks for one file of this archive (the file number is the number of the scene), and each character of the scene that
//! has motions in the file plays them. A file is a pack of parts (aligned on 128 bytes, compressed with LZ11):
//!
//! | Part | Content |
//! | --- | --- |
//! | 0 | The header: the number of characters (u16), the number of motions of the file (u16), the model number of each character (8 words), then, for each character, the numbers of its motions (16 words each, -1 when there is none). |
//! | 1 and after | For each character of the header, its motions: a pack in the format of the motions of the Pokémon (the rest pose of the skeleton, then the motions). |
//!
//! The model number of a character is the number of its pack in the archive of the character models (the archive 21): the motions move the
//! bones of that model by name.
//!
//! The page changes one motion pack at a time. A changed file goes on the SD card in `overworld/special_motion/<file>.bin`, compressed like the
//! files of the archive: the plugin gives it to the game in place of the file.

use gen6_character::store::{Loaded as CharacterModel, Store as Characters};
use gen6_core::motion::{Motion, MotionPack, Pose};
use gen6_core::posing::{bone_values, BoneValues};
use gen6_core::{bundle, lz, Dump, Garc, SdCard};
use gen6_modelport::animate::{animations, write_motion};
use gen6_modelport::gltf;
use gen6_species::model_export::{glb, motion_frames, Clip};
use std::collections::HashMap;

/// The archive of the special motions.
pub const ARCHIVE: usize = 169;
/// The number of files.
pub const COUNT: usize = 35;
/// The number of files of X and Y. They are other files: the names of [`MOTION_NAMES`] are not theirs.
pub const COUNT_X_Y: usize = 23;

/// The number of files of the open game.
pub fn count() -> usize {
    if gen6_core::game::Game::current().is_x_y() {
        COUNT_X_Y
    } else {
        COUNT
    }
}

/// The folder of the files on the SD card.
pub const FOLDER: &str = "overworld/special_motion";
/// The alignment of the parts of a file.
const ALIGNMENT: usize = 128;
/// The most characters in a file.
const MAX_CHARACTERS: usize = 8;
/// The size of the header: two words, the models and the table of the motions.
const HEADER_SIZE: usize = 4 + 4 * MAX_CHARACTERS + 4 * MAX_CHARACTERS * 16;

/// The path of a file on the SD card.
pub fn path(file: usize) -> String {
    format!("{FOLDER}/{file}.bin")
}

/// The names of the motions of each file, in the order of the motions.
pub const MOTION_NAMES: [&[&str]; COUNT] = [
    &["Laugh", "Rage", "Cool"],
    &["Cool"],
    &["Laugh"],
    &["Laugh"],
    &["Door push"],
    &["Float start", "Float wait", "Float end"],
    &["Cool", "Laugh", "Rage"],
    &["Fall"],
    &["Laugh", "Rage"],
    &["Laugh", "Cool"],
    &["Laugh", "Rage"],
    &["Laugh", "Cool"],
    &["Cool"],
    &["Cool"],
    &["Damage"],
    &["Laugh 2"],
    &["Damage"],
    &["Damage", "Laugh 2"],
    &["Laugh 2"],
    &["Damage"],
    &["Laugh 2"],
    &["Damage"],
    &["Laugh 2", "Damage"],
    &["Laugh 2"],
    &["Laugh"],
    &["Laugh"],
    &["Cool", "Laugh"],
    &["Ladder down 3"],
    &["Ladder down 6"],
    &["Ladder up 3"],
    &["Ladder up 6"],
    &["Hurry"],
    &["Laugh", "Rage"],
    &["Bird in", "Bird out"],
    &["Seat start", "Seat wait", "Seat end"],
];

/// The name of a motion of a file.
pub fn motion_name(file: usize, motion: usize) -> String {
    let names = if gen6_core::game::Game::current().is_x_y() { None } else { MOTION_NAMES.get(file) };
    names.and_then(|names| names.get(motion)).map_or_else(|| format!("Motion {motion}"), |name| (*name).to_string())
}

/// The file that the game keeps in the archive, not compressed.
fn plain(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    if lz::is_compressed(&bytes) {
        lz::decompress(&bytes)
    } else {
        Ok(bytes)
    }
}

/// A character of a file: the model that it moves and its motions.
#[derive(Clone, Debug)]
pub struct Character {
    /// The number of the model (its pack in the archive of the character models).
    pub model: usize,
    /// The bytes of the motion pack (the part of the file).
    pub pack: Vec<u8>,
}

/// A file read: its characters.
#[derive(Clone, Debug)]
pub struct File {
    pub characters: Vec<Character>,
}

/// Reads a file (not compressed).
pub fn read_file(bytes: &[u8]) -> Result<File, String> {
    let (_, parts) = bundle::split(bytes)?;
    let header = parts.first().ok_or("The file has no header.")?;
    if header.len() < HEADER_SIZE {
        return Err("The header of the file is cut.".to_string());
    }
    let count = usize::from(u16::from_le_bytes([header[0], header[1]]));
    if count > MAX_CHARACTERS || parts.len() < 1 + count {
        return Err("The file does not have the characters of its header.".to_string());
    }
    let characters = (0..count)
        .map(|k| {
            let at = 4 + 4 * k;
            Character { model: u32::from_le_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]]) as usize, pack: parts[1 + k].to_vec() }
        })
        .collect();
    Ok(File { characters })
}

/// The values of the bones of a model at each frame of a motion of a pack.
fn frames_of(model: &gen6_core::model::Model, pack: &MotionPack, motion: &Motion) -> Vec<Vec<Option<BoneValues>>> {
    motion_frames(model, pack, motion)
}

/// The name of the animation that a motion has in an exported file: `motion 2 Laugh`.
pub fn clip_name(file: usize, motion: usize) -> String {
    format!("motion {motion} {}", motion_name(file, motion))
}

/// The number of the motion that an animation of a file stands for, from its name (`motion 2 Laugh`).
pub fn motion_of_clip(name: &str) -> Option<usize> {
    let tail = name.rsplit('|').next().unwrap_or(name);
    tail.strip_prefix("motion ")?.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

/// The values of the bones of a model are the same, near enough that only the noise of a program that writes the file again tells them apart.
fn same_values(a: &[Option<BoneValues>], b: &[Option<BoneValues>]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| match (x, y) {
            (Some(x), Some(y)) => {
                x.translation.iter().zip(&y.translation).all(|(p, q)| (p - q).abs() <= 0.05)
                    && x.rotation.iter().flatten().zip(y.rotation.iter().flatten()).all(|(p, q)| (p - q).abs() <= 0.004)
                    && x.scale.iter().zip(&y.scale).all(|(p, q)| (p - q).abs() <= 0.002)
            }
            (None, None) => true,
            _ => false,
        })
}

/// A motion pack with new bytes for some of its motions. The rest pose and the other motions keep their bytes. A pack without a change is
/// given back as it is.
pub fn replace_motions(pack: &[u8], new: &HashMap<usize, Vec<u8>>) -> Result<Vec<u8>, String> {
    if new.is_empty() {
        return Ok(pack.to_vec());
    }
    let word = |at: usize| -> Result<usize, String> { pack.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize).ok_or_else(|| "The motion pack is cut.".to_string()) };
    let count = word(0)?;
    if !(2..=512).contains(&count) {
        return Err("This is not a motion pack.".to_string());
    }
    let (base, places): (usize, Vec<usize>) = (word(4)?, (0..count - 1).map(|k| word(8 + 4 * k)).collect::<Result<_, _>>()?);
    let size = word(8 + 4 * (count - 1))?;
    if size > pack.len() || new.keys().any(|&k| places.get(k).is_none_or(|&p| p == 0)) {
        return Err("A motion to replace is not in the pack.".to_string());
    }
    let mut starts: Vec<usize> = std::iter::once(base).chain(places.iter().copied().filter(|&p| p != 0)).collect();
    starts.sort_unstable();
    starts.dedup();
    let first = *starts.first().ok_or("The pack has no data.")?;
    if starts.last().is_some_and(|&last| last > size) || first > size {
        return Err("The motion pack does not end where its size says.".to_string());
    }
    let mut out = pack[..first].to_vec();
    // The data in the order of the file: each piece lasts to the start of the next one. A piece that only replaced motions use is left out.
    let mut moved: HashMap<usize, usize> = HashMap::new();
    for (k, &start) in starts.iter().enumerate() {
        let end = starts.get(k + 1).copied().unwrap_or(size);
        let used = start == base || places.iter().enumerate().any(|(slot, &p)| p == start && !new.contains_key(&slot));
        if used {
            moved.insert(start, out.len());
            out.extend_from_slice(&pack[start..end]);
        }
    }
    let mut at_new: HashMap<usize, usize> = HashMap::new();
    let mut keys: Vec<usize> = new.keys().copied().collect();
    keys.sort_unstable();
    for k in keys {
        while out.len() % 4 != 0 {
            out.push(0);
        }
        at_new.insert(k, out.len());
        out.extend_from_slice(&new[&k]);
    }
    while out.len() % 4 != 0 {
        out.push(0);
    }
    let end = out.len();
    let put = |out: &mut Vec<u8>, at: usize, value: usize| out[at..at + 4].copy_from_slice(&(value as u32).to_le_bytes());
    put(&mut out, 4, moved[&base]);
    for (k, &place) in places.iter().enumerate() {
        let now = if let Some(&at) = at_new.get(&k) { at } else if place == 0 { 0 } else { moved[&place] };
        put(&mut out, 8 + 4 * k, now);
    }
    put(&mut out, 8 + 4 * (count - 1), end);
    // The part of a pack is a multiple of the alignment.
    while out.len() % ALIGNMENT != 0 {
        out.push(0);
    }
    Ok(out)
}

/// The special motions of the game.
pub struct Store {
    garc: Garc,
    characters: Characters,
}

impl Store {
    pub fn open(dump: &Dump) -> Result<Store, String> {
        Ok(Store { garc: Garc::open(&dump.archive(ARCHIVE))?, characters: Characters::open(dump)? })
    }

    /// The names of the models, for the lists.
    pub fn model_names(&self) -> Vec<String> {
        self.characters.labels()
    }

    /// The file of the game, not compressed.
    pub fn game_file(&self, file: usize) -> Result<Vec<u8>, String> {
        self.garc.first_file_decompressed(file).ok_or_else(|| "This file is not in the archive of the game.".to_string())
    }

    /// The file that the game uses now: the SD card first.
    pub fn file(&self, sd: Option<&SdCard>, file: usize) -> Result<Vec<u8>, String> {
        match sd.and_then(|sd| sd.read(&path(file))) {
            Some(bytes) => plain(bytes),
            None => self.game_file(file),
        }
    }

    /// The characters of a file as the game uses it now.
    pub fn load(&self, sd: Option<&SdCard>, file: usize) -> Result<File, String> {
        read_file(&self.file(sd, file)?)
    }

    /// The model of a character with its pictures. A model that the character models do not have is an error.
    pub fn model(&self, sd: Option<&SdCard>, number: usize) -> Result<CharacterModel, String> {
        let pack = self.characters.pack(sd, number).ok_or_else(|| format!("The model {number} is not in the archive of the character models."))?;
        Characters::read(&pack)
    }

    /// True when the SD card replaces a file.
    pub fn changed(&self, sd: Option<&SdCard>, file: usize) -> bool {
        sd.is_some_and(|sd| sd.read(&path(file)).is_some())
    }

    /// The files that the SD card replaces.
    pub fn changed_files(sd: Option<&SdCard>) -> Vec<usize> {
        let Some(sd) = sd else { return Vec::new() };
        let mut found: Vec<usize> = sd.files_in(FOLDER).iter().filter_map(|name| name.rsplit('/').next()?.strip_suffix(".bin")?.parse::<usize>().ok()).filter(|&n| n < count()).collect();
        found.sort_unstable();
        found
    }

    /// The clips of a character: one for each motion that its pack has.
    pub fn clips(file: usize, model: &CharacterModel, pack: &MotionPack) -> Vec<Clip> {
        (0..pack.len()).filter(|&k| pack.has(k)).filter_map(|k| Some(Clip { name: clip_name(file, k), frames: frames_of(&model.model, pack, &pack.motion(k).ok()?) })).collect()
    }

    /// The .glb file of a character of a file: its skeleton, its meshes, its pictures and one animation for each of its motions.
    pub fn export(&self, sd: Option<&SdCard>, file: usize, character: usize) -> Result<Vec<u8>, String> {
        let content = self.load(sd, file)?;
        let one = content.characters.get(character).ok_or("This file has no such character.")?;
        let model = self.model(sd, one.model)?;
        let pack = MotionPack::parse(&one.pack)?;
        glb(&model.model, &model.textures, &Store::clips(file, &model, &pack))
    }

    /// Replaces the motions of a character by the animations of a glTF or GLB file. An animation is for the motion whose number is in its
    /// name (`motion 2 Laugh`). A motion whose animation did not change is left as it is. Gives the numbers of the motions that changed.
    pub fn import(&self, sd: &SdCard, file: usize, character: usize, source_file: &std::path::Path, scale: f64) -> Result<Vec<usize>, String> {
        let current = self.file(Some(sd), file)?;
        let content = read_file(&current)?;
        let one = content.characters.get(character).ok_or("This file has no such character.")?;
        let model = self.model(Some(sd), one.model)?;
        let source = gltf::read(source_file)?;
        let (pack, changed) = Store::import_motions(file, &model, &one.pack, &source, scale)?;
        if changed.is_empty() {
            return Ok(changed);
        }
        let size_before = one.pack.len();
        if pack.len() > size_before * 2 + 4096 {
            return Err(format!("The new motions are too big for the game ({} KB, the old ones have {} KB). Use animations with fewer changes.", pack.len() / 1024, size_before / 1024));
        }
        let bytes = bundle::replace_part_with(&current, 1 + character, &pack, ALIGNMENT)?;
        Store::write(sd, file, &bytes)?;
        Ok(changed)
    }

    /// The bytes of the motions that the animations of a file give, by the number of the motion.
    fn motion_bytes(model: &CharacterModel, pack: &MotionPack, source: &gltf::Source, scale: f64) -> Result<HashMap<usize, Vec<u8>>, String> {
        // The joints of the pack, in the order of the file. The first one is the bone above the first named joint.
        let origin = pack.joints.get(1).and_then(|j| model.model.bones.iter().find(|b| b.name == j.name)).and_then(|b| b.parent).and_then(|p| model.model.bones.get(p)).map(|b| b.name.clone());
        let order: Vec<(String, Option<usize>)> = pack.joints.iter().enumerate().map(|(i, j)| (if i == 0 { "Origin".to_string() } else { j.name.clone() }, j.parent)).collect();
        let mut names: HashMap<usize, String> = HashMap::new();
        for (k, &node) in source.joints.iter().enumerate() {
            let name = &source.nodes[node].name;
            if origin.as_ref() == Some(name) {
                names.insert(k, "Origin".to_string());
            } else if pack.joints.iter().skip(1).any(|j| &j.name == name) {
                names.insert(k, name.clone());
            }
        }
        if names.len() < 2 {
            return Err("This file has no skeleton of this character: export the character from this page, change the animations, and import the file.".to_string());
        }
        let metres = gen6_modelport::files::metres_per_unit(source);
        let all = animations(source, &names, scale * metres * gen6_modelport::convert::UNITS_PER_METER);
        let mut found = HashMap::new();
        for animation in &all {
            if let Some(motion) = motion_of_clip(&animation.name).filter(|&k| pack.has(k)) {
                found.insert(motion, write_motion(&order, animation.frames, &animation.bones));
            }
        }
        Ok(found)
    }

    /// The new motion pack of a character, from the animations of a glTF file, and the numbers of the motions that changed.
    ///
    /// A motion changed when its animation is not the one that the export of the same motion gives: the export goes through the same steps
    /// (the animation is sampled and written with fewer keys), so a motion that was not touched keeps the bytes of the game.
    pub fn import_motions(file: usize, model: &CharacterModel, pack_bytes: &[u8], source: &gltf::Source, scale: f64) -> Result<(Vec<u8>, Vec<usize>), String> {
        let pack = MotionPack::parse(pack_bytes)?;
        if !pack.channel_kinds.is_empty() {
            return Err("These motions have picture channels (eyes, mouth): the import does not know them.".to_string());
        }
        let wanted = Store::motion_bytes(model, &pack, source, scale)?;
        let own = glb(&model.model, &model.textures, &Store::clips(file, model, &pack))?;
        let baseline = Store::motion_bytes(model, &pack, &gltf::read_bytes(&own, None)?, 1.0)?;
        let mut new: HashMap<usize, Vec<u8>> = HashMap::new();
        for (&motion, bytes) in &wanted {
            let same = baseline.get(&motion).is_some_and(|base| {
                let (a, b) = match (replace_motions(pack_bytes, &HashMap::from([(motion, base.clone())])), replace_motions(pack_bytes, &HashMap::from([(motion, bytes.clone())]))) {
                    (Ok(a), Ok(b)) => (a, b),
                    _ => return false,
                };
                let (Ok(a), Ok(b)) = (MotionPack::parse(&a), MotionPack::parse(&b)) else { return false };
                let (Ok(old), Ok(now)) = (a.motion(motion), b.motion(motion)) else { return false };
                old.frames == now.frames && {
                    let (x, y) = (frames_of(&model.model, &a, &old), frames_of(&model.model, &b, &now));
                    x.len() == y.len() && x.iter().zip(&y).all(|(p, q)| same_values(p, q))
                }
            });
            if !same {
                new.insert(motion, bytes.clone());
            }
        }
        let mut changed: Vec<usize> = new.keys().copied().collect();
        changed.sort_unstable();
        Ok((replace_motions(pack_bytes, &new)?, changed))
    }

    /// Gives back the file of the game.
    pub fn reset(&self, sd: &SdCard, file: usize) -> Result<(), String> {
        sd.remove(&path(file))?;
        sd.mark_changed(&path(file))
    }

    /// Writes a file on the SD card, compressed as the game reads it.
    fn write(sd: &SdCard, file: usize, bytes: &[u8]) -> Result<(), String> {
        sd.write(&path(file), &lz::compress_lz11(bytes))?;
        sd.mark_changed(&path(file))
    }

    /// The file of the SD card as it is, or `None` when the card does not replace the file.
    pub fn card_file(sd: &SdCard, file: usize) -> Option<Vec<u8>> {
        sd.read(&path(file))
    }

    /// Puts back what [`Store::card_file`] gave.
    pub fn put_card_file(sd: &SdCard, file: usize, bytes: Option<&[u8]>) -> Result<(), String> {
        match bytes {
            Some(bytes) => sd.write(&path(file), bytes).map(|_| ())?,
            None => sd.remove(&path(file)).map(|_| ())?,
        }
        sd.mark_changed(&path(file))
    }

    /// The name of the file of a character in an export of all the files: the file, the model number, the name.
    pub fn file_name(file: usize, model: usize, label: &str) -> String {
        let name: String = label.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
        format!("{file:02}_{model:03}_{name}.glb")
    }

    /// The file and the model of the name of a file of an export of all the files.
    pub fn file_of(path: &std::path::Path) -> Option<(usize, usize)> {
        if !path.extension()?.to_str()?.eq_ignore_ascii_case("glb") {
            return None;
        }
        let mut words = path.file_stem()?.to_str()?.split('_');
        let (file, model): (usize, usize) = (words.next()?.parse().ok()?, words.next()?.parse().ok()?);
        (file < count()).then_some((file, model))
    }

    /// Writes every character of every file in a folder of the computer. A character that cannot be exported is left out.
    pub fn export_all(&self, sd: Option<&SdCard>, folder: &std::path::Path, progress: &gen6_ui::task::Progress) -> gen6_ui::task::Outcome {
        let labels = self.model_names();
        progress.set_total(count());
        let mut written = 0;
        for file in 0..count() {
            if let Ok(content) = self.load(sd, file) {
                for (character, one) in content.characters.iter().enumerate() {
                    let label = labels.get(one.model).cloned().unwrap_or_default();
                    if let Ok(bytes) = self.export(sd, file, character) {
                        let target = folder.join(Store::file_name(file, one.model, &label));
                        std::fs::write(&target, bytes).map_err(|e| format!("{}: {e}", target.display()))?;
                        written += 1;
                    }
                }
            }
            if !progress.step() {
                break;
            }
        }
        Ok(format!("{written} characters written in {}.", folder.display()))
    }

    /// Takes the animations of the files of a folder that an export of all the files named. A file that did not change since its export is
    /// left alone.
    pub fn import_all(&self, sd: &SdCard, folder: &std::path::Path, scale: f64, progress: &gen6_ui::task::Progress) -> gen6_ui::task::Outcome {
        let mut files: Vec<(usize, usize, std::path::PathBuf)> = std::fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))?.flatten().filter_map(|entry| Store::file_of(&entry.path()).map(|(file, model)| (file, model, entry.path()))).collect();
        files.sort();
        if files.is_empty() {
            return Err("No file of this folder has a name like 06_196_name.glb.".into());
        }
        progress.set_total(files.len());
        let (mut changed, mut problems) = (0, Vec::new());
        for (file, model, path) in &files {
            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let done = self.load(Some(sd), *file).and_then(|content| {
                let character = content.characters.iter().position(|c| c.model == *model).ok_or("This file does not have this character.")?;
                self.import(sd, *file, character, path, scale)
            });
            match done {
                Ok(motions) if !motions.is_empty() => changed += 1,
                Ok(_) => {}
                Err(message) => problems.push(format!("{name}: {message}")),
            }
            if !progress.step() {
                break;
            }
        }
        match problems.first() {
            None => Ok(format!("{changed} characters changed.")),
            Some(first) => Err(format!("{changed} characters changed. {} file(s) were not taken, the first one: {first}", problems.len())),
        }
    }
}

/// The pose of a motion at a frame, for the viewer.
pub fn pose_at(pack: &MotionPack, motion: &Motion, frame: f32) -> Pose {
    motion.pose(pack.joints.len(), frame)
}

/// The values of the bones of a model at a frame of a motion, for the viewer.
pub fn values_at(model: &gen6_core::model::Model, pack: &MotionPack, motion: &Motion, frame: f32) -> Vec<Option<BoneValues>> {
    bone_values(model, pack, &pose_at(pack, motion, frame))
}

#[cfg(test)]
mod test {
    use super::*;

    /// A file of the open game whose first character has the motions 0 and 1.
    fn several_motions() -> usize {
        if gen6_core::game::Game::current().is_x_y() {
            3
        } else {
            6
        }
    }

    fn store() -> Option<Store> {
        let root = std::env::var("GEN6_DUMP").ok()?;
        Store::open(&Dump::open(&root).unwrap()).ok()
    }

    /// With the dump: all the 35 files read, each character has a model whose bones the motions of its pack move, and the header says what
    /// the packs hold.
    #[test]
    fn every_file_is_read_and_its_motions_move_the_bones_of_its_model() {
        let Some(store) = store() else { return };
        for file in 0..count() {
            let content = store.load(None, file).unwrap();
            assert!(!content.characters.is_empty(), "file {file}");
            for one in &content.characters {
                let model = store.model(None, one.model).unwrap();
                let pack = MotionPack::parse(&one.pack).unwrap();
                assert!(pack.channel_kinds.is_empty(), "file {file}: picture channels");
                assert!(pack.joints.len() > 10, "file {file}: the rest pose");
                let bones: Vec<&str> = model.model.bones.iter().map(|b| b.name.as_str()).collect();
                for joint in pack.joints.iter().skip(1) {
                    // In X and Y, the last file of the game moves a finger that one of its models does not have.
                    let of_the_game = gen6_core::game::Game::current().is_x_y() && file == 22;
                    assert!(of_the_game || bones.contains(&joint.name.as_str()), "file {file}, model {}: the bone {} is not in the model", one.model, joint.name);
                }
                assert!((0..pack.len()).any(|k| pack.has(k)), "file {file}: a motion");
                for k in (0..pack.len()).filter(|&k| pack.has(k)) {
                    let motion = pack.motion(k).unwrap();
                    assert!(motion.frames > 0, "file {file}, motion {k}");
                    let _ = values_at(&model.model, &pack, &motion, 0.0);
                }
            }
        }
    }

    /// A pack with no change is the same bytes, and a pack where one motion has other bytes keeps the other motions as they were.
    #[test]
    fn a_motion_is_replaced_and_the_others_stay() {
        let Some(store) = store() else { return };
        let content = store.load(None, several_motions()).unwrap();
        let pack = &content.characters[0].pack;
        assert_eq!(replace_motions(pack, &HashMap::new()).unwrap(), *pack);
        let parsed = MotionPack::parse(pack).unwrap();
        let other = parsed.motion(1).unwrap();
        // The motion 0 takes the bytes of nothing new: use a small still motion built from the pack itself.
        let order: Vec<(String, Option<usize>)> = parsed.joints.iter().enumerate().map(|(i, j)| (if i == 0 { "Origin".to_string() } else { j.name.clone() }, j.parent)).collect();
        let bytes = write_motion(&order, 12, &HashMap::new());
        let replaced = replace_motions(pack, &HashMap::from([(0usize, bytes)])).unwrap();
        assert_eq!(replaced.len() % ALIGNMENT, 0);
        let again = MotionPack::parse(&replaced).unwrap();
        assert_eq!(again.motion(0).unwrap().frames, 12);
        assert_eq!(again.motion(1).unwrap(), other);
        assert_eq!(again.joints, parsed.joints);
    }

    /// Export, then import of the same file: nothing changes, and the file of the SD card is the same file as the game's.
    #[test]
    fn an_export_is_imported_without_change() {
        let Some(store) = store() else { return };
        let folder = std::env::temp_dir().join(format!("gen6_special_motion_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open_with(&folder.to_string_lossy(), Some(folder.join("work"))).unwrap();
        // Every character of every file.
        for file in 0..count() {
            for character in 0..store.load(None, file).unwrap().characters.len() {
                let target = folder.join("export.glb");
                std::fs::write(&target, store.export(None, file, character).unwrap()).unwrap();
                let changed = store.import(&sd, file, character, &target, 1.0).unwrap();
                assert!(changed.is_empty(), "file {file}, character {character}: the motions {changed:?} changed");
                assert!(!store.changed(Some(&sd), file), "nothing is written for an export that did not change");
            }
        }
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// With the dump: one animation of an export is changed (a joint turns), the import changes only its motion, writes a file that the
    /// game reads, and a reset gives the file of the game back.
    #[test]
    fn a_changed_animation_changes_only_its_motion() {
        let Some(store) = store() else { return };
        let (file, character) = (several_motions(), 0usize);
        let content = store.load(None, file).unwrap();
        let model = store.model(None, content.characters[character].model).unwrap();
        let exported = store.export(None, file, character).unwrap();
        let mut source = gltf::read_bytes(&exported, None).unwrap();
        // The animation of the motion 1: the rotation of the bone above the others turns by 40 degrees around the vertical axis.
        let wanted = clip_name(file, 1);
        let animation = source.animations.iter_mut().find(|a| a.name == wanted).expect("the animation of the motion 1");
        let channel = animation.channels.iter_mut().find(|c| c.path == gltf::Path3::Rotation && source.nodes[c.node].name == "Hips").expect("a rotation of the hips");
        let (s, c) = ((20.0f32).to_radians().sin(), (20.0f32).to_radians().cos());
        for q in channel.values.chunks_exact_mut(4) {
            // q = turn(40 degrees around Y) * q
            let (x, y, z, w) = (q[0], q[1], q[2], q[3]);
            (q[0], q[1], q[2], q[3]) = (c * x + s * z, c * y + s * w, c * z - s * x, c * w - s * y);
        }
        let (bytes, changed) = Store::import_motions(file, &model, &content.characters[character].pack, &source, 1.0).unwrap();
        assert_eq!(changed, vec![1]);
        let (before, after) = (MotionPack::parse(&content.characters[character].pack).unwrap(), MotionPack::parse(&bytes).unwrap());
        assert_eq!(before.joints, after.joints, "the rest pose");
        assert_eq!(before.motion(0).unwrap(), after.motion(0).unwrap());
        assert_eq!(before.motion(2).unwrap(), after.motion(2).unwrap());
        assert!(before.motion(1).unwrap() != after.motion(1).unwrap());
        assert_eq!(bytes.len() % ALIGNMENT, 0);
        // The file goes on the card, the game reads it, and the reset puts the game back.
        let folder = std::env::temp_dir().join(format!("gen6_special_motion_change_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open_with(&folder.to_string_lossy(), Some(folder.join("work"))).unwrap();
        let whole = bundle::replace_part_with(&store.game_file(file).unwrap(), 1 + character, &bytes, ALIGNMENT).unwrap();
        Store::write(&sd, file, &whole).unwrap();
        assert!(store.changed(Some(&sd), file));
        let again = store.load(Some(&sd), file).unwrap();
        assert_eq!(again.characters.len(), content.characters.len());
        for (after, before) in again.characters.iter().zip(&content.characters).skip(1) {
            assert_eq!(after.pack, before.pack, "the other characters stay");
        }
        assert_eq!(Store::changed_files(Some(&sd)), vec![file]);
        store.reset(&sd, file).unwrap();
        assert!(!store.changed(Some(&sd), file));
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// With the dump: when an export goes through the steps of the import (every motion written again), the motions are equivalent to the
    /// ones of the game (the bones stay within 0.2 % of the range of their curve: at most about 2 cm and 4 degrees in the longest ones, the ladders), the frames are the same, and the
    /// pack is not much bigger.
    #[test]
    fn a_motion_written_again_is_equivalent() {
        let Some(store) = store() else { return };
        let (mut worst_move, mut worst_turn, mut worst_scale) = (0.0f32, 0.0f32, 0.0f32);
        for file in 0..count() {
            let content = store.load(None, file).unwrap();
            for (character, one) in content.characters.iter().enumerate() {
                let model = store.model(None, one.model).unwrap();
                let pack = MotionPack::parse(&one.pack).unwrap();
                let source = gltf::read_bytes(&store.export(None, file, character).unwrap(), None).unwrap();
                let wanted = Store::motion_bytes(&model, &pack, &source, 1.0).unwrap();
                let all: HashMap<usize, Vec<u8>> = wanted.clone();
                let written = replace_motions(&one.pack, &all).unwrap();
                assert!(written.len() <= one.pack.len() * 2 + 4096, "file {file}, character {character}: {} bytes against {}", written.len(), one.pack.len());
                let again = MotionPack::parse(&written).unwrap();
                assert_eq!(again.joints, pack.joints);
                for k in (0..pack.len()).filter(|&k| pack.has(k)) {
                    let (old, now) = (pack.motion(k).unwrap(), again.motion(k).unwrap());
                    assert_eq!(old.frames, now.frames, "file {file}, motion {k}: the length");
                    let (a, b) = (frames_of(&model.model, &pack, &old), frames_of(&model.model, &again, &now));
                    for (x, y) in a.iter().zip(&b) {
                        for (p, q) in x.iter().zip(y) {
                            let (Some(p), Some(q)) = (p, q) else { continue };
                            worst_move = worst_move.max(p.translation.iter().zip(&q.translation).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max));
                            worst_turn = worst_turn.max(p.rotation.iter().flatten().zip(q.rotation.iter().flatten()).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max));
                            worst_scale = worst_scale.max(p.scale.iter().zip(&q.scale).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max));
                        }
                    }
                }
            }
        }
        println!("worst: move {worst_move}, turn {worst_turn}, scale {worst_scale}");
        // The files of X and Y turn a little more when they are written again.
        let most_turn = if gen6_core::game::Game::current().is_x_y() { 0.1 } else { 0.08 };
        assert!(worst_move < 2.5 && worst_turn < most_turn && worst_scale < 0.02, "move {worst_move}, turn {worst_turn}, scale {worst_scale}");
    }
}
