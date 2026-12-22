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

//! The Effect page: the particle effects of the battles (the archive 31).
//!
//! An effect has layers. A layer is an emitter (how many particles, when, in which shape) with the set of particles that it makes (their
//! color, their transparency, their size, their life). The page edits these numbers in place; a file that the user changes goes on the SD card
//! (`effect/<number>.bin`, compressed as in the archive) and the plugin reads it instead of the file of the game. See `effect_file.rs`.

mod effect_file;
mod preview;

/// What the viewer of the choreographies needs to draw the effects of the game in a battle.
pub use effect_file::describe::Part;
pub use effect_file::Effect;
pub use preview::{length, looks, mix, seen, turned_axes, Look, Placed, Seen, View};

use effect_file::{ColorCurve, FieldKind, FormKind, NumberCurve};
use gen6_core::{Dump, Garc, SdCard};
use gen6_ui::theme::color;
use gen6_ui::{egui, widget, Module, Session};

/// The archive of the particle effects.
const ARCHIVE: usize = 31;
/// The folder of the SD card.
const FOLDER: &str = "effect";

/// Where the effects of a page come from. The Effect page uses the archive of the particle effects; the Weather page uses two other places
/// that hold effects (the weather of the battles, the weather of the overworld).
#[derive(Clone, Debug)]
pub struct Source {
    pub title: &'static str,
    /// The number of the archive of the game.
    pub archive: usize,
    /// The folder of the SD card.
    pub folder: &'static str,
    /// The files that the page lists (the number and the name of each). `None`: every effect of the archive, and the new effects.
    pub files: Option<Vec<(usize, String)>>,
    /// The file is a pack with the effect in its first part (the weather of the overworld), not an effect alone.
    pub packed: bool,
    /// The files of the SD card are compressed, as the files of the archive.
    pub compressed: bool,
}

impl Source {
    /// The particle effects of the battles.
    pub fn effects() -> Source {
        Source { title: "Effect", archive: ARCHIVE, folder: FOLDER, files: None, packed: false, compressed: true }
    }
}

/// The start and the end of each part of a pack (`WE`, the number of parts, the offset of each part and the end).
pub fn pack_parts(pack: &[u8]) -> Option<Vec<(usize, usize)>> {
    if pack.get(..2)? != b"WE" {
        return None;
    }
    let count = u16::from_le_bytes([*pack.get(2)?, *pack.get(3)?]) as usize;
    let at = |n: usize| pack.get(4 + 4 * n..8 + 4 * n).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let offsets: Option<Vec<usize>> = (0..=count).map(at).collect();
    let offsets = offsets?;
    let parts: Vec<(usize, usize)> = offsets.windows(2).map(|w| (w[0], w[1])).collect();
    (count >= 1 && parts.iter().all(|&(a, b)| a < b && b <= pack.len())).then_some(parts)
}

/// The start and the end of the first part of a pack.
fn first_part(pack: &[u8]) -> Option<(usize, usize)> {
    pack_parts(pack)?.first().copied()
}

/// The pack with a new first part. The other parts stay as they are; the parts keep their places on a multiple of 128 bytes.
pub fn with_first_part(pack: &[u8], part: &[u8]) -> Option<Vec<u8>> {
    let (start, end) = first_part(pack)?;
    if part.len() == end - start {
        let mut bytes = pack.to_vec();
        bytes[start..end].copy_from_slice(part);
        return Some(bytes);
    }
    let count = u16::from_le_bytes([pack[2], pack[3]]) as usize;
    let mut offsets: Vec<usize> = (0..=count).map(|n| u32::from_le_bytes(pack[4 + 4 * n..8 + 4 * n].try_into().unwrap()) as usize).collect();
    let padded = part.len().div_ceil(128) * 128;
    let moved = padded as isize - (end - start) as isize;
    let mut bytes = pack[..start].to_vec();
    bytes.extend_from_slice(part);
    bytes.resize(start + padded, 0);
    bytes.extend_from_slice(&pack[end..]);
    for offset in offsets.iter_mut().skip(1) {
        *offset = (*offset as isize + moved) as usize;
    }
    for (n, offset) in offsets.iter().enumerate() {
        bytes[4 + 4 * n..8 + 4 * n].copy_from_slice(&(*offset as u32).to_le_bytes());
    }
    Some(bytes)
}

/// The page.
pub struct EffectPage {
    source: Source,
    /// The whole file that is open (the pack, for a source with packs).
    container: Vec<u8>,
    /// True when a part of the pack other than the effect changed (a picture of a 3D part).
    container_changed: bool,
    /// The list that a page with a limited source shows before the buttons: the names and the place of the chosen one (from 1).
    picker: Option<(Vec<String>, usize)>,
    /// The window of the button Reset.
    reset_open: bool,
    /// The file that the user chose while the open effect had changes that were not saved: the window asks first.
    pending_file: Option<usize>,
    garc: Option<Garc>,
    root: Option<std::path::PathBuf>,
    error: Option<String>,
    /// The name of each file (the menu counts from 1: the name at the place n is the one of the file n).
    names: Vec<String>,
    /// The new effects of the studio (the files after the ones of the game): the number of the file and its name.
    extra: Vec<(usize, String)>,
    extra_for: Option<u64>,
    /// The window of the button New, when it is open: the effect that the new one starts from (0 is not chosen).
    new_window: Option<usize>,
    /// The name that the user is typing for the open new effect, and the file that it is for.
    new_name: String,
    new_name_for: Option<usize>,
    file: usize,
    effect: Option<Effect>,
    baseline: Vec<u8>,
    layer: usize,
    status: Option<(bool, String)>,
    /// The pictures of the open effect, as textures.
    textures: Vec<Option<egui::TextureHandle>>,
    retired: gen6_ui::retired::Retired,
    /// The preview of the open effect.
    view: PreviewState,
    /// The places in front of the camera that the choreographies give to the effects.
    places: std::collections::HashMap<i32, Vec<gen6_choreography::ScreenPlacement>>,
    /// Undo and redo of the open effect.
    history: gen6_ui::history::History<Option<Effect>>,
}

impl Default for EffectPage {
    fn default() -> Self {
        Self::with_source(Source::effects())
    }
}

impl EffectPage {
    /// A page for the effects of a source.
    pub fn with_source(source: Source) -> Self {
        let first = source.files.as_ref().and_then(|files| files.first().map(|(file, _)| *file)).unwrap_or(723);
        let mut page = EffectPage::blank();
        page.source = source;
        page.file = first;
        page
    }

    fn blank() -> Self {
        EffectPage { source: Source::effects(), container: Vec::new(), container_changed: false, picker: None, reset_open: false, garc: None, root: None, error: None, names: Vec::new(), extra: Vec::new(), extra_for: None, new_window: None, new_name: String::new(), new_name_for: None, file: 723, effect: None, baseline: Vec::new(), layer: 0, status: None, textures: Vec::new(), retired: Default::default(), view: PreviewState::default(), places: Default::default(), pending_file: None, history: Default::default() }
    }
}

/// The state of the preview: the frame, the point of view, and the picture.
struct PreviewState {
    frame: f32,
    playing: bool,
    repeat: bool,
    camera: preview::Camera,
    last_tick: Option<std::time::Instant>,
    texture: Option<egui::TextureHandle>,
    /// What the picture shows: the file, the frame, the point of view, the place on the top screen and the bytes of the
    /// effect (a change of one of them draws it again).
    shown: Option<Shown>,
    pictures: std::sync::Arc<Vec<preview::Look>>,
    extent: f32,
    /// The effect that the pictures are drawn from: its file and bytes, and a copy that the drawing thread uses.
    source: Option<(usize, Vec<u8>, std::sync::Arc<Effect>)>,
    /// The number of the effect that is shown: it grows each time the effect changes.
    version: u64,
    /// The thread that draws the pictures: the page never waits for a drawing.
    worker: Option<Worker>,
    /// True to draw the exact picture on the processor (slower); else the graphics card draws the particles.
    exact: bool,
    /// The pictures of the sets of the effect for the graphics card, with the number of the effect that they are made from.
    gpu: Option<(u64, Vec<egui::TextureHandle>)>,
    /// The view that the user chose: `SCREEN` or `FREE`.
    mode: usize,
    /// The place on the top screen that the user chose, among the ones of the effect.
    place: usize,
    /// The file whose view was chosen: a new file starts with the view that suits it.
    viewed: Option<usize>,
    /// The side of the picture of the free view while the effect plays: it follows the time that a picture takes, so the page stays smooth.
    /// A picture that stops gets the whole side.
    side: usize,
}

/// What a picture of the preview shows.
#[derive(Clone, PartialEq)]
struct Shown {
    side: usize,
    file: usize,
    frame: f32,
    camera: preview::Camera,
    place: Option<preview::Place>,
    version: u64,
}

/// What the drawing thread is asked, and what it answers.
struct Request {
    effect: std::sync::Arc<Effect>,
    looks: std::sync::Arc<Vec<preview::Look>>,
    extent: f32,
    shown: Shown,
}

struct Answer {
    pixels: Vec<u8>,
    width: usize,
    height: usize,
    shown: Shown,
    seconds: f32,
}

/// The drawing thread of the preview. It draws the last picture that was asked and gives it back; the pictures that were asked
/// and not started when a newer one came are skipped.
struct Worker {
    send: std::sync::mpsc::Sender<Request>,
    receive: std::sync::mpsc::Receiver<Answer>,
    busy: bool,
}

impl Worker {
    fn start() -> Worker {
        let (send, requests) = std::sync::mpsc::channel::<Request>();
        let (answers, receive) = std::sync::mpsc::channel::<Answer>();
        std::thread::spawn(move || {
            while let Ok(mut request) = requests.recv() {
                while let Ok(newer) = requests.try_recv() {
                    request = newer;
                }
                let started = std::time::Instant::now();
                let Request { effect, looks, extent, shown } = request;
                let (pixels, width, height) = match &shown.place {
                    Some(place) => preview::render_screen(&effect, &looks, shown.frame, place, shown.camera.zoom, SCREEN_SIZE.0, SCREEN_SIZE.1),
                    None => (preview::render(&effect, &looks, shown.frame, shown.camera, extent, shown.side), shown.side, shown.side),
                };
                if answers.send(Answer { pixels, width, height, shown, seconds: started.elapsed().as_secs_f32() }).is_err() {
                    break;
                }
            }
        });
        Worker { send, receive, busy: false }
    }
}

impl Default for PreviewState {
    fn default() -> Self {
        PreviewState { frame: 0.0, playing: true, repeat: true, camera: preview::Camera::default(), last_tick: None, texture: None, shown: None, pictures: Default::default(), extent: 10.0, source: None, version: 0, worker: None, exact: false, gpu: None, mode: FREE, place: 0, viewed: None, side: PREVIEW_SIDE }
    }
}

