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

//! The Choreography page: the steps of the choreography of a move, on a timeline.
//!
//! The choreographies are the files of the archive 34 of the romfs. The page reads one, shows its steps as bars on a timeline (one row for each
//! step, the frames from left to right), and edits the parameters of a step with the right widget for each one: a number, a switch, a
//! menu of names. A file that the user changes goes on the SD card (`choreography/<number>.bin`, not compressed, as in the archive: the game freezes on a compressed one) and the plugin
//! reads it instead of the file of the game. See `move_choreography.rs` for the format and `schema.rs` for the meaning of the bytes.

pub mod added;
mod demo;
mod link;
mod move_choreography;
mod placement;
mod resources;
mod schema;
pub mod variants;
mod xy;

pub use link::{new_effect_names, set_new_effect_name, animations, create as create_for_move, Start, Template, TEMPLATES, file_of_move, has_file as has_move_file, path_of_file, read as read_move_choreography, remove as remove_for_move, request_file, write as write_move_choreography};
pub use placement::{screen_placements, ScreenPlacement};

/// Reads a cutscene of the game (a file of the archive 162) with the steps of the cutscenes.
pub fn parse_cutscene(bytes: &[u8]) -> Result<MoveChoreography, String> {
    let _mode = demo::Mode::enter(true);
    MoveChoreography::parse(bytes)
}

/// The types of steps of the choreographies of the moves, or of the cutscenes.
pub fn kinds_of(cutscene: bool) -> &'static [StepKind] {
    let _mode = demo::Mode::enter(cutscene);
    move_choreography::kinds()
}

/// The names of the cutscenes of the game (the files of the archive 162).
pub use demo::FILE_NAMES as SEQUENCE_NAMES;

/// The names of the effects (the particle files): the number of the file and its name.
pub use xy::effect_names;

/// The format of a choreography and the meaning of its steps.
pub use move_choreography::{kind_of, MoveChoreography, Step, Value, FILE_HEADER, STEP_HEADER};
pub use schema::{Param, ParamKind, StepKind, ENUMS, FILE_LABELS, KINDS};

use gen6_core::{Dump, Garc, SdCard};
use gen6_ui::picker::{picker, Group};
use gen6_ui::theme::color;
use gen6_ui::{egui, focus, widget, Module, Session};

/// The file of the choreography of the move 1 is the file after this one. The move `n` has the file `file_of_no_move() + n`.
pub fn file_of_no_move() -> usize {
    if gen6_core::game::Game::current().is_x_y() {
        116
    } else {
        119
    }
}

/// The choreography that a viewer shows, as the page has it (with the changes that are not saved).
pub struct Shown<'a> {
    /// The number of its file.
    pub file: usize,
    pub choreography: &'a MoveChoreography,
    /// The step that the user chose on the timeline.
    pub selected: Option<usize>,
    /// The name of a file that a type of step takes.
    pub name: &'a dyn Fn(u16, usize) -> Option<String>,
}

/// What shows a choreography as the game plays it. The application gives one to the page.
pub trait Viewer {
    /// Draws the viewer and its controls.
    fn ui(&mut self, ui: &mut egui::Ui, session: &Session, shown: Shown<'_>);
    /// The frame that is shown: the page marks it on the timeline.
    fn frame(&self) -> i32;
    /// Shows a frame, and stops the movement.
    fn go_to(&mut self, frame: i32);
    /// The names of the characters that the steps show.
    fn people(&self, _dump: &Dump) -> People {
        People::default()
    }
    /// Draws the buttons for the file of a step: export, import, and the characters of the maps. Gives what the page must do.
    fn file_tools(&mut self, _ui: &mut egui::Ui, _session: &Session, _shown: FileTools<'_>) -> Option<FileOrder> {
        None
    }
}

/// The step whose file the buttons are for.
pub struct FileTools<'a> {
    pub steps: &'a [Step],
    pub place: usize,
    /// The characters of the maps.
    pub characters: &'a [(i32, String)],
    pub added: &'a [added::Added],
}

/// What the buttons of the file of a step ask.
pub enum FileOrder {
    /// A message for the user: true when the work is done.
    Say(bool, String),
    /// The step takes this file. A model that no step moves also gets this motion.
    Take { file: usize, motion: Option<usize> },
}

/// The names of the characters that the steps of a cutscene show, by the number of their model.
#[derive(Default)]
pub struct People {
    /// The characters of the overworld.
    pub characters: Vec<(i32, String)>,
    /// The Trainers with a 3D model in the battles.
    pub trainers: Vec<(i32, String)>,
}

/// The key of the memory of the window where the Effect page leaves the new effects, for the menus of the steps.
pub const NEW_EFFECTS: &str = "choreography_new_effects";

/// The archive of the choreographies of the moves.
const ARCHIVE: usize = 34;
/// The archive of the particle effects.
const EFFECT_ARCHIVE: usize = 31;
/// The folder of the SD card.
const FOLDER: &str = "choreography";
/// The width of the names of the steps, at the left of the timeline.
const LABEL_WIDTH: f32 = 110.0;
/// The height of a row of the timeline.
const ROW: f32 = 22.0;
/// From this width of the page, the preview goes at the left of the steps.
const TWO_COLUMNS: f32 = 1100.0;

/// The page.
pub struct Choreography {
    /// The window of the button Reset.
    reset_open: bool,
    /// The file that the user chose while the open choreography had changes that were not saved: the window asks first.
    pending_file: Option<usize>,
    garc: Option<Garc>,
    root: Option<std::path::PathBuf>,
    error: Option<String>,
    /// The name of each file of the archive.
    names: Vec<String>,
    /// The sound effects of the game, for the menu of a sound.
    sounds: Vec<(i32, usize, String)>,
    /// The sound effects of the sound archive of the dump, with their names.
    effect_sounds: Vec<gen6_music::sound_names::EffectSound>,
    /// The names of the moves that the lists were made with (see `live::generation`).
    names_generation: u64,
    file: usize,
    choreography: Option<MoveChoreography>,
    /// The bytes of the file as they were loaded or saved: to know what changed.
    baseline: Vec<u8>,
    selected: Option<usize>,
    /// The width of a frame on the timeline, in points.
    zoom: f32,
    status: Option<(bool, String)>,
    /// The kind of the step that "Add a step" makes.
    new_kind: u16,
    /// Undo and redo of the open choreography.
    history: gen6_ui::history::History<Option<MoveChoreography>>,
    /// What plays the choreography, above the timeline.
    viewer: Option<Box<dyn Viewer>>,
    /// The step that was chosen when the timeline was last drawn: the list scrolls to a new one.
    shown_step: Option<usize>,
    /// The first and the last frame of the cut.
    cut_frames: (i32, i32),
    /// The files of the choreographies of the new moves: the number of the file and its name. Read again when the files change.
    extra: Vec<(usize, String)>,
    /// The choreographies of a move for a species. Read with `extra`.
    species_variants: Vec<variants::Variant>,
    extra_for: Option<u64>,
    /// The number of effects that the archive of the game has: a file after them is a new effect of the studio.
    effect_count: usize,
    /// The new effects: the number and the name, for the menus of the steps.
    new_effects: Vec<(i32, String)>,
    /// The window of the button New, when it is open.
    new_window: Option<NewChoreography>,
    /// The window of the button "Start from a template", when it is open.
    template_window: Option<link::Start>,
    /// True for the page of the cutscenes of the game, false for the choreographies of the moves.
    demo: bool,
    /// The names of the files that the steps of the cutscenes use, and the musics of the game.
    resources: resources::Reading,
    musics: Vec<(u32, String)>,
    people: People,
    /// The files that the user added, and the number of changes of the files of the studio when they were read.
    added: Vec<added::Added>,
    added_for: Option<u64>,
}

/// The choices of the window that makes a choreography for a new move.
struct NewChoreography {
    /// The new move that the choreography is for.
    id: usize,
    /// What the choreography starts from.
    start: link::Start,
    /// 0: a new move, 1: a move for a species.
    kind: usize,
    /// For a species: the move, the species, and the form (0 for all the forms, else the form plus 1).
    move_id: usize,
    species: usize,
    form: usize,
    /// The species whose forms were counted, and the number of its forms.
    forms: (usize, usize),
}

impl Default for Choreography {
    fn default() -> Self {
        Choreography { reset_open: false, garc: None, root: None, error: None, names: Vec::new(), sounds: Vec::new(), effect_sounds: Vec::new(), names_generation: 0, file: file_of_no_move() + 1, choreography: None, baseline: Vec::new(), selected: None, zoom: 6.0, status: None, new_kind: 1, pending_file: None, history: Default::default(), viewer: None, shown_step: None, cut_frames: (0, 0), extra: Vec::new(), species_variants: Vec::new(), extra_for: None, effect_count: 0, new_effects: Vec::new(), new_window: None, template_window: None, demo: false, resources: Default::default(), musics: Vec::new(), people: People::default(), added: Vec::new(), added_for: None }
    }
}

/// The folder of the SD card for the files of a page.
fn folder_of(demo: bool) -> &'static str {
    if demo { demo::FOLDER } else { FOLDER }
}

/// The name of a choreography of a move for a species, in the menu of the files.
fn variant_label(variant: &variants::Variant) -> String {
    let form = variant.form.map_or_else(String::new, |form| format!(", form {form}"));
    format!("{} for {}{form}", gen6_species_base::live::move_name(variant.move_id), gen6_species_base::species_name(variant.species))
}

/// The number of forms of a species: the ones of the game and of the packs.
fn forms_of(session: &Session, species: usize) -> usize {
    let game = session.dump.as_ref().and_then(|dump| Garc::open(&dump.archive(gen6_species_base::ARCHIVE)).ok()).and_then(|garc| gen6_species_base::game_data(&garc, species, 0)).map_or(1, |data| usize::from(data.total_form_count));
    gen6_species_base::extras::form_count(species, game)
}

/// The first word of the name of a type of step: its family ("Effect Spawn" and "Model: show" have the words Effect and Model).
fn family_word(name: &str) -> &str {
    name.split([' ', ':']).next().unwrap_or("")
}

/// The tracks of the timeline, from the top: what a step acts on.
const TRACKS: &[&str] = &["Pokémon", "Characters", "Camera", "Effects", "Models", "Sounds", "Screen", "Other"];

/// The track of a step, from the name of its type.
fn track_of(name: &str) -> &'static str {
    // "3D sound: play" is a sound, "3D: depth" is about the picture.
    if name.starts_with("3D sound") {
        return "Sounds";
    }
    match family_word(name) {
        "Pokemon" | "Pokémon" => "Pokémon",
        "Character" | "Trainer" => "Characters",
        "Camera" => "Camera",
        "Effect" | "Particles" | "Light" => "Effects",
        "Model" | "Debris" | "Sky" | "Poké" => "Models",
        "Sound" | "Sound3d" | "Music" => "Sounds",
        "Overlay" | "Screen" | "Backdrop" | "Logo" | "3D" | "Picture" | "Text" => "Screen",
        _ => "Other",
    }
}

/// A row of the timeline: a track and the steps on this row, none over another.
struct Lane {
    track: &'static str,
    /// True for the first row of a track: it shows the name of the track.
    first: bool,
    steps: Vec<usize>,
}

/// The rows of the timeline for the steps of a choreography: each track has as many rows as it needs so that no bar covers another.
fn lanes_of(steps: &[move_choreography::Step]) -> Vec<Lane> {
    let mut lanes = Vec::new();
    for &track in TRACKS {
        // For each row of the track: the last frame that its bars reach, and the steps.
        let mut rows: Vec<(i32, Vec<usize>)> = Vec::new();
        for (place, step) in steps.iter().enumerate() {
            let name = move_choreography::kind_of(step.kind).map_or("", |kind| kind.name);
            if track_of(name) != track {
                continue;
            }
            let end = step.end.max(step.start);
            match rows.iter_mut().find(|(last, _)| *last < step.start) {
                Some((last, list)) => {
                    *last = end;
                    list.push(place);
                }
                None => rows.push((end, vec![place])),
            }
        }
        for (at, (_, list)) in rows.into_iter().enumerate() {
            lanes.push(Lane { track, first: at == 0, steps: list });
        }
    }
    lanes
}

/// What a mouse drag on a bar does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Grip {
    /// The whole step moves.
    Move,
    /// The first frame moves.
    Start,
    /// The last frame moves.
    End,
}

/// The room, in points, at each side of a bar that still holds its edge.
const EDGE_OUTSIDE: f32 = 4.0;

/// What a drag that starts at `x` holds, for a bar from `left` to `right`: an edge near an end (inside or just outside the
/// bar), else the whole bar. A very short bar is held whole from inside, and by its ends from just outside.
fn grip_at(left: f32, right: f32, x: f32) -> Grip {
    let width = right - left;
    let inside = if width < 12.0 { 0.0 } else { (width / 3.0).min(8.0) };
    if x < left + inside {
        Grip::Start
    } else if x > right - inside {
        Grip::End
    } else {
        Grip::Move
    }
}

/// A drag that is on: the step, what the mouse holds, the frames of the step when the drag started, and where the mouse was.
#[derive(Clone, Copy, Debug)]
struct Grab {
    place: usize,
    grip: Grip,
    start: i32,
    end: i32,
    x: f32,
}

