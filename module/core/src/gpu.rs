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

//! What the graphics chip does with a material, for each pixel: the light of the fragment with its tables, the six
//! steps of the mix, then the tests and the mix with the picture (opacity, stencil, depth, blending).
//!
//! The values come from the model file: the commands of the material, its tables, and the tables of the light.

use crate::model::{File, Stage};
use std::sync::Arc;

/// A table of the light: 256 values from 0 to 1.
pub type Table = Arc<[f32; 256]>;

/// The places of the tables of a material.
const DIST0: usize = 0;
const DIST1: usize = 1;
const FRESNEL: usize = 2;
const REFLECT_RED: usize = 3;

/// The flags of the light of a fragment.
const CLAMP_HIGHLIGHTS: u8 = 0x02;
const USE_DIST0: u8 = 0x04;
const USE_DIST1: u8 = 0x08;
const USE_REFLECTION: u8 = 0x10;
const USE_GEOMETRY0: u8 = 0x20;
const USE_GEOMETRY1: u8 = 0x40;

/// The direction to the light, in the space of the point of view (x as the turned model, y up, z away from the eye): the
/// light comes from the eye, as the values of the vertex program of the materials say. Only the materials whose tables
/// follow the light use it.
const LIGHT: [f32; 3] = [0.0, 0.0, -1.0];
/// The share of the light that reaches every side of a model.
const AMBIENT: f32 = 0.35;
/// The green of the light that the tables of the reflection multiply. The model file does not give the lights of a scene:
/// this is fitted on the pictures of the game, where the highlights are soft.
const REFLECTION_GREEN: f32 = 0.4;

/// A light of a scene, in the space of the point of view (as [`LIGHT`]). The colors go from 0 to 1, or more.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lamp {
    /// The direction to the light.
    pub direction: [f32; 3],
    pub ambient: [f32; 3],
    pub diffuse: [f32; 3],
    /// The color of the first and of the second highlight.
    pub shine: [[f32; 3]; 2],
}

/// The light that a model gets when nothing gives the lights of its scene.
pub const OWN_LAMP: Lamp = Lamp { direction: LIGHT, ambient: [AMBIENT; 3], diffuse: [1.0 - AMBIENT; 3], shine: [[1.0; 3]; 2] };

/// The light of a fragment.
#[derive(Clone, Debug, PartialEq)]
pub struct Lighting {
    flags: u8,
    tables: [Option<Table>; 6],
    /// What gives the place in each table: 0 normal.half, 1 view.half, 2 normal.view, 3 light.normal.
    inputs: [u8; 6],
    /// True when the place goes from -1 to 1, false when it is the distance from 0.
    signed: [bool; 6],
    scales: [f32; 6],
    emission: [f32; 3],
    ambient: [f32; 3],
    diffuse: [f32; 3],
    specular0: [f32; 3],
    specular1: [f32; 3],
    /// 1 puts the table of the rim in the opacity of the first color, 2 of the second one.
    fresnel: u8,
    /// The picture that holds the normals of the surface.
    pub normal_map: Option<usize>,
}

/// How the pictures of a unit are placed on a mesh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mapping {
    /// The texture position 0, 1 or 2 of the vertices.
    Position(u8),
    /// The direction of the surface seen from the eye (a reflection of the surroundings).
    Sphere,
    /// The place of the pixel in the picture of the screen.
    Screen,
}

/// The comparison and the changes of the stencil.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stencil {
    pub test: u32,
    pub operations: u32,
}

/// The bits of the switches of a part that its vertex program reads for the color of a vertex.
const HAS_COLOR: u16 = 0x40;
const COLOR_SHINE: u16 = 0x08;
const COLOR_RIM: u16 = 0x10;
const COLOR_SKY: u16 = 0x20;

/// The values of the vertex program of the bodies of the Pokémon: it does not read the colors of the vertices of the file,
/// it makes one from the direction of the surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VertexColor {
    /// The power and the strength of the light at the rim, then the ones of the shine.
    powers: [f32; 4],
    light: [f32; 3],
}

