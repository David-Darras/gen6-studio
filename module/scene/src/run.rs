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

//! A script of a map run from its start to its end, turned into the steps of a scene: what the camera does, what is said, the
//! waits and the other actions. The variables and the flags that the script reads come from the user.

use crate::actors::{self, Act, Lengths, Order, Pose, Track, Tracks, PLAYER};
use crate::objects::{tile, ObjectTrack, Start};
use crate::shared::Shared;
use crate::shots::{Camera, Shake};
use gen6_script::orders;
use gen6_script::vm::{Origin, Stop, Vm};
use gen6_overworld::MapObject;
use gen6_script::Amx;
use std::collections::{BTreeMap, HashMap};

/// The instructions that a run can take.
const MOST_INSTRUCTIONS: usize = 2_000_000;
/// The steps that a scene can have.
const MOST_STEPS: usize = 5000;
/// The shared scripts that can be open one inside the other.
const MOST_CALLS: usize = 6;
/// The times that a script asks the same thing before the preview answers that it is done.
const MOST_ASKS: u32 = 40;

/// The frames that the preview leaves to read a line.
const LINE_FRAMES: u32 = 75;
/// The order of a character that waits sitting.
const SIT_WAIT: i32 = 134;

/// The frames of a fade with a shape: the game does not look at the time that the script gives.
const SHAPE_FRAMES: u32 = 20;
/// How long the preview stays on the map where a script ends.
const LAST_MAP_FRAMES: u32 = 45;

/// The variable that receives the answer to a question.
const ANSWER: i32 = 0x8010;

/// One answer that a question offers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Choice {
    /// What the script receives.
    pub value: i32,
    /// The line of its words (`None`: the "Yes" and "No" of the game).
    pub line: Option<usize>,
}

/// One step of a scene.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// A character says a line (a negative character: a window of the game). `texts` is the file of the line: the one of a
    /// shared script, or `None` for the texts of the map.
    Say { line: usize, character: i32, texts: Option<usize> },
    /// The camera goes to `shot` in `frames` frames (0: at once).
    Camera { frames: u32 },
    /// The camera of the game comes back.
    CameraBack { frames: u32 },
    Wait { frames: u32 },
    /// A character gets orders of movement.
    Moves { character: i32 },
    /// The player answers: `number` counts the questions of the scene from 0.
    Question { number: usize, texts: Option<usize>, choices: Vec<Choice>, chosen: i32 },
    /// A cutscene of the game, by its number.
    Cutscene { number: usize },
    /// Another function of the game, with its values.
    Action { name: String, values: Vec<i32> },
}

/// A step.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub kind: Kind,
    /// The time of the scene when the step starts.
    pub frame: u32,
    /// For an action of the script of the map: where each of its values is written in its code.
    pub from: Vec<Option<Origin>>,
}

/// What the user says the game holds.
#[derive(Clone, Debug, Default)]
pub struct Inputs {
    pub variables: BTreeMap<i32, i32>,
    pub flags: BTreeMap<i32, bool>,
    /// The number of the game, as the scripts know it: X 24, Y 25, Alpha Sapphire 26, Omega Ruby 27.
    pub version: i32,
    /// The answers to the questions, by the number of the question. Without an answer, the first choice is taken.
    pub answers: BTreeMap<usize, i32>,
    /// The characters of the map, at their places before the script.
    pub people: BTreeMap<i32, Pose>,
    /// The map of the script.
    pub map: usize,
}

/// What the game knows and the script waits for: the shared scripts, and how long things last.
pub trait World: Lengths {
    fn shared(&mut self, _script: i32) -> Option<Shared> {
        None
    }
    /// The frames of a sound effect.
    fn sound(&mut self, _id: u32) -> Option<f32> {
        None
    }
    fn jingle(&mut self, _id: u32) -> Option<f32> {
        None
    }
    fn cry(&mut self, _species: i32, _form: i32) -> Option<f32> {
        None
    }
    /// The sounds that go with a motion, by their number: the frame and the sound of each one, then the frames of all.
    fn motion_sounds(&mut self, _number: i32) -> Option<(Vec<(u32, u32)>, u32)> {
        None
    }
    /// The frames of a cutscene.
    fn cutscene(&mut self, _number: usize) -> Option<u32> {
        None
    }
    /// The object of a tile of a map.
    fn object(&mut self, _map: usize, _tile: (u16, u16)) -> Option<MapObject> {
        None
    }
    /// The tile of the object of a map with a number of its own.
    fn object_numbered(&mut self, _map: usize, _number: i32) -> Option<(u16, u16)> {
        None
    }
    /// The scene goes to another map: its characters, at their places.
    fn enter(&mut self, _map: usize, _flags: &BTreeMap<i32, bool>) -> BTreeMap<i32, Pose> {
        BTreeMap::new()
    }
    /// The number of a sound effect from its name in the game.
    fn sound_named(&mut self, _name: &str) -> Option<u32> {
        None
    }
}

/// A world that knows nothing: each wait has a usual length.
#[cfg(test)]
pub struct NoWorld;

#[cfg(test)]
impl Lengths for NoWorld {}
#[cfg(test)]
impl World for NoWorld {}

