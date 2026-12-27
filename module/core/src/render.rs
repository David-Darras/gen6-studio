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

//! A small drawing of a model on the processor: no graphics card is needed.
//!
//! The model is drawn in the pose of its file, from a point of view that turns around it. The pictures of the model
//! paint its triangles. Each triangle has a light that comes from the point of view, and a part that is dark when
//! it turns away. The models face the +z axis, so the default point of view is in front of them. The result is a list of pixels (RGBA) that a window can show.

use crate::model::{Model, Texture};
use std::collections::HashMap;

/// Where the model is seen from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// The turn around the vertical axis, in radians.
    pub yaw: f32,
    /// The turn up and down, in radians.
    pub pitch: f32,
    /// 1 shows the whole model. More shows it bigger.
    pub zoom: f32,
    /// True to draw a dark line around the model and where a part of the model passes in front of another one.
    pub outline: bool,
    /// True to look from inside the model, with perspective (a place of a battle): the point of view stands in the middle of the
    /// model, a little above its lowest point, and turns with `yaw` and `pitch`. `zoom` narrows the field of view.
    pub inside: bool,
}

impl Default for Camera {
    fn default() -> Self {
        Camera { yaw: std::f32::consts::PI - 0.55, pitch: 0.15, zoom: 1.0, outline: true, inside: false }
    }
}

/// The centre and the radius of the smallest sphere (about) that holds all the vertices of a model.
pub fn bounds(model: &Model) -> ([f32; 3], f32) {
    let mut low = [f32::MAX; 3];
    let mut high = [f32::MIN; 3];
    for mesh in model.meshes.iter().filter(|mesh| !mesh.hidden) {
        for vertex in &mesh.vertices {
            for axis in 0..3 {
                low[axis] = low[axis].min(vertex.position[axis]);
                high[axis] = high[axis].max(vertex.position[axis]);
            }
        }
    }
    if low[0] > high[0] {
        return ([0.0; 3], 1.0);
    }
    let centre = [(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0, (low[2] + high[2]) / 2.0];
    let radius = ((high[0] - low[0]).powi(2) + (high[1] - low[1]).powi(2) + (high[2] - low[2]).powi(2)).sqrt() / 2.0;
    (centre, radius.max(1e-3))
}

/// The tilt of the point of view that a frame leaves room for, in radians.
const FRAME_PITCH: f32 = 0.35;

/// The frame of the picture of some models (the same model in several poses): the centre of their box, and the size that the
/// picture shows around it. The size is the tightest one from every side: the models fill the picture, and they stay in it
/// when the point of view turns around them, tilted by up to `FRAME_PITCH`.
pub fn frame_of(models: &[Model]) -> ([f32; 3], f32) {
    let vertices = || models.iter().flat_map(|model| &model.meshes).filter(|mesh| !mesh.hidden).flat_map(|mesh| &mesh.vertices);
    let mut low = [f32::MAX; 3];
    let mut high = [f32::MIN; 3];
    for vertex in vertices() {
        for axis in 0..3 {
            low[axis] = low[axis].min(vertex.position[axis]);
            high[axis] = high[axis].max(vertex.position[axis]);
        }
    }
    if low[0] > high[0] {
        return ([0.0; 3], 1.0);
    }
    let centre: [f32; 3] = std::array::from_fn(|axis| (low[axis] + high[axis]) / 2.0);
    let (sin, cos) = FRAME_PITCH.sin_cos();
    // A vertex goes around the vertical axis at the distance `around`: on the screen it is at most that far to a side, and that
    // far up or down once the tilt is added to its height.
    let size = vertices().fold(0.0f32, |size, vertex| {
        let around = (vertex.position[0] - centre[0]).hypot(vertex.position[2] - centre[2]);
        let height = (vertex.position[1] - centre[1]).abs();
        size.max(around).max(height * cos + around * sin)
    });
    (centre, size.max(1e-3))
}

/// A picture of a model with `width` × `height` pixels, on a transparent background.
///
/// `textures` are the pictures that the materials ask for by name. A material whose picture is missing is grey.
/// The model is drawn two times bigger, then each pixel takes the mean of four: the edges are smooth.
pub fn render(model: &Model, textures: &HashMap<String, Texture>, camera: &Camera, width: usize, height: usize) -> Vec<u8> {
    // From inside a place, the point of view comes from the sphere around the place.
    let frame = if camera.inside { bounds(model) } else { frame_of(std::slice::from_ref(model)) };
    render_framed(model, textures, camera, frame, width, height)
}

/// The same, with the frame that the picture shows given (`frame_of`): a model that moves keeps the same place and size.
pub fn render_framed(model: &Model, textures: &HashMap<String, Texture>, camera: &Camera, frame: ([f32; 3], f32), width: usize, height: usize) -> Vec<u8> {
    render_framed_at(model, textures, camera, frame, width, height, 2)
}

/// The same, drawn `factor` times bigger before the pixels take the mean: 2 smooths the edges, 1 is four times faster.
pub fn render_framed_at(model: &Model, textures: &HashMap<String, Texture>, camera: &Camera, frame: ([f32; 3], f32), width: usize, height: usize, factor: usize) -> Vec<u8> {
    let factor = if factor <= 1 { 1 } else { 2 };
    let (wide, high, line) = (width * factor, height * factor, OUTLINE_PIXELS as usize * factor);
    let pixels = if camera.outline && !has_chip_materials(model) {
        lined(model, textures, camera, frame, wide, high, line)
    } else {
        draw(model, textures, camera, frame, wide, high, line, false)
    };
    if factor == 1 {
        return pixels;
    }
    half_size(&pixels, width, height)
}

/// A model that is not a Pokémon (a trainer, a character, clothes) with the line of the Pokémon around it: the colors
/// are drawn without a line, then the line of each pixel goes over them.
fn lined(model: &Model, textures: &HashMap<String, Texture>, camera: &Camera, frame: ([f32; 3], f32), width: usize, height: usize, line: usize) -> Vec<u8> {
    let mut pixels = draw(model, textures, &Camera { outline: false, ..*camera }, frame, width, height, line, false);
    // Each pixel of this picture holds the part of its color that stays under the line.
    let light = draw(model, textures, camera, frame, width, height, line, true);
    for (pixel, light) in pixels.chunks_exact_mut(4).zip(light.chunks_exact(4)) {
        let light = f32::from(light[0]) / 255.0;
        if light >= 1.0 {
            continue;
        }
        let before = f32::from(pixel[3]) / 255.0;
        let after = 1.0 - (1.0 - before) * light;
        for value in &mut pixel[..3] {
            *value = (f32::from(*value) * before * light / after.max(1e-3)).min(255.0) as u8;
        }
        pixel[3] = (after * 255.0).round() as u8;
    }
    pixels
}

/// A picture two times smaller: each pixel is the mean of four.
fn half_size(big: &[u8], width: usize, height: usize) -> Vec<u8> {
    let mut pixels = vec![0u8; width * height * 4];
    for y in 0..height {
        for x in 0..width {
            // The mean of the four pixels. The colors count with their opacity: a clear pixel
            // does not darken the edge of the model.
            let mut color = [0u32; 3];
            let mut alpha = 0u32;
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let at = ((y * 2 + dy) * width * 2 + x * 2 + dx) * 4;
                let a = big[at + 3] as u32;
                alpha += a;
                for channel in 0..3 {
                    color[channel] += big[at + channel] as u32 * a;
                }
            }
            let at = (y * width + x) * 4;
            if alpha > 0 {
                for channel in 0..3 {
                    pixels[at + channel] = (color[channel] / alpha) as u8;
                }
            }
            pixels[at + 3] = (alpha / 4) as u8;
        }
    }
    pixels
}

/// Draws each mesh in the colors of the picture of its material, read at the nearest pixel: no light, no mix of the
/// pictures, no relief. It is for pictures whose colors are values (the touch zones), where a mix of two pixels says
/// something else. The pictures cover the model as the texture positions of the mesh say, without the transform of the
/// material. A mesh whose material has no picture in `textures` is not drawn, nor a pixel with no opacity.
pub fn render_flat(model: &Model, textures: &HashMap<String, Texture>, camera: &Camera, frame: ([f32; 3], f32), width: usize, height: usize) -> Vec<u8> {
    let (big_width, big_height) = (width * 2, height * 2);
    let mut pixels = vec![0u8; big_width * big_height * 4];
    let mut depth = vec![f32::MAX; big_width * big_height];
    let (centre, radius) = frame;
    let scale = big_width.min(big_height) as f32 * 0.46 / radius * camera.zoom;
    let (sin_yaw, cos_yaw) = camera.yaw.sin_cos();
    let (sin_pitch, cos_pitch) = camera.pitch.sin_cos();
    let screen_of = |p: [f32; 3]| -> [f32; 3] {
        let (x, y, z) = (p[0] - centre[0], p[1] - centre[1], p[2] - centre[2]);
        let (x, z) = (x * cos_yaw + z * sin_yaw, -x * sin_yaw + z * cos_yaw);
        let (y, z) = (y * cos_pitch - z * sin_pitch, y * sin_pitch + z * cos_pitch);
        [big_width as f32 / 2.0 - x * scale, big_height as f32 / 2.0 - y * scale, z]
    };
    let mut meshes: Vec<_> = model.meshes.iter().filter(|mesh| !mesh.hidden).collect();
    meshes.sort_by_key(|mesh| mesh.order);
    for mesh in meshes {
        let Some(material) = model.materials.get(mesh.material) else { continue };
        let Some(texture) = textures.get(&material.texture) else { continue };
        let points: Vec<[f32; 3]> = mesh.vertices.iter().map(|v| screen_of(v.position)).collect();
        for triangle in &mesh.triangles {
            let corners = triangle.map(|k| k as usize);
            if corners.iter().any(|&k| k >= points.len()) {
                continue;
            }
            let [a, b, c] = corners.map(|k| points[k]);
            let area = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
            if area.abs() < 1e-6 {
                continue;
            }
            let low = |axis: usize| a[axis].min(b[axis]).min(c[axis]).floor().max(0.0) as usize;
            let high = |axis: usize, side: usize| a[axis].max(b[axis]).max(c[axis]).ceil().max(0.0).min(side as f32 - 1.0) as usize;
            for y in low(1)..=high(1, big_height) {
                for x in low(0)..=high(0, big_width) {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let w0 = ((b[0] - px) * (c[1] - py) - (c[0] - px) * (b[1] - py)) / area;
                    let w1 = ((c[0] - px) * (a[1] - py) - (a[0] - px) * (c[1] - py)) / area;
                    let weights = [w0, w1, 1.0 - w0 - w1];
                    if weights.iter().any(|&w| w < 0.0) {
                        continue;
                    }
                    let z = weights[0] * a[2] + weights[1] * b[2] + weights[2] * c[2];
                    let at = y * big_width + x;
                    // Equal depths too: a part laid on the body (an iris on its eye) comes after it.
                    if z > depth[at] {
                        continue;
                    }
                    let uv: [f32; 2] = std::array::from_fn(|k| (0..3).map(|corner| weights[corner] * mesh.vertices[corners[corner]].uv[k]).sum());
                    let color = sample_wrapped(texture, uv[0], uv[1], [2, 2]);
                    if color[3] < 128 {
                        continue;
                    }
                    depth[at] = z;
                    pixels[at * 4..at * 4 + 4].copy_from_slice(&[color[0], color[1], color[2], 255]);
                }
            }
        }
    }
    half_size(&pixels, width, height)
}

/// Where a point of the model is in a square picture of `size` pixels (a point of view outside the model). `frame` is the one that the
/// picture was drawn with.
pub fn project(camera: &Camera, frame: ([f32; 3], f32), size: usize, point: [f32; 3]) -> [f32; 2] {
    let (centre, radius) = frame;
    let scale = size as f32 * 0.46 / radius * camera.zoom;
    let (sin_yaw, cos_yaw) = camera.yaw.sin_cos();
    let (sin_pitch, cos_pitch) = camera.pitch.sin_cos();
    let (x, y, z) = (point[0] - centre[0], point[1] - centre[1], point[2] - centre[2]);
    let (x, z) = (x * cos_yaw + z * sin_yaw, -x * sin_yaw + z * cos_yaw);
    let y = y * cos_pitch - z * sin_pitch;
    [size as f32 / 2.0 - x * scale, size as f32 / 2.0 - y * scale]
}

