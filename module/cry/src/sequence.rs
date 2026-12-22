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

//! The sequence file of a cry: it says which note plays the sound of the wave archive, with which volume and which changes
//! while it plays. [`Sequence`] keeps every command as it is in the file, so a file that is read and written stays the same.
//! [`Sequence::render`] gives the sound that the sequence makes, and [`Settings`] are the few changes that the studio makes.

use crate::Sound;

const REST: u8 = 0x80;
const INSTRUMENT: u8 = 0x81;
const RAMP: u8 = 0xA3;
const TICKS_PER_BEAT: u8 = 0xB0;
const ENVELOPE_HOLD: u8 = 0xB1;
const TRACK_VOLUME: u8 = 0xC1;
const MASTER_VOLUME: u8 = 0xC2;
const BEND: u8 = 0xC4;
const BEND_SPAN: u8 = 0xC5;
const NOTES_BLOCK: u8 = 0xC7;
const VIBRATO_DEPTH: u8 = 0xCA;
const VIBRATO_SPEED: u8 = 0xCB;
const VIBRATO_TARGET: u8 = 0xCC;
const VIBRATO_RANGE: u8 = 0xCD;
const VIBRATO_DELAY: u8 = 0xE0;
const TEMPO: u8 = 0xE1;
const END: u8 = 0xFF;

/// The values of a track before a command changes them.
const DEFAULT_TEMPO: u32 = 120;
const DEFAULT_TICKS_PER_BEAT: u32 = 48;
const DEFAULT_VOLUME: u8 = 127;
const DEFAULT_VIBRATO_SPEED: u8 = 64;
/// The note that plays the sound of the wave archive at its own speed.
const BASE_NOTE: i32 = 60;
/// The longest sound that the studio makes from a sequence, in seconds.
const LONGEST: f64 = 12.0;
/// The range of the pitch bend that the studio sets for a glide, in semitones.
const GLIDE_RANGE: i32 = 24;

/// One command: its bytes, the first one says which command.
pub type Command = Vec<u8>;

/// A sequence file.
#[derive(Clone, Debug, PartialEq)]
pub struct Sequence {
    /// The file up to the commands.
    head: Vec<u8>,
    pub commands: Vec<Command>,
    /// The bytes after the last command, up to the end of the data block.
    tail: Vec<u8>,
    /// The blocks after the data block.
    rest: Vec<u8>,
}

/// The number of bytes of a number of variable length.
fn number_length(bytes: &[u8]) -> Option<usize> {
    bytes.iter().position(|b| b & 0x80 == 0).map(|last| last + 1)
}

fn number(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0, |value, b| value << 7 | u32::from(b & 0x7F))
}

fn command_length(bytes: &[u8]) -> Option<usize> {
    let code = *bytes.first()?;
    Some(match code {
        0x00..=0x7F => 2 + number_length(bytes.get(2..)?)?,
        REST | INSTRUMENT => 1 + number_length(bytes.get(1..)?)?,
        RAMP => 5,
        TICKS_PER_BEAT | ENVELOPE_HOLD | TRACK_VOLUME | MASTER_VOLUME | BEND | BEND_SPAN | NOTES_BLOCK => 2,
        VIBRATO_DEPTH..=VIBRATO_RANGE | 0xD0..=0xD3 => 2,
        VIBRATO_DELAY | TEMPO => 3,
        END => 1,
        _ => return None,
    })
}

fn word(bytes: &[u8], at: usize) -> Result<usize, String> {
    let word = bytes.get(at..at + 4).ok_or("The sequence file is cut.")?;
    Ok(u32::from_le_bytes([word[0], word[1], word[2], word[3]]) as usize)
}

fn set_word(bytes: &mut [u8], at: usize, value: usize) {
    if let Some(place) = bytes.get_mut(at..at + 4) {
        place.copy_from_slice(&(value as u32).to_le_bytes());
    }
}

/// The places in the header of the file.
const FILE_SIZE_AT: usize = 0x0C;
const DATA_OFFSET_AT: usize = 0x18;
const DATA_SIZE_AT: usize = 0x1C;
const LABEL_OFFSET_AT: usize = 0x24;

impl Sequence {
    pub fn read(bytes: &[u8]) -> Result<Sequence, String> {
        if !bytes.starts_with(b"CSEQ") {
            return Err("This is not a sequence file.".into());
        }
        let block = word(bytes, DATA_OFFSET_AT)?;
        let size = word(bytes, block + 4)?;
        let (start, end) = (block + 8, block + size);
        if end > bytes.len() || start > end {
            return Err("The sequence file is cut.".into());
        }
        let mut commands = Vec::new();
        let mut at = start;
        loop {
            let left = bytes.get(at..end).filter(|left| !left.is_empty()).ok_or("The sequence does not end.")?;
            let length = command_length(left).filter(|&length| length <= left.len()).ok_or_else(|| format!("The sequence has an unknown command ({:02X}).", left[0]))?;
            commands.push(left[..length].to_vec());
            at += length;
            if left[0] == END {
                break;
            }
        }
        Ok(Sequence { head: bytes[..start].to_vec(), commands, tail: bytes[at..end].to_vec(), rest: bytes[end..].to_vec() })
    }

