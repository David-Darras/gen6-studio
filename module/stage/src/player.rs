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

//! The viewer of the page of the cutscenes: the picture of a screen, the bar of the frames, the controls of the time, what the game gives to
//! the cutscene, and the list of the steps that the preview does not show.

use crate::assets::Library;
use crate::cutscene::{missing_steps, Cutscene, Stage, BOTTOM, TOP};
use crate::play::{Step, FRAMES_PER_SECOND};
use crate::sound::Soundtrack;
use gen6_choreography::{People, Shown, Viewer};
use gen6_core::sequence_commands::command;
use gen6_core::{Dump, Session};
use gen6_ui::theme::color;
use gen6_ui::{egui, focus, widget};

/// The choices of the hour and of the language, with the condition of the steps for each one.
const HOURS: &[(u16, &str)] = &[(1, "Day"), (2, "Evening"), (3, "Night")];
/// The same conditions in the files of the evolution.
const EVOLUTIONS: &[(u16, &str)] = &[(1, "Can be stopped"), (2, "After a battle"), (3, "Not after a battle")];
const LANGUAGES: &[(u16, &str)] = &[(4, "Japanese"), (5, "English"), (6, "French"), (7, "Italian"), (8, "German"), (9, "Spanish"), (10, "Korean")];

pub struct CutsceneViewer {
    library: Library,
    cutscene: Cutscene,
    /// The file that the cutscene is for, and the number of changes of the files of the studio when it was read.
    read_for: Option<(usize, u64)>,
    playing: bool,
    repeat: bool,
    /// True when the cutscene waits for a button as the game does.
    waits: bool,
    /// The frame where the cutscene waits now.
    waiting: Option<i32>,
    /// The frames that the animations played while the cutscene waited, for each frame where it did.
    holds: Vec<(i32, i32)>,
    frame: i32,
    /// The part of a frame that has passed.
    rest: f32,
    last_tick: Option<std::time::Instant>,
    /// The screen that the picture shows: 1 the top screen, 2 the bottom screen. A file that the user chose gets its own screen.
    screen: i32,
    screen_of: Option<usize>,
    texture: Option<egui::TextureHandle>,
    drawn: Option<(i32, i32, i32, usize, u64)>,
    soundtrack: Soundtrack,
    /// True when the user hears the sounds.
    sound: bool,
    /// True when the sounds must start again at the frame of now.
    sound_moved: bool,
}

impl Default for CutsceneViewer {
    fn default() -> Self {
        CutsceneViewer {
            library: Library::default(),
            cutscene: Cutscene::default(),
            read_for: None,
            playing: true,
            repeat: true,
            waits: true,
            waiting: None,
            holds: Vec::new(),
            frame: 0,
            rest: 0.0,
            last_tick: None,
            screen: 1,
            screen_of: None,
            texture: None,
            drawn: None,
            soundtrack: Soundtrack::default(),
            sound: true,
            sound_moved: true,
        }
    }
}

/// The whole frames in a time, with what was left of the last frame.
pub fn whole_frames(rest: &mut f32, seconds: f32) -> i32 {
    *rest += seconds * FRAMES_PER_SECOND;
    let whole = rest.floor();
    *rest -= whole;
    whole as i32
}

impl CutsceneViewer {
    fn start(&mut self, frame: i32) {
        self.frame = frame.max(0);
        self.rest = 0.0;
        self.waiting = None;
        self.holds.clear();
        self.cutscene.hold(&[]);
        self.sound_moved = true;
    }

    /// The frames that the cutscene waits at this frame for the end of a jingle, when it does.
    fn jingle_left(&self) -> Option<i32> {
        let &(frame, passed) = self.holds.last().filter(|hold| hold.0 == self.frame)?;
        self.soundtrack.jingle_wait(frame).map(|frames| frames - passed)
    }

