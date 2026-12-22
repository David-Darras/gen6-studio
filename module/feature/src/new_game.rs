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

//! The tab New game: where a new game starts. It shows the values of the game, and writes only the ones that differ.

use crate::list::{Choices, Setting, Value};
use gen6_core::{Dump, SdCard};
use gen6_ui::picker::{picker, Group};
use gen6_ui::{egui, focus, widget};
use gen6_zone::data::{self as zone, Store};

/// The key of the first map, and the keys of the place on this map.
pub const MAP: &str = "new_game.start_zone";
pub const PLACE: [&str; 4] = ["new_game.start_tile_x", "new_game.start_tile_z", "new_game.start_height", "new_game.start_facing"];

/// The map where a game starts in Omega Ruby and Alpha Sapphire, inside the truck, and in X and Y, the room of the player.
const TRUCK: u16 = 399;
const ROOM: u16 = 2;
/// The direction that leaves the one of the game.
const AS_IN_THE_GAME: i32 = 9;

fn x_y() -> bool {
    gen6_core::game::Game::current().is_x_y()
}

/// The map where the game starts a new game.
fn first_map() -> u16 {
    if x_y() { ROOM } else { TRUCK }
}
/// The directions of the player, by their number.
const FACINGS: [&str; 4] = ["Up", "Down", "Left", "Right"];
const DOWN: i32 = 1;
const RIGHT: i32 = 3;
/// The two heroes of X and Y, in the order of the plugin.
const HEROES_X_Y: [&str; 2] = ["Calem", "Serena"];
/// A tile of a map, in the units of the files.
const TILE: i64 = 18;

/// A map where a game can start, and where the game puts the player on it.
pub struct StartMap {
    pub id: u16,
    name: String,
    x: i32,
    z: i32,
    height: i32,
}

pub fn read_maps(dump: &Dump, sd: Option<&SdCard>) -> Vec<StartMap> {
    let Ok(store) = Store::open(dump) else { return Vec::new() };
    let names = store.name_files(sd);
    (0..store.zone_count())
        .filter_map(|id| {
            let (settings, _) = store.settings(sd, id).ok()?;
            let name = zone::name_of(&names, 2, settings.get(zone::PLACE_NAME) as usize).filter(|n| !n.is_empty()).unwrap_or_else(|| "(no name)".to_string());
            // The game has no name for the truck, and the room of the player has the name of its town.
            let name = match (x_y(), id) {
                (false, id) if id == usize::from(TRUCK) => "Inside the truck".to_string(),
                (true, id) if id == usize::from(ROOM) => format!("{name}, the room of the player"),
                _ => name,
            };
            let tile = |field| settings.get(field).div_euclid(TILE) as i32;
            Some(StartMap { id: id as u16, name, x: tile(zone::START_X), z: tile(zone::START_Z), height: settings.get(zone::START_Y) as i32 })
        })
        .collect()
}

fn chosen_map(choices: &Choices) -> u16 {
    match choices.get(MAP) {
        Some(Value::Whole(map)) => u16::try_from(*map).unwrap_or_else(|_| first_map()),
        _ => first_map(),
    }
}

/// The value that the game has for a setting: for the place of a new game, the one of the chosen map.
pub fn game_value(setting: &Setting, choices: &Choices, maps: &[StartMap]) -> Value {
    let map = chosen_map(choices);
    let found = maps.iter().find(|m| m.id == map);
    match setting.key {
        MAP => Value::Whole(i32::from(first_map())),
        "new_game.start_tile_x" => found.map_or_else(|| setting.kind.default_value(), |m| Value::Whole(m.x)),
        "new_game.start_tile_z" => found.map_or_else(|| setting.kind.default_value(), |m| Value::Whole(m.z)),
        "new_game.start_height" => found.map_or_else(|| setting.kind.default_value(), |m| Value::Whole(m.height)),
        // The truck turns the player to the right; on another map the player looks down. The direction of X and Y is not known.
        "new_game.start_facing" if x_y() => Value::Whole(AS_IN_THE_GAME),
        "new_game.start_facing" => Value::Whole(if map == TRUCK { RIGHT } else { DOWN }),
        _ => setting.kind.default_value(),
    }
}