/// Draws the edges of a box (the lowest and the highest corner) over a picture of `size` pixels, in `color`.
pub fn draw_box(pixels: &mut [u8], size: usize, camera: &Camera, frame: ([f32; 3], f32), low: [f32; 3], high: [f32; 3], color: [u8; 3]) {
    let corner = |k: usize| [if k & 1 == 0 { low[0] } else { high[0] }, if k & 2 == 0 { low[1] } else { high[1] }, if k & 4 == 0 { low[2] } else { high[2] }];
    for a in 0..8usize {
        for bit in [1usize, 2, 4] {
            let b = a | bit;
            if b == a {
                continue;
            }
            draw_line(pixels, size, project(camera, frame, size, corner(a)), project(camera, frame, size, corner(b)), color);
        }
    }
}

/// Draws the bones of a skeleton over a picture of `size` pixels: a line from each bone to its parent bone, and a point at
/// each bone. `places` are the places of the bones in the space of the model, `parents` their parent bones.
pub fn draw_skeleton(pixels: &mut [u8], size: usize, camera: &Camera, frame: ([f32; 3], f32), places: &[[f32; 3]], parents: &[Option<usize>]) {
    let screen: Vec<[f32; 2]> = places.iter().map(|&place| project(camera, frame, size, place)).collect();
    for (&to, parent) in screen.iter().zip(parents) {
        if let Some(&from) = parent.and_then(|p| screen.get(p)) {
            draw_line(pixels, size, from, to, [25, 25, 35]);
        }
    }
    // The points go over all the lines.
    for &[x, y] in &screen {
        for dy in -2..=2i32 {
            for dx in -2..=2i32 {
                if dx.abs() + dy.abs() < 4 {
                    set_pixel(pixels, size, x as i32 + dx, y as i32 + dy, [255, 140, 0]);
                }
            }
        }
    }
}

/// A line of two pixels of width.
fn draw_line(pixels: &mut [u8], size: usize, from: [f32; 2], to: [f32; 2], color: [u8; 3]) {
    let steps = ((to[0] - from[0]).abs().max((to[1] - from[1]).abs()).ceil() as usize).min(size * 4).max(1);
    for step in 0..=steps {
        let t = step as f32 / steps as f32;
        let (x, y) = (from[0] + (to[0] - from[0]) * t, from[1] + (to[1] - from[1]) * t);
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            set_pixel(pixels, size, x as i32 + dx, y as i32 + dy, color);
        }
    }
}

fn set_pixel(pixels: &mut [u8], size: usize, x: i32, y: i32, color: [u8; 3]) {
    if x >= 0 && y >= 0 && (x as usize) < size && (y as usize) < size {
        let at = (y as usize * size + x as usize) * 4;
        pixels[at..at + 3].copy_from_slice(&color);
        pixels[at + 3] = 255;
    }
}

/// The drawing itself, one ray of light, no smoothing.
/// The width of the outline in the final picture, in pixels. The picture that is drawn bigger has a wider outline, so the
/// width does not change with the smoothing.
const OUTLINE_PIXELS: f32 = 3.0;
/// The rows of pixels of the upper screen of the console.
const SCREEN_ROWS: f32 = 240.0;

fn draw(model: &Model, textures: &HashMap<String, Texture>, camera: &Camera, frame: ([f32; 3], f32), width: usize, height: usize, outline_width: usize, line_only: bool) -> Vec<u8> {
    let mut pixels = vec![0u8; width * height * 4];
    let mut depth = vec![f32::MAX; width * height];
    let (centre, radius) = frame;
    let scale = width.min(height) as f32 * 0.46 / radius * camera.zoom;
    let (sin_yaw, cos_yaw) = camera.yaw.sin_cos();
    let (sin_pitch, cos_pitch) = camera.pitch.sin_cos();
    // The point of view turns around the model: the model turns the other way. First around the vertical axis,
    // then around the horizontal one. The z axis of the turned model points away from the point of view, so the x axis of the
    // screen goes against the turned x axis, and the y axis of the screen goes down.
    let turn = |p: [f32; 3]| -> [f32; 3] {
        let (x, y, z) = (p[0] - centre[0], p[1] - centre[1], p[2] - centre[2]);
        let (x, z) = (x * cos_yaw + z * sin_yaw, -x * sin_yaw + z * cos_yaw);
        let (y, z) = (y * cos_pitch - z * sin_pitch, y * sin_pitch + z * cos_pitch);
        [x, y, z]
    };
    // Inside: the point of view is in the middle of the model, at 12% of the radius above its lowest point. The positions are
    // relative to it, and the picture has perspective: a field of view of 70 degrees, narrower with the zoom.
    let lowest = model.meshes.iter().filter(|mesh| !mesh.hidden).flat_map(|mesh| mesh.vertices.iter()).map(|v| v.position[1]).fold(f32::MAX, f32::min);
    let eye = [centre[0], lowest.min(centre[1]) + radius * 0.12, centre[2]];
    let focal = (width.min(height) as f32 / 2.0) / (35f32.to_radians().tan()) * camera.zoom;
    let near = radius * 0.002;
    let turn_inside = |p: [f32; 3]| -> [f32; 3] {
        let (x, y, z) = (p[0] - eye[0], p[1] - eye[1], p[2] - eye[2]);
        let (x, z) = (x * cos_yaw + z * sin_yaw, -x * sin_yaw + z * cos_yaw);
        let (y, z) = (y * cos_pitch - z * sin_pitch, y * sin_pitch + z * cos_pitch);
        [x, y, z]
    };
    let turn_direction = |n: [f32; 3]| -> [f32; 3] {
        let (x, z) = (n[0] * cos_yaw + n[2] * sin_yaw, -n[0] * sin_yaw + n[2] * cos_yaw);
        let (y, z) = (n[1] * cos_pitch - z * sin_pitch, n[1] * sin_pitch + z * cos_pitch);
        [x, y, z]
    };
    let (half_x, half_y) = (width as f32 / 2.0, height as f32 / 2.0);
    // A Pokémon is drawn as the game draws it: each material says what the graphics chip does for each pixel. The other
    // models (trainers, characters, backgrounds) are drawn the simple way below.
    if line_only || has_chip_materials(model) {
        let place = |p: [f32; 3]| if camera.inside { turn_inside(p) } else { turn(p) };
        let view = View { inside: camera.inside, near, radius, half: [half_x, half_y], scale, focal, outline: camera.outline.then_some(outline_width).filter(|_| !line_only), table_view: !camera.inside, mirrored: false, tint: None, lamps: None, layer: None };
        let mut pixels = vec![crate::gpu::Pixel::EMPTY; width * height];
        draw_chip(model, textures, &view, &place, &turn_direction, width, height, &mut pixels);
        if line_only {
            let light = body_outline_light(&pixels, width, (outline_width * 2 / 3).max(2));
            return light.iter().flat_map(|&light| [(light * 255.0).round() as u8; 4]).collect();
        }
        return rgba_of(&pixels);
    }
    // The meshes that mix their pictures with several steps (the iris of the eyes, the flames, the gas) are drawn after
    // the others, and are blended with what is behind them.
    let draw_pass = |pass: usize, first: usize, pixels: &mut [u8], depth: &mut [f32]| {
    let last = first + depth.len() / width;
    for mesh in &model.meshes {
        let material = model.materials.get(mesh.material);
        let mixed = material.is_some_and(is_mixed);
        let combined = mixed || material.is_some_and(|m| m.unlit && !m.stages.is_empty());
        if mixed != (pass == 1) || mesh.hidden {
            continue;
        }
        let texture = material.and_then(|material| textures.get(&material.texture));
        let state = material.map_or(crate::model::RenderState::default(), |m| m.state);
        // The three pictures of the material, found once for the whole mesh.
        let pictures: [Option<&Texture>; 3] = match material {
            Some(material) => std::array::from_fn(|k| textures.get(&material.units[k].texture)),
            None => [None; 3],
        };
        // The iris: the eye that lies under it. The iris is not seen on the skin around the eye.
        let eye_under = match material {
            Some(material) if material.transparent => eye_under(model, textures, mesh),
            _ => None,
        };
        let moved: Vec<([f32; 3], [f32; 3])> = mesh.vertices.iter().map(|v| (if camera.inside { turn_inside(v.position) } else { turn(v.position) }, turn_direction(v.normal))).collect();
        for triangle in &mesh.triangles {
            let corners = triangle.map(|k| k as usize);
            if corners.iter().any(|&k| k >= moved.len()) {
                continue;
            }
            // The pieces of the triangle that are drawn: the corners on the screen, and the place of each corner in the triangle
            // (its weights for the three corners of the mesh). From the outside, the whole triangle. From the inside, the part in
            // front of the point of view, cut in triangles.
            let pieces: Vec<([[f32; 3]; 3], [[f32; 3]; 3])> = if camera.inside {
                let points = corners.map(|k| moved[k].0);
                clip_near(points, near)
                    .into_iter()
                    .map(|(piece, weights)| (piece.map(|q| [half_x - q[0] * focal / q[2], half_y - q[1] * focal / q[2], q[2]]), weights))
                    .collect()
            } else {
                vec![(corners.map(|k| [half_x - moved[k].0[0] * scale, half_y - moved[k].0[1] * scale, moved[k].0[2]]), [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]])]
            };
            for (screen, weights) in pieces {
            let area = (screen[1][0] - screen[0][0]) * (screen[2][1] - screen[0][1]) - (screen[2][0] - screen[0][0]) * (screen[1][1] - screen[0][1]);
            if area.abs() < 1e-6 {
                continue;
            }
            // The faces that the material does not draw. A face that turns its front to the point of view has a negative area
            // (the y axis of the screen goes down).
            match state.cull {
                0 if area < 0.0 => continue,
                1 if area > 0.0 => continue,
                _ => {}
            }
            let min_x = screen.iter().map(|p| p[0]).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
            let max_x = (screen.iter().map(|p| p[0]).fold(f32::MIN, f32::max).ceil().min(width as f32 - 1.0)).max(0.0) as usize;
            let min_y = screen.iter().map(|p| p[1]).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
            let max_y = (screen.iter().map(|p| p[1]).fold(f32::MIN, f32::max).ceil().min(height as f32 - 1.0)).max(0.0) as usize;
            for y in min_y.max(first)..=max_y.min(last - 1) {
                for x in min_x..=max_x {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let s0 = ((screen[1][0] - px) * (screen[2][1] - py) - (screen[2][0] - px) * (screen[1][1] - py)) / area;
                    let s1 = ((screen[2][0] - px) * (screen[0][1] - py) - (screen[0][0] - px) * (screen[2][1] - py)) / area;
                    let s2 = 1.0 - s0 - s1;
                    if s0 < 0.0 || s1 < 0.0 || s2 < 0.0 {
                        continue;
                    }
                    // With perspective, the weights on the screen are not the weights in the triangle: they are divided by the
                    // depth of each corner.
                    let (piece_weights, z) = if camera.inside {
                        let q = [s0 / screen[0][2], s1 / screen[1][2], s2 / screen[2][2]];
                        let sum = q[0] + q[1] + q[2];
                        ([q[0] / sum, q[1] / sum, q[2] / sum], 1.0 / sum)
                    } else {
                        ([s0, s1, s2], s0 * screen[0][2] + s1 * screen[1][2] + s2 * screen[2][2])
                    };
                    let w0 = piece_weights[0] * weights[0][0] + piece_weights[1] * weights[1][0] + piece_weights[2] * weights[2][0];
                    let w1 = piece_weights[0] * weights[0][1] + piece_weights[1] * weights[1][1] + piece_weights[2] * weights[2][1];
                    let w2 = piece_weights[0] * weights[0][2] + piece_weights[1] * weights[1][2] + piece_weights[2] * weights[2][2];
                    let place = (y - first) * width + x;
                    if !depth_passes(state.depth_test, z, depth[place]) {
                        continue;
                    }
                    let uv = |axis: usize| w0 * mesh.vertices[corners[0]].uv[axis] + w1 * mesh.vertices[corners[1]].uv[axis] + w2 * mesh.vertices[corners[2]].uv[axis];
                    // The light comes from the point of view (the z axis of the screen points away from it).
                    let normal: [f32; 3] = std::array::from_fn(|axis| w0 * moved[corners[0]].1[axis] + w1 * moved[corners[1]].1[axis] + w2 * moved[corners[2]].1[axis]);
                    let length = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt().max(1e-6);
                    let light = 0.45 + 0.55 * (-normal[2] / length).abs();
                    if combined {
                        let Some(material) = material else { continue };
                        let primary: [f32; 4] = std::array::from_fn(|k| (w0 * mesh.vertices[corners[0]].color[k] as f32 + w1 * mesh.vertices[corners[1]].color[k] as f32 + w2 * mesh.vertices[corners[2]].color[k] as f32) / 255.0);
                        let mut color = combine(material, &pictures, [uv(0), uv(1)], light, primary);
                        if eye_under.as_ref().is_some_and(|eye| outside_eye(eye, [uv(0), uv(1)])) {
                            color[3] = 0.0;
                        }
                        // The test of the opacity of the material, else a pixel that is nearly clear is not drawn.
                        match state.alpha_test {
                            Some((function, reference)) => {
                                if !depth_passes(function, (color[3] * 255.0).round(), reference as f32) {
                                    continue;
                                }
                            }
                            None if color[3] < 0.02 => continue,
                            None => {}
                        }
                        // Mix with what is behind: the color of the pixel and its opacity.
                        let at = place * 4;
                        let behind_alpha = pixels[at + 3] as f32 / 255.0;
                        let behind_color = [pixels[at] as f32 / 255.0, pixels[at + 1] as f32 / 255.0, pixels[at + 2] as f32 / 255.0];
                        let (mixed_color, mixed_alpha) = blend(&state, [color[0], color[1], color[2]], color[3], behind_color, behind_alpha);
                        for channel in 0..3 {
                            pixels[at + channel] = (mixed_color[channel].clamp(0.0, 1.0) * 255.0) as u8;
                        }
                        pixels[at + 3] = (mixed_alpha.clamp(0.0, 1.0) * 255.0) as u8;
                        if state.depth_write {
                            depth[place] = z;
                        }
                        continue;
                    }
                    let color = match (texture, material) {
                        (Some(texture), Some(material)) => {
                            let (u, v) = texture_place(material, [uv(0), uv(1)]);
                            let mut color = sample_wrapped(texture, u, v, material.texture_wrap);
                            if eye_under.as_ref().is_some_and(|eye| outside_eye(eye, [uv(0), uv(1)])) {
                                color[3] = 0;
                            }
                            color
                        }
                        (Some(texture), None) => sample_wrapped(texture, uv(0), uv(1), [2, 2]),
                        (None, _) => [170, 170, 170, 255],
                    };
                    if is_cut(material, color) {
                        continue;
                    }
                    if state.depth_write {
                        depth[place] = z;
                    }
                    // The glow of an attack that stays on (see `crate::glow`) is added to the lit color.
                    let glow = match material {
                        Some(material) if material.glow_base.is_some() => {
                            let primary: [f32; 4] = std::array::from_fn(|k| (w0 * mesh.vertices[corners[0]].color[k] as f32 + w1 * mesh.vertices[corners[1]].color[k] as f32 + w2 * mesh.vertices[corners[2]].color[k] as f32) / 255.0);
                            glow_added(material, &pictures, [uv(0), uv(1)], primary)
                        }
                        _ => [0.0; 3],
                    };
                    let lit = |k: usize| ((color[k] as f32 * light + glow[k] * 255.0).min(255.0)) as u8;
                    pixels[place * 4..place * 4 + 4].copy_from_slice(&[lit(0), lit(1), lit(2), 255]);
                }
            }
            }
        }
    }
    };
    // The rows are shared between the cores: each one draws all the meshes over its own rows.
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
    let band_rows = height.div_ceil(cores * 2).max(1);
    for pass in 0..2usize {
        {
            let bands = std::sync::Mutex::new(pixels.chunks_mut(band_rows * width * 4).zip(depth.chunks_mut(band_rows * width)).enumerate());
            std::thread::scope(|scope| {
                for _ in 0..cores {
                    scope.spawn(|| loop {
                        let next = bands.lock().ok().and_then(|mut bands| bands.next());
                        let Some((number, (band_pixels, band_depth))) = next else { break };
                        draw_pass(pass, number * band_rows, band_pixels, band_depth);
                    });
                }
            });
        }
        // The line around the model: after the opaque meshes, before the flames and the gas.
        if pass == 0 && camera.outline {
            outline(&mut pixels, &depth, width, height, radius, outline_width);
        }
    }
    pixels
}

