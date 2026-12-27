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

//! What the preview of a scene knows of the game: the files of its characters, and the picture of them over the map.

use crate::actors::{Act, Lengths, Mark, Now, Pose, PLAYER};
use crate::run::{Film, Scene, Sound, World};
use crate::shared::{self, Shared};
use crate::shots::{Around, Stand, View};
use gen6_core::Garc;
use gen6_overworld::{Cast, Cover, Ground, MapObject, MapObjects, Shot};
use gen6_stage::{steps_of, Cue, Part, SoundLengths, Step as SoundStep};
use gen6_stage::{Character, Choice, Crew, Given, Cutscene, Library, MarkKind, Stage, Who};
use gen6_ui::Session;
use crate::zones::Cameras;
use gen6_zone::data::MapCamera;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

/// The size of a tile, in units.
const TILE: f32 = 18.0;
const CUTSCENES: usize = 162;

/// The files of the characters and of the cutscenes, each one read once.
#[derive(Default)]
pub struct Troupe {
    pub crew: Crew,
    pub lengths: SoundLengths,
    /// The objects of the maps, and the models of the characters of each map of the scene.
    pub objects: Option<MapObjects>,
    pub people: BTreeMap<usize, BTreeMap<i32, Who>>,
    library: Library,
    film: Option<(usize, Cutscene)>,
    /// The last picture of the characters, and what it was made for.
    last: Option<(Vec<Character>, Shot, [usize; 2], Arc<Cover>)>,
}

impl Troupe {
    /// A cutscene of the game.
    pub fn film(&mut self, session: &Session, number: usize) -> Option<&mut Cutscene> {
        if self.film.as_ref().map(|film| film.0) != Some(number) {
            self.library.use_session(session);
            let bytes = self.library.archive(CUTSCENES)?.first_file_decompressed(number)?;
            let mut film = Cutscene::on(Stage::of(number));
            film.read(&gen6_choreography::parse_cutscene(&bytes).ok()?);
            self.film = Some((number, film));
        }
        self.film.as_mut().map(|film| &mut film.1)
    }

    /// A cutscene with what the script gives to it: the player and a Pokémon.
    fn given(&mut self, session: &Session, film: &Film, boy: bool) -> Option<&mut Cutscene> {
        let cutscene = self.film(session, film.number)?;
        cutscene.given.boy = boy;
        cutscene.given.pokemon[0] = film.pokemon.map_or(Given::default().pokemon[0], |(species, form)| Choice { form: form.max(0) as usize, ..Choice::new(species.max(0) as usize) });
        Some(cutscene)
    }

    /// The picture of a cutscene at one of its frames.
    pub fn picture(&mut self, session: &Session, film: &Film, boy: bool, frame: i32) -> Option<gen6_stage::Canvas> {
        self.given(session, film, boy)?;
        let Troupe { library, film, .. } = self;
        Some(film.as_mut()?.1.picture(library, session, frame, 0))
    }

    /// The sounds of a scene, with the music of the map and the sounds of the cutscenes.
    pub fn sounds(&mut self, session: &Session, scene: &Scene, music: u32, boy: bool) -> Vec<SoundStep> {
        let mut parts = Vec::new();
        for film in &scene.films {
            if let Some(cutscene) = self.given(session, film, boy) {
                parts.push((film, cutscene.steps().to_vec(), cutscene.given));
            }
        }
        let parts: Vec<Part> = parts.iter().map(|(film, steps, given)| Part { start: film.start as i32, end: film.end as i32, steps, given: *given }).collect();
        steps_of(&cues(&scene.sounds, music), &parts)
    }
}

/// The game, for the run of a script.
pub struct Game {
    pub troupe: Rc<RefCell<Troupe>>,
    pub session: Session,
    pub scripts: Option<Garc>,
    /// The map where the scene is, and who the player is.
    pub map: usize,
    pub boy: bool,
}

impl Game {
    fn special_of(act: &Act) -> (Option<usize>, usize) {
        (act.special, act.number)
    }
}

