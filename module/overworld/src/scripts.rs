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

//! The scripts that an event of a map can start: their numbers and names for the lists.
//!
//! The list has the scripts of the plugin, the scripts made on the tab "Create a script" and the ones that the game uses.

use std::sync::Mutex;

/// The scripts of the lists that the game uses (found once, in the background).
static GAME_LABELS: Mutex<Vec<(u16, String)>> = Mutex::new(Vec::new());
/// The scripts made on the tab "Create a script" of the Script page: the script `32100 + n` for the script `n`.
static CREATED_LABELS: Mutex<Vec<(u16, String)>> = Mutex::new(Vec::new());
static CREATED_CHECKED: Mutex<Option<std::time::Instant>> = Mutex::new(None);

/// The text of the first "Say" block of a script (in the file of the tab "Create a script"), at any depth.
fn first_text(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::Object(map) => {
            if let Some(text) = map.get("Say").and_then(|say| say.get("text")).and_then(|t| t.as_str()).filter(|t| !t.trim().is_empty()) {
                return Some(text.trim().chars().take(32).collect());
            }
            map.values().find_map(first_text)
        }
        serde_json::Value::Array(list) => list.iter().find_map(first_text),
        _ => None,
    }
}

/// Reads the names of the scripts that the user made (`event_source/<n>.json`), at most once each second and a half.
pub fn refresh_created(sd: &gen6_core::SdCard) {
    let Ok(mut checked) = CREATED_CHECKED.lock() else { return };
    if checked.is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(1500)) {
        return;
    }
    *checked = Some(std::time::Instant::now());
    let mut labels = Vec::new();
    for number in 0..256usize {
        let Some(bytes) = sd.read(&format!("event_source/{number}.json")) else { continue };
        let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else { continue };
        let name = value.get("name").and_then(|n| n.as_str()).map(str::trim).filter(|n| !n.is_empty()).map(str::to_string);
        let what = name.or_else(|| first_text(&value).map(|t| format!("\"{t}\""))).unwrap_or_default();
        labels.push((32100 + number as u16, format!("script {} made in Gen6 Studio{}{what}", number + 1, if what.is_empty() { "" } else { ": " })));
    }
    if let Ok(mut slot) = CREATED_LABELS.lock() {
        *slot = labels;
    }
}

/// Looks in all the maps of the game for the scripts that the signs, the triggers and the
/// characters use, with how many times and an example. Takes a second or two: use it in a thread.
pub fn find_game_scripts(arc_dir: &str) {
    let mut found: std::collections::BTreeMap<u16, (usize, String)> = Default::default();
    for map in 0..crate::names::game_map_names().len() {
        let Ok(events) = crate::events::read_map_events(arc_dir, map) else { continue };
        let place = crate::names::game_map_names().get(map).copied().unwrap_or("?");
        let mut note = |id: u16, what: String| {
            if id == 65535 {
                return;
            }
            let entry = found.entry(id).or_insert((0, format!("{what} in {place}")));
            entry.0 += 1;
        };
        for c in &events.characters {
            note(c.script, format!("character {}", crate::names::MODEL_NAMES.get(c.model as usize).copied().unwrap_or("?")));
        }
        for s in &events.signs {
            note(s.id, "sign".into());
        }
        for t in &events.triggers {
            note(t.id, "trigger".into());
        }
    }
    let list: Vec<(u16, String)> = found
        .into_iter()
        .map(|(id, (n, example))| {
            let kind = if (3000..4000).contains(&id) { format!("trainer {}, ", id - 3000) } else { String::new() };
            (id, format!("{kind}used {n} time(s), for example a {example}"))
        })
        .collect();
    if let Ok(mut labels) = GAME_LABELS.lock() {
        *labels = list;
    }
}

/// The scripts that the code of the plugin has ready: the number and the name.
pub const PLUGIN_SCRIPTS: [(u16, &str); 1] = [(30510, "Who's that Pokémon? game")];

/// The choices for the script of an event: none, the scripts of the plugin, the made ones, the scripts of the game.
pub fn choices() -> Vec<(u16, String)> {
    let mut out = vec![(65535u16, "none (the game ignores the event)".to_string())];
    out.extend(PLUGIN_SCRIPTS.iter().map(|(id, name)| (*id, name.to_string())));
    if let Ok(labels) = CREATED_LABELS.lock() {
        out.extend(labels.iter().cloned());
    }
    if let Ok(labels) = GAME_LABELS.lock() {
        out.extend(labels.iter().cloned());
    }
    out
}
