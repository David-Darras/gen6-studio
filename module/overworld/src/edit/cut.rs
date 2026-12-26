//! Cuts the triangles of the ground at the sides of tiles. In Omega Ruby and Alpha Sapphire the ground has its own
//! triangles for each tile. In X and Y a triangle often covers several tiles: to take the ground of one tile away, the
//! parts of the triangle that are out of the tile must stay.

use std::collections::{BTreeMap, HashMap};

use super::{move_to_space, CopyRequest, EditableBlock, Piece, Portable, PortablePart, Pose, NO_ORIGIN, ONE};

/// A point of a triangle: the weight of each of its three corners.
type Weights = [f32; 3];

/// The part of a convex shape where `distance` is not negative.
fn clip(shape: &[Weights], distance: impl Fn(&Weights) -> f32) -> Vec<Weights> {
    let mut kept = Vec::new();
    for (i, a) in shape.iter().enumerate() {
        let b = &shape[(i + 1) % shape.len()];
        let (from, to) = (distance(a), distance(b));
        if from >= 0.0 {
            kept.push(*a);
        }
        if (from > 0.0 && to < 0.0) || (from < 0.0 && to > 0.0) {
            let t = from / (from - to);
            kept.push(std::array::from_fn(|k| a[k] + t * (b[k] - a[k])));
        }
    }
    kept
}

/// The place of a point, from the positions of the corners.
fn place(corners: &[[f32; 3]; 3], point: &Weights) -> [f32; 3] {
    std::array::from_fn(|a| (0..3).map(|k| point[k] * corners[k][a]).sum())
}

/// The surface of a shape seen from above.
fn surface(corners: &[[f32; 3]; 3], shape: &[Weights]) -> f32 {
    if shape.len() < 3 {
        return 0.0;
    }
    let points: Vec<[f32; 3]> = shape.iter().map(|p| place(corners, p)).collect();
    let twice: f32 = (0..points.len()).map(|i| (points[i], points[(i + 1) % points.len()])).map(|(a, b)| a[0] * b[2] - b[0] * a[2]).sum();
    twice.abs() / 2.0
}

/// What stays of a shape when the square from `low` to `low + 18` is taken away. None when the shape does not go in the
/// square: it then stays as it is.
fn outside(corners: &[[f32; 3]; 3], shape: &[Weights], low: [f32; 2]) -> Option<Vec<Vec<Weights>>> {
    let x = |p: &Weights| place(corners, p)[0];
    let z = |p: &Weights| place(corners, p)[2];
    let high = [low[0] + 18.0, low[1] + 18.0];
    let west = clip(shape, |p| low[0] - x(p));
    let east = clip(shape, |p| x(p) - high[0]);
    let middle = clip(&clip(shape, |p| x(p) - low[0]), |p| high[0] - x(p));
    let north = clip(&middle, |p| low[1] - z(p));
    let south = clip(&middle, |p| z(p) - high[1]);
    let inside = clip(&clip(&middle, |p| z(p) - low[1]), |p| high[1] - z(p));
    if surface(corners, &inside) < 0.01 {
        return None;
    }
    Some([west, east, north, south].into_iter().filter(|s| surface(corners, s) >= 0.01).collect())
}

/// The vertex at a point of a triangle: each number of the three corners, mixed. `formats` says how a vertex is made.
fn mix(vertices: [&[u8]; 3], formats: &[u32], point: &Weights) -> Vec<u8> {
    let mut made = vertices[0].to_vec();
    let mut at = 0;
    for &format in formats {
        let (numbers, size) = match format {
            11 => (3, 4),
            7 => (2, 4),
            _ => (4, 1),
        };
        for _ in 0..numbers {
            if size == 4 {
                let value: f32 = (0..3).map(|k| point[k] * f32::from_le_bytes(vertices[k][at..at + 4].try_into().unwrap_or_default())).sum();
                made[at..at + 4].copy_from_slice(&value.to_le_bytes());
            } else {
                let value: f32 = (0..3).map(|k| point[k] * f32::from(vertices[k][at])).sum();
                made[at] = value.round().clamp(0.0, 255.0) as u8;
            }
            at += size;
        }
    }
    made
}

