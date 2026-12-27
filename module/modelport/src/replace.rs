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

//! A model of the game that a glTF file changes, without a loss for what the file does not change.
//!
//! The models of the cutscenes have materials that a glTF file cannot hold: some pictures over each other, masks, lookup tables. So the import
//! compares the file with the export of the same model. A mesh, a picture or a material that is the same stays as the game has it, and only
//! the other ones are written again.

use crate::convert;
use crate::files::metres_per_unit;
use crate::geometry::Face;
use crate::gltf::{Primitive, Source};
use crate::model::{self, MaterialSpec, MeshSpec, ModelSpec};
use crate::older;
use crate::skeleton::Joint;
use crate::template::Template;
use crate::texture::Texture;
use gen6_core::model::{parse_model, parse_textures, place_in_picture, Model};
use std::collections::HashMap;

/// The most difference between two pictures that are the same: a program that writes a picture again can change it a little.
const PICTURE_NOISE: f64 = 2.0;

/// What a group of triangles looks like, whatever the order of its vertices: the number of triangles, then sums of the places, of the places
/// in the picture and of the weights.
#[derive(Clone, Debug, Default)]
struct Shape {
    triangles: usize,
    sums: [f64; 14],
}

impl Shape {
    /// `bone` gives the place of a joint of the file in the bones of the model.
    fn add(&mut self, part: &Primitive, bone: &HashMap<usize, usize>) {
        self.triangles += part.indices.len() / 3;
        for corner in part.indices.chunks_exact(3) {
            // The middle of the triangle ties its corners together.
            let middle: [f64; 3] = std::array::from_fn(|k| corner.iter().map(|&i| f64::from(part.positions[i as usize][k])).sum::<f64>() / 3.0);
            for &i in corner {
                let (p, uv) = (part.positions[i as usize].map(f64::from), part.uvs[i as usize].map(f64::from));
                let (joints, weights) = (part.joints[i as usize], part.weights[i as usize]);
                let total = weights.iter().map(|&w| f64::from(w)).sum::<f64>().max(1e-9);
                let held: f64 = (0..4).map(|k| f64::from(weights[k]) / total * (1.0 + bone.get(&usize::from(joints[k])).copied().unwrap_or(0) as f64)).sum();
                let values = [p[0], p[1], p[2], p[0] * p[0], p[1] * p[1], p[2] * p[2], uv[0], uv[1], uv[0] * uv[0], uv[1] * uv[1], held, held * (p[0] + p[1] + p[2]), (uv[0] - uv[1]) * (p[0] + p[1] - p[2]), middle[0] * middle[1] + middle[2] * p[0]];
                for (sum, value) in self.sums.iter_mut().zip(values) {
                    *sum += value;
                }
            }
        }
    }

    fn is_same(&self, other: &Shape) -> bool {
        self.triangles == other.triangles && self.sums.iter().zip(&other.sums).all(|(a, b)| (a - b).abs() <= 1e-3 * a.abs().max(b.abs()).max(self.triangles as f64 * 0.1))
    }
}

/// The groups of triangles of a file, by the name of the mesh and the name of the material.
fn shapes(source: &Source, joints: &[Joint]) -> HashMap<(String, String), Shape> {
    let bone: HashMap<usize, usize> = source.joints.iter().enumerate().filter_map(|(k, &node)| Some((k, joints.iter().position(|j| j.name.eq_ignore_ascii_case(&source.nodes[node].name))?))).collect();
    let mut found: HashMap<(String, String), Shape> = HashMap::new();
    for (name, places) in &source.meshes {
        for &place in places {
            let part = &source.primitives[place];
            found.entry((name.clone(), material_name(source, part.material))).or_default().add(part, &bone);
        }
    }
    found
}

fn material_name(source: &Source, place: usize) -> String {
    source.materials.get(place).map_or_else(String::new, |m| m.name.clone())
}

/// The picture of a material of a file.
fn picture<'a>(source: &'a Source, name: &str) -> Option<&'a crate::gltf::Image> {
    source.images.get(source.materials.iter().find(|m| m.name == name)?.image?)
}

