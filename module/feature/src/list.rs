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

//! The settings of the plugin and the file `features.ini`.
//!
//! The values here are the ones of the game: without a file, the plugin changes nothing. The plugin has the same keys in
//! `lib/src/studio/features.cc` (a test compares them).

use std::collections::BTreeMap;

/// The kind of a value, and the value that the plugin has without a line in the file.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Switch(bool),
    Whole { default: i32, min: i32, max: i32 },
    Decimal { default: f32, min: f32, max: f32, step: f32 },
    /// A number of a list: the number is the place of the name.
    Choice { default: i32, names: &'static [&'static str] },
    /// RRGGBB.
    Color(u32),
    /// The number of a species.
    Species(u16),
    /// The number of the model of a character of the overworld.
    Character(u16),
}

/// A value of the file.
/// The model of the nurse of the Pokémon Centers in Omega Ruby and Alpha Sapphire, and in X and Y.
const NURSE_ORAS: u16 = 298;
const NURSE_XY: u16 = 59;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Switch(bool),
    Whole(i32),
    Decimal(f32),
    Color(u32),
}

impl Kind {
    pub fn default_value(self) -> Value {
        match self {
            Kind::Switch(on) => Value::Switch(on),
            Kind::Whole { default, .. } | Kind::Choice { default, .. } => Value::Whole(default),
            Kind::Character(NURSE_ORAS) if gen6_core::game::Game::current().is_x_y() => Value::Whole(i32::from(NURSE_XY)),
            Kind::Species(species) | Kind::Character(species) => Value::Whole(i32::from(species)),
            Kind::Decimal { default, .. } => Value::Decimal(default),
            Kind::Color(color) => Value::Color(color),
        }
    }

    /// Reads the text of a line. `None` when it is not a value of this kind.
    pub fn parse(self, text: &str) -> Option<Value> {
        let text = text.trim();
        match self {
            Kind::Switch(_) => Some(Value::Switch(["1", "on", "true", "yes"].iter().any(|word| text.eq_ignore_ascii_case(word)))),
            Kind::Whole { min, max, .. } => text.parse().ok().filter(|v| (min..=max).contains(v)).map(Value::Whole),
            Kind::Choice { names, .. } => text.parse().ok().filter(|&v: &i32| v >= 0 && (v as usize) < names.len()).map(Value::Whole),
            Kind::Species(_) | Kind::Character(_) => text.parse().ok().filter(|v| (1..=2000).contains(v)).map(Value::Whole),
            Kind::Decimal { min, max, .. } => text.parse().ok().filter(|v: &f32| (min..=max).contains(v)).map(Value::Decimal),
            Kind::Color(_) => (text.len() == 6).then(|| u32::from_str_radix(text, 16).ok()).flatten().map(Value::Color),
        }
    }
}

impl Value {
    /// The text of the line, as the plugin reads it.
    pub fn text(self) -> String {
        match self {
            Value::Switch(on) => u8::from(on).to_string(),
            Value::Whole(value) => value.to_string(),
            Value::Decimal(value) => format!("{value}"),
            Value::Color(color) => format!("{color:06X}"),
        }
    }
}

/// One setting of the plugin.
pub struct Setting {
    /// The place of its tab in [`TABS`].
    pub tab: usize,
    pub group: &'static str,
    /// Its name in the file: the plugin knows the same names.
    pub key: &'static str,
    pub name: &'static str,
    pub note: &'static str,
    pub kind: Kind,
}

impl Setting {
    /// The note of the setting in the game that is open.
    pub fn note_in_game(&self) -> &'static str {
        match self.key {
            "new_game.start_zone" if gen6_core::game::Game::current().is_x_y() => "Where a new game starts. The game starts in the room of the player.",
            "new_game.start_facing" if gen6_core::game::Game::current().is_x_y() => "The direction of the player at the start.",
            _ => self.note,
        }
    }

    /// False for a setting that does nothing in the game that is open: the title screen of X and Y has no video, and the plugin
    /// can only skip it.
    pub fn is_used(&self) -> bool {
        !(gen6_core::game::Game::current().is_x_y() && self.key.starts_with(TITLE_KEYS) && self.key != "title.skip_screen")
    }
}

const fn setting(tab: usize, group: &'static str, key: &'static str, name: &'static str, note: &'static str, kind: Kind) -> Setting {
    Setting { tab, group, key, name, note, kind }
}

/// The videos of the title screen, by their number.
pub const VIDEOS: [&str; 87] = ["Video 0", "Video 1", "Title Omega Ruby", "Title Alpha Sapphire", "Truck Look At Pokedex", "Truck Show Pokemon", "Truck Open Doors", "Truck Jump Outside", "Video 8", "Boat", "Video 10", "Sky Up", "Sky Down", "Flying With Latios And Steven", "Flying With Latias And Steven", "Green Light", "Video 16", "Video 17", "Video 18", "Video 19", "Groudon Walking", "Kyogre Diving", "Video 22", "Video 23", "Video 24", "Video 25", "Video 26", "Video 27", "Brown Pixels", "Rayquaza Fly Omega Ruby", "Rayquaza Fly Alpha Sapphire", "Sky Pillar", "Diving Go Down", "Diving Go Up", "Egg Hatching", "Waterfall Down", "Waterfall Up", "Execute Field Move", "Execute Field Move 2", "Bulbasaur And Window", "Video 40", "Video 41", "Video 42", "Bulbasaur And Window 2", "Video 44", "Video 45", "Window", "Fly", "Badge 1", "Badge 2", "Badge 3", "Badge 4", "Badge 5", "Badge 6", "Badge 7", "Badge 8", "Use Hm Bugged", "Mega Latios Fly", "Flash 1", "Mega Latios Land", "Flash 2", "Evolution", "Evolution 2", "Evolution 3", "Receive Pokemon", "Receive Pokemon 2", "Send Pokemon", "Pokemon Exchange Red", "Pokemon Exchange Blue", "Black Lines", "Black Lines 2", "Video 71", "Video 72", "Video 73", "Video 74", "Video 75", "Video 76", "Video 77", "Video 78", "Video 79", "Video 80", "Video 81", "Video 82", "Video 83", "Small Window", "Primo Groudon", "Primo Kyogre"];

/// The Vivillon patterns, in the order of the game, after the choice that keeps the one of the save.
pub const VIVILLON_PATTERNS: [&str; 21] = ["Pattern of the save", "Icy Snow", "Polar", "Tundra", "Continental", "Garden", "Elegant", "Meadow", "Modern", "Marine", "Archipelago", "High Plains", "Sandstorm", "River", "Monsoon", "Savanna", "Sun", "Ocean", "Jungle", "Fancy", "Poke Ball"];

/// The color filters of the Pokémon.
pub const FILTERS: [&str; 38] = ["None", "GRB", "BGR", "RBG", "GBR", "BRG", "Inverted RGB", "Inverted GRB", "Inverted BGR", "Darker", "Brighter", "All Black", "All White", "Gray", "Sepia", "Light Only", "Specular Only", "Rim Light", "Ghost", "Balloon", "Hologram", "Chrome", "Gold", "Neon", "Rainbow", "Foil", "Aura", "Lava", "Thermal", "Galaxy", "Disco", "Shadow", "Electric", "Frozen", "Statue", "Ghostly", "Matrix", "Manga"];

