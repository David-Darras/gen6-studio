//! The two modes of the page and the panel on the right. Free: select what is on the map, move it, turn it, resize it. Build: add new
//! things (objects, tall grass, a path, cliffs, stairs, what the ground allows, its height, events) with a brush.

use eframe::egui;
use gen6_ui::theme::color;
use gen6_ui::widget;

use super::chrome::{self, Tool};
use super::draw::{Brush, ALL_BRUSHES, BRUSHES, MAX_LEVEL, FLOOR, SOFT_PATH, TALL_GRASS, WATER};
use super::transform::{Change, Kind, LARGEST, SMALLEST};
use super::{tile_style, Action, Frame, Viewer, TILE};

/// What the Build mode adds to the map.
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum What {
    #[default]
    Objects,
    TallGrass,
    Path,
    Floor,
    Water,
    Cliff,
    Stairs,
    Ground,
    Height,
    Events,
}

const WHAT: &[(What, &str, &str)] = &[
    (What::Objects, "Objects", "Trees, fences, houses: the objects of the list below"),
    (What::TallGrass, "Tall grass", "The grass where wild Pokémon appear"),
    (What::Path, "Path", "A path of dirt that melts into the grass"),
    (What::Floor, "Floor", "Paving, wood, sand and other grounds, with round corners and a border"),
    (What::Water, "Water", "Ponds: the ground is dug and filled with the water of the game, to surf on"),
    (What::Cliff, "Cliff", "Raise the ground by levels, with a wall on its sides"),
    (What::Stairs, "Stairs", "Stairs against a cliff of one level"),
    (What::Ground, "Ground type", "What a tile allows: walk, blocked, ledge, water..."),
    (What::Height, "Height", "Raise or lower the ground"),
    (What::Events, "Events", "Characters, doors, signs and triggers"),
];

impl What {
    fn tool(self) -> Tool {
        match self {
            What::Ground | What::Height => Tool::Properties,
            What::Events => Tool::Select,
            _ => Tool::Ground,
        }
    }

    /// The brushes that make sense for it (the first ones of `BRUSHES`).
    fn brushes(self) -> usize {
        match self {
            What::Objects | What::Ground => 5,
            What::TallGrass | What::Path | What::Floor | What::Water => 4,
            What::Height => 2,
            _ => 0,
        }
    }
}

/// What the panel asks of the page.
#[derive(Default)]
pub(super) struct Side {
    pub(super) action: Option<Action>,
    /// An entry of the catalogue of the objects that was clicked.
    pub(super) dropped: Option<usize>,
    /// A model of the catalogue of the characters that was clicked.
    pub(super) npc_pick: Option<u16>,
    pub(super) events_changed: bool,
    pub(super) create_map: bool,
    /// Tiles were changed from the panel.
    pub(super) redraw: bool,
    /// What the selection of tiles asks.
    pub(super) area: Option<super::area::Command>,
}

/// A button of a row of choices: filled when it is the chosen one.
pub(super) fn choice(ui: &mut egui::Ui, name: &str, tip: &str, on: bool) -> bool {
    let text = egui::RichText::new(name);
    let (text, fill) = if on { (text.color(egui::Color32::WHITE), Some(color::ACCENT)) } else { (text, None) };
    let (response, clicked) = widget::button_response(ui, text, fill);
    if !tip.is_empty() {
        response.on_hover_text(tip);
    }
    clicked
}

/// A number of the selection. Gives the new value when the user is done with it: the drag or the typing ended, or a key changed it.
fn number(ui: &mut egui::Ui, name: &str, current: f32, step: f32, range: std::ops::RangeInclusive<f32>) -> Option<f32> {
    let key = ui.id().with(("number", name));
    let mut value = ui.data(|d| d.get_temp::<f32>(key)).unwrap_or(current);
    ui.label(egui::RichText::new(name).weak());
    let response = widget::decimal(ui, &mut value, step, range);
    let busy = response.dragged() || response.has_focus();
    let done = response.drag_stopped() || response.lost_focus() || (response.changed() && !busy);
    if busy && !done {
        ui.data_mut(|d| d.insert_temp(key, value));
        return None;
    }
    ui.data_mut(|d| d.remove::<f32>(key));
    (done && (value - current).abs() > 1e-3).then_some(value)
}

