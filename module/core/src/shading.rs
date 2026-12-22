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


//! The shadow of the body of a Pokémon: where it starts and how soft its edge is.
//!
//! The materials of a body have a table of the light that is read with the angle between the surface and the view (its
//! cosine: 1 for a surface that faces the view, 0 on the border of the model). The table is 0 in the shadow and 1 in the
//! light. The color of the shadow is a constant color of the material (see [`crate::model_colors`]).
//!
//! A table has 256 values: the first 128 for the cosines from 0 to 1, the others for the cosines from -1 to 0. The file
//! gives each value (12 bits) with its difference to the next one (a sign and 11 bits).

use crate::model::File;

/// The shadow of a model.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Shadow {
    /// The cosine where the light starts: more gives a larger shadow.
    pub start: f32,
    /// The cosines that the edge of the shadow covers: more gives a softer edge.
    pub softness: f32,
}

/// The values of a table, from the cosine: the place k is the cosine k / 128, and the places from 128 are the negative ones.
pub(crate) fn cosine(place: usize) -> f32 {
    (if place < 128 { place as f32 } else { place as f32 - 256.0 }) / 128.0
}

impl Shadow {
    /// The table of this shadow.
    pub(crate) fn table(&self) -> [f32; 256] {
        std::array::from_fn(|place| ((cosine(place) - self.start) / self.softness.max(1.0 / 128.0)).clamp(0.0, 1.0))
    }

    /// The shadow that a table draws: the straight edge that goes through the places where it leaves 0 and where it comes
    /// to 1. `None` for a table that does not go from 0 to 1.
    pub(crate) fn of_table(table: &[f32; 256]) -> Option<Shadow> {
        // From the cosine -0.5 to 1.
        let places = (192..256).chain(0..128);
        let first = places.clone().find(|&p| table[p] > 0.05)?;
        let last = places.clone().find(|&p| table[p] >= 0.95)?;
        let (a, b) = (cosine(first), cosine(last));
        let softness = if table[last] > table[first] { (b - a) / (table[last] - table[first]) } else { 0.0 };
        let start = a - table[first] * softness;
        Some(Shadow { start: (start * 100.0).round() / 100.0, softness: (softness.max(0.01) * 100.0).round() / 100.0 })
    }
}

/// The names (set and table) of the shadow tables of a model file: the ones of the materials that have the shading of a body.
fn shadow_tables(file: &File) -> Result<Vec<(String, String)>, String> {
    let mut names = Vec::new();
    for place in crate::model_colors::places(file)? {
        let flags = file.u32(place.params + 4)?;
        let (material, light) = (flags & 0xffff, flags >> 16 & 0xff);
        // A material with the light of the fragment and the reflection: the body of a Pokémon.
        if material & 1 == 0 || light & 0x10 == 0 {
            continue;
        }
        let name = (file.name(file.u32(place.params + 0xd4 + 12)?), file.name(file.u32(place.params + 0xec + 12)?));
        if !names.contains(&name) {
            names.push(name);
        }
    }
    Ok(names)
}

/// The word of a value of a table, with its difference to the next value.
fn word(value: f32, next: f32) -> u32 {
    let level = (value * 4095.0).round() as u32;
    let difference = next - value;
    let size = (difference.abs() * 2047.0).round().min(2047.0) as u32;
    level | size << 12 | u32::from(difference < 0.0 && size > 0) << 23
}

