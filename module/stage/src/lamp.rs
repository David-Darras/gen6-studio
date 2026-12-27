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

//! The lights of a cutscene. One file (`CGFX`) holds the lights, by their names, and the animations of their colors; another one holds the
//! sets of lights: each material of the models says the number of its set.

use crate::clip::{Curve, File};
use crate::math::{self, V3};
use gen6_core::gpu::Lamp;

/// The lists of the file: the lights, the scenes and the animations of the lights.
const LIGHTS: usize = 6;
const SCENES: usize = 8;
const LIGHT_ANIMATIONS: usize = 13;
/// The kinds of the members of an animation: three numbers, and a color with its opacity.
const VECTOR: u32 = 4;
const COLOR: u32 = 6;

/// A light of a file: the way that its light goes, and its colors.
#[derive(Clone, Debug)]
pub struct Light {
    pub name: String,
    way: V3,
    /// The ambient color, the diffuse color, and the ones of the two highlights.
    colors: [V3; 4],
}

/// An animation of a light: the curves of its colors (three for each) and of its way.
#[derive(Clone, Debug)]
pub struct LightMove {
    pub name: String,
    pub frames: f32,
    colors: [[Option<Curve>; 3]; 4],
    way: [Option<Curve>; 3],
}

/// The lights of a file.
#[derive(Clone, Debug, Default)]
pub struct Lights {
    pub lights: Vec<Light>,
    pub moves: Vec<LightMove>,
}

impl Lights {
    pub fn parse(bytes: &[u8]) -> Option<Lights> {
        if !bytes.starts_with(b"CGFX") {
            return None;
        }
        let file = File(bytes);
        let list = file.list(LIGHTS)?;
        let mut out = Lights::default();
        for number in 0..file.count(LIGHTS) {
            let at = file.entry(list, number)?;
            if bytes.get(at + 4..at + 8)? != b"CFLT" {
                continue;
            }
            let color = |k: usize| file.vector(at + 188 + 16 * k);
            out.lights.push(Light { name: file.text(file.follow(at + 12)?)?.to_string(), way: file.vector(at + 268)?, colors: [color(0)?, color(1)?, color(2)?, color(3)?] });
        }
        if let Some(list) = file.list(LIGHT_ANIMATIONS) {
            out.moves = (0..file.count(LIGHT_ANIMATIONS)).filter_map(|number| Self::read_move(&file, file.entry(list, number)?)).collect();
        }
        Some(out)
    }

    fn read_move(file: &File, at: usize) -> Option<LightMove> {
        if file.0.get(at..at + 4)? != b"CANM" {
            return None;
        }
        let mut out = LightMove { name: file.text(file.follow(at + 8)?)?.to_string(), frames: file.number(at + 0x14)?, colors: Default::default(), way: Default::default() };
        let members = file.follow(at + 0x1C)?;
        for number in 0..(file.word(at + 0x18)? as usize).min(16) {
            let Some(member) = file.entry(members, number) else { continue };
            let (flags, name, kind) = (file.word(member)?, file.text(file.follow(member + 4)?)?, file.word(member + 8)?);
            let (curves, absent) = match (name, kind) {
                ("Ambient", COLOR) => (&mut out.colors[0], 4),
                ("Diffuse", COLOR) => (&mut out.colors[1], 4),
                ("Specular0", COLOR) => (&mut out.colors[2], 4),
                ("Specular1", COLOR) => (&mut out.colors[3], 4),
                ("Direction", VECTOR) => (&mut out.way, 3),
                _ => continue,
            };
            for (k, curve) in curves.iter_mut().enumerate() {
                let place = member + 0x0C + 4 * k;
                *curve = if flags >> (absent + k) & 1 != 0 {
                    None
                } else if flags >> k & 1 != 0 {
                    file.number(place).map(Curve::Fixed)
                } else {
                    file.follow(place).and_then(|curve| file.curve(curve))
                };
            }
        }
        Some(out)
    }