impl VertexColor {
    /// The color of a vertex. `normal` is the direction of the surface seen from the eye (x to the right, y up, z to the
    /// eye); `switches` are the ones of the part of the mesh.
    pub fn at(&self, normal: [f32; 3], switches: u16) -> [f32; 4] {
        let mut color = [1.0f32; 4];
        if switches & HAS_COLOR == 0 {
            return color;
        }
        let light = normalized(self.light);
        let [rim_power, rim, shine_power, shine] = self.powers;
        if switches & COLOR_SKY != 0 {
            color[1] = (-dot(normal, light)).max(0.0) * ((-light[2]).max(0.0) * 0.5 + 0.5);
        }
        color[2] = 0.0;
        if switches & COLOR_SHINE != 0 {
            let half = normalized([light[0], light[1], light[2] + 1.0]);
            color[2] = (dot(normal, half).clamp(0.0, 1.0).powf(shine_power) * shine).clamp(0.0, 1.0);
        }
        if switches & COLOR_RIM != 0 {
            color[3] = ((1.0 - normal[2].clamp(0.0, 1.0)).powf(rim_power) * rim).clamp(0.0, 1.0);
        }
        color
    }
}

/// Everything of a material that the other values of the model do not hold.
#[derive(Clone, Debug, PartialEq)]
pub struct Gpu {
    pub lighting: Option<Lighting>,
    /// The set of lights of the scene that the material takes.
    pub light_set: usize,
    /// `None` for a material that takes the colors of the vertices of the file.
    pub vertex_color: Option<VertexColor>,
    /// `Some` for the puffs of the flames and of the gas: the vertex program does not draw the triangles of the mesh but a
    /// square that faces the eye around each vertex. The side of the square of a vertex is this number twice, times the red
    /// of the vertex; its alpha says which picture of the row of eight the square shows.
    pub sprites: Option<f32>,
    /// True when the vertex program covers the whole screen, whatever the place of the mesh: the cutscenes use it to make the depth
    /// empty again.
    pub whole_screen: bool,
    pub mappings: [Mapping; 3],
    pub vertex_color_scale: f32,
    /// The registers 0x40, 0x100, 0x101, 0x103, 0x104 and 0x107.
    pub cull: u32,
    pub color_operation: u32,
    pub blend_function: u32,
    pub blend_color: [f32; 4],
    pub alpha_test: u32,
    pub depth_mask: u32,
    pub stencil: Stencil,
}

/// The tables that a model file holds, by the names of their set and of the table.
pub(crate) struct Tables(Vec<(String, String, Table)>);

impl Tables {
    pub(crate) fn read(file: &File) -> Tables {
        let mut out = Vec::new();
        let content = file.content;
        let word = |at: usize| file.u32(at).unwrap_or(0) as usize;
        let (list, count) = (content + word(content + 48), word(content + 52));
        for set in 0..count.min(64) {
            let at = content + word(list + 4 * set);
            let (samplers, length, name) = (content + word(at), word(at + 4), file.name(word(at + 8) as u32));
            for k in 0..length.min(64) {
                let sampler = samplers + 16 * k;
                let Ok(words) = file.words(word(sampler + 4), word(sampler + 8)) else { continue };
                let mut table = [0.0f32; 256];
                let mut next = 0usize;
                crate::pica::each_write(&words, |register, value, _| {
                    if register == 0x1c5 {
                        next = (value & 0xff) as usize;
                    } else if (0x1c8..0x1d0).contains(&register) && next < 256 {
                        table[next] = (value & 0xfff) as f32 / 4095.0;
                        next += 1;
                    }
                });
                out.push((name.clone(), file.name(word(sampler + 12) as u32), Arc::new(table)));
            }
        }
        Tables(out)
    }

    fn find(&self, set: &str, name: &str) -> Option<Table> {
        self.0.iter().find(|(s, n, _)| s == set && n == name).map(|(_, _, table)| table.clone())
    }
}

fn rgb(word: u32) -> [f32; 3] {
    [0, 8, 16].map(|shift| ((word >> shift) & 0xff) as f32 / 255.0)
}

