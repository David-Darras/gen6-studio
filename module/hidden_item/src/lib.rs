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

//! The Hidden Items page: the hidden items of the game and the random hidden items.
//!
//! A hidden item is an item on a tile of a map, found with the Dowsing Machine, that can come back after a number of days. A random
//! hidden item has six items that it can hold, and can be a mirage spot. The game has 171 and 33.
//!
//! The files of the SD card have a line for each one that changed, the others stay the ones of the game:
//! - `hidden_item/items.csv`: `number,item,map,tile_x,height,tile_z,respawn_rate,placed` (number 1 to 171).
//! - `hidden_item/random.csv`: `number,map,tile_x,height,tile_z,mirage,item1,item2,item3,item4,item5,item6` (number 1 to 33).
//!
//! The plugin reads the files when the game starts.

mod game;

use sango_core::SdCard;
use sango_ui::picker::{picker, Group};
use sango_ui::theme::color;
use sango_ui::{egui, widget, Module, Session};

pub const ITEMS_PATH: &str = "hidden_item/items.csv";
pub const RANDOM_PATH: &str = "hidden_item/random.csv";

/// One hidden item.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Hidden {
    pub item: u16,
    pub map: u16,
    pub x: i16,
    pub height: i16,
    pub z: i16,
    /// The days before the item comes back, 0 to 127.
    pub respawn: u8,
    /// True when the item is on the map from the start of the game.
    pub placed: bool,
}

/// One random hidden item.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Random {
    pub map: u16,
    pub x: i16,
    pub height: i16,
    pub z: i16,
    pub mirage: bool,
    pub items: [u16; 6],
}

/// The two tables.
#[derive(Clone, PartialEq, Debug)]
pub struct Tables {
    pub hidden: Vec<Hidden>,
    pub random: Vec<Random>,
}

impl Tables {
    /// The tables of the game.
    pub fn game() -> Tables {
        Tables {
            hidden: game::HIDDEN.iter().map(|r| Hidden { item: r[0] as u16, map: r[1] as u16, x: r[2] as i16, height: r[3] as i16, z: r[4] as i16, respawn: r[5] as u8, placed: r[6] != 0 }).collect(),
            random: game::RANDOM
                .iter()
                .map(|r| Random { map: r[0] as u16, x: r[1] as i16, height: r[2] as i16, z: r[3] as i16, mirage: r[4] != 0, items: [r[5] as u16, r[6] as u16, r[7] as u16, r[8] as u16, r[9] as u16, r[10] as u16] })
                .collect(),
        }
    }

    /// The text of the file of the hidden items: a line for each one that is not the one of the game.
    pub fn items_text(&self) -> String {
        let game = Tables::game();
        let mut out = String::from("# number,item,map,tile_x,height,tile_z,respawn_rate,placed\n");
        for (i, (now, was)) in self.hidden.iter().zip(&game.hidden).enumerate() {
            if now != was {
                out += &format!("{},{},{},{},{},{},{},{}\n", i + 1, now.item, now.map, now.x, now.height, now.z, now.respawn, now.placed as u8);
            }
        }
        out
    }

    /// The text of the file of the random hidden items.
    pub fn random_text(&self) -> String {
        let game = Tables::game();
        let mut out = String::from("# number,map,tile_x,height,tile_z,mirage,item1,item2,item3,item4,item5,item6\n");
        for (i, (now, was)) in self.random.iter().zip(&game.random).enumerate() {
            if now != was {
                let items: Vec<String> = now.items.iter().map(|item| item.to_string()).collect();
                out += &format!("{},{},{},{},{},{},{}\n", i + 1, now.map, now.x, now.height, now.z, now.mirage as u8, items.join(","));
            }
        }
        out
    }

    /// True when a line of a file would change the game.
    pub fn is_game(&self) -> bool {
        *self == Tables::game()
    }

