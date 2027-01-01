//! The "Draw" tool: the map seen from above, with a pencil, a rectangle and a fill for the tiles of the ground and for the
//! objects (the trees) of the catalogue. All that one drag draws is one step of the undo.

use std::collections::HashSet;

use eframe::egui;
use glam::{Vec3, Vec4};

use super::{tile_under, Viewer, BLOCK_HALF, TILE, TILE_LIFT};
use crate::edit::Portable;

/// The name of the object that is drawn with the button of the tall grass.
pub(super) const TALL_GRASS: &str = "tall grass";
pub(super) const SOFT_PATH: &str = "soft dirt path";
pub(super) const FLOOR: &str = "floor";
pub(super) const WATER: &str = "water";

pub(super) const BRUSHES: [&str; 7] = ["Pencil", "Rectangle", "Fill", "Eraser", "Pick", "Cliff", "Stairs"];
/// The highest level of the cliffs.
pub(super) const MAX_LEVEL: usize = 4;

/// An object lower than this, in game units, is part of the ground for the pipette.
const FLAT: f32 = 6.0;

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Brush {
    #[default]
    Pencil,
    Rectangle,
    Fill,
    Eraser,
    Pick,
    Cliff,
    Stairs,
}

pub(super) const ALL_BRUSHES: [Brush; 7] = [Brush::Pencil, Brush::Rectangle, Brush::Fill, Brush::Eraser, Brush::Pick, Brush::Cliff, Brush::Stairs];

#[derive(Default)]
pub(super) struct DrawState {
    pub(super) brush: Brush,
    /// The brush of Ground properties.
    pub(super) shape: Brush,
    /// The side of the square of the pencil and of the eraser, in tiles.
    pub(super) size: usize,
    /// The object of the catalogue that is drawn, with its name. Without it, the armed tile is drawn.
    pub(super) object: Option<(Portable, String)>,
    /// The level that the cliff brush gives to the ground (None: not chosen yet, so 1).
    pub(super) level: Option<usize>,
    /// The wall of the cliffs, once it was taken from the game.
    wall: Option<Portable>,
    /// The stairs, once they were taken from the game.
    stairs: Option<Portable>,
    /// True when the drawn tiles are a path that gets a border of grass.
    pub(super) borders: bool,
    /// What the tiles of the path look like: the last tile that was drawn with a border.
    path_look: String,
    /// The floor that the brush puts, with its edge, and its picture as the panel shows it.
    pub(super) floor: usize,
    pub(super) edge: crate::editor::Edge,
    pub(super) floor_preview: Option<(usize, Option<egui::TextureHandle>)>,
    /// The water of the game and the value of its tiles, once they were taken.
    pub(super) water: Option<(Portable, u32)>,
    /// The dirt of the soft path, once it was taken from the game.
    soft: Option<Portable>,
    /// The strip of the border, once it was taken from the game.
    strip: Option<Portable>,
    /// True when the button of the plain grass was clicked.
    pub(super) plain_asked: bool,
    /// The picture that is traced on the map.
    pub(super) plan: Option<super::plan::Plan>,
    /// The tiles of the drag that goes on, in the order in which the pointer met them.
    pub(super) cells: Vec<(usize, usize)>,
    /// True during a drag that started on the map: it draws, also after it went out of the block and came back.
    dragging: bool,
    /// Where the drag of the rectangle started.
    pub(super) anchor: Option<(usize, usize)>,
    /// The tile under the pointer.
    hover: Option<(usize, usize)>,
    /// The height of the corners of the tiles of a block, with the number of that block.
    heights: Option<(usize, Vec<f32>)>,
}

/// What the pointer did on the map.
pub(super) struct Pointer {
    pub(super) ray: Option<(Vec3, Vec3)>,
    pub(super) pressed: bool,
    pub(super) down: bool,
}

/// The tiles of the square of a pencil that is centered on a tile.
fn square((column, row): (usize, usize), size: usize, (width, height): (usize, usize)) -> impl Iterator<Item = (usize, usize)> {
    let size = size.max(1);
    let first = (size - 1) / 2;
    let columns = column.saturating_sub(first)..(column + size - first).min(width);
    (row.saturating_sub(first)..(row + size - first).min(height)).flat_map(move |r| columns.clone().map(move |c| (c, r)))
}

