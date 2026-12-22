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

//! The Music page: the musics and the jingles of the game. The user listens to them, exports them as WAV files, and replaces them by
//! a WAV or an MP3 file.
//!
//! A replaced music is a file `<name>.dspadpcm.bcstm` in the folder `sango/bgm` of the SD card, with the name of the file of the game:
//! the plugin plays it in place of the file of the game. Some sounds share their file: a change shows for all of them. The sound
//! effects are in the tab "Sound effects" (see `effects.rs`).

use crate::custom;
use crate::bcsar::{Archive, Kind, Place};
use crate::bcstm::{self, Music};
use crate::{ids, names, wav};
use gen6_core::SdCard;
use gen6_ui::history::{Step, Steps};
use gen6_ui::theme::color;
use gen6_ui::{egui, widget, Module, Session};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

/// The rate of the sound of the 3DS: an imported sound is brought to it.
const RATE: u32 = 32728;

/// A music or a jingle of the list.
#[derive(Clone, Debug)]
struct Entry {
    /// The English name: the name of the music, or "Jingle".
    name: String,
    /// The id of the sound: the group in the high 16 bits, the number in the group in the low 16 bits.
    id: u32,
    /// The file of the folder `sound`.
    file: String,
    /// How many sounds use the same file.
    shared: usize,
    /// True for a jingle.
    jingle: bool,
    /// The number of a music that the user added: see [`custom`].
    custom: Option<u16>,
    /// The loop of a music of X and Y, from the sound archive: the file has none.
    loop_frames: Option<(u32, u32)>,
}

impl Entry {
    /// The text of the list: the name, then the number between parentheses.
    fn title(&self) -> String {
        match self.custom {
            Some(_) => self.name.clone(),
            // A music that only X and Y have: its number is not known.
            None if self.id == 0 => self.name.clone(),
            None => format!("{} ({})", self.name, self.id & 0xFFFF),
        }
    }

    /// A name for a file: the name in lower case with letters and digits only, then the number.
    fn file_name(&self) -> String {
        let words: String = self.name.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
        format!("{}_{}", words.trim_matches('_'), self.id & 0xFFFF)
    }
}

/// The result of an import.
pub(crate) type Outcome = Result<String, String>;

/// A step of the history: the file of a music on the SD card, as it was. `None`: the card had no file.
struct Replaced {
    /// The place of the music in the list.
    index: usize,
    path: PathBuf,
    bytes: Option<Vec<u8>>,
}

/// The bytes of a file, or `None` when it is not there.
fn read_if_there(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

/// Writes a file with these bytes, or removes it.
pub(crate) fn put_file(path: &Path, bytes: Option<&[u8]>) -> Result<(), String> {
    let result = match bytes {
        Some(bytes) => path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| gen6_core::write_whole(path, bytes)),
        None => match std::fs::remove_file(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            other => other,
        },
    };
    result.map_err(|error| format!("{}: {error}", path.display()))
}

#[derive(Default)]
pub struct MusicPage {
    /// Undo and redo of the imports and the resets of the musics.
    steps: Steps<Replaced>,
    /// The file that the running import replaces.
    before: Option<Replaced>,
    /// The SD card of the steps.
    steps_card: Option<PathBuf>,
    /// The windows of the buttons Import and Reset.
    /// The format of Export: false for an MP3 file (the default), true for a WAV file.
    wav: bool,
    import_open: bool,
    reset_open: bool,
    /// The folder `sound` of the dump that the list was read from.
    folder: Option<PathBuf>,
    entries: Vec<Entry>,
    search: String,
    jingles: bool,
    /// True when the list shows the sound effects.
    effects_tab: bool,
    effects: crate::effects::Effects,
    selected: Option<usize>,
    /// The sound that is shown: its text and where it comes from.
    shown: Option<(usize, Result<Music, String>, bool)>,
    /// The flag that stops the sound that plays.
    playing: Option<Arc<AtomicBool>>,
    job: Option<Receiver<Outcome>>,
    /// The name that the user types: the text keeps its spaces while the field has the keyboard.
    name_typed: Option<(u16, String)>,
    /// The number of the music that the running import adds.
    adding: Option<u16>,
    /// The loop of an imported sound.
    loop_on: bool,
    loop_seconds: f32,
    status: Option<(bool, String)>,
}

