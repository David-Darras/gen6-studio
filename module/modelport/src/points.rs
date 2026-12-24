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

//! The named points of a model: the places on the body that the game aims the camera and the effects at (the center, the top of
//! the head, the mouth...). A motion file keeps them after its pose of rest. A model without them makes the camera of a battle
//! look at the wrong place.

use gen6_core::motion::{node_key, MotionPack};

/// The byte after the pose of rest that says that the list of the points follows.
const HAS_POINTS: u8 = 1 << 5;

/// Each point: its name, its joint (the head, or the body), and its place in the box of the model. The place is given as parts
/// of the box: the side (-1 = the right side of the model, 1 = the left side), the height (0 = bottom, 1 = top) and the depth
/// (0 = middle, 1 = front).
const POINTS: [(&str, bool, [f32; 3]); 13] = [
    ("Center01", false, [0.0, 0.5, 0.0]),
    ("Front01", false, [0.0, 0.5, 1.0]),
    ("OverHead01", true, [0.0, 1.15, 0.0]),
    ("HeadCenter01", true, [0.0, 0.7, 0.0]),
    ("Eye01", true, [-0.3, 0.65, 0.9]),
    ("Eye02", true, [0.3, 0.65, 0.9]),
    ("Mouth01", true, [0.0, 0.5, 1.0]),
    ("Hand01", false, [-0.9, 0.4, 0.0]),
    ("Hand02", false, [0.9, 0.4, 0.0]),
    ("Foot01", false, [-0.5, 0.0, 0.0]),
    ("Foot02", false, [0.5, 0.0, 0.0]),
    ("Attack01_01", true, [0.0, 0.5, 1.0]),
    ("Shoot01_01", true, [0.0, 0.5, 1.2]),
];

/// The vector `v` turned by the quaternion `q` (x, y, z, w).
fn turn(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let axis = [q[0], q[1], q[2]];
    let t = cross(axis, v).map(|c| 2.0 * c);
    let u = cross(axis, t);
    std::array::from_fn(|i| v[i] + q[3] * t[i] + u[i])
}

/// Gives the named points and the collision box of a model to the files of a motion pack: the first one holds the motions,
/// the second one a box for each motion. `box_bytes` are the 6 numbers of the box, as the settings of the model hold them.
pub fn fit(entries: &mut [Vec<u8>], box_bytes: &[u8]) -> Result<(), String> {
    if box_bytes.len() != 24 {
        return Err("The box of the model is cut.".into());
    }
    let box_cm: [f32; 6] = std::array::from_fn(|i| f32::from_le_bytes([box_bytes[4 * i], box_bytes[4 * i + 1], box_bytes[4 * i + 2], box_bytes[4 * i + 3]]));
    let motions = entries.first_mut().ok_or("A motion pack is empty.")?;
    *motions = add(motions, box_cm)?;
    // The camera of the Box fits the collision box of the first motion: every motion that has a box gets the box of the model.
    if let Some(boxes) = entries.get_mut(1) {
        let whole = boxes.len() / 24 * 24;
        for chunk in boxes[..whole].chunks_mut(24) {
            if chunk.iter().any(|&b| b != 0) {
                chunk.copy_from_slice(box_bytes);
            }
        }
    }
    Ok(())
}

