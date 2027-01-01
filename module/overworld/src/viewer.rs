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

//! The window: a block in 3D that the user can change.
//!
//! Left click on an object selects it. The keys and the buttons move, copy
//! or delete it. The export writes the block in the folder of the SD card.

use std::collections::HashMap;

use eframe::egui;
use eframe::egui_wgpu::{self, wgpu};
use glam::{Mat4, Vec3, Vec4};
use wgpu::util::DeviceExt;

use crate::bch::{Look, Mix, Mesh, Texture};
use crate::data::picture_of;
use crate::editor::{Editor, Instance};
use crate::events::{self, MapEvents};

/// The size of a tile of the game, in units.
/// The height of the grid of the world in the panel of the map tools.
const GRID_HEIGHT: f32 = 240.0;
const TILE: f32 = 18.0;
/// "Grow" adds the pieces whose box is closer than this to the selection.
const GROW_GAP: f32 = 6.0;

const SHADER: &str = r#"
struct Uniforms { matrix: mat4x4<f32>, params: vec4<f32> };
@group(0) @binding(0) var<uniform> u: Uniforms;
@group(1) @binding(0) var picture: texture_2d<f32>;
@group(1) @binding(1) var smp: sampler;
// A step of the mix of a material (see `gen6_core::model::Stage`).
struct Step { color: vec4<u32>, color_operand: vec4<u32>, alpha: vec4<u32>, alpha_operand: vec4<u32>, save: vec4<u32>, constant: vec4<f32> };
// test: how the opacity is compared (0 no test), with what, 1 for a model that takes a light, 1 for an opaque one.
// counts: the number of steps, 0 for a material with one picture. place: scale and translation of each picture.
// positions: the texture position that each picture reads. turns: the turn of each picture, in radians.
struct Look { test: vec4<f32>, counts: vec4<u32>, buffer: vec4<f32>, place: array<vec4<f32>, 3>, positions: vec4<u32>, turns: vec4<f32>, steps: array<Step, 6> };
@group(1) @binding(2) var<uniform> look: Look;
@group(1) @binding(3) var picture1: texture_2d<f32>;
@group(1) @binding(4) var smp1: sampler;
@group(1) @binding(5) var picture2: texture_2d<f32>;
@group(1) @binding(6) var smp2: sampler;

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) world: vec3<f32>,
    @location(3) uv1: vec2<f32>,
    @location(4) uv2: vec2<f32>,
};

@vertex
fn vs(@location(0) position: vec3<f32>, @location(1) uv: vec2<f32>, @location(2) color: vec4<f32>, @location(3) uv1: vec2<f32>, @location(4) uv2: vec2<f32>) -> Out {
    var out: Out;
    out.position = u.matrix * vec4<f32>(position, 1.0);
    out.uv = uv;
    out.color = color;
    out.world = position;
    out.uv1 = uv1;
    out.uv2 = uv2;
    return out;
}

// Where a picture is read: its texture position, turned around the middle of the picture, then moved and scaled.
fn at(in: Out, unit: u32) -> vec2<f32> {
    let number = look.positions[unit];
    let uv = select(select(in.uv, in.uv1, number == 1u), in.uv2, number == 2u);
    let turn = vec2<f32>(cos(look.turns[unit]), sin(look.turns[unit]));
    let middle = uv - vec2<f32>(0.5);
    let turned = vec2<f32>(turn.x * middle.x - turn.y * middle.y, turn.y * middle.x + turn.x * middle.y) + vec2<f32>(0.5);
    let placed = look.place[unit].xy * (turned - look.place[unit].zw);
    return vec2<f32>(placed.x, select(1.0 - placed.y, placed.y, u.params.x > 0.5));
}

fn picked(value: vec4<f32>, operand: u32) -> vec3<f32> {
    var out = value.rgb;
    switch operand & 14u {
        case 2u: { out = value.aaa; }
        case 4u: { out = value.rrr; }
        case 8u: { out = value.ggg; }
        case 12u: { out = value.bbb; }
        default: {}
    }
    return select(out, vec3<f32>(1.0) - out, (operand & 1u) != 0u);
}

fn picked_alpha(value: vec4<f32>, operand: u32) -> f32 {
    var out = value.a;
    switch operand & 6u {
        case 2u: { out = value.r; }
        case 4u: { out = value.g; }
        case 6u: { out = value.b; }
        default: {}
    }
    return select(out, 1.0 - out, (operand & 1u) != 0u);
}

fn mixed(mode: u32, a: vec3<f32>, b: vec3<f32>, c: vec3<f32>) -> vec3<f32> {
    var out = a;
    switch mode {
        case 1u: { out = a * b; }
        case 2u: { out = a + b; }
        case 3u: { out = a + b - vec3<f32>(0.5); }
        case 4u: { out = a * c + b * (vec3<f32>(1.0) - c); }
        case 5u: { out = a - b; }
        case 6u, 7u: { out = vec3<f32>(dot(a - vec3<f32>(0.5), b - vec3<f32>(0.5)) * 4.0); }
        case 8u: { out = a * b + c; }
        case 9u: { out = min(a + b, vec3<f32>(1.0)) * c; }
        default: {}
    }
    return clamp(out, vec3<f32>(0.0), vec3<f32>(1.0));
}

// The color of a pixel before the tests: the one picture times the color of the vertex, or the steps of the material.
fn color_of(in: Out) -> vec4<f32> {
    let first = textureSample(picture, smp, at(in, 0u));
    let second = textureSample(picture1, smp1, at(in, 1u));
    let third = textureSample(picture2, smp2, at(in, 2u));
    if (look.counts.x == 0u) {
        return first * in.color;
    }
    var previous = in.color;
    var buffer = vec4<f32>(0.0);
    var next_buffer = look.buffer;
    for (var number = 0u; number < look.counts.x; number++) {
        let step = look.steps[number];
        var color: array<vec3<f32>, 3>;
        var alpha: array<f32, 3>;
        for (var k = 0u; k < 3u; k++) {
            var sources = array<u32, 2>(step.color[k], step.alpha[k]);
            var values: array<vec4<f32>, 2>;
            for (var which = 0u; which < 2u; which++) {
                var value = vec4<f32>(0.0);
                switch sources[which] {
                    case 0u: { value = in.color; }
                    // The maps have no light of their own: a step that takes it keeps its color.
                    case 1u: { value = vec4<f32>(1.0); }
                    case 3u: { value = first; }
                    case 4u: { value = second; }
                    case 5u: { value = third; }
                    case 13u: { value = buffer; }
                    case 14u: { value = step.constant; }
                    case 15u: { value = previous; }
                    default: {}
                }
                values[which] = value;
            }
            color[k] = picked(values[0], step.color_operand[k]);
            alpha[k] = picked_alpha(values[1], step.alpha_operand[k]);
        }
        let rgb = mixed(step.color.w, color[0], color[1], color[2]);
        var opacity = mixed(step.alpha.w, vec3<f32>(alpha[0]), vec3<f32>(alpha[1]), vec3<f32>(alpha[2])).x;
        if (step.color.w == 7u) {
            opacity = rgb.x;
        }
        let result = vec4<f32>(min(rgb * f32(1u << step.color_operand.w), vec3<f32>(1.0)), min(opacity * f32(1u << step.alpha_operand.w), 1.0));
        // A saved value is seen by the steps from the second one after it.
        buffer = next_buffer;
        if (number < 4u && number + 1u < look.counts.x) {
            if (look.steps[number + 1u].save.x != 0u) {
                next_buffer = vec4<f32>(result.rgb, next_buffer.a);
            }
            if (look.steps[number + 1u].save.y != 0u) {
                next_buffer.a = result.a;
            }
        }
        previous = result;
    }
    return previous;
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    let shaded = color_of(in);
    // The light of a map is in the colors of its vertices. Only the models of the characters take one here, to be read.
    let normal = normalize(cross(dpdx(in.world), dpdy(in.world)));
    let value = round(shaded.a * 255.0);
    let other = look.test.y;
    var passed = true;
    switch i32(look.test.x) {
        case 2: { passed = value == other; }
        case 3: { passed = value != other; }
        case 4: { passed = value < other; }
        case 5: { passed = value <= other; }
        case 6: { passed = value > other; }
        case 7: { passed = value >= other; }
        default: {}
    }
    if (!passed) {
        discard;
    }
    let light = select(1.0, 0.6 + 0.4 * abs(dot(normal, normalize(vec3<f32>(0.4, 1.0, 0.3)))), look.test.z > 0.5);
    var rgb = shaded.rgb * light;
    if (u.params.y > 0.5) {
        rgb = mix(rgb, vec3<f32>(1.0, 0.85, 0.2), 0.55);
    }
    return vec4<f32>(rgb, select(shaded.a, 1.0, look.test.w > 0.5));
}

// The parts of a mixed mesh that hide what is behind them (a rock): only their depth is kept.
@fragment
fn fs_solid(in: Out) -> @location(0) vec4<f32> {
    if (color_of(in).a < 0.9) {
        discard;
    }
    return vec4<f32>(0.0);
}
"#;

/// The shader of the colored squares that show the tiles.
const TILES_SHADER: &str = r#"
struct Uniforms { matrix: mat4x4<f32>, params: vec4<f32> };
@group(0) @binding(0) var<uniform> u: Uniforms;

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs(@location(0) position: vec3<f32>, @location(1) uv: vec2<f32>, @location(2) color: vec4<f32>) -> Out {
    var out: Out;
    out.position = u.matrix * vec4<f32>(position, 1.0);
    out.color = color + vec4<f32>(uv.x * 0.0, 0.0, 0.0, 0.0);
    return out;
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    return in.color;
}
"#;

#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Vertex {
    position: [f32; 3],
    uv: [f32; 2],
    colour: [u8; 4],
    uv1: [f32; 2],
    uv2: [f32; 2],
}

mod area;
mod cameras;
mod kinds;
mod layers;
mod minimap;
mod chrome;
mod draw;
mod plan;
mod events_view;
mod import_panel;
mod gizmo;
mod floor;
mod grass;
mod modes;
mod cover;
mod playback;
mod transform;

/// What the functions of the viewer need of the window: the graphics.
pub struct Frame {
    state: Option<egui_wgpu::RenderState>,
}

impl Frame {
    pub fn wgpu_render_state(&self) -> Option<&egui_wgpu::RenderState> {
        self.state.as_ref()
    }
}

use chrome::{CamGoal, Commands, Confirm};

/// A mesh of the 3D model of a character, already put in its place.
pub struct PlacedMesh {
    /// What names the picture on the graphics card.
    pub key: String,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub model: std::rc::Rc<crate::models::LoadedModel>,
    pub picture: String,
}

struct GpuPlaced {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    index_count: u32,
    key: String,
}

struct GpuMesh {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    index_count: u32,
    picture: wgpu::BindGroup,
    mix: Mix,
}

/// The triangles of the selected object in one mesh.
struct Highlight {
    mesh: usize,
    indices: wgpu::Buffer,
    count: u32,
}

struct Gpu {
    pipeline: wgpu::RenderPipeline,
    overlay: wgpu::RenderPipeline,
    /// The pipelines of the meshes that are seen through, and of the ones that are added.
    through: wgpu::RenderPipeline,
    added: wgpu::RenderPipeline,
    /// Writes the depth of the solid parts of the meshes that are seen through.
    solid: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    uniform_group: wgpu::BindGroup,
    highlight_uniform: wgpu::Buffer,
    highlight_group: wgpu::BindGroup,
    meshes: Vec<GpuMesh>,
    highlight: Vec<Highlight>,
    tiles_pipeline: wgpu::RenderPipeline,
    /// The squares of the tiles: the buffer and the number of vertices.
    tiles: Option<(wgpu::Buffer, u32)>,
    picture_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// The squares and poles of the events: the buffer and the number of vertices.
    events: Option<(wgpu::Buffer, u32)>,
    /// The 3D models of the characters, and their pictures (kept by name).
    placed: Vec<GpuPlaced>,
    placed_pictures: HashMap<String, wgpu::BindGroup>,
    /// The blocks around the block (read only), already put in their place.
    neighbours: Vec<GpuMesh>,
}

fn buffers(device: &wgpu::Device, mesh: &Mesh) -> (wgpu::Buffer, wgpu::Buffer, u32) {
    let count = mesh.positions.len();
    let vertices: Vec<Vertex> = (0..count)
        .map(|i| Vertex {
            position: mesh.positions[i],
            uv: mesh.uvs.get(i).copied().unwrap_or([0.0, 0.0]),
            colour: mesh.colors.get(i).copied().unwrap_or([255; 4]),
            uv1: mesh.uvs1.get(i).or(mesh.uvs.get(i)).copied().unwrap_or([0.0, 0.0]),
            uv2: mesh.uvs2.get(i).or(mesh.uvs.get(i)).copied().unwrap_or([0.0, 0.0]),
        })
        .collect();
    let indices: Vec<u32> = mesh.indices.iter().copied().filter(|&i| (i as usize) < count).collect();
    let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: bytemuck::cast_slice(&vertices),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let index_buffer = index_buffer(device, &indices);
    (vertex_buffer, index_buffer, indices.len() as u32)
}

fn index_buffer(device: &wgpu::Device, indices: &[u32]) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: bytemuck::cast_slice(indices),
        usage: wgpu::BufferUsages::INDEX,
    })
}

impl Gpu {
    /// Puts the geometry of the meshes in the buffers. The pictures stay.
    fn set_geometry(&mut self, device: &wgpu::Device, meshes: &[(usize, Mesh)]) {
        for (gpu, (_, mesh)) in self.meshes.iter_mut().zip(meshes) {
            let (vertices, indices, count) = buffers(device, mesh);
            gpu.vertices = vertices;
            gpu.indices = indices;
            gpu.index_count = count;
        }
    }

    fn set_tiles(&mut self, device: &wgpu::Device, vertices: &[Vertex]) {
        self.tiles = if vertices.is_empty() {
            None
        } else {
            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("tiles"),
                contents: bytemuck::cast_slice(vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });
            Some((buffer, vertices.len() as u32))
        };
    }

    /// Puts the models of the characters in the buffers. A picture is sent to
    /// the graphics card once.
    fn set_placed_models(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, placed: &[PlacedMesh]) {
        self.set_placed_models_after(device, queue, placed, 0);
    }

    /// Changes the models after the `kept` first ones, which stay as they are.
    fn set_placed_models_after(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, placed: &[PlacedMesh], kept: usize) {
        let mut out = std::mem::take(&mut self.placed);
        out.truncate(kept);
        for item in placed {
            if item.vertices.is_empty() || item.indices.is_empty() {
                continue;
            }
            if !self.placed_pictures.contains_key(&item.key) {
                let (width, height, pixels) = match item.model.textures.get(&item.picture) {
                    Some(t) => (t.width as u32, t.height as u32, t.rgba.clone()),
                    None => (1, 1, name_colour(&item.picture).to_vec()),
                };
                let picture = device.create_texture_with_data(
                    queue,
                    &wgpu::TextureDescriptor {
                        label: Some(&item.key),
                        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                        view_formats: &[],
                    },
                    wgpu::util::TextureDataOrder::LayerMajor,
                    &pixels,
                );
                let view = picture.create_view(&Default::default());
                let group = picture_group(device, &self.picture_layout, [&view; 3], [&self.sampler; 3], &look_words(&Look::default(), true));
                self.placed_pictures.insert(item.key.clone(), group);
            }
            let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: None,
                contents: bytemuck::cast_slice(&item.vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });
            out.push(GpuPlaced { vertices, indices: index_buffer(device, &item.indices), index_count: item.indices.len() as u32, key: item.key.clone() });
        }
        self.placed = out;
    }

    fn set_events(&mut self, device: &wgpu::Device, vertices: &[Vertex]) {
        self.events = if vertices.is_empty() {
            None
        } else {
            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("events"),
                contents: bytemuck::cast_slice(vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });
            Some((buffer, vertices.len() as u32))
        };
    }

    fn set_highlight(&mut self, device: &wgpu::Device, lists: Vec<(usize, Vec<u32>)>) {
        self.highlight = lists
            .into_iter()
            .filter(|(_, indices)| !indices.is_empty())
            .map(|(mesh, indices)| Highlight { mesh, count: indices.len() as u32, indices: index_buffer(device, &indices) })
            .collect();
    }
}

struct SceneCallback {
    /// The characters are drawn also without the marks of the events.
    show_characters: bool,
    /// The viewer whose map is drawn.
    key: u32,
    matrix: Mat4,
    visible: Vec<bool>,
    direct_v: bool,
    show_tiles: bool,
    show_events: bool,
    show_neighbours: bool,
}

impl egui_wgpu::CallbackTrait for SceneCallback {
    fn prepare(
        &self,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &egui_wgpu::ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(gpu) = resources.get::<Gpus>().and_then(|all| all.0.get(&self.key)) {
            let mut values = [0f32; 20];
            values[..16].copy_from_slice(&self.matrix.to_cols_array());
            values[16] = if self.direct_v { 1.0 } else { 0.0 };
            queue.write_buffer(&gpu.uniform, 0, bytemuck::cast_slice(&values));
            values[17] = 1.0;
            queue.write_buffer(&gpu.highlight_uniform, 0, bytemuck::cast_slice(&values));
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &egui_wgpu::CallbackResources,
    ) {
        let Some(gpu) = resources.get::<Gpus>().and_then(|all| all.0.get(&self.key)) else { return };
        let shown = |i: usize| self.visible.get(i).copied().unwrap_or(true);
        pass.set_bind_group(0, &gpu.uniform_group, &[]);
        // The opaque meshes first: the others are mixed with what is already there.
        for mix in [Mix::Opaque, Mix::Through, Mix::Added] {
            pass.set_pipeline(match mix {
                Mix::Opaque => &gpu.pipeline,
                Mix::Through => &gpu.through,
                Mix::Added => &gpu.added,
            });
            let own = gpu.meshes.iter().enumerate().filter(|&(i, _)| shown(i)).map(|(_, mesh)| mesh);
            let around = gpu.neighbours.iter().filter(|_| self.show_neighbours);
            for mesh in own.chain(around).filter(|mesh| mesh.mix == mix && mesh.index_count > 0) {
                pass.set_bind_group(1, &mesh.picture, &[]);
                pass.set_vertex_buffer(0, mesh.vertices.slice(..));
                pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..mesh.index_count, 0, 0..1);
            }
        }
        // The solid parts of the mixed meshes hide the squares of the tiles that are under them.
        pass.set_pipeline(&gpu.solid);
        let own = gpu.meshes.iter().enumerate().filter(|&(i, _)| shown(i)).map(|(_, mesh)| mesh);
        let around = gpu.neighbours.iter().filter(|_| self.show_neighbours);
        for mesh in own.chain(around).filter(|mesh| mesh.mix == Mix::Through && mesh.index_count > 0) {
            pass.set_bind_group(1, &mesh.picture, &[]);
            pass.set_vertex_buffer(0, mesh.vertices.slice(..));
            pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..mesh.index_count, 0, 0..1);
        }
        if self.show_tiles {
            if let Some((buffer, count)) = &gpu.tiles {
                pass.set_pipeline(&gpu.tiles_pipeline);
                pass.set_bind_group(0, &gpu.uniform_group, &[]);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..*count, 0..1);
            }
        }
        if self.show_events || self.show_characters {
            pass.set_pipeline(&gpu.pipeline);
            pass.set_bind_group(0, &gpu.uniform_group, &[]);
            for item in &gpu.placed {
                let Some(picture) = gpu.placed_pictures.get(&item.key) else { continue };
                pass.set_bind_group(1, picture, &[]);
                pass.set_vertex_buffer(0, item.vertices.slice(..));
                pass.set_index_buffer(item.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..item.index_count, 0, 0..1);
            }
            if let Some((buffer, count)) = gpu.events.as_ref().filter(|_| self.show_events) {
                pass.set_pipeline(&gpu.tiles_pipeline);
                pass.set_bind_group(0, &gpu.uniform_group, &[]);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..*count, 0..1);
            }
        }
        if gpu.highlight.is_empty() {
            return;
        }
        pass.set_pipeline(&gpu.overlay);
        pass.set_bind_group(0, &gpu.highlight_group, &[]);
        for h in &gpu.highlight {
            let Some(mesh) = gpu.meshes.get(h.mesh) else { continue };
            if !shown(h.mesh) {
                continue;
            }
            pass.set_bind_group(1, &mesh.picture, &[]);
            pass.set_vertex_buffer(0, mesh.vertices.slice(..));
            pass.set_index_buffer(h.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..h.count, 0, 0..1);
        }
    }
}

/// A color from a name, for the meshes that have no picture.
fn name_colour(name: &str) -> [u8; 4] {
    let mut h: u32 = 2166136261;
    for b in name.bytes() {
        h = (h ^ b as u32).wrapping_mul(16777619);
    }
    [96 + (h & 0x7f) as u8, 96 + ((h >> 8) & 0x7f) as u8, 96 + ((h >> 16) & 0x7f) as u8, 255]
}

/// What each viewer has on the graphics card.
#[derive(Default)]
struct Gpus(HashMap<u32, Gpu>);

fn build_gpu(state: &egui_wgpu::RenderState, meshes: &[(usize, Mesh)], textures: &HashMap<String, Texture>) -> Gpu {
    let device = &state.device;
    let queue = &state.queue;
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("gen6 editor"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let uniform_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: None,
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        }],
    });
    let seen = wgpu::ShaderStages::FRAGMENT;
    let texture = wgpu::BindingType::Texture {
        sample_type: wgpu::TextureSampleType::Float { filterable: true },
        view_dimension: wgpu::TextureViewDimension::D2,
        multisampled: false,
    };
    let sampler_kind = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
    let uniform = wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None };
    let kinds = [texture, sampler_kind, uniform, texture, sampler_kind, texture, sampler_kind];
    let entries: Vec<wgpu::BindGroupLayoutEntry> = kinds.into_iter().enumerate().map(|(binding, ty)| wgpu::BindGroupLayoutEntry { binding: binding as u32, visibility: seen, ty, count: None }).collect();
    let picture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &entries });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: None,
        bind_group_layouts: &[&uniform_layout, &picture_layout],
        push_constant_ranges: &[],
    });
    let attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Unorm8x4, 3 => Float32x2, 4 => Float32x2];
    let make_pipeline = |compare: wgpu::CompareFunction, blend: Option<wgpu::BlendState>| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("gen6 editor"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: "vs",
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &attributes,
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: "fs",
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: state.target_format, blend, write_mask: wgpu::ColorWrites::ALL })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: blend.is_none(),
                depth_compare: compare,
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        })
    };
    let make_depth_pipeline = || {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("gen6 editor"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: "vs",
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &attributes,
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: "fs_solid",
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: state.target_format, blend: None, write_mask: wgpu::ColorWrites::empty() })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        })
    };
    let pipeline = make_pipeline(wgpu::CompareFunction::Less, None);
    // The opacity of the picture of the window stays: only the colors are mixed.
    let keep = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add };
    let mixed = |behind: wgpu::BlendFactor| {
        let color = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::SrcAlpha, dst_factor: behind, operation: wgpu::BlendOperation::Add };
        make_pipeline(wgpu::CompareFunction::LessEqual, Some(wgpu::BlendState { color, alpha: keep }))
    };
    let through = mixed(wgpu::BlendFactor::OneMinusSrcAlpha);
    let added = mixed(wgpu::BlendFactor::One);
    let solid = make_depth_pipeline();
    // The selected object is drawn again on the same triangles.
    let overlay = make_pipeline(wgpu::CompareFunction::LessEqual, None);
    let tiles_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("gen6 editor tiles"),
        source: wgpu::ShaderSource::Wgsl(TILES_SHADER.into()),
    });
    let tiles_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: None,
        bind_group_layouts: &[&uniform_layout],
        push_constant_ranges: &[],
    });
    let tiles_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("gen6 editor tiles"),
        layout: Some(&tiles_layout),
        vertex: wgpu::VertexState {
            module: &tiles_module,
            entry_point: "vs",
            compilation_options: Default::default(),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<Vertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &attributes,
            }],
        },
        fragment: Some(wgpu::FragmentState {
            module: &tiles_module,
            entry_point: "fs",
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: state.target_format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: false,
            depth_compare: wgpu::CompareFunction::LessEqual,
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    });
    let make_uniform = || {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("matrix"),
            size: 80,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &uniform_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }],
        });
        (buffer, group)
    };
    let (uniform, uniform_group) = make_uniform();
    let (highlight_uniform, highlight_group) = make_uniform();
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });

    let gpu_meshes = make_gpu_meshes(device, queue, &picture_layout, meshes, textures);
    Gpu {
        pipeline,
        overlay,
        through,
        added,
        solid,
        uniform,
        uniform_group,
        highlight_uniform,
        highlight_group,
        meshes: gpu_meshes,
        highlight: Vec::new(),
        tiles_pipeline,
        tiles: None,
        picture_layout,
        sampler,
        events: None,
        placed: Vec::new(),
        placed_pictures: HashMap::new(),
        neighbours: Vec::new(),
    }
}

