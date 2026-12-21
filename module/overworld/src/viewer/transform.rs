//! Move, turn and resize the selection with the pointer, as a 3D modeller does it: a key starts, the pointer changes the objects, a
//! click confirms and Escape cancels. X, Y and Z keep one axis (Y is the height).

use std::f32::consts::{FRAC_1_SQRT_2, PI, TAU};

use eframe::egui;
use glam::{Vec3, Vec4};

use super::{Action, Frame, Viewer, BLOCK_HALF, TILE};
use crate::editor::Instance;

/// The smallest and the largest size of an object (1: as in the game).
pub(super) const SMALLEST: f32 = 0.1;
pub(super) const LARGEST: f32 = 10.0;
/// Above this number of triangles, the preview shows the box of the selection, not its shape.
const PREVIEW_TRIANGLES: usize = 6000;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Kind {
    Move,
    Turn,
    Size,
}

impl Kind {
    pub(super) fn name(self) -> &'static str {
        match self {
            Kind::Move => "Move",
            Kind::Turn => "Rotate",
            Kind::Size => "Resize",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Change {
    Move([f32; 3]),
    Turn(f32),
    Size([f32; 3]),
}

impl Change {
    fn none(kind: Kind) -> Change {
        match kind {
            Kind::Move => Change::Move([0.0; 3]),
            Kind::Turn => Change::Turn(0.0),
            Kind::Size => Change::Size([1.0; 3]),
        }
    }

    /// Where a point of the selection goes. `pivot` is the centre of the selection seen from above, at its lowest height.
    pub(super) fn point(self, p: [f32; 3], pivot: [f32; 3]) -> [f32; 3] {
        match self {
            Change::Move(d) => std::array::from_fn(|a| p[a] + d[a]),
            Change::Turn(angle) => {
                let (sin, cos) = angle.sin_cos();
                let (x, z) = (p[0] - pivot[0], p[2] - pivot[2]);
                [pivot[0] + cos * x - sin * z, p[1], pivot[2] + sin * x + cos * z]
            }
            Change::Size(s) => std::array::from_fn(|a| pivot[a] + (p[a] - pivot[a]) * s[a]),
        }
    }

    /// This change, then `more` of the same kind.
    fn and(self, more: Change) -> Change {
        match (self, more) {
            (Change::Move(a), Change::Move(b)) => Change::Move(std::array::from_fn(|i| a[i] + b[i])),
            (Change::Turn(a), Change::Turn(b)) => Change::Turn((a + b + PI).rem_euclid(TAU) - PI),
            (Change::Size(a), Change::Size(b)) => Change::Size(std::array::from_fn(|i| (a[i] * b[i]).clamp(SMALLEST, LARGEST))),
            _ => self,
        }
    }

    /// The point that goes to `p`: the change the other way round.
    fn point_before(self, p: [f32; 3], pivot: [f32; 3]) -> [f32; 3] {
        match self {
            Change::Move(d) => Change::Move([-d[0], -d[1], -d[2]]).point(p, pivot),
            Change::Turn(angle) => Change::Turn(-angle).point(p, pivot),
            Change::Size(s) => Change::Size([1.0 / s[0], 1.0 / s[1], 1.0 / s[2]]).point(p, pivot),
        }
    }
}

/// One piece after a change. `middle` is the centre of the piece seen from above, at its lowest height, and `pivot` the same for the
/// whole selection.
pub(super) fn changed(instance: &Instance, middle: [f32; 3], pivot: [f32; 3], change: Change) -> Instance {
    let mut next = instance.clone();
    match change {
        Change::Move(_) => {}
        Change::Turn(angle) => next.yaw = (instance.yaw + angle + PI).rem_euclid(TAU) - PI,
        Change::Size(factor) => {
            // The size is kept along the axes of the object: a quarter turn swaps width and depth.
            let swap = |v: [f32; 3]| if instance.yaw.sin().abs() > FRAC_1_SQRT_2 { [v[2], v[1], v[0]] } else { v };
            let own = swap(factor);
            next.scale = std::array::from_fn(|a| (instance.scale[a] * own[a]).clamp(SMALLEST, LARGEST));
            // The factor that the limits let through, to move the centre by the same amount.
            let real = swap(std::array::from_fn(|a| next.scale[a] / instance.scale[a]));
            for a in 0..3 {
                next.offset[a] += (middle[a] - pivot[a]) * (real[a] - 1.0);
            }
            return next;
        }
    }
    let moved = change.point(middle, pivot);
    for a in 0..3 {
        next.offset[a] += moved[a] - middle[a];
    }
    next
}

/// A change that the pointer is making.
pub(super) struct Modal {
    pub(super) kind: Kind,
    axis: Option<usize>,
    /// The pointer when it first came over the map.
    start: Option<egui::Pos2>,
    /// The last place of the pointer, and the place that counts: with Shift it goes ten times slower than the pointer.
    last: egui::Pos2,
    slowed: egui::Pos2,
    /// The value that is typed: it replaces what the pointer and the arrows ask.
    typed: String,
    /// What the pointer asks, and what the arrows added to it.
    pointer: Change,
    keys: Change,
    pub(super) change: Change,
}

/// What one press of an arrow adds to a change: one tile, 15 degrees or 10 %. With Shift, the move and the turn are finer. Page up
/// and Page down change the height, as Up and Down do when the move keeps the axis Y.
fn step(kind: Kind, axis: Option<usize>, key: egui::Key, fine: bool) -> Option<Change> {
    use egui::Key;
    let sign = match key {
        Key::ArrowRight | Key::ArrowUp | Key::PageUp => 1.0,
        Key::ArrowLeft | Key::ArrowDown | Key::PageDown => -1.0,
        _ => return None,
    };
    let sideways = matches!(key, Key::ArrowLeft | Key::ArrowRight);
    Some(match kind {
        Kind::Move => {
            let length = if fine { 2.0 } else { TILE };
            if matches!(key, Key::PageUp | Key::PageDown) || (axis == Some(1) && !sideways) {
                Change::Move([0.0, sign * 2.0, 0.0])
            } else if sideways {
                Change::Move([sign * length, 0.0, 0.0])
            } else {
                // Up goes to the north, where Z is smaller.
                Change::Move([0.0, 0.0, -sign * length])
            }
        }
        // Right turns the same way as the pointer that goes around to the right.
        Kind::Turn => Change::Turn(sign * if fine { 1.0_f32 } else { 15.0 }.to_radians()),
        Kind::Size => {
            let factor = 1.0 + sign * 0.1;
            Change::Size(std::array::from_fn(|a| if axis.map_or(true, |only| only == a) { factor } else { 1.0 }))
        }
    })
}

/// The change of a typed value: tiles for a move (the height for the axis Y), degrees for a turn, and how many times bigger for a size.
/// A move without an axis goes along X.
fn typed_change(kind: Kind, axis: Option<usize>, text: &str) -> Option<Change> {
    let value: f32 = text.parse().ok().filter(|v: &f32| v.is_finite())?;
    Some(match kind {
        Kind::Move => {
            let axis = axis.unwrap_or(0);
            let length = if axis == 1 { value } else { value * TILE };
            Change::Move(std::array::from_fn(|a| if a == axis { length } else { 0.0 }))
        }
        Kind::Turn => Change::Turn((value.to_radians() + PI).rem_euclid(TAU) - PI),
        Kind::Size => {
            let factor = value.clamp(SMALLEST, LARGEST);
            Change::Size(std::array::from_fn(|a| if axis.map_or(true, |only| only == a) { factor } else { 1.0 }))
        }
    })
}

/// The character that a key types in a value. The digits are read from the place of the key too: on a French keyboard the top row
/// types them only with Shift.
fn character(key: egui::Key, physical: Option<egui::Key>) -> Option<char> {
    use egui::Key;
    const DIGITS: [Key; 10] = [Key::Num0, Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
    let digit = |k: Key| DIGITS.iter().position(|&d| d == k).and_then(|i| char::from_digit(i as u32, 10));
    physical.and_then(digit).or_else(|| digit(key)).or(match key {
        Key::Minus => Some('-'),
        Key::Period | Key::Comma => Some('.'),
        _ => None,
    })
}

/// What the keys ask of the change in progress.
pub(super) enum End {
    Confirm,
    Cancel,
}

impl Viewer {
    /// The centre of the selection seen from above, at its lowest height.
    pub(super) fn pivot(&self) -> Option<[f32; 3]> {
        self.selection_box().map(|(low, high)| [(low[0] + high[0]) / 2.0, low[1], (low[2] + high[2]) / 2.0])
    }

    pub(super) fn start_modal(&mut self, kind: Kind) {
        if self.selected.is_empty() {
            self.status = "Select an object first.".into();
            return;
        }
        self.placing = false;
        let none = Change::none(kind);
        self.modal = Some(Modal { kind, axis: None, start: None, last: egui::Pos2::ZERO, slowed: egui::Pos2::ZERO, typed: String::new(), pointer: none, keys: none, change: none });
    }

    /// The keys while a change is in progress. Gives how it ends, if a key ends it.
    pub(super) fn modal_keys(&mut self, ctx: &egui::Context) -> Option<End> {
        let pressed = |key: egui::Key| ctx.input_mut(|i| i.consume_key(i.modifiers, key));
        if pressed(egui::Key::Escape) {
            return Some(End::Cancel);
        }
        if pressed(egui::Key::Enter) {
            return Some(End::Confirm);
        }
        let axes = [egui::Key::X, egui::Key::Y, egui::Key::Z];
        for (axis, key) in axes.into_iter().enumerate() {
            if pressed(key) {
                let modal = self.modal.as_mut()?;
                modal.axis = (modal.axis != Some(axis)).then_some(axis);
                self.follow_modal();
            }
        }
        for (kind, key) in [(Kind::Move, egui::Key::G), (Kind::Turn, egui::Key::R), (Kind::Size, egui::Key::S)] {
            if pressed(key) {
                self.start_modal(kind);
            }
        }
        // The value that is typed, taken before the other shortcuts see the keys.
        let typed: Vec<Option<char>> = ctx.input_mut(|i| {
            let mut typed = Vec::new();
            i.events.retain(|event| {
                let egui::Event::Key { key, physical_key, pressed: true, modifiers, .. } = event else { return true };
                if modifiers.command {
                    return true;
                }
                // (None takes the last character away.)
                let what = if *key == egui::Key::Backspace { Some(None) } else { character(*key, *physical_key).map(Some) };
                what.map(|c| typed.push(c)).is_none()
            });
            typed
        });
        if !typed.is_empty() {
            let modal = self.modal.as_mut()?;
            for c in typed {
                match c {
                    Some(c) => modal.typed.push(c),
                    None => {
                        modal.typed.pop();
                    }
                }
            }
            self.follow_modal();
        }
        let fine = ctx.input(|i| i.modifiers.shift);
        use egui::Key;
        for key in [Key::ArrowLeft, Key::ArrowRight, Key::ArrowUp, Key::ArrowDown, Key::PageUp, Key::PageDown] {
            if pressed(key) {
                let modal = self.modal.as_mut()?;
                if let Some(more) = step(modal.kind, modal.axis, key, fine) {
                    modal.keys = modal.keys.and(more);
                    self.follow_modal();
                }
            }
        }
        None
    }

    /// Puts together what the pointer and the arrows ask. A move follows the relief of the ground.
    fn follow_modal(&mut self) {
        let Some(modal) = &self.modal else { return };
        let typed = typed_change(modal.kind, modal.axis, &modal.typed);
        let mut change = typed.unwrap_or_else(|| modal.pointer.and(modal.keys));
        if let (Change::Move(d), Some(pivot)) = (change, self.pivot()) {
            let ground = |x: f32, z: f32| self.ground_hit(Vec3::new(x, 1000.0, z), Vec3::NEG_Y).map(|hit| hit.point.y);
            if let (Some(old), Some(new)) = (ground(pivot[0], pivot[2]), ground(pivot[0] + d[0], pivot[2] + d[2])) {
                change = Change::Move([d[0], d[1] + new - old, d[2]]);
            }
        }
        if let Some(modal) = &mut self.modal {
            modal.change = change;
        }
    }

    fn on_screen(&self, rect: egui::Rect, p: [f32; 3]) -> Option<egui::Pos2> {
        let clip = self.matrix * Vec4::new(p[0], p[1], p[2], 1.0);
        (clip.w > 0.0).then(|| rect.min + egui::vec2((clip.x / clip.w + 1.0) / 2.0 * rect.width(), (1.0 - clip.y / clip.w) / 2.0 * rect.height()))
    }

    /// The change that the pointer asks, from where it started to where it is.
    fn change_of(&self, rect: egui::Rect, modal: &Modal, start: egui::Pos2, now: egui::Pos2, ctrl: bool, fine: bool) -> Option<Change> {
        let pivot = self.pivot()?;
        let centre = self.on_screen(rect, pivot)?;
        Some(match modal.kind {
            Kind::Move => {
                // The checkbox says if the move goes by whole tiles, and Ctrl says the opposite.
                let snapped = self.snap != ctrl;
                let length = if fine { 2.0 } else { TILE };
                let snap = |v: f32| if snapped { (v / length).round() * length } else { v };
                if modal.axis == Some(1) {
                    // The height: the pointer goes up, the objects go up by the same length on the screen.
                    let side = [[pivot[0] + TILE, pivot[1], pivot[2]], [pivot[0], pivot[1], pivot[2] + TILE]];
                    let tile = side.iter().filter_map(|&p| self.on_screen(rect, p)).map(|p| p.distance(centre)).fold(1.0_f32, f32::max);
                    let up = (start.y - now.y) / tile * TILE;
                    let height = if fine { 0.5 } else { 2.0 };
                    return Some(Change::Move([0.0, if snapped { (up / height).round() * height } else { up }, 0.0]));
                }
                let plane = |at: egui::Pos2| {
                    let (origin, direction) = self.ray(rect, at);
                    super::on_plane(origin, direction, pivot[1])
                };
                let (from, to) = (plane(start)?, plane(now)?);
                let mut d = Vec3::new(snap(to.x - from.x), 0.0, snap(to.z - from.z));
                match modal.axis {
                    Some(0) => d.z = 0.0,
                    Some(2) => d.x = 0.0,
                    _ => {}
                }
                Change::Move(d.to_array())
            }
            Kind::Turn => {
                let angle = |p: egui::Pos2| (p.y - centre.y).atan2(p.x - centre.x);
                let turn = (angle(now) - angle(start) + PI).rem_euclid(TAU) - PI;
                let step = if fine { 1.0_f32 } else { 15.0 }.to_radians();
                Change::Turn(if ctrl { (turn / step).round() * step } else { turn })
            }
            Kind::Size => {
                let factor = now.distance(centre) / start.distance(centre).max(40.0);
                let parts = if fine { 100.0 } else { 10.0 };
                let factor = if ctrl { (factor * parts).round() / parts } else { factor };
                let factor = factor.clamp(SMALLEST, LARGEST);
                Change::Size(std::array::from_fn(|a| if modal.axis.map_or(true, |only| only == a) { factor } else { 1.0 }))
            }
        })
    }

    /// The pointer while a change is in progress. Gives how it ends, if a button ends it.
    pub(super) fn modal_pointer(&mut self, ctx: &egui::Context, rect: egui::Rect, response: &egui::Response) -> Option<End> {
        if response.clicked_by(egui::PointerButton::Secondary) {
            return Some(End::Cancel);
        }
        let mut modal = self.modal.take()?;
        let (position, ctrl, fine) = ctx.input(|i| (i.pointer.latest_pos(), i.modifiers.command, i.modifiers.shift));
        if let Some(now) = position.filter(|&p| rect.contains(p)) {
            if modal.start.is_none() {
                (modal.start, modal.last, modal.slowed) = (Some(now), now, now);
            }
            let start = modal.start.unwrap_or(now);
            modal.slowed += (now - modal.last) * if fine { 0.1 } else { 1.0 };
            modal.last = now;
            if let Some(change) = self.change_of(rect, &modal, start, modal.slowed, ctrl, fine) {
                modal.pointer = change;
            }
        }
        self.modal = Some(modal);
        self.follow_modal();
        response.clicked_by(egui::PointerButton::Primary).then_some(End::Confirm)
    }

    /// The selection as it will be, drawn over the map, and what the keys do.
    pub(super) fn modal_overlay(&self, painter: &egui::Painter, rect: egui::Rect) {
        let (Some(modal), Some(pivot), Some((low, high))) = (&self.modal, self.pivot(), self.selection_box()) else { return };
        let stroke = egui::Stroke::new(1.0_f32, gen6_ui::theme::color::ACCENT);
        let line = |a: [f32; 3], b: [f32; 3]| {
            if let (Some(a), Some(b)) = (self.on_screen(rect, modal.change.point(a, pivot)), self.on_screen(rect, modal.change.point(b, pivot))) {
                painter.line_segment([a, b], stroke);
            }
        };
        let mut triangles: Vec<[[f32; 3]; 3]> = Vec::new();
        for (i, (_, mesh)) in self.editor.meshes().iter().enumerate() {
            for t in mesh.indices.chunks_exact(3) {
                if triangles.len() > PREVIEW_TRIANGLES || !self.editor.owner(i, t[0] as usize).is_some_and(|o| self.selected.contains(&o)) {
                    continue;
                }
                if let (Some(&a), Some(&b), Some(&c)) = (mesh.positions.get(t[0] as usize), mesh.positions.get(t[1] as usize), mesh.positions.get(t[2] as usize)) {
                    triangles.push([a, b, c]);
                }
            }
        }
        if triangles.len() > PREVIEW_TRIANGLES {
            let corner = |x: usize, y: usize, z: usize| [[low[0], high[0]][x], [low[1], high[1]][y], [low[2], high[2]][z]];
            for a in 0..2 {
                for b in 0..2 {
                    line(corner(0, a, b), corner(1, a, b));
                    line(corner(a, 0, b), corner(a, 1, b));
                    line(corner(a, b, 0), corner(a, b, 1));
                }
            }
        } else {
            for [a, b, c] in triangles {
                line(a, b);
                line(b, c);
                line(c, a);
            }
        }
        let value = match modal.change {
            Change::Move(d) => format!("X {:.0}  Y {:.0}  Z {:.0}", d[0], d[1], d[2]),
            Change::Turn(angle) => format!("{:.0}°", angle.to_degrees()),
            Change::Size(s) => format!("{:.0} %", 100.0 * modal.axis.map_or(s[0], |a| s[a])),
        };
        let axis = modal.axis.map_or(String::new(), |a| format!(" {}", ["X", "Y", "Z"][a]));
        let value = if modal.typed.is_empty() { value } else { format!("{value}   typed: {}", modal.typed) };
        let text = format!("{}{axis}: {value}\nX, Y, Z: one axis · Arrows: one step · Number: exact value\nShift: precise · Ctrl: snap · Click or Enter: confirm · Esc: cancel", modal.kind.name());
        let galley = painter.layout_no_wrap(text, egui::FontId::proportional(13.0), egui::Color32::WHITE);
        let at = rect.left_top() + egui::vec2(12.0, 10.0);
        painter.rect_filled(egui::Rect::from_min_size(at, galley.size()).expand(6.0), 4.0, egui::Color32::from_black_alpha(170));
        painter.galley(at, galley, egui::Color32::WHITE);
    }

    /// Ends the change in progress.
    pub(super) fn end_modal(&mut self, end: End, frame: &Frame) {
        let Some(modal) = self.modal.take() else { return };
        match end {
            End::Cancel => self.status = "Cancelled.".into(),
            End::Confirm => self.make_change(modal.change, frame),
        }
    }

    /// Changes the selected objects: one step of the history.
    pub(super) fn make_change(&mut self, change: Change, frame: &Frame) {
        if let Change::Move(delta) = change {
            if delta != [0.0; 3] {
                self.apply(Action::Nudge(delta), frame);
            }
            return;
        }
        let (Some(pivot), Some((low, high))) = (self.pivot(), self.selection_box()) else { return };
        if change == Change::none(if matches!(change, Change::Turn(_)) { Kind::Turn } else { Kind::Size }) {
            return;
        }
        let next: Vec<(usize, Instance)> = self
            .selected
            .iter()
            .map(|&i| {
                let (l, h) = self.editor.instance_bounds(i);
                let middle = [(l[0] + h[0]) / 2.0, l[1], (l[2] + h[2]) / 2.0];
                (i, changed(&self.editor.instances[i], middle, pivot, change))
            })
            .collect();
        let result = self.editor.change(|v| {
            for (i, piece) in next {
                v[i] = piece;
            }
        });
        let ok = result.is_ok();
        self.report(result, if matches!(change, Change::Turn(_)) { "Turned." } else { "Resized." });
        if ok {
            let tiles = self.reshape_walls((low, high), change, pivot);
            if tiles > 0 {
                self.status = format!("{} {tiles} blocked tiles follow the objects.", self.status);
            }
        }
        self.refresh(frame);
    }

    /// Gives the blocked tiles under the selection the shape of the turned or resized selection. `before` is the box before the change.
    /// Returns the number of blocked tiles after it.
    fn reshape_walls(&mut self, before: ([f32; 3], [f32; 3]), change: Change, pivot: [f32; 3]) -> usize {
        if !self.walls_follow {
            return 0;
        }
        let Some(after) = self.selection_box() else { return 0 };
        let (width, height) = self.editor.grid();
        let tile = |v: f32| ((v + BLOCK_HALF) / TILE).floor() as i32;
        let cells = |(low, high): ([f32; 3], [f32; 3])| {
            let (c0, c1, r0, r1) = (tile(low[0] + 0.5), tile(high[0] - 0.5), tile(low[2] + 0.5), tile(high[2] - 0.5));
            (r0.max(0)..=r1.min(height as i32 - 1)).flat_map(move |r| (c0.max(0)..=c1.min(width as i32 - 1)).map(move |c| (c as usize, r as usize)))
        };
        let old: std::collections::HashMap<(usize, usize), u32> =
            cells(before).map(|(c, r)| ((c, r), self.editor.tiles[r * width + c])).filter(|(_, v)| v >> 24 == 1).collect();
        if old.is_empty() {
            return 0;
        }
        let middle = |i: usize| (i as f32 + 0.5) * TILE - BLOCK_HALF;
        let new: Vec<(usize, usize, u32)> = cells(after)
            .filter_map(|(c, r)| {
                let p = change.point_before([middle(c), pivot[1], middle(r)], pivot);
                let (from_c, from_r) = (usize::try_from(tile(p[0])).ok()?, usize::try_from(tile(p[2])).ok()?);
                old.get(&(from_c, from_r)).map(|&v| (c, r, v))
            })
            .collect();
        let plain = self.plain_value();
        self.editor.begin_stroke();
        for &(c, r) in old.keys() {
            self.editor.paint(c, r, 1, plain);
        }
        for &(c, r, v) in &new {
            self.editor.paint(c, r, 1, v);
        }
        self.editor.end_stroke();
        new.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(yaw: f32) -> Instance {
        Instance { cluster: 0, offset: [0.0; 3], yaw, scale: [1.0; 3], copy: false, deleted: false, only: None, replaces: None }
    }

    fn near(a: [f32; 3], b: [f32; 3]) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-3)
    }

    #[test]
    fn a_selection_grows_from_its_pivot_and_a_piece_turns_around_it() {
        let (middle, pivot) = ([10.0, 2.0, 0.0], [0.0, 0.0, 0.0]);
        let grown = changed(&piece(0.0), middle, pivot, Change::Size([2.0; 3]));
        assert!(near(grown.scale, [2.0; 3]) && near(grown.offset, [10.0, 2.0, 0.0]));
        let turned = changed(&piece(0.0), middle, pivot, Change::Turn(PI / 2.0));
        assert!(near(turned.offset, [-10.0, 0.0, 10.0]) && (turned.yaw - PI / 2.0).abs() < 1e-3);
    }

    #[test]
    fn the_width_of_an_object_that_turned_a_quarter_is_its_depth() {
        let wide = changed(&piece(PI / 2.0), [0.0; 3], [0.0; 3], Change::Size([2.0, 1.0, 1.0]));
        assert!(near(wide.scale, [1.0, 1.0, 2.0]));
    }

    #[test]
    fn a_size_stops_at_its_limit_and_the_centre_moves_as_much() {
        let huge = changed(&piece(0.0), [1.0, 0.0, 0.0], [0.0; 3], Change::Size([100.0; 3]));
        assert!(near(huge.scale, [LARGEST; 3]) && near(huge.offset, [9.0, 0.0, 0.0]));
    }

    #[test]
    fn the_arrows_add_steps_to_a_change() {
        let up = step(Kind::Move, None, egui::Key::ArrowUp, false).unwrap();
        let right = step(Kind::Move, None, egui::Key::ArrowRight, false).unwrap();
        assert_eq!(up.and(right).and(right), Change::Move([2.0 * TILE, 0.0, -TILE]));
        assert_eq!(step(Kind::Move, Some(1), egui::Key::ArrowUp, false), Some(Change::Move([0.0, 2.0, 0.0])));
        let bigger = step(Kind::Size, Some(0), egui::Key::ArrowUp, false).unwrap();
        assert_eq!(bigger, Change::Size([1.1, 1.0, 1.0]));
    }

    #[test]
    fn a_typed_value_is_tiles_degrees_or_times() {
        assert_eq!(typed_change(Kind::Move, None, "-2"), Some(Change::Move([-2.0 * TILE, 0.0, 0.0])));
        assert_eq!(typed_change(Kind::Move, Some(1), "8"), Some(Change::Move([0.0, 8.0, 0.0])));
        assert_eq!(typed_change(Kind::Size, Some(2), "1.5"), Some(Change::Size([1.0, 1.0, 1.5])));
        assert_eq!(typed_change(Kind::Turn, None, "-"), None);
    }

    #[test]
    fn the_top_row_of_a_french_keyboard_types_digits() {
        assert_eq!(character(egui::Key::Minus, Some(egui::Key::Num6)), Some('6'));
        assert_eq!(character(egui::Key::Minus, Some(egui::Key::Minus)), Some('-'));
        assert_eq!(character(egui::Key::Comma, None), Some('.'));
    }

    #[test]
    fn a_change_can_be_read_backwards() {
        let (p, pivot) = ([3.0, 1.0, -2.0], [1.0, 0.0, 1.0]);
        for change in [Change::Move([4.0, 0.0, 2.0]), Change::Turn(0.7), Change::Size([2.0, 0.5, 3.0])] {
            assert!(near(change.point_before(change.point(p, pivot), pivot), p));
        }
    }
}
