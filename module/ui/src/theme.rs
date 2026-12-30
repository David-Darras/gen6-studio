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

use eframe::egui::{self, Color32, Rounding, Stroke};

/// The colors of the application. The light mode has a white background, the dark mode a dark blue one. Both have the same indigo.
/// The colors that change with the mode are functions; the others are constants.
pub mod color {
    use super::Color32;
    use std::sync::atomic::{AtomicBool, Ordering};

    static DARK: AtomicBool = AtomicBool::new(false);

    /// true in the dark mode.
    pub fn is_dark() -> bool {
        DARK.load(Ordering::Relaxed)
    }

    /// Chooses the dark mode (true) or the light mode (false). Call `apply_mode` after it, so that the window uses it.
    pub fn set_dark(dark: bool) {
        DARK.store(dark, Ordering::Relaxed);
    }

    /// The color of the light mode, or the one of the dark mode.
    fn pick(light: Color32, dark: Color32) -> Color32 {
        if is_dark() {
            dark
        } else {
            light
        }
    }

    /// White, for a text on a colored button and for the handles. It does not change with the mode.
    pub const WHITE: Color32 = Color32::from_rgb(255, 255, 255);
    /// The background of the pages.
    pub fn bg() -> Color32 {
        pick(WHITE, Color32::from_rgb(17, 19, 30))
    }
    /// Side bars and panels.
    pub fn surface() -> Color32 {
        pick(Color32::from_rgb(246, 247, 252), Color32::from_rgb(24, 27, 41))
    }
    /// A button at rest, a field.
    pub fn surface_strong() -> Color32 {
        pick(Color32::from_rgb(237, 240, 248), Color32::from_rgb(36, 40, 59))
    }
    /// The outline of a field that can be edited (a number box, a text box).
    pub fn field_border() -> Color32 {
        pick(Color32::from_rgb(176, 183, 208), Color32::from_rgb(84, 91, 124))
    }
    pub fn border() -> Color32 {
        pick(Color32::from_rgb(225, 229, 240), Color32::from_rgb(46, 51, 74))
    }
    pub fn text() -> Color32 {
        pick(Color32::from_rgb(28, 32, 48), Color32::from_rgb(230, 232, 242))
    }
    pub fn muted() -> Color32 {
        pick(Color32::from_rgb(110, 118, 140), Color32::from_rgb(142, 150, 175))
    }
    /// The main color: indigo. It is the same in both modes.
    pub const ACCENT: Color32 = Color32::from_rgb(79, 70, 229);
    pub fn accent_soft() -> Color32 {
        pick(Color32::from_rgb(238, 236, 254), Color32::from_rgb(45, 43, 94))
    }
    pub const TEAL: Color32 = Color32::from_rgb(20, 184, 166);
    /// The color of a warning. It is dark enough to be read as a text on white; the dark mode has a lighter one.
    pub fn amber() -> Color32 {
        pick(Color32::from_rgb(180, 83, 9), Color32::from_rgb(245, 158, 11))
    }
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

/// Gives the window the fonts and the colors of the current mode.
pub fn apply(ctx: &egui::Context) {
    add_system_fonts(ctx);
    apply_mode(ctx);
}

/// Gives the window the colors of the current mode (see `color::set_dark`). Only the colors change: the sizes of the texts and the spaces are the ones of egui.
pub fn apply_mode(ctx: &egui::Context) {
    // egui has one style for each theme and, by default, follows the theme of the system, which it only knows at the first frame.
    // The theme is fixed to the mode of the application first: the colors below go to the style that is shown.
    ctx.set_theme(if color::is_dark() { egui::Theme::Dark } else { egui::Theme::Light });
    let mut v = if color::is_dark() { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = color::bg();
    v.window_fill = color::bg();
    v.extreme_bg_color = color::bg();
    v.faint_bg_color = color::surface();
    v.override_text_color = Some(color::text());
    v.window_rounding = Rounding::same(12.0);
    v.menu_rounding = Rounding::same(10.0);
    v.window_stroke = Stroke::new(1.0_f32, color::border());
    v.window_shadow = egui::epaint::Shadow { offset: egui::vec2(0.0, 8.0), blur: 24.0, spread: 0.0, color: Color32::from_black_alpha(if color::is_dark() { 90 } else { 28 }) };
    v.popup_shadow = v.window_shadow;
    v.selection.bg_fill = color::accent_soft();
    v.selection.stroke = Stroke::new(1.0_f32, color::ACCENT);
    v.hyperlink_color = color::ACCENT;

    let rounding = Rounding::same(8.0);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.rounding = rounding;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, color::border());
    v.widgets.inactive.weak_bg_fill = color::surface_strong();
    v.widgets.inactive.bg_fill = color::surface_strong();
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, color::field_border());
    v.widgets.hovered.weak_bg_fill = color::accent_soft();
    v.widgets.hovered.bg_fill = color::accent_soft();
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, color::ACCENT);
    v.widgets.active.weak_bg_fill = color::ACCENT;
    v.widgets.active.bg_fill = color::ACCENT;
    // egui draws a bold text without a color of its own with this color: white would hide it in the light mode.
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, color::text());
    ctx.set_visuals(v);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first frame of the application: the colors are given before the window knows the theme of the system, which arrives
    /// with the first input. The window must have the colors of the mode of the application, not of the system, and the sizes of egui.
    #[test]
    fn first_frame_has_the_colors_of_the_mode() {
        for (dark, system) in [(true, egui::Theme::Light), (false, egui::Theme::Dark), (true, egui::Theme::Dark), (false, egui::Theme::Light)] {
            color::set_dark(dark);
            let ctx = egui::Context::default();
            apply_mode(&ctx);
            let input = egui::RawInput { system_theme: Some(system), ..Default::default() };
            let _ = ctx.run(input, |ctx| {
                let style = ctx.style();
                assert_eq!(style.visuals.dark_mode, dark, "dark: {dark}, system: {system:?}");
                assert_eq!(style.visuals.override_text_color, Some(color::text()), "dark: {dark}, system: {system:?}");
                assert_eq!(style.visuals.panel_fill, color::bg(), "dark: {dark}, system: {system:?}");
                assert_eq!(style.visuals.strong_text_color(), color::text(), "a bold text shows on the background, dark: {dark}");
                assert_eq!(style.spacing, egui::Style::default().spacing);
                assert_eq!(style.text_styles, egui::Style::default().text_styles);
            });
        }
        color::set_dark(false);
    }
}
