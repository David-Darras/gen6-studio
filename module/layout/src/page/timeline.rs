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

//! The animation bar under the screen: the choice of an animation, the buttons Play, Pause and Stop, the frame, and the timeline with
//! the keys of every pane and material that the animation changes.

use super::{Open, HISTORY};
use crate::bclan::{self, Bclan, Key};
use sango_ui::theme::color;
use sango_ui::{egui, widget};

/// How many frames in a second: the menus of the game run at 60.
const RATE: f32 = 60.0;

/// What the animation bar shows now.
pub(super) struct Play {
    /// The frame that the screen shows.
    pub frame: f32,
    pub playing: bool,
    pub speed: f32,
    /// True to start again at the end, also for an animation that does not loop.
    pub repeat: bool,
}

impl Default for Play {
    fn default() -> Self {
        Play { frame: 0.0, playing: false, speed: 1.0, repeat: false }
    }
}

/// The names of the animation files of the bundle.
pub(super) fn animation_names(open: &Open) -> Vec<String> {
    let mut names: Vec<String> = open.bundle.darc.files.iter().filter_map(|f| f.path.rsplit('/').next()).filter(|n| n.ends_with(".bclan")).map(String::from).collect();
    names.sort();
    names
}

/// The animation that is shown, read from the bundle.
pub(super) fn current(open: &Open) -> Option<(String, Bclan)> {
    let name = open.animation.clone()?;
    let file = open.bundle.darc.find(&name)?;
    Bclan::parse(&file.data).ok().map(|a| (name, a))
}

/// Moves the frame on when the animation plays. Gives true while it goes on (the screen must be drawn again).
pub(super) fn advance(open: &mut Open, dt: f32) -> bool {
    let Some((_, anim)) = current(open) else {
        open.play.playing = false;
        return false;
    };
    if !open.play.playing {
        return false;
    }
    let frames = anim.frames() as f32;
    open.play.frame += dt * RATE * open.play.speed;
    if frames <= 0.0 {
        open.play.frame = 0.0;
    } else if open.play.frame >= frames {
        if anim.looped() || open.play.repeat {
            open.play.frame %= frames;
        } else {
            open.play.frame = frames;
            open.play.playing = false;
        }
    }
    open.play.playing
}

/// What is on a line of the timeline: the keys of one kind of change of one track, grouped by frame.
struct Row {
    label: String,
    groups: Vec<(f32, Vec<Key>)>,
}

fn rows(anim: &Bclan) -> Vec<Row> {
    let mut out = Vec::new();
    for track in &anim.tracks {
        let mut kinds: Vec<[u8; 4]> = Vec::new();
        for c in &track.channels {
            if !kinds.contains(&c.kind) {
                kinds.push(c.kind);
            }
        }
        for kind in kinds {
            let mut groups: Vec<(f32, Vec<Key>)> = Vec::new();
            for c in track.channels.iter().filter(|c| c.kind == kind) {
                for key in &c.keys {
                    let f = anim.frame(key);
                    match groups.iter_mut().find(|(g, _)| (g - f).abs() < 0.01) {
                        Some((_, keys)) => keys.push(*key),
                        None => groups.push((f, vec![*key])),
                    }
                }
            }
            out.push(Row { label: format!("{} · {}", track.name, short_kind(&kind)), groups });
        }
    }
    out
}

fn short_kind(kind: &[u8; 4]) -> &'static str {
    match kind {
        b"CLPA" => "place",
        b"CLVI" => "visible",
        b"CLVC" => "corner colors",
        b"CLMC" => "material colors",
        b"CLTS" => "image matrix",
        b"CLTP" => "image",
        _ => "other",
    }
}

