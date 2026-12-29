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

//! The Learnset tab: the moves of a species or a form, in four groups.
//!
//! | Group | Where it comes from | What the user can do |
//! | --- | --- | --- |
//! | Level up | the archive 191 (see `gen6_core::learnset`) | change the level and the move, add, delete |
//! | Egg moves | the archive 190 | change the move, add, delete |
//! | Tutor | the bits of the tutors in the species data | add, delete |
//! | TM/HM | the bits of the TMs and HMs in the species data | add, delete |
//!
//! Every row has the columns of the move tables of Bulbapedia: Level, Move, Type, Category, Power, Accuracy
//! and PP. The level-up moves and the egg moves have their own files on the SD card (see `gen6_core::learnset`
//! for the paths and the layout). The TMs and the tutors are bits of the species data file.

use crate::data::SpeciesData;
use crate::learnset_csv;
use crate::machines::{machine_name, moves as machine_moves, tutor_moves, BP_TUTORS, MACHINES};
use crate::move_names::MOVE;
use gen6_core::learnset::{self, EggMoves, LevelUp, LevelUpMove, GAME_LEVEL_UP_MOVES, MAX_LEVEL_UP_MOVES};
use gen6_core::moves::{Category, MoveTable};
use gen6_core::{Dump, Garc, SdCard};
use gen6_ui::theme::color;
use gen6_ui::{egui, widget};

/// The groups of moves, with the name of their button.
const GROUPS: [&str; 4] = ["Level up", "Egg moves", "Tutor", "TM/HM"];

const LEVEL_UP: usize = 0;
const EGG: usize = 1;
const TUTOR: usize = 2;

/// The moves of the special tutors, in the order of the bits of `special_tutor_moves`.
const SPECIAL_TUTORS: [&str; 7] = ["Grass Pledge", "Fire Pledge", "Water Pledge", "Frenzy Plant", "Blast Burn", "Hydro Cannon", "Draco Meteor"];

/// The places of the columns of a row: x and width, in points. Level (or TM, or tutor), Move, Type,
/// Category, Power, Accuracy, PP, delete button.
const COLUMNS: [(f32, f32); 8] = [(0.0, 76.0), (86.0, 210.0), (304.0, 92.0), (404.0, 96.0), (508.0, 52.0), (568.0, 70.0), (646.0, 44.0), (700.0, 28.0)];

/// The width of a table, in points.
const TABLE_WIDTH: f32 = 736.0;

/// The height of a row, in points.
const ROW_HEIGHT: f32 = 40.0;
/// The number of rows that a table shows at once. More rows scroll inside the table.
const VISIBLE_ROWS: usize = 10;

/// The height of a row of the list of choices, in points.
const CHOICE_HEIGHT: f32 = 28.0;

/// The column that orders a moves table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SortColumn {
    /// Level for Level up, index for Egg moves, Tutor for Tutor, TM/HM for TM/HM.
    #[default]
    First,
    Move,
    Type,
    Category,
    Power,
    Accuracy,
    Pp,
}

/// The column that orders the move picker dropdown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MoveSortColumn {
    #[default]
    Move,
    Type,
    Category,
    Power,
    Accuracy,
    Pp,
}

/// The width of the move picker dropdown, in points.
const MOVE_PICKER_WIDTH: f32 = 560.0;

/// The height of a row in the move picker dropdown, in points.
const MOVE_ROW_HEIGHT: f32 = 28.0;

/// The columns of the move picker dropdown: x position, width, header label, sort column.
const MOVE_PICKER_COLUMNS: [(f32, f32, &str, MoveSortColumn); 6] = [
    (6.0, 180.0, "Move", MoveSortColumn::Move),
    (190.0, 84.0, "Type", MoveSortColumn::Type),
    (278.0, 96.0, "Category", MoveSortColumn::Category),
    (378.0, 52.0, "Power", MoveSortColumn::Power),
    (434.0, 64.0, "Accuracy", MoveSortColumn::Accuracy),
    (502.0, 42.0, "PP", MoveSortColumn::Pp),
];

/// Compares two moves for table sorting.
fn compare_moves(
    col: SortColumn,
    descending: bool,
    a_first: (u16, &str),
    a_id: u16,
    a_info: Option<gen6_core::moves::Move>,
    a_index: usize,
    b_first: (u16, &str),
    b_id: u16,
    b_info: Option<gen6_core::moves::Move>,
    b_index: usize,
) -> std::cmp::Ordering {
    let ord = match col {
        SortColumn::First => {
            if a_first.0 != b_first.0 {
                a_first.0.cmp(&b_first.0)
            } else {
                a_first.1.cmp(b_first.1)
            }
        }
        SortColumn::Move => move_name(a_id).to_lowercase().cmp(&move_name(b_id).to_lowercase()),
        SortColumn::Type => {
            let a_type = a_info.map_or_else(|| "-".to_string(), |m| gen6_species_base::type_name(m.kind));
            let b_type = b_info.map_or_else(|| "-".to_string(), |m| gen6_species_base::type_name(m.kind));
            a_type.cmp(&b_type)
        }
        SortColumn::Category => {
            let cat_val = |c: Option<gen6_core::moves::Move>| match c.map(|m| m.category) {
                Some(Category::Physical) => 0,
                Some(Category::Special) => 1,
                Some(Category::Status) => 2,
                None => 3,
            };
            cat_val(a_info).cmp(&cat_val(b_info))
        }
        SortColumn::Power => {
            let a_pow = a_info.map_or(0, |m| m.power);
            let b_pow = b_info.map_or(0, |m| m.power);
            a_pow.cmp(&b_pow)
        }
        SortColumn::Accuracy => {
            let a_acc = a_info.map_or(0, |m| m.accuracy);
            let b_acc = b_info.map_or(0, |m| m.accuracy);
            a_acc.cmp(&b_acc)
        }
        SortColumn::Pp => {
            let a_pp = a_info.map_or(0, |m| m.pp);
            let b_pp = b_info.map_or(0, |m| m.pp);
            a_pp.cmp(&b_pp)
        }
    };
    let ord = if descending { ord.reverse() } else { ord };
    ord.then_with(|| a_first.cmp(&b_first)).then_with(|| a_index.cmp(&b_index))
}

/// The number of a move from its name. `None` when the name is not in the list.
fn move_id(name: &str) -> Option<u16> {
    (1..=MOVE.len() as u16).find(|&id| move_name(id) == name || MOVE[usize::from(id) - 1] == name)
}

/// The name of a move.
pub(crate) fn move_name(id: u16) -> &'static str {
    if let Some(name) = crate::custom_moves::name_of(id) {
        return name;
    }
    (id as usize).checked_sub(1).and_then(|place| MOVE.get(place)).copied().unwrap_or("-")
}

/// Where a tutor move is in the species data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Slot {
    /// A bit of `special_tutor_moves`.
    Special(usize),
    /// A bit of one of the four words of `bp_tutor_moves`: (tutor, bit).
    Bp(usize, usize),
}

impl Slot {
    /// Every tutor move of the game, with its move number.
    pub(crate) fn all() -> Vec<(Slot, u16)> {
        let special = (0..SPECIAL_TUTORS.len()).map(|bit| (Slot::Special(bit), move_id(SPECIAL_TUTORS[bit]).unwrap_or(0)));
        let now = tutor_moves();
        let bp = BP_TUTORS.iter().enumerate().flat_map(|(tutor, moves)| (0..moves.len()).map(move |bit| (tutor, bit))).enumerate().map(|(at, (tutor, bit))| (Slot::Bp(tutor, bit), now[at]));
        special.chain(bp).collect()
    }

    /// The name of the tutor, as the first column shows it.
    fn label(self) -> String {
        match self {
            Slot::Special(_) => "Special".to_string(),
            Slot::Bp(tutor, _) => format!("BP {}", tutor + 1),
        }
    }

    /// True when the species can learn this move.
    pub(crate) fn is_set(self, data: &SpeciesData) -> bool {
        match self {
            Slot::Special(bit) => data.special_tutor_moves >> bit & 1 == 1,
            Slot::Bp(tutor, bit) => data.bp_tutor_moves[tutor] >> bit & 1 == 1,
        }
    }

    /// Lets the species learn this move, or not.
    pub(crate) fn set(self, data: &mut SpeciesData, on: bool) {
        let (word, bit) = match self {
            Slot::Special(bit) => (&mut data.special_tutor_moves, bit),
            Slot::Bp(tutor, bit) => (&mut data.bp_tutor_moves[tutor], bit),
        };
        if on {
            *word |= 1 << bit;
        } else {
            *word &= !(1 << bit);
        }
    }
}

/// True when the species can learn the TM or HM of a bit.
pub(crate) fn machine_is_set(data: &SpeciesData, bit: usize) -> bool {
    data.tm_hm_moves[bit / 32] >> (bit % 32) & 1 == 1
}

/// Lets the species learn the TM or HM of a bit, or not.
pub(crate) fn set_machine(data: &mut SpeciesData, bit: usize, on: bool) {
    if on {
        data.tm_hm_moves[bit / 32] |= 1 << (bit % 32);
    } else {
        data.tm_hm_moves[bit / 32] &= !(1 << (bit % 32));
    }
}

