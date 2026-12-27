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

//! A layout of a cutscene (the logo and the menus of the title screen): the panes with their pictures, and the animation of the panes at a
//! frame. It draws on the picture of a screen, over the models and the particles.

use crate::raster::Canvas;
use gen6_layout::bclan::{Bclan, Channel};
use gen6_layout::bclyt::{Bclyt, Kind};
use gen6_layout::bundle::Bundle;
use gen6_layout::tex;
use gen6_core::font::GameFont;
use std::collections::{BTreeMap, HashMap};

/// A picture of the layout: the width, the height and the pixels (red, green, blue, opacity).
type Picture = (usize, usize, Vec<u8>);

/// What a material of the layout does when it draws a pane: how it mixes with what is behind, and its seven colors.
#[derive(Clone, Debug)]
struct MaterialInfo {
    name: String,
    /// True when the color is added to what is behind (the glows), false when it takes its place by the opacity.
    additive: bool,
    /// The number of pictures that the material mixes.
    maps: usize,
    /// The seven colors of the material, from 0 to 255: the third one holds the opacity that the animations of the logo change.
    colors: [[f32; 4]; 7],
}

/// The number of a pane, from its name: the game writes it with the ten digits then the 26 letters.
fn number_of(name: &str) -> Option<usize> {
    (!name.is_empty() && name.bytes().all(|c| c.is_ascii_digit() || c.is_ascii_lowercase())).then(|| usize::from_str_radix(name, 36).ok())?
}

/// What a cutscene changes on a pane, over the file and its animations.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PaneChange {
    pub position: Option<[f32; 3]>,
    pub scale: Option<[f32; 2]>,
    /// The opacity, from 0 to 255.
    pub alpha: Option<f32>,
    pub visible: Option<bool>,
    /// The text of a text box.
    pub text: Option<Vec<u16>>,
}

/// A layout with its pictures and its animations.
pub struct Layout {
    layout: Bclyt,
    materials: Vec<MaterialInfo>,
    pictures: HashMap<String, Picture>,
    animations: Vec<Bclan>,
}

/// A 2D matrix: `x' = a x + c y + tx`, `y' = b x + d y + ty`. The layout space has its y axis going up.
#[derive(Clone, Copy)]
struct Affine {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
    tx: f32,
    ty: f32,
}

impl Affine {
    const IDENTITY: Affine = Affine { a: 1.0, b: 0.0, c: 0.0, d: 1.0, tx: 0.0, ty: 0.0 };

    /// `self` after `other`.
    fn then(self, o: Affine) -> Affine {
        Affine {
            a: self.a * o.a + self.c * o.b,
            b: self.b * o.a + self.d * o.b,
            c: self.a * o.c + self.c * o.d,
            d: self.b * o.c + self.d * o.d,
            tx: self.a * o.tx + self.c * o.ty + self.tx,
            ty: self.b * o.tx + self.d * o.ty + self.ty,
        }
    }

    fn apply(self, x: f32, y: f32) -> (f32, f32) {
        (self.a * x + self.c * y + self.tx, self.b * x + self.d * y + self.ty)
    }

    fn translate(x: f32, y: f32) -> Affine {
        Affine { tx: x, ty: y, ..Affine::IDENTITY }
    }

    fn rotate_scale(degrees: f32, sx: f32, sy: f32) -> Affine {
        let (s, c) = degrees.to_radians().sin_cos();
        Affine { a: c * sx, b: s * sx, c: -s * sy, d: c * sy, tx: 0.0, ty: 0.0 }
    }
}

