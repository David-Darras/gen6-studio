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

//! The sounds of a cutscene: the musics, the jingles, the sound effects and the cries, started and changed by the steps at their frames.
//!
//! The sounds are made in a thread when the cutscene is read. A sound that is not ready at its frame starts a little later, at the place where it
//! would be.

use crate::play::{Given, Step, FRAMES_PER_SECOND};
use gen6_core::Session;
use gen6_music::bcstm::Music;
use gen6_music::mixer::Mixer;
use gen6_music::sounds::{Facts, Sounds};
use gen6_music::synth::Change;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

/// The steps of the sounds.
pub mod kinds {
    pub const MUSIC: u16 = 108;
    pub const MUSIC_CHANGE: u16 = 109;
    pub const MUSIC_OVER: u16 = 110;
    pub const MUSIC_OVER_LOADED: u16 = 111;
    pub const MUSIC_LOADED: u16 = 112;
    pub const MUSIC_AFTER: u16 = 113;
    pub const MUSIC_VOLUME: u16 = 114;
    pub const JINGLE: u16 = 115;
    pub const EFFECT: u16 = 116;
    pub const EFFECT_WITH: u16 = 117;
    pub const EFFECT_VOLUME: u16 = 118;
    pub const EFFECT_SIDE: u16 = 119;
    pub const EFFECT_PITCH: u16 = 120;
    pub const GIVEN_CRY: u16 = 122;
    pub const CRY: u16 = 123;
    pub const PLACED_EFFECT: u16 = 125;
    pub const PLACED_STOP: u16 = 126;
    pub const PLACED_GIVEN_CRY: u16 = 132;
    pub const PLACED_CRY: u16 = 133;
}
use kinds::*;

/// True for a step that the preview plays.
#[cfg(test)]
pub fn plays(kind: u16) -> bool {
    matches!(kind, MUSIC..=EFFECT_PITCH | GIVEN_CRY | CRY | PLACED_EFFECT | PLACED_STOP | PLACED_GIVEN_CRY | PLACED_CRY)
}

/// The fades of the musics are counted in pictures of the screen.
const SCREEN_RATE: f32 = 60.0;
/// The id of the first player of the sound effects, and its place in the list of the players.
const FIRST_PLAYER: i32 = 589_824;
const FIRST_PLAYER_PLACE: u32 = 2;
/// The longest sound effect that the preview makes, in seconds.
const LONGEST: f64 = 30.0;

/// The speed of the notes for a value of a step: 0 the sound as it is, 127 two times higher, -127 two times lower.
fn height(value: f64) -> f64 {
    if value < 0.0 { (value + 127.0) * 0.5 / 127.0 + 0.5 } else { value / 127.0 + 1.0 }
}

/// A sound to make.
#[derive(Clone, Debug)]
enum What {
    Stream(u32),
    /// A sound effect: its id, its height, its speed, and the changes of its height: the start and the end in seconds, the two values.
    Effect(u32, i32, i32, Vec<[f64; 4]>),
    Cry(usize, usize),
}

impl What {
    /// What makes two sounds the same one.
    fn key(&self) -> (u8, [i32; 3], Vec<[u64; 4]>) {
        match self {
            What::Stream(id) => (0, [*id as i32, 0, 0], Vec::new()),
            What::Effect(id, pitch, tempo, changes) => (1, [*id as i32, *pitch, *tempo], changes.iter().map(|change| change.map(f64::to_bits)).collect()),
            What::Cry(species, form) => (2, [*species as i32, *form as i32, 0], Vec::new()),
        }
    }

    fn make(&self, sounds: &Sounds) -> Result<Music, String> {
        match self {
            What::Stream(id) => sounds.stream(*id),
            What::Effect(id, pitch, tempo, changes) => {
                let at = |time: f64| {
                    let last = changes.iter().filter(|change| change[0] <= time).next_back();
                    height(last.map_or(f64::from(*pitch), |[start, end, from, to]| if time >= *end { *to } else { from + (to - from) * (time - start) / (end - start) }))
                };
                sounds.effect(*id, &Change { pitch: &at, tempo: f64::from(*tempo) / 127.0, longest: LONGEST })
            }
            What::Cry(species, form) => sounds.cry(*species, *form),
        }
    }

