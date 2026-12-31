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

//! The start page: the user gives the folders that Gen6 Studio needs, and runs the game.
//!
//! The page fits one screen. In a wide window, the folders and the save file are in the left column, and the games, the share card and
//! the guide are in the right one. The card "Run", with the two folders of the build, is under both. A path is used when the user
//! presses Enter in its field, or picks it with Browse. The buttons "Set up everything", "Update" and "Start from zero" are next to the name of the program.

mod ftp;
mod run;
mod setup;
mod share;
mod update;

use gen6_ui::theme::color;
use gen6_ui::{egui, widget, Module, Session};

/// What one of the folders says about itself.
enum State<'a> {
    /// The folder is good.
    Found,
    /// The folder is refused: the reason.
    Refused(&'a str),
    /// Nothing was given.
    Empty,
}

/// One text field with what the last check said.
#[derive(Default)]
struct Field {
    /// The text of the field.
    text: String,
    /// What the last check said.
    error: Option<String>,
}

#[derive(Default)]
pub struct Home {
    dump: Field,
    update: Field,
    sd: Field,
    save: Field,
    run: run::Run,
    share: share::Share,
    update_app: update::Update,
    setup: setup::Setup,
    /// The dump whose folders the fields show: another one fills them again.
    filled: Option<Option<std::path::PathBuf>>,
    /// Why a game of the list did not open.
    game_error: Option<String>,
    /// "Start from zero": the user asked and did not answer yet, the box of the answer, and what happened.
    asking: bool,
    understood: bool,
    erased: Option<(bool, String)>,
}

/// What the button Browse picks.
#[derive(Clone, Copy, PartialEq)]
enum Pick {
    Folder,
    File,
    /// A folder, or a game file (.cci, .3ds or .cia) with the button Game file.
    FolderOrGame,
}

/// Draws one folder of the card, see [`path_row`].
fn folder_row(ui: &mut egui::Ui, title: &str, hint: &str, picker: &str, field: &mut Field, state: State) -> bool {
    path_row(ui, title, hint, picker, Pick::Folder, field, state)
}

/// Draws one folder or file of the card: its title, the field, Browse, and the state. Returns true when it
/// must be used: the user pressed Enter in the field, or picked with Browse.
fn path_row(ui: &mut egui::Ui, title: &str, hint: &str, picker: &str, pick: Pick, field: &mut Field, state: State) -> bool {
    let mut apply = false;
    ui.push_id(title, |ui| {
        ui.horizontal(|ui| {
            ui.label(widget::title(title));
            match state {
                State::Refused(_) => widget::badge(ui, "Not usable", color::ROSE),
                State::Found => widget::badge(ui, "Ready", color::GREEN),
                State::Empty => widget::badge(ui, "Missing", color::amber()),
            }
        });
        ui.horizontal(|ui| {
            let edit = ui.add(egui::TextEdit::singleline(&mut field.text).desired_width(ui.available_width() - if pick == Pick::FolderOrGame { 200.0 } else { 100.0 }).hint_text(hint));
            if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                apply = true;
            }
            if widget::button(ui, "Browse...") {
                let dialog = gen6_ui::dialog::FileDialog::new().set_title(picker);
                let chosen = if pick == Pick::File { dialog.pick_file() } else { dialog.pick_folder() };
                if let Some(chosen) = chosen {
                    field.text = chosen.to_string_lossy().to_string();
                    apply = true;
                }
            }
            if pick == Pick::FolderOrGame && widget::button(ui, "Game file...") {
                let dialog = gen6_ui::dialog::FileDialog::new().set_title(picker).add_filter("Game file", &["cci", "3ds", "cia"]);
                if let Some(chosen) = dialog.pick_file() {
                    field.text = chosen.to_string_lossy().to_string();
                    apply = true;
                }
            }
        });
        if let State::Refused(message) = state {
            ui.label(widget::hint(message));
        }
    });
    apply
}

/// The SD card folder of Azahar at its usual place, when it is there.
fn usual_sdmc() -> Option<std::path::PathBuf> {
    let folder = if cfg!(windows) {
        std::path::Path::new(&std::env::var_os("APPDATA")?).join("Azahar/sdmc")
    } else {
        std::path::Path::new(&std::env::var_os("HOME")?).join(".local/share/azahar-emu/sdmc")
    };
    folder.is_dir().then_some(folder)
}

