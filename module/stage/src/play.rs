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

//! What a cutscene does, frame after frame: the steps of the file run as the game runs them, and the state says what is on the screen.
//!
//! The game plays 30 frames in a second. At each frame it takes the steps in the order of the file, up to the first one that starts later. A
//! step enters at its first frame, runs until its last one, then leaves:
//!
//! - a step that shows something takes it away when it leaves. When its two frames are the same, it stays until the end of the cutscene
//!   (X and Y); the files of Omega Ruby and Alpha Sapphire say it with a value;
//! - an animation starts at the first frame and goes on after the step: only another animation of the same kind takes its place;
//! - a move goes in a straight line from the place of now, and arrives at the last frame;
//! - a step that follows something works while it runs, then the object stays where it is.
//!
//! The places depend on the frames before, so the state is made again from the start when the user goes back.

use crate::assets::{Choice, Library};
use crate::files::{Body, Files};
use crate::layout::PaneChange;
use crate::math::{self, V3};
use crate::sim::motions;
use gen6_core::fashion::Clothes;
use gen6_core::game::Game;
use gen6_core::motion::Pose;
use gen6_core::posing::{posed_worlds, posed_worlds_by_values, rest_worlds, Affine};
use gen6_core::Session;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

/// The frames of a cutscene in a second.
pub const FRAMES_PER_SECOND: f32 = 30.0;

/// The types of the steps (see `gen6_core::sequence_commands`).
pub mod kinds {
    pub const MODEL: u16 = 1;
    pub const MODEL_MATERIALS: u16 = 2;
    pub const BALL: u16 = 3;
    pub const GIVEN_BALL: u16 = 4;
    pub const MODEL_COLORS: u16 = 6;
    pub const MODEL_SHADER: u16 = 9;
    pub const MODEL_PLACE: u16 = 10;
    pub const MODEL_MOVE: u16 = 11;
    pub const MODEL_TURN: u16 = 13;
    pub const MODEL_SIZE: u16 = 14;
    pub const MODEL_VISIBLE: u16 = 15;
    pub const MODEL_FOLLOW: u16 = 16;
    pub const HERO_PARTS: u16 = 18;
    pub const POKEMON_GIVEN: u16 = 20;
    pub const POKEMON: u16 = 21;
    pub const POKEMON_FILE: u16 = 22;
    pub const POKEMON_WITH_FILE: u16 = 23;
    pub const POKEMON_PLACE: u16 = 24;
    pub const POKEMON_MOVE: u16 = 25;
    pub const POKEMON_TURN: u16 = 27;
    pub const POKEMON_SIZE: u16 = 28;
    pub const POKEMON_HEIGHT: u16 = 29;
    pub const POKEMON_VISIBLE: u16 = 30;
    pub const POKEMON_COLOR: u16 = 31;
    pub const POKEMON_COLORS: u16 = 32;
    pub const POKEMON_MOTION: u16 = 33;
    pub const POKEMON_FILES: u16 = 34;
    pub const POKEMON_FOLLOW: u16 = 36;
    pub const POKEMON_FRAME: u16 = 37;
    pub const POKEMON_FRAME_SIZES: u16 = 38;
    pub const POKEMON_FRAME_PLACES: u16 = 39;
    pub const FRAME_FOLLOW: u16 = 40;
    pub const FRAME_TURN: u16 = 41;
    pub const POKEMON_PATH: u16 = 42;
    pub const POKEMON_STOP: u16 = 43;
    pub const FRAME_CHANGE: u16 = 45;
    pub const PERSON: u16 = 48;
    pub const PERSON_MOTION: u16 = 49;
    pub const PERSON_FACE: u16 = 50;
    pub const PERSON_PLACE: u16 = 51;
    pub const PERSON_MOVE: u16 = 52;
    pub const PERSON_TURN: u16 = 54;
    pub const PERSON_VISIBLE: u16 = 55;
    pub const PERSON_FOLLOW: u16 = 56;
    pub const TRAINER: u16 = 58;
    pub const TRAINER_PLAYER: u16 = 59;
    pub const TRAINER_RIVAL: u16 = 60;
    pub const TRAINER_MOTION: u16 = 61;
    pub const TRAINER_FACE: u16 = 62;
    pub const TRAINER_PLACE: u16 = 63;
    pub const TRAINER_MOVE: u16 = 64;
    pub const TRAINER_TURN: u16 = 66;
    pub const TRAINER_VISIBLE: u16 = 67;
    pub const TRAINER_FOLLOW: u16 = 68;
    pub const TRAINER_LIGHT: u16 = 69;
    pub const PARTICLES: u16 = 71;
    pub const PARTICLES_PLACE: u16 = 72;
    pub const PARTICLES_MOVE: u16 = 73;
    pub const PARTICLES_TURN: u16 = 75;
    pub const PARTICLES_SIZE: u16 = 76;
    pub const PARTICLES_VISIBLE: u16 = 77;
    pub const PARTICLES_FOLLOW: u16 = 78;
    pub const PARTICLES_STOP: u16 = 79;
    pub const CAMERA: u16 = 81;
    pub const CAMERA_PLACE: u16 = 82;
    pub const CAMERA_MOVE: u16 = 83;
    pub const LIGHTS: u16 = 85;
    pub const LIGHT_ANIMATION: u16 = 86;
    pub const LAYOUT: u16 = 89;
    pub const PANE_PLACE: u16 = 90;
    pub const PANE_MOVE: u16 = 91;
    pub const PANE_SIZE: u16 = 92;
    pub const PANE_ALPHA: u16 = 93;
    pub const PANE_VISIBLE: u16 = 94;
    pub const PANE_ANIMATION: u16 = 95;
    pub const PANE_TEXT: u16 = 97;
    pub const PANE_GIVEN_TEXT: u16 = 98;
    pub const FADE_OUT: u16 = 101;
    pub const FADE_IN: u16 = 102;
    pub const FADE_IN_FROM: u16 = 103;
    pub const WAIT_BUTTON: u16 = 104;
    pub const BLUR: u16 = 137;
    pub const BLUR_CAMERA: u16 = 138;
    pub const GLOW: u16 = 139;
    pub const SKY: u16 = 146;
    pub const SAY: u16 = 148;
}

/// A step of a cutscene.
#[derive(Clone, Debug)]
pub struct Step {
    pub start: i32,
    pub end: i32,
    pub group: u16,
    pub condition: u16,
    pub kind: u16,
    pub data: Vec<u8>,
}

