// Generated from the tables of X and Y (version 1.5): do not edit by hand.

use crate::{Encounter, Gift};

/// The names of the static encounters of X and Y, in the order of the table.
pub const ENCOUNTER_NAMES: [&str; 13] = [
    "Snorlax",
    "Yveltal",
    "Xerneas",
    "Yveltal (2)",
    "Scatterbug",
    "Pidgey",
    "Articuno",
    "Zapdos",
    "Moltres",
    "Zygarde",
    "Abomasnow",
    "Mewtwo",
    "Xerneas (2)",
];

pub const ENCOUNTERS: [Encounter; 13] = [
    Encounter { species: 143, form: 0, level: 15, item: 158, shiny: 2, gender: 0, ability: 0, kind: 1, background: 0, ground: 0, animation: 63 },
    Encounter { species: 717, form: 0, level: 50, item: 65535, shiny: 2, gender: 0, ability: 1, kind: 3, background: 39, ground: 39, animation: 60 },
    Encounter { species: 716, form: 0, level: 50, item: 65535, shiny: 2, gender: 0, ability: 1, kind: 3, background: 38, ground: 38, animation: 23 },
    Encounter { species: 717, form: 0, level: 50, item: 65535, shiny: 2, gender: 0, ability: 1, kind: 3, background: 39, ground: 39, animation: 24 },
    Encounter { species: 664, form: 0, level: 2, item: 65535, shiny: 2, gender: 0, ability: 1, kind: 0, background: 0, ground: 0, animation: 0 },
    Encounter { species: 16, form: 0, level: 3, item: 65535, shiny: 2, gender: 0, ability: 1, kind: 0, background: 0, ground: 0, animation: 1 },
    Encounter { species: 144, form: 0, level: 70, item: 65535, shiny: 2, gender: 0, ability: 1, kind: 2, background: 0, ground: 0, animation: 26 },
    Encounter { species: 145, form: 0, level: 70, item: 65535, shiny: 2, gender: 0, ability: 1, kind: 2, background: 0, ground: 0, animation: 26 },
    Encounter { species: 146, form: 0, level: 70, item: 65535, shiny: 2, gender: 0, ability: 1, kind: 2, background: 0, ground: 0, animation: 26 },
    Encounter { species: 718, form: 0, level: 70, item: 65535, shiny: 2, gender: 0, ability: 1, kind: 2, background: 0, ground: 0, animation: 25 },
    Encounter { species: 460, form: 0, level: 45, item: 65535, shiny: 2, gender: 0, ability: 1, kind: 1, background: 0, ground: 0, animation: 6 },
    Encounter { species: 150, form: 0, level: 70, item: 65535, shiny: 2, gender: 0, ability: 1, kind: 2, background: 0, ground: 0, animation: 26 },
    Encounter { species: 716, form: 0, level: 50, item: 65535, shiny: 2, gender: 0, ability: 1, kind: 3, background: 38, ground: 38, animation: 59 },
];

