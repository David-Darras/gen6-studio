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

//! The floors: a ground picture of the game drawn on tiles, as a layer on the ground whose corners are round, with a
//! border. Each picture is one object of the block, made again from its tiles at each change. The material is the one
//! of the soft path with another picture.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::soft::{ragged, soft_picture, LAYOUT, PIECE, SEE_THROUGH};
use super::{Cluster, Editor, Instance};
use crate::edit::{EditableBlock, Portable, PortablePart, NO_ORIGIN};

const FLOOR_MARK: (usize, usize) = (NO_ORIGIN, 6);
/// The names of the materials: the floor, then its border. One letter for the edge and `_` and the picture follow.
const FILL: &str = "gen6_f";
const BORDER: &str = "gen6_b";
/// How far the layer and its border are above the ground.
const LIFT: f32 = 0.35;
const LIFT_BORDER: f32 = 0.5;
/// Half a tile, in game units: the radius of the round corners.
const HALF: f32 = 9.0;
/// The number of straight parts of a round corner.
const ARC: usize = 6;

/// A ground picture that can be drawn. `repeat` is the number of tiles that one picture covers in the game.
pub struct Floor {
    pub name: &'static str,
    pub picture: &'static str,
    pub repeat: f32,
}

macro_rules! floors {
    ($(($name:expr, $picture:expr, $repeat:expr)),* $(,)?) => { &[$(Floor { name: $name, picture: $picture, repeat: $repeat }),*] };
}

const FLOORS_X_Y: &[Floor] = floors![
    ("Brick herringbone", "c01_isidatami01", 1.52),
    ("Pink herringbone", "t02_road_c", 2.0),
    ("Pink bricks", "t02_road_a", 1.81),
    ("Small beige bricks", "t01_road_a", 7.11),
    ("Small red bricks", "t01_road_b", 3.56),
    ("Brown herringbone", "coma_yuka01", 2.17),
    ("White cobbles", "t01_road_g", 3.56),
    ("Blue cobbles", "c05_harbor_01", 3.19),
    ("Grey stones", "d05_jimen01", 1.82),
    ("Grey diamonds", "d02_ishidatami02", 3.97),
    ("White arcs", "c03_gym_yuka1", 3.18),
    ("Stone slabs", "t03_tile1", 2.0),
    ("Blue diamond tiles", "room27_floor_01", 9.91),
    ("Octagon tiles", "room27_floor_02", 1.98),
    ("Blue check tiles", "t020301_tile", 1.63),
    ("Cream check tiles", "t01r02_floortile", 1.77),
    ("Gold tiles", "c01_btq_floor_00", 3.45),
    ("Cracked check tiles", "r15_floor01", 8.0),
    ("Olive tiles", "c05_harbor_02", 0.7),
    ("Herringbone parquet", "flooring02_v", 2.0),
    ("Woven parquet", "flooring01_v", 2.0),
    ("Block parquet", "t01r02_floor", 1.17),
    ("Orange planks", "r30_flooring", 2.0),
    ("Brown planks", "t06_trackbridge12", 4.0),
    ("Dark planks", "t01r01_yk1f_2", 2.83),
    ("Dirt path", "r02_michi01", 2.0),
    ("Summer path", "su_michi01", 2.0),
    ("Autumn path", "au_michi01", 2.0),
    ("Winter path", "wi_michi01", 2.0),
    ("Gravel", "c03_ground07", 2.0),
    ("Light gravel", "c03_ground05", 2.0),
    ("Orange earth", "c01_ground01", 4.0),
    ("Packed sand", "t09_load01", 2.0),
    ("Beach sand", "bm_w_beach01", 1.0),
    ("Pink sand", "r13_load01", 2.0),
    ("Dry earth", "arachi01", 2.0),
    ("Cracked earth", "r13_arachihibi", 4.0),
    ("Grass", "kusa01", 4.0),
    ("Summer grass", "su_kusa01", 4.0),
    ("Autumn grass", "au_kusa01", 4.0),
    ("Winter grass", "wi_kusa01", 4.0),
    ("Autumn leaves", "au_leaf01", 4.0),
    ("Big autumn leaves", "au_leaf03", 2.0),
    ("Snow", "d06_snow01", 3.0),
    ("Lava", "r13_yougan", 2.0),
];

