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

//! The TM/HM page: the move that each TM, HM and Battle Point tutor teaches.
//!
//! The game has 100 TMs, 7 HMs and four tutors with 63 moves in all. Each one teaches one move. The Pokémon do not know the move: their
//! data has one bit for each of them, so a Pokémon that can use TM06 can use it with any move. The page changes the move and shows the
//! Pokémon that can learn it.
//!
//! The file `machine/moves.csv` of the SD card has a line `number,move` for each one that changed. The number is 1 to 100 for TM01 to
//! TM100, 101 to 107 for HM01 to HM07, then 108 to 170 for the moves of the four tutors, one after the other. A line that is not there
//! means the move of the game. The plugin reads the file when the game starts.
//!
//! In X and Y, the number is 1 to 92 for TM01 to TM92, 93 to 97 for HM01 to HM05, then 98 to 105 for TM93 to TM100.
//! These games have no tutor of Battle Points.

use gen6_core::SdCard;
use gen6_species::{game_machine_moves, machine_learners, machine_name, tutor_slot, MACHINE_ALL, MACHINE_COUNT, MACHINE_PATH, TM_COUNT};
use gen6_species::{load_machine_moves, machine_moves_text, set_machine_moves, SpeciesTable};
use gen6_ui::picker::{picker, Group};
use gen6_ui::theme::color;
use gen6_ui::{egui, widget, Module, Session};

type Moves = [u16; MACHINE_ALL];

/// The moves of the game.
fn game() -> Moves {
    game_machine_moves()
}

/// The name of a move for the lists of this page.
fn move_name(id: u16) -> String {
    gen6_species::custom_moves::name_of(id).map(str::to_string).or_else(|| gen6_species::MOVE_NAMES.get((id as usize).wrapping_sub(1)).map(|name| name.to_string())).unwrap_or_else(|| format!("Move {id}"))
}

/// The TM/HM page.
pub struct MachinePage {
    /// The machine that is open, from 0 for TM01.
    selected: u16,
    moves: Moves,
    saved: Moves,
    loaded_for: Option<std::path::PathBuf>,
    history: gen6_ui::history::History<Moves>,
    history_key: u64,
    learners: Result<Vec<Vec<(usize, usize)>>, String>,
    learners_of: Option<(Option<std::path::PathBuf>, Option<std::path::PathBuf>, u64)>,
    table: SpeciesTable,
    status: Option<(bool, String)>,
}

impl Default for MachinePage {
    fn default() -> Self {
        MachinePage {
            selected: 0,
            moves: game(),
            saved: game(),
            loaded_for: None,
            history: Default::default(),
            history_key: 0,
            learners: Ok(Vec::new()),
            learners_of: None,
            table: Default::default(),
            status: None,
        }
    }
}

impl MachinePage {
    fn changed(&self) -> bool {
        self.moves != self.saved
    }

    fn save(&mut self, sd: &SdCard) {
        let result = if self.moves == game() { sd.remove(MACHINE_PATH).map(|_| ()) } else { sd.write(MACHINE_PATH, machine_moves_text(&self.moves).as_bytes()).map(|_| ()) }.and_then(|()| sd.mark_changed(MACHINE_PATH));
        self.status = Some(match result {
            Ok(()) => {
                self.saved = self.moves;
                set_machine_moves(self.moves);
                (true, "Saved. A game that runs reads the machines again by itself.".to_string())
            }
            Err(message) => (false, message),
        });
    }

    fn export(&mut self) {
        if let Some(path) = gen6_ui::dialog::FileDialog::new().set_file_name("machine_moves.csv").add_filter("CSV", &["csv"]).save_file() {
            self.status = Some(match gen6_core::csv_text::write_file(&path, gen6_species::all_machine_moves_text(&self.moves)) {
                Ok(()) => (true, format!("Saved {}.", path.display())),
                Err(error) => (false, error.to_string()),
            });
        }
    }

    fn import(&mut self) {
        let Some(path) = gen6_ui::dialog::FileDialog::new().add_filter("CSV", &["csv"]).pick_file() else { return };
        let read = gen6_core::csv_text::read_file(&path).and_then(|text| gen6_species::import_machine_moves(&text, &self.moves));
        self.status = Some(match read {
            Ok((moves, count)) => {
                self.moves = moves;
                (true, format!("{count} lines were read."))
            }
            Err(message) => (false, message),
        });
    }

