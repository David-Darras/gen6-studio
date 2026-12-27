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

//! Plays a sound effect of the sound archive as the game does: a sound effect is a small program of notes (`CSEQ`) and a bank of
//! instruments (`CBNK`) that says which wave each note plays, how loud and how the note starts and dies.
//!
//! The program has up to 16 tracks. A command is a byte, then its values. A byte below 0x80 is a note: its force and its length in
//! ticks (0: the wave plays to its end). A byte from 0xA0 to 0xA5 comes before a command and changes its last value: a value by chance, a
//! variable, only if the last comparison was true, a change over some ticks.

use crate::bcsar::{Archive, Kind, Place, Sound as ArchiveSound};
use crate::bcstm::Music;
use gen6_core::bytes::{u16_at, u32_at};
use gen6_cry::archive::read_wave;

/// The rate of the sound of the console.
pub use crate::xy::RATE;
/// The number of commands that a track can do in one tick: a program that never waits stops there.
const MOST_COMMANDS: usize = 4096;

/// The changes that the game asks when it starts a sound effect.
pub struct Change<'a> {
    /// The speed of the notes at a time in seconds: 1 is the speed of the wave.
    pub pitch: &'a dyn Fn(f64) -> f64,
    /// The speed of the program: 1 is the speed of the file.
    pub tempo: f64,
    /// The longest sound to make, in seconds.
    pub longest: f64,
}

/// A wave of a bank, with its loop.
struct Wave {
    rate: f64,
    samples: Vec<i16>,
    loop_start: Option<usize>,
}

/// What a bank gives for a note.
#[derive(Clone, Debug)]
struct Region {
    wave: usize,
    key: i32,
    volume: f64,
    pan: i32,
    pitch: f64,
    keeps_on: bool,
    /// Attack, decay, sustain, hold, release.
    envelope: [u8; 5],
}

fn number(bytes: &[u8], at: usize) -> Result<usize, String> {
    u32_at(bytes, at).map(|value| value as usize)
}

/// The part of a list of keys or of forces where `value` is: the kind of the item and its place. The kinds: 0x6000 one item for all,
/// 0x6001 the last value of each part, 0x6002 one item for each value.
fn part(bank: &[u8], at: usize, value: usize) -> Result<Option<usize>, String> {
    let kind = u16_at(bank, at)?;
    let list = at + number(bank, at + 4)?;
    let item = |place: usize| -> Result<Option<usize>, String> {
        let offset = u32_at(bank, place + 4)?;
        Ok((offset != u32::MAX).then_some(list + offset as usize))
    };
    let byte = |place: usize| bank.get(place).map(|b| usize::from(*b)).ok_or_else(|| "The bank is cut.".to_string());
    match kind {
        0x6000 => item(list),
        0x6001 => {
            let count = number(bank, list)?;
            for k in 0..count {
                if value <= byte(list + 4 + k)? {
                    return item(list + 4 + count.next_multiple_of(4) + 8 * k);
                }
            }
            Ok(None)
        }
        0x6002 => {
            let (first, last) = (byte(list)?, byte(list + 1)?);
            if value < first || value > last {
                return Ok(None);
            }
            item(list + 4 + 8 * (value - first))
        }
        other => Err(format!("The bank has a part of the kind {other:#x}.")),
    }
}

