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

//! The Scenes page: a script of a map is played step by step, on the map, with its camera and its lines in the languages of the
//! game. The page changes nothing.
//!
//! The variables and the flags that the script reads are shown: a change of one of them plays the script again, so each way of
//! the scene can be seen.

mod actors;
mod draft;
mod editor;
mod objects;
mod step;
mod run;
mod shared;
mod shots;
mod zones;
mod world;

use gen6_core::text::{self, TextFile, LANGUAGES};
use actors::{Pose, DOWN, PLAYER};
use gen6_core::{Dump, Garc, SdCard};
use gen6_overworld::{Cast, MapPreview, Shot};
use gen6_script::Amx;
use gen6_ui::picker::{picker, Group};
use gen6_ui::theme::color;
use gen6_ui::{egui, widget, Module, Session};
use gen6_zone::data::{Store, PLACE_NAME, SCRIPT_TEXT};
use run::{Inputs, Kind, Scene};
use std::cell::RefCell;
use std::rc::Rc;
use std::collections::HashMap;
use std::path::PathBuf;

/// The frames of a second of the game.
const FPS: f32 = 30.0;

/// A map with its scripts.
struct Map {
    name: String,
    /// The file of the texts of the map.
    texts: usize,
}

#[derive(Default)]
pub struct ScenePage {
    root: Option<PathBuf>,
    maps: Vec<(u16, Map)>,
    error: Option<String>,
    map: u16,
    script: u16,
    language: u16,
    /// The script of the map that is open, with the numbers of its scripts.
    loaded: Option<(u16, Amx, Vec<(u16, usize)>)>,
    inputs: Inputs,
    /// The scene of the script, and the script and the map that it is for.
    scene: Option<(u16, u16, Scene)>,
    /// The characters of the map, once it is open.
    cast: Option<Cast>,
    step: usize,
    /// The step that the list of the steps shows.
    listed: Option<usize>,
    /// The step to show again after the scene is played with another answer.
    keep: Option<usize>,
    /// The map and the script of the answers.
    answered: (u16, u16),
    playing: bool,
    /// The seconds that the step has been shown.
    time: f32,
    /// The texts that were read, by language and file.
    texts: HashMap<(usize, usize), Option<TextFile>>,
    preview: MapPreview,
    /// The files of the characters, and the pictures of them.
    troupe: Rc<RefCell<world::Troupe>>,
    /// The cameras of the map that is shown.
    cameras: Option<(u16, Option<zones::Cameras>)>,
    /// The player is the girl.
    girl: bool,
    /// The picture of a cutscene that plays in the scene: its number, its frame and its picture.
    film: Option<(usize, i32, egui::TextureHandle)>,
    /// The sounds of the scene, the frame that they are at (`None` when they are to be put at their place), and if they are heard.
    soundtrack: gen6_stage::Soundtrack,
    heard: Option<i32>,
    muted: bool,
    /// The open tab: play the scenes of the game, or create one.
    tab: usize,
    editor: editor::Editor,
    typed: step::Typed,
    /// What went wrong with the last change of a step.
    error_of_step: Option<String>,
}

/// A line as the game says it: the words for a boy or for a girl, and no marks of color or of time. `(name)` stands for a name or a
/// number that the game writes.
fn spoken(words: &str, girl: bool) -> String {
    let (mut out, mut rest) = (String::new(), words);
    while let Some(at) = rest.find('[') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        if let Some(after) = rest.strip_prefix('[') {
            out.push('[');
            rest = after;
            continue;
        }
        let Some((mark, after)) = rest.split_once(']') else { break };
        rest = after;
        let parts: Vec<&str> = mark.split(' ').collect();
        match parts[..] {
            ["page" | "scroll"] => out.push('\n'),
            // The two forms come after the mark: the last value has the letters of the one for a boy, then of the one for a girl.
            ["tag", "1100", _, sizes, ..] => {
                let sizes = u16::from_str_radix(sizes, 16).unwrap_or(0);
                let mut letters = rest.char_indices().map(|c| c.0).chain([rest.len()]);
                let boy = letters.clone().nth(usize::from(sizes & 0xFF)).unwrap_or(rest.len());
                let end = letters.nth(usize::from(sizes & 0xFF) + usize::from(sizes >> 8)).unwrap_or(rest.len());
                out.push_str(if girl { &rest[boy..end] } else { &rest[..boy] });
                rest = &rest[end..];
            }
            ["tag", code, ..] if code.starts_with("01") || code.starts_with("02") => out.push_str("(name)"),
            _ => {}
        }
    }
    out + rest
}

