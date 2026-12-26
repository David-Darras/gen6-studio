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

//! The data of the Training Battles (the battles of Super Training), read from the archives of the game and written for the SD card.
//!
//! Twelve archives hold the battles. Each file of an archive is one record with a fixed size, and the numbers of the records are the ones that
//! the other archives use (a stage names its bosses, a boss names its AI and its actions, an action names its missile):
//!
//! | Kind          | Archive | Size | What a record is                                                  |
//! |---------------|---------|------|-------------------------------------------------------------------|
//! | Stage         | 117     | 32   | the level, the time, the reward and the bosses of one stage       |
//! | Boss          | 118     | 236  | a boss: its Pokémon, its HP, its weak points, its nodes           |
//! | Minion        | 119     | 216  | a small enemy (the same as a boss, without the last 20 bytes)     |
//! | Boss action   | 120     | 36   | a move of a boss                                                  |
//! | Minion action | 121     | 28   | a move of a minion                                                |
//! | Boss AI       | 122     | 120  | ten rules (a condition and an action) for a boss                  |
//! | Minion AI     | 123     | 120  | ten rules for a minion                                            |
//! | Missile       | 124     | 20   | the shape and the life of a missile                               |
//! | Fire pattern  | 125     | 244  | up to ten bullets that are shot together                          |
//! | Bullet        | 126     | 64   | the speed, the power and the path of a bullet                     |
//! | Goods prizes  | 127     | 80   | ten goods and the rolls that give them                            |
//! | Item prizes   | 128     | 80   | ten items and the rolls that give them                            |
//!
//! A [`Field`] says where a number is in a record. A record that changed goes on the SD card with the bytes of the file of the archive, in
//! `training_battle/<folder>/<file>.bin`. The records have the same size as in the game.

use gen6_core::{Dump, Garc, SdCard};

/// How a number is stored in a record.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    U8,
    U16,
    S16,
    S32,
    U32,
    F32,
}

impl Kind {
    pub fn size(self) -> usize {
        match self {
            Kind::U8 => 1,
            Kind::U16 | Kind::S16 => 2,
            Kind::S32 | Kind::U32 | Kind::F32 => 4,
        }
    }

    /// The smallest and the biggest number that can be stored.
    pub fn range(self) -> (f64, f64) {
        match self {
            Kind::U8 => (0.0, 255.0),
            Kind::U16 => (0.0, 65535.0),
            Kind::S16 => (-32768.0, 32767.0),
            Kind::S32 => (-2147483648.0, 2147483647.0),
            Kind::U32 => (0.0, 4294967295.0),
            Kind::F32 => (-1.0e6, 1.0e6),
        }
    }
}

/// A number in a record.
#[derive(Clone, Debug)]
pub struct Field {
    pub name: String,
    /// The title of the card that has the field.
    pub group: String,
    pub offset: usize,
    pub kind: Kind,
    /// The names of some values (a value that is not here is shown as a number).
    pub choices: &'static [(u16, &'static str)],
    /// What the number is, for the help mark.
    pub note: &'static str,
    /// How the page shows the field.
    pub show: Show,
    /// True when the biggest number of the field (65535 for 16 bits) means that there is nothing: the page shows a "None" box.
    pub none: bool,
}

/// How the page shows a field.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Show {
    Number,
    /// A Pokémon: the list of the species, with the form that the record has.
    Species,
    /// An item of the game.
    Item,
    /// A goods item of Super Training.
    Goods,
    /// Not shown: another field has it.
    Hidden,
}

impl Field {
    fn new(group: &str, name: &str, offset: usize, kind: Kind) -> Field {
        Field { name: name.to_string(), group: group.to_string(), offset, kind, choices: &[], note: "", show: Show::Number, none: false }
    }