    fn id(&self) -> Option<u32> {
        match self {
            What::Stream(id) | What::Effect(id, ..) => Some(*id),
            What::Cry(..) => None,
        }
    }
}

impl PartialEq for What {
    fn eq(&self, other: &Self) -> bool {
        self.key() == other.key()
    }
}
impl Eq for What {}
impl std::hash::Hash for What {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.key().hash(state);
    }
}

/// A sound that is ready, with what the sound archive says of it. The sound is `None` when the game does not have it.
type Ready = (usize, Option<Arc<Music>>, Option<Facts>);

/// The thread that makes the sounds.
struct Work {
    results: Receiver<Ready>,
    stop: Arc<AtomicBool>,
}

impl Drop for Work {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// The music that plays: the step that started it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Now {
    step: usize,
    /// The seconds that the music takes to get its loudness.
    rises: f32,
}

/// The sound effect of a group: its step, its loudness and its side.
#[derive(Clone, Copy, Debug)]
struct Heard {
    step: usize,
    gain: f32,
    side: f32,
}

/// A sound that starts or changes at a frame, for a sound track that does not come from the steps of a cutscene.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cue {
    Effect(u32),
    StopEffect(u32),
    Cry(usize, usize),
    Jingle(u32),
    /// A music, with the time that the old one takes to go and the time that it takes to come, in pictures of the screen. The music 0 is silence.
    Music(u32, u32, u32),
    /// The loudness of the music (1 is the one of the game), and the time of the change in pictures of the screen.
    Loudness(f32, u32),
}

/// A cutscene that plays inside a longer sound track: its frames, its steps and what the game gives to it.
pub struct Part<'a> {
    pub start: i32,
    pub end: i32,
    pub steps: &'a [Step],
    pub given: Given,
}

fn numbers(values: &[i32]) -> Vec<u8> {
    values.iter().flat_map(|value| value.to_le_bytes()).collect()
}

/// The steps that play a list of sounds, and the sounds of the cutscenes among them.
pub fn steps_of(cues: &[(i32, Cue)], parts: &[Part]) -> Vec<Step> {
    let mut cues = cues.to_vec();
    cues.sort_by_key(|cue| cue.0);
    // The music that a cutscene stops comes back after it.
    for part in parts {
        let lost = part.steps.iter().any(|step| part.given.plays(step.condition) && matches!(step.kind, MUSIC | MUSIC_CHANGE | MUSIC_LOADED | MUSIC_AFTER) && !(step.kind == MUSIC_CHANGE && step.int(1) != 0));
        let playing = cues.iter().rev().find_map(|cue| if let (true, Cue::Music(id, ..)) = (cue.0 <= part.start, cue.1) { Some(id) } else { None });
        if let Some(id) = playing.filter(|_| lost) {
            let at = cues.partition_point(|cue| cue.0 < part.end);
            cues.insert(at, (part.end, Cue::Music(id, 0, 0)));
        }
    }
    let mut steps = Vec::new();
    let mut group = 0u16;
    let mut effects: HashMap<u32, u16> = HashMap::new();
    let mut level = 1.0f32;
    for (frame, cue) in cues {
        group = group.wrapping_add(1);
        let mut add = |group: u16, kind: u16, lasts: u32, data: Vec<u8>| steps.push(Step { start: frame, end: frame + lasts as i32, group, condition: 0, kind, data });
        match cue {
            Cue::Effect(id) => {
                effects.insert(id, group);
                add(group, EFFECT, 0, numbers(&[id as i32]));
            }
            Cue::StopEffect(id) => {
                if let Some(&group) = effects.get(&id) {
                    add(group, PLACED_STOP, 0, numbers(&[0]));
                }
            }
            Cue::Cry(species, form) => add(group, CRY, 0, numbers(&[species as i32, form as i32])),
            Cue::Jingle(id) => add(group, JINGLE, 0, numbers(&[id as i32, 0])),
            Cue::Music(id, goes, comes) => add(group, MUSIC_CHANGE, 0, numbers(&[id as i32, 0, goes as i32, comes as i32])),
            Cue::Loudness(to, time) => {
                add(group, MUSIC_VOLUME, (time as f32 * FRAMES_PER_SECOND as f32 / SCREEN_RATE) as u32, numbers(&[level.to_bits() as i32, to.to_bits() as i32]));
                level = to;
            }
        }
    }
    for part in parts {
        let mut groups: HashMap<u16, u16> = HashMap::new();
        for step in part.steps.iter().filter(|step| (MUSIC..=PLACED_CRY).contains(&step.kind) && part.given.plays(step.condition)) {
            let own = *groups.entry(step.group).or_insert_with(|| {
                group = group.wrapping_add(1);
                group
            });
            let mut step = Step { start: part.start + step.start, end: if step.end > step.start { part.start + step.end } else { part.end.max(part.start + step.start + 1) }, group: own, condition: 0, ..step.clone() };
            // The Pokémon that the game gives are known here.
            if let Some(kind) = match step.kind {
                GIVEN_CRY => Some(CRY),
                PLACED_GIVEN_CRY => Some(PLACED_CRY),
                _ => None,
            } {
                let Some(pokemon) = part.given.pokemon.get(step.int(0).max(0) as usize) else { continue };
                step.data = numbers(&[pokemon.species as i32, pokemon.form as i32, step.int(1)]);
                step.kind = kind;
            }
            steps.push(step);
        }
    }
    steps
}

