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

//! A picture of a cutscene of the game (the files of the archive 162) at a frame, for one of the two screens.
//!
//! A cutscene is a list of steps on a timeline. This module reads them at a frame and draws what they show: the camera of its animation,
//! the models, the Pokémon, the particles, the fade of the screens and the logo. It is a preview, not the game: the animations of the
//! bones of the models, the lights and the layouts of the menus are not played.
//!
//! The values of a step are read from its bytes by their place (see `gen6_core::sequence_commands`), whatever the page shows.

use crate::assets::{Choice, EffectFile, Library, ModelFile};
use crate::clip::CameraClip;
use crate::layout::Layout;
use crate::math::{self, V3};
use crate::raster::{draw, Canvas, Item, Shade};
use crate::sim::CAMERA_NEAR;
use gen6_choreography::{MoveChoreography, Shown, Viewer};
use gen6_core::animation::Look;
use gen6_core::model::{parse_model, parse_textures};
use gen6_core::motion::MotionPack;
use gen6_core::posing::{posed, posed_worlds, rest_worlds, Affine};
use gen6_core::Session;
use gen6_effect::{Effect, Placed, View};
use gen6_ui::theme::color;
use gen6_ui::{egui, widget};
use std::collections::HashMap;
use std::rc::Rc;

/// The size of the top screen and of the bottom screen of the console.
pub const TOP: (usize, usize) = (400, 240);
pub const BOTTOM: (usize, usize) = (320, 240);

/// The types of steps that the preview reads.
const MODEL_SHOW: u16 = 1;
const MODEL_MATERIAL: u16 = 7;
const MODEL_JOINT: u16 = 8;
const MODEL_PLACE: u16 = 10;
const MODEL_TURN: u16 = 13;
const MODEL_SIZE: u16 = 14;
const POKEMON_SHOW: u16 = 21;
const POKEMON_SHOW_VIDEO: u16 = 23;
const POKEMON_PLACE: u16 = 24;
const POKEMON_TURN: u16 = 27;
const POKEMON_SIZE: u16 = 28;
const POKEMON_VISIBLE: u16 = 30;
const POKEMON_COLOUR: u16 = 32;
const PARTICLES_START: u16 = 71;
const PARTICLES_PLACE: u16 = 72;
const PARTICLES_SIZE: u16 = 76;
const PARTICLES_STOP: u16 = 79;
const CAMERA_ANIMATION: u16 = 81;
const LOGO_SHOW: u16 = 89;
const LOGO_ANIMATION: u16 = 95;
const FADE_OUT: u16 = 101;
const FADE_IN: u16 = 102;
const FADE_IN_FROM: u16 = 103;
/// The condition of a step that plays for the English game.
const ENGLISH: u16 = 5;
/// The folder of the SD card with the files that the user changed for the title screen.
const DATA_FOLDER: &str = "title/data";
/// The archive of the files that the cutscenes use.
const DATA_ARCHIVE: usize = 152;

/// A step of a cutscene.
#[derive(Clone, Debug)]
struct Step {
    start: i32,
    end: i32,
    group: u16,
    condition: u16,
    kind: u16,
    data: Vec<u8>,
}

