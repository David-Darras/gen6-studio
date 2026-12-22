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

//! The constant colors of the materials of a model file (the flames and the gas are colored by them).
//!
//! A material keeps its six constant colors in its values, at 0x6c (4 bytes each: red, green, blue, opacity). The steps of the mix of
//! the material have the same colors in their commands (the register 3 of each step). Both places are written together.

use crate::model::File;
use crate::pica::registers;

/// The start of the six constant colors, from the values of a material.
const CONSTANTS: usize = 0x6c;
/// The registers of the six steps of the mix (the color of a step is the register `base + 3`).
const STEP_REGISTERS: [u16; 6] = [0xc0, 0xc8, 0xd0, 0xd8, 0xf0, 0xf8];

/// The constant colors of a material.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialColors {
    pub name: String,
    pub constants: [[u8; 4]; 6],
}

/// The places of a material in the file: its values and its commands of the mix.
pub(crate) struct Place {
    pub(crate) name: String,
    pub(crate) params: usize,
}

pub(crate) fn places(file: &File) -> Result<Vec<Place>, String> {
    let content = file.content;
    let table = content + file.u32(content)? as usize;
    let model = content + file.u32(table)? as usize;
    let count = file.u32(model + 0x38)? as usize;
    let material_table = content + file.u32(model + 0x34)? as usize;
    let name_table = content + file.u32(model + 0x3c)? as usize;
    (0..count)
        .map(|i| Ok(Place { name: file.name(file.u32(name_table + 12 * (i + 1) + 8)?), params: content + file.u32(material_table + file.layout.material_size * i)? as usize }))
        .collect()
}

/// The constant colors of each material of a model file.
pub fn read(data: &[u8]) -> Result<Vec<MaterialColors>, String> {
    let file = File::new(data)?;
    places(&file)?
        .into_iter()
        .map(|place| {
            let mut constants = [[0u8; 4]; 6];
            for (k, color) in constants.iter_mut().enumerate() {
                let word = file.u32(place.params + CONSTANTS + 4 * k)?;
                *color = word.to_le_bytes();
            }
            Ok(MaterialColors { name: place.name, constants })
        })
        .collect()
}

/// A model file where the constant colors that `changes` name (material, color number, red, green and blue) have their new value, in the
/// values of the material and in the steps of the mix that use them. The opacity stays. The size of the file does not change.
pub fn write(data: &[u8], changes: &[(String, u8, [u8; 3])]) -> Result<Vec<u8>, String> {
    let file = File::new(data)?;
    let mut out = data.to_vec();
    for place in places(&file)? {
        for (_, slot, rgb) in changes.iter().filter(|c| c.0 == place.name && c.1 < 6) {
            let at = place.params + CONSTANTS + 4 * usize::from(*slot);
            let word = out.get_mut(at..at + 4).ok_or("The model file is cut.")?;
            word[..3].copy_from_slice(rgb);
            // The steps of the mix that take this color.
            let assigned = file.u32(place.params + 0xc0)?;
            let (commands, length) = (file.u32(place.params + 0xc8)? as usize, file.u32(place.params + 0xcc)? as usize);
            let regs = registers(&file.words(commands, length)?);
            for (step, base) in STEP_REGISTERS.iter().enumerate() {
                if (assigned >> (4 * step) & 0xf) as u8 != *slot {
                    continue;
                }
                if let Some(&(value, word_at)) = regs.get(&(base + 3)) {
                    let place_in_file = file.commands + commands + 4 * word_at;
                    let mut bytes = value.to_le_bytes();
                    bytes[..3].copy_from_slice(rgb);
                    out.get_mut(place_in_file..place_in_file + 4).ok_or("The model file is cut.")?.copy_from_slice(&bytes);
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod test {
    use super::*;

    /// With the dump of the game: the colors of the values of a material are the colors of its steps, and a change is read back.
    #[test]
    fn the_flame_colors_of_ponyta_are_read_and_written() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = crate::Dump::open(&root).unwrap();
        let archive = crate::Garc::open(&dump.archive(8)).unwrap();
        let list = archive.first_file(0).unwrap();
        let first = usize::from(u16::from_le_bytes([list[76 * 4], list[76 * 4 + 1]]));
        let parts = archive.first_file_decompressed(crate::game::Game::model_file(first)).unwrap();
        let (_, pieces) = crate::bundle::split(&parts).unwrap();
        let model = pieces[0];
        let colors = read(model).unwrap();
        let flame = colors.iter().find(|m| m.name == "FireStenA").unwrap();
        let parsed = crate::model::parse_model(model).unwrap();
        let material = parsed.materials.iter().find(|m| m.name == "FireStenA").unwrap();
        for (step, stage) in material.stages.iter().enumerate() {
            let slot = usize::from(material.colour_slots[step]);
            if slot == 3 || slot == 4 {
                assert_eq!(&flame.constants[slot][..3], &stage.constant[..3], "step {step}");
            }
        }
        let changed = write(model, &[("FireStenA".into(), 3, [10, 20, 30])]).unwrap();
        assert_eq!(changed.len(), model.len());
        let again = read(&changed).unwrap();
        assert_eq!(&again.iter().find(|m| m.name == "FireStenA").unwrap().constants[3][..3], &[10, 20, 30]);
        let parsed = crate::model::parse_model(&changed).unwrap();
        let material = parsed.materials.iter().find(|m| m.name == "FireStenA").unwrap();
        assert!(material.stages.iter().enumerate().any(|(step, s)| material.colour_slots[step] == 3 && s.constant[..3] == [10, 20, 30]));
    }
}
