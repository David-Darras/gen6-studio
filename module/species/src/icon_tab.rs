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

//! The icon card of the General tab: the small picture of a species or a form that the game shows in the boxes and the lists.
//!
//! The icons are the files of the archive 91: images of 40 × 30 pixels, with at most 256 colors of 15 bits and
//! one bit of transparency, compressed with LZ11. The file of a species, of a form and of a female is given by
//! `icons::ICON_FILES` and `icon_files`. Some forms share a file: a change shows for all of them.
//!
//! The user imports a PNG image of 40 × 30 pixels. The studio reduces its colors to the format of the game, and
//! writes the compressed file on the SD card as `pokemon/icon/<file>.bin`, with the layout of the romfs.

use crate::icon_files::{female_icons, form_icons};
#[cfg(test)]
use crate::icons::ICON_FILES;
use crate::icons::{files, ICON_ARCHIVE};
use crate::model_tab::ModelTab;
use sango_core::{lz, Clim, Dump, Garc, SdCard};
use sango_ui::pixel_editor::{Outcome as EditOutcome, PixelEditor};
use sango_ui::task::{Outcome, Progress};
use sango_ui::theme::color;
use sango_ui::{egui, widget, Session};
use std::collections::{HashMap, HashSet};

/// The size of an icon, in pixels.
const WIDTH: usize = 40;
const HEIGHT: usize = 30;

/// The side of the picture of a model that an icon is made from.
const MODEL_SIDE: usize = 480;

/// Makes an icon from a square picture (RGBA) of a model on a clear background: the model is cut out, made as large as the icon
/// allows, set at its bottom, and gets a dark line of one pixel around it. The pixels are fully there or fully clear.
fn icon_of(picture: &[u8], side: usize) -> Vec<u8> {
    let alpha = |x: usize, y: usize| picture[(y * side + x) * 4 + 3];
    let (mut left, mut top, mut right, mut bottom) = (side, side, 0, 0);
    for y in 0..side {
        for x in 0..side {
            if alpha(x, y) >= 128 {
                (left, top, right, bottom) = (left.min(x), top.min(y), right.max(x + 1), bottom.max(y + 1));
            }
        }
    }
    let mut icon = vec![0u8; WIDTH * HEIGHT * 4];
    if left >= right {
        return icon;
    }
    // One pixel stays free on each side for the line.
    let scale = ((WIDTH - 2) as f32 / (right - left) as f32).min((HEIGHT - 2) as f32 / (bottom - top) as f32);
    let size = |length: usize, most: usize| ((length as f32 * scale).round() as usize).clamp(1, most);
    let (width, height) = (size(right - left, WIDTH - 2), size(bottom - top, HEIGHT - 2));
    let (at_x, at_y) = ((WIDTH - width) / 2, HEIGHT - 1 - height);
    for y in 0..height {
        for x in 0..width {
            // The mean of the pixels of the picture that fall on this pixel. The colors count with their opacity.
            let span = |i: usize, count: usize, start: usize, end: usize| (start + i * (end - start) / count, start + ((i + 1) * (end - start)).div_ceil(count));
            let ((x0, x1), (y0, y1)) = (span(x, width, left, right), span(y, height, top, bottom));
            let (mut color, mut opacity) = ([0u32; 3], 0u32);
            for from_y in y0..y1 {
                for from_x in x0..x1 {
                    let a = u32::from(alpha(from_x, from_y));
                    opacity += a;
                    for (c, sum) in color.iter_mut().enumerate() {
                        *sum += u32::from(picture[(from_y * side + from_x) * 4 + c]) * a;
                    }
                }
            }
            if opacity >= 115 * ((x1 - x0) * (y1 - y0)) as u32 {
                let at = ((at_y + y) * WIDTH + at_x + x) * 4;
                for c in 0..3 {
                    icon[at + c] = (color[c] / opacity) as u8;
                }
                icon[at + 3] = 255;
            }
        }
    }
    // The line: each clear pixel that touches the model takes a dark shade of its neighbor.
    let body = icon.clone();
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let at = (y * WIDTH + x) * 4;
            if body[at + 3] != 0 {
                continue;
            }
            let near = [(x > 0).then(|| at - 4), (x + 1 < WIDTH).then(|| at + 4), (y > 0).then(|| at - WIDTH * 4), (y + 1 < HEIGHT).then(|| at + WIDTH * 4)];
            if let Some(from) = near.into_iter().flatten().find(|&from| body[from + 3] != 0) {
                for c in 0..3 {
                    icon[at + c] = body[from + c] / 4;
                }
                icon[at + 3] = 255;
            }
        }
    }
    icon
}

/// The file of the archive of the icons for a species, a form and a gender.
///
/// A form that has its own icon uses it for both genders. The other forms use the icon of the species: the
/// female icon for a female when the species has one, the male icon otherwise.
pub fn icon_file(species: usize, form: usize, female: bool) -> Option<usize> {
    if let Some((_, files)) = form_icons().iter().find(|(number, _)| *number as usize == species) {
        if let Some(&file) = files.get(form) {
            return Some(file as usize);
        }
    }
    if female {
        if let Some(&(_, file)) = female_icons().iter().find(|(number, _)| *number as usize == species) {
            return Some(file as usize);
        }
    }
    files().get(species).map(|&file| file as usize)
}

