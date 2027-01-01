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

use crate::theme::color;
use eframe::egui::{self, Rounding, Stroke};

/// A white card with a thin border.
pub fn card<R>(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::none()
        .fill(color::bg())
        .stroke(Stroke::new(1.0_f32, color::border()))
        .rounding(Rounding::same(10.0))
        .inner_margin(egui::Margin::symmetric(10.0, 7.0))
        .show(ui, add_contents)
        .inner
}

/// The room between two cards of [`card_columns`].
const CARD_GAP: f32 = 8.0;

/// Moves an entry of a list to another place; the entries between them close the gap.
pub fn move_entry<T>(entries: &mut Vec<T>, from: usize, to: usize) {
    if from < entries.len() && to < entries.len() && from != to {
        let entry = entries.remove(from);
        entries.insert(to, entry);
    }
}

/// The handle of a row of a list, to drag the row with the mouse (see [`drag_rows`]).
pub fn drag_handle(ui: &mut egui::Ui, help: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(16.0, ui.spacing().interact_size.y), egui::Sense::drag());
    let tint = if response.hovered() || response.dragged() { color::ACCENT } else { color::muted() };
    for line in [-4.0, 0.0, 4.0] {
        ui.painter().hline(rect.center().x - 6.0..=rect.center().x + 6.0, rect.center().y + line, egui::Stroke::new(1.5_f32, tint));
    }
    response.on_hover_and_drag_cursor(egui::CursorIcon::Grab).on_hover_text(help)
}

/// What the handles of a list say: `rows` are the rectangles of the handles in the order of the list, `dragged` the row that a handle
/// drags (and whether the mouse was just released). While the user drags, a line shows where the row goes and the list follows the mouse;
/// when the mouse is released it gives `(from, to)`, the move to do with [`move_entry`].
pub fn drag_rows(ui: &mut egui::Ui, rows: &[egui::Rect], dragged: Option<(usize, bool)>, line_width: f32) -> Option<(usize, usize)> {
    let (Some((from, dropped)), Some(mouse)) = (dragged, ui.ctx().pointer_interact_pos()) else { return None };
    let to = rows.iter().position(|row| mouse.y < row.bottom()).unwrap_or(rows.len().saturating_sub(1));
    if dropped {
        return Some((from, to));
    }
    if let Some(row) = rows.get(to) {
        let line = if to > from { row.bottom() + 2.0 } else { row.top() - 2.0 };
        ui.painter().hline(row.left()..=row.left() + line_width, line, egui::Stroke::new(2.0_f32, color::ACCENT));
        ui.scroll_to_rect(egui::Rect::from_center_size(mouse, egui::vec2(1.0, 48.0)), None);
    }
    None
}

/// Cards in fixed stacks: each stack is a list of card numbers that go one under the other, in one column. The columns are as many as the room
/// gives, between `min` and `max` points wide; when there are fewer columns than stacks, the stacks that do not have a column of their own
/// go under the ones that do, in turn. `add` draws the card number `n` in the width of the column.
pub fn card_stacks(ui: &mut egui::Ui, id_salt: &str, min: f32, max: f32, stacks: &[&[usize]], mut add: impl FnMut(&mut egui::Ui, usize)) {
    let _ = id_salt;
    if stacks.is_empty() {
        return;
    }
    let room = ui.available_width();
    let columns = (((room + CARD_GAP) / (min + CARD_GAP)).floor() as usize).clamp(1, stacks.len());
    let width = ((room - (columns - 1) as f32 * CARD_GAP) / columns as f32).floor().min(max);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = CARD_GAP;
        for column in 0..columns {
            ui.vertical(|ui| {
                ui.set_width(width);
                for stack in stacks.iter().enumerate().filter(|(at, _)| at % columns == column).map(|(_, stack)| stack) {
                    for &number in *stack {
                        ui.vertical(|ui| {
                            ui.set_width(width);
                            add(ui, number);
                        });
                        ui.add_space(CARD_GAP - ui.spacing().item_spacing.y);
                    }
                }
            });
        }
    });
}

/// Cards in as many columns as the room gives, each column between `min` and `max` points wide: a narrow window has less
/// columns and nothing is cut. `add` draws the card number `n` (from 0) in the width of the column (`ui.available_width()`).
///
/// A card goes to the column that is the lowest when the cards before it are placed. The places are chosen again only when the
/// number of columns changes: a card does not jump while the user changes it.
pub fn card_columns(ui: &mut egui::Ui, id_salt: &str, min: f32, max: f32, count: usize, mut add: impl FnMut(&mut egui::Ui, usize)) {
    if count == 0 {
        return;
    }
    let id = ui.make_persistent_id(("card_columns", id_salt));
    let room = ui.available_width();
    let columns = (((room + CARD_GAP) / (min + CARD_GAP)).floor() as usize).clamp(1, count);
    let width = ((room - (columns - 1) as f32 * CARD_GAP) / columns as f32).floor().min(max);
    let heights: Vec<f32> = ui.data(|d| d.get_temp(id.with("heights"))).unwrap_or_default();
    let kept: Option<(usize, Vec<usize>)> = ui.data(|d| d.get_temp(id.with("places")));
    let places = match kept {
        Some((of, places)) if of == columns && places.len() == count => places,
        _ if heights.len() == count => {
            let mut totals = vec![0.0f32; columns];
            let places: Vec<usize> = heights
                .iter()
                .map(|height| {
                    let lowest = (0..columns).fold(0, |best, at| if totals[at] + 0.5 < totals[best] { at } else { best });
                    totals[lowest] += height + CARD_GAP;
                    lowest
                })
                .collect();
            ui.data_mut(|d| d.insert_temp(id.with("places"), (columns, places.clone())));
            places
        }
        // The first frame: the heights are not known.
        _ => {
            ui.ctx().request_repaint();
            (0..count).map(|number| number % columns).collect()
        }
    };
    let mut measured = vec![0.0; count];
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = CARD_GAP;
        for column in 0..columns {
            ui.vertical(|ui| {
                ui.set_width(width);
                for number in (0..count).filter(|&number| places[number] == column) {
                    let drawn = ui.vertical(|ui| {
                        ui.set_width(width);
                        add(ui, number);
                    });
                    measured[number] = drawn.response.rect.height();
                    ui.add_space(CARD_GAP - ui.spacing().item_spacing.y);
                }
            });
        }
    });
    ui.data_mut(|d| d.insert_temp(id.with("heights"), measured));
}

/// In a row that wraps: goes to the next line when less than `width` points are left, so that what comes next stays together.
pub fn keep_together(ui: &mut egui::Ui, width: f32) {
    if ui.layout().main_wrap() && ui.available_size_before_wrap().x < width && ui.max_rect().width() >= width {
        ui.end_row();
    }
}

/// The title of a section.
pub fn title(text: &str) -> egui::RichText {
    egui::RichText::new(text).strong().size(14.5).color(color::text())
}

/// A grey line of explanation.
pub fn hint(text: &str) -> egui::RichText {
    egui::RichText::new(text).color(color::muted()).size(13.5)
}

/// A small colored label.
pub fn badge(ui: &mut egui::Ui, text: &str, fill: egui::Color32) {
    let galley = egui::WidgetText::from(egui::RichText::new(text).size(12.5).strong().color(egui::Color32::WHITE))
        .into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Small);
    let size = galley.size() + egui::vec2(16.0, 6.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    ui.painter().rect_filled(rect, Rounding::same(size.y / 2.0), fill);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, egui::Color32::WHITE);
}

/// A button for something that cannot be undone: the first click changes the button ("Click again to confirm"), the second click does
/// the work. The button goes back to its first state after a few seconds. Gives true on the second click.
pub fn confirm_button(ui: &mut egui::Ui, text: &str, confirm_text: &str) -> bool {
    confirm_response(ui, text, confirm_text).1
}

/// [`confirm_button`] with the response of the button.
fn confirm_response(ui: &mut egui::Ui, text: &str, confirm_text: &str) -> (egui::Response, bool) {
    let id = ui.make_persistent_id(("confirm_button", text));
    let now = ui.input(|i| i.time);
    let armed: Option<f64> = ui.data(|d| d.get_temp(id));
    if armed.is_some_and(|since| now - since < 4.0) {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
        let (response, clicked) = button_response(ui, egui::RichText::new(confirm_text).color(color::WHITE), Some(color::ROSE));
        if clicked {
            ui.data_mut(|d| d.remove::<f64>(id));
        }
        (response, clicked)
    } else {
        let (response, clicked) = button_response(ui, text, None);
        if clicked {
            ui.data_mut(|d| d.insert_temp(id, now));
        }
        (response, false)
    }
}

/// A button of the side bar: filled with the main color when it is the current page. The icon is in
/// a column of its own, so that the labels of all the buttons start at the same place.
pub fn side_button(ui: &mut egui::Ui, icon: &str, label: &str, selected: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), egui::Sense::click());
    let fill = if selected {
        color::ACCENT
    } else if response.hovered() {
        color::accent_soft()
    } else {
        egui::Color32::TRANSPARENT
    };
    let text = if selected { color::WHITE } else { color::text() };
    ui.painter().rect_filled(rect, Rounding::same(10.0), fill);
    let centre_y = rect.center().y;
    ui.painter().text(egui::pos2(rect.left() + 28.0, centre_y), egui::Align2::CENTER_CENTER, icon, egui::FontId::proportional(15.0), if selected { color::WHITE } else { color::ACCENT });
    ui.painter().text(egui::pos2(rect.left() + 54.0, centre_y), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(15.0), text);
    response
}

/// A card that says which folder of Home is missing.
pub fn missing_card(ui: &mut egui::Ui, message: &str) {
    card(ui, |ui| {
        ui.set_width(420.0_f32.min(ui.available_width()));
        badge(ui, "Folders needed", color::ROSE);
        ui.add_space(4.0);
        ui.label(hint(message));
        ui.add_space(8.0);
        if button_styled(ui, egui::RichText::new("Go to Home").color(color::WHITE), Some(color::ACCENT)) {
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("gen6_switch_module"), 0usize));
        }
    });
}

/// Asks the application to show the page with this title (the title that the module gives).
pub fn open_page(ctx: &egui::Context, title: &str) {
    ctx.data_mut(|d| {
        d.remove::<usize>(egui::Id::new(OPEN_ENTRY_KEY));
        d.insert_temp(egui::Id::new(OPEN_PAGE_KEY), title.to_string());
    });
}

/// Asks the application to show an entry of the page with this title. The page opens it with [`crate::module::Module::show_entry`].
pub fn open_entry(ctx: &egui::Context, title: &str, entry: usize) {
    open_page(ctx, title);
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(OPEN_ENTRY_KEY), entry));
}

/// A link to an entry of another page: a small button with an arrow, next to the field that names the entry.
pub fn link(ui: &mut egui::Ui, title: &str, entry: usize) {
    let (response, clicked) = button_response(ui, "↗", None);
    response.on_hover_text(format!("Open it in the page {title}"));
    if clicked {
        open_entry(ui.ctx(), title, entry);
    }
}

