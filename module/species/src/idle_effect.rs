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

//! The idle effect of a species: an effect that stays on the Pokémon while it waits in a battle.
//!
//! The list is the file `species/idle_effects.csv` of the SD card. Each line is `species,form,effect,frames,size,x,y,z`: the form -1 is
//! for all the forms, the effect is a file of the effect archive, and the frames are the time after which the plugin makes the effect
//! again (0 gives 90 frames). The size is in percent of the size that the game gives the effect, and the place x, y and z is in
//! percent of the height of the Pokémon, from the middle of its body. The plugin reads the file when a battle starts. The Model tab plays the effect with the model.

use gen6_core::model::Model;
use gen6_core::render::Camera;
use gen6_core::{lz, Garc, SdCard};
use gen6_effect::{Effect, Look, Placed, View};
use std::path::Path;
use std::rc::Rc;

/// The file of the list, in the folder of Gen6 Studio on the SD card.
pub const PATH: &str = "species/idle_effects.csv";

/// The archive of the effects.
const EFFECT_ARCHIVE: usize = 31;

/// The most effects that a list holds: the plugin reads this number of lines.
pub const MAX_ENTRIES: usize = 96;

/// The effect of a species or of one form of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub species: u16,
    /// The form, or -1 for all the forms.
    pub form: i16,
    pub effect: u16,
    /// The frames after which the plugin makes the effect again, or 0.
    pub frames: u16,
    /// The size of the effect, in percent.
    pub size: u16,
    /// The place of the effect from the middle of the Pokémon, in percent of its height.
    pub x: i16,
    pub y: i16,
    pub z: i16,
}

impl Entry {
    /// An entry with the size and the place that the effect has when the user adds it.
    pub fn new(species: u16, form: i16, effect: u16, frames: u16) -> Entry {
        Entry { species, form, effect, frames, size: 100, x: 0, y: 0, z: 0 }
    }
}

/// The list of the effects.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct List {
    pub entries: Vec<Entry>,
}

impl List {
    /// Reads the text of the file. A line that is not valid is skipped.
    pub fn parse(text: &str) -> List {
        let entries = text
            .lines()
            .filter_map(|line| {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    return None;
                }
                let mut parts = line.split(',').map(str::trim);
                let species = parts.next()?.parse::<u16>().ok().filter(|&species| species > 0)?;
                let form = parts.next()?.parse::<i16>().ok().filter(|&form| form >= -1)?;
                let effect = parts.next()?.parse::<u16>().ok()?;
                let frames = parts.next().and_then(|frames| frames.parse::<u16>().ok()).unwrap_or(0);
                let size = parts.next().and_then(|size| size.parse::<u16>().ok()).filter(|&size| size > 0).unwrap_or(100);
                let mut place = || parts.next().and_then(|value| value.parse::<i16>().ok()).unwrap_or(0);
                let (x, y, z) = (place(), place(), place());
                Some(Entry { species, form, effect, frames, size, x, y, z })
            })
            .take(MAX_ENTRIES)
            .collect();
        List { entries }
    }

    /// The text of the file.
    pub fn text(&self) -> String {
        let mut text = String::from("# species,form,effect,frames,size,x,y,z. The form -1 is for all the forms. Gen6 Studio writes this file.\n");
        for entry in &self.entries {
            text.push_str(&format!("{},{},{},{},{},{},{},{}\n", entry.species, entry.form, entry.effect, entry.frames, entry.size, entry.x, entry.y, entry.z));
        }
        text
    }

    /// The entry of a species and a form: the one of the form first, then the one for all the forms. The plugin does the same.
    pub fn find(&self, species: usize, form: usize) -> Option<Entry> {
        let of = |wanted: i16| self.entries.iter().find(|entry| usize::from(entry.species) == species && entry.form == wanted).copied();
        of(i16::try_from(form).ok()?).or_else(|| of(-1))
    }

    /// Gives a species and a form their entry (a new one, or the one that is there). False when the list is full.
    pub fn set(&mut self, entry: Entry) -> bool {
        if let Some(old) = self.entries.iter_mut().find(|old| old.species == entry.species && old.form == entry.form) {
            *old = entry;
            return true;
        }
        if self.entries.len() >= MAX_ENTRIES {
            return false;
        }
        self.entries.push(entry);
        true
    }

    /// Takes away the entry of a species and a form.
    pub fn remove(&mut self, species: u16, form: i16) {
        self.entries.retain(|entry| !(entry.species == species && entry.form == form));
    }
}

