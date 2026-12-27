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

//! The files that a cutscene uses, each one read once: the models and their animations, the particles, the cameras, the lights, the
//! layouts, the Trainers, the player in their clothes, and the texts.

use crate::assets::{EffectFile, Library, ModelFile};
use crate::clip::CameraClip;
use crate::lamp::{light_sets, Lights};
use crate::layout::Layout;
use crate::play::Source;
use gen6_core::animation::Look;
use gen6_core::font::GameFont;
use gen6_core::model::{parse_model, parse_textures, Model, Texture};
use gen6_core::motion::MotionPack;
use gen6_core::text::TextFile;
use gen6_core::fashion::{self, Clothes};
use gen6_core::{skeletal, Bundle, Garc, SdCard, Session};
use gen6_effect::Effect;
use gen6_player::Wardrobe;
use std::collections::HashMap;
use std::rc::Rc;

/// The archive of the files that the cutscenes use, the one of the 3D Trainers of the battles, and the one of the people of the maps.
const DATA_ARCHIVE: usize = 152;
const TRAINERS: usize = 133;
/// The parts of the hero of the maps that the game shows and hides: the Mega Bracelet, the shoes, the goggles, the snorkel, the bare feet.
pub const HERO_PARTS: [&str; 5] = ["sw_parts01", "sw_parts02", "sw_parts03", "sw_parts04", "sw_parts05"];

/// Shows and hides the parts of a hero. The other models do not have these parts.
pub fn show_parts(model: &mut gen6_core::model::Model, shown: [bool; 5]) {
    for mesh in &mut model.meshes {
        if let Some(part) = HERO_PARTS.iter().position(|name| *name == mesh.node) {
            mesh.hidden = !shown[part];
        }
    }
}

const PEOPLE: usize = 21;
/// The models of the Poké Balls of the battles, two for each ball.
const BALLS: usize = 105;
/// The folder of the SD card with the files that the user changed for the cutscenes.
const DATA_FOLDER: &str = "title/data";
/// The archive with the pictures of the frames of the text windows.
const FRAMES: usize = 94;
/// The files of a Trainer: the model, its eyes, the motions of the battles, the ones of the cutscenes, the other ones. The motions that the
/// cutscenes of X and Y play are in the last file.
const FILES_PER_TRAINER: usize = 5;
const EYES_FILE: usize = 1;
const MOTIONS_FILE: usize = 4;

/// An animation of a model: what it does to the bones, and to the materials and the meshes.
pub struct Moving {
    pub bones: Option<skeletal::Animation>,
    pub look: Look,
}

/// A character: a Trainer of the battles, or the player.
pub struct Body {
    pub model: Model,
    pub textures: HashMap<String, Texture>,
    pub motions: Option<Rc<MotionPack>>,
    /// The states of the eyes, then a blink. A person of the maps has only the states.
    pub eyes: Vec<Look>,
}