/// The instrument of a bank for a note.
fn region(bank: &[u8], program: usize, key: usize, force: usize) -> Result<Option<Region>, String> {
    let body = information(bank)?;
    let instruments = body + number(bank, body + 12)?;
    if program >= number(bank, instruments)? {
        return Ok(None);
    }
    let offset = u32_at(bank, instruments + 8 + 8 * program)?;
    if offset == u32::MAX {
        return Ok(None);
    }
    let instrument = instruments + offset as usize;
    let Some(keys) = part(bank, instrument, key)? else { return Ok(None) };
    let Some(at) = part(bank, keys, force)? else { return Ok(None) };
    let flags = u32_at(bank, at + 4)?;
    let mut next = at + 8;
    let mut option = |bit: u32| -> Result<Option<u32>, String> {
        if flags >> bit & 1 == 0 {
            return Ok(None);
        }
        next += 4;
        u32_at(bank, next - 4).map(Some)
    };
    let key = option(0)?.map_or(60, |v| (v & 0xFF) as i32);
    let volume = option(1)?.map_or(127, |v| v & 0xFF);
    let pan = option(2)?.map_or(64, |v| (v & 0xFF) as i32);
    let pitch = option(3)?.map_or(1.0, f32::from_bits);
    let keeps_on = option(4)?.is_some_and(|v| v & 0xFF != 0);
    for bit in 5..9 {
        option(bit)?;
    }
    let mut envelope = [127, 127, 127, 0, 127];
    if let Some(offset) = option(9)? {
        let holder = at + offset as usize;
        let from = holder + number(bank, holder + 4)?;
        envelope.copy_from_slice(bank.get(from..from + 5).ok_or("The bank is cut.")?);
    }
    Ok(Some(Region { wave: number(bank, at)?, key, volume: f64::from(volume) / 127.0, pan, pitch: f64::from(pitch), keeps_on, envelope }))
}

/// The block of information of a bank.
fn information(bank: &[u8]) -> Result<usize, String> {
    if !bank.starts_with(b"CBNK") {
        return Err("A bank of the sound archive is not where it should be.".into());
    }
    for k in 0..usize::from(u16_at(bank, 0x10)?) {
        if u16_at(bank, 0x14 + 12 * k)? == 0x5800 {
            return Ok(number(bank, 0x18 + 12 * k)? + 8);
        }
    }
    Err("A bank has no information block.".into())
}

/// How the loudness of a note changes, in tenths of decibels. It moves each millisecond.
struct Envelope {
    value: f64,
    attack: f64,
    decay: f64,
    sustain: f64,
    hold: f64,
    release: f64,
    stage: Stage,
}

#[derive(PartialEq)]
enum Stage {
    Attack,
    Hold,
    Decay,
    Sustain,
    Release,
}

/// Tenths of decibels each millisecond, for a value from 0 to 127.
fn fall(value: u8) -> f64 {
    let value = f64::from(value);
    match value as u8 {
        127 => 65535.0,
        126 => 120.0 / 5.0,
        0..=49 => (value * 2.0 + 1.0) / 128.0 / 5.0,
        _ => 60.0 / (126.0 - value) / 5.0,
    }
}

impl Envelope {
    fn new([attack, decay, sustain, hold, release]: [u8; 5]) -> Envelope {
        const FAST: &[f64] = &[0.0, 1.0, 5.0, 14.0, 26.0, 38.0, 51.0, 63.0, 73.0, 84.0, 92.0, 100.0, 109.0, 116.0, 123.0, 127.0, 132.0, 137.0, 143.0];
        let part = FAST.get(usize::from(127 - attack.min(127))).copied().unwrap_or(255.0 - f64::from(attack));
        Envelope {
            value: -904.0,
            attack: (part / 256.0).powf(0.2),
            decay: fall(decay.min(127)),
            sustain: if sustain == 0 { -723.0 } else { (400.0 * (f64::from(sustain) / 127.0).log10()).max(-723.0) },
            hold: (f64::from(hold) + 1.0).powi(2) / 4.0,
            release: fall(release.min(127)),
            stage: Stage::Attack,
        }
    }

    /// One millisecond.
    fn tick(&mut self) {
        match self.stage {
            Stage::Attack => {
                self.value *= self.attack;
                if self.value > -1.0 / 32.0 {
                    self.value = 0.0;
                    self.stage = Stage::Hold;
                }
            }
            Stage::Hold => {
                self.hold -= 1.0;
                if self.hold <= 0.0 {
                    self.stage = Stage::Decay;
                }
            }
            Stage::Decay => {
                self.value -= self.decay;
                if self.value <= self.sustain {
                    self.value = self.sustain;
                    self.stage = Stage::Sustain;
                }
            }
            Stage::Sustain => {}
            Stage::Release => self.value -= self.release,
        }
    }

