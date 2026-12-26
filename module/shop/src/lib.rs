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

//! The Shop page: what each shop of the game sells, and at which price.
//!
//! The game has five kinds of shops:
//!
//! - **Money**: the Poké Marts and the special shops. They sell items for Poké Dollars. A money shop can sell Pokémon instead of items.
//! - **Battle Points**: items that cost Battle Points.
//! - **Move tutors**: moves that cost Battle Points.
//! - **Poké Miles**: items that cost Poké Miles.
//! - **Decorations**: the decorations of the Secret Bases, for Poké Dollars.
//!
//! A shop that the page changed has a file on the SD card: `shop/<kind>/<number>.csv`, with a line `number,price` for each thing that the
//! shop sells (`item,price`, `move,price`, `decoration,price`). The Pokémon of a money shop are in `shop/pokemon/<number>.csv`, with a line
//! `species,form,level,price`. The plugin reads the file when the shop opens. A shop without a file sells what the game gives it.
//!
//! The price 0 means the price of the game. The game gives a price to a thing that is in the list of the game; a new thing with the
//! price 0 costs 100.

mod vanilla;
mod vanilla_x_y;

use gen6_core::SdCard;
use gen6_ui::item_menu::ItemList;
use gen6_ui::picker::{picker, Group};
use gen6_ui::theme::color;
use gen6_ui::{egui, widget, Module, Session};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// The most things that a shop shows (the plugin reads 60).
pub const MAX_ENTRIES: usize = 60;

/// The kind of a shop: what it sells and what the player pays with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Money,
    Points,
    Tutor,
    Miles,
    Decoration,
}

impl Kind {
    const ALL: [Kind; 5] = [Kind::Money, Kind::Points, Kind::Tutor, Kind::Miles, Kind::Decoration];

    /// The folder of the files of the kind on the SD card.
    pub fn folder(self) -> &'static str {
        match self {
            Kind::Money => "money",
            Kind::Points => "points",
            Kind::Tutor => "tutor",
            Kind::Miles => "miles",
            Kind::Decoration => "decoration",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Kind::Money => "Poké Dollars",
            Kind::Points => "Battle Points",
            Kind::Tutor => "Move tutors (Battle Points)",
            Kind::Miles => "Poké Miles",
            Kind::Decoration => "Decorations (Poké Dollars)",
        }
    }

    /// What the shop of the kind sells.
    fn thing(self) -> &'static str {
        match self {
            Kind::Tutor => "Move",
            Kind::Decoration => "Decoration",
            _ => "Item",
        }
    }

    /// What the price is paid with.
    fn currency(self) -> &'static str {
        match self {
            Kind::Money | Kind::Decoration => "Poké Dollars",
            Kind::Points | Kind::Tutor => "Battle Points",
            Kind::Miles => "Poké Miles",
        }
    }

    fn vanilla(self) -> &'static [VanillaShop] {
        if gen6_core::game::Game::current().is_x_y() {
            // X and Y have no move tutor that takes Battle Points and no decorations.
            return match self {
                Kind::Money => &vanilla_x_y::MONEY,
                Kind::Points => &vanilla_x_y::POINTS,
                Kind::Miles => &vanilla_x_y::MILES,
                Kind::Tutor | Kind::Decoration => &[],
            };
        }
        match self {
            Kind::Money => &vanilla::MONEY,
            Kind::Points => &vanilla::POINTS,
            Kind::Tutor => &vanilla::TUTOR,
            Kind::Miles => &vanilla::MILES,
            Kind::Decoration => &vanilla::DECORATION,
        }
    }
}

/// A shop as the game has it.
#[derive(Clone, Copy, Debug)]
pub struct VanillaShop {
    pub kind: Kind,
    /// The number of the shop in the data of its kind (the plugin gets it when the shop opens).
    pub id: usize,
    pub name: &'static str,
    /// The town or the city of the shop.
    pub place: &'static str,
    /// What the shop sells: the number and the price (0: the price of the game).
    pub items: &'static [(u16, u32)],
}

/// One thing that a shop sells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: u16,
    pub price: u32,
}

/// One Pokémon that a money shop sells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sold {
    pub species: u16,
    pub form: u8,
    pub level: u8,
    pub price: u32,
}

