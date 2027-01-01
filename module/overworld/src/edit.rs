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

//! Changes a block of the game and writes it back.
//!
//! A block is a pack of parts. The parts with a model hold the ground, the
//! objects and the tall grass. The tool changes the data of the model in the
//! file itself, so the game reads the result like an original block.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

mod cut;

use crate::bch::{Bch, Mesh};
use crate::bch_edit::{self, MaterialBlob, NewGeometry};
use crate::garc;
use gen6_core::posing::Affine;

/// The parts of a block that hold a model: the ground with its objects, and
/// the tall grass of the encounters.
const MODEL_PARTS: [usize; 2] = [1, 5];

/// A block that can be changed.
#[derive(Clone)]
pub struct EditableBlock {
    pub id: usize,
    /// True when the block was compressed in the archive.
    compressed: bool,
    /// The data of the pack, not compressed.
    pack: Vec<u8>,
    ranges: Vec<(usize, usize)>,
    /// The meshes, with the part of the pack that holds each of them.
    pub meshes: Vec<(usize, Mesh)>,
}

/// The straight line that gives a texture coordinate from a coordinate of the position, on a mesh whose picture lies
/// flat: its slope and its value at zero, measured between the two vertices that are the farthest apart.
fn line(positions: &[[f32; 3]], uvs: &[[f32; 2]], axis: usize, coordinate: usize) -> (f32, f32) {
    let points = positions.iter().zip(uvs).map(|(p, uv)| (p[axis], uv[coordinate]));
    let low = points.clone().min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or_default();
    let high = points.max_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or_default();
    let slope = if high.0 - low.0 > 1.0 { (high.1 - low.1) / (high.0 - low.0) } else { 0.0 };
    (slope, low.1 - slope * low.0)
}

/// What a number of a vertex is.
#[derive(Clone, Copy, PartialEq)]
enum Value {
    Position,
    Normal,
    Picture,
    Color,
    /// A color written as four signed bytes (the strips of the path borders): 127 is the full value, not 255.
    SignedColor,
    /// A color written as four real numbers (the tall grass).
    Shade,
}

/// The values of a vertex of a layout (the text of `Places::layout`), in their order: what they are, where they start
/// and how long they are. None for a layout with values that are not known.
fn values_of(layout: &str) -> Option<Vec<(Value, usize, usize)>> {
    let formats = layout.rsplit_once('[')?.1.trim_end_matches(']');
    let mut found: Vec<(Value, usize, usize)> = Vec::new();
    let mut at = 0;
    for format in formats.split(',') {
        let (value, size) = match format.trim().parse::<u32>().ok()? {
            11 if found.is_empty() => (Value::Position, 12),
            11 => (Value::Normal, 12),
            7 => (Value::Picture, 8),
            12 => (Value::SignedColor, 4),
            13 => (Value::Color, 4),
            15 => (Value::Shade, 16),
            _ => return None,
        };
        found.push((value, at, size));
        at += size;
    }
    Some(found)
}

/// Where the place in the picture starts in a vertex of a layout.
pub(crate) fn picture_offset(layout: &str) -> Option<usize> {
    values_of(layout)?.into_iter().find(|value| value.0 == Value::Picture).map(|value| value.1)
}

/// The piece with its vertices made as `layout` says, so that a mesh made this way can take it: the values that both
/// have are copied; a vertex that gets a normal looks up, one that gets a color is white.
pub(crate) fn reshape(piece: &PortablePart, layout: &str) -> Option<PortablePart> {
    let (from, to) = (values_of(&piece.layout)?, values_of(layout)?);
    let stride = to.iter().map(|v| v.2).sum::<usize>();
    let mut vertices = Vec::with_capacity(piece.vertices.len() / piece.stride.max(1) * stride);
    for vertex in piece.vertices.chunks_exact(piece.stride.max(1)) {
        let mut taken: Vec<usize> = Vec::new();
        for &(value, _, size) in &to {
            // The second picture of a vertex that had one only takes the place of the first.
            let colors = |v: Value| matches!(v, Value::Color | Value::SignedColor);
            let same = |used: bool| from.iter().position(|f| (f.0 == value || colors(f.0) && colors(value)) && (used || !taken.contains(&f.1)));
            match same(false).or_else(|| same(true)) {
                Some(k) => {
                    let start = from[k].1;
                    taken.push(start);
                    let bytes = vertex.get(start..start + from[k].2)?;
                    match (from[k].0, value) {
                        (Value::SignedColor, Value::Color) => vertices.extend(bytes.iter().map(|&b| (u32::from((b as i8).max(0) as u8) * 255 / 127) as u8)),
                        (Value::Color, Value::SignedColor) => vertices.extend(bytes.iter().map(|&b| (u32::from(b) * 127 / 255) as u8)),
                        _ => vertices.extend_from_slice(bytes),
                    }
                }
                None if value == Value::Color => vertices.extend_from_slice(&[255; 4]),
                None if value == Value::SignedColor => vertices.extend_from_slice(&[127; 4]),
                None if value == Value::Shade => vertices.extend([1.0f32; 4].iter().flat_map(|n| n.to_le_bytes())),
                None if value == Value::Normal => vertices.extend([0.0f32, 1.0, 0.0].iter().flat_map(|n| n.to_le_bytes())),
                None => vertices.extend(std::iter::repeat_n(0, size)),
            }
        }
    }
    let place = |wanted: Value| to.iter().find(|v| v.0 == wanted).map(|v| v.1);
    Some(PortablePart { layout: layout.to_string(), stride, position_inside: place(Value::Position)?, normal_inside: place(Value::Normal), vertices, ..piece.clone() })
}

/// A piece of an object, with the data of its vertices as a file stores them.
#[derive(Clone, Debug)]
pub struct PortablePart {
    pub material: String,
    /// How a vertex is made. A block can take the piece only in a mesh that
    /// has the same material and the same layout.
    pub layout: String,
    pub stride: usize,
    pub position_inside: usize,
    pub normal_inside: Option<usize>,
    /// The vertices, one after the other.
    pub vertices: Vec<u8>,
    /// Three numbers for each triangle, from the first vertex of the piece.
    pub indices: Vec<u32>,
    /// The group of drawing of the mesh (0 to 3).
    pub group: usize,
    /// The material itself, so that a block that does not have it can get it.
    pub blob: Option<MaterialBlob>,
}

/// An object taken from a block, to be put in a block. It holds data of the
/// game: do not share it.
#[derive(Clone, Debug)]
pub struct Portable {
    /// The block and the number of the object where it was taken.
    pub origin: (usize, usize),
    pub low: [f32; 3],
    pub high: [f32; 3],
    pub parts: Vec<PortablePart>,
}

const PORTABLE_MAGIC: &[u8; 5] = b"MSOB2";

/// The block of an object that does not come from a block of the game.
pub const NO_ORIGIN: usize = u32::MAX as usize;

/// Writes numbers and texts one after the other.
struct Writer(Vec<u8>);

impl Writer {
    fn number(&mut self, v: usize) {
        self.0.extend_from_slice(&(v as u32).to_le_bytes());
    }
    fn bytes(&mut self, b: &[u8]) {
        self.number(b.len());
        self.0.extend_from_slice(b);
    }
    fn text(&mut self, t: &str) {
        self.bytes(t.as_bytes());
    }
    fn entries(&mut self, list: &[(u8, usize)]) {
        self.number(list.len());
        for (kind, at) in list {
            self.number(*kind as usize);
            self.number(*at);
        }
    }
    fn strings(&mut self, list: &[(usize, String)]) {
        self.number(list.len());
        for (at, text) in list {
            self.number(*at);
            self.text(text);
        }
    }
}

/// Reads what a `Writer` wrote.
struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, size: usize) -> Result<&'a [u8], String> {
        let bytes = self.data.get(self.at..self.at + size).ok_or("the object is cut")?;
        self.at += size;
        Ok(bytes)
    }
    fn number(&mut self) -> Result<usize, String> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    }
    fn float(&mut self) -> Result<f32, String> {
        let b = self.take(4)?;
        Ok(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn bytes(&mut self) -> Result<Vec<u8>, String> {
        let size = self.number()?;
        Ok(self.take(size)?.to_vec())
    }
    fn text(&mut self) -> Result<String, String> {
        Ok(String::from_utf8_lossy(&self.bytes()?).into_owned())
    }
    fn entries(&mut self) -> Result<Vec<(u8, usize)>, String> {
        let count = self.number()?;
        (0..count).map(|_| Ok((self.number()? as u8, self.number()?))).collect()
    }
    fn strings(&mut self) -> Result<Vec<(usize, String)>, String> {
        let count = self.number()?;
        (0..count).map(|_| Ok((self.number()?, self.text()?))).collect()
    }
}

impl Portable {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut w = Writer(PORTABLE_MAGIC.to_vec());
        w.number(self.origin.0);
        w.number(self.origin.1);
        for v in self.low.iter().chain(&self.high) {
            w.0.extend_from_slice(&v.to_le_bytes());
        }
        w.number(self.parts.len());
        for part in &self.parts {
            w.text(&part.material);
            w.text(&part.layout);
            w.number(part.stride);
            w.number(part.position_inside);
            w.number(part.normal_inside.map_or(u32::MAX as usize, |n| n));
            w.bytes(&part.vertices);
            w.number(part.indices.len());
            for i in &part.indices {
                w.0.extend_from_slice(&i.to_le_bytes());
            }
            w.number(part.group);
            match &part.blob {
                None => w.number(0),
                Some(m) => {
                    w.number(1);
                    w.text(&m.name);
                    w.text(&m.label);
                    w.number(m.params_at);
                    w.bytes(&m.header);
                    w.entries(&m.header_entries);
                    w.strings(&m.header_strings);
                    w.bytes(&m.region);
                    w.entries(&m.region_entries);
                    w.strings(&m.region_strings);
                    w.bytes(&m.commands);
                    w.number(m.second_words);
                }
            }
        }
        w.0
    }

    pub fn from_bytes(data: &[u8]) -> Result<Portable, String> {
        if data.get(..5) != Some(PORTABLE_MAGIC) {
            return Err("this is not an object of Gen6 Editor (or it is from an older version: copy it again)".into());
        }
        let mut r = Reader { data, at: 5 };
        let origin = (r.number()?, r.number()?);
        let mut low = [0.0; 3];
        let mut high = [0.0; 3];
        for v in low.iter_mut().chain(high.iter_mut()) {
            *v = r.float()?;
        }
        let count = r.number()?;
        let mut parts = Vec::new();
        for _ in 0..count {
            let material = r.text()?;
            let layout = r.text()?;
            let stride = r.number()?;
            let position_inside = r.number()?;
            let normal = r.number()?;
            let vertices = r.bytes()?;
            let index_count = r.number()?;
            let mut indices = Vec::with_capacity(index_count);
            for _ in 0..index_count {
                indices.push(r.number()? as u32);
            }
            let group = r.number()?;
            let blob = if r.number()? == 0 {
                None
            } else {
                let name = r.text()?;
                let label = r.text()?;
                let params_at = r.number()?;
                let header = r.bytes()?;
                let header_entries = r.entries()?;
                let header_strings = r.strings()?;
                let region = r.bytes()?;
                let region_entries = r.entries()?;
                let region_strings = r.strings()?;
                let commands = r.bytes()?;
                let second_words = r.number()?;
                Some(MaterialBlob { name, label, params_at, header, header_entries, header_strings, region, region_entries, region_strings, commands, second_words })
            };
            parts.push(PortablePart {
                material,
                layout,
                stride,
                position_inside,
                normal_inside: (normal != u32::MAX as usize).then_some(normal),
                vertices,
                indices,
                group,
                blob,
            });
        }
        Ok(Portable { origin, low, high, parts })
    }
}

