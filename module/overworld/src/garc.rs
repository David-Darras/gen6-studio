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

//! Reads the archives (GARC files) of the game.

use std::path::Path;

/// Returns the files of an archive. Each file is a list of parts (one for each language that has one).
/// Most files have one part, so `files[3][0]` is the data of file 3.
pub fn read(path: &Path) -> Result<Vec<Vec<Vec<u8>>>, String> {
    let archive = gen6_core::Garc::open(path)?;
    Ok((0..archive.file_count())
        .map(|id| archive.languages(id).into_iter().filter_map(|language| archive.file(id, language).map(|bytes| bytes.to_vec())).collect())
        .collect())
}

/// The archives of the game that the tool reads. Each one is a file of the
/// RomFS, found by its number: 13 is the file `a/0/1/3`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Archive {
    /// The maps: settings, events.
    Maps,
    /// The tilesets: pictures, light, models of the buildings.
    Tilesets,
    /// The 3D models of the characters.
    CharacterModels,
    /// For each character model: which model file it uses.
    CharacterModelParams,
    /// The 3D models of the doors, the trees and the other props that a block places.
    Props,
    /// The blocks of the map.
    Blocks,
    /// The matrices: which block is where.
    Matrices,
}

impl Archive {
    /// The number of the archive in the game.
    pub fn number(self) -> usize {
        match self {
            Archive::Maps => 13,
            Archive::Tilesets => 14,
            Archive::CharacterModels => 21,
            Archive::CharacterModelParams => 22,
            Archive::Props => 23,
            Archive::Blocks => 39,
            Archive::Matrices => 40,
        }
    }
}

/// The file of an archive in the dump of the RomFS: `dir` is the folder of the
/// dump, and the files are `a/0/1/3`, `a/0/3/9`...
pub fn locate(dir: &str, archive: Archive) -> std::path::PathBuf {
    // The number of the archive is the one of Omega Ruby and Alpha Sapphire: X and Y number their archives in another way.
    let number = gen6_core::game::Game::current().archive(archive.number()).unwrap_or(archive.number());
    gen6_core::archive_path(Path::new(dir), number)
}