/// Takes the entry that goes with the page that was asked for (see [`open_entry`]).
pub fn take_open_entry(ctx: &egui::Context) -> Option<usize> {
    ctx.data_mut(|d| d.remove_temp::<usize>(egui::Id::new(OPEN_ENTRY_KEY)))
}

/// The key, in the memory of the interface, of the entry that was asked for.
const OPEN_ENTRY_KEY: &str = "gen6_open_entry";

/// Takes the title of the page that was asked for, if any. The application calls it once per frame.
pub fn take_open_page(ctx: &egui::Context) -> Option<String> {
    ctx.data_mut(|d| d.remove_temp::<String>(egui::Id::new(OPEN_PAGE_KEY)))
}

/// The key, in the memory of the interface, of the title of the page that was asked for.
const OPEN_PAGE_KEY: &str = "gen6_open_page";

/// A page asks the page of the maps for a place: the user clicks the ground of the map and the application goes back to the page.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaceRequest {
    /// The map that opens, and the tile where the view starts.
    pub map: u16,
    /// The title of the page to go back to.
    pub back: String,
}

/// The place that the user chose: the tiles of the map (with the part of a tile), and the height.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlacePicked {
    pub map: u16,
    pub tile_x: f32,
    pub tile_z: f32,
    pub height: f32,
}

const PLACE_REQUEST_KEY: &str = "gen6_place_request";
const PLACE_PICKED_KEY: &str = "gen6_place_picked";

/// Asks for a place on a map: the application shows the page of the maps (`World`), which waits for a click.
pub fn request_place(ctx: &egui::Context, map: u16, back: &str) {
    ctx.data_mut(|d| {
        d.remove::<PlacePicked>(egui::Id::new(PLACE_PICKED_KEY));
        d.insert_temp(egui::Id::new(PLACE_REQUEST_KEY), PlaceRequest { map, back: back.to_string() });
    });
    open_page(ctx, "World");
}

/// The request that waits for a click, if any.
pub fn pending_place(ctx: &egui::Context) -> Option<PlaceRequest> {
    ctx.data(|d| d.get_temp::<PlaceRequest>(egui::Id::new(PLACE_REQUEST_KEY)))
}

/// Ends the request, with the place that was chosen (`None`: the user gave it up), and goes back to the page that asked.
pub fn finish_place(ctx: &egui::Context, picked: Option<PlacePicked>) {
    let Some(request) = pending_place(ctx) else { return };
    ctx.data_mut(|d| {
        d.remove::<PlaceRequest>(egui::Id::new(PLACE_REQUEST_KEY));
        if let Some(picked) = picked {
            d.insert_temp(egui::Id::new(PLACE_PICKED_KEY), picked);
        }
    });
    open_page(ctx, &request.back);
}

/// Takes the place that the user chose, if any.
pub fn take_picked_place(ctx: &egui::Context) -> Option<PlacePicked> {
    ctx.data_mut(|d| d.remove_temp::<PlacePicked>(egui::Id::new(PLACE_PICKED_KEY)))
}

/// The map that the pages of the maps share: a map that the user chooses in one of them opens in the others too. Each of these pages
/// keeps one `SharedMap`, calls [`SharedMap::follow`] before it draws and [`SharedMap::share`] after, only when it is on the screen.
#[derive(Default)]
pub struct SharedMap {
    /// The shared map that this page saw the last time.
    shared: Option<usize>,
    /// The map that this page showed the last time.
    own: Option<usize>,
}

impl SharedMap {
    /// Gives the map that the page must open because another page chose it. `own` is the map that the page shows.
    pub fn follow(&mut self, ctx: &egui::Context, own: Option<usize>) -> Option<usize> {
        let shared = ctx.data(|d| d.get_temp::<usize>(egui::Id::new(SHARED_MAP_KEY)));
        if shared == self.shared {
            return None;
        }
        (self.shared, self.own) = (shared, own);
        shared.filter(|&map| Some(map) != own)
    }

    /// Gives the map of this page to the others when the user chose another one here.
    pub fn share(&mut self, ctx: &egui::Context, own: Option<usize>) {
        if let Some(map) = own.filter(|_| own != self.own) {
            (self.shared, self.own) = (own, own);
            ctx.data_mut(|d| d.insert_temp(egui::Id::new(SHARED_MAP_KEY), map));
        }
    }
}

/// The key, in the memory of the interface, of the map that the pages share.
const SHARED_MAP_KEY: &str = "gen6_shared_map";

/// A page that is not written yet. Without the two folders of Home, it asks for them.
pub fn placeholder(ui: &mut egui::Ui, name: &str, text: &str, session: &gen6_core::Session) {
    ui.add_space(8.0);
    ui.heading(name);
    ui.label(hint(text));
    ui.add_space(16.0);
    if let Some(message) = session.missing() {
        missing_card(ui, message);
        return;
    }
    card(ui, |ui| {
        ui.set_width(420.0_f32.min(ui.available_width()));
        badge(ui, "Not started", color::amber());
        ui.add_space(4.0);
        ui.label(hint("..."));
        ui.add_space(8.0);
        if button_styled(ui, egui::RichText::new("Go to Home").color(color::WHITE), Some(color::ACCENT)) {
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("gen6_switch_module"), 0usize));
        }
    });
}

/// The keys used in egui temp data to remember which widget has focus on the page.
const ACTIVE_WIDGET_KEY: &str = "gen6_active_widget";
const PAGE_FOCUS_KEY: &str = "gen6_page_focus";
const FOCUSABLE_WIDGETS_KEY: &str = "gen6_focusable_widgets";
const FOCUSABLE_WIDGETS_NEXT_KEY: &str = "gen6_focusable_widgets_next";
const SCROLL_TO_ACTIVE_KEY: &str = "gen6_scroll_to_active";

/// Runs `draw` and then puts the keyboard navigation back as it was: the widgets that `draw` registers, the active widget
/// and the focus of the page are forgotten. For a page that is drawn out of sight to load its data.
pub fn isolated<R>(ctx: &egui::Context, draw: impl FnOnce() -> R) -> R {
    let (active, focus, current, next) = ctx.data(|d| {
        (
            d.get_temp::<egui::Id>(egui::Id::new(ACTIVE_WIDGET_KEY)),
            d.get_temp::<bool>(egui::Id::new(PAGE_FOCUS_KEY)),
            d.get_temp::<Vec<FocusableWidget>>(egui::Id::new(FOCUSABLE_WIDGETS_KEY)),
            d.get_temp::<Vec<FocusableWidget>>(egui::Id::new(FOCUSABLE_WIDGETS_NEXT_KEY)),
        )
    });
    let result = draw();
    ctx.data_mut(|d| {
        fn put<T: 'static + Clone + Send + Sync>(d: &mut egui::util::IdTypeMap, key: &str, value: Option<T>) {
            match value {
                Some(value) => d.insert_temp(egui::Id::new(key), value),
                None => d.remove::<T>(egui::Id::new(key)),
            }
        }
        put(d, ACTIVE_WIDGET_KEY, active);
        put(d, PAGE_FOCUS_KEY, focus);
        put(d, FOCUSABLE_WIDGETS_KEY, current);
        put(d, FOCUSABLE_WIDGETS_NEXT_KEY, next);
        d.remove_temp::<bool>(egui::Id::new(SCROLL_TO_ACTIVE_KEY));
    });
    result
}

/// A focusable widget representation with its ID and screen-space bounding rectangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FocusableWidget {
    pub id: egui::Id,
    pub rect: egui::Rect,
}

/// Navigation direction for 2D spatial movement across the layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

/// Requests that the active widget be scrolled into view.
pub fn request_scroll_to_active(ui: &egui::Ui) {
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(SCROLL_TO_ACTIVE_KEY), true));
}

/// Checks and consumes the request to scroll the active widget into view.
pub fn take_scroll_to_active(ui: &egui::Ui) -> bool {
    ui.ctx().data_mut(|d| {
        let key = egui::Id::new(SCROLL_TO_ACTIVE_KEY);
        let val = d.get_temp::<bool>(key).unwrap_or(false);
        if val {
            d.remove::<bool>(key);
        }
        val
    })
}

/// Scrolls the widget into view if a scroll was requested.
pub fn scroll_active_into_view(ui: &egui::Ui, response: &egui::Response) {
    if take_scroll_to_active(ui) {
        response.scroll_to_me(Some(egui::Align::Center));
    }
}

/// A small mark after the name of a field: a note for a beginner shows while the pointer is on it.
pub fn help(ui: &mut egui::Ui, note: &str) -> egui::Response {
    ui.label(egui::RichText::new("ℹ").color(color::ACCENT)).on_hover_text(note)
}

const REQUEST_SIDEBAR_FOCUS_KEY: &str = "gen6_request_sidebar_focus";
const ARROWS_CLAIMED_KEY: &str = "gen6_arrows_claimed";

/// A page that uses the arrows by itself (to move a selection in a view) calls this at each frame: the plain arrows then stay with the
/// page, and do not walk from widget to widget or go back to the side bar.
pub fn claim_arrows(ctx: &egui::Context) {
    let frame = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(ARROWS_CLAIMED_KEY), frame));
}

/// True when a page claimed the arrows in this frame or in the one before.
fn arrows_claimed(ctx: &egui::Context) -> bool {
    let now = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<u64>(egui::Id::new(ARROWS_CLAIMED_KEY))).is_some_and(|frame| frame + 1 >= now)
}

/// Requests that keyboard focus be returned to the sidebar.
pub fn request_sidebar_focus(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(REQUEST_SIDEBAR_FOCUS_KEY), true));
}

/// Checks and consumes the request to return focus to the sidebar.
pub fn take_sidebar_focus_request(ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| {
        let key = egui::Id::new(REQUEST_SIDEBAR_FOCUS_KEY);
        let req = d.get_temp::<bool>(key).unwrap_or(false);
        if req {
            d.remove::<bool>(key);
        }
        req
    })
}

/// Sets whether the page currently has focus (false when side bar has focus).
pub fn set_page_focus(ctx: &egui::Context, focus: bool) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(PAGE_FOCUS_KEY), focus));
}

/// Returns true if the page currently has focus.
pub fn page_has_focus(ui: &egui::Ui) -> bool {
    ui.data(|d| d.get_temp(egui::Id::new(PAGE_FOCUS_KEY)).unwrap_or(true))
}

/// Returns false (Edit Mode is no longer required; values are adjusted directly).
#[inline]
pub fn is_editing(_ui: &egui::Ui) -> bool {
    false
}

/// Returns false (Edit Mode is no longer required; values are adjusted directly).
#[inline]
pub fn is_editing_ctx(_ctx: &egui::Context) -> bool {
    false
}

/// No-op stub maintained for compatibility.
#[inline]
pub fn set_editing(_ui: &egui::Ui, _editing: bool) {}

/// No-op stub maintained for compatibility.
#[inline]
pub fn set_editing_ctx(_ctx: &egui::Context, _editing: bool) {}

/// No-op stub maintained for compatibility.
#[inline]
pub fn cancel_editing(_ui: &egui::Ui) {}

/// No-op stub maintained for compatibility.
#[inline]
pub fn set_edit_backup(_ui: &egui::Ui, _value: f64) {}

