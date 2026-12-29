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

use crate::rom::{self, Node, RomSetup, MAX_HIDDEN, NAME_LETTERS, ROM_FILE, TEXT_LETTERS, VERSION_LETTERS};
use gen6_core::SdCard;
use gen6_ui::history::History;
use gen6_ui::theme::color;
use gen6_ui::{egui, widget, Module, Session};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

/// The Menu page: what the maker of a ROM puts in the plugin for the player.
#[derive(Default)]
pub struct MenuPage {
    setup: RomSetup,
    saved: RomSetup,
    history: History<RomSetup>,
    /// The entries of the menu of the plugin, from the list that comes with the studio.
    nodes: Vec<Node>,
    /// The places in `nodes` of what is in each page, by the way of the page (the first page is the empty way).
    children: HashMap<String, Vec<usize>>,
    card: Option<PathBuf>,
    /// The pages that are open in the list.
    open: HashSet<String>,
    status: Option<(bool, String)>,
}

/// The list of the menu that comes with the studio: the entries of the plugin as they were when this version of the studio was made.
/// `tools/gen_menu_tree.py` of the plugin writes it from the source code. The test `the_list_has_every_entry_of_the_plugin` tells when
/// the plugin has entries that it does not have: run the tool again.
const SNAPSHOT: &str = include_str!("../data/menu_tree.txt");

/// The text box of a credit. With the keys: Enter starts to type, and Enter again stops.
fn text_field(ui: &mut egui::Ui, salt: &str, text: &mut String, width: f32, limit: usize) {
    let id = ui.make_persistent_id(("menu_text", salt));
    // A text that the file had with more letters is cut: it would leave the screen.
    if text.chars().count() > limit {
        *text = text.chars().take(limit).collect();
    }
    let response = ui.add(egui::TextEdit::singleline(text).id(id).char_limit(limit).desired_width(width));
    // The count of the letters, with the most that fit on the splash screen.
    let count = text.chars().count();
    let counter = format!("{count} / {limit}");
    ui.painter().text(egui::pos2(response.rect.right() + 6.0, response.rect.center().y), egui::Align2::LEFT_CENTER, counter, egui::FontId::proportional(11.0), if count >= limit { color::amber() } else { color::muted() });
    widget::register_focusable(ui, id, response.rect);
    if response.clicked() || response.has_focus() {
        widget::set_active_id(ui, id);
    }
    if widget::is_active(ui, id) && widget::page_has_focus(ui) && !response.has_focus() && !response.lost_focus() && !ui.ctx().wants_keyboard_input() {
        widget::glow(ui, response.rect, 6.0);
        widget::scroll_active_into_view(ui, &response);
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
            response.request_focus();
        }
    }
}

impl MenuPage {
    fn load(&mut self, sd: Option<&SdCard>) {
        self.saved = sd.and_then(|sd| sd.read(ROM_FILE)).map(|bytes| RomSetup::parse(&String::from_utf8_lossy(&bytes))).unwrap_or_default();
        self.setup = self.saved.clone();
        self.history.clear();
        self.status = None;
        self.read_tree();
    }

    /// Reads the list of the menu that comes with the studio, once.
    fn read_tree(&mut self) {
        if !self.nodes.is_empty() {
            return;
        }
        self.nodes = rom::parse_tree(SNAPSHOT);
        for (place, node) in self.nodes.iter().enumerate() {
            self.children.entry(node.parent().to_string()).or_default().push(place);
        }
    }

    fn save(&mut self, sd: &SdCard) {
        let result = if self.setup.is_empty() { sd.remove(ROM_FILE).map(|_| ()) } else { sd.write(ROM_FILE, self.setup.format().as_bytes()).map(|_| ()) };
        self.status = Some(match result {
            Ok(()) => {
                self.saved = self.setup.clone();
                (true, "Saved. The plugin reads this page when the game starts: start the game again to see the change.".to_string())
            }
            Err(message) => (false, message),
        });
    }

