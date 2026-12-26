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

//! The Berry Trees page: the Berry trees that the game puts on the maps.
//!
//! A new game plants a Berry on each of the 90 trees, ready to pick. The page changes the Berry and how many grow on it, and the place of
//! the tree on its map. A save that already exists keeps its trees: the changes are for a new game.
//!
//! The file of the SD card has a line for each tree that changed, the others stay the ones of the game:
//! - `berry_tree/trees.csv`: `number,item,count,map,tile_x,height,tile_z` (number 1 to 90).
//!
//! The plugin reads the file when the game starts.

mod game;

use gen6_core::SdCard;
use gen6_ui::picker::{picker, Group};
use gen6_ui::theme::color;
use gen6_ui::{egui, widget, Module, Session};

pub const PATH: &str = "berry_tree/trees.csv";

/// The most Berries that a tree can have at the start.
const MOST: u8 = 99;

/// One Berry tree.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Tree {
    /// The item of the Berry that a new game plants.
    pub item: u16,
    /// How many Berries grow on it.
    pub count: u8,
    pub map: u16,
    pub x: u16,
    pub height: i16,
    pub z: u16,
}

/// The 90 trees.
#[derive(Clone, PartialEq, Debug)]
pub struct Trees(pub Vec<Tree>);

impl Trees {
    /// The trees of the game.
    pub fn game() -> Trees {
        Trees(game::TREES.iter().map(|r| Tree { item: r[0] as u16, count: r[1] as u8, map: r[2] as u16, x: r[3] as u16, height: r[4] as i16, z: r[5] as u16 }).collect())
    }

    /// The text of the file: a line for each tree that is not the one of the game.
    pub fn text(&self) -> String {
        let game = Trees::game();
        let mut out = String::from("# number,item,count,map,tile_x,height,tile_z\n");
        for (i, (now, was)) in self.0.iter().zip(&game.0).enumerate() {
            if now != was {
                out += &format!("{},{},{},{},{},{},{}\n", i + 1, now.item, now.count, now.map, now.x, now.height, now.z);
            }
        }
        out
    }

    /// True when no tree is changed.
    pub fn is_game(&self) -> bool {
        *self == Trees::game()
    }

    /// Puts the lines of the file over the trees of the game. A line that is not understood is left out.
    pub fn read(text: Option<&str>) -> Trees {
        let mut trees = Trees::game();
        for line in text.unwrap_or("").lines().filter(|l| !l.trim_start().starts_with('#')) {
            let n: Vec<i64> = line.split(',').filter_map(|f| f.trim().parse().ok()).collect();
            if n.len() == 7 && (1..=90).contains(&n[0]) && (0..=65535).contains(&n[1]) && (0..=255).contains(&n[2]) && (0..=65535).contains(&n[3]) && (0..=65535).contains(&n[4]) && (0..=65535).contains(&n[6]) {
                trees.0[n[0] as usize - 1] = Tree { item: n[1] as u16, count: n[2] as u8, map: n[3] as u16, x: n[4] as u16, height: n[5] as i16, z: n[6] as u16 };
            }
        }
        trees
    }

    /// Reads the file of the SD card.
    pub fn load(sd: Option<&SdCard>) -> Trees {
        Trees::read(sd.and_then(|sd| sd.read(PATH)).and_then(|bytes| String::from_utf8(bytes).ok()).as_deref())
    }
}

fn item_name(id: u16) -> String {
    (id as usize).checked_sub(1).and_then(|at| gen6_species::ITEM_NAMES.get(at)).map(|name| name.to_string()).unwrap_or_else(|| format!("Item {id}"))
}

/// The page.
pub struct BerryTreePage {
    selected: u16,
    trees: Trees,
    saved: Trees,
    loaded_for: Option<std::path::PathBuf>,
    history: gen6_ui::history::History<Trees>,
    history_key: u64,
    status: Option<(bool, String)>,
}

impl Default for BerryTreePage {
    fn default() -> Self {
        BerryTreePage { selected: 0, trees: Trees::game(), saved: Trees::game(), loaded_for: None, history: Default::default(), history_key: 0, status: None }
    }
}

impl BerryTreePage {
    fn changed(&self) -> bool {
        self.trees != self.saved
    }

