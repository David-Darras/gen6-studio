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

//! A menu with a search box and titled groups: the things have names, and the user never sees the numbers.

//! The windows that ask for a file or a folder. They are the ones of the system, with one change: in a test they never open, so a
//! test that presses a button (Export, Import...) does not put a window on the screen and does not wait for it. A window that does not
//! open gives no file, as when the user closes it.

use std::path::{Path, PathBuf};

/// True when the program is a test of cargo: its file is in the folder `deps`.
fn in_tests() -> bool {
    static TESTS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *TESTS.get_or_init(|| {
        std::env::current_exe().ok().and_then(|exe| exe.parent().and_then(Path::file_name).map(|name| name == "deps")).unwrap_or(false)
    })
}

/// A window of the system that asks for a file or a folder (see the module).
#[derive(Default)]
pub struct FileDialog(rfd::FileDialog);

impl FileDialog {
    pub fn new() -> FileDialog {
        FileDialog(rfd::FileDialog::new())
    }

    pub fn set_title(self, title: impl Into<String>) -> FileDialog {
        FileDialog(self.0.set_title(title))
    }

    pub fn set_file_name(self, name: impl Into<String>) -> FileDialog {
        FileDialog(self.0.set_file_name(name))
    }

    pub fn set_directory(self, path: impl AsRef<Path>) -> FileDialog {
        FileDialog(self.0.set_directory(path))
    }

    pub fn add_filter(self, name: impl Into<String>, extensions: &[impl ToString]) -> FileDialog {
        FileDialog(self.0.add_filter(name, extensions))
    }

    pub fn pick_file(self) -> Option<PathBuf> {
        if in_tests() { None } else { self.0.pick_file() }
    }

    pub fn pick_files(self) -> Option<Vec<PathBuf>> {
        if in_tests() { None } else { self.0.pick_files() }
    }

    pub fn pick_folder(self) -> Option<PathBuf> {
        if in_tests() { None } else { self.0.pick_folder() }
    }

    pub fn save_file(self) -> Option<PathBuf> {
        if in_tests() { None } else { self.0.save_file() }
    }
}
