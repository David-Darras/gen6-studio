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

//! The menus that every page uses to choose a Pokémon, an item or a move: the same rich lists everywhere.
//!
//! - A Pokémon: the list of the Species page, with the icon, the number, the name ("Rotom-Heat"), the types, the base stats and their
//!   total, a search box and a sort on each column. Each form is a Pokémon of its own.
//! - An item: the list of the items with their pictures, their pocket and their price.
//! - A move: the list of the moves with their type, their category, their power, their accuracy and their PP.
//!
//! The app gives the dump and the SD card with [`set_source`] at each frame; the lists are read when a menu opens.

use crate::learnset::Learnset as LearnsetTab;
use crate::{form_icon, list_header, paint_named_row, read_list_entries, sort_entries, ListEntry, SortColumn, LIST_ROW_HEIGHT, LIST_WIDTH};
use sango_core::{Dump, Garc, SdCard};
use sango_ui::theme::color;
use sango_ui::{egui, widget, Session};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// The dump and the SD card that the menus read.
#[derive(Clone, Default)]
struct Source {
    dump: Option<Dump>,
    sd: Option<SdCard>,
}

/// What the menus keep between two frames.
#[derive(Default)]
struct Catalog {
    source: Source,
    /// The dump that the archives were opened for.
    opened: Option<std::path::PathBuf>,
    species_garc: Option<Garc>,
    icon_garc: Option<Garc>,
    /// The lines of the Pokémon menu: read again at each opening.
    entries: Vec<ListEntry>,
    icons: HashMap<(usize, usize), Option<egui::TextureHandle>>,
    search: String,
    sort: (SortColumn, bool),
    /// The menu that is open: its lines were read for it.
    open_menu: Option<egui::Id>,
    /// The moves, for the move menu.
    moves: LearnsetTab,
    items: Option<Arc<Mutex<sango_ui::item_menu::ItemList>>>,
}

fn catalog() -> &'static Mutex<Catalog> {
    static CATALOG: std::sync::OnceLock<Mutex<Catalog>> = std::sync::OnceLock::new();
    CATALOG.get_or_init(|| Mutex::new(Catalog { sort: (SortColumn::Number, false), ..Catalog::default() }))
}

/// Gives the dump and the SD card to the menus. The app calls it at each frame.
pub fn set_source(session: &Session) {
    sango_species_base::register_rich_menus(sango_species_base::RichMenus {
        pokemon: |ui, id, value, width, base_only| if base_only { pokemon_menu_of(ui, id, value, width, None, None, &|_, form| form == 0) } else { pokemon_menu(ui, id, value, width, None, None) },
        moves: move_menu,
    });
    let Ok(mut catalog) = catalog().lock() else { return };
    catalog.source = Source { dump: session.dump.clone(), sd: session.sd.clone() };
    let root = session.dump.as_ref().map(|dump| dump.root().to_path_buf());
    if catalog.opened != root {
        catalog.opened = root;
        catalog.species_garc = session.dump.as_ref().and_then(|dump| Garc::open(&dump.archive(crate::ARCHIVE)).ok());
        catalog.icon_garc = session.dump.as_ref().and_then(|dump| Garc::open(&dump.archive(crate::icons::ICON_ARCHIVE)).ok());
        catalog.icons.clear();
        catalog.moves = LearnsetTab::default();
        if let Some(dump) = &session.dump {
            catalog.moves.open(dump);
            let mut items = sango_ui::item_menu::ItemList::default();
            items.open(dump);
            catalog.items = Some(Arc::new(Mutex::new(items)));
        } else {
            catalog.items = None;
        }
    }
}

/// A menu of the Pokémon: the button shows the icon and the name of `value` (a species and a form). `allowed` greys out the
/// lines that cannot be chosen; `none` adds the line "No Pokémon" (the species 0). Gives true when the value changed.
pub fn pokemon_menu(ui: &mut egui::Ui, id_salt: &str, value: &mut (usize, usize), width: f32, allowed: Option<&dyn Fn(usize, usize) -> bool>, none: Option<&str>) -> bool {
    pokemon_menu_of(ui, id_salt, value, width, allowed, none, &|_, _| true)
}