/// True for a form that a pack adds and that has no file in the game: its icon is its own. Without this, the card would write over
/// the icon of the first form.
pub fn added_form(species: usize, form: usize) -> bool {
    let in_game = form_icons().iter().any(|(number, files)| *number as usize == species && form < files.len());
    form > 0 && !in_game && crate::extras::pack_forms(species).iter().any(|f| usize::from(f.form) == form)
}

/// The place in the changes of the icon of an added form: its file has a number after the first save.
const ADDED: usize = 1 << 24;

/// Who owns an icon that goes in the pack of the user.
#[derive(Clone, Debug)]
enum Owner {
    /// A species of a pack, by its name.
    Species(String),
    /// A form that a pack adds.
    Form(sango_pack::Ref, u16),
}

/// True when the species has an icon of its own for the females.
pub fn has_female_icon(species: usize) -> bool {
    female_icons().iter().any(|(number, _)| *number as usize == species)
}

/// The place on the SD card of an icon file.
pub fn sd_path(file: usize) -> String {
    format!("species/icon/{file}.bin")
}

/// The species of a pack with this number (a species that the game does not have): its name and the file of its icon.
fn new_species(species: usize) -> Option<(String, usize)> {
    if species < files().len() {
        return None;
    }
    let record = crate::extras::pack_species(species)?;
    Some((record.name, usize::from(sango_pack::library::FIRST_PACK_ICON) + species - usize::from(sango_pack::table::FIRST_SPECIES)))
}

/// The icon of a species, a form and a gender: the file that a change goes to, the file that the game shows when this one has no icon
/// of its own, and the owner of the icon when it goes in the pack of the user. None when the table has no icon for the species.
fn target(species: usize, form: usize, female: bool) -> Option<(usize, usize, Option<Owner>)> {
    let own = new_species(species);
    let added = added_form(species, form);
    let species_file = own.as_ref().map(|(_, file)| *file).or_else(|| icon_file(species, if added { 0 } else { form }, female))?;
    let file = if added { ADDED + species * 1000 + form } else { species_file };
    let owner = match (added, own) {
        (true, own) => {
            let reference = own.map_or_else(|| sango_pack::Ref::Game(species as u16), |(name, _)| sango_pack::Ref::key(&name));
            Some(Owner::Form(reference, form as u16))
        }
        (false, own) => own.map(|(name, _)| Owner::Species(name)),
    };
    Some((file, species_file, owner))
}

/// Every icon, each file once: the first species, form and gender that use it.
fn all_icons() -> Vec<(usize, usize, bool)> {
    let mut seen = HashSet::new();
    let mut list = Vec::new();
    for species in sango_species_base::extras::species_ids() {
        let forms = form_icons().iter().find(|(number, _)| *number as usize == species).map_or(1, |(_, files)| files.len());
        let added = crate::extras::pack_forms(species).into_iter().map(|f| usize::from(f.form)).filter(|&form| added_form(species, form));
        for form in (0..forms).chain(added) {
            for female in [false, true] {
                if let Some((file, _, _)) = target(species, form, female) {
                    if seen.insert(file) {
                        list.push((species, form, female));
                    }
                }
            }
        }
    }
    list
}

/// The name of the picture of an icon in a folder: `icon_0025_0.png`, and `icon_0025_0_f.png` for the females.
fn picture_name(species: usize, form: usize, female: bool) -> String {
    format!("icon_{species:04}_{form}{}.png", if female { "_f" } else { "" })
}

/// The species, the form and the gender of the name of a picture of an export.
fn named(path: &std::path::Path) -> Option<(usize, usize, bool)> {
    if !path.extension()?.to_str()?.eq_ignore_ascii_case("png") {
        return None;
    }
    let rest = path.file_stem()?.to_str()?.strip_prefix("icon_")?;
    let (rest, female) = rest.strip_suffix("_f").map_or((rest, false), |rest| (rest, true));
    let (species, form) = rest.split_once('_')?;
    Some((species.parse().ok()?, form.parse().ok()?, female))
}

/// The state of the icon card.
#[derive(Default)]
pub struct IconTab {
    garc: Option<Garc>,
    /// The files that the user changed and did not save: the compressed bytes of each.
    pending: HashMap<usize, Vec<u8>>,
    /// The files that were read from the SD card, or written on it.
    from_card: HashSet<usize>,
    /// For a changed icon that is the one of a species of a pack or of an added form: its owner and the picture (PNG), which go in the
    /// pack of the user.
    pending_species: HashMap<usize, (Owner, Vec<u8>)>,
    /// Asks the user for a picture: None is the file window of the system (the tests give a file without it).
    pick: Option<fn() -> Option<std::path::PathBuf>>,
    /// True for the icon of the females, when the species has one.
    female: bool,
    /// What the picture shows: the file, and the compressed bytes that it was made from.
    shown: Option<(usize, Vec<u8>)>,
    texture: Option<egui::TextureHandle>,
    /// The textures that were forgotten: they live on a few frames, because a frame that is being drawn may still use them.
    retired: sango_ui::retired::Retired,
    /// What happened at the last click: true for a success.
    status: Option<(bool, String)>,
    /// The pixel editor, with the file and the owner of the icon that it edits.
    editor: Option<(PixelEditor, usize, Option<Owner>)>,
}

