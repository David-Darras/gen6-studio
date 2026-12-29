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

//! The card "Run": builds the plugin and starts the game in the emulator.
//!
//! The build is the one of the plugin, in the shell of devkitPro: `make -j8 run-overlay GAME=...`, with the game of the dump that is
//! open in the studio. It builds the overlay and copies it to the SD card of the emulator. The studio starts the emulator itself, with the paths of the file `config.mk` of the plugin, so that
//! it knows when the build ends: it gives `EMULATOR=true` to make, which then starts nothing.

use crate::{folder_row, Field, State};
use gen6_core::game::Game;
use gen6_core::setting;
use gen6_ui::theme::color;
use gen6_ui::{egui, widget};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};

/// The name of a game for the Makefile of the plugin, and the line of `config.mk` that gives its game file.
fn names_of(game: Game) -> (&'static str, &'static str) {
    match game {
        Game::X => ("X", "XY_GAME_PATH"),
        Game::Y => ("Y", "Y_GAME_PATH"),
        Game::OmegaRuby => ("OR", "OR_GAME_PATH"),
        Game::AlphaSapphire => ("AS", "ORAS_GAME_PATH"),
    }
}

/// The command of the build for a game, as the user would type it.
fn make_command(game: Game) -> String {
    format!("make -j8 run-overlay GAME={}", names_of(game).0)
}
/// The folder where the installer of devkitPro puts it.
const USUAL_DEVKITPRO: &str = "C:/devkitPro";
/// The width of the card of the build.
const CARD_WIDTH: f32 = 680.0;
/// The room that the output needs to be next to the card of the build.
const OUTPUT_MIN_WIDTH: f32 = 320.0;
/// The height of the lines of the output when its card is under the card of the build.
const OUTPUT_HEIGHT: f32 = 280.0;
/// The height of the card of the output around its lines: its margins and its title.
const OUTPUT_AROUND: f32 = 40.0;
/// The shell of devkitPro, from its folder.
const SHELL: &str = "msys2/usr/bin/bash.exe";
/// The number of lines of the output that stay.
const KEPT_LINES: usize = 600;

/// The paths of the file `config.mk` that the run needs.
#[derive(Debug, PartialEq, Eq)]
struct Config {
    emulator: String,
    /// The lines that can give a game file, by their names.
    games: HashMap<String, String>,
}

impl Config {
    /// The game file of a game. As in the Makefile, the line `GAME_PATH` comes before the line of the game.
    fn game_file(&self, game: Game) -> Result<String, String> {
        let name = names_of(game).1;
        self.games.get("GAME_PATH").or_else(|| self.games.get(name)).cloned().ok_or_else(|| format!("The file config.mk of the plugin has no {name} (the game file of {}).", game.name()))
    }
}

/// Reads the file `config.mk`: lines `NAME := value`, a value can be between quotes.
fn parse_config(text: &str) -> Result<Config, String> {
    let mut values: HashMap<&str, &str> = HashMap::new();
    for line in text.lines().map(str::trim).filter(|line| !line.starts_with('#')) {
        if let Some((name, value)) = line.split_once('=') {
            values.insert(name.trim_end_matches([':', '?']).trim(), value.trim().trim_matches('"'));
        }
    }
    let value = |name: &str| values.get(name).copied().filter(|value| !value.is_empty());
    let missing = |name: &str| format!("The file config.mk of the plugin has no {name}.");
    if value("SDMC").or_else(|| value("DEST")).is_none() {
        return Err(missing("SDMC (the SD card folder of the emulator)"));
    }
    Ok(Config {
        emulator: value("EMULATOR").ok_or_else(|| missing("EMULATOR"))?.to_string(),
        games: values.iter().filter(|(name, value)| name.ends_with("GAME_PATH") && !value.is_empty()).map(|(name, value)| (name.to_string(), value.to_string())).collect(),
    })
}

fn read_config(plugin: &Path) -> Result<Config, String> {
    let text = std::fs::read_to_string(plugin.join("config.mk")).map_err(|_| "The plugin has no file config.mk: copy config.mk.example to config.mk and give your paths in it.".to_string())?;
    parse_config(&text)
}