/// The musics of the game of a dump (`folder` is the folder `sound`), each with the number that the scripts give to play it.
pub fn musics(folder: &Path) -> Vec<(u32, String)> {
    let mut found: Vec<(u32, String)> = read_entries(folder).unwrap_or_default().into_iter().filter(|e| !e.jingle && e.id != 0).map(|e| (e.id, e.name)).collect();
    found.sort_by_key(|m| m.0);
    found.dedup_by_key(|m| m.0);
    found
}

/// Reads the list of the musics and the jingles of the dump.
fn read_entries(folder: &Path) -> Result<Vec<Entry>, String> {
    let archive = Archive::parse(&std::fs::read(folder.join(gen6_core::game::Game::sound_archive())).map_err(|e| format!("{}: {e}", gen6_core::game::Game::sound_archive()))?)?;
    let x_y = gen6_core::game::Game::current().is_x_y();
    let places: &[(u16, u32)] = if x_y { ids::STREAMS_X_Y } else { &ids::STREAMS };
    let mut entries = Vec::new();
    for sound in archive.sounds.iter().filter(|s| s.kind == Kind::Stream) {
        let Place::External(file) = &sound.place else { continue };
        let id = places.iter().find(|(index, _)| *index as usize == sound.index).map(|&(_, id)| id);
        // X and Y have musics that the list of the ids does not have: they are listed by their names.
        let Some(id) = id.or(x_y.then_some(0)) else { continue };
        let jingle = if id == 0 { file.starts_with("me_") } else { id >> 16 == ids::GROUP_JINGLE };
        // The names of the list of the ids are the ones of the places of Omega Ruby and Alpha Sapphire.
        let name = if x_y {
            crate::xy::music_name(&sound.name)
        } else if jingle {
            "Jingle".to_string()
        } else {
            match names::MUSIC_NAMES.get((id & 0xFFFF) as usize) {
                Some(name) if !name.is_empty() => name.to_string(),
                _ => "Music".to_string(),
            }
        };
        entries.push(Entry { name, id, file: file.clone(), shared: 0, jingle, custom: None, loop_frames: sound.loop_frames });
    }
    // One row for each name: the sounds that share a file keep their own name, and the count tells it.
    let counts: Vec<usize> = entries.iter().map(|e| entries.iter().filter(|o| o.file == e.file).count()).collect();
    for (entry, count) in entries.iter_mut().zip(counts) {
        entry.shared = count;
    }
    Ok(entries)
}

pub(crate) fn play(music: &Music) -> Arc<AtomicBool> {
    let stop = Arc::new(AtomicBool::new(false));
    let (flag, rate, channels) = (stop.clone(), music.rate, music.channels.len().max(1) as u16);
    let mut samples = Vec::with_capacity(music.frames() * channels as usize);
    for i in 0..music.frames() {
        for channel in &music.channels {
            samples.push(channel[i]);
        }
    }
    std::thread::spawn(move || {
        let Ok((_stream, handle)) = rodio::OutputStream::try_default() else { return };
        let Ok(sink) = rodio::Sink::try_new(&handle) else { return };
        sink.append(rodio::buffer::SamplesBuffer::new(channels, rate, samples));
        while !sink.empty() && !flag.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        sink.stop();
        flag.store(true, Ordering::Relaxed);
    });
    stop
}

/// The sound as the game will play it: the file of the SD card, else the file of the game.
fn read_current(folder: &Path, sd: Option<&SdCard>, entry: &Entry) -> (Result<Music, String>, bool) {
    let file = entry.file.as_str();
    // X and Y: AAC files of the game, which the studio does not replace.
    if file.ends_with(".aac") {
        return (std::fs::read(folder.join(file)).map_err(|e| format!("{file}: {e}")).and_then(|bytes| crate::xy::read_music(&bytes, entry.loop_frames)), false);
    }
    if let Some(bytes) = sd.and_then(|sd| std::fs::read(sd.bgm_folder().join(file)).ok()) {
        if let Ok(music) = bcstm::decode(&bytes) {
            return (Ok(music), true);
        }
    }
    let result = std::fs::read(folder.join(file)).map_err(|e| format!("{file}: {e}")).and_then(|bytes| bcstm::decode(&bytes));
    (result, false)
}

