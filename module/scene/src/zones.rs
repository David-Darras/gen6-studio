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

//! The camera of a map while the player walks: the one of the map, and the ones of the camera zones that the player goes through.
//!
//! The camera of a frame depends on the frames before it: the game goes slowly from the camera of a zone to the next one.

use gen6_zone::data::MapCamera;

const ZONE: usize = 100;
/// The camera of the map takes the place of the one of the zone.
const OF_THE_MAP: u16 = 0xFFFF;
/// The zone keeps the camera of the zone before it.
const KEEPS: u8 = 2;
/// How far from the height of the zone the player can be, in units.
const NEAR: f32 = 9.0;

/// How the camera of a zone goes from its start to its end.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    /// From one side of the rectangle to the other one.
    Columns,
    Rows,
    /// From the sides to the middle. The part of the way where the end is reached.
    Middle(f32),
    /// Always the end.
    Still,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    /// The rectangle: the first and the last row, then the first and the last column.
    Tiles { rows: [f32; 2], columns: [f32; 2], way: Way },
    /// The middle, half the size of the part that has the whole effect, and the distance where the effect starts.
    Round { middle: [f32; 2], half: [f32; 2], radius: f32 },
}

#[derive(Clone, Debug, PartialEq)]
struct Zone {
    shape: Shape,
    height: Option<f32>,
    priority: i8,
    keeps: bool,
    /// 1 when the camera swings, 3 when the end has its place at once.
    filter: u8,
    /// The camera of the start and the one of the end: `None` for the one of the map.
    from: Option<MapCamera>,
    to: Option<MapCamera>,
    blend: u32,
}

impl Zone {
    fn read(data: &[u8]) -> Zone {
        let word = |at: usize| u16::from_le_bytes([data[at], data[at + 1]]);
        let tile = |at: usize| f32::from(word(at));
        let blend = u32::from(word(18));
        let camera = |at: usize| {
            let value = |n: usize| f32::from_le_bytes(std::array::from_fn(|i| data[at + 4 * n + i]));
            let mut camera = MapCamera { side: value(0), raise: value(1), tilt: value(2), turn: value(3), field: value(4), distance: value(5), roll: value(6), blend };
            if data[16] == 0 {
                camera.stand_up();
            }
            camera
        };
        let round = data[17] == 0;
        let shape = if round {
            let half = [tile(56) / 2.0, tile(58) / 2.0];
            Shape::Round { middle: [tile(52) + half[0], tile(54) + half[1]], half, radius: tile(60) }
        } else {
            let sorted = |a: f32, b: f32| [a.min(b), a.max(b)];
            let way = match word(64) {
                1 => Way::Columns,
                2 => Way::Rows,
                7 => Way::Middle(tile(70) / f32::from(u16::MAX)),
                _ => Way::Still,
            };
            Shape::Tiles { rows: sorted(tile(52), tile(54)), columns: sorted(tile(56), tile(58)), way }
        };
        let (check, height) = if round { (64, 66) } else { (60, 62) };
        Zone {
            shape,
            height: (word(check) != 0).then(|| f32::from(word(height) as i16)),
            priority: data[20] as i8,
            keeps: data[22] & KEEPS != 0,
            filter: data[23],
            from: (!round && word(66) != OF_THE_MAP).then(|| camera(72)),
            to: (round || word(68) != OF_THE_MAP).then(|| camera(24)),
            blend,
        }
    }

    /// For a round zone that has the tile, the distance to its middle. 0 for a rectangle.
    fn has(&self, [x, z]: [f32; 2], height: &mut dyn FnMut() -> f32) -> Option<f32> {
        let (x, z) = (x.floor(), z.floor());
        let far = match self.shape {
            Shape::Tiles { rows, columns, .. } => (z >= rows[0] && z <= rows[1] && x >= columns[0] && x <= columns[1]).then_some(0.0),
            Shape::Round { middle, radius, .. } => Some((x + 0.5 - middle[0]).hypot(z + 0.5 - middle[1])).filter(|far| *far <= radius + 0.3),
        }?;
        self.height.is_none_or(|level| (height().trunc() - level).abs() < NEAR).then_some(far)
    }