/// What one run does.
struct Job {
    shell: PathBuf,
    plugin: PathBuf,
    /// The game that the plugin is built for.
    target: Game,
    /// Words after the command of make (the tests give another folder for the plugin file).
    more: String,
    emulator: String,
    game: String,
}

/// Where the last run is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Idle,
    Building,
    Started,
    Failed(String),
}

#[derive(Default)]
struct Progress {
    phase: Phase,
    lines: Vec<String>,
    /// The emulator that the last run started.
    game: Option<Child>,
}

type Shared = Arc<Mutex<Progress>>;

fn lock(shared: &Shared) -> MutexGuard<'_, Progress> {
    shared.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// A line of the output without the codes of the colors of a terminal.
fn plain_line(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let mut out = String::new();
    let mut characters = text.trim_end().chars();
    while let Some(c) = characters.next() {
        if c == '\u{1b}' {
            // The code ends with its first letter.
            characters.by_ref().find(char::is_ascii_alphabetic);
        } else if c != '\r' {
            out.push(c);
        }
    }
    out
}

/// The program, without a window of its own on Windows.
fn quiet(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    command
}

/// Runs make; each line of its output goes to the progress.
fn build(shared: &Shared, job: &Job, repaint: &dyn Fn()) -> Result<(), String> {
    let folder = job.plugin.to_string_lossy().replace('\\', "/").replace('\'', "'\\''");
    let script = format!("exec 2>&1; cd '{folder}' && {} EMULATOR=true{}", make_command(job.target), job.more);
    let mut make = quiet(&job.shell)
        .args(["-lc", &script])
        .env("MSYSTEM", "MSYS")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("{}: {e}", job.shell.display()))?;
    if let Some(output) = make.stdout.take() {
        let mut output = BufReader::new(output);
        let mut bytes = Vec::new();
        while output.read_until(b'\n', &mut bytes).is_ok_and(|count| count > 0) {
            let mut progress = lock(shared);
            progress.lines.push(plain_line(&bytes));
            let extra = progress.lines.len().saturating_sub(KEPT_LINES);
            progress.lines.drain(..extra);
            drop(progress);
            bytes.clear();
            repaint();
        }
    }
    let status = make.wait().map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err("The build failed: the output says why.".to_string())
    }
}

/// Starts the emulator with the game. The one of the run before closes first.
fn play(shared: &Shared, job: &Job) -> Result<(), String> {
    let mut progress = lock(shared);
    if let Some(mut before) = progress.game.take() {
        if matches!(before.try_wait(), Ok(None)) {
            let _ = before.kill();
            let _ = before.wait();
        }
    }
    let game = Command::new(&job.emulator).arg(&job.game).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    progress.game = Some(game.map_err(|e| format!("The emulator did not start ({}): {e}", job.emulator))?);
    Ok(())
}

/// Starts a run on another thread. Gives nothing when a build already runs.
fn start(shared: &Shared, job: Job, repaint: impl Fn() + Send + 'static) -> Option<std::thread::JoinHandle<()>> {
    {
        let mut progress = lock(shared);
        if progress.phase == Phase::Building {
            return None;
        }
        progress.phase = Phase::Building;
        progress.lines.clear();
    }
    let shared = shared.clone();
    Some(std::thread::spawn(move || {
        let result = build(&shared, &job, &repaint).and_then(|()| play(&shared, &job));
        lock(&shared).phase = match result {
            Ok(()) => Phase::Started,
            Err(message) => Phase::Failed(message),
        };
        repaint();
    }))
}

#[derive(Default)]
pub struct Run {
    plugin: Field,
    devkitpro: Field,
    /// True once the fields took the folders of the settings.
    filled: bool,
    shared: Shared,
}

/// Why a folder cannot be the one of the plugin.
fn check_plugin(folder: &Path) -> Result<(), String> {
    if !folder.join("Makefile").is_file() || !folder.join("overlay").is_dir() {
        return Err("This folder is not the Gen6 plugin (the folder with the Makefile and the folder overlay).".into());
    }
    read_config(folder).map(|_| ())
}

/// Why a folder cannot be the one of devkitPro.
fn check_devkitpro(folder: &Path) -> Result<(), String> {
    if folder.join(SHELL).is_file() {
        Ok(())
    } else {
        Err(format!("This folder has no {SHELL}. Give the folder of devkitPro."))
    }
}

