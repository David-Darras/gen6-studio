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

//! Replaces motions of a model that exists by the animations of a glTF file. The model, its skeleton, its pictures and the
//! motions that the file does not change stay byte for byte.

use crate::animate::{self, Animation, BoneCurves, Curve};
use crate::gltf::Source;
use crate::skeleton::euler_zyx;
use gen6_core::motion::{Motion, MotionPack};
use std::collections::HashMap;

/// Two poses nearer than this are the same: a motion that is the same keeps its bytes.
const SAME_ROTATION: f64 = 0.01;
const SAME_POSITION: f64 = 0.25;
const SAME_SCALE: f64 = 0.01;

/// What a merge did to a motion file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Merged {
    pub bytes: Vec<u8>,
    /// The names of the motions that changed.
    pub changed: Vec<String>,
}

type Matrix = [[f64; 3]; 3];

pub(crate) fn quat_matrix(q: [f64; 4]) -> Matrix {
    let [x, y, z, w] = q;
    [[1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)], [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)], [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)]]
}

/// The rotation of each joint in its parent, in the rest pose (the file keeps the rotations in the model).
pub(crate) fn rest_angles(pack: &MotionPack) -> Vec<[f64; 3]> {
    let world: Vec<Matrix> = pack.joints.iter().map(|j| quat_matrix(j.rotation.map(f64::from))).collect();
    pack.joints
        .iter()
        .enumerate()
        .map(|(i, joint)| match joint.parent {
            Some(p) => {
                let m: Matrix = std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| world[p][k][r] * world[i][k][c]).sum()));
                euler_zyx(&m)
            }
            None => euler_zyx(&world[i]),
        })
        .collect()
}

/// The pose of each joint at each frame of a motion of the game: translation, angles, scale.
pub(crate) fn sampled(pack: &MotionPack, rest: &[[f64; 3]], motion: &Motion, frames: usize) -> Vec<Vec<[[f64; 3]; 3]>> {
    let count = pack.joints.len();
    let poses: Vec<_> = (0..=frames).map(|f| motion.pose(count, f as f32 * f32::from(motion.frames) / frames.max(1) as f32)).collect();
    (0..count)
        .map(|j| {
            poses
                .iter()
                .map(|p| {
                    let joint = p.joints[j];
                    let t = joint.translation.unwrap_or(pack.joints[j].translation).map(f64::from);
                    let r = joint.rotation.map_or(rest[j], |r| r.map(f64::from));
                    let s = joint.scale.map_or([1.0; 3], |s| s.map(f64::from));
                    [t, r, s]
                })
                .collect()
        })
        .collect()
}

pub(crate) fn curves(values: &[[[f64; 3]; 3]]) -> BoneCurves {
    let column = |part: usize, axis: usize| Curve::Keys(values.iter().map(|v| v[part][axis]).collect());
    let three = |part: usize| [column(part, 0), column(part, 1), column(part, 2)];
    BoneCurves { translation: three(0), rotation: three(1), scale: Some(three(2)) }
}

fn value(curve: &Curve, frame: usize) -> f64 {
    match curve {
        Curve::Const(v) => *v,
        Curve::Keys(values) => values[frame],
    }
}

fn same_pose(old: &[[[f64; 3]; 3]], new: &BoneCurves) -> bool {
    old.iter().enumerate().all(|(f, pose)| {
        let angles: [f64; 3] = std::array::from_fn(|k| value(&new.rotation[k], f));
        let a = crate::motion::rot_zyx(pose[1][0], pose[1][1], pose[1][2]);
        let b = crate::motion::rot_zyx(angles[0], angles[1], angles[2]);
        (0..3).all(|k| {
            (pose[0][k] - value(&new.translation[k], f)).abs() < SAME_POSITION
                && (pose[2][k] - new.scale.as_ref().map_or(1.0, |s| value(&s[k], f))).abs() < SAME_SCALE
                && (0..3).all(|c| (a[k][c] - b[k][c]).abs() < SAME_ROTATION)
        })
    })
}

/// The factor from the positions of the file to the units of the model: the median of the ratios of the lengths of the bones.
fn scale_of(source: &Source, pack: &MotionPack, names: &HashMap<usize, String>) -> f64 {
    let length = |v: [f32; 3]| v.iter().map(|&x| f64::from(x) * f64::from(x)).sum::<f64>().sqrt();
    let mut ratios: Vec<f64> = names
        .iter()
        .filter_map(|(&k, name)| {
            let joint = pack.joints.iter().skip(1).find(|j| &j.name == name)?;
            let (ours, theirs) = (length(joint.translation), length(source.nodes[source.joints[k]].translation));
            (ours > 1.0 && theirs > 1e-6).then(|| ours / theirs)
        })
        .collect();
    ratios.sort_by(f64::total_cmp);
    ratios.get(ratios.len() / 2).copied().unwrap_or_else(|| 100.0 * crate::files::metres_per_unit(source))
}