const FLOORS_ORAS: &[Floor] = floors![
    ("Dirt path", "chip_soil_a", 4.0),
    ("Brown earth", "chip_soil_b", 4.0),
    ("Town earth", "c102_out_soil", 4.0),
    ("Stone paving", "kanazumi_miti01", 4.0),
    ("Grey paving", "kanazumi_miti02", 4.0),
    ("Dark cobbles", "kanazumi_miti03", 4.0),
    ("Violet cobbles", "chip_isi_kaina", 4.0),
    ("Grey cobbles", "chip_isi_kaina02", 4.0),
    ("Green stones", "tokusane_isi", 4.0),
    ("Pale flagstones", "r123_isi01", 4.0),
    ("Cream tiles", "c1030_floor04_r", 4.27),
    ("Two-color tiles", "c103gate_05", 1.6),
    ("Grey tiles", "d108_yuka1", 2.0),
    ("Terracotta tiles", "floor05_r", 2.82),
    ("Metal grid", "ami", 2.09),
    ("Fish scales", "c106_ground", 4.0),
    ("Beach sand", "c106_sand", 4.0),
    ("Sand", "sand", 4.0),
    ("Desert sand", "sabak_ground1", 4.0),
    ("Yellow desert", "chip_des_01", 4.0),
    ("Field", "r113_hatake", 2.83),
    ("Volcano ground", "ground_entotsu", 4.0),
    ("Ice", "chip_icedoukutsu01", 4.0),
    ("Grass", "chip_kusa", 4.0),
    ("Forest grass", "forest_kusa", 4.0),
    ("Mountain grass", "mountain_kusa", 4.0),
    ("Ash grass", "r113_haikusa", 4.0),
];

/// The floors of the game of the dump.
pub fn floors() -> &'static [Floor] {
    if gen6_core::game::Game::current().is_x_y() {
        FLOORS_X_Y
    } else {
        FLOORS_ORAS
    }
}

/// What goes along the sides of a floor.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Edge {
    #[default]
    Clean,
    Blend,
    Grass,
    Stone,
    Earth,
}

impl Edge {
    pub const ALL: &[Edge] = &[Edge::Clean, Edge::Blend, Edge::Grass, Edge::Stone, Edge::Earth];

    pub fn name(self) -> &'static str {
        match self {
            Edge::Clean => "Clean",
            Edge::Blend => "Soft blend",
            Edge::Grass => "Grass tufts",
            Edge::Stone => "Stone curb",
            Edge::Earth => "Earth edge",
        }
    }

    fn letter(self) -> char {
        match self {
            Edge::Clean => 'c',
            Edge::Blend => 'm',
            Edge::Grass => 'g',
            Edge::Stone => 's',
            Edge::Earth => 'e',
        }
    }

    /// The picture of the border, when it has its own.
    pub fn picture(self) -> Option<&'static str> {
        let x_y = gen6_core::game::Game::current().is_x_y();
        match self {
            Edge::Clean | Edge::Blend => None,
            Edge::Grass => Some(if x_y { "kusa01" } else { "chip_kusa" }),
            Edge::Stone => Some(if x_y { "c01_isidatamihuti" } else { "tokusane_isi" }),
            Edge::Earth => Some(if x_y { "r02_michi01b" } else { "chip_soil_b" }),
        }
    }
}

/// The edge and the picture that the name of a material tells.
fn told(material: &str) -> Option<(Edge, &str)> {
    let rest = material.strip_prefix(FILL).or_else(|| material.strip_prefix(BORDER))?;
    let mut letters = rest.chars();
    let letter = letters.next()?;
    let edge = *Edge::ALL.iter().find(|e| e.letter() == letter)?;
    Some((edge, letters.as_str().strip_prefix('_')?))
}

