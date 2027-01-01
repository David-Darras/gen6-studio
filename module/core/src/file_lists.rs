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

//! The lists of files that the plugin reads.
//!
//! The plugin replaces a file of the game by its number: a folder of the studio that holds such files (`species/icon`, `species/cry`,
//! `species/level_up_moves`, `species/egg_moves`, `species/evolution`, `leveling_rate`, `game_text/<language>`, `layout/<archive>`) has the files named by
//! their number (`98.bin`) and a list `index.bin` (the number of files, then the number and the size of each, sorted by number). The
//! studio writes the list again each time that it writes or removes a file of such a folder (see [`SdCard::write`]).

use crate::text::LANGUAGES;
use crate::SdCard;

/// The folders that have a list, and the number of the archive of the game that each one replaces.
pub fn folders() -> Vec<(String, usize)> {
    let mut found = vec![
        ("species/icon".to_string(), 91),
        ("species/picture".to_string(), 263),
        ("species/cry".to_string(), 100),
        ("species/level_up_moves".to_string(), 191),
        ("species/egg_moves".to_string(), 190),
        ("species/evolution".to_string(), 192),
        ("species/mega_evolution".to_string(), 193),
        ("leveling_rate".to_string(), 194),
        ("trainer/data".to_string(), 36),
        ("trainer/class".to_string(), 37),
        ("trainer/pokemon".to_string(), 38),
        ("trainer/picture".to_string(), 160),
        ("trainer/model".to_string(), 133),
        // The battle models of the trainers of X and Y, their introductions and the layout of the introductions: new files of the
        // archives 133, 34 and 33 (the pack of X and Y writes them).
        ("trainer/xy_model".to_string(), 133),
        ("trainer/xy_sequence".to_string(), 34),
        ("trainer/xy_layout".to_string(), 33),
        ("choreography".to_string(), 34),
        ("effect".to_string(), 31),
        ("script/field".to_string(), 29),
        ("script/ai".to_string(), 7),
        ("script/amie".to_string(), 89),
        ("amie/goods".to_string(), 222),
        ("amie/cake".to_string(), 223),
        ("amie/puff".to_string(), 146),
        ("amie/background".to_string(), 145),
        ("maison/set_normal".to_string(), 182),
        ("maison/trainer_normal".to_string(), 183),
        ("maison/set_super".to_string(), 184),
        ("maison/trainer_super".to_string(), 185),
        ("maison/set_inverse".to_string(), 186),
        ("training_battle/stage".to_string(), 117),
        ("training_battle/boss".to_string(), 118),
        ("training_battle/minion".to_string(), 119),
        ("training_battle/boss_move".to_string(), 120),
        ("training_battle/minion_move".to_string(), 121),
        ("training_battle/boss_ai".to_string(), 122),
        ("training_battle/minion_ai".to_string(), 123),
        ("training_battle/missile".to_string(), 124),
        ("training_battle/fire".to_string(), 125),
        ("training_battle/bullet".to_string(), 126),
        ("training_battle/goods_prize".to_string(), 127),
        ("training_battle/item_prize".to_string(), 128),
        ("contest".to_string(), 242),
        ("dexnav".to_string(), 248),
        ("overworld/model".to_string(), 21),
        // The Special Motions page: the motions that the characters play in some scenes (a file for each scene).
        ("overworld/special_motion".to_string(), 169),
        // The Player page: the PSS icons, the portraits of the introduction and the models of the player in the Soar sequence.
        ("player/icon".to_string(), 108),
        // The clothes of X and Y: on the maps and in battle.
        ("player/clothes".to_string(), 88),
        ("player/battle_clothes".to_string(), 89),
        ("player/intro".to_string(), 269),
        ("player/soaring_model".to_string(), 254),
        // The Soaring page: the sky map with its islands, ship and birds, and the effects (the models of Latias, Latios and the riders are in
        // player/soaring_model).
        ("soaring/field".to_string(), 251),
        ("soaring/effect".to_string(), 253),
        ("soaring/bird".to_string(), 291),
        // The Title Screen page: the models of the scene and the two sequences. The logo is in the layouts of the archive 152.
        ("title/data".to_string(), 152),
        ("title/sequence".to_string(), 162),
        ("font".to_string(), 167),
        ("item/icon".to_string(), 92),
        ("battle/background".to_string(), 136),
        // The camera animations of the battles.
        ("battle/camera".to_string(), 3),
        // The weather of the world: one pack for each weather.
        ("weather/world".to_string(), 60),
        // The sky of the world and of the battles.
        ("sky".to_string(), 10),
        // The pieces of the battle backgrounds of X and Y: new files of the archive 136 (the pack of X and Y writes them).
        ("battle/xy_background".to_string(), 136),
    ];
    found.extend(LANGUAGES.iter().map(|language| (format!("game_text/{}", language.folder), language.archive)));
    found.extend(LANGUAGES.iter().enumerate().map(|(at, language)| (format!("story_text/{}", language.folder), crate::text::story_archive(at))));
    found
}