/// True when two pictures of the same size have the same colors. A pixel that does not show has no color.
fn same_pixels(a: &[u8], b: &[u8]) -> bool {
    let differences = a.chunks_exact(4).zip(b.chunks_exact(4)).map(|(p, q)| {
        let shown = f64::from(p[3].max(q[3])) / 255.0;
        (0..3).map(|k| (f64::from(p[k]) - f64::from(q[k])).abs() * shown).sum::<f64>() + (f64::from(p[3]) - f64::from(q[3])).abs()
    });
    a.len() == b.len() && differences.sum::<f64>() <= PICTURE_NOISE * a.len().max(1) as f64
}

/// What the file does to a material of the model.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Change {
    None,
    /// Another picture in place of the main one, which the export gives as it is.
    Picture,
    /// Another picture in place of what the export makes from several pictures: the material shows this one only.
    Look,
}

fn change_of(name: &str, source: &Source, exported: &Source, model: &Model, pictures: &[gen6_core::model::Texture]) -> Change {
    let (Some(new), Some(old)) = (picture(source, name), picture(exported, name)) else { return Change::None };
    if (new.width, new.height) == (old.width, old.height) && same_pixels(&new.rgba, &old.rgba) {
        return Change::None;
    }
    let main = model.materials.iter().find(|m| m.name == name).and_then(|m| pictures.iter().find(|p| p.name == m.texture));
    let flipped = |rgba: &[u8], width: usize| rgba.chunks(width * 4).rev().flatten().copied().collect::<Vec<u8>>();
    let as_it_is = main.is_some_and(|main| (main.width, main.height) == (old.width, old.height) && (same_pixels(&main.rgba, &old.rgba) || same_pixels(&flipped(&main.rgba, main.width), &old.rgba)));
    if as_it_is { Change::Picture } else { Change::Look }
}

/// The places in the picture of the vertices of a file, as the material of the game wants them: the export gives them moved and scaled by the
/// material. `known` has the places of the model and the ones of its export.
fn without_transform(uvs: &mut [[f32; 2]], known: &[([f32; 2], [f32; 2])]) {
    // The export is a flat map: a corner, then the two directions, from three vertices that are far apart.
    let Some(&(a, x)) = known.first() else { return };
    let far = |from: &dyn Fn(&([f32; 2], [f32; 2])) -> f32| known.iter().max_by(|p, q| from(p).total_cmp(&from(q))).copied();
    let Some((b, y)) = far(&|(p, _)| (p[0] - a[0]).hypot(p[1] - a[1])) else { return };
    let Some((c, z)) = far(&|(p, _)| ((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])).abs()) else { return };
    let (u, v) = ([y[0] - x[0], y[1] - x[1]], [z[0] - x[0], z[1] - x[1]]);
    let det = u[0] * v[1] - u[1] * v[0];
    if det.abs() < 1e-9 {
        return;
    }
    for uv in uvs {
        let d = [uv[0] - x[0], uv[1] - x[1]];
        let (s, t) = ((d[0] * v[1] - d[1] * v[0]) / det, (u[0] * d[1] - u[1] * d[0]) / det);
        let own = std::array::from_fn(|k| a[k] + s * (b[k] - a[k]) + t * (c[k] - a[k]));
        *uv = place_in_picture([1.0, 1.0], 0.0, [0.0, 0.0], own);
    }
}

/// What a draw of the game keeps: its shader switches, and the way its vertices follow the bones (in the space of one bone, or mixed).
#[derive(Clone, Copy, Debug)]
struct Marks {
    switches: Option<u32>,
    follow: u16,
    flags: u16,
}

/// A draw to write, with its marks when it comes from the model.
struct Draw {
    /// The place of its node in the list of the nodes.
    node: usize,
    face: Face,
    marks: Option<Marks>,
}