/// The color of a type, as on Bulbapedia.
fn type_color(kind: u8) -> egui::Color32 {
    const COLORS: [(u8, u8, u8); 18] = [
        (168, 168, 120), // Normal
        (192, 48, 40),   // Fighting
        (168, 144, 240), // Flying
        (160, 64, 160),  // Poison
        (224, 192, 104), // Ground
        (184, 160, 56),  // Rock
        (168, 184, 32),  // Bug
        (112, 88, 152),  // Ghost
        (184, 184, 208), // Steel
        (240, 128, 48),  // Fire
        (104, 144, 240), // Water
        (120, 200, 80),  // Grass
        (248, 208, 48),  // Electric
        (248, 88, 136),  // Psychic
        (152, 216, 216), // Ice
        (112, 56, 248),  // Dragon
        (112, 88, 72),   // Dark
        (238, 153, 172), // Fairy
    ];
    let (r, g, b) = COLORS.get(kind as usize).copied().unwrap_or((120, 120, 120));
    egui::Color32::from_rgb(r, g, b)
}

/// The color of a category.
fn category_color(category: Category) -> egui::Color32 {
    match category {
        Category::Physical => egui::Color32::from_rgb(214, 90, 40),
        Category::Special => egui::Color32::from_rgb(70, 120, 220),
        Category::Status => egui::Color32::from_rgb(130, 134, 150),
    }
}

/// The rectangle of a column inside a row.
fn column(row: egui::Rect, place: usize) -> egui::Rect {
    let (x, width) = COLUMNS[place];
    egui::Rect::from_min_size(egui::pos2(row.left() + x, row.top()), egui::vec2(width, row.height()))
}

/// A rounded label with a fill. Returns its rectangle.
pub(crate) fn pill(painter: &egui::Painter, left_center: egui::Pos2, text: &str, fill: egui::Color32, ink: egui::Color32, font_size: f32) -> egui::Rect {
    let galley = painter.layout_no_wrap(text.to_string(), egui::FontId::proportional(font_size), ink);
    let rect = egui::Rect::from_min_size(egui::pos2(left_center.x, left_center.y - 11.0), egui::vec2(galley.size().x + 18.0, 22.0));
    painter.rect_filled(rect, egui::Rounding::same(11.0), fill);
    painter.galley(egui::pos2(rect.left() + 9.0, rect.center().y - galley.size().y / 2.0), galley, ink);
    rect
}

/// A type as a colored label. The text is dark on a light color.
pub(crate) fn type_pill(painter: &egui::Painter, left_center: egui::Pos2, kind: u8, font_size: f32) -> egui::Rect {
    // The icon of the game, when the dump has it.
    if let Some(rect) = crate::battle_icons::paint_type(painter, kind, left_center) {
        return rect;
    }
    let fill = type_color(kind);
    let light = fill.r() as u32 * 299 + fill.g() as u32 * 587 + fill.b() as u32 * 114 > 170_000;
    let ink = if light { egui::Color32::from_rgb(40, 40, 50) } else { color::WHITE };
    pill(painter, left_center, &gen6_species_base::type_name(kind), fill, ink, font_size)
}

/// An entry of a list of choices.
pub(crate) struct Choice {
    pub(crate) label: String,
    /// The type of the move, drawn at the right of the label.
    pub(crate) kind: Option<u8>,
    /// What the list gives back when the entry is chosen.
    pub(crate) value: usize,
}

/// The keys of a menu that shows a value, while its list is closed: a click gives it the focus, Enter and Space open the list,
/// and the arrows give the step to the value before or after.
fn closed_menu_step(ui: &mut egui::Ui, id: egui::Id, anchor: &egui::Response) -> isize {
    let open = ui.memory(|m| m.is_popup_open(id));
    if !gen6_ui::focus::focus(ui, id, anchor.rect, anchor.clicked(), true, Some(anchor)) || open {
        return 0;
    }
    if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) || i.consume_key(egui::Modifiers::NONE, egui::Key::Space)) {
        ui.memory_mut(|m| m.open_popup(id));
        return 0;
    }
    gen6_ui::focus::steps(ui, false)
}

/// The line after `step` in `lines`, from the line `current` (the first line when `current` is not in the list).
fn line_after<T: Copy + PartialEq>(lines: &[T], current: T, step: isize) -> Option<T> {
    if step == 0 {
        return None;
    }
    match lines.iter().position(|&line| line == current) {
        Some(at) => gen6_ui::focus::stepped(at, step, lines.len()).map(|to| lines[to]),
        None => lines.first().copied(),
    }
}

/// A list of choices that opens under `anchor` when it is clicked: a search box, then the entries that match,
/// each with the type of its move. Gives back the value of the chosen entry.
pub(crate) fn choose(ui: &mut egui::Ui, id: egui::Id, anchor: &egui::Response, options: &[Choice], current: Option<usize>) -> Option<usize> {
    if anchor.clicked() {
        ui.memory_mut(|m| m.toggle_popup(id));
    }
    let mut picked = None;
    // The value that the arrows chose: it does not close the list.
    let mut arrowed = None;
    // A menu without a value is a button that adds a line: the arrows work only in its open list.
    if let Some(current) = current {
        let step = closed_menu_step(ui, id, anchor);
        arrowed = line_after(&options.iter().map(|c| c.value).collect::<Vec<_>>(), current, step);
    }
    let search_id = id.with("search");
    let focus_id = id.with("focused");
    let place_id = id.with("place");
    let opened_id = id.with("opened");
    let mut search: String = ui.data_mut(|d| d.get_temp(search_id).unwrap_or_default());
    let shown = egui::popup::popup_below_widget(ui, id, anchor, egui::popup::PopupCloseBehavior::CloseOnClickOutside, |ui| {
        const WIDTH: f32 = 320.0;
        ui.set_width(WIDTH);
        let edit = ui.add(egui::TextEdit::singleline(&mut search).hint_text("Search...").desired_width(WIDTH - 12.0));
        if !ui.data_mut(|d| d.get_temp::<bool>(focus_id).unwrap_or(false)) {
            edit.request_focus();
            ui.data_mut(|d| d.insert_temp(focus_id, true));
        }
        ui.add_space(4.0);
        let query = search.trim().to_lowercase();
        let found: Vec<&Choice> = options.iter().filter(|c| query.is_empty() || c.label.to_lowercase().contains(&query)).collect();
        if found.is_empty() {
            ui.label(widget::hint("No match."));
            return;
        }
        // The line of the keys: the one of the value, or the one that the arrows reached in a menu without a value.
        let of_value = current.and_then(|value| found.iter().position(|c| c.value == value));
        let mut place = of_value.unwrap_or_else(|| ui.data(|d| d.get_temp::<usize>(place_id)).unwrap_or(0)).min(found.len() - 1);
        let step = gen6_ui::focus::steps(ui, false);
        if let Some(to) = gen6_ui::focus::stepped(place, step, found.len()) {
            place = to;
            if current.is_some() {
                arrowed = Some(found[place].value);
            }
        }
        ui.data_mut(|d| d.insert_temp(place_id, place));
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
            if of_value.is_some() {
                ui.memory_mut(|m| m.close_popup());
            } else {
                picked = Some(found[place].value);
            }
        }
        // The list has its own height: the room that the popup leaves is not enough to show many rows.
        let height = (found.len() as f32 * CHOICE_HEIGHT).min(340.0);
        ui.allocate_ui(egui::vec2(WIDTH, height), |ui| {
            let mut area = egui::ScrollArea::vertical().id_salt(id.with("list")).auto_shrink([false, false]);
            // The list shows the line of the keys after an arrow, and at the opening.
            let opened = ui.data(|d| d.get_temp::<bool>(opened_id).unwrap_or(false));
            if step != 0 || !opened {
                area = area.vertical_scroll_offset(((place as f32 + 0.5) * CHOICE_HEIGHT - height / 2.0).max(0.0));
                ui.data_mut(|d| d.insert_temp(opened_id, true));
            }
            area.show_rows(ui, CHOICE_HEIGHT, found.len(), |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for at in range {
                    let choice = found[at];
                    let (rect, response) = ui.allocate_exact_size(egui::vec2(WIDTH - 14.0, CHOICE_HEIGHT), egui::Sense::click());
                    if at == place && (of_value.is_some() || current.is_none()) {
                        ui.painter().rect_filled(rect, egui::Rounding::same(6.0), color::accent_soft());
                    } else if response.hovered() {
                        ui.painter().rect_filled(rect, egui::Rounding::same(6.0), color::surface_strong());
                    }
                    if response.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    ui.painter().text(egui::pos2(rect.left() + 8.0, rect.center().y), egui::Align2::LEFT_CENTER, &choice.label, egui::FontId::proportional(13.5), color::text());
                    if let Some(kind) = choice.kind {
                        let width = if crate::battle_icons::type_texture(ui.ctx(), kind).is_some() {
                            crate::battle_icons::ICON_SIZE.x
                        } else {
                            ui.painter().layout_no_wrap(gen6_species_base::type_name(kind), egui::FontId::proportional(11.5), color::WHITE).size().x + 18.0
                        };
                        type_pill(ui.painter(), egui::pos2(rect.right() - width - 6.0, rect.center().y), kind, 11.5);
                    }
                    if response.clicked() {
                        picked = Some(choice.value);
                    }
                }
            });
        });
    });
    if picked.is_some() {
        ui.memory_mut(|m| m.close_popup());
    }
    if shown.is_some() && picked.is_none() {
        ui.data_mut(|d| d.insert_temp(search_id, search));
    } else {
        ui.data_mut(|d| {
            d.remove::<String>(search_id);
            d.remove::<bool>(focus_id);
            d.remove::<usize>(place_id);
            d.remove::<bool>(opened_id);
        });
    }
    picked.or(arrowed)
}

