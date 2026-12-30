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

//! Shared base of Gen6 Studio.
//!
//! The formats of the game, the checks and the export to the SD card will live here.

mod dump;
mod game_archives;
mod game_texts;
mod sd;
pub mod setting;

pub mod cart;
pub mod animation;
pub mod camera_file;
pub mod game;
pub mod glow;
pub mod idle_parts;
pub mod model_colors;
pub mod model_version;
pub mod shading;
pub mod model_settings;
pub mod backup;
pub mod bch_map;
pub mod bundle;
pub mod bytes;
pub mod clim;
pub mod csv_text;
pub mod custom_ability;
pub mod custom_item;
pub mod custom_type;
pub mod evolution;
pub mod experience;
pub mod fashion;
pub mod file_lists;
pub mod font;
pub mod garc;
pub mod item_icons;
pub mod language_tags;
pub mod learnset;
pub mod lz;
pub mod mega_evolution;
pub mod gpu;
pub mod model;
pub mod motion;
pub mod patricia;
pub mod pica;
pub mod sequence_commands;
pub mod modified;
pub mod mods;
pub mod moves;
pub mod natures;
pub mod online;
pub mod posing;
pub mod skeletal;
pub mod render;
pub mod tables;
pub mod text;
pub mod text_tags;
pub mod trainer;

pub use backup::Backup;
pub use bundle::Bundle;
pub use clim::Clim;
pub use dump::Dump;
pub use garc::Garc;
pub use dump::archive_path;
pub use setting::{games, remember_game, remembered_dark, remembered_page, save_dark, save_page};
pub use sd::{change_count, content_removed, default_workspace, erase_count, removal_count, set_workspace, write_whole, Erased, Restored, Saves, SdCard, Version, PLUGIN_FOLDER, SD_FOLDER_NAME};

/// The name of the application.
pub const NAME: &str = "Gen6 Studio";

/// The version of the application: for a published program, the tag of its release; else the one of the sources.
pub const VERSION: &str = match option_env!("GEN6_RELEASE") {
    Some(tag) => without_v(tag),
    None => env!("CARGO_PKG_VERSION"),
};

/// A tag without its first "v": the pages write it themselves.
const fn without_v(tag: &str) -> &str {
    if let [b'v', rest @ ..] = tag.as_bytes() {
        if let Ok(number) = std::str::from_utf8(rest) {
            return number;
        }
    }
    tag
}

/// The only game that Gen6 Studio supports.
pub const GAME: &str = "Pokemon Alpha Sapphire";

/// The only version of that game that Gen6 Studio supports.
pub const GAME_VERSION: &str = "1.4";

/// What all the pages share while the application runs.
#[derive(Default)]
pub struct Session {
    /// The dump of the romfs of the game. Gen6 Studio only reads it.
    pub dump: Option<Dump>,
    /// The folder of the SD card. Gen6 Studio puts here the files that it changed.
    pub sd: Option<SdCard>,
    /// The save file of the game, which the page Save edits. It is not needed by the other pages.
    pub save_file: Option<std::path::PathBuf>,
    /// True when the arrow keys belong to the page. False when they change the page of the side bar.
    pub focus_page: bool,
}

impl Session {
    /// A session that opens the two folders of the last run, when they are still there.
    pub fn restore() -> Session {
        let mut dump = setting::read().dump.and_then(|path| Dump::open(&path).ok());
        // The dump gives the game: the other settings are read for this game.
        let settings = setting::read();
        if let (Some(dump), Some(update)) = (dump.as_mut(), &settings.update) {
            let _ = dump.set_update(update);
        }
        if let Some(dump) = &dump {
            setting::remember_game(dump.game(), &dump.root().to_string_lossy());
        }
        Session {
            dump,
            sd: settings.sd.and_then(|path| SdCard::open(&path).ok()),
            save_file: settings.save.map(std::path::PathBuf::from).filter(|path| path.is_file()),
            focus_page: false,
        }
    }

    /// Takes a folder as the dump, and keeps it for the next run.
    pub fn set_dump(&mut self, path: &str) -> Result<(), String> {
        let mut dump = Dump::open(path)?;
        if let Some(update) = setting::read().update {
            // A folder of the update that is gone must not stop the dump of the game.
            let _ = dump.set_update(&update);
        }
        // Each game has its own folder on the card.
        if let Some(sd) = self.sd.take() {
            self.sd = if sd.game() == dump.game() { Some(sd) } else { SdCard::open(&sd.root().to_string_lossy()).ok() };
        }
        setting::remember_game(dump.game(), &dump.root().to_string_lossy());
        self.dump = Some(dump);
        self.save_file = setting::read().save.map(std::path::PathBuf::from).filter(|path| path.is_file());
        self.save();
        Ok(())
    }

    /// Takes a folder as the dump of the update, and keeps it for the next run. An empty path: the one next to the dump.
    pub fn set_update(&mut self, path: &str) -> Result<(), String> {
        let dump = self.dump.as_mut().ok_or("Give the romfs dump of the game first.")?;
        dump.set_update(path)?;
        let kept = Some(path.trim().trim_matches('"').to_string()).filter(|path| !path.is_empty());
        setting::write(&setting::Settings { update: kept, ..setting::read() });
        Ok(())
    }

    /// Takes a folder as the SD card (its root, or the folder `sdmc` of an emulator), makes the folder of the studio in it, and keeps it
    /// for the next run.
    pub fn set_sd(&mut self, path: &str) -> Result<(), String> {
        let sd = SdCard::open(&sd::folder_of_the_studio(path)?)?;
        self.sd = Some(sd);
        self.save();
        Ok(())
    }

    /// Takes a file as the save of the game, and keeps it for the next run. The page Save checks what is in the file.
    pub fn set_save_file(&mut self, path: &str) -> Result<(), String> {
        let path = std::path::PathBuf::from(path.trim().trim_matches('"'));
        if !path.is_file() {
            return Err("There is no file at this place. Choose the file `main` of the save.".into());
        }
        self.save_file = Some(path);
        self.save();
        Ok(())
    }

    /// Says what is missing before the editors can work: the two folders are needed.
    pub fn missing(&self) -> Option<&'static str> {
        match (&self.dump, &self.sd) {
            (None, None) => Some("Choose the romfs dump and the SD card folder in Home first."),
            (None, Some(_)) => Some("Choose the romfs dump in Home first."),
            (Some(_), None) => Some("Choose the SD card folder in Home first."),
            (Some(_), Some(_)) => None,
        }
    }

    fn save(&self) {
        setting::write(&setting::Settings {
            dump: self.dump.as_ref().map(|d| d.root().to_string_lossy().to_string()),
            sd: self.sd.as_ref().map(|s| s.root().to_string_lossy().to_string()),
            save: self.save_file.as_ref().map(|s| s.to_string_lossy().to_string()).or_else(|| setting::read().save),
            ..setting::read()
        });
    }
}

#[cfg(test)]
mod test {
    #[test]
    fn the_version_of_a_tag_has_no_v() {
        assert_eq!(super::without_v("v0.2.0"), "0.2.0");
        assert_eq!(super::without_v("0.2.0"), "0.2.0");
    }

    use super::*;

    #[test]
    fn the_editors_need_the_two_folders() {
        let mut session = Session::default();
        assert!(session.missing().unwrap().contains("dump and the SD card"));
        session.sd = SdCard::open(&std::env::temp_dir().to_string_lossy()).ok();
        assert_eq!(session.missing(), Some("Choose the romfs dump in Home first."));
    }
}
