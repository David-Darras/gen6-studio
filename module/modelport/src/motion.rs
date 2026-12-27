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

//! The motions (GMP): a pack that holds the pose of rest of the skeleton and a motion for each slot of the template pack.
//!
//! A model without an animation stays in its rest pose (its T-pose): the first entry of the pack is the pose of rest, and every other slot of
//! the template is a motion of one frame that keeps the pose of rest.

use crate::skeleton::Joint;
use std::collections::HashMap;

/// The curve kinds that the game knows: a constant, the value of the pose of rest, data, a spline.
const CURVE_CONSTANT_ZERO: u32 = 0;
const CURVE_CONSTANT_BASE_POSE: u32 = 1;

/// The joints under the origin in depth-first order: the name and the place of the parent.
pub fn skeleton_order(joints: &[Joint]) -> Vec<(String, Option<usize>)> {
    let mut children: HashMap<&str, Vec<&str>> = HashMap::new();
    for joint in joints {
        children.entry(joint.parent.as_str()).or_default().push(joint.name.as_str());
    }
    let root = if joints.iter().any(|j| j.name == "Origin") { "Origin" } else { joints[0].name.as_str() };
    let mut order: Vec<(String, Option<usize>)> = Vec::new();
    fn walk<'a>(name: &'a str, parent: Option<usize>, children: &HashMap<&'a str, Vec<&'a str>>, order: &mut Vec<(String, Option<usize>)>) {
        let index = order.len();
        order.push((name.to_string(), parent));
        for child in children.get(name).into_iter().flatten() {
            walk(child, Some(index), children, order);
        }
    }
    walk(root, None, &children, &mut order);
    order
}

type Matrix34 = [[f64; 4]; 3];

pub(crate) fn rot_zyx(rx: f64, ry: f64, rz: f64) -> [[f64; 3]; 3] {
    let (cx, sx, cy, sy, cz, sz) = (rx.cos(), rx.sin(), ry.cos(), ry.sin(), rz.cos(), rz.sin());
    let mul = |a: &[[f64; 3]; 3], b: &[[f64; 3]; 3]| -> [[f64; 3]; 3] {
        let mut out = [[0.0; 3]; 3];
        for i in 0..3 {
            for j in 0..3 {
                out[i][j] = (0..3).fold(0.0, |sum, k| sum + a[i][k] * b[k][j]);
            }
        }
        out
    };
    let rxm = [[1.0, 0.0, 0.0], [0.0, cx, -sx], [0.0, sx, cx]];
    let rym = [[cy, 0.0, sy], [0.0, 1.0, 0.0], [-sy, 0.0, cy]];
    let rzm = [[cz, -sz, 0.0], [sz, cz, 0.0], [0.0, 0.0, 1.0]];
    mul(&rzm, &mul(&rym, &rxm))
}

fn local_matrix(joint: &Joint) -> Matrix34 {
    let r = rot_zyx(joint.rot[0], joint.rot[1], joint.rot[2]);
    std::array::from_fn(|i| [r[i][0] * joint.scale[0] as f64, r[i][1] * joint.scale[1] as f64, r[i][2] * joint.scale[2] as f64, joint.trans[i] as f64])
}

fn mul34(a: &Matrix34, b: &Matrix34) -> Matrix34 {
    let mut out = [[0.0; 4]; 3];
    for i in 0..3 {
        for j in 0..4 {
            out[i][j] = (0..3).fold(0.0, |sum, k| sum + a[i][k] * b[k][j]) + if j == 3 { a[i][3] } else { 0.0 };
        }
    }
    out
}

