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

//! Adds and deletes layers: the only changes that move things in the file.
//!
//! The file starts with a header, then the block `DATA` (dictionaries by name, then the objects, then the texts), then the block
//! `IMAG` (the bytes of the pictures). The particle model of the file has the list of its emitters (one for each layer), and the lists of
//! its meshes, materials, shapes and sets of particles. A set has one shape, one mesh and one material.
//!
//! Every place in the file is an offset that counts from the word that holds it. So:
//!
//! - **a copy** of an object keeps its offsets that point inside the copy, and the ones that point outside are written again. The copies
//!   and the longer lists go at the end of the file: nothing that was there moves.
//! - **a deletion** takes the objects out of the lists. Their bytes stay (nothing points to them any more), without their signature, so
//!   that a later read does not find them; the bytes of a picture that is not used any more become zeros.

use super::{rel_at, Effect, Updater, EMITTER_SIGNATURE, MATERIAL_SIGNATURE, MIX_STEPS, NAME, REFERENCE_NAME, SET_NAME, SET_PATH, SET_SHAPE_INDEX, SET_SIGNATURE, TEXTURE_SIGNATURE};
use std::collections::BTreeSet;

/// The dictionaries of the block `DATA`: the number of their entries, then their place.
const DICTIONARIES: usize = 0x1C;
const MODELS: usize = 0;
const TEXTURES: usize = 1;
const EMITTERS: usize = 15;

// The places in the particle model of the number of a list; the place of the list is 4 bytes after.
const CHILDREN: usize = 0x20;
const MESHES: usize = 0xB4;
const MATERIALS: usize = 0xBC;
const SHAPES: usize = 0xC4;
const SETS: usize = 0xE0;

// The places in a mesh of the numbers of its shape and of its material.
const MESH_SHAPE: usize = 0x18;
const MESH_MATERIAL: usize = 0x1C;
// The offsets of a mesh: the model that has it, and the name of the part of the model that shows or hides it.
const MESH_OWNER: usize = 0x20;
const MESH_NODE_NAME: usize = 0x70;
// The words of an emitter that are numbers although they stand among offsets: its number, and the values of its emission.
const EMITTER_NUMBER: usize = 0xB4;
const EMITTER_VALUES: std::ops::Range<usize> = 0xC0..0xE0;
/// In the rule of a set that makes other particles: the name of their set.
const CHILD_SET: usize = 16;

/// The signatures of the objects of an effect file, at the byte 4 of the object.
const OBJECTS: [&[u8; 4]; 7] = [EMITTER_SIGNATURE, SET_SIGNATURE, MATERIAL_SIGNATURE, TEXTURE_SIGNATURE, b"SHDR", b"SOBJ", b"CMDL"];

/// The objects of a layer: the emitter, and its set of particles with what draws it.
struct Parts {
    emitter: usize,
    set: usize,
    mesh: usize,
    shape: usize,
    material: usize,
}

impl Effect {
    fn model(&self) -> Result<usize, String> {
        self.dictionary(MODELS).first().map(|&(_, value)| value).ok_or_else(|| "This effect has no model: its layers cannot change.".to_string())
    }

    /// The entries of the dictionary at a place: the place of the name and of the value of each one.
    fn entries_at(&self, at: usize) -> Vec<(usize, usize)> {
        if at + 12 > self.data.len() || &self.data[at..at + 4] != b"DICT" {
            return Vec::new();
        }
        let count = self.u32_at(at + 8) as usize;
        (1..=count.min(1000))
            .filter_map(|node| {
                let node = at + 12 + 16 * node;
                (node + 16 <= self.data.len()).then(|| Some((rel_at(&self.data, node + 8)?, rel_at(&self.data, node + 12)?))).flatten()
            })
            .collect()
    }

    fn dictionary(&self, number: usize) -> Vec<(usize, usize)> {
        let field = DICTIONARIES + 8 * number;
        match (self.u32_at(field), rel_at(&self.data, field + 4)) {
            (0, _) | (_, None) => Vec::new(),
            (_, Some(at)) => self.entries_at(at),
        }
    }