/// The sounds of the game with their lengths, each one measured once.
#[derive(Default)]
pub struct Lengths {
    root: Option<std::path::PathBuf>,
    sounds: Option<Sounds>,
    known: HashMap<What, Option<f32>>,
}

impl Lengths {
    fn sounds(&mut self, session: &Session) -> Option<&Sounds> {
        let dump = session.dump.as_ref()?;
        if self.root.as_deref() != Some(dump.root()) {
            *self = Lengths { root: Some(dump.root().to_path_buf()), sounds: Sounds::open(dump, session.sd.as_ref()).ok(), known: HashMap::new() };
        }
        self.sounds.as_ref()
    }

    /// The frames of a sound, or `None` for a sound that does not end or that the game does not have.
    fn of(&mut self, session: &Session, what: What) -> Option<f32> {
        self.sounds(session)?;
        if let Some(&known) = self.known.get(&what) {
            return known;
        }
        let sounds = self.sounds.as_ref()?;
        let frames = what.make(sounds).ok().filter(|sound| sound.loop_start.is_none()).map(|sound| sound.frames() as f32 / sound.rate as f32 * FRAMES_PER_SECOND as f32);
        let frames = frames.filter(|frames| f64::from(*frames) < (LONGEST - 0.1) * f64::from(FRAMES_PER_SECOND));
        self.known.insert(what, frames);
        frames
    }

    pub fn effect(&mut self, session: &Session, id: u32) -> Option<f32> {
        self.of(session, What::Effect(id, 0, 127, Vec::new()))
    }

    pub fn jingle(&mut self, session: &Session, id: u32) -> Option<f32> {
        self.of(session, What::Stream(id))
    }

    pub fn cry(&mut self, session: &Session, species: usize, form: usize) -> Option<f32> {
        self.of(session, What::Cry(species, form))
    }

    /// The number of the sound effect that has a label in the sound archive.
    pub fn named(&mut self, session: &Session, label: &str) -> Option<u32> {
        self.sounds(session)?.named(label)
    }
}

#[derive(Default)]
pub struct Soundtrack {
    steps: Vec<Step>,
    /// The sounds of the steps: the place of the step in the list, and the sound.
    wanted: Vec<(usize, What)>,
    ready: HashMap<usize, (Option<Arc<Music>>, Option<Facts>)>,
    work: Option<Work>,
    roots: Option<(std::path::PathBuf, Option<std::path::PathBuf>)>,
    mixer: Mixer,
    /// The starts and the ends of the steps, in the order of the frames: the frame, true for a start, the step.
    events: Vec<(i32, bool, usize)>,
    /// The seconds of the sound since the first frame.
    clock: f64,
    /// The sounds that wait to be ready, with the second of their start.
    late: Vec<(usize, f64)>,
    music: Option<Now>,
    /// The musics that come back when the one of now ends.
    under: Vec<Now>,
    /// The loudness of the musics.
    level: f32,
    jingle: Option<usize>,
    groups: HashMap<u16, Heard>,
    /// The sound of each player of the sound effects.
    players: HashMap<u32, usize>,
}