impl MusicPage {
    fn load(&mut self, folder: &Path) {
        self.folder = Some(folder.to_path_buf());
        self.selected = None;
        self.shown = None;
        match read_entries(folder) {
            Ok(entries) => self.entries = entries,
            Err(message) => {
                self.entries.clear();
                self.status = Some((false, message));
            }
        }
    }

    fn stop(&mut self) {
        if let Some(flag) = self.playing.take() {
            flag.store(true, Ordering::Relaxed);
        }
    }

    fn is_playing(&self) -> bool {
        self.playing.as_ref().is_some_and(|flag| !flag.load(Ordering::Relaxed))
    }

    /// Puts the musics of the user after the ones of the game in the list.
    fn read_custom(&mut self, sd: &SdCard) {
        let chosen = self.selected.and_then(|i| self.entries.get(i)).and_then(|e| e.custom);
        self.entries.retain(|e| e.custom.is_none());
        // X and Y have no music of the user.
        let custom = if gen6_core::game::Game::current().is_x_y() { Vec::new() } else { custom::list(sd) };
        for music in custom {
            self.entries.push(Entry { name: music.name, id: custom::id(music.number), file: custom::file(music.number), shared: 1, jingle: false, custom: Some(music.number), loop_frames: None });
        }
        if let Some(number) = chosen {
            self.selected = self.entries.iter().position(|e| e.custom == Some(number));
        }
        if self.selected.is_some_and(|i| i >= self.entries.len()) {
            self.selected = None;
        }
    }

