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

//! The package of the hack: every file that the plugin reads, and the file of the settings, in one archive to share.
//!
//! A player unpacks the archive in the folder `sdmc` of the SD card (or of the emulator): it holds the folder `sango-studio` with the
//! files, and a text with the changes and the way to install them. The files are read and packed one by one, so that the models (some
//! hundreds of megabytes) never sit in memory.

use sango_core::{SdCard, SD_FOLDER_NAME};
use sango_ui::task::Progress;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The name of the text in the archive.
const README: &str = "README-hack.txt";

/// What the player does with the archive.
const HOW_TO_INSTALL: &str = "How to install this hack\n========================\n\n1. Unpack the archive in the folder `sdmc` of the SD card (or of the emulator): the folder `sango-studio` gets the files.\n2. Start the game with the Sango plugin.\n\nThe file `sango-studio/features.ini` holds the settings of the plugin.\n\n";

/// The files to pack: the full path and the path in the archive. The notice for the plugin, the save slots and the lists that the
/// studio keeps for itself are left out.
pub fn files(sd: &SdCard) -> Vec<(PathBuf, String)> {
    let mut found = Vec::new();
    collect(&sd.root(), "", &mut found);
    found.sort_by(|a, b| a.1.cmp(&b.1));
    found
}

fn collect(folder: &Path, relative: &str, found: &mut Vec<(PathBuf, String)>) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let inner = if relative.is_empty() { name.clone() } else { format!("{relative}/{name}") };
        if relative.is_empty() && (name == "reload.bin" || name == "saves" || name == sango_core::PLUGIN_FOLDER || name == ".sango_write_test") {
            continue;
        }
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => collect(&entry.path(), &inner, found),
            Ok(kind) if kind.is_file() => found.push((entry.path(), format!("{SD_FOLDER_NAME}/{inner}"))),
            _ => {}
        }
    }
}

/// Writes the archive. `notes` is the list of the changes: it goes in the text of the archive. Gives what was done, or why it failed.
pub fn write(files: &[(PathBuf, String)], notes: &str, destination: &Path, progress: &Progress) -> Result<String, String> {
    use zip::write::SimpleFileOptions;
    let file = std::fs::File::create(destination).map_err(|e| format!("{}: {e}", destination.display()))?;
    let mut archive = zip::ZipWriter::new(std::io::BufWriter::new(file));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).large_file(true);
    let fail = |e: zip::result::ZipError| format!("The archive failed: {e}");
    progress.set_total(files.len());
    archive.start_file(README, options).map_err(fail)?;
    let made_with = format!("Made with Sango Studio {}. Use the Sango plugin that goes with this version of the studio.

", env!("CARGO_PKG_VERSION"));
    archive.write_all(made_with.as_bytes()).and_then(|()| archive.write_all(HOW_TO_INSTALL.as_bytes())).and_then(|()| archive.write_all(notes.as_bytes())).map_err(|e| e.to_string())?;
    let mut size = 0u64;
    for (path, name) in files {
        let mut source = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        archive.start_file(name.as_str(), options).map_err(fail)?;
        size += std::io::copy(&mut source, &mut archive).map_err(|e| format!("{}: {e}", path.display()))?;
        if !progress.step() {
            drop(archive);
            let _ = std::fs::remove_file(destination);
            return Err("Stopped: no archive was made.".to_string());
        }
    }
    archive.finish().map_err(fail)?;
    Ok(format!("The archive has {} files ({} MB).", files.len(), size / (1024 * 1024)))
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn the_archive_holds_the_files_of_the_card_and_the_text() {
        let folder = std::env::temp_dir().join(format!("sango_package_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open(&folder.join("card").to_string_lossy().to_string()).unwrap_or_else(|_| {
            std::fs::create_dir_all(folder.join("card")).unwrap();
            SdCard::open(&folder.join("card").to_string_lossy()).unwrap()
        });
        sd.write("features.ini", b"a=1").unwrap();
        sd.write("species/cry/5000.bin", &[1, 2, 3]).unwrap();
        sd.write("saves/1/main", &[9]).unwrap();
        sd.write("reload.bin", &[1]).unwrap();
        let listed = files(&sd);
        let names: Vec<&str> = listed.iter().map(|(_, name)| name.as_str()).collect();
        assert!(names.contains(&"sango-studio/features.ini") && names.contains(&"sango-studio/species/cry/5000.bin"));
        assert!(!names.iter().any(|name| name.contains("saves") || name.contains("reload")));
        let destination = folder.join("hack.zip");
        let message = write(&listed, "- Cries: 1 file\n", &destination, &Progress::default()).unwrap();
        assert!(message.contains("files"));
        let mut archive = zip::ZipArchive::new(std::fs::File::open(&destination).unwrap()).unwrap();
        let mut text = String::new();
        std::io::Read::read_to_string(&mut archive.by_name(README).unwrap(), &mut text).unwrap();
        assert!(text.contains("Made with Sango Studio") && text.contains("How to install") && text.contains("- Cries: 1 file"));
        assert_eq!(archive.by_name("sango-studio/species/cry/5000.bin").unwrap().size(), 3);
        let _ = std::fs::remove_dir_all(folder);
    }
}