/// The sound that a step starts.
fn sound_of(steps: &[Step], at: usize, given: &Given) -> Option<What> {
    let step = &steps[at];
    let changes = || -> Vec<[f64; 4]> {
        // The changes of the height go to the last sound of the group.
        let next = steps.iter().filter(|s| s.group == step.group && matches!(s.kind, EFFECT | EFFECT_WITH) && s.start > step.start && given.plays(s.condition)).map(|s| s.start).min().unwrap_or(i32::MAX);
        let seconds = |frame: i32| f64::from(frame - step.start) / f64::from(FRAMES_PER_SECOND);
        let mut found: Vec<[f64; 4]> = steps
            .iter()
            .filter(|s| s.kind == EFFECT_PITCH && s.group == step.group && s.start >= step.start && s.start < next && given.plays(s.condition))
            .map(|s| [seconds(s.start), seconds(s.end), f64::from(s.int(0)), f64::from(s.int(1))])
            .collect();
        found.sort_by(|a, b| a[0].total_cmp(&b[0]));
        found
    };
    let given_cry = |number: i32| given.pokemon.get(number.max(0) as usize).map(|choice| What::Cry(choice.species, choice.form));
    let id = step.int(0) as u32;
    Some(match step.kind {
        // The music 0 is no music.
        MUSIC..=MUSIC_AFTER | JINGLE if id == 0 => return None,
        MUSIC..=MUSIC_AFTER | JINGLE => What::Stream(id),
        EFFECT => What::Effect(id, 0, 127, changes()),
        EFFECT_WITH => What::Effect(id, step.int(3), step.int(4), changes()),
        PLACED_EFFECT => What::Effect(id, step.int(4), step.int(5), changes()),
        GIVEN_CRY | PLACED_GIVEN_CRY => given_cry(step.int(0))?,
        CRY | PLACED_CRY => What::Cry(step.int(0).max(0) as usize, step.int(1).max(0) as usize),
        _ => return None,
    })
}

impl Soundtrack {
    /// Reads the sounds of the steps. The sounds that are ready stay when the steps still ask for the same ones.
    pub fn read(&mut self, steps: &[Step], given: &Given, length: i32, session: &Session) {
        self.steps = steps.to_vec();
        self.events = Vec::new();
        for (at, step) in steps.iter().enumerate() {
            if !(MUSIC..=PLACED_CRY).contains(&step.kind) || !given.plays(step.condition) {
                continue;
            }
            self.events.push((step.start, true, at));
            // A step of one frame ends with the cutscene.
            self.events.push((if step.end > step.start { step.end } else { length + 1 }, false, at));
        }
        self.events.sort_by_key(|&(frame, starts, at)| (frame, starts, at));
        let wanted: Vec<(usize, What)> = self.events.iter().filter(|event| event.1).filter_map(|&(_, _, at)| Some((at, sound_of(steps, at, given)?))).collect();
        let roots = session.dump.as_ref().map(|dump| (dump.root().to_path_buf(), session.sd.as_ref().map(|sd| sd.root().to_path_buf())));
        if wanted == self.wanted && roots == self.roots {
            return;
        }
        self.mixer.clear();
        self.ready.clear();
        self.late.clear();
        self.wanted = wanted.clone();
        self.roots = roots;
        self.work = None;
        let Some(dump) = session.dump.clone().filter(|_| !wanted.is_empty()) else { return };
        let (sd, stop, (send, results)) = (session.sd.clone(), Arc::new(AtomicBool::new(false)), channel());
        self.work = Some(Work { results, stop: stop.clone() });
        std::thread::spawn(move || {
            let Ok(sounds) = Sounds::open(&dump, sd.as_ref()) else { return };
            // The same sound is made one time.
            let mut made: Vec<(What, Option<Arc<Music>>)> = Vec::new();
            for (at, what) in wanted {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let sound = match made.iter().find(|(known, _)| *known == what) {
                    Some((_, sound)) => sound.clone(),
                    None => {
                        made.push((what.clone(), what.make(&sounds).ok().map(Arc::new)));
                        made[made.len() - 1].1.clone()
                    }
                };
                if send.send((at, sound, what.id().and_then(|id| sounds.facts(id)))).is_err() {
                    return;
                }
            }
        });
    }