    /// How far the camera is on its way from the start (0) to the end (1).
    fn part(&self, [x, z]: [f32; 2]) -> f32 {
        let along = |value: f32, from: f32, to: f32| if to > from { ((value - from) / (to - from)).clamp(0.0, 1.0) } else { 1.0 };
        // The distance to the side of a box around the middle, on the line that goes through the player.
        let side = |away: [f32; 2], half: [f32; 2]| (0..2).filter(|&i| away[i].abs() > 0.001).map(|i| away[0].hypot(away[1]) * half[i] / away[i].abs()).fold(f32::MAX, f32::min);
        let part = match self.shape {
            Shape::Tiles { way: Way::Still, .. } => 1.0,
            Shape::Tiles { columns, way: Way::Columns, .. } => along(x, columns[0] + 0.5, columns[1] + 0.5),
            Shape::Tiles { rows, way: Way::Rows, .. } => along(z, rows[0] + 0.5, rows[1] + 0.5),
            Shape::Tiles { rows, columns, way: Way::Middle(inner) } => {
                let half = [(columns[1] + 1.0 - columns[0]) / 2.0, (rows[1] + 1.0 - rows[0]) / 2.0];
                let away = [x - columns[0] - half[0], z - rows[0] - half[1]];
                let edge = side(away, half);
                if edge == f32::MAX { 1.0 } else { 1.0 - along(away[0].hypot(away[1]), edge * inner, edge) }
            }
            Shape::Round { middle, half, radius } => {
                let away = [x - middle[0], z - middle[1]];
                if away[0].abs() <= half[0] && away[1].abs() <= half[1] {
                    1.0
                } else {
                    let edge = side(away, half);
                    if edge < radius { 1.0 - along(away[0].hypot(away[1]), edge, radius) } else { 1.0 }
                }
            }
        };
        match self.filter {
            2 => {
                let start = 20f32.to_radians();
                0.5 * (start.cos() - (start + part * std::f32::consts::PI).cos())
            }
            3 => 1.0,
            _ => 0.5 - 0.5 * (part * std::f32::consts::PI).cos(),
        }
    }
}

/// The camera between two cameras.
fn between(from: &MapCamera, to: &MapCamera, part: f32) -> MapCamera {
    if part <= 0.0 {
        return *from;
    }
    if part >= 1.0 {
        return *to;
    }
    let mix = |a: f32, b: f32| a + (b - a) * part;
    let turn = |a: f32, b: f32| a + ((b - a + 180.0).rem_euclid(360.0) - 180.0) * part;
    MapCamera {
        side: mix(from.side, to.side),
        raise: mix(from.raise, to.raise),
        tilt: turn(from.tilt, to.tilt),
        turn: turn(from.turn, to.turn),
        roll: turn(from.roll, to.roll),
        field: mix(from.field, to.field),
        distance: mix(from.distance, to.distance),
        blend: to.blend,
    }
}

fn same(a: &MapCamera, b: &MapCamera) -> bool {
    let near = |a: f32, b: f32| (a - b).abs() < 0.02;
    near(a.side, b.side) && near(a.raise, b.raise) && near(a.tilt, b.tilt) && near(a.turn, b.turn) && near(a.roll, b.roll) && near(a.field, b.field) && near(a.distance, b.distance)
}

/// The cameras of a map: its own one and its zones.
#[derive(Clone, Debug, PartialEq)]
pub struct Cameras {
    pub map: MapCamera,
    zones: Vec<Zone>,
}

impl Cameras {
    /// `part` is the part of the area that has the zones.
    pub fn new(map: MapCamera, part: &[u8]) -> Cameras {
        let count = part.first_chunk().map_or(0, |b| u32::from_le_bytes(*b) as usize);
        // The third kind of zone plays a file of movements: the games have none.
        let zones = part.get(4..).unwrap_or_default().chunks_exact(ZONE).take(count).filter(|data| data[17] < 2).map(Zone::read).collect();
        Cameras { map, zones }
    }

    /// The zone of a place.
    fn zone_at(&self, place: [f32; 2], height: &mut dyn FnMut() -> f32) -> Option<usize> {
        let (mut found, mut best, mut nearest) = (None, 0, f32::MAX);
        for (number, zone) in self.zones.iter().enumerate() {
            let round = matches!(zone.shape, Shape::Round { .. });
            let priority = if zone.priority < 0 { i8::from(round) } else { zone.priority };
            if priority < best {
                continue;
            }
            let Some(far) = zone.has(place, height) else { continue };
            if round && far >= nearest {
                continue;
            }
            if round {
                nearest = far;
            }
            (found, best) = (Some(number), priority);
        }
        found
    }

    fn of(&self, held: Option<(usize, f32)>) -> MapCamera {
        let Some((number, part)) = held else { return self.map };
        let zone = &self.zones[number];
        MapCamera { blend: zone.blend, ..between(&zone.from.unwrap_or(self.map), &zone.to.unwrap_or(self.map), part) }
    }
}

/// The camera at each frame since the player came in the map.
#[derive(Clone, Debug, Default)]
pub struct Walked {
    start: u32,
    frames: Vec<MapCamera>,
    zone: Option<usize>,
    held: Option<(usize, f32)>,
    wanted: Option<MapCamera>,
    /// The camera that the view leaves, and the frame when it does.
    left: Option<(MapCamera, usize)>,
}