/// The side of the picture of the free view, in pixels.
const PREVIEW_SIDE: usize = 380;
/// The least side of the picture of the free view while the effect plays.
const MIN_SIDE: usize = 120;
/// The top screen of the console, in pixels, and the size of its picture on the page.
const SCREEN_SIZE: (usize, usize) = (400, 240);
const SCREEN_SHOWN: (f32, f32) = (600.0, 360.0);
/// The two views, in the order of their tabs.
/// From this width of the page, the preview is at the left of the settings.
const TWO_COLUMNS: f32 = 780.0;
const SCREEN: usize = 0;
const FREE: usize = 1;
/// The frames each second.
const FRAMES_PER_SECOND: f32 = 30.0;

#[cfg(test)]
fn path(file: usize) -> String {
    format!("{FOLDER}/{file}.bin")
}

/// The bytes of a file of the SD card, decompressed when they are compressed.
fn plain(bytes: Vec<u8>) -> Vec<u8> {
    if gen6_core::lz::is_compressed(&bytes) { gen6_core::lz::decompress(&bytes).unwrap_or_default() } else { bytes }
}

/// A white box with an outline, like the number boxes of the other pages: the user sees that it can be edited.
fn field<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.weak_bg_fill = color::bg();
        widgets.inactive.bg_fill = color::bg();
        widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, color::field_border());
        widgets.hovered.weak_bg_fill = color::bg();
        widgets.hovered.bg_fill = color::bg();
        add(ui)
    })
    .inner
}

/// A number box with a tip and the limits of the value.
fn number(ui: &mut egui::Ui, value: &mut f32, speed: f64, min: f64, max: f64) -> bool {
    field(ui, |ui| ui.add(egui::DragValue::new(value).speed(speed).range(min..=max).clamp_existing_to_range(false)).on_hover_text("Click to type a number, or drag to change it.").changed())
}

fn rgb(value: [f32; 3]) -> egui::Color32 {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    egui::Color32::from_rgb(byte(value[0]), byte(value[1]), byte(value[2]))
}

/// The color of a curve at a moment of the life (0 to 1).
fn color_at(curve: &ColorCurve, at: f32) -> [f32; 3] {
    let mix = |a: [f32; 3], b: [f32; 3], t: f32| [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t.clamp(0.0, 1.0));
    if curve.fixed {
        curve.middle
    } else if at < curve.in_time {
        mix(curve.start, curve.middle, if curve.in_time > 0.0 { at / curve.in_time } else { 1.0 })
    } else if at > curve.out_time {
        mix(curve.middle, curve.end, if curve.out_time < 1.0 { (at - curve.out_time) / (1.0 - curve.out_time) } else { 1.0 })
    } else {
        curve.middle
    }
}

/// The transparency of a curve at a moment of the life.
fn alpha_at(curve: &NumberCurve, at: f32) -> f32 {
    if curve.fixed {
        curve.peak
    } else if at < curve.in_time {
        curve.start + (curve.peak - curve.start) * if curve.in_time > 0.0 { at / curve.in_time } else { 1.0 }
    } else if at > curve.out_time {
        curve.peak + (curve.end - curve.peak) * if curve.out_time < 1.0 { (at - curve.out_time) / (1.0 - curve.out_time) } else { 1.0 }
    } else {
        curve.peak
    }
}

/// The picture of the color and of the transparency of the particles during their life.
fn life_strip(ui: &mut egui::Ui, color_curve: Option<&ColorCurve>, alpha_curve: Option<&NumberCurve>) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(320.0, 26.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, egui::Color32::from_gray(60));
    let steps = 64;
    for step in 0..steps {
        let t = step as f32 / (steps - 1) as f32;
        let base = rgb(color_curve.map_or([1.0; 3], |c| color_at(c, t)));
        let alpha = alpha_curve.map_or(1.0, |a| alpha_at(a, t)).clamp(0.0, 1.0);
        let left = rect.left() + rect.width() * step as f32 / steps as f32;
        let cell = egui::Rect::from_min_max(egui::pos2(left, rect.top()), egui::pos2(left + rect.width() / steps as f32 + 0.5, rect.bottom()));
        painter.rect_filled(cell, 0.0, egui::Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), (alpha * 255.0) as u8));
    }
    painter.rect_stroke(rect, 4.0, egui::Stroke::new(1.0_f32, color::border()));
}

impl EffectPage {
    fn open(&mut self, dump: &Dump) {
        self.error = None;
        match Garc::open(&dump.archive(self.source.archive)) {
            Ok(garc) => {
                self.names = match &self.source.files {
                    Some(files) => files.iter().map(|(_, name)| name.clone()).collect(),
                    None => (1..garc.file_count()).map(|id| gen6_choreography::effect_names().iter().find(|(number, _)| *number as usize == id).map_or_else(|| format!("Effect {id}"), |(_, name)| name.to_string())).collect(),
                };
                self.garc = Some(garc);
            }
            Err(message) => self.error = Some(message),
        }
        // The places on the top screen come from the choreographies: only the effects of the battles have some.
        self.places = if self.source.files.is_none() { gen6_choreography::screen_placements(dump) } else { Default::default() };
        self.view.viewed = None;
        self.effect = None;
        self.history.clear();
    }

    fn load(&mut self, sd: Option<&SdCard>) {
        let Some(garc) = self.garc.as_ref() else { return };
        let whole = sd.and_then(|sd| sd.read(&self.sd_path(self.file))).map(plain).or_else(|| garc.first_file_decompressed(self.file));
        // A pack holds the effect in its first part.
        let bytes = match (&whole, self.source.packed) {
            (Some(whole), true) => first_part(whole).map(|(start, end)| whole[start..end].to_vec()),
            (whole, _) => whole.clone(),
        };
        match bytes.map(|b| (Effect::parse(&b), b)) {
            Some((Ok(effect), bytes)) => {
                self.effect = Some(effect);
                self.container = whole.unwrap_or_default();
                self.container_changed = false;
                self.baseline = bytes;
                self.layer = 0;
                self.status = None;
                self.forget_textures();
            }
            Some((Err(message), _)) => {
                self.effect = None;
                self.status = Some((false, message));
            }
            None => {
                self.effect = None;
                self.status = Some((false, "This effect is not in the archive.".to_string()));
            }
        }
    }

    /// The path of a file on the SD card.
    fn sd_path(&self, file: usize) -> String {
        format!("{}/{file}.bin", self.source.folder)
    }

    /// Opens another file of the archive. The changes of the open file are asked about first.
    pub fn choose(&mut self, file: usize) {
        if file == self.file {
            return;
        }
        if self.dirty() {
            self.pending_file = Some(file);
        } else {
            self.file = file;
            self.effect = None;
            self.status = None;
            self.history.clear();
            self.forget_textures();
        }
    }

    /// Sets the list that a page with a limited source shows before the buttons.
    pub fn set_picker(&mut self, names: &[String], chosen: usize) {
        match &mut self.picker {
            Some((old, value)) if old == names => *value = chosen,
            other => *other = Some((names.to_vec(), chosen)),
        }
    }

    /// The place (from 1) that the user chose in the list.
    pub fn picked(&self) -> Option<usize> {
        self.picker.as_ref().map(|(_, value)| *value)
    }

    /// True while the window that asks about the changes of the open file is shown.
    pub fn asking(&self) -> bool {
        self.pending_file.is_some()
    }

    /// The file that is open.
    pub fn file(&self) -> usize {
        self.file
    }

    /// The parts of the open pack after the effect: the 3D parts (the bytes of each). Empty when the source has no pack.
    pub fn other_parts(&self) -> Vec<(usize, &[u8])> {
        if !self.source.packed {
            return Vec::new();
        }
        pack_parts(&self.container).map_or_else(Vec::new, |parts| parts.into_iter().enumerate().skip(1).map(|(n, (a, b))| (n, &self.container[a..b])).collect())
    }

    /// Replaces a part of the pack (a 3D part with a new picture) by bytes of the same size. Save keeps it.
    pub fn set_part(&mut self, part: usize, bytes: &[u8]) -> Result<(), String> {
        let (start, end) = pack_parts(&self.container).and_then(|parts| parts.get(part).copied()).ok_or("This part is not in the pack.")?;
        if bytes.len() != end - start {
            return Err("The new part has another size.".to_string());
        }
        self.container[start..end].copy_from_slice(bytes);
        self.container_changed = true;
        Ok(())
    }

    /// The textures of the pictures are made again at the next frame.
    fn forget_textures(&mut self) {
        for texture in self.textures.drain(..).flatten() {
            self.retired.keep(texture);
        }
    }

    fn dirty(&self) -> bool {
        self.container_changed || self.effect.as_ref().is_some_and(|e| e.bytes() != self.baseline.as_slice())
    }

    fn save(&mut self, sd: &SdCard) {
        let Some(effect) = self.effect.as_ref() else { return };
        let bytes = effect.bytes().to_vec();
        let whole = if self.source.packed {
            match with_first_part(&self.container, &bytes) {
                Some(whole) => whole,
                None => {
                    self.status = Some((false, "The pack of this weather could not be made.".to_string()));
                    return;
                }
            }
        } else {
            bytes.clone()
        };
        let stored = if self.source.compressed { gen6_core::lz::compress_lz11(&whole) } else { whole.clone() };
        match sd.write(&self.sd_path(self.file), &stored) {
            Ok(_) => {
                self.container = whole;
                self.container_changed = false;
                self.baseline = bytes;
                self.status = Some((true, "Saved.".to_string()));
            }
            Err(message) => self.status = Some((false, message)),
        }
    }

    fn reset(&mut self, sd: &SdCard) {
        match sd.remove(&self.sd_path(self.file)) {
            Ok(_) => {
                self.load(Some(sd));
                self.status = Some((true, "The effect of the game is back.".to_string()));
            }
            Err(message) => self.status = Some((false, message)),
        }
    }

    /// Reads the new effects again when the files of the studio changed.
    fn read_new_files(&mut self, session: &Session) {
        if self.source.files.is_some() {
            return;
        }
        let (Some(sd), Some(garc)) = (session.sd.as_ref(), self.garc.as_ref()) else { return };
        let stamp = gen6_core::change_count();
        if self.extra_for == Some(stamp) {
            return;
        }
        self.extra_for = Some(stamp);
        let count = garc.file_count();
        let mut files: Vec<usize> = sd.files_in(FOLDER).iter().filter_map(|file| file.strip_prefix("effect/")?.strip_suffix(".bin")?.parse::<usize>().ok()).filter(|&number| number >= count).collect();
        files.sort_unstable();
        let names = gen6_choreography::new_effect_names(sd);
        self.extra = files.into_iter().map(|number| (number, names.iter().find(|(known, _)| *known == number).map_or_else(|| format!("New effect {number}"), |(_, name)| name.clone()))).collect();
    }

