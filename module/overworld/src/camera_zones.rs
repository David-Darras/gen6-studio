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

//! The camera zones of a tileset: rectangles of the world where the camera takes another view. They have the places of one
//! world, so a map that is copied needs its zones at its new place.
//!
//! The part is a number, then 100 bytes for each zone: its name, a few settings, the camera that it goes to (byte 24), its
//! rectangle in tiles of the world (byte 52: the first and the last row, then the first and the last column), the height
//! that it needs, its direction, and the camera that it starts from (byte 72). The bytes that are not understood stay as
//! they are.

const ZONE: usize = 100;
const RECT_AT: usize = 52;
const NAME_LENGTH: usize = 16;
const DURATION_AT: usize = 18;
const PRIORITY_AT: usize = 20;
const END_AT: usize = 24;
const CHECK_HEIGHT_AT: usize = 60;
const HEIGHT_AT: usize = 62;
const DIRECTION_AT: usize = 64;
const START_NORMAL_AT: usize = 66;
const END_NORMAL_AT: usize = 68;
const START_AT: usize = 72;
/// The value that says "the camera of the map".
const NORMAL: u16 = 0xFFFF;
/// The priority that says "none".
pub const NO_PRIORITY: u8 = 255;
/// The tiles of the side of a block.
const BLOCK: i32 = 40;

/// The numbers of one camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// How much the eye is raised.
    pub raise: f32,
    /// The angle down to the player, in degrees: negative looks down.
    pub tilt: f32,
    /// The turn around the player, in degrees.
    pub turn: f32,
    /// The field of view, in degrees.
    pub field: f32,
    /// The distance to the player: a tile is 18.
    pub distance: f32,
}

impl View {
    /// The most frequent camera of the zones of the games: what a new zone starts with, and what stands for the camera of
    /// the map in the preview.
    pub const USUAL: View = View { raise: 15.85, tilt: -47.38, turn: 0.0, field: 30.0, distance: 254.45 };

    /// The place of the eye, when the player is at `target`.
    pub fn eye(&self, target: [f32; 3]) -> [f32; 3] {
        let (tilt, turn) = (self.tilt.to_radians(), self.turn.to_radians());
        [target[0] - self.distance * tilt.cos() * turn.sin(), target[1] - self.distance * tilt.sin() + self.raise, target[2] + self.distance * tilt.cos() * turn.cos()]
    }

    /// The camera between this one (`weight` 0) and `other` (`weight` 1).
    pub fn toward(&self, other: &View, weight: f32) -> View {
        let mix = |a: f32, b: f32| a + (b - a) * weight;
        View { raise: mix(self.raise, other.raise), tilt: mix(self.tilt, other.tilt), turn: mix(self.turn, other.turn), field: mix(self.field, other.field), distance: mix(self.distance, other.distance) }
    }

    /// The numbers of a camera are: a shift that stays at 0, then the five fields of this structure, then one more 0.
    const PLACES: [usize; 5] = [1, 2, 3, 4, 5];

    fn read(bytes: &[u8]) -> View {
        let [raise, tilt, turn, field, distance] = Self::PLACES.map(|i| f32::from_le_bytes([bytes[4 * i], bytes[4 * i + 1], bytes[4 * i + 2], bytes[4 * i + 3]]));
        View { raise, tilt, turn, field, distance }
    }

    fn write(&self, bytes: &mut [u8]) {
        for (i, value) in Self::PLACES.into_iter().zip([self.raise, self.tilt, self.turn, self.field, self.distance]) {
            bytes[4 * i..4 * i + 4].copy_from_slice(&value.to_le_bytes());
        }
    }
}

/// How the camera of a zone changes while the player walks in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// It does not: the camera of the end.
    Fixed,
    /// From the west side to the east side.
    Across,
    /// From the north side to the south side.
    Down,
    /// A value of the games whose effect is not known.
    Other(u16),
}

/// One camera zone, as the 100 bytes of the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Zone(pub [u8; ZONE]);

