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

//! The models of Ultra Sun and Ultra Moon: the archive of the models, the skeleton of a model and its motions, written as motions of
//! Omega Ruby and Alpha Sapphire.
//!
//! The archive holds its table in file 0, then 9 files for each model: the model, its pictures, its shiny pictures, the pictures of its
//! touch zones, the battle motions, the Poké Refresh motions, the field motions, the Poké Finder motions and its settings.

use crate::animate::{Animation, BoneCurves, Curve, Slots};
use crate::skeleton::{euler_zyx, Joint};
use std::collections::HashMap;

/// The number of files of each model.
pub const FILES_PER_MODEL: usize = 9;
/// The place of the battle motions among the files of a model.
pub const BATTLE_FILE: usize = 4;
/// The place of the Poké Refresh motions, the Pokémon-Amie of these games.
pub const REFRESH_FILE: usize = 5;

/// The first bytes of a motion file.
const MOTION_MARK: [u8; 4] = [0, 0, 6, 0];
/// The flag of a model that takes its motions from another form.
const SHARES_MOTIONS: u8 = 1;
/// The flags of a species with a female model and with several forms.
const HAS_FEMALE: u8 = 2;
const HAS_FORMS: u8 = 4;

/// The table of the models.
pub struct Table {
    /// The first model, the number of models and the flags of each species.
    species: Vec<(usize, usize, u8)>,
    /// The flags and the source form of each model.
    models: Vec<(u8, u8)>,
}

impl Table {
    /// Reads file 0 of the archive. The number of files of the archive gives the number of models.
    pub fn parse(data: &[u8], files: usize) -> Result<Table, String> {
        let count = files.saturating_sub(1) / FILES_PER_MODEL;
        let mut species = Vec::new();
        let mut total = 0;
        while total < count {
            let entry = bytes(data, 4 * species.len(), 4)?;
            let models = usize::from(entry[2]);
            species.push((usize::from(u16::from_le_bytes([entry[0], entry[1]])), models, entry[3]));
            total += models;
        }
        // The list of the species can end with an empty entry before the list of the models.
        let mut first = 4 * species.len();
        while data.len().saturating_sub(first) > 2 * count && bytes(data, first, 4)?[2] == 0 {
            first += 4;
        }
        let models = (0..count).map(|k| bytes(data, first + 2 * k, 2).map(|b| (b[0], b[1]))).collect::<Result<_, _>>()?;
        Ok(Table { species, models })
    }

    /// The number of species of the table.
    pub fn species_count(&self) -> usize {
        self.species.len()
    }

    /// The model of a form of a species (the national number). The form 0 is the normal one.
    pub fn model(&self, species: usize, form: usize) -> Option<usize> {
        let &(first, count, flags) = self.species.get(species.checked_sub(1)?)?;
        if count == 0 {
            return None;
        }
        let place = if form > 0 && flags & HAS_FORMS != 0 { form + usize::from(flags & HAS_FEMALE != 0) } else { 0 };
        Some(first + if place < count { place } else { 0 })
    }

    /// The model whose motions a model uses.
    pub fn motion_model(&self, species: usize, model: usize) -> usize {
        match self.models.get(model) {
            Some(&(flags, source)) if flags & SHARES_MOTIONS != 0 => self.model(species, usize::from(source)).unwrap_or(model),
            _ => model,
        }
    }
}

fn bytes(data: &[u8], at: usize, length: usize) -> Result<&[u8], String> {
    at.checked_add(length).and_then(|end| data.get(at..end)).ok_or_else(|| "A file of a model of Ultra Sun and Ultra Moon is cut.".to_string())
}

