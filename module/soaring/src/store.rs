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

//! The 3D models of the Soaring: where they are in the archives of the game, and where the SD card replaces them.
//!
//! | What | Archive | File | SD card |
//! | --- | --- | --- | --- |
//! | The sky map, the island, the ship, the flock of birds | 251 | 3 (map), 0 (the others) | `soaring/field/<file>.bin` |
//! | The speed lines, the storm cloud, the dimensional rift | 253 | 0 | `soaring/effect/<file>.bin` |
//! | Latias, Latios, May and Brendan on them | 254 | 0, 1, 2, 3 | `player/soaring_model/<file>.bin` |
//! | The bird of the move Fly | 291 | 0 | `soaring/bird/<file>.bin` |
//!
//! A file of the archive is a pack of parts: the 3D models and the animations (BCH files), the particles and the data of the places.
//! A model of the page is one part of a pack. The animations of a model are the parts of the same pack that move bones of the model
//! (the animations of the bones are read by `gen6_core::skeletal`). An import replaces the model part and writes the whole pack on
//! the SD card, compressed like the file of the game. Replacing a model again, or putting the model of the game back, works on the
//! file of the card, so the other models of the same pack stay as they are.

use gen6_core::model::{parse_model, parse_textures, Model, Texture};
use gen6_core::skeletal::{self, Animation};
use gen6_core::{bundle, lz, Dump, Garc, SdCard};
use gen6_modelport::skeleton::Joint;
use gen6_species::model_export::{glb, Clip};
use std::collections::HashMap;

/// The alignment of the parts in a pack of the archives.
const ALIGNMENT: usize = 128;

/// A 3D model of the Soaring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece {
    pub name: &'static str,
    /// The title of the group of the list.
    pub group: &'static str,
    /// What the model is in the game.
    pub note: &'static str,
    pub archive: usize,
    /// The file of the archive.
    pub file: usize,
    /// The part of the pack that holds the model.
    pub part: usize,
}

const fn piece(name: &'static str, group: &'static str, note: &'static str, archive: usize, file: usize, part: usize) -> Piece {
    Piece { name, group, note, archive, file, part }
}

/// The models, in the order of the list.
pub const PIECES: [Piece; 13] = [
    piece("Latias", "Latias and Latios", "The Pokémon that the player rides in the Soaring. It has twelve bones and fourteen animations: wait, walk, turns, up, down, brake, flip and the others.", 254, 0, 17),
    piece("Latios", "Latias and Latios", "The same animations as Latias, on the model of Latios.", 254, 1, 17),
    piece("May", "Riders", "The rider on Latias or Latios, with the same animations of flight.", 254, 2, 15),
    piece("Brendan", "Riders", "The rider on Latias or Latios, with the same animations of flight.", 254, 3, 15),
    piece("Sky map", "Sky", "The whole map of the sky: the clouds, the sea, the islands, the houses, the waterfall and the stars. It is one big model.", 251, 3, 0),
    piece("Island", "Sky", "An island of the sky map, with its shadow.", 251, 0, 2),
    piece("Ship", "Sky", "A ship on the sea.", 251, 0, 1),
    piece("Flock of birds", "Sky", "The birds that fly over the sea. The animation moves the flock.", 251, 0, 3),
    piece("Speed lines", "Effects", "The lines around the player when Latias or Latios speeds up.", 253, 0, 2),
    piece("Speed lines 2", "Effects", "The second effect of speed.", 253, 0, 4),
    piece("Storm cloud", "Effects", "The cloud of the storm, with its lightning.", 253, 0, 3),
    piece("Dimensional rift", "Effects", "The rift in the sky that leads to a Legendary Pokémon.", 253, 0, 5),
    piece("Fly bird", "Fly", "The bird that carries the player when a Pokémon uses the move Fly outside of a battle. The animations of its flight are in the same file.", 291, 0, 0),
];

/// The number of models.
pub const COUNT: usize = PIECES.len();

/// The folder of the files of an archive on the SD card, and the number of files that the plugin takes in it.
pub fn folder(archive: usize) -> &'static str {
    match archive {
        251 => "soaring/field",
        253 => "soaring/effect",
        291 => "soaring/bird",
        // The models of the player on Latias and Latios were replaced by the Player page first: the same files.
        _ => "player/soaring_model",
    }
}