    /// Moves the frame with the time that passed.
    fn advance(&mut self, ctx: &egui::Context, length: i32) {
        let now = std::time::Instant::now();
        if self.playing {
            if self.sound_moved {
                self.sound_moved = false;
                self.soundtrack.go_to(self.frame);
            }
            let seconds = self.last_tick.map_or(0.0, |t| now.duration_since(t).as_secs_f32().min(0.25));
            let passed = whole_frames(&mut self.rest, seconds);
            let waits = if self.waits { self.cutscene.waits() } else { Default::default() };
            self.soundtrack.keep(true, !self.sound, f64::from(seconds));
            for _ in 0..passed {
                if self.waiting.is_none() && self.jingle_left().is_some_and(|left| left > 0) {
                    if let Some(hold) = self.holds.last_mut() {
                        hold.1 += 1;
                    }
                    continue;
                }
                if let (Some(_), Some(hold)) = (self.waiting, self.holds.last_mut()) {
                    hold.1 += 1;
                    continue;
                }
                self.frame += 1;
                self.soundtrack.play(self.frame - 1, self.frame);
                if self.soundtrack.jingle_wait(self.frame).is_some() {
                    self.holds.push((self.frame, 0));
                }
                if waits.contains(&self.frame) {
                    self.waiting = Some(self.frame);
                    if self.holds.last().is_none_or(|hold| hold.0 != self.frame) {
                        self.holds.push((self.frame, 0));
                    }
                }
                if self.frame > length {
                    if self.repeat {
                        self.start(0);
                    } else {
                        self.frame = length;
                        self.playing = false;
                    }
                    break;
                }
            }
            if passed > 0 {
                self.cutscene.hold(&self.holds);
            }
            ctx.request_repaint();
        } else {
            self.soundtrack.keep(false, !self.sound, 0.0);
        }
        self.last_tick = Some(now);
    }

    fn keys(&mut self, ui: &mut egui::Ui, id: egui::Id, length: i32) {
        ui.ctx().data_mut(|d| d.insert_temp(id.with("handles_left"), true));
        let step = focus::steps(ui, true) as i32;
        let (play, start, end) = ui.input_mut(|i| {
            let mut key = |key| i.consume_key(egui::Modifiers::NONE, key);
            (key(egui::Key::Space) | key(egui::Key::Enter), key(egui::Key::Home), key(egui::Key::End))
        });
        if play {
            self.playing = !self.playing;
            self.last_tick = None;
        }
        if step != 0 || start || end {
            let to = if start { 0 } else if end { length } else { self.frame + step };
            self.go_to(to.min(length));
        }
    }

    fn controls(&mut self, ui: &mut egui::Ui, length: i32) {
        ui.horizontal_wrapped(|ui| {
            if widget::button(ui, if self.playing { "⏸ Pause" } else { "▶ Play" }) {
                self.playing = !self.playing;
                self.last_tick = None;
                if self.playing && self.frame >= length {
                    self.start(0);
                }
            }
            if widget::button(ui, "⏮ Start") {
                self.start(0);
            }
            if self.waiting.is_some() && widget::button_styled(ui, egui::RichText::new("A  Go on").color(color::WHITE), Some(color::ACCENT)) {
                self.waiting = None;
            }
            widget::checkbox(ui, &mut self.repeat, "Repeat");
            widget::checkbox(ui, &mut self.sound, "Sound");
            if !self.cutscene.waits().is_empty() {
                let before = self.waits;
                widget::checkbox(ui, &mut self.waits, "Wait for the button");
                if before && !self.waits {
                    self.waiting = None;
                }
            }
            ui.label(widget::hint(&format!("frame {} of {length}, {:.1} s", self.frame, self.frame as f32 / FRAMES_PER_SECOND)));
        });
    }

    /// The bar of the frames: a click or a drag shows a frame.
    fn bar(&mut self, ui: &mut egui::Ui, wide: f32, length: i32) {
        let (rect, response) = ui.allocate_exact_size(egui::vec2(wide, 16.0), egui::Sense::click_and_drag());
        let place = |frame: i32| rect.left() + frame as f32 / length as f32 * rect.width();
        let painter = ui.painter();
        let track = egui::Rect::from_center_size(rect.center(), egui::vec2(rect.width(), 6.0));
        painter.rect_filled(track, 3.0, color::surface_strong());
        painter.rect_filled(egui::Rect::from_min_max(track.min, egui::pos2(place(self.frame), track.max.y)), 3.0, color::ACCENT);
        painter.circle_filled(egui::pos2(place(self.frame), rect.center().y), 6.0, color::ACCENT);
        if let Some(at) = response.interact_pointer_pos().filter(|_| response.clicked() || response.dragged()) {
            self.go_to((((at.x - rect.left()) / rect.width() * length as f32).round() as i32).clamp(0, length));
        }
        let id = egui::Id::new("cutscene_bar");
        if focus::focus(ui, id, rect, response.clicked() || response.dragged(), true, Some(&response)) {
            self.keys(ui, id, length);
        }
        response.on_hover_text("Click to show a frame. With the keys: Space plays, Left and Right move one frame.");
    }

