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

//! The pages Battle Weather and Overworld Weather.
//!
//! The game has two weather systems that do not share their files, and each one has its page:
//!
//! - **Battle**: the weather of a battle (Rain, Hail...). Its effects are files of the archive of the battle backgrounds (`a/1/3/6`, the
//!   same archive as the Environment page). The game chooses the files of each weather in its code.
//! - **Overworld**: the weather of a map (Rain, Fog...). Its effects are packs of the archive `a/0/6/0`: one pack for each weather, with the
//!   particles (an effect), a 3D model that covers the screen, and a 3D model for the splashes on the ground.
//!
//! A page edits the effects with the editor of the Effect page; the page of the overworld also edits the pictures of the 3D parts. A changed file
//! goes on the SD card (`battle/background/<n>.bin` for the battles, `weather/world/<n>.bin` for the world), and the plugin reads it in
//! place of the file of the game. The map that has a weather is chosen on the Zone page.

use gen6_core::SdCard;
use gen6_effect::{EffectPage, Source};
use gen6_ui::theme::color;
use gen6_ui::{egui, widget, Module, Session};

/// The archive of the battle backgrounds, with the effects of the weather of the battles.
const BATTLE_ARCHIVE: usize = 136;
/// The archive of the weather of the world.
const WORLD_ARCHIVE: usize = 60;
/// The folders of the SD card.
const BATTLE_FOLDER: &str = "battle/background";
/// The folder of the files of the world weather on the SD card.
pub const WORLD_FOLDER: &str = "weather/world";

/// The kind of a file of a weather.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    /// An effect: the page edits it.
    Effect,
    /// A 3D model: the Environment page edits its pictures.
    Model,
}

/// A weather of a battle: its name and its files.
struct Weather {
    name: &'static str,
    /// The files: the number in the archive, what the file is, and its kind.
    files: &'static [(usize, &'static str, Kind)],
}

/// The weathers of a battle, in the order of the rules of the abilities (the number of the weather is the place + 1).
const BATTLE: &[Weather] = &[
    Weather { name: "Harsh sunlight", files: &[(20, "Sunlight", Kind::Effect)] },
    Weather { name: "Rain", files: &[(22, "Rain", Kind::Effect)] },
    Weather {
        name: "Hail",
        files: &[(0, "Ice chunk (model)", Kind::Model), (1, "Ice chunk (material)", Kind::Model)],
    },
    Weather { name: "Sandstorm", files: &[(21, "Sandstorm", Kind::Effect)] },
    Weather {
        name: "Heavy rain",
        files: &[(23, "Rain", Kind::Effect), (29, "Lightning (small)", Kind::Effect), (30, "Lightning (medium)", Kind::Effect), (31, "Lightning (large)", Kind::Effect), (33, "Dark layer", Kind::Effect)],
    },
    Weather {
        name: "Extremely harsh sunlight",
        files: &[(25, "Sunlight", Kind::Effect), (26, "Fire (small)", Kind::Effect), (27, "Fire (medium)", Kind::Effect), (28, "Fire (large)", Kind::Effect), (32, "Light layer", Kind::Effect)],
    },
    Weather { name: "Strong winds", files: &[(24, "Wind and sand", Kind::Effect)] },
];

/// The weathers of a battle in X and Y. The files have other numbers, and there are no weathers of the Primal Pokémon or of Mega
/// Rayquaza. The order is the one of the rules of the abilities too.
const BATTLE_X_Y: &[Weather] = &[
    Weather { name: "Harsh sunlight", files: &[(23, "Sunlight", Kind::Effect)] },
    Weather { name: "Rain", files: &[(25, "Rain", Kind::Effect)] },
    Weather {
        name: "Hail",
        files: &[(0, "Ice chunk (model)", Kind::Model), (1, "Ice chunk (material)", Kind::Model)],
    },
    Weather { name: "Sandstorm", files: &[(24, "Sandstorm", Kind::Effect)] },
];

/// The weathers of a battle of the open game.
fn battle_weathers() -> &'static [Weather] {
    if gen6_core::game::Game::current().is_x_y() {
        BATTLE_X_Y
    } else {
        BATTLE
    }
}