    fn gain(&self) -> f64 {
        if self.stage == Stage::Attack && self.attack == 0.0 {
            return 1.0;
        }
        10f64.powf(self.value / 200.0)
    }

    fn over(&self) -> bool {
        self.stage == Stage::Release && self.value <= -904.0
    }
}

/// A value that can go to another one over some ticks.
#[derive(Clone, Copy)]
struct Moving {
    from: f64,
    to: f64,
    ticks: f64,
    passed: f64,
}

impl Moving {
    fn at(value: f64) -> Moving {
        Moving { from: value, to: value, ticks: 0.0, passed: 0.0 }
    }

    fn go(&mut self, to: f64, ticks: f64) {
        *self = Moving { from: self.now(), to, ticks: ticks.max(0.0), passed: 0.0 };
    }

    fn now(&self) -> f64 {
        if self.passed >= self.ticks { self.to } else { self.from + (self.to - self.from) * self.passed / self.ticks }
    }
}

struct Track {
    at: usize,
    wait: u32,
    /// True when the track waits for the end of its last note.
    waits_note: bool,
    note_waits: bool,
    running: bool,
    /// The calls and the loops: where they go back, and how many times are left (`None` for a call, 0 for a loop without end).
    back: Vec<(usize, Option<u32>)>,
    variables: [i32; 16],
    compared: bool,
    program: usize,
    volume: Moving,
    volume2: Moving,
    pan: Moving,
    bend: Moving,
    bend_range: f64,
    transpose: i32,
    first_pan: i32,
    force: f64,
    muted: bool,
    envelope: [Option<u8>; 5],
    /// The vibrato: how much, how many turns each second, what it changes (0 the height, 1 the loudness, 2 the side), its range and its delay.
    vibrato: [f64; 5],
    sweep: f64,
}

impl Track {
    fn new(at: usize) -> Track {
        Track {
            at,
            wait: 0,
            waits_note: false,
            note_waits: true,
            running: true,
            back: Vec::new(),
            variables: [-1; 16],
            compared: true,
            program: 0,
            volume: Moving::at(127.0),
            volume2: Moving::at(127.0),
            pan: Moving::at(0.0),
            bend: Moving::at(0.0),
            bend_range: 2.0,
            transpose: 0,
            first_pan: 0,
            force: 1.0,
            muted: false,
            envelope: [None; 5],
            vibrato: [0.0, 6.25, 0.0, 1.0, 0.0],
            sweep: 0.0,
        }
    }
}

struct Voice {
    track: usize,
    wave: usize,
    position: f64,
    /// The speed of the wave from the key and the instrument.
    speed: f64,
    gain: f64,
    pan: f64,
    envelope: Envelope,
    /// The ticks before the end of the note, or `None` for a note without end.
    left: Option<u32>,
    length: f64,
    keeps_on: bool,
    age: f64,
    turn: f64,
    done: bool,
}

/// Numbers by chance that are the same each time.
struct Chance(u32);

impl Chance {
    fn between(&mut self, low: i32, high: i32) -> i32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        let (low, high) = (low.min(high), low.max(high));
        low + (self.0 % (high - low + 1) as u32) as i32
    }
}

struct Machine<'a> {
    code: &'a [u8],
    tracks: Vec<Option<Track>>,
    shared: [i32; 32],
    tempo: f64,
    beat: f64,
    master: Moving,
    chance: Chance,
    notes: Vec<Note>,
}

/// A note that a track starts: the track, the key, the force and the length in ticks.
struct Note {
    track: usize,
    key: i32,
    force: i32,
    length: u32,
}

/// How the last value of a command is given.
#[derive(Clone, Copy, PartialEq)]
enum Last {
    Plain,
    Chance,
    Variable,
}

