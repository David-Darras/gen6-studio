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

//! The models of the characters of the overworld: the packs of the archive of the character models (the archive 21).
//!
//! Each pack of the archive has the 3D model of a character (part 0: a BCH file with its pictures), usually the motions of the character
//! (part 1: walk, run, jump, wave...) and a small model (part 2). The page changes a model by writing a whole pack on the SD card, in
//! `overworld/model/<pack>.bin`: the plugin gives this file to the game in place of the pack. The files are compressed (LZ11) like the files of the archive: the plugin gives them to the game as they are.

use crate::names::{NAMES, NAMES_X_Y};
use gen6_core::bundle;
use gen6_core::model::{parse_model, parse_textures};
use gen6_core::motion::MotionPack;
use gen6_core::{Dump, Garc, SdCard};
use gen6_modelport::skeleton::Joint;
use gen6_species::model_export::{glb, Clip};
use std::collections::HashMap;

/// The folder of the packs on the SD card.
pub const FOLDER: &str = "overworld/model";

/// The alignment of the parts in a pack of the archive.
const ALIGNMENT: usize = 128;

/// The path of a pack on the SD card.
pub fn path(pack: usize) -> String {
    format!("{FOLDER}/{pack}.bin")
}

/// The archive of the character models.
pub struct Store {
    garc: Garc,
}

impl Store {
    pub fn open(dump: &Dump) -> Result<Store, String> {
        Ok(Store { garc: Garc::open(&dump.archive(21))? })
    }

    /// The number of packs.
    pub fn count(&self) -> usize {
        self.garc.file_count()
    }

    /// The names of the packs for the lists: the name of the model, and a number when two models have the same name.
    pub fn labels(&self) -> Vec<String> {
        let table = if gen6_core::game::Game::current().is_x_y() { NAMES_X_Y } else { &NAMES[..] };
        let names: HashMap<u16, &str> = table.iter().copied().collect();
        let base: Vec<String> = (0..self.count()).map(|n| names.get(&(n as u16)).map_or_else(|| format!("Model {}", n + 1), |s| (*s).to_string())).collect();
        let mut total: HashMap<&str, usize> = HashMap::new();
        for name in &base {
            *total.entry(name.as_str()).or_default() += 1;
        }
        let mut seen: HashMap<&str, usize> = HashMap::new();
        base.iter()
            .map(|name| {
                if total[name.as_str()] > 1 {
                    let nth = seen.entry(name.as_str()).or_default();
                    *nth += 1;
                    format!("{name} ({nth})")
                } else {
                    name.clone()
                }
            })
            .collect()
    }

    /// The pack of the game.
    pub fn game_pack(&self, pack: usize) -> Option<Vec<u8>> {
        self.garc.first_file_decompressed(pack)
    }

    /// The pack that the game uses now: the SD card first.
    pub fn pack(&self, sd: Option<&SdCard>, pack: usize) -> Option<Vec<u8>> {
        sd.and_then(|sd| sd.read(&path(pack))).map(|bytes| if gen6_core::lz::is_compressed(&bytes) { gen6_core::lz::decompress(&bytes).unwrap_or(bytes) } else { bytes }).or_else(|| self.game_pack(pack))
    }

    /// True when the SD card replaces a pack.
    #[cfg(test)]
    pub fn changed(sd: Option<&SdCard>, pack: usize) -> bool {
        sd.is_some_and(|sd| sd.read(&path(pack)).is_some())
    }

    /// The packs that the SD card replaces.
    pub fn changed_packs(sd: Option<&SdCard>) -> Vec<usize> {
        let Some(sd) = sd else { return Vec::new() };
        let mut found: Vec<usize> = sd
            .files_in(FOLDER)
            .iter()
            .filter_map(|file| file.rsplit('/').next().and_then(|name| name.strip_suffix(".bin")).and_then(|n| n.parse::<usize>().ok()))
            .collect();
        found.sort_unstable();
        found
    }

    /// The parts of a pack.
    pub fn parts(pack: &[u8]) -> Result<Vec<Vec<u8>>, String> {
        Ok(bundle::split(pack)?.1.into_iter().map(|p| p.to_vec()).collect())
    }

