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

//! The frame of the window: the theme, the menu, the tool bar, the status bar,
//! the camera of the mouse and of the keyboard, the help and the questions.

use super::gizmo::TOP_PITCH;
use super::*;

/// The tools of the window. Only one tool works at a time.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    /// Select, move, copy and delete the objects.
    Select,
    /// Paint the properties of the ground (free, blocked, tall grass, ledge, water).
    Properties,
    /// Put the pieces of ground (the pictures of the tiles) from the catalogue, or copy one from the map.
    Ground,
}

/// A number that can be typed, dragged, or changed with two small arrows (up
/// and down). Shift makes the arrows go by ten. `customize` changes how the
/// number is written. Returns true when the number changed.
pub fn spin_with<N: egui::emath::Numeric>(
    ui: &mut egui::Ui,
    value: &mut N,
    min: f64,
    max: f64,
    customize: impl for<'b> FnOnce(egui::DragValue<'b>) -> egui::DragValue<'b>,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        changed |= ui.add(customize(egui::DragValue::new(&mut *value).range(min..=max))).changed();
        let mut delta = 0.0;
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.spacing_mut().button_padding = egui::vec2(3.0, 0.0);
            let arrow = |text: &str| egui::Button::new(egui::RichText::new(text).size(8.0)).min_size(egui::vec2(16.0, 10.0));
            let step = if ui.input(|i| i.modifiers.shift) { 10.0 } else { 1.0 };
            if ui.add(arrow("\u{25B2}")).on_hover_text("More (Shift: by ten)").clicked() {
                delta = step;
            }
            if ui.add(arrow("\u{25BC}")).on_hover_text("Less (Shift: by ten)").clicked() {
                delta = -step;
            }
        });
        if delta != 0.0 {
            let next = (value.to_f64() + delta).clamp(min, max);
            if next != value.to_f64() {
                *value = N::from_f64(next);
                changed = true;
            }
        }
    });
    changed
}

/// A number with its two arrows (see `spin_with`), over all the values of its type.
pub fn spin<N: egui::emath::Numeric>(ui: &mut egui::Ui, value: &mut N) -> bool {
    spin_with(ui, value, N::MIN.to_f64(), N::MAX.to_f64(), |d| d)
}

/// What the menu, the tool bar and the keys ask for in a frame.
#[derive(Default)]
pub struct Commands {
    pub action: Option<Action>,
    pub build: Option<Option<super::modes::What>>,
    /// The scene must be sent again to the graphics card.
    pub refresh: bool,
}

/// A question to answer before something that cannot be undone.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Confirm {
    ResetMap,
    ResetMatrix,
    ResetBlock,
    ResetWorld,
    ClearBlock,
    FlattenBlock,
    ResetEvents,
    /// Puts back the version of the maps with this number.
    RestoreVersion(u32),
    RotateRight,
    RotateLeft,
    CutOutside,
}

/// A move of the camera that runs over a few frames.
#[derive(Clone, Copy, Debug)]
pub struct CamGoal {
    pub target: Vec3,
    pub distance: f32,
    pub yaw: f32,
    pub pitch: f32,
}

/// The closest and the farthest that the camera can be from what it looks at.
const MIN_DISTANCE: f32 = 2.0;
const MAX_DISTANCE: f32 = 14000.0;
/// The angle of view of the camera.
const FIELD_OF_VIEW: f32 = 45.0;
/// The views that the keys 1 and 2 give.
/// Straight down, but for the little angle that keeps the direction of the camera defined.
/// The turn of the camera that puts the north at the top of the window.
const NORTH_UP: f32 = std::f32::consts::FRAC_PI_2;
const ISO_YAW: f32 = 0.8;
const ISO_PITCH: f32 = 0.7;

/// The colors of the window are the ones of Gen6 Studio.
use gen6_ui::theme::color;
use gen6_ui::{history, widget};
const ACCENT: egui::Color32 = color::ACCENT;

/// The frame of the bars and of the panels: a light surface with a thin border, like the cards of the other pages.
pub fn panel_frame() -> egui::Frame {
    egui::Frame::none().fill(color::surface()).stroke(egui::Stroke::new(1.0_f32, color::border())).inner_margin(egui::Margin::symmetric(10.0, 6.0))
}

/// A title of a section of the panels.
pub fn section_title(text: &str) -> egui::RichText {
    gen6_ui::widget::title(text).size(15.0)
}