/// The models that the player can take in battle.
pub const PLAYER_MODELS: [&str; 29] = ["Game Model", "Serena", "Calem", "Malva", "Holocaster", "May", "Brendan", "Wally", "Wally Awake", "Steven", "Maxie", "Archie", "Zinnia", "Shauna", "Tierno", "Trevor", "Sycamore", "Lysandre", "Flare Admin Male", "Flare Admin Female", "Aliana", "Xerosic", "Flare Grunt Male", "Flare Grunt Female", "Celosia", "Bryony", "Mable", "AZ", "Lysandre Final"];


/// The cameras of the overworld, in the order of the plugin.
pub const CAMERAS: [&str; 5] = ["Camera of the game", "Third person", "Orbit", "From above", "First person"];
/// The two players.
pub const GENDERS: [&str; 2] = ["Brendan", "May"];

/// The length of an animation.
pub const LENGTHS: [&str; 3] = ["The game chooses", "Long", "Short"];

/// The speeds of the walk and of the run. The plugin knows the places of this list: a step of 1, 2, 3, 4, 5, 6, 7, 8 or 12 frames,
/// and the game walks a tile in 7 frames and runs it in 4.
pub const WALK_SPEEDS: [&str; 9] = ["700 %", "350 %", "233 %", "175 %", "140 %", "117 %", "100 %", "88 %", "58 %"];
pub const RUN_SPEEDS: [&str; 9] = ["400 %", "200 %", "133 %", "100 %", "80 %", "67 %", "57 %", "50 %", "33 %"];

/// The kinds of tall grass.
pub const GRASSES: [&str; 4] = ["All", "Green", "Ferns", "Ash"];

/// The frames each second.
pub const FRAME_RATES: [&str; 3] = ["The game chooses", "30", "60"];

/// How the randomizer chooses a value.
pub const RANDOM_MODES: [&str; 3] = ["Off", "Fixed seed", "New at each start"];

/// How the randomizer changes the six base stats.
pub const STATS_METHODS: [&str; 3] = ["Same stats in another order", "New stats, same total", "New stats, new total"];

/// How the randomizer replaces the wild Pokémon.
pub const WILD_STYLES: [&str; 2] = ["Each place has its own species", "A species always has the same new species"];

/// The tabs: the subjects of the menu of the plugin, in the same order. The plugin has two more, Save Data (the editors of the save) and
/// Plugin, of which this page has what a maker of a ROM can set.
pub const TABS: [&str; 7] = ["Gameplay", "Player", "World", "Battle", "Pokémon", "Look", "Plugin"];
pub const GAMEPLAY: usize = 0;
pub const PLAYER: usize = 1;
pub const WORLD: usize = 2;
pub const BATTLE: usize = 3;
pub const POKEMON: usize = 4;
pub const LOOK: usize = 5;
pub const PLUGIN: usize = 6;
/// The parts of each tab, as the pages of the menu of the plugin: the name of a part and its groups. A tab without a part shows all its
/// groups.
pub const PARTS: [&[(&str, &[&str])]; 7] = [
    &[("Speed and skips", &["Speed and skips"]), ("New game", &["New game"]), ("Randomizer", &["Seed", "Species", "Moves", "Wild Pokémon", "Gifts and trades", "Weather", "Machines", "Trainers", "Evolutions", "Shops", "Type chart"])],
    &[("Character", &["Walk"]), ("Flight", &["Fly on a Pokémon"]), ("Ride", &["Ride a Pokémon"]), ("Followers", &["People"]), ("Camera", &["Camera"])],
    &[("Weather and time", &["Weather", "Time"]), ("Encounters", &["Encounters", "Tall grass", "Wild Pokémon in the zone", "Fishing"]), ("Map marks", &["Marks on the map"]), ("Friend Safari", &["Friend Safari"])],
    &[],
    &[],
    &[("Graphics", &["Pokémon", "Trainers", "Environment", "Map", "Characters", "Outlines", "Lights"]), ("Sound", &["Sound"])],
    &[],
];
/// The place of the part New game in the tab Gameplay.
pub const NEW_GAME_PART: usize = 1;
/// The settings of the title screen: they show on the page Title Screen, not on the page Features.
/// How often the wild Pokémon appear.
pub const ENCOUNTERS: [&str; 3] = ["Normal", "Never", "Always"];
pub const TITLE_PAGE: usize = usize::MAX;
pub const TITLE_KEYS: &str = "title.";