    /// The number of bytes of some commands.
    fn length_of(commands: &[Command]) -> usize {
        commands.iter().map(Vec::len).sum()
    }

    pub fn write(&self) -> Vec<u8> {
        let mut out = self.head.clone();
        out.extend(self.commands.iter().flatten());
        out.extend(&self.tail);
        out.extend(&self.rest);
        out
    }

    /// The sequence with `added` before the command `at`. The data block grows to a multiple of 32 bytes, and the names
    /// that point after the new commands move with them.
    fn inserted(&self, at: usize, added: &[Command]) -> Sequence {
        let mut made = self.clone();
        let place = Self::length_of(&made.commands[..at]);
        let grown = Self::length_of(added);
        made.commands.splice(at..at, added.iter().cloned());
        let block = word(&made.head, DATA_OFFSET_AT).unwrap_or(0);
        let old_size = made.head.len() - block + Self::length_of(&self.commands) + made.tail.len();
        let used = made.head.len() - block + Self::length_of(&made.commands);
        let size = used.next_multiple_of(32).max(old_size);
        made.tail = vec![0; size - used];
        set_word(&mut made.head, block + 4, size);
        set_word(&mut made.head, DATA_SIZE_AT, size);
        set_word(&mut made.head, LABEL_OFFSET_AT, block + size);
        set_word(&mut made.head, FILE_SIZE_AT, block + size + made.rest.len());
        // The block of the names: its count, then for each name a kind and a place, then each name with the place of its
        // commands.
        if made.rest.starts_with(b"LABL") {
            let count = word(&made.rest, 8).unwrap_or(0);
            for label in 0..count {
                let Ok(entry) = word(&made.rest, 16 + 8 * label) else { break };
                let at = 8 + entry + 4;
                let Ok(offset) = word(&made.rest, at) else { break };
                if offset > place {
                    set_word(&mut made.rest, at, offset + grown);
                }
            }
        }
        made
    }

    /// The first command with this code, among the ones before the first note or wait.
    fn first(&self, code: u8) -> Option<usize> {
        self.commands[..self.start()].iter().position(|c| c[0] == code)
    }

    /// The command before which the settings of the start go: the first note or wait.
    fn start(&self) -> usize {
        self.commands.iter().position(|c| c[0] < 0x80 || c[0] == REST || c[0] == END).unwrap_or(0)
    }

    fn value(&self, code: u8, fallback: u8) -> u8 {
        self.first(code).map_or(fallback, |at| self.commands[at][1])
    }

    fn tempo(&self) -> u32 {
        self.first(TEMPO).map_or(DEFAULT_TEMPO, |at| u32::from(u16::from_be_bytes([self.commands[at][1], self.commands[at][2]])))
    }

    fn ticks_per_second(&self) -> f64 {
        f64::from(self.tempo().max(1)) * f64::from(self.value(TICKS_PER_BEAT, DEFAULT_TICKS_PER_BEAT as u8).max(1)) / 60.0
    }

    fn first_note(&self) -> Option<i32> {
        self.commands.iter().find(|c| c[0] < 0x80).map(|c| i32::from(c[0]))
    }