/// The width of the page from which it has two columns.
const TWO_COLUMNS: f32 = 1000.0;

/// The state of a folder from the last error and the folder that the session has.
fn state_of<'a>(error: &'a Option<String>, path: &Option<String>) -> State<'a> {
    match (error, path) {
        (Some(message), _) => State::Refused(message),
        (None, Some(_)) => State::Found,
        (None, None) => State::Empty,
    }
}

impl Module for Home {
    fn title(&self) -> &str {
        "Home"
    }

    fn icon(&self) -> &str {
        "🏠"
    }

    fn ui(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        egui::ScrollArea::vertical().id_salt("home_scroll").auto_shrink([false, false]).show(ui, |ui| {
            self.content(ui, session);
        });
    }
}

impl Home {
    /// The page: the button "Start from zero", the folders, then the card "Run".
    fn content(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        let open = session.dump.as_ref().map(|dump| dump.root().to_path_buf());
        if self.filled.as_ref() != Some(&open) {
            self.filled = Some(open);
            [&mut self.dump, &mut self.update, &mut self.sd, &mut self.save].into_iter().for_each(|field| *field = Field::default());
            if let Some(dump) = &session.dump {
                self.dump.text = dump.root().to_string_lossy().to_string();
            }
            if let Some(update) = session.dump.as_ref().and_then(|dump| dump.update()) {
                self.update.text = update.to_string_lossy().to_string();
            }
            if let Some(sd) = &session.sd {
                self.sd.text = sd.root().to_string_lossy().to_string();
            }
            if let Some(save) = &session.save_file {
                self.save.text = save.to_string_lossy().to_string();
            }
        }
        let sd = session.sd.clone();
        ui.horizontal(|ui| {
            ui.heading(gen6_core::NAME);
            let (response, clicked) = widget::button_response(ui, egui::RichText::new("Set up everything").color(color::WHITE), Some(color::ACCENT));
            response.on_hover_text("Makes the button Run ready: installs git, downloads the plugin, installs the missing tools of devkitPro (it adds the source of 3gxtool to its package manager), and lists what only you can do.");
            if clicked {
                self.set_up(ui.ctx(), session);
            }
            self.update_app.button(ui, || gen6_core::setting::read().plugin.map(Into::into));
            if let (Some(sd), false) = (&sd, self.asking) {
                self.zero(ui, sd);
            }
        });
        self.update_app.status(ui);
        if self.setup.take_end() {
            self.run.refill();
        }
        if let (Some(sd), true) = (&sd, self.asking) {
            self.zero(ui, sd);
        }
        if let Some((ok, message)) = &self.erased {
            ui.label(egui::RichText::new(message).color(if *ok { color::GREEN } else { color::ROSE }));
        }
        ui.add_space(8.0);

        if ui.available_width() >= TWO_COLUMNS {
            let width = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(width);
                    self.folders(ui, session);
                });
                ui.vertical(|ui| {
                    ui.set_width(width);
                    self.side(ui, session);
                });
            });
        } else {
            self.folders(ui, session);
            ui.add_space(8.0);
            self.side(ui, session);
        }
        ui.add_space(8.0);
        // A console that gets the files by FTP needs no SD card: a folder of the studio takes its place.
        if self.run.console().is_some() && session.sd.is_none() {
            if let Some(folder) = gen6_core::setting::own_folder().map(|folder| folder.join("console").join("sdmc")) {
                if std::fs::create_dir_all(&folder).is_ok() {
                    self.sd.text = folder.to_string_lossy().to_string();
                    self.sd.error = session.set_sd(&self.sd.text).err();
                }
            }
        }
        let studio_root = session.sd.as_ref().map(|sd| sd.root());
        self.run.card(ui, session.dump.as_ref().map(|dump| dump.game()), studio_root.as_deref());
    }

    /// The game of the dump, the games that were opened, the share card and the guide.
    fn side(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        widget::card(ui, |ui| {
            ui.set_width(680.0_f32.min(ui.available_width()));
            ui.horizontal(|ui| {
                match session.dump.as_ref().map(|dump| dump.game()) {
                    Some(game) => {
                        widget::badge(ui, "Game of the dump", color::ACCENT);
                        ui.label(widget::title(game.name()));
                    }
                    None => {
                        widget::badge(ui, "Games", color::ACCENT);
                        ui.label(widget::title("Pokemon X, Y, Omega Ruby and Alpha Sapphire"));
                    }
                }
            })
            .response
            .on_hover_text("The studio finds the game from the dump. Dump the romfs of the base game (version 1.0), then install the update (X and Y: 1.5, Omega Ruby and Alpha Sapphire: 1.4).");
        });
        ui.add_space(8.0);
        self.games(ui, session);
        if let (Some(_), Some(sd)) = (&session.dump, &session.sd) {
            self.share.card(ui, sd);
        }
        // The list of the setup takes the place of the guide: the page stays on one screen.
        if self.setup.open {
            let studio_root = session.sd.as_ref().map(|sd| sd.root());
            let steps = self.run.steps(session.dump.is_some(), studio_root.as_deref());
            self.setup.card(ui, &steps);
        } else {
            self.guide(ui, session);
        }
    }

    /// The button "Set up everything".
    fn set_up(&mut self, ctx: &egui::Context, session: &mut Session) {
        if session.sd.is_none() {
            if let Some(folder) = usual_sdmc() {
                self.sd.text = folder.to_string_lossy().to_string();
                self.sd.error = session.set_sd(&self.sd.text).err();
            }
        }
        self.run.fill_now(session.dump.as_ref().map(|dump| dump.game()));
        let (plugin, devkitpro) = self.run.automatic();
        self.setup.start(ctx, plugin, devkitpro);
    }

    /// The card of the dump, the update, the SD card and the save file.
    fn folders(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        widget::card(ui, |ui| {
            ui.set_width(680.0_f32.min(ui.available_width()));

            let dump_path = session.dump.as_ref().map(|d| d.root().to_string_lossy().to_string());
            let dump_error = self.dump.error.clone();
            if path_row(ui, "Romfs dump or game file (read only)", "C:\\...\\romfs or C:\\...\\game.cci", "Folder of the romfs dump, or decrypted game file", Pick::FolderOrGame, &mut self.dump, state_of(&dump_error, &dump_path)) {
                self.dump.error = session.set_dump(&self.dump.text).err();
                // The update that is next to the new dump.
                if let Some(update) = session.dump.as_ref().and_then(|dump| dump.update()) {
                    self.update.text = update.to_string_lossy().to_string();
                }
            }
            ui.add_space(10.0);

            let update_path = session.dump.as_ref().and_then(|dump| dump.update()).map(|update| update.to_string_lossy().to_string());
            let update_error = self.update.error.clone();
            let row = ui.scope(|ui| path_row(ui, "Romfs dump or game file of the update, version 1.4 or 1.5 (read only)", "C:\\...\\0004000E0011C500 or C:\\...\\update.cia", "Folder of the romfs dump of the update, or decrypted update file", Pick::FolderOrGame, &mut self.update, state_of(&update_error, &update_path)));
            row.response.on_hover_text("The update has newer archives (texts among them): Gen6 Studio reads them over the dump of the game. It finds this folder alone when it is next to the dump of the game, or the file 0004000E....cia when it is next to the game file. A decrypted .cci, .3ds or .cia is unpacked once into a cache folder of Gen6 Studio.");
            if row.inner {
                self.update.error = session.set_update(&self.update.text).err();
            }
            ui.add_space(10.0);

            let sd_path = session.sd.as_ref().map(|s| s.root().to_string_lossy().to_string());
            let sd_error = self.sd.error.clone();
            if folder_row(ui, "SD card folder", "C:\\...\\sdmc", "The SD card: its root, or the folder sdmc of the emulator", &mut self.sd, state_of(&sd_error, &sd_path)) {
                self.sd.error = session.set_sd(&self.sd.text).err();
            }
            if session.sd.is_none() {
                if let Some(folder) = usual_sdmc() {
                    if widget::button(ui, "Use the SD card of Azahar") {
                        self.sd.text = folder.to_string_lossy().to_string();
                        self.sd.error = session.set_sd(&self.sd.text).err();
                    }
                }
            }
            ui.add_space(10.0);

            let save_path = session.save_file.as_ref().map(|s| s.to_string_lossy().to_string());
            let save_error = self.save.error.clone();
            let hint = "C:\\...\\title\\00040000\\0011c500\\data\\00000001\\main";
            if path_row(ui, "Save file of the game (main), for the page Save", hint, "The save file of the game: main", Pick::File, &mut self.save, state_of(&save_error, &save_path)) {
                self.save.error = session.set_save_file(&self.save.text).err();
            }
        });
    }
}

