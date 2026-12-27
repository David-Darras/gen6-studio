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

//! The textures of a model: the PICA texture formats (tiles in Morton order), the size limits, and the file of the textures (BCH).

use crate::bch::{self, Section, Strings};

/// A texture of the file: the name, the size, the PICA format, the number of mip levels and the pixels as the GPU reads them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Texture {
    pub name: String,
    pub width: usize,
    pub height: usize,
    pub format: u32,
    pub mips: u32,
    pub pixels: Vec<u8>,
}

/// The biggest texture, in pixels: 256 x 256.
pub const TEXTURE_LIMIT: usize = 256 * 256;
/// How much all the textures of a model may weigh, close to what the game ships for one Pokémon.
pub const TEXTURE_BUDGET: usize = 600 * 1024;
/// The video memory that a battle gives to the color textures of one Pokémon, in pixels: three textures of 256 x 256. The
/// game copies there, in 16 bits for each pixel, each texture that a material marks as a color (`$BakeTexture0` to `2`). It
/// does not check the size: a bigger model overwrites the textures of the Pokémon at the next place. No model of the game
/// is bigger.
pub const COLOUR_PIXELS: usize = 3 * 256 * 256;
/// A texture is not made smaller than this (a normal map that is too small turns the lighting into blocks), unless the
/// textures of the model cannot fit in another way.
pub const MIN_TEXTURE_DIM: usize = 128;

/// The bytes of a pixel for each PICA format (the compressed formats are left out: they are decompressed before a resize).
pub fn bytes_per_pixel(format: u32) -> Option<usize> {
    match format {
        0 => Some(4),
        1 => Some(3),
        2..=6 => Some(2),
        7..=9 => Some(1),
        _ => None,
    }
}

/// The place of the pixel (x, y) inside a tile of 8 x 8 pixels (the Morton order).
pub fn morton(x: usize, y: usize) -> usize {
    let mut index = 0;
    for bit in 0..3 {
        index |= ((y >> bit) & 1) << (2 * bit);
        index |= ((x >> bit) & 1) << (2 * bit + 1);
    }
    index
}

/// Tiles are stored column by column, each one in the Morton order. This turns tiled pixels into rows of pixels.
pub fn untile(data: &[u8], w: usize, h: usize, bpp: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h * bpp];
    for ty in (0..h).step_by(8) {
        for tx in (0..w).step_by(8) {
            let tile = ((tx / 8) * (h / 8) + ty / 8) * 64;
            for y in 0..8 {
                for x in 0..8 {
                    let src = (tile + morton(x, y)) * bpp;
                    let dst = ((ty + y) * w + tx + x) * bpp;
                    out[dst..dst + bpp].copy_from_slice(&data[src..src + bpp]);
                }
            }
        }
    }
    out
}

/// The opposite: rows of pixels become tiles.
pub fn tile(data: &[u8], w: usize, h: usize, bpp: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h * bpp];
    for ty in (0..h).step_by(8) {
        for tx in (0..w).step_by(8) {
            let base = ((tx / 8) * (h / 8) + ty / 8) * 64;
            for y in 0..8 {
                for x in 0..8 {
                    let dst = (base + morton(x, y)) * bpp;
                    let src = ((ty + y) * w + tx + x) * bpp;
                    out[dst..dst + bpp].copy_from_slice(&data[src..src + bpp]);
                }
            }
        }
    }
    out
}

/// The bits of each channel of a pixel of 16 bits, from the low bits.
fn channel_bits(format: u32) -> Option<&'static [u32]> {
    match format {
        2 => Some(&[1, 5, 5, 5]),
        3 => Some(&[5, 6, 5]),
        4 => Some(&[4, 4, 4, 4]),
        _ => None,
    }
}

