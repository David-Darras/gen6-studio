//! Stairs against a cliff of one level: they take the place of the wall of one side, and the player walks up on a ramp of
//! the collision model.

use std::collections::{BTreeSet, HashSet};

use super::cliff::{ground_zero, Side, LEVEL};
use super::{Cluster, Editor, Instance};
use crate::edit::{Portable, NO_ORIGIN};

/// What marks the object of the stairs among the objects of a block.
const STAIR_MARK: (usize, usize) = (NO_ORIGIN, 30);
/// The block where the steps of Omega Ruby and Alpha Sapphire are taken.
const DONOR_BLOCK: usize = 14;
/// A block of X and Y that has stairs.
const DONOR_BLOCK_X_Y: usize = 33;
/// The steps of one level in X and Y.
const STEPS_X_Y: usize = 5;
/// The material of X and Y that the tool copies under a name of its own.
const DONOR_MATERIAL_X_Y: &str = "kaidan01";
/// The material of the steps.
fn material() -> &'static str {
    if gen6_core::game::Game::current().is_x_y() {
        "gen6_steps"
    } else {
        "chip_steps01a"
    }
}
/// The picture of the steps.
pub fn stair_picture() -> &'static str {
    if gen6_core::game::Game::current().is_x_y() {
        "kaidan01"
    } else {
        "chip_steps01"
    }
}
/// How far the stairs go from the side into the low tile, in tiles: three risers and two treads of half of this.
const RUN: f32 = 2.0 / 3.0;

/// The stairs of one side of a tile, one level high and one tile wide: their low side is towards +z.
pub fn stair_piece(arc_dir: &str) -> Result<Portable, String> {
    if gen6_core::game::Game::current().is_x_y() {
        return stair_piece_x_y(arc_dir);
    }
    let donor = Editor::new_from_game(arc_dir, DONOR_BLOCK)?;
    let missing = || "the steps of the stairs are not in their block of the game".to_string();
    let (index, mesh) = donor.original.meshes.iter().enumerate().find(|(_, (_, m))| m.material == material()).map(|(i, (_, m))| (i, m)).ok_or_else(missing)?;
    // A vertex of the lowest step of a stairway of the game: three tiles wide, from x 22 to 25.
    let corner = |x: f32, y: f32, z: f32| {
        (0..mesh.positions.len()).find(|&k| {
            let p = mesh.positions[k];
            (p[0] / 18.0 + 20.0 - x).abs() < 0.01 && (p[1] - y).abs() < 0.1 && (p[2] / 18.0 + 20.0 - z).abs() < 0.01
        })
    };
    // The riser (the face of a step) and its tread (its top), each as bottom left, bottom right, top left, top right.
    let riser = [(22.0, -18.0, 17.67), (25.0, -18.0, 17.67), (22.0, -12.0, 17.67), (25.0, -12.0, 17.67)];
    let tread = [(22.0, -12.0, 17.67), (25.0, -12.0, 17.67), (22.0, -12.0, 17.33), (25.0, -12.0, 17.33)];

    let mut piece: Option<Portable> = None;
    let mut vertices = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
    let (step, rise) = (RUN / 2.0 * 18.0, LEVEL / 3.0);
    // Three risers and two treads: the third tread is the ground of the high tile.
    let quads = [(riser, 0), (tread, 0), (riser, 1), (tread, 1), (riser, 2)];
    for (number, (corners, floor)) in quads.into_iter().enumerate() {
        let is_tread = number % 2 == 1;
        let first = (number * 4) as u32;
        for (at, (x, y, z)) in corners.into_iter().enumerate() {
            let k = corner(x, y, z).ok_or_else(missing)?;
            let one = donor.original.portable((NO_ORIGIN, 0), &[(index, vec![k])], [0.0; 3], [0.0; 3])?;
            let mut bytes = one.parts[0].vertices.clone();
            let (right, upper) = (at % 2 == 1, at >= 2);
            let position = [
                if right { 9.0 } else { -9.0 },
                (floor + usize::from(is_tread || upper)) as f32 * rise,
                // The top riser is on the side (z = 0), the lowest one the farthest; a tread goes back towards the side.
                (2 - floor) as f32 * step - if is_tread && upper { step } else { 0.0 },
            ];
            let inside = one.parts[0].position_inside;
            for a in 0..3 {
                bytes[inside + 4 * a..inside + 4 * a + 4].copy_from_slice(&position[a].to_le_bytes());
                low[a] = low[a].min(position[a]);
                high[a] = high[a].max(position[a]);
            }
            // The picture is for three tiles: one tile takes a third of it.
            if right {
                let left = mesh.uvs[corner(22.0, y, z).ok_or_else(missing)?][0];
                let old = mesh.uvs[k][0];
                if let Some(u) = bytes.windows(4).position(|w| w == old.to_le_bytes()) {
                    bytes[u..u + 4].copy_from_slice(&(left + (old - left) / 3.0).to_le_bytes());
                }
            }
            vertices.extend(bytes);
            piece.get_or_insert(one);
        }
        indices.extend([0, 1, 3, 0, 3, 2].map(|i| first + i));
        // A triangle without a surface ties the face to the one before it: the stairs are then one object.
        if number > 0 {
            indices.extend([first - 1, first - 1, first]);
        }
    }
    let mut piece = piece.ok_or_else(missing)?;
    piece.parts[0].vertices = vertices;
    piece.parts[0].indices = indices;
    (piece.low, piece.high, piece.origin) = (low, high, STAIR_MARK);
    Ok(piece)
}