#[derive(Default)]
pub struct Files {
    models: HashMap<usize, Option<Rc<ModelFile>>>,
    animations: HashMap<usize, Option<Rc<Moving>>>,
    effects: HashMap<usize, Option<Rc<EffectFile>>>,
    cameras: HashMap<usize, Option<Rc<CameraClip>>>,
    packs: HashMap<usize, Option<Rc<MotionPack>>>,
    layouts: HashMap<usize, Option<Rc<Layout>>>,
    balls: HashMap<usize, Option<Rc<ModelFile>>>,
    windows: HashMap<(usize, &'static str), Option<Rc<Layout>>>,
    lights: HashMap<usize, Option<Rc<Lights>>>,
    sets: HashMap<usize, Option<Rc<Vec<Vec<String>>>>>,
    trainers: HashMap<usize, Option<Rc<Body>>>,
    wardrobes: HashMap<(bool, bool), Option<Rc<Wardrobe>>>,
    dressed: HashMap<(bool, bool, Clothes, usize), Option<Rc<Body>>>,
    people: HashMap<usize, Option<Rc<Body>>>,
    /// The models of the people of the maps that a cutscene moves with its own animations.
    people_models: HashMap<usize, Option<Rc<ModelFile>>>,
    texts: HashMap<(bool, usize, usize), Option<Rc<TextFile>>>,
    font: Option<Option<Rc<GameFont>>>,
}

/// Reads something once, and keeps that it could not be read.
fn once<K: std::hash::Hash + Eq + Copy, V>(held: &mut HashMap<K, Option<Rc<V>>>, key: K, read: impl FnOnce() -> Option<V>) -> Option<Rc<V>> {
    held.entry(key).or_insert_with(|| read().map(Rc::new)).clone()
}

pub fn by_name(bytes: &[u8]) -> HashMap<String, Texture> {
    parse_textures(bytes).unwrap_or_default().into_iter().map(|t| (t.name.clone(), t)).collect()
}

/// The parts of a bundle that holds other bundles or files.
pub fn parts(bytes: Vec<u8>) -> Vec<Vec<u8>> {
    Bundle::parse(bytes).map(|bundle| (0..bundle.resource_count()).map(|k| bundle.resource(k).map_or_else(Vec::new, <[u8]>::to_vec)).collect()).unwrap_or_default()
}

fn opened(bytes: Vec<u8>) -> Option<Vec<u8>> {
    if gen6_core::lz::is_compressed(&bytes) { gen6_core::lz::decompress(&bytes).ok() } else { Some(bytes) }
}

impl Files {
    fn data(library: &mut Library, session: &Session, number: usize) -> Option<Vec<u8>> {
        library.cutscene_file(session.sd.as_ref(), number)
    }

    pub fn model(&mut self, library: &mut Library, session: &Session, number: usize) -> Option<Rc<ModelFile>> {
        once(&mut self.models, number, || {
            // A model can have no mesh: its bones only give places to the other objects.
            let bytes = Self::data(library, session, number)?;
            Some(ModelFile { model: parse_model(&bytes).ok()?, textures: by_name(&bytes) })
        })
    }

    /// A Poké Ball of the battles, by the number of its file.
    pub fn ball(&mut self, library: &mut Library, number: usize) -> Option<Rc<ModelFile>> {
        once(&mut self.balls, number, || {
            let bytes = library.archive(BALLS)?.first_file_decompressed(number)?;
            Some(ModelFile { model: parse_model(&bytes).ok()?, textures: by_name(&bytes) })
        })
    }

    /// The model of an object that is a model, a Poké Ball or a person of the maps.
    pub fn model_of(&mut self, library: &mut Library, session: &Session, source: Source) -> Option<Rc<ModelFile>> {
        match source {
            Source::Model(number) => self.model(library, session, number),
            Source::Ball(number) => self.ball(library, number),
            Source::Person(pack) => {
                let body = self.person(library, session, pack)?;
                once(&mut self.people_models, pack, || Some(ModelFile { model: body.model.clone(), textures: body.textures.clone() }))
            }
            _ => None,
        }
    }

    pub fn animation(&mut self, library: &mut Library, session: &Session, number: usize) -> Option<Rc<Moving>> {
        once(&mut self.animations, number, || {
            let bytes = Self::data(library, session, number)?;
            let bones = skeletal::read(&bytes).ok().and_then(|list| list.into_iter().next());
            let mut look = Look::default();
            // A file with only the bones is not an error: the look stays empty.
            let _ = look.add(&bytes);
            Some(Moving { bones, look })
        })
    }

    pub fn effect(&mut self, library: &mut Library, session: &Session, number: usize) -> Option<Rc<EffectFile>> {
        once(&mut self.effects, number, || {
            let effect = Effect::parse(&Self::data(library, session, number)?).ok()?;
            let looks = gen6_effect::looks(&effect);
            Some(EffectFile { effect, looks })
        })
    }

