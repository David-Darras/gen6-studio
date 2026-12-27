//! The files of the game that have no signature: their archive and their number tell what they are. Each value is given
//! with what it means: the name of the species, of the move, of the item, the unit of a number.

use super::{Names, Origin, Reader, Value};
use gen6_core::{camera_file::CameraFile, camera_file::TRACK_NAMES, evolution, experience, lz, mega_evolution, trainer};
use gen6_species_base::names::{COLOR, EGG_GROUP, SHAPE};
use gen6_species_base::LEVELING_RATE;
use gen6_encounter::data as wild;
use gen6_zone::data as zone;

/// The number of species of the game: a file after it, in the archives of the species, is the file of a form.
const SPECIES_COUNT: usize = 721;

/// A value with the name that goes with its number.
fn pick(list: &[&str], number: u32) -> String {
    list.get(number as usize).filter(|name| !name.is_empty()).map_or_else(|| number.to_string(), |name| format!("{number} ({name})"))
}

fn flags<'a>(number: u32, names: impl IntoIterator<Item = (u32, &'a str)>) -> String {
    let on: Vec<&str> = names.into_iter().filter(|&(bit, _)| number >> bit & 1 != 0).map(|(_, name)| name).collect();
    if on.is_empty() {
        format!("{number:#x} (none)")
    } else {
        format!("{number:#x} ({})", on.join(", "))
    }
}

fn yes_no(number: u32) -> String {
    match number {
        0 => "0 (no)".into(),
        1 => "1 (yes)".into(),
        _ => number.to_string(),
    }
}

impl Reader<'_> {
    /// A field whose value is written from its number.
    pub(super) fn shown(&mut self, at: usize, width: usize, name: impl Into<String>, kind: &'static str, text: impl FnOnce(u32, &Names) -> String) {
        let Some(number) = self.number(at, width) else { return };
        let value = text(number, self.names);
        self.push(at, width, name, kind, value);
    }

    /// A choice in a list of names.
    fn choice(&mut self, at: usize, width: usize, name: impl Into<String>, list: &[&str]) {
        self.shown(at, width, name, if width == 1 { "u8, choice" } else if width == 2 { "u16, choice" } else { "u32, choice" }, |n, _| pick(list, n));
    }

    /// A number with its unit.
    fn unit(&mut self, at: usize, width: usize, name: impl Into<String>, unit: &str) {
        self.shown(at, width, name, if width == 1 { "u8" } else if width == 2 { "u16" } else { "u32" }, |n, _| format!("{n} {unit}"));
    }

    fn signed(&mut self, at: usize, width: usize, name: impl Into<String>, unit: &str) {
        let Some(raw) = self.number(at, width) else { return };
        let shift = 32 - 8 * width as u32;
        let value = ((raw << shift) as i32) >> shift;
        self.push(at, width, name, if width == 1 { "i8" } else if width == 2 { "i16" } else { "i32" }, format!("{value} {unit}").trim_end().to_string());
    }
}

/// The name of the species of a file of the archives that have one file for each species, then one for each form.
fn of_file(names: &Names, file: usize) -> String {
    if file <= SPECIES_COUNT {
        Names::named(&names.species, file)
    } else {
        format!("file {file} (an alternate form)")
    }
}

