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

//! The list of Pokémon that other pages show: the same rows as the species menu of the Species page.
//!
//! A row is a species or one of its forms ("Rotom-Heat"): the icon, the number, the name, the two types, the six base stats and their
//! total. A click on a column name sorts the list.

use crate::{form_icon, list_header, paint_named_row, read_list_entries, sort_entries, ListEntry, SortColumn, ARCHIVE, LIST_ROW_HEIGHT, LIST_WIDTH};
use sango_core::{Garc, SdCard};
use sango_ui::theme::color;
use sango_ui::{egui, focus, widget, Session};
use std::collections::HashMap;
use std::path::PathBuf;

/// The room of one icon in a compact list.
const ICON_CELL: egui::Vec2 = egui::vec2(40.0, 31.0);

/// A sortable list of species and forms with icons, types and base stats.
pub struct SpeciesTable {
    /// The dump that the data comes from.
    root: Option<PathBuf>,
    icon_garc: Option<Garc>,
    /// The SD card: the icons that the user changed.
    sd: Option<SdCard>,
    /// The icon textures, one per species and form: decoded at the first display, then kept.
    icon_textures: HashMap<(usize, usize), Option<egui::TextureHandle>>,
    /// The types and the base stats of all the species and forms.
    entries: Vec<ListEntry>,
    /// The place in `entries` of each species and form.
    places: HashMap<(usize, usize), usize>,
    sort_column: SortColumn,
    sort_descending: bool,
}

impl Default for SpeciesTable {
    fn default() -> Self {
        SpeciesTable {
            root: None,
            icon_garc: None,
            sd: None,
            icon_textures: HashMap::new(),
            entries: Vec::new(),
            places: HashMap::new(),
            sort_column: SortColumn::Number,
            sort_descending: false,
        }
    }
}

impl SpeciesTable {
    /// The width of the list, in points.
    pub const WIDTH: f32 = LIST_WIDTH;
    /// The height of one row, in points: `show` with `rows * ROW_HEIGHT` shows that many rows, and the others scroll.
    pub const ROW_HEIGHT: f32 = LIST_ROW_HEIGHT;

    /// The number of icons on a line of [`SpeciesTable::icons`].
    pub const ICONS_PER_ROW: usize = 8;
    /// The width of a list of icons, in points.
    pub const ICONS_WIDTH: f32 = Self::ICONS_PER_ROW as f32 * ICON_CELL.x;
    /// The height of one line of icons, in points.
    pub const ICON_ROW_HEIGHT: f32 = ICON_CELL.y;