/// The part of a triangle (its corners relative to the point of view) that is in front of the plane at the distance `near`, cut in
/// triangles. Each corner of a piece comes with its weights for the three corners of the triangle.
fn clip_near(points: [[f32; 3]; 3], near: f32) -> Vec<([[f32; 3]; 3], [[f32; 3]; 3])> {
    let identity = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    if points.iter().all(|p| p[2] >= near) {
        return vec![(points, identity)];
    }
    if points.iter().all(|p| p[2] < near) {
        return Vec::new();
    }
    // The polygon in front of the plane: the corners in front, and the points where the edges cross the plane.
    let mut polygon: Vec<([f32; 3], [f32; 3])> = Vec::new();
    for k in 0..3 {
        let (a, b) = (points[k], points[(k + 1) % 3]);
        let (wa, wb) = (identity[k], identity[(k + 1) % 3]);
        if a[2] >= near {
            polygon.push((a, wa));
        }
        if (a[2] >= near) != (b[2] >= near) {
            let t = (near - a[2]) / (b[2] - a[2]);
            let mix = |u: [f32; 3], v: [f32; 3]| -> [f32; 3] { std::array::from_fn(|axis| u[axis] + (v[axis] - u[axis]) * t) };
            polygon.push((mix(a, b), mix(wa, wb)));
        }
    }
    (1..polygon.len().saturating_sub(1)).map(|k| ([polygon[0].0, polygon[k].0, polygon[k + 1].0], [polygon[0].1, polygon[k].1, polygon[k + 1].1])).collect()
}

/// A dark line of `thickness` pixels around the shape of the model and where a part of the model is in front of another one
/// (the outline that the game draws). `depth` holds the depth of each pixel that an opaque mesh covers.
fn outline(pixels: &mut [u8], depth: &[f32], width: usize, height: usize, radius: f32, thickness: usize) {
    for (at, &mark) in outline_pixels(depth, width, height, radius, thickness).iter().enumerate() {
        if mark {
            pixels[at * 4..at * 4 + 4].copy_from_slice(&OUTLINE_COLOR);
        }
    }
}

/// The direction that the tables of the light read as the direction to the eye, in the space of the point of view (y up, z
/// away from the eye). The game places the shade as if the eye were high above: this is fitted on its pictures.
const TABLE_VIEW: [f32; 3] = [-0.3, 2.5, -1.0];

const OUTLINE_COLOR: [u8; 4] = [20, 14, 24, 255];

/// The pixels of the dark line (see `outline`).
fn outline_pixels(depth: &[f32], width: usize, height: usize, radius: f32, thickness: usize) -> Vec<bool> {
    let jump = radius * 0.05;
    let covered: Vec<bool> = depth.iter().map(|&d| d < f32::MAX).collect();
    let mut dark = vec![false; width * height];
    // Inside the shape, behind a part that is much nearer: the line is drawn in the pixel that is farther, as wide as the
    // outline of the shape.
    for y in 0..height {
        for x in 0..width {
            let at = y * width + x;
            if !covered[at] {
                continue;
            }
            'near: for step in 1..=thickness {
                for (dx, dy) in [(step as isize, 0isize), (0, step as isize), (-(step as isize), 0), (0, -(step as isize))] {
                    let (nx, ny) = (x as isize + dx, y as isize + dy);
                    if nx < 0 || ny < 0 || nx >= width as isize || ny >= height as isize {
                        continue;
                    }
                    let other = ny as usize * width + nx as usize;
                    if covered[other] && depth[other] + jump < depth[at] {
                        dark[at] = true;
                        break 'near;
                    }
                }
            }
        }
    }
    // Around the shape: the empty pixels that are at most `thickness` pixels from the shape (a round line).
    let mut reached = covered.clone();
    for _ in 0..thickness {
        let before = reached.clone();
        for y in 0..height {
            for x in 0..width {
                let at = y * width + x;
                if before[at] {
                    continue;
                }
                let near = (x > 0 && before[at - 1]) || (x + 1 < width && before[at + 1]) || (y > 0 && before[at - width]) || (y + 1 < height && before[at + width]);
                if near {
                    reached[at] = true;
                    dark[at] = true;
                }
            }
        }
    }
    dark
}

/// Three directions at right angles on a surface: along it, across, and out of it (`normal`, of length 1).
fn frame(tangent: [f32; 3], normal: [f32; 3]) -> [[f32; 3]; 3] {
    let along = (0..3).map(|a| tangent[a] * normal[a]).sum::<f32>();
    let t = crate::gpu::normalized(std::array::from_fn(|a| tangent[a] - normal[a] * along));
    let across = [normal[1] * t[2] - normal[2] * t[1], normal[2] * t[0] - normal[0] * t[2], normal[0] * t[1] - normal[1] * t[0]];
    [t, across, normal]
}

/// The part of the color that stays under the darkest line around a Pokémon.
const OUTLINE_LIGHT: f32 = 0.38;

/// The part of the color of each pixel that stays under the line around a Pokémon (1: no line).
///
/// The game compares each pixel with the pixel `step` to its right and the pixel `step` below it. The line is dark where
/// only some of the three are on the model, where the surface turns fast (`x` is the product of the two cosines, and the
/// light is (x² + 0.1)⁴) and where the number of the part, the stencil, changes.
fn body_outline_light(pixels: &[crate::gpu::Pixel], width: usize, step: usize) -> Vec<f32> {
    let height = pixels.len() / width.max(1);
    let light = |index: usize| -> f32 {
        let (x, y) = (index % width, index / width);
        // Out of the picture: the same pixel, so the border of the picture has no line.
        let here = &pixels[index];
        let right = if x + step < width { &pixels[index + step] } else { here };
        let below = if y + step < height { &pixels[index + step * width] } else { here };
        let covered = [here, right, below].map(|pixel| pixel.outlined < f32::MAX);
        if covered == [false; 3] {
            return 1.0;
        }
        if covered != [true; 3] {
            return OUTLINE_LIGHT;
        }
        let cosine = |other: &crate::gpu::Pixel| (0..3).map(|a| here.normal[a] * other.normal[a]).sum::<f32>();
        let turn = (cosine(right).clamp(0.0, 1.0) * cosine(below)).clamp(0.0, 1.0);
        let shape = (turn * turn + 0.1).powi(4).min(1.0);
        let same = |other: &crate::gpu::Pixel| 1.0 - (f32::from(here.stencil) - f32::from(other.stencil)).abs() / 255.0;
        let parts = ((same(right) * same(below) - 0.6) * 4.0).clamp(0.0, 1.0);
        OUTLINE_LIGHT + (1.0 - OUTLINE_LIGHT) * shape * parts
    };
    // The rows are shared between the cores: on one core, the line takes as long as the model.
    let mut line = vec![1.0; pixels.len()];
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
    let band = height.div_ceil(cores).max(1) * width;
    std::thread::scope(|scope| {
        for (number, rows) in line.chunks_mut(band.max(1)).enumerate() {
            let light = &light;
            scope.spawn(move || rows.iter_mut().enumerate().for_each(|(at, value)| *value = light(number * band + at)));
        }
    });
    line
}