/// The stairs of X and Y: their steps are lower than the ones of Omega Ruby and Alpha Sapphire. The bottom quarter of the
/// picture is the riser, the quarter above it the tread.
fn stair_piece_x_y(arc_dir: &str) -> Result<Portable, String> {
    let (rise, depth) = (LEVEL / STEPS_X_Y as f32, RUN * LEVEL / (STEPS_X_Y - 1) as f32);
    let face = |low: (f32, f32, f32), high: (f32, f32, f32)| {
        [([-9.0, low.0, low.1], [0.0, low.2]), ([9.0, low.0, low.1], [1.0, low.2]), ([-9.0, high.0, high.1], [0.0, high.2]), ([9.0, high.0, high.1], [1.0, high.2])]
    };
    let mut faces = Vec::new();
    for step in 0..STEPS_X_Y {
        // The top riser is on the side (z = 0), the lowest one the farthest.
        let z = (STEPS_X_Y - 1 - step) as f32 * depth;
        let top = (step + 1) as f32 * rise;
        faces.push(face((step as f32 * rise, z, 0.0), (top, z, 0.25)));
        // The last tread is the ground of the high tile.
        if step + 1 < STEPS_X_Y {
            faces.push(face((top, z, 0.25), (top, z - depth, 0.5)));
            // The two sides under the tread: without them, one sees inside the ground of the high tile. They reach the
            // slope of the cliff next to them.
            for (x, left, right) in [(9.0, z, z - depth), (-9.0, z - depth, z)] {
                let [low, high] = [left, right].map(|z| top.max(super::cliff::slope_x_y(z)));
                faces.push([([x, 0.0, left], [0.0, 0.0]), ([x, 0.0, right], [0.3, 0.0]), ([x, low, left], [0.0, 0.25 * low / LEVEL]), ([x, high, right], [0.3, 0.25 * high / LEVEL])]);
            }
        }
    }
    let mut piece = super::flat::piece(arc_dir, DONOR_BLOCK_X_Y, DONOR_MATERIAL_X_Y, material(), &faces)?;
    piece.origin = STAIR_MARK;
    Ok(piece)
}

/// True when a group of vertices of a mesh is the stairs of one tile.
pub(super) fn is_stair(material: &str, (low, high): ([f32; 3], [f32; 3])) -> bool {
    let (x, z) = (high[0] - low[0], high[2] - low[2]);
    material == self::material() && (x.max(z) - 18.0).abs() < 0.5 && (x.min(z) - RUN * 18.0).abs() < 0.5 && (high[1] - low[1] - LEVEL).abs() < 0.5
}

/// The stairs of one side: where they are.
pub(super) struct Stair {
    /// The number of the instance.
    pub(super) instance: usize,
    pub(super) side: Side,
    /// The way from the side to the low tile (x and z).
    pub(super) out: (i32, i32),
    /// The level of the low tile.
    pub(super) level: i32,
}

impl Stair {
    /// The low tile: the one that the stairs are on.
    pub(super) fn tile(&self) -> (usize, usize) {
        let (x, z) = super::cliff::middle(self.side);
        ((x + self.out.0 as f32 * 0.5).floor() as usize, (z + self.out.1 as f32 * 0.5).floor() as usize)
    }

    /// The faces that one walks on in the low tile: the ramp, then the flat rest of the tile.
    pub(super) fn ground(&self) -> [[[f32; 3]; 3]; 4] {
        let (mx, mz) = super::cliff::middle(self.side);
        let (out, along) = ((self.out.0 as f32, self.out.1 as f32), (self.out.1 as f32, -self.out.0 as f32));
        let point = |across: f32, side: f32, level: i32| [-360.0 + 18.0 * (mx + out.0 * across + along.0 * side), level as f32 * LEVEL + ground_zero(), -360.0 + 18.0 * (mz + out.1 * across + along.1 * side)];
        let quad = |from: f32, from_level: i32, to: f32, to_level: i32| {
            let (a, b, c, d) = (point(from, -0.5, from_level), point(to, -0.5, to_level), point(to, 0.5, to_level), point(from, 0.5, from_level));
            [[a, b, c], [a, c, d]]
        };
        let [first, second] = quad(0.0, self.level + 1, RUN, self.level);
        let [third, fourth] = quad(RUN, self.level, 1.0, self.level);
        [first, second, third, fourth]
    }
}