/// The words of a step in the list.
fn label(kind: &Kind) -> String {
    match kind {
        Kind::Say { character, .. } => format!("Says ({})", speaker(*character)),
        Kind::Camera { frames: 0 } => "Camera: cut".to_string(),
        Kind::Camera { frames } => format!("Camera: moves in {:.1} s", *frames as f32 / FPS),
        Kind::CameraBack { .. } => "Camera of the game".to_string(),
        Kind::Wait { frames } => format!("Wait {:.1} s", *frames as f32 / FPS),
        Kind::Question { choices, chosen, .. } => match choices.iter().position(|c| c.value == *chosen) {
            Some(place) if choices.len() == 2 && choices[0].value == 1 && choices[1].value == 0 => format!("Question: {}", ["yes", "no"][place]),
            Some(place) => format!("Question: choice {} of {}", place + 1, choices.len()),
            None => "Question".to_string(),
        },
        Kind::Cutscene { number } => format!("Cutscene {number}"),
        Kind::Moves { character } => format!("Moves: {}", speaker(*character)),
        Kind::Action { name, .. } => run::words(name),
    }
}

fn speaker(character: i32) -> String {
    match character {
        255 => "the player".to_string(),
        number if number < 0 => "a window".to_string(),
        number => format!("character {number}"),
    }
}

/// The characters of a map at their places, without the ones that a flag hides.
fn placed(cast: &Cast, flags: &std::collections::BTreeMap<i32, bool>) -> std::collections::BTreeMap<i32, Pose> {
    cast.people
        .iter()
        .map(|p| {
            let hidden = p.hide_flag != 0 && flags.get(&i32::from(p.hide_flag)) == Some(&true);
            (i32::from(p.number), Pose { x: f32::from(p.x) + 0.5, z: f32::from(p.z) + 0.5, height: p.height, facing: if p.facing < 8 { p.facing } else { DOWN }, visible: !hidden })
        })
        .collect()
}

/// The characters before the script. The player is where the script can start: in front of the character that has the
/// script, or on the place that starts it.
fn people(cast: &Cast, script: u16, inputs: &Inputs) -> std::collections::BTreeMap<i32, Pose> {
    let mut people = placed(cast, &inputs.flags);
    let talked = cast.people.iter().find(|p| p.script == script).map(|p| {
        let (x, z, back) = match p.facing {
            actors::UP => (0.0, -1.0, DOWN),
            actors::LEFT => (-1.0, 0.0, actors::RIGHT),
            actors::RIGHT => (1.0, 0.0, actors::LEFT),
            _ => (0.0, 1.0, actors::UP),
        };
        Pose { x: f32::from(p.x) + 0.5 + x, z: f32::from(p.z) + 0.5 + z, height: p.height, facing: back, visible: true }
    });
    let level = cast.people.first().map_or(0.0, |p| p.height);
    let walked = cast.starts.iter().find(|s| s.0 == script).map(|s| Pose { x: f32::from(s.1) + 0.5, z: f32::from(s.2) + 0.5, height: level, facing: actors::UP, visible: true });
    if let Some(player) = talked.or(walked) {
        people.insert(PLAYER, player);
    }
    people
}

/// The color that a fade puts over the picture at a frame.
fn fade_at(fades: &[run::Fade], now: f32) -> Option<egui::Color32> {
    let fade = fades.iter().rev().find(|fade| now >= fade.start as f32)?;
    let part = if fade.frames == 0 { 1.0 } else { ((now - fade.start as f32) / fade.frames as f32).min(1.0) };
    let strength = if fade.out { part } else { 1.0 - part };
    let white = matches!(fade.kind, 1 | 3);
    // The kind 4 only stops the picture, and the circle has its own drawing.
    (strength > 0.0 && !matches!(fade.kind, 4 | CIRCLE)).then(|| if white { egui::Color32::from_white_alpha((strength * 255.0) as u8) } else { egui::Color32::from_black_alpha((strength * 255.0) as u8) })
}

/// The fade that is a circle around the middle of the screen, which gets smaller. The circle of the game starts a little wider than
/// the screen.
const CIRCLE: i32 = 5;
const CIRCLE_WIDTH: f32 = 1.3;

/// How much of the circle is open at a frame, from 0 to 1. `None` when no circle is on the screen.
fn circle_at(fades: &[run::Fade], now: f32) -> Option<f32> {
    let fade = fades.iter().rev().find(|fade| now >= fade.start as f32).filter(|fade| fade.kind == CIRCLE)?;
    let part = if fade.frames == 0 { 1.0 } else { ((now - fade.start as f32) / fade.frames as f32).min(1.0) };
    let open = if fade.out { 1.0 - part } else { part };
    (open < 1.0).then_some(open)
}

/// Paints everything black but a circle.
fn paint_circle(ui: &egui::Ui, rect: egui::Rect, open: f32) {
    const SIDES: u32 = 96;
    let (near, far) = (rect.width() * CIRCLE_WIDTH / 2.0 * open, rect.width() * 2.0);
    let mut mesh = egui::Mesh::default();
    for side in 0..=SIDES {
        let way = egui::Vec2::angled(side as f32 / SIDES as f32 * std::f32::consts::TAU);
        mesh.colored_vertex(rect.center() + way * near, egui::Color32::BLACK);
        mesh.colored_vertex(rect.center() + way * far, egui::Color32::BLACK);
        if side < SIDES {
            let first = 2 * side;
            mesh.add_triangle(first, first + 1, first + 2);
            mesh.add_triangle(first + 1, first + 3, first + 2);
        }
    }
    ui.painter().with_clip_rect(rect.intersect(ui.clip_rect())).add(egui::Shape::mesh(mesh));
}

