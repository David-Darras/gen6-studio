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

//! Fills the species of a pack from a file of extra data that was read from another game: the machines, the moves by level, the
//! egg moves, the texts and the notes about what this game cannot have yet.
//!
//! Usage: `apply_extras <pack> <file of extras> <new pack> [pack of icons] [folder of cries]`
//!
//! The file of extras is JSON: for each name of a species, `tm` (the 16 bytes of the machine bits, in hexadecimal), `level` (a list
//! of `[move, level]`), `egg` (a list of moves), `texts` and `notes`. The pack is not changed: the new pack is a new file.

use gen6_pack::pack::{Move, SpeciesExtras};
use gen6_pack::{pack, Pack};
use std::collections::BTreeMap;
use std::path::Path;

fn run(args: &[String]) -> Result<String, String> {
    let mut pack = Pack::open(Path::new(&args[0]))?;
    let text = std::fs::read_to_string(&args[1]).map_err(|e| format!("{}: {e}", args[1]))?;
    let extras: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let mut done = 0;
    for species in &mut pack.species {
        let Some(value) = extras.get(&species.name) else { continue };
        let mut data = pack::from_hex(&species.data)?;
        let tm = pack::from_hex(value["tm"].as_str().ok_or("tm")?)?;
        data[0x28..0x38].copy_from_slice(&tm);
        species.data = pack::to_hex(&data);
        species.moves = value["level"]
            .as_array()
            .ok_or("level")?
            .iter()
            .map(|pair| Move { id: pair[0].as_u64().unwrap_or(0) as u16, level: pair[1].as_u64().unwrap_or(1) as u8 })
            .collect();
        let texts: BTreeMap<String, BTreeMap<String, String>> = serde_json::from_value(value["texts"].clone()).map_err(|e| e.to_string())?;
        let mut entry = SpeciesExtras::default();
        entry.texts = texts;
        entry.egg_moves = value["egg"].as_array().ok_or("egg")?.iter().map(|m| m.as_u64().unwrap_or(0) as u16).collect();
        entry.notes = value["notes"].as_array().ok_or("notes")?.iter().filter_map(|n| n.as_str().map(str::to_string)).collect();
        pack.extras.insert(species.name.clone(), entry);
        done += 1;
    }
    // The icons of the species come from a pack of icons, when one is given.
    let mut icons = 0;
    if let Some(icon_pack) = args.get(3) {
        let from = Pack::open(Path::new(icon_pack))?;
        for icon in &from.icons {
            let gen6_pack::Ref::Key(name) = &icon.species else { continue };
            if icon.form != 0 || !pack.species.iter().any(|s| &s.name == name) || pack.icons.iter().any(|i| i.species == icon.species && i.form == 0) {
                continue;
            }
            let Some(bytes) = from.icon_files.get(&icon.file) else { continue };
            pack.icon_files.insert(icon.file.clone(), bytes.clone());
            pack.icons.push(icon.clone());
            icons += 1;
        }
    }
    // The cries: the files `<key of the name>.bin` of a folder.
    let mut cries = 0;
    if let Some(folder) = args.get(4) {
        for species in &pack.species {
            let key = pack::cry_key(&species.name);
            if let Ok(bytes) = std::fs::read(Path::new(folder).join(format!("{key}.bin"))) {
                pack.cry_files.insert(key, bytes);
                cries += 1;
            }
        }
    }
    pack.check()?;
    for file in pack.files.clone() {
        let bytes = pack.read_file(&file.file)?;
        pack.file_data.insert(file.file.clone(), bytes);
    }
    let source = pack.clone();
    pack.save_with_models(Path::new(&args[2]), &mut |name| source.read_model(name))?;
    Ok(format!("{done} species filled, {icons} icons and {cries} cries added."))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 3 {
        eprintln!("Usage: apply_extras <pack> <file of extras> <new pack> [pack of icons] [folder of cries]");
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
