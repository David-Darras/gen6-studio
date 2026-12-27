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

//! The files that the steps of the cutscenes name by their number (models, animations, effects, layouts...): their names, for the menus of
//! the steps. A file of the game has its own name in it. A file without a name shows the cutscene that uses it.

use crate::{demo, MoveChoreography, Value};
use gen6_core::{Dump, Garc};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

/// The archive of the files of the cutscenes, and the one of the models of the Poké Balls.
const FILES: usize = 152;
const BALLS: usize = 105;
/// The step that shows a Poké Ball takes its file from the archive of the balls.
const SHOW_BALL: u16 = 3;

/// The names of the values that are the number of a file.
pub fn is_file(name: &str) -> bool {
    matches!(name, "File" | "File 1" | "File 2" | "File 3" | "Motion file" | "Light file" | "Scene file" | "Camera file")
}

/// A file: its name, what it holds and the cutscenes that use it.
#[derive(Clone, Debug, Default)]
pub struct Resource {
    pub name: String,
    kind: String,
    users: BTreeSet<usize>,
}

/// The files of the two archives, and what each value of a type of step takes.
#[derive(Default)]
pub struct Catalog {
    pub files: Vec<Resource>,
    balls: Vec<Resource>,
    /// For a type of step and the place of a value: the kinds of the files that the game gives to it, and if the game gives no file.
    taken: BTreeMap<(u16, usize), (BTreeSet<String>, bool)>,
}

/// The names of a file, read in the background: the files are big.
#[derive(Clone, Default)]
pub struct Reading(Arc<OnceLock<Catalog>>);

impl Reading {
    pub fn start(dump: &Dump) -> Reading {
        let (reading, dump) = (Reading::default(), dump.clone());
        let out = reading.clone();
        std::thread::spawn(move || {
            let _ = out.0.set(Catalog::read(&dump));
        });
        reading
    }

    /// The names, when they are read.
    pub fn get(&self) -> Option<&Catalog> {
        self.0.get()
    }
}

fn u32_at(data: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(data.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize)
}

fn text_at(data: &[u8], at: usize) -> Option<String> {
    let rest = data.get(at..)?;
    let end = rest.iter().take(128).position(|&b| b == 0)?;
    std::str::from_utf8(&rest[..end]).ok().map(str::to_string)
}

/// The lists of a model file, in their order.
const LISTS: &[&str] = &["model", "material", "shader", "texture", "table", "light", "camera", "fog", "joint animation", "material animation", "visible animation", "light animation", "camera animation", "fog animation", "scene"];
/// The lists of a file of effects, in their order.
const EFFECT_LISTS: &[&str] = &["model", "texture", "table", "material", "shader", "camera", "light", "fog", "scene", "joint animation", "material animation", "visible animation", "camera animation", "light animation", "fog animation", "effect"];

/// What a file holds, and its name when it has one.
fn read_name(data: &[u8]) -> (String, Option<String>) {
    if data.starts_with(b"BCH") {
        let first = |list: usize| -> Option<Option<String>> {
            let (content, texts) = (u32_at(data, 8)?, u32_at(data, 12)?);
            let (count, tree) = (u32_at(data, content + 12 * list + 4)?, u32_at(data, content + 12 * list + 8)?);
            // The first node of the tree is its root: the names start at the second one.
            (count > 0).then(|| text_at(data, texts + u32_at(data, content + tree + 12 + 8)?))
        };
        // A model has materials and textures too: the model comes first, then the animations.
        for list in [0, 8, 9, 10, 12, 11, 13, 14, 6, 5, 7, 3, 1, 2, 4] {
            if let Some(name) = first(list) {
                return (LISTS[list].to_string(), name.filter(|name| !name.is_empty()));
            }
        }
        return ("other animation".into(), None);
    }
    if data.starts_with(b"CGFX") {
        let first = |list: usize| -> Option<Option<String>> {
            let at = 0x1c + 8 * list;
            let (count, tree) = (u32_at(data, at)?, u32_at(data, at + 4)?);
            let node = at + 4 + tree + 0x1c;
            (count > 0).then(|| text_at(data, node + 8 + u32_at(data, node + 8)?))
        };
        for list in [15, 0, 9, 10, 11, 12, 13, 14, 8, 5, 6, 7, 1, 3, 4, 2] {
            if let Some(name) = first(list) {
                return (EFFECT_LISTS[list].to_string(), name.filter(|name| !name.is_empty()));
            }
        }
    }
    if gen6_core::motion::MotionPack::parse(data).is_ok_and(|pack| !pack.is_empty()) {
        return ("motions".into(), None);
    }
    (if data.windows(4).any(|word| word == b"CLYT") { "layout" } else { "other" }.into(), None)
}

