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

//! The World page of Gen6 Studio: the editor of the blocks, the tiles, the events and the models of the maps.
#![allow(dead_code)]

mod bch;
mod bch_edit;
mod camera_zones;
mod catalog;
mod config;
mod data;
mod dict;
mod edit;
mod editor;
mod decoration;
mod events;
mod garc;
mod gltf_export;
mod gltf_import;
mod icon;
mod import;
mod models;
mod objects;
mod photo;
pub mod names;
pub use events::{check_maps, MapProblem};
pub use objects::{MapObject, MapObjects, ObjectState};
pub use photo::{place_widget, place_widget_with, set_dump, PlaceFields, PlaceShows, place_photo, Photo, PHOTO_SIZE};
mod plugin_dir;
mod scripts;
mod stamps;
mod thumb;
mod top_view;
pub mod transfer;
mod props;
mod versions;
mod viewer;

use gen6_ui::theme::color;
use gen6_ui::{egui, widget, Module, Session};
use std::path::{Path, PathBuf};

/// The key where the application keeps the graphics of the window, for the pages that draw in 3D.
pub const RENDER_STATE_KEY: &str = "gen6_wgpu_render_state";

/// A camera of the game: where it is and what it looks at, in the units of the world, and its angle of view in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub eye: [f32; 3],
    pub target: [f32; 3],
    pub field: f32,
    /// The way to the top of the picture.
    pub up: [f32; 3],
}

/// A picture over the map, with the distance of each pixel along the look of the camera: the map hides what is behind it.
#[derive(Clone, Debug, Default)]
pub struct Cover {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
    pub depth: Vec<f32>,
}

/// The height of the ground at a place, in tiles of the world: the first ground under a height in units.
pub type Ground<'a> = &'a dyn Fn(f32, f32, f32) -> f32;

/// A character of the events of a map.
#[derive(Clone, Copy, Debug)]
pub struct Person {
    /// Its number on the map, as the scripts name it.
    pub number: u16,
    pub model: u16,
    /// The file of the model, when it has one.
    pub pack: Option<usize>,
    pub x: u16,
    pub z: u16,
    /// The height of its feet, in units.
    pub height: f32,
    pub facing: u8,
    /// The script that talking to it starts.
    pub script: u16,
    pub hide_flag: u16,
}

/// Who is on a map.
#[derive(Clone, Debug)]
pub struct Cast {
    pub map: usize,
    pub people: Vec<Person>,
    /// The places that start a script when the player walks on them: the script, the column and the row.
    pub starts: Vec<(u16, u16, u16)>,
}

/// The folder of the SD card with the text files of the maps of the older versions.
fn old_folder(sd: &gen6_core::SdCard) -> PathBuf {
    sd.root().parent().map(|sdmc| sdmc.join("sango")).unwrap_or_else(|| PathBuf::from("sango"))
}

/// The characters and the starts of the events of a map.
fn cast_of(map: usize, now: &events::MapEvents, models: &mut models::ModelBank) -> Cast {
    let people = now.characters.iter().map(|c| Person { number: c.local_id, model: c.model, pack: models.pack_of(c.model), x: c.x, z: c.z, height: c.height, facing: c.facing, script: c.script, hide_flag: c.hide_flag }).collect();
    Cast { map, people, starts: now.triggers.iter().map(|t| (t.id, t.x, t.z)).collect() }
}

/// A view of a map that is only looked at, for the pages that play something on it.
#[derive(Default)]
pub struct MapPreview {
    viewer: Option<viewer::Viewer>,
    error: Option<String>,
    root: Option<PathBuf>,
    /// What the scripts did to the objects of the map, and the frame of the animations that always play.
    pub objects: Vec<ObjectState>,
    pub time: f32,
}