impl Viewer {
    pub(super) fn tool(&self) -> Tool {
        if self.tile_mode {
            Tool::Properties
        } else if self.ground_mode {
            Tool::Ground
        } else {
            Tool::Select
        }
    }

    /// The panel follows what is selected: an event (true) or an object (false).
    pub(super) fn set_events_focus(&mut self, on: bool, frame: &super::Frame) {
        if self.events_mode == on {
            return;
        }
        self.events_mode = on;
        if on {
            self.events_toggled(frame);
        } else {
            self.ev.selected = None;
            self.ev.put = None;
            self.ev.moving = false;
            self.refresh(frame);
        }
    }

    /// Changes the tool (the other tools stop).
    pub(super) fn set_tool(&mut self, tool: Tool, frame: &super::Frame) {
        if self.tool() == tool {
            return;
        }
        if self.tile_mode && tool != Tool::Properties {
            self.tile_mode = false;
            self.toggle_tiles(frame);
        }
        if self.ground_mode && tool != Tool::Ground {
            self.ground_mode = false;
            self.draw.object = None;
            self.refresh(frame);
        }
        if self.events_mode && tool != Tool::Select {
            self.events_mode = false;
            self.events_toggled(frame);
        }
        match tool {
            Tool::Select => {}
            Tool::Properties => {
                self.tile_mode = true;
                self.placing = false;
                self.toggle_tiles(frame);
            }
            Tool::Ground => {
                self.ground_mode = true;
                self.placing = false;
                self.selected.clear();
                self.draw_view();
                self.refresh(frame);
            }
        }
        self.status = match tool {
            Tool::Select => "Click an object or an event. Ctrl+click takes a whole building.".into(),
            Tool::Properties => "Draw with the left button, slide the view with Shift and the middle button.".into(),
            Tool::Ground => "Choose how to draw, then drag on the map.".into(),
        };
    }

    /// The keys that work in every tool.
    pub(super) fn global_keys(&mut self, ctx: &egui::Context, cmd: &mut Commands) {
        if ctx.wants_keyboard_input() {
            return;
        }
        let (ctrl, shift, alt) = ctx.input(|i| (i.modifiers.command, i.modifiers.shift, i.modifiers.alt));
        let pressed = |key: egui::Key| ctx.input(|i| i.key_pressed(key));
        // Undo and redo work whatever is selected (an object or an event).
        if ctrl && pressed(egui::Key::Z) {
            cmd.action = Some(if shift { Action::Redo } else { Action::Undo });
        }
        if ctrl && pressed(egui::Key::Y) {
            cmd.action = Some(Action::Redo);
        }
        if ctrl && !alt && !shift && pressed(egui::Key::S) {
            cmd.action = Some(Action::Save);
        }
        // As in Blender: one more version, with the next number.
        if ctrl && alt && pressed(egui::Key::S) {
            cmd.action = Some(Action::SaveVersion);
        }
        if pressed(egui::Key::F1) {
            self.help_open = !self.help_open;
        }
        if ctrl || alt {
            // Alt and the arrows move the camera.
            if alt {
                let (left, right, up, down) = (pressed(egui::Key::ArrowLeft), pressed(egui::Key::ArrowRight), pressed(egui::Key::ArrowUp), pressed(egui::Key::ArrowDown));
                if left || right || up || down {
                    let step = self.distance * 0.08;
                    self.pan_ground((right as i32 - left as i32) as f32 * step, (up as i32 - down as i32) as f32 * step);
                }
                if pressed(egui::Key::PageUp) {
                    self.zoom_by(0.8, None);
                }
                if pressed(egui::Key::PageDown) {
                    self.zoom_by(1.25, None);
                }
            }
            return;
        }
        if pressed(egui::Key::Home) {
            if shift { self.fit_world() } else { self.fit_block() }
        }
        if pressed(egui::Key::F) {
            self.focus_selection();
        }
        if pressed(egui::Key::Num1) {
            self.top_view();
        }
        if pressed(egui::Key::Num2) {
            self.go_to_view(None, Some(ISO_YAW), Some(ISO_PITCH));
        }
        for &(layer, _, _, key) in super::layers::LAYERS {
            if pressed(key) {
                self.toggle_layer(layer);
            }
        }
        if pressed(egui::Key::Plus) || pressed(egui::Key::Equals) {
            self.zoom_by(0.8, None);
        }
        if pressed(egui::Key::Minus) {
            self.zoom_by(1.25, None);
        }
        if pressed(egui::Key::B) {
            cmd.build = Some(if self.build.is_some() { None } else { Some(self.last_what) });
        }
    }

