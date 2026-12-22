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

//! The editor of a cry, in place of the cards of the page while it is open. It has two parts:
//!
//! - the sound: cut, reverse, pitch, volume, fades, and the cry of another species to start from or to mix in,
//! - the sequence of each kind of cry: how the game plays the sound.
//!
//! The changes always start from the sound that the editor opened with, so they do not add up.

use super::{new_species, play, CryTab};
use gen6_core::SdCard;
use gen6_cry::edit::{self, Edit, Mix};
use gen6_cry::sequence::{Sequence, Settings};
use gen6_cry::table::{self, KINDS};
use gen6_cry::{archive, Sound};
use gen6_ui::theme::color;
use gen6_ui::{egui, widget, Session};

/// The size of the biggest sequence of the game, in bytes: the studio does not make a bigger one.
const MAX_SEQUENCE_BYTES: usize = 544;

pub(super) struct Editor {
    species: usize,
    form: usize,
    /// The file of the wave archive.
    file: u32,
    /// The wave archive that the changes start from, and its sound.
    start: Vec<u8>,
    source: Sound,
    edit: Edit,
    /// The other cry: its species and form.
    other: (usize, usize),
    mixed: bool,
    mix: Mix,
    /// The kind of cry whose sequence is shown.
    kind: usize,
    /// The settings of the sequences that were shown, by the number of their file.
    settings: std::collections::HashMap<u32, Settings>,
}

/// One line of a number with its name.
fn number<T: egui::emath::Numeric>(ui: &mut egui::Ui, name: &str, help: &str, value: &mut T, min: f64, max: f64) -> bool {
    ui.label(name).on_hover_text(help);
    // An id of its own: in a grid, two number fields would else get the same one, and the keys would turn in a circle.
    let changed = ui.push_id(name, |ui| widget::spin(ui, value, min, max)).inner;
    ui.end_row();
    changed
}

impl CryTab {
    /// The files of the sequences of the four kinds of cry of a species of the game.
    pub(super) fn sequences(species: usize, form: usize) -> Vec<u32> {
        if new_species(species).is_some() {
            return Vec::new();
        }
        let mut found = Vec::new();
        for voice in (0..KINDS.len()).filter_map(|kind| table::voice(species, form, kind)) {
            if !found.contains(&voice.sequence) {
                found.push(voice.sequence);
            }
        }
        found
    }

    /// The sound of the wave archive of a species and a form, as the user sees it.
    fn sound_of(&mut self, sd: Option<&SdCard>, species: usize, form: usize, kind: usize) -> Option<Sound> {
        let (_, voice) = *Self::kinds(species, form).first()?;
        let wave = table::voice(species, form, kind).map_or(voice.wave, |voice| voice.wave);
        archive::read_archive(&self.current(sd, wave)?).ok()
    }

