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

//! Gives the materials of the models of a pack the kind of outline and the see-through parts of their source (see `gen6_modelport::outline`): an older
//! converter took the kind of its template, so the layers of the eyes had lines around them.
//!
//! Usage: `set_outline <folder a of Ultra Moon> <pack> <new pack>`
//!
//! The pack is not changed: the new pack is written to a new file. A model that does not come from Ultra Moon stays as it is.

use gen6_core::Garc;
use gen6_modelport::{gen7, gen7_model, outline};
use gen6_pack::Pack;
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// The archive of the models in the folder of Ultra Moon.
const MODELS: &str = "0/9/4";

/// The pictures and the kinds of the materials of a model of the source.
struct SourceModel {
    pictures: HashSet<String>,
    kinds: HashMap<String, u32>,
    rims: HashMap<String, [u32; 4]>,
}

/// The models of the source.
fn source_models(folder: &Path) -> Result<Vec<SourceModel>, String> {
    let models = Garc::open(&folder.join(MODELS))?;
    let list = models.first_file_decompressed(0).ok_or("The list of the models is missing.")?;
    let table = gen7::Table::parse(&list, models.file_count())?;
    let mut out = Vec::new();
    for species in 1..=table.species_count() {
        for form in 0..64 {
            let Some(model) = table.model(species, form) else { break };
            let Some(file) = models.first_file_decompressed(1 + gen7::FILES_PER_MODEL * model) else { continue };
            // A form with no model of its own has an empty file.
            let Ok(looks) = gen7_model::outline_kinds(&file) else { continue };
            out.push(SourceModel { pictures: looks.pictures.into_iter().collect(), kinds: looks.kinds, rims: looks.rims });
        }
    }
    Ok(out)
}

/// The model of the source that a model comes from: it has all its materials and all their first pictures. Another source can use
/// the same numbers in its names, so the number alone does not say it.
fn source_of<'a>(sources: &'a [SourceModel], model: &gen6_core::model::Model) -> Option<&'a SourceModel> {
    if !model.materials.iter().any(|m| m.texture.starts_with("pm")) {
        return None;
    }
    sources.iter().find(|s| model.materials.iter().all(|m| s.kinds.contains_key(&m.name) && (!m.texture.starts_with("pm") || s.pictures.contains(&m.texture))))
}

fn run(args: &[String]) -> Result<String, String> {
    let sources = source_models(Path::new(&args[0]))?;
    let mut pack = Pack::open(Path::new(&args[1]))?;
    // The files that the pack replaces are read now: writing a pack needs their bytes.
    for file in pack.files.clone() {
        let bytes = pack.read_file(&file.file)?;
        pack.file_data.insert(file.file.clone(), bytes);
    }
    let source = pack.clone();
    let mut models = source.models();
    let (mut bubbles, mut changed, mut unknown, mut total) = (0usize, 0usize, 0usize, 0usize);
    pack.save_with_models(Path::new(&args[2]), &mut |name| {
        let mut files = models(name)?;
        total += 1;
        // The first file is a pack of files and its first entry is the model.
        let entry = *gen6_modelport::pc::entries(&files[0])?.first().ok_or("The pack of the model is empty.")?;
        let (start, length) = (entry.as_ptr() as usize - files[0].as_ptr() as usize, entry.len());
        let model = gen6_core::model::parse_model(entry)?;
        match source_of(&sources, &model) {
            Some(source) => {
                let entry = &mut files[0][start..start + length];
                if outline::set_kinds(entry, &source.kinds)? > 0 {
                    changed += 1;
                }
                if gen7_model::see_through_rim(entry, &source.rims)? > 0 {
                    bubbles += 1;
                    eprintln!("See-through: {name}");
                }
            }
            None => unknown += 1,
        }
        Ok(files)
    })?;
    Ok(format!("{changed} of {total} models changed, {bubbles} with a see-through part fixed, {unknown} not from Ultra Moon."))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 3 {
        eprintln!("Usage: set_outline <folder a of Ultra Moon> <pack> <new pack>");
        std::process::exit(2);
    }
    match run(&args) {
        Ok(message) => println!("{message}"),
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(1);
        }
    }
}