    /// The objects of a list of the model: the number of the list is at `field`, the place of the list after it.
    fn list(&self, field: usize) -> Vec<usize> {
        let count = self.u32_at(field) as usize;
        let Some(base) = rel_at(&self.data, field + 4).filter(|&base| base + 4 * count <= self.data.len()) else { return Vec::new() };
        (0..count).filter_map(|k| rel_at(&self.data, base + 4 * k)).collect()
    }

    fn put_offset(&mut self, at: usize, target: usize) {
        self.put_u32(at, (target as i64 - at as i64) as u32);
    }

    /// Writes a shorter list over the old one.
    fn shorten_list(&mut self, field: usize, objects: &[usize]) {
        let Some(base) = rel_at(&self.data, field + 4) else { return };
        let old = self.u32_at(field) as usize;
        for k in 0..old {
            self.put_u32(base + 4 * k, 0);
        }
        for (k, &object) in objects.iter().enumerate() {
            self.put_offset(base + 4 * k, object);
        }
        self.put_u32(field, objects.len() as u32);
    }

    /// Writes the nodes of a dictionary of names at a place: the tree that finds a name, then the places of the names and of the values.
    fn write_dictionary(&mut self, at: usize, entries: &[(usize, usize)]) {
        let names: Vec<Vec<u8>> = entries.iter().map(|&(name, _)| self.data[name..].iter().take_while(|&&b| b != 0).copied().collect()).collect();
        let refs: Vec<&[u8]> = names.iter().map(Vec::as_slice).collect();
        self.data[at..at + 4].copy_from_slice(b"DICT");
        self.put_u32(at + 4, (12 + 16 * (entries.len() + 1)) as u32);
        self.put_u32(at + 8, entries.len() as u32);
        for (index, node) in gen6_core::patricia::build(&refs).into_iter().enumerate() {
            let place = at + 12 + 16 * index;
            self.put_u32(place, node.ref_bit);
            self.put_u32(place + 4, node.left as u32 | (node.right as u32) << 16);
            match index.checked_sub(1).and_then(|k| entries.get(k)) {
                Some(&(name, value)) => {
                    self.put_offset(place + 8, name);
                    self.put_offset(place + 12, value);
                }
                None => {
                    self.put_u32(place + 8, 0);
                    self.put_u32(place + 12, 0);
                }
            }
        }
    }

    /// Takes entries out of a dictionary: `field` has its number of entries, then its place.
    fn drop_from_dictionary(&mut self, field: usize, value: usize) {
        let Some(at) = rel_at(&self.data, field + 4) else { return };
        let entries = self.entries_at(at);
        let left: Vec<(usize, usize)> = entries.iter().copied().filter(|&(_, v)| v != value).collect();
        if left.len() == entries.len() {
            return;
        }
        self.write_dictionary(at, &left);
        self.put_u32(field, left.len() as u32);
    }

    /// Makes room at the end of the file (in its last block), and gives its place.
    fn append(&mut self, bytes: usize) -> usize {
        let at = self.data.len().div_ceil(4) * 4;
        self.data.resize((at + bytes).div_ceil(4) * 4, 0);
        at
    }

    /// Writes the sizes of the file and of its last block again.
    fn close_blocks(&mut self) {
        let total = self.data.len() as u32;
        self.put_u32(0x0C, total);
        let data = 0x14;
        let image = data + self.u32_at(data + 4) as usize;
        let last = if image + 8 <= self.data.len() && &self.data[image..image + 4] == b"IMAG" { image } else { data };
        self.put_u32(last + 4, total - last as u32);
    }

    /// The places where an object or a dictionary starts.
    fn starts(&self) -> BTreeSet<usize> {
        (0..self.data.len().saturating_sub(8))
            .step_by(4)
            .filter(|&at| &self.data[at..at + 4] == b"DICT" || OBJECTS.iter().any(|signature| &self.data[at + 4..at + 8] == *signature))
            .collect()
    }