    /// Puts the lines of the two files over the tables of the game. A line that is not understood is left out.
    pub fn read(items: Option<&str>, random: Option<&str>) -> Tables {
        let mut tables = Tables::game();
        for line in items.unwrap_or("").lines().filter(|l| !l.trim_start().starts_with('#')) {
            let n: Vec<i64> = line.split(',').filter_map(|f| f.trim().parse().ok()).collect();
            if n.len() == 8 && (1..=171).contains(&n[0]) && n[1] >= 0 && n[1] <= 65535 && n[2] >= 0 && n[2] <= 65535 && (0..=127).contains(&n[6]) {
                tables.hidden[n[0] as usize - 1] = Hidden { item: n[1] as u16, map: n[2] as u16, x: n[3] as i16, height: n[4] as i16, z: n[5] as i16, respawn: n[6] as u8, placed: n[7] != 0 };
            }
        }
        for line in random.unwrap_or("").lines().filter(|l| !l.trim_start().starts_with('#')) {
            let n: Vec<i64> = line.split(',').filter_map(|f| f.trim().parse().ok()).collect();
            if n.len() == 12 && (1..=33).contains(&n[0]) && n[1] >= 0 && n[1] <= 65535 && n[6..].iter().all(|item| (0..=65535).contains(item)) {
                let mut items = [0u16; 6];
                for (slot, item) in items.iter_mut().zip(&n[6..]) {
                    *slot = *item as u16;
                }
                tables.random[n[0] as usize - 1] = Random { map: n[1] as u16, x: n[2] as i16, height: n[3] as i16, z: n[4] as i16, mirage: n[5] != 0, items };
            }
        }
        tables
    }

    /// Reads the files of the SD card.
    pub fn load(sd: Option<&SdCard>) -> Tables {
        let text = |path: &str| sd.and_then(|sd| sd.read(path)).and_then(|bytes| String::from_utf8(bytes).ok());
        Tables::read(text(ITEMS_PATH).as_deref(), text(RANDOM_PATH).as_deref())
    }
}

fn item_name(id: u16) -> String {
    sango_species::ITEM_NAMES.get(id as usize).map(|name| name.to_string()).unwrap_or_else(|| format!("Item {id}"))
}

/// The page.
pub struct HiddenItemPage {
    /// 0 for the hidden items, 1 for the random ones.
    tab: usize,
    selected: [u16; 2],
    tables: Tables,
    saved: Tables,
    loaded_for: Option<std::path::PathBuf>,
    history: sango_ui::history::History<Tables>,
    history_key: u64,
    status: Option<(bool, String)>,
}

impl Default for HiddenItemPage {
    fn default() -> Self {
        HiddenItemPage { tab: 0, selected: [0, 0], tables: Tables::game(), saved: Tables::game(), loaded_for: None, history: Default::default(), history_key: 0, status: None }
    }
}

impl HiddenItemPage {
    fn changed(&self) -> bool {
        self.tables != self.saved
    }

    fn save(&mut self, sd: &SdCard) {
        let write = |path: &str, text: String, same: bool| -> Result<(), String> {
            if same { sd.remove(path).map(|_| ()) } else { sd.write(path, text.as_bytes()).map(|_| ()) }.and_then(|()| sd.mark_changed(path))
        };
        let game = Tables::game();
        let result = write(ITEMS_PATH, self.tables.items_text(), self.tables.hidden == game.hidden).and_then(|()| write(RANDOM_PATH, self.tables.random_text(), self.tables.random == game.random));
        self.status = Some(match result {
            Ok(()) => {
                self.saved = self.tables.clone();
                (true, "Saved. The game reads the hidden items when it starts.".to_string())
            }
            Err(message) => (false, message),
        });
    }

    /// The entries of the open tab, in groups of one map: the number of the entry, its text.
    fn groups(&self) -> Vec<Group> {
        let mut by_map: std::collections::BTreeMap<u16, Vec<(u16, String)>> = Default::default();
        let game = Tables::game();
        if self.tab == 0 {
            for (i, entry) in self.tables.hidden.iter().enumerate() {
                let star = if *entry != game.hidden[i] { "  *" } else { "" };
                by_map.entry(entry.map).or_default().push((i as u16, format!("#{:03} {}{star}", i + 1, item_name(entry.item))));
            }
        } else {
            for (i, entry) in self.tables.random.iter().enumerate() {
                let star = if *entry != game.random[i] { "  *" } else { "" };
                by_map.entry(entry.map).or_default().push((i as u16, format!("#{:02} {}{star}", i + 1, if entry.mirage { "Mirage spot" } else { "Random" })));
            }
        }
        by_map.into_iter().map(|(map, entries)| Group { title: sango_overworld::names::map_name(map as usize), entries }).collect()
    }