/// The tiles of the rectangle between two tiles, row after row.
fn rectangle(a: (usize, usize), b: (usize, usize)) -> Vec<(usize, usize)> {
    (a.1.min(b.1)..=a.1.max(b.1)).flat_map(|r| (a.0.min(b.0)..=a.0.max(b.0)).map(move |c| (c, r))).collect()
}

/// The tiles that look like the first one and touch it, by their sides.
fn flood<T: PartialEq>(looks: &[T], (width, height): (usize, usize), start: (usize, usize)) -> Vec<(usize, usize)> {
    let wanted = &looks[start.1 * width + start.0];
    let mut seen = vec![false; width * height];
    let mut open = vec![start];
    let mut found = Vec::new();
    seen[start.1 * width + start.0] = true;
    while let Some((c, r)) = open.pop() {
        found.push((c, r));
        let next = [(c.wrapping_sub(1), r), (c + 1, r), (c, r.wrapping_sub(1)), (c, r + 1)];
        for (c, r) in next {
            if c < width && r < height && !seen[r * width + c] && looks[r * width + c] == *wanted {
                seen[r * width + c] = true;
                open.push((c, r));
            }
        }
    }
    found.sort_by_key(|&(c, r)| (r, c));
    found
}

/// The first tile of each copy of an object of `size` tiles that covers the cells: the copies are side by side from the
/// first cell.
fn copies(cells: &[(usize, usize)], size: (usize, usize)) -> Vec<(i32, i32)> {
    let Some(&first) = cells.first() else { return Vec::new() };
    let (w, h) = (size.0.max(1) as i32, size.1.max(1) as i32);
    let mut seen = HashSet::new();
    cells
        .iter()
        .map(|&(c, r)| ((c as i32 - first.0 as i32).div_euclid(w), (r as i32 - first.1 as i32).div_euclid(h)))
        .filter(|&k| seen.insert(k))
        .map(|(x, y)| (first.0 as i32 + x * w, first.1 as i32 + y * h))
        .collect()
}

/// The tiles that an object covers.
fn footprint(object: &Portable) -> (usize, usize) {
    let tiles = |length: f32| ((length / TILE - 0.25).ceil() as usize).max(1);
    (tiles(object.high[0] - object.low[0]), tiles(object.high[2] - object.low[2]))
}

impl Viewer {
    /// Turns the camera to see the open block from above, with the north at the top.
    pub(super) fn draw_view(&mut self) {
        self.top_view();
    }

    pub(super) fn draw_heights(&mut self) -> &[f32] {
        // Ground properties keeps its own heights, which follow the raised ground.
        if self.tile_mode && self.heights.is_some() {
            return self.heights.as_deref().unwrap_or(&[]);
        }
        let block = self.editor.block_id();
        if self.draw.heights.as_ref().map(|h| h.0) != Some(block) {
            let heights = self.ground_heights();
            self.draw.heights = Some((block, heights));
        }
        self.draw.heights.as_ref().map_or(&[], |h| &h.1)
    }