    /// What the game gives to the cutscene: only what the steps of this file use.
    fn given(&mut self, ui: &mut egui::Ui, file: usize) {
        use crate::play::kinds;
        let uses = |list: &[(u16, &str)]| self.cutscene.steps().iter().any(|s| list.iter().any(|(condition, _)| *condition == s.condition));
        let of_kind = |list: &[u16]| self.cutscene.steps().iter().any(|s| list.contains(&s.kind));
        let evolution = is_evolution(file);
        let hours = uses(HOURS);
        let languages = uses(LANGUAGES) || of_kind(&[kinds::SAY, kinds::PANE_TEXT, kinds::PANE_GIVEN_TEXT]);
        let players = uses(&[(11, ""), (12, "")]) || of_kind(&[kinds::PERSON, kinds::TRAINER_PLAYER, kinds::TRAINER_RIVAL]);
        let pokemon = self.cutscene.steps().iter().filter(|s| s.kind == kinds::POKEMON_GIVEN).map(|s| s.int(0).clamp(0, 1) as usize + 1).max().unwrap_or(0);
        let before = self.cutscene.given;
        let given = &mut self.cutscene.given;
        ui.horizontal_wrapped(|ui| {
            let choose = |ui: &mut egui::Ui, id: &str, list: &'static [(u16, &'static str)], value: &mut u16| {
                let name = list.iter().find(|(known, _)| known == value).map_or("", |(_, name)| name);
                let response = gen6_ui::menu::ComboBox::from_id_salt(id)
                    .selected_text(name)
                    .width(120.0)
                    .show_ui(ui, |ui| {
                        for (known, name) in list {
                            widget::menu_value(ui, value, *known, *name);
                        }
                    })
                    .response;
                let values: Vec<u16> = list.iter().map(|(known, _)| *known).collect();
                focus::combo_arrows(ui, &response, value, &values);
            };
            if hours {
                ui.label(if evolution { "Evolution" } else { "Hour" });
                choose(ui, "cutscene_hour", if evolution { EVOLUTIONS } else { HOURS }, &mut given.time);
            }
            if languages {
                ui.label("Language");
                choose(ui, "cutscene_language", LANGUAGES, &mut given.language);
            }
            if players {
                ui.label("Player");
                let mut side = usize::from(!given.boy);
                widget::tabs(ui, "cutscene_player", &["Boy", "Girl"], &mut side);
                given.boy = side == 0;
            }
            for (number, choice) in given.pokemon.iter_mut().enumerate().take(pokemon) {
                ui.label(if pokemon > 1 { ["First Pokémon", "Second Pokémon"][number] } else { "Pokémon" });
                let mut pair = (choice.species, choice.form);
                if gen6_species_base::pokemon_menu(ui, &format!("cutscene_pokemon_{number}"), &mut pair, 160.0, true) && pair.0 > 0 {
                    (choice.species, choice.form) = (pair.0, 0);
                }
            }
        });
        if self.cutscene.given != before {
            self.drawn = None;
        }
    }

    fn picture(&mut self, ui: &mut egui::Ui, session: &Session, file: usize, stamp: u64, length: i32) {
        let ticks = self.holds.last().map_or(0, |hold| hold.1);
        let key = (self.frame, ticks, self.screen, file, stamp);
        if self.drawn != Some(key) || self.texture.is_none() {
            let canvas = self.cutscene.picture(&mut self.library, session, self.frame, self.screen);
            let image = egui::ColorImage::from_rgba_unmultiplied([canvas.width, canvas.height], &canvas.rgba());
            self.texture = Some(gen6_ui::textures::load(ui.ctx(), "cutscene_preview", image, egui::TextureOptions::LINEAR));
            self.drawn = Some(key);
        }
        let Some(texture) = &self.texture else { return };
        let (width, height) = if self.screen == 2 { BOTTOM } else { TOP };
        // The timeline under the viewer stays in sight.
        let tall = ui.ctx().screen_rect().height() * 0.40;
        let scale = (ui.available_width() / width as f32).min(tall / height as f32).clamp(0.5, 2.0);
        let (rect, response) = ui.allocate_exact_size(egui::vec2(width as f32 * scale, height as f32 * scale), egui::Sense::click());
        ui.painter().image(texture.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
        if response.clicked() {
            self.playing = !self.playing;
            self.last_tick = None;
        }
        self.bar(ui, rect.width(), length);
    }
}

