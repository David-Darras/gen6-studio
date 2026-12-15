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
use sango_core::{Dump, SdCard};
use sango_ui::picker::{picker, Group};
use sango_ui::{egui, focus, widget};
use sango_zone::data::{self as zone, Store};

/// The key of the first map, and the keys of the place on this map.
pub const MAP: &str = "new_game.start_zone";
pub const PLACE: [&str; 4] = ["new_game.start_tile_x", "new_game.start_tile_z", "new_game.start_height", "new_game.start_facing"];

/// The map where a game starts: inside the truck.
const TRUCK: u16 = 399;
/// The directions of the player, by their number.
const FACINGS: [&str; 4] = ["Up", "Down", "Left", "Right"];
const DOWN: i32 = 1;
const RIGHT: i32 = 3;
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
            // The game has no name for the truck.
            let name = if id == usize::from(TRUCK) { "Inside the truck".to_string() } else { name };
            let tile = |field| settings.get(field).div_euclid(TILE) as i32;
            Some(StartMap { id: id as u16, name, x: tile(zone::START_X), z: tile(zone::START_Z), height: settings.get(zone::START_Y) as i32 })
        })
        .collect()
}

fn chosen_map(choices: &Choices) -> u16 {
    match choices.get(MAP) {
        Some(Value::Whole(map)) => u16::try_from(*map).unwrap_or(TRUCK),
        _ => TRUCK,
    }
}

/// The value that the game has for a setting: for the place of a new game, the one of the chosen map.
pub fn game_value(setting: &Setting, choices: &Choices, maps: &[StartMap]) -> Value {
    let map = chosen_map(choices);
    let found = maps.iter().find(|m| m.id == map);
    match setting.key {
        MAP => Value::Whole(i32::from(TRUCK)),
        "new_game.start_tile_x" => found.map_or_else(|| setting.kind.default_value(), |m| Value::Whole(m.x)),
        "new_game.start_tile_z" => found.map_or_else(|| setting.kind.default_value(), |m| Value::Whole(m.z)),
        "new_game.start_height" => found.map_or_else(|| setting.kind.default_value(), |m| Value::Whole(m.height)),
        // The truck turns the player to the right; on another map the player looks down.
        "new_game.start_facing" => Value::Whole(if map == TRUCK { RIGHT } else { DOWN }),
        _ => setting.kind.default_value(),
    }
}

/// The photo of the place where a game starts: a click opens the page World, and the tile that the user clicks there comes back in the
/// two settings of the tile (and the map, when the user chose another one there).
pub fn place_row(ui: &mut egui::Ui, choices: &mut Choices, maps: &[StartMap]) {
    let whole = |choices: &Choices, key: &str| match choices.get(key).copied().unwrap_or_else(|| game_value(crate::list::find(key).unwrap(), choices, maps)) {
        Value::Whole(n) => n,
        _ => 0,
    };
    if let Some(picked) = widget::take_picked_place(ui.ctx()) {
        if picked.map != chosen_map(choices) {
            choices.insert(MAP.to_string(), Value::Whole(i32::from(picked.map)));
            for key in PLACE {
                choices.remove(key);
            }
        }
        choices.insert(PLACE[0].to_string(), Value::Whole(picked.tile_x.floor() as i32));
        choices.insert(PLACE[1].to_string(), Value::Whole(picked.tile_z.floor() as i32));
    }
    ui.label("Place on the map");
    let (x, z) = (whole(choices, PLACE[0]), whole(choices, PLACE[1]));
    sango_overworld::place_chooser(ui, chosen_map(choices), x as f32 + 0.5, z as f32 + 0.5, "Features");
    ui.end_row();
}

fn label(map: &StartMap) -> String {
    format!("#{:03} {}", map.id, map.name)
}

/// The widgets that the other settings do not have: the list of the maps and the list of the directions. False for another setting.
pub fn value_widget(ui: &mut egui::Ui, setting: &Setting, value: &mut Value, maps: &[StartMap]) -> bool {
    let Value::Whole(number) = value else { return false };
    match setting.key {
        MAP => {
            let mut map = u16::try_from(*number).unwrap_or(TRUCK);
            let shown = maps.iter().find(|m| m.id == map).map_or_else(|| format!("Map {map}"), label);
            if picker(ui, "feature_start_map", &shown, 260.0, &mut map, None, || vec![Group { title: String::new(), entries: maps.iter().map(|m| (m.id, label(m))).collect() }]) {
                *number = i32::from(map);
            }
        }
        "new_game.start_facing" => {
            let shown = usize::try_from(*number).ok().and_then(|at| FACINGS.get(at)).map_or_else(|| format!("Value {number}"), |name| name.to_string());
            let combo = sango_ui::menu::ComboBox::from_id_salt("feature_start_facing").selected_text(shown).width(260.0).show_ui(ui, |ui| {
                for (at, name) in FACINGS.iter().enumerate() {
                    widget::menu_value(ui, number, at as i32, *name);
                }
            });
            focus::combo_arrows(ui, &combo.response, number, &[0, 1, 2, 3]);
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
        let Ok(root) = std::env::var("SANGO_DUMP") else { return };
        let maps = read_maps(&Dump::open(&root).unwrap(), None);
        let mut choices = Choices::new();
        let shown = |choices: &Choices| [MAP, PLACE[0], PLACE[1], PLACE[2], PLACE[3]].map(|key| game_value(find(key).unwrap(), choices, &maps));
        assert_eq!(shown(&choices), [399, 4, 4, 2, 3].map(Value::Whole));
        // Another map: the place where the game arrives on it, looking down.
        choices.insert(MAP.to_string(), Value::Whole(6));
        assert_eq!(shown(&choices)[1..], [100, 172, 2, 1].map(Value::Whole));
    }
}
