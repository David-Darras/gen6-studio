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

//! The repair of the outline of the models that an older importer wrote.
//!
//! A material has a kind of outline (`$EdgeType`): 0 draws it from the normals and from the color of the vertices, 1 draws it from the
//! color of the vertices only. The old importer copied a material of kind 1 to the body of the new models, but it gives all the
//! vertices the same color: the body had no outline, and only the eyes (kind 0) had one. This module sets the kind of such a
//! material back to 0. The change is one word: the file keeps its size.

use crate::template::Template;

/// The model file of a pack of files (`0.pc`) with the kind of outline set to 0 on the materials of kind 1 whose name does not end
/// with `Vco`. Gives `None` when nothing changes.
pub fn repair(model_pack: &[u8]) -> Result<Option<Vec<u8>>, String> {
    let entries = crate::pc::entries(model_pack)?;
    let entry = entries.first().ok_or("The pack of the model is empty.")?;
    let start = entry.as_ptr() as usize - model_pack.as_ptr() as usize;
    let template = Template::open(entry)?;
    let mut out = model_pack.to_vec();
    let mut changed = false;
    let model = template.c32(template.c32(0));
    let materials = template.c32(model + 0x34);
    for place in 0..template.c32(model + 0x38) {
        let (stride, _, name_at) = template.material_places();
        let md = materials + stride * place;
        let name = template.string(template.c32(md + name_at));
        if name.ends_with("Vco") {
            continue;
        }
        // The map of the metadata: the entries (name, type and count, words), 12 bytes each.
        let map = template.c32(template.c32(md) + 0x10C);
        let (entries_at, count) = (template.c32(map), template.c32(map + 4));
        for k in 0..count {
            let e = entries_at + 12 * k;
            if template.string(template.c32(e)) != "$EdgeType" {
                continue;
            }
            let word = template.c + template.c32(e + 8);
            let value = u32::from_le_bytes([template.d[word], template.d[word + 1], template.d[word + 2], template.d[word + 3]]);
            if value == 1 {
                out[start + word..start + word + 4].copy_from_slice(&0u32.to_le_bytes());
                changed = true;
            }
        }
    }
    Ok(changed.then_some(out))
}

#[cfg(test)]
mod test {
    use super::*;

    /// A file that is not a pack of files is refused.
    #[test]
    fn a_model_that_is_not_a_pack_gives_an_error() {
        assert!(repair(b"not a pack").is_err());
    }
}
