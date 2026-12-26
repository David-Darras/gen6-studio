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

//! The Model tab: the 3D model of a species and its pictures (textures).
//!
//! The model files are in the archive 8 (the file 0 lists them, see `variants`). The tab draws the model in the pose of its file, with
//! a point of view that the user turns with the mouse and zooms with the wheel, and lists the pictures that paint it.
//! The drawing is made on the processor (see `gen6_core::render`): the window shows its result as one picture.

use crate::egg_design::{self, Entry as EggEntry, List as EggList};
use crate::idle_effect::{self, Entry as IdleEntry, List as IdleList, Played};
use gen6_core::animation::Look;
use gen6_core::model::{first_bone_name, parse_model, parse_textures, Model, Texture};
use crate::touch_zones;
use gen6_core::motion::{Motion, MotionPack};
use gen6_core::posing::{posed, posed_worlds, rest_worlds};
use gen6_core::render::{frame_of, render, render_framed_at, Camera, render_flat};
use gen6_core::{lz, Bundle, Dump, Garc, SdCard};
use gen6_ui::task::{Outcome, Progress};
use gen6_ui::theme::color;
use gen6_ui::{egui, widget};
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// Where the files of the models come from: the archive 8 of the game, or the folder `species/model` of the SD card (the
/// models of the packs, and the species of the game that a pack gave more models).
pub trait Files {
    /// The file with this number. The file 0 is the list of the models.
    fn get(&self, id: usize) -> Option<Cow<'_, [u8]>>;
}

impl Files for Garc {
    fn get(&self, id: usize) -> Option<Cow<'_, [u8]>> {
        self.first_file(id).map(Cow::Borrowed)
    }
}

/// The model files that Studio wrote on the SD card for the packs (`species/model`): the list `0.raw` and the files `<number>.pc`,
/// each with its size (4 bytes) in front.
pub struct SdModels {
    folder: PathBuf,
    list: Vec<u8>,
}

impl SdModels {
    /// Opens the folder, when it has the list.
    pub fn open(folder: &Path) -> Option<SdModels> {
        let raw = std::fs::read(folder.join("0.raw")).ok()?;
        Some(SdModels { folder: folder.to_path_buf(), list: raw.get(4..)?.to_vec() })
    }

    /// The first slot and the number of slots of a species in the list of the SD card.
    fn entry(&self, species: usize) -> Option<(usize, usize)> {
        let at = species.checked_sub(1)? * 4;
        let entry = self.list.get(at..at + 4)?;
        Some((u16::from_le_bytes([entry[0], entry[1]]) as usize, entry[2] as usize))
    }
}

impl Files for SdModels {
    fn get(&self, id: usize) -> Option<Cow<'_, [u8]>> {
        if id == 0 {
            return Some(Cow::Borrowed(&self.list));
        }
        let bytes = std::fs::read(self.folder.join(format!("{id}.pc"))).ok()?;
        bytes.get(4..).map(|data| Cow::Owned(data.to_vec()))
    }
}

/// The size of the picture of the model, in pixels.
const VIEW_SIZE: usize = 440;
/// The width of a column of cards at the right of the picture, and the space between two columns.
const SIDE_WIDTH: f32 = 380.0;
const COLUMN_GAP: f32 = 12.0;

/// The files of a model, from its first file: the model, then the pictures and the pictures of the shiny colors.
const TEXTURE_OFFSET: usize = 2;
const SHINY_TEXTURE_OFFSET: usize = 3;

/// The face file of a model, from its first file: it holds the endless animation of the flames and the gas.
const FACE_OFFSET: usize = 1;

/// The motion files, from the first file of a model: the battle motions and the Pokémon-Amie motions.
const BATTLE_MOTION_OFFSET: usize = 5;
const AMIE_MOTION_OFFSET: usize = 6;

use gen6_modelport::animate::{motion_name, AMIE_MOTIONS, BATTLE_MOTIONS};

/// The name of a motion without category prefix: the section in the dropdown gives the file.
fn short_motion(battle: bool, index: usize) -> String {
    let names: &[&str] = if battle { &BATTLE_MOTIONS } else { &AMIE_MOTIONS };
    match names.get(index) {
        Some(name) => (*name).to_string(),
        None => format!("Control motion {index}"),
    }
}

/// A model of a species: the normal one, the female one or a form.
#[derive(Clone, Debug, PartialEq)]
pub struct Variant {
    /// The place of the model among the models of the species: 0 is the normal model.
    pub slot: u8,
    /// The first of the 8 files of the model in the archive 8.
    pub file: usize,
    /// The name that the tab shows.
    pub label: String,
    /// True when the files are on the SD card (a model of a pack) and not in the archive.
    pub sd: bool,
}

/// The list of the models of the game is the file 0 of the archive 8: for each species (by its number in the Pokédex),
/// 4 bytes: the place of its first model (u16, the models take 8 files each, after the 3 first files), the number of
/// models (u8), and flags (u8: 2 the species has a female model, 4 it has forms).
fn model_list(archive: &dyn Files, species: usize) -> Option<(usize, usize, u8)> {
    let bytes = archive.get(0)?;
    let at = species.checked_sub(1)? * 4;
    let entry = bytes.get(at..at + 4)?;
    let (first, count, flags) = (u16::from_le_bytes([entry[0], entry[1]]) as usize, entry[2] as usize, entry[3]);
    (count > 0).then_some((first, count, flags))
}

/// The models of a species, from the list of the game. The names come from the file of each model: the number after the
/// name of the species is the form (51 and 52 are the Mega Evolutions and the Primal Reversions).
pub fn variants(archive: &dyn Files, species: usize) -> Vec<Variant> {
    variants_in(archive, species, false)
}

/// The same, for files that are on the SD card when `sd` is true.
fn variants_in(archive: &dyn Files, species: usize, sd: bool) -> Vec<Variant> {
    let Some((first, count, flags)) = model_list(archive, species) else { return Vec::new() };
    (0..count)
        .map(|slot| {
            let mut file = gen6_core::game::Game::model_file(first + slot);
            let name = parts(archive, file).ok().and_then(|p| first_bone_name(p.first()?));
            // A form that shares the model of the species (the sizes of Pumpkaboo and Gourgeist) has no model of its own.
            if name.is_none() {
                file = gen6_core::game::Game::model_file(first);
            }
            let form: Option<u32> = name.and_then(|name| name.split('_').nth(1)?.get(..2)?.parse().ok());
            let label = match (slot, form) {
                (0, _) => "Normal".to_string(),
                (1, _) if flags & 2 != 0 => "Female".to_string(),
                (_, Some(51)) => "Mega Evolution or Primal Reversion".to_string(),
                (_, Some(52)) => "Mega Evolution Y".to_string(),
                // The number after the name of the species is not the form (all the models of Furfrou have the same one):
                // the form is the place of the model, and the female model does not count.
                _ => format!("Form {}", slot - usize::from(flags & 2 != 0)),
            };
            Variant { slot: slot as u8, file, label, sd }
        })
        .collect()
}

/// The models of a species in the files of the SD card.
#[cfg(test)]
pub(crate) fn variants_of_sd(models: &SdModels, species: usize) -> Vec<Variant> {
    variants_in(models, species, true)
}

/// Reads a model of the files for a test.
#[cfg(test)]
pub(crate) fn read_model_for_test(files: &dyn Files, first: usize, shiny: bool) -> Result<(Model, Vec<Texture>), String> {
    read_model(files, first, shiny)
}

/// What an import replaces.
enum Target {
    /// The model of a species or a form of a pack.
    Pack(gen6_pack::Ref, u16),
    /// A model of a species of the game: the species and the slot.
    Game(u16, u8),
}

/// The .glb file that the Model tab exports for the first model of a species of the archive (for the tests).
#[cfg(test)]
pub(crate) fn glb_of_game_model(archive: &Garc, species: usize) -> Result<Vec<u8>, String> {
    let variant = variants(archive, species).into_iter().next().ok_or("The species has no model.")?;
    let (model, textures) = read_model(archive, variant.file, false)?;
    let by_name = textures.iter().map(|t| (t.name.clone(), t.clone())).collect();
    let (battle, amie) = (read_motion_file(archive, variant.file + BATTLE_MOTION_OFFSET), read_motion_file(archive, variant.file + AMIE_MOTION_OFFSET));
    let endless = read_endless(archive, variant.file);
    glb_of(&Loaded { species, form: 0, shiny: false, model, textures, by_name, battle, amie, endless, base_steps: Vec::new(), painted: Vec::new(), base_gpu: Vec::new() }, read_shiny(archive, variant.file))
}

/// The battle motions of the first model of a species of the archive, and the same read from other files (for the tests).
#[cfg(test)]
pub(crate) fn battle_motions_for_test(files: &dyn Files, first: usize) -> Option<MotionPack> {
    read_motions(files, first + BATTLE_MOTION_OFFSET)
}

/// What is loaded: the model of a species and a form, and its pictures.
struct Loaded {
    species: usize,
    form: u8,
    shiny: bool,
    model: Model,
    /// The pictures in the order of the file.
    textures: Vec<Texture>,
    /// The pictures by their name, for the drawing.
    by_name: HashMap<String, Texture>,
    /// The battle motions and the Pokémon-Amie motions, when the files have them.
    battle: Option<MotionFile>,
    amie: Option<MotionFile>,
    /// The animation that goes round and round over every motion.
    endless: Look,
    /// The steps of the materials before the colors of the shiny Pokémon, to change these colors again.
    base_steps: Vec<Vec<gen6_core::model::Stage>>,
    /// The names of the pictures that the user painted.
    painted: Vec<String>,
    /// The drawing of each material as the game has it, to change the shadow again.
    base_gpu: Vec<Option<std::sync::Arc<gen6_core::gpu::Gpu>>>,
}

/// The motion that plays: which file, which one, and the motion itself.
struct Playing {
    battle: bool,
    index: usize,
    motion: Motion,
}

/// The turn of the picture of the Pokédex, from the front: the Pokémon looks to the left, as in the pictures of the game.
const PICTURE_TURN: f32 = 0.5;

/// The state of the Model tab.
pub struct ModelTab {
    archive: Option<Garc>,
    /// The folder of the model files of the packs on the SD card, and what it holds.
    sd_folder: Option<PathBuf>,
    sd_models: Option<SdModels>,
    /// The form of the model that the user chose.
    form: u8,
    shiny: bool,
    /// True to draw the hitbox in red over the model.
    show_box: bool,
    /// True to draw the bones over the model.
    show_skeleton: bool,
    /// True to show a grid in place of the color pictures: it shows where the texture positions of each material put a picture.
    show_uv: bool,
    /// False to draw the model without the effect of its normal maps.
    show_relief: bool,
    /// True to show the touch zones of Pokémon-Amie in place of the colors.
    show_zones: bool,
    /// The zone pictures of the model that is shown, ready to draw, and the zones that it has. Made when they are shown.
    zones: Option<(HashMap<String, Texture>, std::collections::BTreeSet<u8>)>,
    /// The pictures of the model with the grid in place of the colors, and what they were made for.
    uv_pictures: Option<(String, HashMap<String, Texture>)>,
    camera: Camera,
    loaded: Option<Loaded>,
    /// What went wrong when the model was read.
    error: Option<String>,
    /// The drawing of the model, and whether it must be made again.
    picture: Option<egui::TextureHandle>,
    dirty: bool,
    /// The small pictures of the list, by name.
    thumbnails: HashMap<String, egui::TextureHandle>,
    /// The textures that were forgotten: they live on a few frames, because a frame that is being drawn may still use them.
    retired: gen6_ui::retired::Retired,
    /// What happened at the last click: true for a success.
    status: Option<(bool, String)>,
    /// The motion that the model plays, and its frame (the game plays 30 each second).
    playing: Option<Playing>,
    running: bool,
    frame: f32,
    /// The frames since the motion started: the endless animation follows them.
    clock: f32,
    last_tick: Option<std::time::Instant>,
    /// The frame of the picture, from all the poses of the motion: the view does not move while the motion plays.
    focus: Option<([f32; 3], f32)>,
    /// True when the last picture took too long: the pictures of a motion are then drawn without the smoothing.
    slow: bool,
    /// True when the picture on the screen has no smoothing: it is drawn again when the motion stops.
    rough: bool,
    /// The models of the species that the tab shows, and the species.
    variants: Vec<Variant>,
    /// True when the female model of the normal form is shown.
    female: bool,
    /// False when the form of the page has no model of its own and the model that is shown is another one.
    shows_own_model: bool,
    /// The form of the menu at the top of the page.
    top_form: usize,
    variants_of: Option<usize>,
    /// When the list of the models of the SD card was written, at the time of the last reading.
    sd_list_stamp: Option<std::time::SystemTime>,
    /// The import or the reset that runs in a thread.
    job: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    /// The folders of the SD card (the one of Studio) and of the dump, for the import.
    sd_root: Option<String>,
    dump_root: Option<String>,
    /// The change of a motion that the card of the motions proposes.
    change: MotionChange,
    /// The species, the form and the gender of the import that runs, and of the last import that ended well (the page takes it).
    import_for: Option<(usize, usize, bool)>,
    imported: Option<(usize, usize, bool)>,
    /// Asks the user for the file to import: the file window of the system (the tests give a file without it).
    pick_model_file: fn() -> Option<PathBuf>,
    /// The windows that choose the PNG file of a picture to import, and the place of a picture to export.
    pick_picture_file: fn() -> Option<PathBuf>,
    save_picture_file: fn(&str) -> Option<PathBuf>,
    /// The name of the picture that the user clicked in the card "Pictures".
    picture_selected: Option<String>,
    /// The idle effects of the species (the file of the SD card), the effect that plays with the model, and the time of that effect.
    idle_list: Option<IdleList>,
    idle_played: Option<Rc<Played>>,
    idle_time: f32,
    idle_tick: Option<std::time::Instant>,
    idle_status: Option<(bool, String)>,
    egg_list: Option<EggList>,
    egg_status: Option<(bool, String)>,
    /// The glow card: the species and the model, the attack that lights a part (none: no card), and whether the glow stays on.
    glow: Option<(usize, u8, Option<usize>, bool)>,
    /// The glow of the model that is shown, to draw it on the waiting motions when it stays on.
    glow_plan: Option<gen6_core::glow::Plan>,
    /// The card of the hidden parts: the species and the model, and the parts that show while the Pokémon waits.
    shown_parts: Option<(usize, u8, Vec<String>)>,
    /// The card of the settings of the model that is shown.
    settings: Option<crate::model_settings_card::SettingsCard>,
    /// The species that the tab shows.
    shown_species: usize,
}

/// Reads a model with its motions, and the motion that the tab starts with (the first motion of the battle file, else of the Pokémon-Amie
/// file).
fn read_loaded(archive: &dyn Files, file: usize, shiny: bool, species: usize, form: u8) -> Result<(Loaded, Option<Playing>), String> {
    let (mut model, textures) = read_model(archive, file, shiny)?;
    let base_steps = gen6_core::model_settings::steps_of(&model);
    if shiny {
        // The color changes of the file of settings: the shiny flames of Ponyta are blue by them.
        let changes = parts(archive, file + gen6_core::model_settings::FILE_OFFSET).ok().and_then(|p| p.get(1).map(|bytes| gen6_core::model_settings::parse_changes(bytes))).and_then(Result::ok).unwrap_or_default();
        gen6_core::model_settings::shade(&mut model, &base_steps, &changes);
    }
    let by_name = textures.iter().map(|texture| (texture.name.clone(), texture.clone())).collect();
    let (battle, amie) = (read_motion_file(archive, file + BATTLE_MOTION_OFFSET), read_motion_file(archive, file + AMIE_MOTION_OFFSET));
    let idle = [(true, &battle), (false, &amie)].into_iter().find_map(|(is_battle, motions)| {
        let pack = &motions.as_ref()?.pack;
        let index = (0..pack.len()).find(|&i| pack.has(i))?;
        pack.motion(index).ok().map(|motion| Playing { battle: is_battle, index, motion })
    });
    let endless = read_endless(archive, file);
    let base_gpu = model.materials.iter().map(|m| m.gpu.clone()).collect();
    Ok((Loaded { species, form, shiny, model, textures, by_name, battle, amie, endless, base_steps, painted: Vec::new(), base_gpu }, idle))
}

