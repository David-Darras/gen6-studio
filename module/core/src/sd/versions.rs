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

//! The versions: numbered copies of the files of the studio of one game, to go back to a state that worked.
//!
//! They are next to the folder of the files of the studio (`workspace-versions/<game>`), out of the folder that the game reads. The
//! content of each file is stored once (`objects/<hash>-<size>`), and each version is a list of its files (`<number>.txt`): a new
//! version only copies the files that no version has yet.
//!
//! A version holds every change for the game: the files of the studio on the computer (species, moves, texts...), the files that
//! are only on the SD card (the maps, the 3D models of the packs, the music), the files that the studio and the editors of the plugin
//! write in `plugin/` (not its logs, nor the settings of its menu), and the files of the romfs that the Archive page imports. The
//! saves of the player are in it only when the user asks for them (see [`Saves`]).

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use super::{write_whole, SdCard, ERASED, RECENT_MAX, RELOAD_FILE, RELOAD_PATH_SIZE};

/// The first line of the file of a version.
const HEADER: &str = "gen6-version 1";

/// The folders that are only on the SD card and that a version holds.
const CARD_FOLDERS: [&str; 3] = ["overworld", "species/model", "music"];

/// The folders of the game folder of the SD card that hold saves: the PC banks, and the save slots of the plugin.
const SAVE_FOLDERS: [&str; 2] = ["save", "saves"];

/// The path, in a version, of the save file of the game.
const MAIN_SAVE: &str = "main";

/// The saves that a version takes or puts back, when the user asks for them: the PC banks and the save slots of the game, and the
/// save file of the game when its place is known.
#[derive(Clone, Debug, Default)]
pub struct Saves {
    pub main: Option<PathBuf>,
}

/// One version, as the list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub number: u32,
    /// The date and the time of its creation, like `2026-12-29 14:05`.
    pub date: String,
    /// The note of the user, maybe empty.
    pub note: String,
    /// The number of files and their size.
    pub files: usize,
    pub bytes: u64,
    /// The size of the files that no version had before: what this version added on the disk.
    pub added: u64,
    /// True when the version has saves.
    pub saves: bool,
}

/// What [`SdCard::restore_version`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Restored {
    /// The version made just before, with the state that the restore replaced.
    pub backup: u32,
    /// The files that were written back, and the files that were removed.
    pub written: usize,
    pub removed: usize,
}

/// The folder that the path of a file of a version starts from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Side {
    /// The files of the studio on the computer.
    Work,
    /// The files that are only in the game folder of the SD card.
    Card,
    /// The folder `plugin` of the SD card, which all the games share.
    Plugin,
    /// The romfs files that replace the ones of the game (see [`crate::mods`]).
    Mods,
    /// The saves in the game folder of the SD card.
    Save,
    /// The save file of the game.
    Main,
}

const SIDES: [(Side, &str); 6] = [(Side::Work, "work"), (Side::Card, "card"), (Side::Plugin, "plugin"), (Side::Mods, "mods"), (Side::Save, "save"), (Side::Main, "main")];

impl Side {
    fn is_save(self) -> bool {
        matches!(self, Side::Save | Side::Main)
    }
}

/// A file of a version: where it starts from, and its path.
type Place = (Side, String);

/// A log of the plugin, or the settings of its menu: not a change of the game.
fn is_plugin_noise(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name == "menu.ini" || name == "crash_report.txt" || name == "log.txt" || name.ends_with(".log") || name.ends_with("_log.txt") || name.ends_with("_trace.txt")
}

/// The name of the content of a file: its hash, then its size.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Content {
    hash: u128,
    size: u64,
}

impl Content {
    fn name(&self) -> String {
        format!("{:032x}-{}", self.hash, self.size)
    }
}

struct Manifest {
    version: Version,
    files: BTreeMap<Place, Content>,
}

