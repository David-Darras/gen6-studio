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

//! The Egg of the hatching sequence with the look of another model.
//!
//! The sequence of the hatching shows its own model of the Egg (file 1053 of the archive 152): a skeleton, the Egg and a layer of spots over
//! it. This module writes a file of the same kind where the Egg is the model of a species: it keeps the skeleton and the layer (collapsed
//! to a point, so that it never shows), and its materials, so that the animations of the sequence still find what they move.

use gen6_core::model::{parse_model, parse_textures};
use gen6_core::Garc;
use gen6_modelport::gltf::{self, Source};
use gen6_modelport::skeleton::Joint;
use std::collections::HashMap;

/// The file of the Egg in the archive 152. In X and Y, the file of this archive has another number.
pub fn egg_file() -> usize {
    if gen6_core::game::Game::current().is_x_y() {
        396
    } else {
        1053
    }
}
/// The bone that moves the Egg.
const EGG_BONE: &str = "egg";
/// The material of the layer of spots and the material of the Egg.
const SPOTS_MATERIAL: &str = "egg_eggcrack01_Comb1";
const EGG_MATERIAL: &str = "egg1";
/// The height of the Egg of the game, in the units of the game.
const EGG_HEIGHT: f32 = 37.7;
/// The folder of the files on the SD card.
pub const FOLDER: &str = "species/hatch";

/// The path of the file for the design of a species and a form.
pub fn path(design_species: u16, design_form: u8) -> String {
    format!("{FOLDER}/{design_species}_{design_form}.bin")
}

/// The file of the Egg of the sequence in the archive 152, not compressed. X and Y store it that way, Omega Ruby and Alpha
/// Sapphire compress it.
pub fn original(archive_152: &Garc) -> Result<Vec<u8>, String> {
    let raw = archive_152.file(egg_file(), 0).ok_or("The archive 152 has no Egg of the hatching sequence.")?;
    if gen6_core::lz::is_compressed(raw) {
        gen6_core::lz::decompress(raw)
    } else {
        Ok(raw.to_vec())
    }
}

/// The file of the hatching Egg (stored like the file of the game) that has the model of a .glb file in place of the Egg.
pub fn build(design_glb: &[u8], original: &[u8]) -> Result<Vec<u8>, String> {
    let made = build_raw(design_glb, original)?;
    if gen6_core::game::Game::current().is_x_y() {
        Ok(made)
    } else {
        Ok(gen6_core::lz::compress_lz11(&made))
    }
}

/// The same, not compressed.
fn build_raw(design_glb: &[u8], original: &[u8]) -> Result<Vec<u8>, String> {
    let model = parse_model(original)?;
    let textures: HashMap<String, _> = parse_textures(original)?.into_iter().map(|t| (t.name.clone(), t)).collect();
    let egg = gltf::read_bytes(&crate::model_export::glb(&model, &textures, &[])?, None)?;
    let design = gltf::read_bytes(design_glb, None)?;
    let source = replace_egg(&egg, &design)?;
    let joints: Vec<Joint> = model
        .bones
        .iter()
        .map(|b| Joint { name: b.name.clone(), parent: b.parent.and_then(|p| model.bones.get(p)).map(|p| p.name.clone()).unwrap_or_default(), scale: b.scale, rot: b.rotation.map(f64::from), trans: b.translation })
        .collect();
    let made = gen6_modelport::trainer::trainer_model_within(&source, original, &joints, 1.0, original.len(), true)?;
    Ok(gen6_core::model::normalize_for_engine(&made)?.unwrap_or(made))
}