/// The place of the model of a form among the models of a species. A species with a female model has it after the normal model, so the
/// models of its forms are one place later.
/// A grid for each color picture of a model: squares that go from dark to light, red along the first texture position and green along
/// the second one, with a line at each square. The pictures of the model keep their names, so every material draws the grid where it
/// draws its picture; the pictures of the other units (the normal map) stay as they are.
#[cfg(test)]
fn uv_grid_pictures(model: &Model, pictures: &HashMap<String, Texture>) -> HashMap<String, Texture> {
    preview_pictures(model, pictures, true, true)
}

/// The pictures that the view draws: the grid in place of the color pictures (`grid`), and a picture that says nothing in place of the
/// normal maps (`!relief`). The pictures keep their names.
fn preview_pictures(model: &Model, pictures: &HashMap<String, Texture>, grid: bool, relief: bool) -> HashMap<String, Texture> {
    const SIDE: usize = 256;
    const CELLS: usize = 8;
    let mut rgba = Vec::with_capacity(SIDE * SIDE * 4);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let (cell_x, cell_y) = (x * CELLS / SIDE, y * CELLS / SIDE);
            let line = x % (SIDE / CELLS) == 0 || y % (SIDE / CELLS) == 0;
            let light = (cell_x + cell_y) % 2 == 0;
            let factor = if line { 0.15 } else if light { 1.0 } else { 0.7 };
            // The first row is the top of the picture: the green goes up with the second texture position of the file.
            let (red, green) = (x as f32 / SIDE as f32, 1.0 - y as f32 / SIDE as f32);
            rgba.extend([(red * 255.0 * factor) as u8, (green * 255.0 * factor) as u8, (90.0 * factor) as u8, 255]);
        }
    }
    let mut shown = pictures.clone();
    for material in &model.materials {
        if grid {
            if let Some(own) = shown.get_mut(&material.units[0].texture) {
                *own = Texture { name: own.name.clone(), width: SIDE, height: SIDE, rgba: rgba.clone() };
            }
        }
        // A white picture is longer than any direction that a normal map holds: the view reads it as no relief.
        if let (false, Some(unit)) = (relief, material.gpu.as_ref().and_then(|gpu| gpu.lighting.as_ref()).and_then(|lighting| lighting.normal_map)) {
            if let Some(own) = shown.get_mut(&material.units[unit].texture) {
                *own = Texture { name: own.name.clone(), width: 2, height: 2, rgba: vec![255; 16] };
            }
        }
    }
    shown
}

fn wanted_slot(form: usize, has_female: bool, female: bool) -> usize {
    match (form, has_female) {
        (0, true) if female => 1,
        (0, _) => 0,
        (f, true) => f + 1,
        (f, false) => f,
    }
}

/// The file window of the system for a model to import.
fn pick_model_file() -> Option<PathBuf> {
    gen6_ui::dialog::FileDialog::new().set_title("3D model (glTF or GLB)").add_filter("3D model", &["glb", "gltf"]).pick_file()
}

fn pick_picture_file() -> Option<PathBuf> {
    gen6_ui::dialog::FileDialog::new().set_title("Picture of the model (PNG)").add_filter("PNG picture", &["png"]).pick_file()
}

fn save_picture_file(name: &str) -> Option<PathBuf> {
    gen6_ui::dialog::FileDialog::new().set_title("Export the picture").set_file_name(format!("{name}.png")).add_filter("PNG picture", &["png"]).save_file()
}

impl Default for ModelTab {
    fn default() -> Self {
        ModelTab { archive: None, sd_folder: None, sd_models: None, form: 0, shiny: false, show_box: false, show_skeleton: false, show_uv: false, show_relief: true, show_zones: false, zones: None, uv_pictures: None, camera: Camera::default(), loaded: None, error: None, picture: None, dirty: true, rough: false, thumbnails: HashMap::new(), retired: Default::default(), status: None, playing: None, running: false, frame: 0.0, clock: 0.0, last_tick: None, focus: None, slow: false, female: false, shows_own_model: true, top_form: 0, variants: Vec::new(), variants_of: None, sd_list_stamp: None, job: None, sd_root: None, dump_root: None, change: MotionChange::default(), import_for: None, imported: None, pick_model_file, pick_picture_file, save_picture_file, picture_selected: None, idle_list: None, idle_played: None, idle_time: 0.0, idle_tick: None, idle_status: None, egg_list: None, egg_status: None, glow: None, glow_plan: None, shown_parts: None, settings: None, shown_species: 0 }
    }
}

/// The parts of a file of the archive: it is compressed, and it is a bundle.
fn parts(archive: &dyn Files, file: usize) -> Result<Vec<Vec<u8>>, String> {
    let bytes = archive.get(file).ok_or_else(|| format!("The file {file} is missing."))?;
    let bytes = if lz::is_compressed(&bytes) { lz::decompress(&bytes)? } else { bytes.into_owned() };
    let bundle = Bundle::parse(bytes)?;
    Ok((0..bundle.resource_count()).filter_map(|i| bundle.resource(i).map(|part| part.to_vec())).collect())
}

/// Reads the motions of a file of the archive, when it has some.
#[cfg(test)]
fn read_motions(archive: &dyn Files, file: usize) -> Option<MotionPack> {
    read_motion_file(archive, file).map(|motions| motions.pack)
}

/// The motions of a motion file: the moves of the bones, and what each motion changes besides them.
struct MotionFile {
    pack: MotionPack,
    looks: Vec<Look>,
}

fn read_motion_file(archive: &dyn Files, file: usize) -> Option<MotionFile> {
    let parts = parts(archive, file).ok()?;
    let pack = MotionPack::parse(parts.first()?).ok()?;
    let looks = (0..pack.len()).map(|index| Look::read(&parts, index)).collect();
    Some(MotionFile { pack, looks })
}

/// The endless animation of a model, from its first file.
fn read_endless(archive: &dyn Files, first: usize) -> Look {
    parts(archive, first + FACE_OFFSET).map(|parts| Look::read_loop(&parts)).unwrap_or_default()
}

impl Loaded {
    /// The motion file of the battle motions or of the Pokémon-Amie motions.
    fn motions(&self, battle: bool) -> Option<&MotionFile> {
        if battle { self.battle.as_ref() } else { self.amie.as_ref() }
    }

    /// The model at a frame of a motion: the pose of its bones, then the meshes and the materials of that frame. The
    /// endless animation goes over them, with its own count of frames (`clock`).
    fn at(&self, playing: &Playing, frame: f32, clock: f32) -> Option<Model> {
        let file = self.motions(playing.battle)?;
        // The game shows only whole frames. Between two of them, some joints turn the wrong way.
        let frame = frame.floor();
        let mut moved = posed(&self.model, &file.pack, &playing.motion.pose(file.pack.joints.len(), frame));
        if let Some(look) = file.looks.get(playing.index) {
            look.apply(&mut moved, frame);
        }
        if self.endless.length > 0.0 {
            self.endless.apply(&mut moved, clock % self.endless.length);
        }
        Some(moved)
    }
}

/// The files of a model of a pack, as the page Packs reads them (the 8 files of a model, see `gen6_pack::Pack::read_model`).
struct PackFiles<'a>(&'a [Vec<u8>]);

impl Files for PackFiles<'_> {
    fn get(&self, id: usize) -> Option<Cow<'_, [u8]>> {
        self.0.get(id).map(|bytes| Cow::Borrowed(bytes.as_slice()))
    }
}

/// Reads a model of a pack from its 8 files: the model and its pictures.
pub fn read_pack_model(files: &[Vec<u8>]) -> Result<(Model, Vec<Texture>), String> {
    read_model(&PackFiles(files), 0, false)
}

/// Reads the model of a species of the game (the archive 8) for a slot of its list: the model and its pictures.
pub fn read_game_model(archive: &Garc, species: usize, slot: u8) -> Result<(Model, Vec<Texture>), String> {
    let variant = variants(archive, species).into_iter().find(|v| v.slot == slot).ok_or_else(|| format!("The species {species} has no model in the slot {slot}."))?;
    read_model(archive, variant.file, false)
}

/// Reads the model of a file and its pictures.
fn read_model(archive: &dyn Files, first: usize, shiny: bool) -> Result<(Model, Vec<Texture>), String> {
    let model = parse_model(parts(archive, first)?.first().ok_or("The file of the model has no part.")?)?;
    let offset = if shiny { SHINY_TEXTURE_OFFSET } else { TEXTURE_OFFSET };
    let textures = parts(archive, first + offset)?.first().map(|bytes| parse_textures(bytes)).transpose()?.unwrap_or_default();
    Ok((model, textures))
}

/// The .glb file of a loaded model: its meshes, its skeleton and its motions (one clip for each motion of the files).
/// The model and the pictures of the shiny color of a model of the files.
fn read_shiny(files: &dyn Files, first: usize) -> Option<(Model, HashMap<String, Texture>)> {
    let (mut model, textures) = read_model(files, first, true).ok()?;
    let steps = gen6_core::model_settings::steps_of(&model);
    let changes = parts(files, first + gen6_core::model_settings::FILE_OFFSET).ok().and_then(|p| p.get(1).map(|bytes| gen6_core::model_settings::parse_changes(bytes))).and_then(Result::ok).unwrap_or_default();
    gen6_core::model_settings::shade(&mut model, &steps, &changes);
    Some((model, textures.into_iter().map(|texture| (texture.name.clone(), texture)).collect()))
}

fn glb_of(loaded: &Loaded, shiny: Option<(Model, HashMap<String, Texture>)>) -> Result<Vec<u8>, String> {
    let mut clips = Vec::new();
    for (battle, file) in [(true, &loaded.battle), (false, &loaded.amie)] {
        let Some(MotionFile { pack, .. }) = file else { continue };
        for index in (0..pack.len()).filter(|&i| pack.has(i)) {
            let Ok(motion) = pack.motion(index) else { continue };
            let frames = crate::model_export::motion_frames(&loaded.model, pack, &motion);
            clips.push(crate::model_export::Clip { name: motion_name(battle, index), frames });
        }
    }
    crate::model_export::glb_with_shiny(&loaded.model, &loaded.by_name, &clips, shiny.as_ref().map(|(model, textures)| (model, textures)))
}

/// The .glb file of the model that starts at a file: the model, its pictures and its motions.
pub(crate) fn glb_of_files(files: &dyn Files, species: usize, slot: u8, first: usize) -> Result<Vec<u8>, String> {
    let (model, textures) = read_model(files, first, false)?;
    let by_name = textures.iter().map(|texture| (texture.name.clone(), texture.clone())).collect();
    let (battle, amie) = (read_motion_file(files, first + BATTLE_MOTION_OFFSET), read_motion_file(files, first + AMIE_MOTION_OFFSET));
    let endless = read_endless(files, first);
    glb_of(&Loaded { species, form: slot, shiny: false, model, textures, by_name, battle, amie, endless, base_steps: Vec::new(), painted: Vec::new(), base_gpu: Vec::new() }, read_shiny(files, first))
}

/// The names of the changes of a motion, and what the number of each one means.
const CHANGES: [(&str, &str); 5] = [
    ("Speed", "2 is twice as fast, 0.5 twice as slow."),
    ("Size of the movements", "0.5 moves half as much, 1.5 half as much again."),
    ("Smooth the loop", "The end goes back to the start without a jump."),
    ("Sway", "The bones with this text in their name follow late, like a soft tail. The number is the stiffness, 0 to 1."),
    ("Copy another motion", "This motion becomes the one that is chosen here."),
];

/// What the row of the changes of a motion holds.
struct MotionChange {
    kind: usize,
    speed: f32,
    size: f32,
    stiffness: f32,
    bones: String,
    from: (bool, usize),
}

impl Default for MotionChange {
    fn default() -> Self {
        MotionChange { kind: 0, speed: 1.5, size: 0.7, stiffness: 0.3, bones: "tail".to_string(), from: (true, 0) }
    }
}

/// The row that changes the motion that plays. Gives the change when the user asks for it.
fn change_row(ui: &mut egui::Ui, change: &mut MotionChange, motion: (bool, usize), entries: &[(bool, usize)]) -> Option<(bool, usize, gen6_modelport::edit::Edit)> {
    use gen6_modelport::edit::Edit;
    let mut asked = None;
    ui.horizontal(|ui| {
        let values: Vec<usize> = (0..CHANGES.len()).collect();
        let combo = gen6_ui::menu::ComboBox::from_id_salt("motion_change").width(150.0).selected_text(CHANGES[change.kind].0).show_ui(ui, |ui| {
            for (kind, (name, _)) in CHANGES.iter().enumerate() {
                if gen6_ui::widget::menu_row(ui, change.kind == kind, *name).clicked() {
                    change.kind = kind;
                }
            }
        });
        gen6_ui::focus::combo_arrows(ui, &combo.response, &mut change.kind, &values);
        match change.kind {
            0 => {
                widget::decimal(ui, &mut change.speed, 0.1, 0.1..=4.0);
            }
            1 => {
                widget::decimal(ui, &mut change.size, 0.1, 0.0..=2.0);
            }
            3 => {
                let field = ui.add(egui::TextEdit::singleline(&mut change.bones).desired_width(70.0));
                widget::register_focusable(ui, field.id, field.rect);
                widget::decimal(ui, &mut change.stiffness, 0.05, 0.05..=1.0);
            }
            4 => {
                // Only a motion of the same file can be copied.
                let others: Vec<(bool, usize)> = entries.iter().copied().filter(|e| e.0 == motion.0 && e.1 != motion.1).collect();
                if !others.contains(&change.from) {
                    change.from = others.first().copied().unwrap_or(motion);
                }
                let combo = gen6_ui::menu::ComboBox::from_id_salt("motion_copy").width(150.0).height(300.0).selected_text(short_motion(change.from.0, change.from.1)).show_ui(ui, |ui| {
                    for &(battle, index) in &others {
                        if gen6_ui::widget::menu_row(ui, change.from == (battle, index), short_motion(battle, index)).clicked() {
                            change.from = (battle, index);
                        }
                    }
                });
                gen6_ui::focus::combo_arrows(ui, &combo.response, &mut change.from, &others);
            }
            _ => {}
        }
        if widget::button(ui, "Apply") {
            let edit = match change.kind {
                0 => Edit::Speed(f64::from(change.speed)),
                1 => Edit::Size(f64::from(change.size)),
                2 => Edit::SmoothLoop,
                3 => Edit::Sway(f64::from(change.stiffness)),
                _ => Edit::CopyFrom(change.from.1),
            };
            asked = Some((motion.0, motion.1, edit));
        }
    });
    ui.label(widget::hint(CHANGES[change.kind].1));
    asked
}

/// The species and the slot of the name of a model file of an export, as in `pm0025_0.glb`.
fn named(path: &Path) -> Option<(usize, u8)> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    if extension != "glb" && extension != "gltf" {
        return None;
    }
    let (species, slot) = path.file_stem()?.to_str()?.strip_prefix("pm")?.split_once('_')?;
    Some((species.parse().ok()?, slot.parse().ok()?))
}

/// A number of an idle effect that the card changes as a whole number.
trait IdleNumber {
    fn get(&self) -> i32;
    fn set(&mut self, value: i32);
}

impl IdleNumber for u16 {
    fn get(&self) -> i32 {
        i32::from(*self)
    }
    fn set(&mut self, value: i32) {
        *self = value.clamp(0, i32::from(u16::MAX)) as u16;
    }
}

impl IdleNumber for i16 {
    fn get(&self) -> i32 {
        i32::from(*self)
    }
    fn set(&mut self, value: i32) {
        *self = value.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
    }
}

impl ModelTab {
    /// Chooses the gender that the card shows: a form that belongs to a gender shows the assets of that gender.
    pub fn set_female(&mut self, female: bool) {
        self.female = female;
    }

    /// Opens the archive of a dump.
    pub fn open(&mut self, dump: &Dump) {
        self.dump_root = Some(dump.root().to_string_lossy().to_string());
        self.archive = Garc::open(&dump.archive(8)).ok();
        self.sd_models = self.sd_folder.as_deref().and_then(SdModels::open);
        self.variants_of = None;
        self.loaded = None;
        self.forget_textures();
    }

    /// Forgets the small pictures of the list.
    fn forget_thumbnails(&mut self) {
        for (_, thumbnail) in self.thumbnails.drain() {
            self.retired.keep(thumbnail);
        }
    }

