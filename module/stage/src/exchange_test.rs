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

use super::*;
use gen6_choreography::parse_cutscene;
use gen6_core::{Dump, Garc};

fn dump() -> Option<Dump> {
    Dump::open(&std::env::var("GEN6_DUMP").ok()?).ok()
}

/// An SD card in a folder of the test, and a session with it.
fn session(name: &str) -> Option<Session> {
    let folder = std::env::temp_dir().join(format!("gen6_exchange_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let sd = SdCard::open_with(&folder.to_string_lossy(), Some(folder.join("work"))).unwrap();
    Some(Session { dump: Some(dump()?), sd: Some(sd), ..Session::default() })
}

fn close(session: &Session) {
    let root = session.sd.as_ref().unwrap().root().to_path_buf();
    assert!(root.to_string_lossy().contains("gen6_exchange_"));
    let _ = std::fs::remove_dir_all(root);
}

/// The steps of a cutscene of the game.
fn steps_of(dump: &Dump, file: usize) -> Vec<Step> {
    let garc = Garc::open(&dump.archive(162)).unwrap();
    let steps = parse_cutscene(&garc.first_file_decompressed(file).unwrap()).unwrap().steps;
    steps.into_iter().map(|s| Step { start: s.start, end: s.end, group: s.group, condition: s.condition, kind: s.kind, data: s.data }).collect()
}

/// The biggest distance between the vertices of a model in two lists of values.
fn distance(model: &Model, a: &[Option<gen6_core::posing::BoneValues>], b: &[Option<gen6_core::posing::BoneValues>]) -> f32 {
    use gen6_core::posing::posed_by_values;
    let (a, b) = (posed_by_values(model, a), posed_by_values(model, b));
    let places = |model: &Model| model.meshes.iter().flat_map(|mesh| mesh.vertices.iter().map(|v| v.position)).collect::<Vec<_>>();
    places(&a).iter().zip(places(&b)).map(|(p, q)| (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f32>().sqrt()).fold(0.0, f32::max)
}

fn height(model: &Model) -> f32 {
    let ys = || model.meshes.iter().flat_map(|mesh| mesh.vertices.iter().map(|v| v.position[1]));
    (ys().fold(f32::MIN, f32::max) - ys().fold(f32::MAX, f32::min)).max(1.0)
}

/// With the dump: the motions of the cutscenes come back the same after an export and an import.
#[test]
fn a_motion_goes_out_and_comes_back() {
    let Some(session) = session("motion") else { return };
    let sd = session.sd.as_ref().unwrap();
    let (mut library, mut files) = (Library::default(), Files::default());
    library.use_session(&session);
    let (mut done, mut seen) = (0, std::collections::BTreeSet::new());
    for cutscene in 0..60 {
        let steps = steps_of(session.dump.as_ref().unwrap(), cutscene);
        for step in &steps {
            let mut reader = Reader { library: &mut library, files: &mut files, session: &session };
            let Some(item @ Item::Motion { file, model }) = reader.item(&steps, step) else { continue };
            if !seen.insert(file) || done >= 40 {
                continue;
            }
            let shown = reader.model(model).unwrap();
            let before = reader.files.animation(reader.library, &session, file).unwrap();
            let before = before.bones.as_ref().unwrap();
            if shown.model.meshes.is_empty() || before.frames > 400.0 {
                continue;
            }
            let glb = reader.export(item, &steps, step).unwrap();
            let source = gltf::read_bytes(&glb, None).unwrap();
            let message = reader.import(sd, item, &source);
            let message = message.unwrap_or_else(|e| panic!("cutscene {cutscene}, file {file}: {e}"));
            let stored = sd.read(&added::path(file)).unwrap();
            assert_eq!(lz::is_compressed(&stored), !Game::current().is_x_y(), "as the game has it");
            *reader.files = Files::default();
            let after = reader.files.animation(reader.library, &session, file).unwrap();
            let after = after.bones.as_ref().unwrap();
            assert_eq!(after.frames, before.frames.trunc(), "{message}");
            let worst = (0..=after.frames as usize).step_by(7).map(|f| distance(&shown.model, &before.values(&shown.model.bones, f as f32), &after.values(&shown.model.bones, f as f32))).fold(0.0, f32::max);
            let part = worst / height(&shown.model);
            if part > 0.002 {
                eprintln!("MOTION {file} of the cutscene {cutscene}: {part}");
            }
            assert!(part < 0.02, "cutscene {cutscene}, file {file}: {worst} for {}", height(&shown.model));
            reader.reset(sd, file).unwrap();
            assert!(sd.read(&added::path(file)).is_none());
            *reader.files = Files::default();
            done += 1;
        }
    }
    eprintln!("MOTIONS {done}");
    assert!(done >= 20, "{done}");
    close(&session);
}

/// With the dump: the models of the cutscenes come back with their bones, their meshes, their materials and their pictures.
#[test]
fn a_model_goes_out_and_comes_back() {
    let Some(session) = session("model") else { return };
    let sd = session.sd.as_ref().unwrap();
    let (mut library, mut files) = (Library::default(), Files::default());
    library.use_session(&session);
    let count = library.archive(DATA_ARCHIVE).unwrap().file_count();
    let (mut done, mut refused, mut problems) = (0, Vec::new(), Vec::new());
    for file in (0..count).step_by(if Game::current().is_x_y() { 3 } else { 9 }) {
        let mut reader = Reader { library: &mut library, files: &mut files, session: &session };
        let Some(old) = reader.files.model(reader.library, &session, file).filter(|old| !old.model.meshes.is_empty()) else { continue };
        let step = Step { start: 0, end: 0, group: 0, condition: 0, kind: kinds::MODEL, data: (file as i32).to_le_bytes().to_vec() };
        let item = reader.item(&[], &step).unwrap();
        let glb = reader.export(item, &[], &step).unwrap();
        let source = gltf::read_bytes(&glb, None).unwrap();
        if let Err(message) = reader.import(sd, item, &source) {
            refused.push((file, message));
            continue;
        }
        *reader.files = Files::default();
        let new = reader.files.model(reader.library, &session, file).unwrap();
        assert_eq!(new.model.bones.iter().map(|b| &b.name).collect::<Vec<_>>(), old.model.bones.iter().map(|b| &b.name).collect::<Vec<_>>(), "file {file}");
        // Nothing changed in the file: the materials are the ones of the game, with all their pictures and their values.
        for (a, b) in old.model.materials.iter().zip(&new.model.materials) {
            let pictures = |m: &gen6_core::model::Material| m.units.iter().map(|u| u.texture.clone()).map(|name| if old.textures.contains_key(&name) { name } else { String::new() }).collect::<Vec<_>>();
            if pictures(a) != pictures(b) || a.gpu != b.gpu {
                problems.push(format!("file {file}: the material {} (pictures {:?} {:?}, same values {})", a.name, pictures(a), b.units.iter().map(|u| &u.texture).collect::<Vec<_>>(), a.gpu == b.gpu));
            }
        }
        if new.model.materials.len() != old.model.materials.len() {
            problems.push(format!("file {file}: materials {:?} {:?}", old.model.materials.iter().map(|m| &m.name).collect::<Vec<_>>(), new.model.materials.iter().map(|m| &m.name).collect::<Vec<_>>()));
        }
        for (name, texture) in &old.textures {
            assert!(new.textures.get(name) == Some(texture), "file {file}: the picture {name}");
        }
        // A model without names for its nodes gets some.
        let named = old.model.meshes.iter().any(|m| !m.node.is_empty());
        let meshes = |model: &Model| {
            let mut found: Vec<_> = model.meshes.iter().map(|m| (if named { m.node.clone() } else { String::new() }, model.materials[m.material].name.clone(), m.hidden, m.triangles.len(), m.switches, format!("{:?}", m.vertices))).collect();
            found.sort_by(|a, b| (&a.0, &a.1, a.3, &a.5).cmp(&(&b.0, &b.1, b.3, &b.5)));
            found
        };
        let (a, b) = (meshes(&old.model), meshes(&new.model));
        if a != b {
            let first = a.iter().zip(&b).find(|(a, b)| a != b).map(|(a, b)| format!("{:?} {:?} same vertices {} {} {}", (&a.0, &a.1, a.2, a.3, &a.4), (&b.0, &b.1, b.2, b.3, &b.4), a.5 == b.5, &a.5[..a.5.len().min(400)], &b.5[..b.5.len().min(400)]));
            problems.push(format!("file {file}: {} meshes, {} after: {first:?}", a.len(), b.len()));
        }
        done += 1;
        reader.reset(sd, file).unwrap();
        *reader.files = Files::default();
    }
    eprintln!("MODELS {done}, refused {refused:?}\n{}", problems.join("\n"));
    assert!(problems.is_empty() && refused.is_empty());
    assert!(done >= 20, "{done}");
    close(&session);
}

/// With the dump: a character of the maps stands in a cutscene as on the maps, and is there once only.
#[test]
fn a_character_of_the_maps_becomes_a_file() {
    if !Game::current().is_x_y() {
        return;
    }
    let Some(session) = session("character") else { return };
    let sd = session.sd.as_ref().unwrap();
    let (mut library, mut files) = (Library::default(), Files::default());
    library.use_session(&session);
    let count = library.archive(DATA_ARCHIVE).unwrap().file_count();
    let mut reader = Reader { library: &mut library, files: &mut files, session: &session };
    for (at, number) in [5, 34, 60, 100].into_iter().enumerate() {
        let file = reader.add(sd, number, None, "Someone").unwrap();
        assert_eq!(file, count + 2 * at);
        assert_eq!(reader.add(sd, number, None, "Someone").unwrap(), file, "the same file");
        let one = reader.character(number).unwrap();
        let first = first_motion(&one).unwrap();
        let motion = reader.add(sd, number, Some(first), "Someone").unwrap();
        let shown = reader.files.model(reader.library, &session, file).unwrap();
        assert_eq!(shown.model.meshes.len(), one.model.meshes.len());
        let moving = reader.files.animation(reader.library, &session, motion).unwrap();
        let bones = moving.bones.as_ref().unwrap();
        let pack = one.motions.as_ref().unwrap();
        let frames = motion_frames(&one.model, pack, &pack.motion(first).unwrap());
        assert_eq!(bones.frames as usize + 1, frames.len());
        for (frame, values) in frames.iter().enumerate() {
            let away = distance(&one.model, values, &bones.values(&one.model.bones, frame as f32));
            assert!(away < 0.01, "character {number}, frame {frame}: {away}");
        }
        let trainer = reader.files.model(reader.library, &session, 465).unwrap();
        eprintln!("CHARACTER {number}: files {file} and {motion}, height {} (the character of the game in a cutscene: {}), {} + {} bytes", height(&one.model), height(&trainer.model), sd.read(&added::path(file)).unwrap().len(), sd.read(&added::path(motion)).unwrap().len());
    }
    let list = added::read(Some(sd));
    assert_eq!(list.len(), 8);
    assert_eq!(list[1].name, "Someone, motion 0");
    // An added file goes back to the character, it is not removed: a step can show it.
    let before = sd.read(&added::path(count)).unwrap();
    reader.reset(sd, count).unwrap();
    assert_eq!(sd.read(&added::path(count)).unwrap(), before);
    close(&session);
}

/// With the dump: a file with another picture, or with another mesh, changes that and nothing else.
#[test]
fn a_change_of_a_model_keeps_the_rest() {
    let Some(session) = session("changed") else { return };
    let sd = session.sd.as_ref().unwrap();
    let (mut library, mut files) = (Library::default(), Files::default());
    library.use_session(&session);
    let count = library.archive(DATA_ARCHIVE).unwrap().file_count();
    let (mut pictures, mut meshes, mut problems) = (0, 0, Vec::new());
    for file in (1..count).step_by(if Game::current().is_x_y() { 7 } else { 25 }) {
        let mut reader = Reader { library: &mut library, files: &mut files, session: &session };
        let Some(old) = reader.files.model(reader.library, &session, file).filter(|old| !old.model.meshes.is_empty() && !old.model.bones.is_empty()) else { continue };
        let step = Step { start: 0, end: 0, group: 0, condition: 0, kind: kinds::MODEL, data: (file as i32).to_le_bytes().to_vec() };
        let item = reader.item(&[], &step).unwrap();
        let source = gltf::read_bytes(&reader.export(item, &[], &step).unwrap(), None).unwrap();
        let units = |model: &Model| model.materials.iter().map(|m| (m.name.clone(), m.units.iter().map(|u| if old.textures.contains_key(&u.texture) { u.texture.clone() } else { String::new() }).collect::<Vec<_>>())).collect::<Vec<_>>();
        // A red picture on the first material that has one.
        if let Some(image) = source.materials.iter().find_map(|m| m.image) {
            let mut red = source.clone();
            for pixel in red.images[image].rgba.chunks_exact_mut(4) {
                pixel.copy_from_slice(&[255, 0, 0, 255]);
            }
            match reader.import(sd, item, &red) {
                Err(message) => problems.push(format!("file {file}, picture: {message}")),
                Ok(_) => {
                    *reader.files = Files::default();
                    let new = reader.files.model(reader.library, &session, file).unwrap();
                    let is_red = |t: &gen6_core::model::Texture| t.rgba.chunks_exact(4).all(|p| p[0] > 240 && p[1] < 16 && p[2] < 16);
                    if !new.textures.values().any(is_red) {
                        problems.push(format!("file {file}: no red picture"));
                    }
                    let same = units(&old.model).iter().zip(&units(&new.model)).filter(|(a, b)| a == b).count();
                    let changed: std::collections::HashSet<&str> = source.materials.iter().filter(|m| m.image == Some(image)).map(|m| m.name.as_str()).collect();
                    if same + changed.len() < old.model.materials.len() {
                        problems.push(format!("file {file}: {} materials, {same} stay, {} change", old.model.materials.len(), changed.len()));
                    }
                    pictures += 1;
                }
            }
        }
        reader.reset(sd, file).unwrap();
        *reader.files = Files::default();
        // The first mesh is twice as big.
        let mut big = source.clone();
        for position in &mut big.primitives[0].positions {
            *position = position.map(|v| v * 2.0);
        }
        match reader.import(sd, item, &big) {
            Err(message) => problems.push(format!("file {file}, mesh: {message}")),
            Ok(_) => {
                *reader.files = Files::default();
                let new = reader.files.model(reader.library, &session, file).unwrap();
                let sum = |model: &Model| model.meshes.iter().map(|m| m.triangles.len()).sum::<usize>();
                if sum(&old.model) != sum(&new.model) || units(&old.model) != units(&new.model) {
                    problems.push(format!("file {file}, mesh: {} triangles, {} after, same materials {}", sum(&old.model), sum(&new.model), units(&old.model) == units(&new.model)));
                }
                let places = |model: &Model| model.meshes.iter().flat_map(|m| m.triangles.iter().flatten().map(|&i| m.vertices[i as usize].position)).fold([0.0f64; 3], |s, p: [f32; 3]| std::array::from_fn(|k| s[k] + f64::from(p[k]).abs()));
                let extra: [f64; 3] = {
                    let part = &source.primitives[0];
                    part.indices.iter().fold([0.0f64; 3], |s, &i| std::array::from_fn(|k| s[k] + f64::from(part.positions[i as usize][k]).abs()))
                };
                let (before, after) = (places(&old.model), places(&new.model));
                if (0..3).any(|k| (before[k] + extra[k] - after[k]).abs() > 0.005 * after[k].max(1.0)) {
                    problems.push(format!("file {file}, mesh: {before:?} and {extra:?} give {after:?}"));
                }
                meshes += 1;
            }
        }
        reader.reset(sd, file).unwrap();
        *reader.files = Files::default();
    }
    eprintln!("PICTURES {pictures}, MESHES {meshes}\n{}", problems.join("\n"));
    assert!(problems.is_empty());
    close(&session);
}

/// With the dump: the keys reach the buttons of the file of a step, and the menu of the characters puts one in the cutscene. No key
/// is pressed on a button that opens a window for files.
#[test]
fn the_keys_reach_the_buttons_of_a_file() {
    use crate::player::CutsceneViewer;
    use gen6_choreography::{FileOrder, FileTools, Viewer};
    use gen6_ui::{egui, widget};
    let Some(session) = session("keys") else { return };
    let session = Session { focus_page: true, ..session };
    let mut viewer = CutsceneViewer::default();
    let people = viewer.people(session.dump.as_ref().unwrap());
    let dump_steps = |file: usize| {
        let garc = Garc::open(&session.dump.as_ref().unwrap().archive(162)).unwrap();
        parse_cutscene(&garc.first_file_decompressed(file).unwrap()).unwrap().steps
    };
    let (steps, place) = (0..40).map(dump_steps).find_map(|steps| steps.iter().position(|s| s.kind == kinds::MODEL).map(|place| (steps, place))).unwrap();
    let ctx = egui::Context::default();
    let mut time = 0.0;
    let mut frame = |viewer: &mut CutsceneViewer, key: Option<(egui::Key, egui::Modifiers)>| {
        let mut order = None;
        for key in [key, None] {
            time += 0.1;
            let events = key.map(|(key, modifiers)| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers });
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(420.0, 700.0))), time: Some(time), events: events.into_iter().collect(), modifiers: key.map_or_else(Default::default, |key| key.1), ..Default::default() };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    widget::set_page_focus(ui.ctx(), true);
                    widget::update_navigation(ui);
                    order = viewer.file_tools(ui, &session, FileTools { steps: &steps, place, characters: &people.characters, added: &[] }).or(order.take());
                });
            });
        }
        order
    };
    let active = || ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("gen6_active_widget")));
    frame(&mut viewer, None);
    frame(&mut viewer, None);
    let controls: Vec<egui::Id> = ctx.data(|d| d.get_temp::<Vec<widget::FocusableWidget>>(egui::Id::new("gen6_focusable_widgets"))).unwrap().iter().map(|w| w.id).collect();
    let x_y = Game::current().is_x_y();
    assert!(controls.len() >= if x_y { 3 } else { 2 }, "{}", controls.len());
    if x_y {
        // The arrows go through the names and make no file. Then the button takes the choice.
        for _ in 0..3 {
            assert!(frame(&mut viewer, Some((egui::Key::ArrowDown, egui::Modifiers::NONE))).is_none());
        }
        assert!(added::read(session.sd.as_ref()).is_empty());
        frame(&mut viewer, Some((egui::Key::ArrowRight, egui::Modifiers::CTRL)));
        let order = frame(&mut viewer, Some((egui::Key::Enter, egui::Modifiers::NONE)));
        match order {
            Some(FileOrder::Take { file, motion }) => {
                let first = Garc::open(&session.dump.as_ref().unwrap().archive(DATA_ARCHIVE)).unwrap().file_count();
                assert!(file >= first && motion.is_none_or(|motion| motion > file), "{file} {motion:?}");
                let added = added::read(session.sd.as_ref());
                assert!(added.iter().any(|own| own.number == file && !own.name.is_empty()));
                eprintln!("CHARACTER {file} {motion:?} {:?}", added.iter().map(|own| &own.name).collect::<Vec<_>>());
            }
            Some(FileOrder::Say(_, message)) => panic!("{message}"),
            None => panic!("the menu gives nothing"),
        }
    }
    let mut reached = std::collections::HashSet::new();
    for key in [egui::Key::ArrowDown, egui::Key::ArrowRight, egui::Key::ArrowRight, egui::Key::ArrowRight, egui::Key::ArrowLeft, egui::Key::ArrowLeft, egui::Key::ArrowUp] {
        reached.extend(active());
        frame(&mut viewer, Some((key, egui::Modifiers::CTRL)));
    }
    reached.extend(active());
    assert!(controls.iter().all(|id| reached.contains(id)), "{} of {}", controls.iter().filter(|id| reached.contains(id)).count(), controls.len());
    close(&session);
}
