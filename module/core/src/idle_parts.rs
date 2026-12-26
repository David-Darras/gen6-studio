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
//! The viewer of Studio can show them in its picture. No file changes.

use crate::animation::Look;
use crate::model::Model;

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

#[cfg(test)]
mod test {
    use super::*;
    use crate::Bundle;

    /// With the dump of the game: the waiting motion of Bulbasaur hides its vines, and the picture can show them.
    #[test]
    fn a_hidden_part_of_the_waiting_motion_can_be_shown() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        // The archive 8 of the models of the species: `Dump` gives the one of the game.
        let archive = crate::Garc::open(&crate::Dump::open(&root).unwrap().archive(8)).unwrap();
        let list = archive.first_file_decompressed(0).unwrap();
        let first = crate::game::Game::model_file(usize::from(u16::from_le_bytes([list[0], list[1]])));
        let parts = |file: usize| -> Vec<Vec<u8>> {
            let bundle = Bundle::parse(archive.first_file_decompressed(file).unwrap()).unwrap();
            (0..bundle.resource_count()).map(|i| bundle.resource(i).unwrap().to_vec()).collect()
        };
        let motions = parts(first + 5);
        let looks: Vec<Look> = (0..18).map(|index| Look::read(&motions, index)).collect();
        let mut model = crate::model::parse_model(&parts(first)[0]).unwrap();
        let hidden = hidden_parts(&model, &looks);
        assert!(!hidden.is_empty(), "the vines are hidden while it waits");
        looks[0].apply(&mut model, 0.0);
        show(&mut model, &hidden);
        assert!(model.meshes.iter().filter(|m| hidden.contains(&m.node)).all(|m| !m.hidden));
    }
}
