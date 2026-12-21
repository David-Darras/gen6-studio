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

//! The Male and Female entries of the species list.
//!
//! A species shows `<Name>-Male` (its form 0) and `<Name>-Female` only when a form of a pack is bound to a gender (see `PackForm::gender`): the
//! user made it with "+ New species", to give the females their own stats. That form shows the female icon, picture and model of the
//! species. The other species have one entry; their female model, icon and picture are choices of the tabs.

use crate::extras;
use gen6_pack::pack::Gender;

/// True when a form of a pack is bound to a gender for the species: its normal form is then the males.
pub fn splits(species: usize) -> bool {
    extras::gender_form(species, Gender::Female).is_some() || extras::gender_form(species, Gender::Male).is_some()
}

/// The name of a form for the list: `Pyroar-Male` for the normal form of a species that splits.
pub fn entry_name(species: usize, form: usize) -> String {
    if form == 0 && splits(species) {
        return format!("{}-Male", gen6_species_base::species_name(species));
    }
    gen6_species_base::species_form_name(species, form)
}

/// What the icon, the picture and the model of a form show: the form, and the gender when the form belongs to one. A form that belongs to a gender
/// shows the assets of that gender of the normal form.
pub fn assets(species: usize, form: usize) -> (usize, Option<bool>) {
    match extras::form_gender(species, form) {
        Some(Gender::Female) => (0, Some(true)),
        Some(Gender::Male) => (0, Some(false)),
        None => (form, None),
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn only_a_species_with_a_form_for_a_gender_shows_male_and_female() {
        let _guard = extras::set_for_test(gen6_pack::Table::default());
        assert!(!splits(668));
        assert_eq!(entry_name(668, 0), "Pyroar");
        extras::set_genders_for_test(vec![(668, 1, Gender::Female)]);
        assert!(splits(668));
        assert_eq!(entry_name(668, 0), "Pyroar-Male");
        assert_eq!(assets(668, 1), (0, Some(true)));
        assert_eq!(assets(668, 0), (0, None));
        assert_eq!(entry_name(1, 0), "Bulbasaur");
        assert_eq!(entry_name(678, 1), "Meowstic-Female");
        extras::set_genders_for_test(Vec::new());
    }

    #[test]
    fn the_list_has_the_entries_of_the_genders_after_a_form_is_made() {
        let guard = extras::set_for_test(gen6_pack::Table::default());
        let names = |species: usize| crate::read_list_entries(None, &gen6_ui::Session::default()).iter().filter(|e| e.species == species).map(|e| e.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(668), vec!["Pyroar".to_string()]);
        let form = gen6_pack::table::FormRecord { species: 668, form: 1, model_form: 0, data: vec![9; 0x50], mega: gen6_pack::table::MegaCondition::Never, gender: Some(Gender::Female) };
        drop(guard);
        let _table = extras::set_for_test(gen6_pack::Table { species: Vec::new(), forms: vec![form] });
        extras::set_genders_for_test(vec![(668, 1, Gender::Female)]);
        assert_eq!(names(668), vec!["Pyroar-Male".to_string(), "Pyroar-Female".to_string()]);
        extras::set_genders_for_test(Vec::new());
    }
}