/// Every setting, in the order of the page.
pub const SETTINGS: &[Setting] = &[
    setting(TITLE_PAGE, "Title screen", "title.top_video", "Video of the top screen", "Title Alpha Sapphire is the one of the game. The page Title Screen changes the videos of both title screens.", Kind::Choice { default: 3, names: &VIDEOS }),
    setting(TITLE_PAGE, "Title screen", "title.bottom_video", "Video of the bottom screen", "Primo Kyogre is the one of the game; Primo Groudon is the one of Omega Ruby.", Kind::Choice { default: 86, names: &VIDEOS }),
    setting(TITLE_PAGE, "Title screen", "title.cry_species", "Cry when the player presses a button", "Kyogre in the game.", Kind::Species(382)),
    setting(TITLE_PAGE, "Title screen", "title.cry_volume", "Volume of the cry", "", Kind::Decimal { default: 0.7, min: 0.0, max: 1.0, step: 0.1 }),
    setting(TITLE_PAGE, "Title screen", "title.no_delay", "No wait before the title screen", "The title screen comes without the wait of the start of the game.", Kind::Switch(false)),
    setting(TITLE_PAGE, "Title screen", "title.no_shadow", "No shadow on the title screen", "The title screen shows without its shadow.", Kind::Switch(false)),
    setting(TITLE_PAGE, "Title screen", "title.skip_to_frame", "Start at the frame", "0: the start.", Kind::Whole { default: 0, min: 0, max: 3000 }),
    setting(TITLE_PAGE, "Title screen", "title.skip_screen", "Skip the title screen", "The game loads the save at once, without the title screen and the title menu.", Kind::Switch(false)),
    setting(GAMEPLAY, "Speed and skips", "system.game_speed", "Speed of the game", "1: the speed of the game. 2 to 5: faster.", Kind::Whole { default: 1, min: 1, max: 5 }),
    setting(GAMEPLAY, "Speed and skips", "system.frame_rate", "Frames each second", "At 60, some animations and scripts run too fast.", Kind::Choice { default: 0, names: &FRAME_RATES }),
    setting(GAMEPLAY, "Speed and skips", "system.free_keyboard", "Free keyboard", "The keyboard of the game: L and R turn through pages with all the characters of the font, and no word is refused.", Kind::Switch(true)),
    setting(GAMEPLAY, "Speed and skips", "system.no_key_press", "Skip the key presses", "The messages of the game go on without a press.", Kind::Switch(false)),
    setting(GAMEPLAY, "Speed and skips", "system.no_cutscene", "Skip the cutscenes", "", Kind::Switch(false)),
    setting(GAMEPLAY, "New game", "new_game.skip_intro", "Skip the introduction", "A new game starts without the introduction of the professor and without the choice of a name.", Kind::Switch(false)),
    setting(GAMEPLAY, "New game", "new_game.player_gender", "Player of a new game", "With Skip the introduction.", Kind::Choice { default: 0, names: &GENDERS }),
    setting(GAMEPLAY, "New game", "new_game.start_zone", "First map", "Where a new game starts. The game starts inside the truck.", Kind::Whole { default: 65535, min: 0, max: 65535 }),
    setting(GAMEPLAY, "New game", "new_game.start_tile_x", "Tile X", "The tile, from left to right.", Kind::Whole { default: -1, min: -1, max: 2000 }),
    setting(GAMEPLAY, "New game", "new_game.start_tile_z", "Tile Z", "The tile, from top to bottom.", Kind::Whole { default: -1, min: -1, max: 2000 }),
    setting(GAMEPLAY, "New game", "new_game.start_height", "Height", "The height of the ground at this tile.", Kind::Whole { default: -32768, min: -32768, max: 32767 }),
    setting(GAMEPLAY, "New game", "new_game.start_facing", "The player looks", "The direction of the player at the start. The game turns the player to the right in the truck.", Kind::Whole { default: 9, min: 0, max: 9 }),
    setting(GAMEPLAY, "Seed", "random.seed", "Seed of the fixed values", "The same seed gives the same game. Used by every setting set to Fixed seed.", Kind::Whole { default: 1, min: 0, max: 999999999 }),
    setting(GAMEPLAY, "Species", "random.stats", "Base stats", "The six base stats of every species. The values with a fixed seed are the same every time; with new values, they change at each start of the game. The total of the stats keeps the limits 5 to 255 for each stat; Shedinja keeps its HP.", Kind::Choice { default: 0, names: &RANDOM_MODES }),
    setting(GAMEPLAY, "Species", "random.stats_method", "How the stats change", "With Base stats.", Kind::Choice { default: 1, names: &STATS_METHODS }),
    setting(GAMEPLAY, "Species", "random.types", "Types", "A species with one type keeps one type; a species with two types gets two different types. The values with a fixed seed are the same every time; with new values, they change at each start of the game.", Kind::Choice { default: 0, names: &RANDOM_MODES }),
    setting(GAMEPLAY, "Species", "random.abilities", "Abilities", "Every ability is one that works for any species. A hidden ability stays a hidden ability. The values with a fixed seed are the same every time; with new values, they change at each start of the game.", Kind::Choice { default: 0, names: &RANDOM_MODES }),
    setting(GAMEPLAY, "Species", "random.growth", "Leveling rate", "The experience that a species needs for each level. The values with a fixed seed are the same every time; with new values, they change at each start of the game.", Kind::Choice { default: 0, names: &RANDOM_MODES }),
    setting(GAMEPLAY, "Species", "random.catch_rate", "Catch rate", "A rate that the games use, from 3 to 255. The values with a fixed seed are the same every time; with new values, they change at each start of the game.", Kind::Choice { default: 0, names: &RANDOM_MODES }),
    setting(GAMEPLAY, "Moves", "random.moves", "Moves", "The data of every move of the game. The moves that compute their type or power keep them. The values with a fixed seed are the same every time; with new values, they change at each start of the game.", Kind::Choice { default: 0, names: &RANDOM_MODES }),
    setting(GAMEPLAY, "Moves", "random.keep_move_types", "Keep the type of the moves", "With Moves.", Kind::Switch(false)),
    setting(GAMEPLAY, "Moves", "random.keep_move_power", "Keep the power of the moves", "With Moves.", Kind::Switch(false)),
    setting(GAMEPLAY, "Moves", "random.keep_move_accuracy", "Keep the accuracy of the moves", "With Moves.", Kind::Switch(false)),
    setting(GAMEPLAY, "Moves", "random.keep_move_pp", "Keep the PP of the moves", "With Moves.", Kind::Switch(false)),
    setting(GAMEPLAY, "Moves", "random.learnsets", "Moves that a species learns", "The levels stay the same; the moves are new. The values with a fixed seed are the same every time; with new values, they change at each start of the game.", Kind::Choice { default: 0, names: &RANDOM_MODES }),
    setting(GAMEPLAY, "Wild Pokémon", "random.wild", "Wild Pokémon of a zone", "Every species of the grass, the water and the caves. The levels stay the same. With new values, the species change each time the player enters a zone.", Kind::Choice { default: 0, names: &RANDOM_MODES }),
    setting(GAMEPLAY, "Wild Pokémon", "random.wild_style", "How the species change", "With Wild Pokémon of a zone.", Kind::Choice { default: 0, names: &WILD_STYLES }),
    setting(GAMEPLAY, "Wild Pokémon", "random.wild_legendaries", "Legendary Pokémon in the wild", "With Wild Pokémon of a zone.", Kind::Switch(false)),
    setting(GAMEPLAY, "Gifts and trades", "pokemon.starter_preview", "Real starters on the choice screen", "The starter choice screen shows the Pokémon that the game gives: shiny, form, gender and the random choices.", Kind::Switch(false)),
    setting(GAMEPLAY, "Gifts and trades", "pokemon.random_gifts", "Random gift Pokémon", "A Pokémon that a character gives you is a random species.", Kind::Switch(false)),
    setting(GAMEPLAY, "Gifts and trades", "pokemon.random_trades", "Random trades", "The Pokémon of the trades with the characters are random.", Kind::Switch(false)),
    setting(GAMEPLAY, "Gifts and trades", "pokemon.random_encounters", "Random special encounters", "The legendary Pokémon and the other fixed encounters are random.", Kind::Switch(false)),
    setting(GAMEPLAY, "Weather", "random.weather", "Weather of a zone", "Each zone gets a new weather, but a building keeps no weather. With new values, the weather changes each time the player enters a zone. Omega Ruby and Alpha Sapphire only.", Kind::Choice { default: 0, names: &RANDOM_MODES }),
    setting(GAMEPLAY, "Machines", "random.machines", "Moves of the TMs", "The move of each of the 100 TMs. A move is in one TM only. Omega Ruby and Alpha Sapphire only. The values with a fixed seed are the same every time; with new values, they change at each start of the game.", Kind::Choice { default: 0, names: &RANDOM_MODES }),
    setting(GAMEPLAY, "Machines", "random.machine_hms", "Moves of the HMs too", "With Moves of the TMs. The story can need the HMs (for example to cut a tree): a new move can block the game.", Kind::Switch(false)),
    setting(GAMEPLAY, "Trainers", "random.trainers", "Pokémon of the trainers", "The species of each Pokémon of a trainer, in each battle against a trainer. The level stays the same. A legendary Pokémon stays a legendary Pokémon. The values with a fixed seed are the same every time; with new values, they change at each start of the game.", Kind::Choice { default: 0, names: &RANDOM_MODES }),
    setting(GAMEPLAY, "Trainers", "random.any_trainer_strength", "Any strength", "With Pokémon of the trainers. Without it, the new species has a total of stats near to the total of the species of the game.", Kind::Switch(false)),
    setting(GAMEPLAY, "Trainers", "random.trainer_moves", "New moves for the trainers", "With Pokémon of the trainers. Each Pokémon gets four new moves.", Kind::Switch(false)),
    setting(GAMEPLAY, "Trainers", "random.trainer_items", "New held items for the trainers", "With Pokémon of the trainers. A Pokémon that holds an item gets a new item with an effect in battle.", Kind::Switch(false)),
    setting(GAMEPLAY, "Evolutions", "random.evolutions", "Evolutions", "The species that a Pokémon evolves into. The way it evolves (level, stone, trade) stays the same. The values with a fixed seed are the same every time; with new values, they change at each start of the game.", Kind::Choice { default: 0, names: &RANDOM_MODES }),
    setting(GAMEPLAY, "Shops", "random.shops", "Items of the Poké Marts", "The items that the Poké Marts sell. The prices of the places stay the same, and there is no key item. A shop that you made in the Shop page is not changed.", Kind::Choice { default: 0, names: &RANDOM_MODES }),
    setting(GAMEPLAY, "Type chart", "random.type_chart", "Type chart", "The effect of each type against each type: no effect, not very effective, normal or super effective.", Kind::Choice { default: 0, names: &RANDOM_MODES }),
    setting(PLAYER, "Walk", "overworld.run_animation", "Run animation for every character", "A character that runs and has no run animation walks faster.", Kind::Switch(false)),
    setting(PLAYER, "Walk", "overworld.auto_surf", "Surf by walking into water", "You surf at once when you walk into water.", Kind::Switch(false)),
    setting(PLAYER, "Walk", "overworld.no_collision", "Walk through walls", "You walk through walls, objects and steps of the ground, with the normal walk. The map does not change.", Kind::Switch(false)),
    setting(PLAYER, "Walk", "overworld.noclip", "Noclip", "Walk through walls; L and R go down and up.", Kind::Switch(false)),
    setting(PLAYER, "Walk", "overworld.walk_frames", "Walking speed", "100 % is the speed of the game.", Kind::Choice { default: 6, names: &WALK_SPEEDS }),
    setting(PLAYER, "Walk", "overworld.run_frames", "Running speed", "100 % is the speed of the game.", Kind::Choice { default: 3, names: &RUN_SPEEDS }),
    setting(PLAYER, "Fly on a Pokémon", "flight.enabled", "Fly on a Pokémon", "In the game, press L and R together to take off and to land. The Circle Pad gives the direction, R goes up and L goes down. No wild Pokémon, no collision. It turns the ride off.", Kind::Switch(false)),
    setting(PLAYER, "Fly on a Pokémon", "flight.species", "Flying Pokémon", "", Kind::Species(398)),
    setting(PLAYER, "Fly on a Pokémon", "flight.size", "Its size", "", Kind::Decimal { default: 0.5, min: 0.1, max: 3.0, step: 0.1 }),
    setting(PLAYER, "Fly on a Pokémon", "flight.speed", "Speed", "", Kind::Decimal { default: 1.0, min: 0.25, max: 5.0, step: 0.25 }),
    setting(PLAYER, "Fly on a Pokémon", "flight.climb_speed", "Speed up and down", "How fast you go up and down.", Kind::Decimal { default: 2.5, min: 0.5, max: 10.0, step: 0.5 }),
    setting(PLAYER, "Ride a Pokémon", "ride.enabled", "Ride a Pokémon", "In the game, press L and R together to get on and off a Pokémon with four legs. It turns the flight off.", Kind::Switch(false)),
    setting(PLAYER, "Ride a Pokémon", "ride.species", "Riding Pokémon", "", Kind::Species(243)),
    setting(PLAYER, "Ride a Pokémon", "ride.size", "Its size", "", Kind::Decimal { default: 0.25, min: 0.05, max: 2.0, step: 0.05 }),
    setting(PLAYER, "Ride a Pokémon", "ride.speed", "Speed", "1: the speed of the game. 2: two times faster.", Kind::Decimal { default: 1.5, min: 0.25, max: 5.0, step: 0.25 }),
    setting(PLAYER, "Ride a Pokémon", "ride.height", "Height of the seat", "The height of the seat on the back of the Pokémon.", Kind::Decimal { default: -16.0, min: -100.0, max: 100.0, step: 2.0 }),
    setting(PLAYER, "Ride a Pokémon", "ride.spread", "Legs to the sides", "How far the legs of the player go to the sides.", Kind::Decimal { default: 2.0, min: 0.0, max: 10.0, step: 0.1 }),
    setting(PLAYER, "Ride a Pokémon", "ride.back", "Seat to the back", "A bigger number puts the seat nearer to the tail.", Kind::Decimal { default: 46.0, min: -100.0, max: 200.0, step: 2.0 }),
    setting(PLAYER, "People", "overworld.following_pokemon", "Pokémon that follows the player", "The first Pokémon of the team walks near you. L plays a battle animation, R a Pokémon-Amie animation.", Kind::Switch(false)),
    setting(PLAYER, "People", "overworld.nurse_follower", "Healer that follows the player", "A character follows you. Talk to it to heal the team.", Kind::Switch(false)),
    setting(PLAYER, "People", "overworld.nurse_model", "Character of the healer", "The character that follows you. A change shows at the next map.", Kind::Character(NURSE_ORAS)),
    setting(PLAYER, "People", "overworld.swarm", "People that circle the player", "The people of the map follow you in a circle.", Kind::Switch(false)),
    setting(PLAYER, "People", "overworld.swarm_radius", "Circle: radius", "With the people that circle the player.", Kind::Decimal { default: 5.0, min: 1.0, max: 30.0, step: 0.5 }),
    setting(PLAYER, "People", "overworld.swarm_speed", "Circle: speed", "With the people that circle the player.", Kind::Decimal { default: 1.0, min: 0.0, max: 10.0, step: 0.1 }),
    setting(PLAYER, "People", "overworld.other_players", "Other players on the map", "Shows on the map the players of the other consoles that play with you through the plugin.", Kind::Switch(false)),
    setting(PLAYER, "Camera", "camera.mode", "Camera in the overworld", "First person: Up walks forward, L and R turn. The sizes below are for the camera of the same name.", Kind::Choice { default: 0, names: &CAMERAS }),
    setting(PLAYER, "Camera", "camera.distance", "Third person: distance", "Third person camera: how far behind the player it is.", Kind::Decimal { default: 152.0, min: 0.0, max: 1000.0, step: 5.0 }),
    setting(PLAYER, "Camera", "camera.height", "Third person: height", "Third person camera: how high it is.", Kind::Decimal { default: 32.0, min: -500.0, max: 1000.0, step: 5.0 }),
    setting(PLAYER, "Camera", "camera.shoulder", "Third person: shoulder", "Third person camera: how far to the side of the player it is.", Kind::Decimal { default: 30.0, min: -500.0, max: 500.0, step: 5.0 }),
    setting(PLAYER, "Camera", "camera.eye_height", "First person: eye height", "First person camera: the height of the eyes.", Kind::Decimal { default: 30.0, min: -500.0, max: 500.0, step: 1.0 }),
    setting(PLAYER, "Camera", "camera.eye_offset", "First person: eye offset", "First person camera: how far in front of the head the eyes are.", Kind::Decimal { default: 24.0, min: -500.0, max: 500.0, step: 1.0 }),
    setting(PLAYER, "Camera", "camera.orbit_radius", "Orbit: radius", "Orbit camera, which turns around the player: its distance.", Kind::Decimal { default: 320.0, min: 0.0, max: 2000.0, step: 10.0 }),
    setting(PLAYER, "Camera", "camera.orbit_height", "Orbit: height", "Orbit camera: how high it is.", Kind::Decimal { default: 200.0, min: -500.0, max: 2000.0, step: 10.0 }),
    setting(PLAYER, "Camera", "camera.orbit_speed", "Orbit: speed", "Orbit camera: how fast it turns.", Kind::Decimal { default: 0.005, min: 0.0, max: 0.1, step: 0.001 }),
    setting(WORLD, "Weather", "weather.keep_indoors", "Weather inside the buildings", "The weather goes on inside the buildings.", Kind::Switch(false)),
    setting(WORLD, "Weather", "weather.states", "Changing weather", "The weather changes by itself: after some time, it goes to a next weather that fits (sun, then clouds, then rain, then a storm...). Each weather has its own time. The weather of the maps does not apply while it works.", Kind::Switch(false)),
    setting(WORLD, "Weather", "weather.ignore_zone", "Maps do not change the weather", "The weather stays the same when you go to another map.", Kind::Switch(false)),
    setting(WORLD, "Time", "time.enabled", "Choose the time of the day", "", Kind::Switch(false)),
    setting(WORLD, "Time", "time.hour", "Hour", "", Kind::Whole { default: 12, min: 0, max: 23 }),
    setting(WORLD, "Time", "time.minute", "Minute", "", Kind::Whole { default: 0, min: 0, max: 59 }),
    setting(WORLD, "Encounters", "wild.encounter_mode", "Wild encounters", "Never: no wild Pokémon. Always: a wild Pokémon at each step in the grass.", Kind::Choice { default: 0, names: &ENCOUNTERS }),
    setting(WORLD, "Encounters", "wild.no_contact", "No contact encounters", "A map that loads has no wild Pokémon to meet by a step.", Kind::Switch(false)),
    setting(WORLD, "Encounters", "overworld.vivillon_pattern", "Vivillon pattern", "The pattern of the wild Scatterbug, Spewpa and Vivillon. The save does not change. The Poke Ball pattern comes from events only in the game.", Kind::Choice { default: 0, names: &VIVILLON_PATTERNS }),
    setting(WORLD, "Tall grass", "grass.everywhere", "Tall grass everywhere", "Plain grass on the free tiles around the player (3 tiles), with the battles of the grass table of the zone. It sets the other settings of the grass.", Kind::Switch(false)),
    setting(WORLD, "Tall grass", "grass.enabled", "3D tall grass", "It needs the grass models on the SD card.", Kind::Switch(false)),
    setting(WORLD, "Tall grass", "grass.types", "Kinds of grass", "", Kind::Choice { default: 0, names: &GRASSES }),
    setting(WORLD, "Tall grass", "grass.radius", "Distance around the player", "The 3D grass shows on the tiles up to this distance. More grass slows the game.", Kind::Whole { default: 5, min: 1, max: 100 }),
    setting(WORLD, "Tall grass", "grass.density", "Density (%)", "How much of each tile has grass.", Kind::Whole { default: 60, min: 0, max: 100 }),
    setting(WORLD, "Tall grass", "grass.battles", "Wild battles in the grass", "A step on a tile of grass can start a wild battle with a Pokémon of the grass of the zone. A zone without wild Pokémon in the grass has no battle. It works with the automatic grass and with the grass that you place.", Kind::Switch(false)),
    setting(WORLD, "Tall grass", "grass.battle_chance", "Chance of a battle (%)", "The chance of a battle at each new tile of grass. With Wild battles in the grass.", Kind::Whole { default: 10, min: 1, max: 100 }),
    setting(WORLD, "Wild Pokémon in the zone", "wild_spawns.enabled", "Pokémon in the overworld", "Pokémon of the grass table of the zone walk near the player (the Pokémon of the water table on the water). Touching one starts a wild battle with it. Each Pokémon has a nature: bold natures run to the player, shy natures run away and hide in the tall grass, the other natures walk around. The Pokémon of the battle has the same nature, and keeps it after the capture. The Pokémon is shiny in the battle if it is shiny on the map. It goes away when the player wins or catches it, and stays when the player runs away. A zone without wild Pokémon has none. Omega Ruby and Alpha Sapphire only.", Kind::Switch(false)),
    setting(WORLD, "Wild Pokémon in the zone", "wild_spawns.count", "Number of Pokémon", "The number of Pokémon in the zone at the same time. With Pokémon in the overworld.", Kind::Whole { default: 3, min: 1, max: 6 }),
    setting(WORLD, "Wild Pokémon in the zone", "wild_spawns.stay_seconds", "Seconds before a Pokémon leaves", "A Pokémon leaves after about this time, and a new one comes. With Pokémon in the overworld.", Kind::Whole { default: 40, min: 5, max: 300 }),
    setting(WORLD, "Fishing", "overworld.fishing_instant_bite", "Instant bite", "The fish bites at once after the cast. The game still decides if a Pokémon comes.", Kind::Switch(false)),
    setting(WORLD, "Fishing", "overworld.fishing_no_escape", "The fish never escapes", "You have all the time to pull the rod when the fish bites.", Kind::Switch(false)),
    setting(WORLD, "Marks on the map", "marks.enabled", "Marks on the map", "They show on the top screen when the menu is closed.", Kind::Switch(false)),
    setting(WORLD, "Marks on the map", "marks.hide_tiles", "Hide walls, water and wild Pokémon", "", Kind::Switch(false)),
    setting(WORLD, "Marks on the map", "marks.hide_signs", "Hide signs", "", Kind::Switch(false)),
    setting(WORLD, "Marks on the map", "marks.hide_triggers", "Hide triggers", "", Kind::Switch(false)),
    setting(WORLD, "Marks on the map", "marks.hide_warps", "Hide warps", "", Kind::Switch(false)),
    setting(WORLD, "Marks on the map", "marks.hide_hidden_items", "Hide hidden items", "", Kind::Switch(false)),
    setting(WORLD, "Marks on the map", "marks.hide_characters", "Hide characters", "", Kind::Switch(false)),
    setting(WORLD, "Marks on the map", "marks.hide_trainer_sight", "Hide the sight of the trainers", "Without it, the tiles where each trainer sees you are shown.", Kind::Switch(false)),
    setting(WORLD, "Marks on the map", "marks.legend", "Legend of the colors", "", Kind::Switch(false)),
    setting(WORLD, "Marks on the map", "marks.radius", "Tiles around the player", "", Kind::Whole { default: 5, min: 1, max: 8 }),
    setting(WORLD, "Marks on the map", "marks.opacity", "Opacity (%)", "", Kind::Whole { default: 80, min: 10, max: 100 }),
    setting(WORLD, "Marks on the map", "marks.trainer_blockers", "Tiles that block the trainers", "Orange.", Kind::Switch(false)),
    setting(WORLD, "Marks on the map", "marks.decoration_spots", "Decoration spots", "Purple: a decoration can stand on the tile.", Kind::Switch(false)),
    setting(WORLD, "Marks on the map", "marks.hide_plain_tiles", "Hide plain tiles", "", Kind::Switch(false)),
    setting(WORLD, "Marks on the map", "marks.no_fill", "Outlines only", "The tiles are not filled.", Kind::Switch(false)),
    setting(WORLD, "Marks on the map", "marks.hide_script_numbers", "Hide script numbers", "", Kind::Switch(false)),
    setting(WORLD, "Marks on the map", "marks.hide_player", "Hide the mark of the player", "", Kind::Switch(false)),
    setting(WORLD, "Friend Safari", "overworld.safari_friend", "Test friend", "X and Y. Adds one made-up friend to the Friend Safari list.", Kind::Switch(false)),
    setting(WORLD, "Friend Safari", "overworld.safari_type", "Safari type of the test friend", "", Kind::Choice { default: 0, names: &["Normal", "Fighting", "Flying", "Poison", "Ground", "Rock", "Bug", "Ghost", "Steel", "Fire", "Water", "Grass", "Electric", "Psychic", "Ice", "Dragon", "Dark", "Fairy"] }),
    setting(WORLD, "Friend Safari", "overworld.safari_pokemon_1", "Pokemon 1 of the test friend", "The number of the species. 0: the Pokemon that the game selects.", Kind::Whole { default: 0, min: 0, max: 721 }),
    setting(WORLD, "Friend Safari", "overworld.safari_pokemon_2", "Pokemon 2 of the test friend", "The number of the species. 0: the Pokemon that the game selects.", Kind::Whole { default: 0, min: 0, max: 721 }),
    setting(WORLD, "Friend Safari", "overworld.safari_pokemon_3", "Pokemon 3 of the test friend", "The number of the species. 0: the Pokemon that the game selects.", Kind::Whole { default: 0, min: 0, max: 721 }),
    setting(BATTLE, "Rewards", "battle.exp_multiplier", "Experience", "1: the experience of the game.", Kind::Decimal { default: 1.0, min: 0.0, max: 20.0, step: 0.5 }),
    setting(BATTLE, "Rewards", "battle.catch_multiplier", "Catch rate", "1: the catch rate of the game. 2: two times easier to catch.", Kind::Decimal { default: 1.0, min: 0.0, max: 20.0, step: 0.5 }),
    setting(BATTLE, "Rewards", "battle.money_multiplier", "Money", "1: the money of the game after a battle.", Kind::Decimal { default: 1.0, min: 0.0, max: 20.0, step: 0.5 }),
    setting(BATTLE, "Rules", "battle.no_items", "No items for the player", "You cannot use the items of the Bag in a battle.", Kind::Switch(false)),
    setting(BATTLE, "Rules", "battle.no_mega_limit", "No Mega Evolution limit", "You and the trainers can Mega Evolve several Pokémon. The game allows one Mega Evolution for each side in a battle.", Kind::Switch(false)),
    setting(BATTLE, "Rules", "battle.several_mega_evolutions_per_turn", "Several Mega Evolutions in the same turn", "For a Double or a Triple Battle. Only with No Mega Evolution limit.", Kind::Switch(false)),
    setting(BATTLE, "Rules", "battle.same_catch_rate", "Same catch rate for every Ball", "All the Poké Balls have the same catch rate, the Master Ball too.", Kind::Switch(false)),
    setting(BATTLE, "Rules", "battle.always_escape_wild", "Always run away from a wild Pokémon", "Run never fails in a wild battle, and no trapping ability or move stops it. A battle of the story that forbids it still forbids it.", Kind::Switch(false)),
    setting(BATTLE, "Rules", "battle.escape_from_trainers", "Run away from a trainer", "The Run command works in a trainer battle.", Kind::Switch(false)),
    setting(BATTLE, "Rules", "battle.sync_team_hp", "Team faints together", "When one Pokémon of the first team faints, the whole team faints.", Kind::Switch(false)),
    setting(BATTLE, "Rules", "battle.dynamax", "Dynamax", "Adds a Dynamax button to the move choice, at the place of the Mega Evolution button: L and R change the button. Your Pokémon becomes big for 3 turns, once in a battle, and comes down to the ground when it flies. With a pack that has its Gigantamax form, it takes that form. Saving puts the new menu on the SD card.", Kind::Switch(false)),
    setting(BATTLE, "Rules", "battle.terastallize", "Terastallization", "Adds a Tera button to the move choice, at the place of the Mega Evolution button: L and R change the button. Once in a battle, your Pokémon takes its Tera Type at the start of its turn: it shines with the color of this type and the place gets dark. The Tera Type of each Pokémon is chosen at random. Saving puts the new menu on the SD card.", Kind::Switch(false)),
    setting(BATTLE, "Rules", "battle.evolve_in_battle", "Evolve during the battle", "A Pokémon of yours that reached the level of an evolution evolves at the start of its turn, with a white glow. An Everstone stops it. The evolutions by item, trade, friendship, place or move are not done.", Kind::Switch(false)),
    setting(BATTLE, "Rules", "battle.one_catch_per_zone", "One catch for each map", "You can catch one Pokémon on each map. The maps are saved in the photo bits of the profile of the save file.", Kind::Switch(false)),
    setting(BATTLE, "Rules", "battle.permadeath", "Fainted Pokémon leave the party", "A Pokémon that fainted leaves the party when you are back in the overworld.", Kind::Switch(false)),
    setting(BATTLE, "Rules", "wild.scale_levels", "Wild levels follow the party", "The level of a wild Pokémon is the average level of your party, plus or minus the spread of the levels.", Kind::Switch(false)),
    setting(BATTLE, "Level caps", "battle.level_caps", "Level cap for each badge", "Your Pokémon gain no experience above the level of your number of badges. It stops when the game is finished.", Kind::Switch(false)),
    setting(BATTLE, "Level caps", "battle.level_cap_0", "No badge", "", Kind::Whole { default: 17, min: 1, max: 100 }),
    setting(BATTLE, "Level caps", "battle.level_cap_1", "1 badge", "", Kind::Whole { default: 19, min: 1, max: 100 }),
    setting(BATTLE, "Level caps", "battle.level_cap_2", "2 badges", "", Kind::Whole { default: 28, min: 1, max: 100 }),
    setting(BATTLE, "Level caps", "battle.level_cap_3", "3 badges", "", Kind::Whole { default: 38, min: 1, max: 100 }),
    setting(BATTLE, "Level caps", "battle.level_cap_4", "4 badges", "", Kind::Whole { default: 42, min: 1, max: 100 }),
    setting(BATTLE, "Level caps", "battle.level_cap_5", "5 badges", "", Kind::Whole { default: 50, min: 1, max: 100 }),
    setting(BATTLE, "Level caps", "battle.level_cap_6", "6 badges", "", Kind::Whole { default: 62, min: 1, max: 100 }),
    setting(BATTLE, "Level caps", "battle.level_cap_7", "7 badges", "", Kind::Whole { default: 67, min: 1, max: 100 }),
    setting(BATTLE, "Level caps", "battle.level_cap_8", "8 badges", "", Kind::Whole { default: 80, min: 1, max: 100 }),
    setting(BATTLE, "Screen", "battle.type_helper", "Effectiveness of the moves", "Shows how effective each move is against the opponent.", Kind::Switch(false)),
    setting(BATTLE, "Screen", "battle.hp_gradient", "Color gradient of the HP bar", "The HP bar goes from magenta when the HP is low to cyan when it is full.", Kind::Switch(false)),
    setting(BATTLE, "Screen", "battle.real_sizes", "Pokémon at their real sizes", "Each Pokémon has its true size: the big ones are much bigger in a battle, and a Pokémon that flies comes down to the ground. In the Boxes, the Summary screen and the Pokédex, a small Pokémon is smaller in its frame.", Kind::Switch(false)),
    setting(BATTLE, "Screen", "battle.no_shader", "No shader in battle", "Draws the battle without its shaders.", Kind::Switch(false)),
    setting(BATTLE, "Screen", "battle.fixed_camera", "Idle camera that does not move", "While a battle waits for a command, the camera stays still. No split view and no camera animation.", Kind::Switch(false)),
    setting(BATTLE, "Screen", "battle.trainer_models", "Trainer models of X and Y", "The trainers that have a model of X and Y show it in a battle. It needs the pack of these models on the SD card.", Kind::Switch(false)),
    setting(BATTLE, "Screen", "battle.player_model", "3D model of the player in battle", "The model of your trainer in a battle, the one that throws the Poké Ball: a model of this game, or one of X and Y when their pack is on the SD card.", Kind::Choice { default: 0, names: &PLAYER_MODELS }),
    setting(BATTLE, "Animations", "battle.short_trainer_intro", "Short trainer intro", "A trainer battle starts without the VS screen and the camera movements.", Kind::Switch(false)),
    setting(BATTLE, "Animations", "battle.encounter_animation", "Start of a battle", "The length of the animation that starts a battle.", Kind::Choice { default: 0, names: &LENGTHS }),
    setting(BATTLE, "Animations", "battle.mega_evolve_animation", "Mega Evolution", "The length of the animation of a Mega Evolution.", Kind::Choice { default: 0, names: &LENGTHS }),
    setting(BATTLE, "Animations", "battle.enemy_view", "Start seen from the opponent", "The start of a battle shows the view of the opponent.", Kind::Switch(false)),
    setting(BATTLE, "Animations", "battle.no_trainer_animation", "No trainer movement at the start", "The trainers do not move when the battle starts.", Kind::Switch(false)),
    setting(BATTLE, "Animations", "battle.no_ball_animation", "No Poké Ball animation", "No animation of the Poké Ball that opens.", Kind::Switch(false)),
    setting(BATTLE, "Animations", "battle.fade_in", "Fade at the start", "A fade from black when a battle starts.", Kind::Switch(false)),
    setting(BATTLE, "Animations", "battle.no_shiny_animation", "No stars of a shiny Pokémon", "No stars when a shiny Pokémon comes out.", Kind::Switch(false)),
    setting(BATTLE, "Animations", "battle.shiny_entry", "Bigger shiny effect", "Big stars and a flash of all the colors when a shiny Pokémon comes out of its Poké Ball.", Kind::Switch(false)),
    setting(POKEMON, "Pokémon", "pokemon.shiny_custom", "Custom shiny chance", "On: a new Pokémon is shiny with the chance below, and the Shiny Charm adds no draw. Off: the chance of the game.", Kind::Switch(false)),
    setting(POKEMON, "Pokémon", "pokemon.shiny_percent", "Shiny chance (%)", "The chance that a new Pokémon is shiny, in percent: 100 is always, 0.002 is 2 out of 100000. The game has 0.0244 (1 out of 4096). The smallest chance is 0.0001.", Kind::Decimal { default: 0.024414063, min: 0.0001, max: 100.0, step: 0.001 }),
    setting(POKEMON, "Pokémon", "pokemon.summary_editor", "Pokémon editor in the Summary", "Press Y in the Summary screen. It is the legal editor: nature, ability, form, IVs, EVs and contest values.", Kind::Switch(false)),
    setting(POKEMON, "Pokémon", "pokemon.summary_editor_all_values", "The Summary editor changes all values", "With the editor. Without it: only the nature, the ability, the form, the IVs, the EVs and the contest values.", Kind::Switch(false)),
    setting(POKEMON, "Pokémon", "pokemon.no_ev_limit", "No limit of the base points", "Vitamins and wings raise a base point of a stat up to 255.", Kind::Switch(false)),
    setting(POKEMON, "Pokémon", "pokemon.extra_boxes", "More PC boxes", "The PC has 248 boxes: L and R go to the box 32 after the box 31. The next boxes are on the SD card and change when you save the game. All the boxes of the save are open. The trade screens show only the boxes 1 to 31.", Kind::Switch(false)),
    setting(POKEMON, "Pokémon", "pokemon.box_cursor", "L and R show the next Pokémon in the PC", "L and R move the cursor one place in the box, then go to the next box. To change the box at once, use the arrows of the touch screen, or Left and Right on the name of the box. While you hold a Pokémon or an item, L and R change the box as in the game.", Kind::Switch(false)),
    setting(POKEMON, "Day Care", "pokemon.instant_egg_hatch", "Eggs hatch at once", "An Egg of the team hatches without the walk.", Kind::Switch(false)),
    setting(LOOK, "Pokémon", "graphics.pokemon_filter", "Color filter of the Pokémon", "In battle and in the menus.", Kind::Choice { default: 0, names: &FILTERS }),
    setting(LOOK, "Trainers", "graphics.trainer_filter", "Color filter of the trainers", "In battle. The filters with a shine or edges only change the colors here.", Kind::Choice { default: 0, names: &FILTERS }),
    setting(LOOK, "Environment", "graphics.environment_filter", "Color filter of the environment", "In battle: the ground, the sky and the platforms. The filters with a shine or edges only change the colors here.", Kind::Choice { default: 0, names: &FILTERS }),
    setting(LOOK, "Map", "graphics.map_filter", "Color filter of the map", "In the overworld: the map and the buildings. The filters with a shine or edges only change the colors here.", Kind::Choice { default: 0, names: &FILTERS }),
    setting(LOOK, "Characters", "graphics.character_filter", "Color filter of the characters", "In the overworld: the player and the characters. The filters with a shine or edges only change the colors here.", Kind::Choice { default: 0, names: &FILTERS }),
    setting(LOOK, "Outlines", "graphics.outline_width", "Width of the outlines", "1: the width of the game. 0: no outline.", Kind::Decimal { default: 1.0, min: 0.0, max: 10.0, step: 0.1 }),
    setting(LOOK, "Outlines", "graphics.outline_color", "Color of the outlines", "000000: the color of the game.", Kind::Color(0x000000)),
    setting(LOOK, "Lights", "graphics.use_ambient_light", "Freeze the ambient light", "The light that comes from everywhere.", Kind::Switch(false)),
    setting(LOOK, "Lights", "graphics.ambient_color", "Color of the ambient light", "It shows with Freeze the ambient light.", Kind::Color(0xFFFFFF)),
    setting(LOOK, "Lights", "graphics.use_diffuse_light", "Freeze the diffuse light", "The light that comes from one side.", Kind::Switch(false)),
    setting(LOOK, "Lights", "graphics.diffuse_color", "Color of the diffuse light", "It shows with Freeze the diffuse light.", Kind::Color(0xFFFFFF)),
    setting(LOOK, "Sound", "system.no_music_files", "No music from the SD card", "The game does not play the music files of the SD card.", Kind::Switch(false)),
    setting(LOOK, "Sound", "system.music_lock", "Music lock", "The music that plays stays: it does not change in a battle, on another map or at the other places where the game changes it.", Kind::Switch(false)),
    setting(LOOK, "Sound", "system.music_volume", "Music volume", "1: the volume of the game. 0: silent. A value above 1 can distort the sound.", Kind::Decimal { default: 1.0, min: 0.0, max: 2.0, step: 0.1 }),
    setting(LOOK, "Sound", "system.effects_volume", "Sound effects volume", "1: the volume of the game. 0: silent. A value above 1 can distort the sound.", Kind::Decimal { default: 1.0, min: 0.0, max: 2.0, step: 0.1 }),
    setting(LOOK, "Sound", "system.cries_volume", "Pokemon cries volume", "1: the volume of the game. 0: silent. A value above 1 can distort the sound.", Kind::Decimal { default: 1.0, min: 0.0, max: 2.0, step: 0.1 }),
    setting(PLUGIN, "On-screen info", "system.performance", "Speed and memory on the screen", "Shows the frames each second and the free memory at the bottom of the top screen.", Kind::Switch(false)),
    setting(PLUGIN, "On-screen info", "system.flag_watcher", "Flag watcher", "Shows the event flags and the script variables that change, at the top-left of the top screen.", Kind::Switch(false)),
    setting(PLUGIN, "On-screen info", "system.script_log", "Script log", "Shows the scripts that start, with their number and their zone, at the top-right of the top screen.", Kind::Switch(false)),
    setting(PLUGIN, "On-screen info", "system.tile_info", "Tile info", "Shows the zone, the tile, the event and the weather under the player, at the bottom-left of the top screen.", Kind::Switch(false)),
    setting(PLUGIN, "Diagnostics", "system.black_box", "Black box", "A tool to find a crash: while the menu of the plugin is open, it writes what the plugin draws in frame_trace.txt on the SD card. Send this file after a crash. The game can stutter.", Kind::Switch(false)),
    setting(PLUGIN, "Diagnostics", "system.crash_report", "Crash report", "Keeps the last scripts, the zone and the process in the file crash_report.txt on the SD card, to read after a crash or a freeze.", Kind::Switch(false)),
    setting(PLUGIN, "Diagnostics", "system.change_message", "Message after a change", "The game shows what it read again from Gen6 Studio.", Kind::Switch(false)),
];