impl Viewer {
    /// The buttons of the modes, in the bar at the top.
    pub(super) fn mode_buttons(&mut self, ui: &mut egui::Ui, cmd: &mut chrome::Commands) {
        ui.separator();
        if choice(ui, "Free", "Select what is on the map, then move, rotate and resize it (B)", self.build.is_none() && !self.map_tools) {
            cmd.build = Some(None);
        }
        if choice(ui, "Build", "Add new things to the map with a brush (B)", self.build.is_some() && !self.map_tools) {
            cmd.build = Some(Some(self.last_what));
        }
        if choice(ui, "Map tools", "The grid of the world (add a map in an empty cell), the open block, the versions", self.map_tools) {
            self.map_tools = !self.map_tools;
            cmd.refresh = true;
        }
    }

    /// Goes to the Free mode (None) or to the Build mode, to add `What`.
    pub(super) fn set_build(&mut self, build: Option<What>, frame: &Frame) {
        self.map_tools = false;
        // The selection of tiles belongs to the Free mode.
        self.area.on &= build.is_none();
        self.modal = None;
        self.placing = false;
        let was_events = self.build == Some(What::Events);
        self.build = build;
        let tool = build.map_or(Tool::Select, What::tool);
        self.set_tool(tool, frame);
        if was_events && build != Some(What::Events) {
            self.set_events_focus(false, frame);
        }
        let Some(what) = build else {
            self.status = "Free: click an object or an event. G moves, R rotates, S resizes.".into();
            return;
        };
        self.last_what = what;
        self.grass_tool = None;
        self.height_tool = (what == What::Height).then_some(1.0);
        if what.tool() == Tool::Ground {
            self.draw.cells.clear();
            self.draw.anchor = None;
            // What the brush draws: the object of another choice does not stay.
            let drawn = self.draw.object.as_ref().map(|o| o.1.as_str());
            if matches!(what, What::Objects) && matches!(drawn, Some(TALL_GRASS | SOFT_PATH | FLOOR | WATER)) {
                self.draw.object = None;
            }
            match what {
                What::TallGrass => match self.grass_sample() {
                    Some(sample) => self.draw.object = Some((sample, TALL_GRASS.to_string())),
                    None => self.status = "No block of the game has tall grass to copy.".into(),
                },
                What::Path => match self.soft_piece() {
                    Ok(piece) => self.draw.object = Some((piece, SOFT_PATH.to_string())),
                    Err(message) => {
                        self.draw.object = None;
                        self.status = format!("Cannot draw the path: {message}");
                    }
                },
                What::Water => match self.water_piece() {
                    Ok((piece, _)) => self.draw.object = Some((piece, WATER.to_string())),
                    Err(message) => {
                        self.draw.object = None;
                        self.status = format!("Cannot draw water: {message}");
                    }
                },
                What::Floor => match self.soft_piece() {
                    Ok(piece) => self.draw.object = Some((piece, FLOOR.to_string())),
                    Err(message) => {
                        self.draw.object = None;
                        self.status = format!("Cannot draw floors: {message}");
                    }
                },
                _ => {}
            }
            match what {
                What::Cliff => self.draw.brush = Brush::Cliff,
                What::Stairs => self.draw.brush = Brush::Stairs,
                _ if !ALL_BRUSHES[..what.brushes()].contains(&self.draw.brush) => self.draw.brush = Brush::Pencil,
                _ => {}
            }
        }
        if what.tool() == Tool::Properties && !ALL_BRUSHES[..what.brushes()].contains(&self.draw.shape) {
            self.draw.shape = Brush::Pencil;
        }
        if what == What::Events {
            self.set_events_focus(true, frame);
        }
    }

    /// The panel on the right.
    pub(super) fn side_panel(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, side: &mut Side) {
        if self.map_tools {
            egui::ScrollArea::vertical().id_salt("map_tools").auto_shrink([false, false]).show(ui, |ui| self.map_tools_ui(ui, side));
            return;
        }
        match self.build {
            None => {
                egui::ScrollArea::vertical().id_salt("free").auto_shrink([false, false]).show(ui, |ui| {
                    if self.events_mode {
                        side.events_changed |= self.events_ui(ui);
                    } else {
                        self.free_ui(ui, side);
                    }
                });
            }
            Some(what) => self.build_ui(ctx, ui, what, side),
        }
    }

