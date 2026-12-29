//! The tables of the studio that the plugin reads, in a binary form. The pages of the studio work with the text of a table (CSV or
//! INI, the form of an export); [`crate::SdCard`] keeps them as rows of numbers, which the plugin reads with no text to parse.
//!
//! A table file is, with little-endian numbers:
//!
//! | Offset | Size | Content |
//! |-|-|-|
//! | 0 | 4 | `G6TB` |
//! | 4 | 2 | the version, 1 |
//! | 6 | 2 | the number of sections |
//! | 8 | 40 × sections | a section: its name (32 bytes, ended by 0), the offset of its cells (`u32`), its rows (`u16`), its columns (`u16`) |
//!
//! The cells of a section are `rows * columns` words, row after row. A number cell is an `i32` ([`ABSENT`] when the row does not
//! have it). A text cell is the offset in the file of a UTF-8 text ended by 0 (0 when the row does not have it).

use std::collections::BTreeMap;

/// The file of the tables that only the studio writes.
pub const TABLES_FILE: &str = "tables.bin";
/// The tables that the plugin writes too: each one has its file.
pub const FEATURES_FILE: &str = "features.bin";
pub const MACHINE_FILE: &str = "machine/moves.bin";
/// The names of the new maps: a file next to the files of the maps.
pub const MAP_NAMES_FILE: &str = "overworld/zone/names.bin";

/// The value of a number cell that a row does not have.
pub const ABSENT: i32 = i32::MIN;

const SIGNATURE: &[u8; 4] = b"G6TB";
const VERSION: u16 = 1;
const HEADER: usize = 8;
const ENTRY: usize = 40;
const NAME: usize = 32;

/// How the text of a table is written.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    /// Lines of values with commas. The first text is the line at the top of the file. `columns` says what each column is: `i` a
    /// number, `f` a number with three decimals (kept ×1000), `s` a text.
    Csv { header: &'static str, columns: &'static str },
    /// The statuses of the types: the header says how many columns a line has.
    Types,
    /// The natures: the column of the color is there only when a nature has one.
    Natures,
    /// The names of the maps: a number, then the name, which can have commas.
    Names,
    /// `[section]` and `key = value` lines. The first text is the comment at the top.
    Ini { comment: &'static str },
}

const TYPES_HEADER: &str = "id,name,colour_type,ja,ja_kanji,fr,it,de,es,ko";
const TYPES_OLD_HEADER: &str = "id,name,colour_type";
const NATURES_HEADER: &str = "number,attack,defense,special_attack,special_defense,speed,name,ja,ja_kanji,fr,it,de,es,ko";

fn form_of(path: &str) -> Option<Form> {
    let csv = |header, columns| Some(Form::Csv { header, columns });
    match path {
        "species/idle_effects.csv" => csv("# species,form,effect,frames,size,x,y,z. The form -1 is for all the forms. Gen6 Studio writes this file.", "iiiiiiii"),
        "species/egg_designs.csv" => csv("# species,form,design_species,design_form. The form -1 is for all the forms. Gen6 Studio writes this file.", "iiii"),
        "species/fusions.csv" => csv("# body,parts,fusion", "iii"),
        "choreography/species.csv" => csv("# move,species,form (-1: all),file", "iiii"),
        "battle/rest_camera.csv" => csv("# near,far,x,y,z,target_x,target_y,target_z", "iiiiiiii"),
        "hidden_item/items.csv" => csv("# number,item,map,tile_x,height,tile_z,respawn_rate,placed", "iiiiiiii"),
        "hidden_item/random.csv" => csv("# number,map,tile_x,height,tile_z,mirage,item1,item2,item3,item4,item5,item6", "iiiiiiiiiiii"),
        "berry_tree/trees.csv" => csv("# number,item,count,map,tile_x,height,tile_z", "iiiiiii"),
        "training/bags.csv" => csv("# number,kind,effect,strength,points,message", "iiifii"),
        "static/encounters.csv" => csv("# number,species,form,level,item,shiny,gender,ability,kind,background,ground,animation", "iiiiiiiiiiii"),
        "static/gifts.csv" => csv("# number,species,form,level,shiny,ability,nature,item,gender,egg_place,move,iv x6,contest x6", "iiiiiiiiiiiiiiiiiiiiiii"),
        "machine/moves.csv" => csv("# machine,move", "ii"),
        "status/reaction.csv" => csv("# The reactions of the status conditions: key,value.", "si"),
        "status/custom.csv" => csv("# Status condition added in Gen6 Studio.", "ss"),
        "type/types.csv" => Some(Form::Types),
        "nature/natures.csv" => Some(Form::Natures),
        "overworld/zone/names.csv" => Some(Form::Names),
        "features.ini" => Some(Form::Ini { comment: "; The settings of the plugin that Gen6 Studio changes. 1 = on, 0 = off." }),
        "rom.ini" => Some(Form::Ini { comment: "; Written by Gen6 Studio (the page Menu). The plugin reads it when the game starts." }),
        _ => {
            let shop = path.strip_prefix("shop/")?.strip_suffix(".csv")?;
            match shop.split_once('/')? {
                ("pokemon", _) => csv("# species,form,level,price", "iiii"),
                _ => csv("# number,price (0: the price of the game)", "ii"),
            }
        }
    }
}