    fn top_bar(&mut self, ui: &mut egui::Ui, sd: Option<&SdCard>) {
        let dirty = self.setup != self.saved;
        widget::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                self.history.buttons(ui, true);
                if dirty {
                    widget::badge(ui, "Not saved", color::amber());
                } else if !self.saved.is_empty() {
                    widget::badge(ui, "From the SD card", color::TEAL);
                } else {
                    widget::badge(ui, "The plugin as it is", color::GREEN);
                }
            });
            if sd.is_none() {
                ui.label(egui::RichText::new("The SD card is not chosen: nothing can be saved.").color(color::amber()));
            }
            if let Some((good, message)) = &self.status {
                ui.label(egui::RichText::new(message).color(if *good { color::GREEN } else { color::ROSE }));
            }
        });
    }

    fn credits_card(&mut self, ui: &mut egui::Ui) {
        widget::card(ui, |ui| {
            ui.set_width(720.0_f32.min(ui.available_width()));
            ui.label(widget::title("Credits of the ROM"));
            ui.label(widget::hint("The splash screen shows them when the game starts. The name of the Gen6 plugin and its author stay on a small line at the bottom."));
            ui.add_space(4.0);
            egui::Grid::new("menu_credits").num_columns(2).spacing(egui::vec2(18.0, 8.0)).min_col_width(160.0).show(ui, |ui| {
                ui.label("Name of the ROM");
                text_field(ui, "name", &mut self.setup.name, 320.0, NAME_LETTERS);
                ui.end_row();
                ui.label("Version");
                text_field(ui, "version", &mut self.setup.version, 120.0, VERSION_LETTERS);
                ui.end_row();
                ui.label("Author");
                text_field(ui, "author", &mut self.setup.author, 320.0, TEXT_LETTERS);
                ui.end_row();
                for place in 0..rom::CREDITS {
                    ui.label(format!("Credit {}", place + 1));
                    text_field(ui, &format!("credit{place}"), &mut self.setup.credits[place], 320.0, TEXT_LETTERS);
                    ui.end_row();
                }
            });
            if self.setup.name.is_empty() && !self.setup.is_empty_credits() {
                ui.label(egui::RichText::new("Without a name of the ROM, the splash screen keeps the credits of the plugin.").color(color::amber()));
            }
        });
    }

    /// The pages and entries of the menu: a box shows each one that the player sees.
    fn entries_card(&mut self, ui: &mut egui::Ui) {
        widget::card(ui, |ui| {
            ui.set_width(720.0_f32.min(ui.available_width()));
            ui.label(widget::title("Entries of the menu"));
            ui.label(widget::hint("A checked entry is in the menu. Uncheck what the player must not use: a page that you uncheck takes everything inside it away. A hidden entry is not in the search either."));
            ui.add_space(4.0);
            widget::checkbox(ui, &mut self.setup.menu_disabled, "Turn the whole menu off (it never opens in the game; the splash screen stays)");
            if self.setup.menu_disabled {
                ui.label(egui::RichText::new("The player cannot open the menu at all: the choices below do not matter.").color(color::amber()));
            }
            ui.add_space(4.0);
            let count = self.setup.hidden.len();
            ui.label(widget::hint(&format!("{count} of {MAX_HIDDEN} hidden ways used.")));
            if count > MAX_HIDDEN {
                ui.label(egui::RichText::new(format!("The plugin keeps {MAX_HIDDEN} ways: hide a page instead of each entry in it.")).color(color::ROSE));
            }
            ui.add_space(4.0);
            self.page_rows(ui, "");
        });
    }

    /// The rows of one page: each entry, and under a page that is open, its own rows.
    fn page_rows(&mut self, ui: &mut egui::Ui, page: &str) {
        let places = self.children.get(page).cloned().unwrap_or_default();
        for place in places {
            let node = self.nodes[place].clone();
            self.node_row(ui, &node);
            if node.is_page && self.open.contains(&node.path) {
                self.page_rows(ui, &node.path);
            }
        }
    }

    fn node_row(&mut self, ui: &mut egui::Ui, node: &Node) {
        let inherited = self.setup.is_hidden(&node.path) && !self.setup.is_listed(&node.path);
        ui.horizontal(|ui| {
            ui.add_space(18.0 * node.depth() as f32);
            if node.is_page {
                let open = self.open.contains(&node.path);
                if widget::button(ui, if open { "▾" } else { "▸" }) {
                    if open {
                        self.open.remove(&node.path);
                    } else {
                        self.open.insert(node.path.clone());
                    }
                }
            } else {
                ui.add_space(26.0);
            }
            let mut shown = !self.setup.is_hidden(&node.path);
            ui.add_enabled_ui(!inherited, |ui| {
                if widget::checkbox(ui, &mut shown, node.name()).changed() {
                    self.setup.set_hidden(&node.path, !shown);
                }
            });
            if !node.description.is_empty() {
                ui.label(widget::hint(&node.description));
            }
        });
    }
}

