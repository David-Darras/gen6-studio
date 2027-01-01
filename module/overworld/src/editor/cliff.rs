//! Levels of height: the ground of some tiles goes up or down by steps of one tile, and cliff walls stand where two
//! levels meet.

use std::collections::{BTreeSet, HashSet};

use super::{Cluster, Editor, Instance, GRASS_PART};
use crate::edit::{Portable, NO_ORIGIN};

/// True for a surface of a path of X and Y. It is ground, although its small meshes are cut into objects.
pub(super) fn is_path_x_y(material: &str) -> bool {
    gen6_core::game::Game::current().is_x_y() && material.contains("_michi")
}

/// What marks the objects of the walls among the objects of a block: one number for each way that the two ends of a wall
/// can be cut, from this one.
const WALL_MARKS: usize = 10;
/// The block where the wall of Omega Ruby and Alpha Sapphire is taken.
const DONOR_BLOCK: usize = 2;
/// A block of X and Y that has the rock of the cliffs.
const DONOR_BLOCK_X_Y: usize = 4;
/// The material of X and Y that the tool copies under a name of its own.
const DONOR_MATERIAL_X_Y: &str = "iwa01";
/// The material of the walls.
fn material() -> &'static str {
    if gen6_core::game::Game::current().is_x_y() {
        "gen6_cliff"
    } else {
        "gake_basic_side"
    }
}
/// The picture of the walls.
pub fn wall_picture() -> &'static str {
    if gen6_core::game::Game::current().is_x_y() {
        "iwa01"
    } else {
        "gake_01_01"
    }
}
/// The grass that hangs from the top of a wall of X and Y: its material, the one that it copies and its picture.
const FRINGE_X_Y: (&str, &str) = ("gen6_fringe", "iwa00");

/// The second picture of the walls, which X and Y have for the grass that hangs from their top.
pub fn fringe_picture() -> Option<&'static str> {
    gen6_core::game::Game::current().is_x_y().then_some(FRINGE_X_Y.1)
}
/// The height of one level, in game units: one tile.
pub const LEVEL: f32 = 18.0;
/// The height of the level 0. The grounds of X and Y are one unit under the multiples of a level.
pub(super) fn ground_zero() -> f32 {
    if gen6_core::game::Game::current().is_x_y() {
        -1.0
    } else {
        0.0
    }
}
/// How far from the side the middle of a wall is, in tiles, towards the low tile: the top of the wall is then on the side.
const OUTWARD: f32 = 0.37;
/// The value of a tile that one cannot walk on.
const BLOCKED: u32 = 0x0100_0021;

/// The three bands of the wall, from the bottom: for the lower and the upper edge of each band, the height and the place in
/// the picture (v, and u at the left end).
const BANDS: [[(f32, f32, f32); 2]; 3] = [[(0.0, 0.94, 0.0), (2.2, 0.98, 0.0)], [(2.2, 0.04, -3.0), (15.75, 0.20, -3.0)], [(15.75, 0.20, 0.0), (18.0, 0.24, 0.0)]];

