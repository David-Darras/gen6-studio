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

//! Simple changes of a motion of a model: its length, its size, its loop, a sway of some bones, the motion of another place.
//! The other motions of the file stay byte for byte, and the changed one keeps its keys of the eyes and of the mouth.

use crate::animate::{self, BoneCurves};
use crate::merge;
use crate::motion::rot_zyx;
use crate::skeleton::euler_zyx;
use gen6_core::motion::MotionPack;
use std::collections::HashMap;

/// The pose of each bone at each frame: translation, angles, scale.
type Frames = Vec<Vec<[[f64; 3]; 3]>>;
type Matrix = [[f64; 3]; 3];

/// A change of a motion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edit {
    /// The speed: 2 is twice as fast.
    Speed(f64),
    /// The size of the movements around the pose of rest: 0.5 is half as wide.
    Size(f64),
    /// The last frames go back to the first one, so that a loop has no jump.
    SmoothLoop,
    /// The bones whose name has the text of [`Edit::Sway`] follow their parent late, like a soft tail. The number is the
    /// strength of the spring (0 to 1): a small one is softer.
    Sway(f64),
    /// The motion of another place of the file.
    CopyFrom(usize),
}

fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}

fn transposed(a: &Matrix) -> Matrix {
    std::array::from_fn(|i| std::array::from_fn(|j| a[j][i]))
}

/// The nearest orthogonal matrix, by a few steps of averaging with the transposed inverse (enough for a matrix near a rotation).
fn orthogonal(mut m: Matrix) -> Matrix {
    for _ in 0..8 {
        let cofactor: Matrix = std::array::from_fn(|i| std::array::from_fn(|j| {
            let (a, b, c, d) = ((i + 1) % 3, (i + 2) % 3, (j + 1) % 3, (j + 2) % 3);
            m[a][c] * m[b][d] - m[a][d] * m[b][c]
        }));
        let determinant: f64 = (0..3).map(|j| m[0][j] * cofactor[0][j]).sum();
        if determinant.abs() < 1e-9 {
            break;
        }
        m = std::array::from_fn(|i| std::array::from_fn(|j| 0.5 * (m[i][j] + cofactor[i][j] / determinant)));
    }
    m
}

/// The angle `a` as near as possible to `from`.
fn near(a: f64, from: f64) -> f64 {
    let turn = std::f64::consts::TAU;
    a - ((a - from) / turn).round() * turn
}

fn size(frames: &mut Frames, pack: &MotionPack, rest: &[[f64; 3]], factor: f64) {
    for (j, bone) in frames.iter_mut().enumerate() {
        for pose in bone {
            for k in 0..3 {
                let translation = f64::from(pack.joints[j].translation[k]);
                pose[0][k] = translation + (pose[0][k] - translation) * factor;
                pose[1][k] = rest[j][k] + (near(pose[1][k], rest[j][k]) - rest[j][k]) * factor;
            }
        }
    }
}

fn smooth_loop(frames: &mut Frames) {
    for bone in frames {
        let last = bone.len() - 1;
        let blended = (last / 4).clamp(1, 12).min(last);
        let first = bone[0];
        for f in last - blended..=last {
            let t = (f + blended - last) as f64 / blended as f64;
            let t = t * t * (3.0 - 2.0 * t);
            for part in 0..3 {
                for k in 0..3 {
                    let to = if part == 1 { near(first[part][k], bone[f][part][k]) } else { first[part][k] };
                    bone[f][part][k] += (to - bone[f][part][k]) * t;
                }
            }
        }
    }
}

/// A spring on the rotation in the model of the chosen bones: each one goes toward the place that its parent gives it, with some
/// delay. Two turns of the motion are computed and the second one is kept, so that a loop stays a loop.
fn sway(frames: &mut Frames, pack: &MotionPack, chosen: &[bool], strength: f64) {
    let count = pack.joints.len();
    let length = frames[0].len();
    let turn = (length - 1).max(1);
    let stiffness = strength.clamp(0.02, 1.0) * 0.4;
    let mut actual: Vec<Matrix> = vec![[[0.0; 3]; 3]; count];
    let mut speed: Vec<Matrix> = vec![[[0.0; 3]; 3]; count];
    let original = frames.clone();
    for step in 0..2 * turn + 1 {
        let f = if step < turn { step } else { step - turn };
        let mut world: Vec<Matrix> = vec![[[0.0; 3]; 3]; count];
        for j in 0..count {
            let angles = original[j][f][1];
            let local = rot_zyx(angles[0], angles[1], angles[2]);
            let parent = pack.joints[j].parent.map(|p| world[p]);
            let target = parent.map_or(local, |p| multiply(&p, &local));
            world[j] = target;
            if chosen[j] {
                if step == 0 {
                    actual[j] = target;
                }
                let now: Matrix = std::array::from_fn(|r| std::array::from_fn(|c| {
                    speed[j][r][c] = (speed[j][r][c] + (target[r][c] - actual[j][r][c]) * stiffness) * 0.75;
                    actual[j][r][c] + speed[j][r][c]
                }));
                actual[j] = orthogonal(now);
                world[j] = actual[j];
                if step >= turn {
                    let own = parent.map_or(actual[j], |p| multiply(&transposed(&p), &actual[j]));
                    let found = euler_zyx(&own);
                    let at = step - turn;
                    frames[j][at][1] = found;
                }
            }
        }
    }
}