/// The values of the species data that need more than a number (the others are in `species_data`).
pub(super) fn species(r: &mut Reader) {
    use Value::*;
    const STATS: [&str; 6] = ["HP", "Attack", "Defense", "Speed", "Special Attack", "Special Defense"];
    for (i, stat) in STATS.iter().enumerate() {
        r.field(i, format!("Base {stat}"), U8);
    }
    r.field(6, "Type 1", Type);
    r.field(7, "Type 2", Type);
    r.field(8, "Catch rate", U8);
    r.shown(10, 2, "Effort values given", "u16, 2 bits for each stat", |n, _| {
        let given: Vec<String> = STATS.iter().enumerate().filter(|(i, _)| n >> (2 * i) & 3 != 0).map(|(i, stat)| format!("{} {stat}", n >> (2 * i) & 3)).collect();
        format!("{n:#x} ({})", if given.is_empty() { "none".to_string() } else { given.join(", ") })
    });
    r.field(12, "Held item (50 %)", Item);
    r.field(14, "Held item (5 %)", Item);
    r.shown(18, 1, "Gender ratio", "u8", |n, _| match n {
        0 => "0 (male only)".into(),
        254 => "254 (female only)".into(),
        255 => "255 (no gender)".into(),
        _ => format!("{n} ({:.1} % female)", f64::from(n + 1) * 100.0 / 256.0),
    });
    r.shown(19, 1, "Egg cycles", "u8", |n, _| format!("{n} cycles"));
    r.field(20, "Base friendship", U8);
    r.choice(21, 1, "Leveling rate", &LEVELING_RATE);
    r.choice(22, 1, "Egg group 1", &EGG_GROUP);
    r.choice(23, 1, "Egg group 2", &EGG_GROUP);
    for (at, name) in [(24, "Ability 1"), (25, "Ability 2"), (26, "Hidden ability")] {
        r.field(at, name, Ability);
    }
    r.field(28, "File of the first alternate form", U16);
    r.field(30, "Model of the first alternate form", U16);
    r.unit(32, 1, "Number of forms", "forms");
    r.shown(33, 1, "Pokédex color", "u8, choice", |n, _| pick(&COLOR, n));
    r.unit(34, 2, "Base experience", "points");
    r.shown(36, 2, "Height", "u16", |n, _| format!("{n} cm ({:.2} m)", f64::from(n) / 100.0));
    r.shown(38, 2, "Weight", "u16", |n, _| format!("{n} hg ({:.1} kg)", f64::from(n) / 10.0));
    for k in 0..4 {
        r.shown(40 + 4 * k, 4, format!("TMs and HMs, bits {} to {}", 32 * k, 32 * k + 31), "u32, one bit for each machine", |n, names| {
            let moves = gen6_species::game_machine_moves();
            let on: Vec<String> = (0..32).filter(|bit| n >> bit & 1 != 0 && 32 * k + bit < gen6_species::MACHINE_COUNT).map(|bit| 32 * k + bit).map(|at| format!("{} {}", gen6_species::machine_name(at), Names::plain(&names.moves, usize::from(moves[at])))).collect();
            format!("{n:#010x} ({} learned) {}", on.len(), on.join(", "))
        });
        if gen6_core::game::Game::current().is_x_y() {
            continue;
        }
        r.shown(64 + 4 * k, 4, format!("Battle Point tutor {}", k + 1), "u32, one bit for each move", |n, names| {
            let moves = gen6_species::BP_TUTORS[k];
            let on: Vec<&str> = moves.iter().enumerate().filter(|(bit, _)| n >> bit & 1 != 0).map(|(_, &id)| Names::plain(&names.moves, usize::from(id))).collect();
            format!("{n:#010x} ({} learned) {}", on.len(), on.join(", "))
        });
    }
    const SPECIAL: [&str; 7] = ["Grass Pledge", "Fire Pledge", "Water Pledge", "Frenzy Plant", "Blast Burn", "Hydro Cannon", "Draco Meteor"];
    r.shown(56, 4, "Special tutor moves", "u32, one bit for each move", |n, _| flags(n, (0..7).map(|i| (i, SPECIAL[i as usize]))));
}

fn evolutions(r: &mut Reader) {
    use evolution::Argument;
    for k in 0..evolution::SLOTS {
        let at = 6 * k;
        let method = r.number(at, 2).unwrap_or(0) as u16;
        r.shown(at, 2, format!("Evolution {}: method", k + 1), "u16, choice", |_, _| if method == 0 { "0 (none)".into() } else { format!("{method} ({})", evolution::method_name(method)) });
        let name = format!("Evolution {}: argument", k + 1);
        match evolution::argument_of(method) {
            Argument::None => r.field(at + 2, name, Value::U16),
            Argument::Level => r.shown(at + 2, 2, name, "u16, level", |n, _| format!("level {n}")),
            Argument::Item => r.field(at + 2, name, Value::Item),
            Argument::Move => r.field(at + 2, name, Value::Move),
            Argument::Species => r.field(at + 2, name, Value::Species),
            Argument::Type => r.shown(at + 2, 2, name, "u16, type", |n, _| super::type_name(n)),
            Argument::Beauty => r.shown(at + 2, 2, name, "u16", |n, _| format!("{n} Beauty")),
        }
        r.field(at + 4, format!("Evolution {}: becomes", k + 1), Value::Species);
    }
}

fn mega(r: &mut Reader) {
    for k in 0..mega_evolution::MAX_ENTRIES {
        let at = k * mega_evolution::ENTRY_SIZE;
        r.shown(at, 2, format!("Mega Evolution {}: form", k + 1), "u16", |n, _| if n == 0 { "0 (unused)".into() } else { format!("form {n}") });
        r.choice(at + 2, 2, format!("Mega Evolution {}: method", k + 1), &["None", "Held item", "Known move"]);
        let name = format!("Mega Evolution {}: argument", k + 1);
        match r.number(at + 2, 2) {
            Some(1) => r.field(at + 4, name, Value::Item),
            Some(2) => r.field(at + 4, name, Value::Move),
            _ => r.field(at + 4, name, Value::U16),
        }
        r.field(at + 6, format!("Mega Evolution {}: not used", k + 1), Value::U16);
    }
}