    fn picker_ui(&mut self, ui: &mut egui::Ui) {
        let place = self.selected[self.tab] as usize;
        let shown = if self.tab == 0 {
            let e = &self.tables.hidden[place];
            format!("#{:03} {} - {}", place + 1, item_name(e.item), sango_overworld::names::map_name(e.map as usize))
        } else {
            let e = &self.tables.random[place];
            format!("#{:02} {} - {}", place + 1, if e.mirage { "Mirage spot" } else { "Random" }, sango_overworld::names::map_name(e.map as usize))
        };
        let groups = self.groups();
        widget::card(ui, |ui| {
            ui.set_width(430.0);
            ui.label(widget::title(if self.tab == 0 { "Hidden item" } else { "Random hidden item" }));
            ui.horizontal(|ui| {
                picker(ui, "hidden_item_menu", &shown, 370.0, &mut self.selected[self.tab], None, || groups.iter().map(|g| Group { title: g.title.clone(), entries: g.entries.clone() }).collect());
                widget::help(ui, "Choose one, with the search field. The list has the maps in order. A star marks one that is not the one of the game.");
            });
        });
    }

    fn fields_card(&mut self, ui: &mut egui::Ui) {
        let place = self.selected[self.tab] as usize;
        let game = Tables::game();
        widget::card(ui, |ui| {
            ui.set_width(430.0);
            ui.label(widget::title("Item and place"));
            egui::Grid::new("hidden_item_fields").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                if self.tab == 0 {
                    let was = game.hidden[place];
                    let e = &mut self.tables.hidden[place];
                    let row = |ui: &mut egui::Ui, name: &str, same: bool| -> bool { widget::field_name(ui, name, !same).1 };
                    if row(ui, "Item", e.item == was.item) {
                        e.item = was.item;
                    }
                    sango_species::menus::item_menu(ui, "hidden_item_item", &mut e.item, 260.0, false);
                    ui.end_row();
                    if row(ui, "Map", e.map == was.map) {
                        e.map = was.map;
                    }
                    map_menu(ui, &mut e.map);
                    ui.end_row();
                    for (name, value, game_value) in [("Tile X", &mut e.x, was.x), ("Height", &mut e.height, was.height), ("Tile Z", &mut e.z, was.z)] {
                        if row(ui, name, *value == game_value) {
                            *value = game_value;
                        }
                        let mut number = *value as i32;
                        if widget::spin(ui, &mut number, -2000.0, 2000.0) {
                            *value = number as i16;
                        }
                        ui.end_row();
                    }
                    if row(ui, "Days to come back", e.respawn == was.respawn) {
                        e.respawn = was.respawn;
                    }
                    let mut days = e.respawn as i32;
                    if widget::spin(ui, &mut days, 0.0, 127.0) {
                        e.respawn = days as u8;
                    }
                    ui.end_row();
                    if row(ui, "On the map at the start", e.placed == was.placed) {
                        e.placed = was.placed;
                    }
                    widget::checkbox(ui, &mut e.placed, "Placed");
                    ui.end_row();
                } else {
                    let was = game.random[place];
                    let e = &mut self.tables.random[place];
                    let row = |ui: &mut egui::Ui, name: &str, same: bool| -> bool { widget::field_name(ui, name, !same).1 };
                    if row(ui, "Map", e.map == was.map) {
                        e.map = was.map;
                    }
                    map_menu(ui, &mut e.map);
                    ui.end_row();
                    for (name, value, game_value) in [("Tile X", &mut e.x, was.x), ("Height", &mut e.height, was.height), ("Tile Z", &mut e.z, was.z)] {
                        if row(ui, name, *value == game_value) {
                            *value = game_value;
                        }
                        let mut number = *value as i32;
                        if widget::spin(ui, &mut number, -2000.0, 2000.0) {
                            *value = number as i16;
                        }
                        ui.end_row();
                    }
                    if row(ui, "Mirage spot", e.mirage == was.mirage) {
                        e.mirage = was.mirage;
                    }
                    widget::checkbox(ui, &mut e.mirage, "Mirage spot");
                    ui.end_row();
                    for slot in 0..6 {
                        if row(ui, &format!("Item {}", slot + 1), e.items[slot] == was.items[slot]) {
                            e.items[slot] = was.items[slot];
                        }
                        sango_species::menus::item_menu(ui, &format!("hidden_item_random_{slot}"), &mut e.items[slot], 260.0, true);
                        ui.end_row();
                    }
                }
            });
        });
    }

    /// The plot of the map of the open entry: all the hidden items of the map, seen from above. A click on a dot opens it.
    fn plot_card(&mut self, ui: &mut egui::Ui) {
        let place = self.selected[self.tab] as usize;
        let map = if self.tab == 0 { self.tables.hidden[place].map } else { self.tables.random[place].map };
        let dots: Vec<(usize, usize, f32, f32)> = self
            .tables
            .hidden
            .iter()
            .enumerate()
            .filter(|(_, e)| e.map == map)
            .map(|(i, e)| (0, i, e.x as f32, e.z as f32))
            .chain(self.tables.random.iter().enumerate().filter(|(_, e)| e.map == map).map(|(i, e)| (1, i, e.x as f32, e.z as f32)))
            .collect();
        widget::card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(widget::title(&format!("On the map: {}", sango_overworld::names::map_name(map as usize))));
                widget::help(ui, "The tiles of the map, seen from above. Each dot is a hidden item of this map: the dots of the color of the page are the hidden items, the green ones are the random ones. Click one to open it.");
            });
            let size = egui::vec2(ui.available_width().min(560.0), (ui.available_height() - 12.0).clamp(160.0, 420.0));
            let (response, painter) = ui.allocate_painter(size, egui::Sense::click());
            painter.rect_filled(response.rect, 4.0, color::SURFACE_STRONG);
            let (mut min_x, mut max_x, mut min_z, mut max_z) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
            for d in &dots {
                (min_x, max_x, min_z, max_z) = (min_x.min(d.2), max_x.max(d.2), min_z.min(d.3), max_z.max(d.3));
            }
            // At least 40 tiles wide, with a margin.
            let (cx, cz) = ((min_x + max_x) / 2.0, (min_z + max_z) / 2.0);
            let span = (max_x - min_x).max(max_z - min_z).max(40.0) * 1.25;
            let to_screen = |x: f32, z: f32| response.rect.center() + egui::vec2((x - cx) / span * size.x.min(size.y), (z - cz) / span * size.x.min(size.y));
            let mut clicked = None;
            let pointer = response.interact_pointer_pos().filter(|_| response.clicked());
            for &(kind, i, x, z) in &dots {
                let at = to_screen(x, z);
                let fill = if kind == 0 { color::ACCENT } else { color::GREEN };
                painter.circle_filled(at, 4.5, fill);
                if (kind, i) == (self.tab, place) {
                    painter.circle_stroke(at, 8.0, egui::Stroke::new(2.0_f32, color::TEXT));
                }
                if pointer.is_some_and(|p| p.distance(at) <= 9.0) {
                    clicked = Some((kind, i));
                }
            }
            if let Some((kind, i)) = clicked {
                self.tab = kind;
                self.selected[kind] = i as u16;
            }
        });
    }

    fn bar(&mut self, ui: &mut egui::Ui) {
        widget::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let different = !self.tables.is_game();
                let clicks = widget::action_bar(ui, widget::ActionBar { reset: Some(different), ..Default::default() });
                self.history.buttons(ui, true);
                if clicks.reset {
                    self.tables = Tables::game();
                    self.status = Some((true, "The hidden items of the game are back.".to_string()));
                }
                if self.changed() {
                    widget::badge(ui, "Not saved", color::AMBER);
                } else if different {
                    widget::badge(ui, "From the SD card", color::TEAL);
                } else {
                    widget::badge(ui, "Items of the game", color::GREEN);
                }
                if let Some((ok, message)) = &self.status {
                    ui.label(egui::RichText::new(message).color(if *ok { color::GREEN } else { color::ROSE }));
                }
            });
        });
    }
}