    fn save(&mut self, sd: &SdCard) {
        let result = if self.trees.is_game() { sd.remove(PATH).map(|_| ()) } else { sd.write(PATH, self.trees.text().as_bytes()).map(|_| ()) }.and_then(|()| sd.mark_changed(PATH));
        self.status = Some(match result {
            Ok(()) => {
                self.saved = self.trees.clone();
                (true, "Saved. A game that runs reads the Berry trees again by itself. A save that exists keeps its trees.".to_string())
            }
            Err(message) => (false, message),
        });
    }

    /// The trees, in groups of one map: the number of the tree, its text.
    fn groups(&self) -> Vec<Group> {
        let mut by_map: std::collections::BTreeMap<u16, Vec<(u16, String)>> = Default::default();
        let game = Trees::game();
        for (i, tree) in self.trees.0.iter().enumerate() {
            let star = if *tree != game.0[i] { "  *" } else { "" };
            by_map.entry(tree.map).or_default().push((i as u16, gen6_ui::picker::numbered(i + 1, self.trees.0.len(), &format!("{} x{}{star}", item_name(tree.item), tree.count))));
        }
        by_map.into_iter().map(|(map, entries)| Group { title: gen6_overworld::names::map_label(map as usize), entries }).collect()
    }

    fn picker_ui(&mut self, ui: &mut egui::Ui) {
        let place = self.selected as usize;
        let tree = self.trees.0[place];
        let shown = gen6_ui::picker::numbered(place + 1, self.trees.0.len(), &format!("{} - {}", item_name(tree.item), gen6_overworld::names::map_name(tree.map as usize)));
        let groups = self.groups();
        widget::card(ui, |ui| {
            ui.set_width(430.0);
            ui.label(widget::title("Berry tree"));
            ui.horizontal(|ui| {
                picker(ui, "berry_tree_menu", &shown, 370.0, &mut self.selected, None, || groups.iter().map(|g| Group { title: g.title.clone(), entries: g.entries.clone() }).collect());
                widget::help(ui, "Choose one, with the search field. The list has the maps in order. A star marks one that is not the one of the game.");
            });
        });
    }

    fn fields_card(&mut self, ui: &mut egui::Ui) {
        let place = self.selected as usize;
        let was = Trees::game().0[place];
        widget::card(ui, |ui| {
            ui.set_width(430.0);
            ui.label(widget::title("Berry and place"));
            egui::Grid::new("berry_tree_fields").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                let tree = &mut self.trees.0[place];
                let row = |ui: &mut egui::Ui, name: &str, note: &str, same: bool| -> bool {
                    ui.horizontal(|ui| {
                        let back = widget::field_name(ui, name, !same).1;
                        widget::help(ui, note);
                        back
                    })
                    .inner
                };
                if row(ui, "Berry", "The Berry that a new game plants on this tree.", tree.item == was.item) {
                    tree.item = was.item;
                }
                gen6_species::menus::item_menu(ui, "berry_tree_item", &mut tree.item, 260.0, false);
                ui.end_row();
                if row(ui, "Berries on the tree", "How many Berries the tree has when a new game starts. A save that already exists keeps its own trees.", tree.count == was.count) {
                    tree.count = was.count;
                }
                let mut count = i32::from(tree.count);
                if widget::spin(ui, &mut count, 1.0, f64::from(MOST)) {
                    tree.count = count as u8;
                }
                ui.end_row();
                ui.horizontal(|ui| {
                    ui.label("Place");
                    widget::help(ui, "Where the tree stands: the map and the tile. The game puts the tree there when a new game starts.");
                });
                ui.vertical(|ui| {
                    let mut fields = gen6_overworld::PlaceFields { map: tree.map, x: i32::from(tree.x), z: i32::from(tree.z), height: f32::from(tree.height) };
                    if gen6_overworld::place_widget(ui, "berry_tree_place", "Berry Trees", &mut fields, None, true) {
                        tree.map = fields.map;
                        tree.x = fields.x.clamp(0, 65535) as u16;
                        tree.z = fields.z.clamp(0, 65535) as u16;
                        tree.height = fields.height as i16;
                    }
                });
                ui.end_row();
            });
        });
    }

    fn bar(&mut self, ui: &mut egui::Ui) {
        widget::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let different = !self.trees.is_game();
                let clicks = widget::action_bar(ui, widget::ActionBar { reset: Some(different), ..Default::default() });
                self.history.buttons(ui, true);
                if clicks.reset {
                    self.trees = Trees::game();
                    self.status = Some((true, "The Berry trees of the game are back.".to_string()));
                }
                if self.changed() {
                    widget::badge(ui, "Not saved", color::amber());
                } else if different {
                    widget::badge(ui, "From the SD card", color::TEAL);
                } else {
                    widget::badge(ui, "Trees of the game", color::GREEN);
                }
                if let Some((ok, message)) = &self.status {
                    ui.label(egui::RichText::new(message).color(if *ok { color::GREEN } else { color::ROSE }));
                }
            });
        });
    }
}