    /// The number of the next new effect: after the effects of the game and after the new ones.
    fn next_new_effect(&self) -> usize {
        let count = self.garc.as_ref().map_or(0, |garc| garc.file_count());
        self.extra.last().map_or(count, |(number, _)| number + 1).max(count)
    }

    /// The window of the button New: the effect that the new one is copied from.
    fn new_window(&mut self, ctx: &egui::Context, session: &Session) {
        let Some(mut from) = self.new_window.take() else { return };
        let Some(sd) = session.sd.as_ref() else { return };
        let (mut open, mut make, mut cancel) = (true, false, false);
        let number = self.next_new_effect();
        egui::Window::new("New effect").open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)).show(ctx, |ui| {
            ui.label(widget::hint(&format!("The new effect is the number {number}. It starts as a copy of the effect that you choose: change its layers, then use it in a choreography.")));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Starts from");
                let names: Vec<&str> = self.names.iter().map(String::as_str).collect();
                gen6_species_base::searchable_picker(ui, "effect_new_from", &mut from, &names, 280.0);
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                make = widget::button_styled(ui, egui::RichText::new("Make it").color(color::WHITE), Some(color::ACCENT));
                cancel = widget::button(ui, "Cancel");
            });
        });
        if make {
            // The bytes of the effect that it starts from: the SD card first, then the game.
            let bytes = sd.read(&self.sd_path(from)).map(plain).or_else(|| self.garc.as_ref().and_then(|garc| garc.first_file_decompressed(from)));
            match bytes {
                Some(bytes) => match sd.write(&self.sd_path(number), &gen6_core::lz::compress_lz11(&bytes)) {
                    Ok(_) => {
                        self.file = number;
                        self.extra_for = None;
                        self.load(Some(sd));
                        self.history.clear();
                        self.status = Some((true, format!("The new effect {number} is made. Change it, then use it in a choreography.")));
                    }
                    Err(message) => self.status = Some((false, message)),
                },
                None => self.status = Some((false, "This effect is not in the archive.".to_string())),
            }
        } else if open && !cancel {
            self.new_window = Some(from);
        }
    }

    /// The preview of the open effect: the particles at a frame, with the buttons of the time.
    fn preview_card(&mut self, ui: &mut egui::Ui) {
        let Some(effect) = &self.effect else { return };
        let (file, view) = (self.file, &mut self.view);
        let length = preview::length(effect);
        let places = self.places.get(&(file as i32)).map_or(&[][..], Vec::as_slice);
        // A screen effect starts with the view of the top screen, the others with the free view.
        if view.viewed != Some(file) {
            view.viewed = Some(file);
            view.mode = if places.is_empty() { FREE } else { SCREEN };
            view.place = 0;
            view.camera = preview::Camera::default();
        }
        view.place = view.place.min(places.len().saturating_sub(1));
        widget::card(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(widget::title("Preview"));
            ui.horizontal_wrapped(|ui| {
                if widget::button(ui, if view.playing { "Pause" } else { "Play" }) {
                    view.playing = !view.playing;
                    view.last_tick = None;
                }
                if widget::button(ui, "Restart") {
                    view.frame = 0.0;
                }
                ui.checkbox(&mut view.repeat, "Repeat");
                ui.checkbox(&mut view.exact, "Exact").on_hover_text("Draws the picture on the processor, as the game mixes the colors. It is slower. Without it the graphics card draws the particles: smooth, with colors that can differ a little.");
                ui.add(egui::Slider::new(&mut view.frame, 0.0..=length).text("frame").integer());
            });
            // The time goes on.
            let now = std::time::Instant::now();
            if view.playing {
                let seconds = view.last_tick.map_or(0.0, |t| now.duration_since(t).as_secs_f32().min(0.25));
                view.frame += seconds * FRAMES_PER_SECOND;
                if view.frame > length {
                    view.frame = if view.repeat { 0.0 } else { length };
                    view.playing = view.repeat;
                }
                ui.ctx().request_repaint();
            }
            view.last_tick = Some(now);
            widget::tabs(ui, "effect_view", &["Top screen", "Free view"], &mut view.mode);
            let on_screen = view.mode == SCREEN;
            if on_screen && places.len() > 1 {
                let label = |at: usize| places.get(at).map_or_else(String::new, |p| format!("{} (choreography {}, distance {})", p.name, p.choreography, p.distance));
                ui.horizontal(|ui| {
                    ui.label("Place");
                    let mut chosen = view.place as u16;
                    let entries = || vec![gen6_ui::picker::Group { title: String::new(), entries: (0..places.len()).map(|at| (at as u16, gen6_ui::picker::numbered(at, places.len(), &label(at)))).collect() }];
                    let width = (ui.available_width() - 10.0).clamp(160.0, 420.0);
                    if gen6_ui::picker::picker(ui, "effect_place", &gen6_ui::picker::numbered(view.place, places.len(), &label(view.place)), width, &mut chosen, None, entries) {
                        view.place = usize::from(chosen);
                    }
                });
            }
            // The picture is as wide as its column, at most.
            let natural = if on_screen { egui::vec2(SCREEN_SHOWN.0, SCREEN_SHOWN.1) } else { egui::vec2(PREVIEW_SIDE as f32, PREVIEW_SIDE as f32) };
            let size = natural * (ui.available_width() / natural.x).min(1.0);
            let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
            if response.dragged() && !on_screen {
                let delta = response.drag_delta();
                view.camera.yaw -= delta.x * 0.01;
                view.camera.pitch = (view.camera.pitch + delta.y * 0.01).clamp(-1.4, 1.4);
            }
            if response.hovered() {
                let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                ui.input_mut(|i| {
                    i.smooth_scroll_delta = egui::Vec2::ZERO;
                    i.raw_scroll_delta = egui::Vec2::ZERO;
                });
                if scroll != 0.0 {
                    view.camera.zoom = (view.camera.zoom * (1.0 + scroll * 0.002)).clamp(0.3, 6.0);
                }
            }
            // Draw again when the file, the frame, the point of view or the effect changed.
            let bytes = effect.bytes();
            let new_effect = !view.source.as_ref().is_some_and(|(f, b, _)| *f == file && b.as_slice() == bytes);
            if new_effect {
                view.pictures = std::sync::Arc::new(preview::looks(effect));
                view.extent = preview::extent(effect);
                view.version += 1;
                view.source = Some((file, bytes.to_vec(), std::sync::Arc::new(effect.clone())));
            }
            // The place on the top screen: the one of a choreography, else one that holds the whole effect.
            let place = on_screen.then(|| places.get(view.place).map_or_else(|| preview::Place::holding(view.extent), |p| preview::Place { distance: p.distance, scale: p.scale, shift: p.shift, turn: p.turn }));
            // While the effect plays, the picture is as small as it must be to stay smooth; when it stops, it is drawn again whole.
            let side = if view.playing || response.dragged() { view.side.clamp(MIN_SIDE, PREVIEW_SIDE) } else { PREVIEW_SIDE };
            let wanted = Shown { side, file, frame: view.frame, camera: view.camera, place, version: view.version };
            if view.exact {
                // The drawing thread gives its pictures back: the last one is shown.
                let worker = view.worker.get_or_insert_with(Worker::start);
                let mut answered = Vec::new();
                while let Ok(answer) = worker.receive.try_recv() {
                    worker.busy = false;
                    answered.push(answer);
                }
                for answer in answered {
                    if (view.playing || response.dragged()) && answer.shown.place.is_none() {
                        // A picture should take 20 milliseconds at most: a heavier effect gets a smaller picture. The side changes only
                        // by steps, so the size of the picture does not flicker.
                        let (side, seconds) = (answer.shown.side as f32, answer.seconds.max(0.001));
                        let target = (side * (0.020 / seconds).sqrt()).clamp(MIN_SIDE as f32, PREVIEW_SIDE as f32);
                        if (target - view.side as f32).abs() > view.side as f32 * 0.12 {
                            view.side = (target / 8.0).round() as usize * 8;
                        }
                    }
                    let image = egui::ColorImage::from_rgba_unmultiplied([answer.width, answer.height], &answer.pixels);
                    // A picture of the same size goes into the texture that exists: no new texture for each picture.
                    match &mut view.texture {
                        Some(texture) if texture.size() == [answer.width, answer.height] => texture.set(image, egui::TextureOptions::LINEAR),
                        _ => view.texture = Some(gen6_ui::textures::load(ui.ctx(), "effect_preview", image, egui::TextureOptions::LINEAR)),
                    }
                    view.shown = Some(answer.shown);
                }
                let same = view.shown.as_ref().is_some_and(|s| s.version == wanted.version && s.file == file && s.frame == wanted.frame && s.camera == wanted.camera && s.place == wanted.place && (s.side == side || wanted.place.is_some()));
                let worker = view.worker.as_mut().expect("the worker was started");
                if !same && !worker.busy {
                    if let Some((_, _, effect)) = &view.source {
                        let request = Request { effect: effect.clone(), looks: view.pictures.clone(), extent: view.extent, shown: wanted };
                        worker.busy = worker.send.send(request).is_ok();
                    }
                }
                if !same || worker.busy {
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(15));
                }
            } else {
                // The graphics card draws the particles as rectangles with their pictures.
                if view.gpu.as_ref().map(|g| g.0) != Some(view.version) {
                    let textures = view.pictures.iter().enumerate().map(|(place, look)| gpu_texture(ui.ctx(), place, look)).collect();
                    view.gpu = Some((view.version, textures));
                }
                let quads = match &place {
                    Some(place) => preview::screen_quads(effect, &view.pictures, view.frame, place, view.camera.zoom, SCREEN_SIZE.0 as f32 / SCREEN_SIZE.1 as f32),
                    None => preview::free_quads(effect, &view.pictures, view.frame, view.camera, view.extent),
                };
                if let Some((_, textures)) = &view.gpu {
                    paint_quads(ui, rect, &quads, &view.pictures, textures);
                }
            }
            if let (true, Some(texture)) = (view.exact, &view.texture) {
                let full = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                ui.painter().image(texture.id(), rect, full, egui::Color32::WHITE);
            }
            response.on_hover_text(if on_screen { "Scroll to zoom." } else { "Drag to turn the view, scroll to zoom." });
        });
    }

    fn tool_bar(&mut self, ui: &mut egui::Ui, session: &Session) {
        if let Some(file) = self.pending_file {
            let what = format!("the effect {}", self.file);
            match widget::unsaved_window(ui.ctx(), &what) {
                Some(widget::Unsaved::Save) => {
                    if let Some(sd) = session.sd.as_ref() {
                        self.save(sd);
                    }
                    if !self.dirty() {
                        self.file = file;
                        self.load(session.sd.as_ref());
                    }
                    self.pending_file = None;
                }
                Some(widget::Unsaved::Discard) => {
                    self.file = file;
                    self.load(session.sd.as_ref());
                    self.pending_file = None;
                }
                Some(widget::Unsaved::Stay) => self.pending_file = None,
                None => {}
            }
        }
        let dirty = self.dirty();
        let from_card = session.sd.as_ref().is_some_and(|sd| sd.read(&self.sd_path(self.file)).is_some());
        let limited = self.source.files.is_some();
        self.read_new_files(session);
        widget::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                // The effects of the archive, then the new effects. A page of the weather has no list: its own page chooses the file.
                let count = self.names.len();
                let mut names: Vec<&str> = self.names.iter().map(String::as_str).collect();
                names.extend(self.extra.iter().map(|(_, label)| label.as_str()));
                let mut place = if self.file <= count { self.file } else { self.extra.iter().position(|(file, _)| *file == self.file).map_or(self.file, |at| count + 1 + at) };
                if !limited {
                    gen6_species_base::searchable_picker(ui, "effect_file", &mut place, &names, 320.0);
                } else if let Some((list, value)) = self.picker.as_mut() {
                    let list: Vec<&str> = list.iter().map(String::as_str).collect();
                    gen6_species_base::searchable_picker(ui, "effect_choice", value, &list, 320.0);
                }
                let file = if place <= count { place } else { self.extra.get(place - count - 1).map_or(place, |(file, _)| *file) };
                if !limited && file != self.file && place >= 1 && place <= names.len() {
                    if dirty {
                        // The changes of the open file would be lost: the window asks first.
                        self.pending_file = Some(file);
                    } else {
                        self.file = file;
                        self.load(session.sd.as_ref());
                    }
                }
                let has_card = session.sd.is_some();
                let notes = widget::ActionNotes { new: "Makes a new effect: a copy of an effect that you change. A choreography can use it.", ..Default::default() };
                let is_new = self.file >= count && self.file >= 1;
                let is_new = is_new && !limited;
                let clicks = widget::action_bar(ui, widget::ActionBar { new: (!limited).then_some(("+ New", has_card)), delete: is_new.then_some(has_card), export: Some(self.effect.is_some()), import: Some(true), reset: Some(has_card && from_card), notes, ..Default::default() });
                if clicks.new {
                    self.new_window = Some(self.file);
                }
                if let (true, Some(sd)) = (clicks.delete, session.sd.as_ref()) {
                    // A new effect goes away with its name. A choreography that uses it keeps its number: it shows nothing.
                    let _ = sd.remove(&self.sd_path(self.file));
                    let _ = gen6_choreography::set_new_effect_name(sd, self.file, "");
                    self.status = Some((true, format!("The new effect {} is deleted.", self.file)));
                    self.file = 1;
                    self.extra_for = None;
                    self.load(Some(sd));
                    self.history.clear();
                }
                // A new effect has a name of its own.
                if is_new {
                    if self.new_name_for != Some(self.file) {
                        self.new_name_for = Some(self.file);
                        self.new_name = self.extra.iter().find(|(file, _)| *file == self.file).map(|(_, label)| label.clone()).filter(|label| !label.starts_with("New effect ")).unwrap_or_default();
                    }
                    ui.label("Name");
                    if gen6_ui::game_text::edit_line(ui, "effect_new_name", &mut self.new_name, 170.0).changed() {
                        if let Some(sd) = session.sd.as_ref() {
                            let _ = gen6_choreography::set_new_effect_name(sd, self.file, &self.new_name);
                            self.extra_for = None;
                        }
                    }
                }
                self.history.buttons(ui, self.effect.is_some());
                if clicks.export {
                    if let Some(effect) = self.effect.as_ref() {
                        self.status = export_bytes("Export the effect", &format!("effect_{}.bin", self.file), ("Effect", &["bin"]), effect.bytes()).or(self.status.take());
                    }
                }
                if clicks.import {
                    match import_bytes("Import an effect", ("Effect", &["bin"])) {
                        Some(Ok(bytes)) => match Effect::parse(&bytes) {
                            Ok(effect) => {
                                self.effect = Some(effect);
                                self.layer = 0;
                                self.forget_textures();
                                self.status = Some((true, "Imported.".to_string()));
                            }
                            Err(message) => self.status = Some((false, format!("This file is not an effect: {message}"))),
                        },
                        Some(Err(message)) => self.status = Some((false, message)),
                        None => {}
                    }
                }
                self.reset_open |= clicks.reset;
                if dirty {
                    widget::badge(ui, "Not saved", color::amber());
                } else if from_card {
                    widget::badge(ui, "From the SD card", color::TEAL);
                } else {
                    widget::badge(ui, "From the romfs", color::GREEN);
                }
            });
            if session.sd.is_none() {
                ui.label(egui::RichText::new("The SD card is not chosen: you can look at the effects, but nothing can be saved.").color(color::amber()));
            }
            if let Some((good, message)) = &self.status {
                ui.label(egui::RichText::new(message).color(if *good { color::GREEN } else { color::ROSE }));
            }
        });
        self.new_window(ui.ctx(), session);
        if widget::reset_window(ui.ctx(), &mut self.reset_open, &format!("The effect {}", self.file), &mut []) {
            if let Some(sd) = session.sd.as_ref() {
                self.reset(sd);
            }
        }
    }

    /// The layers of the effect, as buttons, and the cards of the open layer.
    fn layers(&mut self, ui: &mut egui::Ui) {
        // The weather of the game finds some layers by their name: only the page of the effects adds and deletes layers.
        let structural = self.source.files.is_none();
        // What the buttons of the layers ask: true for a new layer, false for the deletion of the shown one.
        let mut asked: Option<bool> = None;
        let Some(effect) = self.effect.as_mut() else { return };
        let count = effect.layer_count();
        if count == 0 {
            ui.label(widget::hint("This effect has no layer."));
            return;
        }
        self.layer = self.layer.min(count - 1);
        widget::card(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let labels: Vec<String> = (0..count)
                .map(|layer| {
                    let name = effect.emitter_name(layer);
                    let off = if effect.emission(layer).ratio <= 0.0 { "  (off)" } else { "" };
                    gen6_ui::picker::numbered(layer + 1, count, &if name.is_empty() { format!("Layer {}{off}", layer + 1) } else { format!("{name}{off}") })
                })
                .collect();
            ui.horizontal(|ui| {
                ui.label("Layer").on_hover_text("An effect is made of layers. Each layer makes its own particles: choose one to change it.");
                let width = (ui.available_width() - if structural { 270.0 } else { 20.0 }).clamp(160.0, 420.0);
                let combo = gen6_ui::menu::ComboBox::from_id_salt("effect_layer").width(width).selected_text(labels[self.layer].as_str()).show_ui(ui, |ui| {
                    for (layer, label) in labels.iter().enumerate() {
                        gen6_ui::widget::menu_value(ui, &mut self.layer, layer, label);
                    }
                });
                let places: Vec<usize> = (0..count).collect();
                gen6_ui::focus::combo_arrows(ui, &combo.response, &mut self.layer, &places);
                // A layer that is off makes no particle.
                let mut emission = effect.emission(self.layer);
                if structural {
                    if widget::button(ui, "+ Add a layer") {
                        asked = Some(true);
                    }
                    if count > 1 && widget::confirm_button(ui, "Delete the layer", "Click again to delete") {
                        asked = Some(false);
                    }
                    widget::help(ui, "A new layer is a copy of the shown one, with its own particles: change it as you want. Delete takes the layer out of the file, with the pictures that no other layer uses. Ctrl+Z and Reset bring it back.");
                }
                if emission.ratio > 0.0 && !structural {
                    if widget::confirm_button(ui, "Remove the layer", "Click again to remove") {
                        emission.ratio = 0.0;
                        emission.ratio_random = 0.0;
                        emission.infinite = false;
                        emission.span = 0;
                        effect.set_emission(self.layer, &emission);
                    }
                    widget::help(ui, "The layer makes no more particle. It stays in the list as \"off\": the game finds the layers of a weather by their name. Ctrl+Z brings it back.");
                } else if emission.ratio <= 0.0 && widget::button(ui, "Turn the layer on") {
                    emission.ratio = 1.0;
                    emission.interval = emission.interval.max(1);
                    emission.span = emission.span.max(10);
                    effect.set_emission(self.layer, &emission);
                }
            });
        });
        if let Some(add) = asked {
            let result = if add { effect.add_layer(self.layer).map(|new| self.layer = new) } else { effect.delete_layer(self.layer) };
            match result {
                Ok(()) => self.status = None,
                Err(message) => self.status = Some((false, message)),
            }
            // The pictures of the effect can be others now.
            self.forget_textures();
            ui.ctx().request_repaint();
            return;
        }
        let layer = self.layer;
        // The particles of the layer, then the particles that these ones make: they have their own look.
        let mut groups: Vec<(usize, String)> = Vec::new();
        if let Some(group) = effect.group_of(layer) {
            groups.push((group, "Particles".to_string()));
            for child in effect.child_groups(group) {
                groups.push((child, format!("Child particles: {}", effect.group_name(child))));
            }
        }
        let salt = format!("effect_cards_{}_{layer}", self.file);
        widget::card_columns(ui, &salt, 380.0, 560.0, 2 + groups.len(), |ui, number| match number {
            0 => emission_card(ui, effect, layer),
            1 => shape_card(ui, effect, layer),
            _ => {
                let (group, title) = &groups[number - 2];
                particles_card(ui, effect, *group, title);
            }
        });
    }

    /// The pictures that the particles are drawn with.
    fn pictures(&mut self, ui: &mut egui::Ui) {
        let Some(effect) = self.effect.as_mut() else { return };
        if effect.layer_count() == 0 {
            return;
        }
        if pictures_card(ui, effect, &mut self.textures, &mut self.status) {
            for texture in self.textures.drain(..).flatten() {
                self.retired.keep(texture);
            }
        }
    }
}