impl Editor {
    /// True when a cluster of the block is stairs (of this tool, or saved in the block before).
    pub(super) fn cluster_is_stair(&self, cluster: usize) -> bool {
        let c = &self.clusters[cluster];
        match &c.foreign {
            Some(object) => object.origin == STAIR_MARK,
            None => matches!(c.parts.as_slice(), [(mesh, _)] if is_stair(&self.original.meshes[*mesh].1.material, (c.low, c.high))),
        }
    }

    /// The stairs that are in the block now.
    pub(super) fn stairs(&self) -> Vec<Stair> {
        let mut found = Vec::new();
        for (instance, i) in self.instances.iter().enumerate().filter(|(_, i)| !i.deleted) {
            if !self.cluster_is_stair(i.cluster) {
                continue;
            }
            let c = &self.clusters[i.cluster];
            // The way down: of this tool, from the turn; saved, from where the highest vertices are.
            let out = if c.foreign.is_some() {
                ((-i.yaw.sin()).round() as i32, i.yaw.cos().round() as i32)
            } else {
                let [(mesh, vertices)] = c.parts.as_slice() else { continue };
                let (mut x, mut z) = (0.0, 0.0);
                for p in vertices.iter().map(|&v| self.original.meshes[*mesh].1.positions[v]).filter(|p| p[1] > c.high[1] - 0.1) {
                    x += (c.low[0] + c.high[0]) / 2.0 - p[0];
                    z += (c.low[2] + c.high[2]) / 2.0 - p[2];
                }
                if x.abs() > z.abs() {
                    (x.signum() as i32, 0)
                } else {
                    (0, z.signum() as i32)
                }
            };
            // The middle of the side, in tiles.
            let x = ((c.low[0] + c.high[0]) / 2.0 + i.offset[0] + 360.0) / 18.0 - out.0 as f32 * RUN / 2.0;
            let z = ((c.low[2] + c.high[2]) / 2.0 + i.offset[2] + 360.0) / 18.0 - out.1 as f32 * RUN / 2.0;
            let side = if out.0 != 0 {
                ((x.round() as usize).wrapping_sub(1), (z - 0.5).round() as usize)
            } else {
                ((x - 0.5).round() as usize, (z.round() as usize).wrapping_sub(1))
            };
            let step = if out.0 != 0 { (1, 0) } else { (0, 1) };
            if side.0.saturating_add(step.0) < self.grid.0 && side.1.saturating_add(step.1) < self.grid.1 {
                found.push(Stair { instance, side: (side, step), out, level: ((c.low[1] + i.offset[1] - ground_zero()) / LEVEL).round() as i32 });
            }
        }
        found
    }

    /// Puts stairs against the cliff of a side, or takes them away when they are there. The two tiles of the side are one
    /// level apart. Returns true when stairs were put.
    pub fn toggle_stairs(&mut self, stairs: &Portable, wall: &Portable, tile: (usize, usize), other: (usize, usize)) -> Result<bool, String> {
        let (width, height) = self.grid;
        if tile.0.max(other.0) >= width || tile.1.max(other.1) >= height || tile.0.abs_diff(other.0) + tile.1.abs_diff(other.1) != 1 {
            return Err("the stairs go between two tiles of the block that touch".into());
        }
        let first = (tile.0.min(other.0), tile.1.min(other.1));
        let side: Side = (first, (tile.0.abs_diff(other.0), tile.1.abs_diff(other.1)));
        let levels = self.tile_levels();
        let there: Vec<usize> = self.stairs().iter().filter(|s| s.side == side).map(|s| s.instance).collect();
        let put = there.is_empty();
        if put {
            let (a, b) = (levels[tile.1 * width + tile.0], levels[other.1 * width + other.0]);
            if a.abs_diff(b) != 1 {
                return Err("the stairs need a cliff of one level on this side".into());
            }
            let (low, high) = if a < b { (tile, other) } else { (other, tile) };
            let out = (low.0 as i32 - high.0 as i32, low.1 as i32 - high.1 as i32);
            let yaw = match out {
                (0, 1) => 0.0,
                (0, _) => std::f32::consts::PI,
                (1, _) => -std::f32::consts::FRAC_PI_2,
                _ => std::f32::consts::FRAC_PI_2,
            };
            let cluster = self.clusters.iter().position(|c| c.foreign.as_ref().is_some_and(|o| o.origin == STAIR_MARK)).unwrap_or_else(|| {
                self.clusters.push(Cluster { parts: Vec::new(), low: stairs.low, high: stairs.high, foreign: Some(stairs.clone()) });
                self.clusters.len() - 1
            });
            let (mx, mz) = super::cliff::middle(side);
            let (x, z) = (mx + out.0 as f32 * RUN / 2.0, mz + out.1 as f32 * RUN / 2.0);
            let offset = [
                -360.0 + 18.0 * x - (stairs.low[0] + stairs.high[0]) / 2.0,
                a.min(b) as f32 * LEVEL + ground_zero() - stairs.low[1],
                -360.0 + 18.0 * z - (stairs.low[2] + stairs.high[2]) / 2.0,
            ];
            self.change(|v| v.push(Instance { cluster, offset, yaw, scale: crate::edit::ONE, copy: true, deleted: false, only: None, replaces: None }))?;
        } else {
            self.change(|v| there.iter().for_each(|&i| v[i].deleted = true))?;
        }
        let cells: HashSet<(usize, usize)> = [tile, other].into_iter().collect();
        self.redraw_walls(wall, &levels, &cells)?;
        Ok(put)
    }

