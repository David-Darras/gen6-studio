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

//! The Changes page: everything that the hack changes in the game, as a list that a player can read.
//!
//! The studio writes a file on the SD card only for an entry that the user changes, so the files of the card are the changes. The page
//! groups them by what they are (the cries, the trainers...), counts them, and names the species and the moves that the hack adds. The
//! list can be exported as a text file, for the list of changes of the hack.

use gen6_core::SdCard;

/// A group of changed files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// What the files are, as the pages name it.
    pub area: String,
    /// The number of files.
    pub count: usize,
    /// The numbers or the names of the first files.
    pub examples: Vec<String>,
}

/// The most examples of a group.
const EXAMPLES: usize = 6;

/// The groups: the start of the folder, and what the files are. The first group that fits is used: the long starts come first.
const AREAS: &[(&str, &str)] = &[
    ("species/cry", "Cries of the species"),
    ("species/icon", "Icons of the species"),
    ("species/picture", "Pictures of the Pokédex"),
    ("species/model", "Models of the species"),
    ("species/data", "Data of the species"),
    ("species/evolution", "Evolutions"),
    ("species/level_up_moves", "Moves learned by level"),
    ("species/egg_moves", "Egg moves"),
    ("species/fusions", "Fusions of the DNA Splicers"),
    ("species", "Species"),
    ("move/custom", "New moves"),
    ("move", "Moves"),
    ("item/custom", "New items"),
    ("item", "Items"),
    ("ability", "Abilities"),
    ("type", "Types"),
    ("trainer/data", "Data of the trainers"),
    ("trainer/pokemon", "Teams of the trainers"),
    ("trainer", "Trainers"),
    ("battle", "Battle"),
    ("effect", "Effects"),
    ("script", "Scripts"),
    ("event", "Events"),
    ("game_text", "Texts of the game"),
    ("names", "Names"),
    ("font", "Fonts"),
    ("layout", "Layouts"),
    ("music", "Music"),
    ("bgm", "Music"),
    ("overworld/special_motion", "Special motions"),
    ("overworld", "World maps"),
    ("zone", "Zones"),
    ("weather", "Weather"),
    ("sky", "Sky"),
    ("encounter", "Encounters"),
    ("character", "Characters"),
    ("player", "Player"),
    ("soaring", "Soaring"),
    ("title", "Title screen"),
    ("camera", "Cameras"),
    ("shop", "Shop"),
    ("machine", "TMs and HMs"),
    ("hidden_item", "Hidden items"),
    ("berry_tree", "Berry trees"),
    ("training", "Super Training"),
    ("amie", "Pokémon-Amie"),
    ("maison", "Battle Maison"),
    ("training_battle", "Training Battles"),
    ("contest", "Contests"),
    ("story_text", "Story texts"),
    ("static", "Static Pokémon"),
    ("features.bin", "Settings of the plugin"),
    ("tables.bin", "Tables of the pages"),
    ("rom.ini", "Credits and menu of the ROM"),
];

/// The area of a path: the label of the first group that starts the path, else the folders of the path.
fn area_of(path: &str) -> String {
    for &(start, label) in AREAS {
        if path == start || path.starts_with(&format!("{start}/")) || path.starts_with(start) && path[start.len()..].starts_with('.') {
            return label.to_string();
        }
    }
    let parts: Vec<&str> = path.split('/').collect();
    let folders = &parts[..parts.len().saturating_sub(1).min(2)];
    if folders.is_empty() { path.to_string() } else { folders.join(" / ") }
}

/// What a path shows of its file: the number of the file without the folder and the extension.
fn short_name(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.split('.').next().unwrap_or(name).to_string()
}

/// All the files of the card, except the notice for the plugin, the lists of the files of the folders (`index.bin`) and the save slots.
fn all_files(sd: &SdCard) -> Vec<String> {
    let mut files = Vec::new();
    let Ok(entries) = std::fs::read_dir(sd.local()) else { return files };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name == "reload.bin" || name == "saves" || name == gen6_core::PLUGIN_FOLDER {
            continue;
        }
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => files.extend(sd.files_in(&name)),
            Ok(kind) if kind.is_file() => files.push(name),
            _ => {}
        }
    }
    files.retain(|path| path.rsplit('/').next() != Some("index.bin"));
    files.sort();
    files
}