/// The joints of the skin of the file that the model has, by their name (the case does not matter).
fn joint_names(source: &Source, pack: &MotionPack) -> HashMap<usize, String> {
    let by_name: HashMap<String, &str> = pack.joints.iter().skip(1).map(|j| (j.name.to_lowercase(), j.name.as_str())).collect();
    source.joints.iter().enumerate().filter_map(|(k, &node)| by_name.get(&source.nodes[node].name.to_lowercase()).map(|&name| (k, name.to_string()))).collect()
}

/// The keys of the picture channels of a motion (eyes, mouth), moved to a motion of `frames` frames.
pub(crate) fn channels(data: &[u8], count: usize, frames: usize) -> Result<Vec<(Vec<u16>, Vec<u8>)>, String> {
    let short = "A motion of the model is cut.";
    let u16_at = |at: usize| data.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]])).ok_or(short);
    let curve_count = usize::from(u16_at(0)?);
    let old = usize::from(u16_at(2)?);
    let wide = old > 255;
    let mut at = 4 + 3 * curve_count.div_ceil(8);
    let number = |at: &mut usize| -> Result<u16, String> {
        if wide {
            *at = (*at + 1) & !1;
            let v = u16_at(*at)?;
            *at += 2;
            Ok(v)
        } else {
            let v = *data.get(*at).ok_or(short)?;
            *at += 1;
            Ok(u16::from(v))
        }
    };
    let mut out = Vec::new();
    for _ in 0..count {
        let sum = usize::from(number(&mut at)?);
        let (mut keys, mut values) = (Vec::new(), Vec::new());
        if sum > 0 {
            for _ in 1..sum {
                let key = usize::from(number(&mut at)?);
                keys.push((key * frames / old.max(1)).min(frames) as u16);
            }
            values = data.get(at..at + sum).ok_or(short)?.to_vec();
            at += sum;
        }
        out.push((keys, values));
    }
    Ok(out)
}

/// The motion file `original` with the animations of the file that `battle` says (battle or Pokémon-Amie motions).
pub fn merge(original: &[u8], source: &Source, battle: bool) -> Result<Merged, String> {
    let pack = MotionPack::parse(original)?;
    let names = joint_names(source, &pack);
    if names.len() * 2 < pack.joints.len().saturating_sub(1) {
        return Err(format!("The skeleton of the file is not the one of this model: {} bones of {} have the same name.", names.len(), pack.joints.len() - 1));
    }
    let prefix = if battle { "Battle · " } else { "Pokémon-Amie · " };
    let own: Vec<Animation> = animate::animations(source, &names, scale_of(source, &pack, &names)).into_iter().filter(|a| a.name.starts_with(prefix)).collect();
    let rest = rest_angles(&pack);
    let order: Vec<(String, Option<usize>)> = pack.joints.iter().enumerate().map(|(i, j)| (if i == 0 { String::new() } else { j.name.clone() }, j.parent)).collect();

    let mut entries = split(original)?;

    let mut changed = Vec::new();
    for animation in &own {
        let Some(index) = animate::motion_index(battle, &animation.name) else { continue };
        let Some(entry) = entries.get(index + 1).filter(|e| !e.is_empty()) else { continue };
        let motion = pack.motion(index)?;
        let frames = animation.frames;
        let old = sampled(&pack, &rest, &motion, frames);
        let moved: HashMap<&str, &BoneCurves> = order.iter().skip(1).filter_map(|(n, _)| animation.bones.get(n).map(|c| (n.as_str(), c))).collect();
        if frames == usize::from(motion.frames) && order.iter().enumerate().all(|(j, (n, _))| moved.get(n.as_str()).is_none_or(|c| same_pose(&old[j], c))) {
            continue;
        }
        // A bone that the file does not have keeps what it did. The first joint keeps the pose of rest, as in the game.
        let bones: HashMap<String, BoneCurves> = order.iter().enumerate().skip(1).map(|(j, (n, _))| (n.clone(), moved.get(n.as_str()).map_or_else(|| curves(&old[j]), |&c| c.clone()))).collect();
        let keys = channels(entry, pack.channel_kinds.len(), frames)?;
        let bytes = animate::write_motion_with(&order, frames, &bones, &keys);
        entries[index + 1] = bytes;
        changed.push(animation.name.clone());
    }
    if changed.is_empty() {
        return Ok(Merged { bytes: original.to_vec(), changed });
    }

    Ok(Merged { bytes: join(&entries), changed })
}