/// What the sounds of a scene do, from the music of the map. A music that already plays does not start again.
fn cues(sounds: &[(u32, Sound)], map: u32) -> Vec<(i32, Cue)> {
    let mut sounds = sounds.to_vec();
    sounds.sort_by_key(|sound| sound.0);
    let mut playing = map;
    let mut cues = vec![(0, Cue::Music(map, 0, 0))];
    for (frame, sound) in sounds {
        let mut change = |id: u32, goes: u32, comes: u32| (std::mem::replace(&mut playing, id) != id).then_some(Cue::Music(id, goes, comes));
        let cue = match sound {
            Sound::Effect(id) => Some(Cue::Effect(id)),
            Sound::StopEffect(id) => Some(Cue::StopEffect(id)),
            Sound::Cry(species, form) => Some(Cue::Cry(species.max(0) as usize, form.max(0) as usize)),
            Sound::Jingle(id) => Some(Cue::Jingle(id)),
            Sound::Music(id, goes, comes) => change(id, goes, comes),
            Sound::MapMusic(goes, comes) => change(map, goes, comes),
            Sound::Loudness(percent, time) => Some(Cue::Loudness(percent.clamp(0, 127) as f32 / 100.0, time)),
        };
        cues.extend(cue.map(|cue| (frame as i32, cue)));
    }
    cues
}

impl Lengths for Game {
    fn motion(&mut self, character: i32, act: &Act) -> Option<f32> {
        let who = *self.troupe.borrow().people.get(&self.map)?.get(&character)?;
        let (special, number) = Self::special_of(act);
        self.troupe.borrow_mut().crew.frames(&self.session, who, special, number)
    }
    fn mark(&mut self, mark: Mark) -> Option<f32> {
        self.troupe.borrow_mut().crew.mark_frames(mark_kind(mark))
    }
}

impl World for Game {
    fn shared(&mut self, script: i32) -> Option<Shared> {
        let x_y = gen6_core::game::Game::current().is_x_y();
        shared::load(self.scripts.as_ref()?, self.session.sd.as_ref(), x_y, script)
    }
    fn sound(&mut self, id: u32) -> Option<f32> {
        self.troupe.borrow_mut().lengths.effect(&self.session, id)
    }
    fn jingle(&mut self, id: u32) -> Option<f32> {
        self.troupe.borrow_mut().lengths.jingle(&self.session, id)
    }
    fn cry(&mut self, species: i32, form: i32) -> Option<f32> {
        self.troupe.borrow_mut().lengths.cry(&self.session, usize::try_from(species).ok()?, form.max(0) as usize)
    }
    fn sound_named(&mut self, name: &str) -> Option<u32> {
        self.troupe.borrow_mut().lengths.named(&self.session, name)
    }
    fn motion_sounds(&mut self, number: i32) -> Option<(Vec<(u32, u32)>, u32)> {
        self.troupe.borrow_mut().crew.motion_sounds(usize::try_from(number).ok()?)
    }
    fn object(&mut self, map: usize, (column, row): (u16, u16)) -> Option<MapObject> {
        self.troupe.borrow_mut().objects.as_mut()?.at(map, column, row)
    }
    fn object_numbered(&mut self, map: usize, number: i32) -> Option<(u16, u16)> {
        self.troupe.borrow_mut().objects.as_mut()?.numbered(map, number as u32)
    }
    fn enter(&mut self, map: usize, flags: &BTreeMap<i32, bool>) -> BTreeMap<i32, Pose> {
        self.map = map;
        let mut troupe = self.troupe.borrow_mut();
        let cast = troupe.objects.as_mut().and_then(|objects| objects.cast(map));
        troupe.people.insert(map, people_of(cast.as_ref(), self.boy));
        cast.map_or_else(BTreeMap::new, |cast| crate::placed(&cast, flags))
    }
    fn cutscene(&mut self, number: usize) -> Option<u32> {
        Some(self.troupe.borrow_mut().film(&self.session, number)?.length().max(0) as u32)
    }
}

fn mark_kind(mark: Mark) -> MarkKind {
    match mark {
        Mark::Exclamation => MarkKind::Exclamation,
        Mark::Question => MarkKind::Question,
        Mark::Tear => MarkKind::Tear,
    }
}