    pub fn camera(&mut self, library: &mut Library, session: &Session, number: usize) -> Option<Rc<CameraClip>> {
        once(&mut self.cameras, number, || CameraClip::parse(&Self::data(library, session, number)?))
    }

    /// The motions of a character of the maps that a cutscene brings.
    pub fn pack(&mut self, library: &mut Library, session: &Session, number: usize) -> Option<Rc<MotionPack>> {
        once(&mut self.packs, number, || MotionPack::parse(&Self::data(library, session, number)?).ok())
    }

    pub fn layout(&mut self, library: &mut Library, session: &Session, number: usize) -> Option<Rc<Layout>> {
        once(&mut self.layouts, number, || Layout::parse(&library.layout_file(session.sd.as_ref(), number)?))
    }

    /// The window of the texts of a screen of the game: an archive, and the end of the name of the layout in its first file.
    pub fn window(&mut self, library: &mut Library, session: &Session, archive: usize, name: &'static str) -> Option<Rc<Layout>> {
        once(&mut self.windows, (archive, name), || {
            let bytes = match session.sd.as_ref().and_then(|sd| sd.read(&format!("layout/{archive}/0.bin"))) {
                Some(bytes) => bytes,
                None => library.archive(archive)?.first_file_decompressed(0)?,
            };
            let mut layout = Layout::parse_named(&bytes, name)?;
            // The pictures of the frame of the window are in the file that all the screens share.
            if let Some(shared) = library.archive(FRAMES).and_then(|archive| archive.first_file_decompressed(0)) {
                layout.add_pictures(&shared);
            }
            Some(layout)
        })
    }

    pub fn lights(&mut self, library: &mut Library, session: &Session, number: usize) -> Option<Rc<Lights>> {
        once(&mut self.lights, number, || Lights::parse(&Self::data(library, session, number)?))
    }

    pub fn light_sets(&mut self, library: &mut Library, session: &Session, number: usize) -> Option<Rc<Vec<Vec<String>>>> {
        once(&mut self.sets, number, || light_sets(&Self::data(library, session, number)?))
    }

    fn trainer_file(library: &mut Library, sd: Option<&SdCard>, file: usize) -> Option<Vec<u8>> {
        if let Some(bytes) = sd.and_then(|sd| sd.read(&format!("trainer/model/{file}.bin"))) {
            return opened(bytes);
        }
        library.archive(TRAINERS)?.first_file_decompressed(file)
    }

    fn motions_of(library: &mut Library, session: &Session, number: usize) -> Option<Rc<MotionPack>> {
        let bytes = Self::trainer_file(library, session.sd.as_ref(), number * FILES_PER_TRAINER + MOTIONS_FILE)?;
        MotionPack::parse(parts(bytes).first()?).ok().map(Rc::new)
    }

    /// A Trainer of the battles, by the number of their model.
    pub fn trainer(&mut self, library: &mut Library, session: &Session, number: usize) -> Option<Rc<Body>> {
        once(&mut self.trainers, number, || {
            let sd = session.sd.as_ref();
            let bytes = Self::trainer_file(library, sd, number * FILES_PER_TRAINER)?;
            let model = parse_model(&bytes).ok()?;
            let eyes = Self::trainer_file(library, sd, number * FILES_PER_TRAINER + EYES_FILE).map(|bytes| {
                let looks = parts(bytes).into_iter().next().map(parts).unwrap_or_default();
                looks
                    .iter()
                    .map(|part| {
                        let mut look = Look::default();
                        let _ = look.add(part);
                        look
                    })
                    .collect()
            });
            Some(Body { model, textures: by_name(&bytes), motions: Self::motions_of(library, session, number), eyes: eyes.unwrap_or_default() })
        })
    }