/// True for a material that the game draws with several steps and the opacity of its pictures: the iris of the eyes,
/// the flames, the gas. The ones that the light does not touch (the file gives them no reflection) and the ones that
/// the file marks as transparent.
pub fn is_mixed(material: &crate::model::Material) -> bool {
    let state = &material.state;
    if state.known {
        // The game gives the way to draw the material: it is mixed when the new color is blended with the old one.
        return state.blend && (state.color_source, state.color_destination) != (1, 0);
    }
    material.transparent || (material.unlit && !material.stages.is_empty())
}

/// The eye that an iris lies on: its material, its picture and the places of the picture where the eye is open.
type Eye<'a> = (&'a crate::model::Material, &'a Texture, std::rc::Rc<Vec<bool>>);

/// True where the iris is not seen: the mesh of an iris is bigger than the opening of the eye, and the picture of the iris is
/// kept only where the picture of the eye is not the color of the skin.
fn outside_eye((material, texture, opening): &Eye, uv: [f32; 2]) -> bool {
    let (u, v) = texture_place(material, uv);
    let column = (wrap(u, material.texture_wrap[0]) * texture.width as f32).min(texture.width as f32 - 1.0) as usize;
    let row = (wrap(v, material.texture_wrap[1]) * texture.height as f32).min(texture.height as f32 - 1.0) as usize;
    !opening[row * texture.width + column]
}

/// True for a pixel of a plain picture that is not drawn. A transparent material (the iris of the eyes) is cut where its
/// picture has no opacity: the mesh behind it (the white of the eye) shows there. For the other materials the fourth channel
/// is not always an opacity: the pictures mark the places that the model does not fill (the shape of a tail, of an ear, of a
/// wing) with black and no opacity, and only that mark cuts.
pub fn is_cut(material: Option<&crate::model::Material>, color: [u8; 4]) -> bool {
    match material {
        Some(material) if material.transparent => color[3] < 128,
        _ => color[3] < 128 && color[0] < 12 && color[1] < 12 && color[2] < 12,
    }
}

/// What the viewer shows on a mesh at a texture position when the light does not dim it. The export of a model makes the
/// pictures of its materials from it.
pub struct Surface<'a> {
    material: &'a crate::model::Material,
    texture: Option<&'a Texture>,
    pictures: [Option<&'a Texture>; 3],
    eye: Option<Eye<'a>>,
}

impl<'a> Surface<'a> {
    /// The surface of a mesh of a model. `None` when the mesh has no material.
    pub fn new(model: &'a Model, textures: &'a HashMap<String, Texture>, mesh: &crate::model::Mesh) -> Option<Surface<'a>> {
        let material = model.materials.get(mesh.material)?;
        let eye = if material.transparent { eye_under(model, textures, mesh) } else { None };
        Some(Surface { material, texture: textures.get(&material.texture), pictures: std::array::from_fn(|k| textures.get(&material.units[k].texture)), eye })
    }

    /// True when the color comes from the steps that mix the pictures of the material, and not from one picture.
    pub fn is_combined(&self) -> bool {
        is_mixed(self.material) || (self.material.unlit && !self.material.stages.is_empty())
    }

    /// True when the mesh is mixed with what is behind it: it is drawn after the others.
    pub fn is_blended(&self) -> bool {
        is_mixed(self.material)
    }

    /// How the game draws the material.
    pub fn state(&self) -> &'a crate::model::RenderState {
        &self.material.state
    }

    /// The color and the opacity (0 to 1) of a pixel of the mesh as the viewer draws it, with the light of its surface
    /// (0 to 1), or `None` when nothing is drawn there. With `combine_all`, the steps of the material are used for every
    /// mesh that has them: the places of the battles keep their light in the colors of their vertices.
    pub fn lit(&self, uv: [f32; 2], primary: [f32; 4], light: f32, combine_all: bool) -> Option<[f32; 4]> {
        let hidden = || self.eye.as_ref().is_some_and(|eye| outside_eye(eye, uv));
        if self.is_combined() || (combine_all && !self.material.stages.is_empty()) {
            let color = combine(self.material, &self.pictures, uv, light, primary);
            if hidden() {
                return None;
            }
            let drawn = match self.material.state.alpha_test {
                Some((function, reference)) => depth_passes(function, (color[3] * 255.0).round(), f32::from(reference)),
                None => color[3] >= 0.02,
            };
            return drawn.then_some(color);
        }
        let color = match self.texture {
            Some(texture) => {
                let (u, v) = texture_place(self.material, uv);
                sample_wrapped(texture, u, v, self.material.texture_wrap)
            }
            None => [170, 170, 170, 255],
        };
        if hidden() || is_cut(Some(self.material), color) {
            return None;
        }
        let glow = glow_added(self.material, &self.pictures, uv, primary);
        let lit = |k: usize| (f32::from(color[k]) / 255.0 * light + glow[k]).min(1.0);
        Some([lit(0), lit(1), lit(2), 1.0])
    }

    /// The name of the picture of the eye that cuts this mesh (an iris), when it has one.
    pub fn eye_picture(&self) -> Option<&'a str> {
        self.eye.as_ref().map(|(_, texture, _)| texture.name.as_str())
    }

    /// The color of the picture of the material alone at a texture position of the mesh, when the material has one.
    pub fn picture_color(&self, uv: [f32; 2]) -> Option<[u8; 4]> {
        let (u, v) = texture_place(self.material, uv);
        self.texture.map(|texture| sample_wrapped(texture, u, v, self.material.texture_wrap))
    }

    /// The color and the opacity (0 to 1) at a texture position of the mesh, for a vertex of the color `primary`. An
    /// opacity of 0 means that nothing is drawn.
    pub fn at(&self, uv: [f32; 2], primary: [f32; 4]) -> [f32; 4] {
        let hidden = self.eye.as_ref().is_some_and(|eye| outside_eye(eye, uv));
        if !self.is_combined() {
            let mut color = self.texture.map_or([170, 170, 170, 255], |texture| {
                let (u, v) = texture_place(self.material, uv);
                sample_wrapped(texture, u, v, self.material.texture_wrap)
            });
            if hidden {
                color[3] = 0;
            }
            let opacity = if hidden || is_cut(Some(self.material), color) { 0.0 } else { 1.0 };
            let glow = glow_added(self.material, &self.pictures, uv, primary);
            return [(f32::from(color[0]) / 255.0 + glow[0]).min(1.0), (f32::from(color[1]) / 255.0 + glow[1]).min(1.0), (f32::from(color[2]) / 255.0 + glow[2]).min(1.0), opacity];
        }
        let mut color = combine(self.material, &self.pictures, uv, 1.0, primary);
        if hidden {
            color[3] = 0.0;
        }
        let state = &self.material.state;
        let drawn = match state.alpha_test {
            Some((function, reference)) => depth_passes(function, (color[3] * 255.0).round(), f32::from(reference)),
            None => color[3] >= 0.02,
        };
        if !drawn {
            color[3] = 0.0;
        } else if state.known && !is_mixed(self.material) {
            // The new color takes the place of the old one: the pixel is opaque whatever the opacity.
            color[3] = 1.0;
        }
        color
    }
}

/// The result of a comparison of the graphics chip (0 never, 1 always, 2 equal, 3 not equal, 4 less, 5 less or equal,
/// 6 greater, 7 greater or equal) between a new value and the value that is there.
pub fn depth_passes(function: u8, new: f32, old: f32) -> bool {
    match function {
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

/// The color and the opacity of a pixel when a new color is drawn over the old one, with the factors of the material.
/// The opacity of a pixel tells how much of it is covered. The color that is given and returned is not multiplied by it.
pub fn blend(state: &crate::model::RenderState, source: [f32; 3], source_alpha: f32, behind: [f32; 3], behind_alpha: f32) -> ([f32; 3], f32) {
    let factor = |code: u8, channel: usize| -> f32 {
        match code {
            0 => 0.0,
            1 => 1.0,
            2 => source[channel],
            3 => 1.0 - source[channel],
            4 => behind[channel],
            5 => 1.0 - behind[channel],
            6 => source_alpha,
            7 => 1.0 - source_alpha,
            8 => behind_alpha,
            9 => 1.0 - behind_alpha,
            _ => 1.0,
        }
    };
    if !state.blend {
        return (source, 1.0);
    }
    let mut out = [0.0f32; 3];
    for (channel, value) in out.iter_mut().enumerate() {
        // The old color counts with its coverage: a pixel that nothing covered has no color.
        *value = source[channel] * factor(state.color_source, channel) + behind[channel] * behind_alpha * factor(state.color_destination, channel);
    }
    let coverage = match (state.color_source, state.color_destination) {
        (_, 7) => source_alpha + behind_alpha * (1.0 - source_alpha),
        (_, 0) => 1.0,
        _ => (source_alpha + behind_alpha).min(1.0),
    };
    if coverage <= 1e-6 {
        return (behind, behind_alpha);
    }
    (out.map(|v| v / coverage), coverage)
}

/// The color and the opacity of a pixel (from 0 to 1) that a material gives at a texture position, with the steps of
/// the mix that the file gives. `light` is the light of the surface, from 0 to 1.
pub fn combine(material: &crate::model::Material, textures: &[Option<&Texture>; 3], uv: [f32; 2], light: f32, primary: [f32; 4]) -> [f32; 4] {
    combine_stages(material, &material.stages, textures, uv, light, primary)
}

/// The same with other steps than the ones of the material.
fn combine_stages(material: &crate::model::Material, stages: &[crate::model::Stage], textures: &[Option<&Texture>; 3], uv: [f32; 2], light: f32, primary: [f32; 4]) -> [f32; 4] {
    // The three pictures, at this place. A unit with no picture gives white.
    let mut pictures = [[1.0f32; 4]; 3];
    for ((unit, picture), texture) in material.units.iter().zip(pictures.iter_mut()).zip(textures) {
        if let Some(texture) = texture {
            let [u, v] = unit.place(uv);
            *picture = sample_wrapped(texture, u, v, unit.wrap).map(|c| c as f32 / 255.0);
        }
    }
    // The materials that the light does not touch keep an opacity that a step would set to one (see `combine_values`).
    combine_values(stages, material.buffer_color, &pictures, light, primary, material.unlit)
}

/// What the glow of a lit material adds to a color: the difference between the steps with the glow and without it. Zero for a
/// material that has no glow.
fn glow_added(material: &crate::model::Material, textures: &[Option<&Texture>; 3], uv: [f32; 2], primary: [f32; 4]) -> [f32; 3] {
    let Some(base) = &material.glow_base else { return [0.0; 3] };
    let on = combine_stages(material, &material.stages, textures, uv, 1.0, primary);
    let off = combine_stages(material, base, textures, uv, 1.0, primary);
    std::array::from_fn(|k| (on[k] - off[k]).max(0.0))
}

/// The color of a pixel of a material with the two colors of the light given (see `gpu::Lighting::colors`): what a viewer
/// without the light of the game needs to make the pictures of the light and of the shadow. `uv` is a texture position of
/// the mesh and `primary` the color of the vertex.
pub fn combine_lit(material: &crate::model::Material, textures: &[Option<&Texture>; 3], uv: [f32; 2], primary: [f32; 4], light: [f32; 4], shine: [f32; 4]) -> [f32; 4] {
    let mut pictures = [[1.0f32; 4]; 3];
    for ((unit, picture), texture) in material.units.iter().zip(pictures.iter_mut()).zip(textures) {
        if let Some(texture) = texture {
            let [u, v] = unit.place(uv);
            *picture = sample_wrapped(texture, u, v, unit.wrap).map(|c| f32::from(c) / 255.0);
        }
    }
    crate::gpu::combine(&material.stages, material.buffer_color, primary, light, shine, &pictures)
}

/// The steps of a mix on the values of a pixel: the colors of the three pictures at that place, the light of the surface
/// and the color of the vertex. With `keep_opacity`, a step that only sets the opacity from its own color keeps the
/// opacity of the steps before.
pub fn combine_values(stages: &[crate::model::Stage], buffer_color: [u8; 4], pictures: &[[f32; 4]; 3], light: f32, primary: [f32; 4], keep_opacity: bool) -> [f32; 4] {
    use crate::model::Stage;
    let to_float = |bytes: [u8; 4]| bytes.map(|c| c as f32 / 255.0);
    let mut previous = [1.0f32; 4];
    let mut buffer = to_float(buffer_color);
    for stage in stages.iter() {
        let constant = to_float(stage.constant);
        let source = |code: u8, previous: [f32; 4], buffer: [f32; 4]| -> [f32; 4] {
            match code {
                0 => primary,
                1 => [light, light, light, 1.0],
                2 => [0.0; 4],
                3..=5 => pictures[(code - 3) as usize],
                13 => buffer,
                14 => constant,
                _ => previous,
            }
        };
        let color_arg = |k: usize| -> [f32; 3] {
            let value = source(stage.color_source[k], previous, buffer);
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
        let alpha_arg = |k: usize| -> f32 {
            let value = source(stage.alpha_source[k], previous, buffer);
            let operand = stage.alpha_operand[k];
            let picked = match operand & !1 {
                2 => value[0],
                4 => value[1],
                6 => value[2],
                _ => value[3],
            };
            if operand & 1 != 0 { 1.0 - picked } else { picked }
        };
        let (a, b, c) = (color_arg(0), color_arg(1), color_arg(2));
        let mut rgb: [f32; 3] = std::array::from_fn(|i| match stage.color_mode {
            0 => a[i],
            1 => a[i] * b[i],
            2 => (a[i] + b[i]).min(1.0),
            3 => (a[i] + b[i] - 0.5).clamp(0.0, 1.0),
            4 => b[i] + (a[i] - b[i]) * c[i],
            5 => (a[i] - b[i]).max(0.0),
            8 => (a[i] * b[i] + c[i]).min(1.0),
            9 => (a[i] + b[i]).min(1.0) * c[i],
            _ => a[i],
        });
        if stage.color_mode == 6 || stage.color_mode == 7 {
            let dot = (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]).min(1.0);
            rgb = [dot; 3];
        }
        let (x, y, z) = (alpha_arg(0), alpha_arg(1), alpha_arg(2));
        let mut alpha = match stage.alpha_mode {
            1 => x * y,
            2 => (x + y).min(1.0),
            3 => (x + y - 0.5).clamp(0.0, 1.0),
            4 => y + (x - y) * z,
            5 => (x - y).max(0.0),
            8 => (x * y + z).min(1.0),
            9 => (x + y).min(1.0) * z,
            _ => x,
        };
        // A step that sets the opacity from its own color only (mode 0, source 14) gives full opacity: for the materials that
        // the light does not touch (flames, gas) the opacity that the steps before computed is kept.
        if keep_opacity && stage.alpha_mode == 0 && stage.alpha_source[0] == 14 && stage.alpha_operand[0] == 0 {
            alpha = previous[3];
        }
        let (rgb_scale, alpha_scale) = ((1 << stage.color_scale) as f32, (1 << stage.alpha_scale) as f32);
        rgb = rgb.map(|v| (v * rgb_scale).min(1.0));
        alpha = (alpha * alpha_scale).min(1.0);
        if stage.save_color {
            buffer[..3].copy_from_slice(&previous[..3]);
        }
        if stage.save_alpha {
            buffer[3] = previous[3];
        }
        previous = [rgb[0], rgb[1], rgb[2], alpha];
        
        let _: &Stage = stage;
    }
    previous
}

/// How the points of a model go to the picture.
struct View<'a> {
    inside: bool,
    near: f32,
    radius: f32,
    half: [f32; 2],
    scale: f32,
    focal: f32,
    /// The width of the dark line, when it is drawn.
    outline: Option<usize>,
    /// True when the tables of the light read a view from high above, as in the pictures of a Pokémon alone and in a battle.
    table_view: bool,
    /// True when the model is mirrored: its faces turn the other way.
    mirrored: bool,
    /// A color over the model and its strength.
    tint: Option<([f32; 3], f32)>,
    /// The lights of the scene, for each set of lights.
    lamps: Option<&'a [Vec<crate::gpu::Lamp>]>,
    /// The one layer of the meshes that is drawn, or all of them.
    layer: Option<u16>,
}

/// A picture that a scene draws: colors from 0 to 255 and, for each pixel, the distance along the look of the camera.
pub struct Picture<'a> {
    pub width: usize,
    pub height: usize,
    pub color: &'a mut [[f32; 3]],
    pub depth: &'a mut [f32],
}

