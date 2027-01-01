//! The pieces of the draw tool for X and Y. Their maps have other pictures than the ones of Omega Ruby and Alpha
//! Sapphire and no part with the same shape: a piece is a few faces that the tool makes, with the material and one vertex
//! of a mesh of the game (for its color).

use crate::edit::{Portable, NO_ORIGIN};
use crate::editor::Editor;

/// How a vertex of the meshes that give the material is made: a position, a place in the picture, a color.
const LAYOUT: &str = "24:[0, 1, 2]:[11, 7, 13]";

/// A corner of a face: its position and its place in the picture.
pub(super) type Corner = ([f32; 3], [f32; 2]);

/// A piece made of faces of four corners (bottom left, bottom right, top left, top right, seen from the front), with the
/// material `material` of the block `block` under the name `name`. The name of its own keeps the pieces apart from the
/// surfaces of the maps that have this material: a mesh with a very wide surface is not cut into objects.
pub(super) fn piece(arc_dir: &str, block: usize, material: &str, name: &str, faces: &[[Corner; 4]]) -> Result<Portable, String> {
    let donor = Editor::new_from_game(arc_dir, block)?;
    let missing = || format!("the material {material} is not in the block {block} of the game");
    // A mesh of this form if the block has one: else its vertices are made again in this form.
    let usable = |m: &crate::bch::Mesh| m.material == material && !m.uv_offsets.is_empty();
    let meshes = &donor.original.meshes;
    let index = meshes.iter().position(|(_, m)| usable(m) && m.places.layout == LAYOUT).or_else(|| meshes.iter().position(|(_, m)| usable(m))).ok_or_else(missing)?;
    let mesh = &meshes[index].1;
    // The brightest vertex: the color of a vertex darkens the picture.
    let light = |k: &usize| mesh.colors.get(*k).map_or(0, |c| c[..3].iter().map(|&v| u32::from(v)).sum::<u32>());
    let k = (0..mesh.positions.len()).max_by_key(light).ok_or_else(missing)?;
    let mut piece = donor.original.portable((NO_ORIGIN, 0), &[(index, vec![k])], [0.0; 3], [0.0; 3])?;
    let one = piece.parts[0].vertices.clone();
    let uv_inside = mesh.uv_offsets[k] - (mesh.places.vertices_at + k * mesh.places.stride);
    let (mut vertices, mut indices) = (Vec::new(), Vec::new());
    let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
    for (number, corners) in faces.iter().enumerate() {
        for (position, uv) in corners {
            let mut bytes = one.clone();
            let at = piece.parts[0].position_inside;
            for a in 0..3 {
                bytes[at + 4 * a..at + 4 * a + 4].copy_from_slice(&position[a].to_le_bytes());
                low[a] = low[a].min(position[a]);
                high[a] = high[a].max(position[a]);
            }
            for a in 0..2 {
                bytes[uv_inside + 4 * a..uv_inside + 4 * a + 4].copy_from_slice(&uv[a].to_le_bytes());
            }
            vertices.extend(bytes);
        }
        let first = (number * 4) as u32;
        indices.extend([0, 1, 3, 0, 3, 2].map(|i| first + i));
        // A triangle without a surface ties the face to the one before it: the piece is then one object.
        if number > 0 {
            indices.extend([first - 1, first - 1, first]);
        }
    }
    let part = &mut piece.parts[0];
    let blob = part.blob.as_mut().ok_or_else(|| format!("the material {material} cannot be copied"))?;
    crate::bch_edit::rename_material(blob, name);
    part.material = name.to_string();
    part.vertices = vertices;
    part.indices = indices;
    if part.layout != LAYOUT {
        *part = crate::edit::reshape(part, LAYOUT).ok_or_else(|| format!("the vertices of {name} cannot be made as the ones of a ground"))?;
    }
    (piece.low, piece.high) = (low, high);
    Ok(piece)
}