/// The models of the characters of a map, with the player.
pub fn people_of(cast: Option<&Cast>, boy: bool) -> BTreeMap<i32, Who> {
    let mut people: BTreeMap<i32, Who> = cast.iter().flat_map(|cast| &cast.people).filter_map(|p| Some((i32::from(p.number), Who::Person(p.pack?)))).collect();
    people.insert(PLAYER, Who::Player(boy));
    people
}

/// The camera that follows the player.
fn following(camera: &MapCamera, player: [f32; 3]) -> View {
    let (tilt, turn) = (camera.tilt.to_radians(), camera.turn.to_radians());
    let side = [turn.cos() * camera.side, 0.0, turn.sin() * camera.side];
    let target = [player[0] + side[0], player[1] + camera.raise, player[2] + side[2]];
    let eye = [target[0] - camera.distance * tilt.cos() * turn.sin(), target[1] - camera.distance * tilt.sin(), target[2] + camera.distance * tilt.cos() * turn.cos()];
    View::looking(eye, target, camera.field, camera.roll)
}

/// The camera and the characters of a scene at a frame. `cameras` are the ones of the map, and `forced` takes the place of every camera.
#[allow(clippy::too_many_arguments)]
pub fn seen(troupe: &mut Troupe, session: &Session, scene: &Scene, people: &BTreeMap<i32, Who>, cameras: Option<&Cameras>, forced: Option<Shot>, frame: f32, size: [usize; 2], ground: Ground) -> (Option<Shot>, Option<Arc<Cover>>) {
    let feet = |now: &Now| {
        let level = ground(now.pose.x, now.pose.z, now.pose.height);
        ([now.pose.x * TILE, level + now.lift, now.pose.z * TILE], level)
    };
    let shot = forced.or_else(|| {
        let player = |frame: f32| {
            let now = scene.actors.get(&PLAYER).or_else(|| scene.actors.values().next()).map(|track| track.now(frame));
            now.map_or(Stand::default(), |now| {
                let (mut place, level) = feet(&now);
                // The camera stays at its height when the player jumps.
                place[1] = level;
                Stand { place, turn: now.turn }
            })
        };
        let start = scene.maps.iter().rev().find(|map| map.0 as f32 <= frame).map_or(0, |map| map.0);
        let tile = |frame: f32| {
            let track = scene.actors.get(&PLAYER).or_else(|| scene.actors.values().next());
            track.map_or([0.0; 2], |track| {
                let pose = track.now(frame).pose;
                [pose.x, pose.z]
            })
        };
        let game = |frame: f32| {
            let Some(cameras) = cameras else { return View::looking([0.0, 200.0, 200.0], [0.0; 3], 30.0, 0.0) };
            let camera = scene.walked.borrow_mut().at(cameras, start, frame, &tile, &|frame| player(frame).place[1]);
            following(&camera, player(frame).place)
        };
        let mut view = scene.camera.at(frame, &Around { player: &player, game: &game }).or_else(|| cameras.filter(|_| !scene.actors.is_empty()).map(|_| game(frame)))?;
        for shake in &scene.camera.shakes {
            let since = frame - shake.start as f32;
            if since < 0.0 || shake.end.is_some_and(|end| frame >= end as f32) {
                continue;
            }
            let Some(clip) = troupe.crew.shake(shake.kind) else { continue };
            let at = since * shake.rate;
            if clip.frames <= 0.0 || (shake.once && at > clip.frames) {
                continue;
            }
            let moved = clip.at(at % clip.frames);
            let away = |v: [f32; 3]| glam::Vec3::from(v);
            // The clip looks along -z and the view along z.
            let look = (away(moved.target) - away(moved.position)).try_normalize().unwrap_or(glam::Vec3::NEG_Z);
            let turn = glam::Quat::IDENTITY.slerp(glam::Quat::from_rotation_arc(glam::Vec3::NEG_Z, look), shake.scale.clamp(0.0, 1.0));
            let place = away(moved.position) * shake.scale;
            view.eye += view.turn * glam::Vec3::new(-place.x, place.y, -place.z);
            view.turn *= glam::Quat::from_xyzw(-turn.x, turn.y, -turn.z, turn.w);
        }
        Some(Shot { eye: view.eye.into(), target: view.target().into(), field: view.field, up: view.up().into() })
    });
    let Some(shot) = shot else { return (None, None) };
    let characters: Vec<Character> = scene
        .actors
        .iter()
        .filter_map(|(number, track)| {
            let (who, now) = (*people.get(number)?, track.now(frame));
            let (place, level) = now.pose.visible.then(|| feet(&now))?;
            Some(Character { who, place, ground: level, turn: now.turn, special: now.act.special, motion: now.act.number, frame: now.frame, repeat: now.act.repeat, face: now.face, mark: now.mark.map(|(mark, frame)| (mark_kind(mark), frame)), shadow: now.shadow })
        })
        .collect();
    if let Some((_, _, _, cover)) = troupe.last.as_ref().filter(|last| (&last.0, last.1, last.2) == (&characters, shot, size)) {
        return (Some(shot), Some(cover.clone()));
    }
    troupe.crew.use_session(session);
    let layer = troupe.crew.draw(session, &gen6_stage::view_of(shot.eye, shot.target, shot.up, shot.field), (size[0], size[1]), &characters, frame);
    let cover = Arc::new(Cover { width: layer.width, height: layer.height, rgba: layer.rgba, depth: layer.depth });
    troupe.last = Some((characters, shot, size, cover.clone()));
    (Some(shot), Some(cover))
}