fn quat_from_matrix(m: &Matrix34) -> [f64; 4] {
    let trace = m[0][0] + m[1][1] + m[2][2];
    if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        [(m[2][1] - m[1][2]) / s, (m[0][2] - m[2][0]) / s, (m[1][0] - m[0][1]) / s, 0.25 * s]
    } else if m[0][0] > m[1][1] && m[0][0] > m[2][2] {
        let s = (1.0 + m[0][0] - m[1][1] - m[2][2]).sqrt() * 2.0;
        [0.25 * s, (m[0][1] + m[1][0]) / s, (m[0][2] + m[2][0]) / s, (m[2][1] - m[1][2]) / s]
    } else if m[1][1] > m[2][2] {
        let s = (1.0 + m[1][1] - m[0][0] - m[2][2]).sqrt() * 2.0;
        [(m[0][1] + m[1][0]) / s, 0.25 * s, (m[1][2] + m[2][1]) / s, (m[0][2] - m[2][0]) / s]
    } else {
        let s = (1.0 + m[2][2] - m[0][0] - m[1][1]).sqrt() * 2.0;
        [(m[0][2] + m[2][0]) / s, (m[1][2] + m[2][1]) / s, 0.25 * s, (m[1][0] - m[0][1]) / s]
    }
}

/// The base pose: the skeleton under `Origin` (the number of joints, the parent and the size of the subtree of each joint, the names) then the
/// local translation and the world quaternion of each joint.
pub fn base_pose(joints: &[Joint], order: &[(String, Option<usize>)]) -> Vec<u8> {
    let by_name: HashMap<&str, &Joint> = joints.iter().map(|j| (j.name.as_str(), j)).collect();
    let mut world: HashMap<&str, Matrix34> = HashMap::new();
    for joint in joints {
        let local = local_matrix(joint);
        let matrix = match world.get(joint.parent.as_str()) {
            Some(parent) => mul34(parent, &local),
            None => local,
        };
        world.insert(joint.name.as_str(), matrix);
    }
    let n = order.len();
    let mut out = vec![n as u8, 0];
    for i in 1..n {
        // The size of the subtree, with the joint itself.
        let (mut stack, mut size) = (vec![i], 0u8);
        while let Some(current) = stack.pop() {
            size += 1;
            stack.extend((0..n).filter(|&k| order[k].1 == Some(current)));
        }
        out.extend_from_slice(&[order[i].1.unwrap_or(0) as u8, 0, size]);
    }
    for (name, _) in &order[1..] {
        out.extend_from_slice(name.as_bytes());
        out.push(0);
    }
    out.push(0);
    while out.len() % 4 != 0 {
        out.push(0);
    }
    for (name, _) in order {
        let joint = by_name[name.as_str()];
        let q = quat_from_matrix(&world[name.as_str()]);
        for v in joint.trans.iter().map(|&v| v as f64).chain(q) {
            out.extend_from_slice(&(v as f32).to_le_bytes());
        }
    }
    out.extend_from_slice(&[0; 4]);
    out
}

/// A motion of one frame that keeps the pose of rest of every joint.
pub fn still_motion(order: &[(String, Option<usize>)]) -> Vec<u8> {
    // The two curves of the locator, then three curves (translation, rotation, scale) for each joint: all at the base pose.
    let mut kinds = vec![CURVE_CONSTANT_ZERO, CURVE_CONSTANT_ZERO];
    kinds.extend(std::iter::repeat(CURVE_CONSTANT_BASE_POSE).take(3 * order.len()));
    let frames: u16 = 1;
    let mut out = Vec::new();
    out.extend_from_slice(&(kinds.len() as u16).to_le_bytes());
    out.extend_from_slice(&frames.to_le_bytes());
    for group in kinds.chunks(8) {
        let mut v = 0u32;
        for (i, kind) in group.iter().enumerate() {
            v |= kind << (3 * i);
        }
        out.extend_from_slice(&v.to_le_bytes()[..3]);
    }
    while out.len() % 4 != 0 {
        out.push(0);
    }
    out
}

/// The motions of the first entrance: jump out, falling loop, landing.
const ENTRANCE: std::ops::RangeInclusive<usize> = 3..=5;
/// The frames of each motion of an entrance that is made: as short as it can be seen.
const ENTRANCE_FRAMES: u8 = 2;

