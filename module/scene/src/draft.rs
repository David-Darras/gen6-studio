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

//! The scenes that the user makes: cards one after the other. A scene takes the place of one script of a map. Its file is kept on
//! the computer; the game receives the script of the map with the scene, and the lines in the texts of the map.

use gen6_core::text::{self, TextFile, LANGUAGES};
use gen6_core::{Dump, Garc, SdCard};
use gen6_script::build::{add_script, replace_script, Op};
use gen6_script::{Amx, MapPart};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// The units of a tile.
pub const TILE: f32 = 18.0;
/// The frames of a second.
const FPS: f32 = 30.0;
/// The short music that the game plays for an item.
const ITEM_JINGLE: i32 = 41;

/// A camera that turns around a point of the map.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Orbit {
    /// The point that is looked at: the column and the row in tiles, the height in units.
    pub column: f32,
    pub row: f32,
    pub height: f32,
    /// The turn around the point and the tilt, in degrees. 0 looks to the top of the map.
    pub turn: f32,
    pub tilt: f32,
    pub distance: f32,
    /// The angle of view in degrees.
    pub field: f32,
}

impl Orbit {
    pub fn over(column: f32, row: f32, height: f32) -> Orbit {
        Orbit { column, row, height: height + TILE, turn: 0.0, tilt: 40.0, distance: 420.0, field: 30.0 }
    }

    pub fn shot(&self) -> gen6_overworld::Shot {
        let target = [self.column * TILE, self.height, self.row * TILE];
        let (turn, tilt) = (self.turn.to_radians(), self.tilt.to_radians());
        let eye = [target[0] + self.distance * tilt.cos() * turn.sin(), target[1] + self.distance * tilt.sin(), target[2] + self.distance * tilt.cos() * turn.cos()];
        gen6_overworld::Shot { eye, target, field: self.field, up: [0.0, 1.0, 0.0] }
    }
}

/// One card of a scene.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Card {
    /// A character says a text: one for each language, and the line of the texts of the map once it has one.
    Say { character: i32, texts: Vec<String>, line: Option<usize> },
    Camera { orbit: Orbit, seconds: f32 },
    CameraBack,
    /// A character walks to a tile. `level` is the height of the ground, in tiles.
    Walk { character: i32, column: i32, level: i32, row: i32 },
    Turn { character: i32, facing: u8 },
    Show { character: i32, visible: bool },
    Wait { seconds: f32 },
    Fade { out: bool, seconds: f32 },
    Sound { sound: i32 },
    Cry { species: i32, form: i32 },
    Music { music: i32, seconds: f32 },
    MusicBack { seconds: f32 },
    Item { item: i32, count: i32 },
    Battle { trainer: i32 },
    /// The player goes to another map. `level` is the height of the ground, in tiles.
    Travel { map: i32, column: i32, level: i32, row: i32, facing: u8 },
    /// The player answers, and each answer has its own cards. With `yes_no` the answers are the "Yes" and "No" of the game.
    Question { yes_no: bool, answers: Vec<Answer> },
}

/// One answer to a question: its words (not for "Yes" and "No") and what follows it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    pub texts: Vec<String>,
    pub line: Option<usize>,
    pub cards: Vec<Card>,
}

impl Answer {
    pub fn empty() -> Answer {
        Answer { texts: vec![String::new(); LANGUAGES.len()], line: None, cards: Vec::new() }
    }
}

/// The value that a script receives for an answer.
pub fn answer_value(yes_no: bool, place: usize) -> i32 {
    if yes_no {
        i32::from(place == 0)
    } else {
        place as i32
    }
}