/// The frames of a step after a drag of `delta` frames: a step that moves keeps its length, a first frame stops at the last one,
/// and a last frame stops at the first one.
fn dragged(grip: Grip, start: i32, end: i32, delta: i32) -> (i32, i32) {
    let last = end.max(start);
    match grip {
        Grip::Move => {
            let delta = delta.max(-start);
            (start + delta, end + delta)
        }
        Grip::Start => ((start + delta).clamp(0, last), end),
        Grip::End => (start, (end + delta).max(start)),
    }
}

/// The color of a step on the timeline, by the family of its type (the first word of the name).
fn family_color(name: &str) -> egui::Color32 {
    match family_word(name) {
        "Pokemon" | "Pokémon" | "Trainer" | "Character" => color::ACCENT,
        "Camera" => egui::Color32::from_rgb(14, 165, 233),
        "Effect" | "Particles" | "Light" => color::amber(),
        "Model" | "Debris" | "Sky" => egui::Color32::from_rgb(168, 85, 247),
        "Sound" | "Sound3d" | "Music" => color::TEAL,
        "Overlay" | "Screen" | "Backdrop" | "Logo" | "3D" | "Picture" | "Text" => egui::Color32::from_rgb(236, 72, 153),
        _ => color::muted(),
    }
}

/// The label of a choreography file. The label of a move has the name that the move has now.
fn file_label(file: usize) -> String {
    // The labels are the ones of the files of Omega Ruby and Alpha Sapphire. X and Y have the same moves, 3 files before.
    let first = file_of_no_move();
    let at = if first == 119 { Some(file) } else { (file > first && file <= first + 617).then_some(file + 119 - first) };
    let label = at.and_then(|at| schema::FILE_LABELS.get(at)).copied().unwrap_or("Choreography");
    let number = file.saturating_sub(first);
    if let Some(game) = number.checked_sub(1).and_then(|at| gen6_species_base::MOVE_NAMES.get(at)) {
        // The label is the name of the move, sometimes with a word between brackets after it.
        if let Some(rest) = label.strip_prefix(*game).filter(|rest| rest.is_empty() || rest.starts_with(" (")) {
            return format!("{}{rest}", gen6_species_base::live::move_name(number));
        }
    }
    label.to_string()
}

/// The name of a resource.
fn asset_name(list: &[(i32, &'static str)], value: i32) -> String {
    list.iter().find(|(number, _)| *number == value).map_or_else(|| format!("Unknown ({value})"), |(_, name)| name.to_string())
}

fn asset_list(kind: &str) -> &'static [(i32, &'static str)] {
    match kind {
        "effect" => xy::effect_names(),
        "model" => xy::model_names(),
        _ => schema::LAYOUT_NAMES,
    }
}

/// A menu of the names of a list of numbers.
fn named_menu(ui: &mut egui::Ui, id: &str, value: &mut i32, entries: &[(i32, String)], width: f32) {
    let shown = entries.iter().find(|(number, _)| number == value).map_or_else(|| gen6_ui::picker::numbered(*value, gen6_ui::picker::max_of(entries.iter().map(|(n, _)| *n)), "Unknown"), |(number, name)| gen6_ui::picker::numbered(number, gen6_ui::picker::max_of(entries.iter().map(|(n, _)| *n)), name));
    // The menu works with the places of the list: the numbers can be big.
    let mut place = entries.iter().position(|(number, _)| number == value).map_or(u16::MAX, |at| at as u16);
    let changed = picker(ui, id, &shown, width, &mut place, None, || vec![Group { title: String::new(), entries: entries.iter().enumerate().take(u16::MAX as usize).map(|(at, (number, name))| (at as u16, gen6_ui::picker::numbered(number, gen6_ui::picker::max_of(entries.iter().map(|(n, _)| *n)), name))).collect() }]);
    if changed {
        if let Some((number, _)) = entries.get(place as usize) {
            *value = *number;
        }
    }
}

impl Choreography {
    /// The page of the cutscenes of the game: the opening, the title screen, the truck, the evolution, the hatching, the trades... It has the
    /// timeline of the choreographies, with the steps of the cutscenes.
    pub fn cutscenes() -> Self {
        Choreography { demo: true, file: 7, ..Default::default() }
    }

    /// The page of the cutscenes with a viewer that plays them.
    pub fn cutscenes_with_viewer(viewer: Box<dyn Viewer>) -> Self {
        Choreography { viewer: Some(viewer), ..Choreography::cutscenes() }
    }

    /// Where the file of a choreography is on the SD card.
    fn path(&self, file: usize) -> String {
        format!("{}/{file}.bin", folder_of(self.demo))
    }

    /// The archive that the page reads.
    fn archive(&self) -> usize {
        if self.demo { demo::ARCHIVE } else { ARCHIVE }
    }

    /// The page with a viewer that plays the choreography.
    pub fn with_viewer(viewer: Box<dyn Viewer>) -> Self {
        Choreography { viewer: Some(viewer), ..Default::default() }
    }

    fn open(&mut self, dump: &Dump) {
        self.error = None;
        match Garc::open(&dump.archive(self.archive())) {
            Ok(garc) => {
                self.garc = Some(garc);
                self.effect_sounds = gen6_music::sound_names::effects(&dump.root().join("sound"));
                if self.demo {
                    self.resources = resources::Reading::start(dump);
                    self.people = self.viewer.as_ref().map(|viewer| viewer.people(dump)).unwrap_or_default();
                    self.musics = gen6_music::musics(&dump.root().join("sound"));
                }
                self.make_names();
            }
            Err(message) => self.error = Some(message),
        }
        self.effect_count = Garc::open(&dump.archive(EFFECT_ARCHIVE)).map_or(0, |garc| garc.file_count());
        self.extra_for = None;
        self.choreography = None;
        self.history.clear();
    }

    /// Makes the names of the files and of the sounds, with the names that the moves have now.
    fn make_names(&mut self) {
        self.names_generation = gen6_species_base::live::generation();
        let Some(garc) = self.garc.as_ref() else { return };
        // The menu counts from 1: the name at the place n is the one of the file n + 1.
        if self.demo {
            self.sounds = self.effect_sounds.iter().map(|sound| (sound.id as i32, sound.kind, sound.name.clone())).collect();
            // The first file of the sequences is the number 0.
            self.names = (0..garc.file_count()).map(|file| demo::file_name(file).map_or_else(|| format!("Cutscene {file}"), str::to_string)).collect();
            return;
        }
        self.names = (1..garc.file_count()).map(file_label).collect();
        self.sounds = sounds_of(garc, &self.names, &self.effect_sounds);
    }

    /// Reads the open choreography: the SD card first, then the game.
    fn load(&mut self, sd: Option<&SdCard>) {
        let Some(garc) = self.garc.as_ref() else { return };
        let bytes = sd.and_then(|sd| sd.read(&self.path(self.file))).map(|b| if gen6_core::lz::is_compressed(&b) { gen6_core::lz::decompress(&b).unwrap_or_default() } else { b }).or_else(|| garc.first_file_decompressed(self.file));
        match bytes.map(|b| (MoveChoreography::parse(&b), b)) {
            Some((Ok(choreography), bytes)) => {
                self.choreography = Some(choreography);
                self.baseline = bytes;
                self.selected = None;
                self.status = None;
            }
            Some((Err(message), _)) => {
                self.choreography = None;
                self.status = Some((false, message));
            }
            None => {
                self.choreography = None;
                self.status = Some((false, "This choreography is not in the archive.".to_string()));
            }
        }
    }

    fn dirty(&self) -> bool {
        self.choreography.as_ref().is_some_and(|s| s.to_bytes() != self.baseline)
    }

    fn save(&mut self, sd: &SdCard) {
        let Some(choreography) = self.choreography.as_mut() else { return };
        choreography.fit_header();
        let bytes = choreography.to_bytes();
        // The files of the game are not compressed, and the plugin gives the file of the card to the game as it is.
        let result = sd.write(&self.path(self.file), &bytes);
        match result {
            Ok(_) => {
                self.baseline = bytes;
                self.status = Some((true, "Saved.".to_string()));
            }
            Err(message) => self.status = Some((false, message)),
        }
    }

    fn reset(&mut self, sd: &SdCard) {
        match sd.remove(&self.path(self.file)) {
            Ok(_) => {
                self.load(Some(sd));
                self.status = Some((true, "The choreography of the game is back.".to_string()));
            }
            Err(message) => self.status = Some((false, message)),
        }
    }

    fn reset_variant(&mut self, sd: &SdCard, dump: &Dump, variant: variants::Variant) {
        let result = variants::of_move(sd, dump, variant.move_id).and_then(|mut choreography| {
            choreography.fit_header();
            sd.write(&self.path(variant.file), &choreography.to_bytes()).map(|_| ())
        });
        match result {
            Ok(()) => {
                self.load(Some(sd));
                self.status = Some((true, "The choreography is the one of the move again.".to_string()));
            }
            Err(message) => self.status = Some((false, message)),
        }
    }

