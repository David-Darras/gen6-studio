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

//! A picture of a cutscene of the game at a frame, for one of the two screens.
//!
//! [`crate::play`] runs the steps and says what is on the screen; this module draws it as the game does: the groups of the scene one after
//! the other (what is behind, the scene, the Pokémon in their frames, what is in front, the effects on the screen), then the layouts, the
//! texts and the curtain.
//!
//! The values of a step are read from its bytes by their place (see `gen6_core::sequence_commands`), whatever the page shows.

use crate::assets::{Library, ModelFile, Pokemon};
use crate::files::{Body, Files};
use crate::layout::PaneChange;
use crate::math::{self, V3};
use crate::play::{self, kinds, Curtain, Family, Given, Glow, Play, Scene, Shown, Source, Sources, Step, Thing, Words, START_ANGLE};
use crate::raster::{determinant, draw, Canvas, Item, Shade};
use gen6_choreography::MoveChoreography;
use gen6_core::fashion::Clothes;
use gen6_core::game::Game;
use gen6_core::gpu::{Lamp, OWN_LAMP};
use gen6_core::model::{Model, Texture};
use gen6_core::posing::{posed, posed_by_values, Affine};
use gen6_core::render::{draw_scene_in_picture, Picture, Seen};
use gen6_core::Session;
use gen6_effect::{Placed, View};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

/// The size of the top screen and of the bottom screen of the console.
pub const TOP: (usize, usize) = (400, 240);
pub const BOTTOM: (usize, usize) = (320, 240);

/// The groups of the drawing that the steps name.
const IN_FRONT: i32 = 3;
const LAST: i32 = 4;
const POKEMON: i32 = 5;
const ON_SCREEN: i32 = 8;
const BEHIND: i32 = 9;
const AFTER: i32 = 10;
/// The group of everything that names no other one.
const SCENE: i32 = -1;

/// The camera of the effects on the screen, and the one of the frames of the Pokémon.
const SCREEN_CAMERA: play::Shot = ([0.0, 0.0, 75.0], [0.0; 3], [0.0, 1.0, 0.0], START_ANGLE, 0.1, 10_000.0);
const FRAME_CAMERA: play::Shot = ([0.0, 0.0, 4.0], [0.0; 3], [0.0, 1.0, 0.0], 30.0, 0.3, 20.0);
/// The turn of a Pokémon in its frame.
const FRAME_TURN: f32 = -20.0;

/// How the game plays a file: which part of the game starts it decides the order of the groups, the camera of the start and the texts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stage {
    /// The groups, from the first one that is drawn to the last one.
    order: &'static [i32],
    pub camera: [V3; 2],
    /// True for a cutscene that shows its scene on the bottom screen.
    pub bottom: bool,
    /// The clothes of the player.
    clothes: Clothes,
    /// The window of the texts of the screen that plays the cutscene.
    window: Option<(usize, &'static str)>,
    /// True for a cutscene that the game shows over the map.
    pub over_map: bool,
    texts: Texts,
}

/// Where the texts of a cutscene are.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Texts {
    /// The cutscene has no text, or its place is not known.
    None,
    /// A file of the texts of the story: the lines of the step "Text: say".
    Story(usize),
    /// The texts that the game gives: true for the texts of the story, the file, and the line of each text.
    Given(bool, usize, &'static [usize]),
}

const FIELD_ORDER: &[i32] = &[BEHIND, IN_FRONT, SCENE, POKEMON, LAST, ON_SCREEN, AFTER];
const POKEMON_FIRST: &[i32] = &[POKEMON, BEHIND, IN_FRONT, SCENE, LAST, ON_SCREEN, AFTER];
const TITLE_ORDER: &[i32] = &[SCENE, 1, 2, IN_FRONT, LAST, POKEMON, 6, 7, ON_SCREEN, BEHIND, AFTER];

/// The camera of the start: the one of the cutscenes of the maps, the one of the cutscenes over a map, and the one of the title screen.
const FAR_CAMERA: [V3; 2] = [[0.0, 0.0, 800.0], [0.0; 3]];
const NEAR_CAMERA: [V3; 2] = [[0.0, 0.0, 400.0], [0.0; 3]];
const TITLE_CAMERA: [V3; 2] = [[0.0, 1.2, 9.5], [0.0, 0.0, -10.0]];
const EVOLUTION_CAMERA: [V3; 2] = [[0.0, 0.0, 1.0], [0.0; 3]];

/// The windows of the texts of the trades (and of the eggs) and of the evolutions: the archive and the name of the layout.
const TRADE_WINDOW: (usize, &str) = (112, "trade_demo_upper.bclyt");
const EVOLUTION_WINDOW: (usize, &str) = (131, "shinka_demo_upper.bclyt");

/// The gray in the place of the map, for the cutscenes that the game shows over it.
const MAP: V3 = [92.0, 98.0, 106.0];

/// The lines that the game gives to the cutscenes: the ones of a chapter or of a gym, by their number.
const BY_NUMBER: &[usize] = &[0, 1, 2, 3, 4, 5, 6, 7];