impl Step {
    /// The number at a place, counted in numbers. A value that the files of X and Y do not have is 0.
    pub fn int(&self, place: usize) -> i32 {
        self.data.get(4 * place..4 * place + 4).map_or(0, |b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn float(&self, place: usize) -> f32 {
        f32::from_bits(self.int(place) as u32)
    }

    pub fn vector(&self, place: usize) -> V3 {
        [self.float(place), self.float(place + 1), self.float(place + 2)]
    }

    /// The text that starts at a place, counted in numbers.
    pub fn text(&self, place: usize) -> &str {
        let tail = self.data.get(4 * place..).unwrap_or(&[]);
        std::str::from_utf8(&tail[..tail.iter().position(|&b| b == 0).unwrap_or(tail.len())]).unwrap_or("")
    }

    fn has(&self, place: usize) -> bool {
        self.data.len() >= 4 * place + 4
    }

    fn file(&self, place: usize) -> usize {
        self.int(place).max(0) as usize
    }
}

/// What the game gives to a cutscene when it starts it, and what decides the conditions of the steps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Given {
    /// 1 the day, 2 the evening, 3 the night.
    pub time: u16,
    /// The language, as the condition of a step: 4 to 10.
    pub language: u16,
    /// True when the player is the boy.
    pub boy: bool,
    /// The Pokémon that the game gives: the one that evolves, the ones that are traded...
    pub pokemon: [Choice; 2],
    /// The clothes that the player wears, in X and Y.
    pub clothes: Clothes,
    /// The camera of the start, before the first step of the camera.
    pub camera: [V3; 2],
}

impl Default for Given {
    fn default() -> Self {
        Given { time: 1, language: 5, boy: true, pokemon: [Choice::new(25), Choice::new(26)], clothes: Clothes::Start, camera: [[0.0, 0.0, 800.0], [0.0; 3]] }
    }
}

impl Given {
    pub fn plays(&self, condition: u16) -> bool {
        match condition {
            0 => true,
            1..=3 => condition == self.time,
            4..=10 => condition == self.language,
            11 => self.boy,
            12 => !self.boy,
            _ => false,
        }
    }
}

/// The families of the objects: a group holds one object of each family.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    Model,
    Pokemon,
    Trainer,
    Person,
    Particles,
}

/// Where an object comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    Model(usize),
    Ball(usize),
    Pokemon(Choice),
    Trainer(usize),
    /// A character of the player, in their clothes: the boy or the girl, for the battles or for the maps.
    Player { boy: bool, battle: bool, clothes: Clothes },
    /// The player in a cutscene of Omega Ruby and Alpha Sapphire: a pack of the people of the maps.
    Person(usize),
    Particles { file: usize, screen: bool },
}

/// An animation that plays: its file, the frame of its start and if it starts again at its end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Playing {
    pub file: usize,
    pub since: i32,
    pub repeat: bool,
}

/// A motion of a Pokémon or of a character. `file` is a file of the cutscene, when the motion is not one of the object itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    pub number: usize,
    pub file: Option<usize>,
    pub since: i32,
    pub repeat: bool,
}

/// The rectangle of the top screen where a Pokémon is shown, with its own camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub size: [f32; 2],
    pub centre: [f32; 2],
    /// How far the camera turned around the Pokémon, in radians.
    pub turn: f32,
}

/// An object of the scene.
#[derive(Clone, Debug)]
pub struct Thing {
    pub family: Family,
    pub source: Source,
    /// The group of the drawing: what is drawn first, in the middle, last... (-1 the usual one).
    pub layer: i32,
    pub visible: bool,
    pub place: V3,
    /// The angles, in radians.
    pub turn: V3,
    /// The axes of the object, when it follows a bone.
    pub axes: Option<[[f32; 3]; 3]>,
    pub size: V3,
    pub born: i32,
    /// The animations of a model: the colors, the materials, the bones, the shader.
    pub animations: [Option<Playing>; 4],
    pub motion: Option<Motion>,
    /// The mouth and the eyes of a character: the number of the part motion and the frame of its start.
    pub face: [(i32, i32); 2],
    /// The animation of the eyes of a person of the maps.
    pub eyes: Option<Playing>,
    /// The color over a Pokémon and its strength, from 0 to 1.
    pub tint: (V3, f32),
    /// The color of the light of a Trainer.
    pub light: Option<V3>,
    pub frame: Option<Frame>,
    /// True when a Pokémon has the size of its model, not the one of the battles.
    pub own_size: bool,
    /// The parts of the hero of the maps that are shown (see `files::HERO_PARTS`).
    pub parts: [bool; 5],
    /// The frame where the particles stopped to be born.
    pub stopped: Option<i32>,
    /// The step that shows the object.
    step: usize,
}

impl Thing {
    /// From the space of the object to the scene.
    pub fn matrix(&self) -> Affine {
        match self.axes {
            Some(axes) => Affine::new(self.place, axes, self.size),
            None => math::matrix(self.place, self.turn, self.size),
        }
    }
}

/// A hero comes in a cutscene with only the shoes.
const START_PARTS: [bool; 5] = [false, true, false, false, false];

/// The camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Camera {
    /// The camera that the game puts before the cutscene.
    Start,
    File { file: usize, since: i32, repeat: bool },
    /// The camera after a step moved it.
    Moved { place: V3, target: V3, up: V3, angle: f32, near: f32, far: f32 },
}

/// The number of the layout that no step shows: the window of the screen that plays the cutscene.
pub const OWN_WINDOW: usize = usize::MAX;

/// A layout on the screen.
#[derive(Clone, Debug)]
pub struct Shown {
    pub file: usize,
    pub visible: bool,
    /// The animations that play, by their number, with the frame of their start, in the order of the starts.
    pub animations: Vec<(usize, i32)>,
    pub changes: BTreeMap<usize, PaneChange>,
    /// The texts that the cutscene puts on the panes: the pane, and the line of the texts of the cutscene or the given text.
    pub texts: BTreeMap<usize, Words>,
}

/// A text of the cutscene (a line of its file), or one that the game gives to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Words {
    Line(usize),
    Given(usize),
}

/// The curtain of a screen: its color (white or black) and its strength.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Curtain {
    pub black: bool,
    pub strength: f32,
}

/// The blur of what is not at the distance of the look: the f-number, the angle and the distance.
pub type Blur = [f32; 3];

/// The glow of what is bright: the weights of the colors, the limit, the spread and the strength.
pub type Glow = [f32; 6];

/// What is on the screens at a frame.
#[derive(Clone, Debug)]
pub struct Scene {
    pub things: Vec<Thing>,
    pub camera: Camera,
    /// The file of the lights, the one of their sets, and the animations: the light, the animation, the start and the repeat.
    pub lights: Option<(usize, usize)>,
    pub light_moves: BTreeMap<String, (String, i32, bool)>,
    pub layouts: BTreeMap<i32, Shown>,
    /// True when the layout is in front of the 3D scene.
    pub layout_in_front: bool,
    /// The top screen, then the bottom one.
    pub curtains: [Curtain; 2],
    /// The line of the text window, and the window: 0 the one of the talks, 1 the black screen.
    pub window: Option<(usize, i32)>,
    pub sky: Option<Sky>,
    pub blur: Option<Blur>,
    pub glow: Option<Glow>,
}

