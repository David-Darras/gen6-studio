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

//! Draws the icon of a type in the style of the game: a pill of 50 × 20 pixels with a color that goes from the left to the right, and
//! the name of the type in white letters with a dark shadow.

use std::collections::HashMap;

pub const WIDTH: usize = 50;
pub const HEIGHT: usize = 20;
/// The most letters that fit in the pill.
pub const MAX_LETTERS: usize = 8;

const OUTLINE: [u8; 4] = [74, 66, 61, 204];
const SHADOW: [u8; 4] = [74, 66, 61, 255];

/// The letters, 5 × 7 pixels each: one text for each row, a `1` is a pixel.
const FONT: [&str; 26] = [
    "01110 10001 10001 11111 10001 10001 10001",
    "11110 10001 10001 11110 10001 10001 11110",
    "01110 10001 10000 10000 10000 10001 01110",
    "11100 10010 10001 10001 10001 10010 11100",
    "11111 10000 10000 11110 10000 10000 11111",
    "11111 10000 10000 11110 10000 10000 10000",
    "01110 10001 10000 10111 10001 10001 01111",
    "10001 10001 10001 11111 10001 10001 10001",
    "01110 00100 00100 00100 00100 00100 01110",
    "00111 00010 00010 00010 00010 10010 01100",
    "10001 10010 10100 11000 10100 10010 10001",
    "10000 10000 10000 10000 10000 10000 11111",
    "10001 11011 10101 10101 10001 10001 10001",
    "10001 11001 10101 10011 10001 10001 10001",
    "01110 10001 10001 10001 10001 10001 01110",
    "11110 10001 10001 11110 10000 10000 10000",
    "01110 10001 10001 10001 10101 10010 01101",
    "11110 10001 10001 11110 10100 10010 10001",
    "01111 10000 10000 01110 00001 00001 11110",
    "11111 00100 00100 00100 00100 00100 00100",
    "10001 10001 10001 10001 10001 10001 01110",
    "10001 10001 10001 10001 10001 01010 00100",
    "10001 10001 10001 10101 10101 11011 10001",
    "10001 10001 01010 00100 01010 10001 10001",
    "10001 10001 01010 00100 00100 00100 00100",
    "11111 00001 00010 00100 01000 10000 11111",
];

/// The letters of a text that the icon can show: A to Z in capitals, at most [`MAX_LETTERS`]. Other characters are left out.
pub fn letters(text: &str) -> String {
    text.chars().filter(|c| c.is_ascii_alphabetic()).map(|c| c.to_ascii_uppercase()).take(MAX_LETTERS).collect()
}

fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let at = |i: usize| (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * t).round().clamp(0.0, 255.0) as u8;
    [at(0), at(1), at(2)]
}

fn with_alpha(colour: [u8; 3]) -> [u8; 4] {
    [colour[0], colour[1], colour[2], 255]
}

/// The distance from a pixel to the edge of the pill (less than 0 inside).
fn pill_distance(x: usize, y: usize) -> f32 {
    let radius = (HEIGHT as f32 - 2.0) / 2.0;
    let centre_x = (x as f32 + 0.5).clamp(radius, WIDTH as f32 - radius);
    let centre_y = 1.0 + radius;
    (x as f32 + 0.5 - centre_x).hypot(y as f32 + 0.5 - centre_y) - radius
}

fn put(pixels: &mut [u8], x: i32, y: i32, colour: [u8; 4]) {
    if (0..WIDTH as i32).contains(&x) && (0..HEIGHT as i32).contains(&y) {
        let at = (y as usize * WIDTH + x as usize) * 4;
        pixels[at..at + 4].copy_from_slice(&colour);
    }
}

/// The letters: white, a little bolder on their left stem, with a dark shadow to the right and to the bottom.
fn draw_text(pixels: &mut [u8], text: &str) {
    let glyphs: Vec<Vec<&str>> = text.bytes().map(|letter| FONT[usize::from(letter - b'A')].split(' ').collect()).collect();
    if glyphs.is_empty() {
        return;
    }
    // The space between the letters grows when the text is short.
    let advance = (40 / glyphs.len()).min(8) as i32;
    let width = (glyphs.len() as i32 - 1) * advance + 5;
    let (start_x, start_y) = ((WIDTH as i32 - width) / 2, 6);
    let mut mask: HashMap<(i32, i32), i32> = HashMap::new();
    for (index, glyph) in glyphs.iter().enumerate() {
        for (gy, row) in glyph.iter().enumerate() {
            for (gx, bit) in row.bytes().enumerate() {
                if bit == b'1' {
                    mask.insert((start_x + index as i32 * advance + gx as i32, start_y + gy as i32), gy as i32);
                }
            }
        }
    }
    for index in 0..glyphs.len() as i32 {
        let left = start_x + index * advance;
        let stems: Vec<((i32, i32), i32)> = mask.iter().filter(|(&(x, y), _)| x == left && mask.contains_key(&(x, y - 1)) && mask.contains_key(&(x, y + 1))).map(|(&at, &gy)| (at, gy)).collect();
        for ((x, y), gy) in stems {
            mask.insert((x - 1, y), gy);
        }
    }
    for &(x, y) in mask.keys() {
        for (dx, dy) in [(1, 1), (0, 1), (1, 0)] {
            if !mask.contains_key(&(x + dx, y + dy)) {
                put(pixels, x + dx, y + dy, SHADOW);
            }
        }
    }
    for (&(x, y), &gy) in &mask {
        let shade = (255 - gy * 9) as u8;
        put(pixels, x, y, [shade, shade, shade.saturating_add(4), 255]);
    }
}

