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

//! The animations of the bones that a model file (BCH) holds: the motions of the Soaring (Latios, Latias, the riders, the effects).
//!
//! The animations of a file are in the table 8 of its content. An animation has its name, its flags (the bit 0 says that it loops),
//! its number of frames (a float at 8), then the list of its elements (0x0c) and their number (0x10). An element moves one bone: its
//! name, the kind of the animation (u16 at 6: 4 for angles, 7 for a quaternion) and its flags (u32 at 8).
//!
//! **Angles** (kind 4): 9 words from 0x0c, the scale, the rotation (angles x, y, z) and the translation, each with three numbers. A
//! number is a constant (the bit of the flags is set), a curve (see `animation::read_curve`) or missing (the bit 16 + number is set: the
//! bone keeps the value of the model). Bits 9 to 11 say that the angles are constants, bits 13 to 15 the same for the translation.
//!
//! **Quaternion** (kind 7): the element is 0x18 bytes: the scale (0x0c, always 0), the place of the rotation (0x10) and the place of the
//! translation (0x14). The bits of the flags: 0 the translation is a constant (three floats), 1 the rotation is a constant (four floats:
//! x, y, z, w), 3 there is no translation, 4 no rotation, 5 no scale. Else the place is a curve: its first frame and its last frame
//! (floats), a word that the game does not need, the place of the values (0x0c) and their number (0x10): one value for each frame.

use crate::animation::{read_curve, Curve};
use crate::model::{Bone, File};
use crate::posing::{rotation_quaternion, rotation_zyx, BoneValues};

/// The table of the animations of the bones.
const TABLE: usize = 8;
/// The kinds of animation of an element.
const ANGLES: u16 = 4;
const QUATERNION: u16 = 7;

/// Three numbers of a bone that change.
#[derive(Clone, Debug, PartialEq)]
pub enum Vector {
    /// The bone keeps the value of the model.
    Missing,
    /// One curve for each number: `None` keeps the value of the model.
    Curves([Option<Curve>; 3]),
    /// One value for each frame, from the frame `first`.
    Samples { first: f32, values: Vec<[f32; 3]> },
}

/// The rotation of a bone that changes.
#[derive(Clone, Debug, PartialEq)]
pub enum Rotation {
    Missing,
    /// Three angles (x, y, z), in radians.
    Angles([Option<Curve>; 3]),
    /// One quaternion (x, y, z, w) for each frame, from the frame `first`.
    Quaternions { first: f32, values: Vec<[f32; 4]> },
}

/// What an animation does to one bone.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub bone: String,
    pub scale: Vector,
    pub rotation: Rotation,
    pub translation: Vector,
}

/// The animation of the bones of a model.
#[derive(Clone, Debug, PartialEq)]
pub struct Animation {
    pub name: String,
    /// The last frame. The frames count from 0.
    pub frames: f32,
    pub looped: bool,
    pub tracks: Vec<Track>,
}

/// The names of the animations of a model file, without reading their curves.
pub fn names(data: &[u8]) -> Result<Vec<String>, String> {
    let file = File::new(data)?;
    let (list, count) = (file.u32(file.content + 12 * TABLE)? as usize, file.u32(file.content + 12 * TABLE + 4)? as usize);
    (0..count.min(256)).map(|n| Ok(file.name(file.u32(file.content + file.u32(file.content + list + 4 * n)? as usize)?))).collect()
}