/// The sky: its turn in degrees and its place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sky {
    pub turn: f32,
    pub place: V3,
}

/// What a step keeps from its first frame: where its values start and where they go.
#[derive(Clone, Copy, Debug, Default)]
struct Path {
    from: [V3; 2],
    to: [V3; 2],
}

/// The run of a cutscene, from its first frame to the frame of now.
pub struct Play {
    given: Option<Given>,
    /// The next frame to run.
    next: i32,
    entered: Vec<bool>,
    left: Vec<bool>,
    paths: HashMap<usize, Path>,
    slots: HashMap<(Family, u16), usize>,
    /// The number of the objects that were made: the place in `ids` of each object of the scene.
    made: usize,
    ids: Vec<usize>,
    /// The frames where the cutscene waits, and how many frames the animations play more at each one.
    holds: Vec<(i32, i32)>,
    pub scene: Scene,
}

impl Default for Play {
    fn default() -> Self {
        Play { given: None, next: 0, entered: Vec::new(), left: Vec::new(), paths: HashMap::new(), slots: HashMap::new(), made: 0, ids: Vec::new(), holds: Vec::new(), scene: Scene::empty() }
    }
}

impl Scene {
    fn empty() -> Scene {
        Scene { things: Vec::new(), camera: Camera::Start, lights: None, light_moves: BTreeMap::new(), layouts: BTreeMap::new(), layout_in_front: true, curtains: [Curtain::default(); 2], window: None, sky: None, blur: None, glow: None }
    }
}

/// What the run needs to read the files.
pub struct Sources<'a> {
    pub files: &'a mut Files,
    pub library: &'a mut Library,
    pub session: &'a Session,
}

/// The motion of the battle pack for each number of the step "Pokémon: motion". The two last ones are motions of Pokémon-Amie.
const POKEMON_MOTIONS: &[usize] = &[motions::WAIT, motions::PHYSICAL_1, 12, 7, 16, motions::LAND_A, motions::FAINT];

/// The type of a step without the family of its object: the moves work the same way for all of them.
#[derive(Clone, Copy, PartialEq)]
enum Change {
    Place,
    Move,
    Turn,
    Size,
}

fn change_of(kind: u16) -> Option<(Family, Change)> {
    use kinds::*;
    Some(match kind {
        MODEL_PLACE => (Family::Model, Change::Place),
        MODEL_MOVE => (Family::Model, Change::Move),
        MODEL_TURN => (Family::Model, Change::Turn),
        MODEL_SIZE => (Family::Model, Change::Size),
        POKEMON_PLACE => (Family::Pokemon, Change::Place),
        POKEMON_MOVE => (Family::Pokemon, Change::Move),
        POKEMON_TURN => (Family::Pokemon, Change::Turn),
        POKEMON_SIZE => (Family::Pokemon, Change::Size),
        PERSON_PLACE => (Family::Person, Change::Place),
        PERSON_MOVE => (Family::Person, Change::Move),
        PERSON_TURN => (Family::Person, Change::Turn),
        TRAINER_PLACE => (Family::Trainer, Change::Place),
        TRAINER_MOVE => (Family::Trainer, Change::Move),
        TRAINER_TURN => (Family::Trainer, Change::Turn),
        PARTICLES_PLACE => (Family::Particles, Change::Place),
        PARTICLES_MOVE => (Family::Particles, Change::Move),
        PARTICLES_SIZE => (Family::Particles, Change::Size),
        _ => return None,
    })
}

/// The family of the object that a step follows with, or that follows.
fn follower_of(kind: u16) -> Option<Family> {
    Some(match kind {
        kinds::MODEL_FOLLOW => Family::Model,
        kinds::POKEMON_FOLLOW => Family::Pokemon,
        kinds::PERSON_FOLLOW => Family::Person,
        kinds::TRAINER_FOLLOW => Family::Trainer,
        kinds::PARTICLES_FOLLOW => Family::Particles,
        _ => return None,
    })
}

fn visible_of(kind: u16) -> Option<Family> {
    Some(match kind {
        kinds::MODEL_VISIBLE => Family::Model,
        kinds::POKEMON_VISIBLE => Family::Pokemon,
        kinds::PERSON_VISIBLE => Family::Person,
        kinds::TRAINER_VISIBLE => Family::Trainer,
        kinds::PARTICLES_VISIBLE => Family::Particles,
        _ => return None,
    })
}

/// True for a step that the pictures of the preview follow.
#[cfg(test)]
pub fn shows(kind: u16) -> bool {
    // The types between the ones that have a name in `kinds`: the materials and the bones of a model.
    matches!(kind, 1..=4 | 6..=11 | 13..=18 | 20..=25 | 27..=34 | 36..=43 | 45 | 48..=52 | 54..=56 | 58..=64 | 66..=69 | 71..=73 | 75..=79 | 81..=83 | 85 | 86 | 89..=95 | 97 | 98 | 101..=104 | 137..=139 | 146 | 148)
}

/// The file of the Poké Ball in the archive of the balls.
const POKE_BALL: usize = 7;

/// The place of the value that says that the object stays after the step, in the files of Omega Ruby and Alpha Sapphire.
fn stays_of(kind: u16) -> Option<usize> {
    match kind {
        kinds::MODEL => Some(4),
        kinds::MODEL_MATERIALS | kinds::BALL | kinds::GIVEN_BALL => Some(3),
        kinds::PARTICLES => Some(4),
        _ => None,
    }
}

fn mixed(from: V3, to: V3, part: f32) -> V3 {
    std::array::from_fn(|k| math::lerp(from[k], to[k], part))
}

/// The three axes of a matrix, without their lengths.
fn plain_axes(matrix: &Affine) -> [[f32; 3]; 3] {
    let columns: [V3; 3] = std::array::from_fn(|c| math::normalized([matrix.0[0][c], matrix.0[1][c], matrix.0[2][c]]));
    std::array::from_fn(|r| std::array::from_fn(|c| columns[c][r]))
}

fn axes(matrix: &Affine) -> [[f32; 3]; 3] {
    std::array::from_fn(|r| std::array::from_fn(|c| matrix.0[r][c]))
}

fn place_of(matrix: &Affine) -> V3 {
    [matrix.0[0][3], matrix.0[1][3], matrix.0[2][3]]
}

/// The frame of an animation of a length that started at a frame.
pub fn frame_in(length: f32, since: i32, repeat: bool, now: f32) -> f32 {
    let at = (now - since as f32).max(0.0);
    if length <= 0.0 {
        0.0
    } else if repeat {
        at % length
    } else {
        at.min(length)
    }
}