/// The path of a file on the SD card.
pub fn path(archive: usize, file: usize) -> String {
    format!("{}/{file}.bin", folder(archive))
}

/// A model with its pictures and the animations that move its bones.
pub struct Loaded {
    pub model: Model,
    pub textures: HashMap<String, Texture>,
    pub animations: Vec<Animation>,
    /// The size of the part of the pack that holds the model, in bytes.
    pub size: usize,
}

impl Loaded {
    /// One clip for each animation, with the values of the bones at each frame.
    pub fn clips(&self) -> Vec<Clip> {
        self.animations.iter().map(|a| Clip { name: a.name.clone(), frames: (0..=a.frames.round().max(0.0) as usize).map(|f| a.values(&self.model.bones, f as f32)).collect() }).collect()
    }
}

/// The archives of the Soaring.
pub struct Store {
    archives: HashMap<usize, Garc>,
}

/// The bytes of a file of an archive, not compressed.
fn plain(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    if lz::is_compressed(&bytes) {
        lz::decompress(&bytes)
    } else {
        Ok(bytes)
    }
}

/// The parts of a pack.
pub fn parts(pack: &[u8]) -> Result<Vec<&[u8]>, String> {
    Ok(bundle::split(pack)?.1)
}

impl Store {
    pub fn open(dump: &Dump) -> Result<Store, String> {
        let mut archives = HashMap::new();
        for archive in [251, 253, 254, 291] {
            archives.insert(archive, Garc::open(&dump.archive(archive))?);
        }
        Ok(Store { archives })
    }

    /// The pack of the game.
    pub fn game_file(&self, piece: Piece) -> Result<Vec<u8>, String> {
        self.archives.get(&piece.archive).and_then(|garc| garc.first_file_decompressed(piece.file)).ok_or_else(|| "This file is not in the archive of the game.".to_string())
    }

    /// The pack that the game uses now: the SD card first.
    pub fn file(&self, sd: Option<&SdCard>, piece: Piece) -> Result<Vec<u8>, String> {
        match sd.and_then(|sd| sd.read(&path(piece.archive, piece.file))) {
            Some(bytes) => plain(bytes),
            None => self.game_file(piece),
        }
    }

    /// The model of a piece, its pictures and its animations, from a pack.
    pub fn read(pack: &[u8], piece: Piece) -> Result<Loaded, String> {
        let parts = parts(pack)?;
        let part = parts.get(piece.part).ok_or("The pack has no such model.")?;
        let model = parse_model(part)?;
        let textures = parse_textures(part)?.into_iter().map(|t| (t.name.clone(), t)).collect();
        let mut animations = Vec::new();
        for (number, other) in parts.iter().enumerate() {
            if number == piece.part || other.get(..4) != Some(b"BCH\0") {
                continue;
            }
            for animation in skeletal::read(other).unwrap_or_default() {
                // An animation is for the model when it moves a bone of the model and no bone that the model does not have.
                let moves = |name: &str| model.bones.iter().any(|b| b.name == name);
                if !animation.tracks.is_empty() && animation.tracks.iter().all(|t| moves(&t.bone)) {
                    animations.push(animation);
                }
            }
        }
        animations.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(Loaded { model, textures, animations, size: part.len() })
    }

    /// The model of a piece as the game uses it now.
    pub fn load(&self, sd: Option<&SdCard>, piece: Piece) -> Result<Loaded, String> {
        Store::read(&self.file(sd, piece)?, piece)
    }

    /// The .glb file of a piece: the skeleton, the meshes, the pictures and one animation for each animation of the game.
    pub fn export(&self, sd: Option<&SdCard>, piece: Piece) -> Result<Vec<u8>, String> {
        let loaded = self.load(sd, piece)?;
        glb(&loaded.model, &loaded.textures, &loaded.clips())
    }

    /// True when the model of the SD card is not the one of the game.
    pub fn changed(&self, sd: Option<&SdCard>, piece: Piece) -> bool {
        let Some(sd) = sd else { return false };
        let Some(card) = sd.read(&path(piece.archive, piece.file)) else { return false };
        let (Ok(card), Ok(game)) = (plain(card), self.game_file(piece)) else { return true };
        match (parts(&card), parts(&game)) {
            (Ok(card), Ok(game)) => card.get(piece.part) != game.get(piece.part),
            _ => true,
        }
    }