/// A model file where the shadow tables of the body have this shadow. The size of the file does not change.
pub fn write(data: &[u8], shadow: Shadow) -> Result<Vec<u8>, String> {
    let file = File::new(data)?;
    let wanted = shadow_tables(&file)?;
    let table = shadow.table();
    let mut out = data.to_vec();
    let content = file.content;
    let (list, count) = (content + file.u32(content + 48)? as usize, file.u32(content + 52)? as usize);
    for set in 0..count.min(64) {
        let at = content + file.u32(list + 4 * set)? as usize;
        let (samplers, length) = (content + file.u32(at)? as usize, file.u32(at + 4)? as usize);
        let set_name = file.name(file.u32(at + 8)?);
        for k in 0..length.min(64) {
            let sampler = samplers + 16 * k;
            let name = file.name(file.u32(sampler + 12)?);
            if !wanted.iter().any(|(s, n)| *s == set_name && *n == name) {
                continue;
            }
            let offset = file.u32(sampler + 4)? as usize;
            let words = file.words(offset, file.u32(sampler + 8)? as usize)?;
            let mut next = 0usize;
            let mut changes = Vec::new();
            crate::pica::each_write(&words, |register, value, place| {
                if register == 0x1c5 {
                    next = (value & 0xff) as usize;
                } else if (0x1c8..0x1d0).contains(&register) && next < 256 {
                    // The last value of each half has no next one.
                    let after = if next % 128 == 127 { (next + 1) % 256 } else { next + 1 };
                    changes.push((place, word(table[next], table[after])));
                    next += 1;
                }
            });
            for (place, value) in changes {
                let at = file.commands + offset + 4 * place;
                out.get_mut(at..at + 4).ok_or("The model file is cut.")?.copy_from_slice(&value.to_le_bytes());
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn a_shadow_comes_back_from_its_table() {
        for shadow in [Shadow { start: 0.2, softness: 0.4 }, Shadow { start: -0.1, softness: 0.3 }, Shadow { start: 0.5, softness: 0.05 }] {
            let found = Shadow::of_table(&shadow.table()).unwrap();
            assert!((found.start - shadow.start).abs() < 0.03 && (found.softness - shadow.softness).abs() < 0.05, "{shadow:?} {found:?}");
        }
    }

    /// With the dump of the game: the words of the tables of the game are the ones that [`word`] makes from their values, and a
    /// new shadow is read back by the drawing.
    #[test]
    fn the_shadow_of_a_model_of_the_game_is_changed() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = crate::Dump::open(&root).unwrap();
        let archive = crate::Garc::open(&dump.archive(8)).unwrap();
        let list = archive.first_file(0).unwrap();
        for species in [6usize, 25] {
            let first = usize::from(u16::from_le_bytes([list[(species - 1) * 4], list[(species - 1) * 4 + 1]]));
            let bundle = archive.first_file_decompressed(crate::game::Game::model_file(first)).unwrap();
            let model = crate::bundle::split(&bundle).unwrap().1[0];
            // The format of the words, on the tables of the game.
            let file = File::new(model).unwrap();
            let content = file.content;
            let at = content + file.u32(file.content + file.u32(content + 48).unwrap() as usize).unwrap() as usize;
            let sampler = content + file.u32(at).unwrap() as usize;
            let words = file.words(file.u32(sampler + 4).unwrap() as usize, file.u32(sampler + 8).unwrap() as usize).unwrap();
            let mut values = Vec::new();
            crate::pica::each_write(&words, |register, value, _| {
                if (0x1c8..0x1d0).contains(&register) {
                    values.push(value);
                }
            });
            assert_eq!(values.len(), 256);
            for k in 0..126 {
                let level = |word: u32| (word & 0xfff) as f32 / 4095.0;
                let (made, game) = (word(level(values[k]), level(values[k + 1])), values[k]);
                assert!((made >> 12 & 0x7ff).abs_diff(game >> 12 & 0x7ff) <= 1 && (made >> 23 == game >> 23 || game >> 12 & 0x7ff <= 1), "species {species} place {k}: {made:06x} {game:06x}");
            }
            let shadow = Shadow { start: 0.4, softness: 0.1 };
            let changed = write(model, shadow).unwrap();
            assert_eq!(changed.len(), model.len());
            let parsed = crate::model::parse_model(&changed).unwrap();
            let found = parsed.materials.iter().filter_map(|m| m.gpu.as_ref()?.shadow()).next().unwrap();
            assert!((found.start - 0.4).abs() < 0.02 && (found.softness - 0.1).abs() < 0.03, "{found:?}");
        }
    }
}