    fn tool_bar(&mut self, ui: &mut egui::Ui, session: &Session) {
        if let Some(file) = self.pending_file {
            let what = format!("the choreography {}", self.file);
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
        let from_card = session.sd.as_ref().is_some_and(|sd| sd.read(&self.path(self.file)).is_some());
        if !self.demo {
            self.read_new_files(session);
        }
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(NEW_EFFECTS), self.new_effects.clone()));
        widget::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                // The files of the archive, then the files of the new moves.
                let count = self.names.len();
                // A move with a choreography for a species is marked.
                let marked: Vec<String> = self.names.iter().enumerate().map(|(at, name)| if !self.demo && self.species_variants.iter().any(|v| link::file_of_move(v.move_id) == at + 1) { format!("{name}  ·  species variants") } else { name.clone() }).collect();
                let mut names: Vec<&str> = marked.iter().map(String::as_str).collect();
                names.extend(self.extra.iter().map(|(_, label)| label.as_str()));
                // The place in the menu counts from 1: it is the number of the file for the choreographies, and one more for the sequences.
                let shift = usize::from(self.demo);
                let mut place = if self.file + shift <= count { self.file + shift } else { self.extra.iter().position(|(file, _)| *file == self.file).map_or(self.file, |at| count + 1 + at) };
                gen6_species_base::searchable_picker(ui, "choreography_file", &mut place, &names, 320.0);
                let file = if place <= count { place - shift.min(place) } else { self.extra.get(place - count - 1).map_or(place, |(file, _)| *file) };
                if file != self.file && place >= 1 && place <= names.len() {
                    if dirty {
                        // The changes of the open file would be lost: the window asks first.
                        self.pending_file = Some(file);
                    } else {
                        self.file = file;
                        self.load(session.sd.as_ref());
                    }
                }
                let has_card = session.sd.is_some();
                let notes = widget::ActionNotes { new: "Makes the choreography of a new move, or another choreography of a move for a species.", delete: "Removes this choreography of a species: the move plays its own again.", ..Default::default() };
                let variant = self.species_variants.iter().find(|v| !self.demo && v.file == self.file).copied();
                let clicks = widget::action_bar(ui, widget::ActionBar { new: (!self.demo).then_some(("+ New", has_card)), delete: variant.map(|_| has_card), export: Some(self.choreography.is_some()), import: Some(true), reset: Some(has_card && from_card), notes, ..Default::default() });
                if clicks.new {
                    // The variant of a species starts with the move that is open.
                    let open_move = self.file.saturating_sub(file_of_no_move());
                    let known = open_move >= 1 && open_move <= gen6_species_base::live::moves().len();
                    let move_id = variant.map_or(if known { open_move } else { 1 }, |v| v.move_id);
                    self.new_window = Some(NewChoreography { id: 0, start: link::Start::default(), kind: 0, move_id, species: 25, form: 0, forms: (0, 0) });
                }
                if let (true, Some(sd), Some(variant)) = (clicks.delete, session.sd.as_ref(), variant) {
                    match variants::delete(sd, variant.file) {
                        Ok(()) => {
                            self.file = link::file_of_move(variant.move_id);
                            self.extra_for = None;
                            self.load(Some(sd));
                            self.history.clear();
                            self.status = Some((true, "The choreography of the species is removed.".to_string()));
                        }
                        Err(message) => self.status = Some((false, message)),
                    }
                }
                self.history.buttons(ui, self.choreography.is_some());
                if clicks.export {
                    if let Some(choreography) = self.choreography.as_ref() {
                        self.status = export_bytes("Export the choreography", &format!("choreography_{}.bin", self.file), ("Choreography", &["bin"]), &choreography.to_bytes()).or(self.status.take());
                    }
                }
                if clicks.import {
                    match import_bytes("Import a choreography", ("Choreography", &["bin"])) {
                        Some(Ok(bytes)) => match MoveChoreography::parse(&bytes) {
                            Ok(choreography) => {
                                self.choreography = Some(choreography);
                                self.selected = None;
                                self.status = Some((true, "Imported.".to_string()));
                            }
                            Err(message) => self.status = Some((false, format!("This file is not a choreography: {message}"))),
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
                ui.label(egui::RichText::new("The SD card is not chosen: you can look at the choreographies, but nothing can be saved.").color(color::amber()));
            }
            if let Some((good, message)) = &self.status {
                ui.label(egui::RichText::new(message).color(if *good { color::GREEN } else { color::ROSE }));
            }
        });
        self.new_window(ui.ctx(), session);
        self.template_window(ui.ctx());
        if widget::reset_window(ui.ctx(), &mut self.reset_open, &format!("The choreography {}", self.file), &mut []) {
            if let Some(sd) = session.sd.as_ref() {
                match (self.species_variants.iter().find(|v| !self.demo && v.file == self.file).copied(), session.dump.as_ref()) {
                    // A choreography of a species starts again from the one of the move.
                    (Some(variant), Some(dump)) => self.reset_variant(sd, dump, variant),
                    _ => self.reset(sd),
                }
            }
        }
    }

    /// Reads the files of the new moves again when the files of the studio changed. The effects of the new files go in the menus of the
    /// steps.
    fn read_new_files(&mut self, session: &Session) {
        let Some(sd) = session.sd.as_ref() else { return };
        let stamp = gen6_core::change_count();
        if self.extra_for == Some(stamp) {
            return;
        }
        self.extra_for = Some(stamp);
        let mut extra: Vec<(usize, String)> = gen6_core::custom_item::moves(sd).into_iter().filter(|new| link::has_file(sd, new.id)).map(|new| (link::file_of_move(new.id), format!("New move {}: {}", new.id, new.name))).collect();
        extra.sort_unstable_by_key(|(file, _)| *file);
        // The choreographies of a move for a species: their files come after the others.
        gen6_species_base::extras::refresh(Some(sd));
        let mut species_variants = variants::read(sd);
        species_variants.sort_unstable_by_key(|v| v.file);
        extra.extend(species_variants.iter().map(|v| (v.file, variant_label(v))));
        self.species_variants = species_variants;
        self.extra = extra;
        // The effects that the Effect page made: the files after the ones of the game.
        let mut effects: Vec<i32> = sd.files_in("effect").iter().filter_map(|file| file.strip_prefix("effect/")?.strip_suffix(".bin")?.parse::<i32>().ok()).filter(|&number| number as usize >= self.effect_count).collect();
        effects.sort_unstable();
        let names = link::new_effect_names(sd);
        self.new_effects = effects.into_iter().map(|number| (number, names.iter().find(|(known, _)| *known == number as usize).map_or_else(|| format!("New effect {number}"), |(_, name)| name.clone()))).collect();
    }

    /// The window of the button "Start from a template": the steps of the open choreography are replaced by the ones of the choice.
    fn template_window(&mut self, ctx: &egui::Context) {
        let Some(mut start) = self.template_window.take() else { return };
        let (mut open, mut apply, mut cancel) = (true, false, false);
        egui::Window::new("Start from a template").open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)).show(ctx, |ui| {
            ui.label(widget::hint("The steps of the open choreography are replaced. Ctrl+Z brings them back."));
            ui.add_space(6.0);
            start.ui(ui, "choreography_template");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                apply = widget::button_styled(ui, egui::RichText::new("Use it").color(color::WHITE), Some(color::ACCENT));
                cancel = widget::button(ui, "Cancel");
            });
        });
        if apply {
            let steps = match start.source() {
                None => Ok(MoveChoreography::empty()),
                Some(game_move) => self.garc.as_ref().and_then(|garc| garc.first_file_decompressed(link::file_of_move(game_move))).ok_or_else(|| format!("The move {game_move} has no choreography in the game.")).and_then(|bytes| MoveChoreography::parse(&bytes)),
            };
            match steps {
                Ok(choreography) => {
                    self.choreography = Some(choreography);
                    self.selected = None;
                    self.status = Some((true, "The steps are replaced. Change them.".to_string()));
                }
                Err(message) => self.status = Some((false, message)),
            }
        } else if open && !cancel {
            self.template_window = Some(start);
        }
    }

    /// The window of the button New: the new move, and where its choreography starts from.
    fn new_window(&mut self, ctx: &egui::Context, session: &Session) {
        let Some(mut window) = self.new_window.take() else { return };
        let Some(sd) = session.sd.as_ref() else { return };
        // The new moves that have no choreography yet.
        let moves: Vec<(usize, String)> = gen6_core::custom_item::moves(sd).into_iter().filter(|new| !link::has_file(sd, new.id)).map(|new| (new.id, format!("{}  ·  {}", new.name, new.id))).collect();
        if window.id == 0 {
            window.id = moves.first().map_or(0, |(id, _)| *id);
        }
        let (mut open, mut make, mut cancel) = (true, false, false);
        egui::Window::new("New choreography").open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)).show(ctx, |ui| {
            let kinds = ["A new move", "A move for a species"];
            egui::Grid::new("choreography_new").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                ui.label("For");
                let combo = gen6_ui::menu::ComboBox::from_id_salt("choreography_new_kind").selected_text(kinds[window.kind]).width(240.0).show_ui(ui, |ui| {
                    for (at, name) in kinds.iter().enumerate() {
                        gen6_ui::widget::menu_value(ui, &mut window.kind, at, *name);
                    }
                });
                gen6_ui::focus::combo_arrows(ui, &combo.response, &mut window.kind, &[0, 1]);
                ui.end_row();
                if window.kind == 0 {
                    if moves.is_empty() {
                        return;
                    }
                    ui.label("The new move");
                    let shown = moves.iter().find(|(id, _)| *id == window.id).map_or_else(String::new, |(id, name)| gen6_ui::picker::numbered(id, gen6_ui::picker::max_of(moves.iter().map(|(id, _)| *id)), name));
                    let combo = gen6_ui::menu::ComboBox::from_id_salt("choreography_new_move").selected_text(shown).width(240.0).show_ui(ui, |ui| {
                        for (id, name) in &moves {
                            gen6_ui::widget::menu_value(ui, &mut window.id, *id, &gen6_ui::picker::numbered(id, gen6_ui::picker::max_of(moves.iter().map(|(id, _)| *id)), name));
                        }
                    });
                    let ids: Vec<_> = moves.iter().map(|(id, _)| *id).collect();
                    gen6_ui::focus::combo_arrows(ui, &combo.response, &mut window.id, &ids);
                    ui.end_row();
                    ui.label("Starts from");
                    window.start.ui(ui, "choreography_new");
                    ui.end_row();
                } else {
                    ui.label("The move");
                    let mut move_id = window.move_id as u16;
                    if gen6_species_base::move_menu(ui, "choreography_variant_move", &mut move_id, 240.0) {
                        window.move_id = usize::from(move_id);
                    }
                    ui.end_row();
                    ui.label("The species");
                    let mut pair = (window.species, 0);
                    if gen6_species_base::pokemon_menu(ui, "choreography_variant_species", &mut pair, 240.0, true) {
                        window.species = pair.0;
                    }
                    ui.end_row();
                    if window.forms.0 != window.species {
                        window.forms = (window.species, forms_of(session, window.species));
                        window.form = 0;
                    }
                    ui.label("The form");
                    let label = |form: usize| form.checked_sub(1).map_or_else(|| "All the forms".to_string(), |form| format!("Form {form}"));
                    let combo = gen6_ui::menu::ComboBox::from_id_salt("choreography_variant_form").selected_text(label(window.form)).width(240.0).show_ui(ui, |ui| {
                        for form in 0..=window.forms.1 {
                            gen6_ui::widget::menu_value(ui, &mut window.form, form, &label(form));
                        }
                    });
                    let forms: Vec<usize> = (0..=window.forms.1).collect();
                    gen6_ui::focus::combo_arrows(ui, &combo.response, &mut window.form, &forms);
                    ui.end_row();
                }
            });
            ui.add_space(4.0);
            if window.kind == 1 {
                ui.label(widget::hint("A copy of the choreography of the move. The game plays it when the attacker is of this species."));
            } else if moves.is_empty() {
                ui.label("Every new move has its choreography, or there is no new move yet. Make a new move on the Move page first.");
            } else {
                ui.label(widget::hint("The game plays this file for the move. Start from a template: it works at once, then change its effects and sounds."));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let ready = if window.kind == 0 { !moves.is_empty() } else { window.move_id >= 1 && window.species >= 1 };
                make = ui.add_enabled_ui(ready, |ui| widget::button_styled(ui, egui::RichText::new("Make it").color(color::WHITE), Some(color::ACCENT))).inner;
                cancel = widget::button(ui, "Cancel");
            });
        });
        if make {
            let result = if window.kind == 0 {
                link::create(sd, session.dump.as_ref(), window.id, window.start.source()).map(|()| link::file_of_move(window.id))
            } else {
                session.dump.as_ref().ok_or_else(|| "Choose the dump of the game on the Home page.".to_string()).and_then(|dump| variants::create(sd, dump, window.move_id, window.species, window.form.checked_sub(1)))
            };
            match result {
                Ok(file) => {
                    // The new file is open, and the lists know it.
                    self.file = file;
                    self.extra_for = None;
                    self.load(Some(sd));
                    self.history.clear();
                    self.status = Some((true, "The choreography is made. Change its steps: the game plays it for the move.".to_string()));
                }
                Err(message) => self.status = Some((false, message)),
            }
        } else if open && !cancel {
            self.new_window = Some(window);
        }
    }

    /// The timeline: a row for each step, with a bar from its first to its last frame. With the keys, Up and Down choose
    /// a step, and Left and Right move the frame of the viewer.
    fn timeline(&mut self, ui: &mut egui::Ui) {
        self.move_step_with_keys(ui);
        let Some(choreography) = self.choreography.as_ref() else { return };
        let length = choreography.length().max(choreography.last_frame()).max(30);
        let width = length as f32 * self.zoom + 40.0;
        let frame = self.viewer.as_ref().map(|viewer| viewer.frame());
        let mut go_to = None;
        // What the bars ask: a new first and last frame for a step, and the step that the mouse let go.
        let mut edit: Option<(usize, i32, i32)> = None;
        let mut released: Option<usize> = None;
        let (mut ask_template, mut ask_clear) = (false, false);
        widget::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(widget::title("Timeline"));
                ui.label(widget::hint(&format!("{} steps, {} frames ({:.1} s)", choreography.steps.len(), length, length as f32 / 30.0)));
                widget::decimal(ui, &mut self.zoom, 0.5, 2.0..=16.0).on_hover_text("The width of a frame on the timeline.");
                ui.label(widget::hint("Zoom"));
                if !self.demo {
                    let (response, clicked) = widget::button_response(ui, "Start from a template", None);
                    response.on_hover_text("Replaces the steps by the ones of a template: an attack, a status move... Ctrl+Z brings the old steps back.");
                    ask_template = clicked;
                }
                ask_clear = widget::confirm_button(ui, "Clear all", "Click again to clear");
            });
            ui.add_space(4.0);
            let steps = choreography.steps.clone();
            // Half of the room at most: the settings of the chosen step stay in sight under the timeline.
            let lanes = lanes_of(&steps);
            // A timeline has room for its rows, and never less than the room of a video editor: the keys reach it from the top bar.
            let height = (lanes.len() as f32 * ROW + 24.0).max(360.0).min((ui.ctx().screen_rect().height() * 0.42).clamp(180.0, 420.0));
            let keys = egui::Id::new("choreography_timeline_keys");
            let mut moved = false;
            let grab_key = egui::Id::new("choreography_grab");
            let area = egui::ScrollArea::both().id_salt("choreography_timeline").max_height(height + 8.0).auto_shrink([false, true]).show(ui, |ui| {
                // The area has the whole room of the timeline, with empty tracks under the last row, like a video editor.
                let (rect, _) = ui.allocate_exact_size(egui::vec2(LABEL_WIDTH + width, (lanes.len() as f32 * ROW + 20.0).max(height - 8.0)), egui::Sense::hover());
                // The frames at the top: a click or a drag shows one.
                let ruler = egui::Rect::from_min_size(rect.min + egui::vec2(LABEL_WIDTH, 0.0), egui::vec2(width, 18.0));
                let scrub = ui.interact(ruler, ui.id().with("choreography_ruler"), egui::Sense::click_and_drag());
                if let Some(at) = scrub.interact_pointer_pos().filter(|_| scrub.clicked() || scrub.dragged()) {
                    go_to = Some((((at.x - ruler.left()) / self.zoom).round() as i32).clamp(0, length));
                    widget::set_active_id(ui, keys);
                }
                if focus::focus(ui, keys, rect.intersect(ui.clip_rect()), false, true, None) {
                    ui.ctx().data_mut(|d| d.insert_temp(keys.with("handles_left"), true));
                    if let Some(place) = focus::stepped(self.selected.unwrap_or(0), focus::steps(ui, false), steps.len()) {
                        self.selected = Some(place);
                    } else if self.selected.is_none() && !steps.is_empty() {
                        self.selected = Some(0);
                    }
                    let step = focus::steps(ui, true);
                    if let Some(frame) = frame.filter(|_| step != 0) {
                        go_to = Some((frame + step as i32).clamp(0, length));
                    }
                }
                moved = self.selected != self.shown_step;
                let painter = ui.painter_at(rect);
                let origin = rect.min + egui::vec2(LABEL_WIDTH, 0.0);
                // The ruler: a mark each ten frames, a number each thirty (one second).
                for frame in (0..=length).step_by(10) {
                    let x = origin.x + frame as f32 * self.zoom;
                    painter.line_segment([egui::pos2(x, rect.top() + 16.0), egui::pos2(x, rect.bottom())], egui::Stroke::new(1.0_f32, if frame % 30 == 0 { color::border() } else { color::surface_strong() }));
                    if frame % 30 == 0 {
                        painter.text(egui::pos2(x + 2.0, rect.top()), egui::Align2::LEFT_TOP, frame.to_string(), egui::FontId::proportional(11.0), color::muted());
                    }
                }
                for (row_at, lane) in lanes.iter().enumerate() {
                    let top = rect.top() + 20.0 + row_at as f32 * ROW;
                    let row = egui::Rect::from_min_size(egui::pos2(rect.left(), top), egui::vec2(LABEL_WIDTH + width, ROW));
                    if lane.first {
                        painter.line_segment([egui::pos2(rect.left(), top), egui::pos2(row.right(), top)], egui::Stroke::new(1.0_f32, color::border()));
                        painter.text(egui::pos2(rect.left() + 4.0, top + ROW / 2.0), egui::Align2::LEFT_CENTER, lane.track, egui::FontId::proportional(12.5), color::text());
                    }
                    for &place in &lane.steps {
                        let step = &steps[place];
                        let name = move_choreography::kind_of(step.kind).map_or(format!("Step {}", step.kind), |k| k.name.to_string());
                        let chosen = self.selected == Some(place);
                        let (x0, x1) = (origin.x + step.start as f32 * self.zoom, origin.x + step.end.max(step.start) as f32 * self.zoom);
                        let bar = egui::Rect::from_min_max(egui::pos2(x0, top + 3.0), egui::pos2(x1.max(x0 + 4.0), top + ROW - 3.0));
                        // The edges are also held from just outside the bar.
                        let hit = bar.expand2(egui::vec2(EDGE_OUTSIDE, 0.0));
                        let response = ui.interact(hit, ui.id().with(("choreography_bar", place)), egui::Sense::click_and_drag());
                        let held = ui.data(|d| d.get_temp::<Grab>(grab_key)).filter(|grab| grab.place == place);
                        if let Some(at) = response.hover_pos() {
                            ui.ctx().set_cursor_icon(match held.map_or_else(|| grip_at(bar.left(), bar.right(), at.x), |grab| grab.grip) {
                                Grip::Move => egui::CursorIcon::Grab,
                                _ => egui::CursorIcon::ResizeHorizontal,
                            });
                        }
                        if response.drag_started() {
                            // A drag is known after the mouse moved: what it holds is under the place of the press.
                            if let Some(at) = ui.input(|i| i.pointer.press_origin()).or(response.interact_pointer_pos()) {
                                ui.data_mut(|d| d.insert_temp(grab_key, Grab { place, grip: grip_at(bar.left(), bar.right(), at.x), start: step.start, end: step.end, x: at.x }));
                                self.selected = Some(place);
                                widget::set_active_id(ui, keys);
                            }
                        }
                        let grab = ui.data(|d| d.get_temp::<Grab>(grab_key)).filter(|grab| grab.place == place);
                        if let (Some(grab), true, Some(at)) = (grab, response.dragged(), response.interact_pointer_pos()) {
                            let delta = ((at.x - grab.x) / self.zoom).round() as i32;
                            let (start, end) = dragged(grab.grip, grab.start, grab.end, delta);
                            if (start, end) != (step.start, step.end) {
                                edit = Some((place, start, end));
                            }
                        }
                        if response.drag_stopped() {
                            released = Some(place);
                            ui.data_mut(|d| d.remove::<Grab>(grab_key));
                        }
                        if response.clicked() {
                            self.selected = Some(place);
                            widget::set_active_id(ui, keys);
                        }
                        let colour = family_color(&name).gamma_multiply(if step.condition != 0 { 0.55 } else { 1.0 });
                        painter.rect_filled(bar, 3.0, colour);
                        if chosen {
                            painter.rect_stroke(bar.expand(1.0), 3.0, egui::Stroke::new(2.0_f32, color::text()));
                        }
                        #[cfg(test)]
                        if chosen {
                            ui.data_mut(|d| d.insert_temp(egui::Id::new("choreography_chosen_bar"), bar));
                        }
                        // The ends of the bar show where to hold it to stretch it.
                        if bar.width() >= 16.0 && (chosen || response.hovered()) {
                            for x in [bar.left() + 2.5, bar.right() - 2.5] {
                                painter.line_segment([egui::pos2(x, bar.top() + 4.0), egui::pos2(x, bar.bottom() - 4.0)], egui::Stroke::new(2.0_f32, egui::Color32::from_white_alpha(170)));
                            }
                        }
                        // The name of the step, without the word of its track.
                        let short = name.split_once(' ').map_or(name.as_str(), |(_, rest)| rest);
                        painter.with_clip_rect(bar).text(egui::pos2(bar.left() + 8.0, bar.center().y), egui::Align2::LEFT_CENTER, short, egui::FontId::proportional(11.5), egui::Color32::WHITE);
                        let label = if step.group != 0 { format!("{name}  (object {})\nFrames {} to {}", step.group, step.start, step.end) } else { format!("{name}\nFrames {} to {}", step.start, step.end) };
                        let response = response.on_hover_text(label);
                        widget::scroll_to_chosen(ui, &response, moved && self.selected == Some(place));
                    }
                }
                // The frame that the viewer shows.
                if let Some(frame) = frame {
                    let x = origin.x + frame.max(0) as f32 * self.zoom;
                    painter.line_segment([egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())], egui::Stroke::new(2.0_f32, color::ROSE));
                }
            });
            let _ = area;
            self.shown_step = self.selected;
        });
        if ask_template {
            self.template_window = Some(link::Start::default());
        }
        if ask_clear {
            if let Some(choreography) = self.choreography.as_mut() {
                let count = choreography.steps.len();
                choreography.steps.clear();
                self.selected = None;
                self.status = Some((true, format!("The timeline is clear: {count} step(s) went. Ctrl+Z brings them back.")));
            }
        }
        if let Some(choreography) = self.choreography.as_mut() {
            if let Some((place, start, end)) = edit.filter(|(place, ..)| *place < choreography.steps.len()) {
                choreography.steps[place].start = start;
                choreography.steps[place].end = end;
            }
            // The steps stay in the order of their first frames when the mouse lets go: the game reads them in that order.
            if let Some(place) = released.filter(|place| *place < choreography.steps.len()) {
                choreography.fit_header();
                self.selected = Some(choreography.put_in_order(place));
            }
        }
        if let (Some(frame), Some(viewer)) = (go_to, self.viewer.as_mut()) {
            viewer.go_to(frame);
        }
    }

    /// The keys that move the chosen step on the timeline: Alt and the arrows left and right move it by one frame, with Shift they move
    /// its last frame.
    fn move_step_with_keys(&mut self, ui: &egui::Ui) {
        let (Some(choreography), Some(place)) = (self.choreography.as_mut(), self.selected) else { return };
        if place >= choreography.steps.len() || !widget::page_has_focus(ui) {
            return;
        }
        let mut change = None;
        ui.input_mut(|input| {
            for (modifiers, grip) in [(egui::Modifiers::ALT | egui::Modifiers::SHIFT, Grip::End), (egui::Modifiers::ALT, Grip::Move)] {
                for (key, delta) in [(egui::Key::ArrowLeft, -1), (egui::Key::ArrowRight, 1)] {
                    if change.is_none() && input.consume_key(modifiers, key) {
                        change = Some((grip, delta));
                    }
                }
            }
        });
        if let Some((grip, delta)) = change {
            let step = &mut choreography.steps[place];
            (step.start, step.end) = dragged(grip, step.start, step.end, delta);
            choreography.fit_header();
            self.selected = Some(choreography.put_in_order(place));
        }
    }

    /// The parameters of the selected step, and the buttons to add, copy and remove steps.
    fn details(&mut self, ui: &mut egui::Ui, session: &Session) {
        let Some(choreography) = self.choreography.as_mut() else { return };
        let mut remove = None;
        let mut duplicate = None;
        let mut up = None;
        let mut down = None;
        let mut show = None;
        // The new type of the step.
        let mut retype = None;
        // The step whose first frame the user changes.
        let mut moved = None;
        let mut order = None;
        let viewer = self.viewer.is_some();
        widget::card(ui, |ui| {
            let Some(place) = self.selected.filter(|&p| p < choreography.steps.len()) else {
                ui.label(widget::hint("No step is chosen."));
                return;
            };
            let kind = move_choreography::kind_of(choreography.steps[place].kind);
            // A step changes places with a neighbor when the two stay (or come back) in the order of their first frames.
            let start = choreography.steps[place].start;
            let can_up = place > 0 && choreography.steps[place - 1].start >= start;
            let can_down = choreography.steps.get(place + 1).is_some_and(|next| next.start <= start);
            let step = &mut choreography.steps[place];
            ui.horizontal_wrapped(|ui| {
                ui.label(widget::title(kind.map_or("Unknown step", |k| k.name)));
                if let Some(command) = kind.filter(|_| demo::active()).and_then(|k| gen6_core::sequence_commands::command(k.number)) {
                    widget::help(ui, command.about);
                }
                if order_button(ui, "▲", can_up) {
                    up = Some(place);
                }
                if order_button(ui, "▼", can_down) {
                    down = Some(place);
                }
                if widget::button(ui, "Duplicate") {
                    duplicate = Some(place);
                }
                if widget::confirm_button(ui, "Remove", "Click again to remove") {
                    remove = Some(place);
                }
                if viewer && widget::button(ui, "Show its first frame") {
                    show = Some(step.start);
                }
            });
            ui.add_space(4.0);
            egui::Grid::new("choreography_step_grid").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Type");
                    widget::help(ui, "Another type keeps the frames, the object and the values that the two types have.");
                });
                let mut number = step.kind;
                let types = || vec![Group { title: String::new(), entries: move_choreography::kinds().iter().map(|k| (k.number, k.name.to_string())).collect() }];
                if picker(ui, "choreography_step_type", kind.map_or("Unknown step", |k| k.name), 340.0, &mut number, None, types) && number != step.kind {
                    retype = Some((place, number));
                }
                ui.end_row();
                ui.label("First frame");
                ui.horizontal(|ui| {
                    if widget::spin(ui, &mut step.start, 0.0, 100_000.0) {
                        moved = Some(place);
                    }
                    ui.label("Last frame");
                    widget::spin(ui, &mut step.end, 0.0, 100_000.0);
                    ui.label("Object");
                    widget::spin(ui, &mut step.group, 0.0, 65_535.0);
                    widget::help(ui, "The steps with the same number act on the same effect, model or sound.");
                });
                ui.end_row();
                ui.label("Plays when");
                let entries: Vec<(i32, String)> = if demo::active() {
                    gen6_core::sequence_commands::CUTSCENE_CONDITIONS.iter().map(|(value, name)| (*value, name.to_string())).collect()
                } else {
                    let conditions = ENUMS.iter().find(|(name, _)| *name == "StepCondition").map_or(&[][..], |(_, list)| *list);
                    conditions.iter().map(|(name, value)| (*value, name.to_string())).collect()
                };
                let mut condition = i32::from(step.condition);
                named_menu(ui, "choreography_condition", &mut condition, &entries, 280.0);
                step.condition = condition as u16;
                ui.end_row();
                if let Some(kind) = kind {
                    // A value for the makers of the game: it does nothing for the user, and the file keeps it as it is.
                    for (at, param) in kind.params.iter().enumerate().filter(|(_, param)| param.name != "debug") {
                        // The species and its form are one choice, in the menu of the Pokémon.
                        let form = kind.params.get(at + 1).filter(|next| param.name.eq_ignore_ascii_case("species") && next.name.eq_ignore_ascii_case("form"));
                        if form.is_none() && param.name.eq_ignore_ascii_case("form") && at > 0 && kind.params[at - 1].name.eq_ignore_ascii_case("species") {
                            continue;
                        }
                        if let (Some(form), Value::Int(species)) = (form, step.value(param)) {
                            ui.label("Pokémon");
                            pokemon_widget(ui, &format!("choreography_param_{place}_pokemon"), step, (param, form), species);
                            ui.end_row();
                            continue;
                        }
                        ui.horizontal(|ui| {
                            ui.label(param.name.replace('_', " "));
                            if let Some(note) = note_of(param.name) {
                                widget::help(ui, note);
                            }
                        });
                        let mut value = step.value(param);
                        let id = format!("choreography_param_{}_{}", place, param.name);
                        let changed = match (param.name, &mut value) {
                            (name, Value::Int(number)) if self.demo && resources::is_file(name) => file_widget(ui, &id, number, &self.resources, &self.added, (step.kind, param.offset), self.file),
                            ("Character", Value::Int(number)) if self.demo && !self.people.characters.is_empty() => people_widget(ui, &id, number, &self.people.characters),
                            ("Trainer model", Value::Int(number)) if self.demo && !self.people.trainers.is_empty() => people_widget(ui, &id, number, &self.people.trainers),
                            ("Music", Value::Int(music)) if self.demo => music_widget(ui, &id, music, &self.musics),
                            ("Sound", Value::Int(sound)) if self.demo => sound_widget(ui, &id, sound, &self.sounds),
                            ("sound_id", Value::Int(sound)) => sound_widget(ui, &id, sound, &self.sounds),
                            (name, Value::Vec3(parts)) if name.ends_with("color") => colour_widget(ui, parts),
                            (name, Value::Float(part)) if (name == "alpha" || name.ends_with("strength")) && (0.0..=1.0).contains(part) => ui.add(egui::Slider::new(part, 0.0..=1.0)).changed(),
                            _ => param_widget(ui, &id, param.kind, &mut value),
                        };
                        if changed {
                            step.set_value(param, &value);
                        }
                        ui.end_row();
                    }
                }
            });
            if let Some(viewer) = self.viewer.as_mut().filter(|_| self.demo) {
                order = viewer.file_tools(ui, session, FileTools { steps: &choreography.steps, place, characters: &self.people.characters, added: &self.added });
            }
        });
        match (order, self.selected) {
            (Some(FileOrder::Say(done, message)), _) => self.status = Some((done, message)),
            (Some(FileOrder::Take { file, motion }), Some(place)) => self.selected = Some(take_file(choreography, place, file, motion)),
            _ => {}
        }
        if let Some(place) = moved {
            self.selected = Some(choreography.put_in_order(place));
        }
        if let Some((place, number)) = retype {
            if let Some(step) = choreography.steps.get_mut(place) {
                change_type(step, number);
            }
        }
        if let Some(place) = remove {
            choreography.steps.remove(place);
            self.selected = None;
        }
        if let Some(place) = duplicate {
            let copy = choreography.steps[place].clone();
            choreography.steps.insert(place + 1, copy);
            self.selected = Some(place + 1);
        }
        if let Some(place) = up.filter(|&p| p > 0) {
            choreography.steps.swap(place, place - 1);
            self.selected = Some(place - 1);
        }
        if let Some(place) = down.filter(|&p| p + 1 < choreography.steps.len()) {
            choreography.steps.swap(place, place + 1);
            self.selected = Some(place + 1);
        }
        if let (Some(frame), Some(viewer)) = (show, self.viewer.as_mut()) {
            viewer.go_to(frame);
        }
    }

    /// The preview of the open choreography, when the page has one.
    fn preview(&mut self, ui: &mut egui::Ui, session: &Session) {
        if let (Some(viewer), Some(choreography)) = (self.viewer.as_mut(), self.choreography.as_ref()) {
            let resources = &self.resources;
            let added = &self.added;
            let name = |step: u16, file: usize| match added.iter().find(|own| own.number == file && step == MODEL_STEP) {
                Some(own) => Some(own.name.clone()),
                None => resources.get().map(|catalog| catalog.name(step, file)),
            };
            viewer.ui(ui, session, Shown { file: self.file, choreography, selected: self.selected, name: &name });
            ui.add_space(8.0);
        }
    }

    /// The timeline, the chosen step, and what adds and cuts.
    fn steps_view(&mut self, ui: &mut egui::Ui, session: &Session) {
        self.timeline(ui);
        ui.add_space(8.0);
        self.details(ui, session);
        self.add_bar(ui);
        self.cut_bar(ui);
    }

    /// "Cut frames": takes some frames out of the choreography.
    fn cut_bar(&mut self, ui: &mut egui::Ui) {
        let Some(choreography) = self.choreography.as_mut() else { return };
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label("Cut the frames");
            widget::help(ui, "Takes frames out: the steps that are all in them go, and what comes later comes earlier. A step that loads something can be one of them: look at the preview, and undo with Ctrl+Z.");
            widget::spin(ui, &mut self.cut_frames.0, 0.0, 100_000.0);
            ui.label("to");
            widget::spin(ui, &mut self.cut_frames.1, 0.0, 100_000.0);
            let (from, to) = self.cut_frames;
            if widget::confirm_button(ui, "Cut", "Click again to cut") && to >= from {
                let gone = choreography.cut(from, to);
                self.selected = None;
                self.status = Some((true, format!("The frames {from} to {to} are cut: {gone} step(s) went.")));
            }
        });
    }

    /// "Add a step": the kind of the step, in a menu of names grouped by family.
    fn add_bar(&mut self, ui: &mut egui::Ui) {
        let Some(choreography) = self.choreography.as_mut() else { return };
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            let shown = move_choreography::kind_of(self.new_kind).map_or("?".to_string(), |k| k.name.to_string());
            let mut value = self.new_kind;
            picker(ui, "choreography_new_kind", &shown, 300.0, &mut value, None, || {
                let mut families: Vec<(String, Vec<(u16, String)>)> = Vec::new();
                for kind in move_choreography::kinds().iter().filter(|k| k.size > 0 || !k.params.is_empty() || k.number > 0) {
                    let family = family_word(kind.name).to_string();
                    match families.iter_mut().find(|(name, _)| *name == family) {
                        Some((_, list)) => list.push((kind.number, kind.name.to_string())),
                        None => families.push((family, vec![(kind.number, kind.name.to_string())])),
                    }
                }
                families.into_iter().map(|(title, entries)| Group { title, entries }).collect()
            });
            self.new_kind = value;
            if widget::button_styled(ui, egui::RichText::new("+ Add a step").color(color::WHITE), Some(color::ACCENT)) {
                let start = self.selected.and_then(|p| choreography.steps.get(p)).map_or(0, |s| s.start);
                if let Some(step) = new_step(self.new_kind, start, &choreography.steps) {
                    choreography.steps.push(step);
                    self.selected = Some(choreography.put_in_order(choreography.steps.len() - 1));
                }
            }
        });
    }
}