    fn map_tools_ui(&mut self, ui: &mut egui::Ui, side: &mut Side) {
        // First: the user adds a map here, and must see it without a scroll.
        ui.label(chrome::section_title("Grid of the world"));
        side.create_map |= self.new_map_ui(ui);
        ui.add_space(6.0);
        self.versions_ui(ui);
        ui.add_space(6.0);
        self.block_tools_ui(ui);
        ui.add_space(6.0);
        self.camera_list_ui(ui);
        ui.add_space(6.0);
        ui.label(chrome::section_title("Picture of the map"));
        ui.horizontal_wrapped(|ui| {
            if widget::button_tip(ui, "Export this block", "A PNG of the block seen from above") {
                self.export_picture(false);
            }
            if widget::button_tip(ui, "Export the world", "A PNG of all the blocks of this world seen from above") {
                self.export_picture(true);
            }
        });
        ui.add_space(6.0);
        side.events_changed |= self.matrix_ui(ui);
    }

    fn free_ui(&mut self, ui: &mut egui::Ui, side: &mut Side) {
        let some = !self.selected.is_empty();
        ui.horizontal_wrapped(|ui| {
            for (kind, key) in [(Kind::Move, "G"), (Kind::Turn, "R"), (Kind::Size, "S")] {
                let on = self.modal.as_ref().is_some_and(|m| m.kind == kind);
                if choice(ui, &format!("{}  {key}", kind.name()), "Move the pointer, then click to confirm (Esc: cancel)", on) {
                    self.start_modal(kind);
                }
            }
        });
        ui.add_space(6.0);
        let grid = self.editor.grid();
        side.area = self.area.ui(ui, grid, &crate::stamps::folder());
        ui.add_space(6.0);
        ui.label(chrome::section_title("Selection"));
        ui.label(match self.selected.len() {
            0 => "Nothing selected: click an object or an event.".to_string(),
            1 => "1 object".to_string(),
            n => format!("{n} objects"),
        });
        if some {
            self.selection_numbers(ui, side);
            ui.horizontal_wrapped(|ui| {
                if choice(ui, "Duplicate", "Copy the selection next to it (D)", false) {
                    side.action = Some(Action::Duplicate);
                }
                if choice(ui, "Delete", "Delete the selection (Del or X)", false) {
                    side.action = Some(Action::Delete);
                }
                if choice(ui, "Grow", "Add the pieces that touch the selection: for a house (E)", false) {
                    side.action = Some(Action::Grow);
                }
                if choice(ui, "Copy out", "Keep the selection to paste it in another block (Ctrl+C)", false) {
                    side.action = Some(Action::CopyOut);
                }
                if choice(ui, "\u{2605} Favorite", "Keep the selection in the objects of Build, with a star", false) {
                    self.favorite_selection();
                }
            });
        }
        if choice(ui, "Paste", "Put the copied object in this block (Ctrl+V)", false) {
            side.action = Some(Action::Paste);
        }
        ui.add_space(8.0);
        ui.label(chrome::section_title("When you move an object"));
        widget::checkbox(ui, &mut self.snap, "Snap to the tiles").on_hover_text("A move goes by whole tiles (Ctrl does the opposite)");
        widget::checkbox(ui, &mut self.walls_follow, "Blocked tiles follow the objects").on_hover_text("The blocked tiles (where one cannot walk) under an object move, turn and grow with it");
        widget::checkbox(ui, &mut self.events_follow, "Events follow the objects").on_hover_text("The warps, signs, props and characters under an object move with it");
        ui.add_space(8.0);
        if widget::checkbox(ui, &mut self.show_objects, "Show the objects with marks").changed() {
            self.marks_changed = true;
        }
    }

    /// The menu of a right click on the map, as a 3D modeller has it: what can be done with the selection.
    pub(super) fn selection_menu(&mut self, ui: &mut egui::Ui, action: &mut Option<Action>) {
        ui.set_min_width(170.0);
        let mut chosen = false;
        let mut row = |ui: &mut egui::Ui, text: &str| {
            let clicked = widget::menu_row(ui, false, text).clicked();
            chosen |= clicked;
            clicked
        };
        if !self.selected.is_empty() {
            for (kind, key) in [(Kind::Move, "G"), (Kind::Turn, "R"), (Kind::Size, "S")] {
                if row(ui, &format!("{}  ({key})", kind.name())) {
                    self.start_modal(kind);
                }
            }
            ui.separator();
            for (name, what) in [("Duplicate  (D)", Action::Duplicate), ("Delete  (X)", Action::Delete), ("Grow  (E)", Action::Grow), ("Copy out  (Ctrl+C)", Action::CopyOut)] {
                if row(ui, name) {
                    *action = Some(what);
                }
            }
            if row(ui, "\u{2605} Add to the favorites") {
                self.favorite_selection();
            }
            ui.separator();
        }
        if row(ui, "Paste  (Ctrl+V)") {
            *action = Some(Action::Paste);
        }
        if chosen {
            ui.close_menu();
        }
    }