/// The file on the SD card.
pub const PATH: &str = "features.ini";
const SECTION: &str = "[features]";

/// The settings that the file changes, by their key.
pub type Choices = BTreeMap<String, Value>;

pub fn find(key: &str) -> Option<&'static Setting> {
    SETTINGS.iter().find(|setting| setting.key == key)
}

/// Reads the lines `key = value` of the section `[features]`. A line of an unknown key, with a wrong value or with the value of the
/// plugin is left out. Gives also the number of lines that are unknown or wrong.
pub fn parse(text: &str) -> (Choices, usize) {
    let mut choices = Choices::new();
    let (mut inside, mut wrong) = (false, 0);
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line.eq_ignore_ascii_case(SECTION);
        } else if inside && !line.is_empty() && !line.starts_with(';') && !line.starts_with('#') {
            let read = line.split_once('=').and_then(|(key, value)| {
                let setting = find(&key.trim().to_ascii_lowercase())?;
                Some((setting, setting.kind.parse(value)?))
            });
            match read {
                Some((setting, value)) if value != setting.kind.default_value() => {
                    choices.insert(setting.key.to_string(), value);
                }
                Some(_) => {}
                None => wrong += 1,
            }
        }
    }
    (choices, wrong)
}

/// The text of the file.
pub fn format(choices: &Choices) -> String {
    let mut text = format!("; The settings of the plugin that Gen6 Studio changes. 1 = on, 0 = off.\n{SECTION}\n");
    for (key, value) in choices {
        text.push_str(&std::format!("{key} = {}\n", value.text()));
    }
    text
}