impl Module for BerryTreePage {
    fn in_game(&self) -> bool {
        !gen6_core::game::Game::current().is_x_y()
    }

    fn title(&self) -> &str {
        "Berry Trees"
    }

    fn icon(&self) -> &str {
        "🌳"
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
        self.trees = self.saved.clone();
        self.history.clear();
        true
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        ui.heading("Berry Trees");
        if gen6_core::game::Game::current().is_x_y() {
            widget::missing_card(ui, "X and Y have no Berry trees that a new game plants: they have only 15 wild trees that give one Berry once, and soft soil. This page is for Omega Ruby and Alpha Sapphire.");
            return;
        }
        let Some(sd) = session.sd.clone() else {
            widget::missing_card(ui, "Choose the SD card on the Home page to change the Berry trees.");
            return;
        };
        if self.loaded_for.as_deref() != Some(sd.root().as_path()) {
            self.loaded_for = Some(sd.root().to_path_buf());
            self.trees = Trees::load(Some(&sd));
            self.saved = self.trees.clone();
            self.history.clear();
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            sd.root().hash(&mut hasher);
            self.history_key = hasher.finish();
        }
        self.bar(ui);
        ui.add_space(6.0);
        self.picker_ui(ui);
        self.fields_card(ui);
        self.history.track(ui, self.history_key, &mut self.trees);
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn card() -> (std::path::PathBuf, SdCard) {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let folder = std::env::temp_dir().join(format!("gen6_berry_tree_{}_{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open(folder.to_str().unwrap()).unwrap();
        (folder, sd)
    }

    #[test]
    fn the_trees_of_the_game_have_the_numbers_of_the_game() {
        let game = Trees::game();
        assert_eq!(game.0.len(), 90);
        assert_eq!(game.0[0], Tree { item: 155, count: 2, map: 24, x: 155, height: 2, z: 129 });
        assert!(game.is_game());
    }

    #[test]
    fn a_change_is_written_as_one_line_and_read_again() {
        let (folder, sd) = card();
        let mut page = BerryTreePage::default();
        page.trees.0[4].item = 158;
        page.trees.0[4].count = 7;
        page.save(&sd);
        assert!(!page.changed());
        let text = String::from_utf8(sd.read(PATH).unwrap()).unwrap();
        assert_eq!(text.lines().count(), 2, "the header and one line");
        assert_eq!(Trees::load(Some(&sd)), page.trees);
        // The trees of the game remove the file.
        page.trees = Trees::game();
        page.save(&sd);
        assert!(sd.read(PATH).is_none());
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn a_line_that_is_not_valid_is_left_out() {
        assert!(Trees::read(Some("1,2,3\n999,1,1,1,1,1,1\nnot a line\n1,2,300,1,1,1,1\n")).is_game());
    }

    /// A frame of the page, a change, then the undo by the keys.
    #[test]
    fn a_frame_draws_and_the_keys_undo_a_change() {
        let (folder, sd) = card();
        let mut session = Session { sd: Some(sd), ..Session::default() };
        let mut page = BerryTreePage::default();
        let ctx = egui::Context::default();
        let frame = |page: &mut BerryTreePage, session: &mut Session, input: egui::RawInput| {
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, session));
            });
        };
        frame(&mut page, &mut session, egui::RawInput::default());
        page.trees.0[0].item = 160;
        frame(&mut page, &mut session, egui::RawInput::default());
        assert_eq!(page.trees.0[0].item, 160);
        frame(&mut page, &mut session, gen6_ui::history::test_keys(egui::Key::Z));
        assert_eq!(page.trees.0[0].item, Trees::game().0[0].item, "Ctrl+Z gives the Berry back");
        let _ = std::fs::remove_dir_all(folder);
    }
}
