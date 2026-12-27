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

//! Where the characters of a scene are, frame after frame, and what they do: their places at the start, then the walks, the turns, the
//! jumps, the gestures and the faces that the script asks for.

use gen6_core::game::Game;
use gen6_script::orders;
use std::collections::BTreeMap;

/// The number of the player in the scripts.
pub const PLAYER: i32 = 255;

/// The facings of the game.
pub const UP: u8 = 0;
pub const DOWN: u8 = 1;
pub const LEFT: u8 = 2;
pub const RIGHT: u8 = 3;
const UP_LEFT: u8 = 4;
const UP_RIGHT: u8 = 5;
const DOWN_LEFT: u8 = 6;
const DOWN_RIGHT: u8 = 7;

/// The motions that every character of the maps has.
const WAIT: usize = 0;
const WALK: usize = 2;
/// The frames of the motion of the walk for one tile, and the ones of the motion of the jump.
const WALK_FRAMES: f32 = 7.0;
const JUMP_FRAMES: f32 = 16.0;
/// The units that a character goes up or down in a frame when it flies away, and the frames of the flight.
const FLIGHT: f32 = 16.0;
const FLIGHT_FRAMES: u32 = 20;
/// The frames that a mark above the head stays when its animation is not known.
const MARK_FRAMES: f32 = 30.0;
/// The orders of the ridden Rhyhorn, of the skates, and the turns that start with the eyes.
const RIDE_STOP: i32 = 112;
const RIDE_WALK: i32 = 113;
const RIDE_BACK: i32 = 114;
const SKATE: i32 = 70;
const RIDE_BACK_MOTION: usize = 33;
const RIDE_WAIT_MOTION: usize = 35;
const RIDE_WALK_MOTION: usize = 36;
const SKATE_MOTION: usize = 5;
const EYES_THEN_TURN: i32 = 232;
const EYES_THEN_SLOW_TURN: i32 = 233;
/// The order that puts a character in the middle of its tile.
const TO_MIDDLE: i32 = 239;
/// The frames when only the eyes look, before the body turns.
const EYES_FRAMES: u32 = 4;

/// The heights of a jump, 16 for the whole jump, in units: the usual one and the low one.
const HIGH: &[f32] = &[2.0, 4.0, 6.0, 8.0, 9.0, 10.0, 10.0, 10.0, 9.0, 8.0, 6.0, 5.0, 3.0, 2.0, 0.0, 0.0];
const LOW: &[f32] = &[0.0, 2.0, 3.0, 4.0, 5.0, 6.0, 6.0, 6.0, 5.0, 5.0, 4.0, 3.0, 2.0, 0.0, 0.0, 0.0];
const FLAT: &[f32] = &[0.0];

fn run_motion() -> usize {
    if Game::current().is_x_y() { 3 } else { 4 }
}

fn jump_motion() -> usize {
    if Game::current().is_x_y() { 4 } else { 5 }
}

/// The place of a character: in tiles of the world (the middle of a tile ends with .5).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub x: f32,
    pub z: f32,
    /// About where the ground is, in units: a map can have several grounds, one above the other.
    pub height: f32,
    pub facing: u8,
    pub visible: bool,
}

/// What is above the head of a character for a moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mark {
    Exclamation,
    Question,
    Tear,
}

/// A motion of a character.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Act {
    /// The file of the special motions. `None`: the motions of the character.
    pub special: Option<usize>,
    pub number: usize,
    /// The frames of the motion in one frame of the game.
    pub speed: f32,
    pub repeat: bool,
    /// The frame where the motion starts.
    pub from: f32,
}

impl Act {
    fn new(number: usize, speed: f32, repeat: bool) -> Act {
        Act { special: None, number, speed, repeat, from: 0.0 }
    }
}

/// A character at a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Now {
    pub pose: Pose,
    /// The angle that the character has, in degrees: 0 looks down, 90 to the right.
    pub turn: f32,
    /// How far the feet are above the ground, in units.
    pub lift: f32,
    pub act: Act,
    /// The frame of the motion.
    pub frame: f32,
    pub face: i32,
    pub mark: Option<(Mark, f32)>,
    pub shadow: bool,
}

