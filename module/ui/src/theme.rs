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

use eframe::egui::{self, Color32, FontId, Rounding, Stroke, TextStyle};

/// The colors of the application. The background is white.
pub mod color {
    use super::Color32;

    pub const WHITE: Color32 = Color32::from_rgb(255, 255, 255);
    /// Side bars and panels.
    pub const SURFACE: Color32 = Color32::from_rgb(246, 247, 252);
    /// A button at rest, a field.
    pub const SURFACE_STRONG: Color32 = Color32::from_rgb(237, 240, 248);
    /// The outline of a field that can be edited (a number box, a text box).
    pub const FIELD_BORDER: Color32 = Color32::from_rgb(176, 183, 208);
    pub const BORDER: Color32 = Color32::from_rgb(225, 229, 240);
    pub const TEXT: Color32 = Color32::from_rgb(28, 32, 48);
    pub const MUTED: Color32 = Color32::from_rgb(110, 118, 140);
    /// The main color: indigo.
    pub const ACCENT: Color32 = Color32::from_rgb(79, 70, 229);
    pub const ACCENT_SOFT: Color32 = Color32::from_rgb(238, 236, 254);
    pub const TEAL: Color32 = Color32::from_rgb(20, 184, 166);
    /// The color of a warning. It is dark enough to be read as a text on white.
    pub const AMBER: Color32 = Color32::from_rgb(180, 83, 9);
    pub const ROSE: Color32 = Color32::from_rgb(244, 63, 94);
    pub const GREEN: Color32 = Color32::from_rgb(34, 197, 94);
}

/// The fonts of the system that have the Japanese, the Korean letters and the emoji (the icons of the side bar).
/// The first ones that exist are used after the default fonts, so that the texts of the game in these languages
/// can be read, and the emoji of the pages are drawn with the emoji font of Windows.
const SYSTEM_FONTS: [(&str, &str); 5] = [
    ("japanese", "C:/Windows/Fonts/YuGothM.ttc"),
    ("japanese-2", "C:/Windows/Fonts/msgothic.ttc"),
    ("korean", "C:/Windows/Fonts/malgun.ttf"),
    ("chinese", "C:/Windows/Fonts/msyh.ttc"),
    ("emoji", "C:/Windows/Fonts/seguiemj.ttf"),
];

/// Adds the fonts of the system for the Japanese and the Korean letters, when the system has them.
fn add_system_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut added = false;
    for (name, path) in SYSTEM_FONTS {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert(name.to_string(), egui::FontData::from_owned(bytes));
            for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                if let Some(list) = fonts.families.get_mut(&family) {
                    list.push(name.to_string());
                }
            }
            added = true;
        }
    }
    if added {
        ctx.set_fonts(fonts);
    }
}

/// Gives the window the white theme.
pub fn apply(ctx: &egui::Context) {
    add_system_fonts(ctx);
    let mut v = egui::Visuals::light();
    v.panel_fill = color::WHITE;
    v.window_fill = color::WHITE;
    v.extreme_bg_color = color::WHITE;
    v.faint_bg_color = color::SURFACE;
    v.override_text_color = Some(color::TEXT);
    v.window_rounding = Rounding::same(12.0);
    v.menu_rounding = Rounding::same(10.0);
    v.window_stroke = Stroke::new(1.0_f32, color::BORDER);
    v.window_shadow = egui::epaint::Shadow { offset: egui::vec2(0.0, 8.0), blur: 24.0, spread: 0.0, color: Color32::from_black_alpha(28) };
    v.popup_shadow = v.window_shadow;
    v.selection.bg_fill = color::ACCENT_SOFT;
    v.selection.stroke = Stroke::new(1.0_f32, color::ACCENT);
    v.hyperlink_color = color::ACCENT;

    let rounding = Rounding::same(8.0);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.rounding = rounding;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, color::BORDER);
    v.widgets.inactive.weak_bg_fill = color::SURFACE_STRONG;
    v.widgets.inactive.bg_fill = color::SURFACE_STRONG;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, color::FIELD_BORDER);
    v.widgets.hovered.weak_bg_fill = color::ACCENT_SOFT;
    v.widgets.hovered.bg_fill = color::ACCENT_SOFT;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, color::ACCENT);
    v.widgets.active.weak_bg_fill = color::ACCENT;
    v.widgets.active.bg_fill = color::ACCENT;
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, color::WHITE);
    ctx.set_visuals(v);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(7.0, 4.0);
    style.spacing.button_padding = egui::vec2(9.0, 2.0);
    style.spacing.interact_size.y = 24.0;
    style.spacing.window_margin = egui::Margin::same(10.0);
    style.spacing.menu_margin = egui::Margin::same(6.0);
    style.spacing.scroll.bar_width = 8.0;
    style.text_styles.insert(TextStyle::Heading, FontId::proportional(19.0));
    style.text_styles.insert(TextStyle::Body, FontId::proportional(13.5));
    style.text_styles.insert(TextStyle::Button, FontId::proportional(13.5));
    style.text_styles.insert(TextStyle::Small, FontId::proportional(11.5));
    style.text_styles.insert(TextStyle::Monospace, FontId::monospace(12.5));
    ctx.set_style(style);
    // The fields and the menus have an outline, so the user sees that they can be edited (the window may use the light or the dark theme of
    // egui: both get it).
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        ctx.style_mut_of(theme, |style| {
            style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, color::FIELD_BORDER);
            style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, color::ACCENT);
        });
    }
}