/// The body of a Trainer, of the player or of a person.
pub fn body(sources: &mut Sources, thing: &Thing, now: f32) -> Option<Rc<Body>> {
    let Sources { files, library, session } = sources;
    match thing.source {
        Source::Trainer(number) => files.trainer(library, session, number),
        Source::Player { boy, battle, clothes } => {
            // The states of the eyes of the step count from 1. A blink closes the eyes for a moment.
            let eyes = match thing.face[1] {
                (state @ 1..=8, _) => state as usize - 1,
                (9, since) if blinks(now, since) => 2,
                _ => 0,
            };
            files.player(library, session, boy, battle, clothes, eyes)
        }
        Source::Person(pack) => files.person(library, session, pack),
        _ => None,
    }
}

/// The game makes the characters blink after 3 to 9 seconds, at random. Here it is every 6 seconds.
const BLINK_EVERY: f32 = 180.0;
const BLINK_FRAMES: f32 = 5.0;

pub fn blinks(now: f32, since: i32) -> bool {
    let at = (now - since as f32) % BLINK_EVERY;
    at >= BLINK_EVERY - BLINK_FRAMES
}

/// The motions of the mouth come after the 13 motions of the cutscenes: the states, then three ways to talk.
const MOUTH_STATES: usize = 13;
const FIRST_TALK: i32 = 14;
/// The bones that the mouth moves.
const MOUTH_BONES: [&str; 4] = ["LFJLipS", "RFJLipS", "FJlipL", "FJlipU"];

/// The pose of a character: its motion, then its mouth.
pub fn body_pose(sources: &mut Sources, thing: &Thing, body: &Body, now: f32) -> Option<(Rc<gen6_core::motion::MotionPack>, Pose)> {
    let playing = thing.motion?;
    let Sources { files, library, session } = sources;
    let from_file = playing.file.and_then(|file| files.pack(library, session, file));
    let pack = from_file.or_else(|| body.motions.clone())?;
    let motion = pack.motion(playing.number).ok()?;
    let mut pose = motion.pose(pack.joints.len(), frame_in(f32::from(motion.frames), playing.since, playing.repeat, now));
    let (mouth, since) = thing.face[0];
    let part = match mouth {
        1..FIRST_TALK => pack.motion(MOUTH_STATES).ok().map(|m| (m, if mouth == 13 { 120.0 } else { mouth as f32 * 10.0 - 5.0 })),
        FIRST_TALK..=16 => pack.motion(MOUTH_STATES + (mouth - FIRST_TALK) as usize + 1).ok().map(|m| {
            let at = frame_in(f32::from(m.frames), since, true, now);
            (m, at)
        }),
        _ => None,
    };
    if let Some((motion, at)) = part {
        let face = motion.pose(pack.joints.len(), at);
        for (k, joint) in pack.joints.iter().enumerate() {
            if MOUTH_BONES.contains(&joint.name.as_str()) {
                if let (Some(to), Some(from)) = (pose.joints.get_mut(k), face.joints.get(k)) {
                    *to = *from;
                }
            }
        }
    }
    Some((pack, pose))
}

impl Play {
    /// Forgets the run: the steps or the files changed.
    pub fn forget(&mut self) {
        *self = Play::default();
    }

    /// The frames where the cutscene waits, each one with the number of frames that the animations play while it waits.
    pub fn hold(&mut self, holds: &[(i32, i32)]) {
        self.holds = holds.to_vec();
    }

    /// The time of the animations when a frame starts: they go on while the cutscene waits.
    fn clock(&self, frame: i32) -> i32 {
        frame + self.holds.iter().filter(|(at, _)| *at < frame).map(|(_, more)| more).sum::<i32>()
    }

    /// The time of the animations at a frame, with what passed since the cutscene waits there.
    pub fn clock_at(&self, frame: i32) -> i32 {
        self.clock(frame) + self.holds.iter().filter(|(at, _)| *at == frame).map(|(_, more)| more).sum::<i32>()
    }

    /// Runs the cutscene until a frame. A frame before the one of now runs it again from the start.
    pub fn go_to(&mut self, steps: &[Step], given: &Given, sources: &mut Sources, frame: i32) {
        let frame = frame.max(0);
        if self.given != Some(*given) || self.entered.len() != steps.len() || self.next > frame + 1 {
            *self = Play { given: Some(*given), entered: vec![false; steps.len()], left: vec![false; steps.len()], holds: std::mem::take(&mut self.holds), ..Play::default() };
        }
        // What follows a bone needs the pose of a model: it is made only at the frames that decide a place.
        let decisive: BTreeSet<i32> = steps.iter().filter(|s| follower_of(s.kind).is_some() || matches!(s.kind, kinds::FRAME_FOLLOW | kinds::FRAME_TURN | kinds::POKEMON_PATH)).map(|s| s.end.max(s.start)).chain([frame]).collect();
        while self.next <= frame {
            let now = self.next;
            for (number, step) in steps.iter().enumerate() {
                if step.start > now {
                    break;
                }
                if self.left[number] || !given.plays(step.condition) {
                    continue;
                }
                let end = step.end.max(step.start);
                if !self.entered[number] {
                    self.entered[number] = true;
                    self.enter(number, step, self.clock(now), given, sources);
                }
                self.run(number, step, now, decisive.contains(&now), given, sources);
                if now >= end {
                    self.left[number] = true;
                    self.leave(number, step, now, given, sources);
                }
            }
            self.next += 1;
        }
    }

    fn slot(&mut self, family: Family, group: u16) -> Option<&mut Thing> {
        let id = *self.slots.get(&(family, group))?;
        let at = self.ids.iter().position(|&known| known == id)?;
        self.scene.things.get_mut(at)
    }

    fn found(&self, family: Family, group: i32) -> Option<&Thing> {
        let id = *self.slots.get(&(family, u16::try_from(group).ok()?))?;
        self.ids.iter().position(|&known| known == id).map(|at| &self.scene.things[at])
    }

    fn add(&mut self, number: usize, step: &Step, family: Family, source: Source, layer: i32, now: i32) {
        // The Trainers wait and blink when they come.
        let motion = matches!(family, Family::Trainer | Family::Pokemon).then_some(Motion { number: 0, file: None, since: now, repeat: true });
        let face = [(0, now), (if family == Family::Trainer { 9 } else { 0 }, now)];
        self.scene.things.push(Thing {
            family,
            source,
            layer,
            visible: true,
            place: [0.0; 3],
            turn: [0.0; 3],
            axes: None,
            size: [1.0; 3],
            born: now,
            animations: [None; 4],
            motion,
            face,
            eyes: None,
            tint: ([0.0; 3], 0.0),
            light: None,
            frame: None,
            own_size: false,
            parts: START_PARTS,
            stopped: None,
            step: number,
        });
        self.ids.push(self.made);
        self.slots.insert((family, step.group), self.made);
        self.made += 1;
    }

