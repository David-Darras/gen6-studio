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

//! The "Create" tab: the cards of a scene, their settings, and the preview. The preview runs the script that the cards make,
//! as the game will. Each change is saved at once.

use crate::draft::{self, Answer, Card, Draft, Orbit, TILE};
use crate::run::{self, Scene};
use crate::{actors, speaker, ScenePage};
use gen6_core::text::LANGUAGES;
use gen6_core::{Dump, SdCard};
use gen6_script::build::{add_script, replace_script};
use gen6_ui::picker::{picker, Group};
use gen6_ui::theme::color;
use gen6_ui::{egui, widget, Session};

/// The lines of the preview that are not in the texts of the game: this number plus the place of the card.
const PREVIEW_LINE: usize = 100_000;

#[derive(Default)]
pub struct Editor {
    pub draft: Draft,
    sd: Option<SdCard>,
    /// The map and the script of `draft`.
    of: Option<(u16, u16)>,
    /// True when the SD card has this scene.
    saved: bool,
    dirty: bool,
    pub(crate) selected: usize,
    /// The questions and answers that are open, from the scene: the cards shown are the ones of the last answer.
    path: Vec<(usize, usize)>,
    /// The user accepts to lose the changes made to the script outside of this page.
    replace: bool,
    /// The words of the lines of the preview.
    preview_lines: Vec<Vec<String>>,
    /// The names that the lists offer, read once.
    names: Option<Names>,
    /// The view of the map when no camera card gives it.
    view: Option<Orbit>,
    pub(crate) error: Option<String>,
}

/// The musics, the sounds and the trainers of the game, each with its number.
#[derive(Default)]
struct Names {
    musics: Vec<(i32, String)>,
    sounds: Vec<(i32, String)>,
    trainers: Vec<(i32, String)>,
}

impl Names {
    fn read(dump: &Dump, sd: &SdCard) -> Names {
        let folder = dump.root().join("sound");
        let musics = gen6_music::musics(&folder).into_iter().map(|(id, name)| (id as i32, name)).collect();
        let sounds = gen6_music::sound_names::effects(&folder).into_iter().map(|s| (s.id as i32, s.name)).collect();
        let mut trainers = Vec::new();
        if let Ok(mut store) = gen6_trainer::store::Store::open(dump) {
            for id in 1..gen6_core::trainer::trainer_count() {
                let class = store.trainer(Some(sd), id).map_or(0, |t| usize::from(t.0.class));
                let class = store.line(Some(sd), ENGLISH, gen6_core::trainer::CLASS_NAMES, class);
                let name = store.line(Some(sd), ENGLISH, gen6_core::trainer::TRAINER_NAMES, id);
                trainers.push((id as i32, format!("{class} {name}")));
            }
        }
        Names { musics, sounds, trainers }
    }
}

const ENGLISH: usize = 2;

/// A list of the game chosen by name. A number that the list does not have stays shown as a number.
fn named(ui: &mut egui::Ui, id: &str, value: &mut i32, entries: &[(i32, String)]) -> bool {
    let mut held = entries.iter().position(|e| e.0 == *value).map_or(u16::MAX, |k| k as u16);
    let shown = entries.get(usize::from(held)).map_or_else(|| format!("Number {value}"), |e| e.1.clone());
    let changed = picker(ui, id, &shown, 260.0, &mut held, None, || vec![Group { title: String::new(), entries: entries.iter().enumerate().map(|(k, e)| (k as u16, e.1.clone())).collect() }]);
    if let Some(entry) = entries.get(usize::from(held)) {
        *value = entry.0;
    }
    changed
}

/// A number of the settings of a card. True when it changed.
fn number(ui: &mut egui::Ui, name: &str, value: &mut f32, step: f32, range: std::ops::RangeInclusive<f32>) -> bool {
    ui.label(name);
    widget::decimal(ui, value, step, range).changed()
}

fn whole(ui: &mut egui::Ui, name: &str, value: &mut i32) -> bool {
    let mut held = *value as f32;
    let changed = number(ui, name, &mut held, 1.0, -500.0..=20000.0);
    *value = held.round() as i32;
    changed
}