/// The file that keeps a table, and the name of its section. `None` for a path that is not a table.
pub fn place(path: &str) -> Option<(&'static str, &str)> {
    form_of(path)?;
    let name = path.rsplit_once('.')?.0;
    let file = match path {
        "features.ini" => FEATURES_FILE,
        "machine/moves.csv" => MACHINE_FILE,
        "overworld/zone/names.csv" => MAP_NAMES_FILE,
        _ => TABLES_FILE,
    };
    Some((file, name))
}

/// True for a file that keeps tables.
pub fn is_table_file(path: &str) -> bool {
    [TABLES_FILE, FEATURES_FILE, MACHINE_FILE, MAP_NAMES_FILE].contains(&path)
}

/// The path of the text of a section.
pub fn path_of(name: &str) -> Option<String> {
    ["csv", "ini"].iter().map(|extension| format!("{name}.{extension}")).find(|path| form_of(path).is_some())
}

/// A cell of a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cell {
    Number(i32),
    Text(String),
    Absent,
}

pub type Rows = Vec<Vec<Cell>>;

/// The values of a line, with the quotes of the CSV files.
fn split(line: &str) -> Vec<String> {
    let mut values = vec![String::new()];
    let (mut quoted, mut letters) = (false, line.chars().peekable());
    while let Some(letter) = letters.next() {
        let value = values.len() - 1;
        match letter {
            '"' if quoted && letters.peek() == Some(&'"') => {
                values[value].push('"');
                letters.next();
            }
            '"' if quoted => quoted = false,
            '"' if values[value].is_empty() => quoted = true,
            ',' if !quoted => values.push(String::new()),
            _ => values[value].push(letter),
        }
    }
    values
}

