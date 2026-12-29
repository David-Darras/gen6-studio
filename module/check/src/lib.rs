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

//! The Check page: the problems of the hack, before the user shares it.
//!
//! The page looks at the files that the studio wrote on the SD card and lists what the game would do wrong with them:
//!
//! - **Species**: a species of a pack has no cry of its own (it has the cry of another species).
//! - **Moves**: a move of your own has no choreography (the game plays Tackle).
//! - **Trainers**: a trainer has no Pokémon, a team does not fit the data of its trainer, or a Pokémon has no species or no level.
//! - **Scripts**: a script file is not a script.
//! - **Maps**: a door that the user changed leads nowhere, an event is out of the map or a character stands on a blocked tile,
//!   tall grass has no wild Pokémon.
//!
//! A check never changes a file. The list can be exported as a text file.

pub mod changes;
pub mod package;

use gen6_core::SdCard;
use gen6_ui::theme::color;
use gen6_ui::{egui, widget, Module, Session};

/// The first number of the files of the cries of the species of the packs, and the number of the first species of a pack.
const FIRST_CRY_FILE: u32 = gen6_cry::FIRST_NEW_SPECIES_FILE;
const FIRST_PACK_SPECIES: usize = gen6_pack::table::FIRST_SPECIES as usize;
/// The first bytes of a script file: the size, then the magic number at the byte 4.
const SCRIPT_MAGIC: u16 = 0xF1E0;

/// A problem of the hack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// The part of the hack: Species, Moves, Trainers or Scripts.
    pub area: &'static str,
    /// What has the problem, as the pages name it.
    pub subject: String,
    /// What is wrong, and what the game does.
    pub text: String,
}

/// The number in a file name like `trainer/data/12.bin`.
fn number_of(path: &str) -> Option<usize> {
    path.rsplit('/').next()?.strip_suffix(".bin")?.parse().ok()
}

/// The species of the packs without a cry file of their own.
fn species_problems(sd: &SdCard, found: &mut Vec<Problem>) {
    gen6_species_base::extras::refresh(Some(sd));
    for species in gen6_species_base::species_ids().into_iter().filter(|&species| species >= FIRST_PACK_SPECIES) {
        let file = FIRST_CRY_FILE + (species - FIRST_PACK_SPECIES) as u32;
        if sd.read(&format!("species/cry/{file}.bin")).is_none() {
            found.push(Problem { area: "Species", subject: gen6_species_base::species_name(species), text: "has no cry of its own: it uses the cry of another species.".into() });
        }
    }
}

/// The moves of your own without a choreography.
fn move_problems(sd: &SdCard, found: &mut Vec<Problem>) {
    for path in sd.files_in("move/custom") {
        let Some(id) = number_of(&path) else { continue };
        if !gen6_choreography::has_move_file(sd, id) {
            let name = sd.read(&path).and_then(|bytes| name_of_move(&bytes)).unwrap_or_else(|| format!("Move {id}"));
            found.push(Problem { area: "Moves", subject: name, text: "has no choreography: it plays the choreography of Tackle.".into() });
        }
    }
}