impl RomSetup {
    fn is_empty_credits(&self) -> bool {
        self.version.is_empty() && self.author.is_empty() && self.credits.iter().all(|credit| credit.is_empty())
    }
}

impl Module for MenuPage {
    fn title(&self) -> &str {
        "Menu"
    }

    fn icon(&self) -> &str {
        "☰"
    }

    fn unsaved(&self) -> bool {
        self.setup != self.saved
    }

    fn save_changes(&mut self, _ctx: &egui::Context, session: &mut Session) {
        if let Some(sd) = session.sd.as_ref() {
            self.save(sd);
        }
    }

    fn discard_changes(&mut self) -> bool {
        self.setup = self.saved.clone();
        self.history.clear();
        true
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        widget::set_page_focus(ui.ctx(), session.focus_page);
        widget::update_navigation(ui);
        ui.add_space(8.0);
        ui.heading("Menu");
        ui.add_space(8.0);
        let sd = session.sd.clone();
        let now = sd.as_ref().map(|sd| sd.root().to_path_buf());
        // The first frame reads the card, and again when the user chooses another one.
        if self.card != now {
            self.card = now;
            self.load(sd.as_ref());
        }
        self.top_bar(ui, sd.as_ref());
        ui.add_space(8.0);
        egui::ScrollArea::vertical().id_salt("menu_scroll").auto_shrink([false, false]).show(ui, |ui| {
            self.credits_card(ui);
            ui.add_space(8.0);
            self.entries_card(ui);
        });
        if !ui.input(|i| i.pointer.any_down()) {
            self.history.track(ui, 0, &mut self.setup);
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn card(name: &str) -> (SdCard, PathBuf) {
        let folder = std::env::temp_dir().join(format!("gen6_menu_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        (SdCard::open_with(&folder.to_string_lossy(), Some(folder.join("work"))).unwrap(), folder)
    }

    /// With `GEN6_PLUGIN` set to the folder of the plugin: every entry that a page of the plugin adds with a fixed name is in the list of
    /// the studio. When the plugin gets a new entry, this test fails: run `python tools/gen_menu_tree.py` in the folder of the plugin.
    #[test]
    fn the_list_has_every_entry_of_the_plugin() {
        let Ok(plugin) = std::env::var("GEN6_PLUGIN") else { return };
        let known: HashSet<String> = rom::parse_tree(SNAPSHOT).iter().map(|node| node.name().to_string()).collect();
        // The pages that no entry opens by name: the tool lists their entries apart.
        let mut known = known;
        for line in SNAPSHOT.lines().filter_map(|line| line.strip_prefix("# unlisted: ")) {
            known.extend(line.split('|').map(str::to_string));
        }
        let mut missing = std::collections::BTreeSet::new();
        let folder = std::path::Path::new(&plugin).join("overlay/src/page");
        for file in std::fs::read_dir(folder).unwrap().flatten() {
            let text = std::fs::read_to_string(file.path()).unwrap_or_default();
            let mut rest = text.as_str();
            while let Some(at) = rest.find(".Add") {
                rest = &rest[at + 4..];
                let word: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
                // Only the calls that make an entry with a text: `Add("Name", ...)` and `AddType("Name", ...)`.
                if !(word.is_empty() || word == "Type") {
                    continue;
                }
                let after = rest[word.len()..].trim_start_matches('(').trim_start();
                let Some(name) = after.strip_prefix('"').and_then(|text| text.split('"').next()) else { continue };
                if !rest[word.len()..].starts_with('(') || name.contains('%') || name.is_empty() || name.contains('{') {
                    continue;
                }
                if !known.contains(name) {
                    missing.insert(format!("{} ({})", name, file.file_name().to_string_lossy()));
                }
            }
        }
        assert!(missing.is_empty(), "the list of the studio does not have these entries of the plugin: {missing:?}");
    }

    /// A page that is open shows its own entries under it, at any depth, and the choices stay while the page is drawn again.
    #[test]
    fn the_pages_open_and_the_choices_stay() {
        let (sd, folder) = card("tree");
        let mut session = Session { sd: Some(sd), focus_page: true, ..Session::default() };
        let mut page = MenuPage::default();
        let ctx = egui::Context::default();
        let mut frame = |page: &mut MenuPage| {
            for _ in 0..2 {
                let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 3000.0))), ..Default::default() };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, &mut session));
                });
            }
        };
        let count = |ctx: &egui::Context| ctx.data(|d| d.get_temp::<Vec<widget::FocusableWidget>>(egui::Id::new("gen6_focusable_widgets"))).map_or(0, |list| list.len());
        frame(&mut page);
        let closed = count(&ctx);
        assert!(page.children.get("Battle").is_some_and(|places| places.iter().any(|&place| page.nodes[place].is_page)), "Battle has pages inside");
        page.open.insert("Battle".to_string());
        frame(&mut page);
        let one_level = count(&ctx);
        assert!(one_level > closed, "the entries of Battle show under it");
        page.open.insert("Battle > Settings".to_string());
        frame(&mut page);
        assert!(count(&ctx) > one_level, "the entries of a page inside a page show too");
        page.setup.set_hidden("Battle > Settings > Money", true);
        page.setup.name = "My ROM".into();
        for _ in 0..5 {
            frame(&mut page);
        }
        assert!(page.setup.is_listed("Battle > Settings > Money") && page.setup.name == "My ROM", "the choices stay: {:?}", page.setup);
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// With the keys alone: a box of the list hides an entry, Ctrl+Z takes it back, and the save writes `rom.ini`.
    #[test]
    fn the_keys_hide_an_entry_and_the_file_is_written() {
        let (sd, folder) = card("keys");
        let mut session = Session { sd: Some(sd.clone()), focus_page: true, ..Session::default() };
        let mut page = MenuPage::default();
        let ctx = egui::Context::default();
        let mut frame = |page: &mut MenuPage, input: egui::RawInput| {
            for input in [input, Default::default()] {
                let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 3000.0))), ..input };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, &mut session));
                });
            }
        };
        frame(&mut page, Default::default());
        assert!(page.nodes.len() > 100, "the list of the studio is read");
        assert!(!page.unsaved(), "the page changes nothing by itself");
        // The boxes of the list are in the same order as the lines: the page Gameplay is one of them.
        let list = |ctx: &egui::Context| ctx.data(|d| d.get_temp::<Vec<widget::FocusableWidget>>(egui::Id::new("gen6_focusable_widgets"))).unwrap_or_default();
        let mut hidden_by_key = false;
        let mut seen = 0;
        for place in 0..80 {
            // A button that opens a page moves the boxes under it: the pages close again before each try.
            page.open.clear();
            frame(&mut page, Default::default());
            let widgets: Vec<_> = list(&ctx).into_iter().filter(|one| one.rect.top() > 200.0).collect();
            seen = widgets.len();
            let Some(one) = widgets.get(place) else { break };
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("gen6_active_widget"), one.id));
            frame(&mut page, Default::default());
            let key = egui::RawInput { events: vec![egui::Event::Key { key: egui::Key::Space, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }], ..Default::default() };
            frame(&mut page, key);
            if page.setup.is_hidden("Gameplay") {
                hidden_by_key = true;
                break;
            }
        }
        assert!(hidden_by_key, "no box hides the page Gameplay ({seen} widgets): {:?}", page.setup);
        frame(&mut page, gen6_ui::history::test_keys(egui::Key::Z));
        assert!(page.setup.hidden.is_empty(), "undone: {:?}", page.setup);
        page.setup.set_hidden("Overworld > Teleport", true);
        page.setup.name = "My ROM".into();
        page.save(&sd);
        assert!(sd.root().join(gen6_core::tables::TABLES_FILE).exists(), "the plugin reads the file of the SD card");
        let text = String::from_utf8(sd.read(ROM_FILE).unwrap()).unwrap();
        assert!(text.contains("name = My ROM") && text.contains("hide1 = Overworld > Teleport"), "{text}");
        // Nothing chosen: the file goes away.
        page.setup = RomSetup::default();
        page.save(&sd);
        assert!(!folder.join(ROM_FILE).exists());
        let _ = std::fs::remove_dir_all(&folder);
    }
}
