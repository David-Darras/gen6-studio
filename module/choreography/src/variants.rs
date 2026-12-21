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

//! The choreography variants of a species: a move can have another choreography when a given species uses it. A variant is a whole
//! choreography file of the SD card (from the number 3000), listed in `choreography/species.csv` with its move, its species and its
//! form (-1 for all the forms). The plugin plays it for the move when the attacker is of the species.

use crate::link;
use crate::move_choreography::MoveChoreography;
use gen6_core::{Dump, Garc, SdCard};

/// The list of the variants on the SD card, one line `move,species,form,file` for each.
pub const LIST: &str = "choreography/species.csv";

/// The first number of a variant file: after the files of the game and of the new moves.
pub const FIRST_FILE: usize = 3000;

/// The most variants that the plugin reads.
pub const MOST: usize = 128;

/// A choreography of a move for a species.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Variant {
    pub move_id: usize,
    pub species: usize,
    /// None for all the forms.
    pub form: Option<usize>,
    pub file: usize,
}

/// The variants that a list says. A line that is not valid is skipped.
pub fn parse(text: &str) -> Vec<Variant> {
    text.lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .filter_map(|line| {
            let mut parts = line.split(',').map(str::trim);
            let move_id = parts.next()?.parse().ok().filter(|&m| m > 0)?;
            let species = parts.next()?.parse().ok().filter(|&s| s > 0)?;
            let form: i64 = parts.next()?.parse().ok()?;
            let file = parts.next()?.parse().ok().filter(|&f| f > 0)?;
            Some(Variant { move_id, species, form: usize::try_from(form).ok(), file })
        })
        .collect()
}

/// The variants of the SD card.
pub fn read(sd: &SdCard) -> Vec<Variant> {
    sd.read(LIST).map_or_else(Vec::new, |bytes| parse(&String::from_utf8_lossy(&bytes)))
}

/// Writes the list of the variants. An empty list removes the file.
fn write(sd: &SdCard, variants: &[Variant]) -> Result<(), String> {
    if variants.is_empty() {
        return sd.remove(LIST).map(|_| ());
    }
    let mut text = String::from("# move,species,form (-1: all),file\n");
    for v in variants {
        let form = v.form.map_or(-1, |f| f as i64);
        text.push_str(&format!("{},{},{form},{}\n", v.move_id, v.species, v.file));
    }
    sd.write(LIST, text.as_bytes()).map(|_| ())
}

/// The choreography that a move has now: the one of the SD card, else the one of the game.
pub fn of_move(sd: &SdCard, dump: &Dump, move_id: usize) -> Result<MoveChoreography, String> {
    if let Some(found) = link::read(sd, move_id) {
        return Ok(found);
    }
    let garc = Garc::open(&dump.archive(crate::ARCHIVE))?;
    let bytes = garc.first_file_decompressed(link::file_of_move(move_id)).ok_or_else(|| format!("The move {move_id} has no choreography."))?;
    MoveChoreography::parse(&bytes)
}

/// Makes a variant: a copy of the choreography of the move. Gives its file.
pub fn create(sd: &SdCard, dump: &Dump, move_id: usize, species: usize, form: Option<usize>) -> Result<usize, String> {
    let mut variants = read(sd);
    if variants.iter().any(|v| v.move_id == move_id && v.species == species && v.form == form) {
        return Err("This move already has a choreography for this species.".to_string());
    }
    if variants.len() >= MOST {
        return Err(format!("The game reads {MOST} variants at most."));
    }
    let file = variants.iter().map(|v| v.file + 1).max().unwrap_or(FIRST_FILE).max(FIRST_FILE);
    let mut choreography = of_move(sd, dump, move_id)?;
    choreography.fit_header();
    sd.write(&link::path_of_file(file), &choreography.to_bytes())?;
    variants.push(Variant { move_id, species, form, file });
    write(sd, &variants)?;
    Ok(file)
}

/// Removes the variant of a file, and its file.
pub fn delete(sd: &SdCard, file: usize) -> Result<(), String> {
    let mut variants = read(sd);
    variants.retain(|v| v.file != file);
    write(sd, &variants)?;
    sd.remove(&link::path_of_file(file)).map(|_| ())
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn the_list_is_read_back_and_a_bad_line_is_skipped() {
        let read = parse("# comment\n1,25,-1,3000\nbad\n0,25,-1,3001\n1,25,1,3002\n");
        assert_eq!(read, vec![Variant { move_id: 1, species: 25, form: None, file: 3000 }, Variant { move_id: 1, species: 25, form: Some(1), file: 3002 }]);
    }
}