/// A list of values with their names.
fn choose(ui: &mut egui::Ui, id: &str, value: &mut i32, entries: Vec<(u16, String)>) -> bool {
    let mut held = *value as u16;
    let shown = entries.iter().find(|e| e.0 == held).map_or_else(|| if *value < 0 { "Choose…".to_string() } else { held.to_string() }, |e| e.1.clone());
    let changed = picker(ui, id, &shown, 170.0, &mut held, None, || vec![Group { title: String::new(), entries: entries.clone() }]);
    *value = i32::from(held);
    changed
}

const FACINGS: [&str; 4] = ["Up", "Down", "Left", "Right"];

/// The cards at the end of a path of questions and answers.
fn at_path<'a>(cards: &'a mut Vec<Card>, path: &[(usize, usize)]) -> &'a mut Vec<Card> {
    let Some(&(card, answer)) = path.first() else { return cards };
    let found = matches!(cards.get(card), Some(Card::Question { answers, .. }) if answer < answers.len());
    if !found {
        return cards;
    }
    match &mut cards[card] {
        Card::Question { answers, .. } => at_path(&mut answers[answer].cards, &path[1..]),
        _ => unreachable!(),
    }
}

/// The cards of a preview: the ones before the card at `selected` of the path (all of them with `usize::MAX`), and the answers
/// that the path takes. `questions` counts the questions that come first.
fn cut(cards: &[Card], path: &[(usize, usize)], selected: usize, questions: &mut usize, answers_of: &mut Vec<(usize, i32)>) -> Vec<Card> {
    let end = path.first().map_or_else(|| selected.saturating_add(1), |p| p.0 + 1).min(cards.len());
    let mut out = Vec::new();
    for (place, card) in cards[..end].iter().enumerate() {
        let mut card = card.clone();
        if let Card::Question { yes_no, answers } = &mut card {
            let taken = path.first().filter(|p| p.0 == place).map(|p| p.1);
            if let Some(taken) = taken {
                answers_of.push((*questions, draft::answer_value(*yes_no, taken)));
            }
            *questions += 1;
            for (k, answer) in answers.iter_mut().enumerate() {
                answer.cards = if taken == Some(k) { cut(&answer.cards, &path[1..], selected, questions, answers_of) } else { Vec::new() };
            }
        }
        out.push(card);
    }
    out
}

impl ScenePage {
    /// The characters that a card can name: the player, then the ones of the map.
    fn people(&self) -> Vec<(u16, String)> {
        let mut people = vec![(255, speaker(255))];
        if let Some(cast) = &self.cast {
            people.extend(cast.people.iter().map(|p| (p.number, speaker(i32::from(p.number)))));
        }
        people
    }

    /// The tile and the height of a character before the scene, or of the middle of the view.
    fn place(&self, number: i32) -> (i32, i32, i32) {
        let found = self.cast.as_ref().and_then(|cast| cast.people.iter().find(|p| i32::from(p.number) == number).or_else(|| cast.people.iter().find(|p| p.script == self.script)));
        found.map_or((0, 0, 0), |p| (i32::from(p.x), (p.height / TILE).round() as i32, i32::from(p.z)))
    }

    fn new_card(&self, kind: usize) -> Card {
        let (column, level, row) = self.place(255);
        match kind {
            0 => Card::Say { character: 255, texts: vec![String::new(); LANGUAGES.len()], line: None },
            1 => Card::Camera { orbit: self.editor.view.unwrap_or_else(|| Orbit::over(column as f32 + 0.5, row as f32 + 0.5, level as f32 * TILE)), seconds: 1.0 },
            2 => Card::CameraBack,
            3 => Card::Walk { character: 255, column, level, row: row + 2 },
            4 => Card::Turn { character: 255, facing: actors::DOWN },
            5 => Card::Show { character: 255, visible: true },
            6 => Card::Wait { seconds: 1.0 },
            7 => Card::Fade { out: true, seconds: 0.5 },
            8 => Card::Sound { sound: 0x60000 },
            9 => Card::Cry { species: 25, form: 0 },
            10 => Card::Music { music: 65566, seconds: 0.5 },
            11 => Card::MusicBack { seconds: 1.0 },
            12 => Card::Item { item: 17, count: 1 },
            13 => Card::Battle { trainer: 1 },
            14 => Card::Travel { map: i32::from(self.map), column, level, row, facing: actors::DOWN },
            _ => Card::Question { yes_no: true, answers: vec![Answer::empty(), Answer::empty()] },
        }
    }