fn read_archive(dump: &Dump, archive: usize) -> Vec<Resource> {
    let Ok(garc) = Garc::open(&dump.archive(archive)) else { return Vec::new() };
    (0..garc.file_count())
        .map(|file| {
            let (kind, name) = garc.first_file_decompressed(file).map_or_else(|| ("other".into(), None), |data| read_name(&data));
            Resource { name: name.unwrap_or_default(), kind, users: BTreeSet::new() }
        })
        .collect()
}

impl Catalog {
    pub fn read(dump: &Dump) -> Catalog {
        let mut out = Catalog { files: read_archive(dump, FILES), balls: read_archive(dump, BALLS), taken: BTreeMap::new() };
        let Ok(garc) = Garc::open(&dump.archive(demo::ARCHIVE)) else { return out };
        // The types of steps are the ones of the cutscenes while this thread reads them.
        let _mode = demo::Mode::enter(true);
        for cutscene in 0..garc.file_count() {
            let Some(file) = garc.first_file_decompressed(cutscene).and_then(|bytes| MoveChoreography::parse(&bytes).ok()) else { continue };
            for step in &file.steps {
                let Some(kind) = crate::kind_of(step.kind) else { continue };
                for param in kind.params.iter().filter(|param| is_file(param.name)) {
                    let Value::Int(number) = step.value(param) else { continue };
                    let list = if step.kind == SHOW_BALL { &mut out.balls } else { &mut out.files };
                    let taken = out.taken.entry((step.kind, param.offset)).or_default();
                    match usize::try_from(number).ok().and_then(|number| list.get_mut(number)) {
                        Some(resource) => {
                            resource.users.insert(cutscene);
                            taken.0.insert(resource.kind.clone());
                        }
                        None => taken.1 = true,
                    }
                }
            }
        }
        out
    }

    fn list(&self, step: u16) -> &[Resource] {
        if step == SHOW_BALL { &self.balls } else { &self.files }
    }

    /// The name of a file, or its kind when it has no name.
    pub fn name(&self, step: u16, number: usize) -> String {
        self.list(step).get(number).map_or_else(String::new, |resource| if resource.name.is_empty() { format!("{} {number}", capital(&resource.kind)) } else { resource.name.clone() })
    }

    /// The line of a file in a menu: its number, its name and the cutscene that uses it.
    pub fn line(&self, step: u16, number: usize) -> String {
        let list = self.list(step);
        let Some(resource) = list.get(number) else { return gen6_ui::picker::numbered(number, list.len(), "Unknown") };
        let user = resource.users.first().map(|&cutscene| {
            let name = demo::file_name(cutscene).map_or_else(|| format!("Cutscene {cutscene}"), str::to_string);
            if resource.users.len() > 1 { format!("{name} and {} more", resource.users.len() - 1) } else { name }
        });
        let name = match (resource.name.as_str(), user) {
            ("", Some(user)) => format!("{} ({user})", capital(&resource.kind)),
            ("", None) => capital(&resource.kind),
            (name, Some(user)) => format!("{name} ({user})"),
            (name, None) => name.to_string(),
        };
        gen6_ui::picker::numbered(number, list.len(), &name)
    }

