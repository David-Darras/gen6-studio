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

//! The Soaring page: a model on the left, its animations and its data on the right.

use crate::store::{Loaded, Piece, Store, COUNT, PIECES};
use gen6_core::model::Texture;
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
/// A model with more vertices than this is drawn without the smoothing of its edges, to stay fast.
const BIG_MODEL: usize = 60_000;
/// The frames of an animation each second.
const FRAMES_PER_SECOND: f32 = 30.0;

/// The model that is shown.
struct Shown {
    piece: usize,
    loaded: Loaded,
    /// The frame of the picture: the model is not drawn bigger or smaller when an animation moves it.
    frame: ([f32; 3], f32),
    vertices: usize,
}

pub struct SoaringPage {
    opened_for: Option<PathBuf>,
    store: Option<Store>,
    error: Option<String>,
    chosen: u16,
    shown: Option<Shown>,
    load_error: Option<String>,
    camera: Camera,
    picture: Option<egui::TextureHandle>,
    dirty: bool,
    retired: Retired,
    /// The animation that plays, as a place in the animations of the model.
    animation: Option<usize>,
    running: bool,
    /// The frame of the animation, with its part after the point.
    time: f32,
    status: Option<(bool, String)>,
    /// The scale of an import.
    scale: f32,
    reset_open: bool,
    /// Undo and redo of the imports and the resets: the model, and the file of the SD card as it was.
    steps: Steps<(usize, Option<Vec<u8>>)>,
    steps_card: Option<PathBuf>,
    /// The export or the import of all the models, while it runs.
    all: Option<gen6_ui::task::Task>,
}