impl IconTab {
    /// Chooses the gender that the card shows: a form that belongs to a gender shows the assets of that gender.
    pub fn set_female(&mut self, female: bool) {
        self.female = female;
    }

    /// Opens the archive of a dump.
    pub fn open(&mut self, dump: &Dump) {
        self.garc = Garc::open(&dump.archive(ICON_ARCHIVE)).ok();
        self.pending.clear();
        self.pending_species.clear();
        self.from_card.clear();
        self.shown = None;
        if let Some(old) = self.texture.take() {
            self.retired.keep(old);
        }
    }

    /// The compressed file as the romfs has it.
    fn romfs(&self, file: usize) -> Option<Vec<u8>> {
        self.garc.as_ref()?.first_file(file).map(|bytes| bytes.to_vec())
    }

    /// The compressed file as the user sees it: the changes first, then the SD card, then the romfs.
    fn current(&mut self, sd: Option<&SdCard>, file: usize) -> Option<Vec<u8>> {
        if let Some(bytes) = self.pending.get(&file) {
            return Some(bytes.clone());
        }
        if let Some(bytes) = sd.and_then(|sd| sd.read(&sd_path(file))).filter(|bytes| decode(bytes).is_ok()) {
            self.from_card.insert(file);
            return Some(bytes);
        }
        self.romfs(file)
    }

    /// True when an icon changed and was not saved.
    pub fn changed(&self) -> bool {
        !self.pending.is_empty()
    }

    /// True when an icon that was read comes from the SD card.
    pub fn from_card(&self) -> bool {
        !self.from_card.is_empty()
    }

    /// Writes the icons that changed on the SD card, and tells the game. Returns the paths that were written.
    pub fn save(&mut self, sd: &SdCard) -> Result<Vec<String>, String> {
        let mut files: Vec<usize> = self.pending.keys().copied().collect();
        files.sort_unstable();
        let mut written = Vec::new();
        for file in files {
            let path = sd_path(file);
            let mut path = path;
            if let Some((owner, png)) = self.pending_species.get(&file) {
                let mut library = sango_pack::Library::open(sd)?;
                match owner {
                    Owner::Species(name) => {
                        library.set_species_icon(sd, name, Some(png.clone()))?;
                        library.save(sd)?;
                        library.write_species_icon(sd, name)?;
                    }
                    Owner::Form(species, form) => {
                        library.set_form_icon(sd, species, *form, Some(png.clone()))?;
                        library.save(sd)?;
                        library.write_form_icon(sd, species, *form)?;
                        let number = library.form_icon_file(species, *form).ok_or("The form has no icon file.")?;
                        path = sd_path(usize::from(number));
                    }
                }
                self.pending_species.remove(&file);
            } else {
                sd.write(&path, &self.pending[&file]).and_then(|_| sd.mark_changed(&path))?;
            }
            self.pending.remove(&file);
            self.from_card.insert(file);
            written.push(path);
        }
        Ok(written)
    }

    /// Forgets the changes that were not saved and what was read from the SD card: the next display reads the files again.
    pub fn reload(&mut self) {
        self.pending.clear();
        self.pending_species.clear();
        self.from_card.clear();
        self.shown = None;
        if let Some(old) = self.texture.take() {
            self.retired.keep(old);
        }
    }

    /// Gives an icon a new picture: 40 × 30 pixels of RGBA. Returns the compressed file.
    fn make_file(rgba: &[u8]) -> Result<Vec<u8>, String> {
        let image = Clim::from_rgba_icon(WIDTH, HEIGHT, rgba)?;
        Ok(lz::compress_lz11(&image.to_bytes()))
    }

    /// Reads a PNG file and makes it the icon of a file of the archive. `owner` is given when the icon goes in the pack of the user.
    fn import(&mut self, path: &std::path::Path, file: usize, owner: Option<&Owner>) -> Result<(), String> {
        let png = std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
        let image = image::open(path).map_err(|error| format!("{}: {error}", path.display()))?.to_rgba8();
        if image.width() as usize != WIDTH || image.height() as usize != HEIGHT {
            return Err(format!("The icon must have {WIDTH} × {HEIGHT} pixels. This image has {} × {}.", image.width(), image.height()));
        }
        self.put_icon(image.as_raw(), png, file, owner)
    }

    /// Makes the pixels (RGBA) the icon of a file of the archive. `png` is the same picture as a PNG file, for the pack of the user.
    fn put_icon(&mut self, rgba: &[u8], png: Vec<u8>, file: usize, owner: Option<&Owner>) -> Result<(), String> {
        let bytes = Self::make_file(rgba)?;
        self.pending.insert(file, bytes);
        if let Some(owner) = owner {
            self.pending_species.insert(file, (owner.clone(), png));
        }
        Ok(())
    }