/// The state of the Learnset tab.
#[derive(Default)]
pub struct Learnset {
    /// The data of the moves.
    moves: Option<MoveTable>,
    level_up_archive: Option<Garc>,
    egg_archive: Option<Garc>,
    species_archive: Option<Garc>,
    level_up: LevelUp,
    /// The level-up moves as they were read or saved: to know what changed.
    level_up_saved: LevelUp,
    eggs: EggMoves,
    eggs_saved: EggMoves,
    /// True when the files come from the SD card.
    from_card: bool,
    /// The place of the form in the archive of the level-up moves: the number of the file that the plugin replaces.
    file: usize,
    /// The chosen group.
    group: usize,
    /// True when a level changed: the moves go back in the order of the levels when the user lets go.
    needs_sort: bool,
    /// The sort column and descending state for each of the 4 groups.
    sort: [(SortColumn, bool); 4],
    /// The cached visual order of level-up moves so rows don't jump while dragging/typing a level.
    level_up_order: Vec<usize>,
}

impl Learnset {
    /// Opens the archives of a dump. The moves of the species are read when the species is loaded.
    pub fn open(&mut self, dump: &Dump) {
        self.moves = Garc::open(&dump.archive(gen6_core::moves::ARCHIVE)).and_then(|garc| MoveTable::from_garc(&garc)).ok();
        self.level_up_archive = Garc::open(&dump.archive(learnset::LEVEL_UP_ARCHIVE)).ok();
        self.egg_archive = Garc::open(&dump.archive(learnset::EGG_ARCHIVE)).ok();
        self.species_archive = Garc::open(&dump.archive(crate::ARCHIVE)).ok();
    }

    /// Reads the moves of a species and a form: the SD card first, then the romfs.
    /// `file` is the place of the form in the archive of the level-up moves.
    pub fn load(&mut self, sd: Option<&SdCard>, species: usize, _form: usize, file: usize) {
        let on_card = |path: String| sd.and_then(|sd| sd.read(&path));
        self.file = file;
        let level_card = on_card(learnset::level_up_sd_path(file)).and_then(|b| LevelUp::from_bytes(&b).ok());
        let egg_card = on_card(learnset::egg_sd_path(species)).and_then(|b| EggMoves::from_bytes(&b).ok());
        self.from_card = level_card.is_some() || egg_card.is_some();
        let (level_up, eggs) = (self.read_romfs_level_up(file), self.read_romfs_eggs(species));
        self.level_up = level_card.or(level_up).unwrap_or_default();
        self.eggs = egg_card.or(eggs).unwrap_or_default();
        self.level_up_saved = self.level_up.clone();
        self.eggs_saved = self.eggs.clone();
        self.needs_sort = false;
        self.level_up_order.clear();
    }

    fn read_romfs_level_up(&self, file: usize) -> Option<LevelUp> {
        self.level_up_archive.as_ref()?.first_file(file).and_then(|b| LevelUp::from_bytes(b).ok())
    }

    /// The level-up moves that the tab shows (for the tests).
    #[cfg(test)]
    pub fn level_up_moves(&self) -> &[LevelUpMove] {
        &self.level_up.moves
    }

    /// Takes the level-up moves that a pack gives to a species of the pack (move and level).
    pub fn load_pack(&mut self, moves: &[(u16, u8)]) {
        self.level_up = LevelUp { moves: moves.iter().map(|&(id, level)| LevelUpMove { id, level: level as u16 }).collect() };
        self.eggs = EggMoves::default();
        self.level_up_saved = self.level_up.clone();
        self.eggs_saved = self.eggs.clone();
        self.needs_sort = false;
        self.level_up_order.clear();
    }

    fn read_romfs_eggs(&self, species: usize) -> Option<EggMoves> {
        // A species of a pack has no egg moves in the archive: the number after the species of the game is a file of something else.
        if species > crate::SPECIES.len() {
            return None;
        }
        self.egg_archive.as_ref()?.first_file(species).and_then(|b| EggMoves::from_bytes(b).ok())
    }

    /// The type of a move from its number.
    pub(crate) fn move_kind(&self, id: u16) -> Option<u8> {
        self.move_info(id).map(|info| info.kind)
    }

    /// Information about a move from its number.
    fn move_info(&self, id: u16) -> Option<gen6_core::moves::Move> {
        self.moves.as_ref().and_then(|table| table.get(id as usize).copied()).or_else(|| crate::custom_moves::info_of(id))
    }

    /// True when the level-up moves or the egg moves changed since they were read or saved.
    pub fn changed(&self) -> bool {
        self.level_up != self.level_up_saved || self.eggs != self.eggs_saved
    }

    /// True when the files of the moves come from the SD card.
    pub fn from_card(&self) -> bool {
        self.from_card
    }

    /// Writes the files that changed on the SD card, and tells the game. Returns the paths that were written.
    pub fn save(&mut self, sd: &SdCard, species: usize, _form: usize) -> Result<Vec<String>, String> {
        let mut written = Vec::new();
        if self.level_up != self.level_up_saved {
            // Level-up moves in game files are kept in level order.
            self.level_up.sort();
            self.level_up_saved = self.level_up.clone();
            let path = learnset::level_up_sd_path(self.file);
            sd.write(&path, &self.level_up.to_bytes()).and_then(|_| sd.mark_changed(&path))?;
            written.push(path);
        }
        if self.eggs != self.eggs_saved {
            let path = learnset::egg_sd_path(species);
            sd.write(&path, &self.eggs.to_bytes()).and_then(|_| sd.mark_changed(&path))?;
            self.eggs_saved = self.eggs.clone();
            written.push(path);
        }
        if !written.is_empty() {
            self.from_card = true;
        }
        Ok(written)
    }

