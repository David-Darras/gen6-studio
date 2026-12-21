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
    // The older versions used the folder `SangoStudio`: it becomes the folder of this program, once.
    let (old, new) = (base.join("SangoStudio"), base.join("Gen6Studio"));
    if old.is_dir() && !new.exists() {
        let _ = std::fs::rename(old, new);
    }
    Some(base)
}

/// The folder of Gen6 Studio in the application data of the user: what belongs to the computer, not to the game.
pub fn own_folder() -> Option<PathBuf> {
    Some(base()?.join("Gen6Studio"))
}

/// The folder where Gen6 Studio keeps the copies of the save before it writes it.
pub fn save_copies_folder() -> PathBuf {
    base().unwrap_or_else(std::env::temp_dir).join("Gen6Studio").join("save_backups")
}

/// The file of the settings: in the folder of the application data of the user.
fn file() -> Option<PathBuf> {
    Some(base()?.join("Gen6Studio").join("settings.txt"))
}

/// The files of the first versions, which kept only the dump: read when the new file is not there.
fn old_files() -> Vec<PathBuf> {
    let Some(base) = base() else { return Vec::new() };
    vec![base.join("Gen6Studio").join("dump_path.txt"), base.join("SangoStudio").join("dump_path.txt"), base.join("SangoEditor").join("dump_path.txt")]
}

/// Reads the settings from their text: one `key=value` on each line.
pub fn parse(text: &str) -> Settings {
    let mut settings = Settings::default();
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else { continue };
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        match key.trim() {
            "dump" => settings.dump = Some(value.to_string()),
            "update" => settings.update = Some(value.to_string()),
            "sd" => settings.sd = Some(value.to_string()),
            "plugin" => settings.plugin = Some(value.to_string()),
            "devkitpro" => settings.devkitpro = Some(value.to_string()),
            "save" => settings.save = Some(value.to_string()),
            "page" => settings.page = Some(value.to_string()),
            "dark" => settings.dark = value == "1",
            "deepl" => settings.deepl = Some(value.to_string()),
            _ => {}
        }
    }
    settings
}

/// Writes the settings as text.
pub fn format(settings: &Settings) -> String {
    let mut text = String::new();
    if let Some(dump) = &settings.dump {
        text.push_str(&format!("dump={dump}\n"));
    }
    if let Some(update) = &settings.update {
        text.push_str(&format!("update={update}\n"));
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
    if let Some(save) = &settings.save {
        text.push_str(&format!("save={save}
"));
    }
    if let Some(page) = &settings.page {
        text.push_str(&format!("page={page}\n"));
    }
    if settings.dark {
        text.push_str("dark=1\n");
    }
    if let Some(key) = &settings.deepl {
        text.push_str(&format!("deepl={key}\n"));
    }
    text
}

/// The settings of the last run.
pub fn read() -> Settings {
    if let Some(text) = file().and_then(|path| std::fs::read_to_string(path).ok()) {
        return parse(&text);
    }
    // A first version kept only the path of the dump, alone on the first line.
    let dump = old_files()
        .into_iter()
        .find_map(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| text.lines().next().map(|line| line.trim().to_string()))
        .filter(|line| !line.is_empty());
    Settings { dump, ..Settings::default() }
}

/// Keeps the settings for the next run. A failure is not an error: Gen6 Studio works without it.
pub fn write(settings: &Settings) {
    if let Some(file) = file() {
        if let Some(folder) = file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let _ = std::fs::write(file, format(settings));
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn the_settings_are_read_back() {
        let settings = Settings { dump: Some("C:/game/romfs".into()), update: Some("D:/update/romfs".into()), sd: Some("C:/emu/sdmc/gen6-studio".into()), plugin: Some("C:/work/gen6_studio_plugin".into()), devkitpro: Some("C:/devkitPro".into()), save: Some("C:/emu/title/data/00000001/main".into()), page: None, dark: true, deepl: Some("key:fx".into()) };
        assert_eq!(parse(&format(&settings)), settings);
    }

    #[test]
    fn a_missing_or_empty_value_is_none() {
        assert_eq!(parse("dump=\nsd=  \nother=1\nno equal sign"), Settings::default());
        assert_eq!(parse("sd=D:/card").sd.as_deref(), Some("D:/card"));
        assert_eq!(format(&Settings::default()), "");
    }

    #[test]
    fn a_path_can_have_an_equal_sign() {
        assert_eq!(parse("dump=C:/a=b/romfs").dump.as_deref(), Some("C:/a=b/romfs"));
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