/// A copy of some vertices, moved by an offset. The vertices are from the
/// block itself (`source`) or from an object that was taken from a block
/// (`foreign`).
pub struct CopyRequest {
    /// The number of a mesh and the vertices of this mesh to copy.
    pub source: Vec<(usize, Vec<usize>)>,
    pub foreign: Option<Portable>,
    /// The copy turns by this angle (radians) around the vertical axis that
    /// goes through this point (x and z), then moves by `delta`.
    pub centre: [f32; 2],
    pub pose: Pose,
    pub delta: [f32; 3],
}

/// How an object is turned and resized. The turn is around the vertical axis through the centre of the object. The size grows from
/// that axis and from `floor`, the lowest point of the object: a tree that grows stays on the ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub yaw: f32,
    pub scale: [f32; 3],
    pub floor: f32,
}

/// The size of an object that is not resized.
pub const ONE: [f32; 3] = [1.0; 3];

/// A turn alone.
impl From<f32> for Pose {
    fn from(yaw: f32) -> Pose {
        Pose { yaw, scale: ONE, floor: 0.0 }
    }
}

/// Rewrites the position and the normal of a vertex with a matrix. `bytes` is the vertex as the file stores it.
pub(crate) fn move_to_space(bytes: &mut [u8], position: usize, normal: Option<usize>, matrix: &Affine) {
    let read = |b: &[u8], at: usize| f32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
    let write = |b: &mut [u8], at: usize, values: [f32; 3]| {
        for (axis, value) in values.iter().enumerate() {
            b[at + 4 * axis..at + 4 * axis + 4].copy_from_slice(&value.to_le_bytes());
        }
    };
    let place = matrix.point(std::array::from_fn(|axis| read(bytes, position + 4 * axis)));
    write(bytes, position, place);
    if let Some(at) = normal {
        let turned = matrix.direction(std::array::from_fn(|axis| read(bytes, at + 4 * axis)));
        let length = turned.iter().map(|n| n * n).sum::<f32>().sqrt();
        write(bytes, at, if length > 1e-6 { turned.map(|n| n / length) } else { turned });
    }
}

/// [`transform_vertex`] for a vertex that the file gives in the space of a bone. `from` moves the stored numbers to the space of the
/// model, `to` moves the space of the mesh that receives the vertex to the space of the model; `None` for a space of the model.
#[allow(clippy::too_many_arguments)]
pub(crate) fn transform_vertex_in(bytes: &mut [u8], position: usize, normal: Option<usize>, from: Option<&Affine>, to: Option<&Affine>, centre: [f32; 2], pose: impl Into<Pose>, delta: [f32; 3]) {
    if let Some(matrix) = from {
        move_to_space(bytes, position, normal, matrix);
    }
    transform_vertex(bytes, position, normal, centre, pose, delta);
    if let Some(matrix) = to.and_then(Affine::inverse) {
        move_to_space(bytes, position, normal, &matrix);
    }
}

/// Turns and resizes the position and the normal of a vertex, then moves the position. `bytes` is the vertex as the file stores it.
pub(crate) fn transform_vertex(bytes: &mut [u8], position: usize, normal: Option<usize>, centre: [f32; 2], pose: impl Into<Pose>, delta: [f32; 3]) {
    let Pose { yaw, scale, floor } = pose.into();
    let read = |b: &[u8], at: usize| f32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
    let write = |b: &mut [u8], at: usize, values: [f32; 3]| {
        for (axis, value) in values.iter().enumerate() {
            b[at + 4 * axis..at + 4 * axis + 4].copy_from_slice(&value.to_le_bytes());
        }
    };
    if yaw == 0.0 && scale == ONE {
        // Only the position moves, and every other byte stays.
        let moved = std::array::from_fn(|axis| read(bytes, position + 4 * axis) + delta[axis]);
        write(bytes, position, moved);
        return;
    }
    let (sin, cos) = yaw.sin_cos();
    let x = (read(bytes, position) - centre[0]) * scale[0];
    let y = floor + (read(bytes, position + 4) - floor) * scale[1];
    let z = (read(bytes, position + 8) - centre[1]) * scale[2];
    write(bytes, position, [centre[0] + cos * x - sin * z + delta[0], y + delta[1], centre[1] + sin * x + cos * z + delta[2]]);
    if let Some(at) = normal {
        let (mut x, mut y, mut z) = (read(bytes, at), read(bytes, at + 4), read(bytes, at + 8));
        // A surface that is stretched along an axis leans away from it: the normal shrinks there, and keeps its length.
        if scale != ONE {
            let length = (x * x + y * y + z * z).sqrt();
            (x, y, z) = (x / scale[0], y / scale[1], z / scale[2]);
            let now = (x * x + y * y + z * z).sqrt();
            if now > 0.0 {
                (x, y, z) = (x * length / now, y * length / now, z * length / now);
            }
        }
        write(bytes, at, [cos * x - sin * z, y, sin * x + cos * z]);
    }
}

/// The place that a copy takes in the meshes of a block.
enum Piece {
    /// Vertices of the block.
    Own(Vec<usize>),
    /// The piece of a foreign object with this number.
    Foreign(usize),
}

/// The vertices that a copy added to a mesh: the number of the mesh, the
/// number of the first new vertex and how many there are.
pub type AddedVertices = (usize, usize, usize);

/// The size of a door model in the list of the props, in bytes.
pub(crate) const PROP_SIZE: usize = 0x2c;

/// A door model that the game puts at a door. The place is in units of the
/// map (the matrix), not of the block.
#[derive(Clone, Debug, PartialEq)]
pub struct Prop {
    pub kind: u32,
    pub scale: [f32; 3],
    pub turn: [f32; 3],
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub tail: u32,
}

/// Adds `delta` to the heights of a collision model: its boxes and its points. The other bytes stay.
fn raise_collision(data: &mut [u8], delta: f32) {
    if data.len() < 32 || &data[0..4] != b"coll" {
        return;
    }
    let word = |data: &[u8], at: usize| data.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let add = |data: &mut [u8], at: usize| {
        // An empty box has no real height: it stays.
        if let Some(y) = data.get(at..at + 4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).filter(|y| y.abs() < 1.0e29) {
            data[at..at + 4].copy_from_slice(&(y + delta).to_le_bytes());
        }
    };
    let [Some(levels), Some(x), Some(y), Some(z)] = [16, 20, 24, 28].map(|at| word(data, at).map(|v| v as usize)) else { return };
    let per_box = x * y * z;
    if levels < 2 || per_box == 0 || per_box > 4096 {
        return;
    }
    let (mut boxes, mut leaves) = (0usize, 1usize);
    for _ in 1..levels {
        leaves *= per_box;
        boxes += leaves;
    }
    for index in 0..boxes {
        add(data, 32 + 32 * index + 4);
        add(data, 32 + 32 * index + 20);
    }
    let spans_at = 32 + 32 * boxes;
    let positions_at = spans_at + 8 * leaves;
    // A point that two leaves have is in the list twice: the end of the list is the end of the last leaf.
    let points = (0..leaves).filter_map(|leaf| Some((word(data, spans_at + 8 * leaf)? as i32).max(0) as usize + (word(data, spans_at + 8 * leaf + 4)? as i32).max(0) as usize)).max().unwrap_or(0);
    for point in 0..points {
        add(data, positions_at + 16 * point + 4);
    }
}

/// The objects of a block, from the part of its pack that has them.
pub(crate) fn props_of(bytes: &[u8]) -> Vec<Prop> {
    if bytes.len() < 4 {
        return Vec::new();
    }
    let count = get(bytes, 0);
    if count > 64 || 4 + count * PROP_SIZE > bytes.len() {
        return Vec::new();
    }
    let float = |at: usize| f32::from_bits(get(bytes, at) as u32);
    (0..count)
        .map(|i| {
            let b = 4 + i * PROP_SIZE;
            Prop {
                kind: get(bytes, b) as u32,
                scale: [float(b + 4), float(b + 8), float(b + 12)],
                turn: [float(b + 16), float(b + 20), float(b + 24)],
                x: float(b + 28),
                y: float(b + 32),
                z: float(b + 36),
                tail: get(bytes, b + 40) as u32,
            }
        })
        .collect()
}

/// The tiles of a block: a grid of attributes. An attribute has the number of
/// the ground in its high byte, and flags in the other bytes.
#[derive(Clone, PartialEq, Debug)]
pub struct Attributes {
    pub width: usize,
    pub height: usize,
    /// Row after row.
    pub cells: Vec<u32>,
}