/// The bar. `names` are the animation files of the bundle.
pub(super) fn bar(ui: &mut egui::Ui, open: &mut Open) {
    let names = animation_names(open);
    ui.horizontal_wrapped(|ui| {
        ui.label(widget::title("Animation"));
        let shown = open.animation.as_deref().map(|n| n.trim_end_matches(".bclan").to_string()).unwrap_or_else(|| "No animation".to_string());
        let before = open.animation.clone();
        let combo = sango_ui::menu::ComboBox::from_id_salt("layout_animation_menu").selected_text(shown).width(260.0).show_ui(ui, |ui| {
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                if sango_ui::widget::menu_row(ui, open.animation.is_none(), "No animation").clicked() {
                    open.animation = None;
                }
                for name in &names {
                    if sango_ui::widget::menu_row(ui, open.animation.as_deref() == Some(name.as_str()), name.trim_end_matches(".bclan")).clicked() {
                        open.animation = Some(name.clone());
                    }
                }
            });
        });
        let mut at = open.animation.as_ref().and_then(|n| names.iter().position(|x| x == n)).map(|i| i + 1).unwrap_or(0);
        let mut all: Vec<usize> = vec![0];
        all.extend(1..=names.len());
        if sango_ui::focus::combo_arrows(ui, &combo.response, &mut at, &all) {
            open.animation = at.checked_sub(1).and_then(|i| names.get(i)).cloned();
        }
        if open.animation != before {
            open.play.frame = 0.0;
            open.play.playing = false;
        }
        let Some((name, mut anim)) = current(open) else {
            ui.label(widget::hint("Choose an animation to see the screen at each of its frames."));
            return;
        };
        let frames = anim.frames() as f32;
        if widget::button(ui, "⏮ First") {
            open.play.frame = 0.0;
        }
        let label = if open.play.playing { "⏸ Pause" } else { "▶ Play" };
        if widget::button(ui, label) {
            if !open.play.playing && frames > 0.0 && open.play.frame >= frames {
                open.play.frame = 0.0;
            }
            open.play.playing = !open.play.playing;
        }
        if widget::button(ui, "⏹ Stop") {
            open.play.playing = false;
            open.play.frame = 0.0;
        }
        ui.label("Frame");
        let mut frame = open.play.frame;
        if widget::decimal(ui, &mut frame, 1.0, 0.0..=frames.max(0.0)).changed() {
            open.play.frame = frame.clamp(0.0, frames.max(0.0));
            open.play.playing = false;
        }
        ui.label(widget::hint(&format!("of {frames}")));
        let mut repeat = open.play.repeat || anim.looped();
        if widget::checkbox(ui, &mut repeat, "Repeat").on_hover_text("Plays again from the start. The Loops setting of the animation is on the Animations tab.").changed() {
            open.play.repeat = repeat;
        }
        let speeds = [0.25_f32, 0.5, 1.0, 2.0];
        let mut speed_at = speeds.iter().position(|s| (*s - open.play.speed).abs() < 0.01).unwrap_or(2);
        let combo = sango_ui::menu::ComboBox::from_id_salt("layout_animation_speed").selected_text(format!("Speed ×{}", speeds[speed_at])).width(100.0).show_ui(ui, |ui| {
            for (i, s) in speeds.iter().enumerate() {
                if sango_ui::widget::menu_row(ui, speed_at == i, format!("×{s}")).clicked() {
                    speed_at = i;
                }
            }
        });
        let all: Vec<usize> = (0..speeds.len()).collect();
        sango_ui::focus::combo_arrows(ui, &combo.response, &mut speed_at, &all);
        open.play.speed = speeds[speed_at];
        let _ = (&name, &mut anim);
    });
    timeline(ui, open);
}