/// The place where a game starts, with the widget of the places: the first map, the two tiles and the height in one block. A value that
/// is the one of the game is not written in the file. The direction of the player stays a setting of its own.
pub fn place_widget(ui: &mut egui::Ui, choices: &mut Choices, maps: &[StartMap]) {
    let whole = |choices: &Choices, key: &str| match choices.get(key).copied().unwrap_or_else(|| game_value(crate::list::find(key).unwrap(), choices, maps)) {
        Value::Whole(n) => n,
        _ => 0,
    };
    let mut fields = gen6_overworld::PlaceFields { map: chosen_map(choices), x: whole(choices, PLACE[0]), z: whole(choices, PLACE[1]), height: whole(choices, PLACE[2]) as f32 };
    let list: Vec<(u16, String)> = maps.iter().map(|m| (m.id, label(m))).collect();
    let before = fields;
    if gen6_overworld::place_widget(ui, "feature_start_place", "Features", &mut fields, Some(&list), true) {
        let keep = |choices: &mut Choices, key: &str, value: i32| {
            let normal = game_value(crate::list::find(key).unwrap(), choices, maps);
            if Value::Whole(value) == normal {
                choices.remove(key);
            } else {
                choices.insert(key.to_string(), Value::Whole(value));
            }
        };
        let moved = (fields.x, fields.z, fields.height) != (before.x, before.z, before.height);
        if fields.map != before.map {
            // The tile and the direction were the ones of the other map: the new map has its own.
            keep(choices, MAP, i32::from(fields.map));
            for key in PLACE {
                choices.remove(key);
            }
        }
        // The tiles that the user typed or clicked stay, on the map that is now chosen.
        if moved {
            keep(choices, PLACE[0], fields.x);
            keep(choices, PLACE[1], fields.z);
            keep(choices, PLACE[2], fields.height as i32);
        }
    }
}

fn label(map: &StartMap) -> String {
    format!("#{:03} {}", map.id, map.name)
}

/// The widgets that the other settings do not have: the list of the maps and the list of the directions. False for another setting.
pub fn value_widget(ui: &mut egui::Ui, setting: &Setting, value: &mut Value, maps: &[StartMap]) -> bool {
    let Value::Whole(number) = value else { return false };
    match setting.key {
        MAP => {
            let mut map = u16::try_from(*number).unwrap_or_else(|_| first_map());
            let shown = maps.iter().find(|m| m.id == map).map_or_else(|| format!("Map {map}"), label);
            if picker(ui, "feature_start_map", &shown, 260.0, &mut map, None, || vec![Group { title: String::new(), entries: maps.iter().map(|m| (m.id, label(m))).collect() }]) {
                *number = i32::from(map);
            }
        }
        // The heroes of X and Y.
        "new_game.player_gender" if x_y() => {
            let shown = usize::try_from(*number).ok().and_then(|at| HEROES_X_Y.get(at)).copied().unwrap_or("Unknown");
            let combo = gen6_ui::menu::ComboBox::from_id_salt("feature_start_hero").selected_text(shown).width(260.0).show_ui(ui, |ui| {
                for (at, name) in HEROES_X_Y.iter().enumerate() {
                    widget::menu_value(ui, number, at as i32, *name);
                }
            });
            focus::combo_arrows(ui, &combo.response, number, &[0, 1]);
        }
        "new_game.start_facing" => {
            let shown = match usize::try_from(*number).ok().and_then(|at| FACINGS.get(at)) {
                Some(name) => gen6_ui::picker::numbered(*number, FACINGS.len(), name),
                None if *number == AS_IN_THE_GAME => "The one of the game".to_string(),
                None => gen6_ui::picker::numbered(*number, FACINGS.len(), "Unknown"),
            };
            let choices: &[i32] = if x_y() { &[0, 1, 2, 3, AS_IN_THE_GAME] } else { &[0, 1, 2, 3] };
            let combo = gen6_ui::menu::ComboBox::from_id_salt("feature_start_facing").selected_text(shown).width(260.0).show_ui(ui, |ui| {
                for (at, name) in FACINGS.iter().enumerate() {
                    widget::menu_value(ui, number, at as i32, &gen6_ui::picker::numbered(at, FACINGS.len(), name));
                }
                if x_y() {
                    widget::menu_value(ui, number, AS_IN_THE_GAME, "The one of the game");
                }
            });
            focus::combo_arrows(ui, &combo.response, number, choices);
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::list::find;

    /// With the dump: the page shows where the game starts.
    #[test]
    fn a_new_game_starts_in_the_truck() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let maps = read_maps(&Dump::open(&root).unwrap(), None);
        if x_y() {
            // X and Y: the room of the player, at the place that the file of the map gives.
            let room = maps.iter().find(|m| m.id == ROOM).unwrap();
            let shown = [MAP, PLACE[0], PLACE[1], PLACE[2], PLACE[3]].map(|key| game_value(find(key).unwrap(), &Choices::new(), &maps));
            assert_eq!(shown, [i32::from(ROOM), room.x, room.z, room.height, AS_IN_THE_GAME].map(Value::Whole));
            println!("{} at {} {} {}", label(room), room.x, room.z, room.height);
            assert!(room.name.ends_with("the room of the player") && (0..2000).contains(&room.x) && (0..2000).contains(&room.z));
            return;
        }
        let mut choices = Choices::new();
        let shown = |choices: &Choices| [MAP, PLACE[0], PLACE[1], PLACE[2], PLACE[3]].map(|key| game_value(find(key).unwrap(), choices, &maps));
        assert_eq!(shown(&choices), [399, 4, 4, 2, 3].map(Value::Whole));
        // Another map: the place where the game arrives on it, looking down.
        choices.insert(MAP.to_string(), Value::Whole(6));
        assert_eq!(shown(&choices)[1..], [100, 172, 2, 1].map(Value::Whole));
    }
}