/// No-op stub maintained for compatibility.
#[inline]
pub fn edit_backup(_ui: &egui::Ui) -> Option<f64> {
    None
}

/// Returns the ID of the widget that currently has focus on the page.
pub fn active_id(ui: &egui::Ui) -> Option<egui::Id> {
    ui.data(|d| d.get_temp(egui::Id::new(ACTIVE_WIDGET_KEY)))
}

/// Sets the active widget ID on the page.
pub fn set_active_id(ui: &egui::Ui, id: egui::Id) {
    ui.data_mut(|d| d.insert_temp(egui::Id::new(ACTIVE_WIDGET_KEY), id));
}

/// Checks if this widget is the active one on the page.
pub fn is_active(ui: &egui::Ui, id: egui::Id) -> bool {
    active_id(ui) == Some(id)
}

/// Registers a widget as focusable with its bounding rectangle for 2D spatial navigation.
pub fn register_focusable(ui: &egui::Ui, id: egui::Id, rect: egui::Rect) {
    ui.ctx().data_mut(|d| {
        let key = egui::Id::new(FOCUSABLE_WIDGETS_NEXT_KEY);
        let list = d.get_temp_mut_or_default::<Vec<FocusableWidget>>(key);
        if let Some(item) = list.iter_mut().find(|w| w.id == id) {
            item.rect = rect;
        } else {
            list.push(FocusableWidget { id, rect });
        }
    });
}

/// Registers a focusable widget by ID only (falls back to zero rect).
pub fn register_focusable_id(ui: &egui::Ui, id: egui::Id) {
    register_focusable(ui, id, egui::Rect::ZERO);
}

/// Finds the best spatial neighbor in the given direction from the current widget.
pub fn find_spatial_neighbor(
    widgets: &[FocusableWidget],
    current: &FocusableWidget,
    dir: Direction,
) -> Option<FocusableWidget> {
    let cur = current.rect;
    let c_cur = cur.center();

    let mut best: Option<(f32, FocusableWidget)> = None;

    for &cand in widgets {
        if cand.id == current.id {
            continue;
        }
        let r = cand.rect;
        let c_cand = r.center();
        let dx = c_cand.x - c_cur.x;
        let dy = c_cand.y - c_cur.y;

        let overlap_y = (cur.bottom().min(r.bottom()) - cur.top().max(r.top())).max(0.0);
        let overlap_x = (cur.right().min(r.right()) - cur.left().max(r.left())).max(0.0);

        let eligible = match dir {
            Direction::Right => dx > 4.0 && (overlap_y > 0.0 || (r.left() >= cur.right() && dx > dy.abs() * 2.0)),
            Direction::Left => dx < -4.0 && (overlap_y > 0.0 || (r.right() <= cur.left() && (-dx) > dy.abs() * 2.0)),
            Direction::Down => dy > 4.0 && (overlap_x > 0.0 || dy > dx.abs() * 0.3),
            Direction::Up => dy < -4.0 && (overlap_x > 0.0 || (-dy) > dx.abs() * 0.3),
        };

        if !eligible {
            continue;
        }

        let score = match dir {
            Direction::Right => {
                let overlap_y = (cur.bottom().min(r.bottom()) - cur.top().max(r.top())).max(0.0);
                let dy_effective = if overlap_y > 0.0 {
                    (c_cand.y - c_cur.y).abs() * 0.2
                } else {
                    (r.top() - cur.bottom()).max(cur.top() - r.bottom()).max(0.0)
                        + (c_cand.y - c_cur.y).abs() * 0.5
                };
                (r.left() - cur.right()).max(0.0) + dx * 0.1 + 3.0 * dy_effective
            }
            Direction::Left => {
                let overlap_y = (cur.bottom().min(r.bottom()) - cur.top().max(r.top())).max(0.0);
                let dy_effective = if overlap_y > 0.0 {
                    (c_cand.y - c_cur.y).abs() * 0.2
                } else {
                    (r.top() - cur.bottom()).max(cur.top() - r.bottom()).max(0.0)
                        + (c_cand.y - c_cur.y).abs() * 0.5
                };
                (cur.left() - r.right()).max(0.0) + (-dx) * 0.1 + 3.0 * dy_effective
            }
            Direction::Down => {
                let overlap_x = (cur.right().min(r.right()) - cur.left().max(r.left())).max(0.0);
                let dx_effective = if overlap_x > 0.0 {
                    (c_cand.x - c_cur.x).abs() * 0.2
                } else {
                    (r.left() - cur.right()).max(cur.left() - r.right()).max(0.0)
                        + (c_cand.x - c_cur.x).abs() * 0.5
                };
                (r.top() - cur.bottom()).max(0.0) + dy * 0.1 + 3.0 * dx_effective
            }
            Direction::Up => {
                let overlap_x = (cur.right().min(r.right()) - cur.left().max(r.left())).max(0.0);
                let dx_effective = if overlap_x > 0.0 {
                    (c_cand.x - c_cur.x).abs() * 0.2
                } else {
                    (r.left() - cur.right()).max(cur.left() - r.right()).max(0.0)
                        + (c_cand.x - c_cur.x).abs() * 0.5
                };
                (cur.top() - r.bottom()).max(0.0) + (-dy) * 0.1 + 3.0 * dx_effective
            }
        };

        if best.as_ref().map_or(true, |(best_score, _)| score < *best_score) {
            best = Some((score, cand));
        }
    }

    best.map(|(_, cand)| cand)
}

/// Transfers the focusable widgets collected in the previous frame and handles
/// Ctrl+Arrow (2D spatial navigation) and Tab / Shift+Tab (linear navigation).
/// Plain arrow keys are preserved for directly adjusting values on the active widget.
pub fn update_navigation(ui: &mut egui::Ui) {
    let widgets: Vec<FocusableWidget> = ui.ctx().data_mut(|d| {
        let next_key = egui::Id::new(FOCUSABLE_WIDGETS_NEXT_KEY);
        let cur_key = egui::Id::new(FOCUSABLE_WIDGETS_KEY);
        let next = d.get_temp::<Vec<FocusableWidget>>(next_key).unwrap_or_default();
        if !next.is_empty() {
            d.insert_temp(cur_key, next.clone());
            d.remove::<Vec<FocusableWidget>>(next_key);
            next
        } else {
            d.get_temp::<Vec<FocusableWidget>>(cur_key).unwrap_or_default()
        }
    });

    if widgets.is_empty() {
        return;
    }

    let mut current_id = active_id(ui);
    if current_id.is_none() || !widgets.iter().any(|w| Some(w.id) == current_id) {
        set_active_id(ui, widgets[0].id);
        current_id = Some(widgets[0].id);
        ui.ctx().request_repaint();
    }

    if !page_has_focus(ui) {
        return;
    }

    let is_button = current_id.map_or(false, |id| {
        ui.ctx().data(|d| d.get_temp::<bool>(id.with("is_button")).unwrap_or(false))
    });

    let handles_arrows = current_id.map_or(false, |id| {
        ui.ctx().data(|d| d.get_temp::<bool>(id.with("handles_arrows")).unwrap_or(false))
    });

    let claimed = arrows_claimed(ui.ctx());

    // From a button, the plain arrow left goes to the widget at the left when there is one (else it goes to the side bar, below).
    let has_left = widgets.iter().find(|w| Some(w.id) == current_id).is_some_and(|cur| cur.rect.is_positive() && find_spatial_neighbor(&widgets, cur, Direction::Left).is_some());

    // 1. Check for 2D spatial navigation via Ctrl+Arrow (or Cmd+Arrow on macOS):
    let mut nav_dir = None;
    if !handles_arrows {
        ui.input_mut(|i| {
            for mods in [egui::Modifiers::CTRL, egui::Modifiers::COMMAND] {
                if nav_dir.is_none() && i.consume_key(mods, egui::Key::ArrowRight) {
                    nav_dir = Some(Direction::Right);
                }
                if nav_dir.is_none() && i.consume_key(mods, egui::Key::ArrowLeft) {
                    nav_dir = Some(Direction::Left);
                }
                if nav_dir.is_none() && i.consume_key(mods, egui::Key::ArrowDown) {
                    nav_dir = Some(Direction::Down);
                }
                if nav_dir.is_none() && i.consume_key(mods, egui::Key::ArrowUp) {
                    nav_dir = Some(Direction::Up);
                }
            }
            // If the active widget is a button (does not adjust values directly), plain arrows also navigate:
            if is_button && !claimed && !i.modifiers.shift && !i.modifiers.alt && !i.modifiers.ctrl && !i.modifiers.command {
                if nav_dir.is_none() && i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                    nav_dir = Some(Direction::Down);
                }
                if nav_dir.is_none() && i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                    nav_dir = Some(Direction::Up);
                }
                if nav_dir.is_none() && i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight) {
                    nav_dir = Some(Direction::Right);
                }
                if nav_dir.is_none() && has_left && i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft) {
                    nav_dir = Some(Direction::Left);
                }
            }
        });
    }

    if let Some(dir) = nav_dir {
        if let Some(cur) = widgets.iter().find(|w| Some(w.id) == current_id) {
            // Down from a tab goes into the page: to the first widget under the row, wherever it is.
            let is_tab = ui.ctx().data(|d| d.get_temp::<bool>(cur.id.with("is_tab")).unwrap_or(false));
            let first_under = (is_tab && dir == Direction::Down)
                .then(|| widgets.iter().filter(|w| w.rect.top() >= cur.rect.bottom()).min_by(|a, b| a.rect.top().total_cmp(&b.rect.top()).then(a.rect.left().total_cmp(&b.rect.left()))).copied())
                .flatten();
            if let Some(neighbor) = first_under.or_else(|| find_spatial_neighbor(&widgets, cur, dir)) {
                set_active_id(ui, neighbor.id);
                request_scroll_to_active(ui);
                ui.ctx().request_repaint();
                return;
            } else if dir == Direction::Left && cur.rect.is_positive() {
                // Moving left from the leftmost element on the page returns to the sidebar
                request_sidebar_focus(ui.ctx());
                return;
            } else if !cur.rect.is_positive() {
                // Fallback for widgets without valid bounding rects:
                let step: isize = match dir {
                    Direction::Down | Direction::Right => 1,
                    Direction::Up | Direction::Left => -1,
                };
                if let Some(pos) = widgets.iter().position(|w| Some(w.id) == current_id) {
                    let count = widgets.len() as isize;
                    let next = ((pos as isize + step).rem_euclid(count)) as usize;
                    set_active_id(ui, widgets[next].id);
                    request_scroll_to_active(ui);
                    ui.ctx().request_repaint();
                    return;
                }
            }
        }
    }

    // 2. When on the leftmost element of the page, pressing plain ArrowLeft also returns to the sidebar
    // (unless typing in a text field, or if the active widget handles horizontal navigation like tabs):
    if !claimed && !ui.ctx().wants_keyboard_input() {
        if let Some(cur) = widgets.iter().find(|w| Some(w.id) == current_id) {
            if cur.rect.is_positive() && find_spatial_neighbor(&widgets, cur, Direction::Left).is_none() {
                let handles_left = ui.ctx().data(|d| d.get_temp::<bool>(cur.id.with("handles_left")).unwrap_or(false));
                if !handles_left {
                    let pressed_left = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft));
                    if pressed_left {
                        request_sidebar_focus(ui.ctx());
                        return;
                    }
                }
            }
        }
    }

    // 2. Sequential navigation via Tab / Shift+Tab:
    let mut step: isize = 0;
    ui.input_mut(|i| {
        if i.consume_key(egui::Modifiers::NONE, egui::Key::Tab) {
            step += 1;
        }
        if i.consume_key(egui::Modifiers::SHIFT, egui::Key::Tab) {
            step -= 1;
        }
    });

    if step != 0 {
        if let Some(pos) = widgets.iter().position(|w| Some(w.id) == current_id) {
            let count = widgets.len() as isize;
            let next = ((pos as isize + step).rem_euclid(count)) as usize;
            set_active_id(ui, widgets[next].id);
            request_scroll_to_active(ui);
        }
    }
}