/// Gives a short first entrance to the file of the battle motions of a model that has none of its own: a motion of the entrance that
/// is absent, or that only repeats the first idle motion, holds the first pose of that idle motion for a moment.
pub fn short_entrance(file: &[u8]) -> Result<Vec<u8>, String> {
    let mut files: Vec<Vec<u8>> = crate::pc::entries(file)?.into_iter().map(<[u8]>::to_vec).collect();
    let pack = files.first_mut().ok_or("A motion pack is empty.")?;
    let word = |data: &[u8], at: usize| data.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize).ok_or_else(|| "A motion pack is cut.".to_string());
    let count = word(pack, 0)?;
    // The entry 0 is the pose of rest, the entry k is the motion k - 1, and the last offset is the end of the pack.
    let starts = (0..=count).map(|i| word(pack, 4 + 4 * i)).collect::<Result<Vec<_>, _>>()?;
    if count < ENTRANCE.end() + 2 {
        return Ok(file.to_vec());
    }
    let mut entries: Vec<Vec<u8>> = (0..count)
        .map(|k| match starts[k] {
            0 => Vec::new(),
            start => {
                let end = starts.iter().copied().filter(|&next| next > start).min().unwrap_or(pack.len());
                pack.get(start..end).map(<[u8]>::to_vec).unwrap_or_default()
            }
        })
        .collect();
    let idle = entries[1].clone();
    if idle.is_empty() {
        return Ok(file.to_vec());
    }
    let absent: Vec<usize> = ENTRANCE.map(|motion| motion + 1).filter(|&k| entries[k].is_empty() || entries[k] == idle).collect();
    if absent.is_empty() {
        return Ok(file.to_vec());
    }
    let held = gen6_core::motion::MotionPack::parse(pack)?.motion(0)?.held(ENTRANCE_FRAMES);
    for k in absent {
        entries[k].clone_from(&held);
    }
    let header = 4 + 4 * (count + 1);
    let (mut body, mut offsets) = (Vec::new(), Vec::new());
    for entry in &entries {
        if entry.is_empty() {
            offsets.push(0);
            continue;
        }
        while (header + body.len()) % 4 != 0 {
            body.push(0);
        }
        offsets.push(header + body.len());
        body.extend_from_slice(entry);
    }
    offsets.push(header + body.len());
    let mut made = (count as u32).to_le_bytes().to_vec();
    offsets.iter().for_each(|&offset| made.extend_from_slice(&(offset as u32).to_le_bytes()));
    made.extend_from_slice(&body);
    *pack = made;
    Ok(crate::pc::pack(&files))
}

/// Makes the motions of a file of motions again with `change`, and writes the motions that are the same one time: their slots give the same
/// place. Gives `None` when the file does not hold motions, or when it would not be smaller.
fn rewrite(file: &[u8], change: impl Fn(usize, &[u8]) -> Option<Vec<u8>>) -> Option<Vec<u8>> {
    let mut files: Vec<Vec<u8>> = crate::pc::entries(file).ok()?.into_iter().map(<[u8]>::to_vec).collect();
    let pack = files.first_mut()?;
    let word = |at: usize| pack.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let count = word(0).filter(|count| (2..=1024).contains(count))?;
    let header = 4 + 4 * (count + 1);
    let places = (0..count).map(|k| word(4 + 4 * k)).collect::<Option<Vec<_>>>()?;
    let end = word(4 + 4 * count).filter(|&end| end <= pack.len())?;
    let mut starts: Vec<usize> = places.iter().copied().filter(|&place| place != 0).collect();
    starts.sort_unstable();
    starts.dedup();
    if starts.first().is_some_and(|&first| first < header) || starts.last().is_some_and(|&last| last >= end) {
        return None;
    }
    let mut body: Vec<u8> = Vec::new();
    let mut written: HashMap<Vec<u8>, usize> = HashMap::new();
    let mut moved: HashMap<usize, usize> = HashMap::new();
    for (k, &start) in starts.iter().enumerate() {
        let entry = &pack[start..starts.get(k + 1).copied().unwrap_or(end)];
        let slot = places.iter().position(|&place| place == start)?;
        let entry = change(slot, entry).unwrap_or_else(|| entry.to_vec());
        let place = match written.get(&entry) {
            Some(&place) => place,
            None => {
                body.resize(body.len().next_multiple_of(4), 0);
                let place = header + body.len();
                body.extend_from_slice(&entry);
                written.insert(entry, place);
                place
            }
        };
        moved.insert(start, place);
    }
    let mut made = (count as u32).to_le_bytes().to_vec();
    for place in places.iter().map(|place| moved.get(place).copied().unwrap_or(0)).chain([header + body.len()]) {
        made.extend_from_slice(&(place as u32).to_le_bytes());
    }
    made.extend_from_slice(&body);
    if made.len() >= pack.len() {
        return None;
    }
    *pack = made;
    Some(crate::pc::pack(&files))
}

