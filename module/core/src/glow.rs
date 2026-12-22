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

//! Glows that only the attacks show: the flames in the tail of Reshiram, the sparks of Zekrom.
//!
//! The game lights such a part with an animation of the color of a material. The attack motions have it (the color goes
//! up and down), the waiting motions have the same number at zero. [`keep_on`] gives the waiting motions the color that the
//! attack shows at its most, so the part stays lit while the Pokémon waits.

use crate::animation::{colour_name, hold_colours, Curve, Look, Property};
use crate::Bundle;
use std::collections::BTreeMap;

/// The motions that wait (idle A, B and C) and the motions of the attacks (physical 1 to 4, special 1 to 4).
const WAITING: std::ops::Range<usize> = 0..3;
const ATTACKS: std::ops::RangeInclusive<usize> = 8..=15;

/// What to change in the waiting motions.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// The attack motion that shows the glow at its most, and the frame.
    pub motion: usize,
    pub frame: f32,
    /// The value of each number of a color (see [`colour_name`]) at that frame.
    pub targets: BTreeMap<String, f32>,
}

/// The parts that the eyes and the mouth use: the blinks are not a glow.
fn is_face(material: &str) -> bool {
    let name = material.to_ascii_lowercase();
    ["eye", "iris", "mouth"].iter().any(|word| name.contains(word))
}

fn numbers(look: &Look) -> impl Iterator<Item = (String, &Curve)> {
    look.tracks.iter().filter_map(|track| match track.property {
        Property::Colour(colour) if !is_face(&track.material) => Some((colour_name(&track.material, colour, track.axis), &track.curve)),
        _ => None,
    })
}

/// The glow of a motion file (the parts of the file), or `None` when no attack lights something that the waiting motions
/// leave dark.
pub fn plan(parts: &[Vec<u8>]) -> Option<Plan> {
    let motions = (parts.len() + 1) / 4;
    let looks: Vec<Look> = (0..motions.min(16)).map(|index| Look::read(parts, index)).collect();
    // The value of each number in the waiting motions, at the first frame.
    let mut waiting: BTreeMap<String, f32> = BTreeMap::new();
    for look in looks.iter().take(WAITING.end) {
        for (name, curve) in numbers(look) {
            waiting.entry(name).or_insert_with(|| curve.at(0.0));
        }
    }
    let mut best: Option<(f32, usize, f32)> = None;
    for motion in ATTACKS.filter(|&m| m < looks.len()) {
        let look = &looks[motion];
        for frame in 0..=(look.length.max(1.0) as usize) {
            let score: f32 = numbers(look).filter_map(|(name, curve)| waiting.get(&name).map(|idle| (curve.at(frame as f32) - idle).abs())).sum();
            if best.map_or(true, |(top, _, _)| score > top) {
                best = Some((score, motion, frame as f32));
            }
        }
    }
    let (score, motion, frame) = best?;
    if score < 0.5 {
        return None;
    }
    let targets: BTreeMap<String, f32> = numbers(&looks[motion])
        .filter_map(|(name, curve)| {
            let value = curve.at(frame).clamp(0.0, 1.0);
            waiting.get(&name).filter(|idle| (value - **idle).abs() > 0.01).map(|_| (name, value))
        })
        .collect();
    (!targets.is_empty()).then_some(Plan { motion, frame, targets })
}

impl Plan {
    /// Gives a model the colors of the glow: what the waiting motions show after [`keep_on`].
    pub fn show(&self, model: &mut crate::model::Model) {
        // The steps before the change are what the viewer compares with: it adds the difference to the lit materials.
        for material in model.materials.iter_mut().filter(|m| m.glow_base.is_none() && self.targets.keys().any(|name| name.starts_with(&format!("{}.Constant", m.name)))) {
            material.glow_base = Some(material.stages.clone());
        }
        for (name, value) in &self.targets {
            let mut words = name.rsplitn(3, '.');
            let (Some(axis), Some(colour), Some(material)) = (words.next(), words.next(), words.next()) else { continue };
            let (Some(axis), Some(colour)) = (["x", "y", "z", "w"].iter().position(|a| *a == axis), colour.strip_prefix("Constant").and_then(|n| n.parse::<usize>().ok())) else { continue };
            if let Some(mut now) = Look::colour(model, material, colour) {
                now[axis] = *value;
                Look::set_colour(model, material, colour, now);
            }
        }
    }
}