/// The formats of the numbers of a vertex, from the description of a layout. None for a layout that the tool cannot mix.
fn formats(layout: &str, stride: usize) -> Option<Vec<u32>> {
    let list = layout.rsplit_once('[')?.1.trim_end_matches(']');
    let formats: Vec<u32> = list.split(',').map(|n| n.trim().parse().ok()).collect::<Option<_>>()?;
    let size: usize = formats.iter().map(|&f| match f {
        11 => 12,
        7 => 8,
        13 => 4,
        _ => stride + 1,
    }).sum();
    (size == stride).then_some(formats)
}

/// Moves a vertex made from the vertices of a mesh to the space of the model: the pieces are kept in it.
fn to_model(mesh: &crate::bch::Mesh, corner: usize, vertex: &mut [u8]) {
    let Some(space) = mesh.space(corner) else { return };
    let start = |at: usize| at - mesh.places.vertices_at - corner * mesh.places.stride;
    let Some(position) = mesh.position_offsets.get(corner).map(|&at| start(at)) else { return };
    move_to_space(vertex, position, mesh.normal_offsets.get(corner).map(|&at| start(at)), space);
}

impl EditableBlock {
    /// Takes away what the meshes `meshes` show on the tiles `cells` (column, row). The triangles that go out of a tile
    /// are cut at its sides. A mesh whose layout the tool does not know, or that cannot hold the new vertices, stays as
    /// it is: what is put on the tile covers it.
    pub fn cut_tiles(&mut self, meshes: &[usize], cells: &[(usize, usize)]) -> Result<(), String> {
        let lows: Vec<[f32; 2]> = cells.iter().map(|&(column, row)| [-360.0 + 18.0 * column as f32, -360.0 + 18.0 * row as f32]).collect();
        let mut by_part: BTreeMap<usize, BTreeMap<usize, Vec<(usize, Piece)>>> = BTreeMap::new();
        let mut requests: Vec<CopyRequest> = Vec::new();
        for &index in meshes {
            let (part, mesh) = self.meshes.get(index).ok_or("no such mesh")?;
            let (part, places) = (*part, &mesh.places);
            let (base, stride) = (self.ranges[part].0, places.stride);
            let Some(formats) = formats(&places.layout, stride) else { continue };
            let vertex = |v: u32| &self.pack[base + places.vertices_at + v as usize * stride..base + places.vertices_at + (v as usize + 1) * stride];
            let (mut kept, mut vertices, mut indices) = (Vec::new(), Vec::new(), Vec::new());
            let mut known: HashMap<Vec<u8>, u32> = HashMap::new();
            let mut changed = false;
            for t in mesh.indices.chunks_exact(3) {
                let corners: [[f32; 3]; 3] = std::array::from_fn(|k| mesh.positions.get(t[k] as usize).copied().unwrap_or([0.0; 3]));
                let mut shapes = vec![vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]];
                let mut cut = false;
                for &low in &lows {
                    let far = (0..2).any(|a| {
                        let axis = 2 * a;
                        corners.iter().all(|c| c[axis] <= low[a]) || corners.iter().all(|c| c[axis] >= low[a] + 18.0)
                    });
                    if far {
                        continue;
                    }
                    shapes = shapes
                        .into_iter()
                        .flat_map(|shape| match outside(&corners, &shape, low) {
                            Some(rest) => {
                                cut = true;
                                rest
                            }
                            None => vec![shape],
                        })
                        .collect();
                }
                if !cut {
                    kept.extend_from_slice(t);
                    continue;
                }
                changed = true;
                for shape in shapes {
                    let ids: Vec<u32> = shape
                        .iter()
                        .map(|point| {
                            let mut made = mix([vertex(t[0]), vertex(t[1]), vertex(t[2])], &formats, point);
                            to_model(mesh, t[0] as usize, &mut made);
                            *known.entry(made.clone()).or_insert_with(|| {
                                vertices.extend_from_slice(&made);
                                (vertices.len() / stride - 1) as u32
                            })
                        })
                        .collect();
                    for k in 1..ids.len() - 1 {
                        indices.extend([ids[0], ids[k], ids[k + 1]]);
                    }
                }
            }
            if !changed {
                continue;
            }
            let limit = if places.index_width == 2 { 65536 } else { 256 };
            if mesh.positions.len() + vertices.len() / stride > limit {
                continue;
            }
            let position_inside = mesh.position_offsets.first().map_or(0, |&at| at - places.vertices_at);
            let normal_inside = mesh.normal_offsets.first().map(|&at| at - places.vertices_at);
            let new_part = PortablePart {
                material: mesh.material.clone(),
                layout: places.layout.clone(),
                stride,
                position_inside,
                normal_inside,
                vertices,
                indices,
                group: mesh.group,
                blob: None,
            };
            self.keep_triangles(index, kept)?;
            if !new_part.indices.is_empty() {
                let foreign = Portable { origin: (0, 0), low: [0.0; 3], high: [0.0; 3], parts: vec![new_part] };
                by_part.entry(part).or_default().entry(index).or_default().push((requests.len(), Piece::Foreign(0)));
                requests.push(CopyRequest { source: Vec::new(), foreign: Some(foreign), centre: [0.0; 2], pose: Pose { yaw: 0.0, scale: ONE, floor: 0.0 }, delta: [0.0; 3] });
            }
        }
        for (part, per_mesh) in &by_part {
            self.copy_in_part(*part, per_mesh, &requests)?;
        }
        Ok(())
    }

    /// The ground that the meshes `meshes` show on the tile (column, row), as a piece that can be put elsewhere. None
    /// when they do not cover the whole tile.
    pub fn ground_tile(&self, meshes: &[usize], column: usize, row: usize) -> Option<Portable> {
        let low = [-360.0 + 18.0 * column as f32, -360.0 + 18.0 * row as f32];
        let (mut parts, mut covered) = (Vec::new(), 0.0);
        let (mut bottom, mut top) = (f32::MAX, f32::MIN);
        for &index in meshes {
            let (part, mesh) = self.meshes.get(index)?;
            let (base, places) = (self.ranges[*part].0, &mesh.places);
            let stride = places.stride;
            let Some(formats) = formats(&places.layout, stride) else { continue };
            let vertex = |v: u32| &self.pack[base + places.vertices_at + v as usize * stride..base + places.vertices_at + (v as usize + 1) * stride];
            let (mut vertices, mut indices) = (Vec::new(), Vec::new());
            for t in mesh.indices.chunks_exact(3) {
                let corners: [[f32; 3]; 3] = std::array::from_fn(|k| mesh.positions.get(t[k] as usize).copied().unwrap_or([0.0; 3]));
                let whole = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
                let x = |p: &Weights| place(&corners, p)[0];
                let z = |p: &Weights| place(&corners, p)[2];
                let shape = clip(&clip(&whole, |p| x(p) - low[0]), |p| low[0] + 18.0 - x(p));
                let shape = clip(&clip(&shape, |p| z(p) - low[1]), |p| low[1] + 18.0 - z(p));
                let area = surface(&corners, &shape);
                if area < 0.01 {
                    continue;
                }
                covered += area;
                let first = (vertices.len() / stride) as u32;
                for point in &shape {
                    let height = place(&corners, point)[1];
                    (bottom, top) = (bottom.min(height), top.max(height));
                    let mut made = mix([vertex(t[0]), vertex(t[1]), vertex(t[2])], &formats, point);
                    to_model(mesh, t[0] as usize, &mut made);
                    vertices.extend(made);
                }
                for k in 1..shape.len() as u32 - 1 {
                    indices.extend([first, first + k, first + k + 1]);
                }
            }
            if indices.is_empty() {
                continue;
            }
            parts.push(PortablePart {
                material: mesh.material.clone(),
                layout: places.layout.clone(),
                stride,
                position_inside: mesh.position_offsets.first().map_or(0, |&at| at - places.vertices_at),
                normal_inside: mesh.normal_offsets.first().map(|&at| at - places.vertices_at),
                vertices,
                indices,
                group: mesh.group,
                blob: crate::bch_edit::read_material(&self.pack[base..self.ranges[*part].1], mesh.material_index).ok(),
            });
        }
        (covered > 0.98 * 324.0).then(|| Portable { origin: (NO_ORIGIN, 0), low: [low[0], bottom, low[1]], high: [low[0] + 18.0, top, low[1] + 18.0], parts })
    }
}