/// The vertices and the triangles of one material.
#[derive(Default)]
struct Buffer {
    vertices: Vec<u8>,
    indices: Vec<u32>,
    known: HashMap<[u8; 24], u32>,
}

/// A point of the map (x, z), its place in the picture, and its opacity.
type Point = ([f32; 2], [f32; 2], u8);

impl Buffer {
    fn vertex(&mut self, (place, uv, opacity): Point, height: f32) -> u32 {
        let mut bytes = [255u8; 24];
        for (i, value) in [place[0], height, place[1], uv[0], uv[1]].into_iter().enumerate() {
            bytes[4 * i..4 * i + 4].copy_from_slice(&value.to_le_bytes());
        }
        bytes[23] = opacity;
        let next = self.known.len() as u32;
        *self.known.entry(bytes).or_insert_with(|| {
            self.vertices.extend_from_slice(&bytes);
            next
        })
    }

    /// A triangle that faces up, whatever the order of its points.
    fn triangle(&mut self, points: [Point; 3], lift: f32, ground: &impl Fn([f32; 2]) -> f32) {
        let [a, b, c] = points.map(|p| p.0);
        let up = (b[1] - a[1]) * (c[0] - a[0]) - (b[0] - a[0]) * (c[1] - a[1]);
        if up.abs() < 1e-3 {
            return;
        }
        let [a, mut b, mut c] = points.map(|p| self.vertex(p, ground(p.0) + lift));
        if up < 0.0 {
            std::mem::swap(&mut b, &mut c);
        }
        self.indices.extend_from_slice(&[a, b, c]);
    }

    fn quad(&mut self, [a, b, c, d]: [Point; 4], lift: f32, ground: &impl Fn([f32; 2]) -> f32) {
        self.triangle([a, b, c], lift, ground);
        self.triangle([c, b, d], lift, ground);
    }
}

/// A part of the outline of a floor: its points, each with the direction out of the floor.
type Line = Vec<([f32; 2], [f32; 2])>;

/// The surface of one quarter of a tile, as a fan from a middle point over its rim, and the part of the outline there.
/// `side` points from the middle of the tile to the quarter.
fn quarter(tiles: &HashSet<(usize, usize)>, grid: (usize, usize), (column, row): (usize, usize), side: [i32; 2]) -> (Option<([f32; 2], Vec<[f32; 2]>)>, Vec<Line>) {
    // The floor goes on in the next block: the side of the block is not a side of the floor.
    let inside = |c: i32, r: i32| tiles.contains(&(c.clamp(0, grid.0 as i32 - 1) as usize, r.clamp(0, grid.1 as i32 - 1) as usize));
    let (c, r) = (column as i32, row as i32);
    let (me, across, down, diagonal) = (inside(c, r), inside(c + side[0], r), inside(c, r + side[1]), inside(c + side[0], r + side[1]));
    let (sx, sz) = (side[0] as f32, side[1] as f32);
    let middle = [-360.0 + 18.0 * column as f32 + HALF, -360.0 + 18.0 * row as f32 + HALF];
    let corner = [middle[0] + sx * HALF, middle[1] + sz * HALF];
    let turn: Vec<(f32, f32)> = (0..=ARC).map(|i| (i as f32 / ARC as f32 * std::f32::consts::FRAC_PI_2).sin_cos()).collect();
    let arc: Vec<[f32; 2]> = turn.iter().map(|&(sin, cos)| [middle[0] + sx * HALF * cos, middle[1] + sz * HALF * sin]).collect();
    let line = |out: f32| -> Line { arc.iter().zip(&turn).map(|(&p, &(sin, cos))| (p, [out * sx * cos, out * sz * sin])).collect() };
    if me && !across && !down {
        // A corner that sticks out.
        return (Some((middle, arc.clone())), vec![line(1.0)]);
    }
    if !me {
        // A corner that goes in: the floor fills what is outside of the round.
        return if across && down && diagonal { (Some((corner, arc.clone())), vec![line(-1.0)]) } else { (None, Vec::new()) };
    }
    let square = vec![[corner[0], middle[1]], corner, [middle[0], corner[1]]];
    let mut lines = Vec::new();
    // The straight sides. A quarter beside a round corner that goes in has its outline on the round.
    if !across && !(down && diagonal) {
        lines.push(vec![([corner[0], middle[1]], [sx, 0.0]), (corner, [sx, 0.0])]);
    }
    if !down && !(across && diagonal) {
        lines.push(vec![([middle[0], corner[1]], [0.0, sz]), (corner, [0.0, sz])]);
    }
    (Some((middle, square)), lines)
}