    /// The model of a pack with its pictures, and its motions when it has some.
    pub fn read(pack: &[u8]) -> Result<Loaded, String> {
        let parts = Store::parts(pack)?;
        let first = parts.first().ok_or("The pack has no model.")?;
        let model = parse_model(first)?;
        let textures = parse_textures(first)?.into_iter().map(|t| (t.name.clone(), t)).collect();
        let motions = parts.get(1).and_then(|part| MotionPack::parse(part).ok());
        Ok(Loaded { model, textures, motions })
    }

    /// The .glb file of a pack: the skeleton, the meshes, the pictures, and one animation for each motion of the character (`motion 12`...).
    pub fn export(&self, sd: Option<&SdCard>, pack: usize) -> Result<Vec<u8>, String> {
        let bytes = self.pack(sd, pack).ok_or("This model is not in the archive.")?;
        let loaded = Store::read(&bytes)?;
        glb(&loaded.model, &loaded.textures, &loaded.clips())
    }

    /// Replaces the model of a pack by the one of a glTF or GLB file. The skeleton and the motions of the pack stay: the motions move the
    /// joints by name, so the new model must have the joints of the old one (the page tells which are missing).
    pub fn import(&self, sd: &SdCard, pack: usize, file: &std::path::Path, scale: f64) -> Result<(), String> {
        let current = self.pack(Some(sd), pack).ok_or("This model is not in the archive.")?;
        let parts = Store::parts(&current)?;
        let original = parts.first().ok_or("The pack has no model.")?;
        let source = gen6_modelport::gltf::read(file)?;
        let bones = parse_model(original)?.bones;
        let joints: Vec<Joint> = bones
            .iter()
            .map(|b| Joint { name: b.name.clone(), parent: b.parent.and_then(|p| bones.get(p)).map(|p| p.name.clone()).unwrap_or_default(), scale: b.scale, rot: b.rotation.map(f64::from), trans: b.translation })
            .collect();
        let made = gen6_modelport::trainer::trainer_model_within(&source, original, &joints, scale, original.len() / 2, true)?;
        if made.len() > original.len() * 2 {
            return Err(format!("The new model is too big for the game ({} KB, the old one has {} KB). Use a model with fewer polygons or smaller pictures.", made.len() / 1024, original.len() / 1024));
        }
        // The fields that the engine reads, as the models of the game have them.
        let made = gen6_core::model::normalize_for_engine(&made)?.unwrap_or(made);
        let new_pack = bundle::replace_part_with(&current, 0, &made, ALIGNMENT)?;
        Store::write(sd, pack, &new_pack)
    }

    /// The name of the file of a pack in an export of all the characters: the number, then the name.
    pub fn file_name(pack: usize, label: &str) -> String {
        let name: String = label.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
        format!("{pack:03}_{name}.glb")
    }

    /// The pack of the name of a file of an export of all the characters.
    pub fn pack_of(&self, file: &std::path::Path) -> Option<usize> {
        if !file.extension()?.to_str()?.eq_ignore_ascii_case("glb") {
            return None;
        }
        let number: usize = file.file_stem()?.to_str()?.split('_').next()?.parse().ok()?;
        (number < self.count()).then_some(number)
    }

    /// Writes the model of every character in a folder of the computer. A character whose model cannot be read is left out.
    pub fn export_all(&self, sd: Option<&SdCard>, folder: &std::path::Path, progress: &gen6_ui::task::Progress) -> gen6_ui::task::Outcome {
        let labels = self.labels();
        progress.set_total(labels.len());
        let mut written = 0;
        for (pack, label) in labels.iter().enumerate() {
            if let Ok(file) = self.export(sd, pack) {
                let path = folder.join(Store::file_name(pack, label));
                std::fs::write(&path, file).map_err(|e| format!("{}: {e}", path.display()))?;
                written += 1;
            }
            if !progress.step() {
                break;
            }
        }
        Ok(format!("{written} characters written in {}.", folder.display()))
    }