/// An effect that the tab plays.
pub struct Played {
    pub number: u16,
    effect: Effect,
    looks: Vec<Look>,
    /// The frames that the effect lasts.
    pub length: f32,
}

/// Reads an effect: the file of the SD card first, then the file of the game.
pub fn load_effect(dump_root: Option<&str>, sd_root: Option<&str>, number: u16) -> Option<Rc<Played>> {
    let from_card = sd_root.and_then(|root| SdCard::open_again(root).ok()).and_then(|sd| sd.read(&format!("effect/{number}.bin")));
    let bytes = match from_card {
        Some(bytes) if lz::is_compressed(&bytes) => lz::decompress(&bytes).ok()?,
        Some(bytes) => bytes,
        None => Garc::open(&gen6_core::archive_path(Path::new(dump_root?), gen6_core::game::Game::current().archive(EFFECT_ARCHIVE)?)).ok()?.first_file_decompressed(usize::from(number))?,
    };
    let effect = Effect::parse(&bytes).ok()?;
    let looks = gen6_effect::looks(&effect);
    let length = gen6_effect::length(&effect);
    Some(Rc::new(Played { number, effect, looks, length }))
}

/// The frame of the effect for a time: the effect starts again after `frames`, or after its length when `frames` is 0.
pub fn frame_at(time: f32, frames: u16, length: f32) -> f32 {
    let period = if frames > 0 { f32::from(frames) } else { length.max(10.0) + 30.0 };
    time % period
}

/// The height of a model, in the units of its file.
pub fn model_height(model: &Model) -> f32 {
    let mut low = f32::MAX;
    let mut high = f32::MIN;
    for mesh in model.meshes.iter().filter(|mesh| !mesh.hidden) {
        for vertex in &mesh.vertices {
            low = low.min(vertex.position[1]);
            high = high.max(vertex.position[1]);
        }
    }
    if low > high { 0.0 } else { high - low }
}