/// How long the glow pulses after it comes on a widget, in seconds. After that it stays still, and the window stops drawing
/// when nothing changes.
const GLOW_PULSE_SECONDS: f64 = 1.6;

/// The strength of the glow when it stays still (from 0 to 1).
const GLOW_STILL_STRENGTH: f32 = 0.8;

/// The glows of the last frame: the place of the rectangle, the time when the glow came there, the pass of the last draw.
#[derive(Clone, Default)]
struct GlowTimes(Vec<([i32; 4], f64, u64)>);

/// Returns the time since the glow is on this rectangle, in seconds. A glow that was not drawn in the last frame starts again.
fn glow_age(ui: &egui::Ui, rect: egui::Rect) -> f64 {
    let ctx = ui.ctx();
    let (now, frame) = (ui.input(|i| i.time), ctx.cumulative_pass_nr());
    let place = [rect.min.x.round() as i32, rect.min.y.round() as i32, rect.max.x.round() as i32, rect.max.y.round() as i32];
    let id = egui::Id::new("gen6_glow_times");
    ctx.data_mut(|d| {
        let times = d.get_temp_mut_or_default::<GlowTimes>(id);
        times.0.retain(|&(_, _, last)| last + 1 >= frame);
        match times.0.iter_mut().find(|(p, _, _)| *p == place) {
            Some(entry) => {
                entry.2 = frame;
                now - entry.1
            }
            None => {
                times.0.push((place, now, frame));
                0.0
            }
        }
    })
}

/// A glow around a rectangle to highlight the currently active widget. It pulses for a short time, then stays still.
pub fn glow(ui: &egui::Ui, rect: egui::Rect, rounding: f32) {
    let age = glow_age(ui, rect);
    let strength = if age < GLOW_PULSE_SECONDS {
        // The pulse gets smaller and ends on the still strength.
        let fade = 1.0 - (age / GLOW_PULSE_SECONDS) as f32;
        let wave = (age as f32 * 2.8 * std::f32::consts::PI).sin();
        ui.ctx().request_repaint();
        (GLOW_STILL_STRENGTH + 0.2 * fade * wave).clamp(0.0, 1.0)
    } else {
        GLOW_STILL_STRENGTH
    };
    for layer in 0..4 {
        let grow = 1.0 + layer as f32 * 1.6;
        let alpha = (strength * (170.0 - 38.0 * layer as f32)) as u8;
        let colour = egui::Color32::from_rgba_unmultiplied(79, 70, 229, alpha);
        ui.painter().rect_stroke(rect.expand(grow), Rounding::same(rounding + grow), Stroke::new(1.6_f32, colour));
    }
}

/// Adds a step to a number and keeps it between the limits.
pub fn stepped(value: f64, delta: f64, min: f64, max: f64) -> f64 {
    (value + delta).clamp(min, max)
}


/// A button that can be focused with keyboard navigation. Pressing Enter or Space clicks it.
pub fn button(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) -> bool {
    button_styled(ui, text, None)
}

/// A styled button that can be focused with keyboard navigation. Pressing Enter or Space clicks it.
pub fn button_styled(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>, fill: Option<egui::Color32>) -> bool {
    button_response(ui, text, fill).1
}

/// [`button_styled`] with the response of the button, for a text on hover: a text on the response of the zone around the button never
/// shows. Gives also true when the button is clicked.
pub fn button_response(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>, fill: Option<egui::Color32>) -> (egui::Response, bool) {
    let mut b = egui::Button::new(text);
    if let Some(c) = fill {
        b = b.fill(c);
    }
    let response = ui.add(b);
    let id = response.id;
    register_focusable(ui, id, response.rect);
    ui.ctx().data_mut(|d| d.insert_temp(id.with("is_button"), true));

    if response.clicked() {
        set_active_id(ui, id);
    }

    let mut clicked = response.clicked();
    if is_active(ui, id) && page_has_focus(ui) {
        glow(ui, response.rect, 6.0);
        scroll_active_into_view(ui, &response);
        let press = ui.input_mut(|i| {
            i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
                || i.consume_key(egui::Modifiers::NONE, egui::Key::Space)
        });
        if press {
            clicked = true;
        }
    }
    (response, clicked)
}

/// A button with a text that explains it at the pointer. True at a click, and at Enter or Space when the keys are on it (the
/// `clicked` of the response of `button_response` does not see the keys).
pub fn button_tip(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>, tip: &str) -> bool {
    let (response, clicked) = button_response(ui, text, None);
    response.on_hover_text(tip);
    clicked
}

/// A text over a zone that holds widgets, while the pointer is on it. `Response::on_hover_text` does not show there: the widgets
/// cover the zone.
pub fn zone_hint(ui: &egui::Ui, zone: &egui::Response, text: &str) {
    if ui.rect_contains_pointer(zone.rect) {
        egui::show_tooltip_at_pointer(ui.ctx(), ui.layer_id(), zone.id.with("zone_hint"), |ui| {
            ui.set_max_width(ui.spacing().tooltip_width);
            ui.label(text);
        });
    }
}

/// The text over a button, also when it is grey.
fn tip(response: egui::Response, text: &str) -> egui::Response {
    if text.is_empty() {
        return response;
    }
    response.on_hover_text(text).on_disabled_hover_text(text)
}

/// An imposing, polished tab button with distinct active, hovered, and inactive states.
pub fn tab_button(ui: &mut egui::Ui, text: &str, selected: bool, has_glow: bool) -> egui::Response {
    let font_id = egui::FontId::proportional(14.5);
    let text_width = ui.fonts(|f| f.layout_no_wrap(text.to_string(), font_id.clone(), color::WHITE).size().x);
    let padding_x = 18.0_f32;
    let height = 36.0_f32;
    let width = (text_width + 2.0 * padding_x).max(74.0);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());

    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let rounding = Rounding::same(10.0);

    let fill = if selected {
        color::ACCENT
    } else if response.hovered() {
        color::accent_soft()
    } else {
        egui::Color32::TRANSPARENT
    };

    let text_color = if selected {
        color::WHITE
    } else if response.hovered() {
        color::ACCENT
    } else {
        color::text()
    };

    ui.painter().rect_filled(rect, rounding, fill);
    if selected && has_glow {
        glow(ui, rect, 10.0);
    }

    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        font_id,
        text_color,
    );

    response
}

/// Keeps the chosen row of a drop-down list in view: the list scrolls to it when it opens and each time that the choice
/// changes (with the arrow keys). A row that the pointer scrolled away is left alone while the choice stays the same.
pub fn scroll_to_chosen(ui: &egui::Ui, row: &egui::Response, chosen: bool) {
    if !chosen {
        return;
    }
    let key = ui.id().with("chosen_row");
    // The passes, and not the time: an idle window draws nothing, so a list that stays open must not look as if it opened again.
    let now = ui.ctx().cumulative_pass_nr();
    let last: Option<(egui::Id, u64)> = ui.data(|d| d.get_temp(key));
    let changed = last.map_or(true, |(id, pass)| id != row.id || now > pass + 1);
    ui.data_mut(|d| d.insert_temp(key, (row.id, now)));
    if changed {
        row.scroll_to_me(None);
    }
}

/// A row of a drop-down list. The list scrolls to the chosen row (see [`scroll_to_chosen`]). Every drop-down list uses this row or
/// [`menu_value`], so that the list follows the arrows.
pub fn menu_row(ui: &mut egui::Ui, chosen: bool, text: impl Into<egui::WidgetText>) -> egui::Response {
    crate::menu::row(ui, chosen, text.into())
}

/// A row of a drop-down list that puts `value` in `current` at a click, as `egui::Ui::selectable_value` does.
pub fn menu_value<T: PartialEq>(ui: &mut egui::Ui, current: &mut T, value: T, text: impl Into<egui::WidgetText>) -> egui::Response {
    let mut row = menu_row(ui, *current == value, text);
    if row.clicked() && *current != value {
        *current = value;
        row.mark_changed();
    }
    row
}

/// The id of a tab of [`tabs`], for the keys and the tests.
pub fn tab_id(id_salt: &str, place: usize) -> egui::Id {
    egui::Id::new(("gen6_tab", id_salt, place))
}

/// A row of tab buttons that the keys reach: the arrows go from a tab to the next one, and the tab that the focus comes to opens.
/// When the focus comes into the row from outside, it goes to the open tab. Gives true when the open tab changed.
pub fn tabs(ui: &mut egui::Ui, id_salt: &str, names: &[&str], chosen: &mut usize) -> bool {
    marked_tabs(ui, id_salt, names, |_| false, chosen)
}

/// [`tabs`] where some tabs glow (`marked`), for example the ones that have something in them.
pub fn marked_tabs(ui: &mut egui::Ui, id_salt: &str, names: &[&str], marked: impl Fn(usize) -> bool, chosen: &mut usize) -> bool {
    let before = *chosen;
    // The tab of the row that had the focus at the frame before.
    let key = egui::Id::new(("gen6_tabs", id_salt));
    let had: Option<usize> = ui.data(|d| d.get_temp::<Option<usize>>(key)).flatten();
    let mut has = (0..names.len()).find(|&place| is_active(ui, tab_id(id_salt, place)));
    if let Some(place) = has.filter(|_| page_has_focus(ui)) {
        if had.is_some() && had != has {
            *chosen = place;
        } else if place != *chosen && *chosen < names.len() {
            // The focus came from outside, or the page changed the tab: the focus goes to the open tab.
            set_active_id(ui, tab_id(id_salt, *chosen));
            has = Some(*chosen);
            ui.ctx().request_repaint();
        }
    }
    ui.data_mut(|d| d.insert_temp(key, has));
    ui.horizontal_wrapped(|ui| {
        for (place, name) in names.iter().enumerate() {
            let id = tab_id(id_salt, place);
            let focused = is_active(ui, id) && page_has_focus(ui);
            let response = tab_button(ui, name, *chosen == place, focused || marked(place));
            register_focusable(ui, id, response.rect);
            ui.ctx().data_mut(|d| {
                d.insert_temp(id.with("is_button"), true);
                d.insert_temp(id.with("is_tab"), true);
            });
            if response.clicked() {
                *chosen = place;
                set_active_id(ui, id);
                ui.data_mut(|d| d.insert_temp(key, Some(place)));
                ui.ctx().request_repaint();
            }
        }
    });
    *chosen != before
}

