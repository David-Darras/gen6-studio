//! The landmarks of the 3D view, as a 3D modeller has them: the three axes through the origin (the tile 0, 0 at the height 0), the small compass in the corner that
//! shows where they point (a click looks along one), and the views along an axis that a drag with Alt asks for. X is red, Y is green
//! and goes up, Z is blue.

use std::f32::consts::{FRAC_PI_2, PI};

use eframe::egui;
use glam::{Vec3, Vec4};

use super::Viewer;

/// The pitch of the view from above (a hair less than a quarter: the camera still knows where the north is).
pub(super) const TOP_PITCH: f32 = 1.5707;

const COLORS: [egui::Color32; 3] = [egui::Color32::from_rgb(246, 54, 82), egui::Color32::from_rgb(137, 201, 43), egui::Color32::from_rgb(44, 143, 255)];
const NAMES: [&str; 3] = ["X", "Y", "Z"];
const AXES: [Vec3; 3] = [Vec3::X, Vec3::Y, Vec3::Z];
/// How far the axes go from the origin, in game units: farther than the largest world.
const LENGTH: f32 = 30000.0;
/// The length of a drag with Alt that snaps the view.
const SNAP_DRAG: f32 = 30.0;

/// The directions of the screen for a camera: to the right, up, and toward the one who looks.
fn basis(yaw: f32, pitch: f32) -> (Vec3, Vec3, Vec3) {
    let toward = Vec3::new(pitch.cos() * yaw.cos(), pitch.sin(), pitch.cos() * yaw.sin());
    let right = Vec3::new(yaw.sin(), 0.0, -yaw.cos());
    (right, toward.cross(right), toward)
}

/// The yaw and the pitch of the view that looks from the side `sign` of an axis. The views from above keep the closest quarter.
fn along(axis: usize, sign: f32, yaw: f32) -> (f32, f32) {
    match axis {
        0 => (if sign > 0.0 { 0.0 } else { PI }, 0.0),
        2 => (sign * FRAC_PI_2, 0.0),
        _ => ((yaw / FRAC_PI_2).round() * FRAC_PI_2, TOP_PITCH),
    }
}

/// The view along an axis that a drag with Alt asks for: to a side, the next side that way; down, the view from above; up, the view
/// from the side.
fn snapped(yaw: f32, pitch: f32, drag: egui::Vec2) -> (f32, f32) {
    let quarters = yaw / FRAC_PI_2;
    let on_quarter = (quarters - quarters.round()).abs() < 0.02;
    let (top, level) = (pitch > 1.5, pitch.abs() < 0.02);
    if drag.x.abs() >= drag.y.abs() {
        // The same way as a drag that turns the view.
        let way = if drag.x > 0.0 { -1.0 } else { 1.0 };
        let next = if on_quarter && (top || level) {
            quarters.round() + way
        } else if on_quarter {
            quarters.round()
        } else if way < 0.0 {
            quarters.floor()
        } else {
            quarters.ceil()
        };
        (next * FRAC_PI_2, if top { TOP_PITCH } else { 0.0 })
    } else {
        (quarters.round() * FRAC_PI_2, if drag.y > 0.0 { TOP_PITCH } else { 0.0 })
    }
}

impl Viewer {
    /// Gives the keyboard focus to the 3D view when the page opens and after each click: no button or list keeps it, so Enter
    /// and the arrows never act on one of them by surprise. Tab still walks the widgets.
    pub(super) fn keep_keys_on_view(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        let view = egui::Id::new("world_map_view");
        gen6_ui::widget::register_focusable(ui, view, rect);
        let pass = ui.ctx().cumulative_pass_nr();
        let entered = self.view_pass.is_none_or(|last| last + 2 < pass);
        self.view_pass = Some(pass);
        if entered || self.modal.is_some() || ui.input(|i| i.pointer.any_released()) {
            gen6_ui::widget::set_active_id(ui, view);
        }
    }

    /// Turns the view around the map with a drag.
    pub(super) fn orbit(&mut self, drag: egui::Vec2) {
        self.yaw -= drag.x * 0.006;
        self.pitch = (self.pitch + drag.y * 0.006).clamp(0.04, 1.52);
        self.ortho = false;
        self.cam_goal = None;
    }

    /// Goes to a view along an axis: without perspective, so that what is aligned looks aligned.
    fn axis_view(&mut self, (yaw, pitch): (f32, f32)) {
        self.go_to_view(None, Some(yaw), Some(pitch));
        self.ortho = true;
    }

    /// The drag of the middle button with Alt: one snap for each drag.
    pub(super) fn snap_input(&mut self, response: &egui::Response, held: bool) {
        if !held {
            self.snap_drag = None;
            return;
        }
        let (drag, done) = self.snap_drag.get_or_insert((egui::Vec2::ZERO, false));
        *drag += response.drag_delta();
        if !*done && drag.length() > SNAP_DRAG {
            *done = true;
            let drag = *drag;
            let to = snapped(self.yaw, self.pitch, drag);
            self.axis_view(to);
        }
    }

    /// The place of the tile (0, 0) at the height 0, from the open block: the tiles of the map as the status bar counts them. Without a
    /// map, the tiles of the open block.
    pub(super) fn tile_origin(&self) -> Vec3 {
        let (column, row) = self.ev.at().map_or((0, 0), |at| (at.column, at.row));
        Vec3::new(crate::events::tile_to_local(0.0, column), 0.0, crate::events::tile_to_local(0.0, row))
    }

