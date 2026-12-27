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

//! The files that a cutscene loads: the animations of the bones of a model, and the model of a character of the maps with its programs.
//!
//! An animation has one track for each bone that it moves. A value that never changes is written once, the other ones once for each frame:
//! the game has files of the same form.

use crate::animate;
use crate::bch::{self, Section, Strings};
use gen6_core::posing::{quaternion_of, rotation_zyx, BoneValues};

/// The list of the animations of the bones, in the lists of a file.
const JOINT_LIST: usize = 8;
/// The list of the programs that draw the materials.
const PROGRAM_LIST: usize = 2;
/// The size of the header of a file of X and Y.
const HEADER: usize = 0x38;
/// The kind of a track whose rotation is a quaternion.
const QUATERNION_TRACK: u32 = 7 << 16;

/// What an animation does to one bone: one value for each frame. An empty list leaves the value of the model.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub bone: String,
    pub scale: Vec<[f32; 3]>,
    pub rotation: Vec<[f32; 4]>,
    pub translation: Vec<[f32; 3]>,
}

/// An animation of the bones of a model. The frames count from 0 to `last`.
#[derive(Clone, Debug, PartialEq)]
pub struct JointAnimation {
    pub name: String,
    pub last: usize,
    pub looped: bool,
    pub tracks: Vec<Track>,
}

/// One value when the list never changes.
fn fewer<const N: usize>(values: &mut Vec<[f32; N]>) {
    let same = values.first().is_some_and(|first| values.iter().all(|value| value.iter().zip(first).all(|(a, b)| (a - b).abs() <= 1e-6 * a.abs().max(1.0))));
    if same {
        values.truncate(1);
    }
}

impl JointAnimation {
    /// The animation from the values of the bones at each frame: the first list is for the frame 0. `rest` gives the name and the scale of
    /// each bone in the model.
    pub fn of_frames(name: &str, looped: bool, rest: &[(String, [f32; 3])], frames: &[Vec<Option<BoneValues>>]) -> JointAnimation {
        let mut tracks = Vec::new();
        for (at, (bone, scale)) in rest.iter().enumerate() {
            let values: Option<Vec<&BoneValues>> = frames.iter().map(|frame| frame.get(at)?.as_ref()).collect();
            let Some(values) = values.filter(|values| !values.is_empty()) else { continue };
            let mut track = Track { bone: bone.clone(), ..Track::default() };
            for value in values {
                let mut turn = quaternion_of(&value.rotation);
                // The two opposite quaternions are the same rotation: the one near the last frame has no jump.
                if track.rotation.last().is_some_and(|last| last.iter().zip(&turn).map(|(a, b)| a * b).sum::<f32>() < 0.0) {
                    turn = turn.map(|v| -v);
                }
                track.rotation.push(turn);
                track.translation.push(value.translation);
                track.scale.push(value.scale);
            }
            if track.scale.iter().all(|value| value.iter().zip(scale).all(|(a, b)| (a - b).abs() < 1e-5)) {
                track.scale.clear();
            }
            fewer(&mut track.scale);
            fewer(&mut track.rotation);
            fewer(&mut track.translation);
            tracks.push(track);
        }
        JointAnimation { name: name.to_string(), last: frames.len().saturating_sub(1), looped, tracks }
    }

    /// The animation of a glTF file, for the bones of a model.
    pub fn of_gltf(name: &str, looped: bool, rest: &[(String, [f32; 3])], animation: &animate::Animation) -> JointAnimation {
        let frames: Vec<Vec<Option<BoneValues>>> = (0..=animation.frames)
            .map(|frame| {
                rest.iter()
                    .map(|(bone, scale)| {
                        let curves = animation.bones.get(bone)?;
                        let three = |list: &[animate::Curve; 3]| -> [f32; 3] { std::array::from_fn(|axis| list[axis].at(frame) as f32) };
                        Some(BoneValues { translation: three(&curves.translation), rotation: rotation_zyx(three(&curves.rotation)), scale: curves.scale.as_ref().map_or(*scale, three) })
                    })
                    .collect()
            })
            .collect();
        JointAnimation::of_frames(name, looped, rest, &frames)
    }