    /// Reads the pointer on the map: where it draws, and the end of the drag that draws.
    pub(super) fn draw_pointer(&mut self, pointer: Pointer, frame: &super::Frame) {
        let (brush, size) = self.active_brush();
        let grid = self.editor.grid();
        let mut under = None;
        if let Some((origin, direction)) = pointer.ray {
            let heights = self.draw_heights();
            under = tile_under(grid, heights, origin, direction);
            // A press on another block of the world opens that block.
            if under.is_none() && pointer.pressed {
                if let Some(shift) = self.enter_world_block(origin, direction, frame) {
                    let grid = self.editor.grid();
                    let heights = self.draw_heights();
                    under = tile_under(grid, heights, origin - shift, direction);
                }
            }
        }
        self.draw.hover = under;
        if pointer.pressed {
            self.draw.dragging = true;
        }
        let grid = self.editor.grid();
        if let Some(cell) = under {
            match brush {
                Brush::Pick if pointer.pressed && self.tile_mode => {
                    self.brush = self.editor.tiles[cell.1 * grid.0 + cell.0];
                    self.grass_tool = None;
                    self.height_tool = None;
                    self.draw.shape = Brush::Pencil;
                    self.status = format!("Brush: {}.", super::tile_style(self.brush).0);
                    self.draw.dragging = false;
                    return;
                }
                Brush::Pencil | Brush::Eraser if pointer.down && self.draw.dragging => {
                    for c in square(cell, size, grid) {
                        if !self.draw.cells.contains(&c) {
                            self.draw.cells.push(c);
                        }
                    }
                }
                Brush::Rectangle | Brush::Cliff if pointer.down && self.draw.dragging => {
                    let anchor = *self.draw.anchor.get_or_insert(cell);
                    self.draw.cells = rectangle(anchor, cell);
                }
                Brush::Fill if pointer.pressed => {
                    self.draw.cells = if self.tile_mode { flood(&self.editor.tiles, grid, cell) } else { flood(&self.editor.tile_looks(), grid, cell) };
                }
                // The pipette takes a whole object (a tree, a house) when there is one under the pointer, else the tile.
                Brush::Stairs if pointer.pressed => {
                    if let Some((origin, direction)) = pointer.ray {
                        self.draw_stairs(origin, direction, frame);
                    }
                    // One press, one stairway.
                    self.draw.dragging = false;
                    return;
                }
                Brush::Pick if pointer.pressed => {
                    if pointer.ray.is_some_and(|(origin, direction)| self.draw_pick_object(origin, direction)) {
                        // The press that took the object must not draw it.
                        self.draw.dragging = false;
                        return;
                    }
                    self.status = "There is no object here to take.".into();
                    self.draw.dragging = false;
                    return;
                }
                _ => {}
            }
        }
        if !pointer.down {
            self.draw.dragging = false;
            self.draw.anchor = None;
            let cells = std::mem::take(&mut self.draw.cells);
            if !cells.is_empty() {
                self.draw_apply(&cells, frame);
            }
        }
    }

    /// Makes the grass of the block plain, when the button was clicked.
    pub(super) fn draw_asked(&mut self, frame: &super::Frame) {
        if !std::mem::take(&mut self.draw.plain_asked) {
            return;
        }
        self.status = match self.editor.plain_ground() {
            Ok(()) => "The grass of this block is plain.".to_string(),
            Err(message) => format!("Cannot make the grass plain: {message}"),
        };
        self.selected.clear();
        self.refresh(frame);
    }

    /// Takes the object under the pointer to draw it. False when there is no object there.
    fn draw_pick_object(&mut self, origin: Vec3, direction: Vec3) -> bool {
        let Some(hit) = self.pick(origin, direction, false) else { return false };
        let Some(piece) = hit.owner else { return false };
        let pieces = match self.editor.original_mesh(hit.mesh) {
            Some(mesh) => self.editor.building_of(piece, mesh).unwrap_or_else(|_| vec![piece]),
            None => vec![piece],
        };
        match self.editor.portable_of_many(&pieces) {
            // A flat decoration (the wind on a path, a shadow) is not what the pipette is for: the tile under it is.
            Ok(object) if object.high[1] - object.low[1] < FLAT => return false,
            Ok(object) => {
                let mut names: Vec<&str> = object.parts.iter().map(|p| p.material.as_str()).collect();
                names.sort_unstable();
                names.dedup();
                let name = names.join(" + ");
                self.status = format!("Object {name} copied. Drag on the map to draw it.");
                self.draw.object = Some((object, name));
                self.draw.brush = Brush::Pencil;
            }
            Err(message) => self.status = format!("Cannot copy this object: {message}"),
        }
        true
    }

    /// Takes the strip of the border from the game, with its picture.
    fn border_strip(&mut self) -> Result<Portable, String> {
        if let Some(strip) = &self.draw.strip {
            return Ok(strip.clone());
        }
        let strip = crate::editor::border_piece(&self.arc_dir)?;
        let picture = crate::editor::border_picture().to_string();
        let tileset = crate::data::tileset_with(&self.arc_dir, &picture).ok_or("the tileset of the strip is not found")?;
        if let Some(texture) = crate::data::tileset_textures(&self.arc_dir, tileset)?.remove(&picture) {
            self.textures.entry(picture.clone()).or_insert(texture);
        }
        self.draw.strip = Some(strip.clone());
        Ok(strip)
    }