/// The gift Pokémon of X and Y. The Egg, the move and the contest stats do not exist in these games.
pub const GIFTS: [Gift; 19] = [
    Gift { species: 650, form: 0, level: 5, shiny: 0, ability: -1, nature: -1, item: -1, gender: 0, egg_place: 65535, move_id: 0, iv: [-1, -1, -1, -1, -1, -1], contest: [0, 0, 0, 0, 0, 0] },
    Gift { species: 653, form: 0, level: 5, shiny: 0, ability: -1, nature: -1, item: -1, gender: 0, egg_place: 65535, move_id: 0, iv: [-1, -1, -1, -1, -1, -1], contest: [0, 0, 0, 0, 0, 0] },
    Gift { species: 656, form: 0, level: 5, shiny: 0, ability: -1, nature: -1, item: -1, gender: 0, egg_place: 65535, move_id: 0, iv: [-1, -1, -1, -1, -1, -1], contest: [0, 0, 0, 0, 0, 0] },
    Gift { species: 1, form: 0, level: 10, shiny: 0, ability: -1, nature: -1, item: -1, gender: 0, egg_place: 65535, move_id: 0, iv: [-1, -1, -1, -1, -1, -1], contest: [0, 0, 0, 0, 0, 0] },
    Gift { species: 4, form: 0, level: 10, shiny: 0, ability: -1, nature: -1, item: -1, gender: 0, egg_place: 65535, move_id: 0, iv: [-1, -1, -1, -1, -1, -1], contest: [0, 0, 0, 0, 0, 0] },
    Gift { species: 7, form: 0, level: 10, shiny: 0, ability: -1, nature: -1, item: -1, gender: 0, egg_place: 65535, move_id: 0, iv: [-1, -1, -1, -1, -1, -1], contest: [0, 0, 0, 0, 0, 0] },
    Gift { species: 345, form: 0, level: 20, shiny: 0, ability: -1, nature: -1, item: -1, gender: 0, egg_place: 65535, move_id: 0, iv: [-1, -1, -1, -1, -1, -1], contest: [0, 0, 0, 0, 0, 0] },
    Gift { species: 347, form: 0, level: 20, shiny: 0, ability: -1, nature: -1, item: -1, gender: 0, egg_place: 65535, move_id: 0, iv: [-1, -1, -1, -1, -1, -1], contest: [0, 0, 0, 0, 0, 0] },
    Gift { species: 138, form: 0, level: 20, shiny: 0, ability: -1, nature: -1, item: -1, gender: 0, egg_place: 65535, move_id: 0, iv: [-1, -1, -1, -1, -1, -1], contest: [0, 0, 0, 0, 0, 0] },
    Gift { species: 140, form: 0, level: 20, shiny: 0, ability: -1, nature: -1, item: -1, gender: 0, egg_place: 65535, move_id: 0, iv: [-1, -1, -1, -1, -1, -1], contest: [0, 0, 0, 0, 0, 0] },
    Gift { species: 142, form: 0, level: 20, shiny: 0, ability: -1, nature: -1, item: -1, gender: 0, egg_place: 65535, move_id: 0, iv: [-1, -1, -1, -1, -1, -1], contest: [0, 0, 0, 0, 0, 0] },
    Gift { species: 410, form: 0, level: 20, shiny: 0, ability: -1, nature: -1, item: -1, gender: 0, egg_place: 65535, move_id: 0, iv: [-1, -1, -1, -1, -1, -1], contest: [0, 0, 0, 0, 0, 0] },
    Gift { species: 408, form: 0, level: 20, shiny: 0, ability: -1, nature: -1, item: -1, gender: 0, egg_place: 65535, move_id: 0, iv: [-1, -1, -1, -1, -1, -1], contest: [0, 0, 0, 0, 0, 0] },
    Gift { species: 564, form: 0, level: 20, shiny: 0, ability: -1, nature: -1, item: -1, gender: 0, egg_place: 65535, move_id: 0, iv: [-1, -1, -1, -1, -1, -1], contest: [0, 0, 0, 0, 0, 0] },
    Gift { species: 566, form: 0, level: 20, shiny: 0, ability: -1, nature: -1, item: -1, gender: 0, egg_place: 65535, move_id: 0, iv: [-1, -1, -1, -1, -1, -1], contest: [0, 0, 0, 0, 0, 0] },
    Gift { species: 131, form: 0, level: 30, shiny: 0, ability: 0, nature: 6, item: -1, gender: 0, egg_place: 65535, move_id: 0, iv: [31, 20, 20, 20, 20, 20], contest: [0, 0, 0, 0, 0, 0] },
    Gift { species: 448, form: 0, level: 32, shiny: 2, ability: 0, nature: 11, item: 673, gender: 1, egg_place: 65535, move_id: 0, iv: [6, 25, 16, 25, 19, 31], contest: [0, 0, 0, 0, 0, 0] },
    Gift { species: 696, form: 0, level: 20, shiny: 0, ability: -1, nature: -1, item: -1, gender: 0, egg_place: 65535, move_id: 0, iv: [-1, -1, -1, -1, -1, -1], contest: [0, 0, 0, 0, 0, 0] },
    Gift { species: 698, form: 0, level: 20, shiny: 0, ability: -1, nature: -1, item: -1, gender: 0, egg_place: 65535, move_id: 0, iv: [-1, -1, -1, -1, -1, -1], contest: [0, 0, 0, 0, 0, 0] },
];
