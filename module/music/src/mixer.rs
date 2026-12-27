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

//! Plays several sounds together: a music with its loop, jingles and sound effects, each one with its loudness and its side that
//! change with the time. The previews of the cutscenes and of the scenes use it.

use crate::bcstm::Music;
use crate::xy::RATE;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// The mixer is silent when the page did not call it for this time: the page is not on the screen any more.
const ALONE: Duration = Duration::from_millis(400);

/// A value that goes to another one, in samples.
#[derive(Clone, Copy, Debug)]
struct Slide {
    now: f32,
    to: f32,
    step: f32,
}

impl Slide {
    fn at(value: f32) -> Slide {
        Slide { now: value, to: value, step: 0.0 }
    }

    fn go(&mut self, to: f32, seconds: f32) {
        if seconds <= 0.0 {
            *self = Slide::at(to);
            return;
        }
        self.to = to;
        self.step = (to - self.now) / (seconds * RATE as f32).max(1.0);
    }

    fn next(&mut self) -> f32 {
        let now = self.now;
        if self.now != self.to {
            self.now += self.step;
            if (self.to - self.now) * self.step <= 0.0 {
                self.now = self.to;
            }
        }
        now
    }
}

/// A sound that plays.
struct Playing {
    key: u64,
    sound: Arc<Music>,
    position: f64,
    gain: Slide,
    side: Slide,
    /// The sound stops when its loudness is 0.
    ends: bool,
    /// The sound keeps its place and is silent.
    held: bool,
}

impl Playing {
    /// The two next samples, or `None` at the end of the sound.
    fn next(&mut self) -> Option<[f32; 2]> {
        if self.held {
            return Some([0.0; 2]);
        }
        // The sound starts later.
        if self.position < 0.0 {
            self.position += f64::from(self.sound.rate) / f64::from(RATE);
            return Some([0.0; 2]);
        }
        let frames = self.sound.frames();
        let whole = self.position as usize;
        if whole >= frames {
            return None;
        }
        let part = (self.position - whole as f64) as f32;
        let after = if whole + 1 < frames { whole + 1 } else { self.sound.loop_start.map_or(whole, |start| start as usize) };
        let of = |channel: usize| {
            let channel = &self.sound.channels[channel.min(self.sound.channels.len() - 1)];
            f32::from(channel[whole]) * (1.0 - part) + f32::from(channel[after]) * part
        };
        let (left, right) = (of(0), of(1));
        self.position += f64::from(self.sound.rate) / f64::from(RATE);
        if let Some(start) = self.sound.loop_start {
            if self.position >= frames as f64 {
                self.position = f64::from(start) + (self.position - frames as f64);
            }
        }
        let (gain, side) = (self.gain.next(), self.side.next().clamp(-1.0, 1.0));
        if self.ends && self.gain.now <= 0.0 {
            return None;
        }
        // In the middle the two sides keep the loudness of the sound.
        Some([left * gain * (1.0 - side).min(1.0), right * gain * (1.0 + side).min(1.0)])
    }
}

#[derive(Default)]
struct State {
    playing: Vec<Playing>,
    paused: bool,
    /// The sounds go on and are not heard.
    muted: bool,
    called: Option<Instant>,
}

impl State {
    /// The two next samples of all the sounds together.
    fn next(&mut self) -> [f32; 2] {
        let mut sum = [0.0f32; 2];
        self.playing.retain_mut(|playing| match playing.next() {
            Some(sample) => {
                sum[0] += sample[0];
                sum[1] += sample[1];
                true
            }
            None => false,
        });
        sum
    }
}

/// The samples that the speakers ask for: they come in small parts, so that the page seldom waits for the mixer.
struct Source {
    state: Arc<Mutex<State>>,
    part: Vec<i16>,
    at: usize,
}

const PART: usize = 256;

impl Iterator for Source {
    type Item = i16;

    fn next(&mut self) -> Option<i16> {
        if self.at >= self.part.len() {
            self.at = 0;
            self.part.clear();
            let mut state = lock(&self.state);
            let silent = state.paused || state.called.is_none_or(|called| called.elapsed() > ALONE);
            let loud = if state.muted { 0.0 } else { 1.0 };
            for _ in 0..PART {
                let sum = if silent { [0.0; 2] } else { state.next().map(|v| v * loud) };
                self.part.extend(sum.map(|v| v.clamp(-32768.0, 32767.0) as i16));
            }
        }
        self.at += 1;
        Some(self.part[self.at - 1])
    }
}

