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

use eframe::egui;
use gen6_core::Session;

/// A page of the application: an editor or the start page.
///
/// The application lists its modules in the side bar and shows the one that is chosen.
pub trait Module {
    /// A short name for the side bar.
    fn title(&self) -> &str;

    /// False when the game of the open dump has nothing for this page: the side bar and the list "Go to" leave it out.
    fn in_game(&self) -> bool {
        true
    }

    /// One or two characters for the button of the side bar.
    /// The name of the button of the side bar, under the title of its section: shorter than the title when the section already says
    /// a part of it.
    fn side_name(&self) -> &str {
        self.title()
    }

    fn icon(&self) -> &str;

    /// True when the page has changes that are not saved: the application writes them at once.
    fn unsaved(&self) -> bool {
        false
    }

    /// True when the user saves the page with its own button: the application does not write its changes at once, and asks
    /// before they are lost.
    fn manual_save(&self) -> bool {
        false
    }

    /// Writes the changes that are not saved. After the call, [`Module::unsaved`] tells if all
    /// is saved; a problem shows in the page.
    fn save_changes(&mut self, _ctx: &egui::Context, _session: &mut Session) {}

    /// Forgets the changes that are not saved: the page reads its files again and keeps the entry that is open. Gives false when the
    /// page cannot do it: the application then makes the page again from zero.
    fn discard_changes(&mut self) -> bool {
        false
    }

    /// The number of the entry that is open (a species, a move, a file), for the page history. None for a page without entries.
    fn entry(&self) -> Option<usize> {
        None
    }

    /// Opens the entry with this number: a link of another page or the page history asks for it.
    fn show_entry(&mut self, _entry: usize) {}

    /// Draws the page in the central area.
    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session);
}