/// The pictures of the effect: each one is shown and can be exported as a PNG file, or replaced by a PNG file of the same size.
/// Gives true when a picture changed.
fn pictures_card(ui: &mut egui::Ui, effect: &mut Effect, textures: &mut Vec<Option<egui::TextureHandle>>, status: &mut Option<(bool, String)>) -> bool {
    let mut changed = false;
    textures.resize(effect.pictures().len(), None);
    widget::card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(widget::title("Pictures of the particles"));
            widget::help(ui, "Export a picture as a PNG file, change it, and import it back: it must keep its size.");
        });
        if effect.pictures().is_empty() {
            ui.label(widget::hint("This effect has no picture."));
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for place in 0..effect.pictures().len() {
                let picture = effect.pictures()[place].clone();
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new(if picture.name.is_empty() { format!("Picture {}", place + 1) } else { picture.name.clone() }).strong());
                    ui.label(widget::hint(&format!("{} x {}", picture.width, picture.height)));
                    if textures[place].is_none() {
                        if let Some(rgba) = effect.picture_rgba(place) {
                            textures[place] = Some(gen6_ui::textures::load(ui.ctx(), format!("effect_picture_{place}"), egui::ColorImage::from_rgba_unmultiplied([picture.width, picture.height], &rgba), egui::TextureOptions::NEAREST));
                        }
                    }
                    let size = egui::vec2(112.0, 84.0);
                    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                    // A dark chequer behind the picture shows the transparent parts.
                    ui.painter().rect_filled(rect, 6.0, egui::Color32::from_gray(70));
                    if let Some(texture) = &textures[place] {
                        let scale = (size.x / picture.width as f32).min(size.y / picture.height as f32);
                        let shown = egui::Rect::from_center_size(rect.center(), egui::vec2(picture.width as f32 * scale, picture.height as f32 * scale));
                        ui.painter().image(texture.id(), shown, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                    }
                    ui.horizontal(|ui| {
                        if widget::button(ui, "Export") {
                            *status = export_picture(effect, place, &picture.name);
                        }
                        if widget::button(ui, "Import") {
                            let result = import_picture(effect, place);
                            if matches!(result, Some((true, _))) {
                                changed = true;
                            }
                            if result.is_some() {
                                *status = result;
                            }
                        }
                    });
                });
            }
        });
    });
    changed
}

