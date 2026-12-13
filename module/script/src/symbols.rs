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

//! The names of the Pawn text that the user changes, and the search in a text.
//!
//! The Pawn text is made from the code with names that are made up (`func_1D2C`, `local1`). The user gives them better names: a
//! function has one name in the whole file, a variable or a label one name in its function. The names are kept on the computer, one
//! file for each script (`script_names/<kind>_<number>.csv`). They change nothing in the script.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// The new names: for the function of a name (empty for a function of the file) and the made-up name, the name of the user.
pub type Renames = BTreeMap<(String, String), String>;

/// The words of the language: they are not names.
const KEYWORDS: &[&str] = &["if", "else", "while", "do", "for", "switch", "case", "default", "return", "goto", "break", "continue", "new"];

/// The words of a line that can be names, with the place of each one. The comments, the texts and the numbers have none.
fn words(line: &str) -> Vec<(usize, &str)> {
    let bytes = line.as_bytes();
    let part = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let (mut found, mut at) = (Vec::new(), 0);
    while at < bytes.len() {
        if bytes[at..].starts_with(b"//") {
            break;
        }
        if bytes[at] == b'"' {
            at += 1 + bytes[at + 1..].iter().position(|&b| b == b'"').map_or(bytes.len(), |end| end + 1);
        } else if part(bytes[at]) {
            let from = at;
            while at < bytes.len() && part(bytes[at]) {
                at += 1;
            }
            if !bytes[from].is_ascii_digit() && !KEYWORDS.contains(&&line[from..at]) {
                found.push((from, &line[from..at]));
            }
        } else {
            at += 1;
        }
    }
    found
}

/// The function of each line, by its made-up name: empty between the functions.
pub fn scopes(lines: &[String]) -> Vec<String> {
    let mut now = String::new();
    lines
        .iter()
        .map(|line| {
            if !line.starts_with(' ') && line.ends_with('{') {
                now = line.split('(').next().unwrap_or_default().to_string();
            }
            let scope = now.clone();
            if line == "}" {
                now.clear();
            }
            scope
        })
        .collect()
}

/// The names of the functions of the file, as they are made up.
fn functions(lines: &[String]) -> BTreeSet<String> {
    scopes(lines).into_iter().filter(|scope| !scope.is_empty()).collect()
}

/// True when a word of a line is the name of a call.
fn is_call(line: &str, at: usize, word: &str) -> bool {
    line[at + word.len()..].starts_with('(')
}

/// The lines with the names of the user.
pub fn renamed(lines: &[String], renames: &Renames) -> Vec<String> {
    if renames.is_empty() {
        return lines.to_vec();
    }
    let functions = functions(lines);
    lines
        .iter()
        .zip(scopes(lines))
        .map(|(line, scope)| {
            let mut out = line.clone();
            // From the end of the line: the places of the words before stay right.
            for (at, word) in words(line).into_iter().rev() {
                let key = if functions.contains(word) {
                    (String::new(), word.to_string())
                } else if is_call(line, at, word) {
                    // A function of the game keeps its name.
                    continue;
                } else {
                    (scope.clone(), word.to_string())
                };
                if let Some(new) = renames.get(&key) {
                    out.replace_range(at..at + word.len(), new);
                }
            }
            out
        })
        .collect()
}

/// What a word of the shown text is: its key in the names of the user. None for a function of the game or a word outside every
/// function. `plain` are the lines with the made-up names, `row` the line of the word.
pub fn key_of(plain: &[String], renames: &Renames, row: usize, word: &str) -> Option<(String, String)> {
    let scope = scopes(plain).get(row)?.clone();
    if words(word).first().map(|w| w.1) != Some(word) {
        return None;
    }
    // A name that the user gave.
    if let Some((key, _)) = renames.iter().find(|((function, _), new)| *new == word && (function.is_empty() || *function == scope)) {
        return Some(key.clone());
    }
    if functions(plain).contains(word) {
        return Some((String::new(), word.to_string()));
    }
    let line = plain.get(row)?;
    let native = words(line).iter().any(|&(at, w)| w == word && is_call(line, at, w));
    (!scope.is_empty() && !native).then(|| (scope, word.to_string()))
}

/// Gives a name of the user to a key, or takes it away with an empty name. An error tells why the name cannot be used.
pub fn rename(plain: &[String], renames: &mut Renames, key: &(String, String), new: &str) -> Result<(), String> {
    let new = new.trim();
    if new.is_empty() || new == key.1 {
        renames.remove(key);
        return Ok(());
    }
    if renames.get(key).is_some_and(|now| now == new) {
        return Ok(());
    }
    if words(new).first().map(|w| w.1) != Some(new) {
        return Err("A name has letters, digits and underlines, and does not start with a digit.".to_string());
    }
    // The name must not be there yet, where the old one is.
    let shown = renamed(plain, renames);
    let used = shown.iter().zip(scopes(plain)).any(|(line, scope)| (key.0.is_empty() || scope == key.0) && words(line).iter().any(|w| w.1 == new));
    if used || functions(plain).contains(new) || renames.iter().any(|((function, _), name)| function.is_empty() && name == new) || crate::natives::find(new).is_some() {
        return Err(format!("The name {new} is used already."));
    }
    renames.insert(key.clone(), new.to_string());
    Ok(())
}