    /// Takes the dirt of the soft path from the game, with its picture.
    pub(super) fn soft_piece(&mut self) -> Result<Portable, String> {
        if let Some(piece) = &self.draw.soft {
            return Ok(piece.clone());
        }
        let piece = crate::editor::soft_piece(&self.arc_dir)?;
        self.draw.soft = Some(piece.clone());
        Ok(piece)
    }

    /// Takes the wall of the cliffs from the game, with its picture.
    fn cliff_wall(&mut self) -> Result<Portable, String> {
        let wall = match &self.draw.wall {
            Some(wall) => wall.clone(),
            None => {
                let wall = crate::editor::wall_piece(&self.arc_dir)?;
                let picture = crate::editor::wall_picture().to_string();
                let tileset = crate::data::tileset_with(&self.arc_dir, &picture).ok_or("the tileset of the wall is not found")?;
                if let Some(texture) = crate::data::tileset_textures(&self.arc_dir, tileset)?.remove(&picture) {
                    self.textures.entry(picture).or_insert(texture);
                }
                self.draw.wall = Some(wall.clone());
                wall
            }
        };
        self.provide_picture(crate::editor::wall_picture())?;
        if let Some(picture) = crate::editor::fringe_picture() {
            self.take_picture(picture)?;
            self.provide_picture(picture)?;
        }
        Ok(wall)
    }

    /// Puts stairs against the cliff that is the nearest to the pointer in its tile, or takes them away.
    fn draw_stairs(&mut self, origin: Vec3, direction: Vec3, frame: &super::Frame) {
        let Some(point) = self.pick(origin, direction, false).map(|hit| hit.point) else { return };
        let (fx, fz) = ((point.x + BLOCK_HALF) / TILE, (point.z + BLOCK_HALF) / TILE);
        let grid = self.editor.grid();
        if fx < 0.0 || fz < 0.0 || fx as usize >= grid.0 || fz as usize >= grid.1 {
            return;
        }
        let (column, row) = (fx as usize, fz as usize);
        let levels = self.editor.tile_levels();
        let (dx, dz) = (fx - column as f32, fz - row as f32);
        // The neighbours that are one level away, the nearest side first.
        let mut sides = [(dx, (column.wrapping_sub(1), row)), (1.0 - dx, (column + 1, row)), (dz, (column, row.wrapping_sub(1))), (1.0 - dz, (column, row + 1))];
        sides.sort_by(|a, b| a.0.total_cmp(&b.0));
        let level = levels[row * grid.0 + column];
        let Some(&(_, other)) = sides.iter().find(|(_, (c, r))| *c < grid.0 && *r < grid.1 && levels[r * grid.0 + c].abs_diff(level) == 1) else {
            self.status = "Click a tile next to a cliff of one level.".into();
            return;
        };
        let result = self.cliff_wall().and_then(|wall| Ok((wall, self.cliff_stairs()?))).and_then(|(wall, stairs)| {
            let mut put = false;
            self.editor.grouped(|editor| {
                put = editor.toggle_stairs(&stairs, &wall, (column, row), other)?;
                Ok(())
            })?;
            Ok(if put { "Stairs put against the cliff.".to_string() } else { "Stairs taken away.".to_string() })
        });
        self.status = result.unwrap_or_else(|message| format!("Cannot draw the stairs: {message}"));
        self.draw.heights = None;
        self.selected.clear();
        self.refresh(frame);
    }

    /// Takes the stairs from the game, with their picture.
    fn cliff_stairs(&mut self) -> Result<Portable, String> {
        let stairs = match &self.draw.stairs {
            Some(stairs) => stairs.clone(),
            None => {
                let stairs = crate::editor::stair_piece(&self.arc_dir)?;
                let picture = crate::editor::stair_picture().to_string();
                let tileset = crate::data::tileset_with(&self.arc_dir, &picture).ok_or("the picture of the stairs is not found")?;
                if let Some(texture) = crate::data::tileset_textures(&self.arc_dir, tileset)?.remove(&picture) {
                    self.textures.entry(picture).or_insert(texture);
                }
                self.draw.stairs = Some(stairs.clone());
                stairs
            }
        };
        self.provide_picture(crate::editor::stair_picture())?;
        Ok(stairs)
    }