    fn enter(&mut self, number: usize, step: &Step, now: i32, given: &Given, sources: &mut Sources) {
        use kinds::*;
        if let Some((family, change)) = change_of(step.kind) {
            let Some(thing) = self.slot(family, step.group) else { return };
            let value = step.vector(0);
            let (from, to) = match change {
                Change::Place => (thing.place, value),
                Change::Move => (thing.place, math::add(thing.place, value)),
                Change::Turn => (thing.turn, math::add(thing.turn, math::radians(value))),
                Change::Size => (thing.size, value),
            };
            self.paths.insert(number, Path { from: [from, [0.0; 3]], to: [to, [0.0; 3]] });
            return;
        }
        if let Some(family) = visible_of(step.kind) {
            if let Some(thing) = self.slot(family, step.group) {
                thing.visible = step.int(0) != 0;
            }
            return;
        }
        match step.kind {
            MODEL => self.add(number, step, Family::Model, Source::Model(step.file(0)), step.int(2), now),
            // A person of the maps: the cutscene moves their bones as the ones of a model.
            MODEL_MATERIALS => self.add(number, step, Family::Model, Source::Person(step.file(0)), step.int(2), now),
            BALL => self.add(number, step, Family::Model, Source::Ball(step.file(0)), step.int(2), now),
            // The Pokémon of the preview is in a plain Poké Ball.
            GIVEN_BALL => self.add(number, step, Family::Model, Source::Ball(POKE_BALL), step.int(2), now),
            MODEL_COLORS..=MODEL_SHADER => {
                let slot = usize::from(step.kind - MODEL_COLORS);
                if let Some(thing) = self.slot(Family::Model, step.group) {
                    thing.animations[slot] = Some(Playing { file: step.file(0), since: now, repeat: step.int(2) != 0 });
                }
            }
            HERO_PARTS => {
                if let Some(thing) = self.slot(Family::Model, step.group) {
                    thing.parts = std::array::from_fn(|k| step.int(k) != 0);
                }
            }
            POKEMON_GIVEN => {
                let choice = given.pokemon[step.file(0).min(1)];
                self.add(number, step, Family::Pokemon, Source::Pokemon(choice), step.int(3), now);
            }
            POKEMON | POKEMON_FILE | POKEMON_WITH_FILE => {
                let choice = Choice { species: step.file(0).max(1), form: step.file(1), shiny: false, female: step.int(2) == 1 };
                let (layer, file) = match step.kind {
                    POKEMON => (5, None),
                    _ => (5, Some(step.file(4))),
                };
                self.add(number, step, Family::Pokemon, Source::Pokemon(choice), step.int(layer), now);
                if let (Some(thing), Some(file)) = (self.slot(Family::Pokemon, step.group), file) {
                    thing.motion = Some(Motion { number: 0, file: Some(file), since: now, repeat: true });
                }
            }
            POKEMON_HEIGHT => {
                if let Some(thing) = self.slot(Family::Pokemon, step.group) {
                    thing.own_size = true;
                }
            }
            POKEMON_COLOR => {
                if let Some(thing) = self.slot(Family::Pokemon, step.group) {
                    let color = [step.int(0), step.int(1), step.int(2)].map(|v| v as f32 / 255.0);
                    thing.tint = (color, if color == [1.0; 3] { 0.0 } else { 0.5 });
                }
            }
            POKEMON_MOTION => {
                if let Some(thing) = self.slot(Family::Pokemon, step.group) {
                    let motion = POKEMON_MOTIONS.get(step.file(0)).copied().unwrap_or(motions::WAIT);
                    thing.motion = Some(Motion { number: motion, file: None, since: now, repeat: step.int(1) != 0 });
                }
            }
            POKEMON_FILES => {
                if let Some(thing) = self.slot(Family::Pokemon, step.group) {
                    let file = thing.motion.and_then(|motion| motion.file);
                    thing.motion = Some(Motion { number: step.file(0), file, since: now, repeat: step.int(4) != 0 });
                }
            }
            POKEMON_STOP => {
                if let Some(thing) = self.slot(Family::Pokemon, step.group) {
                    thing.motion = thing.motion.map(|motion| Motion { since: now, repeat: false, ..motion });
                }
            }
            POKEMON_FRAME | POKEMON_FRAME_SIZES | POKEMON_FRAME_PLACES | FRAME_CHANGE => {
                let size = self.found(Family::Pokemon, i32::from(step.group)).and_then(|thing| match thing.source {
                    Source::Pokemon(choice) => sources.library.pokemon(sources.session, choice).ok().map(|pokemon| pokemon.size),
                    _ => None,
                });
                let size = size.unwrap_or(1);
                let v = |place: usize| step.int(place) as f32;
                let (size, centre) = match step.kind {
                    POKEMON_FRAME_SIZES => ([v(2 * size), v(2 * size + 1)], [v(6), v(7)]),
                    POKEMON_FRAME_PLACES => ([v(4 * size), v(4 * size + 1)], [v(4 * size + 2), v(4 * size + 3)]),
                    _ => ([v(0), v(1)], [v(2), v(3)]),
                };
                if let Some(thing) = self.slot(Family::Pokemon, step.group) {
                    thing.frame = Some(Frame { size, centre, turn: 0.0 });
                }
            }
            FRAME_FOLLOW => {
                // The place of the frame becomes an offset from the bone.
                let centre = self.found(Family::Pokemon, i32::from(step.group)).and_then(|thing| thing.frame).map_or([0.0; 2], |frame| frame.centre);
                self.paths.insert(number, Path { from: [[centre[0], centre[1], 0.0], [0.0; 3]], to: [[0.0; 3]; 2] });
            }
            PERSON => {
                let source = if gen6_core::game::Game::current().is_x_y() { Source::Player { boy: given.boy, battle: false, clothes: given.clothes } } else { Source::Person(if given.boy { 172 } else { 171 }) };
                self.add(number, step, Family::Person, source, step.int(1), now);
            }
            PERSON_MOTION => {
                if let Some(thing) = self.slot(Family::Person, step.group) {
                    thing.motion = Some(Motion { number: step.file(1), file: Some(step.file(0)), since: now, repeat: true });
                }
            }
            PERSON_FACE => {
                if let Some(thing) = self.slot(Family::Person, step.group) {
                    thing.eyes = Some(Playing { file: step.file(0), since: now, repeat: true });
                }
            }
            TRAINER => self.add(number, step, Family::Trainer, Source::Trainer(step.file(1)), step.int(2), now),
            TRAINER_PLAYER | TRAINER_RIVAL => {
                // The rival is the character that the player did not choose.
                let rival = step.kind == TRAINER_RIVAL;
                let boy = given.boy != rival;
                // The second value of the rival says if they wear the Mega Ring.
                let clothes = match (rival, step.int(1) != 0) {
                    (false, _) => given.clothes,
                    (true, false) => Clothes::Rival,
                    (true, true) => Clothes::RivalWithRing,
                };
                let source = if Game::current().is_x_y() { Source::Player { boy, battle: true, clothes } } else { Source::Trainer(usize::from(boy)) };
                self.add(number, step, Family::Trainer, source, step.int(usize::from(!rival)), now);
            }
            TRAINER_MOTION => {
                if let Some(thing) = self.slot(Family::Trainer, step.group) {
                    thing.motion = Some(Motion { number: step.file(0), file: None, since: now, repeat: true });
                }
            }
            TRAINER_FACE => {
                if let Some(thing) = self.slot(Family::Trainer, step.group) {
                    thing.face[usize::from(step.int(0) == 1)] = (step.int(1), now);
                }
            }
            PARTICLES => self.add(number, step, Family::Particles, Source::Particles { file: step.file(0), screen: step.int(1) != 0 }, step.int(3), now),
            PARTICLES_STOP => {
                if let Some(thing) = self.slot(Family::Particles, step.group) {
                    thing.stopped = Some(now);
                }
            }
            CAMERA => self.scene.camera = Camera::File { file: step.file(0), since: now, repeat: step.int(2) != 0 },
            CAMERA_PLACE | CAMERA_MOVE => {
                let (place, target, up, angle, near, far) = self.shot(given, sources, now as f32);
                let (a, b) = (step.vector(0), step.vector(3));
                let to = if step.kind == CAMERA_PLACE { [a, b] } else { [math::add(place, a), math::add(target, b)] };
                self.paths.insert(number, Path { from: [place, target], to });
                self.scene.camera = Camera::Moved { place, target, up, angle, near, far };
            }
            LIGHTS => {
                self.scene.lights = Some((step.file(0), step.file(1)));
                self.scene.light_moves.clear();
            }
            LIGHT_ANIMATION => {
                self.scene.light_moves.insert(step.text(0).to_string(), (step.text(8).to_string(), now, step.int(16) != 0));
            }
            LAYOUT => {
                self.scene.layout_in_front = step.int(4) != 0;
                // The game makes one work for each number: the file of the last step takes its place, with what was changed.
                let old = self.scene.layouts.remove(&step.int(1)).filter(|old| old.file == usize::MAX);
                let shown = old.map_or(Shown { file: step.file(0), visible: true, animations: Vec::new(), changes: BTreeMap::new(), texts: BTreeMap::new() }, |old| Shown { file: step.file(0), visible: true, ..old });
                self.scene.layouts.insert(step.int(1), shown);
            }
            PANE_PLACE | PANE_MOVE | PANE_SIZE | PANE_ALPHA => {
                let pane = step.file(1);
                let shown = self.layout(step.int(0));
                let (file, change) = (shown.file, shown.changes.get(&pane).cloned().unwrap_or_default());
                let kept = sources.files.layout(sources.library, sources.session, file).and_then(|layout| layout.pane(pane)).unwrap_or(([0.0; 3], [1.0; 2], 255.0));
                let place = change.position.unwrap_or(kept.0);
                let scale = change.scale.unwrap_or(kept.1);
                let value = step.vector(2);
                let (from, to) = match step.kind {
                    PANE_PLACE => (place, value),
                    PANE_MOVE => (place, math::add(place, value)),
                    PANE_SIZE => ([scale[0], scale[1], 1.0], value),
                    _ => ([step.int(2) as f32, 0.0, 0.0], [step.int(3) as f32, 0.0, 0.0]),
                };
                self.paths.insert(number, Path { from: [from, [0.0; 3]], to: [to, [0.0; 3]] });
            }
            PANE_VISIBLE => self.layout(step.int(0)).changes.entry(step.file(1)).or_default().visible = Some(step.int(2) != 0),
            PANE_ANIMATION => {
                let shown = self.layout(step.int(0));
                shown.animations.retain(|(known, _)| *known != step.file(1));
                shown.animations.push((step.file(1), now));
            }
            PANE_TEXT => {
                self.layout(step.int(0)).texts.insert(step.file(1), Words::Line(step.file(2)));
            }
            PANE_GIVEN_TEXT => {
                self.layout(step.int(0)).texts.insert(step.file(1), Words::Given(step.file(2)));
            }
            SKY => self.scene.sky = Some(Sky { turn: step.float(3), place: step.vector(4) }),
            SAY => self.scene.window = Some((step.file(0), step.int(1))),
            _ => {}
        }
    }