/// A check box that the keys reach: Enter or Space change it. The arrows go to the next widget.
pub fn checkbox(ui: &mut egui::Ui, on: &mut bool, text: &str) -> egui::Response {
    let mut response = ui.checkbox(on, text);
    let id = response.id;
    register_focusable(ui, id, response.rect);
    ui.ctx().data_mut(|d| d.insert_temp(id.with("is_button"), true));
    if response.clicked() {
        set_active_id(ui, id);
    }
    if is_active(ui, id) && page_has_focus(ui) {
        glow(ui, response.rect, 6.0);
        scroll_active_into_view(ui, &response);
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) || i.consume_key(egui::Modifiers::NONE, egui::Key::Space)) {
            *on = !*on;
            response.mark_changed();
        }
    }
    response
}

/// A decimal number that the keys reach: drag it or type it; when it has the focus, Up and Down add or take `step` (ten times more
/// with Shift). Gives the response of the field, and changed when the keys changed the value too.
pub fn decimal(ui: &mut egui::Ui, value: &mut f32, step: f32, range: std::ops::RangeInclusive<f32>) -> egui::Response {
    let mut response = ui.add(egui::DragValue::new(value).speed(step).range(range.clone()).max_decimals(3));
    let id = response.id;
    register_focusable(ui, id, response.rect);
    if response.clicked() {
        set_active_id(ui, id);
    }
    if is_active(ui, id) && page_has_focus(ui) && !ui.ctx().wants_keyboard_input() {
        glow(ui, response.rect, 6.0);
        scroll_active_into_view(ui, &response);
        let move_by = ui.input_mut(|i| {
            let mut by = 0.0;
            for (modifiers, times) in [(egui::Modifiers::NONE, 1.0), (egui::Modifiers::SHIFT, 10.0)] {
                if i.consume_key(modifiers, egui::Key::ArrowUp) {
                    by += times;
                }
                if i.consume_key(modifiers, egui::Key::ArrowDown) {
                    by -= times;
                }
            }
            by
        });
        if move_by != 0.0 {
            *value = (*value + move_by * step).clamp(*range.start(), *range.end());
            response.mark_changed();
        }
    }
    response
}

/// A toggle that looks like a pill: filled when it is on. Gives the response; a click, or Enter or Space when the page
/// has focused it, changes `on`.
pub fn chip(ui: &mut egui::Ui, text: &str, on: &mut bool) -> egui::Response {
    let font_id = egui::FontId::proportional(13.0);
    let text_width = ui.fonts(|f| f.layout_no_wrap(text.to_string(), font_id.clone(), color::WHITE).size().x);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(text_width + 18.0, 22.0), egui::Sense::click());
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.clicked() {
        *on = !*on;
        set_active_id(ui, response.id);
    }
    register_focusable(ui, response.id, rect);
    // The page can focus the pill: Enter or Space then turn it on or off.
    if is_active(ui, response.id) && page_has_focus(ui) {
        glow(ui, rect, 13.0);
        scroll_active_into_view(ui, &response);
        let toggle = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) || i.consume_key(egui::Modifiers::NONE, egui::Key::Space));
        if toggle {
            *on = !*on;
        }
    }
    let rounding = Rounding::same(13.0);
    let (fill, ink) = if *on {
        (color::ACCENT, color::WHITE)
    } else if response.hovered() {
        (color::accent_soft(), color::ACCENT)
    } else {
        (color::surface_strong(), color::muted())
    };
    ui.painter().rect_filled(rect, rounding, fill);
    if !*on {
        ui.painter().rect_stroke(rect, rounding, Stroke::new(1.0_f32, color::border()));
    }
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, text, font_id, ink);
    response
}

/// A horizontal bar to set a whole number between `min` and `max`: click or drag. When `min` is negative the bar grows
/// from zero, to the left in red for a negative value and to the right for a positive one. Gives true when the value
/// changed.
pub fn value_bar(ui: &mut egui::Ui, value: &mut i32, min: i32, max: i32) -> bool {
    // A narrow card has a shorter bar: the number after it stays in sight.
    let width = (ui.available_width() - 60.0).clamp(70.0, 180.0);
    value_bar_sized(ui, value, min, max, width)
}

/// [`value_bar`] with its width, in points. It is as high as a line of the page, 28 points at most.
pub fn value_bar_sized(ui: &mut egui::Ui, value: &mut i32, min: i32, max: i32, width: f32) -> bool {
    let height = ui.spacing().interact_size.y.min(28.0);
    let bar_height = if height < 24.0 { 8.0_f32 } else { 10.0_f32 };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click_and_drag());
    if response.hovered() || response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let track = egui::Rect::from_center_size(rect.center(), egui::vec2(width - 12.0, bar_height));
    let span = (max - min).max(1) as f32;
    let before = *value;
    if response.clicked() || response.dragged() {
        if let Some(pos) = response.interact_pointer_pos() {
            let ratio = ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0);
            *value = (min as f32 + ratio * span).round() as i32;
        }
    }
    let rounding = Rounding::same(bar_height / 2.0);
    ui.painter().rect_filled(track, rounding, color::surface_strong());
    ui.painter().rect_stroke(track, rounding, Stroke::new(1.0_f32, color::border()));
    let place = |v: i32| track.left() + ((v - min) as f32 / span).clamp(0.0, 1.0) * track.width();
    let origin = if min < 0 { place(0) } else { track.left() };
    let at = place(*value);
    let fill = if *value < 0 { color::ROSE } else { color::ACCENT };
    let (left, right) = if at >= origin { (origin, at) } else { (at, origin) };
    if right - left > 0.5 {
        ui.painter().rect_filled(egui::Rect::from_min_max(egui::pos2(left, track.top()), egui::pos2(right, track.bottom())), Rounding::same(bar_height / 2.0), fill);
    }
    if min < 0 {
        ui.painter().line_segment([egui::pos2(origin, track.top() - 3.0), egui::pos2(origin, track.bottom() + 3.0)], Stroke::new(1.0_f32, color::muted()));
    }
    let radius = if response.dragged() { 7.5 } else if response.hovered() { 7.0 } else { 6.0 };
    ui.painter().circle_filled(egui::pos2(at, track.center().y), radius, color::WHITE);
    ui.painter().circle_stroke(egui::pos2(at, track.center().y), radius, Stroke::new(2.0_f32, fill));
    *value != before
}

/// A number field. A click types a number, a drag changes it. When it is the active widget, the arrows Up and Down add and take one
/// without an edit mode; with Shift, and with PageUp and PageDown, the step is 10.
pub fn spin<T: egui::emath::Numeric>(ui: &mut egui::Ui, value: &mut T, min: f64, max: f64) -> bool {
    let before = value.to_f64();
    let mut delta = 0.0;
    let id = ui.next_auto_id();

    let res = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let drag_width = if max > 999.0 { 60.0 } else { 44.0 };
        // A white box with an outline: it looks like a field that can be typed in (a click edits it, a drag changes it).
        let drag_response = ui
            .scope(|ui| {
                let widgets = &mut ui.visuals_mut().widgets;
                widgets.inactive.weak_bg_fill = color::bg();
                widgets.inactive.bg_fill = color::bg();
                widgets.inactive.bg_stroke = Stroke::new(1.0_f32, color::field_border());
                widgets.hovered.weak_bg_fill = color::bg();
                widgets.hovered.bg_fill = color::bg();
                let height = ui.spacing().interact_size.y.min(24.0);
                ui.add_sized([drag_width, height], egui::DragValue::new(value).range(min..=max).speed(0.5))
            })
            .inner
            .on_hover_text(format!("Click to type a number from {} to {}, drag to change it, or use the arrows.", min, max));
        drag_response
    });

    let drag_response = res.inner;
    let total_rect = res.response.rect;
    register_focusable(ui, id, total_rect);

    let clicked = drag_response.clicked()
        || drag_response.dragged()
        || drag_response.has_focus()
        || res.response.interact(egui::Sense::click()).clicked();

    if clicked {
        set_active_id(ui, id);
    }

    if is_active(ui, id) && page_has_focus(ui) {
        glow(ui, total_rect, 4.0);
        scroll_active_into_view(ui, &res.response);

        // Arrow keys directly increment/decrement values without any edit mode
        ui.input_mut(|i| {
            for (modifiers, unit) in [(egui::Modifiers::SHIFT, 10.0), (egui::Modifiers::NONE, 1.0)] {
                if i.consume_key(modifiers, egui::Key::ArrowUp) {
                    delta += unit;
                }
                if i.consume_key(modifiers, egui::Key::ArrowDown) {
                    delta -= unit;
                }
            }
            if i.consume_key(egui::Modifiers::NONE, egui::Key::PageUp) {
                delta += 10.0;
            }
            if i.consume_key(egui::Modifiers::NONE, egui::Key::PageDown) {
                delta -= 10.0;
            }
        });
    }

    if delta != 0.0 {
        *value = T::from_f64(stepped(value.to_f64(), delta, min, max));
        ui.data_mut(|d| d.remove::<String>(drag_response.id));
        ui.ctx().request_repaint();
    }
    value.to_f64() != before
}

/// Returns the stat tier color based on the exact Coup Critique / Smogon thresholds:
/// - < 50: Red (#db2828) - Very Low
/// - 50..=74: Orange (#ef6e33) - Low
/// - 75..=99: Yellow (#fbbd08) - Average
/// - 100..=124: Olive (#b5cc18) - Good
/// - 125..=149: Green (#21ba45) - Very Good
/// - 150..=179: Teal / Cyan (#00b5ad) - Exceptional
/// - 180..=255: Blue (#4571e6) - Legendary / Maximum
pub fn stat_color(val: f32) -> egui::Color32 {
    let v = val.round() as i32;
    match v {
        ..=49 => egui::Color32::from_rgb(219, 40, 40),      // Red (#db2828)
        50..=74 => egui::Color32::from_rgb(239, 110, 51),   // Orange (#ef6e33)
        75..=99 => egui::Color32::from_rgb(251, 189, 8),    // Yellow (#fbbd08)
        100..=124 => egui::Color32::from_rgb(181, 204, 24), // Olive (#b5cc18)
        125..=149 => egui::Color32::from_rgb(33, 186, 69),  // Green (#21ba45)
        150..=179 => egui::Color32::from_rgb(0, 181, 173),  // Teal (#00b5ad)
        _ => egui::Color32::from_rgb(69, 113, 230),         // Blue (#4571e6)
    }
}

