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

//! The model of Mega Gengar for the screens that are not a battle (X and Y).
//!
//! The vertex program of Mega Gengar makes the parts near the ground glow: the lower a point is in the scene, the more pink it gets. A
//! battle has its ground at the height 0. The other screens (the PC, the summary) put the models lower, so the whole body turns pink.
//! These functions make a second model for these screens: the glow is painted in the pictures, with the heights of the model on the
//! ground, and the program does not add it any more. The files keep their size, and the model of the battles stays as it is.

use crate::repair::program_numbers;
use crate::template::Template;
use gen6_core::model::{decode_texture, encode_texture, parse_model, texture_places, Material, Model};

/// The end of the name of the vertex program of Mega Gengar.
const PROGRAM: &str = "@MegaGangar";
/// The vector of the vertex program with the height where the glow ends (y) and the height of the ground (z).
const HEIGHTS: usize = 24;
/// A ground that is far below every screen: no point is near it, so nothing glows.
const FAR_GROUND: f32 = -200_000.0;
/// The mean of the picture that moves the glow, and the constant that the third color step adds to it.
const MEAN_MASK: f32 = 0.5;
const GLOW_START: f32 = 78.0 / 255.0;
/// The colors of the glow at the ground, at its upper end, and the one that is added to both.
const LOW: [f32; 3] = [244.0, 32.0, 39.0];
const HIGH: [f32; 3] = [159.0, 7.0, 126.0];
const ADDED: [f32; 3] = [70.0, 0.0, 4.0];
/// How many points the glow goes over the edge of the parts of a picture: the game mixes the points beside an edge.
const EDGE: usize = 3;

/// The materials with the program of Mega Gengar: the name, the height where the glow ends, and the places of the two heights in the file.
fn glowing(file: &Template) -> Vec<(String, f32, [usize; 2])> {
    let model = file.c32(file.c32(0));
    let (stride, _, name_at) = file.material_places();
    let list = file.c32(model + 0x34);
    let mut out = Vec::new();
    for at in (0..file.c32(model + 0x38)).map(|index| list + stride * index) {
        let content = file.c32(at);
        let place = content + crate::model::PROGRAM_NAME;
        if file.relocs.get(&place) != Some(&1) || !file.string(file.c32(place)).ends_with(PROGRAM) {
            continue;
        }
        let start = file.c32(content + 0xC8);
        let numbers = program_numbers(&file.cmd(start, file.c32(content + 0xCC)));
        let find = |number: usize| numbers.iter().find(|n| n.0 == HEIGHTS && n.1 == number).map(|n| (n.2, file.cm + start + 4 * n.3));
        if let (Some((end, end_place)), Some((_, ground_place))) = (find(1), find(2)) {
            if end > 0.0 {
                out.push((file.string(file.c32(at + name_at)), end, [end_place, ground_place]));
            }
        }
    }
    out
}

/// A place of a picture from 0 to 1, as the material repeats or mirrors it.
fn wrapped(value: f32, wrap: u8) -> f32 {
    match wrap {
        0 | 1 => value.clamp(0.0, 1.0),
        3 if value.floor() as i32 % 2 != 0 => 1.0 - value.rem_euclid(1.0),
        _ => value.rem_euclid(1.0),
    }
}

/// How much each point of a picture glows (0 where no part of the model has it): the color to add.
fn glow_of(model: &Model, materials: &[(&Material, f32)], width: usize, height: usize) -> Vec<Option<[f32; 3]>> {
    let mut sums = vec![([0.0f32; 3], 0.0f32); width * height];
    for mesh in &model.meshes {
        let Some(material) = model.materials.get(mesh.material) else { continue };
        let Some(&(_, end)) = materials.iter().find(|m| m.0.name == material.name) else { continue };
        for triangle in &mesh.triangles {
            let corners = triangle.map(|k| {
                let vertex = &mesh.vertices[k as usize];
                let place = |axis: usize| vertex.uv[axis] * material.texture_scale[axis] + material.texture_translation[axis];
                [place(0) * width as f32, place(1) * height as f32, vertex.position[1]]
            });
            let [a, b, c] = corners;
            let area = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
            if area.abs() < 1e-6 {
                continue;
            }
            let range = |axis: usize| {
                let (low, high) = corners.iter().fold((f32::MAX, f32::MIN), |r, p| (r.0.min(p[axis]), r.1.max(p[axis])));
                (low - 0.5).ceil() as i32..=(high - 0.5).floor() as i32
            };
            for y in range(1) {
                for x in range(0) {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let v = ((px - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (py - a[1])) / area;
                    let w = ((b[0] - a[0]) * (py - a[1]) - (px - a[0]) * (b[1] - a[1])) / area;
                    if v < 0.0 || w < 0.0 || v + w > 1.0 {
                        continue;
                    }
                    let up = ((a[2] + v * (b[2] - a[2]) + w * (c[2] - a[2])) / end).clamp(0.0, 1.0);
                    let strength = (MEAN_MASK + GLOW_START) * (1.0 - up);
                    let column = (wrapped(px / width as f32, material.texture_wrap[0]) * width as f32) as usize;
                    let row = (wrapped(py / height as f32, material.texture_wrap[1]) * height as f32) as usize;
                    let (color, count) = &mut sums[row.min(height - 1) * width + column.min(width - 1)];
                    for channel in 0..3 {
                        color[channel] += strength * (LOW[channel] + up * (HIGH[channel] - LOW[channel]) + ADDED[channel]);
                    }
                    *count += 1.0;
                }
            }
        }
    }
    let mut glow: Vec<Option<[f32; 3]>> = sums.into_iter().map(|(color, count)| (count > 0.0).then(|| color.map(|c| c / count))).collect();
    for _ in 0..EDGE {
        let before = glow.clone();
        for y in 0..height {
            for x in 0..width {
                let near = [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)];
                if before[y * width + x].is_none() {
                    glow[y * width + x] = near.into_iter().filter(|&(x, y)| x < width && y < height).find_map(|(x, y)| before[y * width + x]);
                }
            }
        }
    }
    glow
}