/// The steps of the guide: the title, what to do, and the answer to the question "is it done?".
const STEPS: [(&str, &[&str]); 5] = [
    (
        "Get the game",
        &[
            "You need your own copy of Pokemon X, Y, Omega Ruby or Alpha Sapphire, with its update (version 1.5 for X and Y, 1.4 for Omega Ruby and Alpha Sapphire). Gen6 Studio does not give the game.",
            "On a real 3DS, the console must run custom firmware (Luma3DS). On a computer, use the emulator Azahar 2126.0.",
        ],
    ),
    (
        "Dump the romfs of the game",
        &[
            "Dump the romfs of the base game, version 1.0: the base game holds all the archives. Do this BEFORE you install the update.",
            "The romfs is the folder with all the data of the game. Gen6 Studio reads it and never changes it.",
            "In Azahar: right click the game in the list, then \"Dump RomFS\".",
            "On a 3DS: open GodMode9 (hold START when you switch on the console), mount the base game (not the update), and copy its RomFS folder to the SD card, then to the computer.",
            "Then give this folder in the first field of the page, \"Romfs dump\".",
            "After the dump, install the update (in Azahar: the .cia file of the update). The game must run as version 1.4.",
            "Dump the update too. In Azahar: \"Dump RomFS\" again, after the update is installed: it writes the folder 0004000E0011C500 next to the first one. On a 3DS: mount the update in GodMode9 and copy its RomFS folder.",
        ],
    ),
    (
        "Choose the SD card folder",
        &[
            "Gen6 Studio writes your changes on the SD card, and the game reads them there. It makes its own folder gen6-studio.",
            "In Azahar: menu File, then \"Open Azahar Folder\", then choose the folder sdmc.",
            "On a 3DS: choose the SD card itself (its root).",
        ],
    ),
    (
        "Install the plugin",
        &[
            "The plugin is the file with the end .3gx. It makes the game read your changes.",
            "With Azahar, the button Run downloads and installs it: there is nothing to do here. Else, follow the lines below.",
            "Put it in the folder luma/plugins/<number of the game> of the SD card (or of the emulator): 0004000000055D00 for X, 0004000000055E00 for Y, 000400000011C400 for Omega Ruby, 000400000011C500 for Alpha Sapphire.",
            "On a 3DS: press L + Down + Select in the game, open \"Plugin loader\", and switch it on.",
        ],
    ),
    (
        "Choose the save file",
        &[
            "The save file is only needed for the page Save. You can skip this step.",
            "In Azahar: sdmc/Nintendo 3DS/.../title/00040000/0011c500/data/00000001/main.",
        ],
    ),
];