    /// Draws these species and forms as a compact list: their icons, eight on a line, in the order given. The name shows while the
    /// pointer is on an icon, and under the list for the chosen one. A click gives the list the focus: the arrows then change the
    /// chosen icon and Enter takes it (Ctrl and an arrow leaves the list). Returns the species and the form that the user took.
    ///
    /// `id_salt` must differ for two lists in the same parent. `height` is the most that the lines take.
    pub fn icons(&mut self, ui: &mut egui::Ui, id_salt: &str, pokemon: &[(usize, usize)], height: f32) -> Option<(usize, usize)> {
        if pokemon.is_empty() {
            return None;
        }
        let id = ui.make_persistent_id((id_salt, "icons"));
        let before: usize = ui.data(|d| d.get_temp(id)).unwrap_or(0).min(pokemon.len() - 1);
        let mut chosen = before;
        let mut clicked = None;
        let per_row = Self::ICONS_PER_ROW;
        let rows = pokemon.len().div_ceil(per_row);
        // The keys of the last frame go first: the line of the chosen icon then scrolls into view in this one.
        let active = widget::is_active(ui, id) && widget::page_has_focus(ui);
        if active {
            widget::claim_arrows(ui.ctx());
            let step = focus::steps(ui, true) + focus::steps(ui, false) * per_row as isize;
            if let Some(to) = focus::stepped(chosen, step, pokemon.len()) {
                chosen = to;
            }
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
                clicked = Some(pokemon[chosen]);
            }
        }
        let wanted = (rows as f32 * ICON_CELL.y).min(height);
        ui.allocate_ui(egui::vec2(Self::ICONS_WIDTH, wanted), |ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            egui::ScrollArea::vertical().id_salt(id_salt).max_height(wanted).min_scrolled_height(ICON_CELL.y).auto_shrink([false, true]).show(ui, |ui| {
                let (area, response) = ui.allocate_exact_size(egui::vec2(Self::ICONS_WIDTH, rows as f32 * ICON_CELL.y), egui::Sense::click());
                let cell_of = |place: usize| egui::Rect::from_min_size(area.min + egui::vec2((place % per_row) as f32 * ICON_CELL.x, (place / per_row) as f32 * ICON_CELL.y), ICON_CELL);
                let under = |pointer: egui::Pos2| {
                    let at = pointer - area.min;
                    let (column, row) = ((at.x / ICON_CELL.x) as usize, (at.y / ICON_CELL.y) as usize);
                    let place = row * per_row + column;
                    (at.x >= 0.0 && at.y >= 0.0 && column < per_row && place < pokemon.len()).then_some(place)
                };
                let hovered = response.hover_pos().and_then(under);
                if response.clicked() {
                    if let Some(place) = response.interact_pointer_pos().and_then(under) {
                        chosen = place;
                        clicked = Some(pokemon[place]);
                    }
                }
                let shown = area.intersect(ui.clip_rect());
                let focused = focus::focus(ui, id, shown, response.clicked(), false, None);
                if focused && chosen != before {
                    ui.scroll_to_rect(cell_of(chosen), None);
                }
                for (place, &(species, form)) in pokemon.iter().enumerate() {
                    let cell = cell_of(place);
                    if !ui.is_rect_visible(cell) {
                        continue;
                    }
                    if focused && place == chosen {
                        ui.painter().rect_filled(cell, egui::Rounding::same(6.0), color::accent_soft());
                        ui.painter().rect_stroke(cell.shrink(1.0), egui::Rounding::same(6.0), egui::Stroke::new(2.0_f32, color::ACCENT));
                    } else if hovered == Some(place) {
                        ui.painter().rect_filled(cell, egui::Rounding::same(6.0), color::surface_strong());
                    }
                    let icon = egui::Rect::from_center_size(cell.center(), egui::vec2(40.0, 30.0));
                    match form_icon(&mut self.icon_textures, self.icon_garc.as_ref(), self.sd.as_ref(), ui.ctx(), species, form) {
                        Some(texture) => {
                            ui.painter().image(texture.id(), icon, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                        }
                        None => {
                            ui.painter().text(cell.center(), egui::Align2::CENTER_CENTER, format!("#{species}"), egui::FontId::proportional(11.0), color::muted());
                        }
                    }
                }
                if let Some(place) = hovered {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    let (species, form) = pokemon[place];
                    response.on_hover_text_at_pointer(crate::entry_name(species, form));
                }
            });
        });
        ui.data_mut(|d| d.insert_temp(id, chosen));
        if widget::is_active(ui, id) {
            let (species, form) = pokemon[chosen];
            ui.label(widget::hint(&format!("#{species:03} {}  (Enter opens it)", crate::entry_name(species, form))));
        }
        clicked
    }

    /// Reads the types and the base stats again (the SD card first, then the romfs). The icons are opened once for each dump.
    pub fn load(&mut self, session: &Session) {
        let Some(dump) = &session.dump else { return };
        let garc = Garc::open(&dump.archive(ARCHIVE)).ok();
        self.entries = read_list_entries(garc.as_ref(), session);
        self.places = self.entries.iter().enumerate().map(|(place, e)| ((e.species, e.form), place)).collect();
        if self.sd.as_ref().map(|sd| sd.local().to_path_buf()) != session.sd.as_ref().map(|sd| sd.local().to_path_buf()) {
            self.sd = session.sd.clone();
            self.icon_textures.clear();
        }
        if self.root.as_deref() != Some(dump.root()) {
            self.root = Some(dump.root().to_path_buf());
            self.icon_garc = Garc::open(&dump.archive(crate::icons::ICON_ARCHIVE)).ok();
            self.icon_textures.clear();
        }
    }

    /// Draws the list of these species and forms, sorted. Returns the species and the form that the user clicked, if any.
    ///
    /// `id_salt` must differ for two lists in the same parent. `height` is the most that the rows take.
    pub fn show(&mut self, ui: &mut egui::Ui, id_salt: &str, pokemon: &[(usize, usize)], height: f32) -> Option<(usize, usize)> {
        list_header(ui, &mut self.sort_column, &mut self.sort_descending);
        ui.separator();
        // A species and a form without data in the list (the list is not read yet) still gets a line, with its name only.
        let mut extra: Vec<ListEntry> = Vec::new();
        let mut sorted: Vec<usize> = Vec::new();
        for &(species, form) in pokemon {
            match self.places.get(&(species, form)) {
                Some(&place) => sorted.push(place),
                None => {
                    sorted.push(self.entries.len() + extra.len());
                    extra.push(ListEntry {
                        species,
                        form,
                        name: crate::entry_name(species, form),
                        row: crate::ListRow { types: [0, 0], stats: [0; 6], total: 0, modified: false },
                    });
                }
            }
        }
        let all: Vec<ListEntry> = self.entries.iter().cloned().chain(extra).collect();
        sort_entries(&mut sorted, &all, self.sort_column, self.sort_descending);
        let mut clicked = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        // The list gets its height from the number of rows, not from the room that the parent has left:
        // in a row of a layout the room can be very small, and the list would show about two rows.
        let wanted = (sorted.len() as f32 * LIST_ROW_HEIGHT).min(height);
        ui.allocate_ui(egui::vec2(LIST_WIDTH, wanted), |ui| {
            egui::ScrollArea::vertical().id_salt(id_salt).auto_shrink([false, false]).show_rows(ui, LIST_ROW_HEIGHT, sorted.len(), |ui, range| {
                for &place in &sorted[range] {
                    let entry = &all[place];
                    let (rect, response) = ui.allocate_exact_size(egui::vec2(LIST_WIDTH, LIST_ROW_HEIGHT), egui::Sense::click());
                    if !ui.is_rect_visible(rect) {
                        continue;
                    }
                    if response.hovered() {
                        ui.painter().rect_filled(rect, egui::Rounding::same(6.0), color::surface_strong());
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    let icon = form_icon(&mut self.icon_textures, self.icon_garc.as_ref(), self.sd.as_ref(), ui.ctx(), entry.species, entry.form);
                    paint_named_row(ui, rect, entry.species, &entry.name, Some(&entry.row), icon);
                    if response.clicked() {
                        clicked = Some((entry.species, entry.form));
                    }
                }
            });
        });
        clicked
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// The height that the list takes in its first frame, for a list of `count` species.
    fn first_frame_height(count: usize, max: f32) -> f32 {
        let mut table = SpeciesTable::default();
        let list: Vec<(usize, usize)> = (1..=count).map(|n| (n, 0)).collect();
        let ctx = egui::Context::default();
        let mut height = 0.0;
        let mut input = egui::RawInput::default();
        input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1900.0, 1000.0)));
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let before = ui.cursor().top();
                table.show(ui, "test_list", &list, max);
                height = ui.cursor().top() - before;
            });
        });
        height
    }

    #[test]
    fn a_long_list_shows_many_rows_at_once() {
        // Even when the parent has almost no room left, the list keeps its height.
        let mut table = SpeciesTable::default();
        let list: Vec<(usize, usize)> = (1..=300).map(|n| (n, 0)).collect();
        let ctx = egui::Context::default();
        let mut input = egui::RawInput::default();
        input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1900.0, 1000.0)));
        let mut height = 0.0;
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.allocate_ui(egui::vec2(700.0, 20.0), |ui| {
                    let before = ui.cursor().top();
                    table.show(ui, "narrow_parent", &list, 560.0);
                    height = ui.cursor().top() - before;
                });
            });
        });
        assert!(height >= 10.0 * LIST_ROW_HEIGHT, "the list is only {height} points high in a small parent");
        // The rows alone are more than 10 times the height of a row.
        assert!(first_frame_height(300, 560.0) >= 10.0 * LIST_ROW_HEIGHT + 20.0, "{}", first_frame_height(300, 560.0));
    }

    #[test]
    fn the_keys_choose_an_icon_and_enter_takes_it() {
        let mut table = SpeciesTable::default();
        let list: Vec<(usize, usize)> = (1..=30).map(|n| (n, 0)).collect();
        let ctx = egui::Context::default();
        let mut taken = None;
        let mut frame = |key: Option<egui::Key>, first: bool, table: &mut SpeciesTable| {
            let events = key.map(|key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }).into_iter().collect();
            let input = egui::RawInput { events, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 700.0))), ..Default::default() };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    widget::set_page_focus(ctx, true);
                    if first {
                        widget::set_active_id(ui, ui.make_persistent_id(("grid", "icons")));
                    }
                    if let Some(found) = table.icons(ui, "grid", &list, 200.0) {
                        taken = Some(found);
                    }
                });
            });
        };
        frame(None, true, &mut table);
        // Right once, then Down once: the second icon of the second line.
        frame(Some(egui::Key::ArrowRight), false, &mut table);
        frame(Some(egui::Key::ArrowDown), false, &mut table);
        frame(Some(egui::Key::Enter), false, &mut table);
        assert_eq!(taken, Some((10, 0)));
    }

    #[test]
    fn a_short_list_takes_only_its_rows() {
        // A scroll area is never lower than 64 points, so the test compares lists of 3 and 5 rows.
        let three = first_frame_height(3, 560.0);
        let five = first_frame_height(5, 560.0);
        assert!((five - three - 2.0 * LIST_ROW_HEIGHT).abs() < 1.0, "{three} {five}");
    }
}
