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

//! The rules of CSV for the texts: a value with a comma, a quote or a line break is in quotes, and a quote inside the
//! quotes is written twice.

/// Writes a value with quotes when it needs them.
pub fn quote(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

/// Reads a CSV file that the user chose. A spreadsheet program can write the file in another way than the studio: see [`decode`].
pub fn read_file(path: impl AsRef<std::path::Path>) -> Result<String, String> {
    let path = path.as_ref();
    std::fs::read(path).map(|bytes| decode(&bytes)).map_err(|error| format!("{}: {error}", path.display()))
}

/// Writes a CSV file for the user. The mark at the start tells a spreadsheet program that the text is UTF-8: without it, the letters with
/// accents are wrong in the program, and in the file when the program saves it.
pub fn write_file(path: impl AsRef<std::path::Path>, text: impl AsRef<str>) -> std::io::Result<()> {
    std::fs::write(path, [b"\xEF\xBB\xBF", text.as_ref().as_bytes()].concat())
}

/// The text of a CSV file, as the studio writes it: UTF-8, with a comma between the values and a point in the decimal numbers. A spreadsheet
/// program can add a mark at the start, use the Windows characters, or (in French, for example) put a semicolon between the values and a
/// comma in the decimal numbers.
pub fn decode(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let text = match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => bytes.iter().map(|&byte| windows_character(byte)).collect(),
    };
    let header = text.lines().find(|line| !line.trim().is_empty()).unwrap_or("");
    if header.contains(';') && !header.contains(',') {
        with_commas(&text)
    } else {
        text
    }
}

/// A character of the Windows table 1252.
fn windows_character(byte: u8) -> char {
    const HIGH: &[char] = &[
        '\u{20AC}', '\u{81}', '\u{201A}', '\u{192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}', '\u{2C6}', '\u{2030}', '\u{160}', '\u{2039}', '\u{152}', '\u{8D}',
        '\u{17D}', '\u{8F}', '\u{90}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}', '\u{2DC}', '\u{2122}', '\u{161}', '\u{203A}',
        '\u{153}', '\u{9D}', '\u{17E}', '\u{178}',
    ];
    (byte as usize).checked_sub(0x80).and_then(|place| HIGH.get(place)).copied().unwrap_or(byte as char)
}

/// Puts commas in place of the semicolons between the values.
fn with_commas(text: &str) -> String {
    fn put(out: &mut String, value: &str, was_quoted: bool) {
        let is_digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
        match value.split_once(',') {
            Some((whole, part)) if !was_quoted && is_digits(whole.trim_start_matches('-')) && is_digits(part) => *out += &format!("{whole}.{part}"),
            _ => *out += &quote(value),
        }
    }
    let mut out = String::with_capacity(text.len());
    let (mut value, mut is_open, mut was_quoted) = (String::new(), false, false);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if is_open && chars.peek() == Some(&'"') => {
                chars.next();
                value.push('"');
            }
            '"' if is_open => is_open = false,
            '"' if value.is_empty() && !was_quoted => (is_open, was_quoted) = (true, true),
            ';' | '\n' if !is_open => {
                let has_return = c == '\n' && value.ends_with('\r');
                if has_return {
                    value.pop();
                }
                put(&mut out, &value, was_quoted);
                out.push_str(if c == ';' { "," } else if has_return { "\r\n" } else { "\n" });
                value.clear();
                was_quoted = false;
            }
            _ => value.push(c),
        }
    }
    put(&mut out, &value, was_quoted);
    out
}

/// Cuts CSV text into records of fields. A field in quotes can have commas, line breaks and quotes (written twice).
/// Gives each record with the number of the line where it starts.
pub fn records(text: &str) -> Result<Vec<(usize, Vec<String>)>, String> {
    let mut out = Vec::new();
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut was_quoted = false;
    let mut line = 1;
    let mut start = 1;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => quoted = false,
                _ => {
                    if c == '\n' {
                        line += 1;
                    }
                    field.push(c);
                }
            }
            continue;
        }
        match c {
            '"' if field.is_empty() && !was_quoted => {
                quoted = true;
                was_quoted = true;
            }
            '"' => return Err(format!("Line {line}: a quote is in the middle of a field.")),
            ',' => {
                fields.push(std::mem::take(&mut field));
                was_quoted = false;
            }
            '\r' => {}
            '\n' => {
                fields.push(std::mem::take(&mut field));
                was_quoted = false;
                out.push((start, std::mem::take(&mut fields)));
                line += 1;
                start = line;
            }
            _ => {
                if was_quoted {
                    return Err(format!("Line {line}: text after the closing quote."));
                }
                field.push(c);
            }
        }
    }
    if quoted {
        return Err(format!("Line {start}: a quote is not closed."));
    }
    if !field.is_empty() || !fields.is_empty() || was_quoted {
        fields.push(field);
        out.push((start, fields));
    }
    Ok(out)
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn a_file_of_a_spreadsheet_program_is_the_same_text() {
        let own = "number,name,rate\n1,\"a, b\",0.5\n2,\"say \"\"x\"\"\",-12.25\n";
        assert_eq!(decode(own.as_bytes()), own, "a file of the studio does not change");
        assert_eq!(decode(&[b"\xEF\xBB\xBF", own.as_bytes()].concat()), own);
        assert_eq!(decode("number;name;rate\n1;a, b;0,5\n2;\"say \"\"x\"\"\";-12,25\n".as_bytes()), own);
        // The Windows characters and the Windows line ends.
        assert_eq!(decode(b"# id;name\r\n1;Pok\xE9mon \x9C\r\n"), "# id,name\r\n1,Pok\u{E9}mon \u{153}\r\n");
        // A text in quotes that looks like a decimal number stays a text.
        assert_eq!(decode(b"a;b\n\"1,5\";c\n"), "a,b\n\"1,5\",c\n");
    }

    #[test]
    fn the_quotes_and_the_line_breaks_are_kept() {
        let text = "a,\"b,c\",\"d \"\"e\"\"
f\",g
h,i,j,k,l
";
        let found = records(text).unwrap();
        assert_eq!(found[0], (1, vec!["a".to_string(), "b,c".to_string(), "d \"e\"
f".to_string(), "g".to_string()]));
        assert_eq!(found[1].0, 3);
        assert_eq!(found[1].1.len(), 5);
        assert_eq!(quote("d \"e\"
f"), "\"d \"\"e\"\"
f\"");
        assert_eq!(quote("plain"), "plain");
        assert!(records("a,\"b").is_err());
        assert!(records("a,b\"c").is_err());
    }

    /// A file that the studio writes for a spreadsheet program is read back with the same text.
    #[test]
    fn a_written_file_is_read_back() {
        let path = std::env::temp_dir().join(format!("gen6_csv_file_{}.csv", std::process::id()));
        super::write_file(&path, "id,name\n1,Pokémon é\n").unwrap();
        assert!(std::fs::read(&path).unwrap().starts_with(b"\xEF\xBB\xBFid"));
        assert_eq!(super::read_file(&path).unwrap(), "id,name\n1,Pokémon é\n");
        let _ = std::fs::remove_file(&path);
    }
}