    // ------------------------------------------------------------ the top bar

    /// The bar at the top: the world and the map, the buttons of every page, and the tools. Gives true when what is drawn changed.
    pub(super) fn top_bar(&mut self, parent: &mut egui::Ui, cmd: &mut Commands) -> bool {
        let mut changed = false;
        egui::TopBottomPanel::top("top_bar").frame(panel_frame()).show_inside(parent, |ui| {
            ui.horizontal_wrapped(|ui| {
                self.world_ui(ui);
                changed |= self.map_choice_ui(ui);
                let whole = !self.ev.only_map;
                let reset = if whole { "Puts this world back to the game: maps, blocks and grid (asks first)." } else { "Puts this map back to the game (asks first)." };
                let clicks = widget::action_bar(
                    ui,
                    widget::ActionBar {
                        export: Some(true),
                        import: Some(true),
                        reset: Some(self.ev.at().is_some()),
                        notes: widget::ActionNotes { export: "Writes the blocks that are drawn as a 3D model (glTF).", import: "Brings back the objects that a 3D program moved (glTF).", reset, ..Default::default() },
                        ..Default::default()
                    },
                );
                if clicks.export {
                    cmd.action = Some(Action::ExportModels);
                }
                if clicks.import {
                    cmd.action = Some(Action::ImportModels);
                }
                if clicks.reset {
                    self.confirm = Some(if whole { Confirm::ResetWorld } else { Confirm::ResetMap });
                }
                let unsaved = self.unsaved();
                if ui.add_enabled(unsaved, egui::Button::new(egui::RichText::new("Save").color(egui::Color32::WHITE)).fill(gen6_ui::theme::color::ACCENT)).on_hover_text("Write the maps that changed (Ctrl+S)").on_disabled_hover_text("Everything is saved").clicked() {
                    cmd.action = Some(Action::Save);
                }
                match history::buttons(ui, self.can_undo(), self.can_redo()) {
                    Some(history::Step::Undo) => cmd.action = Some(Action::Undo),
                    Some(history::Step::Redo) => cmd.action = Some(Action::Redo),
                    None => {}
                }
                let mut world = whole;
                if widget::checkbox(ui, &mut world, "Whole world").on_hover_text("Draw all the maps of the world, not only the open one").changed() {
                    self.ev.only_map = !world;
                    if world {
                        self.ev.neigh_radius = super::events_view::ALL_BLOCKS;
                    }
                    changed = true;
                }
                self.mode_buttons(ui, cmd);
                if widget::button(ui, "Help") {
                    self.help_open = true;
                }
                if unsaved {
                    widget::badge(ui, "Not saved", color::amber());
                }
            });
        });
        changed
    }

    /// What changes the whole open block.
    pub(super) fn block_tools_ui(&mut self, ui: &mut egui::Ui) {
        ui.label(section_title("Open block"));
        ui.horizontal_wrapped(|ui| {
            let tools = [
                ("Flatten", "Gives all the ground of the block the same height (asks first)", Confirm::FlattenBlock),
                ("Turn left", "Turns the block a quarter to the left", Confirm::RotateLeft),
                ("Turn right", "Turns the block a quarter to the right", Confirm::RotateRight),
                ("Cut outside", "Cuts what goes out of the block", Confirm::CutOutside),
                ("Clear", "Takes away every object, the tall grass and the events of the block (asks first)", Confirm::ClearBlock),
                ("Restore", "The block goes back to the game (asks first)", Confirm::ResetBlock),
            ];
            for (name, tip, what) in tools {
                if ui.button(name).on_hover_text(tip).clicked() {
                    self.confirm = Some(what);
                }
            }
        });
    }

    // ------------------------------------------------------------ the status bar