/// The places of a word of a line, each one a whole word (the number of its first character).
pub fn word_places(line: &str, word: &str) -> Vec<usize> {
    words(line).into_iter().filter(|w| w.1 == word).map(|(at, _)| line[..at].chars().count()).collect()
}

/// The places of a search in a text, without regard to the case: the line and the number of its first character.
pub fn search<'a>(lines: impl Iterator<Item = &'a str>, query: &str) -> Vec<(usize, usize)> {
    let needle = query.to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    lines
        .enumerate()
        .flat_map(|(row, line)| {
            let line = line.to_lowercase();
            line.match_indices(&needle).map(|(at, _)| (row, line[..at].chars().count())).collect::<Vec<_>>()
        })
        .collect()
}

/// Reads the names of a script.
pub fn load(path: &Path) -> Renames {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    text.lines()
        .filter_map(|line| {
            let mut fields = line.split(',');
            Some(((fields.next()?.to_string(), fields.next()?.to_string()), fields.next()?.to_string()))
        })
        .collect()
}

/// Writes the names of a script; the file goes when there is none.
pub fn save(path: &Path, renames: &Renames) -> Result<(), String> {
    if renames.is_empty() {
        let _ = std::fs::remove_file(path);
        return Ok(());
    }
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    }
    let text: String = renames.iter().map(|((function, name), new)| format!("{function},{name},{new}\n")).collect();
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod test {
    use super::*;

    fn text() -> Vec<String> {
        ["// func_1 is here", "func_1(arg1) {", "    local1 = get_flag(arg1); // arg1", "    goto L0010;", "L0010:", "    return 0;", "}", "", "func_2() {", "    local1 = func_1(3);", "}"].iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_function_is_renamed_everywhere_and_a_variable_in_its_function() {
        let (plain, mut names) = (text(), Renames::new());
        let function = key_of(&plain, &names, 9, "func_1").unwrap();
        assert_eq!(function, (String::new(), "func_1".to_string()));
        rename(&plain, &mut names, &function, "give_potion").unwrap();
        let variable = key_of(&plain, &names, 2, "local1").unwrap();
        rename(&plain, &mut names, &variable, "has_it").unwrap();
        let shown = renamed(&plain, &names);
        assert_eq!(shown[1], "give_potion(arg1) {");
        assert_eq!(shown[9], "    local1 = give_potion(3);", "the variable of the other function keeps its name");
        assert_eq!(shown[2], "    has_it = get_flag(arg1); // arg1");
        assert_eq!(shown[0], plain[0], "a comment keeps its words");
        // A new name of the shown name, then the made-up name again.
        assert_eq!(key_of(&plain, &names, 9, "give_potion"), Some(function.clone()));
        rename(&plain, &mut names, &function, "give_item").unwrap();
        assert_eq!(renamed(&plain, &names)[1], "give_item(arg1) {");
        rename(&plain, &mut names, &function, "").unwrap();
        assert_eq!(renamed(&plain, &names)[1], "func_1(arg1) {");
    }

    #[test]
    fn a_name_that_is_used_and_a_function_of_the_game_are_refused() {
        let (plain, mut names) = (text(), Renames::new());
        let variable = key_of(&plain, &names, 2, "local1").unwrap();
        for wrong in ["arg1", "func_2", "if", "3d", "two words", "get_flag"] {
            assert!(rename(&plain, &mut names, &variable, wrong).is_err(), "{wrong}");
        }
        assert_eq!(key_of(&plain, &names, 2, "get_flag"), None);
        assert_eq!(key_of(&plain, &names, 0, "here"), None);
    }

    #[test]
    fn the_names_are_kept_in_a_file() {
        let folder = std::env::temp_dir().join(format!("sango_names_{}", std::process::id()));
        let path = folder.join("field_1.csv");
        let names: Renames = [((String::new(), "func_1".to_string()), "heal".to_string()), (("func_1".to_string(), "arg1".to_string()), "who".to_string())].into();
        save(&path, &names).unwrap();
        assert_eq!(load(&path), names);
        save(&path, &Renames::new()).unwrap();
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_search_finds_every_place() {
        let lines = ["Set_Flag(1);", "set_flag(set_flag)"];
        assert_eq!(search(lines.into_iter(), "set_flag"), [(0, 0), (1, 0), (1, 9)]);
        assert!(search(lines.into_iter(), "").is_empty());
        assert_eq!(word_places("a = aa + a;", "a"), [0, 9]);
    }
}