/// The mean of two pixels, channel by channel.
fn mean(format: u32, first: &[u8], second: &[u8], out: &mut [u8]) {
    // LA4 has two channels in one byte: the mean of the whole byte moves one into the other.
    if format == 9 {
        let half = |shift: u32| (((first[0] >> shift) & 0xF) + ((second[0] >> shift) & 0xF) + 1) / 2;
        out[0] = half(4) << 4 | half(0);
        return;
    }
    let Some(bits) = channel_bits(format) else {
        for c in 0..out.len() {
            out[c] = ((first[c] as u32 + second[c] as u32 + 1) / 2) as u8;
        }
        return;
    };
    let (a, b) = (u16::from_le_bytes([first[0], first[1]]) as u32, u16::from_le_bytes([second[0], second[1]]) as u32);
    let (mut value, mut shift) = (0, 0);
    for &width in bits {
        let mask = (1 << width) - 1;
        value |= ((((a >> shift) & mask) + ((b >> shift) & mask) + 1) / 2) << shift;
        shift += width;
    }
    out.copy_from_slice(&(value as u16).to_le_bytes());
}

/// Halves one side of rows of pixels: the width of the rows, or else their number.
fn halve(linear: &[u8], w: usize, h: usize, format: u32, across: bool) -> (Vec<u8>, usize, usize) {
    let bpp = bytes_per_pixel(format).expect("a format that can be resized");
    let (nw, nh) = if across { (w / 2, h) } else { (w, h / 2) };
    let mut out = vec![0u8; nw * nh * bpp];
    for y in 0..nh {
        for x in 0..nw {
            let (first, second) = if across { (y * w + 2 * x, y * w + 2 * x + 1) } else { (2 * y * w + x, (2 * y + 1) * w + x) };
            let at = (y * nw + x) * bpp;
            mean(format, &linear[first * bpp..(first + 1) * bpp], &linear[second * bpp..(second + 1) * bpp], &mut out[at..at + bpp]);
        }
    }
    (out, nw, nh)
}

fn resizable(t: &Texture, min: usize) -> bool {
    bytes_per_pixel(t.format).is_some() && t.width.max(t.height) >= 2 * min && t.width.min(t.height) >= min
}

/// Turns a compressed texture into an uncompressed one (RGB8, or RGBA8 when it has an alpha channel). In battle, a
/// Pokémon model with large compressed textures damages the textures of the other Pokémon. An uncompressed texture also
/// can be made smaller to fit the limits.
fn decompress(t: &mut Texture) {
    let format = match t.format {
        0xc => 1,
        0xd => 0,
        _ => return,
    };
    let Some(picture) = gen6_core::model::decode_texture(t.format, t.width, t.height, &t.pixels) else { return };
    let Some(pixels) = gen6_core::model::encode_texture(format, t.width, t.height, &picture) else { return };
    (t.format, t.mips, t.pixels) = (format, 1, pixels);
}

/// Halves the longer side of a texture: a square one keeps its width.
fn shrink(t: &mut Texture) {
    let bpp = bytes_per_pixel(t.format).expect("a format that can be resized");
    // The rows run along the dimension that the header gives second: the untiled image is (h, w) and not (w, h).
    let lin = untile(&t.pixels, t.height, t.width, bpp);
    let (lin, new_h, new_w) = halve(&lin, t.height, t.width, t.format, t.height >= t.width);
    t.pixels = tile(&lin, new_h, new_w, bpp);
    t.width = new_w;
    t.height = new_h;
    t.mips = 1;
}

/// Makes the color textures of a model smaller until they fit [`COLOUR_PIXELS`].
pub fn fit_colour(textures: &mut [Texture], colour: &[String]) {
    let is_colour = |t: &Texture| colour.contains(&t.name);
    textures.iter_mut().filter(|t| is_colour(t)).for_each(decompress);
    for min in [MIN_TEXTURE_DIM, MIN_TEXTURE_DIM / 2] {
        while textures.iter().filter(|t| is_colour(t)).map(|t| t.width * t.height).sum::<usize>() > COLOUR_PIXELS {
            let biggest = textures.iter_mut().filter(|t| is_colour(t) && resizable(t, min)).max_by_key(|t| t.width * t.height);
            match biggest {
                Some(t) => shrink(t),
                None => break,
            }
        }
    }
}

/// Makes the textures smaller, the biggest first, until they fit the limits (the size of one, then the weight of all).
pub fn fit_budget(textures: &mut [Texture]) {
    fit_budget_to(textures, TEXTURE_BUDGET);
}