/// The numbers that the shader reads for a material: see `Look` in the shader.
fn look_words(look: &Look, light: bool) -> Vec<[u32; 4]> {
    let (test, value) = look.alpha_test.unwrap_or((0, 0));
    let flag = |on: bool| if on { 1.0f32 } else { 0.0 };
    let floats = |v: [f32; 4]| v.map(f32::to_bits);
    let bytes = |v: [u8; 3], last: u8| [u32::from(v[0]), u32::from(v[1]), u32::from(v[2]), u32::from(last)];
    let (count, buffer) = look.layers.map_or((0, [0; 4]), |(_, count, buffer)| (count, buffer));
    let mut words = vec![
        floats([f32::from(test), f32::from(value), flag(light), flag(look.mix == Mix::Opaque)]),
        [count as u32, 0, 0, 0],
        floats(buffer.map(|c| f32::from(c) / 255.0)),
    ];
    words.extend(look.place.map(floats));
    words.push(bytes(look.positions, 0));
    words.push(floats([look.turns[0], look.turns[1], look.turns[2], 0.0]));
    for number in 0..6 {
        match look.layers {
            Some((steps, _, _)) => {
                let step = steps[number];
                words.push(bytes(step.color_source, step.color_mode));
                words.push(bytes(step.color_operand, step.color_scale.min(2)));
                words.push(bytes(step.alpha_source, step.alpha_mode));
                words.push(bytes(step.alpha_operand, step.alpha_scale.min(2)));
                words.push([u32::from(step.save_color), u32::from(step.save_alpha), 0, 0]);
                words.push(floats(step.constant.map(|c| f32::from(c) / 255.0)));
            }
            None => words.extend([[0; 4]; 6]),
        }
    }
    words
}

/// The pictures of a mesh with its way of being drawn.
fn picture_group(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, views: [&wgpu::TextureView; 3], samplers: [&wgpu::Sampler; 3], words: &[[u32; 4]]) -> wgpu::BindGroup {
    let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(words), usage: wgpu::BufferUsages::UNIFORM });
    let view = wgpu::BindingResource::TextureView;
    let sampler = wgpu::BindingResource::Sampler;
    let resources = [view(views[0]), sampler(samplers[0]), buffer.as_entire_binding(), view(views[1]), sampler(samplers[1]), view(views[2]), sampler(samplers[2])];
    let entries: Vec<wgpu::BindGroupEntry> = resources.into_iter().enumerate().map(|(binding, resource)| wgpu::BindGroupEntry { binding: binding as u32, resource }).collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout, entries: &entries })
}

/// The buffers and the picture of each mesh.
fn make_gpu_meshes(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    picture_layout: &wgpu::BindGroupLayout,
    meshes: &[(usize, Mesh)],
    textures: &HashMap<String, Texture>,
) -> Vec<GpuMesh> {
    let mut gpu_meshes = Vec::new();
    let upload = |name: &str, fallback: [u8; 4]| {
        let (width, height, pixels) = match textures.get(name) {
            Some(t) => (t.width as u32, t.height as u32, t.rgba.clone()),
            None => (1, 1, fallback.to_vec()),
        };
        let picture = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some(name),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &pixels,
        );
        picture.create_view(&Default::default())
    };
    let sampler = |wrap: [u8; 2]| {
        let side = |kind: u8| match kind {
            0 | 1 => wgpu::AddressMode::ClampToEdge,
            3 => wgpu::AddressMode::MirrorRepeat,
            _ => wgpu::AddressMode::Repeat,
        };
        device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: side(wrap[0]),
            address_mode_v: side(wrap[1]),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        })
    };
    for (_, mesh) in meshes {
        let (vertices, indices, index_count) = buffers(device, mesh);
        let [(second, second_wrap), (third, third_wrap)] = &mesh.more_pictures;
        let views = [upload(picture_of(mesh), name_colour(&mesh.material)), upload(second, [255; 4]), upload(third, [255; 4])];
        let samplers = [sampler(mesh.look.wrap), sampler(*second_wrap), sampler(*third_wrap)];
        let group = picture_group(device, picture_layout, [&views[0], &views[1], &views[2]], [&samplers[0], &samplers[1], &samplers[2]], &look_words(&mesh.look, false));
        gpu_meshes.push(GpuMesh { vertices, indices, index_count, picture: group, mix: mesh.look.mix });
    }
    gpu_meshes
}

/// A place of a picture as a .glb file gives it, from its top left corner. `direct_v` is the choice of the view.
fn picture_place(uv: [f32; 2], direct_v: bool) -> [f32; 2] {
    [uv[0], if direct_v { uv[1] } else { 1.0 - uv[1] }]
}

/// Where a ray meets the flat plane at a height.
fn on_plane(origin: Vec3, direction: Vec3, height: f32) -> Option<Vec3> {
    let t = (height - origin.y) / direction.y;
    (direction.y.abs() > 1e-4 && t > 0.0).then(|| origin + direction * t)
}

/// The objects of a block for a .glb file: each object that the editor can move is one, and the rest of the block is its ground.
/// `shift` is the place of the block seen from the open block.
fn block_objects(editor: &Editor, name: &str, shift: [f32; 2], direct_v: bool) -> Vec<crate::gltf_export::Object> {
    // For each object (None: the ground), the triangles of each mesh.
    let mut found: std::collections::BTreeMap<Option<usize>, std::collections::BTreeMap<usize, Vec<u32>>> = Default::default();
    for (number, (_, mesh)) in editor.meshes().iter().enumerate() {
        for triangle in mesh.indices.chunks_exact(3) {
            if triangle.iter().any(|&i| i as usize >= mesh.positions.len()) {
                continue;
            }
            let owner = editor.owner(number, triangle[0] as usize).filter(|&o| editor.instances.get(o).is_some_and(|instance| instance.replaces.is_none()));
            found.entry(owner).or_default().entry(number).or_default().extend_from_slice(triangle);
        }
    }
    found
        .into_iter()
        .map(|(owner, meshes)| {
            let parts = meshes
                .into_iter()
                .map(|(number, triangles)| {
                    let mesh = &editor.meshes()[number].1;
                    // The vertices that these triangles use, each one once.
                    let mut places: HashMap<u32, u32> = HashMap::new();
                    let mut used: Vec<usize> = Vec::new();
                    let indices = triangles
                        .iter()
                        .map(|&i| {
                            *places.entry(i).or_insert_with(|| {
                                used.push(i as usize);
                                used.len() as u32 - 1
                            })
                        })
                        .collect();
                    crate::gltf_export::Part {
                        picture: picture_of(mesh).to_string(),
                        colour: name_colour(&mesh.material),
                        positions: used.iter().map(|&v| [mesh.positions[v][0] + shift[0], mesh.positions[v][1], mesh.positions[v][2] + shift[1]]).collect(),
                        uvs: used.iter().map(|&v| picture_place(mesh.uvs.get(v).copied().unwrap_or_default(), direct_v)).collect(),
                        colours: used.iter().map(|&v| mesh.colors.get(v).copied().unwrap_or([255; 4])).collect(),
                        indices,
                    }
                })
                .collect();
            let name = match owner {
                Some(object) => format!("{name}_object_{object}"),
                None => format!("{name}_ground"),
            };
            crate::gltf_export::Object { name, parts }
        })
        .collect()
}

/// The distance along a ray to a triangle, if the ray hits it.
/// The map of a tile of a world, from the grid of the maps: one cell for 10 x 10 tiles.
fn map_at(matrix: &crate::events::MatrixLayout, tile_x: f32, tile_z: f32) -> Option<usize> {
    const TILES: f32 = 10.0;
    let cells = matrix.width * (crate::events::BLOCK_TILES / TILES as usize);
    let (column, row) = ((tile_x / TILES).floor(), (tile_z / TILES).floor());
    if column < 0.0 || row < 0.0 || column as usize >= cells {
        return None;
    }
    matrix.zones.get(row as usize * cells + column as usize).filter(|&&map| map != 0xFFFF).map(|&map| usize::from(map))
}