impl ScenePage {
    fn read_maps(&mut self, dump: &Dump, sd: &SdCard) -> Result<(), String> {
        let store = Store::open(dump)?;
        let scripts = Garc::open(&dump.archive(gen6_script::MAP_ARCHIVE))?;
        let names = store.name_files(Some(sd));
        for map in 0..store.zone_count() {
            let Ok((settings, _)) = store.settings(Some(sd), map) else { continue };
            let has_scripts = gen6_script::map_script(&scripts, Some(sd), map, gen6_script::MapPart::Map).and_then(|bytes| Amx::parse(&bytes).ok()).is_some_and(|amx| !gen6_script::script_numbers(&amx).is_empty());
            if has_scripts {
                let name = gen6_zone::data::name_of(&names, 2, settings.get(PLACE_NAME) as usize).unwrap_or_default();
                self.maps.push((map as u16, Map { name, texts: settings.get(SCRIPT_TEXT) as usize }));
            }
        }
        if !self.maps.iter().any(|(map, _)| *map == self.map) {
            self.map = self.maps.first().map_or(0, |(map, _)| *map);
        }
        Ok(())
    }

    /// Reads the scripts of the map and plays the chosen one, when something changed.
    fn update(&mut self, dump: &Dump, sd: &SdCard) {
        self.load_numbers(dump, sd);
        let Some((_, amx, numbers)) = &self.loaded else { return };
        if self.scene.as_ref().map(|s| (s.0, s.1)) == Some((self.map, self.script)) {
            return;
        }
        let Some(&(_, start)) = numbers.iter().find(|(number, _)| *number == self.script) else { return };
        if self.answered != (self.map, self.script) {
            self.answered = (self.map, self.script);
            self.inputs.answers.clear();
            self.keep = None;
        }
        self.inputs.map = usize::from(self.map);
        self.inputs.people = self.cast.as_ref().filter(|cast| cast.map == usize::from(self.map)).map(|cast| people(cast, self.script, &self.inputs)).unwrap_or_default();
        // The numbers of the games as the scripts know them: X, Y, Alpha Sapphire, Omega Ruby.
        self.inputs.version = match dump.game() {
            gen6_core::game::Game::X => 24,
            gen6_core::game::Game::Y => 25,
            gen6_core::game::Game::AlphaSapphire => 26,
            gen6_core::game::Game::OmegaRuby => 27,
        };
        let scene = run::play(amx, start, &gen6_script::display_names(), &self.inputs, &mut self.world(dump, sd));
        self.read_sounds(dump, sd, &scene);
        self.scene = Some((self.map, self.script, scene));
        let step = self.keep.take().unwrap_or(0);
        self.go_to(step);
    }

    /// Gives the sounds of a scene to the player of the sounds.
    fn read_sounds(&mut self, dump: &Dump, sd: &SdCard, scene: &Scene) {
        let session = Session { dump: Some(dump.clone()), sd: Some(sd.clone()), ..Session::default() };
        let music = Store::open(dump).ok().and_then(|store| store.settings(Some(sd), usize::from(self.map)).ok()).map_or(0, |(settings, _)| settings.get(gen6_zone::data::MUSIC));
        let steps = self.troupe.borrow_mut().sounds(&session, scene, music as u32, !self.girl);
        self.soundtrack.read(&steps, &gen6_stage::Given::default(), scene.end as i32, &session);
        self.heard = None;
    }

    /// Plays the sounds up to the frame that is shown, `passed` seconds after the last time.
    fn hear(&mut self, passed: f32) {
        let playing = self.playing && self.tab == 0;
        if !playing {
            self.heard = None;
            self.soundtrack.keep(false, self.muted, 0.0);
            return;
        }
        let now = self.now() as i32;
        match self.heard.filter(|&heard| heard <= now) {
            Some(heard) => {
                self.soundtrack.keep(true, self.muted, f64::from(passed));
                self.soundtrack.play(heard, now);
            }
            None => {
                self.soundtrack.go_to(now);
                self.soundtrack.keep(true, self.muted, 0.0);
            }
        }
        self.heard = Some(now);
    }

    /// The game as the script sees it.
    fn world(&self, dump: &Dump, sd: &SdCard) -> world::Game {
        let session = Session { dump: Some(dump.clone()), sd: Some(sd.clone()), ..Session::default() };
        let mut troupe = self.troupe.borrow_mut();
        troupe.crew.use_session(&session);
        // The maps can have changed since the last time.
        troupe.objects = gen6_overworld::MapObjects::open(dump, Some(sd));
        troupe.people.clear();
        troupe.people.insert(usize::from(self.map), world::people_of(self.cast.as_ref(), !self.girl));
        world::Game { troupe: self.troupe.clone(), session, scripts: Garc::open(&dump.archive(shared::ARCHIVE)).ok(), map: usize::from(self.map), boy: !self.girl }
    }

