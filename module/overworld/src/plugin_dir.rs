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

//! The folder where the plugin reads its text files (the events and the scripts).
//!
//! The blocks, the maps and the tilesets that the tool writes are always in `gen6`. The text
//! files also go there, unless the user chooses another folder in the settings.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

static FOLDER: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Says which folder the plugin reads its text files in.
pub fn set(folder: &Path) {
    if let Ok(mut slot) = FOLDER.lock() {
        *slot = Some(folder.to_path_buf());
    }
}

/// The folder of the text files: the one that was chosen, else `default`.
pub fn get(default: &Path) -> PathBuf {
    FOLDER.lock().ok().and_then(|slot| slot.clone()).unwrap_or_else(|| default.to_path_buf())
}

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
