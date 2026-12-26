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

//! Puts several packs in one pack.
//!
//! Usage: `merge_packs <output file> <name> <version> [replaces=<id>]... <pack file>...`
//!
//! The new pack has the id of the first pack, so its installation updates that pack. The installation removes the other packs, whose
//! content is in the new one, and the packs of `replaces=` (older versions of the same content). For the same icon, the last pack of the command line wins. The forms and the files of a pack for X and Y
//! stay for X and Y only: Omega Ruby and Alpha Sapphire have them already.

use gen6_pack::pack::{ModelReader, Pack, PackIcon};
use std::collections::HashMap;
use std::path::Path;

/// A name for the picture that no other icon of the pack uses.
fn free_name(pack: &Pack, wanted: &str) -> String {
    (1..).map(|k| if k == 1 { wanted.to_string() } else { format!("{wanted}-{k}") }).find(|name| !pack.icon_files.contains_key(name)).unwrap_or_default()
}

/// Adds the icon, in place of the icon that the pack has for the same Pokémon.
fn add_icon(pack: &mut Pack, icon: &PackIcon, png: Vec<u8>) {
    if let Some(place) = pack.icons.iter().position(|i| (&i.species, i.form, i.game_file) == (&icon.species, icon.form, icon.game_file)) {
        let old = pack.icons.remove(place);
        if pack.icons.iter().all(|i| i.file != old.file) {
            pack.icon_files.remove(&old.file);
        }
    }
    let file = free_name(pack, &icon.file);
    pack.icon_files.insert(file.clone(), png);
    pack.icons.push(PackIcon { file, ..icon.clone() });
}

fn run(output: &Path, name: &str, version: &str, files: &[String]) -> Result<(), String> {
    let (older, files): (Vec<&String>, Vec<&String>) = files.iter().partition(|arg| arg.starts_with("replaces="));
    let packs = files.iter().map(|file| Pack::open(Path::new(file))).collect::<Result<Vec<Pack>, String>>()?;
    let first = packs.first().ok_or("There is no pack.")?;
    let mut merged = Pack { id: first.id.clone(), name: name.to_string(), version: version.to_string(), author: first.author.clone(), license: first.license.clone(), ..Pack::default() };
    merged.replaces = older.iter().map(|arg| arg["replaces=".len()..].to_string()).collect();
    let mut owner: HashMap<String, usize> = HashMap::new();
    for (place, pack) in packs.iter().enumerate() {
        if pack.id != merged.id {
            merged.replaces.push(pack.id.clone());
        }
        for old in pack.replaces.iter().filter(|old| **old != merged.id) {
            merged.replaces.push(old.clone());
        }
        if !pack.credit.is_empty() {
            merged.credit += &format!("{}{}: {}", if merged.credit.is_empty() { "" } else { "\n" }, pack.name, pack.credit);
        }
        for model in pack.model_names() {
            if owner.insert(model.clone(), place).is_some() {
                return Err(format!("Two packs have a model with the name '{model}'."));
            }
        }
        for form in &pack.forms {
            if merged.forms.iter().any(|f| f.species == form.species && f.form == form.form) {
                return Err(format!("Two packs have the form {} of {:?}.", form.form, form.species));
            }
            merged.forms.push(gen6_pack::pack::PackForm { games: form.games.or(pack.games), ..form.clone() });
        }
        for file in &pack.files {
            merged.files.push(gen6_pack::pack::PackFile { games: file.games.or(pack.games), ..file.clone() });
            merged.file_data.insert(file.file.clone(), pack.read_file(&file.file)?);
        }
        for icon in &pack.icons {
            let png = pack.icon_files.get(&icon.file).ok_or_else(|| format!("The pack '{}' has no picture '{}'.", pack.id, icon.file))?;
            add_icon(&mut merged, icon, png.clone());
        }
        merged.species.extend(pack.species.iter().cloned());
        merged.fusions.extend(pack.fusions.iter().cloned());
        merged.extras.extend(pack.extras.clone());
        merged.kept_models.extend(pack.kept_models.iter().cloned());
        merged.borrowed_models.extend(pack.borrowed_models.clone());
        merged.replacements.extend(pack.replacements.iter().cloned());
        merged.item_icons.extend(pack.item_icons.iter().cloned());
        merged.item_icon_files.extend(pack.item_icon_files.clone());
        merged.cry_files.extend(pack.cry_files.clone());
        merged.picture_files.extend(pack.picture_files.clone());
    }
    merged.check()?;
    let mut readers: HashMap<usize, ModelReader> = HashMap::new();
    merged.save_with_models(output, &mut |model| {
        let place = *owner.get(model).ok_or_else(|| format!("Unknown model {model}."))?;
        if let std::collections::hash_map::Entry::Vacant(entry) = readers.entry(place) {
            entry.insert(packs[place].model_reader()?);
        }
        readers.get_mut(&place).ok_or("The pack is not open.")?.read(model)
    })?;
    println!("{}: {} species, {} forms, {} models, {} icons, {} files; replaces {:?}", output.display(), merged.species.len(), merged.forms.len(), merged.model_names().len(), merged.icons.len(), merged.files.len(), merged.replaces);
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 6 {
        eprintln!("Usage: merge_packs <output file> <name> <version> [replaces=<id>]... <pack file> <pack file>...");
        std::process::exit(2);
    }
    if let Err(message) = run(Path::new(&args[1]), &args[2], &args[3], &args[4..]) {
        eprintln!("{message}");
        std::process::exit(1);
    }
}