/// The files of the model of Mega Gengar for the screens that are not a battle: the model, then each file of pictures of `pictures`, with
/// the same sizes as the given ones. `motions` is the file of the motions of a battle: its first motion gives the pose on the ground.
/// `None` for the other models.
pub fn for_menus(model_pack: &[u8], pictures: &[&[u8]], motions: &[u8]) -> Result<Option<Vec<Vec<u8>>>, String> {
    let mut entries: Vec<Vec<u8>> = crate::pc::entries(model_pack)?.into_iter().map(<[u8]>::to_vec).collect();
    let Some(entry) = entries.first_mut().filter(|entry| entry.starts_with(b"BCH")) else { return Ok(None) };
    let found = glowing(&Template::open(entry)?);
    if found.is_empty() {
        return Ok(None);
    }
    let standing = gen6_core::motion::MotionPack::parse(crate::pc::entries(motions)?.first().ok_or("The file of the motions is empty.")?)?;
    let model = parse_model(entry)?;
    let model = match standing.motion(0) {
        Ok(motion) => gen6_core::posing::posed(&model, &standing, &motion.pose(standing.joints.len(), 0.0)),
        Err(_) => model,
    };
    for (_, _, [_, ground]) in &found {
        entry.get_mut(*ground..ground + 4).ok_or("The model is cut.")?.copy_from_slice(&FAR_GROUND.to_bits().to_le_bytes());
    }
    let repacked = |entries: &[Vec<u8>], old: &[u8]| {
        let mut made = crate::pc::pack(entries);
        made[..2].copy_from_slice(&old[..2]);
        if made.len() == old.len() { Ok(made) } else { Err("The size of a file of Mega Gengar changed.".to_string()) }
    };
    let mut out = vec![repacked(&entries, model_pack)?];

    let materials: Vec<(&Material, f32)> = found.iter().filter_map(|(name, end, _)| Some((model.materials.iter().find(|m| m.name == *name)?, *end))).collect();
    for pack in pictures {
        let mut entries: Vec<Vec<u8>> = crate::pc::entries(pack)?.into_iter().map(<[u8]>::to_vec).collect();
        for entry in entries.iter_mut().filter(|entry| entry.starts_with(b"BCH")) {
            for (name, start, size, width, height, format) in texture_places(entry)? {
                let users: Vec<(&Material, f32)> = materials.iter().filter(|m| m.0.texture == name).copied().collect();
                if users.is_empty() {
                    continue;
                }
                let mut rgba = decode_texture(format, width, height, &entry[start..start + size]).ok_or("A picture of Mega Gengar has an unknown format.")?;
                for (pixel, glow) in rgba.chunks_exact_mut(4).zip(glow_of(&model, &users, width, height)) {
                    for (channel, added) in glow.into_iter().flatten().enumerate() {
                        pixel[channel] = (f32::from(pixel[channel]) + added).clamp(0.0, 255.0) as u8;
                    }
                }
                let made = encode_texture(format, width, height, &rgba).filter(|made| made.len() <= size).ok_or("A picture of Mega Gengar cannot be written.")?;
                entry[start..start + made.len()].copy_from_slice(&made);
            }
        }
        out.push(repacked(&entries, pack)?);
    }
    Ok(Some(out))
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn a_place_of_a_picture_repeats_or_mirrors() {
        let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-5, "{a} and {b}");
        near(wrapped(1.25, 2), 0.25);
        near(wrapped(1.25, 3), 0.75);
        near(wrapped(2.25, 3), 0.25);
        near(wrapped(1.25, 0), 1.0);
    }

    /// With the dump of X: Mega Gengar gets its second model, with files of the same sizes, and the other models do not.
    #[test]
    fn only_mega_gengar_has_a_model_for_the_menus() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = gen6_core::Dump::open(&root).unwrap();
        let archive = gen6_core::Garc::open(&dump.archive(8)).unwrap();
        let list = archive.first_file(0).unwrap();
        let slot = |species: usize| usize::from(u16::from_le_bytes([list[(species - 1) * 4], list[(species - 1) * 4 + 1]]));
        let files = |slot: usize| [0, 2, 3, 5].map(|k| archive.first_file_decompressed(gen6_core::game::Game::model_file(slot) + k).unwrap());
        let [model, normal, shiny, motions] = files(slot(94));
        assert!(for_menus(&model, &[&normal, &shiny], &motions).unwrap().is_none());
        let [model, normal, shiny, motions] = files(slot(94) + 1);
        let made = for_menus(&model, &[&normal, &shiny], &motions).unwrap().unwrap();
        for (old, new) in [&model, &normal, &shiny].into_iter().zip(&made) {
            assert_eq!(old.len(), new.len());
            assert_ne!(old, new);
        }
    }
}
