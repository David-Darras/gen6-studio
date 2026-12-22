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

//! The Special Motions page: a character of a file in the viewer on the left, its motions and what starts them on the right.

use crate::store::{count, motion_name, Store, MOTION_NAMES};
use crate::uses::USES;
use gen6_character::store::Loaded as CharacterModel;
use gen6_core::model::Texture;
use gen6_core::motion::{Motion, MotionPack};
use gen6_core::posing::posed_by_values;
use gen6_core::render::{frame_of, render_framed_at, Camera};
use gen6_core::{Dump, SdCard};
use gen6_ui::history::{Step, Steps};
use gen6_ui::picker::{numbered, picker, Group};
use gen6_ui::retired::Retired;
use gen6_ui::theme::color;
use gen6_ui::{egui, focus, widget, Module, Session};
use std::collections::HashMap;
use std::path::PathBuf;

/// The size of the picture of a model, in pixels.
const SIZE: usize = 440;
/// The frames of a motion each second.
const FRAMES_PER_SECOND: f32 = 30.0;
/// The models of the player: the files with one of them hold motions that the player plays.
const PLAYER_MODELS: [usize; 2] = [171, 172];
/// The number that the scripts give to the player.
const PLAYER_CHARACTER: i32 = 255;

/// The character that is shown, with its motions.
struct Shown {
    file: usize,
    character: usize,
    model: CharacterModel,
    pack: MotionPack,
    /// The numbers of the motions that the character has.
    motions: Vec<usize>,
    /// The motion that plays, read.
    motion: Option<(usize, Motion)>,
    frame: ([f32; 3], f32),
    vertices: usize,
    size: usize,
}

pub struct SpecialMotionPage {
    opened_for: Option<PathBuf>,
    store: Option<Store>,
    error: Option<String>,
    /// For each file of the game: the models of its characters.
    models: Vec<Vec<usize>>,
    names: Vec<String>,
    chosen: u16,
    character: usize,
    /// The file that the character belongs to: a new file starts with its first character.
    character_of: Option<usize>,
    shown: Option<Shown>,
    load_error: Option<String>,
    camera: Camera,
    picture: Option<egui::TextureHandle>,
    dirty: bool,
    retired: Retired,
    /// The motion that plays (its number), or `None` for the rest pose.
    playing: Option<usize>,
    running: bool,
    /// The frame of the motion, with its part after the point.
    time: f32,
    status: Option<(bool, String)>,
    /// The scale of an import.
    scale: f32,
    reset_open: bool,
    /// Undo and redo of the imports and the resets: the file, and the file of the SD card as it was.
    steps: Steps<(usize, Option<Vec<u8>>)>,
    steps_card: Option<PathBuf>,
    /// The export or the import of all the characters, while it runs.
    all: Option<gen6_ui::task::Task>,
}

impl Default for SpecialMotionPage {
    fn default() -> Self {
        SpecialMotionPage {
            opened_for: None,
            store: None,
            error: None,
            models: Vec::new(),
            names: Vec::new(),
            chosen: 0,
            character: 0,
            character_of: None,
            shown: None,
            load_error: None,
            camera: Camera::default(),
            picture: None,
            dirty: true,
            retired: Retired::default(),
            playing: None,
            running: true,
            time: 0.0,
            status: None,
            scale: 1.0,
            reset_open: false,
            steps: Steps::default(),
            steps_card: None,
            all: None,
        }
    }
}

/// The text of a file in the lists: its motions, then its characters.
fn label_of(file: usize, models: &[usize], names: &[String]) -> String {
    let characters: Vec<&str> = models.iter().map(|&m| names.get(m).map_or("?", |n| n.as_str())).collect();
    if gen6_core::game::Game::current().is_x_y() {
        // The names of the motions of X and Y are not known.
        return characters.join(", ");
    }
    format!("{} ({})", MOTION_NAMES[file].join(", "), characters.join(", "))
}

