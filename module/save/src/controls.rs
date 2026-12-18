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

//! The controls of the page that the other pages do not have: a text field that the keys open, a menu of names, and the grid of
//! the places of the party and of the boxes.

use sango_ui::theme::color;
use sango_ui::{egui, focus, game_text, widget};

/// A text field of one line. With the keys: Enter starts to type, and Enter again stops. Gives true when the text changed.
pub fn text_field(ui: &mut egui::Ui, id_salt: &str, value: &mut String, length: usize, width: f32) -> bool {
    // The text box of the game, with its keyboard, its colors and its characters. A mark that is not finished (`[char E0`) stays in the
    // box until it is whole.
    let key = ui.make_persistent_id(("save_text_typed", id_salt));
    let units: Vec<u16> = value.encode_utf16().collect();
    let saved = sango_core::text::chars_to_text(&units);
    let mut text = ui.data(|data| data.get_temp::<(String, String)>(key)).filter(|(of, _)| *of == saved).map_or_else(|| saved.clone(), |(_, typed)| typed);
    let response = game_text::edit_line(ui, ("save_text", id_salt), &mut text, width);
    reachable(ui, &response);
    if !response.changed() {
        return false;
    }
    match sango_core::text::text_to_chars(&text) {
        Ok(units) if units.len() <= length && units.iter().all(|&unit| unit >= 0x20) => {
            ui.data_mut(|data| data.remove::<(String, String)>(key));
            *value = String::from_utf16_lossy(&units);
            true
        }
        // Too long: the text stays as it was.
        Ok(_) => false,
        Err(_) => {
            ui.data_mut(|data| data.insert_temp(key, (saved, text)));
            false
        }
    }
}

/// Puts a text box that is made elsewhere in the keys of the page, as [`text_field`] does.
pub fn reachable(ui: &mut egui::Ui, response: &egui::Response) {
    widget::register_focusable(ui, response.id, response.rect);
    keys_of(ui, response.id, response);
}

/// The keys of a text box: it is the active one after a click, and Enter starts to type.
fn keys_of(ui: &mut egui::Ui, id: egui::Id, response: &egui::Response) {
    if response.clicked() || response.has_focus() {
        widget::set_active_id(ui, id);
    }
    if widget::is_active(ui, id) && widget::page_has_focus(ui) && !response.has_focus() && !response.lost_focus() && !ui.ctx().wants_keyboard_input() {
        widget::glow(ui, response.rect, 6.0);
        widget::scroll_active_into_view(ui, response);
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
            response.request_focus();
        }
    }
}

/// A text box of several lines. With the keys: Enter starts to type, and Escape stops. Gives true when the text changed.
pub fn text_box(ui: &mut egui::Ui, id_salt: &str, value: &mut String, rows: usize, width: f32) -> bool {
    let id = ui.make_persistent_id(("save_text_box", id_salt));
    let response = ui.add(egui::TextEdit::multiline(value).id(id).desired_rows(rows).desired_width(width));
    widget::register_focusable(ui, id, response.rect);
    keys_of(ui, id, &response);
    response.changed()
}

/// A menu of names for a number from 0. Gives true when the value changed.
pub fn menu(ui: &mut egui::Ui, id_salt: &str, value: &mut usize, names: &[String], width: f32) -> bool {
    let shown = sango_ui::picker::numbered(*value, names.len(), names.get(*value).map_or("Unknown", String::as_str));
    menu_showing(ui, id_salt, value, names, &shown, width)
}

/// [`menu`] whose button shows `shown`, a shorter text than the line of the list.
pub fn menu_showing(ui: &mut egui::Ui, id_salt: &str, value: &mut usize, names: &[String], shown: &str, width: f32) -> bool {
    let before = *value;
    let combo = sango_ui::menu::ComboBox::from_id_salt(("save_menu", id_salt)).selected_text(shown).width(width).height(360.0).show_ui(ui, |ui| {
        for (at, name) in names.iter().enumerate() {
            sango_ui::widget::menu_value(ui, value, at, &sango_ui::picker::numbered(at, names.len(), name));
        }
    });
    let values: Vec<usize> = (0..names.len()).collect();
    focus::combo_arrows(ui, &combo.response, value, &values);
    *value != before
}

/// What a place of a grid shows.
pub struct Cell {
    /// The icon of the Pokémon, or nothing for an empty place.
    pub icon: Option<egui::TextureHandle>,
    pub text: String,
    /// True when the place is not as in the file.
    pub changed: bool,
}

/// The size of a place of a grid.
pub const CELL: egui::Vec2 = egui::vec2(104.0, 62.0);

/// The id of a grid, for the keys and the tests.
pub fn grid_id(id_salt: &str) -> egui::Id {
    egui::Id::new(("save_grid", id_salt))
}

/// A grid of places. A click chooses one, and the four arrows move the choice when the grid has the focus. Gives true when the
/// chosen place changed.
pub fn grid(ui: &mut egui::Ui, id_salt: &str, cells: &[Cell], columns: usize, chosen: &mut usize) -> bool {
    let before = *chosen;
    let id = grid_id(id_salt);
    let gap = 4.0;
    let rows = cells.len().div_ceil(columns);
    let size = egui::vec2(columns as f32 * (CELL.x + gap) - gap, rows as f32 * (CELL.y + gap) - gap);
    let (area, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let mut clicked = false;
    for (at, cell) in cells.iter().enumerate() {
        let corner = area.min + egui::vec2((at % columns) as f32 * (CELL.x + gap), (at / columns) as f32 * (CELL.y + gap));
        let rect = egui::Rect::from_min_size(corner, CELL);
        let response = ui.interact(rect, id.with(at), egui::Sense::click());
        if response.clicked() {
            *chosen = at;
            clicked = true;
        }
        let selected = *chosen == at;
        let fill = if selected { color::ACCENT.gamma_multiply(0.18) } else if response.hovered() { color::surface() } else { color::bg() };
        let line = if selected { color::ACCENT } else { color::field_border() };
        ui.painter().rect(rect, 6.0, fill, egui::Stroke::new(if selected { 2.0_f32 } else { 1.0 }, line));
        if let Some(icon) = &cell.icon {
            let place = egui::Rect::from_center_size(rect.center() - egui::vec2(0.0, 9.0), egui::vec2(48.0, 36.0));
            ui.painter().image(icon.id(), place, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
        }
        let ink = if cell.changed { color::ACCENT } else { color::text() };
        let font = egui::FontId::proportional(11.5);
        let text = ui.painter().layout(cell.text.clone(), font, ink, CELL.x - 6.0);
        // One line only: the end of a long name is cut by the place.
        let at = egui::pos2(rect.center().x - text.size().x.min(CELL.x - 6.0) / 2.0, rect.bottom() - 17.0);
        ui.painter().with_clip_rect(rect.intersect(ui.clip_rect())).galley(at, text, ink);
    }
    // From the first column, the arrow left goes out of the grid; from the others, it moves the choice.
    ui.data_mut(|d| d.insert_temp(id.with("handles_left"), *chosen % columns != 0));
    if focus::focus(ui, id, area.intersect(ui.clip_rect()), clicked, true, None) {
        let across = focus::steps(ui, true);
        let down = focus::steps(ui, false) * columns as isize;
        if let Some(to) = focus::stepped(*chosen, across + down, cells.len()) {
            *chosen = to;
        }
    }
    *chosen != before
}