/// The groups of vertices that touch each other (a tree, a bush, a house).
pub fn mesh_groups(mesh: &Mesh) -> Vec<Vec<usize>> {
    let n = mesh.positions.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(p: &mut [usize], mut x: usize) -> usize {
        while p[x] != x {
            p[x] = p[p[x]];
            x = p[x];
        }
        x
    }
    for t in mesh.indices.chunks_exact(3) {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= n || b >= n || c >= n {
            continue;
        }
        let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
        parent[ra] = rb;
        let (rb, rc) = (find(&mut parent, b), find(&mut parent, c));
        parent[rb] = rc;
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = Default::default();
    // A vertex that no triangle uses is not there: what was deleted leaves its vertices in the file.
    let used: std::collections::HashSet<usize> = mesh.indices.iter().map(|&i| i as usize).collect();
    for v in (0..n).filter(|v| used.contains(v)) {
        let root = find(&mut parent, v);
        groups.entry(root).or_default().push(v);
    }
    groups.into_values().collect()
}

fn get(b: &[u8], p: usize) -> usize {
    u32::from_le_bytes([b[p], b[p + 1], b[p + 2], b[p + 3]]) as usize
}

fn put(b: &mut [u8], p: usize, v: usize) {
    b[p..p + 4].copy_from_slice(&(v as u32).to_le_bytes());
}

/// The size rounded up to a multiple of `a`.
pub(crate) fn align(v: usize, a: usize) -> usize {
    v.div_ceil(a) * a
}

impl EditableBlock {
    /// The block as it is now: the file that the tool wrote on the SD card, else the one of the game.
    pub fn load(arc_dir: &str, block: usize) -> Result<Self, String> {
        match sd_block(block) {
            Some(file) => Self::from_file(&file, block),
            None => Self::load_game(arc_dir, block),
        }
    }

    /// The block as the game has it.
    pub fn load_game(arc_dir: &str, block: usize) -> Result<Self, String> {
        let files = garc::read(&crate::garc::locate(arc_dir, crate::garc::Archive::Blocks))?;
        let raw = files.get(block).and_then(|f| f.first()).ok_or("no such block")?;
        let compressed = raw.first() == Some(&0x11);
        let pack = if compressed { gen6_core::lz::decompress(raw)? } else { raw.clone() };
        Self::from_pack(block, compressed, pack)
    }

    /// Opens a block from a file of the folder `land` of the SD card.
    pub fn from_file(path: &Path, block: usize) -> Result<Self, String> {
        let raw = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let compressed = raw.first() == Some(&0x11);
        let pack = if compressed { gen6_core::lz::decompress(&raw)? } else { raw };
        Self::from_pack(block, compressed, pack)
    }

    fn from_pack(id: usize, compressed: bool, pack: Vec<u8>) -> Result<Self, String> {
        let ranges = gen6_core::bundle::ranges(&pack)?;
        let mut meshes = Vec::new();
        for part in MODEL_PARTS {
            let Some(&(start, end)) = ranges.get(part) else { continue };
            let bytes = &pack[start..end];
            if !bytes.starts_with(b"BCH\0") {
                continue;
            }
            for mut mesh in Bch::parse(bytes)?.meshes()? {
                // A triangle that is one vertex three times shows nothing: an empty mesh has one when it is written.
                mesh.indices = mesh.indices.chunks_exact(3).filter(|t| t[0] != t[1] || t[1] != t[2]).flatten().copied().collect();
                meshes.push((part, mesh));
            }
        }
        Ok(EditableBlock { id, compressed, pack, ranges, meshes })
    }

    /// The height of the ground of a block: the middle one of the flat triangles of its collision model. None when the
    /// block has no ground.
    pub fn floors(pack: &[u8]) -> Result<Vec<f32>, String> {
        let block = Self::from_pack(0, false, pack.to_vec())?;
        Ok(block.collision_triangles()?.iter().filter(|t| (t[0][1] - t[1][1]).abs() < 0.5 && (t[0][1] - t[2][1]).abs() < 0.5).map(|t| t[0][1]).collect())
    }

    /// The pack of a block with all of it higher by `delta`: the model, the tall grass and the collision model. The props
    /// are not in the models: the caller moves them.
    pub fn raised(pack: &[u8], delta: f32) -> Result<Vec<u8>, String> {
        let mut block = Self::from_pack(0, false, pack.to_vec())?;
        for mesh in 0..block.meshes.len() {
            let vertices: Vec<usize> = (0..block.meshes[mesh].1.positions.len()).collect();
            block.translate(mesh, &vertices, [0.0, delta, 0.0])?;
        }
        let mut pack = block.compacted_pack()?;
        if let Some(&(start, end)) = gen6_core::bundle::ranges(&pack)?.get(2) {
            raise_collision(&mut pack[start..end], delta);
        }
        Ok(pack)
    }

    /// The grid of tiles of the block (the part 0 of the pack).
    pub fn attributes(&self) -> Result<Attributes, String> {
        let &(start, end) = self.ranges.first().ok_or("the block has no part")?;
        let bytes = &self.pack[start..end];
        let width = u16::from_le_bytes([bytes[0], bytes[1]]) as usize;
        let height = u16::from_le_bytes([bytes[2], bytes[3]]) as usize;
        if 4 + 4 * width * height > bytes.len() {
            return Err("the grid of tiles is cut".into());
        }
        let cells = (0..width * height).map(|i| get(bytes, 4 + 4 * i) as u32).collect();
        Ok(Attributes { width, height, cells })
    }

    /// The door models of the block (the part 3 of the pack): the game puts
    /// them at the props of the buildings, at the places in this list.
    pub fn props(&self) -> Vec<Prop> {
        self.ranges.get(3).map_or_else(Vec::new, |&(start, end)| props_of(&self.pack[start..end]))
    }

    /// Writes the props in place (as many as the block has).
    pub fn set_props(&mut self, props: &[Prop]) -> Result<(), String> {
        let Some(&(start, end)) = self.ranges.get(3) else { return Ok(()) };
        let count = get(&self.pack[start..end], 0);
        if 4 + count * PROP_SIZE > end - start {
            return Err("the list of props of the block is cut".into());
        }
        if count != props.len() {
            // The list gets longer or shorter: the part is made again, with the same data after the list.
            let old = &self.pack[start..end];
            let mut part = (props.len() as u32).to_le_bytes().to_vec();
            part.resize(4 + props.len() * PROP_SIZE, 0);
            part.extend_from_slice(&old[4 + count * PROP_SIZE..]);
            part.resize(part.len().div_ceil(gen6_core::bundle::ALIGNMENT) * gen6_core::bundle::ALIGNMENT, 0);
            let made = gen6_core::bundle::replace_part(&self.pack, 3, &part)?;
            *self = Self::from_pack(self.id, self.compressed, made)?;
            if self.ranges.get(3).map_or(true, |&(s, e)| get(&self.pack[s..e], 0) != props.len()) {
                return Err("the list of props could not change its length".into());
            }
        }
        let Some(&(start, _)) = self.ranges.get(3) else { return Ok(()) };
        for (i, d) in props.iter().enumerate() {
            let b = start + 4 + i * PROP_SIZE;
            put(&mut self.pack, b, d.kind as usize);
            for (k, v) in d.scale.iter().chain(&d.turn).chain(&[d.x, d.y, d.z]).enumerate() {
                put(&mut self.pack, b + 4 + 4 * k, v.to_bits() as usize);
            }
            put(&mut self.pack, b + 40, d.tail as usize);
        }
        Ok(())
    }

    /// Writes the grid of tiles in place. The size of the file does not change.
    pub fn set_attributes(&mut self, attributes: &Attributes) -> Result<(), String> {
        let current = self.attributes()?;
        if current.width != attributes.width || current.height != attributes.height {
            return Err("the grid has another size".into());
        }
        let start = self.ranges[0].0;
        for (i, &value) in attributes.cells.iter().enumerate() {
            put(&mut self.pack, start + 4 + 4 * i, value as usize);
        }
        Ok(())
    }

    /// A line that describes the collision part (for the tests).
    pub fn collision_debug(&self) -> String {
        let Some(&(start, end)) = self.ranges.get(2) else { return "no part".into() };
        let d = &self.pack[start..end];
        let w = |i: usize| d.get(4 * i..4 * i + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        let spans: Vec<String> = (0..20).map(|i| format!("{}:{}", w(8 + 8 * 20 + 2 * i), w(8 + 8 * 20 + 2 * i + 1))).collect();
        format!("len {} head {:08x} {:08x} {:08x} {:08x} | {:08x} {:08x} {:08x} {:08x} | spans {}", d.len(), w(0), w(1), w(2), w(3), w(4), w(5), w(6), w(7), spans.join(" "))
    }

    /// The triangles of the collision model of the block (in units of the block), each one once.
    pub fn collision_triangles(&self) -> Result<Vec<[[f32; 3]; 3]>, String> {
        let &(start, end) = self.ranges.get(2).ok_or("the block has no collision part")?;
        let data = &self.pack[start..end];
        if data.len() < 32 || &data[0..4] != b"coll" {
            return Err("the block has no collision model".into());
        }
        let word = |at: usize| -> Result<u32, String> {
            data.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).ok_or_else(|| "the collision model is cut".to_string())
        };
        let float = |at: usize| -> Result<f32, String> { word(at).map(f32::from_bits) };
        let (levels, x, y, z) = (word(16)? as usize, word(20)? as usize, word(24)? as usize, word(28)? as usize);
        let per_box = x * y * z;
        if levels < 2 || per_box == 0 || per_box > 4096 {
            return Err("the collision model has an unknown shape".into());
        }
        let mut boxes = 0usize;
        let mut leaves = 1usize;
        for _ in 1..levels {
            leaves *= per_box;
            boxes += leaves;
        }
        let spans_at = 32 + 32 * boxes;
        let positions_at = spans_at + 8 * leaves;
        let mut seen: std::collections::HashSet<[u32; 9]> = Default::default();
        let mut out = Vec::new();
        for leaf in 0..leaves {
            let first = word(spans_at + 8 * leaf)? as i32;
            let count = word(spans_at + 8 * leaf + 4)? as i32;
            if first < 0 || count <= 0 {
                continue;
            }
            for t in 0..(count as usize) / 3 {
                let mut tri = [[0f32; 3]; 3];
                for (k, p) in tri.iter_mut().enumerate() {
                    let at = positions_at + 16 * (first as usize + 3 * t + k);
                    *p = [float(at)?, float(at + 4)?, float(at + 8)?];
                }
                let key = [
                    tri[0][0].to_bits(), tri[0][1].to_bits(), tri[0][2].to_bits(),
                    tri[1][0].to_bits(), tri[1][1].to_bits(), tri[1][2].to_bits(),
                    tri[2][0].to_bits(), tri[2][1].to_bits(), tri[2][2].to_bits(),
                ];
                if seen.insert(key) {
                    out.push(tri);
                }
            }
        }
        Ok(out)
    }

    /// Turns the whole block around its centre by quarter turns (1 = a quarter turn so that what
    /// was at the east is now at the south, 3 = the other way): the ground and the objects, the tall
    /// grass, the collision model, the grid of tiles and the door models. `cell` is the place
    /// (column, row) of the block in the grid of the world, which the door models need.
    pub fn rotate_quarters(&mut self, quarters: usize, cell: (usize, usize)) -> Result<(), String> {
        let q = quarters % 4;
        if q == 0 {
            return Ok(());
        }
        let yaw = q as f32 * std::f32::consts::FRAC_PI_2;
        let turn = |x: f32, z: f32| -> (f32, f32) {
            match q {
                1 => (-z, x),
                2 => (-x, -z),
                _ => (z, -x),
            }
        };
        let triangles = self.collision_triangles().ok();
        for mesh in 0..self.meshes.len() {
            if !MODEL_PARTS.contains(&self.meshes[mesh].0) {
                continue;
            }
            let all: Vec<usize> = (0..self.meshes[mesh].1.positions.len()).collect();
            self.transform(mesh, &all, [0.0, 0.0], yaw, [0.0; 3])?;
            // The quarter turns are exact: the numbers that the sine and the cosine left are rounded away.
            let base = self.ranges[self.meshes[mesh].0].0;
            for v in 0..self.meshes[mesh].1.positions.len() {
                // The numbers of a vertex of a bone are not the ones of the model: they stay.
                if self.meshes[mesh].1.space(v).is_some() {
                    continue;
                }
                let at = base + self.meshes[mesh].1.position_offsets[v];
                for axis in [0usize, 2] {
                    let value = self.meshes[mesh].1.positions[v][axis];
                    let rounded = (value * 1000.0).round() / 1000.0;
                    self.pack[at + 4 * axis..at + 4 * axis + 4].copy_from_slice(&rounded.to_le_bytes());
                    self.meshes[mesh].1.positions[v][axis] = rounded;
                }
            }
        }
        // The grid of tiles.
        let grid = self.attributes()?;
        if grid.width != grid.height {
            return Err("the grid of tiles is not square".into());
        }
        let size = grid.width;
        let mut cells = grid.cells.clone();
        for row in 0..size {
            for column in 0..size {
                let (c, r) = match q {
                    1 => (size - 1 - row, column),
                    2 => (size - 1 - column, size - 1 - row),
                    _ => (row, size - 1 - column),
                };
                cells[r * size + c] = grid.cells[row * size + column];
            }
        }
        self.set_attributes(&Attributes { width: size, height: size, cells })?;
        // The door models: their place is in units of the world.
        let mut props = self.props();
        let (origin_x, origin_z) = (cell.0 as f32 * 720.0 + 360.0, cell.1 as f32 * 720.0 + 360.0);
        for d in props.iter_mut() {
            let (x, z) = turn(d.x - origin_x, d.z - origin_z);
            d.x = origin_x + x;
            d.z = origin_z + z;
            d.turn[1] -= yaw;
        }
        self.set_props(&props)?;
        // The collision model.
        if let Some(triangles) = triangles {
            let turned: Vec<[[f32; 3]; 3]> = triangles
                .iter()
                .map(|t| {
                    let mut out = *t;
                    for p in out.iter_mut() {
                        let (x, z) = turn(p[0], p[2]);
                        p[0] = x;
                        p[2] = z;
                    }
                    out
                })
                .collect();
            self.set_collision(&turned)?;
        }
        Ok(())
    }

    /// Makes the collision of the block again from triangles (in units of the block): the
    /// game walks on this model, not on the pictures. The triangles are put in a grid of boxes
    /// (three levels, two by two boxes each, like the game) so that the game finds them fast.
    pub fn set_collision(&mut self, triangles: &[[[f32; 3]; 3]]) -> Result<(), String> {
        const DIV: usize = 2;
        const LEVELS: usize = 3;
        let part = 2;
        let Some(&(start, end)) = self.ranges.get(part) else { return Ok(()) };
        let old = self.pack[start..end].to_vec();
        if old.len() < 16 || &old[0..4] != b"coll" {
            return Err("the block has no collision model to change".into());
        }
        let old_size = u32::from_le_bytes([old[4], old[5], old[6], old[7]]) as usize;
        let tail = old.get(16 + old_size..).unwrap_or(&[]).to_vec();
        // The block is cut like the game cuts it: two by two boxes, each cut again two by two. A box is a little
        // larger than its cell, and a cell of the second level is cut from the larger box of the first level.
        let side = DIV * DIV;
        let ranges = |index: usize| -> (f32, f32) {
            let (first, second) = (index / DIV, index % DIV);
            let size = 720.0f32;
            let pad1 = 0.005 * size;
            let low1 = -360.0 + first as f32 * size / 2.0 - pad1;
            let high1 = -360.0 + (first + 1) as f32 * size / 2.0 + pad1;
            let width = high1 - low1;
            let pad2 = 0.005 * size / 2.0;
            (low1 + second as f32 * width / 2.0 - pad2, low1 + (second + 1) as f32 * width / 2.0 + pad2)
        };
        let parent_range = |first: usize| -> (f32, f32) {
            let size = 720.0f32;
            let pad1 = 0.005 * size;
            (-360.0 + first as f32 * size / 2.0 - pad1, -360.0 + (first + 1) as f32 * size / 2.0 + pad1)
        };
        let mut leaves: Vec<Vec<usize>> = vec![Vec::new(); side * side];
        for (k, t) in triangles.iter().enumerate() {
            let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            for p in t {
                for a in 0..3 {
                    lo[a] = lo[a].min(p[a]);
                    hi[a] = hi[a].max(p[a]);
                }
            }
            for cx in 0..side {
                let (x0, x1) = ranges(cx);
                if hi[0] < x0 || lo[0] > x1 {
                    continue;
                }
                for cz in 0..side {
                    let (z0, z1) = ranges(cz);
                    if hi[2] < z0 || lo[2] > z1 {
                        continue;
                    }
                    leaves[cx * side + cz].push(k);
                }
            }
        }
        // The number of a leaf in the arrays: the number of its box of the first level, then its place in it.
        let leaf_number = |cx: usize, cz: usize| {
            let (px, pz, lx, lz) = (cx / DIV, cz / DIV, cx % DIV, cz % DIV);
            (px * DIV + pz) * (DIV * DIV) + (lx * DIV + lz)
        };
        let leaf_count = side * side;
        let boxes_first = DIV * DIV;
        let empty = ([1.0e30f32; 3], [-1.0e30f32; 3]);
        let (mut global_low, mut global_high) = (f32::MAX, f32::MIN);
        for t in triangles {
            for p in t {
                global_low = global_low.min(p[1]);
                global_high = global_high.max(p[1]);
            }
        }
        if global_low > global_high {
            (global_low, global_high) = (0.0, 0.0);
        }
        let mut leaf_boxes = vec![empty; leaf_count];
        let mut spans: Vec<(i32, i32)> = vec![(0, 0); leaf_count];
        let mut positions: Vec<[f32; 3]> = Vec::new();
        let mut by_number: Vec<(usize, usize, usize)> = Vec::new();
        for cx in 0..side {
            for cz in 0..side {
                by_number.push((leaf_number(cx, cz), cx, cz));
            }
        }
        by_number.sort_unstable();
        for &(number, cx, cz) in &by_number {
            let list = &leaves[cx * side + cz];
            let first = positions.len();
            for &k in list {
                for p in &triangles[k] {
                    positions.push(*p);
                }
            }
            // The height of every box is the height of the whole block, like in the game.
            let pad = 0.01 * (global_high - global_low);
            let (low_y, high_y) = (global_low - pad, global_high + pad);
            spans[number] = (first as i32, (positions.len() - first) as i32);
            let (x0, x1) = ranges(cx);
            let (z0, z1) = ranges(cz);
            leaf_boxes[number] = ([x0, low_y, z0], [x1, high_y, z1]);
        }
        let mut first_boxes = vec![empty; boxes_first];
        for first in 0..boxes_first {
            let (x0, x1) = parent_range(first / DIV);
            let (z0, z1) = parent_range(first % DIV);
            let (low_y, high_y) = (global_low, global_high);
            first_boxes[first] = ([x0, low_y, z0], [x1, high_y, z1]);
        }
        let mut payload: Vec<u8> = Vec::new();
        for v in [LEVELS as u32, DIV as u32, 1, DIV as u32] {
            payload.extend_from_slice(&v.to_le_bytes());
        }
        let put_box = |payload: &mut Vec<u8>, b: &([f32; 3], [f32; 3])| {
            for a in 0..3 {
                payload.extend_from_slice(&b.0[a].to_le_bytes());
            }
            payload.extend_from_slice(&0f32.to_le_bytes());
            for a in 0..3 {
                payload.extend_from_slice(&b.1[a].to_le_bytes());
            }
            payload.extend_from_slice(&0f32.to_le_bytes());
        };
        for b in &first_boxes {
            put_box(&mut payload, b);
        }
        for b in &leaf_boxes {
            put_box(&mut payload, b);
        }
        for &(first, count) in &spans {
            payload.extend_from_slice(&first.to_le_bytes());
            payload.extend_from_slice(&count.to_le_bytes());
        }
        for p in &positions {
            for a in 0..3 {
                payload.extend_from_slice(&p[a].to_le_bytes());
            }
            payload.extend_from_slice(&0f32.to_le_bytes());
        }
        let mut part_bytes = b"coll".to_vec();
        part_bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        part_bytes.extend_from_slice(&old[8..16]);
        part_bytes.extend_from_slice(&payload);
        part_bytes.extend_from_slice(&tail);
        part_bytes.resize(part_bytes.len().div_ceil(gen6_core::bundle::ALIGNMENT) * gen6_core::bundle::ALIGNMENT, 0);
        let made = gen6_core::bundle::replace_part(&self.pack, part, &part_bytes)?;
        *self = Self::from_pack(self.id, self.compressed, made)?;
        Ok(())
    }

    /// Gives the same height to vertices of a mesh (the ground is made flat).
    pub fn set_height(&mut self, mesh: usize, vertices: &[usize], height: f32) -> Result<(), String> {
        let (part, mesh) = self.meshes.get_mut(mesh).ok_or("no such mesh")?;
        let base = self.ranges[*part].0;
        for &v in vertices {
            let at = base + *mesh.position_offsets.get(v).ok_or("no such vertex")?;
            mesh.positions[v][1] = height;
            let stored = mesh.stored(v, mesh.positions[v]);
            // With a space of its own, the height changes the three numbers.
            let axes = if mesh.space(v).is_some() { 0..3 } else { 1..2 };
            for axis in axes {
                self.pack[at + 4 * axis..at + 4 * axis + 4].copy_from_slice(&stored[axis].to_le_bytes());
            }
        }
        Ok(())
    }

    /// Makes the grass of the ground one plain light grass: the shade painted on it goes away, and the patches of pale
    /// grass take the picture of the grass around. Returns the number of vertices that changed.
    pub fn plain_ground(&mut self) -> Result<usize, String> {
        const GRASS: &str = "chip_kusa_a";
        const PALE: &str = "chip_kusa_b";
        const WHITE: [u8; 4] = [255; 4];
        let changed_part = |part: usize, mesh: &Mesh| (mesh.texture == GRASS && !mesh.indices.is_empty()).then(|| part);
        if !self.meshes.iter().any(|(part, m)| changed_part(*part, m).is_some()) {
            return Err("this block does not have the grass of the game".into());
        }
        let mut changed = 0;
        for index in 0..self.meshes.len() {
            let part = self.meshes[index].0;
            let base = self.ranges[part].0;
            if self.meshes[index].1.texture == PALE {
                // The patch becomes grass: its material takes the picture of the grass, placed as on the grass around.
                // The mesh keeps its vertices, so the other meshes keep their places.
                let found = self.meshes.iter().find(|(p, m)| *p == part && changed_part(*p, m).is_some());
                if let Some((_, grass)) = found {
                    let (number, look) = (grass.material_index, grass.look.clone());
                    let (u, v) = (line(&grass.positions, &grass.uvs, 0, 0), line(&grass.positions, &grass.uvs, 2, 1));
                    let mesh = &mut self.meshes[index].1;
                    let range = base..self.ranges[part].1;
                    bch_edit::use_texture(&mut self.pack[range], mesh.material_index, number)?;
                    for k in 0..mesh.uvs.len().min(mesh.uv_offsets.len()) {
                        let uv = [u.0 * mesh.positions[k][0] + u.1, v.0 * mesh.positions[k][2] + v.1];
                        let at = base + mesh.uv_offsets[k];
                        let place = self.pack.get_mut(at..at + 8).ok_or("bad texture position")?;
                        place[..4].copy_from_slice(&uv[0].to_le_bytes());
                        place[4..].copy_from_slice(&uv[1].to_le_bytes());
                        mesh.uvs[k] = uv;
                    }
                    (mesh.texture, mesh.look) = (GRASS.to_string(), look);
                }
            }
            let mesh = &mut self.meshes[index].1;
            // The strip that joins the grass to the one of the next block mixes two pictures.
            let joins = mesh.texture != GRASS && mesh.more_pictures.iter().any(|p| p.0 == GRASS);
            for k in 0..mesh.colors.len().min(mesh.color_offsets.len()) {
                let old = mesh.colors[k];
                let new = if mesh.texture == GRASS {
                    WHITE
                } else if joins {
                    [255, 255, 255, old[3]]
                } else {
                    old
                };
                if new != old {
                    let at = base + mesh.color_offsets[k];
                    self.pack.get_mut(at..at + 4).ok_or("bad vertex color")?.copy_from_slice(&new);
                    mesh.colors[k] = new;
                    changed += 1;
                }
            }
        }
        Ok(changed)
    }

    /// Turns a group of vertices of a mesh around a vertical axis, then moves
    /// it. The positions and the normals change in the file.
    pub fn transform(
        &mut self,
        mesh: usize,
        vertices: &[usize],
        centre: [f32; 2],
        pose: impl Into<Pose>,
        delta: [f32; 3],
    ) -> Result<(), String> {
        let pose = pose.into();
        let (part, mesh) = self.meshes.get_mut(mesh).ok_or("no such mesh")?;
        let base = self.ranges[*part].0;
        for &v in vertices {
            let position = base + *mesh.position_offsets.get(v).ok_or("no such vertex")?;
            let normal = mesh.normal_offsets.get(v).map(|n| base + n);
            // The numbers of a vertex are close to each other in the file.
            let from = position.min(normal.unwrap_or(position));
            let to = position.max(normal.unwrap_or(position)) + 12;
            let mut bytes = self.pack[from..to].to_vec();
            let space = mesh.space(v).copied();
            transform_vertex_in(&mut bytes, position - from, normal.map(|n| n - from), space.as_ref(), space.as_ref(), centre, pose, delta);
            self.pack[from..to].copy_from_slice(&bytes);
            let at = position;
            let stored = [
                f32::from_le_bytes(self.pack[at..at + 4].try_into().map_err(|_| "bad offset")?),
                f32::from_le_bytes(self.pack[at + 4..at + 8].try_into().map_err(|_| "bad offset")?),
                f32::from_le_bytes(self.pack[at + 8..at + 12].try_into().map_err(|_| "bad offset")?),
            ];
            mesh.positions[v] = mesh.placed(v, stored);
        }
        Ok(())
    }

    /// Moves a group of vertices of a mesh.
    pub fn translate(&mut self, mesh: usize, vertices: &[usize], delta: [f32; 3]) -> Result<(), String> {
        self.transform(mesh, vertices, [0.0, 0.0], 0.0, delta)
    }

    /// Removes the triangles of a group of vertices from a mesh.
    ///
    /// The list of indices keeps its place and its size: the kept triangles
    /// move to the start of the list and the number of indices gets smaller.
    /// The vertices stay in the file, but nothing draws them. Returns the
    /// number of triangles that were removed.
    pub fn delete_group(&mut self, mesh: usize, vertices: &[usize]) -> Result<usize, String> {
        let (part, mesh) = self.meshes.get_mut(mesh).ok_or("no such mesh")?;
        let base = self.ranges[*part].0;
        let doomed: HashSet<usize> = vertices.iter().copied().collect();
        let kept: Vec<u32> = mesh
            .indices
            .chunks_exact(3)
            .filter(|t| !t.iter().any(|&i| doomed.contains(&(i as usize))))
            .flatten()
            .copied()
            .collect();
        let removed = (mesh.indices.len() - kept.len()) / 3;
        let width = mesh.places.index_width;
        let start = base + mesh.places.indices_at;
        for k in 0..mesh.indices.len() {
            let value = kept.get(k).copied().unwrap_or(0);
            let at = start + k * width;
            if width == 2 {
                self.pack[at..at + 2].copy_from_slice(&(value as u16).to_le_bytes());
            } else {
                self.pack[at] = value as u8;
            }
        }
        let count_at = base + mesh.places.index_count_at;
        self.pack[count_at..count_at + 4].copy_from_slice(&(kept.len() as u32).to_le_bytes());
        mesh.indices = kept;
        Ok(removed)
    }

    /// Removes the triangles of a mesh whose centre is in the tile (column,
    /// row), seen from above. The vertices stay. Returns how many triangles
    /// were removed.
    pub fn delete_triangles_in_tile(&mut self, index: usize, column: usize, row: usize) -> Result<usize, String> {
        let (_, mesh) = self.meshes.get(index).ok_or("no such mesh")?;
        let (x0, z0) = (-360.0 + 18.0 * column as f32, -360.0 + 18.0 * row as f32);
        let in_tile = |t: &[u32]| {
            let (mut x, mut z) = (0.0, 0.0);
            for &i in t {
                let p = mesh.positions.get(i as usize).copied().unwrap_or([0.0; 3]);
                x += p[0] / 3.0;
                z += p[2] / 3.0;
            }
            x >= x0 && x < x0 + 18.0 && z >= z0 && z < z0 + 18.0
        };
        let kept: Vec<u32> = mesh.indices.chunks_exact(3).filter(|t| !in_tile(t)).flatten().copied().collect();
        let removed = (mesh.indices.len() - kept.len()) / 3;
        if removed > 0 {
            self.keep_triangles(index, kept)?;
        }
        Ok(removed)
    }

    /// Leaves a mesh the triangles `kept`, which are not more than the ones that it has.
    fn keep_triangles(&mut self, index: usize, kept: Vec<u32>) -> Result<(), String> {
        let (part, mesh) = self.meshes.get_mut(index).ok_or("no such mesh")?;
        let base = self.ranges[*part].0;
        let width = mesh.places.index_width;
        let start = base + mesh.places.indices_at;
        for k in 0..mesh.indices.len() {
            let value = kept.get(k).copied().unwrap_or(0);
            let at = start + k * width;
            if width == 2 {
                self.pack[at..at + 2].copy_from_slice(&(value as u16).to_le_bytes());
            } else {
                self.pack[at] = value as u8;
            }
        }
        let count_at = base + mesh.places.index_count_at;
        self.pack[count_at..count_at + 4].copy_from_slice(&(kept.len() as u32).to_le_bytes());
        mesh.indices = kept;
        Ok(())
    }

    /// Cuts what goes out of the square of the block (from -limit to +limit): small objects (trees,
    /// buildings) whose centre is outside are removed; for the ground, the triangles that are
    /// completely outside are removed and the vertices that are outside go to the border. The
    /// collision model is cut the same way. Returns how many triangles went away.
    pub fn cut_outside(&mut self, limit: f32) -> Result<usize, String> {
        let outside = |p: &[f32; 3]| p[0].abs() > limit + 0.01 || p[2].abs() > limit + 0.01;
        let side = move |p: &[f32; 3]| -> u8 { (p[0] > limit) as u8 | ((p[0] < -limit) as u8) << 1 | ((p[2] > limit) as u8) << 2 | ((p[2] < -limit) as u8) << 3 };
        let mut removed_total = 0usize;
        for index in 0..self.meshes.len() {
            let part = self.meshes[index].0;
            if !MODEL_PARTS.contains(&part) {
                continue;
            }
            let groups = mesh_groups(&self.meshes[index].1);
            let mesh = &self.meshes[index].1;
            // For each vertex: None for the ground (a big group), or the decision for a small object.
            let mut small: Vec<Option<bool>> = vec![None; mesh.positions.len()];
            for g in &groups {
                let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
                for &v in g {
                    let p = mesh.positions[v];
                    lo[0] = lo[0].min(p[0]);
                    hi[0] = hi[0].max(p[0]);
                    lo[1] = lo[1].min(p[2]);
                    hi[1] = hi[1].max(p[2]);
                }
                if (hi[0] - lo[0]).max(hi[1] - lo[1]) < 100.0 {
                    let centre = [(lo[0] + hi[0]) / 2.0, 0.0, (lo[1] + hi[1]) / 2.0];
                    for &v in g {
                        small[v] = Some(outside(&centre));
                    }
                }
            }
            let mut kept: Vec<u32> = Vec::new();
            for t in mesh.indices.chunks_exact(3) {
                let drop = match small.get(t[0] as usize).copied().flatten() {
                    Some(gone) => gone,
                    None => {
                        let sides: Vec<u8> = t.iter().map(|&i| mesh.positions.get(i as usize).map_or(0, side)).collect();
                        sides[0] & sides[1] & sides[2] != 0
                    }
                };
                if !drop {
                    kept.extend_from_slice(t);
                }
            }
            let removed = (mesh.indices.len() - kept.len()) / 3;
            if removed > 0 {
                let (part, mesh) = &mut self.meshes[index];
                let base = self.ranges[*part].0;
                let width = mesh.places.index_width;
                let start = base + mesh.places.indices_at;
                for k in 0..mesh.indices.len() {
                    let value = kept.get(k).copied().unwrap_or(0);
                    let at = start + k * width;
                    if width == 2 {
                        self.pack[at..at + 2].copy_from_slice(&(value as u16).to_le_bytes());
                    } else {
                        self.pack[at] = value as u8;
                    }
                }
                let count_at = base + mesh.places.index_count_at;
                self.pack[count_at..count_at + 4].copy_from_slice(&(kept.len() as u32).to_le_bytes());
                mesh.indices = kept;
                removed_total += removed;
            }
            // The vertices of the ground that are still outside go to the border.
            let (part, mesh) = &mut self.meshes[index];
            let base = self.ranges[*part].0;
            let used: HashSet<usize> = mesh.indices.iter().map(|&i| i as usize).collect();
            for v in 0..mesh.positions.len() {
                if small.get(v).copied().flatten().is_some() || !used.contains(&v) {
                    continue;
                }
                let p = mesh.positions[v];
                if !outside(&p) {
                    continue;
                }
                let moved = [p[0].clamp(-limit, limit), p[1], p[2].clamp(-limit, limit)];
                let at = base + mesh.position_offsets[v];
                let stored = mesh.stored(v, moved);
                for axis in 0..3 {
                    if axis != 1 || mesh.space(v).is_some() {
                        self.pack[at + 4 * axis..at + 4 * axis + 4].copy_from_slice(&stored[axis].to_le_bytes());
                    }
                }
                mesh.positions[v] = moved;
            }
        }
        if let Ok(triangles) = self.collision_triangles() {
            let mut cut: Vec<[[f32; 3]; 3]> = Vec::new();
            for t in &triangles {
                if side(&t[0]) & side(&t[1]) & side(&t[2]) != 0 {
                    continue;
                }
                let mut out = *t;
                for p in out.iter_mut() {
                    p[0] = p[0].clamp(-limit, limit);
                    p[2] = p[2].clamp(-limit, limit);
                }
                cut.push(out);
            }
            if cut.len() != triangles.len() || cut.iter().zip(&triangles).any(|(a, b)| a != b) {
                self.set_collision(&cut)?;
            }
        }
        Ok(removed_total)
    }

    /// Gives each piece whose material the block has, but with vertices made another way, the shape of that mesh.
    pub(crate) fn fit(&self, object: &mut Portable) {
        for part in &mut object.parts {
            if self.host_of(part).is_ok() {
                continue;
            }
            if let Some(fitted) = self.meshes.iter().filter(|(_, m)| m.material == part.material).find_map(|(_, m)| reshape(part, &m.places.layout)) {
                *part = fitted;
            }
        }
    }

    /// The mesh of this block that can take a piece of a foreign object.
    pub(crate) fn host_of(&self, part: &PortablePart) -> Result<usize, String> {
        self.meshes
            .iter()
            .position(|(_, m)| m.material == part.material && m.places.layout == part.layout)
            .ok_or_else(|| {
                let same_material = self.meshes.iter().any(|(_, m)| m.material == part.material);
                if same_material {
                    format!("this block has the mesh {} but its vertices are made another way", part.material)
                } else {
                    format!("this block has no mesh {}", part.material)
                }
            })
    }

    /// Adds a new mesh to the block. The new mesh is a copy of the mesh
    /// `like` (same material, same group of drawing) that holds copies of
    /// some vertices of meshes that are made like it, moved by `delta`.
    /// Returns the number of the new mesh. The meshes after it have a number
    /// that is one more.
    pub fn add_mesh_from_groups(
        &mut self,
        like: usize,
        source: &[(usize, Vec<usize>)],
        delta: [f32; 3],
    ) -> Result<usize, String> {
        self.add_mesh_from_groups_turned(like, source, [0.0, 0.0], 0.0, delta)
    }

    /// Like `add_mesh_from_groups`, and the vertices turn by `yaw` around the point `centre` first.
    pub fn add_mesh_from_groups_turned(
        &mut self,
        like: usize,
        source: &[(usize, Vec<usize>)],
        centre: [f32; 2],
        pose: impl Into<Pose>,
        delta: [f32; 3],
    ) -> Result<usize, String> {
        let pose = pose.into();
        let (part, like_mesh) = self.meshes.get(like).ok_or("no such mesh")?;
        let part = *part;
        let layout = like_mesh.places.layout.clone();
        let (stride, width) = (like_mesh.places.stride, like_mesh.places.index_width);
        let base = self.ranges[part].0;

        let mut vertices: Vec<u8> = Vec::new();
        let mut indices: Vec<u32> = Vec::new();
        let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
        for (index, group) in source {
            let (p, mesh) = self.meshes.get(*index).ok_or("no such mesh")?;
            if *p != part || mesh.places.layout != layout {
                return Err(format!("the mesh {} is not made like the mesh that is copied", mesh.material));
            }
            let chosen: BTreeSet<usize> = group.iter().copied().collect();
            let first_new = vertices.len() / stride;
            let local: HashMap<usize, u32> =
                chosen.iter().enumerate().map(|(k, &v)| (v, (first_new + k) as u32)).collect();
            for &v in &chosen {
                let from = mesh.places.vertices_at + v * stride;
                let mut bytes = self.pack[base + from..base + from + stride].to_vec();
                let inside = mesh.position_offsets[v] - from;
                let normal = mesh.normal_offsets.get(v).map(|n| n - from);
                let to = self.meshes[like].1.space(0).copied();
                transform_vertex_in(&mut bytes, inside, normal, mesh.space(v), to.as_ref(), centre, pose, delta);
                for a in 0..3 {
                    let at = inside + 4 * a;
                    let value = f32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
                    low[a] = low[a].min(value);
                    high[a] = high[a].max(value);
                }
                vertices.extend_from_slice(&bytes);
            }
            for t in mesh.indices.chunks_exact(3) {
                if t.iter().all(|&i| local.contains_key(&(i as usize))) {
                    indices.extend(t.iter().map(|&i| local[&(i as usize)]));
                }
            }
        }
        if indices.is_empty() {
            return Err("nothing to copy".into());
        }
        if vertices.len() / stride > if width == 2 { 65536 } else { 256 } {
            return Err("too many vertices for the indices of this mesh".into());
        }
        let geometry = NewGeometry {
            vertices,
            indices,
            width,
            centre: [(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0, (low[2] + high[2]) / 2.0],
        };
        // The number of the mesh in the table of its part.
        let in_part = self.meshes[..like].iter().filter(|(p, _)| *p == part).count();
        let before = self.meshes[..like].iter().filter(|(p, _)| *p < part).count();
        let (bytes, inserted) = bch_edit::add_object(&self.pack[self.ranges[part].0..self.ranges[part].1], in_part, &geometry)?;
        let mut padded = bytes;
        padded.resize(padded.len().div_ceil(gen6_core::bundle::ALIGNMENT) * gen6_core::bundle::ALIGNMENT, 0);
        let pack = gen6_core::bundle::replace_part(&self.pack, part, &padded)?;
        *self = Self::from_pack(self.id, self.compressed, pack)?;
        Ok(before + inserted)
    }

    /// Puts the pieces of an object that come from another block in this block
    /// as new meshes. A piece whose mesh the block does not have gets its
    /// material too. The pieces turn by `yaw` around the point `centre`, then
    /// move by `delta`. Returns how many meshes were added.
    pub fn add_foreign_meshes(&mut self, object: &Portable, centre: [f32; 2], pose: impl Into<Pose>, delta: [f32; 3]) -> Result<usize, String> {
        self.add_foreign_meshes_many(object, &[(centre, pose.into(), delta)])
    }

    /// Like `add_foreign_meshes`, for many copies of the same object: all the copies go in the
    /// same new mesh (or in as few new meshes as the indices allow). Returns how many meshes were added.
    pub fn add_foreign_meshes_many(&mut self, object: &Portable, places: &[([f32; 2], Pose, [f32; 3])]) -> Result<usize, String> {
        let mut added = 0;
        for piece in &object.parts {
            // The tall grass is in its own model of the block.
            let grass = crate::editor::is_grass_material(&piece.material);
            let home = if grass { crate::editor::GRASS_PART } else { 1 };
            // No mesh of the block is made like the piece: the piece takes the shape of the mesh of its material.
            let reshaped = (!self.meshes.iter().any(|(p, m)| *p == home && m.places.layout == piece.layout))
                .then(|| self.meshes.iter().filter(|(p, m)| *p == home && m.material == piece.material).find_map(|(_, m)| reshape(piece, &m.places.layout)))
                .flatten();
            let piece = reshaped.as_ref().unwrap_or(piece);
            let blob = piece.blob.as_ref().ok_or_else(|| format!("the material {} was not copied with the object", piece.material))?;
            let count = piece.vertices.len() / piece.stride.max(1);
            // A mesh of this block that is made like the piece gives the shape of the new mesh. A mesh with
            // big indices (two bytes) is better: it holds many copies. The mesh that has the same material
            // is the model when there are only a few copies.
            let big = |m: &Mesh| m.places.index_width == 2;
            let same_layout = |m: &Mesh| m.places.layout == piece.layout;
            // The grass stays with the material of its band, whatever the indices of the mesh: they can grow.
            let band = grass.then(|| self.meshes.iter().position(|(p, m)| *p == home && m.material == piece.material && same_layout(m))).flatten();
            let template = band
                .or_else(|| if places.len() > 1 { self.meshes.iter().position(|(p, m)| *p == home && same_layout(m) && big(m) && m.material == piece.material) } else { None })
                .or_else(|| if places.len() > 1 { self.meshes.iter().position(|(p, m)| *p == home && same_layout(m) && big(m)) } else { None })
                .or_else(|| self.meshes.iter().position(|(p, m)| *p == home && m.material == piece.material && same_layout(m) && (big(m) || count <= 256)))
                .or_else(|| self.meshes.iter().position(|(p, m)| *p == home && same_layout(m) && (big(m) || count <= 256)))
                .or_else(|| self.meshes.iter().position(|(p, m)| *p == home && same_layout(m)))
                .ok_or_else(|| format!("this block has no mesh with the vertices of {}", piece.material))?;
            let (part, like) = &self.meshes[template];
            let part = *part;
            let like_width = like.places.index_width;
            // The grass of many tiles goes in one mesh: it takes big indices when the small ones are not enough.
            let width = if grass && count * places.len() > 256 { 2 } else { like_width };
            let limit = if width == 2 { 65536 } else { 256 };
            if count > limit {
                return Err(format!("{} has too many vertices for the indices of the mesh that serves as a model", piece.material));
            }
            let per_mesh = (limit / count.max(1)).max(1);
            for chunk in places.chunks(per_mesh) {
                let mut vertices = Vec::with_capacity(piece.vertices.len() * chunk.len());
                let mut indices: Vec<u32> = Vec::with_capacity(piece.indices.len() * chunk.len());
                let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
                for (copy, &(centre, pose, delta)) in chunk.iter().enumerate() {
                    for vertex in piece.vertices.chunks_exact(piece.stride) {
                        let mut bytes = vertex.to_vec();
                        let to = self.meshes[template].1.space(0).copied();
                        transform_vertex_in(&mut bytes, piece.position_inside, piece.normal_inside, None, to.as_ref(), centre, pose, delta);
                        for a in 0..3 {
                            let at = piece.position_inside + 4 * a;
                            let v = f32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
                            low[a] = low[a].min(v);
                            high[a] = high[a].max(v);
                        }
                        vertices.extend_from_slice(&bytes);
                    }
                    indices.extend(piece.indices.iter().map(|&i| i + (copy * count) as u32));
                }
                let geometry = NewGeometry {
                    vertices,
                    indices,
                    width,
                    centre: [(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0, (low[2] + high[2]) / 2.0],
                };
                let template_now = self
                    .meshes
                    .iter()
                    .position(|(p, m)| *p == part && m.material == self.meshes[template].1.material && m.places.layout == piece.layout && m.places.index_width == like_width)
                    .unwrap_or(template);
                let in_part = self.meshes[..template_now].iter().filter(|(p, _)| *p == part).count();
                // A material that the block already has is not copied again.
                let has_material = self.meshes.iter().any(|(_, m)| m.material == piece.material);
                let (bytes, _) = bch_edit::add_object_with(
                    &self.pack[self.ranges[part].0..self.ranges[part].1],
                    in_part,
                    Some(piece.group),
                    &geometry,
                    if has_material { None } else { Some(blob) },
                )?;
                let mut padded = bytes;
                padded.resize(padded.len().div_ceil(gen6_core::bundle::ALIGNMENT) * gen6_core::bundle::ALIGNMENT, 0);
                let pack = gen6_core::bundle::replace_part(&self.pack, part, &padded)?;
                *self = Self::from_pack(self.id, self.compressed, pack)?;
                added += 1;
            }
        }
        Ok(added)
    }

    /// Says whether the block can take an object from another block.
    pub fn can_host(&self, object: &Portable) -> Result<(), String> {
        for part in &object.parts {
            self.host_of(part)?;
        }
        Ok(())
    }

    /// Takes an object out of the block: the data of the vertices of the
    /// groups, to put them in a block later.
    pub fn portable(
        &self,
        origin: (usize, usize),
        groups: &[(usize, Vec<usize>)],
        low: [f32; 3],
        high: [f32; 3],
    ) -> Result<Portable, String> {
        let mut parts = Vec::new();
        for (index, vertices) in groups {
            let (part, mesh) = self.meshes.get(*index).ok_or("no such mesh")?;
            let base = self.ranges[*part].0;
            let places = &mesh.places;
            let chosen: BTreeSet<usize> = vertices.iter().copied().collect();
            let local: HashMap<usize, u32> = chosen.iter().enumerate().map(|(k, &v)| (v, k as u32)).collect();
            let first = *chosen.iter().next().ok_or("an object without vertices")?;
            let start_of = |v: usize| places.vertices_at + v * places.stride;
            let mut bytes = Vec::with_capacity(chosen.len() * places.stride);
            for &v in &chosen {
                let from = base + start_of(v);
                let mut vertex = self.pack[from..from + places.stride].to_vec();
                // A piece keeps its vertices in the space of the model.
                if let Some(space) = mesh.space(v) {
                    let position = mesh.position_offsets[v] - start_of(v);
                    move_to_space(&mut vertex, position, mesh.normal_offsets.get(v).map(|n| n - start_of(v)), space);
                }
                bytes.extend_from_slice(&vertex);
            }
            let mut indices = Vec::new();
            for t in mesh.indices.chunks_exact(3) {
                if t.iter().all(|&i| local.contains_key(&(i as usize))) {
                    indices.extend(t.iter().map(|&i| local[&(i as usize)]));
                }
            }
            parts.push(PortablePart {
                material: mesh.material.clone(),
                layout: places.layout.clone(),
                stride: places.stride,
                position_inside: mesh.position_offsets[first] - start_of(first),
                normal_inside: mesh.normal_offsets.get(first).map(|n| n - start_of(first)),
                vertices: bytes,
                indices,
                group: mesh.group,
                blob: bch_edit::read_material(&self.pack[base..self.ranges[*part].1], mesh.material_index).ok(),
            });
        }
        Ok(Portable { origin, low, high, parts })
    }

    /// Copies groups of vertices to other places.
    ///
    /// The new vertices and indices go at the end of the raw data of the
    /// model, because the buffers of the other meshes follow each other and
    /// leave no room. A mesh then points to a new buffer that holds the old
    /// vertices and the new ones. The old buffer stays in the file, unused.
    /// The sections after the raw data and the parts after the model move, and
    /// the file is read again so that the offsets of the meshes are right.
    ///
    /// Returns, for each request, the vertices that were added.
    pub fn copy_groups(&mut self, requests: &[CopyRequest]) -> Result<Vec<Vec<AddedVertices>>, String> {
        // For each part and mesh: the pieces that go there.
        type PerMesh = BTreeMap<usize, Vec<(usize, Piece)>>;
        let mut by_part: BTreeMap<usize, PerMesh> = BTreeMap::new();
        for (r, request) in requests.iter().enumerate() {
            let mut merged: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
            for (mesh, vertices) in &request.source {
                merged.entry(*mesh).or_default().extend(vertices.iter().copied());
            }
            for (mesh, vertices) in merged {
                let part = self.meshes.get(mesh).ok_or("no such mesh")?.0;
                by_part.entry(part).or_default().entry(mesh).or_default().push((r, Piece::Own(vertices.into_iter().collect())));
            }
            if let Some(object) = &request.foreign {
                for (k, piece) in object.parts.iter().enumerate() {
                    let mesh = self.host_of(piece)?;
                    let part = self.meshes[mesh].0;
                    by_part.entry(part).or_default().entry(mesh).or_default().push((r, Piece::Foreign(k)));
                }
            }
        }
        let mut added: Vec<Vec<AddedVertices>> = vec![Vec::new(); requests.len()];
        for (part, per_mesh) in by_part {
            for (r, range) in self.copy_in_part(part, &per_mesh, requests)? {
                added[r].push(range);
            }
        }
        Ok(added)
    }

    fn copy_in_part(
        &mut self,
        part: usize,
        per_mesh: &BTreeMap<usize, Vec<(usize, Piece)>>,
        requests: &[CopyRequest],
    ) -> Result<Vec<(usize, AddedVertices)>, String> {
        let (start, end) = self.ranges[part];
        let old = self.pack[start..end].to_vec();
        // The files of X and Y have no second block of raw data: the table of places follows the first one, and the
        // header is one word shorter.
        let form = gen6_core::model::Layout::of(&old);
        let older = form.raw_second.is_none();
        let (raw, reloc) = (get(&old, 20), get(&old, form.relocation));
        let (raw_ext, ext_len) = if older { (reloc, 0) } else { (get(&old, 24), get(&old, 48)) };
        let reloc_len = get(&old, form.relocation_length);
        if raw_ext != reloc || ext_len != 0 {
            return Err("this model has a layout that the tool cannot grow".into());
        }
        let mut data: Vec<u8> = Vec::new();
        let first = raw_ext - raw; // where the new data starts, from the raw data
        let mut patches: Vec<(usize, usize)> = Vec::new();
        let mut added: Vec<(usize, AddedVertices)> = Vec::new();
        for (&mesh_index, pieces) in per_mesh {
            let (_, mesh) = &self.meshes[mesh_index];
            let places = &mesh.places;
            // A mesh with no triangle left starts again from nothing: its vertices would stay in the file for good.
            let kept = if mesh.indices.is_empty() { 0 } else { mesh.positions.len() };
            let (stride, vertex_count) = (places.stride, kept);
            let total: usize = pieces
                .iter()
                .map(|(request, piece)| match piece {
                    Piece::Own(v) => v.len(),
                    Piece::Foreign(k) => {
                        requests[*request].foreign.as_ref().map_or(0, |o| o.parts[*k].vertices.len() / o.parts[*k].stride)
                    }
                })
                .sum();
            let limit = if places.index_width == 2 { 65536 } else { 256 };
            if vertex_count + total > limit {
                return Err(format!("mesh {} would have too many vertices for its indices", mesh.material));
            }
            // The vertices: the old ones, then the copies.
            while (first + data.len()) % 16 != 0 {
                data.push(0);
            }
            let vertices_at = first + data.len();
            data.extend_from_slice(&old[places.vertices_at..places.vertices_at + vertex_count * stride]);
            let mut indices: Vec<u32> = mesh.indices.clone();
            let mut next = vertex_count;
            for (request, piece) in pieces {
                let (centre, pose, delta) = (requests[*request].centre, requests[*request].pose, requests[*request].delta);
                match piece {
                    Piece::Own(chosen) => {
                        let new_id: HashMap<usize, u32> =
                            chosen.iter().enumerate().map(|(j, &v)| (v, (next + j) as u32)).collect();
                        for &v in chosen {
                            let from = places.vertices_at + v * stride;
                            let mut bytes = old[from..from + stride].to_vec();
                            let inside = mesh.position_offsets[v] - from;
                            let normal = mesh.normal_offsets.get(v).map(|n| n - from);
                            transform_vertex_in(&mut bytes, inside, normal, mesh.space(v), mesh.space(v), centre, pose, delta);
                            data.extend_from_slice(&bytes);
                        }
                        // The triangles of the copy.
                        for t in mesh.indices.chunks_exact(3) {
                            if t.iter().all(|&i| new_id.contains_key(&(i as usize))) {
                                indices.extend(t.iter().map(|&i| new_id[&(i as usize)]));
                            }
                        }
                        added.push((*request, (mesh_index, next, chosen.len())));
                        next += chosen.len();
                    }
                    Piece::Foreign(k) => {
                        let object = requests[*request].foreign.as_ref().ok_or("no foreign object")?;
                        let piece = &object.parts[*k];
                        let count = piece.vertices.len() / piece.stride;
                        for vertex in piece.vertices.chunks_exact(piece.stride) {
                            let mut bytes = vertex.to_vec();
                            transform_vertex_in(&mut bytes, piece.position_inside, piece.normal_inside, None, mesh.space(0), centre, pose, delta);
                            data.extend_from_slice(&bytes);
                        }
                        indices.extend(piece.indices.iter().map(|&i| next as u32 + i));
                        added.push((*request, (mesh_index, next, count)));
                        next += count;
                    }
                }
            }
            // The indices.
            while (first + data.len()) % 16 != 0 {
                data.push(0);
            }
            let indices_at = first + data.len();
            for &i in &indices {
                if places.index_width == 2 {
                    data.extend_from_slice(&(i as u16).to_le_bytes());
                } else {
                    data.push(i as u8);
                }
            }
            patches.push((places.vertex_start_at, vertices_at));
            patches.push((places.index_start_at, indices_at));
            patches.push((places.index_count_at, indices.len()));
        }

        let new_raw_len = first + data.len();
        let new_ext = align(raw + new_raw_len, 0x80);
        let mut bytes = old[..raw_ext].to_vec();
        bytes.extend_from_slice(&data);
        bytes.resize(new_ext, 0);
        bytes.extend_from_slice(&old[reloc..reloc + reloc_len]);
        bytes.resize(align(bytes.len(), gen6_core::bundle::ALIGNMENT), 0);
        for (at, value) in patches {
            put(&mut bytes, at, value);
        }
        put(&mut bytes, if older { 40 } else { 44 }, new_raw_len);
        put(&mut bytes, 24, new_ext);
        if !older {
            put(&mut bytes, 28, new_ext);
        }

        let pack = gen6_core::bundle::replace_part(&self.pack, part, &bytes)?;
        *self = Self::from_pack(self.id, self.compressed, pack)?;
        Ok(added)
    }

    /// The bytes to put in the folder `land` of the SD card.
    pub fn to_bytes(&self) -> Result<Vec<u8>, String> {
        let pack = self.compacted_pack()?;
        if self.compressed {
            Ok(gen6_core::lz::compress_lz11(&pack))
        } else {
            Ok(pack)
        }
    }

    /// The bytes of a part of the block.
    #[cfg(test)]
    pub(crate) fn part(&self, part: usize) -> Vec<u8> {
        let (start, end) = self.ranges[part];
        self.pack[start..end].to_vec()
    }

    /// What is wrong in the model of a part of the block (see `bch_edit::validate`).
    #[cfg(test)]
    pub(crate) fn problems(&self, part: usize) -> Vec<String> {
        let (start, end) = self.ranges[part];
        crate::bch_edit::validate(&self.pack[start..end])
    }

    /// The pack as it is written: without the data of its models that nothing draws from.
    pub fn compacted_pack(&self) -> Result<Vec<u8>, String> {
        let mut pack = self.pack.clone();
        // A mesh with no triangle still asks the game to draw, zero vertices, and the chip does not take that. It
        // gets one triangle of one vertex.
        for (part, mesh) in self.meshes.iter().filter(|(_, m)| m.indices.is_empty()) {
            let base = self.ranges[*part].0;
            let at = base + mesh.places.indices_at;
            pack[at..at + 3 * mesh.places.index_width].fill(0);
            let count_at = base + mesh.places.index_count_at;
            pack[count_at..count_at + 4].copy_from_slice(&3u32.to_le_bytes());
        }
        for index in MODEL_PARTS {
            if let Some(&(start, end)) = gen6_core::bundle::ranges(&pack)?.get(index) {
                if pack[start..end].starts_with(b"BCH\0") {
                    crate::bch_edit::order_by_group(&mut pack[start..end]);
                }
            }
            let smaller = {
                let (_, parts) = gen6_core::bundle::split(&pack)?;
                match parts.get(index).filter(|p| p.starts_with(b"BCH\0")) {
                    Some(part) => crate::bch_edit::compact(part)?,
                    None => None,
                }
            };
            if let Some(mut smaller) = smaller {
                smaller.resize(smaller.len().div_ceil(gen6_core::bundle::ALIGNMENT) * gen6_core::bundle::ALIGNMENT, 0);
                pack = gen6_core::bundle::replace_part(&pack, index, &smaller)?;
            }
        }
        Ok(pack)
    }

    /// Writes the block as `<out_dir>/land/<id>.bin` and adds it to the list
    /// `<out_dir>/land/index.bin`. The plugin uses a folder only when it has
    /// this list: the number of files, then the number and the size of each
    /// file, sorted by number.
    pub fn save(&self, out_dir: &str) -> Result<PathBuf, String> {
        let folder = crate::plugin_dir::maps(out_dir, "land");
        std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let path = folder.join(format!("{}.bin", self.id));
        let bytes = self.to_bytes()?;
        gen6_core::write_whole(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;

        write_index(&folder, self.id, bytes.len())?;
        Ok(path)
    }
}

/// True when a list `index.bin` changed since the last call of [`take_lists_changed`].
static LISTS_CHANGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Says that the files of the maps changed in another way than by writing one of them.
pub fn note_lists_changed() {
    LISTS_CHANGED.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// True once after a change of a list: the page then tells the plugin to read the lists again.
pub fn take_lists_changed() -> bool {
    LISTS_CHANGED.swap(false, std::sync::atomic::Ordering::Relaxed)
}

/// The file of a block on the SD card, when the tool wrote one.
pub fn sd_block(block: usize) -> Option<PathBuf> {
    let folder = crate::plugin_dir::maps(crate::events::sd_dir().unwrap_or_default(), "land");
    // Without the folder of the SD card, the path is not a full one: there is no file to read.
    let file = folder.join(format!("{block}.bin"));
    (folder.is_absolute() && file.is_file()).then_some(file)
}

/// Adds a file to the list `index.bin` of a folder of the SD card (see `gen6_core::file_lists`).
pub fn write_index(folder: &Path, id: usize, size: usize) -> Result<(), String> {
    let index_path = folder.join("index.bin");
    let mut entries: BTreeMap<u32, u32> = std::fs::read(&index_path).map(|old| gen6_core::file_lists::parse_index(&old)).unwrap_or_else(|_| Ok(Vec::new()))?.into_iter().collect();
    entries.insert(id as u32, size as u32);
    save_index(&index_path, entries)
}

/// Takes a file out of the list `index.bin` of a folder of the SD card. The
/// list goes when it has no file left.
pub fn remove_index(folder: &Path, id: usize) -> Result<(), String> {
    let index_path = folder.join("index.bin");
    let Ok(old) = std::fs::read(&index_path) else { return Ok(()) };
    let mut entries: BTreeMap<u32, u32> = gen6_core::file_lists::parse_index(&old)?.into_iter().collect();
    entries.remove(&(id as u32));
    if entries.is_empty() {
        LISTS_CHANGED.store(true, std::sync::atomic::Ordering::Relaxed);
        return std::fs::remove_file(&index_path).map_err(|e| format!("{}: {e}", index_path.display()));
    }
    save_index(&index_path, entries)
}

fn save_index(path: &Path, entries: BTreeMap<u32, u32>) -> Result<(), String> {
    let files: Vec<(u32, u32)> = entries.into_iter().collect();
    LISTS_CHANGED.store(true, std::sync::atomic::Ordering::Relaxed);
    gen6_core::write_whole(path, gen6_core::file_lists::index_bytes(&files)).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod reshape_tests {
    use super::*;

    #[test]
    fn an_object_that_grows_stays_on_its_floor_and_around_its_centre() {
        let mut bytes = Vec::new();
        for n in [12.0f32, 6.0, 22.0, 1.0, 0.0, 0.0] {
            bytes.extend_from_slice(&n.to_le_bytes());
        }
        let pose = Pose { yaw: 0.0, scale: [2.0, 3.0, 2.0], floor: 4.0 };
        transform_vertex(&mut bytes, 0, Some(12), [10.0, 20.0], pose, [1.0, 0.0, 0.0]);
        let read = |at: usize| f32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        assert_eq!([read(0), read(4), read(8)], [15.0, 10.0, 24.0]);
        assert_eq!([read(12), read(16), read(20)], [1.0, 0.0, 0.0]);
    }

    #[test]
    fn a_vertex_takes_another_shape() {
        let floats = |v: &[f32]| v.iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<u8>>();
        // A position and a picture, then the same with a normal and a color.
        let piece = PortablePart { material: "m".into(), layout: "20:[0, 1]:[11, 7]".into(), stride: 20, position_inside: 0, normal_inside: None, vertices: floats(&[1.0, 2.0, 3.0, 0.5, 0.25]), indices: vec![], group: 0, blob: None };
        let full = reshape(&piece, "36:[0, 1, 2, 3]:[11, 11, 7, 13]").unwrap();
        let mut expected = floats(&[1.0, 2.0, 3.0, 0.0, 1.0, 0.0, 0.5, 0.25]);
        expected.extend([255; 4]);
        assert_eq!((full.stride, full.normal_inside, &full.vertices), (36, Some(12), &expected));
        assert_eq!(reshape(&full, &piece.layout).unwrap().vertices, piece.vertices);
    }
}

#[cfg(test)]
mod space_tests {
    use super::*;

    /// With the dump of Alpha Sapphire: the cliffs of a block are given in the space of a bone. They are read on the ground of
    /// the block, and a move changes the numbers of the file so that they are read at the new place.
    #[test]
    fn a_vertex_of_a_bone_is_read_and_written_at_its_place_in_the_model() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let arc = crate::config::archives(Some(&root)).unwrap();
        // Omega Ruby and Alpha Sapphire only: the block 179 has cliffs.
        if !root.contains("000400000011C") {
            return;
        }
        let mut block = EditableBlock::load(&arc, 179).unwrap();
        let mesh = (0..block.meshes.len()).find(|&m| !block.meshes[m].1.spaces.is_empty()).expect("the block 179 has meshes of a bone");
        for (_, read) in &block.meshes {
            for p in &read.positions {
                assert!(p[0].abs() <= 420.0 && p[2].abs() <= 420.0 && p[1] > -1.0, "{p:?} is outside the block");
            }
        }
        let before = block.meshes[mesh].1.positions[0];
        block.translate(mesh, &[0], [1.0, 2.0, 3.0]).unwrap();
        let again = EditableBlock::from_pack(block.id, block.compressed, block.pack.clone()).unwrap();
        let after = again.meshes[mesh].1.positions[0];
        for axis in 0..3 {
            assert!((after[axis] - before[axis] - [1.0, 2.0, 3.0][axis]).abs() < 0.01, "{before:?} {after:?}");
        }
        let mut again = again;
        again.set_height(mesh, &[0], 40.0).unwrap();
        let flat = EditableBlock::from_pack(again.id, again.compressed, again.pack.clone()).unwrap();
        assert!((flat.meshes[mesh].1.positions[0][1] - 40.0).abs() < 0.01);
    }
}