/// A weather of the world: its name is the one of the Zone page. The pack of the weather is a file of the archive `a/0/6/0`.
struct WorldWeather {
    name: &'static str,
    /// The number of the file in the archive, when the weather has one.
    file: Option<usize>,
}

/// The weathers of the world, in the order of the Zone page (the number of the weather is the place).
const WORLD: &[WorldWeather] = &[
    WorldWeather { name: "Sunny", file: None },
    WorldWeather { name: "Rain", file: Some(4) },
    WorldWeather { name: "Thunderstorm", file: Some(7) },
    WorldWeather { name: "Fog", file: Some(3) },
    WorldWeather { name: "Volcanic ash", file: Some(0) },
    WorldWeather { name: "Sandstorm", file: Some(5) },
    WorldWeather { name: "Clouds", file: Some(1) },
    WorldWeather { name: "Downpour", file: Some(6) },
    WorldWeather { name: "Harsh sunlight", file: Some(2) },
];

/// The files of the weather of the world in X and Y: each one is a pack of rain, of snow or of wind, as the names inside it say.
const WORLD_X_Y: &[WorldWeather] = &[
    WorldWeather { name: "Rain 1", file: Some(0) },
    WorldWeather { name: "Rain 2", file: Some(1) },
    WorldWeather { name: "Rain 3", file: Some(2) },
    WorldWeather { name: "Snow 1", file: Some(3) },
    WorldWeather { name: "Snow 2", file: Some(4) },
    WorldWeather { name: "Snow 3", file: Some(5) },
    WorldWeather { name: "Snow 4", file: Some(6) },
    WorldWeather { name: "Snow 5", file: Some(7) },
    WorldWeather { name: "Wind", file: Some(8) },
];

/// The weathers of the world of the open game.
fn world_weathers() -> &'static [WorldWeather] {
    if gen6_core::game::Game::current().is_x_y() {
        WORLD_X_Y
    } else {
        WORLD
    }
}

/// What each part of a pack of the world weather is, from the part 1 (the part 0 is the effect).
const WORLD_PARTS: [&str; 6] = ["Screen layer (3D model)", "Screen layer (material)", "Screen layer (motion)", "Ground splash (3D model)", "Ground splash (material)", "Ground splash (motion)"];

/// A picture of a 3D part, with its texture.
struct Row {
    part: usize,
    name: String,
    width: usize,
    height: usize,
    rgba: Vec<u8>,
    texture: egui::TextureHandle,
}

/// The pictures of the 3D parts of the open world weather.
#[derive(Default)]
struct Pictures {
    /// What the rows were made for: the file and a sum of the bytes of the parts.
    made_for: Option<(usize, u64)>,
    rows: Vec<Row>,
    status: Option<(bool, String)>,
}

/// One line of the list of a page: a file of a weather.
struct Entry {
    file: usize,
    label: String,
}

/// The two systems of the game.
#[derive(Clone, Copy, PartialEq, Eq)]
enum System {
    Battle,
    Overworld,
}

impl System {
    fn title(self) -> &'static str {
        match self {
            System::Battle => "Battle Weather",
            System::Overworld => "Overworld Weather",
        }
    }

    /// The files of the weather that the page edits, in the order of the list.
    fn entries(self) -> Vec<Entry> {
        let mut list = Vec::new();
        match self {
            System::Battle => {
                for weather in battle_weathers() {
                    let effects: Vec<_> = weather.files.iter().filter(|f| f.2 == Kind::Effect).collect();
                    for &&(file, what, _) in &effects {
                        let label = if effects.len() > 1 { format!("{} - {what}", weather.name) } else { weather.name.to_string() };
                        list.push(Entry { file, label });
                    }
                }
            }
            System::Overworld => {
                for weather in world_weathers() {
                    if let Some(file) = weather.file {
                        list.push(Entry { file, label: weather.name.to_string() });
                    }
                }
            }
        }
        list
    }
}

/// The page of the weather of one system.
pub struct WeatherPage {
    system: System,
    entries: Vec<Entry>,
    /// The line of the list that is chosen, and the one that the open file was chosen for.
    selected: usize,
    applied: Option<usize>,
    effect: EffectPage,
    pictures: Pictures,
    retired: gen6_ui::retired::Retired,
}