    /// A layout by its number. A step that comes before the one that shows the layout changes it too.
    fn layout(&mut self, number: i32) -> &mut Shown {
        self.scene.layouts.entry(number).or_insert_with(|| Shown { file: OWN_WINDOW, visible: false, animations: Vec::new(), changes: BTreeMap::new(), texts: BTreeMap::new() })
    }

    /// What a step does at a frame.
    fn run(&mut self, number: usize, step: &Step, now: i32, decisive: bool, given: &Given, sources: &mut Sources) {
        use kinds::*;
        let long = step.end > step.start;
        let clock = self.clock(now);
        let part = if long { ((now - step.start) as f32 / (step.end - step.start) as f32).clamp(0.0, 1.0) } else { 1.0 };
        if let Some((family, change)) = change_of(step.kind) {
            let Some(path) = self.paths.get(&number).copied() else { return };
            let value = mixed(path.from[0], path.to[0], part);
            if let Some(thing) = self.slot(family, step.group) {
                match change {
                    Change::Place | Change::Move => thing.place = value,
                    Change::Turn => (thing.turn, thing.axes) = (value, None),
                    Change::Size => thing.size = value,
                }
            }
            return;
        }
        if let Some(family) = follower_of(step.kind) {
            if decisive {
                self.follow(family, step, self.clock(now), sources);
            }
            return;
        }
        match step.kind {
            // The turn of the particles goes from an angle to another one. A step of one frame does nothing.
            PARTICLES_TURN if long => {
                let angles = math::radians(mixed(step.vector(0), step.vector(3), part));
                if let Some(thing) = self.slot(Family::Particles, step.group) {
                    (thing.turn, thing.axes) = (angles, None);
                }
            }
            POKEMON_COLORS | TRAINER_LIGHT => {
                // The strength of the color goes from a value to another one, from 0 to 255.
                let color = |from: usize| [step.int(from), step.int(from + 1), step.int(from + 2)].map(|v| v as f32 / 255.0);
                let color = mixed(color(0), color(4), part);
                let strength = math::lerp(step.int(3) as f32, step.int(7) as f32, part) / 255.0;
                if step.kind == TRAINER_LIGHT {
                    if let Some(thing) = self.slot(Family::Trainer, step.group) {
                        thing.light = Some(color);
                    }
                } else if let Some(thing) = self.slot(Family::Pokemon, step.group) {
                    thing.tint = (color, strength);
                }
            }
            CAMERA => {
                // A camera that comes to the end of its animation gives its place back to the camera of the start.
                if let Camera::File { file, since, repeat: false } = self.scene.camera {
                    let frames = sources.files.camera(sources.library, sources.session, file).map_or(0.0, |clip| clip.frames);
                    if frames > 0.0 && (clock - since) as f32 >= frames && long {
                        self.scene.camera = Camera::Start;
                    }
                }
            }
            CAMERA_PLACE | CAMERA_MOVE => {
                let Some(path) = self.paths.get(&number).copied() else { return };
                if let Camera::Moved { place, target, .. } = &mut self.scene.camera {
                    (*place, *target) = (mixed(path.from[0], path.to[0], part), mixed(path.from[1], path.to[1], part));
                }
            }
            PANE_PLACE | PANE_MOVE | PANE_SIZE | PANE_ALPHA => {
                let Some(path) = self.paths.get(&number).copied() else { return };
                let value = mixed(path.from[0], path.to[0], part);
                let change = self.layout(step.int(0)).changes.entry(step.file(1)).or_default();
                match step.kind {
                    PANE_PLACE | PANE_MOVE => change.position = Some(value),
                    PANE_SIZE => change.scale = Some([value[0], value[1]]),
                    _ => change.alpha = Some(value[0]),
                }
            }
            FADE_OUT | FADE_IN_FROM => self.curtain(step.int(1), Some(step.int(0) != 0), if step.kind == FADE_OUT { part } else { 1.0 - part }),
            FADE_IN => {
                // The curtain opens from the strength that it has.
                if !self.paths.contains_key(&number) {
                    let strengths = self.scene.curtains.map(|curtain| curtain.strength);
                    self.paths.insert(number, Path { from: [[strengths[0], strengths[1], 0.0], [0.0; 3]], to: [[0.0; 3]; 2] });
                }
                let from = self.paths[&number].from[0];
                for screen in 0..2 {
                    if step.int(0) == 0 || step.int(0) == screen + 1 {
                        self.scene.curtains[screen as usize].strength = from[screen as usize] * (1.0 - part);
                    }
                }
            }
            FRAME_FOLLOW | FRAME_TURN if decisive => {
                let Some(bone) = self.bone(step.int(0), step.text(1), clock, sources) else { return };
                let shot = self.shot(given, sources, clock as f32);
                let from = self.paths.get(&number).map_or([0.0; 3], |path| path.from[0]);
                let Some(frame) = self.slot(Family::Pokemon, step.group).and_then(|thing| thing.frame.as_mut()) else { return };
                if step.kind == FRAME_TURN {
                    let axis = plain_axes(&bone);
                    frame.turn = axis[0][2].atan2(axis[2][2]);
                } else {
                    let view = view_of(shot);
                    let seen = math::sub(place_of(&bone), view.eye);
                    let depth = math::dot(seen, view.forward).max(1e-3);
                    let focal = view.focal * 240.0;
                    frame.centre = [200.0 + focal * math::dot(seen, view.right) / depth + from[0], 120.0 - focal * math::dot(seen, view.up) / depth + from[1]];
                }
            }
            POKEMON_PATH if decisive => {
                // The Pokémon takes the place, the turn and the size of a bone of an animation that has no model.
                let file = Playing { file: step.file(0), since: self.clock(step.start), repeat: step.int(5) != 0 };
                let name = step.text(1).to_string();
                let Some(moving) = sources.files.animation(sources.library, sources.session, file.file) else { return };
                let Some(bones) = moving.bones.as_ref() else { return };
                let bone = gen6_core::model::Bone { name, parent: None, translation: [0.0; 3], rotation: [0.0; 3], scale: [1.0; 3], compensates: false };
                let values = bones.values(std::slice::from_ref(&bone), frame_in(bones.frames, file.since, file.repeat, clock as f32));
                let Some(value) = values.first().copied().flatten() else { return };
                if let Some(thing) = self.slot(Family::Pokemon, step.group) {
                    if step.int(6) != 0 {
                        thing.place = value.translation;
                    }
                    if step.int(7) != 0 {
                        thing.axes = Some(value.rotation);
                    }
                    if step.int(8) != 0 {
                        thing.size = value.scale;
                    }
                }
            }
            BLUR => {
                let v = |from: usize| [step.float(from), step.float(from + 1), step.float(from + 2)];
                self.scene.blur = Some(if long { mixed(v(0), v(3), part) } else { v(0) });
            }
            BLUR_CAMERA => {
                // The distance of the look is the one of a camera that is only there for this.
                let clip = sources.files.camera(sources.library, sources.session, step.file(0));
                if let (Some(clip), Some(blur)) = (clip, self.scene.blur.as_mut()) {
                    let shot = clip.at(((now - step.start) as f32).min(clip.frames));
                    blur[2] = math::length(math::sub(shot.position, shot.target));
                }
            }
            GLOW => {
                let v = |from: usize| -> Glow { std::array::from_fn(|k| step.float(from + k)) };
                let (from, to) = (v(0), v(6));
                self.scene.glow = Some(if long { std::array::from_fn(|k| math::lerp(from[k], to[k], part)) } else { from });
            }
            _ => {}
        }
    }