/// The value of a channel of an animation at a frame.
fn sample(animation: &Bclan, channel: &Channel, frame: f32) -> Option<f32> {
    let keys = &channel.keys;
    let first = keys.first()?;
    if channel.curve == 0 || keys.len() == 1 || frame <= animation.frame(first) {
        return Some(animation.value(first, channel.curve));
    }
    for pair in keys.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        let (frame_a, frame_b) = (animation.frame(a), animation.frame(b));
        if frame >= frame_a && frame < frame_b {
            let (value_a, value_b) = (animation.value(a, channel.curve), animation.value(b, channel.curve));
            if channel.curve != 2 || frame_b <= frame_a {
                return Some(value_a);
            }
            // A smooth curve: a Hermite curve with the slopes of the keys.
            let span = frame_b - frame_a;
            let t = (frame - frame_a) / span;
            let (slope_a, slope_b) = (animation.slope(a).unwrap_or(0.0) * span, animation.slope(b).unwrap_or(0.0) * span);
            let (t2, t3) = (t * t, t * t * t);
            return Some((2.0 * t3 - 3.0 * t2 + 1.0) * value_a + (t3 - 2.0 * t2 + t) * slope_a + (-2.0 * t3 + 3.0 * t2) * value_b + (t3 - t2) * slope_b);
        }
    }
    keys.last().map(|last| animation.value(last, channel.curve))
}

/// What the matrix of the image of a material does to the coordinates of a corner: the rotation and the scale turn around the middle.
fn texture_matrix(srt: [f32; 5], uv: [f32; 2]) -> [f32; 2] {
    let [tx, ty, rotation, sx, sy] = srt;
    let (sin, cos) = rotation.to_radians().sin_cos();
    let (dx, dy) = (uv[0] - 0.5, uv[1] - 0.5);
    [cos * sx * dx - sin * sy * dy + 0.5 + tx, sin * sx * dx + cos * sy * dy + 0.5 + ty]
}

/// The color of a picture at a place, as 0 to 1 values. The wrap tells what happens outside of the picture.
fn pixel(picture: &Picture, u: f32, v: f32, wrap: (u8, u8)) -> [f32; 4] {
    let edge = |t: f32, how: u8| match how {
        1 => t - t.floor(),
        2 => {
            let t = t.rem_euclid(2.0);
            if t > 1.0 { 2.0 - t } else { t }
        }
        _ => t.clamp(0.0, 1.0),
    };
    let (u, v) = (edge(u, wrap.0), edge(v, wrap.1));
    let x = ((u * picture.0 as f32) as usize).min(picture.0.saturating_sub(1));
    let y = ((v * picture.1 as f32) as usize).min(picture.1.saturating_sub(1));
    let at = (y * picture.0 + x) * 4;
    picture.2.get(at..at + 4).map_or([1.0; 4], |p| [f32::from(p[0]) / 255.0, f32::from(p[1]) / 255.0, f32::from(p[2]) / 255.0, f32::from(p[3]) / 255.0])
}

/// A corner of a quad on the screen: its place in pixels, its coordinates in the picture and its color.
#[derive(Clone, Copy)]
struct Corner {
    place: (f32, f32),
    uv: [f32; 2],
    color: [f32; 4],
}

/// The colors that a material puts in the place of the black and of the white of its picture, from 0 to 1.
type Shades = [[f32; 4]; 2];
const PLAIN: Shades = [[0.0; 4], [1.0; 4]];

