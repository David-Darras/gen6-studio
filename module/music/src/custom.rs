/*
 * Copyright (C) 2026  David Darras
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 */

//! The musics that the user adds: they are not in the game. Each one has a number. Its sound is the file
//! `music/custom/<number>.dspadpcm.bcstm`, and its name is a line of `music/custom/names.csv`. A map takes it by its value,
//! [`id`]: the plugin reads the file of the number when a map asks for this value.

use std::path::PathBuf;

use gen6_core::SdCard;

/// The value of the first music of the user in the settings of a map: the group `0x53`, which the game does not have. The
/// plugin has the same number.
pub const BASE: u32 = 0x0053_0000;

/// A music of X and Y that Omega Ruby and Alpha Sapphire have and never play. The game plays it for a music of the user, and the
/// plugin gives the file of the user instead. A new sound takes the layout of this file.
pub const TEMPLATE: &str = "bgm_xy_sp_stage.dspadpcm.bcstm";

/// A music that the user added.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Custom {
    pub number: u16,
    pub name: String,
}

/// The value of a music of the user in the settings of a map.
pub fn id(number: u16) -> u32 {
    BASE | u32::from(number)
}

/// The path of the sound of a music of the user, from the folder of the musics.
pub fn file(number: u16) -> String {
    format!("custom/{number}.dspadpcm.bcstm")
}

fn names_path(sd: &SdCard) -> PathBuf {
    sd.bgm_folder().join("custom").join("names.csv")
}

/// The musics of the user, by number.
pub fn list(sd: &SdCard) -> Vec<Custom> {
    let Ok(text) = std::fs::read_to_string(names_path(sd)) else { return Vec::new() };
    let mut found: Vec<Custom> = text
        .lines()
        .filter_map(|line| {
            let (number, name) = line.split_once(',')?;
            Some(Custom { number: number.trim().parse().ok()?, name: name.trim().to_string() })
        })
        .collect();
    found.sort_by_key(|c| c.number);
    found
}

fn save(sd: &SdCard, musics: &[Custom]) -> Result<(), String> {
    let text: String = musics.iter().map(|c| format!("{},{}\n", c.number, c.name)).collect();
    crate::page::put_file(&names_path(sd), (!musics.is_empty()).then_some(text.as_bytes()))
}

/// Copies a music of the other pair of games as a music of the user, for a map of the open game. `sound` is the folder
/// `sound` of the files of the game of the music, `open` the one of the open game, and `music` the value of the music in the
/// settings of a map. The result is the value for the settings of the new map, and the name; `None` when the value is not a
/// music with a file. A music that was already copied is not copied again.
///
/// A music of Omega Ruby and Alpha Sapphire is a stream that X and Y play as it is. A music of X and Y is an AAC file: it
/// becomes a stream of Omega Ruby and Alpha Sapphire.
pub fn copy_from_game(sd: &SdCard, sound: &std::path::Path, open: &std::path::Path, music: u32) -> Result<Option<(u32, String)>, String> {
    let from_x_y = sound.join("xy_sound.bcsar").is_file();
    let (streams, archive_file): (&[(u16, u32)], _) =
        if from_x_y { (&crate::ids::STREAMS_X_Y, "xy_sound.bcsar") } else { (&crate::ids::STREAMS, "sango_sound.bcsar") };
    let Some(&(index, _)) = streams.iter().find(|&&(_, id)| id == music && id >> 16 == crate::ids::GROUP_MUSIC) else { return Ok(None) };
    let read = |path: std::path::PathBuf| std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()));
    let archive = crate::bcsar::Archive::parse(&read(sound.join(archive_file))?)?;
    let Some(found) = archive.sounds.get(usize::from(index)) else { return Ok(None) };
    let crate::bcsar::Place::External(file_name) = found.place.clone() else { return Ok(None) };
    let name = if from_x_y {
        clean(&format!("{} (XY)", crate::xy::music_name(&found.name)))
    } else {
        let base = crate::names::MUSIC_NAMES.get((music & 0xFFFF) as usize).filter(|name| !name.is_empty()).copied().unwrap_or("Music");
        clean(&format!("{base} (ORAS)"))
    };
    if let Some(known) = list(sd).into_iter().find(|c| c.name == name && sd.bgm_folder().join(file(c.number)).is_file()) {
        return Ok(Some((id(known.number), name)));
    }
    let mut bytes = read(sound.join(&file_name))?;
    if let Some(stem) = file_name.strip_suffix(".aac") {
        // Omega Ruby and Alpha Sapphire already have some musics of X and Y.
        let same = open.join(format!("{stem}.dspadpcm.bcstm"));
        bytes = if same.is_file() { read(same)? } else { stream_of(&bytes, found.loop_frames, &read(open.join(TEMPLATE))?)? };
    }
    let number = free_number(sd);
    add(sd, number, &name, &bytes)?;
    Ok(Some((id(number), name)))
}