    /// Reads the cameras of the map while the player walks.
    fn load_cameras(&mut self, dump: &Dump, sd: &SdCard, map: u16) {
        if self.cameras.as_ref().map(|cameras| cameras.0) != Some(map) {
            let read = || {
                let store = Store::open(dump).ok()?;
                let (settings, _) = store.settings(Some(sd), usize::from(map)).ok()?;
                let area = settings.get(gen6_zone::data::AREA) as usize;
                Some(zones::Cameras::new(store.map_camera(Some(sd), area)?, &store.camera_zones(Some(sd), area).unwrap_or_default()))
            };
            self.cameras = Some((map, read()));
        }
    }

    /// Draws the map with the characters as they are now, then the fades and the cutscenes. `forced` takes the place of the camera.
    fn show_map(&mut self, ui: &mut egui::Ui, session: &Session, rect: egui::Rect, forced: Option<Shot>) -> Result<bool, String> {
        let now = self.now();
        let map = self.scene.as_ref().and_then(|(_, _, scene)| scene.map_at(now)).unwrap_or(usize::from(self.map));
        if let (Some(dump), Some(sd)) = (session.dump.as_ref(), session.sd.as_ref()) {
            self.load_cameras(dump, sd, map as u16);
        }
        let cameras = self.cameras.as_ref().and_then(|cameras| cameras.1.as_ref());
        let people = if map == usize::from(self.map) { world::people_of(self.cast.as_ref(), !self.girl) } else { self.troupe.borrow().people.get(&map).cloned().unwrap_or_default() };
        // While the scene plays, the characters have the size of the picture of the game: the drawing follows.
        let size = if self.playing { [400, 240] } else { [800, 480] };
        let (scene, troupe) = (self.scene.as_ref().map(|scene| &scene.2), &self.troupe);
        self.preview.time = now;
        self.preview.objects = scene.map_or_else(Vec::new, |scene| scene.objects.iter().filter(|((of, _), _)| *of == map).map(|((_, handle), track)| track.at(objects::tile(*handle), now)).collect());
        let shown = self.preview.show(ui, session, rect, map, &mut |ground| match scene {
            Some(scene) => world::seen(&mut troupe.borrow_mut(), session, scene, &people, cameras, forced, now, size, ground),
            None => (forced, None),
        })?;
        let Some((_, _, scene)) = self.scene.as_ref().filter(|_| shown) else { return Ok(shown) };
        if let Some(film) = scene.films.iter().find(|film| now >= film.start as f32 && now < film.end as f32) {
            let frame = (now - film.start as f32) as i32;
            if self.film.as_ref().map(|shown| (shown.0, shown.1)) != Some((film.number, frame)) {
                self.film = self.troupe.borrow_mut().picture(session, film, !self.girl, frame).map(|canvas| {
                    let image = egui::ColorImage::from_rgba_unmultiplied([canvas.width, canvas.height], &canvas.rgba());
                    (film.number, frame, gen6_ui::textures::load(ui.ctx(), "scene_cutscene", image, egui::TextureOptions::LINEAR))
                });
            }
            if let Some((_, _, picture)) = &self.film {
                egui::Image::new(picture).paint_at(ui, rect);
            }
        }
        if let Some(cover) = fade_at(&scene.fades, now) {
            ui.painter().rect_filled(rect, 0.0, cover);
        }
        if let Some(open) = circle_at(&scene.fades, now) {
            paint_circle(ui, rect, open);
        }
        Ok(true)
    }

    /// Reads the scripts of the map, and keeps the chosen one to a script that the map has.
    fn load_numbers(&mut self, dump: &Dump, sd: &SdCard) {
        if self.loaded.as_ref().map(|l| l.0) != Some(self.map) {
            let Ok(garc) = Garc::open(&dump.archive(gen6_script::MAP_ARCHIVE)) else { return };
            let amx = gen6_script::map_script(&garc, Some(sd), usize::from(self.map), gen6_script::MapPart::Map).and_then(|bytes| Amx::parse(&bytes).ok());
            self.loaded = amx.map(|amx| {
                let numbers = gen6_script::script_numbers(&amx);
                (self.map, amx, numbers)
            });
            self.scene = None;
        }
        if let Some((_, _, numbers)) = &self.loaded {
            if !numbers.iter().any(|(number, _)| *number == self.script) {
                self.script = numbers.first().map_or(0, |(number, _)| *number);
            }
        }
    }

    fn steps(&self) -> usize {
        self.scene.as_ref().map_or(0, |s| s.2.steps.len())
    }

    fn go_to(&mut self, step: usize) {
        self.step = step.min(self.steps().saturating_sub(1));
        self.time = 0.0;
    }

