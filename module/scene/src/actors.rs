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

//! Where the characters of a scene are, frame after frame: their places at the start, then the walks, the turns and the
//! waits that the script asks for.

use std::collections::BTreeMap;

/// The number of the player in the scripts.
pub const PLAYER: i32 = 255;

/// The facings of the game.
pub const UP: u8 = 0;
pub const DOWN: u8 = 1;
pub const LEFT: u8 = 2;
pub const RIGHT: u8 = 3;

/// The place of a character: in tiles of the world (the middle of a tile ends with .5).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub x: f32,
    pub z: f32,
    pub facing: u8,
    pub visible: bool,
}

/// One order of movement.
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
        _ => return None,
    })
}

/// The frames of an order that does not move: a turn, a wait, a walk or a jump in place.
fn still_frames(code: i32) -> u32 {
    match code {
        2 | 27 | 47 => 32,
        3 | 28 | 32 | 46 => 16,
        4 => 14,
        5 => 12,
        6 | 29 | 33 | 44 => 8,
        7 | 30 | 43 => 4,
        31 | 42 => 2,
        41 => 1,
        45 => 15,
        _ => 0,
    }
}

/// The tiles and the frames of a jump.
fn jump(code: i32) -> Option<(f32, u32)> {
    Some(match code {
        35 => (1.0, 8),
        36 => (1.0, 16),
        37 => (2.0, 16),
        38 => (3.0, 16),
        39 | 40 => (3.0, 24),
        _ => return None,
    })
}

fn ahead(pose: Pose, facing: u8, tiles: f32) -> Pose {
    let (x, z) = match facing {
        UP => (0.0, -1.0),
        DOWN => (0.0, 1.0),
        LEFT => (-1.0, 0.0),
        _ => (1.0, 0.0),
    };
    Pose { x: pose.x + x * tiles, z: pose.z + z * tiles, facing, ..pose }
}

/// A change of a character between two frames.
#[derive(Clone, Copy, Debug)]
struct Change {
    start: u32,
    end: u32,
    to: Pose,
}

/// A character through the scene.
#[derive(Clone, Debug)]
pub struct Track {
    first: Pose,
    changes: Vec<Change>,
}

impl Track {
    pub fn new(first: Pose) -> Track {
        Track { first, changes: Vec::new() }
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

    pub fn at(&self, frame: f32) -> Pose {
        let mut pose = self.first;
        for change in &self.changes {
            if frame >= change.end as f32 {
                pose = change.to;
                continue;
            }
            if frame > change.start as f32 {
                let part = (frame - change.start as f32) / (change.end - change.start) as f32;
                pose = Pose { x: pose.x + (change.to.x - pose.x) * part, z: pose.z + (change.to.z - pose.z) * part, facing: change.to.facing, visible: change.to.visible };
            }
            break;
        }
        pose
    }

    fn add(&mut self, frame: u32, frames: u32, to: Pose) {
        let start = frame.max(self.end());
        self.changes.push(Change { start, end: start.saturating_add(frames), to });
    }

    /// Changes the place at once, at a frame.
    pub fn set(&mut self, frame: u32, change: impl FnOnce(&mut Pose)) {
        let mut to = self.last();
        change(&mut to);
        self.add(frame, 0, to);
    }

    /// Does the orders one after the other, from a frame.
    pub fn follow(&mut self, frame: u32, orders: &[Order]) {
        for &order in orders {
            let pose = self.last();
            match order {
                // The path of the game is not known: the walk goes along the columns first, then along the rows.
                Order::WalkTo { code, x, z } => {
                    let frames = walk_frames(code).unwrap_or(8);
                    let (x, z) = (x as f32 + 0.5, z as f32 + 0.5);
                    let across = (x - pose.x).abs();
                    if across > 0.0 {
                        let facing = if x < pose.x { LEFT } else { RIGHT };
                        self.add(frame, (across * frames as f32) as u32, Pose { x, facing, ..pose });
                    }
                    let pose = self.last();
                    let along = (z - pose.z).abs();
                    if along > 0.0 {
                        let facing = if z < pose.z { UP } else { DOWN };
                        self.add(frame, (along * frames as f32) as u32, Pose { z, facing, ..pose });
                    }
                }
                Order::Command { code, facing, count } => {
                    let facing = u8::try_from(facing).ok().filter(|f| *f <= RIGHT).unwrap_or(pose.facing);
                    let count = count.clamp(0, 500) as u32;
                    if let Some(frames) = walk_frames(code) {
                        self.add(frame, frames * count, ahead(pose, facing, count as f32));
                    } else if let Some((tiles, frames)) = jump(code) {
                        self.add(frame, frames, ahead(pose, facing, tiles));
                    } else if (1..=7).contains(&code) {
                        self.add(frame, still_frames(code), Pose { facing, ..pose });
                    } else if code == 48 || code == 49 {
                        self.add(frame, 0, Pose { visible: code == 49, ..pose });
                    } else {
                        self.add(frame, still_frames(code) * count.max(1), pose);
                    }
                }
            }
        }
    }
}

/// The characters of a scene, by their numbers.
pub type Tracks = BTreeMap<i32, Track>;

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn a_walk_takes_its_time() {
        let mut track = Track::new(Pose { x: 1.5, z: 1.5, facing: DOWN, visible: true });
        track.follow(10, &[Order::Command { code: 13, facing: i32::from(RIGHT), count: 2 }]);
        assert_eq!(track.end(), 26);
        assert_eq!(track.at(18.0).x, 2.5);
        track.follow(0, &[Order::WalkTo { code: 13, x: 3, z: 3 }]);
        assert_eq!((track.last().x, track.last().z, track.last().facing, track.end()), (3.5, 3.5, DOWN, 42));
    }
}