    /// Puts the ground of the tiles at the level of the cliff brush.
    fn draw_cliff(&mut self, cells: &[(usize, usize)]) -> Result<String, String> {
        let wall = self.cliff_wall()?;
        let wanted: HashSet<(usize, usize)> = cells.iter().copied().collect();
        let level = self.draw.level.unwrap_or(1) as i32;
        let mut moved = 0;
        self.editor.grouped(|editor| {
            moved = editor.set_level(&wall, &wanted, level, None)?;
            Ok(())
        })?;
        Ok(format!("{moved} tiles are now at level {level}."))
    }

    /// Gives to the block the picture of the strip when its tileset does not have it.
    fn provide_border_picture(&mut self) -> Result<(), String> {
        self.provide_picture(crate::editor::border_picture())
    }

    /// Takes the water of the ponds from the game, with its pictures and the value of its tiles.
    pub(super) fn water_piece(&mut self) -> Result<(Portable, u32), String> {
        if self.draw.water.is_none() {
            self.draw.water = Some((crate::editor::water_piece(&self.arc_dir)?, crate::editor::water_value(&self.arc_dir)?));
        }
        for picture in crate::editor::water_pictures() {
            self.take_picture(picture)?;
        }
        self.draw.water.clone().ok_or_else(|| "no water".into())
    }

    /// Makes ponds of the cells.
    fn draw_water(&mut self, cells: &[(usize, usize)]) -> Result<String, String> {
        let (water, value) = self.water_piece()?;
        let wall = self.cliff_wall()?;
        for picture in crate::editor::water_pictures() {
            self.provide_picture(picture)?;
        }
        let dirt = if self.editor.floor_tiles().is_empty() { None } else { Some(self.soft_piece()?) };
        let grid = self.editor.grid();
        let heights = self.draw_heights().to_vec();
        let corner = |x: f32, z: f32| heights.get((z as usize).min(grid.1) * (grid.0 + 1) + (x as usize).min(grid.0)).copied().unwrap_or(0.0);
        let plain = self.plain_value();
        let old = self.editor.water_tiles();
        let new: HashSet<(usize, usize)> = cells.iter().copied().filter(|c| !old.contains_key(c)).collect();
        let mut count = old.len();
        self.editor.grouped(|editor| {
            // What stands on the tiles goes: objects, floors and tall grass.
            editor.erase_tiles(&new)?;
            if let Some(dirt) = &dirt {
                editor.erase_floor(dirt, &new, corner)?;
            }
            for &(column, row) in &new {
                if (31..=37).contains(&(editor.tiles[row * grid.0 + column] >> 24)) {
                    editor.stamp_grass(None, column, row, corner(column as f32, row as f32))?;
                    editor.paint(column, row, 1, plain);
                }
            }
            count = editor.paint_water(&wall, &water, cells, value)?;
            Ok(())
        })?;
        // The ground moved.
        self.draw.heights = None;
        let left = cells.len() - cells.iter().filter(|c| self.editor.water_tiles().contains_key(c)).count();
        let why = if left > 0 { format!(" {left} tiles stay dry: draw on grass, not on a path.") } else { String::new() };
        Ok(format!("{count} tiles of water. One crosses them with Surf.{why}"))
    }

    /// Takes a picture of the game to show it, whatever tileset has it.
    pub(super) fn take_picture(&mut self, name: &str) -> Result<(), String> {
        if !self.textures.contains_key(name) {
            let tileset = crate::data::tileset_with(&self.arc_dir, name).ok_or("the picture is not found in the tilesets of the game")?;
            if let Some(texture) = crate::data::tileset_textures(&self.arc_dir, tileset)?.remove(name) {
                self.textures.insert(name.to_string(), texture);
            }
        }
        Ok(())
    }

    /// Gives to the block a picture of the tileset of Oldale Town when its own tileset does not have it.
    fn provide_picture(&mut self, name: &str) -> Result<(), String> {
        let picture = name.to_string();
        if !self.tileset_pictures.contains(&picture) {
            let tileset = crate::data::tileset_with(&self.arc_dir, &picture).ok_or("the picture is not found in the tilesets of the game")?;
            let blobs = crate::data::tileset_texture_blobs(&self.arc_dir, tileset, &[picture])?;
            self.editor.provide_pictures(blobs);
        }
        Ok(())
    }