    /// Replaces the model of a piece by the one of a glTF or GLB file. The skeleton and the animations stay: an animation moves the bones by
    /// their names, so the new model must have the bones of the old one.
    pub fn import(&self, sd: &SdCard, piece: Piece, file: &std::path::Path, scale: f64) -> Result<(), String> {
        let current = self.file(Some(sd), piece)?;
        let parts_now = parts(&current)?;
        let original = *parts_now.get(piece.part).ok_or("The pack has no such model.")?;
        let bones = parse_model(original)?.bones;
        if bones.is_empty() {
            return Err("This model has no bone: the import needs the bones of the old model.".to_string());
        }
        let source = gen6_modelport::gltf::read(file)?;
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
        // The pictures must be readable before the file goes on the card.
        parse_textures(&made)?;
        let pack = bundle::replace_part_with(&current, piece.part, &made, ALIGNMENT)?;
        Store::write(sd, piece, &pack)
    }

    /// Gives back the model of the game. The other models of the same file stay as they are.
    pub fn reset(&self, sd: &SdCard, piece: Piece) -> Result<(), String> {
        let current = self.file(Some(sd), piece)?;
        let game = self.game_file(piece)?;
        let game_parts = parts(&game)?;
        let game_part = game_parts.get(piece.part).ok_or("The pack has no such model.")?;
        let pack = bundle::replace_part_with(&current, piece.part, game_part, ALIGNMENT)?;
        // A file with all the parts of the game is the file of the game: the card does not need it.
        if parts(&pack)? == game_parts {
            sd.remove(&path(piece.archive, piece.file))?;
            return sd.mark_changed(&path(piece.archive, piece.file));
        }
        Store::write(sd, piece, &pack)
    }

    /// Writes a pack on the SD card, compressed as the game reads it.
    fn write(sd: &SdCard, piece: Piece, pack: &[u8]) -> Result<(), String> {
        let place = path(piece.archive, piece.file);
        sd.write(&place, &lz::compress_lz11(pack))?;
        sd.mark_changed(&place)
    }

    /// The file of the SD card as it is, or `None` when the card does not replace the file.
    pub fn card_file(sd: &SdCard, piece: Piece) -> Option<Vec<u8>> {
        sd.read(&path(piece.archive, piece.file))
    }

    /// Puts back what [`Store::card_file`] gave.
    pub fn put_card_file(sd: &SdCard, piece: Piece, file: Option<&[u8]>) -> Result<(), String> {
        let place = path(piece.archive, piece.file);
        match file {
            Some(bytes) => sd.write(&place, bytes).map(|_| ())?,
            None => sd.remove(&place).map(|_| ())?,
        }
        sd.mark_changed(&place)
    }

    /// The name of the file of a piece in an export of all the models: the number, then the name.
    pub fn file_name(number: usize, piece: Piece) -> String {
        let name: String = piece.name.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
        format!("{number:02}_{name}.glb")
    }

    /// The piece of the name of a file of an export of all the models.
    pub fn piece_of(file: &std::path::Path) -> Option<usize> {
        if !file.extension()?.to_str()?.eq_ignore_ascii_case("glb") {
            return None;
        }
        let number: usize = file.file_stem()?.to_str()?.split('_').next()?.parse().ok()?;
        (number < COUNT).then_some(number)
    }

    /// Writes the model of every piece in a folder of the computer.
    pub fn export_all(&self, sd: Option<&SdCard>, folder: &std::path::Path, progress: &gen6_ui::task::Progress) -> gen6_ui::task::Outcome {
        progress.set_total(COUNT);
        let mut written = 0;
        for (number, piece) in PIECES.iter().take(COUNT).enumerate() {
            if let Ok(file) = self.export(sd, *piece) {
                let path = folder.join(Store::file_name(number, *piece));
                std::fs::write(&path, file).map_err(|e| format!("{}: {e}", path.display()))?;
                written += 1;
            }
            if !progress.step() {
                break;
            }
        }
        Ok(format!("{written} models written in {}.", folder.display()))
    }