/// True for the files of the evolution: their steps have other conditions.
fn is_evolution(file: usize) -> bool {
    if gen6_core::game::Game::current().is_x_y() { (53..=55).contains(&file) } else { (61..=63).contains(&file) }
}

/// The names of the steps that are not shown, with the reason.
pub fn missing_text(steps: &[Step], stage: &Stage) -> Vec<String> {
    missing_steps(steps, stage)
        .into_iter()
        .map(|(kind, count, reason)| {
            let name = command(kind).map_or_else(|| format!("Step type {kind}"), |command| command.name.to_string());
            format!("{name} ({count}): {reason}")
        })
        .collect()
}

impl Viewer for CutsceneViewer {
    fn people(&self, dump: &Dump) -> People {
        let characters = gen6_character::store::Store::open(dump).map(|store| store.labels()).unwrap_or_default();
        People {
            characters: characters.into_iter().enumerate().map(|(number, name)| (number as i32, name)).collect(),
            trainers: gen6_trainer::lists::models_3d().iter().map(|(number, name)| (i32::from(*number), name.to_string())).collect(),
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &Session, shown: Shown<'_>) {
        if self.library.use_session(session) {
            self.cutscene.forget();
            self.drawn = None;
        }
        // The cutscene is read again when the file or the files of the studio change.
        let stamp = gen6_core::change_count();
        if self.read_for != Some((shown.file, stamp)) {
            if self.read_for.is_none_or(|(file, _)| file != shown.file) {
                self.start(0);
                self.cutscene.stage = Stage::of(shown.file);
                self.cutscene.given.time = 1;
            }
            self.read_for = Some((shown.file, stamp));
            self.cutscene.read(shown.choreography);
            self.cutscene.forget();
            self.library.forget();
            self.drawn = None;
        }
        if self.screen_of != Some(shown.file) {
            self.screen_of = Some(shown.file);
            self.screen = if self.cutscene.stage.bottom { 2 } else { 1 };
        }
        let length = self.cutscene.length().max(1);
        self.soundtrack.read(self.cutscene.steps(), &self.cutscene.given, length, session);
        self.advance(ui.ctx(), length);
        widget::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(widget::title("Preview"));
                let mut screen = self.screen as usize - 1;
                widget::tabs(ui, "cutscene_screen", &["Top screen", "Bottom screen"], &mut screen);
                self.screen = screen as i32 + 1;
                let missing = missing_text(self.cutscene.steps(), &self.cutscene.stage);
                if !missing.is_empty() {
                    widget::help(ui, &format!("The preview does not show these steps:\n{}", missing.join("\n")));
                    ui.label(widget::hint(&format!("{} types of steps not shown", missing.len())));
                }
            });
            self.given(ui, shown.file);
            self.controls(ui, length);
            self.picture(ui, session, shown.file, stamp, length);
        });
    }

    fn frame(&self) -> i32 {
        self.frame
    }

    fn go_to(&mut self, frame: i32) {
        self.start(frame);
        self.playing = false;
    }
}

#[cfg(test)]
mod people_test {
    use super::*;

    /// With the dump: each character and each Trainer that a cutscene shows has a name in its menu.
    #[test]
    fn the_people_of_the_cutscenes_have_names() {
        let Some(dump) = std::env::var("GEN6_DUMP").ok().and_then(|root| Dump::open(&root).ok()) else { return };
        let people = CutsceneViewer::default().people(&dump);
        let garc = gen6_core::Garc::open(&dump.archive(162)).unwrap();
        for file in 0..garc.file_count() {
            for step in &gen6_choreography::parse_cutscene(&garc.first_file_decompressed(file).unwrap()).unwrap().steps {
                let (list, at) = match step.kind {
                    2 => (&people.characters, 0),
                    58 => (&people.trainers, 4),
                    _ => continue,
                };
                let number = i32::from_le_bytes(step.data[at..at + 4].try_into().unwrap());
                let name = list.iter().find(|(known, _)| *known == number).map(|(_, name)| name);
                eprintln!("PEOPLE cutscene {file}, step {}: {number} {name:?}", step.kind);
                assert!(name.is_some(), "cutscene {file}, step {}: {number}", step.kind);
            }
        }
    }
}
