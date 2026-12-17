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

//! The relief of a model: its normal maps.
//!
//! Two kinds of normal map exist:
//! - The one of the other programs (Blender, glTF files) holds the direction of the surface **along the surface**: blue is the
//!   direction out of the surface, red goes along the first texture coordinate, green along the second one, the picture is mostly blue.
//! - The one of the game holds the direction **in the space of the model**, at half its length: the picture is grey on average, whatever
//!   the shape of the model, and a texel can hold one direction only.
//!
//! This module turns the first into the second (`to_model_space`, for an import), and the second into the first
//! (`to_surface_space`, for an export). It also checks what a user can do wrong with a normal map (`check`).
//!
//! Both pictures are rows of pixels from the top, the way a glTF file has them: the texture coordinate (0, 0) is the top left corner.

use crate::geometry::{tangents, Prim};
use crate::gltf::Source;

/// The length of the direction in a picture of the game: the picture holds `0.5 * direction`.
pub const HELD_LENGTH: f64 = 0.5;
/// The most pixels along a side that the game reads for a normal map.
pub const LARGEST_SIDE: usize = 256;
/// Two directions on the same pixel that make a wider angle than this (the cosine) are a conflict.
const SAME_DIRECTION: f64 = 0.9;
/// The share of the covered pixels with a conflict above which the user is told about it.
const CONFLICT_SHARE: f64 = 0.02;
/// How far the colors of a normal map may stay below the middle of the blue channel: a normal map along the surface is blue.
const BLUE_SHARE: f64 = 0.7;

type V3 = [f64; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn scaled(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn normalized(a: V3) -> V3 {
    let length = dot(a, a).sqrt();
    if length < 1e-12 {
        [0.0, 0.0, 1.0]
    } else {
        scaled(a, 1.0 / length)
    }
}

/// The three directions of the surface at a pixel: along the first texture coordinate, across it, and out of the surface.
#[derive(Clone, Copy)]
struct Frame {
    tangent: V3,
    across: V3,
    normal: V3,
}

/// What the walk over the triangles saw.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Walk {
    pub triangles: usize,
    /// The triangles whose texture coordinates have no area: they cover no pixel and have no tangent.
    pub flat: usize,
    /// The triangles with a texture coordinate outside of the square of the picture.
    pub outside: usize,
    /// The pixels that a triangle covers.
    pub covered: usize,
}

/// What a conversion saw.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Report {
    pub walk: Walk,
    /// The pixels of the picture that at least one triangle covers.
    pub texels: usize,
    /// The pixels that two triangles cover with directions that differ.
    pub conflicts: usize,
}

impl Report {
    /// The share of the covered pixels that have a conflict, from 0 to 1.
    pub fn conflict_share(&self) -> f64 {
        if self.texels == 0 {
            0.0
        } else {
            self.conflicts as f64 / self.texels as f64
        }
    }
}

/// How a picture repeats outside of the square of the texture coordinates, as the GPU numbers it: 0 and 1 stop at the edge, 2 repeats,
/// 3 repeats mirrored.
fn folded(coordinate: i64, size: usize, wrap: u8) -> Option<usize> {
    let n = size as i64;
    match wrap {
        2 => Some(coordinate.rem_euclid(n) as usize),
        3 => {
            let m = coordinate.rem_euclid(2 * n);
            Some(if m >= n { 2 * n - 1 - m } else { m } as usize)
        }
        _ => (0..n).contains(&coordinate).then_some(coordinate as usize),
    }
}

/// The triangles that cover more pixels than this are not walked: a texture position that runs over hundreds of pictures is a mistake
/// of the file.
const LARGEST_TRIANGLE: usize = 64;

