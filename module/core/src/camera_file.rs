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

//! The camera animations of the battles (the archive 3): where the numbers of a camera are in the file, so that a page can change
//! them without changing the size of the file.
//!
//! A file is a `CGFX` with one camera and one animation. The camera has a start place, a point that it looks at and an angle. The
//! animation moves each of these numbers with a curve of key frames (the frame, the value and the two slopes of each key), or holds
//! it with one fixed value. See `gen6_stage` for the way that the viewer plays the file.

const CAMERAS: usize = 5;
const CAMERA_ANIMATIONS: usize = 12;
const LISTS: usize = 0x1C;
const CONSTANT_CURVE: u32 = 2;
const SPLINE_KEYS: u32 = 8;
const NUMBER: u32 = 0;
const VECTOR: u32 = 4;
const PLACEMENT: u32 = 5;

/// The numbers that an animation moves, in the order of `CameraFile::tracks`.
pub const TRACK_NAMES: [&str; 11] = ["Position x", "Position y", "Position z", "Target x", "Target y", "Target z", "Up x", "Up y", "Up z", "Twist", "Angle"];
/// The place of the angle among the tracks (it is in radians in the file).
pub const ANGLE_TRACK: usize = 10;
/// The place of the twist among the tracks (it is in radians in the file).
pub const TWIST_TRACK: usize = 9;

/// A number that the animation moves.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    /// The place in `TRACK_NAMES`.
    pub number: usize,
    /// The place in the file of the fixed value, or none when the number has keys.
    pub fixed: Option<usize>,
    /// The place in the file of each key (four numbers: the frame, the value, the slope before and the slope after).
    pub keys: Vec<usize>,
}

/// A camera file with the places of its numbers.
#[derive(Clone, Debug, PartialEq)]
pub struct CameraFile {
    bytes: Vec<u8>,
    /// The places of the start position, of the point that the camera looks at, and of the angle (three numbers, three numbers, one).
    pub start_position: usize,
    pub start_target: usize,
    pub start_angle: usize,
    /// The number of frames of the animation.
    pub frames: f32,
    pub tracks: Vec<Track>,
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn word(&self, at: usize) -> Option<u32> {
        self.0.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn number(&self, at: usize) -> Option<f32> {
        self.word(at).map(f32::from_bits).filter(|v| v.is_finite())
    }

    fn follow(&self, at: usize) -> Option<usize> {
        let offset = self.word(at)?;
        (offset != 0).then(|| at.wrapping_add(offset as i32 as usize))
    }

    fn text(&self, at: usize) -> Option<&str> {
        let tail = self.0.get(at..)?;
        std::str::from_utf8(&tail[..tail.iter().position(|&b| b == 0)?]).ok()
    }

    fn entry(&self, list: usize, number: usize) -> Option<usize> {
        self.follow(list + 28 + 16 * number + 12)
    }

    /// The fixed value or the keys of a curve at `at`.
    fn curve(&self, at: usize) -> Option<(Option<usize>, Vec<usize>)> {
        let flags = self.word(at + 0x0C)?;
        if flags & CONSTANT_CURVE != 0 {
            self.number(at + 0x10)?;
            return Some((Some(at + 0x10), Vec::new()));
        }
        let segment = (self.word(at + 0x10)? > 0).then(|| self.follow(at + 0x14)).flatten()?;
        let kind = self.word(segment + 8)?;
        if kind & 1 != 0 {
            self.number(segment + 0x0C)?;
            return Some((Some(segment + 0x0C), Vec::new()));
        }
        if kind != SPLINE_KEYS {
            return None;
        }
        let count = (self.word(segment + 0x0C)? & 0xFFFF) as usize;
        let keys: Vec<usize> = (0..count).map(|k| segment + 0x14 + 16 * k).collect();
        keys.iter().all(|&key| (0..4).all(|n| self.number(key + 4 * n).is_some())).then_some((None, keys)).filter(|(_, keys)| !keys.is_empty())
    }
}

impl CameraFile {
    /// Reads a file. `None` when it is not a camera with an animation.
    pub fn parse(bytes: Vec<u8>) -> Option<CameraFile> {
        let file = Reader(&bytes);
        if !bytes.starts_with(b"CGFX") {
            return None;
        }
        let list = |number: usize| (file.word(LISTS + 8 * number)? > 0).then(|| file.follow(LISTS + 8 * number + 4)).flatten();
        let camera = file.entry(list(CAMERAS)?, 0)?;
        let animation = file.entry(list(CAMERA_ANIMATIONS)?, 0)?;
        if bytes.get(camera + 4..camera + 8)? != b"CCAM" || bytes.get(animation..animation + 4)? != b"CANM" {
            return None;
        }
        let (view, projection) = (file.follow(camera + 0xBC)?, file.follow(camera + 0xC0)?);
        let (start_position, start_target, start_angle) = (camera + 0x48, view + 8, projection + 0x10);
        let frames = file.number(animation + 0x14)?;
        let mut tracks = Vec::new();
        let (count, members) = (file.word(animation + 0x18)? as usize, file.follow(animation + 0x1C)?);
        for number in 0..count.min(16) {
            let member = file.entry(members, number)?;
            let (flags, name, kind) = (file.word(member)?, file.text(file.follow(member + 4)?)?, file.word(member + 8)?);
            let (first, numbers, slot, fixed, absent) = match (name, kind) {
                ("Transform", PLACEMENT) => (0, 3, 7, 6, 16),
                ("ViewUpdater.TargetPosition", VECTOR) => (3, 3, 0, 0, 3),
                ("ViewUpdater.UpwardVector", VECTOR) => (6, 3, 0, 0, 3),
                ("ViewUpdater.Twist", NUMBER) => (9, 1, 0, 0, 1),
                ("ProjectionUpdater.Fovy", NUMBER) => (10, 1, 0, 0, 1),
                _ => continue,
            };
            for k in 0..numbers {
                let at = member + 0x0C + 4 * (slot + k);
                if flags >> (absent + slot + k) & 1 != 0 {
                    continue;
                }
                let found = if flags >> (fixed + k) & 1 != 0 && kind != PLACEMENT {
                    file.number(at).map(|_| (Some(at), Vec::new()))
                } else {
                    file.follow(at).and_then(|curve| file.curve(curve))
                };
                if let Some((fixed, keys)) = found {
                    tracks.push(Track { number: first + k, fixed, keys });
                }
            }
        }
        Some(CameraFile { bytes, start_position, start_target, start_angle, frames, tracks })
    }