fn ray_triangle(origin: Vec3, direction: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Option<f32> {
    let e1 = b - a;
    let e2 = c - a;
    let p = direction.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-9 {
        return None;
    }
    let inv = 1.0 / det;
    let from = origin - a;
    let u = from.dot(p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = from.cross(e1);
    let v = direction.dot(q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = e2.dot(q) * inv;
    (t > 0.0).then_some(t)
}

/// The grounds where wild Pokémon appear: the kind of the tile, and its name. The long grass uses the list "Special grass" of the
/// page Encounter, the others the list "Grass".
const WILD_GROUNDS: [(u32, &str); 7] = [(32, "Grass"), (31, "Ash grass"), (39, "Long grass"), (36, "Cave floor"), (37, "Indoor floor"), (43, "Sand"), (45, "Snow")];

/// The size of a tile, and the number of tiles of a side of a block.
const BLOCK_HALF: f32 = 360.0;
/// How high the squares of the tiles float above the ground.
const TILE_LIFT: f32 = 0.8;

/// The colored squares of the tiles of a block, moved by `offset`.
fn tile_squares(tiles: &[u32], (width, height): (usize, usize), heights: &[f32], offset: [f32; 2], out: &mut Vec<Vertex>) {
    let side = BLOCK_HALF * 2.0 / width as f32;
    for row in 0..height {
        for column in 0..width {
            let (_, colour) = tile_style(tiles[row * width + column]);
            if colour[3] == 0 {
                continue;
            }
            let corner = |i: usize, j: usize| Vertex {
                position: [
                    offset[0] - BLOCK_HALF + side * i as f32,
                    heights[j * (width + 1) + i] + TILE_LIFT,
                    offset[1] - BLOCK_HALF + side * j as f32,
                ],
                uv: [0.0, 0.0],
                colour,
                ..Default::default()
            };
            let (a, b, c, d) = (corner(column, row), corner(column + 1, row), corner(column + 1, row + 1), corner(column, row + 1));
            out.extend_from_slice(&[a, b, c, a, c, d]);
        }
    }
}

/// The tile whose square (see [`tile_squares`]) a ray meets first: column and row.
fn tile_under((width, height): (usize, usize), heights: &[f32], origin: Vec3, direction: Vec3) -> Option<(usize, usize)> {
    let side = BLOCK_HALF * 2.0 / width as f32;
    let corner = |i: usize, j: usize| Vec3::new(-BLOCK_HALF + side * i as f32, heights[j * (width + 1) + i] + TILE_LIFT, -BLOCK_HALF + side * j as f32);
    let mut best: Option<(f32, (usize, usize))> = None;
    for row in 0..height {
        for column in 0..width {
            let (a, b, c, d) = (corner(column, row), corner(column + 1, row), corner(column + 1, row + 1), corner(column, row + 1));
            for distance in [ray_triangle(origin, direction, a, b, c), ray_triangle(origin, direction, a, c, d)].into_iter().flatten() {
                if best.is_none_or(|(nearest, _)| distance < nearest) {
                    best = Some((distance, (column, row)));
                }
            }
        }
    }
    best.map(|(_, tile)| tile)
}

/// The height of the ground at the corners of the tiles, read from the
/// vertices of the ground (fast: no ray). A corner without vertex gets the
/// mean height.
fn corner_heights(editor: &Editor) -> Vec<f32> {
    let (width, height) = editor.grid();
    let side = BLOCK_HALF * 2.0 / width as f32;
    let mut out = vec![f32::NAN; (width + 1) * (height + 1)];
    for (index, (part, mesh)) in editor.meshes().iter().enumerate() {
        if *part != 1 || editor.is_selectable(index) {
            continue;
        }
        for p in &mesh.positions {
            let (fx, fz) = ((p[0] + BLOCK_HALF) / side, (p[2] + BLOCK_HALF) / side);
            let (ix, iz) = (fx.round(), fz.round());
            if (fx - ix).abs() < 0.03 && (fz - iz).abs() < 0.03 && ix >= 0.0 && iz >= 0.0 && ix <= width as f32 && iz <= height as f32 {
                out[iz as usize * (width + 1) + ix as usize] = p[1];
            }
        }
    }
    let known: Vec<f32> = out.iter().copied().filter(|v| !v.is_nan()).collect();
    let mean = if known.is_empty() { 0.0 } else { known.iter().sum::<f32>() / known.len() as f32 };
    out.iter_mut().for_each(|v| if v.is_nan() { *v = mean });
    out
}

/// A color for a map on the grid of the world (the same map has always the same color).
fn zone_colour(zone: u16) -> egui::Color32 {
    let hue = ((zone as u32 * 47) % 360) as f32 / 360.0;
    let (s, v) = (0.50f32, 0.58f32);
    let h6 = hue * 6.0;
    let (i, f) = (h6.floor() as i32 % 6, h6 - h6.floor());
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    let (r, g, b) = match i {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    egui::Color32::from_rgb((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8)
}

/// The name and the color of a tile, from its attribute. The kind of the
/// tile is in the high byte: 0 free to walk, 1 blocked (a zone where one
/// cannot walk, it is not always a wall), 31 to 37 tall grass, 104 to 127 a
/// ledge (a bump of earth that one jumps over), 144 to 159 water. The other
/// kinds are not named yet.
fn tile_style(value: u32) -> (String, [u8; 4]) {
    match value >> 24 {
        0 => ("free to walk".into(), [120, 120, 120, 70]),
        1 => ("blocked (cannot walk)".into(), [235, 50, 50, 120]),
        31..=35 => ("tall grass".into(), [50, 205, 70, 120]),
        id if WILD_GROUNDS.iter().any(|(kind, _)| *kind == id) => (WILD_GROUNDS.iter().find(|(kind, _)| *kind == id).map_or_else(String::new, |(_, name)| name.to_lowercase()), [50, 205, 70, 120]),
        104..=127 => ("ledge (jump)".into(), [245, 160, 40, 140]),
        144..=159 => ("water".into(), [50, 120, 245, 130]),
        id => (format!("other kind {id}"), [205, 80, 225, 120]),
    }
}

/// The file that holds the object that the user copied. It is outside the
/// project, so it works from one block to another (two runs of the tool).
fn clipboard_path() -> std::path::PathBuf {
    std::env::temp_dir().join("gen6_editor_clipboard.msobj")
}

/// What a click hits.
struct Hit {
    point: Vec3,
    owner: Option<usize>,
    /// The mesh of the triangle.
    mesh: usize,
}

struct Row {
    name: String,
    has_picture: bool,
    /// The picture that the mesh is drawn with on the screen.
    picture: String,
    selectable: bool,
}

enum Action {
    /// A change of the selection that the numbers of the panel ask.
    Change(transform::Change),
    /// The Build mode, to add something else.
    Build(modes::What),
    Grow,
    CopyOut,
    Paste,
    SaveProject,
    /// Keeps the maps of now as a new version.
    SaveVersion,
    Save,
    LoadProject,
    Duplicate,
    Delete,
    Undo,
    Redo,
    Nudge([f32; 3]),
    /// Write the blocks that are drawn as a .glb file.
    ExportModels,
    /// Read a .glb file that a 3D program wrote again, and put the objects of the block where it left them.
    ImportModels,
}

pub struct Viewer {
    /// The place of its meshes on the graphics card.
    key: u32,
    /// The camera and the rectangle of the last view of a preview.
    seen: Option<(Mat4, egui::Rect)>,
    /// The graphics of the window.
    state: egui_wgpu::RenderState,
    editor: Editor,
    rows: Vec<Row>,
    visible: Vec<bool>,
    title: String,
    yaw: f32,
    pitch: f32,
    distance: f32,
    target: Vec3,
    direct_v: bool,
    /// The instances that are selected.
    selected: Vec<usize>,
    placing: bool,
    snap: bool,
    /// The events under objects move with the objects.
    events_follow: bool,
    /// The blocked tiles (the collision) under the objects move with them.
    walls_follow: bool,
    status: String,
    export_dir: String,
    matrix: Mat4,
    arc_dir: String,
    /// The file of the project.
    project_path: String,
    /// The name that the next version of the maps will have.
    version_name: String,
    /// True while the user changes the tiles and not the objects.
    tile_mode: bool,
    /// The attribute that the brush gives to the tiles.
    brush: u32,
    brush_size: usize,
    /// The height of the ground at each corner of the tiles.
    heights: Option<Vec<f32>>,
    /// The attributes of all the blocks, with how many tiles have each.
    palette: Vec<(u32, usize)>,
    /// The pictures that the viewer can show (those of the tileset of the block,
    /// and those that dropped objects bring).
    textures: HashMap<String, Texture>,
    /// The names of the pictures that the tileset of the block has.
    tileset_pictures: std::collections::HashSet<String>,
    catalog: CatalogPanel,
    /// True while the user works on the events (characters, warps...).
    events_mode: bool,
    /// Draw a mark on each object that can be moved (in the Select tool).
    show_objects: bool,
    /// What the panel showed at the last frame: an event (true) or an object (false).
    last_focus: bool,
    /// The name of the event under the pointer (shown in the status bar, not in the 3D view).
    hover_event: Option<String>,
    /// The object that is being placed comes from outside (a paste, the catalogue, another block):
    /// the events and the blocked tiles at the place where it was taken are not its own.
    placing_imported: bool,
    /// The folder where the plugin reads its text files, as a text for the panel.
    /// The place (column, row) of the new map in the grid of the world.
    newmap_cell: (usize, usize),
    /// The world whose grid the panel showed. A grid that opens goes to the open block.
    grid_world: Option<usize>,
    /// The new map uses the block that is open (the same ground, shared), not its own copy.
    newmap_share: bool,
    /// Copy one block only, not all the blocks of the map.
    newmap_one_block: bool,
    /// The import of a map of the other pair of games in an empty cell.
    import: import_panel::ImportPanel,
    /// The place name that the new map gets (empty: the one of the map that it copies).
    newmap_name: String,
    /// The map whose settings and scripts the new map copies (a place in the list of the maps of the open block).
    newmap_template: Option<usize>,
    /// The grid and the maps of the world that is open, kept while another block of it opens.
    keep_world: Option<(events::MatrixLayout, Vec<events::MapAt>)>,
    /// The world that gives the ground of the new map (None: the open world), and its grid when it is another one.
    newmap_world: Option<usize>,
    newmap_other: Option<(usize, events::MatrixLayout)>,
    /// The block that gives the ground of the new map (None: the block that is open).
    newmap_block: Option<usize>,
    /// The cell of the grid that opens at the end of the frame (after its block).
    pending_cell: Option<(usize, usize)>,
    /// The events changed since they were written: they are written when the mouse is up.
    events_dirty: bool,
    /// The move, turn or resize that the pointer is making.
    modal: Option<transform::Modal>,
    /// The Build mode and what it adds; None in the Free mode.
    build: Option<modes::What>,
    /// What the Build mode added the last time.
    last_what: modes::What,
    /// The panel shows the tools of the whole map.
    map_tools: bool,
    /// The marks of the objects were switched in the panel.
    marks_changed: bool,
    /// The grid of the world changed and is not written yet.
    matrix_dirty: bool,
    /// Fill: only the tiles that are free to walk.
    /// The event that was copied (Ctrl+C with an event selected).
    event_clip: Option<events_view::EventClip>,
    /// What goes with the object that was copied out (its door...), and with the one that is being placed.
    clipboard_extra: Option<events_view::Furniture>,
    pending_extra: Option<events_view::Furniture>,
    /// The tiles and the objects that the user starred: the keys of the entries.
    favorites: std::collections::HashSet<String>,
    /// True while the tool of the ground tiles works.
    ground_mode: bool,
    /// In the question before clearing a block: free the blocked tiles too.
    clear_blocked: bool,
    /// The tileset to use for the next block that opens (the one of the world).
    tileset_hint: Option<usize>,
    /// What can be undone: the changes of the objects and of the events, in order.
    history: Vec<HistoryEntry>,
    future: Vec<HistoryEntry>,
    /// The events and the props as they were at the end of the last frame (with the block and the map).
    history_base: Option<((usize, usize), MapEvents, Vec<crate::edit::Prop>)>,
    history_depth: usize,
    ev: events_view::EventsState,
    /// All the worlds of the game, for the list of the tilesets.
    worlds: Vec<crate::events::WorldInfo>,
    world_filter: String,
    /// The block or the world that the user asked for: the viewer changes at the end of the frame.
    pending_block: Option<usize>,
    /// The map of the other pair of games that the user asked to import, with the name of its place.
    pending_import: Option<(usize, String)>,
    /// The map that was chosen in the list of the maps: the camera shows it all when it is open.
    fit_map: Option<usize>,
    pending_world: Option<usize>,
    /// The map that another page asked for, and the map to edit once the block that was opened for it is read.
    pending_map: Option<usize>,
    /// The page of Save waits for a click on the ground: the place that the click gave, with its map.
    pub(crate) place_wanted: bool,
    pub(crate) place_picked: Option<gen6_ui::widget::PlacePicked>,
    wanted_map: Option<usize>,
    /// The point of the map under the pointer.
    hover: Option<Vec3>,
    /// Where the camera goes (it moves over a few frames).
    cam_goal: Option<CamGoal>,
    /// The view has no perspective: it looks along an axis.
    ortho: bool,
    /// The drag with Alt that is going on, and whether it already snapped the view.
    snap_drag: Option<(egui::Vec2, bool)>,
    /// The panel of the picture to trace is open.
    plan_open: bool,
    cameras: cameras::Cameras,
    area: area::Area,
    minimap: minimap::Minimap,
    layers: layers::Layers,
    /// The kind of tiles that the table of the "Ground type" tool shows on the map.
    shown_kind: Option<u32>,
    /// The last pass that drew the 3D view.
    view_pass: Option<u64>,
    help_open: bool,
    confirm: Option<Confirm>,
    models: crate::models::ModelBank,
    /// The files of the objects that move in the preview of a scene, what was drawn the last time (the map and its blocks, the
    /// objects and the time), the number of its meshes that stay, and if some of the others move.
    object_files: crate::objects::ObjectFiles,
    object_tileset: Option<(usize, usize)>,
    objects_drawn: Option<((usize, usize, usize), Vec<crate::objects::ObjectState>, f32)>,
    objects_still: usize,
    objects_move: bool,
    npcs: events_view::NpcPanel,
    /// True when the panel shows the tiles.
    /// The tool that draws the map from above.
    draw: draw::DrawState,
    /// True when the panel shows the characters (NPCs).
    npc_tab: bool,
    /// The other blocks of the world that were opened: they keep their changes
    /// until the user writes them (the block that is open is `editor`).
    world: HashMap<usize, Editor>,
    /// The height of the ground at the corners of the tiles of the blocks around.
    neigh_heights: HashMap<usize, Vec<f32>>,
    /// The height tool: Some(+1) lifts the ground, Some(-1) lowers it.
    height_tool: Option<f32>,
    /// How much a stroke lifts or lowers the ground.
    height_step: f32,
    /// The ground changed in this stroke: the heights are measured again when the button is up.
    height_dirty: bool,
    /// The tall grass tool: Some(true) puts grass, Some(false) takes it away.
    grass_tool: Option<bool>,
    /// The sort of grass that the brush puts, and the model that the user imported.
    grass_sort: crate::grass::Sort,
    grass_custom: Option<crate::edit::Portable>,
    /// The picture of the chosen grass, with the sort and the grass picture that it shows.
    grass_preview: Option<((crate::grass::Sort, String), Option<egui::TextureHandle>)>,
    /// The piece of tall grass that the tool puts on one tile.
    grass: Option<crate::edit::Portable>,
}

/// One step of what can be undone: how many changes of the objects it holds,
/// and the events and the props before and after it (when it changed them).
struct HistoryEntry {
    editor_steps: usize,
    before: Option<(MapEvents, Vec<crate::edit::Prop>)>,
    after: Option<(MapEvents, Vec<crate::edit::Prop>)>,
    /// For what gives the block a new editor (a turn, a cut): the other editor, which the undo and the redo swap with.
    block: Option<Box<Editor>>,
    /// The camera zones of a tileset, before and after.
    cameras: Option<(usize, Vec<crate::camera_zones::Zone>, Vec<crate::camera_zones::Zone>)>,
}

/// Where the blocks of a map go in a grid: the first one (top, then left) goes to the chosen cell, and the others keep their
/// places around it. `cells` is in this order. Returns (column, row, block) for each, or why they do not fit.
pub(crate) fn place_blocks(cells: &[(usize, usize, u16)], to: (usize, usize), width: usize, height: usize, ids: &[u16]) -> Result<Vec<(usize, usize, u16)>, String> {
    let Some(&(column, row, _)) = cells.first() else { return Err("the map has no block".into()) };
    cells
        .iter()
        .map(|&(c, r, block)| {
            let x = to.0 as isize + c as isize - column as isize;
            let y = to.1 as isize + r as isize - row as isize;
            if x < 0 || y < 0 || x as usize >= width || y as usize >= height {
                return Err(format!("the cell ({x}, {y}) is out of the grid"));
            }
            let (x, y) = (x as usize, y as usize);
            if ids.get(y * width + x).copied() != Some(0xFFFF) {
                return Err(format!("the cell ({x}, {y}) has a block"));
            }
            Ok((x, y, block))
        })
        .collect()
}

/// The blocks (column, row) that a map has most of, top row first.
pub(crate) fn map_cells(layout: &events::MatrixLayout, map: usize) -> Vec<(usize, usize, u16)> {
    (0..layout.height)
        .flat_map(|row| (0..layout.width).map(move |column| (column, row)))
        .filter_map(|(column, row)| {
            let id = layout.ids.get(row * layout.width + column).copied()?;
            (events::is_block(usize::from(id)) && events_view::map_of_cell(layout, column, row) == Some(map)).then_some((column, row, id))
        })
        .collect()
}

/// The state of the panel of the catalogue.
#[derive(Default)]
struct CatalogPanel {
    entries: Vec<crate::catalog::Entry>,
    /// The thread that builds the catalogue: the number of the block that it
    /// reads, and the result when it ends.
    building: Option<std::sync::Arc<(std::sync::atomic::AtomicUsize, std::sync::Mutex<Option<Result<Vec<crate::catalog::Entry>, String>>>)>>,
    search: String,
    /// The grid shows what is hidden (to bring a model back), and not the objects.
    show_hidden: bool,
    /// What the user sorted by hand, by name: true is hidden. It goes before the sorting of the Studio.
    sorted: HashMap<String, bool>,
    thumbs: HashMap<usize, egui::TextureHandle>,
    tilesets: HashMap<usize, HashMap<String, Texture>>,
    message: String,
    /// Tiles: show only those that this block can take.
    only_fit: bool,
    /// For each entry: can this block take it? (None until computed.)
    fits: Option<Vec<bool>>,
    /// Tiles: show only those that can fill the whole block.
    /// Show only the starred entries.
    fav_only: bool,
    /// The entries that the user made (from the map): their places in `entries`.
    mine: Vec<usize>,
    mine_loaded: bool,
}

/// The folder where the tool keeps its files.
fn config_dir() -> std::path::PathBuf {
    crate::config::folder()
}

/// The key of an entry of the catalogue in the list of the stars.
fn fav_key(entry: &crate::catalog::Entry) -> String {
    format!("o|{}|{}|{}", entry.name, entry.donor, entry.occurrences)
}

fn load_favorites() -> std::collections::HashSet<String> {
    std::fs::read_to_string(config_dir().join("favorites.txt")).map(|text| text.lines().map(String::from).collect()).unwrap_or_default()
}

fn save_favorites(set: &std::collections::HashSet<String>) {
    let mut lines: Vec<&String> = set.iter().collect();
    lines.sort();
    let _ = std::fs::create_dir_all(config_dir());
    let _ = std::fs::write(config_dir().join("favorites.txt"), lines.iter().map(|l| l.as_str()).collect::<Vec<_>>().join("\n"));
}

/// The models that are not objects (pieces of walls, of mountains, of caves, floors, outlines, effects), as sorted by eye: one
/// name a line.
fn hidden_by_studio() -> &'static std::collections::HashSet<&'static str> {
    static NAMES: std::sync::OnceLock<std::collections::HashSet<&'static str>> = std::sync::OnceLock::new();
    NAMES.get_or_init(|| include_str!("hidden_objects.txt").lines().collect())
}

/// The models that look the same and have the same size, one group a line: the grid shows one of each group. (The first of the
/// group that the open block can take, so that a group is never lost.)
fn same_models() -> &'static HashMap<&'static str, Vec<&'static str>> {
    static GROUPS: std::sync::OnceLock<HashMap<&'static str, Vec<&'static str>>> = std::sync::OnceLock::new();
    GROUPS.get_or_init(|| {
        include_str!("same_objects.txt")
            .lines()
            .flat_map(|line| {
                let group: Vec<&str> = line.split('\t').collect();
                group.clone().into_iter().map(move |name| (name, group.clone()))
            })
            .collect()
    })
}

/// True when the grid of the objects does not show a model: the choice of the user, else the sorting of the Studio.
fn is_hidden(name: &str, sorted: &HashMap<String, bool>) -> bool {
    sorted.get(name).copied().unwrap_or_else(|| hidden_by_studio().contains(name) || is_ground_piece(&name.to_lowercase()))
}

/// The choices of the user: `-name` is hidden, `+name` is shown.
fn load_sorted() -> HashMap<String, bool> {
    let text = std::fs::read_to_string(config_dir().join("objects_sorted.txt")).unwrap_or_default();
    text.lines().filter_map(|line| line.strip_prefix('-').map(|name| (name.to_string(), true)).or_else(|| line.strip_prefix('+').map(|name| (name.to_string(), false)))).collect()
}

fn save_sorted(sorted: &HashMap<String, bool>) {
    let mut lines: Vec<String> = sorted.iter().map(|(name, hidden)| format!("{}{name}", if *hidden { '-' } else { '+' })).collect();
    lines.sort();
    let _ = std::fs::create_dir_all(config_dir());
    let _ = std::fs::write(config_dir().join("objects_sorted.txt"), lines.join("\n"));
}

/// The file of the entries that the user made.
fn mine_path() -> std::path::PathBuf {
    config_dir().join("mine_objects.bin")
}

fn save_mine(panel: &CatalogPanel) {
    let list: Vec<crate::catalog::Entry> = panel.mine.iter().filter_map(|&i| panel.entries.get(i).cloned()).collect();
    let _ = std::fs::create_dir_all(config_dir());
    let _ = crate::catalog::save(&list, &mine_path());
}

/// The file where the catalogue is kept, outside the project: it holds data
/// of the game.
fn catalog_path() -> std::path::PathBuf {
    crate::config::folder().join("catalog.bin")
}

/// Says whether a model is a piece of the ground (a border, a shadow, a cliff)
/// and not an object that one puts in a map.
fn is_ground_piece(name: &str) -> bool {
    ["edge", "shadow", "gake", "wave", "kanazumi", "grass_decolate"].iter().any(|word| name.contains(word))
}

impl Viewer {
    pub fn new(
        state: &egui_wgpu::RenderState,
        gen6_dir: &std::path::Path,
        textures: HashMap<String, Texture>,
        editor: Editor,
        title: String,
        arc_dir: String,
    ) -> Result<Self, String> {
        let gpu = build_gpu(state, editor.meshes(), &textures);
        static VIEWERS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let key = VIEWERS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        state.renderer.write().callback_resources.entry::<Gpus>().or_insert_with(Gpus::default).0.insert(key, gpu);
        let rows: Vec<Row> = editor
            .meshes()
            .iter()
            .enumerate()
            .map(|(i, (_, m))| Row {
                name: m.material.clone(),
                has_picture: textures.contains_key(picture_of(m)),
                picture: picture_of(m).to_string(),
                selectable: editor.is_selectable(i),
            })
            .collect();
        let block_id = editor.block_id();
        let arc_for_models = arc_dir.clone();
        // The scripts that the game uses, for the lists (found in the background).
        let arc_for_scripts = arc_dir.clone();
        std::thread::spawn(move || crate::scripts::find_game_scripts(&arc_for_scripts));
        let (mut low, mut high) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for (_, mesh) in editor.meshes() {
            for p in &mesh.positions {
                low = low.min(Vec3::from(*p));
                high = high.max(Vec3::from(*p));
            }
        }
        let target = if low.x <= high.x { (low + high) * 0.5 } else { Vec3::ZERO };
        let early_dir = gen6_dir.to_string_lossy().to_string();
        events::set_sd_dir(&early_dir);
        let default_dir = early_dir.clone();
        Ok(Viewer {
            key,
            seen: None,
            state: state.clone(),
            visible: vec![true; rows.len()],
            rows,
            editor,
            title,
            yaw: 0.8,
            pitch: 0.7,
            distance: 900.0,
            target,
            direct_v: true,
            selected: Vec::new(),
            placing: false,
            snap: true,
            events_follow: true,
            walls_follow: true,
            status: "Click an object to select it.".into(),
            export_dir: default_dir.clone(),
            matrix: Mat4::IDENTITY,
            arc_dir,
            project_path: format!("block_{}.msproj", block_id),
            version_name: String::new(),
            tile_mode: false,
            brush: 0x0100_0021,
            brush_size: 1,
            heights: None,
            palette: Vec::new(),
            tileset_pictures: textures.keys().cloned().collect(),
            textures,
            events_mode: false,
            show_objects: true,
            last_focus: false,
            tileset_hint: None,
            clear_blocked: true,
            favorites: load_favorites(),
            clipboard_extra: None,
            event_clip: None,
            events_dirty: false,
            modal: None,
            build: None,
            last_what: Default::default(),
            map_tools: false,
            marks_changed: false,
            matrix_dirty: false,
            newmap_cell: (0, 0),
            grid_world: None,
            newmap_share: false,
            newmap_one_block: false,
            import: Default::default(),
            newmap_name: String::new(),
            newmap_template: None,
            keep_world: None,
            fit_map: None,
            newmap_world: None,
            newmap_other: None,
            newmap_block: None,
            pending_cell: None,
            placing_imported: false,
            pending_extra: None,
            ground_mode: false,
            hover_event: None,
            history: Vec::new(),
            future: Vec::new(),
            history_base: None,
            history_depth: 0,
            ev: Default::default(),
            worlds: Vec::new(),
            world_filter: String::new(),
            pending_block: None,
            pending_import: None,
            pending_world: None,
            pending_map: None,
            place_wanted: false,
            place_picked: None,
            wanted_map: None,
            hover: None,
            cam_goal: None,
            ortho: false,
            snap_drag: None,
            view_pass: None,
            plan_open: false,
            cameras: Default::default(),
            area: Default::default(),
            minimap: Default::default(),
            layers: Default::default(),
            shown_kind: None,
            help_open: false,
            confirm: None,
            object_files: crate::objects::ObjectFiles::new(&arc_for_models),
            object_tileset: None,
            objects_drawn: None,
            objects_still: 0,
            objects_move: false,
            models: {
                let mut bank = crate::models::ModelBank::new(&arc_for_models);
                // The models of X and Y for ORAS are in `gen6` (or in `gen6_off`, when the folder is switched off).
                bank.set_overrides(vec![
                    crate::plugin_dir::maps(&default_dir, "overworld_model"),
                    std::path::PathBuf::from(format!("{default_dir}_off")).join("overworld_model"),
                ]);
                bank
            },
            npcs: Default::default(),
            catalog: CatalogPanel { sorted: load_sorted(), only_fit: true, ..Default::default() },
            draw: Default::default(),
            npc_tab: false,
            world: HashMap::new(),
            neigh_heights: HashMap::new(),
            grass_tool: None,
            grass_sort: Default::default(),
            grass_custom: None,
            grass_preview: None,
            height_tool: None,
            height_step: 2.0,
            height_dirty: false,
            grass: None,
        })
    }

    /// When an import added meshes (or an undo took them away), the list of
    /// the meshes and their buffers are made again.
    fn sync_meshes(&mut self, frame: &Frame) {
        let count = self.editor.meshes().len();
        // A mesh can also take another picture (the plain grass does, and its undo).
        let same_meshes = count == self.rows.len();
        if same_meshes && self.editor.meshes().iter().zip(&self.rows).all(|((_, m), row)| row.picture == picture_of(m)) {
            return;
        }
        let Some(state) = frame.wgpu_render_state() else { return };
        {
            let mut renderer = state.renderer.write();
            let Some(gpu) = renderer.callback_resources.get_mut::<Gpus>().and_then(|all| all.0.get_mut(&self.key)) else { return };
            let made = make_gpu_meshes(&state.device, &state.queue, &gpu.picture_layout, self.editor.meshes(), &self.textures);
            gpu.meshes = made;
        }
        self.rows = self
            .editor
            .meshes()
            .iter()
            .enumerate()
            .map(|(i, (_, m))| Row {
                name: m.material.clone(),
                has_picture: self.textures.contains_key(picture_of(m)),
                picture: picture_of(m).to_string(),
                selectable: self.editor.is_selectable(i),
            })
            .collect();
        // What was hidden stays hidden while the meshes are the same ones.
        if !same_meshes {
            self.visible = vec![true; count];
        }
    }

    /// The name of a world in the list: its first maps.
    fn world_label(world: &crate::events::WorldInfo) -> String {
        let names: Vec<String> = world
            .maps
            .iter()
            .map(|&z| crate::names::map_name(z))
            .filter(|n| !n.starts_with("Unknow"))
            .take(3)
            .collect();
        let more = if world.maps.len() > 3 { format!(" (+{})", world.maps.len() - 3) } else { String::new() };
        if names.is_empty() { format!("World {}", world.matrix) } else { format!("{}{more}", names.join(", ")) }
    }

    /// The list to choose the world to work on.
    fn world_ui(&mut self, ui: &mut egui::Ui) {
        if self.worlds.is_empty() {
            self.worlds = crate::events::list_worlds(&self.arc_dir).unwrap_or_default();
        }
        let current = self.ev.at().map(|z| z.matrix);
        let selected = current
            .and_then(|m| self.worlds.iter().find(|a| a.matrix == m))
            .map_or("(choose a world)".to_string(), |a| Self::world_label(a));
        let mut pick: Option<usize> = None;
        ui.horizontal(|ui| {
            ui.label(gen6_ui::widget::hint("World"));
            // A list that opens under a button. A click in the search field must not close it:
            // only a click outside, or a choice, does.
            let button = ui.add(egui::Button::new(format!("{selected}   \u{25be}")).min_size(egui::vec2(250.0, 0.0)));
            let popup_id = ui.make_persistent_id("world_popup");
            if button.clicked() {
                ui.memory_mut(|m| m.toggle_popup(popup_id));
            }
            egui::popup_below_widget(ui, popup_id, &button, egui::PopupCloseBehavior::CloseOnClickOutside, |ui| {
                ui.set_min_width(250.0);
                // The place of the choice of the keys in the list that the search leaves.
                let place_id = popup_id.with("place");
                let words: Vec<String> = self.world_filter.to_lowercase().split_whitespace().map(String::from).collect();
                let shown: Vec<(usize, String)> = self
                    .worlds
                    .iter()
                    .filter(|a| {
                        let all_names: String = a.maps.iter().map(|&z| crate::names::map_name(z).to_lowercase()).collect::<Vec<_>>().join(" ");
                        words.iter().all(|w| all_names.contains(w.as_str()))
                    })
                    .map(|a| (a.matrix, format!("{}  [{}]", Self::world_label(a), a.matrix)))
                    .collect();
                let now = shown.iter().position(|(matrix, _)| Some(*matrix) == current).unwrap_or(0);
                let mut place = ui.data(|d| d.get_temp::<usize>(place_id)).unwrap_or(now).min(shown.len().saturating_sub(1));
                let step = gen6_ui::focus::steps(ui, false);
                if let Some(to) = gen6_ui::focus::stepped(place, step, shown.len()) {
                    place = to;
                }
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
                    pick = shown.get(place).map(|(matrix, _)| *matrix);
                    ui.memory_mut(|m| m.close_popup());
                }
                let search = ui.add(egui::TextEdit::singleline(&mut self.world_filter).hint_text("search a map"));
                search.request_focus();
                if search.changed() {
                    place = 0;
                }
                egui::ScrollArea::vertical().max_height(360.0).min_scrolled_height(360.0).show(ui, |ui| {
                    for (at, (matrix, label)) in shown.iter().enumerate() {
                        let row = ui.selectable_label(at == place, label);
                        if at == place && step != 0 {
                            row.scroll_to_me(None);
                        }
                        if row.clicked() {
                            pick = Some(*matrix);
                            ui.memory_mut(|m| m.close_popup());
                        }
                    }
                });
                if ui.memory(|m| m.is_popup_open(popup_id)) {
                    ui.data_mut(|d| d.insert_temp(place_id, place));
                } else {
                    ui.data_mut(|d| d.remove::<usize>(place_id));
                }
            });
        });
        if pick.is_some() {
            self.pending_world = pick;
        }
    }

    /// Does what the user confirmed.
    fn do_confirm(&mut self, what: Confirm, frame: &Frame) {
        match what {
            Confirm::RestoreVersion(number) => self.restore_version(number, frame),
            Confirm::ResetMap => {
                if let Some(at) = self.ev.at().cloned() {
                    let result = crate::events::reset_map(&self.arc_dir, &self.export_dir, at.map);
                    let blocks = crate::events::blocks_of_map(&self.arc_dir, at.matrix, at.map);
                    let mut failed = None;
                    for &id in &blocks {
                        if let Err(e) = self.restore_block(id) {
                            failed = Some(format!("block {id}: {e}"));
                        }
                    }
                    self.reset_events_state();
                    self.finish_reset(frame);
                    self.status = match (result, failed) {
                        (Ok(message), None) => format!("Map {}: {message}; {} blocks come back to the game ({:?}). Start the game again.", at.map, blocks.len(), blocks),
                        (Ok(_), Some(e)) | (Err(e), _) => format!("Cannot reset the map: {e}"),
                    };
                }
            }
            Confirm::ResetWorld => {
                if let Some(at) = self.ev.at().cloned() {
                    let maps: Vec<usize> = self.ev.maps.iter().map(|m| m.map).collect();
                    let mut failed = None;
                    for &map in &maps {
                        if let Err(e) = crate::events::reset_map(&self.arc_dir, &self.export_dir, map) {
                            failed = Some(format!("map {map}: {e}"));
                        }
                    }
                    if let Err(e) = crate::events::reset_matrix(&self.export_dir, at.matrix) {
                        failed = Some(format!("matrix: {e}"));
                    }
                    // The blocks of the game's grid (the matrix of the game, now that the file is gone).
                    let mut count = 0;
                    if let Ok(layout) = crate::events::read_matrix(&self.arc_dir, &self.export_dir, at.matrix) {
                        let mut ids: Vec<usize> = layout.ids.iter().map(|&b| b as usize).filter(|&b| b < 857).collect();
                        ids.sort_unstable();
                        ids.dedup();
                        for id in ids {
                            if let Err(e) = self.restore_block(id) {
                                failed = Some(format!("block {id}: {e}"));
                            }
                            count += 1;
                        }
                    }
                    self.world.clear();
                    self.neigh_heights.clear();
                    self.reset_events_state();
                    self.finish_reset(frame);
                    self.status = match failed {
                        None => format!("The world {} is the world of the game again ({} maps, {count} blocks). Start the game again.", at.matrix, maps.len()),
                        Some(e) => format!("Cannot reset all the world: {e}"),
                    };
                }
            }
            Confirm::ClearBlock => self.clear_block(frame),
            Confirm::CutOutside => self.cut_outside(frame),
            Confirm::RotateRight => self.rotate_block(1, frame),
            Confirm::RotateLeft => self.rotate_block(3, frame),
            Confirm::ResetEvents => {
                let maps: Vec<usize> = self.ev.maps.iter().map(|m| m.map).collect();
                let mut failed = None;
                for &map in &maps {
                    if let Err(e) = crate::events::reset_map(&self.arc_dir, &self.export_dir, map) {
                        failed = Some(format!("map {map}: {e}"));
                    }
                }
                self.history.clear();
                self.future.clear();
                self.reset_events_state();
                self.finish_reset(frame);
                self.status = match failed {
                    None => format!("The events of {} maps are the ones of the game again. Start the game again.", maps.len()),
                    Some(e) => format!("Cannot restore the events: {e}"),
                };
            }
            Confirm::FlattenBlock => {
                self.status = match self.editor.flatten_ground() {
                    Ok(()) => "The terrain is flat. (Undo with Ctrl+Z.)".into(),
                    Err(message) => format!("Cannot flatten the terrain: {message}"),
                };
                self.heights = None;
                self.refresh(frame);
                if self.tile_mode {
                    self.heights = Some(self.ground_heights());
                    self.refresh(frame);
                }
            }
            Confirm::ResetBlock => {
                let id = self.editor.block_id();
                match self.restore_block(id) {
                    Ok(()) => {
                        self.finish_reset(frame);
                        self.status = format!("Block {id} is the block of the game again. Start the game again.");
                    }
                    Err(e) => self.status = format!("Cannot restore the block: {e}"),
                }
            }
            Confirm::ResetMatrix => {
                if let Some(at) = self.ev.at().cloned() {
                    self.status = match crate::events::reset_matrix(&self.export_dir, at.matrix) {
                        Ok(()) => {
                            self.ev.matrix = self.ev.original_matrix.clone();
                            self.ev.neigh_key = None;
                            format!("Matrix {} has the blocks of the game again.", at.matrix)
                        }
                        Err(e) => format!("Cannot reset the matrix: {e}"),
                    };
                    self.refresh_neighbours(frame);
                }
            }
        }
    }

    /// The versions of the maps: keep the files of now, or put back the ones of a version.
    fn versions_ui(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new("Versions of the maps").show(ui, |ui| {
            let root = crate::versions::folder();
            match crate::versions::panel(ui, &crate::versions::list(&root), &mut self.version_name) {
                Some(crate::versions::Request::Save) => self.save_version(),
                Some(crate::versions::Request::Restore(number)) => self.confirm = Some(Confirm::RestoreVersion(number)),
                Some(crate::versions::Request::Delete(number)) => {
                    self.status = match crate::versions::delete(&root, number) {
                        Ok(()) => format!("Version {number} is deleted."),
                        Err(e) => format!("Cannot delete the version: {e}"),
                    };
                }
                None => {}
            }
        });
    }

    /// Keeps the maps of now as the next version.
    fn save_version(&mut self) {
        let saved = self.write_events().and_then(|()| self.write_blocks()).and_then(|()| crate::versions::save(&self.export_dir, &crate::versions::folder(), &self.version_name));
        self.status = match saved {
            Ok(number) => {
                self.version_name.clear();
                format!("Version {number} of the maps is saved.")
            }
            Err(e) => format!("Cannot save the version: {e}"),
        };
    }

    /// Puts a version of the maps back and reads them again.
    fn restore_version(&mut self, number: u32, frame: &Frame) {
        // What waits to be written goes in the version that is kept before.
        let kept = match self.write_events().and_then(|()| self.write_blocks()).and_then(|()| crate::versions::restore(&self.export_dir, &crate::versions::folder(), number)) {
            Ok(kept) => kept,
            Err(e) => {
                self.status = format!("Cannot restore the version: {e}");
                return;
            }
        };
        crate::edit::note_lists_changed();
        self.world.clear();
        self.neigh_heights.clear();
        self.history.clear();
        self.future.clear();
        self.history_base = None;
        (self.events_dirty, self.matrix_dirty) = (false, false);
        // The open block, or one of the game when it was made after the version.
        let open = self.editor.block_id();
        let others = self.ev.matrix.iter().flat_map(|m| m.ids.iter().map(|&b| b as usize)).filter(|&b| b < 857);
        let blocks: Vec<usize> = std::iter::once(open).chain(others).collect();
        let hint = self.ev.at().and_then(|at| crate::events::map_tileset(&self.arc_dir, at.map));
        let loaded = blocks.into_iter().find_map(|id| Some((crate::data::load_scene(&self.arc_dir, id, hint).ok()?, Editor::new(&self.arc_dir, id).ok()?)));
        let Some((scene, mut editor)) = loaded else {
            self.status = "The version is back, but no block can be opened: open the page again.".into();
            return;
        };
        editor.set_tileset(scene.tileset);
        self.tileset_pictures = scene.textures.keys().cloned().collect();
        self.textures = scene.textures;
        self.title = format!("Block {}", editor.block_id());
        self.editor = editor;
        self.rows.clear();
        self.visible.clear();
        self.selected.clear();
        self.placing = false;
        self.heights = None;
        self.draw.object = None;
        self.reset_events_state();
        self.finish_reset(frame);
        self.status = format!("The maps are the ones of version {number}. The maps of before are version {kept}. Start the game again.");
    }

    /// Opens another block in this window (the changes of the block that was
    /// open are kept in its project file).
    fn switch_block(&mut self, block: usize, frame: &Frame) {
        if self.editor.can_undo() {
            if let Ok(text) = self.editor.project_text() {
                let _ = std::fs::write(&self.project_path, text);
            }
        }
        if block == self.editor.block_id() {
            return;
        }
        // The pictures are the ones of the tileset of the world (guessing from the models can pick another one).
        let hint = self.tileset_hint.take().or_else(|| {
            let in_world = self.ev.matrix.as_ref().is_some_and(|m| m.ids.contains(&(block as u16)));
            self.ev.at().filter(|_| in_world).and_then(|at| crate::events::map_tileset(&self.arc_dir, at.map))
        });
        let cached = self.world.remove(&block);
        let loaded = crate::data::load_scene(&self.arc_dir, block, hint).and_then(|scene| {
            let mut editor = match cached {
                Some(editor) => editor,
                None => Editor::new(&self.arc_dir, block)?,
            };
            editor.set_tileset(scene.tileset);
            Ok((scene, editor))
        });
        let (scene, editor) = match loaded {
            Ok(pair) => pair,
            Err(e) => {
                self.status = format!("Cannot open the block {block}: {e}");
                return;
            }
        };
        self.tileset_pictures = scene.textures.keys().cloned().collect();
        self.textures = scene.textures;
        // What the catalogues computed for the block that was open is not true for this one.
        self.catalog.fits = None;
        // The block that was open waits with its changes. Its events are read again from the files: they are written first.
        if let Err(message) = self.write_events() {
            self.status = format!("Save failed: {message}");
            return;
        }
        let left = std::mem::replace(&mut self.editor, editor);
        self.neigh_heights.remove(&left.block_id());
        self.world.insert(left.block_id(), left);
        self.rows.clear();
        self.visible.clear();
        self.selected.clear();
        self.placing = false;
        self.heights = None;
        self.title = format!("Block {block}");
        self.project_path = format!("block_{block}.msproj");
        let keep_show = self.ev.show;
        let keep_radius = self.ev.neigh_radius;
        let keep_only_map = self.ev.only_map;
        self.keep_world = self.ev.matrix.clone().filter(|m| m.ids.contains(&(block as u16))).map(|m| (m, self.ev.maps.clone()));
        self.ev = Default::default();
        self.ev.show = keep_show;
        self.ev.neigh_radius = keep_radius;
        self.ev.only_map = keep_only_map;
        // Look at the middle of the new block.
        let (mut low, mut high) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for (_, mesh) in self.editor.meshes() {
            for p in &mesh.positions {
                low = low.min(Vec3::from(*p));
                high = high.max(Vec3::from(*p));
            }
        }
        if low.x <= high.x {
            self.target = (low + high) * 0.5;
        }
        crate::config::save(&self.arc_dir, block);
        self.events_enter();
        self.refresh(frame);
        self.refresh_neighbours(frame);
        if self.tile_mode {
            self.heights = Some(self.ground_heights());
            self.refresh(frame);
        }
        self.status = format!("Block {block} is open.");
    }

    pub(super) fn can_undo(&self) -> bool {
        !self.history.is_empty() || self.editor.can_undo()
    }

    pub(super) fn can_redo(&self) -> bool {
        !self.future.is_empty() || self.editor.can_redo()
    }

    /// Notes what the user changed in this frame (objects, events, props) as
    /// one step that Ctrl+Z can undo.
    fn track_history(&mut self) {
        let key = (self.editor.block_id(), self.ev.map);
        let depth = self.editor.undo_depth();
        let current = (self.ev.now.clone(), self.editor.props.clone());
        match self.history_base.take() {
            Some((k, events, props)) if k == key && self.ev.loaded => {
                let steps = depth.saturating_sub(self.history_depth);
                let events_changed = events != current.0 || props != current.1;
                if events_changed {
                    self.events_dirty = true;
                }
                if steps > 0 || events_changed {
                    self.history.push(HistoryEntry {
                        editor_steps: steps,
                        before: events_changed.then(|| (events, props)),
                        after: events_changed.then(|| current.clone()),
                        block: None,
                        cameras: None,
                    });
                    self.future.clear();
                    if self.history.len() > 200 {
                        self.history.remove(0);
                    }
                }
            }
            Some(_) => {
                // Another block or map: its history starts here.
                self.history.clear();
                self.future.clear();
            }
            None => {}
        }
        self.history_base = Some((key, current.0, current.1));
        self.history_depth = depth;
    }

    /// Adds the entries that the user made (kept in a file) to the catalogue, once.
    fn ensure_mine(&mut self) {
        let panel = &mut self.catalog;
        if panel.mine_loaded || panel.entries.is_empty() || panel.building.is_some() {
            return;
        }
        panel.mine_loaded = true;
        if let Ok(list) = crate::catalog::load(&mine_path()) {
            for entry in list {
                self.favorites.insert(fav_key(&entry));
                panel.mine.push(panel.entries.len());
                panel.entries.push(entry);
            }
            panel.fits = None;
        }
    }

    /// Puts an entry in the catalogue with a star, and keeps it for the next runs.
    fn add_mine(&mut self, entry: crate::catalog::Entry) -> Result<usize, String> {
        let panel = &mut self.catalog;
        if panel.entries.is_empty() || panel.building.is_some() {
            return Err("the catalogue is not ready: open it (C) and wait for it to load".into());
        }
        let key = fav_key(&entry);
        if let Some(index) = panel.entries.iter().position(|e| fav_key(e) == key) {
            self.favorites.insert(key);
            save_favorites(&self.favorites);
            return Ok(index);
        }
        let index = panel.entries.len();
        panel.entries.push(entry);
        panel.mine.push(index);
        panel.fits = None;
        self.favorites.insert(key);
        save_favorites(&self.favorites);
        save_mine(panel);
        Ok(index)
    }

    /// The grid of the world: click a cell, then put a map in it, open its block or empty it.
    /// Returns true when the button "Make the map here" was pressed.
    fn new_map_ui(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(matrix) = self.ev.matrix.clone() else {
            ui.label("The grid of the world is not read.");
            return false;
        };
        self.newmap_cell.0 = self.newmap_cell.0.min(matrix.width.saturating_sub(1));
        self.newmap_cell.1 = self.newmap_cell.1.min(matrix.height.saturating_sub(1));
        let zone_of = |c: usize, r: usize| matrix.zones.get((r * 4) * matrix.width * 4 + c * 4).copied().unwrap_or(0xFFFF);
        let open = self.ev.at().map(|a| (a.column, a.row));
        // At the first look, the grid shows the open block, and the empty cell next to it is chosen: the new map goes there.
        let world = self.ev.at().map(|a| a.matrix);
        let first_look = self.grid_world != world && open.is_some();
        if first_look {
            self.grid_world = world;
            if let Some((column, row)) = open {
                let empty = (0..matrix.ids.len()).filter(|&at| matrix.ids[at] == 0xFFFF).map(|at| (at % matrix.width, at / matrix.width));
                if let Some(cell) = empty.min_by_key(|&(c, r)| c.abs_diff(column).pow(2) + r.abs_diff(row).pow(2)) {
                    self.newmap_cell = cell;
                }
            }
        }
        gen6_ui::widget::help(ui, "The grid of the world: the number is the block, the color is the map. Click a cell. Drag a block to move it, with its maps and events: on another block, the two change places.");
        // The grid.
        let mut clicked: Option<(usize, usize)> = None;
        let mut moved: Option<((usize, usize), (usize, usize))> = None;
        // A large world scrolls in its own frame: what a cell offers stays in sight under the grid.
        egui::ScrollArea::both().id_salt("world_grid_scroll").max_height(GRID_HEIGHT).auto_shrink([false, true]).show(ui, |ui| {
            egui::Grid::new("world_grid").spacing([2.0, 2.0]).show(ui, |ui| {
                for r in 0..matrix.height {
                    for c in 0..matrix.width {
                        let id = matrix.ids[r * matrix.width + c];
                        let zone = zone_of(c, r);
                        let (text, fill) = if id == 0xFFFF {
                            ("+".to_string(), ui.visuals().faint_bg_color)
                        } else {
                            (if open == Some((c, r)) { format!("{id} \u{25cf}") } else { id.to_string() }, zone_colour(zone))
                        };
                        let selected = self.newmap_cell == (c, r);
                        let mut button = egui::Button::new(egui::RichText::new(text).size(11.0).color(if id == 0xFFFF { ui.visuals().weak_text_color() } else { egui::Color32::WHITE }))
                            .fill(fill)
                            .min_size(egui::vec2(40.0, 26.0));
                        if selected {
                            button = button.stroke(egui::Stroke::new(2.5f32, egui::Color32::from_rgb(255, 225, 60)));
                        }
                        let tip = if id == 0xFFFF {
                            format!("Cell ({c}, {r}): empty")
                        } else {
                            format!("Cell ({c}, {r}): block {id}, map {}{}", events_view::map_name(zone), if open == Some((c, r)) { " (the block that is open)" } else { "" })
                        };
                        let response = ui.add(button.sense(egui::Sense::click_and_drag())).on_hover_text(tip);
                        if first_look && open == Some((c, r)) {
                            response.scroll_to_me(Some(egui::Align::Center));
                        }
                        if response.clicked() {
                            clicked = Some((c, r));
                        }
                        if id != 0xFFFF {
                            response.dnd_set_drag_payload(events_view::DraggedBlock(c, r));
                            if let Some(pointer) = ui.ctx().pointer_interact_pos().filter(|_| response.dragged()) {
                                let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("dragged_block")));
                                let block = egui::Rect::from_center_size(pointer, response.rect.size());
                                painter.rect_filled(block, 4.0, fill.gamma_multiply(0.8));
                                painter.text(block.center(), egui::Align2::CENTER_CENTER, id.to_string(), egui::FontId::proportional(11.0), egui::Color32::WHITE);
                            }
                        }
                        if response.dnd_hover_payload::<events_view::DraggedBlock>().is_some_and(|from| (from.0, from.1) != (c, r)) {
                            ui.painter().rect_stroke(response.rect, 3.0, egui::Stroke::new(2.5_f32, egui::Color32::from_rgb(255, 225, 60)));
                        }
                        if let Some(from) = response.dnd_release_payload::<events_view::DraggedBlock>().filter(|from| (from.0, from.1) != (c, r)) {
                            moved = Some(((from.0, from.1), (c, r)));
                        }
                    }
                    ui.end_row();
                }
            });
        });
        if let Some((from, to)) = moved {
            self.newmap_cell = to;
            self.move_block(from, to);
            return false;
        }
        if let Some(cell) = clicked {
            self.newmap_cell = cell;
            // A click on a block of the grid goes to it: the map of that block opens.
            let id = matrix.ids.get(cell.1 * matrix.width + cell.0).copied().unwrap_or(0xFFFF);
            if events::is_block(usize::from(id)) && open != Some(cell) {
                if id as usize != self.editor.block_id() {
                    self.pending_block = Some(id as usize);
                }
                self.pending_cell = Some(cell);
            }
        }
        // The maps, with their colors.
        let mut zones: Vec<u16> = matrix.zones.iter().copied().filter(|z| *z != 0xFFFF).collect();
        zones.sort_unstable();
        zones.dedup();
        ui.horizontal_wrapped(|ui| {
            for z in &zones {
                ui.label(egui::RichText::new(format!("\u{25a0} {}", events_view::map_name(*z))).color(zone_colour(*z)));
            }
        });
        ui.separator();
        // The cell that is chosen.
        let (c, r) = self.newmap_cell;
        let slot = r * matrix.width + c;
        let id = matrix.ids.get(slot).copied().unwrap_or(0xFFFF);
        if id != 0xFFFF {
            let zone = zone_of(c, r);
            ui.label(format!("Cell ({c}, {r}): block {id}, map {}.", events_view::map_name(zone)));
            ui.horizontal(|ui| {
                if ui.button("Open this block").on_hover_text("Edit this cell: the view goes there").clicked() {
                    if id as usize != self.editor.block_id() {
                        self.pending_block = Some(id as usize);
                    }
                    self.pending_cell = Some((c, r));
                }
                if ui.button("Add the missing pictures").on_hover_text("A block taken from another world needs its pictures in the tileset of this world, or the game stops (black screen)").clicked() {
                    let map = self.ev.at().map_or(0, |a| a.map);
                    self.status = match self.bring_pictures(id as usize, map) {
                        Ok(message) => format!("{message} Start the game again."),
                        Err(message) => format!("Cannot add the pictures: {message}"),
                    };
                }
                if ui.button("Empty this cell").on_hover_text("Takes the block out of the grid (the cell has no ground and no map)").clicked() {
                    let mut layout = matrix.clone();
                    layout.ids[slot] = 0xFFFF;
                    for dz in 0..4 {
                        for dx in 0..4 {
                            let at = (r * 4 + dz) * layout.width * 4 + c * 4 + dx;
                            if let Some(z) = layout.zones.get_mut(at) {
                                *z = 0xFFFF;
                            }
                        }
                    }
                    self.status = match events::write_matrix_override(&self.arc_dir, &self.export_dir, self.ev.at().map_or(1, |a| a.matrix), &layout) {
                        Ok(_) => {
                            self.ev.matrix = Some(layout);
                            self.ev.neigh_key = None;
                            format!("The cell ({c}, {r}) is empty. Start the game again.")
                        }
                        Err(message) => format!("Cannot empty the cell: {message}"),
                    };
                }
            });
            // A map that the Studio made: it can take the camera zones of the map that it copies.
            if zone >= 536 {
                self.camera_zones_ui(ui, usize::from(zone), &matrix);
            }
            return false;
        }
        // An empty cell: choose the map to put in it.
        if let Some((map, name)) = self.import.ui(ui, gen6_core::game::Game::current().is_x_y()) {
            self.pending_import = Some((map, name));
        }
        ui.label(format!("Cell ({c}, {r}) is empty. Choose the map to put in it: it becomes a new map that copies it."));
        // Any map of the game can be copied, sorted by world.
        if self.worlds.is_empty() {
            self.worlds = crate::events::list_worlds(&self.arc_dir).unwrap_or_default();
        }
        let Some(here) = self.ev.at().map(|a| (a.map, a.matrix)) else { return false };
        let before = self.newmap_template.unwrap_or(here.0);
        let mut template = before as u16;
        ui.horizontal(|ui| {
            gen6_ui::picker::picker(ui, "newmap_template", &events_view::map_name(template), 260.0, &mut template, None, || {
                self.worlds
                    .iter()
                    .map(|w| gen6_ui::picker::Group {
                        title: format!("{} [{}]", Self::world_label(w), w.matrix),
                        entries: w.maps.iter().map(|&map| (map as u16, events_view::map_name(map as u16))).collect(),
                    })
                    .collect()
            });
            ui.label("Map to put here");
        });
        let template = usize::from(template);
        if template != before || self.newmap_block.is_none() {
            self.newmap_template = Some(template);
            self.follow_ground(template, here.1, &matrix);
        }
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.newmap_name).desired_width(260.0).char_limit(30).hint_text("The name of the copied map"));
            ui.label("Name of the place");
        });
        let cells = self.blocks_of_template(template, here.1, &matrix);
        let mut fits = true;
        if cells.len() > 1 {
            let mut all = !self.newmap_one_block;
            let numbers = cells.iter().map(|b| b.2.to_string()).collect::<Vec<_>>().join(", ");
            gen6_ui::widget::checkbox(ui, &mut all, &format!("All the blocks of the map ({numbers})"));
            self.newmap_one_block = !all;
            if all {
                match place_blocks(&cells, (c, r), matrix.width, matrix.height, &matrix.ids) {
                    Ok(places) => {
                        let places = places.iter().map(|p| format!("({}, {})", p.0, p.1)).collect::<Vec<_>>().join(" ");
                        ui.label(egui::RichText::new(format!("They fill the cells {places}.")).weak());
                    }
                    Err(why) => {
                        fits = false;
                        ui.colored_label(ui.visuals().warn_fg_color, format!("They do not fit here: {why}."));
                    }
                }
            }
        }
        egui::CollapsingHeader::new("Ground and options").default_open(false).show(ui, |ui| {
            // The ground can come from any world: the blocks are the same files for all of them.
            if self.worlds.is_empty() {
                self.worlds = crate::events::list_worlds(&self.arc_dir).unwrap_or_default();
            }
            let current_world = self.ev.at().map_or(1, |a| a.matrix);
            let world = self.newmap_world.unwrap_or(current_world);
            let mut picked_world = world;
            let world_text = self.worlds.iter().find(|w| w.matrix == world).map_or_else(|| gen6_ui::picker::numbered(world, gen6_ui::picker::max_of(self.worlds.iter().map(|w| w.matrix)), "World"), |w| gen6_ui::picker::numbered(w.matrix, gen6_ui::picker::max_of(self.worlds.iter().map(|w| w.matrix)), &Self::world_label(w)));
            let combo = gen6_ui::menu::ComboBox::from_label("Ground from the world").selected_text(world_text).width(260.0).show_ui(ui, |ui| {
                for w in &self.worlds {
                    gen6_ui::widget::menu_value(ui, &mut picked_world, w.matrix, gen6_ui::picker::numbered(w.matrix, gen6_ui::picker::max_of(self.worlds.iter().map(|w| w.matrix)), &Self::world_label(w)));
                }
            });
            let values: Vec<_> = self.worlds.iter().map(|w| w.matrix).collect();
            gen6_ui::focus::combo_arrows(ui, &combo.response, &mut picked_world, &values);
            if picked_world != world || self.newmap_world.is_none() && self.newmap_other.is_none() {
                self.newmap_other = if picked_world == current_world { None } else { events::read_matrix(&self.arc_dir, &self.export_dir, picked_world).ok().map(|l| (picked_world, l)) };
            }
            if picked_world != world {
                self.newmap_world = Some(picked_world);
                self.newmap_block = None;
            }
            let layout_of_ground = match &self.newmap_other {
                Some((w, l)) if *w == picked_world && picked_world != current_world => l.clone(),
                _ => matrix.clone(),
            };
            let mut blocks: Vec<u16> = layout_of_ground.ids.iter().copied().filter(|b| *b != 0xFFFF).collect();
            blocks.sort_unstable();
            blocks.dedup();
            let chosen = self.newmap_block.filter(|b| blocks.contains(&(*b as u16))).or(blocks.first().map(|b| *b as usize)).unwrap_or(self.editor.block_id());
            let label = |id: u16| {
                let cell = layout_of_ground.ids.iter().position(|b| *b == id).unwrap_or(0);
                let zone = layout_of_ground.zones.get(((cell / layout_of_ground.width) * 4) * layout_of_ground.width * 4 + (cell % layout_of_ground.width) * 4).copied().unwrap_or(0xFFFF);
                if zone == 0xFFFF { format!("block {id}") } else { format!("block {id} ({})", events_view::map_name(zone)) }
            };
            let mut picked = chosen as u16;
            let combo = gen6_ui::menu::ComboBox::from_label("Ground: the block to copy or to share").selected_text(label(picked)).show_ui(ui, |ui| {
                for id in &blocks {
                    gen6_ui::widget::menu_value(ui, &mut picked, *id, label(*id));
                }
            });
            gen6_ui::focus::combo_arrows(ui, &combo.response, &mut picked, &blocks);
            self.newmap_block = Some(picked as usize);
            if picked_world != current_world {
                ui.label(egui::RichText::new("This block is from another world: it has the pictures of that world, so some textures can be wrong here.").weak());
            }
            ui.checkbox(&mut self.newmap_share, "Share the ground of this block (no copy)").on_hover_text("The new map uses the same block: a change of the ground shows in both places. Else the block has its own copy.");
        });
        ui.add_enabled(fits, egui::Button::new("Make the map here")).on_hover_text("Makes the blocks, the grid of the world and the events of the new map").clicked()
    }

    /// The blocks that the copy of a map takes, with their places in the world of the map. One block or none when only one is
    /// asked, or when the ground comes from another world than the one of the map.
    fn blocks_of_template(&self, template: usize, here: usize, current: &events::MatrixLayout) -> Vec<(usize, usize, u16)> {
        let world = self.worlds.iter().find(|w| w.maps.contains(&template)).map_or(here, |w| w.matrix);
        if self.newmap_world.unwrap_or(here) != world {
            return Vec::new();
        }
        let layout = match &self.newmap_other {
            Some((other, layout)) if *other == world && world != here => layout,
            _ if world == here => current,
            _ => return Vec::new(),
        };
        map_cells(layout, template)
    }

    /// The ground follows the map that is copied: its world and the first block that it has most of.
    fn follow_ground(&mut self, map: usize, current_world: usize, current: &events::MatrixLayout) {
        let world = self.worlds.iter().find(|w| w.maps.contains(&map)).map_or(current_world, |w| w.matrix);
        let other = (world != current_world).then(|| events::read_matrix(&self.arc_dir, &self.export_dir, world).ok()).flatten();
        let layout = other.as_ref().unwrap_or(current);
        let usable = |slot: &usize| events::is_block(usize::from(layout.ids[*slot]));
        let slots = 0..layout.ids.len();
        let owned = slots.clone().filter(usable).find(|&slot| events_view::map_of_cell(layout, slot % layout.width, slot / layout.width) == Some(map));
        let block = owned.or_else(|| slots.clone().find(usable)).map(|slot| usize::from(layout.ids[slot]));
        self.newmap_block = block;
        self.newmap_world = Some(world);
        self.newmap_other = other.map(|layout| (world, layout));
    }

    /// Makes a new map: a block (a copy of the open block), the cells of the grid that belong to
    /// the map, and the file of the map.
    fn create_map(&mut self, frame: &Frame) {
        let result: Result<String, String> = (|| {
            let at = self.ev.at().cloned().ok_or("no map is open")?;
            let mut layout = self.ev.matrix.clone().ok_or("the grid of the world is not read")?;
            let (c, r) = self.newmap_cell;
            if layout.ids.get(r * layout.width + c).copied() != Some(0xFFFF) {
                return Err("this cell has a block".into());
            }
            if layout.zones.len() != layout.width * 4 * layout.height * 4 {
                return Err("this world has no grid of maps in its file".into());
            }
            let sd = self.export_dir.clone();
            let zone = events::new_map_numbers(&sd)
                .into_iter()
                .find(|z| !layout.zones.contains(&(*z as u16)))
                .ok_or("no number of map is free")?;
            let template = self.newmap_template.unwrap_or(at.map);
            // All the blocks of the map that is copied, else the one that is chosen.
            let mut cells = self.blocks_of_template(template, at.matrix, &layout);
            if self.newmap_one_block || cells.len() < 2 {
                let source = self.newmap_block.filter(|b| events::is_block(*b)).unwrap_or(self.editor.block_id());
                cells = vec![(c, r, source as u16)];
            }
            let places = place_blocks(&cells, (c, r), layout.width, layout.height, &layout.ids)?;
            // 1. The ground: each block has its copy, under the number of a free block (or the same block when shared).
            let mut sources: Vec<usize> = cells.iter().map(|cell| usize::from(cell.2)).collect();
            sources.sort_unstable();
            sources.dedup();
            let copies: Vec<usize> = if self.newmap_share {
                sources.clone()
            } else {
                events::new_block_numbers(&sd).into_iter().filter(|b| !layout.ids.contains(&(*b as u16))).take(sources.len()).collect()
            };
            if copies.len() < sources.len() {
                return Err("no number of block is free: tick \"Share the ground of this block\"".into());
            }
            // The blocks to copy are read before the first copy takes the place of a block of the window.
            if !self.newmap_share {
                for (&source, &block) in sources.iter().zip(&copies) {
                    if source == self.editor.block_id() {
                        self.editor.export_as(&sd, block)?;
                    } else if let Some(editor) = self.world.get(&source) {
                        editor.export_as(&sd, block)?;
                    } else {
                        Editor::new(&self.arc_dir, source)?.export_as(&sd, block)?;
                    }
                }
                for &block in &copies {
                    // A block of this number that was open before (the empty block of the test world) is not the new one: it
                    // would be drawn in its place, and a change of it would write over the copy.
                    self.world.remove(&block);
                    self.neigh_heights.remove(&block);
                    if !sources.contains(&block) && block == self.editor.block_id() {
                        self.editor = Editor::new(&self.arc_dir, block)?;
                    }
                }
            }
            // The pictures of the blocks that this world does not have.
            let mut pictures = Vec::new();
            for &source in &sources {
                let said = self.bring_pictures(source, at.map)?;
                if !pictures.contains(&said) {
                    pictures.push(said);
                }
            }
            let pictures = pictures.join(" ");
            // 2. The grid: the blocks, and the 4 x 4 cells of each block belong to the new map.
            for &(x, y, source) in &places {
                let of = sources.iter().position(|&s| s == usize::from(source)).ok_or("a block is missing")?;
                layout.ids[y * layout.width + x] = copies[of] as u16;
                for dz in 0..4 {
                    for dx in 0..4 {
                        layout.zones[(y * 4 + dz) * layout.width * 4 + x * 4 + dx] = zone as u16;
                    }
                }
            }
            events::write_matrix_override(&self.arc_dir, &sd, at.matrix, &layout)?;
            // The views of the camera that the copied map has at some places.
            let mut from = self.cells_of_map(template);
            if cells.len() == 1 {
                from.retain(|cell| cell.2 == cells[0].2);
                from.truncate(1);
            }
            let from: Vec<(usize, usize)> = from.iter().map(|cell| (cell.0, cell.1)).collect();
            self.cameras.save(&self.arc_dir, &self.export_dir)?;
            self.cameras.forget_written();
            let camera = if from.is_empty() { String::new() } else { self.bring_camera_zones(template, at.map, &from, (places[0].0, places[0].1))? };
            let pictures = format!("{pictures} {camera}");
            // 3. The file of the map: a copy of the file of the chosen map, in this world, with no event.
            events::write_zone_pack(&self.arc_dir, &sd, zone, template, at.map, &MapEvents::default())?;
            // 4. Its name, when the user gave one.
            let name = self.newmap_name.trim();
            if !name.is_empty() {
                events::set_place_name(&self.arc_dir, &sd, zone, name)?;
            }
            // 5. Its settings in the table of all the maps, which the game reads.
            events::write_zone_table(&self.arc_dir, &sd, zone)?;
            let numbers = |list: &[usize]| list.iter().map(usize::to_string).collect::<Vec<_>>().join(", ");
            let ground = if self.newmap_share { format!("with the block {} (shared)", numbers(&sources)) } else { format!("with the block {}, a copy of the block {}", numbers(&copies), numbers(&sources)) };
            Ok(format!("The map {zone} is made in the cell ({c}, {r}) of the world {}, {ground}. {} {pictures} Start the game again.", at.matrix, if name.is_empty() { "Its place name is the one of the copied map.".to_string() } else { format!("Its place name is {name}.") }))
        })();
        match result {
            Ok(message) => {
                self.status = message;
                self.history.clear();
                self.future.clear();
                self.reset_events_state();
                self.finish_reset(frame);
            }
            Err(message) => self.status = format!("Cannot make the map: {message}"),
        }
    }

    /// Makes a new map in the chosen cell from a map of the other pair of games.
    fn import_map(&mut self, map: usize, name: &str, frame: &Frame) {
        let result: Result<String, String> = (|| {
            let at = self.ev.at().cloned().ok_or("no map is open")?;
            let layout = self.ev.matrix.clone().ok_or("the grid of the world is not read")?;
            let source = self.import.source().ok_or("the other game is not open")?;
            // The camera zones that are changed in the window go to the card before the import reads them.
            self.cameras.save(&self.arc_dir, &self.export_dir)?;
            self.cameras.forget_written();
            let place = crate::import::Place { arc_dir: &self.arc_dir, sd_dir: &self.export_dir, matrix: at.matrix, layout: &layout, cell: self.newmap_cell, world_map: at.map, name };
            let imported = crate::import::run(source, map, &place)?;
            for block in &imported.blocks {
                // A block of this number that was open before is not the new one.
                self.world.remove(block);
                self.neigh_heights.remove(block);
            }
            // The import changes the tileset of the world and can add props.
            self.models.forget_props();
            self.object_files = crate::objects::ObjectFiles::new(&self.arc_dir);
            self.objects_drawn = None;
            Ok(imported.message)
        })();
        match result {
            Ok(message) => {
                self.status = message;
                self.history.clear();
                self.future.clear();
                self.reset_events_state();
                self.finish_reset(frame);
            }
            Err(message) => self.status = format!("Cannot import the map: {message}"),
        }
    }

    /// Keeps the selected objects in the catalogue, with a star.
    fn favorite_selection(&mut self) {
        let Some((low, high)) = self.selection_box() else {
            self.status = "Select an object first.".into();
            return;
        };
        let portable = match self.editor.portable_of_many(&self.selected) {
            Ok(portable) => portable,
            Err(message) => {
                self.status = format!("Cannot keep it: {message}");
                return;
            }
        };
        let Some(preview) = self.editor.preview_of_instances(&self.selected, low, high) else {
            self.status = "Cannot keep an object that comes from another block: keep the original.".into();
            return;
        };
        let mut names: Vec<String> = Vec::new();
        for &i in &self.selected {
            for (name, _) in self.editor.instance_parts(i) {
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        let block = self.editor.block_id();
        let tileset = self.ev.at().and_then(|at| crate::events::map_tileset(&self.arc_dir, at.map));
        let entry = crate::catalog::Entry { name: names.join(" + "), portable, preview, tileset, donor: block, occurrences: 1, variants: 1, blocks: vec![block] };
        self.status = match self.add_mine(entry) {
            Ok(_) => "The object is in the catalogue with a star (Catalogue > Objects, \u{2605} only).".into(),
            Err(message) => format!("Cannot keep it: {message}"),
        };
    }

    /// Empties the open block: the objects, the tall grass and the events of
    /// the maps that are in it.
    fn clear_block(&mut self, frame: &Frame) {
        self.selected.clear();
        self.placing = false;
        let objects = self.editor.change(|v| {
            for instance in v.iter_mut() {
                if instance.replaces.is_none() {
                    instance.deleted = true;
                }
            }
        });
        let grass = objects.and_then(|_| self.editor.clear_grass()).and_then(|_| self.editor.clear_ledges());
        // The door models of the block go too.
        let doors = self.editor.props.len();
        if doors > 0 {
            if let Err(message) = self.editor.set_props(Vec::new()) {
                self.status = format!("Cannot take the door models away: {message}");
            }
        }
        if let Err(message) = grass {
            self.status = format!("Cannot clear the block: {message}");
            self.refresh(frame);
            return;
        }
        // The tiles: no more grass for the encounters, and (when asked) no more blocked tiles.
        let (width, height) = self.editor.grid();
        let plain = self.plain_value();
        let free_blocked = self.clear_blocked;
        self.editor.begin_stroke();
        for row in 0..height {
            for column in 0..width {
                let kind = self.editor.tiles[row * width + column] >> 24;
                if (31..=37).contains(&kind) || (104..=127).contains(&kind) || (free_blocked && kind == 1) {
                    self.editor.paint(column, row, 1, plain);
                }
            }
        }
        self.editor.end_stroke();
        // The events whose tile is in this block, in every map of the world.
        let mut removed = 0;
        if let Some(at) = self.ev.at().cloned() {
            let (x0, z0) = ((at.column * crate::events::BLOCK_TILES) as i32, (at.row * crate::events::BLOCK_TILES) as i32);
            let inside = |x: i32, z: i32| x >= x0 && x < x0 + crate::events::BLOCK_TILES as i32 && z >= z0 && z < z0 + crate::events::BLOCK_TILES as i32;
            let tile = crate::events::TILE as i32;
            let clean = |events: &mut MapEvents| {
                let before = events.signs.len() + events.triggers.len() + events.warps.len() + events.characters.len();
                events.signs.retain(|s| !inside(s.x as i32, s.z as i32));
                events.triggers.retain(|t| !inside(t.x as i32, t.z as i32));
                events.warps.retain(|w| !inside((w.x as i32).div_euclid(tile), (w.z as i32).div_euclid(tile)));
                events.characters.retain(|c| !inside(c.x as i32, c.z as i32));
                before - (events.signs.len() + events.triggers.len() + events.warps.len() + events.characters.len())
            };
            removed += clean(&mut self.ev.now);
            for other in self.ev.others.iter_mut().flatten() {
                removed += clean(&mut other.1);
            }
            self.ev.selected = None;
            self.events_save();
        }
        self.refresh(frame);
        self.status = format!("Block {} is clear: no object, no grass, no ledge, {doors} door models, {removed} events taken away.", self.editor.block_id());
    }

    /// Gives a block back to the game: its file is taken off the SD card and
    /// the changes in the window are dropped (the open block is read again).
    fn restore_block(&mut self, id: usize) -> Result<(), String> {
        let folder = crate::plugin_dir::maps(&self.export_dir, "land");
        let file = folder.join(format!("{id}.bin"));
        if file.exists() {
            std::fs::remove_file(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            crate::edit::remove_index(&folder, id)?;
        }
        self.world.remove(&id);
        self.neigh_heights.remove(&id);
        if id == self.editor.block_id() {
            let hint = self.ev.at().and_then(|at| crate::events::map_tileset(&self.arc_dir, at.map));
            let scene = crate::data::load_scene(&self.arc_dir, id, hint)?;
            let mut editor = Editor::new(&self.arc_dir, id)?;
            editor.set_tileset(scene.tileset);
            self.editor = editor;
            self.rows.clear();
            self.visible.clear();
            self.selected.clear();
            self.placing = false;
                self.heights = None;
        }
        Ok(())
    }

    /// Reads the events and the grid of the blocks again (after a reset).
    fn reset_events_state(&mut self) {
        let (show, radius, only_map) = (self.ev.show, self.ev.neigh_radius, self.ev.only_map);
        self.ev = Default::default();
        self.ev.show = show;
        self.ev.neigh_radius = radius;
        self.ev.only_map = only_map;
        self.events_enter();
    }

    /// Sends the scene again after a reset.
    fn finish_reset(&mut self, frame: &Frame) {
        self.ev.neigh_key = None;
        self.refresh(frame);
        if self.tile_mode {
            self.heights = Some(self.ground_heights());
            self.refresh(frame);
        }
        self.refresh_neighbours(frame);
    }

    /// Says which cell of the grid of the world the open block is in (a block that is in two cells
    /// has the first one when it is opened by its number).
    fn set_current_cell(&mut self, (column, row): (usize, usize), frame: &Frame) {
        let changed = self.ev.maps.iter().any(|m| m.column != column || m.row != row);
        if !changed {
            return;
        }
        for m in self.ev.maps.iter_mut() {
            m.column = column;
            m.row = row;
        }
        self.ev.neigh_key = None;
        self.refresh(frame);
        self.refresh_neighbours(frame);
    }

    /// The row that gives a new map the camera zones of a map of the game.
    fn camera_zones_ui(&mut self, ui: &mut egui::Ui, map: usize, matrix: &events::MatrixLayout) {
        if self.worlds.is_empty() {
            self.worlds = crate::events::list_worlds(&self.arc_dir).unwrap_or_default();
        }
        let mut template = self.newmap_template.unwrap_or(map) as u16;
        let mut copy = false;
        ui.horizontal(|ui| {
            gen6_ui::picker::picker(ui, "camera_zones_of", &events_view::map_name(template), 200.0, &mut template, None, || {
                self.worlds
                    .iter()
                    .map(|w| gen6_ui::picker::Group {
                        title: format!("{} [{}]", Self::world_label(w), w.matrix),
                        entries: w.maps.iter().map(|&map| (map as u16, events_view::map_name(map as u16))).collect(),
                    })
                    .collect()
            });
            copy = ui.button("Copy its camera zones").on_hover_text("The places where the camera takes another view. Choose the map that this one copies").clicked();
        });
        self.newmap_template = Some(usize::from(template));
        if !copy {
            return;
        }
        let from: Vec<(usize, usize)> = self.cells_of_map(usize::from(template)).iter().map(|cell| (cell.0, cell.1)).collect();
        let Some(first) = map_cells(matrix, map).first().copied() else { return };
        let Some(here) = self.ev.at().map(|a| a.map) else { return };
        // The copy writes the file of the zones: what was changed here goes in it first.
        if let Err(message) = self.cameras.save(&self.arc_dir, &self.export_dir) {
            self.status = format!("Cannot write the camera zones: {message}");
            return;
        }
        self.cameras.forget_written();
        self.status = match self.bring_camera_zones(usize::from(template), here, &from, (first.0, first.1)) {
            Ok(message) => format!("{message} Start the game again."),
            Err(message) => format!("Cannot copy the camera zones: {message}"),
        };
    }

    /// The blocks (column, row) of a map in the world that has it.
    fn cells_of_map(&mut self, map: usize) -> Vec<(usize, usize, u16)> {
        if self.worlds.is_empty() {
            self.worlds = crate::events::list_worlds(&self.arc_dir).unwrap_or_default();
        }
        let here = self.ev.at().map(|a| a.matrix);
        let Some(world) = self.worlds.iter().find(|w| w.maps.contains(&map)).map(|w| w.matrix).or(here) else { return Vec::new() };
        let layout = match &self.ev.matrix {
            Some(layout) if here == Some(world) => layout.clone(),
            _ => match events::read_matrix(&self.arc_dir, &self.export_dir, world) {
                Ok(layout) => layout,
                Err(_) => return Vec::new(),
            },
        };
        map_cells(&layout, map)
    }

    /// Gives a map the camera zones of the map that it copies: the blocks `from` of that map are now at `to` and after.
    /// `dest_map` is a map of the world that gets them. Returns what it did.
    fn bring_camera_zones(&self, template: usize, dest_map: usize, from: &[(usize, usize)], to: (usize, usize)) -> Result<String, String> {
        const PART: usize = 3;
        let source = events::map_tileset(&self.arc_dir, template).ok_or("the tileset of the map is not found")?;
        let dest = events::map_tileset(&self.arc_dir, dest_map).ok_or("the tileset of the world is not found")?;
        let (source_pack, _) = crate::data::tileset_pack(&self.arc_dir, source)?;
        let (_, source_parts) = gen6_core::bundle::split(&source_pack)?;
        let folder = crate::plugin_dir::maps(&self.export_dir, "area");
        let file = folder.join(format!("{dest}.bin"));
        let (pack, compressed) = match std::fs::read(&file) {
            Ok(bytes) if !bytes.is_empty() => {
                if bytes.first() == Some(&0x11) { (gen6_core::lz::decompress(&bytes)?, true) } else { (bytes, false) }
            }
            _ => crate::data::tileset_pack(&self.arc_dir, dest)?,
        };
        let (_, parts) = gen6_core::bundle::split(&pack)?;
        let (Some(from_part), Some(to_part)) = (source_parts.get(PART), parts.get(PART)) else { return Ok("The map has no camera zone.".into()) };
        let Some((part, came)) = crate::camera_zones::copy(from_part, to_part, from, to) else { return Ok("The map has no camera zone.".into()) };
        let made = gen6_core::bundle::replace_part(&pack, PART, &part)?;
        let bytes = if compressed { gen6_core::lz::compress_lz11(&made) } else { made };
        std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        gen6_core::write_whole(&file, &bytes).map_err(|e| format!("{}: {e}", file.display()))?;
        crate::edit::write_index(&folder, dest, bytes.len())?;
        Ok(format!("{came} camera zones came with the map."))
    }

    /// Puts in the tileset of a world the pictures that a block needs and the tileset does not have
    /// (a block taken from another world): without them the game stops when it loads the block.
    /// Returns what it did. `dest_map` is a map of the world that gets the block.
    fn bring_pictures(&self, block: usize, dest_map: usize) -> Result<String, String> {
        let dest = events::map_tileset(&self.arc_dir, dest_map).ok_or("the tileset of the world is not found")?;
        let meshes = crate::edit::EditableBlock::load(&self.arc_dir, block)?.meshes;
        let mut names: Vec<String> = meshes.iter().map(|(_, m)| m.texture.clone()).filter(|n| !n.is_empty()).collect();
        names.sort();
        names.dedup();
        // The pictures of the other tilesets that use this block.
        let mut blobs: Vec<crate::bch_edit::TextureBlob> = Vec::new();
        let mut tilesets: Vec<usize> = Vec::new();
        for at in events::maps_of_block(&self.arc_dir, block)? {
            if let Some(t) = events::map_tileset(&self.arc_dir, at.map) {
                if t != dest && !tilesets.contains(&t) {
                    tilesets.push(t);
                }
            }
        }
        for t in tilesets {
            let wanted: Vec<String> = names.iter().filter(|n| !blobs.iter().any(|b| &b.name == *n)).cloned().collect();
            if let Ok(found) = crate::data::tileset_texture_blobs(&self.arc_dir, t, &wanted) {
                blobs.extend(found);
            }
        }
        if blobs.is_empty() {
            return Ok("The tileset has all the pictures of the block.".into());
        }
        // The tileset as the SD card has it (with the pictures that were added before), else the game's.
        let folder = crate::plugin_dir::maps(&self.export_dir, "area");
        let file = folder.join(format!("{dest}.bin"));
        let (pack, compressed) = match std::fs::read(&file) {
            Ok(bytes) if !bytes.is_empty() => {
                if bytes.first() == Some(&0x11) { (gen6_core::lz::decompress(&bytes)?, true) } else { (bytes, false) }
            }
            _ => crate::data::tileset_pack(&self.arc_dir, dest)?,
        };
        let (_, parts) = gen6_core::bundle::split(&pack)?;
        let part = parts.get(crate::data::TILESET_PICTURES).ok_or("the tileset has no pictures")?;
        let bigger = crate::bch_edit::add_textures(part, &blobs)?;
        if bigger.len() == part.len() {
            return Ok("The tileset has all the pictures of the block.".into());
        }
        let mut padded = bigger;
        padded.resize(padded.len().div_ceil(gen6_core::bundle::ALIGNMENT) * gen6_core::bundle::ALIGNMENT, 0);
        let made = gen6_core::bundle::replace_part(&pack, crate::data::TILESET_PICTURES, &padded)?;
        let bytes = if compressed { gen6_core::lz::compress_lz11(&made) } else { made };
        std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        gen6_core::write_whole(&file, &bytes).map_err(|e| format!("{}: {e}", file.display()))?;
        crate::edit::write_index(&folder, dest, bytes.len())?;
        Ok(format!("{} pictures added to the tileset {dest} ({} bytes{}).", blobs.len(), bytes.len(), if bytes.len() > 860_000 { ", maybe too big for the game" } else { "" }))
    }

    /// When the block of the open cell is also in other cells of the world, gives this cell a block
    /// of its own (a free block of the test world, which the open block's copy will fill) and
    /// writes the grid of the world. Returns the new number, or None when the block was not shared.
    fn own_block_for_cell(&mut self) -> Result<Option<usize>, String> {
        let at = self.ev.at().cloned().ok_or("no map is open")?;
        let mut layout = self.ev.matrix.clone().ok_or("the grid of the world is not read")?;
        let slot = at.row * layout.width + at.column;
        let id = layout.ids.get(slot).copied().ok_or("the cell is outside the grid")?;
        if layout.ids.iter().filter(|b| **b == id).count() < 2 {
            return Ok(None);
        }
        let free = events::recyclable_blocks(&self.arc_dir)
            .into_iter()
            .find(|b| !layout.ids.contains(&(*b as u16)))
            .ok_or("this block is used by other cells and no block of the test world is free to give this cell its own copy")?;
        layout.ids[slot] = free as u16;
        events::write_matrix_override(&self.arc_dir, &self.export_dir, at.matrix, &layout)?;
        self.ev.matrix = Some(layout);
        self.ev.neigh_key = None;
        self.editor.set_block_id(free);
        Ok(Some(free))
    }

    /// Shows the open block again after its editor was replaced by another one.
    fn reload_block(&mut self, frame: &Frame) {
        let id = self.editor.block_id();
        self.world.remove(&id);
        self.neigh_heights.remove(&id);
        // The next frame takes the events as they are now: no step of the undo comes from this change.
        self.history_base = None;
        self.rows.clear();
        self.visible.clear();
        self.selected.clear();
        self.placing = false;
        self.heights = None;
        self.ev.neigh_key = None;
        self.refresh(frame);
        self.refresh_neighbours(frame);
        if self.tile_mode {
            self.heights = Some(self.ground_heights());
            self.refresh(frame);
        }
    }

    /// Makes one step of the undo of a change that gave the block a new editor.
    fn keep_for_undo(&mut self, before: Editor, frame: &Frame) {
        self.history.push(HistoryEntry { editor_steps: 0, before: None, after: None, block: Some(Box::new(before)), cameras: None });
        self.future.clear();
        self.reload_block(frame);
    }

    /// Puts the other editor of the block in place (undo or redo of a turn or a cut). Returns the one that was there.
    fn swap_block(&mut self, mut other: Box<Editor>, frame: &Frame) -> Box<Editor> {
        other.write_again();
        std::mem::swap(&mut self.editor, &mut *other);
        self.reload_block(frame);
        other
    }

    /// Cuts what goes out of the square of the block.
    fn cut_outside(&mut self, frame: &Frame) {
        match self.editor.cut_outside() {
            Ok((removed, before)) => {
                self.keep_for_undo(before, frame);
                self.status = format!("What went out of the block is cut ({removed} triangles, and the objects outside). Ctrl+Z to go back.");
            }
            Err(message) => self.status = format!("Cannot cut the block: {message}"),
        }
    }

    /// Turns the open block by quarter turns around its centre.
    fn rotate_block(&mut self, quarters: usize, frame: &Frame) {
        let cell = self.ev.at().map_or((0, 0), |a| (a.column, a.row));
        // A block that other cells use too would turn there as well: this cell gets its own copy first.
        let shared = match self.own_block_for_cell() {
            Ok(new) => new,
            Err(message) => {
                self.status = format!("Cannot turn the block: {message}");
                return;
            }
        };
        match self.editor.rotate_block(quarters, cell) {
            Ok(before) => {
                self.keep_for_undo(before, frame);
                self.status = format!("{}The block is turned (ground, objects, grass, collision, tiles, door models). The events (characters, signs, warps, triggers) did not turn. Ctrl+Z to go back.", shared.map_or(String::new(), |b| format!("This cell has its own block now ({b}); the other cells keep theirs. ")));
            }
            Err(message) => self.status = format!("Cannot turn the block: {message}"),
        }
    }

    /// True when the page has changes that are not written.
    pub(crate) fn unsaved(&self) -> bool {
        self.events_dirty || self.cameras.unsaved() || self.editor.pending() || self.world.values().any(Editor::pending)
    }

    /// Writes the blocks that have changes. A block that cannot be written keeps its changes. The text is what the user must
    /// read about a block that the game cannot take.
    fn write_blocks(&mut self) -> Result<(), String> {
        let dir = &self.export_dir;
        let mut result = Ok(());
        for editor in std::iter::once(&mut self.editor).chain(self.world.values_mut()) {
            if editor.pending() {
                match editor.export(dir) {
                    Ok(message) => {
                        editor.mark_written();
                        if message.contains("THE GAME") || message.contains("TOO BIG") {
                            result = Err(format!("block {}: {message}", editor.block_id()));
                        }
                    }
                    Err(message) => result = Err(format!("block {}: {message}", editor.block_id())),
                }
            }
        }
        result
    }

    /// Writes the events and the scripts that have changes.
    fn write_events(&mut self) -> Result<(), String> {
        if self.events_dirty {
            self.events_dirty = false;
            self.events_save_with(false);
        }
        Ok(())
    }

    /// The Save button.
    pub(crate) fn save(&mut self) {
        self.status.clear();
        match self.write_events().and_then(|()| self.write_blocks()).and_then(|()| self.cameras.save(&self.arc_dir, &self.export_dir)) {
            Ok(()) if self.status.is_empty() => self.status = "Saved. Start the game again.".into(),
            Ok(()) => {}
            Err(message) => self.status = format!("Save failed: {message}"),
        }
    }

    /// The block of the world under a ray, when it is not the open block: the
    /// block, and how far it is from the open block. Only the blocks that are
    /// drawn can be reached.
    fn enter_world_block(&mut self, origin: Vec3, direction: Vec3, frame: &Frame) -> Option<Vec3> {
        let (block, shift, cell) = self.block_under_ray(origin, direction)?;
        let old_target = self.target;
        // (The same block can be in two cells of the world: then only the cell that is open changes.)
        if block != self.editor.block_id() {
            self.switch_block(block, frame);
        }
        self.set_current_cell(cell, frame);
        self.target = old_target - shift;
        Some(shift)
    }

    /// The other block of the world that a ray goes through at the height of
    /// the target of the camera, with the shift of that block from this one.
    /// Only the blocks that are drawn can be reached.
    fn block_under_ray(&self, origin: Vec3, direction: Vec3) -> Option<(usize, Vec3, (usize, usize))> {
        if !self.draws_around() || direction.y.abs() < 1e-4 {
            return None;
        }
        let t = (self.target.y - origin.y) / direction.y;
        if t <= 0.0 {
            return None;
        }
        let point = origin + direction * t;
        let (dx, dz) = (((point.x + 360.0) / 720.0).floor() as i32, ((point.z + 360.0) / 720.0).floor() as i32);
        if !self.world_cells().iter().any(|&(_, x, z)| (x, z) == (dx, dz)) {
            return None;
        }
        let at = self.ev.at()?;
        let matrix = self.ev.matrix.as_ref()?;
        let (column, row) = (at.column as i32 + dx, at.row as i32 + dz);
        if column < 0 || row < 0 || column as usize >= matrix.width || row as usize >= matrix.height {
            return None;
        }
        let id = *matrix.ids.get(row as usize * matrix.width + column as usize)? as usize;
        crate::events::is_block(id).then(|| (id, Vec3::new(dx as f32 * 720.0, 0.0, dz as f32 * 720.0), (column as usize, row as usize)))
    }

    /// The .glb file of the blocks that are drawn: the open block and the blocks around it, with the build models that they
    /// place. Gives the number of objects too.
    fn map_models(&mut self) -> Result<(usize, Vec<u8>), String> {
        let mut blocks: Vec<(usize, i32, i32)> = vec![(self.editor.block_id(), 0, 0)];
        blocks.extend(self.world_cells());
        let at = self.ev.at().cloned();
        let tileset = at.as_ref().and_then(|at| crate::events::map_tileset(&self.arc_dir, at.map));
        // The pictures of the tileset of the map, then the ones of the open block (an import can bring more).
        let mut textures = tileset.and_then(|tileset| crate::data::tileset_textures(&self.arc_dir, tileset).ok()).unwrap_or_default();
        for (name, texture) in &self.textures {
            textures.insert(name.clone(), texture.clone());
        }
        let mut objects = Vec::new();
        for (place, &(id, dx, dz)) in blocks.iter().enumerate() {
            let opened;
            let editor = if place == 0 {
                &self.editor
            } else if let Some(editor) = self.world.get(&id) {
                editor
            } else {
                opened = crate::editor::Editor::new(&self.arc_dir, id)?;
                &opened
            };
            let shift = [dx as f32 * BLOCK_HALF * 2.0, dz as f32 * BLOCK_HALF * 2.0];
            // The same block can be in two places of a world: the names say the place.
            let name = if place == 0 { format!("block_{id}") } else { format!("block_{id}_at_{dx}_{dz}") };
            objects.extend(block_objects(editor, &name, shift, self.direct_v));
            if let (Some(at), Some(tileset)) = (&at, tileset) {
                for (number, prop) in editor.props.iter().enumerate() {
                    let Some(model) = self.models.load_prop(prop.kind, tileset) else { continue };
                    let centre = [crate::events::tile_to_local(prop.x / crate::events::TILE, at.column), crate::events::tile_to_local(prop.z / crate::events::TILE, at.row)];
                    let (sin, cos) = prop.turn[1].sin_cos();
                    let parts = model
                        .meshes
                        .iter()
                        .map(|mesh| {
                            let picture = format!("model {} {}", prop.kind, mesh.picture);
                            if let Some(texture) = model.textures.get(&mesh.picture) {
                                textures.entry(picture.clone()).or_insert_with(|| texture.clone());
                            }
                            let positions: Vec<[f32; 3]> = mesh
                                .positions
                                .iter()
                                .map(|p| {
                                    let [x, y, z] = [p[0] * prop.scale[0], p[1] * prop.scale[1], p[2] * prop.scale[2]];
                                    [centre[0] + x * cos + z * sin, prop.y + y, centre[1] - x * sin + z * cos]
                                })
                                .collect();
                            let count = positions.len();
                            let uvs = (0..count).map(|v| picture_place(mesh.uvs.get(v).copied().unwrap_or_default(), self.direct_v)).collect();
                            let indices = mesh.indices.chunks_exact(3).filter(|t| t.iter().all(|&i| (i as usize) < count)).flatten().copied().collect();
                            crate::gltf_export::Part { picture, colour: name_colour(&mesh.picture), positions, uvs, colours: vec![[255; 4]; count], indices }
                        })
                        .collect();
                    objects.push(crate::gltf_export::Object { name: format!("{name}_model_{}_{number}", prop.kind), parts });
                }
            }
        }
        let count = objects.len();
        crate::gltf_export::glb(&objects, &textures).map(|file| (count, file))
    }

    /// Opens a world: its first block.
    fn switch_world(&mut self, matrix: usize, frame: &Frame) {
        match crate::events::read_matrix(&self.arc_dir, &self.export_dir, matrix) {
            Ok(layout) => match layout.ids.iter().find(|&&b| crate::events::is_block(b as usize)) {
                Some(&block) => {
                    self.tileset_hint = crate::events::maps_of_matrix(&self.arc_dir, matrix).ok().and_then(|maps| maps.first().and_then(|&m| crate::events::map_tileset(&self.arc_dir, m)));
                    self.switch_block(block as usize, frame)
                }
                None => self.status = "This world has no block.".into(),
            },
            Err(e) => self.status = format!("Cannot read the matrix: {e}"),
        }
    }

    /// The number of the map that is edited.
    pub(crate) fn current_map(&self) -> Option<usize> {
        self.ev.at().map(|at| at.map)
    }

    /// The place that the user clicks: the tiles of the map under the ground, and the height. Gives it to the page that asked.
    fn pick_place(&mut self, origin: Vec3, direction: Vec3) {
        let Some(hit) = self.ground_hit(origin, direction) else {
            self.status = "Click on the ground.".to_string();
            return;
        };
        let (Some(at), Some(map)) = (self.ev.at(), self.current_map()) else { return };
        let point = hit.point;
        let tile_x = crate::events::local_to_tile(point.x, at.column);
        let tile_z = crate::events::local_to_tile(point.z, at.row);
        // A block can hold parts of several maps: the one of the clicked place, not the open one.
        let map = self.ev.matrix.as_ref().and_then(|matrix| map_at(matrix, tile_x, tile_z)).unwrap_or(map);
        self.place_picked = Some(gen6_ui::widget::PlacePicked { map: map as u16, tile_x, tile_z, height: point.y });
    }

    /// Opens a map at the next frame: its world, and a block that has a part of it.
    pub(crate) fn show_map(&mut self, map: usize) {
        self.pending_map = Some(map);
    }

    fn go_to_map(&mut self, map: usize, frame: &Frame) {
        if self.current_map() == Some(map) {
            return;
        }
        if self.worlds.is_empty() {
            self.worlds = crate::events::list_worlds(&self.arc_dir).unwrap_or_default();
        }
        let Some(world) = self.worlds.iter().find(|world| world.maps.contains(&map)) else { return };
        let (matrix, maps) = (world.matrix, world.maps.clone());
        let Ok(layout) = crate::events::read_matrix(&self.arc_dir, &self.export_dir, matrix) else { return };
        let usable = |slot: &usize| events::is_block(usize::from(layout.ids[*slot]));
        let slots = 0..layout.ids.len();
        // The first block that the map has most of, else the first one where it has a part.
        // Of these blocks, one with events of the map comes first: the others can be only the grass around a town.
        let lived = crate::events::blocks_of_map(&self.arc_dir, matrix, map);
        let of_map = |slot: &usize| events_view::map_of_cell(&layout, slot % layout.width, slot / layout.width) == Some(map);
        let owned = slots.clone().filter(usable).find(|slot| of_map(slot) && lived.contains(&usize::from(layout.ids[*slot])));
        let owned = owned.or_else(|| slots.clone().filter(usable).find(of_map));
        let owned = owned.or_else(|| events_view::map_extent(&layout, map).map(|((column, row), _)| row * layout.width + column).filter(usable));
        let Some(slot) = owned.or_else(|| slots.clone().find(usable)) else { return };
        let block = usize::from(layout.ids[slot]);
        if block == self.editor.block_id() {
            if let Some(place) = self.ev.maps.iter().position(|at| at.map == map) {
                self.switch_map(place);
                self.refresh(frame);
                return;
            }
        }
        self.tileset_hint = crate::events::map_tileset(&self.arc_dir, map);
        self.switch_block(block, frame);
        if self.editor.block_id() == block {
            let at = |map| events::MapAt { map, matrix, column: slot % layout.width, row: slot / layout.width, width: layout.width, height: layout.height };
            let list = maps.into_iter().map(at).collect();
            self.keep_world = Some((layout, list));
            self.ev.loaded = false;
            self.wanted_map = Some(map);
        }
    }

    /// Sends only the squares of the events to the graphics card.
    fn refresh_events(&mut self, frame: &Frame) {
        let Some(state) = frame.wgpu_render_state() else { return };
        let vertices = self.event_vertices();
        let placed = self.placed_meshes();
        self.objects_drawn = None;
        let mut renderer = state.renderer.write();
        let Some(gpu) = renderer.callback_resources.get_mut::<Gpus>().and_then(|all| all.0.get_mut(&self.key)) else { return };
        gpu.set_events(&state.device, &vertices);
        gpu.set_placed_models(&state.device, &state.queue, &placed);
    }

    /// Starts or ends the mode of the events.
    fn events_toggled(&mut self, frame: &Frame) {
        // (the blocks around are made after the events are read)
        if self.events_mode {
            self.selected.clear();
            self.placing = false;
                if self.tile_mode {
                self.tile_mode = false;
                self.toggle_tiles(frame);
            }
            self.events_enter();
        }
        self.refresh(frame);
        self.refresh_neighbours(frame);
    }

    /// Sends the geometry and the selection to the graphics card.
    fn refresh(&mut self, frame: &Frame) {
        self.minimap.forget(self.editor.block_id());
        self.ensure_neigh_heights();
        self.sync_meshes(frame);
        let Some(state) = frame.wgpu_render_state() else { return };
        let placed = self.placed_meshes();
        self.objects_drawn = None;
        let mut renderer = state.renderer.write();
        let Some(gpu) = renderer.callback_resources.get_mut::<Gpus>().and_then(|all| all.0.get_mut(&self.key)) else { return };
        gpu.set_geometry(&state.device, self.editor.meshes());
        gpu.set_tiles(&state.device, &self.tile_vertices());
        gpu.set_events(&state.device, &self.event_vertices());
        gpu.set_placed_models(&state.device, &state.queue, &placed);
        let lists = self
            .editor
            .meshes()
            .iter()
            .enumerate()
            .map(|(i, (_, mesh))| {
                let mut indices = Vec::new();
                if !self.selected.is_empty() {
                    for t in mesh.indices.chunks_exact(3) {
                        if self.editor.owner(i, t[0] as usize).is_some_and(|o| self.selected.contains(&o)) {
                            indices.extend_from_slice(t);
                        }
                    }
                }
                (i, indices)
            })
            .collect();
        gpu.set_highlight(&state.device, lists);
    }

    /// The nearest triangle that a ray hits. With `ground`, the objects are
    /// ignored.
    fn pick(&self, origin: Vec3, direction: Vec3, ground: bool) -> Option<Hit> {
        let mut best: Option<(f32, Hit)> = None;
        for (i, (part, mesh)) in self.editor.meshes().iter().enumerate() {
            if !self.visible[i] {
                continue;
            }
            let part = *part;
            for t in mesh.indices.chunks_exact(3) {
                // (A tile of ground or a piece of grass that was put on a tile is ground, not an object.)
                let owner = self.editor.owner(i, t[0] as usize).filter(|&o| self.editor.instances.get(o).is_some_and(|inst| inst.replaces.is_none()));
                if ground && (self.editor.is_selectable(i) || part != 1) {
                    break;
                }
                if ground && owner.is_some() {
                    continue;
                }
                let (Some(a), Some(b), Some(c)) =
                    (mesh.positions.get(t[0] as usize), mesh.positions.get(t[1] as usize), mesh.positions.get(t[2] as usize))
                else {
                    continue;
                };
                let hit = ray_triangle(origin, direction, Vec3::from(*a), Vec3::from(*b), Vec3::from(*c));
                if let Some(distance) = hit {
                    if best.as_ref().map_or(true, |(d, _)| distance < *d) {
                        best = Some((distance, Hit { point: origin + direction * distance, owner, mesh: i }));
                    }
                }
            }
        }
        best.map(|(_, hit)| hit)
    }

    /// The ground under a ray: the ground of the block, else the low flat pieces
    /// that the tool counts as objects but that look like ground (earth, paths).
    fn ground_hit(&self, origin: Vec3, direction: Vec3) -> Option<Hit> {
        if let Some(hit) = self.pick(origin, direction, true) {
            return Some(hit);
        }
        let mut best: Option<(f32, Hit)> = None;
        for (i, (part, mesh)) in self.editor.meshes().iter().enumerate() {
            if *part != 1 || !self.visible.get(i).copied().unwrap_or(false) {
                continue;
            }
            for t in mesh.indices.chunks_exact(3) {
                let (Some(a), Some(b), Some(c)) = (mesh.positions.get(t[0] as usize), mesh.positions.get(t[1] as usize), mesh.positions.get(t[2] as usize)) else { continue };
                if a[1].max(b[1]).max(c[1]) > 8.0 {
                    continue;
                }
                if let Some(distance) = ray_triangle(origin, direction, Vec3::from(*a), Vec3::from(*b), Vec3::from(*c)) {
                    if best.as_ref().map_or(true, |(d, _)| distance < *d) {
                        best = Some((distance, Hit { point: origin + direction * distance, owner: None, mesh: i }));
                    }
                }
            }
        }
        best.map(|(_, hit)| hit)
    }

    /// The height of the ground at the corners of the tiles: a ray goes down
    /// on each corner.
    fn ground_heights(&self) -> Vec<f32> {
        let (width, height) = self.editor.grid();
        let side = BLOCK_HALF * 2.0 / width as f32;
        let mut heights = corner_heights(&self.editor);
        for j in 0..=height {
            for i in 0..=width {
                let origin = Vec3::new(-BLOCK_HALF + side * i as f32, 1000.0, -BLOCK_HALF + side * j as f32);
                if let Some(hit) = self.pick(origin, Vec3::NEG_Y, true) {
                    heights[j * (width + 1) + i] = hit.point.y;
                }
            }
        }
        heights
    }

    /// The colored squares that show the tiles on the ground.
    fn tile_vertices(&self) -> Vec<Vertex> {
        let Some(heights) = &self.heights else { return Vec::new() };
        if !self.tile_mode {
            return Vec::new();
        }
        let mut out = Vec::new();
        tile_squares(&self.editor.tiles, self.editor.grid(), heights, [0.0, 0.0], &mut out);
        // The blocks around, so that the whole world can be seen and painted.
        for (id, dx, dz) in self.world_cells() {
            if let (Some(editor), Some(corners)) = (self.world.get(&id), self.neigh_heights.get(&id)) {
                tile_squares(&editor.tiles, editor.grid(), corners, [dx as f32 * 720.0, dz as f32 * 720.0], &mut out);
            }
        }
        out
    }

    /// Finds the height of the ground of the blocks around (once for each block).
    fn ensure_neigh_heights(&mut self) {
        if !self.tile_mode {
            return;
        }
        for (id, _, _) in self.world_cells() {
            if !self.neigh_heights.contains_key(&id) {
                if let Some(editor) = self.world.get(&id) {
                    let corners = corner_heights(editor);
                    self.neigh_heights.insert(id, corners);
                }
            }
        }
    }

    fn ray(&self, rect: egui::Rect, pos: egui::Pos2) -> (Vec3, Vec3) {
        let x = (pos.x - rect.min.x) / rect.width() * 2.0 - 1.0;
        let y = 1.0 - (pos.y - rect.min.y) / rect.height() * 2.0;
        let inverse = self.matrix.inverse();
        let near = inverse * Vec4::new(x, y, 0.0, 1.0);
        let far = inverse * Vec4::new(x, y, 1.0, 1.0);
        let (near, far) = (near.truncate() / near.w, far.truncate() / far.w);
        (near, (far - near).normalize())
    }

    fn report<T>(&mut self, result: Result<T, String>, done: &str) {
        self.status = match result {
            Ok(_) => done.to_string(),
            Err(message) => format!("Cannot do it: {message}"),
        };
    }

    /// The box of the selection, seen from above, and its centre.
    fn selection_box(&self) -> Option<([f32; 3], [f32; 3])> {
        self.selected.iter().map(|&i| self.editor.instance_bounds(i)).reduce(|a, b| {
            let (mut low, mut high) = a;
            for axis in 0..3 {
                low[axis] = low[axis].min(b.0[axis]);
                high[axis] = high[axis].max(b.1[axis]);
            }
            (low, high)
        })
    }

    /// Called when the mode of the tiles starts or stops.
    fn toggle_tiles(&mut self, frame: &Frame) {
        if self.tile_mode {
            self.selected.clear();
            if self.heights.is_none() {
                self.heights = Some(self.ground_heights());
            }
            // Seen from above, as in Draw.
            self.draw_view();
            self.status = "Ground properties: draw with the left button, slide the view with Shift and the middle button.".into();
        }
        self.refresh(frame);
    }

    fn apply(&mut self, action: Action, frame: &Frame) {
        match action {
            Action::Change(change) => return self.make_change(change, frame),
            Action::Build(what) => return self.set_build(Some(what), frame),
            Action::Undo => {
                if let Some(mut entry) = self.history.pop() {
                    if let Some((tileset, before, _)) = &entry.cameras {
                        self.cameras.restore(*tileset, before);
                        self.future.push(entry);
                        self.status = "Undone.".into();
                        return;
                    }
                    if let Some(other) = entry.block.take() {
                        entry.block = Some(self.swap_block(other, frame));
                        self.future.push(entry);
                        self.status = "Undone.".into();
                        return;
                    }
                    let mut result = Ok(());
                    for _ in 0..entry.editor_steps {
                        result = result.and(self.editor.undo());
                    }
                    if let Some((events, props)) = &entry.before {
                        self.ev.now = events.clone();
                        result = result.and(self.editor.set_props(props.clone()));
                    }
                    self.events_dirty |= entry.before.is_some();
                    self.future.push(entry);
                    self.history_base = None;
                    self.report(result, "Undone.");
                } else {
                    let r = self.editor.undo();
                    self.report(r, "Undone.");
                }
                self.selected.clear();
            }
            Action::Redo => {
                if let Some(mut entry) = self.future.pop() {
                    if let Some((tileset, _, after)) = &entry.cameras {
                        self.cameras.restore(*tileset, after);
                        self.history.push(entry);
                        self.status = "Redone.".into();
                        return;
                    }
                    if let Some(other) = entry.block.take() {
                        entry.block = Some(self.swap_block(other, frame));
                        self.history.push(entry);
                        self.status = "Redone.".into();
                        return;
                    }
                    let mut result = Ok(());
                    for _ in 0..entry.editor_steps {
                        result = result.and(self.editor.redo());
                    }
                    if let Some((events, props)) = &entry.after {
                        self.ev.now = events.clone();
                        result = result.and(self.editor.set_props(props.clone()));
                    }
                    self.events_dirty |= entry.after.is_some();
                    self.history.push(entry);
                    self.history_base = None;
                    self.report(result, "Redone.");
                } else {
                    let r = self.editor.redo();
                    self.report(r, "Redone.");
                }
                self.selected.clear();
            }
            Action::ExportModels => {
                let name = format!("block_{}.glb", self.editor.block_id());
                let Some(path) = gen6_ui::dialog::FileDialog::new().set_title("Export the map as glTF").set_file_name(name).add_filter("3D model", &["glb"]).save_file() else { return };
                self.status = match self.map_models().and_then(|(count, file)| std::fs::write(&path, file).map(|_| count).map_err(|e| e.to_string())) {
                    Ok(count) => format!("{count} objects written in {}.", path.display()),
                    Err(e) => format!("Cannot export the map: {e}"),
                };
                return;
            }
            Action::SaveVersion => self.save_version(),
            Action::Save => self.save(),
            Action::SaveProject => {
                self.status = match self.editor.project_text().and_then(|text| std::fs::write(&self.project_path, text).map_err(|e| e.to_string())) {
                    Ok(()) => format!("Project saved in {}.", self.project_path),
                    Err(e) => format!("Cannot save the project: {e}"),
                };
                return;
            }
            Action::LoadProject => {
                let result = std::fs::read_to_string(&self.project_path)
                    .map_err(|e| format!("{}: {e}", self.project_path))
                    .and_then(|text| self.editor.load_project(&text));
                self.selected.clear();
                self.report(result, "Project loaded.");
            }
            Action::ImportModels => {
                let Some(path) = gen6_ui::dialog::FileDialog::new().set_title("Import the map from glTF").add_filter("3D model", &["glb"]).pick_file() else { return };
                let block = self.editor.block_id();
                let result = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display())).and_then(|bytes| crate::gltf_import::read_objects(&bytes)).and_then(|placed| {
                    let mut moves = Vec::new();
                    let mut unknown = 0;
                    for object in &placed {
                        match crate::gltf_import::object_number(&object.name, block).filter(|&n| n < self.editor.instances.len()) {
                            Some(instance) => moves.push(crate::editor::ObjectMove { instance, centre: object.centre, turn: object.turn }),
                            None => unknown += 1,
                        }
                    }
                    if moves.is_empty() {
                        return Err(format!("the file has no object of the block {block} (the nodes are named block_{block}_object_1, block_{block}_object_2...)"));
                    }
                    let found = moves.len();
                    let changed = self.editor.move_objects(&moves)?;
                    Ok(format!("{changed} of {found} objects moved or turned, the others are the same. {unknown} other nodes of the file are not read (the ground, the models, the other blocks)."))
                });
                self.selected.clear();
                self.status = match result {
                    Ok(message) => message,
                    Err(message) => format!("Cannot import the map: {message}"),
                };
            }
            Action::Duplicate => {
                if self.selected.is_empty() {
                    return;
                }
                let sources: Vec<Instance> = self.selected.iter().map(|&i| self.editor.instances[i].clone()).collect();
                let before = self.selection_box();
                // The copy goes next to the original, not on it: a whole width and one tile to the side.
                let step = before.map_or(TILE, |(low, high)| (((high[0] - low[0]) / TILE).ceil() + 1.0) * TILE);
                let first = self.editor.instances.len();
                let result = self.editor.change(|v| {
                    for source in &sources {
                        v.push(Instance {
                            cluster: source.cluster,
                            offset: [source.offset[0] + step, source.offset[1], source.offset[2]],
                            yaw: source.yaw,
                            scale: source.scale,
                            copy: true,
                            deleted: false,
                            only: source.only.clone(),
                            replaces: None,
                        });
                    }
                });
                let ok = result.is_ok();
                if ok {
                    self.selected = (first..first + sources.len()).collect();
                }
                self.report(result, "Copied next to the original.");
                // The door of a building: its warp, its door model and its blocked tiles are copied too.
                if let (true, Some((low, high))) = (ok, before) {
                    let delta = [step, 0.0, 0.0];
                    let n = self.events_copy_with_objects(low, high, delta);
                    let w = self.copy_walls(low, high, delta);
                    if n > 0 || w > 0 {
                        self.status = format!("Copied next to the original with {n} events (door...) and {w} blocked tiles.");
                    }
                }
            }
            Action::CopyOut => {
                if self.selected.is_empty() {
                    self.status = "Select an object first.".into();
                    return;
                }
                let path = clipboard_path();
                let extra = self.selection_box().and_then(|(low, high)| self.capture_furniture(low, high));
                let with = extra.as_ref().map(|f| f.signs.len() + f.triggers.len() + f.warps.len() + f.props.len()).unwrap_or(0);
                self.status = match self.editor.portable_of_many(&self.selected) {
                    Ok(object) => match std::fs::write(&path, object.to_bytes()) {
                        Ok(()) => {
                            self.clipboard_extra = extra;
                            format!("Copied to the clipboard ({} meshes, with {with} events and door models).", object.parts.len())
                        }
                        Err(e) => format!("Cannot write the clipboard: {e}"),
                    },
                    Err(message) => format!("Cannot copy: {message}"),
                };
                return;
            }
            Action::Paste => {
                let path = clipboard_path();
                let result = std::fs::read(&path)
                    .map_err(|_| "the clipboard is empty: copy an object (Ctrl+C) in a block first".to_string())
                    .and_then(|bytes| crate::edit::Portable::from_bytes(&bytes))
                    .and_then(|object| self.editor.import(object));
                if let Ok(index) = &result {
                    self.selected = vec![*index];
                    self.placing = true;
                    self.placing_imported = true;
                    self.pending_extra = self.clipboard_extra.clone();
                }
                self.report(result, "Pasted. Click on the ground to place it.");
            }
            Action::Grow => {
                let extra = self.editor.neighbours(&self.selected, GROW_GAP);
                self.status = if extra.is_empty() {
                    "No other piece touches the selection.".into()
                } else {
                    format!("{} pieces added to the selection.", extra.len())
                };
                self.selected.extend(extra);
            }
            Action::Delete => {
                let doomed = self.selected.clone();
                let result = self.editor.change(|v| {
                    for &i in &doomed {
                        v[i].deleted = true;
                    }
                });
                self.selected.clear();
                self.report(result, "Deleted.");
            }
            Action::Nudge(delta) => {
                let moved = self.selected.clone();
                let before = self.selection_box();
                let result = self.editor.change(|v| {
                    for &i in &moved {
                        for a in 0..3 {
                            v[i].offset[a] += delta[a];
                        }
                    }
                });
                let ok = result.is_ok();
                self.report(result, "Moved.");
                if let (true, Some((low, high))) = (ok, before) {
                    let n = self.events_follow_objects(low, high, delta);
                    let w = self.move_walls(low, high, delta);
                    if n > 0 || w > 0 {
                        self.status = format!("Moved. {n} events and {w} wall tiles moved with the objects.");
                    }
                }
            }
        }
        self.refresh(frame);
    }

    /// Takes an object of the catalogue into the block. The user then clicks
    /// on the ground to put it down.
    fn drop_entry(&mut self, index: usize, frame: &Frame) {
        let panel = &mut self.catalog;
        let Some(entry) = panel.entries.get(index) else { return };
        let object = entry.portable.clone();
        let name = entry.name.clone();
        let pictures: Vec<String> = entry.preview.iter().map(|p| p.picture.clone()).collect();
        let tileset = entry.tileset;
        // The viewer can show the pictures that this tileset does not have.
        if let Some(a) = tileset {
            let arc_dir = self.arc_dir.clone();
            let loaded = panel.tilesets.entry(a).or_insert_with(|| crate::data::tileset_textures(&arc_dir, a).unwrap_or_default());
            for picture in &pictures {
                if let Some(t) = loaded.get(picture) {
                    self.textures.entry(picture.clone()).or_insert_with(|| t.clone());
                }
            }
        }
        // The pictures that the tileset of the block does not have go in a new
        // tileset file when the block is exported.
        let missing: Vec<String> = pictures.iter().filter(|p| !self.tileset_pictures.contains(*p)).cloned().collect();
        let mut warning = String::new();
        if !missing.is_empty() {
            let blobs = tileset.map(|a| crate::data::tileset_texture_blobs(&self.arc_dir, a, &missing)).unwrap_or(Ok(Vec::new()));
            match blobs {
                Ok(blobs) if blobs.len() == missing.len() => {
                    self.editor.provide_pictures(blobs);
                    warning = format!(" The tileset gets the pictures {} when you export.", missing.join(", "));
                }
                Ok(_) => warning = format!(" Warning: pictures of {} were not found in the donor tileset: the game may show a black screen.", missing.join(", ")),
                Err(e) => warning = format!(" Warning: cannot read the pictures ({e}): the game may show a black screen."),
            }
        }
        if self.ground_mode {
            // The tool that draws keeps the object: each drag puts copies of it.
            self.draw.object = Some((object, name.clone()));
            self.status = format!("Object {name}: drag on the map to draw it.{warning}");
            self.refresh(frame);
            return;
        }
        let result = self.editor.import(object);
        if let Ok(i) = &result {
            self.selected = vec![*i];
            self.placing = true;
            self.placing_imported = true;
            self.pending_extra = None;
        }
        self.report(result, &format!("{name}: click on the ground to put it down.{warning}"));
        self.refresh(frame);
    }

    /// The piece of tall grass for one tile, of the sort that is chosen.
    fn grass_sample(&mut self) -> Option<crate::edit::Portable> {
        if self.grass.is_none() {
            self.grass = match self.grass_sort {
                crate::grass::Sort::Custom => self.grass_custom.clone(),
                sort => crate::grass::sample(&self.arc_dir, sort).ok(),
            };
        }
        self.grass.clone()
    }

    /// Gives what the panel says to the tiles of a drag of Ground properties: a value, a height or the tall grass. One
    /// step for the undo.
    pub(super) fn apply_ground(&mut self, cells: &[(usize, usize)], frame: &Frame) {
        let sample = if self.grass_tool == Some(true) && self.draw.shape != draw::Brush::Eraser {
            match self.grass_sample() {
                Some(sample) => Some(sample),
                None => {
                    self.status = "No block of the game has tall grass to copy.".into();
                    return;
                }
            }
        } else {
            None
        };
        self.editor.begin_stroke();
        if self.draw.shape == draw::Brush::Eraser {
            self.paint_grass(cells, None);
            let plain = self.plain_value();
            for &(c, r) in cells {
                self.editor.paint(c, r, 1, plain);
            }
            self.status = format!("{} tiles are free and plain again.", cells.len());
        } else if let Some(sign) = self.height_tool {
            let corners: std::collections::BTreeSet<(usize, usize)> = cells.iter().flat_map(|&(c, r)| [(c, r), (c + 1, r), (c, r + 1), (c + 1, r + 1)]).collect();
            let corners: Vec<(usize, usize)> = corners.into_iter().collect();
            self.status = match self.editor.raise_corners(&corners, sign * self.height_step) {
                Ok(()) => format!("The ground is {} by {:.0} on {} corners.", if sign > 0.0 { "lifted" } else { "lowered" }, self.height_step, corners.len()),
                Err(message) => format!("Cannot change the height: {message}"),
            };
            self.heights = Some(self.ground_heights());
        } else if self.grass_tool.is_some() {
            self.paint_grass(cells, sample.as_ref());
        } else {
            for &(c, r) in cells {
                self.editor.paint(c, r, 1, self.brush);
            }
            self.status = format!("{} tiles: {}.", cells.len(), tile_style(self.brush).0);
        }
        self.editor.end_stroke();
        self.refresh(frame);
    }

    /// Puts tall grass on the tiles (with a sample), or takes it away. The
    /// attribute of the tile follows: the encounters are where the grass is.
    fn paint_grass(&mut self, cells: &[(usize, usize)], sample: Option<&crate::edit::Portable>) {
        let add = sample.is_some();
        let width = self.editor.grid().0;
        let is_grass = |v: u32| (31..=37).contains(&(v >> 24));
        let mut failed: Option<String> = None;
        let mut done = 0;
        for &(c, r) in cells {
            let old = self.editor.tiles[r * width + c];
            if !add && !is_grass(old) {
                continue;
            }
            let ground = self.heights.as_ref().map_or(0.0, |h| {
                let at = |i: usize, j: usize| h[j * (width + 1) + i];
                (at(c, r) + at(c + 1, r) + at(c, r + 1) + at(c + 1, r + 1)) / 4.0
            });
            match self.editor.stamp_grass(sample, c, r, ground) {
                Ok(_) => {
                    done += 1;
                    let value = if add {
                        let ground = self.grass_sort.ground();
                        let common = self.editor.tiles.iter().copied().filter(|&v| v >> 24 == ground).max_by_key(|&v| self.editor.tiles.iter().filter(|&&w| w == v).count());
                        common.unwrap_or((ground << 24) | (self.plain_value() & 0x00FF_FFFF))
                    } else {
                        self.plain_value()
                    };
                    self.editor.paint(c, r, 1, value);
                }
                Err(message) => failed = Some(message),
            }
        }
        self.status = match (failed, done) {
            (Some(message), 0) => format!("Cannot do it: {message}"),
            (Some(message), n) => format!("{n} tiles done; the others cannot take it: {message}"),
            (None, n) => format!("{} on {n} tiles.", if add { "Tall grass" } else { "Grass removed" }),
        };
    }

    /// The value of a free tile (the most common one among the tiles that are
    /// not a wall, an encounter or water).
    /// The brush that makes wild Pokémon appear on a ground, without a picture of grass, and the link to the list of the
    /// Pokémon of the map.
    fn wild_ground_ui(&mut self, ui: &mut egui::Ui) {
        let mut kind = if self.grass_tool.is_none() && self.height_tool.is_none() { self.brush >> 24 } else { 0 };
        if !WILD_GROUNDS.iter().any(|(id, _)| *id == kind) {
            kind = 0;
        }
        let before = kind;
        ui.horizontal(|ui| {
            ui.label("Wild Pokémon on");
            let name = |kind: u32| WILD_GROUNDS.iter().find(|(id, _)| *id == kind).map_or_else(|| "choose a ground".to_string(), |(id, name)| gen6_ui::picker::numbered(id, gen6_ui::picker::max_of(WILD_GROUNDS.iter().map(|(id, _)| *id)), name));
            let combo = gen6_ui::menu::ComboBox::from_id_salt("wild_ground").selected_text(name(kind)).show_ui(ui, |ui| {
                for (id, name) in WILD_GROUNDS {
                    gen6_ui::widget::menu_value(ui, &mut kind, id, gen6_ui::picker::numbered(id, gen6_ui::picker::max_of(WILD_GROUNDS.iter().map(|(id, _)| *id)), name));
                }
            });
            let values: Vec<u32> = WILD_GROUNDS.iter().map(|(id, _)| *id).collect();
            gen6_ui::focus::combo_arrows(ui, &combo.response.on_hover_text("A brush that makes wild Pokémon appear on the tiles. The picture of the ground stays."), &mut kind, &values);
        });
        if kind != before {
            self.brush = (kind << 24) | (self.plain_value() & 0x00FF_FFFF);
            self.grass_tool = None;
            self.height_tool = None;
        }
        if gen6_ui::widget::button(ui, "Wild Pokémon of the map ↗") {
            gen6_ui::widget::open_page(ui.ctx(), "Encounter");
        }
    }

    fn plain_value(&self) -> u32 {
        let mut counts: std::collections::HashMap<u32, usize> = Default::default();
        for &v in &self.editor.tiles {
            if v >> 24 == 0 {
                *counts.entry(v).or_default() += 1;
            }
        }
        counts.into_iter().max_by_key(|(_, n)| *n).map_or(0x20, |(v, _)| v)
    }

    /// Copies the blocked tiles that are under a box by whole tiles (the
    /// original tiles stay). Returns how many tiles were copied.
    fn copy_walls(&mut self, low: [f32; 3], high: [f32; 3], delta: [f32; 3]) -> usize {
        if !self.walls_follow {
            return 0;
        }
        let (width, height) = self.editor.grid();
        let (dx, dz) = ((delta[0] / TILE).round() as i32, (delta[2] / TILE).round() as i32);
        if dx == 0 && dz == 0 {
            return 0;
        }
        let tile = |v: f32| ((v + BLOCK_HALF) / TILE).floor() as i32;
        let (c0, c1, r0, r1) = (tile(low[0] + 0.5), tile(high[0] - 0.5), tile(low[2] + 0.5), tile(high[2] - 0.5));
        let mut walls: Vec<(i32, i32, u32)> = Vec::new();
        for r in r0.max(0)..=r1.min(height as i32 - 1) {
            for c in c0.max(0)..=c1.min(width as i32 - 1) {
                let v = self.editor.tiles[r as usize * width + c as usize];
                if v >> 24 == 1 {
                    walls.push((c, r, v));
                }
            }
        }
        let mut copied = 0;
        self.editor.begin_stroke();
        for (c, r, v) in walls {
            let (nc, nr) = (c + dx, r + dz);
            if nc >= 0 && nr >= 0 && (nc as usize) < width && (nr as usize) < height {
                self.editor.paint(nc as usize, nr as usize, 1, v);
                copied += 1;
            }
        }
        self.editor.end_stroke();
        copied
    }

    /// Moves the wall tiles (a building, its door) that are under a box by
    /// whole tiles: the tiles that they leave become free. Returns how many
    /// tiles moved.
    fn move_walls(&mut self, low: [f32; 3], high: [f32; 3], delta: [f32; 3]) -> usize {
        if !self.walls_follow {
            return 0;
        }
        let (width, height) = self.editor.grid();
        let (dx, dz) = ((delta[0] / TILE).round() as i32, (delta[2] / TILE).round() as i32);
        if dx == 0 && dz == 0 {
            return 0;
        }
        let tile = |v: f32| ((v + BLOCK_HALF) / TILE).floor() as i32;
        let (c0, c1, r0, r1) = (tile(low[0] + 0.5), tile(high[0] - 0.5), tile(low[2] + 0.5), tile(high[2] - 0.5));
        let mut walls: Vec<(i32, i32, u32)> = Vec::new();
        for r in r0.max(0)..=r1.min(height as i32 - 1) {
            for c in c0.max(0)..=c1.min(width as i32 - 1) {
                let v = self.editor.tiles[r as usize * width + c as usize];
                if v >> 24 == 1 {
                    walls.push((c, r, v));
                }
            }
        }
        if walls.is_empty() {
            return 0;
        }
        let plain = self.plain_value();
        self.editor.begin_stroke();
        for &(c, r, _) in &walls {
            self.editor.paint(c as usize, r as usize, 1, plain);
        }
        for &(c, r, v) in &walls {
            let (nc, nr) = (c + dx, r + dz);
            if nc >= 0 && nr >= 0 && (nc as usize) < width && (nr as usize) < height {
                self.editor.paint(nc as usize, nr as usize, 1, v);
            }
        }
        self.editor.end_stroke();
        walls.len()
    }

    /// Puts the selection where the user clicked on the ground.
    fn place(&mut self, point: Vec3, frame: &Frame) {
        let Some((low, high)) = self.selection_box() else { return };
        let snap = |v: f32| if self.snap { ((v - TILE / 2.0) / TILE).round() * TILE + TILE / 2.0 } else { v };
        let (x, z) = (snap(point.x), snap(point.z));
        let delta = [x - (low[0] + high[0]) / 2.0, point.y - low[1], z - (low[2] + high[2]) / 2.0];
        let moved = self.selected.clone();
        let result = self.editor.change(|v| {
            for &i in &moved {
                for a in 0..3 {
                    v[i].offset[a] += delta[a];
                }
            }
        });
        self.placing = false;
        let ok = result.is_ok();
        self.report(result, "Placed.");
        if ok && self.placing_imported {
            // An object that comes from outside: its door and its blocked tiles come with it, if it had some.
            // (What is at the place where it was taken is not its own: it stays.)
            self.placing_imported = false;
            if let (Some(furniture), Some((new_low, new_high))) = (self.pending_extra.take(), self.selection_box()) {
                let (n, w) = self.paste_furniture(&furniture, new_low, new_high);
                if n > 0 || w > 0 {
                    self.status = format!("Placed with {n} events and door models and {w} blocked tiles.");
                }
            }
        } else if ok {
            let n = self.events_follow_objects(low, high, delta);
            let w = self.move_walls(low, high, delta);
            if n > 0 || w > 0 {
                self.status = format!("Placed. {n} events and {w} wall tiles moved with the objects.");
            }
        }
        self.refresh(frame);
    }
}