/// The animations of the bones of a model file: none when the file has none.
pub fn read(data: &[u8]) -> Result<Vec<Animation>, String> {
    let file = File::new(data)?;
    let content = file.content;
    let (list, count) = (file.u32(content + 12 * TABLE)? as usize, file.u32(content + 12 * TABLE + 4)? as usize);
    let mut found = Vec::new();
    for number in 0..count.min(256) {
        let at = content + file.u32(content + list + 4 * number)? as usize;
        let (name, flags, frames) = (file.name(file.u32(at)?), file.u32(at + 4)?, file.f32(at + 8)?);
        let (elements, length) = (file.u32(at + 0x0c)? as usize, file.u32(at + 0x10)? as usize);
        let mut tracks = Vec::new();
        for element in 0..length.min(1024) {
            let place = content + file.u32(content + elements + 4 * element)? as usize;
            tracks.push(read_track(&file, place)?);
        }
        found.push(Animation { name, frames, looped: flags & 1 != 0, tracks });
    }
    Ok(found)
}

fn read_track(file: &File, at: usize) -> Result<Track, String> {
    let (bone, kind, flags) = (file.name(file.u32(at)?), file.u16(at + 6)?, file.u32(at + 8)?);
    let bit = |n: u32| n < 32 && flags >> n & 1 != 0;
    match kind {
        ANGLES => {
            let numbers = |first: usize, constant: u32, missing: u32| -> Result<[Option<Curve>; 3], String> {
                let mut found: [Option<Curve>; 3] = [None, None, None];
                for axis in 0..3 {
                    let word = at + 0x0c + 4 * (first + axis);
                    found[axis] = if bit(missing + axis as u32) {
                        None
                    } else if bit(constant + axis as u32) {
                        Some(Curve::Constant(file.f32(word)?))
                    } else {
                        read_curve(file, file.content + file.u32(word)? as usize)?
                    };
                }
                Ok(found)
            };
            let as_vector = |curves: [Option<Curve>; 3]| if curves.iter().all(Option::is_none) { Vector::Missing } else { Vector::Curves(curves) };
            let rotation = numbers(3, 9, 19)?;
            Ok(Track {
                bone,
                // The numbers of the scale have no bit of constant in the files: a scale is a curve or it is missing.
                scale: as_vector(numbers(0, 32, 16)?),
                rotation: if rotation.iter().all(Option::is_none) { Rotation::Missing } else { Rotation::Angles(rotation) },
                translation: as_vector(numbers(6, 13, 22)?),
            })
        }
        QUATERNION => {
            let rotation = if bit(4) {
                Rotation::Missing
            } else if bit(1) {
                let place = file.content + file.u32(at + 0x10)? as usize;
                Rotation::Quaternions { first: 0.0, values: vec![[file.f32(place)?, file.f32(place + 4)?, file.f32(place + 8)?, file.f32(place + 12)?]] }
            } else {
                let (first, place, count) = dense(file, file.content + file.u32(at + 0x10)? as usize)?;
                let values = (0..count).map(|k| Ok([file.f32(place + 16 * k)?, file.f32(place + 16 * k + 4)?, file.f32(place + 16 * k + 8)?, file.f32(place + 16 * k + 12)?])).collect::<Result<Vec<_>, String>>()?;
                Rotation::Quaternions { first, values }
            };
            let translation = if bit(3) {
                Vector::Missing
            } else if bit(0) {
                let place = file.content + file.u32(at + 0x14)? as usize;
                Vector::Samples { first: 0.0, values: vec![[file.f32(place)?, file.f32(place + 4)?, file.f32(place + 8)?]] }
            } else {
                let (first, place, count) = dense(file, file.content + file.u32(at + 0x14)? as usize)?;
                let values = (0..count).map(|k| Ok([file.f32(place + 12 * k)?, file.f32(place + 12 * k + 4)?, file.f32(place + 12 * k + 8)?])).collect::<Result<Vec<_>, String>>()?;
                Vector::Samples { first, values }
            };
            Ok(Track { bone, scale: Vector::Missing, rotation, translation })
        }
        other => Err(format!("The animation of the bone {bone} has a kind that the reader does not know ({other}).")),
    }
}