    /// The places of the texts of the file: the names of the objects and of the dictionaries, and the texts around them.
    fn texts(&self, starts: &BTreeSet<usize>) -> BTreeSet<usize> {
        let mut texts = BTreeSet::new();
        for &at in starts {
            if &self.data[at..at + 4] == b"DICT" {
                texts.extend(self.entries_at(at).iter().map(|&(name, _)| name));
            } else if at + NAME + 4 <= self.data.len() {
                texts.extend(rel_at(&self.data, at + NAME).filter(|&t| t != at + NAME));
            }
        }
        // The texts are together at the end of `DATA`: the ones that only an offset inside an object names are there too.
        let end = (0x14 + self.u32_at(0x18) as usize).min(self.data.len());
        if let Some(&first) = texts.first() {
            texts.extend((first + 1..end).filter(|&t| self.data[t - 1] == 0 && self.data[t] != 0));
        }
        texts
    }

    /// True for the objects that are a part of a material: its shader and its references to the pictures.
    fn is_inside_a_material(&self, at: usize) -> bool {
        let signature = &self.data[at + 4..at + 8];
        signature == b"SHDR" || (signature == TEXTURE_SIGNATURE && self.u32_at(at) == 0x2000_0004)
    }

    /// Copies an object (the bytes up to the next object) at the end of the file. Its offsets that point to another object, to a
    /// dictionary or to a text outside of it keep their target. `is_offset` says which words of the object (by their place in it) are
    /// offsets: some numbers would look like one.
    fn copy_object(&mut self, at: usize, starts: &BTreeSet<usize>, texts: &BTreeSet<usize>, is_offset: impl Fn(usize) -> bool) -> usize {
        let block_end = (0x14 + self.u32_at(0x18) as usize).min(self.data.len());
        let limit = if at < block_end { block_end } else { self.data.len() };
        let end = starts.range(at + 1..).copied().find(|&next| !self.is_inside_a_material(next)).unwrap_or(limit).min(limit);
        let new = self.append(end - at);
        let bytes = self.data[at..end].to_vec();
        self.data[new..new + bytes.len()].copy_from_slice(&bytes);
        for place in (0..bytes.len().saturating_sub(3)).step_by(4) {
            let value = i32::from_le_bytes([bytes[place], bytes[place + 1], bytes[place + 2], bytes[place + 3]]);
            let target = (at + place) as i64 + i64::from(value);
            if value == 0 || target < 0 || (at as i64..end as i64).contains(&target) || !is_offset(place) {
                continue;
            }
            let target = target as usize;
            if starts.contains(&target) || texts.contains(&target) {
                self.put_offset(new + place, target);
            }
        }
        new
    }

    /// A name that no object of the same kind has yet.
    fn free_name(taken: &[String], name: &str) -> String {
        let stem = match name.rsplit_once('_') {
            Some((stem, number)) if number.parse::<u32>().is_ok_and(|n| n > 1) => stem,
            _ => name,
        };
        (2..).map(|n| format!("{stem}_{n}")).find(|new| !taken.contains(new)).unwrap_or_default()
    }

    fn write_text(&mut self, text: &str) -> usize {
        let at = self.append(text.len() + 1);
        self.data[at..at + text.len()].copy_from_slice(text.as_bytes());
        at
    }

