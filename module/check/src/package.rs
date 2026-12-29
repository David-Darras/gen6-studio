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

//! The package of the hack: the changes of one game in one archive to share, and its installation.
//!
//! The archive holds the folder `gen6-studio/<number of the game>` with the files, and a text with the changes and the way to install
//! them. It never holds the game, the saves or the files of the plugin (see [`SdCard::shared_files`]). The files are packed and unpacked
//! one by one, so that the models (some hundreds of megabytes) never sit in memory.

use gen6_core::game::Game;
use gen6_core::{SdCard, SD_FOLDER_NAME};
use gen6_ui::task::Progress;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The name of the text in the archive.
const README: &str = "README-hack.txt";

/// The files to pack: the full path and the path in the archive.
pub fn files(sd: &SdCard) -> Result<Vec<(PathBuf, String)>, String> {
    let game = sd.game().title_id();
    Ok(sd.shared_files()?.into_iter().map(|(relative, path)| (path, format!("{SD_FOLDER_NAME}/{game}/{relative}"))).collect())
}

/// The text of the archive: the game, what the player does with the archive, then the changes.
fn readme(game: Game, notes: &str) -> String {
    format!(
        "A hack for {game}, made with Gen6 Studio {version}.\n\nYou need your own copy of {game}: this archive holds only the changes, never the game.\n\nHow to install it\n=================\n\nIn Gen6 Studio: page Home, button Import. Or by hand: unpack the archive in the folder `sdmc` of the SD card (or of the emulator). Then start the game with the Gen6 plugin of this version.\n\n{notes}",
        game = game.name(),
        version = env!("CARGO_PKG_VERSION"),
    )
}

/// Writes the archive of a game. `notes` is the list of the changes: it goes in the text of the archive. Gives what was done, or why it
/// failed.
pub fn write(files: &[(PathBuf, String)], game: Game, notes: &str, destination: &Path, progress: &Progress) -> Result<String, String> {
    use zip::write::SimpleFileOptions;
    if files.is_empty() {
        return Err("There is no change to share.".to_string());
    }
    let file = std::fs::File::create(destination).map_err(|e| format!("{}: {e}", destination.display()))?;
    let mut archive = zip::ZipWriter::new(std::io::BufWriter::new(file));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).large_file(true);
    let fail = |e: zip::result::ZipError| format!("The archive failed: {e}");
    progress.set_total(files.len());
    archive.start_file(README, options).map_err(fail)?;
    archive.write_all(readme(game, notes).as_bytes()).map_err(|e| e.to_string())?;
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
    Ok(format!("The archive for {} has {} files ({} MB).", game.name(), files.len(), size / (1024 * 1024)))
}

fn open(path: &Path) -> Result<zip::ZipArchive<std::fs::File>, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    zip::ZipArchive::new(file).map_err(|e| format!("This is not a zip archive: {e}"))
}

/// Checks that an archive is for this game. Gives the paths of its files in the folder of the game.
pub fn check(path: &Path, game: Game) -> Result<Vec<String>, String> {
    const FOREIGN: &str = "This archive is not a hack of Gen6 Studio.";
    let archive = open(path)?;
    let start = format!("{SD_FOLDER_NAME}/{}/", game.title_id());
    let mut names = Vec::new();
    for entry in archive.file_names().filter(|name| *name != README && !name.ends_with('/')) {
        let Some(relative) = entry.strip_prefix(&start) else {
            let other = entry.strip_prefix(SD_FOLDER_NAME).and_then(|rest| Game::from_title_id(rest.trim_start_matches('/').split('/').next()?));
            return Err(match other {
                Some(other) if other != game => format!("This hack is for {}, and the open game is {}.", other.name(), game.name()),
                _ => FOREIGN.to_string(),
            });
        };
        // The personal files of an archive made by hand are left out.
        if SdCard::is_shared(relative) {
            names.push(relative.to_string());
        }
    }
    if names.is_empty() {
        return Err(FOREIGN.to_string());
    }
    names.sort();
    Ok(names)
}

/// Installs the archive in the card, in place of the changes of its game.
pub fn install(sd: &SdCard, path: &Path, progress: &Progress) -> Result<String, String> {
    let names = check(path, sd.game())?;
    let mut archive = open(path)?;
    let start = format!("{SD_FOLDER_NAME}/{}/", sd.game().title_id());
    progress.set_total(names.len());
    let backup = sd.install_shared(&names, |relative, to| {
        let mut entry = archive.by_name(&format!("{start}{relative}")).map_err(|e| format!("{relative}: {e}."))?;
        let mut file = std::fs::File::create(to).map_err(|e| format!("{}: {e}.", to.display()))?;
        std::io::copy(&mut entry, &mut file).map_err(|e| format!("{relative}: {e}."))?;
        if progress.step() {
            Ok(())
        } else {
            Err("you stopped it.".to_string())
        }
    })?;
    Ok(format!("Installed {} files. Version {backup} has your files from before (page Versions).", names.len()))
}

#[cfg(test)]
mod test {
    use super::*;

    fn card(folder: &Path, name: &str) -> SdCard {
        std::fs::create_dir_all(folder.join(name)).unwrap();
        SdCard::open_with(&folder.join(name).to_string_lossy(), None).unwrap()
    }

    #[test]
    fn the_archive_of_one_player_installs_at_another() {
        let folder = std::env::temp_dir().join(format!("gen6_package_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let sd = card(&folder, "mine");
        sd.write("species/cry/5000.bin", &[1, 2, 3]).unwrap();
        sd.write("saves/1/main", &[9]).unwrap();
        let listed = files(&sd).unwrap();
        let start = format!("gen6-studio/{}/", sd.game().title_id());
        assert!(listed.iter().any(|(_, name)| *name == format!("{start}species/cry/5000.bin")));
        assert!(!listed.iter().any(|(_, name)| name.contains("saves") || name.contains("reload")));
        let destination = folder.join("hack.zip");
        write(&listed, sd.game(), "- Cries: 1 file\n", &destination, &Progress::default()).unwrap();
        let mut text = String::new();
        std::io::Read::read_to_string(&mut open(&destination).unwrap().by_name(README).unwrap(), &mut text).unwrap();
        assert!(text.contains("your own copy") && text.contains(sd.game().name()) && text.contains("- Cries: 1 file"));
        let other = card(&folder, "theirs");
        install(&other, &destination, &Progress::default()).unwrap();
        assert_eq!(other.read("species/cry/5000.bin").unwrap(), [1, 2, 3]);
        let wrong = Game::ALL.iter().copied().find(|&game| game != sd.game()).unwrap();
        assert!(check(&destination, wrong).unwrap_err().contains("This hack is for"));
        let _ = std::fs::remove_dir_all(folder);
    }
}
