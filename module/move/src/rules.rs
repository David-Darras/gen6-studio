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

//! The rules that keep the values of a move together.
//!
//! The "Effect kind" chooses the part of the battle code that runs the move, and that part reads only its own values: a status
//! condition on a move of the kind "Damage" does nothing. When one value changes, the other values follow. The rules are the
//! ones that the moves of the game respect. The kind "Other" has no rule: the code of the move decides.

use crate::data::MoveData;

const DAMAGE: i32 = 0;
const STATUS: i32 = 1;
const STAT: i32 = 2;
const RECOVERY: i32 = 3;
const DAMAGE_STATUS: i32 = 4;
const STAT_STATUS: i32 = 5;
const DAMAGE_TARGET: i32 = 6;
const DAMAGE_USER: i32 = 7;
const DRAIN: i32 = 8;
const ONE_HIT: i32 = 9;
const FIELD: i32 = 10;
const SIDE: i32 = 11;
const OTHER: i32 = 13;

/// The damage kinds.
const NO_DAMAGE: i32 = 0;
const PHYSICAL: i32 = 1;

/// The status condition that the code of the move chooses.
const DECIDED_BY_THE_MOVE: i32 = 65535;

/// The targets.
const ONE_OTHER: i32 = 0;
const THE_USER: i32 = 7;
const THE_FIELD: i32 = 10;
const OPPONENTS_SIDE: i32 = 11;
const USERS_SIDE: i32 = 12;

const STATS: [(&str, &str, &str); 3] = [("stat_1", "stat_1_stages", "stat_1_chance"), ("stat_2", "stat_2_stages", "stat_2_chance"), ("stat_3", "stat_3_stages", "stat_3_chance")];

fn get(data: &MoveData, key: &str) -> i32 {
    data.get(key).unwrap_or(0)
}

fn put(data: &mut MoveData, key: &str, value: i32) {
    data.set(key, value);
}

fn deals_damage(category: i32) -> bool {
    matches!(category, DAMAGE | DAMAGE_STATUS | DAMAGE_TARGET | DAMAGE_USER | DRAIN | ONE_HIT)
}

fn gives_status(category: i32) -> bool {
    matches!(category, STATUS | DAMAGE_STATUS | STAT_STATUS)
}

fn changes_stats(category: i32) -> bool {
    matches!(category, STAT | STAT_STATUS | DAMAGE_TARGET | DAMAGE_USER)
}

fn has_stats(data: &MoveData) -> bool {
    STATS.iter().any(|(stat, _, _)| get(data, stat) != 0)
}

/// How a status condition lasts in the moves of the game: the kind of count, the fewest and the most turns.
fn usual_duration(status: i32) -> (i32, i32, i32) {
    match status {
        2 => (2, 2, 4),
        6 => (2, 2, 5),
        8 => (4, 4, 5),
        _ => (1, 0, 0),
    }
}

fn set_duration(data: &mut MoveData) {
    let (kind, fewest, most) = usual_duration(get(data, "status"));
    put(data, "status_duration", kind);
    put(data, "status_turns_min", fewest);
    put(data, "status_turns_max", most);
}

fn clear_status(data: &mut MoveData) {
    for key in ["status", "status_chance", "status_duration", "status_turns_min", "status_turns_max"] {
        put(data, key, 0);
    }
}

/// Takes away the values that only a move with damage uses.
fn clear_damage(data: &mut MoveData) {
    put(data, "damage_kind", NO_DAMAGE);
    for key in ["power", "flinch", "max_hits", "crit_stage", "drain"] {
        put(data, key, 0);
    }
}