    /// Puts the tile or the object that is chosen on the cells, or erases them.
    /// The brush of the tool that is open, and the side of its square.
    fn active_brush(&self) -> (Brush, usize) {
        let (brush, size) = if self.tile_mode { (self.draw.shape, self.brush_size) } else { (self.draw.brush, self.draw.size) };
        (brush, if matches!(brush, Brush::Pencil | Brush::Eraser) { size.max(1) } else { 1 })
    }

    fn draw_apply(&mut self, cells: &[(usize, usize)], frame: &super::Frame) {
        if self.tile_mode {
            self.apply_ground(cells, frame);
            return;
        }
        let grid = self.editor.grid();
        let heights = self.draw_heights().to_vec();
        let ground = |column: i32, row: i32| {
            let (c, r) = ((column.max(0) as usize).min(grid.0 - 1), (row.max(0) as usize).min(grid.1 - 1));
            let at = |i: usize, j: usize| heights.get(j * (grid.0 + 1) + i).copied().unwrap_or(0.0);
            (at(c, r) + at(c + 1, r) + at(c, r + 1) + at(c + 1, r + 1)) / 4.0
        };
        // The tiles whose sides can change: the drawn ones and the ones that touch them.
        let around: HashSet<(usize, usize)> = cells.iter().flat_map(|&(c, r)| [(c, r), (c.wrapping_sub(1), r), (c + 1, r), (c, r.wrapping_sub(1)), (c, r + 1)]).filter(|&(c, r)| c < grid.0 && r < grid.1).collect();
        // The borders follow the path that was drawn, also when something else is drawn over it or erased from it.
        let marks = self.draw.borders && self.draw.object.is_none() && self.draw.brush != Brush::Eraser;
        let strip = if marks || (!self.draw.path_look.is_empty() && (self.draw.object.is_none() || self.draw.brush == Brush::Eraser)) {
            match self.border_strip().and_then(|strip| self.provide_border_picture().map(|()| strip)) {
                Ok(strip) => Some(strip),
                Err(message) => {
                    self.status = format!("Cannot draw the border: {message}");
                    return;
                }
            }
        } else {
            None
        };
        let corner = |x: f32, z: f32| heights.get((z as usize).min(grid.1) * (grid.0 + 1) + (x as usize).min(grid.0)).copied().unwrap_or(0.0);
        let mut path_look = self.draw.path_look.clone();
        let borders = |editor: &mut crate::editor::Editor, look: &str| -> Result<(), String> {
            let Some(strip) = strip.as_ref().filter(|_| !look.is_empty()) else { return Ok(()) };
            let path: Vec<bool> = editor.tile_looks().iter().map(|l| l == look).collect();
            editor.redraw_borders(strip, &path, &around, corner).map(|_| ())
        };
        let wet = self.draw.object.as_ref().is_some_and(|o| o.1 == WATER);
        let result: Result<String, String> = if self.draw.brush == Brush::Cliff {
            self.draw_cliff(cells)
        } else if wet && self.draw.brush != Brush::Eraser {
            self.draw_water(cells)
        } else if let Some((dirt, _)) = self.draw.object.clone().filter(|o| o.1 == FLOOR && self.draw.brush != Brush::Eraser) {
            let floor = &crate::editor::floors()[self.draw.floor.min(crate::editor::floors().len() - 1)];
            let edge = self.draw.edge;
            let plain = self.plain_value();
            // The block takes the pictures that its tileset does not have, and the window shows them.
            let mut pictures = vec![floor.picture];
            pictures.extend(edge.picture());
            pictures.extend(self.editor.floor_tiles().iter().flat_map(|(_, f)| f.0.picture()));
            pictures.into_iter().try_for_each(|picture| self.take_picture(picture).and_then(|()| self.provide_picture(picture))).and_then(|()| {
                let mut count = 0;
                self.editor
                    .grouped(|editor| {
                        for &(column, row) in cells {
                            // A floor has no tall grass, nor its encounters.
                            if (31..=37).contains(&(editor.tiles[row * grid.0 + column] >> 24)) {
                                editor.stamp_grass(None, column, row, ground(column as i32, row as i32))?;
                                editor.paint(column, row, 1, plain);
                            }
                        }
                        count = editor.paint_floor(&dirt, floor.picture, edge, cells, corner)?;
                        Ok(())
                    })
                    .map(|()| format!("{} covers {count} tiles.", floor.name))
            })
        } else if let Some((piece, _)) = self.draw.object.clone().filter(|o| o.1 == SOFT_PATH && self.draw.brush != Brush::Eraser) {
            let mut tiles = self.editor.soft_tiles();
            tiles.extend(cells.iter().copied());
            let plain = self.plain_value();
            self.provide_picture(crate::editor::soft_picture()).and_then(|()| {
                self.editor.grouped(|editor| {
                    for &(column, row) in cells {
                        // A path has no tall grass, nor its encounters.
                        if (31..=37).contains(&(editor.tiles[row * grid.0 + column] >> 24)) {
                            editor.stamp_grass(None, column, row, ground(column as i32, row as i32))?;
                            editor.paint(column, row, 1, plain);
                        }
                    }
                    editor.set_soft_path(&piece, &tiles, corner)
                })
            })
            .map(|()| format!("The path covers {} tiles.", tiles.len()))
        } else if self.draw.brush == Brush::Eraser {
            let wanted: HashSet<(usize, usize)> = cells.iter().copied().collect();
            let mut erased = 0;
            let plain = self.plain_value();
            // The soft path loses the erased tiles.
            let pond = self.editor.water_tiles();
            let filled = if wanted.iter().any(|c| pond.contains_key(c)) {
                match self.water_piece().and_then(|water| self.cliff_wall().map(|wall| (water.0, wall))) {
                    Ok(found) => Some(found),
                    Err(message) => {
                        self.status = format!("Cannot take the water away: {message}");
                        return;
                    }
                }
            } else {
                None
            };
            let before = self.editor.soft_tiles();
            let left: HashSet<(usize, usize)> = before.difference(&wanted).copied().collect();
            let soft = if left.len() < before.len() { self.soft_piece().ok() } else { None };
            let floored = self.editor.floor_tiles().values().any(|f| !f.1.is_disjoint(&wanted));
            let dirt = if floored { self.soft_piece().ok() } else { None };
            self.editor
                .grouped(|editor| {
                    // The ponds are filled first: their tiles keep the ground that comes back.
                    let mut dry = wanted.clone();
                    let mut filled_count = 0;
                    if let Some((water, wall)) = &filled {
                        let gone = editor.erase_water(wall, water, &wanted, plain)?;
                        filled_count = gone.len();
                        dry.retain(|c| !gone.contains(c));
                    }
                    erased = editor.erase_tiles(&dry)? + filled_count;
                    if let Some(piece) = &soft {
                        editor.set_soft_path(piece, &left, corner)?;
                        erased += before.len() - left.len();
                    }
                    if let Some(dirt) = &dirt {
                        erased += editor.erase_floor(dirt, &wanted, corner)?;
                    }
                    // The tall grass of the block itself goes away too, with its encounters.
                    for &(column, row) in &wanted {
                        if (31..=37).contains(&(editor.tiles[row * grid.0 + column] >> 24)) {
                            editor.stamp_grass(None, column, row, ground(column as i32, row as i32))?;
                            editor.paint(column, row, 1, plain);
                            erased += 1;
                        }
                    }
                    borders(editor, &path_look)
                })
                .map(|()| format!("{erased} things erased."))
                .inspect(|_| self.draw.heights = None)
        } else if let Some((object, name)) = self.draw.object.clone().filter(|o| o.1 != TALL_GRASS) {
            let size = footprint(&object);
            let places: Vec<[f32; 3]> = copies(cells, size)
                .into_iter()
                .map(|(column, row)| {
                    let x = -BLOCK_HALF + TILE * (column as f32 + size.0 as f32 / 2.0);
                    let z = -BLOCK_HALF + TILE * (row as f32 + size.1 as f32 / 2.0);
                    [x, ground(column + size.0 as i32 / 2, row + size.1 as i32 / 2), z]
                })
                .collect();
            self.editor.import_many(object, &places).map(|n| format!("{n} times {name}."))
        } else {
            // The tall grass is put tile by tile, as a tile of the catalogue: it has its encounters.
            let chosen = self.draw.object.clone();
            let Some((object, name)) = chosen else {
                self.status = "Choose an object in the list first.".into();
                return;
            };
            let grassy = object.parts.iter().any(|p| crate::editor::is_grass_material(&p.material));
            // The encounters follow the picture: a tile with tall grass is a tile of tall grass.
            let is_grass = |v: u32| (31..=37).contains(&(v >> 24));
            let plain = self.plain_value();
            let tall = self.editor.tiles.iter().copied().find(|&v| is_grass(v)).unwrap_or((32 << 24) | (plain & 0x00FF_FFFF));
            let with_height: Vec<(usize, usize, f32)> = cells.iter().map(|&(c, r)| (c, r, ground(c as i32, r as i32))).collect();
            self.editor
                .grouped(|editor| {
                    // Many tiles at once when the block can take them, else one by one.
                    if grassy || editor.stamp_tiles(object.clone(), &with_height).is_err() {
                        for &(column, row, y) in &with_height {
                            editor.stamp_tile(object.clone(), column, row, Some(y))?;
                        }
                    }
                    for &(column, row, _) in &with_height {
                        let old = editor.tiles[row * grid.0 + column];
                        if grassy {
                            editor.paint(column, row, 1, tall);
                        } else if is_grass(old) {
                            editor.paint(column, row, 1, plain);
                        }
                    }
                    if let Some(&(column, row, _)) = with_height.first() {
                        if marks {
                            path_look = editor.tile_looks()[row * grid.0 + column].clone();
                        }
                    }
                    borders(editor, &path_look)
                })
                .map(|()| format!("{} tiles are now {name}.", cells.len()))
        };
        self.draw.path_look = path_look;
        self.status = result.unwrap_or_else(|message| format!("Cannot draw: {message}"));
        self.selected.clear();
        self.refresh(frame);
    }

