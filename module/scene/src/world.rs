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

use crate::actors::{Act, Lengths, Mark, Now, PLAYER};
use crate::run::{Scene, World};
use crate::shared::{self, Shared};
use crate::shots::{Around, Stand, View};
use gen6_core::Garc;
use gen6_overworld::{Cast, Cover, Ground, Shot};
use gen6_stage::{Character, Crew, Cutscene, Library, MarkKind, Stage, Who};
use gen6_ui::Session;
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

    /// The picture of a cutscene at one of its frames.
    pub fn picture(&mut self, session: &Session, number: usize, frame: i32) -> Option<gen6_stage::Canvas> {
        self.film(session, number)?;
        let Troupe { library, film, .. } = self;
        Some(film.as_mut()?.1.picture(library, session, frame, 0))
    }
}

/// The game, for the run of a script.
pub struct Game {
    pub troupe: Rc<RefCell<Troupe>>,
    pub session: Session,
    pub scripts: Option<Garc>,
    /// The characters of the map with a model.
    pub people: BTreeMap<i32, Who>,
}

impl Game {
    fn special_of(act: &Act) -> (Option<usize>, usize) {
        (act.special, act.number)
    }
}

impl Lengths for Game {
    fn motion(&mut self, character: i32, act: &Act) -> Option<f32> {
        let who = *self.people.get(&character)?;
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
    fn motion_sounds(&mut self, number: i32) -> Option<(Vec<(u32, u32)>, u32)> {
        self.troupe.borrow_mut().crew.motion_sounds(usize::try_from(number).ok()?)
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

/// The camera and the characters of a scene at a frame. `camera` is the one of the map, and `forced` takes the place of every camera.
#[allow(clippy::too_many_arguments)]
pub fn seen(troupe: &mut Troupe, session: &Session, scene: &Scene, people: &BTreeMap<i32, Who>, camera: Option<&MapCamera>, forced: Option<Shot>, frame: f32, size: [usize; 2], ground: Ground) -> (Option<Shot>, Option<Arc<Cover>>) {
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
        let game = |frame: f32| camera.map_or_else(|| View::looking([0.0, 200.0, 200.0], [0.0; 3], 30.0, 0.0), |camera| following(camera, player(frame).place));
        let mut view = scene.camera.at(frame, &Around { player: &player, game: &game }).or_else(|| camera.filter(|_| !scene.actors.is_empty()).map(|_| game(frame)))?;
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

/// Why the preview does not show an action of a script, or `None` when it shows it or when the action has nothing to show.
pub fn missing(name: &str) -> Option<&'static str> {
    let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
    Some(match name {
        "play_jingle" | "play_voice" | "se_play" | "stop_sound_effect" | "play_motion_sound_effect" => "the sounds are not heard here",
        _ if name.contains("music") => "the music is not heard here",
        _ if name.starts_with("change_map") => "the preview stays on this map",
        _ if has(&["battle", "trainer"]) => "the battle is not played",
        _ if has(&["interest_view", "look_at"]) => "the heads do not turn",
        _ if has(&["blur", "mirror", "aura"]) => "this effect of the screen is not drawn",
        _ if has(&["door", "build_model", "map_object", "event_animation", "gimmick"]) => "the objects of the map do not move",
        _ if has(&["effect", "weather", "particle"]) => "this effect is not drawn",
        _ => return None,
    })
}

#[cfg(test)]
mod test {
    use super::*;
    use gen6_core::Dump;
    use gen6_script::{Amx, MapPart};
    use gen6_zone::data::{Store, AREA};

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
        let mut game = Game { troupe: troupe.clone(), session: Session { dump: Some(dump.clone()), ..Session::default() }, scripts: Garc::open(&dump.archive(shared::ARCHIVE)).ok(), people: people_of(None, true) };
        let (mut count, mut films, mut cameras, mut lost) = (0, 0, 0, std::collections::BTreeSet::new());
        let mut hidden: BTreeMap<&str, usize> = BTreeMap::new();
        let mut unknown = std::collections::BTreeSet::new();
        for map in 0..store.zone_count() {
            let Some(amx) = gen6_script::map_script(&garc, None, map, MapPart::Map).and_then(|bytes| Amx::parse(&bytes).ok()) else { continue };
            for (number, start) in gen6_script::script_numbers(&amx) {
                let mut inputs = crate::run::Inputs { version: 24, ..Default::default() };
                inputs.people.insert(PLAYER, crate::actors::Pose { x: 20.5, z: 20.5, height: 0.0, facing: 1, visible: true });
                let scene = crate::run::play(&amx, start, &names, &inputs, &mut game);
                count += 1;
                films += scene.films.len();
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
                let camera = store.settings(None, map).ok().and_then(|(settings, _)| store.map_camera(None, settings.get(AREA) as usize));
                assert!(camera.is_some(), "map {map}: the camera");
                if let (Ok(pick), Ok(folder)) = (std::env::var("SCENE_PICK"), std::env::var("SCENE_OUT")) {
                    let pick: Vec<usize> = pick.split(',').filter_map(|n| n.parse().ok()).collect();
                    if pick[..2] == [map, usize::from(number)] {
                        let people = game.people.clone();
                        let (shot, cover) = seen(&mut troupe.borrow_mut(), &session, &scene, &people, camera.as_ref(), None, pick[2] as f32, [800, 480], &|_, _, _| 0.0);
                        println!("{shot:?} end {} lines {:?}", scene.end, scene.lines);
                        let cover = cover.unwrap();
                        image::save_buffer(format!("{folder}/scene.png"), &cover.rgba, 800, 480, image::ColorType::Rgba8).unwrap();
                    }
                }
            }
        }
        println!("{count} scripts, {films} cutscenes called, {cameras} with a camera; not shown: {hidden:?}; orders not done: {unknown:?}; cutscenes without length: {lost:?}");
        assert!(count > 1000 && lost.is_empty());
    }
}