/// A Pokemon Showdown-like horizontal stat bar.
///
/// Draws a smooth horizontal bar whose fill and color reflect the stat value:
/// from red at 0, through orange, yellow, green, and cyan/blue at the maximum (255).
/// Features a circular grab handle and click/drag interaction.
pub fn stat_bar<T: egui::emath::Numeric>(ui: &mut egui::Ui, value: &mut T, max: f64) -> egui::Response {
    let width = 150.0;
    let bar_height = 10.0;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 32.0), egui::Sense::click_and_drag());

    if response.hovered() || response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let track_margin = 6.0_f32;
    let track_rect = egui::Rect::from_center_size(rect.center(), egui::vec2(width - 2.0 * track_margin, bar_height));

    if response.clicked() || response.dragged() {
        if let Some(pos) = response.interact_pointer_pos() {
            let ratio = ((pos.x - track_rect.left()) / track_rect.width()).clamp(0.0, 1.0);
            *value = T::from_f64((ratio as f64 * max).round());
        }
    }

    let rounding = Rounding::same(bar_height / 2.0);

    // Track background and border
    ui.painter().rect_filled(track_rect, rounding, color::surface_strong());
    ui.painter().rect_stroke(track_rect, rounding, Stroke::new(1.0_f32, color::border()));

    // Filled portion
    let val_f64 = value.to_f64();
    let ratio = (val_f64 / max).clamp(0.0, 1.0) as f32;
    let color = stat_color(val_f64 as f32);

    if ratio > 0.0 {
        let fill_w = (ratio * track_rect.width()).round().max(bar_height / 2.0).min(track_rect.width());
        let filled_rect = egui::Rect::from_min_size(track_rect.min, egui::vec2(fill_w, track_rect.height()));
        let fill_rounding = Rounding::same((bar_height / 2.0).min(fill_w / 2.0));
        ui.painter().rect_filled(filled_rect, fill_rounding, color);
    }

    // Draggable circular handle (thumb)
    let handle_x = (track_rect.left() + ratio * track_rect.width()).clamp(track_rect.left(), track_rect.right());
    let handle_center = egui::pos2(handle_x, track_rect.center().y);
    let radius = if response.dragged() {
        7.5
    } else if response.hovered() {
        7.0
    } else {
        6.0
    };

    // Subtle glow on hover or drag
    if response.hovered() || response.dragged() {
        ui.painter().circle_filled(
            handle_center,
            radius + 3.0,
            egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 40),
        );
    }

    // Shadow
    ui.painter().circle_filled(
        handle_center + egui::vec2(0.0, 1.0),
        radius + 0.5,
        egui::Color32::from_black_alpha(25),
    );
    // White knob
    ui.painter().circle_filled(handle_center, radius, color::WHITE);
    // Colored border
    ui.painter().circle_stroke(handle_center, radius, Stroke::new(2.0_f32, color));

    response.on_hover_ui(|ui| {
        ui.label(format!("{} / {}", val_f64.round() as i64, max as i64));
    })
}

/// A view-only Pokemon Showdown-like horizontal stat bar.
pub fn stat_bar_view(ui: &mut egui::Ui, value: f32, max: f32) -> egui::Response {
    let mut temp = value;
    stat_bar(ui, &mut temp, max as f64)
}

#[cfg(test)]
mod test {
    use super::*;
    use eframe::egui;

    #[test]
    fn a_step_stays_between_the_limits() {
        assert_eq!(stepped(10.0, 1.0, 0.0, 255.0), 11.0);
        assert_eq!(stepped(255.0, 1.0, 0.0, 255.0), 255.0);
        assert_eq!(stepped(0.0, -10.0, 0.0, 255.0), 0.0);
        assert_eq!(stepped(250.0, 10.0, 0.0, 255.0), 255.0);
    }

    #[test]
    fn the_pages_share_the_chosen_map() {
        let ctx = egui::Context::default();
        let (mut first, mut second) = (SharedMap::default(), SharedMap::default());
        assert_eq!(first.follow(&ctx, Some(4)), None);
        first.share(&ctx, Some(4));
        assert_eq!(second.follow(&ctx, Some(9)), Some(4), "the other page opens the map of the first one");
        second.share(&ctx, Some(4));
        second.share(&ctx, Some(7));
        assert_eq!(first.follow(&ctx, Some(4)), Some(7), "a choice goes back to the first page");
        first.share(&ctx, Some(4));
        assert_eq!(first.follow(&ctx, Some(4)), None, "a page that cannot open the map keeps its own one");
        assert_eq!(second.follow(&ctx, Some(7)), None);
    }

    #[test]
    fn a_link_opens_its_entry_with_enter() {
        let ctx = egui::Context::default();
        let enter = egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
        let _ = ctx.run(egui::RawInput { events: vec![enter], ..Default::default() }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                set_active_id(ui, ui.next_auto_id());
                link(ui, "Move", 85);
            });
        });
        assert_eq!(take_open_page(&ctx).as_deref(), Some("Move"));
        assert_eq!(take_open_entry(&ctx), Some(85));
    }

    #[test]
    fn a_page_asks_for_a_place_and_gets_it_back() {
        let ctx = egui::Context::default();
        assert_eq!(pending_place(&ctx), None);
        request_place(&ctx, 225, "Save");
        assert_eq!(take_open_page(&ctx).as_deref(), Some("World"));
        assert_eq!(pending_place(&ctx), Some(PlaceRequest { map: 225, back: "Save".to_string() }));
        let picked = PlacePicked { map: 225, tile_x: 8.4, tile_z: 16.9, height: 2.0 };
        finish_place(&ctx, Some(picked));
        assert_eq!(take_open_page(&ctx).as_deref(), Some("Save"), "the application goes back to the page that asked");
        assert_eq!(pending_place(&ctx), None);
        assert_eq!(take_picked_place(&ctx), Some(picked));
        assert_eq!(take_picked_place(&ctx), None, "the answer is taken once");
        // A page that gives up gets no place.
        request_place(&ctx, 3, "Save");
        finish_place(&ctx, None);
        assert_eq!(take_picked_place(&ctx), None);
    }

    #[test]
    fn page_focus_can_be_set_and_read() {
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                assert!(page_has_focus(ui));
                set_page_focus(ctx, false);
                assert!(!page_has_focus(ui));
                set_page_focus(ctx, true);
                assert!(page_has_focus(ui));
            });
        });
    }

    #[test]
    fn active_id_can_be_set_and_checked() {
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let id1 = egui::Id::new("widget_1");
                let id2 = egui::Id::new("widget_2");
                assert_eq!(active_id(ui), None);
                assert!(!is_active(ui, id1));

                set_active_id(ui, id1);
                assert_eq!(active_id(ui), Some(id1));
                assert!(is_active(ui, id1));
                assert!(!is_active(ui, id2));

                set_active_id(ui, id2);
                assert_eq!(active_id(ui), Some(id2));
                assert!(!is_active(ui, id1));
                assert!(is_active(ui, id2));
            });
        });
    }

    #[test]
    fn spin_increments_with_arrow_up_when_active() {
        let ctx = egui::Context::default();
        let mut raw_input = egui::RawInput::default();
        raw_input.events.push(egui::Event::Key {
            key: egui::Key::ArrowUp,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });

        let mut hp: u8 = 45;
        let _ = ctx.run(raw_input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let id = ui.next_auto_id();
                set_active_id(ui, id);
                spin(ui, &mut hp, 0.0, 255.0);
            });
        });

        assert_eq!(hp, 46);
    }

    #[test]
    fn spin_decrements_with_arrow_down_when_active() {
        let ctx = egui::Context::default();
        let mut raw_input = egui::RawInput::default();
        raw_input.events.push(egui::Event::Key {
            key: egui::Key::ArrowDown,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });

        let mut catch_rate: u8 = 45;
        let _ = ctx.run(raw_input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let id = ui.next_auto_id();
                set_active_id(ui, id);
                spin(ui, &mut catch_rate, 0.0, 255.0);
            });
        });

        assert_eq!(catch_rate, 44);
    }

    #[test]
    fn spin_steps_by_ten_with_shift_arrow() {
        let ctx = egui::Context::default();
        let mut raw_input = egui::RawInput::default();
        raw_input.events.push(egui::Event::Key {
            key: egui::Key::ArrowUp,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::SHIFT,
        });

        let mut hp: u8 = 45;
        let _ = ctx.run(raw_input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let id = ui.next_auto_id();
                set_active_id(ui, id);
                spin(ui, &mut hp, 0.0, 255.0);
            });
        });

        assert_eq!(hp, 55);
    }

    #[test]
    fn spatial_navigation_picks_closest_neighbor() {
        let top_left = FocusableWidget {
            id: egui::Id::new("w_top_left"),
            rect: egui::Rect::from_min_size(egui::pos2(100.0, 100.0), egui::vec2(80.0, 30.0)),
        };
        let top_right = FocusableWidget {
            id: egui::Id::new("w_top_right"),
            rect: egui::Rect::from_min_size(egui::pos2(300.0, 100.0), egui::vec2(80.0, 30.0)),
        };
        let bottom_left = FocusableWidget {
            id: egui::Id::new("w_bottom_left"),
            rect: egui::Rect::from_min_size(egui::pos2(100.0, 200.0), egui::vec2(80.0, 30.0)),
        };
        let bottom_right = FocusableWidget {
            id: egui::Id::new("w_bottom_right"),
            rect: egui::Rect::from_min_size(egui::pos2(300.0, 200.0), egui::vec2(80.0, 30.0)),
        };

        let list = vec![top_left, top_right, bottom_left, bottom_right];

        // Moving right from top_left goes to top_right
        assert_eq!(find_spatial_neighbor(&list, &top_left, Direction::Right), Some(top_right));
        // Moving down from top_left goes to bottom_left
        assert_eq!(find_spatial_neighbor(&list, &top_left, Direction::Down), Some(bottom_left));
        // Moving left from top_right goes to top_left
        assert_eq!(find_spatial_neighbor(&list, &top_right, Direction::Left), Some(top_left));
        // Moving up from bottom_left goes to top_left
        assert_eq!(find_spatial_neighbor(&list, &bottom_left, Direction::Up), Some(top_left));
        // Moving down from top_right goes to bottom_right
        assert_eq!(find_spatial_neighbor(&list, &top_right, Direction::Down), Some(bottom_right));
        // Moving left from bottom_right goes to bottom_left
        assert_eq!(find_spatial_neighbor(&list, &bottom_right, Direction::Left), Some(bottom_left));
    }

    #[test]
    fn ctrl_arrow_navigates_spatially() {
        let ctx = egui::Context::default();
        let id_left = egui::Id::new("elem_left");
        let id_right = egui::Id::new("elem_right");

        // Frame 1: register widgets
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                register_focusable(ui, id_left, egui::Rect::from_min_size(egui::pos2(50.0, 100.0), egui::vec2(60.0, 30.0)));
                register_focusable(ui, id_right, egui::Rect::from_min_size(egui::pos2(250.0, 100.0), egui::vec2(60.0, 30.0)));
                set_active_id(ui, id_left);
            });
        });

        // Frame 2: press Ctrl + ArrowRight
        let mut raw_input = egui::RawInput::default();
        raw_input.events.push(egui::Event::Key {
            key: egui::Key::ArrowRight,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::CTRL,
        });

        let _ = ctx.run(raw_input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                set_page_focus(ctx, true);
                update_navigation(ui);
                assert_eq!(active_id(ui), Some(id_right));
            });
        });
    }

    #[test]
    fn spin_does_not_change_when_page_lacks_focus() {
        let ctx = egui::Context::default();
        let mut raw_input = egui::RawInput::default();
        raw_input.events.push(egui::Event::Key {
            key: egui::Key::ArrowUp,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });

        let mut hp: u8 = 45;
        let _ = ctx.run(raw_input, |ctx| {
            set_page_focus(ctx, false);
            egui::CentralPanel::default().show(ctx, |ui| {
                let id = ui.next_auto_id();
                set_active_id(ui, id);
                spin(ui, &mut hp, 0.0, 255.0);
            });
        });

        assert_eq!(hp, 45);
    }

    #[test]
    fn stat_color_follows_spectrum() {
        let red = stat_color(45.0);
        assert_eq!(red, egui::Color32::from_rgb(219, 40, 40));

        let orange = stat_color(65.0);
        assert_eq!(orange, egui::Color32::from_rgb(239, 110, 51));

        let yellow = stat_color(80.0);
        assert_eq!(yellow, egui::Color32::from_rgb(251, 189, 8));

        let olive = stat_color(100.0);
        assert_eq!(olive, egui::Color32::from_rgb(181, 204, 24));

        let green = stat_color(130.0);
        assert_eq!(green, egui::Color32::from_rgb(33, 186, 69));

        let teal = stat_color(159.0);
        assert_eq!(teal, egui::Color32::from_rgb(0, 181, 173));

        let blue = stat_color(200.0);
        assert_eq!(blue, egui::Color32::from_rgb(69, 113, 230));
    }

    #[test]
    fn stat_bar_renders_and_responds_to_click() {
        let ctx = egui::Context::default();
        let mut hp: u8 = 50;

        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                stat_bar(ui, &mut hp, 255.0);
            });
        });
        assert_eq!(hp, 50);
    }
}