impl Viewer {
    /// Draws the editor in the area of the page.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let ctx_owned = ui.ctx().clone();
        let ctx = &ctx_owned;
        let mut frame_value = Frame { state: Some(self.state.clone()) };
        let frame = &mut frame_value;
        let mut action: Option<Action> = None;

        if !self.ev.loaded {
            // The maps of the block: the list of the worlds shows the world that is open.
            self.events_enter();
            if let Some(map) = self.wanted_map.take() {
                if let Some(place) = self.ev.maps.iter().position(|at| at.map == map) {
                    self.switch_map(place);
                }
            }
            crate::config::save(&self.arc_dir, self.editor.block_id());
            // The marks of the events and of the objects, and the models of the characters.
            self.refresh(frame);
            self.refresh_neighbours(frame);
        }
        // With a selection, the arrows move it: they must not walk from widget to widget or back to the side bar.
        if !self.selected.is_empty() || self.ev.selected.is_some() {
            gen6_ui::widget::claim_arrows(ctx);
        }
        let mut cmd = Commands::default();
        // (While a change is in progress, the digits and the signs are the value that is typed.)
        if self.modal.is_none() {
            self.global_keys(ctx, &mut cmd);
        }
        let alt = ctx.input(|i| i.modifiers.alt);
        if self.selected.is_empty() {
            self.modal = None;
        }
        if self.modal.is_some() {
            if let Some(end) = self.modal_keys(ctx) {
                self.end_modal(end, frame);
            }
        } else if !ctx.wants_keyboard_input() && !alt && self.events_mode {
            self.events_keys(ctx, frame);
        } else if !ctx.wants_keyboard_input() && !alt && !self.area_keys(ctx, frame) {
            ctx.input(|i| {
                let step = if i.modifiers.shift { 2.0 } else { TILE };
                let copy_event = i.events.iter().any(|e| matches!(e, egui::Event::Copy));
                let paste_event = i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)));
                if copy_event || (i.modifiers.command && i.key_pressed(egui::Key::C)) {
                    action = Some(Action::CopyOut);
                } else if paste_event || (i.modifiers.command && i.key_pressed(egui::Key::V)) {
                    action = Some(Action::Paste);
                } else if i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace) || i.key_pressed(egui::Key::X) {
                    action = Some(Action::Delete);
                } else if i.key_pressed(egui::Key::D) {
                    action = Some(Action::Duplicate);
                } else if i.key_pressed(egui::Key::ArrowLeft) {
                    action = Some(Action::Nudge([-step, 0.0, 0.0]));
                } else if i.key_pressed(egui::Key::ArrowRight) {
                    action = Some(Action::Nudge([step, 0.0, 0.0]));
                } else if i.key_pressed(egui::Key::ArrowUp) {
                    action = Some(Action::Nudge([0.0, 0.0, -step]));
                } else if i.key_pressed(egui::Key::ArrowDown) {
                    action = Some(Action::Nudge([0.0, 0.0, step]));
                } else if i.key_pressed(egui::Key::PageUp) {
                    action = Some(Action::Nudge([0.0, 2.0, 0.0]));
                } else if i.key_pressed(egui::Key::PageDown) {
                    action = Some(Action::Nudge([0.0, -2.0, 0.0]));
                }
            });
            if ctx.input(|i| i.key_pressed(egui::Key::E)) && !self.selected.is_empty() {
                action = Some(Action::Grow);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::E)) && !self.selected.is_empty() {
                action = Some(Action::Grow);
            }
            for (kind, key) in [(transform::Kind::Move, egui::Key::G), (transform::Kind::Turn, egui::Key::R), (transform::Kind::Size, egui::Key::S)] {
                if !self.tile_mode && !self.ground_mode && ctx.input(|i| !i.modifiers.command && i.key_pressed(key)) && !self.selected.is_empty() {
                    self.start_modal(kind);
                }
            }
            // Enter: the object stays where it is (it is already there: the arrows move it at once).
            if ctx.input(|i| i.key_pressed(egui::Key::Enter)) && self.placing {
                self.placing = false;
                self.placing_imported = false;
                self.pending_extra = None;
                self.status = "Placed here.".into();
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.placing = false;
                self.placing_imported = false;
                        self.pending_extra = None;
                self.selected.clear();
                self.refresh(frame);
            }
        }

        let drawn_changed = self.top_bar(ui, &mut cmd);
        self.status_bar(ui);

        let mut events_changed = drawn_changed;

        let mut side = modes::Side::default();
        // The side panel is on the right: the 3D view keeps the left and the middle of the page.
        egui::SidePanel::right("side").frame(chrome::panel_frame()).resizable(true).default_width(400.0).width_range(320.0..=720.0).show_inside(ui, |ui| self.side_panel(ctx, ui, &mut side));
        if side.action.is_some() {
            action = side.action.take();
        }
        let (dropped, npc_pick, create_map_now) = (side.dropped, side.npc_pick, side.create_map);
        events_changed |= side.events_changed;
        if side.redraw {
            self.refresh(frame);
        }
        if let Some(command) = side.area {
            self.area_command(command, frame);
        }
        if std::mem::take(&mut self.marks_changed) {
            cmd.refresh = true;
        }

        if events_changed {
            self.refresh_events(frame);
        }
        if create_map_now {
            self.create_map(frame);
        }
        if let Some((map, name)) = self.pending_import.take() {
            self.import_map(map, &name, frame);
        }
        if drawn_changed || self.events_mode || self.map_tools {
            self.refresh_neighbours(frame);
        }

        // What the menu, the tool bar and the keys asked for.
        if let Some(build) = cmd.build.take() {
            self.set_build(build, frame);
        }
        if cmd.refresh {
            self.refresh(frame);
        }
        if action.is_none() {
            action = cmd.action.take();
        }
        self.help_window(ctx);
        if let Some(what) = self.confirm_dialog(ctx) {
            self.do_confirm(what, frame);
        }

        let mut click: Option<(Vec3, Vec3)> = None;
        let mut drawing: Option<draw::Pointer> = None;
        let mut modal_end: Option<transform::End> = None;
        egui::CentralPanel::default().frame(egui::Frame::none()).show_inside(ui, |ui| {
            let (rect, response) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
            // A dark blue-grey background behind the 3D scene (the colors of the ground and of the objects stand out on it), a little lighter
            // at the top than at the bottom.
            let (top, bottom) = (egui::Color32::from_rgb(62, 72, 102), egui::Color32::from_rgb(30, 35, 52));
            let mut sky = egui::epaint::Mesh::default();
            sky.colored_vertex(rect.left_top(), top);
            sky.colored_vertex(rect.right_top(), top);
            sky.colored_vertex(rect.right_bottom(), bottom);
            sky.colored_vertex(rect.left_bottom(), bottom);
            sky.add_triangle(0, 1, 2);
            sky.add_triangle(0, 2, 3);
            ui.painter().add(egui::Shape::mesh(sky));
            // While a change is in progress, the pointer changes the objects: it does not move the view or select.
            let changing = self.modal.is_some();
            if !changing {
                self.camera_input(ctx, rect, &response);
            }
            // A move of the view leaves the camera of a zone.
            if response.dragged() || (response.hovered() && ctx.input(|i| i.smooth_scroll_delta != egui::Vec2::ZERO)) {
                self.cameras.preview = false;
            }
            self.matrix = self.camera_preview_matrix(rect).unwrap_or_else(|| self.view_matrix(rect));
            self.update_hover(rect, &response);
            let primary_down = ctx.input(|i| i.pointer.primary_down());
            if changing {
                modal_end = self.modal_pointer(ctx, rect, &response);
            } else if (self.ground_mode && !self.ev.moving && self.ev.put.is_none()) || self.tile_mode {
                let (shift, pressed) = ctx.input(|i| (i.modifiers.shift || i.modifiers.alt, i.pointer.primary_pressed()));
                // With Shift or Alt, the left button moves the view.
                let ray = response.hover_pos().filter(|_| !shift).map(|pos| self.ray(rect, pos));
                drawing = Some(draw::Pointer { ray, pressed: pressed && response.hovered() && !shift, down: primary_down });
            } else if self.area.on {
                let (shift, alt, pressed) = ctx.input(|i| (i.modifiers.shift, i.modifiers.alt, i.pointer.primary_pressed()));
                // With Alt, the left button moves the view.
                let ray = response.hover_pos().filter(|_| !alt).map(|pos| self.ray(rect, pos));
                self.area_pointer(draw::Pointer { ray, pressed: pressed && response.hovered() && !alt, down: primary_down }, shift);
            } else if response.clicked_by(egui::PointerButton::Primary) {
                if let Some(pos) = response.interact_pointer_pos() {
                    click = Some(self.ray(rect, pos));
                }
            }
            self.camera_overlay(ctx, rect);
            self.compass(ctx, rect);
            self.keep_keys_on_view(ui, rect);
            // (A right click that cancels a change does not open the menu.)
            if !changing && self.build.is_none() && !self.events_mode {
                response.context_menu(|ui| self.selection_menu(ui, &mut action));
            }
            ui.painter().add(egui_wgpu::Callback::new_paint_callback(
                rect,
                SceneCallback {
                    show_characters: false,
                    key: self.key,
                    matrix: self.matrix,
                    visible: self.visible.clone(),
                    direct_v: self.direct_v,
                    show_tiles: self.tile_mode,
                    show_events: self.overlay_on() && !self.ground_mode && !self.layers.no_events,
                    show_neighbours: self.draws_around(),
                },
            ));
            self.layers_overlay(ui.painter(), rect);
            self.axes_overlay(ui.painter(), rect);
            self.plan_overlay(ui.painter(), rect);
            if self.ground_mode || self.tile_mode {
                self.draw_overlay(ui.painter(), rect);
            }
            self.modal_overlay(ui.painter(), rect);
            self.camera_zones_overlay(ui, rect);
            self.area_overlay(ui.painter(), rect);
            self.kind_overlay(ui.painter(), rect);
            self.minimap_overlay(ui, rect);
            self.layers_window(ctx, rect);
        });
        if let Some(end) = modal_end {
            self.end_modal(end, frame);
        }

        if let Some(index) = dropped {
            self.drop_entry(index, frame);
        }
        if let Some(model) = npc_pick {
            self.arm_npc(model, frame);
        }
        if let Some(pointer) = drawing {
            self.draw_pointer(pointer, frame);
        }
        self.draw_asked(frame);
        if let Some((origin, direction)) = click {
            if self.place_wanted {
                self.pick_place(origin, direction);
            } else if self.ev.put.is_some() || self.ev.moving {
                self.events_click(origin, direction, frame);
            } else if self.placing {
                let mut origin = origin;
                let mut hit = self.ground_hit(origin, direction);
                if hit.is_none() && !self.selected.is_empty() {
                    // The object goes to another block of the world: it leaves this block and enters that one.
                    if let Some((block, _, _)) = self.block_under_ray(origin, direction).filter(|(b, _, _)| *b != self.editor.block_id()) {
                        let extra = self.selection_box().and_then(|(low, high)| self.capture_furniture(low, high));
                        match self.editor.portable_of_many(&self.selected) {
                            Ok(object) => {
                                let doomed = self.selected.clone();
                                let _ = self.editor.change(|v| {
                                    for &i in &doomed {
                                        v[i].deleted = true;
                                    }
                                });
                                if let Some(shift) = self.enter_world_block(origin, direction, frame) {
                                    origin -= shift;
                                    match self.editor.import(object) {
                                        Ok(i) => {
                                            self.selected = vec![i];
                                            self.placing_imported = true;
                                            self.pending_extra = extra;
                                            self.refresh(frame);
                                            hit = self.ground_hit(origin, direction);
                                        }
                                        Err(message) => self.status = format!("Block {block} cannot take the object: {message}"),
                                    }
                                }
                            }
                            Err(message) => self.status = format!("Cannot carry the object: {message}"),
                        }
                    }
                }
                if let Some(hit) = hit {
                    self.place(hit.point, frame);
                }
            } else if self.ground_mode {
                // (In the tool of the ground tiles a click does not select an object.)
            } else if self
                .event_hit(origin, direction)
                .is_some_and(|t| self.pick(origin, direction, false).and_then(|h| h.owner.map(|_| (h.point - origin).length())).map_or(true, |object| t < object))
            {
                // An event (a character, a warp, a sign...) is nearer than the objects: the panel shows the event.
                self.set_events_focus(true, frame);
                self.events_click(origin, direction, frame);
            } else {
                let shift = ctx.input(|i| i.modifiers.shift);
                let ctrl = ctx.input(|i| i.modifiers.command);
                let mut origin = origin;
                let mut hit = self.pick(origin, direction, false);
                // Ground of this block that goes beyond its square (a border of the model) is not what
                // the user points at when there is another block there: the click goes to that block.
                if hit.as_ref().is_some_and(|h| h.owner.is_none() && (h.point.x.abs() > BLOCK_HALF + 0.5 || h.point.z.abs() > BLOCK_HALF + 0.5)) {
                    hit = None;
                }
                if hit.is_none() {
                    // A click on another block of the world opens that block, then selects what is under the pointer.
                    if let Some(shift) = self.enter_world_block(origin, direction, frame) {
                        origin -= shift;
                        hit = self.pick(origin, direction, false);
                    }
                }
                // A click on the blue mark of an object (its square or its pole) selects the object too.
                let piece = hit.as_ref().and_then(|h| h.owner).or_else(|| self.object_mark_under(origin, direction)).or_else(|| self.thin_object_under(origin, direction));
                // The pieces that this click takes: the whole building with Ctrl,
                // else the piece.
                let taken: Vec<usize> = match (piece, &hit) {
                    (Some(i), Some(h)) if ctrl && h.owner.is_some() && self.editor.original_mesh(h.mesh).is_some() => match self.editor.building_of(i, self.editor.original_mesh(h.mesh).unwrap_or(0)) {
                        Ok(pieces) => pieces,
                        Err(message) => {
                            self.status = format!("Cannot select the building: {message}");
                            Vec::new()
                        }
                    },
                    (Some(i), _) => vec![i],
                    _ => Vec::new(),
                };
                if !taken.is_empty() && self.events_mode {
                    self.set_events_focus(false, frame);
                }
                if taken.is_empty() {
                    if !shift && piece.is_none() {
                        self.selected.clear();
                        self.status = "Nothing here.".into();
                    }
                } else if shift && !ctrl {
                    // Shift+click: add the piece, or take it out.
                    match self.selected.iter().position(|&s| s == taken[0]) {
                        Some(at) => {
                            self.selected.remove(at);
                        }
                        None => self.selected.push(taken[0]),
                    }
                    self.status = format!("{} pieces selected.", self.selected.len());
                } else if shift {
                    // Shift+Ctrl+click: add a whole building.
                    for p in taken {
                        if !self.selected.contains(&p) {
                            self.selected.push(p);
                        }
                    }
                    self.status = format!("{} pieces selected.", self.selected.len());
                } else {
                    self.status = if ctrl {
                        format!("The whole building: {} pieces.", taken.len())
                    } else {
                        "Selected. Ctrl+click takes the whole building.".into()
                    };
                    self.selected = taken;
                }
                self.refresh(frame);
            }
        }
        if let Some(action) = action {
            self.apply(action, frame);
        }
        if let Some(block) = self.pending_block.take() {
            self.switch_block(block, frame);
        } else if let Some(matrix) = self.pending_world.take() {
            self.switch_world(matrix, frame);
        }
        if let Some(cell) = self.pending_cell.take() {
            self.set_current_cell(cell, frame);
        }
        if let Some(map) = self.pending_map.take() {
            self.go_to_map(map, frame);
            ctx.request_repaint();
        }
        // The map that was chosen in the list is open: show it all. (Its events are read at the next frame.)
        if let Some(map) = self.fit_map {
            if self.ev.loaded && self.wanted_map.is_none() {
                self.fit_map = None;
                if self.current_map() == Some(map) {
                    self.fit_map_iso();
                }
            }
            ctx.request_repaint();
        }
        self.refresh_neighbours(frame);
        self.track_history();
        if let Some(map) = self.current_map() {
            self.cameras.open_map(&self.arc_dir, &self.export_dir, map);
        }
        if let Some((tileset, before, after)) = self.cameras.take_change(ctx.input(|i| i.pointer.any_down())) {
            self.history.push(HistoryEntry { editor_steps: 0, before: None, after: None, block: None, cameras: Some((tileset, before, after)) });
            self.future.clear();
        }
        if self.matrix_dirty && !ctx.input(|i| i.pointer.any_down()) {
            self.matrix_dirty = false;
            if let (Some(at), Some(matrix)) = (self.ev.at(), self.ev.matrix.as_ref()) {
                if let Err(message) = events::write_matrix_override(&self.arc_dir, &self.export_dir, at.matrix, matrix) {
                    self.status = format!("Cannot write the matrix: {message}");
                }
            }
        }
        if self.ev.neigh_key.is_none() && self.draws_around() {
            // The blocks around are still being opened.
            ctx.request_repaint();
        }
    }
}

