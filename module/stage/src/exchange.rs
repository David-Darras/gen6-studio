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

//! The models and the motions of the cutscenes, to and from the files of the 3D programs, and the characters of the maps as files of the
//! cutscenes.

use crate::assets::{Library, ModelFile};
use crate::files::Files;
use crate::play::{kinds, object_of, Given, Source, Step};
use gen6_character::store::{Loaded, Store as Characters};
use gen6_choreography::added;
use gen6_core::model::{normalize_for_engine, parse_model, Model};
use gen6_core::motion::MotionPack;
use gen6_core::{game::Game, lz, SdCard, Session};
use gen6_modelport::animate::{animations, Animation};
use gen6_modelport::cutscene::{needs_programs, with_programs, JointAnimation};
use gen6_modelport::replace::replaced;
use gen6_modelport::{convert, files::metres_per_unit, gltf};
use gen6_special_motion::store::{motion_of_clip, Store as Motions};
use gen6_species::model_export::{glb, motion_frames, Clip};
use std::collections::HashMap;
use std::rc::Rc;

/// The archive of the files of the cutscenes.
const DATA_ARCHIVE: usize = 152;
/// The file of X and Y with the programs that draw the characters: a model of a character in a cutscene holds them.
const CHARACTER_PROGRAMS: usize = 639;
/// The biggest files that an import makes, in bytes, when the file of the game is smaller. The game has animations of this size.
const MOTION_ROOM: usize = 1 << 20;
const MODEL_ROOM: usize = 512 << 10;

/// What a file of a step is, for the export and the import.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Item {
    Model { file: usize },
    /// The motion of the bones of a model: the file, and the model that the cutscene shows with it.
    Motion { file: usize, model: Source },
    /// The motions of a Pokémon: the file, and the Pokémon.
    Pokemon { file: usize, pokemon: Source },
}

impl Item {
    pub fn file(self) -> usize {
        match self {
            Item::Model { file } | Item::Motion { file, .. } | Item::Pokemon { file, .. } => file,
        }
    }

    /// The word of the buttons.
    pub fn word(self) -> &'static str {
        match self {
            Item::Model { .. } => "model",
            Item::Motion { .. } => "motion",
            Item::Pokemon { .. } => "motions",
        }
    }
}

/// The files, where they are read.
pub struct Reader<'a> {
    pub library: &'a mut Library,
    pub files: &'a mut Files,
    pub session: &'a Session,
}

/// The step that shows the model that a step moves: the last one before it with the same object.
fn shown_by<'a>(steps: &'a [Step], step: &Step) -> Option<&'a Step> {
    let models = || steps.iter().filter(|s| s.group == step.group && matches!(s.kind, kinds::MODEL | kinds::MODEL_MATERIALS | kinds::BALL | kinds::GIVEN_BALL));
    models().filter(|s| s.start <= step.start).max_by_key(|s| s.start).or_else(|| models().next())
}