/// Draws a triangle of a picture over the canvas, with the opacity of the pane.
fn triangle(canvas: &mut Canvas, corners: [Corner; 3], picture: Option<(&Picture, (u8, u8))>, shades: Shades, alpha: f32, additive: bool) {
    let [a, b, c] = corners;
    let area = (b.place.0 - a.place.0) * (c.place.1 - a.place.1) - (c.place.0 - a.place.0) * (b.place.1 - a.place.1);
    if area.abs() < 1e-6 {
        return;
    }
    let left = a.place.0.min(b.place.0).min(c.place.0).floor().max(0.0) as usize;
    let right = (a.place.0.max(b.place.0).max(c.place.0).ceil().max(0.0) as usize).min(canvas.width);
    let top = a.place.1.min(b.place.1).min(c.place.1).floor().max(0.0) as usize;
    let bottom = (a.place.1.max(b.place.1).max(c.place.1).ceil().max(0.0) as usize).min(canvas.height);
    for y in top..bottom {
        for x in left..right {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let s0 = ((b.place.0 - px) * (c.place.1 - py) - (c.place.0 - px) * (b.place.1 - py)) / area;
            let s1 = ((c.place.0 - px) * (a.place.1 - py) - (a.place.0 - px) * (c.place.1 - py)) / area;
            let s2 = 1.0 - s0 - s1;
            if s0 < -1e-4 || s1 < -1e-4 || s2 < -1e-4 {
                continue;
            }
            let mix = |f: &dyn Fn(&Corner) -> f32| s0 * f(&a) + s1 * f(&b) + s2 * f(&c);
            let mut color = [mix(&|k| k.color[0]), mix(&|k| k.color[1]), mix(&|k| k.color[2]), mix(&|k| k.color[3])];
            if let Some((picture, wrap)) = picture {
                let found = pixel(picture, mix(&|k| k.uv[0]), mix(&|k| k.uv[1]), wrap);
                for k in 0..4 {
                    color[k] *= shades[0][k] + (shades[1][k] - shades[0][k]) * found[k];
                }
            }
            let opacity = (color[3] * alpha).clamp(0.0, 1.0);
            if opacity <= 0.0 {
                continue;
            }
            let at = y * canvas.width + x;
            for k in 0..3 {
                let new = color[k].clamp(0.0, 1.0) * 255.0;
                if additive {
                    canvas.color[at][k] = (canvas.color[at][k] + new * opacity).min(255.0);
                } else {
                    canvas.color[at][k] += (new - canvas.color[at][k]) * opacity;
                }
            }
        }
    }
}

/// Writes the text of a text box with the font of the game. `to_pixel` gives the place on the picture of a place of the pane.
fn write(canvas: &mut Canvas, layout: &Bclyt, block: usize, font: &GameFont, chars: &[u16], to_pixel: &dyn Fn(f32, f32) -> (f32, f32), alpha: f32) {
    let [width, height] = layout.size(block);
    let (column, row) = layout.origin(block);
    let (left, top) = (-f32::from(column) * width / 2.0, f32::from(row) * height / 2.0);
    let (cell_width, cell_height) = font.cell_size();
    let size = layout.font_size(block);
    let (scale_x, scale_y) = (size[0] / cell_width.max(1) as f32, size[1] / cell_height.max(1) as f32);
    let [between, between_lines] = layout.text_spacing(block);
    let end = chars.iter().position(|&c| c == 0).unwrap_or(chars.len());
    let lines: Vec<&[u16]> = chars[..end].split(|&c| c == u16::from(b'\n')).collect();
    let advance = |c: u16| font.widths(c).map_or(0.0, |w| f32::from(w.advance) * scale_x + between);
    let line_height = cell_height as f32 * scale_y + between_lines;
    let whole = line_height * lines.len() as f32 - between_lines;
    let position = layout.text_position(block);
    // The place of the text in the pane: three columns, then three rows.
    let (across, down) = (position % 3, position / 3);
    // The lines are at the left (1), in the middle (2) or at the right (3). The value 0 follows the place of the text in the pane.
    let align = match layout.text_align(block) {
        0 => across,
        side => side - 1,
    };
    let colors = layout.text_colors(block).map(|c| c.map(|v| f32::from(v) / 255.0));
    for (number, line) in lines.iter().enumerate() {
        let length: f32 = line.iter().map(|&c| advance(c)).sum();
        let mut x = left + (width - length) * f32::from(align) / 2.0;
        let y = top - (height - whole) * f32::from(down) / 2.0 - number as f32 * line_height;
        for &c in *line {
            if let (Some(glyph), Some(widths)) = (font.glyph(c), font.widths(c)) {
                let picture: Picture = (glyph.width, glyph.height, glyph.alpha.iter().flat_map(|&a| [255, 255, 255, a]).collect());
                let from = x + f32::from(widths.left) * scale_x;
                let part = f32::from(widths.glyph) / glyph.width.max(1) as f32;
                let to = from + f32::from(widths.glyph) * scale_x;
                let low = y - glyph.height as f32 * scale_y;
                let corner = |x: f32, y: f32, u: f32, v: f32, color: [f32; 4]| Corner { place: to_pixel(x, y), uv: [u, v], color };
                let corners = [corner(from, y, 0.0, 0.0, colors[0]), corner(to, y, part, 0.0, colors[0]), corner(from, low, 0.0, 1.0, colors[1]), corner(to, low, part, 1.0, colors[1])];
                triangle(canvas, [corners[0], corners[1], corners[2]], Some((&picture, (0, 0))), PLAIN, alpha, false);
                triangle(canvas, [corners[1], corners[3], corners[2]], Some((&picture, (0, 0))), PLAIN, alpha, false);
            }
            x += advance(c);
        }
    }
}