/// The file of the motions of a model with each motion one time. The converted models repeat many motions, and the PC of the game has only
/// 3 MB for a model with its textures and its motions. Gives `None` when nothing repeats, or when the file does not hold motions.
pub fn share_motions(file: &[u8]) -> Option<Vec<u8>> {
    rewrite(file, |_, _| None)
}

/// How far a curve can go from its values when [`lighten_motions`] takes keys away: a part of the range of the curve.
const LIGHTER_STEPS: [f64; 5] = [0.005, 0.01, 0.015, 0.02, 0.03];

/// The file of the motions with less keys in the curves, so that it has `most` bytes at most. The tolerance grows step by step and stops
/// as soon as the file fits. A file that cannot fit comes back with the last step. Gives `None` when nothing has to change.
pub fn lighten_motions(file: &[u8], most: usize) -> Option<Vec<u8>> {
    if file.len() <= most {
        return None;
    }
    let pack = gen6_core::motion::MotionPack::parse(crate::pc::entries(file).ok()?.first()?).ok()?;
    let mut made = None;
    for step in LIGHTER_STEPS {
        made = rewrite(file, |slot, _| {
            // The first place is the pose of rest.
            let motion = pack.motion(slot.checked_sub(1)?).ok()?;
            let changed = motion.refitted(&|part, column| {
                // The smallest range: a part of a joint that almost does not move needs no key for its noise. The largest one: a joint
                // that makes a full turn stays exact.
                let (least, most) = match part {
                    gen6_core::motion::Part::Translation => (5.0, 40.0),
                    gen6_core::motion::Part::Rotation => (0.5, 1.5),
                    gen6_core::motion::Part::Scale | gen6_core::motion::Part::Model => (0.1, 1.0),
                };
                let (low, high) = column.iter().fold((f64::MAX, f64::MIN), |(low, high), &v| (low.min(v), high.max(v)));
                crate::animate::reduce_keys_with(column, step * (high - low).clamp(least, most))
            });
            Some(changed.bytes())
        });
        if made.as_ref().is_some_and(|made| made.len() <= most) {
            break;
        }
    }
    made
}

/// A motion pack with the slots of the template pack, every slot of the template that is used holding the pose of rest.
pub fn rest_pose_pack(template: &[u8], joints: &[Joint]) -> Result<Vec<u8>, String> {
    let order = skeleton_order(joints);
    let u32_at = |at: usize| -> Result<u32, String> { template.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).ok_or_else(|| "The motion pack of the template is cut.".to_string()) };
    let count = u32_at(0)? as usize;
    let offsets: Vec<u32> = (0..=count).map(|i| u32_at(4 + 4 * i)).collect::<Result<_, _>>()?;
    let still = still_motion(&order);
    let mut entries: Vec<Vec<u8>> = vec![base_pose(joints, &order)];
    for k in 1..count {
        entries.push(if offsets[k] == 0 { Vec::new() } else { still.clone() });
    }
    let header = 4 + 4 * (count + 1);
    let (mut body, mut starts): (Vec<u8>, Vec<u32>) = (Vec::new(), Vec::new());
    for entry in &entries {
        if entry.is_empty() {
            starts.push(0);
            continue;
        }
        while (header + body.len()) % 4 != 0 {
            body.push(0);
        }
        starts.push((header + body.len()) as u32);
        body.extend_from_slice(entry);
    }
    starts.push((header + body.len()) as u32);
    let mut out = (count as u32).to_le_bytes().to_vec();
    for start in starts {
        out.extend_from_slice(&start.to_le_bytes());
    }
    out.extend_from_slice(&body);
    Ok(out)
}

