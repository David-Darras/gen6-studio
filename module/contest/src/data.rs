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

//! The data of the Contests, read from the archive 242 of the game and written for the SD card.
//!
//! The archive has eleven files. A file is a list of records of the same size. The page changes four of them:
//!
//! | File | Records | Size | What a record is                                                           |
//! |------|---------|------|----------------------------------------------------------------------------|
//! | 0    | 621     | 8    | a move of the game: its contest type, its appeal and its hearts            |
//! | 1    | 36      | 4    | an appeal: what it does (a kind) and its points                            |
//! | 3    | 69      | 36   | a contestant of the computer: its Pokémon, its moves, its condition, its AI |
//! | 4    | 67      | 4    | a berry that the fans give, and the ranks where they give it               |
//!
//! The other files are the rules of the AI (files 5 to 10) and a list that the game does not use (file 2). The page does not show them.
//!
//! A [`Field`] says where a number is in a record. A file that changed goes on the SD card with the bytes of the file of the archive, in
//! `contest/<file>.bin`. The files have the same size as in the game.

use gen6_core::{Dump, Garc, SdCard};

/// How a number is stored in a record.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    U8,
    U16,
    U32,
}

impl Kind {
    pub fn size(self) -> usize {
        match self {
            Kind::U8 => 1,
            Kind::U16 => 2,
            Kind::U32 => 4,
        }
    }

    /// The smallest and the biggest number that can be stored.
    pub fn range(self) -> (f64, f64) {
        match self {
            Kind::U8 => (0.0, 255.0),
            Kind::U16 => (0.0, 65535.0),
            Kind::U32 => (0.0, 4294967295.0),
        }
    }
}

/// How the page shows a field.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Show {
    Number,
    /// A Pokémon: the list of the species.
    Species,
    /// An item of the game.
    Item,
    /// A move of the game.
    Move,
    /// One of the appeals of the file 1, with its text.
    Appeal,
    /// A class of trainers.
    Class,
    /// One box for each name of `bits`: bit 0 is the first one.
    Bits,
    /// Not shown: the game does not use it.
    Hidden,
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
    /// The names of the bits, for [`Show::Bits`].
    pub bits: &'static [&'static str],
    /// What the number is, for the help mark.
    pub note: &'static str,
    /// How the page shows the field.
    pub show: Show,
}

impl Field {
    fn new(group: &str, name: &str, offset: usize, kind: Kind) -> Field {
        Field { name: name.to_string(), group: group.to_string(), offset, kind, choices: &[], bits: &[], note: "", show: Show::Number }
    }