    /// Plays the cards up to the selected one, or all of them, as the script of the game will.
    fn preview_scene(&mut self, dump: &Dump, sd: &SdCard, all: bool) -> Result<Scene, String> {
        let (_, mut amx) = draft::base_script(dump, sd, self.map, true)?;
        let selected = if all { usize::MAX } else { self.editor.selected };
        let path = if all { &[][..] } else { &self.editor.path[..] };
        let (mut questions, mut answers) = (0, Vec::new());
        let mut cards = if all { self.editor.draft.cards.clone() } else { cut(&self.editor.draft.cards, path, selected, &mut questions, &mut answers) };
        let mut lines = Vec::new();
        draft::lines_of(&mut cards, &mut lines);
        self.editor.preview_lines.clear();
        for (words, line) in lines {
            *line = Some(PREVIEW_LINE + self.editor.preview_lines.len());
            self.editor.preview_lines.push(words.clone());
        }
        if self.editor.draft.new_script {
            add_script(&mut amx, self.script)?;
        }
        replace_script(&mut amx, self.script, &draft::ops(&cards))?;
        let start = gen6_script::script_numbers(&amx).into_iter().find(|s| s.0 == self.script).ok_or("The script is not found.")?.1;
        let mut inputs = run::Inputs { map: usize::from(self.map), ..self.inputs.clone() };
        if !all {
            inputs.answers = answers.into_iter().collect();
        }
        if let Some(cast) = self.cast.as_ref().filter(|cast| cast.map == usize::from(self.map)) {
            inputs.people = crate::people(cast, self.script, &inputs);
            // Nothing says where the player is: the preview puts them in front of the first character.
            if let Some(first) = cast.people.first() {
                let player = crate::actors::Pose { x: f32::from(first.x) + 0.5, z: f32::from(first.z) + 1.5, height: first.height, facing: actors::UP, visible: true };
                inputs.people.entry(actors::PLAYER).or_insert(player);
            }
        }
        Ok(run::play(&amx, start, &gen6_script::display_names(), &inputs, &mut self.world(dump, sd)))
    }

    /// Makes the preview again: up to the selected card, or all of it to play it.
    fn refresh_preview(&mut self, dump: &Dump, all: bool) {
        let Some(sd) = self.editor.sd.clone() else { return };
        match self.preview_scene(dump, &sd, all) {
            Ok(scene) => {
                self.editor.error = None;
                self.scene = Some((self.map, self.script, scene));
                self.go_to(if all { 0 } else { usize::MAX });
            }
            Err(message) => {
                self.editor.error = Some(message);
                self.scene = None;
            }
        }
    }

    /// The words of a line of the preview.
    pub(crate) fn preview_line(&self, line: usize) -> Option<String> {
        let texts = self.editor.preview_lines.get(line.checked_sub(PREVIEW_LINE)?)?;
        texts.get(usize::from(self.language)).filter(|t| !t.is_empty()).cloned().or_else(|| Some("(no text in this language)".to_string()))
    }

