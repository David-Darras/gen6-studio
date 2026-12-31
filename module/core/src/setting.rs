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

use std::path::PathBuf;

use crate::game::Game;

/// What Gen6 Studio keeps between two runs: the folders that the user gave, and the open page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    /// The dump of the romfs.
    pub dump: Option<String>,
    /// The dump of the romfs of the update, when it is not next to the dump of the game.
    pub update: Option<String>,
    /// The folder of the SD card.
    pub sd: Option<String>,
    /// The folder of the Gen6 plugin, which the button Run builds.
    pub plugin: Option<String>,
    /// The folder of devkitPro, which has the shell of the build.
    pub devkitpro: Option<String>,
    /// The program of the emulator, which the button Run starts.
    pub emulator: Option<String>,
    /// The address `ip:port` of the FTP server of a console: the button Run sends to it instead of starting the emulator.
    pub console_ftp: Option<String>,
    /// The game file that the emulator starts (one for each game).
    pub rom: Option<String>,
    /// true: the button Run builds the plugin from its sources. false: it downloads the published one.
    pub build_plugin: bool,
    /// The save file of the game (`main`), which the page Save edits.
    pub save: Option<String>,
    /// The title of the page that was open at the last run.
    pub page: Option<String>,
    /// true: the dark mode. false: the light mode.
    pub dark: bool,
    /// The key of DeepL, for the translation of the texts.
    pub deepl: Option<String>,
}

fn base() -> Option<PathBuf> {
    // GEN6_CONFIG_DIR gives another folder (for the tests).
    if let Some(folder) = std::env::var_os("GEN6_CONFIG_DIR") {
        return Some(PathBuf::from(folder));
    }
    let base = std::env::var_os("APPDATA").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(base)
}

/// The folder of Gen6 Studio in the application data of the user: what belongs to the computer, not to the game.
pub fn own_folder() -> Option<PathBuf> {
    Some(base()?.join("Gen6Studio"))
}

/// The folder where Gen6 Studio keeps the copies of the save before it writes it.
pub fn save_copies_folder() -> PathBuf {
    base().unwrap_or_else(std::env::temp_dir).join("Gen6Studio").join("save_backups").join(Game::current().title_id())
}

/// The file of the settings: in the folder of the application data of the user.
fn file() -> Option<PathBuf> {
    Some(base()?.join("Gen6Studio").join("settings.txt"))
}

/// The keys that each game has for itself: the file keeps them as `key.<title id>`.
const GAME_KEYS: [&str; 3] = ["update", "save", "rom"];

/// Reads the settings of a game from their text: one `key=value` on each line.
pub fn parse(text: &str, game: Game) -> Settings {
    let mut settings = Settings::default();
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else { continue };
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        let key = match key.trim().split_once('.') {
            Some((key, id)) if id == game.title_id() && GAME_KEYS.contains(&key) => key,
            Some(_) => continue,
            None if GAME_KEYS.contains(&key.trim()) => continue,
            None => key.trim(),
        };
        match key {
            "dump" => settings.dump = Some(value.to_string()),
            "update" => settings.update = Some(value.to_string()),
            "sd" => settings.sd = Some(value.to_string()),
            "plugin" => settings.plugin = Some(value.to_string()),
            "devkitpro" => settings.devkitpro = Some(value.to_string()),
            "save" => settings.save = Some(value.to_string()),
            "emulator" => settings.emulator = Some(value.to_string()),
            "console_ftp" => settings.console_ftp = Some(value.to_string()),
            "rom" => settings.rom = Some(value.to_string()),
            "page" => settings.page = Some(value.to_string()),
            "dark" => settings.dark = value == "1",
            "build_plugin" => settings.build_plugin = value == "1",
            "deepl" => settings.deepl = Some(value.to_string()),
            _ => {}
        }
    }
    settings
}

/// Writes the settings of a game as text.
pub fn format(settings: &Settings, game: Game) -> String {
    let mut text = String::new();
    if let Some(dump) = &settings.dump {
        text.push_str(&format!("dump={dump}\n"));
    }
    if let Some(update) = &settings.update {
        text.push_str(&format!("update.{}={update}\n", game.title_id()));
    }
    if let Some(sd) = &settings.sd {
        text.push_str(&format!("sd={sd}\n"));
    }
    if let Some(plugin) = &settings.plugin {
        text.push_str(&format!("plugin={plugin}\n"));
    }
    if let Some(devkitpro) = &settings.devkitpro {
        text.push_str(&format!("devkitpro={devkitpro}\n"));
    }
    if let Some(emulator) = &settings.emulator {
        text.push_str(&format!("emulator={emulator}\n"));
    }
    if let Some(address) = &settings.console_ftp {
        text.push_str(&format!("console_ftp={address}\n"));
    }
    if let Some(rom) = &settings.rom {
        text.push_str(&format!("rom.{}={rom}\n", game.title_id()));
    }
    if let Some(save) = &settings.save {
        text.push_str(&format!("save.{}={save}\n", game.title_id()));
    }
    if let Some(page) = &settings.page {
        text.push_str(&format!("page={page}\n"));
    }
    if settings.build_plugin {
        text.push_str("build_plugin=1\n");
    }
    if settings.dark {
        text.push_str("dark=1\n");
    }
    if let Some(key) = &settings.deepl {
        text.push_str(&format!("deepl={key}\n"));
    }
    text
}

/// The settings of the last run, for the game that is open.
pub fn read() -> Settings {
    file().and_then(|path| std::fs::read_to_string(path).ok()).map(|text| parse(&text, Game::current())).unwrap_or_default()
}