/// How a scene sees a model. A place is given to the right, up and away from the eye.
pub struct Seen<'a> {
    /// From a position of a vertex to its place seen from the eye.
    pub point: &'a (dyn Fn([f32; 3]) -> [f32; 3] + Sync),
    /// The same for a direction of the surface.
    pub direction: &'a (dyn Fn([f32; 3]) -> [f32; 3] + Sync),
    /// A point at (x, y, z) from the eye is at `focal * x / z` pixels from the middle of the picture.
    pub focal: f32,
    /// What is nearer than this is not drawn.
    pub near: f32,
    pub mirrored: bool,
    /// A color over the model and its strength, from 0 to 1.
    pub tint: ([f32; 3], f32),
    /// The lights of the scene, for each set of lights (see `crate::gpu::Lamp`): `None` for the light of a model alone.
    pub lamps: Option<&'a [Vec<crate::gpu::Lamp>]>,
}

/// True for a model that is drawn the way the graphics chip does it: the model of a Pokémon.
pub fn has_chip_materials(model: &Model) -> bool {
    model.materials.iter().any(|material| material.gpu.as_ref().is_some_and(|gpu| gpu.vertex_color.is_some()))
}

/// Draws a model of a Pokémon over the picture of a scene, as the graphics chip does (see `crate::gpu`): behind what is
/// nearer, with its flames and its line.
pub fn draw_in_picture(model: &Model, textures: &HashMap<String, Texture>, seen: &Seen, picture: Picture) {
    let (width, height) = (picture.width, picture.height);
    if width == 0 || height == 0 {
        return;
    }
    // The x of the screen goes against the x of the space of the drawing.
    let flip = |p: [f32; 3]| [-p[0], p[1], p[2]];
    let place = |p: [f32; 3]| flip((seen.point)(p));
    let direction = |n: [f32; 3]| flip((seen.direction)(n));
    let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
    for vertex in model.meshes.iter().filter(|mesh| !mesh.hidden).flat_map(|mesh| mesh.vertices.iter()) {
        let at = place(vertex.position);
        for k in 0..3 {
            (low[k], high[k]) = (low[k].min(at[k]), high[k].max(at[k]));
        }
    }
    if low[0] > high[0] {
        return;
    }
    let radius = (0..3).map(|k| (high[k] - low[k]).powi(2)).sum::<f32>().sqrt() / 2.0;
    let view = View {
        inside: true,
        near: seen.near,
        radius,
        half: [width as f32 / 2.0, height as f32 / 2.0],
        scale: 1.0,
        focal: seen.focal,
        outline: Some(OUTLINE_PIXELS as usize),
        table_view: true,
        mirrored: seen.mirrored,
        tint: (seen.tint.1 > 0.0).then_some((seen.tint.0, seen.tint.1.min(1.0))),
        lamps: seen.lamps,
        layer: None,
    };
    let mut pixels: Vec<crate::gpu::Pixel> = picture
        .color
        .iter()
        .zip(picture.depth.iter())
        .map(|(color, &depth)| crate::gpu::Pixel { color: color.map(|v| v / 255.0), coverage: 1.0, depth, ..crate::gpu::Pixel::EMPTY })
        .collect();
    draw_chip(model, textures, &view, &place, &direction, width, height, &mut pixels);
    for ((color, depth), pixel) in picture.color.iter_mut().zip(picture.depth.iter_mut()).zip(&pixels) {
        *color = pixel.color.map(|v| v.clamp(0.0, 1.0) * 255.0);
        *depth = pixel.depth;
    }
}

/// Draws the models of a scene as the graphics chip does: the layers of the meshes one after the other, over all the models, then the dark
/// line of the parts that have one. The models are the ones whose materials all have the values of the chip.
pub fn draw_scene_in_picture(models: &[(&Model, &HashMap<String, Texture>, &Seen)], picture: Picture) {
    let (width, height) = (picture.width, picture.height);
    if width == 0 || height == 0 || models.is_empty() {
        return;
    }
    let mut pixels: Vec<crate::gpu::Pixel> = picture
        .color
        .iter()
        .zip(picture.depth.iter())
        .map(|(color, &depth)| crate::gpu::Pixel { color: color.map(|v| v / 255.0), coverage: 1.0, depth, ..crate::gpu::Pixel::EMPTY })
        .collect();
    let layers: std::collections::BTreeSet<u16> = models.iter().flat_map(|(model, _, _)| model.meshes.iter().filter(|mesh| !mesh.hidden).map(|mesh| mesh.order)).collect();
    for layer in layers {
        for (model, textures, seen) in models {
            // The x of the screen goes against the x of the space of the drawing.
            let flip = |p: [f32; 3]| [-p[0], p[1], p[2]];
            let place = |p: [f32; 3]| flip((seen.point)(p));
            let direction = |n: [f32; 3]| flip((seen.direction)(n));
            let view = View {
                inside: true,
                near: seen.near,
                // The size gives the difference of depth that counts as none: two models of a scene are never taken for one.
                radius: 2.5,
                half: [width as f32 / 2.0, height as f32 / 2.0],
                scale: 1.0,
                focal: seen.focal,
                outline: None,
                table_view: seen.lamps.is_none(),
                mirrored: seen.mirrored,
                tint: (seen.tint.1 > 0.0).then_some((seen.tint.0, seen.tint.1.min(1.0))),
                lamps: seen.lamps,
                layer: Some(layer),
            };
            draw_chip(model, textures, &view, &place, &direction, width, height, &mut pixels);
        }
    }
    if pixels.iter().any(|pixel| pixel.outlined < f32::MAX) {
        // The line of the game is one pixel of its screen wide.
        let line = body_outline_light(&pixels, width, ((height as f32 / SCREEN_ROWS).round() as usize).max(1));
        for (pixel, light) in pixels.iter_mut().zip(line) {
            pixel.color = pixel.color.map(|value| value * light);
        }
    }
    for ((color, depth), pixel) in picture.color.iter_mut().zip(picture.depth.iter_mut()).zip(&pixels) {
        *color = pixel.color.map(|v| v.clamp(0.0, 1.0) * 255.0);
        *depth = pixel.depth;
    }
}

/// A vertex, in the space of the point of view.
#[derive(Clone, Copy)]
struct Moved {
    position: [f32; 3],
    normal: [f32; 3],
    tangent: [f32; 3],
}

/// The color of a picture between its four nearest pixels, from 0 to 1.
fn sample_smooth(texture: &Texture, u: f32, v: f32, kinds: [u8; 2]) -> [f32; 4] {
    let (x, y) = (u * texture.width as f32 - 0.5, v * texture.height as f32 - 0.5);
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let mut out = [0.0f32; 4];
    for (dx, dy, weight) in [(0.0, 0.0, (1.0 - fx) * (1.0 - fy)), (1.0, 0.0, fx * (1.0 - fy)), (0.0, 1.0, (1.0 - fx) * fy), (1.0, 1.0, fx * fy)] {
        let pixel = sample_wrapped(texture, (x0 + dx + 0.5) / texture.width as f32, (y0 + dy + 0.5) / texture.height as f32, kinds);
        for (value, channel) in out.iter_mut().zip(pixel) {
            *value += weight * f32::from(channel) / 255.0;
        }
    }
    out
}