/// The source of the new model: the skeleton and the layer of the sequence, and the meshes of the design in place of the Egg.
fn replace_egg(egg: &Source, design: &Source) -> Result<Source, String> {
    let joint_place = egg.joints.iter().position(|&node| egg.nodes[node].name == EGG_BONE).ok_or("The Egg of the sequence has no bone for the Egg.")?;
    let spots_material = egg.materials.iter().position(|m| m.name == SPOTS_MATERIAL).ok_or("The Egg of the sequence has no layer of spots.")?;
    let spots: Vec<usize> = egg.primitives.iter().enumerate().filter(|(_, p)| p.material == spots_material).map(|(i, _)| i).collect();
    if spots.is_empty() {
        return Err("The Egg of the sequence has no layer of spots.".to_string());
    }
    let mut source = egg.clone();
    let mut primitives = Vec::new();
    let mut materials = Vec::new();
    let mut images = Vec::new();
    // The layer of spots stays, with its material and its picture, but it is collapsed to a point inside the Egg.
    let mut spots_material_copy = egg.materials[spots_material].clone();
    spots_material_copy.image = spots_material_copy.image.and_then(|i| egg.images.get(i)).map(|image| {
        images.push(image.clone());
        images.len() - 1
    });
    materials.push(spots_material_copy);
    let centre_y = EGG_HEIGHT / 2.0;
    for &index in &spots {
        let mut primitive = egg.primitives[index].clone();
        for p in &mut primitive.positions {
            *p = [p[0] * 0.0005, centre_y + (p[1] - centre_y) * 0.0005, p[2] * 0.0005];
        }
        primitive.material = 0;
        primitives.push(primitive);
    }
    // The meshes of the design: the height of the Egg, the base on the ground, all the vertices on the bone of the Egg.
    let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
    for primitive in &design.primitives {
        for p in &primitive.positions {
            for axis in 0..3 {
                low[axis] = low[axis].min(p[axis]);
                high[axis] = high[axis].max(p[axis]);
            }
        }
    }
    let height = high[1] - low[1];
    if !(height > 0.0) {
        return Err("The model of the design has no height.".to_string());
    }
    let scale = EGG_HEIGHT / height;
    // The materials that the design uses, in order; the first one takes the name of the material of the Egg: it takes the pictures of the
    // units that the sequence gives to this material.
    let mut remap: HashMap<usize, usize> = HashMap::new();
    for (number, material) in design.materials.iter().enumerate() {
        if !design.primitives.iter().any(|p| p.material == number) {
            continue;
        }
        let mut material = material.clone();
        material.image = material.image.and_then(|i| design.images.get(i)).map(|image| {
            images.push(image.clone());
            images.len() - 1
        });
        material.name = if remap.is_empty() { EGG_MATERIAL.to_string() } else { format!("design_{}", remap.len()) };
        remap.insert(number, materials.len());
        materials.push(material);
    }
    for primitive in &design.primitives {
        let mut primitive = primitive.clone();
        for p in &mut primitive.positions {
            *p = [(p[0] - (low[0] + high[0]) / 2.0) * scale, (p[1] - low[1]) * scale, (p[2] - (low[2] + high[2]) / 2.0) * scale];
        }
        primitive.joints = vec![[joint_place as u16, 0, 0, 0]; primitive.positions.len()];
        primitive.weights = vec![[1.0, 0.0, 0.0, 0.0]; primitive.positions.len()];
        primitive.material = *remap.get(&primitive.material).ok_or("A mesh of the design has no material.")?;
        primitives.push(primitive);
    }
    source.primitives = primitives;
    source.materials = materials;
    source.images = images;
    source.meshes = vec![(egg.meshes.first().map(|m| m.0.clone()).unwrap_or_else(|| gltf::GAME_UNITS_NODE.to_string()), (0..source.primitives.len()).collect())];
    source.animations.clear();
    Ok(source)
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn the_egg_of_a_species_replaces_the_egg_of_the_sequence() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = gen6_core::Dump::open(&root).unwrap();
        let archive_152 = Garc::open(&dump.archive(152)).unwrap();
        let archive_8 = Garc::open(&dump.archive(8)).unwrap();
        let original = original(&archive_152).unwrap();
        // Bulbasaur.
        let glb = crate::model_tab::glb_of_game_model(&archive_8, 1).unwrap();
        let file = build(&glb, &original).unwrap();
        assert_eq!(gen6_core::lz::is_compressed(&file), !gen6_core::game::Game::current().is_x_y(), "stored like the file of the game");
        let made = if gen6_core::lz::is_compressed(&file) { gen6_core::lz::decompress(&file).unwrap() } else { file.clone() };
        let old = parse_model(&original).unwrap();
        let new = parse_model(&made).unwrap();
        assert_eq!(old.bones.iter().map(|b| b.name.clone()).collect::<Vec<_>>(), new.bones.iter().map(|b| b.name.clone()).collect::<Vec<_>>());
        let materials: Vec<String> = new.materials.iter().map(|m| m.name.clone()).collect();
        assert!(materials.contains(&EGG_MATERIAL.to_string()) && materials.contains(&SPOTS_MATERIAL.to_string()), "{materials:?}");
        let pictures: Vec<String> = parse_textures(&made).unwrap().into_iter().map(|t| t.name).collect();
        assert!(pictures.contains(&"pm0000_00_egg".to_string()), "{pictures:?}");
        assert!(file.len() < original.len() * 2, "{} bytes", file.len());
    }

    #[test]
    fn the_path_has_the_design() {
        assert_eq!(path(1, 0), "species/hatch/1_0.bin");
    }
}
