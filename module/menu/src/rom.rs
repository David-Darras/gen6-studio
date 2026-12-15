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

//! The file `rom.ini` that the plugin reads, and the list of the entries of its menu (`menu_tree.txt`) that the plugin writes.

/// The file of the maker of the ROM, in the folder of the studio.
pub const ROM_FILE: &str = "rom.ini";
/// The credits that the splash screen shows under the author.
pub const CREDITS: usize = 3;
/// The ways that the plugin can hide.
pub const MAX_HIDDEN: usize = 64;
/// The most letters of a line of the splash screen that is not the name or the version.
pub const TEXT_LETTERS: usize = 40;
/// The most letters of the name of the ROM (big letters: more would leave the screen) and of the version.
pub const NAME_LETTERS: usize = 24;
pub const VERSION_LETTERS: usize = 15;
/// The separator of the pages in a way.
pub const SEPARATOR: &str = " > ";

/// What the maker of the ROM chooses.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RomSetup {
    pub name: String,
    pub version: String,
    pub author: String,
    pub credits: [String; CREDITS],
    /// The ways of the entries and of the pages that the player does not see.
    pub hidden: Vec<String>,
    /// True when the menu never opens in the game.
    pub menu_disabled: bool,
}

impl RomSetup {
    /// True when nothing is chosen: the file is not needed.
    pub fn is_empty(&self) -> bool {
        *self == RomSetup::default()
    }

    /// True when this way, or a page of its way, is hidden.
    pub fn is_hidden(&self, path: &str) -> bool {
        self.hidden.iter().any(|hidden| path == hidden || path.strip_prefix(hidden.as_str()).is_some_and(|rest| rest.starts_with(SEPARATOR)))
    }

    /// True when this way itself is in the list (a way inside a hidden page is not).
    pub fn is_listed(&self, path: &str) -> bool {
        self.hidden.iter().any(|hidden| hidden == path)
    }

    /// Shows or hides a way. A hidden page takes the ways inside it out of the list: they are hidden with it.
    pub fn set_hidden(&mut self, path: &str, hide: bool) {
        if hide {
            if !self.is_listed(path) {
                let inside = format!("{path}{SEPARATOR}");
                self.hidden.retain(|other| !other.starts_with(&inside));
                self.hidden.push(path.to_string());
            }
        } else {
            self.hidden.retain(|other| other != path);
        }
    }

    /// Reads the text of `rom.ini`. A line that is not understood is left out.
    pub fn parse(text: &str) -> RomSetup {
        let mut setup = RomSetup::default();
        let mut section = String::new();
        let mut numbered: Vec<(usize, String)> = Vec::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
                continue;
            }
            if let Some(name) = line.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
                section = name.trim().to_ascii_lowercase();
                continue;
            }
            let Some((key, value)) = line.split_once('=') else { continue };
            let key = key.trim().to_ascii_lowercase();
            let value = value.trim().to_string();
            match (section.as_str(), key.as_str()) {
                ("rom", "name") => setup.name = value,
                ("rom", "version") => setup.version = value,
                ("rom", "author") => setup.author = value,
                ("rom", _) => {
                    if let Some(number) = key.strip_prefix("credit").and_then(|n| n.parse::<usize>().ok()) {
                        if (1..=CREDITS).contains(&number) {
                            setup.credits[number - 1] = value;
                        }
                    }
                }
                ("menu", "disabled") => setup.menu_disabled = matches!(value.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"),
                ("menu", _) => {
                    if let Some(number) = key.strip_prefix("hide").and_then(|n| n.parse::<usize>().ok()) {
                        if !value.is_empty() {
                            numbered.push((number, value));
                        }
                    }
                }
                _ => {}
            }
        }
        numbered.sort_by_key(|(number, _)| *number);
        setup.hidden = numbered.into_iter().map(|(_, path)| path).collect();
        setup
    }

    /// The text of `rom.ini`.
    pub fn format(&self) -> String {
        let mut text = String::from("; Written by Sango Studio (the page Menu). The plugin reads it when the game starts.\n");
        let credits: Vec<(usize, &String)> = self.credits.iter().enumerate().filter(|(_, credit)| !credit.is_empty()).collect();
        if !self.name.is_empty() || !self.version.is_empty() || !self.author.is_empty() || !credits.is_empty() {
            text.push_str("[rom]\n");
            for (key, value) in [("name", &self.name), ("version", &self.version), ("author", &self.author)] {
                if !value.is_empty() {
                    text.push_str(&format!("{key} = {value}\n"));
                }
            }
            for (place, credit) in credits {
                text.push_str(&format!("credit{} = {credit}\n", place + 1));
            }
        }
        if !self.hidden.is_empty() || self.menu_disabled {
            text.push_str("[menu]\n");
            if self.menu_disabled {
                text.push_str("disabled = 1\n");
            }
            for (place, path) in self.hidden.iter().take(MAX_HIDDEN).enumerate() {
                text.push_str(&format!("hide{} = {path}\n", place + 1));
            }
        }
        text
    }
}