/// The note for a beginner of a value of a step.
fn note_of(name: &str) -> Option<&'static str> {
    if demo::active() {
        return gen6_core::sequence_commands::value_note(name);
    }
    Some(match name {
        "who" => "The Pokémon that the step acts on: the one that uses the move (Attacker) or the one that receives it (Defender).",
        "destination" | "toward" => "The Pokémon that the movement goes to, or looks at.",
        "volume" | "start_volume" | "end_volume" => "How loud the sound is. A bigger number is louder.",
        "pan" | "start_pan" | "end_pan" => "Where the sound comes from: the left or the right speaker.",
        "pitch" | "start_pitch" | "end_pitch" => "How high the sound is: a bigger number is higher.",
        "tempo" => "How fast the sound plays.",
        "player" => "The sound player of the game that plays the sound.",
        "pan_mode" => "How the left and right place of the sound is found.",
        "mirror" => "Turns the movement over when the move goes the other way, from the opponent.",
        "color" => "The color. Click the square to choose it.",
        "start_color" => "The color at the first frame. Click the square to choose it.",
        "end_color" => "The color at the last frame. Click the square to choose it.",
        "alpha" => "The opacity: 0 shows nothing, 1 shows the whole color.",
        "start_strength" => "How much of the color shows at the first frame, from 0 to 1.",
        "end_strength" => "How much of the color shows at the last frame, from 0 to 1.",
        "material_name" => "The name of the part of the 3D model that takes the color.",
        "constant_index" => "Which of the colors of this part changes (0 to 5).",
        "model_group" => "The number of the model: the steps with the same number act on the same model.",
        "position" => "A place in the battle: X to the side, Y up, Z to the front.",
        "offset" => "A move from the place of now: X to the side, Y up, Z to the front.",
        "scale" => "The size: 1 is the size of the game.",
        "degrees" => "A turn, in degrees, around each axis.",
        "visible" => "Shows it (on) or hides it (off).",
        "enabled" => "Turns it on or off.",
        _ => return None,
    })
}

