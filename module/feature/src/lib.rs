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

//! The Features page: every setting of the plugin.
//!
//! Without a change, the game is the game: every feature of the plugin is off. The page writes the settings that the user changes in
//! `features.ini`, which the plugin reads when the game starts (`sdmc:/gen6-studio/features.ini`). See `list.rs` for the settings
//! and their names in the file.

mod list;
mod new_game;
mod page;
mod title;

pub use page::FeaturePage;
pub use title::TitleOptions;