fn trainer_data(r: &mut Reader) {
    // X and Y: the class has one byte, and the values after it come sooner.
    if gen6_core::game::Game::current().is_x_y() {
        r.choice(0, 1, "Content of the team", &["Level moves", "Chosen moves", "Held items", "Held items and chosen moves"]);
        r.shown(1, 1, "Class", "u8, trainer class", |n, names| Names::named(&names.classes, n as usize));
        r.choice(2, 1, "Kind of battle", &trainer::FIGHT_TYPES);
        r.unit(3, 1, "Number of Pokémon", "Pokémon");
        for k in 0..4 {
            r.field(4 + 2 * k, format!("Item {} of the trainer", k + 1), Value::Item);
        }
        r.shown(12, 4, "AI", "u32, bits", |n, _| flags(n, trainer::AI_BITS.iter().map(|&(bit, name, _)| (u32::from(bit), name))));
        r.shown(16, 1, "Heals the Pokémon after the battle", "u8, bit 0", |n, _| yes_no(n & 1));
        r.shown(17, 1, "Prize money", "u8", |n, _| format!("{n} × level of the last Pokémon"));
        r.field(18, "Gift item", Value::Item);
        return;
    }
    r.choice(0, 1, "Content of the team", &["Level moves", "Chosen moves", "Held items", "Held items and chosen moves"]);
    r.shown(2, 2, "Class", "u16, trainer class", |n, names| Names::named(&names.classes, n as usize));
    r.choice(6, 1, "Kind of battle", &trainer::FIGHT_TYPES);
    r.unit(7, 1, "Number of Pokémon", "Pokémon");
    for k in 0..4 {
        r.field(8 + 2 * k, format!("Item {} of the trainer", k + 1), Value::Item);
    }
    r.shown(16, 4, "AI", "u32, bits", |n, _| flags(n, trainer::AI_BITS.iter().map(|&(bit, name, _)| (u32::from(bit), name))));
    r.shown(20, 1, "Heals the Pokémon after the battle", "u8, bit 0", |n, _| yes_no(n & 1));
    r.shown(21, 1, "Prize money", "u8", |n, _| format!("{n} × level of the last Pokémon"));
    r.field(22, "Gift item", Value::Item);
}

fn trainer_class(r: &mut Reader) {
    r.shown(0, 1, "Sequence, gender and plural", "u8, bits", |n, _| {
        format!("sequence {}, {}, {}", n & 0xF, pick(&["male", "female", "no gender"], n >> 4 & 3), if n >> 6 != 0 { "plural" } else { "singular" })
    });
    r.choice(1, 1, "Group", &trainer::GROUPS);
    r.field(2, "Animation of the start of the battle", Value::U8);
    r.shown(3, 1, "3D model of the battle", "u8", |n, _| if n == 255 { "255 (none)".into() } else { n.to_string() });
    r.shown(4, 4, "Picture of the trainer", "u32", |n, _| format!("{n} (files {} to {} of the trainer pictures)", 3 * n, 3 * n + 2));
    r.field(8, "Character model on the map", Value::U32);
    r.field(12, "Music when the trainer sees the player", Value::U32);
}

/// The team of a trainer. `file` is the number of the trainer: the data of the trainer tells what each Pokémon holds.
fn team(r: &mut Reader, file: usize) -> bool {
    let Some(&(content, count)) = r.names.teams.get(file) else { return false };
    let size = match content {
        0 => 8,
        1 => 16,
        2 => 10,
        3 => 18,
        _ => return false,
    };
    if count == 0 || r.data.len() < usize::from(count) * size {
        return false;
    }
    for i in 0..usize::from(count) {
        let at = i * size;
        let name = |text: &str| format!("Pokémon {}: {text}", i + 1);
        r.field(at, name("IV value"), Value::U8);
        r.shown(at + 1, 1, name("ability and gender"), "u8, 2 × 4 bits", |n, _| {
            let ability = pick(&["one of the first two", "first ability", "second ability", "hidden ability"], n >> 4);
            format!("ability {ability}, gender {}", pick(&["of the species", "male", "female"], n & 0xF))
        });
        r.unit(at + 2, 2, name("level"), "(level)");
        r.field(at + 4, name("species"), Value::Species);
        r.field(at + 6, name("form"), Value::U16);
        let mut next = at + 8;
        if content >= 2 {
            r.field(next, name("held item"), Value::Item);
            next += 2;
        }
        if content & 1 != 0 {
            for k in 0..4 {
                r.field(next + 2 * k, name(&format!("move {}", k + 1)), Value::Move);
            }
        }
    }
    true
}