    /// The bytes of the file. `older` is true for X and Y.
    pub fn write(&self, older: bool) -> Vec<u8> {
        let (mut sec, mut strs) = (Section::new(), Strings::new());
        bch::main_header(&mut sec, &[JOINT_LIST]);
        let names = bch::write_dict(&mut sec, &mut strs, &[self.name.as_str()]);
        let list = sec.tell();
        sec.ptr(0, list as u32 + 4);
        sec.patch_ptr(12 * JOINT_LIST, 0, list as u32);
        sec.patch(12 * JOINT_LIST + 4, 1);
        sec.patch_ptr(12 * JOINT_LIST + 8, 0, names as u32);
        // The animation: its name, its flags, its last frame, then the list of its tracks.
        let name = strs.get(&self.name);
        sec.ptr(1, name);
        // X and Y have the number of the lists of values in the high half, and the mark of a loop in the second byte.
        let changing = |count: usize| u32::from(count > 1);
        let lists: u32 = self.tracks.iter().map(|t| changing(t.scale.len()) + changing(t.rotation.len()) + changing(t.translation.len())).sum();
        let looped = u32::from(self.looped);
        sec.u32(if older { lists << 16 | looped << 8 } else { looped });
        sec.u32((self.last as f32).to_bits());
        if self.tracks.is_empty() {
            sec.u32(0);
        } else {
            let at = sec.tell() as u32;
            sec.ptr(0, at + 12);
        }
        sec.u32(self.tracks.len() as u32);
        sec.u32(0);
        let places = sec.tell();
        for _ in &self.tracks {
            sec.u32(0);
        }
        let mut number = 0;
        for (at, track) in self.tracks.iter().enumerate() {
            let element = sec.tell();
            sec.patch_ptr(places + 4 * at, 0, element as u32);
            let bone = strs.get(&track.bone);
            sec.ptr(1, bone);
            sec.u32(QUATERNION_TRACK);
            let mark = |count: usize, constant: u32, missing: u32| match count {
                0 => 1 << missing,
                1 => 1 << constant,
                _ => 0u32,
            };
            sec.u32(mark(track.translation.len(), 0, 3) | mark(track.rotation.len(), 1, 4) | mark(track.scale.len(), 2, 5));
            for _ in 0..3 {
                sec.u32(0);
            }
            self.values(&mut sec, element + 0x0c, &track.scale, &mut number, older);
            self.values(&mut sec, element + 0x10, &track.rotation, &mut number, older);
            self.values(&mut sec, element + 0x14, &track.translation, &mut number, older);
        }
        let none = Section::new();
        if older {
            return bch::build_old(&mut sec, &strs, &none, &none, (0, 0));
        }
        let mut bytes = bch::build(&mut sec, &strs, &none, &none);
        // The files of the game without commands give no place for them.
        bytes[0x10..0x14].fill(0);
        bytes
    }

    /// One value, or a list with one value for each frame, and the pointer to it at `pointer`.
    fn values<const N: usize>(&self, sec: &mut Section, pointer: usize, values: &[[f32; N]], number: &mut u32, older: bool) {
        if values.is_empty() {
            return;
        }
        let at = sec.tell() as u32;
        sec.patch_ptr(pointer, 0, at);
        if values.len() > 1 {
            sec.u32(0);
            sec.u32((self.last as f32).to_bits());
            sec.u32(if older { *number << 16 } else { 0xFFFF_0000 });
            sec.ptr(0, at + 20);
            sec.u32(values.len() as u32);
            *number += 1;
        }
        for value in values.iter().flatten() {
            sec.u32(value.to_bits());
        }
    }
}

fn word(data: &[u8], at: usize) -> Result<usize, String> {
    data.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize).ok_or_else(|| "A model file is cut.".to_string())
}

/// The sections of a file of X and Y: the content, the texts, the commands, the raw data and the places of the pointers.
fn sections(data: &[u8]) -> Result<[&[u8]; 5], String> {
    if !data.starts_with(b"BCH") || data.get(4).is_none_or(|&version| version >= 0x21) {
        return Err("This is not a model file of X and Y.".into());
    }
    let mut found: [&[u8]; 5] = [&[]; 5];
    for (at, section) in found.iter_mut().enumerate() {
        let (start, length) = (word(data, 8 + 4 * at)?, word(data, 0x1c + 4 * at)?);
        *section = data.get(start..start + length).ok_or("A section of a model file is out of the file.")?;
    }
    Ok(found)
}