/// Keeps the settings for the next run: the lines of the other games stay. A failure is not an error: Gen6 Studio works without it.
pub fn write(settings: &Settings) {
    if let Some(file) = file() {
        if let Some(folder) = file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let old = std::fs::read_to_string(&file).unwrap_or_default();
        let _ = std::fs::write(file, merge(&old, settings, Game::current()));
    }
}

/// The games that were opened, each with its dump: the file keeps them as `game.<title id>`.
pub fn games() -> Vec<(Game, String)> {
    games_of(&file().and_then(|path| std::fs::read_to_string(path).ok()).unwrap_or_default())
}

fn games_of(text: &str) -> Vec<(Game, String)> {
    let dump_of = |game: Game| {
        let key = format!("game.{}=", game.title_id());
        text.lines().find_map(|line| line.strip_prefix(&key)).map(str::trim).filter(|path| !path.is_empty())
    };
    Game::ALL.iter().filter_map(|&game| dump_of(game).map(|path| (game, path.to_string()))).collect()
}

/// Keeps the dump of a game in the list of the games. An empty path takes the game out of the list.
pub fn remember_game(game: Game, dump: &str) {
    if let Some(file) = file() {
        if let Some(folder) = file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let old = std::fs::read_to_string(&file).unwrap_or_default();
        let _ = std::fs::write(file, with_game(&old, game, dump));
    }
}

fn with_game(old: &str, game: Game, dump: &str) -> String {
    let key = format!("game.{}=", game.title_id());
    let mut text: String = old.lines().filter(|line| !line.starts_with(&key)).map(|line| format!("{line}\n")).collect();
    if !dump.is_empty() {
        text.push_str(&format!("{key}{dump}\n"));
    }
    text
}

/// The text of the file with the settings of a game: the lines of the other games stay.
fn merge(old: &str, settings: &Settings, game: Game) -> String {
    let mut text = format(settings, game);
    let others = old.lines().filter(|line| {
        // The list of the games is not part of the settings: all of it stays.
        line.split_once('=').and_then(|(key, _)| key.split_once('.')).is_some_and(|(key, id)| key == "game" || id != game.title_id() && GAME_KEYS.contains(&key))
    });
    for line in others {
        text.push_str(line);
        text.push('\n');
    }
    text
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn the_settings_are_read_back() {
        let settings = Settings { dump: Some("C:/game/romfs".into()), update: Some("D:/update/romfs".into()), sd: Some("C:/emu/sdmc/gen6-studio".into()), plugin: Some("C:/work/gen6_studio_plugin".into()), devkitpro: Some("C:/devkitPro".into()), console_ftp: Some("192.168.1.94:5000".into()), emulator: Some("C:/Azahar/azahar.exe".into()), rom: Some("C:/game.cci".into()), build_plugin: true, save: Some("C:/emu/title/data/00000001/main".into()), page: None, dark: true, deepl: Some("key:fx".into()) };
        assert_eq!(parse(&format(&settings, Game::X), Game::X), settings);
    }

    #[test]
    fn a_missing_or_empty_value_is_none() {
        assert_eq!(parse("dump=\nsd=  \nother=1\nno equal sign", Game::X), Settings::default());
        assert_eq!(parse("sd=D:/card", Game::X).sd.as_deref(), Some("D:/card"));
        assert_eq!(format(&Settings::default(), Game::X), "");
    }

    #[test]
    fn each_game_keeps_its_save() {
        let of = |save: &str| Settings { sd: Some("D:/card".into()), save: Some(save.into()), ..Settings::default() };
        let text = merge(&merge("", &of("x/main"), Game::X), &of("as/main"), Game::AlphaSapphire);
        assert_eq!(parse(&text, Game::X), of("x/main"));
        assert_eq!(parse(&text, Game::AlphaSapphire), of("as/main"));
        assert_eq!(parse(&text, Game::Y).save, None);
    }

    #[test]
    fn the_games_stay_when_the_settings_are_written() {
        let text = with_game(&with_game("", Game::X, "C:/x/romfs"), Game::AlphaSapphire, "C:/as/romfs");
        let written = merge(&text, &Settings { sd: Some("D:/card".into()), ..Settings::default() }, Game::X);
        assert_eq!(games_of(&written), vec![(Game::X, "C:/x/romfs".to_string()), (Game::AlphaSapphire, "C:/as/romfs".to_string())]);
        assert_eq!(games_of(&with_game(&written, Game::X, "")), vec![(Game::AlphaSapphire, "C:/as/romfs".to_string())]);
        assert_eq!(parse(&written, Game::X).sd.as_deref(), Some("D:/card"));
    }

    #[test]
    fn a_path_can_have_an_equal_sign() {
        assert_eq!(parse("dump=C:/a=b/romfs", Game::X).dump.as_deref(), Some("C:/a=b/romfs"));
    }
}

/// The title of the page that was open at the last run, when there is one.
pub fn remembered_page() -> Option<String> {
    read().page
}

/// true when the last run was in the dark mode.
pub fn remembered_dark() -> bool {
    read().dark
}

/// The key of DeepL that the user gave, if any.
pub fn deepl_key() -> Option<String> {
    read().deepl
}

/// Keeps the key of DeepL (an empty key removes it). The other settings stay as they are.
pub fn save_deepl_key(key: &str) {
    let mut settings = read();
    settings.deepl = Some(key.trim().to_string()).filter(|key| !key.is_empty());
    write(&settings);
}

/// Keeps the mode (dark or light). The other settings stay as they are.
pub fn save_dark(dark: bool) {
    let mut settings = read();
    if settings.dark != dark {
        settings.dark = dark;
        write(&settings);
    }
}

/// Keeps the title of the page that is open. The other settings stay as they are.
pub fn save_page(title: &str) {
    let mut settings = read();
    if settings.page.as_deref() == Some(title) {
        return;
    }
    settings.page = Some(title.to_string());
    write(&settings);
}
