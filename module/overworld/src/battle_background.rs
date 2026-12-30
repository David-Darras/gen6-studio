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

//! The pictures of the battle backgrounds of Omega Ruby and Alpha Sapphire, for the maps that X and Y take from them.
//!
//! A background is made of pieces (the ground, the plate under the Pokémon, the far ground, the back), one file of an archive
//! for each piece. Both pairs of games give the same name to the models of the same piece. Each piece of X and Y that Omega
//! Ruby and Alpha Sapphire also have gets a new file after the last one of the archive, with the models of the other pair.
//! The plugin reads it in place of the piece of the game while the player is on a map of the list.
//!
//! The files of the folder `battle/oras_background`:
//! - `<file>.bin`: a new file of the archive, and `index.bin` with their numbers and sizes;
//! - `pairs.bin`: the number of pairs, then for each one the piece of the game and its new file (16 bits each);
//! - `maps.bin`: the number of maps, then the number of each map (16 bits each).

use std::collections::BTreeMap;
use std::path::Path;

use gen6_core::model_version::{convert, XY};

/// The archive of the battle backgrounds in each pair of games.
const XY_ARCHIVE: &str = "a/1/4/6";
const ORAS_ARCHIVE: &str = "a/1/3/6";
/// The kinds of pieces, as the names of the models give them: ground, plate, far ground, back.
const KINDS: [u8; 4] = [b'G', b'O', b'F', b'B'];
/// The places of the parts in a file of several models are multiples of this.
const ALIGNMENT: usize = 0x80;

fn plain(file: &[u8]) -> Result<Vec<u8>, String> {
    if file.first() == Some(&0x11) {
        gen6_core::lz::decompress(file)
    } else {
        Ok(file.to_vec())
    }
}

/// The kind and the name of a piece: the shortest name `btl_<kind>_<name>` of its models.
fn piece_of(data: &[u8]) -> Option<(u8, String)> {
    let mut best: Option<(u8, String)> = None;
    for at in 0..data.len().saturating_sub(6) {
        if &data[at..at + 4] != b"btl_" || !KINDS.contains(&data[at + 4]) || data[at + 5] != b'_' {
            continue;
        }
        let name: String = data[at + 6..].iter().take_while(|&&c| c.is_ascii_alphanumeric() || c == b'_').map(|&c| char::from(c)).collect();
        if name.is_empty() || name.ends_with("_t") {
            continue;
        }
        if best.as_ref().is_none_or(|(_, other)| name.len() < other.len()) {
            best = Some((data[at + 4], name));
        }
    }
    // The names of the plates end with _m.
    best.map(|(kind, name)| match name.strip_suffix("_m") {
        Some(short) if kind == b'O' => (kind, short.to_string()),
        _ => (kind, name),
    })
}

/// A model file in the form of X and Y. Another part stays.
fn for_x_y(part: &[u8]) -> Result<Vec<u8>, String> {
    if part.starts_with(b"BCH\0") {
        convert(part, XY)
    } else {
        Ok(part.to_vec())
    }
}

/// The piece `source` of Omega Ruby and Alpha Sapphire in the form of the piece `own` of X and Y.
fn piece_for_x_y(source: &[u8], own: &[u8]) -> Result<Vec<u8>, String> {
    if !own.starts_with(b"BG") {
        return for_x_y(source);
    }
    let parts = gen6_core::bundle::split(source)?.1;
    if parts.len() != gen6_core::bundle::split(own)?.1.len() {
        return Err("The two games do not give this piece the same parts.".into());
    }
    let mut pack = own.to_vec();
    for (index, part) in parts.iter().enumerate() {
        let mut new = for_x_y(part)?;
        new.resize(new.len().next_multiple_of(ALIGNMENT), 0);
        pack = gen6_core::bundle::replace_part_with(&pack, index, &new, ALIGNMENT)?;
    }
    Ok(pack)
}

/// The numbers of a list file: a count, then the numbers (16 bits each).
fn read_list(path: &Path) -> Vec<u16> {
    let data = std::fs::read(path).unwrap_or_default();
    data.chunks_exact(2).skip(1).map(|b| u16::from_le_bytes([b[0], b[1]])).collect()
}

fn write_list(path: &Path, count: usize, numbers: &[u16]) -> Result<(), String> {
    let mut data = (count as u16).to_le_bytes().to_vec();
    data.extend(numbers.iter().flat_map(|number| number.to_le_bytes()));
    gen6_core::write_whole(path, &data).map_err(|e| format!("{}: {e}", path.display()))
}

/// Makes the files of the pictures from the dumps of the two games, in `folder`. Gives the number of pieces.
fn write_pieces(x_y: &Path, oras: &Path, folder: &Path) -> Result<usize, String> {
    let x_y = gen6_core::Garc::open(&x_y.join(XY_ARCHIVE))?;
    let oras = gen6_core::Garc::open(&oras.join(ORAS_ARCHIVE))?;
    let mut sources = BTreeMap::new();
    for number in 0..oras.file_count() {
        let Some(data) = oras.first_file(number).and_then(|file| plain(file).ok()) else { continue };
        if let Some(piece) = piece_of(&data) {
            sources.entry(piece).or_insert(data);
        }
    }
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let mut index = Vec::new();
    let mut pairs = Vec::new();
    for number in 0..x_y.file_count() {
        let Some(raw) = x_y.first_file(number) else { continue };
        let Ok(own) = plain(raw) else { continue };
        let Some(source) = piece_of(&own).and_then(|piece| sources.get(&piece)) else { continue };
        // A piece that cannot be converted stays the one of the game.
        let Ok(made) = piece_for_x_y(source, &own) else { continue };
        // The file is compressed when the one of the game is.
        let bytes = if raw.first() == Some(&0x11) { gen6_core::lz::compress_lz11(&made) } else { made };
        let new = x_y.file_count() + index.len();
        let path = folder.join(format!("{new}.bin"));
        gen6_core::write_whole(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        index.push((new as u32, bytes.len() as u32));
        pairs.extend([number as u16, new as u16]);
    }
    let mut data = (index.len() as u32).to_le_bytes().to_vec();
    data.extend(index.iter().flat_map(|(file, size)| [file.to_le_bytes(), size.to_le_bytes()].concat()));
    let path = folder.join("index.bin");
    gen6_core::write_whole(&path, &data).map_err(|e| format!("{}: {e}", path.display()))?;
    write_list(&folder.join("pairs.bin"), pairs.len() / 2, &pairs)?;
    Ok(index.len())
}

/// Gives the map `map` of X and Y the pictures of the battles of Omega Ruby and Alpha Sapphire. `x_y` and `oras` are the
/// folders of the files of the two games.
pub fn bring(x_y: &Path, oras: &Path, sd: &str, map: usize) -> Result<(), String> {
    let folder = Path::new(sd).join("battle").join("oras_background");
    if read_list(&folder.join("pairs.bin")).is_empty() {
        write_pieces(x_y, oras, &folder)?;
    }
    let mut maps = read_list(&folder.join("maps.bin"));
    if !maps.contains(&(map as u16)) {
        maps.push(map as u16);
        write_list(&folder.join("maps.bin"), maps.len(), &maps)?;
    }
    Ok(())
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn a_piece_has_the_name_of_its_shortest_model() {
        assert_eq!(piece_of(b"..btl_G_kusa_t\0btl_G_kusa_obj\0btl_G_kusa\0"), Some((b'G', "kusa".into())));
        assert_eq!(piece_of(b"btl_O_do_0_m\0"), Some((b'O', "do_0".into())));
        assert_eq!(piece_of(b"btl_V_iwa1\0nothing"), None);
    }
}
