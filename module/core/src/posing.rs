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

//! Puts a model in a pose: the bones move, and the vertices follow the bones that move them.
//!
//! The model file holds the model in its rest pose. A pose (see `motion`) gives the translation, the rotation and
//! the scale of some bones. A bone that the pose does not name keeps the values of the file. The world matrix of a bone
//! is the world matrix of its parent times its own matrix (translation, then rotation z y x, then scale). A bone that
//! compensates (see `Bone::compensates`) does not take the size of its parent, only the move of its translation. A vertex goes
//! to the sum, over its bones, of the weight times the world matrix of the bone times the inverse of the world matrix of
//! the same bone in the rest pose.

use crate::model::{Bone, Model};
use crate::motion::{JointPose, MotionPack, Pose};
use std::borrow::Cow;
use std::collections::HashMap;

/// A matrix of 3 rows and 4 columns: a rotation with a scale, and a translation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine(pub [[f32; 4]; 3]);

impl Affine {
    pub const IDENTITY: Affine = Affine([[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]]);

    /// The matrix of a bone: scale first, then the rotation, then the translation.
    pub fn new(translation: [f32; 3], rotation: [[f32; 3]; 3], scale: [f32; 3]) -> Affine {
        Affine::with_parent_scale(translation, rotation, scale, [1.0; 3])
    }

    /// The same, for a bone that does not take the scale of its parent: the translation is in the space of the parent
    /// (so it is scaled), the rotation and the scale of the bone are not.
    pub fn with_parent_scale(translation: [f32; 3], rotation: [[f32; 3]; 3], scale: [f32; 3], parent_scale: [f32; 3]) -> Affine {
        let mut m = [[0.0; 4]; 3];
        for row in 0..3 {
            for column in 0..3 {
                m[row][column] = rotation[row][column] / parent_scale[row] * scale[column];
            }
            m[row][3] = translation[row];
        }
        Affine(m)
    }

    /// `self` after `other`: the matrix that does `other` first.
    pub fn then(&self, other: &Affine) -> Affine {
        let (a, b) = (&self.0, &other.0);
        let mut m = [[0.0; 4]; 3];
        for row in 0..3 {
            for column in 0..4 {
                m[row][column] = a[row][0] * b[0][column] + a[row][1] * b[1][column] + a[row][2] * b[2][column] + if column == 3 { a[row][3] } else { 0.0 };
            }
        }
        Affine(m)
    }

    /// The matrix that undoes this one, or `None` when it flattens space (a scale of 0).
    pub fn inverse(&self) -> Option<Affine> {
        let m = &self.0;
        let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0]) + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
        if det.abs() < 1e-10 {
            return None;
        }
        let d = 1.0 / det;
        let mut inv = [[0.0; 4]; 3];
        inv[0][0] = (m[1][1] * m[2][2] - m[1][2] * m[2][1]) * d;
        inv[0][1] = (m[0][2] * m[2][1] - m[0][1] * m[2][2]) * d;
        inv[0][2] = (m[0][1] * m[1][2] - m[0][2] * m[1][1]) * d;
        inv[1][0] = (m[1][2] * m[2][0] - m[1][0] * m[2][2]) * d;
        inv[1][1] = (m[0][0] * m[2][2] - m[0][2] * m[2][0]) * d;
        inv[1][2] = (m[0][2] * m[1][0] - m[0][0] * m[1][2]) * d;
        inv[2][0] = (m[1][0] * m[2][1] - m[1][1] * m[2][0]) * d;
        inv[2][1] = (m[0][1] * m[2][0] - m[0][0] * m[2][1]) * d;
        inv[2][2] = (m[0][0] * m[1][1] - m[0][1] * m[1][0]) * d;
        for row in 0..3 {
            inv[row][3] = -(inv[row][0] * m[0][3] + inv[row][1] * m[1][3] + inv[row][2] * m[2][3]);
        }
        Some(Affine(inv))
    }

    pub fn point(&self, p: [f32; 3]) -> [f32; 3] {
        std::array::from_fn(|r| self.0[r][0] * p[0] + self.0[r][1] * p[1] + self.0[r][2] * p[2] + self.0[r][3])
    }

    pub fn direction(&self, d: [f32; 3]) -> [f32; 3] {
        std::array::from_fn(|r| self.0[r][0] * d[0] + self.0[r][1] * d[1] + self.0[r][2] * d[2])
    }
}