impl Step {
    fn int(&self, place: usize) -> i32 {
        self.data.get(4 * place..4 * place + 4).map_or(0, |b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn float(&self, place: usize) -> f32 {
        f32::from_bits(self.int(place) as u32)
    }

    fn vector(&self, place: usize) -> V3 {
        [self.float(place), self.float(place + 1), self.float(place + 2)]
    }
}

/// The files that a cutscene read, each one once.
#[derive(Default)]
pub struct Cutscene {
    steps: Vec<Step>,
    models: HashMap<usize, Option<Rc<ModelFile>>>,
    looks: HashMap<usize, Option<Rc<Look>>>,
    effects: HashMap<usize, Option<Rc<EffectFile>>>,
    cameras: HashMap<usize, Option<Rc<CameraClip>>>,
    packs: HashMap<usize, Option<Rc<MotionPack>>>,
    layouts: HashMap<usize, Option<Rc<Layout>>>,
}

impl Cutscene {
    /// The steps of a cutscene, in the form that this module reads.
    pub fn read(&mut self, choreography: &MoveChoreography) {
        self.steps = choreography.steps.iter().map(|s| Step { start: s.start, end: s.end, group: s.group, condition: s.condition, kind: s.kind, data: s.data.clone() }).collect();
    }

    /// The steps of a cutscene from their numbers: the first frame, the last frame, the group, the condition, the type and the values.
    pub fn read_steps(&mut self, steps: impl IntoIterator<Item = (i32, i32, u16, u16, u16, Vec<u8>)>) {
        self.steps = steps.into_iter().map(|(start, end, group, condition, kind, data)| Step { start, end, group, condition, kind, data }).collect();
    }

    /// Forgets the files that were read: the user changed some.
    pub fn forget(&mut self) {
        self.models.clear();
        self.looks.clear();
        self.effects.clear();
        self.cameras.clear();
        self.packs.clear();
        self.layouts.clear();
    }

    /// The last frame of the cutscene.
    pub fn length(&self) -> i32 {
        self.steps.iter().map(|s| s.end.max(s.start)).max().unwrap_or(0)
    }

    /// The latest step of a kind in a group that has started at the frame.
    fn latest(&self, kind: u16, group: u16, frame: i32) -> Option<&Step> {
        self.steps.iter().filter(|s| s.kind == kind && s.group == group && s.start <= frame).max_by_key(|s| s.start)
    }

    fn file(library: &mut Library, session: &Session, number: usize) -> Option<Vec<u8>> {
        library.cutscene_file(session.sd.as_ref(), number)
    }

    fn model(&mut self, library: &mut Library, session: &Session, number: usize) -> Option<Rc<ModelFile>> {
        if let Some(found) = self.models.get(&number) {
            return found.clone();
        }
        let loaded = Self::file(library, session, number).and_then(|bytes| {
            let model = parse_model(&bytes).ok().filter(|model| !model.meshes.is_empty())?;
            Some(Rc::new(ModelFile { model, textures: parse_textures(&bytes).unwrap_or_default().into_iter().map(|t| (t.name.clone(), t)).collect() }))
        });
        self.models.insert(number, loaded.clone());
        loaded
    }

    fn look(&mut self, library: &mut Library, session: &Session, number: usize) -> Option<Rc<Look>> {
        if let Some(found) = self.looks.get(&number) {
            return found.clone();
        }
        let loaded = Self::file(library, session, number).and_then(|bytes| {
            let mut look = Look::default();
            look.add(&bytes).ok().map(|()| Rc::new(look))
        });
        self.looks.insert(number, loaded.clone());
        loaded
    }

    fn effect(&mut self, library: &mut Library, session: &Session, number: usize) -> Option<Rc<EffectFile>> {
        if let Some(found) = self.effects.get(&number) {
            return found.clone();
        }
        let loaded = Self::file(library, session, number).and_then(|bytes| {
            let effect = Effect::parse(&bytes).ok()?;
            let looks = gen6_effect::looks(&effect);
            Some(Rc::new(EffectFile { effect, looks }))
        });
        self.effects.insert(number, loaded.clone());
        loaded
    }

    /// The animation of the bones of a model: the file, read once.
    fn pack(&mut self, library: &mut Library, session: &Session, number: usize) -> Option<Rc<MotionPack>> {
        if let Some(found) = self.packs.get(&number) {
            return found.clone();
        }
        let loaded = Self::file(library, session, number).and_then(|bytes| MotionPack::parse(&bytes).ok()).map(Rc::new);
        self.packs.insert(number, loaded.clone());
        loaded
    }

    fn camera(&mut self, library: &mut Library, session: &Session, number: usize) -> Option<Rc<CameraClip>> {
        if let Some(found) = self.cameras.get(&number) {
            return found.clone();
        }
        let loaded = Self::file(library, session, number).and_then(|bytes| CameraClip::parse(&bytes)).map(Rc::new);
        self.cameras.insert(number, loaded.clone());
        loaded
    }

    /// The point of view at a frame: the camera of the animation that plays, else a view of the middle of the scene.
    fn view(&mut self, library: &mut Library, session: &Session, frame: i32, aspect: f32) -> View {
        let playing = self.steps.iter().filter(|s| s.kind == CAMERA_ANIMATION && s.start <= frame && frame <= s.end.max(s.start)).max_by_key(|s| s.start).cloned();
        let shot = playing.and_then(|step| {
            let clip = self.camera(library, session, step.int(0).max(0) as usize)?;
            let mut at = (frame - step.start) as f32;
            if clip.frames > 0.0 && (step.int(2) != 0 || clip.repeat) {
                at %= clip.frames;
            }
            Some(clip.at(at))
        });
        let (eye, target, up, angle) = shot.map_or(([0.0, 40.0, 220.0], [0.0, 30.0, 0.0], [0.0, 1.0, 0.0], 30.0), |s| (s.position, s.target, s.up, s.angle));
        let forward = math::normalized(math::sub(target, eye));
        let forward = if forward == [0.0; 3] { [0.0, 0.0, -1.0] } else { forward };
        let mut right = math::normalized(math::cross(forward, up));
        if right == [0.0; 3] {
            right = math::normalized(math::cross(forward, [0.0, 0.0, -1.0]));
        }
        let up = math::cross(right, forward);
        // The angle is the one from the top to the bottom of the screen.
        let _ = aspect;
        View { eye, right, up, forward, focal: 0.5 / (angle.clamp(1.0, 170.0).to_radians() / 2.0).tan(), near: CAMERA_NEAR }
    }

    /// The picture of the cutscene at a frame on a screen (1 the top screen, 2 the bottom screen).
    pub fn picture(&mut self, library: &mut Library, session: &Session, frame: i32, screen: i32) -> Canvas {
        let (width, height) = if screen == 2 { BOTTOM } else { TOP };
        let mut canvas = Canvas::new(width, height);
        let view = self.view(library, session, frame, width as f32 / height as f32);
        let on_screen = |value: i32| value == 0 || value == screen;

        // The models, with the animation of their materials.
        let shows: Vec<Step> = self.steps.iter().filter(|s| s.kind == MODEL_SHOW && s.start <= frame && (frame <= s.end.max(s.start) || s.int(4) != 0)).cloned().collect();
        let mut dressed: Vec<(Rc<ModelFile>, gen6_core::model::Model, gen6_core::posing::Affine)> = Vec::new();
        for step in &shows {
            let Some(file) = self.model(library, session, step.int(0).max(0) as usize) else { continue };
            let mut model = file.model.clone();
            // The mixing steps of these materials start from a buffer that is empty: a white buffer would turn every color white.
            for material in &mut model.materials {
                if material.buffer_color == [255; 4] {
                    material.buffer_color = [0; 4];
                }
            }
            for animation in self.steps.iter().filter(|s| s.kind == MODEL_MATERIAL && s.group == step.group && s.start <= frame).cloned().collect::<Vec<_>>() {
                if let Some(look) = self.look(library, session, animation.int(0).max(0) as usize) {
                    let mut at = (frame - animation.start) as f32;
                    if look.length > 0.0 && animation.int(2) != 0 {
                        at %= look.length;
                    }
                    look.apply(&mut model, at);
                }
            }
            // The meshes of these models follow one bone each, and their vertices are in the space of that bone.
            let joint_step = self.steps.iter().filter(|s| s.kind == MODEL_JOINT && s.group == step.group && s.start <= frame).max_by_key(|s| s.start).cloned();
            let moved = joint_step.and_then(|joint| {
                let pack = self.pack(library, session, joint.int(0).max(0) as usize)?;
                let motion = pack.motion(0).ok()?;
                let mut at = (frame - joint.start) as f32;
                if motion.frames > 0 && joint.int(2) != 0 {
                    at %= f32::from(motion.frames);
                }
                Some(posed_worlds(&model, &pack, &motion.pose(pack.joints.len(), at)))
            });
            let worlds = moved.unwrap_or_else(|| rest_worlds(&model.bones));
            follow_bones(&mut model, &worlds);
            let place = self.latest(MODEL_PLACE, step.group, frame).map_or([0.0; 3], |s| s.vector(0));
            let turn = self.latest(MODEL_TURN, step.group, frame).map_or([0.0; 3], |s| math::radians(s.vector(0)));
            let size = self.latest(MODEL_SIZE, step.group, frame).map_or([1.0; 3], |s| s.vector(0));
            dressed.push((file, model, math::matrix(place, turn, size)));
        }
        let items: Vec<Item> = dressed.iter().map(|(file, model, matrix)| Item { model, textures: &file.textures, matrix: *matrix, shade: Shade::Place }).collect();
        draw(&mut canvas, &view, &items);

        // The Pokémon.
        let pokemon: Vec<Step> = self.steps.iter().filter(|s| (s.kind == POKEMON_SHOW || s.kind == POKEMON_SHOW_VIDEO) && s.start <= frame && frame <= s.end.max(s.start)).cloned().collect();
        let mut shown_pokemon = Vec::new();
        for step in &pokemon {
            if self.latest(POKEMON_VISIBLE, step.group, frame).is_some_and(|s| s.int(0) == 0) {
                continue;
            }
            let choice = Choice { species: step.int(0).max(1) as usize, form: step.int(1).max(0) as usize, shiny: false, female: step.int(2) == 1 };
            let Ok(asset) = library.pokemon(session, choice) else { continue };
            let moved = asset.motions.as_ref().and_then(|pack| {
                let motion = pack.motion(0).ok()?;
                let pose = motion.pose(pack.joints.len(), ((frame - step.start).max(0) % 60) as f32);
                Some(posed(&asset.model, pack, &pose))
            });
            let model = moved.unwrap_or_else(|| asset.model.clone());
            let place = self.latest(POKEMON_PLACE, step.group, frame).map_or([0.0; 3], |s| s.vector(0));
            let turn = self.latest(POKEMON_TURN, step.group, frame).map_or([0.0; 3], |s| math::radians(s.vector(0)));
            let size = self.latest(POKEMON_SIZE, step.group, frame).map_or([1.0; 3], |s| s.vector(0));
            // The cutscenes show the Pokémon at the size of its model.
            let matrix = math::matrix(place, turn, math::scaled(size, 1.0));
            // The color that covers the Pokémon, with its strength from 0 to 255.
            let (tint, strength) = match self.latest(POKEMON_COLOUR, step.group, frame) {
                Some(change) => {
                    let part = if change.end > change.start { ((frame - change.start) as f32 / (change.end - change.start) as f32).clamp(0.0, 1.0) } else { 1.0 };
                    let colour = |from: usize| [change.int(from) as f32 / 255.0, change.int(from + 1) as f32 / 255.0, change.int(from + 2) as f32 / 255.0];
                    (colour(0), math::lerp(change.int(3) as f32, change.int(7) as f32, part) / 255.0)
                }
                None => ([0.0; 3], 0.0),
            };
            shown_pokemon.push((asset, model, matrix, tint, strength));
        }
        let items: Vec<Item> = shown_pokemon.iter().map(|(asset, model, matrix, tint, strength)| Item { model, textures: &asset.textures, matrix: *matrix, shade: Shade::Pokemon { tint: *tint, strength: *strength } }).collect();
        draw(&mut canvas, &view, &items);

        // The particles.
        let starts: Vec<Step> = self.steps.iter().filter(|s| s.kind == PARTICLES_START && on_screen(s.int(1)) && s.start <= frame && frame <= s.end.max(s.start)).cloned().collect();
        let mut effects = Vec::new();
        for step in &starts {
            let Some(file) = self.effect(library, session, step.int(0).max(0) as usize) else { continue };
            let origin = self.latest(PARTICLES_PLACE, step.group, frame).map_or([0.0; 3], |s| s.vector(0));
            let scale = self.latest(PARTICLES_SIZE, step.group, frame).map_or([1.0; 3], |s| s.vector(0));
            let stop = self.steps.iter().find(|s| s.kind == PARTICLES_STOP && s.group == step.group && s.start >= step.start && s.start <= frame).map(|s| (s.start - step.start) as f32);
            effects.push((file, (frame - step.start) as f32, stop, origin, scale));
        }
        let placed: Vec<Placed> = effects.iter().map(|(file, at, stop, origin, scale)| Placed { effect: &file.effect, looks: &file.looks, frame: *at, stop: *stop, origin: *origin, axes: gen6_effect::turned_axes([0.0; 3]), scale: *scale }).collect();
        if !placed.is_empty() {
            let (seen, _) = gen6_effect::seen(&placed, &view, width as f32 / height as f32);
            gen6_effect::mix(&seen, &view, &mut canvas.color, Some(&canvas.depth), width, height);
        }

        // The layout of the logo and of the menus, for the English game, with its animation.
        let shown = self.steps.iter().filter(|s| s.kind == LOGO_SHOW && s.start <= frame && frame <= s.end.max(s.start) && s.condition == ENGLISH).max_by_key(|s| s.start).cloned();
        if let Some(step) = shown.filter(|_| screen == 1) {
            let number = step.int(0).max(0) as usize;
            if !self.layouts.contains_key(&number) {
                let loaded = library.layout_file(session.sd.as_ref(), number).and_then(|bytes| Layout::parse(&bytes)).map(Rc::new);
                self.layouts.insert(number, loaded);
            }
            let playing = self.steps.iter().filter(|s| s.kind == LOGO_ANIMATION && s.group == step.group && s.start <= frame).max_by_key(|s| s.start).map(|s| (s.int(1).max(0) as usize, (frame - s.start) as f32));
            if let Some(Some(layout)) = self.layouts.get(&number) {
                layout.draw(&mut canvas, playing);
            }
        }

        // The fade of the screen: the last step that started decides the color and the strength.
        let mut fades: Vec<&Step> = self.steps.iter().filter(|s| matches!(s.kind, FADE_OUT | FADE_IN | FADE_IN_FROM) && s.start <= frame).collect();
        fades.sort_by_key(|s| s.start);
        let (mut colour, mut strength) = ([0.0f32; 3], 0.0f32);
        for fade in fades {
            let (screens, tint) = match fade.kind {
                FADE_OUT | FADE_IN_FROM => (fade.int(1), fade.int(0)),
                _ => (fade.int(0), -1),
            };
            if !on_screen(screens) {
                continue;
            }
            if tint >= 0 {
                colour = if tint == 0 { [255.0; 3] } else { [0.0; 3] };
            }
            let part = if fade.end > fade.start { ((frame - fade.start) as f32 / (fade.end - fade.start) as f32).clamp(0.0, 1.0) } else { 1.0 };
            strength = if fade.kind == FADE_OUT { part } else { 1.0 - part };
        }
        canvas.cover(colour, strength);
        canvas
    }
}

/// Moves the vertices of a model to the space of the model: each one is in the space of its first bone.
fn follow_bones(model: &mut gen6_core::model::Model, worlds: &[Affine]) {
    for mesh in &mut model.meshes {
        for vertex in &mut mesh.vertices {
            if let Some(world) = worlds.get(vertex.bones[0] as usize) {
                vertex.position = world.point(vertex.position);
                vertex.normal = world.direction(vertex.normal);
            }
        }
    }
}

/// The viewer of the page of the cutscenes: the two buttons of the screens, the controls of the time and the picture.
pub struct CutsceneViewer {
    library: Library,
    cutscene: Cutscene,
    /// The file that the cutscene is for, and the number of changes of the files of the studio when it was read.
    read_for: Option<(usize, u64)>,
    playing: bool,
    repeat: bool,
    frame: i32,
    last_tick: Option<std::time::Instant>,
    /// The screen that the picture shows: 1 the top screen, 2 the bottom screen. A file that the user chose gets its own screen.
    screen: i32,
    screen_of: Option<usize>,
    texture: Option<egui::TextureHandle>,
    drawn: Option<(i32, i32, usize, u64)>,
}

impl Default for CutsceneViewer {
    fn default() -> Self {
        CutsceneViewer { library: Library::default(), cutscene: Cutscene::default(), read_for: None, playing: true, repeat: true, frame: 0, last_tick: None, screen: 1, screen_of: None, texture: None, drawn: None }
    }
}

/// The frames of a cutscene in a second.
const FRAMES_PER_SECOND: f32 = 60.0;

impl Viewer for CutsceneViewer {
    fn ui(&mut self, ui: &mut egui::Ui, session: &Session, shown: Shown<'_>) {
        if self.library.use_session(session) {
            self.cutscene.forget();
            self.drawn = None;
        }
        // The cutscene is read again when the file or the files of the studio change.
        let stamp = gen6_core::change_count();
        if self.read_for != Some((shown.file, stamp)) {
            self.read_for = Some((shown.file, stamp));
            self.cutscene.read(shown.choreography);
            self.cutscene.forget();
            self.library.forget();
            self.drawn = None;
        }
        // The title screens: the top one for the files 2 and 3, the bottom one for the files 85 and 86.
        if self.screen_of != Some(shown.file) {
            self.screen_of = Some(shown.file);
            self.screen = if matches!(shown.file, 85 | 86) { 2 } else { 1 };
        }
        let length = self.cutscene.length().max(1);
        let steps_in_view = shown.choreography.steps.len();
        widget::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(widget::title("Preview"));
                for (screen, name) in [(1, "Top screen"), (2, "Bottom screen")] {
                    if ui.selectable_label(self.screen == screen, name).clicked() {
                        self.screen = screen;
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                if widget::button(ui, if self.playing { "Pause" } else { "Play" }) {
                    self.playing = !self.playing;
                    self.last_tick = None;
                }
                if widget::button(ui, "Start") {
                    self.frame = 0;
                }
                ui.checkbox(&mut self.repeat, "Repeat");
                let mut frame = self.frame;
                if ui.add(egui::Slider::new(&mut frame, 0..=length).text("frame").integer()).changed() {
                    self.frame = frame;
                    self.playing = false;
                }
            });
            let now = std::time::Instant::now();
            if self.playing {
                let seconds = self.last_tick.map_or(0.0, |t| now.duration_since(t).as_secs_f32().min(0.25));
                self.frame += (seconds * FRAMES_PER_SECOND).round() as i32;
                if self.frame > length {
                    self.frame = if self.repeat { 0 } else { length };
                    self.playing = self.repeat;
                }
                ui.ctx().request_repaint();
            }
            self.last_tick = Some(now);
            let key = (self.frame, self.screen, shown.file, stamp);
            if self.drawn != Some(key) || self.texture.is_none() {
                let canvas = self.cutscene.picture(&mut self.library, session, self.frame, self.screen);
                let image = egui::ColorImage::from_rgba_unmultiplied([canvas.width, canvas.height], &canvas.rgba());
                self.texture = Some(gen6_ui::textures::load(ui.ctx(), "cutscene_preview", image, egui::TextureOptions::LINEAR));
                self.drawn = Some(key);
            }
            if let Some(texture) = &self.texture {
                let (width, height) = if self.screen == 2 { BOTTOM } else { TOP };
                let scale = (ui.available_width() / width as f32).clamp(0.5, 2.0);
                let (rect, _) = ui.allocate_exact_size(egui::vec2(width as f32 * scale, height as f32 * scale), egui::Sense::hover());
                ui.painter().image(texture.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
            }
            ui.label(widget::hint(&format!("{steps_in_view} steps.")));
            let _ = color::muted();
        });
    }

    fn frame(&self) -> i32 {
        self.frame
    }

    fn go_to(&mut self, frame: i32) {
        self.frame = frame.max(0);
        self.playing = false;
    }
}

impl Library {
    /// A layout that the cutscenes use (a bundle of the archive 152): the file of the SD card that the user changed, else the one of the game.
    pub fn layout_file(&mut self, sd: Option<&gen6_core::SdCard>, number: usize) -> Option<Vec<u8>> {
        if let Some(bytes) = sd.and_then(|sd| sd.read(&format!("layout/{DATA_ARCHIVE}/{number}.bin"))) {
            return Some(bytes);
        }
        self.archive(DATA_ARCHIVE)?.first_file(number).map(<[u8]>::to_vec)
    }

