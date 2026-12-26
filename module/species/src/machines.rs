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

//! Which move each TM, HM and Battle Point tutor bit teaches.
//!
//! The species data has one bit for each TM and HM (`tm_hm_moves`) and one bit for each move of the
//! tutors (`special_tutor_moves` and `bp_tutor_moves`). The bits do not say which move they mean: the game
//! has the tables. The numbers below are the move numbers (see `move_names::MOVE`: the move 1 is Pound).
//! They were read from the game and checked against the lists of Bulbapedia for Bulbasaur.

/// The move of each bit of `tm_hm_moves`: TM01 to TM100, then HM01 to HM07.
pub const MACHINES: [u16; 107] = [
    468, 337, 473, 347, 46, 92, 258, 339, 474, 237, // TM01 - TM10
    241, 269, 58, 59, 63, 113, 182, 240, 355, 219, // TM11 - TM20
    218, 76, 479, 85, 87, 89, 216, 91, 94, 247, // TM21 - TM30
    280, 104, 115, 482, 53, 188, 201, 126, 317, 332, // TM31 - TM40
    259, 263, 488, 156, 213, 168, 490, 496, 497, 315, // TM41 - TM50
    211, 411, 412, 206, 503, 374, 451, 507, 510, 511, // TM51 - TM60
    261, 512, 373, 153, 421, 371, 514, 416, 397, 148, // TM61 - TM70
    444, 521, 86, 360, 14, 522, 244, 523, 524, 157, // TM71 - TM80
    404, 525, 611, 398, 138, 447, 207, 214, 369, 164, // TM81 - TM90
    430, 433, 528, 290, 555, 267, 399, 612, 605, 590, // TM91 - TM100
    15, 19, 57, 70, 127, 249, 291, // HM01 - HM07
];

/// The move of each bit of `tm_hm_moves` in X and Y: TM01 to TM92, HM01 to HM05, then TM93 to TM100. The last two bits are not used.
pub const MACHINES_X_Y: [u16; 107] = [
    468, 337, 473, 347, 46, 92, 258, 339, 474, 237,
    241, 269, 58, 59, 63, 113, 182, 240, 355, 219,
    218, 76, 479, 85, 87, 89, 216, 91, 94, 247,
    280, 104, 115, 482, 53, 188, 201, 126, 317, 332,
    259, 263, 488, 156, 213, 168, 490, 496, 497, 315,
    211, 411, 412, 206, 503, 374, 451, 507, 510, 511,
    261, 512, 373, 153, 421, 371, 514, 416, 397, 148,
    444, 521, 86, 360, 14, 522, 244, 523, 524, 157,
    404, 525, 611, 398, 138, 447, 207, 214, 369, 164,
    430, 433, 15, 19, 57, 70, 127, 528, 249, 555,
    267, 399, 612, 605, 590, 0, 0,
];

/// The number of TMs. The next bits are the HMs.
pub const TM_COUNT: usize = 100;

/// The file of the SD card that gives a TM, an HM or a tutor another move: a line `number,move` for each one that changed. The number
/// is 1 to 100 for TM01 to TM100, 101 to 107 for HM01 to HM07, then 108 to 170 for the moves of the four tutors, one after the other.
pub const PATH: &str = "machine/moves.csv";