/// A menu of the maps with a search field.
fn map_menu(ui: &mut egui::Ui, map: &mut u16) {
    let shown = sango_overworld::names::map_name(*map as usize);
    picker(ui, "hidden_item_map", &shown, 260.0, map, None, || vec![Group { title: "Maps".to_string(), entries: (0..sango_overworld::names::MAP_NAMES.len()).map(|m| (m as u16, sango_overworld::names::map_name(m))).collect() }]);
}

impl Module for HiddenItemPage {
    fn title(&self) -> &str {
        "Hidden Items"
    }

    fn icon(&self) -> &str {
        "🔎"
    }

    fn unsaved(&self) -> bool {
        self.changed()
    }

    fn save_changes(&mut self, _ctx: &egui::Context, session: &mut Session) {
        if let Some(sd) = session.sd.clone() {
            self.save(&sd);
        }
    }

    fn discard_changes(&mut self) -> bool {
        self.tables = self.saved.clone();
        self.history.clear();
        true
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        ui.heading("Hidden Items");
        let Some(sd) = session.sd.clone() else {
            widget::missing_card(ui, "Choose the SD card on the Home page to change the hidden items.");
            return;
        };
        if self.loaded_for.as_deref() != Some(sd.root()) {
            self.loaded_for = Some(sd.root().to_path_buf());
            self.tables = Tables::load(Some(&sd));
            self.saved = self.tables.clone();
            self.history.clear();
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            sd.root().hash(&mut hasher);
            self.history_key = hasher.finish();
        }
        self.bar(ui);
        ui.add_space(6.0);
        widget::tabs(ui, "hidden_item_tabs", &["Hidden items", "Random hidden items"], &mut self.tab);
        ui.add_space(6.0);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                self.picker_ui(ui);
                self.fields_card(ui);
            });
            self.plot_card(ui);
        });
        self.history.track(ui, self.history_key, &mut self.tables);
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn card() -> (std::path::PathBuf, SdCard) {
        let folder = std::env::temp_dir().join(format!("sango_hidden_item_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open(folder.to_str().unwrap()).unwrap();
        (folder, sd)
    }

    #[test]
    fn the_tables_of_the_game_have_the_numbers_of_the_game() {
        let game = Tables::game();
        assert_eq!((game.hidden.len(), game.random.len()), (171, 33));
        assert_eq!(game.hidden[0], Hidden { item: 20, map: 9, x: 83, height: 74, z: 132, respawn: 0, placed: true });
        assert!(game.is_game());
    }

    #[test]
    fn a_change_is_written_as_one_line_and_read_again() {
        let (folder, sd) = card();
        let mut page = HiddenItemPage::default();
        page.tables.hidden[4].item = 1;
        page.tables.random[2].items[5] = 17;
        page.save(&sd);
        assert!(!page.changed());
        let text = String::from_utf8(sd.read(ITEMS_PATH).unwrap()).unwrap();
        assert_eq!(text.lines().count(), 2, "the header and one line");
        let back = Tables::load(Some(&sd));
        assert_eq!(back, page.tables);
        // The tables of the game remove the files.
        page.tables = Tables::game();
        page.save(&sd);
        assert!(sd.read(ITEMS_PATH).is_none() && sd.read(RANDOM_PATH).is_none());
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn a_line_that_is_not_valid_is_left_out() {
        let tables = Tables::read(Some("1,2,3\n999,1,1,1,1,1,1,1\nnot a line\n"), None);
        assert!(tables.is_game());
    }

    /// A frame of the page, a change, then the undo by the keys.
    #[test]
    fn a_frame_draws_and_the_keys_undo_a_change() {
        let (folder, sd) = card();
        let mut session = Session { sd: Some(sd), ..Session::default() };
        let mut page = HiddenItemPage::default();
        let ctx = egui::Context::default();
        let frame = |page: &mut HiddenItemPage, session: &mut Session, input: egui::RawInput| {
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, session));
            });
        };
        frame(&mut page, &mut session, egui::RawInput::default());
        page.tables.hidden[0].item = 5;
        frame(&mut page, &mut session, egui::RawInput::default());
        assert_eq!(page.tables.hidden[0].item, 5);
        frame(&mut page, &mut session, sango_ui::history::test_keys(egui::Key::Z));
        assert_eq!(page.tables.hidden[0].item, Tables::game().hidden[0].item, "Ctrl+Z gives the item back");
        page.tab = 1;
        frame(&mut page, &mut session, egui::RawInput::default());
        let _ = std::fs::remove_dir_all(folder);
    }
}
