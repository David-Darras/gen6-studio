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

//! Converts sound files into cry files of the game.
//!
//! Usage: `convert_cries <folder of WAV or MP3 files> <new folder>`
//!
//! Each file `<key>.mp3` or `<key>.wav` becomes `<key>.bin`. A sound that lasts too long is cut at the longest length that fits.

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("Usage: convert_cries <folder> <new folder>");
        std::process::exit(2);
    }
    std::fs::create_dir_all(&args[2]).expect("the new folder");
    let (mut done, mut cut, mut failed) = (0, 0, Vec::new());
    for entry in std::fs::read_dir(&args[1]).expect("the folder").flatten() {
        let path = entry.path();
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if ext != "mp3" && ext != "wav" {
            continue;
        }
        let name = path.file_stem().unwrap().to_string_lossy().to_string();
        let result = std::fs::read(&path).map_err(|e| e.to_string()).and_then(|bytes| gen6_cry::sound::read(&bytes)).and_then(|sound| {
            let mut made = gen6_cry::sound::resample(&sound, 32728);
            let mut built = gen6_cry::archive::build_archive(&made);
            while built.len() > gen6_cry::MAX_ARCHIVE_BYTES && made.samples.len() > 1000 {
                let keep = made.samples.len() * 9 / 10;
                made.samples.truncate(keep);
                built = gen6_cry::archive::build_archive(&made);
                cut += 1;
            }
            std::fs::write(format!("{}/{name}.bin", args[2]), built).map_err(|e| e.to_string())
        });
        match result {
            Ok(()) => done += 1,
            Err(e) => failed.push(format!("{name}: {e}")),
        }
    }
    println!("{done} cries converted, {cut} cuts, {} failed.", failed.len());
    for f in failed {
        println!("{f}");
    }
}