/// [`pokemon_menu`] with only the species and the forms that `listed` takes. The button still shows another value.
pub fn pokemon_menu_of(ui: &mut egui::Ui, id_salt: &str, value: &mut (usize, usize), width: f32, allowed: Option<&dyn Fn(usize, usize) -> bool>, none: Option<&str>, listed: &dyn Fn(usize, usize) -> bool) -> bool {
    let Ok(mut catalog) = catalog().lock() else { return false };
    let catalog = &mut *catalog;
    let id = ui.make_persistent_id(("pokemon_menu", id_salt));
    let popup_id = id.with("popup");
    let before = *value;
    let height = 36.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let button = ui.interact(rect, id, egui::Sense::click());
    let open = ui.memory(|m| m.is_popup_open(popup_id));
    if ui.is_rect_visible(rect) {
        let visuals = if open { ui.visuals().widgets.open } else { *ui.style().interact(&button) };
        ui.painter().rect(rect.expand(visuals.expansion), visuals.rounding, visuals.weak_bg_fill, visuals.bg_stroke);
        let mut text_left = rect.left() + 8.0;
        if value.0 != 0 {
            let sd = catalog.source.sd.clone();
            if let Some(texture) = form_icon(&mut catalog.icons, catalog.icon_garc.as_ref(), sd.as_ref(), ui.ctx(), value.0, value.1) {
                let icon = egui::Rect::from_min_size(egui::pos2(rect.left() + 4.0, rect.center().y - 15.0), egui::vec2(40.0, 30.0));
                ui.painter().image(texture.id(), icon, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                text_left += 40.0;
            }
        }
        let text = if value.0 == 0 { none.unwrap_or("No Pokémon").to_string() } else { format!("#{:03} {}", value.0, crate::entry_name(value.0, value.1)) };
        let galley = egui::WidgetText::from(text).into_galley(ui, Some(egui::TextWrapMode::Truncate), rect.right() - 24.0 - text_left, egui::TextStyle::Button);
        ui.painter().galley(egui::pos2(text_left, rect.center().y - galley.size().y / 2.0), galley, visuals.text_color());
        let arrow = egui::Rect::from_center_size(egui::pos2(rect.right() - 12.0, rect.center().y), egui::vec2(8.0, 5.0));
        ui.painter().add(egui::Shape::convex_polygon(vec![arrow.left_top(), arrow.right_top(), arrow.center_bottom()], visuals.fg_stroke.color, egui::Stroke::NONE));
    }
    widget::register_focusable(ui, id, rect);
    if button.clicked() {
        ui.memory_mut(|m| m.toggle_popup(popup_id));
        widget::set_active_id(ui, id);
    }
    if widget::is_active(ui, id) && widget::page_has_focus(ui) && !open {
        widget::glow(ui, rect, 6.0);
        widget::scroll_active_into_view(ui, &button);
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) || i.consume_key(egui::Modifiers::NONE, egui::Key::Space)) {
            ui.memory_mut(|m| m.open_popup(popup_id));
        }
        // With the list closed, the arrows choose the line before or after, in the order of the list.
        let step = sango_ui::focus::steps(ui, false);
        if step != 0 {
            if catalog.entries.is_empty() {
                let session = Session { dump: catalog.source.dump.clone(), sd: catalog.source.sd.clone(), ..Session::default() };
                catalog.entries = read_list_entries(catalog.species_garc.as_ref(), &session);
            }
            let entries = &catalog.entries;
            let mut places: Vec<usize> = (0..entries.len()).filter(|&p| listed(entries[p].species, entries[p].form) && allowed.is_none_or(|test| test(entries[p].species, entries[p].form))).collect();
            sort_entries(&mut places, entries, catalog.sort.0, catalog.sort.1);
            let mut lines: Vec<(usize, usize)> = if none.is_some() { vec![(0, 0)] } else { Vec::new() };
            lines.extend(places.iter().map(|&p| (entries[p].species, entries[p].form)));
            let to = match lines.iter().position(|line| line == value) {
                Some(at) => sango_ui::focus::stepped(at, step, lines.len()),
                None => (!lines.is_empty()).then_some(0),
            };
            if let Some(to) = to {
                *value = lines[to];
            }
        }
    }
    let now_open = ui.memory(|m| m.is_popup_open(popup_id));
    if now_open && catalog.open_menu != Some(popup_id) {
        // The list is read at each opening: a change on another page shows at once.
        let session = Session { dump: catalog.source.dump.clone(), sd: catalog.source.sd.clone(), ..Session::default() };
        catalog.entries = read_list_entries(catalog.species_garc.as_ref(), &session);
        catalog.search.clear();
        catalog.open_menu = Some(popup_id);
    }
    if !now_open && catalog.open_menu == Some(popup_id) {
        catalog.open_menu = None;
    }
    let mut chosen = None;
    egui::popup::popup_below_widget(ui, popup_id, &button, egui::popup::PopupCloseBehavior::CloseOnClickOutside, |ui| {
        ui.set_width(LIST_WIDTH);
        ui.horizontal(|ui| {
            ui.label(widget::hint("🔍"));
            let search = ui.add(egui::TextEdit::singleline(&mut catalog.search).hint_text("Search name or number...").desired_width(220.0));
            if !search.has_focus() && catalog.search.is_empty() {
                search.request_focus();
            }
        });
        ui.separator();
        let (mut column, mut descending) = catalog.sort;
        list_header(ui, &mut column, &mut descending);
        catalog.sort = (column, descending);
        ui.separator();
        let mut places = crate::match_entries(&catalog.entries, &catalog.search);
        places.retain(|&place| listed(catalog.entries[place].species, catalog.entries[place].form));
        sort_entries(&mut places, &catalog.entries, column, descending);
        if none.is_some() {
            let (row, response) = ui.allocate_exact_size(egui::vec2(LIST_WIDTH, 26.0), egui::Sense::click());
            if response.hovered() {
                ui.painter().rect_filled(row, egui::Rounding::same(6.0), color::surface_strong());
            }
            ui.painter().text(egui::pos2(row.left() + 46.0, row.center().y), egui::Align2::LEFT_CENTER, none.unwrap_or("No Pokémon"), egui::FontId::proportional(13.5), color::muted());
            if response.clicked() {
                chosen = Some((0, 0));
            }
        }
        let can = |entry: &ListEntry| allowed.is_none_or(|test| test(entry.species, entry.form));
        let current = places.iter().position(|&p| (catalog.entries[p].species, catalog.entries[p].form) == *value);
        let (up, down, enter) = ui.input(|i| (i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::ArrowDown), i.key_pressed(egui::Key::Enter)));
        let mut highlighted = current.unwrap_or(0);
        if down || up {
            // The next line that can be chosen.
            let mut place = highlighted as isize;
            loop {
                place += if down { 1 } else { -1 };
                if place < 0 || place as usize >= places.len() {
                    break;
                }
                if can(&catalog.entries[places[place as usize]]) {
                    highlighted = place as usize;
                    let entry = &catalog.entries[places[highlighted]];
                    *value = (entry.species, entry.form);
                    break;
                }
            }
        }
        if enter {
            if let Some(&place) = places.get(highlighted) {
                let entry = &catalog.entries[place];
                if can(entry) {
                    chosen = Some((entry.species, entry.form));
                }
            }
        }
        let mut area = egui::ScrollArea::vertical().id_salt(id.with("rows")).max_height(360.0).min_scrolled_height(360.0);
        if up || down || (current.is_some() && catalog.search.is_empty() && !open) {
            area = area.vertical_scroll_offset(((highlighted as f32 + 0.5) * LIST_ROW_HEIGHT - 180.0).max(0.0));
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        let sd = catalog.source.sd.clone();
        area.show_rows(ui, LIST_ROW_HEIGHT, places.len(), |ui, range| {
            for row_place in range {
                let entry = &catalog.entries[places[row_place]];
                let enabled = can(entry);
                let (row, response) = ui.allocate_exact_size(egui::vec2(LIST_WIDTH, LIST_ROW_HEIGHT), if enabled { egui::Sense::click() } else { egui::Sense::hover() });
                if !ui.is_rect_visible(row) {
                    continue;
                }
                if row_place == highlighted && current.is_some() {
                    ui.painter().rect_filled(row, egui::Rounding::same(6.0), color::accent_soft());
                } else if response.hovered() && enabled {
                    ui.painter().rect_filled(row, egui::Rounding::same(6.0), color::surface_strong());
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let icon = form_icon(&mut catalog.icons, catalog.icon_garc.as_ref(), sd.as_ref(), ui.ctx(), entry.species, entry.form);
                paint_named_row(ui, row, entry.species, &entry.name, Some(&entry.row), icon);
                if !enabled {
                    // A line that cannot be chosen is greyed out.
                    ui.painter().rect_filled(row, egui::Rounding::same(6.0), color::bg().gamma_multiply(0.6));
                }
                if response.clicked() && enabled {
                    chosen = Some((entry.species, entry.form));
                }
            }
        });
    });
    if let Some(picked) = chosen {
        *value = picked;
        ui.memory_mut(|m| m.close_popup());
    }
    *value != before
}