impl Stage {
    /// How the game plays a file of the open game.
    pub fn of(file: usize) -> Stage {
        let stage = |order, camera, texts| Stage { order, camera, bottom: false, clothes: Clothes::Start, window: None, over_map: camera == NEAR_CAMERA, texts };
        let traded = |stage| Stage { window: Some(TRADE_WINDOW), ..stage };
        if Game::current().is_x_y() {
            return match file {
                0..=3 | 51 | 56 | 57 => stage(FIELD_ORDER, NEAR_CAMERA, Texts::None),
                // The player sleeps.
                13 => Stage { clothes: Clothes::Night, ..stage(FIELD_ORDER, FAR_CAMERA, Texts::None) },
                14 => stage(FIELD_ORDER, FAR_CAMERA, Texts::Story(152)),
                16..=21 | 58 => stage(FIELD_ORDER, NEAR_CAMERA, Texts::Given(false, 103, BY_NUMBER)),
                22 | 23 => stage(FIELD_ORDER, FAR_CAMERA, Texts::Story(150)),
                40 => stage(FIELD_ORDER, FAR_CAMERA, Texts::Story(149)),
                43..=50 => stage(FIELD_ORDER, NEAR_CAMERA, Texts::Given(true, 148, BY_NUMBER)),
                59 | 60 => stage(FIELD_ORDER, FAR_CAMERA, Texts::Story(151)),
                25 | 27 | 28 | 30 | 63 | 64 => stage(TITLE_ORDER, TITLE_CAMERA, Texts::None),
                26 | 29 => Stage { bottom: true, ..stage(TITLE_ORDER, TITLE_CAMERA, Texts::None) },
                32 | 65 => traded(stage(POKEMON_FIRST, FAR_CAMERA, Texts::Given(false, 30, &[35, 38, 41]))),
                33 => traded(stage(POKEMON_FIRST, FAR_CAMERA, Texts::Given(false, 30, &[36, 37, 40]))),
                34 | 35 => traded(stage(POKEMON_FIRST, FAR_CAMERA, Texts::Given(false, 30, &[29, 31, 33]))),
                52 => traded(stage(POKEMON_FIRST, FAR_CAMERA, Texts::Given(true, 58, &[38, 39]))),
                53..=55 => Stage { window: Some(EVOLUTION_WINDOW), ..stage(POKEMON_FIRST, EVOLUTION_CAMERA, Texts::Given(false, 45, &[0, 1, 2])) },
                _ => stage(FIELD_ORDER, FAR_CAMERA, Texts::None),
            };
        }
        match file {
            2 | 3 => stage(TITLE_ORDER, TITLE_CAMERA, Texts::None),
            85 | 86 => Stage { bottom: true, ..stage(TITLE_ORDER, TITLE_CAMERA, Texts::None) },
            34 | 64..=68 => stage(POKEMON_FIRST, FAR_CAMERA, Texts::None),
            61..=63 => stage(POKEMON_FIRST, EVOLUTION_CAMERA, Texts::None),
            _ => stage(FIELD_ORDER, FAR_CAMERA, Texts::None),
        }
    }

    /// The one of the title screens.
    pub fn title(bottom: bool) -> Stage {
        Stage { order: TITLE_ORDER, camera: TITLE_CAMERA, bottom, clothes: Clothes::Start, window: None, over_map: false, texts: Texts::None }
    }

    /// True when the texts of the cutscene can be shown.
    fn has_texts(&self) -> bool {
        self.texts != Texts::None
    }
}

/// The files of the text windows: the one of the talks and the one of the black screen.
fn window_file(window: i32) -> usize {
    match (Game::current().is_x_y(), window) {
        (true, 0) => 481,
        (true, _) => 482,
        (false, 0) => 1137,
        (false, _) => 1138,
    }
}

/// A cutscene that is being shown.
pub struct Cutscene {
    steps: Vec<Step>,
    files: Files,
    play: Play,
    pub stage: Stage,
    pub given: Given,
    /// The objects that the user took out of the picture: the type, the object number and the first frame of the step that shows each one.
    pub hidden: BTreeSet<(u16, u16, i32)>,
}

/// An object of a cutscene, by the step that shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Object {
    pub key: (u16, u16, i32),
    pub family: Family,
    pub source: Source,
}

impl Default for Cutscene {
    fn default() -> Self {
        Cutscene { steps: Vec::new(), files: Files::default(), play: Play::default(), stage: Stage::title(false), given: Given::default(), hidden: BTreeSet::new() }
    }
}

/// What holds the pictures of a model.
pub enum Owner {
    File(Rc<ModelFile>),
    Pokemon(Rc<Pokemon>),
    Body(Rc<Body>),
    Pictures(HashMap<String, Texture>),
}

impl Owner {
    fn textures(&self) -> &HashMap<String, Texture> {
        match self {
            Owner::File(file) => &file.textures,
            Owner::Pokemon(pokemon) => &pokemon.textures,
            Owner::Body(body) => &body.textures,
            Owner::Pictures(pictures) => pictures,
        }
    }
}

/// A model with the pose and the look of its frame.
pub struct Dressed {
    owner: Owner,
    pub model: Model,
    pub matrix: Affine,
    tint: (V3, f32),
    /// The light of a Trainer alone, when a step gave its color.
    light: Option<V3>,
    pokemon: bool,
    /// How far the picture of the model moves on the screen, in pixels, when it has its own frame.
    frame: Option<[f32; 2]>,
}

impl Dressed {
    /// A model with its own colors and its own light.
    pub fn plain(owner: Owner, model: Model, matrix: Affine) -> Dressed {
        Dressed { owner, model, matrix, tint: ([0.0; 3], 0.0), light: None, pokemon: false, frame: None }
    }
}

/// The lowest and the highest corners of a model.
fn bounds(model: &Model) -> (V3, V3) {
    let mut out = ([f32::MAX; 3], [f32::MIN; 3]);
    for vertex in model.meshes.iter().filter(|mesh| !mesh.hidden).flat_map(|mesh| &mesh.vertices) {
        for k in 0..3 {
            out.0[k] = out.0[k].min(vertex.position[k]);
            out.1[k] = out.1[k].max(vertex.position[k]);
        }
    }
    out
}