/// The screen goes to a color, or comes back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fade {
    pub start: u32,
    pub frames: u32,
    pub out: bool,
    /// The kind of the game: 0 and 2 to black, 1 and 3 to white, 4 the picture stops, 5 and 6 a circle, 7 to 10 from a side.
    pub kind: i32,
}

/// A sound of a scene.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sound {
    Effect(u32),
    StopEffect(u32),
    Cry(i32, i32),
    Jingle(u32),
    /// Another music plays: its number, the frames that the old one takes to go, and the ones that it takes to come.
    Music(u32, u32, u32),
    /// The music of the map comes back.
    MapMusic(u32, u32),
    /// The loudness of the music, from 0 to 100, and the frames of the change.
    Loudness(i32, u32),
}

/// A cutscene that plays in the scene.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Film {
    pub start: u32,
    pub end: u32,
    pub number: usize,
    /// The Pokémon that the script gives: its species and its form.
    pub pokemon: Option<(i32, i32)>,
}

/// A line that is on the screen: the step that says it, and its frames.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub step: usize,
    pub start: u32,
    pub end: u32,
}

/// The result of a run.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub steps: Vec<Step>,
    /// The variables and the flags that the script read, with the value that the run gave.
    pub variables: BTreeMap<i32, i32>,
    pub flags: BTreeMap<i32, bool>,
    /// Why the run stopped before the end.
    pub stopped: Option<String>,
    pub actors: Tracks,
    /// The objects that the script moves, by their map and the number that the script gives them.
    pub objects: BTreeMap<(usize, i32), ObjectTrack>,
    /// The maps where the scene goes, each one with its first frame.
    pub maps: Vec<(u32, usize)>,
    pub camera: Camera,
    pub fades: Vec<Fade>,
    pub sounds: Vec<(u32, Sound)>,
    pub films: Vec<Film>,
    pub lines: Vec<Line>,
    /// The orders of movement that the preview does not do.
    pub unknown_orders: std::collections::BTreeSet<i32>,
    /// The time of the end of the scene.
    pub end: u32,
    /// The camera of the game at the frames that were shown.
    pub walked: std::cell::RefCell<crate::zones::Walked>,
}

impl Scene {
    /// The map of a frame.
    pub fn map_at(&self, frame: f32) -> Option<usize> {
        self.maps.iter().rev().find(|map| map.0 as f32 <= frame).or_else(|| self.maps.first()).map(|map| map.1)
    }

    /// The player goes to a tile: its column, its height in units and its row, then the facing.
    fn put_player(&mut self, frame: u32, [x, height, z, facing]: [i32; 4]) {
        let place = Pose { x: x as f32 + 0.5, z: z as f32 + 0.5, height: height as f32, facing: u8::try_from(facing).unwrap_or(actors::DOWN), visible: true };
        self.actors.entry(PLAYER).or_insert_with(|| Track::new(Pose { visible: false, ..place })).set(frame, |pose| *pose = place);
    }

    /// Goes to another map: the characters of the old one leave, and the ones of the new one are there with the player.
    fn enter(&mut self, frame: u32, map: usize, player: [i32; 4], world: &mut dyn World) {
        self.maps.push((frame, map));
        for track in self.actors.values_mut() {
            track.set(frame, |pose| pose.visible = false);
        }
        for (number, place) in world.enter(map, &self.flags) {
            let track = self.actors.entry(number).or_insert_with(|| Track::new(Pose { visible: false, ..place }));
            track.stand(frame);
            track.set(frame, |pose| *pose = place);
        }
        self.put_player(frame, player);
    }

    /// Closes the window of the last line.
    fn close_line(&mut self, clock: u32) {
        if let Some(line) = self.lines.last_mut() {
            line.end = line.end.min(clock);
        }
    }

    /// Adds the sounds of the orders of a character, at the frames of their marks.
    fn add_mark_sounds(&mut self, character: i32, orders: &[Order], world: &mut dyn World) {
        let names: Vec<&str> = orders.iter().filter_map(|order| matches!(order, Order::Command { .. }).then_some(order)).filter_map(|order| if let Order::Command { code, .. } = order { actors::sound_of(*code) } else { None }).collect();
        let marks = self.actors.get(&character).map(|track| track.last_marks(names.len())).unwrap_or_default();
        for (name, frame) in names.into_iter().zip(marks) {
            if let Some(id) = world.sound_named(name) {
                self.sounds.push((frame, Sound::Effect(id)));
            }
        }
    }
}

/// The functions that only prepare or ask: they make no step of their own.
fn is_quiet(name: &str) -> bool {
    ["is_", "get_", "set_word_", "close_message", "load_message", "command_nop", "initialize_model_action", "set_model_action_command", "update_model_action", "set_key_wait", "vanish_key_wait", "set_variable", "set_flag", "reset_flag", "start_talk_model", "end_talk_model", "set_talk_model", "clear_talk_model", "message_release", "set_event_camera", "bind_event_camera", "float", "calc_", "check_", "assert"].iter().any(|start| name.starts_with(start))
}