/// The changes of the hack, group by group in alphabetical order of the label.
pub fn changes(sd: &SdCard) -> Vec<Change> {
    let mut groups: Vec<Change> = Vec::new();
    for path in all_files(sd) {
        let area = area_of(&path);
        let place = match groups.iter().position(|group| group.area == area) {
            Some(place) => place,
            None => {
                groups.push(Change { area, count: 0, examples: Vec::new() });
                groups.len() - 1
            }
        };
        groups[place].count += 1;
        if groups[place].examples.len() < EXAMPLES {
            groups[place].examples.push(short_name(&path));
        }
    }
    groups.sort_by(|a, b| a.area.cmp(&b.area));
    groups
}

/// The names of the species of the packs: the species that the hack adds.
pub fn added_species(sd: &SdCard) -> Vec<String> {
    gen6_species_base::extras::refresh(Some(sd));
    gen6_species_base::species_ids().into_iter().filter(|&species| species >= gen6_pack::table::FIRST_SPECIES as usize).map(gen6_species_base::species_name).collect()
}

/// The names of the moves that the hack adds.
pub fn added_moves(sd: &SdCard) -> Vec<String> {
    sd.files_in("move/custom")
        .iter()
        .filter_map(|path| {
            let bytes = sd.read(path)?;
            crate::name_of_move(&bytes).or_else(|| Some(format!("Move {}", short_name(path))))
        })
        .collect()
}

/// The list of changes as a text for a file.
pub fn export_text(sd: &SdCard) -> String {
    let groups = changes(sd);
    if groups.is_empty() {
        return "The hack changes nothing: the game is the game.\n".to_string();
    }
    let mut text = String::from("Changes of the hack\n===================\n\n");
    let (species, moves) = (added_species(sd), added_moves(sd));
    if !species.is_empty() {
        text.push_str(&format!("New species ({}): {}\n", species.len(), species.join(", ")));
    }
    if !moves.is_empty() {
        text.push_str(&format!("New moves ({}): {}\n", moves.len(), moves.join(", ")));
    }
    if !species.is_empty() || !moves.is_empty() {
        text.push('\n');
    }
    for group in &groups {
        let more = if group.count > group.examples.len() { ", ..." } else { "" };
        text.push_str(&format!("- {}: {} file{} ({}{})\n", group.area, group.count, if group.count == 1 { "" } else { "s" }, group.examples.join(", "), more));
    }
    text
}

#[cfg(test)]
mod test {
    use super::*;

    fn card(name: &str) -> (SdCard, std::path::PathBuf) {
        let folder = std::env::temp_dir().join(format!("gen6_changes_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        (SdCard::open(&folder.to_string_lossy()).unwrap(), folder)
    }

    #[test]
    fn the_files_are_grouped_and_the_notice_is_left_out() {
        let (sd, folder) = card("groups");
        assert_eq!(export_text(&sd), "The hack changes nothing: the game is the game.\n");
        sd.write("species/cry/5000.bin", &[1]).unwrap();
        sd.write("species/cry/5001.bin", &[1]).unwrap();
        sd.write("trainer/data/9.bin", &[1]).unwrap();
        sd.write("features.ini", b"a=1").unwrap();
        sd.write("saves/1/main", &[1]).unwrap();
        sd.write("reload.bin", &[1]).unwrap();
        let groups = changes(&sd);
        let names: Vec<&str> = groups.iter().map(|group| group.area.as_str()).collect();
        assert_eq!(names, ["Cries of the species", "Data of the trainers", "Settings of the plugin"]);
        assert_eq!(groups[0].count, 2);
        assert_eq!(groups[0].examples, ["5000", "5001"]);
        assert!(export_text(&sd).contains("- Cries of the species: 2 files (5000, 5001)"));
        let _ = std::fs::remove_dir_all(folder);
    }
}