fn word(data: &[u8], at: usize) -> Result<usize, String> {
    bytes(data, at, 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

fn half(data: &[u8], at: usize) -> Result<usize, String> {
    bytes(data, at, 2).map(|b| usize::from(u16::from_le_bytes([b[0], b[1]])))
}

fn float(data: &[u8], at: usize) -> Result<f32, String> {
    word(data, at).map(|v| f32::from_bits(v as u32))
}

/// A name with its length before it. Returns the name and the place after it.
fn name(data: &[u8], at: usize) -> Result<(String, usize), String> {
    let length = usize::from(bytes(data, at, 1)?[0]);
    let text = bytes(data, at + 1, length)?;
    Ok((String::from_utf8_lossy(text).trim_end_matches('\0').to_string(), at + 1 + length))
}

/// The joints of a model file (the first entry of the pack of the model).
pub fn joints(model: &[u8]) -> Result<Vec<Joint>, String> {
    // A header of 16 bytes, then sections: a name of 8 bytes, the length, 4 bytes, the content. The first section holds the model.
    let mut at = 32;
    // The lists of the names of the shaders, pictures, materials and meshes.
    for _ in 0..4 {
        at += 4 + 68 * word(model, at)?;
    }
    // The box of the model and its matrix, then the data of the user.
    at += 32 + 64;
    at += 16 + word(model, at)? + word(model, at + 4)?;
    let count = word(model, at)?;
    at += 16;
    let mut out = Vec::new();
    for _ in 0..count {
        let (own, next) = name(model, at)?;
        let (parent, next) = name(model, next)?;
        let next = next + 1;
        let mut values = [0f32; 9];
        for (k, value) in values.iter_mut().enumerate() {
            *value = float(model, next + 4 * k)?;
        }
        let [sx, sy, sz, rx, ry, rz, tx, ty, tz] = values;
        out.push(Joint { name: own, parent, scale: [sx, sy, sz], rot: [rx, ry, rz].map(f64::from), trans: [tx, ty, tz] });
        at = next + 36;
    }
    if out.is_empty() {
        return Err("A model file has no skeleton.".into());
    }
    Ok(out)
}

/// A curve of a motion file.
pub(crate) enum Source {
    /// The value of the pose of rest.
    Rest,
    Value(f64),
    /// The frame, the value and the slope of each key.
    Keys(Vec<(usize, f64, f64)>),
}

impl Source {
    pub(crate) fn at(&self, frame: usize) -> Option<f64> {
        let keys = match self {
            Source::Rest => return None,
            Source::Value(v) => return Some(*v),
            Source::Keys(keys) => keys,
        };
        let (first, last) = (keys.first()?, keys.last()?);
        if frame <= first.0 {
            return Some(first.1);
        }
        let after = keys.iter().position(|k| k.0 >= frame);
        let Some(after) = after else { return Some(last.1) };
        let (f0, v0, s0) = keys[after - 1];
        let (f1, v1, s1) = keys[after];
        let d = (f1 - f0) as f64;
        let t = (frame - f0) as f64 / d;
        let (t2, t3) = (t * t, t * t * t);
        Some((2.0 * t3 - 3.0 * t2 + 1.0) * v0 + (t3 - 2.0 * t2 + t) * d * s0 + (-2.0 * t3 + 3.0 * t2) * v1 + (t3 - t2) * d * s1)
    }
}

/// Reads a curve of the kind `kind`, and moves `at` after it. A motion of more than 255 frames writes its key frames on 2 bytes.
pub(crate) fn curve(data: &[u8], at: &mut usize, kind: usize, frames: usize) -> Result<Source, String> {
    Ok(match kind {
        0 => Source::Rest,
        1 | 2 => Source::Value((kind - 1) as f64),
        3 => {
            *at += 4;
            Source::Value(f64::from(float(data, *at - 4)?))
        }
        _ => {
            let count = word(data, *at)?;
            *at += 4;
            let width = if frames <= 255 { 1 } else { 2 };
            let times = bytes(data, *at, count.saturating_mul(width))?;
            let times: Vec<usize> = times.chunks_exact(width).map(|c| c.iter().rev().fold(0, |v, &b| v << 8 | usize::from(b))).collect();
            *at += count * width;
            while *at % 4 != 0 && bytes(data, *at, 1)?[0] == 0xFF {
                *at += 1;
            }
            let mut keys = Vec::with_capacity(count);
            if kind == 4 {
                // Values and slopes on 16 bits, with a scale and an offset for each.
                let [vs, vo, ss, so] = [float(data, *at)?, float(data, *at + 4)?, float(data, *at + 8)?, float(data, *at + 12)?].map(f64::from);
                *at += 16;
                for &time in &times {
                    let (v, s) = (half(data, *at)? as f64, half(data, *at + 2)? as f64);
                    *at += 4;
                    keys.push((time, v / 65535.0 * vs + vo, s / 65535.0 * ss + so));
                }
            } else {
                for &time in &times {
                    keys.push((time, f64::from(float(data, *at)?), f64::from(float(data, *at + 4)?)));
                    *at += 8;
                }
            }
            Source::Keys(keys)
        }
    })
}

/// The rotation of a quaternion (x, y, z, w) as a matrix.
fn matrix(q: [f64; 4]) -> [[f64; 3]; 3] {
    let [x, y, z, w] = q;
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
        [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
        [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
    ]
}

/// The motion of a motion file, for the joints of its model.
pub fn animation(motion: &[u8], joints: &[Joint], name_of_motion: &str) -> Result<Animation, String> {
    let mut head = None;
    let mut bones_at = None;
    // The sections: the kind, the length and the place of each.
    for k in 0..word(motion, 4)? {
        let (kind, at) = (word(motion, 8 + 12 * k)?, word(motion, 16 + 12 * k)?);
        match kind {
            0 => head = Some(word(motion, at)?),
            1 => bones_at = Some(at),
            _ => {}
        }
    }
    let frames = head.ok_or("A motion file has no header.")?;
    if frames > usize::from(u16::MAX) {
        return Err("A motion is too long.".into());
    }
    let mut bones = HashMap::new();
    let Some(start) = bones_at else { return Ok(Animation { name: name_of_motion.to_string(), frames, bones }) };
    let (count, names_length) = (word(motion, start)?, word(motion, start + 4)?);
    let mut at = start + 8;
    let mut names = Vec::new();
    for _ in 0..count {
        let (bone, next) = name(motion, at)?;
        names.push(bone);
        at = next;
    }
    let mut at = start + 8 + names_length;
    for bone in names {
        let (flags, length) = (word(motion, at)?, word(motion, at + 4)?);
        let mut inside = at + 8;
        at += 8 + length;
        // The scale, the rotation and the translation, three curves each.
        let mut curves = Vec::with_capacity(9);
        for k in 0..9 {
            curves.push(curve(motion, &mut inside, flags >> (3 * k) & 7, frames)?);
        }
        let Some(rest) = joints.iter().find(|j| j.name == bone) else { continue };
        let values = |first: usize, rest: [f64; 3], frame: usize| -> [f64; 3] { std::array::from_fn(|k| curves[first + k].at(frame).unwrap_or(rest[k])) };
        let euler = flags & 0x8000_0000 != 0;
        let mut rotation: [Vec<f64>; 3] = Default::default();
        let mut translation: [Vec<f64>; 3] = Default::default();
        for frame in 0..=frames {
            let r = values(3, rest.rot, frame);
            // A rotation is three angles, or the logarithm of a quaternion.
            let angles = if euler {
                r
            } else {
                let half_angle = r.iter().map(|v| v * v).sum::<f64>().sqrt();
                let scale = if half_angle == 0.0 { 0.0 } else { half_angle.sin() / half_angle };
                euler_zyx(&matrix([r[0] * scale, r[1] * scale, r[2] * scale, half_angle.cos()]))
            };
            let t = values(6, rest.trans.map(f64::from), frame);
            for k in 0..3 {
                rotation[k].push(angles[k]);
                translation[k].push(t[k]);
            }
        }
        // A scale that does not move is how these models hide the parts that a motion does not use. A scale that moves deforms the
        // converted model: the bone keeps the scale 1.
        let moving = (0..3).any(|k| matches!(curves[k], Source::Keys(_)));
        let scale = (!moving && (0..3).any(|k| matches!(curves[k], Source::Value(_)))).then(|| std::array::from_fn(|k| Curve::Const(curves[k].at(0).unwrap_or(f64::from(rest.scale[k])))));
        bones.insert(bone, BoneCurves { rotation: rotation.map(Curve::Keys), translation: translation.map(Curve::Keys), scale });
    }
    Ok(Animation { name: name_of_motion.to_string(), frames, bones })
}

/// The motion pack of the game from a motion pack of a model of Ultra Sun and Ultra Moon. `template` is a motion pack of Omega Ruby and
/// Alpha Sapphire: it gives the number of slots. Each motion of the source goes to its slot, also when the template leaves it empty; a
/// slot that only the template fills gets the first motion.
pub fn motion_pack(template: &[u8], joints: &[Joint], source: &[u8]) -> Result<Vec<u8>, String> {
    // The rest pose holds the number of joints and the size of each subtree in one byte.
    let held = crate::motion::skeleton_order(joints).len();
    if held > usize::from(u8::MAX) {
        return Err(format!("A skeleton of {held} joints: a motion file holds 255 at most."));
    }
    let mut animations = Vec::new();
    let mut table = HashMap::new();
    for (place, entry) in crate::pc::entries(source)?.into_iter().enumerate() {
        if entry.starts_with(&MOTION_MARK) {
            let own = format!("motion {place}");
            animations.push(animation(entry, joints, &own)?);
            table.insert(place, own);
        }
    }
    let count = word(template, 0)?;
    if count > 1024 {
        return Err("The motion pack of the template is wrong.".into());
    }
    // The builder fills the slots that have an offset: give one to every slot of the source and of the template.
    let mut header = template.get(..4).ok_or("The motion pack of the template is cut.")?.to_vec();
    for slot in 0..=count {
        let used = slot > 0 && slot < count && (word(template, 4 + 4 * slot)? != 0 || table.contains_key(&(slot - 1)));
        header.extend_from_slice(&u32::from(used).to_le_bytes());
    }
    let first = table.iter().min_by_key(|(&place, _)| place).map(|(_, own)| own.clone()).unwrap_or_default();
    crate::animate::build_pack(&header, joints, &animations, &Slots { table: &table, idle: &first, still_after_first: false })
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn a_table_gives_the_model_of_a_form() {
        // Two species: one model, then a female model and two forms.
        let data = [0, 0, 1, 1, 1, 0, 3, 7, 0, 0, 0, 0, 0, 0, 1, 0];
        let table = Table::parse(&data, 1 + 4 * FILES_PER_MODEL).unwrap();
        assert_eq!(table.species_count(), 2);
        assert_eq!(table.model(1, 0), Some(0));
        assert_eq!(table.model(2, 0), Some(1));
        assert_eq!(table.model(2, 1), Some(3));
        assert_eq!(table.model(3, 0), None);
        assert_eq!(table.motion_model(2, 3), 1);
    }

    #[test]
    fn a_curve_of_keys_passes_through_its_keys() {
        let curve = Source::Keys(vec![(0, 1.0, 0.0), (10, 3.0, 0.0)]);
        assert_eq!(curve.at(0), Some(1.0));
        assert_eq!(curve.at(5), Some(2.0));
        assert_eq!(curve.at(10), Some(3.0));
        assert_eq!(curve.at(20), Some(3.0));
        assert!(Source::Rest.at(0).is_none());
    }
}