/// What the user sees and edits for one shop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stock {
    pub items: Vec<Entry>,
    /// The Pokémon of the shop. Empty: the shop sells items.
    pub pokemon: Vec<Sold>,
}

impl Stock {
    /// The things that the game sells in the shop.
    pub fn game(shop: &VanillaShop) -> Stock {
        Stock { items: shop.items.iter().map(|&(id, price)| Entry { id, price }).collect(), pokemon: Vec::new() }
    }
}

/// The text of the file of the things of a shop.
pub fn items_text(items: &[Entry]) -> String {
    let mut text = String::from("# number,price (0: the price of the game)\n");
    for entry in items {
        text += &format!("{},{}\n", entry.id, entry.price);
    }
    text
}

/// The text of the file of the Pokémon of a shop.
pub fn pokemon_text(pokemon: &[Sold]) -> String {
    let mut text = String::from("# species,form,level,price\n");
    for sold in pokemon {
        text += &format!("{},{},{},{}\n", sold.species, sold.form, sold.level, sold.price);
    }
    text
}

/// The numbers of the lines of a file. A line with a different count of numbers is dropped, as the plugin does.
fn numbers(text: &str, count: usize) -> Vec<Vec<u32>> {
    text.lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .filter_map(|line| {
            let found: Vec<u32> = line.split(',').filter_map(|part| part.trim().parse().ok()).collect();
            (found.len() >= count).then_some(found)
        })
        .collect()
}

/// Reads the text of the file of the things of a shop.
pub fn read_items(text: &str) -> Vec<Entry> {
    numbers(text, 2).into_iter().filter(|n| n[0] != 0 && n[0] <= 0xFFFF).take(MAX_ENTRIES).map(|n| Entry { id: n[0] as u16, price: n[1] }).collect()
}

/// Reads the text of the file of the Pokémon of a shop.
pub fn read_pokemon(text: &str) -> Vec<Sold> {
    numbers(text, 4).into_iter().filter(|n| n[0] != 0 && n[0] <= 0xFFFF).take(MAX_ENTRIES).map(|n| Sold { species: n[0] as u16, form: (n[1] & 0xFF) as u8, level: (n[2] as u8).max(1), price: n[3] }).collect()
}

/// The stock of a file that the user chose. A file with four numbers on each line holds Pokémon, a file with two holds things. Gives an
/// error when it has neither, or when the shop cannot sell Pokémon.
fn import_stock(text: &str, stock: &Stock, kind: Kind) -> Result<Stock, String> {
    let has_lines = |count: usize| {
        let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#')).peekable();
        lines.peek().is_some() && lines.all(|line| line.split(',').count() == count && line.split(',').all(|part| part.trim().parse::<u32>().is_ok()))
    };
    if has_lines(4) && kind == Kind::Money {
        return Ok(Stock { pokemon: read_pokemon(text), items: stock.items.clone() });
    }
    if has_lines(4) {
        return Err("Only a shop with money sells Pokémon.".into());
    }
    // An export of a shop that sells nothing has only its first line.
    let is_empty = text.trim() == items_text(&[]).trim();
    if has_lines(2) || is_empty {
        return Ok(Stock { items: read_items(text), pokemon: Vec::new() });
    }
    Err("This is not a CSV file of a shop: each line has a number and a price, or a species, a form, a level and a price.".into())
}

fn items_path(shop: &VanillaShop) -> String {
    format!("shop/{}/{}.csv", shop.kind.folder(), shop.id)
}

fn pokemon_path(shop: &VanillaShop) -> String {
    format!("shop/pokemon/{}.csv", shop.id)
}

/// The stock of a shop as the SD card has it: the file, or the things of the game.
pub fn load(sd: Option<&SdCard>, shop: &VanillaShop) -> Stock {
    let mut stock = Stock::game(shop);
    if let Some(sd) = sd {
        if let Some(bytes) = sd.read(&items_path(shop)) {
            stock.items = read_items(&String::from_utf8_lossy(&bytes));
        }
        if shop.kind == Kind::Money {
            if let Some(bytes) = sd.read(&pokemon_path(shop)) {
                stock.pokemon = read_pokemon(&String::from_utf8_lossy(&bytes));
            }
        }
    }
    stock
}