impl Layout {
    /// A layout from a file of the archive of the cutscene data.
    pub fn parse(bytes: &[u8]) -> Option<Layout> {
        Self::parse_named(bytes, "")
    }

    /// The layout of a bundle whose name ends with some letters.
    pub fn parse_named(bytes: &[u8], end: &str) -> Option<Layout> {
        let bundle = Bundle::parse(bytes).ok()?;
        let name = bundle.layouts().into_iter().find(|name| name.ends_with(end))?;
        let layout = Bclyt::parse(&bundle.darc.find(&name)?.data).ok()?;
        let mut pictures = HashMap::new();
        let mut animations = Vec::new();
        for file in &bundle.darc.files {
            let short = file.path.rsplit('/').next().unwrap_or_default().to_string();
            if short.ends_with(".bclim") {
                if let Ok(picture) = tex::decode(&file.data) {
                    pictures.insert(short, (picture.width, picture.height, picture.rgba));
                }
            } else if short.ends_with(".bclan") {
                if let Ok(animation) = Bclan::parse(&file.data) {
                    animations.push(animation);
                }
            }
        }
        let materials = Self::read_materials(&layout);
        Some(Layout { layout, materials, pictures, animations })
    }

    /// Adds the pictures of another bundle that the layout does not have.
    pub fn add_pictures(&mut self, bytes: &[u8]) {
        let Ok(bundle) = Bundle::parse(bytes) else { return };
        for file in &bundle.darc.files {
            let short = file.path.rsplit('/').next().unwrap_or_default();
            if short.ends_with(".bclim") && !self.pictures.contains_key(short) {
                if let Ok(picture) = tex::decode(&file.data) {
                    self.pictures.insert(short.to_string(), (picture.width, picture.height, picture.rgba));
                }
            }
        }
    }

    /// The numbers of the text panes, in the order of the file.
    pub fn text_panes(&self) -> Vec<usize> {
        self.panes_of(Kind::Text)
    }

    /// The numbers of the panes that show a picture. In the window of a screen, it is the background.
    pub fn pictures_of_the_back(&self) -> Vec<usize> {
        self.panes_of(Kind::Picture)
    }

    fn panes_of(&self, kind: Kind) -> Vec<usize> {
        self.layout.nodes().iter().filter(|node| node.kind == kind).filter_map(|node| number_of(&self.layout.name(node.block))).collect()
    }