/// Changes the distances of a picture from the ones of a camera to the ones of another one: the chip compares the values of the depth, not
/// the distances, and a scene can have several cameras.
fn change_depth(canvas: &mut Canvas, from: (f32, f32), to: (f32, f32)) {
    if from == to {
        return;
    }
    let value = |(near, far): (f32, f32), distance: f32| far / (far - near) * (1.0 - near / distance);
    for depth in canvas.depth.iter_mut().filter(|depth| **depth < f32::MAX) {
        let kept = value(from, depth.max(from.0)).clamp(0.0, 1.0);
        let left = 1.0 - kept * (to.1 - to.0) / to.1;
        *depth = if left <= to.0 / to.1 { to.1 } else { to.0 / left };
    }
}

/// What names an object of a cutscene.
fn key_of(step: &Step) -> (u16, u16, i32) {
    (step.kind, step.group, step.start)
}

fn drawing_group(thing: &Thing, order: &[i32]) -> i32 {
    match thing.source {
        Source::Particles { screen: true, .. } => ON_SCREEN,
        _ if order.contains(&thing.layer) => thing.layer,
        _ => SCENE,
    }
}

impl Cutscene {
    /// A cutscene without steps, on its stage.
    pub fn on(stage: Stage) -> Cutscene {
        Cutscene { stage, ..Cutscene::default() }
    }

    /// The steps of a cutscene, in the form that this module reads.
    pub fn read(&mut self, choreography: &MoveChoreography) {
        self.read_steps(choreography.steps.iter().map(|s| (s.start, s.end, s.group, s.condition, s.kind, s.data.clone())));
    }

    /// The steps of a cutscene from their numbers: the first frame, the last frame, the group, the condition, the type and the values.
    pub fn read_steps(&mut self, steps: impl IntoIterator<Item = (i32, i32, u16, u16, u16, Vec<u8>)>) {
        self.steps = steps.into_iter().map(|(start, end, group, condition, kind, data)| Step { start, end, group, condition, kind, data }).collect();
        self.play.forget();
    }

    /// The files that the cutscene read.
    pub fn files(&mut self) -> &mut Files {
        &mut self.files
    }

    /// Forgets the files that were read: the user changed some.
    pub fn forget(&mut self) {
        self.files = Files::default();
        self.play.forget();
    }

    /// The last frame of the cutscene.
    pub fn length(&self) -> i32 {
        self.steps.iter().filter(|s| self.given.plays(s.condition)).map(|s| s.end.max(s.start)).max().unwrap_or(0)
    }

    /// The objects that the cutscene shows from its start to its end, in the order of the steps.
    pub fn objects(&self) -> Vec<Object> {
        let shown = self.steps.iter().filter(|step| self.given.plays(step.condition));
        shown.filter_map(|step| play::object_of(step, &self.given).map(|(family, source, _)| Object { key: key_of(step), family, source })).collect()
    }

    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// What was on the screens at the last picture.
    pub fn scene(&self) -> &Scene {
        &self.play.scene
    }

    /// The frames where the game waits for a button.
    pub fn waits(&self) -> BTreeSet<i32> {
        self.steps.iter().filter(|s| s.kind == kinds::WAIT_BUTTON && self.given.plays(s.condition)).map(|s| s.start).collect()
    }

    /// The frames that the animations play more, while the cutscene waits at a frame.
    pub fn hold(&mut self, holds: &[(i32, i32)]) {
        self.play.hold(holds);
    }

    /// The picture of the cutscene at a frame on a screen (1 the top screen, 2 the bottom screen).
    pub fn picture(&mut self, library: &mut Library, session: &Session, frame: i32, screen: i32) -> Canvas {
        self.given.camera = self.stage.camera;
        self.given.clothes = self.stage.clothes;
        let Cutscene { steps, files, play, stage, given, hidden } = self;
        let mut sources = Sources { files, library, session };
        play.go_to(steps, given, &mut sources, frame);
        let now = play.clock_at(frame) as f32;
        let (width, height) = if screen == 2 { BOTTOM } else { TOP };
        let mut canvas = Canvas::new(width, height);
        if stage.over_map && stage.bottom == (screen == 2) {
            canvas.color.fill(MAP);
        }
        let scene = &play.scene;
        let own = stage.bottom == (screen == 2);
        if own {
            let mut layouts = Vec::new();
            for shown in scene.layouts.values().filter(|shown| shown.visible || (shown.file == play::OWN_WINDOW && !shown.texts.is_empty())) {
                layouts.push(shown);
            }
            if !scene.layout_in_front {
                draw_layouts(&mut canvas, &layouts, stage, given, now, &mut sources);
            }
            let shot = play.shot(given, &mut sources, now);
            let shown = |thing: &Thing| thing.visible && steps.get(thing.step).is_none_or(|step| !hidden.contains(&key_of(step)));
            draw_scene(&mut canvas, scene, &shown, shot, stage.order, given, now, &mut sources);
            if let Some(glow) = scene.glow {
                shine(&mut canvas, glow);
            }
            if scene.layout_in_front {
                draw_layouts(&mut canvas, &layouts, stage, given, now, &mut sources);
            }
            if let (Some((line, window)), Texts::Story(file)) = (scene.window, stage.texts) {
                draw_window(&mut canvas, window, file, line, given, &mut sources);
            }
        }
        let Curtain { black, strength } = scene.curtains[usize::from(screen == 2)];
        canvas.cover(if black { [0.0; 3] } else { [1.0; 3] }, strength);
        canvas
    }
}

/// The colors of the sky, from the top of the picture to its middle, by the hour (the day, the evening, the night).
const SKY: &[[[f32; 3]; 2]] = &[[[70.0, 140.0, 220.0], [178.0, 216.0, 244.0]], [[92.0, 88.0, 150.0], [250.0, 160.0, 96.0]], [[8.0, 12.0, 40.0], [28.0, 40.0, 92.0]]];