    /// The player of X and Y in some clothes of the game, with a state of the eyes. In battle clothes, the motions of the cutscenes
    /// come too.
    pub fn player(&mut self, library: &mut Library, session: &Session, boy: bool, battle: bool, clothes: Clothes, eyes: usize) -> Option<Rc<Body>> {
        let wardrobe = once(&mut self.wardrobes, (boy, battle), || Wardrobe::open(session.dump.as_ref()?, session.sd.as_ref(), boy, battle).ok())?;
        once(&mut self.dressed, (boy, battle, clothes, eyes), || {
            let (model, textures) = wardrobe.dress(&fashion::game_outfit(boy, clothes), eyes % wardrobe.expressions()).ok()?;
            let motions = if battle { Self::motions_of(library, session, usize::from(boy)) } else { None };
            Some(Body { model, textures, motions, eyes: Vec::new() })
        })
    }

    /// A person of the maps, by the number of the pack of their model.
    pub fn person(&mut self, library: &mut Library, session: &Session, pack: usize) -> Option<Rc<Body>> {
        once(&mut self.people, pack, || {
            let bytes = match session.sd.as_ref().and_then(|sd| sd.read(&format!("overworld/model/{pack}.bin"))) {
                Some(bytes) => opened(bytes)?,
                None => library.archive(PEOPLE)?.first_file_decompressed(pack)?,
            };
            let parts = parts(bytes);
            let first = parts.first()?;
            // The states of the eyes, 10 frames for each one.
            let eyes = parts.get(2).and_then(|bytes| {
                let mut look = Look::default();
                look.add(bytes).ok()?;
                Some(look)
            });
            Some(Body { model: parse_model(first).ok()?, textures: by_name(first), motions: parts.get(1).and_then(|bytes| MotionPack::parse(bytes).ok()).map(Rc::new), eyes: eyes.into_iter().collect() })
        })
    }

    /// A line of a text file of the game, or of its story, as its characters.
    pub fn line(&mut self, session: &Session, story: bool, language: usize, file: usize, line: usize) -> Option<Vec<u16>> {
        let texts = once(&mut self.texts, (story, language, file), || {
            let path = if story { gen6_core::text::story_sd_path(language, file) } else { gen6_core::text::sd_path(language, file) };
            if let Some(bytes) = session.sd.as_ref().and_then(|sd| sd.read(&path)) {
                return TextFile::from_bytes(&opened(bytes)?).ok();
            }
            let dump = session.dump.as_ref()?;
            let archive = if story { gen6_core::text::story_archive(language) } else { gen6_core::text::LANGUAGES[language].archive };
            TextFile::from_bytes(&Garc::open(&dump.archive(archive)).ok()?.first_file_decompressed(file)?).ok()
        })?;
        texts.line(line).map(<[u16]>::to_vec)
    }

    pub fn font(&mut self, session: &Session) -> Option<Rc<GameFont>> {
        self.font.get_or_insert_with(|| session.dump.as_ref().and_then(|dump| GameFont::open(dump).ok()).map(Rc::new)).clone()
    }
}

impl Library {
    /// A layout that the cutscenes use (a bundle of the archive 152): the file of the SD card that the user changed, else the one of the game.
    pub fn layout_file(&mut self, sd: Option<&SdCard>, number: usize) -> Option<Vec<u8>> {
        if let Some(bytes) = sd.and_then(|sd| sd.read(&format!("layout/{DATA_ARCHIVE}/{number}.bin"))) {
            return Some(bytes);
        }
        self.archive(DATA_ARCHIVE)?.first_file(number).map(<[u8]>::to_vec)
    }

    /// A file that the cutscenes use (the archive 152): the file of the SD card that the user changed, else the one of the game.
    pub fn cutscene_file(&mut self, sd: Option<&SdCard>, number: usize) -> Option<Vec<u8>> {
        if let Some(bytes) = sd.and_then(|sd| sd.read(&format!("{DATA_FOLDER}/{number}.bin"))) {
            return opened(bytes);
        }
        self.archive(DATA_ARCHIVE)?.first_file_decompressed(number)
    }
}