fn experience_table(r: &mut Reader) {
    for level in 0..=experience::MAX_LEVEL {
        r.unit(4 * level, 4, format!("Total experience at level {level}"), "points");
    }
}

fn pockets(r: &mut Reader) {
    for item in 0..r.data.len() {
        let name = Names::named(&r.names.items, item);
        r.shown(item, 1, format!("Battle pockets of {name}"), "u8, bits", |n, _| flags(n, gen6_item::pockets::BITS.iter().enumerate().map(|(bit, &(name, _))| (bit as u32, name))));
    }
}

fn eggs(r: &mut Reader) {
    if r.data.len() == 2 {
        r.field(0, "Species that hatches from its Eggs", Value::Species);
    } else {
        for i in 0..r.data.len() / 2 {
            let of = of_file(r.names, i);
            r.field(2 * i, format!("Species of the Eggs of {of}"), Value::Species);
        }
    }
}

fn pokedex(r: &mut Reader, part: usize) -> bool {
    match part {
        0 => {
            for i in 0..r.data.len() / 2 {
                let of = of_file(r.names, i);
                r.shown(2 * i, 2, format!("Next form of {of}"), "u16, place", |n, _| if n == 0 { "0 (none)".into() } else { format!("place {n}") });
            }
        }
        1 => {
            for i in 0..r.data.len() {
                let of = of_file(r.names, i);
                r.choice(i, 1, format!("Shape of {of}"), &SHAPE);
            }
        }
        2 => {
            for i in 0..r.data.len() / 2 {
                let of = of_file(r.names, i);
                r.shown(2 * i, 2, format!("Regional Pokédex number of {of}"), "u16", |n, _| if n == 0 { "0 (not in it)".into() } else { format!("No. {n}") });
            }
        }
        _ => return false,
    }
    true
}

/// The list of the models of the Pokémon (the file 0 of the archive of the models).
fn model_list(r: &mut Reader) -> bool {
    const SPECIES_ENTRIES: usize = 722;
    if r.data.len() < 4 * SPECIES_ENTRIES {
        return false;
    }
    for species in 0..SPECIES_ENTRIES {
        let of = Names::named(&r.names.species, species);
        r.unit(4 * species, 2, format!("{of}: first model"), "(model)");
        r.unit(4 * species + 2, 1, format!("{of}: number of models"), "models");
        r.field(4 * species + 3, format!("{of}: flags"), Value::U8);
    }
    for (slot, at) in (4 * SPECIES_ENTRIES..r.data.len()).step_by(2).enumerate() {
        r.field(at, format!("Model {slot}: flags"), Value::U8);
        r.field(at + 1, format!("Model {slot}: replaced part"), Value::U8);
    }
    true
}

fn dexnav_types(r: &mut Reader) {
    for i in 0..r.data.len() / 4 {
        r.shown(4 * i, 2, format!("Entry {i}: map"), "u16, map", |n, _| format!("map {n}"));
        r.field(4 * i + 2, format!("Entry {i}: type of screen"), Value::U16);
    }
}

fn message_offsets(r: &mut Reader) {
    for i in 0..r.data.len() / 2 {
        let of = Names::named(&r.names.trainers, i);
        r.shown(2 * i, 2, format!("Messages of trainer {of}"), "u16, offset", |n, _| format!("{n} bytes from the start of the list"));
    }
}

fn message_kinds(r: &mut Reader) {
    for i in 0..r.data.len() / 2 {
        r.shown(2 * i, 2, format!("Message {i}"), "u16, kind of message", |n, names| {
            let kind = if n == 0 { "not used".to_string() } else { trainer::MESSAGE_KINDS.get(n as usize - 1).map_or("?".to_string(), |k| (*k).to_string()) };
            let line = names.messages.get(i).map_or("", String::as_str);
            format!("{n} ({kind}) {}", line.replace('\n', " "))
        });
    }
}