/// Reads a file piece by piece (some are hundreds of megabytes), gives each piece to `each`, and gives the name of the content
/// (FNV-1a on 128 bits).
fn read_pieces(path: &Path, mut each: impl FnMut(&[u8]) -> std::io::Result<()>) -> Result<Content, String> {
    let fail = |e: std::io::Error| format!("{}: {e}", path.display());
    let mut file = std::fs::File::open(path).map_err(fail)?;
    let mut piece = vec![0u8; 64 * 1024];
    let (mut hash, mut size) = (0x6c62272e07bb014262b821756295c58d_u128, 0u64);
    loop {
        let length = file.read(&mut piece).map_err(fail)?;
        if length == 0 {
            return Ok(Content { hash, size });
        }
        for &byte in &piece[..length] {
            hash = (hash ^ byte as u128).wrapping_mul(0x0000000001000000000000000000013b);
        }
        size += length as u64;
        each(&piece[..length]).map_err(fail)?;
    }
}

fn content_of(path: &Path) -> Result<Content, String> {
    read_pieces(path, |_| Ok(()))
}

/// Copies a file in one step (see [`write_whole`]), and gives the name of what was copied.
fn copy_whole(from: &Path, to: &Path) -> Result<Content, String> {
    let fail = |e: std::io::Error| format!("{}: {e}", to.display());
    if let Some(folder) = to.parent() {
        std::fs::create_dir_all(folder).map_err(fail)?;
    }
    let mut part = to.as_os_str().to_os_string();
    part.push(".part");
    let part = PathBuf::from(part);
    let mut out = std::fs::File::create(&part).map_err(fail)?;
    let content = read_pieces(from, |piece| out.write_all(piece))?;
    drop(out);
    std::fs::rename(&part, to).map_err(fail)?;
    Ok(content)
}

/// The date and the time now, in the time of the computer.
#[cfg(windows)]
fn now() -> String {
    #[repr(C)]
    #[derive(Default)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLocalTime(time: *mut SystemTime);
    }
    let mut time = SystemTime::default();
    // SAFETY: the function only fills the structure that it gets, which has the layout of SYSTEMTIME.
    unsafe { GetLocalTime(&mut time) };
    format!("{:04}-{:02}-{:02} {:02}:{:02}", time.year, time.month, time.day, time.hour, time.minute)
}

/// The date and the time now, in universal time: the standard library does not know the time zone.
#[cfg(not(windows))]
fn now() -> String {
    let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (days, rest) = ((seconds / 86400) as i64, seconds % 86400);
    // The date from the number of days since 1970 (the Gregorian calendar repeats every 146097 days).
    let z = days + 719468;
    let era = z / 146097;
    let day_of_era = z - era * 146097;
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36524 - day_of_era / 146096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 { shifted + 3 } else { shifted - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02} UTC", rest / 3600, rest / 60 % 60)
}

fn parse(number: u32, text: &str) -> Option<Manifest> {
    let mut lines = text.lines();
    if lines.next()? != HEADER {
        return None;
    }
    let date = lines.next()?.strip_prefix("date\t")?.to_string();
    let note = lines.next()?.strip_prefix("note\t")?.to_string();
    let added = lines.next()?.strip_prefix("added\t")?.parse().ok()?;
    let count: usize = lines.next()?.strip_prefix("files\t")?.parse().ok()?;
    let mut files = BTreeMap::new();
    for line in lines {
        let mut fields = line.splitn(4, '\t');
        let name = fields.next()?;
        let side = SIDES.iter().find(|side| side.1 == name)?.0;
        let hash = u128::from_str_radix(fields.next()?, 16).ok()?;
        let size = fields.next()?.parse().ok()?;
        files.insert((side, fields.next()?.to_string()), Content { hash, size });
    }
    // A cut file would restore only a part, and remove the rest.
    if files.len() != count {
        return None;
    }
    let bytes = files.values().map(|content| content.size).sum();
    let saves = files.keys().any(|place| place.0.is_save());
    Some(Manifest { version: Version { number, date, note, files: files.len(), bytes, added, saves }, files })
}

