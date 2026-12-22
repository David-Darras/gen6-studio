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

//! The stamps: copied pieces of terrain that the user keeps under a name, one file each in the folder `stamps` of the
//! workspace.

use std::path::{Path, PathBuf};

use crate::editor::Patch;

const EXTENSION: &str = "stamp";
const LONGEST_NAME: usize = 40;

pub(crate) fn folder() -> PathBuf {
    crate::config::folder().join("stamps")
}

/// The name as it can be the name of a file.
pub(crate) fn clean(name: &str) -> String {
    let kept: String = name.chars().filter(|c| c.is_alphanumeric() || " -_()'".contains(*c)).take(LONGEST_NAME).collect();
    kept.trim().to_string()
}

fn path(folder: &Path, name: &str) -> PathBuf {
    folder.join(format!("{name}.{EXTENSION}"))
}

/// The names of the stamps, in order.
pub(crate) fn list(folder: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(folder);
    let mut names: Vec<String> = entries
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == EXTENSION))
        .filter_map(|path| Some(path.file_stem()?.to_str()?.to_string()))
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names
}

/// Keeps a piece under a name; the stamp of this name is replaced. Gives the name of the file.
pub(crate) fn save(folder: &Path, name: &str, patch: &Patch) -> Result<String, String> {
    let name = clean(name);
    if name.is_empty() {
        return Err("Give the stamp a name.".into());
    }
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    gen6_core::write_whole(path(folder, &name), &patch.to_bytes()).map_err(|e| e.to_string())?;
    Ok(name)
}

pub(crate) fn load(folder: &Path, name: &str) -> Result<Patch, String> {
    let file = path(folder, name);
    Patch::from_bytes(&std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?)
}

pub(crate) fn delete(folder: &Path, name: &str) -> Result<(), String> {
    let file = path(folder, name);
    std::fs::remove_file(&file).map_err(|e| format!("{}: {e}", file.display()))
}