/// The actions that the preview does not show, by the start or the whole of their name, with the reason.
const NOT_SHOWN: &[(&str, &[&str])] = &[
    ("the battle is not played", &["call_trainer_battle_core", "call_wild_battle*", "call_capture_demo"]),
    ("the music of the trainers is not heard here", &["play_trainer_music", "play_trainer_eye_music"]),
    ("the sounds of the place are not heard here", &["play_environment_sound"]),
    ("the place on the path is not known, so the preview stays where it is", &["change_map_rail_core", "set_model_rail_position", "call_map_connect"]),
    ("the heads do not turn", &["set_model_interest_view", "set_model_interest_view_mode"]),
    ("a part of a character is not hidden or shown", &["set_model_visible_mesh"]),
    ("the picture of the map does not get this effect", &["on_motion_blur", "control_motion_blur*", "set_mirror*", "boot_wide_aura_effect", "boot_concentrated_line", "set_skybox_event_time", "follow_weather_effect_set"]),
    ("this effect is not drawn", &["boot_mega_bangle_effect", "boot_rayquaza_descent_effect", "boot_ball_power_*", "call_big_four_effect", "call_hall_of_fame_*_effect", "area_route_102_*", "move_area_route_102_*", "attach_player_devon_scope", "call_deep_mud_event", "call_player_sit_down_on"]),
    ("this machine of the map does not move here", &["gym_*", "play_gym_*", "start_gym_*", "move_gym_*", "switch_gym_*", "set_gym_dark_screens", "start_elite_four_elevator", "start_champion_elevator", "start_ball_factory_belts", "reverse_ball_factory_belts", "call_badge_gate_event", "call_elite_four_return_event"]),
    ("this model is not drawn", &["start_event_model"]),
    ("the ground of the map does not change", &["replace_event_map"]),
    ("this window is not drawn", &["start_popup_message_event", "call_field_display_pokemon_portrait", "display_braille_message_window", "layout_fade_request_*", "set_timer_icon", "learn_a_power", "open_promotion_*", "begin_event_camera_ulcd"]),
    ("this screen of the game does not open here", &["call_pc", "call_pokemon_select", "call_pokemon_3_select", "call_pokemon_party_name_input", "call_starter_select", "call_friend_safari_select", "call_friendly_shop_*", "call_hall_of_fame_demo", "call_game_clear", "call_trial_*", "call_commendation", "call_hologram_mail", "call_hidden_machine_demo", "call_interview_input", "start_report", "start_friendship_demo", "contact_movie", "play_default_promotion_video"]),
];

/// Why the preview does not show an action of a script, or `None` when it shows it or when the action has nothing to show.
pub fn missing(name: &str) -> Option<&'static str> {
    // A star stands for any letters.
    let is = |pattern: &str| match pattern.split_once('*') {
        Some((start, end)) => name.len() >= start.len() + end.len() && name.starts_with(start) && name.ends_with(end),
        None => name == pattern,
    };
    NOT_SHOWN.iter().find(|(_, names)| names.iter().any(|pattern| is(pattern))).map(|(why, _)| *why)
}