impl Gpu {
    /// Reads a material: `params` is the place of its values, `words` its commands.
    pub(crate) fn read(file: &File, params: usize, words: &[u32], tables: &Tables) -> Option<Gpu> {
        let word = |at: usize| file.u32(at).unwrap_or(0);
        let mut registers = std::collections::HashMap::new();
        // The 32-bit uniforms come with the last number first.
        let mut uniforms: std::collections::HashMap<u32, Vec<u32>> = std::collections::HashMap::new();
        let mut uniform = None;
        crate::pica::each_write(words, |register, value, _| {
            if register == 0x2c0 {
                uniform = Some(value & 0xff);
            } else if (0x2c1..0x2c9).contains(&register) {
                if let Some(index) = uniform {
                    uniforms.entry(index).or_default().push(value);
                }
            } else {
                registers.insert(register, value);
            }
        });
        // A material with no state of the picture is not one that the game draws by itself.
        let (&color_operation, &blend_function) = (registers.get(&0x100)?, registers.get(&0x101)?);
        let get = |register: u16| registers.get(&register).copied().unwrap_or(0);

        let flags_word = word(params + 4);
        let (material_flags, light_flags) = (flags_word & 0xffff, ((flags_word >> 16) & 0xff) as u8);
        let layers = word(params + 0xa4);
        let (fresnel, bump_mode, bump_unit) = (((layers >> 8) & 0xff) as u8, (layers >> 16) & 0xff, ((layers >> 24) & 0xff) as usize);
        let lighting = (material_flags & 1 != 0).then(|| {
            let mut config = std::collections::HashMap::new();
            for pair in 0..3 {
                let (value, header) = (word(params + 0xa8 + 8 * pair), word(params + 0xac + 8 * pair));
                config.insert(header & 0xffff, value);
            }
            let get = |register: u32| config.get(&register).copied().unwrap_or(0);
            let (absolute, select, scale) = (get(0x1d0), get(0x1d1), get(0x1d2));
            // The order of the registers: the two distributions at 0 and 4, the rim at 12, then blue, green and red.
            let shifts = [0, 4, 12, 24, 20, 16];
            let table = std::array::from_fn(|k| {
                let (set, name) = (file.name(word(params + 0xd4 + 4 * k)), file.name(word(params + 0xec + 4 * k)));
                tables.find(&set, &name)
            });
            Lighting {
                flags: light_flags,
                tables: table,
                inputs: shifts.map(|shift| ((select >> shift) & 7) as u8),
                signed: shifts.map(|shift| (absolute >> (shift + 1)) & 1 != 0),
                scales: shifts.map(|shift| [1.0, 2.0, 4.0, 8.0, 1.0, 1.0, 0.25, 0.5][((scale >> shift) & 7) as usize]),
                emission: rgb(word(params + 0x58)),
                ambient: rgb(word(params + 0x5c)),
                diffuse: rgb(word(params + 0x60)),
                specular0: rgb(word(params + 0x64)),
                specular1: rgb(word(params + 0x68)),
                fresnel,
                normal_map: (bump_mode == 1 && bump_unit < 3).then_some(bump_unit),
            }
        });

        let mappings = std::array::from_fn(|unit| {
            let kind = (word(params + 0x0c + 24 * unit) >> 16) & 0xff;
            let source = uniforms.get(&10).and_then(|values| values.get(3 - unit)).map_or(0.0, |&v| f32::from_bits(v)) as u8;
            match (kind, source) {
                (3 | 4, _) => Mapping::Screen,
                (1 | 2, _) | (_, 3 | 4) => Mapping::Sphere,
                (_, source) => Mapping::Position(source.min(2)),
            }
        });

        // The name of the vertex program is at 0x104: the one of the bodies of the Pokémon makes its own vertex color.
        let vertex_color = file.name(word(params + 0x104)).ends_with("@PokePack").then(|| {
            let vector = |index: u32| -> [f32; 4] {
                let values = uniforms.get(&index);
                std::array::from_fn(|k| values.and_then(|v| v.get(3 - k)).map_or(0.0, |&v| f32::from_bits(v)))
            };
            let light = vector(23);
            VertexColor { powers: vector(22), light: [light[0], light[1], light[2]] }
        });

        let sprites = file.name(word(params + 0x104)).ends_with("@PokeFire").then(|| uniforms.get(&85).and_then(|v| v.first()).map_or(0.0, |&v| f32::from_bits(v)));

        let blend = word(params + 0x84);
        let scale = f32::from_bits(word(params + 0x88));
        Some(Gpu {
            lighting,
            light_set: (word(params + 0x54) & 0xffff) as usize,
            vertex_color,
            sprites,
            whole_screen: file.name(word(params + 0x104)).ends_with("@FillScrean"),
            mappings,
            vertex_color_scale: if scale.is_finite() && scale > 0.0 { scale } else { 1.0 },
            cull: get(0x40) & 3,
            color_operation,
            blend_function,
            blend_color: {
                let value = registers.get(&0x103).copied().unwrap_or(blend);
                [0, 8, 16, 24].map(|shift| ((value >> shift) & 0xff) as f32 / 255.0)
            },
            alpha_test: get(0x104),
            depth_mask: get(0x107),
            stencil: Stencil { test: get(0x105), operations: get(0x106) },
        })
    }