    fn picker_ui(&mut self, ui: &mut egui::Ui) {
        let label = |bit: usize, moves: &Moves, saved: &Moves| format!("{} - {}{}", machine_name(bit), move_name(moves[bit]), if moves[bit] != saved[bit] { "  *" } else { "" });
        let shown = label(self.selected as usize, &self.moves, &self.saved);
        let (moves, saved) = (self.moves, self.saved);
        widget::card(ui, |ui| {
            ui.set_width(380.0);
            ui.label(widget::title("TM, HM or tutor"));
            ui.horizontal(|ui| {
                picker(ui, "machine_menu", &shown, 320.0, &mut self.selected, None, || {
                    let entries = |range: std::ops::Range<usize>| range.map(|bit| (bit as u16, label(bit, &moves, &saved))).collect();
                    // X and Y have the HMs between TM92 and TM93, and no tutor of Battle Points.
                    if gen6_core::game::Game::current().is_x_y() {
                        let of = |prefix: &str| (0..MACHINE_COUNT).filter(|&bit| machine_name(bit).starts_with(prefix)).map(|bit| (bit as u16, label(bit, &moves, &saved))).collect();
                        return vec![Group { title: "TMs".to_string(), entries: of("TM") }, Group { title: "HMs".to_string(), entries: of("HM") }];
                    }
                    let mut groups = vec![Group { title: "TMs".to_string(), entries: entries(0..TM_COUNT) }, Group { title: "HMs".to_string(), entries: entries(TM_COUNT..MACHINE_COUNT) }];
                    for tutor in 0..4 {
                        let bits = (MACHINE_COUNT..MACHINE_ALL).filter(|&bit| tutor_slot(bit).0 == tutor);
                        groups.push(Group { title: format!("Tutor {}", tutor + 1), entries: bits.map(|bit| (bit as u16, label(bit, &moves, &saved))).collect() });
                    }
                    groups
                });
                widget::help(ui, "Choose a TM, an HM or a move of a Battle Point tutor. A star marks one that does not teach the move of the game.");
            });
        });
    }

    fn bar(&mut self, ui: &mut egui::Ui) {
        widget::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let different = self.moves != game();
                let clicks = widget::action_bar(ui, widget::ActionBar { export: Some(true), import: Some(true), reset: Some(different), ..Default::default() });
                self.history.buttons(ui, true);
                if clicks.reset {
                    self.moves = game();
                    self.status = Some((true, "The moves of the game are back.".to_string()));
                }
                if clicks.export {
                    self.export();
                }
                if clicks.import {
                    self.import();
                }
                if self.changed() {
                    widget::badge(ui, "Not saved", color::amber());
                } else if different {
                    widget::badge(ui, "From the SD card", color::TEAL);
                } else {
                    widget::badge(ui, "Moves of the game", color::GREEN);
                }
                if let Some((ok, message)) = &self.status {
                    ui.label(egui::RichText::new(message).color(if *ok { color::GREEN } else { color::ROSE }));
                }
            });
        });
    }

    /// The card of the open machine: its move.
    fn machine_card(&mut self, ui: &mut egui::Ui) {
        let bit = self.selected as usize;
        widget::card(ui, |ui| {
            ui.set_width(380.0);
            ui.label(widget::title("Move"));
            egui::Grid::new("machine_fields").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                let (response, reset) = widget::field_name(ui, "Move", self.moves[bit] != game()[bit]);
                let _ = response;
                if reset {
                    self.moves[bit] = game()[bit];
                }
                gen6_species::menus::move_menu(ui, "machine_move", &mut self.moves[bit], 260.0);
                ui.end_row();
            });
            if self.moves[bit] != game()[bit] {
                ui.label(widget::hint(&format!("The game: {}", move_name(game()[bit]))));
            }
            // Two machines with one move make a Pokémon learn it twice: the page says it.
            let twice: Vec<String> = (0..MACHINE_ALL).filter(|&other| other != bit && (other < MACHINE_COUNT) == (bit < MACHINE_COUNT) && self.moves[other] == self.moves[bit]).map(machine_name).collect();
            if !twice.is_empty() {
                ui.label(egui::RichText::new(format!("{} teaches this move too.", twice.join(", "))).color(color::amber()));
            }
        });
    }

    /// The card of the Pokémon that can learn the open machine.
    fn learners_card(&mut self, ui: &mut egui::Ui, session: &Session, height: f32) {
        let key = (session.dump.as_ref().map(|dump| dump.root().to_path_buf()), session.sd.as_ref().map(|sd| sd.root().to_path_buf()), gen6_core::change_count());
        if self.learners_of.as_ref() != Some(&key) {
            self.learners_of = Some(key);
            self.learners = machine_learners(session);
            self.table.load(session);
        }
        let bit = self.selected as usize;
        widget::card(ui, |ui| {
            ui.set_width(ui.available_width());
            let list = match &self.learners {
                Ok(all) => all.get(bit).cloned().unwrap_or_default(),
                Err(message) => {
                    ui.label(widget::title("Pokémon that learn this machine"));
                    ui.label(egui::RichText::new(message).color(color::ROSE));
                    return;
                }
            };
            ui.horizontal(|ui| {
                ui.label(widget::title(&format!("Pokémon that learn {} ({})", move_name(self.moves[bit]), list.len())));
                widget::help(ui, "A click on a Pokémon opens it in the Species page, where its TMs and HMs are chosen. The data of the SD card counts.");
            });
            if list.is_empty() {
                ui.label(widget::hint("No Pokémon can use this machine."));
                return;
            }
            let rows = ((height - 70.0) / SpeciesTable::ICON_ROW_HEIGHT).max(2.0);
            if let Some((species, form)) = self.table.icons(ui, "machine_learners", &list, rows * SpeciesTable::ICON_ROW_HEIGHT) {
                gen6_species_base::open_species_form(ui.ctx(), species, form);
            }
        });
    }
}