    /// The bytes of the file.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// A number of the file.
    pub fn get(&self, at: usize) -> f32 {
        self.bytes.get(at..at + 4).map_or(0.0, |b| f32::from_bits(u32::from_le_bytes([b[0], b[1], b[2], b[3]])))
    }

    /// Changes a number of the file. Gives false for a place outside the file or a number that is not finite.
    pub fn set(&mut self, at: usize, value: f32) -> bool {
        match self.bytes.get_mut(at..at + 4) {
            Some(slot) if value.is_finite() => {
                slot.copy_from_slice(&value.to_bits().to_le_bytes());
                true
            }
            _ => false,
        }
    }

    /// The track of a number (a place in `TRACK_NAMES`), when the animation moves it.
    pub fn track(&self, number: usize) -> Option<&Track> {
        self.tracks.iter().find(|track| track.number == number)
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// With the dump of the game: the 136 camera files of the archive 3 are read, and a changed number comes back.
    #[test]
    fn the_cameras_of_the_dump_are_read() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let archive = crate::Garc::open(&crate::archive_path(std::path::Path::new(&root), 3)).unwrap();
        let mut read = 0;
        let mut with_keys = 0;
        for id in 0..archive.file_count() {
            let Some(bytes) = archive.first_file(id) else { continue };
            let Some(mut file) = CameraFile::parse(bytes.to_vec()) else { continue };
            read += 1;
            assert!(file.frames >= 0.0);
            if let Some(key) = file.tracks.iter().find_map(|track| track.keys.first().copied()) {
                with_keys += 1;
                let old = file.get(key + 4);
                assert!(file.set(key + 4, old + 1.0));
                assert_eq!(file.get(key + 4), old + 1.0);
                assert_eq!(file.bytes().len(), bytes.len());
            }
        }
        assert!(read >= 100, "{read} cameras");
        assert!(with_keys > 50, "{with_keys} with keys");
    }

    #[test]
    fn a_number_that_is_not_finite_is_refused() {
        let mut file = CameraFile { bytes: vec![0; 8], start_position: 0, start_target: 0, start_angle: 0, frames: 0.0, tracks: Vec::new() };
        assert!(!file.set(0, f32::NAN));
        assert!(!file.set(6, 1.0));
        assert!(file.set(4, 2.5));
        assert_eq!(file.get(4), 2.5);
    }
}
