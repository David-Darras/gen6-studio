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

use std::path::{Component, Path, PathBuf};
use crate::game::Game;

mod versions;
pub use versions::{Restored, Saves, Version};

/// The name of the folder that Gen6 Studio uses inside the folder `sdmc` of the emulator.
pub const SD_FOLDER_NAME: &str = "gen6-studio";

/// The name of that folder in the older versions.
const OLD_SD_FOLDER_NAME: &str = "sango-studio";

/// The file that tells the plugin that something changed.
pub const RELOAD_FILE: &str = "reload.bin";
const RELOAD_SIGNATURE: &[u8; 4] = b"SREL";
/// The size of one path in the file `reload.bin`.
const RELOAD_PATH_SIZE: usize = 64;
/// The most paths in the file `reload.bin`. The oldest one goes first.
const RELOAD_MAX_PATHS: usize = 256;
/// The signature of the part of `reload.bin` that tells the last changes.
const RECENT_SIGNATURE: &[u8; 4] = b"SLST";
/// The most changes that this part keeps. The oldest one goes first.
const RECENT_MAX: usize = 16;

/// The paths in the folder of the studio that the plugin reads: the other files stay on the computer. A folder ends with `/`.
const PUBLISHED: &[&str] = &[
    "reload.bin",
    "names/",
    "font/",
    "layout/",
    "battle/",
    "species/table.bin",
    "species/form_moves.bin",
    "species/gigantamax.bin",
    "species/data/",
    "species/pokedex_data.bin",
    "species/icon/",
    "species/picture/",
    "species/icon_map.bin",
    "species/idle_effects.csv",
    "species/egg_designs.csv",
    "species/fusions.csv",
    "species/hatch/",
    "species/cry/",
    "species/level_up_moves/",
    "species/egg_moves/",
    "species/evolution/",
    "species/evolution_form/",
    "species/mega_evolution/",
    "leveling_rate/",
    "trainer/",
    "choreography/",
    "effect/",
    "script/",
    "event/",
    "dexnav/",
    "game_text/",
    "ability/",
    "move/data/",
    "move/custom/",
    "move/rules/",
    "item/data/",
    "item/custom/",
    "item/rules/",
    "item/icon/",
    "type/",
    "status/",
    "formula/",
    "nature/",
    "overworld/model/",
    "overworld/special_motion/",
    "player/",
    "soaring/",
    "title/",
    "weather/",
    "shop/",
    "machine/",
    "hidden_item/",
    "berry_tree/",
    "training/",
    "amie/",
    "maison/",
    "training_battle/",
    "contest/",
    "story_text/",
    "static/",
    "features.ini",
    "rom.ini",
];

/// The files that stay on the SD card only: the 3D models of the packs (some hundreds of megabytes, made again from the packs) and the maps of
/// the World page (the editor of the maps writes them there).
const CARD_ONLY: [&str; 6] = ["species/model/", "overworld/", "music/", "save/", "saves/", "plugin/"];

/// The folder of the files of the plugin (the settings of its menu, what its editors write, its logs) in the folder of the studio of the SD
/// card. The studio does not read, move or remove them.
pub const PLUGIN_FOLDER: &str = "plugin";

/// The folder of the maps in the folder of the studio of the SD card.
pub const OVERWORLD_FOLDER: &str = "overworld";

/// Where the older versions of the editor of the maps wrote its files, in `gen6` (next to the folder of the studio), and where they are
/// now, in `overworld`.
const OLD_MAP_PLACES: [(&str, &str); 5] = [("overworld_model", "model"), ("land", "land"), ("area", "area"), ("matrix", "matrix"), ("zone", "zone")];

/// The places of the files in the older versions of the studio, and where they are now. A folder ends with `/`.
const OLD_PLACES: [(&str, &str); 7] = [
    ("pokemon/data/", "species/data/"),
    ("pokemon/pokedex_data.bin", "species/pokedex_data.bin"),
    ("pokemon/icon/", "species/icon/"),
    ("pokemon/egg_moves/", "species/egg_moves/"),
    ("pokemon/experience/", "leveling_rate/"),
    ("text/", "game_text/"),
    ("archive/100/", "species/cry/"),
];

/// The folder on the computer where the studio keeps all its files. When it is set, the folder of the SD card only gets the files that the
/// plugin reads (see [`SdCard::published`]). Set once, when the program starts.
static WORKSPACE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Tells where the studio keeps its files on the computer.
pub fn set_workspace(folder: PathBuf) {
    let _ = WORKSPACE.set(folder);
}

/// The place of the files of the studio on the computer, when nothing else is chosen.
pub fn default_workspace() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(base.join("Gen6Studio").join("workspace"))
}

/// How many times the files of the studio were all erased or restored in this session: the pages that keep a copy of them read them again
/// when it changes.
static ERASED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// How many times the files of the studio changed in this session. See [`change_count`].
static CHANGES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A number that grows each time that the studio writes or removes a file: a page that shows data of other pages (names, lists) reads it
/// again when the number is not the one of its last read.
pub fn change_count() -> u64 {
    CHANGES.load(std::sync::atomic::Ordering::Relaxed)
}

fn count_change() {
    CHANGES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// How many times [`SdCard::erase_everything`] or [`SdCard::restore_version`] replaced the files.
pub fn erase_count() -> u32 {
    ERASED.load(std::sync::atomic::Ordering::Relaxed)
}

/// What [`SdCard::erase_everything`] removed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Erased {
    /// The files and the bytes of the folder of the studio on the computer.
    pub computer: (usize, u64),
    /// The files and the bytes of the folder of the studio on the SD card, with the maps and the 3D models.
    pub card: (usize, u64),
}