fn draw_scene(canvas: &mut Canvas, scene: &Scene, shown: &dyn Fn(&Thing) -> bool, shot: play::Shot, order: &[i32], given: &Given, now: f32, sources: &mut Sources) {
    if scene.sky.is_some() {
        let [top, middle] = SKY[usize::from(given.time.clamp(1, 3)) - 1];
        canvas.gradient(top, middle);
    }
    let view = play::view_of(shot);
    let mut range = (shot.4.max(0.01), shot.5);
    let lamps = lamps(scene, &view, now, sources);
    for &group in order {
        let things: Vec<&Thing> = scene.things.iter().filter(|thing| shown(thing) && drawing_group(thing, order) == group).collect();
        if things.is_empty() {
            continue;
        }
        let dressed: Vec<Dressed> = things.iter().filter(|thing| thing.family != Family::Particles).filter_map(|thing| dress(thing, now, sources)).collect();
        let mut use_range = |canvas: &mut Canvas, new: (f32, f32)| {
            change_depth(canvas, range, new);
            range = new;
        };
        let usual = (shot.4.max(0.01), shot.5);
        // A Pokémon in a frame has its own camera, and comes first. A model that empties the depth changes what the next models hide:
        // then they are drawn in the order in which the steps made them.
        let empties = |one: &Dressed| one.model.materials.iter().any(|material| material.gpu.as_ref().is_some_and(|gpu| gpu.whole_screen));
        let mut parts: Vec<Vec<&Dressed>> = Vec::new();
        if dressed.iter().any(empties) {
            parts.extend(dressed.iter().map(|one| vec![one]));
        } else {
            let (framed, plain): (Vec<&Dressed>, Vec<&Dressed>) = dressed.iter().partition(|one| one.frame.is_some());
            parts.extend(framed.into_iter().map(|one| vec![one]));
            parts.push(plain);
        }
        for part in parts.iter().filter(|part| !part.is_empty()) {
            if empties(part[0]) {
                canvas.depth.fill(f32::MAX);
            } else if part[0].frame.is_some() {
                use_range(canvas, (FRAME_CAMERA.4, FRAME_CAMERA.5));
                draw_models(canvas, &play::view_of(FRAME_CAMERA), part, None);
            } else {
                use_range(canvas, usual);
                draw_models(canvas, &view, part, lamps.as_deref());
            }
        }
        let on_screen = group == ON_SCREEN;
        let mut effects = Vec::new();
        for thing in things.iter().filter(|thing| thing.family == Family::Particles) {
            let Source::Particles { file, .. } = thing.source else { continue };
            if let Some(file) = sources.files.effect(sources.library, sources.session, file) {
                effects.push((file, *thing));
            }
        }
        let placed: Vec<Placed> = effects
            .iter()
            .map(|(file, thing)| {
                let axes = match thing.axes {
                    // The effects take the directions of their axes one after the other.
                    Some(axes) => std::array::from_fn(|axis| std::array::from_fn(|k| axes[k][axis])),
                    None => gen6_effect::turned_axes(thing.turn),
                };
                let born = thing.born as f32;
                Placed { effect: &file.effect, looks: &file.looks, frame: now - born, stop: thing.stopped.map(|stop| stop as f32 - born), origin: thing.place, axes, scale: thing.size }
            })
            .collect();
        if placed.is_empty() {
            continue;
        }
        let view = if on_screen { play::view_of(SCREEN_CAMERA) } else { view.clone() };
        if !on_screen {
            use_range(canvas, usual);
        }
        let (seen, _) = gen6_effect::seen(&placed, &view, canvas.width as f32 / canvas.height as f32);
        let depth = (!on_screen).then_some(canvas.depth.as_slice());
        gen6_effect::mix(&seen, &view, &mut canvas.color, depth, canvas.width, canvas.height);
    }
    if let Some(blur) = scene.blur {
        change_depth(canvas, range, (shot.4.max(0.01), shot.5));
        blur_by_distance(canvas, blur);
    }
}

/// The lights of the scene, for each set of the materials, in the space of a camera.
fn lamps(scene: &Scene, view: &View, now: f32, sources: &mut Sources) -> Option<Vec<Vec<Lamp>>> {
    let (file, sets) = scene.lights?;
    let lights = sources.files.lights(sources.library, sources.session, file)?;
    let sets = sources.files.light_sets(sources.library, sources.session, sets)?;
    let seen = |v: V3| [math::dot(v, view.right), math::dot(v, view.up), math::dot(v, view.forward)];
    let lamp = |name: &String| {
        let light = lights.lights.iter().find(|light| light.name == *name)?;
        let playing = scene.light_moves.get(name).and_then(|(motion, since, repeat)| {
            let motion = lights.moves.iter().find(|known| known.name == *motion)?;
            Some((motion, play::frame_in(motion.frames, *since, *repeat, now)))
        });
        Some(lights.lamp(light, playing, &seen))
    };
    Some(sets.iter().map(|set| set.iter().filter_map(lamp).collect()).collect())
}