/// The settings of a map: 56 bytes.
fn map_settings(r: &mut Reader, base: usize, of: &str) {
    for field in zone::FIELDS {
        let (at, width, shift, bits, signed) = field.place();
        let Some(raw) = r.number(base + at, width) else { continue };
        let part = bits < 8 * width as u32;
        let mut value = i64::from((raw >> shift) & (u32::MAX >> (32 - bits)));
        if signed && value >= 1 << (bits - 1) {
            value -= 1 << bits;
        }
        let words = field.key.replace('_', " ");
        let mut label = words.clone();
        if let Some(first) = label.get_mut(0..1) {
            first.make_ascii_uppercase();
        }
        let shown = match field.key {
            "place_name" => Names::named(&r.names.places, value as usize),
            "fly" | "bicycle" | "bicycle_music" | "running" | "roller_skates" | "escape_rope" | "sky" | "bloom" | "flash" | "reverb" | "dowsing" | "communication" | "stereo_3d" | "idle_motion" | "visible_breath" => yes_no(value as u32),
            _ => value.to_string(),
        };
        let (start, end) = (r.base + base + at, r.base + base + at + width);
        if r.base + base + at + width > r.base + r.data.len() {
            continue;
        }
        // Several settings can share the bytes: one field of the view holds them all.
        match r.out.iter_mut().find(|f| f.start == start) {
            Some(found) => {
                found.name = format!("{of}Several settings");
                found.kind = "bits";
                found.value = format!("{}\n{label}: {shown}", found.value);
            }
            None => {
                let value = if part { format!("{label}: {shown}") } else { shown };
                r.out.push(super::Field { start, end, name: format!("{of}{label}"), kind: if part { "bits" } else if width == 4 { "u32" } else if width == 2 { if signed { "i16" } else { "u16" } } else { "u8" }, value, swatch: None });
            }
        }
    }
}

/// The events of a map: 12 bytes, then the signs, the characters, the warps and the triggers.
fn map_events(r: &mut Reader) -> bool {
    if r.data.len() < 12 {
        return false;
    }
    let counts = [4, 5, 6, 7].map(|at| usize::from(r.data[at]));
    if 12 + 20 * counts[0] + 48 * counts[1] + 24 * counts[2] + 24 * counts[3] > r.data.len() {
        return false;
    }
    r.unit(0, 4, "Size of the events", "bytes");
    for (i, kind) in ["signs", "characters", "warps", "triggers"].iter().enumerate() {
        r.unit(4 + i, 1, format!("Number of {kind}"), kind);
    }
    let mut at = 12;
    for i in 0..counts[0] {
        let name = |text: &str| format!("Sign {}: {text}", i + 1);
        r.field(at, name("number"), Value::U16);
        r.field(at + 2, name("kind"), Value::U16);
        r.field(at + 4, name("facing"), Value::U8);
        r.signed(at + 8, 2, name("tile x"), "");
        r.signed(at + 10, 2, name("tile z"), "");
        r.unit(at + 12, 2, name("width"), "tiles");
        r.unit(at + 14, 2, name("depth"), "tiles");
        r.signed(at + 16, 4, name("height"), "");
        at += 20;
    }
    for i in 0..counts[1] {
        let name = |text: &str| format!("Character {}: {text}", i + 1);
        for (offset, text) in [(0, "number on the map"), (2, "model"), (4, "movement"), (6, "interaction"), (8, "flag that hides it"), (10, "script")] {
            r.field(at + offset, name(text), Value::U16);
        }
        r.field(at + 12, name("facing"), Value::U8);
        for k in 0..3 {
            r.field(at + 14 + 2 * k, name(&format!("parameter {}", k + 1)), Value::U16);
        }
        for k in 0..4 {
            r.signed(at + 20 + 2 * k, 2, name(&format!("trigger area {}", k + 1)), "");
        }
        for k in 0..3 {
            r.field(at + 28 + 2 * k, name(&format!("map {}", k + 1)), Value::U16);
        }
        r.field(at + 34, name("alias"), Value::U16);
        r.field(at + 36, name("kind of position"), Value::U32);
        r.unit(at + 40, 2, name("tile x"), "(tile)");
        r.unit(at + 42, 2, name("tile z"), "(tile)");
        r.float(at + 44, name("height"));
        at += 48;
    }
    for i in 0..counts[2] {
        let name = |text: &str| format!("Warp {}: {text}", i + 1);
        r.shown(at, 2, name("goes to the map"), "u16, map", |n, _| format!("map {n}"));
        r.field(at + 2, name("exit"), Value::U16);
        r.field(at + 4, name("facing"), Value::U8);
        r.field(at + 5, name("kind"), Value::U8);
        for (offset, axis) in [(8, "x"), (10, "y"), (12, "z")] {
            r.signed(at + offset, 2, name(axis), "units (18 for a tile)");
        }
        r.unit(at + 14, 2, name("width"), "tiles");
        r.unit(at + 16, 2, name("depth"), "tiles");
        at += 24;
    }
    for i in 0..counts[3] {
        let name = |text: &str| format!("Trigger {}: {text}", i + 1);
        for (offset, text) in [(0, "script"), (2, "parameter"), (4, "variable"), (6, "kind of check")] {
            r.field(at + offset, name(text), Value::U16);
        }
        r.unit(at + 12, 2, name("tile x"), "(tile)");
        r.unit(at + 14, 2, name("tile z"), "(tile)");
        r.unit(at + 16, 2, name("width"), "tiles");
        r.unit(at + 18, 2, name("depth"), "tiles");
        r.signed(at + 20, 2, name("height"), "");
        at += 24;
    }
    true
}