impl Zone {
    /// A fixed camera over a rectangle ([first row, last row, first column, last column]).
    pub fn new(name: &str, rect: [i32; 4]) -> Zone {
        let mut zone = Zone([0; ZONE]);
        zone.0[16] = 1;
        zone.0[17] = 1;
        zone.set_duration(15);
        zone.set_priority(NO_PRIORITY);
        zone.0[23] = 3;
        zone.set_name(name);
        zone.set_rect(rect);
        zone.set_end(&View::USUAL);
        zone.put(START_NORMAL_AT, NORMAL);
        zone.put(END_NORMAL_AT, 0);
        zone.put(70, NORMAL);
        zone
    }

    fn word(&self, at: usize) -> u16 {
        u16::from_le_bytes([self.0[at], self.0[at + 1]])
    }

    fn put(&mut self, at: usize, value: u16) {
        self.0[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }

    pub fn name(&self) -> String {
        String::from_utf8_lossy(&self.0[..NAME_LENGTH]).trim_end_matches('\0').to_string()
    }

    /// Keeps the first 15 characters that are plain text.
    pub fn set_name(&mut self, name: &str) {
        self.0[..NAME_LENGTH].fill(0);
        for (place, c) in self.0[..NAME_LENGTH - 1].iter_mut().zip(name.chars().filter(char::is_ascii_graphic)) {
            *place = c as u8;
        }
    }

    pub fn rect(&self) -> [i32; 4] {
        rect(&self.0)
    }

    pub fn set_rect(&mut self, rect: [i32; 4]) {
        for (i, value) in rect.into_iter().enumerate() {
            self.put(RECT_AT + 2 * i, value.clamp(0, i32::from(u16::MAX)) as u16);
        }
    }

    /// The rectangle with the smaller row and column first (some zones of the games have them the other way).
    pub fn bounds(&self) -> [i32; 4] {
        let [a, b, c, d] = self.rect();
        [a.min(b), a.max(b), c.min(d), c.max(d)]
    }

    /// True when the zone has a tile in the square of `side` tiles that starts at (column, row).
    pub fn touches(&self, (column, row): (i32, i32), side: i32) -> bool {
        let [top, bottom, left, right] = self.bounds();
        top < row + side && bottom >= row && left < column + side && right >= column
    }

    pub fn duration(&self) -> u8 {
        self.0[DURATION_AT]
    }

    pub fn set_duration(&mut self, frames: u8) {
        self.0[DURATION_AT] = frames;
    }

    pub fn priority(&self) -> u8 {
        self.0[PRIORITY_AT]
    }

    pub fn set_priority(&mut self, priority: u8) {
        self.0[PRIORITY_AT] = priority;
    }

    /// The height of the ground that the player must have, when the zone looks at it.
    pub fn height(&self) -> Option<i16> {
        (self.word(CHECK_HEIGHT_AT) != 0).then(|| self.word(HEIGHT_AT) as i16)
    }

    pub fn set_height(&mut self, height: Option<i16>) {
        // Some zones of the games have another number than 1 here: it stays.
        if height.is_none() {
            self.put(CHECK_HEIGHT_AT, 0);
        } else if self.word(CHECK_HEIGHT_AT) == 0 {
            self.put(CHECK_HEIGHT_AT, 1);
        }
        if let Some(height) = height {
            self.put(HEIGHT_AT, height as u16);
        }
    }

    pub fn direction(&self) -> Direction {
        match self.word(DIRECTION_AT) {
            0 => Direction::Fixed,
            1 => Direction::Across,
            2 => Direction::Down,
            other => Direction::Other(other),
        }
    }

    /// A zone that starts to move takes the camera of the map as its start.
    pub fn set_direction(&mut self, direction: Direction) {
        let value = match direction {
            Direction::Fixed => 0,
            Direction::Across => 1,
            Direction::Down => 2,
            Direction::Other(other) => other,
        };
        self.put(DIRECTION_AT, value);
    }

    /// The camera that the zone starts from: None for the camera of the map.
    pub fn start(&self) -> Option<View> {
        (self.word(START_NORMAL_AT) != NORMAL).then(|| View::read(&self.0[START_AT..]))
    }

    pub fn set_start(&mut self, view: Option<&View>) {
        match view {
            Some(view) => {
                self.put(START_NORMAL_AT, 0);
                view.write(&mut self.0[START_AT..]);
            }
            None => {
                self.put(START_NORMAL_AT, NORMAL);
                self.0[START_AT..].fill(0);
            }
        }
    }

    /// The camera that the zone goes to.
    pub fn end(&self) -> View {
        View::read(&self.0[END_AT..])
    }

    pub fn set_end(&mut self, view: &View) {
        view.write(&mut self.0[END_AT..]);
    }

    /// True when the zone goes back to the camera of the map at its end.
    pub fn ends_normal(&self) -> bool {
        self.word(END_NORMAL_AT) == NORMAL
    }

    pub fn set_ends_normal(&mut self, normal: bool) {
        self.put(END_NORMAL_AT, if normal { NORMAL } else { 0 });
    }

    /// The camera when the player is `along` the zone (0 at the start side, 1 at the other one).
    pub fn view_at(&self, along: f32) -> View {
        let end = if self.ends_normal() { View::USUAL } else { self.end() };
        if self.direction() == Direction::Fixed {
            return end;
        }
        let weight = 0.5 - 0.5 * (std::f32::consts::PI * along.clamp(0.0, 1.0)).cos();
        self.start().unwrap_or(View::USUAL).toward(&end, weight)
    }
}

/// The zones of a part.
pub fn read(part: &[u8]) -> Vec<Zone> {
    zones(part).into_iter().map(|zone| Zone(zone.try_into().unwrap_or([0; ZONE]))).collect()
}

/// The part that holds these zones.
pub fn write(zones: &[Zone]) -> Vec<u8> {
    let mut part = (zones.len() as u32).to_le_bytes().to_vec();
    for zone in zones {
        part.extend(zone.0);
    }
    part.resize(part.len().div_ceil(gen6_core::bundle::ALIGNMENT) * gen6_core::bundle::ALIGNMENT, 0);
    part
}

fn zones(part: &[u8]) -> Vec<&[u8]> {
    let count = part.get(..4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    part.get(4..).unwrap_or_default().chunks_exact(ZONE).take(count).collect()
}

/// [first row, last row, first column, last column], in tiles of the world.
fn rect(zone: &[u8]) -> [i32; 4] {
    std::array::from_fn(|i| i32::from(u16::from_le_bytes([zone[RECT_AT + 2 * i], zone[RECT_AT + 2 * i + 1]])))
}

/// The tiles of the rectangle around these blocks (column, row), in the order of `rect`.
fn around(blocks: &[(usize, usize)]) -> Option<[i32; 4]> {
    let (columns, rows) = (blocks.iter().map(|b| b.0 as i32), blocks.iter().map(|b| b.1 as i32));
    Some([rows.clone().min()? * BLOCK, rows.max()? * BLOCK + BLOCK - 1, columns.clone().min()? * BLOCK, columns.max()? * BLOCK + BLOCK - 1])
}

/// Copies into `dest` the zones of `source` that are over the blocks `from` (column, row). The first of these blocks goes to
/// `to`, and the zones move with it. A zone of `dest` that is all inside the new place goes away (an older copy). Returns the
/// new part and the number of zones that came, or None when there is nothing to change.
pub fn copy(source: &[u8], dest: &[u8], from: &[(usize, usize)], to: (usize, usize)) -> Option<(Vec<u8>, usize)> {
    let first = *from.first()?;
    let old = around(from)?;
    let (rows, columns) = ((to.1 as i32 - first.1 as i32) * BLOCK, (to.0 as i32 - first.0 as i32) * BLOCK);
    let new = [old[0] + rows, old[1] + rows, old[2] + columns, old[3] + columns];
    let came: Vec<Vec<u8>> = zones(source)
        .into_iter()
        .filter_map(|zone| {
            let r = rect(zone);
            // The part of the zone that is over the blocks.
            let cut = [r[0].max(old[0]), r[1].min(old[1]), r[2].max(old[2]), r[3].min(old[3])];
            if cut[0] > cut[1] || cut[2] > cut[3] {
                return None;
            }
            let mut zone = zone.to_vec();
            for (i, value) in [cut[0] + rows, cut[1] + rows, cut[2] + columns, cut[3] + columns].into_iter().enumerate() {
                zone[RECT_AT + 2 * i..RECT_AT + 2 * i + 2].copy_from_slice(&(value.max(0) as u16).to_le_bytes());
            }
            Some(zone)
        })
        .collect();
    let before = zones(dest);
    let mut all: Vec<&[u8]> = before
        .iter()
        .copied()
        .filter(|zone| {
            let r = rect(zone);
            !(r[0] >= new[0] && r[1] <= new[1] && r[2] >= new[2] && r[3] <= new[3])
        })
        .collect();
    let removed = before.len() - all.len();
    if came.is_empty() && removed == 0 {
        return None;
    }
    all.extend(came.iter().map(Vec::as_slice));
    let mut part = (all.len() as u32).to_le_bytes().to_vec();
    part.extend(all.concat());
    part.resize(part.len().div_ceil(gen6_core::bundle::ALIGNMENT) * gen6_core::bundle::ALIGNMENT, 0);
    Some((part, came.len()))
}

/// A rectangle of the frame of a matrix: four numbers (north, south, west, east) in game units, then its mode.
const FRAME: usize = 20;
/// The mode of a rectangle that the point that the camera looks at does not leave.
const STAY_INSIDE: u32 = 0;
/// The tiles between a side of a block and the place where the camera stops, as at the north side of the games.
const FRAME_MARGIN: f32 = 2.5;

/// Makes the frame of the camera of a matrix (its second part: a number, then the rectangles) large enough for these blocks
/// (column, row). The camera does not follow the player outside this frame. A matrix without a frame stays as it is.
pub fn let_in(part: &mut [u8], blocks: &[(usize, usize)]) {
    let Some(count) = part.get(..4).map(|n| u32::from_le_bytes([n[0], n[1], n[2], n[3]]) as usize) else { return };
    for rect in part[4..].chunks_exact_mut(FRAME).take(count) {
        if u32::from_le_bytes([rect[16], rect[17], rect[18], rect[19]]) != STAY_INSIDE {
            continue;
        }
        for &(column, row) in blocks {
            let near = |block: usize| (block as f32 * BLOCK as f32 + FRAME_MARGIN) * crate::events::TILE;
            let far = |block: usize| ((block + 1) as f32 * BLOCK as f32 - FRAME_MARGIN) * crate::events::TILE;
            for (at, wanted, smaller) in [(0, near(row), true), (4, far(row), false), (8, near(column), true), (12, far(column), false)] {
                let now = f32::from_le_bytes([rect[at], rect[at + 1], rect[at + 2], rect[at + 3]]);
                let value = if smaller { now.min(wanted) } else { now.max(wanted) };
                rect[at..at + 4].copy_from_slice(&value.to_le_bytes());
            }
        }
    }
}

/// The name of the zones that [`follow`] makes.
const FOLLOW: &str = "follow";

/// True when two rectangles have a tile in common or a side or a corner in common.
fn joined(a: [i32; 4], b: [i32; 4]) -> bool {
    a[0] <= b[1] + 1 && b[0] <= a[1] + 1 && a[2] <= b[3] + 1 && b[2] <= a[3] + 1
}

/// Gives these blocks (column, row) the usual camera, which follows the player: in X and Y, the camera does not follow the
/// player outside all the zones. Blocks that touch have one zone for all of them, with the ones of an older call.
pub fn follow(dest: &[u8], blocks: &[(usize, usize)]) -> Vec<u8> {
    let mut all = read(dest);
    let mut places: Vec<[i32; 4]> = blocks.iter().filter_map(|&block| around(&[block])).collect();
    places.extend(all.iter().filter(|zone| zone.name() == FOLLOW).map(Zone::bounds));
    all.retain(|zone| {
        let r = zone.bounds();
        zone.name() != FOLLOW && !places.iter().any(|p| r[0] >= p[0] && r[1] <= p[1] && r[2] >= p[2] && r[3] <= p[3])
    });
    let mut merged: Vec<[i32; 4]> = Vec::new();
    for mut place in places {
        while let Some(at) = merged.iter().position(|&other| joined(other, place)) {
            let other = merged.swap_remove(at);
            place = [place[0].min(other[0]), place[1].max(other[1]), place[2].min(other[2]), place[3].max(other[3])];
        }
        merged.push(place);
    }
    all.extend(merged.into_iter().map(|place| Zone::new(FOLLOW, place)));
    write(&all)
}

/// Adds `delta` to the height of the last `count` zones of a part, when they look at it.
pub fn raise_last(part: &mut [u8], count: usize, delta: f32) {
    let total = zones(part).len();
    for index in total.saturating_sub(count)..total {
        let zone = 4 + index * ZONE;
        let word = |at: usize| part.get(zone + at..zone + at + 2).map(|b| i16::from_le_bytes([b[0], b[1]]));
        if let (Some(check), Some(height)) = (word(CHECK_HEIGHT_AT), word(HEIGHT_AT)) {
            if check != 0 {
                part[zone + HEIGHT_AT..zone + HEIGHT_AT + 2].copy_from_slice(&((f32::from(height) + delta).round() as i16).to_le_bytes());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(rects: &[[u16; 4]]) -> Vec<u8> {
        let mut out = (rects.len() as u32).to_le_bytes().to_vec();
        for r in rects {
            let mut zone = [7u8; ZONE];
            for (i, v) in r.iter().enumerate() {
                zone[RECT_AT + 2 * i..RECT_AT + 2 * i + 2].copy_from_slice(&v.to_le_bytes());
            }
            out.extend(zone);
        }
        out
    }

    #[test]
    fn the_zones_move_with_the_blocks() {
        // Two blocks at (3, 3) and (4, 3) go to (0, 2): 120 columns at the left, 40 rows up.
        let source = part(&[[125, 157, 140, 199], [125, 157, 120, 139], [0, 10, 0, 10]]);
        let dest = part(&[[80, 119, 80, 115], [90, 100, 5, 30]]);
        let (made, came) = copy(&source, &dest, &[(3, 3), (4, 3)], (0, 2)).unwrap();
        let rects: Vec<[i32; 4]> = zones(&made).into_iter().map(rect).collect();
        // The zone of Oldale stays, the old one of the new place goes, the two of the map come.
        assert_eq!((came, rects), (2, vec![[80, 119, 80, 115], [85, 117, 20, 79], [85, 117, 0, 19]]));
        assert_eq!(copy(&part(&[]), &part(&[]), &[(3, 3)], (0, 0)), None);
    }

    #[test]
    fn a_new_block_has_a_camera_that_follows() {
        let dest = part(&[[90, 100, 5, 30], [401, 410, 161, 170]]);
        let made = follow(&follow(&dest, &[(4, 10)]), &[(4, 10)]);
        // The older zones of the block go, the zone of another place stays, and a second call adds nothing.
        let zones = read(&made);
        assert_eq!(zones.iter().map(Zone::rect).collect::<Vec<_>>(), vec![[90, 100, 5, 30], [400, 439, 160, 199]]);
        assert_eq!((zones[1].end(), zones[1].direction(), zones[1].height()), (View::USUAL, Direction::Fixed, None));
        // Blocks that touch the first one, later: one zone for all of them. A block far away has its own.
        let zones = read(&follow(&made, &[(4, 9), (5, 9), (6, 9), (12, 2)]));
        let rects: Vec<[i32; 4]> = zones.iter().map(Zone::rect).collect();
        assert_eq!(rects.len(), 3);
        assert!(rects.contains(&[360, 439, 160, 279]) && rects.contains(&[80, 119, 480, 519]));
    }

    #[test]
    fn the_frame_of_the_camera_grows_for_a_new_block() {
        let tile = crate::events::TILE;
        let mut part = 2u32.to_le_bytes().to_vec();
        for (rect, mode) in [([402.5, 631.5, 163.5, 517.5], 0u32), ([414.5, 440.5, 444.5, 478.5], 1)] {
            part.extend(rect.iter().flat_map(|v: &f32| (v * tile).to_le_bytes()));
            part.extend(mode.to_le_bytes());
        }
        let before = part.clone();
        let_in(&mut part, &[(4, 9)]);
        let value = |at: usize| f32::from_le_bytes([part[at], part[at + 1], part[at + 2], part[at + 3]]) / tile;
        assert_eq!([value(4), value(8), value(12), value(16)], [362.5, 631.5, 162.5, 517.5]);
        // The rectangle that the camera stays out of does not change.
        assert_eq!(part[24..], before[24..]);
    }

    #[test]
    fn the_fields_of_a_zone_are_written_and_read() {
        let mut zone = Zone::new("cave_entry_long_name", [5, 9, 40, 44]);
        assert_eq!((zone.name().as_str(), zone.rect(), zone.direction(), zone.start(), zone.ends_normal()), ("cave_entry_long", [5, 9, 40, 44], Direction::Fixed, None, false));
        assert_eq!(zone.end(), View::USUAL);
        let close = View { raise: 1.0, tilt: -20.0, turn: 90.0, field: 40.0, distance: 100.0 };
        zone.set_start(Some(&close));
        zone.set_direction(Direction::Across);
        zone.set_height(Some(-18));
        assert_eq!((zone.start(), zone.height()), (Some(close), Some(-18)));
        assert_eq!(zone.view_at(0.0), close);
        assert!((zone.view_at(1.0).distance - View::USUAL.distance).abs() < 0.01);
        assert!(zone.touches((40, 0), 40) && !zone.touches((0, 0), 40) && !zone.touches((40, 40), 40));
        // Looking straight down from the south: above the player and behind.
        let eye = View { raise: 0.0, tilt: -45.0, turn: 0.0, field: 30.0, distance: 100.0 }.eye([0.0, 0.0, 0.0]);
        assert!(eye[1] > 70.0 && eye[2] > 70.0 && eye[0].abs() < 0.01);
        assert_eq!(read(&write(&[zone.clone()])), vec![zone]);
    }

    /// With the dump: the zones of every tileset are read and written without a change.
    #[test]
    fn every_zone_of_the_game_comes_back_the_same() {
        let Ok(dir) = std::env::var("GEN6_DUMP") else { return };
        let dump = gen6_core::Dump::open(&dir).unwrap();
        let garc = gen6_core::Garc::open(&dump.archive(14)).unwrap();
        let (mut packs, mut count) = (0, 0);
        for tileset in 0.. {
            let Some(raw) = garc.first_file(tileset) else { break };
            let pack = if raw.first() == Some(&0x11) { gen6_core::lz::decompress(raw).unwrap() } else { raw.to_vec() };
            let Ok((_, parts)) = gen6_core::bundle::split(&pack) else { continue };
            let Some(part) = parts.get(3).filter(|part| part.len() >= 4) else { continue };
            let zones = read(part);
            if zones.is_empty() {
                continue;
            }
            assert_eq!(write(&zones), part.to_vec(), "tileset {tileset}");
            for zone in &zones {
                let mut same = zone.clone();
                same.set_rect(zone.rect());
                same.set_end(&zone.end());
                same.set_height(zone.height());
                same.set_direction(zone.direction());
                assert_eq!(&same, zone, "tileset {tileset}");
            }
            (packs, count) = (packs + 1, count + zones.len());
        }
        println!("{count} zones in {packs} tilesets");
        assert!(count > 400);
    }
}