/// The text `#RRGGBB` of a color.
fn hex_of(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

/// The color of a text `#RRGGBB`, with or without the `#`.
fn hex_color(text: &str) -> Option<[u8; 3]> {
    let digits = text.trim().trim_start_matches('#');
    if digits.len() != 6 || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(digits, 16).ok()?;
    Some([(value >> 16) as u8, (value >> 8) as u8, value as u8])
}

/// A color of a step: a square that opens the color picker, then the code `#RRGGBB` for an exact color. The file has one
/// number from 0 to 1 for each part; it changes only when the user changes the color.
fn colour_widget(ui: &mut egui::Ui, parts: &mut [f32; 3]) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        let mut rgb = parts.map(|part| (part.clamp(0.0, 1.0) * 255.0).round() as u8);
        if egui::color_picker::color_edit_button_srgb(ui, &mut rgb).on_hover_text("Choose the color").changed() {
            *parts = rgb.map(|byte| f32::from(byte) / 255.0);
            changed = true;
        }
        // The text stays as typed while the box has the keys, also when it is not a whole code yet.
        let id = ui.next_auto_id();
        let mut typed = ui.data(|data| data.get_temp::<String>(id)).unwrap_or_else(|| hex_of(rgb));
        let response = ui.add(egui::TextEdit::singleline(&mut typed).font(egui::TextStyle::Monospace).char_limit(7).desired_width(70.0));
        if response.changed() {
            if let Some(rgb) = hex_color(&typed) {
                *parts = rgb.map(|byte| f32::from(byte) / 255.0);
                changed = true;
            }
        }
        if response.has_focus() {
            ui.data_mut(|data| data.insert_temp(id, typed));
        } else {
            ui.data_mut(|data| data.remove::<String>(id));
        }
    });
    changed
}

/// A sound of a step: the list of all the sound effects by their names, then a link to the page that plays, exports and replaces
/// the sound.
fn sound_widget(ui: &mut egui::Ui, id: &str, value: &mut i32, sounds: &[(i32, usize, String)]) -> bool {
    let before = *value;
    ui.horizontal(|ui| {
        let at = sounds.iter().position(|(sound, _, _)| sound == value);
        let shown = at.map_or_else(|| format!("Unknown ({value})"), |at| sounds[at].2.clone());
        // The menu works with the places of the list: the numbers are big.
        let mut place = at.map_or(u16::MAX, |at| at as u16);
        let groups = || {
            let of = |kind: usize| sounds.iter().enumerate().filter(|(_, sound)| sound.1 == kind).map(|(at, sound)| (at as u16, sound.2.clone())).collect();
            gen6_music::sound_names::KINDS.iter().enumerate().map(|(kind, title)| Group { title: title.to_string(), entries: of(kind) }).collect()
        };
        if picker(ui, id, &shown, 340.0, &mut place, None, groups) {
            if let Some(sound) = sounds.get(place as usize) {
                *value = sound.0;
            }
        }
        if let Ok(sound) = usize::try_from(*value) {
            widget::link(ui, "Music", sound);
        }
    });
    *value != before
}

/// All the sound effects for the menu: the id, the kind and the name, with the choreographies that play the sound. A sound that a
/// choreography plays and that is not in the list of the effects is at the end.
fn sounds_of(garc: &Garc, names: &[String], effects: &[gen6_music::sound_names::EffectSound]) -> Vec<(i32, usize, String)> {
    let mut found: std::collections::BTreeMap<i32, Vec<&str>> = Default::default();
    for file in 1..garc.file_count() {
        let Some(choreography) = garc.first_file_decompressed(file).and_then(|bytes| MoveChoreography::parse(&bytes).ok()) else { continue };
        let name = names.get(file - 1).map_or("Choreography", String::as_str);
        for step in &choreography.steps {
            let Some(kind) = move_choreography::kind_of(step.kind) else { continue };
            for param in kind.params.iter().filter(|param| param.name == "sound_id") {
                if let Value::Int(sound) = step.value(param) {
                    let users = found.entry(sound).or_default();
                    if !users.contains(&name) {
                        users.push(name);
                    }
                }
            }
        }
    }
    let played = |name: String, users: Option<Vec<&str>>| match users {
        Some(users) => {
            let more = if users.len() > 3 { format!(" and {} more", users.len() - 3) } else { String::new() };
            format!("{name}  ·  played by {}{more}", users.iter().take(3).copied().collect::<Vec<_>>().join(", "))
        }
        None => name,
    };
    let mut out: Vec<(i32, usize, String)> = effects
        .iter()
        .filter_map(|effect| {
            let id = i32::try_from(effect.id).ok()?;
            Some((id, effect.kind, played(effect.name.clone(), found.remove(&id))))
        })
        .collect();
    out.extend(found.into_iter().map(|(sound, users)| (sound, gen6_music::sound_names::KINDS.len() - 1, played(format!("Sound {sound}"), Some(users)))));
    out
}

/// A button that moves the chosen step up or down, off when the move would put the steps out of order.
fn order_button(ui: &mut egui::Ui, text: &str, on: bool) -> bool {
    let (response, clicked) = ui.add_enabled_ui(on, |ui| widget::button_response(ui, text, None)).inner;
    response.on_disabled_hover_text("The game reads the steps in the order of their first frames: only the steps of one frame change places.");
    // The keys press a button that is off too.
    clicked && on
}

/// The menu of the files that a value of a step takes, with their names. The files of the open cutscene come first.
fn file_widget(ui: &mut egui::Ui, id: &str, value: &mut i32, names: &resources::Reading, added: &[added::Added], (step, offset): (u16, usize), cutscene: usize) -> bool {
    let Some(catalog) = names.get() else {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        ui.label(widget::hint(&format!("#{value} (the names are being read)")));
        return false;
    };
    let ([here, other], none) = catalog.choices(step, offset, cutscene);
    // The characters of the maps are models, and their motions are animations of the bones.
    let own: Vec<usize> = added.iter().filter(|own| if own.motion.is_some() { step == JOINT_STEP } else { step == MODEL_STEP }).map(|own| own.number).collect();
    let line = |number: usize| added.iter().find(|own| own.number == number).map_or_else(|| catalog.line(step, number), |own| gen6_ui::picker::numbered(number, number, &own.name));
    let shown = usize::try_from(*value).map_or_else(|_| "No file".to_string(), line);
    // The first place of the menu is "No file".
    let mut place = usize::try_from(*value).map_or(0, |number| (number + 1).min(usize::from(u16::MAX)) as u16);
    let group = |title: &str, list: &[usize]| Group { title: title.to_string(), entries: list.iter().map(|&number| ((number + 1) as u16, line(number))).collect() };
    let changed = picker(ui, id, &shown, 340.0, &mut place, none.then_some("No file"), || {
        let mut groups = vec![group("This cutscene", &here), group("Other files", &other)];
        if !own.is_empty() {
            groups.insert(1, group("Characters of the maps", &own));
        }
        groups
    });
    if changed {
        *value = i32::from(place) - 1;
    }
    changed
}