fn away(point: [f32; 2], out: [f32; 2], by: f32) -> [f32; 2] {
    [point[0] + out[0] * by, point[1] + out[1] * by]
}

/// Draws one tile of a floor.
#[allow(clippy::too_many_arguments)]
fn tile(fill: &mut Buffer, border: &mut Buffer, tiles: &HashSet<(usize, usize)>, grid: (usize, usize), at: (usize, usize), edge: Edge, repeat: f32, ground: &impl Fn([f32; 2]) -> f32) {
    let map = |p: [f32; 2], repeat: f32| [p[0] / (18.0 * repeat), -p[1] / (18.0 * repeat)];
    let floor = |p: [f32; 2], opacity: u8| (p, map(p, repeat), opacity);
    for side in [[-1, -1], [1, -1], [-1, 1], [1, 1]] {
        let (surface, lines) = quarter(tiles, grid, at, side);
        if let Some((middle, rim)) = surface {
            for pair in rim.windows(2) {
                fill.triangle([floor(middle, 255), floor(pair[0], 255), floor(pair[1], 255)], LIFT, ground);
            }
        }
        for line in lines {
            let straight = line.len() == 2;
            for (i, pair) in line.windows(2).enumerate() {
                let [(a, out_a), (b, out_b)] = [pair[0], pair[1]];
                match edge {
                    Edge::Clean => {}
                    Edge::Blend => fill.quad([floor(a, 255), floor(b, 255), floor(away(a, out_a, 6.0), 0), floor(away(b, out_b, 6.0), 0)], LIFT, ground),
                    Edge::Grass => {
                        // Tufts of grass that go over the floor: two on a straight side, one on each part of a round.
                        let count = if straight { 2 } else { 1 };
                        for k in 0..count {
                            let mix = |t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                            let (from, to) = (mix(k as f32 / count as f32), mix((k + 1) as f32 / count as f32));
                            let tip = mix((k as f32 + 0.5) / count as f32);
                            let long = 1.5 + 3.5 * ragged((tip[0] * 8.0) as usize, (tip[1] * 8.0) as usize, 7);
                            let grass = |p: [f32; 2]| (p, map(p, 4.0), 255);
                            let (low, high) = (away(from, out_a, 1.0), away(to, out_b, 1.0));
                            border.triangle([grass(low), grass(high), grass(away(tip, out_a, -long))], LIFT_BORDER, ground);
                        }
                    }
                    Edge::Stone | Edge::Earth => {
                        let (inward, outward) = if edge == Edge::Stone { (1.5, 3.5) } else { (2.5, 2.0) };
                        // The picture runs along the side, and its rows go from the floor to the outside.
                        let along = |p: [f32; 2], i: usize| if straight { (p[0] + p[1]) / 18.0 } else { i as f32 / ARC as f32 };
                        let (u, v) = (along(a, i), along(b, i + 1));
                        border.quad(
                            [(away(a, out_a, -inward), [u, 0.0], 255), (away(b, out_b, -inward), [v, 0.0], 255), (away(a, out_a, outward), [u, 0.5], 255), (away(b, out_b, outward), [v, 0.5], 255)],
                            LIFT_BORDER,
                            ground,
                        );
                    }
                }
            }
        }
    }
}