/// The folders of the data of the species, the moves and the items: they have a list too, but their files do not replace a file of the game.
/// The plugin reads the list when the game starts. The number of a species has its form in the high 16 bits.
pub const DATA_FOLDERS: &[&str] = &["species/data", "move/data", "item/data"];

/// The number of a file of a folder with a list, from its name: `98.bin`, or `25_1.bin` for the form 1 of the species 25.
fn file_number(name: &str) -> Option<u32> {
    let stem = name.strip_suffix(".bin")?;
    match stem.split_once('_') {
        Some((species, form)) => Some(species.parse::<u16>().ok()? as u32 | (form.parse::<u16>().ok()? as u32) << 16),
        None => stem.parse().ok(),
    }
}

/// The folder with a list that a path is in, when it is.
pub fn folder_of(relative: &str) -> Option<String> {
    let (folder, file) = relative.rsplit_once('/')?;
    if file == "index.bin" {
        return None;
    }
    // The layouts of the menus: one folder for each archive, named by its number (`layout/61`).
    if let Some(number) = folder.strip_prefix("layout/") {
        return (!number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())).then(|| folder.to_string());
    }
    folders().into_iter().map(|(name, _)| name).find(|name| name == folder)
}

/// The bytes of a list: the number of files, then the number and the size of each file. The files must be sorted by number.
pub fn index_bytes(files: &[(u32, u32)]) -> Vec<u8> {
    let mut bytes = (files.len() as u32).to_le_bytes().to_vec();
    for (number, size) in files {
        bytes.extend_from_slice(&number.to_le_bytes());
        bytes.extend_from_slice(&size.to_le_bytes());
    }
    bytes
}

/// The files of a list: the number and the size of each.
pub fn parse_index(bytes: &[u8]) -> Result<Vec<(u32, u32)>, String> {
    let count = crate::bytes::u32_at(bytes, 0)? as usize;
    (0..count).map(|i| Ok((crate::bytes::u32_at(bytes, 4 + 8 * i)?, crate::bytes::u32_at(bytes, 8 + 8 * i)?))).collect()
}

/// Writes the list of the files of a folder.
pub fn write_index(sd: &SdCard, folder: &str) -> Result<(), String> {
    let path = format!("{folder}/index.bin");
    let mut files: Vec<(u32, u32)> = Vec::new();
    for found in sd.files_in(folder) {
        let Some(number) = found.rsplit('/').next().and_then(file_number) else { continue };
        // The size only: the files can be big.
        let size = std::fs::metadata(sd.path(&found)?).map_or(0, |data| data.len() as u32);
        files.push((number, size));
    }
    // A folder without a file has no list.
    if files.is_empty() {
        return sd.remove(&path).map(|_| ());
    }
    files.sort_unstable();
    let bytes = index_bytes(&files);
    // The plugin reads the changed data by the paths: it needs this list only when the game starts.
    if DATA_FOLDERS.contains(&folder) && sd.read(&path).is_some_and(|old| old == bytes) {
        return Ok(());
    }
    sd.write(&path, &bytes).map(|_| ())
}

/// The folder whose list a path changes.
fn folder_to_list(relative: &str) -> Option<String> {
    let data = relative.rsplit_once('/').filter(|(folder, file)| *file != "index.bin" && DATA_FOLDERS.contains(folder));
    folder_of(relative).or_else(|| data.map(|(folder, _)| folder.to_string()))
}

/// After a write or a removal: writes the list of the folder of the path, when it has one. In a [`SdCard::batch`], its end writes it.
pub fn update(sd: &SdCard, relative: &str) -> Result<(), String> {
    match folder_to_list(relative) {
        Some(folder) if SdCard::keep_folder(&folder) => Ok(()),
        Some(folder) => write_index(sd, &folder),
        None => Ok(()),
    }
}

