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
use crate::exchange::{first_motion, Item, Reader};
use crate::cutscene::{missing_steps, Cutscene, Object, Stage, BOTTOM, TOP};
use crate::play::{kinds, Family, Source, Step, FRAMES_PER_SECOND};
use crate::sound::Soundtrack;
use gen6_choreography::{added, FileOrder, FileTools, People, Shown, Viewer};
use gen6_core::sequence_commands::command;
use gen6_core::{Dump, Session};
use gen6_ui::theme::color;
use gen6_ui::dialog::FileDialog;
use gen6_ui::picker::{numbered, picker, Group};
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
    /// True when the list of the objects is open.
    objects_open: bool,
    /// The motions of the character of the maps that the chosen step moves, for the menu.
    motions: Option<(usize, Vec<usize>)>,
    /// The step (its place, its type, its file) and the name that waits in its menu.
    waiting_name: Option<((usize, u16, i32), Option<u16>)>,
}

/// A menu of names for a file of the cutscene, then the button that takes the choice: each choice that is taken makes a file, and the arrows
/// go through the names. `now` is what the step has. Gives the choice when the button is pressed.
fn names_menu(ui: &mut egui::Ui, id: &str, now: Option<usize>, closed: &str, waiting: &mut Option<u16>, entries: impl Fn() -> Vec<(u16, String)>) -> Option<usize> {
    let mut place = waiting.or(now.map(|now| now as u16)).unwrap_or(u16::MAX);
    let name = waiting.and_then(|waiting| entries().into_iter().find(|(number, _)| *number == waiting)).map(|(_, name)| name);
    if picker(ui, id, name.as_deref().unwrap_or(closed), 260.0, &mut place, None, || vec![Group { title: String::new(), entries: entries() }]) {
        *waiting = Some(place).filter(|&place| Some(usize::from(place)) != now);
    }
    let taken = waiting.is_some() && widget::button(ui, "Put in the cutscene");
    taken.then(|| waiting.take().map(usize::from)).flatten()
}

