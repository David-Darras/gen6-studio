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

//! The Player page: the list of the things of a character on the left, the chosen one on the right.

use crate::icons;
use crate::avatar;
use crate::wardrobe_view::WardrobeView;
use crate::store::{entries, Entry, Kind, Store, ICON_SIDE, PLAYERS};
use gen6_core::game::Game;
use gen6_core::model::{parse_model, parse_textures, Model, Texture};
use gen6_core::render::{render, Camera};
use gen6_core::{Dump, SdCard};
use gen6_ui::history::{Step, Steps};
use gen6_ui::picker::{picker, Group};
use gen6_ui::theme::color;
use gen6_ui::{egui, focus, widget, Module, Session};
use std::collections::HashMap;
use std::path::PathBuf;

/// The size of the picture of a model, in points.
const VIEW: usize = 400;
/// The width of the list on the left.
const LIST_WIDTH: f32 = 220.0;

/// A step of the history: a file of the SD card as it was, and the line of the list that changed it.
struct Replaced {
    player: usize,
    line: usize,
    icon: usize,
    path: String,
    bytes: Option<Vec<u8>>,
}

/// The model that the page draws.
struct Shown {
    kind: Kind,
    model: Result<(Model, HashMap<String, Texture>), String>,
    camera: Camera,
    picture: Option<egui::TextureHandle>,
}

pub struct PlayerPage {
    root: Option<PathBuf>,
    /// The SD card that the pictures and the steps are for.
    card: Option<PathBuf>,
    store: Option<Store>,
    error: Option<String>,
    /// 0 Brendan, 1 May.
    player: usize,
    /// The chosen line of the list.
    line: usize,
    /// The icon of the line "All the PSS icons".
    icon: usize,
    /// The icon that the button "Use this icon" copies.
    source: usize,
    /// The models that the button "Use this model" takes: one for the overworld and the Soar sequence, one for the battles.
    other_character: u16,
    other_trainer: u16,
    /// The joints that the model of the menu shares with the one of the player, for the thing that is shown.
    joints: Option<((Kind, u16), Result<(usize, usize), String>)>,
    /// The pictures of the screen, by their file and name. Emptied at each change.
    pictures: HashMap<String, Option<egui::TextureHandle>>,
    shown: Option<Shown>,
    wardrobe: WardrobeView,
    status: Option<(bool, String)>,
    reset_open: bool,
    steps: Steps<Replaced>,
    /// The pixel editor of a PSS icon, with the picture that it edits.
    editor: Option<(gen6_ui::pixel_editor::PixelEditor, Kind, usize, usize)>,
}

impl Default for PlayerPage {
    fn default() -> Self {
        PlayerPage { wardrobe: WardrobeView::default(), root: None, card: None, store: None, error: None, player: 0, line: 0, icon: 38, source: 38, other_character: 182, other_trainer: 8, joints: None, pictures: HashMap::new(), shown: None, status: None, reset_open: false, steps: Steps::default(), editor: None }
    }
}

impl PlayerPage {
    fn open(&mut self, dump: &Dump) {
        self.root = Some(dump.root().to_path_buf());
        self.forget_pictures();
        self.steps.clear();
        self.status = None;
        // X and Y have other icons: the first trainer of their list is chosen.
        if Game::current().is_x_y() {
            (self.icon, self.source) = (3, 3);
            self.line = self.line.min(entries(0).len());
        }
        match Store::open(dump) {
            Ok(store) => (self.store, self.error) = (Some(store), None),
            Err(message) => (self.store, self.error) = (None, Some(message)),
        }
    }

    /// The pictures and the model are read again at the next frame.
    fn forget_pictures(&mut self) {
        self.pictures.clear();
        self.shown = None;
        self.joints = None;
    }

    /// The chosen thing.
    fn entry(&self) -> Entry {
        match entries(self.player).get(self.line) {
            Some(entry) => *entry,
            None => Entry { name: "PSS icons", note: "Every picture of the PSS: the trainers that a player can choose, and the pieces of the avatars of X and Y.", kind: Kind::Icon(self.icon) },
        }
    }