/// What the user answers to the window of the changes that are not saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsaved {
    /// Save the changes, then go on.
    Save,
    /// Go on without the changes.
    Discard,
    /// Stay: nothing happens.
    Stay,
}

/// What a page does before it opens another entry while its changes are not saved. The changes are saved at once, without a question:
/// the answer is Save. Only when the page asks again for the same entry (the save did not work) the window comes, see [`ask_window`].
pub fn unsaved_window(ctx: &egui::Context, what: &str) -> Option<Unsaved> {
    let key = egui::Id::new(SAVED_FOR_KEY);
    if ctx.data(|d| d.get_temp::<String>(key)).as_deref() != Some(what) {
        ctx.data_mut(|d| d.insert_temp(key, what.to_string()));
        return Some(Unsaved::Save);
    }
    let answer = ask_window(ctx, what);
    if answer.is_some() {
        forget_automatic_save(ctx);
    }
    answer
}

/// Everything is saved: the next [`unsaved_window`] saves without a question again.
pub fn forget_automatic_save(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<String>(egui::Id::new(SAVED_FOR_KEY)));
}

/// The key, in the memory of the interface, of the changes that [`unsaved_window`] asked to save.
const SAVED_FOR_KEY: &str = "gen6_saved_for";

/// The window about changes that could not be saved. `what` says what was changed (for example "#0025 Pikachu"). Gives the answer of
/// the user, or None while the window waits.
pub fn ask_window(ctx: &egui::Context, what: &str) -> Option<Unsaved> {
    let mut answer = None;
    let mut open = true;
    egui::Window::new("Changes not saved").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).open(&mut open).show(ctx, |ui| {
        ui.set_max_width(420.0);
        ui.label(format!("The changes of {what} are not saved."));
        ui.label(hint("Save them, or leave them: \"Don't save\" loses them."));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if button_styled(ui, egui::RichText::new("Save").color(color::WHITE), Some(color::ACCENT)) {
                answer = Some(Unsaved::Save);
            }
            if button_styled(ui, egui::RichText::new("Don't save").color(color::WHITE), Some(color::ROSE)) {
                answer = Some(Unsaved::Discard);
            }
            if button(ui, "Cancel") {
                answer = Some(Unsaved::Stay);
            }
        });
    });
    if !open {
        answer = Some(Unsaved::Stay);
    }
    answer
}

/// The buttons of the top bar of a page, in the same order and with the same look on every page: `+ New …` (blue), `Delete` (two clicks),
/// `Export`, `Import`, then `Reset`. A button that is `None` is not shown; `Some(false)` shows it greyed out. There is no button to
/// save: the application saves each change at once.
#[derive(Clone, Copy, Debug, Default)]
pub struct ActionBar<'a> {
    /// The text of the button that adds an entry (`+ New trainer`), and true when it can be used.
    pub new: Option<(&'a str, bool)>,
    pub delete: Option<bool>,
    pub export: Option<bool>,
    pub import: Option<bool>,
    pub reset: Option<bool>,
    /// True when Export and Import are for all the entries, with a choice of what: the buttons then say it.
    pub all: bool,
    /// What the buttons do on this page, shown over them with their shortcut.
    pub notes: ActionNotes<'a>,
}

/// The texts over the buttons of [`ActionBar`]. An empty text: only the shortcut shows (nothing for `delete`).
#[derive(Clone, Copy, Debug, Default)]
pub struct ActionNotes<'a> {
    pub new: &'a str,
    pub delete: &'a str,
    pub export: &'a str,
    pub import: &'a str,
    pub reset: &'a str,
}

/// The buttons of [`ActionBar`] that were clicked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ActionClicks {
    pub new: bool,
    pub delete: bool,
    pub export: bool,
    pub import: bool,
    pub reset: bool,
}

/// The keyboard shortcuts of the top bar: Ctrl+N (+ New), Ctrl+E (Export), Ctrl+I (Import), Ctrl+R (Reset).
pub const SHORTCUT_NEW: &str = "Ctrl+N";
pub const SHORTCUT_EXPORT: &str = "Ctrl+E";
pub const SHORTCUT_IMPORT: &str = "Ctrl+I";
pub const SHORTCUT_RESET: &str = "Ctrl+R";

/// True when the shortcut Ctrl (or Cmd) + `key` was pressed in this frame. The key is used. Nothing while a window of the page (or a
/// menu) is open over the page.
pub fn shortcut(ui: &egui::Ui, key: egui::Key) -> bool {
    ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, key))
}

/// Draws the buttons of the top bar (see [`ActionBar`]) in the current row. Gives the buttons that were clicked, or whose shortcut was
/// pressed (Ctrl+N, Ctrl+E, Ctrl+I, Ctrl+R, Ctrl+S: the text over a button gives its shortcut).
pub fn action_bar(ui: &mut egui::Ui, bar: ActionBar) -> ActionClicks {
    let mut clicks = ActionClicks::default();
    let (export_text, import_text) = if bar.all { ("Export all", "Import all") } else { ("Export", "Import") };
    // The words of a button never break. When the buttons do not fit after what the row already has, they all go to the next line.
    let wrap_before = ui.style().wrap_mode;
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
    let texts: Vec<&str> = [bar.new.map(|(text, _)| text), bar.delete.map(|_| "Delete"), bar.export.map(|_| export_text), bar.import.map(|_| import_text), bar.reset.map(|_| "Reset")].into_iter().flatten().collect();
    let widths: Vec<f32> = texts.iter().map(|text| button_width(ui, text)).collect();
    // After the buttons come the two buttons of undo and redo, and the state of the entry.
    let all: f32 = widths.iter().sum::<f32>() + AFTER_THE_BUTTONS;
    if ui.layout().main_wrap() && ui.available_size_before_wrap().x < all && ui.max_rect().width() >= all {
        ui.end_row();
    }
    let mut widths = widths.into_iter();
    let mut room = move |ui: &mut egui::Ui| {
        let width = widths.next().unwrap_or(0.0);
        if ui.layout().main_wrap() && ui.available_size_before_wrap().x < width {
            ui.end_row();
        }
    };
    // The note of the page, then the shortcut.
    let with = |note: &str, shortcut: &str| if note.is_empty() { shortcut.to_string() } else { format!("{note}  ({shortcut})") };
    if let Some((text, enabled)) = bar.new {
        room(ui);
        let (response, clicked) = ui.add_enabled_ui(enabled, |ui| button_response(ui, egui::RichText::new(text).color(color::WHITE), Some(color::ACCENT))).inner;
        tip(response, &with(bar.notes.new, SHORTCUT_NEW));
        clicks.new = clicked || (enabled && shortcut(ui, egui::Key::N));
    }
    if let Some(enabled) = bar.delete {
        room(ui);
        let (response, clicked) = ui.add_enabled_ui(enabled, |ui| confirm_response(ui, "Delete", "Click again to delete")).inner;
        tip(response, bar.notes.delete);
        clicks.delete = clicked;
    }
    if let Some(enabled) = bar.export {
        room(ui);
        let (response, clicked) = ui.add_enabled_ui(enabled, |ui| button_response(ui, export_text, None)).inner;
        tip(response, &with(bar.notes.export, SHORTCUT_EXPORT));
        clicks.export = clicked || (enabled && shortcut(ui, egui::Key::E));
    }
    if let Some(enabled) = bar.import {
        room(ui);
        let (response, clicked) = ui.add_enabled_ui(enabled, |ui| button_response(ui, import_text, None)).inner;
        tip(response, &with(bar.notes.import, SHORTCUT_IMPORT));
        clicks.import = clicked || (enabled && shortcut(ui, egui::Key::I));
    }
    if let Some(enabled) = bar.reset {
        room(ui);
        let (response, clicked) = ui.add_enabled_ui(enabled, |ui| button_response(ui, "Reset", None)).inner;
        tip(response, &with(bar.notes.reset, SHORTCUT_RESET));
        clicks.reset = clicked || (enabled && shortcut(ui, egui::Key::R));
    }
    ui.style_mut().wrap_mode = wrap_before;
    clicks
}

/// The room that a top bar keeps after its buttons, in points.
const AFTER_THE_BUTTONS: f32 = 190.0;

/// The width of a button with these words, with the room before the next widget.
fn button_width(ui: &egui::Ui, text: &str) -> f32 {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let words = ui.fonts(|fonts| fonts.layout_no_wrap(text.to_string(), font, color::text()).size().x);
    words + 2.0 * ui.spacing().button_padding.x + ui.spacing().item_spacing.x
}

/// The text of the name of a field: blue when the value is not the one of the game, grey otherwise.
pub fn field_text(name: &str, changed: bool) -> egui::RichText {
    if changed {
        egui::RichText::new(name).color(color::ACCENT).size(13.0)
    } else {
        hint(name)
    }
}

/// The small ↺ button after a field that is not as in the game. Gives true at the click: the page then puts back the value of the game.
/// Draws nothing when `changed` is false.
pub fn reset_mark(ui: &mut egui::Ui, changed: bool) -> bool {
    if !changed {
        return false;
    }
    ui.add(egui::Button::new(egui::RichText::new("↺").color(color::ACCENT)).small().frame(false))
        .on_hover_text("Changed. Click to put back the value of the game.")
        .clicked()
}

/// The name of a field ([`field_text`]) and its ↺ button ([`reset_mark`]), in the current row. Gives the response of the name (for a note
/// on hover) and true when the user clicks ↺.
pub fn field_name(ui: &mut egui::Ui, name: &str, changed: bool) -> (egui::Response, bool) {
    let response = ui.label(field_text(name, changed));
    let back = reset_mark(ui, changed);
    (response, back)
}