impl Machine<'_> {
    fn byte(&self, track: &mut Track) -> Result<u8, String> {
        track.at += 1;
        self.code.get(track.at - 1).copied().ok_or_else(|| "The sound program is cut.".to_string())
    }

    fn short(&self, track: &mut Track) -> Result<i32, String> {
        Ok(i32::from(i16::from_be_bytes([self.byte(track)?, self.byte(track)?])))
    }

    fn place(&self, track: &mut Track) -> Result<usize, String> {
        Ok((usize::from(self.byte(track)?) << 16) | (usize::from(self.byte(track)?) << 8) | usize::from(self.byte(track)?))
    }

    fn long(&self, track: &mut Track) -> Result<i32, String> {
        let mut value = 0i32;
        loop {
            let byte = self.byte(track)?;
            value = value << 7 | i32::from(byte & 0x7F);
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
    }

    fn variable(&self, track: &Track, number: usize) -> i32 {
        // 0 to 15 for this sound, 16 to 31 for all the sounds, 32 to 47 for the track.
        if number < 32 { self.shared[number] } else { track.variables[(number - 32).min(15)] }
    }

    fn set_variable(&mut self, track: &mut Track, number: usize, value: i32) {
        let value = i32::from(value as i16);
        if number < 32 {
            self.shared[number] = value;
        } else {
            track.variables[(number - 32).min(15)] = value;
        }
    }

    /// The last value of a command: plain (read by `plain`), by chance between two numbers, or in a variable.
    fn last(&mut self, track: &mut Track, how: Last, plain: fn(&Self, &mut Track) -> Result<i32, String>) -> Result<i32, String> {
        match how {
            Last::Plain => plain(self, track),
            Last::Chance => {
                let (low, high) = (self.short(track)?, self.short(track)?);
                Ok(self.chance.between(low, high))
            }
            Last::Variable => {
                let number = usize::from(self.byte(track)?);
                Ok(self.variable(track, number))
            }
        }
    }

    /// Does the commands of a track up to its next wait.
    fn run(&mut self, index: usize, track: &mut Track) -> Result<(), String> {
        for _ in 0..MOST_COMMANDS {
            if track.wait > 0 || track.waits_note || !track.running {
                return Ok(());
            }
            self.command(index, track)?;
        }
        track.running = false;
        Ok(())
    }

    fn command(&mut self, index: usize, track: &mut Track) -> Result<(), String> {
        let mut code = self.byte(track)?;
        let (mut how, mut acts, mut over) = (Last::Plain, true, None);
        if code == 0xA2 {
            acts = track.compared;
            code = self.byte(track)?;
        }
        // The change over some ticks: 0xA3 a number of ticks, 0xA4 by chance, 0xA5 in a variable.
        if matches!(code, 0xA3..=0xA5) {
            over = Some([Last::Plain, Last::Chance, Last::Variable][usize::from(code - 0xA3)]);
            code = self.byte(track)?;
        }
        if matches!(code, 0xA0 | 0xA1) {
            how = if code == 0xA0 { Last::Chance } else { Last::Variable };
            code = self.byte(track)?;
        }
        let small = |machine: &Self, track: &mut Track| machine.byte(track).map(i32::from);
        match code {
            0x00..=0x7F => {
                let force = i32::from(self.byte(track)?);
                let length = self.last(track, how, Self::long)?.max(0) as u32;
                if acts {
                    let key = (i32::from(code) + track.transpose).clamp(0, 127);
                    if !track.muted {
                        self.notes.push(Note { track: index, key, force, length });
                    }
                    if track.note_waits {
                        track.wait = length;
                        track.waits_note = length == 0;
                    }
                }
            }
            0x80 => {
                let ticks = self.last(track, how, Self::long)?;
                if acts {
                    track.wait = ticks.max(0) as u32;
                }
            }
            0x81 => {
                let program = self.last(track, how, Self::long)?;
                if acts {
                    track.program = program.max(0) as usize;
                }
            }
            0x88 => {
                let number = usize::from(self.byte(track)?);
                let place = self.place(track)?;
                if acts && number < 16 && number != index {
                    self.tracks[number] = Some(Track::new(place));
                }
            }
            0x89 => {
                let place = self.place(track)?;
                if acts {
                    track.at = place;
                }
            }
            0x8A => {
                let place = self.place(track)?;
                if acts && track.back.len() < 10 {
                    track.back.push((track.at, None));
                    track.at = place;
                }
            }
            0xB0..=0xDF => {
                let value = self.last(track, how, small)?;
                let ticks = match over {
                    Some(how) => f64::from(self.last(track, how, Self::short)?),
                    None => 0.0,
                };
                if acts {
                    self.set(track, code, value, ticks);
                }
            }
            0xE0..=0xE4 => {
                let value = self.last(track, how, Self::short)?;
                if acts {
                    match code {
                        0xE0 => track.vibrato[4] = f64::from(value) * 0.005,
                        0xE1 => self.tempo = f64::from(value.max(1)),
                        0xE3 => track.sweep = f64::from(value) / 64.0,
                        _ => {}
                    }
                }
            }
            0xF0 => self.calculation(track, how, acts)?,
            0xFB if acts => track.envelope = [None; 5],
            0xFC if acts => match track.back.last_mut() {
                Some((place, Some(left))) => {
                    let (place, left_now) = (*place, *left);
                    if left_now == 1 {
                        track.back.pop();
                    } else {
                        *left = left_now.saturating_sub(1);
                        track.at = place;
                    }
                }
                _ => track.running = false,
            },
            0xFD if acts => {
                while let Some((place, times)) = track.back.pop() {
                    if times.is_none() {
                        track.at = place;
                        break;
                    }
                }
            }
            0xFB..=0xFD => {}
            0xFE => {
                self.short(track)?;
            }
            0xFF => {
                if acts {
                    track.running = false;
                }
            }
            other => return Err(format!("The sound program has an unknown command ({other:#04X}).")),
        }
        Ok(())
    }

    /// The commands with a value of one byte.
    fn set(&mut self, track: &mut Track, code: u8, value: i32, ticks: f64) {
        let signed = f64::from(value as i8);
        let plain = f64::from(value);
        match code {
            0xB0 => self.beat = plain.max(1.0),
            0xB1 => track.envelope[3] = Some(value as u8),
            0xB3 => track.force = plain / 127.0,
            0xC0 => track.pan.go(plain - 64.0, ticks),
            0xC1 => track.volume.go(plain, ticks),
            0xC2 => self.master.go(plain, ticks),
            0xC3 => track.transpose = value as i8 as i32,
            0xC4 => track.bend.go(signed, ticks),
            0xC5 => track.bend_range = plain,
            0xC7 => track.note_waits = value != 0,
            0xCA => track.vibrato[0] = plain / 128.0,
            0xCB => track.vibrato[1] = plain * 0.390625,
            0xCC => track.vibrato[2] = plain,
            0xCD => track.vibrato[3] = plain,
            0xD0 => track.envelope[0] = Some(value as u8),
            0xD1 => track.envelope[1] = Some(value as u8),
            0xD2 => track.envelope[2] = Some(value as u8),
            0xD3 => track.envelope[4] = Some(value as u8),
            0xD4 => track.back.push((track.at, Some(value.max(0) as u32))),
            0xD5 => track.volume2.go(plain, ticks),
            0xDC => track.first_pan = value - 64,
            0xDD => track.muted = value != 0,
            // The order of the notes when there are too many, the filters and the effects of the room: they are not made here.
            _ => {}
        }
    }

    /// The commands that calculate with the variables and compare them.
    fn calculation(&mut self, track: &mut Track, how: Last, acts: bool) -> Result<(), String> {
        let code = self.byte(track)?;
        if code >= 0xA0 {
            // The second vibrato and the effects of the room are not made here.
            if code >= 0xE0 { self.last(track, how, Self::short)? } else { self.last(track, how, |machine, track| machine.byte(track).map(i32::from))? };
            return Ok(());
        }
        let number = usize::from(self.byte(track)?);
        let value = self.last(track, how, Self::short)?;
        if !acts {
            return Ok(());
        }
        let now = self.variable(track, number);
        let result = match code {
            0x80 => value,
            0x81 => now + value,
            0x82 => now - value,
            0x83 => now.wrapping_mul(value),
            0x84 => now.checked_div(value).unwrap_or(now),
            0x85 => if value >= 0 { now.wrapping_shl(value as u32) } else { now >> (-value).min(31) },
            0x86 => if value >= 0 { self.chance.between(0, value) } else { self.chance.between(value, 0) },
            0x87 => now & value,
            0x88 => now | value,
            0x89 => now ^ value,
            0x8A => !value,
            0x8B => now.checked_rem(value).unwrap_or(now),
            0x90..=0x95 => {
                track.compared = match code {
                    0x90 => now == value,
                    0x91 => now >= value,
                    0x92 => now > value,
                    0x93 => now <= value,
                    0x94 => now < value,
                    _ => now != value,
                };
                return Ok(());
            }
            other => return Err(format!("The sound program has an unknown command (0xF0 {other:#04X}).")),
        };
        self.set_variable(track, number, result);
        Ok(())
    }
}