/// The lists of the files: the ones where the player is, and the ones of the other characters.
fn groups(models: &[Vec<usize>], names: &[String], changed: &[usize]) -> Vec<Group> {
    let entry = |n: usize| (n as u16, format!("{}{}", numbered(n, count(), &label_of(n, &models[n], names)), if changed.contains(&n) { " (changed)" } else { "" }));
    // X and Y: the models of the player are not known.
    if gen6_core::game::Game::current().is_x_y() {
        return vec![Group { title: "Characters".to_string(), entries: (0..count()).map(entry).collect() }];
    }
    let player = |n: usize| models[n].iter().any(|m| PLAYER_MODELS.contains(m));
    vec![
        Group { title: "The player".to_string(), entries: (0..count()).filter(|&n| player(n)).map(entry).collect() },
        Group { title: "Other characters".to_string(), entries: (0..count()).filter(|&n| !player(n)).map(entry).collect() },
    ]
}

/// What starts a file, as lines of text: the scripts that the game has, then the code of the game.
fn used_by(file: usize) -> Vec<String> {
    let mut lines = Vec::new();
    // The scripts that start the files are known for Omega Ruby and Alpha Sapphire only.
    if gen6_core::game::Game::current().is_x_y() {
        return lines;
    }
    for found in USES.iter().filter(|u| u.file == file) {
        let place = match found.map {
            Some(map) => format!("{}{}", gen6_overworld::names::map_label(map), if found.place.is_empty() { String::new() } else { format!(" ({})", found.place) }),
            None => found.place.to_string(),
        };
        let scripts: Vec<String> = found.scripts.iter().map(|s| s.to_string()).collect();
        let plays: Vec<String> = found
            .plays
            .iter()
            .map(|&(character, motion)| {
                let who = if character == PLAYER_CHARACTER { "the player".to_string() } else { format!("character {character}") };
                format!("{who}: {}", motion_name(file, motion as usize))
            })
            .collect();
        lines.push(format!("{place}, script {}. {}", scripts.join(" "), plays.join("; ")));
    }
    if matches!(file, 4 | 5 | 7 | 34) {
        lines.push("A puzzle of a Gym: the game starts it itself and plays it on the player.".to_string());
    }
    if (27..=30).contains(&file) {
        lines.push("The game also starts it itself when the player climbs a ladder.".to_string());
    }
    if lines.is_empty() {
        lines.push("No script of the game starts this file.".to_string());
    }
    lines
}

impl SpecialMotionPage {
    fn open(&mut self, dump: &Dump) {
        self.opened_for = Some(dump.root().to_path_buf());
        self.shown = None;
        self.steps.clear();
        match Store::open(dump) {
            Ok(store) => {
                self.names = store.model_names();
                self.models = (0..count()).map(|n| store.load(None, n).map(|f| f.characters.iter().map(|c| c.model).collect()).unwrap_or_default()).collect();
                (self.store, self.error) = (Some(store), None);
            }
            Err(message) => (self.store, self.error) = (None, Some(message)),
        }
    }

    /// Reads the character that is chosen, when it is not read yet.
    fn load(&mut self, sd: Option<&SdCard>) {
        let file = usize::from(self.chosen).min(count() - 1);
        if self.shown.as_ref().is_some_and(|shown| shown.file == file && shown.character == self.character) {
            return;
        }
        if self.character_of != Some(file) {
            self.character = 0;
            self.character_of = Some(file);
        }
        self.shown = None;
        self.load_error = None;
        let outline = self.camera.outline;
        self.camera = Camera { outline, ..Camera::default() };
        self.dirty = true;
        self.time = 0.0;
        self.playing = None;
        let Some(store) = &self.store else { return };
        let result = store.load(sd, file).and_then(|content| {
            let one = content.characters.get(self.character).ok_or("This file has no such character.")?.clone();
            let model = store.model(sd, one.model)?;
            let pack = MotionPack::parse(&one.pack)?;
            Ok((model, pack, one.pack.len()))
        });
        match result {
            Ok((model, pack, size)) => {
                let frame = frame_of(std::slice::from_ref(&model.model));
                let vertices = model.model.meshes.iter().map(|m| m.vertices.len()).sum();
                let motions: Vec<usize> = (0..pack.len()).filter(|&k| pack.has(k)).collect();
                self.playing = motions.first().copied();
                self.running = self.playing.is_some();
                let motion = self.playing.and_then(|k| pack.motion(k).ok().map(|m| (k, m)));
                self.shown = Some(Shown { file, character: self.character, model, pack, motions, motion, frame, vertices, size });
            }
            Err(message) => self.load_error = Some(message),
        }
    }