/// The wild Pokémon of a map.
fn wild_pokemon(r: &mut Reader) -> bool {
    let x_y = r.data.len() == wild::PART_SIZE_X_Y;
    let (rates, slots, methods) = if x_y { (wild::RATE_COUNT_X_Y, wild::SLOT_COUNT_X_Y, wild::METHODS_X_Y) } else { (wild::RATE_COUNT, wild::SLOT_COUNT, wild::METHODS) };
    if r.data.len() < rates + 4 * slots {
        return false;
    }
    for method in methods {
        r.shown(method.rate_at, 1, format!("{}: rate", method.name), "u8", |n, _| match method.rate_kind() {
            wild::RateKind::Chance => format!("{n} % at each step"),
            wild::RateKind::Table(names) => format!("{n} ({})", if n == 0 { "none" } else { names.get(n as usize - 1).copied().unwrap_or("?") }),
        });
        for place in 0..method.count {
            let at = rates + 4 * (method.first + place);
            let name = |text: &str| format!("{} {}: {text}", method.name, place + 1);
            r.shown(at, 2, name("species and form"), "u16, 11 + 5 bits", |n, names| {
                let species = Names::named(&names.species, (n & 0x7FF) as usize);
                if n >> 11 == 0 { species } else { format!("{species}, form {}", n >> 11) }
            });
            r.shown(at + 2, 1, name("lowest level"), "u8", |n, _| format!("level {n}"));
            r.shown(at + 3, 1, name("highest level"), "u8", |n, _| format!("level {n}"));
        }
    }
    true
}

/// A script of the game (AMX).
pub(super) fn script(r: &mut Reader) -> bool {
    if r.data.len() < 56 || r.data[4..6] != [0xE0, 0xF1] {
        return false;
    }
    r.unit(0, 4, "Size of the script", "bytes");
    r.shown(4, 2, "Magic number", "u16", |n, _| format!("{n:#06x} (script of 32 bits)"));
    r.field(6, "File version", Value::U8);
    r.field(7, "Virtual machine version", Value::U8);
    r.shown(8, 2, "Flags", "u16, bits", |n, _| format!("{n:#06x}"));
    r.unit(10, 2, "Size of a table entry", "bytes");
    for (at, name) in [(12, "Offset of the code"), (16, "Offset of the data"), (20, "End of the data"), (24, "End of the stack"), (28, "Entry point"), (32, "Offset of the public functions"), (36, "Offset of the native functions"), (40, "Offset of the libraries"), (44, "Offset of the public variables"), (48, "Offset of the public tags"), (52, "Offset of the name table")] {
        r.shown(at, 4, name, "u32, offset", |n, _| format!("{n} ({n:#x})"));
    }
    r.block(56, r.data.len() - 56, "Tables, code and data", "The tables of the functions, then the code and the data, packed");
    true
}

/// The header that the files of the sound and of the fonts share.
pub(super) fn console_file(r: &mut Reader) -> bool {
    if !matches!(r.data.get(..4), Some(b"CSAR" | b"CSEQ" | b"CWAR" | b"CBNK" | b"CSTM" | b"CWAV" | b"CFNT")) {
        return false;
    }
    r.text(0, 4, "Signature");
    r.shown(4, 2, "Byte order mark", "u16", |n, _| format!("{n:#06x} ({})", if n == 0xFEFF { "little-endian" } else { "big-endian" }));
    r.unit(6, 2, "Size of the header", "bytes");
    r.shown(8, 4, "Version", "u32", |n, _| format!("{n:#010x}"));
    r.unit(12, 4, "Size of the file", "bytes");
    r.unit(16, 4, "Number of blocks", "blocks");
    true
}