/// The bytes of a file that is inside the archive.
fn file<'a>(bytes: &'a [u8], archive: &Archive, place: &Place) -> Result<&'a [u8], String> {
    let Place::Internal { offset, size } = place else { return Err("The sound has no data in the archive.".into()) };
    let start = archive.file_block as usize + 8 + *offset as usize;
    bytes.get(start..start + *size as usize).ok_or_else(|| "The sound is out of the archive.".to_string())
}

/// A wave that a bank names: the wave archive and the number in it.
fn wave(bytes: &[u8], archive: &Archive, bank: &[u8], index: usize) -> Result<Wave, String> {
    let body = information(bank)?;
    let table = body + number(bank, body + 4)?;
    let holder = archive.wave_archives.get(number(bank, table + 4 + 8 * index)? & 0x00FF_FFFF).ok_or("The bank names a wave archive that is not there.")?;
    let waves = file(bytes, archive, &holder.place)?;
    let (info, files) = (number(waves, 0x18)?, number(waves, 0x24)?);
    let entry = info + 12 + 12 * number(bank, table + 8 + 8 * index)?;
    let (offset, size) = (number(waves, entry + 4)?, number(waves, entry + 8)?);
    let data = waves.get(files + 8 + offset..files + 8 + offset + size).ok_or("The wave is out of its archive.")?;
    let sound = read_wave(data)?;
    let info = number(data, 0x18)?;
    let loops = data.get(info + 9).is_some_and(|flag| *flag != 0);
    let start = number(data, info + 16)?;
    let loop_start = (loops && start < sound.samples.len()).then_some(start);
    Ok(Wave { rate: f64::from(sound.rate), samples: sound.samples, loop_start })
}