impl Home {
    /// The guide for the first start: a list of steps, each with a state and the way to do it.
    fn guide(&mut self, ui: &mut egui::Ui, session: &Session) {
        let done = [true, session.dump.is_some(), session.sd.is_some(), session.sd.is_some(), session.save_file.is_some()];
        let missing = done.iter().take(3).any(|d| !d);
        let count = done.iter().filter(|d| **d).count();
        egui::CollapsingHeader::new(widget::title(&format!("Getting started ({count} of {} steps)", STEPS.len())))
            .id_salt("home_guide")
            .default_open(missing)
            .show(ui, |ui| {
                ui.set_width(680.0_f32.min(ui.available_width()));
                // Only the step to do now starts open, so that the guide stays short.
                let next = (1..STEPS.len()).find(|&index| !done[index]);
                for (index, (title, lines)) in STEPS.iter().enumerate() {
                    let state = if index == 0 || index == 3 {
                        "check yourself"
                    } else if done[index] {
                        "done"
                    } else {
                        "to do"
                    };
                    egui::CollapsingHeader::new(format!("{}. {title} ({state})", index + 1))
                        .id_salt(("home_step", index))
                        .default_open(next == Some(index))
                        .show(ui, |ui| {
                            for line in lines.iter() {
                                ui.label(widget::hint(line));
                            }
                        });
                }
            });
    }
}