impl Viewer {
    /// Reads the catalogue from its file, or starts to build it.
    fn catalog_start(&mut self) {
        let panel = &mut self.catalog;
        if let Some(building) = &panel.building {
            let finished = building.1.lock().ok().and_then(|mut slot| slot.take());
            match finished {
                Some(Ok(entries)) => {
                    let path = catalog_path();
                    panel.message = match crate::catalog::save(&entries, &path) {
                        Ok(()) => format!("{} models, kept in {}", entries.len(), path.display()),
                        Err(e) => format!("{} models (cannot keep them: {e})", entries.len()),
                    };
                    panel.entries = entries;
                    panel.building = None;
                }
                Some(Err(message)) => {
                    panel.message = format!("Cannot build the catalogue: {message}");
                    panel.building = None;
                }
                None => {}
            }
            return;
        }
        if !panel.entries.is_empty() || !panel.message.is_empty() {
            return;
        }
        match crate::catalog::load(&catalog_path()) {
            Ok(entries) => {
                panel.message = format!("{} models.", entries.len());
                panel.entries = entries;
            }
            Err(_) => {
                let shared = std::sync::Arc::new((std::sync::atomic::AtomicUsize::new(0), std::sync::Mutex::new(None)));
                let work = shared.clone();
                let arc_dir = self.arc_dir.clone();
                std::thread::spawn(move || {
                    let progress = |block: usize| work.0.store(block, std::sync::atomic::Ordering::Relaxed);
                    let result = crate::catalog::build(&arc_dir, None, progress);
                    if let Ok(mut slot) = work.1.lock() {
                        *slot = Some(result);
                    }
                });
                panel.building = Some(shared);
            }
        }
    }