impl Reader<'_> {
    /// What the file of a step is, when it can be exported and imported.
    pub fn item(&mut self, steps: &[Step], step: &Step) -> Option<Item> {
        match step.kind {
            kinds::MODEL => {
                let file = usize::try_from(step.int(0)).ok()?;
                self.files.model(self.library, self.session, file).map(|_| Item::Model { file })
            }
            kinds::MODEL_COLORS..=kinds::MODEL_SHADER => {
                let file = usize::try_from(step.int(0)).ok()?;
                let moves = self.files.animation(self.library, self.session, file).is_some_and(|moving| moving.bones.is_some());
                let (_, model, _) = object_of(shown_by(steps, step)?, &Given::default())?;
                moves.then_some(Item::Motion { file, model })
            }
            kinds::POKEMON_FILE | kinds::POKEMON_WITH_FILE => {
                let file = usize::try_from(step.int(4)).ok()?;
                let (_, pokemon, _) = object_of(step, &Given::default())?;
                self.files.pack(self.library, self.session, file).map(|_| Item::Pokemon { file, pokemon })
            }
            _ => None,
        }
    }

    fn model(&mut self, source: Source) -> Result<Rc<ModelFile>, String> {
        self.files.model_of(self.library, self.session, source).ok_or_else(|| "The model of this object cannot be read.".to_string())
    }

    /// A motion of the bones of a model, at each frame.
    fn clip(&mut self, file: usize, model: &Model) -> Option<Clip> {
        let moving = self.files.animation(self.library, self.session, file)?;
        let bones = moving.bones.as_ref()?;
        let frames = (0..=bones.frames.max(0.0) as usize).map(|frame| bones.values(&model.bones, frame as f32)).collect();
        Some(Clip { name: format!("motion {file} {}", bones.name), frames })
    }

    /// The Pokémon as a character: its model, its pictures and the motions of the file.
    fn pokemon(&mut self, file: usize, pokemon: Source) -> Result<(Loaded, Vec<u8>), String> {
        let Source::Pokemon(choice) = pokemon else { return Err("This step shows no Pokémon.".into()) };
        let asset = self.library.pokemon(self.session, choice)?;
        let bytes = self.library.cutscene_file(self.session.sd.as_ref(), file).ok_or("The file of the motions cannot be read.")?;
        let textures = asset.textures.iter().map(|(name, texture)| (name.clone(), texture.clone())).collect();
        Ok((Loaded { model: asset.model.clone(), textures, motions: Some(MotionPack::parse(&bytes)?) }, bytes))
    }

    /// The .glb file of an item. A model comes with the motions that the cutscene plays on it.
    pub fn export(&mut self, item: Item, steps: &[Step], at: &Step) -> Result<Vec<u8>, String> {
        match item {
            Item::Model { file } => {
                let shown = self.model(Source::Model(file))?;
                let mut played: Vec<usize> = steps.iter().filter(|s| s.group == at.group && (kinds::MODEL_COLORS..=kinds::MODEL_SHADER).contains(&s.kind)).filter_map(|s| usize::try_from(s.int(0)).ok()).collect();
                played.sort_unstable();
                played.dedup();
                let clips: Vec<Clip> = played.into_iter().filter_map(|file| self.clip(file, &shown.model)).collect();
                glb(&shown.model, &shown.textures, &clips)
            }
            Item::Motion { file, model } => {
                let shown = self.model(model)?;
                let clip = self.clip(file, &shown.model).ok_or("The motion cannot be read.")?;
                glb(&shown.model, &shown.textures, &[clip])
            }
            Item::Pokemon { file, pokemon } => {
                let (one, _) = self.pokemon(file, pokemon)?;
                glb(&one.model, &one.textures, &one.clips())
            }
        }
    }

    /// Replaces the file of an item by what a glTF file holds. Gives what the page says to the user.
    pub fn import(&mut self, sd: &SdCard, item: Item, source: &gltf::Source) -> Result<String, String> {
        let file = item.file();
        let current = self.library.cutscene_file(Some(sd), file).ok_or("The file cannot be read.")?;
        let (made, message) = match item {
            Item::Model { .. } => {
                let made = new_model(&current, source)?;
                check_size(made.len(), current.len(), MODEL_ROOM, "Use a model with fewer polygons or smaller pictures.")?;
                (made, "The model is changed.".to_string())
            }
            Item::Motion { model, .. } => {
                let shown = self.model(model)?;
                let old = self.files.animation(self.library, self.session, file).ok_or("The motion cannot be read.")?;
                let old = old.bones.as_ref().ok_or("The file has no motion of bones.")?;
                let new = chosen(&animations_of(source, &shown.model)?, file)?;
                let made = JointAnimation::of_gltf(&old.name, old.looped, &rest_of(&shown.model), &new).write(is_older(&current));
                check_size(made.len(), current.len(), MOTION_ROOM, "Use a shorter animation.")?;
                (made, format!("The motion is changed: it has {} frames.", new.frames))
            }
            Item::Pokemon { pokemon, .. } => {
                let (one, bytes) = self.pokemon(file, pokemon)?;
                let (made, changed) = Motions::import_motions(usize::MAX, &one, &bytes, source, 1.0)?;
                if changed.is_empty() {
                    return Ok("The animations of this file are the ones of the cutscene: nothing changed.".to_string());
                }
                check_size(made.len(), current.len(), MOTION_ROOM, "Use shorter animations.")?;
                (made, format!("{} motion(s) changed.", changed.len()))
            }
        };
        self.write(sd, file, &made)?;
        Ok(message)
    }

    /// Writes a file of the cutscenes as the archive of the game has its files: compressed or not.
    fn write(&mut self, sd: &SdCard, file: usize, bytes: &[u8]) -> Result<(), String> {
        let bytes = self.stored(file, bytes)?;
        sd.write(&added::path(file), &bytes)?;
        sd.mark_changed(&added::path(file))
    }

    fn stored(&mut self, file: usize, bytes: &[u8]) -> Result<Vec<u8>, String> {
        let garc = self.library.archive(DATA_ARCHIVE).ok_or("The archive of the cutscenes cannot be read.")?;
        // An added file is written as the first file of the archive.
        let game = garc.first_file(file).or_else(|| garc.first_file(0)).ok_or("The archive of the cutscenes is empty.")?;
        Ok(if lz::is_compressed(game) { lz::compress_lz11(bytes) } else { bytes.to_vec() })
    }

    /// Gives back a file of the game, or the character of an added file as it was.
    pub fn reset(&mut self, sd: &SdCard, file: usize) -> Result<(), String> {
        let Some(own) = added::read(Some(sd)).into_iter().find(|own| own.number == file) else {
            sd.remove(&added::path(file))?;
            return sd.mark_changed(&added::path(file));
        };
        let character = self.character(own.character)?;
        let bytes = match own.motion {
            None => self.character_model(own.character)?,
            Some(motion) => character_motion(&character, motion)?,
        };
        self.write(sd, file, &bytes)
    }

    /// A character of the maps.
    pub fn character(&mut self, number: usize) -> Result<Loaded, String> {
        Characters::read(&self.character_pack(number)?)
    }

    fn character_pack(&mut self, number: usize) -> Result<Vec<u8>, String> {
        let dump = self.session.dump.as_ref().ok_or("Choose the dump of the game on the Home page.")?;
        Characters::open(dump)?.pack(self.session.sd.as_ref(), number).ok_or_else(|| "This character is not in the archive.".to_string())
    }

    fn character_model(&mut self, number: usize) -> Result<Vec<u8>, String> {
        let parts = Characters::parts(&self.character_pack(number)?)?;
        let model = parts.first().filter(|part| part.starts_with(b"BCH")).ok_or("This character has no model.")?;
        if !needs_programs(model) {
            return Ok(model.clone());
        }
        let programs = self.library.archive(DATA_ARCHIVE).and_then(|garc| garc.first_file_decompressed(CHARACTER_PROGRAMS)).ok_or("The file with the programs of the characters cannot be read.")?;
        with_programs(model, &programs)
    }

    /// The first number that the archive of the game does not use.
    fn first_free(&mut self) -> Result<usize, String> {
        Ok(self.library.archive(DATA_ARCHIVE).ok_or("The archive of the cutscenes cannot be read.")?.file_count())
    }

    /// The number of the file of a character of the maps, or of one of its motions. The file is made when the cutscenes do not have it.
    pub fn add(&mut self, sd: &SdCard, number: usize, motion: Option<usize>, name: &str) -> Result<usize, String> {
        let first = self.first_free()?;
        let name = motion.map_or_else(|| name.to_string(), |motion| format!("{name}, motion {motion}"));
        let bytes = match motion {
            None => self.character_model(number)?,
            Some(motion) => character_motion(&self.character(number)?, motion)?,
        };
        let bytes = self.stored(first, &bytes)?;
        added::number_of(sd, first, number, motion, &name, || Ok(bytes))
    }
}

