//! Moves a part of a model (some bones, the triangles that follow them and their motions) on another model.

use crate::colors::{self, Color};
use gen6_modelport::gltf::{Animation, Channel, Image, Material, Node, Path3, Primitive, Source};
use std::collections::{BTreeMap, BTreeSet};

/// The word in the name of the bones of a tail.
const TAIL: &str = "tail";

/// The name of the motion that a part keeps in Pokémon-Amie: the two Pokémon do not sit the same way there.
const IDLE: &str = "Battle · Idle A";

/// Where the part goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    /// Where the tail of the body is: its own tail goes.
    #[default]
    Tail,
    /// On the back, above the chest.
    Back,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// The names of the bones that start the parts, in the second model.
    pub parts: Vec<String>,
    pub place: Place,
    /// 1 is the size that fits the two bodies.
    pub size: f32,
    /// The turn of the part upwards, in degrees.
    pub tilt: f32,
    /// Moves of the part, in units of the game (to the front is negative).
    pub forward: f32,
    pub up: f32,
    /// True to give the colors of the body to the part.
    pub recolour: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { parts: Vec::new(), place: Place::Tail, size: 1.0, tilt: 8.0, forward: 0.0, up: 0.0, recolour: true }
    }
}

type Vec3 = [f32; 3];
type Quat = [f32; 4];

/// A transform: the three columns of the turn and the size, then the move.
#[derive(Clone, Copy)]
struct Transform([Vec3; 3], Vec3);

fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scaled(a: Vec3, by: f32) -> Vec3 {
    a.map(|v| v * by)
}

fn times(a: Quat, b: Quat) -> Quat {
    let ([ax, ay, az, aw], [bx, by, bz, bw]) = (a, b);
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

fn inverted(q: Quat) -> Quat {
    [-q[0], -q[1], -q[2], q[3]]
}

fn columns(q: Quat) -> [Vec3; 3] {
    let [x, y, z, w] = q;
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w)],
        [2.0 * (x * y - z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + x * w)],
        [2.0 * (x * z + y * w), 2.0 * (y * z - x * w), 1.0 - 2.0 * (x * x + y * y)],
    ]
}

impl Transform {
    fn of(node: &Node) -> Transform {
        let c = columns(node.rotation);
        Transform([0, 1, 2].map(|k| scaled(c[k], node.scale[k])), node.translation)
    }

    fn direction(&self, v: Vec3) -> Vec3 {
        [0, 1, 2].map(|row| self.0[0][row] * v[0] + self.0[1][row] * v[1] + self.0[2][row] * v[2])
    }

    fn point(&self, v: Vec3) -> Vec3 {
        add(self.direction(v), self.1)
    }

    fn then(&self, child: &Transform) -> Transform {
        Transform(child.0.map(|c| self.direction(c)), self.point(child.1))
    }

    fn inverse(&self) -> Transform {
        let m = self.0;
        let cross = |a: Vec3, b: Vec3| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        let rows = [cross(m[1], m[2]), cross(m[2], m[0]), cross(m[0], m[1])];
        let det: f32 = (0..3).map(|k| m[0][k] * rows[0][k]).sum();
        let det = if det.abs() < 1e-12 { 1.0 } else { det };
        let inverse = Transform([0, 1, 2].map(|col| [rows[0][col] / det, rows[1][col] / det, rows[2][col] / det]), [0.0; 3]);
        let back = inverse.direction(self.1);
        Transform(inverse.0, scaled(back, -1.0))
    }

    /// The 16 numbers of the matrix, column by column.
    fn flat(&self) -> [f32; 16] {
        let mut out = [0.0; 16];
        for (k, column) in self.0.iter().chain(std::iter::once(&self.1)).enumerate() {
            out[4 * k..4 * k + 3].copy_from_slice(column);
        }
        out[15] = 1.0;
        out
    }
}