impl Module for MachinePage {
    fn title(&self) -> &str {
        "TM/HM"
    }

    fn icon(&self) -> &str {
        "💿"
    }

    fn unsaved(&self) -> bool {
        self.changed()
    }

    fn save_changes(&mut self, _ctx: &egui::Context, session: &mut Session) {
        if let Some(sd) = session.sd.clone() {
            self.save(&sd);
        }
    }

    fn discard_changes(&mut self) -> bool {
        self.moves = self.saved;
        self.history.clear();
        true
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        ui.heading("TM/HM");
        let Some(sd) = session.sd.clone() else {
            widget::missing_card(ui, "Choose the SD card on the Home page to change the TMs and HMs.");
            return;
        };
        gen6_species_base::live::refresh(session);
        if self.loaded_for.as_deref() != Some(sd.root().as_path()) {
            self.loaded_for = Some(sd.root().to_path_buf());
            self.moves = load_machine_moves(Some(&sd));
            self.saved = self.moves;
            set_machine_moves(self.moves);
            self.history.clear();
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            sd.root().hash(&mut hasher);
            self.history_key = hasher.finish();
        }
        self.bar(ui);
        ui.add_space(6.0);
        ui.horizontal_top(|ui| {
            self.picker_ui(ui);
            self.machine_card(ui);
        });
        let height = ui.available_height().max(200.0);
        self.learners_card(ui, session, height);
        self.history.track(ui, self.history_key, &mut self.moves);
        // The lists of the other pages show the moves that the page has now.
        set_machine_moves(self.moves);
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn the_page_saves_and_reads_the_moves() {
        let folder = std::env::temp_dir().join(format!("gen6_machine_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let sd = SdCard::open(folder.to_str().unwrap()).unwrap();
        let mut page = MachinePage::default();
        assert_eq!(load_machine_moves(Some(&sd)), game(), "no file: the moves of the game");
        page.moves[0] = 33;
        assert!(page.changed());
        page.save(&sd);
        assert!(!page.changed());
        assert_eq!(load_machine_moves(Some(&sd))[0], 33);
        assert_eq!(String::from_utf8(sd.read(MACHINE_PATH).unwrap()).unwrap(), "# machine,move\n1,33\n");
        // The moves of the game remove the file.
        page.moves = game();
        page.save(&sd);
        assert!(sd.read(MACHINE_PATH).is_none());
    }

    #[test]
    fn an_export_gives_all_the_moves_back() {
        let mut moves = game();
        moves[3] = 33;
        let text = gen6_species::all_machine_moves_text(&moves);
        assert_eq!(text.lines().count(), 1 + moves.len(), "all the machines, not only the changed ones");
        // Over other moves: the file wins for each machine.
        let mut other = game();
        other[7] = 1;
        assert_eq!(gen6_species::import_machine_moves(&text, &other), Ok((moves, moves.len())));
        assert!(gen6_species::import_machine_moves("name,power,type\n1,2,3\n", &other).is_err(), "a file of another page");
    }

    #[test]
    fn the_names_of_the_machines_follow_the_move() {
        assert_eq!(move_name(game()[5]), "Toxic");
        assert_eq!(machine_name(5), "TM06");
    }

    /// A frame of the page with a change, then the undo of the change by the keys.
    #[test]
    fn a_frame_draws_and_the_keys_undo_a_change() {
        let folder = std::env::temp_dir().join(format!("gen6_machine_frame_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let mut session = Session { sd: Some(SdCard::open(folder.to_str().unwrap()).unwrap()), ..Session::default() };
        let mut page = MachinePage::default();
        let ctx = egui::Context::default();
        let frame = |page: &mut MachinePage, session: &mut Session, input: egui::RawInput| {
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| page.ui(ui, session));
            });
        };
        frame(&mut page, &mut session, egui::RawInput::default());
        page.moves[2] = 33;
        frame(&mut page, &mut session, egui::RawInput::default());
        assert_eq!(page.moves[2], 33);
        frame(&mut page, &mut session, gen6_ui::history::test_keys(egui::Key::Z));
        assert_eq!(page.moves[2], game()[2], "Ctrl+Z gives the move back");
    }
}