    /// Takes the models of the files of a folder that an export of all the characters named. A file that did not change since its
    /// export is left alone: the character keeps its model.
    pub fn import_all(&self, sd: &SdCard, folder: &std::path::Path, scale: f64, progress: &gen6_ui::task::Progress) -> gen6_ui::task::Outcome {
        let mut files: Vec<(usize, std::path::PathBuf)> = std::fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))?.flatten().filter_map(|entry| self.pack_of(&entry.path()).map(|pack| (pack, entry.path()))).collect();
        files.sort();
        if files.is_empty() {
            return Err("No file of this folder has a name like 172_name.glb.".into());
        }
        progress.set_total(files.len());
        let (mut changed, mut problems) = (0, Vec::new());
        for (pack, file) in &files {
            let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let done = std::fs::read(file).map_err(|e| e.to_string()).and_then(|bytes| {
                if self.export(Some(sd), *pack).is_ok_and(|now| now == bytes) {
                    return Ok(false);
                }
                self.import(sd, *pack, file, scale).map(|()| true)
            });
            match done {
                Ok(true) => changed += 1,
                Ok(false) => {}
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

    /// Writes a pack on the SD card, compressed as the game reads it.
    fn write(sd: &SdCard, pack: usize, bytes: &[u8]) -> Result<(), String> {
        sd.write(&path(pack), &gen6_core::lz::compress_lz11(bytes))?;
        sd.mark_changed(&path(pack))
    }

    /// The file of a pack on the SD card, as it is, or `None` when the card does not replace the pack.
    pub fn card_file(sd: &SdCard, pack: usize) -> Option<Vec<u8>> {
        sd.read(&path(pack))
    }

    /// Puts back what [`Store::card_file`] gave.
    pub fn put_card_file(sd: &SdCard, pack: usize, file: Option<&[u8]>) -> Result<(), String> {
        match file {
            Some(bytes) => sd.write(&path(pack), bytes).map(|_| ())?,
            None => sd.remove(&path(pack)).map(|_| ())?,
        }
        sd.mark_changed(&path(pack))
    }

    /// Gives back the model of the game.
    pub fn reset(&self, sd: &SdCard, pack: usize) -> Result<(), String> {
        sd.remove(&path(pack))?;
        sd.mark_changed(&path(pack))
    }
}

/// A model, its pictures and its motions.
pub struct Loaded {
    pub model: gen6_core::model::Model,
    pub textures: HashMap<String, gen6_core::model::Texture>,
    pub motions: Option<MotionPack>,
}

impl Loaded {
    /// The number of motions that the character has.
    pub fn motion_count(&self) -> usize {
        self.motions.as_ref().map_or(0, |m| (0..m.len()).filter(|&i| m.has(i)).count())
    }

    /// One clip for each motion.
    pub fn clips(&self) -> Vec<Clip> {
        let Some(pack) = &self.motions else { return Vec::new() };
        (0..pack.len())
            .filter(|&i| pack.has(i))
            .filter_map(|index| {
                let motion = pack.motion(index).ok()?;
                let frames = gen6_species::model_export::motion_frames(&self.model, pack, &motion);
                Some(Clip { name: format!("motion {index}"), frames })
            })
            .collect()
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn store() -> Option<Store> {
        let root = std::env::var("GEN6_DUMP").ok()?;
        Store::open(&Dump::open(&root).unwrap()).ok()
    }

    /// A person of the open game: Brendan in Omega Ruby and Alpha Sapphire, a noble of the Battle Chateau in X and Y.
    fn person() -> usize {
        if gen6_core::game::Game::current().is_x_y() {
            34
        } else {
            172
        }
    }

    /// With the dump: the models have names, and Brendan exports as a GLB file with animations.
    #[test]
    fn a_character_is_exported_with_its_motions() {
        let Some(store) = store() else { return };
        assert_eq!(store.count(), if gen6_core::game::Game::current().is_x_y() { 286 } else { 544 });
        let labels = store.labels();
        assert_eq!(labels[person()], if person() == 172 { "Brendan" } else { "Battle Chateau Noble A" });
        let glb = store.export(None, person()).unwrap();
        assert_eq!(&glb[..4], b"glTF");
        let json_len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        let json = String::from_utf8_lossy(&glb[20..20 + json_len]);
        assert!(json.contains("\"animations\""), "the file has animations");
        assert!(json.contains(if person() == 172 { "motion 12" } else { "motion " }));
        assert!(glb.len() > 200_000);
    }

    /// With the dump: a model is imported from its own GLB file, then it is read again, and the model comes back with a reset.
    #[test]
    fn a_character_is_imported_and_given_back() {
        let Some(store) = store() else { return };
        let folder = std::env::temp_dir().join(format!("gen6_character_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open_with(&folder.to_string_lossy(), Some(folder.join("work"))).unwrap();
        let original = Store::read(&store.game_pack(person()).unwrap()).unwrap();
        let file = folder.join("brendan.glb");
        std::fs::write(&file, store.export(None, person()).unwrap()).unwrap();
        store.import(&sd, person(), &file, 1.0).unwrap();
        assert!(Store::changed(Some(&sd), person()));
        assert!(sd.read("overworld/model/index.bin").is_some());
        let again = Store::read(&store.pack(Some(&sd), person()).unwrap()).unwrap();
        assert_eq!(again.model.bones.len(), original.model.bones.len(), "the skeleton");
        assert_eq!(again.model.meshes.len(), original.model.meshes.len(), "the meshes");
        assert_eq!(again.motion_count(), original.motion_count(), "the motions stay");
        // The pack has the parts of the game after the new model.
        assert_eq!(Store::parts(&store.pack(Some(&sd), person()).unwrap()).unwrap().len(), Store::parts(&store.game_pack(person()).unwrap()).unwrap().len());
        store.reset(&sd, person()).unwrap();
        assert!(!Store::changed(Some(&sd), person()));
        let _ = std::fs::remove_dir_all(&folder);
    }
}

#[cfg(test)]
mod size {
    use super::*;

    fn person() -> usize {
        if gen6_core::game::Game::current().is_x_y() {
            34
        } else {
            172
        }
    }
    /// With the dump: an imported model is not much bigger than the old one (a bigger one froze the game), and its pictures are the right way up.
    #[test]
    fn an_imported_model_is_not_much_bigger_than_the_old_one() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let store = Store::open(&Dump::open(&root).unwrap()).unwrap();
        let orig = store.game_pack(person()).unwrap();
        let o = Store::parts(&orig).unwrap();
        let src = std::env::temp_dir().join("scr172.glb");
        std::fs::write(&src, store.export(None, person()).unwrap()).unwrap();
        let source = gen6_modelport::gltf::read(&src).unwrap();
        let bones = parse_model(&o[0]).unwrap().bones;
        let joints: Vec<Joint> = bones.iter().map(|b| Joint { name: b.name.clone(), parent: b.parent.and_then(|p| bones.get(p)).map(|p| p.name.clone()).unwrap_or_default(), scale: b.scale, rot: b.rotation.map(f64::from), trans: b.translation }).collect();
        let made = gen6_modelport::trainer::trainer_model_within(&source, &o[0], &joints, 1.0, 1000, true).unwrap();
        assert!(made.len() <= o[0].len() * 2, "{} bytes against {}", made.len(), o[0].len());
        let names: Vec<String> = parse_textures(&made).unwrap().into_iter().map(|t| t.name).collect();
        for t in parse_textures(&o[0]).unwrap() {
            assert!(names.contains(&t.name), "the picture {} stays", t.name);
        }
        // The units are the ones of the old model: the game fills the unit 0 and the mix of colors reads the unit 1.
        let (old_model, new_model) = (parse_model(&o[0]).unwrap(), parse_model(&made).unwrap());
        for (x, y) in old_model.materials.iter().zip(&new_model.materials) {
            assert_eq!(x.units[0].texture, y.units[0].texture, "unit 0 of {}", x.name);
            assert_eq!(x.units[1].texture, y.units[1].texture, "unit 1 of {}", x.name);
        }
        let a = parse_textures(&o[0]).unwrap();
        let b = parse_textures(&made).unwrap();
        for suffix in ["body", "face", "head", "sw_parts"] {
            // These are the pictures of Brendan: another person has some of them only.
            let Some(x) = a.iter().find(|t| t.name.ends_with(suffix)) else {
                assert!(person() != 172, "{suffix} is missing");
                continue;
            };
            let y = b.iter().find(|t| t.name.contains(suffix)).unwrap();
            let same: f64 = x.rgba.iter().zip(&y.rgba).map(|(p, q)| (*p as f64 - *q as f64).abs()).sum::<f64>() / x.rgba.len() as f64;
            let flipped: f64 = {
                let row = x.width * 4;
                let rows = x.height;
                (0..rows).map(|r| (0..row).map(|c| (x.rgba[(rows - 1 - r) * row + c] as f64 - y.rgba[r * row + c] as f64).abs()).sum::<f64>()).sum::<f64>() / x.rgba.len() as f64
            };
            assert!(same < 8.0 && same < flipped, "{suffix}: error {same:.1}, flipped {flipped:.1}");
        }
    }
}