fn world(source: &Source, node: usize) -> Transform {
    let own = Transform::of(&source.nodes[node]);
    match source.nodes[node].parent {
        Some(parent) => world(source, parent).then(&own),
        None => own,
    }
}

/// The turn of a node in the world.
fn turn_of(source: &Source, node: usize) -> Quat {
    let own = source.nodes[node].rotation;
    match source.nodes[node].parent {
        Some(parent) => times(turn_of(source, parent), own),
        None => own,
    }
}

fn subtree(source: &Source, node: usize, out: &mut Vec<usize>) {
    out.push(node);
    for &child in &source.nodes[node].children {
        subtree(source, child, out);
    }
}

/// The name of a bone without its number and its letter: the bones of one chain share it.
fn family(name: &str) -> &str {
    let name = name.trim_end_matches(|c: char| c.is_ascii_digit());
    name.strip_suffix(|c: char| c.is_ascii_uppercase() && name.len() > 1).unwrap_or(name)
}

/// A bone that can start a part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    pub name: String,
    /// True for the start of a tail: it is chosen at first.
    pub tail: bool,
}

/// The bones that can start a part: those whose name does not go on from the name of their parent.
pub fn branches(source: &Source) -> Vec<Branch> {
    let joints: BTreeSet<usize> = source.joints.iter().copied().collect();
    let tail = |node: usize| source.nodes[node].name.to_lowercase().contains(TAIL);
    let mut used: BTreeSet<usize> = BTreeSet::new();
    for primitive in &source.primitives {
        for (joints_of, weights) in primitive.joints.iter().zip(&primitive.weights) {
            for (&joint, &weight) in joints_of.iter().zip(weights) {
                if weight > 0.0 {
                    used.extend(source.joints.get(usize::from(joint)));
                }
            }
        }
    }
    source
        .joints
        .iter()
        .copied()
        .filter(|&node| {
            let Some(parent) = source.nodes[node].parent.filter(|p| joints.contains(p)) else { return false };
            let new_chain = family(&source.nodes[node].name) != family(&source.nodes[parent].name);
            let mut below = Vec::new();
            subtree(source, node, &mut below);
            // The whole body is no part.
            new_chain && below.len() * 4 < source.joints.len() * 3 && below.iter().any(|n| used.contains(n))
        })
        .map(|node| Branch { name: source.nodes[node].name.clone(), tail: tail(node) && !source.nodes[node].parent.is_some_and(tail) })
        .collect()
}

/// The height of the hips above the lowest point of the model: it gives the size of a Pokémon better than its highest point.
fn hip_height(source: &Source) -> f32 {
    let low = source.primitives.iter().flat_map(|p| p.positions.iter()).map(|p| p[1]).fold(f32::MAX, f32::min);
    let hips = source.joints.iter().copied().find(|&n| source.nodes[n].name.ends_with("Hips")).map(|n| world(source, n).1[1]);
    let high = source.primitives.iter().flat_map(|p| p.positions.iter()).map(|p| p[1]).fold(f32::MIN, f32::max);
    hips.map_or(high - low, |h| h - low).max(1.0)
}

/// How much of each vertex follows the joints of the list.
fn share(primitive: &Primitive, joints: &BTreeSet<u16>) -> Vec<f32> {
    primitive.joints.iter().zip(&primitive.weights).map(|(j, w)| j.iter().zip(w).filter(|(j, _)| joints.contains(j)).map(|(_, w)| *w).sum()).collect()
}

/// The triangles whose vertices follow the joints more than not (`inside`), or the others.
fn triangles(primitive: &Primitive, joints: &BTreeSet<u16>, inside: bool) -> Vec<u32> {
    let share = share(primitive, joints);
    primitive.indices.chunks_exact(3).filter(|t| (t.iter().map(|&i| share[i as usize]).sum::<f32>() / 3.0 > 0.5) == inside).flatten().copied().collect()
}

fn copy_image(image: &Image) -> Image {
    Image { name: image.name.clone(), width: image.width, height: image.height, rgba: image.rgba.clone() }
}