    /// Shows on the map the tiles that the drag draws, else the one under the pointer.
    pub(super) fn draw_overlay(&mut self, painter: &egui::Painter, rect: egui::Rect) {
        let size = self.active_brush().1;
        let grid = self.editor.grid();
        let cells: Vec<(usize, usize)> = if self.draw.cells.is_empty() { self.draw.hover.map_or_else(Vec::new, |c| square(c, size, grid).collect()) } else { self.draw.cells.clone() };
        if cells.is_empty() {
            return;
        }
        let matrix = self.matrix;
        let heights = self.draw_heights();
        let project = |i: usize, j: usize| {
            let y = heights.get(j * (grid.0 + 1) + i).copied().unwrap_or(0.0) + TILE_LIFT;
            let p = matrix * Vec4::new(-BLOCK_HALF + TILE * i as f32, y, -BLOCK_HALF + TILE * j as f32, 1.0);
            (p.w > 0.0).then(|| egui::pos2(rect.center().x + p.x / p.w * rect.width() / 2.0, rect.center().y - p.y / p.w * rect.height() / 2.0))
        };
        let color = egui::Color32::from_rgba_unmultiplied(255, 220, 60, 90);
        let painter = painter.with_clip_rect(rect);
        for (c, r) in cells {
            let corners: Option<Vec<egui::Pos2>> = [(c, r), (c + 1, r), (c + 1, r + 1), (c, r + 1)].into_iter().map(|(i, j)| project(i, j)).collect();
            if let Some(corners) = corners {
                painter.add(egui::Shape::convex_polygon(corners, color, egui::Stroke::new(1.0f32, egui::Color32::from_rgb(255, 225, 60))));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_brushes_give_the_right_tiles() {
        assert_eq!(square((0, 0), 3, (40, 40)).count(), 4);
        assert_eq!(square((5, 5), 3, (40, 40)).count(), 9);
        assert_eq!(rectangle((3, 2), (1, 1)), vec![(1, 1), (2, 1), (3, 1), (1, 2), (2, 2), (3, 2)]);
        // A wall in the middle column stops the fill.
        let looks: Vec<u8> = (0..9).map(|i| u8::from(i % 3 == 1)).collect();
        assert_eq!(flood(&looks, (3, 3), (0, 0)), vec![(0, 0), (0, 1), (0, 2)]);
        // Trees of 2 x 2 tiles on a rectangle of 4 x 2: two trees, whatever the way of the drag.
        assert_eq!(copies(&rectangle((4, 4), (7, 5)), (2, 2)), vec![(4, 4), (6, 4)]);
        assert_eq!(copies(&[(4, 4), (3, 4)], (2, 2)), vec![(4, 4), (2, 4)]);
    }
}