    pub(super) fn status_bar(&mut self, parent: &mut egui::Ui) {
        egui::TopBottomPanel::bottom("status_bar").frame(panel_frame()).show_inside(parent, |ui| {
            ui.horizontal(|ui| {
                let bad = ["Cannot", "Save failed", "failed", "Warning"].iter().any(|w| self.status.contains(w));
                let colour = if bad { color::ROSE } else { color::muted() };
                ui.add(egui::Label::new(egui::RichText::new(&self.status).color(colour)).truncate());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(format!("zoom {:.0}   view {:.0}\u{b0}/{:.0}\u{b0}", self.distance, self.yaw.to_degrees().rem_euclid(360.0), self.pitch.to_degrees())).weak());
                    ui.separator();
                    ui.label(self.hover_text());
                    ui.separator();
                    ui.label(egui::RichText::new(self.tool_hint()).weak());
                });
            });
        });
    }

    /// What the tool does with the mouse.
    fn tool_hint(&self) -> &'static str {
        match self.tool() {
            Tool::Select => "Ctrl+click: building  \u{b7}  Shift+click: add  \u{b7}  G, R, S: move, rotate, resize",
            Tool::Properties => "left: paint  \u{b7}  Shift+middle: slide  \u{b7}  middle: turn",
            Tool::Ground => "drag: draw  \u{b7}  Esc: stop  \u{b7}  Shift+middle: slide the view",
        }
    }

    /// The place under the mouse.
    fn hover_text(&self) -> String {
        let Some(p) = self.hover else { return "move the mouse over the map".to_string() };
        let tile = ((p.x + BLOCK_HALF) / TILE).floor() as i32;
        let tile_z = ((p.z + BLOCK_HALF) / TILE).floor() as i32;
        // The tiles of the map, as the events and the other pages count them. Without a map, the tiles of the block.
        let (x, z) = self.ev.at().map_or((tile, tile_z), |at| (crate::events::local_to_tile(p.x, at.column).floor() as i32, crate::events::local_to_tile(p.z, at.row).floor() as i32));
        let mut text = format!("Tile X {x}, Tile Z {z}, Height {:.0}", p.y);
        if let Some(name) = &self.hover_event {
            text += &format!("   -   {name}");
        }
        text
    }

    // ------------------------------------------------------------ the help and the questions

    pub(super) fn help_window(&mut self, ctx: &egui::Context) {
        if !self.help_open {
            return;
        }
        let mut open = true;
        egui::Window::new("Keyboard and mouse").open(&mut open).collapsible(false).default_width(520.0).show(ctx, |ui| {
            let rows: &[(&str, &[(&str, &str)])] = &[
                (
                    "Camera",
                    &[
                        ("Middle button drag, Alt + left drag", "turn around the map"),
                        ("Alt + middle drag", "look along an axis: down is the view from above, a side is the next side"),
                        ("The compass (top right)", "click the end of an axis to look from that side; drag it to turn"),
                        ("Shift + middle drag, Shift + left drag", "slide the view over the ground"), ("Right click", "the menu of the selection (Free mode)"),
                        ("Mouse wheel", "zoom toward the pointer"),
                        ("Home / Shift+Home", "fit the block / fit the whole world"),
                        ("F", "go to the selection"),
                        ("1 / 2", "view from above / isometric view"),
                        ("Alt + arrows, + and -", "slide and zoom with the keyboard"),
                    ],
                ),
                (
                    "Tools and panels",
                    &[("B", "Free or Build"), ("F1", "this help"), ("Esc", "stop what is armed and select nothing")],
                ),
                (
                    "Free mode",
                    &[
                        ("Click, Shift+click", "select an object, add or remove one"),
                        ("Ctrl+click", "take the whole building"),
                        ("Arrows, Page up/down", "move one tile (Shift: 2 units), change the height"),
                        ("G / R / S", "move / rotate / resize with the pointer: click to confirm, Esc to cancel"), ("then X, Y or Z, or Ctrl", "one axis (Y is the height), snap"), ("then the arrows, Enter", "one tile, 15\u{b0} or 10 % at a time (Shift: finer), confirm"), ("then Shift + mouse", "change slowly and precisely"), ("then a number", "G: tiles (height for Y), R: degrees, S: how many times"), ("D / E", "duplicate / grow the selection"),
                        ("Delete or X", "delete"),
                        ("Ctrl+C, Ctrl+V", "copy to another block, paste"),
                    ],
                ),
                ("When an event is selected", &[("Click", "select an event (a character, a warp, a sign...)"), ("G then click", "move it to a tile"), ("Arrows", "move one tile"), ("Delete", "remove it")]),
                ("View", &[("5 to 0", "grid, tile kinds, walls, events, camera zones, minimap"), ("1 / 2", "from above / isometric")]),
                ("Project", &[("Ctrl+S", "save the maps that changed"), ("Ctrl+E / Ctrl+I / Ctrl+R", "export a 3D model (glTF) / import it / reset the map"), ("Ctrl+Z / Ctrl+Y", "undo / redo")]),
            ];
            for (title, list) in rows {
                ui.label(section_title(title));
                egui::Grid::new(*title).num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
                    for (keys, what) in *list {
                        ui.label(egui::RichText::new(*keys).monospace());
                        ui.label(*what);
                        ui.end_row();
                    }
                });
                ui.add_space(6.0);
            }
        });
        self.help_open = open;
    }

    /// The question before a reset. Returns the answer when it is yes.
    pub(super) fn confirm_dialog(&mut self, ctx: &egui::Context) -> Option<Confirm> {
        let question = self.confirm?;
        // A turn and a cut need no question: they can be undone.
        if matches!(question, Confirm::RotateRight | Confirm::RotateLeft | Confirm::CutOutside) {
            self.confirm = None;
            return Some(question);
        }
        let (title, text, yes) = match question {
            Confirm::RotateRight | Confirm::RotateLeft | Confirm::CutOutside => return None,
            Confirm::ResetMap => (
                "Reset the map to the game?",
                "The events of this map (file and lines of map_events.txt) go back to the game, and so do the blocks where the map has events: the objects that you moved or added there are lost.",
                "Reset the map",
            ),
            Confirm::ResetEvents => (
                "Give the events of the world back to the game?",
                "All the events (characters, warps, signs, triggers) of all the maps of this world go back to the ones of the game. The blocks (objects, tiles, grass) are not touched.",
                "Restore the events",
            ),
            Confirm::FlattenBlock => (
                "Flatten the terrain of the block?",
                "All the ground of the block gets the same height: the borders between the tiles that one can walk on and the others, and the slopes, go away. The objects, the characters and the warps keep their heights. You can undo it.",
                "Flatten the terrain",
            ),
            Confirm::ClearBlock => (
                "Clear the whole block?",
                "Every object (trees, buildings...), all the tall grass, all the ledges (the bumps of earth), all the door models and all the events (characters, signs, warps, triggers) of the maps in this block are taken away, and the events are saved. You can undo the objects and the grass, not the events.",
                "Clear the block",
            ),
            Confirm::ResetWorld => (
                "Reset the whole world to the game?",
                "Every map of this world, every block of this world and the grid of the blocks go back to the game. All your changes in this world are lost, in the window too.",
                "Reset the world",
            ),
            Confirm::RestoreVersion(_) => (
                "Put this version of the maps back?",
                "All the maps become the ones of the version: what was made after it goes away. The maps of now are kept first, as a new version.",
                "Restore the version",
            ),
            Confirm::ResetBlock => (
                "Restore the original block?",
                "The block goes back to the game. All its changes (objects, tiles, grass) are lost, in the window too.",
                "Restore the block",
            ),
            Confirm::ResetMatrix => (
                "Reset the world blocks?",
                "The grid of the world goes back to the game.",
                "Reset the blocks",
            ),
        };
        let mut answer = None;
        egui::Window::new(title).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_max_width(380.0);
            ui.label(text);
            if question == Confirm::ClearBlock {
                ui.checkbox(&mut self.clear_blocked, "Also free the blocked tiles (where one cannot walk)");
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(egui::RichText::new(yes).color(egui::Color32::WHITE)).fill(color::ROSE)).clicked() {
                    answer = Some(question);
                }
                if ui.button("Cancel").clicked() {
                    self.confirm = None;
                }
            });
        });
        if answer.is_some() {
            self.confirm = None;
        }
        answer
    }

    // ------------------------------------------------------------ the camera

    /// What a pixel is worth on the ground, at the distance of the target.
    fn units_per_pixel(&self, rect: egui::Rect) -> f32 {
        2.0 * self.distance * (FIELD_OF_VIEW.to_radians() / 2.0).tan() / rect.height().max(1.0)
    }

    /// The direction of the camera on the ground (to the horizon) and to the right.
    fn ground_axes(&self) -> (Vec3, Vec3) {
        let forward = Vec3::new(-self.yaw.cos(), 0.0, -self.yaw.sin()).normalize_or_zero();
        let right = Vec3::new(-forward.z, 0.0, forward.x);
        (forward, right)
    }

    /// Slides the target over the ground: `right` and `forward` in units.
    fn pan_ground(&mut self, right: f32, forward: f32) {
        let (f, r) = self.ground_axes();
        self.target += r * right + f * forward;
        self.cam_goal = None;
    }

    /// Zooms by a factor. With a point of the ground, this point stays under
    /// the pointer, so that the user can always reach a place.
    fn zoom_by(&mut self, factor: f32, anchor: Option<Vec3>) {
        let old = self.distance;
        let new = (old * factor).clamp(MIN_DISTANCE, MAX_DISTANCE);
        if let Some(a) = anchor {
            self.target = a + (self.target - a) * (new / old);
        }
        self.distance = new;
        self.cam_goal = None;
    }

    /// Goes to a view: a part of the angles can stay as they are.
    pub(super) fn go_to_view(&mut self, target: Option<(Vec3, f32)>, yaw: Option<f32>, pitch: Option<f32>) {
        let goal = CamGoal {
            target: target.map_or(self.target, |t| t.0),
            distance: target.map_or(self.distance, |t| t.1),
            yaw: yaw.unwrap_or(self.yaw),
            pitch: pitch.unwrap_or(self.pitch),
        };
        self.cam_goal = Some(goal);
        self.ortho = false;
    }

    /// Sees the map from above, north at the top: the sides of the map are along the sides of the window.
    pub(super) fn top_view(&mut self) {
        self.go_to_view(None, Some(NORTH_UP), Some(TOP_PITCH));
    }

    /// The distance from which a width fits in the view.
    fn distance_for(&self, width: f32, height: f32) -> f32 {
        let half = (FIELD_OF_VIEW.to_radians() / 2.0).tan();
        let aspect = 1.6;
        ((width / aspect).max(height) / 2.0 / half * 1.15 + 20.0).clamp(MIN_DISTANCE, MAX_DISTANCE)
    }

    pub(super) fn fit_block(&mut self) {
        let mut ground = 0.0f32;
        let mut count = 0;
        for (_, mesh) in self.editor.meshes() {
            for p in mesh.positions.iter().step_by(40) {
                ground += p[1];
                count += 1;
            }
        }
        let height = if count > 0 { ground / count as f32 } else { 0.0 };
        let distance = self.distance_for(BLOCK_HALF * 2.0, BLOCK_HALF * 2.0);
        self.go_to_view(Some((Vec3::new(0.0, height, 0.0), distance)), None, None);
    }

    /// Shows the whole open map, seen in the isometric way.
    pub(super) fn fit_map_iso(&mut self) {
        let extent = self.ev.at().zip(self.ev.matrix.as_ref()).and_then(|(at, matrix)| {
            let ((low_c, low_r), (high_c, high_r)) = super::events_view::map_extent(matrix, at.map)?;
            Some((at.column as f32, at.row as f32, low_c as f32, low_r as f32, high_c as f32, high_r as f32))
        });
        let Some((column, row, low_c, low_r, high_c, high_r)) = extent else {
            self.fit_block();
            self.go_to_view(None, Some(ISO_YAW), Some(ISO_PITCH));
            return;
        };
        let size = 2.0 * BLOCK_HALF;
        let centre = Vec3::new(((low_c + high_c) / 2.0 - column) * size, 0.0, ((low_r + high_r) / 2.0 - row) * size);
        let distance = self.distance_for((high_c - low_c + 1.0) * size, (high_r - low_r + 1.0) * size);
        self.go_to_view(Some((centre, distance)), Some(ISO_YAW), Some(ISO_PITCH));
    }

    pub(super) fn fit_world(&mut self) {
        let (Some(at), Some(matrix)) = (self.ev.at().cloned(), self.ev.matrix.clone()) else {
            self.fit_block();
            return;
        };
        let size = 2.0 * BLOCK_HALF;
        let (low_x, low_z) = (-(at.column as f32) * size - BLOCK_HALF, -(at.row as f32) * size - BLOCK_HALF);
        let (width, depth) = (matrix.width as f32 * size, matrix.height as f32 * size);
        let centre = Vec3::new(low_x + width / 2.0, 0.0, low_z + depth / 2.0);
        let distance = self.distance_for(width, depth);
        self.go_to_view(Some((centre, distance)), None, None);
    }

    pub(super) fn focus_selection(&mut self) {
        if let Some((low, high)) = self.selection_box() {
            let centre = Vec3::new((low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0, (low[2] + high[2]) / 2.0);
            let size = (high[0] - low[0]).max(high[2] - low[2]).max(60.0);
            let distance = (size * 2.2).clamp(MIN_DISTANCE, self.distance.max(120.0));
            self.go_to_view(Some((centre, distance)), None, None);
        } else if let Some(p) = self.hover {
            self.go_to_view(Some((p, (self.distance * 0.5).clamp(MIN_DISTANCE, MAX_DISTANCE))), None, None);
        }
    }

    /// The camera moves a little each frame toward its goal.
    fn step_goal(&mut self, ctx: &egui::Context) {
        let Some(goal) = self.cam_goal else { return };
        let k = 0.28;
        self.target += (goal.target - self.target) * k;
        self.distance = (self.distance.ln() + (goal.distance.ln() - self.distance.ln()) * k).exp();
        let turn = |from: f32, to: f32| {
            let mut d = (to - from) % std::f32::consts::TAU;
            if d > std::f32::consts::PI {
                d -= std::f32::consts::TAU;
            }
            if d < -std::f32::consts::PI {
                d += std::f32::consts::TAU;
            }
            from + d * k
        };
        self.yaw = turn(self.yaw, goal.yaw);
        self.pitch += (goal.pitch - self.pitch) * k;
        let tau = std::f32::consts::TAU;
        let turn_left = (goal.yaw - self.yaw + tau / 2.0).rem_euclid(tau) - tau / 2.0;
        let close = (goal.target - self.target).length() < 0.3 && (goal.distance - self.distance).abs() < 0.3 && (goal.pitch - self.pitch).abs() < 0.003 && turn_left.abs() < 0.003;
        if close {
            self.target = goal.target;
            self.distance = goal.distance;
            self.yaw = goal.yaw;
            self.pitch = goal.pitch;
            self.cam_goal = None;
        } else {
            ctx.request_repaint();
        }
    }

    /// The point of the map under a pixel: the ground of the block, or (outside of it) a plane at the height of the target.
    fn point_under(&self, rect: egui::Rect, pos: egui::Pos2) -> Option<Vec3> {
        let (origin, direction) = self.ray(rect, pos);
        if let Some(hit) = self.pick(origin, direction, true) {
            return Some(hit.point);
        }
        if direction.y.abs() > 1e-4 {
            let t = (self.target.y - origin.y) / direction.y;
            if t > 0.0 {
                return Some(origin + direction * t);
            }
        }
        None
    }

    /// Reads the mouse and moves the camera.
    pub(super) fn camera_input(&mut self, ctx: &egui::Context, rect: egui::Rect, response: &egui::Response) {
        let (shift, alt) = ctx.input(|i| (i.modifiers.shift, i.modifiers.alt));
        // As in a 3D modeller: the middle button turns around the map, and slides the view with Shift. Without a middle button, Alt
        // and the left button do the same. The right button opens the menu of the selection: it does not move the view.
        let snapping = alt && !shift && response.dragged_by(egui::PointerButton::Middle);
        self.snap_input(response, snapping);
        let middle = (response.dragged_by(egui::PointerButton::Middle) && !snapping) || (alt && response.dragged_by(egui::PointerButton::Primary));
        if middle && !shift {
            self.orbit(response.drag_delta());
        }
        // Slide over the ground: the point that is grabbed follows the pointer.
        let sliding = (middle && shift) || (shift && response.dragged_by(egui::PointerButton::Primary));
        if sliding {
            let d = response.drag_delta();
            let per_pixel = self.units_per_pixel(rect);
            self.pan_ground(-d.x * per_pixel, d.y * per_pixel / self.pitch.sin().max(0.2));
        }
        // Zoom toward the pointer.
        if response.hovered() {
            let scroll = ctx.input(|i| i.smooth_scroll_delta.y);
            if scroll.abs() > 0.01 {
                let anchor = response.hover_pos().and_then(|p| self.point_under(rect, p));
                self.zoom_by((-scroll * 0.0018).exp(), anchor);
            }
        }
        self.step_goal(ctx);
    }

    /// The matrix of the camera, from the target, the distance and the angles.
    pub(super) fn view_matrix(&self, rect: egui::Rect) -> Mat4 {
        camera_matrix(self.target, self.distance, self.yaw, self.pitch, (rect.width() / rect.height().max(1.0)).max(0.01), self.ortho)
    }

    /// The point of the map under the pointer, for the status bar.
    pub(super) fn update_hover(&mut self, rect: egui::Rect, response: &egui::Response) {
        self.hover = match response.hover_pos() {
            Some(pos) if rect.contains(pos) => self.point_under(rect, pos),
            _ => None,
        };
        self.hover_event = match response.hover_pos() {
            Some(pos) if rect.contains(pos) && self.overlay_on() => {
                let (origin, direction) = self.ray(rect, pos);
                self.event_label_under(origin, direction)
            }
            _ => None,
        };
    }

    /// Small buttons over the map to move the camera with the mouse only.
    pub(super) fn camera_overlay(&mut self, ctx: &egui::Context, rect: egui::Rect) {
        egui::Area::new(egui::Id::new("camera_overlay")).fixed_pos(rect.right_top() + egui::vec2(-298.0, 10.0)).order(egui::Order::Foreground).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if ui.small_button("Fit").on_hover_text("Fit the block (Home). Shift+Home: the whole world").clicked() {
                        if ctx.input(|i| i.modifiers.shift) { self.fit_world() } else { self.fit_block() }
                    }
                    if ui.small_button("World").on_hover_text("Fit the whole world (Shift+Home)").clicked() {
                        self.fit_world();
                    }
                    if ui.small_button("Top").on_hover_text("View from above (1)").clicked() {
                        self.top_view();
                    }
                    if ui.small_button("Iso").on_hover_text("Isometric view (2)").clicked() {
                        self.go_to_view(None, Some(ISO_YAW), Some(ISO_PITCH));
                    }
                    if ui.add(egui::Button::new("Picture").small().selected(self.plan_open)).on_hover_text("Picture to trace: a picture shown over the ground, to copy it tile by tile").clicked() {
                        self.plan_open = !self.plan_open;
                    }
                    if ui.add(egui::Button::new("View").small().selected(self.layers.open)).on_hover_text("What the view shows: grid, tile kinds, walls, events, camera zones, minimap (keys 5 to 0)").clicked() {
                        self.layers.open = !self.layers.open;
                    }
                    ui.separator();
                    if ui.small_button(" - ").on_hover_text("Zoom out (-)").clicked() {
                        self.zoom_by(1.3, None);
                    }
                    if ui.small_button(" + ").on_hover_text("Zoom in (+)").clicked() {
                        self.zoom_by(0.77, None);
                    }
                });
            });
        });
        if self.plan_open {
            // Under the buttons, at the left of the compass: the map stays in sight to set the place of the picture.
            egui::Area::new(egui::Id::new("plan_panel")).fixed_pos(rect.right_top() + egui::vec2(-420.0, 52.0)).order(egui::Order::Foreground).show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(290.0);
                    ui.label(section_title("Picture to trace"));
                    self.plan_ui(ctx, ui);
                });
            });
        }
    }
}