    fn choice(mut self, choices: &'static [(u16, &'static str)]) -> Field {
        self.choices = choices;
        self
    }

    fn none(mut self) -> Field {
        self.none = true;
        self
    }

    fn show(mut self, show: Show) -> Field {
        self.show = show;
        self
    }

    /// The number that means "nothing" for this field.
    pub fn none_value(&self) -> f64 {
        self.kind.range().1
    }

    fn note(mut self, note: &'static str) -> Field {
        self.note = note;
        self
    }

    /// The number of the field in a record, or `None` when the record is too short for it (a minion has no last 20 bytes).
    pub fn get(&self, record: &[u8]) -> Option<f64> {
        let b = record.get(self.offset..self.offset + self.kind.size())?;
        Some(match self.kind {
            Kind::U8 => f64::from(b[0]),
            Kind::U16 => f64::from(u16::from_le_bytes([b[0], b[1]])),
            Kind::S16 => f64::from(i16::from_le_bytes([b[0], b[1]])),
            Kind::S32 => f64::from(i32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            Kind::U32 => f64::from(u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            Kind::F32 => f32::from_le_bytes([b[0], b[1], b[2], b[3]]).to_string().parse().unwrap_or(0.0),
        })
    }

    /// Puts a number in a record. The number is cut to what the field can have.
    pub fn set(&self, record: &mut [u8], value: f64) {
        let (low, high) = self.kind.range();
        let value = if value.is_nan() { 0.0 } else { value.clamp(low, high) };
        let Some(b) = record.get_mut(self.offset..self.offset + self.kind.size()) else { return };
        match self.kind {
            Kind::U8 => b[0] = value.round() as u8,
            Kind::U16 => b.copy_from_slice(&(value.round() as u16).to_le_bytes()),
            Kind::S16 => b.copy_from_slice(&(value.round() as i16).to_le_bytes()),
            Kind::S32 => b.copy_from_slice(&(value.round() as i32).to_le_bytes()),
            Kind::U32 => b.copy_from_slice(&(value.round() as u32).to_le_bytes()),
            Kind::F32 => b.copy_from_slice(&(value as f32).to_le_bytes()),
        }
    }
}

const CATEGORY: &[(u16, &str)] = &[(0, "HP"), (1, "Attack"), (2, "Defense"), (3, "Sp. Atk"), (4, "Sp. Def"), (5, "Speed"), (6, "All"), (7, "None")];
const MOVEMENT: &[(u16, &str)] = &[(0, "Normal"), (1, "Figure-eight flight")];
const RAGE_WHEN: &[(u16, &str)] = &[(0, "HP left"), (1, "Time left"), (2, "Never")];
const BOSS_MOVE: &[(u16, &str)] = &[(0, "Play a motion"), (1, "Show weak points"), (2, "Put up a barrier"), (3, "Send minions")];
const MINION_WALK: &[(u16, &str)] = &[(0, "Wait"), (1, "Area"), (2, "Figure eight"), (3, "Float"), (4, "Circle")];
const ATTACK: &[(u16, &str)] = &[(0, "Missile"), (1, "Mine"), (2, "Shock wave")];

const PRIZE_NOTE: &str = "The game rolls a number from 0 to 99 and looks at the prizes from the last to the first. The first one whose number is at or below the roll is given.";

/// A record kind: its archive, its folder on the SD card, its name and its fields.
pub struct Table {
    pub name: &'static str,
    pub archive: usize,
    pub folder: &'static str,
    pub size: usize,
    pub fields: Vec<Field>,
}

/// The fields of a boss, or of a minion (the game uses only some of them for a minion).
fn enemy(minion: bool) -> Vec<Field> {
    use Kind::*;
    let mut f = vec![
        Field::new("Pokémon", "Pokémon", 0, U16).none().show(Show::Species).note("The Pokémon of the model."),
        Field::new("Pokémon", "Size", 4, F32).note("The size of the model."),
        Field::new("Pokémon", "HP", 2, U16).note("The damage that it takes before it falls."),
        Field::new("Pokémon", "Power", 12, U16).note(if minion { "The damage of its missiles." } else { "The base damage. A missile does this number times the Power of its move." }),
    ];
    if minion {
        f.push(Field::new("Rules", "AI", 16, U16).note("The number of a list of rules in Minion AI. Each rule can make the minion shoot."));
        f.push(Field::new("Rules", "Basic move", 18, U16).note("The number of a move in Minion moves. It says how the minion walks."));
        f.push(Field::new("Pokémon", "Motion set", 188, U16).note("The set of motions of the Pokémon model that the minion plays."));
        return f;
    }
    f.push(Field::new("Pokémon", "Form", 232, U32).show(Show::Hidden));
    f.push(Field::new("Pokémon", "Height offset", 228, F32).note("How high the model is moved up."));
    f.push(Field::new("Pokémon", "Movement", 24, U8).choice(MOVEMENT).note("How the boss moves in the room."));
    f.push(Field::new("Pokémon", "Motion set", 188, U16).note("The set of motions of the Pokémon model that the boss plays."));
    f.push(Field::new("Pokémon", "Speed", 8, F32).note("The pace of the boss: the speed of its motions, and how fast its waits run out. It goes toward the Rage speed as the fight goes on."));
    f.push(Field::new("Pokémon", "Phase", 14, U16).note("How many weak points the player must hit before the boss goes down."));
    f.push(Field::new("Rules", "AI", 16, U16).note("The number of a list of rules in Boss AI. The boss plays the rules in order, one after the other."));
    f.push(Field::new("Rules", "Basic move", 18, U16).note("The number of a move in Boss moves. Only its Motion is used: the boss plays it while it waits."));
    f.push(Field::new("Rules", "Hurt move", 20, U16).note("The number of a move in Boss moves. Only its Motion is used: the boss plays it when it is hit."));
    f.push(Field::new("Rules", "Defeat move", 22, U16).note("The number of a move in Boss moves. Only its Motion is used: the boss plays it when it falls."));
    f.push(Field::new("Rules", "Minion", 214, U16).none().note("The number of a minion in Minions. The moves that send minions use it."));
    f.push(Field::new("Rage", "Starts at", 25, U8).choice(RAGE_WHEN).note("What starts the rage: the HP left, or the time left, in percent."));
    f.push(Field::new("Rage", "Start value", 26, U8).note("The rage starts when the percent that is left is at or below this number."));
    f.push(Field::new("Rage", "Ends at", 27, U8).choice(RAGE_WHEN).note("What ends the rage."));
    f.push(Field::new("Rage", "End value", 28, U8).note("The rage ends when the percent that is left is at or below this number. It also ends when its start rule stops being true."));
    f.push(Field::new("Rage", "Speed", 32, F32).note("The Speed during the rage."));
    f.push(Field::new("Rage", "Power", 36, U16).note("The Power during the rage."));
    f.push(Field::new("Rage", "Phase", 38, U16).note("The Phase during the rage."));
    f.push(Field::new("Rage", "AI", 40, U16).none().note("The list of rules during the rage. None keeps the normal one."));
    for i in 0..8 {
        let g = format!("Weak point {}", i + 1);
        let at = 44 + i * 16;
        f.push(Field::new(&g, "Node", at, U16).none().note("The bone of the model where the weak point can show. None means this weak point is not used (the boss needs at least one)."));
        f.push(Field::new(&g, "X", at + 4, F32).note("The shift from the bone."));
        f.push(Field::new(&g, "Y", at + 8, F32).note("The shift from the bone."));
        f.push(Field::new(&g, "Z", at + 12, F32).note("The shift from the bone."));
    }
    for i in 0..2 {
        let g = format!("Glow {}", i + 1);
        f.push(Field::new(&g, "Node", 172 + i * 8, U16).none().note("The bone that gets a glow. None means no glow."));
        f.push(Field::new(&g, "Size", 176 + i * 8, F32).note("The size of the glow."));
    }
    for (i, name) in ["Wait 1", "Wait 2", "Wait 3", "Turn", "Hurt", "Defeat", "Attack 1", "Attack 2", "Attack 3"].iter().enumerate() {
        f.push(Field::new("Motions", name, 190 + i * 2, U16).none().note("The number of a motion of the model. A move chooses a motion by its place in this list: Wait 1 is 0 and Attack 3 is 8."));
    }
    for i in 0..3 {
        f.push(Field::new("Nodes", &format!("Attack {}", i + 1), 208 + i * 2, U16).note("A bone where an attack comes out. A move chooses one by its place: 0 to 2."));
    }
    for i in 0..3 {
        f.push(Field::new("Nodes", &format!("Marker {}", i + 1), 216 + i * 2, U16).none().note("The number of a move in Boss moves that shows the weak points (it should be a Show weak points move)."));
    }
    f.push(Field::new("Nodes", "Big marker", 222, U16).none().note("The same, for when the boss is down."));
    f.push(Field::new("Camera", "Appear", 224, U16).note("The camera that frames the boss when it comes in. The cameras are in the code of the game, and the number must exist."));
    f
}

fn boss_rules() -> Vec<Field> {
    (0..10)
        .map(|i| {
            Field::new(&format!("Rule {}", i + 1), "Move", i * 12 + 8, Kind::U16)
                .none()
                .note("The number of a move in Boss moves. The boss plays the rules in order and starts again after the last one. A rule with no move ends the list.")
        })
        .collect()
}

fn minion_rules() -> Vec<Field> {
    let mut f = Vec::new();
    for i in 0..10 {
        let g = format!("Rule {}", i + 1);
        let at = i * 12;
        f.push(Field::new(&g, "Chance", at + 2, Kind::U16).note("In percent. The minion checks the rule all the time and uses it when a roll from 0 to 100 is at or below this number. 0 ends the list."));
        f.push(Field::new(&g, "Move", at + 4, Kind::U16).note("The number of a move in Minion moves. It says what the minion shoots."));
        f.push(Field::new(&g, "Wait after", at + 8, Kind::U16).note("Frames before the rule can be used again."));
    }
    f
}

fn prizes(item: bool) -> Vec<Field> {
    let mut f = Vec::new();
    for i in 0..10 {
        let g = format!("Prize {}", i + 1);
        let at = i * 8;
        let prize = Field::new(&g, "Prize", at, Kind::U16).none().show(if item { Show::Item } else { Show::Goods });
        f.push(prize.note(if item { "The item that is given." } else { "The goods that are given (the number of a bag in Super Training)." }));
        for (k, name) in ["If lost", "If won", "If won in time"].iter().enumerate() {
            f.push(Field::new(&g, name, at + 2 + k * 2, Kind::U16).none().note(PRIZE_NOTE));
        }
    }
    f
}

/// The twelve kinds of records, in the order of the page.
pub fn tables() -> Vec<Table> {
    use Kind::*;
    let mut stage = vec![
        Field::new("Stage", "Level", 0, U16).note("The level mark of the stage on the result screen. 0 shows no mark."),
        Field::new("Stage", "Target time", 2, U16).note("In seconds. A win faster than this gives the best prizes. The bosses and the rage also measure the time left against it."),
        Field::new("Stage", "Stat", 4, U16).choice(CATEGORY).note("The stat that the stage trains."),
        Field::new("Stage", "Growth power", 6, U16).note("The EVs that a win gives to the stat (a goods item can multiply them)."),
        Field::new("Stage", "Goods prizes", 8, U16).none().note("The number of a table in Goods prizes: the goods that a win can give."),
        Field::new("Stage", "Item prizes", 10, U16).none().note("The number of a table in Item prizes: the item that a win can give."),
        Field::new("Stage", "Background", 28, U16).note("The number of the background of the stage."),
        Field::new("Stage", "Start message", 30, U16).note("The number of a message that shows before the stage, until the stage is cleared once. 0 shows none."),
    ];
    for i in 0..4 {
        let g = format!("Boss {}", i + 1);
        stage.push(Field::new(&g, "Boss", 12 + i * 4, U16).none().note("The number of a boss in Bosses. The bosses come one after the other."));
        if i > 0 {
            stage.push(Field::new(&g, "Appears when", 14 + i * 4, U16).note("In percent of the target time. This boss comes only if at least this much time is left when the boss before it falls. If not, the stage ends."));
        }
    }
    let boss_action = vec![
        Field::new("Move", "Kind", 0, U16).choice(BOSS_MOVE).note("A number from 4 to 83 shoots the missile that has this number minus 4 (Missiles). A number from 84 shoots the fire pattern that has this number minus 84 (Fire patterns)."),
        Field::new("Move", "Wait before", 2, U16).note("Frames to wait before the move starts."),
        Field::new("Move", "Motion", 4, U16).note("The motion to play: its place in the Motions list of the boss (0 to 8)."),
        Field::new("Move", "Frame", 6, U16).note("Frames from the start of the motion to the moment when the missile or the effect comes out. 65535 waits for the hit moment of the motion."),
        Field::new("Move", "Wait after", 8, S16).note("Frames to wait after the move."),
        Field::new("Move", "Node", 10, U16).note("A missile or a fire pattern: the attack bone (0 to 2, as in the Nodes list of the boss) where it comes out. Show weak points: a bone of the model, or 65535 to choose the weak points of the boss."),
        Field::new("Move", "Count", 12, U16).note("Send minions: how many. Show weak points: how many show together. Barrier: how many frames it stays up."),
        Field::new("Move", "Power", 16, F32).note("Missile: the damage, as a factor of the Power of the boss. Show weak points: how long they stay. Barrier: the HP that the boss gets back when it is hit."),
        Field::new("Move", "Size", 20, F32).note("Only a barrier uses it: its size."),
        Field::new("Move", "Repeats", 24, U16).note("How many more times the move is played (a motion, a missile or a fire pattern)."),
        Field::new("Move", "Repeat wait", 26, U16).note("Frames between the repeats."),
        Field::new("Move", "Speed", 28, F32).note("The speed of the missile. A barrier: the speed of its weak points."),
        Field::new("Move", "Other", 32, U16).note("Not 0, with a Wait before: shows a charge effect while the boss waits. Show weak points: not 0 shows them in a random order."),
    ];
    let minion_action = vec![
        Field::new("Move", "Walk", 2, U16).choice(MINION_WALK).note("How the minion moves."),
        Field::new("Move", "Walk speed", 4, F32).note("The speed of the walk."),
        Field::new("Move", "Walk value 1", 8, F32).note("Area, Circle: the radius. Figure eight: the radius across."),
        Field::new("Move", "Walk value 2", 12, F32).note("Figure eight: the radius up and down."),
        Field::new("Move", "Attack frame", 16, U16).note("Frames from the moment a rule is used to the moment the minion shoots."),
        Field::new("Move", "Missile", 18, U16).note("The missile that it shoots: 4 plus the number of the missile in Missiles."),
        Field::new("Move", "Missile speed", 20, F32).note("The speed of the missile."),
        Field::new("Move", "Count", 24, U16).note("How many missiles. 0 makes the move an attack that is not used."),
        Field::new("Move", "Wait", 26, U16).note("Frames before the missile comes out."),
    ];
    let missile = vec![
        Field::new("Missile", "Model", 0, U16).note("The number of the model of the missile, in the models of the game."),
        Field::new("Missile", "Attack", 2, U16).choice(ATTACK).note("Only Missile works: a Mine stops the game, and a Shock wave does nothing."),
        Field::new("Missile", "Life frames", 4, S32).note("How many frames the missile lasts."),
        Field::new("Missile", "Hit radius", 8, F32).note("The size of the area where the missile hits the player."),
        Field::new("Missile", "Shot effect", 12, U16).none().note("The effect that shows when the boss shoots. A particle number."),
        Field::new("Missile", "Start effect", 14, U16).none().note("The effect that shows where the missile is made. A particle number."),
        Field::new("Missile", "Hit effect", 16, U16).none().note("The effect that shows when the missile hits. A particle number. Only the missiles of a minion use it."),
    ];
    let mut fire = vec![
        Field::new("Fire pattern", "Bullets", 0, U16).note("How many of the ten bullets are shot."),
        Field::new("Fire pattern", "Last upward bullet", 2, U8).note("Only for the sound: the bullet where the shot sound plays again. 255 on both lines plays it for every bullet."),
        Field::new("Fire pattern", "Last downward bullet", 3, U8).note("Only for the sound, as above."),
    ];
    for i in 0..10 {
        let g = format!("Bullet {}", i + 1);
        let at = 4 + i * 24;
        fire.push(Field::new(&g, "Bullet", at, U16).note("The number of a bullet in Bullets."));
        fire.push(Field::new(&g, "Wait", at + 2, U16).note("Frames before the next bullet."));
        fire.push(Field::new(&g, "X", at + 4, F32).note("Where the bullet starts, across, from the bone."));
        fire.push(Field::new(&g, "Y", at + 8, F32).note("Where the bullet starts, up, from the bone."));
        fire.push(Field::new(&g, "Angle X", at + 12, F32).note("The angle across."));
        fire.push(Field::new(&g, "Angle Y", at + 16, F32).note("The angle up."));
        fire.push(Field::new(&g, "Aim X", at + 20, U16).note("Not 0: the bullet aims at the player across."));
        fire.push(Field::new(&g, "Aim Y", at + 22, U16).note("Not 0: the bullet aims at the player up."));
    }
    let bullet = vec![
        Field::new("Bullet", "Speed", 0, F32).note("The distance that the bullet moves in each frame."),
        Field::new("Bullet", "Power", 4, U16).note("The damage, as a factor of the Power of the boss."),
        Field::new("Bullet", "Model", 6, U16).note("The number of the model of the bullet, in the models of the game. It must exist."),
        Field::new("Size", "Radius X", 8, F32).note("The size of the bullet and of its hit area, across."),
        Field::new("Size", "Radius Y", 12, F32).note("The same, up."),
        Field::new("Size", "Radius Z", 16, F32).note("The same, in depth."),
        Field::new("Wave", "Y angle", 20, F32).note("How fast the bullet waves up and down."),
        Field::new("Wave", "Y radius", 24, F32).note("How far the bullet waves up and down."),
        Field::new("Wave", "X angle", 28, F32).note("How fast the bullet waves across."),
        Field::new("Wave", "X radius", 32, F32).note("How far the bullet waves across."),
        Field::new("Wave", "Y influence", 36, F32).note("How much the up and down wave grows as time goes."),
        Field::new("Wave", "X influence", 40, F32).note("How much the wave across grows as time goes."),
        Field::new("Wave", "Start angle", 52, F32).note("The start of both waves."),
        Field::new("Path", "Shift up", 44, F32).note("Moves the whole path up (one tenth of the number)."),
        Field::new("Path", "Shift across", 48, F32).note("Moves the whole path across (one tenth of the number)."),
        Field::new("Path", "Follow up", 56, F32).note("How the bullet turns toward the player, up. 0 does not follow. A smaller number follows faster."),
        Field::new("Path", "Follow across", 60, F32).note("The same, across."),
    ];
    let t = |name, archive, folder, size, fields| Table { name, archive, folder, size, fields };
    vec![
        t("Stages", 117, "training_battle/stage", 32, stage),
        t("Bosses", 118, "training_battle/boss", 236, enemy(false)),
        t("Minions", 119, "training_battle/minion", 216, enemy(true)),
        t("Boss moves", 120, "training_battle/boss_move", 36, boss_action),
        t("Minion moves", 121, "training_battle/minion_move", 28, minion_action),
        t("Boss AI", 122, "training_battle/boss_ai", 120, boss_rules()),
        t("Minion AI", 123, "training_battle/minion_ai", 120, minion_rules()),
        t("Missiles", 124, "training_battle/missile", 20, missile),
        t("Fire patterns", 125, "training_battle/fire", 244, fire),
        t("Bullets", 126, "training_battle/bullet", 64, bullet),
        t("Goods prizes", 127, "training_battle/goods_prize", 80, prizes(false)),
        t("Item prizes", 128, "training_battle/item_prize", 80, prizes(true)),
    ]
}

/// All the records of the twelve archives.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Battles {
    pub records: Vec<Vec<Vec<u8>>>,
}

