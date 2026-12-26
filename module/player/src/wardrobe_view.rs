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

//! The Player page of X and Y: the outfit on the left, the character that wears it on the maps with its icon in the middle,
//! and in battle on the right.

use crate::wardrobe::Wardrobe;
use gen6_core::fashion::{self, Names, Values, OUTFIT_SIZE};
use gen6_core::model::{Model, Texture};
use gen6_core::render::{render, Camera};
use gen6_core::{Dump, SdCard};
use gen6_ui::theme::color;
use gen6_ui::{egui, focus, widget};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The side of a picture of the character, in pixels.
const VIEW: usize = 340;
/// The width of the list of the outfit.
const LIST_WIDTH: f32 = 362.0;
const CHARACTERS: [&str; 2] = ["Girl", "Boy"];
const PLACES: [&str; 2] = ["Overworld", "Battle"];
const PICTURES: [&str; 2] = ["wardrobe_overworld", "wardrobe_battle"];

type Dressed = Result<(Model, HashMap<String, Texture>), String>;

/// The character of one place: its clothes, its model and the picture of it.
struct Place {
    wardrobe: Option<Result<Wardrobe, String>>,
    dressed: Option<Dressed>,
    camera: Camera,
    picture: Option<egui::TextureHandle>,
    /// The piece that Export, Import and Reset work on: the name of its field.
    edited: &'static str,
    status: Option<Result<String, String>>,
    /// The name of a piece being typed, with the number of the piece.
    name: (u16, String),
}

impl Default for Place {
    fn default() -> Self {
        let mut camera = Camera::default();
        // The front of the character.
        camera.yaw = std::f32::consts::PI + 0.4;
        Place { wardrobe: None, dressed: None, camera, picture: None, edited: "Face", status: None, name: (u16::MAX, String::new()) }
    }
}

pub struct WardrobeView {
    root: Option<PathBuf>,
    names: Names,
    /// 0 girl, 1 boy.
    character: usize,
    outfits: [[u8; OUTFIT_SIZE]; 2],
    expression: usize,
    /// The colors that the outfits choose from, the ones of the SD card when there are some.
    palette: Vec<u8>,
    places: [Place; 2],
    /// What the last button of the save did.
    save_message: Option<Result<String, String>>,
}

impl Default for WardrobeView {
    fn default() -> Self {
        WardrobeView { root: None, names: Names::default(), character: 0, outfits: [fashion::first_outfit(false), fashion::first_outfit(true)], expression: 0, palette: fashion::game_colors(), places: Default::default(), save_message: None }
    }
}