impl Home {
    /// The games that were opened: one click opens another one, with its update and its save.
    fn games(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        let games = gen6_core::games();
        if games.is_empty() {
            return;
        }
        let open = session.dump.as_ref().map(|dump| dump.game());
        widget::card(ui, |ui| {
            ui.set_width(680.0_f32.min(ui.available_width()));
            ui.label(widget::title("Your games")).on_hover_text("To add a game, give its dump in the first field of the page.");
            for (game, path) in &games {
                ui.push_id(game.title_id(), |ui| {
                    ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(egui::vec2(190.0, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.set_min_width(190.0);
                            ui.label(game.name());
                        });
                        if open == Some(*game) {
                            widget::badge(ui, "Current", color::GREEN);
                        } else if widget::button(ui, "Open") {
                            self.game_error = session.set_dump(path).err().map(|why| format!("{}: {why}", game.name()));
                        }
                        if open != Some(*game) && widget::button(ui, "Remove") {
                            gen6_core::remember_game(*game, "");
                        }
                        ui.add(egui::Label::new(widget::hint(path)).truncate());
                    });
                });
            }
            if let Some(why) = &self.game_error {
                ui.label(egui::RichText::new(why).color(color::ROSE));
            }
        });
        ui.add_space(8.0);
    }
}

impl Home {
    /// The button that removes all the files of the studio, to start again from zero. A click asks first, in a card.
    fn zero(&mut self, ui: &mut egui::Ui, sd: &gen6_core::SdCard) {
        if !self.asking {
            let (response, clicked) = widget::button_response(ui, egui::RichText::new("Start from zero").color(color::WHITE), Some(color::ACCENT));
            response.on_hover_text("Removes all the files of the studio: the changes that you made, the maps, the installed packs, the 3D models, the cries, the texts, the music files and the sound effects. The game goes back to its own data. The dump of the game, the settings of the program and the files of the plugin outside the folder of the studio (the names, the scripts) stay.");
            if clicked {
                self.asking = true;
                self.understood = false;
                self.erased = None;
            }
        } else {
            widget::card(ui, |ui| {
                ui.set_width(680.0_f32.min(ui.available_width()));
                let count = sd.count_everything();
                let line = |what: &str, (files, bytes): (usize, u64)| format!("{what}: {files} files, {:.1} MB", bytes as f64 / 1_048_576.0);
                if sd.is_split() {
                    ui.label(line("On this computer", count.computer));
                    ui.label(widget::hint(&format!("({})", sd.local().display())));
                }
                ui.label(line("On the SD card", count.card));
                ui.label(widget::hint(&format!("({})", sd.root().display())));
                ui.add_space(6.0);
                ui.checkbox(&mut self.understood, "I understand that this cannot be undone: the packs have to be installed again.");
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(self.understood, |ui| {
                        if widget::button_styled(ui, egui::RichText::new("Erase everything").color(color::WHITE), Some(color::ROSE)) {
                            self.erased = Some(match sd.erase_everything() {
                                Ok(done) => (true, format!("Done: {} files removed on the computer, {} on the SD card.", done.computer.0, done.card.0)),
                                Err(message) => (false, message),
                            });
                            self.asking = false;
                        }
                    });
                    if widget::button(ui, "Cancel") {
                        self.asking = false;
                    }
                });
            });
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// The page fits the room that it has on the screen of a full window, at the first start and then.
    #[test]
    fn home_fits_one_screen() {
        for (mut session, setting_up) in [(Session::default(), false), (Session::restore(), false), (Session::default(), true)] {
            let mut home = Home::default();
            home.setup.open = setting_up;
            let ctx = egui::Context::default();
            gen6_ui::theme::apply(&ctx);
            let size = egui::vec2(1326.0, 785.0);
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)), ..Default::default() };
            let mut used = egui::Vec2::ZERO;
            for _ in 0..4 {
                let _ = ctx.run(input.clone(), |ctx| {
                    egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx, |ui| {
                        home.content(ui, &mut session);
                        used = ui.min_rect().size();
                    });
                });
            }
            assert!(used.x <= size.x && used.y <= size.y, "Home takes {used:?} of {size:?}");
        }
    }

    #[test]
    fn home_renders_and_registers_buttons() {
        let mut home = Home::default();
        let mut session = Session::default();
        session.focus_page = true;
        let ctx = egui::Context::default();

        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                home.ui(ui, &mut session);
            });
        });

        // Next frame: update_navigation will have the Browse buttons
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                widget::set_page_focus(ctx, true);
                widget::update_navigation(ui);
                home.ui(ui, &mut session);
                assert!(widget::active_id(ui).is_some());
            });
        });
    }
}