impl Card {
    pub fn title(&self) -> &'static str {
        match self {
            Card::Say { .. } => "Dialogue",
            Card::Camera { .. } => "Camera",
            Card::CameraBack => "Camera of the game",
            Card::Walk { .. } => "Walk",
            Card::Turn { .. } => "Turn",
            Card::Show { visible: true, .. } => "Show a character",
            Card::Show { .. } => "Hide a character",
            Card::Wait { .. } => "Wait",
            Card::Fade { out: true, .. } => "Fade out",
            Card::Fade { .. } => "Fade in",
            Card::Sound { .. } => "Sound",
            Card::Cry { .. } => "Cry of a Pokémon",
            Card::Music { .. } => "Music",
            Card::MusicBack { .. } => "Music of the map",
            Card::Item { .. } => "Give an item",
            Card::Battle { .. } => "Trainer battle",
            Card::Travel { .. } => "Go to a map",
            Card::Question { .. } => "Question",
        }
    }
}

/// A scene: the script of a map that it replaces, and its cards.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Draft {
    pub cards: Vec<Card>,
    /// True when the scene made its script number: the map did not have it.
    #[serde(default)]
    pub new_script: bool,
    /// The characters that got the new script, each with the one that it had.
    #[serde(default)]
    pub given: Vec<(u16, u16)>,
}

/// Each line of the cards and of their answers: its words, and its place in the texts.
pub fn lines_of<'a>(cards: &'a mut [Card], out: &mut Vec<(&'a mut Vec<String>, &'a mut Option<usize>)>) {
    for card in cards {
        match card {
            Card::Say { texts, line, .. } => out.push((texts, line)),
            Card::Question { yes_no, answers } => {
                for answer in answers {
                    if !*yes_no {
                        out.push((&mut answer.texts, &mut answer.line));
                    }
                    lines_of(&mut answer.cards, out);
                }
            }
            _ => {}
        }
    }
}

fn uses_camera(cards: &[Card]) -> bool {
    cards.iter().any(|card| match card {
        Card::Camera { .. } => true,
        Card::Question { answers, .. } => answers.iter().any(|a| uses_camera(&a.cards)),
        _ => false,
    })
}

fn frames(seconds: f32) -> i32 {
    (seconds.clamp(0.0, 60.0) * FPS).round() as i32
}

/// The calls of the game that do the cards. Each text must have its line.
pub fn ops(cards: &[Card]) -> Vec<Op> {
    let mut ops = Vec::new();
    let camera = uses_camera(cards);
    if camera {
        ops.push(Op::Call("set_event_camera_initialize_parameter", vec![]));
    }
    add(cards, &mut ops);
    // The camera of the game must come back before the player moves again.
    let back = cards.iter().rev().find(|c| matches!(c, Card::Camera { .. } | Card::CameraBack | Card::Question { .. })) == Some(&Card::CameraBack);
    if camera && !back {
        ops.push(Op::Call("end_event_camera", vec![0]));
    }
    ops
}

fn close(ops: &mut Vec<Op>) {
    ops.push(Op::Call("close_message_window_number", vec![0]));
}