    /// The set of particles of a name in the model, with the mesh, the shape and the material that draw it.
    fn parts(&self, model: usize, layer: usize) -> Result<Parts, String> {
        let missing = || "This layer does not have the usual objects: it cannot be copied.".to_string();
        let emitter = *self.emitters.get(layer).ok_or("No such layer.")?;
        let set = self.sets[self.group_of(layer).ok_or_else(missing)?];
        let shape_index = self.u32_at(set + SET_SHAPE_INDEX) as usize;
        let shape = *self.list(model + SHAPES).get(shape_index).ok_or_else(missing)?;
        let mesh = self.list(model + MESHES).into_iter().find(|&mesh| self.u32_at(mesh + MESH_SHAPE) as usize == shape_index).ok_or_else(missing)?;
        let materials = rel_at(&self.data, model + MATERIALS + 4).map_or_else(Vec::new, |at| self.entries_at(at));
        let material = materials.get(self.u32_at(mesh + MESH_MATERIAL) as usize).ok_or_else(missing)?.1;
        Ok(Parts { emitter, set, mesh, shape, material })
    }

    /// Adds a layer that is a copy of another one, with its own particles: a change of the copy does not change the first one. Gives
    /// the number of the new layer.
    pub fn add_layer(&mut self, layer: usize) -> Result<usize, String> {
        let model = self.model()?;
        let parts = self.parts(model, layer)?;
        let before = self.clone();
        let starts = self.starts();
        let texts = self.texts(&starts);
        let emitter_names: Vec<String> = (0..self.layer_count()).map(|l| self.emitter_name(l)).collect();
        let set_names: Vec<String> = (0..self.group_count()).map(|g| self.group_name(g)).collect();
        let emitter_name = Self::free_name(&emitter_names, &self.emitter_name(layer));
        let set_name = Self::free_name(&set_names, &self.set_name(layer));

        // The emitter has its number and the numbers of its emission in the middle of its offsets.
        let emitter = self.copy_object(parts.emitter, &starts, &texts, |place| place != EMITTER_NUMBER && !EMITTER_VALUES.contains(&place));
        // A set only names things outside of itself with its name, and with the names of the sets that its particles make.
        let (initializers, updaters) = self.group_rules(self.group_of(layer).unwrap_or(0));
        let children: Vec<usize> = initializers
            .into_iter()
            .chain(updaters)
            .filter(|&rule| rule >= parts.set && self.group_named(&self.text_at(rule + CHILD_SET)).is_some())
            .map(|rule| rule + CHILD_SET - parts.set)
            .collect();
        let set = self.copy_object(parts.set, &starts, &texts, |place| place == SET_NAME || children.contains(&place));
        let mesh = self.copy_object(parts.mesh, &starts, &texts, |place| [NAME, MESH_OWNER, MESH_NODE_NAME].contains(&place));
        let shape = self.copy_object(parts.shape, &starts, &texts, |place| place == NAME);
        // A material names things with its own name, and with the names of its shader and of its pictures.
        let inside: Vec<usize> = starts
            .range(parts.material + 1..)
            .take_while(|&&next| self.is_inside_a_material(next))
            .flat_map(|&next| [next + NAME - parts.material, next + REFERENCE_NAME - parts.material])
            .collect();
        let material = self.copy_object(parts.material, &starts, &texts, |place| place == NAME || inside.contains(&place));

        // The longer dictionaries come first: a dictionary marks the end of the object before it.
        let mut emitters = self.dictionary(EMITTERS);
        let materials_at = rel_at(&self.data, model + MATERIALS + 4).ok_or("The model has no material.")?;
        let mut materials = self.entries_at(materials_at);
        let emitter_dictionary = self.append(12 + 16 * (emitters.len() + 2));
        let material_dictionary = self.append(12 + 16 * (materials.len() + 2));

        let emitter_text = self.write_text(&emitter_name);
        let set_text = self.write_text(&set_name);
        let material_text = self.write_text(&format!("{set_name}Material"));
        self.put_offset(emitter + NAME, emitter_text);
        self.put_offset(emitter + SET_PATH, set_text);
        self.put_offset(set + SET_NAME, set_text);
        self.put_offset(material + NAME, material_text);
        let (shapes, meshes) = (self.list(model + SHAPES).len(), self.list(model + MESHES).len());
        self.put_u32(set + SET_SHAPE_INDEX, shapes as u32);
        self.put_u32(mesh + MESH_SHAPE, shapes as u32);
        self.put_u32(mesh + MESH_MATERIAL, materials.len() as u32);
        debug_assert_eq!(meshes, shapes);

        // In some files the emitters are not in the list of the model: the copy does as the first one.
        let child = self.list(model + CHILDREN).contains(&parts.emitter);
        for (field, object) in [(CHILDREN, emitter), (MESHES, mesh), (SHAPES, shape), (SETS, set)] {
            if field == CHILDREN && !child {
                continue;
            }
            let mut list = self.list(model + field);
            list.push(object);
            let base = self.append(4 * list.len());
            for (k, &entry) in list.iter().enumerate() {
                self.put_offset(base + 4 * k, entry);
            }
            self.put_u32(model + field, list.len() as u32);
            self.put_offset(model + field + 4, base);
        }
        materials.push((material_text, material));
        self.write_dictionary(material_dictionary, &materials);
        self.put_u32(model + MATERIALS, materials.len() as u32);
        self.put_offset(model + MATERIALS + 4, material_dictionary);
        emitters.push((emitter_text, emitter));
        self.write_dictionary(emitter_dictionary, &emitters);
        self.put_u32(DICTIONARIES + 8 * EMITTERS, emitters.len() as u32);
        self.put_offset(DICTIONARIES + 8 * EMITTERS + 4, emitter_dictionary);
        self.close_blocks();

        let mut rooms = before.form_rooms.clone();
        rooms.push(before.form_room(layer));
        *self = Effect::parse(&self.data)?;
        if self.layer_count() != before.layer_count() + 1 || self.group_count() != before.group_count() + 1 {
            *self = before;
            return Err("The copy of the layer did not work: nothing changed.".to_string());
        }
        self.form_rooms = rooms;
        Ok(self.layer_count() - 1)
    }