    /// Forgets the picture of the model and the small pictures: they are kept for a few frames before they are destroyed.
    fn forget_textures(&mut self) {
        if let Some(picture) = self.picture.take() {
            self.retired.keep(picture);
        }
        for (_, thumbnail) in self.thumbnails.drain() {
            self.retired.keep(thumbnail);
        }
    }

    /// Tells the tab where the SD card of Studio is: the import writes the packs there.
    pub fn set_sd_root(&mut self, root: Option<String>) {
        self.sd_root = root;
    }

    /// Tells the tab where the model files of the packs are (`species/model` of the SD card): they are read again when the
    /// folder changes or when `changed` is true (a pack was installed).
    pub fn set_sd_folder(&mut self, folder: Option<PathBuf>, changed: bool) {
        // Another page can write the list again (a pack that the user installs) and leave this page no other sign.
        let stamp = folder.as_deref().and_then(|folder| std::fs::metadata(folder.join("0.raw")).and_then(|list| list.modified()).ok());
        if self.sd_folder != folder || self.sd_list_stamp != stamp || changed {
            self.sd_list_stamp = stamp;
            self.sd_models = folder.as_deref().and_then(SdModels::open);
            self.sd_folder = folder;
            self.variants_of = None;
            self.loaded = None;
            self.forget_textures();
        }
    }

    /// Reads the model files of the SD card again: they changed.
    pub fn files_changed(&mut self) {
        let folder = self.sd_folder.clone();
        self.set_sd_folder(folder, true);
    }

    /// A tab that is not drawn, to work on all the models: the files of the dump and of the SD card.
    fn of_files(dump: &Dump, sd: Option<&SdCard>) -> ModelTab {
        let mut tab = ModelTab::default();
        tab.sd_folder = sd.map(|sd| sd.models_folder());
        tab.sd_root = sd.map(|sd| sd.root().to_string_lossy().to_string());
        tab.open(dump);
        tab
    }

    /// The .glb file of the model of a species in a slot, as "Export" writes it. None when the species has no model there.
    pub fn glb(&self, species: usize, slot: u8) -> Option<Result<Vec<u8>, String>> {
        let variant = self.models_of(species).into_iter().find(|v| v.slot == slot)?;
        let files = self.files_of(variant.sd)?;
        Some(glb_of_files(files, species, slot, variant.file))
    }