fn check_size(new: usize, old: usize, room: usize, advice: &str) -> Result<(), String> {
    let most = room.max(old * 2);
    if new > most {
        return Err(format!("The new file is too big for the game ({} KB, the most is {} KB). {advice}", new / 1024, most / 1024));
    }
    Ok(())
}

fn is_older(file: &[u8]) -> bool {
    file.get(4).is_some_and(|&version| version < 0x21)
}

/// The name and the scale of each bone of a model.
fn rest_of(model: &Model) -> Vec<(String, [f32; 3])> {
    model.bones.iter().map(|bone| (bone.name.clone(), bone.scale)).collect()
}

/// The first motion of a character that its pack has: it stands.
pub fn first_motion(character: &Loaded) -> Option<usize> {
    character.motions.as_ref().and_then(|pack| (0..pack.len()).find(|&motion| pack.has(motion)))
}

/// A motion of a character as a file of the cutscenes. The feet that reach a place on the ground have their real pose at each frame.
fn character_motion(character: &Loaded, number: usize) -> Result<Vec<u8>, String> {
    let pack = character.motions.as_ref().ok_or("This character has no motions.")?;
    let motion = pack.motion(number)?;
    let frames = motion_frames(&character.model, pack, &motion);
    Ok(JointAnimation::of_frames(&format!("motion_{number}"), true, &rest_of(&character.model), &frames).write(Game::current().is_x_y()))
}

/// A model of the cutscenes from a glTF file: what the file does not change stays as it was. The bones stay: the motions move them by their
/// names.
fn new_model(current: &[u8], source: &gltf::Source) -> Result<Vec<u8>, String> {
    let exported = glb(&parse_model(current)?, &crate::files::by_name(current), &[])?;
    let made = replaced(current, source, &gltf::read_bytes(&exported, None)?)?;
    Ok(normalize_for_engine(&made)?.unwrap_or(made))
}

/// The animations of a glTF file, for the bones of a model.
fn animations_of(source: &gltf::Source, model: &Model) -> Result<Vec<Animation>, String> {
    let names: HashMap<usize, String> = source.joints.iter().enumerate().map(|(at, &node)| (at, source.nodes[node].name.clone())).filter(|(_, name)| model.bones.iter().any(|bone| bone.name == *name)).collect();
    if names.is_empty() {
        return Err("This file has no bone of this model: export the motion from this page, change the animation, and import the file.".to_string());
    }
    Ok(animations(source, &names, metres_per_unit(source) * convert::UNITS_PER_METER))
}

/// The animation of a file that is for a motion: the one with its number in its name, or the only one.
fn chosen(list: &[Animation], file: usize) -> Result<Animation, String> {
    match (list.iter().find(|one| motion_of_clip(&one.name) == Some(file)), list) {
        (Some(one), _) | (None, [one]) => Ok(one.clone()),
        (None, []) => Err("This file has no animation of the bones.".to_string()),
        (None, _) => Err(format!("This file has {} animations. Keep only one, or give it the name \"motion {file}\".", list.len())),
    }
}

#[cfg(test)]
#[path = "exchange_test.rs"]
mod test;