impl Battles {
    /// Reads the twelve archives of the romfs. A file that has not the size of the record is an error.
    pub fn from_dump(dump: &Dump, tables: &[Table]) -> Result<Battles, String> {
        let mut records = Vec::new();
        for table in tables {
            let garc = Garc::open(&dump.archive(table.archive))?;
            let files: Vec<Vec<u8>> = (0..garc.file_count()).map(|i| garc.first_file(i).map(<[u8]>::to_vec).unwrap_or_default()).collect();
            if let Some(i) = files.iter().position(|f| f.len() != table.size) {
                return Err(format!("File {i} of the archive {} has {} bytes, not {}.", table.archive, files[i].len(), table.size));
            }
            records.push(files);
        }
        Ok(Battles { records })
    }

    /// The data of the SD card over the data of the game: a file that is not there or has not the right size is the one of the game.
    pub fn from_card(&self, tables: &[Table], sd: &SdCard) -> Battles {
        let mut out = self.clone();
        for (t, table) in tables.iter().enumerate() {
            for (i, record) in out.records[t].iter_mut().enumerate() {
                if let Some(found) = sd.read(&format!("{}/{i}.bin", table.folder)).filter(|b| b.len() == table.size) {
                    *record = found;
                }
            }
        }
        out
    }

    /// Writes the files that differ from the game, removes the ones that are as in the game, and tells the game.
    pub fn write(&self, game: &Battles, tables: &[Table], sd: &SdCard) -> Result<(), String> {
        for (t, table) in tables.iter().enumerate() {
            for (i, (now, was)) in self.records[t].iter().zip(&game.records[t]).enumerate() {
                let path = format!("{}/{i}.bin", table.folder);
                if now != was {
                    sd.write(&path, now)?;
                    sd.mark_changed(&path)?;
                } else if sd.read(&path).is_some() {
                    sd.remove(&path)?;
                    sd.mark_changed(&path)?;
                }
            }
        }
        Ok(())
    }