    /// The files that a value of a step takes: the ones of this cutscene, then the other ones. Then, if the value can have no file.
    pub fn choices(&self, step: u16, offset: usize, cutscene: usize) -> ([Vec<usize>; 2], bool) {
        let taken = self.taken.get(&(step, offset));
        let fits = |resource: &Resource| taken.map_or(true, |(kinds, _)| kinds.is_empty() || kinds.contains(&resource.kind));
        let (here, other) = self.list(step).iter().enumerate().filter(|(_, resource)| fits(resource)).map(|(number, resource)| (number, resource.users.contains(&cutscene))).partition::<Vec<_>, _>(|(_, here)| *here);
        let numbers = |list: Vec<(usize, bool)>| list.into_iter().map(|(number, _)| number).collect();
        ([numbers(here), numbers(other)], taken.is_some_and(|(_, none)| *none))
    }
}

fn capital(word: &str) -> String {
    word.chars().take(1).flat_map(char::to_uppercase).chain(word.chars().skip(1)).collect()
}

#[cfg(test)]
mod test {
    use super::*;

    /// With the dump: the musics and the sounds of the cutscenes have a name in their menus.
    #[test]
    fn the_sounds_of_the_steps_have_names() {
        let Some(dump) = std::env::var("GEN6_DUMP").ok().and_then(|root| Dump::open(&root).ok()) else { return };
        let folder = dump.root().join("sound");
        let sounds: BTreeSet<u32> = gen6_music::sound_names::effects(&folder).into_iter().map(|sound| sound.id).collect();
        let musics: BTreeSet<u32> = gen6_music::musics(&folder).into_iter().map(|(id, _)| id).collect();
        let _mode = demo::Mode::enter(true);
        let garc = Garc::open(&dump.archive(demo::ARCHIVE)).unwrap();
        let (mut found, mut lost) = (0, BTreeSet::new());
        for cutscene in 0..garc.file_count() {
            let file = MoveChoreography::parse(&garc.first_file_decompressed(cutscene).unwrap()).unwrap();
            for step in &file.steps {
                for param in crate::kind_of(step.kind).map_or(&[][..], |kind| kind.params) {
                    let (list, Value::Int(number)) = (match param.name { "Sound" => &sounds, "Music" => &musics, _ => continue }, step.value(param)) else { continue };
                    if list.contains(&(number as u32)) { found += 1 } else { lost.insert((step.kind, number, cutscene)); }
                }
            }
        }
        eprintln!("SOUNDS found {found}, lost {lost:?}");
        assert!(lost.len() * 10 < found, "{lost:?}");
    }

    /// With the dump: each file that a cutscene uses is in the menu of its step, and most files have a name.
    #[test]
    fn the_files_of_the_steps_are_in_their_menus() {
        let Some(dump) = std::env::var("GEN6_DUMP").ok().and_then(|root| Dump::open(&root).ok()) else { return };
        let catalog = Catalog::read(&dump);
        let mut kinds: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
        for resource in &catalog.files {
            let count = kinds.entry(&resource.kind).or_default();
            count.0 += 1;
            count.1 += usize::from(!resource.name.is_empty());
        }
        eprintln!("FILES {kinds:?}\nTAKEN {:?}", catalog.taken);
        let _mode = demo::Mode::enter(true);
        for number in [0, 1, 186, 191, 502] {
            eprintln!("LINE {}", catalog.line(1, number));
        }
        eprintln!("BALL {}", catalog.line(SHOW_BALL, 0));
        let named = catalog.files.iter().filter(|resource| !resource.name.is_empty()).count();
        assert!(named * 10 > catalog.files.len() * 8, "{named} names for {} files", catalog.files.len());
        let garc = Garc::open(&dump.archive(demo::ARCHIVE)).unwrap();
        for cutscene in 0..garc.file_count() {
            let file = MoveChoreography::parse(&garc.first_file_decompressed(cutscene).unwrap()).unwrap();
            for step in &file.steps {
                for param in crate::kind_of(step.kind).map_or(&[][..], |kind| kind.params).iter().filter(|param| is_file(param.name)) {
                    let Value::Int(number) = step.value(param) else { continue };
                    let ([here, _], none) = catalog.choices(step.kind, param.offset, cutscene);
                    assert!(usize::try_from(number).map_or(none, |number| here.contains(&number) || none), "cutscene {cutscene}, step {}, file {number}", step.kind);
                }
            }
        }
    }
}