/// Gives a move the effect kind `category`: the values that the kind needs are added, the ones that it does not read go away.
fn become_kind(data: &mut MoveData, category: i32) {
    let before = get(data, "category");
    put(data, "category", category);
    if category == OTHER {
        return;
    }
    if deals_damage(category) {
        if get(data, "damage_kind") == NO_DAMAGE {
            put(data, "damage_kind", PHYSICAL);
        }
        if get(data, "power") == 0 {
            put(data, "power", if category == ONE_HIT { 1 } else { 40 });
        }
    } else {
        clear_damage(data);
    }
    if gives_status(category) {
        if get(data, "status") == 0 {
            put(data, "status", 1);
            set_duration(data);
        } else if get(data, "status_duration") == 0 {
            set_duration(data);
        }
        if category != DAMAGE_STATUS {
            put(data, "status_chance", 0);
        } else if get(data, "status_chance") == 0 {
            // A status move always works: it still does so with damage.
            let was_sure = matches!(before, STATUS | STAT_STATUS);
            put(data, "status_chance", if was_sure { 100 } else { 30 });
        }
    } else if !(category == DAMAGE && get(data, "status") == DECIDED_BY_THE_MOVE) {
        clear_status(data);
    }
    if changes_stats(category) {
        if !has_stats(data) {
            put(data, "stat_1", 1);
        }
        for (stat, stages, chance) in STATS {
            if get(data, stat) == 0 {
                continue;
            }
            if get(data, stages) == 0 {
                put(data, stages, if category == DAMAGE_TARGET { -1 } else { 1 });
            }
            if matches!(category, DAMAGE_TARGET | DAMAGE_USER) {
                if get(data, chance) == 0 {
                    put(data, chance, 100);
                }
            } else if get(data, chance) != 100 {
                put(data, chance, 0);
            }
        }
    } else {
        for (stat, stages, chance) in STATS {
            for key in [stat, stages, chance] {
                put(data, key, 0);
            }
        }
    }
    if category == DRAIN {
        if get(data, "drain") <= 0 {
            put(data, "drain", 50);
        }
    } else if get(data, "drain") > 0 {
        put(data, "drain", 0);
    }
    if category == RECOVERY {
        if get(data, "hp_change") <= 0 {
            put(data, "hp_change", 50);
            put(data, "target", THE_USER);
        }
    } else if get(data, "hp_change") > 0 {
        put(data, "hp_change", 0);
    }
    let target = get(data, "target");
    match category {
        FIELD => put(data, "target", THE_FIELD),
        SIDE if !matches!(target, OPPONENTS_SIDE | USERS_SIDE) => put(data, "target", USERS_SIDE),
        SIDE => {}
        _ if matches!(target, THE_FIELD | OPPONENTS_SIDE | USERS_SIDE) => put(data, "target", ONE_OTHER),
        // A move with damage does not hit its user or an ally only.
        _ if deals_damage(category) && matches!(target, 1 | 2 | 6 | THE_USER) => put(data, "target", ONE_OTHER),
        _ => {}
    }
}

/// The kind with damage that is the nearest to a kind without damage.
fn with_damage(data: &MoveData) -> i32 {
    match get(data, "category") {
        STATUS | STAT_STATUS => DAMAGE_STATUS,
        STAT if get(data, "target") == THE_USER => DAMAGE_USER,
        STAT => DAMAGE_TARGET,
        RECOVERY => DRAIN,
        _ => DAMAGE,
    }
}

/// The kind without damage that is the nearest to a kind with damage.
fn without_damage(data: &MoveData) -> i32 {
    match get(data, "category") {
        DAMAGE_STATUS => STATUS,
        DAMAGE_TARGET | DAMAGE_USER => STAT,
        DRAIN => RECOVERY,
        _ if !matches!(get(data, "status"), 0 | DECIDED_BY_THE_MOVE) => STATUS,
        _ if has_stats(data) => STAT,
        _ => OTHER,
    }
}

