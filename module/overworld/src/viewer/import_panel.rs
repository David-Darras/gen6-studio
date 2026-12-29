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

//! The panel that chooses a map of the other pair of games for an empty cell of a world.

use std::path::PathBuf;

use gen6_ui::egui;

use crate::import::{SourceGame, SourceMap};

/// What the user chose in the panel.
#[derive(Default)]
pub(super) struct ImportPanel {
    /// The folder that the user chose. Without one, the folder is searched on the computer.
    folder: Option<PathBuf>,
    /// The source and its maps, or why there is none. None before the first opening of the panel.
    source: Option<Result<(SourceGame, Vec<SourceMap>), String>>,
    chosen: usize,
    pub(super) name: String,
}

fn open(folder: Option<PathBuf>, target_is_x_y: bool) -> Result<(SourceGame, Vec<SourceMap>), String> {
    let folder = folder.or_else(|| SourceGame::find(target_is_x_y)).ok_or("No game of the other pair was found on this computer. Choose the folder of its files.")?;
    let source = SourceGame::open(&folder)?;
    if source.is_x_y == target_is_x_y {
        return Err("This folder has a game of the same pair as the open one.".into());
    }
    let maps = source.maps()?;
    Ok((source, maps))
}

impl ImportPanel {
    /// The source that was opened.
    pub(super) fn source(&self) -> Option<&SourceGame> {
        match &self.source {
            Some(Ok((source, _))) => Some(source),
            _ => None,
        }
    }

    /// Draws the panel. Gives the map and the name of its place when the user asks to import it.
    pub(super) fn ui(&mut self, ui: &mut egui::Ui, target_is_x_y: bool) -> Option<(usize, String)> {
        let other = if target_is_x_y { "Omega Ruby and Alpha Sapphire" } else { "X and Y" };
        let opened = egui::CollapsingHeader::new(format!("Import a map of {other}")).id_salt("import_other").default_open(false).show(ui, |ui| {
            gen6_ui::widget::help(ui, "The ground, the walls, the tiles, the tall grass, the houses, the trees, the pictures and the camera zones come. The characters, the warps and the scripts do not come yet.");
            if self.source.is_none() {
                self.source = Some(open(self.folder.clone(), target_is_x_y));
            }
            if ui.button("Choose the folder of the game...").on_hover_text("The folder of the files (RomFS) of a game of the other pair").clicked() {
                if let Some(folder) = gen6_ui::dialog::FileDialog::new().set_title("The folder of the files of the other game").pick_folder() {
                    self.folder = Some(folder);
                    self.source = Some(open(self.folder.clone(), target_is_x_y));
                    self.chosen = 0;
                }
            }
            match &self.source {
                Some(Err(why)) => {
                    ui.colored_label(ui.visuals().warn_fg_color, why);
                    false
                }
                Some(Ok((_, maps))) if !maps.is_empty() => {
                    let max = gen6_ui::picker::max_of(maps.iter().map(|m| m.map));
                    let label = |m: &SourceMap| gen6_ui::picker::numbered(m.map, max, &m.name);
                    let shown = maps.iter().find(|m| m.map == self.chosen).unwrap_or(&maps[0]);
                    self.chosen = shown.map;
                    let mut picked = self.chosen as u16;
                    ui.horizontal(|ui| {
                        gen6_ui::picker::picker(ui, "import_map", &label(shown), 260.0, &mut picked, None, || vec![gen6_ui::picker::Group { title: "Maps".into(), entries: maps.iter().map(|m| (m.map as u16, m.name.clone())).collect() }]);
                        ui.label(format!("{} blocks", shown.blocks));
                    });
                    self.chosen = usize::from(picked);
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(260.0).char_limit(30).hint_text("The name of the source map"));
                        ui.label("Name of the place");
                    });
                    ui.button("Import the map here").on_hover_text("Makes a new map in this cell").clicked()
                }
                _ => false,
            }
        });
        if opened.body_returned != Some(true) {
            return None;
        }
        let Some(Ok((_, maps))) = &self.source else { return None };
        let name = match self.name.trim() {
            "" => maps.iter().find(|m| m.map == self.chosen)?.name.chars().take(30).collect(),
            name => name.to_string(),
        };
        Some((self.chosen, name))
    }
}