/// The place of a Pokémon that fills a frame of the screen, and the middle of the frame in pixels from the middle of the screen (up is
/// positive). The file of the Pokémon gives its box, and how its picture is taken: the zoom, the height in the frame, and the turns.
fn in_frame(asset: &crate::assets::Pokemon, frame: play::Frame) -> (Affine, [f32; 2]) {
    let known = asset.numbers.filter(|numbers| (0..3).all(|k| numbers.box_max[k] > numbers.box_min[k]));
    let (low, high) = known.map_or_else(
        || {
            let waiting = asset.motions.as_ref().and_then(|pack| pack.motion(0).ok().map(|motion| posed(&asset.model, pack, &motion.pose(pack.joints.len(), 0.0))));
            bounds(waiting.as_ref().unwrap_or(&asset.model))
        },
        |numbers| (numbers.box_min, numbers.box_max),
    );
    let [zoom, up, turn, _, tilt] = known.map_or([1.0, 0.0, FRAME_TURN, 0.0, 0.0], |numbers| numbers.camera);
    let (sin, cos) = turn.to_radians().sin_cos();
    // The game turns the middle of the sides of the box, not its corners: a Pokémon can go a little out of its frame.
    let sides = [[low[0] * cos, -low[0] * sin], [high[0] * cos, -high[0] * sin], [low[2] * sin, low[2] * cos], [high[2] * sin, high[2] * cos]];
    let wide = sides.iter().map(|side| side[0].abs()).fold(1e-3, f32::max);
    let front = sides.iter().map(|side| side[1]).fold(f32::MIN, f32::max);
    let tall = ((high[1] - low[1]) / 2.0).max(1e-3);
    // The half of the frame at the distance of the Pokémon.
    let unit = FRAME_CAMERA.0[2] * (FRAME_CAMERA.3 / 2.0).to_radians().tan() / TOP.1 as f32;
    let room = frame.size.map(|side| unit * side * zoom);
    let (by_width, by_height) = (room[0] / wide, room[1] / tall);
    let size = by_width.min(by_height);
    // A Pokémon that is too wide to be as high as the frame stands on the bottom of the frame.
    let lower = if by_width < by_height { room[1] - tall * size } else { 0.0 };
    let place = [0.0, -(high[1] + low[1]) / 2.0 * size - lower, -front * size];
    let model = math::matrix(place, [0.0, -turn.abs().to_radians(), 0.0], [size; 3]);
    // The camera goes around the Pokémon: here the Pokémon turns, and the camera stays.
    let pivot = [0.0, 0.0, place[2]];
    let around = math::matrix(pivot, [tilt.to_radians(), 0.0, 0.0], [1.0; 3]).then(&math::matrix([0.0; 3], [0.0, frame.turn, 0.0], [1.0; 3])).then(&math::matrix([0.0, 0.0, -pivot[2]], [0.0; 3], [1.0; 3]));
    let bottom = frame.centre[1] + frame.size[1] / 2.0 - frame.size[1] * up;
    let middle = bottom - frame.size[1] * zoom / 2.0;
    (around.then(&model), [frame.centre[0] - TOP.0 as f32 / 2.0, TOP.1 as f32 / 2.0 - middle])
}

fn dress(thing: &Thing, now: f32, sources: &mut Sources) -> Option<Dressed> {
    let plain = |owner, model, matrix| Dressed { owner, model, matrix, tint: thing.tint, light: thing.light, pokemon: false, frame: None };
    match thing.source {
        _ if thing.family == Family::Model => {
            let file = sources.files.model_of(sources.library, sources.session, thing.source)?;
            let mut model = match play::bone_values(thing, &file.model, now, sources) {
                Some(values) => posed_by_values(&file.model, &values),
                None => file.model.clone(),
            };
            let mut playing: Vec<play::Playing> = thing.animations.iter().flatten().copied().collect();
            playing.sort_by_key(|playing| playing.since);
            for one in playing {
                if let Some(moving) = sources.files.animation(sources.library, sources.session, one.file) {
                    moving.look.apply(&mut model, play::frame_in(moving.look.length, one.since, one.repeat, now));
                }
            }
            Some(plain(Owner::File(file), model, thing.matrix()))
        }
        Source::Pokemon(choice) => {
            let asset = sources.library.pokemon(sources.session, choice).ok()?;
            let motion = thing.motion?;
            let own_file = motion.file.and_then(|file| sources.files.pack(sources.library, sources.session, file));
            let pack = own_file.as_deref().or(asset.motions.as_ref());
            let playing = pack.and_then(|pack| pack.motion(motion.number).ok().map(|playing| (pack, playing)));
            let at = playing.as_ref().map_or(0.0, |(_, playing)| play::frame_in(f32::from(playing.frames), motion.since, motion.repeat, now));
            let mut model = playing.map_or_else(|| asset.model.clone(), |(pack, playing)| posed(&asset.model, pack, &playing.pose(pack.joints.len(), at)));
            if let Some(look) = asset.looks.get(motion.number).filter(|_| own_file.is_none()) {
                look.apply(&mut model, at);
            }
            if asset.endless.length > 0.0 {
                asset.endless.apply(&mut model, now % asset.endless.length);
            }
            let (matrix, frame) = match thing.frame {
                Some(frame) => {
                    let (matrix, centre) = in_frame(&asset, frame);
                    (matrix, Some(centre))
                }
                None => (thing.matrix(), None),
            };
            Some(Dressed { pokemon: true, frame, ..plain(Owner::Pokemon(asset), model, matrix) })
        }
        Source::Trainer(_) | Source::Player { .. } | Source::Person(_) => {
            let body = play::body(sources, thing, now)?;
            let mut model = match play::body_pose(sources, thing, &body, now) {
                Some((pack, pose)) => posed(&body.model, &pack, &pose),
                None => body.model.clone(),
            };
            // The eyes of a Trainer: the first animation has the states, 10 frames for each one, and the second one is a blink.
            match (thing.face[1], body.eyes.as_slice()) {
                _ if matches!(thing.source, Source::Person(_)) => {}
                ((state @ 1..=8, _), [states, ..]) => states.apply(&mut model, (state as f32 * 10.0 - 5.0).min(70.0)),
                ((9, since), [states, ..]) => states.apply(&mut model, if play::blinks(now, since) { 25.0 } else { 5.0 }),
                _ => {}
            }
            if let Some(moving) = thing.eyes.and_then(|eyes| sources.files.animation(sources.library, sources.session, eyes.file)) {
                moving.look.apply(&mut model, play::frame_in(moving.look.length, thing.eyes.map_or(0, |eyes| eyes.since), true, now));
            }
            if matches!(thing.source, Source::Person(_)) && !gen6_core::game::Game::current().is_x_y() {
                crate::files::show_parts(&mut model, thing.parts);
            }
            Some(plain(Owner::Body(body), model, thing.matrix()))
        }
        Source::Model(_) | Source::Ball(_) | Source::Particles { .. } => None,
    }
}

