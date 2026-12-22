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

//! Changes on a sound before it becomes a cry: cut, reverse, pitch, a second sound over it, volume and fades. Each function
//! gives a new sound, so the sound of the start stays as it was and the changes do not add up.

use crate::sound::resample;
use crate::Sound;

/// The changes of the user. The default changes nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edit {
    /// The milliseconds that are cut at the start and at the end.
    pub cut_start: u32,
    pub cut_end: u32,
    pub reverse: bool,
    /// The pitch and the speed together, in semitones: a lower sound lasts longer.
    pub pitch: i32,
    /// The volume in percent.
    pub volume: u32,
    /// True to make the loudest sample as loud as the sound can be, before the volume.
    pub normalize: bool,
    /// The milliseconds of the fade at the start and at the end.
    pub fade_in: u32,
    pub fade_out: u32,
}

impl Default for Edit {
    fn default() -> Self {
        Edit { cut_start: 0, cut_end: 0, reverse: false, pitch: 0, volume: 100, normalize: false, fade_in: 0, fade_out: 0 }
    }
}

/// A second sound that plays over the first one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mix {
    /// The milliseconds before the second sound starts.
    pub delay: u32,
    /// The volume of the first sound and of the second one, in percent.
    pub first: u32,
    pub second: u32,
}

impl Default for Mix {
    fn default() -> Self {
        Mix { delay: 0, first: 100, second: 100 }
    }
}

fn samples_of(sound: &Sound, milliseconds: u32) -> usize {
    (u64::from(milliseconds) * u64::from(sound.rate) / 1000) as usize
}

fn clamped(value: f32) -> i16 {
    value.round().clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16
}

/// The sound without `cut_start` and `cut_end` milliseconds.
pub fn cut(sound: &Sound, cut_start: u32, cut_end: u32) -> Sound {
    let from = samples_of(sound, cut_start).min(sound.samples.len());
    let to = sound.samples.len().saturating_sub(samples_of(sound, cut_end)).max(from);
    Sound { rate: sound.rate, samples: sound.samples[from..to].to_vec() }
}

/// The sound `semitones` higher (or lower): it is read faster (or slower), so its length changes too.
pub fn pitch(sound: &Sound, semitones: i32) -> Sound {
    if semitones == 0 {
        return sound.clone();
    }
    let faster = 2f64.powf(f64::from(semitones) / 12.0);
    // As if it was recorded at a higher rate, then brought back to its rate.
    let read = Sound { rate: (f64::from(sound.rate) * faster).round() as u32, samples: sound.samples.clone() };
    resample(&read, sound.rate)
}

/// The sound at a volume in percent. With `normalize`, 100 % is the loudest that the sound can be.
pub fn volume(sound: &Sound, percent: u32, normalize: bool) -> Sound {
    let peak = sound.samples.iter().map(|&s| i32::from(s).unsigned_abs()).max().unwrap_or(0);
    let full = if normalize && peak > 0 { f32::from(i16::MAX) / peak as f32 } else { 1.0 };
    let gain = full * percent as f32 / 100.0;
    Sound { rate: sound.rate, samples: sound.samples.iter().map(|&s| clamped(f32::from(s) * gain)).collect() }
}

/// The sound that comes from silence and goes back to it.
pub fn fade(sound: &Sound, fade_in: u32, fade_out: u32) -> Sound {
    let (rise, fall) = (samples_of(sound, fade_in), samples_of(sound, fade_out));
    let count = sound.samples.len();
    let samples = sound
        .samples
        .iter()
        .enumerate()
        .map(|(i, &s)| {
            let up = if i < rise { i as f32 / rise as f32 } else { 1.0 };
            let down = if count - i <= fall { (count - 1 - i) as f32 / fall as f32 } else { 1.0 };
            clamped(f32::from(s) * up * down)
        })
        .collect();
    Sound { rate: sound.rate, samples }
}

/// Two sounds at the same time, at the rate of the first one.
pub fn mix(first: &Sound, second: &Sound, how: &Mix) -> Sound {
    let second = resample(second, first.rate);
    let delay = samples_of(first, how.delay);
    let count = first.samples.len().max(second.samples.len() + delay);
    let (a, b) = (how.first as f32 / 100.0, how.second as f32 / 100.0);
    let samples = (0..count)
        .map(|i| {
            let x = first.samples.get(i).map_or(0.0, |&s| f32::from(s) * a);
            let y = i.checked_sub(delay).and_then(|j| second.samples.get(j)).map_or(0.0, |&s| f32::from(s) * b);
            clamped(x + y)
        })
        .collect();
    Sound { rate: first.rate, samples }
}

/// All the changes, in this order: cut, reverse, pitch, the second sound, volume, fades.
pub fn apply(sound: &Sound, edit: &Edit, second: Option<(&Sound, &Mix)>) -> Sound {
    let mut made = cut(sound, edit.cut_start, edit.cut_end);
    if edit.reverse {
        made.samples.reverse();
    }
    made = pitch(&made, edit.pitch);
    if let Some((other, how)) = second {
        made = mix(&made, other, how);
    }
    made = volume(&made, edit.volume, edit.normalize);
    fade(&made, edit.fade_in, edit.fade_out)
}

#[cfg(test)]
mod test {
    use super::*;

    fn sound() -> Sound {
        Sound { rate: 1000, samples: vec![1000; 1000] }
    }

    #[test]
    fn each_change_does_its_part() {
        assert_eq!(apply(&sound(), &Edit::default(), None), sound());
        assert_eq!(cut(&sound(), 100, 200).samples.len(), 700);
        assert_eq!(cut(&sound(), 900, 900).samples.len(), 0);
        assert_eq!(pitch(&sound(), 12).samples.len(), 500);
        assert_eq!(pitch(&sound(), -12).samples.len(), 2000);
        assert_eq!(volume(&sound(), 50, false).samples[0], 500);
        assert_eq!(volume(&sound(), 100, true).samples[0], i16::MAX);
        let faded = fade(&sound(), 100, 100);
        assert_eq!((faded.samples[0], faded.samples[500], faded.samples[999]), (0, 1000, 0));
        let ramp = Sound { rate: 1000, samples: vec![1, 2, 3] };
        assert_eq!(apply(&ramp, &Edit { reverse: true, ..Edit::default() }, None).samples, [3, 2, 1]);
        let mixed = mix(&sound(), &sound(), &Mix { delay: 500, first: 100, second: 50 });
        assert_eq!((mixed.samples.len(), mixed.samples[0], mixed.samples[700], mixed.samples[1200]), (1500, 1000, 1500, 500));
    }
}