impl WeatherPage {
    /// The page of the weather of the battles.
    pub fn battle() -> Self {
        Self::new(System::Battle)
    }

    /// The page of the weather of the maps.
    pub fn overworld() -> Self {
        Self::new(System::Overworld)
    }

    fn new(system: System) -> Self {
        let entries = system.entries();
        let files = Some(entries.iter().map(|e| (e.file, e.label.clone())).collect());
        let title = system.title();
        let source = match system {
            System::Battle => Source { title, archive: BATTLE_ARCHIVE, folder: BATTLE_FOLDER, files, packed: false, compressed: false },
            System::Overworld => Source { title, archive: WORLD_ARCHIVE, folder: WORLD_FOLDER, files, packed: true, compressed: true },
        };
        WeatherPage { system, entries, selected: 0, applied: None, effect: EffectPage::with_source(source), pictures: Pictures::default(), retired: Default::default() }
    }
}

/// Turns a picture upside down: the pictures of the 3D models start from the bottom row.
fn flip_rows(rgba: &[u8], width: usize) -> Vec<u8> {
    rgba.chunks(width * 4).rev().flatten().copied().collect()
}

/// A sum that changes when a byte changes (to know when the pictures must be read again).
fn sum(parts: &[(usize, &[u8])]) -> u64 {
    parts.iter().flat_map(|(_, bytes)| bytes.iter()).fold(0xcbf29ce484222325u64, |hash, &byte| (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3))
}

impl WeatherPage {
    /// The pictures of the 3D parts of the open pack: they are read again when the parts or the file change.
    fn refresh_pictures(&mut self, ctx: &egui::Context) {
        let file = self.effect.file();
        let parts = self.effect.other_parts();
        let stamp = (file, sum(&parts));
        if self.pictures.made_for == Some(stamp) {
            return;
        }
        let mut rows = Vec::new();
        for (part, bytes) in &parts {
            if let Ok(list) = gen6_core::model::parse_textures(bytes) {
                for texture in list {
                    let rgba = flip_rows(&texture.rgba, texture.width);
                    let image = egui::ColorImage::from_rgba_unmultiplied([texture.width, texture.height], &rgba);
                    let handle = gen6_ui::textures::load(ctx, format!("weather/{file}/{part}/{}", texture.name), image, egui::TextureOptions::LINEAR);
                    rows.push(Row { part: *part, name: texture.name, width: texture.width, height: texture.height, rgba, texture: handle });
                }
            }
        }
        for old in self.pictures.rows.drain(..) {
            self.retired.keep(old.texture);
        }
        self.pictures.rows = rows;
        self.pictures.made_for = Some(stamp);
    }

    /// Saves a picture of a 3D part as a PNG, or replaces it by a PNG of the same size.
    fn picture_request(&mut self, export: Option<usize>, import: Option<usize>) {
        if let Some(at) = export {
            let row = &self.pictures.rows[at];
            if let Some(path) = gen6_ui::dialog::FileDialog::new().set_file_name(format!("{}.png", row.name)).add_filter("PNG picture", &["png"]).save_file() {
                let result = image::RgbaImage::from_raw(row.width as u32, row.height as u32, row.rgba.clone()).ok_or("Bad picture.".to_string()).and_then(|img| img.save(&path).map_err(|e| e.to_string()));
                self.pictures.status = Some(match result {
                    Ok(()) => (true, format!("Saved {}.", path.display())),
                    Err(message) => (false, message),
                });
            }
        }
        if let Some(at) = import {
            let (part, name) = (self.pictures.rows[at].part, self.pictures.rows[at].name.clone());
            if let Some(path) = gen6_ui::dialog::FileDialog::new().add_filter("PNG picture", &["png"]).pick_file() {
                let result = (|| -> Result<(), String> {
                    let image = image::open(&path).map_err(|e| e.to_string())?.to_rgba8();
                    let bytes = self.effect.other_parts().into_iter().find(|(n, _)| *n == part).map(|(_, b)| b.to_vec()).ok_or("This part is not in the pack.")?;
                    let new = gen6_core::model::replace_texture(&bytes, &name, &flip_rows(image.as_raw(), image.width() as usize))?;
                    self.effect.set_part(part, &new)
                })();
                self.pictures.status = Some(match result {
                    Ok(()) => (true, format!("{name} is replaced.")),
                    Err(message) => (false, message),
                });
            }
        }
    }
}

