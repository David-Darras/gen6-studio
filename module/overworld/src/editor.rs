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

//! The state of an editing session, without any drawing.
//!
//! An object (a tree, a house) is a cluster of groups of vertices of the
//! original block. An edit is a list of instances: each instance shows a
//! cluster, at an offset from its original place. The block that the game
//! reads is built again from the original block after each change, so what
//! the window shows is what the export writes.

mod border;
mod flat;
mod cliff;
mod floor;
mod soft;
mod stairs;
mod water;
pub use floor::{floors, Edge};
pub use water::{water_piece, water_pictures, water_value};
pub use soft::{soft_piece, soft_picture};
pub use stairs::{stair_piece, stair_picture};
pub use cliff::{fringe_picture, wall_piece, wall_picture};
pub use border::{border_piece, border_picture, BORDER_MAP};

mod patch;
pub use patch::Patch;

use std::path::Path;

use crate::bch::Mesh;
use crate::edit::{Pose, ONE, mesh_groups, Attributes, CopyRequest, EditableBlock, Portable, PortablePart, NO_ORIGIN};

/// A mesh is a mesh of objects, and not of ground, when no group of its
/// vertices is wider than this (in game units, seen from above).
const OBJECT_MAX_WIDTH: f32 = 160.0;
/// In a mesh, a group joins the object that is being built when its centre,
/// seen from above, is closer than this to the centre of the object.
const JOIN_DISTANCE: f32 = 40.0;
/// Pieces of two meshes (a crown and its trunk, a tree and its shadow) belong
/// to the same object when their centres, seen from above, are closer than
/// this.
const SAME_PLACE: f32 = 14.0;
/// The widest object that the tool builds from groups, seen from above.
const OBJECT_MAX_SIZE: f32 = 100.0;

use crate::catalog::PreviewPart;

/// An object that a catalogue shows (see `Editor::catalog_objects`).
pub struct CatalogObject {
    /// The number of a mesh and the vertices of the object in this mesh.
    pub parts: Vec<(usize, Vec<usize>)>,
    pub low: [f32; 3],
    pub high: [f32; 3],
}

/// An object of the original block.
pub struct Cluster {
    /// The number of a mesh and the vertices of the object in this mesh.
    pub parts: Vec<(usize, Vec<usize>)>,
    pub low: [f32; 3],
    pub high: [f32; 3],
    /// An object that was taken from another block (or from this one). Then
    /// `parts` is empty.
    pub foreign: Option<Portable>,
}

/// One object shown in the block. The first instances are the objects of the
/// original block, in the order of the clusters. A copy comes after them.
#[derive(Clone, PartialEq, Debug)]
pub struct Instance {
    pub cluster: usize,
    pub offset: [f32; 3],
    /// The turn around the vertical axis through the centre of the object
    /// (radians).
    pub yaw: f32,
    /// The size along each axis (1: as in the game).
    pub scale: [f32; 3],
    pub copy: bool,
    pub deleted: bool,
    /// Only the parts of the object that are in these meshes (numbers of the
    /// meshes of the original block). `None`: all the parts. A piece that has
    /// several meshes can be cut in two instances: one for some meshes, one
    /// for the others.
    pub only: Option<Vec<usize>>,
    /// A ground tile that was put in place of the tile (column, row): the
    /// triangles of the ground that were there are removed.
    pub replaces: Option<(usize, usize)>,
}

/// Where a 3D program left an object.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ObjectMove {
    /// The number of the object (the number of its instance).
    pub instance: usize,
    /// The centre of the box of its vertices now.
    pub centre: [f32; 3],
    /// How much it turned around the vertical axis (radians).
    pub turn: f32,
}

/// The least move (in game units) and the least turn (radians) that an import takes for a change.
const MOVE_LEAST: f32 = 0.01;
const TURN_LEAST: f32 = 0.001;

/// The size at the end of a line of a project: three numbers, or nothing.
fn scale_of<'a>(words: &mut impl Iterator<Item = &'a str>) -> [f32; 3] {
    std::array::from_fn(|_| words.next().and_then(|w| w.parse().ok()).unwrap_or(1.0))
}

/// The offset of an instance after a move. The vertices of the object are at `base + R(yaw) (vertex - base) + offset`, where `base` is
/// the centre of the original box (seen from above). The 3D program turned the object by `turn` around `centre` (the centre of the
/// box of its vertices), then put that centre at `target`. The new offset puts the vertices there when the yaw grows by `turn`.
fn moved_offset(base: [f32; 2], centre: [f32; 3], offset: [f32; 3], target: [f32; 3], turn: f32) -> [f32; 3] {
    let (sin, cos) = turn.sin_cos();
    let (x, z) = (base[0] - centre[0] + offset[0], base[1] - centre[2] + offset[2]);
    let (turned_x, turned_z) = (cos * x - sin * z, sin * x + cos * z);
    [centre[0] - base[0] + turned_x + target[0] - centre[0], offset[1] + target[1] - centre[1], centre[2] - base[1] + turned_z + target[2] - centre[2]]
}

/// What an undo brings back: the instances and the tiles.
type Snapshot = (Vec<Instance>, Vec<u32>);

/// The part of a block that holds the model of the tall grass.
pub const GRASS_PART: usize = 5;

/// The mark of a cluster that lifts one corner of the tiles of the ground (it holds nothing).
const RAISE_MARK: (usize, usize) = (crate::edit::NO_ORIGIN, 3);

/// The mark of a cluster that makes the ground flat (it holds nothing).
const FLATTEN_MARK: (usize, usize) = (crate::edit::NO_ORIGIN, 2);

/// The mark of a cluster that takes ledge models away (it holds nothing).
const LEDGE_ERASER: (usize, usize) = (crate::edit::NO_ORIGIN, 1);

/// The mark of a cluster that makes the grass of the ground plain (it holds nothing).
const PLAIN_MARK: (usize, usize) = (crate::edit::NO_ORIGIN, 4);

/// True when an object is made of tall grass only (or of nothing).
fn grass_only(object: &Portable) -> bool {
    object.parts.iter().all(|p| is_grass_material(&p.material))
}

/// True for the name of a mesh of the tall grass (`blc` and two digits).
pub(crate) fn is_grass_material(name: &str) -> bool {
    // Omega Ruby and Alpha Sapphire: "blc" and two numbers. X and Y also have names with one number.
    let numbers = if gen6_core::game::Game::current().is_x_y() { 1..=2 } else { 2..=2 };
    name.strip_prefix("blc").is_some_and(|rest| numbers.contains(&rest.len()) && rest.chars().all(|c| c.is_ascii_digit()))
}

pub struct Editor {
    original: EditableBlock,
    /// The folder of the archives, to read other blocks again.
    arc_dir: String,
    /// False when the block was a file that the tool wrote.
    from_archive: bool,
    /// The number of objects of the block itself. The objects that come
    /// from another block are after them.
    native: usize,
    pub clusters: Vec<Cluster>,
    /// True for each mesh that holds objects that the user can select.
    pub selectable: Vec<bool>,
    pub instances: Vec<Instance>,
    /// The tiles of the block (row after row), with the changes of the user.
    pub tiles: Vec<u32>,
    /// The tiles of the original block, to save only what changed.
    original_tiles: Vec<u32>,
    /// The door models of the block, as they are in the game and as the user changed them.
    original_props: Vec<crate::edit::Prop>,
    pub props: Vec<crate::edit::Prop>,
    grid: (usize, usize),
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// The state before a stroke of the brush that is not finished.
    stroke: Option<Snapshot>,
    built: EditableBlock,
    /// For each vertex of each mesh of the built block: the instance that
    /// owns it, if any.
    owner: Vec<Vec<Option<usize>>>,
    /// For each mesh of the built block: the mesh of the original block that
    /// it comes from. A mesh that an import added has none.
    built_origin: Vec<Option<usize>>,
    /// The tileset pack of the block, and the pictures that imported objects
    /// bring (the tileset gets those that it does not have, when the block is exported).
    tileset: Option<usize>,
    pictures: Vec<crate::bch_edit::TextureBlob>,
    /// The block was turned: it is written even when nothing can be undone.
    force_export: bool,
    /// True during `grouped`: the changes are kept, and the block is built once at the end.
    deferred: bool,
    /// The objects and the tiles as the block was read or written the last time.
    written: (Snapshot, Vec<crate::edit::Prop>),
}

/// What tells a mesh from the others when the meshes change places.
type MeshKey = (usize, String, usize, usize, [u32; 3]);

fn mesh_keys(meshes: &[(usize, Mesh)]) -> Vec<MeshKey> {
    meshes
        .iter()
        .map(|(part, m)| {
            (*part, m.material.clone(), m.positions.len(), 0, [0; 3])
        })
        .collect()
}

/// Finds the old meshes in the new list. Returns the new place of each old
/// mesh, and the new meshes that have no old one.
fn match_meshes(before: &[MeshKey], after: &[MeshKey]) -> Result<(Vec<usize>, Vec<usize>), String> {
    let mut used = vec![false; after.len()];
    let mut moved: Vec<Option<usize>> = vec![None; before.len()];
    // First the meshes that are the same. Then the meshes that lost all their
    // triangles: the file counts their vertices another way.
    for pass in 0..2 {
        for (i, key) in before.iter().enumerate() {
            if moved[i].is_some() {
                continue;
            }
            let found = (0..after.len()).find(|&k| {
                !used[k] && after[k].0 == key.0 && after[k].1 == key.1 && (pass == 1 || after[k].2 == key.2)
            });
            if let Some(k) = found {
                used[k] = true;
                moved[i] = Some(k);
            }
        }
    }
    let lost: Vec<String> = before.iter().zip(&moved).filter(|(_, m)| m.is_none()).map(|(k, _)| format!("{k:?}")).collect();
    let moved: Option<Vec<usize>> = moved.into_iter().collect();
    let moved = moved.ok_or_else(|| {
        format!("a mesh was lost when meshes were added (before {} after {}, lost {lost:?})", before.len(), after.len())
    })?;
    Ok((moved, (0..after.len()).filter(|&k| !used[k]).collect()))
}

fn bounds(mesh: &Mesh, vertices: &[usize]) -> ([f32; 3], [f32; 3]) {
    let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
    for &v in vertices {
        for a in 0..3 {
            low[a] = low[a].min(mesh.positions[v][a]);
            high[a] = high[a].max(mesh.positions[v][a]);
        }
    }
    (low, high)
}

impl Editor {
    pub fn new(arc_dir: &str, block: usize) -> Result<Self, String> {
        // A block that the tool wrote is not the block of the game with this number.
        let from_archive = crate::edit::sd_block(block).is_none();
        Self::from_block(EditableBlock::load(arc_dir, block)?, arc_dir, from_archive)
    }

    /// Opens a block as the game has it (for the catalogue of the objects of the game).
    pub fn new_from_game(arc_dir: &str, block: usize) -> Result<Self, String> {
        Self::from_block(EditableBlock::load_game(arc_dir, block)?, arc_dir, true)
    }

    /// Starts from a block. The edits are measured from this block.
    pub fn from_block(mut original: EditableBlock, arc_dir: &str, from_archive: bool) -> Result<Self, String> {
        // The soft path that was saved is one object that the tool draws again.
        let soft = soft::take_saved(&mut original)?;
        let floors = floor::take_saved(&mut original)?;
        let pond = water::take_saved(&mut original)?;
        // Find the groups of the meshes of objects.
        struct Group {
            mesh: usize,
            vertices: Vec<usize>,
            bounds: ([f32; 3], [f32; 3]),
        }
        let mut selectable = vec![false; original.meshes.len()];
        let mut by_mesh: Vec<Vec<Group>> = Vec::new();
        for (index, (part, mesh)) in original.meshes.iter().enumerate() {
            if *part != 1 {
                continue; // The tall grass of the encounters is not an object.
            }
            let mut found: Vec<Group> = mesh_groups(mesh)
                .into_iter()
                .map(|vertices| Group { mesh: index, bounds: bounds(mesh, &vertices), vertices })
                .collect();
            let widest = found
                .iter()
                .map(|g| (g.bounds.1[0] - g.bounds.0[0]).max(g.bounds.1[2] - g.bounds.0[2]))
                .fold(0.0, f32::max);
            if !found.is_empty() && widest < OBJECT_MAX_WIDTH {
                selectable[index] = true;
                // The game writes the pieces of an object one after the
                // other, so the order of the vertices separates the objects.
                found.sort_by_key(|g| g.vertices[0]);
                by_mesh.push(found);
            }
        }

        fn centre(b: &([f32; 3], [f32; 3])) -> [f32; 2] {
            [(b.0[0] + b.1[0]) / 2.0, (b.0[2] + b.1[2]) / 2.0]
        }
        fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
            ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
        }
        fn merged(a: &([f32; 3], [f32; 3]), b: &([f32; 3], [f32; 3])) -> ([f32; 3], [f32; 3]) {
            let (mut low, mut high) = *a;
            for axis in 0..3 {
                low[axis] = low[axis].min(b.0[axis]);
                high[axis] = high[axis].max(b.1[axis]);
            }
            (low, high)
        }
        fn too_wide(b: &([f32; 3], [f32; 3])) -> bool {
            (b.1[0] - b.0[0]).max(b.1[2] - b.0[2]) > OBJECT_MAX_SIZE
        }

        // In each mesh, cut the list of groups into pieces: one piece for
        // each object of this mesh.
        struct Piece {
            mesh: usize,
            groups: Vec<usize>, // indexes in the list of the mesh
            bounds: ([f32; 3], [f32; 3]),
        }
        // A strip of a path border stays alone, so that it can be taken away when the path changes.
        // So does one wall of a cliff.
        let strip = |g: &Group| border::is_strip(&original.meshes[g.mesh].1.material, g.bounds) || cliff::is_wall(&original.meshes[g.mesh].1.material, g.bounds) || stairs::is_stair(&original.meshes[g.mesh].1.material, g.bounds);
        let mut pieces: Vec<Piece> = Vec::new();
        for (list, groups) in by_mesh.iter().enumerate() {
            let mut current: Option<Piece> = None;
            for (i, g) in groups.iter().enumerate() {
                current = match current.take() {
                    Some(mut piece)
                        if !strip(g) && !strip(&groups[piece.groups[0]]) && distance(centre(&piece.bounds), centre(&g.bounds)) <= JOIN_DISTANCE
                            && !too_wide(&merged(&piece.bounds, &g.bounds)) =>
                    {
                        piece.bounds = merged(&piece.bounds, &g.bounds);
                        piece.groups.push(i);
                        Some(piece)
                    }
                    other => {
                        if let Some(piece) = other {
                            pieces.push(piece);
                        }
                        Some(Piece { mesh: list, groups: vec![i], bounds: g.bounds })
                    }
                };
            }
            pieces.extend(current);
        }

