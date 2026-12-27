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

//! What a script does to the objects of the map (the doors, the lifts, the machines), at each frame of the scene.

use gen6_overworld::ObjectState;
use std::collections::BTreeMap;

/// An animation that a script started: the frame of the scene, the frame of the animation, and its speed (0: it does not move).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Play {
    start: u32,
    from: f32,
    speed: f32,
    frames: f32,
    repeats: bool,
}

impl Play {
    fn at(&self, frame: f32) -> f32 {
        let at = self.from + self.speed * (frame - self.start as f32).max(0.0);
        if self.repeats && self.frames > 0.0 { at.rem_euclid(self.frames) } else { at.clamp(0.0, self.frames) }
    }

    /// The frame of the scene where the animation stops. One that plays again and again counts for one time.
    fn end(&self) -> u32 {
        let left = if self.speed > 0.0 { self.frames - self.from } else { self.from };
        if self.speed == 0.0 { self.start } else { self.start + (left / self.speed.abs()).max(0.0).ceil() as u32 }
    }
}

/// How a script starts an animation of an object.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Start {
    First,
    Last,
    /// Where it stopped.
    Stopped,
}

/// An object of the map from the start of the scene to its end.
#[derive(Clone, Debug, Default)]
pub struct ObjectTrack {
    hidden: Vec<(u32, bool)>,
    still: Vec<(u32, bool)>,
    /// The frame of the scene and the animation of each change. Without a `Play`, the object is as it was before.
    motions: Vec<(u32, usize, Option<Play>)>,
    stopped: BTreeMap<usize, f32>,
}

impl ObjectTrack {
    pub fn set_hidden(&mut self, frame: u32, hidden: bool) {
        self.hidden.push((frame, hidden));
    }

    /// The animations that always play stop, or go on.
    pub fn set_still(&mut self, frame: u32, still: bool) {
        self.still.push((frame, still));
    }

    fn last(&self, index: usize) -> Option<Play> {
        self.motions.iter().rev().find(|motion| motion.1 == index)?.2
    }

    /// An animation starts with a speed: a negative one plays it backward.
    pub fn play(&mut self, frame: u32, index: usize, (frames, repeats): (f32, bool), from: Start, speed: f32) {
        let from = match from {
            Start::First => 0.0,
            Start::Last => frames,
            Start::Stopped => self.stopped.get(&index).copied().unwrap_or(0.0),
        };
        self.motions.push((frame, index, Some(Play { start: frame, from, speed, frames, repeats })));
    }

    /// An animation stops where it is. When it goes away, the object is as before it.
    pub fn stop(&mut self, frame: u32, index: usize, goes: bool) {
        let Some(play) = self.last(index) else { return };
        let at = play.at(frame as f32);
        self.stopped.insert(index, at);
        self.motions.push((frame, index, (!goes).then_some(Play { start: frame, from: at, speed: 0.0, ..play })));
    }

    /// When the animation that plays is over.
    pub fn end(&self, index: usize) -> u32 {
        self.last(index).map_or(0, |play| play.end())
    }

    /// The object at a frame.
    pub fn at(&self, (column, row): (u16, u16), frame: f32) -> ObjectState {
        let now = |list: &[(u32, bool)]| list.iter().rev().find(|change| change.0 as f32 <= frame).is_some_and(|change| change.1);
        let mut motions: BTreeMap<usize, Option<Play>> = BTreeMap::new();
        for &(_, index, play) in self.motions.iter().filter(|motion| motion.0 as f32 <= frame) {
            motions.insert(index, play);
        }
        ObjectState { column, row, hidden: now(&self.hidden), still: now(&self.still), motions: motions.into_iter().filter_map(|(index, play)| Some((index, play?.at(frame)))).collect() }
    }
}

/// The tile that a script names with one number.
pub fn tile(handle: i32) -> (u16, u16) {
    ((handle as u32 >> 16) as u16, handle as u16)
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn a_door_opens_then_closes_from_where_it_stopped() {
        let mut door = ObjectTrack::default();
        door.play(10, 0, (20.0, false), Start::First, 2.0);
        assert_eq!(door.end(0), 20);
        let frame = |door: &ObjectTrack, at: f32| door.at((3, 4), at).motions.first().map(|motion| motion.1);
        assert_eq!((frame(&door, 5.0), frame(&door, 15.0), frame(&door, 40.0)), (None, Some(10.0), Some(20.0)));
        door.stop(15, 0, false);
        door.play(30, 0, (20.0, false), Start::Stopped, -1.0);
        assert_eq!((frame(&door, 25.0), frame(&door, 35.0), door.end(0)), (Some(10.0), Some(5.0), 40));
        door.stop(50, 0, true);
        door.set_hidden(50, true);
        assert!(door.at((3, 4), 60.0).motions.is_empty() && door.at((3, 4), 60.0).hidden && !door.at((3, 4), 49.0).hidden);
        assert_eq!(tile(3 << 16 | 4), (3, 4));
    }
}