/// The same with another weight for all the textures.
pub fn fit_budget_to(textures: &mut [Texture], budget: usize) {
    textures.iter_mut().for_each(decompress);
    for i in 0..textures.len() {
        while textures[i].width * textures[i].height > TEXTURE_LIMIT && resizable(&textures[i], MIN_TEXTURE_DIM) {
            shrink(&mut textures[i]);
        }
    }
    // A model with many textures needs smaller ones.
    for min in [MIN_TEXTURE_DIM, MIN_TEXTURE_DIM / 2] {
        while textures.iter().map(|t| t.pixels.len()).sum::<usize>() > budget {
            let biggest = (0..textures.len()).filter(|&i| resizable(&textures[i], min)).max_by_key(|&i| textures[i].pixels.len());
            match biggest {
                Some(i) => shrink(&mut textures[i]),
                None => break,
            }
        }
    }
}

/// Writes the textures in the sections of a file that is being built (the dictionary 3 of the main header must be free). `old` is
/// the form of the files of X and Y.
pub fn append_textures(sec: &mut Section, strs: &mut Strings, cmds: &mut Section, raw: &mut Section, textures: &[Texture], old: bool) {
    let names: Vec<&str> = textures.iter().map(|t| t.name.as_str()).collect();
    let dic = bch::write_dict(sec, strs, &names);
    let list = sec.tell();
    for _ in textures {
        sec.u32(0);
    }
    sec.patch_ptr(0x24, 0, list as u32);
    sec.patch(0x28, textures.len() as u32);
    sec.patch_ptr(0x2C, 0, dic as u32);
    for (i, t) in textures.iter().enumerate() {
        raw.align(0x80);
        let address = raw.tell();
        raw.raw(&t.pixels);
        let header = sec.tell();
        sec.patch_ptr(list + 4 * i, 0, header as u32);
        // One list of commands for each of the three texture units.
        for (dim, kind, address_register, format_register) in [(0x82u32, 0x84u32, 0x85u32, 0x8Eu32), (0x92, 0x94, 0x95, 0x96), (0x9A, 0x9C, 0x9D, 0x9E)] {
            let size = ((t.width as u32) << 16) | t.height as u32;
            let (offset, count) = if old {
                let words = [size, 0xF0000 | dim, 0, 0xF0000 | address_register, t.format, 0xF0000 | format_register, 1, 0xF023D];
                bch::emit_commands(cmds, &words, &[(2, 4, address as u32)])
            } else {
                let words = [size, 0xF0000 | dim, 0, 0x40000 | kind, 0, 0xF0000 | address_register, t.format, 0xF0000 | format_register, 0, 0, 1, 0xF023D];
                bch::emit_commands(cmds, &words, &[(4, 5, address as u32)])
            };
            sec.ptr(2, offset as u32);
            sec.u32(count as u32);
        }
        sec.u32(t.format | (t.mips << 8));
        let at = strs.get(&t.name);
        sec.ptr(1, at);
    }
}

/// The file of the textures of a model (BCH). The textures are made smaller when they do not fit the limits.
pub fn write_texture_bch(mut textures: Vec<Texture>, old: bool) -> Vec<u8> {
    fit_budget(&mut textures);
    write_texture_bch_as_it_is(&textures, old)
}

/// The same without the limits: for the pictures of a model that the game or a pack has already.
pub fn write_texture_bch_as_it_is(textures: &[Texture], old: bool) -> Vec<u8> {
    let (mut sec, mut strs, mut cmds, mut raw) = (Section::new(), Strings::new(), Section::new(), Section::new());
    bch::main_header(&mut sec, &[3]);
    append_textures(&mut sec, &mut strs, &mut cmds, &mut raw, textures, old);
    if old {
        bch::build_old(&mut sec, &strs, &cmds, &raw, (0, 0))
    } else {
        bch::build(&mut sec, &strs, &cmds, &raw)
    }
}