    /// Writes every model as a .glb file in a folder of the computer.
    pub fn export_all(dump: &Dump, sd: Option<&SdCard>, folder: &Path, progress: &Progress) -> Outcome {
        let tab = ModelTab::of_files(dump, sd);
        let species = crate::extras::species_ids();
        progress.set_total(species.len());
        let (mut written, mut problems) = (0, Vec::new());
        'species: for number in species {
            // One model at a time is in memory.
            for variant in tab.models_of(number) {
                if progress.stopped() {
                    break 'species;
                }
                let Some(files) = tab.files_of(variant.sd) else { continue };
                let name = format!("pm{number:04}_{}.glb", variant.slot);
                match glb_of_files(files, number, variant.slot, variant.file) {
                    Ok(bytes) => {
                        let path = folder.join(name);
                        std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
                        written += 1;
                    }
                    Err(message) => problems.push(format!("{name}: {message}")),
                }
            }
            if !progress.step() {
                break;
            }
        }
        match problems.first() {
            None => Ok(format!("{written} models written.")),
            Some(first) => Err(format!("{written} models written. {} model(s) failed, the first one: {first}", problems.len())),
        }
    }

    /// Imports the model files of a folder that the names give a place to. A file that is the same as an export of now changes
    /// nothing.
    pub fn import_all(dump: &Dump, sd: &SdCard, folder: &Path, progress: &Progress) -> Outcome {
        let mut tab = ModelTab::of_files(dump, Some(sd));
        let (sd_root, dump_root) = (sd.root().to_string_lossy().to_string(), dump.root().to_string_lossy().to_string());
        let mut files: Vec<PathBuf> = std::fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))?.flatten().map(|entry| entry.path()).filter(|path| named(path).is_some()).collect();
        files.sort();
        progress.set_total(files.len());
        let (mut changed, mut problems) = (0, Vec::new());
        for path in &files {
            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let done = (|| -> Result<bool, String> {
                let (species, slot) = named(path).ok_or("a wrong name")?;
                let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
                match tab.glb(species, slot) {
                    Some(Ok(now)) if now == bytes => return Ok(false),
                    Some(_) => {}
                    None => return Err("the species has no model in this place".into()),
                }
                let variants = tab.models_of(species);
                let has_female = variants.iter().any(|v| v.slot == 1 && v.label == "Female");
                let form = if species <= crate::SPECIES.len() && has_female && slot > 0 { slot - 1 } else { slot };
                (tab.variants, tab.form, tab.shows_own_model, tab.top_form) = (variants, slot, true, usize::from(form));
                let (target, model_name) = tab.import_target(species).ok_or("this model cannot be replaced")?;
                let file = path.clone();
                let request = match target {
                    Target::Pack(species, form) => crate::model_import::Request::Import { file, species, form, model_name, scale: 1.0 },
                    Target::Game(species, slot) => crate::model_import::Request::ImportGame { file, species, slot, model_name, scale: 1.0 },
                };
                // The model of a species or a form of a pack also changes the table of the species.
                let table_changes = matches!(request, crate::model_import::Request::Import { .. });
                crate::model_import::run(&sd_root, &dump_root, &request)?;
                if table_changes {
                    crate::extras::invalidate();
                    crate::extras::refresh(Some(sd));
                }
                // The files of the SD card are new.
                tab.set_sd_folder(Some(sd.models_folder()), true);
                Ok(true)
            })();
            match done {
                Ok(true) => changed += 1,
                Ok(false) => {}
                Err(message) => problems.push(format!("{name}: {message}")),
            }
            if !progress.step() {
                break;
            }
        }
        match problems.first() {
            None => Ok(format!("{changed} models changed.")),
            Some(first) => Err(format!("{changed} models changed. {} file(s) were not taken, the first one: {first}", problems.len())),
        }
    }

    /// The files that a variant is read from.
    fn files_of(&self, sd: bool) -> Option<&dyn Files> {
        if sd {
            self.sd_models.as_ref().map(|m| m as &dyn Files)
        } else {
            self.archive.as_ref().map(|a| a as &dyn Files)
        }
    }

    /// The models of a species: the models of the game, or the models that the packs gave (a species of a pack, or more models for a
    /// species of the game: the list of the SD card then has the whole list of that species).
    fn models_of(&self, species: usize) -> Vec<Variant> {
        let Some(archive) = &self.archive else { return Vec::new() };
        if species > crate::SPECIES.len() {
            return self.pack_models(species);
        }
        if let Some(sd) = &self.sd_models {
            let game = model_list(archive, species).map(|(first, count, _)| (first, count));
            if sd.entry(species).is_some_and(|entry| Some(entry) != game && entry.1 > 0) {
                return variants_in(sd, species, true);
            }
        }
        variants(archive, species)
    }

    /// The models of a species of a pack: the model of the species, and the models of its forms.
    fn pack_models(&self, species: usize) -> Vec<Variant> {
        let mut entries: Vec<(u8, u16)> = Vec::new();
        if let Some(model_form) = crate::extras::model_form(species, 0) {
            entries.push((0, model_form));
        }
        for form in crate::extras::pack_forms(species) {
            if form.model_form != 0 {
                entries.push((form.form as u8, form.model_form));
            }
        }
        let (Some(archive), sd) = (&self.archive, &self.sd_models) else { return Vec::new() };
        entries
            .into_iter()
            .filter_map(|(slot, model_form)| {
                let label = if slot == 0 { "Normal".to_string() } else { format!("Form {slot}") };
                if model_form & 0x8000 != 0 {
                    // The model of a species of the game.
                    let own = variants(archive, (model_form & 0x7FFF) as usize).into_iter().next()?;
                    return Some(Variant { slot, label, ..own });
                }
                // A form of a carrier species (Victini 494, then Volcanion 721), in the models of the SD card.
                let sd = sd.as_ref()?;
                let carrier = [494usize, 721].get((model_form / 256) as usize).copied()?;
                let first = sd.entry(carrier)?.0 + (model_form % 256) as usize;
                Some(Variant { slot, file: gen6_core::game::Game::model_file(first), label, sd: true })
            })
            .collect()
    }

    /// Reads the model of the species if it is not the one that is loaded.
    fn load(&mut self, species: usize, form: u8) {
        let same = self.loaded.as_ref().is_some_and(|l| l.species == species && l.form == form && l.shiny == self.shiny);
        if same {
            return;
        }
        let only_shiny = self.loaded.as_ref().is_some_and(|l| l.species == species && l.form == form);
        self.forget_thumbnails();
        self.zones = None;
        self.dirty = true;
        self.error = None;
        let Some(variant) = self.variants.iter().find(|v| v.slot == form).cloned() else {
            self.loaded = None;
            return;
        };
        let Some(archive) = self.files_of(variant.sd) else {
            self.loaded = None;
            self.error = Some("The model files of the packs are not on the SD card: install the pack again in the page Packs.".into());
            return;
        };
        let file = variant.file;
        match read_loaded(archive, file, self.shiny, species, form) {
            Ok((loaded, idle)) => {
                self.loaded = Some(loaded);
                if !variant.sd {
                    self.paint_pictures();
                }
                self.reshade();
                // When loading a new model or form, start in its idle motion, with the whole model in the picture. The frame
                // comes from the model, so it is chosen after the model is in place.
                if !only_shiny {
                    self.slow = false;
                    self.camera.zoom = 1.0;
                    self.playing = idle;
                    self.running = self.playing.is_some();
                    self.frame = 0.0;
                    self.clock = 0.0;
                    self.last_tick = None;
                    self.refocus();
                }
            }
            Err(message) => {
                self.loaded = None;
                self.error = Some(message);
            }
        }
    }

    /// Reads the zone pictures of the model that is shown, when they are asked and not yet read.
    fn read_zones(&mut self) {
        if !self.show_zones || self.zones.is_some() {
            return;
        }
        let Some(loaded) = &self.loaded else { return };
        let Some(variant) = self.variants.iter().find(|v| v.slot == loaded.form) else { return };
        let Some(archive) = self.files_of(variant.sd) else { return };
        let zones: HashMap<String, Texture> = parts(archive, variant.file + touch_zones::FILE_OFFSET)
            .unwrap_or_default()
            .iter()
            .flat_map(|part| parse_textures(part).unwrap_or_default())
            .filter(|texture| texture.name.ends_with(touch_zones::SUFFIX))
            .map(|texture| (texture.name.clone(), texture))
            .collect();
        self.zones = Some(touch_zones::pictures(&loaded.model, &zones));
        self.dirty = true;
    }

    /// Draws the tab. `form` is the form of the species that the page shows: the model of that form is shown first.
    pub fn ui(&mut self, ui: &mut egui::Ui, species: usize, form: usize) {
        self.retired.tick(ui.ctx());
        self.poll_job(ui.ctx());
        if self.archive.is_none() {
            return;
        }
        if self.variants_of != Some(species) {
            self.variants = self.models_of(species);
            self.variants_of = Some(species);
        }
        self.shown_species = species;
        self.read_idle_list();
        let available = self.variants.clone();
        if available.is_empty() {
            ui.label(widget::hint("This species has no model in the archive and in the packs."));
            return;
        }
        // The model follows the form of the menu at the top of the page. A species with a female model has it after the normal model, so
        // the models of its forms are one place later.
        let has_female = available.iter().any(|v| v.slot == 1 && v.label == "Female");
        let wanted = wanted_slot(form, has_female, self.female);
        let own = available.iter().find(|v| v.slot as usize == wanted);
        // A form that has no model of its own (a new form) shows the first model, and an import gives it a model of its own.
        self.shows_own_model = own.is_some();
        self.top_form = form;
        self.form = own.or(available.first()).map_or(0, |v| v.slot);
        self.load(species, self.form);
        self.read_zones();
        // Three columns when the window has the room: the picture with what plays and paints the model, the model and what goes
        // with it, then its colors and numbers. A narrower window has the two groups of cards in one column.
        let wide = ui.available_width() >= VIEW_SIZE as f32 + 2.0 * (SIDE_WIDTH + COLUMN_GAP);
        // The page scrolls only in a window that is too small for it.
        egui::ScrollArea::both().id_salt("model_page").auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = COLUMN_GAP;
                // The place of the picture. Its column is drawn after the others: the focus of the keys starts on the first widget
                // that is drawn, which is in the card "Model".
                let left = ui.cursor().min;
                ui.add_space(VIEW_SIZE as f32 + COLUMN_GAP);
                column(ui, SIDE_WIDTH, |ui| {
                    self.side(ui, species, &available);
                    if !wide {
                        self.settings_card(ui, species);
                    }
                });
                if wide {
                    column(ui, SIDE_WIDTH, |ui| self.settings_card(ui, species));
                }
                let place = egui::Rect::from_min_size(left, egui::vec2(VIEW_SIZE as f32, f32::INFINITY));
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(place).layout(egui::Layout::top_down(egui::Align::Min)), |ui| {
                    self.view(ui);
                    ui.add_space(8.0);
                    self.motions(ui);
                });
            });
        });
    }

    /// The picture of the model: the mouse turns it, the wheel zooms.
    fn view(&mut self, ui: &mut egui::Ui) {
        let (rect, response) = ui.allocate_exact_size(egui::vec2(VIEW_SIZE as f32, VIEW_SIZE as f32), egui::Sense::click_and_drag());
        if response.double_clicked() {
            let outline = self.camera.outline;
            self.camera = Camera { outline, ..Camera::default() };
            self.dirty = true;
        }
        if response.dragged() {
            let delta = response.drag_delta();
            self.camera.yaw += delta.x * 0.012;
            self.camera.pitch = (self.camera.pitch + delta.y * 0.012).clamp(-1.4, 1.4);
            self.dirty = true;
        }
        if response.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            // The wheel zooms the model only: the page must not scroll at the same time.
            ui.input_mut(|i| {
                i.smooth_scroll_delta = egui::Vec2::ZERO;
                i.raw_scroll_delta = egui::Vec2::ZERO;
            });
            if scroll != 0.0 {
                self.camera.zoom = (self.camera.zoom * (1.0 + scroll * 0.002)).clamp(0.3, 6.0);
                self.dirty = true;
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        // The motion goes on with the time.
        let now = std::time::Instant::now();
        if let (true, Some(playing)) = (self.running, &self.playing) {
            let seconds = self.last_tick.map_or(0.0, |t| now.duration_since(t).as_secs_f32().min(0.25));
            self.frame += seconds * 30.0;
            self.clock += seconds * 30.0;
            let length = playing.motion.frames.max(1) as f32;
            if self.frame >= length {
                self.frame %= length;
            }
            self.dirty = true;
            ui.ctx().request_repaint();
        }
        self.last_tick = Some(now);
        let idle = self.advance_idle(ui, now);
        // The picture has one pixel for each pixel of the screen: a picture that the screen makes bigger shows steps.
        let scale = ui.ctx().pixels_per_point();
        let size = (VIEW_SIZE as f32 * scale).round() as usize;
        if self.dirty || self.picture.as_ref().map_or(true, |picture| picture.size()[0] != size) || (self.rough && !self.running) {
            self.rough = false;
            if let Some(loaded) = &self.loaded {
                // The grid is made again when another model is shown.
                let kind = format!("{}/{}/{}/{}/{}/{}/{}", loaded.species, loaded.form, loaded.shiny, loaded.by_name.len(), loaded.model.materials.len(), self.show_uv, self.show_relief);
                if !self.show_uv && self.show_relief {
                    self.uv_pictures = None;
                } else if self.uv_pictures.as_ref().map_or(true, |(made_for, _)| *made_for != kind) {
                    self.uv_pictures = Some((kind, preview_pictures(&loaded.model, &loaded.by_name, self.show_uv, self.show_relief)));
                }
                let shown_pictures = self.uv_pictures.as_ref().map_or(&loaded.by_name, |(_, pictures)| pictures);
                let mut moved = self.playing.as_ref().and_then(|playing| loaded.at(playing, self.frame, self.clock));
                // The glow that stays on is shown when the Pokémon waits: on the waiting motions and when no motion plays.
                if let (Some(plan), Some((species, slot, _, true))) = (&self.glow_plan, self.glow) {
                    let waits = self.playing.as_ref().map_or(true, |playing| playing.battle && playing.index < 3);
                    if waits && loaded.species == species && loaded.form == slot {
                        match moved.as_mut() {
                            Some(model) => plan.show(model),
                            None => {
                                let mut model = loaded.model.clone();
                                plan.show(&mut model);
                                moved = Some(model);
                            }
                        }
                    }
                }
                // The hidden parts that stay are shown when the Pokémon waits, like the glow.
                if let Some((species, slot, nodes)) = &self.shown_parts {
                    let waits = self.playing.as_ref().map_or(true, |playing| playing.battle && playing.index < 3);
                    if waits && loaded.species == *species && loaded.form == *slot && !nodes.is_empty() {
                        gen6_core::idle_parts::show(moved.get_or_insert_with(|| loaded.model.clone()), nodes);
                    }
                }
                let zones = self.zones.as_ref().filter(|_| self.show_zones);
                let (pixels, frame, height) = match moved {
                    Some(moved) => {
                        let start = std::time::Instant::now();
                        let frame = self.focus.unwrap_or_else(|| frame_of(std::slice::from_ref(&moved)));
                        self.rough = self.slow && self.running;
                        let pixels = match zones {
                            Some((pictures, _)) => render_flat(&moved, pictures, &self.camera, frame, size, size),
                            None => render_framed_at(&moved, shown_pictures, &self.camera, frame, size, size, if self.rough { 1 } else { 2 }),
                        };
                        // A motion with pictures that take too long (the gas of Gastly and Koffing) loses the smoothing, and
                        // gets it again when the pictures are fast enough for it (it costs about four times as much).
                        let took = start.elapsed().as_millis();
                        if self.running {
                            self.slow = if self.rough { took > 40 } else { took > 160 };
                        }
                        (pixels, frame, idle_effect::model_height(&moved))
                    }
                    _ => {
                        let frame = frame_of(std::slice::from_ref(&loaded.model));
                        let pixels = match zones {
                            Some((pictures, _)) => render_flat(&loaded.model, pictures, &self.camera, frame, size, size),
                            None => render(&loaded.model, shown_pictures, &self.camera, size, size),
                        };
                        (pixels, frame, idle_effect::model_height(&loaded.model))
                    }
                };
                // The idle effect plays with the model.
                let pixels = match (&self.idle_played, idle) {
                    (Some(played), Some(entry)) if !self.show_zones => {
                        let at = idle_effect::frame_at(self.idle_time, entry.frames, played.length);
                        let surface = color::surface();
                        idle_effect::over_model(&pixels, size, &self.camera, frame, height, played, &entry, at, [surface.r(), surface.g(), surface.b()])
                    }
                    _ => pixels,
                };
                let mut pixels = pixels;
                if let (true, Some(card)) = (self.show_box, &self.settings) {
                    let numbers = card.numbers();
                    gen6_core::render::draw_box(&mut pixels, size, &self.camera, frame, numbers.box_min, numbers.box_max, [230, 30, 30]);
                }
                if self.show_skeleton {
                    let bones = &loaded.model.bones;
                    let worlds = match self.playing.as_ref().and_then(|playing| Some((playing, loaded.motions(playing.battle)?))) {
                        Some((playing, file)) => posed_worlds(&loaded.model, &file.pack, &playing.motion.pose(file.pack.joints.len(), self.frame.floor())),
                        None => rest_worlds(bones),
                    };
                    let places: Vec<[f32; 3]> = worlds.iter().map(|world| world.point([0.0; 3])).collect();
                    let parents: Vec<Option<usize>> = bones.iter().map(|bone| bone.parent).collect();
                    gen6_core::render::draw_skeleton(&mut pixels, size, &self.camera, frame, &places, &parents);
                }
                let image = egui::ColorImage::from_rgba_unmultiplied([size, size], &pixels);
                if let Some(old) = self.picture.take() {
                    self.retired.keep(old);
                }
                self.picture = Some(gen6_ui::textures::load(ui.ctx(), "species_model_view", image, egui::TextureOptions::LINEAR));
            }
            self.dirty = false;
        }
        let painter = ui.painter();
        painter.rect_filled(rect, egui::Rounding::same(10.0), color::surface());
        painter.rect_stroke(rect, egui::Rounding::same(10.0), egui::Stroke::new(1.0_f32, color::border()));
        if let (Some(texture), Some(_)) = (&self.picture, &self.loaded) {
            let full = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            // On whole pixels of the screen, so that no pixel is mixed with its neighbor.
            let corner = ((rect.min.to_vec2() * scale).round() / scale).to_pos2();
            painter.image(texture.id(), egui::Rect::from_min_size(corner, egui::Vec2::splat(size as f32 / scale)), full, egui::Color32::WHITE);
        }
        if let Some(message) = &self.error {
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, message, egui::FontId::proportional(14.0), color::ROSE);
        }
    }

    /// The model: its form, its colors and its files, then what goes with it (effect, Egg, glow).
    fn side(&mut self, ui: &mut egui::Ui, species: usize, available: &[Variant]) {
        widget::card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(widget::title("Model"));
            // The form is the one of the menu at the top of the page. Only the female model of the normal form has a choice of its own
            // (a form that belongs to the females shows it, and has no choice).
            if self.form <= 1 && available.iter().any(|v| v.slot == 1 && v.label == "Female") {
                widget::checkbox(ui, &mut self.female, "Female model").on_hover_text("Shows the female model of the normal form.");
            }
            ui.horizontal_wrapped(|ui| {
                if widget::checkbox(ui, &mut self.shiny, "Shiny").changed() {
                    self.dirty = true;
                }
                if widget::checkbox(ui, &mut self.camera.outline, "Outline").changed() {
                    self.dirty = true;
                }
                if widget::checkbox(ui, &mut self.show_box, "Hitbox").on_hover_text("Draws the hitbox in red (set in Colors and numbers).").changed() {
                    self.dirty = true;
                }
                if widget::checkbox(ui, &mut self.show_uv, "UV grid").on_hover_text("Shows a grid in place of the color pictures. The red goes up along the first texture position and the green along the second one, so a mirrored or stretched part is easy to see. The normal map keeps its effect.").changed() {
                    self.dirty = true;
                }
                if widget::checkbox(ui, &mut self.show_relief, "Relief").on_hover_text("Shows the relief that the normal maps give to the light. Off, the surface is smooth.").changed() {
                    self.dirty = true;
                }
                if widget::checkbox(ui, &mut self.show_skeleton, "Skeleton").on_hover_text("Draws the bones of the model, and a point at each one.").changed() {
                    self.dirty = true;
                }
                if widget::checkbox(ui, &mut self.show_zones, "Touch zones").on_hover_text("Colors the model by the parts that Pokémon-Amie knows when the player pets it.").changed() {
                    self.dirty = true;
                }
            });
            self.actions_row(ui, species);
        });
        if let Some((ok, message)) = &self.status {
            ui.label(egui::RichText::new(message).color(if *ok { color::GREEN } else { color::ROSE }).size(13.5));
        }
        ui.add_space(8.0);
        self.zone_card(ui);
        self.idle_card(ui, species);
        ui.add_space(8.0);
        self.egg_card(ui, species);
        ui.add_space(8.0);
        self.glow_card(ui, species);
        self.parts_card(ui, species);
        self.pictures(ui);
    }

    /// The legend of the touch zones: the zones of the model that is shown, each with its color and what it does.
    fn zone_card(&mut self, ui: &mut egui::Ui) {
        if !self.show_zones {
            return;
        }
        let Some((_, present)) = &self.zones else { return };
        widget::card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(widget::title("Touch zones"));
            let known: Vec<&touch_zones::Zone> = present.iter().filter_map(|&number| touch_zones::ZONES.get(usize::from(number))).collect();
            if known.is_empty() {
                ui.label(widget::hint("This model has no touch zones."));
            }
            for zone in known {
                ui.horizontal(|ui| {
                    let (swatch, _) = ui.allocate_exact_size(egui::Vec2::splat(14.0), egui::Sense::hover());
                    ui.painter().rect_filled(swatch, egui::Rounding::same(3.0), egui::Color32::from_rgb(zone.color[0], zone.color[1], zone.color[2]));
                    ui.painter().rect_stroke(swatch, egui::Rounding::same(3.0), egui::Stroke::new(1.0_f32, color::border()));
                    ui.label(zone.name).on_hover_text(zone.note);
                });
                ui.label(widget::hint(zone.note));
            }
        });
        ui.add_space(8.0);
    }

    /// The attack of a model of the game that lights a part (a tail, a flame) which the waiting motions leave dark.
    fn glow_plan_of(&self, species: usize, slot: u8) -> Option<gen6_core::glow::Plan> {
        let archive = self.archive.as_ref()?;
        let variant = variants(archive, species).into_iter().find(|v| v.slot == slot)?;
        gen6_core::glow::plan(&parts(archive, variant.file + BATTLE_MOTION_OFFSET).ok()?)
    }

    /// True when the registry of the packs keeps the glow of a model on.
    fn glow_is_on(&self, species: u16, slot: u8) -> bool {
        let Some(sd) = self.sd_root.as_deref().and_then(|root| SdCard::open(root).ok()) else { return false };
        gen6_pack::Library::open_choices(&sd).map_or(false, |library| library.glow_on(species, slot))
    }

    /// The card of the glow: some Pokémon light a part of their body only when they attack (the tail of Reshiram, the sparks of
    /// Zekrom). The user can keep that glow on while the Pokémon waits.
    fn glow_card(&mut self, ui: &mut egui::Ui, species: usize) {
        let Ok(number) = u16::try_from(species) else { return };
        if species > crate::SPECIES.len() || self.job.is_some() || self.sd_root.is_none() || self.dump_root.is_none() {
            return;
        }
        let slot = self.form;
        if self.glow.map(|g| (g.0, g.1)) != Some((species, slot)) {
            self.glow_plan = self.glow_plan_of(species, slot);
            self.glow = Some((species, slot, self.glow_plan.as_ref().map(|plan| plan.motion), self.glow_is_on(number, slot)));
            self.dirty = true;
        }
        let Some((_, _, Some(motion), on)) = self.glow else { return };
        let mut now = on;
        widget::card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(widget::title("Glow"));
                widget::help(ui, "This Pokémon lights a part of its body when it attacks, and not when it waits. With this setting the part stays lit while the Pokémon waits. Studio changes the waiting motions of the model on the SD card. Restart the game to see it.");
            });
            widget::checkbox(ui, &mut now, "Keep the glow on while the Pokémon waits");
            ui.label(widget::hint(&format!("The attack that lights it: {}.", motion_name(true, motion))));
        });
        if now != on {
            self.glow = Some((species, slot, Some(motion), now));
            self.dirty = true;
            let (Some(sd_root), Some(dump_root)) = (self.sd_root.clone(), self.dump_root.clone()) else { return };
            let request = crate::model_import::Request::Glow { species: number, slot, on: now };
            let (sender, receiver) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = sender.send(crate::model_import::run(&sd_root, &dump_root, &request));
            });
            self.job = Some(receiver);
            self.status = None;
        }
        ui.add_space(8.0);
    }

    /// The card of the hidden parts: some parts show only in some motions (the bow of Decidueye, the vines of Bulbasaur).
    /// The user can keep each of them while the Pokémon waits.
    fn parts_card(&mut self, ui: &mut egui::Ui, species: usize) {
        let Ok(number) = u16::try_from(species) else { return };
        if self.job.is_some() || self.sd_root.is_none() || self.dump_root.is_none() {
            return;
        }
        let slot = self.form;
        if self.shown_parts.as_ref().map(|p| (p.0, p.1)) != Some((species, slot)) {
            let library = self.sd_root.as_deref().and_then(|root| SdCard::open(root).ok()).and_then(|sd| gen6_pack::Library::open_choices(&sd).ok());
            self.shown_parts = Some((species, slot, library.map_or_else(Vec::new, |library| library.idle_parts(number, slot))));
            self.dirty = true;
        }
        let Some((_, _, chosen)) = self.shown_parts.clone() else { return };
        let Some(loaded) = self.loaded.as_ref().filter(|l| l.species == species && l.form == slot) else { return };
        let mut nodes = loaded.battle.as_ref().map_or_else(Vec::new, |file| gen6_core::idle_parts::hidden_parts(&loaded.model, &file.looks));
        // A part that already stays is not hidden in the files of the SD card: it stays in the list.
        nodes.extend(chosen.iter().filter(|c| !nodes.contains(c)).cloned().collect::<Vec<_>>());
        if nodes.is_empty() {
            return;
        }
        nodes.sort();
        let mut now = chosen.clone();
        widget::card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(widget::title("Hidden parts"));
                widget::help(ui, "Some parts of this Pokémon show only in some motions. A part that is checked also shows while the Pokémon waits. Studio changes the waiting motions of the model on the SD card. Restart the game to see it.");
            });
            for node in &nodes {
                // `pm0001_00_LTutaSkin` shows as `LTuta`.
                let short = node.splitn(3, '_').nth(2).unwrap_or(node).trim_end_matches("Skin");
                let mut on = now.contains(node);
                if widget::checkbox(ui, &mut on, short).changed() {
                    if on {
                        now.push(node.clone());
                    } else {
                        now.retain(|n| n != node);
                    }
                }
            }
        });
        ui.add_space(8.0);
        if now != chosen {
            self.shown_parts = Some((species, slot, now.clone()));
            self.dirty = true;
            let (Some(sd_root), Some(dump_root)) = (self.sd_root.clone(), self.dump_root.clone()) else { return };
            let request = crate::model_import::Request::IdleParts { species: number, slot, nodes: now };
            let (sender, receiver) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = sender.send(crate::model_import::run(&sd_root, &dump_root, &request));
            });
            self.job = Some(receiver);
            self.status = None;
        }
    }

    /// The card of the settings of a model of the game: the colors of the shiny Pokémon and the numbers of the model.
    fn settings_card(&mut self, ui: &mut egui::Ui, species: usize) {
        use crate::model_settings_card::{Action, SettingsCard};
        let Ok(number) = u16::try_from(species) else { return };
        let slot = self.form;
        // A species of a pack has the card when its model is its own (imported): the settings are in its files on the SD card.
        let of_pack = species > crate::SPECIES.len();
        let Some(variant) = self.variants.iter().find(|v| v.slot == slot && v.sd == of_pack) else { return };
        let file = variant.file;
        if self.sd_root.is_none() || self.dump_root.is_none() {
            return;
        }
        if self.settings.as_ref().map(|c| c.key) != Some((number, slot)) {
            self.settings = None;
            let original = self.files_of(of_pack).and_then(|files| {
                let parts = parts(files, file + gen6_core::model_settings::FILE_OFFSET).ok()?;
                Some((gen6_core::model_settings::ModelNumbers::parse(parts.first()?).ok()?, gen6_core::model_settings::parse_changes(parts.get(1)?).ok()?))
            });
            let Some(original) = original else { return };
            let edit = self.sd_root.as_deref().and_then(|root| SdCard::open(root).ok()).and_then(|sd| gen6_pack::Library::open_choices(&sd).ok()).and_then(|library| library.model_edit(number, slot).cloned());
            let shadow = self.loaded.as_ref().and_then(|loaded| loaded.base_gpu.iter().flatten().find_map(|gpu| gpu.shadow()));
            let card = SettingsCard::new((number, slot), original, shadow, edit.as_ref());
            self.settings = Some(card);
            self.reshade();
        }
        let materials: Vec<String> = self.loaded.as_ref().map(|l| l.model.materials.iter().map(|m| m.name.clone()).collect()).unwrap_or_default();
        // The normal colors of the constant colors of the materials: the color of a shiny Pokémon is chosen from them.
        let mut bases: Vec<(String, u8, [u8; 3])> = Vec::new();
        if let Some(loaded) = &self.loaded {
            for (material, steps) in loaded.model.materials.iter().zip(&loaded.base_steps) {
                for (place, stage) in steps.iter().enumerate() {
                    if let Some(&constant) = material.colour_slots.get(place) {
                        if !bases.iter().any(|b| b.0 == material.name && b.1 == constant) {
                            bases.push((material.name.clone(), constant, [stage.constant[0], stage.constant[1], stage.constant[2]]));
                        }
                    }
                }
            }
        }
        let Some(card) = &mut self.settings else { return };
        let action = card.show(ui, &materials, &bases, self.shiny);
        ui.add_space(8.0);
        if let Action::Preview = action {
            self.reshade();
        }
        // The change goes to the SD card when the user has stopped for a moment, and when no other job runs.
        if self.job.is_none() {
            let now = ui.input(|i| i.time);
            let due = self.settings.as_mut().and_then(|card| card.due(now));
            let request = due.and_then(|edit| {
                if !of_pack {
                    return Some(crate::model_import::Request::Settings { species: number, slot, edit });
                }
                let (Target::Pack(species, form), model_name) = self.import_target(species)? else { return None };
                let owner = crate::model_import::Owner::Pack { species, form, model_name };
                Some(crate::model_import::Request::PackSettings { owner, edit: self.settings.as_ref()?.whole() })
            });
            if let (Some(request), Some(sd_root), Some(dump_root)) = (request, self.sd_root.clone(), self.dump_root.clone()) {
                let (sender, receiver) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let _ = sender.send(crate::model_import::run(&sd_root, &dump_root, &request));
                });
                self.job = Some(receiver);
                self.status = None;
            }
        }
    }

    /// Gives the shown model the colors of the card: its own colors, and the colors of the shiny Pokémon when it is shiny.
    fn reshade(&mut self) {
        let (Some(loaded), Some(card)) = (&mut self.loaded, &self.settings) else { return };
        if (loaded.species, loaded.form) != (usize::from(card.key.0), card.key.1) {
            return;
        }
        let steps = gen6_core::model_settings::recolor(&loaded.model, &loaded.base_steps, &card.base_colors());
        gen6_core::model_settings::shade(&mut loaded.model, &steps, if loaded.shiny { card.changes() } else { &[] });
        for (material, base) in loaded.model.materials.iter_mut().zip(&loaded.base_gpu) {
            let changed = card.shadow().zip(base.as_ref()).and_then(|(shadow, gpu)| gpu.with_shadow(shadow));
            material.gpu = changed.map(std::sync::Arc::new).or_else(|| base.clone());
        }
        self.dirty = true;
    }

    /// Reads the list of the egg designs from the SD card, one time.
    fn read_egg_list(&mut self) {
        if self.egg_list.is_some() {
            return;
        }
        let Some(root) = self.sd_root.clone() else { return };
        let text = gen6_core::SdCard::open(&root).ok().and_then(|sd| sd.read(egg_design::PATH)).map(|bytes| String::from_utf8_lossy(&bytes).to_string());
        self.egg_list = Some(text.map_or_else(EggList::default, |text| EggList::parse(&text)));
    }

    /// Writes the list of the egg designs on the SD card.
    fn save_egg_list(&mut self) {
        let (Some(root), Some(list)) = (self.sd_root.clone(), self.egg_list.as_ref()) else { return };
        let result = gen6_core::SdCard::open(&root).and_then(|sd| sd.write(egg_design::PATH, list.text().as_bytes()));
        self.egg_status = Some(match result {
            Ok(_) => (true, "Saved. The game reads the list when it starts.".to_string()),
            Err(message) => (false, message),
        });
    }

    /// Writes the file of the Egg of the hatching sequence for a design: the model of the design in place of the Egg of the sequence.
    fn write_hatch_file(&self, design_species: u16, design_form: u8) -> Result<(), String> {
        let root = self.sd_root.clone().ok_or("The SD card of Studio is not set.")?;
        let dump_root = self.dump_root.clone().ok_or("The dump of the game is not set.")?;
        let dump = Dump::open(&dump_root)?;
        let archive_152 = Garc::open(&dump.archive(152))?;
        let original = crate::hatch_egg::original(&archive_152)?;
        let glb = self
            .glb(usize::from(design_species), design_form)
            .or_else(|| self.glb(usize::from(design_species), 0))
            .ok_or("This species has no model.")??;
        let file = crate::hatch_egg::build(&glb, &original)?;
        gen6_core::SdCard::open(&root)?.write(&crate::hatch_egg::path(design_species, design_form), &file).map(|_| ())
    }

    /// The card of the egg design: the model and the icon that the Egg of this species shows.
    fn egg_card(&mut self, ui: &mut egui::Ui, species: usize) {
        self.read_egg_list();
        let Ok(species_number) = u16::try_from(species) else { return };
        let form = i16::try_from(self.top_form).unwrap_or(0);
        let current = self.egg_list.as_ref().and_then(|list| list.find(species, self.top_form));
        let had = current.is_some();
        let mut entry = current.unwrap_or(EggEntry { species: species_number, form, design_species: 0, design_form: 0 });
        let old = entry;
        let mut all_forms = entry.form == -1;
        let mut remove = false;
        let mut write_again = false;
        widget::card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(widget::title("Egg design"));
                widget::help(ui, "The model and the icon that the Egg of this species shows, in place of the Egg of the game, also when it hatches. It can be the model of any species, or an Egg model that a pack added. The button Write the hatching Egg makes the file of the hatching sequence again, after the model of the design changed.");
            });
            let mut design = (usize::from(entry.design_species), usize::from(entry.design_form));
            if crate::menus::pokemon_menu(ui, "egg_design_pick", &mut design, 260.0, None, Some("Egg of the game")) {
                entry.design_species = u16::try_from(design.0).unwrap_or(0);
                entry.design_form = u8::try_from(design.1).unwrap_or(0);
            }
            if had {
                widget::checkbox(ui, &mut all_forms, "All the forms").on_hover_text("The design is for the Egg of all the forms of the species.");
                if entry.design_species != 0 && widget::button(ui, "Write the hatching Egg") {
                    write_again = true;
                }
            }
        });
        entry.form = if all_forms { -1 } else { form };
        // No design chosen: the Egg keeps the look of the game.
        remove |= had && entry.design_species == 0;
        let wanted_file = ((entry != old || write_again) && entry.design_species != 0).then_some((entry.design_species, entry.design_form));
        let Some(list) = self.egg_list.as_mut() else { return };
        if remove {
            list.remove(old.species, old.form);
            self.save_egg_list();
        } else if entry != old && entry.design_species != 0 {
            list.remove(old.species, old.form);
            if list.set(entry) {
                self.save_egg_list();
            } else {
                self.egg_status = Some((false, format!("The list holds {} designs at most.", egg_design::MAX_ENTRIES)));
            }
        }
        // The Egg of the hatching sequence is a model of its own: it gets the model of the design too.
        if let Some((species, form)) = wanted_file {
            self.egg_status = Some(match self.write_hatch_file(species, form) {
                Ok(()) => (true, "Saved. The game reads the list when it starts.".to_string()),
                Err(message) => (false, format!("The hatching Egg was not written: {message}")),
            });
        }
        if let Some((good, message)) = &self.egg_status {
            ui.label(egui::RichText::new(message).color(if *good { color::GREEN } else { color::ROSE }));
        }
    }

    /// Reads the list of the idle effects from the SD card, one time.
    fn read_idle_list(&mut self) {
        if self.idle_list.is_some() {
            return;
        }
        let Some(root) = self.sd_root.clone() else { return };
        let text = gen6_core::SdCard::open(&root).ok().and_then(|sd| sd.read(idle_effect::PATH)).map(|bytes| String::from_utf8_lossy(&bytes).to_string());
        self.idle_list = Some(text.map_or_else(IdleList::default, |text| IdleList::parse(&text)));
    }

    /// The idle effect of the species and the form that the tab shows.
    fn idle_entry(&self) -> Option<IdleEntry> {
        self.idle_list.as_ref()?.find(self.shown_species, self.top_form)
    }

    /// Loads the effect that plays, and moves its time on. Gives the entry that plays, if any.
    fn advance_idle(&mut self, ui: &egui::Ui, now: std::time::Instant) -> Option<IdleEntry> {
        let Some(entry) = self.idle_entry() else {
            self.idle_played = None;
            self.idle_tick = None;
            return None;
        };
        if self.idle_played.as_ref().map(|played| played.number) != Some(entry.effect) {
            self.idle_played = idle_effect::load_effect(self.dump_root.as_deref(), self.sd_root.as_deref(), entry.effect);
        }
        let seconds = self.idle_tick.map_or(0.0, |t| now.duration_since(t).as_secs_f32().min(0.25));
        self.idle_tick = Some(now);
        if self.idle_played.is_some() {
            self.idle_time += seconds * 30.0;
            self.dirty = true;
            ui.ctx().request_repaint();
        }
        Some(entry)
    }

    /// Writes the list of the idle effects on the SD card.
    fn save_idle_list(&mut self) {
        let (Some(root), Some(list)) = (self.sd_root.clone(), self.idle_list.as_ref()) else { return };
        let result = gen6_core::SdCard::open(&root).and_then(|sd| sd.write(idle_effect::PATH, list.text().as_bytes()));
        self.idle_status = Some(match result {
            Ok(_) => (true, "Saved. The game reads the list when a battle starts.".to_string()),
            Err(message) => (false, message),
        });
    }

    /// The card of the idle effect: the effect that stays on the Pokémon while it waits in a battle.
    fn idle_card(&mut self, ui: &mut egui::Ui, species: usize) {
        let Ok(species_number) = u16::try_from(species) else { return };
        let form = i16::try_from(self.top_form).unwrap_or(0);
        let current = self.idle_list.as_ref().and_then(|list| list.find(species, self.top_form));
        let labels: Vec<String> = gen6_choreography::effect_names().iter().map(|(number, name)| format!("{number} {name}")).collect();
        let label_refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        let had = current.is_some();
        let mut entry = current.unwrap_or(IdleEntry::new(species_number, form, 0, 0));
        let old = entry;
        let mut all_forms = entry.form == -1;
        let mut remove = false;
        let length = self.idle_played.as_ref().map(|played| played.length);
        widget::card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(widget::title("Idle effect"));
                widget::help(ui, "An effect that stays on this Pokémon while it waits in a battle: when you choose a move, look in the bag or choose another Pokémon. It is hidden while a move plays.");
            });
            if !had {
                if widget::button(ui, "Add an effect") {
                    // Thunderbolt is a first choice that the user changes.
                    entry.effect = 723;
                    entry.frames = 120;
                    entry.size = 200;
                }
            } else {
                ui.horizontal(|ui| {
                    ui.label("Effect");
                    let mut place = gen6_choreography::effect_names().iter().position(|(number, _)| *number == i32::from(entry.effect)).map_or(0, |at| at + 1);
                    let before = place;
                    gen6_species_base::searchable_picker(ui, "idle_effect_pick", &mut place, &label_refs, 250.0);
                    if place != before {
                        if let Some((number, _)) = place.checked_sub(1).and_then(|at| gen6_choreography::effect_names().get(at)) {
                            entry.effect = u16::try_from(*number).unwrap_or(0);
                            if let Some(length) = length {
                                entry.frames = length.round() as u16;
                            }
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Number");
                    let mut number = i32::from(entry.effect);
                    if widget::value_bar_sized(ui, &mut number, 0, 4095, 120.0) {
                        entry.effect = number as u16;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Starts again after");
                    let mut frames = i32::from(entry.frames);
                    if widget::value_bar_sized(ui, &mut frames, 0, 3600, 120.0) {
                        entry.frames = frames as u16;
                    }
                    ui.label(widget::hint("frames (0: 90 frames)"));
                });
                for (name, hint, value, low, high) in [
                    ("Size", "percent", &mut entry.size as &mut dyn IdleNumber, 5, 1500),
                    ("Left or right", "percent of the height", &mut entry.x, -300, 300),
                    ("Up or down", "percent of the height", &mut entry.y, -300, 300),
                    ("Front or back", "percent of the height", &mut entry.z, -300, 300),
                ] {
                    ui.horizontal(|ui| {
                        ui.label(name);
                        let mut number = value.get();
                        if widget::value_bar_sized(ui, &mut number, low, high, 120.0) {
                            value.set(number);
                        }
                        ui.label(widget::hint(hint));
                    });
                }
                widget::checkbox(ui, &mut all_forms, "All the forms").on_hover_text("The effect is for all the forms of the species.");
                if let Some(length) = length {
                    ui.label(widget::hint(&format!("The effect lasts {} frames.", length.round() as i32)));
                }
                if widget::button(ui, "Remove the effect") {
                    remove = true;
                }
            }
        });
        entry.form = if all_forms { -1 } else { form };
        let Some(list) = self.idle_list.as_mut() else { return };
        if remove {
            list.remove(old.species, old.form);
            self.idle_played = None;
            self.dirty = true;
            self.save_idle_list();
        } else if entry != old {
            list.remove(old.species, old.form);
            if list.set(entry) {
                self.idle_time = 0.0;
                self.dirty = true;
                self.save_idle_list();
            } else {
                self.idle_status = Some((false, format!("The list holds {} effects at most.", idle_effect::MAX_ENTRIES)));
            }
        }
        if let Some((good, message)) = &self.idle_status {
            ui.label(egui::RichText::new(message).color(if *good { color::GREEN } else { color::ROSE }));
        }
    }


    /// What an import replaces: a model of a species of the game (its species and slot), or the model of a species or a form of a
    /// pack. The second value is the name of the model in the files, which must differ from the names of the models of the game.
    fn import_target(&self, species: usize) -> Option<(Target, String)> {
        if !self.variants.iter().any(|v| v.slot == self.form) {
            return None;
        }
        if species <= crate::SPECIES.len() {
            // A form that a pack adds to a species of the game (a new form): the import gives it a model of its own, the other models stay.
            if crate::extras::pack_forms(species).iter().any(|f| f.form as usize == self.top_form) {
                return Some((Target::Pack(gen6_pack::Ref::Game(species as u16), self.top_form as u16), format!("pm{species:04}_{:02}", self.top_form)));
            }
            if !self.shows_own_model {
                return None;
            }
        }
        if species <= crate::SPECIES.len() {
            return Some((Target::Game(species as u16, self.form), format!("pm{species:04}_{:02}", 80 + u16::from(self.form))));
        }
        // A species of a pack: the form of the menu at the top, also when it has no model of its own and the first model is shown.
        let name = crate::extras::pack_species(species)?.name;
        Some((Target::Pack(gen6_pack::Ref::key(&name), self.top_form as u16), format!("pm{species:04}_{:02}", self.top_form)))
    }

    /// The species, the form and the gender of the model that was imported since the last call: the page makes the picture of the Pokédex from
    /// the new model.
    pub fn take_imported(&mut self) -> Option<(usize, usize, bool)> {
        self.imported.take()
    }

    /// The picture that the Pokédex shows for a model: 120 × 120 pixels of RGBA, the model turned a little to the left on a clear
    /// background, with the colors of a shiny Pokémon when `shiny` is true. `form` is the form of the menu at the top of the page.
    pub fn pokedex_picture(&self, species: usize, form: usize, female: bool, shiny: bool) -> Result<Vec<u8>, String> {
        self.picture_of(species, form, female, shiny, true, crate::picture_tab::SIZE)
    }

    /// The same view of a model in `size` × `size` pixels, with or without the dark line around it.
    pub fn picture_of(&self, species: usize, form: usize, female: bool, shiny: bool, outline: bool, size: usize) -> Result<Vec<u8>, String> {
        let variants = self.models_of(species);
        let has_female = variants.iter().any(|v| v.slot == 1 && v.label == "Female");
        let wanted = wanted_slot(form, has_female, female);
        let variant = variants.iter().find(|v| usize::from(v.slot) == wanted).or(variants.first()).ok_or("This species has no model.")?;
        let files = self.files_of(variant.sd).ok_or("The model files are not there.")?;
        let (loaded, idle) = read_loaded(files, variant.file, shiny, species, variant.slot)?;
        // The model stands in its first motion, as the Pokédex shows it.
        let moved = idle.and_then(|playing| loaded.at(&playing, 0.0, 0.0));
        let camera = Camera { outline, yaw: std::f32::consts::PI - PICTURE_TURN, ..Camera::default() };
        Ok(match moved {
            Some(moved) => render_framed_at(&moved, &loaded.by_name, &camera, frame_of(std::slice::from_ref(&moved)), size, size, 2),
            None => render(&loaded.model, &loaded.by_name, &camera, size, size),
        })
    }

    /// The picture of the Pokédex for the 8 files of a model that is not on the SD card (a model of a pack file), as
    /// [`ModelTab::pokedex_picture`] makes it.
    pub fn picture_of_files(files: Vec<Vec<u8>>, species: usize, shiny: bool) -> Result<Vec<u8>, String> {
        struct InMemory(Vec<Vec<u8>>);
        impl Files for InMemory {
            fn get(&self, id: usize) -> Option<Cow<'_, [u8]>> {
                self.0.get(id).map(|bytes| Cow::Borrowed(bytes.as_slice()))
            }
        }
        let memory = InMemory(files);
        let (loaded, idle) = read_loaded(&memory, 0, shiny, species, 0)?;
        let moved = idle.and_then(|playing| loaded.at(&playing, 0.0, 0.0));
        let camera = Camera { outline: true, yaw: std::f32::consts::PI - PICTURE_TURN, ..Camera::default() };
        let size = crate::picture_tab::SIZE;
        Ok(match moved {
            Some(moved) => render_framed_at(&moved, &loaded.by_name, &camera, frame_of(std::slice::from_ref(&moved)), size, size, 2),
            None => render(&loaded.model, &loaded.by_name, &camera, size, size),
        })
    }

    /// Takes the result of the import when the thread is done.
    fn poll_job(&mut self, ctx: &egui::Context) {
        let Some(receiver) = &self.job else { return };
        match receiver.try_recv() {
            Ok(result) => {
                self.job = None;
                // A model that was imported: the page makes the pictures of the Pokédex from it.
                let import_for = self.import_for.take();
                if result.is_ok() {
                    // The numbers of a new model are not the ones that the card shows.
                    if import_for.is_some() {
                        self.settings = None;
                    }
                    self.imported = import_for;
                }
                self.status = Some(match result {
                    Ok(message) => (true, message),
                    Err(message) => (false, message),
                });
                // The files of the SD card changed, and the table of the species with them.
                crate::extras::invalidate();
                ctx.request_repaint();
                let folder = self.sd_folder.clone();
                self.set_sd_folder(folder, true);
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(200)),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.job = None;
                self.status = Some((false, "The import stopped without an answer.".to_string()));
            }
        }
    }

    /// The Export, Import, and Reset buttons cote à cote, side by side.
    fn actions_row(&mut self, ui: &mut egui::Ui, species: usize) {
        let (Some(sd_root), Some(dump_root)) = (self.sd_root.clone(), self.dump_root.clone()) else {
            ui.horizontal(|ui| {
                if widget::button(ui, "Export") {
                    self.export_model();
                }
            });
            return;
        };
        if self.job.is_some() {
            ui.label(widget::hint("Working: Studio writes the model files on the SD card…"));
            return;
        }
        let target = self.import_target(species);
        let mut request = None;
        ui.horizontal(|ui| {
            if widget::button(ui, "Export") {
                self.export_model();
            }
            if let Some((target, model_name)) = &target {
                if widget::button(ui, "Import") {
                    if let Some(file) = (self.pick_model_file)() {
                        request = Some(match target {
                            Target::Pack(species, form) => crate::model_import::Request::Import { file, species: species.clone(), form: *form, model_name: model_name.clone(), scale: 1.0 },
                            Target::Game(species, slot) => crate::model_import::Request::ImportGame { file, species: *species, slot: *slot, model_name: model_name.clone(), scale: 1.0 },
                        });
                    }
                }
                if widget::button(ui, "Reset") {
                    request = Some(match target {
                        Target::Pack(species, form) => crate::model_import::Request::Reset { species: species.clone(), form: *form },
                        Target::Game(species, slot) => crate::model_import::Request::ResetGame { species: *species, slot: *slot },
                    });
                }
            }
        });
        if let Some(request) = request {
            let is_import = matches!(request, crate::model_import::Request::Import { .. } | crate::model_import::Request::ImportGame { .. });
            self.import_for = is_import.then_some((species, self.top_form, self.female));
            let (sender, receiver) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = sender.send(crate::model_import::run(&sd_root, &dump_root, &request));
            });
            self.job = Some(receiver);
            self.status = None;
        }
    }

    /// Writes the model as one .glb file (the skeleton, the meshes, the pictures and the motions are all in it), in a place that the
    /// user chooses.
    fn export_model(&mut self) {
        let Some(loaded) = &self.loaded else { return };
        let base = format!("pm{:04}_{}", loaded.species, loaded.form);
        let Some(path) = gen6_ui::dialog::FileDialog::new().set_title("Export the model").set_file_name(format!("{base}.glb")).add_filter("3D model", &["glb"]).save_file() else { return };
        let (species, form, was_shiny) = (loaded.species, loaded.form, loaded.shiny);
        // The file holds both colors: the normal ones are the colors of the model, whatever the tab shows.
        if was_shiny {
            self.shiny = false;
            self.load(species, form);
        }
        let shiny = self.variants.iter().find(|v| v.slot == form).and_then(|v| read_shiny(self.files_of(v.sd)?, v.file));
        let result = match &self.loaded {
            Some(loaded) => glb_of(loaded, shiny),
            None => Err("The model could not be read.".to_string()),
        };
        if was_shiny {
            self.shiny = true;
            self.load(species, form);
        }
        let result = result.and_then(|file| std::fs::write(&path, file).map_err(|e| format!("{}: {e}", path.display())));
        self.status = Some(match result {
            Ok(()) => (true, format!("Exported {}.", path.display())),
            Err(message) => (false, message),
        });
    }

    /// The motion list and the controls to play it.
    fn motions(&mut self, ui: &mut egui::Ui) {
        let Some(loaded) = &self.loaded else { return };
        let mut entries: Vec<(bool, usize)> = Vec::new();
        for (battle, file) in [(true, &loaded.battle), (false, &loaded.amie)] {
            if let Some(MotionFile { pack, .. }) = file {
                entries.extend((0..pack.len()).filter(|&i| pack.has(i)).map(|i| (battle, i)));
            }
        }
        let mut chosen: Option<Option<(bool, usize)>> = None;
        let mut ask = None;
        widget::card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(widget::title("Motion"));
            if entries.is_empty() {
                ui.label(widget::hint("This model has no motion in the archive."));
                return;
            }
            let selected = self.playing.as_ref().map_or("Rest pose".to_string(), |p| short_motion(p.battle, p.index));
            let combo = gen6_ui::menu::ComboBox::from_id_salt("model_motion").selected_text(selected).width(340.0).height(360.0).show_ui(ui, |ui| {
                if gen6_ui::widget::menu_row(ui, self.playing.is_none(), "Rest pose").clicked() {
                    chosen = Some(None);
                }
                let mut section = None;
                for &(battle, index) in &entries {
                    if section != Some(battle) {
                        section = Some(battle);
                        ui.add_space(4.0);
                        ui.separator();
                        ui.label(egui::RichText::new(if battle { "Battle" } else { "Pokémon-Amie" }).strong().size(12.0).color(color::muted()));
                    }
                    let is_selected = self.playing.as_ref().is_some_and(|p| p.battle == battle && p.index == index);
                    if gen6_ui::widget::menu_row(ui, is_selected, short_motion(battle, index)).clicked() {
                        chosen = Some(Some((battle, index)));
                    }
                }
            });
            // The arrows go to the motion before or after (the rest pose is the first).
            let mut values: Vec<Option<(bool, usize)>> = vec![None];
            values.extend(entries.iter().map(|&e| Some(e)));
            let mut now = self.playing.as_ref().map(|p| (p.battle, p.index));
            if gen6_ui::focus::combo_arrows(ui, &combo.response, &mut now, &values) {
                chosen = Some(now);
            }
            if let Some(playing) = &self.playing {
                let last = playing.motion.frames.saturating_sub(1) as f32;
                ui.horizontal(|ui| {
                    if widget::button(ui, if self.running { "Pause" } else { "Play" }) {
                        self.running = !self.running;
                        self.last_tick = None;
                    }
                    let mut frame = self.frame.min(last).floor();
                    let response = ui.add(egui::Slider::new(&mut frame, 0.0..=last.max(1.0)).integer().text("frame"));
                    // The slider rounds the frame while the motion plays: only the user stops the motion.
                    if response.changed() && (response.dragged() || response.has_focus() || response.is_pointer_button_down_on()) {
                        // A frame that the user chooses always looks the same.
                        (self.frame, self.clock) = (frame, frame);
                        self.running = false;
                        self.dirty = true;
                    }
                });
                ui.label(widget::hint(&format!("{} frames, {:.1} seconds", playing.motion.frames, playing.motion.frames as f32 / 30.0)));
            }
            if let Some(playing) = &self.playing {
                if self.sd_root.is_some() && self.dump_root.is_some() && self.job.is_none() {
                    ask = change_row(ui, &mut self.change, (playing.battle, playing.index), &entries);
                }
            }
        });
        if let Some(choice) = chosen {
            self.playing = choice.and_then(|(battle, index)| {
                let pack = &loaded.motions(battle)?.pack;
                pack.motion(index).ok().map(|motion| Playing { battle, index, motion })
            });
            self.running = self.playing.is_some();
            self.frame = 0.0;
            self.clock = 0.0;
            self.last_tick = None;
            self.dirty = true;
            self.refocus();
        }
        if let Some((battle, index, change)) = ask {
            self.change_motion(battle, index, change);
        }
    }

    /// Changes a motion of the model and writes it in the packs.
    fn change_motion(&mut self, battle: bool, index: usize, change: gen6_modelport::edit::Edit) {
        let (Some(sd_root), Some(dump_root), Some(species)) = (self.sd_root.clone(), self.dump_root.clone(), self.loaded.as_ref().map(|l| l.species)) else { return };
        let Some((target, model_name)) = self.import_target(species) else { return };
        let owner = match target {
            Target::Pack(species, form) => crate::model_import::Owner::Pack { species, form, model_name },
            Target::Game(species, slot) => crate::model_import::Owner::Game { species, slot },
        };
        let request = crate::model_import::Request::ChangeMotion { owner, battle, index, change, bones: self.change.bones.clone() };
        self.import_for = Some((species, self.top_form, self.female));
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(crate::model_import::run(&sd_root, &dump_root, &request));
        });
        self.job = Some(receiver);
        self.status = None;
    }

    /// Chooses the frame of the picture: the one that holds the model in 16 poses of the motion that plays.
    fn refocus(&mut self) {
        self.focus = None;
        let (Some(loaded), Some(playing)) = (&self.loaded, &self.playing) else { return };
        let poses: Vec<Model> = (0..16).filter_map(|k| {
            let frame = playing.motion.frames as f32 * k as f32 / 16.0;
            loaded.at(playing, frame, frame)
        }).collect();
        if poses.is_empty() {
            return;
        }
        self.focus = Some(frame_of(&poses));
    }

    /// Gives the shown model the pictures that the user painted.
    fn paint_pictures(&mut self) {
        let (Some(loaded), Some(root)) = (&mut self.loaded, &self.sd_root) else { return };
        let Ok(species) = u16::try_from(loaded.species) else { return };
        let Some(library) = SdCard::open(root).ok().and_then(|sd| gen6_pack::Library::open(&sd).ok()) else { return };
        for texture in &mut loaded.textures {
            let Some(rgba) = library.model_picture(species, loaded.form, loaded.shiny, &texture.name) else { continue };
            if rgba.len() == texture.rgba.len() {
                texture.rgba = rgba.to_vec();
                loaded.painted.push(texture.name.clone());
                loaded.by_name.insert(texture.name.clone(), texture.clone());
            }
        }
    }

    /// The pictures of the model, small. A click on one shows its name and what can be done with it.
    fn pictures(&mut self, ui: &mut egui::Ui) {
        let Some(loaded) = &self.loaded else { return };
        let (species, slot, shiny) = (loaded.species, loaded.form, loaded.shiny);
        // Only a model of the game keeps painted pictures: a model of a pack is changed by an import of the whole model.
        let can_paint = species <= crate::SPECIES.len() && self.sd_root.is_some() && self.dump_root.is_some() && self.variants.iter().any(|v| v.slot == slot && !v.sd);
        let painted = self.picture_selected.as_ref().is_some_and(|name| loaded.painted.contains(name));
        let busy = self.job.is_some();
        let (mut export, mut import, mut reset) = (false, false, false);
        widget::card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(widget::title("Pictures"));
                widget::help(ui, "Click a picture to export it as a PNG file, paint it, and import it again. The new picture must have the same size. The shiny pictures are apart: tick Shiny to change them.");
            });
            egui::ScrollArea::vertical().id_salt("model_pictures").max_height(188.0).auto_shrink([false, true]).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for texture in &loaded.textures {
                        let handle = self.thumbnails.entry(texture.name.clone()).or_insert_with(|| {
                            let image = egui::ColorImage::from_rgba_unmultiplied([texture.width, texture.height], &texture.rgba);
                            gen6_ui::textures::load(ui.ctx(), format!("model_picture_{}", texture.name), image, egui::TextureOptions::LINEAR)
                        });
                        let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(56.0), egui::Sense::click());
                        ui.painter().rect_filled(rect, egui::Rounding::same(6.0), color::surface_strong());
                        let full = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                        ui.painter().image(handle.id(), rect.shrink(2.0), full, egui::Color32::WHITE);
                        if self.picture_selected.as_deref() == Some(texture.name.as_str()) || response.has_focus() {
                            ui.painter().rect_stroke(rect, egui::Rounding::same(6.0), egui::Stroke::new(2.0_f32, color::ACCENT));
                        }
                        if response.on_hover_text(format!("{}\n{} × {} pixels", texture.name, texture.width, texture.height)).clicked() {
                            self.picture_selected = Some(texture.name.clone());
                        }
                    }
                });
            });
            let selected = loaded.textures.iter().find(|t| Some(&t.name) == self.picture_selected.as_ref());
            if let Some(texture) = selected {
                ui.label(widget::hint(&format!("{} · {} × {}", texture.name, texture.width, texture.height)));
                ui.horizontal(|ui| {
                    export = widget::button(ui, "Export");
                    if can_paint && !busy {
                        import = widget::button(ui, "Import");
                        reset = widget::reset_mark(ui, painted);
                    }
                });
            }
        });
        let Some(name) = self.picture_selected.clone() else { return };
        let Some(texture) = loaded.textures.iter().find(|t| t.name == name) else { return };
        let (width, height) = (texture.width, texture.height);
        if export {
            if let Some(path) = (self.save_picture_file)(&name) {
                let result = image::save_buffer_with_format(&path, &texture.rgba, width as u32, height as u32, image::ColorType::Rgba8, image::ImageFormat::Png);
                self.status = Some(match result {
                    Ok(()) => (true, format!("Exported {}.", path.display())),
                    Err(e) => (false, format!("{}: {e}", path.display())),
                });
            }
        }
        let mut change = reset.then_some(None);
        if import {
            if let Some(path) = (self.pick_picture_file)() {
                match read_picture(&path, width, height) {
                    Ok(rgba) => change = Some(Some(rgba)),
                    Err(message) => self.status = Some((false, message)),
                }
            }
        }
        let (Some(rgba), Ok(number), Some(sd_root), Some(dump_root)) = (change, u16::try_from(species), self.sd_root.clone(), self.dump_root.clone()) else { return };
        let picture = gen6_pack::library::ModelPicture { species: number, slot, shiny, name };
        let request = crate::model_import::Request::Picture { picture, rgba };
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(crate::model_import::run(&sd_root, &dump_root, &request));
        });
        self.job = Some(receiver);
        self.status = None;
    }

}