    /// Waits for all the sounds.
    pub fn finish(&mut self) {
        while let Some(result) = self.work.as_ref().and_then(|work| work.results.recv().ok()) {
            self.ready.insert(result.0, (result.1, result.2));
        }
    }

    fn receive(&mut self) {
        while let Some((at, sound, facts)) = self.work.as_ref().and_then(|work| work.results.try_recv().ok()) {
            self.ready.insert(at, (sound, facts));
        }
        for (at, since) in std::mem::take(&mut self.late) {
            self.start(at, since);
        }
    }

    /// The frames where the cutscene waits for the end of a jingle, with the frames of the jingle.
    pub fn jingle_wait(&self, frame: i32) -> Option<i32> {
        let &(_, _, at) = self.events.iter().find(|&&(start, starts, at)| starts && start == frame && self.steps[at].kind == JINGLE && self.steps[at].int(1) != 0)?;
        let (sound, _) = self.ready.get(&at)?;
        let sound = sound.as_ref()?;
        Some((sound.frames() as f32 / sound.rate as f32 * FRAMES_PER_SECOND).ceil() as i32)
    }

    /// The page calls this at each picture, with the seconds that passed since the last one.
    pub fn keep(&mut self, playing: bool, muted: bool, seconds: f64) {
        self.mixer.keep(!playing, muted);
        if !playing {
            return;
        }
        self.clock += seconds;
        self.receive();
        // The music comes back after the jingle.
        if let Some(jingle) = self.jingle {
            let waits = self.late.iter().any(|(at, _)| *at == jingle);
            if !waits && !self.mixer.plays(jingle as u64) {
                self.jingle = None;
                if let Some(music) = self.music {
                    self.mixer.hold(music.step as u64, false);
                }
            }
        }
    }

    /// Goes to a frame: the sounds that still play there start at their place.
    pub fn go_to(&mut self, frame: i32) {
        self.mixer.clear();
        self.late.clear();
        self.under.clear();
        self.groups.clear();
        self.players.clear();
        (self.music, self.jingle, self.level) = (None, None, 1.0);
        self.clock = f64::from(frame) / f64::from(FRAMES_PER_SECOND);
        self.play(i32::MIN, frame);
    }

    /// Plays the steps after a frame, up to another one.
    pub fn play(&mut self, after: i32, to: i32) {
        let events: Vec<_> = self.events.iter().filter(|event| event.0 > after && event.0 <= to).copied().collect();
        for (frame, starts, at) in events {
            let since = self.clock - f64::from(to - frame) / f64::from(FRAMES_PER_SECOND);
            if starts {
                self.begin(at, since);
            } else {
                self.end(at);
            }
        }
    }

    /// The loudness of the sound of a step in the sound archive.
    fn gain(&self, at: usize) -> f32 {
        self.ready.get(&at).and_then(|(_, facts)| *facts).map_or(1.0, |facts| facts.gain)
    }

    /// Starts the sound of a step when it is ready, else when it will be.
    fn start(&mut self, at: usize, since: f64) {
        if !self.wanted.iter().any(|(wanted, _)| *wanted == at) {
            return;
        }
        let Some((sound, facts)) = self.ready.get(&at) else {
            self.late.push((at, since));
            return;
        };
        let (Some(sound), facts) = (sound.clone(), *facts) else { return };
        let passed = self.clock - since;
        let step = &self.steps[at];
        match step.kind {
            MUSIC..=MUSIC_AFTER => {
                let Some(now) = self.music.filter(|now| now.step == at) else { return };
                let to = self.gain(at) * self.level;
                let risen = if now.rises > 0.0 { (passed as f32 / now.rises).clamp(0.0, 1.0) } else { 1.0 };
                self.mixer.play(at as u64, sound, to * risen, 0.0, passed);
                self.mixer.loudness(at as u64, to, now.rises * (1.0 - risen));
                self.mixer.hold(at as u64, self.jingle.is_some());
            }
            JINGLE => self.mixer.play(at as u64, sound, self.gain(at), 0.0, passed),
            EFFECT | EFFECT_WITH | PLACED_EFFECT => {
                let Some(heard) = self.groups.values().find(|heard| heard.step == at).copied() else { return };
                // A player of sound effects plays one sound at a time.
                let asked = if step.kind == EFFECT { -1 } else { step.int(1) };
                let player = if asked >= FIRST_PLAYER { (asked - FIRST_PLAYER) as u32 + FIRST_PLAYER_PLACE } else { facts.map_or(FIRST_PLAYER_PLACE, |facts| facts.player) };
                if (FIRST_PLAYER_PLACE..FIRST_PLAYER_PLACE + 4).contains(&player) {
                    if let Some(old) = self.players.insert(player, at) {
                        self.mixer.stop(old as u64, 0.0);
                    }
                }
                self.mixer.play(at as u64, sound, heard.gain, heard.side, passed);
            }
            _ => self.mixer.play(at as u64, sound, if step.kind >= PLACED_GIVEN_CRY { step.int(if step.kind == PLACED_CRY { 2 } else { 1 }) as f32 / 127.0 } else { 1.0 }, 0.0, passed),
        }
    }

