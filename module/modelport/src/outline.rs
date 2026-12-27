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

/// The repair of a model that has no outline at all: every material is of kind 1 and none is made for it (a name with `Vco`). Gives `None`
/// for any other model.
pub fn repair_bare(model_pack: &[u8]) -> Result<Option<Vec<u8>>, String> {
    let entry = *crate::pc::entries(model_pack)?.first().ok_or("The pack of the model is empty.")?;
    let template = Template::open(entry)?;
    let model = template.c32(template.c32(0));
    let (stride, _, name_at) = template.material_places();
    let is_bare = (0..template.c32(model + 0x38)).map(|place| template.c32(model + 0x34) + stride * place).all(|md| {
        let kinds = template.metadata(template.c32(template.c32(md) + 0x10C));
        let is_first = kinds.iter().any(|(name, _, words)| name == "$EdgeType" && words.first() == Some(&1));
        is_first && !template.string(template.c32(md + name_at)).contains("Vco")
    });
    if is_bare { repair(model_pack) } else { Ok(None) }
}

/// The kind of outline of each material of a model file, by its name: `kinds` gives the materials to change. Gives the number of
/// materials that changed. The change is one word for each: the file keeps its size.
pub fn set_kinds(model_file: &mut [u8], kinds: &std::collections::HashMap<String, u32>) -> Result<usize, String> {
    let mut words = Vec::new();
    {
        let template = Template::open(model_file)?;
        let model = template.c32(template.c32(0));
        let materials = template.c32(model + 0x34);
        for place in 0..template.c32(model + 0x38) {
            let (stride, _, name_at) = template.material_places();
            let md = materials + stride * place;
            let Some(&kind) = kinds.get(&template.string(template.c32(md + name_at))) else { continue };
            // The map of the metadata: the entries (name, type and count, words), 12 bytes each.
            let map = template.c32(template.c32(md) + 0x10C);
            let (entries_at, count) = (template.c32(map), template.c32(map + 4));
            for k in 0..count {
                let e = entries_at + 12 * k;
                if template.string(template.c32(e)) == "$EdgeType" {
                    words.push((template.c + template.c32(e + 8), kind));
                }
            }
        }
    }
    let mut changed = 0;
    for (word, kind) in words {
        let bytes = model_file.get_mut(word..word + 4).ok_or("The kind of outline of a material is outside the file.")?;
        if bytes != kind.to_le_bytes() {
            bytes.copy_from_slice(&kind.to_le_bytes());
            changed += 1;
        }
    }
    Ok(changed)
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