    fn choice(mut self, choices: &'static [(u16, &'static str)]) -> Field {
        self.choices = choices;
        self
    }

    fn bits(mut self, bits: &'static [&'static str]) -> Field {
        self.bits = bits;
        self.show = Show::Bits;
        self
    }

    fn show(mut self, show: Show) -> Field {
        self.show = show;
        self
    }

    fn note(mut self, note: &'static str) -> Field {
        self.note = note;
        self
    }

    /// The number of the field in a record.
    pub fn get(&self, record: &[u8]) -> Option<f64> {
        let b = record.get(self.offset..self.offset + self.kind.size())?;
        Some(match self.kind {
            Kind::U8 => f64::from(b[0]),
            Kind::U16 => f64::from(u16::from_le_bytes([b[0], b[1]])),
            Kind::U32 => f64::from(u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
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
            Kind::U32 => b.copy_from_slice(&(value.round() as u32).to_le_bytes()),
        }
    }
}

/// The five kinds of contest, in the order of the game (and of the conditions of a Pokémon).
pub const CONTEST_TYPES: [&str; 5] = ["Cool", "Beauty", "Cute", "Smart", "Tough"];
const TYPE_CHOICES: &[(u16, &str)] = &[(0, "Cool"), (1, "Beauty"), (2, "Cute"), (3, "Smart"), (4, "Tough")];
pub const RANKS: [&str; 4] = ["Normal", "Super", "Hyper", "Master"];
const RANK_CHOICES: &[(u16, &str)] = &[(0, "Normal"), (1, "Super"), (2, "Hyper"), (3, "Master")];
const GUESTS: &[(u16, &str)] = &[(0, "Normal contestant"), (1, "Lisia"), (2, "Wallace"), (3, "Kazura")];
const SEXES: &[(u16, &str)] = &[(0, "Male"), (1, "Female"), (2, "No gender")];
const AI_LISTS: &[&str] = &["Basic", "Normal", "Super", "Hyper", "Master", "Expert"];
const APPEAL_KINDS: &[(u16, &str)] = &[
    (0, "Normal"),
    (1, "Defense"),
    (2, "Disturb the Pokémon before"),
    (3, "Disturb all the Pokémon before"),
    (4, "Indirect disturbance"),
    (5, "Special"),
    (6, "Change the order"),
    (7, "Excitement"),
];

/// A kind of record: its file in the archive, its folder on the SD card, its name and its fields.
pub struct Table {
    pub name: &'static str,
    /// The number of the file in the archive 242.
    pub file: usize,
    pub size: usize,
    /// How many records the file of the game has.
    pub count: usize,
    pub fields: Vec<Field>,
}

/// The four kinds of records, in the order of the page.
pub fn tables() -> Vec<Table> {
    use Kind::*;
    let contestants = vec![
        Field::new("Pokémon", "Pokémon", 12, U16).show(Show::Species).note("The Pokémon of the contestant. It is at level 50."),
        Field::new("Pokémon", "Gender", 32, U32).choice(SEXES).note("The gender of the Pokémon."),
        Field::new("Pokémon", "Move 1", 14, U16).show(Show::Move).note("The moves that the contestant can choose in the Appeal Competition."),
        Field::new("Pokémon", "Move 2", 16, U16).show(Show::Move).note("The moves that the contestant can choose in the Appeal Competition."),
        Field::new("Pokémon", "Move 3", 18, U16).show(Show::Move).note("The moves that the contestant can choose in the Appeal Competition."),
        Field::new("Pokémon", "Move 4", 20, U16).show(Show::Move).note("The moves that the contestant can choose in the Appeal Competition."),
        Field::new("Condition", "Cool", 24, U8).note("The condition of the Pokémon. The Visual Competition adds the condition of its contest type and the two next to it."),
        Field::new("Condition", "Beauty", 25, U8).note("The condition of the Pokémon. The Visual Competition adds the condition of its contest type and the two next to it."),
        Field::new("Condition", "Cute", 26, U8).note("The condition of the Pokémon. The Visual Competition adds the condition of its contest type and the two next to it."),
        Field::new("Condition", "Smart", 27, U8).note("The condition of the Pokémon. The Visual Competition adds the condition of its contest type and the two next to it."),
        Field::new("Condition", "Tough", 28, U8).note("The condition of the Pokémon. The Visual Competition adds the condition of its contest type and the two next to it."),
        Field::new("Enters", "Rank", 8, U8).choice(RANK_CHOICES).note("The rank of the contest where the contestant can enter."),
        Field::new("Enters", "Contests", 9, U8).bits(&CONTEST_TYPES).note("The kinds of contest where the contestant can enter."),
        Field::new("Enters", "Guest", 10, U8).choice(GUESTS).note("A contestant of a story event. Only a Normal contestant enters at any time; a guest enters when the event or the random choice of the game wants it."),
        Field::new("Trainer", "Class", 1, U8).show(Show::Class).note("The class of the trainer: it gives its picture. The sex of the class is the one that the game shows on the bottom screen."),
        Field::new("Trainer", "Name number", 0, U8).note("The number of the name of the trainer and of the nickname of its Pokémon, in the texts of the contests."),
        Field::new("Trainer", "AI", 4, U32).bits(AI_LISTS).note("The lists of rules that the contestant uses to choose a move. The rules are in the files 5 to 10 of the archive; the page does not show them."),
    ];
    let moves = vec![
        Field::new("Contest move", "Type", 3, U8).choice(TYPE_CHOICES).note("The kind of contest that the move suits. A move of the kind that the crowd likes gives more excitement."),
        Field::new("Contest move", "Appeal", 2, U8).show(Show::Appeal).note("The appeal that the move does in the Appeal Competition."),
        Field::new("Contest move", "Substitute", 6, U8).note("Not 0: the Pokémon is swapped for a Substitute doll on the stage while it uses the move."),
        Field::new("Summary screen", "Hearts of appeal", 4, U8).note("Shown in the summary of a Pokémon and in the Poké Block case: one heart for each 10. The contest itself uses the appeal."),
        Field::new("Summary screen", "Hearts of disturbance", 5, U8).note("Shown in the same screens: one heart for each 10."),
    ];
    let appeals = vec![
        Field::new("Appeal", "Kind", 1, U8).choice(APPEAL_KINDS).note("What the AI thinks of the appeal. The effect itself is in the code of the game, for each number."),
        Field::new("Appeal", "Points", 2, U8).note("The points that the appeal gives, before the bonus of the Pokémon. The game shows one heart for each 10."),
        Field::new("Appeal", "Disturbance", 3, U8).note("How much the appeal takes from the Pokémon that it disturbs. The game shows one heart for each 10."),
    ];
    let fans = vec![
        Field::new("Gift", "Berry", 0, U16).show(Show::Item).note("A berry that a fan can give after the contest."),
        Field::new("Gift", "Ranks", 2, U8).bits(&RANKS).note("The ranks where a fan can give it. After a contest the game draws a berry at random from the list, until it finds one that suits the rank."),
    ];
    let t = |name, file, size, count, fields| Table { name, file, size, count, fields };
    vec![t("Contestants", 3, 36, 69, contestants), t("Moves", 0, 8, 621, moves), t("Appeals", 1, 4, 36, appeals), t("Fan gifts", 4, 4, 67, fans)]
}

/// All the records of the four files.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Contests {
    pub records: Vec<Vec<Vec<u8>>>,
}