/// Writes a picture as a PNG file, in a place that the user chooses.
fn export_picture(effect: &Effect, place: usize, name: &str) -> Option<(bool, String)> {
    let picture = &effect.pictures()[place];
    let file_name = if name.is_empty() { format!("picture_{}.png", place + 1) } else { format!("{name}.png") };
    let path = gen6_ui::dialog::FileDialog::new().set_title("Export the picture").set_file_name(file_name).add_filter("PNG picture", &["png"]).save_file()?;
    let result = effect.picture_rgba(place).ok_or_else(|| "The picture cannot be read.".to_string()).and_then(|rgba| image::save_buffer(&path, &rgba, picture.width as u32, picture.height as u32, image::ColorType::Rgba8).map_err(|e| format!("{}: {e}", path.display())));
    Some(match result {
        Ok(()) => (true, format!("Exported {}.", path.display())),
        Err(message) => (false, message),
    })
}

/// Replaces a picture by a PNG file that the user chooses. The file must have the size of the picture.
fn import_picture(effect: &mut Effect, place: usize) -> Option<(bool, String)> {
    let path = gen6_ui::dialog::FileDialog::new().set_title("Import a picture").add_filter("PNG picture", &["png"]).pick_file()?;
    let picture = effect.pictures()[place].clone();
    let result = image::open(&path).map_err(|e| format!("{}: {e}", path.display())).and_then(|image| {
        let image = image.to_rgba8();
        if (image.width() as usize, image.height() as usize) != (picture.width, picture.height) {
            return Err(format!("The picture has {} x {} pixels: it must have {} x {}.", image.width(), image.height(), picture.width, picture.height));
        }
        effect.set_picture_rgba(place, image.as_raw())
    });
    Some(match result {
        Ok(()) => (true, format!("Imported {}.", path.display())),
        Err(message) => (false, message),
    })
}

fn emission_card(ui: &mut egui::Ui, effect: &mut Effect, layer: usize) {
    let mut emission = effect.emission(layer);
    let before = emission.clone();
    widget::card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(widget::title("Emission")).on_hover_text("When the layer makes its particles: how many, how often, and for how long.");
            show_box(ui, "effect_show_emission", "Show");
        });
        if shown(ui, "effect_show_emission") {
            emission_diagram(ui, effect, layer);
            ui.add_space(4.0);
        }
        egui::Grid::new(("effect_emission", layer)).num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
            ui.label("Particles at each emission").on_hover_text("How many particles the layer makes each time it emits. 0.5 makes one particle every second emission.");
            number(ui, &mut emission.ratio, 0.05, 0.0, 10_000.0);
            ui.end_row();
            ui.label("Random part of the number").on_hover_text("A random change of that number, as a part of it: 0.5 is up to half more or less.");
            number(ui, &mut emission.ratio_random, 0.05, 0.0, 10_000.0);
            ui.end_row();
            ui.label("Frames between two emissions").on_hover_text("The time between two emissions. 30 frames are one second.");
            widget::spin(ui, &mut emission.interval, 1.0, 10_000.0);
            ui.end_row();
            ui.label("Random part of the interval").on_hover_text("A random change of the time between two emissions, as a part of it.");
            number(ui, &mut emission.interval_random, 0.05, 0.0, 10_000.0);
            ui.end_row();
            ui.label("First frame").on_hover_text("The frame where the layer starts to work.");
            widget::spin(ui, &mut emission.start, 0.0, 100_000.0);
            ui.end_row();
            ui.label("Never stops");
            ui.checkbox(&mut emission.infinite, "").on_hover_text("The layer makes particles as long as the effect lives.");
            ui.end_row();
            ui.add_enabled_ui(!emission.infinite, |ui| ui.label("Frames of work").on_hover_text("How long the layer makes particles, from its first frame."));
            ui.add_enabled_ui(!emission.infinite, |ui| widget::spin(ui, &mut emission.span, 0.0, 100_000.0));
            ui.end_row();
        });
    });
    if emission != before {
        effect.set_emission(layer, &emission);
    }
}

fn shape_card(ui: &mut egui::Ui, effect: &mut Effect, layer: usize) {
    let Some(kind) = effect.form_kind(layer) else { return };
    let fields = effect.form_values(layer);
    let mut changes = Vec::new();
    let choices = effect.form_choices(layer);
    let mut new_kind = kind;
    widget::card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(widget::title("Shape")).on_hover_text("The area where the particles appear.");
            let combo = gen6_ui::menu::ComboBox::from_id_salt(("effect_shape_kind", layer)).selected_text(kind.name()).width(120.0).show_ui(ui, |ui| {
                for choice in &choices {
                    gen6_ui::widget::menu_value(ui, &mut new_kind, *choice, choice.name());
                }
            });
            gen6_ui::focus::combo_arrows(ui, &combo.response, &mut new_kind, &choices);
            if choices.len() <= 1 {
                widget::help(ui, "The shapes that this layer can take need no more room than the shape that the file had when you opened it: the file keeps its size. A point cannot become another shape.");
            }
            show_box(ui, "effect_show_shape", "Show");
        });
        if shown(ui, "effect_show_shape") {
            shape_diagram(ui, effect, layer);
            ui.add_space(4.0);
        }
        if fields.is_empty() {
            ui.label(widget::hint("A point has no number to change."));
            return;
        }
        egui::Grid::new(("effect_shape", layer)).num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
            for (field, values) in &fields {
                let mut values = *values;
                ui.label(field.name).on_hover_text(field.help);
                let changed = match field.kind {
                    FieldKind::Number => number(ui, &mut values[0], 0.01, 0.0, 1.0),
                    FieldKind::Angle => {
                        let mut degrees = values[0].to_degrees();
                        let changed = ui.add(egui::DragValue::new(&mut degrees).speed(1.0).range(0.0..=360.0).clamp_existing_to_range(false).suffix("°")).changed();
                        values[0] = degrees.to_radians();
                        changed
                    }
                    FieldKind::Vec2 | FieldKind::Vec3 => {
                        let count = if field.kind == FieldKind::Vec2 { 2 } else { 3 };
                        let mut changed = false;
                        ui.horizontal(|ui| {
                            for (axis, part) in ["X", "Y", "Z"].iter().zip(values.iter_mut()).take(count) {
                                ui.label(widget::hint(axis));
                                changed |= ui.add(egui::DragValue::new(part).speed(0.05)).changed();
                            }
                        });
                        changed
                    }
                    FieldKind::Switch => {
                        let mut on = values[0] != 0.0;
                        let changed = ui.checkbox(&mut on, "").changed();
                        values[0] = f32::from(u8::from(on));
                        changed
                    }
                };
                if changed {
                    changes.push((*field, values));
                }
                ui.end_row();
            }
        });
    });
    for (field, values) in changes {
        effect.set_form_value(layer, &field, values);
    }
    if new_kind != kind {
        effect.set_form_kind(layer, new_kind);
    }
}

/// A check box "Show" whose state stays between frames.
fn show_box(ui: &mut egui::Ui, key: &str, text: &str) {
    let id = egui::Id::new(key);
    let mut on = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    if widget::checkbox(ui, &mut on, text).on_hover_text("Draws what the numbers do.").changed() {
        ui.data_mut(|d| d.insert_temp(id, on));
    }
}

fn shown(ui: &egui::Ui, key: &str) -> bool {
    ui.data(|d| d.get_temp::<bool>(egui::Id::new(key))).unwrap_or(false)
}

/// The shape of a layer seen from the front and from above, with the places where its first particles appear: it shows what the size, the
/// empty part and the arc do.
fn shape_diagram(ui: &mut egui::Ui, effect: &Effect, layer: usize) {
    let (places, kind, scale, inner) = preview::shape_samples(effect, layer, 300);
    let Some(kind) = kind else { return };
    let far = places.iter().flat_map(|p| p.iter()).map(|v| v.abs()).chain(scale.iter().map(|v| v.abs()).filter(|v| *v > 1e-4)).fold(0.0f32, f32::max).max(1e-3);
    let panel = egui::vec2(150.0, 130.0);
    ui.horizontal(|ui| {
        for (title, top_view) in [("Seen from the front", false), ("Seen from above", true)] {
            ui.vertical(|ui| {
                ui.label(widget::hint(title));
                let (rect, _) = ui.allocate_exact_size(panel, egui::Sense::hover());
                let painter = ui.painter_at(rect);
                painter.rect_filled(rect, 6.0, color::surface_strong());
                let factor = 0.42 * panel.x.min(panel.y) / far;
                // The two axes of the picture: x and y from the front, x and z from above.
                let at = |p: [f32; 3]| rect.center() + egui::vec2(p[0] * factor, if top_view { p[2] } else { -p[1] } * factor);
                painter.line_segment([egui::pos2(rect.left(), rect.center().y), egui::pos2(rect.right(), rect.center().y)], egui::Stroke::new(0.5_f32, color::border()));
                painter.line_segment([egui::pos2(rect.center().x, rect.top()), egui::pos2(rect.center().x, rect.bottom())], egui::Stroke::new(0.5_f32, color::border()));
                let outline = egui::Stroke::new(1.5_f32, color::text());
                let rectangle = |painter: &egui::Painter, half: [f32; 2], stroke: egui::Stroke| {
                    let (a, b) = (rect.center() + egui::vec2(-half[0] * factor, -half[1] * factor), rect.center() + egui::vec2(half[0] * factor, half[1] * factor));
                    painter.rect_stroke(egui::Rect::from_two_pos(a, b), 0.0, stroke);
                };
                let ellipse = |painter: &egui::Painter, half: [f32; 2], stroke: egui::Stroke| {
                    let points: Vec<egui::Pos2> = (0..48).map(|k| {
                        let angle = k as f32 / 48.0 * std::f32::consts::TAU;
                        rect.center() + egui::vec2(angle.cos() * half[0] * factor, angle.sin() * half[1] * factor)
                    }).collect();
                    painter.add(egui::Shape::closed_line(points, stroke));
                };
                let (sx, sy, sz) = (scale[0].abs(), scale[1].abs(), scale[2].abs());
                // The empty part in the middle is drawn thinner.
                let hole = egui::Stroke::new(1.0_f32, color::ACCENT);
                let inside = inner.clamp(0.0, 1.0);
                match (kind, top_view) {
                    (FormKind::Cube, false) => {
                        rectangle(&painter, [sx, sy], outline);
                        rectangle(&painter, [sx * inside, sy * inside], hole);
                    }
                    (FormKind::Cube, true) => {
                        rectangle(&painter, [sx, sz], outline);
                        rectangle(&painter, [sx * inside, sz * inside], hole);
                    }
                    (FormKind::Cylinder, false) => rectangle(&painter, [sx, sy], outline),
                    (FormKind::Cylinder | FormKind::Disc, true) => {
                        ellipse(&painter, [sx, sz], outline);
                        ellipse(&painter, [sx * inside, sz * inside], hole);
                    }
                    (FormKind::Sphere, false) => {
                        ellipse(&painter, [sx, sy], outline);
                        ellipse(&painter, [sx * inside, sy * inside], hole);
                    }
                    (FormKind::Sphere, true) => {
                        ellipse(&painter, [sx, sz], outline);
                        ellipse(&painter, [sx * inside, sz * inside], hole);
                    }
                    (FormKind::Disc | FormKind::Rectangle, false) => {
                        painter.line_segment([rect.center() + egui::vec2(-sx * factor, 0.0), rect.center() + egui::vec2(sx * factor, 0.0)], outline);
                    }
                    (FormKind::Rectangle, true) => {
                        rectangle(&painter, [sx, sz], outline);
                        rectangle(&painter, [sx * inside, sz * inside], hole);
                    }
                    (FormKind::Point, _) => {
                        painter.circle_stroke(rect.center(), 3.0, outline);
                    }
                }
                for place in &places {
                    painter.circle_filled(at(*place), 1.6, color::ACCENT.gamma_multiply(0.7));
                }
            });
        }
    });
    // Under the two pictures, where the text has the whole width of the card.
    ui.label(widget::hint("Each dot is a place where a particle can appear. The size is the radius: half of the width. The blue line is the empty part in the middle, where no particle appears."));
}

