//! The borders of a path: the strips that the game puts along the sides of the tiles where the path meets the grass.

use std::collections::{BTreeSet, HashSet};

use super::{Cluster, Editor, Instance};
use crate::edit::{Portable, NO_ORIGIN};

/// What marks the object of the border strips among the objects of a block.
const BORDER_MARK: (usize, usize) = (NO_ORIGIN, 4);
/// The block of Oldale Town, where the strip of Omega Ruby and Alpha Sapphire is taken.
const DONOR_BLOCK: usize = 4;
/// A block of X and Y that has the material of the sides of its paths.
const DONOR_BLOCK_X_Y: usize = 23;
/// The width of the strip that the tool makes for X and Y, in game units.
const WIDTH_X_Y: f32 = 7.2;
/// The material of X and Y that the tool copies under a name of its own.
const DONOR_MATERIAL_X_Y: &str = "r02_michi01b";
/// The material of the strip.
fn material() -> &'static str {
    if gen6_core::game::Game::current().is_x_y() {
        "gen6_edge"
    } else {
        "chip_grass_decolate"
    }
}
/// The picture of the strip.
pub fn border_picture() -> &'static str {
    if gen6_core::game::Game::current().is_x_y() {
        "r02_michi01b"
    } else {
        "101to_kotoki_tsunagi"
    }
}
/// A map whose tileset is tried first for the pictures of the tool (Oldale Town).
pub const BORDER_MAP: usize = 7;
/// How far from the side the middle of the strip is, in tiles, towards the path.
const INWARD: f32 = 0.025;

/// True when a group of vertices of a mesh is one strip of a border: one tile long and about half a tile wide.
pub(super) fn is_strip(material: &str, (low, high): ([f32; 3], [f32; 3])) -> bool {
    let (x, z) = (high[0] - low[0], high[2] - low[2]);
    material == self::material() && (x.max(z) - 18.0).abs() < 1.0 && (6.0..13.0).contains(&x.min(z))
}

/// The strip of one side of a tile, from the south side of the path that comes into Oldale Town from the west: the grass is
/// towards +z.
pub fn border_piece(arc_dir: &str) -> Result<Portable, String> {
    if gen6_core::game::Game::current().is_x_y() {
        // The side of a path of X and Y, laid flat: the grass side of the picture towards +z.
        let (half, side) = (9.0, WIDTH_X_Y / 2.0);
        let face = [([-half, 0.0, side], [0.0, 0.5]), ([half, 0.0, side], [1.0, 0.5]), ([-half, 0.0, -side], [0.0, 0.0]), ([half, 0.0, -side], [1.0, 0.0])];
        let mut piece = super::flat::piece(arc_dir, DONOR_BLOCK_X_Y, DONOR_MATERIAL_X_Y, material(), &[face])?;
        piece.origin = BORDER_MARK;
        return Ok(piece);
    }
    let donor = Editor::new_from_game(arc_dir, DONOR_BLOCK)?;
    for (index, (_, mesh)) in donor.original.meshes.iter().enumerate() {
        if mesh.material != material() {
            continue;
        }
        let inside = |k: usize| {
            mesh.positions.get(k).is_some_and(|p| {
                let (x, z) = (p[0] / 18.0 + 20.0, p[2] / 18.0 + 20.0);
                (-1.01..=0.01).contains(&x) && (22.6..=23.35).contains(&z) && p[1] < 1.0
            })
        };
        let vertices: BTreeSet<usize> = mesh.indices.chunks_exact(3).filter(|t| t.iter().all(|&k| inside(k as usize))).flatten().map(|&k| k as usize).collect();
        if vertices.is_empty() {
            continue;
        }
        let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
        for &k in &vertices {
            for a in 0..3 {
                low[a] = low[a].min(mesh.positions[k][a]);
                high[a] = high[a].max(mesh.positions[k][a]);
            }
        }
        let mut piece = donor.original.portable((NO_ORIGIN, 0), &[(index, vertices.into_iter().collect())], low, high)?;
        piece.origin = BORDER_MARK;
        return Ok(piece);
    }
    Err("the strip of the border is not in the block of Oldale Town".into())
}