/// The straight wall of one side of a tile, one level high: its low side is towards +z. The cliffs of the game are never
/// straight for a whole tile, so the wall is made from the corners of one of their cross sections, taken twice.
pub fn wall_piece(arc_dir: &str) -> Result<Portable, String> {
    if gen6_core::game::Game::current().is_x_y() {
        return wall_piece_x_y(arc_dir);
    }
    let donor = Editor::new_from_game(arc_dir, DONOR_BLOCK)?;
    let missing = || "the wall of the cliff is not in its block of the game".to_string();
    let (index, mesh) = donor.original.meshes.iter().enumerate().find(|(_, (_, m))| m.material == material()).map(|(i, (_, m))| (i, m)).ok_or_else(missing)?;
    // The vertex of the cross section at a height, with a place in the picture.
    let corner = |height: f32, v: f32, u: f32| {
        (0..mesh.positions.len()).find(|&k| {
            let p = mesh.positions[k];
            let (x, z) = (p[0] / 18.0 + 20.0, p[2] / 18.0 + 20.0);
            (x - 28.0).abs() < 0.01 && (z - 14.0).abs() < 0.6 && (p[1] - height).abs() < 0.3 && mesh.uvs.get(k).is_some_and(|uv| (uv[0] - u).abs() < 0.02 && (uv[1] - v).abs() < 0.015)
        })
    };
    let mut piece: Option<Portable> = None;
    let mut vertices = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
    let left = mesh.positions[corner(0.0, 0.94, 0.0).ok_or_else(missing)?][0];
    for (band, edges) in BANDS.iter().enumerate() {
        let first = (band * 4) as u32;
        // Bottom left, bottom right, top left, top right.
        for &(height, v, u) in edges {
            for end in 0..2 {
                let k = corner(height, v, u + end as f32).ok_or_else(missing)?;
                let one = donor.original.portable((NO_ORIGIN, 0), &[(index, vec![k])], [0.0; 3], [0.0; 3])?;
                let mut bytes = one.parts[0].vertices.clone();
                let mut position = mesh.positions[k];
                position[0] = left + end as f32 * 18.0;
                let at = one.parts[0].position_inside;
                bytes[at..at + 4].copy_from_slice(&position[0].to_le_bytes());
                for a in 0..3 {
                    low[a] = low[a].min(position[a]);
                    high[a] = high[a].max(position[a]);
                }
                vertices.extend(bytes);
                piece.get_or_insert(one);
            }
        }
        indices.extend([0, 1, 3, 0, 3, 2].map(|i| first + i));
        // A triangle without a surface ties the band to the one before it: the wall is then one object, also once saved.
        if band > 0 {
            indices.extend([first - 1, first - 1, first]);
        }
    }
    let mut piece = piece.ok_or_else(missing)?;
    piece.parts[0].vertices = vertices;
    piece.parts[0].indices = indices;
    (piece.low, piece.high, piece.origin) = (low, high, wall_mark([0, 0]));
    Ok(piece)
}

/// The wall of X and Y: a slope of rock, its top edge and the grass that hangs over it, as their cliffs have them. In the
/// picture, the rock is in the upper half and the fringe of grass under it; a tile takes a quarter of its width.
/// The height and depth of the edge between the two faces of a wall of X and Y.
const LIP_X_Y: (f32, f32) = (LEVEL - 2.0, 1.5);

/// The height of a wall of X and Y at the distance `z` from the side of the high tile.
pub(super) fn slope_x_y(z: f32) -> f32 {
    let foot = 2.0 * OUTWARD * LEVEL;
    let (height, depth) = LIP_X_Y;
    let y = if z >= depth { height * (foot - z) / (foot - depth) } else { height + (LEVEL - height) * (depth - z) / depth };
    y.clamp(0.0, LEVEL)
}

fn wall_piece_x_y(arc_dir: &str) -> Result<Portable, String> {
    let foot = 2.0 * OUTWARD * LEVEL;
    let face = |(low, low_z, low_v): (f32, f32, f32), (high, high_z, high_v): (f32, f32, f32)| {
        [([-9.0, low, low_z], [0.0, low_v]), ([9.0, low, low_z], [0.25, low_v]), ([-9.0, high, high_z], [0.0, high_v]), ([9.0, high, high_z], [0.25, high_v])]
    };
    let lip = (LIP_X_Y.0, LIP_X_Y.1, 0.445);
    let mut piece = super::flat::piece(arc_dir, DONOR_BLOCK_X_Y, DONOR_MATERIAL_X_Y, material(), &[face((0.0, foot, 0.22), lip), face(lip, (LEVEL, 0.0, 0.47))])?;
    // The tips of the grass hang down, a little in front of the rock. Its picture is half as wide as the one of the rock.
    let fringe = [([-9.0, LEVEL - 6.5, 5.5], [0.0, 0.515]), ([9.0, LEVEL - 6.5, 5.5], [0.5, 0.515]), ([-9.0, LEVEL + 0.1, 0.3], [0.0, 0.61]), ([9.0, LEVEL + 0.1, 0.3], [0.5, 0.61])];
    let fringe = super::flat::piece(arc_dir, DONOR_BLOCK_X_Y, FRINGE_X_Y.1, FRINGE_X_Y.0, &[fringe])?;
    for a in 0..3 {
        piece.low[a] = piece.low[a].min(fringe.low[a]);
        piece.high[a] = piece.high[a].max(fringe.high[a]);
    }
    piece.parts.extend(fringe.parts);
    piece.origin = wall_mark([0, 0]);
    Ok(piece)
}

