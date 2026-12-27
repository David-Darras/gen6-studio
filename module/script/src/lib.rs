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
pub mod build;
/// The numbers under this one are the scripts of the map that is open; from it on, the scripts that all the maps share.
pub const FIRST_SHARED_SCRIPT: u16 = 2000;
mod create;
mod create_model;
mod decompile;
mod files;
mod games;
mod highlight;
mod natives;
mod natives_xy;
mod opcodes;
pub mod orders;
mod page;
mod symbols;
pub mod vm;
pub use zone::{reset as reset_map_script, save as save_map_script, set_character_script};

/// A shared script file (archive 29) as the game reads it: the file of the SD card first.
pub fn field_script(garc: &gen6_core::Garc, sd: Option<&gen6_core::SdCard>, index: usize) -> Option<Vec<u8>> {
    let bytes = sd.and_then(|sd| sd.read(&format!("script/field/{index}.bin"))).or_else(|| garc.first_file(index).map(<[u8]>::to_vec))?;
    if Amx::parse(&bytes).is_ok() || !gen6_core::lz::is_compressed(&bytes) {
        Some(bytes)
    } else {
        gen6_core::lz::decompress(&bytes).ok()
    }
}
mod zone;

pub use amx::Amx;
pub use page::ScriptPage;
pub use decompile::scripts as script_numbers;
pub use natives::{display_names, is_native_of_a_game, find as find_native};
pub use zone::{script as map_script, starters, Part as MapPart, ARCHIVE as MAP_ARCHIVE};