    /// Takes the models of the files of a folder that an export of all the models named. A file that did not change since its export is left
    /// alone: the model stays.
    pub fn import_all(&self, sd: &SdCard, folder: &std::path::Path, scale: f64, progress: &gen6_ui::task::Progress) -> gen6_ui::task::Outcome {
        let mut files: Vec<(usize, std::path::PathBuf)> = std::fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))?.flatten().filter_map(|entry| Store::piece_of(&entry.path()).map(|number| (number, entry.path()))).collect();
        files.sort();
        if files.is_empty() {
            return Err("No file of this folder has a name like 04_sky_map.glb.".into());
        }
        progress.set_total(files.len());
        let (mut changed, mut problems) = (0, Vec::new());
        for (number, file) in &files {
            let piece = PIECES[*number];
            let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let done = std::fs::read(file).map_err(|e| e.to_string()).and_then(|bytes| {
                if self.export(Some(sd), piece).is_ok_and(|now| now == bytes) {
                    return Ok(false);
                }
                self.import(sd, piece, file, scale).map(|()| true)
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
            None => Ok(format!("{changed} models changed.")),
            Some(first) => Err(format!("{changed} models changed. {} file(s) were not taken, the first one: {first}", problems.len())),
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn setup(name: &str) -> Option<(Store, SdCard, std::path::PathBuf)> {
        let root = std::env::var("GEN6_DUMP").ok()?;
        // X and Y have no flight over the region.
        if Dump::open(&root).ok()?.game().is_x_y() {
            return None;
        }
        let folder = std::env::temp_dir().join(format!("gen6_soaring_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open_with(&folder.to_string_lossy(), Some(folder.join("work"))).unwrap();
        Some((Store::open(&Dump::open(&root).unwrap()).unwrap(), sd, folder))
    }

    /// With the dump: every model is read, and the riders and Latias have their animations.
    #[test]
    fn every_model_is_read_with_its_animations() {
        let Some((store, sd, folder)) = setup("read") else { return };
        for piece in PIECES {
            let loaded = store.load(Some(&sd), piece).unwrap_or_else(|e| panic!("{}: {e}", piece.name));
            assert!(!loaded.model.meshes.is_empty(), "{}", piece.name);
            assert!(!store.changed(Some(&sd), piece));
            println!("{:20} {:>8} bytes, {} bones, {} animations", piece.name, loaded.size, loaded.model.bones.len(), loaded.animations.len());
        }
        let latias = store.load(None, PIECES[0]).unwrap();
        assert_eq!(latias.animations.len(), 14);
        assert_eq!(store.load(None, PIECES[2]).unwrap().animations.len(), 15);
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// With the dump: each model goes out as a GLB file and comes back. The list says which ones the import takes.
    #[test]
    fn every_model_is_exported_and_imported() {
        let Some((store, sd, folder)) = setup("roundtrip") else { return };
        for piece in PIECES {
            let glb = store.export(None, piece).unwrap();
            assert_eq!(&glb[..4], b"glTF");
            let file = folder.join("model.glb");
            std::fs::write(&file, &glb).unwrap();
            let before = store.load(None, piece).unwrap();
            match store.import(&sd, piece, &file, 1.0) {
                Ok(()) => {
                    let after = store.load(Some(&sd), piece).unwrap();
                    println!("{:20} import ok: {} -> {} bytes, {} -> {} meshes", piece.name, before.size, after.size, before.model.meshes.len(), after.model.meshes.len());
                    assert_eq!(before.model.bones.len(), after.model.bones.len(), "{}: the skeleton", piece.name);
                    assert_eq!(before.animations.len(), after.animations.len(), "{}: the animations stay", piece.name);
                    assert!(store.changed(Some(&sd), piece));
                    store.reset(&sd, piece).unwrap();
                    assert!(!store.changed(Some(&sd), piece));
                    assert!(Store::card_file(&sd, piece).is_none(), "the card has no file after the reset of {}", piece.name);
                }
                // The pictures that the converter writes weigh more than the compressed pictures of the game: a model that comes back bigger than
                // twice its old size is refused, and a model without a bone cannot be replaced.
                Err(message) => {
                    assert!(message.contains("too big") || message.contains("no bone"), "{}: {message}", piece.name);
                    println!("{:20} import refused: {message}", piece.name);
                }
            }
        }
        let _ = std::fs::remove_dir_all(&folder);
    }
}