/// Draws one folder of the card and checks it. A folder that the user gives is kept for the next run.
fn checked_row(ui: &mut egui::Ui, title: &str, hint: &str, picker: &str, field: &mut Field, check: fn(&Path) -> Result<(), String>, keep: fn(&mut setting::Settings, String)) -> Option<PathBuf> {
    let text = field.text.trim().trim_matches('"').to_string();
    let folder = (!text.is_empty()).then(|| PathBuf::from(&text));
    let error = folder.as_deref().and_then(|folder| check(folder).err());
    let state = match (&error, &folder) {
        (Some(message), _) => State::Refused(message),
        (None, Some(_)) => State::Found,
        (None, None) => State::Empty,
    };
    if folder_row(ui, title, hint, picker, field, state) {
        let given = field.text.trim().trim_matches('"').to_string();
        if check(Path::new(&given)).is_ok() {
            let mut settings = setting::read();
            keep(&mut settings, given);
            setting::write(&settings);
        }
    }
    folder.filter(|_| error.is_none())
}

impl Run {
    /// `open` is the game of the dump that the studio has, if it has one.
    pub fn card(&mut self, ui: &mut egui::Ui, open: Option<Game>) {
        if !self.filled {
            self.filled = true;
            let settings = setting::read();
            self.plugin.text = settings.plugin.unwrap_or_default();
            let usual = Path::new(USUAL_DEVKITPRO).join(SHELL).is_file().then(|| USUAL_DEVKITPRO.to_string());
            self.devkitpro.text = settings.devkitpro.or(usual).unwrap_or_default();
        }
        // The output is next to the card of the build, or under it in a narrow window.
        if ui.available_width() >= CARD_WIDTH + OUTPUT_MIN_WIDTH {
            ui.horizontal_top(|ui| {
                let height = ui.vertical(|ui| self.build_card(ui, open)).response.rect.height();
                // As high as the card of the build.
                ui.vertical(|ui| self.output(ui, height - OUTPUT_AROUND));
            });
        } else {
            self.build_card(ui, open);
            ui.add_space(8.0);
            self.output(ui, OUTPUT_HEIGHT);
        }
    }

    /// The folders of the build and the button Run.
    fn build_card(&mut self, ui: &mut egui::Ui, open: Option<Game>) {
        widget::card(ui, |ui| {
            ui.set_width(CARD_WIDTH.min(ui.available_width()));
            ui.label(widget::title("Run"));
            ui.add_space(6.0);
            let plugin = checked_row(ui, "Plugin folder", "C:\\...\\gen6_studio_plugin", "Folder of the Gen6 plugin", &mut self.plugin, check_plugin, |s, folder| s.plugin = Some(folder));
            ui.add_space(6.0);
            let devkitpro = checked_row(ui, "devkitPro folder", USUAL_DEVKITPRO, "Folder of devkitPro", &mut self.devkitpro, check_devkitpro, |s, folder| s.devkitpro = Some(folder));
            ui.add_space(10.0);

            let (phase, game_runs) = {
                let mut progress = lock(&self.shared);
                let runs = progress.game.as_mut().is_some_and(|game| matches!(game.try_wait(), Ok(None)));
                (progress.phase.clone(), runs)
            };
            let building = phase == Phase::Building;
            let ready = plugin.zip(devkitpro).zip(open);
            match open {
                Some(game) => ui.label(widget::hint(&format!("{}: the game of the dump. {}", game.name(), make_command(game)))),
                None => ui.label(widget::hint("Open a romfs dump first: the studio builds the plugin for its game.")),
            };
            ui.horizontal(|ui| {
                let clicked = ui
                    .add_enabled_ui(ready.is_some() && !building, |ui| {
                        let text = egui::RichText::new("▶ Run").color(color::WHITE).strong();
                        let (button, clicked) = widget::button_response(ui, text, Some(color::ACCENT));
                        button.on_hover_text("Builds the plugin, then starts the emulator with the game of the dump. The paths are in config.mk of the plugin. The emulator that this button started closes first.");
                        clicked
                    })
                    .inner;
                match &phase {
                    Phase::Idle => {}
                    Phase::Building => {
                        ui.spinner();
                        ui.label("Building...");
                    }
                    Phase::Started if game_runs => widget::badge(ui, "Game running", color::GREEN),
                    Phase::Started => widget::badge(ui, "Built", color::GREEN),
                    Phase::Failed(_) => widget::badge(ui, "Failed", color::ROSE),
                }
                if let (true, Some(((plugin, devkitpro), target))) = (clicked, ready) {
                    match read_config(&plugin).and_then(|config| Ok((config.game_file(target)?, config.emulator))) {
                        Ok((game, emulator)) => {
                            let job = Job { shell: devkitpro.join(SHELL), plugin, target, more: String::new(), emulator, game };
                            let ctx = ui.ctx().clone();
                            start(&self.shared, job, move || ctx.request_repaint());
                        }
                        Err(message) => lock(&self.shared).phase = Phase::Failed(message),
                    }
                }
            });
            if let Phase::Failed(message) = &phase {
                ui.label(egui::RichText::new(message).color(color::ROSE));
            }
        });
    }