/// The material of the soft path under another name and with another picture.
fn dressed(dirt: &PortablePart, name: &str, picture: &str) -> Result<PortablePart, String> {
    let mut part = PortablePart { material: name.to_string(), ..dirt.clone() };
    let blob = part.blob.as_mut().ok_or("the material of the floor cannot be copied")?;
    crate::bch_edit::rename_material(blob, name);
    for (_, text) in blob.header_strings.iter_mut().chain(blob.region_strings.iter_mut()) {
        if text == soft_picture() {
            *text = picture.to_string();
        }
    }
    Ok(part)
}

/// The parts of the object of one floor. With `whole`, one part of each material for all the block.
fn layer(dirt: &PortablePart, floor: &Floor, edge: Edge, tiles: &HashSet<(usize, usize)>, grid: (usize, usize), whole: bool, ground: &impl Fn([f32; 2]) -> f32) -> Result<Vec<PortablePart>, String> {
    let fill_like = dressed(dirt, &format!("{FILL}{}_{}", edge.letter(), floor.picture), floor.picture)?;
    let border_like = edge.picture().map(|picture| dressed(dirt, &format!("{BORDER}{}_{}", edge.letter(), floor.picture), picture)).transpose()?;
    let side = if whole { grid.0.max(grid.1) } else { PIECE };
    let mut parts = Vec::new();
    for top in (0..grid.1).step_by(side) {
        for left in (0..grid.0).step_by(side) {
            let (mut fill, mut border) = (Buffer::default(), Buffer::default());
            for row in top..(top + side).min(grid.1) {
                for column in left..(left + side).min(grid.0) {
                    tile(&mut fill, &mut border, tiles, grid, (column, row), edge, floor.repeat, ground);
                }
            }
            for (buffer, like) in [(fill, Some(&fill_like)), (border, border_like.as_ref())] {
                if let Some(like) = like.filter(|_| !buffer.indices.is_empty()) {
                    parts.push(PortablePart { layout: LAYOUT.to_string(), stride: 24, position_inside: 0, normal_inside: None, group: SEE_THROUGH, vertices: buffer.vertices, indices: buffer.indices, ..like.clone() });
                }
            }
        }
    }
    Ok(parts)
}

/// Takes the floors out of a block that was saved, to keep them as the objects that the tool draws again.
pub(super) fn take_saved(original: &mut EditableBlock) -> Result<Vec<Portable>, String> {
    let mut groups: BTreeMap<String, Vec<(usize, Vec<usize>)>> = BTreeMap::new();
    for (index, (part, mesh)) in original.meshes.iter().enumerate() {
        let Some((_, picture)) = told(&mesh.material).filter(|_| *part == 1 && !mesh.indices.is_empty()) else { continue };
        let used: std::collections::BTreeSet<usize> = mesh.indices.iter().map(|&i| i as usize).collect();
        groups.entry(picture.to_string()).or_default().push((index, used.into_iter().collect()));
    }
    let mut saved = Vec::new();
    for meshes in groups.values() {
        let mut object = original.portable(FLOOR_MARK, meshes, [0.0; 3], [0.0; 3])?;
        object.origin = FLOOR_MARK;
        saved.push(object);
    }
    for meshes in groups.values() {
        for (index, vertices) in meshes {
            original.delete_group(*index, vertices)?;
        }
    }
    Ok(saved)
}

impl Editor {
    /// True for the object of a floor.
    pub(super) fn cluster_is_floor(&self, cluster: usize) -> bool {
        self.clusters.get(cluster).is_some_and(|c| c.foreign.as_ref().is_some_and(|o| o.origin == FLOOR_MARK))
    }