    /// The materials of the layout (the block `mat1`): the name, the colors, and the blend of the pictures. After the flags come the pictures (4 bytes
    /// each), their matrices (20), the texture coordinates (4), the mixing steps (12), the test of the opacity (8) and the blend (4).
    fn read_materials(layout: &Bclyt) -> Vec<MaterialInfo> {
        let Some(block) = layout.blocks.iter().find(|b| &b.tag == b"mat1") else { return Vec::new() };
        let data = &block.data;
        let count = data.get(8..10).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]) as usize);
        (0..count)
            .filter_map(|i| {
                let offset = u32::from_le_bytes(data.get(12 + 4 * i..16 + 4 * i)?.try_into().ok()?) as usize;
                let m = data.get(offset..)?;
                let name = String::from_utf8_lossy(m.get(..20)?.split(|&b| b == 0).next().unwrap_or(&[])).into_owned();
                let flags = u32::from_le_bytes(m.get(48..52)?.try_into().ok()?) as usize;
                let colors = std::array::from_fn(|k| std::array::from_fn(|c| f32::from(m.get(20 + 4 * k + c).copied().unwrap_or(255))));
                let (maps, matrices, coordinates, steps) = (flags & 3, (flags >> 2) & 3, (flags >> 4) & 3, (flags >> 6) & 7);
                let mut at = 52 + maps * 4 + matrices * 20 + coordinates * 4 + steps * 12;
                if flags & (1 << 9) != 0 {
                    at += 8;
                }
                // The blend: the operation, the factor of the new color and the factor of the color behind. Opacity and one is a glow.
                let additive = flags & (1 << 10) != 0 && m.get(at + 1) == Some(&4) && m.get(at + 2) == Some(&1);
                Some(MaterialInfo { name, additive, maps, colors })
            })
            .collect()
    }

    /// Gives the panes the values that an animation has at a frame.
    fn animate(layout: &mut Bclyt, materials: &mut [MaterialInfo], animation: &Bclan, frame: f32) -> HashMap<usize, [[f32; 4]; 4]> {
        let mut colors: HashMap<usize, [[f32; 4]; 4]> = HashMap::new();
        // The colors of the materials: the tracks of the type 1 have the name of a material.
        for track in animation.tracks.iter().filter(|track| track.kind == 1) {
            let Some(material) = materials.iter_mut().find(|m| m.name == track.name) else { continue };
            for channel in track.channels.iter().filter(|c| &c.kind == b"CLMC") {
                if let Some(value) = sample(animation, channel, frame) {
                    if let Some(slot) = material.colors.get_mut(channel.component as usize / 4) {
                        slot[channel.component as usize % 4] = value;
                    }
                }
            }
        }
        let by_name: HashMap<String, usize> = layout.nodes().iter().map(|node| (layout.name(node.block), node.block)).collect();
        for track in animation.tracks.iter().filter(|track| track.kind == 0) {
            let Some(&block) = by_name.get(&track.name) else { continue };
            for channel in &track.channels {
                let Some(value) = sample(animation, channel, frame) else { continue };
                match (&channel.kind, channel.component) {
                    (b"CLPA", 0..=2) => {
                        let mut place = layout.position(block);
                        place[channel.component as usize] = value;
                        layout.set_position(block, place);
                    }
                    (b"CLPA", 3..=5) => {
                        let mut turn = layout.rotation(block);
                        turn[channel.component as usize - 3] = value;
                        layout.set_rotation(block, turn);
                    }
                    (b"CLPA", 6 | 7) => {
                        let mut scale = layout.scale(block);
                        scale[channel.component as usize - 6] = value;
                        layout.set_scale(block, scale);
                    }
                    (b"CLPA", 8 | 9) => {
                        let mut size = layout.size(block);
                        size[channel.component as usize - 8] = value;
                        layout.set_size(block, size);
                    }
                    (b"CLVI", _) => layout.set_visible(block, value >= 0.5),
                    (b"CLVC", 16) => layout.set_alpha(block, value.clamp(0.0, 255.0).round() as u8),
                    (b"CLVC", 0..=15) => {
                        // The colors of the four corners: red, green, blue and opacity for each.
                        let corners = colors.entry(block).or_insert_with(|| layout.corner_colors(block).map(|c| c.map(f32::from)));
                        corners[channel.component as usize / 4][channel.component as usize % 4] = value;
                    }
                    _ => {}
                }
            }
        }
        colors
    }

    /// The number of the first text box.
    pub fn first_text(&self) -> Option<usize> {
        self.text_panes().into_iter().next()
    }

    /// The place in the list of the nodes of the pane that a step names by its number. The panes, their materials and the groups have
    /// their numbers in one list: a material comes after its pane, and its number leads to the pane.
    fn node_of(&self, number: usize) -> Option<usize> {
        let numbers = self.layout.nodes().iter().enumerate().filter_map(|(at, node)| Some((number_of(&self.layout.name(node.block))?, at))).collect::<Vec<_>>();
        numbers.into_iter().filter(|&(own, _)| own <= number).max().map(|(_, at)| at)
    }

    /// The place, the size and the opacity of a pane as the file has them.
    pub fn pane(&self, pane: usize) -> Option<([f32; 3], [f32; 2], f32)> {
        let block = self.layout.nodes()[self.node_of(pane)?].block;
        Some((self.layout.position(block), self.layout.scale(block), f32::from(self.layout.alpha(block))))
    }

    /// Draws the layout over a canvas. `playing` has the animations that play and the frame of each one, in the order of their starts;
    /// `changes` has what the cutscene changed on the panes, by their number.
    pub fn draw(&self, canvas: &mut Canvas, playing: &[(usize, f32)], changes: &BTreeMap<usize, PaneChange>, font: Option<&GameFont>) {
        let mut layout = self.layout.clone();
        let mut materials = self.materials.clone();
        let mut animated_colors = HashMap::new();
        for &(index, frame) in playing {
            if let Some(found) = self.animations.get(index) {
                let length = f32::from(found.frames());
                let at = if found.looped() && length > 0.0 { frame.rem_euclid(length) } else { frame.min(length) };
                animated_colors.extend(Self::animate(&mut layout, &mut materials, found, at));
            }
        }
        let nodes = layout.nodes();
        let mut texts: HashMap<usize, &[u16]> = HashMap::new();
        for (&pane, change) in changes {
            let Some(at) = self.node_of(pane) else { continue };
            let block = nodes[at].block;
            if let Some(text) = change.text.as_deref() {
                texts.insert(at, text);
            }
            if let Some(place) = change.position {
                layout.set_position(block, place);
            }
            if let Some(scale) = change.scale {
                layout.set_scale(block, scale);
            }
            if let Some(alpha) = change.alpha {
                layout.set_alpha(block, alpha.clamp(0.0, 255.0).round() as u8);
            }
            if let Some(visible) = change.visible {
                layout.set_visible(block, visible);
            }
        }
        let textures = layout.textures();
        let shapes = layout.materials();
        let (width, height) = layout.screen();
        let (scale_x, scale_y) = (canvas.width as f32 / width.max(1.0), canvas.height as f32 / height.max(1.0));
        let (half_width, half_height) = (canvas.width as f32 / 2.0, canvas.height as f32 / 2.0);
        let to_pixel = |x: f32, y: f32| (half_width + x * scale_x, half_height - y * scale_y);

        // The matrix, the opacity and the visibility of each pane, from its parent.
        let mut worlds: Vec<(Affine, f32, bool)> = Vec::with_capacity(nodes.len());
        for node in &nodes {
            let b = node.block;
            let (parent_world, parent_alpha, parent_visible) = node.parent.map_or((Affine::IDENTITY, 1.0, true), |p| worlds[p]);
            let (place, turn, scale) = (layout.position(b), layout.rotation(b), layout.scale(b));
            let world = parent_world.then(Affine::translate(place[0], place[1])).then(Affine::rotate_scale(turn[2], scale[0], scale[1]));
            let own = f32::from(layout.alpha(b)) / 255.0;
            let alpha = if layout.influenced_alpha(b) { own * parent_alpha } else { own };
            worlds.push((world, alpha, parent_visible && layout.visible(b)));
        }

        for (index, node) in nodes.iter().enumerate() {
            let (world, alpha, visible) = worlds[index];
            if !visible || alpha <= 0.0 {
                continue;
            }
            let b = node.block;
            if node.kind == Kind::Text {
                let own;
                let chars = match texts.get(&index) {
                    Some(text) => text,
                    None => {
                        own = layout.text(b).encode_utf16().collect::<Vec<u16>>();
                        own.as_slice()
                    }
                };
                if let Some(font) = font {
                    write(canvas, &layout, b, font, chars, &|x, y| {
                        let (x, y) = world.apply(x, y);
                        to_pixel(x, y)
                    }, alpha);
                }
                continue;
            }
            if node.kind != Kind::Picture && node.kind != Kind::Window {
                continue;
            }
            let is_window = node.kind == Kind::Window;
            let material_number = if is_window { layout.window_material(b) } else { layout.material_index(b) };
            let material = material_number.and_then(|m| shapes.get(m)).copied();
            let info = material_number.and_then(|m| materials.get(m));
            let name = material.and_then(|m| m.texture).and_then(|t| textures.get(t));
            let picture = name.and_then(|name| self.pictures.get(name)).map(|picture| (picture, material.map_or((0, 0), |m| m.wrap)));
            let [pane_width, pane_height] = layout.size(b);
            let (column, row) = layout.origin(b);
            let left = -(f32::from(column)) * pane_width / 2.0;
            let top = f32::from(row) * pane_height / 2.0;
            // A window with one picture for its edge shows it four times, turned to each corner, and its content is inside.
            let edge = if is_window { layout.window_frame_materials(b) } else { Vec::new() };
            let edge = if let [number] = edge[..] { Some(number) } else { None };
            let edge = edge.and_then(|number| {
                let name = textures.get(shapes.get(number)?.texture?)?;
                Some((self.pictures.get(name)?, materials.get(number)))
            });
            if let Some((picture, info)) = edge {
                let (wide, high) = (picture.0 as f32, picture.1 as f32);
                let (right, bottom) = (left + pane_width, top - pane_height);
                let additive = info.is_some_and(|info| info.additive);
                let shades = info.map_or(PLAIN, |info| [info.colors[0], info.colors[1]].map(|color| color.map(|v| v / 255.0)));
                // Each part starts at its corner of the window (`corner`) and goes along an edge until the next part.
                for (corner, from, to) in [
                    ([left, top], [left, top], [right - wide, top - high]),
                    ([right, top], [right - wide, top], [right, bottom + high]),
                    ([right, bottom], [left + wide, bottom + high], [right, bottom]),
                    ([left, bottom], [left, top - high], [left + wide, bottom]),
                ] {
                    let corners: [Corner; 4] = [(from[0], from[1]), (to[0], from[1]), (from[0], to[1]), (to[0], to[1])].map(|(x, y)| {
                        let place = world.apply(x, y);
                        Corner { place: to_pixel(place.0, place.1), uv: [(x - corner[0]).abs() / wide, (y - corner[1]).abs() / high], color: [1.0; 4] }
                    });
                    triangle(canvas, [corners[0], corners[1], corners[2]], Some((picture, (0, 0))), shades, alpha, additive);
                    triangle(canvas, [corners[1], corners[3], corners[2]], Some((picture, (0, 0))), shades, alpha, additive);
                }
            }
            let [edge_width, edge_height] = edge.map_or([0.0; 2], |(picture, _)| [picture.0 as f32, picture.1 as f32]);
            let [over_left, over_right, over_top, over_bottom] = if is_window { layout.window_inflation(b) } else { [0.0; 4] };
            let (left, right) = (left + edge_width - over_left, left + pane_width - edge_width + over_right);
            let (top, bottom) = (top - edge_height + over_top, top - pane_height + edge_height - over_bottom);
            let spots = [(left, top), (right, top), (left, bottom), (right, bottom)];
            let colors = animated_colors.get(&b).copied().unwrap_or_else(|| if is_window { layout.window_colors(b) } else { layout.corner_colors(b) }.map(|c| c.map(f32::from)));
            let mut uvs = if is_window { [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]] } else { layout.corner_uvs(b) };
            if let Some(srt) = material.and_then(|m| m.srt) {
                for uv in uvs.iter_mut() {
                    *uv = texture_matrix(srt, *uv);
                }
            }
            let corners: [Corner; 4] = std::array::from_fn(|k| {
                let (x, y) = world.apply(spots[k].0, spots[k].1);
                Corner { place: to_pixel(x, y), uv: uvs[k], color: colors[k].map(|c| c / 255.0) }
            });
            // A picture that the file does not hold (the game gives it while it runs) shows nothing.
            if picture.is_none() && name.is_some() {
                continue;
            }
            // A material that mixes two pictures takes its opacity from its third color: the animations of the logo flash it.
            let alpha = match info {
                Some(info) if info.maps >= 2 => alpha * info.colors[2][3] / 255.0,
                _ => alpha,
            };
            let additive = info.is_some_and(|info| info.additive);
            let shades = info.filter(|info| info.maps < 2).map_or(PLAIN, |info| [info.colors[0], info.colors[1]].map(|color| color.map(|v| v / 255.0)));
            triangle(canvas, [corners[0], corners[1], corners[2]], picture, shades, alpha, additive);
            triangle(canvas, [corners[1], corners[3], corners[2]], picture, shades, alpha, additive);
        }
    }
}