fn color_samples(source: &Source, primitives: &[Primitive], shiny: bool) -> Vec<(Color, f32)> {
    let mut out = Vec::new();
    for primitive in primitives {
        let material = &source.materials[primitive.material];
        let place = if shiny { material.shiny_image.or(material.image) } else { material.image };
        if let Some(image) = place.and_then(|i| source.images.get(i)) {
            colors::samples(primitive, image, material.wrap.map(|w| w == 3), &mut out);
        }
    }
    out
}

/// Puts the parts of `donor` that the settings name on `body`.
pub fn graft(mut body: Source, donor: &Source, settings: &Settings) -> Result<Source, String> {
    let roots: Vec<usize> = donor.joints.iter().copied().filter(|&n| settings.parts.contains(&donor.nodes[n].name)).collect();
    // A root under another root comes with it.
    let above = |mut node: usize| {
        while let Some(parent) = donor.nodes[node].parent {
            if roots.contains(&parent) {
                return true;
            }
            node = parent;
        }
        false
    };
    let roots: Vec<usize> = roots.iter().copied().filter(|&n| !above(n)).collect();
    if roots.is_empty() {
        return Err("Choose at least one part of the second Pokémon.".to_string());
    }
    let mut moved = Vec::new();
    for &root in &roots {
        subtree(donor, root, &mut moved);
    }
    // Only the bones of the skin move: the other nodes have no vertex.
    moved.retain(|n| donor.joints.contains(n));

    let named = |source: &Source, end: &str| source.joints.iter().copied().find(|&n| source.nodes[n].name == end);
    let hips = named(&body, "Hips").or_else(|| body.joints.first().copied()).ok_or("The first model has no bone.")?;
    let own_tails: Vec<usize> = body
        .joints
        .iter()
        .copied()
        .filter(|&n| {
            let tail = |i: usize| body.nodes[i].name.to_lowercase().contains(TAIL);
            tail(n) && !body.nodes[n].parent.is_some_and(tail)
        })
        .collect();
    let average = |points: Vec<Vec3>| scaled(points.iter().fold([0.0; 3], |a, &b| add(a, b)), 1.0 / points.len().max(1) as f32);

    // Where the part goes, and the bone of the body that holds it. The models have Y up and look to +Z.
    let (parent, anchor) = match settings.place {
        Place::Tail if !own_tails.is_empty() => (hips, average(own_tails.iter().map(|&n| world(&body, n).1).collect())),
        Place::Tail => {
            let at = world(&body, hips).1;
            let back = body.primitives.iter().flat_map(|p| p.positions.iter()).filter(|p| (p[1] - at[1]).abs() < 10.0 && p[0].abs() < 10.0).map(|p| p[2]).fold(at[2], f32::min);
            (hips, [at[0], at[1], back * 0.8 + at[2] * 0.2])
        }
        Place::Back => {
            let chest = named(&body, "Spine3").or_else(|| named(&body, "Spine2")).or_else(|| named(&body, "Spine1")).unwrap_or(hips);
            let at = world(&body, chest).1;
            let reach = hip_height(&body) * 0.25;
            let top = body.primitives.iter().flat_map(|p| p.positions.iter()).filter(|p| (p[2] - at[2]).abs() < reach && p[0].abs() < reach).map(|p| p[1]).fold(at[1], f32::max);
            (chest, [at[0], at[1] * 0.3 + top * 0.7, at[2]])
        }
    };
    let anchor = add(anchor, [0.0, settings.up, -settings.forward]);
    let scale = settings.size * 0.85 * hip_height(&body) / hip_height(donor);
    let start = average(roots.iter().map(|&n| world(donor, n).1).collect());
    let half = (settings.tilt.to_radians()) / 2.0;
    // The tail of a Pokémon goes to -Z: a positive turn around X lifts it.
    let turn: Quat = [half.sin(), 0.0, 0.0, half.cos()];
    let turned = Transform(columns(turn), [0.0; 3]);
    let place = |point: Vec3| add(anchor, scaled(turned.direction(sub(point, start)), scale));

    // The colors, before the triangles of the body change.
    let tables: Option<[Vec<(Color, Color)>; 2]> = settings.recolour.then(|| {
        let donor_joints: BTreeSet<u16> = moved.iter().filter_map(|n| donor.joints.iter().position(|j| j == n)).map(|j| j as u16).collect();
        let part: Vec<Primitive> = donor
            .primitives
            .iter()
            .map(|p| Primitive { positions: p.positions.clone(), normals: Vec::new(), uvs: p.uvs.clone(), joints: Vec::new(), weights: Vec::new(), indices: triangles(p, &donor_joints, true), material: p.material })
            .collect();
        let part = color_samples(donor, &part, false);
        [false, true].map(|shiny| colors::table(&part, colors::main_and_accent(&color_samples(&body, &body.primitives, shiny))))
    });

    // The part of the body that leaves.
    if settings.place == Place::Tail {
        let mut gone = Vec::new();
        for &tail in &own_tails {
            subtree(&body, tail, &mut gone);
        }
        let gone: BTreeSet<u16> = gone.iter().filter_map(|n| body.joints.iter().position(|j| j == n)).map(|j| j as u16).collect();
        for primitive in &mut body.primitives {
            primitive.indices = triangles(primitive, &gone, false);
        }
    }

    // The bones.
    let new_of: BTreeMap<usize, usize> = moved.iter().enumerate().map(|(k, &old)| (old, body.nodes.len() + k)).collect();
    let mut root_moves: BTreeMap<usize, (Vec3, Quat, Vec3, Quat)> = BTreeMap::new();
    for &old in &moved {
        let node = &donor.nodes[old];
        let (parent_here, translation, rotation) = if roots.contains(&old) {
            let at = world(&body, parent).inverse().point(place(world(donor, old).1));
            let rotation = times(inverted(turn_of(&body, parent)), times(turn, turn_of(donor, old)));
            root_moves.insert(old, (node.translation, node.rotation, at, rotation));
            (parent, at, rotation)
        } else {
            let parent_here = node.parent.and_then(|p| new_of.get(&p).copied()).unwrap_or(parent);
            (parent_here, scaled(node.translation, scale), node.rotation)
        };
        let index = body.nodes.len();
        body.nodes.push(Node { name: format!("Fused{}", node.name), parent: Some(parent_here), children: Vec::new(), translation, rotation, scale: node.scale });
        body.nodes[parent_here].children.push(index);
        if donor.own_scale.contains(&old) {
            body.own_scale.push(index);
        }
    }
    let first_new_joint = body.joints.len();
    for &old in &moved {
        let node = new_of[&old];
        let inverse = world(&body, node).inverse().flat();
        body.joints.push(node);
        body.inverse_bind.push(inverse);
    }
    let joint_of: BTreeMap<u16, u16> = moved
        .iter()
        .enumerate()
        .filter_map(|(k, old)| Some((donor.joints.iter().position(|j| j == old)? as u16, (first_new_joint + k) as u16)))
        .collect();
    let donor_joints: BTreeSet<u16> = joint_of.keys().copied().collect();
    let parent_joint = body.joints.iter().position(|&n| n == parent).unwrap_or(0) as u16;

    // The triangles and their materials.
    let mut material_of: BTreeMap<usize, usize> = BTreeMap::new();
    for primitive in &donor.primitives {
        let indices = triangles(primitive, &donor_joints, true);
        if indices.is_empty() {
            continue;
        }
        let used: BTreeSet<u32> = indices.iter().copied().collect();
        let packed: BTreeMap<u32, u32> = used.iter().enumerate().map(|(k, &i)| (i, k as u32)).collect();
        let material = match material_of.get(&primitive.material) {
            Some(&m) => m,
            None => {
                let m = copy_material(&mut body, donor, primitive.material, tables.as_ref());
                material_of.insert(primitive.material, m);
                m
            }
        };
        let mut made = Primitive { positions: Vec::new(), normals: Vec::new(), uvs: Vec::new(), joints: Vec::new(), weights: Vec::new(), indices: indices.iter().map(|i| packed[i]).collect(), material };
        for &i in &used {
            let i = i as usize;
            made.positions.push(place(primitive.positions[i]));
            if let Some(&normal) = primitive.normals.get(i) {
                made.normals.push(turned.direction(normal));
            }
            made.uvs.push(primitive.uvs.get(i).copied().unwrap_or_default());
            let weights = primitive.weights[i];
            made.joints.push([0, 1, 2, 3].map(|k| if weights[k] > 0.0 { joint_of.get(&primitive.joints[i][k]).copied().unwrap_or(parent_joint) } else { 0 }));
            made.weights.push(weights);
        }
        let place = body.primitives.len();
        body.primitives.push(made);
        match body.meshes.first_mut() {
            Some(mesh) => mesh.1.push(place),
            None => body.meshes.push(("fusion".to_string(), vec![place])),
        }
    }
    if material_of.is_empty() {
        return Err("The chosen parts have no triangle.".to_string());
    }

    motions(&mut body, donor, &new_of, &root_moves, scale);
    Ok(body)
}