/// Calls `visit` for each pixel that a triangle covers, with the frame of the surface at the pixel and the second texture position
/// (`other`, one for each vertex of each primitive, when it is given) there. A pixel that two triangles cover is visited twice.
/// The picture repeats as `wrap` says: a triangle that goes out of the square covers the pixels where the GPU reads it.
fn walk(prims: &[&Prim], other: Option<&[&[[f64; 2]]]>, width: usize, height: usize, wrap: [u8; 2], mut visit: impl FnMut(usize, &Frame, [f64; 2])) -> Walk {
    let mut stats = Walk::default();
    for (number, prim) in prims.iter().enumerate() {
        let along = tangents(prim);
        for &[a, b, c] in &prim.tris {
            stats.triangles += 1;
            let pixel = |i: usize| [prim.uv[i][0] * width as f64, prim.uv[i][1] * height as f64];
            let (pa, pb, pc) = (pixel(a), pixel(b), pixel(c));
            let area = (pb[0] - pa[0]) * (pc[1] - pa[1]) - (pc[0] - pa[0]) * (pb[1] - pa[1]);
            if area.abs() < 1e-9 {
                stats.flat += 1;
                continue;
            }
            let inside = |i: usize| prim.uv[i][0] >= -0.001 && prim.uv[i][0] <= 1.001 && prim.uv[i][1] >= -0.001 && prim.uv[i][1] <= 1.001;
            if ![a, b, c].iter().all(|&i| inside(i)) {
                stats.outside += 1;
            }
            // The direction of the second texture coordinate, upwards in the picture: it gives the way of the green channel on this
            // triangle (a mirrored part has it the other way).
            let (e1, e2) = (sub(prim.p[b], prim.p[a]), sub(prim.p[c], prim.p[a]));
            let (du1, dv1) = (prim.uv[b][0] - prim.uv[a][0], prim.uv[b][1] - prim.uv[a][1]);
            let (du2, dv2) = (prim.uv[c][0] - prim.uv[a][0], prim.uv[c][1] - prim.uv[a][1]);
            let det = du1 * dv2 - du2 * dv1;
            let up = if det.abs() < 1e-18 { [0.0; 3] } else { scaled(sub(scaled(e2, du1), scaled(e1, du2)), -1.0 / det) };

            let low_x = pa[0].min(pb[0]).min(pc[0]).floor() as i64;
            let high_x = pa[0].max(pb[0]).max(pc[0]).ceil() as i64;
            let low_y = pa[1].min(pb[1]).min(pc[1]).floor() as i64;
            let high_y = pa[1].max(pb[1]).max(pc[1]).ceil() as i64;
            if ((high_x - low_x) as usize).saturating_mul((high_y - low_y) as usize) > LARGEST_TRIANGLE * width * height {
                stats.outside += 1;
                continue;
            }
            for y in low_y..high_y {
                for x in low_x..high_x {
                    let p = [x as f64 + 0.5, y as f64 + 0.5];
                    let w0 = ((pb[0] - p[0]) * (pc[1] - p[1]) - (pc[0] - p[0]) * (pb[1] - p[1])) / area;
                    let w1 = ((pc[0] - p[0]) * (pa[1] - p[1]) - (pa[0] - p[0]) * (pc[1] - p[1])) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < -1e-6 || w1 < -1e-6 || w2 < -1e-6 {
                        continue;
                    }
                    let (Some(fx), Some(fy)) = (folded(x, width, wrap[0]), folded(y, height, wrap[1])) else { continue };
                    let mix = |values: &dyn Fn(usize) -> V3| -> V3 {
                        let (va, vb, vc) = (values(a), values(b), values(c));
                        [0, 1, 2].map(|k| w0 * va[k] + w1 * vb[k] + w2 * vc[k])
                    };
                    let normal = normalized(mix(&|i| prim.n[i]));
                    let tangent = mix(&|i| [along[i][0] as f64, along[i][1] as f64, along[i][2] as f64]);
                    let tangent = normalized(sub(tangent, scaled(normal, dot(tangent, normal))));
                    let mut across = normalized(cross(normal, tangent));
                    if dot(across, up) < 0.0 {
                        across = scaled(across, -1.0);
                    }
                    let second = other.map_or([0.0; 2], |o| {
                        let uv = o[number];
                        [0, 1].map(|k| w0 * uv[a][k] + w1 * uv[b][k] + w2 * uv[c][k])
                    });
                    stats.covered += 1;
                    visit(fy * width + fx, &Frame { tangent, across, normal }, second);
                }
            }
        }
    }
    stats
}