/// True when the texts of a model file of X and Y name the programs of the characters, and the file does not hold them.
pub fn needs_programs(model: &[u8]) -> bool {
    let Ok([content, texts, ..]) = sections(model) else { return false };
    word(content, 12 * PROGRAM_LIST + 4) == Ok(0) && texts.windows(10).any(|text| text == b"@FieldChar")
}

/// A model file of X and Y with the programs of another file. On the maps, the game gives the programs of the characters to their models;
/// in a cutscene, a model holds the ones that its materials name.
pub fn with_programs(model: &[u8], programs: &[u8]) -> Result<Vec<u8>, String> {
    let [content, texts, commands, raw, places] = sections(model)?;
    let [new_content, new_texts, new_commands, new_raw, new_places] = sections(programs)?;
    let count = word(new_content, 12 * PROGRAM_LIST + 4)?;
    if count == 0 || !new_commands.is_empty() || !new_raw.is_empty() {
        return Err("The file of the programs of the characters is not the one of the game.".into());
    }
    // The content keeps its place from the start of the file, for the programs that need one.
    let mut out = content.to_vec();
    out.resize(content.len().next_multiple_of(0x80), 0);
    let (base, text_base) = (out.len(), texts.len());
    out.extend_from_slice(new_content);
    let mut relocations: Vec<u32> = places.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    let put = |out: &mut Vec<u8>, at: usize, value: usize| out[at..at + 4].copy_from_slice(&(value as u32).to_le_bytes());
    for entry in new_places.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])) {
        let (kind, place) = (entry >> 25, (entry & 0x1FF_FFFF) as usize);
        let (at, moved) = match kind {
            0 => (4 * place, base),
            1 => (place, text_base),
            _ => return Err("The file of the programs of the characters has data that the import does not know.".into()),
        };
        // The lists at the start of the content are the ones of the model.
        if at < 12 * 15 {
            continue;
        }
        let value = word(new_content, at)? + moved;
        put(&mut out, base + at, value);
        relocations.push(kind << 25 | if kind == 0 { (base + at) / 4 } else { base + at } as u32);
    }
    let list = 12 * PROGRAM_LIST;
    put(&mut out, list, word(new_content, list)? + base);
    put(&mut out, list + 4, count);
    put(&mut out, list + 8, word(new_content, list + 8)? + base);
    for at in [list, list + 8] {
        if !relocations.contains(&(at as u32 / 4)) {
            relocations.push(at as u32 / 4);
        }
    }
    let texts = [texts, new_texts].concat();
    let texts_at = HEADER + out.len();
    let commands_at = (texts_at + texts.len()).next_multiple_of(0x10);
    let raw_at = (commands_at + commands.len()).next_multiple_of(0x80);
    let places_at = (raw_at + raw.len()).next_multiple_of(0x10);
    let mut file = model[..HEADER].to_vec();
    file.extend_from_slice(&out);
    for (start, section) in [(texts_at, texts.as_slice()), (commands_at, commands), (raw_at, raw)] {
        file.resize(start, 0);
        file.extend_from_slice(section);
    }
    file.resize(places_at, 0);
    file.extend(relocations.iter().flat_map(|entry| entry.to_le_bytes()));
    file.resize(file.len().next_multiple_of(0x80), 0);
    let work = |at: usize| Ok::<usize, String>(word(model, at)? + word(programs, at)?);
    let header = [HEADER, texts_at, commands_at, raw_at, places_at, out.len(), texts.len(), commands.len(), raw.len(), 4 * relocations.len(), work(0x30)?, work(0x34)?];
    for (at, value) in header.into_iter().enumerate() {
        put(&mut file, 8 + 4 * at, value);
    }
    Ok(file)
}

#[cfg(test)]
mod test {
    use super::*;
    use gen6_core::skeletal::{self, Rotation, Vector};
    use gen6_core::{Dump, Garc};

