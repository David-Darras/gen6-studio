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

//! Makes the Pokédex pictures of the species of a pack from their 3D models.
//!
//! Usage: `make_pictures <pack file> <romfs dump> <new pack file>`
//!
//! The pictures go in the new pack file, with everything else of the pack. The dump gives the format of the files of the pictures.

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 4 {
        eprintln!("Usage: make_pictures <pack file> <romfs dump> <new pack file>");
        std::process::exit(2);
    }
    match gen6_species::make_pack_pictures(std::path::Path::new(&args[1]), &args[2], std::path::Path::new(&args[3])) {
        Ok(count) => println!("{count} species got their pictures."),
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(1);
        }
    }
}