    /// The panel of the catalogue. Returns the model that the user clicked.
    fn catalog_ui(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) -> Option<usize> {
        const THUMB: usize = 96;
        // A model is safe when this block has the shape of its vertices and
        // the tileset of the block has its pictures: else the game shows a black
        // screen or stops.
        let wanted = &self.catalog;
        let need = wanted.only_fit && wanted.fits.as_ref().map_or(true, |f| f.len() != wanted.entries.len());
        let computed: Option<Vec<bool>> = need.then(|| {
            wanted
                .entries
                .iter()
                .map(|e| {
                    self.editor.has_layouts(&e.portable)
                })
                .collect()
        });
        let favorites = self.favorites.clone();
        let panel = &mut self.catalog;
        if let Some(building) = &panel.building {
            let block = building.0.load(std::sync::atomic::Ordering::Relaxed);
            ui.label(format!("Building the catalogue from all the blocks (one time only): block {block} of 857..."));
            ui.add(egui::ProgressBar::new(block as f32 / 857.0));
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
            return None;
        }
        ui.horizontal(|ui| {
            ui.label("Search:");
            ui.text_edit_singleline(&mut panel.search);
        });
        gen6_ui::widget::checkbox(ui, &mut panel.fav_only, "\u{2605} Favorites only");
        gen6_ui::widget::checkbox(ui, &mut panel.only_fit, "Only the models that this block can take (same shape of vertices)");
        gen6_ui::widget::checkbox(ui, &mut panel.show_hidden, "Show what is hidden")
            .on_hover_text("Pieces of walls, mountains, caves and floors, outlines and effects. Bring back a model with its \u{2714}.");
        if computed.is_some() {
            panel.fits = computed;
        }
        let words: Vec<String> = panel.search.to_lowercase().split_whitespace().map(String::from).collect();
        let is_starred = |entry: &crate::catalog::Entry| favorites.contains(&fav_key(entry));
        let mut shown: Vec<usize> = (0..panel.entries.len())
            .filter(|&i| {
                let name = panel.entries[i].name.to_lowercase();
                words.iter().all(|w| name.contains(w))
                    // (A favorite stays with the objects.)
                    && (is_hidden(&panel.entries[i].name, &panel.sorted) && !is_starred(&panel.entries[i])) == panel.show_hidden
                    && !(panel.only_fit && !panel.fits.as_ref().is_some_and(|f| f[i]))
                    && !(panel.fav_only && !is_starred(&panel.entries[i]))
            })
            .collect();
        // The starred ones come first.
        shown.sort_by_key(|&i| !is_starred(&panel.entries[i]));
        // One model of each group of models that look the same. (All the favorites stay.)
        let mut seen: std::collections::HashSet<&str> = Default::default();
        shown.retain(|&i| {
            let entry = &panel.entries[i];
            same_models().get(entry.name.as_str()).is_none_or(|group| seen.insert(group[0]) || is_starred(entry))
        });
        let kind = if panel.show_hidden { "hidden models" } else { "objects" };
        ui.label(format!("{} {kind}. Click one to put it in the map.", shown.len()));
        if !panel.message.is_empty() {
            ui.label(egui::RichText::new(&panel.message).weak());
        }
        let columns = ((ui.available_width() / (THUMB as f32 + 8.0)).floor() as usize).max(1);
        let rows = shown.len().div_ceil(columns);
        let row_height = THUMB as f32 + 8.0;
        let mut clicked = None;
        let mut toggled: Option<usize> = None;
        let mut sorted: Option<usize> = None;
        let mut made = 0;
        let arc_dir = self.arc_dir.clone();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, row_height, rows, |ui, range| {
            for row in range {
                ui.horizontal(|ui| {
                    for &index in shown.iter().skip(row * columns).take(columns) {
                        let handle = match panel.thumbs.get(&index) {
                            Some(handle) => Some(handle.clone()),
                            None if made < 6 => {
                                made += 1;
                                let entry = &panel.entries[index];
                                let textures = match entry.tileset {
                                    Some(a) => panel
                                        .tilesets
                                        .entry(a)
                                        .or_insert_with(|| crate::data::tileset_textures(&arc_dir, a).unwrap_or_default()),
                                    None => &mut HashMap::new(),
                                };
                                let pixels = crate::thumb::render(&entry.preview, textures, THUMB);
                                let image = egui::ColorImage::from_rgba_unmultiplied([THUMB, THUMB], &pixels);
                                let handle = gen6_ui::textures::load(ctx, format!("thumb{index}"), image, egui::TextureOptions::LINEAR);
                                panel.thumbs.insert(index, handle.clone());
                                Some(handle)
                            }
                            None => None,
                        };
                        let entry = &panel.entries[index];
                        let tip = format!(
                            "{}\n{} seen in {} blocks, {} shapes\nTaken from block {}",
                            entry.name,
                            entry.occurrences,
                            entry.blocks.len(),
                            entry.variants,
                            entry.donor
                        );
                        let response = match handle {
                            Some(h) => ui.add(egui::ImageButton::new(egui::load::SizedTexture::new(h.id(), [THUMB as f32, THUMB as f32]))),
                            None => {
                                ctx.request_repaint();
                                ui.add_sized([THUMB as f32, THUMB as f32], egui::Button::new("..."))
                            }
                        };
                        let card = response.rect;
                        if response.on_hover_text(tip).clicked() {
                            clicked = Some(index);
                        }
                        // The corner at the left: it hides the model, or brings it back. Only under the pointer, not to cover the pictures.
                        if ui.rect_contains_pointer(card) {
                            let area = egui::Rect::from_min_size(card.left_top() + egui::vec2(2.0, 2.0), egui::vec2(22.0, 22.0));
                            let button = ui.interact(area, ui.id().with(("sort", index)), egui::Sense::click());
                            let backdrop = if button.hovered() { egui::Color32::from_black_alpha(190) } else { egui::Color32::from_black_alpha(110) };
                            let (mark, tip) = if panel.show_hidden { ("\u{2714}", "This is an object: show it with the objects") } else { ("\u{2716}", "Not an object: hide it") };
                            ui.painter().rect_filled(area, 4.0, backdrop);
                            ui.painter().text(area.center(), egui::Align2::CENTER_CENTER, mark, egui::FontId::proportional(14.0), egui::Color32::WHITE);
                            if button.on_hover_text(tip).clicked() {
                                sorted = Some(index);
                                clicked = None;
                            }
                        }
                        // The star: it keeps the entry as a favorite.
                        let starred = is_starred(&panel.entries[index]);
                        let star_area = egui::Rect::from_min_size(card.right_top() + egui::vec2(-24.0, 2.0), egui::vec2(22.0, 22.0));
                        let star = ui.interact(star_area, ui.id().with(("star", index)), egui::Sense::click());
                        let backdrop = if star.hovered() { egui::Color32::from_black_alpha(190) } else { egui::Color32::from_black_alpha(110) };
                        ui.painter().rect_filled(star_area, 4.0, backdrop);
                        ui.painter().text(
                            star_area.center(),
                            egui::Align2::CENTER_CENTER,
                            if starred { "\u{2605}" } else { "\u{2606}" },
                            egui::FontId::proportional(16.0),
                            if starred { gen6_ui::theme::color::amber() } else { gen6_ui::theme::color::muted() },
                        );
                        if star.on_hover_text(if starred { "Take the star away" } else { "Keep as a favorite" }).clicked() {
                            toggled = Some(index);
                        }
                    }
                });
            }
        });
        if let Some(index) = sorted {
            // The choice goes to all the models that look the same: none of them takes the place of this one.
            let name = panel.entries[index].name.clone();
            let group = same_models().get(name.as_str()).map(|group| group.iter().map(|n| n.to_string()).collect::<Vec<_>>());
            for name in group.unwrap_or_else(|| vec![name]) {
                panel.sorted.insert(name, !panel.show_hidden);
            }
            save_sorted(&panel.sorted);
        }
        if let Some(index) = toggled {
            let key = fav_key(&panel.entries[index]);
            let starred = if self.favorites.remove(&key) {
                false
            } else {
                self.favorites.insert(key);
                true
            };
            save_favorites(&self.favorites);
            // An entry that the user made and does not want any more goes away.
            if !starred {
                if let Some(at) = panel.mine.iter().position(|&m| m == index) {
                    panel.entries.remove(index);
                    panel.mine.remove(at);
                    for m in panel.mine.iter_mut() {
                        if *m > index {
                            *m -= 1;
                        }
                    }
                    panel.thumbs.clear();
                    panel.fits = None;
                    save_mine(panel);
                                clicked = None;
                }
            }
        }
        clicked
    }
}