fn quote(value: &str) -> String {
    if value.contains([',', '"']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

fn number(value: &str, decimals: bool) -> Option<i32> {
    let value = value.trim();
    if decimals {
        let found: f64 = value.parse().ok()?;
        return found.is_finite().then(|| (found * 1000.0).round() as i32);
    }
    value.parse().ok().filter(|&found| found != ABSENT)
}

/// A row of typed cells. `None` when a number is not one: the line is left out, as the readers of the text do.
fn row(values: &[String], columns: &str) -> Option<Vec<Cell>> {
    if values.len() > columns.len() {
        return None;
    }
    values
        .iter()
        .zip(columns.chars())
        .map(|(value, kind)| match kind {
            's' => Some(Cell::Text(value.clone())),
            _ if value.trim().is_empty() => Some(Cell::Absent),
            _ => number(value, kind == 'f').map(Cell::Number),
        })
        .collect()
}

fn columns_of(form: Form) -> &'static str {
    match form {
        Form::Csv { columns, .. } => columns,
        Form::Types => "isisssssss",
        Form::Natures => "iiiiiisssssssss",
        Form::Names => "is",
        Form::Ini { .. } => "sss",
    }
}

/// The rows of the text of a table.
pub fn rows_of(path: &str, text: &str) -> Option<Rows> {
    let form = form_of(path)?;
    let columns = columns_of(form);
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let lines = text.lines().map(str::trim_end).filter(|line| !line.trim().is_empty());
    let rows = match form {
        Form::Ini { .. } => {
            let mut section = String::new();
            lines
                .map(str::trim)
                .filter(|line| !line.starts_with([';', '#']))
                .filter_map(|line| {
                    if let Some(name) = line.strip_prefix('[') {
                        section = name.trim_end_matches(']').trim().to_string();
                        return None;
                    }
                    let (key, value) = line.split_once('=')?;
                    Some(vec![Cell::Text(section.clone()), Cell::Text(key.trim().to_string()), Cell::Text(value.trim().to_string())])
                })
                .collect()
        }
        Form::Names => lines.filter_map(|line| line.split_once(',').and_then(|(map, name)| Some(vec![Cell::Number(number(map, false)?), Cell::Text(name.to_string())]))).collect(),
        Form::Types | Form::Natures => {
            // The header is not a row: a line of values starts with a number.
            lines.filter(|line| line.starts_with(|letter: char| letter.is_ascii_digit())).filter_map(|line| row(&split(line), columns)).collect()
        }
        Form::Csv { .. } => lines.filter(|line| !line.trim_start().starts_with('#')).filter_map(|line| row(&split(line), columns)).collect(),
    };
    Some(rows)
}

/// The text of the rows of a table.
pub fn text_of(path: &str, rows: &Rows) -> Option<String> {
    let form = form_of(path)?;
    let columns = columns_of(form);
    let value = |cell: &Cell, kind: char| match cell {
        Cell::Number(found) if kind == 'f' => format!("{:.3}", f64::from(*found) / 1000.0).trim_end_matches('0').trim_end_matches('.').to_string(),
        Cell::Number(found) => found.to_string(),
        Cell::Text(text) => quote(text),
        Cell::Absent => String::new(),
    };
    // The cells at the end of a row that it does not have are not written.
    let line = |row: &[Cell]| -> String {
        let used = row.iter().rposition(|cell| *cell != Cell::Absent).map_or(0, |last| last + 1);
        row[..used].iter().zip(columns.chars()).map(|(cell, kind)| value(cell, kind)).collect::<Vec<_>>().join(",")
    };
    let mut text = String::new();
    match form {
        Form::Ini { comment } => {
            text = format!("{comment}\n");
            let mut section = None;
            for row in rows {
                let [Cell::Text(name), Cell::Text(key), Cell::Text(found)] = row.as_slice() else { continue };
                if section != Some(name) {
                    if !name.is_empty() {
                        text += &format!("[{name}]\n");
                    }
                    section = Some(name);
                }
                text += &format!("{key} = {found}\n");
            }
            return Some(text);
        }
        Form::Names => {
            for row in rows {
                if let [Cell::Number(map), Cell::Text(name)] = row.as_slice() {
                    text += &format!("{map},{name}\n");
                }
            }
            return Some(text);
        }
        Form::Csv { header, .. } => text += header,
        Form::Types => text += if !rows.is_empty() && rows.iter().all(|row| row.iter().skip(3).all(|cell| *cell == Cell::Absent)) { TYPES_OLD_HEADER } else { TYPES_HEADER },
        Form::Natures => {
            text += NATURES_HEADER;
            if rows.iter().any(|row| row.len() > 14 && row[14] != Cell::Absent) {
                text += ",color";
            }
        }
    }
    text.push('\n');
    for row in rows {
        text += &line(row);
        text.push('\n');
    }
    Some(text)
}

/// The sections of a table file.
pub type Sections = BTreeMap<String, Rows>;

/// Reads a table file. A section that the studio does not know is left out.
pub fn parse(bytes: &[u8]) -> Result<Sections, String> {
    let bad = || "The file of the tables is not right.".to_string();
    let half = |at: usize| bytes.get(at..at + 2).map(|b| usize::from(u16::from_le_bytes([b[0], b[1]]))).ok_or_else(bad);
    let word = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).ok_or_else(bad);
    let ended = |from: &[u8]| String::from_utf8_lossy(&from[..from.iter().position(|&b| b == 0).unwrap_or(from.len())]).into_owned();
    if bytes.get(..4) != Some(SIGNATURE.as_slice()) || half(4)? != usize::from(VERSION) {
        return Err(bad());
    }
    let mut sections = Sections::new();
    for index in 0..half(6)? {
        let entry = HEADER + ENTRY * index;
        let name = ended(bytes.get(entry..entry + NAME).ok_or_else(bad)?);
        let (offset, rows, width) = (word(entry + NAME)? as usize, half(entry + NAME + 4)?, half(entry + NAME + 6)?);
        let Some(form) = path_of(&name).and_then(|path| form_of(&path)) else { continue };
        let kinds: Vec<char> = columns_of(form).chars().collect();
        let mut found = Rows::with_capacity(rows);
        for r in 0..rows {
            let mut row = Vec::with_capacity(width);
            for c in 0..width {
                let cell = word(offset + 4 * (r * width + c))?;
                row.push(match kinds.get(c) {
                    Some('s') if cell == 0 => Cell::Absent,
                    Some('s') => Cell::Text(ended(bytes.get(cell as usize..).ok_or_else(bad)?)),
                    _ if cell as i32 == ABSENT => Cell::Absent,
                    _ => Cell::Number(cell as i32),
                });
            }
            found.push(row);
        }
        sections.insert(name, found);
    }
    Ok(sections)
}