/// The squares that face the eye of a mesh of puffs (see `crate::gpu::Gpu::sprites`): `None` for another mesh.
fn puffs(model: &Model, mesh: &crate::model::Mesh, moved: &[Moved]) -> Option<(crate::model::Mesh, Vec<Moved>)> {
    let material = model.materials.get(mesh.material)?;
    let size = material.gpu.as_ref()?.sprites?;
    // The values of the program are not changed by the transform of the texture: it is undone here.
    let scale = material.units[0].scale.map(|v| if v == 0.0 { 1.0 } else { v });
    let mut out = crate::model::Mesh { material: mesh.material, order: mesh.order, switches: mesh.switches, ..Default::default() };
    let mut places = Vec::new();
    for (vertex, at) in mesh.vertices.iter().zip(moved) {
        let side = 2.0 * size * f32::from(vertex.color[0]) / 255.0;
        let first = f32::from(vertex.color[3]) / 255.0;
        // The picture is mirrored for a surface that turns its back to the eye.
        let (left, right) = if at.normal[2] <= 0.0 { (first, first + 0.125) } else { (first + 0.125, first) };
        let start = out.vertices.len() as u32;
        // The x of the screen goes against the x of this space.
        for (x, y, u, v) in [(0.5, -0.5, left, 0.0), (-0.5, -0.5, right, 0.0), (-0.5, 0.5, right, 1.0), (0.5, 0.5, left, 1.0)] {
            let mut corner = vertex.clone();
            corner.uv = [u / scale[0], v / scale[1]];
            out.vertices.push(corner);
            places.push(Moved { position: [at.position[0] + x * side, at.position[1] + y * side, at.position[2]], ..*at });
        }
        out.triangles.push([start, start + 1, start + 2]);
        out.triangles.push([start, start + 2, start + 3]);
    }
    Some((out, places))
}

/// The picture of a puff: a row of eight shapes of 32 pixels, white on black. Enlarged on a screen of a computer, they show
/// the squares of their pixels: the edge is made smooth, and the corners of each shape are cut to a disc.
fn sample_puff(texture: &Texture, u: f32, v: f32, kinds: [u8; 2]) -> [f32; 4] {
    let (x, y) = ((u * 8.0).rem_euclid(1.0) * 2.0 - 1.0, v * 2.0 - 1.0);
    if x * x + y * y > 0.72 {
        return [0.0; 4];
    }
    // The cubic filter of four pixels on four.
    let (px, py) = (u * texture.width as f32 - 0.5, v * texture.height as f32 - 0.5);
    let weights = |t: f32| [(1.0 - t).powi(3), 3.0 * t.powi(3) - 6.0 * t * t + 4.0, -3.0 * t.powi(3) + 3.0 * t * t + 3.0 * t + 1.0, t.powi(3)].map(|w| w / 6.0);
    let (across, down) = (weights(px - px.floor()), weights(py - py.floor()));
    let mut out = [0.0f32; 4];
    for (row, high) in down.iter().enumerate() {
        for (column, wide) in across.iter().enumerate() {
            let at_x = (px.floor() + column as f32 - 0.5) / texture.width as f32;
            let at_y = (py.floor() + row as f32 - 0.5) / texture.height as f32;
            for (value, channel) in out.iter_mut().zip(sample_wrapped(texture, at_x, at_y, kinds)) {
                *value += wide * high * f32::from(channel) / 255.0;
            }
        }
    }
    out
}

/// Draws a model the way the graphics chip does: the meshes in the order of their layers, each pixel with the light, the
/// steps and the tests of its material (see `crate::gpu`).
fn draw_chip(model: &Model, textures: &HashMap<String, Texture>, view: &View, place: &(dyn Fn([f32; 3]) -> [f32; 3] + Sync), turn_direction: &(dyn Fn([f32; 3]) -> [f32; 3] + Sync), width: usize, height: usize, pixels: &mut [crate::gpu::Pixel]) {
    use crate::gpu::Pixel;
    let mut order: Vec<usize> = (0..model.meshes.len()).filter(|&k| !model.meshes[k].hidden && view.layer.is_none_or(|layer| model.meshes[k].order == layer)).collect();
    if order.is_empty() {
        return;
    }
    order.sort_by_key(|&k| model.meshes[k].order);
    let outlined = |k: usize| model.materials.get(model.meshes[k].material).and_then(|m| m.gpu.as_ref()).is_some_and(|gpu| gpu.has_outline());
    // The line is drawn after the last part that has it: what comes later (flames, gas) covers it.
    let cut = order.iter().rposition(|&k| outlined(k)).map_or(0, |at| at + 1);
    // In a scene, a model with no line hides the ones that are behind it.
    let hides = view.layer.is_some() && !(0..model.meshes.len()).any(outlined);
    let moved: Vec<Vec<Moved>> = model
        .meshes
        .iter()
        .map(|mesh| mesh.vertices.iter().map(|v| Moved { position: place(v.position), normal: turn_direction(v.normal), tangent: turn_direction(v.tangent) }).collect())
        .collect();
    // The squares of the puffs take the place of their meshes.
    let sprites: Vec<Option<(crate::model::Mesh, Vec<Moved>)>> = model.meshes.iter().zip(&moved).map(|(mesh, moved)| puffs(model, mesh, moved)).collect();
    let tolerance = view.radius * 2e-3;
    let draw_mesh = |k: usize, first: usize, pixels: &mut [Pixel]| {
        let mesh = &model.meshes[k];
        let Some((material, gpu)) = model.materials.get(mesh.material).and_then(|m| m.gpu.as_ref().map(|gpu| (m, gpu))) else { return };
        let last = first + pixels.len() / width;
        let pictures: [Option<&Texture>; 3] = std::array::from_fn(|unit| textures.get(&material.units[unit].texture));
        // Only what the steps of the material read is computed.
        let reads = |code: u8| material.stages.iter().any(|stage| stage.color_source.contains(&code) || stage.alpha_source.contains(&code));
        let normal_map = gpu.lighting.as_ref().and_then(|lighting| lighting.normal_map);
        let lit = material.stages.is_empty() || reads(1) || reads(2);
        let used: [bool; 3] = std::array::from_fn(|unit| material.stages.is_empty() || reads(3 + unit as u8) || normal_map == Some(unit));
        let (mesh, moved) = sprites[k].as_ref().map_or((mesh, &moved[k]), |(mesh, moved)| (mesh, moved));
        for triangle in &mesh.triangles {
            let corners = triangle.map(|c| c as usize);
            if corners.iter().any(|&c| c >= moved.len()) {
                continue;
            }
            let pieces: Vec<([[f32; 3]; 3], [[f32; 3]; 3])> = if view.inside {
                let points = corners.map(|c| moved[c].position);
                clip_near(points, view.near).into_iter().map(|(piece, weights)| (piece.map(|q| [view.half[0] - q[0] * view.focal / q[2], view.half[1] - q[1] * view.focal / q[2], q[2]]), weights)).collect()
            } else {
                let screen = corners.map(|c| {
                    let q = moved[c].position;
                    [view.half[0] - q[0] * view.scale, view.half[1] - q[1] * view.scale, q[2]]
                });
                vec![(screen, [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]])]
            };
            for (screen, corner_weights) in pieces {
                let area = (screen[1][0] - screen[0][0]) * (screen[2][1] - screen[0][1]) - (screen[2][0] - screen[0][0]) * (screen[1][1] - screen[0][1]);
                // A face that turns its front to the point of view has a negative area (the y axis of the screen goes down).
                let facing = if view.mirrored { -area } else { area };
                if area.abs() < 1e-6 || (gpu.cull == 2 && facing > 0.0) || (gpu.cull == 1 && facing < 0.0) {
                    continue;
                }
                let min_x = screen.iter().map(|p| p[0]).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
                let max_x = screen.iter().map(|p| p[0]).fold(f32::MIN, f32::max).ceil().min(width as f32 - 1.0).max(0.0) as usize;
                let min_y = screen.iter().map(|p| p[1]).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
                let max_y = screen.iter().map(|p| p[1]).fold(f32::MIN, f32::max).ceil().min(height as f32 - 1.0).max(0.0) as usize;
                for y in min_y.max(first)..=max_y.min(last - 1) {
                    for x in min_x..=max_x {
                        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                        let s0 = ((screen[1][0] - px) * (screen[2][1] - py) - (screen[2][0] - px) * (screen[1][1] - py)) / area;
                        let s1 = ((screen[2][0] - px) * (screen[0][1] - py) - (screen[0][0] - px) * (screen[2][1] - py)) / area;
                        let s2 = 1.0 - s0 - s1;
                        if s0 < 0.0 || s1 < 0.0 || s2 < 0.0 {
                            continue;
                        }
                        let (weights, depth) = if view.inside {
                            let q = [s0 / screen[0][2], s1 / screen[1][2], s2 / screen[2][2]];
                            let sum = q[0] + q[1] + q[2];
                            (q.map(|v| v / sum), 1.0 / sum)
                        } else {
                            ([s0, s1, s2], s0 * screen[0][2] + s1 * screen[1][2] + s2 * screen[2][2])
                        };
                        // The weights for the corners of the triangle of the mesh (a piece of a cut triangle has other corners).
                        let w: [f32; 3] = std::array::from_fn(|c| (0..3).map(|p| weights[p] * corner_weights[p][c]).sum());
                        let pixel = &mut pixels[(y - first) * width + x];
                        if gpu.hides(pixel, depth, tolerance) {
                            continue;
                        }
                        let vertices = corners.map(|c| &mesh.vertices[c]);
                        let mix2 = |read: &dyn Fn(&crate::model::Vertex) -> [f32; 2]| -> [f32; 2] { std::array::from_fn(|a| (0..3).map(|c| w[c] * read(vertices[c])[a]).sum()) };
                        let mix3 = |read: &dyn Fn(&Moved) -> [f32; 3]| -> [f32; 3] { std::array::from_fn(|a| (0..3).map(|c| w[c] * read(&moved[corners[c]])[a]).sum()) };
                        let mut normal = crate::gpu::normalized(mix3(&|m| m.normal));
                        // The line reads the surface of the mesh, without the relief of its picture.
                        let surface = normal;
                        let primary: [f32; 4] = match &gpu.vertex_color {
                            // The eye looks along z in this space, and the x of the screen goes the other way.
                            Some(program) => program.at([-normal[0], normal[1], -normal[2]], mesh.switches),
                            None => std::array::from_fn(|a| ((0..3).map(|c| w[c] * f32::from(vertices[c].color[a])).sum::<f32>() / 255.0 * gpu.vertex_color_scale).clamp(0.0, 1.0)),
                        };

                        let mut colors = [[1.0f32; 4]; 3];
                        for unit in 0..3 {
                            let Some(texture) = pictures[unit].filter(|_| used[unit]) else { continue };
                            let at = match gpu.mappings[unit] {
                                crate::gpu::Mapping::Position(1) => mix2(&|v| v.uv1),
                                crate::gpu::Mapping::Position(2) => mix2(&|v| v.uv2),
                                crate::gpu::Mapping::Position(_) => mix2(&|v| v.uv),
                                // The screen x goes against the x of the turned model.
                                crate::gpu::Mapping::Sphere => [0.5 - normal[0] * 0.5, 0.5 - normal[1] * 0.5],
                                crate::gpu::Mapping::Screen => [px / width as f32, py / height as f32],
                            };
                            let unit_of = &material.units[unit];
                            let [u, v] = unit_of.place(at);
                            colors[unit] = if gpu.sprites.is_some() { sample_puff(texture, u, v, unit_of.wrap) } else { sample_smooth(texture, u, v, unit_of.wrap) };
                        }

                        let (light, shine) = match gpu.lighting.as_ref().filter(|_| lit) {
                            Some(lighting) => {
                                if let Some(unit) = lighting.normal_map {
                                    let t = mix3(&|m| m.tangent);
                                    if t.iter().any(|&v| v != 0.0) && pictures[unit].is_some() {
                                        // The picture of the "relief" of a model of the game holds the direction of the surface in the space
                                        // of the model, at half its length: a part laid on the body (an eye) then takes the light of the body.
                                        let held: [f32; 3] = std::array::from_fn(|a| colors[unit][a] * 2.0 - 1.0);
                                        let length = held.iter().map(|v| v * v).sum::<f32>().sqrt();
                                        // Another picture (the white one of an imported model) says nothing.
                                        if (0.1..0.75).contains(&length) {
                                            // The same direction along the vertex of the file, then along the posed vertex.
                                            let rest = |k: usize| -> [f32; 3] { std::array::from_fn(|a| (0..3).map(|c| w[c] * vertices[c].rest[k][a]).sum()) };
                                            let [x, y, z] = frame(rest(1), crate::gpu::normalized(rest(0))).map(|axis| (0..3).map(|a| axis[a] * held[a]).sum::<f32>());
                                            let [t, b, n] = frame(t, normal);
                                            normal = crate::gpu::normalized(std::array::from_fn(|a| t[a] * x + b[a] * y + n[a] * z));
                                        }
                                    }
                                }
                                let eye = if !view.table_view { crate::gpu::normalized(mix3(&|m| m.position).map(|v| -v)) } else { crate::gpu::normalized(TABLE_VIEW) };
                                match view.lamps {
                                    Some(sets) => lighting.colors_of(normal, eye, sets.get(gpu.light_set).or_else(|| sets.first()).map_or(&[], Vec::as_slice)),
                                    None => lighting.colors(normal, eye),
                                }
                            }
                            None => ([0.0; 4], [0.0; 4]),
                        };

                        let mut color = crate::gpu::combine(&material.stages, material.buffer_color, primary, light, shine, &colors);
                        if let Some((tint, strength)) = view.tint {
                            for k in 0..3 {
                                color[k] += (tint[k] - color[k]) * strength;
                            }
                        }
                        let drawn = gpu.write(pixel, color, depth, tolerance);
                        // Two surfaces at the same depth (a part and its clear coat) are one for the line.
                        let level = gpu.stencil.test & 1 == 0 && (depth - pixel.depth).abs() <= tolerance;
                        if (drawn || level) && gpu.has_outline() && depth < pixel.outlined {
                            pixel.outlined = depth;
                            pixel.normal = surface;
                        }
                        // Another model stands in front of the part: its line is not seen.
                        if drawn && hides && gpu.writes_depth() && depth < pixel.outlined {
                            pixel.outlined = f32::MAX;
                        }
                    }
                }
            }
        }
    };

    // The rows are shared between the cores: each one draws the meshes, in their order, over its own rows.
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
    let band_rows = height.div_ceil(cores * 2).max(1);
    let draw_list = |meshes: &[usize], pixels: &mut [Pixel]| {
        let bands = std::sync::Mutex::new(pixels.chunks_mut(band_rows * width).enumerate());
        std::thread::scope(|scope| {
            for _ in 0..cores {
                scope.spawn(|| loop {
                    let next = bands.lock().ok().and_then(|mut bands| bands.next());
                    let Some((number, band)) = next else { break };
                    for &mesh in meshes {
                        draw_mesh(mesh, number * band_rows, band);
                    }
                });
            }
        });
    };
    draw_list(&order[..cut], pixels);
    if let Some(thickness) = view.outline {
        // The line of the game is thinner than the one of the other models, and it only darkens what is under it.
        let line = body_outline_light(pixels, width, (thickness * 2 / 3).max(2));
        for (pixel, light) in pixels.iter_mut().zip(line) {
            if light < 1.0 {
                pixel.color = pixel.color.map(|value| value * light);
                pixel.coverage = 1.0 - (1.0 - pixel.coverage) * light;
            }
        }
    }
    draw_list(&order[cut..], pixels);
}

