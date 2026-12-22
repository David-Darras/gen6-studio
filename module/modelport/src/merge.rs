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

//! The motions of a model as poses at each frame, to change them and to write them again in the motion file.

use crate::animate::{BoneCurves, Curve};
use crate::skeleton::euler_zyx;
use gen6_core::motion::{Motion, MotionPack};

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
    use std::collections::HashMap;
    use crate::animate;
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
