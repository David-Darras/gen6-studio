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

use crate::actors::{Order, Pose, Track, Tracks, PLAYER};
use crate::shared::Shared;
use gen6_overworld::Shot;
use gen6_script::vm::{Origin, Stop, Vm};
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
    /// Another function of the game, with its values.
    Action { name: String, values: Vec<i32> },
}

/// A step, with the camera of the scene when it ends (`None`: the camera of the game).
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub kind: Kind,
    pub shot: Option<Shot>,
    /// The time of the characters when the step starts.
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
    /// The time of the characters at the end of the scene.
    pub end: u32,
}

/// The functions that only prepare or ask: they make no step of their own.
fn is_quiet(name: &str) -> bool {
    ["is_", "get_", "set_word_", "close_message", "load_message", "command_nop", "initialize_model_action", "set_model_action_command", "update_model_action", "set_key_wait", "vanish_key_wait", "set_variable", "set_flag", "reset_flag", "start_talk_model", "end_talk_model", "set_talk_model", "clear_talk_model", "message_release", "set_event_camera", "float", "calc_", "check_", "assert"].iter().any(|start| name.starts_with(start))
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

fn shot_of(values: &[i32]) -> Option<Shot> {
    let at = |k: usize| values.get(k).map(|&v| f32::from_bits(v as u32));
    Some(Shot { eye: [at(1)?, at(2)?, at(3)?], target: [at(4)?, at(5)?, at(6)?], field: at(7)? })
}

/// The place of the value of a parameter of a function, by the name of the parameter.
fn parameter(name: &str, parameter: &str) -> Option<usize> {
    gen6_script::find_native(name)?.params.iter().position(|p| p.name == parameter)
}

/// Runs the code of a script that starts at `start`.
pub fn play(amx: &Amx, start: usize, names: &HashMap<u32, String>, inputs: &Inputs, shared: &mut dyn FnMut(i32) -> Option<Shared>) -> Scene {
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
    let (mut shot, mut next): (Option<Shot>, Option<(Shot, u32)>) = (None, None);
    let mut waited = 0u32;
    let mut playing = false;
    // The last call that was not a wait, and the times that it came back.
    let (mut last, mut repeats): ((String, Vec<i32>), u32) = Default::default();
    let mut questions = 0;
    let mut listed: Vec<Choice> = Vec::new();
    // The questions already asked, to see the ones that come back.
    let mut asked: Vec<(Option<usize>, Vec<Choice>)> = Vec::new();
    let mut clock = 0u32;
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
            scene.steps.push(Step { kind: Kind::Wait { frames: waited }, shot, frame: clock.saturating_sub(waited), from: Vec::new() });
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
                    questions += 1;
                }
                1
            }
            "call_global" => {
                let found = (calls.len() < MOST_CALLS).then(|| shared(value(0))).flatten().and_then(|s| Some((Vm::new(&s.amx, s.start, names).ok()?, Some(s.texts))));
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
                orders.push(Order::Command { code: value(0), facing: value(1), count: value(2) });
                0
            }
            "make_model_action_command_move_extra" | "make_model_action_command_move_core" => {
                orders.push(Order::WalkTo { code: value(0), x: value(1), z: value(3) });
                0
            }
            "set_model_action_command_end" | "set_model_action_command_to_other_model" => {
                if base != "set_model_action_command_end" {
                    ordered = value(0);
                }
                if let Some(track) = scene.actors.get_mut(&ordered) {
                    if !orders.is_empty() {
                        track.follow(clock, &orders);
                        touched.insert(ordered);
                        kind = Some(Kind::Moves { character: ordered });
                    }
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
                if matches!(base, "set_model_g_position" | "set_model_position") && !scene.actors.contains_key(&number) {
                    scene.actors.insert(number, Track::new(Pose { x: 0.0, z: 0.0, facing: 1, visible: false }));
                    brought.insert(number);
                }
                if base == "add_model" && !touched.contains(&number) {
                    brought.insert(number);
                }
                if let Some(track) = scene.actors.get_mut(&number) {
                    touched.insert(number);
                    track.set(clock, |pose| match base {
                        "set_model_g_position" => *pose = Pose { x: value(0) as f32 + 0.5, z: value(2) as f32 + 0.5, visible: true, ..*pose },
                        "set_model_position" => *pose = Pose { x: float(0) / 18.0, z: float(2) / 18.0, visible: true, ..*pose },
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
                i32::from(playing)
            }
            // Nothing is drawn: everything that the script waits for is already done.
            "load_special_motion_is_end" | "wait_initialize_motion_blur" | "is_wide_aura_effect_finished" | "update_model_special_motion" | "wait_report" => 1,
            "is_fade_end" | "is_layout_fade_end" | "is_jingle_finished" | "is_voice_end" | "is_message_loaded" | "is_event_camera_end_frame" | "is_build_model_event_animation_end" | "check_win_all_suspend" => 1,
            "set_event_camera_destination_parameter" | "set_event_camera_slide_parameter" => {
                if let Some(to) = shot_of(&values) {
                    next = Some((to, 0));
                }
                0
            }
            "set_event_camera_frame_parameter" => {
                if let Some(next) = &mut next {
                    next.1 = value(1).max(0) as u32;
                }
                0
            }
            "begin_event_camera" => {
                if let Some((to, frames)) = next.take() {
                    shot = Some(to);
                    kind = Some(Kind::Camera { frames });
                }
                0
            }
            "end_event_camera" => {
                shot = None;
                kind = Some(Kind::CameraBack { frames: value(0).max(0) as u32 });
                0
            }
            "talk_model_message_sequence" => {
                let text = parameter(base, "text");
                if let Some(line) = text.map(value).and_then(|line| usize::try_from(line).ok()) {
                    let character = parameter(base, "character").map_or(-1, value);
                    kind = Some(Kind::Say { line, character, texts });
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
            scene.steps.push(Step { kind, shot, frame: clock, from });
            if scene.steps.len() >= MOST_STEPS {
                scene.stopped = Some("The scene has too many steps: the script may wait for something that the preview does not do.".into());
                break;
            }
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
    scene.end = scene.actors.values().map(Track::end).max().unwrap_or(0).max(clock);
    scene
}

#[cfg(test)]
mod test {
    use super::*;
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
                let scene = play(&amx, start, &names, &Inputs { version: 26, ..Inputs::default() }, &mut |script| crate::shared::load(&fields, None, x_y, script));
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