impl Walked {
    /// The camera at a frame, for a player who is in the map since `start`. `player` gives the place in tiles, `height` the one in units.
    pub fn at(&mut self, cameras: &Cameras, start: u32, frame: f32, player: &dyn Fn(f32) -> [f32; 2], height: &dyn Fn(f32) -> f32) -> MapCamera {
        if cameras.zones.is_empty() {
            return cameras.map;
        }
        if self.start != start {
            *self = Walked { start, ..Walked::default() };
        }
        let since = (frame - start as f32).max(0.0);
        let last = since.ceil() as usize;
        while self.frames.len() <= last {
            let time = (start as usize + self.frames.len()) as f32;
            self.step(cameras, player(time), &mut || height(time));
        }
        between(&self.frames[since as usize], &self.frames[last], since.fract())
    }

    fn step(&mut self, cameras: &Cameras, place: [f32; 2], height: &mut dyn FnMut() -> f32) {
        let zone = cameras.zone_at(place, height);
        let kept = zone.is_some_and(|zone| cameras.zones[zone].keeps);
        let changed = !kept && zone != self.zone;
        self.zone = zone;
        if !kept {
            self.held = zone.map(|zone| (zone, cameras.zones[zone].part(place)));
        }
        let wanted = cameras.of(self.held);
        let now = self.frames.len();
        if let (true, Some(before), Some(last)) = (changed, self.wanted, self.frames.last()) {
            if !same(&before, &wanted) {
                self.left = Some((*last, now));
            }
        }
        self.wanted = Some(wanted);
        let view = match self.left {
            Some((left, at)) if now - at < wanted.blend as usize => {
                let part = (now - at + 1) as f32 / wanted.blend as f32;
                between(&left, &wanted, 0.5 - 0.5 * (part * std::f32::consts::PI).cos())
            }
            _ => wanted,
        };
        self.frames.push(view);
    }
}

#[cfg(test)]
mod test {
    use super::*;

    const MAP: MapCamera = MapCamera { side: 0.0, raise: 15.85, tilt: -40.0, turn: 0.0, roll: 0.0, field: 30.0, distance: 250.0, blend: 10 };

    fn zone(rect: [u16; 4], way: u16, filter: u8, distance: f32) -> Vec<u8> {
        let mut data = vec![0; ZONE];
        (data[16], data[17], data[18], data[20], data[23]) = (1, 1, 4, 255, filter);
        for (i, value) in rect.into_iter().chain([0, 0, way, OF_THE_MAP, 0, 0]).enumerate() {
            data[52 + 2 * i..54 + 2 * i].copy_from_slice(&value.to_le_bytes());
        }
        for (i, value) in [0.0, 15.85, -40.0, 0.0, 30.0, distance, 0.0].into_iter().enumerate() {
            data[24 + 4 * i..28 + 4 * i].copy_from_slice(&f32::to_le_bytes(value));
        }
        data
    }

    #[test]
    fn the_camera_goes_slowly_in_a_zone_and_comes_back() {
        let part = [1u32.to_le_bytes().to_vec(), zone([0, 9, 10, 19], 0, 3, 450.0)].concat();
        let cameras = Cameras::new(MAP, &part);
        // One tile for each frame: the zone starts at the frame 10 and ends at the frame 19.
        let mut walked = Walked::default();
        let mut at = |frame: f32| walked.at(&cameras, 0, frame, &|time| [time, 5.0], &|_| 0.0).distance;
        assert_eq!(at(9.0), 250.0);
        assert!((at(11.0) - 350.0).abs() < 0.1, "the half after 2 of the 4 frames");
        assert_eq!(at(14.0), 450.0);
        assert!((at(24.0) - 350.0).abs() < 0.1, "the camera of the map takes its own 10 frames");
        assert_eq!(at(30.0), 250.0);
        // The frames before stay the same.
        assert_eq!(at(9.0), 250.0);
    }

    #[test]
    fn the_camera_follows_the_way_of_the_zone() {
        let part = [1u32.to_le_bytes().to_vec(), zone([0, 9, 10, 20], 1, 0, 450.0)].concat();
        let cameras = Cameras::new(MAP, &part);
        assert_eq!(cameras.zones[0].part([10.5, 1.0]), 0.0);
        assert!((cameras.zones[0].part([15.5, 1.0]) - 0.5).abs() < 0.001);
        assert_eq!(cameras.zones[0].part([20.5, 1.0]), 1.0);
        let mut walked = Walked::default();
        assert_eq!(walked.at(&cameras, 0, 0.0, &|_| [20.5, 1.0], &|_| 0.0).distance, 450.0, "no wait when the player comes in the map");
    }
}