/// The mark of a wall with these ends (see `mitred`).
fn wall_mark([left, right]: [i32; 2]) -> (usize, usize) {
    (NO_ORIGIN, WALL_MARKS + ((left + 1) * 3 + right + 1) as usize)
}

fn is_wall_mark((block, number): (usize, usize)) -> bool {
    block == NO_ORIGIN && (WALL_MARKS..WALL_MARKS + 9).contains(&number)
}

/// The straight wall with its ends cut at an angle, so that it meets the wall of the next side at a corner. An end is 0
/// (straight), 1 (longer: the corner goes out) or -1 (shorter: the corner goes in).
fn mitred(straight: &Portable, ends: [i32; 2]) -> Portable {
    let mut piece = straight.clone();
    let line = (straight.low[2] + straight.high[2]) / 2.0;
    let middle = (straight.low[0] + straight.high[0]) / 2.0;
    let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
    for part in &mut piece.parts {
        for vertex in part.vertices.chunks_exact_mut(part.stride) {
            let at = part.position_inside;
            let read = |a: usize| f32::from_le_bytes([vertex[at + 4 * a], vertex[at + 4 * a + 1], vertex[at + 4 * a + 2], vertex[at + 4 * a + 3]]);
            let mut position = [read(0), read(1), read(2)];
            // How far this vertex is from the side of the tile, towards the low ground.
            let out = position[2] - line + OUTWARD * LEVEL;
            let right = position[0] > middle;
            let end = ends[usize::from(right)] as f32;
            position[0] += if right { out * end } else { -out * end };
            vertex[at..at + 4].copy_from_slice(&position[0].to_le_bytes());
            for a in 0..3 {
                low[a] = low[a].min(position[a]);
                high[a] = high[a].max(position[a]);
            }
        }
    }
    (piece.low, piece.high, piece.origin) = (low, high, wall_mark(ends));
    piece
}

/// True when a group of vertices of a mesh is one wall of one tile and one level.
pub(super) fn is_wall(material: &str, (low, high): ([f32; 3], [f32; 3])) -> bool {
    let (x, z) = (high[0] - low[0], high[2] - low[2]);
    let sized = |depth: std::ops::Range<f32>, height: f32| (17.0..46.0).contains(&x.max(z)) && depth.contains(&x.min(z)) && (high[1] - low[1] - height).abs() < 1.0;
    // A saved wall of X and Y is two groups: the rock and the grass that hangs on it.
    material == self::material() && sized(10.0..16.0, LEVEL) || material == FRINGE_X_Y.0 && sized(4.0..7.0, 6.6)
}