        // Join the pieces of different meshes that are at the same place. The
        // closest pairs join first.
        let mut parent: Vec<usize> = (0..pieces.len()).collect();
        fn find(p: &mut [usize], mut x: usize) -> usize {
            while p[x] != x {
                p[x] = p[p[x]];
                x = p[x];
            }
            x
        }
        let mut pairs: Vec<(f32, usize, usize)> = Vec::new();
        for i in 0..pieces.len() {
            for j in i + 1..pieces.len() {
                if pieces[i].mesh == pieces[j].mesh || [i, j].iter().any(|&p| strip(&by_mesh[pieces[p].mesh][pieces[p].groups[0]])) {
                    continue;
                }
                let d = distance(centre(&pieces[i].bounds), centre(&pieces[j].bounds));
                if d <= SAME_PLACE {
                    pairs.push((d, i, j));
                }
            }
        }
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut boxes: Vec<([f32; 3], [f32; 3])> = pieces.iter().map(|p| p.bounds).collect();
        let mut meshes_of: Vec<Vec<usize>> = pieces.iter().map(|p| vec![p.mesh]).collect();
        for (_, i, j) in pairs {
            let (a, b) = (find(&mut parent, i), find(&mut parent, j));
            // An object has at most one piece in a mesh.
            if a == b || meshes_of[a].iter().any(|m| meshes_of[b].contains(m)) {
                continue;
            }
            let both = merged(&boxes[a], &boxes[b]);
            if too_wide(&both) {
                continue;
            }
            parent[a] = b;
            boxes[b] = both;
            let moved = std::mem::take(&mut meshes_of[a]);
            meshes_of[b].extend(moved);
        }
        let mut by_root: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
        for i in 0..pieces.len() {
            let root = find(&mut parent, i);
            by_root.entry(root).or_default().push(i);
        }
        let mut clusters = Vec::new();
        for members in by_root.into_values() {
            let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
            let mut parts: Vec<(usize, Vec<usize>)> = Vec::new();
            for &m in &members {
                for &gi in &pieces[m].groups {
                    let g = &by_mesh[pieces[m].mesh][gi];
                    for a in 0..3 {
                        low[a] = low[a].min(g.bounds.0[a]);
                        high[a] = high[a].max(g.bounds.1[a]);
                    }
                    match parts.iter_mut().find(|(mesh, _)| *mesh == g.mesh) {
                        Some((_, vertices)) => vertices.extend(&g.vertices),
                        None => parts.push((g.mesh, g.vertices.clone())),
                    }
                }
            }
            clusters.push(Cluster { parts, low, high, foreign: None });
        }

