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

//! Repairs the outline of the models of a pack that an older importer wrote (see `gen6_modelport::outline`).
//!
//! Usage: `fix_outline <pack> <new pack>`
//!
//! The pack is not changed: the repaired pack is written to a new file. The models go one by one, so that they never sit in memory
//! together.

use gen6_pack::Pack;
use std::path::Path;

fn run(args: &[String]) -> Result<String, String> {
    let mut pack = Pack::open(Path::new(&args[0]))?;
    // The files that the pack replaces are read now: writing a pack needs their bytes.
    for file in pack.files.clone() {
        let bytes = pack.read_file(&file.file)?;
        pack.file_data.insert(file.file.clone(), bytes);
    }
    let source = pack.clone();
    let mut models = source.models();
    let (mut repaired, mut total) = (0usize, 0usize);
    pack.save_with_models(Path::new(&args[1]), &mut |name| {
        let mut files = models(name)?;
        total += 1;
        if let Some(fixed) = gen6_modelport::outline::repair(&files[0])? {
            files[0] = fixed;
            repaired += 1;
        }
        Ok(files)
    })?;
    Ok(format!("{repaired} of {total} models repaired."))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 2 {
        eprintln!("Usage: fix_outline <pack> <new pack>");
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