/// The types of the steps that show a model and that move its bones.
const MODEL_STEP: u16 = 1;
const JOINT_STEP: u16 = 8;

/// Gives a file to a step. A model that no step moves gets a step with its motion too. Gives the new place of the step.
fn take_file(choreography: &mut MoveChoreography, place: usize, file: usize, motion: Option<usize>) -> usize {
    let Some(step) = choreography.steps.get_mut(place).filter(|step| step.data.len() >= 4) else { return place };
    step.data[..4].copy_from_slice(&(file as i32).to_le_bytes());
    let (start, group, condition) = (step.start, step.group, step.condition);
    let moves = choreography.steps.iter().any(|step| step.group == group && step.kind == JOINT_STEP);
    if let Some((motion, mut new)) = motion.filter(|_| !moves).and_then(|motion| Some((motion, new_step(JOINT_STEP, start, &choreography.steps)?))) {
        (new.group, new.condition) = (group, condition);
        new.data[..4].copy_from_slice(&(motion as i32).to_le_bytes());
        // It plays again and again.
        new.data[8..12].copy_from_slice(&1i32.to_le_bytes());
        choreography.steps.insert(place + 1, new);
    }
    choreography.put_in_order(place)
}

/// A new step at a frame. In a cutscene, a model and its animations start with the values that the game gives to them.
fn new_step(kind: u16, start: i32, steps: &[Step]) -> Option<Step> {
    let mut step = MoveChoreography::new_step(kind, start, start)?;
    if demo::active() && matches!(kind, MODEL_STEP | JOINT_STEP) {
        // The file is loaded before the cutscene starts.
        step.data[4..8].copy_from_slice(&1i32.to_le_bytes());
        if kind == MODEL_STEP {
            // No draw group, and a number of object that no other step has.
            step.data[8..12].copy_from_slice(&(-1i32).to_le_bytes());
            step.group = steps.iter().map(|step| step.group).filter(|&group| group < 1000).max().map_or(0, |last| last + 1);
        }
    }
    Some(step)
}

/// Gives another type to a step. The frames, the object and the condition stay, and the values that the two types have too.
fn change_type(step: &mut Step, number: u16) {
    let Some(mut new) = MoveChoreography::new_step(number, step.start, step.end) else { return };
    (new.group, new.condition) = (step.group, step.condition);
    let params = |number: u16| move_choreography::kind_of(number).map_or(&[][..], |kind| kind.params);
    for param in params(number) {
        if let Some(old) = params(step.kind).iter().find(|old| old.name == param.name && old.kind == param.kind) {
            new.set_value(param, &step.value(old));
        }
    }
    *step = new;
}

/// The menu of the characters, by their names.
fn people_widget(ui: &mut egui::Ui, id: &str, value: &mut i32, people: &[(i32, String)]) -> bool {
    let before = *value;
    named_menu(ui, id, value, people, 340.0);
    *value != before
}

/// The menu of the musics, then a link to the page that plays the music.
fn music_widget(ui: &mut egui::Ui, id: &str, value: &mut i32, musics: &[(u32, String)]) -> bool {
    let before = *value;
    ui.horizontal(|ui| {
        let at = musics.iter().position(|(music, _)| i64::from(*music) == i64::from(*value));
        let shown = at.map_or_else(|| format!("Unknown ({value})"), |at| musics[at].1.clone());
        let mut place = at.map_or(u16::MAX, |at| at as u16);
        if picker(ui, id, &shown, 340.0, &mut place, None, || vec![Group { title: String::new(), entries: musics.iter().enumerate().map(|(at, (_, name))| (at as u16, name.clone())).collect() }]) {
            if let Some((music, _)) = musics.get(usize::from(place)) {
                *value = *music as i32;
            }
        }
        if let Ok(music) = usize::try_from(*value) {
            widget::link(ui, "Music", music);
        }
    });
    *value != before
}

/// The menu of the Pokémon for the two values of a step: the species and its form.
fn pokemon_widget(ui: &mut egui::Ui, id: &str, step: &mut Step, (species, form): (&Param, &Param), number: i32) {
    let Value::Int(form_number) = step.value(form) else { return };
    let mut chosen = (usize::try_from(number).unwrap_or(0), usize::try_from(form_number).unwrap_or(0));
    if gen6_species_base::pokemon_menu(ui, id, &mut chosen, 240.0, false) {
        step.set_value(species, &Value::Int(chosen.0 as i32));
        step.set_value(form, &Value::Int(chosen.1 as i32));
    }
}

/// The widget of a parameter. Gives true when the value changed.
fn param_widget(ui: &mut egui::Ui, id: &str, kind: ParamKind, value: &mut Value) -> bool {
    match (kind, value) {
        (ParamKind::Int, Value::Int(v)) => widget::spin(ui, v, -1_000_000.0, 1_000_000.0),
        (ParamKind::Bool, Value::Bool(v)) => ui.checkbox(v, "").changed(),
        (ParamKind::Float, Value::Float(v)) => ui.add(egui::DragValue::new(v).speed(0.05)).changed(),
        (ParamKind::Vec3, Value::Vec3(v)) => {
            let mut changed = false;
            ui.horizontal(|ui| {
                for (axis, part) in ["X", "Y", "Z"].iter().zip(v.iter_mut()) {
                    ui.label(widget::hint(axis));
                    changed |= ui.add(egui::DragValue::new(part).speed(0.5)).changed();
                }
            });
            changed
        }
        (ParamKind::Text(max), Value::Text(text)) => ui.add(egui::TextEdit::singleline(text).desired_width(200.0).char_limit(max.saturating_sub(1))).changed(),
        (ParamKind::Choice(name), Value::Int(v)) => {
            let list = ENUMS.iter().find(|(n, _)| *n == name).map_or(&[][..], |(_, list)| *list);
            let entries: Vec<(i32, String)> = list.iter().map(|(label, number)| (*number, label.to_string())).collect();
            let before = *v;
            named_menu(ui, id, v, &entries, 240.0);
            *v != before
        }
        (ParamKind::List(list), Value::Int(v)) => {
            let entries: Vec<(i32, String)> = list.iter().map(|(number, label)| (*number, label.to_string())).collect();
            let before = *v;
            named_menu(ui, id, v, &entries, 240.0);
            *v != before
        }
        (ParamKind::Asset(kind), Value::Int(v)) => {
            let mut entries: Vec<(i32, String)> = asset_list(kind).iter().map(|(number, name)| (*number, name.to_string())).collect();
            if kind == "effect" {
                // The new effects that the Effect page made.
                let new: Vec<(i32, String)> = ui.data(|d| d.get_temp::<Vec<(i32, String)>>(egui::Id::new(NEW_EFFECTS))).unwrap_or_default();
                entries.extend(new);
            }
            let before = *v;
            ui.horizontal(|ui| {
                named_menu(ui, id, v, &entries, 300.0);
                if kind == "effect" && *v > 0 {
                    widget::link(ui, "Effect", *v as usize);
                }
            });
            let _ = asset_name;
            *v != before
        }
        (_, Value::Bytes(_)) => {
            ui.label(widget::hint("A curve: not edited here yet."));
            false
        }
        _ => false,
    }
}

impl Module for Choreography {
    fn save_changes(&mut self, _ctx: &egui::Context, session: &mut Session) {
        if let Some(sd) = session.sd.as_ref() {
            self.save(sd);
        }
    }

    fn unsaved(&self) -> bool {
        self.dirty()
    }

    fn title(&self) -> &str {
        if self.demo { "Cutscene" } else { "Choreography" }
    }

    fn icon(&self) -> &str {
        if self.demo { "🎞" } else { "🎬" }
    }

    fn entry(&self) -> Option<usize> {
        Some(self.file)
    }

    fn show_entry(&mut self, entry: usize) {
        if entry != self.file {
            self.file = entry;
            self.choreography = None;
            self.status = None;
            self.selected = None;
            self.history.clear();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        // The types of steps are the ones of the page while it draws.
        let _mode = demo::Mode::enter(self.demo);
        ui.add_space(8.0);
        ui.heading(self.title().to_string());
        ui.add_space(8.0);
        let Some(dump) = session.dump.as_ref() else {
            widget::missing_card(ui, session.missing().unwrap_or("Choose the dump of the game on the Home page."));
            return;
        };
        let root = dump.root().to_path_buf();
        if self.root.as_deref() != Some(root.as_path()) {
            self.root = Some(root);
            self.open(dump);
        }
        // A page that edits a new move can ask for the file of its choreography.
        if let Some(file) = link::take_requested_file(ui.ctx()).filter(|_| !self.demo) {
            if file != self.file && !self.dirty() {
                self.file = file;
                self.load(session.sd.as_ref());
            } else if file != self.file {
                self.pending_file = Some(file);
            }
        }
        // A move that the user renamed has its new name in the lists.
        gen6_species_base::live::refresh(session);
        if self.names_generation != gen6_species_base::live::generation() {
            self.make_names();
        }
        if let Some(message) = &self.error {
            ui.label(egui::RichText::new(message).color(color::ROSE));
            return;
        }
        if self.choreography.is_none() && self.status.is_none() {
            self.load(session.sd.as_ref());
        }
        if self.demo && self.added_for != Some(gen6_core::change_count()) {
            self.added_for = Some(gen6_core::change_count());
            self.added = added::read(session.sd.as_ref());
        }
        self.tool_bar(ui, session);
        ui.add_space(8.0);
        // On a wide window the preview stays in sight at the left, while the steps scroll at the right.
        if self.viewer.is_some() && ui.available_width() >= TWO_COLUMNS {
            let room = ui.available_size();
            let left = (room.x * 0.42).clamp(440.0, 600.0);
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(egui::vec2(left, room.y), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                    ui.set_width(left);
                    egui::ScrollArea::vertical().id_salt("choreography_preview").auto_shrink([false, false]).show(ui, |ui| self.preview(ui, session));
                });
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    egui::ScrollArea::vertical().id_salt("choreography_page").auto_shrink([false, false]).show(ui, |ui| self.steps_view(ui, session));
                });
            });
        } else {
            egui::ScrollArea::vertical().id_salt("choreography_page").auto_shrink([false, false]).show(ui, |ui| {
                self.preview(ui, session);
                self.steps_view(ui, session);
            });
        }
        // Ctrl+Z, Ctrl+Y and the buttons on the open choreography. A drag is one step: nothing while the mouse button is down.
        if !ui.input(|i| i.pointer.any_down()) && self.history.track(ui, self.file as u64, &mut self.choreography) {
            let count = self.choreography.as_ref().map_or(0, |choreography| choreography.steps.len());
            self.selected = self.selected.filter(|&step| step < count);
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn a_cut_takes_the_frames_out_and_brings_the_later_ones_earlier() {
        // A header, then no step, then the end mark.
        let mut bytes = vec![0u8; move_choreography::FILE_HEADER];
        bytes[12..16].copy_from_slice(&300i32.to_le_bytes());
        bytes.extend_from_slice(&(-1i32).to_le_bytes());
        let mut choreography = MoveChoreography::parse(&bytes).unwrap();
        let kind = schema::KINDS.iter().find(|kind| kind.name == "Pokemon Show").unwrap().number;
        for (start, end) in [(0, 0), (10, 40), (50, 60), (90, 150), (200, 220)] {
            choreography.steps.push(MoveChoreography::new_step(kind, start, end).unwrap());
        }
        assert_eq!(choreography.cut(20, 119), 1, "one step is all in the frames");
        let frames: Vec<(i32, i32)> = choreography.steps.iter().map(|step| (step.start, step.end)).collect();
        assert_eq!(frames, [(0, 0), (10, 20), (20, 50), (100, 120)]);
        assert_eq!(choreography.last_frame(), 200);
        assert_eq!(choreography.cut(50, 10), 0);
        assert_eq!(MoveChoreography::parse(&choreography.to_bytes()).unwrap(), choreography);
    }

    #[test]
    fn a_file_of_the_user_goes_in_a_step_with_its_motion() {
        let mut bytes = vec![0u8; move_choreography::FILE_HEADER];
        bytes[12..16].copy_from_slice(&300i32.to_le_bytes());
        bytes.extend_from_slice(&(-1i32).to_le_bytes());
        let mut choreography = MoveChoreography::parse(&bytes).unwrap();
        let mut model = MoveChoreography::new_step(MODEL_STEP, 5, 5).unwrap();
        model.group = 3;
        choreography.steps.push(model);
        let place = take_file(&mut choreography, 0, 800, Some(801));
        let file = |step: &Step| i32::from_le_bytes(step.data[..4].try_into().unwrap());
        assert_eq!((choreography.steps[place].kind, file(&choreography.steps[place])), (MODEL_STEP, 800));
        let joints: Vec<_> = choreography.steps.iter().filter(|step| step.kind == JOINT_STEP).map(|step| (step.start, step.group, file(step))).collect();
        assert_eq!(joints, [(5, 3, 801)]);
        // An object that a step already moves keeps its step.
        let place = take_file(&mut choreography, place, 810, Some(811));
        assert_eq!((file(&choreography.steps[place]), choreography.steps.len()), (810, 2));
        assert_eq!(MoveChoreography::parse(&choreography.to_bytes()).unwrap(), choreography);
    }

    #[test]
    fn the_file_of_a_move_has_the_name_of_the_move() {
        assert_eq!((file_label(file_of_no_move() + 1), file_label(file_of_no_move() + 503)), ("Pound".to_string(), "Scald".to_string()));
        // X and Y give no name to the files before the moves.
        assert_eq!(file_label(1), if gen6_core::game::Game::current().is_x_y() { "Choreography" } else { "Battle Scene 1" });
    }

    /// With the dump: the menu of the sounds says which choreographies play each sound.
    #[test]
    fn each_sound_says_which_choreographies_play_it() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let mut page = Choreography::default();
        page.open(&Dump::open(&root).unwrap());
        assert!(page.sounds.len() > 100, "{}", page.sounds.len());
        assert!(page.sounds.iter().all(|(_, _, label)| label.len() > 8), "{:?}", &page.sounds[..3]);
        assert!(page.sounds.iter().any(|(_, kind, label)| *kind == 0 && label.starts_with("Sound of ") && label.contains("·  played by ")), "{:?}", &page.sounds[..3]);
        eprintln!("{} sounds, as {}", page.sounds.len(), page.sounds[page.sounds.len() / 2].2);
    }

    /// With the dump: the page opens the choreography of a move, edits a parameter, saves it, reads it back and resets it.
    #[test]
    fn a_choreography_is_edited_saved_and_reset() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let folder = std::env::temp_dir().join(format!("gen6_choreography_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open_with(&folder.to_string_lossy(), Some(folder.join("work"))).unwrap();
        let mut session = Session { dump: Some(Dump::open(&root).unwrap()), sd: Some(sd), focus_page: true, ..Session::default() };
        let mut page = Choreography::default();
        let ctx = egui::Context::default();
        for _ in 0..3 {
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, &mut session));
            });
        }
        assert!(page.choreography.as_ref().is_some_and(|s| !s.steps.is_empty()), "the choreography of the first move is open");
        assert!(!page.dirty());
        let place = page.choreography.as_ref().unwrap().steps.iter().position(|s| move_choreography::kind_of(s.kind).is_some_and(|k| k.name == "Effect Resize")).expect("a step that resizes an effect");
        let kind = move_choreography::kind_of(page.choreography.as_ref().unwrap().steps[place].kind).unwrap();
        page.choreography.as_mut().unwrap().steps[place].set_value(&kind.params[0], &Value::Vec3([9.0, 9.0, 9.0]));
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
        assert!(session.sd.as_ref().unwrap().read("choreography/index.bin").is_some(), "the list of the files is written");
        // The file of the card is stored as the one of the game: a compressed file freezes the game.
        let saved = session.sd.as_ref().unwrap().read(&page.path(page.file)).expect("the file is on the SD card");
        let game = page.garc.as_ref().unwrap().first_file(page.file).unwrap();
        assert_eq!((&saved[..4], saved == page.baseline), (&game[..4], true));
        page.choreography = None;
        page.status = None;
        page.load(session.sd.as_ref());
        assert_eq!(page.choreography.as_ref().unwrap().steps[place].value(&kind.params[0]), Value::Vec3([9.0, 9.0, 9.0]));
        page.reset(session.sd.as_ref().unwrap());
        assert!(!page.dirty());
        assert_ne!(page.choreography.as_ref().unwrap().steps[place].value(&kind.params[0]), Value::Vec3([9.0, 9.0, 9.0]));
        let _ = std::fs::remove_dir_all(&folder);
    }
}

