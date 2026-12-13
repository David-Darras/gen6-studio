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

//! The drop-down list of the studio: it is used as `egui::ComboBox`, with two differences. The closed list keeps its width: a
//! long name is cut. The open list has a search field, which keeps the rows that have the typed text.
//!
//! The rows of a list come from [`widget::menu_row`] or [`widget::menu_value`]: only those follow the search. In the search
//! field, Up and Down choose the row before or after, and Enter closes the list. After a typed text, Enter takes the first
//! row that has it.

use crate::picker::{menu_button, simple};
use crate::theme::color;
use crate::{egui, widget};

/// The widest that a closed list becomes without a width of its own.
const WIDEST: f32 = 260.0;

/// What the open list knows, from a frame to the next.
#[derive(Clone, Default)]
struct Search {
    query: String,
    /// The row that the arrows are on, among the rows that are shown.
    cursor: Option<usize>,
    /// The rows that are shown, and the chosen one among them.
    count: usize,
    chosen: Option<usize>,
    /// True at the frame of Enter, at the frame of an arrow, and at the frame that moves the cursor.
    accept: bool,
    arrow: bool,
    moved: bool,
}

/// Where the rows of the list that is being drawn find [`Search`].
fn current() -> egui::Id {
    egui::Id::new("sango_menu_search")
}

/// A row of a list: see [`widget::menu_row`]. Outside of a list of this module, it is a plain row.
pub(crate) fn row(ui: &mut egui::Ui, chosen: bool, text: egui::WidgetText) -> egui::Response {
    let name = text.text().to_string();
    entry(ui, &name, chosen, |ui| ui.selectable_label(chosen, text)).unwrap_or_else(|| {
        // A row that the search hides: a response that nothing can touch.
        let id = ui.id().with(("sango_hidden_row", &name));
        ui.interact(egui::Rect::NOTHING, id, egui::Sense::hover())
    })
}

/// A row that the page draws itself (a picture, a color): `name` is what the search reads and `draw` paints the row and gives
/// its response, which takes the clicks. `None` when the search hides the row.
pub fn entry(ui: &mut egui::Ui, name: &str, chosen: bool, draw: impl FnOnce(&mut egui::Ui) -> egui::Response) -> Option<egui::Response> {
    if !matches(ui, name) {
        return None;
    }
    let Some(mut search) = ui.data(|d| d.get_temp::<Search>(current())) else {
        let row = draw(ui);
        widget::scroll_to_chosen(ui, &row, chosen);
        return Some(row);
    };
    let place = search.count;
    search.count += 1;
    let mut row = draw(ui);
    if chosen {
        search.chosen = Some(place);
    }
    if search.cursor == Some(place) {
        ui.painter().rect_stroke(row.rect, 2.0, egui::Stroke::new(1.5_f32, color::ACCENT));
        if search.moved {
            row.scroll_to_me(None);
        }
    } else if search.cursor.is_none() && search.query.is_empty() {
        widget::scroll_to_chosen(ui, &row, chosen);
    }
    // A click of the pointer closes the list. A key takes the row as a click does, and Enter closes the list by itself.
    if row.clicked() {
        ui.memory_mut(|m| m.close_popup());
    }
    if search.cursor == Some(place) && (search.accept || search.arrow) {
        row.fake_primary_click = true;
    }
    ui.data_mut(|d| d.insert_temp(current(), search));
    Some(row)
}

/// True when the search of the open list keeps a row of this name.
pub fn matches(ui: &egui::Ui, name: &str) -> bool {
    ui.data(|d| d.get_temp::<Search>(current())).is_none_or(|search| simple(name).contains(&simple(&search.query)))
}

/// For a list that draws only the rows in sight: counts `rows` rows that are not drawn.
pub fn skip(ui: &egui::Ui, rows: usize) {
    if let Some(mut search) = ui.data(|d| d.get_temp::<Search>(current())) {
        search.count += rows;
        ui.data_mut(|d| d.insert_temp(current(), search));
    }
}

/// The row that a key just moved to: a list that draws only the rows in sight scrolls to it.
pub fn moved_to(ui: &egui::Ui) -> Option<usize> {
    ui.data(|d| d.get_temp::<Search>(current())).filter(|search| search.moved).and_then(|search| search.cursor)
}

/// The drop-down list: the same calls as `egui::ComboBox`.
pub struct ComboBox {
    id: egui::Id,
    label: Option<egui::WidgetText>,
    shown: egui::WidgetText,
    width: Option<f32>,
    height: f32,
}

impl ComboBox {
    pub fn from_id_salt(salt: impl std::hash::Hash) -> ComboBox {
        ComboBox { id: egui::Id::new(salt), label: None, shown: egui::WidgetText::default(), width: None, height: 300.0 }
    }

    /// A list with its name after it.
    pub fn from_label(label: impl Into<egui::WidgetText>) -> ComboBox {
        let label = label.into();
        ComboBox { label: Some(label.clone()), ..ComboBox::from_id_salt(label.text()) }
    }

    pub fn selected_text(mut self, text: impl Into<egui::WidgetText>) -> ComboBox {
        self.shown = text.into();
        self
    }

    pub fn width(mut self, width: f32) -> ComboBox {
        self.width = Some(width);
        self
    }

    /// The height of the rows of the open list.
    pub fn height(mut self, height: f32) -> ComboBox {
        self.height = height;
        self
    }

