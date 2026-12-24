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

//! Liquid metal. A model gets a picture of the reflections of a studio, placed by the direction of the surface seen from the
//! eye, so the reflections move with the camera. The opacity of the color picture of a material says where the metal is.

use crate::template::Template;
use crate::texture::{write_texture_bch, Texture};

/// Where the metal is in a color picture.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Metal {
    /// The whole picture.
    Whole,
    /// Its light grays: the other colors keep their paint.
    LightGrays,
}

/// The white picture that every material has in its second unit and that no color step reads: the reflections take its place.
const REFLECTIONS: &str = "DummyTex";
const SIDE: usize = 128;
/// The uniform of the vertex program that says where each unit takes its positions.
const TEXTURE_SOURCES: u32 = 10;
const RGB565: u32 = 3;

/// The reflections seen on a ball: a bright middle, a sharp dark horizon below it, a lighter ground, a soft band above, a dark
/// edge and two lamps. The surfaces that face the camera show the middle, a little below it in the camera of a battle: it stays
/// bright, else a flat body is dull gray.
fn reflections() -> Vec<u8> {
    let mut rgba = Vec::with_capacity(SIDE * SIDE * 4);
    for row in 0..SIDE {
        for column in 0..SIDE {
            let x = (column as f32 + 0.5) / SIDE as f32 * 2.0 - 1.0;
            // The first row is the top of the ball.
            let y = 1.0 - (row as f32 + 0.5) / SIDE as f32 * 2.0;
            let radius = (x * x + y * y).sqrt().min(1.0);
            let bump = |value: f32, at: f32, width: f32| (-((value - at) / width).powi(2)).exp();
            let lamp = |cx: f32, cy: f32, width: f32| (-((x - cx).powi(2) + (y - cy).powi(2)) / (width * width)).exp();
            let mut light = 0.92 + 0.06 * y;
            light -= 0.66 * bump(y, -0.46 - 0.12 * x * x, 0.13);
            light += 0.10 * bump(y, -0.74, 0.14);
            light -= 0.30 * bump(y, 0.34 + 0.14 * x * x, 0.10);
            light -= 0.14 * bump(x.abs(), 0.56, 0.13);
            let edge = ((radius - 0.66) / 0.30).clamp(0.0, 1.0);
            light *= 1.0 - 0.66 * edge * edge * (3.0 - 2.0 * edge);
            light += lamp(-0.34, 0.52, 0.17) + 0.6 * lamp(0.44, -0.20, 0.09);
            let light = light.clamp(0.0, 1.0);
            rgba.extend([(light * 247.0) as u8, (light * 251.0) as u8, (light * 255.0) as u8, 255]);
        }
    }
    rgba
}

fn is_light_gray(pixel: &[u8]) -> bool {
    let (low, high) = (pixel[0].min(pixel[1]).min(pixel[2]), pixel[0].max(pixel[1]).max(pixel[2]));
    high - low < 24 && low > 100
}

/// The light that the metal of a picture must have: the reflections are multiplied by the paint, so a gray paint gives a dull
/// metal.
const SILVER: u32 = 232;

/// Makes the metal of a picture light. The other colors keep their paint: the reflections give them their own tint (gold).
pub fn polish(rgba: &mut [u8], metal: Metal) {
    let is_metal = |pixel: &[u8]| metal == Metal::Whole || is_light_gray(pixel);
    let mut lights: Vec<u8> = rgba.chunks_exact(4).filter(|p| is_metal(p)).map(|p| p[0].max(p[1]).max(p[2])).collect();
    lights.sort_unstable();
    // The light of the lightest parts, without the few points that are lighter than the rest.
    let Some(&light) = lights.get(lights.len() * 9 / 10) else { return };
    if light == 0 || u32::from(light) >= SILVER {
        return;
    }
    for pixel in rgba.chunks_exact_mut(4) {
        if is_metal(pixel) {
            for value in &mut pixel[..3] {
                *value = (u32::from(*value) * SILVER / u32::from(light)).min(255) as u8;
            }
        }
    }
}

fn cut() -> String {
    "The model file is cut.".to_string()
}

/// Puts the metal in the pictures of a pack of pictures.
fn pictures(file: &[u8], metals: &[(&str, Metal)]) -> Result<Vec<u8>, String> {
    let mut entries = Vec::new();
    for entry in crate::pc::entries(file)? {
        if !entry.starts_with(b"BCH") {
            entries.push(entry.to_vec());
            continue;
        }
        let mut textures = Vec::new();
        for (name, start, size, width, height, format) in gen6_core::model::texture_places(entry)? {
            let pixels = entry.get(start..start + size).ok_or_else(cut)?;
            let mut made = Texture { name, width, height, format, mips: 1, pixels: pixels.to_vec() };
            if made.name == REFLECTIONS {
                (made.width, made.height, made.format) = (SIDE, SIDE, RGB565);
                made.pixels = gen6_core::model::encode_texture(RGB565, SIDE, SIDE, &reflections()).ok_or("The reflections were not written.")?;
            } else if let Some(&(_, metal)) = metals.iter().find(|(name, _)| *name == made.name) {
                let mut rgba = gen6_core::model::decode_texture(format, width, height, pixels).ok_or("A picture of the metal cannot be read.")?;
                polish(&mut rgba, metal);
                made.pixels = gen6_core::model::encode_texture(format, width, height, &rgba).ok_or("A picture of the metal was not written.")?;
            }
            textures.push(made);
        }
        entries.push(write_texture_bch(textures, entry[4] < 0x21));
    }
    Ok(crate::pc::pack(&entries))
}