fn add(cards: &[Card], ops: &mut Vec<Op>) {
    let float = |v: f32| v.to_bits() as i32;
    for (place, card) in cards.iter().enumerate() {
        match card {
            Card::Say { character, line, .. } => {
                let line = line.unwrap_or(0) as i32;
                ops.push(Op::Call("talk_model_message_sequence", vec![line, 0, *character, 1, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 1, -1, 0, 0]));
                ops.push(Op::Until("check_win_all_suspend", vec![]));
                // The words of a question stay on the screen while the player answers.
                if !matches!(cards.get(place + 1), Some(Card::Question { .. })) {
                    ops.push(Op::Call("set_key_wait_mark", vec![]));
                    ops.push(Op::Call("wait_ab_key", vec![]));
                    ops.push(Op::Call("vanish_key_wait_mark", vec![]));
                    ops.push(Op::Call("se_play", vec![0x60000]));
                    close(ops);
                }
            }
            Card::Camera { orbit, seconds } => {
                let shot = orbit.shot();
                let mut values = vec![0];
                values.extend(shot.eye.iter().chain(&shot.target).map(|&v| float(v)));
                values.extend([float(shot.field), 0]);
                ops.push(Op::Call("set_event_camera_slide_parameter", values));
                let time = frames(*seconds);
                ops.push(Op::Call("set_event_camera_frame_parameter", vec![0, time, i32::from(time > 0), 0]));
                ops.push(Op::Call("begin_event_camera", vec![]));
                ops.push(Op::Until("is_event_camera_end_frame", vec![]));
            }
            Card::CameraBack => ops.push(Op::Call("end_event_camera", vec![0])),
            Card::Walk { character, column, level, row } => {
                ops.push(Op::Call("initialize_model_action_command", vec![*character]));
                // The movement of 7 frames for each tile is the one that the scenes of the game use.
                ops.push(Op::Call("make_model_action_command_move_extra", vec![gen6_script::orders::own(19).unwrap_or(19), *column, *level, *row, 3, 1, 1]));
                ops.push(Op::Call("set_model_action_command_end", vec![]));
                ops.push(Op::Until("update_model_action_command", vec![*character]));
            }
            Card::Turn { character, facing } => ops.push(Op::Call("set_model_facing_display", vec![*character, i32::from(*facing)])),
            Card::Show { character, visible } => ops.push(Op::Call("set_model_visible", vec![*character, i32::from(*visible)])),
            Card::Wait { seconds } => ops.push(Op::Wait(frames(*seconds).max(1) as u32)),
            Card::Fade { out, seconds } => {
                let time = frames(*seconds);
                ops.push(if *out { Op::Call("fade_request_out", vec![0, 2, time]) } else { Op::Call("fade_request_in", vec![2, time]) });
                ops.push(Op::Until("is_fade_end", vec![]));
            }
            Card::Sound { sound } => ops.push(Op::Call("se_play", vec![*sound])),
            Card::Cry { species, form } => {
                ops.push(Op::Call("play_voice", vec![*species, *form]));
                ops.push(Op::Until("is_voice_end", vec![]));
            }
            Card::Music { music, seconds } => ops.push(Op::Call("start_music_event", vec![*music, frames(*seconds)])),
            Card::MusicBack { seconds } => ops.push(Op::Call("end_music_event", vec![frames(*seconds), frames(*seconds)])),
            Card::Item { item, count } => {
                ops.push(Op::Call("add_item", vec![*item, *count]));
                ops.push(Op::Call("play_jingle", vec![ITEM_JINGLE]));
                ops.push(Op::Until("is_jingle_finished", vec![ITEM_JINGLE]));
                ops.push(Op::Call("jingle_return_music", vec![]));
            }
            Card::Battle { trainer } => {
                ops.push(Op::Call("call_trainer_battle_core", vec![0, *trainer, 0, 0, 0, 0, 0]));
                ops.push(Op::Wait(1));
                ops.push(Op::IfLost);
            }
            Card::Travel { map, column, level, row, facing } => {
                ops.push(Op::Call("fade_request_out", vec![0, 2, 30]));
                ops.push(Op::Until("is_fade_end", vec![]));
                ops.push(Op::Call("change_map_core", vec![*map, *column, *level, *row, i32::from(*facing), 0, 0, 1, 0]));
            }
            Card::Question { yes_no, answers } => {
                if *yes_no {
                    ops.push(Op::Until("yes_number_win_sequence", vec![0, 0, 0, 0]));
                } else {
                    ops.push(Op::Call("initialize_list_menu_sequence", vec![180, 112, 0, 0, 0, 0]));
                    for (k, answer) in answers.iter().enumerate() {
                        ops.push(Op::Call("add_list_menu", vec![answer.line.unwrap_or(0) as i32, k as i32, 0]));
                    }
                    ops.push(Op::Until("start_list_menu_sequence", vec![]));
                }
                close(ops);
                let branches = answers
                    .iter()
                    .enumerate()
                    .map(|(k, answer)| {
                        let mut branch = Vec::new();
                        add(&answer.cards, &mut branch);
                        (answer_value(*yes_no, k), branch)
                    })
                    .collect();
                ops.push(Op::Answers(branches));
            }
        }
    }
}

fn folder(sd: &SdCard) -> PathBuf {
    sd.local().join("scenes")
}

fn path(sd: &SdCard, map: u16, script: u16) -> PathBuf {
    folder(sd).join(format!("{map}_{script}.json"))
}

