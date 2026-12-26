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

//! Makes a pack of the icons of the types.
//!
//! Usage: `make_type_icon_pack <folder of the icons> <pack file> <name> [credit]`. The name of the pack file without its ending is the
//! id of the pack. The folder has one `<number>.png` picture of
//! 50 x 20 pixels for each type of the game, from `0.png` (Normal) to `17.png` (Fairy): the English icons. A folder with the name
//! of a language (`fr`, `ja`, ...) has the icons of that language, with the same names.

use gen6_core::Clim;
use gen6_pack::pack::{FileKind, PackFile, GAME_TYPE_COUNT};
use gen6_pack::Pack;
use std::path::Path;

fn build(folder: &Path, out: &Path, name: &str, credit: &str) -> Result<(), String> {
    let id = out.file_stem().and_then(|stem| stem.to_str()).ok_or("The pack file needs a name.")?.to_string();
    let mut pack = Pack { id, name: name.into(), version: "1.0".into(), credit: credit.into(), ..Pack::default() };
    // The English icons have no folder.
    let languages = gen6_core::text::LANGUAGES.iter().map(|language| language.folder).filter(|&language| language != "en" && folder.join(language).is_dir());
    for (language, id) in std::iter::once("").chain(languages).flat_map(|language| (0..GAME_TYPE_COUNT).map(move |id| (language, id))) {
        let path = folder.join(language).join(format!("{id}.png"));
        let picture = image::open(&path).map_err(|e| format!("{}: {e}", path.display()))?.to_rgba8();
        if picture.dimensions() != (50, 20) {
            return Err(format!("{}: the picture must be 50 x 20 pixels.", path.display()));
        }
        let (file, target) = match language {
            "" => (format!("type-{id}.bclim"), id.to_string()),
            _ => (format!("type-{language}-{id}.bclim"), format!("{language}/{id}")),
        };
        pack.file_data.insert(file.clone(), Clim::from_rgba4(50, 20, picture.as_raw())?.to_bytes());
        pack.files.push(PackFile { kind: FileKind::TypeIcon, label: format!("Type {target}"), target, file, games: None });
    }
    pack.check()?;
    pack.save(out)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 || args.len() > 5 {
        eprintln!("Usage: make_type_icon_pack <folder of the icons> <pack file> <name> [credit]");
        std::process::exit(2);
    }
    let credit = args.get(4).map(String::as_str).unwrap_or("");
    if let Err(message) = build(Path::new(&args[1]), Path::new(&args[2]), &args[3], credit) {
        eprintln!("{message}");
        std::process::exit(1);
    }
}