/// A camera animation of the battles: the numbers that the animation moves. True when the bytes are one.
fn camera(r: &mut Reader) -> bool {
    let Some(file) = CameraFile::parse(r.data.to_vec()) else { return false };
    super::cgfx(r);

    for (at, name, axes) in [(file.start_position, "Start position", 3), (file.start_target, "Start target", 3)] {
        for k in 0..axes {
            r.float(at + 4 * k, format!("{name} {}", ["x", "y", "z"][k]));
        }
    }
    r.float(file.start_angle, "Start angle (radians)");
    for track in &file.tracks {
        let name = TRACK_NAMES.get(track.number).copied().unwrap_or("Number");
        if let Some(at) = track.fixed {
            r.float(at, format!("{name}: fixed value"));
        }
        for (i, &at) in track.keys.iter().enumerate() {
            for (k, part) in ["frame", "value", "slope before", "slope after"].iter().enumerate() {
                r.float(at + 4 * k, format!("{name}, key {}: {part}", i + 1));
            }
        }
    }
    true
}

/// A choreography of a move or a cutscene: a header, then the steps.
fn choreography(r: &mut Reader, cutscene: bool) -> bool {
    use gen6_choreography::{ParamKind, FILE_HEADER, STEP_HEADER};
    let parsed = if cutscene { gen6_choreography::parse_cutscene(r.data) } else { gen6_choreography::MoveChoreography::parse(r.data) };
    let Ok(file) = parsed else { return false };
    let kinds = gen6_choreography::kinds_of(cutscene);
    r.block(0, 12, "Header", "Not read by Gen6 Studio");
    r.shown(12, 4, "Last frame", "i32", |n, _| format!("frame {n}"));
    let choice = |list: &str, value: u32| {
        let name = gen6_choreography::ENUMS.iter().find(|(name, _)| *name == list).and_then(|(_, values)| values.iter().find(|(_, v)| *v as u32 == value));
        name.map_or_else(|| value.to_string(), |(name, _)| format!("{value} ({name})"))
    };
    let mut at = FILE_HEADER;
    for (i, step) in file.steps.iter().enumerate() {
        let kind = kinds.iter().find(|k| k.number == step.kind);
        let title = kind.map_or("unknown", |k| k.name);
        let name = |text: &str| format!("Step {} ({title}): {text}", i + 1);
        r.signed(at, 4, name("first frame"), "(frame)");
        r.signed(at + 4, 4, name("last frame"), "(frame)");
        r.field(at + 8, name("group of objects"), Value::U16);
        r.shown(at + 10, 2, name("condition"), "u16, choice", |n, _| choice("StepCondition", n));
        r.shown(at + 12, 2, name("type"), "u16, type of step", |n, _| format!("{n} ({title})"));
        let data = at + STEP_HEADER;
        for param in kind.map_or(&[][..], |k| k.params) {
            let (from, label) = (data + param.offset, name(param.name));
            match param.kind {
                ParamKind::Int => r.signed(from, 4, label, ""),
                ParamKind::Bool => r.shown(from, 4, label, "u32, yes or no", |n, _| yes_no(n)),
                ParamKind::Float => r.float(from, label),
                ParamKind::Vec3 => {
                    for (k, axis) in ["x", "y", "z"].iter().enumerate() {
                        r.float(from + 4 * k, format!("{label} {axis}"));
                    }
                }
                ParamKind::Text(size) => r.text(from, size, label),
                ParamKind::Choice(list) => r.shown(from, 4, label, "i32, choice", |n, _| choice(list, n)),
                ParamKind::List(list) => r.shown(from, 4, label, "i32, choice", |n, _| {
                    let found = list.iter().find(|(value, _)| *value as u32 == n);
                    found.map_or_else(|| n.to_string(), |(_, name)| format!("{n} ({name})"))
                }),
                ParamKind::Asset(asset) => r.shown(from, 4, label, "i32, file", |n, _| {
                    let found = (asset == "effect").then(|| gen6_choreography::effect_names().iter().find(|(number, _)| *number as u32 == n)).flatten();
                    found.map_or_else(|| format!("{n} ({asset})"), |(_, file)| format!("{n} ({file})"))
                }),
                ParamKind::Keys5 | ParamKind::Windows6 => r.block(from, param.size, label, format!("{} bytes", param.size)),
            }
        }
        at = data + step.data.len();
    }
    r.shown(at, 4, "End of the steps", "i32", |n, _| format!("{n:#010x}"));
    true
}