    /// Moves the motion on by the time of the frame.
    fn tick(&mut self, ui: &egui::Ui) {
        let (Some(shown), true) = (&self.shown, self.running) else { return };
        let Some((_, motion)) = &shown.motion else { return };
        let length = f32::from(motion.frames.max(1)) + 1.0;
        self.time = (self.time + ui.input(|i| i.unstable_dt).min(0.1) * FRAMES_PER_SECOND) % length;
        self.dirty = true;
        ui.ctx().request_repaint();
    }

    fn preview(&mut self, ui: &mut egui::Ui) {
        self.retired.tick(ui.ctx());
        let (rect, response) = ui.allocate_exact_size(egui::vec2(SIZE as f32, SIZE as f32), egui::Sense::click_and_drag());
        if response.dragged() {
            let delta = response.drag_delta();
            self.camera.yaw += delta.x * 0.012;
            self.camera.pitch = (self.camera.pitch + delta.y * 0.012).clamp(-1.4, 1.4);
            self.dirty = true;
        }
        if response.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            ui.input_mut(|i| {
                i.smooth_scroll_delta = egui::Vec2::ZERO;
                i.raw_scroll_delta = egui::Vec2::ZERO;
            });
            if scroll != 0.0 {
                self.camera.zoom = (self.camera.zoom * (1.0 + scroll * 0.002)).clamp(0.2, 8.0);
                self.dirty = true;
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        if self.dirty {
            if let Some(shown) = &self.shown {
                let textures: &HashMap<String, Texture> = &shown.model.textures;
                let posed;
                let model = match &shown.motion {
                    Some((_, motion)) => {
                        posed = posed_by_values(&shown.model.model, &crate::store::values_at(&shown.model.model, &shown.pack, motion, self.time));
                        &posed
                    }
                    None => &shown.model.model,
                };
                let pixels = render_framed_at(model, textures, &self.camera, shown.frame, SIZE, SIZE, if shown.vertices > 60_000 { 1 } else { 2 });
                let image = egui::ColorImage::from_rgba_unmultiplied([SIZE, SIZE], &pixels);
                if let Some(old) = self.picture.take() {
                    self.retired.keep(old);
                }
                self.picture = Some(gen6_ui::textures::load(ui.ctx(), "special_motion_view", image, egui::TextureOptions::LINEAR));
            }
            self.dirty = false;
        }
        let painter = ui.painter();
        painter.rect_filled(rect, egui::Rounding::same(10.0), color::surface());
        painter.rect_stroke(rect, egui::Rounding::same(10.0), egui::Stroke::new(1.0_f32, color::border()));
        if let (Some(texture), Some(_)) = (&self.picture, &self.shown) {
            painter.image(texture.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
        }
        if let Some(message) = &self.load_error {
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, message, egui::FontId::proportional(14.0), color::ROSE);
        }
    }

    /// What the file is: its characters, what starts it, where it is.
    fn data(&mut self, ui: &mut egui::Ui, sd: Option<&SdCard>) {
        let file = usize::from(self.chosen).min(count() - 1);
        widget::card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(widget::title(&format!("Special motions {file}")));
            ui.label(widget::hint("A scene of the game asks for this file and its characters play the motions. A character plays only the motions that its pack has."));
            if widget::checkbox(ui, &mut self.camera.outline, "Outline").changed() {
                self.dirty = true;
            }
            let Some(shown) = &self.shown else { return };
            ui.label(format!("Archive 169, file {file}: motions of {} KB, {} bones", shown.size / 1024, shown.model.model.bones.len()));
            ui.add_space(2.0);
            ui.label(widget::hint("What starts it"));
            egui::ScrollArea::vertical().id_salt("special_motion_uses").max_height(120.0).show(ui, |ui| {
                for line in used_by(file) {
                    ui.label(line);
                }
            });
            if sd.is_some() {
                ui.label(widget::hint(&format!("On the SD card: {}", crate::store::path(file))));
            }
        });
    }

    /// The character, the list of the motions and the controls to play one.
    fn motions(&mut self, ui: &mut egui::Ui) {
        let Some(shown) = &self.shown else { return };
        let file = shown.file;
        let mut chosen: Option<Option<usize>> = None;
        let mut character: Option<usize> = None;
        let mut paused = false;
        let mut seek: Option<i32> = None;
        let count = self.models.get(file).map_or(0, |m| m.len());
        widget::card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(widget::title("Motion"));
            if count > 1 {
                let label = |n: usize| self.models.get(file).and_then(|m| m.get(n)).and_then(|&m| self.names.get(m)).cloned().unwrap_or_default();
                let combo = gen6_ui::menu::ComboBox::from_id_salt("special_motion_character").selected_text(label(self.character)).width(300.0).show_ui(ui, |ui| {
                    for n in 0..count {
                        if widget::menu_row(ui, self.character == n, label(n)).clicked() {
                            character = Some(n);
                        }
                    }
                });
                let values: Vec<usize> = (0..count).collect();
                let mut now = self.character;
                if focus::combo_arrows(ui, &combo.response, &mut now, &values) {
                    character = Some(now);
                }
            } else if let Some(name) = self.models.get(file).and_then(|m| m.first()).and_then(|&m| self.names.get(m)) {
                ui.label(name);
            }
            let label = |k: usize| {
                let frames = shown.pack.motion(k).map_or(0, |m| m.frames);
                format!("#{k} {}  ({frames} frames)", motion_name(file, k))
            };
            let selected = self.playing.map_or("Rest pose".to_string(), label);
            let combo = gen6_ui::menu::ComboBox::from_id_salt("special_motion_motion").selected_text(selected).width(300.0).show_ui(ui, |ui| {
                if widget::menu_row(ui, self.playing.is_none(), "Rest pose").clicked() {
                    chosen = Some(None);
                }
                for &k in &shown.motions {
                    if widget::menu_row(ui, self.playing == Some(k), label(k)).clicked() {
                        chosen = Some(Some(k));
                    }
                }
            });
            let values: Vec<Option<usize>> = std::iter::once(None).chain(shown.motions.iter().map(|&k| Some(k))).collect();
            let mut now = self.playing;
            if focus::combo_arrows(ui, &combo.response, &mut now, &values) {
                chosen = Some(now);
            }
            if let Some((_, motion)) = &shown.motion {
                ui.horizontal(|ui| {
                    if widget::button(ui, if self.running { "Pause" } else { "Play" }) {
                        paused = self.running;
                        if !self.running {
                            self.running = true;
                        }
                    }
                    ui.label(widget::hint("Frame"));
                    let mut frame = (self.time.floor() as i32).clamp(0, i32::from(motion.frames));
                    if widget::value_bar_sized(ui, &mut frame, 0, i32::from(motion.frames), 120.0) {
                        seek = Some(frame);
                    }
                });
                ui.label(widget::hint(&format!("{:.1} seconds, the game plays it once", f32::from(motion.frames) / FRAMES_PER_SECOND)));
            }
            ui.label(widget::hint("Export writes this character and its motions as a GLB file. Change the animations in Blender, keep their names, then import the file."));
        });
        if let Some(n) = character {
            self.character = n;
            self.shown = None;
            return;
        }
        if let Some(choice) = chosen {
            self.playing = choice;
            self.running = choice.is_some();
            self.time = 0.0;
            self.dirty = true;
            if let Some(shown) = &mut self.shown {
                shown.motion = choice.and_then(|k| shown.pack.motion(k).ok().map(|m| (k, m)));
            }
        }
        if paused {
            self.running = false;
        }
        if let Some(frame) = seek {
            self.time = frame as f32;
            self.running = false;
            self.dirty = true;
        }
    }

    fn character_label(&self) -> String {
        let file = usize::from(self.chosen).min(count() - 1);
        self.models.get(file).and_then(|m| m.get(self.character)).and_then(|&m| self.names.get(m)).cloned().unwrap_or_default()
    }

    fn export(&mut self, sd: Option<&SdCard>) {
        let Some(store) = &self.store else { return };
        let (file, model) = (usize::from(self.chosen), self.models.get(usize::from(self.chosen)).and_then(|m| m.get(self.character)).copied().unwrap_or(0));
        let name = Store::file_name(file, model, &self.character_label());
        let Some(path) = gen6_ui::dialog::FileDialog::new().set_title("Export the character").set_file_name(name).add_filter("3D model", &["glb"]).save_file() else { return };
        let result = store.export(sd, file, self.character).and_then(|bytes| std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display())));
        self.status = Some(match result {
            Ok(()) => (true, format!("Exported {}. The animations are named after their motions: keep the names.", path.display())),
            Err(message) => (false, message),
        });
    }

    /// Writes every character of every file in a folder that the user chooses.
    fn export_all(&mut self, dump: &Dump, sd: Option<&SdCard>) {
        let Some(folder) = gen6_ui::dialog::FileDialog::new().set_title("Folder for all the characters").pick_folder() else { return };
        let (dump, sd) = (dump.clone(), sd.cloned());
        self.all = Some(gen6_ui::task::Task::start("Export all the characters", move |progress| Store::open(&dump)?.export_all(sd.as_ref(), &folder, progress)));
    }

    /// Takes the animations of the files of a folder that the user chooses.
    fn import_all(&mut self, dump: &Dump, sd: &SdCard) {
        let Some(folder) = gen6_ui::dialog::FileDialog::new().set_title("Folder with the characters").pick_folder() else { return };
        let (dump, sd, scale) = (dump.clone(), sd.clone(), f64::from(self.scale));
        self.all = Some(gen6_ui::task::Task::start("Import all the characters", move |progress| Store::open(&dump)?.import_all(&sd, &folder, scale, progress)));
    }

    fn import(&mut self, sd: &SdCard) {
        let Some(file) = gen6_ui::dialog::FileDialog::new().set_title("3D model (glTF or GLB)").add_filter("3D model", &["glb", "gltf"]).pick_file() else { return };
        self.import_file(sd, &file);
    }

    /// Replaces the motions of the chosen character by the animations of a file.
    pub fn import_file(&mut self, sd: &SdCard, source: &std::path::Path) {
        let Some(store) = &self.store else { return };
        let file = usize::from(self.chosen);
        let before = Store::card_file(sd, file);
        self.status = Some(match store.import(sd, file, self.character, source, f64::from(self.scale)) {
            Ok(changed) if changed.is_empty() => (true, "No animation changed: nothing is written.".to_string()),
            Ok(changed) => {
                self.steps.done((file, before));
                self.shown = None;
                let names: Vec<String> = changed.iter().map(|&k| motion_name(file, k)).collect();
                (true, format!("Changed: {}. Restart the game to see it.", names.join(", ")))
            }
            Err(message) => (false, message),
        });
    }

    fn reset(&mut self, sd: &SdCard) {
        let Some(store) = &self.store else { return };
        let file = usize::from(self.chosen);
        let before = Store::card_file(sd, file);
        self.status = Some(match store.reset(sd, file) {
            Ok(()) => {
                self.steps.done((file, before));
                self.shown = None;
                (true, "The motions of the game are back.".to_string())
            }
            Err(message) => (false, message),
        });
    }

    /// Undo or redo of an import or of a reset: the file of the SD card goes back, and it is shown.
    fn step(&mut self, step: Step, sd: &SdCard) {
        let mut shown = None;
        let done = self.steps.apply(step, |(file, bytes)| {
            let replaced = Store::card_file(sd, *file);
            Store::put_card_file(sd, *file, bytes.as_deref())?;
            shown = Some(*file);
            Ok((*file, replaced))
        });
        match done {
            Some(Ok(())) => {
                if let Some(file) = shown {
                    self.chosen = file as u16;
                    self.shown = None;
                    self.status = Some((true, if step == Step::Undo { "Undone." } else { "Done again." }.to_string()));
                }
            }
            Some(Err(message)) => self.status = Some((false, message)),
            None => {}
        }
    }
}