/// The name of an action for the list of the steps: the words of the function.
pub fn words(name: &str) -> String {
    // The most frequent actions, in clear words.
    let known = match name {
        "se_play" => "Sound",
        "play_voice" => "Voice of a Pokémon",
        "play_jingle" => "Jingle",
        "jingle_return_music" => "Music comes back",
        "start_music_event" => "Music changes",
        "call_global" => "Shared script (not shown)",
        "swap_message" => "Window changes",
        "set_model_g_position" => "A character is placed",
        "set_model_facing_display" => "A character turns",
        "set_model_visible" => "A character appears or hides",
        "add_model" => "A character arrives",
        "delete_model" => "A character leaves",
        "use_model_can_turn_action_command" => "A character turns to the player",
        "make_model_action_command_move_extra" => "A character walks",
        "fade_request_out" => "The screen fades out",
        "fade_request_in" => "The screen fades in",
        "change_map_core" => "The map changes",
        "add_item_check" => "An item is given",
        "call_trainer_battle_core" => "Trainer battle",
        _ => "",
    };
    if !known.is_empty() {
        return known.to_string();
    }
    let text = name.trim_end_matches("_0").replace('_', " ");
    let mut letters = text.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// The place of the value of a parameter of a function, by the name of the parameter.
fn parameter(name: &str, parameter: &str) -> Option<usize> {
    gen6_script::find_native(name)?.params.iter().position(|p| p.name == parameter)
}

/// The lengths that the world knows.
struct Known<'a>(&'a mut dyn World);

impl Lengths for Known<'_> {
    fn motion(&mut self, character: i32, act: &Act) -> Option<f32> {
        self.0.motion(character, act)
    }
    fn mark(&mut self, mark: actors::Mark) -> Option<f32> {
        self.0.mark(mark)
    }
}