    /// True when the pixels of the material change the depth of the picture.
    pub fn writes_depth(&self) -> bool {
        self.depth_mask & 0x1000 != 0
    }

    /// The shadow that the material draws, when it has the shading of a body.
    pub fn shadow(&self) -> Option<crate::shading::Shadow> {
        if !self.is_outlined() {
            return None;
        }
        crate::shading::Shadow::of_table(self.lighting.as_ref()?.tables[REFLECT_RED].as_ref()?)
    }

    /// The same material with another shadow. `None` for a material that has no shadow of a body.
    pub fn with_shadow(&self, shadow: crate::shading::Shadow) -> Option<Gpu> {
        self.shadow()?;
        let mut out = self.clone();
        out.lighting.as_mut()?.tables[REFLECT_RED] = Some(Arc::new(shadow.table()));
        Some(out)
    }

    /// True when the material has the shading of the body of a Pokémon: the game draws a dark line around these parts.
    pub fn is_outlined(&self) -> bool {
        self.lighting.as_ref().is_some_and(|lighting| lighting.flags & USE_REFLECTION != 0)
    }

    /// True when the line is drawn around the part: a part that does not write its depth (a glow around the ball of a
    /// tail, in an eye socket) has none, even with the shading of a body.
    pub fn has_outline(&self) -> bool {
        self.is_outlined() && self.writes_depth()
    }
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn normalized(a: [f32; 3]) -> [f32; 3] {
    let length = dot(a, a).sqrt();
    if length > 1e-12 { a.map(|v| v / length) } else { [0.0, 0.0, -1.0] }
}

impl Lighting {
    /// The two colors of the light of a fragment. `normal` is the direction of the surface and `view` the direction to the
    /// eye, in the space of the point of view.
    pub fn colors(&self, normal: [f32; 3], view: [f32; 3]) -> ([f32; 4], [f32; 4]) {
        let (mut light, shine) = self.of_lamp(normal, view, &OWN_LAMP, REFLECTION_GREEN);
        light = light.map(|v| v.min(1.0));
        (light, shine)
    }

    /// The same with the lights of a scene: each one adds its colors.
    pub fn colors_of(&self, normal: [f32; 3], view: [f32; 3], lamps: &[Lamp]) -> ([f32; 4], [f32; 4]) {
        let mut out = ([self.emission[0], self.emission[1], self.emission[2], 1.0], [0.0, 0.0, 0.0, 1.0]);
        for lamp in lamps {
            let (light, shine) = self.of_lamp(normal, view, lamp, 1.0);
            for k in 0..3 {
                out.0[k] = (out.0[k] + light[k] - self.emission[k]).clamp(0.0, 1.0);
                out.1[k] = (out.1[k] + shine[k]).clamp(0.0, 1.0);
            }
            (out.0[3], out.1[3]) = (light[3], shine[3]);
        }
        out
    }