/// A menu of the items, with their pictures, their pocket and their price. `none` adds the line "None" (the item 0).
pub fn item_menu(ui: &mut egui::Ui, id_salt: &str, value: &mut u16, width: f32, none: bool) -> bool {
    let list = catalog().lock().ok().and_then(|catalog| catalog.items.clone());
    let Some(list) = list else { return false };
    if let (Ok(mut items), Some(sd)) = (list.lock(), catalog().lock().ok().and_then(|c| c.source.sd.clone())) {
        items.refresh_custom(Some(&sd));
    }
    let mut item = *value as usize;
    let changed = sango_ui::item_menu::shared_menu(ui, id_salt, &mut item, width, &list, none);
    if changed {
        *value = item as u16;
    }
    changed
}

/// A menu of the moves, with their type, their category, their power, their accuracy and their PP.
pub fn move_menu(ui: &mut egui::Ui, id_salt: &str, value: &mut u16, width: f32) -> bool {
    move_menu_of(ui, id_salt, value, width, None)
}

/// [`move_menu`] with only the moves that `allowed` takes. The button still shows another value.
pub fn move_menu_of(ui: &mut egui::Ui, id_salt: &str, value: &mut u16, width: f32, allowed: Option<&dyn Fn(u16) -> bool>) -> bool {
    let Ok(catalog) = catalog().lock() else { return false };
    let id = ui.make_persistent_id(("move_menu", id_salt));
    crate::custom_moves::refresh(catalog.source.sd.as_ref());
    let name = if *value == 0 { "No move".to_string() } else { Some(crate::learnset::move_name(*value)).filter(|name| *name != "-").map_or_else(|| format!("Move {value}"), str::to_string) };
    // The type of the move, as the game draws it, before the number and the name: the same button as the page Move.
    let kind = if *value == 0 { None } else { catalog.moves.move_kind(*value) };
    let has_icon = kind.is_some_and(|kind| crate::battle_icons::type_texture(ui.ctx(), kind).is_some());
    let mut label = egui::text::LayoutJob::default();
    let text = if *value == 0 { format!("{name}  ⏷") } else { format!("#{:03} {name}  ⏷", *value) };
    label.append(&text, if has_icon { crate::battle_icons::ICON_SIZE.x + 8.0 } else { 0.0 }, egui::TextFormat { font_id: egui::TextStyle::Button.resolve(ui.style()), color: ui.visuals().text_color(), ..Default::default() });
    // The button is drawn by hand: its text starts at the left, after the icon (the text of an egui button is in the middle).
    let (rect, button) = ui.allocate_exact_size(egui::vec2(width, 26.0), egui::Sense::click());
    {
        let visuals = ui.style().interact(&button);
        ui.painter().rect(rect, visuals.rounding, visuals.weak_bg_fill, visuals.bg_stroke);
        let galley = ui.painter().layout_job(label);
        let at = egui::pos2(rect.left() + 6.0, rect.center().y - galley.size().y / 2.0);
        ui.painter().galley(at, galley, visuals.text_color());
    }
    let button = button.on_hover_cursor(egui::CursorIcon::PointingHand);
    if let (Some(kind), true) = (kind, has_icon) {
        crate::battle_icons::paint_type(ui.painter(), kind, egui::pos2(button.rect.left() + 6.0, button.rect.center().y));
    }
    widget::register_focusable(ui, id, button.rect);
    if button.clicked() {
        widget::set_active_id(ui, id);
    }
    match catalog.moves.choose_move_in(ui, id, &button, Some(*value), allowed) {
        Some(picked) if picked != *value => {
            *value = picked;
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use std::cell::Cell;

    /// The menus share one catalog: one test of the menus runs at a time.
    static TURN: Mutex<()> = Mutex::new(());

    fn key(key: egui::Key) -> egui::Event {
        egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }
    }

    /// Runs one frame of a menu that starts at the top left of the page.
    fn frame_of(ctx: &egui::Context, events: Vec<egui::Event>, draw: &mut dyn FnMut(&mut egui::Ui)) {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0))), events, ..Default::default() };
        let _ = ctx.run(input, |ctx| {
            widget::set_page_focus(ctx, true);
            egui::CentralPanel::default().show(ctx, |ui| draw(ui));
        });
    }

    /// A click on the menu, which opens the list, then a second click, which closes it and leaves the focus on the menu.
    fn click_twice(ctx: &egui::Context, draw: &mut dyn FnMut(&mut egui::Ui)) {
        let at = egui::pos2(40.0, 20.0);
        let click = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        frame_of(ctx, Vec::new(), draw);
        for _ in 0..2 {
            frame_of(ctx, vec![egui::Event::PointerMoved(at), click(true)], draw);
            frame_of(ctx, vec![click(false)], draw);
            frame_of(ctx, Vec::new(), draw);
        }
        assert!(!ctx.memory(|m| m.any_popup_open()), "the list is closed");
    }

    /// With the list closed, the arrows change the Pokémon and the move of a menu that has the focus.
    #[test]
    fn the_arrows_walk_the_menus_while_closed() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dump = std::env::var_os("SANGO_DUMP").map(|folder| sango_core::Dump::open(folder.to_str().unwrap_or_default()));
        let Some(Ok(dump)) = dump else { return };
        set_source(&Session { dump: Some(dump), ..Session::default() });

        let ctx = egui::Context::default();
        let value = Cell::new((25usize, 0usize));
        let mut draw = |ui: &mut egui::Ui| {
            let mut now = value.get();
            pokemon_menu(ui, "arrows", &mut now, 300.0, Some(&|_, form| form == 0), None);
            value.set(now);
        };
        click_twice(&ctx, &mut draw);
        frame_of(&ctx, vec![key(egui::Key::ArrowDown)], &mut draw);
        frame_of(&ctx, vec![key(egui::Key::ArrowDown)], &mut draw);
        frame_of(&ctx, vec![key(egui::Key::ArrowUp)], &mut draw);
        assert_eq!(value.get(), (26, 0));

        let ctx = egui::Context::default();
        let chosen = Cell::new(33u16);
        let mut draw = |ui: &mut egui::Ui| {
            let mut now = chosen.get();
            move_menu(ui, "arrows", &mut now, 300.0);
            chosen.set(now);
        };
        click_twice(&ctx, &mut draw);
        frame_of(&ctx, vec![key(egui::Key::ArrowDown)], &mut draw);
        let after_one = chosen.get();
        frame_of(&ctx, vec![key(egui::Key::ArrowDown)], &mut draw);
        frame_of(&ctx, vec![key(egui::Key::ArrowUp)], &mut draw);
        assert_ne!(after_one, 33);
        assert_eq!(chosen.get(), after_one);
        // Enter opens the list, the arrows change the move and the list stays open, then Enter closes it.
        frame_of(&ctx, vec![key(egui::Key::Enter)], &mut draw);
        frame_of(&ctx, Vec::new(), &mut draw);
        frame_of(&ctx, vec![key(egui::Key::ArrowDown)], &mut draw);
        assert!(ctx.memory(|m| m.any_popup_open()));
        frame_of(&ctx, vec![key(egui::Key::Enter)], &mut draw);
        frame_of(&ctx, Vec::new(), &mut draw);
        assert!(!ctx.memory(|m| m.any_popup_open()));
        assert_ne!(chosen.get(), after_one);
    }

    /// The plain list of choices of the evolutions and the learnset: the arrows walk it closed when it shows a value, and open when
    /// it adds a line.
    #[test]
    fn the_arrows_walk_a_list_of_choices() {
        use crate::learnset::{choose, Choice};
        let choices: Vec<Choice> = (0..40).map(|value| Choice { label: format!("Choice {value}"), kind: None, value }).collect();
        let id = egui::Id::new("arrows_choices");
        let draw_menu = |ui: &mut egui::Ui, current: Option<usize>| {
            let anchor = ui.add_sized([300.0, 30.0], egui::Button::new("Menu"));
            choose(ui, id, &anchor, &choices, current)
        };
        let ctx = egui::Context::default();
        let value = Cell::new(5);
        let mut draw = |ui: &mut egui::Ui| {
            if let Some(new) = draw_menu(ui, Some(value.get())) {
                value.set(new);
            }
        };
        click_twice(&ctx, &mut draw);
        frame_of(&ctx, vec![key(egui::Key::ArrowDown)], &mut draw);
        frame_of(&ctx, vec![key(egui::Key::ArrowDown)], &mut draw);
        assert_eq!(value.get(), 7);

        let ctx = egui::Context::default();
        let added = Cell::new(None);
        let mut draw = |ui: &mut egui::Ui| added.set(draw_menu(ui, None).or(added.get()));
        let at = egui::pos2(40.0, 20.0);
        let click = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        frame_of(&ctx, Vec::new(), &mut draw);
        frame_of(&ctx, vec![egui::Event::PointerMoved(at), click(true)], &mut draw);
        frame_of(&ctx, vec![click(false)], &mut draw);
        frame_of(&ctx, vec![key(egui::Key::ArrowDown)], &mut draw);
        frame_of(&ctx, vec![key(egui::Key::ArrowDown)], &mut draw);
        frame_of(&ctx, vec![key(egui::Key::Enter)], &mut draw);
        frame_of(&ctx, Vec::new(), &mut draw);
        assert_eq!(added.get(), Some(2));
    }

    /// The menu draws closed and open without the dump, and a click on the button opens its list.
    #[test]
    fn the_pokemon_menu_opens_and_keeps_its_value() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        set_source(&Session::default());
        let ctx = egui::Context::default();
        let mut value = (25, 0);
        let frame = |events: Vec<egui::Event>, value: &mut (usize, usize)| {
            let mut input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0))), ..Default::default() };
            input.events = events;
            let mut changed = false;
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| changed = pokemon_menu(ui, "test", value, 300.0, Some(&|_, form| form == 0), Some("No Pokémon")));
            });
            changed
        };
        assert!(!frame(Vec::new(), &mut value));
        let click = |pressed| egui::Event::PointerButton { pos: egui::pos2(40.0, 25.0), button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        frame(vec![egui::Event::PointerMoved(egui::pos2(40.0, 25.0)), click(true), click(false)], &mut value);
        assert!(!frame(Vec::new(), &mut value), "opening the list does not change the value");
        assert_eq!(value, (25, 0));
    }
}
