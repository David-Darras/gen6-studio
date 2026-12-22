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

//! The table of the kinds of the tiles of the block, in the "Ground type" tool: take a kind for the brush, show its tiles,
//! or give all of them the kind of the brush.

use std::collections::BTreeMap;

use eframe::egui;
use gen6_ui::widget;

use super::tile_style;

/// What a row of the table asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Command {
    Take(u32),
    /// Shows the tiles of a kind on the map, or stops showing them.
    Show(Option<u32>),
    /// All the tiles of this kind get the kind of the brush.
    Replace(u32),
}

/// The kinds of the block and of the palette, the ones with the most tiles first.
pub(super) fn rows(tiles: &[u32], palette: &[(u32, usize)]) -> Vec<(u32, usize)> {
    let mut counts: BTreeMap<u32, usize> = Default::default();
    for &kind in tiles {
        *counts.entry(kind).or_default() += 1;
    }
    for &(kind, _) in palette {
        counts.entry(kind).or_default();
    }
    let mut list: Vec<(u32, usize)> = counts.into_iter().collect();
    list.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    list
}

pub(super) fn table(ui: &mut egui::Ui, rows: &[(u32, usize)], brush: u32, shown: Option<u32>) -> Option<Command> {
    let mut command = None;
    egui::Grid::new("kinds").num_columns(3).show(ui, |ui| {
        for &(kind, count) in rows {
            ui.push_id(kind, |ui| {
                let (name, colour) = tile_style(kind);
                let swatch = egui::Color32::from_rgb(colour[0], colour[1], colour[2]);
                let mark = if brush == kind { "\u{2714} " } else { "" };
                let text = egui::RichText::new(format!("{mark}{name} ({count})")).color(swatch);
                let (response, clicked) = widget::button_response(ui, text, None);
                response.on_hover_text(format!("Value {kind:08x}. Gives this kind to the brush."));
                if clicked {
                    command = Some(Command::Take(kind));
                }
            });
            ui.push_id((kind, "show"), |ui| {
                if widget::button(ui, if shown == Some(kind) { "Hide" } else { "Show" }) {
                    command = Some(Command::Show((shown != Some(kind)).then_some(kind)));
                }
            });
            ui.push_id((kind, "replace"), |ui| {
                ui.add_enabled_ui(count > 0 && kind != brush, |ui| {
                    let (response, clicked) = widget::button_response(ui, "Replace", None);
                    response.on_hover_text("All these tiles get the kind of the brush");
                    if clicked {
                        command = Some(Command::Replace(kind));
                    }
                });
            });
            ui.end_row();
        }
    });
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_most_used_kinds_come_first() {
        assert_eq!(rows(&[5, 7, 7], &[(9, 3), (5, 2)]), vec![(7, 2), (5, 1), (9, 0)]);
    }

    /// The table is used with the keys only.
    #[test]
    fn a_row_is_used_with_the_keys() {
        let ctx = egui::Context::default();
        let press = |key: Option<(egui::Modifiers, egui::Key)>| {
            let mut input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 300.0))), ..Default::default() };
            if let Some((modifiers, key)) = key {
                input.modifiers = modifiers;
                input.events.push(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers });
            }
            let mut command = None;
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    widget::set_page_focus(ctx, true);
                    widget::update_navigation(ui);
                    command = table(ui, &[(0, 4), (1 << 24, 2)], 0, None);
                });
            });
            command
        };
        let key = |modifiers, k| {
            let command = press(Some((modifiers, k)));
            press(None).or(command)
        };
        press(None);
        press(None);
        let (plain, ctrl) = (egui::Modifiers::NONE, egui::Modifiers::CTRL);
        assert_eq!(key(plain, egui::Key::Space), Some(Command::Take(0)));
        key(ctrl, egui::Key::ArrowDown);
        key(ctrl, egui::Key::ArrowRight);
        assert_eq!(key(plain, egui::Key::Space), Some(Command::Show(Some(1 << 24))));
        key(ctrl, egui::Key::ArrowRight);
        assert_eq!(key(plain, egui::Key::Space), Some(Command::Replace(1 << 24)));
    }
}
