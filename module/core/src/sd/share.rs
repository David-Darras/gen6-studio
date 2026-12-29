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

//! The files of the changes of one game, to give them to another player: what they are, and how to put the ones of another player in
//! place. The personal files stay: the saves, the files of the plugin, and the copy of the sound archive of the game.

use std::collections::BTreeMap;
use std::path::PathBuf;

use super::{SdCard, CARD_ONLY, ERASED, PLUGIN_FOLDER, RECENT_MAX, RELOAD_FILE};

/// The sound archive is a whole file of the game with the new sound effects in it: the game itself is never given.
const SOUND_ARCHIVE: &str = "music/gen6_sound.bcsar";

impl SdCard {
    /// True for a path in the folder of a game that can be given to another player.
    pub fn is_shared(relative: &str) -> bool {
        let clean = !relative.contains(['\\', ':']) && relative.split('/').all(|part| !matches!(part, "" | "." | ".."));
        let first = relative.split('/').next().unwrap_or_default();
        let is_personal = [PLUGIN_FOLDER, "save", "saves"].iter().any(|folder| first.eq_ignore_ascii_case(folder));
        clean && !is_personal && !relative.eq_ignore_ascii_case(SOUND_ARCHIVE) && relative != RELOAD_FILE && relative != ".gen6_write_test" && !relative.ends_with(".part")
    }

    /// The files of the changes of this game: the path in the folder of the game, and where the file is now.
    pub fn shared_files(&self) -> Result<BTreeMap<String, PathBuf>, String> {
        self.bring_the_changes_of_the_game()?;
        let mut found = BTreeMap::new();
        // The folder of the SD card comes last: its file is the one that the game reads.
        for folder in [self.local_dir(), self.root_dir()] {
            for relative in Self::details(&folder).into_keys().filter(|path| Self::is_shared(path)) {
                let path = folder.join(&relative);
                found.insert(relative, path);
            }
        }
        Ok(found)
    }

    /// Puts the changes of another player in place of the ones of this game. A version keeps the current state first. `copy` writes
    /// the file of one path at the place that it gets. Gives the number of this version.
    pub fn install_shared(&self, names: &[String], mut copy: impl FnMut(&str, &std::path::Path) -> Result<(), String>) -> Result<u32, String> {
        if let Some(name) = names.iter().find(|name| !Self::is_shared(name)) {
            return Err(format!("The file {name} cannot be installed."));
        }
        let backup = self.create_version("Before the import of a hack", None)?.number;
        let counter = self.reload_state().0;
        let done = self.shared_files().and_then(|old| {
            for relative in old.keys().filter(|relative| !names.contains(relative)) {
                for folder in [self.local_dir(), self.root_dir()] {
                    match std::fs::remove_file(folder.join(relative)) {
                        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("{relative}: {e}")),
                        _ => {}
                    }
                }
            }
            Self::remove_empty_folders(&self.local_dir());
            Self::remove_empty_folders(&self.root_dir());
            for relative in names {
                let is_card_only = CARD_ONLY.iter().any(|prefix| relative.starts_with(prefix));
                let first = if is_card_only { self.root_dir() } else { self.local_dir() }.join(relative);
                let make = |path: &std::path::Path| path.parent().map_or(Ok(()), std::fs::create_dir_all).map_err(|e| format!("{}: {e}", path.display()));
                make(&first)?;
                copy(relative, &first)?;
                if !is_card_only && self.is_split() && Self::published(relative) {
                    let second = self.root_dir().join(relative);
                    make(&second)?;
                    std::fs::copy(&first, &second).map_err(|e| format!("{}: {e}", second.display()))?;
                }
            }
            Ok(())
        });
        // Also after an error: the pages and a game that runs read everything again (see `erase_everything`).
        ERASED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        crate::sd::content_removed();
        super::count_change();
        let told = self.write_reload(counter.wrapping_add(RECENT_MAX as u32 + 1), &[], &[]);
        done.and(told).map(|()| backup).map_err(|e| format!("The import stopped: {e} Version {backup} has your files from before (page Versions)."))
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use std::fs;

    #[test]
    fn the_changes_are_replaced_and_the_personal_files_stay() {
        let folder = std::env::temp_dir().join(format!("gen6_share_{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(folder.join("sdmc")).unwrap();
        let sd = SdCard::open_with(folder.join("sdmc").to_str().unwrap(), Some(folder.join("work"))).unwrap();
        sd.write("species/table.bin", b"mine").unwrap();
        sd.write("species/registry.json", b"mine").unwrap();
        for personal in ["save/bank.bin", "saves/1/main", "plugin/menu.ini", "music/gen6_sound.bcsar"] {
            let path = sd.root().join(personal);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"personal").unwrap();
        }
        let shared = sd.shared_files().unwrap();
        assert!(shared.contains_key("species/table.bin") && shared.contains_key("species/registry.json"));
        assert!(shared.keys().all(|name| SdCard::is_shared(name)));

        let names = vec!["species/table.bin".to_string(), "species/model/0.raw".to_string()];
        sd.install_shared(&names, |_, to| fs::write(to, b"theirs").map_err(|e| e.to_string())).unwrap();
        assert_eq!(fs::read(sd.root().join("species/table.bin")).unwrap(), b"theirs");
        assert_eq!(sd.read("species/table.bin").unwrap(), b"theirs");
        assert_eq!(fs::read(sd.models_folder().join("0.raw")).unwrap(), b"theirs");
        assert!(sd.read("species/registry.json").is_none());
        assert_eq!(fs::read(sd.root().join("saves/1/main")).unwrap(), b"personal");
        assert!(sd.root().join("plugin/menu.ini").exists() && sd.versions().len() == 1);
        for bad in ["../x", "saves/1/main", "plugin/menu.ini", "a//b", "C:/x", "a\\b"] {
            assert!(sd.install_shared(&[bad.to_string()], |_, _| Ok(())).is_err(), "{bad}");
        }
        let _ = fs::remove_dir_all(folder);
    }
}