/// The rotation of three angles: around z, then y, then x (the matrix is `Rz · Ry · Rx`).
pub fn rotation_zyx(angles: [f32; 3]) -> [[f32; 3]; 3] {
    let ((sx, cx), (sy, cy), (sz, cz)) = (angles[0].sin_cos(), angles[1].sin_cos(), angles[2].sin_cos());
    [[cz * cy, cz * sy * sx - sz * cx, cz * sy * cx + sz * sx], [sz * cy, sz * sy * sx + cz * cx, sz * sy * cx - cz * sx], [-sy, cy * sx, cy * cx]]
}

/// The rotation of a quaternion (x, y, z, w).
pub fn rotation_quaternion(q: [f32; 4]) -> [[f32; 3]; 3] {
    let length = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt().max(1e-12);
    let [x, y, z, w] = q.map(|v| v / length);
    [[1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)], [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)], [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)]]
}

/// The quaternion (x, y, z, w) of a rotation without a scale: the opposite of [`rotation_quaternion`].
pub fn quaternion_of(m: &[[f32; 3]; 3]) -> [f32; 4] {
    // The biggest of the four numbers is found first: the other ones are divided by it.
    let big = [1.0 + m[0][0] - m[1][1] - m[2][2], 1.0 - m[0][0] + m[1][1] - m[2][2], 1.0 - m[0][0] - m[1][1] + m[2][2], 1.0 + m[0][0] + m[1][1] + m[2][2]];
    let best = (0..4).fold(3, |best, k| if big[k] > big[best] { k } else { best });
    let (xy, xz, yz) = (m[1][0] + m[0][1], m[0][2] + m[2][0], m[2][1] + m[1][2]);
    let (x, y, z) = (m[2][1] - m[1][2], m[0][2] - m[2][0], m[1][0] - m[0][1]);
    let q = match best {
        0 => [big[0], xy, xz, x],
        1 => [xy, big[1], yz, y],
        2 => [xz, yz, big[2], z],
        _ => [x, y, z, big[3]],
    };
    let length = q.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-12);
    q.map(|v| v / length)
}

fn transpose(m: [[f32; 3]; 3]) -> [[f32; 3]; 3] {
    std::array::from_fn(|r| std::array::from_fn(|c| m[c][r]))
}

fn multiply(a: [[f32; 3]; 3], b: [[f32; 3]; 3]) -> [[f32; 3]; 3] {
    std::array::from_fn(|r| std::array::from_fn(|c| a[r][0] * b[0][c] + a[r][1] * b[1][c] + a[r][2] * b[2][c]))
}

/// The world matrix of every bone, from the matrix of each bone itself. The parent of a bone can come after it.
fn worlds(bones: &[Bone], locals: &[Affine]) -> Vec<Affine> {
    let mut done: Vec<Option<Affine>> = vec![None; bones.len()];
    for start in 0..bones.len() {
        let mut chain = vec![start];
        while let Some(&last) = chain.last() {
            match bones[last].parent.filter(|&p| p < bones.len() && p != last) {
                Some(parent) if done[parent].is_none() && chain.len() <= bones.len() => chain.push(parent),
                _ => break,
            }
        }
        for &bone in chain.iter().rev() {
            if done[bone].is_some() {
                continue;
            }
            let parent = bones[bone].parent.filter(|&p| p < bones.len() && p != bone).and_then(|p| done[p]);
            done[bone] = Some(match parent {
                Some(parent) => parent.then(&locals[bone]),
                None => locals[bone],
            });
        }
    }
    done.into_iter().map(|w| w.unwrap_or(Affine::IDENTITY)).collect()
}

/// The world matrix of every bone in the rest pose of the file.
pub fn rest_worlds(bones: &[Bone]) -> Vec<Affine> {
    worlds(bones, &rest_locals(bones))
}

/// The scale that a bone with a scale of 0 has in the rest pose. An animation can open a bone that is flat in the file: with a scale of
/// exactly 0, all its vertices would be at one place, and their own places would be lost.
const FLAT: f32 = 1e-3;