/// The scene that the user made for a script of a map.
pub fn read(sd: &SdCard, map: u16, script: u16) -> Option<Draft> {
    serde_json::from_slice(&std::fs::read(path(sd, map, script)).ok()?).ok()
}

/// Changes the script of the map under its scenes, and writes the scenes on it again.
pub fn change_base(dump: &Dump, sd: &SdCard, map: u16, change: impl FnOnce(&mut Amx) -> Result<(), String>) -> Result<(), String> {
    let (garc, mut amx) = base_script(dump, sd, map, false)?;
    change(&mut amx)?;
    if !has_scenes(sd, map) {
        return gen6_script::save_map_script(&garc, sd, usize::from(map), MapPart::Map, &amx.to_bytes()).map(|_| ());
    }
    gen6_core::write_whole(&folder(sd).join(format!("{map}.base")), &amx.to_bytes()).map_err(|e| e.to_string())?;
    write_script(dump, sd, map, false)
}

pub fn has_scenes(sd: &SdCard, map: u16) -> bool {
    !of_map(sd, map).is_empty()
}

/// The scenes of a map, with their scripts.
fn of_map(sd: &SdCard, map: u16) -> Vec<(u16, Draft)> {
    let Ok(files) = std::fs::read_dir(folder(sd)) else { return Vec::new() };
    let mut found: Vec<(u16, Draft)> = files
        .flatten()
        .filter_map(|file| {
            let name = file.file_name().to_string_lossy().into_owned();
            let (of, script) = name.strip_suffix(".json")?.split_once('_')?;
            let script = script.parse().ok()?;
            (of.parse() == Ok(map)).then(|| read(sd, map, script).map(|draft| (script, draft)))?
        })
        .collect();
    found.sort_by_key(|f| f.0);
    found
}

/// The script of the map as the game has it, without the scenes.
pub fn game_script(dump: &Dump, map: u16) -> Result<(Garc, Amx), String> {
    let garc = Garc::open(&dump.archive(gen6_script::MAP_ARCHIVE))?;
    let bytes = gen6_script::map_script(&garc, None, usize::from(map), MapPart::Map).ok_or("This map has no script.")?;
    let amx = Amx::parse(&bytes)?;
    Ok((garc, amx))
}

pub(crate) fn text_file(dump: &Dump, sd: &SdCard, language: usize, file: usize) -> Result<TextFile, String> {
    let changed = sd.read(&text::story_sd_path(language, file)).and_then(|bytes| TextFile::from_bytes(&bytes).ok());
    match changed {
        Some(found) => Ok(found),
        None => {
            let garc = Garc::open(&dump.archive(text::story_archive(language)))?;
            TextFile::from_bytes(garc.first_file(file).ok_or("The map has no file of texts.")?)
        }
    }
}

/// What a save says when the Script page changed the map after the scenes.
pub const CHANGED: &str = "The script of this map was changed after its scenes were saved.";

fn kept(sd: &SdCard, map: u16, kind: &str) -> Option<Amx> {
    Amx::parse(&std::fs::read(folder(sd).join(format!("{map}.{kind}"))).ok()?).ok()
}

fn current(garc: &Garc, sd: &SdCard, map: u16) -> Result<Amx, String> {
    Amx::parse(&gen6_script::map_script(garc, Some(sd), usize::from(map), MapPart::Map).ok_or("This map has no script.")?)
}

/// The script of the map without its scenes: the one that the scenes are added to. It keeps what the Script page changed before
/// the first scene. `replace` accepts to lose the changes made after it.
pub fn base_script(dump: &Dump, sd: &SdCard, map: u16, replace: bool) -> Result<(Garc, Amx), String> {
    let (garc, _) = game_script(dump, map)?;
    let now = current(&garc, sd, map)?;
    let amx = match (kept(sd, map, "base"), kept(sd, map, "out")) {
        (Some(base), Some(out)) if now == out || replace => base,
        (Some(_), Some(_)) => return Err(CHANGED.to_string()),
        _ => now,
    };
    Ok((garc, amx))
}

