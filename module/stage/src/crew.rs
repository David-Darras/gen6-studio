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

//! The characters of a map, drawn as the game draws them: their motions, their faces, the shadows of their feet and the marks above their
//! heads. The picture has no place behind them: another page puts it over the map, with the distance of each pixel.

use crate::clip::CameraClip;
use crate::cutscene::{draw_models, Dressed, Owner};
use crate::files::{parts, Body, Files};
use crate::math::{self, V3};
use crate::raster::Canvas;
use crate::Library;
use gen6_core::animation::Look;
use gen6_core::fashion::Clothes;
use gen6_core::model::{parse_model, Model};
use gen6_core::motion::MotionPack;
use gen6_core::posing::{posed, posed_by_values, posed_worlds, rest_worlds, Affine};
use gen6_core::{skeletal, Session};
use gen6_effect::View;
use std::collections::HashMap;
use std::rc::Rc;

/// The archive with the models that every map uses, the one of the special motions, the one of the sounds of the motions, and the one of the
/// shakes of the camera.
const COMMON: usize = 64;
const SPECIAL_MOTIONS: usize = 169;
const MOTION_SOUNDS: usize = 176;
const SHAKES: usize = 180;
const SHAKE_NAMES: &[&str] = &["common_s", "common_m", "common_l", "common_loop_s", "common_loop_l", "common_loop_handheld"];
/// The bones that the marks and the shadows follow.
const HEAD: &str = "loc_head";
const FEET: &[&str] = &["LFoot", "RFoot"];
/// How high the mark is for a character without this bone.
const HEAD_HEIGHT: f32 = 36.0;
/// The shadow of a foot: the height of the bone when the foot is on the ground, and the height where the shadow is the smallest.
const FOOT_ON_GROUND: f32 = 1.4;
const FOOT_HIGH: f32 = 5.0;
/// The most models in the first part of a file of special motions.
const SPECIAL_MODELS: usize = 8;
/// The frames between two states of the eyes, and the ones of a blink.
const EYE_STATE: f32 = 10.0;
const BLINK: f32 = 2.0;
const EYES_CLOSED: i32 = 1;

/// A mark above a head.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MarkKind {
    Exclamation,
    Question,
    Tear,
}

impl MarkKind {
    /// The parts of the file of the common models: the model and its animation.
    fn parts(self) -> (usize, usize) {
        match (gen6_core::game::Game::current().is_x_y(), self) {
            (true, MarkKind::Exclamation) => (26, 27),
            (true, MarkKind::Question) => (30, 31),
            (false, MarkKind::Exclamation) => (32, 33),
            (false, MarkKind::Question) => (36, 37),
            (_, MarkKind::Tear) => (17, 18),
        }
    }
}

/// Who a character is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Who {
    /// A person of the maps, by the number of the pack of their model.
    Person(usize),
    /// The player: true for the boy.
    Player(bool),
}

impl Who {
    /// The pack with the motions of the character.
    fn pack(self) -> usize {
        match (self, gen6_core::game::Game::current().is_x_y()) {
            (Who::Person(pack), _) => pack,
            (Who::Player(boy), true) => if boy { 1 } else { 2 },
            (Who::Player(boy), false) => if boy { 172 } else { 171 },
        }
    }
}

/// A character of the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Character {
    pub who: Who,
    /// The feet, in units of the world.
    pub place: V3,
    /// The height of the ground under them.
    pub ground: f32,
    /// The angle, in degrees: 0 looks down.
    pub turn: f32,
    /// The file of special motions, or `None` for the motions of the character.
    pub special: Option<usize>,
    pub motion: usize,
    pub frame: f32,
    pub repeat: bool,
    pub face: i32,
    pub mark: Option<(MarkKind, f32)>,
    pub shadow: bool,
}

/// A picture with an opacity and the distance of each pixel along the look of the camera (`f32::MAX` where nothing is).
pub struct Layer {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
    pub depth: Vec<f32>,
}

/// A model with an animation of its bones and one of its look.
struct Common {
    model: Model,
    textures: HashMap<String, gen6_core::model::Texture>,
    bones: Option<skeletal::Animation>,
    look: Look,
}