/// The name in a file of a move of your own: after the 8 bytes of the header, the first language gives a 16-bit length and the UTF-16
/// units of the name.
pub(crate) fn name_of_move(bytes: &[u8]) -> Option<String> {
    let length = u16::from_le_bytes([*bytes.get(8)?, *bytes.get(9)?]) as usize;
    let units: Vec<u16> = bytes.get(10..10 + 2 * length)?.chunks(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
    let name = String::from_utf16_lossy(&units);
    (!name.is_empty()).then_some(name)
}

/// The trainers without Pokémon, or with a team that does not fit.
fn trainer_problems(sd: &SdCard, found: &mut Vec<Problem>) {
    for path in sd.files_in("trainer/data") {
        let Some(id) = number_of(&path) else { continue };
        let subject = format!("Trainer {id}");
        let Some(data) = sd.read(&path).and_then(|bytes| gen6_core::trainer::TrainerData::from_bytes(&bytes).ok()) else {
            found.push(Problem { area: "Trainers", subject, text: "its data file cannot be read.".into() });
            continue;
        };
        if data.pokemon_count == 0 {
            found.push(Problem { area: "Trainers", subject, text: "has no Pokémon: the battle has nothing to fight.".into() });
            continue;
        }
        let Some(bytes) = sd.read(&format!("trainer/pokemon/{id}.bin")) else { continue };
        match gen6_core::trainer::Team::from_bytes(data.data_type, data.pokemon_count as usize, &bytes) {
            Err(error) => found.push(Problem { area: "Trainers", subject, text: format!("its team does not fit its data: {error}") }),
            Ok(team) => {
                for (place, pokemon) in team.pokemon.iter().enumerate() {
                    if !gen6_species_base::is_species(pokemon.species as usize) {
                        found.push(Problem { area: "Trainers", subject: subject.clone(), text: format!("Pokémon {} has the species {}, which does not exist.", place + 1, pokemon.species) });
                    } else if pokemon.level == 0 {
                        found.push(Problem { area: "Trainers", subject: subject.clone(), text: format!("Pokémon {} has the level 0.", place + 1) });
                    }
                }
            }
        }
    }
}

/// The files of scripts that are not scripts.
fn script_problems(sd: &SdCard, found: &mut Vec<Problem>) {
    for path in sd.files_in("script") {
        // The list of the files of a folder is not a script.
        if path.ends_with("/index.bin") {
            continue;
        }
        let Some(bytes) = sd.read(&path) else { continue };
        let is_script = bytes.len() > 8 && u16::from_le_bytes([bytes[4], bytes[5]]) == SCRIPT_MAGIC;
        if !is_script {
            found.push(Problem { area: "Scripts", subject: path.clone(), text: "is not a script: the game stops when it runs it.".into() });
        }
    }
}

/// All the problems of the hack that the SD card shows.
pub fn check(sd: &SdCard) -> Vec<Problem> {
    let mut found = Vec::new();
    species_problems(sd, &mut found);
    move_problems(sd, &mut found);
    trainer_problems(sd, &mut found);
    script_problems(sd, &mut found);
    found
}

/// The problems of the maps that the user changed: they need the dump too, to know what the game has.
fn map_problems(sd: &SdCard, dump: &std::path::Path, found: &mut Vec<Problem>) {
    match gen6_overworld::check_maps(&dump.to_string_lossy(), &sd.overworld_folder().to_string_lossy()) {
        Ok(problems) => found.extend(problems.into_iter().map(|p| Problem { area: "Maps", subject: gen6_overworld::names::map_label(p.map), text: p.text })),
        Err(error) => found.push(Problem { area: "Maps", subject: "The maps".into(), text: format!("could not be checked: {error}") }),
    }
}

/// All the problems, with the maps when the dump is there.
fn check_all(sd: &SdCard, dump: Option<&std::path::Path>) -> Vec<Problem> {
    let mut found = check(sd);
    if let Some(dump) = dump {
        map_problems(sd, dump, &mut found);
    }
    found
}

/// The problems as a text for a file: one line for each.
pub fn export_text(problems: &[Problem]) -> String {
    if problems.is_empty() {
        return "No problem found.\n".to_string();
    }
    problems.iter().map(|problem| format!("[{}] {}: {}\n", problem.area, problem.subject, problem.text)).collect()
}

/// The page.
#[derive(Default)]
pub struct CheckPage {
    /// The last result, and false before the first check.
    problems: Vec<Problem>,
    done: bool,
    status: Option<(bool, String)>,
}

impl Module for CheckPage {
    fn title(&self) -> &str {
        "Check"
    }

    fn icon(&self) -> &str {
        "✔"
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        ui.heading("Check");
        let Some(sd) = session.sd.as_ref() else {
            widget::missing_card(ui, "Choose the SD card folder in Home first.");
            return;
        };
        let dump = session.dump.as_ref().map(|dump| dump.root());
        if !self.done {
            self.problems = check_all(sd, dump);
            self.done = true;
        }
        let mut export = false;
        let mut again = false;
        ui.horizontal_wrapped(|ui| {
            again = widget::button_styled(ui, egui::RichText::new("Check").color(color::WHITE), Some(color::ACCENT));
            export = widget::action_bar(
                ui,
                widget::ActionBar { export: Some(!self.problems.is_empty()), notes: widget::ActionNotes { export: "Writes the list of the problems in a text file.", ..Default::default() }, ..Default::default() },
            )
            .export;
        });
        if again {
            self.problems = check_all(sd, dump);
            self.status = None;
        }
        if export {
            if let Some(path) = gen6_ui::dialog::FileDialog::new().set_file_name("problems.txt").add_filter("Text file", &["txt"]).save_file() {
                self.status = Some(match std::fs::write(&path, export_text(&self.problems)) {
                    Ok(()) => (true, "Exported.".to_string()),
                    Err(error) => (false, format!("The file was not written: {error}")),
                });
            }
        }
        if let Some((good, text)) = &self.status {
            ui.colored_label(if *good { color::GREEN } else { color::ROSE }, text);
        }
        widget::card(ui, |ui| {
            if self.problems.is_empty() {
                ui.label(widget::title("No problem found"));
                ui.label(widget::hint("The check looks at the cries of your species, the choreographies of your moves, the teams of the trainers, the scripts and the maps that you changed."));
                return;
            }
            ui.label(widget::title(&format!("{} problems", self.problems.len())));
            egui::ScrollArea::vertical().id_salt("check_list").show(ui, |ui| {
                for problem in &self.problems {
                    ui.horizontal_wrapped(|ui| {
                        widget::badge(ui, problem.area, color::amber());
                        ui.label(egui::RichText::new(&problem.subject).strong());
                        ui.label(&problem.text);
                    });
                }
            });
        });
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn card() -> (SdCard, std::path::PathBuf) {
        static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let number = COUNT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let folder = std::env::temp_dir().join(format!("gen6_check_{}_{number}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        (SdCard::open(&folder.to_string_lossy()).unwrap(), folder)
    }

    #[test]
    fn an_empty_card_has_no_problem() {
        let (sd, folder) = card();
        assert!(check(&sd).is_empty());
        assert_eq!(export_text(&[]), "No problem found.\n");
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn a_trainer_without_pokemon_and_a_bad_script_are_found() {
        let (sd, folder) = card();
        sd.write("trainer/data/7.bin", &gen6_core::trainer::TrainerData::new(1).to_bytes()).unwrap();
        sd.write("script/zone/3.bin", &[0u8; 20]).unwrap();
        let found = check(&sd);
        assert!(found.iter().any(|p| p.area == "Trainers" && p.subject == "Trainer 7" && p.text.contains("no Pokémon")));
        assert!(found.iter().any(|p| p.area == "Scripts" && p.text.contains("not a script")));
        assert!(export_text(&found).starts_with("[Trainers] Trainer 7:"));
        let _ = std::fs::remove_dir_all(folder);
    }
}

/// The page of the changes: what the hack changes in the game.
#[derive(Default)]
pub struct ChangesPage {
    groups: Vec<changes::Change>,
    species: Vec<String>,
    moves: Vec<String>,
    done: bool,
    status: Option<(bool, String)>,
    /// The package that is being made.
    task: Option<gen6_ui::task::Task>,
}

impl Module for ChangesPage {
    fn title(&self) -> &str {
        "Changes"
    }

    fn icon(&self) -> &str {
        "📋"
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        ui.heading("Changes");
        let Some(sd) = session.sd.as_ref() else {
            widget::missing_card(ui, "Choose the SD card folder in Home first.");
            return;
        };
        if let Some(task) = &mut self.task {
            if let Some(result) = task.show(ui.ctx()) {
                self.status = Some(result);
                self.task = None;
            }
        }
        let mut again = !self.done;
        let mut export = false;
        let mut package = false;
        ui.horizontal_wrapped(|ui| {
            again |= widget::button_styled(ui, egui::RichText::new("Read again").color(color::WHITE), Some(color::ACCENT));
            export = widget::action_bar(
                ui,
                widget::ActionBar { export: Some(!self.groups.is_empty()), notes: widget::ActionNotes { export: "Writes the list of the changes in a text file.", ..Default::default() }, ..Default::default() },
            )
            .export;
            package = widget::button(ui, "Make the package");
        });
        if package {
            if let Some(path) = gen6_ui::dialog::FileDialog::new().set_file_name("hack.zip").add_filter("Archive", &["zip"]).save_file() {
                let (card, notes) = (sd.clone(), changes::export_text(sd));
                self.task = Some(gen6_ui::task::Task::start("Making the package", move |progress| package::write(&package::files(&card)?, card.game(), &notes, &path, progress)));
            }
        }
        if again {
            self.groups = changes::changes(sd);
            self.species = changes::added_species(sd);
            self.moves = changes::added_moves(sd);
            self.done = true;
            self.status = None;
        }
        if export {
            if let Some(path) = gen6_ui::dialog::FileDialog::new().set_file_name("changes.txt").add_filter("Text file", &["txt"]).save_file() {
                self.status = Some(match std::fs::write(&path, changes::export_text(sd)) {
                    Ok(()) => (true, "Exported.".to_string()),
                    Err(error) => (false, format!("The file was not written: {error}")),
                });
            }
        }
        if let Some((good, text)) = &self.status {
            ui.colored_label(if *good { color::GREEN } else { color::ROSE }, text);
        }
        widget::card(ui, |ui| {
            if self.groups.is_empty() {
                ui.label(widget::title("No change"));
                ui.label(widget::hint("The game is the game: the SD card holds no file of the studio."));
                return;
            }
            ui.label(widget::hint("The studio writes a file only for what you change: these are the changes of your hack. The package holds all these files and the file of the settings in one archive to share."));
            if !self.species.is_empty() {
                ui.label(format!("New species ({}): {}", self.species.len(), self.species.join(", ")));
            }
            if !self.moves.is_empty() {
                ui.label(format!("New moves ({}): {}", self.moves.len(), self.moves.join(", ")));
            }
            egui::ScrollArea::vertical().id_salt("changes_list").show(ui, |ui| {
                for group in &self.groups {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(egui::RichText::new(&group.area).strong());
                        let more = if group.count > group.examples.len() { ", ..." } else { "" };
                        ui.label(widget::hint(&format!("{} file{}: {}{}", group.count, if group.count == 1 { "" } else { "s" }, group.examples.join(", "), more)));
                    });
                }
            });
        });
    }
}