/// Draws the models of a group: the ones with the materials of the chip together, layer after layer, and the other ones before them.
pub fn draw_models(canvas: &mut Canvas, view: &View, models: &[&Dressed], lamps: Option<&[Vec<Lamp>]>) {
    let (chip, simple): (Vec<&Dressed>, Vec<&Dressed>) = models.iter().partition(|one| one.model.materials.iter().all(|material| material.gpu.is_some()));
    if !simple.is_empty() {
        let items: Vec<Item> = simple.iter().map(|one| Item { model: &one.model, textures: one.owner.textures(), matrix: one.matrix, shade: if one.pokemon { Shade::Pokemon { tint: one.tint.0, strength: one.tint.1 } } else { Shade::Place } }).collect();
        draw(canvas, view, &items);
    }
    if chip.is_empty() {
        return;
    }
    let focal = view.focal * canvas.height as f32;
    let seen_of = |p: V3| [math::dot(p, view.right), math::dot(p, view.up), math::dot(p, view.forward)];
    type Map<'a> = Box<dyn Fn(V3) -> V3 + Sync + 'a>;
    let maps: Vec<(Map, Map)> = chip
        .iter()
        .map(|one| {
            // A frame moves the picture on the screen: the points go to the side with their distance.
            let shift = one.frame.unwrap_or([0.0; 2]).map(|pixels| pixels / focal);
            let matrix = one.matrix;
            let point = move |p: V3| {
                let seen = seen_of(math::sub(matrix.point(p), view.eye));
                [seen[0] + shift[0] * seen[2], seen[1] + shift[1] * seen[2], seen[2]]
            };
            let direction = move |n: V3| seen_of(math::normalized(matrix.direction(n)));
            (Box::new(point) as Map, Box::new(direction) as Map)
        })
        .collect();
    let own: Vec<Option<Vec<Vec<Lamp>>>> = chip
        .iter()
        .map(|one| one.light.map(|color| vec![vec![Lamp { ambient: math::mul(OWN_LAMP.ambient, color), diffuse: math::mul(OWN_LAMP.diffuse, color), ..OWN_LAMP }]]))
        .collect();
    let seen: Vec<Seen> = chip
        .iter()
        .zip(&maps)
        .zip(&own)
        .map(|((one, (point, direction)), own)| Seen {
            point,
            direction,
            focal,
            near: view.near,
            mirrored: determinant(&one.matrix) < 0.0,
            tint: one.tint,
            lamps: if one.pokemon { None } else { own.as_deref().or(lamps) },
        })
        .collect();
    let list: Vec<(&Model, &HashMap<String, Texture>, &Seen)> = chip.iter().zip(&seen).map(|(one, seen)| (&one.model, one.owner.textures(), seen)).collect();
    draw_scene_in_picture(&list, Picture { width: canvas.width, height: canvas.height, color: &mut canvas.color, depth: &mut canvas.depth });
}

/// The characters of a text with the names in place of its tags. The game puts the names of the trade or of the evolution.
fn filled(text: &[u16], given: &Given) -> Vec<u16> {
    const NEW_PAGE: u16 = 0xBE01;
    let mut out = Vec::new();
    let mut at = 0;
    while at < text.len() && text[at] != 0 {
        if text[at] != gen6_core::text_tags::TAG {
            out.push(text[at]);
            at += 1;
            continue;
        }
        // A tag has its length, its code and its values.
        let length = text.get(at + 1).map_or(0, |&n| usize::from(n));
        let (code, first) = (text.get(at + 2).copied().unwrap_or(0), text.get(at + 3).copied().unwrap_or(0));
        let pokemon = |place: u16| gen6_species_base::species_name(given.pokemon[usize::from(place).min(1)].species);
        match code {
            NEW_PAGE => break,
            0x0100 => out.extend("Trainer".encode_utf16()),
            0x0101 | 0x0102 | 0x010C => out.extend(pokemon(first).encode_utf16()),
            _ => {}
        }
        at += 2 + length;
    }
    out.push(0);
    out
}

/// The number of a language of the texts from the condition of the steps: Japanese, English, French, Italian, German, Spanish and Korean.
fn language_of(given: &Given) -> usize {
    match given.language {
        4 => 0,
        condition => (usize::from(condition) - 3).min(7),
    }
}

fn draw_layouts(canvas: &mut Canvas, layouts: &[&Shown], stage: &Stage, given: &Given, now: f32, sources: &mut Sources) {
    for shown in layouts {
        let layout = match (shown.file, stage.window) {
            (play::OWN_WINDOW, Some((archive, name))) => sources.files.window(sources.library, sources.session, archive, name),
            (play::OWN_WINDOW, None) => None,
            (file, _) => sources.files.layout(sources.library, sources.session, file),
        };
        let Some(layout) = layout else { continue };
        let playing: Vec<(usize, f32)> = shown.animations.iter().map(|&(number, since)| (number, now - since as f32)).collect();
        let mut changes: BTreeMap<usize, PaneChange> = shown.changes.clone();
        if shown.file == play::OWN_WINDOW {
            // The screen of the game hides its background, and it writes only the texts of the cutscene.
            for pane in layout.pictures_of_the_back() {
                changes.entry(pane).or_default().visible = Some(false);
            }
            for pane in layout.text_panes() {
                changes.entry(pane).or_default().text = Some(Vec::new());
            }
        }
        for (&pane, words) in &shown.texts {
            let line = match (words, stage.texts) {
                (Words::Line(line), Texts::Story(file)) => Some((true, file, *line)),
                (Words::Given(number), Texts::Given(story, file, lines)) => lines.get(*number).map(|&line| (story, file, line)),
                _ => None,
            };
            let text = line.and_then(|(story, file, line)| sources.files.line(sources.session, story, language_of(given), file, line));
            changes.entry(pane).or_default().text = Some(text.map_or_else(Vec::new, |text| filled(&text, given)));
        }
        let font = sources.files.font(sources.session);
        layout.draw(canvas, &playing, &changes, font.as_deref());
    }
}