    /// The sets of particles that a set makes directly.
    fn direct_children(&self, group: usize) -> Vec<usize> {
        self.group_updaters(group).into_iter().filter_map(|rule| if let Updater::Child { group: child, .. } = rule.rule { child } else { None }).collect()
    }

    /// The names of the pictures that a material uses.
    fn picture_names(&self, material: usize, starts: &BTreeSet<usize>) -> Vec<String> {
        let end = starts.range(material + 1..).find(|&&at| &self.data[at + 4..at + 8] == MATERIAL_SIGNATURE || &self.data[at + 4..at + 8] == b"SOBJ" || &self.data[at + 4..at + 8] == SET_SIGNATURE);
        let end = end.copied().unwrap_or(self.data.len());
        starts
            .range(material + MIX_STEPS..end)
            .filter(|&&at| &self.data[at + 4..at + 8] == TEXTURE_SIGNATURE && at + REFERENCE_NAME + 4 <= self.data.len())
            .map(|&at| self.text_at(at + REFERENCE_NAME))
            .collect()
    }

    /// Takes a set of particles out of the model, with its mesh, its shape and its material. Gives the names of the pictures that the
    /// material used.
    fn delete_set(&mut self, model: usize, set: usize, starts: &BTreeSet<usize>) -> Vec<String> {
        let mut pictures = Vec::new();
        let shape_index = self.u32_at(set + SET_SHAPE_INDEX) as usize;
        let mut sets = self.list(model + SETS);
        sets.retain(|&other| other != set);
        let mut shapes = self.list(model + SHAPES);
        let mut meshes = self.list(model + MESHES);
        if let Some(mesh) = meshes.iter().copied().find(|&mesh| self.u32_at(mesh + MESH_SHAPE) as usize == shape_index) {
            meshes.retain(|&other| other != mesh);
            let material_index = self.u32_at(mesh + MESH_MATERIAL) as usize;
            let shared = meshes.iter().any(|&other| self.u32_at(other + MESH_MATERIAL) as usize == material_index);
            let materials = rel_at(&self.data, model + MATERIALS + 4).map_or_else(Vec::new, |at| self.entries_at(at));
            if let Some(&(_, material)) = materials.get(material_index).filter(|_| !shared) {
                pictures = self.picture_names(material, starts);
                self.drop_from_dictionary(model + MATERIALS, material);
                for &other in &meshes {
                    let index = self.u32_at(other + MESH_MATERIAL);
                    if index as usize > material_index {
                        self.put_u32(other + MESH_MATERIAL, index - 1);
                    }
                }
                self.data[material + 4..material + 8].fill(0);
            }
            self.data[mesh + 4..mesh + 8].fill(0);
        }
        if shape_index < shapes.len() && !sets.iter().any(|&other| self.u32_at(other + SET_SHAPE_INDEX) as usize == shape_index) {
            let shape = shapes.remove(shape_index);
            for &other in &sets {
                let index = self.u32_at(other + SET_SHAPE_INDEX);
                if index as usize > shape_index {
                    self.put_u32(other + SET_SHAPE_INDEX, index - 1);
                }
            }
            for &other in &meshes {
                let index = self.u32_at(other + MESH_SHAPE);
                if index as usize > shape_index {
                    self.put_u32(other + MESH_SHAPE, index - 1);
                }
            }
            self.data[shape + 4..shape + 8].fill(0);
        }
        self.shorten_list(model + SETS, &sets);
        self.shorten_list(model + SHAPES, &shapes);
        self.shorten_list(model + MESHES, &meshes);
        self.data[set + 4..set + 8].fill(0);
        pictures
    }

