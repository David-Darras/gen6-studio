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

//! The folder of the files of the maps that the tool writes and the plugin reads: `overworld` in the folder of the game.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

static MAPS: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Says which folder holds the files of the maps (`overworld` in the folder of the studio of the SD card).
pub fn set_maps(folder: &Path) {
    if let Ok(mut slot) = MAPS.lock() {
        *slot = Some(folder.to_path_buf());
    }
}

/// The folder of a kind of files of the maps: `land`, `area`, `matrix`, `zone` or `overworld_model`. The models of the characters are in
/// `model`. Without a folder of the maps, the kind is a folder of `base` (the layout of the older versions).
pub fn maps(base: impl AsRef<Path>, kind: &str) -> PathBuf {
    let name = if kind == "overworld_model" { "model" } else { kind };
    match MAPS.lock().ok().and_then(|slot| slot.clone()) {
        Some(folder) => folder.join(name),
        None => base.as_ref().join(kind),
    }
}