fn copy_material(body: &mut Source, donor: &Source, material: usize, tables: Option<&[Vec<(Color, Color)>; 2]>) -> usize {
    let from = &donor.materials[material];
    let mut push = |image: Image| {
        body.images.push(image);
        body.images.len() - 1
    };
    let normal_picture = from.image.and_then(|i| donor.images.get(i));
    let image = normal_picture.map(|picture| match tables {
        Some(t) => push(colors::recolour(picture, &t[0], &format!("fused {}", picture.name))),
        None => push(copy_image(picture)),
    });
    // With new colors, the shiny picture comes from the normal one: the table knows its colors.
    let shiny_image = match tables {
        Some(t) => normal_picture.map(|picture| push(colors::recolour(picture, &t[1], &format!("fused shiny {}", picture.name)))),
        None => from.shiny_image.and_then(|i| donor.images.get(i)).map(|picture| push(copy_image(picture))),
    };
    let normal_image = from.normal_image.and_then(|i| donor.images.get(i)).map(|picture| push(copy_image(picture)));
    body.materials.push(Material {
        name: format!("Fused{}", from.name),
        base_color: from.base_color,
        image,
        shiny_image,
        blend: from.blend,
        mask: from.mask,
        unlit: from.unlit,
        wrap: from.wrap,
        normal_image,
    });
    body.materials.len() - 1
}