/// The pixels of the picture of a model alone.
fn rgba_of(pixels: &[crate::gpu::Pixel]) -> Vec<u8> {
    // A color that was only added covers nothing: it gets the opacity that shows it.
    pixels
        .iter()
        .flat_map(|pixel| {
            let opacity = pixel.color.iter().fold(pixel.coverage, |most, &value| most.max(value)).min(1.0);
            let color = pixel.color.map(|value| if opacity > 1e-6 { (value / opacity).min(1.0) } else { 0.0 });
            [color[0], color[1], color[2], opacity].map(|value| (value * 255.0).round() as u8)
        })
        .collect()
}

/// A place of the picture (0 to 1) from a place that can be outside, for a kind of wrap (see `Material::texture_wrap`).
fn wrap(t: f32, kind: u8) -> f32 {
    match kind {
        0 | 1 => t.clamp(0.0, 1.0),
        3 => {
            let m = t.rem_euclid(2.0);
            if m > 1.0 { 2.0 - m } else { m }
        }
        _ => t.rem_euclid(1.0),
    }
}

/// The place in the picture of a mesh, from the texture position of a vertex: the transform of the material.
fn texture_place(material: &crate::model::Material, uv: [f32; 2]) -> (f32, f32) {
    // The turn is the one of the unit of the picture.
    let rotation = material.units.iter().find(|unit| unit.texture == material.texture).map_or(0.0, |unit| unit.rotation);
    crate::model::place_in_picture(material.texture_scale, rotation, material.texture_translation, uv).into()
}

// The pictures of the eyes and of the mouth hold several looks (a sheet), one under the other. The texture positions
// of an eye mesh already point at the look that the model shows when nothing animates it (the open eye): the transform
// of the material (scale, translation) and the wrap of the picture (mirror for the right eye) are all that is needed.
// Turning the band of the mesh over, or moving it to another look, gives closed eyes.

/// The box of the texture positions of a mesh: low and high of u, low and high of v.
fn uv_box(mesh: &crate::model::Mesh) -> [f32; 4] {
    let mut b = [f32::MAX, f32::MIN, f32::MAX, f32::MIN];
    for vertex in &mesh.vertices {
        b = [b[0].min(vertex.uv[0]), b[1].max(vertex.uv[0]), b[2].min(vertex.uv[1]), b[3].max(vertex.uv[1])];
    }
    b
}

/// The material, the picture and the opening of the eye that an iris mesh lies on. The eye is the mesh that is not
/// transparent and that covers all the texture positions of the iris. `None` when there is no such mesh, and when the
/// transparent mesh goes all around it: it does not lie on it (a sphere of gas around its core). An iris or an eye, by the
/// name of its material, lies only on an eye: after an export and an import, the texture positions of a part of the body can
/// cover the ones of the eyes.
fn eye_under<'a>(model: &'a Model, textures: &'a HashMap<String, Texture>, iris: &crate::model::Mesh) -> Option<(&'a crate::model::Material, &'a Texture, std::rc::Rc<Vec<bool>>)> {
    if iris.vertices.is_empty() {
        return None;
    }
    let is_eye = |name: &str| name.to_lowercase().contains("eye");
    let own = model.materials.get(iris.material)?.name.to_lowercase();
    let of_an_eye = is_eye(&own) || own.contains("iris");
    let area = uv_box(iris);
    let margin = 0.01;
    // Of the meshes that cover the iris, the eye is the one with the smallest box of texture positions.
    model
        .meshes
        .iter()
        .filter(|mesh| !mesh.hidden)
        .filter_map(|mesh| {
            let material = model.materials.get(mesh.material).filter(|material| !material.transparent && (!of_an_eye || is_eye(&material.name)))?;
            let texture = textures.get(&material.texture)?;
            let b = uv_box(mesh);
            (!mesh.vertices.is_empty() && b[0] <= area[0] + margin && b[1] >= area[1] - margin && b[2] <= area[2] + margin && b[3] >= area[3] - margin).then_some(((b[1] - b[0]) * (b[3] - b[2]), material, texture, mesh))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .filter(|(_, _, _, eye)| !goes_around(iris, eye))
        .map(|(_, material, texture, _)| (material, texture, cached_opening(texture)))
}

/// True when the box of the space of a mesh holds the box of another one and is larger on every side.
fn goes_around(mesh: &crate::model::Mesh, other: &crate::model::Mesh) -> bool {
    let bounds = |mesh: &crate::model::Mesh| {
        mesh.vertices.iter().fold(([f32::MAX; 3], [f32::MIN; 3]), |(low, high), v| (std::array::from_fn(|k| low[k].min(v.position[k])), std::array::from_fn(|k| high[k].max(v.position[k]))))
    };
    let ((low, high), (from, to)) = (bounds(mesh), bounds(other));
    let margin = 0.1 * (0..3).map(|k| to[k] - from[k]).fold(0.0, f32::max);
    (0..3).all(|k| low[k] < from[k] - margin && high[k] > to[k] + margin)
}

thread_local! {
    /// The openings that were found, by picture: the search reads the whole picture, and the drawing is made many times.
    static OPENINGS: std::cell::RefCell<HashMap<(usize, usize, usize, u64), std::rc::Rc<Vec<bool>>>> = std::cell::RefCell::new(HashMap::new());
}

/// `opening`, but found only once for each picture.
fn cached_opening(texture: &Texture) -> std::rc::Rc<Vec<bool>> {
    // A few bytes of the picture tell two pictures apart when a new one takes the place of an old one in memory.
    let step = (texture.rgba.len() / 64).max(1);
    let checksum = texture.rgba.iter().step_by(step).fold(1469598103934665603u64, |hash, &byte| (hash ^ byte as u64).wrapping_mul(1099511628211));
    let key = (texture.rgba.as_ptr() as usize, texture.width, texture.height, checksum);
    OPENINGS.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.len() > 64 {
            cache.clear();
        }
        cache.entry(key).or_insert_with(|| std::rc::Rc::new(opening(texture))).clone()
    })
}

/// The places of the picture of an eye that are not skin. The picture of an eye is the skin around the eyes with the eyes
/// drawn on it, so the color of the skin is the color that most of the pixels have.
fn opening(texture: &Texture) -> Vec<bool> {
    let pixels = || texture.rgba.chunks_exact(4).filter(|p| p[3] >= 128);
    let bucket = |p: &[u8]| (p[0] as usize >> 4) << 8 | (p[1] as usize >> 4) << 4 | (p[2] as usize >> 4);
    let mut counts = vec![0u32; 4096];
    for p in pixels() {
        counts[bucket(p)] += 1;
    }
    let Some(best) = counts.iter().enumerate().max_by_key(|(_, count)| **count).map(|(bucket, _)| bucket) else { return vec![true; texture.width * texture.height] };
    let (mut sum, mut n) = ([0u32; 3], 0u32);
    for p in pixels().filter(|p| bucket(p) == best) {
        for k in 0..3 {
            sum[k] += p[k] as u32;
        }
        n += 1;
    }
    let skin = sum.map(|v| v / n.max(1));
    // Around a dark eye (a black skin) the iris cannot be told from the skin: nothing is cut.
    if (skin[0] * 3 + skin[1] * 6 + skin[2]) / 10 < 80 {
        return vec![true; texture.width * texture.height];
    }
    texture.rgba.chunks_exact(4).map(|p| (0..3).map(|k| (p[k] as i32 - skin[k] as i32).abs()).sum::<i32>() > 40).collect()
}

/// The color of a picture at a place (u, v) with a kind of wrap for each axis. v goes from the top of the picture.
fn sample_wrapped(texture: &Texture, u: f32, v: f32, kinds: [u8; 2]) -> [u8; 4] {
    let column = (wrap(u, kinds[0]) * texture.width as f32).min(texture.width as f32 - 1.0) as usize;
    // The texture positions of the models count from the top of the picture, like its rows.
    let row = (wrap(v, kinds[1]) * texture.height as f32).clamp(0.0, texture.height as f32 - 1.0) as usize;
    let at = (row * texture.width + column) * 4;
    texture.rgba.get(at..at + 4).map_or([200, 0, 200, 255], |p| [p[0], p[1], p[2], p[3]])
}

#[cfg(test)]
mod inside_test {
    use super::*;

