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

//! The choreography files of the moves (the archive 34): a header, then the steps one after the other, then an end mark.
//!
//! A step has a header of 14 bytes (the first and the last frame, the group of objects, the condition, the type) and the parameters of its
//! type (see `schema.rs` for the sizes and the meaning of the bytes). The file keeps what the Studio does not know (the header and the bytes
//! after the last step), so a file that is read and written again has the same bytes.

use crate::schema::{self, ParamKind, StepKind, STEP_SIZES};
use crate::{demo, xy};

/// The size of the header of the file.
pub const FILE_HEADER: usize = 16;
/// The size of the header of a step.
pub const STEP_HEADER: usize = 14;
/// Where the last frame of the choreography is in the header of the file.
const LAST_FRAME_AT: usize = 12;

/// A step of a choreography.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub start: i32,
    pub end: i32,
    /// The object that the step makes or moves (0 is the usual group).
    pub group: u16,
    /// When the step plays (a number of the list `Step Condition`; 0 always).
    pub condition: u16,
    pub kind: u16,
    /// The parameters, as many bytes as the type needs.
    pub data: Vec<u8>,
}

/// A choreography: the header of the file, the steps and the bytes after the end mark.
#[derive(Clone, Debug, PartialEq)]
pub struct MoveChoreography {
    header: [u8; FILE_HEADER],
    pub steps: Vec<Step>,
    tail: Vec<u8>,
    /// The file has the numbers of X and Y.
    x_y: bool,
    /// The file is a cutscene, not the choreography of a move.
    cutscene: bool,
}

/// A value of a parameter.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Int(i32),
    Bool(bool),
    Float(f32),
    Vec3([f32; 3]),
    Text(String),
    /// The bytes of a parameter that the page does not edit (curves, windows).
    Bytes(Vec<u8>),
}

/// The type of step of a number.
pub fn kind_of(number: u16) -> Option<&'static StepKind> {
    kinds().iter().find(|kind| kind.number == number)
}

/// The types of steps of the page that draws: the ones of the choreographies of the moves, or the ones of the sequences of the game.
pub fn kinds() -> &'static [StepKind] {
    if demo::active() {
        demo::kinds()
    } else if is_x_y() {
        static KINDS: std::sync::OnceLock<Vec<StepKind>> = std::sync::OnceLock::new();
        KINDS.get_or_init(|| schema::KINDS.iter().filter(|kind| xy::written(kind.number).is_some()).copied().collect())
    } else {
        schema::KINDS
    }
}

/// The files of the current game have the numbers of X and Y.
fn is_x_y() -> bool {
    gen6_core::game::Game::current().is_x_y()
}

/// The type and the size of the values of a number of a file of X and Y.
fn read_x_y(cutscene: bool, file_kind: u16) -> Option<(u16, usize)> {
    if cutscene { demo::read_x_y(file_kind) } else { xy::read(file_kind) }
}

/// The number in a file of X and Y and the size of the values of a type.
fn written_x_y(cutscene: bool, kind: u16) -> Option<(u16, usize)> {
    if cutscene { demo::written_x_y(kind) } else { xy::written(kind) }
}

/// The size of the values of a type of step.
fn size_of(kind: u16) -> Option<usize> {
    if demo::active() { demo::size_of(kind) } else { STEP_SIZES.get(kind as usize).map(|size| *size as usize) }
}

