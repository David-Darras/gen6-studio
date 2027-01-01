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


//! The picture of the color of the sky.
//!
//! The picture has 64 columns and 128 rows. A column is a moment of the day: the game shows one column, and moves to another one when the
//! time changes. A row is a height in the sky. Here the rows are turned: the row 0 is the top of the sky, the last row is the horizon.

/// The width of the picture.
pub const WIDTH: usize = 64;
/// The height of the picture.
pub const HEIGHT: usize = 128;

/// The moments of the day, with the first and the last column of each one, from the left of the picture to the right. The columns
/// between two moments go from one to the other.
const BANDS: [(usize, usize); 4] = [(3, 11), (20, 27), (36, 43), (52, 59)];

/// A moment of the day of the page: its name and its place in the bands of the picture.
pub const MOMENTS: [(&str, usize); 4] = [("Morning", 3), ("Day", 2), ("Evening", 1), ("Night", 0)];

/// The heights of the colors of a moment, and their rows.
pub const HEIGHTS: [(&str, usize); 3] = [("Top", 0), ("Middle", HEIGHT / 2), ("Horizon", HEIGHT - 1)];

fn pixel(rgba: &[u8], x: usize, y: usize) -> [u8; 3] {
    let at = (y * WIDTH + x) * 4;
    [rgba[at], rgba[at + 1], rgba[at + 2]]
}

fn set(rgba: &mut [u8], x: usize, y: usize, color: [u8; 3]) {
    let at = (y * WIDTH + x) * 4;
    rgba[at..at + 3].copy_from_slice(&color);
    rgba[at + 3] = 255;
}

fn mix(a: [u8; 3], b: [u8; 3], rate: f32) -> [u8; 3] {
    std::array::from_fn(|c| (f32::from(a[c]) + (f32::from(b[c]) - f32::from(a[c])) * rate).round() as u8)
}

/// The three colors of a moment, from the top to the horizon.
pub fn colors(rgba: &[u8], band: usize) -> [[u8; 3]; 3] {
    let (first, last) = BANDS[band];
    HEIGHTS.map(|(_, y)| pixel(rgba, (first + last) / 2, y))
}

/// Paints a moment with three colors, and the changes to the moments next to it.
pub fn paint(rgba: &mut [u8], band: usize, colors: [[u8; 3]; 3]) {
    let (first, last) = BANDS[band];
    for y in 0..HEIGHT {
        let below = if y <= HEIGHTS[1].1 { 0 } else { 1 };
        let (from, to) = (HEIGHTS[below].1, HEIGHTS[below + 1].1);
        let color = mix(colors[below], colors[below + 1], (y - from) as f32 / (to - from) as f32);
        for x in first..=last {
            set(rgba, x, y, color);
        }
    }
    for before in [(band + BANDS.len() - 1) % BANDS.len(), band] {
        change(rgba, before);
    }
}

/// The columns between a moment and the next one (the picture is round: after the last moment comes the first one).
fn change(rgba: &mut [u8], band: usize) {
    let from = BANDS[band].1;
    let to = BANDS[(band + 1) % BANDS.len()].0;
    let length = (to + WIDTH - from) % WIDTH;
    for y in 0..HEIGHT {
        let (a, b) = (pixel(rgba, from, y), pixel(rgba, to, y));
        for step in 1..length {
            set(rgba, (from + step) % WIDTH, y, mix(a, b, step as f32 / length as f32));
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn a_moment_keeps_its_colors_and_not_the_others() {
        let mut rgba = vec![0; WIDTH * HEIGHT * 4];
        let chosen = [[200, 0, 0], [0, 200, 0], [0, 0, 200]];
        for (_, band) in MOMENTS {
            paint(&mut rgba, band, [[band as u8 * 10; 3]; 3]);
        }
        paint(&mut rgba, 0, chosen);
        assert_eq!(colors(&rgba, 0), chosen);
        assert_eq!(colors(&rgba, 2), [[20; 3]; 3]);
        // The columns across the edge go from the last moment to the first one.
        let edge = pixel(&rgba, 63, 0);
        assert!(edge[0] > 30 && edge[0] < 200, "{edge:?}");
    }
}