    /// The floors of the block, by picture: the edge and the tiles, which are the ones whose middle is covered.
    pub fn floor_tiles(&self) -> BTreeMap<String, (Edge, HashSet<(usize, usize)>)> {
        let mut floors: BTreeMap<String, (Edge, HashSet<(usize, usize)>)> = BTreeMap::new();
        for (part, mesh) in self.meshes() {
            let Some((edge, picture)) = told(&mesh.material).filter(|_| *part == 1 && mesh.material.starts_with(FILL)) else { continue };
            for &i in &mesh.indices {
                let (Some(p), Some(color)) = (mesh.positions.get(i as usize), mesh.colors.get(i as usize)) else { continue };
                let (x, z) = ((p[0] + 360.0) / 18.0 - 0.5, (p[2] + 360.0) / 18.0 - 0.5);
                if color[3] == 255 && (x - x.round()).abs() < 0.01 && (z - z.round()).abs() < 0.01 && x >= 0.0 && z >= 0.0 {
                    let found = floors.entry(picture.to_string()).or_insert_with(|| (edge, HashSet::new()));
                    found.1.insert((x.round() as usize, z.round() as usize));
                }
            }
        }
        floors
    }

    /// Makes the floor of one picture the one of these tiles. `dirt` is the dirt of [`super::soft_piece`], `ground` the
    /// height of a corner of the tiles.
    fn set_floor(&mut self, dirt: &Portable, picture: &str, edge: Edge, tiles: &HashSet<(usize, usize)>, ground: impl Fn(f32, f32) -> f32) -> Result<(), String> {
        let like = dirt.parts.first().ok_or("the floor has no vertices")?;
        let floor = floors().iter().find(|f| f.picture == picture).ok_or("this floor is not in the list of this game")?;
        let grid = self.grid;
        // The height at a point, between the corners of its tile.
        let height = |p: [f32; 2]| {
            let (x, z) = (((p[0] + 360.0) / 18.0).clamp(0.0, grid.0 as f32), ((p[1] + 360.0) / 18.0).clamp(0.0, grid.1 as f32));
            let (ax, az) = (x.fract(), z.fract());
            let top = ground(x.floor(), z.floor()) * (1.0 - ax) + ground(x.ceil(), z.floor()) * ax;
            let bottom = ground(x.floor(), z.ceil()) * (1.0 - ax) + ground(x.ceil(), z.ceil()) * ax;
            top * (1.0 - az) + bottom * az
        };
        let whole = self.original.meshes.iter().any(|(part, m)| *part == 1 && m.places.layout == LAYOUT && m.places.index_width == 2);
        let parts = layer(like, floor, edge, tiles, grid, whole, &height)?;
        let old: Vec<bool> = (0..self.clusters.len())
            .map(|c| self.cluster_is_floor(c) && self.clusters[c].foreign.as_ref().is_some_and(|o| o.parts.iter().any(|p| told(&p.material).is_some_and(|t| t.1 == picture))))
            .collect();
        let cluster = (!parts.is_empty()).then(|| {
            let object = Portable { origin: FLOOR_MARK, low: [0.0; 3], high: [0.0; 3], parts };
            self.clusters.push(Cluster { parts: Vec::new(), low: object.low, high: object.high, foreign: Some(object) });
            self.clusters.len() - 1
        });
        self.change(|v| {
            for i in v.iter_mut() {
                if old.get(i.cluster) == Some(&true) {
                    i.deleted = true;
                }
            }
            if let Some(cluster) = cluster {
                v.push(Instance { cluster, offset: [0.0; 3], yaw: 0.0, scale: crate::edit::ONE, copy: true, deleted: false, only: None, replaces: None });
            }
        })
    }