#[cfg(test)]
mod test_shaders {
    /// The graphics card reads the shaders only when the page opens: a wrong word in them then stops the application.
    #[test]
    fn the_shaders_are_correct() {
        for shader in [super::SHADER, super::TILES_SHADER] {
            let module = naga::front::wgsl::parse_str(shader).unwrap_or_else(|error| panic!("{}", error.emit_to_string(shader)));
            naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty()).validate(&module).expect("a valid shader");
        }
    }
}

#[cfg(test)]
mod test_models {
    use super::*;

    /// With the dump: a block goes in a .glb file with its ground, its objects and their pictures, and no triangle is lost. With
    /// `GEN6_GLB_OUT` (a folder), the file is written there.
    #[test]
    fn a_block_becomes_a_glb_file_with_all_its_triangles() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let arc = crate::config::archives(Some(&root)).unwrap();
        let editor = Editor::new(&arc, 1).unwrap();
        let tileset = crate::events::maps_of_block(&arc, 1).ok().and_then(|maps| maps.iter().find_map(|at| crate::events::map_tileset(&arc, at.map)));
        let textures = crate::data::tileset_textures(&arc, tileset.expect("a map uses the block")).unwrap();
        let objects = block_objects(&editor, "block_1", [720.0, 0.0], true);
        assert!(objects.len() > 10 && objects.iter().any(|o| o.name == "block_1_ground"), "{}", objects.len());
        let written: usize = objects.iter().flat_map(|o| &o.parts).map(|p| p.indices.len()).sum();
        let whole: usize = editor.meshes().iter().map(|(_, m)| m.indices.chunks_exact(3).filter(|t| t.iter().all(|&i| (i as usize) < m.positions.len())).count() * 3).sum();
        assert_eq!(written, whole);
        let with_pictures = objects.iter().flat_map(|o| &o.parts).filter(|p| textures.contains_key(&p.picture)).count();
        let parts = objects.iter().map(|o| o.parts.len()).sum::<usize>();
        assert!(with_pictures * 10 >= parts * 9, "{with_pictures} of {parts} parts have their picture");
        let file = crate::gltf_export::glb(&objects, &textures).unwrap();
        eprintln!("{} objects, {parts} parts, {} bytes", objects.len(), file.len());
        if let Ok(folder) = std::env::var("GEN6_GLB_OUT") {
            std::fs::write(format!("{folder}/block_1.glb"), file).unwrap();
        }
    }
}