fn draw_window(canvas: &mut Canvas, window: i32, file: usize, line: usize, given: &Given, sources: &mut Sources) {
    let Some(layout) = sources.files.layout(sources.library, sources.session, window_file(window)) else { return };
    let text = sources.files.line(sources.session, true, language_of(given), file, line).map_or_else(Vec::new, |text| filled(&text, given));
    let changes: BTreeMap<usize, PaneChange> = layout.first_text().map(|pane| (pane, PaneChange { text: Some(text), ..PaneChange::default() })).into_iter().collect();
    let font = sources.files.font(sources.session);
    layout.draw(canvas, &[], &changes, font.as_deref());
}

/// A picture that is mixed with its neighbors, on both sides.
fn soft(color: &[V3], width: usize, height: usize, radius: usize) -> Vec<V3> {
    let mut out = color.to_vec();
    for along_x in [true, false] {
        let from = out.clone();
        let (count, length) = if along_x { (height, width) } else { (width, height) };
        let at = |line: usize, k: usize| if along_x { line * width + k } else { k * width + line };
        for line in 0..count {
            let mut sum = [0.0f32; 3];
            let clamped = |k: isize| from[at(line, k.clamp(0, length as isize - 1) as usize)];
            for k in -(radius as isize)..=radius as isize {
                sum = math::add(sum, clamped(k));
            }
            let part = 1.0 / (2 * radius + 1) as f32;
            for k in 0..length {
                out[at(line, k)] = math::scaled(sum, part);
                sum = math::add(math::sub(sum, clamped(k as isize - radius as isize)), clamped((k + radius + 1) as isize));
            }
        }
    }
    out
}

/// The glow: the bright parts of the picture, larger and soft, are added to it.
fn shine(canvas: &mut Canvas, [red, green, blue, limit, spread, strength]: Glow) {
    let bright: Vec<V3> = canvas.color.iter().map(|&color| if math::dot(color, [red, green, blue]) / 255.0 >= limit { color } else { [0.0; 3] }).collect();
    let radius = (spread.abs() * 2.0).clamp(1.0, 12.0) as usize;
    for (color, light) in canvas.color.iter_mut().zip(soft(&bright, canvas.width, canvas.height, radius)) {
        *color = math::add(*color, math::scaled(light, strength)).map(|v| v.clamp(0.0, 255.0));
    }
}

/// The blur of what is nearer or farther than the distance of the look. The length that stays sharp comes from the f-number and the angle, as
/// for a lens; past it, the blur comes in two parts.
fn blur_by_distance(canvas: &mut Canvas, [number, angle, distance]: play::Blur) {
    const DIAGONAL: f32 = 43.2666;
    const UNIT: f32 = 5.0;
    const SMALLEST: f32 = 6.0;
    let focal = DIAGONAL / (2.0 * (angle.clamp(1.0, 170.0) / 2.0).to_radians().tan());
    let (circle, far) = (DIAGONAL / 1300.0, distance * UNIT);
    let sharp = (circle * number * far * far / (focal * focal + circle * number * far) * UNIT).max(SMALLEST);
    let blurred = soft(&canvas.color, canvas.width, canvas.height, 2);
    for ((color, soft), &depth) in canvas.color.iter_mut().zip(blurred).zip(&canvas.depth) {
        let past = (depth - distance).abs() - sharp;
        let part = if past <= 0.0 {
            0.0
        } else if past < sharp / 8.0 {
            0.2
        } else {
            1.0
        };
        *color = math::add(math::scaled(*color, 1.0 - part), math::scaled(soft, part));
    }
}

/// Why the preview does not show a type of step, or `None` when it shows it.
pub fn missing(kind: u16) -> Option<&'static str> {
    Some(match kind {
        5 => "the change of the parts of a model is not drawn",
        12 | 26 | 53 | 65 | 74 => "the map gives the place while the game runs",
        35 => "the game does not use it",
        44 => "the attack comes from the battle",
        46 | 87 | 140 => "the preview keeps the usual light and outline",
        96 => "a pane of a layout does not follow the objects",
        99 => "the game gives the picture while it runs",
        121 => "the speed of a sound does not change while it plays",
        124 | 127..=131 => "the 3D sounds play without their place",
        135 | 136 => "the depth of the 3D is only on the console",
        141..=144 => "this blur of the whole picture is not drawn",
        149 => "the window of the exhibits is not drawn",
        105 => "the preview does not stop where the game takes the hand",
        106 => "the preview starts without the fade of the map",
        150 => "the preview never skips a frame",
        152 => "it does nothing in the game either",
        kind if gen6_core::sequence_commands::command(kind).is_none() => "the use of this step is not known",
        _ => return None,
    })
}