/// The entries of a motion file, one for each place of its list.
pub(crate) fn split(original: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    let word = |at: usize| original.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize).ok_or("The motion file is cut.");
    let count = word(0)?;
    let starts: Vec<usize> = (0..=count).map(|i| word(4 + 4 * i)).collect::<Result<_, _>>()?;
    let mut entries: Vec<Vec<u8>> = Vec::with_capacity(count);
    for k in 0..count {
        let end = starts[k + 1..].iter().copied().find(|&s| s != 0).unwrap_or(original.len());
        entries.push(if starts[k] == 0 { Vec::new() } else { original.get(starts[k]..end).ok_or("The motion file is cut.")?.to_vec() });
    }
    Ok(entries)
}

/// The motion file of these entries.
pub(crate) fn join(entries: &[Vec<u8>]) -> Vec<u8> {
    let count = entries.len();
    let header = 4 + 4 * (count + 1);
    let (mut body, mut places) = (Vec::new(), Vec::new());
    for entry in entries {
        if entry.is_empty() {
            places.push(0u32);
            continue;
        }
        while (header + body.len()) % 4 != 0 {
            body.push(0);
        }
        places.push((header + body.len()) as u32);
        body.extend_from_slice(entry);
    }
    places.push((header + body.len()) as u32);
    let mut bytes = (count as u32).to_le_bytes().to_vec();
    places.iter().for_each(|p| bytes.extend_from_slice(&p.to_le_bytes()));
    bytes.extend(body);
    bytes
}

#[cfg(test)]
mod test {
    use super::*;
    use gen6_core::{Dump, Garc};

    /// With the dump of the game: a motion written again reads back as the game motion.
    #[test]
    fn a_motion_of_the_game_written_again_is_the_same() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let archive = Garc::open(&Dump::open(&root).unwrap().archive(8)).unwrap();
        let list = archive.first_file(0).unwrap();
        let first = gen6_core::game::Game::model_file(usize::from(u16::from_le_bytes([list[24 * 4], list[24 * 4 + 1]])));
        let file = archive.first_file_decompressed(first + 5).unwrap();
        let data = crate::pc::entries(&file).unwrap()[0].to_vec();
        let pack = MotionPack::parse(&data).unwrap();
        let rest = rest_angles(&pack);
        let order: Vec<(String, Option<usize>)> = pack.joints.iter().enumerate().map(|(i, j)| (if i == 0 { String::new() } else { j.name.clone() }, j.parent)).collect();
        let starts = |i: usize| u32::from_le_bytes(data[8 + 4 * i..12 + 4 * i].try_into().unwrap()) as usize;
        let mut checked = 0;
        for index in (0..pack.len()).filter(|&i| pack.has(i)) {
            let motion = pack.motion(index).unwrap();
            let frames = usize::from(motion.frames);
            let old = sampled(&pack, &rest, &motion, frames);
            let bones: HashMap<String, BoneCurves> = order.iter().enumerate().skip(1).map(|(j, (n, _))| (n.clone(), curves(&old[j]))).collect();
            let keys = channels(&data[starts(index)..], pack.channel_kinds.len(), frames).unwrap();
            let bytes = animate::write_motion_with(&order, frames, &bones, &keys);
            let mut again = data.clone();
            let at = again.len();
            again.extend_from_slice(&bytes);
            again[8 + 4 * index..12 + 4 * index].copy_from_slice(&(at as u32).to_le_bytes());
            let written = MotionPack::parse(&again).unwrap().motion(index).unwrap();
            let new = sampled(&pack, &rest, &written, frames);
            for j in 1..order.len() {
                let (mut r, mut t, mut s) = (0.0f64, 0.0f64, 0.0f64);
                for f in 0..=frames {
                    let (a, b) = (&old[j][f], &new[j][f]);
                    let (ma, mb) = (crate::motion::rot_zyx(a[1][0], a[1][1], a[1][2]), crate::motion::rot_zyx(b[1][0], b[1][1], b[1][2]));
                    for k in 0..3 {
                        t = t.max((a[0][k] - b[0][k]).abs());
                        s = s.max((a[2][k] - b[2][k]).abs());
                        for c in 0..3 {
                            r = r.max((ma[k][c] - mb[k][c]).abs());
                        }
                    }
                }
                assert!(r < 0.03 && t < 0.3 && s < 0.02, "motion {index}, bone {}: rotation {r}, position {t}, scale {s}, frames {frames}", order[j].0);
            }
            for f in 0..=frames {
                assert_eq!(motion.pose(order.len(), f as f32).channels, written.pose(order.len(), f as f32).channels, "motion {index}, frame {f}");
            }
            checked += 1;
        }
        assert!(checked > 5);
    }
}
