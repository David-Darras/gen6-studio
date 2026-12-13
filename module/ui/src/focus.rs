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

//! The keyboard focus of the page: a click on a list or a menu gives it the focus, and the arrow keys then change the choice.

use crate::{egui, widget};

/// Puts a widget in the navigation of the page: a click makes it the active one, and the active one has a glow. Gives true when the
/// widget is the active one and the page has the focus (the keys are for it).
pub fn focus(ui: &egui::Ui, id: egui::Id, rect: egui::Rect, clicked: bool, glow: bool, response: Option<&egui::Response>) -> bool {
    widget::register_focusable(ui, id, rect);
    if clicked {
        widget::set_active_id(ui, id);
    }
    if !(widget::is_active(ui, id) && widget::page_has_focus(ui)) {
        return false;
    }
    if glow {
        widget::glow(ui, rect, 6.0);
    }
    if let Some(response) = response {
        widget::scroll_active_into_view(ui, response);
    }
    true
}

/// The keys of a step: +1 for the arrow down (right when `horizontal`), -1 for the arrow up (left). The keys are used.
pub fn steps(ui: &egui::Ui, horizontal: bool) -> isize {
    let (previous, next) = if horizontal { (egui::Key::ArrowLeft, egui::Key::ArrowRight) } else { (egui::Key::ArrowUp, egui::Key::ArrowDown) };
    ui.input_mut(|i| {
        let mut step = 0;
        if i.consume_key(egui::Modifiers::NONE, next) {
            step += 1;
        }
        if i.consume_key(egui::Modifiers::NONE, previous) {
            step -= 1;
        }
        step
    })
}

/// The place after a step in a list of `len` places, or `None` when it does not change.
pub fn stepped(at: usize, step: isize, len: usize) -> Option<usize> {
    if step == 0 || len == 0 {
        return None;
    }
    let to = (at as isize + step).clamp(0, len as isize - 1) as usize;
    (to != at).then_some(to)
}

/// A menu or a row: a click gives it the focus, and the arrows give the new place. `at` is the place now, in a list of `len`. Enter
/// keeps the choice of an open menu and closes it.
pub fn nav(ui: &egui::Ui, response: &egui::Response, at: usize, len: usize, horizontal: bool) -> Option<usize> {
    if focus(ui, response.id, response.rect, response.clicked(), true, Some(response)) {
        close_with_enter(ui, response);
        stepped(at, steps(ui, horizontal), len)
    } else {
        None
    }
}

/// Closes the list of a menu (`egui::ComboBox`) at the key Enter: the value that the arrows chose stays.
fn close_with_enter(ui: &egui::Ui, response: &egui::Response) {
    // The name that egui gives to the list of a menu.
    let list = response.id.with("popup");
    if ui.memory(|memory| memory.is_popup_open(list)) && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
        ui.memory_mut(|memory| memory.close_popup());
    }
}