    /// Adds a music of the user from a sound file: it loops from its start, unless the file has its own loop.
    fn start_add(&mut self, path: PathBuf, sd: &SdCard) {
        let Some(folder) = self.folder.clone() else { return };
        let number = custom::free_number(sd);
        let name = path.file_stem().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let sd = sd.clone();
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            let outcome = (|| -> Outcome {
                let template = std::fs::read(folder.join(custom::TEMPLATE)).map_err(|e| format!("{}: {e}", custom::TEMPLATE))?;
                let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                let imported = wav::read(&bytes)?;
                let start = imported.loop_start.map_or(0, |s| (s as u64 * RATE as u64 / imported.rate.max(1) as u64) as u32);
                let music = wav::resample(&bcstm::with_channels(&imported, bcstm::channel_count(&template)?), RATE);
                let encoded = bcstm::encode(&template, &Music { loop_start: Some(start), ..music })?;
                custom::add(&sd, number, &name, &encoded)?;
                Ok("The music is added. Choose it for a map in the page Map Data.".to_string())
            })();
            let _ = sender.send(outcome);
        });
        self.adding = Some(number);
        self.job = Some(receiver);
        self.status = None;
    }

    fn delete(&mut self, number: u16, sd: &SdCard) {
        self.stop();
        self.selected = None;
        self.shown = None;
        // The steps have the places of the musics in the list.
        self.steps.clear();
        let done = custom::remove(sd, number);
        self.read_custom(sd);
        self.status = Some(match done {
            Ok(()) => (true, "The music is deleted. A map that had it is now silent: choose another one in the page Map Data.".to_string()),
            Err(message) => (false, message),
        });
    }

    /// The button that adds a music, when no music is chosen.
    fn new_button(&mut self, ui: &mut egui::Ui, sd: &SdCard) {
        let clicks = widget::action_bar(ui, widget::ActionBar { new: Some(("+ New music", self.job.is_none())), ..Default::default() });
        if clicks.new {
            self.choose_new(sd);
        }
    }

    fn choose_new(&mut self, sd: &SdCard) {
        if let Some(path) = gen6_ui::dialog::FileDialog::new().add_filter("Sound", &["wav", "mp3"]).pick_file() {
            self.start_add(path, sd);
        }
    }

    /// Reads the sound of an entry, and sets the loop of an import from it.
    fn select(&mut self, index: usize, sd: Option<&SdCard>) {
        self.stop();
        self.selected = Some(index);
        let Some(folder) = self.folder.clone() else { return };
        let (music, from_card) = read_current(&folder, sd, &self.entries[index]);
        if let Ok(music) = &music {
            self.loop_on = music.loop_start.is_some();
            self.loop_seconds = music.loop_start.map_or(0.0, |s| s as f32 / music.rate.max(1) as f32);
        }
        self.shown = Some((index, music, from_card));
        self.status = None;
    }

    /// Starts the import of a file in a thread: reads it, brings it to the layout of the stream, and writes it on the SD card.
    fn start_import(&mut self, path: PathBuf, sd: &SdCard) {
        let Some(index) = self.selected else { return };
        let Some(folder) = self.folder.clone() else { return };
        let file = self.entries[index].file.clone();
        let target = sd.bgm_folder().join(&file);
        // A music of the user has no file in the game: it takes the layout of the file that the game plays for it.
        let layout = if self.entries[index].custom.is_some() { custom::TEMPLATE.to_string() } else { file.clone() };
        let (loop_on, loop_seconds) = (self.loop_on, self.loop_seconds);
        // Without the old bytes, the import still runs: it has no step in the history.
        self.before = read_if_there(&target).ok().map(|bytes| Replaced { index, path: target.clone(), bytes });
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            let outcome = (|| -> Outcome {
                let template = std::fs::read(folder.join(&layout)).map_err(|e| format!("{layout}: {e}"))?;
                let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                let imported = wav::read(&bytes)?;
                let from_file = imported.loop_start;
                let music = wav::resample(&bcstm::with_channels(&imported, bcstm::channel_count(&template)?), RATE);
                // The loop of the file wins when the file has one; else the choice of the page.
                let start = from_file.map(|s| (s as u64 * RATE as u64 / imported.rate.max(1) as u64) as u32).or_else(|| loop_on.then(|| (loop_seconds * RATE as f32) as u32));
                let music = Music { loop_start: start, ..music };
                let encoded = bcstm::encode(&template, &music)?;
                if let Some(parent) = target.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
                }
                gen6_core::write_whole(&target, &encoded).map_err(|e| format!("{}: {e}", target.display()))?;
                Ok(format!("{file} was replaced ({:.1} s, {} channel(s)). The game plays it the next time this music starts.", music.seconds(), music.channels.len()))
            })();
            let _ = sender.send(outcome);
        });
        self.job = Some(receiver);
        self.status = None;
    }

    fn export(&mut self, index: usize, mp3: bool) {
        let Some((_, Ok(music), _)) = &self.shown else { return };
        let name = self.entries[index].file_name();
        let (extension, label) = if mp3 { ("mp3", "MP3 sound") } else { ("wav", "WAV sound") };
        let Some(path) = gen6_ui::dialog::FileDialog::new().add_filter(label, &[extension]).set_file_name(format!("{name}.{extension}")).save_file() else { return };
        let bytes = if mp3 { crate::mp3::write_mp3(music) } else { Ok(wav::write_wav(music)) };
        self.status = Some(match bytes.and_then(|bytes| std::fs::write(&path, bytes).map_err(|e| e.to_string())) {
            Ok(()) => (true, format!("Exported to {}.", path.display())),
            Err(error) => (false, format!("{}: {error}", path.display())),
        });
    }

    fn reset(&mut self, index: usize, sd: &SdCard) {
        let file = self.entries[index].file.clone();
        let path = sd.bgm_folder().join(&file);
        let before = read_if_there(&path).ok().flatten();
        self.status = Some(match std::fs::remove_file(&path) {
            Ok(()) => {
                if let Some(bytes) = before {
                    self.steps.done(Replaced { index, path, bytes: Some(bytes) });
                }
                (true, "The music of the game is back. It plays the next time this music starts.".to_string())
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (true, "The music of the game was already there.".to_string()),
            Err(error) => (false, error.to_string()),
        });
        self.select(index, Some(sd));
    }

    /// Undo or redo of an import or of a reset: the file of the SD card goes back, and its music is shown.
    fn step(&mut self, step: Step, sd: &SdCard) {
        self.stop();
        let mut shown = None;
        let done = self.steps.apply(step, |kept| {
            let replaced = Replaced { index: kept.index, path: kept.path.clone(), bytes: read_if_there(&kept.path)? };
            put_file(&kept.path, kept.bytes.as_deref())?;
            shown = Some(kept.index);
            Ok(replaced)
        });
        match done {
            Some(Ok(())) => {
                if let Some(index) = shown.filter(|&index| index < self.entries.len()) {
                    self.jingles = self.entries[index].jingle;
                    self.select(index, Some(sd));
                    let way = if step == Step::Undo { "Undone" } else { "Done again" };
                    self.status = Some((true, format!("{way}: {}.", self.entries[index].file)));
                }
            }
            Some(Err(message)) => self.status = Some((false, message)),
            None => {}
        }
    }

    fn list(&mut self, ui: &mut egui::Ui, sd: Option<&SdCard>) {
        ui.horizontal(|ui| {
            if ui.selectable_label(!self.effects_tab && !self.jingles, "Musics").clicked() {
                (self.effects_tab, self.jingles) = (false, false);
            }
            if ui.selectable_label(!self.effects_tab && self.jingles, "Jingles").clicked() {
                (self.effects_tab, self.jingles) = (false, true);
                self.stop();
            }
            if ui.selectable_label(self.effects_tab, "Sound effects").clicked() {
                self.effects_tab = true;
                self.stop();
            }
        });
        ui.add_space(4.0);
        if self.effects_tab {
            if let Some(sd) = sd {
                self.effects.list(ui, sd);
            }
            return;
        }
        ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Search").desired_width(220.0));
        ui.add_space(4.0);
        let needle = self.search.to_lowercase();
        let mut rows: Vec<usize> = (0..self.entries.len()).filter(|&i| self.entries[i].jingle == self.jingles && (needle.is_empty() || self.entries[i].title().to_lowercase().contains(&needle))).collect();
        // The musics of the user come first.
        rows.sort_by_key(|&i| self.entries[i].custom.is_none());
        let mut chosen = None;
        egui::ScrollArea::vertical().id_salt("music_list").max_height(560.0).auto_shrink([false, true]).show_rows(ui, 24.0, rows.len(), |ui, range| {
            for &i in &rows[range] {
                let on_card = sd.is_some_and(|sd| sd.bgm_folder().join(&self.entries[i].file).exists());
                let text = self.entries[i].title();
                ui.horizontal(|ui| {
                    if ui.selectable_label(self.selected == Some(i), text).clicked() {
                        chosen = Some(i);
                    }
                    if self.entries[i].custom.is_some() {
                        widget::badge(ui, "Yours", color::ACCENT);
                    } else if on_card {
                        widget::badge(ui, "Replaced", color::TEAL);
                    }
                });
            }
        });
        if let Some(i) = chosen {
            self.select(i, sd);
        }
    }

    fn detail(&mut self, ui: &mut egui::Ui, sd: &SdCard) {
        let Some(index) = self.selected else {
            if !self.effects_tab && !self.jingles && !gen6_core::game::Game::current().is_x_y() {
                self.new_button(ui, sd);
            }
            ui.label(widget::hint("Choose a music in the list."));
            if self.job.is_some() {
                ui.spinner();
            }
            if let Some((ok, message)) = &self.status {
                ui.label(egui::RichText::new(message).color(if *ok { color::GREEN } else { color::ROSE }));
            }
            return;
        };
        let entry = self.entries[index].clone();
        let busy = self.job.is_some();
        widget::card(ui, |ui| {
            ui.label(widget::title(&entry.title()));
            match entry.custom {
                Some(number) => {
                    ui.horizontal(|ui| {
                        ui.label("Name");
                        let mut name = match &self.name_typed {
                            Some((typed, text)) if *typed == number => text.clone(),
                            _ => entry.name.clone(),
                        };
                        let field = ui.add(egui::TextEdit::singleline(&mut name).id_salt("music_name").desired_width(260.0));
                        if field.changed() {
                            match custom::rename(sd, number, &name) {
                                Ok(()) => self.read_custom(sd),
                                Err(message) => self.status = Some((false, message)),
                            }
                        }
                        self.name_typed = (field.has_focus() || field.changed()).then_some((number, name));
                    });
                }
                None => {
                    ui.label(widget::hint(&format!("File: {}{}", entry.file, if entry.shared > 1 { format!(" (used by {} sounds: a change shows for all of them)", entry.shared) } else { String::new() })));
                }
            }
            match &self.shown {
                Some((i, Ok(music), from_card)) if *i == index => {
                    ui.horizontal(|ui| {
                        ui.label(format!("{:.1} s, {} Hz, {}", music.seconds(), music.rate, if music.channels.len() == 1 { "mono" } else { "stereo" }));
                        match music.loop_start {
                            Some(start) => widget::badge(ui, &format!("Loop from {:.1} s", start as f32 / music.rate.max(1) as f32), color::ACCENT),
                            None => widget::badge(ui, "No loop", color::amber()),
                        }
                        if *from_card {
                            widget::badge(ui, "From the SD card", color::TEAL);
                        }
                    });
                }
                Some((i, Err(message), _)) if *i == index => {
                    ui.label(egui::RichText::new(message).color(color::ROSE));
                }
                _ => {
                    ui.label(widget::hint("Reading…"));
                }
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if self.is_playing() {
                    if widget::button(ui, "Stop") {
                        self.stop();
                    }
                } else if widget::button_styled(ui, egui::RichText::new("Play").color(color::WHITE), Some(color::ACCENT)) {
                    if let Some((_, Ok(music), _)) = &self.shown {
                        self.playing = Some(play(music));
                    }
                }
                ui.separator();
                let replaced = entry.custom.is_none() && sd.bgm_folder().join(&entry.file).exists();
                // The file is written at once by an import: there is no Save.
                // The studio writes no AAC file: the musics of X and Y are only played and exported.
                let x_y = gen6_core::game::Game::current().is_x_y();
                let clicks = widget::action_bar(ui, widget::ActionBar {
                    new: (!entry.jingle && !x_y).then_some(("+ New music", !busy)),
                    delete: entry.custom.map(|_| !busy),
                    export: Some(true),
                    import: (!x_y).then_some(!busy),
                    reset: (entry.custom.is_none() && !x_y).then_some(replaced && !busy),
                    ..Default::default()
                });
                if clicks.new {
                    self.choose_new(sd);
                }
                if let Some(number) = entry.custom.filter(|_| clicks.delete) {
                    self.delete(number, sd);
                }
                if clicks.export {
                    self.export(index, !self.wav);
                }
                let formats = gen6_ui::menu::ComboBox::from_id_salt("music_format").width(52.0).selected_text(if self.wav { "WAV" } else { "MP3" }).show_ui(ui, |ui| {
                    gen6_ui::widget::menu_value(ui, &mut self.wav, false, "MP3");
                    gen6_ui::widget::menu_value(ui, &mut self.wav, true, "WAV");
                });
                gen6_ui::focus::combo_arrows(ui, &formats.response, &mut self.wav, &[false, true]);
                formats.response.on_hover_text("The format of the file that Export writes.");
                self.import_open |= clicks.import;
                self.reset_open |= clicks.reset;
                if let Some(step) = self.steps.asked(ui, !busy) {
                    self.step(step, sd);
                }
                if entry.custom.is_some() {
                    widget::badge(ui, "Yours", color::ACCENT);
                } else if replaced {
                    widget::badge(ui, "From the SD card", color::TEAL);
                } else {
                    widget::badge(ui, "From the romfs", color::GREEN);
                }
            });
            if gen6_core::game::Game::current().is_x_y() {
                ui.label(widget::hint("The musics of X and Y are AAC files: the studio plays and exports them, and does not replace them yet."));
            }
            let ctx = ui.ctx().clone();
            if self.import_open {
                let (mut open, mut choose, mut close) = (true, false, false);
                egui::Window::new("Import").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).open(&mut open).show(&ctx, |ui| {
                    ui.set_max_width(460.0);
                    let zone = ui.horizontal(|ui| {
                        ui.checkbox(&mut self.loop_on, "Loop from");
                        ui.add_enabled(self.loop_on, egui::DragValue::new(&mut self.loop_seconds).speed(0.1).range(0.0..=3600.0).suffix(" s"));
                    })
                    .response;
                    widget::zone_hint(ui, &zone, "A WAV file with its own loop keeps it.");
                    ui.horizontal(|ui| {
                        choose = widget::button_styled(ui, egui::RichText::new("Choose a file").color(color::WHITE), Some(color::ACCENT));
                        close = widget::button(ui, "Cancel");
                    });
                });
                if choose {
                    if let Some(path) = gen6_ui::dialog::FileDialog::new().add_filter("Sound", &["wav", "mp3"]).pick_file() {
                        self.start_import(path, sd);
                    }
                }
                if choose || close || !open {
                    self.import_open = false;
                }
            }
            if widget::reset_window(&ctx, &mut self.reset_open, &format!("The music {}", entry.file), &mut []) {
                self.reset(index, sd);
            }
            if busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(widget::hint("Making the file. This can take some seconds."));
                });
            }
            if let Some((ok, message)) = &self.status {
                ui.label(egui::RichText::new(message).color(if *ok { color::GREEN } else { color::ROSE }).size(13.5));
            }
        });
    }
}