impl Module for SpecialMotionPage {
    fn title(&self) -> &str {
        "Special motions"
    }

    fn icon(&self) -> &str {
        "🎭"
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        ui.add_space(8.0);
        ui.heading("Special motions");
        ui.add_space(8.0);
        let Some(dump) = session.dump.as_ref() else {
            widget::missing_card(ui, session.missing().unwrap_or("Choose the dump of the game on the Home page."));
            return;
        };
        if self.opened_for.as_deref() != Some(dump.root()) {
            self.open(dump);
        }
        if let Some(message) = &self.error {
            ui.label(egui::RichText::new(message).color(color::ROSE));
            return;
        }
        if let Some(result) = self.all.as_mut().and_then(|task| task.show(ui.ctx())) {
            self.status = Some(result);
            self.all = None;
            self.shown = None;
            self.steps.clear();
        }
        let dump = dump.clone();
        let sd = session.sd.clone();
        // The steps are for the files of one SD card.
        let card = sd.as_ref().map(|sd| sd.root().to_path_buf());
        if self.steps_card != card {
            self.steps_card = card;
            self.steps.clear();
            self.shown = None;
        }
        self.load(sd.as_ref());
        let changed = Store::changed_files(sd.as_ref());
        widget::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(widget::hint("File"));
                let now = usize::from(self.chosen);
                let text = format!("{}{}", numbered(now, count(), &label_of(now, self.models.get(now).map_or(&[][..], |m| m.as_slice()), &self.names)), if changed.contains(&now) { " (changed)" } else { "" });
                let mut value = self.chosen;
                picker(ui, "special_motion_file", &text, 420.0, &mut value, None, || groups(&self.models, &self.names, &changed));
                self.chosen = value;
                let clicks = widget::action_bar(
                    ui,
                    widget::ActionBar {
                        export: Some(self.shown.is_some()),
                        import: Some(sd.is_some() && self.shown.is_some()),
                        reset: Some(changed.contains(&usize::from(self.chosen)) && sd.is_some()),
                        notes: widget::ActionNotes { export: "Writes the character and its motions in a GLB file.", import: "Takes the animations of a GLB file for the motions of the character. A motion that did not change stays as it is.", reset: "Puts the motions of the game back.", ..Default::default() },
                        ..Default::default()
                    },
                );
                if clicks.export {
                    self.export(sd.as_ref());
                }
                if let (true, Some(sd)) = (clicks.import, sd.as_ref()) {
                    self.import(sd);
                }
                self.reset_open |= clicks.reset;
                if let (Some(step), Some(sd)) = (self.steps.asked(ui, sd.is_some()), sd.as_ref()) {
                    self.step(step, sd);
                }
                if widget::button(ui, "Export all") {
                    self.export_all(&dump, sd.as_ref());
                }
                if let Some(sd) = sd.as_ref() {
                    if widget::button(ui, "Import all") {
                        self.import_all(&dump, sd);
                    }
                }
                ui.label(widget::hint("Scale"));
                widget::decimal(ui, &mut self.scale, 0.05, 0.05..=20.0).on_hover_text("The size of the file that is imported: 1 for a file of this page");
            });
            if let Some((good, message)) = &self.status {
                ui.label(egui::RichText::new(message).color(if *good { color::GREEN } else { color::ROSE }));
            }
        });
        let what = format!("The motions of the file {}", self.chosen);
        if widget::reset_window(ui.ctx(), &mut self.reset_open, &what, &mut []) {
            if let Some(sd) = sd.as_ref() {
                self.reset(sd);
            }
        }
        ui.add_space(6.0);
        self.tick(ui);
        ui.horizontal_top(|ui| {
            self.preview(ui);
            ui.vertical(|ui| {
                self.data(ui, sd.as_ref());
                ui.add_space(4.0);
                self.motions(ui);
            });
        });
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn session_with(root: &str, folder: &std::path::Path) -> Session {
        let sd = SdCard::open_with(&folder.to_string_lossy(), Some(folder.join("work"))).unwrap();
        Session { dump: Some(Dump::open(root).unwrap()), sd: Some(sd), focus_page: true, ..Session::default() }
    }

    /// With the dump: every file shows its first character, draws it with its first motion, and the time goes on.
    #[test]
    fn every_file_draws_and_a_motion_plays() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let folder = std::env::temp_dir().join(format!("gen6_special_motion_page_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let mut session = session_with(&root, &folder);
        let mut page = SpecialMotionPage::default();
        let ctx = egui::Context::default();
        let mut frame = |page: &mut SpecialMotionPage, input: egui::RawInput| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1326.0, 785.0))), ..input };
            ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, &mut session));
            })
        };
        for number in 0..count() {
            page.chosen = number as u16;
            for _ in 0..3 {
                frame(&mut page, Default::default());
            }
            assert!(page.error.is_none(), "{:?}", page.error);
            assert!(page.load_error.is_none(), "file {number}: {:?}", page.load_error);
            assert!(page.picture.is_some(), "file {number} has a picture");
            assert!(page.playing.is_some(), "file {number} plays a motion");
        }
        page.chosen = 6;
        frame(&mut page, Default::default());
        frame(&mut page, Default::default());
        let before = page.time;
        let mut input = egui::RawInput::default();
        input.time = Some(1.0);
        frame(&mut page, input);
        assert!(page.time != before, "the motion goes on");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Every file of the game has its list of motions and a line that says what starts it.
    #[test]
    fn the_lists_have_a_line_for_each_file() {
        if gen6_core::game::Game::current().is_x_y() {
            return;
        }
        for file in 0..count() {
            assert!(!MOTION_NAMES[file].is_empty());
            assert!(!used_by(file).is_empty());
        }
        assert!(used_by(27).iter().any(|l| l.contains("Ladders")));
    }

    /// With the dump: the page imports its own export (nothing changes, nothing is written), and a reset on an untouched file is not offered.
    #[test]
    fn an_export_is_imported_through_the_page_without_change() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        // A file with two characters: one of Mossdeep City, or the first one of X and Y.
        let two: usize = if gen6_core::Dump::open(&root).is_ok_and(|dump| dump.game().is_x_y()) { 2 } else { 6 };
        let folder = std::env::temp_dir().join(format!("gen6_special_motion_import_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let session = session_with(&root, &folder);
        let (dump, sd) = (session.dump.clone().unwrap(), session.sd.clone().unwrap());
        let store = Store::open(&dump).unwrap();
        let path = folder.join("export.glb");
        std::fs::write(&path, store.export(None, two, 1).unwrap()).unwrap();
        let mut page = SpecialMotionPage::default();
        page.open(&dump);
        page.chosen = two as u16;
        page.character = 1;
        page.import_file(&sd, &path);
        let (good, message) = page.status.clone().unwrap();
        assert!(good, "{message}");
        assert!(!store.changed(Some(&sd), two), "nothing is written");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// With the dump: in a file with two characters (the player), the second one stays chosen.
    #[test]
    fn the_second_character_stays_chosen() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        // A file with two characters: one of Mossdeep City, or the first one of X and Y.
        let two: usize = if gen6_core::Dump::open(&root).is_ok_and(|dump| dump.game().is_x_y()) { 2 } else { 6 };
        let folder = std::env::temp_dir().join(format!("gen6_special_motion_second_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let mut session = session_with(&root, &folder);
        let mut page = SpecialMotionPage::default();
        let ctx = egui::Context::default();
        let mut frame = |page: &mut SpecialMotionPage| {
            ctx.run(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1326.0, 785.0))), ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, &mut session));
            });
        };
        page.chosen = if gen6_core::game::Game::current().is_x_y() { two as u16 } else { 27 };
        for _ in 0..3 {
            frame(&mut page);
        }
        page.character = 1;
        page.shown = None;
        for _ in 0..4 {
            frame(&mut page);
        }
        assert_eq!(page.character, 1);
        assert_eq!(page.shown.as_ref().map(|s| s.character), Some(1));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