    fn of_lamp(&self, normal: [f32; 3], view: [f32; 3], lamp: &Lamp, green: f32) -> ([f32; 4], [f32; 4]) {
        let light = normalized(lamp.direction);
        let half = normalized(std::array::from_fn(|k| light[k] + view[k]));
        let facing = dot(normal, light);
        let sample = |place: usize, flag: u8| -> f32 {
            if self.flags & flag == 0 && flag != 0 {
                return 1.0;
            }
            // A table that the file does not give changes nothing.
            let Some(table) = &self.tables[place] else { return 1.0 };
            let input = match self.inputs[place] {
                0 => dot(normal, half),
                1 => dot(view, half),
                2 => dot(normal, view),
                _ => facing,
            };
            let (position, low, high) = if self.signed[place] { ((input * 128.0).clamp(-128.0, 127.0), -128, 127) } else { ((input.abs() * 256.0).clamp(0.0, 255.0), 0, 255) };
            let first = position.floor() as i32;
            let (a, b) = (first.clamp(low, high), (first + 1).clamp(low, high));
            let value = table[(a & 0xff) as usize] + (table[(b & 0xff) as usize] - table[(a & 0xff) as usize]) * (position - first as f32);
            (value * self.scales[place]).min(1.0)
        };
        let lit = facing.max(0.0);
        let primary: [f32; 3] = std::array::from_fn(|k| (self.emission[k] + self.ambient[k] * lamp.ambient[k] + self.diffuse[k] * lit * lamp.diffuse[k]).max(0.0));

        // The shadow of the geometry.
        let geometry = |flag: u8| if self.flags & flag != 0 { (lit / dot(half, half).max(1e-6)).min(1.0) } else { 1.0 };
        let reflection: [f32; 3] = if self.flags & USE_REFLECTION != 0 {
            let red = sample(REFLECT_RED, 0);
            // A table of green or blue that is missing takes the red one.
            let other = |place: usize| if self.tables[place].is_some() { sample(place, 0) } else { red };
            // The places are red, green, blue; the registers hold them the other way round.
            [red, other(REFLECT_RED + 1) * green, other(REFLECT_RED + 2)]
        } else {
            self.specular1
        };
        let first = sample(DIST0, USE_DIST0) * geometry(USE_GEOMETRY0);
        let second = sample(DIST1, USE_DIST1) * geometry(USE_GEOMETRY1);
        let clamp = if self.flags & CLAMP_HIGHLIGHTS != 0 && facing < 0.0 { 0.0 } else { 1.0 };
        let secondary: [f32; 3] = std::array::from_fn(|k| ((self.specular0[k] * lamp.shine[0][k] * first + reflection[k] * lamp.shine[1][k] * second) * clamp).clamp(0.0, 1.0));

        let rim = if self.fresnel != 0 { sample(FRESNEL, 0) } else { 1.0 };
        let opacity = |bit: u8| if self.fresnel & bit != 0 { rim } else { 1.0 };
        (
            [primary[0], primary[1], primary[2], opacity(1)],
            [secondary[0], secondary[1], secondary[2], opacity(2)],
        )
    }
}

/// The color and the opacity that the six steps give. `primary` is the color of the vertex, `light` and `shine` the two
/// colors of the light of the fragment, `pictures` the colors of the three units at this pixel.
pub fn combine(stages: &[Stage], buffer_color: [u8; 4], primary: [f32; 4], light: [f32; 4], shine: [f32; 4], pictures: &[[f32; 4]; 3]) -> [f32; 4] {
    let float = |bytes: [u8; 4]| bytes.map(|c| f32::from(c) / 255.0);
    let mut previous = primary;
    let mut buffer = [0.0f32; 4];
    let mut next_buffer = float(buffer_color);
    for (number, stage) in stages.iter().enumerate() {
        let constant = float(stage.constant);
        let source = |code: u8| -> [f32; 4] {
            match code {
                0 => primary,
                1 => light,
                2 => shine,
                3..=5 => pictures[usize::from(code - 3)],
                13 => buffer,
                14 => constant,
                15 => previous,
                _ => [0.0; 4],
            }
        };
        let color = |k: usize| -> [f32; 3] {
            let value = source(stage.color_source[k]);
            let operand = stage.color_operand[k];
            let picked = match operand & !1 {
                2 => [value[3]; 3],
                4 => [value[0]; 3],
                8 => [value[1]; 3],
                12 => [value[2]; 3],
                _ => [value[0], value[1], value[2]],
            };
            if operand & 1 != 0 { picked.map(|c| 1.0 - c) } else { picked }
        };
        let alpha = |k: usize| -> f32 {
            let value = source(stage.alpha_source[k]);
            let operand = stage.alpha_operand[k];
            let picked = match operand & !1 {
                2 => value[0],
                4 => value[1],
                6 => value[2],
                _ => value[3],
            };
            if operand & 1 != 0 { 1.0 - picked } else { picked }
        };
        let mix = |mode: u8, a: f32, b: f32, c: f32| -> f32 {
            match mode {
                1 => a * b,
                2 => a + b,
                3 => a + b - 0.5,
                4 => a * c + b * (1.0 - c),
                5 => a - b,
                8 => a * b + c,
                9 => (a + b).min(1.0) * c,
                _ => a,
            }
            .clamp(0.0, 1.0)
        };
        let (a, b, c) = (color(0), color(1), color(2));
        let mut rgb: [f32; 3] = std::array::from_fn(|k| mix(stage.color_mode, a[k], b[k], c[k]));
        if matches!(stage.color_mode, 6 | 7) {
            // A dot product of the two vectors that the colors stand for.
            let product = (0..3).map(|k| (a[k] - 0.5) * (b[k] - 0.5)).sum::<f32>() * 4.0;
            rgb = [product.clamp(0.0, 1.0); 3];
        }
        let opacity = if stage.color_mode == 7 { rgb[0] } else { mix(stage.alpha_mode, alpha(0), alpha(1), alpha(2)) };
        let scale = |value: f32, shift: u8| (value * f32::from(1u8 << shift.min(2))).min(1.0);
        let result = [scale(rgb[0], stage.color_scale), scale(rgb[1], stage.color_scale), scale(rgb[2], stage.color_scale), scale(opacity, stage.alpha_scale)];
        // A saved value is seen by the steps from the second one after it.
        buffer = next_buffer;
        if number < 4 {
            // `save_color` of a step holds the bit of the step before it (see `read_stages`).
            if stages.get(number + 1).is_some_and(|next| next.save_color) {
                next_buffer[..3].copy_from_slice(&result[..3]);
            }
            if stages.get(number + 1).is_some_and(|next| next.save_alpha) {
                next_buffer[3] = result[3];
            }
        }
        previous = result;
    }
    previous
}

fn compare(function: u32, new: f32, old: f32) -> bool {
    match function & 7 {
        0 => false,
        1 => true,
        2 => new == old,
        3 => new != old,
        4 => new < old,
        5 => new <= old,
        6 => new > old,
        _ => new >= old,
    }
}

fn stencil_value(operation: u32, stored: u8, reference: u8) -> u8 {
    match operation & 7 {
        1 => 0,
        2 => reference,
        3 => stored.saturating_add(1),
        4 => stored.saturating_sub(1),
        5 => !stored,
        6 => stored.wrapping_add(1),
        7 => stored.wrapping_sub(1),
        _ => stored,
    }
}

/// One pixel of the picture that is being drawn.
#[derive(Clone, Copy)]
pub(crate) struct Pixel {
    /// The color times the coverage.
    pub color: [f32; 3],
    /// How much of the pixel the model covers.
    pub coverage: f32,
    pub depth: f32,
    pub stencil: u8,
    /// The depth of the nearest part that has a dark line around it.
    pub outlined: f32,
    /// The direction of the surface of this part, for the line.
    pub normal: [f32; 3],
}

impl Pixel {
    pub const EMPTY: Pixel = Pixel { color: [0.0; 3], coverage: 0.0, depth: f32::MAX, stencil: 0, outlined: f32::MAX, normal: [0.0; 3] };
}

impl Gpu {
    /// Says that a pixel at `depth` is hidden whatever its color: it does not need to be computed.
    pub(crate) fn hides(&self, pixel: &Pixel, depth: f32, tolerance: f32) -> bool {
        let function = (self.depth_mask >> 4) & 7;
        let old = if function == 5 { pixel.depth + tolerance } else { pixel.depth };
        self.stencil.test & 1 == 0 && self.depth_mask & 1 != 0 && !compare(function, depth, old)
    }