/// The motion file `pack` with the named points of a model whose box is `box_cm` (minimum then maximum, in centimetres). A file
/// that has points already is not changed.
pub fn add(pack: &[u8], box_cm: [f32; 6]) -> Result<Vec<u8>, String> {
    let motions = MotionPack::parse(pack)?;
    if !motions.nodes.is_empty() {
        return Ok(pack.to_vec());
    }
    let u32_at = |at: usize| pack.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize).ok_or("The motion file is cut.");
    let count = u32_at(0)?;
    let starts = (0..=count).map(|i| u32_at(4 + 4 * i)).collect::<Result<Vec<_>, _>>()?;
    // The pose of rest ends where the first motion starts, with four bytes at zero: no section follows it.
    let end = starts.iter().skip(1).copied().filter(|&at| at > starts[0]).min().ok_or("The motion file has no end.")?;
    if end < 4 || pack.get(end - 4..end) != Some(&[0; 4]) {
        return Err("The pose of rest of the motion file has another layout.".into());
    }

    let mut places: Vec<[f32; 3]> = Vec::with_capacity(motions.joints.len());
    for joint in &motions.joints {
        let place = match joint.parent {
            Some(parent) => {
                let moved = turn(motions.joints[parent].rotation, joint.translation);
                std::array::from_fn(|i| places[parent][i] + moved[i])
            }
            None => joint.translation,
        };
        places.push(place);
    }
    let named = |name: &str| motions.joints.iter().position(|j| j.name == name);
    let body = named("Waist").unwrap_or(0);
    let head = named("Head").unwrap_or(body);

    let mut section = vec![HAS_POINTS, POINTS.len() as u8];
    section.extend(POINTS.iter().map(|(_, on_head, _)| if *on_head { head } else { body } as u8));
    let start = end - 4;
    while (start + section.len()) % 4 != 0 {
        section.push(0);
    }
    for (name, on_head, [side, up, front]) in POINTS {
        let joint = if on_head { head } else { body };
        let point = [side * (box_cm[3] - box_cm[0]) / 2.0, box_cm[1] + up * (box_cm[4] - box_cm[1]), front * box_cm[5]];
        let from_joint: [f32; 3] = std::array::from_fn(|i| point[i] - places[joint][i]);
        // In the axes of the joint.
        let q = motions.joints[joint].rotation;
        let local = turn([-q[0], -q[1], -q[2], q[3]], from_joint);
        section.extend_from_slice(&node_key(name).to_le_bytes());
        for value in local {
            section.extend_from_slice(&value.to_le_bytes());
        }
    }

    let added = section.len() - 4;
    let mut out = pack[..start].to_vec();
    out.extend_from_slice(&section);
    out.extend_from_slice(&pack[end..]);
    for (i, &at) in starts.iter().enumerate() {
        if at >= end {
            out[4 + 4 * i..8 + 4 * i].copy_from_slice(&((at + added) as u32).to_le_bytes());
        }
    }
    Ok(out)
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::skeleton::Joint;

    #[test]
    fn the_points_are_where_the_box_says() {
        let joint = |name: &str, parent: &str, trans: [f32; 3], rot: [f64; 3]| Joint { name: name.into(), parent: parent.into(), trans, rot, scale: [1.0; 3] };
        let joints = [joint("Origin", "", [0.0; 3], [0.0; 3]), joint("Waist", "Origin", [0.0, 10.0, 0.0], [0.5, 0.3, 0.2]), joint("Head", "Waist", [0.0, 20.0, 5.0], [0.1, -0.4, 0.7])];
        // A motion file of the template with one motion.
        let mut template = 2u32.to_le_bytes().to_vec();
        for start in [16u32, 20, 24] {
            template.extend_from_slice(&start.to_le_bytes());
        }
        template.extend_from_slice(&[0; 8]);
        let pack = crate::motion::rest_pose_pack(&template, &joints).unwrap();
        let out = add(&pack, [-30.0, 0.0, -20.0, 30.0, 100.0, 40.0]).unwrap();
        let motions = MotionPack::parse(&out).unwrap();
        assert_eq!(motions.nodes.len(), POINTS.len());
        assert!(motions.motion(0).is_ok(), "the motions are still at their places");
        assert_eq!(add(&out, [0.0; 6]).unwrap(), out, "a file that has points keeps them");
        // The top of the head, from the head joint back to the space of the model.
        let node = motions.node("OverHead01").unwrap();
        let head = &motions.joints[node.joint];
        assert_eq!(head.name, "Head");
        let waist = &motions.joints[head.parent.unwrap()];
        let moved = turn(waist.rotation, head.translation);
        let back = turn(head.rotation, node.offset);
        let place: [f32; 3] = std::array::from_fn(|i| waist.translation[i] + moved[i] + back[i]);
        assert!((place[0]).abs() < 1e-3 && (place[1] - 115.0).abs() < 1e-3 && (place[2]).abs() < 1e-3, "{place:?}");
    }
}