    /// The sound that the sequence makes from the sound of its wave archive. It is close to what the game plays, not the
    /// same: the envelope of the instrument is not known.
    pub fn render(&self, sound: &Sound) -> Sound {
        let rate = f64::from(sound.rate.max(1));
        // The changes of each value over the time: (start in seconds, seconds of the ramp, the value at the end).
        let mut values: Vec<(u8, f64, f64, f64)> = Vec::new();
        let mut notes: Vec<(f64, Option<f64>, i32, f64)> = Vec::new();
        let (mut tempo, mut ticks_per_beat) = (DEFAULT_TEMPO, DEFAULT_TICKS_PER_BEAT);
        let (mut now, mut notes_block) = (0.0f64, true);
        for command in &self.commands {
            let seconds = |ticks: u32| f64::from(ticks) * 60.0 / f64::from(tempo.max(1) * ticks_per_beat.max(1));
            match command[0] {
                note @ 0x00..=0x7F => {
                    let ticks = number(&command[2..]);
                    let length = (ticks > 0).then(|| seconds(ticks));
                    notes.push((now, length, i32::from(note), f64::from(command[1]) / 127.0));
                    if notes_block {
                        now += length.unwrap_or(0.0);
                    }
                }
                REST => now += seconds(number(&command[1..])),
                RAMP => values.push((command[1], now, seconds(u32::from(u16::from_be_bytes([command[3], command[4]]))), f64::from(signed(command[1], command[2])))),
                TICKS_PER_BEAT => ticks_per_beat = u32::from(command[1]),
                TEMPO => tempo = u32::from(u16::from_be_bytes([command[1], command[2]])),
                NOTES_BLOCK => notes_block = command[1] != 0,
                VIBRATO_DELAY => values.push((VIBRATO_DELAY, now, 0.0, seconds(u32::from(u16::from_be_bytes([command[1], command[2]]))))),
                END => break,
                code if command.len() == 2 => values.push((code, now, 0.0, f64::from(signed(code, command[1])))),
                _ => {}
            }
        }
        let at = |code: u8, time: f64, fallback: f64| -> f64 {
            let mut value = fallback;
            for &(_, start, ramp, to) in values.iter().filter(|v| v.0 == code && v.1 <= time) {
                value = if ramp > 0.0 && time < start + ramp { value + (to - value) * (time - start) / ramp } else { to };
            }
            value
        };
        let natural = sound.samples.len() as f64 / rate;
        let mut out: Vec<f32> = Vec::new();
        for (start, length, key, velocity) in notes {
            let mut position = 0.0f64;
            let mut index = (start * rate) as usize;
            let mut phase = 0.0f64;
            while position + 1.0 < sound.samples.len() as f64 && (index as f64) < LONGEST * rate {
                let time = index as f64 / rate;
                let inside = time - start;
                // A short tail after the end of a note that has a length, so that it does not click.
                let release = length.map_or(1.0, |length| (1.0 - (inside - length).max(0.0) / 0.02).max(0.0));
                if release <= 0.0 || inside > LONGEST.min(natural * 8.0) {
                    break;
                }
                let depth = at(VIBRATO_DEPTH, time, 0.0).max(0.0) / 128.0;
                let delayed = inside >= at(VIBRATO_DELAY, time, 0.0);
                let wave = if delayed { (phase * std::f64::consts::TAU).sin() * depth * at(VIBRATO_RANGE, time, 1.0) } else { 0.0 };
                // The speed of the vibrato: 64 is about 6 turns each second.
                phase += at(VIBRATO_SPEED, time, f64::from(DEFAULT_VIBRATO_SPEED)) * 0.1 / rate;
                let target = at(VIBRATO_TARGET, time, 0.0) as i32;
                let bend = at(BEND, time, 0.0) / 128.0 * at(BEND_SPAN, time, 2.0);
                let semitones = f64::from(key - BASE_NOTE) + bend + if target == 0 { wave } else { 0.0 };
                let squared = |value: f64| (value / 127.0).clamp(0.0, 1.0).powi(2);
                let mut gain = velocity * velocity * squared(at(TRACK_VOLUME, time, f64::from(DEFAULT_VOLUME))) * squared(at(MASTER_VOLUME, time, f64::from(DEFAULT_VOLUME))) * release;
                if target == 1 {
                    gain *= (1.0 + wave / 2.0).max(0.0);
                }
                let whole = position as usize;
                let part = position - whole as f64;
                let value = f64::from(sound.samples[whole]) * (1.0 - part) + f64::from(sound.samples[whole + 1]) * part;
                if index >= out.len() {
                    out.resize(index + 1, 0.0);
                }
                out[index] += (value * gain) as f32;
                position += 2f64.powf(semitones / 12.0);
                index += 1;
            }
        }
        Sound { rate: sound.rate, samples: out.into_iter().map(|s| s.round().clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16).collect() }
    }
}

/// The value of a command of one byte as a number: the pitch bend goes both ways.
fn signed(code: u8, value: u8) -> i32 {
    if code == BEND {
        i32::from(value as i8)
    } else {
        i32::from(value)
    }
}

/// The changes that the studio makes to the sequence of a cry. The default changes nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The volume, in percent of the volume of the game.
    pub volume: u32,
    /// The pitch in semitones.
    pub pitch: i32,
    /// The tempo, in percent of the tempo of the game: it changes the waits and the ramps of the sequence.
    pub speed: u32,
    /// The pitch at the start and at the end of a slide, in semitones.
    pub glide_start: i32,
    pub glide_end: i32,
    /// The depth and the speed of the vibrato, from 0 to 127. No vibrato at a depth of 0.
    pub vibrato: u32,
    pub vibrato_speed: u32,
    /// The milliseconds in which the volume goes down to silence, from the start. 0: it does not.
    pub fade: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { volume: 100, pitch: 0, speed: 100, glide_start: 0, glide_end: 0, vibrato: 0, vibrato_speed: u32::from(DEFAULT_VIBRATO_SPEED), fade: 0 }
    }
}

fn percent_of(value: u32, percent: u32) -> u32 {
    (value * percent + 50) / 100
}