/// The texture positions of a normal map in the space of the model. The color of a model of the game repeats mirrored (the left half
/// of a body is the right half turned), and a direction in the space of the model cannot be mirrored: the normal map has the whole
/// range of the positions of the material, not one square. Gives the primitives with the positions moved into the square from 0 to 1
/// (the box around the positions of the material becomes the whole picture), and the transform of the unit that reads them back: scale
/// and translation, as the file of the game holds them.
pub fn unfolded(prims: &[&Prim]) -> (Vec<Prim>, [f64; 2], [f64; 2]) {
    let (mut low, mut high) = ([f64::MAX; 2], [f64::MIN; 2]);
    for prim in prims {
        for uv in &prim.uv {
            for k in 0..2 {
                low[k] = low[k].min(uv[k]);
                high[k] = high[k].max(uv[k]);
            }
        }
    }
    let mut scale = [1.0; 2];
    let mut translation = [0.0; 2];
    for k in 0..2 {
        if high[k] < low[k] {
            continue;
        }
        translation[k] = low[k];
        scale[k] = 1.0 / (high[k] - low[k]).max(1.0 / LARGEST_SIDE as f64);
    }
    let moved = prims
        .iter()
        .map(|prim| {
            let mut copy = (*prim).clone();
            for uv in &mut copy.uv {
                *uv = [0, 1].map(|k| scale[k] * (uv[k] - translation[k]));
            }
            copy
        })
        .collect();
    (moved, scale, translation)
}

/// The size of the normal map of a material: the pixels of the picture of the file that its texture positions cover, as powers of two,
/// at most `LARGEST_SIDE` along a side. A small part (a mouth) gets a small picture: the memory of the textures of a model is limited,
/// and a picture that is too big for it is made smaller by the conversion, whatever it shows.
pub fn output_size(width: usize, height: usize, scale: [f64; 2]) -> (usize, usize) {
    let side = |n: usize, s: f64| ((n as f64 / s).ceil() as usize).next_power_of_two().clamp(8, LARGEST_SIDE);
    (side(width, scale[0]), side(height, scale[1]))
}

/// Fills the pixels that no triangle covers, over a few rows, with the pixels next to them: the game blends the pixels of a picture, and
/// the edge of a part would show a line otherwise.
fn spread(rgba: &mut [u8], covered: &mut [bool], width: usize, height: usize, rounds: usize) {
    for _ in 0..rounds {
        let before = rgba.to_vec();
        let known = covered.to_vec();
        for y in 0..height {
            for x in 0..width {
                if known[y * width + x] {
                    continue;
                }
                let neighbours = [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)];
                if let Some(&(nx, ny)) = neighbours.iter().find(|&&(nx, ny)| nx < width && ny < height && known[ny * width + nx]) {
                    let from = (ny * width + nx) * 4;
                    rgba[(y * width + x) * 4..(y * width + x) * 4 + 4].copy_from_slice(&before[from..from + 4]);
                    covered[y * width + x] = true;
                }
            }
        }
    }
}