#[cfg(test)]
mod test_tiles {
    use super::*;

    #[test]
    fn a_ray_finds_the_tile_of_its_square() {
        let grid = (40, 40);
        let mut heights = vec![0.0; 41 * 41];
        let side = BLOCK_HALF * 2.0 / 40.0;
        let down = |column: usize, row: usize| Vec3::new(-BLOCK_HALF + side * (column as f32 + 0.3), 500.0, -BLOCK_HALF + side * (row as f32 + 0.6));
        for (column, row) in [(0, 0), (39, 39), (7, 21)] {
            assert_eq!(tile_under(grid, &heights, down(column, row), Vec3::NEG_Y), Some((column, row)));
        }
        // A corner that is high makes the squares around it lean: they are still found.
        heights[21 * 41 + 7] = 90.0;
        assert_eq!(tile_under(grid, &heights, down(7, 21), Vec3::NEG_Y), Some((7, 21)));
        assert_eq!(tile_under(grid, &heights, Vec3::new(BLOCK_HALF + 5.0, 500.0, 0.0), Vec3::NEG_Y), None);
    }
}

#[cfg(test)]
mod place_tests {
    #[test]
    fn the_blocks_of_a_map_keep_their_places() {
        let mut ids = [0xFFFFu16; 8];
        ids[2] = 4;
        let two = [(5, 3, 9), (6, 3, 10)];
        assert_eq!(super::place_blocks(&two, (0, 1), 4, 2, &ids), Ok(vec![(0, 1, 9), (1, 1, 10)]));
        assert!(super::place_blocks(&two, (1, 0), 4, 2, &ids).is_err(), "over a block");
        assert!(super::place_blocks(&two, (3, 1), 4, 2, &ids).is_err(), "out of the grid");
        // The second block can be at the left of the first one.
        assert_eq!(super::place_blocks(&[(5, 3, 9), (4, 4, 10)], (1, 0), 4, 2, &ids), Ok(vec![(1, 0, 9), (0, 1, 10)]));
    }
}

#[cfg(test)]
mod map_at_test {
    #[test]
    fn a_tile_gives_the_map_of_its_cell() {
        let mut zones = vec![0xFFFF; 8 * 4];
        (zones[0], zones[5]) = (3, 7);
        let matrix = crate::events::MatrixLayout { width: 2, height: 1, ids: vec![0, 1], zones };
        assert_eq!(super::map_at(&matrix, 9.5, 9.5), Some(3));
        assert_eq!(super::map_at(&matrix, 50.5, 0.5), Some(7));
        assert_eq!(super::map_at(&matrix, 10.5, 0.5), None);
        assert_eq!(super::map_at(&matrix, 80.5, 0.5), None);
        assert_eq!(super::map_at(&matrix, -1.0, 0.5), None);
    }
}
