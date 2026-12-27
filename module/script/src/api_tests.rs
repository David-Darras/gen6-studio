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

//! Tests of the API of the natives: the names in the words of the plugin and the lists of values.

use crate::games::{self, Games};
use crate::natives::{self, NATIVES};
use crate::natives_xy::NATIVES_X_Y;
use std::collections::HashSet;

#[test]
fn a_native_has_one_alias_that_finds_it() {
    let mut seen = HashSet::new();
    for native in NATIVES {
        assert!(!native.alias.is_empty(), "{} has no alias", native.name);
        assert!(native.alias.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'), "{}: {}", native.name, native.alias);
        // In X and Y the alias stands for the native that these games have.
        if gen6_core::game::Game::current().is_x_y() && NATIVES_X_Y.iter().any(|n| n.alias == native.alias) {
            continue;
        }
        // The same native can be in two tables; two different natives never share an alias.
        if seen.insert(native.alias) {
            assert_eq!(natives::find(native.alias).map(|n| n.name), Some(native.name), "{}", native.alias);
        }
        assert_eq!(natives::word_hash(native.alias), natives::hash(native.name), "{}", native.name);
        assert_eq!(natives::word_hash(native.name), natives::hash(native.name));
    }
}

#[test]
fn a_native_of_x_and_y_has_its_own_name() {
    let mut seen = HashSet::new();
    for native in NATIVES_X_Y {
        assert!(games::ONLY_X_Y.contains(&native.name), "{}", native.name);
        assert!(seen.insert(native.alias), "{}", native.alias);
        assert!(native.alias.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'), "{}", native.alias);
        // An alias that both pairs of games have stands for a native of each.
        let other = NATIVES.iter().find(|n| n.alias == native.alias);
        assert!(other.map_or(true, |n| games::games(n.name) == Games::OmegaRubyAlphaSapphire), "{}", native.alias);
    }
}

#[test]
fn the_games_of_the_natives_are_consistent() {
    for name in games::ONLY_OMEGA_RUBY_ALPHA_SAPPHIRE {
        assert!(NATIVES.iter().any(|n| n.name == *name), "{name} is not a native of the editor");
        assert_eq!(games::games(name), Games::OmegaRubyAlphaSapphire);
    }
    for name in games::ONLY_X_Y {
        assert!(NATIVES.iter().all(|n| n.name != *name), "{name} is described but only X and Y have it");
        assert_eq!(games::games(name), Games::XY);
    }
    assert_eq!(games::games("AILoad"), Games::All);
}

#[test]
fn the_aliases_use_the_words_of_the_plugin() {
    assert_eq!(natives::find("PlayerGetSex").unwrap().alias, "get_player_gender");
    let words = ["direction", "sex", "obj", "mons", "waza", "zukan", "sodateya", "grid", "mdl", "msg", "wk", "btl"];
    for native in NATIVES.iter().chain(NATIVES_X_Y) {
        for word in native.alias.split('_') {
            assert!(!words.contains(&word), "{}: {}", native.name, native.alias);
        }
        for param in native.params {
            for word in param.name.split('_') {
                assert!(!words.contains(&word), "{}({})", native.name, param.name);
            }
        }
    }
}

#[test]
fn the_lists_of_values_name_their_enumerators() {
    for list in natives::LISTS {
        assert!(!list.enums.is_empty(), "the list {} has no enum class of the plugin", list.name);
        let mut names = HashSet::new();
        for (value, name, text) in list.items {
            assert!(!text.is_empty(), "{} {value}", list.name);
            // The value 65536 and the next one of the move commands are not in an enum (they do not fit in 16 bits).
            if !name.is_empty() {
                assert!(name.starts_with('k'), "{}: {name}", list.name);
                assert!(names.insert(*name), "{}: {name} twice", list.name);
            }
        }
    }
    for native in NATIVES.iter().chain(NATIVES_X_Y) {
        for param in native.params {
            assert!(param.list.is_empty() || natives::list(param.list).is_some(), "{}({}): the list {} does not exist", native.name, param.name, param.list);
        }
    }
}

#[test]
fn the_facing_list_has_the_values_of_the_plugin() {
    let list = natives::list("Facing").unwrap();
    let find = |value: i64| list.items.iter().find(|i| i.0 == value).unwrap().1;
    assert_eq!((find(0), find(1), find(2), find(3), find(9)), ("kUp", "kDown", "kLeft", "kRight", "kInvalid"));
    let female = natives::list("Nature").unwrap().items.iter().find(|i| i.1 == "kHardy").unwrap().0;
    assert_eq!(female, 0);
}