#[cfg(test)]
mod variant_test {
    use super::*;

    /// With the dump: a variant of a move for a species is made, listed and shown on the page, then deleted.
    #[test]
    fn a_variant_of_a_species_is_made_shown_and_deleted() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let folder = std::env::temp_dir().join(format!("gen6_variant_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open_with(&folder.to_string_lossy(), Some(folder.join("work"))).unwrap();
        let dump = Dump::open(&root).unwrap();
        let file = variants::create(&sd, &dump, 1, 25, None).expect("the variant is made");
        assert_eq!(file, variants::FIRST_FILE);
        assert!(variants::create(&sd, &dump, 1, 25, None).is_err(), "the same variant is not made twice");
        assert_eq!(sd.read(variants::LIST).map(|b| variants::parse(&String::from_utf8_lossy(&b)).len()), Some(1));
        // A copy of the choreography of the move, not compressed.
        let saved = sd.read(&link::path_of_file(file)).unwrap();
        assert!(!gen6_core::lz::is_compressed(&saved));
        let mut session = Session { dump: Some(dump), sd: Some(sd), focus_page: true, ..Session::default() };
        let mut page = Choreography { file, ..Choreography::default() };
        let ctx = egui::Context::default();
        let mut draw = |page: &mut Choreography, session: &mut Session| {
            for _ in 0..3 {
                let _ = ctx.run(Default::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, session));
                });
            }
        };
        draw(&mut page, &mut session);
        assert!(page.choreography.is_some(), "the variant is open");
        assert!(page.extra.iter().any(|(number, label)| *number == file && label.contains(" for ")), "the variant is in the menu");
        // The window of the button New draws for a species.
        page.new_window = Some(NewChoreography { id: 0, start: link::Start::default(), kind: 1, move_id: 1, species: 25, form: 0, forms: (0, 0) });
        draw(&mut page, &mut session);
        assert!(page.new_window.as_ref().is_some_and(|w| w.forms.0 == 25 && w.forms.1 >= 1));
        let sd = session.sd.as_ref().unwrap();
        variants::delete(sd, file).unwrap();
        assert!(sd.read(variants::LIST).is_none());
        assert!(sd.read(&link::path_of_file(file)).is_none());
        let _ = std::fs::remove_dir_all(&folder);
    }
}

#[cfg(test)]
mod viewer_test {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    /// A viewer that only keeps the frame that the page asks for.
    struct Marked(Rc<Cell<i32>>);

    impl Viewer for Marked {
        fn ui(&mut self, _ui: &mut egui::Ui, _session: &Session, _shown: Shown<'_>) {}

        fn frame(&self) -> i32 {
            self.0.get()
        }

        fn go_to(&mut self, frame: i32) {
            self.0.set(frame);
        }
    }

    /// With the dump: the keys reach the timeline from the top of the page, choose a step and move the frame of the viewer.
    #[test]
    fn the_keys_choose_a_step_and_a_frame_on_the_timeline() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let mut session = Session { dump: Some(Dump::open(&root).unwrap()), focus_page: true, ..Session::default() };
        let frame = Rc::new(Cell::new(0));
        let mut page = Choreography::with_viewer(Box::new(Marked(frame.clone())));
        let ctx = egui::Context::default();
        let mut draw = |page: &mut Choreography, key: Option<(egui::Key, egui::Modifiers)>| {
            let events = key.map(|(key, modifiers)| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers });
            let modifiers = key.map_or_else(Default::default, |(_, modifiers)| modifiers);
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0))), events: events.into_iter().collect(), modifiers, ..Default::default() };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    widget::set_page_focus(ui.ctx(), true);
                    widget::update_navigation(ui);
                    page.ui(ui, &mut session);
                });
            });
        };
        for _ in 0..3 {
            draw(&mut page, None);
        }
        let keys = egui::Id::new("choreography_timeline_keys");
        let active = || ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("gen6_active_widget")));
        for _ in 0..8 {
            if active() == Some(keys) {
                break;
            }
            draw(&mut page, Some((egui::Key::ArrowDown, egui::Modifiers::CTRL)));
            draw(&mut page, None);
        }
        assert_eq!(active(), Some(keys), "Ctrl+Down reaches the timeline");
        draw(&mut page, Some((egui::Key::ArrowDown, egui::Modifiers::NONE)));
        let first = page.selected.expect("a step is chosen");
        draw(&mut page, Some((egui::Key::ArrowDown, egui::Modifiers::NONE)));
        assert_eq!(page.selected, Some(first + 1));
        draw(&mut page, Some((egui::Key::ArrowUp, egui::Modifiers::NONE)));
        assert_eq!(page.selected, Some(first));
        draw(&mut page, Some((egui::Key::ArrowRight, egui::Modifiers::NONE)));
        draw(&mut page, Some((egui::Key::ArrowRight, egui::Modifiers::NONE)));
        assert_eq!(frame.get(), 2);
        draw(&mut page, Some((egui::Key::ArrowLeft, egui::Modifiers::NONE)));
        assert_eq!(frame.get(), 1);
        assert!(!page.dirty(), "looking at a choreography does not change it");
    }
}

#[cfg(test)]
mod order_test {
    use super::*;

    /// A page with the choreography of Flamethrower, where a step with another first frame before and after it is chosen.
    struct Page {
        page: Choreography,
        session: Session,
        ctx: egui::Context,
    }

    impl Page {
        fn new(root: &str) -> Page {
            let session = Session { dump: Some(Dump::open(root).unwrap()), focus_page: true, ..Session::default() };
            let mut page = Page { page: Choreography { file: file_of_no_move() + 53, ..Choreography::default() }, session, ctx: egui::Context::default() };
            page.draw(None);
            let steps = &page.page.choreography.as_ref().unwrap().steps;
            let alone = (1..steps.len() - 1).find(|&k| steps[k - 1].start < steps[k].start && steps[k].start < steps[k + 1].start);
            page.page.selected = Some(alone.expect("a step that is alone at its frame"));
            for _ in 0..3 {
                page.draw(None);
            }
            page
        }