/// Each motion of the body takes the motion of the same name of the part, stretched to its length.
fn motions(body: &mut Source, donor: &Source, new_of: &BTreeMap<usize, usize>, root_moves: &BTreeMap<usize, (Vec3, Quat, Vec3, Quat)>, scale: f32) {
    let length = |animation: &Animation| animation.channels.iter().flat_map(|c| c.times.last().copied()).fold(0.0f32, f32::max);
    for motion in &mut body.animations {
        let amie = motion.name.starts_with("Pokémon-Amie");
        let wanted = if amie { IDLE } else { motion.name.as_str() };
        let Some(other) = donor.animations.iter().find(|a| a.name == wanted) else { continue };
        let (here, there) = (length(motion), length(other));
        // A short idle motion goes on several times in a long motion of Pokémon-Amie.
        let loops = if amie && there > 0.0 { (here / there).round().max(1.0) as usize } else { 1 };
        let stretch = if there > 0.0 && here > 0.0 { here / (there * loops as f32) } else { 1.0 };
        for channel in &other.channels {
            let Some(&node) = new_of.get(&channel.node) else { continue };
            let width = if channel.path == Path3::Rotation { 4 } else { 3 };
            let mut values = channel.values.clone();
            match (channel.path, root_moves.get(&channel.node)) {
                (Path3::Translation, moved) => {
                    for value in values.chunks_exact_mut(3) {
                        let now = [value[0], value[1], value[2]];
                        let new = match moved {
                            Some(&(old, _, new, _)) => add(new, scaled(sub(now, old), scale)),
                            None => scaled(now, scale),
                        };
                        value.copy_from_slice(&new);
                    }
                }
                (Path3::Rotation, Some(&(_, old, _, new))) => {
                    for value in values.chunks_exact_mut(4) {
                        let turned = times(new, times(inverted(old), [value[0], value[1], value[2], value[3]]));
                        value.copy_from_slice(&turned);
                    }
                }
                _ => {}
            }
            let (mut times_made, mut values_made) = (Vec::new(), Vec::new());
            for turn in 0..loops {
                // The first key of a new turn has the time of the last key of the one before.
                let skip = usize::from(turn > 0);
                times_made.extend(channel.times.iter().skip(skip).map(|t| (t + turn as f32 * there) * stretch));
                values_made.extend_from_slice(&values[(skip * width).min(values.len())..]);
            }
            motion.channels.push(Channel { node, path: channel.path, times: times_made, values: values_made });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(name: &str, parent: Option<usize>, children: &[usize], at: Vec3) -> Node {
        Node { name: name.to_string(), parent, children: children.to_vec(), translation: at, rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3] }
    }

    /// Hips with one tail of two bones, and one triangle on the hips and one on the tail.
    fn model() -> Source {
        let nodes = vec![node("Hips", None, &[1], [0.0, 10.0, 0.0]), node("Tail1", Some(0), &[2], [0.0, 0.0, -5.0]), node("Tail2", Some(1), &[], [0.0, 0.0, -5.0])];
        let primitive = |joint: u16, z: f32| Primitive {
            positions: vec![[0.0, 0.0, z], [1.0, 10.0, z], [0.0, 11.0, z]],
            normals: vec![[0.0, 1.0, 0.0]; 3],
            uvs: vec![[0.0, 0.0]; 3],
            joints: vec![[joint, 0, 0, 0]; 3],
            weights: vec![[1.0, 0.0, 0.0, 0.0]; 3],
            indices: vec![0, 1, 2],
            material: 0,
        };
        let material = Material { name: "Body".into(), base_color: [1.0; 4], image: None, shiny_image: None, blend: false, mask: false, unlit: false, wrap: [2; 2], normal_image: None };
        let identity = Transform(columns([0.0, 0.0, 0.0, 1.0]), [0.0; 3]).flat();
        Source {
            nodes,
            joints: vec![0, 1, 2],
            inverse_bind: vec![identity; 3],
            primitives: vec![primitive(0, 0.0), primitive(1, -8.0)],
            meshes: vec![("m".into(), vec![0, 1])],
            materials: vec![material],
            images: Vec::new(),
            animations: Vec::new(),
            game_units: true,
            own_scale: Vec::new(),
        }
    }

    #[test]
    fn a_tail_replaces_the_tail() {
        let donor = model();
        assert_eq!(branches(&donor), vec![Branch { name: "Tail1".into(), tail: true }]);
        let settings = Settings { parts: vec!["Tail1".into()], tilt: 0.0, size: 1.0 / 0.85, ..Settings::default() };
        let made = graft(model(), &donor, &settings).unwrap();
        assert_eq!(made.joints.len(), 5);
        assert!(made.primitives[1].indices.is_empty(), "the own tail stays");
        assert_eq!(made.primitives[2].joints[0][0], 3);
        // Two equal models: the part lands where the tail was.
        let was = world(&donor, 1).1;
        let is = world(&made, made.joints[3]).1;
        assert!((0..3).all(|k| (was[k] - is[k]).abs() < 1e-3), "{was:?} {is:?}");
    }

    #[test]
    fn a_fusion_needs_a_part() {
        assert!(graft(model(), &model(), &Settings::default()).is_err());
    }
}