/// The header of a list of values with one value for each frame: the first frame, the place of the values and their number.
fn dense(file: &File, at: usize) -> Result<(f32, usize, usize), String> {
    let (first, last) = (file.f32(at)?, file.f32(at + 4)?);
    let (place, count) = (file.content + file.u32(at + 0x0c)? as usize, file.u32(at + 0x10)? as usize);
    if count == 0 || count > 0x4000 || (last - first).round() as usize + 1 != count {
        return Err(format!("A list of values of an animation does not have one value for each frame ({count} values from {first} to {last})."));
    }
    Ok((first, place, count))
}

impl Vector {
    fn at(&self, frame: f32) -> Option<[Option<f32>; 3]> {
        match self {
            Vector::Missing => None,
            Vector::Curves(curves) => Some(std::array::from_fn(|axis| curves[axis].as_ref().map(|curve| curve.at(frame)))),
            Vector::Samples { first, values } => {
                let (a, b, t) = sample_place(*first, values.len(), frame);
                Some(std::array::from_fn(|axis| Some(values[a][axis] + (values[b][axis] - values[a][axis]) * t)))
            }
        }
    }
}

/// The two values around a frame and the part of the way between them.
fn sample_place(first: f32, count: usize, frame: f32) -> (usize, usize, f32) {
    let place = (frame - first).clamp(0.0, count.saturating_sub(1) as f32);
    let a = place.floor() as usize;
    (a, (a + 1).min(count - 1), place - a as f32)
}

impl Animation {
    /// The values of each bone of a model at a frame: `None` for a bone that the animation does not move. A number that the animation does
    /// not give keeps the value of the model. The bones are found by their names.
    pub fn values(&self, bones: &[Bone], frame: f32) -> Vec<Option<BoneValues>> {
        bones
            .iter()
            .map(|bone| {
                let track = self.tracks.iter().find(|t| t.bone == bone.name)?;
                let translation = track.translation.at(frame).map_or(bone.translation, |v| std::array::from_fn(|axis| v[axis].unwrap_or(bone.translation[axis])));
                let scale = track.scale.at(frame).map_or(bone.scale, |v| std::array::from_fn(|axis| v[axis].unwrap_or(bone.scale[axis])));
                let rotation = match &track.rotation {
                    Rotation::Missing => rotation_zyx(bone.rotation),
                    Rotation::Angles(curves) => rotation_zyx(std::array::from_fn(|axis| curves[axis].as_ref().map_or(bone.rotation[axis], |c| c.at(frame)))),
                    Rotation::Quaternions { first, values } => {
                        let (a, b, t) = sample_place(*first, values.len(), frame);
                        // The short way between two quaternions.
                        let sign = if (0..4).map(|k| values[a][k] * values[b][k]).sum::<f32>() < 0.0 { -1.0 } else { 1.0 };
                        rotation_quaternion(std::array::from_fn(|k| values[a][k] + (values[b][k] * sign - values[a][k]) * t))
                    }
                };
                Some(BoneValues { translation, rotation, scale })
            })
            .collect()
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn a_constant_quaternion_and_a_curve_of_angles_are_sampled() {
        let bone = Bone { name: "A".into(), parent: None, scale: [1.0; 3], rotation: [0.0, 0.0, 0.0], translation: [1.0, 2.0, 3.0], compensates: false };
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let animation = Animation {
            name: "x".into(),
            frames: 10.0,
            looped: false,
            tracks: vec![Track { bone: "A".into(), scale: Vector::Missing, rotation: Rotation::Quaternions { first: 0.0, values: vec![[0.0, 0.0, half, half]] }, translation: Vector::Samples { first: 0.0, values: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]] } }],
        };
        let values = animation.values(&[bone], 0.5);
        let one = values[0].expect("the bone moves");
        // The translation goes from 0 to 10 in one frame (two values: frames 0 and 1).
        assert!((one.translation[0] - 5.0).abs() < 1e-4, "{:?}", one.translation);
        assert!((one.rotation[1][0] - 1.0).abs() < 1e-4, "a quarter turn around z turns x into y");
    }
}