/// The sound that a sound effect makes, in two channels.
pub fn render(bytes: &[u8], archive: &Archive, sound: &ArchiveSound, change: &Change) -> Result<Music, String> {
    if sound.kind != Kind::Sequence {
        return Err("This sound is not a sound effect.".into());
    }
    let program = file(bytes, archive, &sound.place)?;
    if !program.starts_with(b"CSEQ") {
        return Err("This is not a sound program.".into());
    }
    let start = number(program, 0x18)?;
    let code = program.get(start + 8..start + number(program, start + 4)?).ok_or("The sound program is cut.")?;
    let bank = archive.banks.get(*sound.banks.first().ok_or("The sound has no bank.")?).ok_or("The bank of the sound is not there.")?;
    let bank = file(bytes, archive, &bank.place)?;

    let mut tracks: Vec<Option<Track>> = (0..16).map(|_| None).collect();
    tracks[0] = Some(Track::new(sound.start as usize));
    let mut machine = Machine { code, tracks, shared: [-1; 32], tempo: 120.0, beat: 48.0, master: Moving::at(127.0), chance: Chance(0x9E37_79B9 ^ sound.index as u32), notes: Vec::new() };
    let mut waves: Vec<(usize, Wave)> = Vec::new();
    let mut voices: Vec<Voice> = Vec::new();
    let (mut left, mut right): (Vec<f64>, Vec<f64>) = Default::default();
    let rate = f64::from(RATE);
    let most = (change.longest * rate) as usize;
    let loudness = f64::from(sound.volume) / 127.0;
    let mut time = 0.0f64;
    while left.len() < most {
        // The commands of this tick.
        for index in 0..16 {
            let Some(mut track) = machine.tracks[index].take() else { continue };
            if track.waits_note {
                track.waits_note = voices.iter().any(|voice| voice.track == index && !voice.done);
            }
            track.wait = track.wait.saturating_sub(u32::from(time > 0.0));
            let result = machine.run(index, &mut track);
            machine.tracks[index] = Some(track);
            result?;
        }
        for note in std::mem::take(&mut machine.notes) {
            let Some(track) = &machine.tracks[note.track] else { continue };
            let Some(mut region) = region(bank, track.program, note.key as usize, note.force as usize & 0x7F)? else { continue };
            let place = match waves.iter().position(|(known, _)| *known == region.wave) {
                Some(place) => place,
                None => {
                    waves.push((region.wave, wave(bytes, archive, bank, region.wave)?));
                    waves.len() - 1
                }
            };
            for (value, asked) in region.envelope.iter_mut().zip(track.envelope) {
                *value = asked.unwrap_or(*value);
            }
            let force = f64::from(note.force) / 127.0 * track.force;
            voices.push(Voice {
                track: note.track,
                wave: place,
                position: 0.0,
                speed: 2f64.powf(f64::from(note.key - region.key) / 12.0) * region.pitch * waves[place].1.rate / rate,
                gain: force * force * region.volume * loudness,
                pan: f64::from(track.first_pan + region.pan - 64) / 63.0,
                envelope: Envelope::new(region.envelope),
                left: (note.length > 0).then_some(note.length),
                length: f64::from(note.length),
                keeps_on: region.keeps_on,
                age: 0.0,
                turn: 0.0,
                done: false,
            });
        }
        let running = machine.tracks.iter().flatten().any(|track| track.running);
        voices.retain(|voice| !voice.done);
        if !running && voices.is_empty() {
            break;
        }
        // The sound of this tick.
        let tick = 60.0 / (machine.tempo * machine.beat * change.tempo.max(0.01));
        let (from, to) = ((time * rate) as usize, (((time + tick) * rate) as usize).min(most));
        left.resize(to.max(left.len()), 0.0);
        right.resize(to.max(right.len()), 0.0);
        let height = (change.pitch)(time);
        let master = machine.master.now() / 127.0;
        for voice in &mut voices {
            let Some(track) = &machine.tracks[voice.track] else { continue };
            let turn = if voice.age < track.vibrato[4] { 0.0 } else { (voice.turn * std::f64::consts::TAU).sin() * track.vibrato[0] * track.vibrato[3] };
            let target = track.vibrato[2] as i32;
            let mut semitones = track.bend.now() / 128.0 * track.bend_range + if target == 0 { turn } else { 0.0 };
            if track.sweep != 0.0 && voice.length > 0.0 {
                semitones += track.sweep * f64::from(voice.left.unwrap_or(0)) / voice.length;
            }
            let volume = track.volume.now() / 127.0 * (track.volume2.now() / 127.0) * master;
            let gain = voice.gain * volume * volume * if target == 1 { 10f64.powf(turn * 6.0 / 20.0) } else { 1.0 };
            let side = (track.pan.now() / 63.0 + voice.pan + if target == 2 { turn } else { 0.0 }).clamp(-1.0, 1.0);
            let (gain_left, gain_right) = (gain * ((1.0 - side) / 2.0).sqrt(), gain * ((1.0 + side) / 2.0).sqrt());
            let speed = voice.speed * height * 2f64.powf(semitones / 12.0);
            let samples = &waves[voice.wave].1.samples;
            let mut loudness = voice.envelope.gain();
            let mut spent = 0.0;
            for at in from..to {
                let whole = voice.position as usize;
                if whole >= samples.len() {
                    voice.done = true;
                    break;
                }
                let part = voice.position - whole as f64;
                let after = samples.get(whole + 1).or(waves[voice.wave].1.loop_start.and_then(|start| samples.get(start))).copied().unwrap_or(0);
                let value = (f64::from(samples[whole]) * (1.0 - part) + f64::from(after) * part) * loudness;
                left[at] += value * gain_left;
                right[at] += value * gain_right;
                voice.position += speed;
                if let Some(start) = waves[voice.wave].1.loop_start {
                    let end = samples.len() as f64;
                    if voice.position >= end {
                        voice.position = start as f64 + (voice.position - end) % (end - start as f64);
                    }
                }
                spent += 1000.0 / rate;
                if spent >= 1.0 {
                    spent -= 1.0;
                    voice.envelope.tick();
                    loudness = voice.envelope.gain();
                    if voice.envelope.over() {
                        voice.done = true;
                        break;
                    }
                }
            }
            voice.age += tick;
            voice.turn += track.vibrato[1] * tick;
            if let Some(left) = &mut voice.left {
                *left = left.saturating_sub(1);
                if *left == 0 && !voice.keeps_on {
                    voice.envelope.stage = Stage::Release;
                }
            }
            // The end of a track is the end of its notes.
            if !track.running {
                voice.envelope.stage = Stage::Release;
            }
        }
        time += tick;
        machine.master.passed += 1.0;
        for track in machine.tracks.iter_mut().flatten() {
            for value in [&mut track.volume, &mut track.volume2, &mut track.pan, &mut track.bend] {
                value.passed += 1.0;
            }
        }
    }
    let whole = |samples: Vec<f64>| samples.into_iter().map(|v| v.round().clamp(-32768.0, 32767.0) as i16).collect::<Vec<_>>();
    Ok(Music { rate: RATE, channels: vec![whole(left), whole(right)], loop_start: None })
}