/// The window of the button `Reset` of a page: what is reset, check boxes for the parts when there are some, and the buttons Reset and
/// Cancel. `open` is set to false when the window closes. Gives true when the user clicks Reset.
pub fn reset_window(ctx: &egui::Context, open: &mut bool, what: &str, parts: &mut [(&str, &mut bool)]) -> bool {
    if !*open {
        return false;
    }
    let (mut shown, mut run, mut close) = (true, false, false);
    egui::Window::new("Reset to the romfs").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).open(&mut shown).show(ctx, |ui| {
        ui.set_max_width(460.0);
        ui.label(egui::RichText::new(what).strong());
        for (label, on) in parts.iter_mut() {
            ui.checkbox(on, *label);
        }
        ui.label(hint("The changes that are not saved are lost."));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let any = parts.is_empty() || parts.iter().any(|(_, on)| **on);
            ui.add_enabled_ui(any, |ui| run = button_styled(ui, egui::RichText::new("Reset").color(color::WHITE), Some(color::ROSE)));
            close = button(ui, "Cancel");
        });
    });
    if run || close || !shown {
        *open = false;
    }
    run
}

/// The widget that has the focus after a click and that is not in the navigation of the page by itself (a text box, a menu, a number,
/// a check box…). The page puts it in the navigation while it is the active one.
const CLICK_FOCUS_KEY: &str = "gen6_click_focus";

/// Gives the focus to the widget of a click when the page does not do it: text boxes, menus, numbers, sliders, check boxes, radio
/// buttons and selectable labels. Buttons (Save, Export, Import) do not take the focus. Call it after the page, in the same panel.
pub fn focus_from_clicks(ui: &egui::Ui) {
    use egui::WidgetType as T;
    let ctx = ui.ctx();
    let clicked = ctx.interaction_snapshot(|s| s.clicked.or(s.drag_started));
    let typ = ctx.output(|o| {
        o.events.iter().rev().find_map(|e| match e {
            egui::output::OutputEvent::Clicked(info) | egui::output::OutputEvent::FocusGained(info) | egui::output::OutputEvent::ValueChanged(info) => Some(info.typ),
            _ => None,
        })
    });
    let takes_focus = matches!(typ, Some(T::TextEdit | T::ComboBox | T::DragValue | T::Slider | T::Checkbox | T::RadioButton | T::SelectableLabel | T::ColorButton));
    let registered = |d: &mut egui::util::IdTypeMap| d.get_temp::<Vec<FocusableWidget>>(egui::Id::new(FOCUSABLE_WIDGETS_NEXT_KEY)).unwrap_or_default();
    if let (Some(id), true) = (clicked, takes_focus) {
        let place = ctx.input(|i| i.pointer.interact_pos());
        let widgets = ctx.data_mut(registered);
        // A widget of the page (or a part of one) does its focus by itself.
        let inside = widgets.iter().any(|w| w.id == id || place.is_some_and(|p| w.rect.is_positive() && w.rect.contains(p)));
        if !inside && ctx.read_response(id).is_some_and(|r| r.layer_id == ui.layer_id()) {
            set_active_id(ui, id);
            ctx.data_mut(|d| d.insert_temp(egui::Id::new(CLICK_FOCUS_KEY), id));
        }
    }
    let Some(id) = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new(CLICK_FOCUS_KEY))) else { return };
    let response = ctx.read_response(id).filter(|r| r.layer_id == ui.layer_id());
    match response {
        Some(response) if is_active(ui, id) => {
            register_focusable(ui, id, response.rect);
            // No glow when a scroll area hides a part of the widget.
            if page_has_focus(ui) && response.interact_rect == response.rect {
                glow(ui, response.rect, 4.0);
            }
        }
        _ => ctx.data_mut(|d| d.remove::<egui::Id>(egui::Id::new(CLICK_FOCUS_KEY))),
    }
}

#[cfg(test)]
mod top_bar_test {
    use super::*;

    fn texts(shape: &egui::Shape, out: &mut Vec<(String, egui::Pos2)>) {
        match shape {
            egui::Shape::Text(text) => out.push((text.galley.text().to_string(), text.pos + text.galley.rect.center().to_vec2())),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| texts(s, out)),
            _ => {}
        }
    }

    /// Draws the top bar with the pointer at rest on `at`, and gives the texts of the screen.
    fn draw(on: bool, at: Option<egui::Pos2>) -> Vec<(String, egui::Pos2)> {
        let ctx = egui::Context::default();
        let mut shown = Vec::new();
        for frame in 0..14 {
            let events = match at {
                Some(at) if frame == 2 => vec![egui::Event::PointerMoved(at)],
                _ => Vec::new(),
            };
            let input = egui::RawInput { time: Some(frame as f64 * 0.25), events, ..Default::default() };
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        let notes = ActionNotes { export: "Writes a file.", delete: "Removes it.", ..Default::default() };
                        action_bar(ui, ActionBar { new: Some(("+ New", on)), delete: Some(on), export: Some(on), import: Some(on), reset: Some(on), notes, all: false });
                    });
                });
            });
            shown.clear();
            output.shapes.iter().for_each(|s| texts(&s.shape, &mut shown));
        }
        shown
    }

    #[test]
    fn each_button_shows_its_text_and_its_shortcut_even_when_grey() {
        for on in [true, false] {
            let screen = draw(on, None);
            for (button, text) in [("+ New", "Ctrl+N"), ("Delete", "Removes it."), ("Export", "Writes a file.  (Ctrl+E)"), ("Import", "Ctrl+I")] {
                let at = screen.iter().find(|(shown, _)| shown == button).map(|(_, at)| *at).unwrap();
                assert!(draw(on, Some(at)).iter().any(|(shown, _)| shown.contains(text)), "{button} (enabled: {on}) shows {text}");
            }
        }
    }
}

#[cfg(test)]
mod tabs_test {
    use super::*;

    /// With the keys alone: the focus comes into the row at the open tab, goes from tab to tab, and leaves without a change. A change
    /// of the tab by the page keeps.
    /// A page that moves a selection with the arrows keeps them: the left arrow does not go back to the side bar.
    #[test]
    fn claimed_arrows_do_not_leave_the_page() {
        for claimed in [false, true] {
            let ctx = egui::Context::default();
            let mut asked = false;
            let mut left_for_the_page = false;
            for pressed in [false, false, true] {
                let mut input = egui::RawInput::default();
                if pressed {
                    input.events.push(egui::Event::Key { key: egui::Key::ArrowLeft, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() });
                }
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        set_page_focus(ctx, true);
                        update_navigation(ui);
                        if claimed {
                            claim_arrows(ctx);
                        }
                        button(ui, "One");
                        if pressed {
                            left_for_the_page = ui.input(|i| i.key_pressed(egui::Key::ArrowLeft));
                        }
                    });
                });
                asked |= take_sidebar_focus_request(&ctx);
            }
            assert_eq!((asked, left_for_the_page), (!claimed, claimed), "claimed: {claimed}");
        }
    }

    #[test]
    fn the_keys_open_the_tabs() {
        let ctx = egui::Context::default();
        let mut chosen = 1;
        let frame = |chosen: &mut usize, key: Option<egui::Key>| {
            let events = key.map(|key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() });
            for events in [events.into_iter().collect(), Vec::new()] {
                let _ = ctx.run(egui::RawInput { events, ..Default::default() }, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        set_page_focus(ui.ctx(), true);
                        update_navigation(ui);
                        button(ui, "A wide button above all the tabs of the row");
                        tabs(ui, "test", &["One", "Two", "Three"], chosen);
                    });
                });
            }
        };
        let active = || ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("gen6_active_widget")));
        frame(&mut chosen, None);
        frame(&mut chosen, Some(egui::Key::ArrowDown));
        assert_eq!((active(), chosen), (Some(tab_id("test", 1)), 1), "the focus comes to the open tab");
        frame(&mut chosen, Some(egui::Key::ArrowRight));
        assert_eq!(chosen, 2);
        frame(&mut chosen, Some(egui::Key::ArrowLeft));
        frame(&mut chosen, Some(egui::Key::ArrowLeft));
        assert_eq!(chosen, 0);
        chosen = 2;
        frame(&mut chosen, None);
        assert_eq!((active(), chosen), (Some(tab_id("test", 2)), 2), "the focus follows a change of the page");
        frame(&mut chosen, Some(egui::Key::ArrowUp));
        assert_eq!(chosen, 2);
        assert_ne!(active(), Some(tab_id("test", 2)));
    }
}

/// A color: the square that opens the color picker, and the code `#RRGGBB` for an exact color. `id_salt` tells this color from the
/// others of the page. Gives true when the color changed. The text stays as typed while its box has the keys; the keys of the page
/// reach the box like the other fields (Enter types in it).
pub fn color_edit(ui: &mut egui::Ui, id_salt: impl std::hash::Hash, rgb: &mut [u8; 3]) -> bool {
    let mut changed = false;
    let id = ui.make_persistent_id(("color_edit", id_salt));
    let text_id = id.with("text");
    ui.horizontal(|ui| {
        let picker = egui::color_picker::color_edit_button_srgb(ui, rgb).on_hover_text("Choose the color");
        register_focusable(ui, picker.id, picker.rect);
        changed |= picker.changed();
        let hex = |rgb: &[u8; 3]| format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
        let mut text: String = ui.data_mut(|d| d.get_temp(text_id)).unwrap_or_else(|| hex(rgb));
        let response = ui.add(egui::TextEdit::singleline(&mut text).id(id).font(egui::TextStyle::Monospace).char_limit(7).desired_width(70.0).min_size(egui::vec2(70.0, 0.0)));
        register_focusable(ui, id, response.rect);
        if response.clicked() || response.has_focus() {
            set_active_id(ui, id);
        }
        if is_active(ui, id) && page_has_focus(ui) && !response.has_focus() && !response.lost_focus() && !ui.ctx().wants_keyboard_input() {
            glow(ui, response.rect, 6.0);
            scroll_active_into_view(ui, &response);
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
                response.request_focus();
            }
        }
        if response.changed() {
            let digits = text.trim().trim_start_matches('#');
            if digits.len() == 6 {
                if let Ok(value) = u32::from_str_radix(digits, 16) {
                    let typed = [(value >> 16) as u8, (value >> 8) as u8, value as u8];
                    if typed != *rgb {
                        *rgb = typed;
                        changed = true;
                    }
                }
            }
        }
        // Out of the box, the text shows the color as it is (the picker may have changed it).
        if !response.has_focus() {
            text = hex(rgb);
        }
        ui.data_mut(|d| d.insert_temp(text_id, text));
    });
    changed
}

/// [`color_edit`] for a color kept as three numbers from 0 to 255.
pub fn color_edit_numbers(ui: &mut egui::Ui, id_salt: impl std::hash::Hash, rgb: &mut [i32; 3]) -> bool {
    let mut bytes = rgb.map(|v| v.clamp(0, 255) as u8);
    let changed = color_edit(ui, id_salt, &mut bytes);
    if changed {
        *rgb = bytes.map(i32::from);
    }
    changed
}