/// When a layer makes its particles: a bar at each frame where it emits, as high as the number of particles, over the frames that it works.
fn emission_diagram(ui: &mut egui::Ui, effect: &Effect, layer: usize) {
    let emission = effect.emission(layer);
    let last = if emission.infinite { 120 } else { (emission.start.max(0) + emission.span.max(0) + 10).clamp(40, 300) as u32 };
    let births = preview::emission_births(effect, layer, last);
    let total: u32 = births.iter().map(|(_, count)| count).sum();
    let most = births.iter().map(|(_, count)| *count).max().unwrap_or(1).max(1);
    let size = egui::vec2(ui.available_width().clamp(200.0, 420.0), 86.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, color::surface_strong());
    let plot = egui::Rect::from_min_max(rect.min + egui::vec2(8.0, 6.0), rect.max - egui::vec2(8.0, 18.0));
    let x = |frame: f32| plot.left() + frame / last.max(1) as f32 * plot.width();
    // The frames where the layer works.
    let (from, to) = (emission.start.max(0) as f32, if emission.infinite { last as f32 } else { (emission.start.max(0) + emission.span.max(0)) as f32 });
    painter.rect_filled(egui::Rect::from_min_max(egui::pos2(x(from), plot.top()), egui::pos2(x(to).max(x(from) + 1.0), plot.bottom())), 0.0, color::accent_soft());
    for (frame, count) in &births {
        let height = plot.height() * (*count as f32 / most as f32).clamp(0.08, 1.0);
        painter.line_segment([egui::pos2(x(*frame as f32), plot.bottom()), egui::pos2(x(*frame as f32), plot.bottom() - height)], egui::Stroke::new(2.0_f32, color::ACCENT));
    }
    painter.line_segment([plot.left_bottom(), plot.right_bottom()], egui::Stroke::new(1.0_f32, color::text()));
    for frame in (0..=last).step_by(30) {
        painter.text(egui::pos2(x(frame as f32), plot.bottom() + 2.0), egui::Align2::CENTER_TOP, frame.to_string(), egui::FontId::proportional(10.0), color::muted());
    }
    ui.label(widget::hint(&format!(
        "Each bar is an emission, as high as its number of particles. The colored band is the time that the layer works. {total} particles in the first {last} frames; the numbers under the line are frames (30 are one second)."
    )));
}

fn color_row(ui: &mut egui::Ui, label: &str, value: &mut [f32; 3]) {
    ui.label(label);
    // The value changes only when the user changes the color: it can be more than 1 (brighter), which the picker cannot show.
    let mut bytes = value.map(|part| (part.clamp(0.0, 1.0) * 255.0).round() as u8);
    if widget::color_edit(ui, label, &mut bytes) {
        *value = bytes.map(|byte| f32::from(byte) / 255.0);
    }
}

/// The picture of a set for the graphics card. A picture that holds only an opacity is white; a set without picture is a soft round
/// spot.
fn gpu_texture(ctx: &egui::Context, place: usize, look: &preview::Look) -> egui::TextureHandle {
    let (width, height, mut rgba) = match &look.picture {
        Some(picture) => (picture.width.max(1), picture.height.max(1), picture.rgba.clone()),
        None => {
            let mut rgba = Vec::with_capacity(64 * 64 * 4);
            for y in 0..64 {
                for x in 0..64 {
                    let (dx, dy) = ((x as f32 + 0.5) / 32.0 - 1.0, (y as f32 + 0.5) / 32.0 - 1.0);
                    let soft = (1.0 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
                    rgba.extend_from_slice(&[255, 255, 255, (soft * 255.0) as u8]);
                }
            }
            (64, 64, rgba)
        }
    };
    if rgba.chunks_exact(4).all(|pixel| pixel[..3] == [0, 0, 0]) {
        rgba.chunks_exact_mut(4).for_each(|pixel| pixel[..3].fill(255));
    }
    let wrap = if look.wrap.contains(&2) { egui::TextureWrapMode::Repeat } else if look.wrap.contains(&3) { egui::TextureWrapMode::MirroredRepeat } else { egui::TextureWrapMode::ClampToEdge };
    let options = egui::TextureOptions { wrap_mode: wrap, ..egui::TextureOptions::LINEAR };
    gen6_ui::textures::load(ctx, format!("effect_set_{place}"), egui::ColorImage::from_rgba_unmultiplied([width, height], &rgba), options)
}

/// Draws the rectangles of the particles in `rect`, in their order, on a dark background. A set that adds its light (the destination
/// factor is one) is added to what is behind it; the others are mixed with their opacity.
fn paint_quads(ui: &mut egui::Ui, rect: egui::Rect, quads: &[preview::Quad], looks: &[preview::Look], textures: &[egui::TextureHandle]) {
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, egui::Rounding::ZERO, egui::Color32::from_rgb(24, 26, 34));
    let mut mesh: Option<egui::Mesh> = None;
    for quad in quads {
        let (Some(look), Some(texture)) = (looks.get(quad.group), textures.get(quad.group)) else { continue };
        if mesh.as_ref().is_some_and(|m| m.texture_id != texture.id()) {
            painter.add(egui::Shape::mesh(mesh.take().unwrap_or_default()));
        }
        let mesh = mesh.get_or_insert_with(|| egui::Mesh::with_texture(texture.id()));
        let [r, g, b, a] = quad.color;
        let additive = look.state.blend && look.state.color_destination == 1;
        let to_byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let color = egui::Color32::from_rgba_premultiplied(to_byte(r * a), to_byte(g * a), to_byte(b * a), if additive { 0 } else { to_byte(a) });
        let first = mesh.vertices.len() as u32;
        for (corner, uv) in quad.corners.iter().zip(&quad.uv) {
            let pos = egui::pos2(rect.min.x + corner[0] * rect.width(), rect.min.y + corner[1] * rect.height());
            mesh.vertices.push(egui::epaint::Vertex { pos, uv: egui::pos2(uv[0], uv[1]), color });
        }
        mesh.indices.extend_from_slice(&[first, first + 1, first + 2, first, first + 2, first + 3]);
    }
    if let Some(mesh) = mesh {
        painter.add(egui::Shape::mesh(mesh));
    }
}