/// Writes the script of the map again, with all its scenes.
fn write_script(dump: &Dump, sd: &SdCard, map: u16, replace: bool) -> Result<(), String> {
    let (garc, base) = base_script(dump, sd, map, replace)?;
    let scenes = of_map(sd, map);
    let (base_file, out_file) = (folder(sd).join(format!("{map}.base")), folder(sd).join(format!("{map}.out")));
    let mut amx = base.clone();
    for (script, draft) in &scenes {
        if draft.new_script {
            add_script(&mut amx, *script)?;
        }
        replace_script(&mut amx, *script, &ops(&draft.cards))?;
    }
    if amx == game_script(dump, map)?.1 {
        gen6_script::reset_map_script(&garc, sd, usize::from(map), MapPart::Map)?;
    } else {
        gen6_script::save_map_script(&garc, sd, usize::from(map), MapPart::Map, &amx.to_bytes())?;
    }
    if scenes.is_empty() {
        let _ = std::fs::remove_file(base_file);
        let _ = std::fs::remove_file(out_file);
        return Ok(());
    }
    gen6_core::write_whole(&base_file, &base.to_bytes()).map_err(|e| e.to_string())?;
    gen6_core::write_whole(&out_file, &current(&garc, sd, map)?.to_bytes()).map_err(|e| e.to_string())
}

/// Saves a scene: its lines in the texts of the map in every language, its file, and the script of the map. `texts` is the file of
/// texts of the map, and `main` the language that fills the empty ones. `replace`: see [`base_script`].
#[allow(clippy::too_many_arguments)]
pub fn save(dump: &Dump, sd: &SdCard, map: u16, script: u16, texts: usize, main: usize, draft: &mut Draft, replace: bool) -> Result<(), String> {
    // Nothing is written when the script cannot be.
    base_script(dump, sd, map, replace)?;
    let mut files = (0..LANGUAGES.len()).map(|language| text_file(dump, sd, language, texts)).collect::<Result<Vec<_>, _>>()?;
    let mut free = files.iter().map(TextFile::len).max().unwrap_or(0);
    let mut lines = Vec::new();
    lines_of(&mut draft.cards, &mut lines);
    let said = !lines.is_empty();
    for (words, line) in lines {
        let line = *line.get_or_insert_with(|| {
            free += 1;
            free - 1
        });
        let other = words.get(main).filter(|w| !w.trim().is_empty()).or_else(|| words.iter().find(|w| !w.trim().is_empty())).cloned().unwrap_or_default();
        for (language, file) in files.iter_mut().enumerate() {
            let own = words.get(language).filter(|w| !w.trim().is_empty());
            file.set_text_growing(line, own.unwrap_or(&other))?;
        }
    }
    if said {
        for (language, file) in files.iter().enumerate() {
            let path = text::story_sd_path(language, texts);
            sd.write(&path, &file.to_bytes())?;
            sd.mark_changed(&path)?;
        }
    }
    std::fs::create_dir_all(folder(sd)).map_err(|e| e.to_string())?;
    let json = serde_json::to_vec_pretty(draft).map_err(|e| e.to_string())?;
    gen6_core::write_whole(&path(sd, map, script), &json).map_err(|e| e.to_string())?;
    write_script(dump, sd, map, replace)
}