/// A line of the list of the menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    /// The way: the names of the pages, then the name of the entry, separated by `" > "`.
    pub path: String,
    pub is_page: bool,
    pub description: String,
}

impl Node {
    /// The name of the entry (the last part of the way).
    pub fn name(&self) -> &str {
        self.path.rsplit(SEPARATOR).next().unwrap_or(&self.path)
    }

    /// The number of the pages above the entry.
    pub fn depth(&self) -> usize {
        self.path.matches(SEPARATOR).count()
    }

    /// The way of the page that holds the entry (empty for the first page).
    pub fn parent(&self) -> &str {
        self.path.rsplit_once(SEPARATOR).map_or("", |(parent, _)| parent)
    }
}

/// Reads `menu_tree.txt`. A way that is twice is listed once.
pub fn parse_tree(text: &str) -> Vec<Node> {
    let mut nodes: Vec<Node> = Vec::new();
    for line in text.lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let mut parts = line.splitn(3, '\t');
        let (Some(path), Some(kind)) = (parts.next(), parts.next()) else { continue };
        if nodes.iter().any(|node| node.path == path) {
            continue;
        }
        nodes.push(Node { path: path.to_string(), is_page: kind == "page", description: parts.next().unwrap_or("").trim().to_string() });
    }
    nodes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_round_trips() {
        let mut setup = RomSetup { name: "My ROM".into(), version: "1.2".into(), author: "Alice".into(), ..Default::default() };
        setup.credits[1] = "Music by Carol".into();
        setup.set_hidden("Cheats", true);
        setup.set_hidden("Overworld > Location > Teleport", true);
        setup.menu_disabled = true;
        assert_eq!(RomSetup::parse(&setup.format()), setup);
    }

    #[test]
    fn a_hidden_page_hides_what_is_inside() {
        let mut setup = RomSetup::default();
        setup.set_hidden("Overworld > Location > Teleport", true);
        setup.set_hidden("Overworld", true);
        // The page takes the way inside it out of the list.
        assert_eq!(setup.hidden, vec!["Overworld".to_string()]);
        assert!(setup.is_hidden("Overworld > Location"));
        assert!(!setup.is_hidden("Overworld Extras"));
        setup.set_hidden("Overworld", false);
        assert!(setup.hidden.is_empty());
    }

    #[test]
    fn an_empty_choice_is_empty() {
        assert!(RomSetup::parse("; nothing\n").is_empty());
    }

    #[test]
    fn the_tree_reads_pages_and_entries() {
        let text = "# Sango menu tree\nOverworld\tpage\tApplications\nOverworld > Teleport\tentry\tGo to a map\nOverworld > Teleport\tentry\t\n";
        let nodes = parse_tree(text);
        assert_eq!(nodes.len(), 2);
        assert!(nodes[0].is_page && nodes[0].depth() == 0 && nodes[0].parent().is_empty());
        assert_eq!((nodes[1].name(), nodes[1].depth(), nodes[1].parent()), ("Teleport", 1, "Overworld"));
    }
}