/// Writes the stock of a shop. A stock that is the one of the game removes its files.
pub fn save(sd: &SdCard, shop: &VanillaShop, stock: &Stock) -> Result<(), String> {
    let put = |path: String, text: Option<String>| -> Result<(), String> {
        match text {
            Some(text) => sd.write(&path, text.as_bytes()).map(|_| ())?,
            None => {
                sd.remove(&path)?;
            }
        }
        sd.mark_changed(&path)
    };
    let items = (stock.items != Stock::game(shop).items).then(|| items_text(&stock.items));
    put(items_path(shop), items)?;
    if shop.kind == Kind::Money {
        put(pokemon_path(shop), (!stock.pokemon.is_empty()).then(|| pokemon_text(&stock.pokemon)))?;
    }
    Ok(())
}

/// The shops of the game, all kinds together, in the order of the menu.
fn all_shops() -> Vec<VanillaShop> {
    Kind::ALL.iter().flat_map(|kind| kind.vanilla().iter().copied()).collect()
}

fn decoration_entries() -> Vec<(u16, String)> {
    vanilla::DECORATION_NAMES.iter().enumerate().map(|(number, name)| (number as u16, gen6_ui::picker::numbered(number, vanilla::DECORATION_NAMES.len(), name))).collect()
}

/// A menu of named things: a number that is not in the list shows as "Unknown".
fn named_menu(ui: &mut egui::Ui, id: &str, value: &mut u16, entries: &[(u16, String)], width: f32) -> bool {
    let shown = entries.iter().find(|(number, _)| number == value).map_or_else(|| gen6_ui::picker::numbered(*value, gen6_ui::picker::max_of(entries.iter().map(|(n, _)| *n)), "Unknown"), |(_, name)| name.clone());
    picker(ui, id, &shown, width, value, None, || vec![Group { title: String::new(), entries: entries.to_vec() }])
}

/// A square button with a triangle that points up or down, centred in the button.
fn arrow_button(ui: &mut egui::Ui, up: bool) -> bool {
    let (response, clicked) = widget::button_response(ui, "   ", None);
    let center = response.rect.center();
    let (half, high) = (4.0, 2.5);
    let points = if up {
        vec![egui::pos2(center.x - half, center.y + high), egui::pos2(center.x + half, center.y + high), egui::pos2(center.x, center.y - high)]
    } else {
        vec![egui::pos2(center.x - half, center.y - high), egui::pos2(center.x + half, center.y - high), egui::pos2(center.x, center.y + high)]
    };
    ui.painter().add(egui::Shape::convex_polygon(points, ui.visuals().text_color(), egui::Stroke::NONE));
    clicked
}

/// A blue button that adds an entry, as the `+ New` of the top bar.
fn add_button(ui: &mut egui::Ui, text: &str) -> bool {
    widget::button_styled(ui, egui::RichText::new(text).color(color::WHITE), Some(color::ACCENT))
}

/// The Shop page.
pub struct ShopPage {
    shops: Vec<VanillaShop>,
    /// True when `shops` are the shops of X and Y.
    shops_x_y: bool,
    /// The shop that is open: a place of `shops`.
    selected: u16,
    /// The stock of each shop that the page showed, and what the SD card had.
    stocks: HashMap<usize, Stock>,
    saved: HashMap<usize, Stock>,
    loaded_for: Option<std::path::PathBuf>,
    items: Arc<Mutex<ItemList>>,
    items_open: bool,
    /// Undo and redo of all the lists. The key is a number of the SD card that is open.
    history: gen6_ui::history::History<HashMap<usize, Stock>>,
    history_key: u64,
    status: Option<(bool, String)>,
}

impl Default for ShopPage {
    fn default() -> Self {
        ShopPage { shops: all_shops(), shops_x_y: gen6_core::game::Game::current().is_x_y(), selected: 0, stocks: HashMap::new(), saved: HashMap::new(), loaded_for: None, items: Default::default(), items_open: false, history: Default::default(), history_key: 0, status: None }
    }
}