/// A music of X and Y as a stream with the layout of `template`.
fn stream_of(aac: &[u8], loop_frames: Option<(u32, u32)>, template: &[u8]) -> Result<Vec<u8>, String> {
    let music = crate::xy::read_music(aac, loop_frames)?;
    let rate = music.rate.max(1);
    let shaped = crate::wav::resample(&crate::bcstm::with_channels(&music, crate::bcstm::channel_count(template)?), crate::xy::RATE);
    let loop_start = music.loop_start.map(|start| (start as u64 * u64::from(crate::xy::RATE) / u64::from(rate)) as u32);
    crate::bcstm::encode(template, &crate::bcstm::Music { loop_start, ..shaped })
}

/// A name that fits in a line of the list.
fn clean(name: &str) -> String {
    name.chars().filter(|c| !c.is_control() && *c != ',').take(40).collect::<String>().trim().to_string()
}

/// The number that the next music gets.
pub fn free_number(sd: &SdCard) -> u16 {
    list(sd).last().map_or(1, |c| c.number + 1)
}

/// Adds a music with its sound.
pub fn add(sd: &SdCard, number: u16, name: &str, sound: &[u8]) -> Result<(), String> {
    crate::page::put_file(&sd.bgm_folder().join(file(number)), Some(sound))?;
    let mut musics = list(sd);
    musics.retain(|c| c.number != number);
    let name = clean(name);
    musics.push(Custom { number, name: if name.is_empty() { format!("Music {number}") } else { name } });
    musics.sort_by_key(|c| c.number);
    save(sd, &musics)
}

/// Gives a music another name. An empty name changes nothing.
pub fn rename(sd: &SdCard, number: u16, name: &str) -> Result<(), String> {
    let name = clean(name);
    let mut musics = list(sd);
    match musics.iter_mut().find(|c| c.number == number) {
        Some(music) if !name.is_empty() => music.name = name,
        _ => return Ok(()),
    }
    save(sd, &musics)
}

/// Takes a music away: its name and its sound.
pub fn remove(sd: &SdCard, number: u16) -> Result<(), String> {
    let mut musics = list(sd);
    musics.retain(|c| c.number != number);
    save(sd, &musics)?;
    crate::page::put_file(&sd.bgm_folder().join(file(number)), None)
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn a_music_is_added_renamed_and_removed() {
        let folder = std::env::temp_dir().join(format!("gen6_music_custom_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open(folder.to_str().unwrap()).unwrap();
        assert!(list(&sd).is_empty());
        add(&sd, free_number(&sd), "Route 1, the best", b"one").unwrap();
        add(&sd, free_number(&sd), "", b"two").unwrap();
        assert_eq!(list(&sd), [Custom { number: 1, name: "Route 1 the best".into() }, Custom { number: 2, name: "Music 2".into() }]);
        rename(&sd, 2, "Town").unwrap();
        rename(&sd, 2, "  ").unwrap();
        assert_eq!(list(&sd)[1].name, "Town");
        assert_eq!(std::fs::read(sd.bgm_folder().join(file(2))).unwrap(), b"two");
        assert_eq!(id(2), 0x0053_0002);
        remove(&sd, 1).unwrap();
        assert_eq!(list(&sd).len(), 1);
        assert!(!sd.bgm_folder().join(file(1)).exists());
        remove(&sd, 2).unwrap();
        assert!(!names_path(&sd).exists());
        let _ = std::fs::remove_dir_all(&folder);
    }
}