/// The lengths of what a character does, in frames of the game.
pub trait Lengths {
    fn motion(&mut self, _character: i32, _act: &Act) -> Option<f32> {
        None
    }
    fn mark(&mut self, _mark: Mark) -> Option<f32> {
        None
    }
}

/// The lengths that nobody knows, for the scenes that are only read.
#[cfg(test)]
pub struct NoLengths;
#[cfg(test)]
impl Lengths for NoLengths {}

/// One order of movement. The movements have the numbers that the two pairs of games share (see [`gen6_script::orders`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Order {
    /// A movement of the game, with its facing and the number of times.
    Command { code: i32, facing: i32, count: i32 },
    /// A walk to a tile, with the movement of each tile.
    WalkTo { code: i32, x: i32, z: i32 },
}

/// The frames of one tile of a walk.
fn walk_frames(code: i32) -> Option<u32> {
    Some(match code {
        11 => 32,
        12 => 16,
        13 => 8,
        14 | 166 | 240 => 4,
        15 => 2,
        16 => 1,
        17 | 24 => 12,
        18 => 14,
        19 => 7,
        20 | 23 => 6,
        21 => 3,
        22 => 5,
        25 => 16,
        // The walk of the Rhyhorn that the player rides, forward and backward, and the skates.
        RIDE_WALK => 14,
        RIDE_BACK => 16,
        SKATE => 3,
        _ => return None,
    })
}

/// The frames of a tile in a direction: the game counts more frames for a diagonal.
fn tile_frames(frames: u32, way: u8) -> u32 {
    if way < UP_LEFT {
        return frames;
    }
    match frames {
        32 => 45,
        24 => 34,
        16 => 23,
        14 => 20,
        12 => 17,
        8 => 11,
        7 => 10,
        6 => 8,
        5 => 7,
        4 => 6,
        3 => 4,
        2 => 3,
        other => other,
    }
}

/// The motion of a walk. The game runs for the tiles of 4 and 5 frames, and for the dash.
fn walk_act(code: i32, frames: u32) -> Act {
    let speed = |full: f32| full / frames as f32;
    match code {
        14 | 22 | 23 | 166 => Act::new(run_motion(), speed(4.0), true),
        24 | 25 if !Game::current().is_x_y() => Act::new(237, 1.0, true),
        RIDE_WALK => Act::new(RIDE_WALK_MOTION, speed(14.0), true),
        RIDE_BACK => Act::new(RIDE_BACK_MOTION, speed(16.0), true),
        SKATE => Act::new(SKATE_MOTION, 1.0, true),
        _ => Act::new(WALK, speed(WALK_FRAMES), true),
    }
}

/// The frames of an order that does not move: a turn, a wait, a walk in place.
fn still_frames(code: i32) -> u32 {
    match code {
        2 | 27 | 47 => 32,
        3 | 28 | 46 => 16,
        4 => 14,
        5 => 12,
        6 | 29 | 44 => 8,
        7 | 30 | 43 => 4,
        31 | 42 => 2,
        41 => 1,
        45 => 15,
        244 => 6,
        245 => 5,
        246 => 3,
        247 => 2,
        EYES_THEN_TURN => 4,
        EYES_THEN_SLOW_TURN => 8,
        _ => 0,
    }
}

/// The tiles, the frames and the heights of a jump.
fn jump(code: i32) -> Option<(f32, u32, &'static [f32])> {
    Some(match code {
        32 => (0.0, 16, LOW),
        33 => (0.0, 8, LOW),
        34 => (0.0, 40, FLAT),
        35 => (1.0, 8, HIGH),
        36 => (1.0, 16, HIGH),
        37 => (2.0, 16, HIGH),
        38 => (3.0, 16, FLAT),
        39 | 40 => (3.0, 24, HIGH),
        248 => (0.0, 8, FLAT),
        _ => return None,
    })
}

