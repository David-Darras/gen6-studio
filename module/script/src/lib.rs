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

//! The script editor.

mod amx;
#[cfg(test)]
mod api_tests;
mod assembly;
mod create;
mod create_model;
mod decompile;
mod files;
mod games;
mod highlight;
mod natives;
mod opcodes;
mod page;
mod symbols;
mod zone;

pub use amx::Amx;
pub use page::ScriptPage;