/// The RGBA pixels of an icon: `text` (see [`letters`]) on a pill that goes from the color `left` to the color `right`, with
/// small stars in the corners when `stars` is true.
pub fn make_icon(text: &str, left: [u8; 3], right: [u8; 3], stars: bool) -> Vec<u8> {
    let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let distance = pill_distance(x, y);
            if distance > 0.0 {
                continue;
            }
            let base = mix(left, right, x as f32 / (WIDTH - 1) as f32);
            let colour = if distance > -1.0 {
                OUTLINE
            } else if distance > -2.0 {
                with_alpha(mix(base, [255; 3], 0.8))
            } else if distance > -3.0 {
                with_alpha(mix(base, [255; 3], 0.4))
            } else {
                // The top is lighter and the bottom is darker.
                let shade = (y as f32 - 3.0) / (HEIGHT as f32 - 7.0);
                with_alpha(if shade < 0.35 {
                    mix(base, [255; 3], 0.12)
                } else if shade > 0.75 {
                    mix(base, [0; 3], 0.1)
                } else {
                    base
                })
            };
            put(&mut pixels, x as i32, y as i32, colour);
        }
    }
    if stars {
        for (x, y, big) in [(4, 5, true), (45, 14, true), (46, 5, false), (3, 14, false)] {
            put(&mut pixels, x, y, [255, 255, 255, 255]);
            if big {
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    put(&mut pixels, x + dx, y + dy, [255, 240, 170, 255]);
                }
            }
        }
    }
    draw_text(&mut pixels, &letters(text));
    pixels
}

#[cfg(test)]
mod test {
    use super::*;

    fn pixel(pixels: &[u8], x: usize, y: usize) -> [u8; 4] {
        let at = (y * WIDTH + x) * 4;
        [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]]
    }

    #[test]
    fn the_text_keeps_the_letters_only() {
        assert_eq!(letters("Cosmic 2!"), "COSMIC");
        assert_eq!(letters("abcdefghijkl"), "ABCDEFGH");
        assert_eq!(letters("12 "), "");
    }

    #[test]
    fn a_pill_has_a_colour_that_goes_from_left_to_right() {
        let icon = make_icon("", [200, 0, 0], [0, 0, 200], false);
        assert_eq!(icon.len(), WIDTH * HEIGHT * 4);
        // The corners are clear, the middle is solid.
        assert_eq!(pixel(&icon, 0, 0)[3], 0);
        assert_eq!(pixel(&icon, 49, 19)[3], 0);
        let (left, right) = (pixel(&icon, 9, 10), pixel(&icon, 40, 10));
        assert!(left[0] > left[2] && right[2] > right[0], "{left:?} {right:?}");
    }

    #[test]
    fn the_name_is_drawn_in_the_middle() {
        let plain = make_icon("", [30, 120, 90], [60, 220, 180], false);
        let named = make_icon("SOUND", [30, 120, 90], [60, 220, 180], false);
        assert_ne!(plain, named);
        // White letters: some pixel of the middle row is almost white.
        assert!((0..WIDTH).any(|x| pixel(&named, x, 8)[..3].iter().all(|&c| c > 230)));
        // The stars add pixels.
        assert_ne!(make_icon("SOUND", [30, 120, 90], [60, 220, 180], true), named);
    }
    /// A drawn icon goes in an icon file and comes out with the same shape. With `GEN6_TYPE_ICON_OUT` the test also writes PNG files.
    #[test]
    fn a_drawn_icon_goes_through_an_icon_file() {
        let pixels = make_icon("COSMIC", [58, 42, 154], [138, 70, 208], true);
        let file = gen6_core::clim::Clim::from_rgba4(WIDTH, HEIGHT, &pixels).unwrap().to_bytes();
        let back = gen6_core::clim::decode_sized(&file, WIDTH, HEIGHT).unwrap();
        for (a, b) in pixels.chunks(4).zip(back.chunks(4)) {
            assert_eq!(a[3] > 127, b[3] > 127, "the shape changed");
        }
        if let Ok(folder) = std::env::var("GEN6_TYPE_ICON_OUT") {
            let save = |name: &str, rgba: &[u8]| {
                let big = image::imageops::resize(&image::RgbaImage::from_raw(WIDTH as u32, HEIGHT as u32, rgba.to_vec()).unwrap(), 300, 120, image::imageops::FilterType::Nearest);
                big.save(std::path::Path::new(&folder).join(name)).unwrap();
            };
            save("cosmic.png", &pixels);
            save("sound.png", &make_icon("SOUND", [18, 165, 143], [63, 224, 184], false));
            save("cosmic_file.png", &back);
        }
    }
}