/// A side of a tile, by its middle in half tiles.
type Side = (i32, i32);

fn sides((column, row): (usize, usize)) -> [Side; 4] {
    let (x, z) = (2 * column as i32 + 1, 2 * row as i32 + 1);
    [(x, z - 1), (x, z + 1), (x - 1, z), (x + 1, z)]
}

/// The way out of the path through a side (x and z), when one of its two tiles is of the path and the other is not. The
/// side of a block has no border: the path goes on in the next block.
fn way_out(side: Side, path: &[bool], (width, height): (usize, usize)) -> Option<(i32, i32)> {
    let (x, z) = side;
    // A side that goes from north to south has an even x.
    let step = if x % 2 == 0 { (1, 0) } else { (0, 1) };
    let first = ((x - step.0).div_euclid(2), (z - step.1).div_euclid(2));
    let second = (first.0 + step.0, first.1 + step.1);
    let at = |(c, r): (i32, i32)| (c >= 0 && r >= 0 && (c as usize) < width && (r as usize) < height).then(|| path[r as usize * width + c as usize]);
    match (at(first), at(second)) {
        (Some(true), Some(false)) => Some(step),
        (Some(false), Some(true)) => Some((-step.0, -step.1)),
        _ => None,
    }
}

impl Editor {
    /// Makes again the borders of the sides of some tiles. `path` says for each tile of the block if it is of the path, and
    /// `ground` gives the height at a place, in tiles. Returns the number of strips of these sides.
    pub fn redraw_borders(&mut self, piece: &Portable, path: &[bool], cells: &HashSet<(usize, usize)>, ground: impl Fn(f32, f32) -> f32) -> Result<usize, String> {
        let grid = self.grid;
        let wanted: BTreeSet<Side> = cells.iter().flat_map(|&c| sides(c)).collect();
        let found = self.clusters.iter().position(|c| c.foreign.as_ref().is_some_and(|o| o.origin == BORDER_MARK));
        let cluster = found.unwrap_or_else(|| {
            self.clusters.push(Cluster { parts: Vec::new(), low: piece.low, high: piece.high, foreign: Some(piece.clone()) });
            self.clusters.len() - 1
        });
        let (low, high) = (self.clusters[cluster].low, self.clusters[cluster].high);
        let center = [(low[0] + high[0]) / 2.0, (low[2] + high[2]) / 2.0];
        let strips: Vec<Instance> = wanted
            .iter()
            .filter_map(|&side| {
                let (out_x, out_z) = way_out(side, path, grid)?;
                let (x, z) = (side.0 as f32 / 2.0 - out_x as f32 * INWARD, side.1 as f32 / 2.0 - out_z as f32 * INWARD);
                let yaw = match (out_x, out_z) {
                    (0, 1) => 0.0,
                    (0, _) => std::f32::consts::PI,
                    (1, _) => -std::f32::consts::FRAC_PI_2,
                    _ => std::f32::consts::FRAC_PI_2,
                };
                let height = ground(side.0 as f32 / 2.0, side.1 as f32 / 2.0);
                // The strip lies a little above the ground, as in the game.
                let offset = [-360.0 + 18.0 * x - center[0], height + 0.2 - low[1], -360.0 + 18.0 * z - center[1]];
                Some(Instance { cluster, offset, yaw, scale: crate::edit::ONE, copy: true, deleted: false, only: None, replaces: None })
            })
            .collect();
        let count = strips.len();
        // The strips that can go: the ones of this tool, and the ones that were saved in the block before.
        let middles: Vec<Option<[f32; 2]>> = self
            .clusters
            .iter()
            .enumerate()
            .map(|(index, c)| {
                let saved = c.foreign.is_none() && matches!(c.parts.as_slice(), [(mesh, _)] if is_strip(&self.original.meshes[*mesh].1.material, (c.low, c.high)));
                (index == cluster || saved).then(|| [(c.low[0] + c.high[0]) / 2.0, (c.low[2] + c.high[2]) / 2.0])
            })
            .collect();
        self.change(|v| {
            for i in v.iter_mut() {
                let Some(center) = middles.get(i.cluster).copied().flatten() else { continue };
                let middle = |c: f32, o: f32| ((c + o + 360.0) / 9.0).round() as i32;
                if wanted.contains(&(middle(center[0], i.offset[0]), middle(center[1], i.offset[2]))) {
                    i.deleted = true;
                }
            }
            v.extend(strips);
        })?;
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::EditableBlock;

    #[test]
    fn a_border_goes_between_the_path_and_the_grass() {
        // One tile of path in the middle of 3 x 3.
        let path: Vec<bool> = (0..9).map(|i| i == 4).collect();
        let out: Vec<(i32, i32)> = sides((1, 1)).iter().filter_map(|&s| way_out(s, &path, (3, 3))).collect();
        assert_eq!(out, vec![(0, -1), (0, 1), (-1, 0), (1, 0)]);
        // The same sides seen from the tile of grass at the west give the same way out of the path.
        assert_eq!(way_out(sides((0, 1))[3], &path, (3, 3)), Some((-1, 0)));
        // No border between two tiles of path, nor at the side of the block.
        let all = vec![true; 9];
        assert!(sides((0, 0)).iter().all(|&s| way_out(s, &all, (3, 3)).is_none()));
    }

    /// With the dump: borders that were saved in a block go away when the path is erased after the block is opened again.
    #[test]
    fn a_saved_border_can_be_erased() {
        let Ok(dir) = std::env::var("GEN6_DUMP") else { return };
        // The dump tells the game, and so the numbers of the archives.
        gen6_core::Dump::open(&dir).unwrap();
        let strip = border_piece(&dir).unwrap();
        let mut editor = Editor::new_from_game(&dir, 4).unwrap();
        let (width, height) = editor.grid;
        let cells: HashSet<(usize, usize)> = [(10, 10), (11, 10), (12, 10)].into_iter().collect();
        let around: HashSet<(usize, usize)> = (9..14).flat_map(|c| (9..12).map(move |r| (c, r))).collect();
        let path: Vec<bool> = (0..width * height).map(|i| cells.contains(&(i % width, i / width))).collect();
        assert_eq!(editor.redraw_borders(&strip, &path, &around, |_, _| 5.0).unwrap(), 8);

        let out = std::env::temp_dir().join(format!("gen6-border-{}", std::process::id()));
        let file = editor.export_as(out.to_str().unwrap(), 4).unwrap();
        let saved = EditableBlock::from_file(&file, 4).unwrap();
        let mut again = Editor::from_block(saved, &dir, false).unwrap();
        let strips = |e: &Editor| {
            e.meshes().iter().filter(|(_, m)| m.material == material()).flat_map(|(_, m)| crate::edit::mesh_groups(m).into_iter().map(move |g| (m, g))).filter(|(m, g)| {
                let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
                for &k in g {
                    for a in 0..3 {
                        low[a] = low[a].min(m.positions[k][a]);
                        high[a] = high[a].max(m.positions[k][a]);
                    }
                }
                high[0] - low[0] > 1.0 && high[1] > 5.0 && is_strip(&m.material, (low, high))
            }).count()
        };
        let before = strips(&again);
        again.redraw_borders(&strip, &vec![false; width * height], &around, |_, _| 5.0).unwrap();
        let after = strips(&again);
        std::fs::remove_dir_all(&out).ok();
        assert_eq!((before, after), (8, 0));
    }

    /// With the dump: the strip is in the block of Oldale Town, one tile long and about half a tile wide.
    #[test]
    fn the_strip_is_taken_from_the_game() {
        let Ok(dir) = std::env::var("GEN6_DUMP") else { return };
        // The dump tells the game, and so the numbers of the archives.
        gen6_core::Dump::open(&dir).unwrap();
        let piece = border_piece(&dir).unwrap();
        let (length, width) = (piece.high[0] - piece.low[0], piece.high[2] - piece.low[2]);
        assert!((length - 18.0).abs() < 0.5 && width > 6.0 && width < 13.0, "{length} {width}");
    }
}