fn particles_card(ui: &mut egui::Ui, effect: &mut Effect, group: usize, title: &str) {
    let mut color_curve = effect.color(group);
    let mut alpha_curve = effect.alpha(group);
    let mut size = effect.size(group);
    let mut life = effect.life(group);
    let mut capacity = effect.capacity(group);
    let one_life = effect.life_is_one_number(group);
    let mut mixed = effect.material_colors(group);
    let m0 = mixed.clone();
    let (c0, a0, s0, l0, k0) = (color_curve.clone(), alpha_curve.clone(), size.clone(), life, capacity);
    widget::card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(widget::title(title));
            widget::help(ui, "The bar shows the color and the transparency of a particle, from its birth (left) to its end (right).");
        });
        life_strip(ui, color_curve.as_ref(), alpha_curve.as_ref());
        egui::Grid::new(("effect_particles", group)).num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
            if let Some(curve) = color_curve.as_mut() {
                if curve.fixed {
                    color_row(ui, "Color", &mut curve.middle);
                    curve.start = curve.middle;
                    curve.end = curve.middle;
                    ui.end_row();
                } else {
                    color_row(ui, "Color at the birth", &mut curve.start);
                    ui.end_row();
                    color_row(ui, "Color in the middle", &mut curve.middle);
                    ui.end_row();
                    color_row(ui, "Color at the end", &mut curve.end);
                    ui.end_row();
                    ui.label("Middle color from");
                    ui.horizontal(|ui| {
                        number(ui, &mut curve.in_time, 0.01, 0.0, 1.0);
                        ui.label(widget::hint("to"));
                        number(ui, &mut curve.out_time, 0.01, 0.0, 1.0);
                        widget::help(ui, "Parts of the life of the particle, from 0 to 1.");
                    });
                    ui.end_row();
                }
            } else {
                ui.label("Color");
                ui.label(widget::hint("A curve of the file"));
                ui.end_row();
            }
            for (place, (_, value)) in mixed.iter_mut().enumerate() {
                let label = if place == 0 { "Picture color".to_string() } else { format!("Picture color {}", place + 1) };
                color_row(ui, &label, value);
                ui.end_row();
            }
            if let Some(curve) = alpha_curve.as_mut() {
                if curve.fixed {
                    ui.label("Opacity");
                    number(ui, &mut curve.peak, 0.01, 0.0, 1.0);
                    curve.start = curve.peak;
                    curve.end = curve.peak;
                    ui.end_row();
                } else {
                    ui.label("Opacity at the birth");
                    number(ui, &mut curve.start, 0.01, 0.0, 1.0);
                    ui.end_row();
                    ui.label("Opacity at the peak");
                    number(ui, &mut curve.peak, 0.01, 0.0, 1.0);
                    ui.end_row();
                    ui.label("Opacity at the end");
                    number(ui, &mut curve.end, 0.01, 0.0, 1.0);
                    ui.end_row();
                    ui.label("Peak from");
                    ui.horizontal(|ui| {
                        number(ui, &mut curve.in_time, 0.01, 0.0, 1.0);
                        ui.label(widget::hint("to"));
                        number(ui, &mut curve.out_time, 0.01, 0.0, 1.0);
                    });
                    ui.end_row();
                }
            }
            if let Some(curve) = size.as_mut() {
                let fixed = curve.fixed;
                let labels: &[&str] = if fixed { &["Size"] } else { &["Size at the birth", "Size in the middle", "Size at the end"] };
                for (place, label) in labels.iter().enumerate() {
                    let value = match (fixed, place) {
                        (true, _) | (false, 1) => &mut curve.middle,
                        (false, 0) => &mut curve.start,
                        _ => &mut curve.end,
                    };
                    ui.label(*label);
                    ui.horizontal(|ui| {
                        for (axis, part) in ["X", "Y", "Z"].iter().zip(value.iter_mut()) {
                            ui.label(widget::hint(axis));
                            ui.add(egui::DragValue::new(part).speed(0.05));
                        }
                    });
                    ui.end_row();
                }
                if fixed {
                    curve.start = curve.middle;
                    curve.end = curve.middle;
                }
            }
            if let Some((shortest, longest)) = life.as_mut() {
                ui.label("Life of a particle");
                ui.horizontal(|ui| {
                    if one_life {
                        number(ui, longest, 0.5, 0.0, 100_000.0);
                        *shortest = *longest;
                    } else {
                        number(ui, shortest, 0.5, 0.0, 100_000.0);
                        ui.label(widget::hint("to"));
                        number(ui, longest, 0.5, 0.0, 100_000.0);
                    }
                    ui.label(widget::hint("frames"));
                });
                ui.end_row();
            }
            if let Some(count) = capacity.as_mut() {
                ui.label("Most particles at once").on_hover_text("The most particles of this set that the effect shows at the same time. A new particle waits for a place: the preview follows this number.");
                widget::spin(ui, count, 1.0, 100_000.0);
                ui.end_row();
            }
        });
    });
    if color_curve != c0 {
        if let Some(curve) = &color_curve {
            effect.set_color(group, curve);
        }
    }
    if alpha_curve != a0 {
        if let Some(curve) = &alpha_curve {
            effect.set_alpha(group, curve);
        }
    }
    if size != s0 {
        if let Some(curve) = &size {
            effect.set_size(group, curve);
        }
    }
    if life != l0 {
        if let Some((shortest, longest)) = life {
            effect.set_life(group, shortest, longest);
        }
    }
    if capacity != k0 {
        if let Some(count) = capacity {
            effect.set_capacity(group, count);
        }
    }
    for (&(colour, value), &(_, old)) in mixed.iter().zip(&m0) {
        if value != old {
            effect.set_material_color(group, colour, value);
        }
    }
}

impl Module for EffectPage {
    fn save_changes(&mut self, _ctx: &egui::Context, session: &mut Session) {
        if let Some(sd) = session.sd.as_ref() {
            self.save(sd);
        }
    }

    fn unsaved(&self) -> bool {
        self.dirty()
    }

    fn title(&self) -> &str {
        self.source.title
    }

    fn icon(&self) -> &str {
        "💫"
    }

    fn entry(&self) -> Option<usize> {
        Some(self.file)
    }

    fn show_entry(&mut self, entry: usize) {
        self.choose(entry);
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        self.show(ui, session, true);
    }
}

impl EffectPage {
    /// Draws the page. `heading` is false when another page holds this one.
    pub fn show(&mut self, ui: &mut egui::Ui, session: &mut Session, heading: bool) {
        self.show_with(ui, session, heading, &mut |_| {});
    }