    /// The icon that the pixel editor made.
    fn use_edited(&mut self, rgba: &[u8], file: usize, owner: Option<&Owner>) -> Result<(), String> {
        let mut png = Vec::new();
        let image = image::RgbaImage::from_raw(WIDTH as u32, HEIGHT as u32, rgba.to_vec()).ok_or("The picture has the wrong size.")?;
        image.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).map_err(|error| error.to_string())?;
        self.put_icon(rgba, png, file, owner)
    }

    /// Writes every icon as a PNG file in a folder of the computer.
    pub fn export_all(dump: &Dump, sd: Option<&SdCard>, folder: &std::path::Path, progress: &Progress) -> Outcome {
        let mut icons = IconTab::default();
        icons.open(dump);
        let list = all_icons();
        progress.set_total(list.len());
        let mut written = 0;
        for (species, form, female) in list {
            let Some((file, _, _)) = target(species, form, female) else { continue };
            // A form that a pack adds and that has no icon of its own shows the one of its species: it has no file.
            let bytes = if added_form(species, form) {
                sango_species_base::mapped_icon(species, form).and_then(|shown| sd.and_then(|sd| sd.read(&sd_path(shown))))
            } else {
                icons.current(sd, file)
            };
            if let Some(rgba) = bytes.as_deref().and_then(|bytes| decode(bytes).ok()) {
                let path = folder.join(picture_name(species, form, female));
                image::save_buffer(&path, &rgba, WIDTH as u32, HEIGHT as u32, image::ColorType::Rgba8).map_err(|e| format!("{}: {e}", path.display()))?;
                written += 1;
            }
            if !progress.step() {
                break;
            }
        }
        Ok(format!("{written} icons written."))
    }

    /// Gives their new icon to the species that the pictures of a folder name, and writes the icons on the SD card. A picture that
    /// looks like the icon of now changes nothing: an export can come back as it is.
    pub fn import_all(dump: &Dump, sd: &SdCard, folder: &std::path::Path, progress: &Progress) -> Outcome {
        let mut icons = IconTab::default();
        icons.open(dump);
        let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))?.flatten().map(|entry| entry.path()).filter(|path| named(path).is_some()).collect();
        files.sort();
        progress.set_total(files.len());
        let (mut changed, mut problems) = (0, Vec::new());
        for path in &files {
            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let done = (|| -> Result<bool, String> {
                let (species, form, female) = named(path).ok_or("a wrong name")?;
                let (file, species_file, owner) = target(species, form, female).filter(|_| sango_species_base::extras::is_species(species)).ok_or("there is no such species")?;
                let now = if added_form(species, form) {
                    let shown = sango_species_base::mapped_icon(species, form).unwrap_or(species_file);
                    sd.read(&sd_path(shown)).or_else(|| icons.romfs(shown))
                } else {
                    icons.current(Some(sd), file)
                };
                // The same picture as the one of now: nothing changes.
                let picture = image::open(path).map_err(|error| error.to_string())?.to_rgba8();
                if now.and_then(|now| decode(&now).ok()).is_some_and(|now| now == *picture.as_raw()) {
                    return Ok(false);
                }
                icons.import(path, file, owner.as_ref())?;
                Ok(true)
            })();
            match done {
                Ok(true) => changed += 1,
                Ok(false) => {}
                Err(message) => problems.push(format!("{name}: {message}")),
            }
            if !progress.step() {
                break;
            }
        }
        icons.save(sd)?;
        match problems.first() {
            None => Ok(format!("{changed} icons changed.")),
            Some(first) => Err(format!("{changed} icons changed. {} picture(s) were not taken, the first one: {first}", problems.len())),
        }
    }

    /// Makes the icon of a file from the model of a species.
    fn from_model(&mut self, models: &ModelTab, species: usize, form: usize, file: usize, owner: Option<&Owner>) -> Result<(), String> {
        let picture = models.picture_of(species, form, self.female, false, false, MODEL_SIDE)?;
        self.use_edited(&icon_of(&picture, MODEL_SIDE), file, owner)
    }

    /// Draws the tab.
    pub fn ui(&mut self, ui: &mut egui::Ui, session: &Session, models: &ModelTab, species: usize, form: usize) {
        self.retired.tick(ui.ctx());
        let sd = session.sd.as_ref();
        // The pixel editor takes the keys first.
        if let Some((mut editor, file, owner)) = self.editor.take() {
            match editor.show(ui.ctx()) {
                EditOutcome::Open => self.editor = Some((editor, file, owner)),
                EditOutcome::Cancel => {}
                EditOutcome::Apply(pixels) => {
                    self.status = self.use_edited(&pixels, file, owner.as_ref()).err().map(|message| (false, message));
                }
            }
        }
        if !has_female_icon(species) {
            self.female = false;
        }
        let added = added_form(species, form);
        let Some((file, species_file, owner)) = target(species, form, self.female) else {
            ui.label(widget::hint("This species has no icon in the table."));
            return;
        };
        let bytes = if added {
            // The icon of the form, else the one of the species, which the form shows until it has its own.
            let mapped = sango_species_base::mapped_icon(species, form);
            if mapped.is_some() {
                self.from_card.insert(file);
            }
            match self.pending.get(&file) {
                Some(bytes) => Some(bytes.clone()),
                None => {
                    let shown = mapped.unwrap_or(species_file);
                    sd.and_then(|sd| sd.read(&sd_path(shown))).filter(|bytes| decode(bytes).is_ok()).or_else(|| self.romfs(shown))
                }
            }
        } else {
            self.current(sd, file)
        };
        // The picture is made again when the file or its bytes change.
        let same = matches!((&self.shown, &bytes), (Some((shown_file, shown_bytes)), Some(now)) if *shown_file == file && shown_bytes == now);
        if !same || self.texture.is_none() {
            if let Some(old) = self.texture.take() {
                self.retired.keep(old);
            }
            self.texture = bytes.as_deref().and_then(|bytes| decode(bytes).ok()).map(|rgba| sango_ui::textures::load(ui.ctx(), "species_icon_editor", egui::ColorImage::from_rgba_unmultiplied([WIDTH, HEIGHT], &rgba), sango_species_base::icon_filter(&rgba)));
            self.shown = bytes.clone().map(|bytes| (file, bytes));
        }
        widget::card(ui, |ui| {
            let row = ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(widget::title("Icon"));
                        if self.pending.contains_key(&file) {
                            widget::badge(ui, "Not saved", color::amber());
                        } else if self.from_card.contains(&file) {
                            widget::badge(ui, "From the SD card", color::TEAL);
                        }
                    });
                    if has_female_icon(species) {
                        ui.horizontal(|ui| {
                            ui.label(widget::hint("Icon of the"));
                            if ui.selectable_label(!self.female, "Males").clicked() {
                                self.female = false;
                            }
                            if ui.selectable_label(self.female, "Females").clicked() {
                                self.female = true;
                            }
                        });
                    }
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        if widget::button(ui, "Export") {
                            self.status = Some(self.export(file, bytes.as_deref()));
                        }
                        if widget::button(ui, "Import") {
                            let path = match self.pick {
                                Some(pick) => pick(),
                                None => sango_ui::dialog::FileDialog::new().add_filter("PNG image", &["png"]).pick_file(),
                            };
                            if let Some(path) = path {
                                self.status = self.import(&path, file, owner.as_ref()).err().map(|message| (false, message));
                            }
                        }
                        let (_, edit) = widget::button_response(ui, "Edit", None);
                        if edit && self.editor.is_none() {
                            if let Some(rgba) = bytes.as_deref().and_then(|bytes| decode(bytes).ok()) {
                                self.editor = Some((PixelEditor::new("Edit the icon", WIDTH, HEIGHT, &rgba), file, owner.clone()));
                            } else {
                                self.editor = Some((PixelEditor::new("Edit the icon", WIDTH, HEIGHT, &vec![0u8; WIDTH * HEIGHT * 4]), file, owner.clone()));
                            }
                        }
                        let has_change = self.pending.contains_key(&file) || self.from_card.contains(&file);
                        ui.add_enabled_ui(has_change, |ui| {
                            if widget::button(ui, "Reset") {
                                self.status = Some(match &owner {
                                    Some(owner) => self.reset_owned(file, owner, sd),
                                    None => self.reset(file, sd),
                                });
                            }
                        });
                        if widget::button(ui, "From the model") {
                            self.status = self.from_model(models, species, form, file, owner.as_ref()).err().map(|message| (false, message));
                        }
                    });
                });
                ui.add_space(12.0);
                let (rect, _) = ui.allocate_exact_size(egui::vec2(96.0, 96.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, egui::Rounding::same(10.0), color::surface_strong());
                if let Some(texture) = &self.texture {
                    let full = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                    let image = egui::Rect::from_center_size(rect.center(), egui::vec2(WIDTH as f32 * 2.0, HEIGHT as f32 * 2.0));
                    ui.painter().image(texture.id(), image, full, egui::Color32::WHITE);
                }
            });
            ui.set_max_width(row.response.rect.width());
            if owner.is_some() {
                ui.add_space(6.0);
                if self.texture.is_none() {
                    ui.label(widget::hint("No icon yet: the game shows the icon of an unknown Pokémon."));
                }
                ui.label(widget::hint(&format!("PNG, {WIDTH} × {HEIGHT} pixels")));
            }
            if let Some((ok, message)) = &self.status {
                ui.add_space(6.0);
                ui.label(egui::RichText::new(message).color(if *ok { color::GREEN } else { color::ROSE }).size(13.5));
            }
        });
    }

    /// Puts the icon of the game back: forgets the change and removes the file of the SD card.
    fn reset(&mut self, file: usize, sd: Option<&SdCard>) -> (bool, String) {
        self.pending.remove(&file);
        self.from_card.remove(&file);
        self.shown = None;
        if let Some(sd) = sd {
            let path = sd_path(file);
            match sd.remove(&path) {
                Ok(true) => {
                    if let Err(message) = sd.mark_changed(&path) {
                        return (false, message);
                    }
                }
                Ok(false) => {}
                Err(message) => return (false, message),
            }
        }
        (true, "The icon of the game is back.".to_string())
    }

    /// Takes the icon of the user away from a species of a pack or from an added form: it shows the icon of a pack again, when a pack
    /// has one.
    fn reset_owned(&mut self, file: usize, owner: &Owner, sd: Option<&SdCard>) -> (bool, String) {
        self.pending.remove(&file);
        self.pending_species.remove(&file);
        self.from_card.remove(&file);
        self.shown = None;
        let Some(sd) = sd else { return (true, "The change is dropped.".to_string()) };
        let result = sango_pack::Library::open(sd).and_then(|mut library| match owner {
            Owner::Species(name) => {
                library.set_species_icon(sd, name, None)?;
                library.save(sd)?;
                library.write_species_icon(sd, name)?;
                Ok(file)
            }
            Owner::Form(species, form) => {
                library.set_form_icon(sd, species, *form, None)?;
                library.save(sd)?;
                library.write_form_icon(sd, species, *form)?;
                library.form_icon_file(species, *form).map(usize::from).ok_or_else(|| "The form has no icon file.".to_string())
            }
        });
        match result {
            Ok(written) if sd.read(&sd_path(written)).is_some() => (true, "The icon of the pack is back.".to_string()),
            Ok(_) => (true, "Its own icon is gone.".to_string()),
            Err(message) => (false, message),
        }
    }

    /// Writes the icon as a PNG file that the user chooses.
    fn export(&self, file: usize, bytes: Option<&[u8]>) -> (bool, String) {
        let Some(rgba) = bytes.and_then(|bytes| decode(bytes).ok()) else { return (false, "The icon cannot be read.".into()) };
        let Some(path) = sango_ui::dialog::FileDialog::new().add_filter("PNG image", &["png"]).set_file_name(format!("icon_{file}.png")).save_file() else { return (true, String::new()) };
        match image::save_buffer(&path, &rgba, WIDTH as u32, HEIGHT as u32, image::ColorType::Rgba8) {
            Ok(()) => (true, format!("Exported to {}.", path.display())),
            Err(error) => (false, format!("{}: {error}", path.display())),
        }
    }
}