/// The matrix of each bone in the rest pose of the file.
fn rest_locals(bones: &[Bone]) -> Vec<Affine> {
    let open = |scale: [f32; 3]| scale.map(|v| if v == 0.0 { FLAT } else { v });
    bones.iter().map(|b| Affine::with_parent_scale(b.translation, rotation_zyx(b.rotation), open(b.scale), removed_scale(b, b.parent.and_then(|p| bones.get(p)).map(|parent| parent.scale)))).collect()
}

/// The scale of the parent that a bone takes out of its own matrix.
fn removed_scale(bone: &Bone, parent: Option<[f32; 3]>) -> [f32; 3] {
    parent.filter(|_| bone.compensates).unwrap_or([1.0; 3])
}

/// What a pose gives to one bone: its translation, rotation and scale in the space of its parent bone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoneValues {
    pub translation: [f32; 3],
    pub rotation: [[f32; 3]; 3],
    pub scale: [f32; 3],
}

/// The pose where the joints that reach a place are there: the joint before them bends, and the one before turns to the place.
fn settled<'a>(pack: &MotionPack, pose: &'a Pose) -> Cow<'a, Pose> {
    if pack.reaching.is_empty() {
        return Cow::Borrowed(pose);
    }
    let mut out = pose.clone();
    for &end in &pack.reaching {
        let Some(place) = pose.joints.get(end).and_then(|state| state.translation) else { continue };
        let Some((bend, first)) = pack.joints[end].parent.and_then(|bend| Some((bend, pack.joints.get(bend)?.parent?))) else { continue };
        // The place and the turn of a joint in the model.
        let world = |pose: &Pose, joint: usize| {
            let mut line = vec![joint];
            while let Some(parent) = pack.joints[line[line.len() - 1]].parent.filter(|_| line.len() < pack.joints.len()) {
                line.push(parent);
            }
            line.iter().rev().fold(Affine::IDENTITY, |world, &at| {
                let (joint, state) = (&pack.joints[at], pose.joints.get(at).copied().unwrap_or_default());
                world.then(&Affine::with_parent_scale(state.translation.unwrap_or(joint.translation), joint_rotation(pack, at, &state), [1.0; 3], [1.0; 3]))
            })
        };
        out.joints[end].translation = None;
        let long = |v: [f32; 3]| v.iter().map(|c| c * c).sum::<f32>().sqrt();
        let (upper, lower) = (long(pack.joints[bend].translation), long(pack.joints[end].translation));
        let start = world(&out, first).point([0.0; 3]);
        let way: [f32; 3] = std::array::from_fn(|k| place[k] - start[k]);
        let reach = long(way).clamp((upper - lower).abs(), upper + lower);
        if upper * lower <= 0.0 || reach <= 0.0 {
            continue;
        }
        let angle = ((reach * reach - upper * upper - lower * lower) / (2.0 * upper * lower)).clamp(-1.0, 1.0).acos();
        out.joints[bend].rotation = Some([0.0, angle, 0.0]);
        // The first joint turns the shortest way from where the end is now to the place.
        let now = world(&out, end).point([0.0; 3]);
        let now: [f32; 3] = std::array::from_fn(|k| now[k] - start[k]);
        let turn = shortest_turn(now, way);
        let before = pack.joints[first].parent.map_or(Affine::IDENTITY, |parent| world(&out, parent)).0;
        let before: [[f32; 3]; 3] = std::array::from_fn(|r| std::array::from_fn(|c| before[r][c]));
        let own = joint_rotation(pack, first, &out.joints[first]);
        out.joints[first].rotation = Some(angles_zyx(multiply(transpose(before), multiply(turn, multiply(before, own)))));
    }
    Cow::Owned(out)
}

/// The rotation of a joint from its parent joint.
fn joint_rotation(pack: &MotionPack, joint: usize, state: &JointPose) -> [[f32; 3]; 3] {
    match state.rotation {
        Some(angles) => rotation_zyx(angles),
        None => {
            // The rest rotation is in the model: from the parent it is the parent turned back, then this one.
            let own = rotation_quaternion(pack.joints[joint].rotation);
            match pack.joints[joint].parent.and_then(|p| pack.joints.get(p)) {
                Some(parent) => multiply(transpose(rotation_quaternion(parent.rotation)), own),
                None => own,
            }
        }
    }
}

