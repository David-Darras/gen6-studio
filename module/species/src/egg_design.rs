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

//! The design of the Egg of a species: the model and the icon that its Egg shows.
//!
//! The list is the file `species/egg_designs.csv` of the SD card. Each line is `species,form,design_species,design_form`: the form -1 is
//! for all the forms. The Egg of the species shows the model and the icon of the design, which can be any species of the game or of a
//! pack (for example an Egg model that a pack added as a species). The plugin uses each line of the file.

/// The file of the list, in the folder of Gen6 Studio on the SD card.
pub const PATH: &str = "species/egg_designs.csv";

/// The most lines that a list holds: the plugin reads this number of lines.
pub const MAX_ENTRIES: usize = 256;

/// The design of the Egg of a species or of one form of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub species: u16,
    /// The form of the Egg, or -1 for all the forms.
    pub form: i16,
    pub design_species: u16,
    pub design_form: u8,
}

/// The list of the designs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct List {
    pub entries: Vec<Entry>,
}

impl List {
    /// Reads the text of the file. A line that is not valid is skipped.
    pub fn parse(text: &str) -> List {
        let entries = text
            .lines()
            .filter_map(|line| {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    return None;
                }
                let mut parts = line.split(',').map(str::trim);
                let species = parts.next()?.parse::<u16>().ok().filter(|&species| species > 0)?;
                let form = parts.next()?.parse::<i16>().ok().filter(|&form| (-1..=255).contains(&form))?;
                let design_species = parts.next()?.parse::<u16>().ok().filter(|&species| species > 0)?;
                let design_form = parts.next()?.parse::<u8>().ok()?;
                if parts.next().is_some() {
                    return None;
                }
                Some(Entry { species, form, design_species, design_form })
            })
            .take(MAX_ENTRIES)
            .collect();
        List { entries }
    }

    /// The text of the file.
    pub fn text(&self) -> String {
        let mut text = String::from("# species,form,design_species,design_form. The form -1 is for all the forms. Gen6 Studio writes this file.\n");
        for entry in &self.entries {
            text.push_str(&format!("{},{},{},{}\n", entry.species, entry.form, entry.design_species, entry.design_form));
        }
        text
    }

    /// The entry of a species and a form: the one of the form first, then the one for all the forms. The plugin does the same.
    pub fn find(&self, species: usize, form: usize) -> Option<Entry> {
        let of = |wanted: i16| self.entries.iter().find(|entry| usize::from(entry.species) == species && entry.form == wanted).copied();
        of(i16::try_from(form).ok()?).or_else(|| of(-1))
    }

    /// Gives a species and a form their entry (a new one, or the one that is there). False when the list is full.
    pub fn set(&mut self, entry: Entry) -> bool {
        if let Some(old) = self.entries.iter_mut().find(|old| old.species == entry.species && old.form == entry.form) {
            *old = entry;
            return true;
        }
        if self.entries.len() >= MAX_ENTRIES {
            return false;
        }
        self.entries.push(entry);
        true
    }

    /// Takes away the entry of a species and a form.
    pub fn remove(&mut self, species: u16, form: i16) {
        self.entries.retain(|entry| !(entry.species == species && entry.form == form));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_gives_the_same_list_back() {
        let mut list = List::default();
        assert!(list.set(Entry { species: 25, form: -1, design_species: 490, design_form: 0 }));
        assert!(list.set(Entry { species: 25, form: 2, design_species: 700, design_form: 1 }));
        assert_eq!(List::parse(&list.text()), list);
    }

    #[test]
    fn the_form_of_the_egg_has_the_priority() {
        let list = List::parse("25,-1,490,0\n25,2,700,1\nwrong line\n");
        assert_eq!(list.entries.len(), 2);
        assert_eq!(list.find(25, 2).map(|e| e.design_species), Some(700));
        assert_eq!(list.find(25, 0).map(|e| e.design_species), Some(490));
        assert_eq!(list.find(26, 0), None);
    }

    #[test]
    fn the_list_holds_the_plugin_limit() {
        let mut list = List::default();
        for species in 1..=MAX_ENTRIES as u16 {
            assert!(list.set(Entry { species, form: -1, design_species: 1, design_form: 0 }));
        }
        assert!(!list.set(Entry { species: 999, form: -1, design_species: 1, design_form: 0 }));
    }
}