    /// A picture of the game or of the SD card, as a texture.
    fn texture(&mut self, ctx: &egui::Context, sd: Option<&SdCard>, kind: Kind) -> Option<egui::TextureHandle> {
        let key = match kind {
            Kind::Picture(_, _, name) | Kind::Intro(name) => format!("{}/{name}", kind.path()),
            _ => kind.path(),
        };
        if !self.pictures.contains_key(&key) {
            let made = self.store.as_ref().and_then(|store| store.picture(sd, kind).ok()).map(|(width, height, rgba)| {
                let image = egui::ColorImage::from_rgba_unmultiplied([width, height], &rgba);
                gen6_ui::textures::load(ctx, format!("player/{key}"), image, egui::TextureOptions::NEAREST)
            });
            self.pictures.insert(key.clone(), made);
        }
        self.pictures.get(&key)?.clone()
    }

    /// Does an action that writes the file of `kind` on the SD card, keeps the old file for the undo, and tells the result.
    fn change(&mut self, sd: &SdCard, kind: Kind, done: &str, action: impl FnOnce(&Store) -> Result<(), String>) {
        let Some(store) = &self.store else { return };
        let path = kind.path();
        let before = sd.read(&path);
        match action(store) {
            Ok(()) => {
                self.steps.done(Replaced { player: self.player, line: self.line, icon: self.icon, path, bytes: before });
                self.status = Some((true, done.to_string()));
            }
            Err(message) => self.status = Some((false, message)),
        }
        self.forget_pictures();
    }

    /// Undo or redo: the file of the SD card goes back, and its line is shown.
    fn step(&mut self, step: Step, sd: &SdCard) {
        let mut shown = None;
        let done = self.steps.apply(step, |kept| {
            let replaced = Replaced { player: kept.player, line: kept.line, icon: kept.icon, path: kept.path.clone(), bytes: sd.read(&kept.path) };
            Store::put(sd, &kept.path, kept.bytes.as_deref())?;
            shown = Some((kept.player, kept.line, kept.icon));
            Ok(replaced)
        });
        match done {
            Some(Ok(())) => {
                if let Some(place) = shown {
                    (self.player, self.line, self.icon) = place;
                }
                let way = if step == Step::Undo { "Undone" } else { "Done again" };
                self.status = Some((true, format!("{way}.")));
            }
            Some(Err(message)) => self.status = Some((false, message)),
            None => {}
        }
        self.forget_pictures();
    }

    fn export(&mut self, sd: Option<&SdCard>, entry: Entry) {
        let Some(store) = &self.store else { return };
        let owner = if Game::current().is_x_y() { "player" } else { PLAYERS[self.player] };
        let name = format!("{owner}_{}", entry.name).to_lowercase().replace([' ', ','], "_");
        let (extension, label) = if entry.kind.is_model() { ("glb", "3D model") } else { ("png", "PNG picture") };
        let Some(path) = gen6_ui::dialog::FileDialog::new().set_title("Export").set_file_name(format!("{name}.{extension}")).add_filter(label, &[extension]).save_file() else { return };
        let result = if entry.kind.is_model() {
            store.export_model(sd, entry.kind).and_then(|file| std::fs::write(&path, file).map_err(|e| e.to_string()))
        } else {
            store.picture(sd, entry.kind).and_then(|(width, height, rgba)| image::save_buffer_with_format(&path, &rgba, width as u32, height as u32, image::ColorType::Rgba8, image::ImageFormat::Png).map_err(|e| e.to_string()))
        };
        self.status = Some(match result {
            Ok(()) => (true, format!("Exported to {}.", path.display())),
            Err(message) => (false, format!("{}: {message}", path.display())),
        });
    }

    fn import(&mut self, sd: &SdCard, entry: Entry) {
        let dialog = gen6_ui::dialog::FileDialog::new().set_title("Import");
        if entry.kind.is_model() {
            let Some(file) = dialog.add_filter("3D model", &["glb", "gltf"]).pick_file() else { return };
            self.change(sd, entry.kind, "The model is changed.", |store| store.import_model(sd, entry.kind, &file, 1.0));
        } else {
            let Some(file) = dialog.add_filter("PNG picture", &["png"]).pick_file() else { return };
            self.change(sd, entry.kind, "The picture is changed.", |store| {
                let picture = image::open(&file).map_err(|e| format!("{}: {e}", file.display()))?.to_rgba8();
                store.set_picture(sd, entry.kind, picture.width() as usize, picture.height() as usize, picture.as_raw())
            });
        }
    }