/// The pixels of a PNG file that takes the place of a picture of `width` × `height` pixels.
fn read_picture(path: &std::path::Path, width: usize, height: usize) -> Result<Vec<u8>, String> {
    let picture = image::open(path).map_err(|e| format!("{}: {e}", path.display()))?.to_rgba8();
    if (picture.width() as usize, picture.height() as usize) != (width, height) {
        return Err(format!("The picture has {} × {} pixels: it must have {width} × {height}.", picture.width(), picture.height()));
    }
    Ok(picture.into_raw())
}

/// A column of the page, of a fixed width, with its cards one under the other.
fn column(ui: &mut egui::Ui, width: f32, add: impl FnOnce(&mut egui::Ui)) {
    ui.vertical(|ui| {
        ui.set_width(width);
        add(ui);
    });
}

#[cfg(test)]
mod test {
    use super::*;

    /// The grid takes the place of the color picture of a material, and the other pictures stay.
    #[test]
    fn the_uv_grid_replaces_the_color_pictures_only() {
        let picture = |name: &str| Texture { name: name.into(), width: 2, height: 2, rgba: vec![9; 16] };
        let mut material = gen6_core::model::Material::default();
        material.units[0].texture = "color".into();
        material.units[2].texture = "relief".into();
        let model = Model { materials: vec![material], ..Model::default() };
        let pictures: HashMap<String, Texture> = ["color", "relief"].into_iter().map(|n| (n.to_string(), picture(n))).collect();
        let shown = uv_grid_pictures(&model, &pictures);
        assert_eq!((shown["color"].width, shown["color"].rgba.len()), (256, 256 * 256 * 4));
        assert_eq!(shown["relief"], pictures["relief"]);
        // Without relief the color stays and the normal map goes.
        let plain = preview_pictures(&model, &pictures, false, false);
        assert_eq!(plain["color"], pictures["color"]);
    }

