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
//! A hidden item is an item on a tile of a map, found with the Dowsing Machine, that can come back, with a chance that the game rolls each day. A random
//! hidden item has six items that it can hold, and can be a mirage spot. The game has 171 and 33.
//!
//! The files of the SD card have a line for each one that changed, the others stay the ones of the game:
//! - `hidden_item/items.csv`: `number,item,map,tile_x,height,tile_z,respawn_rate,placed` (number 1 to 171).
//! - `hidden_item/random.csv`: `number,map,tile_x,height,tile_z,mirage,item1,item2,item3,item4,item5,item6` (number 1 to 33).
//!
//! The plugin reads the files when the game starts.

mod game;
mod game_xy;
mod script;

use gen6_core::{Dump, SdCard};
use gen6_ui::picker::{picker, Group};
use gen6_ui::theme::color;
use gen6_ui::{egui, widget, Module, Session};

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
    /// The chance, in percent, that the item comes back each day (0 to 100).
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
        let x_y = gen6_core::game::Game::current().is_x_y();
        let (hidden, random): (&[[i32; 7]], &[[i32; 11]]) = if x_y { (game_xy::HIDDEN, &[]) } else { (&game::HIDDEN, &game::RANDOM) };
        Tables {
            hidden: hidden.iter().map(|r| Hidden { item: r[0] as u16, map: r[1] as u16, x: r[2] as i16, height: r[3] as i16, z: r[4] as i16, respawn: r[5] as u8, placed: r[6] != 0 }).collect(),
            random: random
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
            if n.len() == 8 && (1..=tables.hidden.len() as i64).contains(&n[0]) && n[1] >= 0 && n[1] <= 65535 && n[2] >= 0 && n[2] <= 65535 && (0..=127).contains(&n[6]) {
                tables.hidden[n[0] as usize - 1] = Hidden { item: n[1] as u16, map: n[2] as u16, x: n[3] as i16, height: n[4] as i16, z: n[5] as i16, respawn: n[6] as u8, placed: n[7] != 0 };
            }
        }
        for line in random.unwrap_or("").lines().filter(|l| !l.trim_start().starts_with('#')) {
            let n: Vec<i64> = line.split(',').filter_map(|f| f.trim().parse().ok()).collect();
            if n.len() == 12 && (1..=tables.random.len() as i64).contains(&n[0]) && n[1] >= 0 && n[1] <= 65535 && n[6..].iter().all(|item| (0..=65535).contains(item)) {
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
    (id as usize).checked_sub(1).and_then(|at| gen6_species::ITEM_NAMES.get(at)).map(|name| name.to_string()).unwrap_or_else(|| format!("Item {id}"))
}

/// The page.
pub struct HiddenItemPage {
    /// 0 for the hidden items, 1 for the random ones.
    tab: usize,
    selected: [u16; 2],
    tables: Tables,
    saved: Tables,
    loaded_for: Option<std::path::PathBuf>,
    history: gen6_ui::history::History<Tables>,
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

    fn save(&mut self, sd: &SdCard, dump: Option<&Dump>) {
        let write = |path: &str, text: String, same: bool| -> Result<(), String> {
            if same { sd.remove(path).map(|_| ()) } else { sd.write(path, text.as_bytes()).map(|_| ()) }.and_then(|()| sd.mark_changed(path))
        };
        let game = Tables::game();
        let mut result = write(ITEMS_PATH, self.tables.items_text(), self.tables.hidden == game.hidden).and_then(|()| write(RANDOM_PATH, self.tables.random_text(), self.tables.random == game.random));
        // X and Y: the game takes the item from one of its scripts, not from the table that the plugin changes.
        if gen6_core::game::Game::current().is_x_y() {
            let items: Vec<u16> = self.tables.hidden.iter().map(|hidden| hidden.item).collect();
            let items_of_game = self.tables.hidden.iter().zip(&game.hidden).all(|(now, was)| now.item == was.item);
            result = result.and_then(|()| script::write(sd, dump, &items, items_of_game));
        }
        self.status = Some(match result {
            Ok(()) => {
                self.saved = self.tables.clone();
                (true, "Saved. A game that runs reads the hidden items again by itself.".to_string())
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
                by_map.entry(entry.map).or_default().push((i as u16, gen6_ui::picker::numbered(i + 1, self.tables.hidden.len(), &format!("{}{star}", item_name(entry.item)))));
            }
        } else {
            for (i, entry) in self.tables.random.iter().enumerate() {
                let star = if *entry != game.random[i] { "  *" } else { "" };
                by_map.entry(entry.map).or_default().push((i as u16, gen6_ui::picker::numbered(i + 1, self.tables.random.len(), &format!("{}{star}", if entry.mirage { "Mirage spot" } else { "Random" }))));
            }
        }
        by_map.into_iter().map(|(map, entries)| Group { title: gen6_overworld::names::map_label(map as usize), entries }).collect()
    }

    fn picker_ui(&mut self, ui: &mut egui::Ui) {
        let place = self.selected[self.tab] as usize;
        let shown = if self.tab == 0 {
            let e = &self.tables.hidden[place];
            gen6_ui::picker::numbered(place + 1, self.tables.hidden.len(), &format!("{} - {}", item_name(e.item), gen6_overworld::names::map_name(e.map as usize)))
        } else {
            let e = &self.tables.random[place];
            gen6_ui::picker::numbered(place + 1, self.tables.random.len(), &format!("{} - {}", if e.mirage { "Mirage spot" } else { "Random" }, gen6_overworld::names::map_name(e.map as usize)))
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
                    let row = |ui: &mut egui::Ui, name: &str, note: &str, same: bool| -> bool {
                        ui.horizontal(|ui| {
                            let back = widget::field_name(ui, name, !same).1;
                            if !note.is_empty() {
                                widget::help(ui, note);
                            }
                            back
                        })
                        .inner
                    };
                    if row(ui, "Item", "The item that the Dowsing Machine finds here and that the player picks up.", e.item == was.item) {
                        e.item = was.item;
                    }
                    gen6_species::menus::item_menu(ui, "hidden_item_item", &mut e.item, 260.0, false);
                    ui.end_row();
                    place_row(ui, 0, &mut e.map, &mut e.x, &mut e.z, &mut e.height);
                    if row(ui, "Chance to come back", "In percent. Once a day, the game rolls this chance for each item that was picked up. If the roll succeeds, the item is on the map again.", e.respawn == was.respawn) {
                        e.respawn = was.respawn;
                    }
                    let mut days = e.respawn as i32;
                    if widget::spin(ui, &mut days, 0.0, 100.0) {
                        e.respawn = days as u8;
                    }
                    ui.end_row();
                    if row(ui, "On the map at the start", "A new game starts with the item on the map. If it is off, the item is already picked up and can only come back by its chance.", e.placed == was.placed) {
                        e.placed = was.placed;
                    }
                    widget::checkbox(ui, &mut e.placed, "Placed");
                    ui.end_row();
                } else {
                    let was = game.random[place];
                    let e = &mut self.tables.random[place];
                    let row = |ui: &mut egui::Ui, name: &str, note: &str, same: bool| -> bool {
                        ui.horizontal(|ui| {
                            let back = widget::field_name(ui, name, !same).1;
                            if !note.is_empty() {
                                widget::help(ui, note);
                            }
                            back
                        })
                        .inner
                    };
                    place_row(ui, 1, &mut e.map, &mut e.x, &mut e.z, &mut e.height);
                    if row(ui, "Mirage spot", "On: the Dowsing Machine finds this place only when the player is in their own mirage spot.", e.mirage == was.mirage) {
                        e.mirage = was.mirage;
                    }
                    widget::checkbox(ui, &mut e.mirage, "Mirage spot");
                    ui.end_row();
                    for slot in 0..6 {
                        if row(ui, &format!("Item {}", slot + 1), "When the player picks up here, the game draws one of the six items at random. The draw changes each day. These places always come back the next day.", e.items[slot] == was.items[slot]) {
                            e.items[slot] = was.items[slot];
                        }
                        gen6_species::menus::item_menu(ui, &format!("hidden_item_random_{slot}"), &mut e.items[slot], 260.0, true);
                        ui.end_row();
                    }
                }
            });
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
                    widget::badge(ui, "Not saved", color::amber());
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

/// The widget of a place, the same as on the other pages. A tab has its own one.
fn place_row(ui: &mut egui::Ui, tab: usize, map: &mut u16, x: &mut i16, z: &mut i16, height: &mut i16) {
    let mut fields = gen6_overworld::PlaceFields { map: *map, x: i32::from(*x), z: i32::from(*z), height: f32::from(*height) };
    ui.horizontal(|ui| {
        ui.label("Place");
        widget::help(ui, "The map and the tile where the Dowsing Machine finds it.");
    });
    ui.vertical(|ui| {
        if gen6_overworld::place_widget(ui, if tab == 0 { "hidden_place" } else { "random_place" }, "Hidden Items", &mut fields, None, true) {
            *map = fields.map;
            *x = fields.x.clamp(-2000, 2000) as i16;
            *z = fields.z.clamp(-2000, 2000) as i16;
            *height = fields.height as i16;
        }
    });
    ui.end_row();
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
            self.save(&sd, session.dump.as_ref());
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
        if self.loaded_for.as_deref() != Some(sd.root().as_path()) {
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
        // X and Y have no random hidden items. The tab of another game does not stay open.
        if self.tables.random.is_empty() {
            self.tab = 0;
        } else {
            widget::tabs(ui, "hidden_item_tabs", &["Hidden items", "Random hidden items"], &mut self.tab);
            ui.add_space(6.0);
        }
        self.picker_ui(ui);
        self.fields_card(ui);
        self.history.track(ui, self.history_key, &mut self.tables);
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn card() -> (std::path::PathBuf, SdCard) {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let folder = std::env::temp_dir().join(format!("gen6_hidden_item_{}_{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open(folder.to_str().unwrap()).unwrap();
        (folder, sd)
    }

    #[test]
    fn the_tables_of_the_game_have_the_numbers_of_the_game() {
        let game = Tables::game();
        if gen6_core::game::Game::current().is_x_y() {
            assert_eq!((game.hidden.len(), game.random.len()), (game_xy::HIDDEN.len(), 0));
        } else {
            assert_eq!((game.hidden.len(), game.random.len()), (171, 33));
            assert_eq!(game.hidden[0], Hidden { item: 20, map: 9, x: 83, height: 74, z: 132, respawn: 0, placed: true });
        }
        assert!(game.is_game());
    }

    #[test]
    fn a_change_is_written_as_one_line_and_read_again() {
        let (folder, sd) = card();
        // X and Y write the items in a script of the game: they need the dump.
        let dump = std::env::var("GEN6_DUMP").ok().and_then(|root| Dump::open(&root).ok());
        if gen6_core::game::Game::current().is_x_y() && dump.is_none() {
            return;
        }
        let mut page = HiddenItemPage::default();
        page.tables.hidden[4].item = 1;
        // X and Y have no random hidden items.
        let random = !page.tables.random.is_empty();
        if random {
            page.tables.random[2].items[5] = 17;
        }
        page.save(&sd, dump.as_ref());
        assert!(!page.changed());
        let text = String::from_utf8(sd.read(ITEMS_PATH).unwrap()).unwrap();
        assert_eq!(text.lines().count(), 2, "the header and one line");
        let back = Tables::load(Some(&sd));
        assert_eq!(back, page.tables);
        // The tables of the game remove the files.
        page.tables = Tables::game();
        page.save(&sd, dump.as_ref());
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
        frame(&mut page, &mut session, gen6_ui::history::test_keys(egui::Key::Z));
        assert_eq!(page.tables.hidden[0].item, Tables::game().hidden[0].item, "Ctrl+Z gives the item back");
        page.tab = 1;
        frame(&mut page, &mut session, egui::RawInput::default());
        let _ = std::fs::remove_dir_all(folder);
    }
}
