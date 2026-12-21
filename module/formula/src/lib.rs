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

//! The Formula page: the user changes the formulas of the game.
//!
//! The page has the formula of each of the six statistics (HP, Attack, Defense, Sp. Atk, Sp. Def, Speed), before the nature. Each
//! formula is a text; the page checks it and tells what is wrong. The chance of a shiny Pokémon is a setting of the page Features.
//!
//! The files go on the SD card, in the folder `formula` (see `storage.rs`). The plugin reads them in the game. The natures have their own
//! page (`sango-nature`).

mod defaults;
mod expr;
mod storage;

use defaults::STATS;
use sango_core::SdCard;
use sango_ui::theme::color;
use sango_ui::{egui, widget, Module, Session};
use std::path::PathBuf;
use storage::Formulas;

/// The Formula page.
pub struct Formula {
    /// The window of the button Reset.
    reset_open: bool,
    opened_for: Option<PathBuf>,
    formulas: Formulas,
    saved: Formulas,
    /// Undo and redo of the formulas.
    history: sango_ui::history::History<Formulas>,
    from_card: bool,
    status: Option<(bool, String)>,
}

impl Default for Formula {
    fn default() -> Self {
        Formula {
            reset_open: false,
            opened_for: None,
            formulas: Formulas::game(),
            saved: Formulas::game(),
            history: Default::default(),
            from_card: false,
            status: None,
        }
    }
}

impl Formula {
    fn open(&mut self, sd: &SdCard) {
        self.opened_for = Some(sd.root().to_path_buf());
        self.from_card = sd.read(storage::TEXT_FILE).is_some();
        self.status = None;
        match Formulas::read(sd) {
            Ok(formulas) => {
                self.saved = formulas.clone();
                self.formulas = formulas;
            }
            Err(message) => {
                self.saved = Formulas::game();
                self.formulas = Formulas::game();
                self.status = Some((false, message));
            }
        }
    }

    fn save(&mut self, sd: &SdCard) {
        self.status = Some(match self.formulas.save(sd) {
            Ok(()) => {
                self.saved = self.formulas.clone();
                self.from_card = !self.formulas.is_game();
                (true, "Saved. The game reads the formulas again by itself.".to_string())
            }
            Err(message) => (false, message),
        });
    }

    fn export_file(&mut self) {
        let Some(path) = sango_ui::dialog::FileDialog::new()
            .add_filter("CSV file", &["csv"])
            .add_filter("Text file", &["txt"])
            .set_file_name("formulas.csv")
            .save_file()
        else {
            return;
        };
        let content = if path.extension().map_or(false, |ext| ext.eq_ignore_ascii_case("txt")) {
            self.formulas.to_text()
        } else {
            self.formulas.to_csv()
        };
        self.status = Some(match std::fs::write(&path, content) {
            Ok(()) => (true, format!("Exported formulas to {}.", path.display())),
            Err(error) => (false, format!("{}: {error}", path.display())),
        });
    }

    fn import_file(&mut self) {
        let Some(path) = sango_ui::dialog::FileDialog::new()
            .add_filter("Formulas (CSV or text)", &["csv", "txt"])
            .pick_file()
        else {
            return;
        };
        let result = std::fs::read_to_string(&path)
            .map_err(|error| format!("{}: {error}", path.display()))
            .and_then(|text| Formulas::parse(&text));
        self.status = Some(match result {
            Ok(formulas) => {
                self.formulas = formulas;
                (true, format!("Imported formulas from {}.", path.display()))
            }
            Err(message) => (false, message),
        });
    }