impl Default for SoaringPage {
    fn default() -> Self {
        SoaringPage {
            opened_for: None,
            store: None,
            error: None,
            chosen: 0,
            shown: None,
            load_error: None,
            camera: Camera::default(),
            picture: None,
            dirty: true,
            retired: Retired::default(),
            animation: None,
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

/// The lists of the models: the groups of `PIECES`, in the order of the first model of each.
fn groups(changed: &[usize]) -> Vec<Group> {
    let mut titles: Vec<&str> = Vec::new();
    for piece in PIECES {
        if !titles.contains(&piece.group) {
            titles.push(piece.group);
        }
    }
    titles
        .into_iter()
        .map(|title| Group {
            title: title.to_string(),
            entries: PIECES.iter().enumerate().filter(|(_, p)| p.group == title).map(|(n, p)| (n as u16, format!("{}{}", numbered(n, COUNT, p.name), if changed.contains(&n) { " (changed)" } else { "" }))).collect(),
        })
        .collect()
}

/// The words that the list of the animations shows for the name of an animation: its last word, without the "pm" that the names of the
/// Pokémon have.
fn short_name(name: &str) -> String {
    let last = name.rsplit('_').next().unwrap_or(name);
    match last.strip_prefix("pm") {
        Some(rest) if rest.starts_with(|c: char| c.is_ascii_lowercase()) => rest.to_string(),
        _ => last.to_string(),
    }
}

impl SoaringPage {
    fn open(&mut self, dump: &Dump) {
        self.opened_for = Some(dump.root().to_path_buf());
        self.shown = None;
        self.steps.clear();
        match Store::open(dump) {
            Ok(store) => (self.store, self.error) = (Some(store), None),
            Err(message) => (self.store, self.error) = (None, Some(message)),
        }
    }

    fn piece(&self) -> Piece {
        PIECES[usize::from(self.chosen).min(COUNT - 1)]
    }

    /// Reads the model that is chosen, when it is not read yet. The animation of waiting starts when the model has one.
    fn load(&mut self, sd: Option<&SdCard>) {
        if self.shown.as_ref().is_some_and(|shown| shown.piece == usize::from(self.chosen)) {
            return;
        }
        self.shown = None;
        self.load_error = None;
        // The map of the sky is flat: it is seen from above.
        let outline = self.camera.outline;
        self.camera = Camera { outline, pitch: if self.piece().name == "Sky map" { 0.8 } else { Camera::default().pitch }, ..Camera::default() };
        self.dirty = true;
        self.time = 0.0;
        self.animation = None;
        let Some(store) = &self.store else { return };
        match store.load(sd, self.piece()) {
            Ok(loaded) => {
                let frame = frame_of(std::slice::from_ref(&loaded.model));
                let vertices = loaded.model.meshes.iter().map(|m| m.vertices.len()).sum();
                self.animation = loaded.animations.iter().position(|a| short_name(&a.name).starts_with("wait01")).or(if loaded.animations.is_empty() { None } else { Some(0) });
                self.running = self.animation.is_some();
                self.shown = Some(Shown { piece: usize::from(self.chosen), loaded, frame, vertices });
            }
            Err(message) => self.load_error = Some(message),
        }
    }

    /// Moves the animation on by the time of the frame.
    fn tick(&mut self, ui: &egui::Ui) {
        let (Some(shown), Some(number), true) = (&self.shown, self.animation, self.running) else { return };
        let Some(animation) = shown.loaded.animations.get(number) else { return };
        let length = animation.frames.max(1.0) + 1.0;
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
                let textures: &HashMap<String, Texture> = &shown.loaded.textures;
                let posed;
                let model = match self.animation.and_then(|n| shown.loaded.animations.get(n)) {
                    Some(animation) => {
                        posed = posed_by_values(&shown.loaded.model, &animation.values(&shown.loaded.model.bones, self.time));
                        &posed
                    }
                    None => &shown.loaded.model,
                };
                let factor = if shown.vertices > BIG_MODEL { 1 } else { 2 };
                let pixels = render_framed_at(model, textures, &self.camera, shown.frame, SIZE, SIZE, factor);
                let image = egui::ColorImage::from_rgba_unmultiplied([SIZE, SIZE], &pixels);
                if let Some(old) = self.picture.take() {
                    self.retired.keep(old);
                }
                self.picture = Some(gen6_ui::textures::load(ui.ctx(), "soaring_view", image, egui::TextureOptions::LINEAR));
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

    /// What is known of the model: where it is in the game, what it holds.
    fn data(&mut self, ui: &mut egui::Ui, sd: Option<&SdCard>) {
        let piece = self.piece();
        widget::card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(widget::title(piece.name));
            ui.label(widget::hint(piece.note));
            if widget::checkbox(ui, &mut self.camera.outline, "Outline").changed() {
                self.dirty = true;
            }
            ui.add_space(4.0);
            let Some(shown) = &self.shown else { return };
            let loaded = &shown.loaded;
            let triangles: usize = loaded.model.meshes.iter().map(|m| m.triangles.len()).sum();
            ui.label(format!("Archive {}, file {}, part {}: {} KB", piece.archive, piece.file, piece.part, loaded.size / 1024));
            ui.label(format!("{} bones, {} meshes, {} triangles, {} materials", loaded.model.bones.len(), loaded.model.meshes.len(), triangles, loaded.model.materials.len()));
            let mut pictures: Vec<String> = loaded.textures.values().map(|t| format!("{} ({}x{})", t.name, t.width, t.height)).collect();
            pictures.sort();
            ui.label(format!("Pictures: {}", pictures.join(", ")));
            if loaded.model.bones.is_empty() {
                ui.label(widget::hint("This model has no bone: it can be seen and exported, not replaced."));
            } else {
                ui.label(widget::hint("An import keeps the bones and the animations. A model that weighs more than twice the old one is refused: the game could freeze."));
            }
            if sd.is_some() {
                ui.label(widget::hint(&format!("On the SD card: {}", crate::store::path(piece.archive, piece.file))));
            }
        });
    }

    /// The list of the animations and the controls to play one.
    fn animations(&mut self, ui: &mut egui::Ui) {
        let Some(shown) = &self.shown else { return };
        let animations = &shown.loaded.animations;
        let mut chosen: Option<Option<usize>> = None;
        let mut paused = false;
        let mut seek: Option<i32> = None;
        widget::card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(widget::title("Animation"));
            if animations.is_empty() {
                ui.label(widget::hint("No animation moves the bones of this model."));
                return;
            }
            let label = |n: usize| {
                let a = &animations[n];
                format!("{}  ({} frames{})", short_name(&a.name), a.frames, if a.looped { ", loop" } else { "" })
            };
            let selected = self.animation.map_or("Rest pose".to_string(), label);
            let combo = gen6_ui::menu::ComboBox::from_id_salt("soaring_animation").selected_text(selected).width(300.0).height(360.0).show_ui(ui, |ui| {
                if widget::menu_row(ui, self.animation.is_none(), "Rest pose").clicked() {
                    chosen = Some(None);
                }
                for n in 0..animations.len() {
                    if widget::menu_row(ui, self.animation == Some(n), label(n)).clicked() {
                        chosen = Some(Some(n));
                    }
                }
            });
            // The arrows go to the animation before or after (the rest pose is the first).
            let values: Vec<Option<usize>> = std::iter::once(None).chain((0..animations.len()).map(Some)).collect();
            let mut now = self.animation;
            if focus::combo_arrows(ui, &combo.response, &mut now, &values) {
                chosen = Some(now);
            }
            if let Some(animation) = self.animation.and_then(|n| animations.get(n)) {
                ui.horizontal(|ui| {
                    if widget::button(ui, if self.running { "Pause" } else { "Play" }) {
                        paused = self.running;
                        if !self.running {
                            self.running = true;
                        }
                    }
                    ui.label(widget::hint("Frame"));
                    let mut frame = (self.time.floor() as i32).clamp(0, animation.frames as i32);
                    if widget::value_bar_sized(ui, &mut frame, 0, animation.frames as i32, 120.0) {
                        seek = Some(frame);
                    }
                });
                ui.label(widget::hint(&format!("{} bones move, {:.1} seconds{}", animation.tracks.len(), animation.frames / FRAMES_PER_SECOND, if animation.looped { ", the game plays it again and again" } else { "" })));
            }
        });
        if let Some(choice) = chosen {
            self.animation = choice;
            self.running = choice.is_some();
            self.time = 0.0;
            self.dirty = true;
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

    fn export(&mut self, sd: Option<&SdCard>) {
        let Some(store) = &self.store else { return };
        let piece = self.piece();
        let name = Store::file_name(usize::from(self.chosen), piece);
        let Some(path) = gen6_ui::dialog::FileDialog::new().set_title("Export the model").set_file_name(name).add_filter("3D model", &["glb"]).save_file() else { return };
        let result = store.export(sd, piece).and_then(|file| std::fs::write(&path, file).map_err(|e| format!("{}: {e}", path.display())));
        self.status = Some(match result {
            Ok(()) => (true, format!("Exported {}. The file has the animations of the model.", path.display())),
            Err(message) => (false, message),
        });
    }

    /// Writes every model in a folder that the user chooses.
    fn export_all(&mut self, dump: &Dump, sd: Option<&SdCard>) {
        let Some(folder) = gen6_ui::dialog::FileDialog::new().set_title("Folder for all the models").pick_folder() else { return };
        let (dump, sd) = (dump.clone(), sd.cloned());
        self.all = Some(gen6_ui::task::Task::start("Export all the models", move |progress| Store::open(&dump)?.export_all(sd.as_ref(), &folder, progress)));
    }

    /// Takes the models of the files of a folder that the user chooses.
    fn import_all(&mut self, dump: &Dump, sd: &SdCard) {
        let Some(folder) = gen6_ui::dialog::FileDialog::new().set_title("Folder with the models").pick_folder() else { return };
        let (dump, sd, scale) = (dump.clone(), sd.clone(), f64::from(self.scale));
        self.all = Some(gen6_ui::task::Task::start("Import all the models", move |progress| Store::open(&dump)?.import_all(&sd, &folder, scale, progress)));
    }

    fn import(&mut self, sd: &SdCard) {
        let Some(file) = gen6_ui::dialog::FileDialog::new().set_title("3D model (glTF or GLB)").add_filter("3D model", &["glb", "gltf"]).pick_file() else { return };
        self.import_file(sd, &file);
    }

    /// Replaces the chosen model by the one of a file.
    fn import_file(&mut self, sd: &SdCard, file: &std::path::Path) {
        let Some(store) = &self.store else { return };
        let piece = self.piece();
        let before = Store::card_file(sd, piece);
        self.status = Some(match store.import(sd, piece, file, f64::from(self.scale)) {
            Ok(()) => {
                self.steps.done((usize::from(self.chosen), before));
                self.shown = None;
                (true, "The model is changed. Restart the game to see it.".to_string())
            }
            Err(message) => (false, message),
        });
    }

    fn reset(&mut self, sd: &SdCard) {
        let Some(store) = &self.store else { return };
        let piece = self.piece();
        let before = Store::card_file(sd, piece);
        self.status = Some(match store.reset(sd, piece) {
            Ok(()) => {
                self.steps.done((usize::from(self.chosen), before));
                self.shown = None;
                (true, "The model of the game is back.".to_string())
            }
            Err(message) => (false, message),
        });
    }

    /// Undo or redo of an import or of a reset: the file of the SD card goes back, and its model is shown.
    fn step(&mut self, step: Step, sd: &SdCard) {
        let mut shown = None;
        let done = self.steps.apply(step, |(number, file)| {
            let piece = PIECES[*number];
            let replaced = Store::card_file(sd, piece);
            Store::put_card_file(sd, piece, file.as_deref())?;
            shown = Some(*number);
            Ok((*number, replaced))
        });
        match done {
            Some(Ok(())) => {
                if let Some(number) = shown {
                    self.chosen = number as u16;
                    self.shown = None;
                    self.status = Some((true, if step == Step::Undo { "Undone." } else { "Done again." }.to_string()));
                }
            }
            Some(Err(message)) => self.status = Some((false, message)),
            None => {}
        }
    }
}

impl Module for SoaringPage {
    fn in_game(&self) -> bool {
        !gen6_core::game::Game::current().is_x_y()
    }

    fn title(&self) -> &str {
        "Soaring"
    }

    fn icon(&self) -> &str {
        "🛩"
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        ui.add_space(8.0);
        ui.heading("Soaring");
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
            // The files of the SD card are read again, and the steps are for the files from before.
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
        let changed: Vec<usize> = match &self.store {
            Some(store) => (0..COUNT).filter(|&n| store.changed(sd.as_ref(), PIECES[n])).collect(),
            None => Vec::new(),
        };
        widget::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(widget::hint("Model"));
                let piece = self.piece();
                let now = usize::from(self.chosen);
                let text = format!("{}{}", numbered(now, COUNT, piece.name), if changed.contains(&now) { " (changed)" } else { "" });
                let mut value = self.chosen;
                picker(ui, "soaring_model", &text, 280.0, &mut value, None, || groups(&changed));
                self.chosen = value;
                let has_bones = self.shown.as_ref().is_some_and(|s| !s.loaded.model.bones.is_empty());
                let clicks = widget::action_bar(
                    ui,
                    widget::ActionBar {
                        export: Some(self.shown.is_some()),
                        import: Some(sd.is_some() && has_bones),
                        reset: Some(changed.contains(&usize::from(self.chosen)) && sd.is_some()),
                        notes: widget::ActionNotes { export: "Writes the model and its animations in a GLB file.", import: "Replaces the model with the one of a glTF or GLB file. The new model needs the bones of the old one.", reset: "Puts the model of the game back.", ..Default::default() },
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
                widget::decimal(ui, &mut self.scale, 0.05, 0.05..=20.0).on_hover_text("The size of an imported model");
            });
            if let Some((good, message)) = &self.status {
                ui.label(egui::RichText::new(message).color(if *good { color::GREEN } else { color::ROSE }));
            }
        });
        let what = format!("The model {}", self.piece().name);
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
                self.animations(ui);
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

    #[test]
    fn the_names_of_the_animations_are_short() {
        assert_eq!(short_name("pm0380a_00_fi01_pmwait01"), "wait01");
        assert_eq!(short_name("rstr0001_00_fi52_speedup01"), "speedup01");
        assert_eq!(short_name("camome"), "camome");
    }

    /// With the dump: every model draws, and an animation plays.
    #[test]
    fn every_model_draws_and_an_animation_plays() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        // X and Y have no flight over the region.
        if gen6_core::Dump::open(&root).is_ok_and(|dump| dump.game().is_x_y()) {
            return;
        }
        let folder = std::env::temp_dir().join(format!("gen6_soaring_page_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let mut session = session_with(&root, &folder);
        let mut page = SoaringPage::default();
        let ctx = egui::Context::default();
        let mut frame = |page: &mut SoaringPage, input: egui::RawInput| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1326.0, 785.0))), ..input };
            ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, &mut session));
            })
        };
        for number in 0..COUNT {
            page.chosen = number as u16;
            for _ in 0..3 {
                frame(&mut page, Default::default());
            }
            assert!(page.error.is_none(), "{:?}", page.error);
            assert!(page.load_error.is_none(), "{}: {:?}", PIECES[number].name, page.load_error);
            assert!(page.picture.is_some(), "{} has a picture", PIECES[number].name);
        }
        // Latias plays its animation of waiting at once, and the time goes on.
        page.chosen = 0;
        frame(&mut page, Default::default());
        frame(&mut page, Default::default());
        let number = page.animation.expect("Latias waits");
        assert!(short_name(&page.shown.as_ref().unwrap().loaded.animations[number].name).starts_with("wait01"));
        let before = page.time;
        let mut input = egui::RawInput::default();
        input.time = Some(1.0);
        frame(&mut page, input);
        assert!(page.time != before, "the animation goes on");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// With the dump: the keys reach the buttons of the bar and the list of the animations; the arrows choose an animation.
    #[test]
    fn the_keys_reach_the_buttons_and_the_animations() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        // X and Y have no flight over the region.
        if gen6_core::Dump::open(&root).is_ok_and(|dump| dump.game().is_x_y()) {
            return;
        }
        let folder = std::env::temp_dir().join(format!("gen6_soaring_keys_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let mut session = session_with(&root, &folder);
        let mut page = SoaringPage::default();
        let ctx = egui::Context::default();
        let screen = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1326.0, 785.0)));
        let mut frame = |page: &mut SoaringPage, events: Vec<egui::Event>| {
            ctx.run(egui::RawInput { screen_rect: screen, events, ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    widget::update_navigation(ui);
                    page.ui(ui, &mut session);
                });
            })
        };
        let mut output = frame(&mut page, Vec::new());
        for _ in 0..3 {
            output = frame(&mut page, Vec::new());
        }
        let texts = |output: &egui::FullOutput, wanted: &str| -> Vec<egui::Pos2> {
            output.shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text().starts_with(wanted) => Some(text.pos + text.galley.size() / 2.0),
                _ => None,
            }).collect()
        };
        let stops = ctx.data(|d| d.get_temp::<Vec<widget::FocusableWidget>>(egui::Id::new("gen6_focusable_widgets"))).unwrap_or_default();
        for word in ["Export", "Export all", "Pause"] {
            let places = texts(&output, word);
            assert!(!places.is_empty(), "{word} is drawn");
            assert!(places.iter().any(|&at| stops.iter().any(|stop| stop.rect.contains(at))), "{word} is a stop of the keyboard");
        }
        // The list of the animations: Down chooses the next animation.
        let wait = texts(&output, "wait01")[0];
        let combo = stops.iter().find(|stop| stop.rect.contains(wait)).expect("the list of the animations is a stop").id;
        let first = page.animation;
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("gen6_active_widget"), combo));
        let down = egui::Event::Key { key: egui::Key::ArrowDown, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
        frame(&mut page, vec![down]);
        frame(&mut page, Vec::new());
        assert!(page.animation != first, "Down chooses another animation");
        let _ = std::fs::remove_dir_all(&folder);
    }
}