impl MapPreview {
    /// Draws the map in `rect`, then what `scene` gives once the map is open: the camera and the picture over the map. Says what happens when the map is not there yet.
    pub fn show(&mut self, ui: &mut egui::Ui, session: &Session, rect: egui::Rect, map: usize, scene: &mut dyn FnMut(Ground) -> (Option<Shot>, Option<std::sync::Arc<Cover>>)) -> Result<bool, String> {
        let (Some(dump), Some(sd)) = (session.dump.as_ref(), session.sd.as_ref()) else { return Ok(false) };
        let root = dump.root().to_path_buf();
        if self.root.as_deref() != Some(root.as_path()) {
            *self = MapPreview { root: Some(root.clone()), ..MapPreview::default() };
        }
        if self.viewer.is_none() && self.error.is_none() {
            let gen6 = old_folder(sd);
            let state = ui.ctx().data(|d| d.get_temp::<eframe::egui_wgpu::RenderState>(egui::Id::new(RENDER_STATE_KEY)));
            match state {
                Some(state) => match open(&state, &root, &gen6, &sd.overworld_folder(), &sd.local().join("overworld")) {
                    Ok(viewer) => self.viewer = Some(viewer),
                    Err(message) => self.error = Some(message),
                },
                None => self.error = Some("The graphics card is not available.".into()),
            }
        }
        if let Some(message) = &self.error {
            return Err(message.clone());
        }
        let MapPreview { viewer, objects, time, .. } = self;
        Ok(viewer.as_mut().is_some_and(|viewer| viewer.playback(ui, rect, map, (objects, *time), scene)))
    }

    /// The place of the ground under a point of the view: the column, the height in units and the row.
    pub fn ground_at(&self, at: eframe::egui::Pos2) -> Option<(f32, f32, f32)> {
        self.viewer.as_ref()?.ground_under(at)
    }

    /// Who is on the map that is shown.
    pub fn cast(&mut self) -> Option<Cast> {
        self.viewer.as_mut()?.cast()
    }
}

/// The World page: the maps of the game, their ground, their objects, their events and their models.
#[derive(Default)]
pub struct Overworld {
    viewer: Option<viewer::Viewer>,
    /// What went wrong when the editor opened.
    error: Option<String>,
    /// The dump of the game that the editor was opened for.
    root: Option<PathBuf>,
    /// The frames that the page waited before it opened the editor: the page is drawn first, and the opening takes some seconds.
    waited: u32,
    /// The map that the pages of the maps share.
    shared_map: widget::SharedMap,
}

/// Opens the editor on the block that was open the last time.
fn open(state: &eframe::egui_wgpu::RenderState, root: &Path, gen6: &Path, maps: &Path, own: &Path) -> Result<viewer::Viewer, String> {
    // The files of the maps are in the folder of the studio of the SD card, the files of the editor in the workspace.
    plugin_dir::set_maps(maps);
    config::set_folder(own);
    let arc = config::archives(Some(&root.to_string_lossy()))?;
    // The block of the last time can be gone (a new block whose file of the SD card was removed): the first block of the game opens then.
    let (block, scene) = match config::load().block.map(|block| (block, data::load_scene_from(&arc, block, None, None))) {
        Some((block, Ok(scene))) => (block, scene),
        _ => (4, data::load_scene_from(&arc, 4, None, None)?),
    };
    let mut editor = editor::Editor::new(&arc, block)?;
    editor.set_tileset(scene.tileset);
    let viewer = viewer::Viewer::new(state, gen6, scene.textures, editor, format!("Block {block}"), arc)?;
    // The plugin reads the text files of the events (map_events.txt) in its own folder of the SD card, `plugin` in the folder of the studio:
    // the lines of the characters go there, not in the old folder `gen6`.
    if let Some(studio) = maps.parent() {
        let plugin = studio.join("plugin");
        move_old_events(gen6, &plugin);
        plugin_dir::set(&plugin);
    }
    Ok(viewer)
}

/// The file of the events that the older versions wrote in `gen6` goes to the folder of the plugin, when the plugin has no file yet.
fn move_old_events(gen6: &Path, plugin: &Path) {
    let (old, new) = (gen6.join("map_events.txt"), plugin.join("map_events.txt"));
    if old.is_file() && !new.exists() {
        let _ = std::fs::create_dir_all(plugin);
        if std::fs::rename(&old, &new).is_err() {
            if std::fs::copy(&old, &new).is_ok() {
                let _ = std::fs::remove_file(&old);
            }
        }
    }
}

impl Module for Overworld {
    fn title(&self) -> &str {
        "World"
    }

    fn icon(&self) -> &str {
        "🗺"
    }

    fn unsaved(&self) -> bool {
        self.viewer.as_ref().is_some_and(viewer::Viewer::unsaved)
    }

    fn manual_save(&self) -> bool {
        true
    }

