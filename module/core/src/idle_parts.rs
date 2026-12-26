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

//! Parts of a model that only some motions show: the bow of Decidueye, the vines of Bulbasaur.
//!
//! The waiting motions hide them with one bit for each frame. [`keep_shown`] sets these bits, so the parts stay while the
//! Pokémon waits.

use crate::animation::{show_meshes, Look};
use crate::model::Model;
use crate::Bundle;

/// The motions that wait (idle A, B and C).
const WAITING: std::ops::Range<usize> = 0..3;

/// The nodes of the parts that the first waiting motion does not show and that another motion shows, sorted by name.
/// `looks` holds what each motion of the battle file changes.
pub fn hidden_parts(model: &Model, looks: &[Look]) -> Vec<String> {
    let mut found = std::collections::BTreeSet::new();
    for mesh in model.meshes.iter().filter(|m| !m.node.is_empty() && !m.triangles.is_empty()) {
        let shows = |look: &Look| look.shown.iter().find(|s| s.node == mesh.node).map_or(!mesh.hidden, |s| s.frames.iter().any(|&v| v));
        if looks.first().is_some_and(|idle| !shows(idle)) && looks.iter().any(shows) {
            found.insert(mesh.node.clone());
        }
    }
    found.into_iter().collect()
}

/// Shows the meshes of the `nodes` in a model, for a viewer.
pub fn show(model: &mut Model, nodes: &[String]) {
    for mesh in model.meshes.iter_mut().filter(|m| nodes.contains(&m.node)) {
        mesh.hidden = false;
    }
}

/// The battle motion file of a Pokémon with the parts of the `nodes` shown in the waiting motions. `None` when the waiting
/// motions name none of them.
pub fn keep_shown(bundle: Vec<u8>, nodes: &[String]) -> Result<Option<Vec<u8>>, String> {
    let mut bundle = Bundle::parse(bundle)?;
    let mut changed = 0;
    for motion in WAITING {
        // The shown meshes are the first block of parts, after the two parts that all the motions share.
        if let Some(part) = bundle.resource_mut(2 + motion) {
            if part.len() > 64 {
                changed += show_meshes(part, nodes)?;
            }
        }
    }
    Ok((changed > 0).then(|| bundle.bytes().to_vec()))
}

#[cfg(test)]
mod test {
    use super::*;

    /// With the dump of the game: the waiting motion of Bulbasaur hides its vines. After the change it shows them, and the
    /// file keeps its size.
    #[test]
    fn a_hidden_part_stays_while_the_pokemon_waits() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        // The archive 8 of the models of the species: `Dump` gives the one of the game.
        let archive = crate::Garc::open(&crate::Dump::open(&root).unwrap().archive(8)).unwrap();
        let list = archive.first_file_decompressed(0).unwrap();
        let first = crate::game::Game::model_file(usize::from(u16::from_le_bytes([list[0], list[1]])));
        let model_file = archive.first_file_decompressed(first).unwrap();
        let motion_file = archive.first_file_decompressed(first + 5).unwrap();
        let parts = |bytes: &[u8]| -> Vec<Vec<u8>> {
            let bundle = Bundle::parse(bytes.to_vec()).unwrap();
            (0..bundle.resource_count()).map(|i| bundle.resource(i).unwrap().to_vec()).collect()
        };
        let looks = |bytes: &[u8]| -> Vec<Look> {
            let parts = parts(bytes);
            (0..18).map(|index| Look::read(&parts, index)).collect()
        };
        let model = crate::model::parse_model(&parts(&model_file)[0]).unwrap();
        let hidden = hidden_parts(&model, &looks(&motion_file));
        assert!(!hidden.is_empty(), "the vines are hidden while it waits");
        let changed = keep_shown(motion_file.clone(), &hidden).unwrap().expect("the file changes");
        assert_eq!(changed.len(), motion_file.len());
        assert!(hidden_parts(&model, &looks(&changed)).is_empty());
    }
}
