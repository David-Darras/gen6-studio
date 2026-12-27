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

//! Repairs the looks of a converted model when it is written for the game.
//!
//! The faults come from the conversion: a model that was made on the materials of another Pokémon keeps the settings of the flames of
//! that Pokémon for parts of its body, and the older games (X and Y) read some values that the newer games ignore. Every repair writes
//! over values that are in the file, so the file keeps its size.

use crate::template::Template;

/// The material that shows that a model was made on the materials of Charmeleon, with the picture that this material has then.
/// Charmeleon itself has another picture there.
const BORROWED_MATERIALS: &[(&str, &str)] = &[("Body01", "pm0005_00_Eye1"), ("RIris", "FireStenA1")];
/// The kind of outline of a part of the body: the game draws it from the directions of the surface.
const BODY_OUTLINE: u32 = 0;

/// The registers of the graphics chip that the repairs read: the mix with the picture behind, the alpha test, the mask test, the depth,
/// and the first register of each of the six color steps.
const BLEND: u16 = 0x101;
const ALPHA_TEST: u16 = 0x104;
const MASK_TEST: u16 = 0x105;
const DEPTH: u16 = 0x107;
/// The mix that adds the new color to the one behind (the part of the color behind is 1), and the one that covers it.
const ADD_ALL: u32 = 1;
const COVER: u32 = 0x0101;
/// The colors (blue, green, red) of the flames whose picture has no color of its own: the outer part, then the inner one.
const FLAME_COLORS: &[(&str, u32)] = &[("FireMask", 0x0014_64FF), ("FireCore", 0x0050_DCFF)];
const STEPS: [u16; 6] = [0xC0, 0xC8, 0xD0, 0xD8, 0xF0, 0xF8];
/// The sources of a color step: the first picture and the constant color.
const FIRST_PICTURE: u32 = 3;
const CONSTANT: u32 = 14;
/// The value of the alpha test that lets everything pass.
const NO_ALPHA_TEST: u32 = 0x10;

/// The numbers of the vertex program that the repairs read: the scales of the texture positions of a mesh (x, y and z for the three
/// positions), and the texture position that each unit of a material takes.
const POSITION_SCALES: usize = 8;
const POSITION_SOURCES: usize = 10;
/// The register with the switches of the vertex program, and the switches that make the positions of the second and the third pictures.
const SWITCHES: u16 = 0x2B0;
const POSITION_SWITCHES: [u32; 2] = [1 << 13, 1 << 14];
/// Where the values of the texture units, the constant colors and the color of each step are in the values of a material.
const UNIT_VALUES: usize = 0x0C;
const CONSTANT_COLORS: usize = 0x6C;
const COLORS_OF_STEPS: usize = 0xC0;

/// The places of the numbers that a list of commands gives to the vertex program: the vector, the number in it (x is 0), the value and
/// the place of the value in the list. A vector comes with its last number first.
pub fn program_numbers(words: &[u32]) -> Vec<(usize, usize, f32, usize)> {
    let mut out = Vec::new();
    let (mut first, mut sent) = (0usize, 0usize);
    let mut at = 0;
    while at + 1 < words.len() {
        let (value, header) = (words[at], words[at + 1]);
        let extra = (header >> 20 & 0x7FF) as usize;
        let register = header & 0xFFFF;
        if (0x2C0..=0x2C8).contains(&register) {
            let mut places: Vec<usize> = std::iter::once(at).chain(at + 2..at + 2 + extra).collect();
            if register == 0x2C0 {
                (first, sent) = ((value & 0xFF) as usize, 0);
                places.remove(0);
            }
            for place in places {
                let Some(&word) = words.get(place) else { break };
                out.push((first + sent / 4, 3 - sent % 4, f32::from_bits(word), place));
                sent += 1;
            }
        }
        at += 2 + extra + extra % 2;
    }
    out
}

/// True when the material covers what is behind it: the mix takes all of the new color and none of the old one.
fn is_opaque(blend: u32) -> bool {
    blend >> 16 & 0xFF == 0x01
}

/// True for a part of the body in a borrowed material: it covers what is behind it and it writes its depth. A real flame uses the mask
/// test, and it keeps its own kind of outline: the game does not show it with the one of a body.
fn is_body(blend: Option<u32>, depth: Option<u32>, mask_test: Option<u32>) -> bool {
    blend.is_none_or(is_opaque) && depth.is_some_and(|v| v >> 12 & 1 != 0) && mask_test.is_none_or(|v| v & 1 == 0)
}

/// The values to write over the ones of the file: the place in the file and the value.
struct Changes(Vec<(usize, u32)>);

impl Changes {
    fn apply(self, data: &mut [u8]) -> Result<bool, String> {
        let mut changed = false;
        for (at, value) in self.0 {
            let bytes = data.get_mut(at..at + 4).ok_or("A value of the model is outside the file.")?;
            changed |= *bytes != value.to_le_bytes();
            bytes.copy_from_slice(&value.to_le_bytes());
        }
        Ok(changed)
    }
}