    fn save_changes(&mut self, _ctx: &egui::Context, _session: &mut Session) {
        if let Some(viewer) = self.viewer.as_mut() {
            viewer.save();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        // The application draws the pages that are not open out of sight to load them: the editor opens when it is seen.
        if !ui.is_visible() {
            return;
        }
        let (Some(dump), Some(sd)) = (session.dump.as_ref(), session.sd.as_ref()) else {
            ui.heading("World");
            ui.add_space(8.0);
            widget::missing_card(ui, session.missing().unwrap_or("Choose the dump of the game and the SD card on the Home page."));
            return;
        };
        let root = dump.root().to_path_buf();
        scripts::refresh_created(sd);
        // The text files of the maps (the scripts, the events) stay in the folder `gen6` of the SD card, next to the folder of the studio.
        let gen6 = old_folder(sd);
        let (maps, own) = (sd.overworld_folder(), sd.local().join("overworld"));
        if self.root.as_deref() != Some(root.as_path()) {
            *self = Overworld { root: Some(root.clone()), ..Overworld::default() };
        }
        if self.viewer.is_none() && self.error.is_none() {
            if self.waited < 2 {
                self.waited += 1;
                ui.heading("World");
                ui.add_space(8.0);
                ui.label(widget::hint("Opening the map…"));
                ui.ctx().request_repaint();
                return;
            }
            let state = ui.ctx().data(|d| d.get_temp::<eframe::egui_wgpu::RenderState>(egui::Id::new(RENDER_STATE_KEY)));
            match state {
                Some(state) => match open(&state, &root, &gen6, &maps, &own) {
                    Ok(viewer) => self.viewer = Some(viewer),
                    Err(message) => self.error = Some(message),
                },
                None => self.error = Some("The graphics card is not available.".into()),
            }
        }
        if let Some(message) = self.error.clone() {
            ui.heading("World");
            ui.add_space(8.0);
            widget::card(ui, |ui| {
                ui.set_width(560.0_f32.min(ui.available_width()));
                ui.label(egui::RichText::new("The map did not open").color(color::ROSE).strong());
                ui.add_space(4.0);
                ui.label(widget::hint(&message));
                ui.add_space(8.0);
                if widget::button(ui, "Try again") {
                    self.error = None;
                    self.waited = 0;
                }
            });
            return;
        }
        if let Some(viewer) = self.viewer.as_mut() {
            // A page asked for a place: the map opens and the next click on the ground is the answer.
            if let Some(request) = widget::pending_place(ui.ctx()) {
                if !viewer.place_wanted {
                    viewer.place_wanted = true;
                    viewer.place_picked = None;
                    viewer.show_map(usize::from(request.map));
                }
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(format!("Click the ground where the player stands (map {}).", request.map)).strong().color(color::ACCENT));
                    if widget::button(ui, "Cancel") || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        viewer.place_wanted = false;
                        widget::finish_place(ui.ctx(), None);
                    }
                });
                if let Some(picked) = viewer.place_picked.take() {
                    viewer.place_wanted = false;
                    widget::finish_place(ui.ctx(), Some(picked));
                }
            } else {
                viewer.place_wanted = false;
            }
            if let Some(map) = self.shared_map.follow(ui.ctx(), viewer.current_map()) {
                viewer.show_map(map);
            }
            viewer.ui(ui);
            self.shared_map.share(ui.ctx(), viewer.current_map());
        }
        // Files of the maps were written: the game reads them again.
        if edit::take_lists_changed() {
            if let Err(message) = sd.bump_reload("overworld") {
                self.error = Some(message);
            }
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// The dump of the game, when `GEN6_DUMP` gives it.
    fn dump() -> Option<String> {
        let root = std::env::var("GEN6_DUMP").ok()?;
        config::archives(Some(&root)).ok()
    }


    /// With the dump: a block that the editor reads and writes again is the block of the game, byte for byte once decompressed.
    #[test]
    fn a_block_goes_through_the_editor_and_comes_back_identical() {
        let Some(arc) = dump() else { return };
        let files = garc::read(&garc::locate(&arc, garc::Archive::Blocks)).unwrap();
        for block in [4usize, 5, 42] {
            let original = files[block][0].clone();
            let expected = if original[0] == 0x11 { gen6_core::lz::decompress(&original).unwrap() } else { original };
            let written = edit::EditableBlock::load(&arc, block).unwrap().to_bytes().unwrap();
            let again = if written[0] == 0x11 { gen6_core::lz::decompress(&written).unwrap() } else { written };
            assert!(again == expected, "block {block} changed");
        }
    }

    /// With the dump: the pictures of a tileset are decoded (the size of each is its width, its height and 4 bytes).
    #[test]
    fn the_pictures_of_a_block_are_decoded() {
        let Some(arc) = dump() else { return };
        let scene = data::load_scene_from(&arc, 4, None, None).unwrap();
        assert!(!scene.meshes.is_empty() && !scene.textures.is_empty());
        for texture in scene.textures.values() {
            assert_eq!(texture.rgba.len(), texture.width * texture.height * 4, "{}", texture.name);
        }
    }

    /// With the dump: the events of the maps are read and written again like the game has them.
    #[test]
    fn the_events_of_the_maps_are_written_again_like_the_game_has_them() {
        let Some(arc) = dump() else { return };
        let maps = garc::read(&garc::locate(&arc, garc::Archive::Maps)).unwrap();
        let (mut same, mut read) = (0, 0);
        for file in &maps {
            let Some(raw) = file.first() else { continue };
            let data = if raw[0] == 0x11 { gen6_core::lz::decompress(raw).unwrap() } else { raw.clone() };
            let Ok((_, parts)) = gen6_core::bundle::split(&data) else { continue };
            let Some(part) = parts.get(1) else { continue };
            let Ok(events) = events::MapEvents::parse(part) else { continue };
            read += 1;
            let rebuilt = events.to_bytes();
            let common = part.len().min(rebuilt.len());
            if rebuilt[..common] == part[..common] && rebuilt.len() - common < 4 {
                same += 1;
            }
        }
        assert!(read > 100 && same == read, "{same} of {read} maps are identical");
    }

    /// With the dump: the events of a map go back to the game; what other pages wrote in the file of the map stays.
    #[test]
    fn the_events_of_the_game_come_back_without_the_rest_of_the_file() {
        let Some(arc) = dump() else { return };
        let maps = garc::read(&garc::locate(&arc, garc::Archive::Maps)).unwrap();
        let game = gen6_core::lz::decompress(&maps[6][0]).unwrap();
        let folder = std::env::temp_dir().join(format!("gen6_overworld_reset_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("zone")).unwrap();
        let (sd, file) = (folder.to_string_lossy().to_string(), folder.join("zone/6.bin"));
        // The file of the card has other events and other settings.
        let parts = gen6_core::bundle::split(&game).unwrap().1;
        let mut changed_events = events::MapEvents::parse(parts[1]).unwrap();
        changed_events.warps.clear();
        let mut settings = parts[0].to_vec();
        settings[8] ^= 1;
        let with_events = gen6_core::bundle::replace_part_with(&game, 1, &changed_events.to_bytes(), 4).unwrap();
        let both = gen6_core::bundle::replace_part_with(&with_events, 0, &settings, 4).unwrap();
        std::fs::write(&file, gen6_core::lz::compress_lz11(&both)).unwrap();
        events::remove_map_events(&arc, &sd, 6).unwrap();
        let after = gen6_core::lz::decompress(&std::fs::read(&file).unwrap()).unwrap();
        let after = gen6_core::bundle::split(&after).unwrap().1;
        assert!(after[1] == parts[1] && after[0] == settings.as_slice());
        // Only the events are changed: the file leaves the card.
        std::fs::write(&file, gen6_core::lz::compress_lz11(&with_events)).unwrap();
        events::reset_map(&arc, &sd, 6).unwrap();
        assert!(!file.exists());
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// The list of a folder: a file is added, and taken away again.
    #[test]
    fn the_list_of_a_folder_follows_its_files() {
        let folder = std::env::temp_dir().join(format!("gen6_overworld_index_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        edit::write_index(&folder, 7, 100).unwrap();
        edit::write_index(&folder, 3, 50).unwrap();
        assert_eq!(gen6_core::file_lists::parse_index(&std::fs::read(folder.join("index.bin")).unwrap()).unwrap(), vec![(3, 50), (7, 100)]);
        edit::remove_index(&folder, 3).unwrap();
        edit::remove_index(&folder, 7).unwrap();
        assert!(!folder.join("index.bin").exists(), "a folder without a file has no list");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// The tree of the names of a model has the node of the root and one node for each name, in the form of the file.
    #[test]
    fn the_dictionary_of_a_model_has_one_node_for_each_name() {
        let names: Vec<&[u8]> = vec![b"BodyA", b"Eye", b"Mouth"];
        let nodes = dict::build(&names, &[0, 6, 10]);
        assert_eq!(nodes.len(), 4);
        assert_eq!(nodes[0].bit, u32::MAX);
        assert_eq!(dict::Node::from_bytes(&nodes[2].to_bytes()), nodes[2]);
        assert_eq!(nodes[1].name, 0);
        assert_eq!(nodes[3].name, 10);
    }
}

// The name of a new map in the list of the plugin: the page Map Data changes it too.
pub use edit::{remove_index, write_index};
pub use events::rename_map;