/// The motions of a file of special motions: the models and the motions of each one. A script gives the place of the motion in the pack.
struct Special {
    models: Vec<(usize, Rc<MotionPack>)>,
}

/// The sounds of a motion: the frames of all, then the frame and the sound of each one.
type MotionSounds = Vec<(u32, Vec<(u32, u32)>)>;

/// The characters and their files, each one read once.
#[derive(Default)]
pub struct Crew {
    library: Library,
    files: Files,
    common: Option<Vec<Vec<u8>>>,
    marks: HashMap<MarkKind, Option<Rc<Common>>>,
    foot: Option<Option<Rc<Common>>>,
    special: HashMap<usize, Option<Rc<Special>>>,
    shakes: HashMap<usize, Option<Rc<CameraClip>>>,
    sounds: Option<MotionSounds>,
}

fn word(bytes: &[u8], at: usize) -> Option<u32> {
    bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

impl Crew {
    fn common_part(&mut self, number: usize) -> Option<Vec<u8>> {
        let library = &mut self.library;
        self.common.get_or_insert_with(|| library.archive(COMMON).and_then(|garc| garc.first_file_decompressed(0)).map(parts).unwrap_or_default()).get(number).cloned()
    }

    fn read_common(&mut self, model: usize, animations: &[usize]) -> Option<Common> {
        let bytes = self.common_part(model)?;
        let mut look = Look::default();
        let mut bones = None;
        for &animation in animations {
            let Some(part) = self.common_part(animation) else { continue };
            bones = bones.or_else(|| skeletal::read(&part).ok().and_then(|list| list.into_iter().next()));
            // A file with only the bones is not an error.
            let _ = look.add(&part);
        }
        Some(Common { model: parse_model(&bytes).ok()?, textures: crate::files::by_name(&bytes), bones, look })
    }

    fn mark(&mut self, kind: MarkKind) -> Option<Rc<Common>> {
        if !self.marks.contains_key(&kind) {
            let (model, animation) = kind.parts();
            let read = self.read_common(model, &[animation]).map(Rc::new);
            self.marks.insert(kind, read);
        }
        self.marks[&kind].clone()
    }

    fn foot(&mut self) -> Option<Rc<Common>> {
        if self.foot.is_none() {
            let (model, look, bones) = if gen6_core::game::Game::current().is_x_y() { (165, 164, 166) } else { (144, 143, 145) };
            self.foot = Some(self.read_common(model, &[look, bones]).map(Rc::new));
        }
        self.foot.clone().flatten()
    }

    fn special(&mut self, file: usize) -> Option<Rc<Special>> {
        let library = &mut self.library;
        self.special
            .entry(file)
            .or_insert_with(|| {
                let parts = parts(library.archive(SPECIAL_MOTIONS)?.first_file_decompressed(file)?);
                let head = parts.first()?;
                let count = usize::from(*head.first()?).min(SPECIAL_MODELS);
                let models = (0..count)
                    .filter_map(|place| Some((word(head, 4 + 4 * place)? as usize, Rc::new(MotionPack::parse(parts.get(1 + place)?).ok()?))))
                    .collect();
                Some(Rc::new(Special { models }))
            })
            .clone()
    }

    fn body(&mut self, session: &Session, who: Who, eyes: usize) -> Option<Rc<Body>> {
        match who {
            // The model of the player in the packs of X and Y is empty: the player wears their clothes.
            Who::Player(boy) if gen6_core::game::Game::current().is_x_y() => self.files.player(&mut self.library, session, boy, false, Clothes::Start, eyes),
            _ => self.files.person(&mut self.library, session, who.pack()),
        }
    }

    /// The pack and the number of a motion of a character.
    fn motion(&mut self, session: &Session, who: Who, special: Option<usize>, number: usize) -> Option<(Rc<MotionPack>, usize)> {
        if let Some(file) = special {
            let file = self.special(file)?;
            let (_, pack) = file.models.iter().find(|model| model.0 == who.pack())?;
            return pack.has(number).then(|| (pack.clone(), number));
        }
        let pack = self.files.person(&mut self.library, session, who.pack())?.motions.clone()?;
        pack.has(number).then_some((pack, number))
    }

    /// Takes the folders of a session: everything is read again when they change.
    pub fn use_session(&mut self, session: &Session) {
        if self.library.use_session(session) {
            let library = std::mem::take(&mut self.library);
            *self = Crew { library, ..Crew::default() };
        }
    }

    /// The frames of a motion of a character.
    pub fn frames(&mut self, session: &Session, who: Who, special: Option<usize>, number: usize) -> Option<f32> {
        let (pack, number) = self.motion(session, who, special, number)?;
        pack.motion(number).ok().map(|motion| f32::from(motion.frames))
    }

    /// The frames that a mark stays.
    pub fn mark_frames(&mut self, kind: MarkKind) -> Option<f32> {
        self.mark(kind)?.bones.as_ref().map(|bones| bones.frames)
    }

    /// The sounds that go with a motion, by their number: the frame and the sound of each one, then the frames of all.
    pub fn motion_sounds(&mut self, number: usize) -> Option<(Vec<(u32, u32)>, u32)> {
        const ENTRY: usize = 84;
        let library = &mut self.library;
        let all = self.sounds.get_or_insert_with(|| {
            let Some(bytes) = library.archive(MOTION_SOUNDS).and_then(|garc| garc.first_file_decompressed(0)).and_then(|bytes| parts(bytes).into_iter().nth(1)) else { return Vec::new() };
            let count = word(&bytes, 0).unwrap_or(0) as usize;
            // An entry: the frames, 8 sounds, 16 frames, and for each of these frames the place of its sound, from 1.
            bytes
                .get(4..)
                .unwrap_or_default()
                .chunks_exact(ENTRY)
                .take(count)
                .map(|entry| {
                    let keys = (0..16).filter_map(|key| {
                        let frame = u32::from(u16::from_le_bytes([entry[36 + 2 * key], entry[37 + 2 * key]]));
                        let sound = word(entry, 4 * usize::from(entry[68 + key])).filter(|_| (1..=8).contains(&entry[68 + key]))?;
                        (sound != u32::MAX).then_some((frame, sound))
                    });
                    (word(entry, 0).unwrap_or(0), keys.collect())
                })
                .collect()
        });
        all.get(number).map(|(frames, sounds)| (sounds.clone(), *frames))
    }

    /// The shake of a camera: its place, and the way of its look and of its top, for the camera that looks along the axis -z. Its frames
    /// come first.
    pub fn shake(&mut self, kind: usize) -> Option<Rc<CameraClip>> {
        let library = &mut self.library;
        self.shakes
            .entry(kind)
            .or_insert_with(|| {
                let name = SHAKE_NAMES.get(kind)?;
                let parts = parts(library.archive(SHAKES)?.first_file_decompressed(0)?);
                parts.iter().find_map(|part| CameraClip::parse_named(part, name)).map(Rc::new)
            })
            .clone()
    }

    fn dressed(&mut self, session: &Session, one: &Character, now: f32) -> Option<(Dressed, Vec<Affine>)> {
        let blinks = one.face == 0 && blinks(now, one.who.pack());
        let state = if blinks { EYES_CLOSED } else { one.face };
        let body = self.body(session, one.who, usize::from(state == EYES_CLOSED || state == 2))?;
        let playing = self.motion(session, one.who, one.special, one.motion).or_else(|| self.motion(session, one.who, None, 0));
        let (mut model, worlds) = match playing.as_ref().and_then(|(pack, number)| Some((pack, pack.motion(*number).ok()?))) {
            Some((pack, motion)) => {
                let last = (f32::from(motion.frames) - 1.0).max(0.0);
                let frame = if one.repeat && last > 0.0 { one.frame.rem_euclid(last) } else { one.frame.min(last) };
                let pose = motion.pose(pack.joints.len(), frame);
                (posed(&body.model, pack, &pose), posed_worlds(&body.model, pack, &pose))
            }
            None => (body.model.clone(), rest_worlds(&body.model.bones)),
        };
        if let Some(eyes) = body.eyes.first() {
            eyes.apply(&mut model, state.max(0) as f32 * EYE_STATE);
        }
        if !gen6_core::game::Game::current().is_x_y() {
            // The hero has the Mega Bracelet and the shoes. The goggles and the snorkel are for the desert and for the water.
            crate::files::show_parts(&mut model, [true, true, false, false, false]);
        }
        let matrix = math::matrix(one.place, [0.0, one.turn.to_radians(), 0.0], [1.0; 3]);
        Some((Dressed::plain(Owner::Body(body), model, matrix), worlds))
    }

    /// The characters that a camera sees. `now` is the frame of the scene: the eyes blink with it.
    pub fn draw(&mut self, session: &Session, view: &View, (width, height): (usize, usize), characters: &[Character], now: f32) -> Layer {
        let mut people = Vec::new();
        let mut shadows = Vec::new();
        let mut marks = Vec::new();
        for one in characters {
            let Some((dressed, worlds)) = self.dressed(session, one, now) else { continue };
            let bone = |name: &str| dressed.model.bones.iter().position(|bone| bone.name == name).and_then(|at| worlds.get(at)).map(|world| dressed.matrix.then(world));
            if one.shadow {
                if let Some(foot) = self.foot() {
                    for matrix in FEET.iter().filter_map(|name| bone(name)) {
                        let (place, way) = (matrix.point([0.0; 3]), matrix.direction([1.0, 0.0, 0.0]));
                        let last = foot.bones.as_ref().map_or(foot.look.length, |bones| bones.frames);
                        let frame = ((place[1] - one.ground - FOOT_ON_GROUND) * last / FOOT_HIGH).clamp(0.0, last);
                        shadows.push(foot.dressed(frame, math::matrix([place[0], one.ground, place[2]], [0.0, way[0].atan2(way[2]), 0.0], [1.0; 3])));
                    }
                }
            }
            if let Some((kind, frame)) = one.mark {
                if let Some(mark) = self.mark(kind) {
                    let head = bone(HEAD).map_or_else(|| math::add(one.place, [0.0, HEAD_HEIGHT, 0.0]), |matrix| matrix.point([0.0; 3]));
                    // The marks look at the camera; the tear goes with the character.
                    let turn = if kind == MarkKind::Tear { [0.0, one.turn.to_radians(), 0.0] } else { [-(-view.forward[1]).clamp(-1.0, 1.0).asin(), (-view.forward[0]).atan2(-view.forward[2]), 0.0] };
                    marks.push(mark.dressed(frame, math::matrix(head, turn, [1.0; 3])));
                }
            }
            people.push(dressed);
        }
        let grounds: Vec<f32> = characters.iter().map(|one| one.ground).collect();
        let mut layer = over_nothing(view, (width, height), &[&shadows, &people]);
        fill_depths(&mut layer, view, &grounds);
        if !marks.is_empty() {
            let above = over_nothing(view, (width, height), &[&marks]);
            for (at, pixel) in above.rgba.chunks_exact(4).enumerate().filter(|(_, pixel)| pixel[3] > 0) {
                mix_over(&mut layer.rgba[4 * at..4 * at + 4], pixel);
                // The marks are in front of everything.
                layer.depth[at] = view.near;
            }
        }
        layer
    }
}

impl Common {
    fn dressed(&self, frame: f32, matrix: Affine) -> Dressed {
        let mut model = match &self.bones {
            Some(bones) => posed_by_values(&self.model, &bones.values(&self.model.bones, frame)),
            None => self.model.clone(),
        };
        self.look.apply(&mut model, frame);
        Dressed::plain(Owner::Pictures(self.textures.clone()), model, matrix)
    }
}

/// True when the eyes are closed for a moment. The game waits 60 to 120 frames at random: here the time depends on the character.
fn blinks(now: f32, seed: usize) -> bool {
    let every = 62.0 + (seed * 37 % 60) as f32;
    (now + (seed * 53 % 97) as f32) % every < BLINK
}

/// Draws groups of models with nothing behind them. The same picture over black and over white gives the opacity of each pixel.
fn over_nothing(view: &View, (width, height): (usize, usize), groups: &[&[Dressed]]) -> Layer {
    let over = |value: f32| {
        let mut canvas = Canvas::new(width, height);
        canvas.color.fill([value; 3]);
        for group in groups {
            draw_models(&mut canvas, view, &group.iter().collect::<Vec<_>>(), None);
        }
        canvas
    };
    let (black, white) = (over(0.0), over(255.0));
    let mut rgba = Vec::with_capacity(width * height * 4);
    for (dark, light) in black.color.iter().zip(&white.color) {
        let left = (0..3).map(|k| light[k] - dark[k]).fold(0.0f32, f32::max) / 255.0;
        let opacity = (1.0 - left).clamp(0.0, 1.0);
        rgba.extend(dark.map(|v| if opacity > 0.0 { (v / opacity).clamp(0.0, 255.0) as u8 } else { 0 }));
        rgba.push((opacity * 255.0).round() as u8);
    }
    Layer { width, height, rgba, depth: black.depth }
}

fn mix_over(below: &mut [u8], above: &[u8]) {
    let (top, bottom) = (f32::from(above[3]) / 255.0, f32::from(below[3]) / 255.0);
    let all = top + bottom * (1.0 - top);
    for k in 0..3 {
        below[k] = ((f32::from(above[k]) * top + f32::from(below[k]) * bottom * (1.0 - top)) / all.max(1e-3)) as u8;
    }
    below[3] = (all * 255.0) as u8;
}

/// The pixels of a line around a model and of a shadow have no distance of their own: they take the one next to them, or the one of the
/// ground.
fn fill_depths(layer: &mut Layer, view: &View, grounds: &[f32]) {
    let (width, height) = (layer.width, layer.height);
    let known = layer.depth.clone();
    let focal = view.focal * height as f32;
    for y in 0..height {
        for x in 0..width {
            let at = y * width + x;
            if layer.rgba[4 * at + 3] == 0 {
                layer.depth[at] = f32::MAX;
                continue;
            }
            let (sx, sy) = ((x as f32 + 0.5 - width as f32 / 2.0) / focal, (height as f32 / 2.0 - y as f32 - 0.5) / focal);
            let down = sx * view.right[1] + sy * view.up[1] + view.forward[1];
            // The distances along the look are the ones of the ray that goes one unit away.
            let ground = grounds.iter().filter(|_| down < -1e-4).map(|height| (height - view.eye[1]) / down).filter(|distance| *distance > view.near).fold(f32::MAX, f32::min);
            if known[at] == f32::MAX {
                let beside = [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)].into_iter().filter_map(|(dx, dy)| {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    (nx >= 0 && ny >= 0 && nx < width as i32 && ny < height as i32).then(|| known[ny as usize * width + nx as usize])
                });
                let near = beside.fold(f32::MAX, f32::min);
                layer.depth[at] = if near < f32::MAX { near } else { ground };
            }
            // The feet and their shadows touch the ground: they stay a little above it.
            if layer.depth[at] < f32::MAX {
                layer.depth[at] -= 0.004 * layer.depth[at] + 0.6;
            }
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use gen6_core::Dump;

    fn session() -> Option<Session> {
        let dump = Dump::open(&std::env::var("GEN6_DUMP").ok()?).unwrap();
        Some(Session { dump: Some(dump), ..Session::default() })
    }

    #[test]
    fn the_files_of_the_characters_are_read() {
        let Some(session) = session() else { return };
        let mut crew = Crew::default();
        crew.use_session(&session);
        // Only X and Y have the tear.
        let tear = gen6_core::game::Game::current().is_x_y().then_some(MarkKind::Tear);
        for kind in [MarkKind::Exclamation, MarkKind::Question].into_iter().chain(tear) {
            assert!(crew.mark_frames(kind).is_some_and(|frames| frames > 5.0), "{kind:?}");
        }
        assert!(crew.foot().is_some());
        for kind in 0..SHAKE_NAMES.len() {
            let clip = crew.shake(kind).unwrap_or_else(|| panic!("the shake {kind}"));
            assert!(clip.frames > 1.0);
        }
        let (sounds, frames) = crew.motion_sounds(31).unwrap();
        assert!(!sounds.is_empty() && frames > 0, "{sounds:?} {frames}");
        let count = crew.library.archive(SPECIAL_MOTIONS).unwrap().file_count();
        for file in 0..count {
            let special = crew.special(file).unwrap_or_else(|| panic!("the special motions {file}"));
            assert!(special.models.iter().all(|(_, pack)| (0..16).any(|motion| pack.has(motion))), "the special motions {file}");
        }
    }

    /// With the dump: a foot of a character that stands is on the ground. The motions of some characters give the place of the feet.
    #[test]
    fn the_feet_reach_the_ground() {
        let Some(session) = session() else { return };
        let mut crew = Crew::default();
        crew.use_session(&session);
        for who in [Who::Player(true), Who::Player(false), Who::Person(45)] {
            for (motion, frame) in [(0, 0.0), (2, 0.0), (2, 7.0)] {
                let one = Character { who, place: [0.0; 3], ground: 0.0, turn: 0.0, special: None, motion, frame, repeat: true, face: 0, mark: None, shadow: true };
                let (dressed, worlds) = crew.dressed(&session, &one, 0.0).unwrap();
                let feet = dressed.model.bones.iter().zip(&worlds).filter(|(bone, _)| FEET.contains(&bone.name.as_str())).map(|(_, world)| world.point([0.0; 3])[1]);
                let low = feet.fold(f32::MAX, f32::min);
                assert!((1.2..1.9).contains(&low), "{who:?}, motion {motion}, frame {frame}: {low}");
            }
        }
    }

    /// With the dump: some characters, their shadows and a mark. The picture goes to the folder of `CREW_OUT`.
    #[test]
    fn the_characters_are_drawn() {
        let Some(session) = session() else { return };
        let mut crew = Crew::default();
        crew.use_session(&session);
        let view = crate::play::view_of(([0.0, 90.0, 130.0], [0.0, 20.0, 0.0], [0.0, 1.0, 0.0], 30.0, 4.0, 60_000.0));
        let one = |who, x: f32, motion, frame, mark| Character { who, place: [x, 0.0, 0.0], ground: 0.0, turn: 0.0, special: None, motion, frame, repeat: true, face: 0, mark, shadow: true };
        let people = [one(Who::Player(true), -40.0, 0, 0.0, None), one(Who::Player(false), -14.0, 2, 3.0, Some((MarkKind::Exclamation, 8.0))), one(Who::Person(171), 14.0, 2, 1.0, None), one(Who::Person(if gen6_core::game::Game::current().is_x_y() { 45 } else { 172 }), 40.0, 0, 0.0, Some((MarkKind::Question, 8.0)))];
        let began = std::time::Instant::now();
        let layer = crew.draw(&session, &view, (800, 480), &people, 10.0);
        let first = began.elapsed();
        let began = std::time::Instant::now();
        crew.draw(&session, &view, (800, 480), &people, 11.0);
        println!("the first picture {first:?}, the next one {:?}", began.elapsed());
        let shown = layer.rgba.chunks_exact(4).filter(|p| p[3] > 200).count();
        assert!(shown > 4000, "{shown}");
        assert!(layer.rgba.chunks_exact(4).zip(&layer.depth).all(|(p, depth)| (p[3] == 0) == (*depth == f32::MAX)));
        if let Ok(folder) = std::env::var("CREW_OUT") {
            let mut picture = vec![0u8; layer.rgba.len()];
            for (out, pixel) in picture.chunks_exact_mut(4).zip(layer.rgba.chunks_exact(4)) {
                let part = f32::from(pixel[3]) / 255.0;
                for k in 0..3 {
                    out[k] = (f32::from(pixel[k]) * part + [120.0, 170.0, 110.0][k] * (1.0 - part)) as u8;
                }
                out[3] = 255;
            }
            image::save_buffer(format!("{folder}/crew_{}.png", session.dump.as_ref().unwrap().game().name().replace(' ', "_")), &picture, 800, 480, image::ColorType::Rgba8).unwrap();
        }
    }
}