impl ShopPage {
    fn stock(&mut self, sd: Option<&SdCard>, at: usize) -> &mut Stock {
        let shop = self.shops[at];
        if !self.stocks.contains_key(&at) {
            let stock = load(sd, &shop);
            self.saved.insert(at, stock.clone());
            self.stocks.insert(at, stock);
        }
        self.stocks.get_mut(&at).expect("the stock was just made")
    }

    fn changed(&self) -> Vec<usize> {
        let mut found: Vec<usize> = self.stocks.iter().filter(|(at, stock)| self.saved.get(at) != Some(stock)).map(|(at, _)| *at).collect();
        found.sort_unstable();
        found
    }

    fn save_all(&mut self, sd: &SdCard) {
        let mut failed = None;
        for at in self.changed() {
            let stock = self.stocks[&at].clone();
            match save(sd, &self.shops[at], &stock) {
                Ok(()) => {
                    self.saved.insert(at, stock);
                }
                Err(message) => failed = Some(message),
            }
        }
        self.status = Some(match failed {
            None => (true, "Saved. A shop reads its list when it opens.".to_string()),
            Some(message) => (false, message),
        });
    }

    /// The price of an item as the game gives it, when the item list knows it.
    fn item_price(&self, id: u16) -> u32 {
        self.items.lock().ok().and_then(|list| list.rows.get(id as usize).map(|row| row.price)).unwrap_or(0)
    }

    fn picker_ui(&mut self, ui: &mut egui::Ui) {
        let names: Vec<String> = self.shops.iter().map(|shop| format!("{} - {}", shop.name, shop.place)).collect();
        let kinds: Vec<(Kind, usize)> = Kind::ALL.iter().map(|kind| (*kind, kind.vanilla().len())).collect();
        let changed = self.changed();
        let shown = names[self.selected as usize].clone() + if changed.contains(&(self.selected as usize)) { "  *" } else { "" };
        ui.horizontal(|ui| {
            ui.label(widget::title("Shop"));
            picker(ui, "shop_menu", &shown, 520.0, &mut self.selected, None, || {
                let mut start = 0;
                let mut groups = Vec::new();
                for (kind, count) in &kinds {
                    let entries = (start..start + count).map(|at| (at as u16, names[at].clone())).collect();
                    groups.push(Group { title: kind.title().to_string(), entries });
                    start += count;
                }
                groups
            });
            widget::help(ui, "Choose a shop. The list tells the town of each shop and what the player pays with. A star marks a shop that you changed.");
        });
    }

    fn export(&mut self, at: usize) {
        let shop = self.shops[at];
        let stock = self.stocks[&at].clone();
        let name = format!("shop_{}_{}.csv", shop.kind.folder(), shop.id);
        if let Some(path) = gen6_ui::dialog::FileDialog::new().set_file_name(name).add_filter("CSV", &["csv"]).save_file() {
            let text = if stock.pokemon.is_empty() { items_text(&stock.items) } else { pokemon_text(&stock.pokemon) };
            self.status = Some(match gen6_core::csv_text::write_file(&path, text) {
                Ok(()) => (true, format!("Saved {}.", path.display())),
                Err(error) => (false, error.to_string()),
            });
        }
    }

    fn import(&mut self, sd: Option<&SdCard>, at: usize) {
        let Some(path) = gen6_ui::dialog::FileDialog::new().add_filter("CSV", &["csv"]).pick_file() else { return };
        let kind = self.shops[at].kind;
        let stock = self.stock(sd, at);
        let read = gen6_core::csv_text::read_file(&path).and_then(|text| import_stock(&text, stock, kind));
        self.status = Some(match read {
            Ok(new) => {
                *stock = new;
                (true, "The shop has the things of the file.".to_string())
            }
            Err(message) => (false, message),
        });
    }