        fn draw(&mut self, key: Option<(egui::Key, egui::Modifiers)>) {
            let events = key.map(|(key, modifiers)| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers });
            let modifiers = key.map_or_else(Default::default, |(_, modifiers)| modifiers);
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 2400.0))), events: events.into_iter().collect(), modifiers, ..Default::default() };
            let Page { page, session, ctx } = self;
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    widget::set_page_focus(ui.ctx(), true);
                    widget::update_navigation(ui);
                    page.ui(ui, session);
                });
            });
        }

        fn pointer(&mut self, event: egui::Event) {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 2400.0))), events: vec![event], ..Default::default() };
            let Page { page, session, ctx } = self;
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    widget::set_page_focus(ui.ctx(), true);
                    widget::update_navigation(ui);
                    page.ui(ui, session);
                });
            });
        }

        /// A drag of the mouse from a place to another one.
        fn drag(&mut self, from: egui::Pos2, to: egui::Pos2) {
            let press = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
            self.pointer(egui::Event::PointerMoved(from));
            // The pointer rests: at its first frame, the box of the step is still under it.
            for _ in 0..3 {
                self.draw(None);
            }
            self.pointer(press(from, true));
            self.pointer(egui::Event::PointerMoved(from.lerp(to, 0.5)));
            self.pointer(egui::Event::PointerMoved(to));
            self.pointer(press(to, false));
            self.draw(None);
        }

        fn steps(&self) -> &[move_choreography::Step] {
            &self.page.choreography.as_ref().unwrap().steps
        }

        /// The widgets under the timeline: the ones that change the steps.
        fn under_the_timeline(&self) -> Vec<egui::Id> {
            let widgets = self.ctx.data(|d| d.get_temp::<Vec<widget::FocusableWidget>>(egui::Id::new("gen6_focusable_widgets"))).unwrap();
            let bottom = widgets.iter().find(|w| w.id == egui::Id::new("choreography_timeline_keys")).expect("the timeline").rect.bottom();
            widgets.iter().filter(|w| w.rect.top() >= bottom).map(|w| w.id).collect()
        }
    }

    /// With the dump: whatever key is pressed on a control that changes the steps (add, first frame, up, down, duplicate,
    /// remove), the steps stay in the order of their first frames: the game stops reading at a step that is out of order.
    #[test]
    fn the_controls_keep_the_steps_in_order() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let controls = Page::new(&root).under_the_timeline();
        let (mut added, mut later, mut earlier) = (false, false, false);
        for id in controls {
            for key in [(egui::Key::Enter, egui::Modifiers::NONE), (egui::Key::ArrowUp, egui::Modifiers::SHIFT), (egui::Key::ArrowDown, egui::Modifiers::SHIFT)] {
                let mut page = Page::new(&root);
                let chosen = page.page.selected.unwrap();
                let (count, step) = (page.steps().len(), page.steps()[chosen].clone());
                page.ctx.data_mut(|d| d.insert_temp(egui::Id::new("gen6_active_widget"), id));
                // Two times: the button that removes asks for a second press.
                for _ in 0..2 {
                    page.draw(Some(key));
                    page.draw(None);
                }
                assert!(page.steps().windows(2).all(|pair| pair[0].start <= pair[1].start), "{key:?} on {id:?} puts a step out of order");
                // The step that was added or moved stays the chosen one.
                let now = page.page.selected.map(|k| page.steps()[k].clone());
                if page.steps().len() > count {
                    let now = now.expect("the new step is chosen");
                    if now.data.iter().all(|&byte| byte == 0) && now.kind != step.kind {
                        assert_eq!(now.start, step.start, "the new step starts where the chosen one was");
                        added = true;
                    }
                } else if let Some(now) = now.filter(|now| now.start != step.start) {
                    assert_eq!((now.kind, &now.data), (step.kind, &step.data), "the moved step stays chosen");
                    later |= now.start > step.start + 10;
                    earlier |= now.start < step.start;
                }
            }
        }
        assert!(added && later && earlier, "added {added}, later {later}, earlier {earlier}");
    }

    /// With the dump: the mouse pulls an end of a bar inward, past the middle of the grip, and the other end stays. The
    /// middle of the bar moves the whole step.
    #[test]
    fn the_mouse_stretches_a_bar_by_its_end() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        for (end_held, from_end) in [(Grip::Start, 2.0), (Grip::End, 2.0), (Grip::Move, 0.0)] {
            let mut page = Page::new(&root);
            let long = page.steps().iter().position(|s| s.end - s.start >= 20).expect("a long step");
            page.page.selected = Some(long);
            // The timeline scrolls to the chosen step: its place is read when it rests.
            for _ in 0..20 {
                page.draw(None);
            }
            let before = page.steps()[long].clone();
            let bar = page.ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("choreography_chosen_bar"))).expect("the bar");
            let pixels = 5.0 * page.page.zoom;
            let (from, delta) = match end_held {
                Grip::Start => (egui::pos2(bar.left() + from_end, bar.center().y), pixels),
                Grip::End => (egui::pos2(bar.right() - from_end, bar.center().y), -pixels),
                Grip::Move => (bar.center(), pixels),
            };
            page.drag(from, from + egui::vec2(delta, 0.0));
            let now = page.steps()[page.page.selected.unwrap()].clone();
            let wanted = match end_held {
                Grip::Start => (before.start + 5, before.end),
                Grip::End => (before.start, before.end - 5),
                Grip::Move => (before.start + 5, before.end + 5),
            };
            assert_eq!((now.start, now.end), wanted, "{end_held:?}");
        }
    }

    fn step(kind_name: &str, start: i32, end: i32) -> move_choreography::Step {
        let kind = schema::KINDS.iter().find(|kind| kind.name == kind_name).expect("a type of step of this name");
        move_choreography::MoveChoreography::new_step(kind.number, start, end).unwrap()
    }

    /// The bars that touch or cover each other go to other rows of the same track, and each track has its own rows.
    #[test]
    fn the_tracks_have_a_row_for_each_bar_that_covers_another() {
        let steps = vec![step("Effect Spawn", 0, 10), step("Camera Jump", 0, 20), step("Effect Spawn", 5, 30), step("Effect Spawn", 11, 15)];
        let lanes = lanes_of(&steps);
        let rows: Vec<(&str, bool, Vec<usize>)> = lanes.iter().map(|lane| (lane.track, lane.first, lane.steps.clone())).collect();
        assert_eq!(rows, vec![("Camera", true, vec![1]), ("Effects", true, vec![0, 3]), ("Effects", false, vec![2])]);
    }

    /// The mouse holds the middle of a bar to move it, an end to stretch it. Nothing goes before the first frame or crosses the other end.
    #[test]
    fn the_ends_of_a_bar_stretch_it_and_its_middle_moves_it() {
        // A long bar: 8 points at each end, inside or just outside.
        assert_eq!(grip_at(100.0, 200.0, 97.0), Grip::Start);
        assert_eq!(grip_at(100.0, 200.0, 106.0), Grip::Start);
        assert_eq!(grip_at(100.0, 200.0, 150.0), Grip::Move);
        assert_eq!(grip_at(100.0, 200.0, 194.0), Grip::End);
        assert_eq!(grip_at(100.0, 200.0, 203.0), Grip::End);
        // A very short bar moves from inside, and is stretched from just outside.
        assert_eq!(grip_at(100.0, 104.0, 102.0), Grip::Move);
        assert_eq!(grip_at(100.0, 104.0, 98.0), Grip::Start);
        assert_eq!(grip_at(100.0, 104.0, 106.0), Grip::End);
    }

    #[test]
    fn a_color_is_read_and_written_as_a_code() {
        assert_eq!(hex_of([255, 128, 0]), "#FF8000");
        assert_eq!(hex_color("#ff8000"), Some([255, 128, 0]));
        assert_eq!(hex_color("00FF10"), Some([0, 255, 16]));
        assert_eq!(hex_color("#FF80"), None);
        assert_eq!(hex_color("#GG0000"), None);
        assert_eq!(hex_color("+12345"), None);
    }

    #[test]
    fn a_drag_moves_or_stretches_a_step() {
        assert_eq!(dragged(Grip::Move, 10, 20, 5), (15, 25));
        assert_eq!(dragged(Grip::Move, 10, 20, -50), (0, 10));
        assert_eq!(dragged(Grip::Start, 10, 20, -50), (0, 20));
        assert_eq!(dragged(Grip::Start, 10, 20, 50), (20, 20));
        assert_eq!(dragged(Grip::End, 10, 20, -50), (10, 10));
        assert_eq!(dragged(Grip::End, 10, 20, 7), (10, 27));
    }

    /// With the dump: a button over the timeline clears all the steps (it asks a second press), and another one opens the window of the
    /// templates. Both work with the keys.
    #[test]
    fn the_keys_clear_the_timeline_and_open_the_templates() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let page = Page::new(&root);
        let widgets = page.ctx.data(|d| d.get_temp::<Vec<widget::FocusableWidget>>(egui::Id::new("gen6_focusable_widgets"))).unwrap();
        let top = widgets.iter().find(|w| w.id == egui::Id::new("choreography_timeline_keys")).expect("the timeline").rect.top();
        let header: Vec<egui::Id> = widgets.iter().filter(|w| w.rect.bottom() <= top && w.rect.top() > 100.0).map(|w| w.id).collect();
        let (mut cleared, mut templates) = (false, false);
        for id in header {
            let mut page = Page::new(&root);
            assert!(!page.steps().is_empty());
            page.ctx.data_mut(|d| d.insert_temp(egui::Id::new("gen6_active_widget"), id));
            // The first press opens the window of the templates, or asks to clear; the second one clears.
            page.draw(Some((egui::Key::Enter, egui::Modifiers::NONE)));
            page.draw(None);
            templates |= page.page.template_window.is_some();
            page.draw(Some((egui::Key::Enter, egui::Modifiers::NONE)));
            page.draw(None);
            cleared |= page.steps().is_empty();
        }
        assert!(cleared && templates, "cleared {cleared}, templates {templates}");
    }

    /// With the dump: Alt and the arrows move the chosen step by one frame, Alt and Shift stretch it, and the steps stay in order.
    #[test]
    fn the_keys_move_and_stretch_the_chosen_step() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let mut page = Page::new(&root);
        let chosen = page.page.selected.unwrap();
        let before = page.steps()[chosen].clone();
        page.ctx.data_mut(|d| d.insert_temp(egui::Id::new("choreography_timeline_keys"), true));
        page.draw(Some((egui::Key::ArrowRight, egui::Modifiers::ALT)));
        page.draw(None);
        let now = page.page.selected.map(|place| page.steps()[place].clone()).unwrap();
        assert_eq!((now.start, now.end, now.kind), (before.start + 1, before.end + 1, before.kind));
        page.draw(Some((egui::Key::ArrowRight, egui::Modifiers::ALT | egui::Modifiers::SHIFT)));
        page.draw(None);
        let now = page.page.selected.map(|place| page.steps()[place].clone()).unwrap();
        assert_eq!((now.start, now.end), (before.start + 1, before.end + 2));
        assert!(page.steps().windows(2).all(|pair| pair[0].start <= pair[1].start));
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

/// With the dump: every cutscene of the game is read with the steps of the cutscenes, and written again with the same bytes.
#[cfg(test)]
mod sequence_test {
    use super::*;

    #[test]
    fn the_cutscenes_of_the_game_are_read_and_written_again() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let dump = Dump::open(&root).unwrap();
        let garc = Garc::open(&dump.archive(demo::ARCHIVE)).unwrap();
        assert_eq!(garc.file_count(), if gen6_core::game::Game::current().is_x_y() { 66 } else { demo::FILE_NAMES.len() });
        let _mode = demo::Mode::enter(true);
        let mut unknown = std::collections::BTreeSet::new();
        for file in 0..garc.file_count() {
            let bytes = garc.first_file_decompressed(file).unwrap();
            let sequence = MoveChoreography::parse(&bytes).unwrap_or_else(|e| panic!("{} ({file}): {e}", demo::file_name(file).unwrap_or("a cutscene")));
            assert_eq!(sequence.to_bytes(), bytes, "{} is written again with the same bytes", demo::file_name(file).unwrap_or("a cutscene"));
            unknown.extend(sequence.steps.iter().filter(|s| move_choreography::kind_of(s.kind).is_some_and(|k| k.name.starts_with("Step "))).map(|s| s.kind));
        }
        eprintln!("SEQUENCE unnamed types used: {unknown:?}");
    }

    /// With the dump of X or Y: the step that shows Xerneas has one menu of the Pokémon, not a number for the species and one for the form.
    #[test]
    fn a_pokemon_is_chosen_in_a_menu() {
        let Some(dump) = std::env::var("GEN6_DUMP").ok().and_then(|root| Dump::open(&root).ok()).filter(|_| gen6_core::game::Game::current().is_x_y()) else { return };
        let mut session = Session { dump: Some(dump), ..Session::default() };
        let mut page = Choreography::cutscenes();
        page.show_entry(37);
        let ctx = egui::Context::default();
        let mut words = Vec::new();
        for round in 0..4 {
            if round == 2 {
                page.selected = page.choreography.as_ref().and_then(|file| file.steps.iter().position(|step| step.kind == 22));
                assert!(page.selected.is_some());
            }
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1326.0, 2400.0))), ..Default::default() };
            let out = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, &mut session));
            });
            words = out.shapes.iter().filter_map(|shape| if let egui::Shape::Text(text) = &shape.shape { Some(text.galley.text().to_string()) } else { None }).collect();
        }
        assert!(words.iter().any(|word| word == "Pokémon") && words.iter().any(|word| word == "Motion file"), "{words:?}");
        assert!(!words.iter().any(|word| word == "Species" || word == "Form"), "{words:?}");
        // The file of the motions is in a menu with the names.
        while page.resources.get().is_none() {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let mut shown = |page: &mut Choreography, kind: u16| {
            page.selected = page.choreography.as_ref().and_then(|file| file.steps.iter().position(|step| step.kind == kind));
            let mut words = Vec::new();
            for _ in 0..2 {
                let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1326.0, 2400.0))), ..Default::default() };
                let out = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, &mut session));
                });
                words = out.shapes.iter().filter_map(|shape| if let egui::Shape::Text(text) = &shape.shape { Some(text.galley.text().to_string()) } else { None }).collect();
            }
            words
        };
        let words = shown(&mut page, 22);
        assert!(words.iter().any(|word| word.starts_with("#502 Motions")), "{words:?}");
        let words = shown(&mut page, 112);
        assert!(!words.iter().any(|word| word.starts_with("Unknown")), "{words:?}");
    }

    /// A step that takes another type keeps its frames, its object and the values that the two types have.
    #[test]
    fn a_step_takes_another_type() {
        let _mode = demo::Mode::enter(true);
        // X and Y do not have the type 21.
        if move_choreography::kind_of(21).is_none() {
            return;
        }
        let mut step = MoveChoreography::new_step(22, 928, 1950).unwrap();
        step.group = 11;
        let param = |number: u16, name: &str| move_choreography::kind_of(number).unwrap().params.iter().find(|param| param.name == name).unwrap();
        step.set_value(param(22, "Species"), &Value::Int(716));
        change_type(&mut step, 21);
        assert_eq!((step.kind, step.start, step.end, step.group), (21, 928, 1950, 11));
        assert_eq!(step.value(param(21, "Species")), Value::Int(716));
        assert_eq!(step.data.len(), move_choreography::kind_of(21).unwrap().size);
    }

    /// With the dump: the page of the cutscenes opens a file, and a change is saved in the folder of the title sequences.
    #[test]
    fn the_page_of_the_cutscenes_saves_in_its_folder() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let folder = std::env::temp_dir().join(format!("gen6_sequence_page_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open_with(&folder.to_string_lossy(), Some(folder.join("work"))).unwrap();
        let mut session = Session { dump: Some(Dump::open(&root).unwrap()), sd: Some(sd.clone()), focus_page: true, ..Session::default() };
        let mut page = Choreography::cutscenes();
        let ctx = egui::Context::default();
        for _ in 0..3 {
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, &mut session));
            });
        }
        assert_eq!(page.file, 7);
        assert!(page.choreography.as_ref().is_some_and(|s| !s.steps.is_empty()), "the cutscene of the truck is open: {:?}", page.status);
        assert!(!page.dirty());
        let _mode = demo::Mode::enter(true);
        page.choreography.as_mut().unwrap().steps.pop();
        assert!(page.dirty());
        page.save(&sd);
        assert!(sd.read("title/sequence/7.bin").is_some(), "the file is in the folder of the sequences");
        assert!(sd.read("title/sequence/index.bin").is_some(), "the list of the files is written");
        let _ = std::fs::remove_dir_all(&folder);
    }
}