        let mut instances: Vec<Instance> = (0..clusters.len())
            .map(|cluster| Instance { cluster, offset: [0.0; 3], yaw: 0.0, scale: ONE, copy: false, deleted: false, only: None, replaces: None })
            .collect();
        let attributes = original.attributes()?;
        let original_props = original.props();
        let native = clusters.len();
        for saved in soft.into_iter().chain(floors).chain(pond) {
            instances.push(Instance { cluster: clusters.len(), offset: [0.0; 3], yaw: 0.0, scale: ONE, copy: true, deleted: false, only: None, replaces: None });
            clusters.push(Cluster { parts: Vec::new(), low: saved.low, high: saved.high, foreign: Some(saved) });
        }
        let mut editor = Editor {
            built: original.clone(),
            original,
            arc_dir: arc_dir.to_string(),
            from_archive,
            native,
            clusters,
            selectable,
            instances,
            original_tiles: attributes.cells.clone(),
            original_props: original_props.clone(),
            props: original_props,
            tiles: attributes.cells,
            grid: (attributes.width, attributes.height),
            undo: Vec::new(),
            redo: Vec::new(),
            stroke: None,
            owner: Vec::new(),
            built_origin: Vec::new(),
            tileset: None,
            pictures: Vec::new(),
            force_export: false,
            deferred: false,
            written: Default::default(),
        };
        editor.rebuild()?;
        editor.mark_written();
        Ok(editor)
    }

    /// The meshes of the block as the game will read them.
    pub fn meshes(&self) -> &[(usize, Mesh)] {
        &self.built.meshes
    }

    /// The mesh of the original block that a mesh of the built block comes
    /// from. None for a mesh that an import added.
    pub fn original_mesh(&self, built: usize) -> Option<usize> {
        self.built_origin.get(built).copied().flatten()
    }

    /// Says whether the objects of a mesh of the built block can be selected.
    pub fn is_selectable(&self, built: usize) -> bool {
        self.original_mesh(built).map_or(true, |m| self.selectable[m])
    }

    /// The instance that owns a vertex.
    pub fn owner(&self, mesh: usize, vertex: usize) -> Option<usize> {
        self.owner.get(mesh).and_then(|m| m.get(vertex)).copied().flatten()
    }

    /// The number of the mesh of a mesh in the original block, with its name.
    pub fn material(&self, mesh: usize) -> &str {
        &self.original.meshes[mesh].1.material
    }

    /// The parts of an object that an instance moves.
    fn active_parts<'a>(&'a self, instance: &Instance) -> Vec<&'a (usize, Vec<usize>)> {
        self.clusters[instance.cluster]
            .parts
            .iter()
            .filter(|(mesh, _)| instance.only.as_ref().map_or(true, |meshes| meshes.contains(mesh)))
            .collect()
    }

    /// The box of an instance in the original block, before its turn and its
    /// offset: of its parts only, when it has only some of them.
    fn base_bounds(&self, instance: &Instance) -> ([f32; 3], [f32; 3]) {
        let c = &self.clusters[instance.cluster];
        if instance.only.is_none() || c.foreign.is_some() {
            return (c.low, c.high);
        }
        let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
        for (mesh, vertices) in self.active_parts(instance) {
            let (l, h) = bounds(&self.original.meshes[*mesh].1, vertices);
            for a in 0..3 {
                low[a] = low[a].min(l[a]);
                high[a] = high[a].max(h[a]);
            }
        }
        if low[0] > high[0] { (c.low, c.high) } else { (low, high) }
    }

    /// The horizontal centre of an instance in the original block.
    fn base_centre(&self, instance: &Instance) -> [f32; 2] {
        let (l, h) = self.base_bounds(instance);
        [(l[0] + h[0]) / 2.0, (l[2] + h[2]) / 2.0]
    }

    /// How an instance is turned and resized.
    fn pose(&self, instance: &Instance) -> Pose {
        Pose { yaw: instance.yaw, scale: instance.scale, floor: self.base_bounds(instance).0[1] }
    }

    /// The box of an instance, with its turn, its size and its offset.
    pub fn instance_bounds(&self, instance: usize) -> ([f32; 3], [f32; 3]) {
        let i = &self.instances[instance];
        let (base_low, base_high) = self.base_bounds(i);
        let centre = [(base_low[0] + base_high[0]) / 2.0, (base_low[2] + base_high[2]) / 2.0];
        let (sin, cos) = i.yaw.sin_cos();
        let mut low = [f32::MAX, base_low[1], f32::MAX];
        let mut high = [f32::MIN, base_low[1] + (base_high[1] - base_low[1]) * i.scale[1], f32::MIN];
        for (x, z) in [
            (base_low[0], base_low[2]),
            (base_low[0], base_high[2]),
            (base_high[0], base_low[2]),
            (base_high[0], base_high[2]),
        ] {
            let (dx, dz) = ((x - centre[0]) * i.scale[0], (z - centre[1]) * i.scale[2]);
            let (tx, tz) = (centre[0] + cos * dx - sin * dz, centre[1] + sin * dx + cos * dz);
            low[0] = low[0].min(tx);
            high[0] = high[0].max(tx);
            low[2] = low[2].min(tz);
            high[2] = high[2].max(tz);
        }
        for a in 0..3 {
            low[a] += i.offset[a];
            high[a] += i.offset[a];
        }
        (low, high)
    }

    /// The meshes that an instance holds and the number of vertices in each.
    pub fn instance_parts(&self, instance: usize) -> Vec<(String, usize)> {
        let i = &self.instances[instance];
        if let Some(object) = &self.clusters[i.cluster].foreign {
            return object.parts.iter().map(|p| (p.material.clone(), p.vertices.len() / p.stride)).collect();
        }
        self.active_parts(i).into_iter().map(|(m, v)| (self.original.meshes[*m].1.material.clone(), v.len())).collect()
    }

    /// The meshes that go together: the names that are the same but for the
    /// last word (`pokecen_out_pc_base`, `pokecen_out_pc_window`...). A name
    /// that starts with `chip` is too common to join anything.
    pub fn family_meshes(&self, mesh: usize) -> Vec<usize> {
        fn key(name: &str) -> &str {
            match name.rfind('_') {
                Some(at) if at >= 4 && !name.starts_with("chip_") => &name[..at],
                _ => name,
            }
        }
        let wanted = key(&self.original.meshes[mesh].1.material).to_string();
        (0..self.original.meshes.len())
            .filter(|&m| self.selectable[m] && key(&self.original.meshes[m].1.material) == wanted)
            .collect()
    }

    /// The box of the parts of an instance that are in some meshes, with the
    /// offset of the instance. None when it has no such part.
    fn box_in_meshes(&self, instance: usize, meshes: &[usize]) -> Option<([f32; 3], [f32; 3])> {
        let i = &self.instances[instance];
        let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
        for (mesh, vertices) in self.active_parts(i) {
            if meshes.contains(mesh) {
                let (l, h) = bounds(&self.original.meshes[*mesh].1, vertices);
                for a in 0..3 {
                    low[a] = low[a].min(l[a] + i.offset[a]);
                    high[a] = high[a].max(h[a] + i.offset[a]);
                }
            }
        }
        (low[0] <= high[0]).then_some((low, high))
    }

    /// The whole building that a piece belongs to: the pieces of the same
    /// family of meshes that touch each other, from this piece. The pieces
    /// that also have other meshes are cut, so that only the building is
    /// taken. Returns the instances of the building.
    pub fn building_of(&mut self, instance: usize, mesh: usize) -> Result<Vec<usize>, String> {
        // Two pieces of a building are one when their boxes are this close.
        let gap: f32 = 6.0;
        // The trees and the decorations (`chip_...`) are already whole objects.
        if self.original.meshes[mesh].1.material.starts_with("chip_") {
            return Ok(vec![instance]);
        }
        let family = self.family_meshes(mesh);
        let candidates: Vec<(usize, ([f32; 3], [f32; 3]))> = (0..self.instances.len())
            .filter(|&i| !self.instances[i].deleted && self.clusters[self.instances[i].cluster].foreign.is_none())
            .filter_map(|i| self.box_in_meshes(i, &family).map(|b| (i, b)))
            .collect();
        if !candidates.iter().any(|(i, _)| *i == instance) {
            return Ok(vec![instance]);
        }
        let touches = |a: &([f32; 3], [f32; 3]), b: &([f32; 3], [f32; 3])| {
            a.0[0] - gap <= b.1[0] && b.0[0] - gap <= a.1[0] && a.0[2] - gap <= b.1[2] && b.0[2] - gap <= a.1[2]
        };
        let mut found = vec![instance];
        let mut next = 0;
        while next < found.len() {
            let current = candidates.iter().find(|(i, _)| *i == found[next]).map(|(_, b)| *b);
            next += 1;
            let Some(current) = current else { continue };
            for (i, b) in &candidates {
                if !found.contains(i) && touches(&current, b) {
                    found.push(*i);
                }
            }
        }
        // The pieces that stand near the building without touching it (a door
        // in front of the entrance) are part of it when they are of the same
        // family and the box of the building, made a little larger, holds them.
        let near: f32 = 24.0;
        for _ in 0..4 {
            let boxes: Vec<([f32; 3], [f32; 3])> =
                found.iter().filter_map(|f| candidates.iter().find(|(i, _)| i == f).map(|(_, b)| *b)).collect();
            let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
            for b in &boxes {
                for a in 0..3 {
                    low[a] = low[a].min(b.0[a]);
                    high[a] = high[a].max(b.1[a]);
                }
            }
            let mut grew = false;
            for (i, b) in &candidates {
                let overlaps = low[0] - near <= b.1[0] && b.0[0] - near <= high[0] && low[2] - near <= b.1[2] && b.0[2] - near <= high[2];
                if !found.contains(i) && overlaps {
                    found.push(*i);
                    grew = true;
                }
            }
            if !grew {
                break;
            }
        }
        self.isolate_in(Some(&found), &family)
    }

    /// Makes the instances that have vertices in some meshes hold only these
    /// meshes: an instance that has other meshes too is cut in two, the part
    /// in these meshes and the rest. This is how to take a building that has
    /// its own meshes (a Pokemon Center) and nothing else. Returns the
    /// instances that hold these meshes.
    pub fn isolate_meshes(&mut self, meshes: &[usize]) -> Result<Vec<usize>, String> {
        self.isolate_in(None, meshes)
    }

    /// Like `isolate_meshes`, for some instances only (or all, with `None`).
    pub fn isolate_in(&mut self, only_these: Option<&[usize]>, meshes: &[usize]) -> Result<Vec<usize>, String> {
        let mut found: Vec<usize> = Vec::new();
        let mut splits: Vec<(usize, Vec<usize>, Vec<usize>)> = Vec::new();
        for (index, instance) in self.instances.iter().enumerate() {
            if instance.deleted || self.clusters[instance.cluster].foreign.is_some() {
                continue;
            }
            if only_these.is_some_and(|list| !list.contains(&index)) {
                continue;
            }
            let active: Vec<usize> = self.active_parts(instance).iter().map(|p| p.0).collect();
            let inside: Vec<usize> = active.iter().copied().filter(|m| meshes.contains(m)).collect();
            if inside.is_empty() {
                continue;
            }
            if inside.len() == active.len() {
                found.push(index);
            } else {
                splits.push((index, inside, active.iter().copied().filter(|m| !meshes.contains(m)).collect()));
            }
        }
        if !splits.is_empty() {
            let first = self.instances.len();
            let todo = splits.clone();
            self.change(|v| {
                for (i, inside, rest) in &todo {
                    v[*i].only = Some(rest.clone());
                    let mut part = v[*i].clone();
                    part.only = Some(inside.clone());
                    v.push(part);
                }
            })?;
            found.extend(first..first + splits.len());
        }
        Ok(found)
    }

    /// Builds the block again from the original block and the instances.
    fn rebuild(&mut self) -> Result<(), String> {
        let mut block = self.original.clone();
        // The tiles that were replaced lose their ground.
        let mut ground_cells: std::collections::BTreeSet<(usize, usize)> = Default::default();
        let mut grass_cells: std::collections::BTreeSet<(usize, usize)> = Default::default();
        let mut ledge_cells: std::collections::BTreeSet<(usize, usize)> = Default::default();
        let mut flatten = false;
        let mut lifts: Vec<((usize, usize), f32)> = Vec::new();
        for i in self.instances.iter().filter(|i| i.copy && !i.deleted) {
            if let Some(cell) = i.replaces {
                if self.cluster_is_plain(i.cluster) {
                    block.plain_ground()?;
                } else if self.cluster_is_flatten(i.cluster) {
                    flatten = true;
                } else if self.cluster_is_raise(i.cluster) {
                    lifts.push((cell, i.offset[1]));
                } else if self.cluster_is_ledge_eraser(i.cluster) {
                    ledge_cells.insert(cell);
                } else if self.cluster_is_grass(i.cluster) {
                    grass_cells.insert(cell);
                } else {
                    ground_cells.insert(cell);
                }
            }
        }
        // The ground of X and Y has triangles that cover several tiles: they are cut at the sides of the tiles.
        let cut = gen6_core::game::Game::current().is_x_y() && !ground_cells.is_empty();
        if cut {
            let meshes: Vec<usize> = (0..block.meshes.len()).filter(|&m| block.meshes[m].0 == 1 && !self.selectable[m]).collect();
            block.cut_tiles(&meshes, &ground_cells.iter().copied().collect::<Vec<_>>())?;
        }
        for &(column, row) in ground_cells.union(&grass_cells) {
            for mesh in 0..block.meshes.len() {
                let part = block.meshes[mesh].0;
                let ground = !cut && part == 1 && !self.selectable[mesh] && ground_cells.contains(&(column, row));
                if ground || part == GRASS_PART {
                    block.delete_triangles_in_tile(mesh, column, row)?;
                }
            }
        }
        // The models of the ledges (the bumps of earth that one jumps over) go away from their tiles.
        for &(column, row) in &ledge_cells {
            for mesh in 0..block.meshes.len() {
                if block.meshes[mesh].0 == 1 && block.meshes[mesh].1.material.contains("jump") {
                    block.delete_triangles_in_tile(mesh, column, row)?;
                }
            }
        }
        // (A copy without any piece only takes the tile that it replaces: the eraser of the grass.)
        let all_copies: Vec<usize> = (0..self.instances.len())
            .filter(|&i| self.instances[i].copy && !self.instances[i].deleted)
            .filter(|&i| self.clusters[self.instances[i].cluster].foreign.as_ref().map_or(true, |o| !o.parts.is_empty()))
            .collect();
        // An object from another block goes in the meshes of this block when it
        // can. Else it gets new meshes, and its materials, after the other changes.
        // A mesh that has small indices (one byte) holds 256 vertices at most: a copy that would not
        // fit goes in new meshes.
        let (mut copies, mut fresh): (Vec<usize>, Vec<usize>) = (Vec::new(), Vec::new());
        let mut used: std::collections::HashMap<usize, usize> = Default::default();
        let limit = |mesh: usize| if block.meshes[mesh].1.places.index_width == 2 { 65536 } else { 256 };
        for i in all_copies {
            let instance = &self.instances[i];
            let foreign = self.clusters[instance.cluster].foreign.as_ref();
            if foreign.is_some_and(|o| self.original.can_host(o).is_err()) {
                fresh.push(i);
                continue;
            }
            // What this copy adds to each mesh.
            let mut adds: Vec<(usize, usize)> = Vec::new();
            match foreign {
                None => {
                    for (mesh, vertices) in self.active_parts(instance) {
                        adds.push((*mesh, vertices.len()));
                    }
                }
                Some(object) => {
                    for part in &object.parts {
                        if let Ok(mesh) = self.original.host_of(part) {
                            adds.push((mesh, part.vertices.len() / part.stride.max(1)));
                        }
                    }
                }
            }
            let mut fits = true;
            let mut total: std::collections::HashMap<usize, usize> = Default::default();
            for &(mesh, n) in &adds {
                *total.entry(mesh).or_default() += n;
            }
            for (&mesh, &n) in &total {
                // A mesh with no triangle starts again from nothing: what it had does not count.
                let held = if block.meshes[mesh].1.indices.is_empty() { 0 } else { block.meshes[mesh].1.positions.len() };
                if held + used.get(&mesh).copied().unwrap_or(0) + n > limit(mesh) {
                    fits = false;
                }
            }
            if fits {
                for (mesh, n) in total {
                    *used.entry(mesh).or_default() += n;
                }
                copies.push(i);
            } else {
                fresh.push(i);
            }
        }
        let requests: Vec<CopyRequest> = copies
            .iter()
            .map(|&i| CopyRequest {
                source: self.active_parts(&self.instances[i]).into_iter().cloned().collect(),
                foreign: self.clusters[self.instances[i].cluster].foreign.clone(),
                centre: self.base_centre(&self.instances[i]),
                pose: self.pose(&self.instances[i]),
                delta: self.instances[i].offset,
            })
            .collect();
        let added = if requests.is_empty() { Vec::new() } else { block.copy_groups(&requests)? };

        // The objects of the original block: deleted or moved in place.
        for instance in self.instances.iter() {
            if instance.copy {
                continue;
            }
            let centre = self.base_centre(instance);
            for (mesh, vertices) in self.active_parts(instance) {
                if instance.deleted {
                    block.delete_group(*mesh, vertices)?;
                } else if instance.offset != [0.0; 3] || instance.yaw != 0.0 || instance.scale != ONE {
                    block.transform(*mesh, vertices, centre, self.pose(instance), instance.offset)?;
                }
            }
        }

        // New meshes for the objects that the block cannot take as they are.
        let mut map: Vec<usize> = (0..block.meshes.len()).collect();
        let mut fresh_meshes: Vec<(usize, Vec<usize>)> = Vec::new();
        // The grass that did not fit goes in one mesh for each band, not in one for each tile: a mesh of the game
        // with small indices is full after a few tiles.
        let mut bands: Vec<(PortablePart, usize)> = Vec::new();
        fresh.retain(|&index| {
            let instance = &self.instances[index];
            let Some(object) = self.clusters[instance.cluster].foreign.as_ref().filter(|o| grass_only(o)) else { return true };
            for part in &object.parts {
                let mut moved = part.clone();
                for vertex in moved.vertices.chunks_exact_mut(part.stride.max(1)) {
                    crate::edit::transform_vertex(vertex, part.position_inside, part.normal_inside, self.base_centre(instance), self.pose(instance), instance.offset);
                }
                match bands.iter_mut().find(|(b, _)| b.material == moved.material && b.layout == moved.layout) {
                    Some((band, _)) => {
                        let first = (band.vertices.len() / band.stride.max(1)) as u32;
                        band.vertices.extend_from_slice(&moved.vertices);
                        band.indices.extend(moved.indices.iter().map(|&i| i + first));
                    }
                    None => bands.push((moved, index)),
                }
            }
            false
        });
        for (band, member) in bands {
            let object = Portable { origin: (NO_ORIGIN, 0), low: [0.0; 3], high: [0.0; 3], parts: vec![band] };
            let before = mesh_keys(&block.meshes);
            block.add_foreign_meshes(&object, [0.0; 2], 0.0, [0.0; 3])?;
            let (moved, new) = match_meshes(&before, &mesh_keys(&block.meshes))?;
            for m in map.iter_mut() {
                *m = moved[*m];
            }
            for (_, list) in fresh_meshes.iter_mut() {
                for m in list.iter_mut() {
                    *m = moved[*m];
                }
            }
            fresh_meshes.push((member, new));
        }
        // The copies of the same object from another block go in the same new meshes.
        let mut grouped: Vec<(usize, Vec<usize>)> = Vec::new();
        let mut singles: Vec<usize> = Vec::new();
        for &index in &fresh {
            let cluster = self.instances[index].cluster;
            if self.clusters[cluster].foreign.is_none() {
                singles.push(index);
            } else if let Some(group) = grouped.iter_mut().find(|(c, _)| *c == cluster) {
                group.1.push(index);
            } else {
                grouped.push((cluster, vec![index]));
            }
        }
        for (cluster, members) in &grouped {
            if members.len() < 2 {
                singles.push(members[0]);
                continue;
            }
            let Some(object) = self.clusters[*cluster].foreign.clone() else { continue };
            let places: Vec<([f32; 2], Pose, [f32; 3])> = members
                .iter()
                .map(|&i| (self.base_centre(&self.instances[i]), self.pose(&self.instances[i]), self.instances[i].offset))
                .collect();
            let before = mesh_keys(&block.meshes);
            block.add_foreign_meshes_many(&object, &places)?;
            let (moved, new) = match_meshes(&before, &mesh_keys(&block.meshes))?;
            for m in map.iter_mut() {
                *m = moved[*m];
            }
            for (_, list) in fresh_meshes.iter_mut() {
                for m in list.iter_mut() {
                    *m = moved[*m];
                }
            }
            fresh_meshes.push((members[0], new));
        }
        for &index in &singles {
            let instance = &self.instances[index];
            let Some(object) = self.clusters[instance.cluster].foreign.clone() else {
                // A copy of an object of this block that does not fit in the meshes that it uses: new meshes.
                let mut made: Vec<usize> = Vec::new();
                let (centre, pose, delta) = (self.base_centre(instance), self.pose(instance), instance.offset);
                for (mesh, vertices) in self.active_parts(instance) {
                    let like = map[*mesh];
                    let before = mesh_keys(&block.meshes);
                    block.add_mesh_from_groups_turned(like, &[(like, vertices.clone())], centre, pose, delta)?;
                    let (moved, new) = match_meshes(&before, &mesh_keys(&block.meshes))?;
                    for m in map.iter_mut() {
                        *m = moved[*m];
                    }
                    for (_, list) in fresh_meshes.iter_mut() {
                        for m in list.iter_mut() {
                            *m = moved[*m];
                        }
                    }
                    for m in made.iter_mut() {
                        *m = moved[*m];
                    }
                    made.extend(new);
                }
                fresh_meshes.push((index, made));
                continue;
            };
            let before = mesh_keys(&block.meshes);
            block.add_foreign_meshes(&object, self.base_centre(instance), self.pose(instance), instance.offset)?;
            let (moved, new) = match_meshes(&before, &mesh_keys(&block.meshes))?;
            for m in map.iter_mut() {
                *m = moved[*m];
            }
            for (_, list) in fresh_meshes.iter_mut() {
                for m in list.iter_mut() {
                    *m = moved[*m];
                }
            }
            fresh_meshes.push((index, new));
        }
        let mut built_origin: Vec<Option<usize>> = vec![None; block.meshes.len()];
        for (original, &now) in map.iter().enumerate() {
            built_origin[now] = Some(original);
        }

        let mut owner: Vec<Vec<Option<usize>>> = block.meshes.iter().map(|(_, m)| vec![None; m.positions.len()]).collect();
        for (index, instance) in self.instances.iter().enumerate() {
            if instance.copy {
                continue;
            }
            for (mesh, vertices) in self.active_parts(instance) {
                for &v in vertices {
                    if let Some(slot) = owner[map[*mesh]].get_mut(v) {
                        *slot = Some(index);
                    }
                }
            }
        }
        for (k, &index) in copies.iter().enumerate() {
            for &(mesh, first, count) in &added[k] {
                for v in first..first + count {
                    if let Some(slot) = owner[map[mesh]].get_mut(v) {
                    *slot = Some(index);
                }
                }
            }
        }
        for (index, list) in &fresh_meshes {
            for &mesh in list {
                for slot in owner[mesh].iter_mut() {
                    *slot = Some(*index);
                }
            }
        }
        if flatten {
            // The ground: the meshes of the ground of the block, and the tiles that were put on it.
            let is_ground = |mesh: usize, vertex: usize| {
                let tile = owner[mesh].get(vertex).copied().flatten().is_some_and(|i| self.instances[i].replaces.is_some());
                tile || (built_origin[mesh].is_some_and(|o| !self.selectable[o]) && owner[mesh].get(vertex).copied().flatten().is_none())
            };
            let mut heights: std::collections::HashMap<i32, usize> = Default::default();
            let mut ground: Vec<(usize, Vec<usize>)> = Vec::new();
            for (mesh, (part, m)) in block.meshes.iter().enumerate() {
                if *part != 1 {
                    continue;
                }
                let vertices: Vec<usize> = (0..m.positions.len()).filter(|&v| is_ground(mesh, v)).collect();
                for &v in &vertices {
                    *heights.entry((m.positions[v][1] * 2.0).round() as i32).or_default() += 1;
                }
                if !vertices.is_empty() {
                    ground.push((mesh, vertices));
                }
            }
            // The height that most of the ground has.
            let level = heights.into_iter().max_by_key(|&(h, n)| (n, -h.abs())).map_or(0.0, |(h, _)| h as f32 / 2.0);
            for (mesh, vertices) in ground {
                block.set_height(mesh, &vertices, level)?;
            }
        }
        let lifts: Vec<((usize, usize), f32)> = lifts.into_iter().filter(|(_, d)| *d != 0.0).collect();
        if !lifts.is_empty() {
            let (width, height) = self.grid;
            let mut corners = vec![0.0f32; (width + 1) * (height + 1)];
            for &((c, r), d) in &lifts {
                if c <= width && r <= height {
                    corners[r * (width + 1) + c] += d;
                }
            }
            let side = 18.0;
            let offset_at = |x: f32, z: f32| {
                let (fx, fz) = (((x + 360.0) / side).clamp(0.0, width as f32), ((z + 360.0) / side).clamp(0.0, height as f32));
                let (i0, j0) = ((fx.floor() as usize).min(width - 1), (fz.floor() as usize).min(height - 1));
                let (tx, tz) = (fx - i0 as f32, fz - j0 as f32);
                let at = |i: usize, j: usize| corners[j * (width + 1) + i];
                at(i0, j0) * (1.0 - tx) * (1.0 - tz) + at(i0 + 1, j0) * tx * (1.0 - tz) + at(i0, j0 + 1) * (1.0 - tx) * tz + at(i0 + 1, j0 + 1) * tx * tz
            };
            for mesh in 0..block.meshes.len() {
                let part = block.meshes[mesh].0;
                let vertices: Vec<usize> = (0..block.meshes[mesh].1.positions.len())
                    .filter(|&v| {
                        part == GRASS_PART
                            || (part == 1
                                && (owner[mesh].get(v).copied().flatten().is_some_and(|i| self.instances[i].replaces.is_some())
                                    || (built_origin[mesh].is_some_and(|o| !self.selectable[o]) && owner[mesh].get(v).copied().flatten().is_none())))
                    })
                    .collect();
                for v in vertices {
                    let p = block.meshes[mesh].1.positions[v];
                    let lifted = p[1] + offset_at(p[0], p[2]);
                    block.set_height(mesh, &[v], lifted)?;
                }
            }
        }
        let ponds = self.water_tiles();
        if flatten || !lifts.is_empty() || self.has_walls() || !ponds.is_empty() {
            // The game walks on the collision model: it follows the ground that was changed.
            let mut triangles: Vec<[[f32; 3]; 3]> = Vec::new();
            for (mesh, (part, m)) in block.meshes.iter().enumerate() {
                if *part != 1 {
                    continue;
                }
                let is_ground = |v: usize| {
                    owner[mesh].get(v).copied().flatten().is_some_and(|i| self.instances[i].replaces.is_some())
                        || (built_origin[mesh].is_some_and(|o| !self.selectable[o]) && owner[mesh].get(v).copied().flatten().is_none())
                };
                for t in m.indices.chunks_exact(3) {
                    let (Some(a), Some(b), Some(c)) = (m.positions.get(t[0] as usize), m.positions.get(t[1] as usize), m.positions.get(t[2] as usize)) else { continue };
                    if !(is_ground(t[0] as usize) && is_ground(t[1] as usize) && is_ground(t[2] as usize)) {
                        continue;
                    }
                    // Only the faces that one can walk on (not the walls of the cliffs).
                    let (u, w) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
                    let normal = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
                    let length = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
                    if length > 1.0e-6 && normal[1].abs() / length > 0.35 {
                        triangles.push([*a, *b, *c]);
                    }
                }
            }
            // The tile of stairs is walked on as a ramp, not as the flat ground under the steps.
            for stair in self.stairs() {
                let (column, row) = stair.tile();
                let (x0, z0) = (-360.0 + 18.0 * column as f32, -360.0 + 18.0 * row as f32);
                triangles.retain(|t| {
                    let (x, z) = ((t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][2] + t[1][2] + t[2][2]) / 3.0);
                    !(x >= x0 && x < x0 + 18.0 && z >= z0 && z < z0 + 18.0)
                });
                triangles.extend(stair.ground());
            }
            // One surfs on the water: it is walked on at the height of its surface, not of its bed.
            triangles.retain(|t| {
                let tile = |a: usize| ((t[0][a] + t[1][a] + t[2][a]) / 3.0 + 360.0).div_euclid(18.0) as usize;
                !ponds.contains_key(&(tile(0), tile(2)))
            });
            for (&(column, row), &y) in &ponds {
                let (x, z) = (-360.0 + 18.0 * column as f32, -360.0 + 18.0 * row as f32);
                triangles.push([[x, y, z], [x, y, z + 18.0], [x + 18.0, y, z]]);
                triangles.push([[x + 18.0, y, z], [x, y, z + 18.0], [x + 18.0, y, z + 18.0]]);
            }
            block.set_collision(&triangles)?;
        }
        block.set_attributes(&Attributes { width: self.grid.0, height: self.grid.1, cells: self.tiles.clone() })?;
        if self.props != self.original_props {
            block.set_props(&self.props)?;
        }
        self.built = block;
        self.owner = owner;
        self.built_origin = built_origin;
        Ok(())
    }

    /// Changes the instances and builds the block again. When the block
    /// cannot be built, the change is cancelled.
    /// The centre of the box of the vertices of an object, as the export of the map writes them. None for an object without vertex.
    pub fn object_centre(&self, instance: usize) -> Option<[f32; 3]> {
        let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
        for (number, (_, mesh)) in self.built.meshes.iter().enumerate() {
            for (vertex, position) in mesh.positions.iter().enumerate() {
                if self.owner(number, vertex) == Some(instance) {
                    for axis in 0..3 {
                        low[axis] = low[axis].min(position[axis]);
                        high[axis] = high[axis].max(position[axis]);
                    }
                }
            }
        }
        (low[0] <= high[0]).then(|| [0, 1, 2].map(|axis| (low[axis] + high[axis]) / 2.0))
    }

    /// Puts objects where a 3D program left them: each one has a new centre of the box of its vertices and a turn around the vertical
    /// axis (added to the turn that it has). What moves by less than a hundredth of a unit, and does not turn, stays as it is.
    /// Gives the number of objects that changed. It is one step for the undo.
    pub fn move_objects(&mut self, moves: &[ObjectMove]) -> Result<usize, String> {
        let mut plans = Vec::new();
        for m in moves {
            let (Some(instance), Some(centre)) = (self.instances.get(m.instance), self.object_centre(m.instance)) else { continue };
            let far = (0..3).any(|axis| (m.centre[axis] - centre[axis]).abs() > MOVE_LEAST);
            if far || m.turn.abs() > TURN_LEAST {
                plans.push((m.instance, self.base_centre(instance), centre, *m));
            }
        }
        let count = plans.len();
        self.change(|instances| {
            for (number, base, centre, m) in plans {
                let instance = &mut instances[number];
                instance.offset = moved_offset(base, centre, instance.offset, m.centre, m.turn);
                instance.yaw = (instance.yaw + m.turn + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
            }
        })?;
        Ok(count)
    }

    pub fn change(&mut self, change: impl FnOnce(&mut Vec<Instance>)) -> Result<(), String> {
        if self.deferred {
            change(&mut self.instances);
            return Ok(());
        }
        let before: Snapshot = (self.instances.clone(), self.tiles.clone());
        change(&mut self.instances);
        if self.instances == before.0 {
            return Ok(());
        }
        match self.rebuild() {
            Ok(()) => {
                self.undo.push(before);
                self.redo.clear();
                Ok(())
            }
            Err(message) => {
                (self.instances, self.tiles) = before;
                let _ = self.rebuild();
                Err(message)
            }
        }
    }

    /// Changes the props and builds the block again. The change is cancelled
    /// when the block cannot be built. (Undo does not bring the props back.)
    pub fn set_props(&mut self, props: Vec<crate::edit::Prop>) -> Result<(), String> {
        let before = std::mem::replace(&mut self.props, props);
        match self.rebuild() {
            Ok(()) => Ok(()),
            Err(message) => {
                self.props = before;
                let _ = self.rebuild();
                Err(message)
            }
        }
    }

    /// Gives a door its place in the game again.
    pub fn restore_prop(&mut self, index: usize) -> Result<(), String> {
        let original = self.original_props.get(index).cloned().ok_or("no such door")?;
        let mut props = self.props.clone();
        *props.get_mut(index).ok_or("no such door")? = original;
        self.set_props(props)
    }

    /// How many changes can be undone.
    /// Turns the whole block by quarter turns (see `EditableBlock::rotate_quarters`). The result is
    /// the new starting point of the block: the steps of undo are lost (turn the block back to undo).
    pub fn rotate_block(&mut self, quarters: usize, cell: (usize, usize)) -> Result<Editor, String> {
        let mut block = self.built.clone();
        block.rotate_quarters(quarters, cell)?;
        let mut fresh = Editor::from_block(block, &self.arc_dir, false)?;
        fresh.tileset = self.tileset;
        fresh.pictures = self.pictures.clone();
        fresh.force_export = true;
        let before = std::mem::replace(self, fresh);
        Ok(before)
    }

    /// Gives the block another number (the cell of the world that it is in gets its own copy). The
    /// block is written under this number.
    pub fn set_block_id(&mut self, id: usize) {
        self.original.id = id;
        self.built.id = id;
        self.from_archive = false;
        self.force_export = true;
    }

    /// Cuts what goes out of the square of the block (see `EditableBlock::cut_outside`). Like a turn,
    /// the result is a new editor. Returns the number of triangles cut, and the editor as it was (for the undo).
    pub fn cut_outside(&mut self) -> Result<(usize, Editor), String> {
        let mut block = self.built.clone();
        let removed = block.cut_outside(360.0)?;
        let mut fresh = Editor::from_block(block, &self.arc_dir, false)?;
        fresh.tileset = self.tileset;
        fresh.pictures = self.pictures.clone();
        fresh.force_export = true;
        let before = std::mem::replace(self, fresh);
        Ok((removed, before))
    }

    /// True when the block has changes that are not written (an edit, an undo, a turn).
    pub fn pending(&self) -> bool {
        let (instances, tiles) = &self.written.0;
        self.force_export || self.instances != *instances || self.tiles != *tiles || self.props != self.written.1
    }

    /// The block is written at the next save, even without a change: it takes the place of another editor of the same block.
    pub fn write_again(&mut self) {
        self.force_export = true;
    }

    /// The block is written as it is now.
    pub fn mark_written(&mut self) {
        self.written = ((self.instances.clone(), self.tiles.clone()), self.props.clone());
        self.force_export = false;
    }

    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> Result<(), String> {
        if let Some(before) = self.undo.pop() {
            let now = (std::mem::replace(&mut self.instances, before.0), std::mem::replace(&mut self.tiles, before.1));
            self.redo.push(now);
            self.rebuild()?;
        }
        Ok(())
    }

    pub fn redo(&mut self) -> Result<(), String> {
        if let Some(after) = self.redo.pop() {
            let now = (std::mem::replace(&mut self.instances, after.0), std::mem::replace(&mut self.tiles, after.1));
            self.undo.push(now);
            self.rebuild()?;
        }
        Ok(())
    }

    /// The size of the grid of tiles: columns and rows.
    /// The pack of the block as it is now, with the changes that are not saved.
    pub(crate) fn current_pack(&self) -> Result<Vec<u8>, String> {
        self.built.compacted_pack()
    }

    pub fn grid(&self) -> (usize, usize) {
        self.grid
    }

    /// Makes many changes as one: the block is built once, and the undo takes them all back together. When one of them
    /// fails, none of them stays.
    pub fn grouped(&mut self, changes: impl FnOnce(&mut Self) -> Result<(), String>) -> Result<(), String> {
        let before: Snapshot = (self.instances.clone(), self.tiles.clone());
        let depth = self.undo.len();
        self.deferred = true;
        let made = changes(self);
        self.deferred = false;
        let made = made.and_then(|()| self.rebuild());
        self.undo.truncate(depth);
        if made.is_err() {
            (self.instances, self.tiles) = before;
            self.rebuild()?;
        } else if self.instances != before.0 || self.tiles != before.1 {
            self.undo.push(before);
            self.redo.clear();
        }
        made
    }

    /// Takes copies of an object, one with its middle on each place (x and z) and its base at the height (y).
    pub fn import_many(&mut self, object: Portable, places: &[[f32; 3]]) -> Result<usize, String> {
        let cluster = self.clusters.len();
        let (low, high) = (object.low, object.high);
        self.clusters.push(Cluster { parts: Vec::new(), low, high, foreign: Some(object) });
        let result = self.change(|v| {
            for place in places {
                let offset = [place[0] - (low[0] + high[0]) / 2.0, place[1] - low[1], place[2] - (low[2] + high[2]) / 2.0];
                v.push(Instance { cluster, offset, yaw: 0.0, scale: ONE, copy: true, deleted: false, only: None, replaces: None });
            }
        });
        match result {
            Ok(()) => Ok(places.len()),
            Err(message) => {
                self.clusters.pop();
                Err(message)
            }
        }
    }

    /// Takes away what is on some tiles: the objects that have their middle there, and the tiles that were put there (the
    /// ground of the block comes back).
    pub fn erase_tiles(&mut self, cells: &std::collections::HashSet<(usize, usize)>) -> Result<usize, String> {
        let middles: Vec<(f32, f32)> = self.clusters.iter().map(|c| ((c.low[0] + c.high[0]) / 2.0, (c.low[2] + c.high[2]) / 2.0)).collect();
        let layers: Vec<bool> = (0..self.clusters.len()).map(|c| self.cluster_is_soft(c)).collect();
        let mut erased = 0;
        self.change(|v| {
            for i in v.iter_mut().filter(|i| !i.deleted && !layers[i.cluster]) {
                let cell = match i.replaces {
                    Some(cell) => Some(cell),
                    None => {
                        let (x, z) = middles[i.cluster];
                        let tile = |v: f32| ((v + 360.0) / 18.0).floor();
                        let (column, row) = (tile(x + i.offset[0]), tile(z + i.offset[2]));
                        (column >= 0.0 && row >= 0.0).then_some((column as usize, row as usize))
                    }
                };
                if cell.is_some_and(|c| cells.contains(&c)) {
                    i.deleted = true;
                    erased += 1;
                }
            }
        })?;
        Ok(erased)
    }

    /// What each tile of the ground looks like, row after row: the names of the meshes of the tile that was put there, else
    /// of the ground of the block.
    pub fn tile_looks(&self) -> Vec<String> {
        let (width, height) = self.grid;
        let mut looks = vec![String::new(); width * height];
        for object in self.tile_objects(false) {
            let tile = |low: f32, high: f32| (((low + high) / 2.0 + 360.0) / 18.0).floor();
            let (column, row) = (tile(object.low[0], object.high[0]), tile(object.low[2], object.high[2]));
            if column >= 0.0 && row >= 0.0 && (column as usize) < width && (row as usize) < height {
                let mut names: Vec<&str> = object.parts.iter().map(|(m, _)| self.original.meshes[*m].1.material.as_str()).collect();
                names.sort_unstable();
                looks[row as usize * width + column as usize] = names.join("+");
            }
        }
        for i in self.instances.iter().filter(|i| !i.deleted) {
            let Some((column, row)) = i.replaces.filter(|&(c, r)| c < width && r < height) else { continue };
            let Some(object) = &self.clusters[i.cluster].foreign else { continue };
            let mut names: Vec<&str> = object.parts.iter().map(|p| p.material.as_str()).collect();
            names.sort_unstable();
            looks[row * width + column] = names.join("+");
        }
        looks
    }

    /// Starts a stroke of the brush. All the tiles that the brush changes
    /// until `end_stroke` make one step for the undo.
    pub fn begin_stroke(&mut self) {
        if self.stroke.is_none() {
            self.stroke = Some((self.instances.clone(), self.tiles.clone()));
        }
    }

    /// Gives a value to the tiles of a square. Returns true when a tile
    /// changed. The size is the side of the square, in tiles.
    pub fn paint(&mut self, column: usize, row: usize, size: usize, value: u32) -> bool {
        let (width, height) = self.grid;
        let mut changed = false;
        let first = size.saturating_sub(1) / 2;
        for r in row.saturating_sub(first)..(row + size - first).min(height) {
            for c in column.saturating_sub(first)..(column + size - first).min(width) {
                if self.tiles[r * width + c] != value {
                    self.tiles[r * width + c] = value;
                    changed = true;
                }
            }
        }
        if changed {
            let _ = self.built.set_attributes(&Attributes { width, height, cells: self.tiles.clone() });
        }
        changed
    }

    pub fn end_stroke(&mut self) {
        if let Some(before) = self.stroke.take() {
            if before.1 != self.tiles {
                self.undo.push(before);
                self.redo.clear();
            }
        }
    }

    /// The names of the meshes that an object uses.
    pub fn cluster_materials(&self, cluster: usize) -> Vec<String> {
        let c = &self.clusters[cluster];
        let mut names: Vec<String> = match &c.foreign {
            Some(object) => object.parts.iter().map(|p| p.material.clone()).collect(),
            None => c.parts.iter().map(|(m, _)| self.original.meshes[*m].1.material.clone()).collect(),
        };
        names.dedup();
        names
    }

    /// An object, with the data of its vertices, to put it in another block.
    fn portable_of_cluster(&self, cluster: usize) -> Result<Portable, String> {
        let c = &self.clusters[cluster];
        if let Some(object) = &c.foreign {
            return Ok(object.clone());
        }
        let block = if self.from_archive { self.original.id } else { NO_ORIGIN };
        self.original.portable((block, cluster), &c.parts, c.low, c.high)
    }

    /// Says whether the block has, for each piece of an object, a mesh with
    /// the same shape of vertices (needed to add the piece).
    pub fn has_layouts(&self, object: &Portable) -> bool {
        // A piece whose material the block has can take the shape of its mesh.
        object.parts.iter().all(|p| self.original.meshes.iter().any(|(part, m)| *part == 1 && (m.places.layout == p.layout || m.material == p.material)))
    }

    /// Says whether this block can take an object from a block.
    pub fn can_import(&self, object: &Portable) -> Result<(), String> {
        self.original.can_host(object)
    }

    /// For the checks of the tool: the object with this number.
    pub fn portable_of_cluster_for_test(&self, cluster: usize) -> Result<Portable, String> {
        self.portable_of_cluster(cluster)
    }

    /// Several objects as one: the pieces that use the same mesh are joined.
    /// The object is as it is in the original block. It cannot be found again
    /// from a project, so its origin is not a block of the archive.
    pub fn portable_of_many(&self, instances: &[usize]) -> Result<Portable, String> {
        let mut joined: Option<Portable> = None;
        for &i in instances {
            let object = self.portable_of(i)?;
            let Some(all) = joined.as_mut() else {
                joined = Some(object);
                continue;
            };
            for a in 0..3 {
                all.low[a] = all.low[a].min(object.low[a]);
                all.high[a] = all.high[a].max(object.high[a]);
            }
            for piece in object.parts {
                match all.parts.iter_mut().find(|p| p.material == piece.material && p.layout == piece.layout) {
                    Some(target) => {
                        let first = (target.vertices.len() / target.stride) as u32;
                        target.vertices.extend_from_slice(&piece.vertices);
                        target.indices.extend(piece.indices.iter().map(|&i| first + i));
                    }
                    None => all.parts.push(piece),
                }
            }
            all.origin = (NO_ORIGIN, 0);
        }
        joined.ok_or_else(|| "nothing is selected".to_string())
    }

    /// The instances whose centre is in the box of the selection, seen from above (with a gap):
    /// the pieces of a building that the cutting into objects left apart.
    pub fn neighbours(&self, selection: &[usize], gap: f32) -> Vec<usize> {
        let Some((mut low, mut high)) = selection.iter().map(|&i| self.instance_bounds(i)).reduce(|a, b| {
            let (mut low, mut high) = a;
            for axis in 0..3 {
                low[axis] = low[axis].min(b.0[axis]);
                high[axis] = high[axis].max(b.1[axis]);
            }
            (low, high)
        }) else {
            return Vec::new();
        };
        low[0] -= gap;
        low[2] -= gap;
        high[0] += gap;
        high[2] += gap;
        (0..self.instances.len())
            .filter(|i| !selection.contains(i) && !self.instances[*i].deleted)
            .filter(|&i| {
                // The centre of the piece is in the box of the selection. A
                // large decoration of the ground (a border of grass) has a box
                // that touches many buildings, but its centre is elsewhere.
                let (l, h) = self.instance_bounds(i);
                let (cx, cz) = ((l[0] + h[0]) / 2.0, (l[2] + h[2]) / 2.0);
                cx >= low[0] && cx <= high[0] && cz >= low[2] && cz <= high[2]
            })
            .collect()
    }

    /// The object of an instance, as it is in the original block.
    pub fn portable_of(&self, instance: usize) -> Result<Portable, String> {
        let i = &self.instances[instance];
        if i.only.is_none() || self.clusters[i.cluster].foreign.is_some() {
            return self.portable_of_cluster(i.cluster);
        }
        // A part of a piece cannot be found again from a project.
        let parts: Vec<(usize, Vec<usize>)> = self.active_parts(i).into_iter().cloned().collect();
        let (low, high) = self.base_bounds(i);
        self.original.portable((NO_ORIGIN, i.cluster), &parts, low, high)
    }

    /// Puts an object that comes from a block in this block, as a copy at the
    /// place where it was. Returns the number of the new instance. The block
    /// must have the meshes that the object uses, with the same vertices.
    pub fn import(&mut self, object: Portable) -> Result<usize, String> {
        let cluster = self.clusters.len();
        self.clusters.push(Cluster { parts: Vec::new(), low: object.low, high: object.high, foreign: Some(object) });
        let result = self.change(|v| v.push(Instance { cluster, offset: [0.0; 3], yaw: 0.0, scale: ONE, copy: true, deleted: false, only: None, replaces: None }));
        if let Err(message) = result {
            self.clusters.pop();
            return Err(message);
        }
        Ok(self.instances.len() - 1)
    }

    /// Puts a ground tile in the tile (column, row): the ground that was
    /// there is removed and the new piece takes its place. A tile that was
    /// put there before is taken away. `ground` is the height to give to the
    /// middle of the piece (None: the height it had).
    pub fn stamp_tile(&mut self, mut object: Portable, column: usize, row: usize, ground: Option<f32>) -> Result<usize, String> {
        // The tall grass is cut in bands of five tiles, one mesh for each band.
        // A band that the block does not have is replaced by the nearest band that it has.
        if object.parts.iter().any(|p| is_grass_material(&p.material)) {
            let want = row / 5;
            let bands: Vec<(usize, String)> = self
                .original
                .meshes
                .iter()
                .filter(|(part, mesh)| *part == GRASS_PART && is_grass_material(&mesh.material))
                .map(|(_, mesh)| (mesh.material[3..4].parse::<usize>().unwrap_or(0), mesh.material.clone()))
                .collect();
            let Some((_, name)) = bands.iter().min_by_key(|(band, _)| band.abs_diff(want)) else {
                return Err("this block has no tall grass model, and the tool cannot make one yet".into());
            };
            for part in object.parts.iter_mut().filter(|p| is_grass_material(&p.material)) {
                part.material = name.clone();
            }
            // The grass of some blocks has a normal at each vertex, the grass of others has none.
            self.original.fit(&mut object);
        }
        let new_grass = grass_only(&object);
        // The grass has to go in a mesh of grass that the block has. A tile of ground that the
        // block cannot host gets its own meshes (as an object from another block does).
        if new_grass && !object.parts.is_empty() {
            self.original.can_host(&object)?;
        }
        let cluster = self.clusters.len();
        let (low, high) = (object.low, object.high);
        self.clusters.push(Cluster { parts: Vec::new(), low, high, foreign: Some(object) });
        let source = (
            ((low[0] + high[0]) / 2.0 + 360.0).div_euclid(18.0),
            ((low[2] + high[2]) / 2.0 + 360.0).div_euclid(18.0),
        );
        let delta = [
            18.0 * (column as f32 - source.0),
            ground.map_or(0.0, |g| g - if new_grass { low[1] } else { (low[1] + high[1]) / 2.0 }),
            18.0 * (row as f32 - source.1),
        ];
        // A tile of ground takes away what was put on the tile; the grass takes away only the grass.
        let grassy: Vec<bool> = (0..self.clusters.len()).map(|c| self.cluster_is_grass(c)).collect();
        let result = self.change(|v| {
            for i in v.iter_mut() {
                if i.copy && i.replaces == Some((column, row)) && (!new_grass || grassy[i.cluster]) {
                    i.deleted = true;
                }
            }
            v.push(Instance { cluster, offset: delta, yaw: 0.0, scale: ONE, copy: true, deleted: false, only: None, replaces: Some((column, row)) });
        });
        match result {
            Ok(()) => Ok(self.instances.len() - 1),
            Err(message) => {
                self.clusters.pop();
                Err(message)
            }
        }
    }

    /// Takes all the tall grass of the block away (one step for the undo).
    pub fn clear_grass(&mut self) -> Result<(), String> {
        let (width, height) = self.grid;
        let cluster = self.clusters.len();
        let nothing = Portable { origin: (crate::edit::NO_ORIGIN, 0), low: [0.0; 3], high: [0.0; 3], parts: Vec::new() };
        self.clusters.push(Cluster { parts: Vec::new(), low: [0.0; 3], high: [0.0; 3], foreign: Some(nothing) });
        let result = self.change(|v| {
            for row in 0..height {
                for column in 0..width {
                    v.push(Instance { cluster, offset: [0.0; 3], yaw: 0.0, scale: ONE, copy: true, deleted: false, only: None, replaces: Some((column, row)) });
                }
            }
        });
        if result.is_err() {
            self.clusters.pop();
        }
        result
    }

    /// True when the cluster is made of tall grass only (or of nothing).
    fn cluster_is_grass(&self, cluster: usize) -> bool {
        self.clusters[cluster].foreign.as_ref().map_or(false, |o| grass_only(o) && o.origin != LEDGE_ERASER && o.origin != FLATTEN_MARK && o.origin != RAISE_MARK && o.origin != PLAIN_MARK)
    }

    fn cluster_is_raise(&self, cluster: usize) -> bool {
        self.clusters[cluster].foreign.as_ref().map_or(false, |o| o.parts.is_empty() && o.origin == RAISE_MARK)
    }

    /// Lifts (or lowers, with a negative `delta`) corners (column, row) of the tiles of the
    /// ground, 0 to 40 on each side. The ground around follows (the tiles slope). The change adds
    /// up with the earlier ones.
    pub fn raise_corners(&mut self, corners: &[(usize, usize)], delta: f32) -> Result<(), String> {
        let corners: Vec<(usize, usize)> = corners.iter().copied().filter(|&(c, r)| c <= self.grid.0 && r <= self.grid.1).collect();
        if corners.is_empty() {
            return Err("these corners are outside of the block".into());
        }
        let cluster = match (0..self.clusters.len()).find(|&c| self.cluster_is_raise(c)) {
            Some(c) => c,
            None => {
                let nothing = Portable { origin: RAISE_MARK, low: [0.0; 3], high: [0.0; 3], parts: Vec::new() };
                self.clusters.push(Cluster { parts: Vec::new(), low: [0.0; 3], high: [0.0; 3], foreign: Some(nothing) });
                self.clusters.len() - 1
            }
        };
        self.change(|v| {
            for &(column, row) in &corners {
                if let Some(i) = v.iter_mut().find(|i| i.cluster == cluster && i.copy && !i.deleted && i.replaces == Some((column, row))) {
                    i.offset[1] += delta;
                } else {
                    v.push(Instance { cluster, offset: [0.0, delta, 0.0], yaw: 0.0, scale: ONE, copy: true, deleted: false, only: None, replaces: Some((column, row)) });
                }
            }
        })
    }

    fn cluster_is_plain(&self, cluster: usize) -> bool {
        self.clusters[cluster].foreign.as_ref().is_some_and(|o| o.parts.is_empty() && o.origin == PLAIN_MARK)
    }

    /// Makes the grass of the whole block one plain light grass (one step for the undo), see
    /// `EditableBlock::plain_ground`. What is drawn afterwards keeps its own colors.
    pub fn plain_ground(&mut self) -> Result<(), String> {
        if self.instances.iter().any(|i| i.copy && !i.deleted && self.cluster_is_plain(i.cluster)) {
            return Ok(());
        }
        // Fails here, with its reason, on a block that does not have this grass.
        self.original.clone().plain_ground()?;
        let cluster = self.clusters.len();
        let nothing = Portable { origin: PLAIN_MARK, low: [0.0; 3], high: [0.0; 3], parts: Vec::new() };
        self.clusters.push(Cluster { parts: Vec::new(), low: [0.0; 3], high: [0.0; 3], foreign: Some(nothing) });
        let result = self.change(|v| v.push(Instance { cluster, offset: [0.0; 3], yaw: 0.0, scale: ONE, copy: true, deleted: false, only: None, replaces: Some((usize::MAX, 0)) }));
        if result.is_err() {
            self.clusters.pop();
        }
        result
    }

    fn cluster_is_flatten(&self, cluster: usize) -> bool {
        self.clusters[cluster].foreign.as_ref().map_or(false, |o| o.parts.is_empty() && o.origin == FLATTEN_MARK)
    }

    /// Makes all the ground of the block flat (one step for the undo): the borders between the
    /// tiles that one can walk on and the others, and the slopes, go away. The objects stay where they are.
    pub fn flatten_ground(&mut self) -> Result<(), String> {
        if self.instances.iter().any(|i| i.copy && !i.deleted && self.cluster_is_flatten(i.cluster)) {
            return Ok(());
        }
        let cluster = self.clusters.len();
        let nothing = Portable { origin: FLATTEN_MARK, low: [0.0; 3], high: [0.0; 3], parts: Vec::new() };
        self.clusters.push(Cluster { parts: Vec::new(), low: [0.0; 3], high: [0.0; 3], foreign: Some(nothing) });
        let result = self.change(|v| v.push(Instance { cluster, offset: [0.0; 3], yaw: 0.0, scale: ONE, copy: true, deleted: false, only: None, replaces: Some((usize::MAX, 0)) }));
        if result.is_err() {
            self.clusters.pop();
        }
        result
    }

    /// True when the cluster only takes the ledge models away from the tile.
    fn cluster_is_ledge_eraser(&self, cluster: usize) -> bool {
        self.clusters[cluster].foreign.as_ref().map_or(false, |o| o.parts.is_empty() && o.origin == LEDGE_ERASER)
    }

    /// Takes the models of all the ledges of the block away (one step for the undo).
    pub fn clear_ledges(&mut self) -> Result<(), String> {
        let (width, height) = self.grid;
        let cluster = self.clusters.len();
        let nothing = Portable { origin: LEDGE_ERASER, low: [0.0; 3], high: [0.0; 3], parts: Vec::new() };
        self.clusters.push(Cluster { parts: Vec::new(), low: [0.0; 3], high: [0.0; 3], foreign: Some(nothing) });
        let result = self.change(|v| {
            for row in 0..height {
                for column in 0..width {
                    v.push(Instance { cluster, offset: [0.0; 3], yaw: 0.0, scale: ONE, copy: true, deleted: false, only: None, replaces: Some((column, row)) });
                }
            }
        });
        if result.is_err() {
            self.clusters.pop();
        }
        result
    }

    /// The tall grass of one tile, taken from this block: the piece that the
    /// grass tool puts on the ground. None when the block has no tall grass.
    pub fn grass_sample(&self) -> Option<Portable> {
        let mut found: Vec<(usize, CatalogObject)> = Vec::new();
        for object in self.tile_objects(true) {
            let parts: Vec<(usize, Vec<usize>)> =
                object.parts.iter().filter(|(m, _)| self.original.meshes[*m].0 == GRASS_PART).cloned().collect();
            if parts.is_empty() {
                continue;
            }
            let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
            for (m, vertices) in &parts {
                let (l, h) = bounds(&self.original.meshes[*m].1, vertices);
                for a in 0..3 {
                    low[a] = low[a].min(l[a]);
                    high[a] = high[a].max(h[a]);
                }
            }
            let count = parts.iter().map(|(_, v)| v.len()).sum();
            found.push((count, CatalogObject { parts, low, high }));
        }
        // The tile that most tiles look like (the ones at the edge have less).
        let mut counts: std::collections::HashMap<usize, usize> = Default::default();
        for (n, _) in &found {
            *counts.entry(*n).or_default() += 1;
        }
        let best = counts.into_iter().max_by_key(|&(n, times)| (times, n))?.0;
        let index = found.iter().position(|(n, _)| *n == best)?;
        self.portable_of_catalog(&found[index].1, index).ok()
    }

    /// The tall grass of one tile of this block whose vertices point in `place` (column, row, end column, end row, in
    /// eighths of the picture): the tile that most tiles look like. With `with`, only a tile that also has vertices
    /// that point there.
    pub fn grass_of(&self, place: [u32; 4], with: Option<[u32; 4]>) -> Option<Portable> {
        let [left, top, right, bottom] = place.map(|n| n as f32 / 8.0);
        let mut wanted: std::collections::HashSet<(i32, i32)> = Default::default();
        type Tile = std::collections::BTreeMap<usize, Vec<usize>>;
        let mut tiles: std::collections::BTreeMap<(i32, i32), (usize, Tile)> = Default::default();
        for (index, (part, mesh)) in self.original.meshes.iter().enumerate() {
            if *part != GRASS_PART || !is_grass_material(&mesh.material) {
                continue;
            }
            for triangle in mesh.indices.chunks_exact(3) {
                let mean = |values: [f32; 3]| (values[0] + values[1] + values[2]) / 3.0;
                let corner = |i: usize| triangle[i] as usize;
                let uv = [0, 1].map(|a| mean([0, 1, 2].map(|i| mesh.uvs.get(corner(i)).map_or(0.0, |uv| uv[a]))));
                if uv[0] < left || uv[0] > right || uv[1] < top || uv[1] > bottom {
                    continue;
                }
                let middle = [0, 2].map(|a| mean([0, 1, 2].map(|i| mesh.positions[corner(i)][a])));
                let cell = (((middle[0] + 360.0) / 18.0).floor() as i32, ((middle[1] + 360.0) / 18.0).floor() as i32);
                if with.is_some_and(|[l, t, r, b]| uv[0] >= l as f32 / 8.0 && uv[0] <= r as f32 / 8.0 && uv[1] >= t as f32 / 8.0 && uv[1] <= b as f32 / 8.0) {
                    wanted.insert(cell);
                }
                let tile = tiles.entry(cell).or_default();
                tile.0 += 1;
                tile.1.entry(index).or_default().extend(triangle.iter().map(|&v| v as usize));
            }
        }
        if with.is_some() {
            tiles.retain(|cell, _| wanted.contains(cell));
        }
        let mut counts: std::collections::HashMap<usize, usize> = Default::default();
        // A blade of the long grass goes over the edge of its tile: many tiles only have a few triangles of their
        // neighbours. Only the tiles that are at least half full are counted.
        let most = tiles.values().map(|tile| tile.0).max()?;
        for (count, _) in tiles.values().filter(|tile| tile.0 * 2 >= most) {
            *counts.entry(*count).or_default() += 1;
        }
        let best = counts.into_iter().max_by_key(|&(count, times)| (times, count))?.0;
        let (&(column, row), (_, meshes)) = tiles.iter().find(|(_, tile)| tile.0 == best)?;
        let (mut low, mut high) = (f32::MAX, f32::MIN);
        for (&mesh, vertices) in meshes {
            for &v in vertices {
                let y = self.original.meshes[mesh].1.positions[v][1];
                (low, high) = (low.min(y), high.max(y));
            }
        }
        let groups: Vec<(usize, Vec<usize>)> = meshes.iter().map(|(&mesh, vertices)| (mesh, vertices.iter().copied().collect::<std::collections::BTreeSet<_>>().into_iter().collect())).collect();
        let corner = [-360.0 + 18.0 * column as f32, -360.0 + 18.0 * row as f32];
        self.original.portable((crate::edit::NO_ORIGIN, 0), &groups, [corner[0], low, corner[1]], [corner[0] + 18.0, high, corner[1] + 18.0]).ok()
    }

    /// The name of the picture of the tall grass of this block. None when the block has no mesh for tall grass.
    pub fn grass_picture(&self) -> Option<String> {
        self.original.meshes.iter().find(|(part, mesh)| *part == GRASS_PART && is_grass_material(&mesh.material)).map(|(_, mesh)| crate::data::picture_of(mesh).to_string())
    }

    /// Says whether this block can take `count` copies of a tile: the tiles must go in meshes
    /// that the block has, and that can hold all of them (else each tile would need its own mesh).
    pub fn fill_check(&self, object: &Portable, count: usize) -> Result<(), String> {
        let _ = count;
        if !self.has_layouts(object) {
            return Err("this block has no mesh with the vertices of this tile: choose a tile that the catalogue shows with \"Only the models that this block can take\"".into());
        }
        Ok(())
    }

    /// Puts the same tile of ground on many tiles at once (one step for the undo).
    /// `cells` are the tiles (column, row) with the height of the ground in each.
    pub fn stamp_tiles(&mut self, object: Portable, cells: &[(usize, usize, f32)]) -> Result<usize, String> {
        if cells.is_empty() {
            return Err("no tile to fill".into());
        }
        if grass_only(&object) {
            return Err("the grass is put with the grass tool".into());
        }
        self.fill_check(&object, cells.len())?;
        let cluster = self.clusters.len();
        let (low, high) = (object.low, object.high);
        self.clusters.push(Cluster { parts: Vec::new(), low, high, foreign: Some(object) });
        let source = (((low[0] + high[0]) / 2.0 + 360.0).div_euclid(18.0), ((low[2] + high[2]) / 2.0 + 360.0).div_euclid(18.0));
        let middle = (low[1] + high[1]) / 2.0;
        let wanted: std::collections::HashSet<(usize, usize)> = cells.iter().map(|&(c, r, _)| (c, r)).collect();
        let result = self.change(|v| {
            for i in v.iter_mut() {
                if i.copy && i.replaces.is_some_and(|cell| wanted.contains(&cell)) {
                    i.deleted = true;
                }
            }
            for &(column, row, ground) in cells {
                let offset = [18.0 * (column as f32 - source.0), ground - middle, 18.0 * (row as f32 - source.1)];
                v.push(Instance { cluster, offset, yaw: 0.0, scale: ONE, copy: true, deleted: false, only: None, replaces: Some((column, row)) });
            }
        });
        match result {
            Ok(()) => Ok(cells.len()),
            Err(message) => {
                self.clusters.pop();
                Err(message)
            }
        }
    }

    /// Puts tall grass on the tile (column, row), or takes the grass of the
    /// tile away (`sample` None). `ground` is the height of the ground.
    pub fn stamp_grass(&mut self, sample: Option<&Portable>, column: usize, row: usize, ground: f32) -> Result<usize, String> {
        let object = match sample {
            Some(sample) => sample.clone(),
            None => {
                let (x, z) = (-360.0 + 18.0 * column as f32 + 9.0, -360.0 + 18.0 * row as f32 + 9.0);
                Portable { origin: (crate::edit::NO_ORIGIN, 0), low: [x - 9.0, ground, z - 9.0], high: [x + 9.0, ground, z + 9.0], parts: Vec::new() }
            }
        };
        self.stamp_tile(object, column, row, Some(ground))
    }

    /// The ground of each tile: the triangles that are inside the tile, in
    /// all the meshes of the ground. A tile with pieces in several meshes
    /// (the grass and a path over it) is one object.
    pub fn tile_objects(&self, with_grass: bool) -> Vec<CatalogObject> {
        type Cell = (i32, i32);
        let mut per_tile: std::collections::BTreeMap<Cell, Vec<(usize, std::collections::BTreeSet<usize>)>> = Default::default();
        for (index, (part, mesh)) in self.original.meshes.iter().enumerate() {
            let grass = *part == GRASS_PART;
            if (*part != 1 && !(grass && with_grass)) || self.selectable[index] {
                continue;
            }
            let mut cells: std::collections::BTreeMap<Cell, std::collections::BTreeSet<usize>> = Default::default();
            for t in mesh.indices.chunks_exact(3) {
                let Some(p) = t.iter().map(|&k| mesh.positions.get(k as usize).copied()).collect::<Option<Vec<_>>>() else { continue };
                let cell = |v: f32| ((v + 360.0) / 18.0).floor() as i32;
                let home = (cell((p[0][0] + p[1][0] + p[2][0]) / 3.0), cell((p[0][2] + p[1][2] + p[2][2]) / 3.0));
                let (x0, z0) = (-360.0 + 18.0 * home.0 as f32, -360.0 + 18.0 * home.1 as f32);
                let fits = p.iter().all(|q| q[0] >= x0 - 0.05 && q[0] <= x0 + 18.05 && q[2] >= z0 - 0.05 && q[2] <= z0 + 18.05);
                // The tufts of the grass can go over the edge of their tile.
                if fits || grass {
                    cells.entry(home).or_default().extend(t.iter().map(|&k| k as usize));
                }
            }
            for (cell, vertices) in cells {
                per_tile.entry(cell).or_default().push((index, vertices));
            }
        }
        let mut found = Vec::new();
        for (_, pieces) in per_tile {
            let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
            let mut parts = Vec::new();
            for (index, vertices) in pieces {
                let vertices: Vec<usize> = vertices.into_iter().collect();
                let (l, h) = bounds(&self.original.meshes[index].1, &vertices);
                for a in 0..3 {
                    low[a] = low[a].min(l[a]);
                    high[a] = high[a].max(h[a]);
                }
                parts.push((index, vertices));
            }
            found.push(CatalogObject { parts, low, high });
        }
        found
    }

    /// The objects that a catalogue can show: the whole objects that are made of
    /// decoration meshes (trees, bushes: `chip_...`), and the buildings, that
    /// is the pieces of a family of meshes that touch each other. Each object
    /// is a list of meshes with the vertices of each, and a box.
    pub fn catalog_objects(&self) -> Vec<CatalogObject> {
        const GAP: f32 = 6.0;
        let mut found: Vec<CatalogObject> = Vec::new();
        let is_chip = |mesh: usize| self.original.meshes[mesh].1.material.starts_with("chip_");

        // The trees, the bushes: the objects of the first cutting.
        for (index, instance) in self.instances.iter().enumerate().take(self.native) {
            let parts = self.active_parts(instance);
            if parts.is_empty() || !parts.iter().all(|(m, _)| is_chip(*m)) {
                continue;
            }
            let _ = index;
            let (low, high) = self.base_bounds(instance);
            found.push(CatalogObject { parts: parts.into_iter().cloned().collect(), low, high });
        }

        // The buildings: for each family of meshes, the pieces that touch each other.
        let mut families: Vec<Vec<usize>> = Vec::new();
        for mesh in 0..self.original.meshes.len() {
            if !self.selectable[mesh] || is_chip(mesh) {
                continue;
            }
            if !families.iter().any(|f| f.contains(&mesh)) {
                families.push(self.family_meshes(mesh));
            }
        }
        for family in families {
            let candidates: Vec<(usize, ([f32; 3], [f32; 3]))> = (0..self.native)
                .filter_map(|i| self.box_in_meshes(i, &family).map(|b| (i, b)))
                .collect();
            let mut used = vec![false; candidates.len()];
            for start in 0..candidates.len() {
                if used[start] {
                    continue;
                }
                used[start] = true;
                let mut component = vec![start];
                let mut next = 0;
                while next < component.len() {
                    let current = candidates[component[next]].1;
                    next += 1;
                    for (k, (_, b)) in candidates.iter().enumerate() {
                        let touches = current.0[0] - GAP <= b.1[0]
                            && b.0[0] - GAP <= current.1[0]
                            && current.0[2] - GAP <= b.1[2]
                            && b.0[2] - GAP <= current.1[2];
                        if !used[k] && touches {
                            used[k] = true;
                            component.push(k);
                        }
                    }
                }
                // The vertices of the pieces, in the meshes of the family only.
                let mut parts: Vec<(usize, Vec<usize>)> = Vec::new();
                let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
                for &k in &component {
                    let instance = &self.instances[candidates[k].0];
                    for (mesh, vertices) in self.active_parts(instance) {
                        if !family.contains(mesh) {
                            continue;
                        }
                        let (l, h) = bounds(&self.original.meshes[*mesh].1, vertices);
                        for a in 0..3 {
                            low[a] = low[a].min(l[a]);
                            high[a] = high[a].max(h[a]);
                        }
                        match parts.iter_mut().find(|(m, _)| m == mesh) {
                            Some((_, existing)) => existing.extend(vertices),
                            None => parts.push((*mesh, vertices.clone())),
                        }
                    }
                }
                found.push(CatalogObject { parts, low, high });
            }
        }
        found
    }

    /// The shape of a catalogue object, to draw it in a list. The vertices of
    /// each part are in the same order as in `portable_of_catalog`.
    pub fn preview_of(&self, object: &CatalogObject) -> Vec<PreviewPart> {
        let mut parts = Vec::new();
        for (index, vertices) in &object.parts {
            let mesh = &self.original.meshes[*index].1;
            let chosen: std::collections::BTreeSet<usize> = vertices.iter().copied().collect();
            let local: std::collections::HashMap<usize, u32> =
                chosen.iter().enumerate().map(|(k, &v)| (v, k as u32)).collect();
            let mut indices = Vec::new();
            for t in mesh.indices.chunks_exact(3) {
                if t.iter().all(|&i| local.contains_key(&(i as usize))) {
                    indices.extend(t.iter().map(|&i| local[&(i as usize)]));
                }
            }
            parts.push(PreviewPart {
                picture: crate::data::picture_of(mesh).to_string(),
                positions: chosen.iter().map(|&v| mesh.positions.get(v).copied().unwrap_or([0.0; 3])).collect(),
                uvs: chosen.iter().map(|&v| mesh.uvs.get(v).copied().unwrap_or([0.0; 2])).collect(),
                indices,
            });
        }
        parts
    }

    /// The picture of some objects of the block (None when one of them was
    /// imported from another block: it has no model in this block to draw).
    pub fn preview_of_instances(&self, instances: &[usize], low: [f32; 3], high: [f32; 3]) -> Option<Vec<PreviewPart>> {
        let mut parts: Vec<(usize, Vec<usize>)> = Vec::new();
        for &i in instances {
            let instance = self.instances.get(i)?;
            if self.clusters[instance.cluster].foreign.is_some() {
                return None;
            }
            parts.extend(self.active_parts(instance).into_iter().cloned());
        }
        Some(self.preview_of(&CatalogObject { parts, low, high }))
    }

    /// The data of a catalogue object, to put it in another block.
    pub fn portable_of_catalog(&self, object: &CatalogObject, index: usize) -> Result<Portable, String> {
        // A catalogue object is not an object of the block, so a project cannot find it again.
        let _ = index;
        self.original.portable((NO_ORIGIN, 0), &object.parts, object.low, object.high)
    }

    /// The number of the block.
    pub fn block_id(&self) -> usize {
        self.original.id
    }

    /// The edit as text: what moved, what was deleted, the copies and the
    /// tiles that changed. The file has no data of the game.
    pub fn project_text(&self) -> Result<String, String> {
        use std::fmt::Write as _;
        let mut out = String::new();
        let _ = writeln!(out, "gen6-editor-project 1");
        let _ = writeln!(out, "block {}", self.original.id);
        let _ = writeln!(out, "objects {}", self.native);
        // The objects from other blocks: the project says where to find them.
        for cluster in &self.clusters[self.native..] {
            let Some(object) = &cluster.foreign else { continue };
            if object.origin.0 == NO_ORIGIN {
                return Err("an object comes from a block that was not in the archive, so the project cannot find it again".into());
            }
            let _ = writeln!(out, "import {} {}", object.origin.0, object.origin.1);
        }
        for instance in &self.instances {
            let [x, y, z] = instance.offset;
            let yaw = instance.yaw;
            // The size is written after the turn, only when it is not the one of the game.
            let size = if instance.scale == ONE { String::new() } else { format!(" {} {} {}", instance.scale[0], instance.scale[1], instance.scale[2]) };
            let changed = instance.offset != [0.0; 3] || yaw != 0.0 || instance.scale != ONE;
            if let Some(meshes) = &instance.only {
                // A part of a piece: the meshes that it holds, as a list.
                let list: Vec<String> = meshes.iter().map(|m| m.to_string()).collect();
                let list = if list.is_empty() { "-".to_string() } else { list.join(",") };
                if instance.copy {
                    let _ = writeln!(out, "mcopy {} {list} {x} {y} {z} {} {yaw}{size}", instance.cluster, u8::from(instance.deleted));
                } else if instance.deleted {
                    let _ = writeln!(out, "mdelete {} {list}", instance.cluster);
                } else if changed {
                    let _ = writeln!(out, "mmove {} {list} {x} {y} {z} {yaw}{size}", instance.cluster);
                }
                continue;
            }
            if instance.copy {
                let _ = writeln!(out, "copy {} {x} {y} {z} {} {yaw}{size}", instance.cluster, u8::from(instance.deleted));
            } else if instance.deleted {
                let _ = writeln!(out, "delete {}", instance.cluster);
            } else if changed {
                let _ = writeln!(out, "move {} {x} {y} {z} {yaw}{size}", instance.cluster);
            }
        }
        for (i, (now, before)) in self.props.iter().zip(&self.original_props).enumerate() {
            if now != before {
                let _ = writeln!(out, "door {i} {} {} {} {}", now.x, now.y, now.z, now.kind);
            }
        }
        for (i, (now, before)) in self.tiles.iter().zip(&self.original_tiles).enumerate() {
            if now != before {
                let _ = writeln!(out, "tile {i} {now:08x}");
            }
        }
        Ok(out)
    }

    /// Takes the edit from a text that `project_text` wrote. The undo list
    /// starts again. When the text does not fit this block, nothing changes.
    pub fn load_project(&mut self, text: &str) -> Result<(), String> {
        let mut lines = text.lines();
        if !matches!(lines.next(), Some("gen6-editor-project 1") | Some("map-studio-project 1")) {
            return Err("this is not a project of Gen6 Editor".into());
        }
        let mut instances: Vec<Instance> = (0..self.native)
            .map(|cluster| Instance { cluster, offset: [0.0; 3], yaw: 0.0, scale: ONE, copy: false, deleted: false, only: None, replaces: None })
            .collect();
        let mut tiles = self.original_tiles.clone();
        let mut props = self.original_props.clone();
        let mut imported: Vec<Cluster> = Vec::new();
        // The parts of pieces: (kind, cluster, meshes, offset, yaw, size, deleted).
        let mut masked: Vec<(String, usize, Vec<usize>, [f32; 3], f32, [f32; 3], bool)> = Vec::new();
        let number = |word: Option<&str>| -> Result<f32, String> {
            word.and_then(|w| w.parse().ok()).ok_or_else(|| "a number is wrong in the project".to_string())
        };
        for line in lines {
            let mut words = line.split_whitespace();
            match words.next() {
                Some("block") => {
                    if number(words.next())? as usize != self.original.id {
                        return Err("this project is for another block".into());
                    }
                }
                Some("objects") => {
                    let count = number(words.next())? as usize;
                    if count != self.native {
                        return Err(format!(
                            "the project has {count} objects and this block has {}: the objects were cut another way",
                            self.native
                        ));
                    }
                }
                Some("import") => {
                    let (block, cluster) = (number(words.next())? as usize, number(words.next())? as usize);
                    let source = Editor::new(&self.arc_dir, block)?;
                    if cluster >= source.native {
                        return Err("an object to import does not exist".into());
                    }
                    let object = source.portable_of_cluster(cluster)?;
                    self.original.can_host(&object)?;
                    imported.push(Cluster { parts: Vec::new(), low: object.low, high: object.high, foreign: Some(object) });
                }
                Some(kind @ ("move" | "delete" | "copy")) => {
                    let cluster = number(words.next())? as usize;
                    if cluster >= self.native + imported.len() {
                        return Err("an object of the project does not exist".into());
                    }
                    if kind == "delete" {
                        instances[cluster].deleted = true;
                        continue;
                    }
                    let offset = [number(words.next())?, number(words.next())?, number(words.next())?];
                    if kind == "move" {
                        instances[cluster].offset = offset;
                        // A project of an older version has no turn.
                        instances[cluster].yaw = words.next().and_then(|w| w.parse().ok()).unwrap_or(0.0);
                        instances[cluster].scale = scale_of(&mut words);
                    } else {
                        let deleted = number(words.next())? != 0.0;
                        let yaw = words.next().and_then(|w| w.parse().ok()).unwrap_or(0.0);
                        instances.push(Instance { cluster, offset, yaw, scale: scale_of(&mut words), copy: true, deleted, only: None, replaces: None });
                    }
                }
                Some(kind @ ("mmove" | "mdelete" | "mcopy")) => {
                    let cluster = number(words.next())? as usize;
                    if cluster >= self.native + imported.len() {
                        return Err("an object of the project does not exist".into());
                    }
                    let list = words.next().ok_or("a list of meshes is missing in the project")?;
                    let meshes: Vec<usize> = if list == "-" {
                        Vec::new()
                    } else {
                        list.split(',').map(|m| m.parse().map_err(|_| "a mesh is wrong in the project".to_string())).collect::<Result<_, _>>()?
                    };
                    let (mut offset, mut yaw, mut scale, mut deleted) = ([0.0; 3], 0.0, ONE, kind == "mdelete");
                    if kind != "mdelete" {
                        offset = [number(words.next())?, number(words.next())?, number(words.next())?];
                        if kind == "mcopy" {
                            deleted = number(words.next())? != 0.0;
                        }
                        yaw = words.next().and_then(|w| w.parse().ok()).unwrap_or(0.0);
                        scale = scale_of(&mut words);
                    }
                    masked.push((kind.to_string(), cluster, meshes, offset, yaw, scale, deleted));
                }
                Some("door") => {
                    let index = number(words.next())? as usize;
                    let door = props.get_mut(index).ok_or("a door of the project does not exist")?;
                    door.x = number(words.next())?;
                    door.y = number(words.next())?;
                    door.z = number(words.next())?;
                    if let Some(kind) = words.next().and_then(|w| w.parse().ok()) {
                        door.kind = kind;
                    }
                }
                Some("tile") => {
                    let index = number(words.next())? as usize;
                    let value = words.next().and_then(|w| u32::from_str_radix(w, 16).ok()).ok_or("a tile is wrong")?;
                    *tiles.get_mut(index).ok_or("a tile of the project does not exist")? = value;
                }
                Some(_) | None => {}
            }
        }
        // The parts of pieces. The instance of a piece keeps the meshes that no
        // line takes, and each line makes a new instance.
        let mut taken: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
        for (kind, cluster, meshes, ..) in &masked {
            if kind != "mcopy" {
                taken.entry(*cluster).or_default().extend(meshes);
            }
        }
        for (cluster, meshes) in &taken {
            if *cluster >= self.native {
                return Err("a part of an object that does not come from this block".into());
            }
            let all: Vec<usize> = self.clusters[*cluster].parts.iter().map(|p| p.0).collect();
            instances[*cluster].only = Some(all.into_iter().filter(|m| !meshes.contains(m)).collect());
        }
        for (kind, cluster, meshes, offset, yaw, scale, deleted) in masked {
            instances.push(Instance { cluster, offset, yaw, scale, copy: kind == "mcopy", deleted, only: Some(meshes), replaces: None });
        }
        let before = (std::mem::replace(&mut self.instances, instances), std::mem::replace(&mut self.tiles, tiles));
        let old_doors = std::mem::replace(&mut self.props, props);
        let old_imported = self.clusters.split_off(self.native);
        self.clusters.extend(imported);
        if let Err(message) = self.rebuild() {
            (self.instances, self.tiles) = before;
            self.props = old_doors;
            self.clusters.truncate(self.native);
            self.clusters.extend(old_imported);
            let _ = self.rebuild();
            return Err(message);
        }
        self.undo.clear();
        self.redo.clear();
        self.stroke = None;
        Ok(())
    }

    /// Tells the editor which tileset pack the block uses.
    pub fn tileset(&self) -> Option<usize> {
        self.tileset
    }

    pub fn set_tileset(&mut self, tileset: Option<usize>) {
        self.tileset = tileset;
    }

    /// Keeps pictures that an imported object needs.
    pub fn provide_pictures(&mut self, pictures: Vec<crate::bch_edit::TextureBlob>) {
        for p in pictures {
            if !self.pictures.iter().any(|q| q.name == p.name) {
                self.pictures.push(p);
            }
        }
    }

    /// Writes the block, as it is now, as another block (a copy with its own number). Returns the
    /// path of the file.
    pub fn export_as(&self, out_dir: &str, new_id: usize) -> Result<std::path::PathBuf, String> {
        let mut copy = self.built.clone();
        copy.id = new_id;
        copy.save(Path::new(out_dir).to_str().unwrap_or(out_dir))
    }

    /// Writes the block in the folder `land` of a folder of the SD card. When
    /// imported objects need pictures that the tileset of the block does not
    /// have, the tileset is written too, in the folder `area`.
    pub fn export(&self, out_dir: &str) -> Result<String, String> {
        let path = self.built.save(Path::new(out_dir).to_str().unwrap_or(out_dir))?;
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let mut message = format!("written {} ({} bytes)", path.display(), size);
        let loaded = self.built.compacted_pack()?.len();
        if loaded >= BLOCK_ROOM {
            message = format!("TOO BIG FOR THE GAME, it will freeze: this block takes {} KB and the game has room for {} KB. Take objects or tall grass away. {message}", loaded / 1024, BLOCK_ROOM / 1024);
        }
        if let Some(tileset) = self.tileset {
            if drop_unused_pictures(&self.arc_dir, out_dir, tileset)? {
                message += &format!("; tileset {tileset} is back to the one of the game, no block uses the added pictures");
            }
        }
        if let Some(tileset) = self.tileset {
            let (pack, compressed) = crate::data::tileset_pack_with_sd(&self.arc_dir, out_dir, tileset)?;
            let (_, parts) = gen6_core::bundle::split(&pack)?;
            let part = parts.get(crate::data::TILESET_PICTURES).ok_or("the tileset has no pictures")?;
            // The game stops when a picture of a material is not in the tileset. The list is taken from the files,
            // not from what was copied in this window: a tileset that was taken away took its pictures with it.
            let have: std::collections::HashSet<String> = crate::bch::Bch::parse(part)?.textures()?.into_iter().map(|t| t.name).collect();
            let mut wanted: Vec<crate::bch_edit::TextureBlob> = Vec::new();
            for name in self.shown_pictures()?.into_iter().filter(|name| !have.contains(name)) {
                let found = self.pictures.iter().find(|p| p.name == name).cloned().or_else(|| {
                    let donor = crate::data::tileset_with(&self.arc_dir, &name)?;
                    crate::data::tileset_texture_blobs(&self.arc_dir, donor, std::slice::from_ref(&name)).ok()?.pop()
                });
                match found {
                    Some(picture) => wanted.push(picture),
                    None => message = format!("THE GAME WILL FREEZE: the picture {name} is in no tileset. {message}"),
                }
            }
            if wanted.is_empty() {
                return Ok(message);
            }
            let bigger = crate::bch_edit::add_textures(part, &wanted)?;
            if bigger.len() != part.len() {
                let mut padded = bigger;
                padded.resize(padded.len().div_ceil(gen6_core::bundle::ALIGNMENT) * gen6_core::bundle::ALIGNMENT, 0);
                let made = gen6_core::bundle::replace_part(&pack, crate::data::TILESET_PICTURES, &padded)?;
                let bytes = if compressed { gen6_core::lz::compress_lz11(&made) } else { made };
                let folder = crate::plugin_dir::maps(out_dir, "area");
                std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
                gen6_core::write_whole(folder.join(format!("{tileset}.bin")), &bytes).map_err(|e| e.to_string())?;
                crate::edit::write_index(&folder, tileset, bytes.len())?;
                message += &format!("; tileset {tileset} written with the new pictures ({} bytes{})", bytes.len(), if bytes.len() > 860_000 { ", maybe too big for the game" } else { "" });
            }
        }
        Ok(message)
    }
}