    /// Draws the tab: the buttons of the groups, then the table of the chosen group.
    pub fn ui(&mut self, ui: &mut egui::Ui, data: &mut SpeciesData) {
        egui::ScrollArea::vertical().id_salt("learnset_tab").auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                for (place, name) in GROUPS.iter().enumerate() {
                    self.group = tab(ui, place, name, self.group);
                }
            });
            ui.add_space(8.0);
            widget::card(ui, |ui| {
                ui.set_width(TABLE_WIDTH);
                match self.group {
                    LEVEL_UP => self.level_up_table(ui),
                    EGG => self.egg_table(ui),
                    TUTOR => self.tutor_table(ui, data),
                    _ => self.machine_table(ui, data),
                }
            });
        });
        // The moves go back in the order of the levels once the pointer is up and no field is being typed in.
        if self.needs_sort && !ui.input(|i| i.pointer.any_down()) && ui.memory(|m| m.focused().is_none()) {
            self.level_up.sort();
            self.needs_sort = false;
            self.level_up_order.clear();
        }
    }

    /// The archives and the SD card that the CSV functions read.
    fn library<'a>(&'a self, sd: Option<&'a SdCard>) -> Option<learnset_csv::Library<'a>> {
        Some(learnset_csv::Library { species: self.species_archive.as_ref()?, level_up: self.level_up_archive.as_ref()?, eggs: self.egg_archive.as_ref()?, sd })
    }

    /// The moves of all the species and forms as CSV text (the SD card first, then the romfs).
    pub(crate) fn csv_export(&self, sd: Option<&SdCard>) -> Option<String> {
        Some(learnset_csv::export(&self.library(sd)?))
    }

    /// Reads CSV text, checks it, and writes the changes on the SD card. Gives the number of files that were written.
    pub(crate) fn csv_import(&self, sd: &SdCard, text: &str) -> Result<usize, String> {
        let library = self.library(Some(sd)).ok_or("The archives of the moves are not open.")?;
        let rows = learnset_csv::parse(text)?;
        Ok(learnset_csv::apply(&rows, &library, sd)?.total())
    }

    /// The header of a table: the names of the columns. Clicking a column sorts by it.
    fn header(&mut self, ui: &mut egui::Ui, first: &str) {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(TABLE_WIDTH - 36.0, 24.0), egui::Sense::hover());
        let names = [
            (first, SortColumn::First),
            ("Move", SortColumn::Move),
            ("Type", SortColumn::Type),
            ("Category", SortColumn::Category),
            ("Power", SortColumn::Power),
            ("Accuracy", SortColumn::Accuracy),
            ("PP", SortColumn::Pp),
        ];
        let (sort_column, sort_descending) = &mut self.sort[self.group];
        for (place, (name, col)) in names.iter().enumerate() {
            if name.is_empty() {
                continue;
            }
            let cell = column(rect, place);
            let response = ui.interact(cell, ui.make_persistent_id(("learnset_header", self.group, place)), egui::Sense::click());
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                ui.painter().rect_filled(cell.shrink2(egui::vec2(2.0, 2.0)), egui::Rounding::same(4.0), color::surface_strong().linear_multiply(0.5));
            }
            let active = *sort_column == *col;
            let ink = if active { color::ACCENT } else { color::muted() };
            let (anchor, position) = if place >= 4 {
                (egui::Align2::RIGHT_CENTER, egui::pos2(cell.right(), cell.center().y))
            } else {
                (egui::Align2::LEFT_CENTER, egui::pos2(cell.left() + 4.0, cell.center().y))
            };
            let text_rect = ui.painter().text(position, anchor, *name, egui::FontId::proportional(12.0), ink);
            if active {
                let centre_x = if place >= 4 { text_rect.left() - 8.0 } else { text_rect.right() + 8.0 };
                let centre_y = cell.center().y;
                let (w, h) = (3.5, 2.5);
                let points = if *sort_descending {
                    vec![egui::pos2(centre_x - w, centre_y - h), egui::pos2(centre_x + w, centre_y - h), egui::pos2(centre_x, centre_y + h)]
                } else {
                    vec![egui::pos2(centre_x - w, centre_y + h), egui::pos2(centre_x + w, centre_y + h), egui::pos2(centre_x, centre_y - h)]
                };
                ui.painter().add(egui::Shape::convex_polygon(points, color::ACCENT, egui::Stroke::NONE));
            }
            if response.clicked() {
                if active {
                    *sort_descending = !*sort_descending;
                } else {
                    *sort_column = *col;
                    *sort_descending = matches!(col, SortColumn::Power | SortColumn::Accuracy | SortColumn::Pp);
                }
            }
        }
        ui.separator();
    }

    /// The rows of a table in an area that shows at most 10 rows and scrolls inside. The header and the buttons stay
    /// outside, so they do not move. `add` draws the rows of the range, each one `ROW_HEIGHT` high.
    fn rows_area(ui: &mut egui::Ui, name: &str, count: usize, mut add: impl FnMut(&mut egui::Ui, std::ops::Range<usize>)) {
        if count == 0 {
            return;
        }
        // The height comes from the number of rows, not from the room that the parent has left.
        let height = count.min(VISIBLE_ROWS) as f32 * ROW_HEIGHT;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let width = ui.available_width();
            ui.allocate_ui(egui::vec2(width, height), |ui| {
                egui::ScrollArea::vertical().id_salt(("learnset_rows", name)).auto_shrink([false, false]).show_rows(ui, ROW_HEIGHT, count, |ui, range| add(ui, range));
            });
        });
    }

    /// A row: the background that shows under the pointer, and the rectangle to draw in.
    fn row(ui: &mut egui::Ui) -> egui::Rect {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(TABLE_WIDTH - 36.0, ROW_HEIGHT), egui::Sense::hover());
        if ui.rect_contains_pointer(rect) {
            ui.painter().rect_filled(rect, egui::Rounding::same(8.0), color::surface_strong().linear_multiply(0.6));
        }
        rect
    }

    /// The columns of a move: type, category, power, accuracy and PP.
    fn move_columns(&self, ui: &egui::Ui, row: egui::Rect, id: u16) {
        let Some(info) = self.move_info(id) else { return };
        let painter = ui.painter();
        let y = row.center().y;
        type_pill(painter, egui::pos2(column(row, 2).left(), y), info.kind, 12.0);
        let cell = column(row, 3);
        match crate::battle_icons::category_texture(ui.ctx(), info.category) {
            // The icon of the game, when the dump has it.
            Some(texture) => {
                crate::battle_icons::paint(painter, &texture, egui::pos2(cell.left(), y));
            }
            None => {
                painter.circle_filled(egui::pos2(cell.left() + 6.0, y), 4.5, category_color(info.category));
                painter.text(egui::pos2(cell.left() + 18.0, y), egui::Align2::LEFT_CENTER, info.category.name(), egui::FontId::proportional(13.5), color::text());
            }
        }
        let number = |place: usize, text: String| {
            let ink = if text == "—" { color::muted() } else { color::text() };
            painter.text(egui::pos2(column(row, place).right(), y), egui::Align2::RIGHT_CENTER, text, egui::FontId::proportional(13.5), ink);
        };
        number(4, info.power_text());
        number(5, info.accuracy_text());
        number(6, info.pp.to_string());
    }

    /// The header of the move picker dropdown: a click sorts on that column.
    fn move_picker_header(ui: &mut egui::Ui, sort_column: &mut MoveSortColumn, sort_descending: &mut bool) {
        let (header_rect, _) = ui.allocate_exact_size(egui::vec2(MOVE_PICKER_WIDTH - 14.0, 20.0), egui::Sense::hover());
        for (x, width, label, col) in MOVE_PICKER_COLUMNS {
            let cell = egui::Rect::from_min_size(egui::pos2(header_rect.left() + x, header_rect.top()), egui::vec2(width, 20.0));
            let response = ui.interact(cell, ui.make_persistent_id(("move_picker_header", label)), egui::Sense::click());
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                ui.painter().rect_filled(cell.shrink2(egui::vec2(1.0, 1.0)), egui::Rounding::same(4.0), color::surface_strong().linear_multiply(0.5));
            }
            let active = *sort_column == col;
            let is_numeric = matches!(col, MoveSortColumn::Power | MoveSortColumn::Accuracy | MoveSortColumn::Pp);
            let (position, anchor) = if is_numeric {
                (egui::pos2(cell.right() - 4.0, cell.center().y), egui::Align2::RIGHT_CENTER)
            } else {
                (egui::pos2(cell.left() + 4.0, cell.center().y), egui::Align2::LEFT_CENTER)
            };
            let ink = if active { color::ACCENT } else { color::muted() };
            let text_rect = ui.painter().text(position, anchor, label, egui::FontId::proportional(12.0), ink);
            if active {
                let centre_x = if is_numeric { text_rect.left() - 8.0 } else { text_rect.right() + 8.0 };
                let centre_y = cell.center().y;
                let (w, h) = (3.5, 2.5);
                let points = if *sort_descending {
                    vec![egui::pos2(centre_x - w, centre_y - h), egui::pos2(centre_x + w, centre_y - h), egui::pos2(centre_x, centre_y + h)]
                } else {
                    vec![egui::pos2(centre_x - w, centre_y + h), egui::pos2(centre_x + w, centre_y + h), egui::pos2(centre_x, centre_y - h)]
                };
                ui.painter().add(egui::Shape::convex_polygon(points, color::ACCENT, egui::Stroke::NONE));
            }
            if response.clicked() {
                if active {
                    *sort_descending = !*sort_descending;
                } else {
                    *sort_column = col;
                    *sort_descending = is_numeric;
                }
            }
        }
    }

    /// Paints one row in the move picker dropdown.
    fn paint_move_picker_row(ui: &egui::Ui, rect: egui::Rect, id: u16, info: Option<gen6_core::moves::Move>) {
        let y = rect.center().y;
        let left = rect.left();
        ui.painter().text(egui::pos2(left + 8.0, y), egui::Align2::LEFT_CENTER, move_name(id), egui::FontId::proportional(13.5), color::text());
        if let Some(kind) = info.map(|m| m.kind) {
            type_pill(ui.painter(), egui::pos2(left + 190.0, y), kind, 11.5);
        }
        if let Some(category) = info.map(|m| m.category) {
            let cat_left = left + 278.0;
            match crate::battle_icons::category_texture(ui.ctx(), category) {
                Some(texture) => {
                    crate::battle_icons::paint(ui.painter(), &texture, egui::pos2(cat_left, y));
                }
                None => {
                    ui.painter().circle_filled(egui::pos2(cat_left + 6.0, y), 4.5, category_color(category));
                    ui.painter().text(egui::pos2(cat_left + 16.0, y), egui::Align2::LEFT_CENTER, category.name(), egui::FontId::proportional(12.5), color::text());
                }
            }
        }
        let power_str = info.map_or("—".to_string(), |m| m.power_text());
        let ink = if power_str == "—" { color::muted() } else { color::text() };
        ui.painter().text(egui::pos2(left + 378.0 + 52.0 - 4.0, y), egui::Align2::RIGHT_CENTER, power_str, egui::FontId::proportional(13.0), ink);

        let acc_str = info.map_or("—".to_string(), |m| m.accuracy_text());
        let ink = if acc_str == "—" { color::muted() } else { color::text() };
        ui.painter().text(egui::pos2(left + 434.0 + 64.0 - 4.0, y), egui::Align2::RIGHT_CENTER, acc_str, egui::FontId::proportional(13.0), ink);

        let pp_str = info.map_or("—".to_string(), |m| m.pp.to_string());
        let ink = if pp_str == "—" { color::muted() } else { color::text() };
        ui.painter().text(egui::pos2(left + 502.0 + 42.0 - 4.0, y), egui::Align2::RIGHT_CENTER, pp_str, egui::FontId::proportional(13.0), ink);
    }

    /// Sorts the list of moves for the move picker dropdown.
    fn sort_moves(&self, list: &mut [u16], col: MoveSortColumn, descending: bool) {
        list.sort_by(|&a, &b| {
            let a_info = self.move_info(a);
            let b_info = self.move_info(b);
            let ord = match col {
                MoveSortColumn::Move => move_name(a).to_lowercase().cmp(&move_name(b).to_lowercase()),
                MoveSortColumn::Type => {
                    let a_type = a_info.map_or_else(|| "-".to_string(), |m| gen6_species_base::type_name(m.kind));
                    let b_type = b_info.map_or_else(|| "-".to_string(), |m| gen6_species_base::type_name(m.kind));
                    a_type.cmp(&b_type).then_with(|| move_name(a).cmp(&move_name(b)))
                }
                MoveSortColumn::Category => {
                    let cat_val = |c: Option<gen6_core::moves::Move>| match c.map(|m| m.category) {
                        Some(Category::Physical) => 0,
                        Some(Category::Special) => 1,
                        Some(Category::Status) => 2,
                        None => 3,
                    };
                    cat_val(a_info).cmp(&cat_val(b_info)).then_with(|| move_name(a).cmp(&move_name(b)))
                }
                MoveSortColumn::Power => {
                    let p = |m: Option<gen6_core::moves::Move>| m.map_or(0, |x| if x.power <= 1 { 0 } else { x.power });
                    p(a_info).cmp(&p(b_info)).then_with(|| move_name(a).cmp(&move_name(b)))
                }
                MoveSortColumn::Accuracy => {
                    let acc = |m: Option<gen6_core::moves::Move>| m.map_or(0, |x| if x.accuracy == 0 || x.accuracy > 100 { 0 } else { x.accuracy });
                    acc(a_info).cmp(&acc(b_info)).then_with(|| move_name(a).cmp(&move_name(b)))
                }
                MoveSortColumn::Pp => {
                    let pp = |m: Option<gen6_core::moves::Move>| m.map_or(0, |x| x.pp);
                    pp(a_info).cmp(&pp(b_info)).then_with(|| move_name(a).cmp(&move_name(b)))
                }
            };
            if descending { ord.reverse().then_with(|| a.cmp(&b)) } else { ord.then_with(|| a.cmp(&b)) }
        });
    }

    /// Every move of the game and custom packs.
    fn all_moves(&self) -> Vec<u16> {
        let mut moves: Vec<u16> = (1..=MOVE.len() as u16).collect();
        moves.extend(crate::custom_moves::all().into_iter().map(|(id, _, _)| id));
        moves
    }

    /// Moves matching search query by name, ID number or type.
    fn matching_moves(&self, raw_query: &str) -> Vec<u16> {
        let all = self.all_moves();
        let query = raw_query.trim().to_lowercase();
        if query.is_empty() {
            return all;
        }
        let num_query: Option<usize> = query.trim_start_matches('#').parse().ok();

        let mut starts_with = Vec::new();
        let mut contains = Vec::new();

        for id in all {
            let name = move_name(id).to_lowercase();
            let is_num = num_query == Some(id as usize);
            let type_match = self
                .move_info(id)
                .map(|m| gen6_species_base::type_name(m.kind))
                .map_or(false, |t| t.to_lowercase().starts_with(&query));

            if is_num || name.starts_with(&query) {
                starts_with.push(id);
            } else if name.contains(&query) || type_match {
                contains.push(id);
            }
        }
        starts_with.extend(contains);
        starts_with
    }

    /// Opens a sortable, searchable dropdown for selecting a move under `anchor`.
    pub(crate) fn choose_move(
        &self,
        ui: &mut egui::Ui,
        id: egui::Id,
        anchor: &egui::Response,
        current: Option<u16>,
    ) -> Option<u16> {
        self.choose_move_in(ui, id, anchor, current, None)
    }

    /// [`Self::choose_move`] with only the moves that `allowed` takes.
    pub(crate) fn choose_move_in(
        &self,
        ui: &mut egui::Ui,
        id: egui::Id,
        anchor: &egui::Response,
        current: Option<u16>,
        allowed: Option<&dyn Fn(u16) -> bool>,
    ) -> Option<u16> {
        if anchor.clicked() {
            ui.memory_mut(|m| m.toggle_popup(id));
        }

        let mut picked = None;
        let search_id = id.with("search");
        let focus_id = id.with("focused");
        let sort_col_id = egui::Id::new("move_picker_sort_col");
        let sort_desc_id = egui::Id::new("move_picker_sort_desc");

        let mut search: String = ui.data_mut(|d| d.get_temp(search_id).unwrap_or_default());
        let mut sort_column: MoveSortColumn = ui.data_mut(|d| d.get_temp(sort_col_id).unwrap_or(MoveSortColumn::Move));
        let mut sort_descending: bool = ui.data_mut(|d| d.get_temp(sort_desc_id).unwrap_or(false));

        let place_id = id.with("place");
        let opened_id = id.with("opened");
        // The move that the arrows chose: it does not close the list.
        let mut arrowed = None;
        if let Some(current) = current {
            let step = closed_menu_step(ui, id, anchor);
            if step != 0 {
                let mut lines = self.matching_moves("");
                if let Some(allowed) = allowed {
                    lines.retain(|&m| allowed(m));
                }
                self.sort_moves(&mut lines, sort_column, sort_descending);
                arrowed = line_after(&lines, current, step);
            }
        }

        let shown = egui::popup::popup_below_widget(
            ui,
            id,
            anchor,
            egui::popup::PopupCloseBehavior::CloseOnClickOutside,
            |ui| {
                ui.set_width(MOVE_PICKER_WIDTH);
                ui.set_max_width(MOVE_PICKER_WIDTH);
                ui.spacing_mut().item_spacing.y = 4.0;

                // Search box
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.label(widget::hint("🔍"));
                    let search_input = ui.add(
                        egui::TextEdit::singleline(&mut search)
                            .hint_text("Search name, type or number...")
                            .desired_width(220.0)
                            .clip_text(true),
                    );
                    if !ui.data_mut(|d| d.get_temp::<bool>(focus_id).unwrap_or(false)) {
                        search_input.request_focus();
                        ui.data_mut(|d| d.insert_temp(focus_id, true));
                    }
                    if !search.is_empty() && ui.small_button("✕").clicked() {
                        search.clear();
                    }
                });
                ui.separator();

                let mut matches = self.matching_moves(&search);
                if let Some(allowed) = allowed {
                    matches.retain(|&m| allowed(m));
                }

                // Sortable header
                let old_sort = (sort_column, sort_descending);
                Self::move_picker_header(ui, &mut sort_column, &mut sort_descending);
                if (sort_column, sort_descending) != old_sort {
                    ui.data_mut(|d| {
                        d.insert_temp(sort_col_id, sort_column);
                        d.insert_temp(sort_desc_id, sort_descending);
                    });
                }
                ui.separator();

                self.sort_moves(&mut matches, sort_column, sort_descending);

                if matches.is_empty() {
                    ui.add_space(4.0);
                    ui.label(widget::hint("No matching moves."));
                    ui.add_space(4.0);
                    return;
                }

                let of_value = current.and_then(|value| matches.iter().position(|&m| m == value));
                let mut place = of_value.unwrap_or_else(|| ui.data(|d| d.get_temp::<usize>(place_id)).unwrap_or(0)).min(matches.len() - 1);
                let step = gen6_ui::focus::steps(ui, false);
                if let Some(to) = gen6_ui::focus::stepped(place, step, matches.len()) {
                    place = to;
                    if current.is_some() {
                        arrowed = Some(matches[place]);
                    }
                }
                ui.data_mut(|d| d.insert_temp(place_id, place));
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
                    if of_value.is_some() {
                        ui.memory_mut(|m| m.close_popup());
                    } else {
                        picked = Some(matches[place]);
                    }
                }

                let height = (matches.len() as f32 * MOVE_ROW_HEIGHT).min(340.0);
                ui.allocate_ui(egui::vec2(MOVE_PICKER_WIDTH, height), |ui| {
                    let mut area = egui::ScrollArea::vertical().id_salt(id.with("list")).auto_shrink([false, false]);
                    let opened = ui.data(|d| d.get_temp::<bool>(opened_id).unwrap_or(false));
                    if step != 0 || !opened {
                        area = area.vertical_scroll_offset(((place as f32 + 0.5) * MOVE_ROW_HEIGHT - height / 2.0).max(0.0));
                        ui.data_mut(|d| d.insert_temp(opened_id, true));
                    }
                    area.show_rows(ui, MOVE_ROW_HEIGHT, matches.len(), |ui, range| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            for at in range {
                                let move_id = matches[at];
                                let (rect, response) = ui.allocate_exact_size(
                                    egui::vec2(MOVE_PICKER_WIDTH - 14.0, MOVE_ROW_HEIGHT),
                                    egui::Sense::click(),
                                );
                                if !ui.is_rect_visible(rect) {
                                    continue;
                                }
                                if at == place && (of_value.is_some() || current.is_none()) {
                                    ui.painter().rect_filled(rect, egui::Rounding::same(6.0), color::accent_soft());
                                } else if response.hovered() {
                                    ui.painter().rect_filled(rect, egui::Rounding::same(6.0), color::surface_strong());
                                }
                                if response.hovered() {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                let info = self.move_info(move_id);
                                Self::paint_move_picker_row(ui, rect, move_id, info);
                                if response.clicked() {
                                    picked = Some(move_id);
                                }
                            }
                        });
                });
            },
        );

        if picked.is_some() {
            ui.memory_mut(|m| m.close_popup());
        }

        if shown.is_some() && picked.is_none() {
            ui.data_mut(|d| d.insert_temp(search_id, search));
        } else {
            ui.data_mut(|d| {
                d.remove::<String>(search_id);
                d.remove::<bool>(focus_id);
                d.remove::<usize>(place_id);
                d.remove::<bool>(opened_id);
            });
        }

        picked.or(arrowed)
    }

    /// The name of a move in its column. With `popup_id`, a click opens the sortable move dropdown and gives the chosen move.
    fn move_cell(&self, ui: &mut egui::Ui, row: egui::Rect, id: u16, popup_id: Option<egui::Id>) -> Option<u16> {
        let cell = column(row, 1);
        let interact_id = popup_id.map(|pid| pid.with("cell")).unwrap_or_else(|| ui.make_persistent_id(("learnset_move_cell", cell.min.x as i32, cell.min.y as i32)));
        let response = ui.interact(cell, interact_id, egui::Sense::click());
        let editable = popup_id.is_some();
        if editable && response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            ui.painter().rect_stroke(cell.shrink2(egui::vec2(0.0, 6.0)), egui::Rounding::same(6.0), egui::Stroke::new(1.0_f32, color::border()));
        }
        ui.painter().text(egui::pos2(cell.left() + 8.0, cell.center().y), egui::Align2::LEFT_CENTER, move_name(id), egui::FontId::proportional(15.0), color::text());
        // The link to the move, at the right of its name.
        if id != 0 {
            let at = egui::Rect::from_min_max(egui::pos2(cell.right() - 24.0, cell.top() + 6.0), egui::pos2(cell.right(), cell.bottom() - 6.0));
            let link = ui.interact(at, interact_id.with("link"), egui::Sense::click());
            let ink = if link.hovered() { color::ACCENT } else { color::muted() };
            ui.painter().text(at.center(), egui::Align2::CENTER_CENTER, "↗", egui::FontId::proportional(14.0), ink);
            if link.on_hover_text("Open it in the page Move").clicked() {
                widget::open_entry(ui.ctx(), "Move", id as usize);
            }
        }
        if let Some(pid) = popup_id {
            self.choose_move(ui, pid, &response, Some(id))
        } else {
            None
        }
    }

    /// The level-up moves: one row for each, with its level and its move that the user can change.
    fn level_up_table(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let room = self.level_up.has_room();
            let add = ui.add_enabled(room, egui::Button::new(egui::RichText::new("+ Add a move").color(color::WHITE)).fill(color::ACCENT));
            let add_id = egui::Id::new("learnset_level_up_add");
            if let Some(id) = self.choose_move(ui, add_id, &add, None) {
                let level = self.level_up.moves.last().map_or(1, |m| m.level);
                self.level_up.moves.push(LevelUpMove { id, level });
                self.needs_sort = true;
                self.level_up_order.clear();
            }
            if !self.level_up.moves.is_empty() && widget::confirm_button(ui, "Delete all moves", "Click again to confirm") {
                self.level_up.moves.clear();
                self.level_up_order.clear();
                self.needs_sort = false;
            }
            ui.label(widget::hint(&format!("{} of {MAX_LEVEL_UP_MOVES} moves", self.level_up.moves.len())));
            if self.level_up.moves.len() > GAME_LEVEL_UP_MOVES {
                ui.label(widget::hint(&format!("More than {GAME_LEVEL_UP_MOVES} moves need the plugin.")));
            }
        });
        ui.add_space(8.0);
        self.header(ui, "Level");
        let (sort_col, sort_desc) = self.sort[LEVEL_UP];
        let interacting = ui.input(|i| i.pointer.any_down()) || ui.memory(|m| m.focused().is_some());
        if !interacting || self.level_up_order.len() != self.level_up.moves.len() {
            let mut indices: Vec<usize> = (0..self.level_up.moves.len()).collect();
            indices.sort_by(|&i, &j| {
                let a = self.level_up.moves[i];
                let b = self.level_up.moves[j];
                compare_moves(
                    sort_col,
                    sort_desc,
                    (a.level, ""),
                    a.id,
                    self.move_info(a.id),
                    i,
                    (b.level, ""),
                    b.id,
                    self.move_info(b.id),
                    j,
                )
            });
            self.level_up_order = indices;
        }

        let order = self.level_up_order.clone();
        let mut remove = None;
        Self::rows_area(ui, "level_up", order.len(), |ui, range| {
          for &index in &order[range] {
            let mut entry = self.level_up.moves[index];
            let row = Self::row(ui);
            let old_level = entry.level;
            // The level: a number that is dragged or typed.
            let level_rect = egui::Rect::from_center_size(column(row, 0).left_center() + egui::vec2(28.0, 0.0), egui::vec2(56.0, 26.0));
            ui.painter().rect_filled(level_rect, egui::Rounding::same(13.0), color::surface_strong());
            let mut level = entry.level as u32;
            ui.scope(|ui| {
                let widgets = &mut ui.visuals_mut().widgets;
                for style in [&mut widgets.inactive, &mut widgets.hovered, &mut widgets.active] {
                    style.weak_bg_fill = egui::Color32::TRANSPARENT;
                    style.bg_fill = egui::Color32::TRANSPARENT;
                    style.bg_stroke = egui::Stroke::NONE;
                }
                ui.put(level_rect, egui::DragValue::new(&mut level).range(1..=100).speed(0.15));
            });
            entry.level = level as u16;
            if let Some(id) = self.move_cell(ui, row, entry.id, Some(egui::Id::new(("learnset_level_up_move", index)))) {
                entry.id = id;
            }
            self.move_columns(ui, row, entry.id);
            if trash_button(ui, column(row, 7)) {
                remove = Some(index);
            }
            if entry.level != old_level {
                self.needs_sort = true;
            }
            self.level_up.moves[index] = entry;
          }
        });
        if let Some(index) = remove {
            self.level_up.moves.remove(index);
            self.level_up_order.clear();
        }
        if self.level_up.moves.is_empty() {
            ui.add_space(8.0);
            ui.label(widget::hint("No level-up moves. Click \"+ Add a move\" above to add one."));
        }
    }

    /// The egg moves.
    fn egg_table(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let add = ui.add(egui::Button::new(egui::RichText::new("+ Add a move").color(color::WHITE)).fill(color::ACCENT));
            let add_id = egui::Id::new("learnset_egg_add");
            if let Some(id) = self.choose_move(ui, add_id, &add, None) {
                self.eggs.push(id);
            }
            if !self.eggs.moves.is_empty() && widget::confirm_button(ui, "Delete all moves", "Click again to confirm") {
                self.eggs.moves.clear();
            }
            ui.label(widget::hint(&format!("{} moves", self.eggs.moves.len())));
        });
        ui.add_space(8.0);
        self.header(ui, "#");
        let (sort_col, sort_desc) = self.sort[EGG];
        let mut indices: Vec<usize> = (0..self.eggs.moves.len()).collect();
        indices.sort_by(|&i, &j| {
            let a_id = self.eggs.moves[i];
            let b_id = self.eggs.moves[j];
            compare_moves(
                sort_col,
                sort_desc,
                (i as u16 + 1, ""),
                a_id,
                self.move_info(a_id),
                i,
                (j as u16 + 1, ""),
                b_id,
                self.move_info(b_id),
                j,
            )
        });

        let mut remove = None;
        Self::rows_area(ui, "egg", indices.len(), |ui, range| {
          for &index in &indices[range] {
            let row = Self::row(ui);
            let id = self.eggs.moves[index];
            ui.painter().text(
                column(row, 0).left_center() + egui::vec2(16.0, 0.0),
                egui::Align2::LEFT_CENTER,
                format!("#{}", index + 1),
                egui::FontId::proportional(13.0),
                color::muted(),
            );
            let new = self.move_cell(ui, row, id, Some(egui::Id::new(("learnset_egg_move", index))));
            self.move_columns(ui, row, new.unwrap_or(id));
            if trash_button(ui, column(row, 7)) {
                remove = Some(index);
            }
            if let Some(new) = new {
                self.eggs.moves[index] = new;
            }
          }
        });
        if let Some(index) = remove {
            self.eggs.moves.remove(index);
        }
        if self.eggs.moves.is_empty() {
            ui.add_space(8.0);
            ui.label(widget::hint("No egg moves. Click \"+ Add a move\" above to add one."));
        }
    }

    /// The moves of the tutors that the species can learn.
    fn tutor_table(&mut self, ui: &mut egui::Ui, data: &mut SpeciesData) {
        let slots = Slot::all();
        let learned_count = slots.iter().filter(|(slot, _)| slot.is_set(data)).count();
        ui.horizontal(|ui| {
            let add = ui.add(egui::Button::new(egui::RichText::new("+ Add a move").color(color::WHITE)).fill(color::ACCENT));
            let choices: Vec<Choice> = if ui.memory(|m| m.any_popup_open()) {
                slots
                    .iter()
                    .enumerate()
                    .filter(|(_, (slot, _))| !slot.is_set(data))
                    .map(|(place, (slot, id))| Choice { label: format!("{} ({})", move_name(*id), slot.label()), kind: self.moves.as_ref().and_then(|t| t.get(*id as usize)).map(|m| m.kind), value: place })
                    .collect()
            } else {
                Vec::new()
            };
            if let Some(place) = choose(ui, egui::Id::new("learnset_tutor_add"), &add, &choices, None) {
                slots[place].0.set(data, true);
            }
            if learned_count > 0 && widget::confirm_button(ui, "Delete all moves", "Click again to confirm") {
                data.special_tutor_moves = 0;
                data.bp_tutor_moves = [0; 4];
            }
            ui.label(widget::hint(&format!("{learned_count} moves learned")));
        });
        ui.add_space(8.0);
        self.header(ui, "Tutor");
        let (sort_col, sort_desc) = self.sort[TUTOR];
        let mut learned: Vec<(usize, Slot, u16)> = slots
            .iter()
            .enumerate()
            .filter(|(_, (slot, _))| slot.is_set(data))
            .map(|(slot_idx, &(slot, id))| (slot_idx, slot, id))
            .collect();
        learned.sort_by(|&(i, slot_a, id_a), &(j, slot_b, id_b)| {
            let label_a = slot_a.label();
            let label_b = slot_b.label();
            compare_moves(
                sort_col,
                sort_desc,
                (i as u16, &label_a),
                id_a,
                self.move_info(id_a),
                i,
                (j as u16, &label_b),
                id_b,
                self.move_info(id_b),
                j,
            )
        });
        let mut remove = None;
        Self::rows_area(ui, "tutor", learned.len(), |ui, range| {
          for &(_, slot, id) in &learned[range] {
            let row = Self::row(ui);
            ui.painter().rect_filled(egui::Rect::from_center_size(column(row, 0).left_center() + egui::vec2(31.0, 0.0), egui::vec2(62.0, 24.0)), egui::Rounding::same(12.0), color::surface_strong());
            ui.painter().text(column(row, 0).left_center() + egui::vec2(31.0, 0.0), egui::Align2::CENTER_CENTER, slot.label(), egui::FontId::proportional(12.5), color::text());
            self.move_cell(ui, row, id, None);
            self.move_columns(ui, row, id);
            if trash_button(ui, column(row, 7)) {
                remove = Some(slot);
            }
          }
        });
        if let Some(slot) = remove {
            slot.set(data, false);
        }
        if learned_count == 0 {
            ui.add_space(8.0);
            ui.label(widget::hint("No tutor moves learned. Click \"+ Add a move\" above to add one."));
        }
    }

    /// The TMs and HMs that the species can learn.
    fn machine_table(&mut self, ui: &mut egui::Ui, data: &mut SpeciesData) {
        let machines = machine_moves();
        let learned_count = (0..MACHINES.len()).filter(|&bit| machine_is_set(data, bit)).count();
        ui.horizontal(|ui| {
            let add = ui.add(egui::Button::new(egui::RichText::new("+ Add a TM or HM").color(color::WHITE)).fill(color::ACCENT));
            let choices: Vec<Choice> = if ui.memory(|m| m.any_popup_open()) {
                (0..MACHINES.len())
                    .filter(|&bit| !machine_is_set(data, bit))
                    .map(|bit| Choice { label: format!("{} {}", machine_name(bit), move_name(machines[bit])), kind: self.moves.as_ref().and_then(|t| t.get(machines[bit] as usize)).map(|m| m.kind), value: bit })
                    .collect()
            } else {
                Vec::new()
            };
            if let Some(bit) = choose(ui, egui::Id::new("learnset_machine_add"), &add, &choices, None) {
                set_machine(data, bit, true);
            }
            if learned_count > 0 && widget::confirm_button(ui, "Delete all moves", "Click again to confirm") {
                data.tm_hm_moves = [0; 4];
            }
            ui.label(widget::hint(&format!("{learned_count} TMs/HMs learned")));
        });
        ui.add_space(8.0);
        self.header(ui, "TM/HM");
        let (sort_col, sort_desc) = self.sort[3];
        let mut learned: Vec<usize> = (0..MACHINES.len()).filter(|&bit| machine_is_set(data, bit)).collect();
        learned.sort_by(|&bit_a, &bit_b| {
            let id_a = machines[bit_a];
            let id_b = machines[bit_b];
            let name_a = machine_name(bit_a);
            let name_b = machine_name(bit_b);
            compare_moves(
                sort_col,
                sort_desc,
                (bit_a as u16, &name_a),
                id_a,
                self.move_info(id_a),
                bit_a,
                (bit_b as u16, &name_b),
                id_b,
                self.move_info(id_b),
                bit_b,
            )
        });
        let mut remove = None;
        Self::rows_area(ui, "machine", learned.len(), |ui, range| {
          for &bit in &learned[range] {
            let row = Self::row(ui);
            ui.painter().rect_filled(egui::Rect::from_center_size(column(row, 0).left_center() + egui::vec2(31.0, 0.0), egui::vec2(62.0, 24.0)), egui::Rounding::same(12.0), color::surface_strong());
            ui.painter().text(column(row, 0).left_center() + egui::vec2(31.0, 0.0), egui::Align2::CENTER_CENTER, machine_name(bit), egui::FontId::proportional(12.5), color::text());
            self.move_cell(ui, row, machines[bit], None);
            self.move_columns(ui, row, machines[bit]);
            if trash_button(ui, column(row, 7)) {
                remove = Some(bit);
            }
          }
        });
        if let Some(bit) = remove {
            set_machine(data, bit, false);
        }
        if learned_count == 0 {
            ui.add_space(8.0);
            ui.label(widget::hint("No TMs or HMs learned. Click \"+ Add a TM or HM\" above to add one."));
        }
    }
}