    /// A triangle that crosses the plane in front of the point of view is cut: the pieces are in front of it, and their weights
    /// give their corners back.
    #[test]
    fn a_triangle_is_cut_at_the_near_plane() {
        let points = [[0.0, 0.0, -1.0], [1.0, 0.0, 1.0], [-1.0, 0.0, 1.0]];
        let pieces = clip_near(points, 0.1);
        assert_eq!(pieces.len(), 2);
        for (corners, weights) in pieces {
            for (corner, weight) in corners.iter().zip(weights) {
                assert!(corner[2] >= 0.1 - 1e-5);
                let back: [f32; 3] = std::array::from_fn(|axis| weight[0] * points[0][axis] + weight[1] * points[1][axis] + weight[2] * points[2][axis]);
                assert!((0..3).all(|axis| (back[axis] - corner[axis]).abs() < 1e-5));
            }
        }
        assert!(clip_near([[0.0, 0.0, -1.0], [1.0, 0.0, -1.0], [0.0, 1.0, -1.0]], 0.1).is_empty());
    }
}

#[cfg(test)]
mod test {

    use super::*;
    use crate::model::{Material, Mesh, Vertex};

    /// A model that is one triangle with the material 0, whose picture is a red pixel row.
    fn triangle() -> (Model, HashMap<String, Texture>) {
        let vertex = |x: f32, y: f32, u: f32, v: f32| Vertex { position: [x, y, 0.0], normal: [0.0, 0.0, 1.0], uv: [u, v], ..Vertex::default() };
        let mesh = Mesh { material: 0, vertices: vec![vertex(-1.0, -1.0, 0.0, 0.0), vertex(1.0, -1.0, 1.0, 0.0), vertex(0.0, 1.0, 0.5, 1.0)], triangles: vec![[0, 1, 2]], ..Mesh::default() };
        let model = Model { bones: Vec::new(), materials: vec![Material { name: "m".into(), texture: "t".into(), texture_scale: [1.0, 1.0], texture_translation: [0.0, 0.0], texture_wrap: [2, 2], ..Material::default() }], meshes: vec![mesh] };
        let texture = Texture { name: "t".into(), width: 8, height: 8, rgba: [255u8, 0, 0, 255].repeat(64) };
        (model, HashMap::from([("t".to_string(), texture)]))
    }

    #[test]
    fn a_triangle_is_drawn_with_its_picture_and_the_rest_is_transparent() {
        let (model, textures) = triangle();
        let image = render(&model, &textures, &Camera { yaw: 0.0, pitch: 0.0, zoom: 1.0, outline: false, inside: false }, 64, 64);
        assert_eq!(image.len(), 64 * 64 * 4);
        let centre = &image[(32 * 64 + 32) * 4..][..4];
        assert!(centre[0] > 200 && centre[1] == 0 && centre[3] == 255, "{centre:?}");
        assert_eq!(image[3], 0, "the corner is transparent");
        // Without its picture the triangle is grey.
        let grey = render(&model, &HashMap::new(), &Camera::default(), 64, 64);
        assert!(grey.chunks(4).any(|p| p[3] == 255 && p[0] == p[1] && p[1] == p[2]));
    }

    /// The camera of the front view: the point of view is on the +z side, where the models look.
    fn front() -> Camera {
        Camera { yaw: std::f32::consts::PI, pitch: 0.0, zoom: 1.0, outline: false, inside: false }
    }

    /// The number of pixels that the picture covers in its left half and in its right half.
    fn halves(image: &[u8], width: usize) -> (usize, usize) {
        let covered = |right: bool| image.chunks(4).enumerate().filter(|(at, p)| (at % width >= width / 2) == right && p[3] > 0).count();
        (covered(false), covered(true))
    }

    #[test]
    fn the_picture_is_not_a_mirror() {
        let (mut model, textures) = triangle();
        // The triangle is on the +x side of the model: seen from the front, it is on the right of the picture.
        for vertex in &mut model.meshes[0].vertices {
            vertex.position[0] = vertex.position[0] * 0.25 + 0.6;
        }
        let image = render_framed(&model, &textures, &front(), ([0.0; 3], 1.5), 64, 64);
        let (left, right) = halves(&image, 64);
        assert!(left == 0 && right > 0, "{left} pixels on the left, {right} on the right");
        // The same from inside a place, looking at +z: what is at +x is on the left.
        for vertex in &mut model.meshes[0].vertices {
            vertex.position[2] = 3.0;
        }
        let mut corner = model.meshes[0].clone();
        corner.material = 5;
        for vertex in &mut corner.vertices {
            // A point at the other end, so that the point of view stands at x = 0.
            vertex.position = [-0.85, -2.0, -3.0];
        }
        model.meshes.push(corner);
        let inside = Camera { yaw: 0.0, inside: true, ..front() };
        let image = render(&model, &textures, &inside, 64, 64);
        let (left, right) = halves(&image, 64);
        assert!(left > 0 && right == 0, "{left} pixels on the left, {right} on the right");
    }

    #[test]
    fn a_mesh_is_cut_only_by_the_eye_that_it_lies_on() {
        let (mut model, mut textures) = triangle();
        // A transparent green triangle in front of a triangle with a light picture of one color: seen as the picture of an
        // eye, it is skin everywhere.
        textures.get_mut("t").unwrap().rgba = [255u8, 210, 180, 255].repeat(64);
        let green = Texture { name: "green".to_string(), width: 1, height: 1, rgba: vec![0, 255, 0, 255] };
        textures.insert(green.name.clone(), green);
        let mut material = model.materials[0].clone();
        (material.texture, material.transparent, material.state.known) = ("green".to_string(), true, true);
        let mut mesh = model.meshes[0].clone();
        mesh.material = model.materials.len();
        for vertex in &mut mesh.vertices {
            vertex.position[2] += 0.1;
        }
        model.materials.push(material);
        model.meshes.push(mesh);
        let green_seen = |model: &Model| render(model, &textures, &front(), 64, 64).chunks(4).any(|p| p[1] > 100 && p[0] < 50);
        assert!(!green_seen(&model), "a mesh that lies on a skin is not drawn there");
        // An iris lies only on an eye.
        model.materials[1].name = "LIris".to_string();
        assert!(green_seen(&model), "the other mesh is not an eye");
        model.materials[0].name = "Eye".to_string();
        assert!(!green_seen(&model), "the iris is not drawn on the skin around the eye");
        (model.materials[0].name, model.materials[1].name) = ("m".to_string(), "m".to_string());
        // Larger than the mesh under it on every side, like a sphere of gas around its core.
        for (vertex, depth) in model.meshes[1].vertices.iter_mut().zip([-0.5, 0.5, 0.5]) {
            vertex.position = [vertex.position[0] * 1.5, vertex.position[1] * 1.5, depth];
        }
        assert!(green_seen(&model), "the gas is drawn");
    }

    #[test]
    fn the_faces_that_the_material_hides_are_the_right_ones() {
        let (mut model, textures) = triangle();
        let seen = |model: &Model, yaw: f32| render(model, &textures, &Camera { yaw, ..front() }, 64, 64).chunks(4).any(|p| p[3] > 0);
        // The corners of the triangle turn against the clock when it is seen from +z: that side is its front.
        model.materials[0].state.cull = 1;
        assert!(seen(&model, std::f32::consts::PI) && !seen(&model, 0.0), "the back faces are hidden");
        model.materials[0].state.cull = 0;
        assert!(!seen(&model, std::f32::consts::PI) && seen(&model, 0.0), "the front faces are hidden");
    }

    #[test]
    fn a_triangle_near_the_camera_hides_one_behind_it() {
        let (mut model, textures) = triangle();
        // A second triangle in front, with no picture (grey): it must hide the red one at the centre.
        let mut front = model.meshes[0].clone();
        front.material = 5;
        for vertex in &mut front.vertices {
            vertex.position[2] = -0.5;
        }
        model.meshes.push(front);
        let image = render(&model, &textures, &Camera { yaw: 0.0, pitch: 0.0, zoom: 1.0, outline: false, inside: false }, 64, 64);
        let centre = &image[(32 * 64 + 32) * 4..][..4];
        assert_eq!(centre[0], centre[1], "the grey triangle is in front: {centre:?}");
    }

    /// With the dump of the game: the model of a species is read and drawn from four sides. When the variable
    /// GEN6_RENDER_OUT is set, the pictures are written there as PNG files, to look at them.
    #[test]
    fn a_model_of_the_dump_is_read_and_drawn() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = crate::Dump::open(&root).unwrap();
        let garc = crate::Garc::open(&dump.archive(8)).unwrap();
        let parts = |file: usize| -> Vec<Vec<u8>> {
            let bytes = crate::lz::decompress(garc.first_file(file).unwrap()).unwrap();
            let bundle = crate::Bundle::parse(bytes).unwrap();
            (0..bundle.resource_count()).map(|i| bundle.resource(i).unwrap().to_vec()).collect()
        };
        for (name, first) in [("bulbasaur", crate::game::Game::model_file(0)), ("charizard", crate::game::Game::model_file(5))] {
            let model = crate::model::parse_model(&parts(first)[0]).unwrap();
            let textures: HashMap<String, Texture> = crate::model::parse_textures(&parts(first + 2)[0]).unwrap().into_iter().map(|t| (t.name.clone(), t)).collect();
            eprintln!("{name}: {} bones, {} materials, {} meshes, {} textures {:?}", model.bones.len(), model.materials.len(), model.meshes.len(), textures.len(), textures.keys().collect::<Vec<_>>());
            eprintln!("materials {:?}", model.materials);
            assert!(model.meshes.iter().map(|m| m.triangles.len()).sum::<usize>() > 100);
            if let Ok(out) = std::env::var("GEN6_RENDER_OUT") {
                for (side, yaw) in [("front", 0.0f32), ("side", 1.57), ("back", 3.14), ("three_quarters", 0.6)] {
                    let image = render(&model, &textures, &Camera { yaw, pitch: 0.15, zoom: 1.0, outline: false, inside: false }, 400, 400);
                    image::save_buffer(format!("{out}/{name}_{side}.png"), &image, 400, 400, image::ColorType::Rgba8).unwrap();
                }
            }
        }
    }

    #[test]
    fn a_model_fills_the_picture_and_stays_in_it_when_it_turns() {
        // A long flat model and a tall thin one, far from the origin.
        for (wide, tall) in [(20.0f32, 1.0f32), (1.0, 30.0)] {
            let (mut model, textures) = triangle();
            let corner = |x: f32, y: f32| Vertex { position: [100.0 + x * wide, 50.0 + y * tall, 7.0], normal: [0.0, 0.0, 1.0], ..Vertex::default() };
            model.meshes[0].vertices = vec![corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)];
            model.meshes[0].triangles = vec![[0, 1, 2], [0, 2, 3]];
            for yaw in [std::f32::consts::PI, 2.6, 0.4, 5.5] {
                let image = render(&model, &textures, &Camera { yaw, pitch: 0.15, zoom: 1.0, outline: false, inside: false }, 100, 100);
                let drawn: Vec<(usize, usize)> = (0..100 * 100).filter(|at| image[at * 4 + 3] > 0).map(|at| (at % 100, at / 100)).collect();
                assert!(drawn.iter().all(|&(x, y)| x > 0 && x < 99 && y > 0 && y < 99), "{wide} by {tall}, turned {yaw}: it leaves the picture");
                if yaw == std::f32::consts::PI {
                    let size = |values: Vec<usize>| values.iter().max().unwrap() - values.iter().min().unwrap();
                    let largest = size(drawn.iter().map(|p| p.0).collect()).max(size(drawn.iter().map(|p| p.1).collect()));
                    assert!(largest >= 80, "{wide} by {tall}: only {largest} pixels of 100");
                }
            }
        }
    }

    #[test]
    fn the_bounds_hold_the_vertices() {
        let (model, _) = triangle();
        let (centre, radius) = bounds(&model);
        assert_eq!(centre, [0.0, 0.0, 0.0]);
        assert!((radius - (8.0f32).sqrt() / 2.0).abs() < 1e-4);
        assert_eq!(bounds(&Model::default()), ([0.0; 3], 1.0));
    }
}