/// Makes the materials of a model file whose color picture is one of `metals` show the reflections, tinted by the picture.
/// Returns the number of materials changed.
pub fn materials(data: &mut [u8], metals: &[(&str, Metal)]) -> Result<usize, String> {
    let parsed = gen6_core::model::parse_model(data)?;
    let file = Template::open(data)?;
    let model = file.c32(file.c32(0));
    let (stride, _, _) = file.material_places();
    let list = file.c32(model + 0x34);
    let word = |data: &[u8], at: usize| data.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).ok_or_else(cut);
    let put = |data: &mut [u8], at: usize, value: u32| -> Result<(), String> {
        data.get_mut(at..at + 4).ok_or_else(cut)?.copy_from_slice(&value.to_le_bytes());
        Ok(())
    };
    let mut changed = Vec::new();
    for (index, material) in parsed.materials.iter().enumerate() {
        if !metals.iter().any(|(name, _)| material.units[0].texture == *name) || material.units[1].texture != REFLECTIONS {
            continue;
        }
        let content = file.c32(list + stride * index);
        let (start, length) = (file.c32(content + 0xC8), file.c32(content + 0xCC));
        let places = gen6_core::pica::registers(&file.cmd(start, length));
        // The first color step: the reflections times the paint. The game does not take a mask from the opacity of the color
        // picture here, so the paint itself tells the metal: black stays black, gold becomes a shiny gold.
        for (register, mask, value) in [(0xC0u16, 0xFFF, 0x334), (0xC1, 0xFFF, 0x000), (0xC2, 0xFFFF, 1)] {
            let &(old, place) = places.get(&register).ok_or("A material has no color step.")?;
            put(data, file.cm + start + 4 * place, old & !mask | value)?;
        }
        // The vertex program makes a reflection only for the sources 3 and 4 of a unit: for any other value it projects the
        // picture from the camera. The sources are a uniform of the material: the values w, z, y, x, and y is the second unit.
        let words = file.cmd(start, length);
        let mut at = 0;
        let mut set = false;
        while at + 1 < words.len() {
            let (first, header) = (words[at], words[at + 1]);
            let extra = (header >> 20 & 0xFF) as usize;
            if header & 0xFFFF == 0x2C0 && first & 0x7FFF_FFFF == TEXTURE_SOURCES && extra >= 4 {
                put(data, file.cm + start + 4 * (at + 4), 3.0f32.to_bits())?;
                set = true;
            }
            at += 2 + extra + extra % 2;
        }
        if !set {
            return Err("A material has no sources of texture positions.".into());
        }
        // The later steps read the color picture again: they take the result of the step before, else the reflections are lost.
        for register in [0xC8u16, 0xD0, 0xD8, 0xF0, 0xF8] {
            let Some(&(old, place)) = places.get(&register) else { continue };
            let sources = (0..3).map(|k| old >> (4 * k) & 0xF).enumerate().fold(0, |all, (k, source)| all | if source == 3 { 15 } else { source } << (4 * k));
            put(data, file.cm + start + 4 * place, old & !0xFFF | sources)?;
        }
        // The second unit is placed by the direction of the surface.
        let mapping = file.c + content + 0x0C + 24;
        let old = word(data, mapping)?;
        put(data, mapping, old & !0x00FF_0000 | 2 << 16)?;
        changed.push(index);
    }
    // The vertex program of each mesh makes the position of the second unit from the surface, not from the vertices.
    for mesh in 0..file.c32(model + 17 * 4) {
        let entry = file.c32(model + 16 * 4) + 56 * mesh;
        if !changed.contains(&(file.c32(entry) & 0xFFFF)) {
            continue;
        }
        let sub = file.c32(entry + 16);
        let (start, length) = (file.c32(sub + 44), file.c32(sub + 48));
        if let Some(&(value, place)) = gen6_core::pica::registers(&file.cmd(start, length)).get(&0x2B0) {
            put(data, file.cm + start + 4 * place, value & !(1 << 10))?;
        }
    }
    Ok(changed.len())
}

/// Gives liquid metal to the 8 files of a model. `metals` names the color pictures that hold metal.
pub fn apply(files: &mut [Vec<u8>], metals: &[(&str, Metal)]) -> Result<usize, String> {
    let mut entries: Vec<Vec<u8>> = crate::pc::entries(&files[0])?.into_iter().map(<[u8]>::to_vec).collect();
    let changed = materials(entries.first_mut().ok_or_else(cut)?, metals)?;
    if changed == 0 {
        return Err("No material of the model shows one of the pictures of metal.".into());
    }
    files[0] = crate::pc::pack(&entries);
    for file in &mut files[2..=3] {
        *file = pictures(file, metals)?;
    }
    Ok(changed)
}