    /// The list on the left: the pictures, then the models. The up and down arrows choose the line.
    fn list(&mut self, ui: &mut egui::Ui, sd: Option<&SdCard>) {
        let things = entries(self.player);
        let all_icons = things.len();
        let mut chosen = None;
        let top = ui.cursor().min;
        for line in 0..=all_icons {
            if line == 0 {
                ui.label(widget::title("Pictures"));
            }
            if line < all_icons && things[line].kind.is_model() && !things[line - 1].kind.is_model() {
                ui.add_space(6.0);
                ui.label(widget::title("3D models"));
            }
            if line == all_icons {
                ui.add_space(6.0);
                ui.label(widget::title("Other trainers"));
            }
            let (name, kind) = things.get(line).map_or(("All the PSS icons", Kind::Icon(self.icon)), |entry| (entry.name, entry.kind));
            let changed = self.store.as_ref().is_some_and(|store| store.changed(sd, kind));
            let picture = if kind.is_model() { None } else { self.texture(ui.ctx(), sd, kind) };
            let row = ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(34.0, 30.0), egui::Sense::hover());
                match &picture {
                    Some(texture) => paint_picture(ui, rect, texture),
                    None => {
                        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "🧍", egui::FontId::proportional(18.0), color::ACCENT);
                    }
                }
                let text = if changed { egui::RichText::new(name).color(color::ACCENT) } else { egui::RichText::new(name) };
                ui.selectable_label(self.line == line, text)
            });
            let response = row.inner;
            widget::scroll_to_chosen(ui, &response, self.line == line);
            if response.clicked() {
                chosen = Some(line);
            }
        }
        // A click in the list gives it the focus: then the arrows choose the line.
        let area = egui::Rect::from_min_max(top, egui::pos2(top.x + LIST_WIDTH, ui.cursor().min.y));
        let clicked = ui.input(|i| i.pointer.any_pressed()) && ui.rect_contains_pointer(area);
        if focus::focus(ui, egui::Id::new("player_list"), area, clicked, false, None) {
            if let Some(to) = focus::stepped(self.line, focus::steps(ui, false), all_icons + 1) {
                chosen = Some(to);
            }
        }
        if let Some(line) = chosen {
            if line != self.line {
                self.line = line;
                self.status = None;
            }
        }
    }

    /// A menu of the PSS icons, with their pictures, one on each line.
    fn icon_menu(&mut self, ui: &mut egui::Ui, id: &str, value: &mut usize, sd: Option<&SdCard>) {
        let count = self.store.as_ref().map_or(0, Store::icon_count);
        let combo = gen6_ui::menu::ComboBox::from_id_salt(id).selected_text(icons::label(*value, count)).width(300.0).height(420.0).show_ui(ui, |ui| {
            let height = 34.0;
            let mut list = egui::ScrollArea::vertical().id_salt((id, "rows")).max_height(400.0);
            // The menu opens on the chosen icon, with some icons above it.
            let now = ui.ctx().cumulative_pass_nr();
            let last: Option<u64> = ui.data(|d| d.get_temp(egui::Id::new((id, "open"))));
            ui.data_mut(|d| d.insert_temp(egui::Id::new((id, "open")), now));
            if last.map_or(true, |last| last + 1 < now) {
                list = list.vertical_scroll_offset(value.saturating_sub(4) as f32 * (height + ui.spacing().item_spacing.y));
            }
            if let Some(at) = gen6_ui::menu::moved_to(ui) {
                list = list.vertical_scroll_offset(at.saturating_sub(4) as f32 * (height + ui.spacing().item_spacing.y));
            }
            let files: Vec<usize> = (1..=count).filter(|&file| gen6_ui::menu::matches(ui, &icons::label(file, count))).collect();
            list.show_rows(ui, height, files.len(), |ui, range| {
                gen6_ui::menu::skip(ui, range.start);
                let after = files.len() - range.end;
                for &file in &files[range] {
                    let texture = self.texture(ui.ctx(), sd, Kind::Icon(file));
                    ui.horizontal(|ui| {
                        ui.set_height(height);
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(height, height), egui::Sense::hover());
                        if let Some(texture) = &texture {
                            paint_picture(ui, rect, texture);
                        }
                        if gen6_ui::widget::menu_row(ui, *value == file, icons::label(file, count)).clicked() {
                            *value = file;
                        }
                    });
                }
                gen6_ui::menu::skip(ui, after);
            });
        });
        let values: Vec<usize> = (1..=count).collect();
        focus::combo_arrows(ui, &combo.response, value, &values);
    }

    /// The card of a picture.
    fn picture_card(&mut self, ui: &mut egui::Ui, sd: Option<&SdCard>, entry: Entry) {
        match self.texture(ui.ctx(), sd, entry.kind) {
            Some(texture) => {
                let size = texture.size_vec2();
                // Whole pixels, up to 320 points.
                let zoom = (320.0 / size.x.max(size.y)).floor().max(1.0);
                let (rect, _) = ui.allocate_exact_size(size * zoom + egui::vec2(16.0, 16.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, egui::Rounding::same(10.0), color::surface_strong());
                paint_picture(ui, rect.shrink(8.0), &texture);
                ui.label(widget::hint(&format!("{} × {} pixels", size.x, size.y)));
            }
            None => {
                ui.label(egui::RichText::new("This picture cannot be read.").color(color::ROSE));
            }
        }
        let Kind::Icon(target) = entry.kind else { return };
        ui.add_space(10.0);
        let (_, edit) = widget::button_response(ui, "Edit", None);
        if let (true, None, Some(store)) = (edit, &self.editor, &self.store) {
            if let Ok((width, height, rgba)) = store.picture(sd, entry.kind) {
                self.editor = Some((gen6_ui::pixel_editor::PixelEditor::new("Edit the icon", width, height, &rgba), entry.kind, width, height));
            }
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(widget::hint("Use the picture of"));
            let mut source = self.source;
            self.icon_menu(ui, "player_icon_source", &mut source, sd);
            self.source = source;
            let use_it = ui.add_enabled(sd.is_some() && source != target, egui::Button::new("Use this icon")).on_hover_text("Gives this icon the picture of the icon of the menu.");
            if let (true, Some(sd)) = (use_it.clicked(), sd) {
                self.change(sd, entry.kind, "The icon has its new picture.", |store| store.copy_icon(sd, source, target));
            }
        });
    }

    /// Under the character of X and Y: its PSS icon, made of the pictures of its outfit, and the pictures that can be
    /// changed (the layers of the icon, the Town Map and every icon).
    fn icons_card(&mut self, ui: &mut egui::Ui, sd: Option<&SdCard>, outfit: &[u8], boy: bool) {
        let Some(table) = self.store.as_ref().and_then(Store::icon_table) else { return };
        let layers = avatar::layers(&table, boy, outfit);
        ui.set_width(340.0);
        ui.label(widget::title("PSS icon"));
        let key = format!("avatar/{layers:?}");
        if !self.pictures.contains_key(&key) {
            let made = self.avatar(sd, &layers).map(|(width, height, rgba)| {
                let image = egui::ColorImage::from_rgba_unmultiplied([width, height], &rgba);
                gen6_ui::textures::load(ui.ctx(), "player/avatar", image, egui::TextureOptions::NEAREST)
            });
            self.pictures.insert(key.clone(), made);
        }
        let whole = self.pictures.get(&key).cloned().flatten();
        let mut things: Vec<Entry> = avatar::LAYERS.iter().zip(layers).filter_map(|(&name, file)| Some(Entry { name, note: "", kind: Kind::Icon(file?) })).collect();
        things.extend(entries(0));
        things.push(Entry { name: "Another icon", note: "", kind: Kind::Icon(self.icon) });
        self.line = self.line.min(things.len() - 1);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(96.0, 96.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, egui::Rounding::same(8.0), color::surface_strong());
            if let Some(texture) = &whole {
                paint_picture(ui, rect.shrink(8.0), texture);
            }
            ui.vertical(|ui| {
                let lines: Vec<usize> = (0..things.len()).collect();
                let combo = gen6_ui::menu::ComboBox::from_id_salt("player_avatar_picture").selected_text(things[self.line].name).width(170.0).show_ui(ui, |ui| {
                    for (line, thing) in things.iter().enumerate() {
                        widget::menu_value(ui, &mut self.line, line, thing.name);
                    }
                });
                focus::combo_arrows(ui, &combo.response, &mut self.line, &lines);
                if things[self.line].name == "Another icon" {
                    let mut icon = self.icon;
                    self.icon_menu(ui, "player_avatar_other", &mut icon, sd);
                    self.icon = icon;
                } else if let Some(texture) = self.texture(ui.ctx(), sd, things[self.line].kind) {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(48.0, 48.0), egui::Sense::hover());
                    paint_picture(ui, rect, &texture);
                }
            });
        });
        let thing = things[self.line];
        ui.horizontal(|ui| {
            let (_, edit) = widget::button_response(ui, "Edit", None);
            if let (true, None, Some(store)) = (edit, &self.editor, &self.store) {
                if let Ok((width, height, rgba)) = store.picture(sd, thing.kind) {
                    self.editor = Some((gen6_ui::pixel_editor::PixelEditor::new("Edit the picture", width, height, &rgba), thing.kind, width, height));
                }
            }
            if widget::button(ui, "Export") {
                self.export(sd, thing);
            }
            if let Some(sd) = sd {
                if widget::button(ui, "Import") {
                    self.import(sd, thing);
                }
                if widget::button(ui, "Reset") {
                    self.change(sd, thing.kind, "The picture of the game is back.", |_| Store::put(sd, &thing.kind.path(), None));
                }
            }
            if widget::button(ui, "Export icon") {
                if let (Some((width, height, rgba)), Some(path)) = (self.avatar(sd, &layers), gen6_ui::dialog::FileDialog::new().set_title("Export").set_file_name("pss_icon.png").add_filter("PNG picture", &["png"]).save_file()) {
                    self.status = Some(match gen6_ui::picture_box::write_png(&path, &rgba, width, height) {
                        Ok(()) => (true, format!("Exported to {}.", path.display())),
                        Err(message) => (false, message),
                    });
                }
            }
        });
        if let Some((good, message)) = &self.status {
            ui.colored_label(if *good { color::ACCENT } else { color::ROSE }, message);
        }
    }

    /// The layers of the icon one over the other.
    fn avatar(&self, sd: Option<&SdCard>, layers: &[Option<usize>]) -> Option<(usize, usize, Vec<u8>)> {
        let store = self.store.as_ref()?;
        let mut whole: Option<(usize, usize, Vec<u8>)> = None;
        for &file in layers.iter().flatten() {
            let Ok((width, height, rgba)) = store.picture(sd, Kind::Icon(file)) else { continue };
            match &mut whole {
                Some((w, h, under)) if (*w, *h) == (width, height) => avatar::over(under, &rgba),
                Some(_) => {}
                None => whole = Some((width, height, rgba)),
            }
        }
        whole
    }

    /// The window of the pixel editor, when it is open: the icon that it gives goes on the SD card.
    fn editor_window(&mut self, ctx: &egui::Context, sd: Option<&SdCard>) {
        use gen6_ui::pixel_editor::Outcome;
        let Some((mut editor, kind, width, height)) = self.editor.take() else { return };
        match editor.show(ctx) {
            Outcome::Open => self.editor = Some((editor, kind, width, height)),
            Outcome::Cancel => {}
            Outcome::Apply(pixels) => match sd {
                Some(sd) => self.change(sd, kind, "The icon is changed.", |store| store.set_picture(sd, kind, width, height, &pixels)),
                None => self.status = Some((false, "The SD card is not chosen: nothing can be saved.".to_string())),
            },
        }
    }

    /// The card of a model: drag to turn it, the wheel zooms.
    fn model_card(&mut self, ui: &mut egui::Ui, sd: Option<&SdCard>, entry: Entry) {
        if self.shown.as_ref().map_or(true, |shown| shown.kind != entry.kind) {
            let model = match &self.store {
                Some(store) => store.model(sd, entry.kind).and_then(|bytes| Ok((parse_model(&bytes)?, parse_textures(&bytes)?.into_iter().map(|t| (t.name.clone(), t)).collect()))),
                None => Err("The dump is not open.".to_string()),
            };
            self.shown = Some(Shown { kind: entry.kind, model, camera: Camera::default(), picture: None });
        }
        let Some(shown) = &mut self.shown else { return };
        let (rect, response) = ui.allocate_exact_size(egui::vec2(VIEW as f32, VIEW as f32), egui::Sense::click_and_drag());
        let mut turned = false;
        if response.dragged() {
            let delta = response.drag_delta();
            shown.camera.yaw += delta.x * 0.012;
            shown.camera.pitch = (shown.camera.pitch + delta.y * 0.012).clamp(-1.4, 1.4);
            turned = true;
        }
        if response.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            // The wheel zooms the model only: the page does not scroll at the same time.
            ui.input_mut(|i| {
                i.smooth_scroll_delta = egui::Vec2::ZERO;
                i.raw_scroll_delta = egui::Vec2::ZERO;
            });
            if scroll != 0.0 {
                shown.camera.zoom = (shown.camera.zoom * (1.0 + scroll * 0.002)).clamp(0.3, 6.0);
                turned = true;
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        if turned || shown.picture.is_none() {
            if let Ok((model, textures)) = &shown.model {
                let pixels = render(model, textures, &shown.camera, VIEW, VIEW);
                let image = egui::ColorImage::from_rgba_unmultiplied([VIEW, VIEW], &pixels);
                shown.picture = Some(gen6_ui::textures::load(ui.ctx(), "player_model_view", image, egui::TextureOptions::LINEAR));
            }
        }
        ui.painter().rect_filled(rect, egui::Rounding::same(10.0), color::surface());
        ui.painter().rect_stroke(rect, egui::Rounding::same(10.0), egui::Stroke::new(1.0_f32, color::border()));
        match (&shown.model, &shown.picture) {
            (Ok(_), Some(texture)) => {
                ui.painter().image(texture.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
            }
            (Err(message), _) => {
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, message, egui::FontId::proportional(14.0), color::ROSE);
            }
            _ => {}
        }
    }

    /// Under a model: the menu of the other models of the game, and the button that takes the chosen one.
    fn model_menu(&mut self, ui: &mut egui::Ui, sd: Option<&SdCard>, entry: Entry) {
        let Some(store) = &self.store else { return };
        let models = store.models_for(entry.kind);
        let battle = matches!(entry.kind, Kind::Battle(_));
        let mut chosen = if battle { self.other_trainer } else { self.other_character };
        let mut use_it = false;
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(widget::hint("Use the model of"));
            let shown = models.iter().find(|(number, _)| *number == chosen).map_or("(none)".to_string(), |(_, name)| name.clone());
            let id = if battle { "player_other_trainer" } else { "player_other_character" };
            picker(ui, id, &shown, 300.0, &mut chosen, None, || {
                if battle {
                    return vec![Group { title: "Trainers of the battles".to_string(), entries: models.clone() }];
                }
                // The characters of the two players first.
                let players: Vec<usize> = (0..PLAYERS.len()).flat_map(|player| entries(player)).filter_map(|entry| if let Kind::Overworld(pack) = entry.kind { Some(pack) } else { None }).collect();
                let (own, others): (Vec<_>, Vec<_>) = models.iter().cloned().partition(|(number, _)| players.contains(&usize::from(*number)));
                vec![Group { title: "Player characters".to_string(), entries: own }, Group { title: "Characters of the game".to_string(), entries: others }]
            });
            let note = "Gives this model the 3D model of the menu. The motions of the player stay. Not tested in the game: a model with other joints or faces can show problems.";
            use_it = ui.add_enabled(sd.is_some(), egui::Button::new("Use this model")).on_hover_text(note).on_disabled_hover_text(note).clicked();
        });
        if battle {
            self.other_trainer = chosen;
        } else {
            self.other_character = chosen;
        }
        let key = (entry.kind, chosen);
        if self.joints.as_ref().map(|(of, _)| *of) != Some(key) {
            self.joints = Some((key, store.shared_joints(entry.kind, chosen)));
        }
        match self.joints.as_ref().map(|(_, joints)| joints) {
            Some(Ok(_)) => {}
            Some(Err(message)) => {
                ui.label(egui::RichText::new(message).color(color::amber()));
            }
            None => {}
        }
        if let (true, Some(sd)) = (use_it, sd) {
            self.change(sd, entry.kind, "The model is changed.", |store| store.use_model(sd, entry.kind, chosen));
        }
    }

    /// The right side: the name of the thing, the buttons, then the thing.
    fn detail(&mut self, ui: &mut egui::Ui, sd: Option<&SdCard>) {
        // The texts and the rows wrap at the edge of the window.
        ui.set_max_width((ui.available_width() - 4.0).max(200.0));
        let all_icons = entries(self.player).len();
        // X and Y have no choice between the two characters.
        let owner = if Game::current().is_x_y() { "the player" } else { PLAYERS[self.player] };
        widget::card(ui, |ui| {
            if self.line == all_icons {
                ui.horizontal(|ui| {
                    ui.label(widget::hint("Icon"));
                    let mut icon = self.icon;
                    self.icon_menu(ui, "player_icon", &mut icon, sd);
                    self.icon = icon;
                });
                ui.add_space(6.0);
            }
            let entry = self.entry();
            let title = if self.line == all_icons { icons::label(self.icon, self.store.as_ref().map_or(0, Store::icon_count)) } else { format!("{} · {}", if Game::current().is_x_y() { "Player" } else { owner }, entry.name) };
            ui.label(widget::title(&title)).on_hover_text(entry.note);
            ui.label(widget::hint(entry.note));
            ui.add_space(6.0);
            let changed = self.store.as_ref().is_some_and(|store| store.changed(sd, entry.kind));
            let model = entry.kind.is_model();
            ui.horizontal_wrapped(|ui| {
                let clicks = widget::action_bar(
                    ui,
                    widget::ActionBar {
                        export: Some(true),
                        import: Some(sd.is_some()),
                        reset: Some(changed && sd.is_some()),
                        notes: widget::ActionNotes {
                            export: if model { "Writes the model in a GLB file." } else { "Writes the picture in a PNG file." },
                            import: if model { "Replaces the model with a glTF or GLB file. The new model must have the joints of the old one." } else { "Replaces the picture with a PNG file of the same size." },
                            reset: "Puts the file of the game back.",
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                );
                if clicks.export {
                    self.export(sd, entry);
                }
                if let (true, Some(sd)) = (clicks.import, sd) {
                    self.import(sd, entry);
                }
                self.reset_open |= clicks.reset;
                if let (Some(step), Some(sd)) = (self.steps.asked(ui, sd.is_some()), sd) {
                    self.step(step, sd);
                }
                if changed {
                    widget::badge(ui, "From the SD card", color::TEAL);
                } else {
                    widget::badge(ui, "From the romfs", color::GREEN);
                }
            });
            if sd.is_none() {
                ui.label(egui::RichText::new("The SD card is not chosen: you can look and export, but nothing can be saved.").color(color::amber()));
            }
            if let Some((good, message)) = &self.status {
                ui.label(egui::RichText::new(message).color(if *good { color::GREEN } else { color::ROSE }));
            }
            ui.add_space(8.0);
            // A step or an import changed the chosen line: it is read again.
            let entry = self.entry();
            if entry.kind.is_model() {
                self.model_card(ui, sd, entry);
                self.model_menu(ui, sd, entry);
            } else {
                self.picture_card(ui, sd, entry);
            }
        });
        let entry = self.entry();
        if widget::reset_window(ui.ctx(), &mut self.reset_open, &format!("{} of {owner}", entry.name), &mut []) {
            if let Some(sd) = sd {
                self.change(sd, entry.kind, "The file of the game is back.", |store| store.reset(sd, entry.kind));
            }
        }
    }
}

/// A picture in the middle of a rectangle, as large as it can be with its proportions.
fn paint_picture(ui: &egui::Ui, rect: egui::Rect, texture: &egui::TextureHandle) {
    let size = texture.size_vec2();
    let zoom = (rect.width() / size.x).min(rect.height() / size.y);
    let zoom = if size.x <= ICON_SIDE as f32 && zoom >= 1.0 { zoom.floor() } else { zoom };
    let place = egui::Rect::from_center_size(rect.center(), size * zoom);
    ui.painter().image(texture.id(), place, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
}

impl Module for PlayerPage {
    fn title(&self) -> &str {
        "Player"
    }

    fn icon(&self) -> &str {
        "👤"
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        widget::set_page_focus(ui.ctx(), session.focus_page);
        self.editor_window(ui.ctx(), session.sd.as_ref());
        widget::update_navigation(ui);
        ui.add_space(8.0);
        ui.heading("Player");
        ui.add_space(8.0);
        let Some(dump) = session.dump.as_ref() else {
            widget::missing_card(ui, session.missing().unwrap_or("Choose the dump of the game on the Home page."));
            return;
        };
        if self.root.as_deref() != Some(dump.root()) {
            self.open(dump);
        }
        if let Some(message) = &self.error {
            ui.label(egui::RichText::new(message).color(color::ROSE));
            return;
        }
        let sd = session.sd.clone();
        let card = sd.as_ref().map(|sd| sd.root().to_path_buf());
        if self.card != card {
            self.card = card;
            self.forget_pictures();
            self.steps.clear();
        }
        if Game::current().is_x_y() {
            let mut wardrobe = std::mem::take(&mut self.wardrobe);
            wardrobe.show(ui, dump, sd.as_ref(), session.save_file.as_deref(), |ui, outfit, boy| {
                widget::card(ui, |ui| self.icons_card(ui, sd.as_ref(), outfit, boy));
            });
            self.wardrobe = wardrobe;
            return;
        }
        if widget::tabs(ui, "player", &PLAYERS, &mut self.player) {
            // The icon of the menu "Use the picture of" follows the character.
            if let Kind::Icon(file) = entries(self.player)[0].kind {
                (self.source, self.icon) = (file, file);
            }
            self.status = None;
        }
        ui.add_space(6.0);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(LIST_WIDTH);
                egui::ScrollArea::vertical().id_salt("player_list_scroll").auto_shrink([false, false]).max_width(LIST_WIDTH).show(ui, |ui| self.list(ui, sd.as_ref()));
            });
            ui.vertical(|ui| {
                egui::ScrollArea::vertical().id_salt("player_detail_scroll").auto_shrink([false, false]).show(ui, |ui| self.detail(ui, sd.as_ref()));
            });
        });
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// With the dump: every line of both characters draws, and an icon that is copied is undone and done again with the keys.
    #[test]
    fn the_page_draws_every_line_and_undoes_a_change() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let folder = std::env::temp_dir().join(format!("gen6_player_page_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open_with(&folder.to_string_lossy(), Some(folder.join("work"))).unwrap();
        let mut session = Session { dump: Some(Dump::open(&root).unwrap()), sd: Some(sd.clone()), focus_page: true, ..Session::default() };
        let mut page = PlayerPage::default();
        let ctx = egui::Context::default();
        let mut frame = |page: &mut PlayerPage, input: egui::RawInput| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0))), ..input };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, &mut session));
            });
        };
        let x_y = Game::current().is_x_y();
        for player in 0..if x_y { 1 } else { PLAYERS.len() } {
            for line in 0..=entries(player).len() {
                (page.player, page.line) = (player, line);
                frame(&mut page, Default::default());
                assert!(page.error.is_none(), "{:?}", page.error);
                if let Some(shown) = &page.shown {
                    assert!(shown.model.is_ok(), "line {line}: {:?}", shown.model.as_ref().err());
                }
            }
        }
        // An icon: the first line of Omega Ruby and Alpha Sapphire, the list of the icons in X and Y.
        (page.player, page.line) = (0, if x_y { entries(0).len() } else { 0 });
        let kind = page.entry().kind;
        let Kind::Icon(target) = kind else { panic!("{kind:?} is not an icon") };
        page.change(&sd, kind, "Changed.", |store| store.copy_icon(&sd, 39, target));
        assert!(sd.read(&kind.path()).is_some());
        frame(&mut page, gen6_ui::history::test_keys(egui::Key::Z));
        assert!(sd.read(&kind.path()).is_none(), "{:?}", page.status);
        frame(&mut page, gen6_ui::history::test_keys(egui::Key::Y));
        assert!(sd.read(&kind.path()).is_some());
        let _ = std::fs::remove_dir_all(&folder);
    }
}