    /// Plays a kind of cry as its sequence asks.
    pub(super) fn play_kind(&mut self, sd: Option<&SdCard>, species: usize, form: usize, kind: usize) {
        if let Some(flag) = &self.playing {
            flag.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        let Some(sound) = self.sound_of(sd, species, form, kind) else {
            self.status = Some((false, "No sound.".into()));
            return;
        };
        let sequence = table::voice(species, form, kind).and_then(|voice| self.current(sd, voice.sequence));
        match sequence.and_then(|bytes| Sequence::read(&bytes).ok()) {
            Some(sequence) => self.playing = Some(play(&sequence.render(&sound))),
            None => self.status = Some((false, "The sequence of this cry cannot be read.".into())),
        }
    }

    pub(super) fn open_editor(&mut self, sd: Option<&SdCard>, species: usize, form: usize, file: u32) {
        let Some(start) = self.current(sd, file) else { return };
        let Ok(source) = archive::read_archive(&start) else { return };
        self.status = None;
        self.editor = Some(Editor {
            species,
            form,
            file,
            start,
            source,
            edit: Edit::default(),
            other: (1, 0),
            mixed: false,
            mix: Mix::default(),
            kind: self.kind,
            settings: Default::default(),
        });
    }

    /// True when the editor of this species and form is open. The editor of another one closes.
    pub(crate) fn editing(&mut self, species: usize, form: usize) -> bool {
        if self.editor.as_ref().is_some_and(|editor| (editor.species, editor.form) != (species, form)) {
            self.editor = None;
        }
        self.editor.is_some()
    }

    /// Makes the wave archive from the sound of the start and the changes.
    fn rebuild(&mut self, sd: Option<&SdCard>, editor: &Editor) {
        let other = editor.mixed.then(|| self.sound_of(sd, editor.other.0, editor.other.1, 0)).flatten();
        if other.is_none() && editor.edit == Edit::default() {
            // No change: the file of the start comes back.
            let of_game = self.garc.as_ref().and_then(|garc| garc.first_file(editor.file as usize)).is_some_and(|bytes| bytes == editor.start.as_slice());
            if of_game {
                self.reset(sd, editor.file);
            } else {
                self.pending.insert(editor.file, editor.start.clone());
            }
            self.status = None;
            return;
        }
        let made = edit::apply(&editor.source, &editor.edit, other.as_ref().map(|sound| (sound, &editor.mix)));
        let built = archive::build_archive(&made);
        self.status = if made.samples.len() < 100 {
            Some((false, "This sound is too short: it is not kept.".into()))
        } else if built.len() > gen6_cry::MAX_ARCHIVE_BYTES {
            Some((false, format!("This sound lasts {:.1} seconds: a cry must last {} seconds at most. It is not kept.", made.seconds(), gen6_cry::MAX_SECONDS)))
        } else {
            self.pending.insert(editor.file, built);
            Some((true, format!("The cry lasts {:.2} seconds now.", made.seconds())))
        };
    }

    /// Writes the sequence of a file with these settings.
    fn set_sequence(&mut self, sd: Option<&SdCard>, file: u32, settings: &Settings, length: f32) {
        let Some(original) = self.garc.as_ref().and_then(|garc| garc.first_file(file as usize)).map(|bytes| bytes.to_vec()) else { return };
        let Ok(sequence) = Sequence::read(&original) else { return };
        let made = settings.apply(&sequence, length).write();
        if made == original {
            self.reset(sd, file);
            self.status = None;
        } else if made.len() > MAX_SEQUENCE_BYTES.max(original.len()) {
            self.status = Some((false, "The sequence of this cry has no room for one more setting.".into()));
        } else {
            self.pending.insert(file, made);
            self.status = None;
        }
    }

    /// Draws the editor.
    pub(crate) fn editor_ui(&mut self, ui: &mut egui::Ui, session: &Session) {
        let sd = session.sd.as_ref();
        // The editor leaves the card while it is drawn: it asks the card for files.
        let Some(mut editor) = self.editor.take() else { return };
        let mut close = false;
        let sound = self.current(sd, editor.file).and_then(|bytes| archive::read_archive(&bytes).ok());
        ui.horizontal(|ui| {
            if widget::button(ui, "Done") {
                close = true;
            }
            let seconds = sound.as_ref().map_or(0.0, Sound::seconds);
            if widget::button(ui, format!("Play {seconds:.2} s")) {
                if let Some(sound) = &sound {
                    self.playing = Some(play(sound));
                }
            }
            if let Some((ok, message)) = &self.status {
                ui.label(egui::RichText::new(message).color(if *ok { color::GREEN } else { color::ROSE }));
            }
        });
        ui.add_space(6.0);
        let sequences = Self::sequences(editor.species, editor.form);
        let mut sound_changed = false;
        widget::card_columns(ui, "cry_editor", 260.0, 380.0, 3, |ui, column| match column {
            0 => widget::card(ui, |ui| {
                ui.label(widget::title("Sound"));
                egui::Grid::new("cry_sound").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                    let edit = &mut editor.edit;
                    sound_changed |= number(ui, "Cut the start (ms)", "Removes the start of the sound.", &mut edit.cut_start, 0.0, 3000.0);
                    sound_changed |= number(ui, "Cut the end (ms)", "Removes the end of the sound.", &mut edit.cut_end, 0.0, 3000.0);
                    sound_changed |= number(ui, "Pitch (semitones)", "Higher or lower. A lower sound lasts longer.", &mut edit.pitch, -12.0, 12.0);
                    sound_changed |= number(ui, "Volume (%)", "100 keeps the volume.", &mut edit.volume, 0.0, 400.0);
                    sound_changed |= number(ui, "Fade in (ms)", "The sound comes from silence.", &mut edit.fade_in, 0.0, 2000.0);
                    sound_changed |= number(ui, "Fade out (ms)", "The sound goes to silence.", &mut edit.fade_out, 0.0, 2000.0);
                });
                sound_changed |= widget::checkbox(ui, &mut editor.edit.normalize, "Normalize").on_hover_text("Makes the loudest moment as loud as it can be, before the volume.").changed();
                sound_changed |= widget::checkbox(ui, &mut editor.edit.reverse, "Reverse").on_hover_text("Plays the sound backwards.").changed();
            }),
            1 => widget::card(ui, |ui| {
                ui.label(widget::title("Another cry"));
                sound_changed |= gen6_species_base::pokemon_menu(ui, "cry_other", &mut editor.other, 200.0, false) && editor.mixed;
                if widget::button_response(ui, "Start from it", None).0.on_hover_text("Its sound takes the place of this one; the changes apply to it.").clicked() {
                    match self.sound_of(sd, editor.other.0, editor.other.1, 0) {
                        Some(other) => {
                            editor.start = archive::build_archive(&other);
                            editor.source = other;
                            sound_changed = true;
                        }
                        None => self.status = Some((false, "The game has no cry for this species.".into())),
                    }
                }
                sound_changed |= widget::checkbox(ui, &mut editor.mixed, "Mix it in").on_hover_text("Plays the two cries at the same time, as one sound.").changed();
                ui.add_enabled_ui(editor.mixed, |ui| {
                    egui::Grid::new("cry_mix").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                        let mix = &mut editor.mix;
                        sound_changed |= number(ui, "It starts after (ms)", "The delay of the other cry.", &mut mix.delay, 0.0, 2000.0);
                        sound_changed |= number(ui, "This cry (%)", "The volume of this cry in the mix.", &mut mix.first, 0.0, 200.0);
                        sound_changed |= number(ui, "Other cry (%)", "The volume of the other cry in the mix.", &mut mix.second, 0.0, 200.0);
                    });
                });
            }),
            _ => widget::card(ui, |ui| {
                ui.label(widget::title("In the game"));
                if sequences.is_empty() {
                    ui.label(widget::hint("A species added by a pack is played like Bulbasaur: it has no settings of its own."));
                    return;
                }
                ui.horizontal_wrapped(|ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    for (kind, name) in KINDS.iter().enumerate() {
                        if table::voice(editor.species, editor.form, kind).is_some() && widget::tab_button(ui, name, editor.kind == kind, false).clicked() {
                            editor.kind = kind;
                        }
                    }
                });
                let Some(voice) = table::voice(editor.species, editor.form, editor.kind) else { return };
                let file = voice.sequence;
                if file == 0 {
                    ui.label(widget::hint("The species added by packs are played with this sequence too."));
                }
                let original = self.garc.as_ref().and_then(|garc| garc.first_file(file as usize)).and_then(|bytes| Sequence::read(bytes).ok());
                let current = self.current(sd, file).and_then(|bytes| Sequence::read(&bytes).ok());
                let (Some(original), Some(current)) = (original, current) else {
                    ui.label(widget::hint("The sequence of this cry cannot be read."));
                    return;
                };
                let settings = editor.settings.entry(file).or_insert_with(|| Settings::read(&original, &current));
                let mut changed = false;
                egui::Grid::new("cry_sequence").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                    changed |= number(ui, "Volume (%)", "100 is the volume of the game.", &mut settings.volume, 0.0, 200.0);
                    changed |= number(ui, "Pitch (semitones)", "Higher or lower, the sound is played faster or slower.", &mut settings.pitch, -12.0, 12.0);
                    changed |= number(ui, "Tempo (%)", "The speed of the changes of the sequence: notes, waits and slides.", &mut settings.speed, 25.0, 400.0);
                    changed |= number(ui, "Slide from (semitones)", "The pitch at the start of a slide.", &mut settings.glide_start, -24.0, 24.0);
                    changed |= number(ui, "Slide to (semitones)", "The pitch at the end of a slide.", &mut settings.glide_end, -24.0, 24.0);
                    changed |= number(ui, "Vibrato depth", "0: no vibrato.", &mut settings.vibrato, 0.0, 127.0);
                    changed |= number(ui, "Vibrato speed", "64 is the usual speed.", &mut settings.vibrato_speed, 0.0, 127.0);
                    changed |= number(ui, "Fade out (ms)", "The volume goes to silence in this time. 0: it does not.", &mut settings.fade, 0.0, 3000.0);
                });
                let settings = *settings;
                if changed {
                    self.set_sequence(sd, file, &settings, sound.as_ref().map_or(1.0, Sound::seconds));
                }
                ui.horizontal(|ui| {
                    if widget::button(ui, "Listen") {
                        self.play_kind(sd, editor.species, editor.form, editor.kind);
                    }
                    if widget::button_response(ui, "As in the game", None).0.on_hover_text("Removes the changes of this kind of cry.").clicked() {
                        self.reset(sd, file);
                        editor.settings.remove(&file);
                        self.status = None;
                    }
                });
            }),
        });
        if sound_changed {
            self.rebuild(sd, &editor);
        }
        if close {
            self.status = None;
        } else {
            self.editor = Some(editor);
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::cry_tab::cry_path;

    fn draw(ctx: &egui::Context, key: Option<(egui::Modifiers, egui::Key)>, tab: &mut CryTab, session: &Session) {
        let mut input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0))), ..Default::default() };
        if let Some((modifiers, key)) = key {
            input.modifiers = modifiers;
            input.events.push(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers });
        }
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                widget::set_page_focus(ctx, true);
                widget::update_navigation(ui);
                if tab.editing(25, 0) {
                    tab.editor_ui(ui, session);
                } else {
                    tab.ui(ui, session, 25, 0);
                }
            });
        });
    }

    /// A new window in which Ctrl and the arrows of `path` were pressed, and the widget that the keys are on.
    fn walk(tab: &mut CryTab, session: &Session, path: &[egui::Key]) -> (egui::Context, Option<egui::Id>) {
        let ctx = egui::Context::default();
        draw(&ctx, None, tab, session);
        draw(&ctx, None, tab, session);
        for &arrow in path {
            draw(&ctx, Some((egui::Modifiers::CTRL, arrow)), tab, session);
            draw(&ctx, None, tab, session);
        }
        let mut active = None;
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| active = widget::active_id(ui));
        });
        (ctx, active)
    }

    /// Goes to each widget that Ctrl and the arrows reach, presses `key` on it, until `done` is true.
    fn find(tab: &mut CryTab, session: &Session, key: egui::Key, done: impl Fn(&CryTab) -> bool) -> bool {
        use egui::Key::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp};
        let mut paths: Vec<Vec<egui::Key>> = vec![Vec::new()];
        let mut seen = std::collections::HashSet::new();
        seen.extend(walk(tab, session, &[]).1);
        let mut at = 0;
        while at < paths.len() {
            let path = paths[at].clone();
            at += 1;
            let ctx = walk(tab, session, &path).0;
            draw(&ctx, Some((egui::Modifiers::NONE, key)), tab, session);
            draw(&ctx, None, tab, session);
            if done(tab) {
                return true;
            }
            for arrow in [ArrowDown, ArrowRight, ArrowUp, ArrowLeft] {
                let mut longer = path.clone();
                longer.push(arrow);
                if walk(tab, session, &longer).1.is_some_and(|id| seen.insert(id)) {
                    paths.push(longer);
                }
            }
        }
        false
    }

    #[test]
    fn a_cry_is_edited_with_the_keys() {
        let Ok(dir) = std::env::var("GEN6_DUMP") else { return };
        let dump = gen6_core::Dump::open(&dir).unwrap();
        let folder = std::env::temp_dir().join(format!("gen6_cry_editor_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open(folder.to_str().unwrap()).unwrap();
        let session = Session { sd: Some(SdCard::open(folder.to_str().unwrap()).unwrap()), ..Session::default() };
        let mut tab = CryTab::default();
        tab.open(&dump);

        use egui::Key::{ArrowDown, ArrowUp, Space};
        assert!(find(&mut tab, &session, Space, |tab| tab.editor.is_some()), "the keys open the editor");
        let voice = table::voice(25, 0, 0).unwrap();
        // A number of the sound: the first is the cut of the start.
        assert!(find(&mut tab, &session, ArrowUp, |tab| tab.editor.as_ref().is_some_and(|editor| editor.edit.cut_start == 1)), "the keys cut the start");
        assert!(tab.pending.contains_key(&voice.wave), "{:?}", tab.status);
        assert!(find(&mut tab, &session, ArrowDown, |tab| tab.editor.as_ref().is_some_and(|editor| editor.edit == Edit::default())), "the keys take the cut back");
        assert!(!tab.pending.contains_key(&voice.wave), "without a change, the file of the game");
        // The sequence: its volume, then back.
        assert!(find(&mut tab, &session, ArrowDown, |tab| tab.pending.contains_key(&voice.sequence)), "the keys change a setting of the sequence");
        tab.save(&sd).unwrap();
        let written = sd.read(&cry_path(voice.sequence)).unwrap();
        Sequence::read(&written).unwrap();
        assert!(written.len() <= MAX_SEQUENCE_BYTES);
        tab.reset(Some(&sd), voice.sequence);
        // Done closes the editor: it is the first widget.
        assert!(find(&mut tab, &session, Space, |tab| tab.editor.is_none()), "the keys close the editor");
        let _ = std::fs::remove_dir_all(&folder);
    }
}