#[cfg(test)]
mod test {
    use super::*;

    /// A group of a tab is one run of lines: a line of another group in the middle would make the page draw the group two times.
    #[test]
    fn every_group_is_in_one_run() {
        let mut seen: Vec<(usize, &str)> = Vec::new();
        let mut last: Option<(usize, &str)> = None;
        for setting in SETTINGS.iter() {
            let now = (setting.tab, setting.group);
            if last != Some(now) {
                assert!(!seen.contains(&now), "the group {:?} of the tab {} is cut in two at {}", now.1, now.0, setting.key);
                seen.push(now);
                last = Some(now);
            }
        }
    }

    #[test]
    fn the_file_is_read_back() {
        let choices: Choices = [
            ("battle.hp_gradient".to_string(), Value::Switch(true)),
            ("flight.speed".to_string(), Value::Decimal(1.5)),
            ("graphics.outline_color".to_string(), Value::Color(0x00FF80)),
            ("title.top_video".to_string(), Value::Whole(2)),
        ]
        .into();
        assert_eq!(parse(&format(&choices)), (choices, 0));
        // Unknown keys and wrong values are counted; the values of the plugin are left out.
        let (read, wrong) = parse("[other]\na = 1\n[Features]\n; x = 1\nunknown = 1\ntime.hour = 99\ntime.minute = 0\n Time.Enabled = On \n");
        assert_eq!((read.len(), wrong), (1, 2));
        assert_eq!(read["time.enabled"], Value::Switch(true));
    }