    fn bar(&mut self, ui: &mut egui::Ui, sd: &SdCard) {
        let at = self.selected as usize;
        widget::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                self.stock(Some(sd), at);
                let game = Stock::game(&self.shops[at]);
                let different = self.stocks[&at] != game;
                let any = !self.changed().is_empty();
                let clicks = widget::action_bar(ui, widget::ActionBar { export: Some(true), import: Some(true), reset: Some(different), ..Default::default() });
                self.history.buttons(ui, true);
                if clicks.reset {
                    self.stocks.insert(at, game);
                    self.status = Some((true, "The list of the game is back.".to_string()));
                }
                if clicks.export {
                    self.export(at);
                }
                if clicks.import {
                    self.import(Some(sd), at);
                }
                if any {
                    widget::badge(ui, "Not saved", color::amber());
                } else if different {
                    widget::badge(ui, "From the SD card", color::TEAL);
                } else {
                    widget::badge(ui, "List of the game", color::GREEN);
                }
                if let Some((ok, message)) = &self.status {
                    ui.label(egui::RichText::new(message).color(if *ok { color::GREEN } else { color::ROSE }));
                }
            });
        });
    }

    /// The things that the shop sells, one row each.
    fn things(&mut self, ui: &mut egui::Ui, at: usize) {
        let shop = self.shops[at];
        let kind = shop.kind;
        let decorations = if kind == Kind::Decoration { decoration_entries() } else { Vec::new() };
        let game_prices: Vec<u32> = self.stocks[&at].items.iter().map(|entry| if kind == Kind::Money { self.item_price(entry.id) } else { 0 }).collect();
        let mut remove = None;
        let mut swap = None;
        let mut add = false;
        let stock = self.stocks.get_mut(&at).expect("the stock is loaded");
        let mut clear = false;
        ui.horizontal(|ui| {
            if stock.items.len() < MAX_ENTRIES {
                add = add_button(ui, &format!("+ Add {}", kind.thing().to_lowercase()));
            } else {
                ui.label(widget::hint(&format!("A shop sells {MAX_ENTRIES} things at most.")));
            }
            if !stock.items.is_empty() {
                clear = widget::confirm_button(ui, &format!("Delete all {}s", kind.thing().to_lowercase()), "Click again to confirm");
            }
        });
        if clear {
            stock.items.clear();
        }
        let mut rows_at = Vec::with_capacity(stock.items.len());
        let mut dragged = None;
        egui::Grid::new("shop_things").num_columns(5).spacing([10.0, 4.0]).show(ui, |ui| {
            ui.label("");
            ui.label(widget::hint(kind.thing()));
            ui.label(widget::hint(&format!("Price ({})", kind.currency())));
            ui.label("");
            ui.label("");
            ui.end_row();
            let last = stock.items.len().saturating_sub(1);
            for (place, entry) in stock.items.iter_mut().enumerate() {
                let salt = format!("shop_thing_{place}");
                let grip = widget::drag_handle(ui, "Drag to another place in the shop");
                rows_at.push(grip.rect);
                if grip.dragged() || grip.drag_stopped() {
                    dragged = Some((place, grip.drag_stopped()));
                }
                match kind {
                    Kind::Tutor => {
                        gen6_species::menus::move_menu(ui, &salt, &mut entry.id, 260.0);
                    }
                    Kind::Decoration => {
                        named_menu(ui, &salt, &mut entry.id, &decorations, 260.0);
                    }
                    _ => {
                        gen6_species::menus::item_menu(ui, &salt, &mut entry.id, 260.0, false);
                    }
                }
                ui.horizontal(|ui| {
                    widget::spin(ui, &mut entry.price, 0.0, 999_999.0);
                    if entry.price == 0 && game_prices[place] > 0 {
                        ui.label(widget::hint(&format!("game: {}", game_prices[place])));
                    } else if entry.price == 0 {
                        ui.label(widget::hint("game"));
                    }
                });
                ui.horizontal(|ui| {
                    if ui.add_enabled_ui(place > 0, |ui| arrow_button(ui, true)).inner {
                        swap = Some((place, place - 1));
                    }
                    if ui.add_enabled_ui(place < last, |ui| arrow_button(ui, false)).inner {
                        swap = Some((place, place + 1));
                    }
                });
                if widget::button(ui, "Remove") {
                    remove = Some(place);
                }
                ui.end_row();
            }
        });
        if let Some((from, to)) = widget::drag_rows(ui, &rows_at, dragged, 520.0) {
            widget::move_entry(&mut stock.items, from, to);
        }
        if let Some((a, b)) = swap {
            stock.items.swap(a, b);
        }
        if let Some(place) = remove {
            stock.items.remove(place);
        }
        if add {
            let id = match kind {
                Kind::Tutor => 1,
                Kind::Decoration => 0,
                _ => 4,
            };
            let price = if kind == Kind::Money { self.item_price(id) } else { 0 };
            self.stocks.get_mut(&at).expect("the stock is loaded").items.push(Entry { id, price });
        }
    }

    /// The Pokémon that a money shop sells instead of items.
    fn pokemon(&mut self, ui: &mut egui::Ui, at: usize) {
        let stock = self.stocks.get_mut(&at).expect("the stock is loaded");
        let mut remove = None;
        ui.horizontal(|ui| {
            if stock.pokemon.len() < MAX_ENTRIES && add_button(ui, "+ Add Pokémon") {
                stock.pokemon.push(Sold { species: 1, form: 0, level: 5, price: 1000 });
            }
            if !stock.pokemon.is_empty() && widget::confirm_button(ui, "Delete all Pokémon", "Click again to confirm") {
                stock.pokemon.clear();
            }
        });
        let mut rows_at = Vec::with_capacity(stock.pokemon.len());
        let mut dragged = None;
        egui::Grid::new("shop_pokemon").num_columns(5).spacing([10.0, 4.0]).show(ui, |ui| {
            ui.label("");
            ui.label(widget::hint("Pokémon and form"));
            ui.label(widget::hint("Level"));
            ui.label(widget::hint("Price (Poké Dollars)"));
            ui.label("");
            ui.end_row();
            for (place, sold) in stock.pokemon.iter_mut().enumerate() {
                let grip = widget::drag_handle(ui, "Drag to another place in the shop");
                rows_at.push(grip.rect);
                if grip.dragged() || grip.drag_stopped() {
                    dragged = Some((place, grip.drag_stopped()));
                }
                let mut value = (sold.species as usize, sold.form as usize);
                if gen6_species::menus::pokemon_menu(ui, &format!("shop_pokemon_{place}"), &mut value, 260.0, None, None) {
                    sold.species = value.0.min(u16::MAX as usize) as u16;
                    sold.form = value.1.min(255) as u8;
                }
                widget::spin(ui, &mut sold.level, 1.0, 100.0);
                widget::spin(ui, &mut sold.price, 0.0, 9_999_999.0);
                if widget::button(ui, "Remove") {
                    remove = Some(place);
                }
                ui.end_row();
            }
        });
        if let Some((from, to)) = widget::drag_rows(ui, &rows_at, dragged, 520.0) {
            widget::move_entry(&mut stock.pokemon, from, to);
        }
        if let Some(place) = remove {
            stock.pokemon.remove(place);
        }
    }

    fn body(&mut self, ui: &mut egui::Ui, at: usize) {
        let shop = self.shops[at];
        widget::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(widget::title(shop.name));
                ui.label(widget::hint(&format!("- {}", shop.place)));
            });
            if shop.place == "Place not confirmed" {
                ui.label(widget::hint("The data of the game does not tell where this shop is."));
            }
            if shop.kind == Kind::Money {
                let mut sells = !self.stocks[&at].pokemon.is_empty();
                let before = sells;
                widget::checkbox(ui, &mut sells, "This shop sells Pokémon");
                widget::help(ui, "The shop then shows the Pokémon below instead of its items. The player pays with Poké Dollars and the Pokémon goes to the team.");
                if self.shops_x_y {
                    ui.label(widget::hint("The Pokémon of a shop were not tried in X and Y yet."));
                }
                if sells != before {
                    let stock = self.stocks.get_mut(&at).expect("the stock is loaded");
                    stock.pokemon = if sells { vec![Sold { species: 1, form: 0, level: 5, price: 1000 }] } else { Vec::new() };
                }
            }
            ui.separator();
            egui::ScrollArea::vertical().id_salt("shop_scroll").auto_shrink([false, false]).show(ui, |ui| {
                if self.stocks[&at].pokemon.is_empty() {
                    self.things(ui, at);
                } else {
                    self.pokemon(ui, at);
                }
            });
        });
    }
}