impl rodio::Source for Source {
    fn current_frame_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        2
    }
    fn sample_rate(&self) -> u32 {
        RATE
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The sounds that play. The speakers open at the first sound, and close with the mixer.
#[derive(Default)]
pub struct Mixer {
    state: Arc<Mutex<State>>,
    close: Option<Arc<AtomicBool>>,
}

impl Drop for Mixer {
    fn drop(&mut self) {
        if let Some(close) = &self.close {
            close.store(true, Ordering::Relaxed);
        }
    }
}

impl Mixer {
    fn open(&mut self) {
        // The tests, which give the folder of the game in this variable, make no noise.
        if self.close.is_some() || std::env::var_os("GEN6_DUMP").is_some() {
            return;
        }
        let close = Arc::new(AtomicBool::new(false));
        let (flag, state) = (close.clone(), self.state.clone());
        self.close = Some(close);
        std::thread::spawn(move || {
            let Ok((_stream, handle)) = rodio::OutputStream::try_default() else { return };
            let Ok(sink) = rodio::Sink::try_new(&handle) else { return };
            sink.append(Source { state, part: Vec::new(), at: 0 });
            while !flag.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(50));
            }
            sink.stop();
        });
    }

    /// The page calls this at each picture: the mixer is silent without it.
    pub fn keep(&self, paused: bool, muted: bool) {
        let mut state = lock(&self.state);
        state.muted = muted;
        state.called = Some(Instant::now());
        state.paused = paused;
    }

    /// Starts a sound with a loudness (1 is the one of its data), a side (-1 left, 1 right) and the seconds that already passed: below 0 the
    /// sound starts later. A sound that is over by then does not start.
    pub fn play(&mut self, key: u64, sound: Arc<Music>, gain: f32, side: f32, passed: f64) {
        if sound.channels.is_empty() || sound.frames() == 0 {
            return;
        }
        let mut position = passed * f64::from(sound.rate);
        let frames = sound.frames() as f64;
        if position >= frames {
            let Some(start) = sound.loop_start.map(f64::from).filter(|start| *start < frames) else { return };
            position = start + (position - start) % (frames - start);
        }
        self.open();
        lock(&self.state).playing.push(Playing { key, sound, position, gain: Slide::at(gain), side: Slide::at(side), ends: false, held: false });
    }

    fn change(&self, key: u64, change: impl Fn(&mut Playing)) {
        lock(&self.state).playing.iter_mut().filter(|playing| playing.key == key && !playing.ends).for_each(change);
    }

    /// Changes the loudness of a sound in some seconds.
    pub fn loudness(&self, key: u64, to: f32, seconds: f32) {
        self.change(key, |playing| playing.gain.go(to, seconds));
    }

    /// Changes the side of a sound in some seconds.
    pub fn side(&self, key: u64, to: f32, seconds: f32) {
        self.change(key, |playing| playing.side.go(to, seconds));
    }

    /// Stops a sound, which gets weaker for some seconds.
    pub fn stop(&self, key: u64, seconds: f32) {
        self.change(key, |playing| {
            playing.gain.go(0.0, seconds.max(0.005));
            playing.ends = true;
        });
    }

    /// Keeps a sound at its place without a noise, or lets it go on.
    pub fn hold(&self, key: u64, held: bool) {
        self.change(key, |playing| playing.held = held);
    }

    pub fn plays(&self, key: u64) -> bool {
        lock(&self.state).playing.iter().any(|playing| playing.key == key && !playing.ends)
    }

    /// Stops everything at once.
    pub fn clear(&self) {
        lock(&self.state).playing.clear();
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn steady(value: i16, frames: usize, loop_start: Option<u32>) -> Arc<Music> {
        Arc::new(Music { rate: RATE, channels: vec![vec![value; frames]], loop_start })
    }

    #[test]
    fn the_sounds_mix_fade_and_end() {
        let mut state = State::default();
        let playing = |key, sound, gain| Playing { key, sound, position: 0.0, gain: Slide::at(gain), side: Slide::at(0.0), ends: false, held: false };
        state.playing.push(playing(1, steady(1000, 10, Some(2)), 0.5));
        state.playing.push(playing(2, steady(300, 5, None), 1.0));
        assert_eq!(state.next(), [800.0, 800.0]);
        for _ in 0..5 {
            state.next();
        }
        // The sound without a loop is over, the other one goes on.
        assert_eq!(state.next(), [500.0, 500.0]);
        assert_eq!(state.playing.len(), 1);
        for _ in 0..100 {
            state.next();
        }
        state.playing[0].side = Slide::at(-1.0);
        assert_eq!(state.next(), [500.0, 0.0]);
        state.playing[0].gain.go(0.0, 0.001);
        state.playing[0].ends = true;
        for _ in 0..40 {
            state.next();
        }
        assert!(state.playing.is_empty());
    }
}