    #[test]
    fn each_setting_has_its_own_key_and_a_right_value() {
        let mut keys: Vec<&str> = SETTINGS.iter().map(|setting| setting.key).collect();
        let count = keys.len();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), count);
        // The list of the plugin has 8 KB of texts and 256 values at most.
        assert!(count <= 256);
        for setting in SETTINGS {
            assert!(setting.tab < TABS.len() || setting.tab == TITLE_PAGE, "{}", setting.key);
            assert_eq!(setting.tab == TITLE_PAGE, setting.key.starts_with(TITLE_KEYS), "{}", setting.key);
            if setting.tab != TITLE_PAGE && !PARTS[setting.tab].is_empty() {
                assert!(PARTS[setting.tab].iter().any(|(_, groups)| groups.contains(&setting.group)), "{}: no part has its group", setting.key);
            }
            let value = setting.kind.default_value();
            assert_eq!(setting.kind.parse(&value.text()), Some(value), "{}", setting.key);
        }
        // A file with every setting changed still fits in the buffer of the plugin.
        let longest: usize = SETTINGS.iter().map(|setting| setting.key.len() + 12).sum();
        assert!(longest < 8192, "{longest} bytes");
        // Every feature is off, or the value of the game.
        assert!(matches!(find("battle.hp_gradient").unwrap().kind, Kind::Switch(false)));
        assert!(matches!(find("graphics.use_ambient_light").unwrap().kind, Kind::Switch(false)));
    }

    /// With `GEN6_PLUGIN` (the folder of the plugin): the plugin knows every key of the page, and the page every key of the plugin.
    #[test]
    fn the_plugin_knows_the_same_settings() {
        let Ok(plugin) = std::env::var("GEN6_PLUGIN") else { return };
        let source = std::fs::read_to_string(std::path::Path::new(&plugin).join("lib/src/studio/features.cc")).unwrap();
        let keys_after = |mark: &str| source.split(mark).skip(1).filter_map(|part| part.split('"').next()).map(str::to_string).collect::<Vec<_>>();
        let mut theirs = keys_after("GEN6_FEATURE(\"");
        theirs.extend(keys_after("ApplyCheatCode(line(\""));
        let mut ours: Vec<String> = SETTINGS.iter().map(|setting| setting.key.to_string()).collect();
        theirs.sort_unstable();
        ours.sort_unstable();
        assert_eq!(ours, theirs);
    }
}