    /// The place, the turn and the size of the selection, as numbers.
    fn selection_numbers(&mut self, ui: &mut egui::Ui, side: &mut Side) {
        let Some(pivot) = self.pivot() else { return };
        let single = (self.selected.len() == 1).then(|| (self.editor.instances[self.selected[0]].yaw, self.editor.instances[self.selected[0]].scale[0]));
        let mut change = None;
        let origin = self.tile_origin();
        ui.horizontal(|ui| {
            // (The same tiles as the status bar and the axes.)
            let tile_x = (pivot[0] - origin.x) / TILE;
            let tile_z = (pivot[2] - origin.z) / TILE;
            let short = |v: f32| (v * 10.0).round() / 10.0;
            if let Some(x) = number(ui, "Tile X", short(tile_x), 0.5, -100.0..=2000.0) {
                change = Some(Change::Move([(x - tile_x) * TILE, 0.0, 0.0]));
            }
            if let Some(z) = number(ui, "Tile Z", short(tile_z), 0.5, -100.0..=2000.0) {
                change = Some(Change::Move([0.0, 0.0, (z - tile_z) * TILE]));
            }
        });
        ui.horizontal(|ui| {
            if let Some(y) = number(ui, "Height", pivot[1].round(), 1.0, -2000.0..=2000.0) {
                change = Some(Change::Move([0.0, y - pivot[1], 0.0]));
            }
        });
        ui.horizontal(|ui| {
            // One object: its own turn and size. Several: how much more.
            let turn = single.map_or(0.0, |s| s.0.to_degrees().round());
            if let Some(to) = number(ui, "Rotation \u{b0}", turn, 15.0, -180.0..=180.0) {
                change = Some(Change::Turn((to - turn).to_radians()));
            }
            let size = single.map_or(100.0, |s| (s.1 * 100.0).round());
            if let Some(to) = number(ui, "Size %", size, 10.0, SMALLEST * 100.0..=LARGEST * 100.0) {
                change = Some(Change::Size([to / size; 3]));
            }
        });
        // (The page applies a change once the panel is drawn.)
        if let Some(change) = change {
            side.action = Some(Action::Change(change));
        }
    }

