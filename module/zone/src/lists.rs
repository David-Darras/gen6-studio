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

//! The names of the values of the settings of a map, in the order of their numbers.

pub const WEATHERS: [&str; 10] = ["Sunny", "Rain", "Thunderstorm", "Fog", "Volcanic ash", "Sandstorm", "Clouds", "Downpour", "Harsh sunlight", "None"];

/// The window that shows the name of the place when the player comes in.
pub const NAME_WINDOWS: [&str; 3] = ["No window", "Usual window", "Secret Base window"];

/// How the screen fades when the player goes through a door or an exit: the value, its name and what it does. The game looks at
/// the value of the two maps. It has no fade for the value 0, so the list starts at 1.
pub const MAP_CHANGES: [(i64, &str, &str); 6] = [
    (1, "Outdoors", "For towns and routes. Between two of these maps, the screen swipes the way that the player looks."),
    (2, "Cave or closed place", "For caves and closed places (Mauville City too). From outside, a circle closes. Back outside, a circle opens."),
    (3, "Building", "For Pokémon Centers, shops and houses. A Poké Ball shape shows on the way in from outside and on the way back."),
    (4, "Building (diamond shape)", "No map of the game uses it. Like a building, with a diamond in place of the Poké Ball."),
    (5, "Gate", "No map of the game uses it. From outside and back, the screen swipes the way that the player looks."),
    (6, "Circle, then white", "No map of the game uses it. From outside, a circle closes. On the way out, the screen goes through white."),
];

pub const BATTLE_BACKGROUNDS: [&str; 93] = [
    "None", "Grassland", "Dark room (factory)", "Cave", "Forest", "Beach", "Mountain", "Room", "City", "Town", "Palace (X and Y)", "Link Battle",
    "Pond or river", "Sea", "Snow cave (X and Y)", "Reflection Cave (X and Y)", "Gym: Rock", "Gym: Fighting", "Gym: Electric", "Gym: Fire",
    "Gym: Normal", "Gym: Flying", "Gym: Psychic", "Gym: Water", "Elite Four: Dark", "Elite Four: Ice", "Elite Four: Ghost", "Elite Four: Dragon",
    "Champion", "Dark room", "World Championships", "World Championships final", "Gym Leader: Rock", "Gym Leader: Fighting",
    "Gym Leader: Electric", "Gym Leader: Fire", "Gym Leader: Normal", "Gym Leader: Flying", "Gym Leader: Psychic", "Gym Leader: Water",
    "Sky Battle", "Water in a cave", "Grey", "Desert", "Volcanic ground", "City beach", "Shallows", "Shallows with mangroves", "Seabed",
    "Rocky cave", "Waterfall in a cave", "Seabed cave", "Waterfall", "Sea cave on the seabed", "Cycling Road", "Ship", "Cemetery", "Sky Pillar",
    "Legend: Groudon", "Legend: Kyogre", "Legend: Rayquaza", "Legendary Pokémon", "Contest hall A: Cool", "Contest hall A: Beauty",
    "Contest hall A: Cute", "Contest hall A: Clever", "Contest hall A: Tough", "Contest hall B: Cool", "Contest hall B: Beauty",
    "Contest hall B: Cute", "Contest hall B: Clever", "Contest hall B: Tough", "Contest hall C: Cool", "Contest hall C: Beauty",
    "Contest hall C: Cute", "Contest hall C: Clever", "Contest hall C: Tough", "Contest hall D: Cool", "Contest hall D: Beauty",
    "Contest hall D: Cute", "Contest hall D: Clever", "Contest hall D: Tough", "Contest opening", "Contest ending", "Team Aqua leader",
    "Team Magma leader", "Top of Sky Pillar", "Legend: Deoxys", "Volcano", "Wally", "Last battle", "Sea cave", "Abandoned ship",
];

/// The musics that the user added in the page Music: the value in the settings of a map, and its name.
pub fn added_musics(sd: &gen6_core::SdCard) -> Vec<(i64, String)> {
    gen6_music::custom::list(sd).into_iter().map(|m| (i64::from(gen6_music::custom::id(m.number)), format!("{} (yours)", m.name))).collect()
}

/// The musics of the game: the value in the settings of a map, and its name. `dump` is the folder of the files of the game.
pub fn musics(dump: Option<&std::path::Path>) -> Vec<(i64, String)> {
    if gen6_core::game::Game::current().is_x_y() {
        let sound = dump.map(|folder| folder.join("sound")).unwrap_or_default();
        return gen6_music::xy::map_musics(&sound).into_iter().map(|(id, name)| (i64::from(id), gen6_ui::picker::numbered((id & 0xFFFF) as usize, 0xFFFF, &name))).collect();
    }
    let mut found: Vec<(i64, String)> = gen6_music::ids::STREAMS
        .iter()
        .filter(|(_, id)| id >> 16 == gen6_music::ids::GROUP_MUSIC)
        .map(|&(_, id)| {
            let number = (id & 0xFFFF) as usize;
            let name = gen6_music::names::MUSIC_NAMES.get(number).filter(|name| !name.is_empty()).copied().unwrap_or("Music");
            (i64::from(id), gen6_ui::picker::numbered(number, 0xFFFF, name))
        })
        .collect();
    found.sort_unstable();
    found
}