fn ahead(pose: Pose, way: u8, tiles: f32) -> Pose {
    let (x, z) = match way {
        UP => (0.0, -1.0),
        DOWN => (0.0, 1.0),
        LEFT => (-1.0, 0.0),
        UP_LEFT => (-1.0, -1.0),
        UP_RIGHT => (1.0, -1.0),
        DOWN_LEFT => (-1.0, 1.0),
        DOWN_RIGHT => (1.0, 1.0),
        _ => (1.0, 0.0),
    };
    Pose { x: pose.x + x * tiles, z: pose.z + z * tiles, ..pose }
}

/// The angle of a facing, in degrees.
pub fn angle(facing: u8) -> f32 {
    match facing {
        UP => 180.0,
        LEFT => -90.0,
        RIGHT => 90.0,
        UP_LEFT => -135.0,
        UP_RIGHT => 135.0,
        DOWN_LEFT => -45.0,
        DOWN_RIGHT => 45.0,
        _ => 0.0,
    }
}

/// How the feet leave the ground.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Rise {
    None,
    Jump(&'static [f32]),
    /// A flight, from a height to another one.
    Flight(f32, f32),
}

/// A change of a character between two frames.
#[derive(Clone, Copy, Debug)]
struct Change {
    start: u32,
    end: u32,
    to: Pose,
    /// True when the character turns little by little.
    turns: bool,
    rise: Rise,
}

/// A character through the scene.
#[derive(Clone, Debug)]
pub struct Track {
    first: Pose,
    changes: Vec<Change>,
    acts: Vec<(u32, Act)>,
    faces: Vec<(u32, i32)>,
    marks: Vec<(u32, f32, Mark)>,
    shadows: Vec<(u32, bool)>,
    /// The facing stays while the character walks.
    locked: bool,
    /// The motion does not go on.
    paused: bool,
}

/// The last entry of a list that starts at a frame or before it.
fn latest<T>(list: &[(u32, T)], frame: f32) -> Option<&(u32, T)> {
    list.iter().rev().find(|entry| entry.0 as f32 <= frame)
}

impl Track {
    pub fn new(first: Pose) -> Track {
        Track { first, changes: Vec::new(), acts: Vec::new(), faces: Vec::new(), marks: Vec::new(), shadows: Vec::new(), locked: false, paused: false }
    }

    pub fn hide_at_start(&mut self) {
        self.first.visible = false;
    }

    /// The place after all the changes.
    pub fn last(&self) -> Pose {
        self.changes.last().map_or(self.first, |c| c.to)
    }

    /// The frame when the last change ends.
    pub fn end(&self) -> u32 {
        self.changes.last().map_or(0, |c| c.end)
    }

    #[cfg(test)]
    pub fn at(&self, frame: f32) -> Pose {
        self.placed(frame).0
    }

    /// The place, the angle and the height above the ground.
    fn placed(&self, frame: f32) -> (Pose, f32, f32) {
        let mut pose = self.first;
        let mut lift = 0.0;
        for change in &self.changes {
            if frame >= change.end as f32 {
                pose = change.to;
                if let Rise::Flight(_, to) = change.rise {
                    lift = to;
                }
                continue;
            }
            let mut turn = angle(pose.facing);
            if frame > change.start as f32 {
                let part = (frame - change.start as f32) / (change.end - change.start) as f32;
                // The shortest way; a half turn goes by the left.
                let way = (angle(change.to.facing) - turn + 540.0).rem_euclid(360.0) - 180.0;
                turn += if change.turns { way * part } else { way };
                lift = match change.rise {
                    Rise::None => lift,
                    Rise::Jump(heights) => heights.get((part * 16.0) as usize).copied().unwrap_or(0.0),
                    Rise::Flight(from, to) => from + (to - from) * part,
                };
                pose = Pose { x: pose.x + (change.to.x - pose.x) * part, z: pose.z + (change.to.z - pose.z) * part, ..change.to };
            }
            return (pose, turn, lift);
        }
        (pose, angle(pose.facing), lift)
    }