    /// Deletes a layer: its emitter, then the particles that nothing else makes, and the pictures that nothing else uses. An effect
    /// keeps at least one layer.
    pub fn delete_layer(&mut self, layer: usize) -> Result<(), String> {
        if self.layer_count() < 2 {
            return Err("An effect keeps at least one layer.".to_string());
        }
        let model = self.model()?;
        let emitter = *self.emitters.get(layer).ok_or("No such layer.")?;
        let before = self.clone();
        // The sets that go: the one of the layer, and the sets of its children, when nothing else makes them.
        let mut gone: BTreeSet<usize> = BTreeSet::new();
        let mut to_see: Vec<usize> = self.group_of(layer).into_iter().collect();
        while let Some(group) = to_see.pop() {
            let fed = (0..self.layer_count()).any(|other| other != layer && self.group_of(other) == Some(group))
                || (0..self.group_count()).any(|other| other != group && !gone.contains(&other) && self.direct_children(other).contains(&group));
            if !fed && gone.insert(group) {
                to_see.extend(self.direct_children(group));
            }
        }
        let sets: Vec<usize> = gone.iter().map(|&group| self.sets[group]).collect();
        let starts = self.starts();

        let mut children = self.list(model + CHILDREN);
        if children.contains(&emitter) {
            children.retain(|&child| child != emitter);
            self.shorten_list(model + CHILDREN, &children);
        }
        self.drop_from_dictionary(DICTIONARIES + 8 * EMITTERS, emitter);
        self.data[emitter + 4..emitter + 8].fill(0);
        let mut pictures = Vec::new();
        for set in sets {
            pictures.extend(self.delete_set(model, set, &starts));
        }
        // The pictures that no material that stays uses.
        let materials = rel_at(&self.data, model + MATERIALS + 4).map_or_else(Vec::new, |at| self.entries_at(at));
        let starts = self.starts();
        let used: Vec<String> = materials.iter().flat_map(|&(_, material)| self.picture_names(material, &starts)).collect();
        for (name, texture) in self.dictionary(TEXTURES) {
            let name: String = String::from_utf8_lossy(&self.data[name..].iter().take_while(|&&b| b != 0).copied().collect::<Vec<u8>>()).into_owned();
            if !pictures.contains(&name) || used.contains(&name) {
                continue;
            }
            if let Some(picture) = self.pictures.iter().find(|p| p.object == texture) {
                let (at, size) = (picture.at, picture.size);
                self.data[at..at + size].fill(0);
            }
            self.drop_from_dictionary(DICTIONARIES + 8 * TEXTURES, texture);
            self.data[texture + 4..texture + 8].fill(0);
        }

        let mut rooms = before.form_rooms.clone();
        if layer < rooms.len() {
            rooms.remove(layer);
        }
        *self = Effect::parse(&self.data)?;
        if self.layer_count() != before.layer_count() - 1 {
            *self = before;
            return Err("The layer could not be deleted: nothing changed.".to_string());
        }
        self.form_rooms = rooms;
        Ok(())
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use gen6_core::{Dump, Garc};

    /// What the page shows of a layer: all of it must go with a copy.
    fn look(effect: &Effect, layer: usize) -> String {
        let group = effect.group_of(layer);
        // The rules that make child particles hold the place of their shape, which a copy has elsewhere: only their numbers count.
        let rules = group.map(|g| {
            let updaters: Vec<String> = effect
                .group_updaters(g)
                .into_iter()
                .map(|rule| match rule.rule {
                    Updater::Child { group, shape, timing, count } => format!("{:?} child {:?} {:?} {timing:?} {count}", rule.target, group.map(|c| effect.group_name(c)), shape.map(|at| effect.shape_values(at))),
                    _ => format!("{rule:?}"),
                })
                .collect();
            format!("{updaters:?} {:?} {:?} {:?} {:?} {}", effect.group_initializers(g), effect.group_parameters(g), effect.color(g), effect.capacity(g), effect.group_inherits_speed(g))
        });
        format!(
            "{rules:?} {:?} {:?} {:?} {:?}",
            effect.emission(layer),
            effect.form_values(layer),
            group.map(|g| (effect.group_builder(g), effect.group_offset(g), effect.group_updaters(g).len(), effect.child_groups(g).len())),
            group.map(|g| effect.group_material(g).map(|m| (m.stages, m.buffer_color, m.state, m.matrix, m.wrap, m.picture.and_then(|p| effect.picture_rgba(p))))),
        )
    }

    /// The lists of the model agree with each other.
    fn check(effect: &Effect, id: usize) {
        let model = effect.model().unwrap();
        let (sets, shapes, meshes) = (effect.list(model + SETS), effect.list(model + SHAPES), effect.list(model + MESHES));
        let materials = rel_at(&effect.data, model + MATERIALS + 4).map_or_else(Vec::new, |at| effect.entries_at(at));
        let emitters: Vec<usize> = effect.dictionary(EMITTERS).iter().map(|e| e.1).collect();
        assert!(effect.list(model + CHILDREN).iter().all(|child| emitters.contains(child)), "file {id}: emitters");
        assert_eq!(emitters.len(), effect.layer_count(), "file {id}");
        assert_eq!(sets.len(), effect.group_count(), "file {id}: sets");
        for &set in &sets {
            assert!((effect.u32_at(set + SET_SHAPE_INDEX) as usize) < shapes.len(), "file {id}: shape of a set");
        }
        for &mesh in &meshes {
            assert!((effect.u32_at(mesh + MESH_SHAPE) as usize) < shapes.len() && (effect.u32_at(mesh + MESH_MATERIAL) as usize) < materials.len(), "file {id}: mesh");
        }
        assert_eq!(effect.u32_at(0x0C) as usize, effect.data.len(), "file {id}: size");
    }

    /// With the dump, over all the effects: the first layer is copied (the copy looks as the first one), then the first layer goes
    /// (the copy stays as it was, and the pictures that it uses stay).
    #[test]
    fn a_layer_is_added_and_deleted_in_the_effects_of_the_game() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        let garc = Garc::open(&dump.archive(crate::ARCHIVE)).unwrap();
        let (mut done, mut refused) = (0, Vec::new());
        for id in 0..garc.file_count() {
            let Some(bytes) = garc.first_file_decompressed(id) else { continue };
            let Ok(mut effect) = Effect::parse(&bytes) else { continue };
            if effect.layer_count() == 0 {
                continue;
            }
            let layers = effect.layer_count();
            let first = look(&effect, 0);
            let others: Vec<String> = (1..layers).map(|l| look(&effect, l)).collect();
            let new = match effect.add_layer(0) {
                Ok(new) => new,
                Err(message) => {
                    refused.push((id, message));
                    continue;
                }
            };
            check(&effect, id);
            assert_eq!(look(&effect, new), first, "file {id}: the copy");
            assert_eq!(look(&effect, 0), first, "file {id}: the first layer");
            assert_eq!((1..layers).map(|l| look(&effect, l)).collect::<Vec<_>>(), others, "file {id}: the other layers");
            assert_ne!(effect.emitter_name(new), effect.emitter_name(0), "file {id}");
            assert_ne!(effect.group_of(new), effect.group_of(0), "file {id}: its own particles");
            effect.delete_layer(0).unwrap_or_else(|message| panic!("file {id}: {message}"));
            check(&effect, id);
            assert_eq!(look(&effect, effect.layer_count() - 1), first, "file {id}: the copy after the deletion");
            assert_eq!((0..layers - 1).map(|l| look(&effect, l)).collect::<Vec<_>>(), others, "file {id}: the other layers after the deletion");
            done += 1;
        }
        println!("{done} effects, {} refused: {:?}", refused.len(), &refused[..refused.len().min(10)]);
        // X and Y have fewer effects.
        let least = if dump.game().is_x_y() { 1650 } else { 1900 };
        assert!(done > least && refused.len() < 60, "{done} done, {} refused", refused.len());
    }