/// Asks where an exported file goes and writes it. `None` when the user closed the window.
fn save_glb(name: &str, bytes: Vec<u8>) -> Option<Result<String, String>> {
    let path = FileDialog::new().set_title("Export").set_file_name(name).add_filter("3D model", &["glb"]).save_file()?;
    Some(std::fs::write(&path, bytes).map(|()| format!("Exported {}.", path.display())).map_err(|e| format!("{}: {e}", path.display())))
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
            motions: None,
            waiting_name: None,
            objects_open: false,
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
            let hidden = self.cutscene.hidden.len();
            let label = if hidden > 0 { format!("Objects ({hidden} hidden)") } else { "Objects".to_string() };
            widget::checkbox(ui, &mut self.objects_open, &label).on_hover_text("Shows the list of the objects of the cutscene, to hide some of them in the preview. The file does not change.");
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

    /// The objects of the cutscene: a check box shows or hides each one in the preview.
    fn objects(&mut self, ui: &mut egui::Ui, name: &dyn Fn(u16, usize) -> Option<String>) {
        if !self.objects_open {
            return;
        }
        let objects = self.cutscene.objects();
        let before = self.cutscene.hidden.clone();
        ui.horizontal(|ui| {
            if widget::button(ui, "Show all") {
                self.cutscene.hidden.clear();
            }
            if widget::button(ui, "Hide all") {
                self.cutscene.hidden.extend(objects.iter().map(|object| object.key));
            }
            if objects.is_empty() {
                ui.label(widget::hint("This cutscene shows no object."));
            }
        });
        egui::ScrollArea::vertical().id_salt("cutscene_objects").max_height(96.0).auto_shrink([false, true]).show(ui, |ui| {
            ui.columns(2, |columns| {
                for (place, object) in objects.iter().enumerate() {
                    let ui = &mut columns[place % 2];
                    let mut on = !self.cutscene.hidden.contains(&object.key);
                    let response = ui.push_id(("cutscene_object", place), |ui| widget::checkbox(ui, &mut on, &object_name(object, name))).inner;
                    if response.changed() {
                        if on { self.cutscene.hidden.remove(&object.key) } else { self.cutscene.hidden.insert(object.key) };
                    }
                    if response.on_hover_text(format!("Object {}, from the frame {}.", object.key.1, object.key.2)).double_clicked() {
                        self.start(object.key.2);
                    }
                }
            });
        });
        if self.cutscene.hidden != before {
            self.drawn = None;
        }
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

/// The name of an object in the list.
fn object_name(object: &Object, name: &dyn Fn(u16, usize) -> Option<String>) -> String {
    let file = |number: usize| name(object.key.0, number).filter(|name| !name.is_empty()).unwrap_or_else(|| format!("file {number}"));
    let words = match object.source {
        Source::Model(number) => format!("Model: {}", file(number)),
        Source::Ball(_) => "Poké Ball".to_string(),
        Source::Pokemon(choice) => format!("Pokémon: {}", gen6_species_base::species_form_name(choice.species, choice.form)),
        Source::Trainer(number) => gen6_trainer::lists::models_3d().iter().find(|(known, _)| usize::from(*known) == number).map_or_else(|| format!("Trainer {number}"), |(_, name)| format!("Trainer: {name}")),
        Source::Player { clothes: gen6_core::fashion::Clothes::Rival | gen6_core::fashion::Clothes::RivalWithRing, .. } => "The rival".to_string(),
        Source::Player { .. } => "The player".to_string(),
        Source::Person(_) if object.family == Family::Person => "The player".to_string(),
        Source::Person(number) => format!("Character: model {number}"),
        Source::Particles { file: number, .. } => format!("Effect: {}", file(number)),
    };
    format!("{words} (object {})", object.key.1)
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
                self.cutscene.hidden.clear();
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
            self.objects(ui, shown.name);
            self.picture(ui, session, shown.file, stamp, length);
        });
    }

    fn file_tools(&mut self, ui: &mut egui::Ui, session: &Session, shown: FileTools<'_>) -> Option<FileOrder> {
        let steps: Vec<Step> = shown.steps.iter().map(|s| Step { start: s.start, end: s.end, group: s.group, condition: s.condition, kind: s.kind, data: s.data.clone() }).collect();
        let step = steps.get(shown.place)?;
        if self.library.use_session(session) {
            self.cutscene.forget();
            self.drawn = None;
        }
        let mut reader = Reader { library: &mut self.library, files: self.cutscene.files(), session };
        let item = reader.item(&steps, step);
        // The menus of the characters: X and Y have no step that shows one, so their model becomes a file of the cutscenes.
        let x_y = gen6_core::game::Game::current().is_x_y();
        let own = |file: usize| shown.added.iter().find(|own| own.number == file);
        // The character that the step shows, or moves.
        let model = steps.iter().filter(|s| s.kind == kinds::MODEL && s.group == step.group).filter_map(|s| own(s.int(0).max(0) as usize)).next();
        let mut order = None;
        let mut asked: Option<(usize, Option<usize>)> = None;
        // The choice that waits in a menu is the one of this step only.
        let key = (shown.place, step.kind, step.int(0));
        if self.waiting_name.is_none_or(|(old, _)| old != key) {
            self.waiting_name = Some((key, None));
        }
        let waiting_name = &mut self.waiting_name.as_mut().expect("it was just made").1;
        if x_y && step.kind == kinds::MODEL {
            ui.horizontal_wrapped(|ui| {
                ui.label("Character of the maps");
                widget::help(ui, "Puts a character of the maps in the cutscene. Their model becomes a new file of the cutscenes, and they stand until you choose another motion in the step \"Model: joint animation\" of the same object.");
                let now = own(step.int(0).max(0) as usize);
                let entries = || shown.characters.iter().filter(|(_, name)| !name.starts_with("Empty Model")).map(|(number, name)| (*number as u16, numbered(number, shown.characters.len(), name))).collect();
                asked = names_menu(ui, "cutscene_character", now.map(|own| own.character), now.map_or("Choose a character", |own| own.name.as_str()), waiting_name, entries).map(|character| (character, None));
            });
        }
        if let Some(model) = model.filter(|_| step.kind == kinds::MODEL_JOINTS) {
            if self.motions.as_ref().is_none_or(|(character, _)| *character != model.character) {
                let pack = reader.character(model.character).ok().and_then(|one| one.motions);
                self.motions = Some((model.character, pack.map_or_else(Vec::new, |pack| (0..pack.len()).filter(|&motion| pack.has(motion)).collect())));
            }
            let motions = self.motions.as_ref().map_or(&[][..], |(_, motions)| motions);
            ui.horizontal_wrapped(|ui| {
                ui.label("Motion of the character");
                let motion = own(step.int(0).max(0) as usize).filter(|own| own.character == model.character).and_then(|own| own.motion);
                let closed = motion.map_or_else(|| "Choose a motion".to_string(), |motion| format!("Motion {motion}"));
                let entries = || motions.iter().map(|&motion| (motion as u16, format!("Motion {motion}"))).collect();
                asked = names_menu(ui, "cutscene_character_motion", motion, &closed, waiting_name, entries).map(|motion| (model.character, Some(motion)));
            });
        }
        if let (Some((character, motion)), Some(sd)) = (asked, session.sd.as_ref()) {
            let name = shown.characters.iter().find(|(number, _)| *number as usize == character).map_or_else(|| format!("Character {character}"), |(_, name)| name.clone());
            let made = reader.add(sd, character, motion, &name).and_then(|file| {
                // A new character stands: without a motion it keeps its arms open.
                let stands = if motion.is_none() { first_motion(&reader.character(character)?) } else { None };
                Ok(FileOrder::Take { file, motion: stands.map(|first| reader.add(sd, character, Some(first), &name)).transpose()? })
            });
            order = Some(made.unwrap_or_else(|message| FileOrder::Say(false, message)));
        } else if asked.is_some() {
            order = Some(FileOrder::Say(false, "Choose the folder of the SD card on the Home page.".into()));
        }
        let Some(item) = item else { return order };
        ui.horizontal_wrapped(|ui| {
            let (file, word) = (item.file(), item.word());
            if widget::button(ui, format!("Export the {word}")) {
                let done = reader.export(item, &steps, step).map_or_else(|message| Some(Err(message)), |bytes| save_glb(&format!("cutscene_{word}_{file}.glb"), bytes));
                order = done.map(|done| done.map_or_else(|message| FileOrder::Say(false, message), |message| FileOrder::Say(true, message)));
            }
            let Some(sd) = session.sd.as_ref() else { return };
            if widget::button(ui, format!("Import the {word}")) {
                if let Some(path) = FileDialog::new().set_title("3D model (glTF or GLB)").add_filter("3D model", &["glb", "gltf"]).pick_file() {
                    let done = gen6_modelport::gltf::read(&path).and_then(|source| reader.import(sd, item, &source));
                    order = Some(done.map_or_else(|message| FileOrder::Say(false, message), |message| FileOrder::Say(true, message)));
                }
            }
            // A file of the game that the card replaces, or an added file, goes back to what it was.
            if sd.read(&added::path(file)).is_some() && widget::confirm_button(ui, &format!("Reset the {word}"), "Click again to reset") {
                order = Some(match reader.reset(sd, file) {
                    Ok(()) => FileOrder::Say(true, format!("The {word} is the one of the game again.")),
                    Err(message) => FileOrder::Say(false, message),
                });
            }
            widget::help(ui, match item {
                Item::Model { .. } => "The .glb file has the model, its pictures and the motions of this cutscene. The import changes the model in all the cutscenes that show it: keep the names of its bones and of its materials. Import a changed motion on its own step.",
                Item::Motion { .. } => "The .glb file has the model with this motion, at 30 frames each second. The import takes the animation of the same name, or the only one of the file, and changes the motion in all the cutscenes that play it.",
                Item::Pokemon { .. } => "The .glb file has the Pokémon with the motions of this file. The import changes the motions whose animations changed: keep their names.",
            });
        });
        order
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

    /// With the dump: the list of the objects has the ones that the player of the cutscenes made, and a hidden one is not drawn.
    #[test]
    fn a_hidden_object_leaves_the_picture() {
        let Some(dump) = std::env::var("GEN6_DUMP").ok().and_then(|root| Dump::open(&root).ok()) else { return };
        let garc = gen6_core::Garc::open(&dump.archive(162)).unwrap();
        let session = Session { dump: Some(dump), ..Session::default() };
        let mut library = Library::default();
        library.use_session(&session);
        let mut changed = 0;
        for file in 0..garc.file_count().min(12) {
            let mut cutscene = Cutscene::on(Stage::of(file));
            cutscene.read(&gen6_choreography::parse_cutscene(&garc.first_file_decompressed(file).unwrap()).unwrap());
            let frame = cutscene.length() / 2;
            let before = cutscene.picture(&mut library, &session, frame, 1);
            let objects = cutscene.objects();
            assert!(cutscene.scene().things.len() <= objects.len(), "cutscene {file}");
            cutscene.hidden.extend(objects.iter().map(|object| object.key));
            changed += usize::from(cutscene.picture(&mut library, &session, frame, 1).color != before.color);
        }
        assert!(changed >= 4, "{changed}");
    }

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