#[cfg(test)]
mod test {
    use super::*;

    /// With the dump: every sound effect of the game plays. `SOUND_OUT` writes one of them (`SOUND`, its id) in a WAV file.
    #[test]
    fn the_sound_effects_of_the_game_play() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = gen6_core::Dump::open(&root).unwrap();
        let bytes = std::fs::read(dump.root().join("sound").join(gen6_core::game::Game::sound_archive())).unwrap();
        let archive = Archive::parse(&bytes).unwrap();
        let change = Change { pitch: &|_| 1.0, tempo: 1.0, longest: 2.0 };
        let (mut played, mut silent) = (0, Vec::new());
        // One of three, to keep the test short, and the ones of the cutscenes.
        for &(index, id) in crate::effects::places().iter().filter(|(index, id)| index % 3 == 0 || id >> 16 == 16) {
            let sound = &archive.sounds[usize::from(index)];
            let music = render(&bytes, &archive, sound, &change).unwrap_or_else(|message| panic!("{} ({id}): {message}", sound.name));
            let loudest = music.channels.iter().flatten().map(|v| v.unsigned_abs()).max().unwrap_or(0);
            if loudest < 20 {
                silent.push((id, sound.name.clone()));
            }
            played += 1;
        }
        eprintln!("SOUNDS: {played} played, {} silent: {silent:?}", silent.len());
        assert!(silent.len() * 20 < played, "{silent:?}");
        if let (Ok(folder), Ok(id)) = (std::env::var("SOUND_OUT"), std::env::var("SOUND")) {
            for id in id.split(',').map(|id| id.parse::<u32>().unwrap()) {
                let index = crate::effects::places().iter().find(|(_, other)| *other == id).unwrap().0;
                let music = render(&bytes, &archive, &archive.sounds[usize::from(index)], &Change { longest: 8.0, ..change }).unwrap();
                std::fs::write(format!("{folder}/{id}.wav"), crate::wav::write_wav(&music)).unwrap();
            }
        }
    }
}