    /// The axes through the origin, and the origin of the selection.
    pub(super) fn axes_overlay(&self, painter: &egui::Painter, rect: egui::Rect) {
        let painter = painter.with_clip_rect(rect);
        let screen = |clip: Vec4| rect.min + egui::vec2((clip.x / clip.w + 1.0) / 2.0 * rect.width(), (1.0 - clip.y / clip.w) / 2.0 * rect.height());
        let origin = self.tile_origin();
        for (axis, color) in AXES.into_iter().zip(COLORS) {
            let (mut a, mut b) = (self.matrix * (origin - axis * LENGTH).extend(1.0), self.matrix * (origin + axis * LENGTH).extend(1.0));
            // The part of the line that is behind the camera is cut.
            const NEAR: f32 = 0.01;
            if a.w < NEAR && b.w < NEAR {
                continue;
            }
            if a.w < NEAR {
                a += (b - a) * ((NEAR - a.w) / (b.w - a.w));
            }
            if b.w < NEAR {
                b += (a - b) * ((NEAR - b.w) / (a.w - b.w));
            }
            painter.line_segment([screen(a), screen(b)], egui::Stroke::new(1.5_f32, color.gamma_multiply(0.75)));
        }
        let dot = |p: Vec3, fill: egui::Color32| {
            let clip = self.matrix * p.extend(1.0);
            if clip.w > 0.0 {
                painter.circle(screen(clip), 4.0, fill, egui::Stroke::new(1.0_f32, egui::Color32::BLACK));
            }
        };
        dot(origin, egui::Color32::WHITE);
        if let Some(pivot) = self.pivot() {
            dot(Vec3::from(pivot), egui::Color32::from_rgb(255, 160, 40));
        }
    }

    /// The compass in the corner of the view. A click on the end of an axis looks from that side; a drag turns the view.
    pub(super) fn compass(&mut self, ctx: &egui::Context, rect: egui::Rect) {
        egui::Area::new(egui::Id::new("axis_compass")).fixed_pos(rect.right_top() + egui::vec2(-100.0, 52.0)).order(egui::Order::Foreground).show(ctx, |ui| {
            let (area, response) = ui.allocate_exact_size(egui::vec2(90.0, 90.0), egui::Sense::click_and_drag());
            let (center, painter) = (area.center(), ui.painter());
            if response.hovered() || response.dragged() {
                painter.circle_filled(center, 45.0, egui::Color32::from_white_alpha(30));
            }
            let (right, up, toward) = basis(self.yaw, self.pitch);
            // The six ends, the far ones first: (axis, sign, place on the screen, depth).
            let mut ends: Vec<(usize, f32, egui::Pos2, f32)> = (0..3)
                .flat_map(|axis| [1.0_f32, -1.0].map(move |sign| (axis, sign)))
                .map(|(axis, sign)| {
                    let d = AXES[axis] * sign;
                    (axis, sign, center + egui::vec2(d.dot(right), -d.dot(up)) * 34.0, d.dot(toward))
                })
                .collect();
            ends.sort_by(|a, b| a.3.total_cmp(&b.3));
            let under = response.hover_pos().and_then(|p| ends.iter().rposition(|e| e.2.distance(p) <= 11.0));
            for (i, &(axis, sign, at, _)) in ends.iter().enumerate() {
                let color = COLORS[axis];
                let grow = if under == Some(i) { 1.5 } else { 0.0 };
                if sign > 0.0 {
                    painter.line_segment([center, at], egui::Stroke::new(2.0_f32, color));
                    painter.circle_filled(at, 9.0 + grow, color);
                    painter.text(at, egui::Align2::CENTER_CENTER, NAMES[axis], egui::FontId::proportional(12.0), egui::Color32::BLACK);
                } else {
                    painter.circle(at, 8.0 + grow, color.gamma_multiply(0.35), egui::Stroke::new(1.5_f32, color));
                }
            }
            if response.dragged_by(egui::PointerButton::Primary) || response.dragged_by(egui::PointerButton::Middle) {
                self.orbit(response.drag_delta());
                ui.ctx().request_repaint();
            } else if response.clicked() {
                if let Some(&(axis, sign, ..)) = under.and_then(|i| ends.get(i)) {
                    let to = along(axis, sign, self.yaw);
                    self.axis_view(to);
                    ui.ctx().request_repaint();
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3
    }

    #[test]
    fn with_the_north_up_the_axis_x_goes_right_and_the_height_goes_up() {
        let (right, up, toward) = basis(FRAC_PI_2, 0.0);
        assert!(right.distance(Vec3::X) < 1e-3 && up.distance(Vec3::Y) < 1e-3 && toward.distance(Vec3::Z) < 1e-3);
    }

    #[test]
    fn a_drag_with_alt_goes_to_the_next_axis() {
        // From a free view, down is the view from above and a side is the closest side that way.
        assert!(near(snapped(1.2, 0.7, egui::vec2(0.0, 40.0)), (FRAC_PI_2, TOP_PITCH)));
        assert!(near(snapped(1.2, 0.7, egui::vec2(40.0, 0.0)), (0.0, 0.0)));
        assert!(near(snapped(1.2, 0.7, egui::vec2(-40.0, 0.0)), (FRAC_PI_2, 0.0)));
        // From a side, the next side; from above, the map turns by a quarter.
        assert!(near(snapped(FRAC_PI_2, 0.0, egui::vec2(-40.0, 0.0)), (PI, 0.0)));
        assert!(near(snapped(FRAC_PI_2, TOP_PITCH, egui::vec2(40.0, 0.0)), (0.0, TOP_PITCH)));
    }
}