/// Writes a file in one step: the bytes go in a new file next to it, which then takes its name. The game that reads the file at the
/// same time gets the whole old file or the whole new one, never an empty or a cut one. When the file cannot be replaced (a program
/// keeps it open), it is written in place.
pub fn write_whole(path: impl AsRef<Path>, bytes: impl AsRef<[u8]>) -> std::io::Result<()> {
    let (path, bytes) = (path.as_ref(), bytes.as_ref());
    let Some(name) = path.file_name() else { return std::fs::write(path, bytes) };
    let mut part = name.to_os_string();
    part.push(".part");
    let part = path.with_file_name(part);
    std::fs::write(&part, bytes)?;
    for _ in 0..3 {
        if std::fs::rename(&part, path).is_ok() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let _ = std::fs::remove_file(&part);
    std::fs::write(path, bytes)
}

/// The size and the time of a file.
struct Details {
    size: u64,
    time: std::time::SystemTime,
}

/// The files that the menu of the plugin writes on the SD card.
const PLUGIN_WRITES: &[&str] = &["species/data/", "move/data/", "item/data/", "machine/moves.csv", "type/chart.bin"];

/// Two files that the studio writes one after the other have about the same time.
const CLOCK_STEP: std::time::Duration = std::time::Duration::from_secs(10);

/// True when the two files are there with the same bytes.
fn same_bytes(a: &Path, b: &Path) -> bool {
    let size = |path: &Path| std::fs::metadata(path).ok().map(|data| data.len());
    size(a).is_some() && size(a) == size(b) && matches!((std::fs::read(a), std::fs::read(b)), (Ok(a), Ok(b)) if a == b)
}

/// True when the file is there with these bytes.
fn has_bytes(path: &Path, bytes: &[u8]) -> bool {
    std::fs::metadata(path).is_ok_and(|data| data.len() == bytes.len() as u64) && std::fs::read(path).is_ok_and(|found| found == bytes)
}

/// What [`SdCard::batch`] keeps for its end.
#[derive(Default)]
struct Batch {
    /// The folders whose list must be written again.
    folders: std::collections::BTreeSet<String>,
    /// The changed paths, and if the plugin must have the path in its list.
    changes: Vec<(String, bool)>,
}

thread_local! {
    /// The work of [`SdCard::batch`] that runs in this thread.
    static BATCH: std::cell::RefCell<Option<Batch>> = const { std::cell::RefCell::new(None) };
}

/// True for the name of the folder of one game: its number.
fn is_game_folder(name: &str) -> bool {
    name.len() == 16 && crate::game::Game::from_title_id(name).is_some()
}

/// The files of the studio.
///
/// The studio keeps all its files in a folder of the computer (the workspace, see [`set_workspace`]). The folder of the SD card, in the
/// folder `sdmc` of the emulator, only gets a copy of the files that the plugin reads: the plugin loads them from there, also while the
/// game runs. The romfs dump is read only. Without a workspace, the folder of the SD card holds everything.
#[derive(Clone, Debug)]
pub struct SdCard {
    /// The folder of Gen6 Studio on the SD card. Each game has its own folder in it, named by its number (see [`SdCard::root`]).
    base_root: PathBuf,
    /// The folder of the files of the studio on the computer: the same as `base_root` when there is no workspace.
    base_local: PathBuf,
    /// The game that was open when the card opened. A work that runs in the background keeps its game when the user opens another one.
    game: Game,
}

impl SdCard {
    /// Checks a folder. It can be the folder of Gen6 Studio itself, the folder `sdmc` (then the folder of Gen6 Studio is made
    /// inside it), or the folder of a game in the folder of Gen6 Studio, as [`SdCard::root`] gives it.
    pub fn open(path: &str) -> Result<SdCard, String> {
        Self::open_with(path, WORKSPACE.get().cloned())
    }

    /// The same, with the folder of the files of the studio on the computer (None: the SD card holds everything).
    pub fn open_with(path: &str, workspace: Option<PathBuf>) -> Result<SdCard, String> {
        let card = Self::find(path, workspace)?;
        card.move_the_files_of_one_game()?;
        if card.is_split() {
            std::fs::create_dir_all(card.local()).map_err(|e| format!("Cannot make {}: {e}", card.local().display()))?;
            card.move_files_to_the_computer()?;
        }
        Ok(card)
    }

    /// Opens the folder of a card that is open already, from its [`SdCard::root`]. It does not compare all the files of the card and of the
    /// computer as [`SdCard::open`] does: a page can call it while it draws.
    pub fn open_again(path: &str) -> Result<SdCard, String> {
        Self::find(path, WORKSPACE.get().cloned())
    }

    /// Checks a folder, and gives the card without a look at its files.
    fn find(path: &str, workspace: Option<PathBuf>) -> Result<SdCard, String> {
        let path = path.trim().trim_matches('"');
        if path.is_empty() {
            return Err("Give the folder of the SD card.".into());
        }
        let mut given = Path::new(path);
        // A path of the older versions: the folder was renamed.
        let renamed = given.with_file_name(SD_FOLDER_NAME);
        if !given.exists() && given.file_name().is_some_and(|name| name.eq_ignore_ascii_case(OLD_SD_FOLDER_NAME)) && renamed.is_dir() {
            given = renamed.as_path();
        }
        // The folder of a game stands for the folder that holds it: [`SdCard::root`] adds the game again.
        if given.file_name().and_then(|name| name.to_str()).is_some_and(is_game_folder) {
            if let Some(parent) = given.parent().filter(|parent| parent.is_dir()) {
                given = parent;
            }
        }
        if given.is_file() {
            return Err("This is a file, not a folder.".into());
        }
        if !given.exists() {
            return Err("This folder does not exist.".into());
        }
        let root = if given.file_name().is_some_and(|name| name.eq_ignore_ascii_case("sdmc")) {
            let inner = given.join(SD_FOLDER_NAME);
            Self::take_the_old_folder(&given.join(OLD_SD_FOLDER_NAME), &inner);
            std::fs::create_dir_all(&inner).map_err(|e| format!("Cannot make {}: {e}", inner.display()))?;
            inner
        } else if given.file_name().is_some_and(|name| name.eq_ignore_ascii_case(OLD_SD_FOLDER_NAME)) {
            let new = given.with_file_name(SD_FOLDER_NAME);
            Self::take_the_old_folder(given, &new);
            if new.is_dir() { new } else { given.to_path_buf() }
        } else {
            given.to_path_buf()
        };
        // The folder must accept new files.
        let probe = root.join(".gen6_write_test");
        std::fs::write(&probe, b"x").map_err(|e| format!("Cannot write in this folder: {e}"))?;
        let _ = std::fs::remove_file(&probe);
        let local = workspace.unwrap_or_else(|| root.clone());
        Ok(SdCard { base_root: root, base_local: local, game: Game::current() })
    }

    /// The older versions named the folder of the studio `sango-studio`: it takes the new name when the new folder is not there.
    fn take_the_old_folder(old: &Path, new: &Path) {
        if old.is_dir() && !new.exists() {
            let _ = std::fs::rename(old, new);
        }
    }

    /// The folder of the SD card for the game that is open (the plugin reads it): the folder of Gen6 Studio, then the number of the game.
    pub fn root(&self) -> PathBuf {
        self.root_dir()
    }

    fn root_dir(&self) -> PathBuf {
        self.base_root.join(self.game.title_id())
    }

    fn local_dir(&self) -> PathBuf {
        self.base_local.join(self.game.title_id())
    }

    /// The versions before the folders of the games kept the files of Omega Ruby and Alpha Sapphire in the folder of the studio itself.
    /// They go in the folder of the game that is open, once, when it is Omega Ruby or Alpha Sapphire and its folder does not exist yet.
    fn move_the_files_of_one_game(&self) -> Result<(), String> {
        if self.game.is_x_y() {
            return Ok(());
        }
        let is_game_folder = |name: &std::ffi::OsStr| Game::ALL.iter().any(|game| name.eq_ignore_ascii_case(game.title_id()));
        for (base, folder) in [(&self.base_root, self.root_dir()), (&self.base_local, self.local_dir())] {
            if folder.exists() {
                continue;
            }
            let Ok(entries) = std::fs::read_dir(base) else { continue };
            let old: Vec<_> = entries.flatten().filter(|entry| entry.file_name() != PLUGIN_FOLDER && !is_game_folder(&entry.file_name()) && entry.file_name() != ".gen6_write_test").collect();
            if old.is_empty() {
                continue;
            }
            std::fs::create_dir_all(&folder).map_err(|e| format!("Cannot make {}: {e}", folder.display()))?;
            for entry in old {
                let to = folder.join(entry.file_name());
                std::fs::rename(entry.path(), &to).map_err(|e| format!("{}: {e}", to.display()))?;
            }
        }
        Ok(())
    }

    /// The game whose files this card holds.
    pub fn game(&self) -> Game {
        self.game
    }

    /// The folder of the files of the plugin that all the games share.
    pub fn plugin_folder(&self) -> PathBuf {
        self.base_root.join(PLUGIN_FOLDER)
    }

    /// The folder of the maps, in the folder of the studio of the SD card: `overworld`. The editor of the maps writes the files of the
    /// land, the areas, the matrices, the zones and the models of the characters there, and the plugin reads them. They are only on the SD card.
    pub fn overworld_folder(&self) -> PathBuf {
        self.root_dir().join(OVERWORLD_FOLDER)
    }

    /// The folder of the 3D models of the packs, in the folder of the studio of the SD card: `species/model`. The plugin reads the models
    /// from there. They are only on the SD card.
    pub fn models_folder(&self) -> PathBuf {
        self.root_dir().join("species").join("model")
    }

    /// The folder of the music files of the plugin, `music`, in the folder of the studio of the SD card. A file with the name of a music
    /// file of the game plays in place of it. The sound archive is in it too (see [`SdCard::sound_archive`]).
    pub fn bgm_folder(&self) -> PathBuf {
        self.root_dir().join("music")
    }

    /// What [`SdCard::erase_everything`] would remove.
    pub fn count_everything(&self) -> Erased {
        let count = |folder: &Path| -> (usize, u64) {
            let mut found = Vec::new();
            Self::collect(folder, "", &mut found);
            let bytes = found.iter().map(|file| std::fs::metadata(folder.join(file.trim_start_matches('/'))).map_or(0, |m| m.len())).sum();
            (found.len(), bytes)
        };
        let card = count(&self.root_dir());
        Erased { computer: if self.is_split() { count(&self.local_dir()) } else { (0, 0) }, card }
    }

    /// The copy of the sound archive that the studio writes for the sound effects: `music/gen6_sound.bcsar`.
    pub fn sound_archive(&self) -> PathBuf {
        self.bgm_folder().join("gen6_sound.bcsar")
    }

    /// Starts from zero: removes all the files of the studio on the computer and on the SD card, with the maps and the 3D models that the
    /// studio wrote on the SD card. The folders themselves stay. The settings of the program, the dump of the game and the files of the
    /// plugin that are not in the folder of the studio (the names, the events) are not touched.
    pub fn erase_everything(&self) -> Result<Erased, String> {
        let done = self.count_everything();
        let counter = self.reload_state().0;
        let mut folders = vec![self.root_dir()];
        if self.is_split() {
            folders.push(self.local_dir());
        }
        for folder in folders {
            let Ok(entries) = std::fs::read_dir(&folder) else { continue };
            for entry in entries.flatten() {
                let path = entry.path();
                if entry.file_name() == PLUGIN_FOLDER {
                    continue;
                }
                let result = if entry.file_type().is_ok_and(|kind| kind.is_dir()) { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
                result.map_err(|e| format!("{}: {e}", path.display()))?;
            }
        }
        ERASED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        // A game that runs must forget the files that are gone: with more changes than the notice can tell, it reads everything again.
        self.write_reload(counter.wrapping_add(RECENT_MAX as u32 + 1), &[], &[])?;
        Ok(done)
    }

    /// The folder where the studio keeps its files on the computer.
    pub fn local(&self) -> PathBuf {
        self.local_dir()
    }

    /// True when the files of the studio are on the computer and only a part of them goes to the SD card.
    pub fn is_split(&self) -> bool {
        self.base_local != self.base_root
    }

    /// True for a file that the plugin reads, so that it goes to the SD card: `reload.bin`, the table of the species, the data of the
    /// species, the icons, the abilities, the moves, the items, the types and the files of the archives.
    pub fn published(relative: &str) -> bool {
        PUBLISHED.iter().any(|entry| if entry.ends_with('/') { relative.starts_with(entry) } else { relative == *entry })
    }

    /// At each opening: the files that the studio wrote on the SD card before the workspace existed come to the computer, and the SD card
    /// keeps only the files that the plugin reads (all of them, as the computer has them).
    fn move_files_to_the_computer(&self) -> Result<(), String> {
        self.move_the_old_models()?;
        self.move_the_old_music()?;
        self.move_the_old_maps()?;
        let card = Self::details(&self.root_dir());
        let computer = Self::details(&self.local_dir());
        for (relative, seen) in &card {
            if relative == ".gen6_write_test" || CARD_ONLY.iter().any(|prefix| relative.starts_with(prefix)) {
                continue;
            }
            let (from, to) = (self.root_dir().join(relative), self.local_dir().join(relative));
            let is_newer = |own: &Details| {
                // The menu of the plugin writes these files while the game runs: the newer file is the one that the player wants.
                PLUGIN_WRITES.iter().any(|start| relative.starts_with(start)) && seen.time > own.time + CLOCK_STEP && !same_bytes(&from, &to)
            };
            if computer.get(relative).is_none_or(is_newer) {
                if let Some(folder) = to.parent() {
                    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
                }
                std::fs::copy(&from, &to).map_err(|e| format!("{} to {}: {e}", from.display(), to.display()))?;
            }
            if !Self::published(relative) {
                std::fs::remove_file(&from).map_err(|e| format!("{}: {e}", from.display()))?;
            }
        }
        Self::remove_empty_folders(&self.root_dir());
        self.move_to_the_new_places()?;
        // The files that the plugin reads are on the SD card, as the computer has them. The studio writes the copy of the SD card after its
        // own file: a copy with the same size that is not older is the same file. There can be thousands of files, so only the others are read.
        for (relative, own) in Self::details(&self.local_dir()).iter().filter(|(relative, _)| Self::published(relative)) {
            let (from, to) = (self.local_dir().join(relative), self.root_dir().join(relative));
            if card.get(relative).is_some_and(|copy| copy.size == own.size && copy.time >= own.time) && to.exists() || same_bytes(&from, &to) {
                continue;
            }
            if let Some(folder) = to.parent() {
                std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
            }
            std::fs::read(&from).and_then(|bytes| write_whole(&to, bytes)).map_err(|e| format!("{} to {}: {e}", from.display(), to.display()))?;
        }
        for folder in crate::file_lists::DATA_FOLDERS {
            crate::file_lists::write_index(self, folder)?;
        }
        Ok(())
    }

    /// The files of a folder and of the folders inside it, with their size and their time.
    fn details(folder: &Path) -> std::collections::BTreeMap<String, Details> {
        fn walk(path: &Path, start: &str, found: &mut std::collections::BTreeMap<String, Details>) {
            for entry in std::fs::read_dir(path).into_iter().flatten().flatten() {
                let relative = format!("{start}{}", entry.file_name().to_string_lossy());
                let Ok(data) = entry.metadata() else { continue };
                if data.is_dir() {
                    walk(&entry.path(), &format!("{relative}/"), found);
                } else if data.is_file() {
                    found.insert(relative, Details { size: data.len(), time: data.modified().unwrap_or(std::time::UNIX_EPOCH) });
                }
            }
        }
        let mut found = std::collections::BTreeMap::new();
        walk(folder, "", &mut found);
        found
    }

    /// The models that the older versions wrote in `sango/pokemodel` (next to the folder of the studio) come into the folder of the studio.
    fn move_the_old_models(&self) -> Result<(), String> {
        let Some(old) = self.base_root.parent().map(|sdmc| sdmc.join("sango").join("pokemodel")) else { return Ok(()) };
        let new = self.models_folder();
        if old.is_dir() && !new.exists() {
            if let Some(folder) = new.parent() {
                std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
            }
            std::fs::rename(&old, &new).map_err(|e| format!("{} to {}: {e}", old.display(), new.display()))?;
        }
        Ok(())
    }

    /// The music files and the sound archive that the older versions wrote in `sango/bgm` and `sango/sound` (next to the folder of the
    /// studio) come into the folder `music` of the studio.
    fn move_the_old_music(&self) -> Result<(), String> {
        let Some(gen6) = self.base_root.parent().map(|sdmc| sdmc.join("sango")) else { return Ok(()) };
        let new = self.bgm_folder();
        let (bgm, archive) = (gen6.join("bgm"), gen6.join("sound").join("gen6_sound.bcsar"));
        if bgm.is_dir() && !new.exists() {
            std::fs::rename(&bgm, &new).map_err(|e| format!("{} to {}: {e}", bgm.display(), new.display()))?;
        }
        if archive.is_file() && !self.sound_archive().exists() {
            std::fs::create_dir_all(&new).map_err(|e| format!("{}: {e}", new.display()))?;
            std::fs::rename(&archive, self.sound_archive()).map_err(|e| format!("{}: {e}", archive.display()))?;
        }
        Ok(())
    }

    /// The files of the maps that the older versions of the editor wrote in `gen6` (next to the folder of the studio) come into the folder
    /// `overworld` of the studio.
    fn move_the_old_maps(&self) -> Result<(), String> {
        let Some(gen6) = self.base_root.parent().map(|sdmc| sdmc.join("sango")) else { return Ok(()) };
        for (old, new) in OLD_MAP_PLACES {
            let (from, to) = (gen6.join(old), self.overworld_folder().join(new));
            if from.is_dir() && !to.exists() {
                if let Some(folder) = to.parent() {
                    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
                }
                std::fs::rename(&from, &to).map_err(|e| format!("{} to {}: {e}", from.display(), to.display()))?;
            }
        }
        Ok(())
    }

    /// The files of the older versions of the studio get their new places (the data of the species in `species`, the experience tables in
    /// `leveling_rate`, the texts in `game_text`...), and the lists of the folders are written. The copies by archive are dropped.
    fn move_to_the_new_places(&self) -> Result<(), String> {
        let mut found = Vec::new();
        Self::collect(&self.local_dir(), "", &mut found);
        let mut moved = false;
        for relative in found.iter().map(|f| f.trim_start_matches('/').to_string()) {
            let old = self.local_dir().join(&relative);
            if relative.starts_with("archive/") && !relative.starts_with("archive/100/") {
                // A copy that the studio makes again from its files.
                let _ = std::fs::remove_file(&old);
                continue;
            }
            let Some(new) = OLD_PLACES.iter().find_map(|(from, to)| {
                if from.ends_with('/') {
                    relative.strip_prefix(from).map(|rest| format!("{to}{rest}"))
                } else {
                    (relative == *from).then(|| to.to_string())
                }
            }) else {
                continue;
            };
            let target = self.local_dir().join(&new);
            if !relative.ends_with("/index.bin") && !target.exists() {
                if let Some(folder) = target.parent() {
                    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
                }
                std::fs::rename(&old, &target).map_err(|e| format!("{} to {}: {e}", old.display(), target.display()))?;
            } else {
                let _ = std::fs::remove_file(&old);
            }
            moved = true;
        }
        Self::remove_empty_folders(&self.local_dir());
        if moved {
            for (folder, _) in crate::file_lists::folders() {
                if self.local_dir().join(&folder).is_dir() {
                    crate::file_lists::write_index(self, &folder)?;
                }
            }
        }
        Ok(())
    }

    /// Removes the folders that have nothing in them (the folder itself stays).
    fn remove_empty_folders(folder: &Path) {
        let Ok(entries) = std::fs::read_dir(folder) else { return };
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                Self::remove_empty_folders(&entry.path());
                let _ = std::fs::remove_dir(entry.path());
            }
        }
    }

    /// The full path of a file, from its path in the folder (like `land/42.bin`).
    ///
    /// A path that is absolute or that goes up with `..` is refused.
    pub fn path(&self, relative: &str) -> Result<PathBuf, String> {
        let relative = Path::new(relative);
        let clean = relative.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
        if relative.as_os_str().is_empty() || !clean {
            return Err(format!("{} is not a path inside the folder.", relative.display()));
        }
        Ok(self.local_dir().join(relative))
    }

    /// Writes a file. The folders on the way are made.
    pub fn write(&self, relative: &str, bytes: &[u8]) -> Result<PathBuf, String> {
        let path = self.path(relative)?;
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        }
        let is_copied = self.is_split() && Self::published(relative);
        // A file that has these bytes already is not written: a big import then writes only what changes.
        if !Self::is_file_list(relative) && relative != RELOAD_FILE && has_bytes(&path, bytes) && (!is_copied || has_bytes(&self.root_dir().join(relative), bytes)) {
            crate::file_lists::update_missing(self, relative)?;
            return Ok(path);
        }
        write_whole(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        // The plugin reads some files from the SD card.
        if is_copied {
            let copy = self.root_dir().join(relative);
            if let Some(folder) = copy.parent() {
                std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
            }
            write_whole(&copy, bytes).map_err(|e| format!("{}: {e}", copy.display()))?;
        }
        count_change();
        // The files that replace a file of an archive of the game are copied where the plugin reads them.
        crate::file_lists::update(self, relative)?;
        self.tell(relative)?;
        Ok(path)
    }

    /// A list of the files of a folder, which the plugin reads: when it changes, the plugin must read it again.
    fn is_file_list(relative: &str) -> bool {
        relative.ends_with("/index.bin")
    }

    /// Tells the plugin that a file that it reads changed. A file of a folder with a list needs nothing: the list tells it. The lists of the
    /// data are for the start of the game only.
    fn tell(&self, relative: &str) -> Result<(), String> {
        let is_data_list = relative.strip_suffix("/index.bin").is_some_and(|folder| crate::file_lists::DATA_FOLDERS.contains(&folder));
        if is_data_list || relative == RELOAD_FILE || !Self::published(relative) || crate::file_lists::folder_of(relative).is_some() {
            return Ok(());
        }
        self.bump_reload(relative)
    }

    /// Runs a work that writes or removes many files. The lists of the folders and the notice for the plugin are written once, at the end:
    /// without this, each file writes them again. What was written before an error is told too.
    pub fn batch<T>(&self, work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        let is_inside = BATCH.with(|batch| batch.borrow().is_some());
        if is_inside {
            return work();
        }
        BATCH.with(|batch| *batch.borrow_mut() = Some(Batch::default()));
        let result = work();
        let folders = BATCH.with(|batch| batch.borrow_mut().as_mut().map(|batch| std::mem::take(&mut batch.folders))).unwrap_or_default();
        let lists = folders.iter().try_for_each(|folder| crate::file_lists::write_index(self, folder));
        let changes = BATCH.with(|batch| batch.borrow_mut().take()).map(|batch| batch.changes).unwrap_or_default();
        let told = self.tell_all(changes);
        let value = result?;
        lists.and(told).map(|()| value)
    }

    /// Keeps a folder for the end of the [`SdCard::batch`] that runs. False when none runs.
    pub(crate) fn keep_folder(folder: &str) -> bool {
        BATCH.with(|batch| batch.borrow_mut().as_mut().map(|batch| batch.folders.insert(folder.to_string()))).is_some()
    }

    /// Writes the notice for the plugin, for these changed paths.
    fn tell_all(&self, mut changes: Vec<(String, bool)>) -> Result<(), String> {
        let mut seen = std::collections::HashSet::new();
        changes.retain(|change| seen.insert(change.clone()));
        if changes.len() > RECENT_MAX {
            // The notice has room for a few changes: the files of a folder with a list count as one. The plugin loads each font by its path.
            let mut seen = std::collections::HashSet::new();
            changes.retain_mut(|(path, _)| {
                if let Some(folder) = crate::file_lists::folder_of(path).filter(|folder| folder != "font") {
                    *path = format!("{folder}/index.bin");
                }
                seen.insert(path.clone())
            });
        }
        if changes.is_empty() {
            return Ok(());
        }
        let (mut counter, mut paths) = self.reload_state();
        // The older versions put the files of the folders with a list here too: they took the places of the others.
        paths.retain(|path| Self::needs_path(path));
        let mut recent = self.recent_changes();
        for (what, is_listed) in &changes {
            counter = counter.wrapping_add(1);
            if *is_listed && Self::needs_path(what) && !paths.contains(what) {
                if paths.len() >= RELOAD_MAX_PATHS {
                    paths.remove(0);
                }
                paths.push(what.clone());
            }
            // A path that comes again right away keeps one line.
            if recent.last().is_some_and(|(_, last)| last == what) {
                recent.pop();
            }
            recent.push((counter, what.clone()));
        }
        let old = recent.len().saturating_sub(RECENT_MAX);
        self.write_reload(counter, &paths, &recent.split_off(old))
    }

    /// True for a path that the list of `reload.bin` must have: the plugin finds the files of a folder with a list by itself.
    fn needs_path(relative: &str) -> bool {
        !Self::is_file_list(relative) && crate::file_lists::folder_of(relative).is_none()
    }

    /// Keeps a change for the end of the [`SdCard::batch`] that runs, or tells it now.
    fn tell_or_keep(&self, what: &str, is_listed: bool) -> Result<(), String> {
        let change = (what.to_string(), is_listed);
        let is_kept = BATCH.with(|batch| batch.borrow_mut().as_mut().map(|batch| batch.changes.push(change.clone()))).is_some();
        if is_kept {
            return Ok(());
        }
        self.tell_all(vec![change])
    }

    /// Tells the plugin that a list of files changed, so that it reads the lists again while the game runs. Call it after the files and
    /// their list are written. [`SdCard::write`] and [`SdCard::remove`] call it for the lists that they write. `what` is the changed
    /// path: the plugin shows its first folder.
    pub fn bump_reload(&self, what: &str) -> Result<(), String> {
        self.tell_or_keep(what, false)
    }

    /// The last changes that `reload.bin` tells: the counter of each change and the changed path.
    pub fn recent_changes(&self) -> Vec<(u32, String)> {
        let Some(bytes) = self.read(RELOAD_FILE) else { return Vec::new() };
        let word = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        if bytes.get(..4) != Some(RELOAD_SIGNATURE.as_slice()) {
            return Vec::new();
        }
        let Some(paths) = word(8) else { return Vec::new() };
        let start = 12 + paths as usize * RELOAD_PATH_SIZE;
        if bytes.get(start..start + 4) != Some(RECENT_SIGNATURE.as_slice()) {
            return Vec::new();
        }
        let count = word(start + 4).unwrap_or(0).min(RECENT_MAX as u32) as usize;
        (0..count)
            .filter_map(|i| {
                let from = start + 8 + i * RELOAD_PATH_SIZE;
                let name = bytes.get(from + 4..from + RELOAD_PATH_SIZE)?;
                let end = name.iter().position(|&b| b == 0).unwrap_or(name.len());
                Some((word(from)?, String::from_utf8_lossy(&name[..end]).to_string()))
            })
            .collect()
    }

    fn write_reload(&self, counter: u32, paths: &[String], recent: &[(u32, String)]) -> Result<(), String> {
        let mut bytes = Vec::with_capacity(12 + paths.len() * RELOAD_PATH_SIZE);
        bytes.extend_from_slice(RELOAD_SIGNATURE);
        bytes.extend_from_slice(&counter.to_le_bytes());
        bytes.extend_from_slice(&(paths.len() as u32).to_le_bytes());
        for path in paths {
            let mut field = [0u8; RELOAD_PATH_SIZE];
            field[..path.len()].copy_from_slice(path.as_bytes());
            bytes.extend_from_slice(&field);
        }
        bytes.extend_from_slice(RECENT_SIGNATURE);
        bytes.extend_from_slice(&(recent.len() as u32).to_le_bytes());
        for (at, path) in recent {
            let mut field = [0u8; RELOAD_PATH_SIZE];
            field[..4].copy_from_slice(&at.to_le_bytes());
            // A zero stays at the end.
            let length = path.len().min(RELOAD_PATH_SIZE - 5);
            field[4..4 + length].copy_from_slice(&path.as_bytes()[..length]);
            bytes.extend_from_slice(&field);
        }
        self.write(RELOAD_FILE, &bytes).map(|_| ())
    }

    /// Tells the plugin that a file changed, so that it loads the file again while the game runs.
    ///
    /// The plugin looks at the file `reload.bin` of the folder a few times each second. The file has:
    ///
    /// | Size | Meaning |
    /// | --- | --- |
    /// | 4 | The signature `SREL`. |
    /// | 4 | The counter. It grows by one each time that a file changes. |
    /// | 4 | The number of paths. |
    /// | 64 each | A path in the folder, like `pokemon/data/2_0.bin`, filled with zeros. |
    /// | 4 | The signature `SLST`. |
    /// | 4 | The number of last changes. |
    /// | 64 each | A change: the counter at this change (4 bytes), then the changed path. |
    ///
    /// The plugin loads all the listed files again when the counter changes. Write the data file
    /// first, then call this function: the counter is the last thing that changes.
    pub fn mark_changed(&self, relative: &str) -> Result<(), String> {
        if relative.len() >= RELOAD_PATH_SIZE {
            return Err(format!("The path {relative} is too long."));
        }
        self.tell_or_keep(relative, true)
    }

    /// Reads `reload.bin`: the counter and the paths. A missing or bad file is an empty state.
    pub fn reload_state(&self) -> (u32, Vec<String>) {
        let Some(bytes) = self.read(RELOAD_FILE) else { return (0, Vec::new()) };
        let word = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        if bytes.get(..4) != Some(RELOAD_SIGNATURE.as_slice()) {
            return (0, Vec::new());
        }
        let (Some(counter), Some(count)) = (word(4), word(8)) else { return (0, Vec::new()) };
        let mut paths = Vec::new();
        for i in 0..count as usize {
            let from = 12 + i * RELOAD_PATH_SIZE;
            let Some(field) = bytes.get(from..from + RELOAD_PATH_SIZE) else { break };
            let end = field.iter().position(|&b| b == 0).unwrap_or(RELOAD_PATH_SIZE);
            paths.push(String::from_utf8_lossy(&field[..end]).to_string());
        }
        (counter, paths)
    }

    /// Removes a file. A file that is not there is not an error. Gives true when a file was removed.
    pub fn remove(&self, relative: &str) -> Result<bool, String> {
        let path = self.path(relative)?;
        if self.is_split() && Self::published(relative) {
            let _ = std::fs::remove_file(self.root_dir().join(relative));
        }
        match std::fs::remove_file(&path) {
            Ok(()) => {
                count_change();
                crate::file_lists::update(self, relative)?;
                self.tell(relative)?;
                Ok(true)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(format!("{}: {error}", path.display())),
        }
    }

    /// The files of a folder and of the folders inside it, as paths in the folder of the card (with `/`), in
    /// alphabetical order. A folder that is not there has no file.
    pub fn files_in(&self, relative: &str) -> Vec<String> {
        let mut found = Vec::new();
        if let Ok(path) = self.path(relative) {
            Self::collect(&path, relative, &mut found);
        }
        found.sort();
        found
    }

    fn collect(path: &Path, relative: &str, found: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(path) else { return };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let inner = format!("{relative}/{name}");
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => Self::collect(&entry.path(), &inner, found),
                Ok(kind) if kind.is_file() => found.push(inner),
                _ => {}
            }
        }
    }

    /// Reads a file. The result is `None` when the file is not there.
    pub fn read(&self, relative: &str) -> Option<Vec<u8>> {
        std::fs::read(self.path(relative).ok()?).ok()
    }
}