impl Module for ShopPage {
    fn title(&self) -> &str {
        "Shop"
    }

    fn icon(&self) -> &str {
        "🛒"
    }

    fn unsaved(&self) -> bool {
        !self.changed().is_empty()
    }

    fn save_changes(&mut self, _ctx: &egui::Context, session: &mut Session) {
        if let Some(sd) = session.sd.clone() {
            self.save_all(&sd);
        }
    }

    fn discard_changes(&mut self) -> bool {
        self.stocks = self.saved.clone();
        self.history.clear();
        true
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        ui.heading("Shop");
        if self.shops_x_y != gen6_core::game::Game::current().is_x_y() {
            self.shops_x_y = !self.shops_x_y;
            self.shops = all_shops();
            self.selected = 0;
            self.stocks.clear();
            self.saved.clear();
            self.loaded_for = None;
        }
        let Some(sd) = session.sd.clone() else {
            widget::missing_card(ui, "Choose the SD card on the Home page to change the shop.");
            return;
        };
        gen6_species_base::live::refresh(session);
        if self.loaded_for.as_deref() != Some(sd.root().as_path()) {
            self.loaded_for = Some(sd.root().to_path_buf());
            self.stocks.clear();
            self.saved.clear();
            self.items_open = false;
            // All the lists are read now: a list that is read later would be a change for the history.
            for at in 0..self.shops.len() {
                self.stock(Some(&sd), at);
            }
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            sd.root().hash(&mut hasher);
            self.history_key = hasher.finish();
        }
        if !self.items_open {
            if let (Some(dump), Ok(mut list)) = (session.dump.as_ref(), self.items.lock()) {
                list.open(dump);
                self.items_open = true;
            }
        }
        if let Ok(mut list) = self.items.lock() {
            list.refresh_custom(Some(&sd));
        }
        let at = self.selected as usize;
        self.stock(Some(&sd), at);
        self.picker_ui(ui);
        self.bar(ui, &sd);
        ui.add_space(6.0);
        self.body(ui, at);
        self.history.track(ui, self.history_key, &mut self.stocks);
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn card(name: &str) -> SdCard {
        let folder = std::env::temp_dir().join(format!("gen6_shop_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        SdCard::open(folder.to_str().unwrap()).unwrap()
    }

    #[test]
    fn the_game_has_forty_eight_shops() {
        let shops = all_shops();
        assert_eq!(shops.len(), 48);
        assert!(shops.iter().all(|shop| !shop.items.is_empty() && shop.items.len() <= MAX_ENTRIES), "every shop has things, and not more than 60");
        // The numbers of a kind follow each other from 0: the plugin gets them from the game.
        for kind in Kind::ALL {
            for (place, shop) in kind.vanilla().iter().enumerate() {
                assert_eq!(shop.id, place);
                assert_eq!(shop.kind, kind);
            }
        }
        // The Poké Mart with no badge sells Poké Ball, Potion and Antidote.
        assert_eq!(vanilla::MONEY[0].items.iter().map(|e| e.0).collect::<Vec<_>>(), vec![4, 17, 18]);
        // The first move tutor sells Bind for 4 points.
        assert_eq!(vanilla::TUTOR[0].items[0], (20, 4));
    }

    #[test]
    fn the_shops_of_x_and_y_are_the_ones_of_the_game() {
        assert_eq!(vanilla_x_y::MONEY.len(), 26);
        assert_eq!(vanilla_x_y::MONEY[0].items.iter().map(|e| e.0).collect::<Vec<_>>(), vec![4, 17]);
        assert_eq!(vanilla_x_y::MONEY[8].items.len(), 19);
        assert_eq!((vanilla_x_y::POINTS[0].items.len(), vanilla_x_y::POINTS[1].items.len()), (51, 12));
        assert_eq!((vanilla_x_y::MILES[0].items.len(), vanilla_x_y::MILES[1].items.len()), (12, 1));
        assert_eq!(vanilla_x_y::POINTS[0].items[0], (46, 2));
        assert!(vanilla_x_y::MONEY.iter().all(|shop| shop.items.len() <= MAX_ENTRIES));
    }

    #[test]
    fn a_stock_is_written_and_read_again() {
        let sd = card("round");
        let shop = vanilla::POINTS[0];
        assert_eq!(load(Some(&sd), &shop), Stock::game(&shop), "no file: the list of the game");
        let mut stock = Stock::game(&shop);
        stock.items.push(Entry { id: 100, price: 7 });
        stock.items.remove(0);
        save(&sd, &shop, &stock).unwrap();
        assert!(sd.read("shop/points/0.csv").is_some());
        assert_eq!(load(Some(&sd), &shop), stock);
        // The list of the game removes the file.
        save(&sd, &shop, &Stock::game(&shop)).unwrap();
        assert!(sd.read("shop/points/0.csv").is_none());
    }

    #[test]
    fn a_money_shop_can_sell_pokemon() {
        let sd = card("pokemon");
        let shop = vanilla::MONEY[3];
        let mut stock = Stock::game(&shop);
        stock.pokemon.push(Sold { species: 25, form: 0, level: 12, price: 5000 });
        save(&sd, &shop, &stock).unwrap();
        assert!(sd.read("shop/money/3.csv").is_none(), "the items are the ones of the game");
        assert_eq!(String::from_utf8(sd.read("shop/pokemon/3.csv").unwrap()).unwrap(), "# species,form,level,price\n25,0,12,5000\n");
        assert_eq!(load(Some(&sd), &shop).pokemon, stock.pokemon);
        stock.pokemon.clear();
        save(&sd, &shop, &stock).unwrap();
        assert!(sd.read("shop/pokemon/3.csv").is_none());
    }

    #[test]
    fn an_export_comes_back_and_another_file_changes_nothing() {
        let stock = Stock { items: vec![Entry { id: 4, price: 0 }, Entry { id: 17, price: 300 }], pokemon: Vec::new() };
        let other = Stock { items: vec![Entry { id: 1, price: 0 }], pokemon: Vec::new() };
        assert_eq!(import_stock(&items_text(&stock.items), &other, Kind::Money), Ok(stock.clone()));
        let sold = vec![Sold { species: 25, form: 0, level: 5, price: 1000 }];
        assert_eq!(import_stock(&pokemon_text(&sold), &stock, Kind::Money), Ok(Stock { pokemon: sold.clone(), ..stock.clone() }));
        assert_eq!(import_stock(&items_text(&[]), &stock, Kind::Money).unwrap().items, Vec::new());
        assert!(import_stock("1,2,3,4,5,6\n", &stock, Kind::Money).is_err(), "a file of another page");
        assert!(import_stock("name,price\nPotion,300\n", &stock, Kind::Money).is_err());
    }

    #[test]
    fn the_reader_drops_bad_lines_as_the_plugin_does() {
        let text = "# comment\n4,200\nx,y\n0,5\n17\n18, 300\r\n";
        assert_eq!(read_items(text), vec![Entry { id: 4, price: 200 }, Entry { id: 18, price: 300 }]);
        assert_eq!(read_pokemon("25,0,0,10\n"), vec![Sold { species: 25, form: 0, level: 1, price: 10 }]);
    }

    #[test]
    fn undo_and_redo_follow_the_lists() {
        use gen6_ui::history::Step;
        let mut page = ShopPage::default();
        for at in 0..page.shops.len() {
            page.stock(None, at);
        }
        assert!(!page.history.track_at(1, &mut page.stocks, None, 0.0));
        page.stocks.get_mut(&5).unwrap().items.push(Entry { id: 9, price: 9 });
        let changed = page.stocks.clone();
        assert!(!page.history.track_at(1, &mut page.stocks, None, 10.0));
        assert!(page.history.track_at(1, &mut page.stocks, Some(Step::Undo), 20.0));
        assert_eq!(page.stocks[&5], page.saved[&5]);
        assert!(page.history.track_at(1, &mut page.stocks, Some(Step::Redo), 30.0));
        assert_eq!(page.stocks, changed);
    }

    #[test]
    fn the_shop_files_are_published_to_the_plugin() {
        let sd = card("published");
        sd.write("shop/money/0.csv", b"4,10\n").unwrap();
        assert!(sd.read("shop/money/0.csv").is_some());
    }
}