#[cfg(test)]
mod test {
    use super::*;
    use gen6_core::Dump;
    use gen6_script::{Amx, MapPart};
    use gen6_zone::data::{Store, AREA};

    #[test]
    fn the_actions_that_are_not_shown_have_a_name_of_the_game() {
        for (why, names) in NOT_SHOWN {
            for name in names.iter().filter(|name| !name.contains('*')) {
                assert!(gen6_script::is_native_of_a_game(name), "{name}: {why}");
                assert_eq!(missing(name), Some(*why));
            }
        }
        assert!(missing("play_gym_gate_animation").is_some() && missing("se_play").is_none() && missing("start_build_model_event_animation").is_none());
    }

    /// With the dump: the scripts of all the maps run with the lengths of the game, and the orders of movement are all known. With
    /// `SCENE_OUT`, the pictures of the characters of the scenes of `SCENE_PICK` (map, script, frame) go to this folder.
    #[test]
    fn the_scenes_run_with_the_files_of_the_game() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let session = Session { dump: Some(Dump::open(&root).unwrap()), ..Session::default() };
        let dump = session.dump.clone().unwrap();
        let (garc, store, names) = (Garc::open(&dump.archive(gen6_script::MAP_ARCHIVE)).unwrap(), Store::open(&dump).unwrap(), gen6_script::display_names());
        let troupe = Rc::new(RefCell::new(Troupe::default()));
        troupe.borrow_mut().crew.use_session(&session);
        let mut game = Game { troupe: troupe.clone(), session: Session { dump: Some(dump.clone()), ..Session::default() }, scripts: Garc::open(&dump.archive(shared::ARCHIVE)).ok(), map: 0, boy: true };
        troupe.borrow_mut().objects = MapObjects::open(&dump, None);
        let (mut count, mut films, mut cameras, mut lost) = (0, 0, 0, std::collections::BTreeSet::new());
        let mut hidden: BTreeMap<&str, usize> = BTreeMap::new();
        let mut areas = std::collections::BTreeSet::new();
        let mut unknown = std::collections::BTreeSet::new();
        let (mut moved, mut entered) = (0, 0);
        for map in 0..store.zone_count() {
            areas.insert(store.settings(None, map).unwrap().0.get(AREA) as usize);
            let Some(amx) = gen6_script::map_script(&garc, None, map, MapPart::Map).and_then(|bytes| Amx::parse(&bytes).ok()) else { continue };
            for (number, start) in gen6_script::script_numbers(&amx) {
                let mut inputs = crate::run::Inputs { version: 24, map, ..Default::default() };
                game.map = map;
                troupe.borrow_mut().people = BTreeMap::from([(map, people_of(None, true))]);
                inputs.people.insert(PLAYER, crate::actors::Pose { x: 20.5, z: 20.5, height: 0.0, facing: 1, visible: true });
                let scene = crate::run::play(&amx, start, &names, &inputs, &mut game);
                count += 1;
                films += scene.films.len();
                moved += scene.objects.len();
                entered += scene.maps.len().saturating_sub(1);
                cameras += usize::from(scene.camera.moves());
                unknown.extend(scene.unknown_orders.iter().copied());
                lost.extend(scene.films.iter().filter(|film| film.end == film.start).map(|film| (map, number, film.number)));
                for step in &scene.steps {
                    if let crate::run::Kind::Action { name, .. } = &step.kind {
                        if let Some(why) = missing(name) {
                            *hidden.entry(why).or_default() += 1;
                        }
                    }
                }
            }
        }
        let cameras_of = |area: usize| Some(Cameras::new(store.map_camera(None, area)?, &store.camera_zones(None, area)?));
        for area in areas {
            let read = cameras_of(area).unwrap_or_else(|| panic!("area {area}: the cameras"));
            assert!(read.map.distance > 0.0 && read.map.field > 0.0 && read.map.blend < 200, "area {area}: {:?}", read.map);
        }
        assert!(moved > 10 && entered > 20);
        println!("{count} scripts, {films} cutscenes called, {cameras} with a camera; not shown: {hidden:?}; orders not done: {unknown:?}; cutscenes without length: {lost:?}");
        assert!(count > 1000 && lost.is_empty());
    }
}
