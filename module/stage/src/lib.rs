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

//! The viewer of the choreographies: a battle with the Pokémon that attacks and its target, the place of the battle,
//! the camera, the models and the particles, played frame after frame as the game plays the file.

mod assets;
mod clip;
mod cutscene;
mod debris;
mod layout;
mod math;
mod raster;
mod rest;
mod scene;
mod sim;
mod viewer;

pub use clip::{CameraClip, Shot};
pub use assets::{place_from_bytes, Choice, Library, Place};
pub use cutscene::{Cutscene, CutsceneViewer, BOTTOM, TOP};
pub use raster::Canvas;
pub use scene::{picture, piece_kind, piece_picture, piece_start, PieceKind, Surroundings, places};
pub use sim::{default_camera, Run, Setup, State, ATTACKER, TARGET};
pub use rest::CameraPreview;
pub use viewer::StageViewer;

#[cfg(test)]
mod test;