fn changes(file: &Template) -> Changes {
    let mut out = Vec::new();
    let model = file.c32(file.c32(0));
    let (stride, pictures, name_at) = file.material_places();
    let list = file.c32(model + 0x34);
    let count = file.c32(model + 0x38);
    let text = |place: usize| if file.relocs.get(&place) == Some(&1) { file.string(file.c32(place)) } else { String::new() };
    let names: Vec<(String, String)> = (0..count).map(|index| (text(list + stride * index + name_at), text(list + stride * index + pictures))).collect();
    let is_borrowed = names.iter().any(|(name, picture)| BORROWED_MATERIALS.contains(&(name.as_str(), picture.as_str())));

    let mut sources = Vec::with_capacity(count);
    let mut switches = Vec::with_capacity(count);
    for (index, (name, _)) in names.iter().enumerate() {
        let content = file.c32(list + stride * index);
        let (start, length) = (file.c32(content + 0xC8), file.c32(content + 0xCC));
        let words = file.cmd(start, length);
        let registers = gen6_core::pica::registers(&words);
        let get = |register: u16| registers.get(&register).copied();
        let place = |word: usize| file.cm + start + 4 * word;
        let opaque = get(BLEND).is_none_or(|v| is_opaque(v.0));

        // A part of the body that has the material of a flame: a flame has no outline, or one of its own.
        let setting = |register: u16| get(register).map(|v| v.0);
        if is_borrowed && is_body(setting(BLEND), setting(DEPTH), setting(MASK_TEST)) {
            let map = file.c32(content + 0x10C);
            for entry in (0..file.c32(map + 4)).map(|k| file.c32(map) + 12 * k) {
                if file.string(file.c32(entry)) == "$EdgeType" {
                    out.push((file.c + file.c32(entry + 8), BODY_OUTLINE));
                }
            }
        }

        // A flame that is multiplied by black shows nothing: it takes its color. It covers what is behind it, as the flames of the game do:
        // a flame that is added to the light blue of a screen becomes white.
        let is_added = get(BLEND).is_some_and(|v| v.0 >> 20 & 0xF == ADD_ALL);
        if name.starts_with("Fire") && !opaque && is_added {
            let flame = FLAME_COLORS.iter().find(|(start, _)| name.starts_with(start)).map_or(0x00FF_FFFF, |f| f.1);
            let mut is_black = false;
            let steps = file.c32(content + COLORS_OF_STEPS);
            for (step, &base) in STEPS.iter().enumerate() {
                let (Some((source, _)), Some((mode, _)), Some((color, word))) = (get(base), get(base + 2), get(base + 3)) else { continue };
                let has_constant = source & 0xF == CONSTANT || source >> 4 & 0xF == CONSTANT;
                if mode & 0xF == 1 && has_constant && color & 0x00FF_FFFF == 0 {
                    is_black = true;
                    out.push((place(word), color | flame));
                    let slot = file.c + content + CONSTANT_COLORS + 4 * (steps >> (4 * step) & 0xF);
                    if steps >> (4 * step) & 0xF < 6 {
                        out.push((slot, color | flame));
                    }
                }
            }
            if is_black {
                out.extend(get(BLEND).map(|(value, word)| (place(word), value & 0xFFFF | COVER << 16)));
            }
        }

        let mut taken = [0usize; 3];
        for (vector, number, value, _) in program_numbers(&words) {
            if vector == POSITION_SOURCES && number < 3 {
                taken[number] = value as usize;
            }
        }
        sources.push(taken);
        switches.push((1..3).filter(|unit| !text(list + stride * index + pictures + 4 * unit).is_empty()).fold(0, |all, unit| all | POSITION_SWITCHES[unit - 1]));
        if !file.old {
            continue;
        }

        // The last step gives the opacity. X and Y have no opacity in the constant color of that step: every point would fail the alpha
        // test, and a see-through part would be invisible.
        if let Some((source, word)) = get(STEPS[5]).filter(|v| v.0 >> 16 & 0xF == CONSTANT) {
            if !opaque {
                out.push((place(word), source & !0x000F_0000 | FIRST_PICTURE << 16));
            } else if let Some((_, word)) = get(ALPHA_TEST).filter(|v| v.0 & 1 != 0) {
                out.push((place(word), NO_ALPHA_TEST));
            }
        }

        // A unit that shows a reflection says it in its values too: X and Y take the picture at the corner otherwise.
        for (unit, &source) in taken.iter().enumerate() {
            let at = content + UNIT_VALUES + 0x18 * unit;
            let value = file.c32(at) as u32;
            if source == 3 || source == 4 {
                if text(list + stride * index + pictures + 4 * unit).is_empty() || value >> 16 & 0xFF != 0 {
                    continue;
                }
                out.push((file.c + at, value | 2 << 16));
            }
        }
    }
    if !file.old {
        return Changes(out);
    }

    // The second and the third texture positions of a mesh have a scale of zero after the conversion: the newer games do not read it.
    // X and Y then take the corner of the picture for the whole mesh.
    let meshes = file.c32(model + 16 * 4);
    for mesh in (0..file.c32(model + 17 * 4)).map(|k| meshes + 56 * k) {
        let material = file.c32(mesh) & 0xFFFF;
        let (Some(taken), Some(&needed)) = (sources.get(material), switches.get(material)) else { continue };
        // Every picture of a material needs its position, as in the models of the game: the shades of the body are in the third one.
        for draw in (0..file.c32(mesh + 20)).map(|k| file.c32(mesh + 16) + 52 * k) {
            let start = file.c32(draw + 44);
            if let Some(&(value, word)) = gen6_core::pica::registers(&file.cmd(start, file.c32(draw + 48))).get(&SWITCHES) {
                out.push((file.cm + start + 4 * word, value | needed));
            }
        }
        let start = file.c32(mesh + 8);
        let numbers = program_numbers(&file.cmd(start, file.c32(mesh + 12)));
        let scale = |number: usize| numbers.iter().rev().find(|n| n.0 == POSITION_SCALES && n.1 == number);
        let Some(first) = scale(0).map(|n| n.2).filter(|&v| v != 0.0) else { continue };
        for position in 1..3 {
            if let Some(&(_, _, value, word)) = scale(position).filter(|_| taken.contains(&position)) {
                if value == 0.0 {
                    out.push((file.cm + start + 4 * word, first.to_bits()));
                }
            }
        }
    }
    Changes(out)
}