fn split(bytes: &[u8], table: &Table) -> Option<Vec<Vec<u8>>> {
    (bytes.len() == table.size * table.count).then(|| bytes.chunks(table.size).map(<[u8]>::to_vec).collect())
}

impl Contests {
    /// Reads the archive 242 of the romfs. A file that has not the size of its records is an error.
    pub fn from_dump(dump: &Dump, tables: &[Table]) -> Result<Contests, String> {
        let garc = Garc::open(&dump.archive(242))?;
        let mut records = Vec::new();
        for table in tables {
            let file = garc.first_file(table.file).ok_or_else(|| format!("The archive 242 has no file {}.", table.file))?;
            records.push(split(file, table).ok_or_else(|| format!("File {} of the archive 242 has {} bytes, not {}.", table.file, file.len(), table.size * table.count))?);
        }
        Ok(Contests { records })
    }

    /// The data of the SD card over the data of the game: a file that is not there or has not the right size is the one of the game.
    pub fn from_card(&self, tables: &[Table], sd: &SdCard) -> Contests {
        let mut out = self.clone();
        for (t, table) in tables.iter().enumerate() {
            if let Some(found) = sd.read(&format!("contest/{}.bin", table.file)).and_then(|bytes| split(&bytes, table)) {
                out.records[t] = found;
            }
        }
        out
    }

    /// Writes the files that differ from the game, removes the ones that are as in the game, and tells the game.
    pub fn write(&self, game: &Contests, tables: &[Table], sd: &SdCard) -> Result<(), String> {
        for (t, table) in tables.iter().enumerate() {
            let path = format!("contest/{}.bin", table.file);
            if self.records[t] != game.records[t] {
                sd.write(&path, &self.records[t].concat())?;
                sd.mark_changed(&path)?;
            } else if sd.read(&path).is_some() {
                sd.remove(&path)?;
                sd.mark_changed(&path)?;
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
                assert!(f.offset + f.kind.size() <= table.size, "{} {} is outside the record", table.name, f.name);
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
        for (kind, value) in [(Kind::U8, 200.0), (Kind::U16, 65535.0), (Kind::U32, 4000000000.0)] {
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
        let mut a = Contests { records: tables.iter().map(|t| (0..3).map(|i| (0..t.size).map(|b| (b * 7 + i) as u8).collect()).collect()).collect() };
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

    /// With the dump (GEN6_DUMP): the file sizes are the ones of the records, and the numbers make sense.
    #[test]
    fn the_archive_of_the_game_has_the_sizes_of_the_records() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        // X and Y have no contests.
        if dump.game().is_x_y() {
            return;
        }
        let tables = tables();
        let game = Contests::from_dump(&dump, &tables).unwrap();
        for (t, table) in tables.iter().enumerate() {
            assert_eq!(game.records[t].len(), table.count, "{}", table.name);
        }
        // Every contestant has a species that exists, and a rank that the page names.
        for record in &game.records[0] {
            assert!((1.0..=721.0).contains(&tables[0].fields[0].get(record).unwrap()));
            assert!(tables[0].fields[11].get(record).unwrap() < 4.0);
        }
        let first = &game.records[0][0];
        assert_eq!(tables[0].fields[11].get(first), Some(0.0));
        // Every appeal of a move exists, and every kind of appeal is one that the page names.
        for record in &game.records[1] {
            assert!(tables[1].fields[1].get(record).unwrap() < 36.0);
        }
        for record in &game.records[2] {
            assert!(tables[2].fields[0].get(record).unwrap() < 8.0);
        }
    }
}