/// The matrix of a camera that looks at `target` from a distance, with a turn (`yaw`) and a height (`pitch`).
fn camera_matrix(target: Vec3, distance: f32, yaw: f32, pitch: f32, aspect: f32, ortho: bool) -> Mat4 {
    let eye = target + Vec3::new(pitch.cos() * yaw.cos(), pitch.sin(), pitch.cos() * yaw.sin()) * distance;
    let projection = if ortho {
        // What is at the distance of the target keeps its size.
        let half = distance * (FIELD_OF_VIEW.to_radians() / 2.0).tan();
        Mat4::orthographic_rh(-half * aspect, half * aspect, -half, half, -30000.0, 30000.0)
    } else {
        Mat4::perspective_rh(FIELD_OF_VIEW.to_radians(), aspect, (distance * 0.01).clamp(0.3, 4.0), 60000.0)
    };
    projection * Mat4::look_at_rh(eye, target, Vec3::Y)
}

#[cfg(test)]
mod test_camera {
    use super::*;

    /// From above, a line from west to east is level and a line from north to south is upright, also far from the middle.
    #[test]
    fn the_view_from_above_is_straight() {
        let matrix = camera_matrix(Vec3::ZERO, 1500.0, NORTH_UP, TOP_PITCH, 1.4, false);
        let screen = |x: f32, z: f32| {
            let p = matrix.project_point3(Vec3::new(x, 0.0, z));
            (p.x, p.y)
        };
        let (west, east) = (screen(-360.0, -360.0), screen(360.0, -360.0));
        assert!(west.0 < east.0, "the east is at the right");
        assert!((west.1 - east.1).abs() < 0.001, "{west:?} {east:?}");
        let south = screen(-360.0, 360.0);
        assert!(west.1 > south.1, "the north is at the top");
        assert!((west.0 - south.0).abs() < 0.001, "{west:?} {south:?}");
    }
}
