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

//! A picture over the map, with the distance of each of its pixels: what is nearer on the map hides it.

use super::egui_wgpu;
use crate::Cover;
use eframe::wgpu;
use std::sync::Arc;

const SHADER: &str = "
@group(0) @binding(0) var colors: texture_2d<f32>;
@group(0) @binding(1) var depths: texture_2d<f32>;
struct Out { @builtin(position) at: vec4<f32>, @location(0) uv: vec2<f32> };
struct Pixel { @location(0) color: vec4<f32>, @builtin(frag_depth) depth: f32 };
@vertex fn vs(@builtin(vertex_index) k: u32) -> Out {
    let p = vec2<f32>(f32((k << 1u) & 2u), f32(k & 2u));
    var out: Out;
    out.at = vec4<f32>(p.x * 2.0 - 1.0, 1.0 - p.y * 2.0, 0.0, 1.0);
    out.uv = p;
    return out;
}
@fragment fn fs(in: Out) -> Pixel {
    let size = vec2<i32>(textureDimensions(colors));
    let at = clamp(vec2<i32>(in.uv * vec2<f32>(size)), vec2<i32>(0), size - 1);
    let color = textureLoad(colors, at, 0);
    if (color.a < 0.004) { discard; }
    var out: Pixel;
    out.color = color;
    out.depth = textureLoad(depths, at, 0).r;
    return out;
}";

struct CoverGpu {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    group: Option<wgpu::BindGroup>,
}

pub(super) struct CoverCallback {
    pub cover: Arc<Cover>,
    pub format: wgpu::TextureFormat,
    pub near: f32,
    pub far: f32,
}

impl CoverCallback {
    fn make(&self, device: &wgpu::Device) -> CoverGpu {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &[entry(0), entry(1)] });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[&layout], push_constant_ranges: &[] });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("gen6 cover"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState { module: &module, entry_point: "vs", compilation_options: Default::default(), buffers: &[] },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: "fs",
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: self.format, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState { format: wgpu::TextureFormat::Depth32Float, depth_write_enabled: false, depth_compare: wgpu::CompareFunction::LessEqual, stencil: Default::default(), bias: Default::default() }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        CoverGpu { pipeline, layout, group: None }
    }
}

impl egui_wgpu::CallbackTrait for CoverCallback {
    fn prepare(&self, device: &wgpu::Device, queue: &wgpu::Queue, _screen: &egui_wgpu::ScreenDescriptor, _encoder: &mut wgpu::CommandEncoder, resources: &mut egui_wgpu::CallbackResources) -> Vec<wgpu::CommandBuffer> {
        if resources.get::<CoverGpu>().is_none() {
            let made = self.make(device);
            resources.insert(made);
        }
        let Some(gpu) = resources.get_mut::<CoverGpu>() else { return Vec::new() };
        let size = wgpu::Extent3d { width: self.cover.width as u32, height: self.cover.height as u32, depth_or_array_layers: 1 };
        let picture = |format, bytes: &[u8]| {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            queue.write_texture(texture.as_image_copy(), bytes, wgpu::ImageDataLayout { offset: 0, bytes_per_row: Some(size.width * 4), rows_per_image: None }, size);
            texture.create_view(&Default::default())
        };
        let depths: Vec<f32> = self.cover.depth.iter().map(|&d| if d < self.far { (self.far * (d.max(self.near) - self.near) / (d.max(self.near) * (self.far - self.near))).clamp(0.0, 1.0) } else { 1.0 }).collect();
        let (colors, depths) = (picture(wgpu::TextureFormat::Rgba8Unorm, &self.cover.rgba), picture(wgpu::TextureFormat::R32Float, bytemuck::cast_slice(&depths)));
        gpu.group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &gpu.layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&colors) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&depths) }],
        }));
        Vec::new()
    }

    fn paint(&self, _info: eframe::egui::PaintCallbackInfo, pass: &mut wgpu::RenderPass<'static>, resources: &egui_wgpu::CallbackResources) {
        let Some(gpu) = resources.get::<CoverGpu>() else { return };
        let Some(group) = &gpu.group else { return };
        pass.set_pipeline(&gpu.pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.draw(0..3, 0..1);
    }
}