/// The RGBA pixels of a compressed icon file.
fn decode(bytes: &[u8]) -> Result<Vec<u8>, String> {
    sango_core::clim::decode_sized(bytes, WIDTH, HEIGHT)
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn each_form_and_gender_has_its_file() {
        // The first male icon of the species comes from the table of the plugin.
        assert_eq!(icon_file(1, 0, false), Some(ICON_FILES[1] as usize));
        assert_eq!(icon_file(1, 0, true), Some(ICON_FILES[1] as usize));
        // Venusaur has an icon for the Mega Evolution, and a form that does not exist gives the first icon.
        let venusaur = icon_file(3, 0, false).unwrap();
        let mega = icon_file(3, 1, false).unwrap();
        assert_ne!(venusaur, mega);
        assert_eq!(icon_file(3, 9, false), Some(venusaur));
        // Four species have an icon for the females: Unfezant, Frillish, Jellicent, Pyroar.
        for species in [521, 592, 593, 668] {
            assert!(has_female_icon(species));
            assert_ne!(icon_file(species, 0, true), icon_file(species, 0, false), "species {species}");
        }
        assert!(!has_female_icon(1));
        assert_eq!(icon_file(0, 0, false), Some(ICON_FILES[0] as usize));
        assert_eq!(icon_file(9999, 0, false), None);
        assert_eq!(sd_path(7), "species/icon/7.bin");
    }

    #[test]
    fn a_picture_becomes_a_file_and_comes_back() {
        let mut rgba = vec![0u8; WIDTH * HEIGHT * 4];
        for pixel in rgba.chunks_exact_mut(4).take(100) {
            pixel.copy_from_slice(&[0, 255, 0, 255]);
        }
        let file = IconTab::make_file(&rgba).unwrap();
        assert!(lz::is_compressed(&file));
        assert_eq!(decode(&file).unwrap(), rgba);
        assert!(IconTab::make_file(&rgba[..40]).is_err());
        assert!(decode(&[1, 2, 3]).is_err());
    }

    /// Draws a card in a new window (the focus is on its first button), then presses the keys one after the other.
    fn press(keys: &[egui::Key], mut card: impl FnMut(&mut egui::Ui)) {
        let ctx = egui::Context::default();
        for key in [None, None].into_iter().chain(keys.iter().flat_map(|&key| [Some(key), None])) {
            let mut input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0))), ..Default::default() };
            input.events.extend(key.map(|key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }));
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    widget::set_page_focus(ctx, true);
                    widget::update_navigation(ui);
                    card(ui);
                });
            });
        }
    }

    fn test_folder() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("sango_new_icon_{}", std::process::id()))
    }

    /// The file that the keys-only test imports, in place of the file window.
    fn pick_picture() -> Option<std::path::PathBuf> {
        Some(test_folder().join("icon.png"))
    }

    fn form_test_folder() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("sango_form_icon_{}", std::process::id()))
    }

    fn pick_form_picture() -> Option<std::path::PathBuf> {
        Some(form_test_folder().join("icon.png"))
    }

    /// A new form of a species of the game gets an icon of its own: the icon of the first form stays. With the keys only.
    #[test]
    fn a_new_form_gets_its_own_icon() {
        std::fs::create_dir_all(form_test_folder().join("sd")).unwrap();
        let sd = SdCard::open(form_test_folder().join("sd").to_str().unwrap()).unwrap();
        let session = Session { sd: Some(SdCard::open(form_test_folder().join("sd").to_str().unwrap()).unwrap()), ..Session::default() };
        let mut library = sango_pack::Library::default();
        library.add_form(&sd, sango_pack::Ref::Game(25), 8, "Test", &[1u8; sango_pack::pack::DATA_SIZE], sango_pack::table::MegaCondition::Never).unwrap();
        library.save(&sd).unwrap();
        let _table = crate::extras::set_for_test(library.table().unwrap());
        assert!(added_form(25, 8) && !added_form(25, 0) && !added_form(3, 1), "Venusaur keeps the file of the game for its Mega Evolution");
        let mut picture = image::RgbaImage::new(WIDTH as u32, HEIGHT as u32);
        for pixel in picture.pixels_mut().take(200) {
            *pixel = image::Rgba([0, 255, 0, 255]);
        }
        picture.save(pick_form_picture().unwrap()).unwrap();

        use egui::Key::{ArrowDown, Enter};
        let mut tab = IconTab { pick: Some(pick_form_picture), ..IconTab::default() };
        press(&[ArrowDown, Enter], |ui| tab.ui(ui, &session, &ModelTab::default(), 25, 8));
        assert!(tab.changed(), "{:?}", tab.status);
        let own = sd_path(usize::from(sango_pack::library::FIRST_FORM_ICON));
        assert_eq!(tab.save(&sd).unwrap(), [own.clone()]);
        assert_eq!(decode(&sd.read(&own).unwrap()).unwrap()[..4], [0, 255, 0, 255]);
        assert!(sd.read(&sd_path(icon_file(25, 0, false).unwrap())).is_none(), "the icon of the first form is not written");
        // The table of the icons gives the form its file.
        let map = sd.read(sango_pack::library::ICON_MAP_PATH).unwrap();
        assert_eq!(map, [b"SICM".as_slice(), &1u32.to_le_bytes(), &25u16.to_le_bytes(), &8u16.to_le_bytes(), &7000u16.to_le_bytes()].concat());
        // Reset: the button under Edit.
        press(&[ArrowDown, ArrowDown, ArrowDown, Enter], |ui| tab.ui(ui, &session, &ModelTab::default(), 25, 8));
        assert!(sd.read(&own).is_none(), "{:?}", tab.status);
        let _ = std::fs::remove_dir_all(form_test_folder());
    }

    /// A species made from nothing gets an icon and loses it, with the keys only. The files are the ones that the plugin reads.
    #[test]
    fn a_new_species_gets_an_icon_with_the_keys() {
        std::fs::create_dir_all(test_folder().join("sd")).unwrap();
        let sd = SdCard::open(test_folder().join("sd").to_str().unwrap()).unwrap();
        let session = Session { sd: Some(SdCard::open(test_folder().join("sd").to_str().unwrap()).unwrap()), ..Session::default() };
        let mut library = sango_pack::Library::default();
        library.add_species(&sd, "Gecqua", &[1u8; sango_pack::pack::DATA_SIZE], 52).unwrap();
        library.save(&sd).unwrap();
        let _table = crate::extras::set_for_test(library.table().unwrap());
        let mut picture = image::RgbaImage::new(WIDTH as u32, HEIGHT as u32);
        for pixel in picture.pixels_mut().take(200) {
            *pixel = image::Rgba([255, 0, 0, 255]);
        }
        picture.save(pick_picture().unwrap()).unwrap();

        use egui::Key::{ArrowDown, Enter};
        let mut tab = IconTab { pick: Some(pick_picture), ..IconTab::default() };
        // Import: the button under Export.
        press(&[ArrowDown, Enter], |ui| tab.ui(ui, &session, &ModelTab::default(), 724, 0));
        assert!(tab.changed(), "{:?}", tab.status);
        assert_eq!(tab.save(&sd).unwrap(), [sd_path(5000)]);
        let written = sd.read(&sd_path(5000)).unwrap();
        assert!(lz::is_compressed(&written), "compressed, as the files of the game");
        assert_eq!(decode(&written).unwrap()[..4], [255, 0, 0, 255]);
        // The table of the icons gives the species 724 its file, and the list of the files has it.
        let map = sd.read(sango_pack::library::ICON_MAP_PATH).unwrap();
        assert_eq!(map, [b"SICM".as_slice(), &1u32.to_le_bytes(), &724u16.to_le_bytes(), &0u16.to_le_bytes(), &5000u16.to_le_bytes()].concat());
        let list = sd.read("species/icon/index.bin").unwrap();
        assert_eq!(u32::from_le_bytes(list[4..8].try_into().unwrap()), 5000);
        // The icon is in the pack of the user: writing the icons of the packs keeps it.
        sango_pack::Library::open(&sd).unwrap().write_icons(&sd).unwrap();
        assert_eq!(sd.read(&sd_path(5000)), Some(written));

        // Reset: the button under Edit.
        press(&[ArrowDown, ArrowDown, ArrowDown, Enter], |ui| tab.ui(ui, &session, &ModelTab::default(), 724, 0));
        assert!(sd.read(&sd_path(5000)).is_none(), "{:?}", tab.status);
        assert_eq!(sd.read(sango_pack::library::ICON_MAP_PATH).unwrap().len(), 8, "no icon in the table");
        let _ = std::fs::remove_dir_all(test_folder());
    }

    /// The button Edit opens the pixel editor, and the keys alone draw a pixel and keep the picture.
    #[test]
    fn the_pixel_editor_changes_an_icon_with_the_keys() {
        let folder = std::env::temp_dir().join(format!("sango_edit_icon_{}", std::process::id()));
        std::fs::create_dir_all(folder.join("sd")).unwrap();
        let sd = SdCard::open(folder.join("sd").to_str().unwrap()).unwrap();
        let session = Session { sd: Some(SdCard::open(folder.join("sd").to_str().unwrap()).unwrap()), ..Session::default() };
        let mut library = sango_pack::Library::default();
        library.add_species(&sd, "Gecqua", &[1u8; sango_pack::pack::DATA_SIZE], 52).unwrap();
        library.save(&sd).unwrap();
        let _table = crate::extras::set_for_test(library.table().unwrap());
        use egui::Key::{ArrowDown, ArrowRight, Enter, Space};
        let mut tab = IconTab::default();
        // Edit: the third button (Export, Import, Edit). Then: a pixel, one to the right, a pixel, keep the picture.
        press(&[ArrowDown, ArrowDown, Enter, Space, ArrowRight, Space, Enter], |ui| tab.ui(ui, &session, &ModelTab::default(), 724, 0));
        assert!(tab.changed(), "{:?}", tab.status);
        assert!(tab.editor.is_none(), "the editor is closed");
        assert_eq!(tab.save(&sd).unwrap(), [sd_path(5000)]);
        let icon = decode(&sd.read(&sd_path(5000)).unwrap()).unwrap();
        assert_eq!((icon[..4].to_vec(), icon[4..8].to_vec(), icon[8..12].to_vec()), (vec![255, 0, 0, 255], vec![255, 0, 0, 255], vec![0, 0, 0, 0]));
        let _ = std::fs::remove_dir_all(folder);
    }

    /// With the dump of the game: the icons of the forms and of the females of the tables are files of the
    /// archive that decode to 40 × 30 pixels, an icon is imported from a PNG, saved on the SD card and read again.
    #[test]
    fn the_icons_of_the_forms_are_in_the_dump_and_an_icon_is_changed() {
        let Ok(root) = std::env::var("SANGO_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        let mut tab = IconTab::default();
        tab.open(&dump);
        for (species, files) in form_icons().iter().copied() {
            for &file in files {
                let bytes = tab.romfs(file as usize).unwrap_or_else(|| panic!("species {species}: no file {file}"));
                decode(&bytes).unwrap_or_else(|e| panic!("species {species} file {file}: {e}"));
            }
        }
        for (species, file) in female_icons().iter().copied() {
            decode(&tab.romfs(file as usize).unwrap()).unwrap_or_else(|e| panic!("species {species}: {e}"));
        }

        let folder = std::env::temp_dir().join(format!("sango_icon_test_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open(folder.to_str().unwrap()).unwrap();
        let session = Session { dump: Some(Dump::open(&root).unwrap()), sd: Some(SdCard::open(folder.to_str().unwrap()).unwrap()), ..Session::default() };
        // A PNG of the right size is the new icon of the Bulbasaur file; one of the wrong size is refused.
        let png = folder.join("new.png");
        let mut picture = image::RgbaImage::new(WIDTH as u32, HEIGHT as u32);
        for pixel in picture.pixels_mut().take(200) {
            *pixel = image::Rgba([255, 0, 0, 255]);
        }
        picture.save(&png).unwrap();
        let file = icon_file(1, 0, false).unwrap();
        tab.import(&png, file, None).unwrap();
        assert!(tab.changed());
        let wrong = folder.join("wrong.png");
        image::RgbaImage::new(10, 10).save(&wrong).unwrap();
        assert!(tab.import(&wrong, file, None).unwrap_err().contains("40 × 30"));

        // The tab draws, for a species with a female icon too.
        let ctx = egui::Context::default();
        for (species, form) in [(1, 0), (3, 1), (668, 0)] {
            let mut input = egui::RawInput::default();
            input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 1000.0)));
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| tab.ui(ui, &session, &ModelTab::default(), species, form));
            });
        }
        assert!(tab.texture.is_some());

        // Save writes the file, and a new tab reads it from the SD card.
        assert_eq!(tab.save(&sd).unwrap(), [sd_path(file)]);
        assert!(!tab.changed());
        let mut again = IconTab::default();
        again.open(&dump);
        let read = again.current(Some(&sd), file).unwrap();
        assert_eq!(decode(&read).unwrap()[..4], [248 + 7, 0, 0, 255]);
        assert!(again.from_card());

        // Reload forgets the read files.
        again.reload();
        assert!(!again.from_card() && !again.changed());
        let _ = std::fs::remove_dir_all(&folder);
    }
}