    /// A light with its animation at a frame, in the space of a point of view: to the right, up and away from the eye.
    pub fn lamp(&self, light: &Light, playing: Option<(&LightMove, f32)>, seen: &dyn Fn(V3) -> V3) -> Lamp {
        let (mut colors, mut way) = (light.colors, light.way);
        if let Some((change, frame)) = playing {
            let apply = |values: &mut V3, curves: &[Option<Curve>; 3]| {
                for (value, curve) in values.iter_mut().zip(curves) {
                    *value = curve.as_ref().map_or(*value, |curve| curve.at(frame));
                }
            };
            for (color, curves) in colors.iter_mut().zip(&change.colors) {
                apply(color, curves);
            }
            apply(&mut way, &change.way);
        }
        let [x, y, z] = seen(math::normalized(way.map(|v| -v)));
        // The x of the screen goes against the x of the space of the drawing.
        Lamp { direction: [-x, y, z], ambient: colors[0], diffuse: colors[1], shine: [colors[2], colors[3]] }
    }
}

/// The sets of lights of a scene file: the names of the lights of each set, by the number of the set.
pub fn light_sets(bytes: &[u8]) -> Option<Vec<Vec<String>>> {
    let file = File(bytes);
    if !bytes.starts_with(b"CGFX") {
        return None;
    }
    let scene = file.entry(file.list(SCENES)?, 0)?;
    // The list of the sets comes after the cameras. A set has its number and its lights; a light has its kind and its name.
    let magic = if bytes.get(scene..scene + 4)? == b"CENV" { scene } else { scene + 4 };
    let sets = file.follow(magic + 0x20)?;
    let mut out: Vec<Vec<String>> = Vec::new();
    for number in 0..(file.word(magic + 0x1C)? as usize).min(64) {
        let set = file.follow(sets + 4 * number)?;
        let (index, count, lights) = (file.word(set)? as usize, file.word(set + 4)? as usize, file.follow(set + 8));
        if index >= 64 {
            continue;
        }
        if out.len() <= index {
            out.resize(index + 1, Vec::new());
        }
        for k in 0..count.min(16) {
            let light = file.follow(lights? + 4 * k)?;
            out[index].push(file.text(file.follow(light + 4)?)?.to_string());
        }
    }
    Some(out)
}

#[cfg(test)]
mod test {
    use super::*;

    /// With the dump of X: the lights, the sets and the animations of the files that the cutscenes name.
    #[test]
    fn the_lights_of_the_cutscenes_are_read() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = gen6_core::Dump::open(&root).unwrap();
        if !dump.game().is_x_y() {
            return;
        }
        let garc = gen6_core::Garc::open(&dump.archive(152)).unwrap();
        for (lights, scene, animations) in [(733, 732, 0), (426, 425, 2), (89, 82, 5), (570, 558, 0), (4, 3, 0)] {
            let read = Lights::parse(&garc.first_file_decompressed(lights).unwrap()).unwrap();
            assert_eq!(read.moves.len(), animations, "file {lights}");
            let sets = light_sets(&garc.first_file_decompressed(scene).unwrap()).unwrap();
            assert!(!sets.is_empty());
            for name in sets.iter().flatten() {
                assert!(read.lights.iter().any(|light| light.name == *name), "the light {name} of the file {scene}");
            }
            if lights == 733 {
                assert_eq!(sets, [["BGLight01"], ["BGLight02"], ["ChrLight01"]]);
                assert_eq!(read.lights.iter().find(|l| l.name == "BGLight02").unwrap().colors[0], [0.7, 0.8, 0.9]);
            }
        }
        // The animations that the cutscenes play all change a color or a direction (another file has one that changes nothing).
        for (lights, animations) in [(18, 2), (516, 2), (609, 1)] {
            let read = Lights::parse(&garc.first_file_decompressed(lights).unwrap()).unwrap();
            assert_eq!(read.moves.len(), animations, "file {lights}");
            for change in &read.moves {
                assert!(change.colors.iter().flatten().chain(&change.way).any(Option::is_some), "the animation {}", change.name);
            }
        }
    }
}