fn ratio(value: u32, of: u32) -> u32 {
    (value * 100 + of / 2) / of.max(1)
}

/// A semitone of a glide as the value of a pitch bend.
fn bend_of(semitones: i32) -> u8 {
    let value = f64::from(semitones) * 128.0 / f64::from(GLIDE_RANGE);
    value.round().clamp(-128.0, 127.0) as i8 as u8
}

fn semitones_of(bend: i32) -> i32 {
    (f64::from(bend) * f64::from(GLIDE_RANGE) / 128.0).round() as i32
}

impl Settings {
    /// The sequence of the game with these changes. `length` is the length of the sound in seconds: the slide lasts that
    /// long.
    pub fn apply(&self, original: &Sequence, length: f32) -> Sequence {
        let mut made = original.clone();
        for command in &mut made.commands {
            if command[0] < 0x80 {
                command[0] = (i32::from(command[0]) + self.pitch).clamp(0, 127) as u8;
            }
        }
        let mut added: Vec<Command> = Vec::new();
        if self.volume != 100 {
            let value = percent_of(u32::from(original.value(MASTER_VOLUME, DEFAULT_VOLUME)), self.volume).min(127) as u8;
            match made.first(MASTER_VOLUME) {
                Some(at) => made.commands[at][1] = value,
                None => added.push(vec![MASTER_VOLUME, value]),
            }
        }
        if self.speed != 100 {
            let value = percent_of(original.tempo(), self.speed).clamp(1, 1023) as u16;
            let [high, low] = value.to_be_bytes();
            match made.first(TEMPO) {
                Some(at) => made.commands[at] = vec![TEMPO, high, low],
                None => added.push(vec![TEMPO, high, low]),
            }
        }
        let tempo = percent_of(original.tempo(), self.speed).max(1);
        let tps = f64::from(tempo) * f64::from(original.value(TICKS_PER_BEAT, DEFAULT_TICKS_PER_BEAT as u8).max(1)) / 60.0;
        let ticks = |seconds: f64| ((seconds * tps).round().clamp(1.0, 65535.0) as u16).to_be_bytes();
        if self.glide_start != 0 || self.glide_end != 0 {
            let [high, low] = ticks(f64::from(length));
            added.push(vec![BEND_SPAN, GLIDE_RANGE as u8]);
            added.push(vec![BEND, bend_of(self.glide_start)]);
            added.push(vec![RAMP, BEND, bend_of(self.glide_end), high, low]);
        }
        if self.vibrato != 0 {
            added.push(vec![VIBRATO_DEPTH, self.vibrato.min(127) as u8]);
            added.push(vec![VIBRATO_SPEED, self.vibrato_speed.min(127) as u8]);
            added.push(vec![VIBRATO_TARGET, 0]);
            added.push(vec![VIBRATO_RANGE, 1]);
        }
        if self.fade != 0 {
            let [high, low] = ticks(f64::from(self.fade) / 1000.0);
            added.push(vec![RAMP, TRACK_VOLUME, 0, high, low]);
        }
        if added.is_empty() {
            return made;
        }
        let at = made.start();
        made.inserted(at, &added)
    }

    /// The settings that made `edited` from the sequence of the game.
    pub fn read(original: &Sequence, edited: &Sequence) -> Settings {
        let mut settings = Settings::default();
        if original == edited {
            return settings;
        }
        if let (Some(before), Some(after)) = (original.first_note(), edited.first_note()) {
            settings.pitch = after - before;
        }
        let volume = |s: &Sequence| u32::from(s.value(MASTER_VOLUME, DEFAULT_VOLUME));
        if volume(edited) != volume(original) {
            settings.volume = ratio(volume(edited), volume(original));
        }
        if edited.tempo() != original.tempo() {
            settings.speed = ratio(edited.tempo(), original.tempo());
        }
        // The commands of the start that the game does not have.
        let mut known: Vec<&Command> = original.commands[..original.start()].iter().collect();
        for command in &edited.commands[..edited.start()] {
            if let Some(at) = known.iter().position(|c| *c == command) {
                known.remove(at);
                continue;
            }
            match command.as_slice() {
                [BEND, value] => settings.glide_start = semitones_of(i32::from(*value as i8)),
                [RAMP, BEND, value, ..] => settings.glide_end = semitones_of(i32::from(*value as i8)),
                [VIBRATO_DEPTH, value] => settings.vibrato = u32::from(*value),
                [VIBRATO_SPEED, value] => settings.vibrato_speed = u32::from(*value),
                [RAMP, TRACK_VOLUME, _, high, low] => {
                    settings.fade = (f64::from(u16::from_be_bytes([*high, *low])) / edited.ticks_per_second() * 1000.0).round() as u32;
                }
                _ => {}
            }
        }
        settings
    }
}
