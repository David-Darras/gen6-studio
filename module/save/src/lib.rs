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

//! The Save page: the save file of the game (`main`).
//!
//! The page reads the file, checks the checksum of each block, and edits the trainer, the party, the boxes, the Bag and the place
//! of the player. Save writes the changed blocks only, after a copy of the file, and asks a running game to take them (see
//! [`live`]), so the change shows without a restart.

mod all;
mod context;
mod controls;
mod data;
mod editor;
mod event_names;
mod events;
mod badges;
mod clean;
mod clean_data;
mod bank;
mod fashion;
mod format;
mod live;
mod page;
mod pokemon;
mod sets;
mod tabs;
mod wallpaper;
#[cfg(test)]
mod tests;

pub use clean::clean_files;
pub use context::language_of;
pub use fashion::{give_outfit_to_file, outfit_of_file};
pub use page::SavePage;