    fn curtain(&mut self, screens: i32, black: Option<bool>, strength: f32) {
        for (screen, curtain) in self.scene.curtains.iter_mut().enumerate() {
            if screens == 0 || screens == screen as i32 + 1 {
                *curtain = Curtain { black: black.unwrap_or(curtain.black), strength };
            }
        }
    }

    /// What a step does when it leaves, at its last frame.
    fn leave(&mut self, number: usize, step: &Step, _now: i32, _given: &Given, _sources: &mut Sources) {
        use kinds::*;
        let long = step.end > step.start;
        // An object goes away with its step. Its value in the files of Omega Ruby and Alpha Sapphire says it, the two frames in the other ones.
        let stays = match stays_of(step.kind) {
            Some(place) if !Game::current().is_x_y() && step.has(place) => step.int(place) != 0,
            _ => !long,
        };
        match step.kind {
            MODEL | MODEL_MATERIALS | BALL | GIVEN_BALL | POKEMON_GIVEN | POKEMON | POKEMON_FILE | POKEMON_WITH_FILE | PERSON | TRAINER | TRAINER_PLAYER | TRAINER_RIVAL | PARTICLES if !stays => {
                if let Some(at) = self.scene.things.iter().position(|thing| thing.step == number) {
                    self.scene.things.remove(at);
                    self.ids.remove(at);
                }
            }
            // A curtain that opens from a color is taken away at its last frame.
            FADE_IN | FADE_IN_FROM => {
                let screens = step.int(usize::from(step.kind == FADE_IN_FROM));
                self.curtain(screens, None, 0.0);
            }
            _ if !long => {}
            POKEMON_FRAME | POKEMON_FRAME_SIZES | POKEMON_FRAME_PLACES => {
                if let Some(thing) = self.slot(Family::Pokemon, step.group) {
                    thing.frame = None;
                }
            }
            CAMERA => {
                if matches!(self.scene.camera, Camera::File { file, since, .. } if file == step.file(0) && since == self.clock(step.start)) {
                    self.scene.camera = Camera::Start;
                }
            }
            LIGHTS => {
                if self.scene.lights == Some((step.file(0), step.file(1))) {
                    self.scene.lights = None;
                }
            }
            LAYOUT => {
                if let Some(shown) = self.scene.layouts.get_mut(&step.int(1)) {
                    shown.visible = false;
                }
            }
            SAY => self.scene.window = None,
            BLUR => self.scene.blur = None,
            GLOW => self.scene.glow = None,
            _ => {}
        }
    }

