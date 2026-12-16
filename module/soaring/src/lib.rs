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

//! The Soaring page: the 3D models of the flight on Latias and Latios (the map of the sky, the Pokémon and their riders, the birds, the
//! storm cloud, the dimensional rifts) with their animations.
//!
//! The page shows a model and plays its animations. It exports a model as a GLB file with its skeleton, its pictures and one animation for
//! each animation of the game, and imports a glTF or GLB file in its place. See `store.rs` for the files.

mod page;
pub mod store;

pub use page::SoaringPage;