/// The arrows of a menu (`egui::ComboBox`): a click on the menu gives it the focus, then Up and Down choose the value before or after in
/// `values` (the values of the menu, in its order). The arrows stay with a text box that has the keys (the search box of a menu). Gives
/// true when the value changed.
pub fn combo_arrows<T: PartialEq + Clone>(ui: &egui::Ui, response: &egui::Response, value: &mut T, values: &[T]) -> bool {
    if ui.ctx().wants_keyboard_input() {
        focus(ui, response.id, response.rect, response.clicked(), true, Some(response));
        return false;
    }
    let at = values.iter().position(|v| v == value).unwrap_or(0);
    match nav(ui, response, at, values.len(), false) {
        Some(to) => {
            *value = values[to].clone();
            true
        }
        None => false,
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn enter_closes_an_open_menu() {
        let ctx = egui::Context::default();
        let mut value = 0usize;
        let mut popup = egui::Id::NULL;
        let frame = |events: Vec<egui::Event>, value: &mut usize, popup: &mut egui::Id, open_now: bool| {
            let input = egui::RawInput { events, ..Default::default() };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    widget::set_page_focus(ctx, true);
                    let combo = egui::ComboBox::from_id_salt("menu").show_ui(ui, |ui| {
                        for place in 0..3 {
                            ui.selectable_value(value, place, format!("Value {place}"));
                        }
                    });
                    *popup = combo.response.id.with("popup");
                    widget::set_active_id(ui, combo.response.id);
                    if open_now {
                        ui.memory_mut(|m| m.open_popup(*popup));
                    }
                    if let Some(to) = nav(ui, &combo.response, *value, 3, false) {
                        *value = to;
                    }
                });
            });
        };
        let key = |key| vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }];
        frame(Vec::new(), &mut value, &mut popup, true);
        frame(Vec::new(), &mut value, &mut popup, false);
        assert!(ctx.memory(|m| m.is_popup_open(popup)), "the menu is open, with the name that nav knows");
        frame(key(egui::Key::ArrowDown), &mut value, &mut popup, false);
        frame(key(egui::Key::Enter), &mut value, &mut popup, false);
        assert_eq!(value, 1);
        assert!(!ctx.memory(|m| m.is_popup_open(popup)), "Enter closed it");
    }

    /// A click on a menu gives it the focus, then the arrows change the choice and the open list scrolls to it.
    #[test]
    fn a_click_then_the_arrows_walk_a_long_list() {
        let ctx = egui::Context::default();
        let mut value = 0usize;
        let (mut button, mut chosen_row) = (egui::Rect::NOTHING, (egui::Rect::NOTHING, egui::Rect::NOTHING));
        let mut time = 0.0;
        let mut frame = |events: Vec<egui::Event>, value: &mut usize, button: &mut egui::Rect, chosen_row: &mut (egui::Rect, egui::Rect)| {
            time += 0.5;
            let input = egui::RawInput { time: Some(time), events, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 600.0))), ..Default::default() };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    widget::set_page_focus(ctx, true);
                    let combo = egui::ComboBox::from_id_salt("long").height(100.0).selected_text(value.to_string()).show_ui(ui, |ui| {
                        for place in 0..60 {
                            let row = widget::menu_value(ui, value, place, format!("Value {place}"));
                            if place == *value {
                                *chosen_row = (row.rect, ui.clip_rect());
                            }
                        }
                    });
                    *button = combo.response.rect;
                    combo_arrows(ui, &combo.response, value, &(0..60).collect::<Vec<_>>());
                });
            });
        };
        let press = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        let down = || vec![egui::Event::Key { key: egui::Key::ArrowDown, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }];
        frame(Vec::new(), &mut value, &mut button, &mut chosen_row);
        let at = button.center();
        frame(vec![egui::Event::PointerMoved(at), press(at, true)], &mut value, &mut button, &mut chosen_row);
        frame(vec![press(at, false)], &mut value, &mut button, &mut chosen_row);
        for _ in 0..30 {
            frame(down(), &mut value, &mut button, &mut chosen_row);
        }
        for _ in 0..30 {
            frame(Vec::new(), &mut value, &mut button, &mut chosen_row);
        }
        assert_eq!(value, 30);
        let (row, list) = chosen_row;
        assert!(list.contains(row.center()), "the chosen row {row:?} is in sight in {list:?}");
    }

    /// Every drop-down list of the studio follows the rule above: its rows come from `menu_row` or `menu_value` (or it scrolls by
    /// itself), and it takes the arrows after a click.
    #[test]
    fn every_drop_down_list_follows_the_arrows() {
        fn sources(folder: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    sources(&path, found);
                } else if path.extension().is_some_and(|e| e == "rs") && !path.ends_with("ui/src/focus.rs") && !path.ends_with("ui/src/menu.rs") {
                    found.push(path);
                }
            }
        }
        let mut files = Vec::new();
        sources(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(".."), &mut files);
        let mut wrong = Vec::new();
        let mut menus = 0;
        for path in files {
            let text = std::fs::read_to_string(&path).unwrap();
            for (start, _) in text.match_indices("ComboBox::from_") {
                let Some(at) = text[start..].find(".show_ui(").map(|at| start + at) else { continue };
                // The end of the call of `show_ui`: its closing bracket.
                let mut depth = 0;
                let end = text[at..].char_indices().find(|(_, c)| {
                    depth += match c {
                        '(' => 1,
                        ')' => -1,
                        _ => 0,
                    };
                    *c == ')' && depth == 0
                });
                let Some(end) = end.map(|(end, _)| at + end) else { continue };
                menus += 1;
                // A list that says it takes no keyboard focus is left out (the keys of its page are for something else).
                let before: Vec<&str> = text[..start].lines().rev().take(4).collect();
                if before.iter().any(|line| line.contains("// No keyboard focus on this list")) {
                    continue;
                }
                let rows = &text[at..end];
                let after: String = text[end..].chars().take(900).collect();
                let scrolls = ["menu_row", "menu_value", "menu::entry", "scroll_to_chosen", "scroll_to_me"].iter().any(|word| rows.contains(word));
                let keys = ["combo_arrows", "::nav(", "focus_combo", "register_focusable"].iter().any(|word| after.contains(word));
                if !scrolls || !keys {
                    wrong.push(format!("{} line {}", path.display(), text[..start].lines().count()));
                }
            }
        }
        assert!(menus > 40, "the menus were not found: {menus}");
        assert!(wrong.is_empty(), "these drop-down lists do not follow the arrows: {wrong:#?}");
    }

    #[test]
    fn a_step_stays_in_the_list() {
        assert_eq!(stepped(0, -1, 5), None);
        assert_eq!(stepped(4, 1, 5), None);
        assert_eq!(stepped(2, 1, 5), Some(3));
        assert_eq!(stepped(2, -1, 5), Some(1));
        assert_eq!(stepped(0, 1, 0), None);
    }
}