    /// The camera at a frame: the place, the target, the upward direction, the angle, and the nearest and farthest distances.
    pub fn shot(&self, given: &Given, sources: &mut Sources, now: f32) -> Shot {
        let start = (given.camera[0], given.camera[1], [0.0, 1.0, 0.0], START_ANGLE, 0.1, 100_000.0);
        match self.scene.camera {
            Camera::Start => start,
            Camera::Moved { place, target, up, angle, near, far } => (place, target, up, angle, near, far),
            Camera::File { file, since, repeat } => sources.files.camera(sources.library, sources.session, file).map_or(start, |clip| {
                let shot = clip.at(frame_in(clip.frames, since, repeat, now));
                (shot.position, shot.target, shot.up, shot.angle, clip.near, clip.far)
            }),
        }
    }

    /// The place in the scene of a bone of the object of a group. A Pokémon gives its own place.
    fn bone(&self, group: i32, name: &str, now: i32, sources: &mut Sources) -> Option<Affine> {
        if let Some(thing) = self.found(Family::Model, group) {
            let model = sources.files.model_of(sources.library, sources.session, thing.source)?;
            let bone = model.model.bones.iter().position(|bone| bone.name == name);
            let matrix = thing.matrix();
            let Some(bone) = bone else { return Some(matrix) };
            return Some(matrix.then(&model_worlds(thing, &model.model, now as f32, sources)[bone]));
        }
        let person = self.found(Family::Trainer, group).or_else(|| self.found(Family::Person, group));
        if let Some(thing) = person {
            let body = body(sources, thing, now as f32)?;
            let worlds = match body_pose(sources, thing, &body, now as f32) {
                Some((pack, pose)) => posed_worlds(&body.model, &pack, &pose),
                None => rest_worlds(&body.model.bones),
            };
            let bone = body.model.bones.iter().position(|bone| bone.name == name);
            return Some(bone.map_or_else(|| thing.matrix(), |bone| thing.matrix().then(&worlds[bone])));
        }
        self.found(Family::Pokemon, group).map(Thing::matrix)
    }

    /// Puts the object of a group on the bone of another one.
    fn follow(&mut self, family: Family, step: &Step, now: i32, sources: &mut Sources) {
        let on_pokemon = [Family::Model, Family::Trainer, Family::Person].iter().all(|&family| self.found(family, step.int(0)).is_none());
        let Some(bone) = self.bone(step.int(0), step.text(1), now, sources) else { return };
        let Some(thing) = self.slot(family, step.group) else { return };
        thing.place = place_of(&bone);
        match family {
            // The name of the bone takes 4 numbers, then come the switches.
            Family::Particles => {
                if step.int(5) != 0 || on_pokemon {
                    thing.axes = Some(axes(&bone));
                }
            }
            Family::Pokemon => {
                let axis = plain_axes(&bone);
                if step.int(6) != 0 || on_pokemon {
                    thing.axes = Some(axis);
                } else if step.int(5) != 0 {
                    // Only the turn around the vertical axis.
                    let angle = axis[0][0].clamp(-1.0, 1.0).acos();
                    (thing.turn, thing.axes) = ([0.0, if axis[2][0] > 0.0 { -angle } else { angle }, 0.0], None);
                }
            }
            _ => thing.axes = Some(axes(&bone)),
        }
    }
}

/// The angle of the camera of the start, from the top to the bottom of the screen, in degrees.
pub const START_ANGLE: f32 = 37.8;

/// The place, the target, the upward direction, the angle in degrees, and the nearest and farthest distances of a camera.
pub type Shot = (V3, V3, V3, f32, f32, f32);

/// The point of view of a camera.
pub fn view_of((eye, target, up, angle, near, _): Shot) -> gen6_effect::View {
    let forward = math::normalized(math::sub(target, eye));
    let forward = if forward == [0.0; 3] { [0.0, 0.0, -1.0] } else { forward };
    let mut right = math::normalized(math::cross(forward, up));
    if right == [0.0; 3] {
        right = math::normalized(math::cross(forward, [0.0, 0.0, -1.0]));
    }
    let up = math::cross(right, forward);
    gen6_effect::View { eye, right, up, forward, focal: 0.5 / (angle.clamp(1.0, 170.0).to_radians() / 2.0).tan(), near: near.max(0.01) }
}

/// The places of the bones of a model of the cutscene, with its animation.
pub fn model_worlds(thing: &Thing, model: &gen6_core::model::Model, now: f32, sources: &mut Sources) -> Vec<Affine> {
    match bone_values(thing, model, now, sources) {
        Some(values) => posed_worlds_by_values(model, &values),
        None => rest_worlds(&model.bones),
    }
}

/// The values of the bones of a model of the cutscene, when an animation moves them.
pub fn bone_values(thing: &Thing, model: &gen6_core::model::Model, now: f32, sources: &mut Sources) -> Option<Vec<Option<gen6_core::posing::BoneValues>>> {
    // The last animation that started and that moves bones: a file is known by what it holds, whatever its step says.
    let mut found: Option<(i32, Rc<crate::files::Moving>, Playing)> = None;
    for playing in thing.animations.iter().flatten() {
        if found.as_ref().is_some_and(|(since, _, _)| *since > playing.since) {
            continue;
        }
        if let Some(moving) = sources.files.animation(sources.library, sources.session, playing.file).filter(|moving| moving.bones.is_some()) {
            found = Some((playing.since, moving, *playing));
        }
    }
    let (_, moving, playing) = found?;
    let bones = moving.bones.as_ref()?;
    Some(bones.values(&model.bones, frame_in(bones.frames, playing.since, playing.repeat, now)))
}