    /// With the dump of the game: the frame of the view is the one of the model that is shown, not of the model before.
    #[test]
    fn the_view_is_framed_on_the_model_that_is_shown() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let mut tab = ModelTab::default();
        tab.open(&Dump::open(&root).unwrap());
        // Wailord is huge and Joltik is tiny: from one to the other and back, with a zoom in between.
        for species in [321usize, 595, 321] {
            tab.variants = tab.models_of(species);
            tab.variants_of = Some(species);
            tab.camera.zoom = 3.0;
            tab.load(species, 0);
            let (loaded, focus) = (tab.loaded.as_ref().unwrap(), tab.focus.expect("the model has an idle motion"));
            let own = frame_of(std::slice::from_ref(&loaded.model)).1;
            assert!(focus.1 > own * 0.5 && focus.1 < own * 2.0, "species {species}: the frame is {}, the model {own}", focus.1);
            assert_eq!(tab.camera.zoom, 1.0, "a new model is shown whole");
        }
    }

    /// With the dump of the game: a motion hides meshes, and the gas moves with the frames since the motion started.
    #[test]
    fn a_motion_changes_the_meshes_and_the_materials() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let mut tab = ModelTab::default();
        tab.open(&Dump::open(&root).unwrap());
        let mut shown = |species: usize, clock: f32| {
            tab.variants = tab.models_of(species);
            tab.variants_of = Some(species);
            tab.load(species, 0);
            let (loaded, playing) = (tab.loaded.as_ref().unwrap(), tab.playing.as_ref().expect("the model has an idle motion"));
            loaded.at(playing, 0.0, clock).unwrap()
        };
        // Bulbasaur waits with two of its vines hidden.
        assert_eq!(shown(1, 0.0).meshes.iter().filter(|mesh| mesh.hidden).count(), 2);
        let gas = |model: Model| model.materials.iter().find(|m| m.name == "FireStenA").unwrap().units[0].translation;
        let (start, later) = (gas(shown(92, 0.0)), gas(shown(92, 200.0)));
        assert_ne!(start, later);
        assert_eq!(gas(shown(92, 768.0 + 200.0)), later, "the animation goes round");
    }

    /// With the dump of the game: the models of a species come from the list of the game, and the first bone of each model
    /// is named after the model (the number of the model is not always the number in the Pokédex: the models of the
    /// species after the 649th have other numbers).
    #[test]
    fn the_models_of_the_dump_are_the_ones_of_the_list() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        let archive = Garc::open(&dump.archive(8)).unwrap();
        let labels = |species: usize| variants(&archive, species).iter().map(|v| v.label.clone()).collect::<Vec<_>>();
        assert_eq!(variants(&archive, 1).iter().map(|v| (v.slot, v.file)).collect::<Vec<_>>(), [(0, gen6_core::game::Game::model_file(0))]);
        assert_eq!(labels(3), ["Normal", "Female", "Mega Evolution or Primal Reversion"]);
        assert_eq!(labels(6), ["Normal", "Mega Evolution or Primal Reversion", "Mega Evolution Y"]);
        assert!(variants(&archive, 9999).is_empty());
        // Yveltal, Hawlucha, Furfrou and Fennekin have their own models (the files are not in the order of the Pokédex).
        let file = |species: usize| variants(&archive, species)[0].file;
        let expected = if gen6_core::game::Game::current().is_x_y() { (7804, 7628, 7340, 6892) } else { (8003, 7827, 7539, 7091) };
        assert_eq!((file(717), file(701), file(676), file(653)), expected);
        let (mut read, mut without_pictures, mut failed) = (0, 0, Vec::new());
        for species in 1..=721usize {
            for variant in variants(&archive, species) {
                match read_model(&archive, variant.file, false) {
                    Ok((model, textures)) => {
                        assert!(!model.meshes.is_empty(), "the file {} has no mesh", variant.file);
                        without_pictures += textures.is_empty() as usize;
                        read += 1;
                    }
                    Err(message) => failed.push((species, variant.slot, message)),
                }
            }
        }
        eprintln!("models read: {read}, without pictures: {without_pictures}, failed: {} {:?}", failed.len(), failed.iter().take(5).collect::<Vec<_>>());
        assert!(failed.is_empty(), "{failed:?}");
        // X and Y have fewer Mega Evolutions, so fewer models.
        assert!(read >= if gen6_core::game::Game::current().is_x_y() { 900 } else { 1000 });

        let mut tab = ModelTab::default();
        tab.open(&dump);
        let ctx = egui::Context::default();
        for (species, form) in [(1usize, 0usize), (3, 1), (6, 1), (150, 0)] {
            let mut input = egui::RawInput::default();
            input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 1000.0)));
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| tab.ui(ui, species, form));
            });
            assert!(tab.loaded.is_some(), "species {species}: {:?}", tab.error);
            assert!(tab.picture.is_some());
        }
        // With the variable GEN6_RENDER_OUT, some models are written as PNG files, to look at them.
        if let Ok(out) = std::env::var("GEN6_RENDER_OUT") {
            for (name, species, form) in [("pikachu", 25usize, 0u8), ("mewtwo", 150, 0), ("charizard", 6, 0), ("mega_charizard_x", 6, 1), ("gyarados", 130, 0), ("lugia", 249, 0), ("bulbasaur", 1, 0), ("charmander", 4, 0), ("squirtle", 7, 0), ("eevee", 133, 0), ("jigglypuff", 39, 0), ("gengar", 94, 0), ("snorlax", 143, 0), ("lucario", 448, 0), ("sylveon", 700, 0), ("greninja", 658, 0), ("gardevoir", 282, 0), ("nidorina", 30, 0), ("machop", 66, 0), ("tangela", 114, 0), ("turtwig", 387, 0), ("glameow", 431, 0), ("charmander2", 4, 0), ("hawlucha", 701, 0), ("sandshrew", 27, 0), ("sandslash", 28, 0), ("solosis", 577, 0), ("cofagrigus", 563, 0), ("munna", 517, 0), ("vivillon", 666, 0), ("jumpluff", 189, 0), ("ampharos", 181, 0), ("spiritomb", 442, 0), ("torkoal", 324, 0), ("moltres", 146, 0), ("muk", 89, 0), ("ponyta", 77, 0), ("snivy", 495, 0), ("malamar", 687, 0), ("inkay", 686, 0), ("spewpa", 665, 0), ("yveltal", 717, 0), ("furfrou", 676, 0), ("fennekin", 653, 0), ("ponyta", 77, 0), ("gastly", 92, 0), ("grimer", 88, 0), ("koffing", 109, 0), ("charmeleon", 5, 0), ("caterpie", 10, 0), ("weedle", 13, 0), ("kakuna", 14, 0), ("beedrill", 15, 0), ("raichu", 26, 0), ("wigglytuff", 40, 0), ("diglett", 50, 0), ("primeape", 57, 0), ("onix", 95, 0), ("pinsir", 127, 0), ("weedle2", 13, 0), ("pikachu2", 25, 0), ("eevee2", 133, 0), ("haunter", 93, 0), ("weezing", 110, 0)] {
                let Some(file) = variants(&archive, species).iter().find(|v| v.slot == form).map(|v| v.file) else {
                    eprintln!("{name}: no model for the form {form}");
                    continue;
                };
                let (model, textures) = read_model(&archive, file, false).unwrap();
                let by_name: HashMap<String, Texture> = textures.into_iter().map(|t| (t.name.clone(), t)).collect();
                std::fs::write(format!("{out}/{name}.glb"), crate::model_export::glb(&model, &by_name, &[]).unwrap()).unwrap();
                if let Some(pack) = read_motions(&archive, file + BATTLE_MOTION_OFFSET) {
                    if let Some(index) = (0..pack.len()).find(|&i| pack.has(i)) {
                        let motion = pack.motion(index).unwrap();
                        let frames = (0..motion.frames.max(1)).map(|f| gen6_core::posing::bone_values(&model, &pack, &motion.pose(pack.joints.len(), f as f32))).collect();
                        let clip = crate::model_export::Clip { name: "idle".into(), frames };
                        std::fs::write(format!("{out}/{name}_anim.glb"), crate::model_export::glb(&model, &by_name, &[clip]).unwrap()).unwrap();
                    }
                }
                let image = render(&model, &by_name, &Camera::default(), 400, 400);
                image::save_buffer(format!("{out}/{name}.png"), &image, 400, 400, image::ColorType::Rgba8).unwrap();
                let front = render(&model, &by_name, &Camera { yaw: std::f32::consts::PI, pitch: 0.0, zoom: 1.0, outline: true, inside: false }, 800, 800);
                image::save_buffer(format!("{out}/front_{name}.png"), &front, 800, 800, image::ColorType::Rgba8).unwrap();
                for texture in by_name.values() {
                    image::save_buffer(format!("{out}/tex_{name}_{}.png", texture.name), &texture.rgba, texture.width as u32, texture.height as u32, image::ColorType::Rgba8).unwrap();
                }
                eprintln!("{name}: {:?}", model.materials);
                // Some poses: the idle motion, an attack and the faint motion of the battle file, and the idle of Pokémon-Amie.
                for (label, battle, index, fraction) in [("idle", true, 0usize, 0.0f32), ("idle_mid", true, 0, 0.5), ("idle_q1", true, 0, 0.25), ("idle_q3", true, 0, 0.75), ("attack", true, 8, 0.5), ("faint", true, 17, 1.0), ("amie_idle", false, 0, 0.0), ("amie_happy", false, 11, 0.5)] {
                    let Some(pack) = read_motions(&archive, file + if battle { BATTLE_MOTION_OFFSET } else { AMIE_MOTION_OFFSET }) else { continue };
                    let Ok(motion) = pack.motion(index) else { continue };
                    let moved = posed(&model, &pack, &motion.pose(pack.joints.len(), motion.frames as f32 * fraction));
                    let image = render(&moved, &by_name, &Camera { yaw: std::f32::consts::PI + 0.5, pitch: 0.1, zoom: 1.0, outline: true, inside: false }, 400, 400);
                    image::save_buffer(format!("{out}/pose_{name}_{label}.png"), &image, 400, 400, image::ColorType::Rgba8).unwrap();
                }
            }
        }
        // The shiny pictures are read too.
        tab.shiny = true;
        tab.load(150, tab.form);
        assert!(tab.loaded.as_ref().unwrap().shiny);
    }

    /// With the dump: a species of a pack has its model in the files of the SD card, and the tab reads it like a model of the game.
    #[test]
    fn the_model_of_a_species_of_a_pack_is_read_from_the_sd_card() {
        use gen6_pack::pack::{to_hex, ModelRef, Move, PackSpecies, DATA_SIZE};
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        let archive = Garc::open(&dump.archive(8)).unwrap();
        // A pack whose model is the model of Pikachu.
        let first = variants(&archive, 25)[0].file;
        let files: Vec<Vec<u8>> = (0..8).map(|n| archive.first_file(first + n).unwrap().to_vec()).collect();
        let outer = std::env::temp_dir().join(format!("gen6_pack_model_tab_{}", std::process::id()));
        let sdmc = outer.join("sdmc");
        std::fs::create_dir_all(sdmc.join("gen6-studio")).unwrap();
        let sd = gen6_core::SdCard::open(sdmc.to_str().unwrap()).unwrap();
        let pack = gen6_pack::Pack {
            id: "test".into(),
            name: "test".into(),
            version: "1".into(),
            species: vec![PackSpecies { name: "Zap".into(), model: ModelRef::File { file: "Zap".into() }, data: to_hex(&[1u8; DATA_SIZE]), moves: vec![Move { id: 1, level: 1 }], evolutions: Vec::new() }],
            ..gen6_pack::Pack::default()
        };
        let file = outer.join("test.gen6pack");
        pack.save_with_models(&file, &mut |_| Ok(files.clone())).unwrap();
        let mut library = gen6_pack::Library::default();
        library.install(gen6_pack::Pack::open(&file).unwrap()).unwrap();
        library.apply(&sd, &dump).unwrap();
        let table = gen6_pack::Table::from_bytes(&sd.read("species/table.bin").unwrap()).unwrap();
        let _table = crate::extras::set_for_test(table);

        let mut tab = ModelTab::default();
        tab.set_sd_folder(Some(sd.models_folder()), false);
        tab.open(&dump);
        let models = tab.models_of(724);
        assert_eq!(models.len(), 1, "the model of the species of the pack");
        assert!(models[0].sd && models[0].label == "Normal");
        tab.variants = models;
        tab.load(724, 0);
        assert!(tab.error.is_none(), "{:?}", tab.error);
        assert!(tab.loaded.as_ref().is_some_and(|loaded| !loaded.model.meshes.is_empty()), "the model is drawn from the files of the SD card");
        // A species of the game keeps its models of the archive.
        assert_eq!(tab.models_of(25).iter().map(|v| v.sd).collect::<Vec<_>>(), vec![false; variants(&archive, 25).len()]);
        let _ = std::fs::remove_dir_all(&outer);
    }

    /// A form of a new species that has no model shows the first model: an import goes to the form, not to the species.
    #[test]
    fn an_import_on_a_form_of_a_new_species_goes_to_that_form() {
        use gen6_pack::table::{FormRecord, MegaCondition, SpeciesRecord};
        let species = SpeciesRecord { id: 724, model_form: 0x8000 | 52, name: "Gecqua".into(), data: vec![1; 0x50], moves: Vec::new(), evolutions: Vec::new() };
        let form = FormRecord { species: 724, form: 1, model_form: 0, data: vec![2; 0x50], mega: MegaCondition::Never, gender: None };
        let _table = crate::extras::set_for_test(gen6_pack::Table { species: vec![species], forms: vec![form] });
        let mut tab = ModelTab { variants: vec![Variant { slot: 0, file: 3, label: "Normal".into(), sd: false }], ..ModelTab::default() };
        for top_form in [0, 1] {
            tab.top_form = top_form;
            tab.shows_own_model = top_form == 0;
            let Some((Target::Pack(reference, form), name)) = tab.import_target(724) else { panic!("a new species takes a model") };
            assert_eq!((reference, usize::from(form), name), (gen6_pack::Ref::key("Gecqua"), top_form, format!("pm0724_{top_form:02}")));
        }
    }

    /// The file that the keys-only test imports, in place of the file window.
    fn pick_test_model() -> Option<PathBuf> {
        Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("modelport").join("tests").join("golden").join("model").join("body.gltf"))
    }

    /// With the dump: a species made from nothing gets a model of its own and gives it back, with the keys only. The files are the ones
    /// that the plugin reads.
    #[test]
    fn a_new_species_gets_a_model_with_the_keys() {
        use gen6_pack::pack::{ModelRef, DATA_SIZE};
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        let outer = std::env::temp_dir().join(format!("gen6_new_species_model_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&outer);
        std::fs::create_dir_all(outer.join("sdmc").join("gen6-studio")).unwrap();
        let sd = gen6_core::SdCard::open(outer.join("sdmc").to_str().unwrap()).unwrap();
        // As the button "+ New species" does: the species shows the model of Meowth.
        let mut library = gen6_pack::Library::default();
        library.add_species(&sd, "Gecqua", &[1u8; DATA_SIZE], 52).unwrap();
        library.save(&sd).unwrap();
        let table = || gen6_pack::Table::from_bytes(&sd.read(gen6_pack::library::TABLE_PATH).unwrap()).unwrap();
        let guard = crate::extras::set_for_test(table());

        let mut tab = ModelTab { pick_model_file: pick_test_model, ..ModelTab::default() };
        tab.set_sd_folder(Some(sd.models_folder()), false);
        tab.set_sd_root(Some(sd.root().to_string_lossy().to_string()));
        tab.open(&dump);

        let frame = |ctx: &egui::Context, tab: &mut ModelTab, key: Option<egui::Key>| {
            let mut input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0))), ..Default::default() };
            input.events.extend(key.map(|key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }));
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    widget::set_page_focus(ctx, true);
                    widget::update_navigation(ui);
                    tab.ui(ui, 724, 0);
                });
            });
        };
        // A new window: the focus is on the first widget of the card, the check box "Shiny".
        let press = |tab: &mut ModelTab, keys: &[egui::Key]| {
            let ctx = egui::Context::default();
            for key in [None, None].into_iter().chain(keys.iter().flat_map(|&key| [Some(key), None])) {
                frame(&ctx, tab, key);
            }
        };
        let wait = |tab: &mut ModelTab| {
            let ctx = egui::Context::default();
            let start = std::time::Instant::now();
            while tab.job.is_some() {
                assert!(start.elapsed().as_secs() < 300, "the import does not end");
                std::thread::sleep(std::time::Duration::from_millis(50));
                frame(&ctx, tab, None);
            }
        };

        use egui::Key::{ArrowDown, ArrowRight, ArrowUp, Space};
        press(&mut tab, &[Space]);
        assert!(tab.shiny, "the keys change the check box");
        press(&mut tab, &[Space]);
        assert!(!tab.shiny && tab.job.is_none());
        assert!(!tab.variants[0].sd, "the model of the game at first");
        // The touch zones: in the second row of check boxes.
        let reached = (0..6).any(|right| {
            let mut keys = vec![ArrowDown];
            keys.extend(std::iter::repeat(ArrowRight).take(right));
            keys.push(Space);
            press(&mut tab, &keys);
            tab.show_zones
        });
        assert!(reached && tab.zones.as_ref().is_some_and(|(_, present)| !present.is_empty()), "the keys show the touch zones");
        (tab.show_zones, tab.show_uv, tab.show_box, tab.show_skeleton, tab.show_relief) = (false, false, false, false, true);

        // Import: Export, then Import at its right.
        press(&mut tab, &[ArrowDown, ArrowDown, ArrowRight, egui::Key::Enter]);
        assert!(tab.job.is_some() || tab.status.as_ref().is_some_and(|(_, message)| message.starts_with("Imported")), "the keys start the import: {:?}", tab.status);
        wait(&mut tab);
        assert!(tab.status.as_ref().is_some_and(|(ok, message)| *ok && message.starts_with("Imported")), "{:?}", tab.status);
        drop(guard);
        let guard = crate::extras::set_for_test(table());
        let folder = sd.models_folder();
        tab.set_sd_folder(Some(folder.clone()), true);

        let library = gen6_pack::Library::open(&sd).unwrap();
        assert_eq!(library.packs[0].species[0].model, ModelRef::File { file: format!("pm0724_00{}", gen6_pack::library::USER_SUFFIX) });
        // What the plugin reads: the table gives the first model of the carrier 494...
        // The page reads the new model: its card of numbers, with the hitbox, is there.
        press(&mut tab, &[]);
        let numbers = tab.settings.as_ref().expect("an added species has the card of numbers").numbers();
        assert!(numbers.box_max[1] > numbers.box_min[1], "the hitbox has a height");
        assert_eq!(table().species[0].model_form, 1);
        // ...the list gives the carrier two slots...
        let raw = std::fs::read(folder.join("0.raw")).unwrap();
        assert_eq!(u32::from_le_bytes(raw[..4].try_into().unwrap()) as usize, raw.len() - 4);
        let at = 4 + (494 - 1) * 4;
        let (first, count) = (u16::from_le_bytes([raw[at], raw[at + 1]]) as usize, raw[at + 2]);
        assert_eq!(count, 2);
        // ...and the 8 files of the second slot are listed with their size, not compressed: packs with as many files as the ones of the
        // game (the importer gives them all the signature "PC", as in the models of the packs).
        let index = std::fs::read(folder.join("index.bin")).unwrap();
        let entries: HashMap<u32, u32> = index[4..].chunks_exact(8).map(|e| (u32::from_le_bytes(e[..4].try_into().unwrap()), u32::from_le_bytes(e[4..].try_into().unwrap()))).collect();
        let archive = Garc::open(&dump.archive(8)).unwrap();
        let template = variants(&archive, 25)[0].file;
        for part in 0..8 {
            let id = gen6_core::game::Game::model_file(first + 1) + part;
            let file = std::fs::read(folder.join(format!("{id}.pc"))).unwrap();
            let size = u32::from_le_bytes(file[..4].try_into().unwrap());
            assert_eq!(size as usize, file.len() - 4, "file {part}");
            assert_eq!(entries.get(&(id as u32)), Some(&size), "file {part}");
            let data = &file[4..];
            assert!(!lz::is_compressed(data), "file {part} is compressed");
            let game = archive.first_file_decompressed(template + part).unwrap();
            assert_eq!(data.get(..2), Some(&b"PC"[..]), "the signature of the file {part}");
            let count = |bytes: &[u8]| gen6_modelport::pc::entries(bytes).map(|files| files.len());
            assert_eq!(count(data), count(&game), "the number of files in the pack {part}");
        }
        // The tab reads the new model from the SD card.
        press(&mut tab, &[]);
        assert!(tab.variants[0].sd);
        assert!(tab.error.is_none(), "{:?}", tab.error);
        assert_eq!(tab.loaded.as_ref().map(|loaded| loaded.model.bones.len()), Some(4), "the skeleton of the file and the root of the game");

        // Reset: the third button of the row.
        press(&mut tab, &[ArrowDown, ArrowDown, ArrowRight, ArrowRight, egui::Key::Enter]);
        // The reset is short: it can be done before this line.
        assert!(tab.job.is_some() || tab.status.as_ref().is_some_and(|(_, message)| message.starts_with("The first model is back")), "the keys start the reset: {:?}", tab.status);
        wait(&mut tab);
        assert!(tab.status.as_ref().is_some_and(|(ok, _)| *ok), "{:?}", tab.status);
        drop(guard);
        let _guard = crate::extras::set_for_test(table());
        assert_eq!(table().species[0].model_form, 0x8000 | 52, "the model of the game is back");
        let _ = std::fs::remove_dir_all(&outer);
    }

    /// With the dump of the game: the glow that stays on changes the picture of Reshiram and Zekrom while they wait. `GLOW_PNG` set
    /// writes the pictures (before and after) in that folder.
    #[test]
    fn the_glow_that_stays_on_changes_the_picture() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let garc = Garc::open(&Dump::open(&root).unwrap().archive(8)).unwrap();
        for species in [643usize, 644] {
            let (model, textures) = read_game_model(&garc, species, 0).unwrap();
            let by_name: HashMap<String, Texture> = textures.iter().map(|t| (t.name.clone(), t.clone())).collect();
            let variant = variants(&garc, species).into_iter().next().unwrap();
            let plan = gen6_core::glow::plan(&parts(&garc, variant.file + BATTLE_MOTION_OFFSET).unwrap()).unwrap();
            let mut lit = model.clone();
            plan.show(&mut lit);
            let mut different = 0;
            // The tail is behind the Pokémon on the default view: the picture is seen from all around.
            for turn in 0..4 {
                let camera = Camera { yaw: Camera::default().yaw + turn as f32 * std::f32::consts::FRAC_PI_2, ..Camera::default() };
                let before = render(&model, &by_name, &camera, 300, 300);
                let after = render(&lit, &by_name, &camera, 300, 300);
                different += before.iter().zip(&after).filter(|(a, b)| a != b).count();
                if let Ok(folder) = std::env::var("GLOW_PNG") {
                    image::RgbaImage::from_raw(300, 300, before).unwrap().save(format!("{folder}/{species}_{turn}_before.png")).unwrap();
                    image::RgbaImage::from_raw(300, 300, after).unwrap().save(format!("{folder}/{species}_{turn}_after.png")).unwrap();
                }
            }
            assert!(different > 200, "species {species}: only {different} values changed");
        }
    }

    /// With the dump of the game, `SCAN_OUT` set: lists the species that have a part that only some motions show (a lit tail, a flame)
    /// or colors that only some motions change. Writes one line for each motion that shows more than the idle motions.
    #[test]
    fn scan_the_parts_that_only_some_motions_show() {
        let (Ok(root), Ok(out)) = (std::env::var("GEN6_DUMP"), std::env::var("SCAN_OUT")) else { return };
        let garc = Garc::open(&gen6_core::archive_path(Path::new(&root), 8)).unwrap();
        let mut text = String::new();
        for species in 1..=900usize {
            for variant in variants(&garc, species) {
                let Ok((model, _)) = read_model(&garc, variant.file, false) else { continue };
                let Some(file) = read_motion_file(&garc, variant.file + BATTLE_MOTION_OFFSET) else { continue };
                let endless = read_endless(&garc, variant.file);
                // The nodes that a motion shows at some frame.
                let shown = |look: &Look| -> std::collections::BTreeSet<String> {
                    let mut set = std::collections::BTreeSet::new();
                    let length = look.length.max(1.0) as usize;
                    for frame in (0..=length).step_by(3) {
                        let mut copy = model.clone();
                        endless.apply(&mut copy, 0.0);
                        look.apply(&mut copy, frame as f32);
                        endless.apply(&mut copy, frame as f32);
                        set.extend(copy.meshes.iter().filter(|mesh| !mesh.hidden).map(|mesh| mesh.node.clone()));
                    }
                    set
                };
                let idle: std::collections::BTreeSet<String> = (0..3).filter_map(|i| file.looks.get(i)).flat_map(|look| shown(look)).collect();
                // The range of the values of each number that a look changes.
                let ranges = |look: &Look| -> std::collections::BTreeMap<String, (f32, f32)> {
                    let mut map = std::collections::BTreeMap::new();
                    for track in &look.tracks {
                        let (mut low, mut high) = (f32::MAX, f32::MIN);
                        for frame in 0..=(look.length.max(1.0) as usize) {
                            let value = track.curve.at(frame as f32);
                            low = low.min(value);
                            high = high.max(value);
                        }
                        let entry = map.entry(format!("{}:{:?}:{}", track.material, track.property, track.axis)).or_insert((low, high));
                        entry.0 = entry.0.min(low);
                        entry.1 = entry.1.max(high);
                    }
                    map
                };
                let mut idle_ranges: std::collections::BTreeMap<String, (f32, f32)> = Default::default();
                for look in (0..2).filter_map(|i| file.looks.get(i)) {
                    for (key, (low, high)) in ranges(look) {
                        let entry = idle_ranges.entry(key).or_insert((low, high));
                        entry.0 = entry.0.min(low);
                        entry.1 = entry.1.max(high);
                    }
                }
                for index in 3..file.looks.len() {
                    let look = &file.looks[index];
                    if look.shown.is_empty() && look.tracks.is_empty() {
                        continue;
                    }
                    let extra: Vec<String> = shown(look).difference(&idle).cloned().collect();
                    let colours: Vec<String> = ranges(look)
                        .into_iter()
                        .filter(|(key, (low, high))| match idle_ranges.get(key) {
                            None => (high - low).abs() > 0.02 || *high > 0.02,
                            Some((idle_low, idle_high)) => (*high - idle_high).abs() > 0.05 || (*low - idle_low).abs() > 0.05,
                        })
                        .map(|(key, (low, high))| format!("{key} {low:.2}..{high:.2}"))
                        .collect();
                    if !extra.is_empty() || !colours.is_empty() {
                        text.push_str(&format!("{species} slot {} motion {index} ({}): shows {:?}; colors {:?}
", variant.slot, motion_name(true, index), extra, colours));
                    }
                }
            }
        }
        std::fs::write(out, text).unwrap();
    }

    /// With the dump of the game, `SCAN_OUT` set, `SCAN_SPECIES` set: describes the looks of the motions of one species.
    #[test]
    fn describe_the_looks_of_a_species() {
        let (Ok(root), Ok(out), Ok(species)) = (std::env::var("GEN6_DUMP"), std::env::var("SCAN_OUT"), std::env::var("SCAN_SPECIES")) else { return };
        let species: usize = species.parse().unwrap();
        let garc = Garc::open(&gen6_core::archive_path(Path::new(&root), 8)).unwrap();
        let mut text = String::new();
        for variant in variants(&garc, species) {
            let (model, _) = read_model(&garc, variant.file, false).unwrap();
            text.push_str(&format!("slot {} {}
", variant.slot, variant.label));
            for mesh in &model.meshes {
                text.push_str(&format!("  mesh {} hidden {} material {}
", mesh.node, mesh.hidden, mesh.material));
            }
            let endless = read_endless(&garc, variant.file);
            text.push_str(&format!("  endless: shown {:?} tracks {:?}
", endless.shown.iter().map(|s| (&s.node, s.frames.len())).collect::<Vec<_>>(), endless.tracks.iter().map(|t| (&t.material, t.axis)).collect::<Vec<_>>()));
            if let Some(file) = read_motion_file(&garc, variant.file + BATTLE_MOTION_OFFSET) {
                for (index, look) in file.looks.iter().enumerate() {
                    text.push_str(&format!("  motion {index} {}: length {} shown {:?} tracks {:?}
", motion_name(true, index), look.length, look.shown.iter().map(|s| (&s.node, s.frames.iter().filter(|f| **f).count(), s.frames.len())).collect::<Vec<_>>(), look.tracks.iter().map(|t| (&t.material, t.axis)).collect::<Vec<_>>()));
                }
            }
        }
        std::fs::write(out, text).unwrap();
    }

    #[test]
    fn the_shiny_flames_of_ponyta_are_blue_and_the_normal_ones_are_not() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        let archive = Garc::open(&dump.archive(8)).unwrap();
        let file = variants(&archive, 77).into_iter().next().unwrap().file;
        let hue = |shiny: bool| {
            let (loaded, _) = read_loaded(&archive, file, shiny, 77, 0).unwrap();
            let material = loaded.model.materials.iter().find(|m| m.name == "FireStenA").unwrap();
            let slot = |n: u8| material.stages.iter().enumerate().filter(|(k, _)| material.colour_slots[*k] == n).map(|(_, st)| st.constant).collect::<Vec<_>>();
            [slot(3), slot(4)].concat()
        };
        let (normal, shiny) = (hue(false), hue(true));
        assert!(!normal.is_empty());
        assert!(normal.iter().any(|c| c[0] > c[2]), "orange: {normal:?}");
        assert!(shiny.iter().any(|c| c[2] > c[0]), "blue: {shiny:?}");
    }
}

#[cfg(test)]
mod change_row_test {
    use super::*;

    /// With the keys only: the list, the number and the button "Apply" are all reached.
    #[test]
    fn the_keys_change_a_motion() {
        use egui::Key::{ArrowRight, ArrowUp, Enter};
        let mut change = MotionChange::default();
        let ctx = egui::Context::default();
        let press = |change: &mut MotionChange, key: Option<egui::Key>, modifiers: egui::Modifiers| {
            let mut input = egui::RawInput { modifiers, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))), ..Default::default() };
            input.events.extend(key.map(|key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }));
            let mut asked = None;
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    widget::set_page_focus(ctx, true);
                    widget::update_navigation(ui);
                    asked = change_row(ui, change, (true, 0), &[(true, 0), (true, 1)]);
                });
            });
            asked
        };
        let (none, control) = (egui::Modifiers::NONE, egui::Modifiers::COMMAND);
        press(&mut change, None, none);
        press(&mut change, None, none);
        // Control and right go to the number, up adds a step.
        for (key, modifiers) in [(ArrowRight, control), (ArrowUp, none)] {
            press(&mut change, Some(key), modifiers);
            press(&mut change, None, none);
        }
        assert!((change.speed - 1.6).abs() < 0.001, "the keys change the speed: {}", change.speed);
        press(&mut change, Some(ArrowRight), control);
        press(&mut change, None, none);
        let asked = press(&mut change, Some(Enter), none);
        assert!(matches!(asked, Some((true, 0, gen6_modelport::edit::Edit::Speed(_)))), "{asked:?}");
    }
}