/// The bytes of a table file.
pub fn to_bytes(sections: &Sections) -> Vec<u8> {
    let layout: Vec<(&String, &Rows, usize, Vec<bool>)> = sections
        .iter()
        .map(|(name, rows)| {
            let width = rows.iter().map(Vec::len).max().unwrap_or(0);
            let texts = path_of(name).and_then(|path| form_of(&path)).map_or_else(Vec::new, |form| columns_of(form).chars().map(|kind| kind == 's').collect());
            (name, rows, width, texts)
        })
        .collect();
    let mut offset = HEADER + ENTRY * layout.len();
    let mut texts_at = offset + layout.iter().map(|(_, rows, width, _)| 4 * rows.len() * width).sum::<usize>();
    let mut out = SIGNATURE.to_vec();
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&(layout.len() as u16).to_le_bytes());
    for (name, rows, width, _) in &layout {
        let mut bytes = [0u8; NAME];
        let length = name.len().min(NAME - 1);
        bytes[..length].copy_from_slice(&name.as_bytes()[..length]);
        out.extend_from_slice(&bytes);
        out.extend_from_slice(&(offset as u32).to_le_bytes());
        out.extend_from_slice(&(rows.len() as u16).to_le_bytes());
        out.extend_from_slice(&(*width as u16).to_le_bytes());
        offset += 4 * rows.len() * width;
    }
    let mut texts: Vec<u8> = Vec::new();
    for (_, rows, width, is_text) in &layout {
        for row in rows.iter() {
            for column in 0..*width {
                let cell = match row.get(column) {
                    Some(Cell::Number(found)) => *found as u32,
                    Some(Cell::Text(text)) => {
                        let at = texts_at as u32;
                        texts.extend_from_slice(text.as_bytes());
                        texts.push(0);
                        texts_at += text.len() + 1;
                        at
                    }
                    _ if is_text.get(column) == Some(&true) => 0,
                    _ => ABSENT as u32,
                };
                out.extend_from_slice(&cell.to_le_bytes());
            }
        }
    }
    out.extend(texts);
    out
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn a_table_is_read_back() {
        let tables = [
            ("training/bags.csv", "# number,kind,effect,strength,points,message\n1,2,3,1.25,4,5\n"),
            ("species/idle_effects.csv", "# species,form,effect,frames,size,x,y,z. The form -1 is for all the forms. Gen6 Studio writes this file.\n25,-1,723\n"),
            ("type/types.csv", "id,name,colour_type,ja,ja_kanji,fr,it,de,es,ko\n19,\"A, b\",3,,,Son,,,,\n"),
            ("overworld/zone/names.csv", "537,A town, again\n"),
            ("rom.ini", "; Written by Gen6 Studio (the page Menu). The plugin reads it when the game starts.\n[rom]\nname = x\n[menu]\ndisabled = 1\n"),
            ("shop/money/0.csv", "# number,price (0: the price of the game)\n"),
        ];
        let sections: Sections = tables.iter().map(|(path, text)| (place(path).unwrap().1.to_string(), rows_of(path, text).unwrap())).collect();
        let read = parse(&to_bytes(&sections)).unwrap();
        for (path, text) in tables {
            assert_eq!(text_of(path, &read[place(path).unwrap().1]).unwrap(), text, "{path}");
        }
        assert!(parse(b"G6TB").is_err());
        assert_eq!(place("species/data/1_0.bin"), None);
    }
}