/// The rotation that turns a direction to another one by the shortest way.
fn shortest_turn(from: [f32; 3], to: [f32; 3]) -> [[f32; 3]; 3] {
    let unit = |v: [f32; 3]| v.map(|c| c / v.iter().map(|c| c * c).sum::<f32>().sqrt().max(1e-9));
    let (a, b) = (unit(from), unit(to));
    let [x, y, z] = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let w = 1.0 + a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let long = (x * x + y * y + z * z + w * w).sqrt();
    // Two opposite directions have no shortest way: nothing turns.
    if long < 1e-6 { rotation_quaternion([0.0, 0.0, 0.0, 1.0]) } else { rotation_quaternion([x / long, y / long, z / long, w / long]) }
}

/// The three angles of a rotation: the opposite of [`rotation_zyx`].
fn angles_zyx(m: [[f32; 3]; 3]) -> [f32; 3] {
    [m[2][1].atan2(m[2][2]), (-m[2][0]).clamp(-1.0, 1.0).asin(), m[1][0].atan2(m[0][0])]
}

/// The values that a pose gives to each bone of a model: `None` for a bone that no joint of the motion moves.
pub fn bone_values(model: &Model, pack: &MotionPack, pose: &Pose) -> Vec<Option<BoneValues>> {
    let bones = &model.bones;
    let pose = &*settled(pack, pose);
    let by_name: HashMap<&str, usize> = pack.joints.iter().enumerate().filter(|(_, j)| !j.name.is_empty()).map(|(i, j)| (j.name.as_str(), i)).collect();
    let origin = pack.joints.get(1).and_then(|j| bones.iter().find(|b| b.name == j.name)).and_then(|b| b.parent);
    bones
        .iter()
        .enumerate()
        .map(|(i, bone)| {
            let joint = if Some(i) == origin { Some(0) } else { by_name.get(bone.name.as_str()).copied() };
            let joint = joint.filter(|&j| j < pack.joints.len() && j < pose.joints.len())?;
            let (rest_joint, state) = (&pack.joints[joint], &pose.joints[joint]);
            let reach = rest_joint.translation.iter().fold(1.0f32, |m, c| m.max(c.abs())) * 100.0;
            let translation = state.translation.filter(|t| t.iter().all(|c| c.is_finite() && c.abs() <= reach)).unwrap_or(rest_joint.translation);
            let rotation = match state.rotation {
                Some(angles) => rotation_zyx(angles),
                None => {
                    let own = rotation_quaternion(rest_joint.rotation);
                    match rest_joint.parent.and_then(|p| pack.joints.get(p)) {
                        Some(parent) => multiply(transpose(rotation_quaternion(parent.rotation)), own),
                        None => own,
                    }
                }
            };
            Some(BoneValues { translation, rotation, scale: state.scale.unwrap_or(bone.scale) })
        })
        .collect()
}

/// The place in the bones of a model of each joint of a motion pack: the bone that the joint moves.
pub fn bone_of_joints(bones: &[Bone], pack: &MotionPack) -> Vec<Option<usize>> {
    // The first joint is the parent of the first named joint (the bone "Origin"), and has no name.
    let origin = pack.joints.get(1).and_then(|j| bones.iter().find(|b| b.name == j.name)).and_then(|b| b.parent);
    pack.joints.iter().enumerate().map(|(i, joint)| if i == 0 { origin } else { bones.iter().position(|b| b.name == joint.name) }).collect()
}

/// The matrix of each bone in the space of the model, in a pose of a motion pack. A game places its effects with them.
pub fn posed_worlds(model: &Model, pack: &MotionPack, pose: &Pose) -> Vec<Affine> {
    worlds(&model.bones, &posed_locals(&model.bones, pack, pose, &rest_locals(&model.bones)))
}