/// The motion file `original` with the change `edit` on the motion `index`. `bones` is the text in the names of the bones that a
/// sway moves.
pub fn edit(original: &[u8], index: usize, edit: Edit, bones: &str) -> Result<Vec<u8>, String> {
    let pack = MotionPack::parse(original)?;
    if !pack.has(index) {
        return Err("This model does not have this motion.".into());
    }
    let mut entries = merge::split(original)?;
    let source = match edit {
        Edit::CopyFrom(other) => other,
        _ => index,
    };
    if !pack.has(source) {
        return Err("This model does not have the motion to copy.".into());
    }
    let rest = merge::rest_angles(&pack);
    let motion = pack.motion(source)?;
    let count = match edit {
        Edit::Speed(speed) => ((f64::from(motion.frames) / speed.clamp(0.1, 10.0)).round() as usize).max(1),
        _ => usize::from(motion.frames),
    };
    if count == 0 {
        // A still pose: there is no movement to change.
        return Err("This motion is one still pose: it has nothing to change.".into());
    }
    let mut frames = merge::sampled(&pack, &rest, &motion, count);
    match edit {
        Edit::Size(factor) => size(&mut frames, &pack, &rest, factor),
        Edit::SmoothLoop => smooth_loop(&mut frames),
        Edit::Sway(strength) => {
            let text = bones.trim().to_lowercase();
            let chosen: Vec<bool> = pack.joints.iter().enumerate().map(|(i, j)| i > 0 && !text.is_empty() && j.name.to_lowercase().contains(&text)).collect();
            if !chosen.contains(&true) {
                return Err(format!("No bone has \"{}\" in its name.", bones.trim()));
            }
            sway(&mut frames, &pack, &chosen, strength);
        }
        Edit::Speed(_) | Edit::CopyFrom(_) => {}
    }
    let order: Vec<(String, Option<usize>)> = pack.joints.iter().enumerate().map(|(i, j)| (if i == 0 { String::new() } else { j.name.clone() }, j.parent)).collect();
    let curves: HashMap<String, BoneCurves> = order.iter().enumerate().skip(1).map(|(j, (name, _))| (name.clone(), merge::curves(&frames[j]))).collect();
    let data = entries.get(source + 1).ok_or("The motion file is cut.")?;
    let keys = merge::channels(data, pack.channel_kinds.len(), count)?;
    let bytes = animate::write_motion_with(&order, count, &curves, &keys);
    *entries.get_mut(index + 1).ok_or("The motion file is cut.")? = bytes;
    Ok(merge::join(&entries))
}

#[cfg(test)]
mod test {
    use super::*;
    use gen6_core::{Dump, Garc};

    /// With the dump of the game: each change gives a motion that reads back, and the other motions keep their bytes.
    #[test]
    fn a_motion_of_the_game_is_changed() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let archive = Garc::open(&Dump::open(&root).unwrap().archive(8)).unwrap();
        let list = archive.first_file(0).unwrap();
        // Pikachu: its tail can sway.
        let first = gen6_core::game::Game::model_file(usize::from(u16::from_le_bytes([list[24 * 4], list[24 * 4 + 1]])));
        let file = archive.first_file_decompressed(first + 5).unwrap();
        let data = crate::pc::entries(&file).unwrap()[0].to_vec();
        let before = MotionPack::parse(&data).unwrap();
        let joints = before.joints.len();
        let pose = |pack: &MotionPack, index: usize, frame: f32| pack.motion(index).unwrap().pose(joints, frame);
        let length = before.motion(0).unwrap().frames;
        for change in [Edit::Speed(2.0), Edit::Size(0.5), Edit::SmoothLoop, Edit::Sway(0.3)] {
            let after = MotionPack::parse(&edit(&data, 0, change, "tail").unwrap()).unwrap();
            let motion = after.motion(0).unwrap();
            let expected = if change == Edit::Speed(2.0) { (f32::from(length) / 2.0).round() as u16 } else { length };
            assert_eq!(motion.frames, expected, "{change:?}");
            for index in (1..before.len()).filter(|&i| before.has(i)) {
                assert_eq!(before.motion(index).unwrap(), after.motion(index).unwrap(), "{change:?}: motion {index}");
            }
            assert_ne!(pose(&before, 0, f32::from(length / 3)), pose(&after, 0, f32::from(motion.frames / 3)), "{change:?}");
            if change == Edit::SmoothLoop {
                let (start, end) = (pose(&after, 0, 0.0), pose(&after, 0, f32::from(length)));
                for (a, b) in start.joints.iter().zip(&end.joints).skip(1) {
                    if let (Some(a), Some(b)) = (a.translation, b.translation) {
                        assert!(a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.3), "{a:?} {b:?}");
                    }
                }
            }
        }
        let other = (1..before.len()).find(|&i| before.has(i)).unwrap();
        let after = MotionPack::parse(&edit(&data, 0, Edit::CopyFrom(other), "").unwrap()).unwrap();
        assert_eq!(after.motion(0).unwrap().frames, before.motion(other).unwrap().frames);
        assert!(edit(&data, 0, Edit::Sway(0.3), "nothing like this").is_err());
    }
}