    /// All that is seen of the character at a frame.
    pub fn now(&self, frame: f32) -> Now {
        let (pose, turn, lift) = self.placed(frame);
        let (since, act) = latest(&self.acts, frame).copied().unwrap_or((0, Act::new(WAIT, 1.0, true)));
        let mark = self.marks.iter().rev().find(|(start, frames, _)| frame >= *start as f32 && frame < *start as f32 + frames).map(|&(start, _, mark)| (mark, frame - start as f32));
        Now {
            pose,
            turn,
            lift,
            act,
            frame: act.from + (frame - since as f32).max(0.0) * act.speed,
            face: latest(&self.faces, frame).map_or(0, |f| f.1),
            mark,
            shadow: latest(&self.shadows, frame).is_none_or(|s| s.1) && lift < 200.0,
        }
    }

    fn add(&mut self, frame: u32, frames: u32, to: Pose) {
        self.add_with(frame, frames, to, false, Rise::None);
    }

    fn add_with(&mut self, frame: u32, frames: u32, to: Pose, turns: bool, rise: Rise) {
        let start = frame.max(self.end());
        self.changes.push(Change { start, end: start.saturating_add(frames), to, turns, rise });
    }

    /// Changes the place at once, at a frame.
    pub fn set(&mut self, frame: u32, change: impl FnOnce(&mut Pose)) {
        let mut to = self.last();
        change(&mut to);
        self.add(frame, 0, to);
    }

    /// The frames of the last marks above the head that have a sound.
    pub fn last_marks(&self, count: usize) -> Vec<u32> {
        self.marks[self.marks.len() - count.min(self.marks.len())..].iter().map(|mark| mark.0).collect()
    }

    pub fn set_face(&mut self, frame: u32, face: i32) {
        self.faces.push((frame, face));
    }

    pub fn set_shadow(&mut self, frame: u32, shown: bool) {
        self.shadows.push((frame, shown));
    }

    /// Plays a motion from a frame.
    pub fn play(&mut self, frame: u32, act: Act) {
        if self.paused {
            return;
        }
        self.acts.retain(|a| a.0 <= frame);
        self.acts.push((frame, act));
    }

    /// The character waits again.
    pub fn stand(&mut self, frame: u32) {
        self.play(frame, Act::new(WAIT, 1.0, true));
    }

    /// Stops the motion where it is, or lets it go on.
    pub fn pause(&mut self, frame: u32, paused: bool) {
        if self.paused == paused {
            return;
        }
        let now = self.now(frame as f32);
        self.paused = false;
        if paused {
            self.play(frame, Act { speed: 0.0, from: now.frame, ..now.act });
        } else {
            self.play(frame, Act { speed: 1.0, from: now.frame, ..now.act });
        }
        self.paused = paused;
    }

    /// Walks some tiles from a frame.
    fn walk(&mut self, frame: u32, code: i32, frames: u32, tiles: f32, to: Pose) {
        let start = frame.max(self.end());
        self.play(start, walk_act(code, frames));
        // The tiles that follow go on with the same step.
        if let Some([before, last]) = self.acts.last_chunk::<2>().copied() {
            if last.0 == start && before.1.number == last.1.number && before.1.speed == last.1.speed && before.1.special.is_none() && last.0 > before.0 {
                self.acts.pop();
            }
        }
        self.add(frame, (frames as f32 * tiles) as u32, to);
    }