/// The matrix of each bone in the space of its parent bone, in a pose of a motion pack.
fn posed_locals(bones: &[Bone], pack: &MotionPack, pose: &Pose, rest: &[Affine]) -> Vec<Affine> {
    let pose = &*settled(pack, pose);
    let by_name: HashMap<&str, usize> = pack.joints.iter().enumerate().filter(|(_, j)| !j.name.is_empty()).map(|(i, j)| (j.name.as_str(), i)).collect();
    // The first joint is the parent of the first named joint (the bone "Origin"), and has no name.
    let origin = pack.joints.get(1).and_then(|j| bones.iter().find(|b| b.name == j.name)).and_then(|b| b.parent);
    let joint_of: Vec<Option<usize>> = bones.iter().enumerate().map(|(i, b)| if Some(i) == origin { Some(0) } else { by_name.get(b.name.as_str()).copied() }).collect();
    bones
        .iter()
        .enumerate()
        .map(|(i, bone)| {
            let Some(joint) = joint_of[i].filter(|&j| j < pack.joints.len() && j < pose.joints.len()) else { return rest[i] };
            let (rest_joint, state) = (&pack.joints[joint], &pose.joints[joint]);
            // Some joints that the game moves with a simulation (hair, vines) have values that are not meant to be used: a
            // translation far bigger than the joint itself keeps the translation of the rest pose.
            let reach = rest_joint.translation.iter().fold(1.0f32, |m, c| m.max(c.abs())) * 100.0;
            let translation = state.translation.filter(|t| t.iter().all(|c| c.is_finite() && c.abs() <= reach)).unwrap_or(rest_joint.translation);
            let rotation = match state.rotation {
                Some(angles) => rotation_zyx(angles),
                None => {
                    // The rest rotation is in the model: from the parent it is the parent turned back, then this one.
                    let own = rotation_quaternion(rest_joint.rotation);
                    match rest_joint.parent.and_then(|p| pack.joints.get(p)) {
                        Some(parent) => multiply(transpose(rotation_quaternion(parent.rotation)), own),
                        None => own,
                    }
                }
            };
            let parent_scale = removed_scale(bone, bone.parent.filter(|&p| p < bones.len()).map(|p| joint_of[p].and_then(|j| pose.joints.get(j)).and_then(|s| s.scale).unwrap_or(bones[p].scale)));
            Affine::with_parent_scale(translation, rotation, state.scale.unwrap_or(bone.scale), parent_scale)
        })
        .collect()
}

/// The model in a pose of a motion pack. The bones are matched by their names, and the first bone with the first joint.
pub fn posed(model: &Model, pack: &MotionPack, pose: &Pose) -> Model {
    let bones = &model.bones;
    let rest = rest_locals(bones);
    let locals = posed_locals(bones, pack, pose, &rest);
    skinned(model, &rest, &locals)
}

/// The model with the values of its bones (see [`BoneValues`]): `None` keeps the bone as the file has it. The animations of a model file
/// give such values.
pub fn posed_by_values(model: &Model, values: &[Option<BoneValues>]) -> Model {
    let rest = rest_locals(&model.bones);
    let locals = locals_by_values(&model.bones, values, &rest);
    skinned(model, &rest, &locals)
}

/// The matrix of each bone in the space of the model, with the values of its bones (see [`posed_by_values`]).
pub fn posed_worlds_by_values(model: &Model, values: &[Option<BoneValues>]) -> Vec<Affine> {
    worlds(&model.bones, &locals_by_values(&model.bones, values, &rest_locals(&model.bones)))
}

fn locals_by_values(bones: &[Bone], values: &[Option<BoneValues>], rest: &[Affine]) -> Vec<Affine> {
    (0..bones.len())
        .map(|i| match values.get(i).copied().flatten() {
            Some(v) => {
                let parent_scale = removed_scale(&bones[i], bones[i].parent.filter(|&p| p < bones.len()).map(|p| values.get(p).copied().flatten().map_or(bones[p].scale, |v| v.scale)));
                Affine::with_parent_scale(v.translation, v.rotation, v.scale, parent_scale)
            }
            None => rest[i],
        })
        .collect()
}