    fn archive() -> Option<Garc> {
        Garc::open(&Dump::open(&std::env::var("GEN6_DUMP").ok()?).ok()?.archive(152)).ok()
    }

    /// With the dump: the animations of the game that have quaternions are written again as they were.
    #[test]
    fn an_animation_is_written_as_the_game_has_it() {
        let Some(garc) = archive() else { return };
        let (mut same, mut bytes_same) = (0, 0);
        for number in 0..garc.file_count() {
            let Some(data) = garc.first_file_decompressed(number).filter(|data| data.starts_with(b"BCH")) else { continue };
            let Ok([game]) = skeletal::read(&data).map(|list| <[_; 1]>::try_from(list).unwrap_or_else(|_| [skeletal::Animation { name: String::new(), frames: 0.0, looped: false, tracks: Vec::new() }])) else { continue };
            let three = |vector: &Vector| match vector {
                Vector::Missing => Some(Vec::new()),
                Vector::Samples { first, values } if *first == 0.0 => Some(values.clone()),
                _ => None,
            };
            let tracks: Option<Vec<Track>> = game
                .tracks
                .iter()
                .map(|track| {
                    let rotation = match &track.rotation {
                        Rotation::Missing => Vec::new(),
                        Rotation::Quaternions { first, values } if *first == 0.0 => values.clone(),
                        _ => return None,
                    };
                    Some(Track { bone: track.bone.clone(), scale: three(&track.scale)?, rotation, translation: three(&track.translation)? })
                })
                .collect();
            let Some(tracks) = tracks.filter(|tracks| !tracks.is_empty()) else { continue };
            let older = data[4] < 0x21;
            let made = JointAnimation { name: game.name.clone(), last: game.frames as usize, looped: game.looped, tracks }.write(older);
            assert_eq!(skeletal::read(&made).unwrap(), vec![game.clone()], "file {number}");
            // The header has the same version, and no section that the file of the game has not.
            assert_eq!(made[..12], data[..12], "file {number}");
            assert_eq!(made.len() % 0x80, 0);
            let content = |file: &[u8]| { let start = word(file, 8).unwrap(); file[start..start + word(file, if older { 0x1c } else { 0x20 }).unwrap()].len() };
            bytes_same += usize::from(content(&made) == content(&data));
            same += 1;
        }
        eprintln!("ANIMATIONS {same} written again, {bytes_same} with a content of the same size");
        assert!(same >= 2, "{same}");
    }

    /// With the dump: the model of a character gets the programs that the game has for the cutscenes, and is read as before.
    #[test]
    fn a_character_gets_its_programs() {
        if !gen6_core::game::Game::current().is_x_y() {
            return;
        }
        let Some(garc) = archive() else { return };
        let dump = Dump::open(&std::env::var("GEN6_DUMP").unwrap()).unwrap();
        let people = Garc::open(&dump.archive(21)).unwrap();
        let programs = garc.first_file_decompressed(639).unwrap();
        for number in [3, 34, 60, 100, 190] {
            let pack = people.first_file_decompressed(number).unwrap();
            let start = u32::from_le_bytes(pack[4..8].try_into().unwrap()) as usize;
            let end = u32::from_le_bytes(pack[8..12].try_into().unwrap()) as usize;
            let model = &pack[start..end];
            assert!(needs_programs(model), "pack {number}");
            let made = with_programs(model, &programs).unwrap();
            assert!(!needs_programs(&made));
            assert_eq!(gen6_core::model::parse_model(&made).unwrap(), gen6_core::model::parse_model(model).unwrap(), "pack {number}");
            assert_eq!(gen6_core::model::parse_textures(&made).unwrap().len(), gen6_core::model::parse_textures(model).unwrap().len());
            let names: Vec<String> = crate::template::Template::open(&made).unwrap().programs().into_iter().map(|(name, _)| name).collect();
            assert_eq!(names, crate::template::Template::open(&programs).unwrap().programs().into_iter().map(|(name, _)| name).collect::<Vec<_>>());
            eprintln!("PROGRAMS of the pack {number}: {names:?}, {} bytes for {}", made.len(), model.len());
        }
    }
}