/// The pictures of the 3D parts of the world weather, with a button to save and a button to replace each one. Gives the one that was asked
/// to be saved and the one that was asked to be replaced.
fn pictures_card(pictures: &Pictures, ui: &mut egui::Ui) -> (Option<usize>, Option<usize>) {
    let mut export: Option<usize> = None;
    let mut import: Option<usize> = None;
    egui::CollapsingHeader::new(format!("3D parts ({})", pictures.rows.len())).id_salt("weather_pictures").show(ui, |ui| {
        for (at, row) in pictures.rows.iter().enumerate() {
            ui.horizontal(|ui| {
                let side = 72.0;
                let scale = (side / row.width as f32).min(side / row.height as f32).min(4.0);
                ui.allocate_ui(egui::vec2(side, side), |ui| {
                    ui.centered_and_justified(|ui| {
                        ui.add(egui::Image::new((row.texture.id(), egui::vec2(row.width as f32 * scale, row.height as f32 * scale))));
                    });
                });
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new(&row.name).strong());
                    ui.label(widget::hint(&format!("{} - {} x {} pixels", WORLD_PARTS.get(row.part - 1).copied().unwrap_or("3D part"), row.width, row.height)));
                    ui.horizontal(|ui| {
                        if widget::button(ui, "Export") {
                            export = Some(at);
                        }
                        if widget::button(ui, "Import") {
                            import = Some(at);
                        }
                    });
                });
            });
        }
        if let Some((good, message)) = &pictures.status {
            ui.label(egui::RichText::new(message).color(if *good { color::GREEN } else { color::ROSE }));
        }
    });
    (export, import)
}

impl Module for WeatherPage {
    fn title(&self) -> &str {
        self.system.title()
    }

    fn side_name(&self) -> &str {
        // The section of the side bar says which weather it is.
        "Weather"
    }

    fn icon(&self) -> &str {
        "🌧"
    }

    fn unsaved(&self) -> bool {
        self.effect.unsaved()
    }

    fn save_changes(&mut self, ctx: &egui::Context, session: &mut Session) {
        self.effect.save_changes(ctx, session);
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        self.retired.tick(ui.ctx());
        ui.heading(self.system.title());
        if session.dump.is_none() {
            widget::missing_card(ui, session.missing().unwrap_or("Choose the dump of the game on the Home page."));
            return;
        }
        let overworld = self.system == System::Overworld;
        if self.applied != Some(self.selected) {
            self.effect.choose(self.entries[self.selected].file);
            self.applied = Some(self.selected);
        }
        let names: Vec<String> = self.entries.iter().map(|e| e.label.clone()).collect();
        let selected = self.selected;
        if overworld {
            self.refresh_pictures(ui.ctx());
        }
        let (mut export, mut import) = (None, None);
        let page = &mut self.effect;
        page.set_picker(&names, selected + 1);
        let pictures = &self.pictures;
        page.show_with(ui, session, false, &mut |ui| {
            if overworld && !pictures.rows.is_empty() {
                (export, import) = pictures_card(pictures, ui);
            }
        });
        let (picked, asking, open) = (page.picked(), page.asking(), page.file());
        if export.is_some() || import.is_some() {
            self.picture_request(export, import);
        }
        if let Some(picked) = picked.filter(|p| (1..=self.entries.len()).contains(p)) {
            self.selected = picked - 1;
        }
        // The window of the changes was answered with Stay: the list shows the file that is still open.
        if !asking && self.applied == Some(self.selected) && open != self.entries[self.selected].file {
            if let Some(at) = self.entries.iter().position(|e| e.file == open) {
                self.selected = at;
                self.applied = Some(at);
            }
        }
    }
}

/// The files of the weather on the SD card, for the tests of other crates.
pub fn sd_files(sd: &SdCard) -> Vec<String> {
    let mut files = sd.files_in(WORLD_FOLDER);
    files.extend(sd.files_in(BATTLE_FOLDER));
    files
}