    fn build_ui(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, what: What, side: &mut Side) {
        let mut wanted = None;
        ui.label(egui::RichText::new("What").weak());
        ui.horizontal_wrapped(|ui| {
            for (value, name, tip) in WHAT {
                if choice(ui, name, tip, *value == what) && *value != what {
                    wanted = Some(*value);
                }
            }
        });
        if let Some(wanted) = wanted {
            side.action = Some(Action::Build(wanted));
        }
        ui.separator();
        if what.brushes() > 0 {
            ui.label(egui::RichText::new("How").weak());
            self.brush_ui(ui, what);
        }
        match what {
            What::Objects => {
                widget::checkbox(ui, &mut self.draw.borders, "Path with a border of grass").on_hover_text("The tiles that you draw are a path: strips of grass go along its sides and follow what you add or erase");
                self.catalog_start();
                self.ensure_mine();
                side.dropped = self.catalog_ui(ctx, ui);
            }
            What::Events => {
                let mut sub = usize::from(self.npc_tab);
                widget::tabs(ui, "overworld_build_events", &["Events", "Characters"], &mut sub);
                self.npc_tab = sub == 1;
                ui.add_space(4.0);
                if self.npc_tab {
                    side.npc_pick = self.npc_ui(ctx, ui);
                } else {
                    egui::ScrollArea::vertical().id_salt("build_events").auto_shrink([false, false]).show(ui, |ui| side.events_changed |= self.events_ui(ui));
                }
            }
            _ => {
                egui::ScrollArea::vertical().id_salt("build").auto_shrink([false, false]).show(ui, |ui| {
                    match what {
                        What::Path => {
                            if choice(ui, "Plain grass", "Makes the grass of the whole block one light grass: the shade painted on the ground goes away", false) {
                                self.draw.plain_asked = true;
                            }
                        }
                        What::Floor => self.floor_ui(ui),
                        What::Water => {
                            widget::help(ui, "Draw on grass: the ground goes one level down, with banks, and takes the water of the game. The player crosses it with Surf. The eraser fills it again.");
                        }
                        What::Cliff => {
                            ui.horizontal(|ui| {
                                ui.label("Level").on_hover_text("The height that the drag gives to the ground, in tiles. 0 is the plain ground.");
                                let mut level = self.draw.level.unwrap_or(1);
                                if chrome::spin_with(ui, &mut level, 0.0, MAX_LEVEL as f64, |d| d) {
                                    self.draw.level = Some(level);
                                }
                            });
                            widget::help(ui, "Drag a rectangle: the ground takes the level. Level 0 takes the cliff away.");
                        }
                        What::Stairs => {
                            widget::help(ui, "Click a tile next to a cliff of one level. Click it again to take the stairs away.");
                        }
                        What::TallGrass => self.grass_ui(ui, &mut side.redraw),
                        What::Ground => side.redraw |= self.ground_values_ui(ui),
                        What::Height => {
                            ui.horizontal(|ui| {
                                for (sign, name) in [(1.0, "Raise"), (-1.0, "Lower")] {
                                    if choice(ui, name, "Click or drag: the corners of the tiles move (the walking height too)", self.height_tool == Some(sign)) {
                                        self.height_tool = Some(sign);
                                    }
                                }
                                ui.label("by");
                                chrome::spin_with(ui, &mut self.height_step, 1.0, 20.0, |d| d);
                            });
                        }
                        _ => {}
                    }
                });
            }
        }
    }

    fn brush_ui(&mut self, ui: &mut egui::Ui, what: What) {
        let ground = what.tool() == Tool::Properties;
        let brush = if ground { self.draw.shape } else { self.draw.brush };
        let mut chosen = ALL_BRUSHES.iter().position(|&b| b == brush).unwrap_or(0);
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            for (i, name) in BRUSHES[..what.brushes()].iter().enumerate() {
                if choice(ui, name, "", i == chosen) && i != chosen {
                    chosen = i;
                    changed = true;
                }
            }
        });
        if changed {
            if ground {
                self.draw.shape = ALL_BRUSHES[chosen];
            } else {
                self.draw.brush = ALL_BRUSHES[chosen];
            }
            self.draw.cells.clear();
            self.draw.anchor = None;
        }
        let size = if ground { &mut self.brush_size } else { &mut self.draw.size };
        if matches!(ALL_BRUSHES[chosen], Brush::Pencil | Brush::Eraser) {
            *size = (*size).max(1);
            ui.horizontal(|ui| {
                ui.label("Size (tiles)");
                chrome::spin_with(ui, size, 1.0, 9.0, |d| d);
            });
        }
    }


    /// The value that the brush gives to the tiles.
    /// True when tiles were changed, and the map must be drawn again.
    fn ground_values_ui(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        self.wild_ground_ui(ui);
        ui.label(format!("Giving: {} ({:08x})", tile_style(self.brush).0, self.brush));
        ui.label(egui::RichText::new("Kinds of this block:").weak());
        let rows = super::kinds::rows(&self.editor.tiles, &self.palette);
        match super::kinds::table(ui, &rows, self.brush, self.shown_kind) {
            Some(super::kinds::Command::Take(kind)) => {
                self.brush = kind;
                self.grass_tool = None;
                self.height_tool = None;
            }
            Some(super::kinds::Command::Show(kind)) => self.shown_kind = kind,
            Some(super::kinds::Command::Replace(kind)) => {
                let brush = self.brush;
                self.status = match self.editor.replace_kind(kind, brush) {
                    Ok(count) => format!("{count} tiles changed. Ctrl+Z to go back."),
                    Err(message) => message,
                };
                self.shown_kind = None;
                changed = true;
            }
            None => {}
        }
        if widget::button(ui, "Add the kinds of all the blocks") {
            match crate::data::attribute_values(&self.arc_dir) {
                Ok(values) => {
                    self.palette = values.into_iter().take(60).collect();
                    self.status = format!("{} kinds from all the blocks.", self.palette.len());
                }
                Err(message) => self.status = format!("Cannot read the blocks: {message}"),
            }
        }
        changed
    }
}