/// The steps of a file that the preview does not show: the type, how many there are and why.
pub fn missing_steps(steps: &[Step], stage: &Stage) -> Vec<(u16, usize, &'static str)> {
    let mut counts: BTreeMap<u16, (usize, &'static str)> = BTreeMap::new();
    for step in steps {
        let reason = match step.kind {
            kinds::SAY | kinds::PANE_TEXT | kinds::PANE_GIVEN_TEXT if !stage.has_texts() => Some("the place of the text is not known"),
            kind => missing(kind),
        };
        if let Some(reason) = reason {
            counts.entry(step.kind).or_insert((0, reason)).0 += 1;
        }
    }
    counts.into_iter().map(|(kind, (count, reason))| (kind, count, reason)).collect()
}

#[cfg(test)]
mod test {
    use super::*;
    use gen6_core::{Dump, Garc};

    fn open() -> Option<(Session, Garc, Library)> {
        let dump = Dump::open(&std::env::var("GEN6_DUMP").ok()?).unwrap();
        let session = Session { dump: Some(dump.clone()), ..Session::default() };
        let garc = Garc::open(&dump.archive(162)).unwrap();
        let mut library = Library::default();
        library.use_session(&session);
        Some((session, garc, library))
    }

    fn load(garc: &Garc, file: usize) -> Cutscene {
        let sequence = gen6_choreography::parse_cutscene(&garc.first_file_decompressed(file).unwrap()).unwrap();
        let mut cutscene = Cutscene { stage: Stage::of(file), ..Cutscene::default() };
        cutscene.read(&sequence);
        cutscene
    }

    /// With the dump: a sheet of frames of the cutscenes. `CUTSCENE_OUT` says where the pictures go, `CUTSCENE_FILES` which files are drawn
    /// (their numbers), `CUTSCENE_FRAMES` which frames, else some along each file.
    #[test]
    fn the_cutscenes_are_drawn() {
        let Some((session, garc, mut library)) = open() else { return };
        let numbers = |name: &str| std::env::var(name).ok().map(|text| text.split(',').filter_map(|n| n.trim().parse::<usize>().ok()).collect::<Vec<_>>());
        let files = numbers("CUTSCENE_FILES").unwrap_or_else(|| vec![4]);
        const ACROSS: usize = 4;
        for file in files {
            let mut cutscene = load(&garc, file);
            let screen = if cutscene.stage.bottom { 2 } else { 1 };
            let length = cutscene.length().min(6000);
            let frames = numbers("CUTSCENE_FRAMES").unwrap_or_else(|| (0..12).map(|k| (length as usize * k) / 12 + 5).collect());
            let started = std::time::Instant::now();
            let (width, height) = if screen == 2 { BOTTOM } else { TOP };
            let mut sheet = image::RgbaImage::new((width * ACROSS) as u32, (height * frames.len().div_ceil(ACROSS)) as u32);
            let mut lit = Vec::new();
            for (k, &frame) in frames.iter().enumerate() {
                let canvas = cutscene.picture(&mut library, &session, frame as i32, screen);
                lit.push(canvas.color.iter().filter(|c| c.iter().any(|v| *v > 8.0)).count() * 100 / (width * height));
                let one = image::RgbaImage::from_raw(width as u32, height as u32, canvas.rgba()).unwrap();
                image::imageops::replace(&mut sheet, &one, (k % ACROSS * width) as i64, (k / ACROSS * height) as i64);
            }
            eprintln!("CUTSCENE {file}: {length} frames, drawn {frames:?}, lit % {lit:?}, {:.1} s", started.elapsed().as_secs_f32());
            if let Ok(folder) = std::env::var("CUTSCENE_OUT") {
                sheet.save(format!("{folder}/cutscene_{file}.png")).unwrap();
            }
        }
    }

    /// With the dump: each step of each cutscene does something in the preview or is in the list of the steps that it does not show, and each
    /// file that a step names is there and is read.
    #[test]
    fn every_step_is_shown_or_told() {
        let Some((session, garc, mut library)) = open() else { return };
        let (mut silent, mut lost, mut told) = (BTreeSet::new(), BTreeSet::new(), BTreeMap::new());
        for file in 0..garc.file_count() {
            let mut cutscene = load(&garc, file);
            for (kind, count, reason) in missing_steps(cutscene.steps(), &cutscene.stage) {
                let entry = told.entry(kind).or_insert((0, reason));
                entry.0 += count;
            }
            for step in cutscene.steps() {
                if missing(step.kind).is_none() && !play::shows(step.kind) && !crate::sound::plays(step.kind) {
                    silent.insert((file, step.kind));
                }
            }
            let mut sources = Sources { files: &mut cutscene.files, library: &mut library, session: &session };
            for step in cutscene.steps.iter() {
                let number = step.int(0).max(0) as usize;
                let Sources { files, library, session } = &mut sources;
                let found = match step.kind {
                    kinds::MODEL => files.model(library, session, number).is_some(),
                    kinds::MODEL_MATERIALS => files.model_of(library, session, Source::Person(number)).is_some(),
                    kinds::BALL => files.ball(library, number).is_some(),
                    kinds::MODEL_COLORS..=kinds::MODEL_SHADER => files.animation(library, session, number).is_some(),
                    kinds::PARTICLES => files.effect(library, session, number).is_some(),
                    kinds::CAMERA => files.camera(library, session, number).is_some(),
                    kinds::LAYOUT => files.layout(library, session, number).is_some(),
                    kinds::LIGHTS => files.lights(library, session, number).is_some() && files.light_sets(library, session, step.int(1).max(0) as usize).is_some(),
                    kinds::TRAINER => files.trainer(library, session, number).is_some(),
                    _ => true,
                };
                if !found {
                    lost.insert((file, step.kind, number));
                }
            }
            // The memory stays small.
            library = Library::default();
            library.use_session(&session);
        }
        for (kind, (count, reason)) in &told {
            eprintln!("NOT SHOWN {kind} {}: {count} steps, {reason}", gen6_core::sequence_commands::command(*kind).map_or("", |c| c.name));
        }
        eprintln!("SILENT {silent:?}\nLOST {lost:?}");
        assert!(silent.is_empty() && lost.is_empty());
    }
}