    /// Starts the music of a step, which gets its loudness in some seconds.
    fn start_music(&mut self, at: usize, since: f64, rises: f32) {
        self.music = Some(Now { step: at, rises });
        self.start(at, since);
    }

    fn stop_music(&mut self, fade: f32) {
        if let Some(now) = self.music.take() {
            self.mixer.stop(now.step as u64, fade);
        }
    }

    /// The music of now makes place for another one, and comes back after it.
    fn push_music(&mut self) {
        if let Some(now) = self.music.take() {
            self.mixer.hold(now.step as u64, true);
            self.under.push(now);
        }
    }

    fn begin(&mut self, at: usize, since: f64) {
        let step = self.steps[at].clone();
        let fade = |place: usize| step.int(place).max(0) as f32 / SCREEN_RATE;
        let passed = (self.clock - since) as f32;
        let lasts = (step.end - step.start).max(0) as f32 / FRAMES_PER_SECOND;
        // Where a change is now, and the seconds that it has left.
        let part = if lasts > 0.0 { (passed / lasts).clamp(0.0, 1.0) } else { 1.0 };
        let left = lasts * (1.0 - part);
        match step.kind {
            MUSIC => {
                self.stop_music(0.0);
                self.start_music(at, since, 0.0);
            }
            MUSIC_CHANGE if step.int(1) != 0 => {
                self.push_music();
                self.start_music(at, since, 0.0);
            }
            MUSIC_CHANGE => {
                let waits = if self.music.is_some() { fade(2) } else { 0.0 };
                self.stop_music(waits);
                self.start_music(at, since + f64::from(waits), fade(3));
            }
            MUSIC_OVER | MUSIC_OVER_LOADED => {
                self.push_music();
                self.start_music(at, since, fade(2));
            }
            MUSIC_LOADED => {
                self.stop_music(0.0);
                self.start_music(at, since, fade(1));
            }
            MUSIC_AFTER => {
                let waits = if self.music.is_some() { fade(1) } else { 0.0 };
                self.stop_music(waits);
                self.start_music(at, since + f64::from(waits), fade(2));
            }
            MUSIC_VOLUME => {
                let (from, to) = (step.float(0), step.float(1));
                self.level = to;
                if let Some(now) = self.music {
                    let gain = self.gain(now.step);
                    self.mixer.loudness(now.step as u64, gain * (from + (to - from) * part), 0.0);
                    self.mixer.loudness(now.step as u64, gain * to, left);
                }
            }
            JINGLE if step.int(0) != 0 => {
                self.jingle = Some(at);
                if let Some(now) = self.music {
                    self.mixer.hold(now.step as u64, true);
                }
                self.start(at, since);
            }
            EFFECT | EFFECT_WITH | PLACED_EFFECT => {
                let gain = if step.kind == EFFECT { 1.0 } else { step.int(2) as f32 / 127.0 };
                let side = if step.kind == PLACED_EFFECT { step.int(3) as f32 / 127.0 } else { 0.0 };
                self.groups.insert(step.group, Heard { step: at, gain, side });
                self.start(at, since);
            }
            EFFECT_VOLUME | EFFECT_SIDE => {
                let Some(heard) = self.groups.get_mut(&step.group) else { return };
                let (from, to) = (step.int(0) as f32 / 127.0, step.int(1) as f32 / 127.0);
                let now = from + (to - from) * part;
                let key = heard.step as u64;
                if step.kind == EFFECT_VOLUME {
                    heard.gain = to;
                    self.mixer.loudness(key, now, 0.0);
                    self.mixer.loudness(key, to, left);
                } else {
                    heard.side = to;
                    self.mixer.side(key, now, 0.0);
                    self.mixer.side(key, to, left);
                }
            }
            PLACED_STOP => {
                if let Some(heard) = self.groups.remove(&step.group) {
                    self.mixer.stop(heard.step as u64, fade(0));
                }
            }
            GIVEN_CRY | CRY | PLACED_GIVEN_CRY | PLACED_CRY => self.start(at, since),
            _ => {}
        }
    }