    /// The "Create" tab under the top row.
    pub(crate) fn create(&mut self, ui: &mut egui::Ui, session: &Session) {
        let (Some(dump), Some(sd)) = (session.dump.clone(), session.sd.clone()) else { return };
        if self.editor.of != Some((self.map, self.script)) {
            self.save_scene(&dump, &sd);
            let found = draft::read(&sd, self.map, self.script);
            self.editor = crate::editor::Editor { of: Some((self.map, self.script)), saved: found.is_some(), draft: found.unwrap_or_default(), sd: Some(sd.clone()), ..Default::default() };
            self.playing = false;
            self.scene = None;
        }
        // The people of the map are known once the preview has opened it.
        if self.scene.is_none() && !self.editor.draft.cards.is_empty() {
            self.refresh_preview(&dump, false);
        }
        egui::SidePanel::left("scene_cards").exact_width(270.0).resizable(false).show_inside(ui, |ui| self.cards(ui, &dump, &sd));
        egui::CentralPanel::default().show_inside(ui, |ui| {
            let height = (ui.available_height() - 250.0).max(200.0);
            let width = ui.available_width().min(height * 5.0 / 3.0);
            self.stage(ui, session, egui::vec2(width, width * 0.6));
            egui::ScrollArea::vertical().id_salt("scene_settings").auto_shrink([false, false]).show(ui, |ui| self.settings(ui, &dump, &sd));
        });
        // A change is saved once the mouse is up and no text is typed.
        if self.editor.dirty && !ui.ctx().wants_keyboard_input() && !ui.input(|i| i.pointer.any_down()) {
            self.save_scene(&dump, &sd);
        }
    }

    fn save_scene(&mut self, dump: &Dump, sd: &SdCard) {
        if !std::mem::take(&mut self.editor.dirty) {
            return;
        }
        let Some((map, script)) = self.editor.of else { return };
        let Some(texts) = self.maps.iter().find(|m| m.0 == map).map(|m| m.1.texts) else { return };
        let replace = self.editor.replace;
        let result = if self.editor.draft.cards.is_empty() {
            self.editor.saved = false;
            draft::remove(dump, sd, map, script, replace)
        } else {
            self.editor.saved = true;
            draft::save(dump, sd, map, script, texts, usize::from(self.language), &mut self.editor.draft, replace)
        };
        self.editor.error = result.err();
        // The "Play" tab and the texts are read again.
        self.loaded = None;
        self.texts.clear();
    }

