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

//! The English names of the sound effects. The sound archive of the game has a label for each sound: the program reads it from
//! the dump and makes a name from it. The labels of the sounds of the moves have the number of the move.

use crate::bcsar::{Archive, Kind};
use std::path::Path;

/// The kinds of sound effects, in the order of the menus.
pub const KINDS: [&str; 3] = ["Sounds of the moves", "Battle sounds", "Other sounds"];

/// A sound effect with its name.
#[derive(Clone, Debug)]
pub struct EffectSound {
    /// The number that the choreographies and the scripts give to play it.
    pub id: u32,
    pub name: String,
    /// The place of its kind in [`KINDS`].
    pub kind: usize,
}

/// The name of a sound from its label, and the place of its kind in [`KINDS`].
pub fn readable(label: &str) -> (String, usize) {
    let rest = label.strip_prefix("SEQ_SE_").unwrap_or(label);
    // The sounds of the moves: `W`, the number of the move, sometimes a part after it.
    if let Some(after) = rest.strip_prefix('W') {
        let digits = after.chars().take_while(char::is_ascii_digit).count();
        if let Ok(number) = after[..digits].parse::<usize>() {
            if number > 0 {
                let part = after[digits..].trim_start_matches('_');
                let part = if part.is_empty() { String::new() } else { format!(" ({})", part.to_lowercase()) };
                return (format!("Sound of {}{part}", gen6_species_base::live::move_name(number)), 0);
            }
        }
    }
    let (first, last) = rest.split_once('_').unwrap_or((rest, ""));
    let words = |text: &str| text.replace('_', " ").to_lowercase();
    let family = match first {
        "BT" => return (format!("Battle sound {}", words(last)), 1),
        "SYS" => "Menu sound",
        "FLD" => "World sound",
        "DEMO" => "Cutscene sound",
        "KW" => "Amie sound",
        "CON" => "Contest sound",
        _ => return (format!("Sound {}", words(rest)), 2),
    };
    (format!("{family} {}", words(last)), 2)
}

/// All the sound effects of the sound archive of a dump (`folder` is the folder `sound`), sorted by kind. Empty when the archive
/// cannot be read.
pub fn effects(folder: &Path) -> Vec<EffectSound> {
    let Some(archive) = std::fs::read(folder.join(gen6_core::game::Game::sound_archive())).ok().and_then(|bytes| Archive::parse(&bytes).ok()) else { return Vec::new() };
    let mut out: Vec<EffectSound> = crate::effects::places()
        .iter()
        .filter_map(|&(index, id)| {
            let sound = archive.sounds.get(index as usize).filter(|sound| sound.kind == Kind::Sequence)?;
            let (name, kind) = readable(&sound.name);
            Some(EffectSound { id, name, kind })
        })
        .collect();
    out.sort_by_key(|sound| sound.kind);
    out
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn the_labels_give_english_names() {
        assert_eq!(readable("SEQ_SE_W001"), ("Sound of Pound".to_string(), 0));
        assert_eq!(readable("SEQ_SE_BT_001"), ("Battle sound 001".to_string(), 1));
        assert_eq!(readable("SEQ_SE_SYS_033"), ("Menu sound 033".to_string(), 2));
        assert_eq!(readable("SEQ_SE_DECIDE1"), ("Sound decide1".to_string(), 2));
    }

    /// With the dump: each sound effect has a name, and the sounds of the moves come first.
    #[test]
    fn the_sounds_of_the_game_have_names() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        // The dump says which game is open.
        gen6_core::Dump::open(&root).unwrap();
        let x_y = gen6_core::game::Game::current().is_x_y();
        let sounds = effects(&std::path::Path::new(&root).join("sound"));
        assert_eq!(sounds.len(), if x_y { 1312 } else { 1436 });
        assert!(sounds[0].name.starts_with("Sound of "));
        // The number that the page of the choreographies showed alone: the sound of the move 180.
        let spite = sounds.iter().find(|sound| sound.id == 852196).unwrap();
        assert_eq!(spite.name, format!("Sound of {}", gen6_species_base::live::move_name(180)));
    }
}