impl WardrobeView {
    /// Draws the three columns. `icons` draws what goes under the character of the maps, for an outfit of the girl or
    /// of the boy.
    pub fn show(&mut self, ui: &mut egui::Ui, dump: &Dump, sd: Option<&SdCard>, save: Option<&Path>, icons: impl FnOnce(&mut egui::Ui, &[u8], bool)) {
        if self.root.as_deref() != Some(dump.root()) {
            self.root = Some(dump.root().to_path_buf());
            self.names = Names::read_with(dump, sd);
            self.palette = sd.and_then(|sd| sd.read(fashion::COLORS_FILE)).filter(|colors| colors.len() == fashion::game_colors().len()).unwrap_or_else(fashion::game_colors);
            self.forget_clothes();
        }
        let before = (self.character, self.outfits, self.expression);
        let colors = self.palette.clone();
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(LIST_WIDTH);
                widget::card(ui, |ui| {
                    egui::ScrollArea::vertical().id_salt("wardrobe_fields").auto_shrink([false, false]).show(ui, |ui| {
                        self.save_bar(ui, save);
                        self.fields(ui, sd);
                    });
                });
            });
            for place in 0..2 {
                self.load(dump, sd, place);
            }
            ui.vertical(|ui| {
                widget::card(ui, |ui| self.place_column(ui, sd, 0));
                widget::card(ui, |ui| self.name_bar(ui, dump, sd));
                icons(ui, &self.outfits[self.character], self.character == 1);
            });
            ui.vertical(|ui| {
                widget::card(ui, |ui| self.place_column(ui, sd, 1));
            });
        });
        if colors != self.palette {
            if let Some(sd) = sd {
                // The colors of the game need no file.
                let saved = if self.palette == fashion::game_colors() { sd.remove(fashion::COLORS_FILE).map(drop) } else { sd.write(fashion::COLORS_FILE, &self.palette).map(drop) };
                if let Err(message) = saved {
                    self.places[0].status = Some(Err(message));
                }
            }
        }
        if colors != self.palette || before != (self.character, self.outfits, self.expression) {
            if before.0 != self.character {
                self.forget_clothes();
            }
            for place in &mut self.places {
                (place.dressed, place.picture) = (None, None);
            }
            ui.ctx().request_repaint();
        }
    }

    /// Takes the character and the outfit of the save that is open in the studio.
    fn save_bar(&mut self, ui: &mut egui::Ui, save: Option<&Path>) {
        match save {
            Some(save) => ui.horizontal_wrapped(|ui| {
                if widget::button(ui, "Use the outfit of my save") {
                    match gen6_save::outfit_of_file(save) {
                        Ok((boy, outfit)) => {
                            self.character = usize::from(boy);
                            self.outfits[self.character] = outfit;
                            self.save_message = None;
                        }
                        Err(message) => self.save_message = Some(Err(message)),
                    }
                }
                if widget::button_tip(ui, "Give it to my save", "Writes this character and this outfit in your save. Close the game first.") {
                    let boy = self.character == 1;
                    let copies = gen6_core::setting::save_copies_folder();
                    self.save_message = Some(gen6_save::give_outfit_to_file(save, boy, &self.outfits[self.character], &copies).map(|()| "Your save has this outfit.".to_string()));
                }
            })
            .inner,
            None => {
                ui.label(widget::hint("Choose your save on the Home page to use its outfit."));
            }
        }
        match &self.save_message {
            Some(Ok(message)) => {
                ui.label(message);
            }
            Some(Err(message)) => {
                ui.label(egui::RichText::new(message).color(color::ROSE));
            }
            None => {}
        }
        ui.add_space(6.0);
    }

    fn forget_clothes(&mut self) {
        for place in &mut self.places {
            (place.wardrobe, place.dressed, place.picture) = (None, None, None);
        }
    }

    fn load(&mut self, dump: &Dump, sd: Option<&SdCard>, at: usize) {
        let (boy, outfit, expression) = (self.character == 1, self.outfits[self.character], self.expression);
        let place = &mut self.places[at];
        let wardrobe = place.wardrobe.get_or_insert_with(|| Wardrobe::open(dump, sd, boy, at == 1));
        if let Ok(wardrobe) = wardrobe {
            wardrobe.palette.clone_from(&self.palette);
        }
        if place.dressed.is_none() {
            place.dressed = Some(match wardrobe {
                Ok(wardrobe) => wardrobe.dress(&outfit, expression % wardrobe.expressions()),
                Err(message) => Err(message.clone()),
            });
            place.picture = None;
        }
    }

    fn place_column(&mut self, ui: &mut egui::Ui, sd: Option<&SdCard>, at: usize) {
        ui.vertical(|ui| {
            ui.set_width(VIEW as f32);
            ui.label(widget::title(PLACES[at]));
            self.picture(ui, at);
            self.piece_bar(ui, sd, at);
        });
    }

    /// The character: drag to turn it, the wheel zooms.
    fn picture(&mut self, ui: &mut egui::Ui, at: usize) {
        let place = &mut self.places[at];
        let (rect, response) = ui.allocate_exact_size(egui::vec2(VIEW as f32, VIEW as f32), egui::Sense::click_and_drag());
        if response.dragged() {
            let delta = response.drag_delta();
            place.camera.yaw += delta.x * 0.012;
            place.camera.pitch = (place.camera.pitch + delta.y * 0.012).clamp(-1.4, 1.4);
            place.picture = None;
        }
        if response.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            ui.input_mut(|i| {
                i.smooth_scroll_delta = egui::Vec2::ZERO;
                i.raw_scroll_delta = egui::Vec2::ZERO;
            });
            if scroll != 0.0 {
                place.camera.zoom = (place.camera.zoom * (1.0 + scroll * 0.002)).clamp(0.3, 6.0);
                place.picture = None;
            }
        }
        match &place.dressed {
            Some(Ok((model, textures))) => {
                let camera = &place.camera;
                let picture = place.picture.get_or_insert_with(|| {
                    let pixels = render(model, textures, camera, VIEW, VIEW);
                    let image = egui::ColorImage::from_rgba_unmultiplied([VIEW, VIEW], &pixels);
                    gen6_ui::textures::load(ui.ctx(), PICTURES[at], image, egui::TextureOptions::LINEAR)
                });
                ui.painter().image(picture.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
            }
            Some(Err(message)) => {
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, message, egui::FontId::proportional(14.0), color::ROSE);
            }
            None => {}
        }
    }

    /// One worn piece: Export writes its model and its pictures in one file, Import takes that file back.
    fn piece_bar(&mut self, ui: &mut egui::Ui, sd: Option<&SdCard>, at: usize) {
        let place = &mut self.places[at];
        let Some(Ok(wardrobe)) = &place.wardrobe else { return };
        let outfit = &self.outfits[self.character];
        let fields = fashion::fields(self.character == 1);
        let worn: Vec<&'static str> = fields.iter().filter(|field| !wardrobe.files(outfit, field).is_empty()).map(|field| field.name).collect();
        if !worn.contains(&place.edited) {
            place.edited = worn.first().copied().unwrap_or("Face");
        }
        let files = fields.iter().find(|field| field.name == place.edited).map(|field| wardrobe.files(outfit, field)).unwrap_or_default();
        let mut changed = false;
        ui.horizontal(|ui| {
            let combo = gen6_ui::menu::ComboBox::from_id_salt(("wardrobe_edited", at)).selected_text(place.edited).width(120.0).show_ui(ui, |ui| {
                for &name in &worn {
                    widget::menu_value(ui, &mut place.edited, name, name);
                }
            });
            focus::combo_arrows(ui, &combo.response, &mut place.edited, &worn);
            let (kind, extensions): (&str, &[&str]) = if wardrobe.has_model(&files) { ("3D model", &["glb", "gltf"]) } else { ("Picture", &["png"]) };
            if widget::button(ui, "Export") {
                let name = format!("{}.{}", place.edited.to_lowercase().replace(' ', "_"), extensions[0]);
                if let Some(file) = gen6_ui::dialog::FileDialog::new().set_title("Export the piece").add_filter(kind, extensions).set_file_name(name).save_file() {
                    place.status = Some(wardrobe.export(&files, &file).map(|()| "The piece is in the file.".to_string()));
                }
            }
            let Some(sd) = sd else { return };
            if widget::button(ui, "Import") {
                if let Some(file) = gen6_ui::dialog::FileDialog::new().set_title("Import the piece").add_filter(kind, extensions).pick_file() {
                    place.status = Some(wardrobe.import(sd, &files, &file));
                    changed = true;
                }
            }
            if widget::button(ui, "Reset") {
                place.status = Some(wardrobe.reset(sd, &files).map(|count| format!("{count} files of the game are back.")));
                changed = true;
            }
        });
        match &place.status {
            Some(Ok(message)) => {
                ui.colored_label(color::ACCENT, message);
            }
            Some(Err(message)) => {
                ui.colored_label(color::ROSE, message);
            }
            None => {}
        }
        if changed {
            // The textures of the character are read again.
            (place.wardrobe, place.dressed, place.picture) = (None, None, None);
        }
    }

    /// The English name of the piece that the bar of the overworld has chosen.
    fn name_bar(&mut self, ui: &mut egui::Ui, dump: &Dump, sd: Option<&SdCard>) {
        let (Some(sd), boy) = (sd, self.character == 1) else { return };
        let outfit = &self.outfits[self.character];
        let edited = self.places[0].edited;
        let number = fashion::fields(boy).iter().find(|field| field.name == edited).and_then(|field| match field.values {
            Values::Piece(first, _) => fashion::get(outfit, field.bit, field.width).checked_sub(1).map(|at| first + at as u16),
            _ => None,
        });
        let Some((number, current)) = number.and_then(|number| Some((number, self.names.name(dump, Some(sd), boy, number)?))) else { return };
        let place = &mut self.places[0];
        if place.name.0 != number {
            place.name = (number, current);
        }
        let mut renamed = false;
        ui.set_width(VIEW as f32);
        ui.horizontal(|ui| {
            ui.label("Name");
            ui.add(egui::TextEdit::singleline(&mut place.name.1).desired_width(220.0));
            if widget::button(ui, "Rename") {
                place.status = Some(self.names.rename(dump, sd, boy, number, &place.name.1).map(|()| "The name is changed.".to_string()));
                renamed = true;
            }
        });
        if renamed {
            self.names = Names::read_with(dump, Some(sd));
        }
    }

    /// The menus of the outfit.
    fn fields(&mut self, ui: &mut egui::Ui, sd: Option<&SdCard>) {
        let boy = self.character == 1;
        let shown_character = self.character;
        let expressions = self.places.iter().filter_map(|place| place.wardrobe.as_ref()?.as_ref().ok()).map(Wardrobe::expressions).max().unwrap_or(1);
        self.expression %= expressions;
        egui::Grid::new("wardrobe_grid").show(ui, |ui| {
            ui.label("Character");
            let combo = gen6_ui::menu::ComboBox::from_id_salt("wardrobe_character").selected_text(CHARACTERS[self.character]).width(214.0).show_ui(ui, |ui| {
                for (value, name) in CHARACTERS.iter().enumerate() {
                    widget::menu_value(ui, &mut self.character, value, *name);
                }
            });
            focus::combo_arrows(ui, &combo.response, &mut self.character, &[0, 1]);
            ui.end_row();
            ui.label("Expression");
            let shown = format!("Expression {}", self.expression + 1);
            let combo = gen6_ui::menu::ComboBox::from_id_salt("wardrobe_expression").selected_text(shown).width(214.0).show_ui(ui, |ui| {
                for value in 0..expressions {
                    widget::menu_value(ui, &mut self.expression, value, &format!("Expression {}", value + 1));
                }
            });
            let values: Vec<usize> = (0..expressions).collect();
            focus::combo_arrows(ui, &combo.response, &mut self.expression, &values);
            ui.end_row();
            let outfit = &mut self.outfits[shown_character];
            for field in fashion::fields(boy) {
                let list: Vec<String> = match field.values {
                    Values::Piece(first, count) => std::iter::once("None".to_string())
                        .chain((0..usize::from(count)).map(|place| self.names.piece(boy, field, first + place as u16, place)))
                        .collect(),
                    Values::Color(colors) => (1..=colors.len()).map(|at| format!("Color {at}")).collect(),
                    Values::Choice(choices) => std::iter::once("None").chain(choices.iter().copied()).map(str::to_string).collect(),
                };
                let mut at = fashion::get(outfit, field.bit, field.width);
                let before = at;
                ui.label(field.name);
                // A color has its choice and, beside it, the color itself.
                let slot = fashion::color_slot(boy, field.name);
                let width = if slot.is_some() { 76.0 } else { 214.0 };
                ui.horizontal(|ui| {
                let shown = list.get(at).cloned().unwrap_or_default();
                let combo = gen6_ui::menu::ComboBox::from_id_salt(("wardrobe", field.name)).selected_text(shown).width(width).height(360.0).show_ui(ui, |ui| {
                    for (value, name) in list.iter().enumerate() {
                        widget::menu_value(ui, &mut at, value, name);
                    }
                });
                let values: Vec<usize> = (0..list.len()).collect();
                focus::combo_arrows(ui, &combo.response, &mut at, &values);
                if at != before {
                    fashion::set(outfit, field.bit, field.width, at);
                }
                if let Some(slot) = slot.filter(|_| at < list.len()) {
                    let start = (slot + at) * 3;
                    let mut rgb = [self.palette[start], self.palette[start + 1], self.palette[start + 2]];
                    if sd.is_some() && widget::color_edit(ui, ("wardrobe_color", boy, field.name), &mut rgb) {
                        self.palette[start..start + 3].copy_from_slice(&rgb);
                    }
                }
                });
                ui.end_row();
            }
        });
        if sd.is_some() && self.palette != fashion::game_colors() && widget::button(ui, "Reset the colors") {
            self.palette = fashion::game_colors();
        }
    }
}