/// The model with each vertex moved by the bones, from the matrix of each bone in the rest pose and in the pose.
fn skinned(model: &Model, rest: &[Affine], locals: &[Affine]) -> Model {
    let bones = &model.bones;
    let (rest_worlds, now) = (worlds(bones, rest), worlds(bones, locals));
    // A bone that is flat in the rest pose (a scale of 0) cannot move vertices: they stay where they are.
    let skin: Vec<Affine> = now.iter().zip(&rest_worlds).map(|(now, rest)| rest.inverse().map_or(Affine::IDENTITY, |inverse| now.then(&inverse))).collect();
    let mut out = model.clone();
    for mesh in &mut out.meshes {
        for vertex in &mut mesh.vertices {
            let mut position = [0.0f32; 3];
            let mut normal = [0.0f32; 3];
            let mut tangent = [0.0f32; 3];
            let mut total = 0.0f32;
            for k in 0..4 {
                let weight = vertex.weights[k];
                let Some(matrix) = (weight > 0.0).then(|| skin.get(vertex.bones[k] as usize)).flatten() else { continue };
                let (p, n) = (matrix.point(vertex.position), matrix.direction(vertex.normal));
                let t = matrix.direction(vertex.tangent);
                for axis in 0..3 {
                    tangent[axis] += weight * t[axis];
                    position[axis] += weight * p[axis];
                    normal[axis] += weight * n[axis];
                }
                total += weight;
            }
            if total > 0.0 {
                vertex.position = position.map(|v| v / total);
                let length = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt().max(1e-12);
                vertex.normal = normal.map(|v| v / length);
                vertex.tangent = tangent;
            }
        }
    }
    out
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn a_matrix_and_its_inverse_give_the_identity() {
        let a = Affine::new([1.0, 2.0, 3.0], rotation_zyx([0.3, -0.5, 1.1]), [1.0, 2.0, 0.5]);
        let product = a.then(&a.inverse().unwrap());
        for row in 0..3 {
            for column in 0..4 {
                let expected = Affine::IDENTITY.0[row][column];
                assert!((product.0[row][column] - expected).abs() < 1e-4, "{product:?}");
            }
        }
    }

    #[test]
    fn a_quaternion_of_a_quarter_turn_around_z_turns_x_into_y() {
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let matrix = Affine::new([0.0; 3], rotation_quaternion([0.0, 0.0, half, half]), [1.0; 3]);
        let turned = matrix.point([1.0, 0.0, 0.0]);
        assert!((turned[0]).abs() < 1e-5 && (turned[1] - 1.0).abs() < 1e-5);
        // The angles z y x give the same rotation.
        let same = Affine::new([0.0; 3], rotation_zyx([0.0, 0.0, std::f32::consts::FRAC_PI_2]), [1.0; 3]).point([1.0, 0.0, 0.0]);
        assert!((same[1] - 1.0).abs() < 1e-5);
    }

    /// With the dump of the game: the rest pose of the motions is the rest pose of the model (so a model with no
    /// bone named by the pose does not move).
    #[test]
    fn the_rest_pose_of_the_motions_is_the_one_of_the_model() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = crate::Dump::open(&root).unwrap();
        let archive = crate::Garc::open(&dump.archive(8)).unwrap();
        let part = |file: usize| -> Vec<u8> {
            let bytes = archive.first_file(file).unwrap();
            let bytes = if crate::lz::is_compressed(bytes) { crate::lz::decompress(bytes).unwrap() } else { bytes.to_vec() };
            crate::Bundle::parse(bytes).unwrap().resource(0).unwrap().to_vec()
        };
        for first in [0usize, 7, 90, 530].map(crate::game::Game::model_file) {
            let model = crate::model::parse_model(&part(first)).unwrap();
            let pack = MotionPack::parse(&part(first + 5)).unwrap();
            let size = model.meshes.iter().flat_map(|m| &m.vertices).fold(0.0f32, |a, v| a.max(v.position.iter().fold(0.0f32, |b, c| b.max(c.abs()))));
            let drift = |moved: &Model| -> f32 {
                model.meshes.iter().zip(&moved.meshes).flat_map(|(a, b)| a.vertices.iter().zip(&b.vertices)).fold(0.0f32, |worst, (a, b)| worst.max((0..3).map(|k| (a.position[k] - b.position[k]).abs()).fold(0.0, f32::max)))
            };
            let rest = Pose { joints: vec![Default::default(); pack.joints.len()], channels: Vec::new() };
            let still = drift(&posed(&model, &pack, &rest));
            let first_motion = (0..pack.len()).find(|&i| pack.has(i)).unwrap();
            let motion = pack.motion(first_motion).unwrap();
            let moved = drift(&posed(&model, &pack, &motion.pose(pack.joints.len(), 0.0)));
            let middle = drift(&posed(&model, &pack, &motion.pose(pack.joints.len(), motion.frames as f32 / 2.0)));
            eprintln!("file {first}: size {size:.1}, rest drift {still:.3}, motion {first_motion} frame 0 drift {moved:.2}, middle {middle:.2}");
            assert!(still < size * 0.02, "the rest pose of file {first} is not the rest pose of the model");
        }
    }

    /// With the dump of X: the eyes of a Pokémon that are given in the space of its head are read at the place of the head.
    #[test]
    fn the_parts_of_one_bone_are_at_their_bone() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = crate::Dump::open(&root).unwrap();
        if dump.game() != crate::game::Game::X {
            return;
        }
        let archive = crate::Garc::open(&dump.archive(8)).unwrap();
        for file in [128, 264] {
            let bytes = archive.first_file(file).unwrap();
            let bytes = if crate::lz::is_compressed(bytes) { crate::lz::decompress(bytes).unwrap() } else { bytes.to_vec() };
            let bundle = crate::Bundle::parse(bytes).unwrap();
            let model = (0..bundle.resource_count()).find_map(|p| crate::model::parse_model(bundle.resource(p).unwrap()).ok()).unwrap();
            let worlds = rest_worlds(&model.bones);
            let head = model.bones.iter().position(|b| b.name == "Head").unwrap();
            let at = [worlds[head].0[0][3], worlds[head].0[1][3], worlds[head].0[2][3]];
            let eyes: Vec<_> = model.meshes.iter().filter(|m| model.materials[m.material].name.contains("Eye")).flat_map(|m| &m.vertices).collect();
            assert!(!eyes.is_empty());
            for vertex in eyes {
                let distance = (0..3).map(|k| (vertex.position[k] - at[k]).powi(2)).sum::<f32>().sqrt();
                assert!(distance < 30.0 && vertex.position[1] > at[1], "file {file}: an eye is {distance} from the head");
            }
        }
    }

    #[test]
    fn a_bone_takes_the_size_of_its_parent_unless_it_compensates() {
        let bone = |parent, scale, translation, compensates| Bone { name: String::new(), parent, scale, rotation: [0.0; 3], translation, compensates };
        let bones = [bone(None, [2.0; 3], [0.0; 3], false), bone(Some(0), [1.0; 3], [1.0, 0.0, 0.0], false), bone(Some(0), [1.0; 3], [1.0, 0.0, 0.0], true)];
        let worlds = rest_worlds(&bones);
        assert_eq!((worlds[1].point([1.0, 0.0, 0.0]), worlds[2].point([1.0, 0.0, 0.0])), ([4.0, 0.0, 0.0], [3.0, 0.0, 0.0]));
    }

    #[test]
    fn a_vertex_follows_its_bone() {
        use crate::model::{Mesh, Vertex};
        use crate::motion::{Joint, JointPose};
        let bone = |name: &str, parent: Option<usize>| Bone { name: name.into(), parent, scale: [1.0; 3], rotation: [0.0; 3], translation: [0.0; 3], compensates: false };
        let model = Model {
            bones: vec![bone("root", None), bone("arm", Some(0))],
            materials: Vec::new(),
            meshes: vec![Mesh { material: 0, vertices: vec![Vertex { position: [1.0, 0.0, 0.0], normal: [1.0, 0.0, 0.0], weights: [1.0, 0.0, 0.0, 0.0], bones: [1, 0, 0, 0], ..Vertex::default() }], triangles: Vec::new(), ..Mesh::default() }],
        };
        let joint = |name: &str, parent: Option<usize>| Joint { name: name.into(), parent, translation: [0.0; 3], rotation: [0.0, 0.0, 0.0, 1.0] };
        let pack = MotionPack::parse_for_test(vec![joint("", None), joint("arm", Some(0))]);
        let pose = Pose { joints: vec![JointPose::default(), JointPose { rotation: Some([0.0, 0.0, std::f32::consts::FRAC_PI_2]), ..JointPose::default() }], channels: Vec::new() };
        let moved = posed(&model, &pack, &pose);
        let p = moved.meshes[0].vertices[0].position;
        assert!(p[0].abs() < 1e-5 && (p[1] - 1.0).abs() < 1e-5, "{p:?}");
    }
}