/// Puts the effect over the picture of a model. `pixels` is the picture (RGBA, `side` by `side`, transparent around the model),
/// `frame` is the centre and the size that the picture shows (see `gen6_core::render::frame_of`), `height` is the height of the model.
/// The effect stands in the middle of the model, as it does in a battle, and its size follows the height of the Pokémon.
pub fn over_model(pixels: &[u8], side: usize, camera: &Camera, frame: ([f32; 3], f32), height: f32, played: &Played, entry: &Entry, effect_frame: f32, background: [u8; 3]) -> Vec<u8> {
    let (centre, radius) = frame;
    let mut canvas: Vec<[f32; 3]> = (0..side * side)
        .map(|at| {
            let alpha = f32::from(pixels[at * 4 + 3]) / 255.0;
            std::array::from_fn(|channel| f32::from(pixels[at * 4 + channel]) * alpha + f32::from(background[channel]) * (1.0 - alpha))
        })
        .collect();
    // The picture of the model is orthographic: the point of view is far away, and its distance gives the same size.
    let (sin_yaw, cos_yaw) = camera.yaw.sin_cos();
    let (sin_pitch, cos_pitch) = camera.pitch.sin_cos();
    let right = [-cos_yaw, 0.0, -sin_yaw];
    let up = [sin_pitch * sin_yaw, cos_pitch, -sin_pitch * cos_yaw];
    let forward = [-cos_pitch * sin_yaw, sin_pitch, cos_pitch * cos_yaw];
    let pixels_per_unit = side as f32 * 0.46 / radius * camera.zoom;
    let distance = radius * 60.0;
    let eye = [centre[0] - forward[0] * distance, centre[1] - forward[1] * distance, centre[2] - forward[2] * distance];
    let view = View { eye, right, up, forward, focal: pixels_per_unit * distance / side as f32, near: distance * 0.5 };
    let size = (height * 0.01).max(0.05) * f32::from(entry.size) / 100.0;
    let shift = [f32::from(entry.x), f32::from(entry.y), f32::from(entry.z)].map(|percent| percent / 100.0 * height);
    let origin = [centre[0] + shift[0], centre[1] + shift[1], centre[2] + shift[2]];
    let placed = [Placed { effect: &played.effect, looks: &played.looks, frame: effect_frame, stop: None, origin, axes: gen6_effect::turned_axes([0.0; 3]), scale: [size; 3] }];
    let (seen, _) = gen6_effect::seen(&placed, &view, 1.0);
    gen6_effect::mix(&seen, &view, &mut canvas, None, side, side);
    let mut out = vec![255u8; side * side * 4];
    for (at, color) in canvas.iter().enumerate() {
        for channel in 0..3 {
            out[at * 4 + channel] = color[channel].clamp(0.0, 255.0) as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_goes_to_text_and_back() {
        let mut list = List::default();
        assert!(list.set(Entry::new(25, -1, 723, 120)));
        assert!(list.set(Entry::new(6, 2, 5, 0)));
        assert!(list.set(Entry { size: 250, x: -10, y: 20, z: 5, ..Entry::new(25, -1, 724, 90) }));
        assert_eq!(list.entries.len(), 2);
        assert_eq!(List::parse(&list.text()), list);
    }

    #[test]
    fn the_form_of_a_species_wins_over_all_the_forms() {
        let list = List::parse("# comment\n25,-1,723,120\n25,3,5\nnot a line\n0,0,1,1\n");
        assert_eq!(list.find(25, 0).map(|entry| entry.effect), Some(723));
        assert_eq!(list.find(25, 3).map(|entry| entry.effect), Some(5));
        assert_eq!(list.find(26, 0), None);
        assert_eq!(list.entries.len(), 2);
    }

    #[test]
    fn an_entry_is_removed() {
        let mut list = List::parse("25,0,1,0\n25,1,2,0\n");
        list.remove(25, 0);
        assert_eq!(list.entries.len(), 1);
        assert_eq!(list.find(25, 0), None);
    }

    /// Writes a picture of a species with an effect, for a look: `GEN6_DUMP` is the dump, `IDLE_OUT` the folder of the pictures.
    #[test]
    fn a_model_is_drawn_with_an_effect() {
        let (Ok(root), Ok(out)) = (std::env::var("GEN6_DUMP"), std::env::var("IDLE_OUT")) else { return };
        let garc = Garc::open(&gen6_core::archive_path(Path::new(&root), 8)).unwrap();
        for (species, effect) in [(25usize, 723u16), (6, 723), (382, 5)] {
            let (model, textures) = crate::model_tab::read_game_model(&garc, species, 0).unwrap();
            let by_name = textures.iter().map(|t| (t.name.clone(), t.clone())).collect();
            let camera = Camera::default();
            let frame = gen6_core::render::frame_of(std::slice::from_ref(&model));
            let pixels = gen6_core::render::render(&model, &by_name, &camera, 440, 440);
            let played = load_effect(Some(&root), None, effect).unwrap();
            for step in [10.0f32, 40.0] {
                let entry = Entry { size: 300, y: 10, ..Entry::new(species as u16, 0, effect, 0) };
                let out_pixels = over_model(&pixels, 440, &camera, frame, model_height(&model), &played, &entry, step, [246, 247, 252]);
                image::RgbaImage::from_raw(440, 440, out_pixels).unwrap().save(format!("{out}/idle_{species}_{effect}_{step}.png")).unwrap();
            }
        }
    }

    #[test]
    fn the_effect_starts_again() {
        assert_eq!(frame_at(130.0, 120, 50.0), 10.0);
        assert_eq!(frame_at(100.0, 0, 50.0), 20.0);
    }
}