/// Runs the code of a script that starts at `start`.
pub fn play(amx: &Amx, start: usize, names: &HashMap<u32, String>, inputs: &Inputs, world: &mut dyn World) -> Scene {
    let mut scene = Scene::default();
    // The script that runs, then the ones that wait for it, each with the file of its texts.
    let mut calls: Vec<(Vm, Option<usize>)> = match Vm::new(amx, start, names) {
        Ok(vm) => vec![(vm, None)],
        Err(message) => {
            scene.stopped = Some(message);
            return scene;
        }
    };
    let mut left = MOST_INSTRUCTIONS;
    let mut waited = 0u32;
    // The ends of what the script can wait for.
    let (mut voice_end, mut jingle_end, mut fade_end) = (0u32, 0u32, 0u32);
    let mut sound_ends: HashMap<u32, u32> = HashMap::new();
    let mut motion_sounds: BTreeMap<i32, u32> = BTreeMap::new();
    // The file of special motions that is open, the characters that play it, and when their motions end.
    let mut special: Option<usize> = None;
    let mut in_special = std::collections::BTreeSet::new();
    let mut special_ends: BTreeMap<i32, u32> = BTreeMap::new();
    let mut playing = false;
    // The last call that was not a wait, and the times that it came back.
    let (mut last, mut repeats): ((String, Vec<i32>), u32) = Default::default();
    let mut questions = 0;
    let mut listed: Vec<Choice> = Vec::new();
    // The questions already asked, to see the ones that come back.
    let mut asked: Vec<(Option<usize>, Vec<Choice>)> = Vec::new();
    let mut clock = 0u32;
    let mut map = inputs.map;
    scene.maps.push((0, map));
    scene.actors = inputs.people.iter().map(|(&number, &pose)| (number, Track::new(pose))).collect();
    // The characters that the script brings in: they are not there before.
    let mut touched = std::collections::BTreeSet::new();
    let mut brought = std::collections::BTreeSet::new();
    // The character that gets orders, and its orders.
    let (mut ordered, mut orders): (i32, Vec<Order>) = (PLAYER, Vec::new());
    loop {
        let depth = calls.len();
        let Some((vm, texts)) = calls.last_mut() else { break };
        let texts = *texts;
        let (name, values) = match vm.run(&mut left) {
            Ok(Stop::Call { name, values }) => (name, values),
            Ok(Stop::End) => {
                calls.pop();
                continue;
            }
            Err(message) => {
                scene.stopped = Some(message);
                break;
            }
        };
        // A shared script is not changed from here.
        let from = if depth == 1 { vm.origins().to_vec() } else { Vec::new() };
        let value = |k: usize| values.get(k).copied().unwrap_or(0);
        let float = |k: usize| f32::from_bits(value(k) as u32);
        let base = name.trim_end_matches("_0");
        // The waits that follow each other are one step.
        if !matches!(base, "suspend") && !is_quiet(base) && waited > 1 {
            scene.steps.push(Step { kind: Kind::Wait { frames: waited }, frame: clock.saturating_sub(waited), from: Vec::new() });
            waited = 0;
        }
        if base != "suspend" {
            if last.0 == name && last.1 == values {
                repeats += 1;
            } else {
                last = (name.clone(), values.clone());
                repeats = 0;
            }
        }
        // It waits for something that the preview does not do: the answer is that it is done, and it makes no step.
        if repeats >= MOST_ASKS {
            vm.answer(1);
            continue;
        }
        let mut kind = None;
        let mut called = None;
        let mut ends = false;
        // The time when the step starts: a step that the script waits for moves the clock.
        let began = clock;
        let frames_of = |k: usize| value(k).clamp(0, 100_000) as u32;
        let answer = match base {
            "suspend" => {
                let frames = value(0).max(1) as u32;
                waited = waited.saturating_add(frames);
                clock = clock.saturating_add(frames);
                0
            }
            "initialize_list_menu_sequence" => {
                listed.clear();
                1
            }
            "add_list_menu" => {
                listed.push(Choice { value: value(1), line: usize::try_from(value(0)).ok() });
                0
            }
            "yes_number_win_sequence" | "start_list_menu_sequence" => {
                let choices = if base == "start_list_menu_sequence" {
                    std::mem::take(&mut listed)
                } else {
                    // The script can give its own words to the two answers.
                    let words = |k: usize| (value(0) != 0).then(|| usize::try_from(value(k)).ok()).flatten();
                    vec![Choice { value: 1, line: words(1) }, Choice { value: 0, line: words(2) }]
                };
                if !choices.is_empty() {
                    // A question that comes back gets the other answers, from the last one (the one that leaves), else the script
                    // asks for ever.
                    let question = (texts, choices.clone());
                    let again = asked.iter().filter(|a| **a == question).count();
                    asked.push(question);
                    // After two times with the last answer, the other ones are tried in turn.
                    let turn = if again < 3 { usize::from(again > 0) } else { again - 1 };
                    let usual = if again == 0 { choices[0].value } else { choices[(2 * choices.len() - 1 - (turn - 1) % choices.len() - 1) % choices.len()].value };
                    let chosen = inputs.answers.get(&questions).copied().filter(|v| choices.iter().any(|c| c.value == *v)).unwrap_or(usual);
                    scene.variables.insert(ANSWER, chosen);
                    kind = Some(Kind::Question { number: questions, texts, choices, chosen });
                    clock += LINE_FRAMES;
                    questions += 1;
                }
                1
            }
            "call_global" => {
                let found = (calls.len() < MOST_CALLS).then(|| world.shared(value(0))).flatten().and_then(|s| Some((Vm::new(&s.amx, s.start, names).ok()?, Some(s.texts))));
                if found.is_none() {
                    kind = Some(Kind::Action { name: base.to_string(), values: values.clone() });
                }
                called = found;
                // The script asks until the shared script is over.
                1
            }
            "get_variable" => {
                let found = inputs.variables.get(&value(0)).copied().unwrap_or(0);
                *scene.variables.entry(value(0)).or_insert(found)
            }
            "set_variable" => {
                scene.variables.insert(value(0), value(1));
                0
            }
            "get_flag" => {
                let found = inputs.flags.get(&value(0)).copied().unwrap_or(false);
                i32::from(*scene.flags.entry(value(0)).or_insert(found))
            }
            "set_flag" | "reset_flag" => {
                scene.flags.insert(value(0), base == "set_flag");
                0
            }
            "get_rom_version" => inputs.version,
            // The player of the preview does what a battle asks.
            "get_mega_evolved_flag" => 1,
            // The preview wins its battles. The result comes by its address.
            "get_battle_result" => {
                let _ = vm.write(value(0), 1);
                1
            }
            "float" => (value(0) as f32).to_bits() as i32,
            "floatadd" => (float(0) + float(1)).to_bits() as i32,
            "floatsub" => (float(0) - float(1)).to_bits() as i32,
            "floatmul" => (float(0) * float(1)).to_bits() as i32,
            "floatdiv" => (float(0) / float(1)).to_bits() as i32,
            "floatround" => float(0).round() as i32,
            "initialize_model_action_command" => {
                ordered = value(0);
                orders.clear();
                0
            }
            "set_model_action_command" => {
                orders.push(Order::Command { code: orders::common(value(0)), facing: value(1), count: value(2) });
                0
            }
            "make_model_action_command_move_extra" | "make_model_action_command_move_core" => {
                orders.push(Order::WalkTo { code: orders::common(value(0)), x: value(1), z: value(3) });
                0
            }
            "set_model_action_command_end" | "set_model_action_command_to_other_model" => {
                if base != "set_model_action_command_end" {
                    ordered = value(0);
                }
                if let Some(track) = scene.actors.get_mut(&ordered) {
                    if !orders.is_empty() {
                        let mut lengths = Known(world);
                        track.follow(clock, ordered, &orders, &mut lengths);
                        touched.insert(ordered);
                        kind = Some(Kind::Moves { character: ordered });
                    }
                    scene.unknown_orders.extend(orders.iter().filter_map(|o| match o {
                        Order::Command { code, .. } if actors::is_unknown(*code) => Some(*code),
                        _ => None,
                    }));
                    scene.add_mark_sounds(ordered, &orders, world);
                }
                orders.clear();
                0
            }
            // The script waits for one character, or for all of them.
            "update_model_action_command" => {
                let one = scene.actors.get(&value(0)).map(Track::end);
                let all = scene.actors.values().map(Track::end).max();
                clock = clock.max(if value(0) < 0 { all } else { one }.unwrap_or(0));
                1
            }
            "get_build_model_handle_by_g_position" => value(0) << 16 | value(1) & 0xFFFF,
            "get_build_model_handle_by_unique_id" => world.object_numbered(map, value(0)).map_or(0, |(column, row)| i32::from(column) << 16 | i32::from(row)),
            "start_build_model_event_animation" | "start_build_model_event_animation_inv" | "restart_build_model_event_animation" | "set_build_model_event_animation_end" | "reset_build_model_event_animation" => {
                let index = value(1).max(0) as usize;
                let object = world.object(map, tile(value(0)));
                if let Some(motion) = object.as_ref().and_then(|object| object.motions.get(index).copied().flatten()) {
                    let track = scene.objects.entry((map, value(0))).or_default();
                    match base {
                        "start_build_model_event_animation" => track.play(clock, index, motion, Start::First, float(2)),
                        "start_build_model_event_animation_inv" => track.play(clock, index, motion, if value(2) != 0 { Start::Last } else { Start::Stopped }, -float(3)),
                        "restart_build_model_event_animation" => track.play(clock, index, motion, Start::Stopped, float(2)),
                        "set_build_model_event_animation_end" => track.play(clock, index, motion, Start::Last, 0.0),
                        _ => track.play(clock, index, motion, Start::First, 0.0),
                    }
                }
                // The start of an animation has the sound of the object: a door that opens, or that closes.
                let sound = object.and_then(|object| object.sounds).and_then(|(opens, closes)| match base {
                    "start_build_model_event_animation" => Some(opens),
                    "start_build_model_event_animation_inv" if value(2) != 0 => Some(closes),
                    _ => None,
                });
                if let Some(id) = sound.and_then(|name| world.sound_named(name)) {
                    scene.sounds.push((clock, Sound::Effect(id)));
                }
                kind = Some(Kind::Action { name: base.to_string(), values: values.clone() });
                0
            }
            "stop_build_model_event_animation" | "build_model_event_animation_pause" => {
                if let Some(track) = scene.objects.get_mut(&(map, value(0))) {
                    track.stop(clock, value(1).max(0) as usize, base == "stop_build_model_event_animation");
                }
                kind = Some(Kind::Action { name: base.to_string(), values: values.clone() });
                0
            }
            "stop_build_model_all_time_animation" | "restart_build_model_all_time_animation" | "set_build_model_visible" => {
                let track = scene.objects.entry((map, value(0))).or_default();
                match base {
                    "set_build_model_visible" => track.set_hidden(clock, value(1) == 0),
                    _ => track.set_still(clock, base == "stop_build_model_all_time_animation"),
                }
                kind = Some(Kind::Action { name: base.to_string(), values: values.clone() });
                0
            }
            "is_build_model_event_animation_end" => {
                clock = clock.max(scene.objects.get(&(map, value(0))).map_or(0, |track| track.end(value(1).max(0) as usize)));
                1
            }
            "get_model_position_x" => scene.actors.get(&value(0)).map_or(0, |t| (t.last().x * 18.0).to_bits() as i32),
            "get_model_position_z" => scene.actors.get(&value(0)).map_or(0, |t| (t.last().z * 18.0).to_bits() as i32),
            "get_model_g_position_x" => scene.actors.get(&value(0)).map_or(0, |t| t.last().x.floor() as i32),
            "get_model_g_position_z" => scene.actors.get(&value(0)).map_or(0, |t| t.last().z.floor() as i32),
            "set_model_g_position" | "set_model_position" | "set_model_facing_display" | "set_model_visible" | "add_model" | "delete_model" => {
                let number = match base {
                    "set_model_g_position" | "set_model_position" => value(3),
                    _ => value(0),
                };
                // A character that the map does not have (the player) comes with its place.
                let new = matches!(base, "set_model_g_position" | "set_model_position") && !scene.actors.contains_key(&number);
                if new {
                    scene.actors.insert(number, Track::new(Pose { x: 0.0, z: 0.0, height: 0.0, facing: 1, visible: false }));
                    brought.insert(number);
                }
                if base == "add_model" && !touched.contains(&number) {
                    brought.insert(number);
                }
                if let Some(track) = scene.actors.get_mut(&number) {
                    touched.insert(number);
                    track.set(clock, |pose| match base {
                        "set_model_g_position" => *pose = Pose { x: value(0) as f32 + 0.5, z: value(2) as f32 + 0.5, height: value(1) as f32, visible: pose.visible || new, ..*pose },
                        "set_model_position" => *pose = Pose { x: float(0) / 18.0, z: float(2) / 18.0, height: float(1), visible: pose.visible || new, ..*pose },
                        "set_model_facing_display" => pose.facing = u8::try_from(value(1)).unwrap_or(pose.facing),
                        "set_model_visible" => pose.visible = value(1) != 0,
                        _ => pose.visible = base == "add_model",
                    });
                }
                kind = Some(Kind::Action { name: base.to_string(), values: values.clone() });
                0
            }
            // A sound: the script can wait for its start, then for its end.
            "is_sound_effect_playing" | "is_music_playing" => {
                playing = !playing;
                if !playing && base == "is_sound_effect_playing" {
                    clock = clock.max(sound_ends.get(&(value(0) as u32)).copied().unwrap_or(0));
                }
                i32::from(playing)
            }
            "se_play" => {
                scene.sounds.push((clock, Sound::Effect(value(0) as u32)));
                sound_ends.insert(value(0) as u32, clock + world.sound(value(0) as u32).unwrap_or(0.0) as u32);
                kind = Some(Kind::Action { name: base.to_string(), values: values.clone() });
                0
            }
            "stop_sound_effect" => {
                scene.sounds.push((clock, Sound::StopEffect(value(0) as u32)));
                kind = Some(Kind::Action { name: base.to_string(), values: values.clone() });
                0
            }
            "play_motion_sound_effect" => {
                let (sounds, frames) = world.motion_sounds(value(0)).unwrap_or_default();
                scene.sounds.extend(sounds.into_iter().map(|(frame, id)| (clock + frame, Sound::Effect(id))));
                motion_sounds.insert(value(0), clock + frames);
                kind = Some(Kind::Action { name: base.to_string(), values: values.clone() });
                0
            }
            "wait_motion_sound_effect" => {
                clock = clock.max(motion_sounds.get(&value(0)).copied().unwrap_or(0));
                1
            }
            "play_voice" => {
                scene.sounds.push((clock, Sound::Cry(value(0), value(1))));
                voice_end = clock + world.cry(value(0), value(1)).unwrap_or(30.0) as u32;
                kind = Some(Kind::Action { name: base.to_string(), values: values.clone() });
                0
            }
            "is_voice_end" => {
                clock = clock.max(voice_end);
                1
            }
            "play_jingle" => {
                scene.sounds.push((clock, Sound::Jingle(value(0) as u32)));
                jingle_end = clock + world.jingle(value(0) as u32).unwrap_or(60.0) as u32;
                kind = Some(Kind::Action { name: base.to_string(), values: values.clone() });
                0
            }
            "is_jingle_finished" => {
                clock = clock.max(jingle_end);
                1
            }
            "start_music_event" | "change_music_event" | "start_music_battle_event" | "end_music_event" | "change_music_now_map" | "change_music_volume" => {
                scene.sounds.push((clock, match base {
                    "start_music_event" | "start_music_battle_event" => Sound::Music(value(0) as u32, frames_of(1), 0),
                    "change_music_event" => Sound::Music(value(0) as u32, frames_of(1), frames_of(2)),
                    "change_music_volume" => Sound::Loudness(value(0), frames_of(1)),
                    // Some scripts give the music that ends in place of the first time.
                    _ if value(0) >= 0x10000 => Sound::MapMusic(frames_of(1), 0),
                    _ => Sound::MapMusic(frames_of(0), frames_of(1)),
                }));
                kind = Some(Kind::Action { name: base.to_string(), values: values.clone() });
                0
            }
            // The fades of the lower screen alone are not on the map.
            "fade_request_out" | "fade_request_in" => {
                let out = base == "fade_request_out";
                let (display, frames) = if out { (value(1), frames_of(2)) } else { (value(0), frames_of(1)) };
                let shape = if out { value(0) } else { scene.fades.last().map_or(0, |fade| fade.kind) };
                let frames = if shape >= 5 { SHAPE_FRAMES } else { frames };
                if display != 1 {
                    scene.fades.push(Fade { start: clock, frames, out, kind: shape });
                }
                fade_end = clock + frames;
                kind = Some(Kind::Action { name: base.to_string(), values: values.clone() });
                0
            }
            "is_fade_end" => {
                clock = clock.max(fade_end);
                1
            }
            "warp_to_tile" => {
                if let Some(track) = scene.actors.get_mut(&PLAYER) {
                    track.set(clock, |pose| *pose = Pose { x: value(0) as f32 + 0.5, z: value(2) as f32 + 0.5, height: value(1) as f32, ..*pose });
                }
                kind = Some(Kind::Action { name: base.to_string(), values: values.clone() });
                0
            }
            // The new map comes without the fade.
            "change_map_core" | "change_map_rail_core" | "change_map_fake" => {
                if scene.fades.last().is_some_and(|fade| fade.out) {
                    scene.fades.push(Fade { start: clock, frames: 0, out: false, kind: 0 });
                }
                match base {
                    "change_map_core" => {
                        map = value(0).max(0) as usize;
                        scene.enter(clock, map, [value(1), value(2), value(3), value(4)], world);
                    }
                    // The place on the path is not known: the scene stays where it is.
                    "change_map_rail_core" => {}
                    _ => scene.put_player(clock, [value(2), value(3), value(4), value(5)]),
                }
                // Most of the scripts end when the map changes.
                if base != "change_map_fake" && value(7) != 0 {
                    clock += if base == "change_map_core" { LAST_MAP_FRAMES } else { 0 };
                    ends = true;
                }
                kind = Some(Kind::Action { name: base.to_string(), values: values.clone() });
                0
            }
            "change_face" | "set_model_shadow" | "model_pause_animation" | "set_model_sit_wait" => {
                if let Some(track) = scene.actors.get_mut(&value(0)) {
                    match base {
                        "change_face" => track.set_face(clock, value(1)),
                        "set_model_shadow" => track.set_shadow(clock, value(1) != 0),
                        "model_pause_animation" => track.pause(clock, value(1) != 0),
                        _ => track.follow(clock, value(0), &[Order::Command { code: SIT_WAIT, facing: -1, count: 1 }], &mut Known(world)),
                    }
                }
                kind = Some(Kind::Action { name: base.to_string(), values: values.clone() });
                0
            }
            "load_special_motion_request" => {
                special = usize::try_from(value(0)).ok();
                0
            }
            "load_special_motion_is_end" => 1,
            "setup_special_motion" => 0,
            // The characters wait again.
            "delete_special_motion" => {
                special = None;
                for number in std::mem::take(&mut in_special) {
                    if let Some(track) = scene.actors.get_mut(&number) {
                        track.stand(clock);
                    }
                }
                0
            }
            "play_special_motion" | "play_special_motion_move" => {
                let moves = base == "play_special_motion_move";
                let act = Act { special, number: value(1).max(0) as usize, speed: 1.0, repeat: !moves && value(2) != 0, from: 0.0 };
                let frames = world.motion(value(0), &act).map_or(0, |frames| (frames - 1.0).max(0.0) as u32);
                if let Some(track) = scene.actors.get_mut(&value(0)) {
                    track.play(clock, act);
                    if moves {
                        let (x, z) = (value(2) as f32 + 0.5, value(4) as f32 + 0.5);
                        track.set(clock + frames, |pose| *pose = Pose { x, z, facing: u8::try_from(value(6)).unwrap_or(pose.facing), ..*pose });
                    }
                }
                in_special.insert(value(0));
                special_ends.insert(value(0), clock + frames);
                kind = Some(Kind::Action { name: base.to_string(), values: values.clone() });
                0
            }
            "update_model_special_motion" | "move_model_special_motion_update" => {
                let end = if value(0) < 0 { special_ends.values().copied().max() } else { special_ends.get(&value(0)).copied() };
                clock = clock.max(end.unwrap_or(0));
                1
            }
            "shake_camera_begin" | "shake_camera_begin_loop" | "shake_camera_begin_end_frame" => {
                let first = usize::from(base == "shake_camera_begin_end_frame");
                let end = (first == 1).then(|| clock + (float(0) as u32).max(frames_of(0).min(10_000)));
                scene.camera.shakes.push(Shake { start: clock, end, kind: value(first).max(0) as usize, scale: float(first + 1), rate: float(first + 2), once: base == "shake_camera_begin" });
                kind = Some(Kind::Action { name: base.to_string(), values: values.clone() });
                0
            }
            "shake_camera_end_all" => {
                scene.camera.stop_shakes(clock);
                kind = Some(Kind::Action { name: base.to_string(), values: values.clone() });
                0
            }
            // A cutscene of the game takes the place of the map while it plays.
            "call_application_demo" | "call_application_demo_not_field_control" | "call_field_capture_demo" | "call_field_capture_demo_simple_pokemon" | "call_field_not_capture_demo" | "change_map_and_demo_call" => {
                let number = if base == "change_map_and_demo_call" { value(5) } else { value(0) }.max(0) as usize;
                let first = match base {
                    "call_application_demo" | "call_application_demo_not_field_control" => Some(2),
                    "call_field_capture_demo_simple_pokemon" => Some(1),
                    _ => None,
                };
                let frames = world.cutscene(number).unwrap_or(0);
                if base == "change_map_and_demo_call" {
                    map = value(0).max(0) as usize;
                    scene.enter(clock, map, [value(1), value(2), value(3), value(4)], world);
                }
                scene.films.push(Film { start: clock, end: clock + frames, number, pokemon: first.map(|k| (value(k), value(k + 1))).filter(|p| p.0 > 0) });
                clock += frames;
                kind = Some(Kind::Cutscene { number });
                0
            }
            // Nothing is drawn: everything that the script waits for is already done.
            "wait_initialize_motion_blur" | "is_wide_aura_effect_finished" | "wait_report" => 1,
            "is_layout_fade_end" | "is_message_loaded" | "check_win_all_suspend" => 1,
            "set_event_camera_initialize_parameter" => {
                scene.camera.reset(clock);
                0
            }
            "set_event_camera_source_parameter" => {
                scene.camera.set_start(clock, &values);
                0
            }
            "set_event_camera_destination_parameter" => {
                scene.camera.set_end(clock, &values);
                0
            }
            "set_event_camera_slide_parameter" => {
                scene.camera.slide(clock, Some(&values));
                0
            }
            "set_event_camera_game_camera_parameter" => {
                scene.camera.slide(clock, None);
                0
            }
            "set_event_camera_special_parameter" => {
                scene.camera.set_shop([float(1), float(2), float(3)], [float(4), float(5), float(6)]);
                0
            }
            "set_event_camera_frame_parameter" => {
                scene.camera.set_frames(frames_of(0), frames_of(1), value(2), float(3));
                0
            }
            "begin_event_camera" => {
                let frames = scene.camera.begin(clock);
                kind = Some(Kind::Camera { frames });
                0
            }
            "bind_event_camera" => {
                scene.camera.follow_player(clock);
                0
            }
            "is_event_camera_end_frame" => {
                clock = clock.max(scene.camera.movement_end());
                1
            }
            "end_event_camera" => {
                scene.camera.back(clock, frames_of(0));
                kind = Some(Kind::CameraBack { frames: frames_of(0) });
                0
            }
            "close_message" => {
                scene.close_line(clock);
                0
            }
            "talk_model_message_sequence" => {
                let text = parameter(base, "text");
                if let Some(line) = text.map(value).and_then(|line| usize::try_from(line).ok()) {
                    let character = parameter(base, "character").map_or(-1, value);
                    kind = Some(Kind::Say { line, character, texts });
                    // The player reads the line, then presses a button.
                    scene.close_line(clock);
                    scene.lines.push(Line { step: scene.steps.len(), start: clock, end: u32::MAX });
                    clock += LINE_FRAMES;
                }
                0
            }
            _ => {
                if !is_quiet(base) && !matches!(base, "wait_ab_key" | "wait_last_key") {
                    kind = Some(Kind::Action { name: base.to_string(), values: values.clone() });
                }
                0
            }
        };
        if let Some((vm, _)) = calls.last_mut() {
            vm.answer(answer);
        }
        calls.extend(called);
        if let Some(kind) = kind {
            scene.steps.push(Step { kind, frame: began, from });
            if scene.steps.len() >= MOST_STEPS {
                scene.stopped = Some("The scene has too many steps: the script may wait for something that the preview does not do.".into());
                break;
            }
        }
        if ends {
            break;
        }
    }
    for number in brought {
        if let Some(track) = scene.actors.get_mut(&number) {
            track.hide_at_start();
        }
    }
    // The answer has its own buttons.
    if questions > 0 {
        scene.variables.remove(&ANSWER);
    }
    scene.close_line(clock);
    scene.end = scene.actors.values().map(Track::end).max().unwrap_or(0).max(clock).max(scene.camera.end());
    scene
}