    fn end(&mut self, at: usize) {
        let step = &self.steps[at];
        let fade = |place: usize| step.int(place).max(0) as f32 / SCREEN_RATE;
        let (out, rises, comes_back) = match step.kind {
            MUSIC_CHANGE if step.int(1) != 0 => (0.0, 0.0, true),
            MUSIC_OVER | MUSIC_OVER_LOADED => (fade(4), fade(5), step.int(3) == 0),
            MUSIC_LOADED if step.int(3) == 0 => (fade(2), 0.0, false),
            MUSIC_AFTER if step.int(4) == 0 => (fade(3), 0.0, false),
            _ => return,
        };
        if self.music.is_none_or(|now| now.step != at) {
            return;
        }
        self.stop_music(out);
        if matches!(self.steps[at].kind, MUSIC_LOADED | MUSIC_AFTER) {
            return;
        }
        if let Some(old) = self.under.pop().filter(|_| comes_back) {
            self.music = Some(old);
            let key = old.step as u64;
            self.mixer.hold(key, false);
            self.mixer.loudness(key, 0.0, 0.0);
            self.mixer.loudness(key, self.gain(old.step) * self.level, rises);
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn a_list_of_sounds_becomes_steps() {
        let film = [Step { start: 2, end: 2, group: 7, condition: 0, kind: MUSIC, data: numbers(&[9]) }];
        let cues = [(0, Cue::Music(5, 0, 0)), (3, Cue::Effect(8)), (6, Cue::StopEffect(8)), (7, Cue::StopEffect(1))];
        let steps = steps_of(&cues, &[Part { start: 10, end: 20, steps: &film, given: Given::default() }]);
        let found: Vec<(i32, u16, i32)> = steps.iter().map(|step| (step.start, step.kind, step.int(0))).collect();
        assert_eq!(found, [(0, MUSIC_CHANGE, 5), (3, EFFECT, 8), (6, PLACED_STOP, 0), (20, MUSIC_CHANGE, 5), (12, MUSIC, 9)]);
        assert_eq!(steps[1].group, steps[2].group);
    }
    use gen6_core::{Dump, Garc};

    /// With the dump: every sound that the cutscenes ask for is found and made, and the steps of all the cutscenes play in order.
    #[test]
    fn the_sounds_of_the_cutscenes_are_made() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let session = Session { dump: Some(Dump::open(&root).unwrap()), ..Session::default() };
        let garc = Garc::open(&session.dump.as_ref().unwrap().archive(162)).unwrap();
        let (mut made, mut bad) = (0, Vec::new());
        for file in 0..garc.file_count() {
            let sequence = gen6_choreography::parse_cutscene(&garc.first_file_decompressed(file).unwrap()).unwrap();
            let mut cutscene = crate::cutscene::Cutscene::default();
            cutscene.read(&sequence);
            let mut track = Soundtrack::default();
            track.read(cutscene.steps(), &cutscene.given, cutscene.length(), &session);
            track.finish();
            for (at, what) in &track.wanted {
                match track.ready.get(at) {
                    Some((Some(sound), _)) if sound.frames() > 0 => made += 1,
                    _ => bad.push((file, what.clone())),
                }
            }
            track.go_to(0);
            for frame in 1..=cutscene.length() {
                track.keep(true, false, 1.0 / 30.0);
                track.play(frame - 1, frame);
            }
            track.go_to(cutscene.length() / 2);
        }
        eprintln!("SOUNDS OF THE CUTSCENES: {made} made, not made: {bad:?}");
        assert!(bad.is_empty(), "{bad:?}");
    }
}