/// The model file `original` with what `source` changes. `exported` is the glTF file that the export gives for `original`.
pub fn replaced(original: &[u8], source: &Source, exported: &Source) -> Result<Vec<u8>, String> {
    let file = Template::open(original)?;
    let parsed = parse_model(original)?;
    let pictures = parse_textures(original)?;
    let at = file.c32(file.c32(0));
    let model_name = file.string(file.c32(at + 33 * 4));
    let joints: Vec<Joint> = parsed
        .bones
        .iter()
        .map(|b| Joint { name: b.name.clone(), parent: b.parent.map_or_else(String::new, |p| parsed.bones[p].name.clone()), scale: b.scale, rot: b.rotation.map(f64::from), trans: b.translation })
        .collect();

    // The export gives another name to a material that it shows in two ways: the two are one material of the game.
    let drawn: Vec<usize> = (0..parsed.meshes.len()).filter(|&i| !parsed.meshes[i].triangles.is_empty() && !parsed.meshes[i].vertices.is_empty()).collect();
    let mut real: HashMap<String, String> = HashMap::new();
    for (part, &mesh) in exported.primitives.iter().zip(&drawn) {
        real.insert(material_name(exported, part.material), parsed.materials.get(parsed.meshes[mesh].material).map_or_else(String::new, |m| m.name.clone()));
    }
    let with_real_names = |source: &Source| {
        let mut source = source.clone();
        for material in &mut source.materials {
            if let Some(name) = real.get(&material.name) {
                material.name.clone_from(name);
            }
        }
        source
    };
    let (mut source, exported) = (with_real_names(source), &with_real_names(exported));

    // What the file changes.
    let (new_shapes, old_shapes) = (shapes(&source, &joints), shapes(exported, &joints));
    let is_kept = |key: &(String, String)| matches!((new_shapes.get(key), old_shapes.get(key)), (Some(new), Some(old)) if new.is_same(old));
    let count = file.c32(at + 0x38);
    let names = older::dictionary(&file, file.c32(at + 0x3C), count);
    let changes: Vec<Change> = names.iter().map(|name| change_of(name, &source, exported, &parsed, &pictures)).collect();

    // The file, with the places in the pictures that the materials of the game want.
    let mut known: HashMap<String, Vec<([f32; 2], [f32; 2])>> = HashMap::new();
    for (part, &mesh) in exported.primitives.iter().zip(&drawn) {
        let pairs = parsed.meshes[mesh].vertices.iter().map(|v| v.uv).zip(part.uvs.iter().copied());
        known.entry(material_name(exported, part.material)).or_default().extend(pairs);
    }
    for part in &mut source.primitives {
        let name = source.materials.get(part.material).map_or("", |m| m.name.as_str());
        if names.iter().position(|n| n == name).is_some_and(|k| changes[k] != Change::Look) {
            without_transform(&mut part.uvs, known.get(name).map_or(&[], Vec::as_slice));
        }
    }
    let scale = metres_per_unit(&source);
    let prepared = convert::prepare_with(&source, &model_name, scale, true, true, Some(&joints), true)?;

    // The materials: the ones of the game first, in their order.
    let mut textures = older::read_textures(original)?;
    let mut texture_names: HashMap<String, String> = textures.iter().map(|t| (format!("{}.tga", t.name), t.name.clone())).collect();
    let made_picture = |spec: &MaterialSpec| -> Option<Texture> { prepared.texture_names.get(spec.slots[0].as_ref()?).and_then(|name| prepared.textures.iter().find(|t| t.name == *name)).cloned() };
    let add = |mut picture: Texture, textures: &mut Vec<Texture>, texture_names: &mut HashMap<String, String>| -> String {
        while textures.iter().any(|t| t.name == picture.name && t.pixels != picture.pixels) {
            picture.name.push('_');
        }
        let key = format!("{}.tga", picture.name);
        texture_names.insert(key.clone(), picture.name.clone());
        if !textures.iter().any(|t| t.name == picture.name) {
            textures.push(picture);
        }
        key
    };
    let mut materials: Vec<MaterialSpec> = Vec::new();
    for (index, name) in names.iter().enumerate() {
        let own = older::material(&file, at, index, name)?.0;
        let new = prepared.spec.materials.iter().find(|m| m.name == *name);
        materials.push(match (changes[index], new) {
            (Change::Look, Some(new)) => {
                let mut spec = new.clone();
                if let Some(picture) = made_picture(new) {
                    spec.slots[0] = Some(add(picture, &mut textures, &mut texture_names));
                }
                spec
            }
            (change, new) => {
                if let (Change::Picture, Some(mut picture)) = (change, new.and_then(&made_picture)) {
                    // The picture takes the place of the old one for all the materials that show it.
                    if let Some(old) = parsed.materials.iter().find(|m| m.name == *name).and_then(|m| textures.iter_mut().find(|t| t.name == m.texture)) {
                        picture.name.clone_from(&old.name);
                        *old = picture;
                    }
                }
                // A picture of another file keeps its name.
                for slot in own.slots.iter().flatten() {
                    texture_names.entry(slot.clone()).or_insert_with(|| slot.trim_end_matches(".tga").to_string());
                }
                // The places and the pictures of the material stay in the values that the writer copies.
                MaterialSpec { uv: [None, None, None], own: true, ..own }
            }
        });
    }
    let is_used = |name: &str| prepared.spec.meshes.iter().flat_map(|mesh| &mesh.faces).any(|face| face.material == name);
    for new in prepared.spec.materials.iter().filter(|m| !names.contains(&m.name) && is_used(&m.name)) {
        let mut spec = new.clone();
        if let Some(picture) = made_picture(new) {
            spec.slots[0] = Some(add(picture, &mut textures, &mut texture_names));
        }
        materials.push(spec);
    }

    // The draws: the ones of the game that the file does not change, then the new ones.
    // Some models have no names for their nodes: the loop below gives them one.
    let node_names = file.c32(at + 35 * 4);
    let mut nodes = if node_names == 0 { Vec::new() } else { older::dictionary(&file, node_names, file.c32(at + 32 * 4)) };
    let mut draws: Vec<Draw> = Vec::new();
    let mesh_list = file.c32(at + 16 * 4);
    let keys: HashMap<usize, (String, String)> = exported.meshes.iter().flat_map(|(name, places)| places.iter().map(move |&place| (place, name))).filter_map(|(place, name)| Some((*drawn.get(place)?, (name.clone(), material_name(exported, exported.primitives[place].material))))).collect();
    let mut nodes_of: HashMap<usize, usize> = HashMap::new();
    let mut layers_known = vec![false; materials.len()];
    let mut all_kept = new_shapes.len() == old_shapes.len();
    for mesh in 0..file.c32(at + 17 * 4) {
        let entry = mesh_list + 56 * mesh;
        let (material, node, order) = (file.c32(entry) & 0xFFFF, file.c32(entry + 4) & 0xFFFF, (file.c32(entry + 4) >> 16) as u32);
        let spec = materials.get_mut(material).ok_or("A mesh uses a material that is not in the file.")?;
        if !layers_known[material] {
            (spec.layout.priority, spec.layout.layer) = (order & 0xFF, (order >> 8) & 3);
            layers_known[material] = true;
        }
        // A mesh that the export leaves out has no triangle: it stays.
        while nodes.len() <= node {
            nodes.push(format!("{model_name}_{}", nodes.len()));
        }
        nodes_of.insert(mesh, node);
        let kept = changes[material] != Change::Look && keys.get(&mesh).is_none_or(&is_kept);
        if !kept {
            all_kept = false;
            continue;
        }
        let name = spec.name.clone();
        let sub = file.c32(entry + 16);
        for (i, face) in older::faces(&file, entry, &name)?.into_iter().enumerate() {
            let registers = gen6_core::pica::registers(&file.cmd(file.c32(sub + 52 * i + 44), file.c32(sub + 52 * i + 48)));
            let marks = Marks { switches: registers.get(&0x2B0).map(|v| v.0), follow: file.c32(sub + 52 * i) as u16, flags: (file.c32(entry) >> 16) as u16 };
            draws.push(Draw { node, face, marks: Some(marks) });
        }
    }
    let spec_joints = joints.len();
    let looks: Vec<&String> = names.iter().zip(&changes).filter(|(_, change)| **change == Change::Look).map(|(name, _)| name).collect();
    for mesh in &prepared.spec.meshes {
        for face in &mesh.faces {
            // A material that the file adds to a mesh of the game has the name that the file gives.
            let key = (mesh.name.clone(), face.material.clone());
            if !is_kept(&key) || looks.contains(&&face.material) {
                // The node of the mesh that it replaces, or the one of the same name, or a new one.
                let old = keys.iter().find(|(_, known)| **known == key).or_else(|| keys.iter().find(|(_, known)| known.0 == key.0)).and_then(|(mesh, _)| nodes_of.get(mesh).copied());
                let node = old.or_else(|| nodes.iter().position(|name| *name == mesh.name)).unwrap_or_else(|| {
                    nodes.push(mesh.name.clone());
                    nodes.len() - 1
                });
                if spec_joints == 0 {
                    return Err("This model has no bones: its pictures can change, but not its meshes.".into());
                }
                draws.push(Draw { node, face: face.clone(), marks: None });
            }
        }
    }
    if draws.is_empty() {
        return Err("The file has no mesh for this model.".into());
    }

    // The meshes, with the box around their vertices: the one of the file, which has the same places as the game.
    let mut meshes: Vec<MeshSpec> = nodes.iter().map(|name| MeshSpec { name: name.clone(), aabb: Default::default(), faces: Vec::new() }).collect();
    let mut marks: Vec<(u32, Option<Marks>)> = Vec::new();
    for (node, mesh) in meshes.iter_mut().enumerate() {
        if let Some(new) = prepared.spec.meshes.iter().find(|new| new.name == mesh.name) {
            mesh.aabb = new.aabb;
        }
        for draw in draws.iter().filter(|draw| draw.node == node) {
            let layer = materials.iter().find(|m| m.name == draw.face.material).map_or(0, |m| m.layout.layer & 3);
            marks.push((layer, draw.marks));
            mesh.faces.push(draw.face.clone());
        }
    }
    // The writer puts the draws in the order of their layers.
    marks.sort_by_key(|&(layer, _)| layer);

    if !textures.iter().any(|t| t.name == "DummyTex") {
        textures.extend(prepared.textures.iter().find(|t| t.name == "DummyTex").cloned());
    }
    let spec = ModelSpec { aabb: prepared.spec.aabb, joints, materials, meshes, tables: Vec::new() };
    let made = model::write_model_file_with(&spec, std::slice::from_ref(&file), &model_name, &texture_names, &textures, Some(&file))?;
    let made = put_marks(made, &file, at, &marks)?;
    let made = older::set_identifiers(made)?;
    if !all_kept {
        return Ok(made);
    }
    // The sizes and the middles that the game wrote. The header keeps its two numbers.
    let header = made[0x30..0x38].to_vec();
    let mut made = older::put_sizes(made, &file)?;
    made[0x30..0x38].copy_from_slice(&header);
    Ok(made)
}