impl Module for MusicPage {
    fn title(&self) -> &str {
        "Music"
    }

    fn icon(&self) -> &str {
        "🎵"
    }

    /// A link of another page: the sound effect with this id.
    fn show_entry(&mut self, entry: usize) {
        if let Ok(id) = u32::try_from(entry) {
            self.effects_tab = true;
            self.effects.want(id);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        widget::set_page_focus(ui.ctx(), session.focus_page);
        widget::update_navigation(ui);
        ui.add_space(8.0);
        ui.heading("Music");
        ui.add_space(8.0);
        if let Some(message) = session.missing() {
            widget::missing_card(ui, message);
            return;
        }
        let session: &Session = session;
        let (Some(sd), Some(dump)) = (session.sd.as_ref(), session.dump.as_ref()) else { return };
        let folder = dump.root().join("sound");
        if self.folder.as_deref() != Some(folder.as_path()) {
            self.load(&folder);
        }
        if self.effects_tab {
            self.effects.load(&folder, sd);
        }
        if self.job.is_none() {
            self.read_custom(sd);
        }
        // The steps are for the files of one SD card.
        let card = sd.bgm_folder();
        if self.steps_card.as_ref() != Some(&card) {
            self.steps_card = Some(card);
            self.steps.clear();
            self.effects.forget_steps();
        }
        // The result of an import.
        if let Some(receiver) = &self.job {
            match receiver.try_recv() {
                Ok(outcome) => {
                    self.job = None;
                    if let Some(before) = self.before.take().filter(|_| outcome.is_ok()) {
                        self.steps.done(before);
                    }
                    let status = match outcome {
                        Ok(message) => (true, message),
                        Err(message) => (false, message),
                    };
                    if let Some(number) = self.adding.take() {
                        self.read_custom(sd);
                        self.selected = self.entries.iter().position(|e| e.custom == Some(number)).or(self.selected);
                        self.jingles = false;
                    }
                    if let Some(index) = self.selected {
                        // Reading the sound again clears the message: the result is put back after it.
                        self.select(index, Some(sd));
                    }
                    self.status = Some(status);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ui.ctx().request_repaint_after(std::time::Duration::from_millis(200)),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.job = None,
            }
        }
        if self.entries.is_empty() {
            if let Some((_, message)) = &self.status {
                ui.label(egui::RichText::new(message).color(color::ROSE));
            } else {
                ui.label(widget::hint("The folder sound of the dump has no sound archive."));
            }
            return;
        }
        ui.columns(2, |columns| {
            self.list(&mut columns[0], Some(sd));
            egui::ScrollArea::vertical().id_salt("music_detail").auto_shrink([false, false]).show(&mut columns[1], |ui| {
                if self.effects_tab {
                    self.effects.detail(ui, sd);
                } else {
                    self.detail(ui, sd);
                }
            });
        });
        if self.is_playing() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// With the dump of the game (`GEN6_DUMP`): the page lists the musics with their numbers, draws, imports a WAV file in a stream, and
    /// puts the music of the game back.
    #[test]
    fn the_page_lists_the_musics_and_imports_a_wav_file() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        // X and Y: see `the_musics_of_x_and_y_are_listed_and_read`.
        if gen6_core::Dump::open(&root).is_ok() && gen6_core::game::Game::current().is_x_y() {
            return;
        }
        let folder = std::env::temp_dir().join(format!("gen6_music_page_{}", std::process::id()));
        std::fs::create_dir_all(folder.join("sdmc")).unwrap();
        let sd = SdCard::open(folder.join("sdmc").to_str().unwrap()).unwrap();

        let mut page = MusicPage::default();
        page.load(&Path::new(&root).join("sound"));
        let theme = page.entries.iter().position(|e| e.title() == "Evolution (1)").expect("the evolution music is listed with its name and its number");
        assert!(page.entries.iter().any(|e| e.jingle));

        page.select(theme, Some(&sd));
        assert!(matches!(&page.shown, Some((_, Ok(_), false))));
        let ctx = egui::Context::default();
        let mut input = egui::RawInput::default();
        input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0)));
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                page.list(ui, Some(&sd));
                page.detail(ui, &sd);
            });
        });

        // A WAV file of 2 seconds (a tone, one channel) replaces the stream and keeps the layout of the game file.
        let tone = Music { rate: 22050, channels: vec![(0..44100).map(|i| ((i as f32 * 0.05).sin() * 9000.0) as i16).collect()], loop_start: None };
        let wav_path = folder.join("tone.wav");
        std::fs::write(&wav_path, wav::write_wav(&tone)).unwrap();
        page.loop_on = true;
        page.loop_seconds = 0.5;
        page.start_import(wav_path, &sd);
        let receiver = page.job.take().unwrap();
        let message = receiver.recv_timeout(std::time::Duration::from_secs(60)).unwrap().unwrap();
        assert!(message.contains("was replaced"), "{message}");
        let written = std::fs::read(sd.bgm_folder().join(&page.entries[theme].file)).unwrap();
        let music = bcstm::decode(&written).unwrap();
        assert_eq!(music.rate, RATE);
        assert_eq!(music.channels.len(), 2, "the stream keeps the channels of the game file");
        assert!((music.seconds() - 2.0).abs() < 0.05);
        assert_eq!(music.loop_start, Some(14 * (0.5 * RATE as f32 / 14.0) as u32));
        // The file is the same kind of file as the one of the game.
        let original = std::fs::read(Path::new(&root).join("sound").join(&page.entries[theme].file)).unwrap();
        assert_eq!(&written[..4], &original[..4]);
        assert_eq!(bcstm::channel_count(&written).unwrap(), bcstm::channel_count(&original).unwrap());

        // The import is a step: undo removes the file of the card, redo writes it again.
        let before = page.before.take().unwrap();
        page.steps.done(before);
        let target = sd.bgm_folder().join(&page.entries[theme].file);
        page.step(Step::Undo, &sd);
        assert!(!target.exists());
        page.step(Step::Redo, &sd);
        assert_eq!(std::fs::read(&target).unwrap(), written);

        page.reset(theme, &sd);
        assert!(!sd.bgm_folder().join(&page.entries[theme].file).exists());
        page.step(Step::Undo, &sd);
        assert_eq!(std::fs::read(&target).unwrap(), written, "the undo of the reset");
        // A music of the user: added from the same file, listed, then deleted.
        page.start_add(folder.join("tone.wav"), &sd);
        page.job.take().unwrap().recv_timeout(std::time::Duration::from_secs(60)).unwrap().unwrap();
        page.read_custom(&sd);
        let added = page.entries.iter().position(|e| e.custom == Some(1)).unwrap();
        assert_eq!(page.entries[added].title(), "tone");
        page.select(added, Some(&sd));
        let Some((_, Ok(music), true)) = &page.shown else { panic!("the sound of the added music is read") };
        assert_eq!(music.loop_start, Some(0));
        // With the keys only: Tab goes to the name, and what is typed renames the music.
        let renamed = (0..40).any(|_| {
            let tab = egui::Event::Key { key: egui::Key::Tab, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
            for events in [vec![tab], vec![egui::Event::Text("x".to_string())]] {
                let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0))), events, ..Default::default() };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| page.detail(ui, &sd));
                });
            }
            custom::list(&sd)[0].name.contains('x')
        });
        assert!(renamed, "the name is reached with Tab");

        page.delete(1, &sd);
        assert!(page.entries.iter().all(|e| e.custom.is_none()));
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// With a dump of X or Y: the musics are listed with their names, and a music is read with its loop.
    #[test]
    fn the_musics_of_x_and_y_are_listed_and_read() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        gen6_core::Dump::open(&root).unwrap();
        if !gen6_core::game::Game::current().is_x_y() {
            return;
        }
        let folder = Path::new(&root).join("sound");
        let entries = read_entries(&folder).unwrap();
        assert_eq!(entries.len(), 225);
        assert!(entries.iter().all(|e| !e.name.is_empty() && e.file.ends_with(".aac")));
        let town = entries.iter().find(|e| e.title() == "Town 01 (5)").expect("the music of the first town has its number");
        let (music, from_card) = read_current(&folder, None, town);
        let music = music.unwrap();
        assert!(!from_card && music.seconds() > 10.0 && music.loop_start.is_some(), "{} s", music.seconds());
        for entry in &entries {
            assert!(folder.join(&entry.file).is_file(), "{}", entry.file);
        }
    }
}