/// True when an object is flat and its surface, seen from above, is the one of a whole tile at least.
fn covers_a_tile(object: &Portable) -> bool {
    let area: f32 = object
        .parts
        .iter()
        .map(|part| {
            let read = |v: u32, a: usize| {
                let at = v as usize * part.stride + part.position_inside + 4 * a;
                part.vertices.get(at..at + 4).map_or(0.0, |b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            };
            let surface = |t: &[u32]| ((read(t[1], 0) - read(t[0], 0)) * (read(t[2], 2) - read(t[0], 2)) - (read(t[2], 0) - read(t[0], 0)) * (read(t[1], 2) - read(t[0], 2))).abs() / 2.0;
            part.indices.chunks_exact(3).map(surface).sum::<f32>()
        })
        .sum();
    // And it is flat: a slope put at a level would leave a slit beside its neighbours.
    area > 0.98 * LEVEL * LEVEL && object.high[1] - object.low[1] < 0.5
}

/// A side between two tiles: the tile before it, and the step to the tile after it (east or south).
pub(super) type Side = ((usize, usize), (usize, usize));

fn sides_around(cells: &HashSet<(usize, usize)>, (width, height): (usize, usize)) -> BTreeSet<Side> {
    let mut sides = BTreeSet::new();
    for &(c, r) in cells {
        for (first, step) in [((c.wrapping_sub(1), r), (1, 0)), ((c, r), (1, 0)), ((c, r.wrapping_sub(1)), (0, 1)), ((c, r), (0, 1))] {
            if first.0 < width && first.1 < height && first.0 + step.0 < width && first.1 + step.1 < height {
                sides.insert((first, step));
            }
        }
    }
    sides
}

/// The place of the middle of a side, in tiles.
pub(super) fn middle(((c, r), (dx, dz)): Side) -> (f32, f32) {
    (c as f32 + if dx == 1 { 1.0 } else { 0.5 }, r as f32 + if dz == 1 { 1.0 } else { 0.5 })
}

/// The walls of a side: the way to the low tile (x and z) and the levels that they cover.
fn walls_of(side: Side, levels: &[i32], width: usize) -> Option<((i32, i32), std::ops::Range<i32>)> {
    let ((c, r), (dx, dz)) = side;
    let (first, second) = (levels[r * width + c], levels[(r + dz) * width + c + dx]);
    let step = (dx as i32, dz as i32);
    match first.cmp(&second) {
        std::cmp::Ordering::Greater => Some((step, second..first)),
        std::cmp::Ordering::Less => Some(((-step.0, -step.1), first..second)),
        std::cmp::Ordering::Equal => None,
    }
}

/// How the two ends of the wall of one level are cut (left then right, seen from the low tile).
fn ends_of(side: Side, out: (i32, i32), level: i32, levels: &[i32], (width, height): (usize, usize)) -> [i32; 2] {
    let ((c, r), (dx, dz)) = side;
    // The low tile of the side, then the high one.
    let first = (c as i32, r as i32);
    let second = (first.0 + dx as i32, first.1 + dz as i32);
    let (low, high) = if out == (dx as i32, dz as i32) { (second, first) } else { (first, second) };
    // The way to the right along the wall.
    let along = (out.1, -out.0);
    let up = |(c, r): (i32, i32)| (c >= 0 && r >= 0 && (c as usize) < width && (r as usize) < height).then(|| levels[r as usize * width + c as usize] > level);
    [-1, 1].map(|way| {
        let step = |(c, r): (i32, i32)| (c + way * along.0, r + way * along.1);
        match (up(step(low)), up(step(high))) {
            (Some(true), _) => -1,
            (Some(false), Some(false)) => 1,
            _ => 0,
        }
    })
}

impl Editor {
    /// The level of each tile, row after row, from the height of the ground in its middle.
    pub fn tile_levels(&self) -> Vec<i32> {
        let (width, height) = self.grid;
        let mut top: Vec<Option<f32>> = vec![None; width * height];
        for (mesh, (part, m)) in self.built.meshes.iter().enumerate() {
            if *part != 1 {
                continue;
            }
            // The paths of X and Y are small meshes, which the editor cuts into objects: they are ground too.
            let path = is_path_x_y(&m.material);
            let is_ground = |v: usize| {
                path || self.owner[mesh].get(v).copied().flatten().map_or_else(|| self.built_origin[mesh].is_some_and(|o| !self.selectable[o]), |i| self.instances[i].replaces.is_some())
            };
            for t in m.indices.chunks_exact(3) {
                if !t.iter().all(|&k| is_ground(k as usize)) {
                    continue;
                }
                let (Some(a), Some(b), Some(c)) = (m.positions.get(t[0] as usize), m.positions.get(t[1] as usize), m.positions.get(t[2] as usize)) else { continue };
                let area = (b[0] - a[0]) * (c[2] - a[2]) - (c[0] - a[0]) * (b[2] - a[2]);
                if area.abs() < 1.0e-3 {
                    continue;
                }
                // The tiles whose middle is inside the box of the triangle.
                let tile = |v: f32| (v + 360.0) / 18.0 - 0.5;
                let range = |axis: usize, count: usize| {
                    let low = tile(a[axis].min(b[axis]).min(c[axis])).ceil().max(0.0) as usize;
                    let high = tile(a[axis].max(b[axis]).max(c[axis])).floor().min(count as f32 - 1.0);
                    low..if high < 0.0 { 0 } else { high as usize + 1 }
                };
                for row in range(2, height) {
                    for column in range(0, width) {
                        let (x, z) = (-360.0 + 18.0 * (column as f32 + 0.5), -360.0 + 18.0 * (row as f32 + 0.5));
                        let u = ((x - a[0]) * (c[2] - a[2]) - (c[0] - a[0]) * (z - a[2])) / area;
                        let v = ((b[0] - a[0]) * (z - a[2]) - (x - a[0]) * (b[2] - a[2])) / area;
                        if u >= -0.001 && v >= -0.001 && u + v <= 1.001 {
                            let y = a[1] + u * (b[1] - a[1]) + v * (c[1] - a[1]);
                            let cell = &mut top[row * width + column];
                            *cell = Some(cell.map_or(y, |old| old.max(y)));
                        }
                    }
                }
            }
        }
        top.into_iter().map(|y| y.map_or(0, |y| ((y - ground_zero()) / LEVEL).round() as i32)).collect()
    }

    /// Puts the ground of some tiles at a level, with what stands on them, and makes the walls around them again. The tile
    /// of each place stays the same; a place without a tile of its own takes `fallback`. Returns the number of tiles that
    /// moved.
    pub fn set_level(&mut self, wall: &Portable, cells: &HashSet<(usize, usize)>, level: i32, fallback: Option<&Portable>) -> Result<usize, String> {
        let (width, height) = self.grid;
        let cells: HashSet<(usize, usize)> = cells.iter().copied().filter(|&(c, r)| c < width && r < height).collect();
        let mut levels = self.tile_levels();
        let before = levels.clone();

        // What each tile of the ground is made of. Only the tiles that cover their whole square are kept: a part of a tile
        // would leave a hole once it is not at the height of the ground around.
        let mut tiles: std::collections::HashMap<(usize, usize), Portable> = Default::default();
        for object in self.tile_objects(false) {
            let tile = |low: f32, high: f32| (((low + high) / 2.0 + 360.0) / 18.0).floor() as usize;
            let cell = (tile(object.low[0], object.high[0]), tile(object.low[2], object.high[2]));
            let whole = self.original.portable((NO_ORIGIN, 0), &object.parts, object.low, object.high)?;
            if covers_a_tile(&whole) {
                tiles.insert(cell, whole);
            }
        }
        for i in self.instances.iter().filter(|i| !i.deleted) {
            if let (Some(cell), Some(object)) = (i.replaces, &self.clusters[i.cluster].foreign) {
                if covers_a_tile(object) {
                    tiles.insert(cell, object.clone());
                }
            }
        }

        // The objects that stand on these tiles (not the walls: they are made again).
        let middles: Vec<(f32, f32, bool)> = self
            .clusters
            .iter()
            .map(|c| {
                let wall = c.foreign.as_ref().map_or_else(|| matches!(c.parts.as_slice(), [(mesh, _)] if is_wall(&self.original.meshes[*mesh].1.material, (c.low, c.high))), |o| is_wall_mark(o.origin));
                ((c.low[0] + c.high[0]) / 2.0, (c.low[2] + c.high[2]) / 2.0, wall)
            })
            .collect();
        let stairs: Vec<bool> = (0..self.clusters.len()).map(|c| self.cluster_is_stair(c)).collect();
        // The floors and the water are not things that stand on one tile.
        let layers: Vec<bool> = (0..self.clusters.len()).map(|c| self.cluster_is_soft(c)).collect();
        let paths: Vec<bool> = self.clusters.iter().map(|c| c.parts.iter().any(|&(mesh, _)| is_path_x_y(&self.original.meshes[mesh].1.material))).collect();
        let grassy: Vec<bool> = self.clusters.iter().map(|c| c.parts.iter().any(|&(mesh, _)| self.original.meshes[mesh].0 == GRASS_PART)).collect();
        self.change(|v| {
            for i in v.iter_mut().filter(|i| !i.deleted && i.replaces.is_none()) {
                let (x, z, wall) = middles[i.cluster];
                let tile = |v: f32| ((v + 360.0) / 18.0).floor();
                let (column, row) = (tile(x + i.offset[0]), tile(z + i.offset[2]));
                let cell = (column.max(0.0) as usize, row.max(0.0) as usize);
                if !wall && !layers[i.cluster] && !stairs[i.cluster] && !grassy[i.cluster] && !paths[i.cluster] && column >= 0.0 && row >= 0.0 && cells.contains(&cell) {
                    i.offset[1] += (level - before[cell.1 * width + cell.0]) as f32 * LEVEL;
                }
            }
        })?;

        // The ground of X and Y is not made of tiles: the tile that goes up is cut out of the grass. The other meshes
        // of the ground do not do: under a path there is only the bottom of the water.
        let grass: Vec<usize> = if gen6_core::game::Game::current().is_x_y() {
            (0..self.original.meshes.len())
                .filter(|&m| {
                    let (part, mesh) = &self.original.meshes[m];
                    *part == 1 && !self.selectable[m] && mesh.texture.contains("kusa")
                })
                .collect()
        } else {
            Vec::new()
        };
        let mut moved = 0;
        let mut ordered: Vec<(usize, usize)> = cells.iter().copied().collect();
        ordered.sort_unstable();
        for (column, row) in ordered {
            if before[row * width + column] == level {
                continue;
            }
            // A place without a whole tile takes the chosen one, else the one of the nearest place that has one.
            let nearest = || tiles.iter().min_by_key(|((c, r), _)| (c.abs_diff(column) + r.abs_diff(row), *r, *c)).map(|(_, tile)| tile);
            let own = (!grass.is_empty()).then(|| self.grass_tile(&grass, column, row)).flatten();
            let Some(tile) = own.as_ref().or_else(|| tiles.get(&(column, row))).or(fallback).or_else(nearest) else { continue };
            self.stamp_tile(tile.clone(), column, row, Some(level as f32 * LEVEL + ground_zero()))?;
            levels[row * width + column] = level;
            moved += 1;
        }
        self.redraw_walls(wall, &levels, &cells)?;
        Ok(moved)
    }

    /// A whole tile of grass for the place (column, row): the one of the place, else the one of the nearest place that
    /// is all grass.
    fn grass_tile(&self, grass: &[usize], column: usize, row: usize) -> Option<Portable> {
        let (width, height) = self.grid;
        let mut places: Vec<(usize, usize)> = (column.saturating_sub(6)..(column + 7).min(width)).flat_map(|c| (row.saturating_sub(6)..(row + 7).min(height)).map(move |r| (c, r))).collect();
        places.sort_by_key(|&(c, r)| (c.abs_diff(column) + r.abs_diff(row), r, c));
        places.into_iter().find_map(|(c, r)| self.original.ground_tile(grass, c, r))
    }

    /// Makes again the walls of the sides of some tiles, and blocks the low tiles at their feet.
    pub(super) fn redraw_walls(&mut self, piece: &Portable, levels: &[i32], cells: &HashSet<(usize, usize)>) -> Result<(), String> {
        // A corner also changes the ends of the walls next to the tiles that moved.
        let cells: HashSet<(usize, usize)> = cells.iter().flat_map(|&(c, r)| (0..9).map(move |i| ((c + i % 3).wrapping_sub(1), (r + i / 3).wrapping_sub(1)))).filter(|&(c, r)| c < self.grid.0 && r < self.grid.1).collect();
        let cells = &cells;
        let (width, _) = self.grid;
        let wanted = sides_around(cells, self.grid);
        // The sides that have stairs get no wall.
        let stairs = self.keep_stairs(levels, &wanted)?;
        // The cluster of the walls with some ends; it is made when it is needed.
        let cluster_of = |editor: &mut Self, ends: [i32; 2]| {
            let mark = wall_mark(ends);
            editor.clusters.iter().position(|c| c.foreign.as_ref().is_some_and(|o| o.origin == mark)).unwrap_or_else(|| {
                let wall = mitred(piece, ends);
                editor.clusters.push(Cluster { parts: Vec::new(), low: wall.low, high: wall.high, foreign: Some(wall) });
                editor.clusters.len() - 1
            })
        };
        // The straight one is always there: it says that this block has walls of this tool.
        cluster_of(self, [0, 0]);
        let center = [(piece.low[0] + piece.high[0]) / 2.0, (piece.low[2] + piece.high[2]) / 2.0];
        // The low tiles of the walls that go away: they are free again unless a new wall comes.
        let mut freed: BTreeSet<(usize, usize)> = Default::default();
        let mut added = Vec::new();
        let mut blocked: BTreeSet<(usize, usize)> = Default::default();
        for &side in &wanted {
            if stairs.iter().any(|&(taken, _)| taken == side) {
                continue;
            }
            let Some((out, range)) = walls_of(side, levels, width) else { continue };
            let (mx, mz) = middle(side);
            let (x, z) = (mx + out.0 as f32 * OUTWARD, mz + out.1 as f32 * OUTWARD);
            let yaw = match out {
                (0, 1) => 0.0,
                (0, _) => std::f32::consts::PI,
                (1, _) => -std::f32::consts::FRAC_PI_2,
                _ => std::f32::consts::FRAC_PI_2,
            };
            for step in range {
                let cluster = cluster_of(self, ends_of(side, out, step, levels, self.grid));
                // A wall turns around the middle of its box, which a cut end moves.
                let moved = (self.clusters[cluster].low[0] + self.clusters[cluster].high[0]) / 2.0 - center[0];
                let offset = [
                    -360.0 + 18.0 * x - center[0] + moved * (out.1 as f32 - 1.0),
                    step as f32 * LEVEL + ground_zero() - piece.low[1],
                    -360.0 + 18.0 * z - center[1] - moved * out.0 as f32,
                ];
                added.push(Instance { cluster, offset, yaw, scale: crate::edit::ONE, copy: true, deleted: false, only: None, replaces: None });
            }
            blocked.insert(((mx + out.0 as f32 * 0.5).floor() as usize, (mz + out.1 as f32 * 0.5).floor() as usize));
        }
        // The walls that can go: the ones of this tool, and the ones that are in the block.
        let middles: Vec<Option<[f32; 2]>> = self
            .clusters
            .iter()
            .map(|c| {
                let wall = match &c.foreign {
                    Some(object) => is_wall_mark(object.origin),
                    None => matches!(c.parts.as_slice(), [(mesh, _)] if is_wall(&self.original.meshes[*mesh].1.material, (c.low, c.high))),
                };
                wall.then(|| [(c.low[0] + c.high[0]) / 2.0, (c.low[2] + c.high[2]) / 2.0])
            })
            .collect();
        self.change(|v| {
            for i in v.iter_mut().filter(|i| !i.deleted) {
                let Some(center) = middles.get(i.cluster).copied().flatten() else { continue };
                let (x, z) = ((center[0] + i.offset[0] + 360.0) / 18.0, (center[1] + i.offset[2] + 360.0) / 18.0);
                for &side in &wanted {
                    let (mx, mz) = middle(side);
                    let ((_, _), (dx, _)) = side;
                    let (across, along) = if dx == 1 { (x - mx, z - mz) } else { (z - mz, x - mx) };
                    if across.abs() < 0.48 && along.abs() < 0.45 {
                        i.deleted = true;
                        let (ox, oz) = if dx == 1 { (across.signum(), 0.0) } else { (0.0, across.signum()) };
                        freed.insert(((mx + ox * 0.5).floor() as usize, (mz + oz * 0.5).floor() as usize));
                    }
                }
            }
            v.extend(added);
        })?;
        let plain = self.tiles.iter().copied().filter(|&v| v >> 24 == 0).max_by_key(|&v| self.tiles.iter().filter(|&&w| w == v).count()).unwrap_or(0x20);
        for &(column, row) in freed.difference(&blocked) {
            if self.tiles.get(row * width + column).is_some_and(|&v| v == BLOCKED) {
                self.paint(column, row, 1, plain);
            }
        }
        for &(column, row) in &blocked {
            self.paint(column, row, 1, BLOCKED);
        }
        // The tile of stairs stays free, also when another side of it has a wall.
        for (_, (column, row)) in stairs {
            if self.tiles.get(row * width + column).is_some_and(|&v| v == BLOCKED) {
                self.paint(column, row, 1, plain);
            }
        }
        Ok(())
    }

    /// True when the walls of cliffs of this tool are in the block: the collision model then follows the ground.
    pub(super) fn has_walls(&self) -> bool {
        self.clusters.iter().any(|c| c.foreign.as_ref().is_some_and(|o| is_wall_mark(o.origin)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walls_stand_where_two_levels_meet() {
        // One tile at level 2 in the middle of 3 x 3.
        let levels: Vec<i32> = (0..9).map(|i| if i == 4 { 2 } else { 0 }).collect();
        let walls: Vec<_> = sides_around(&[(1, 1)].into_iter().collect(), (3, 3)).into_iter().filter_map(|s| walls_of(s, &levels, 3)).collect();
        let mut ways: Vec<(i32, i32)> = walls.iter().map(|(out, _)| *out).collect();
        ways.sort_unstable();
        assert_eq!(ways, vec![(-1, 0), (0, -1), (0, 1), (1, 0)]);
        assert!(walls.iter().all(|(_, range)| *range == (0..2)));
    }

    /// With the dump: a square of tiles goes up one level with a wall on each of its sides, and comes down again.
    #[test]
    fn a_square_goes_up_and_down() {
        let Ok(dir) = std::env::var("GEN6_DUMP") else { return };
        // The dump tells the game, and so the numbers of the archives.
        gen6_core::Dump::open(&dir).unwrap();
        let wall = wall_piece(&dir).unwrap();
        assert!(is_wall(material(), (wall.low, wall.high)), "{:?} {:?}", wall.low, wall.high);
        let mut editor = Editor::new_from_game(&dir, 4).unwrap();
        let (width, _) = editor.grid;
        // Flat ground: the path of Oldale Town that comes from the west (level 0), or its place in X and Y (level 1).
        // Where the square is: its first column and its first row (X and Y have their flat ground elsewhere).
        let (column, row) = if gen6_core::game::Game::current().is_x_y() { (21, 31) } else { (6, 19) };
        let cells: HashSet<(usize, usize)> = (column..column + 3).flat_map(|c| (row..row + 3).map(move |r| (c, r))).collect();
        let tiles = editor.tiles.clone();
        let low = editor.tile_levels()[(row + 1) * width + column + 1];
        let walls = |e: &Editor| e.instances.iter().filter(|i| !i.deleted && e.clusters[i.cluster].foreign.as_ref().is_some_and(|o| is_wall_mark(o.origin))).count();

        assert_eq!(editor.grouped(|e| e.set_level(&wall, &cells, low + 1, None).map(|n| assert_eq!(n, 9))), Ok(()));
        let levels = editor.tile_levels();
        assert!(cells.iter().all(|&(c, r)| levels[r * width + c] == low + 1));
        assert_eq!(walls(&editor), 12);
        assert_eq!(editor.tiles[(row + 1) * width + column - 1], BLOCKED);

        editor.grouped(|e| e.set_level(&wall, &cells, low, None).map(|_| ())).unwrap();
        assert_eq!(walls(&editor), 0);
        assert_eq!(editor.tiles[(row + 1) * width + column - 1] >> 24, tiles[(row + 1) * width + column - 1] >> 24);
    }
}
