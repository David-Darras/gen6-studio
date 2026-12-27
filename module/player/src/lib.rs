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

//! The Player page: the pictures and the 3D models of the two player characters, Brendan and May.
//!
//! The page lists them for one character: the PSS icon, the head on the Town Map, the arrow of the Soar map, and the models of the
//! overworld, of the Soar sequence and of the battles. Each one can be exported, imported and put back as in the game. See `store.rs`
//! for the files.

mod icons;
mod page;
mod store;
mod avatar;
mod wardrobe;
mod wardrobe_view;

pub use page::PlayerPage;
pub use wardrobe::Wardrobe;
