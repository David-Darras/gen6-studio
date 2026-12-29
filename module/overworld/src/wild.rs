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

//! Writes the table of the wild Pokémon of a map of one pair of games in the form of the other pair.
//!
//! A table is the rate bytes, then places of 4 bytes. X and Y have 16 rates and 94 places. Omega Ruby and Alpha Sapphire have
//! 14 rates, 61 places and 2 bytes of padding. The rates have the same meaning and the same values in the two forms.

const XY_RATES: usize = 16;
const XY_PLACES: usize = 94;
const ORAS_RATES: usize = 14;
const ORAS_PLACES: usize = 61;
const XY_SIZE: usize = XY_RATES + 4 * XY_PLACES;
const ORAS_SIZE: usize = ORAS_RATES + 4 * ORAS_PLACES + 2;

/// A kind of place that the two forms have: its rate and its places in X and Y, then in the other pair.
struct Kind {
    xy: (usize, usize),
    oras: (usize, usize),
    places: usize,
}

const fn kind(xy: (usize, usize), oras: (usize, usize), places: usize) -> Kind {
    Kind { xy, oras, places }
}

/// Grass, surf, Rock Smash, the three rods and the hordes.
const SHARED: &[Kind] = &[
    kind((0, 0), (0, 0), 12),
    kind((5, 60), (3, 27), 5),
    kind((6, 65), (4, 32), 5),
    kind((7, 70), (5, 37), 3),
    kind((8, 73), (6, 40), 3),
    kind((9, 76), (7, 43), 3),
    kind((10, 79), (8, 46), 15),
];
/// The flowers and the rough terrain of X and Y, and the special grass of the other pair.
const XY_OTHER_GROUND: &[(usize, usize)] = &[(4, 48), (1, 12), (2, 24), (3, 36)];
const ORAS_SPECIAL: (usize, usize) = (1, 12);

fn copy(from: &[u8], from_at: (usize, usize), from_rates: usize, to: &mut [u8], to_at: (usize, usize), to_rates: usize, places: usize) {
    to[to_at.0] = from[from_at.0];
    let (start, end, length) = (from_rates + 4 * from_at.1, to_rates + 4 * to_at.1, 4 * places);
    to[end..end + length].copy_from_slice(&from[start..start + length]);
}

/// The table of a map in the form of X and Y (`to_x_y`) or of the other pair. A map with no table stays with no table. The
/// flowers and the rough terrain give one table to the special grass, which goes back to the rough terrain.
pub fn convert(part: &[u8], to_x_y: bool) -> Vec<u8> {
    if to_x_y {
        if part.len() < ORAS_RATES + 4 * ORAS_PLACES || part.len() >= XY_SIZE {
            return Vec::new();
        }
        let mut out = vec![0; XY_SIZE];
        for k in SHARED {
            copy(part, k.oras, ORAS_RATES, &mut out, k.xy, XY_RATES, k.places);
        }
        copy(part, ORAS_SPECIAL, ORAS_RATES, &mut out, XY_OTHER_GROUND[0], XY_RATES, 12);
        out
    } else {
        if part.len() < XY_SIZE {
            return Vec::new();
        }
        let mut out = vec![0; ORAS_SIZE];
        for k in SHARED {
            copy(part, k.xy, XY_RATES, &mut out, k.oras, ORAS_RATES, k.places);
        }
        if let Some(&ground) = XY_OTHER_GROUND.iter().find(|ground| part[ground.0] != 0) {
            copy(part, ground, XY_RATES, &mut out, ORAS_SPECIAL, ORAS_RATES, 12);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_goes_to_the_other_form_and_comes_back() {
        let mut table = vec![0u8; ORAS_SIZE];
        (table[0], table[1], table[3], table[8]) = (1, 5, 9, 10);
        for place in (0..24).chain(27..32).chain(46..61) {
            table[ORAS_RATES + 4 * place] = place as u8 + 1;
        }
        let xy = convert(&table, true);
        assert_eq!((xy.len(), xy[0], xy[4], xy[5], xy[10]), (XY_SIZE, 1, 5, 9, 10));
        // The first place of the special grass, then the one of the surf.
        assert_eq!((xy[XY_RATES + 4 * 48], xy[XY_RATES + 4 * 60]), (13, 28));
        assert_eq!(convert(&xy, false), table);
        assert!(convert(&[], true).is_empty() && convert(&[], false).is_empty());
    }
}