    /// Like `show`, with something that the caller draws under the buttons.
    pub fn show_with(&mut self, ui: &mut egui::Ui, session: &mut Session, heading: bool, under: &mut dyn FnMut(&mut egui::Ui)) {
        self.retired.tick(ui.ctx());
        if heading {
            ui.heading(self.source.title);
        }
        let Some(dump) = session.dump.as_ref() else {
            widget::missing_card(ui, session.missing().unwrap_or("Choose the dump of the game on the Home page."));
            return;
        };
        let root = dump.root().to_path_buf();
        if self.root.as_deref() != Some(root.as_path()) {
            self.root = Some(root);
            self.open(dump);
        }
        if let Some(message) = &self.error {
            ui.label(egui::RichText::new(message).color(color::ROSE));
            return;
        }
        if self.effect.is_none() && self.status.is_none() {
            self.load(session.sd.as_ref());
        }
        self.tool_bar(ui, session);
        under(ui);
        ui.add_space(8.0);
        let room = ui.available_size();
        if room.x >= TWO_COLUMNS {
            // The preview stays in sight at the left, while the settings scroll at the right.
            let left = (room.x * 0.36).clamp(340.0, PREVIEW_SIDE as f32 + 22.0).floor();
            let height = room.y.min(ui.ctx().screen_rect().height());
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(egui::vec2(left, height), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                    ui.set_width(left);
                    egui::ScrollArea::vertical().id_salt("effect_view_side").auto_shrink([false, false]).show(ui, |ui| {
                        self.preview_card(ui);
                        self.pictures(ui);
                    });
                });
                ui.vertical(|ui| {
                    egui::ScrollArea::vertical().id_salt("effect_page").auto_shrink([false, false]).show(ui, |ui| self.layers(ui));
                });
            });
        } else {
            egui::ScrollArea::vertical().id_salt("effect_page").auto_shrink([false, false]).show(ui, |ui| {
                self.preview_card(ui);
                self.pictures(ui);
                self.layers(ui);
            });
        }
        // Ctrl+Z, Ctrl+Y and the buttons on the open effect. A drag is one step: nothing while the mouse button is down.
        if !ui.input(|i| i.pointer.any_down()) && self.history.track(ui, self.file as u64, &mut self.effect) {
            let count = self.effect.as_ref().map_or(0, |effect| effect.layer_count());
            self.layer = self.layer.min(count.saturating_sub(1));
            self.forget_textures();
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// With the dump: a layer takes another shape without changing the size of the file or the bytes around the shape, a set never shows
    /// more particles than its capacity, and a layer that is removed makes no particle.
    #[test]
    fn the_shape_the_capacity_and_the_removed_layer_work() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        let garc = Garc::open(&dump.archive(ARCHIVE)).unwrap();
        // Fire Spin: the effects 719 and 720, or 371 and 372 in X and Y.
        let fire_spin = if dump.game().is_x_y() { 371 } else { 719 };
        let bytes = garc.first_file_decompressed(fire_spin).unwrap();
        let mut effect = Effect::parse(&bytes).unwrap();
        let layer = (0..effect.layer_count()).find(|&layer| matches!(effect.form_kind(layer), Some(FormKind::Cylinder | FormKind::Sphere | FormKind::Disc))).expect("a layer with a shape that has numbers");
        let kind = effect.form_kind(layer).unwrap();
        let choices = effect.form_choices(layer);
        assert!(choices.len() > 1, "{kind:?} can become another shape");
        let other = *choices.iter().find(|choice| **choice != kind && **choice != FormKind::Point).unwrap();
        let before = effect.bytes().to_vec();
        effect.set_form_kind(layer, other);
        assert_eq!(effect.form_kind(layer), Some(other));
        assert_eq!(effect.bytes().len(), before.len(), "the file keeps its size");
        // Only the bytes of the shape changed.
        let changed: Vec<usize> = effect.bytes().iter().zip(&before).enumerate().filter(|(_, (a, b))| a != b).map(|(at, _)| at).collect();
        let (first, last) = (changed[0], *changed.last().unwrap());
        assert!(last - first < 0x30, "the change stays in the shape: {first:#x} to {last:#x}");
        // The new shape has usual numbers, and the bytes are a good effect.
        assert!(effect.form_values(layer).iter().any(|(field, values)| field.name == "Size" && values[0] == 1.0));
        assert!(Effect::parse(effect.bytes()).is_ok());
        // The shape that the file had stays a choice: a shape can change back.
        assert!(effect.form_choices(layer).contains(&kind));

        // The capacity: a set with room for one particle shows one particle at a time.
        let mut effect = Effect::parse(&bytes).unwrap();
        let layer = 0;
        let group = effect.group_of(layer).expect("the first layer has a set");
        effect.set_capacity(group, 1);
        let end = preview::length(&effect) as u32;
        for frame in 0..end {
            let shown = preview::particles_at(&effect, frame as f32).iter().filter(|p| p.group == group).count();
            assert!(shown <= 1, "{shown} particles at the frame {frame}");
        }

        // A layer that is removed makes no particle.
        let mut emission = effect.emission(layer);
        emission.ratio = 0.0;
        emission.ratio_random = 0.0;
        emission.infinite = false;
        emission.span = 0;
        effect.set_emission(layer, &emission);
        let group = effect.group_of(layer).unwrap();
        assert!((0..end).all(|frame| preview::particles_at(&effect, frame as f32).iter().all(|p| p.group != group)));
    }

    /// With the dump: a new effect is a file after the ones of the archive. The page lists it, and the next one comes after it.
    #[test]
    fn a_new_effect_is_a_file_after_the_ones_of_the_game() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let folder = std::env::temp_dir().join(format!("gen6_effect_new_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open_with(&folder.to_string_lossy(), Some(folder.join("work"))).unwrap();
        let session = Session { dump: Some(Dump::open(&root).unwrap()), sd: Some(sd.clone()), focus_page: true, ..Session::default() };
        let mut page = EffectPage::default();
        page.open(session.dump.as_ref().unwrap());
        let count = page.garc.as_ref().unwrap().file_count();
        assert_eq!(page.next_new_effect(), count);
        let source = page.garc.as_ref().unwrap().first_file_decompressed(1).unwrap();
        sd.write(&path(count), &gen6_core::lz::compress_lz11(&source)).unwrap();
        page.read_new_files(&session);
        assert_eq!(page.extra, vec![(count, format!("New effect {count}"))]);
        assert_eq!(page.next_new_effect(), count + 1);
        // The file is an effect like the others.
        page.file = count;
        page.load(Some(&sd));
        assert!(page.effect.is_some(), "{:?}", page.status);
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// With the dump: the page opens an effect, a change is saved on the SD card, read back, and reset.
    #[test]
    fn an_effect_is_edited_saved_and_reset() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let folder = std::env::temp_dir().join(format!("gen6_effect_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open_with(&folder.to_string_lossy(), Some(folder.join("work"))).unwrap();
        let mut session = Session { dump: Some(Dump::open(&root).unwrap()), sd: Some(sd), focus_page: true, ..Session::default() };
        let mut page = EffectPage::default();
        let ctx = egui::Context::default();
        for _ in 0..3 {
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, &mut session));
            });
        }
        assert!(page.effect.as_ref().is_some_and(|e| e.layer_count() > 0), "the effect is open");
        let moved: Vec<usize> = page.effect.as_ref().unwrap().bytes().iter().zip(&page.baseline).enumerate().filter(|(_, (a, b))| a != b).map(|(at, _)| at).collect();
        assert!(moved.is_empty(), "the page changed the file by itself at {moved:x?}");
        let mut emission = page.effect.as_ref().unwrap().emission(0);
        emission.ratio += 2.0;
        page.effect.as_mut().unwrap().set_emission(0, &emission);
        assert!(page.dirty());
        // Ctrl+Z and Ctrl+Y on the change.
        for (input, undone) in [(Default::default(), false), (gen6_ui::history::test_keys(egui::Key::Z), true), (gen6_ui::history::test_keys(egui::Key::Y), false)] {
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, &mut session));
            });
            assert_eq!(!page.dirty(), undone);
        }
        page.save(session.sd.as_ref().unwrap());
        assert!(!page.dirty());
        assert!(session.sd.as_ref().unwrap().read("effect/index.bin").is_some(), "the list of the files is written");
        page.effect = None;
        page.status = None;
        page.load(session.sd.as_ref());
        assert_eq!(page.effect.as_ref().unwrap().emission(0), emission);
        page.reset(session.sd.as_ref().unwrap());
        assert!(!page.dirty());
        assert_ne!(page.effect.as_ref().unwrap().emission(0), emission);
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// With the dump of the game: with the keys alone, the button of the layers adds a layer, and Ctrl+Z takes it away.
    #[test]
    fn the_keys_add_a_layer() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let mut session = Session { dump: Some(Dump::open(&root).unwrap()), focus_page: true, ..Session::default() };
        let mut page = EffectPage::default();
        let ctx = egui::Context::default();
        // Gives true when the widget that has the keys holds the text of the button.
        // The page takes the keys only when it opens, as in the application.
        let mut opening = 3;
        let mut frame = |page: &mut EffectPage, input: egui::RawInput| -> bool {
            session.focus_page = opening > 0;
            opening -= i32::from(opening > 0);
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1326.0, 785.0))), ..input };
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    page.ui(ui, &mut session);
                    widget::update_navigation(ui);
                });
            });
            let button = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "+ Add a layer" => Some(text.pos + text.galley.size() / 2.0),
                _ => None,
            });
            let active = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("gen6_active_widget"))).and_then(|id| ctx.read_response(id));
            button.zip(active).is_some_and(|(at, active)| active.rect.contains(at) && active.rect.width() < 200.0)
        };
        let key = |key: egui::Key| egui::RawInput { events: vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }], ..Default::default() };
        for _ in 0..3 {
            frame(&mut page, Default::default());
        }
        let layers = page.effect.as_ref().unwrap().layer_count();
        let mut found = false;
        // Ctrl and the arrows go from widget to widget. Enter is only pressed when the button has the keys.
        let go = |key: egui::Key| egui::RawInput { events: vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::CTRL }], modifiers: egui::Modifiers::CTRL, ..Default::default() };
        let mut steps = vec![egui::Key::ArrowRight; 8];
        steps.extend([egui::Key::ArrowDown, egui::Key::ArrowLeft, egui::Key::ArrowLeft]);
        'search: for _ in 0..6 {
            for step in &steps {
                frame(&mut page, go(*step));
                if frame(&mut page, Default::default()) {
                    found = true;
                    break 'search;
                }
            }
        }
        assert!(found, "the keys reach the button");
        frame(&mut page, key(egui::Key::Enter));
        frame(&mut page, Default::default());
        assert_eq!(page.effect.as_ref().unwrap().layer_count(), layers + 1, "{:?}", page.status);
        assert_eq!(page.layer, layers, "the new layer is shown");
        frame(&mut page, gen6_ui::history::test_keys(egui::Key::Z));
        assert_eq!(page.effect.as_ref().unwrap().layer_count(), layers);
    }

    /// With the dump of the game: a screen effect opens on the view of the top screen, the keys change the view, and the
    /// file does not change.
    #[test]
    fn a_screen_effect_opens_on_the_top_screen() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let mut session = Session { dump: Some(Dump::open(&root).unwrap()), focus_page: true, ..Session::default() };
        let mut page = EffectPage::default();
        let ctx = egui::Context::default();
        let mut frame = |page: &mut EffectPage, keys: &[egui::Key]| {
            let events = keys.iter().map(|&key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }).collect();
            let _ = ctx.run(egui::RawInput { events, ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    page.ui(ui, &mut session);
                    // The app moves the keys between the widgets after the page.
                    widget::update_navigation(ui);
                });
            });
        };
        frame(&mut page, &[]);
        // The effect of the screen has another number in X and Y, which is not known: they open the first effect only.
        let screen: &[(usize, _)] = if gen6_core::game::Game::current().is_x_y() { &[(0, FREE)] } else { &[(464, SCREEN), (0, FREE)] };
        for &(file, mode) in screen {
            page.file = file;
            page.effect = None;
            page.load(None);
            // The picture is drawn by a thread: the frames go on until it is there.
            for _ in 0..400 {
                frame(&mut page, &[]);
                if page.view.texture.is_some() || page.view.gpu.is_some() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert_eq!(page.view.mode, mode, "the effect {file}");
            assert!((page.view.texture.is_some() || page.view.gpu.is_some()) && !page.dirty());
        }
        // The arrows go down to the tabs of the view, and left to the view of the top screen.
        let mut changed = false;
        for _ in 0..30 {
            frame(&mut page, &[egui::Key::ArrowLeft]);
            frame(&mut page, &[]);
            if page.view.mode == SCREEN {
                changed = true;
                break;
            }
            frame(&mut page, &[egui::Key::ArrowDown]);
            frame(&mut page, &[]);
        }
        assert!(changed && !page.dirty(), "the view is chosen with the keys");
    }

    /// With the dump of the game: the page shows an effect with child particles and material colors, and does not change
    /// the file by itself. Only the keyboard is used to reach a number of the cards.
    #[test]
    fn the_cards_of_the_child_particles_do_not_change_the_file() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let mut session = Session { dump: Some(Dump::open(&root).unwrap()), focus_page: true, ..Session::default() };
        let mut page = EffectPage::default();
        let ctx = egui::Context::default();
        let mut frame = |page: &mut EffectPage, input: egui::RawInput| {
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| page.ui(ui, &mut session));
                });
            });
        };
        frame(&mut page, Default::default());
        // The thunder 337 makes child particles, and its materials have colors. X and Y take the first effect that makes some.
        let with_children = |effect: &Effect| (0..effect.layer_count()).any(|layer| !effect.child_groups(effect.group_of(layer).unwrap()).is_empty());
        page.file = if gen6_core::game::Game::current().is_x_y() {
            let garc = Garc::open(&Dump::open(&root).unwrap().archive(ARCHIVE)).unwrap();
            (0..garc.file_count()).find(|&id| garc.first_file_decompressed(id).and_then(|bytes| Effect::parse(&bytes).ok()).is_some_and(|effect| with_children(&effect))).expect("an effect with child particles")
        } else {
            337
        };
        page.effect = None;
        page.load(None);
        let effect = page.effect.as_ref().expect("the effect is open");
        assert!((0..effect.layer_count()).any(|layer| !effect.child_groups(effect.group_of(layer).unwrap()).is_empty()));
        for layer in 0..effect.layer_count() {
            page.layer = layer;
            for _ in 0..3 {
                frame(&mut page, Default::default());
            }
            // The Tab key goes through the controls of the page.
            for _ in 0..60 {
                let tab = egui::Event::Key { key: egui::Key::Tab, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() };
                frame(&mut page, egui::RawInput { events: vec![tab], ..Default::default() });
            }
            assert!(!page.dirty(), "the page changed the file by itself (layer {layer})");
        }
    }

    /// A pack gets a new first part: another size moves the other parts on a multiple of 128 bytes and keeps them as they are.
    #[test]
    fn a_pack_gets_a_new_first_part() {
        let mut pack = Vec::new();
        pack.extend_from_slice(b"WE");
        pack.extend_from_slice(&3u16.to_le_bytes());
        for offset in [128u32, 256, 384, 512] {
            pack.extend_from_slice(&offset.to_le_bytes());
        }
        pack.resize(128, 0);
        for part in 0..3u8 {
            pack.extend(std::iter::repeat(part + 1).take(128));
        }
        assert_eq!(pack_parts(&pack).unwrap(), vec![(128, 256), (256, 384), (384, 512)]);
        // The same size: only the bytes of the part change.
        let same = with_first_part(&pack, &[9; 128]).unwrap();
        assert_eq!(same.len(), pack.len());
        assert_eq!(&same[128..256], &[9u8; 128][..]);
        assert_eq!(&same[256..], &pack[256..]);
        // A longer part: the parts after it move.
        let longer = with_first_part(&pack, &[7; 200]).unwrap();
        assert_eq!(pack_parts(&longer).unwrap(), vec![(128, 384), (384, 512), (512, 640)]);
        assert!(longer[384..512].iter().all(|b| *b == 2) && longer[512..640].iter().all(|b| *b == 3));
        // A shorter part.
        let shorter = with_first_part(&pack, &[5; 40]).unwrap();
        assert_eq!(pack_parts(&shorter).unwrap(), vec![(128, 256), (256, 384), (384, 512)]);
        assert_eq!(&shorter[128..168], &[5u8; 40][..]);
    }
}

/// Writes bytes in a file that the user chooses. Gives what happened, or `None` when the user closed the window.
fn export_bytes(title: &str, name: &str, filter: (&str, &[&str]), bytes: &[u8]) -> Option<(bool, String)> {
    let path = gen6_ui::dialog::FileDialog::new().set_title(title).set_file_name(name).add_filter(filter.0, filter.1).save_file()?;
    Some(match std::fs::write(&path, bytes) {
        Ok(()) => (true, format!("Exported to {}.", path.display())),
        Err(e) => (false, format!("{}: {e}", path.display())),
    })
}

/// Reads a file that the user chooses (decompressed when it is compressed like the files of the game).
fn import_bytes(title: &str, filter: (&str, &[&str])) -> Option<Result<Vec<u8>, String>> {
    let path = gen6_ui::dialog::FileDialog::new().set_title(title).add_filter(filter.0, filter.1).pick_file()?;
    Some(std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display())).map(|b| if gen6_core::lz::is_compressed(&b) { gen6_core::lz::decompress(&b).unwrap_or(b) } else { b }))
}