    /// Puts a floor on tiles. The other floors lose these tiles. Returns the number of tiles of the floor.
    pub fn paint_floor(&mut self, dirt: &Portable, picture: &str, edge: Edge, cells: &[(usize, usize)], ground: impl Fn(f32, f32) -> f32) -> Result<usize, String> {
        let mut drawn = self.floor_tiles();
        for (other, (edge, tiles)) in &mut drawn {
            let before = tiles.len();
            tiles.retain(|t| !cells.contains(t));
            if other != picture && tiles.len() < before {
                self.set_floor(dirt, other, *edge, tiles, &ground)?;
            }
        }
        let mut tiles = drawn.remove(picture).map_or_else(HashSet::new, |f| f.1);
        tiles.extend(cells.iter().copied());
        self.set_floor(dirt, picture, edge, &tiles, &ground)?;
        Ok(tiles.len())
    }

    /// Takes the floors off some tiles. Returns the number of tiles that lost a floor.
    pub fn erase_floor(&mut self, dirt: &Portable, cells: &HashSet<(usize, usize)>, ground: impl Fn(f32, f32) -> f32) -> Result<usize, String> {
        let mut erased = 0;
        for (picture, (edge, tiles)) in self.floor_tiles() {
            let left: HashSet<(usize, usize)> = tiles.difference(cells).copied().collect();
            if left.len() < tiles.len() {
                erased += tiles.len() - left.len();
                self.set_floor(dirt, &picture, edge, &left, &ground)?;
            }
        }
        Ok(erased)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(from: usize, to: usize) -> HashSet<(usize, usize)> {
        (from..to).flat_map(|c| (from..to).map(move |r| (c, r))).collect()
    }

    #[test]
    fn the_corners_are_round_and_the_block_side_is_open() {
        let tiles = square(2, 4);
        // The corner of the square sticks out: its fan starts at the middle of the tile.
        let (surface, lines) = quarter(&tiles, (8, 8), (2, 2), [-1, -1]);
        assert_eq!((surface.unwrap().1.len(), lines.len()), (ARC + 1, 1));
        // A floor against the side of the block has no outline there.
        let (_, lines) = quarter(&square(0, 2), (8, 8), (0, 0), [-1, -1]);
        assert!(lines.is_empty());
    }

    #[test]
    fn floors_are_drawn_saved_and_found_again() {
        let Ok(dir) = std::env::var("GEN6_DUMP") else { return };
        // The dump tells the game, and so the numbers of the archives.
        gen6_core::Dump::open(&dir).unwrap();
        let dirt = super::super::soft_piece(&dir).unwrap();
        let block = if gen6_core::game::Game::current().is_x_y() { 88 } else { 4 };
        let mut editor = Editor::new_from_game(&dir, block).unwrap();
        for floor in floors() {
            assert!(crate::data::tileset_with(&dir, floor.picture).is_some(), "{}", floor.picture);
        }
        for edge in Edge::ALL.iter().filter_map(|e| e.picture()) {
            assert!(crate::data::tileset_with(&dir, edge).is_some(), "{edge}");
        }
        let (first, second) = (floors()[0].picture, floors()[1].picture);
        editor.paint_floor(&dirt, first, Edge::Stone, &square(10, 14).into_iter().collect::<Vec<_>>(), |_, _| 0.0).unwrap();
        editor.paint_floor(&dirt, second, Edge::Blend, &[(13, 13), (14, 13)], |_, _| 0.0).unwrap();
        let drawn = editor.floor_tiles();
        assert_eq!((drawn[first].1.len(), drawn[second].1.len()), (15, 2));
        assert!(editor.built.problems(1).is_empty(), "{:?}", editor.built.problems(1));
        let file = std::env::temp_dir().join(format!("gen6_floor_{}.bin", std::process::id()));
        std::fs::write(&file, editor.built.to_bytes().unwrap()).unwrap();
        let mut again = Editor::from_block(EditableBlock::from_file(&file, block).unwrap(), &dir, false).unwrap();
        assert_eq!(again.floor_tiles(), drawn);
        again.erase_floor(&dirt, &square(10, 15), |_, _| 0.0).unwrap();
        assert!(again.floor_tiles().is_empty());
        let _ = std::fs::remove_file(&file);
    }
}