    fn tool_bar(&mut self, ui: &mut egui::Ui) {
        widget::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let changed = self.formulas != self.saved;
                let clicks = widget::action_bar(ui, widget::ActionBar { export: Some(true), import: Some(true), reset: Some(!self.formulas.is_game()), ..Default::default() });
                self.history.buttons(ui, true);
                if clicks.export {
                    self.export_file();
                }
                if clicks.import {
                    self.import_file();
                }
                self.reset_open |= clicks.reset;
                if changed {
                    widget::badge(ui, "Not saved", color::amber());
                } else if self.from_card {
                    widget::badge(ui, "From the SD card", color::TEAL);
                } else {
                    widget::badge(ui, "From the romfs", color::GREEN);
                }
            });
            if let Some((ok, message)) = &self.status {
                ui.label(egui::RichText::new(message).color(if *ok { color::GREEN } else { color::ROSE }));
            }
        });
    }

    fn statistics(&mut self, ui: &mut egui::Ui) {
        widget::card(ui, |ui| {
            ui.label(widget::hint("Variables")).on_hover_text(
                "Write the formula that gives the statistic before the nature (the Nature page then multiplies it). The variables are base, iv, ev, level \
                 and species. You can use + - * / %, brackets, the comparisons == < >, and the functions min(a, b), max(a, b) and if(condition, then, else). \
                 The numbers are whole numbers: 7 / 2 is 3.",
            );
            for (name, help) in expr::VARIABLES {
                ui.label(egui::RichText::new(format!("{name} — {help}")).monospace().size(12.5));
            }
        });
        ui.add_space(6.0);
        for stat in 0..6 {
            widget::card(ui, |ui| {
                ui.horizontal(|ui| {
                    // Blue with ↺ when the formula is not the one of the game.
                    let changed = !Formulas::is_game_text(stat, &self.formulas.texts[stat]);
                    let title = widget::title(STATS[stat].0);
                    ui.label(if changed { title.color(color::ACCENT) } else { title });
                    if widget::reset_mark(ui, changed) {
                        self.formulas.texts[stat] = STATS[stat].1.to_string();
                    }
                });
                ui.add(egui::TextEdit::singleline(&mut self.formulas.texts[stat]).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY).id_salt(("formula", stat)));
                match expr::compile(&self.formulas.texts[stat]) {
                    Ok(program) => {
                        ui.label(widget::hint(&format!("Correct ({} of {} bytes)", program.len(), expr::MAX_SIZE)));
                    }
                    Err(message) => {
                        ui.label(egui::RichText::new(message).color(color::ROSE));
                    }
                }
            });
            ui.add_space(4.0);
        }
    }
}

impl Module for Formula {
    fn title(&self) -> &str {
        "Formula"
    }

    fn icon(&self) -> &str {
        "🧮"
    }

    fn save_changes(&mut self, _ctx: &egui::Context, session: &mut Session) {
        if let Some(sd) = session.sd.as_ref() {
            self.save(sd);
        }
    }

    fn discard_changes(&mut self) -> bool {
        self.formulas = self.saved.clone();
        true
    }

    fn unsaved(&self) -> bool {
        self.formulas != self.saved
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        ui.add_space(8.0);
        ui.heading("Formula");
        ui.add_space(8.0);
        let Some(sd) = session.sd.as_ref() else {
            widget::missing_card(ui, "Choose the SD card on the Home page to change the formulas.");
            return;
        };
        if self.opened_for.as_deref() != Some(sd.root().as_path()) {
            self.open(sd);
        }
        self.tool_bar(ui);
        if widget::reset_window(ui.ctx(), &mut self.reset_open, "All the formulas", &mut []) {
            self.formulas = Formulas::game();
            self.status = Some((true, "The formulas of the game are back.".to_string()));
        }
        ui.add_space(6.0);
        egui::ScrollArea::vertical().id_salt("formula_scroll").auto_shrink([false, false]).show(ui, |ui| {
            self.statistics(ui);
        });
        // Ctrl+Z and Ctrl+Y on the formulas.
        self.history.track(ui, 0, &mut self.formulas);
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn the_page_starts_with_the_formulas_of_the_game() {
        let page = Formula::default();
        assert!(page.formulas.is_game());
        assert!(!page.unsaved());
    }
}