    /// Goes on in the scene by the time that passed.
    fn advance(&mut self, passed: f32) {
        if !self.playing {
            return;
        }
        self.time += passed;
        let Some(length) = self.length() else {
            self.playing = false;
            return;
        };
        if self.time >= length {
            if self.step + 1 < self.steps() {
                // The steps without a length pass at once.
                let left = self.time - length;
                self.go_to(self.step + 1);
                while self.length() == Some(0.0) && self.step + 1 < self.steps() {
                    self.go_to(self.step + 1);
                }
                self.time = left;
            } else {
                self.playing = false;
            }
        }
    }

    /// The time of the characters at the start and at the end of the step that is shown.
    fn frames(&self) -> Option<(u32, u32)> {
        let scene = &self.scene.as_ref()?.2;
        let start = scene.steps.get(self.step)?.frame;
        Some((start, scene.steps.get(self.step + 1).map_or(scene.end, |next| next.frame).max(start)))
    }

    /// The seconds of the step that is shown: its own time, or the time of the walks that the script waits for.
    fn length(&self) -> Option<f32> {
        let (start, end) = self.frames()?;
        let step = self.scene.as_ref()?.2.steps.get(self.step)?;
        Some(((end - start) as f32 / FPS).max(if matches!(step.kind, Kind::Moves { .. } | Kind::Action { .. }) { 0.0 } else { 0.03 }))
    }

    /// The frame of the scene that is shown: while it does not play, the end of the step.
    fn now(&self) -> f32 {
        match self.frames() {
            Some((start, end)) if self.playing => (start as f32 + self.time * FPS).min(end as f32),
            Some((start, end)) => (end as f32 - 0.01).max(start as f32),
            None => 0.0,
        }
    }

    /// The line that is said at the step that is shown, or the last one before it.
    fn said(&self) -> Option<(usize, i32, Option<usize>)> {
        let steps = &self.scene.as_ref()?.2.steps;
        // A line stays on the screen until its window closes.
        let now = self.now();
        let open = self.scene.as_ref()?.2.lines.iter().rev().find(|line| now >= line.start as f32 && now < line.end as f32)?;
        match steps.get(open.step)?.kind {
            Kind::Say { line, character, texts } => Some((line, character, texts)),
            _ => None,
        }
    }

    fn line(&mut self, dump: &Dump, sd: &SdCard, line: usize, texts: Option<usize>) -> Option<String> {
        if let Some(words) = self.preview_line(line) {
            return Some(words);
        }
        let language = usize::from(self.language);
        let file = match texts {
            Some(file) => file,
            None => self.maps.iter().find(|(map, _)| *map == self.map)?.1.texts,
        };
        self.texts
            .entry((language, file))
            .or_insert_with(|| {
                // A text that was changed is on the SD card.
                let changed = sd.read(&text::story_sd_path(language, file)).and_then(|bytes| TextFile::from_bytes(&bytes).ok());
                changed.or_else(|| Garc::open(&dump.archive(text::story_archive(language))).ok()?.first_file(file).and_then(|bytes| TextFile::from_bytes(bytes).ok()))
            })
            .as_ref()?
            .text(line)
    }