/// The timeline: a ruler with the frame, and a line for each pane or material that the animation changes. A click on the ruler goes to
/// a frame; a key (a diamond) is dragged to another frame.
fn timeline(ui: &mut egui::Ui, open: &mut Open) {
    let Some((name, mut anim)) = current(open) else {
        return;
    };
    let frames = (anim.frames() as f32).max(1.0);
    let all_rows = rows(&anim);
    if all_rows.is_empty() {
        ui.label(widget::hint("This animation changes nothing."));
        return;
    }
    let (label_width, ruler_height, row_height) = (190.0_f32, 18.0_f32, 18.0_f32);
    let mut changed = false;
    egui::ScrollArea::vertical().id_salt("layout_timeline").max_height(150.0).auto_shrink([false, true]).show(ui, |ui| {
        let width = ui.available_width().max(label_width + 120.0);
        let (rect, ruler) = ui.allocate_exact_size(egui::vec2(width, ruler_height + row_height * all_rows.len() as f32), egui::Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        let (left, right) = (rect.left() + label_width, rect.right() - 12.0);
        let x_of = |f: f32| left + f / frames * (right - left);
        let frame_of = |x: f32| ((x - left) / (right - left) * frames).clamp(0.0, frames);
        painter.rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
        // The ruler.
        let step = if frames <= 60.0 {
            1.0
        } else if frames <= 300.0 {
            10.0
        } else {
            60.0
        };
        let mut f = 0.0;
        while f <= frames + 0.001 {
            let x = x_of(f);
            painter.line_segment([egui::pos2(x, rect.top() + ruler_height - 6.0), egui::pos2(x, rect.top() + ruler_height)], egui::Stroke::new(1.0_f32, color::muted()));
            if step > 1.0 || frames <= 20.0 || f % 5.0 == 0.0 {
                painter.text(egui::pos2(x + 2.0, rect.top()), egui::Align2::LEFT_TOP, format!("{f}"), egui::FontId::proportional(10.0), color::muted());
            }
            f += step;
        }
        if ruler.clicked() || ruler.dragged() {
            if let Some(pos) = ruler.interact_pointer_pos() {
                if pos.y < rect.top() + ruler_height + 2.0 || ruler.clicked() {
                    open.play.frame = frame_of(pos.x).round();
                    open.play.playing = false;
                }
            }
        }
        // The lines.
        for (r, row) in all_rows.iter().enumerate() {
            let top = rect.top() + ruler_height + r as f32 * row_height;
            if r % 2 == 1 {
                painter.rect_filled(egui::Rect::from_min_max(egui::pos2(rect.left(), top), egui::pos2(rect.right(), top + row_height)), 0.0, egui::Color32::from_white_alpha(6));
            }
            let text: String = if row.label.chars().count() > 30 { format!("{}…", row.label.chars().take(29).collect::<String>()) } else { row.label.clone() };
            painter.text(egui::pos2(rect.left() + 4.0, top + row_height / 2.0), egui::Align2::LEFT_CENTER, text, egui::FontId::proportional(12.0), ui.visuals().text_color());
            let y = top + row_height / 2.0;
            painter.line_segment([egui::pos2(left, y), egui::pos2(right, y)], egui::Stroke::new(1.0_f32, egui::Color32::from_white_alpha(20)));
            for (g, (frame, keys)) in row.groups.iter().enumerate() {
                let center = egui::pos2(x_of(*frame), y);
                let hit = egui::Rect::from_center_size(center, egui::vec2(12.0, 14.0));
                let id = egui::Id::new(("layout_key", &name, r, g));
                let response = ui.interact(hit, id, egui::Sense::drag());
                if response.dragged() {
                    if let Some(pos) = response.interact_pointer_pos() {
                        let target = frame_of(pos.x).round();
                        if (target - *frame).abs() > 0.4 {
                            for key in keys {
                                anim.set_frame(key, target);
                            }
                            changed = true;
                        }
                    }
                }
                let (fill, size) = if response.dragged() || response.hovered() { (color::amber(), 6.5) } else { (color::ACCENT, 5.5) };
                let diamond = vec![center + egui::vec2(0.0, -size), center + egui::vec2(size, 0.0), center + egui::vec2(0.0, size), center + egui::vec2(-size, 0.0)];
                painter.add(egui::Shape::convex_polygon(diamond, fill, egui::Stroke::new(1.0_f32, egui::Color32::WHITE)));
                response.on_hover_text(format!("Frame {frame}. Drag to change it."));
            }
        }
        // The frame that the screen shows.
        let x = x_of(open.play.frame.clamp(0.0, frames));
        painter.line_segment([egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())], egui::Stroke::new(1.5_f32, color::ROSE));
    });
    if changed {
        if !open.edit_open {
            let snapshot = open.snapshot();
            open.undo.push(snapshot);
            if open.undo.len() > HISTORY {
                open.undo.remove(0);
            }
            open.redo.clear();
            open.edit_open = true;
        }
        open.bundle.darc.replace(&name, anim.to_bytes());
        open.dirty = true;
    }
    let _ = bclan::kind_name;
}