    /// With the dump: the dictionaries of the effects are built again node for node from their names.
    #[test]
    fn the_dictionaries_of_the_effects_are_built_again() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        let garc = Garc::open(&dump.archive(crate::ARCHIVE)).unwrap();
        let mut checked = 0;
        for id in 0..garc.file_count() {
            let Some(bytes) = garc.first_file_decompressed(id) else { continue };
            let Ok(mut effect) = Effect::parse(&bytes) else { continue };
            if let Some(at) = rel_at(&effect.data, DICTIONARIES + 8 * EMITTERS + 4).filter(|_| effect.layer_count() > 0) {
                let entries = effect.entries_at(at);
                let size = effect.u32_at(at + 4) as usize;
                effect.write_dictionary(at, &entries);
                assert_eq!(&effect.data[at..at + size], &bytes[at..at + size], "file {id}");
                checked += 1;
            }
        }
        let least = if dump.game().is_x_y() { 1650 } else { 1900 };
        assert!(checked > least, "{checked}");
    }

    /// With the dump: a picture that only the deleted layer used goes out of the effect.
    #[test]
    fn the_pictures_of_a_deleted_layer_go_with_it() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        let garc = Garc::open(&dump.archive(crate::ARCHIVE)).unwrap();
        let mut seen = 0;
        for id in 0..garc.file_count() {
            let Some(bytes) = garc.first_file_decompressed(id) else { continue };
            let Ok(mut effect) = Effect::parse(&bytes) else { continue };
            if effect.layer_count() != 2 || effect.pictures().len() != 2 {
                continue;
            }
            let of = |effect: &Effect, layer: usize| effect.group_of(layer).and_then(|g| effect.group_material(g)).and_then(|m| m.picture).map(|p| effect.pictures()[p].name.clone());
            let (Some(first), Some(second)) = (of(&effect, 0), of(&effect, 1)) else { continue };
            let plain = (0..effect.group_count()).all(|g| effect.child_groups(g).is_empty()) && effect.group_count() == 2;
            if first == second || !plain {
                continue;
            }
            effect.delete_layer(0).unwrap();
            assert_eq!(effect.pictures().iter().map(|p| p.name.clone()).collect::<Vec<_>>(), [second], "file {id}");
            seen += 1;
        }
        assert!(seen > 10, "{seen}");
    }
}