fn text_of(manifest: &Manifest) -> String {
    let version = &manifest.version;
    let mut text = format!("{HEADER}\ndate\t{}\nnote\t{}\nadded\t{}\nfiles\t{}\n", version.date, version.note, version.added, manifest.files.len());
    for ((side, path), content) in &manifest.files {
        let side = SIDES.iter().find(|named| named.0 == *side).map_or("", |named| named.1);
        text.push_str(&format!("{side}\t{:032x}\t{}\t{path}\n", content.hash, content.size));
    }
    text
}

impl SdCard {
    /// The folder of the versions of the game of this card.
    pub fn versions_folder(&self) -> PathBuf {
        let mut name = self.base_local.file_name().unwrap_or_default().to_os_string();
        name.push("-versions");
        self.base_local.with_file_name(name).join(self.game.title_id())
    }

    fn manifest_path(&self, number: u32) -> PathBuf {
        self.versions_folder().join(format!("{number}.txt"))
    }

    fn object_path(&self, content: &Content) -> PathBuf {
        self.versions_folder().join("objects").join(content.name())
    }

    fn version_numbers(&self) -> Vec<u32> {
        let entries = std::fs::read_dir(self.versions_folder()).into_iter().flatten().flatten();
        let mut numbers: Vec<u32> = entries.filter_map(|entry| entry.file_name().to_str()?.strip_suffix(".txt")?.parse().ok()).collect();
        numbers.sort_unstable();
        numbers
    }

    fn manifest(&self, number: u32) -> Result<Manifest, String> {
        let path = self.manifest_path(number);
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        parse(number, &text).ok_or_else(|| format!("Version {number} cannot be read: {}", path.display()))
    }

    /// The versions, the newest first. A version whose file cannot be read is left out.
    pub fn versions(&self) -> Vec<Version> {
        self.version_numbers().into_iter().rev().filter_map(|number| self.manifest(number).ok()).map(|manifest| manifest.version).collect()
    }

    /// The folder that the paths of a side start from. The save file has none: its place comes from [`Saves`].
    fn side_folder(&self, side: Side) -> PathBuf {
        match side {
            Side::Work => self.local_dir(),
            Side::Card | Side::Save | Side::Main => self.root_dir(),
            Side::Plugin => self.plugin_folder(),
            Side::Mods => crate::mods::romfs_folder(&self.root_dir(), self.game),
        }
    }

    /// Where a file of a version is now.
    fn place_path(&self, place: &Place, saves: Option<&Saves>) -> Option<PathBuf> {
        match place.0 {
            Side::Main => saves?.main.clone(),
            side => Some(self.side_folder(side).join(&place.1)),
        }
    }