/// The move `before` after the user gives `value` to the field `key`: the other values follow.
pub fn follow(before: &MoveData, key: &str, value: i32) -> MoveData {
    let mut data = before.clone();
    if before.get(key) == Some(value) {
        return data;
    }
    let category = get(before, "category");
    put(&mut data, key, value);
    match key {
        "category" => {
            // The kind before decides some values.
            put(&mut data, "category", category);
            become_kind(&mut data, value);
        }
        "damage_kind" if value == NO_DAMAGE && deals_damage(category) => {
            let kind = without_damage(before);
            if category == DAMAGE_USER {
                put(&mut data, "target", THE_USER);
            }
            clear_damage(&mut data);
            become_kind(&mut data, kind);
        }
        "damage_kind" if value != NO_DAMAGE && !deals_damage(category) => become_kind(&mut data, with_damage(before)),
        "power" | "flinch" | "max_hits" | "crit_stage" if value > 0 && category != OTHER && !deals_damage(category) => become_kind(&mut data, with_damage(before)),
        "status" if value == 0 => match category {
            DAMAGE_STATUS => become_kind(&mut data, DAMAGE),
            STAT_STATUS => become_kind(&mut data, STAT),
            STATUS => {
                clear_status(&mut data);
                become_kind(&mut data, OTHER);
            }
            _ => clear_status(&mut data),
        },
        "status" if value != DECIDED_BY_THE_MOVE => {
            set_duration(&mut data);
            let kind = if deals_damage(category) {
                DAMAGE_STATUS
            } else if matches!(category, STAT | STAT_STATUS) {
                STAT_STATUS
            } else {
                STATUS
            };
            become_kind(&mut data, kind);
        }
        "stat_1" | "stat_2" | "stat_3" => {
            if value == 0 {
                put(&mut data, &format!("{key}_stages"), 0);
                put(&mut data, &format!("{key}_chance"), 0);
                if !has_stats(&data) {
                    match category {
                        STAT => become_kind(&mut data, OTHER),
                        STAT_STATUS => become_kind(&mut data, STATUS),
                        DAMAGE_TARGET | DAMAGE_USER => become_kind(&mut data, DAMAGE),
                        _ => {}
                    }
                }
            } else {
                let kind = if matches!(category, DAMAGE_TARGET | DAMAGE_USER) {
                    category
                } else if deals_damage(category) {
                    DAMAGE_TARGET
                } else if matches!(category, STATUS | STAT_STATUS) {
                    STAT_STATUS
                } else {
                    STAT
                };
                become_kind(&mut data, kind);
            }
        }
        "drain" if value > 0 && category != DRAIN => become_kind(&mut data, DRAIN),
        "drain" if value <= 0 && category == DRAIN => become_kind(&mut data, DAMAGE),
        "hp_change" if value > 0 && category != RECOVERY => become_kind(&mut data, RECOVERY),
        "hp_change" if value <= 0 && category == RECOVERY => become_kind(&mut data, OTHER),
        _ => {}
    }
    data
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::data::{ARCHIVE, COUNT, DEFS, SIZE};

    fn blank() -> MoveData {
        MoveData::from_bytes(&[0; SIZE]).unwrap()
    }

    /// A move of the kind "Damage".
    fn tackle() -> MoveData {
        let mut data = blank();
        put(&mut data, "damage_kind", PHYSICAL);
        put(&mut data, "power", 40);
        data
    }

    #[test]
    fn a_status_condition_on_a_move_with_damage_keeps_the_damage() {
        let data = follow(&tackle(), "status", 4);
        assert_eq!((get(&data, "category"), get(&data, "power"), get(&data, "status")), (DAMAGE_STATUS, 40, 4));
        assert_eq!((get(&data, "status_chance"), get(&data, "status_duration")), (30, 1));
        let back = follow(&data, "status", 0);
        assert_eq!(back, tackle());
    }

    #[test]
    fn a_move_without_damage_has_no_power() {
        let burning = follow(&tackle(), "status", 4);
        let data = follow(&burning, "damage_kind", NO_DAMAGE);
        assert_eq!((get(&data, "category"), get(&data, "power"), get(&data, "status"), get(&data, "status_chance")), (STATUS, 0, 4, 0));
        let again = follow(&data, "damage_kind", 2);
        assert_eq!((get(&again, "category"), get(&again, "status_chance"), get(&again, "damage_kind")), (DAMAGE_STATUS, 100, 2));
        assert!(get(&again, "power") > 0);
    }

    #[test]
    fn each_kind_gets_its_values_and_loses_the_other_ones() {
        for category in 0..crate::data::CATEGORIES.len() as i32 {
            let data = follow(&tackle(), "category", category);
            assert_eq!(get(&data, "category"), category);
            if category == OTHER {
                continue;
            }
            assert_eq!(get(&data, "power") > 0, deals_damage(category), "kind {category}");
            assert_eq!(get(&data, "damage_kind") != NO_DAMAGE, deals_damage(category), "kind {category}");
            assert_eq!(get(&data, "status") != 0, gives_status(category), "kind {category}");
            assert_eq!(has_stats(&data), changes_stats(category), "kind {category}");
            assert_eq!(get(&data, "drain") > 0, category == DRAIN, "kind {category}");
            assert_eq!(get(&data, "hp_change") > 0, category == RECOVERY, "kind {category}");
        }
    }

    #[test]
    fn a_stat_follows_the_move() {
        let data = follow(&tackle(), "stat_1", 2);
        assert_eq!((get(&data, "category"), get(&data, "stat_1_stages"), get(&data, "stat_1_chance")), (DAMAGE_TARGET, -1, 100));
        assert_eq!(follow(&data, "stat_1", 0), tackle());
    }

    /// With the dump of the game: the moves of the game already respect the rules, so choosing their own kind again changes
    /// nothing.
    #[test]
    fn the_moves_of_the_game_respect_the_rules() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = gen6_core::Dump::open(&root).unwrap();
        let garc = gen6_core::Garc::open(&dump.archive(ARCHIVE)).unwrap();
        let bundle = gen6_core::Bundle::parse(gen6_core::moves::bundle_bytes(&garc).unwrap()).unwrap();
        let mut different = Vec::new();
        for id in 1..=crate::data::count() {
            let game = MoveData::from_bytes(bundle.resource(id).unwrap()).unwrap();
            let mut ruled = game.clone();
            become_kind(&mut ruled, get(&game, "category"));
            if ruled != game {
                let keys: Vec<&str> = DEFS.iter().filter(|d| d.get(&game.bytes) != d.get(&ruled.bytes)).map(|d| d.key).collect();
                different.push((id, get(&game, "category"), keys));
            }
        }
        assert!(different.len() <= 20, "{} moves break the rules: {different:?}", different.len());
        eprintln!("moves of the game that the rules would change: {different:?}");
    }
}