fn int_at(bytes: &[u8], at: usize) -> i32 {
    i32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

impl MoveChoreography {
    /// A choreography with no step, as the plugin starts a new one: the text `SESD`, the version 2, and no length.
    pub fn empty() -> MoveChoreography {
        let mut header = [0u8; FILE_HEADER];
        header[..4].copy_from_slice(&0x4453_4553u32.to_le_bytes());
        header[4..8].copy_from_slice(&2i32.to_le_bytes());
        MoveChoreography { header, steps: Vec::new(), tail: (-1i32).to_le_bytes().to_vec(), x_y: is_x_y(), cutscene: demo::active() }
    }

    /// Reads a file.
    pub fn parse(bytes: &[u8]) -> Result<MoveChoreography, String> {
        MoveChoreography::parse_numbered(bytes, is_x_y())
    }

    fn parse_numbered(bytes: &[u8], x_y: bool) -> Result<MoveChoreography, String> {
        if bytes.len() < FILE_HEADER + 4 {
            return Err("The choreography file is too small.".to_string());
        }
        let mut header = [0u8; FILE_HEADER];
        header.copy_from_slice(&bytes[..FILE_HEADER]);
        let mut steps = Vec::new();
        let mut at = FILE_HEADER;
        loop {
            if at + 4 > bytes.len() {
                return Err("The choreography file has no end mark.".to_string());
            }
            if int_at(bytes, at) == -1 {
                break;
            }
            if at + STEP_HEADER > bytes.len() {
                return Err(format!("A step is cut at the byte {at}."));
            }
            let kind = u16::from_le_bytes([bytes[at + 12], bytes[at + 13]]);
            let unknown = || format!("The type of step {kind} is not known (byte {at}).");
            let (kind, size) = if x_y { read_x_y(demo::active(), kind).ok_or_else(unknown)? } else { (kind, size_of(kind).ok_or_else(unknown)?) };
            let end = at + STEP_HEADER + size;
            if end > bytes.len() {
                return Err(format!("A step of the type {kind} is cut at the byte {at}."));
            }
            steps.push(Step { start: int_at(bytes, at), end: int_at(bytes, at + 4), group: u16::from_le_bytes([bytes[at + 8], bytes[at + 9]]), condition: u16::from_le_bytes([bytes[at + 10], bytes[at + 11]]), kind, data: bytes[at + STEP_HEADER..end].to_vec() });
            // The page shows all the parameters of the type: the ones that the file does not have are 0.
            if let Some(step) = steps.last_mut() {
                step.data.resize(step.data.len().max(size_of(kind).unwrap_or(0)), 0);
            }
            at = end;
        }
        Ok(MoveChoreography { header, steps, tail: bytes[at..].to_vec(), x_y, cutscene: demo::active() })
    }

    /// The bytes of the file.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = self.header.to_vec();
        for step in &self.steps {
            out.extend_from_slice(&step.start.to_le_bytes());
            out.extend_from_slice(&step.end.to_le_bytes());
            out.extend_from_slice(&step.group.to_le_bytes());
            out.extend_from_slice(&step.condition.to_le_bytes());
            // `new_step` makes no step that the game does not have.
            let (kind, size) = self.x_y.then(|| written_x_y(self.cutscene, step.kind)).flatten().unwrap_or((step.kind, step.data.len()));
            out.extend_from_slice(&kind.to_le_bytes());
            out.extend_from_slice(&step.data[..size.min(step.data.len())]);
        }
        out.extend_from_slice(&self.tail);
        out
    }

    /// The last frame that the header gives.
    pub fn last_frame(&self) -> i32 {
        int_at(&self.header, LAST_FRAME_AT)
    }

    /// The last frame of the steps: the choreography is this long.
    pub fn length(&self) -> i32 {
        self.steps.iter().map(|step| step.end.max(step.start)).max().unwrap_or(0)
    }

    /// Takes the frames `from` to `to` out of the choreography: the steps that start and end in them go, and what comes later comes
    /// earlier. A step that goes over a limit of the cut keeps its other part. Gives the number of steps that went.
    pub fn cut(&mut self, from: i32, to: i32) -> usize {
        if from < 0 || to < from {
            return 0;
        }
        let count = to - from + 1;
        let moved = |frame: i32| if frame < from { frame } else if frame > to { frame - count } else { from };
        let steps = self.steps.len();
        self.steps.retain(|step| !(step.start >= from && step.end.max(step.start) <= to));
        for step in &mut self.steps {
            // A last frame before the first one is not a length: it stays.
            if step.end >= step.start {
                step.end = moved(step.end);
            }
            step.start = moved(step.start);
        }
        let last = moved(self.last_frame()).max(self.length());
        self.header[LAST_FRAME_AT..LAST_FRAME_AT + 4].copy_from_slice(&last.to_le_bytes());
        steps - self.steps.len()
    }

    /// Puts the last frame of the header at the end of the last step when a step goes after it.
    pub fn fit_header(&mut self) {
        let length = self.length();
        if length > self.last_frame() {
            self.header[LAST_FRAME_AT..LAST_FRAME_AT + 4].copy_from_slice(&length.to_le_bytes());
        }
    }

    /// Moves a step to where its first frame puts it among the others, and gives its new place. The game reads the steps
    /// in the order of the file and stops at a step that starts before the one above it. A step passes only the steps that
    /// it must: one that goes later lands before the steps of its new frame, one that goes earlier lands after them.
    pub fn put_in_order(&mut self, mut place: usize) -> usize {
        while place > 0 && place < self.steps.len() && self.steps[place - 1].start > self.steps[place].start {
            self.steps.swap(place - 1, place);
            place -= 1;
        }
        while place + 1 < self.steps.len() && self.steps[place + 1].start < self.steps[place].start {
            self.steps.swap(place, place + 1);
            place += 1;
        }
        place
    }

    /// A new step of a type, with the parameters at 0 (a bool at false, a float at 0).
    pub fn new_step(kind: u16, start: i32, end: i32) -> Option<Step> {
        let size = size_of(kind)?;
        if is_x_y() && written_x_y(demo::active(), kind).is_none() {
            return None;
        }
        Some(Step { start, end, group: 0, condition: 0, kind, data: vec![0; size] })
    }
}