/// The same for a file that did not change: only a list that is not there is written.
pub fn update_missing(sd: &SdCard, relative: &str) -> Result<(), String> {
    match folder_to_list(relative) {
        Some(folder) if sd.path(&format!("{folder}/index.bin"))?.exists() => Ok(()),
        Some(_) => update(sd, relative),
        None => Ok(()),
    }
}

/// Removes all the files of a folder with a list, and the list.
pub fn clear(sd: &SdCard, folder: &str) -> Result<(), String> {
    sd.batch(|| sd.files_in(folder).iter().try_for_each(|found| sd.remove(found).map(|_| ())))
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn the_folders_with_a_list_are_found() {
        assert_eq!(folder_of("game_text/en/98.bin").as_deref(), Some("game_text/en"));
        assert_eq!(folder_of("species/cry/3776.bin").as_deref(), Some("species/cry"));
        assert_eq!(folder_of("leveling_rate/3.bin").as_deref(), Some("leveling_rate"));
        assert_eq!(folder_of("layout/61/0.bin").as_deref(), Some("layout/61"));
        assert_eq!(folder_of("layout/61/index.bin"), None);
        assert_eq!(folder_of("layout/other/0.bin"), None);
        assert_eq!(folder_of("species/data/25_0.bin"), None);
        assert_eq!(folder_of("species/icon/index.bin"), None);
    }

    #[test]
    fn many_files_write_their_list_and_the_notice_once() {
        let outer = std::env::temp_dir().join(format!("gen6_file_batch_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&outer);
        std::fs::create_dir_all(&outer).unwrap();
        let sd = SdCard::open(outer.to_str().unwrap()).unwrap();
        sd.batch(|| {
            for number in 0..300u32 {
                let picture = format!("species/picture/{number}.bin");
                sd.write(&picture, &number.to_le_bytes())?;
                sd.mark_changed(&picture)?;
                let data = format!("species/data/{number}_1.bin");
                sd.write(&data, &[number as u8; 80])?;
                sd.mark_changed(&data)?;
            }
            assert!(sd.read("species/picture/index.bin").is_none(), "the list waits for the end");
            Ok(())
        })
        .unwrap();
        assert_eq!(parse_index(&sd.read("species/picture/index.bin").unwrap()).unwrap().len(), 300);
        let data = parse_index(&sd.read("species/data/index.bin").unwrap()).unwrap();
        assert_eq!((data.len(), data[299]), (300, (299 | 1 << 16, 80)), "the plugin finds all the species, also after the 256 paths");
        let (counter, paths) = sd.reload_state();
        assert!(paths.iter().all(|path| path.starts_with("species/data/")), "the pictures do not take the places of the data");
        // A file that is the same is not written, and the same work again keeps the lists.
        sd.write("species/picture/4.bin", &4u32.to_le_bytes()).unwrap();
        assert_eq!(sd.reload_state().0, counter);
        let _ = std::fs::remove_dir_all(&outer);
    }

    #[test]
    fn a_change_of_a_file_writes_the_list_of_its_folder() {
        let outer = std::env::temp_dir().join(format!("gen6_file_lists_{}", std::process::id()));
        std::fs::create_dir_all(&outer).unwrap();
        let sd = SdCard::open(outer.to_str().unwrap()).unwrap();
        sd.write("game_text/en/98.bin", &[1, 2, 3]).unwrap();
        sd.write("game_text/en/7.bin", &[9; 8]).unwrap();
        let numbers = |bytes: Vec<u8>| -> Vec<u32> { bytes.chunks(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect() };
        assert_eq!(numbers(sd.read("game_text/en/index.bin").unwrap()), vec![2, 7, 8, 98, 3], "two files, sorted, with their sizes");
        sd.remove("game_text/en/7.bin").unwrap();
        assert_eq!(sd.read("game_text/en/index.bin").unwrap().len(), 4 + 8, "one file left in the list");
        sd.remove("game_text/en/98.bin").unwrap();
        assert!(sd.read("game_text/en/index.bin").is_none(), "no file, no list");
        let _ = std::fs::remove_dir_all(&outer);
    }
}