/// Puts back the marks of the model and of the draws of the game, and the parts that the game hides at rest.
fn put_marks(made: Vec<u8>, original: &Template, model: usize, marks: &[(u32, Option<Marks>)]) -> Result<Vec<u8>, String> {
    let file = Template::open(&made)?;
    let at = file.c32(file.c32(0));
    let mut out = made.clone();
    // The first byte of a model says if it has a skeleton.
    out[file.c + at] = original.c32(model) as u8;
    for (index, (_, marks)) in marks.iter().enumerate() {
        let Some(marks) = marks else { continue };
        let mesh = file.c32(at + 16 * 4) + 56 * index;
        let sub = file.c32(mesh + 16);
        out[file.c + sub..file.c + sub + 2].copy_from_slice(&marks.follow.to_le_bytes());
        out[file.c + mesh + 2..file.c + mesh + 4].copy_from_slice(&marks.flags.to_le_bytes());
        let (start, length) = (file.c32(sub + 44), file.c32(sub + 48));
        if let (Some(value), Some(&(_, word))) = (marks.switches, gen6_core::pica::registers(&file.cmd(start, length)).get(&0x2B0)) {
            let place = file.cm + start + 4 * word;
            out[place..place + 4].copy_from_slice(&value.to_le_bytes());
        }
    }
    let (shown, old_shown) = (file.c + file.c32(at + 31 * 4), original.c32(model + 31 * 4));
    for node in 0..original.c32(model + 32 * 4) {
        if original.c32(old_shown + 4 * (node / 32)) >> (node % 32) & 1 == 0 {
            out[shown + node / 8] &= !(1 << (node % 8));
        }
    }
    Ok(out)
}