/// Takes a scene away: the script that was there comes back.
pub fn remove(dump: &Dump, sd: &SdCard, map: u16, script: u16, replace: bool) -> Result<(), String> {
    let (garc, _) = base_script(dump, sd, map, replace)?;
    // The characters that got the new script have their own one again.
    for (character, before) in read(sd, map, script).map(|d| d.given).unwrap_or_default().into_iter().rev() {
        gen6_script::set_character_script(&garc, sd, usize::from(map), character, before)?;
    }
    let _ = std::fs::remove_file(path(sd, map, script));
    write_script(dump, sd, map, replace)
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::run::{self, Inputs, Kind};

    fn cards() -> Vec<Card> {
        let mut texts = vec![String::new(); LANGUAGES.len()];
        texts[2] = "Hello from a new scene!".to_string();
        vec![
            Card::Camera { orbit: Orbit::over(20.0, 20.0, 0.0), seconds: 1.0 },
            Card::Walk { character: 255, column: 22, level: 0, row: 20 },
            Card::Turn { character: 255, facing: 1 },
            Card::Say { character: 255, texts, line: None },
            Card::Wait { seconds: 1.0 },
            Card::Fade { out: true, seconds: 0.5 },
            Card::Fade { out: false, seconds: 0.5 },
            Card::CameraBack,
        ]
    }

    /// With the dump: a new script with a question and every other card. Each answer plays its own cards.
    #[test]
    fn a_question_leads_to_its_cards() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        let (_, mut amx) = game_script(&dump, 6).unwrap();
        let said = |line: usize| Card::Say { character: 255, texts: Vec::new(), line: Some(line) };
        let answer = |line: usize, cards: Vec<Card>| Answer { texts: Vec::new(), line: Some(line), cards };
        let all = vec![
            Card::Sound { sound: 0x60000 },
            Card::Cry { species: 25, form: 0 },
            Card::Music { music: 65566, seconds: 1.0 },
            Card::MusicBack { seconds: 1.0 },
            Card::Item { item: 17, count: 5 },
            Card::Battle { trainer: 641 },
            Card::Travel { map: 13, column: 81, level: 2, row: 128, facing: 0 },
        ];
        let inner = Card::Question { yes_no: true, answers: vec![answer(0, vec![said(5)]), answer(0, vec![said(6)])] };
        let cards = vec![said(1), Card::Question { yes_no: false, answers: vec![answer(2, vec![said(3), inner]), answer(4, all)] }, said(7)];
        let number = gen6_script::script_numbers(&amx).iter().map(|s| s.0).max().unwrap() + 1;
        let before = gen6_script::script_numbers(&amx);
        add_script(&mut amx, number).unwrap();
        replace_script(&mut amx, number, &ops(&cards)).unwrap();
        let amx = Amx::parse(&amx.to_bytes()).unwrap();
        let after = gen6_script::script_numbers(&amx);
        assert_eq!(after.len(), before.len() + 1);
        assert!(before.iter().all(|s| after.contains(s)), "the other scripts stay");
        let start = after.iter().find(|s| s.0 == number).unwrap().1;
        // The script ends when the player goes to another map: the line after it is not said.
        for (answers, lines) in [(vec![0, 1], vec![1, 3, 5, 7]), (vec![0, 0], vec![1, 3, 6, 7]), (vec![1], vec![1])] {
            let answers = answers.iter().enumerate().map(|(k, &a)| (k, if k == 1 { i32::from(a == 1) } else { a })).collect();
            let inputs = Inputs { answers, ..Inputs::default() };
            let scene = run::play(&amx, start, &gen6_script::display_names(), &inputs, &mut run::NoWorld);
            assert_eq!(scene.stopped, None);
            let found: Vec<usize> = scene.steps.iter().filter_map(|s| match s.kind { Kind::Say { line, .. } => Some(line), _ => None }).collect();
            assert_eq!(found, lines);
            let lost = scene.steps.iter().any(|s| matches!(&s.kind, Kind::Action { name, .. } if name == "call_trainer_lose"));
            assert!(!lost, "the preview wins its battles");
        }
    }

    /// With the dump: a new script is given to a character, the script under the scenes is changed, and removing the scene puts
    /// back the script of the character.
    #[test]
    fn a_new_script_is_given_to_a_character() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        let dir = std::env::temp_dir().join(format!("gen6_scene_give_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sd = SdCard::open(dir.to_str().unwrap()).unwrap();
        let (garc, original) = game_script(&dump, 6).unwrap();
        let texts = gen6_zone::data::Store::open(&dump).unwrap().settings(None, 6).unwrap().0.get(gen6_zone::data::SCRIPT_TEXT) as usize;
        let script = gen6_script::script_numbers(&original).iter().map(|s| s.0).max().unwrap() + 1;
        let mut draft = Draft { cards: vec![Card::Wait { seconds: 1.0 }], new_script: true, given: Vec::new() };
        save(&dump, &sd, 6, script, texts, 2, &mut draft, false).unwrap();
        let started = |sd: &SdCard| gen6_script::starters(&garc, Some(sd), 6);
        let before = started(&sd);
        let character = (0..40).find(|&c| gen6_script::set_character_script(&garc, &sd, 6, c, script).is_ok_and(|old| {
            draft.given.push((c, old));
            true
        }));
        assert!(character.is_some(), "the map has a character");
        assert!(started(&sd).contains_key(&script));
        save(&dump, &sd, 6, script, texts, 2, &mut draft, false).unwrap();
        change_base(&dump, &sd, 6, |_| Ok(())).unwrap();
        remove(&dump, &sd, 6, script, false).unwrap();
        assert_eq!(started(&sd), before);
        assert_eq!(Amx::parse(&gen6_script::map_script(&garc, Some(&sd), 6, MapPart::Map).unwrap()).unwrap(), original);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// With the dump: a scene is saved, the files of the SD card are read back and the script plays the cards. Removing the scene
    /// gives the script of the game again.
    #[test]
    fn a_scene_is_saved_and_plays() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        let dir = std::env::temp_dir().join(format!("gen6_scene_edit_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sd = SdCard::open(dir.to_str().unwrap()).unwrap();
        let store = gen6_zone::data::Store::open(&dump).unwrap();
        let map = 6u16;
        let texts = store.settings(None, 6).unwrap().0.get(gen6_zone::data::SCRIPT_TEXT) as usize;
        let (garc, original) = game_script(&dump, map).unwrap();
        let script = gen6_script::script_numbers(&original)[0].0;
        let before = text_file(&dump, &sd, 2, texts).unwrap().len();
        let mut draft = Draft { cards: cards(), new_script: false, given: Vec::new() };
        save(&dump, &sd, map, script, texts, 2, &mut draft, false).unwrap();
        let written = gen6_script::map_script(&garc, Some(&sd), 6, MapPart::Map).unwrap();
        let amx = Amx::parse(&written).unwrap();
        let start = gen6_script::script_numbers(&amx).into_iter().find(|s| s.0 == script).unwrap().1;
        let scene = run::play(&amx, start, &gen6_script::display_names(), &Inputs::default(), &mut run::NoWorld);
        assert_eq!(scene.stopped, None);
        let said = scene.steps.iter().find_map(|s| match s.kind {
            Kind::Say { line, .. } => Some(line),
            _ => None,
        });
        let line = said.expect("the script says the text");
        assert!(line >= before);
        for language in 0..LANGUAGES.len() {
            assert_eq!(text_file(&dump, &sd, language, texts).unwrap().text(line).as_deref(), Some("Hello from a new scene!"));
        }
        assert_eq!(scene.steps.iter().filter(|s| matches!(s.kind, Kind::Camera { .. } | Kind::CameraBack { .. })).count(), 2);
        // The other scripts of the map stay as they are.
        assert_eq!(gen6_script::script_numbers(&amx).len(), gen6_script::script_numbers(&original).len());
        // A second save uses the same line.
        save(&dump, &sd, map, script, texts, 2, &mut draft, false).unwrap();
        assert_eq!(text_file(&dump, &sd, 2, texts).unwrap().len(), line + 1);
        assert_eq!(read(&sd, map, script), Some(draft.clone()));
        // A change of the script made elsewhere is not lost by a save, unless the user says so.
        let mut edited = amx.clone();
        add_script(&mut edited, 900).unwrap();
        gen6_script::save_map_script(&garc, &sd, 6, MapPart::Map, &edited.to_bytes()).unwrap();
        assert_eq!(save(&dump, &sd, map, script, texts, 2, &mut draft, false), Err(CHANGED.to_string()));
        save(&dump, &sd, map, script, texts, 2, &mut draft, true).unwrap();
        remove(&dump, &sd, map, script, false).unwrap();
        assert_eq!(Amx::parse(&gen6_script::map_script(&garc, Some(&sd), 6, MapPart::Map).unwrap()).unwrap(), original);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