    fn cards(&mut self, ui: &mut egui::Ui, dump: &Dump, sd: &SdCard) {
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            let bar = widget::ActionBar { new: Some(("+ New script", true)), delete: Some(self.editor.saved || !self.editor.draft.cards.is_empty()), ..Default::default() };
            let clicks = widget::action_bar(ui, bar);
            if clicks.delete {
                self.editor.draft.cards.clear();
                self.editor.path.clear();
                self.editor.selected = 0;
                changed = true;
            }
            if clicks.new {
                self.new_script(dump, sd);
            }
        });
        ui.label(widget::hint(&if self.editor.draft.new_script {
            format!("Script {} is new.", self.script)
        } else {
            format!("These cards replace script {} of the map.", self.script)
        }));
        self.starts(ui, dump, sd);
        if !self.editor.path.is_empty() {
            let (_, answer) = self.editor.path[self.editor.path.len() - 1];
            ui.label(widget::title(&format!("Cards of answer {}", answer + 1)));
            if widget::button(ui, "⬅ Back to the question") {
                if let Some((card, _)) = self.editor.path.pop() {
                    self.editor.selected = card;
                    self.refresh_preview(dump, false);
                }
            }
        }
        ui.add_space(4.0);
        ui.label(widget::title("Add a card"));
        ui.horizontal_wrapped(|ui| {
            for (kind, name) in ["Dialogue", "Camera", "Camera back", "Walk", "Turn", "Show", "Wait", "Fade", "Sound", "Cry", "Music", "Music back", "Item", "Battle", "Travel", "Question"].into_iter().enumerate() {
                if widget::button(ui, name) {
                    let card = self.new_card(kind);
                    let list = at_path(&mut self.editor.draft.cards, &self.editor.path);
                    let at = (self.editor.selected + 1).min(list.len());
                    list.insert(at, card);
                    self.editor.selected = at;
                    changed = true;
                }
            }
        });
        ui.separator();
        let count = at_path(&mut self.editor.draft.cards, &self.editor.path).len();
        let selected = self.editor.selected;
        ui.horizontal(|ui| {
            if widget::button(ui, "Move up") && selected > 0 && selected < count {
                at_path(&mut self.editor.draft.cards, &self.editor.path).swap(selected, selected - 1);
                self.editor.selected -= 1;
                changed = true;
            }
            if widget::button(ui, "Move down") && selected + 1 < count {
                at_path(&mut self.editor.draft.cards, &self.editor.path).swap(selected, selected + 1);
                self.editor.selected += 1;
                changed = true;
            }
            if widget::button(ui, "Remove") && selected < count {
                at_path(&mut self.editor.draft.cards, &self.editor.path).remove(selected);
                self.editor.selected = selected.min(count.saturating_sub(2));
                changed = true;
            }
        });
        egui::ScrollArea::vertical().id_salt("scene_card_list").auto_shrink([false, false]).show(ui, |ui| {
            let mut chosen = None;
            for (k, card) in at_path(&mut self.editor.draft.cards, &self.editor.path).iter().enumerate() {
                if widget::menu_row(ui, k == self.editor.selected, format!("{}. {}", k + 1, card.title())).clicked() {
                    chosen = Some(k);
                }
            }
            if let Some(k) = chosen {
                self.editor.selected = k;
                self.playing = false;
                self.refresh_preview(dump, false);
            }
        });
        if changed {
            self.editor.dirty = true;
            self.playing = false;
            if self.editor.draft.cards.is_empty() {
                self.scene = None;
            } else {
                self.refresh_preview(dump, false);
            }
        }
    }

    /// Starts a scene on a script number that the map does not have yet.
    fn new_script(&mut self, dump: &Dump, sd: &SdCard) {
        self.save_scene(dump, sd);
        let Some((_, _, numbers)) = &self.loaded else { return };
        let number = numbers.iter().map(|n| n.0).max().map_or(1, |n| n.saturating_add(1));
        if number >= gen6_script::FIRST_SHARED_SCRIPT {
            self.editor.error = Some("The map has no free script number.".to_string());
            return;
        }
        let mut draft = Draft { new_script: true, ..Draft::default() };
        draft.cards.push(Card::Wait { seconds: 1.0 });
        self.script = number;
        self.editor = Editor { of: Some((self.map, number)), draft, sd: Some(sd.clone()), dirty: true, ..Default::default() };
        self.save_scene(dump, sd);
        self.scene = None;
    }

    /// Who starts the script, and the choice of a character that will.
    fn starts(&mut self, ui: &mut egui::Ui, dump: &Dump, sd: &SdCard) {
        let Ok((garc, _)) = draft::game_script(dump, self.map) else { return };
        let starters = gen6_script::starters(&garc, Some(sd), usize::from(self.map));
        let list = starters.get(&self.script).map_or_else(|| "nothing".to_string(), |s| s.join(", "));
        ui.label(widget::hint(&format!("Started by: {list}.")));
        if !self.editor.draft.new_script {
            return;
        }
        let people: Vec<(u16, String)> = self.people().into_iter().filter(|p| p.0 != 255).collect();
        if people.is_empty() {
            return;
        }
        ui.horizontal(|ui| {
            ui.label("Give it to");
            let mut held = -1;
            if choose(ui, "scene_starter", &mut held, people) && held >= 0 {
                match gen6_script::set_character_script(&garc, sd, usize::from(self.map), held as u16, self.script) {
                    Ok(before) if before != self.script => {
                        self.editor.draft.given.push((held as u16, before));
                        self.editor.dirty = true;
                        // The map is opened again, with its new events.
                        self.preview = Default::default();
                        self.cast = None;
                    }
                    Ok(_) => {}
                    Err(message) => self.editor.error = Some(message),
                }
            }
        });
    }

    /// The map with the camera of the selected card. The mouse moves the camera, and a click places.
    fn stage(&mut self, ui: &mut egui::Ui, session: &Session, size: egui::Vec2) {
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let response = ui.interact(rect, ui.id().with("scene_stage"), egui::Sense::click_and_drag());
        let selected = at_path(&mut self.editor.draft.cards, &self.editor.path).get(self.editor.selected).cloned();
        let camera = match selected {
            Some(Card::Camera { orbit, .. }) if !self.playing => Some(orbit),
            _ => None,
        };
        if self.editor.view.is_none() {
            if let Some(cast) = &self.cast {
                let near = cast.people.iter().find(|p| p.script == self.script).or_else(|| cast.people.first());
                self.editor.view = near.map(|p| Orbit::over(f32::from(p.x) + 0.5, f32::from(p.z) + 0.5, p.height));
            }
        }
        let own = self.scene.as_ref().is_some_and(|scene| scene.2.camera.moves());
        let forced = camera.or_else(|| self.editor.view.filter(|_| !own)).map(|o| o.shot());
        match self.show_map(ui, session, rect, forced) {
            Ok(true) => {
                if self.cast.as_ref().map(|c| c.map) != Some(usize::from(self.map)) {
                    self.cast = self.preview.cast();
                    self.scene = None;
                    ui.ctx().request_repaint();
                }
            }
            Ok(false) => {
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "Opening the map…", egui::FontId::proportional(14.0), color::text());
            }
            Err(message) => {
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, message, egui::FontId::proportional(14.0), color::ROSE);
            }
        }
        // The mouse changes the camera of the card, or else the view of the editor.
        let mut orbit = camera.or(self.editor.view);
        if let Some(orbit) = &mut orbit {
            let moved = response.drag_delta();
            if response.dragged_by(egui::PointerButton::Primary) {
                orbit.turn -= moved.x * 0.4;
                orbit.tilt = (orbit.tilt + moved.y * 0.4).clamp(2.0, 88.0);
            } else if response.dragged() {
                let (sin, cos) = orbit.turn.to_radians().sin_cos();
                let tiles = orbit.distance / TILE / rect.width();
                orbit.column -= (moved.x * cos + moved.y * sin) * tiles;
                orbit.row -= (moved.y * cos - moved.x * sin) * tiles;
            }
            if response.hovered() {
                let wheel = ui.input(|i| i.smooth_scroll_delta.y);
                orbit.distance = (orbit.distance * (1.0 - wheel * 0.002)).clamp(60.0, 4000.0);
            }
        }
        let click = response.clicked().then(|| response.interact_pointer_pos().and_then(|at| self.preview.ground_at(at))).flatten();
        let index = self.editor.selected;
        match (at_path(&mut self.editor.draft.cards, &self.editor.path).get_mut(index), orbit) {
            (Some(Card::Camera { orbit: held, .. }), Some(new)) if camera.is_some() => {
                let new = match click {
                    Some((column, height, row)) => Orbit { column: column.floor() + 0.5, row: row.floor() + 0.5, height: height + TILE, ..new },
                    None => new,
                };
                if *held != new {
                    *held = new;
                    self.editor.dirty = true;
                }
            }
            (card, new) => {
                self.editor.view = new;
                let place = match card {
                    Some(Card::Walk { column, level, row, .. }) => Some((column, level, row)),
                    Some(Card::Travel { map, column, level, row, .. }) if *map == i32::from(self.map) => Some((column, level, row)),
                    _ => None,
                };
                if let (Some((column, level, row)), Some((x, y, z))) = (place, click) {
                    (*column, *level, *row) = (x.floor() as i32, (y / TILE).round() as i32, z.floor() as i32);
                    self.editor.dirty = true;
                    self.scene = None;
                }
            }
        }
    }

    fn settings(&mut self, ui: &mut egui::Ui, dump: &Dump, sd: &SdCard) {
        if let Some(message) = &self.editor.error {
            ui.label(egui::RichText::new(message).color(color::ROSE));
            if message == draft::CHANGED && widget::checkbox(ui, &mut self.editor.replace, "Replace those changes").changed() {
                self.editor.dirty = true;
            }
        }
        let people = self.people();
        let names = &*self.editor.names.get_or_insert_with(|| Names::read(dump, sd));
        // Taken out while the card is changed.
        let names = Names { musics: names.musics.clone(), sounds: names.sounds.clone(), trainers: names.trainers.clone() };
        let mut changed = false;
        let mut play = false;
        ui.horizontal(|ui| {
            if widget::button(ui, if self.playing { "⏸ Stop" } else { "▶ Play the scene" }) {
                play = true;
            }
            ui.label(widget::hint("Mouse on the map: drag turns the camera, right drag moves it, the wheel zooms, a click places."));
        });
        let index = self.editor.selected;
        let maps: Vec<(u16, String)> = self.maps.iter().map(|m| (m.0, m.1.name.clone())).collect();
        let language = usize::from(self.language);
        let mut enter = None;
        let Some(card) = at_path(&mut self.editor.draft.cards, &self.editor.path).get_mut(index) else {
            ui.label(widget::hint("Add a card to start the scene."));
            return;
        };
        ui.horizontal_wrapped(|ui| match card {
            Card::Say { character, .. } => {
                ui.label("Who speaks");
                changed |= choose(ui, "card_speaker", character, people.clone());
            }
            Card::Camera { orbit, seconds } => {
                changed |= number(ui, "Column", &mut orbit.column, 0.5, -500.0..=20000.0);
                changed |= number(ui, "Row", &mut orbit.row, 0.5, -500.0..=20000.0);
                changed |= number(ui, "Height", &mut orbit.height, 2.0, -500.0..=5000.0);
                changed |= number(ui, "Turn", &mut orbit.turn, 5.0, -360.0..=360.0);
                changed |= number(ui, "Tilt", &mut orbit.tilt, 2.0, 2.0..=88.0);
                changed |= number(ui, "Distance", &mut orbit.distance, 10.0, 60.0..=4000.0);
                changed |= number(ui, "View angle", &mut orbit.field, 1.0, 10.0..=90.0);
                changed |= number(ui, "Seconds to get there", seconds, 0.1, 0.0..=30.0);
            }
            Card::CameraBack => {
                ui.label("The camera goes back to the player.");
            }
            Card::Walk { character, column, level, row } => {
                ui.label("Who walks");
                changed |= choose(ui, "card_walker", character, people.clone());
                changed |= whole(ui, "Column", column);
                changed |= whole(ui, "Row", row);
                changed |= whole(ui, "Floor", level);
            }
            Card::Turn { character, facing } => {
                ui.label("Who turns");
                changed |= choose(ui, "card_turner", character, people.clone());
                let mut held = i32::from(*facing);
                changed |= choose(ui, "card_facing", &mut held, FACINGS.iter().enumerate().map(|(k, f)| (k as u16, f.to_string())).collect());
                *facing = held as u8;
            }
            Card::Show { character, visible } => {
                ui.label("Who");
                changed |= choose(ui, "card_shown", character, people.clone());
                changed |= widget::checkbox(ui, visible, "Is shown").changed();
            }
            Card::Wait { seconds } => changed |= number(ui, "Seconds", seconds, 0.1, 0.1..=60.0),
            Card::Fade { out, seconds } => {
                changed |= widget::checkbox(ui, out, "To black").changed();
                changed |= number(ui, "Seconds", seconds, 0.1, 0.1..=10.0);
            }
            Card::Sound { sound } => {
                ui.label("Sound");
                changed |= named(ui, "card_sound", sound, &names.sounds);
            }
            Card::Cry { species, form } => {
                ui.label("Pokémon");
                changed |= choose(ui, "card_species", species, gen6_species_base::species_ids().into_iter().map(|id| (id as u16, gen6_species_base::species_name(id))).collect());
                changed |= whole(ui, "Form", form);
            }
            Card::Music { music, seconds } => {
                ui.label("Music");
                changed |= named(ui, "card_music", music, &names.musics);
                changed |= number(ui, "Seconds of fade", seconds, 0.1, 0.0..=10.0);
            }
            Card::MusicBack { seconds } => changed |= number(ui, "Seconds of fade", seconds, 0.1, 0.0..=10.0),
            Card::Item { item, count } => {
                ui.label("Item");
                changed |= choose(ui, "card_item", item, gen6_species_base::ITEM_NAMES.iter().enumerate().map(|(k, name)| (k as u16 + 1, name.to_string())).collect());
                changed |= whole(ui, "How many", count);
            }
            Card::Battle { trainer } => {
                ui.label("Trainer");
                changed |= named(ui, "card_trainer", trainer, &names.trainers);
                ui.label(widget::hint("A lost battle ends as in the game."));
            }
            Card::Travel { map, column, level, row, facing } => {
                ui.label("Map");
                changed |= choose(ui, "card_map", map, maps.clone());
                changed |= whole(ui, "Column", column);
                changed |= whole(ui, "Row", row);
                changed |= whole(ui, "Floor", level);
                let mut held = i32::from(*facing);
                changed |= choose(ui, "card_arrive", &mut held, FACINGS.iter().enumerate().map(|(k, f)| (k as u16, f.to_string())).collect());
                *facing = held as u8;
            }
            Card::Question { yes_no, answers } => {
                if widget::checkbox(ui, yes_no, "Yes or No").changed() {
                    changed = true;
                    if *yes_no {
                        answers.truncate(2);
                    }
                    answers.resize_with(answers.len().max(2), Answer::empty);
                }
                ui.label(widget::hint("Put a Dialogue card before for the words of the question."));
            }
        });
        if let Card::Question { yes_no, answers } = card {
            let count = answers.len();
            for (k, answer) in answers.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    if *yes_no {
                        ui.label(if k == 0 { "Yes" } else { "No" });
                    } else {
                        ui.label(format!("Answer {} ({})", k + 1, LANGUAGES[language].name));
                        answer.texts.resize(LANGUAGES.len(), String::new());
                        let edit = ui.add(egui::TextEdit::singleline(&mut answer.texts[language]).id_salt(("card_answer", k)).desired_width(240.0));
                        widget::register_focusable(ui, edit.id, edit.rect);
                        changed |= edit.changed();
                    }
                    if widget::button(ui, &format!("Its cards ({}) ➡", answer.cards.len())) {
                        enter = Some(k);
                    }
                });
            }
            if !*yes_no {
                ui.horizontal(|ui| {
                    if count < 6 && widget::button(ui, "+ Answer") {
                        answers.push(Answer::empty());
                        changed = true;
                    }
                    if count > 2 && widget::button(ui, "Remove the last answer") {
                        answers.pop();
                        changed = true;
                    }
                });
            }
        }
        if let Card::Say { texts, .. } = card {
            texts.resize(LANGUAGES.len(), String::new());
            // The eight languages, two side by side.
            let mut boxes = LANGUAGES.iter().zip(texts);
            while let Some((left, right)) = boxes.next().map(|left| (left, boxes.next())) {
                ui.columns(2, |columns| {
                    for (column, (language, words)) in columns.iter_mut().zip(std::iter::once(left).chain(right)) {
                        column.label(widget::hint(&if words.trim().is_empty() { format!("{} (empty)", language.name) } else { language.name.to_string() }));
                        let edit = column.add(egui::TextEdit::multiline(words).id_salt(("card_text", language.folder)).desired_rows(2).desired_width(f32::INFINITY));
                        widget::register_focusable(column, edit.id, edit.rect);
                        changed |= edit.changed();
                    }
                });
            }
        }
        if changed {
            self.editor.dirty = true;
            self.playing = false;
            self.refresh_preview(dump, false);
        }
        if let Some(answer) = enter {
            self.editor.path.push((index, answer));
            self.editor.selected = 0;
            self.playing = false;
            self.refresh_preview(dump, false);
        }
        if play {
            if self.playing {
                self.playing = false;
            } else {
                self.refresh_preview(dump, true);
                self.playing = true;
            }
        }
    }
}