/// The text of the file for these moves: the machines that are not the ones of the game.
pub fn moves_text(moves: &[u16; ALL]) -> String {
    let mut text = String::from("# machine,move
");
    for (bit, (&now, &game)) in moves.iter().zip(game_moves().iter()).enumerate() {
        if now != game {
            text.push_str(&format!("{},{}
", bit + 1, now));
        }
    }
    text
}

/// The text of all the machines, for the export.
pub fn all_moves_text(moves: &[u16; ALL]) -> String {
    moves.iter().enumerate().fold(String::from("# machine,move\n"), |text, (bit, id)| text + &format!("{},{id}\n", bit + 1))
}

/// Reads a file that the user chose: an error when it has no line of a machine. A machine that the file does not name keeps its move.
pub fn import_moves(text: &str, moves: &[u16; ALL]) -> Result<([u16; ALL], usize), String> {
    let mut moves = *moves;
    let count = put_moves(text, &mut moves);
    if count == 0 {
        return Err("The file has no line with a machine and its move.".into());
    }
    Ok((moves, count))
}

/// The moves that a text gives: a machine that the text does not name keeps the move of the game. A bad line is skipped.
pub fn read_moves(text: &str) -> [u16; ALL] {
    let mut moves = game_moves();
    put_moves(text, &mut moves);
    moves
}

/// Puts the lines of a text over the moves. Gives how many lines are good: a line has two numbers.
fn put_moves(text: &str, moves: &mut [u16; ALL]) -> usize {
    let mut count = 0;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut part = line.split(',').map(|word| word.trim().parse::<u32>());
        if let (Some(Ok(number)), Some(Ok(id)), None) = (part.next(), part.next(), part.next()) {
            if (1..=ALL as u32).contains(&number) && (1..=u16::MAX as u32).contains(&id) {
                moves[number as usize - 1] = id as u16;
                count += 1;
            }
        }
    }
    count
}

/// The moves of the machines as the SD card has them.
pub fn load_moves(sd: Option<&gen6_core::SdCard>) -> [u16; ALL] {
    sd.and_then(|sd| sd.read(PATH)).map_or_else(game_moves, |bytes| read_moves(&String::from_utf8_lossy(&bytes)))
}

static CURRENT: std::sync::RwLock<Option<([u16; ALL], std::time::Instant)>> = std::sync::RwLock::new(None);

/// The move of each machine now: the SD card first, then the game. Call [`refresh`] before, or [`set_moves`] after a change.
pub fn moves() -> [u16; 107] {
    let mut machines = MACHINES;
    machines.copy_from_slice(&current()[..MACHINE_COUNT]);
    machines
}

/// The move of each tutor bit now, the four tutors one after the other.
pub fn tutor_moves() -> [u16; TUTOR_COUNT] {
    let mut tutors = [0; TUTOR_COUNT];
    tutors.copy_from_slice(&current()[MACHINE_COUNT..]);
    tutors
}

fn current() -> [u16; ALL] {
    CURRENT.read().ok().and_then(|guard| guard.map(|(moves, _)| moves)).unwrap_or_else(game_moves)
}

/// Reads the file of the SD card again, at most one time each second.
pub fn refresh(sd: Option<&gen6_core::SdCard>) {
    let due = CURRENT.read().map_or(false, |guard| guard.map_or(true, |(_, at)| at.elapsed() >= std::time::Duration::from_secs(1)));
    if due {
        set_moves(load_moves(sd));
    }
}

/// Gives the moves that the lists show now.
pub fn set_moves(moves: [u16; ALL]) {
    if let Ok(mut guard) = CURRENT.write() {
        *guard = Some((moves, std::time::Instant::now()));
    }
}

/// The number of TMs and HMs.
pub const MACHINE_COUNT: usize = 107;

/// The number of moves of the four tutors together.
pub const TUTOR_COUNT: usize = 63;

/// The number of things the page changes: the machines, then the tutor moves.
pub const ALL: usize = MACHINE_COUNT + TUTOR_COUNT;

/// The move of each machine and of each tutor bit in the game.
pub fn game_moves() -> [u16; ALL] {
    let mut all = [0; ALL];
    if gen6_core::game::Game::current().is_x_y() {
        // X and Y have no tutor of Battle Points.
        all[..MACHINE_COUNT].copy_from_slice(&MACHINES_X_Y);
        return all;
    }
    all[..MACHINE_COUNT].copy_from_slice(&MACHINES);
    for (at, &id) in BP_TUTORS.iter().flat_map(|moves| moves.iter()).enumerate() {
        all[MACHINE_COUNT + at] = id;
    }
    all
}

/// The tutor and the bit of a number of [`game_moves`] from 107 on.
pub fn tutor_slot(number: usize) -> (usize, usize) {
    let mut at = number - MACHINE_COUNT;
    for (tutor, moves) in BP_TUTORS.iter().enumerate() {
        if at < moves.len() {
            return (tutor, at);
        }
        at -= moves.len();
    }
    (BP_TUTORS.len() - 1, 0)
}

/// The name of the machine of a bit: "TM06", "HM01".
pub fn machine_name(bit: usize) -> String {
    if bit >= MACHINE_COUNT {
        let (tutor, at) = tutor_slot(bit);
        format!("Tutor {} - {}", tutor + 1, at + 1)
    } else if gen6_core::game::Game::current().is_x_y() {
        match bit {
            0..=91 => format!("TM{:02}", bit + 1),
            92..=96 => format!("HM{:02}", bit - 91),
            97..=104 => format!("TM{:02}", bit - 4),
            _ => format!("Unused {}", bit + 1),
        }
    } else if bit < TM_COUNT {
        format!("TM{:02}", bit + 1)
    } else {
        format!("HM{:02}", bit - TM_COUNT + 1)
    }
}

/// The moves of the four tutors that charge Battle Points, in the order of their bits.
pub const BP_TUTORS: [&[u16]; 4] = [
    &[450, 343, 162, 530, 324, 442, 402, 529, 340, 67, 441, 253, 9, 7, 8],
    &[277, 335, 414, 492, 356, 393, 334, 387, 276, 527, 196, 401, 399, 428, 406, 304, 231],
    &[20, 173, 282, 235, 257, 272, 215, 366, 143, 220, 202, 409, 355, 264, 351, 352],
    &[380, 388, 180, 495, 270, 271, 478, 472, 283, 200, 278, 289, 446, 214, 285],
];

#[cfg(test)]
mod test {
    use super::*;
    use crate::data::SpeciesData;
    use crate::move_names::MOVE;

    fn name(id: u16) -> &'static str {
        MOVE[id as usize - 1]
    }

    #[test]
    fn the_moves_of_the_machines_go_through_a_text() {
        assert_eq!(moves_text(&game_moves()), "# machine,move
");
        assert_eq!(read_moves(&moves_text(&game_moves())), game_moves());
        let mut moves = game_moves();
        moves[5] = 33;
        moves[106] = 1;
        moves[107] = 2;
        moves[169] = 3;
        let text = moves_text(&moves);
        assert_eq!(text, "# machine,move
6,33
107,1
108,2
170,3
");
        assert_eq!(read_moves(&text), moves);
        // A bad line, a number out of range and a comment are skipped.
        assert_eq!(read_moves("# note
x,3
0,5
171,5
7,0
7
"), game_moves());
        assert_eq!(tutor_slot(107), (0, 0));
        assert_eq!(tutor_slot(122), (1, 0));
        assert_eq!(tutor_slot(169), (3, 14));
        assert_eq!(machine_name(107), "Tutor 1 - 1");
    }

    #[test]
    fn the_machines_of_x_and_y_have_the_names_of_bulbapedia() {
        assert_eq!(name(MACHINES_X_Y[0]), "Hone Claws"); // TM01
        assert_eq!(name(MACHINES_X_Y[91]), "Trick Room"); // TM92
        assert_eq!(name(MACHINES_X_Y[92]), "Cut"); // HM01
        assert_eq!(name(MACHINES_X_Y[96]), "Waterfall"); // HM05
        assert_eq!(name(MACHINES_X_Y[98]), "Rock Smash"); // TM94
        assert_eq!(name(MACHINES_X_Y[104]), "Confide"); // TM100
        assert_eq!(MACHINES_X_Y.iter().filter(|&&id| id != 0).count(), 105);
    }

    #[test]
    fn the_machines_have_the_names_of_bulbapedia() {
        // These are the machines of Omega Ruby and Alpha Sapphire: X and Y put their five HMs before TM93.
        if gen6_core::game::Game::current().is_x_y() {
            assert_eq!((machine_name(91).as_str(), machine_name(92).as_str(), machine_name(97).as_str()), ("TM92", "HM01", "TM93"));
            return;
        }
        assert_eq!(name(MACHINES[0]), "Hone Claws"); // TM01
        assert_eq!(name(MACHINES[5]), "Toxic"); // TM06
        assert_eq!(name(MACHINES[93]), "Secret Power"); // TM94
        assert_eq!(name(MACHINES[99]), "Confide"); // TM100
        assert_eq!(name(MACHINES[100]), "Cut"); // HM01
        assert_eq!(name(MACHINES[106]), "Dive"); // HM07
        assert_eq!(machine_name(5), "TM06");
        assert_eq!(machine_name(100), "HM01");
        assert_eq!(machine_name(106), "HM07");
        assert!(BP_TUTORS.iter().all(|moves| moves.len() <= 32));
    }

    /// With the dump of the game: the TMs, HMs and tutor moves of Bulbasaur are the ones of the Bulbapedia
    /// table of Generation VI.
    #[test]
    fn the_machines_and_tutors_of_bulbasaur_are_the_ones_of_bulbapedia() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        // The expected list is the one of Omega Ruby and Alpha Sapphire.
        if gen6_core::game::Game::current().is_x_y() {
            return;
        }
        let garc = gen6_core::Garc::open(&gen6_core::Dump::open(&root).unwrap().archive(195)).unwrap();
        let d = SpeciesData::from_bytes(garc.first_file(1).unwrap()).unwrap();
        let known: Vec<String> = (0..MACHINES.len())
            .filter(|bit| d.tm_hm_moves[bit / 32] >> (bit % 32) & 1 == 1)
            .map(|bit| format!("{} {}", machine_name(bit), name(MACHINES[bit])))
            .collect();
        let expected = [
            "TM06 Toxic", "TM09 Venoshock", "TM10 Hidden Power", "TM11 Sunny Day", "TM16 Light Screen", "TM17 Protect",
            "TM20 Safeguard", "TM21 Frustration", "TM22 Solar Beam", "TM27 Return", "TM32 Double Team", "TM36 Sludge Bomb",
            "TM42 Facade", "TM44 Rest", "TM45 Attract", "TM48 Round", "TM49 Echoed Voice", "TM53 Energy Ball", "TM70 Flash",
            "TM75 Swords Dance", "TM86 Grass Knot", "TM87 Swagger", "TM88 Sleep Talk", "TM90 Substitute", "TM94 Secret Power",
            "TM96 Nature Power", "TM100 Confide", "HM01 Cut", "HM04 Strength", "HM06 Rock Smash",
        ];
        assert_eq!(known, expected);
        // The tutors of Bulbapedia for Bulbasaur: Bind, Giga Drain, Knock Off, Seed Bomb, Snore, Synthesis, Worry Seed
        // (and Grass Pledge from the special tutor). The data also has Sleep Talk, which Bulbapedia lists as a TM.
        let mut tutors: Vec<&str> = Vec::new();
        for (tutor, moves) in BP_TUTORS.iter().enumerate() {
            for (bit, &id) in moves.iter().enumerate() {
                if d.bp_tutor_moves[tutor] >> bit & 1 == 1 {
                    tutors.push(name(id));
                }
            }
        }
        tutors.sort();
        assert_eq!(tutors, ["Bind", "Giga Drain", "Knock Off", "Seed Bomb", "Sleep Talk", "Snore", "Synthesis", "Worry Seed"]);
        // No bit is set above the last move of a tutor.
        for (tutor, moves) in BP_TUTORS.iter().enumerate() {
            assert_eq!(d.bp_tutor_moves[tutor] >> moves.len(), 0, "tutor {tutor}");
        }
    }
}