#[cfg(test)]
mod test {
    use super::*;

    /// A pack of motions with these entries (an empty one has no place).
    fn pack_of(entries: &[&[u8]]) -> Vec<u8> {
        let header = 4 + 4 * (entries.len() + 1);
        let (mut places, mut body) = (Vec::new(), Vec::new());
        for entry in entries {
            places.push(if entry.is_empty() { 0 } else { (header + body.len()) as u32 });
            body.extend_from_slice(entry);
        }
        places.push((header + body.len()) as u32);
        let mut out = (entries.len() as u32).to_le_bytes().to_vec();
        places.iter().for_each(|place| out.extend_from_slice(&place.to_le_bytes()));
        out.extend_from_slice(&body);
        out
    }

    #[test]
    fn a_motion_with_less_keys_stays_near_its_values() {
        // A long motion of one joint: two numbers for the model, a place that stays, a turn with a key at each frame, a size that stays.
        let frames = 300u16;
        let wave = |f: u16| (f32::from(f) / 40.0).sin();
        let slope = |f: u16| (f32::from(f) / 40.0).cos() * 30.0 / 40.0;
        let mut motion = [7u16.to_le_bytes(), frames.to_le_bytes()].concat();
        let kinds = [0u32, 0, 1, 7, 0, 0, 1].iter().enumerate().fold(0, |word, (i, kind)| word | kind << (3 * i));
        motion.extend_from_slice(&kinds.to_le_bytes());
        [frames - 1].into_iter().chain(1..frames).for_each(|number| motion.extend_from_slice(&number.to_le_bytes()));
        motion.resize(motion.len().next_multiple_of(4), 0);
        (0..=frames).flat_map(|f| [wave(f), slope(f)]).for_each(|value| motion.extend_from_slice(&value.to_le_bytes()));
        // The pose of rest: one joint, no name and no picture channel.
        let mut rest = [0; 64];
        rest[0] = 1;
        let file = crate::pc::pack(&[pack_of(&[&rest, &motion])]);
        let read = |file: &[u8]| gen6_core::motion::MotionPack::parse(crate::pc::entries(file).unwrap()[0]).unwrap().motion(0).unwrap();
        assert!(read(&file).bytes() == motion, "a motion that does not change keeps its bytes");
        assert!(lighten_motions(&file, file.len()).is_none(), "a file that fits stays as it is");
        let made = lighten_motions(&file, 1000).unwrap();
        assert!(made.len() <= 1000, "{} bytes", made.len());
        let after = read(&made);
        assert_eq!(after.frames, frames);
        for f in 0..=frames {
            let value = after.pose(1, f32::from(f)).joints[0].rotation.unwrap()[0];
            assert!((value - wave(f)).abs() < 0.05, "frame {f}: {value}");
        }
    }

    #[test]
    fn the_motions_that_are_the_same_are_written_one_time() {
        let (rest, one, two) = ([1u8; 8], [2u8; 400], [3u8; 200]);
        let other = vec![9u8; 40];
        let file = crate::pc::pack(&[pack_of(&[&rest, &one, &[], &two, &one, &one]), other.clone()]);
        let made = share_motions(&file).unwrap();
        assert!(made.len() + 700 < file.len());
        let parts = crate::pc::entries(&made).unwrap();
        assert!(parts[1].starts_with(&other));
        let word = |k: usize| u32::from_le_bytes(parts[0][4 * k..4 * k + 4].try_into().unwrap()) as usize;
        assert_eq!((word(0), word(3), word(5), word(6)), (6, 0, word(2), word(2)));
        assert_eq!(&parts[0][word(1)..word(1) + 8], &rest);
        assert_eq!(&parts[0][word(2)..word(2) + 400], &one);
        assert_eq!(&parts[0][word(4)..word(4) + 200], &two);
        // Nothing is left to share, and a file without motions stays as it is.
        assert!(share_motions(&made).is_none());
        assert!(share_motions(b"nope").is_none());
        assert!(share_motions(&crate::pc::pack(&[vec![7; 300]])).is_none());
    }
}