/// The names of the color textures of a model file (a pack whose first entry is the model): see [`COLOUR_PIXELS`].
pub fn colour_textures(model: &[u8]) -> Result<Vec<String>, String> {
    let entries = crate::pc::entries(model)?;
    let template = crate::template::Template::open(entries.first().ok_or("The model file is empty.")?)?;
    let (stride, pictures_at, _) = template.material_places();
    let header = template.c32(template.c32(0));
    let materials = template.c32(header + 0x34);
    let mut names = Vec::new();
    for material in 0..template.c32(header + 0x38) {
        let at = materials + stride * material;
        let metadata = template.metadata(template.c32(template.c32(at) + 0x10C));
        for unit in 0..3 {
            let flag = format!("$BakeTexture{unit}");
            let marked = metadata.iter().any(|(name, _, words)| *name == flag && words.first().is_some_and(|&word| word != 0));
            if marked && template.relocs.get(&(at + pictures_at + 4 * unit)) == Some(&1) {
                names.push(template.string(template.c32(at + pictures_at + 4 * unit)));
            }
        }
    }
    names.sort();
    names.dedup();
    Ok(names)
}

/// A file of textures of a Pokémon model (a pack of BCH files) with compressed textures, or with color textures (their
/// names in `colour`) that are too big: it is written again. `None` when the file can stay as it is.
pub fn refit(file: &[u8], colour: &[String]) -> Result<Option<Vec<u8>>, String> {
    if file.first() != Some(&b'P') {
        return Ok(None);
    }
    let mut changed = false;
    let mut entries = Vec::new();
    for entry in crate::pc::entries(file)? {
        let places = if entry.starts_with(b"BCH") { gen6_core::model::texture_places(entry)? } else { Vec::new() };
        let pixels: usize = places.iter().filter(|place| colour.contains(&place.0)).map(|place| place.3 * place.4).sum();
        if !places.iter().any(|place| matches!(place.5, 0xc | 0xd)) && pixels <= COLOUR_PIXELS {
            entries.push(entry.to_vec());
            continue;
        }
        let mut textures: Vec<Texture> = places
            .into_iter()
            .map(|(name, start, size, width, height, format)| Texture { name, width, height, format, mips: 1, pixels: entry[start..start + size].to_vec() })
            .collect();
        fit_budget(&mut textures);
        fit_colour(&mut textures, colour);
        entries.push(write_texture_bch_as_it_is(&textures, entry[4] < 0x21));
        changed = true;
    }
    Ok(changed.then(|| {
        let mut pack = crate::pc::pack(&entries);
        pack[..2].copy_from_slice(&file[..2]);
        pack
    }))
}

/// A file of textures of a Pokémon model that has `most` bytes at most: its biggest textures lose half of their pixels until the file
/// fits. Gives `None` when the file fits already, or when no texture can be smaller.
pub fn lighten_textures(file: &[u8], most: usize) -> Result<Option<Vec<u8>>, String> {
    if file.len() <= most || file.first() != Some(&b'P') {
        return Ok(None);
    }
    let mut files = Vec::new();
    for entry in crate::pc::entries(file)? {
        let places = if entry.starts_with(b"BCH") { gen6_core::model::texture_places(entry)? } else { Vec::new() };
        files.push((entry, places.into_iter().map(|(name, start, size, width, height, format)| Texture { name, width, height, format, mips: 1, pixels: entry[start..start + size].to_vec() }).collect::<Vec<_>>()));
    }
    let mut over = (file.len() - most) as isize;
    let mut changed = vec![false; files.len()];
    while over > 0 {
        let biggest = files.iter().enumerate().flat_map(|(k, (_, textures))| textures.iter().enumerate().map(move |(i, t)| (t.pixels.len(), k, i, t))).filter(|t| resizable(t.3, MIN_TEXTURE_DIM / 2)).max_by_key(|t| t.0);
        let Some((size, k, i, _)) = biggest else { break };
        shrink(&mut files[k].1[i]);
        changed[k] = true;
        over -= size as isize - files[k].1[i].pixels.len() as isize;
    }
    if !changed.contains(&true) {
        return Ok(None);
    }
    let entries: Vec<Vec<u8>> = files.iter().zip(&changed).map(|((entry, textures), &changed)| if changed { write_texture_bch_as_it_is(textures, entry[4] < 0x21) } else { entry.to_vec() }).collect();
    let mut pack = crate::pc::pack(&entries);
    pack[..2].copy_from_slice(&file[..2]);
    Ok(Some(pack))
}

#[cfg(test)]
mod test {
    use super::*;