    /// The first line of the CSV text of a kind.
    fn header(table: &Table) -> String {
        table.fields.iter().fold(String::from("number"), |line, f| format!("{line},{} {}", f.group, f.name))
    }

    /// The CSV text of a kind: one line for each record, one column for each field.
    pub fn text(&self, t: usize, table: &Table) -> String {
        let mut out = Self::header(table);
        out.push('\n');
        for (i, record) in self.records[t].iter().enumerate() {
            out += &i.to_string();
            for f in &table.fields {
                out += &format!(",{}", f.get(record).map_or(String::new(), |v| v.to_string()));
            }
            out.push('\n');
        }
        out
    }

    /// Puts the lines of a CSV text over the records of a kind. A line that is not right is left out. Gives how many were read:
    /// none when the text is the one of another kind.
    pub fn read(&mut self, t: usize, table: &Table, text: &str) -> usize {
        if text.lines().next().map(str::trim) != Some(Self::header(table).as_str()) {
            return 0;
        }
        let mut read = 0;
        for line in text.lines().skip(1) {
            let cells: Vec<&str> = line.split(',').map(str::trim).collect();
            let Some(number) = cells.first().and_then(|c| c.parse::<usize>().ok()).filter(|n| *n < self.records[t].len()) else { continue };
            if cells.len() != table.fields.len() + 1 {
                continue;
            }
            for (f, cell) in table.fields.iter().zip(&cells[1..]) {
                if let Ok(v) = cell.parse::<f64>() {
                    f.set(&mut self.records[t][number], v);
                }
            }
            read += 1;
        }
        read
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fields_are_inside_the_records_and_do_not_overlap() {
        for table in tables() {
            let mut used = vec![false; table.size];
            for f in &table.fields {
                if f.offset + f.kind.size() > table.size {
                    panic!("{} {} is outside the record", table.name, f.name);
                }
                for byte in &mut used[f.offset..f.offset + f.kind.size()] {
                    assert!(!*byte, "{} {} {} overlaps", table.name, f.group, f.name);
                    *byte = true;
                }
            }
        }
    }

    #[test]
    fn a_number_goes_in_and_out_of_a_record() {
        let mut record = vec![0u8; 8];
        for (kind, value) in [(Kind::U8, 200.0), (Kind::U16, 65535.0), (Kind::S16, -5.0), (Kind::S32, -70000.0), (Kind::U32, 4000000000.0), (Kind::F32, 1.5)] {
            let f = Field::new("g", "n", 2, kind);
            f.set(&mut record, value);
            assert_eq!(f.get(&record), Some(value));
        }
        let f = Field::new("g", "n", 2, Kind::U8);
        f.set(&mut record, 999.0);
        assert_eq!(f.get(&record), Some(255.0));
        assert_eq!(Field::new("g", "n", 7, Kind::U16).get(&record), None);
    }

    #[test]
    fn a_text_gives_the_same_records_back() {
        let tables = tables();
        let mut a = Battles { records: tables.iter().map(|t| (0..3).map(|i| (0..t.size).map(|b| (b * 7 + i) as u8).collect()).collect()).collect() };
        // Floats are exact only for numbers that a float has: use a text of the records itself.
        let text = a.text(0, &tables[0]);
        let before = a.clone();
        assert_eq!(a.read(0, &tables[0], &text), 3);
        assert_eq!(a, before);
        assert_eq!(a.read(0, &tables[0], "number\n9,1,2\n"), 0);
        // The text of another kind changes nothing.
        let other = a.text(1, &tables[1]);
        assert_eq!(a.read(0, &tables[0], &other), 0);
        assert_eq!(a, before);
    }

    /// With the dump (GEN6_DUMP): the twelve archives are read, and the fields that the game uses have numbers that make sense.
    #[test]
    fn the_archives_of_the_game_have_the_sizes_of_the_records() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        let tables = tables();
        let game = Battles::from_dump(&dump, &tables).unwrap();
        assert_eq!(game.records[1].len(), 80);
        // The first stage has the level 0 and the target time 500 seconds, as the file says.
        assert_eq!(tables[0].fields[1].get(&game.records[0][0]), Some(500.0));
        // Every boss of every stage is a record that exists (65535 means none).
        for stage in &game.records[0] {
            for i in 0..4 {
                let id = u16::from_le_bytes([stage[12 + i * 4], stage[13 + i * 4]]);
                assert!(id == 0xFFFF || (id as usize) < game.records[1].len(), "boss {id}");
            }
        }
    }
}