    pub fn show_ui<R>(mut self, ui: &mut egui::Ui, rows: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<Option<R>> {
        match self.label.take() {
            Some(label) => {
                ui.horizontal(|ui| {
                    let shown = self.show(ui, rows);
                    ui.label(label);
                    shown
                })
                .inner
            }
            None => self.show(ui, rows),
        }
    }

    fn show<R>(self, ui: &mut egui::Ui, rows: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<Option<R>> {
        let button_id = ui.make_persistent_id(self.id);
        // The name that egui gives to the list of a menu: the keys of the page look for it.
        let popup_id = button_id.with("popup");
        let open = ui.memory(|m| m.is_popup_open(popup_id));
        let width = self.width.unwrap_or_else(|| {
            let text = self.shown.clone().into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Button);
            (text.size().x + 30.0).clamp(ui.spacing().combo_width, WIDEST)
        });
        let button = menu_button(ui, button_id, self.shown.clone(), width, open);
        if button.clicked() {
            ui.memory_mut(|m| m.toggle_popup(popup_id));
        }
        let key = popup_id.with("search");
        let below = ui.next_widget_position().y + self.height + 40.0 < ui.ctx().screen_rect().bottom() || button.rect.top() < self.height + 40.0;
        let side = if below { egui::AboveOrBelow::Below } else { egui::AboveOrBelow::Above };
        let height = self.height;
        let inner = egui::popup::popup_above_or_below_widget(ui, popup_id, &button, side, egui::popup::PopupCloseBehavior::CloseOnClickOutside, |ui| {
            // The pass tells a list that just opened: its search is empty and its field takes the keyboard.
            let pass = ui.ctx().cumulative_pass_nr();
            let last: Option<(u64, Search)> = ui.data(|d| d.get_temp(key));
            let opened = last.as_ref().map_or(true, |(seen, _)| pass > seen + 1);
            let mut search = last.filter(|_| !opened).map(|(_, search)| search).unwrap_or_default();
            ui.set_min_width(width.max(220.0));
            let up = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp));
            let down = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown));
            let enter = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
            let field = ui.add(egui::TextEdit::singleline(&mut search.query).hint_text("Search").desired_width(width.max(220.0) - 8.0));
            if opened {
                field.request_focus();
                // egui takes the keys of a field from its second frame.
                ui.ctx().request_repaint();
            }
            // The arrows walk the rows: egui must not move its focus with them.
            if field.has_focus() {
                ui.memory_mut(|m| m.set_focus_lock_filter(field.id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() }));
            }
            if field.changed() {
                search.cursor = (!search.query.is_empty()).then_some(0);
            }
            search.moved = up || down || field.changed();
            if up || down {
                let from = search.cursor.or(search.chosen);
                let to = match from {
                    Some(at) if down => at + 1,
                    Some(at) => at.saturating_sub(1),
                    None => 0,
                };
                search.cursor = Some(to.min(search.count.saturating_sub(1)));
            }
            search.accept = enter;
            search.arrow = up || down;
            (search.count, search.chosen) = (0, None);
            ui.separator();
            ui.data_mut(|d| d.insert_temp(current(), search));
            // The popup keeps the size of its last frame, which a search made small: the list asks for its full height again.
            let inner = egui::ScrollArea::vertical()
                .max_height(height).min_scrolled_height(height)
                .show(ui, |ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    rows(ui)
                })
                .inner;
            if let Some(search) = ui.data_mut(|d| d.remove_temp::<Search>(current())) {
                ui.data_mut(|d| d.insert_temp(key, (pass, search)));
            }
            if enter {
                ui.memory_mut(|m| m.close_popup());
            }
            // A closed list gives the keys back at once.
            if !ui.memory(|m| m.is_popup_open(popup_id)) {
                field.surrender_focus();
            }
            inner
        });
        egui::InnerResponse { inner, response: button }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn frame(ctx: &egui::Context, events: Vec<egui::Event>, value: &mut usize, seen: &mut (egui::Rect, usize, f32)) {
        let input = egui::RawInput { events, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 600.0))), ..Default::default() };
        let names = ["Route 101", "Route 102", "Petalburg City, a name that is much longer than the closed list"];
        seen.1 = 0;
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                widget::set_page_focus(ctx, true);
                let combo = ComboBox::from_id_salt("names").width(120.0).selected_text(names[*value]).show_ui(ui, |ui| {
                    for (place, name) in names.iter().enumerate() {
                        if widget::menu_value(ui, value, place, *name).rect.is_positive() {
                            seen.1 += 1;
                        }
                    }
                });
                seen.0 = combo.response.rect;
                seen.2 = combo.response.rect.width();
            });
        });
    }

    /// A click opens the list on its search field; typed text keeps the rows that have it, and Enter takes the first one. The
    /// closed list keeps its width.
    #[test]
    fn the_search_keeps_rows_and_enter_takes_one() {
        let ctx = egui::Context::default();
        let (mut value, mut seen) = (0, (egui::Rect::NOTHING, 0, 0.0));
        frame(&ctx, Vec::new(), &mut value, &mut seen);
        let at = seen.0.center();
        let press = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        frame(&ctx, vec![egui::Event::PointerMoved(at), press(true)], &mut value, &mut seen);
        frame(&ctx, vec![press(false)], &mut value, &mut seen);
        frame(&ctx, Vec::new(), &mut value, &mut seen);
        assert_eq!(seen.1, 3, "the open list shows all the rows");
        frame(&ctx, vec![egui::Event::Text("petal".to_string())], &mut value, &mut seen);
        frame(&ctx, Vec::new(), &mut value, &mut seen);
        assert_eq!(seen.1, 1, "one row has the text");
        let enter = egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() };
        frame(&ctx, vec![enter], &mut value, &mut seen);
        frame(&ctx, Vec::new(), &mut value, &mut seen);
        assert_eq!(value, 2);
        assert_eq!(seen.1, 0, "Enter closed the list");
        assert_eq!(seen.2, 120.0, "a long name does not widen the closed list");
    }
}