#[cfg(test)]
mod test {
    use super::*;

    /// Only the shared scripts.
    struct Shares<'a>(&'a gen6_core::Garc, bool);
    impl Lengths for Shares<'_> {}
    impl World for Shares<'_> {
        fn shared(&mut self, script: i32) -> Option<Shared> {
            crate::shared::load(self.0, None, self.1, script)
        }
    }
    use gen6_core::text::{self, TextFile};

    #[test]
    fn a_name_is_written_in_words() {
        assert_eq!(words("open_door_0"), "Open door");
    }

    /// With the dump: every script of every map runs, and most of the lines that they say are in the texts of their map.
    #[test]
    fn the_scripts_of_the_maps_play() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = gen6_core::Dump::open(&root).unwrap();
        let store = gen6_zone::data::Store::open(&dump).unwrap();
        let maps = gen6_core::Garc::open(&dump.archive(gen6_script::MAP_ARCHIVE)).unwrap();
        let texts = gen6_core::Garc::open(&dump.archive(text::story_archive(2))).unwrap();
        let names = gen6_script::display_names();
        let fields = gen6_core::Garc::open(&dump.archive(crate::shared::ARCHIVE)).unwrap();
        let x_y = dump.game().is_x_y();
        let (mut shared_said, mut shared_lost) = (0, 0);
        let (mut runs, mut stopped, mut said, mut lost, mut cameras) = (0, Vec::new(), 0, 0, 0);
        for map in 0..store.zone_count() {
            let Some(amx) = gen6_script::map_script(&maps, None, map, gen6_script::MapPart::Map).and_then(|bytes| Amx::parse(&bytes).ok()) else { continue };
            let file = store.settings(None, map).unwrap().0.get(gen6_zone::data::SCRIPT_TEXT) as usize;
            let lines = texts.first_file(file).and_then(|b| TextFile::from_bytes(b).ok()).map_or(0, |f| f.len());
            for (number, start) in gen6_script::script_numbers(&amx) {
                let scene = play(&amx, start, &names, &Inputs { version: 26, ..Inputs::default() }, &mut Shares(&fields, x_y));
                runs += 1;
                if let Some(why) = scene.stopped {
                    stopped.push((map, number, why));
                }
                for step in &scene.steps {
                    match step.kind {
                        Kind::Say { line, texts: Some(file), .. } => {
                            shared_said += 1;
                            let lines = texts.first_file(file).and_then(|b| TextFile::from_bytes(b).ok()).map_or(0, |f| f.len());
                            shared_lost += usize::from(line >= lines);
                        }
                        Kind::Say { line, .. } => {
                            said += 1;
                            lost += usize::from(line >= lines);
                        }
                        Kind::Camera { .. } => cameras += 1,
                        _ => {}
                    }
                }
            }
        }
        println!("{runs} scripts, {} stopped, {said} lines said ({lost} not in the file), {cameras} camera steps", stopped.len());
        println!("{:?}", &stopped[..stopped.len().min(6)]);
        println!("shared scripts: {shared_said} lines said ({shared_lost} not in the file)");
        assert!(shared_said > 20 && shared_lost * 20 < shared_said);
        assert!(runs > 500 && said > 500 && cameras > 50);
        assert!(stopped.len() * 20 < runs && lost * 20 < said);
    }
}
