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

//! The look of Sango Studio: a white theme, a few widgets, and the trait of a module.

pub mod dialog;
pub mod focus;
pub mod game_text;
pub mod history;
pub mod item_menu;
pub mod language;
pub mod menu;
pub mod module;
pub mod picker;
pub mod picture_box;
pub mod pixel_editor;
pub mod retired;
pub mod task;
pub mod text_lines;
pub mod textures;
pub mod theme;
pub mod widget;

pub use eframe::egui;
pub use module::Module;
pub use sango_core::Session;