/// The motion file of a Pokémon with the glow kept on in the waiting motions. `None` when the Pokémon has no such glow.
pub fn keep_on(bundle: Vec<u8>) -> Result<Option<Vec<u8>>, String> {
    let mut bundle = Bundle::parse(bundle)?;
    let parts: Vec<Vec<u8>> = (0..bundle.resource_count()).filter_map(|i| bundle.resource(i).map(<[u8]>::to_vec)).collect();
    let Some(plan) = plan(&parts) else { return Ok(None) };
    let motions = (parts.len() + 1) / 4;
    let mut changed = 0;
    for motion in WAITING.filter(|&m| m < motions) {
        // The colors are the third block of parts, after the shown meshes and the places of the pictures.
        if let Some(part) = bundle.resource_mut(2 + 2 * motions + motion) {
            if part.len() > 64 {
                changed += hold_colours(part, &plan.targets).unwrap_or(0);
            }
        }
    }
    Ok((changed > 0).then(|| bundle.bytes().to_vec()))
}

#[cfg(test)]
mod test {
    use super::*;

    fn motion_file(species: usize) -> Option<Vec<u8>> {
        let root = std::env::var("GEN6_DUMP").ok()?;
        let archive = crate::Garc::open(&crate::archive_path(std::path::Path::new(&root), 8)).unwrap();
        let list = archive.first_file_decompressed(0).unwrap();
        let first = usize::from(u16::from_le_bytes([list[(species - 1) * 4], list[(species - 1) * 4 + 1]]));
        archive.first_file_decompressed(crate::game::Game::model_file(first) + 5)
    }

    fn parts(bytes: Vec<u8>) -> Vec<Vec<u8>> {
        let bundle = Bundle::parse(bytes).unwrap();
        (0..bundle.resource_count()).map(|i| bundle.resource(i).unwrap().to_vec()).collect()
    }

    /// With the dump of the game: Reshiram and Zekrom light their tail in the attacks. After the change the waiting motion
    /// shows the same color and the size of the file is the same.
    #[test]
    fn the_glow_stays_on_while_the_pokemon_waits() {
        for species in [643usize, 644] {
            let Some(bytes) = motion_file(species) else { return };
            let size = bytes.len();
            let plan = plan(&parts(bytes.clone())).expect("the glow is found");
            assert!(plan.targets.values().any(|v| *v > 0.9), "{plan:?}");
            let changed = keep_on(bytes).unwrap().expect("the file changes");
            assert_eq!(changed.len(), size);
            let after = parts(changed);
            let idle = Look::read(&after, 0);
            let mut checked = 0;
            for (name, value) in &plan.targets {
                let curve = numbers(&idle).find(|(n, _)| n == name).map(|(_, c)| c.clone());
                if let Some(curve) = curve {
                    checked += 1;
                    for frame in [0.0, 10.0, 35.0, 60.0] {
                        assert!((curve.at(frame) - value).abs() < 0.01, "{name} at {frame}: {} instead of {value}", curve.at(frame));
                    }
                }
            }
            assert!(checked > 0, "the waiting motion has the numbers of the glow");
        }
    }

    /// With the dump, `GLOW_OUT` set: lists the species that have a glow, and how many numbers of the waiting motions change.
    #[test]
    fn list_the_glows_of_the_game() {
        let (Ok(root), Ok(out)) = (std::env::var("GEN6_DUMP"), std::env::var("GLOW_OUT")) else { return };
        let archive = crate::Garc::open(&crate::archive_path(std::path::Path::new(&root), 8)).unwrap();
        let list = archive.first_file_decompressed(0).unwrap();
        let mut text = String::new();
        for species in 1..=721usize {
            let first = usize::from(u16::from_le_bytes([list[(species - 1) * 4], list[(species - 1) * 4 + 1]]));
            let Some(bytes) = archive.first_file_decompressed(crate::game::Game::model_file(first) + 5) else { continue };
            let Ok(bundle) = Bundle::parse(bytes.clone()) else { continue };
            let parts: Vec<Vec<u8>> = (0..bundle.resource_count()).filter_map(|i| bundle.resource(i).map(<[u8]>::to_vec)).collect();
            if let Some(plan) = plan(&parts) {
                let works = keep_on(bytes).map(|r| r.is_some()).unwrap_or(false);
                text.push_str(&format!("{species} motion {} frame {} numbers {} works {works}
", plan.motion, plan.frame, plan.targets.len()));
            }
        }
        std::fs::write(out, text).unwrap();
    }

    #[test]
    fn a_pokemon_without_a_glow_is_left_alone() {
        // Bulbasaur (1) has no attack glow.
        let Some(bytes) = motion_file(1) else { return };
        assert_eq!(keep_on(bytes).unwrap(), None);
    }
}