#[cfg(test)]
mod test {
    use super::*;
    use gen6_core::{Dump, Garc};

    #[test]
    fn the_names_are_the_ones_of_the_rules() {
        for (place, weather) in battle_weathers().iter().enumerate() {
            let (number, name) = gen6_rules::WEATHERS[place];
            assert_eq!(number as usize, place + 1);
            assert_eq!(weather.name, name);
        }
    }

    /// With the dump: every effect of the weather opens as an effect, the packs of the world have the parts that the page names, and a new
    /// first part of another size keeps the pack readable.
    #[test]
    fn the_files_of_the_weather_are_read_and_a_pack_is_made_again() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        let battle = Garc::open(&dump.archive(BATTLE_ARCHIVE)).unwrap();
        for weather in battle_weathers() {
            for &(file, label, kind) in weather.files {
                let bytes = battle.first_file_decompressed(file).unwrap();
                match kind {
                    Kind::Effect => assert!(gen6_effect::Effect::parse(&bytes).is_ok(), "{} {label}", weather.name),
                    Kind::Model => assert_eq!(&bytes[..4], b"BCH\0", "{} {label}", weather.name),
                }
            }
        }
        let world = Garc::open(&dump.archive(WORLD_ARCHIVE)).unwrap();
        let mut checked = 0;
        for weather in world_weathers() {
            let Some(file) = weather.file else { continue };
            let pack = world.first_file_decompressed(file).unwrap();
            let parts = gen6_effect::pack_parts(&pack).unwrap();
            // X and Y: a pack has the effect, and for rain the model and the material of the splashes.
            let x_y = dump.game().is_x_y();
            assert!(if x_y { !parts.is_empty() } else { parts.len() == 4 || parts.len() == 7 }, "{}: {} parts", weather.name, parts.len());
            assert!(gen6_effect::Effect::parse(&pack[parts[0].0..parts[0].1]).is_ok(), "{}", weather.name);
            if parts.len() > 1 {
                assert_eq!(&pack[parts[1].0..parts[1].0 + 4], b"BCH\0");
            }
            // The same bytes in the first part give the same pack.
            assert_eq!(gen6_effect::with_first_part(&pack, &pack[parts[0].0..parts[0].1]).unwrap(), pack);
            checked += 1;
        }
        assert_eq!(checked, if dump.game().is_x_y() { 9 } else { 8 }, "the packs of the world weather were checked");
    }

    /// With the dump: with the keys alone, the list of each page opens the files of its weathers.
    #[test]
    fn the_keys_reach_the_list() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let folder = std::env::temp_dir().join(format!("gen6_weather_keys_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let dump = Dump::open(&root).unwrap();
        for mut page in [WeatherPage::battle(), WeatherPage::overworld()] {
            let sd = SdCard::open_with(&folder.to_string_lossy(), Some(folder.join("work"))).unwrap();
            let mut session = Session { dump: Some(dump.clone()), sd: Some(sd), focus_page: true, ..Session::default() };
            let ctx = egui::Context::default();
            let mut frame = |page: &mut WeatherPage, key: Option<(egui::Key, egui::Modifiers)>| {
                let events = key.map(|(key, modifiers)| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers });
                let modifiers = key.map_or_else(Default::default, |(_, modifiers)| modifiers);
                let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1326.0, 785.0))), events: events.into_iter().collect(), modifiers, ..Default::default() };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        widget::update_navigation(ui);
                        page.ui(ui, &mut session);
                    });
                });
            };
            let active = || ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("gen6_active_widget")));
            for _ in 0..3 {
                frame(&mut page, None);
            }
            // The focus starts on the list of the weathers; Down chooses the next one and opens its file.
            assert!(active().is_some(), "the list has the focus");
            assert_eq!(page.selected, 0);
            frame(&mut page, Some((egui::Key::ArrowDown, egui::Modifiers::NONE)));
            frame(&mut page, None);
            frame(&mut page, None);
            assert_eq!(page.selected, 1, "{}", page.title());
            assert_eq!(page.effect.file(), page.entries[1].file);
            assert!(!page.unsaved(), "the keys that choose change nothing");
        }
        let _ = std::fs::remove_dir_all(&folder);
    }
}