    /// Takes away the stairs of some sides that no longer have a cliff of one level, and returns the sides that keep
    /// stairs with their low tiles.
    pub(super) fn keep_stairs(&mut self, levels: &[i32], wanted: &BTreeSet<Side>) -> Result<Vec<(Side, (usize, usize))>, String> {
        let width = self.grid.0;
        let mut kept = Vec::new();
        let mut gone = Vec::new();
        for stair in self.stairs().into_iter().filter(|s| wanted.contains(&s.side)) {
            let ((c, r), (dx, dz)) = stair.side;
            let (first, second) = (levels[r * width + c], levels[(r + dz) * width + c + dx]);
            if first.abs_diff(second) == 1 && first.min(second) == stair.level {
                kept.push((stair.side, stair.tile()));
            } else {
                gone.push(stair.instance);
            }
        }
        if !gone.is_empty() {
            self.change(|v| gone.iter().for_each(|&i| v[i].deleted = true))?;
        }
        Ok(kept)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::wall_piece;

    /// With the dump: stairs take the place of a wall of a raised square, the player walks up, and lowering the square takes
    /// them away.
    #[test]
    fn stairs_go_up_a_cliff() {
        let Ok(dir) = std::env::var("GEN6_DUMP") else { return };
        // The dump tells the game, and so the numbers of the archives.
        gen6_core::Dump::open(&dir).unwrap();
        let (wall, steps) = (wall_piece(&dir).unwrap(), stair_piece(&dir).unwrap());
        assert!(is_stair(material(), (steps.low, steps.high)), "{:?} {:?}", steps.low, steps.high);
        let mut editor = Editor::new_from_game(&dir, 4).unwrap();
        let (width, _) = editor.grid;
        // Where the square is: its first column and its first row (X and Y have their flat ground elsewhere).
        let (column, row) = if gen6_core::game::Game::current().is_x_y() { (21, 31) } else { (6, 19) };
        let cells: HashSet<(usize, usize)> = (column..column + 3).flat_map(|c| (row..row + 3).map(move |r| (c, r))).collect();
        // The level of the ground before: 0, or 1 in X and Y.
        let low = editor.tile_levels()[(row + 1) * width + column + 1];
        editor.grouped(|e| e.set_level(&wall, &cells, low + 1, None).map(|_| ())).unwrap();

        // Against the south side of the square.
        assert_eq!(editor.grouped(|e| e.toggle_stairs(&steps, &wall, (column + 1, row + 3), (column + 1, row + 2)).map(|put| assert!(put))), Ok(()));
        let found = editor.stairs();
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].tile(), found[0].out, found[0].level), ((column + 1, row + 3), (0, 1), low));
        assert_eq!(editor.tiles[(row + 3) * width + column + 1] >> 24, 0);
        // The other sides of the square keep their walls.
        assert_eq!(editor.tiles[(row + 3) * width + column] >> 24, 1);

        // Once the block is saved and opened again, they are still stairs.
        let out = std::env::temp_dir().join(format!("gen6-stairs-{}", std::process::id()));
        let file = editor.export_as(out.to_str().unwrap(), 4).unwrap();
        let again = Editor::from_block(crate::edit::EditableBlock::from_file(&file, 4).unwrap(), &dir, false).unwrap();
        std::fs::remove_dir_all(&out).ok();
        let saved: Vec<_> = again.stairs().iter().map(|s| (s.tile(), s.out, s.level)).collect();
        assert_eq!(saved, vec![((column + 1, row + 3), (0, 1), low)]);

        editor.grouped(|e| e.set_level(&wall, &cells, low, None).map(|_| ())).unwrap();
        assert!(editor.stairs().is_empty());
    }
}