#[cfg(test)]
mod test {
    /// With `GEN6_PLUGIN` set to the folder of the plugin: every file that the plugin reads in the folder of the studio is published, or
    /// stays on the card on purpose. A file that the studio writes but that is not published never reaches the SD card.
    #[test]
    fn a_file_is_replaced_in_one_step() {
        let place = folder("whole");
        fs::create_dir_all(&place).unwrap();
        let file = place.join("2_0.bin");
        write_whole(&file, b"first").unwrap();
        write_whole(&file, b"second").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"second");
        assert_eq!(fs::read_dir(&place).unwrap().count(), 1, "no other file stays");
    }

    #[test]
    fn every_path_that_the_plugin_reads_is_published() {
        fn sources(folder: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    sources(&path, found);
                } else if matches!(path.extension().and_then(|e| e.to_str()), Some("cc" | "h" | "inc")) {
                    found.push(path);
                }
            }
        }
        let Ok(plugin) = std::env::var("GEN6_PLUGIN") else { return };
        let mut files = Vec::new();
        sources(&std::path::Path::new(&plugin).join("lib"), &mut files);
        assert!(!files.is_empty(), "no source in {plugin}");
        // Paths that the plugin writes or that a page of the studio keeps on the card only.
        let allowed = ["plugin", "saves", "save/", "overworld", "music/", "species/model", "species/icon.", "species/picture."];
        let mut missing = std::collections::BTreeSet::new();
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap_or_default();
            for part in text.split("gen6-studio/").skip(1) {
                let path: String = part.chars().take_while(|c| c.is_ascii_alphanumeric() || "_./%".contains(*c)).collect();
                let path = path.replace("%d", "1").replace("%lu", "1").replace("%u", "1");
                if path.is_empty() || allowed.iter().any(|prefix| path.starts_with(prefix)) {
                    continue;
                }
                if !super::SdCard::published(&path) {
                    missing.insert(path);
                }
            }
        }
        assert!(missing.is_empty(), "the plugin reads these paths, which the studio does not publish: {missing:?}");
    }

    use super::*;

    /// The folder that [`SdCard::root`] gives opens the same files: no folder of the game inside the folder of the game.
    #[test]
    fn the_folder_of_a_game_opens_the_same_card() {
        let folder = std::env::temp_dir().join(format!("gen6_game_folder_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let card = SdCard::open_with(folder.to_str().unwrap(), None).unwrap();
        // The folder of the game is not there yet, then it is.
        for _ in 0..2 {
            let again = SdCard::open_with(card.root().to_str().unwrap(), None).unwrap();
            assert_eq!(again.root(), card.root());
            std::fs::create_dir_all(card.root()).unwrap();
        }
        let _ = std::fs::remove_dir_all(&folder);
    }
    use std::fs;

    fn folder(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("gen6_sd_test_{name}"));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    /// Each change of a list of files makes the counter grow, so a game that runs reads the list again. The paths stay.
    #[test]
    fn a_change_of_a_list_of_files_is_told_to_the_plugin() {
        let folder = std::env::temp_dir().join(format!("gen6_lists_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open_with(&folder.to_string_lossy(), Some(folder.join("work"))).unwrap();
        sd.mark_changed("species/data/25_0.bin").unwrap();
        let first = sd.reload_state().0;
        // A new file, then the same file with another size: both change the list.
        sd.write("game_text/en/98.bin", &[1, 2, 3, 4]).unwrap();
        let (second, paths) = sd.reload_state();
        assert!(second > first);
        assert_eq!(paths, ["species/data/25_0.bin"], "no path is added");
        sd.write("game_text/en/98.bin", &[1; 40]).unwrap();
        let third = sd.reload_state().0;
        assert!(third > second);
        sd.remove("game_text/en/98.bin").unwrap();
        let fourth = sd.reload_state().0;
        assert!(fourth > third);
        // The data of a species has a list for the start of the game only: the file tells its own path, once.
        sd.write("species/data/25_0.bin", &[0; 80]).unwrap();
        let fifth = sd.reload_state().0;
        assert_eq!(fifth, fourth + 1);
        // A file that the plugin does not read changes nothing.
        sd.write("species/registry.json", b"{}").unwrap();
        assert_eq!(sd.reload_state().0, fifth);
        // After "Start from zero" the counter still grows.
        sd.erase_everything().unwrap();
        assert!(sd.reload_state().0 > fifth);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn files_are_listed_and_removed() {
        let path = folder("list");
        let sd = SdCard::open(&path.to_string_lossy()).unwrap();
        sd.write("a/1.bin", b"1").unwrap();
        sd.write("a/b/2.bin", b"2").unwrap();
        assert_eq!(sd.files_in("a"), ["a/1.bin", "a/b/2.bin"]);
        assert!(sd.files_in("nothing").is_empty());
        assert_eq!(sd.remove("a/1.bin"), Ok(true));
        assert_eq!(sd.remove("a/1.bin"), Ok(false));
        assert_eq!(sd.files_in("a"), ["a/b/2.bin"]);
    }

    #[test]
    fn a_folder_opens() {
        let path = folder("plain");
        Game::set_current(Game::AlphaSapphire);
        let sd = SdCard::open(&path.to_string_lossy()).unwrap();
        assert_eq!(sd.root(), path.join(Game::AlphaSapphire.title_id()));
        assert!(!path.join(".gen6_write_test").exists());
    }

    #[test]
    fn the_folder_sdmc_gets_the_folder_of_the_studio() {
        let path = folder("card").join("sdmc");
        fs::create_dir_all(&path).unwrap();
        Game::set_current(Game::AlphaSapphire);
        let sd = SdCard::open(&path.to_string_lossy()).unwrap();
        assert_eq!(sd.root(), path.join(SD_FOLDER_NAME).join(Game::AlphaSapphire.title_id()));
        assert!(sd.root().parent().unwrap().is_dir(), "the folder of the studio is made, the folder of the game comes with the first file");
    }

    #[test]
    fn a_bad_folder_is_refused_with_a_reason() {
        assert!(SdCard::open("").is_err());
        assert!(SdCard::open("C:/this/folder/does/not/exist").unwrap_err().contains("does not exist"));
        let path = folder("file");
        let file = path.join("a.txt");
        fs::write(&file, b"x").unwrap();
        assert!(SdCard::open(&file.to_string_lossy()).unwrap_err().contains("file"));
    }

    #[test]
    fn files_are_written_and_read_inside_the_folder() {
        let sd = SdCard::open(&folder("rw").to_string_lossy()).unwrap();
        let path = sd.write("land/42.bin", b"abc").unwrap();
        assert!(path.ends_with("42.bin"));
        assert_eq!(sd.read("land/42.bin"), Some(b"abc".to_vec()));
        assert_eq!(sd.read("land/43.bin"), None);
    }

    #[test]
    fn a_change_is_announced_with_a_counter_and_the_paths() {
        let sd = SdCard::open(&folder("reload").to_string_lossy()).unwrap();
        assert_eq!(sd.reload_state(), (0, Vec::new()));
        sd.mark_changed("pokemon/data/2_0.bin").unwrap();
        sd.mark_changed("pokemon/data/3_1.bin").unwrap();
        sd.mark_changed("pokemon/data/2_0.bin").unwrap();
        let (counter, paths) = sd.reload_state();
        assert_eq!(counter, 3);
        assert_eq!(paths, vec!["pokemon/data/2_0.bin", "pokemon/data/3_1.bin"]);
        let recent = sd.recent_changes();
        assert!(recent.last().is_some_and(|(at, path)| *at == counter && paths.contains(path)));
        assert_eq!(sd.read("reload.bin").unwrap().len(), 12 + 2 * 64 + 8 + recent.len() * 64);
        assert!(sd.mark_changed(&"x".repeat(70)).is_err());
    }

    #[test]
    fn a_path_outside_the_folder_is_refused() {
        let sd = SdCard::open(&folder("escape").to_string_lossy()).unwrap();
        assert!(sd.write("../outside.bin", b"x").is_err());
        assert!(sd.write("a/../../outside.bin", b"x").is_err());
        assert!(sd.path("C:/absolute.bin").is_err());
        assert!(sd.path("").is_err());
    }

    #[test]
    fn with_a_workspace_the_sd_card_only_gets_the_files_that_the_plugin_reads() {
        let (card, work) = (folder("split_card"), folder("split_work"));
        Game::set_current(Game::AlphaSapphire);
        let id = Game::AlphaSapphire.title_id();
        let sd = SdCard::open_with(&card.to_string_lossy(), Some(work.clone())).unwrap();
        assert!(sd.is_split());
        sd.write("species/registry.json", b"{}").unwrap();
        sd.write("species/table.bin", b"table").unwrap();
        sd.write("pokemon/learnset/1_0.bin", b"moves").unwrap();
        sd.write("species/cry/5.bin", b"copy").unwrap();
        // Everything is on the computer.
        assert!(work.join(id).join("species/registry.json").is_file() && work.join(id).join("pokemon/learnset/1_0.bin").is_file());
        // The SD card has what the plugin reads.
        assert_eq!(fs::read(card.join(id).join("species/table.bin")).unwrap(), b"table");
        assert_eq!(fs::read(card.join(id).join("species/cry/5.bin")).unwrap(), b"copy");
        assert!(card.join(id).join("species/cry/index.bin").is_file(), "the list goes with the files");
        assert!(!card.join(id).join("species/registry.json").exists() && !card.join(id).join("pokemon/learnset").exists());
        // A removal goes to both.
        assert_eq!(sd.remove("species/cry/5.bin"), Ok(true));
        assert!(!work.join(id).join("species/cry/5.bin").exists() && !card.join(id).join("species/cry/5.bin").exists());
        // The reads and the lists use the computer.
        assert_eq!(sd.read("species/registry.json").unwrap(), b"{}");
        assert_eq!(sd.files_in("pokemon"), ["pokemon/learnset/1_0.bin"]);
    }

    #[test]
    fn the_files_that_the_sd_card_had_before_come_to_the_computer() {
        let (card, work) = (folder("move_card"), folder("move_work"));
        fs::create_dir_all(card.join("species/packs")).unwrap();
        fs::create_dir_all(card.join("code/src")).unwrap();
        fs::write(card.join("species/packs/a.gen6pack"), b"pack").unwrap();
        fs::write(card.join("code/src/x.cc"), b"code").unwrap();
        fs::write(card.join("species/table.bin"), b"table").unwrap();
        Game::set_current(Game::AlphaSapphire);
        let id = Game::AlphaSapphire.title_id();
        let _sd = SdCard::open_with(&card.to_string_lossy(), Some(work.clone())).unwrap();
        // The files of the studio moved, the table of the plugin stayed (and is on the computer too).
        assert_eq!(fs::read(work.join(id).join("species/packs/a.gen6pack")).unwrap(), b"pack");
        assert_eq!(fs::read(work.join(id).join("code/src/x.cc")).unwrap(), b"code");
        assert_eq!(fs::read(work.join(id).join("species/table.bin")).unwrap(), b"table");
        assert!(!card.join(id).join("species/packs").exists() && !card.join(id).join("code").exists());
        assert_eq!(fs::read(card.join(id).join("species/table.bin")).unwrap(), b"table");
        // A file that the plugin reads and that only the computer has goes to the SD card at the next opening.
        fs::write(work.join(id).join("pokemon/data_new.bin"), b"x").ok();
        fs::create_dir_all(work.join(id).join("ability")).unwrap();
        fs::write(work.join(id).join("ability/192.bin"), b"ability").unwrap();
        let _again = SdCard::open_with(&card.to_string_lossy(), Some(work.clone())).unwrap();
        assert_eq!(fs::read(card.join(id).join("ability/192.bin")).unwrap(), b"ability");
    }

    #[test]
    fn starting_from_zero_removes_the_files_of_the_studio_and_the_models_only() {
        let (card, work) = (folder("zero").join("sdmc"), folder("zero_work"));
        fs::create_dir_all(&card).unwrap();
        Game::set_current(Game::AlphaSapphire);
        let sd = SdCard::open_with(&card.to_string_lossy(), Some(work.clone())).unwrap();
        sd.write("species/table.bin", b"table").unwrap();
        sd.write("species/registry.json", b"{}").unwrap();
        fs::create_dir_all(sd.overworld_folder().join("land")).unwrap();
        fs::write(sd.overworld_folder().join("land/0.bin"), b"land").unwrap();
        fs::create_dir_all(card.join("gen6-studio").join(Game::AlphaSapphire.title_id()).join("species/model")).unwrap();
        fs::write(card.join("gen6-studio").join(Game::AlphaSapphire.title_id()).join("species/model/0.raw"), b"models").unwrap();
        fs::create_dir_all(card.join("sango/maker")).unwrap();
        fs::write(card.join("sango/maker/names.bin"), b"names").unwrap();
        fs::create_dir_all(card.join("gen6-studio/plugin")).unwrap();
        fs::write(card.join("gen6-studio/plugin/menu.ini"), b"menu").unwrap();
        // A new opening of the card leaves the files of the plugin where they are.
        let sd = SdCard::open_with(&card.to_string_lossy(), Some(work.clone())).unwrap();
        assert!(card.join("gen6-studio/plugin/menu.ini").exists() && !work.join("plugin").exists());
        let before = erase_count();
        let counted = sd.count_everything();
        // The notice for the plugin (reload.bin) is one of the files, on the computer and on the card.
        assert_eq!((counted.computer.0, counted.card.0), (3, 4));
        assert_eq!(sd.erase_everything().unwrap(), counted);
        assert!(sd.files_in("species").is_empty() && !card.join("gen6-studio").join(Game::AlphaSapphire.title_id()).join("species/model").exists());
        assert!(!sd.overworld_folder().join("land/0.bin").exists(), "the maps go too");
        assert!(card.join("sango/maker/names.bin").exists(), "the other files of the card stay");
        assert!(card.join("gen6-studio/plugin/menu.ini").exists(), "the files of the plugin stay");
        assert!(sd.root().is_dir() && work.is_dir(), "the folders stay");
        assert!(erase_count() > before, "the counter moved (another test may erase at the same time)");
    }

    #[test]
    fn the_save_slots_of_the_plugin_stay_on_the_card() {
        let card = folder("slots").join("sdmc");
        fs::create_dir_all(&card).unwrap();
        let work = folder("slots_work");
        let sd = SdCard::open_with(&card.to_string_lossy(), Some(work.clone())).unwrap();
        fs::create_dir_all(sd.root().join("saves/0")).unwrap();
        fs::write(sd.root().join("saves/0/main"), b"slot").unwrap();
        let again = SdCard::open_with(&card.to_string_lossy(), Some(work.clone())).unwrap();
        assert_eq!(fs::read(again.root().join("saves/0/main")).unwrap(), b"slot");
        assert!(again.read("saves/0/main").is_none(), "not copied to the computer");
    }

    #[test]
    fn the_models_stay_on_the_sd_card_and_an_older_folder_of_models_comes_in() {
        let card = folder("models").join("sdmc");
        fs::create_dir_all(card.join("sango/pokemodel")).unwrap();
        fs::write(card.join("sango/pokemodel/0.raw"), b"models").unwrap();
        let work = folder("models_work");
        let sd = SdCard::open_with(&card.to_string_lossy(), Some(work.clone())).unwrap();
        assert_eq!(fs::read(sd.models_folder().join("0.raw")).unwrap(), b"models", "the older folder moved in");
        assert!(!card.join("sango/pokemodel").exists());
        assert!(!work.join("species").exists(), "the models are not copied to the computer");
        // The next opening does not copy them either.
        let _again = SdCard::open_with(&card.to_string_lossy(), Some(work.clone())).unwrap();
        assert!(!work.join("species/model").exists() && sd.models_folder().join("0.raw").is_file());
    }

    #[test]
    fn the_maps_of_the_older_editor_come_into_the_overworld_folder_and_stay_on_the_card_only() {
        let card = folder("maps").join("sdmc");
        fs::create_dir_all(card.join("sango/land")).unwrap();
        fs::write(card.join("sango/land/0.bin"), b"land").unwrap();
        fs::create_dir_all(card.join("sango/overworld_model")).unwrap();
        fs::write(card.join("sango/overworld_model/index.bin"), b"models").unwrap();
        let work = folder("maps_work");
        let sd = SdCard::open_with(&card.to_string_lossy(), Some(work.clone())).unwrap();
        assert_eq!(fs::read(sd.overworld_folder().join("land/0.bin")).unwrap(), b"land");
        assert_eq!(fs::read(sd.overworld_folder().join("model/index.bin")).unwrap(), b"models");
        assert!(!card.join("sango/land").exists() && !work.join("overworld").exists(), "the maps are not copied to the computer");
        // Starting from zero removes them.
        sd.erase_everything().unwrap();
        assert!(!sd.overworld_folder().join("land/0.bin").exists());
    }
}
