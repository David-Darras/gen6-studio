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

//! The Special Motions page: the motions that the characters of the overworld play in some scenes and are not part of their normal walk
//! (the ladders, the puzzles of some Gyms, the laughs and the rages of the leaders of the teams).
//!
//! The page lists the 35 files of the game, plays a motion on the model of a character in the viewer, exports a character with its
//! motions as a GLB file (to change them in Blender) and imports the changed animations. See `store.rs` for the files.

mod page;
pub mod store;
pub mod uses;

pub use page::SpecialMotionPage;