    fn pixels(w: usize, h: usize, bpp: usize, seed: usize) -> Vec<u8> {
        (0..h).flat_map(|y| (0..w).flat_map(move |x| (0..bpp).map(move |c| ((x * 7 + y * 13 + c * 31 + seed) & 255) as u8))).collect()
    }

    fn texture(name: &str, w: usize, h: usize, format: u32, seed: usize) -> Texture {
        Texture { name: name.into(), width: w, height: h, format, mips: 1, pixels: pixels(w, h, bytes_per_pixel(format).unwrap(), seed) }
    }

    #[test]
    fn a_compressed_texture_is_decompressed_and_fits_the_limit() {
        for (format, made) in [(0xc, 1), (0xd, 0)] {
            let pixels = vec![0; gen6_core::model::texture_size(format, 512, 512)];
            let mut textures = vec![Texture { name: "Big".into(), width: 512, height: 512, format, mips: 1, pixels }];
            fit_budget(&mut textures);
            assert_eq!((textures[0].width, textures[0].height, textures[0].format), (256, 256, made));
            assert_eq!(textures[0].pixels.len(), 256 * 256 * bytes_per_pixel(made).unwrap());
        }
    }

    #[test]
    fn a_file_with_a_compressed_texture_is_written_without_it() {
        let pixels = vec![0; gen6_core::model::texture_size(0xc, 64, 64)];
        let textures = [Texture { name: "Body".into(), width: 64, height: 64, format: 0xc, mips: 1, pixels }];
        for old in [false, true] {
            let file = crate::pc::pack(&[write_texture_bch_as_it_is(&textures, old)]);
            let made = refit(&file, &[]).unwrap().unwrap();
            let entry = crate::pc::entries(&made).unwrap()[0];
            assert_eq!(gen6_core::model::texture_places(entry).unwrap()[0].5, 1);
            assert_eq!(refit(&made, &[]).unwrap(), None);
        }
    }

    #[test]
    fn colour_textures_fit_the_room_of_a_battle() {
        let body = |number: usize| Texture { name: format!("Body{number}"), width: 256, height: 256, format: 3, mips: 1, pixels: vec![0x55; 256 * 256 * 2] };
        let mut textures: Vec<Texture> = (0..6).map(body).collect();
        textures.push(Texture { name: "Normals".into(), ..body(0) });
        let colour: Vec<String> = (0..6).map(|number| format!("Body{number}")).collect();
        fit_colour(&mut textures, &colour);
        assert_eq!(textures[..6].iter().map(|t| t.width * t.height).sum::<usize>(), COLOUR_PIXELS);
        assert_eq!((textures[6].width, textures[6].height), (256, 256), "not a color texture");
        assert!(textures[0].pixels.iter().all(|&byte| byte == 0x55), "the mean of one color is this color");
    }

    #[test]
    fn the_two_channels_of_a_byte_stay_apart() {
        let mut out = [0];
        mean(9, &[0x0F], &[0x10], &mut out);
        assert_eq!(out, [0x18]);
    }

    #[test]
    fn tiles_and_rows_are_the_same_pixels() {
        let rows = pixels(32, 16, 4, 3);
        assert_eq!(untile(&tile(&rows, 32, 16, 4), 32, 16, 4), rows);
        assert_eq!((morton(0, 0), morton(1, 0), morton(0, 1), morton(7, 7)), (0, 2, 1, 63));
    }

    /// The file of the textures is the one that the converter in Python writes, byte for byte.
    #[test]
    fn the_file_of_the_textures_is_the_one_of_the_converter() {
        let made = write_texture_bch(vec![texture("Eye", 16, 8, 0, 1), texture("BodyA", 64, 32, 1, 5)], false);
        let golden = include_bytes!("../tests/golden/two_textures.bch");
        assert_eq!(made.len(), golden.len());
        assert!(made == golden.as_slice(), "the bytes are not the golden bytes");
    }

    #[test]
    fn a_texture_that_is_too_big_is_made_smaller() {
        let mut textures = vec![texture("Big", 512, 512, 0, 9)];
        fit_budget(&mut textures);
        assert_eq!((textures[0].width, textures[0].height), (256, 256));
        assert_eq!(textures[0].pixels.len(), 256 * 256 * 4);
    }
}