/// A tab button of the groups. Returns the chosen place.
fn tab(ui: &mut egui::Ui, place: usize, text: &str, chosen: usize) -> usize {
    let id = egui::Id::new(("learnset_group", place));
    let mut chosen = chosen;
    let active = widget::is_active(ui, id);
    if active && chosen != place {
        chosen = place;
    }
    let response = widget::tab_button(ui, text, chosen == place, active && widget::page_has_focus(ui));
    widget::register_focusable(ui, id, response.rect);
    if response.clicked() {
        chosen = place;
        widget::set_active_id(ui, id);
    }
    chosen
}

/// A trash can that deletes a row, drawn by hand (the font has no such glyph), in a cell. True when clicked.
pub(crate) fn trash_button(ui: &mut egui::Ui, cell: egui::Rect) -> bool {
    let rect = egui::Rect::from_center_size(cell.center(), egui::vec2(26.0, 26.0));
    let response = ui.interact(rect, ui.make_persistent_id(("learnset_trash", rect.min.x as i32, rect.min.y as i32)), egui::Sense::click());
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.painter().rect_filled(rect, egui::Rounding::same(7.0), color::ROSE.linear_multiply(0.15));
    }
    let ink = if response.hovered() { color::ROSE } else { color::muted() };
    let stroke = egui::Stroke::new(1.6_f32, ink);
    let c = rect.center();
    let painter = ui.painter();
    // The lid and its handle, then the body with two lines.
    painter.line_segment([egui::pos2(c.x - 6.0, c.y - 4.5), egui::pos2(c.x + 6.0, c.y - 4.5)], stroke);
    painter.line_segment([egui::pos2(c.x - 2.0, c.y - 6.5), egui::pos2(c.x + 2.0, c.y - 6.5)], stroke);
    painter.rect_stroke(egui::Rect::from_min_max(egui::pos2(c.x - 4.5, c.y - 4.5), egui::pos2(c.x + 4.5, c.y + 6.5)), egui::Rounding::same(1.5), stroke);
    painter.line_segment([egui::pos2(c.x - 1.5, c.y - 1.5), egui::pos2(c.x - 1.5, c.y + 3.5)], stroke);
    painter.line_segment([egui::pos2(c.x + 1.5, c.y - 1.5), egui::pos2(c.x + 1.5, c.y + 3.5)], stroke);
    response.on_hover_text("Delete this move").clicked()
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn the_names_of_the_special_tutor_moves_are_in_the_list() {
        for name in SPECIAL_TUTORS {
            assert!(move_id(name).is_some(), "{name}");
        }
        assert_eq!(MOVE.len(), 621);
        assert_eq!(move_id("Tackle"), Some(33));
        assert_eq!(move_id("Double-Edge"), Some(38));
        assert_eq!(move_id("Nothing"), None);
        assert_eq!(move_name(33), "Tackle");
        assert_eq!(move_name(0), "-");
    }

    #[test]
    fn tutor_slots_are_read_and_written_as_bits() {
        let mut data = SpeciesData::from_bytes(&[0; 80]).unwrap();
        data.special_tutor_moves = 0b1000101;
        data.bp_tutor_moves = [0x40, 0, 0x40f, 0x2002];
        let set: Vec<Slot> = Slot::all().into_iter().map(|(slot, _)| slot).filter(|slot| slot.is_set(&data)).collect();
        assert_eq!(set.len(), 3 + 1 + 5 + 2);
        assert!(set.contains(&Slot::Special(6)) && set.contains(&Slot::Bp(0, 6)) && set.contains(&Slot::Bp(3, 13)));
        // The total number of tutor moves is 7 special ones and 15 + 17 + 16 + 15 charged ones.
        assert_eq!(Slot::all().len(), 7 + 63);
        Slot::Bp(0, 6).set(&mut data, false);
        Slot::Special(1).set(&mut data, true);
        assert_eq!((data.bp_tutor_moves[0], data.special_tutor_moves), (0, 0b1000111));
        assert_eq!(Slot::Special(0).label(), "Special");
        assert_eq!(Slot::Bp(2, 0).label(), "BP 3");
    }

    #[test]
    fn machines_are_read_and_written_as_bits() {
        let mut data = SpeciesData::from_bytes(&[0; 80]).unwrap();
        set_machine(&mut data, 5, true);
        set_machine(&mut data, 106, true);
        assert!(machine_is_set(&data, 5) && machine_is_set(&data, 106) && !machine_is_set(&data, 6));
        assert_eq!((data.tm_hm_moves[0], data.tm_hm_moves[3]), (1 << 5, 1 << 10));
        set_machine(&mut data, 5, false);
        assert_eq!(data.tm_hm_moves[0], 0);
    }

    #[test]
    fn types_and_categories_have_a_colour() {
        let distinct: std::collections::HashSet<_> = (0..18).map(type_color).collect();
        assert_eq!(distinct.len(), 18);
        assert_ne!(category_color(Category::Physical), category_color(Category::Special));
    }

    #[test]
    fn compare_moves_sorts_by_level_move_type_and_stats() {
        let m1 = gen6_core::moves::Move { kind: 0, category: Category::Physical, power: 50, accuracy: 100, pp: 35 };
        let m2 = gen6_core::moves::Move { kind: 9, category: Category::Special, power: 90, accuracy: 100, pp: 15 };

        // Level ascending: 5 < 10
        assert_eq!(
            compare_moves(SortColumn::First, false, (5, ""), 33, Some(m1), 0, (10, ""), 53, Some(m2), 1),
            std::cmp::Ordering::Less
        );
        // Level descending: 5 > 10 in descending order
        assert_eq!(
            compare_moves(SortColumn::First, true, (5, ""), 33, Some(m1), 0, (10, ""), 53, Some(m2), 1),
            std::cmp::Ordering::Greater
        );
        // Power descending: 90 > 50 -> m2 comes first (Less)
        assert_eq!(
            compare_moves(SortColumn::Power, true, (0, ""), 53, Some(m2), 0, (0, ""), 33, Some(m1), 1),
            std::cmp::Ordering::Less
        );
        // Type ascending: Fire < Normal
        assert_eq!(
            compare_moves(SortColumn::Type, false, (0, ""), 53, Some(m2), 0, (0, ""), 33, Some(m1), 1),
            std::cmp::Ordering::Less
        );
    }

    /// The height that the level-up table takes in its first frame, for `count` moves.
    fn level_up_height(count: usize) -> f32 {
        let mut learnset = Learnset::default();
        learnset.level_up.moves = (0..count).map(|n| LevelUpMove { id: 33, level: 1 + n as u16 }).collect();
        let ctx = egui::Context::default();
        let mut input = egui::RawInput::default();
        input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0)));
        let mut height = 0.0;
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                // A parent with almost no room must not shrink the rows.
                ui.allocate_ui(egui::vec2(TABLE_WIDTH, 20.0), |ui| {
                    let before = ui.cursor().top();
                    learnset.level_up_table(ui);
                    height = ui.cursor().top() - before;
                });
            });
        });
        height
    }

    #[test]
    fn a_table_shows_ten_rows_and_scrolls_inside() {
        let (ten, thirty) = (level_up_height(10), level_up_height(30));
        // The header and the buttons are the same for both. Only 10 rows show, and the rest scrolls.
        assert!((thirty - ten).abs() < 1.0, "{ten} {thirty}");
        assert!(thirty >= 10.0 * ROW_HEIGHT && thirty < 14.0 * ROW_HEIGHT, "{thirty}");
        assert!(thirty < 30.0 * ROW_HEIGHT);
    }

    #[test]
    fn a_short_table_takes_only_its_rows() {
        let (three, five) = (level_up_height(3), level_up_height(5));
        assert!((five - three - 2.0 * ROW_HEIGHT).abs() < 1.0, "{three} {five}");
    }

    #[test]
    fn move_picker_sorting_and_matching() {
        let learnset = Learnset::default();
        assert!(!learnset.all_moves().is_empty());

        // Empty search returns all moves. The names of the moves are shared with the other tests, which can change them between two reads.
        assert!((0..50).any(|_| learnset.matching_moves("").len() == learnset.all_moves().len()));

        // Search by name prefix
        let pound_matches = learnset.matching_moves("pound");
        assert!(!pound_matches.is_empty());
        assert_eq!(pound_matches[0], 1); // Move 1 is Pound

        // Search by ID number
        let m33 = learnset.matching_moves("33");
        assert!(m33.contains(&33));

        // Sort moves by name
        let mut sample = vec![1, 33, 74]; // Pound, Tackle, Growth
        learnset.sort_moves(&mut sample, MoveSortColumn::Move, false);
        // Growth (G) < Pound (P) < Tackle (T)
        assert_eq!(sample, vec![74, 1, 33]);

        learnset.sort_moves(&mut sample, MoveSortColumn::Move, true);
        assert_eq!(sample, vec![33, 1, 74]);
    }

    /// With the dump of the game: the moves of Bulbasaur are read, drawn in every group, changed, saved on
    /// the SD card and read again.
    #[test]
    fn the_moves_of_bulbasaur_are_read_drawn_changed_and_saved() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let folder = std::env::temp_dir().join(format!("gen6_learnset_test_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open(folder.to_str().unwrap()).unwrap();
        let mut learnset = Learnset::default();
        learnset.open(&Dump::open(&root).unwrap());
        learnset.load(Some(&sd), 1, 0, 1);
        assert_eq!(learnset.level_up.moves.len(), 14);
        assert_eq!(learnset.eggs.moves.len(), 15);
        assert!(!learnset.changed() && !learnset.from_card());

        // Every group draws, with the move data of the game.
        let garc = Garc::open(&Dump::open(&root).unwrap().archive(crate::ARCHIVE)).unwrap();
        let mut data = SpeciesData::from_bytes(garc.first_file(1).unwrap()).unwrap();
        let ctx = egui::Context::default();
        let frame = |learnset: &mut Learnset, data: &mut SpeciesData| {
            let mut input = egui::RawInput::default();
            input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0)));
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| learnset.ui(ui, data));
            });
        };
        for group in 0..GROUPS.len() {
            learnset.group = group;
            frame(&mut learnset, &mut data);
        }
        let tackle = learnset.moves.as_ref().unwrap().get(33).unwrap();
        assert_eq!((tackle.power_text().as_str(), tackle.pp), ("50", 35));

        // A level-up move is added, in the order of the levels, and one is deleted. The room is counted.
        learnset.level_up.moves.push(LevelUpMove { id: 74, level: 2 });
        learnset.level_up.sort();
        learnset.level_up.moves.remove(0);
        assert_eq!(learnset.level_up.moves.len(), 14);
        assert_eq!(learnset.level_up.moves[0], LevelUpMove { id: 74, level: 2 });
        learnset.eggs.moves.pop();
        assert!(learnset.changed());

        // A level that changes puts the move back in the order, once nothing is held.
        learnset.level_up.moves[0].level = 99;
        learnset.needs_sort = true;
        learnset.group = LEVEL_UP;
        frame(&mut learnset, &mut data);
        assert_eq!(learnset.level_up.moves.last().unwrap().level, 99);
        assert!(!learnset.needs_sort);

        // Only the two files that changed are written, and they come back.
        let written = learnset.save(&sd, 1, 0).unwrap();
        assert_eq!(written, ["species/level_up_moves/1.bin", "species/egg_moves/1.bin"]);
        assert!(!learnset.changed() && learnset.from_card());
        assert_eq!(learnset.save(&sd, 1, 0).unwrap(), Vec::<String>::new());
        let mut again = Learnset::default();
        again.open(&Dump::open(&root).unwrap());
        again.load(Some(&sd), 1, 0, 1);
        assert_eq!(again.level_up, learnset.level_up);
        assert_eq!(again.eggs, learnset.eggs);
        assert!(again.from_card());

        // Without the SD card the moves are the ones of the romfs.
        again.load(None, 1, 1, 1);
        assert_eq!(again.level_up.moves.len(), 14);
        assert_eq!(again.level_up.moves[0], LevelUpMove { id: 33, level: 1 });
        assert_eq!(again.eggs.moves.len(), 15);
        assert!(!again.from_card());
        let _ = std::fs::remove_dir_all(&folder);
    }
}