/// The blocks of a matrix and the map of each cell.
fn matrix(r: &mut Reader) -> bool {
    let (Some(width), Some(height)) = (r.number(4, 2), r.number(6, 2)) else { return false };
    let (width, height) = (width as usize, height as usize);
    if width == 0 || height == 0 || width * height > 4096 || r.data.len() < 8 + 2 * width * height {
        return false;
    }
    r.shown(0, 4, "Has a map for each cell", "u32", |n, _| yes_no(n));
    r.unit(4, 2, "Width", "blocks");
    r.unit(6, 2, "Height", "blocks");
    for i in 0..width * height {
        r.shown(8 + 2 * i, 2, format!("Block at {}, {}", i % width, i / width), "u16, map block", |n, _| if n == 0xFFFF { "65535 (none)".into() } else { format!("block {n}") });
    }
    let from = 8 + 2 * width * height;
    let cells = width * 4 * height * 4;
    // A world of one map has no grid of maps.
    if r.number(0, 4) != Some(0) && r.data.len() >= from + 2 * cells {
        for i in 0..cells {
            r.shown(from + 2 * i, 2, format!("Map of the cell {}, {}", i % (width * 4), i / (width * 4)), "u16, map", |n, _| if n == 0xFFFF { "65535 (none)".into() } else { format!("map {n}") });
        }
    }
    true
}

/// The name of a part of a bundle that this module knows.
pub fn part_name(archive: usize, parts: usize, part: usize) -> Option<&'static str> {
    let names: &[&str] = match archive {
        13 if parts > 1 => &["Settings", "Events", "Scripts", "Wild Pokémon", "Water"],
        132 => &["Next forms", "Shapes", "Regional numbers"],
        _ => return None,
    };
    names.get(part).copied()
}

/// Describes a file that its archive gives a format to. None when this module does not know the file.
pub(super) fn describe(r: &mut Reader, origin: Origin) -> Option<String> {
    let size = r.data.len();
    let (file, whole) = (origin.file, origin.part.is_none());
    // A compressed file has the fields of a compressed file.
    if lz::is_compressed(r.data) && lz::decompress(r.data).is_ok() {
        return None;
    }
    let format = match (origin.archive, origin.part) {
        (3, None) if camera(r) => "Camera animation".to_string(),
        (8, None) if file == 0 && model_list(r) => "List of the Pokémon models".to_string(),
        (13, Some(0)) if size >= zone::SETTINGS_SIZE => {
            map_settings(r, 0, "");
            "Settings of the map".to_string()
        }
        // The table of all the maps: its number is the number of maps.
        (13, None) if file > 0 && size == file * zone::SETTINGS_SIZE => {
            for map in 0..size / zone::SETTINGS_SIZE {
                map_settings(r, map * zone::SETTINGS_SIZE, &format!("Map {map}: "));
            }
            "Settings of all the maps".to_string()
        }
        (13, Some(1)) if map_events(r) => "Events of the map".to_string(),
        (13, Some(3)) if wild_pokemon(r) => "Wild Pokémon of the map".to_string(),
        (34, None) if choreography(r, false) => "Choreography of a move".to_string(),
        (162, None) if choreography(r, true) => "Cutscene".to_string(),
        (36, None) if size == trainer::data_size() => {
            trainer_data(r);
            format!("Trainer {}", Names::named(&r.names.trainers, file))
        }
        (37, None) if size == trainer::CLASS_SIZE => {
            trainer_class(r);
            format!("Trainer class {}", Names::named(&r.names.classes, file))
        }
        (38, None) if team(r, file) => format!("Team of trainer {}", Names::named(&r.names.trainers, file)),
        // A matrix is a bundle: its part 0 holds the blocks.
        (40, Some(0)) if matrix(r) => "Map matrix".to_string(),
        (132, Some(part)) if file == 1 && pokedex(r, part) => "Pokédex data".to_string(),
        (135, None) if file == 0 => {
            message_offsets(r);
            "Places of the trainer messages".to_string()
        }
        (135, None) if file == 1 => {
            message_kinds(r);
            "Trainer messages".to_string()
        }
        (192, None) if size == evolution::FILE_SIZE => {
            evolutions(r);
            format!("Evolutions of {}", of_file(r.names, file))
        }
        (193, None) if size == mega_evolution::FILE_SIZE => {
            mega(r);
            format!("Mega Evolutions of {}", of_file(r.names, file))
        }
        (194, None) if size == experience::FILE_SIZE => {
            experience_table(r);
            format!("Experience table: {}", LEVELING_RATE.get(file).copied().unwrap_or("?"))
        }
        (196, None) if size >= 2 => {
            eggs(r);
            if size == 2 { format!("Species of the Eggs of {}", of_file(r.names, file)) } else { "Species of the Eggs".to_string() }
        }
        (198, None) if file == 0 => {
            pockets(r);
            "Battle pockets of the items".to_string()
        }
        (262, None) if file == 0 && whole => {
            dexnav_types(r);
            "Screen types of the DexNav".to_string()
        }
        _ => return None,
    };
    Some(format)
}