    fn top_row(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let map_words = |number: u16, map: &Map| format!("#{number} {}", map.name);
            let shown = self.maps.iter().find(|(map, _)| *map == self.map).map(|(number, map)| map_words(*number, map)).unwrap_or_default();
            let maps = &self.maps;
            picker(ui, "scene_map", &shown, 260.0, &mut self.map, None, || vec![Group { title: "Maps".to_string(), entries: maps.iter().map(|(number, map)| (*number, map_words(*number, map))).collect() }]);
            let numbers: Vec<u16> = self.loaded.as_ref().map(|l| l.2.iter().map(|n| n.0).collect()).unwrap_or_default();
            let shown = format!("Script {}", self.script);
            picker(ui, "scene_script", &shown, 130.0, &mut self.script, None, || vec![Group { title: "Scripts of the map".to_string(), entries: numbers.iter().map(|&n| (n, format!("Script {n}"))).collect() }]);
            let shown = LANGUAGES[usize::from(self.language)].name;
            picker(ui, "scene_language", shown, 150.0, &mut self.language, None, || vec![Group { title: "Language".to_string(), entries: LANGUAGES.iter().enumerate().map(|(k, l)| (k as u16, l.name.to_string())).collect() }]);
            ui.add_space(12.0);
            if widget::button(ui, "⏮ Previous") {
                self.playing = false;
                self.go_to(self.step.saturating_sub(1));
            }
            if widget::button(ui, if self.playing { "⏸ Pause" } else { "▶ Play" }) {
                self.playing = !self.playing;
                if self.playing && self.step + 1 >= self.steps() {
                    self.go_to(0);
                }
            }
            if widget::button(ui, "Next ⏭") {
                self.playing = false;
                self.go_to(self.step + 1);
            }
            let mut sound = !self.muted;
            if widget::checkbox(ui, &mut sound, "Sound").changed() {
                self.muted = !sound;
            }
            if widget::checkbox(ui, &mut self.girl, "Girl").changed() {
                self.scene = None;
            }
            ui.label(widget::hint(&format!("{} of {}", if self.steps() == 0 { 0 } else { self.step + 1 }, self.steps())));
        });
    }

    /// The list of the steps, then what the game holds.
    fn side(&mut self, ui: &mut egui::Ui) {
        let mut chosen = None;
        let mut changed = false;
        let Some((_, _, scene)) = &self.scene else { return };
        ui.label(widget::title("Steps"));
        let room = (ui.available_height() - 190.0).max(120.0);
        let mut listed = self.listed;
        egui::ScrollArea::vertical().id_salt("scene_steps").max_height(room).auto_shrink([false, false]).show(ui, |ui| {
            if scene.steps.is_empty() {
                ui.label(widget::hint("This script shows nothing with these values."));
            }
            for (k, step) in scene.steps.iter().enumerate() {
                let why = if let Kind::Action { name, .. } = &step.kind { world::missing(name) } else { None };
                let row = widget::menu_row(ui, k == self.step, format!("{}. {}{}", k + 1, label(&step.kind), if why.is_some() { " (not shown)" } else { "" }));
                let row = if let Some(why) = why { row.on_hover_text(format!("Not shown: {why}.")) } else { row };
                // The list follows the step when it changes, and stays where the user puts it after that.
                if k == self.step && self.listed != Some(k) {
                    row.scroll_to_me(None);
                    listed = Some(k);
                }
                if row.clicked() {
                    chosen = Some(k);
                }
            }
        });
        self.listed = listed;
        ui.separator();
        ui.label(widget::title("What the game holds"));
        egui::ScrollArea::vertical().id_salt("scene_values").auto_shrink([false, false]).show(ui, |ui| {
            for (&number, &value) in &scene.flags {
                let mut on = self.inputs.flags.get(&number).copied().unwrap_or(value);
                if widget::checkbox(ui, &mut on, &format!("Flag {number}")).changed() {
                    self.inputs.flags.insert(number, on);
                    changed = true;
                }
            }
            for (&number, &value) in &scene.variables {
                ui.horizontal(|ui| {
                    ui.label(format!("Variable 0x{number:04X}"));
                    let mut held = self.inputs.variables.get(&number).copied().unwrap_or(0) as f32;
                    let response = widget::decimal(ui, &mut held, 1.0, 0.0..=65535.0);
                    if response.changed() {
                        self.inputs.variables.insert(number, held as i32);
                        changed = true;
                    } else {
                        response.on_hover_text(format!("The script left it at {value}."));
                    }
                });
            }
        });
        if let Some(step) = chosen {
            self.playing = false;
            self.go_to(step);
        }
        if changed {
            self.scene = None;
        }
    }

    /// The map as the camera of the step sees it, with the line that is said.
    fn view(&mut self, ui: &mut egui::Ui, session: &Session) {
        let (Some(dump), Some(sd)) = (session.dump.as_ref(), session.sd.as_ref()) else { return };
        let line = self.said().map(|(line, character, texts)| (self.line(dump, sd, line, texts).unwrap_or_else(|| format!("(line {line} is not in its file of texts)")), character));
        // The screen of the game is 5 wide for 3 high.
        let question = self.scene.as_ref().and_then(|s| match &s.2.steps.get(self.step)?.kind {
            Kind::Question { number, texts, choices, chosen } => Some((*number, *texts, choices.clone(), *chosen)),
            _ => None,
        });
        // With a question, its words are the line said before it.
        let line = line.or_else(|| question.as_ref().and_then(|_| {
            let (line, character, texts) = self.scene.as_ref()?.2.steps[..self.step].iter().rev().find_map(|s| match s.kind {
                Kind::Say { line, character, texts } => Some((line, character, texts)),
                _ => None,
            })?;
            Some((self.line(dump, sd, line, texts)?, character))
        }));
        let answers: Vec<(i32, String)> = question.as_ref().map_or_else(Vec::new, |(_, texts, choices, _)| {
            choices
                .iter()
                .map(|c| {
                    let words = c.line.and_then(|line| self.line(dump, sd, line, *texts));
                    (c.value, words.unwrap_or_else(|| if c.value == 1 { "Yes" } else { "No" }.to_string()))
                })
                .collect()
        });
        let room = ui.available_size() - egui::vec2(0.0, 150.0);
        let width = room.x.min(room.y * 5.0 / 3.0).max(100.0);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, width * 0.6), egui::Sense::hover());
        match self.show_map(ui, session, rect, None) {
            Ok(true) => {
                // The characters are known once the map is open: the scene is then played again with them.
                if self.cast.as_ref().map(|c| c.map) != Some(usize::from(self.map)) {
                    self.cast = self.preview.cast();
                    self.scene = None;
                    self.playing = false;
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
        if let Some((words, character)) = line {
            widget::card(ui, |ui| {
                ui.set_width(width - 30.0);
                ui.label(widget::hint(&speaker(character)));
                egui::ScrollArea::vertical().id_salt("scene_line").max_height(60.0).show(ui, |ui| ui.label(spoken(&words, self.girl)));
            });
        }
        if let Some((number, _, _, chosen)) = question {
            let mut picked = None;
            ui.horizontal_wrapped(|ui| {
                ui.label(widget::hint("Answer:"));
                for (value, words) in &answers {
                    let mark = if *value == chosen { "●" } else { "○" };
                    if widget::button(ui, format!("{mark} {words}")) && *value != chosen {
                        picked = Some(*value);
                    }
                }
            });
            if let Some(value) = picked {
                // The questions that come after depend on this answer.
                self.inputs.answers.retain(|&n, _| n < number);
                self.inputs.answers.insert(number, value);
                self.playing = false;
                self.keep = Some(self.step);
                self.scene = None;
                ui.ctx().request_repaint();
            }
        }
    }
}

impl Module for ScenePage {
    fn title(&self) -> &str {
        "Scenes"
    }

    fn icon(&self) -> &str {
        "🎬"
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        // The application draws the pages that are not open out of sight to load them: this page waits to be seen.
        if !ui.is_visible() {
            return;
        }
        widget::set_page_focus(ui.ctx(), session.focus_page);
        widget::update_navigation(ui);
        let (Some(dump), Some(sd)) = (session.dump.as_ref(), session.sd.as_ref()) else {
            ui.heading("Scenes");
            ui.add_space(8.0);
            widget::missing_card(ui, session.missing().unwrap_or("Choose the dump of the game and the SD card on the Home page."));
            return;
        };
        if self.root.as_deref() != Some(dump.root()) {
            *self = ScenePage { root: Some(dump.root().to_path_buf()), language: gen6_ui::language::preferred() as u16, ..ScenePage::default() };
            self.error = self.read_maps(dump, sd).err();
        }
        if let Some(message) = &self.error {
            ui.label(egui::RichText::new(message).color(color::ROSE));
            return;
        }
        if self.tab == 0 {
            self.update(dump, sd);
        } else {
            self.load_numbers(dump, sd);
        }
        let passed = ui.input(|i| i.stable_dt).min(0.1);
        self.advance(passed);
        self.hear(passed);
        if self.playing {
            ui.ctx().request_repaint();
        }
        if widget::tabs(ui, "scene_mode", &["Play", "Create"], &mut self.tab) {
            self.playing = false;
            self.scene = None;
        }
        self.top_row(ui);
        if self.tab == 1 {
            ui.add_space(6.0);
            self.create(ui, session);
            return;
        }
        if let Some(why) = self.scene.as_ref().and_then(|s| s.2.stopped.as_ref()) {
            ui.label(egui::RichText::new(why).color(color::ROSE));
        }
        ui.add_space(6.0);
        egui::SidePanel::left("scene_side").exact_width(270.0).resizable(false).show_inside(ui, |ui| {
            if let Some(message) = &self.error_of_step {
                ui.label(egui::RichText::new(message).color(gen6_ui::theme::color::ROSE));
            }
            if let (Some(dump), Some(sd)) = (session.dump.clone(), session.sd.clone()) {
                self.this_step(ui, &dump, &sd);
            }
            self.side(ui);
        });
        egui::CentralPanel::default().show_inside(ui, |ui| self.view(ui, session));
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// Only the shared scripts.
    struct Shares<'a>(&'a Garc, bool);
    impl actors::Lengths for Shares<'_> {}
    impl run::World for Shares<'_> {
        fn shared(&mut self, script: i32) -> Option<shared::Shared> {
            shared::load(self.0, None, self.1, script)
        }
    }

    /// With the dump: in a shared script, another answer gives another scene, and the steps before the question stay.
    #[test]
    fn an_answer_changes_the_scene() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        let fields = Garc::open(&dump.archive(shared::ARCHIVE)).unwrap();
        let x_y = dump.game().is_x_y();
        let names = gen6_script::display_names();
        let (mut asked, mut changed) = (0, 0);
        for number in 2000..11100 {
            let Some(script) = shared::load(&fields, None, x_y, number) else { continue };
            let play = |answers| run::play(&script.amx, script.start, &names, &Inputs { version: 26, answers, ..Inputs::default() }, &mut Shares(&fields, x_y));
            let first = play(Default::default());
            let Some((at, other)) = first.steps.iter().enumerate().find_map(|(at, step)| match &step.kind {
                Kind::Question { choices, chosen, .. } => Some((at, choices.iter().find(|c| c.value != *chosen)?.value)),
                _ => None,
            }) else {
                continue;
            };
            asked += 1;
            let second = play([(0, other)].into());
            assert_eq!(first.steps[..at], second.steps[..at], "script {number}");
            changed += usize::from(first.steps.len() != second.steps.len() || first.steps[at + 1..] != second.steps[at + 1..]);
        }
        println!("{asked} scripts ask, {changed} go another way with another answer");
        assert!(asked > 20 && changed * 2 > asked);
    }

    /// With the dump, with the keys only: a card is added to a new scene, and the scene is saved.
    #[test]
    fn the_keys_add_a_card() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let folder = std::env::temp_dir().join(format!("gen6_scene_keys_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let mut session = Session { dump: Some(Dump::open(&root).unwrap()), sd: Some(SdCard::open(folder.to_str().unwrap()).unwrap()), focus_page: true, ..Session::default() };
        let mut added = false;
        for steps in 1..30 {
            let ctx = egui::Context::default();
            let mut page = ScenePage::default();
            let frame = |page: &mut ScenePage, session: &mut Session, key: Option<egui::Key>| {
                let mut input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1326.0, 785.0))), ..Default::default() };
                input.events.extend(key.map(|key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }));
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, session));
                });
            };
            frame(&mut page, &mut session, None);
            page.tab = 1;
            page.map = 6;
            frame(&mut page, &mut session, None);
            frame(&mut page, &mut session, None);
            for _ in 0..steps {
                frame(&mut page, &mut session, Some(egui::Key::Tab));
                frame(&mut page, &mut session, None);
            }
            frame(&mut page, &mut session, Some(egui::Key::Enter));
            frame(&mut page, &mut session, None);
            frame(&mut page, &mut session, None);
            if !page.editor.draft.cards.is_empty() {
                assert_eq!(page.editor.error, None);
                assert!(draft::read(session.sd.as_ref().unwrap(), 6, page.script).is_some(), "the scene is saved");
                added = true;
                break;
            }
        }
        let _ = std::fs::remove_dir_all(&folder);
        assert!(added, "the keys add a card");
    }

    #[test]
    fn a_line_is_said_to_a_boy_or_to_a_girl() {
        let line = "Our [tag 1100 00FF 0403]boygirl![page][color red][tag 1100 00FF 0201]HShe is [tag 0100 0000].";
        assert_eq!(spoken(line, false), "Our boy!\nHe is (name).");
        assert_eq!(spoken(line, true), "Our girl!\nShe is (name).");
        assert_eq!(spoken("[[a] b", false), "[a] b");
    }

    #[test]
    fn a_fade_covers_then_leaves_the_picture() {
        let fades = [run::Fade { start: 10, frames: 10, out: true, kind: 0 }, run::Fade { start: 30, frames: 10, out: false, kind: 0 }];
        assert_eq!(fade_at(&fades, 5.0), None);
        assert_eq!(fade_at(&fades, 25.0), Some(egui::Color32::BLACK));
        assert_eq!(fade_at(&fades, 40.0), None);
    }

    /// With the dump, with the keys only: a button of the top row plays the scene or goes to its next step.
    #[test]
    fn the_keys_move_in_a_scene() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let folder = std::env::temp_dir().join(format!("gen6_scene_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let mut session = Session { dump: Some(Dump::open(&root).unwrap()), sd: Some(SdCard::open(folder.to_str().unwrap()).unwrap()), focus_page: true, ..Session::default() };
        let mut moved = false;
        // Each try starts anew: Tab walks to one more widget of the row.
        for steps in 0..32 {
            let ctx = egui::Context::default();
            let mut page = ScenePage::default();
            let frame = |page: &mut ScenePage, session: &mut Session, key: Option<egui::Key>| {
                let mut input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1326.0, 785.0))), ..Default::default() };
                input.events.extend(key.map(|key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }));
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, session));
                });
            };
            frame(&mut page, &mut session, None);
            frame(&mut page, &mut session, None);
            // A script that has more than one step, in the first map that has one.
            'found: for map in page.maps.iter().map(|m| m.0).collect::<Vec<_>>() {
                page.map = map;
                frame(&mut page, &mut session, None);
                let numbers: Vec<u16> = page.loaded.as_ref().map(|l| l.2.iter().map(|n| n.0).collect()).unwrap_or_default();
                for number in numbers {
                    page.script = number;
                    frame(&mut page, &mut session, None);
                    if page.steps() > 1 {
                        break 'found;
                    }
                }
            }
            assert!(page.steps() > 1, "a scene to move in");
            let start = (page.step, page.playing);
            // Down from the row of tabs goes into the page, Tab passes the lists, and the arrows walk along the buttons.
            let keys = std::iter::once(egui::Key::ArrowDown).chain(std::iter::repeat(egui::Key::Tab).take(steps / 4)).chain(std::iter::repeat(egui::Key::ArrowRight).take(steps % 4));
            for key in keys.chain(std::iter::once(egui::Key::Enter)) {
                frame(&mut page, &mut session, Some(key));
                frame(&mut page, &mut session, None);
            }
            moved |= (page.step, page.playing) != start;
            if moved {
                break;
            }
        }
        let _ = std::fs::remove_dir_all(&folder);
        assert!(moved, "the keys reach a button of the scene");
    }
}