    /// The output of the build, in its own card.
    fn output(&self, ui: &mut egui::Ui, height: f32) {
        widget::card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(widget::title("Output"));
            ui.add_space(6.0);
            let progress = lock(&self.shared);
            egui::ScrollArea::both().id_salt("run_lines").max_height(height).min_scrolled_height(height).auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
                if progress.lines.is_empty() {
                    ui.label(widget::hint("The result of Run shows here."));
                }
                for line in &progress.lines {
                    let wrong = line.contains("error") || line.contains("Error") || line.contains("***");
                    let text = egui::RichText::new(line).monospace().size(12.0);
                    ui.add(egui::Label::new(if wrong { text.color(color::ROSE) } else { text }).extend());
                }
            });
        });
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn the_paths_of_the_config_file_are_read() {
        let text = "# EMULATOR := no\n\n# GAME := XY\nSDMC     := C:/Azahar/sdmc\nEMULATOR := \"C:/Program Files/Azahar/azahar.exe\"\nORAS_GAME_PATH := \"C:/cia/gen6.3ds\"\nXY_GAME_PATH := \"C:/cia/kujira.cci\"\n";
        let config = parse_config(text).unwrap();
        assert_eq!(config.emulator, "C:/Program Files/Azahar/azahar.exe");
        assert_eq!(config.game_file(Game::AlphaSapphire).unwrap(), "C:/cia/gen6.3ds");
        assert_eq!(config.game_file(Game::X).unwrap(), "C:/cia/kujira.cci");
        assert!(config.game_file(Game::Y).unwrap_err().contains("Y_GAME_PATH"));
        assert!(parse_config("EMULATOR := b\nORAS_GAME_PATH := c\n").unwrap_err().contains("SDMC"));
    }

    #[test]
    fn each_game_has_its_build() {
        assert_eq!(make_command(Game::X), "make -j8 run-overlay GAME=X");
        assert_eq!(make_command(Game::OmegaRuby), "make -j8 run-overlay GAME=OR");
    }

    #[test]
    fn the_codes_of_the_colors_leave_a_line() {
        assert_eq!(plain_line(b"\x1b[1;31merror:\x1b[0m no\r\n"), "error: no");
    }

    /// With `GEN6_PLUGIN` (the folder of the plugin): the build of the plugin runs for real. The plugin file goes to a temporary
    /// folder, and the shell takes the place of the emulator.
    #[test]
    fn the_plugin_is_built() {
        let Ok(plugin) = std::env::var("GEN6_PLUGIN") else { return };
        let folder = std::env::temp_dir().join(format!("gen6_run_{}", std::process::id()));
        let shell = Path::new(USUAL_DEVKITPRO).join(SHELL);
        let more = format!(" DEST='{}'", folder.to_string_lossy().replace('\\', "/"));
        let job = Job { shell: shell.clone(), plugin: plugin.into(), target: Game::X, more, emulator: shell.to_string_lossy().to_string(), game: "--version".into() };
        let shared = Shared::default();
        start(&shared, job, || {}).unwrap().join().unwrap();
        let progress = lock(&shared);
        assert_eq!(progress.phase, Phase::Started, "{}", progress.lines.join("\n"));
        assert!(folder.join("gen6_studio_plugin.3gx").is_file(), "{}", progress.lines.join("\n"));
        drop(progress);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