    /// The save file, when it is there and is not the one of another game (the emulator names its folder after the game).
    fn main_save<'a>(&self, saves: &'a Saves) -> Option<&'a Path> {
        let main = saves.main.as_deref()?;
        let path = main.to_string_lossy().to_ascii_lowercase().replace('\\', "/");
        let other = crate::game::Game::ALL.iter().any(|&game| game != self.game && path.contains(&format!("/{}/", &game.title_id()[8..].to_ascii_lowercase())));
        (!other).then_some(main)
    }

    /// The files that a version of the current state holds.
    fn version_places(&self, saves: Option<&Saves>) -> BTreeSet<Place> {
        let is_in = |path: &str, folders: &[&str]| folders.iter().any(|folder| path.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/')));
        let is_part = |path: &str| path.ends_with(".part") || path == ".gen6_write_test";
        let files_of = |folder: PathBuf| Self::details(&folder).into_keys().filter(|path| !is_part(path)).collect::<Vec<_>>();
        let mut places = BTreeSet::new();
        for path in files_of(self.local_dir()) {
            // The studio writes these lists again from the files of their folder.
            let is_list = path.strip_suffix("/index.bin").is_some_and(|folder| crate::file_lists::folder_of(&format!("{folder}/0.bin")).is_some() || crate::file_lists::DATA_FOLDERS.contains(&folder));
            // Without a folder on the computer, the two sides are the same folder: the other sides take these.
            let is_of_the_card = !self.is_split() && (is_in(&path, &CARD_FOLDERS) || path.starts_with("plugin/"));
            if path != RELOAD_FILE && !is_list && !is_of_the_card && !is_in(&path, &SAVE_FOLDERS) {
                places.insert((Side::Work, path));
            }
        }
        for folder in CARD_FOLDERS {
            places.extend(files_of(self.root_dir().join(folder)).into_iter().map(|path| (Side::Card, format!("{folder}/{path}"))));
        }
        places.extend(files_of(self.side_folder(Side::Plugin)).into_iter().filter(|path| !is_plugin_noise(path)).map(|path| (Side::Plugin, path)));
        places.extend(files_of(self.side_folder(Side::Mods)).into_iter().map(|path| (Side::Mods, path)));
        if let Some(saves) = saves {
            for folder in SAVE_FOLDERS {
                places.extend(files_of(self.root_dir().join(folder)).into_iter().map(|path| (Side::Save, format!("{folder}/{path}"))));
            }
            if self.main_save(saves).is_some_and(Path::is_file) {
                places.insert((Side::Main, MAIN_SAVE.to_string()));
            }
        }
        places
    }

    /// The files that the menu of the plugin changed on the SD card come to the computer first, as at the opening of the card.
    pub(super) fn bring_the_changes_of_the_game(&self) -> Result<(), String> {
        if self.is_split() {
            std::fs::create_dir_all(self.local_dir()).map_err(|e| format!("{}: {e}", self.local_dir().display()))?;
            self.move_files_to_the_computer()?;
        }
        Ok(())
    }

    /// Makes a new version of the current state, with a note that can be empty, and with the saves when they are given.
    pub fn create_version(&self, note: &str, saves: Option<&Saves>) -> Result<Version, String> {
        self.bring_the_changes_of_the_game()?;
        let folder = self.versions_folder();
        std::fs::create_dir_all(folder.join("objects")).map_err(|e| format!("{}: {e}", folder.display()))?;
        let mut files = BTreeMap::new();
        let mut added = 0;
        for place in self.version_places(saves) {
            if place.1.contains(['\n', '\r', '\t']) {
                return Err(format!("A file name has a character that a version cannot keep: {:?}", place.1));
            }
            let Some(from) = self.place_path(&place, saves) else { continue };
            let mut content = content_of(&from)?;
            if !std::fs::metadata(self.object_path(&content)).is_ok_and(|data| data.len() == content.size) {
                // The game can write the file at the same time: the object takes the name of what was copied.
                let copy = folder.join("objects").join("new");
                content = copy_whole(&from, &copy)?;
                std::fs::rename(&copy, self.object_path(&content)).map_err(|e| format!("{}: {e}", copy.display()))?;
                added += content.size;
            }
            files.insert(place, content);
        }
        // A number is never given again, also after a deletion.
        let next = std::fs::read_to_string(folder.join("next")).ok().and_then(|text| text.trim().parse().ok()).unwrap_or(1u32);
        let number = next.max(self.version_numbers().last().map_or(1, |last| last + 1));
        let note = note.replace(|c: char| c.is_control(), " ").trim().to_string();
        let bytes = files.values().map(|content| content.size).sum();
        let has_saves = files.keys().any(|place| place.0.is_save());
        let manifest = Manifest { version: Version { number, date: now(), note, files: files.len(), bytes, added, saves: has_saves }, files };
        write_whole(self.manifest_path(number), text_of(&manifest)).map_err(|e| format!("Version {number} was not written: {e}"))?;
        write_whole(folder.join("next"), (number + 1).to_string()).map_err(|e| format!("{}: {e}", folder.display()))?;
        Ok(manifest.version)
    }

    /// Puts the files back as they were in a version: the files that came after it are removed. The current state is first kept in
    /// a new version. The saves change only when they are given and the version has some.
    pub fn restore_version(&self, number: u32, saves: Option<&Saves>) -> Result<Restored, String> {
        let mut target = self.manifest(number)?;
        let saves = saves.filter(|_| target.version.saves);
        if saves.is_none() {
            target.files.retain(|place, _| !place.0.is_save());
        }
        if target.files.contains_key(&(Side::Main, MAIN_SAVE.to_string())) && saves.and_then(|saves| self.main_save(saves)).is_none() {
            return Err("Choose the save file of this game in Home first: the version has one.".into());
        }
        // Nothing changes when the version is damaged.
        for (place, content) in &target.files {
            if content_of(&self.object_path(content)).ok().as_ref() != Some(content) {
                return Err(format!("Version {number} is damaged ({} is missing): nothing was changed.", place.1));
            }
        }
        let backup = self.create_version(&format!("Before the restore of version {number}"), saves)?.number;
        let done = self.put_back(&target, saves).map_err(|e| format!("The restore stopped: {e}. Version {backup} has the state from before."))?;
        Ok(Restored { backup, written: done.0, removed: done.1 })
    }

    fn put_back(&self, target: &Manifest, saves: Option<&Saves>) -> Result<(usize, usize), String> {
        let current = self.version_places(saves);
        let is_same = |place: &Place, content: &Content| self.place_path(place, saves).is_some_and(|path| content_of(&path).ok().as_ref() == Some(content));
        let extra: Vec<&Place> = current.iter().filter(|place| !target.files.contains_key(*place)).collect();
        let (mut written, mut removed) = (0, 0);
        let announce = |path: &str| if Self::published(path) && path.len() < RELOAD_PATH_SIZE { self.mark_changed(path) } else { Ok(()) };
        // The files of the studio: through `write` and `remove`, which keep the SD card and its lists up to date.
        self.batch(|| {
            for (_, path) in extra.iter().filter(|place| place.0 == Side::Work) {
                if self.remove(path)? {
                    announce(path)?;
                    removed += 1;
                }
            }
            Self::remove_empty_folders(&self.local_dir());
            for (place, content) in target.files.iter().filter(|(place, _)| place.0 == Side::Work) {
                if is_same(place, content) {
                    continue;
                }
                let object = self.object_path(content);
                let bytes = std::fs::read(&object).map_err(|e| format!("{}: {e}", object.display()))?;
                self.write(&place.1, &bytes)?;
                announce(&place.1)?;
                written += 1;
            }
            Ok(())
        })?;
        // The other files, after the lists that the batch wrote. The save file is never removed.
        for place in extra.iter().filter(|place| place.0 != Side::Work && place.0 != Side::Main) {
            let Some(path) = self.place_path(place, saves) else { continue };
            match std::fs::remove_file(&path) {
                Ok(()) => removed += 1,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("{}: {e}", path.display())),
            }
            // The folders that this leaves empty, up to the folder of the side.
            let top = self.side_folder(place.0);
            for folder in path.ancestors().skip(1).take_while(|folder| *folder != top) {
                if std::fs::remove_dir(folder).is_err() {
                    break;
                }
            }
        }
        Self::remove_empty_folders(&self.root_dir());
        for (place, content) in target.files.iter().filter(|(place, _)| place.0 != Side::Work) {
            if is_same(place, content) {
                continue;
            }
            let Some(path) = self.place_path(place, saves) else { continue };
            copy_whole(&self.object_path(content), &path)?;
            written += 1;
        }
        if written + removed > 0 {
            // The pages and a game that runs read everything again (see `erase_everything`).
            ERASED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            crate::sd::content_removed();
            super::count_change();
            let (counter, paths) = self.reload_state();
            self.write_reload(counter.wrapping_add(RECENT_MAX as u32 + 1), &paths, &[])?;
        }
        Ok((written, removed))
    }

    /// Removes a version, and the contents that no other version has.
    pub fn delete_version(&self, number: u32) -> Result<(), String> {
        let path = self.manifest_path(number);
        std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut used = BTreeSet::new();
        for other in self.version_numbers() {
            // A version that cannot be read can use any content: they all stay.
            let Ok(manifest) = self.manifest(other) else { return Ok(()) };
            used.extend(manifest.files.values().map(Content::name));
        }
        for entry in std::fs::read_dir(self.versions_folder().join("objects")).into_iter().flatten().flatten() {
            if !entry.file_name().to_str().is_some_and(|name| used.contains(name)) {
                std::fs::remove_file(entry.path()).map_err(|e| format!("{}: {e}", entry.path().display()))?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use std::fs;

    /// A card with its folder on the computer, in a temporary folder.
    fn card(name: &str) -> (SdCard, PathBuf) {
        let folder = std::env::temp_dir().join(format!("gen6_versions_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(folder.join("sdmc")).unwrap();
        let sd = SdCard::open_with(folder.join("sdmc").to_str().unwrap(), Some(folder.join("work"))).unwrap();
        (sd, folder)
    }

    fn put(path: PathBuf, bytes: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn objects(sd: &SdCard) -> usize {
        fs::read_dir(sd.versions_folder().join("objects")).unwrap().count()
    }

    #[test]
    fn a_version_is_made_restored_and_deleted() {
        let (sd, folder) = card("all");
        sd.write("species/table.bin", b"table").unwrap();
        sd.write("species/registry.json", b"{}").unwrap();
        sd.write("game_text/en/98.bin", b"text").unwrap();
        put(sd.overworld_folder().join("land/0.bin"), b"land");
        put(sd.root().join("save/blocks.bin"), b"save");
        put(sd.plugin_folder().join("menu.ini"), b"menu");
        let first = sd.create_version("It works\n", None).unwrap();
        assert_eq!((first.number, first.note.as_str(), first.files), (1, "It works", 4));
        assert!(!sd.versions_folder().starts_with(folder.join("sdmc")), "the game does not read the versions");
        assert_eq!(objects(&sd), 4);

        // Nothing changed: the next version copies nothing.
        let second = sd.create_version("", None).unwrap();
        assert_eq!((second.number, second.added), (2, 0));
        assert_eq!(objects(&sd), 4);

        sd.write("species/table.bin", b"broken").unwrap();
        sd.remove("species/registry.json").unwrap();
        sd.write("game_text/en/7.bin", b"new text").unwrap();
        sd.write("ability/200.bin", b"new").unwrap();
        fs::remove_file(sd.overworld_folder().join("land/0.bin")).unwrap();
        put(sd.overworld_folder().join("land/1.bin"), b"new land");
        put(sd.root().join("save/blocks.bin"), b"a later save");
        let counter = sd.reload_state().0;

        let done = sd.restore_version(1, None).unwrap();
        assert_eq!(done, Restored { backup: 3, written: 3, removed: 3 });
        assert_eq!(sd.read("species/table.bin").unwrap(), b"table");
        assert_eq!(fs::read(sd.root().join("species/table.bin")).unwrap(), b"table", "the SD card too");
        assert_eq!(sd.read("species/registry.json").unwrap(), b"{}");
        assert!(sd.read("game_text/en/7.bin").is_none() && !sd.root().join("game_text/en/7.bin").exists());
        assert_eq!(crate::file_lists::parse_index(&fs::read(sd.root().join("game_text/en/index.bin")).unwrap()).unwrap(), [(98, 4)]);
        assert!(sd.read("ability/200.bin").is_none() && !sd.root().join("ability").exists());
        assert_eq!(fs::read(sd.overworld_folder().join("land/0.bin")).unwrap(), b"land");
        assert!(!sd.overworld_folder().join("land/1.bin").exists());
        assert_eq!(fs::read(sd.root().join("save/blocks.bin")).unwrap(), b"a later save", "the saves stay");
        assert_eq!(fs::read(sd.plugin_folder().join("menu.ini")).unwrap(), b"menu");
        assert!(sd.reload_state().0 > counter);

        // The state from before the restore is in the automatic version.
        let back = sd.restore_version(done.backup, None).unwrap();
        assert_eq!(sd.read("species/table.bin").unwrap(), b"broken");
        assert_eq!(sd.read("ability/200.bin").unwrap(), b"new");
        assert_eq!(fs::read(sd.overworld_folder().join("land/1.bin")).unwrap(), b"new land");

        // A deletion keeps what the other versions use, and the number is not given again.
        sd.delete_version(back.backup).unwrap();
        sd.delete_version(done.backup).unwrap();
        assert_eq!(sd.versions().iter().map(|v| v.number).collect::<Vec<_>>(), [2, 1]);
        assert_eq!(objects(&sd), 4);
        assert_eq!(sd.create_version("", None).unwrap().number, 5);
        for version in sd.versions() {
            sd.delete_version(version.number).unwrap();
        }
        assert_eq!(objects(&sd), 0);
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_saves_and_the_other_changes_follow() {
        let (sd, folder) = card("saves");
        let main = folder.join("title/0011c500/data/00000001/main");
        let mods = crate::mods::romfs_folder(&sd.root(), sd.game());
        put(main.clone(), b"main one");
        put(sd.root().join("saves/0/main"), b"slot one");
        put(sd.plugin_folder().join("layouts.ini"), b"events one");
        put(sd.plugin_folder().join("seat_trace.txt"), b"log");
        put(mods.join("a/0/1/2"), b"archive one");
        let saves = Saves { main: Some(main.clone()) };
        let without = sd.create_version("", None).unwrap();
        let with = sd.create_version("", Some(&saves)).unwrap();
        assert_eq!((without.files, without.saves), (2, false));
        assert_eq!((with.files, with.saves), (4, true));

        put(main.clone(), b"main two");
        put(sd.root().join("saves/0/main"), b"slot two");
        put(sd.root().join("saves/1/main"), b"new slot");
        put(sd.plugin_folder().join("layouts.ini"), b"events two");
        put(sd.plugin_folder().join("seat_trace.txt"), b"later log");
        put(mods.join("a/0/1/3"), b"new archive");

        // Without the saves: they stay, also with a version that has some.
        sd.restore_version(with.number, None).unwrap();
        assert_eq!(fs::read(&main).unwrap(), b"main two");
        assert_eq!(fs::read(sd.root().join("saves/1/main")).unwrap(), b"new slot");
        assert_eq!(fs::read(sd.plugin_folder().join("layouts.ini")).unwrap(), b"events one");
        assert_eq!(fs::read(sd.plugin_folder().join("seat_trace.txt")).unwrap(), b"later log", "the logs stay");
        assert!(!mods.join("a/0/1/3").exists() && mods.join("a/0/1/2").exists());

        // A version without saves never touches them.
        sd.restore_version(without.number, Some(&saves)).unwrap();
        assert_eq!(fs::read(&main).unwrap(), b"main two");

        let done = sd.restore_version(with.number, Some(&saves)).unwrap();
        assert_eq!(fs::read(&main).unwrap(), b"main one");
        assert_eq!(fs::read(sd.root().join("saves/0/main")).unwrap(), b"slot one");
        assert!(!sd.root().join("saves/1").exists());
        sd.restore_version(done.backup, Some(&saves)).unwrap();
        assert_eq!(fs::read(&main).unwrap(), b"main two", "the saves from before are kept");
        assert_eq!(fs::read(sd.root().join("saves/1/main")).unwrap(), b"new slot");

        // The save of another game is not taken.
        let other = folder.join("title/00055d00/data/00000001/main");
        put(other.clone(), b"other");
        if sd.game() != crate::game::Game::X {
            assert!(sd.main_save(&Saves { main: Some(other) }).is_none());
        }
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_damaged_version_changes_nothing() {
        let (sd, folder) = card("damaged");
        sd.write("species/table.bin", b"table").unwrap();
        sd.create_version("", None).unwrap();
        sd.write("species/table.bin", b"later").unwrap();
        for entry in fs::read_dir(sd.versions_folder().join("objects")).unwrap() {
            fs::write(entry.unwrap().path(), b"bad").unwrap();
        }
        assert!(sd.restore_version(1, None).unwrap_err().contains("damaged"));
        assert_eq!(sd.read("species/table.bin").unwrap(), b"later");
        assert_eq!(sd.versions().len(), 1);
        // A cut list of files is refused too.
        let text = fs::read_to_string(sd.manifest_path(1)).unwrap();
        fs::write(sd.manifest_path(1), &text[..text.find("work\t").unwrap()]).unwrap();
        assert!(sd.restore_version(1, None).is_err() && sd.versions().is_empty());
        let _ = fs::remove_dir_all(&folder);
    }
}