    /// Does the orders one after the other, from a frame.
    pub fn follow(&mut self, frame: u32, character: i32, orders: &[Order], lengths: &mut dyn Lengths) {
        let mut walks = false;
        for &order in orders {
            let pose = self.last();
            let start = frame.max(self.end());
            let was_walking = std::mem::take(&mut walks);
            let stands = |track: &mut Track| {
                if was_walking {
                    track.stand(start);
                }
            };
            match order {
                // The path of the game is not known: the walk goes along the columns first, then along the rows.
                Order::WalkTo { code, x, z } => {
                    let frames = walk_frames(code).unwrap_or(8);
                    let (x, z) = (x as f32 + 0.5, z as f32 + 0.5);
                    let across = (x - pose.x).abs();
                    if across > 0.0 {
                        let facing = if x < pose.x { LEFT } else { RIGHT };
                        self.walk(frame, code, frames, across, Pose { x, facing, ..pose });
                    }
                    let pose = self.last();
                    let along = (z - pose.z).abs();
                    if along > 0.0 {
                        let facing = if z < pose.z { UP } else { DOWN };
                        self.walk(frame, code, frames, along, Pose { z, facing, ..pose });
                    }
                    walks = across + along > 0.0 || was_walking;
                }
                Order::Command { code, facing, count } => {
                    let way = u8::try_from(facing).ok().filter(|f| *f <= DOWN_RIGHT).unwrap_or(pose.facing);
                    let facing = if self.locked { pose.facing } else { way };
                    let count = count.clamp(0, 500) as u32;
                    let turned = Pose { facing, ..pose };
                    if let Some(frames) = walk_frames(code) {
                        if count > 0 {
                            // The skates go as fast along a diagonal; the backward walk keeps the look.
                            let slides = code == SKATE && way >= UP_LEFT;
                            let to = ahead(if code == RIDE_BACK { pose } else { turned }, way, if slides { count as f32 * std::f32::consts::FRAC_1_SQRT_2 } else { count as f32 });
                            self.walk(frame, code, if slides { frames } else { tile_frames(frames, way) }, count as f32, to);
                            walks = true;
                        }
                    } else if let Some((tiles, frames, heights)) = jump(code) {
                        for _ in 0..count.max(1) {
                            let start = frame.max(self.end());
                            self.play(start, Act::new(jump_motion(), JUMP_FRAMES / frames as f32, false));
                            let to = ahead(Pose { facing, ..self.last() }, way, tiles);
                            self.add_with(frame, frames, to, false, Rise::Jump(heights));
                        }
                        walks = true;
                    } else if matches!(code, EYES_THEN_TURN | EYES_THEN_SLOW_TURN) {
                        stands(self);
                        self.add(frame, EYES_FRAMES, pose);
                        self.add_with(frame, still_frames(code), turned, true, Rise::None);
                    } else if matches!(code, 1..=7 | 243..=247 | RIDE_STOP) {
                        stands(self);
                        if code == RIDE_STOP {
                            self.play(start, Act::new(RIDE_WAIT_MOTION, 1.0, true));
                        }
                        self.add_with(frame, still_frames(code), turned, true, Rise::None);
                    } else if (27..=31).contains(&code) {
                        // A walk in place.
                        let frames = still_frames(code);
                        self.play(start, Act::new(WALK, WALK_FRAMES / frames as f32, true));
                        self.add(frame, frames * count.max(1), turned);
                        walks = true;
                    } else if let Some(motion) = orders::motion(code) {
                        // The motion of a gesture. Some gestures end with their last picture, the other ones let the next order start.
                        let act = Act::new(motion.number, if code == 154 { 0.0 } else { 1.0 }, motion.repeats);
                        self.play(start, act);
                        let frames = if motion.waits { lengths.motion(character, &act).map_or(30.0, |frames| (frames - 1.0).max(1.0)) } else { 0.0 };
                        self.add(frame, frames as u32 * count.max(1), turned);
                    } else {
                        stands(self);
                        match code {
                            48 | 49 => self.add(frame, 0, Pose { visible: code == 49, ..pose }),
                            50 | 51 => self.locked = code == 50,
                            TO_MIDDLE => self.add(frame, 4, Pose { x: pose.x.floor() + 0.5, z: pose.z.floor() + 0.5, ..pose }),
                            52 | 53 => self.pause(start, code == 52),
                            54 | 55 => {
                                let far = FLIGHT * FLIGHT_FRAMES as f32;
                                self.add_with(frame, FLIGHT_FRAMES, pose, false, if code == 54 { Rise::Flight(0.0, far) } else { Rise::Flight(far, 0.0) });
                            }
                            56 | 57 | 229 | 230 | 1201 => {
                                let mark = match code {
                                    56 | 57 => Mark::Exclamation,
                                    1201 => Mark::Tear,
                                    _ => Mark::Question,
                                };
                                let frames = lengths.mark(mark).unwrap_or(MARK_FRAMES);
                                self.marks.push((start, frames, mark));
                                self.add(frame, frames as u32, pose);
                            }
                            _ => self.add(frame, still_frames(code) * count.max(1), pose),
                        }
                    }
                }
            }
        }
        if walks {
            self.stand(frame.max(self.end()));
        }
    }
}