/// A normal map along the surface becomes a normal map in the space of the model.
///
/// `moved` are the primitives with the texture positions of `unfolded` (the layout of the picture that comes out), `original` gives the
/// texture positions of the file for each vertex of each primitive: the picture of the file is read there, and repeats as `wrap`
/// says (`width` x `height` pixels). The picture that comes out is `size` pixels.
pub fn to_model_space(moved: &[&Prim], original: &[&[[f64; 2]]], wrap: [u8; 2], rgba: &[u8], width: usize, height: usize, size: (usize, usize)) -> (Vec<u8>, usize, usize, Report) {
    let source = rgba;
    let (w, h) = size;
    let mut out = vec![128u8; w * h * 4];
    for pixel in out.chunks_exact_mut(4) {
        pixel[3] = 255;
    }
    let mut directions: Vec<Option<V3>> = vec![None; w * h];
    let mut conflicts = 0usize;
    let (source_w, source_h) = (width, height);
    let place = |c: f64, n: usize, wrap: u8| -> usize {
        let i = (c * n as f64).floor() as i64;
        folded(i, n, wrap).unwrap_or_else(|| i.clamp(0, n as i64 - 1) as usize)
    };
    let stats = walk(moved, Some(original), w, h, [0, 0], |at, frame, uv| {
        let from = (place(uv[1], source_h, wrap[1]) * source_w + place(uv[0], source_w, wrap[0])) * 4;
        let held = [0, 1, 2].map(|k| source[from + k] as f64 / 255.0 * 2.0 - 1.0);
        let along = normalized(held);
        let direction = normalized([0, 1, 2].map(|k| frame.tangent[k] * along[0] + frame.across[k] * along[1] + frame.normal[k] * along[2]));
        match directions[at] {
            Some(first) => {
                if dot(first, direction) < SAME_DIRECTION {
                    conflicts += 1;
                }
            }
            None => {
                directions[at] = Some(direction);
                for k in 0..3 {
                    out[at * 4 + k] = ((direction[k] * HELD_LENGTH * 0.5 + 0.5) * 255.0).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    });
    let mut covered: Vec<bool> = directions.iter().map(|d| d.is_some()).collect();
    let texels = covered.iter().filter(|&&c| c).count();
    spread(&mut out, &mut covered, w, h, 4);
    (out, w, h, Report { walk: stats, texels, conflicts })
}

/// The opposite: a normal map in the space of the model becomes a normal map along the surface, for the programs that read glTF files.
///
/// The picture that comes out is `width` x `height` pixels, drawn over the texture positions of `prims` (the ones of the color, that
/// repeat as `wrap` says). `other` gives, for each vertex of each primitive, the position in the normal map of the model, which
/// repeats as `other_wrap` says (`rgba` is `map_width` x `map_height` pixels).
#[allow(clippy::too_many_arguments)]
pub fn to_surface_space(prims: &[&Prim], other: &[&[[f64; 2]]], wrap: [u8; 2], rgba: &[u8], map_width: usize, map_height: usize, other_wrap: [u8; 2], width: usize, height: usize) -> Vec<u8> {
    let mut out = vec![0u8; width * height * 4];
    for pixel in out.chunks_exact_mut(4) {
        pixel.copy_from_slice(&[128, 128, 255, 255]);
    }
    let mut covered = vec![false; width * height];
    walk(prims, Some(other), width, height, wrap, |at, frame, uv| {
        if covered[at] {
            return;
        }
        let (Some(x), Some(y)) = (folded((uv[0] * map_width as f64).floor() as i64, map_width, other_wrap[0]), folded((uv[1] * map_height as f64).floor() as i64, map_height, other_wrap[1])) else { return };
        let held = [0, 1, 2].map(|k| rgba[(y * map_width + x) * 4 + k] as f64 / 255.0 * 2.0 - 1.0);
        // A pixel with no direction (the picture is grey there) stays flat.
        if dot(held, held).sqrt() < 0.05 {
            return;
        }
        let direction = normalized(held);
        let along = [dot(direction, frame.tangent), dot(direction, frame.across), dot(direction, frame.normal)];
        covered[at] = true;
        for k in 0..3 {
            out[at * 4 + k] = ((along[k] * 0.5 + 0.5) * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    });
    spread(&mut out, &mut covered, width, height, 4);
    out
}

/// A problem that the user can fix, or a doubt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    /// True when the conversion must stop: the result would be wrong.
    pub is_error: bool,
    pub message: String,
}

/// The primitive of a file as the triangles of one material, in the units of the game.
pub fn prim_of(primitive: &crate::gltf::Primitive, scale: f64) -> Prim {
    Prim {
        p: primitive.positions.iter().map(|v| [v[0] as f64 * scale, v[1] as f64 * scale, v[2] as f64 * scale]).collect(),
        n: primitive.normals.iter().map(|v| [v[0] as f64, v[1] as f64, v[2] as f64]).collect(),
        uv: primitive.uvs.iter().map(|v| [v[0] as f64, v[1] as f64]).collect(),
        jw: Vec::new(),
        tris: primitive.indices.chunks_exact(3).map(|t| [t[0] as usize, t[1] as usize, t[2] as usize]).collect(),
    }
}

/// What can go wrong with the normal maps of a file, before the conversion. Nothing is written.
pub fn check(source: &Source) -> Vec<Issue> {
    let mut issues = Vec::new();
    for (place, material) in source.materials.iter().enumerate() {
        let Some(image) = material.normal_image.and_then(|i| source.images.get(i)) else { continue };
        let name = &material.name;
        let power = |n: usize| n.is_power_of_two();
        if !power(image.width) || !power(image.height) {
            issues.push(Issue { is_error: true, message: format!("The normal map of the material \"{name}\" is {} x {} pixels. The game needs sides that are powers of two (256 x 256, for example).", image.width, image.height) });
            continue;
        }
        if image.width > LARGEST_SIDE || image.height > LARGEST_SIDE {
            issues.push(Issue { is_error: false, message: format!("The normal map of the material \"{name}\" is {} x {} pixels: the game reads {LARGEST_SIDE} x {LARGEST_SIDE} at most, so it is made smaller.", image.width, image.height) });
        }
        // The color picture and the normal map must be drawn on the same texture coordinates: the glTF file has one set.
        let prims: Vec<Prim> = source.primitives.iter().filter(|p| p.material == place).map(|p| prim_of(p, 1.0)).collect();
        if prims.is_empty() {
            continue;
        }
        if prims.iter().any(|p| p.uv.len() != p.p.len()) {
            issues.push(Issue { is_error: true, message: format!("The material \"{name}\" has a normal map but its mesh has no texture coordinates.") });
            continue;
        }
        let refs: Vec<&Prim> = prims.iter().collect();
        // A normal map along the surface is mostly blue: a color picture, or a map in the space of the model, is not.
        let blue = image.rgba.chunks_exact(4).filter(|p| p[2] >= 128).count() as f64 / (image.rgba.len() / 4).max(1) as f64;
        if blue < BLUE_SHARE {
            issues.push(Issue { is_error: true, message: format!("The picture that the material \"{name}\" uses as a normal map is not blue enough to be one ({:.0}% of its pixels have a blue above the middle). Use a normal map along the surface (\"Tangent\" in the bake of Blender), saved as a \"Non-Color\" picture.", blue * 100.0) });
            continue;
        }
        let (moved, scale, _) = unfolded(&refs);
        let moved_refs: Vec<&Prim> = moved.iter().collect();
        let originals: Vec<&[[f64; 2]]> = prims.iter().map(|p| p.uv.as_slice()).collect();
        let (_, _, _, report) = to_model_space(&moved_refs, &originals, material.wrap, &image.rgba, image.width, image.height, output_size(image.width, image.height, scale));
        if report.texels == 0 {
            issues.push(Issue { is_error: true, message: format!("The normal map of the material \"{name}\" does not touch any triangle: its texture coordinates are outside of the picture, or have no area.") });
            continue;
        }
        if report.walk.flat > 0 {
            issues.push(Issue { is_error: false, message: format!("The material \"{name}\" has {} triangle(s) whose texture coordinates have no area: they get no relief. Unwrap them again.", report.walk.flat) });
        }
        if report.walk.outside > 0 {
            issues.push(Issue { is_error: false, message: format!("The material \"{name}\" has {} triangle(s) with texture coordinates outside of the picture: they get no relief. Keep every part inside the square from 0 to 1.", report.walk.outside) });
        }
        if report.conflict_share() > CONFLICT_SHARE {
            issues.push(Issue { is_error: false, message: format!("The material \"{name}\": {:.0}% of the picture is shared by parts that need a different relief (mirrored or stacked texture coordinates). The game keeps one direction on each pixel, so one of the parts shows the wrong relief. Unwrap the parts apart, with no mirror.", report.conflict_share() * 100.0) });
        }
    }
    issues
}

#[cfg(test)]
mod test {
    use super::*;

    /// A square of two triangles that faces +Z, with the texture coordinates of a whole picture.
    fn square(mirror: bool) -> Prim {
        let (left, right) = if mirror { (1.0, 0.0) } else { (0.0, 1.0) };
        Prim {
            p: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]],
            n: vec![[0.0, 0.0, 1.0]; 4],
            // The bottom of the square is the bottom of the picture: v = 1.
            uv: vec![[left, 1.0], [right, 1.0], [right, 0.0], [left, 0.0]],
            jw: Vec::new(),
            tris: vec![[0, 1, 2], [0, 2, 3]],
        }
    }

    fn picture(width: usize, height: usize, color: [u8; 4]) -> Vec<u8> {
        std::iter::repeat(color).take(width * height).flatten().collect()
    }

    fn at(rgba: &[u8], width: usize, x: usize, y: usize) -> [u8; 3] {
        let i = (y * width + x) * 4;
        [rgba[i], rgba[i + 1], rgba[i + 2]]
    }

    #[test]
    fn a_flat_normal_map_gives_the_normal_of_the_surface_at_half_its_length() {
        let prim = square(false);
        let (out, w, h, report) = to_model_space(&[&prim], &[&prim.uv], [2, 2], &picture(16, 16, [128, 128, 255, 255]), 16, 16, (16, 16));
        assert_eq!((w, h, report.conflicts), (16, 16, 0));
        // The direction (0, 0, 1) at half its length: 0.5 * 0.5 + 0.5 = 0.75 of the blue, the middle for the others.
        let [r, g, b] = at(&out, 16, 8, 8);
        assert!((r as i32 - 128).abs() <= 1 && (g as i32 - 128).abs() <= 1 && (b as i32 - 191).abs() <= 1, "{r} {g} {b}");
    }

    #[test]
    fn the_red_channel_goes_along_the_first_texture_coordinate_and_the_green_channel_up_the_picture() {
        let prim = square(false);
        // A direction tilted to the right (red high) and up (green high).
        let (out, ..) = to_model_space(&[&prim], &[&prim.uv], [2, 2], &picture(16, 16, [255, 255, 128, 255]), 16, 16, (16, 16));
        let [r, g, _] = at(&out, 16, 8, 8);
        // The right of the square is +x and the top of the picture is +y.
        assert!(r > 150 && g > 150, "{r} {g}");
    }

    #[test]
    fn a_mirrored_part_keeps_the_relief_of_the_picture_on_its_own_side() {
        let (plain, turned) = (square(false), square(true));
        let flat = to_model_space(&[&plain], &[&plain.uv], [2, 2], &picture(16, 16, [255, 128, 200, 255]), 16, 16, (16, 16)).0;
        let mirrored = to_model_space(&[&turned], &[&turned.uv], [2, 2], &picture(16, 16, [255, 128, 200, 255]), 16, 16, (16, 16)).0;
        let (a, b) = (at(&flat, 16, 8, 8), at(&mirrored, 16, 8, 8));
        // Red goes along the first texture coordinate, which points the other way in the mirrored part.
        assert!(a[0] > 128 && b[0] < 128, "{a:?} {b:?}");
    }

    #[test]
    fn the_two_ways_give_the_picture_back() {
        let prim = square(false);
        let size = 32;
        let original: Vec<u8> = (0..size * size).flat_map(|i| [((i * 5) % 90 + 90) as u8, ((i * 3) % 60 + 100) as u8, 220, 255]).collect();
        let (model, w, h, _) = to_model_space(&[&prim], &[&prim.uv], [2, 2], &original, size, size, (size, size));
        let back = to_surface_space(&[&prim], &[&prim.uv], [2, 2], &model, w, h, [2, 2], w, h);
        for y in 2..size - 2 {
            for x in 2..size - 2 {
                let (a, b) = (at(&original, size, x, y), at(&back, size, x, y));
                // Normalised: the picture of the file is not exactly of length 1.
                let n = |c: [u8; 3]| normalized(c.map(|v| v as f64 / 255.0 * 2.0 - 1.0));
                assert!(dot(n(a), n(b)) > 0.995, "({x}, {y}): {a:?} {b:?}");
            }
        }
    }

    #[test]
    fn two_parts_on_the_same_pixels_with_other_relief_are_a_conflict() {
        // Two squares one above the other, with the same texture coordinates and a normal on one of them that faces the other way.
        let mut a = square(false);
        let mut b = square(false);
        b.n = vec![[0.0, 0.0, -1.0]; 4];
        b.tris = vec![[0, 2, 1], [0, 3, 2]];
        a.jw = Vec::new();
        let (_, _, _, report) = to_model_space(&[&a, &b], &[&a.uv, &b.uv], [2, 2], &picture(16, 16, [128, 128, 255, 255]), 16, 16, (16, 16));
        assert!(report.conflict_share() > 0.5, "{report:?}");
    }

    #[test]
    fn a_triangle_with_no_area_and_one_outside_are_counted() {
        let mut prim = square(false);
        prim.uv[3] = [0.0, 0.0];
        prim.uv[2] = [0.0, 0.0];
        prim.uv[1] = [0.0, 0.0];
        let (_, _, _, report) = to_model_space(&[&prim], &[&prim.uv], [2, 2], &picture(16, 16, [128, 128, 255, 255]), 16, 16, (16, 16));
        assert_eq!(report.walk.flat, 2);
        let mut outside = square(false);
        outside.uv[2] = [1.5, 0.0];
        let (_, _, _, report) = to_model_space(&[&outside], &[&outside.uv], [2, 2], &picture(16, 16, [128, 128, 255, 255]), 16, 16, (16, 16));
        assert!(report.walk.outside > 0);
    }
}
