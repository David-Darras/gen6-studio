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

//! The settings of the plugin for the title screen. The page Title Screen shows them; they are in `features.ini` with the others.

use crate::list::{self, Choices, Setting, PATH, SETTINGS, TITLE_KEYS, TITLE_PAGE};
use crate::page::{read_some, setting_cards, write_some};
use gen6_core::SdCard;
use gen6_ui::{egui, history::History};

fn on_title(key: &str) -> bool {
    key.starts_with(TITLE_KEYS)
}

/// The settings of the title screen as the page has them, and as they are on the card.
#[derive(Default)]
pub struct TitleOptions {
    pub(crate) choices: Choices,
    saved: Choices,
    history: History<Choices>,
}

impl TitleOptions {
    pub fn read(&mut self, sd: Option<&SdCard>) {
        self.saved = sd.map_or_else(Choices::new, |sd| read_some(sd, on_title));
        self.discard();
    }

    pub fn dirty(&self) -> bool {
        self.choices != self.saved
    }

    /// True when the card changes a setting of the title screen.
    pub fn on_card(&self) -> bool {
        !self.saved.is_empty()
    }

    pub fn save(&mut self, sd: &SdCard) -> Result<(), String> {
        write_some(sd, on_title, &self.choices)?;
        self.saved = self.choices.clone();
        Ok(())
    }

    pub fn discard(&mut self) {
        self.choices = self.saved.clone();
        self.history.clear();
    }

    /// The values of the game again. The card changes at the next save.
    pub fn reset(&mut self) {
        self.choices.clear();
    }

    /// The text of the file that the export writes.
    pub fn text(&self) -> String {
        list::format(&self.choices)
    }

    /// Takes the settings of the title screen of a file. Gives the number of lines that are not understood.
    pub fn take(&mut self, text: &str) -> usize {
        let (mut choices, wrong) = list::parse(text);
        choices.retain(|key, _| on_title(key));
        self.choices = choices;
        wrong
    }

    pub fn file_name() -> &'static str {
        PATH
    }

    /// The buttons of the undo, for the bar at the top of the page.
    pub fn history_buttons(&mut self, ui: &mut egui::Ui) {
        self.history.buttons(ui, true);
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let settings: Vec<&Setting> = SETTINGS.iter().filter(|setting| setting.tab == TITLE_PAGE).collect();
        setting_cards(ui, &settings, &mut self.choices, &[]);
        if !ui.input(|i| i.pointer.any_down()) {
            self.history.track(ui, 0, &mut self.choices);
        }
    }
}