    /// A file that the cutscenes use (the archive 152): the file of the SD card that the user changed, else the one of the game.
    pub fn cutscene_file(&mut self, sd: Option<&gen6_core::SdCard>, number: usize) -> Option<Vec<u8>> {
        if let Some(bytes) = sd.and_then(|sd| sd.read(&format!("{DATA_FOLDER}/{number}.bin"))) {
            return if gen6_core::lz::is_compressed(&bytes) { gen6_core::lz::decompress(&bytes).ok() } else { Some(bytes) };
        }
        self.archive(DATA_ARCHIVE)?.first_file_decompressed(number)
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use gen6_core::{Dump, Garc};

    /// With the dump: the title screens are drawn at some frames without a panic, and something is on the picture. With `CUTSCENE_OUT`, the
    /// pictures are written there.
    #[test]
    fn the_title_screens_are_drawn() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        // The numbers of the files of the title screens are the ones of Omega Ruby and Alpha Sapphire.
        if gen6_core::game::Game::current().is_x_y() {
            return;
        }
        let session = Session { dump: Some(dump.clone()), ..Session::default() };
        let garc = Garc::open(&dump.archive(162)).unwrap();
        let mut library = Library::default();
        library.use_session(&session);
        for (file, screen) in [(3usize, 1), (86, 2)] {
            let sequence = gen6_choreography::parse_cutscene(&garc.first_file_decompressed(file).unwrap()).unwrap();
            let mut cutscene = Cutscene::default();
            cutscene.read(&sequence);
            for frame in [0, 100, 220, 300, 600, 1500, 2400] {
                let canvas = cutscene.picture(&mut library, &session, frame, screen);
                let lit = canvas.color.iter().filter(|c| c.iter().any(|v| *v > 8.0)).count();
                if let Ok(folder) = std::env::var("CUTSCENE_OUT") {
                    let rgba = canvas.rgba();
                    image::RgbaImage::from_raw(canvas.width as u32, canvas.height as u32, rgba).unwrap().save(format!("{folder}/title_{file}_{frame}.png")).unwrap();
                }
                eprintln!("CUTSCENE file {file} frame {frame}: {lit} lit pixels");
            }
        }
    }
}