impl Step {
    /// The value of a parameter of the type of the step.
    pub fn value(&self, param: &schema::Param) -> Value {
        let bytes = &self.data[param.offset..param.offset + param.size];
        match param.kind {
            ParamKind::Int | ParamKind::Choice(_) | ParamKind::List(_) | ParamKind::Asset(_) => Value::Int(int_at(bytes, 0)),
            ParamKind::Bool => Value::Bool(int_at(bytes, 0) != 0),
            ParamKind::Float => Value::Float(f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])),
            ParamKind::Vec3 => Value::Vec3([0, 4, 8].map(|k| f32::from_le_bytes([bytes[k], bytes[k + 1], bytes[k + 2], bytes[k + 3]]))),
            ParamKind::Text(_) => Value::Text(String::from_utf8_lossy(&bytes[..bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len())]).to_string()),
            ParamKind::Keys5 | ParamKind::Windows6 => Value::Bytes(bytes.to_vec()),
        }
    }

    /// Writes the value of a parameter.
    pub fn set_value(&mut self, param: &schema::Param, value: &Value) {
        let bytes = &mut self.data[param.offset..param.offset + param.size];
        match value {
            Value::Int(v) => bytes[..4].copy_from_slice(&v.to_le_bytes()),
            Value::Bool(v) => bytes[..4].copy_from_slice(&i32::from(*v).to_le_bytes()),
            Value::Float(v) => bytes[..4].copy_from_slice(&v.to_le_bytes()),
            Value::Vec3(v) => {
                for (k, part) in v.iter().enumerate() {
                    bytes[4 * k..4 * k + 4].copy_from_slice(&part.to_le_bytes());
                }
            }
            Value::Text(text) => {
                bytes.fill(0);
                let used = text.len().min(bytes.len().saturating_sub(1));
                bytes[..used].copy_from_slice(&text.as_bytes()[..used]);
            }
            Value::Bytes(v) => {
                let used = v.len().min(bytes.len());
                bytes[..used].copy_from_slice(&v[..used]);
            }
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn a_small_choreography_is_written_as_it_was_read() {
        let mut bytes = vec![0u8; FILE_HEADER];
        bytes[12..16].copy_from_slice(&60i32.to_le_bytes());
        let kind = schema::KINDS.iter().find(|k| k.name == "Effect Spawn").unwrap();
        let mut step = MoveChoreography::new_step(kind.number, 15, 60).unwrap();
        step.set_value(&kind.params[0], &Value::Int(123));
        let choreography = MoveChoreography { header: bytes.clone().try_into().unwrap(), steps: vec![step], tail: Vec::new(), x_y: false, cutscene: false };
        let mut written = choreography.to_bytes();
        written.extend_from_slice(&(-1i32).to_le_bytes());
        // The bytes are the ones of Omega Ruby and Alpha Sapphire, whatever the open game.
        let read = MoveChoreography::parse_numbered(&written, false).unwrap();
        assert_eq!(read.steps.len(), 1);
        assert_eq!(read.steps[0].value(&kind.params[0]), Value::Int(123));
        assert_eq!(read.to_bytes(), written);
        assert_eq!(read.length(), 60);
    }

    #[test]
    fn a_choreography_of_x_and_y_keeps_its_bytes() {
        // Effect Spawn and Effect Follow Model have other numbers in X and Y, and the second one has fewer parameters.
        let mut bytes = MoveChoreography::empty().to_bytes()[..FILE_HEADER].to_vec();
        for (file_kind, size) in [(38u16, 12usize), (50, 20)] {
            bytes.extend_from_slice(&[0; 12]);
            bytes.extend_from_slice(&file_kind.to_le_bytes());
            bytes.extend((0..size as u8).map(|byte| byte + 1));
        }
        bytes.extend_from_slice(&(-1i32).to_le_bytes());
        let read = MoveChoreography::parse_numbered(&bytes, true).unwrap();
        assert_eq!(read.steps.iter().map(|step| (step.kind, step.data.len())).collect::<Vec<_>>(), [(43, 12), (56, 48)]);
        assert_eq!(read.to_bytes(), bytes);
    }

    #[test]
    fn a_step_goes_to_the_place_of_its_first_frame() {
        let starts = |c: &MoveChoreography| c.steps.iter().map(|s| (s.start, s.group)).collect::<Vec<_>>();
        let step = |start, group| Step { group, ..MoveChoreography::new_step(0, start, start).unwrap() };
        let mut choreography = MoveChoreography { header: [0; FILE_HEADER], steps: vec![step(0, 1), step(5, 2), step(5, 3), step(10, 4), step(5, 5)], tail: Vec::new(), x_y: false, cutscene: false };
        // A step added at the end goes after the steps of its frame.
        assert_eq!(choreography.put_in_order(4), 3);
        assert_eq!(starts(&choreography), [(0, 1), (5, 2), (5, 3), (5, 5), (10, 4)]);
        // A step that goes later lands before the steps of its new frame.
        choreography.steps[0].start = 10;
        assert_eq!(choreography.put_in_order(0), 3);
        assert_eq!(starts(&choreography), [(5, 2), (5, 3), (5, 5), (10, 1), (10, 4)]);
        // A step that goes earlier lands after them.
        choreography.steps[4].start = 5;
        assert_eq!(choreography.put_in_order(4), 3);
        assert_eq!(starts(&choreography), [(5, 2), (5, 3), (5, 5), (5, 4), (10, 1)]);
        assert_eq!(choreography.put_in_order(1), 1);
    }

    #[test]
    fn the_schema_sizes_add_up() {
        for kind in schema::KINDS {
            if !kind.params.is_empty() {
                assert_eq!(kind.params.iter().map(|p| p.size).sum::<usize>(), kind.size, "{}", kind.name);
            }
            assert_eq!(STEP_SIZES[kind.number as usize] as usize, kind.size, "{}", kind.name);
        }
    }

    /// With the dump: every choreography of the game is read and written again with the same bytes.
    #[test]
    fn the_choreographies_of_the_game_keep_their_bytes() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = gen6_core::Dump::open(&root).unwrap();
        let garc = gen6_core::Garc::open(&dump.archive(34)).unwrap();
        let mut checked = 0;
        for id in 0..garc.file_count() {
            let Some(bytes) = garc.first_file_decompressed(id) else { continue };
            let choreography = MoveChoreography::parse(&bytes).unwrap_or_else(|e| panic!("file {id}: {e}"));
            assert_eq!(choreography.to_bytes(), bytes, "file {id}");
            checked += 1;
        }
        assert!(checked > 700, "{checked}");
    }
}