/// The model file of a pack of files (`0.pc`) with the repairs. Gives `None` when nothing changes.
pub fn looks(model_pack: &[u8]) -> Result<Option<Vec<u8>>, String> {
    let mut entries: Vec<Vec<u8>> = crate::pc::entries(model_pack)?.into_iter().map(<[u8]>::to_vec).collect();
    let entry = entries.first_mut().ok_or("The pack of the model is empty.")?;
    let found = changes(&Template::open(entry)?);
    if !found.apply(entry)? {
        return Ok(None);
    }
    // The game takes two materials with the same identifier for one: the identifiers follow the values.
    if Template::open(entry)?.old {
        *entry = crate::older::set_identifiers(std::mem::take(entry))?;
    }
    let mut made = crate::pc::pack(&entries);
    made[..2].copy_from_slice(&model_pack[..2]);
    Ok(Some(made))
}

#[cfg(test)]
mod test {
    use super::*;

    /// The numbers of a vector come from w to x, and the next vector follows. The first word of a run is the vector.
    #[test]
    fn the_numbers_of_the_vertex_program_have_their_places() {
        let f = |v: f32| v.to_bits();
        let words = [0x8000_0007, 0x000F_02C0, f(7.0), 0x007F_02C1, f(6.0), f(5.0), f(4.0), f(0.5), f(0.0), f(0.0), f(1.0), 0];
        let numbers = program_numbers(&words);
        let scale = |number: usize| numbers.iter().find(|n| n.0 == POSITION_SCALES && n.1 == number).map(|n| (n.2, n.3));
        assert_eq!((scale(0), scale(1), scale(3)), (Some((1.0, 10)), Some((0.0, 9)), Some((0.5, 7))));
    }

    /// The flames of Galarian Moltres are opaque and they write their depth, as a body: only the mask test tells that they are flames.
    #[test]
    fn a_flame_with_a_mask_is_not_a_part_of_the_body() {
        let (opaque, depth) = (Some(0x0101_0000), Some(0x1F51));
        assert!(is_body(opaque, depth, Some(0xFF40)));
        assert!(!is_body(opaque, depth, Some(0xFF78_FF11)));
        assert!(!is_body(Some(0x0706_0000), depth, None));
        assert!(!is_body(opaque, Some(0x0F51), None));
    }

    /// With the dump of the game: the models of the game are right already, so the repairs change nothing in them.
    #[test]
    fn the_models_of_the_game_need_no_repair() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let archive = gen6_core::Garc::open(&gen6_core::Dump::open(&root).unwrap().archive(8)).unwrap();
        let mut count = 0;
        for model in (0..60).filter_map(|k| archive.first_file_decompressed(gen6_core::game::Game::model_file(12 * k))) {
            assert!(looks(&model).unwrap().is_none(), "a model of the game changed");
            count += 1;
        }
        assert!(count > 50, "{count} models");
    }

    #[test]
    fn a_model_that_is_not_a_pack_gives_an_error() {
        assert!(looks(b"not a pack").is_err());
    }
}