    /// The tests of a pixel of the color `source` at `depth`, then its mix with the pixel of the picture. `tolerance` is
    /// the difference of depth that counts as the same depth.
    pub(crate) fn write(&self, pixel: &mut Pixel, source: [f32; 4], depth: f32, tolerance: f32) -> bool {
        if self.alpha_test & 1 != 0 && !compare(self.alpha_test >> 4, (source[3] * 255.0).round(), ((self.alpha_test >> 8) & 0xff) as f32) {
            return false;
        }
        let test = self.stencil.test;
        let stencil = test & 1 != 0;
        let (write_mask, reference, mask) = (((test >> 8) & 0xff) as u8, ((test >> 16) & 0xff) as u8, ((test >> 24) & 0xff) as u8);
        let apply = |pixel: &mut Pixel, operation: u32| {
            let value = stencil_value(operation, pixel.stencil, reference);
            pixel.stencil = (value & write_mask) | (pixel.stencil & !write_mask);
        };
        if stencil && !compare(test >> 4, f32::from(reference & mask), f32::from(pixel.stencil & mask)) {
            apply(pixel, self.stencil.operations);
            return false;
        }
        if self.depth_mask & 1 != 0 {
            // Meshes that lie on each other (an iris on its eye) are not always at the same number.
            let function = (self.depth_mask >> 4) & 7;
            let old = match function {
                5 => pixel.depth + tolerance,
                _ => pixel.depth,
            };
            if !compare(function, depth, old) {
                if stencil {
                    apply(pixel, self.stencil.operations >> 4);
                }
                return false;
            }
        }
        if stencil {
            apply(pixel, self.stencil.operations >> 8);
        }
        // The mix of the two colors.
        let behind = pixel.color;
        let blend = self.color_operation & 0x100 != 0;
        let function = self.blend_function;
        let factor = |code: u32, channel: usize| -> f32 {
            let constant = self.blend_color;
            match code & 0xf {
                0 => 0.0,
                1 => 1.0,
                2 => source[channel],
                3 => 1.0 - source[channel],
                4 => behind[channel],
                5 => 1.0 - behind[channel],
                6 => source[3],
                7 => 1.0 - source[3],
                8 => pixel.coverage,
                9 => 1.0 - pixel.coverage,
                10 => constant[channel],
                11 => 1.0 - constant[channel],
                12 => constant[3],
                13 => 1.0 - constant[3],
                _ => source[3].min(1.0 - pixel.coverage),
            }
        };
        let (color, coverage) = if blend {
            let (from, to) = ((function >> 16) & 0xf, (function >> 20) & 0xf);
            let color = std::array::from_fn(|k| {
                let (a, b) = (source[k] * factor(from, k), behind[k] * factor(to, k));
                match function & 7 {
                    1 => a - b,
                    2 => b - a,
                    3 => source[k].min(behind[k]),
                    4 => source[k].max(behind[k]),
                    _ => a + b,
                }
                .clamp(0.0, 1.0)
            });
            // How much the model covers the background: a color that is only added covers nothing.
            let coverage = match (from, to) {
                (1, 0) => 1.0,
                (6, 7) => source[3] + pixel.coverage * (1.0 - source[3]),
                _ => pixel.coverage,
            };
            (color, coverage)
        } else {
            ([source[0], source[1], source[2]], 1.0)
        };
        // The bits 8 to 11 say which channels are written.
        for (channel, value) in color.into_iter().enumerate() {
            if self.depth_mask & (0x100 << channel) != 0 {
                pixel.color[channel] = value;
            }
        }
        if self.depth_mask & 0x700 != 0 {
            pixel.coverage = coverage.clamp(0.0, 1.0);
        }
        if self.writes_depth() {
            pixel.depth = depth;
        }
        true
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn gpu() -> Gpu {
        Gpu { lighting: None, light_set: 0, vertex_color: None, sprites: None, whole_screen: false, mappings: [Mapping::Position(0); 3], vertex_color_scale: 1.0, cull: 0, color_operation: 0x100, blend_function: 0x7676_0000, blend_color: [0.0; 4], alpha_test: 0, depth_mask: 0x1f51, stencil: Stencil::default() }
    }

    #[test]
    fn a_mask_writes_the_depth_and_no_color() {
        let mut mask = gpu();
        mask.blend_function = 0x1010_0000;
        let mut pixel = Pixel::EMPTY;
        mask.write(&mut pixel, [1.0, 1.0, 1.0, 1.0], 2.0, 0.0);
        assert_eq!((pixel.coverage, pixel.color, pixel.depth), (0.0, [0.0; 3], 2.0));
        // What is behind the mask is not drawn.
        gpu().write(&mut pixel, [1.0, 0.0, 0.0, 1.0], 3.0, 0.0);
        assert_eq!(pixel.coverage, 0.0);
    }

    #[test]
    fn a_half_clear_color_covers_half() {
        let mut pixel = Pixel::EMPTY;
        gpu().write(&mut pixel, [1.0, 0.0, 0.0, 0.5], 1.0, 0.0);
        assert_eq!((pixel.coverage, pixel.color), (0.5, [0.5, 0.0, 0.0]));
    }

    #[test]
    fn a_saved_value_is_read_two_steps_later() {
        let mut stages = vec![Stage::default(); 3];
        // The first step gives its color, the second one asks to save it, the third one reads the saved value.
        stages[0].color_source = [14; 3];
        stages[0].constant = [255, 0, 0, 255];
        stages[1].color_source = [14; 3];
        stages[1].constant = [0, 255, 0, 255];
        stages[1].save_color = true;
        stages[2].color_source = [13; 3];
        let color = combine(&stages, [0, 0, 255, 255], [1.0; 4], [0.0; 4], [0.0; 4], &[[0.0; 4]; 3]);
        assert_eq!(&color[..3], &[1.0, 0.0, 0.0]);
    }
}