impl Editor {
    /// The pictures of the materials of the meshes that have triangles, in the models of the block.
    fn shown_pictures(&self) -> Result<std::collections::BTreeSet<String>, String> {
        let pack = self.built.compacted_pack()?;
        let ranges = gen6_core::bundle::ranges(&pack)?;
        let mut names = std::collections::BTreeSet::new();
        for part in [1, GRASS_PART] {
            let Some(&(start, end)) = ranges.get(part).filter(|r| pack[r.0..r.1].starts_with(b"BCH\0")) else { continue };
            let model = gen6_core::model::parse_model(&pack[start..end])?;
            for material in &model.materials {
                if self.built.meshes.iter().any(|(p, m)| *p == part && m.material == material.name && !m.indices.is_empty()) {
                    names.extend(material.units.iter().map(|u| u.texture.clone()).filter(|name| !name.is_empty()));
                }
            }
        }
        Ok(names)
    }
}

/// The room that the game has for a block of the overworld, once it is not compressed.
const BLOCK_ROOM: usize = 0x10_0000;

/// Takes away the tileset that the tool wrote on the SD card when no block of the SD card shows one of the pictures
/// that it adds: more pictures than the game has can make it freeze. True when the file was taken away. A tileset whose
/// other parts are not the ones of the game, or that lacks a picture of the game, is kept.
fn drop_unused_pictures(arc_dir: &str, out_dir: &str, tileset: usize) -> Result<bool, String> {
    let folder = crate::plugin_dir::maps(out_dir, "area");
    let file = folder.join(format!("{tileset}.bin"));
    if !file.is_file() {
        return Ok(false);
    }
    let ours_pack = crate::data::tileset_pack_with_sd(arc_dir, out_dir, tileset)?.0;
    let game_pack = crate::data::tileset_pack(arc_dir, tileset)?.0;
    let (_, ours) = gen6_core::bundle::split(&ours_pack)?;
    let (_, game) = gen6_core::bundle::split(&game_pack)?;
    let pictures = crate::data::TILESET_PICTURES;
    if ours.len() != game.len() || ours.iter().zip(&game).enumerate().any(|(i, (a, b))| i != pictures && a != b) {
        return Ok(false);
    }
    let names = |part: &[u8]| Ok::<_, String>(crate::bch::Bch::parse(part)?.textures()?.into_iter().map(|t| t.name).collect::<std::collections::HashSet<String>>());
    let (mine, theirs) = (names(&ours[pictures])?, names(&game[pictures])?);
    if !theirs.is_subset(&mine) {
        return Ok(false);
    }
    let added: std::collections::HashSet<&String> = mine.difference(&theirs).collect();
    let blocks = std::fs::read_dir(crate::plugin_dir::maps(out_dir, "land")).map_err(|e| e.to_string())?;
    for path in blocks.flatten().map(|entry| entry.path()) {
        if path.file_name().is_some_and(|n| n == "index.bin") || path.extension().is_none_or(|e| e != "bin") {
            continue;
        }
        let block = crate::edit::EditableBlock::from_file(&path, 0)?;
        if block.meshes.iter().any(|(_, m)| !m.indices.is_empty() && added.contains(&m.texture)) {
            return Ok(false);
        }
    }
    std::fs::remove_file(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    crate::edit::remove_index(&folder, tileset)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_resized_object_is_written_bigger_and_kept_in_the_project() {
        let Ok(dir) = std::env::var("GEN6_DUMP") else { return };
        // The dump tells the game, and so the numbers of the archives.
        gen6_core::Dump::open(&dir).unwrap();
        let tall = |e: &super::Editor, i: usize| {
            let (low, high) = e.instance_bounds(i);
            high[1] - low[1]
        };
        let mut editor = (0..857).filter_map(|id| super::Editor::new_from_game(&dir, id).ok()).find(|e| e.instances.len() > 5).unwrap();
        let block = editor.block_id();
        let before = tall(&editor, 0);
        editor.change(|v| v[0].scale = [2.0; 3]).unwrap();
        assert!((tall(&editor, 0) - 2.0 * before).abs() < 0.1, "{} for {before}", tall(&editor, 0));
        let mut again = super::Editor::new_from_game(&dir, block).unwrap();
        again.load_project(&editor.project_text().unwrap()).unwrap();
        assert_eq!(again.instances[0].scale, [2.0; 3]);
        assert_eq!(again.built.to_bytes().unwrap(), editor.built.to_bytes().unwrap());
    }

    #[test]
    fn the_border_of_a_path_takes_the_shape_of_the_vertices_of_the_block() {
        let Ok(dir) = std::env::var("GEN6_DUMP") else { return };
        // The dump tells the game, and so the numbers of the archives.
        gen6_core::Dump::open(&dir).unwrap();
        // The strip of X and Y has a material of its own, which no block of the game has.
        if gen6_core::game::Game::current().is_x_y() {
            return;
        }
        let piece = super::border_piece(&dir).unwrap();
        // A block that has the decoration of the border, with its vertices made another way than the strip.
        let mut editor = (0..857)
            .filter_map(|id| super::Editor::new_from_game(&dir, id).ok())
            .find(|e| {
                let mut of_material = e.meshes().iter().filter(|(_, m)| m.material == piece.parts[0].material).peekable();
                of_material.peek().is_some() && of_material.all(|(_, m)| m.places.layout != piece.parts[0].layout)
            })
            .unwrap();
        let grid = editor.grid();
        let cells: std::collections::HashSet<(usize, usize)> = (10..14).flat_map(|c| (10..14).map(move |r| (c, r))).collect();
        let path: Vec<bool> = (0..grid.0 * grid.1).map(|i| cells.contains(&(i % grid.0, i / grid.0))).collect();
        assert!(editor.redraw_borders(&piece, &path, &cells, |_, _| 0.0).unwrap() > 0);
    }

    #[test]
    fn what_was_deleted_is_not_an_object_when_the_block_is_opened_again() {
        let Ok(dir) = std::env::var("GEN6_DUMP") else { return };
        // The dump tells the game, and so the numbers of the archives.
        gen6_core::Dump::open(&dir).unwrap();
        let count = |e: &super::Editor| e.instances.iter().filter(|i| !i.deleted && i.replaces.is_none()).count();
        let mut editor = (0..857).filter_map(|id| super::Editor::new_from_game(&dir, id).ok()).find(|e| count(e) > 5).unwrap();
        let block = editor.block_id();
        let all: std::collections::HashSet<(usize, usize)> = (0..40).flat_map(|c| (0..40).map(move |r| (c, r))).collect();
        editor.erase_tiles(&all).unwrap();
        let left = count(&editor);
        let file = std::env::temp_dir().join("gen6_deleted_objects.bin");
        std::fs::write(&file, editor.built.to_bytes().unwrap()).unwrap();
        let again = crate::edit::EditableBlock::from_file(&file, block).unwrap();
        let again = super::Editor::from_block(again, &dir, false).unwrap();
        assert!(count(&again) <= left, "{} objects for {left}", count(&again));
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn a_tileset_whose_added_pictures_no_block_shows_goes_back_to_the_game() {
        let Ok(dir) = std::env::var("GEN6_DUMP") else { return };
        // The dump tells the game, and so the numbers of the archives.
        gen6_core::Dump::open(&dir).unwrap();
        let out = std::env::temp_dir().join("gen6_unused_pictures");
        let _ = std::fs::remove_dir_all(&out);
        let out_dir = out.to_str().unwrap();
        let (area, land) = (crate::plugin_dir::maps(out_dir, "area"), crate::plugin_dir::maps(out_dir, "land"));
        std::fs::create_dir_all(&area).unwrap();
        std::fs::create_dir_all(&land).unwrap();
        // The tileset of the game with one picture of another tileset.
        let (pack, _) = crate::data::tileset_pack(&dir, 8).unwrap();
        let (_, parts) = gen6_core::bundle::split(&pack).unwrap();
        let part = &parts[crate::data::TILESET_PICTURES];
        let have = crate::data::tileset_textures(&dir, 8).unwrap();
        let other = crate::data::tileset_textures(&dir, 11).unwrap().into_keys().find(|name| !have.contains_key(name)).unwrap();
        let mut bigger = crate::bch_edit::add_textures(part, &crate::data::tileset_texture_blobs(&dir, 11, &[other]).unwrap()).unwrap();
        bigger.resize(bigger.len().div_ceil(gen6_core::bundle::ALIGNMENT) * gen6_core::bundle::ALIGNMENT, 0);
        let made = gen6_core::bundle::replace_part(&pack, crate::data::TILESET_PICTURES, &bigger).unwrap();
        std::fs::write(area.join("8.bin"), &made).unwrap();
        crate::edit::write_index(&area, 8, made.len()).unwrap();
        assert!(super::drop_unused_pictures(&dir, out_dir, 8).unwrap());
        assert!(!area.join("8.bin").exists() && !area.join("index.bin").exists());
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn tall_grass_takes_the_shape_of_the_grass_of_the_block() {
        let Ok(dir) = std::env::var("GEN6_DUMP") else { return };
        // The dump tells the game, and so the numbers of the archives.
        gen6_core::Dump::open(&dir).unwrap();
        let grass = |e: &super::Editor| e.meshes().iter().filter(|(_, m)| is_grass_material(&m.material)).map(|(_, m)| m.indices.len() / 3).sum::<usize>();
        let layout = |e: &super::Editor| e.meshes().iter().find(|(_, m)| is_grass_material(&m.material)).map(|(_, m)| m.places.layout.clone());
        let blocks = || (0..857).filter_map(|id| super::Editor::new_from_game(&dir, id).ok());
        let sample = blocks().find_map(|e| e.grass_sample()).unwrap();
        // A block whose grass is made another way than the one of the sample.
        let mut editor = blocks().find(|e| layout(e).is_some_and(|l| l != sample.parts[0].layout)).unwrap();
        // Without the grass that the block has: the tile of the test can have some.
        editor.clear_grass().unwrap();
        let before = grass(&editor);
        editor.stamp_grass(Some(&sample), 20, 20, 0.0).unwrap();
        assert!(grass(&editor) > before);
    }

    #[test]
    fn tall_grass_goes_on_past_a_full_mesh() {
        let Ok(dir) = std::env::var("GEN6_DUMP") else { return };
        // The dump tells the game, and so the numbers of the archives.
        gen6_core::Dump::open(&dir).unwrap();
        let blocks = || (0..400).filter_map(|block| super::Editor::new_from_game(&dir, block).ok());
        let sample = blocks().find_map(|e| e.grass_sample()).unwrap();
        // A block with a mesh of grass of small indices: it holds a few tiles only.
        let small = |e: &super::Editor| e.meshes().iter().any(|(p, m)| *p == super::GRASS_PART && m.places.index_width == 1 && !m.indices.is_empty());
        let mut editor = blocks().find(small).unwrap();
        let count = |e: &super::Editor| e.meshes().iter().filter(|(p, _)| *p == super::GRASS_PART).map(|(_, m)| m.indices.len() / 3).sum::<usize>();
        let before = count(&editor);
        let of_material = |e: &super::Editor, name: &str| e.meshes().iter().filter(|(p, m)| *p == super::GRASS_PART && m.material == name).map(|(_, m)| m.indices.len() / 3).sum::<usize>();
        let start = super::Editor::new_from_game(&dir, editor.block_id()).unwrap();
        for n in 0..30 {
            editor.stamp_grass(Some(&sample), 2 + n % 10, 15 + n / 10, 0.0).unwrap();
        }
        assert!(count(&editor) > before + 20 * sample.parts[0].indices.len() / 3);
        assert!(editor.built.problems(super::GRASS_PART).is_empty(), "{:?}", editor.built.problems(super::GRASS_PART));
        // One new mesh at most for each band of the block, not one for each tile.
        let meshes = editor.meshes().iter().filter(|(p, _)| *p == super::GRASS_PART).count();
        assert!(meshes <= 16, "{meshes}");
        // The grass that did not fit keeps the material of its band: the tiles are all in one band, so only one
        // material has more triangles than before.
        let grown: std::collections::BTreeSet<String> = editor
            .meshes()
            .iter()
            .filter(|(p, _)| *p == super::GRASS_PART)
            .map(|(_, m)| m.material.clone())
            .filter(|name| of_material(&editor, name) > of_material(&start, name))
            .collect();
        assert_eq!(grown.len(), 1, "{grown:?}");
    }

    #[test]
    fn a_picture_that_the_tileset_lacks_is_added_at_save() {
        let Ok(dir) = std::env::var("GEN6_DUMP") else { return };
        // The dump tells the game, and so the numbers of the archives.
        gen6_core::Dump::open(&dir).unwrap();
        let piece = super::stair_piece(&dir).unwrap();
        let out = std::env::temp_dir().join("gen6_missing_picture");
        let _ = std::fs::remove_dir_all(&out);
        std::fs::create_dir_all(&out).unwrap();
        let out_dir = out.to_str().unwrap();
        // Nothing gives the picture to the editor: the save finds it.
        let mut editor = super::Editor::new_from_game(&dir, 4).unwrap();
        editor.set_tileset(Some(8));
        editor.import(piece).unwrap();
        editor.export(out_dir).unwrap();
        let pack = crate::data::tileset_pack_with_sd(&dir, out_dir, 8).unwrap().0;
        let parts = gen6_core::bundle::split(&pack).unwrap().1;
        let pictures = crate::bch::Bch::parse(parts[crate::data::TILESET_PICTURES]).unwrap().textures().unwrap();
        assert!(pictures.iter().any(|p| p.name == super::stair_picture()));
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn a_block_has_nothing_to_save_until_it_changes() {
        let Ok(dir) = std::env::var("GEN6_DUMP") else { return };
        // The dump tells the game, and so the numbers of the archives.
        gen6_core::Dump::open(&dir).unwrap();
        let mut editor = super::Editor::new(&dir, 4).unwrap();
        editor.set_tileset(Some(8));
        assert!(!editor.pending(), "a block that only opens has no change");
        editor.import(super::stair_piece(&dir).unwrap()).unwrap();
        assert!(editor.pending());
        editor.mark_written();
        assert!(!editor.pending());
    }

    #[test]
    fn the_plain_grass_removes_the_shade_and_can_be_undone() {
        let Ok(dir) = std::env::var("GEN6_DUMP") else { return };
        // The dump tells the game, and so the numbers of the archives.
        gen6_core::Dump::open(&dir).unwrap();
        // The grass of X and Y has no shade painted on it.
        if gen6_core::game::Game::current().is_x_y() {
            return;
        }
        // The first block of the game whose grass has shade painted on it.
        let shaded = |editor: &super::Editor| editor.meshes().iter().any(|(_, m)| m.texture == "chip_kusa_a" && !m.indices.is_empty() && m.colors.iter().any(|&c| c != [255; 4]));
        let has_pale = |editor: &super::Editor| editor.meshes().iter().any(|(_, m)| m.texture == "chip_kusa_b" && !m.indices.is_empty());
        let mut editor = (0..400).filter_map(|block| super::Editor::new_from_game(&dir, block).ok()).find(|e| shaded(e) && has_pale(e)).unwrap();
        let pale = editor.meshes().iter().filter(|(_, m)| m.texture == "chip_kusa_b").map(|(_, m)| m.positions.len()).sum::<usize>();
        assert!(pale > 0);
        let grass = |editor: &super::Editor| editor.meshes().iter().filter(|(_, m)| m.texture == "chip_kusa_a").flat_map(|(_, m)| m.colors.clone()).collect::<Vec<_>>();
        let before = grass(&editor);
        assert!(before.iter().any(|&c| c != [255; 4]));
        editor.plain_ground().unwrap();
        assert!(grass(&editor).iter().all(|&c| c == [255; 4]));
        assert!(!has_pale(&editor));
        assert!(editor.pending());
        // The file that is written says the same: the patches are grass, with the picture placed as around them.
        let out = std::env::temp_dir().join(format!("gen6-plain-{}", std::process::id()));
        let block = editor.block_id();
        let file = editor.export_as(out.to_str().unwrap(), block).unwrap();
        let saved = crate::edit::EditableBlock::from_file(&file, block).unwrap();
        let _ = std::fs::remove_dir_all(&out);
        assert!(saved.meshes.iter().all(|(_, m)| m.texture != "chip_kusa_b" || m.indices.is_empty()));
        let mut seen = Vec::new();
        for (_, m) in saved.meshes.iter().filter(|(_, m)| m.texture == "chip_kusa_a" && !m.indices.is_empty()) {
            // The number of repeats of the picture for one unit of the ground, the same on every grass mesh.
            let (a, b) = (m.indices[0] as usize, m.indices.iter().map(|&i| i as usize).find(|&i| (m.positions[i][0] - m.positions[m.indices[0] as usize][0]).abs() > 1.0).unwrap());
            seen.push((m.uvs[b][0] - m.uvs[a][0]) / (m.positions[b][0] - m.positions[a][0]));
        }
        assert!(seen.len() > 1 && seen.iter().all(|s| (s - seen[0]).abs() < 0.001), "{seen:?}");
        editor.undo().unwrap();
        assert_eq!(grass(&editor), before);
    }

    use super::*;

    /// Where a vertex is, for the turn and the offset of an instance.
    fn place(base: [f32; 2], vertex: [f32; 3], yaw: f32, offset: [f32; 3]) -> [f32; 3] {
        let (sin, cos) = yaw.sin_cos();
        let (x, z) = (vertex[0] - base[0], vertex[2] - base[1]);
        [base[0] + cos * x - sin * z + offset[0], vertex[1] + offset[1], base[1] + sin * x + cos * z + offset[2]]
    }

    #[test]
    fn a_moved_object_goes_where_the_program_put_it() {
        let (base, centre, yaw, offset) = ([10.0, 20.0], [12.0, 3.0, 22.0], 0.3, [1.0, 2.0, 3.0]);
        let (target, turn) = ([50.0, 7.0, -4.0], 0.5_f32);
        let vertex = [13.0, 4.0, 25.0];
        // What the program wrote: the vertex turned around the centre, then moved with the centre.
        let before = place(base, vertex, yaw, offset);
        let (sin, cos) = turn.sin_cos();
        let (x, z) = (before[0] - centre[0], before[2] - centre[2]);
        let wanted = [target[0] + cos * x - sin * z, before[1] + target[1] - centre[1], target[2] + sin * x + cos * z];
        let after = place(base, vertex, yaw + turn, moved_offset(base, centre, offset, target, turn));
        for axis in 0..3 {
            assert!((after[axis] - wanted[axis]).abs() < 1e-3, "{after:?} {wanted:?}");
        }
    }

    #[test]
    fn no_move_and_no_turn_keep_the_offset() {
        let offset = [4.0, 5.0, 6.0];
        let same = moved_offset([1.0, 2.0], [3.0, 4.0, 5.0], offset, [3.0, 4.0, 5.0], 0.0);
        for axis in 0..3 {
            assert!((same[axis] - offset[axis]).abs() < 1e-5);
        }
    }
}