/// The sound of an order.
pub fn sound_of(code: i32) -> Option<&'static str> {
    match code {
        57 => Some("SEQ_SE_FLD_036"),
        230 => Some("SEQ_SE_FLD_215"),
        _ => None,
    }
}

/// True for an order that the preview does not do.
pub fn is_unknown(code: i32) -> bool {
    walk_frames(code).is_none() && jump(code).is_none() && still_frames(code) == 0 && orders::motion(code).is_none() && !matches!(code, 0 | 1 | 48..=57 | 229 | 230 | 243 | RIDE_STOP | TO_MIDDLE | 1201 | 65535)
}

/// The characters of a scene, by their numbers.
pub type Tracks = BTreeMap<i32, Track>;

#[cfg(test)]
mod test {
    use super::*;

    fn start() -> Track {
        Track::new(Pose { x: 1.5, z: 1.5, height: 0.0, facing: DOWN, visible: true })
    }

    #[test]
    fn a_walk_takes_its_time() {
        let mut track = start();
        track.follow(10, 0, &[Order::Command { code: 13, facing: i32::from(RIGHT), count: 2 }], &mut NoLengths);
        assert_eq!(track.end(), 26);
        assert_eq!(track.at(18.0).x, 2.5);
        track.follow(0, 0, &[Order::WalkTo { code: 13, x: 3, z: 3 }], &mut NoLengths);
        assert_eq!((track.last().x, track.last().z, track.last().facing, track.end()), (3.5, 3.5, DOWN, 42));
    }

    #[test]
    fn a_walk_plays_its_motion_then_waits() {
        let mut track = start();
        let step = Order::Command { code: 13, facing: i32::from(RIGHT), count: 1 };
        track.follow(10, 0, &[step, step], &mut NoLengths);
        assert_eq!(track.now(5.0).act.number, WAIT);
        // The second tile goes on with the motion of the first one: 7 frames of motion for the 8 frames of a tile.
        assert_eq!((track.now(22.0).act.number, track.now(22.0).frame), (WALK, 12.0 * 7.0 / 8.0));
        assert_eq!(track.now(26.0).act.number, WAIT);
    }

    #[test]
    fn a_jump_leaves_the_ground_and_comes_back() {
        let mut track = start();
        track.follow(0, 0, &[Order::Command { code: 36, facing: i32::from(UP), count: 1 }], &mut NoLengths);
        assert_eq!((track.now(6.0).lift, track.now(16.0).lift, track.last().z), (10.0, 0.0, 0.5));
    }

    #[test]
    fn a_character_with_a_kept_facing_walks_backwards() {
        let mut track = start();
        track.follow(0, 0, &[Order::Command { code: 50, facing: 0, count: 1 }, Order::Command { code: 13, facing: i32::from(UP), count: 1 }], &mut NoLengths);
        assert_eq!((track.last().facing, track.last().z), (DOWN, 0.5));
    }

    #[test]
    fn a_turn_is_smooth_and_a_mark_goes_away() {
        let mut track = start();
        track.follow(0, 0, &[Order::Command { code: 6, facing: i32::from(RIGHT), count: 1 }, Order::Command { code: 57, facing: 0, count: 1 }], &mut NoLengths);
        assert_eq!(track.now(4.0).turn, 45.0);
        assert!(track.now(10.0).mark.is_some_and(|m| m.0 == Mark::Exclamation) && track.now(60.0).mark.is_none());
    }
}
